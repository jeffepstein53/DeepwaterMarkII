//! The news feed prepared ahead of the page (the daemon, after each refresh of the feed): the images of the stories the
//! page shows (on disk, feed.rs), the pictures of the first ones whose feed gives none (their pages' og:image,
//! article.rs: the page read and kept, so the reader opens it at once too) and, when the feed is read in French, their headlines, their articles' paragraphs and
//! their automated reads' key points translated (translate.rs's cache). The page then opens on them at once.
//! The stories are those News › News Feed shows first (FeedPage.tsx): the latest ones, then those with an impact. The
//! texts are split as the reader splits them (`paragraphs`, Reader.tsx), so they are found in the cache as they are.
use crate::feed::{self, Story};
use crate::{article, autoread, translate};
use dw_core::settings;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// Stories whose image and headline are prepared (the page asks for up to 140 headlines).
const STORIES: usize = 160;
/// Of these, the first ones whose article is translated too (paragraphs and key points).
const ARTICLES: usize = 50;
/// Of these, the first ones without a picture in their feed whose page is read for one (paced per site).
const COVERS: usize = 30;

/// Whether the feed is read in French (its EN/FR switch, else the interface language).
pub fn french() -> bool {
    let ui = settings::string("ui.language", "en");
    settings::string("news.feed.lang", &ui) == "fr"
}

/// The stories the page shows first: the 24 latest, then those with an impact (the page's default view), latest first.
fn stories() -> Vec<Story> {
    let off = feed::sources_off();
    let all: Vec<Story> = feed::snapshot(None).stories.into_iter().filter(|s| !off.contains(&s.source_id) && !s.lifestyle).collect();
    let mut out: Vec<Story> = all.iter().take(24).cloned().collect();
    for s in &all {
        if out.len() >= STORIES {
            break;
        }
        if s.impact != 0 && !out.iter().any(|o| o.id == s.id) {
            out.push(s.clone());
        }
    }
    out
}

/// Prepares the feed within `budget`; a report of what was done.
pub async fn run(budget: Duration) -> Value {
    let t = Instant::now();
    let list = stories();
    let fr = french();
    let urls: Vec<String> = {
        let mut u: Vec<String> = list.iter().map(|s| s.image.clone()).filter(|u| !u.is_empty()).collect();
        u.dedup();
        u
    };
    let images = async {
        let mut ok = 0;
        let jobs = futures::future::join_all(urls.iter().map(|u| feed::preload_image(u)));
        if let Ok(r) = tokio::time::timeout(budget, jobs).await {
            ok = r.into_iter().filter(|x| *x).count();
        }
        let _ = tokio::task::spawn_blocking(feed::prune_images).await;
        ok
    };
    let covers = async {
        // a headline wire's pages hold no article and no picture of their own (state.ts coverOf)
        let ids: Vec<String> = list.iter().filter(|s| s.image.is_empty() && s.source_id != "financialjuice").take(COVERS).map(|s| s.id.clone()).collect();
        let jobs = futures::future::join_all(ids.iter().map(|id| async move {
            match article::cover(id).await {
                Some(u) => feed::preload_image(&u).await,
                None => false,
            }
        }));
        let n = tokio::time::timeout(budget, jobs).await.map(|r| r.into_iter().filter(|x| *x).count()).unwrap_or(0);
        let _ = tokio::task::spawn_blocking(article::prune).await;
        n
    };
    let texts = async {
        if !fr || !translate::usable() {
            return (0, 0);
        }
        // the headlines first (the page's list), then the articles
        let mut want: Vec<String> = list.iter().map(|s| s.title.clone()).collect();
        for s in list.iter().take(ARTICLES) {
            let paras = paragraphs(s);
            let body = paras.join("\n");
            let text = if body.encode_utf16().count() > s.summary.encode_utf16().count() { body } else { s.summary.clone() };
            want.extend(paras);
            want.extend(autoread::auto_read(&s.title, &text).points);
        }
        let missing = translate::missing(&want);
        let n = missing.len();
        if n > 0 {
            // in parts (a `translate` call waits 2 min at most), a few seconds kept to write them down (a phone's
            // background run ends at its deadline)
            let end = t + budget.saturating_sub(Duration::from_secs(3));
            for part in missing.chunks(60) {
                let left = end.saturating_duration_since(Instant::now());
                if left.is_zero() || !translate::usable() {
                    break;
                }
                let _ = tokio::time::timeout(left, translate::translate(part, "fr")).await;
            }
            translate::flush();
            translate::stop();
        }
        (n, n - translate::missing(&missing).len())
    };
    let (img, cov, (asked, done)) = tokio::join!(images, covers, texts);
    log::info!("[news] preload: {img}/{} images, {cov} pictures from pages, {done}/{asked} texts translated, {} ms", urls.len(), t.elapsed().as_millis());
    json!({ "images": img, "imageCount": urls.len(), "covers": cov, "translated": done, "asked": asked, "french": fr })
}

// ------------------------------------------------------------------------------------------------ paragraphs
// The reader's paragraphs (Reader.tsx `paragraphs`): the story's HTML (feed.rs `sanitize` keeps p, h2–h4, ul, ol, li,
// b, strong, i, em, br, blockquote, a) parsed as the webview parses it (the HTML parser's rules for these tags: a block
// closes an open paragraph, an item an open item, an end tag closes up to its element when it is open), then walked:
// paragraphs, sub-heads and items give their whole text, lists are walked into, a <br> ends the loose text before it,
// other elements add their text to it.

#[derive(Default)]
struct Node {
    tag: String,
    text: String,
    kids: Vec<usize>,
}

/// JavaScript's `\s`.
fn js_space(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
}
/// `replace(/\s+/g, ' ').trim()`.
fn collapse(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for c in s.chars() {
        if js_space(c) {
            space = true;
        } else {
            if space && !out.is_empty() {
                out.push(' ');
            }
            space = false;
            out.push(c);
        }
    }
    out
}

fn decode(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    const NAMED: &[(&str, &str)] = &[
        ("amp", "&"), ("lt", "<"), ("gt", ">"), ("quot", "\""), ("apos", "'"), ("nbsp", "\u{a0}"), ("rsquo", "’"), ("lsquo", "‘"),
        ("ldquo", "“"), ("rdquo", "”"), ("mdash", "—"), ("ndash", "–"), ("hellip", "…"), ("euro", "€"), ("pound", "£"), ("yen", "¥"),
        ("cent", "¢"), ("copy", "©"), ("reg", "®"), ("trade", "™"), ("deg", "°"), ("plusmn", "±"), ("times", "×"), ("divide", "÷"),
        ("middot", "·"), ("bull", "•"), ("laquo", "«"), ("raquo", "»"), ("sbquo", "‚"), ("bdquo", "„"), ("prime", "′"), ("Prime", "″"),
        ("frac12", "½"), ("frac14", "¼"), ("frac34", "¾"), ("sect", "§"), ("para", "¶"), ("ensp", "\u{2002}"), ("emsp", "\u{2003}"),
        ("thinsp", "\u{2009}"), ("zwnj", "\u{200c}"), ("zwj", "\u{200d}"), ("shy", "\u{ad}"), ("eacute", "é"), ("egrave", "è"),
        ("ecirc", "ê"), ("agrave", "à"), ("aacute", "á"), ("acirc", "â"), ("ccedil", "ç"), ("ouml", "ö"), ("uuml", "ü"), ("auml", "ä"),
        ("oacute", "ó"), ("iacute", "í"), ("uacute", "ú"), ("ntilde", "ñ"), ("szlig", "ß"), ("Eacute", "É"),
    ];
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest[1..].find(|c: char| !c.is_ascii_alphanumeric() && c != '#').map(|e| e + 1).unwrap_or(rest.len());
        let name = &rest[1..end];
        let semi = rest[end..].starts_with(';');
        let got = if let Some(n) = name.strip_prefix('#') {
            let cp = if let Some(h) = n.strip_prefix(['x', 'X']) { u32::from_str_radix(h, 16).ok() } else { n.parse().ok() };
            // the parser's replacements: none for 0 and surrogates, the C1 controls read as Windows-1252
            cp.map(|c| match c {
                0 => '\u{fffd}',
                0x80 => '€',
                0x91 => '‘',
                0x92 => '’',
                0x93 => '“',
                0x94 => '”',
                0x96 => '–',
                0x97 => '—',
                0x85 => '…',
                _ => char::from_u32(c).unwrap_or('\u{fffd}'),
            })
            .map(|c| c.to_string())
        } else if semi {
            NAMED.iter().find(|(k, _)| *k == name).map(|(_, v)| v.to_string())
        } else {
            // the few the parser also takes without their semicolon
            ["amp", "lt", "gt", "quot", "nbsp"].contains(&name).then(|| NAMED.iter().find(|(k, _)| *k == name).unwrap().1.to_string())
        };
        match got {
            Some(g) => {
                out.push_str(&g);
                rest = &rest[end + usize::from(semi)..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

struct Tree {
    nodes: Vec<Node>,
    /// open elements, the body first
    open: Vec<usize>,
}
impl Tree {
    fn new() -> Self {
        Tree { nodes: vec![Node { tag: "body".into(), ..Default::default() }], open: vec![0] }
    }
    fn cur(&self) -> usize {
        *self.open.last().unwrap()
    }
    fn text(&mut self, t: &str) {
        if t.is_empty() {
            return;
        }
        let c = self.cur();
        // next to the last text: one text node (textContent is the same either way)
        if let Some(&last) = self.nodes[c].kids.last() {
            if self.nodes[last].tag.is_empty() {
                self.nodes[last].text.push_str(t);
                return;
            }
        }
        self.add("", t);
    }
    fn add(&mut self, tag: &str, text: &str) -> usize {
        let i = self.nodes.len();
        self.nodes.push(Node { tag: tag.into(), text: text.into(), kids: vec![] });
        let c = self.cur();
        self.nodes[c].kids.push(i);
        i
    }
    fn in_scope(&self, f: impl Fn(&str) -> bool, list_item: bool) -> Option<usize> {
        for (k, &i) in self.open.iter().enumerate().rev() {
            let t = self.nodes[i].tag.as_str();
            if f(t) {
                return Some(k);
            }
            // the scope's boundaries among the tags left
            if t == "body" || (list_item && (t == "ul" || t == "ol")) {
                return None;
            }
        }
        None
    }
    fn close_p(&mut self) {
        if let Some(k) = self.in_scope(|t| t == "p", false) {
            self.open.truncate(k);
        }
    }
    fn start(&mut self, tag: &str) {
        match tag {
            "br" => {
                self.add("br", "");
            }
            "p" | "ul" | "ol" | "blockquote" => {
                self.close_p();
                let i = self.add(tag, "");
                self.open.push(i);
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.close_p();
                if is_heading(&self.nodes[self.cur()].tag) {
                    self.open.pop();
                }
                let i = self.add(tag, "");
                self.open.push(i);
            }
            "li" => {
                if let Some(k) = self.in_scope(|t| t == "li", true) {
                    self.open.truncate(k);
                }
                self.close_p();
                let i = self.add(tag, "");
                self.open.push(i);
            }
            _ => {
                // b, strong, i, em, a (a new link closes an open one)
                if tag == "a" {
                    if let Some(k) = self.in_scope(|t| t == "a", false) {
                        self.open.truncate(k);
                    }
                }
                let i = self.add(tag, "");
                self.open.push(i);
            }
        }
    }
    fn end(&mut self, tag: &str) {
        match tag {
            "br" => self.start("br"),
            "p" => match self.in_scope(|t| t == "p", false) {
                Some(k) => self.open.truncate(k),
                // an end of paragraph with none open: an empty one
                None => {
                    self.add("p", "");
                }
            },
            "li" => {
                if let Some(k) = self.in_scope(|t| t == "li", true) {
                    self.open.truncate(k);
                }
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                if let Some(k) = self.in_scope(is_heading, false) {
                    self.open.truncate(k);
                }
            }
            _ => {
                if let Some(k) = self.in_scope(|t| t == tag, false) {
                    self.open.truncate(k);
                }
            }
        }
    }
    fn content(&self, i: usize, out: &mut String) {
        let n = &self.nodes[i];
        out.push_str(&n.text);
        for &k in &n.kids {
            self.content(k, out);
        }
    }
}
fn is_heading(t: &str) -> bool {
    matches!(t, "h1" | "h2" | "h3" | "h4" | "h5" | "h6")
}

/// The webview's tree of the story's HTML.
fn parse(html: &str) -> Tree {
    let mut tree = Tree::new();
    let mut rest = html;
    while !rest.is_empty() {
        let Some(i) = rest.find('<') else {
            tree.text(&decode(rest));
            break;
        };
        tree.text(&decode(&rest[..i]));
        rest = &rest[i..];
        let b = rest.as_bytes();
        if rest.starts_with("<!--") {
            rest = rest[4..].find("-->").map(|e| &rest[4 + e + 3..]).unwrap_or("");
        } else if b.len() > 1 && (b[1] == b'!' || b[1] == b'?') {
            rest = rest.find('>').map(|e| &rest[e + 1..]).unwrap_or("");
        } else if b.len() > 1 && (b[1].is_ascii_alphabetic() || (b[1] == b'/' && b.len() > 2 && b[2].is_ascii_alphabetic())) {
            let close = b[1] == b'/';
            let from = if close { 2 } else { 1 };
            let Some(e) = rest.find('>') else { break };
            let name: String = rest[from..e].chars().take_while(|c| !c.is_whitespace() && *c != '/').collect::<String>().to_ascii_lowercase();
            if close {
                tree.end(&name);
            } else {
                tree.start(&name);
            }
            rest = &rest[e + 1..];
        } else if rest.starts_with("</") {
            // "</" then no letter: a comment up to the next ">" ("</>" nothing)
            rest = rest.find('>').map(|e| &rest[e + 1..]).unwrap_or("");
        } else {
            tree.text("<");
            rest = &rest[1..];
        }
    }
    tree
}

/// The story's paragraphs as the reader makes them (Reader.tsx `paragraphs`): the keys of their translations.
pub fn paragraphs(s: &Story) -> Vec<String> {
    if s.content_html.is_empty() {
        let p = collapse(&s.summary);
        return if p.is_empty() { vec![] } else { vec![p] };
    }
    let tree = parse(&s.content_html);
    let mut out = vec![];
    let mut run = String::new();
    fn flush(run: &mut String, out: &mut Vec<String>) {
        let t = collapse(run);
        if !t.is_empty() {
            out.push(t);
        }
        run.clear();
    }
    fn walk(tree: &Tree, n: usize, run: &mut String, out: &mut Vec<String>) {
        for &c in &tree.nodes[n].kids {
            let k = &tree.nodes[c];
            match k.tag.as_str() {
                "" => run.push_str(&k.text),
                "br" => flush(run, out),
                "ul" | "ol" => {
                    flush(run, out);
                    walk(tree, c, run, out);
                }
                // the reader's P (and blockquote), H3 (h2–h4) and LI
                "p" | "blockquote" | "h1" | "h2" | "h3" | "h4" | "li" => {
                    flush(run, out);
                    let mut t = String::new();
                    tree.content(c, &mut t);
                    let t = collapse(&t);
                    if !t.is_empty() {
                        out.push(t);
                    }
                }
                _ => tree.content(c, run),
            }
        }
    }
    walk(&tree, 0, &mut run, &mut out);
    flush(&mut run, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn paras(html: &str) -> Vec<String> {
        paragraphs(&Story { content_html: html.into(), ..Default::default() })
    }

    #[test]
    fn split_as_the_reader() {
        assert_eq!(paras("<p>One &amp; two</p><p>Three&nbsp; four</p>"), ["One & two", "Three four"]);
        assert_eq!(paras("Loose <b>text</b><br>after<p>Para</p>tail"), ["Loose text", "after", "Para", "tail"]);
        assert_eq!(paras("<ul><li>A<li>B</ul><h2>Head</h2>"), ["A", "B", "Head"]);
        // a paragraph opened in a paragraph closes it; an item holds its paragraphs as one text
        assert_eq!(paras("<p>a<p>b</p><li><p>c</p><p>d</p></li>"), ["a", "b", "cd"]);
        // a paragraph inside bold text: the loose text
        assert_eq!(paras("<b><p>x</p></b>y<br>z"), ["xy", "z"]);
        // an end of paragraph alone ends the loose text
        assert_eq!(paras("a</p>b"), ["a", "b"]);
        assert_eq!(paras("x &lt; y <!-- c --> &#8217;s &#x2014; 3 < 4"), ["x < y ’s — 3 < 4"]);
        assert_eq!(paragraphs(&Story { summary: " A  summary ".into(), ..Default::default() }), ["A summary"]);
    }

    /// DW_PARAS_IN=<stories.json> (the feed's archive): each story's paragraphs as JSON lines {id, paras} on stdout, to
    /// compare with the webview's (tools: the reader's `paragraphs` run in WebKit).
    #[test]
    #[ignore]
    fn dump() {
        let Some(p) = std::env::var_os("DW_PARAS_IN") else { return };
        let a: Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
        for o in a.as_array().unwrap() {
            let s = Story { id: o["id"].as_str().unwrap_or("").into(), content_html: o["c"].as_str().unwrap_or("").into(), summary: o["s"].as_str().unwrap_or("").into(), ..Default::default() };
            println!("{}", json!({ "id": s.id, "paras": paragraphs(&s) }));
        }
    }
}
