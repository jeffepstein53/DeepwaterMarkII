//! Research notes the banks publish themselves (title, bank, date, URL, PDF), kept in a local library (port of the Qt
//! app's src/banks/Research).
//!
//! Only banks whose terms allow reuse are read (Use::Full: ING THINK); for JPM, BofA, Goldman Sachs and Morgan Stanley
//! (links only), their public podcast and YouTube feeds: titles, dates, short summaries and links. The library is an
//! archive under `<data>/banks/notes.json` (the Qt app's file): feeds only show their latest items, the archive keeps
//! what was seen before. PDFs are cached under `<cache>/banks/pdf/<sha1>.pdf`; rendering them is the interface's job.
use crate::text::{html_plain, sha1_hex};
use chrono::{DateTime, Local, NaiveDate, TimeZone, Utc};
use dw_core::i18n::tr;
use dw_core::{net, paths};
use parking_lot::Mutex;
use quick_xml::events::Event;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    /// Stable id (SHA-1 of the URL, 12 hex).
    pub id: String,
    pub bank_id: String,
    /// ARTICLE, SNAP, OPINION, REPORT, BUNDLE, FORECASTS, PODCAST, VIDEO
    pub r#type: String,
    pub topic: String,
    pub title: String,
    pub summary: String,
    pub url: String,
    /// Direct PDF URL, empty when the note has none.
    pub pdf_url: String,
    pub published: Option<DateTime<Utc>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteView {
    #[serde(flatten)]
    pub note: Note,
    /// Cached PDF path when downloaded, empty otherwise.
    pub local_file: String,
}

struct Feed {
    bank: &'static str,
    show: &'static str,
    url: &'static str,
    video: bool,
    ttl_h: u64,
}
const FEEDS: [Feed; 10] = [
    Feed { bank: "jpm", show: "At Any Rate", url: "https://feed.podbean.com/atanyrate/feed.xml", video: false, ttl_h: 6 },
    Feed { bank: "jpm", show: "Global Data Pod", url: "https://feed.podbean.com/globaldatapod/feed.xml", video: false, ttl_h: 6 },
    Feed { bank: "jpm", show: "J.P. Morgan Asset Management", url: "https://www.youtube.com/feeds/videos.xml?channel_id=UCzRipjQYhKGNFdTHNMzNfIQ", video: true, ttl_h: 3 },
    Feed { bank: "bac", show: "Global Research Unlocked", url: "https://feed.podbean.com/bofaglobalresearch/feed.xml", video: false, ttl_h: 6 },
    Feed { bank: "bac", show: "Merrill", url: "https://www.youtube.com/feeds/videos.xml?channel_id=UCrRaql-djQAGecox63ZECnA", video: true, ttl_h: 3 },
    Feed { bank: "gs", show: "Exchanges", url: "https://feeds.megaphone.fm/GLD9218176758", video: false, ttl_h: 6 },
    Feed { bank: "gs", show: "The Markets", url: "https://feeds.megaphone.fm/GLD9322922848", video: false, ttl_h: 6 },
    Feed { bank: "gs", show: "Goldman Sachs", url: "https://www.youtube.com/feeds/videos.xml?channel_id=UCyz6-taovlaOkPsPtK4KNEg", video: true, ttl_h: 3 },
    // ~10 MB even compressed (every episode's transcript): read twice a day
    Feed { bank: "ms", show: "Thoughts on the Market", url: "https://rss.art19.com/thoughts-on-the-market", video: false, ttl_h: 12 },
    Feed { bank: "ms", show: "Morgan Stanley", url: "https://www.youtube.com/feeds/videos.xml?channel_id=UCz6RzD6KG_hH_oHb2kyW5jQ", video: true, ttl_h: 3 },
];
const PER_FEED: usize = 25;

pub fn id_of(url: &str) -> String {
    sha1_hex(url, 12)
}
/// Where a PDF URL is cached (exists or not).
pub fn pdf_cache_file(url: &str) -> PathBuf {
    paths::cache("banks/pdf").join(format!("{}.pdf", sha1_hex(url, 16)))
}
fn local_file(n: &Note) -> String {
    if n.pdf_url.is_empty() {
        return String::new();
    }
    let f = pdf_cache_file(&n.pdf_url);
    if f.exists() { f.display().to_string() } else { String::new() }
}

fn short_text(t: &str) -> String {
    let mut t = t;
    if let Some(cut) = t.find("----- Transcript").filter(|&c| c > 0) {
        t = &t[..cut]; // Morgan Stanley's descriptions carry the whole transcript
    }
    let head: String = t.chars().take(4000).collect();
    let p = html_plain(&head);
    if p.chars().count() > 320 {
        let first: String = p.chars().take(317).collect();
        let cut = first.rfind(' ').unwrap_or(first.len());
        format!("{}…", &first[..cut])
    } else {
        p
    }
}

/// ING page URL → (type, pdf URL). Types are the site's sections: articles, snaps, opinions, reports, bundles.
pub fn ing_kind(url: &str) -> Option<(String, String)> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"^https://think\.ing\.com/(articles|snaps|opinions|reports|bundles)/([a-z0-9\-]+)/?$").unwrap());
    let m = re.captures(url)?;
    let sec = &m[1][..m[1].len() - 1]; // articles → article
    let pdf = if sec == "bundle" { String::new() } else { format!("https://think.ing.com/downloads/pdf/{sec}/{}", &m[2]) };
    Some((sec.to_uppercase(), pdf))
}

// --------------------------------------------------------------------------------------------- XML streaming
/// Walks an XML document (possibly cut short) and calls `f(event)` for every element start / end: (local name,
/// has a namespace prefix, attributes, text of the element at its end). Stops at the first error.
#[allow(dead_code)]
enum X<'a> {
    Start(&'a str, bool, &'a HashMap<String, String>),
    End(&'a str, bool, &'a HashMap<String, String>, &'a str),
}
fn walk_xml(body: &[u8], mut f: impl FnMut(X) -> bool) {
    let mut r = quick_xml::Reader::from_reader(body);
    r.config_mut().trim_text(false);
    r.config_mut().check_end_names = false;
    let mut buf = vec![];
    struct Open {
        name: String,
        pre: bool,
        attrs: HashMap<String, String>,
        text: String,
    }
    let mut stack: Vec<Open> = vec![];
    let attrs_of = |e: &quick_xml::events::BytesStart| {
        let mut m = HashMap::new();
        for a in e.attributes().flatten() {
            let k = AsRef::<str>::as_ref(&a.key.local_name()).to_string();
            let v = crate::text::decode_entities(&a.value);
            m.insert(k, v);
        }
        m
    };
    loop {
        let ev = r.read_event_into(&mut buf);
        match ev {
            Ok(Event::Start(e)) => {
                let o = Open {
                    name: AsRef::<str>::as_ref(&e.local_name()).to_string(),
                    pre: e.name().prefix().is_some(),
                    attrs: attrs_of(&e),
                    text: String::new(),
                };
                if !f(X::Start(&o.name, o.pre, &o.attrs)) {
                    return;
                }
                stack.push(o);
            }
            Ok(Event::Empty(e)) => {
                let name = AsRef::<str>::as_ref(&e.local_name()).to_string();
                let pre = e.name().prefix().is_some();
                let at = attrs_of(&e);
                if !f(X::Start(&name, pre, &at)) || !f(X::End(&name, pre, &at, "")) {
                    return;
                }
            }
            Ok(Event::Text(t)) => {
                if let Some(o) = stack.last_mut() {
                    o.text.push_str(&crate::text::decode_entities(&t));
                }
            }
            Ok(Event::GeneralRef(g)) => {
                if let Some(o) = stack.last_mut() {
                    o.text.push_str(&crate::text::decode_entities(&format!("&{};", &*g)));
                }
            }
            Ok(Event::CData(t)) => {
                if let Some(o) = stack.last_mut() {
                    o.text.push_str(&t);
                }
            }
            Ok(Event::End(_)) => {
                let Some(o) = stack.pop() else { continue };
                if let Some(p) = stack.last_mut() {
                    p.text.push_str(&o.text);
                }
                if !f(X::End(&o.name, o.pre, &o.attrs, &o.text)) {
                    return;
                }
            }
            Ok(Event::Eof) | Err(_) => return,
            _ => {}
        }
        buf.clear();
    }
}

fn rfc2822(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc2822(s.trim()).ok().map(|d| d.with_timezone(&Utc))
}
fn iso(s: &str) -> Option<DateTime<Utc>> {
    crate::retail::parse_iso(s)
}

/// Podcast RSS (item: title, link or enclosure, pubDate, itunes:summary / description) or YouTube Atom (entry: title,
/// link href, published, media:description).
pub fn parse_feed(bank: &str, show: &str, video: bool, body: &[u8]) -> Vec<Note> {
    let mut out = vec![];
    let mut cur = Note::default();
    let mut inside = false;
    let (mut enclosure, mut summary, mut description) = (String::new(), String::new(), String::new());
    walk_xml(body, |x| {
        if out.len() >= PER_FEED {
            return false;
        }
        match x {
            X::Start(name, _, attrs) => {
                if name == "item" || name == "entry" {
                    inside = true;
                    cur = Note::default();
                    enclosure.clear();
                    summary.clear();
                    description.clear();
                } else if inside && name == "link" && video && attrs.get("rel").map(|r| r == "alternate").unwrap_or(false) {
                    if let Some(h) = attrs.get("href") {
                        cur.url = h.clone();
                    }
                } else if inside && name == "enclosure" {
                    enclosure = attrs.get("url").cloned().unwrap_or_default();
                }
            }
            X::End(name, pre, attrs, text) => {
                if !inside {
                    return true;
                }
                match name {
                    "title" if cur.title.is_empty() => cur.title = html_plain(text),
                    // RSS: the plain <link> (not a podcast's atom:link to its own feed)
                    "link" if !video && !pre => {
                        cur.url = attrs.get("href").cloned().filter(|h| !h.is_empty()).unwrap_or_else(|| text.trim().to_string());
                    }
                    "pubDate" => cur.published = rfc2822(text),
                    "published" => cur.published = iso(text),
                    "summary" | "subtitle" => {
                        if summary.is_empty() {
                            summary = text.to_string();
                        }
                    }
                    "description" => description = text.to_string(),
                    "item" | "entry" => {
                        inside = false;
                        if cur.url.is_empty() {
                            cur.url = enclosure.clone(); // Megaphone and Art19 items have no page link: the episode's audio
                        }
                        if cur.title.is_empty() || !cur.url.starts_with("https://") || (video && cur.url.contains("/shorts/")) {
                            return true;
                        }
                        cur.bank_id = bank.into();
                        cur.r#type = if video { "VIDEO".into() } else { "PODCAST".into() };
                        cur.topic = show.into();
                        cur.summary = short_text(if !summary.is_empty() { &summary } else { &description });
                        cur.id = id_of(&cur.url);
                        out.push(std::mem::take(&mut cur));
                    }
                    _ => {}
                }
            }
        }
        true
    });
    out
}

/// think.ing.com/rss/: title, link, description, dc:subject (last of a list), dc:date.
pub fn parse_ing_rss(body: &[u8]) -> Vec<Note> {
    let mut out = vec![];
    let mut cur = Note::default();
    let mut inside = false;
    walk_xml(body, |x| {
        match x {
            X::Start(name, _, _) => {
                if name == "item" {
                    inside = true;
                    cur = Note::default();
                }
            }
            X::End(name, _, _, text) => {
                if !inside {
                    return true;
                }
                match name {
                    "title" => cur.title = html_plain(text),
                    "link" => cur.url = text.trim().to_string(),
                    "description" => cur.summary = html_plain(text),
                    "subject" => cur.topic = html_plain(text.rsplit(',').next().unwrap_or("")),
                    "date" => cur.published = iso(text),
                    "item" => {
                        inside = false;
                        if let Some((ty, pdf)) = ing_kind(&cur.url) {
                            if !cur.title.is_empty() {
                                cur.bank_id = "ing".into();
                                cur.r#type = ty;
                                cur.pdf_url = pdf;
                                cur.id = id_of(&cur.url);
                                out.push(std::mem::take(&mut cur));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        true
    });
    out
}

/// Listing pages (think.ing.com/articles/, /snaps/): one <a href=… class="card …"> per note with the topic, the
/// publication time (data-date-raw, Unix seconds) and the title.
pub fn parse_ing_listing(body: &[u8]) -> Vec<Note> {
    static RE: OnceLock<[Regex; 4]> = OnceLock::new();
    let [card, cat, date, title] = RE.get_or_init(|| {
        [
            Regex::new(r#"<a href="(https://think\.ing\.com/(?:articles|snaps|opinions|reports)/[a-z0-9\-]+/)" class="card"#).unwrap(),
            Regex::new(r#"class="entry-category">\s*([^<]+?)\s*<"#).unwrap(),
            Regex::new(r#"data-date-raw="(\d+)""#).unwrap(),
            Regex::new(r#"class="card-title[^"]*">\s*([^<]+?)\s*<"#).unwrap(),
        ]
    });
    let h = String::from_utf8_lossy(body);
    let starts: Vec<(usize, String)> = card.captures_iter(&h).map(|c| (c.get(0).unwrap().start(), c[1].to_string())).collect();
    let mut out = vec![];
    for (i, (a, url)) in starts.iter().enumerate() {
        let b = if i + 1 < starts.len() { starts[i + 1].0 } else { h.len().min(a + 6000) };
        let mut b = b.min(h.len());
        while !h.is_char_boundary(b) {
            b -= 1;
        }
        let chunk = &h[*a..b];
        let Some((ty, pdf)) = ing_kind(url) else { continue };
        let Some(mt) = title.captures(chunk) else { continue };
        let mut n = Note { url: url.clone(), title: html_plain(&mt[1]), ..Default::default() };
        if let Some(mc) = cat.captures(chunk) {
            n.topic = html_plain(&mc[1]);
        }
        n.published = date.captures(chunk).and_then(|md| md[1].parse::<i64>().ok()).and_then(|s| DateTime::from_timestamp(s, 0));
        if n.published.is_none() {
            continue;
        }
        n.bank_id = "ing".into();
        n.r#type = ty;
        n.pdf_url = pdf;
        n.id = id_of(&n.url);
        out.push(n);
    }
    out
}

/// The monthly forecast book (PDF) on think.ing.com/forecasts/, as a note.
pub fn forecast_book_note(body: &[u8], fetched: Option<DateTime<Utc>>) -> Option<Note> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"https://think\.ing\.com/uploads/pdf-forecasts/([A-Za-z]+)_(\d{4})_INGF\.pdf").unwrap());
    let h = String::from_utf8_lossy(body);
    let m = re.captures(&h)?;
    let pdf = m[0].to_string();
    let d = NaiveDate::parse_from_str(&format!("{} 1 {}", &m[1], &m[2]), "%B %d %Y").ok();
    Some(Note {
        bank_id: "ing".into(),
        r#type: "FORECASTS".into(),
        topic: "Monthly forecasts".into(),
        url: "https://think.ing.com/forecasts/".into(),
        title: format!("ING Monthly: economic and financial forecasts, {} {}", &m[1], &m[2]),
        id: id_of(&pdf),
        pdf_url: pdf,
        published: d.and_then(|d| d.and_hms_opt(8, 0, 0)).map(|n| n.and_utc()).or(fetched),
        ..Default::default()
    })
}

// --------------------------------------------------------------------------------------------- library
#[derive(Default)]
struct Lib {
    notes: HashMap<String, Note>,
    loaded: bool,
    last: Option<DateTime<Utc>>,
    last_poll: Option<DateTime<Utc>>,
}
fn lib() -> &'static Mutex<Lib> {
    static L: OnceLock<Mutex<Lib>> = OnceLock::new();
    L.get_or_init(Default::default)
}
fn notes_file() -> PathBuf {
    paths::data("banks").join("notes.json")
}
fn ensure_loaded(l: &mut Lib) {
    if l.loaded {
        return;
    }
    l.loaded = true;
    let Ok(b) = std::fs::read(notes_file()) else { return };
    let a: Value = serde_json::from_slice(&b).unwrap_or(Value::Null);
    for o in a.as_array().into_iter().flatten() {
        let s = |k: &str| o.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
        let n = Note {
            id: s("id"),
            bank_id: s("bank"),
            r#type: s("type"),
            topic: s("topic").replace("&amp;", "&"),
            title: s("title"),
            summary: s("summary"),
            url: s("url"),
            pdf_url: s("pdf"),
            published: iso(&s("published")),
        };
        if !n.id.is_empty() && !n.title.is_empty() {
            l.notes.insert(n.id.clone(), n);
        }
    }
}
fn sorted(l: &Lib, bank: &str) -> Vec<Note> {
    let mut v: Vec<Note> = l.notes.values().filter(|n| bank.is_empty() || n.bank_id == bank).cloned().collect();
    v.sort_by(|a, b| b.published.cmp(&a.published));
    v
}
fn save(l: &Lib) {
    let a: Vec<Value> = sorted(l, "")
        .iter()
        .map(|n| {
            json!({"id": n.id, "bank": n.bank_id, "type": n.r#type, "topic": n.topic, "title": n.title, "summary": n.summary, "url": n.url,
                   "pdf": n.pdf_url, "published": n.published.map(|t| t.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)).unwrap_or_default()})
        })
        .collect();
    let _ = paths::write_atomic(&notes_file(), &serde_json::to_vec(&a).unwrap_or_default());
}

/// Adds new notes; keeps the earliest publication time and fills missing fields of known ones.
pub fn merge(incoming: Vec<Note>) {
    {
        let mut l = lib().lock();
        ensure_loaded(&mut l);
        let mut changed = false;
        for n in incoming {
            match l.notes.get_mut(&n.id) {
                None => {
                    l.notes.insert(n.id.clone(), n);
                    changed = true;
                }
                Some(o) => {
                    if o.topic.is_empty() && !n.topic.is_empty() {
                        o.topic = n.topic;
                        changed = true;
                    }
                    if o.summary.is_empty() && !n.summary.is_empty() {
                        o.summary = n.summary;
                        changed = true;
                    }
                    if n.published.is_some() && (o.published.is_none() || n.published < o.published) {
                        o.published = n.published;
                        changed = true;
                    }
                }
            }
        }
        l.last = Some(Utc::now());
        if changed {
            save(&l);
        }
    }
    dw_core::events::emit("research", json!({}));
}

/// Polls the feeds at most every 15 minutes (paced, cached); `research` events as they land.
pub fn refresh() {
    {
        let mut l = lib().lock();
        ensure_loaded(&mut l);
        let now = Utc::now();
        if l.last_poll.map(|p| (now - p).num_seconds() < 15 * 60).unwrap_or(false) {
            return;
        }
        l.last_poll = Some(now);
    }
    tokio::spawn(async {
        let r = net::get("https://think.ing.com/rss/", 30 * 60).await;
        if r.ok() {
            let b = r.body.clone();
            if let Ok(n) = tokio::task::spawn_blocking(move || parse_ing_rss(&b)).await {
                merge(n);
            }
        } else {
            dw_core::events::emit("research", json!({}));
        }
    });
    for sec in ["articles", "snaps"] {
        tokio::spawn(async move {
            let r = net::get(format!("https://think.ing.com/{sec}/"), 60 * 60).await;
            if r.ok() {
                let b = r.body.clone();
                if let Ok(n) = tokio::task::spawn_blocking(move || parse_ing_listing(&b)).await {
                    merge(n);
                }
            }
        });
    }
    for f in FEEDS.iter() {
        tokio::spawn(async move {
            let r = net::get(f.url, f.ttl_h * 3600).await;
            if r.ok() {
                // the newest items of a tens-of-MB feed are in its first MBs
                let b: Vec<u8> = r.body[..r.body.len().min(4 << 20)].to_vec();
                if let Ok(n) = tokio::task::spawn_blocking(move || parse_feed(f.bank, f.show, f.video, &b)).await {
                    if !n.is_empty() {
                        merge(n);
                    }
                }
            }
        });
    }
    tokio::spawn(async {
        let r = net::get("https://think.ing.com/forecasts/", 6 * 3600).await;
        if r.ok() {
            if let Some(n) = forecast_book_note(&r.body, r.fetched) {
                merge(vec![n]);
            }
        }
    });
}

pub fn notes(bank: &str) -> Vec<NoteView> {
    let mut l = lib().lock();
    ensure_loaded(&mut l);
    sorted(&l, bank).into_iter().map(|n| NoteView { local_file: local_file(&n), note: n }).collect()
}
pub fn note(id: &str) -> Option<Note> {
    let mut l = lib().lock();
    ensure_loaded(&mut l);
    l.notes.get(id).cloned()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    /// Notes published since local midnight.
    pub published_today: usize,
    pub library_size: usize,
    /// Publication types present, sorted.
    pub types: Vec<String>,
    /// Research names of the banks read ("ING THINK").
    pub sources: Vec<String>,
    pub last_update: Option<DateTime<Utc>>,
}
pub fn info() -> Info {
    let mut l = lib().lock();
    ensure_loaded(&mut l);
    let midnight = Local.from_local_datetime(&Local::now().date_naive().and_hms_opt(0, 0, 0).unwrap()).earliest().map(|d| d.with_timezone(&Utc));
    let mut types: Vec<String> = vec![];
    for n in l.notes.values() {
        if !types.contains(&n.r#type) {
            types.push(n.r#type.clone());
        }
    }
    types.sort();
    Info {
        published_today: l.notes.values().filter(|n| n.published.is_some() && n.published >= midnight).count(),
        library_size: l.notes.len(),
        types,
        sources: super::registry::research_banks(super::registry::Use::Full).iter().map(|b| b.research_name.to_string()).collect(),
        last_update: l.last,
    }
}

/// Downloads a note's PDF into the cache (once): (file, error).
pub async fn fetch_pdf(id: &str) -> (String, String) {
    let Some(n) = note(id).filter(|n| !n.pdf_url.is_empty()) else { return (String::new(), tr("banks", "This note has no PDF")) };
    let file = pdf_cache_file(&n.pdf_url);
    if file.exists() {
        return (file.display().to_string(), String::new());
    }
    let rep = net::fetch(net::Request::get(n.pdf_url.clone()).stale_on_error(false).timeout_ms(60_000).no_store()).await;
    if !rep.ok() {
        let e = rep.describe();
        return (String::new(), if e.is_empty() { tr("banks", "Download failed") } else { e });
    }
    if !rep.body.starts_with(b"%PDF") {
        return (String::new(), tr("banks", "The bank's server did not return a PDF"));
    }
    if paths::write_atomic(&file, &rep.body).is_err() {
        return (String::new(), tr("banks", "Cannot write the cache"));
    }
    (file.display().to_string(), String::new())
}

/// The PDF's bytes (base64), downloading it first when needed: for pdf.js in the interface.
pub async fn pdf_data(id: &str) -> anyhow::Result<String> {
    let (file, err) = fetch_pdf(id).await;
    anyhow::ensure!(err.is_empty(), err);
    let bytes = tokio::fs::read(&file).await?;
    use base64::Engine;
    Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
}

/// Where save_pdf may write, from the path the save dialog gave (`name`: the file name used when it is a folder): an
/// absolute path of a .pdf file (no extension: ".pdf" added; another one refused), and when a file is already there, a
/// PDF (a regular file that starts with %PDF), so the path can never overwrite anything but a PDF.
pub fn pdf_destination(dest: &str, name: &str) -> anyhow::Result<PathBuf> {
    let mut d = PathBuf::from(dest);
    anyhow::ensure!(d.is_absolute(), "not a full path: {dest}");
    if d.is_dir() {
        let name: String = name.chars().filter(|c| !matches!(c, '/' | '\\' | ':' | '\0')).collect();
        let name = if name.is_empty() || name.starts_with('.') { "note".to_string() } else { name };
        d = d.join(if name.to_lowercase().ends_with(".pdf") { name } else { format!("{name}.pdf") });
    }
    match d.extension().map(|e| e.to_string_lossy().to_lowercase()) {
        Some(e) if e == "pdf" => {}
        None => {
            let mut s = d.into_os_string();
            s.push(".pdf");
            d = PathBuf::from(s);
        }
        Some(_) => anyhow::bail!("only a .pdf file can be saved here: {}", d.display()),
    }
    if let Ok(m) = std::fs::symlink_metadata(&d) {
        anyhow::ensure!(m.file_type().is_file(), "not a file: {}", d.display());
        let mut head = [0u8; 4];
        let is_pdf = std::fs::File::open(&d).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut head)).is_ok() && &head == b"%PDF";
        anyhow::ensure!(is_pdf, "{} is not a PDF: not replaced", d.display());
    }
    Ok(d)
}

/// Copies the note's PDF (downloaded first when needed) to a path the user chose in the save dialog (pdf_destination).
pub async fn save_pdf(id: &str, dest: &str) -> anyhow::Result<String> {
    let name = note(id).map(|n| n.pdf_url.rsplit('/').next().unwrap_or("note").to_string()).unwrap_or_else(|| "note".into());
    let d = pdf_destination(dest, &name)?;
    let (file, err) = fetch_pdf(id).await;
    anyhow::ensure!(err.is_empty(), err);
    tokio::fs::copy(&file, &d).await?;
    Ok(d.display().to_string())
}

/// Display label of a publication type in the interface language ("ARTICLE", plural "ARTICLES").
pub fn type_label(t: &str, plural: bool) -> String {
    let p = |a: &str, b: &str| tr("banks", if plural { b } else { a });
    match t {
        "ARTICLE" => p("ARTICLE", "ARTICLES"),
        "SNAP" => p("SNAP", "SNAPS"),
        "OPINION" => p("OPINION", "OPINIONS"),
        "REPORT" => p("REPORT", "REPORTS"),
        "BUNDLE" => p("BUNDLE", "BUNDLES"),
        "FORECASTS" => tr("banks", "FORECASTS"),
        "PODCAST" => p("PODCAST", "PODCASTS"),
        "VIDEO" => p("VIDEO", "VIDEOS"),
        _ => {
            if plural {
                format!("{t}S")
            } else {
                t.to_string()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pdf_is_saved_only_as_a_pdf() {
        let d = std::env::temp_dir().join(format!("dw-savepdf-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = |f: &str| d.join(f).display().to_string();
        // a .pdf path, any case; no extension gets one; a folder gets the note's name
        assert_eq!(pdf_destination(&p("a.pdf"), "n.pdf").unwrap(), d.join("a.pdf"));
        assert_eq!(pdf_destination(&p("a.PDF"), "n.pdf").unwrap(), d.join("a.PDF"));
        assert_eq!(pdf_destination(&p("notes"), "n.pdf").unwrap(), d.join("notes.pdf"));
        assert_eq!(pdf_destination(&d.display().to_string(), "fx-daily.pdf").unwrap(), d.join("fx-daily.pdf"));
        assert_eq!(pdf_destination(&d.display().to_string(), "../../x").unwrap(), d.join("note.pdf"), "no folder in the name, no hidden file");
        // another extension, a relative path
        assert_eq!(pdf_destination(&p(".zshrc"), "n.pdf").unwrap(), d.join(".zshrc.pdf"), "a dot file is not replaced: .pdf added");
        for bad in [p("evil.sh"), p("x.pdf.zshrc"), "relative.pdf".to_string(), "../x.pdf".to_string()] {
            assert!(pdf_destination(&bad, "n.pdf").is_err(), "{bad}");
        }
        // an existing file: replaced only when it is a PDF
        std::fs::write(d.join("old.pdf"), b"%PDF-1.4 ...").unwrap();
        assert!(pdf_destination(&p("old.pdf"), "n.pdf").is_ok());
        std::fs::write(d.join("text.pdf"), b"not a pdf").unwrap();
        assert!(pdf_destination(&p("text.pdf"), "n.pdf").is_err());
        std::fs::create_dir_all(d.join("dir.pdf")).unwrap();
        assert_eq!(pdf_destination(&p("dir.pdf"), "n.pdf").unwrap(), d.join("dir.pdf").join("n.pdf"), "a folder named .pdf: the file goes inside");
        #[cfg(unix)]
        {
            std::fs::write(d.join("target.txt"), b"keep").unwrap();
            std::os::unix::fs::symlink(d.join("target.txt"), d.join("link.pdf")).unwrap();
            assert!(pdf_destination(&p("link.pdf"), "n.pdf").is_err(), "a link is not followed");
        }
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn ing_urls() {
        crate::test_env();
        assert_eq!(
            ing_kind("https://think.ing.com/articles/fx-daily-dollar/").unwrap(),
            ("ARTICLE".into(), "https://think.ing.com/downloads/pdf/article/fx-daily-dollar".into())
        );
        assert_eq!(ing_kind("https://think.ing.com/bundles/x").unwrap().1, "");
        assert!(ing_kind("https://think.ing.com/articles/x/?utm=1").is_none());
    }
    #[test]
    fn rss_and_feeds() {
        crate::test_env();
        let rss = br#"<?xml version="1.0"?><rss xmlns:dc="http://purl.org/dc/elements/1.1/"><channel><title>ING</title>
            <item><title>FX Daily: &amp; more</title><link>https://think.ing.com/snaps/fx-daily/</link>
            <description><![CDATA[<p>Text <b>here</b></p>]]></description><dc:subject>FX, Food &amp;amp; Agri</dc:subject>
            <dc:date>2026-11-20T08:00:00+00:00</dc:date></item>
            <item><title>Bad</title><link>https://example.com/x</link></item></channel></rss>"#;
        let n = parse_ing_rss(rss);
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].title, "FX Daily: & more");
        assert_eq!(n[0].summary, "Text here");
        assert_eq!(n[0].topic, "Food & Agri");
        assert_eq!(n[0].r#type, "SNAP");
        assert_eq!(n[0].id, id_of("https://think.ing.com/snaps/fx-daily/"));
        assert!(n[0].published.is_some());
        let pod = br#"<rss xmlns:atom="http://www.w3.org/2005/Atom" xmlns:itunes="x"><channel><atom:link href="https://feed/self"/>
            <item><title>Ep 1</title><enclosure url="https://audio/ep1.mp3"/><pubDate>Fri, 20 Nov 2026 10:00:00 +0000</pubDate>
            <itunes:summary>Short &lt;b&gt;one&lt;/b&gt;</itunes:summary><description>long</description></item></channel></rss>"#;
        let p = parse_feed("gs", "Exchanges", false, pod);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].url, "https://audio/ep1.mp3");
        assert_eq!(p[0].summary, "Short one");
        assert_eq!(p[0].r#type, "PODCAST");
        let yt = br#"<feed xmlns="http://www.w3.org/2005/Atom" xmlns:media="m"><title>chan</title>
            <entry><title>Video A</title><link rel="alternate" href="https://www.youtube.com/watch?v=a"/><published>2026-11-20T10:00:00+00:00</published>
            <media:group><media:description>About A</media:description></media:group></entry>
            <entry><title>Short</title><link rel="alternate" href="https://www.youtube.com/shorts/b"/></entry></feed>"#;
        let v = parse_feed("ms", "Morgan Stanley", true, yt);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].summary, "About A");
        // a feed cut short keeps the items read so far
        let cut = &pod[..pod.len() - 12];
        assert_eq!(parse_feed("gs", "Exchanges", false, cut).len(), 1);
    }
    #[test]
    fn listing_and_book() {
        crate::test_env();
        let h = br#"<a href="https://think.ing.com/articles/rates-spark/" class="card card--x"><span class="entry-category"> Rates </span>
            <time data-date-raw="1763600000"></time><h3 class="card-title big"> Rates Spark: up </h3></a>
            <a href="https://think.ing.com/snaps/no-date/" class="card"><h3 class="card-title">X</h3></a>"#;
        let n = parse_ing_listing(h);
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].topic, "Rates");
        assert_eq!(n[0].title, "Rates Spark: up");
        let b = forecast_book_note(b"see https://think.ing.com/uploads/pdf-forecasts/November_2026_INGF.pdf", None).unwrap();
        assert_eq!(b.title, "ING Monthly: economic and financial forecasts, November 2026");
        assert_eq!(b.published.unwrap().to_rfc3339(), "2026-11-01T08:00:00+00:00");
    }
}
