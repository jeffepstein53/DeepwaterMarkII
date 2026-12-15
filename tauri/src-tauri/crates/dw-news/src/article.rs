//! Full articles for the News Feed reader, and the stories' preview pictures: the story's page is fetched (through the
//! app's HTTP client, paced per site; only sites a source declares; the site's robots.txt obeyed, robots.rs) and its
//! readable part extracted, readability-style: the paragraphs are scored, the block holding most of the article's
//! text is kept with its siblings, navigation, ads, scripts, cookie banners and related links are left out. Nothing of
//! the page is passed on as it is: the result is HTML written here from a short list of tags (p, h3, lists, quotes,
//! pre, figures, emphasis, links), its text escaped, pictures as `img data-src` (the page loads them through
//! `feed.image`, which hands back data: URLs: the window's CSP lets no remote picture in).
//! A page is read once: the result is kept in memory and on disk (`paths::cache("news/articles")`), 7 days when read,
//! a day when the site refused, minutes after a network failure.
use crate::feed::{self, Story};
use crate::robots;
use chrono::{DateTime, Utc};
use dom_query::{Document, NodeId, NodeRef};
use dw_core::{net, paths, sources};
use parking_lot::Mutex;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// How much of the article the reader shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    /// The article's text, read from its page.
    Full,
    /// Part of it: a subscribers' article (its opening only), or less text on the page than expected.
    Partial,
    /// Not read: the feed's text is shown.
    #[default]
    Failed,
    /// The feed itself carries the whole article: its text is shown, no page fetched.
    Feed,
}

/// Why an article is partial or failed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Reason {
    #[default]
    None,
    /// The site's robots.txt closes the page to programs.
    Robots,
    /// The site refused the request (401, 403, 429, a challenge page).
    Blocked,
    /// A subscribers' article.
    Paywall,
    /// The page holds less text than the feed's summary.
    Short,
    /// No article text found on the page (a page built by scripts, a headline-only page).
    NoText,
    NotFound,
    /// Network error or timeout (tried again a few minutes later).
    Network,
    /// The link leads to a site no source declares (Yahoo Finance's links to other publishers).
    OtherSite,
    /// Not an HTML page.
    NotHtml,
    /// The site sent a consent page instead of the article.
    Consent,
}

/// What a story's page gave.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    /// The page was fetched and read (its text may still be short).
    pub ok: bool,
    pub reason: Reason,
    /// The article as whitelisted HTML (see the module's comment).
    pub html: String,
    pub words: usize,
    /// Marked as a subscribers' article (schema.org isAccessibleForFree false, a paywall block).
    pub paywall: bool,
    /// The page's preview picture (og:image), unless a site-wide default (a logo, a generic banner).
    pub image: String,
    pub site: String,
    pub author: String,
    /// The address read, after redirects.
    pub url: String,
    pub fetched: Option<DateTime<Utc>>,
}

/// The article as the reader shows it.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Article {
    pub status: Status,
    pub reason: Reason,
    /// Whitelisted HTML to show; empty: the reader shows the feed's summary.
    pub html: String,
    pub words: usize,
    pub image: String,
    pub site: String,
    pub author: String,
    /// The site's host (for "read on …").
    pub host: String,
    pub fetched: Option<DateTime<Utc>>,
}

// ------------------------------------------------------------------------------------------------ the reader's article
/// Words of a text.
fn words(s: &str) -> usize {
    s.split_whitespace().filter(|w| w.chars().any(|c| c.is_alphanumeric())).count()
}

/// The feed's own text is the whole article from this many words (investingLive's feed carries the full body).
const FEED_FULL_WORDS: usize = 150;
/// A subscribers' article: its opening only, about this many words (what the publisher shows anyone).
const TEASER_WORDS: usize = 90;

/// The article of a story for the reader (a reader waits: ahead of the site's other queued requests).
pub async fn read(id: &str) -> Option<Article> {
    let story = feed::find(id)?;
    let feed_words = words(&feed::plain(&story.content_html));
    let host = url::Url::parse(&story.link).ok().and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_string())).unwrap_or_default();
    if feed_words >= FEED_FULL_WORDS {
        return Some(Article { status: Status::Feed, html: story.content_html.clone(), words: feed_words, image: story.image.clone(), host, ..Default::default() });
    }
    let page = page(&story.link, true).await;
    if !page.image.is_empty() {
        feed::set_image(&story.id, &page.image);
    }
    Some(decide(&story, &page, feed_words, host))
}

/// What the reader shows from a page: the article when the page gave more than the feed, else the feed's text.
fn decide(story: &Story, page: &Page, feed_words: usize, host: String) -> Article {
    let summary_words = words(&story.summary);
    let base = Article { image: if story.image.is_empty() { page.image.clone() } else { story.image.clone() }, site: page.site.clone(), author: page.author.clone(), host, fetched: page.fetched, ..Default::default() };
    let feed_text = |status: Status, reason: Reason| Article { status, reason, html: story.content_html.clone(), words: feed_words, ..base.clone() };
    if !page.ok {
        return feed_text(Status::Failed, page.reason);
    }
    if page.paywall {
        let (html, n) = teaser(&page.html, TEASER_WORDS);
        return if n > feed_words.max(summary_words) { Article { status: Status::Partial, reason: Reason::Paywall, html, words: n, ..base } } else { feed_text(Status::Failed, Reason::Paywall) };
    }
    if page.words >= 40 && page.words >= summary_words {
        return Article { status: Status::Full, html: page.html.clone(), words: page.words, ..base };
    }
    if page.words > feed_words.max(summary_words) {
        return Article { status: Status::Partial, reason: Reason::Short, html: page.html.clone(), words: page.words, ..base };
    }
    feed_text(Status::Failed, if page.words == 0 { Reason::NoText } else { Reason::Short })
}

/// The opening of an article: its first blocks, up to about `max` words.
fn teaser(html: &str, max: usize) -> (String, usize) {
    static END: OnceLock<Regex> = OnceLock::new();
    let end = END.get_or_init(|| Regex::new(r"</(p|h3|ul|ol|blockquote|pre|figure)>").unwrap());
    let (mut n, mut cut) = (0, 0);
    for m in end.find_iter(html) {
        n += words(&feed::plain(&html[cut..m.end()]));
        cut = m.end();
        if n >= max {
            break;
        }
    }
    (html[..cut].to_string(), n)
}

/// The preview picture of a story: the feed's, else its page's og:image (fetched behind the site's other requests,
/// kept with the story). None when the page has none or cannot be read.
pub async fn cover(id: &str) -> Option<String> {
    let story = feed::find(id)?;
    if !story.image.is_empty() {
        return Some(story.image);
    }
    let page = page(&story.link, false).await;
    if page.image.is_empty() {
        return None;
    }
    feed::set_image(&story.id, &page.image);
    Some(page.image.clone())
}

// ------------------------------------------------------------------------------------------------ pages, cached
/// How long a page's result is kept: read, 7 days; refused by the site, a day; a network failure, 10 minutes (memory
/// only).
fn keep_for(p: &Page) -> Duration {
    match (p.ok, p.reason) {
        (true, _) => Duration::from_secs(7 * 86_400),
        (false, Reason::Network) => Duration::from_secs(600),
        _ => Duration::from_secs(86_400),
    }
}
const MEMORY_PAGES: usize = 300;
const DISK_DAYS: u64 = 7;
const DISK_BYTES: u64 = 96 << 20;

type Memory = (VecDeque<String>, HashMap<String, (DateTime<Utc>, Arc<Page>)>);
fn memory() -> &'static Mutex<Memory> {
    static M: OnceLock<Mutex<Memory>> = OnceLock::new();
    M.get_or_init(Default::default)
}
fn remember(url: &str, until: DateTime<Utc>, p: Arc<Page>) {
    let mut m = memory().lock();
    let (order, map) = &mut *m;
    if map.insert(url.to_string(), (until, p)).is_none() {
        order.push_back(url.to_string());
    }
    while order.len() > MEMORY_PAGES {
        if let Some(old) = order.pop_front() {
            map.remove(&old);
        }
    }
}
fn recalled(url: &str) -> Option<Arc<Page>> {
    let m = memory().lock();
    m.1.get(url).filter(|(until, _)| *until > Utc::now()).map(|(_, p)| p.clone())
}

fn dir() -> std::path::PathBuf {
    paths::cache("news/articles")
}
fn file(url: &str) -> std::path::PathBuf {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in url.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
    }
    dir().join(format!("{h:016x}.json"))
}
#[derive(Serialize, Deserialize)]
struct OnDisk {
    url: String,
    until: DateTime<Utc>,
    page: Page,
}
fn from_disk(url: &str) -> Option<(DateTime<Utc>, Page)> {
    let d: OnDisk = serde_json::from_slice(&std::fs::read(file(url)).ok()?).ok()?;
    (d.url == url && d.until > Utc::now()).then_some((d.until, d.page))
}
fn to_disk(url: &str, until: DateTime<Utc>, page: &Page) {
    let d = OnDisk { url: url.to_string(), until, page: page.clone() };
    if let Ok(b) = serde_json::to_vec(&d) {
        let _ = paths::write_atomic(&file(url), &b);
    }
}
/// Old pages removed: past DISK_DAYS, then the oldest past DISK_BYTES (blocking: file system work).
pub fn prune() {
    let Ok(rd) = std::fs::read_dir(dir()) else { return };
    let now = std::time::SystemTime::now();
    let mut files: Vec<(std::time::SystemTime, u64, std::path::PathBuf)> = vec![];
    for e in rd.flatten() {
        let Ok(m) = e.metadata() else { continue };
        let t = m.modified().unwrap_or(now);
        if now.duration_since(t).map(|d| d.as_secs() > DISK_DAYS * 86_400).unwrap_or(false) {
            let _ = std::fs::remove_file(e.path());
            continue;
        }
        files.push((t, m.len(), e.path()));
    }
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort_by_key(|f| f.0);
    for (_, n, p) in files {
        if total <= DISK_BYTES {
            break;
        }
        let _ = std::fs::remove_file(p);
        total -= n;
    }
}

/// A story's page, read once (the reader and the cards' pictures asking at once share one download).
pub async fn page(url: &str, urgent: bool) -> Arc<Page> {
    if let Some(p) = recalled(url) {
        return p;
    }
    let _turn = feed::flight(&format!("article:{url}")).await;
    if let Some(p) = recalled(url) {
        return p;
    }
    let u = url.to_string();
    if let Some((until, p)) = tokio::task::spawn_blocking(move || from_disk(&u)).await.ok().flatten() {
        let p = Arc::new(p);
        remember(url, until, p.clone());
        return p;
    }
    let p = fetch_page(url, urgent).await;
    let until = Utc::now() + chrono::Duration::from_std(keep_for(&p)).unwrap_or_default();
    if p.reason != Reason::Network {
        let (u, q) = (url.to_string(), p.clone());
        tokio::task::spawn_blocking(move || to_disk(&u, until, &q));
    }
    let p = Arc::new(p);
    remember(url, until, p.clone());
    p
}

/// The most an article page may weigh (decoded).
const PAGE_MAX_BYTES: u64 = 6 << 20;

/// A site that refused us (401, 403, 429: a bot wall, a ban on our user agent) is left alone this long: its other
/// stories are not asked for meanwhile (never retried around a block).
const BLOCKED_HOST_SEC: i64 = 6 * 3600;
fn blocked_hosts() -> &'static Mutex<HashMap<String, DateTime<Utc>>> {
    static B: OnceLock<Mutex<HashMap<String, DateTime<Utc>>>> = OnceLock::new();
    B.get_or_init(Default::default)
}
fn host_blocked(host: &str) -> bool {
    blocked_hosts().lock().get(host).map(|t| *t > Utc::now()).unwrap_or(false)
}
fn block_host(host: &str) {
    blocked_hosts().lock().insert(host.to_string(), Utc::now() + chrono::Duration::seconds(BLOCKED_HOST_SEC));
}

async fn fetch_page(link: &str, urgent: bool) -> Page {
    let fail = |reason: Reason| Page { reason, fetched: Some(Utc::now()), url: link.to_string(), ..Default::default() };
    let Ok(u) = url::Url::parse(link) else { return fail(Reason::NotFound) };
    let host = u.host_str().unwrap_or("").to_ascii_lowercase();
    // only the sites the app declares (the feeds' publishers): a link in a feed could name any address
    if !matches!(u.scheme(), "http" | "https") || sources::for_host(&host).is_none() {
        return fail(Reason::OtherSite);
    }
    if host_blocked(&host) {
        return fail(Reason::Blocked);
    }
    match robots::check(&u, urgent).await {
        Ok(()) => {}
        Err(robots::Refusal::Disallowed) => return fail(Reason::Robots),
        Err(robots::Refusal::Blocked) => {
            block_host(&host);
            return fail(Reason::Blocked);
        }
        Err(robots::Refusal::Unreachable(_)) => return fail(Reason::Network),
    }
    let mut req = net::Request::get(link)
        .header("Accept", "text/html,application/xhtml+xml")
        .header("Accept-Language", "en")
        .no_store()
        .stale_on_error(false)
        .max_body(PAGE_MAX_BYTES)
        .priority(urgent);
    if !urgent {
        req = req.background("news/news-feed#covers");
    }
    let rep = net::fetch(req).await;
    if !rep.ok() {
        let reason = match rep.status {
            401 | 402 | 403 | 429 | 451 => Reason::Blocked,
            503 if rep.retry_after_sec.is_some() => Reason::Blocked,
            404 | 410 => Reason::NotFound,
            _ => Reason::Network,
        };
        if reason == Reason::Blocked {
            block_host(&host);
        }
        return fail(reason);
    }
    let ct = rep.content_type.to_ascii_lowercase();
    if !ct.is_empty() && !ct.contains("html") {
        return fail(Reason::NotHtml);
    }
    let final_url = if rep.final_url.is_empty() { link.to_string() } else { rep.final_url.clone() };
    let fhost = url::Url::parse(&final_url).ok().and_then(|x| x.host_str().map(str::to_ascii_lowercase)).unwrap_or_default();
    if fhost.contains("consent") || fhost.starts_with("guce.") {
        return fail(Reason::Consent);
    }
    let body = rep.body.clone();
    let fu = final_url.clone();
    let x = tokio::task::spawn_blocking(move || extract(&String::from_utf8_lossy(&body), &fu)).await.unwrap_or_default();
    Page { ok: true, reason: if x.words == 0 { Reason::NoText } else { Reason::None }, html: x.html, words: x.words, paywall: x.paywall, image: x.image, site: x.site,
        author: x.author, url: final_url, fetched: Some(Utc::now()) }
}

// ------------------------------------------------------------------------------------------------ extraction
/// What `extract` finds in a page.
#[derive(Clone, Debug, Default)]
pub struct Extracted {
    pub html: String,
    pub words: usize,
    pub paywall: bool,
    pub image: String,
    pub site: String,
    pub author: String,
    pub title: String,
}

fn rx(p: &str) -> Regex {
    Regex::new(p).unwrap()
}
/// Class and id of blocks that are not the article (readability's "unlikely candidates", with consent, newsletters,
/// paywall boxes, recirculation widgets).
fn unlikely() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        rx(r"-ad-|\bads?\b|adslot|advert|banner|breadcrumb|combx|comment|community|cookie|consent|cover-wrap|disqus|extra|footer|gdpr|header|legends|menu|related|remark|replies|rss|shoutbox|sidebar|skyscraper|social|sponsor|supplemental|ad-break|agegate|pagination|pager|popup|modal|newsletter|subscri|signup|sign-up|promo|share|outbrain|taboola|recirc|trending|most-?popular|recommend|toolbar|\bnav|masthead|byline|login|signin|paywall|upsell|offer-|carousel|tooltip|disclaimer-hidden|print-only")
    })
}
fn maybe() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| rx(r"and|article|body|column|content|main|shadow|story|entry|post|text|prose"))
}
fn positive() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| rx(r"article|body|content|entry|hentry|h-entry|main|page|pagination|post|text|blog|story|prose"))
}
fn negative() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| rx(r"-ad-|hidden|^hid$| hid$| hid |^hid |banner|combx|comment|com-|contact|footer|gdpr|masthead|media|meta|outbrain|promo|related|scroll|share|shoutbox|sidebar|skyscraper|sponsor|shopping|tags|widget|newsletter|recommend|trending"))
}
/// Paragraphs that are the page's furniture, not the article (short ones only).
fn boilerplate() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        rx(r"(?i)^\W*(advertisement|ad|sponsored( content)?|read more|read next|related( articles| stories| coverage)?:?|see also|more from|sign up|subscribe|click here|follow us|share this|watch:|listen:|recommended|most popular|copyright|©|all rights reserved|story continues|continue reading|download the app|get the app|this article was|image source|photo:|getty images|trending)\b|(getty images|reuters|afp|ap photo|shutterstock|bloomberg)\W*$")
    })
}
/// Captions and credits of pictures (kept only inside a figure written out with its picture).
fn caption() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| rx(r"caption|credit"))
}
fn generic_image() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| rx(r"(?i)default|logo|placeholder|fallback|need-to-know|blank\.|spacer|1x1|pixel|avatar|favicon|sprite|icon"))
}

fn tag(n: &NodeRef) -> String {
    n.node_name().map(|t| t.to_ascii_lowercase()).unwrap_or_default()
}
fn class_id(n: &NodeRef) -> String {
    format!("{} {}", n.attr("class").unwrap_or_default(), n.attr("id").unwrap_or_default()).to_ascii_lowercase()
}
/// Length of a text with its runs of white space counted as one.
fn text_len(s: &str) -> usize {
    let mut n = 0;
    let mut space = true;
    for c in s.chars() {
        if c.is_whitespace() {
            if !space {
                n += 1;
            }
            space = true;
        } else {
            n += 1;
            space = false;
        }
    }
    n
}

#[derive(Clone, Copy, Default)]
struct Stats {
    /// Text, its part inside links, its part inside paragraphs.
    text: usize,
    links: usize,
    ptext: usize,
    images: usize,
}
fn stats(n: &NodeRef, m: &mut HashMap<NodeId, Stats>) -> Stats {
    if n.is_text() {
        return Stats { text: text_len(&n.text()), ..Default::default() };
    }
    if !n.is_element() && !n.is_document() {
        return Stats::default();
    }
    let mut s = Stats::default();
    for c in n.children() {
        let x = stats(&c, m);
        s.text += x.text;
        s.links += x.links;
        s.ptext += x.ptext;
        s.images += x.images;
    }
    match tag(n).as_str() {
        "a" => s.links = s.text,
        "p" | "pre" => s.ptext = s.text.saturating_sub(s.links),
        "img" => s.images += 1,
        _ => {}
    }
    m.insert(n.id, s);
    s
}
fn link_density(s: &Stats) -> f64 {
    if s.text == 0 { 0.0 } else { s.links as f64 / s.text as f64 }
}

const BLOCKS: &[&str] = &["address", "article", "aside", "blockquote", "dd", "div", "dl", "dt", "fieldset", "figure", "footer", "form", "h1", "h2", "h3", "h4", "h5", "h6", "header", "hr", "li", "main", "nav", "ol", "p", "pre", "section", "table", "ul"];
fn has_block_child(n: &NodeRef) -> bool {
    n.element_children().iter().any(|c| BLOCKS.contains(&tag(c).as_str()))
}

/// The page's metadata: (og / twitter / schema.org) picture, site name, author, title, paywall flag; the JSON-LD
/// article body (a fallback when the page's own blocks hold no text).
struct Meta {
    image: String,
    site: String,
    author: String,
    title: String,
    paywall: bool,
    ld_body: String,
}
fn meta(doc: &Document, base: &url::Url) -> Meta {
    let mut m = Meta { image: String::new(), site: String::new(), author: String::new(), title: String::new(), paywall: false, ld_body: String::new() };
    let mut images: Vec<String> = vec![];
    for n in doc.select("meta").nodes() {
        let key = n.attr("property").or_else(|| n.attr("name")).or_else(|| n.attr("itemprop")).unwrap_or_default().to_ascii_lowercase();
        let v = n.attr("content").unwrap_or_default().trim().to_string();
        if v.is_empty() {
            continue;
        }
        match key.as_str() {
            "og:image" | "og:image:secure_url" | "og:image:url" | "twitter:image" | "twitter:image:src" | "image" => images.push(v),
            "og:site_name" if m.site.is_empty() => m.site = v,
            "og:title" if m.title.is_empty() => m.title = v,
            "author" | "article:author" | "byl" | "parsely-author" | "sailthru.author" if m.author.is_empty() && !v.starts_with("http") => m.author = v,
            _ => {}
        }
    }
    for n in doc.select("link[rel=image_src]").nodes() {
        if let Some(h) = n.attr("href") {
            images.push(h.to_string());
        }
    }
    for n in doc.select("script[type='application/ld+json']").nodes() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&n.text()) else { continue };
        let mut stack = vec![v];
        while let Some(v) = stack.pop() {
            match v {
                serde_json::Value::Array(a) => stack.extend(a),
                serde_json::Value::Object(o) => {
                    let ty = o.get("@type").map(|t| t.to_string()).unwrap_or_default();
                    if ty.contains("Article") || ty.contains("BlogPosting") || ty.contains("Report") {
                        let free = o.get("isAccessibleForFree");
                        if free.map(|f| f == &serde_json::json!(false) || f.as_str().map(|s| s.eq_ignore_ascii_case("false")).unwrap_or(false)).unwrap_or(false) {
                            m.paywall = true;
                        }
                        if let Some(b) = o.get("articleBody").and_then(|b| b.as_str()) {
                            if b.len() > m.ld_body.len() {
                                m.ld_body = b.to_string();
                            }
                        }
                        if m.author.is_empty() {
                            let a = o.get("author").map(|a| if a.is_array() { a[0].clone() } else { a.clone() });
                            if let Some(name) = a.as_ref().and_then(|a| a.get("name").and_then(|x| x.as_str()).or_else(|| a.as_str())) {
                                m.author = name.trim().to_string();
                            }
                        }
                    }
                    if let Some(g) = o.get("@graph") {
                        stack.push(g.clone());
                    }
                }
                _ => {}
            }
        }
    }
    m.image = images.iter().filter_map(|i| base.join(&crate::feed::decode_entities(i)).ok()).find(|u| matches!(u.scheme(), "http" | "https") && !generic_image().is_match(u.as_str())).map(|u| u.to_string()).unwrap_or_default();
    m
}

/// The readable article of an HTML page at `base` (see the module's comment).
pub fn extract(html: &str, base: &str) -> Extracted {
    let Ok(base) = url::Url::parse(base) else { return Extracted::default() };
    let doc = Document::from(html);
    let meta = meta(&doc, &base);
    let paywall_box = doc.select("[class*=paywall], [id*=paywall], [data-testid*=paywall], .piano-offer, .tp-container-inner").length() > 0;
    let Some(body) = doc.body() else { return Extracted::default() };

    // 1. what is never the article
    for n in body.descendants() {
        if !n.is_element() {
            if n.is_comment() {
                n.remove_from_parent();
            }
            continue;
        }
        let t = tag(&n);
        let drop_tag = matches!(t.as_str(), "script" | "style" | "noscript" | "iframe" | "svg" | "button" | "input" | "select" | "textarea" | "object" | "embed" | "video"
            | "audio" | "canvas" | "template" | "dialog" | "link" | "meta" | "map" | "math");
        let role = n.attr("role").unwrap_or_default().to_ascii_lowercase();
        let style = n.attr("style").unwrap_or_default().replace(' ', "").to_ascii_lowercase();
        let hidden = n.has_attr("hidden") || n.attr("aria-hidden").map(|v| v.as_ref() == "true").unwrap_or(false) || style.contains("display:none") || style.contains("visibility:hidden")
            || matches!(role.as_str(), "navigation" | "banner" | "contentinfo" | "complementary" | "dialog" | "alertdialog" | "search" | "menu" | "menubar" | "toolbar");
        if drop_tag || hidden {
            n.remove_from_parent();
        }
    }
    let mut st: HashMap<NodeId, Stats> = HashMap::new();
    let all = stats(&body, &mut st);
    for n in body.descendants() {
        if !n.is_element() {
            continue;
        }
        let t = tag(&n);
        if matches!(t.as_str(), "html" | "body" | "article" | "main" | "a") {
            continue;
        }
        let ci = class_id(&n);
        let furniture = matches!(t.as_str(), "nav" | "aside" | "footer" | "header" | "form");
        let unlikely_block = !ci.trim().is_empty() && unlikely().is_match(&ci) && !maybe().is_match(&ci);
        if !(furniture || unlikely_block) {
            continue;
        }
        // never a block holding a good part of the page's paragraphs (a whole page inside one <form>, an article whose
        // class names its sidebar layout)
        let s = st.get(&n.id).copied().unwrap_or_default();
        if s.ptext * 3 >= all.ptext.max(1) && s.ptext > 400 {
            continue;
        }
        n.remove_from_parent();
    }

    // 2. the paragraphs scored, their ancestors credited (readability's grabArticle)
    st.clear();
    stats(&body, &mut st);
    let mut score: HashMap<NodeId, f64> = HashMap::new();
    let init = |n: &NodeRef| -> f64 {
        let base = match tag(n).as_str() {
            "div" | "article" | "main" | "section" => 5.0,
            "pre" | "td" | "blockquote" => 3.0,
            "address" | "ol" | "ul" | "dl" | "dd" | "dt" | "li" | "form" => -3.0,
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "th" => -5.0,
            _ => 0.0,
        };
        let ci = class_id(n);
        let w = if negative().is_match(&ci) { -25.0 } else { 0.0 } + if positive().is_match(&ci) { 25.0 } else { 0.0 };
        base + w + if n.attr("itemprop").map(|v| v.contains("articleBody")).unwrap_or(false) { 30.0 } else { 0.0 }
    };
    for n in body.descendants() {
        if !n.is_element() {
            continue;
        }
        let t = tag(&n);
        let para = matches!(t.as_str(), "p" | "pre" | "td") || (matches!(t.as_str(), "div" | "section") && !has_block_child(&n));
        if !para {
            continue;
        }
        let text = n.text();
        let len = text_len(&text);
        if len < 25 {
            continue;
        }
        let sc = 1.0 + text.matches(',').count() as f64 + (len as f64 / 100.0).min(3.0);
        let mut a = n.parent();
        let mut level = 0;
        while let Some(p) = a {
            if !p.is_element() || level >= 5 {
                break;
            }
            let div = match level {
                0 => 1.0,
                1 => 2.0,
                l => l as f64 * 3.0,
            };
            *score.entry(p.id).or_insert_with(|| init(&p)) += sc / div;
            a = p.parent();
            level += 1;
        }
    }
    let final_score = |id: &NodeId, s: f64| s * (1.0 - st.get(id).map(link_density).unwrap_or(0.0));
    let top = score.iter().map(|(id, s)| (*id, final_score(id, *s))).max_by(|a, b| a.1.total_cmp(&b.1));

    // 3. the best block and its siblings that belong with it
    let mut parts: Vec<NodeRef> = vec![];
    if let Some((top_id, top_score)) = top {
        let top = NodeRef::new(top_id, body.tree);
        let threshold = (top_score * 0.2).max(10.0);
        let top_class = top.attr("class").unwrap_or_default().to_string();
        match top.parent() {
            Some(parent) if tag(&parent) != "html" => {
                for s in parent.element_children() {
                    if s.id == top_id {
                        parts.push(s);
                        continue;
                    }
                    let mut sc = score.get(&s.id).map(|x| final_score(&s.id, *x)).unwrap_or(0.0);
                    if !top_class.is_empty() && s.attr("class").map(|c| c.as_ref() == top_class).unwrap_or(false) {
                        sc += top_score * 0.2;
                    }
                    let ok = sc >= threshold || {
                        let x = st.get(&s.id).copied().unwrap_or_default();
                        let ld = link_density(&x);
                        tag(&s) == "p" && ((x.text > 80 && ld < 0.25) || (x.text > 0 && x.text <= 80 && ld == 0.0 && s.text().trim_end().ends_with('.')))
                    };
                    if ok {
                        parts.push(s);
                    }
                }
            }
            _ => parts.push(top),
        }
    }

    // 4. written out from the whitelist
    let og_path = url::Url::parse(&meta.image).ok().map(|u| u.path().to_string()).unwrap_or_default();
    let mut out = Out { html: String::new(), words: 0, images: 0, base: base.clone(), og_path, title: meta.title.to_lowercase(), in_figure: false, in_pre: false };
    for p in &parts {
        emit(p, &mut out, &st);
    }
    // the JSON-LD body when the page's blocks are built by scripts
    if out.words < 80 && words(&meta.ld_body) > out.words.max(40) * 2 {
        out.html.clear();
        out.words = 0;
        for para in meta.ld_body.split('\n').map(str::trim).filter(|p| !p.is_empty()) {
            out.html.push_str("<p>");
            out.html.push_str(&escape(&feed::decode_entities(para)));
            out.html.push_str("</p>");
            out.words += words(para);
        }
    }
    Extracted { html: out.html.trim().to_string(), words: out.words, paywall: meta.paywall || paywall_box, image: meta.image, site: meta.site, author: meta.author, title: meta.title }
}

struct Out {
    html: String,
    words: usize,
    images: usize,
    base: url::Url,
    /// The page's preview picture (shown above the article): not repeated inside it.
    og_path: String,
    title: String,
    in_figure: bool,
    in_pre: bool,
}
const MAX_IMAGES: usize = 8;

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The picture of an <img>: its real address when lazy-loaded (data-src …), else src, else the largest srcset entry.
fn img_url(n: &NodeRef, base: &url::Url) -> Option<url::Url> {
    let usable = |v: &str| !v.trim().is_empty() && !v.trim_start().starts_with("data:");
    let mut cand: Option<String> = ["data-src", "data-lazy-src", "data-original", "data-url", "src"].iter().find_map(|a| n.attr(a).map(|v| v.to_string()).filter(|v| usable(v)));
    if cand.is_none() {
        let mut sets: Vec<String> = ["data-srcset", "srcset"].iter().filter_map(|a| n.attr(a).map(|v| v.to_string())).collect();
        if let Some(p) = n.parent().filter(|p| tag(p) == "picture") {
            for s in p.element_children() {
                if tag(&s) == "source" {
                    if let Some(v) = s.attr("srcset") {
                        sets.push(v.to_string());
                    }
                }
            }
        }
        // "url 640w, url 1280w": the widest
        cand = sets.iter().find_map(|set| {
            set.split(',').filter_map(|c| {
                let mut it = c.split_whitespace();
                let u = it.next()?.to_string();
                let w = it.next().and_then(|d| d.trim_end_matches(['w', 'x']).parse::<f64>().ok()).unwrap_or(1.0);
                Some((w, u))
            }).filter(|(_, u)| usable(u)).max_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
        });
    }
    let u = base.join(&crate::feed::decode_entities(cand?.trim())).ok()?;
    matches!(u.scheme(), "http" | "https").then_some(u)
}

fn emit_img(n: &NodeRef, o: &mut Out) {
    if o.images >= MAX_IMAGES {
        return;
    }
    let Some(u) = img_url(n, &o.base) else { return };
    let dim = |a: &str| n.attr(a).and_then(|v| v.trim_end_matches("px").parse::<u32>().ok());
    let (w, h) = (dim("width"), dim("height"));
    // icons, logos, tracking pixels, the picture already shown above the article
    if w.map(|w| w < 120).unwrap_or(false) || h.map(|h| h < 80).unwrap_or(false) {
        return;
    }
    let ci = format!("{} {}", class_id(n), n.attr("alt").unwrap_or_default().to_ascii_lowercase());
    if generic_image().is_match(u.as_str()) || ci.contains("logo") || ci.contains("icon") || ci.contains("avatar") || (!o.og_path.is_empty() && u.path() == o.og_path) {
        return;
    }
    o.images += 1;
    let alt = crate::util::simplified(&n.attr("alt").unwrap_or_default());
    let mut s = format!("<img data-src=\"{}\" alt=\"{}\"", escape(u.as_str()), escape(&alt));
    if let (Some(w), Some(h)) = (w, h) {
        s.push_str(&format!(" data-w=\"{w}\" data-h=\"{h}\""));
    }
    s.push('>');
    if o.in_figure {
        o.html.push_str(&s);
    } else {
        o.html.push_str(&format!("<figure>{s}</figure>"));
    }
}

/// Writes a node of the article from the whitelist (see the module's comment).
fn emit(n: &NodeRef, o: &mut Out, st: &HashMap<NodeId, Stats>) {
    if n.is_text() {
        let t = n.text();
        if o.in_pre {
            o.html.push_str(&escape(&t));
        } else {
            let mut s = String::with_capacity(t.len());
            let mut space = false;
            for c in t.chars() {
                if c.is_whitespace() {
                    space = true;
                } else {
                    if space {
                        s.push(' ');
                    }
                    space = false;
                    s.push(c);
                }
            }
            if space {
                s.push(' ');
            }
            o.html.push_str(&escape(&s));
        }
        o.words += words(&t);
        return;
    }
    if !n.is_element() {
        return;
    }
    let t = tag(n);
    let s = st.get(&n.id).copied().unwrap_or_default();
    let ld = link_density(&s);
    // the title is shown above the article; the caption and credit of a picture left out (the one shown above it)
    if t == "h1" || (matches!(t.as_str(), "h2" | "h3" | "h4") && !o.title.is_empty() && crate::util::simplified(&n.text()).to_lowercase() == o.title) {
        return;
    }
    if !o.in_figure && t != "figure" && t != "a" && caption().is_match(&class_id(n)) {
        return;
    }
    match t.as_str() {
        "img" => return emit_img(n, o),
        "br" => {
            o.html.push_str("<br>");
            return;
        }
        "hr" | "source" => return,
        _ => {}
    }
    // blocks of links (related stories, tag lists), empty blocks
    let container = matches!(t.as_str(), "div" | "section" | "ul" | "ol" | "table" | "aside" | "figure" | "span" | "article" | "header" | "dl");
    if container && s.text < 25 && s.images == 0 {
        return;
    }
    if container && s.images == 0 && ((ld > 0.5 && s.text < 600) || (matches!(t.as_str(), "ul" | "ol") && ld > 0.6)) {
        return;
    }
    if matches!(t.as_str(), "p" | "li" | "h2" | "h3" | "h4" | "h5" | "h6") {
        let text = crate::util::simplified(&n.text());
        if text.chars().count() < 140 && boilerplate().is_match(&text) {
            return;
        }
        if t == "p" && ld > 0.6 && s.text < 200 {
            return;
        }
    }
    let (open, close): (String, &str) = match t.as_str() {
        "p" => ("<p>".into(), "</p>"),
        "h2" | "h3" | "h4" | "h5" | "h6" => ("<h3>".into(), "</h3>"),
        "ul" => ("<ul>".into(), "</ul>"),
        "ol" => ("<ol>".into(), "</ol>"),
        "li" => ("<li>".into(), "</li>"),
        "blockquote" => ("<blockquote>".into(), "</blockquote>"),
        "pre" => ("<pre>".into(), "</pre>"),
        "figure" => ("<figure>".into(), "</figure>"),
        "figcaption" if o.in_figure => ("<figcaption>".into(), "</figcaption>"),
        "figcaption" | "caption" => ("<p>".into(), "</p>"),
        "tr" => ("<p>".into(), "</p>"),
        "td" | "th" => (String::new(), " "),
        "b" | "strong" => ("<b>".into(), "</b>"),
        "i" | "em" => ("<i>".into(), "</i>"),
        "sub" => ("<sub>".into(), "</sub>"),
        "sup" => ("<sup>".into(), "</sup>"),
        "code" => ("<code>".into(), "</code>"),
        "a" => match n.attr("href").and_then(|h| o.base.join(h.trim()).ok()).filter(|u| matches!(u.scheme(), "http" | "https")) {
            Some(u) => (format!("<a href=\"{}\">", escape(u.as_str())), "</a>"),
            None => (String::new(), ""),
        },
        // a block of text with no block inside: a paragraph
        "div" | "section" if !has_block_child(n) && s.text >= 25 => ("<p>".into(), "</p>"),
        _ => (String::new(), ""),
    };
    let start = o.html.len();
    let words0 = o.words;
    let images0 = o.images;
    let (fig, pre) = (o.in_figure, o.in_pre);
    if t == "figure" {
        o.in_figure = true;
    }
    if t == "pre" {
        o.in_pre = true;
    }
    o.html.push_str(&open);
    let inner = o.html.len();
    for c in n.children() {
        emit(&c, o, st);
    }
    o.in_figure = fig;
    o.in_pre = pre;
    let empty = o.html[inner..].trim().is_empty() || (t == "figure" && o.images == images0);
    if empty && !open.is_empty() {
        o.html.truncate(start);
        o.words = words0;
        o.images = images0;
        return;
    }
    o.html.push_str(close);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn teaser_cuts_after_blocks() {
        let h = "<p>one two three four</p><p>five six seven</p><p>eight</p>";
        assert_eq!(teaser(h, 5), ("<p>one two three four</p><p>five six seven</p>".to_string(), 7));
        assert_eq!(teaser(h, 100).1, 8);
    }

    #[test]
    fn decides_what_to_show() {
        let story = Story { summary: "A short summary of the story in ten words or so here.".into(), content_html: String::new(), ..Default::default() };
        let full = Page { ok: true, html: "<p>x</p>".into(), words: 300, ..Default::default() };
        assert_eq!(decide(&story, &full, 0, String::new()).status, Status::Full);
        let teaser_page = Page { ok: true, html: "<p>a b c d e f g h i j k l m n o p</p>".repeat(20), words: 320, paywall: true, ..Default::default() };
        let a = decide(&story, &teaser_page, 0, String::new());
        assert_eq!((a.status, a.reason), (Status::Partial, Reason::Paywall));
        assert!(a.words < 120, "a subscribers' article: its opening only ({} words)", a.words);
        let refused = Page { ok: false, reason: Reason::Robots, ..Default::default() };
        let a = decide(&story, &refused, 0, String::new());
        assert_eq!((a.status, a.reason, a.html.as_str()), (Status::Failed, Reason::Robots, ""));
        let thin = Page { ok: true, html: "<p>Three words only</p>".into(), words: 3, ..Default::default() };
        assert_eq!(decide(&story, &thin, 0, String::new()).status, Status::Failed);
    }

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!("{}/tests/fixtures/articles/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
    }

    /// Every tag written is on the whitelist with its own attributes only, links and pictures http(s), no other "<".
    fn assert_whitelisted(html: &str) {
        let tag = Regex::new(r"<(/?)([a-zA-Z0-9]+)([^>]*)>").unwrap();
        let attr = Regex::new(r#"\s([a-z-]+)="([^"]*)""#).unwrap();
        const TAGS: &[&str] = &["p", "h3", "ul", "ol", "li", "blockquote", "pre", "figure", "figcaption", "img", "br", "b", "i", "a", "sub", "sup", "code"];
        for m in tag.captures_iter(html) {
            let name = &m[2];
            assert!(TAGS.contains(&name), "tag {name} written");
            assert!(attr.replace_all(&m[3], "").trim().is_empty(), "stray attribute text in {}", &m[0]);
            for a in attr.captures_iter(&m[3]) {
                let ok = match name {
                    "a" => &a[1] == "href" && (a[2].starts_with("https://") || a[2].starts_with("http://")),
                    "img" => match &a[1] {
                        "data-src" => a[2].starts_with("https://") || a[2].starts_with("http://"),
                        "alt" => true,
                        "data-w" | "data-h" => a[2].chars().all(|c| c.is_ascii_digit()),
                        _ => false,
                    },
                    _ => false,
                };
                assert!(ok, "attribute {} on {name}", &a[0]);
            }
        }
        assert!(!tag.replace_all(html, "").contains('<'), "a raw < in the text");
    }

    #[test]
    fn extracts_cnbc() {
        let x = extract(&fixture("cnbc.html"), "https://www.cnbc.com/2026/12/15/wholesale-prices.html");
        assert_whitelisted(&x.html);
        assert!(x.words > 250, "{} words", x.words);
        assert!(x.html.contains("producer price index") && x.html.contains("pipeline inflation pressures"));
        for gone in ["cookies", "Trending", "Sign up", "Consumer prices fell", "Advertisement", "Share on", "Investing Club", "All Rights Reserved", "Getty Images", "People shop along"] {
            assert!(!x.html.contains(gone), "{gone} left in");
        }
        assert!(!x.paywall);
        assert_eq!((x.site.as_str(), x.author.as_str()), ("CNBC", "Jeff Cox"));
        assert!(x.image.starts_with("https://image.cnbcfm.com/") && x.image.contains("&w=1920"), "{}", x.image);
        // the lazy chart picture kept (its real address, not the placeholder), the cover picture not repeated
        assert_eq!(x.html.matches("<figure>").count(), 1, "{}", x.html);
        assert!(x.html.contains(r#"data-src="https://image.cnbcfm.com/api/v1/image/108570893-ppi-chart.png?w=750&amp;h=422""#));
        assert!(x.html.contains(r#"data-w="750" data-h="422""#));
        assert!(x.html.contains(r#"<a href="https://www.bls.gov/news.release/ppi.nr0.htm">producer price index</a>"#));
    }

    #[test]
    fn extracts_investinglive() {
        let x = extract(&fixture("investinglive.html"), "https://investinglive.com/forex/crowded-us-dollar-positioning/");
        assert_whitelisted(&x.html);
        assert!(x.words > 200, "{} words", x.words);
        assert_eq!(x.html.matches("<h3>").count(), 3);
        assert!(x.html.contains("<h3>UPCOMING CATALYSTS</h3>"));
        assert_eq!(x.html.matches("<figure>").count(), 2, "{}", x.html);
        // relative addresses made absolute; the widest srcset entry; a <picture>'s source when its img has none
        assert!(x.html.contains(r#"<a href="https://investinglive.com/news/long-us-dollar-becomes-the-most-crowded-trade/">"#));
        assert!(x.html.contains(r#"data-src="https://investinglive.com/cms/media/eurusd_2026-12-15_12-25-43.png?width=1024&amp;format=webp""#));
        assert!(x.html.contains(r#"data-src="https://investinglive.com/cms/media/eurusd_4h.webp""#));
        assert!(x.html.contains("<figcaption>EURUSD daily chart</figcaption>"));
        for gone in ["Read more", "Related articles", "Tweet", "logo", "Risk warning", "Dec 15, 2026 12:30"] {
            assert!(!x.html.contains(gone), "{gone} left in");
        }
        assert_eq!(x.author, "Giuseppe Dellamotta");
    }

    #[test]
    fn subscribers_article_gives_its_opening() {
        let x = extract(&fixture("yahoo-premium.html"), "https://finance.yahoo.com/markets/stocks/articles/us-equity-futures-rise-pre-135459774.html");
        assert_whitelisted(&x.html);
        assert!(x.paywall);
        assert_eq!(x.image, "", "the site's default picture is no preview");
        for gone in ["Unlock", "Recommended", "Sign in", "cookies", "MT Newswires", "PREMIUM"] {
            assert!(!x.html.contains(gone), "{gone} left in");
        }
        let story = Story { summary: "US equity futures were higher.".into(), ..Default::default() };
        let page = Page { ok: true, html: x.html.clone(), words: x.words, paywall: true, ..Default::default() };
        let a = decide(&story, &page, 0, "finance.yahoo.com".into());
        assert_eq!((a.status, a.reason), (Status::Partial, Reason::Paywall));
        assert!(a.html.contains("US equity futures were higher before Tuesday"));
    }

    #[test]
    fn extracts_central_bank_release() {
        let x = extract(&fixture("ecb.html"), "https://www.ecb.europa.eu/press/pr/date/2026/html/ecb.pr261214.en.html");
        assert_whitelisted(&x.html);
        assert!(x.words > 120, "{} words", x.words);
        assert!(x.html.contains("<li>Overwhelmingly positive response") && x.html.contains("<h3>Notes</h3>"));
        for gone in ["All you need to know", "Cash professionals", "cookies", "Disclaimer", "Copyright"] {
            assert!(!x.html.contains(gone), "{gone} left in");
        }
        assert_eq!(x.image, "");
        assert_eq!(x.site, "European Central Bank");
    }

    #[test]
    fn scripted_page_falls_back_on_its_json_ld() {
        let x = extract(&fixture("scripted.html"), "https://news.example.test/markets/oil-opec.html");
        assert_whitelisted(&x.html);
        assert_eq!(x.html.matches("<p>").count(), 4);
        assert!(x.words > 80 && x.html.contains("Brent crude futures gained 1.8%"));
        assert!(!x.html.contains("JavaScript"));
        assert_eq!(x.image, "https://news.example.test/images/2026/12/oil-tanker-hero.jpg");
        assert_eq!(x.author, "Markets Desk");
    }

    #[test]
    fn hostile_markup_never_passes() {
        let x = extract(&fixture("hostile.html"), "https://news.example.test/a/markets-wrap.html");
        assert_whitelisted(&x.html);
        let low = x.html.to_lowercase();
        for bad in ["<script", "javascript:", "vbscript:", "onerror", "onclick", "onload", "onmouseover", "<iframe", "<svg", "<style", "<form", "<object", "<embed", "style=", "class=", "evil.example", "data:image"] {
            assert!(!low.contains(bad), "{bad} passed: {}", x.html);
        }
        for gone in ["Hidden text", "Aria hidden", "Display none", "secret text", "svg text", "template text", "in p"] {
            assert!(!x.html.contains(gone), "{gone} left in");
        }
        assert!(x.html.contains("&lt;script&gt;alert(1)&lt;/script&gt; is shown as text"));
        assert!(x.html.contains("Stocks rose on Monday") && x.html.contains("Energy shares led gains"));
        // links whose scheme is not http(s) lose their link, keep their text
        assert!(x.html.contains("according to a strategist and another and <a href=\"https://cdn.example/read\">a third</a>"));
        assert_eq!(x.image, "");
    }

    // ---------------------------------------------------------------------------------------------- fetching
    fn declare_test_sites() {
        static ONCE: OnceLock<()> = OnceLock::new();
        ONCE.get_or_init(|| {
            let mut r = dw_core::Registry::new();
            r.source(dw_core::Source {
                id: "test-articles".into(),
                publisher: "Test sites".into(),
                hosts: vec!["news.example.test".into(), "closed.example.test".into(), "walled.example.test".into()],
                pace_ms: 10,
                ..Default::default()
            });
            dw_core::rpc::extend(r);
        });
    }

    #[tokio::test]
    async fn pages_are_fetched_politely_and_kept() {
        use dw_core::net::testing::{self, FakeReply};
        declare_test_sites();
        let page_html = fixture("cnbc.html");
        let _g = testing::install(move |r| {
            let u = r.url.as_str();
            if u.ends_with("/robots.txt") {
                if u.contains("closed.") {
                    FakeReply::text("User-agent: *\nDisallow: /\n", 200)
                } else if u.contains("walled.") {
                    FakeReply::text("", 403)
                } else {
                    FakeReply::text("User-agent: *\nDisallow: /private/\n", 200)
                }
            } else if u.contains("news.example.test/2026/") {
                FakeReply::text(page_html.clone(), 200).header("content-type", "text/html; charset=utf-8")
            } else if u.contains("/feed.xml") {
                FakeReply::text("<rss/>", 200).header("content-type", "application/rss+xml")
            } else if u.contains("/missing") {
                FakeReply::text("", 404)
            } else {
                FakeReply::text("", 500)
            }
        });
        // pages kept by an earlier run of the tests (the test profile's cache) read again from the network
        let _ = std::fs::remove_dir_all(dir());
        let sent = |host: &str| testing::calls().iter().filter(|c| c.host == host && !c.url.ends_with("/robots.txt")).count();

        let p = page("https://news.example.test/2026/12/15/ppi.html", true).await;
        assert!(p.ok && p.words > 250 && p.image.contains("cnbcfm"), "{p:?}");
        let call = testing::calls().into_iter().find(|c| c.url.contains("/2026/")).unwrap();
        assert!(call.header("accept").unwrap_or_default().contains("text/html"));
        // read once: asked again, nothing sent
        let n = testing::calls().len();
        assert!(page("https://news.example.test/2026/12/15/ppi.html", false).await.ok);
        assert_eq!(testing::calls().len(), n);

        // robots.txt: a closed site, a closed path
        assert_eq!(page("https://closed.example.test/story/1", true).await.reason, Reason::Robots);
        assert_eq!(sent("closed.example.test"), 0);
        assert_eq!(page("https://news.example.test/private/x", true).await.reason, Reason::Robots);
        assert_eq!(testing::calls().iter().filter(|c| c.url.contains("/private/")).count(), 0);

        // a site refusing us: its other pages are not asked for
        assert_eq!(page("https://walled.example.test/a", true).await.reason, Reason::Blocked);
        let n = testing::calls().len();
        assert_eq!(page("https://walled.example.test/b", true).await.reason, Reason::Blocked);
        assert_eq!(testing::calls().len(), n);

        // a site no source declares: never contacted
        assert_eq!(page("https://elsewhere.example.org/a", true).await.reason, Reason::OtherSite);
        assert!(testing::calls().iter().all(|c| c.host != "elsewhere.example.org"));

        assert_eq!(page("https://news.example.test/missing", true).await.reason, Reason::NotFound);
        assert_eq!(page("https://news.example.test/feed.xml", true).await.reason, Reason::NotHtml);
        let down = page("https://news.example.test/down", true).await;
        assert_eq!(down.reason, Reason::Network);
        assert_eq!(keep_for(&down), Duration::from_secs(600));
    }
}
