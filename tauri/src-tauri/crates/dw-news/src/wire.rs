//! The app's real-time wire (the Qt app's wire::Wire): News › Squawk, Global › Overview's Squawk panel, Session Recap.
//!
//! Three kinds of items, newest first, timestamped to the second:
//!   Headline ("DATA")      RSS headlines: FinancialJuice (60 s), investingLive, Fed, ECB, BoE press.
//!   Mover ("MOVERS")       price moves from the QuoteHub: an item each time an instrument's change vs previous close
//!                          crosses a multiple of its class threshold (indices 1 %, stocks 2 %, commodities 2 %,
//!                          crypto 3 %, FX majors 0.5 %).
//!   Release ("RELEASES")   economic releases from the calendar once an actual is published.
//! Every item is archived in `paths::data("wire")/YYYY-MM-DD.jsonl` (UTC day, the Qt app's format), kept 70 days.
//! Runs from launch (the archive stays complete); consumers mark themselves active (`wire.setActive`) for the fast pace.
//! Pushes the event `wire` = `{ added: [ItemView…] }` (may be empty: feed errors or stamps changed) and
//! `wire.movers` = `{}` when the live move snapshot changed.
use crate::calendar;
use crate::rss;
use crate::util::{grouped, simplified};
use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, TimeZone, Utc};
use dw_core::i18n::tr;
use dw_core::{events, net, paths, Access, Registry, Source};
use dw_market::instruments::{self, Category};
use parking_lot::Mutex;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value as J};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;
use tokio::sync::Notify;

pub fn register_sources(r: &mut Registry) {
    let src = |id: &str, publisher: &str, host: &str, pace: u64, data: &str, terms: &str, pages: &[&str]| Source {
        id: id.into(), publisher: publisher.into(), hosts: vec![host.into()], access: Access::Keyless, pace_ms: pace, data: data.into(),
        terms: terms.into(), pages: pages.iter().map(|s| s.to_string()).collect(), ..Default::default()
    };
    r.source(src("financialjuice", "FinancialJuice", "www.financialjuice.com", 60_000, "Real-time market headlines (public RSS feed, last 100 headlines)",
        "Public RSS feed offered for readers; headlines shown with their time and a link back; polled at most once a minute",
        &["news/squawk", "global/session-recap", "global/overview"]));
    r.source(src("investinglive", "investingLive (ex-ForexLive)", "investinglive.com", 10_000, "FX and macro news headlines (RSS feed, last 25 stories)",
        "Public RSS feed (robots allow /feed for generic agents); headline + link only, polled every 2 min at most", &["news/squawk", "global/session-recap"]));
    r.source(src("fed-press", "Federal Reserve Board", "www.federalreserve.gov", 10_000, "Press releases (RSS press_all)", "US government work, public domain",
        &["news/squawk", "global/session-recap"]));
    r.source(src("ecb-press", "European Central Bank", "www.ecb.europa.eu", 10_000, "Press releases, speeches, interviews (RSS)",
        "ECB copyright; reuse allowed provided the source is acknowledged", &["news/squawk", "global/session-recap"]));
    r.source(src("boe-news", "Bank of England", "www.bankofengland.co.uk", 10_000, "News and press releases (RSS)",
        "Bank of England content, reuse with attribution (BoE terms, Open Government Licence style)", &["news/squawk", "global/session-recap"]));
}

const LIVE_DAYS: i64 = 3;
const ARCHIVE_DAYS: i64 = 70;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Headline = 0,
    Mover = 1,
    Release = 2,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Default)]
pub enum Filter {
    #[default]
    All,
    Data,
    Movers,
    Releases,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub id: String,
    pub time: DateTime<Utc>,
    pub kind: Kind,
    pub text: String,
    pub source: String,
    pub url: String,
    pub symbol: String,
    pub change_pct: f64,
    pub price: f64,
    pub currency: String,
    pub impact: i32,
    pub actual: String,
    pub forecast: String,
    pub previous: String,
}
impl Default for Item {
    fn default() -> Self {
        Item { id: String::new(), time: Utc.timestamp_opt(0, 0).unwrap(), kind: Kind::Headline, text: String::new(), source: String::new(), url: String::new(),
            symbol: String::new(), change_pct: f64::NAN, price: f64::NAN, currency: String::new(), impact: 0, actual: String::new(), forecast: String::new(), previous: String::new() }
    }
}

/// An item as the interface gets it.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemView {
    pub id: String,
    pub time: DateTime<Utc>,
    /// UTC milliseconds.
    pub t: i64,
    pub kind: Kind,
    /// "DATA" / "MOVERS" / "RELEASES" in the interface language.
    pub kind_name: String,
    pub text: String,
    pub source: String,
    pub url: String,
    pub symbol: String,
    pub change_pct: Option<f64>,
    pub price: Option<f64>,
    pub currency: String,
    pub impact: i32,
    pub actual: String,
    pub forecast: String,
    pub previous: String,
}
pub fn view(i: &Item) -> ItemView {
    let f = |v: f64| if v.is_finite() { Some(v) } else { None };
    ItemView {
        id: i.id.clone(), time: i.time, t: i.time.timestamp_millis(), kind: i.kind, kind_name: kind_name(i.kind), text: i.text.clone(), source: i.source.clone(),
        url: i.url.clone(), symbol: i.symbol.clone(), change_pct: f(i.change_pct), price: f(i.price), currency: i.currency.clone(), impact: i.impact,
        actual: i.actual.clone(), forecast: i.forecast.clone(), previous: i.previous.clone(),
    }
}

pub fn kind_name(k: Kind) -> String {
    tr("wire", match k {
        Kind::Mover => "MOVERS",
        Kind::Release => "RELEASES",
        Kind::Headline => "DATA",
    })
}

/// "US", "EU", "UK" … prefix used in release headlines.
pub fn currency_region(ccy: &str) -> String {
    let c = ccy.to_uppercase();
    match c.as_str() {
        "USD" => "US", "EUR" => "EU", "GBP" => "UK", "JPY" => "JP", "CHF" => "CH", "CAD" => "CA", "AUD" => "AU", "NZD" => "NZ", "CNY" | "CNH" => "CN",
        "SEK" => "SE", "NOK" => "NO", "MXN" => "MX", "ZAR" => "ZA", "TRY" => "TR", "INR" => "IN", "BRL" => "BR", "KRW" => "KR", "SGD" => "SG", "HKD" => "HK", "PLN" => "PL",
        _ => return c,
    }
    .to_string()
}
pub fn release_text(ccy: &str, title: &str, a: &str, f: &str, p: &str) -> String {
    let v = |s: &str| if s.is_empty() { "-".to_string() } else { s.to_string() };
    format!("{} {} Actual {} (Forecast {}, Previous {})", currency_region(ccy), title, v(a), v(f), v(p))
}

// ------------------------------------------------------------------------------------------------ parsing
fn parse_rfc822(s: &str) -> Option<DateTime<Utc>> {
    let mut s = simplified(s);
    if s.is_empty() {
        return None;
    }
    if s.len() >= 10 && s.as_bytes()[4] == b'-' {
        return crate::util::parse_iso(&s);
    }
    if let Some(p) = s.find(',') {
        s = s[p + 1..].trim().to_string();
    }
    let p: Vec<&str> = s.split(' ').filter(|x| !x.is_empty()).collect();
    if p.len() < 4 {
        return None;
    }
    let time = if p[3].matches(':').count() == 1 { format!("{}:00", p[3]) } else { p[3].to_string() };
    let base = format!("{:0>2} {} {} {}", p[0], p[1].get(..3).unwrap_or(p[1]), p[2], time);
    let t = NaiveDateTime::parse_from_str(&base, "%d %b %Y %H:%M:%S").ok()?;
    let z = p.get(4).copied().unwrap_or("GMT");
    let off: i64 = if z.len() == 5 && (z.starts_with('+') || z.starts_with('-')) {
        // checked slices: five bytes are not five ASCII characters in a feed's text ("+1é1")
        let h: i64 = z.get(1..3).and_then(|x| x.parse().ok()).unwrap_or(0);
        let m: i64 = z.get(3..5).and_then(|x| x.parse().ok()).unwrap_or(0);
        (h * 60 + m) * 60 * if z.starts_with('-') { -1 } else { 1 }
    } else {
        3600 * match z.to_uppercase().as_str() {
            "EST" => -5, "EDT" => -4, "CST" => -6, "CDT" => -5, "PST" => -8, "PDT" => -7, "BST" => 1, "CET" => 1, "CEST" => 2,
            _ => 0,
        }
    };
    Some(Utc.from_utc_datetime(&t) - Duration::seconds(off))
}

pub fn clean_text(s: &str) -> String {
    static TAG: OnceLock<Regex> = OnceLock::new();
    let mut s = TAG.get_or_init(|| Regex::new(r"<[^>]*>").unwrap()).replace_all(s, " ").into_owned();
    const ENT: &[(&str, &str)] = &[("&quot;", "\""), ("&#39;", "'"), ("&apos;", "'"), ("&#8217;", "’"), ("&#8216;", "‘"), ("&#8220;", "“"), ("&#8221;", "”"),
        ("&#8211;", "–"), ("&#8212;", "—"), ("&nbsp;", " "), ("&lt;", "<"), ("&gt;", ">"), ("&amp;", "&")];
    for _ in 0..2 {
        for (a, b) in ENT {
            s = s.replace(a, b);
        }
    }
    simplified(&s)
}

fn str_hash(s: &str) -> u32 {
    // stable id part for items without guid and link (Qt used qHash; any stable hash does: ids only dedup within a run's archive)
    let mut h: u32 = 2166136261;
    for b in s.as_bytes() {
        h ^= *b as u32;
        h = h.wrapping_mul(16777619);
    }
    h
}

fn parse_feed(body: &[u8], feed_id: &str, feed_name: &str) -> (Vec<Item>, String) {
    let nodes = match rss::items(body) {
        Ok(n) => n,
        Err(e) => return (vec![], e),
    };
    static PREFIX: OnceLock<Regex> = OnceLock::new();
    let prefix = PREFIX.get_or_init(|| Regex::new(r"(?i)^FinancialJuice:\s*").unwrap());
    let mut out = vec![];
    for n in nodes {
        let mut cur = Item::default();
        let mut guid = String::new();
        let mut time = None;
        for c in &n.children {
            match c.name.as_str() {
                "title" => cur.text = clean_text(&c.text),
                "link" => {
                    if cur.url.is_empty() {
                        let href = c.attr("href").unwrap_or("").to_string();
                        cur.url = if href.is_empty() { c.text.trim().to_string() } else { href };
                    }
                }
                "guid" | "id" => guid = c.text.trim().to_string(),
                "pubDate" | "updated" | "published" => {
                    if time.is_none() {
                        time = parse_rfc822(&c.text);
                    }
                }
                "date" if c.prefix() == "dc" => {
                    if time.is_none() {
                        time = parse_rfc822(&c.text);
                    }
                }
                _ => {}
            }
        }
        let Some(t) = time else { continue };
        if cur.text.is_empty() {
            continue;
        }
        cur.time = t;
        cur.text = prefix.replace(&cur.text, "").into_owned();
        cur.kind = Kind::Headline;
        cur.source = feed_name.into();
        cur.id = format!("{feed_id}:{}", if guid.is_empty() { &cur.url } else { &guid });
        if guid.is_empty() && cur.url.is_empty() {
            cur.id = format!("{feed_id}:{}:{}", str_hash(&cur.text), cur.time.timestamp());
        }
        out.push(cur);
    }
    (out, String::new())
}

fn to_json(i: &Item) -> J {
    let mut o = Map::new();
    o.insert("id".into(), json!(i.id));
    o.insert("t".into(), json!(i.time.timestamp_millis() as f64));
    o.insert("k".into(), json!(i.kind as i32));
    o.insert("x".into(), json!(i.text));
    o.insert("s".into(), json!(i.source));
    if !i.url.is_empty() {
        o.insert("u".into(), json!(i.url));
    }
    if i.kind == Kind::Mover {
        o.insert("sym".into(), json!(i.symbol));
        o.insert("chg".into(), if i.change_pct.is_finite() { json!(i.change_pct) } else { J::Null });
        o.insert("px".into(), if i.price.is_finite() { json!(i.price) } else { J::Null });
    }
    if i.kind == Kind::Release {
        o.insert("ccy".into(), json!(i.currency));
        o.insert("imp".into(), json!(i.impact));
        o.insert("a".into(), json!(i.actual));
        o.insert("f".into(), json!(i.forecast));
        o.insert("p".into(), json!(i.previous));
    }
    J::Object(o)
}
fn from_json(o: &J) -> Item {
    let s = |k: &str| o[k].as_str().unwrap_or("").to_string();
    Item {
        id: s("id"),
        time: Utc.timestamp_millis_opt(o["t"].as_f64().unwrap_or(0.0) as i64).single().unwrap_or_default(),
        kind: match o["k"].as_i64().unwrap_or(0) { 1 => Kind::Mover, 2 => Kind::Release, _ => Kind::Headline },
        text: s("x"), source: s("s"), url: s("u"), symbol: s("sym"),
        change_pct: if o.get("chg").is_some() { o["chg"].as_f64().unwrap_or(0.0) } else { f64::NAN },
        price: if o.get("px").is_some() { o["px"].as_f64().unwrap_or(0.0) } else { f64::NAN },
        currency: s("ccy"), impact: o["imp"].as_i64().unwrap_or(0) as i32, actual: s("a"), forecast: s("f"), previous: s("p"),
    }
}
fn day_file(d: NaiveDate) -> std::path::PathBuf {
    paths::data("wire").join(format!("{}.jsonl", d.format("%Y-%m-%d")))
}
fn newer_first(a: &Item, b: &Item) -> std::cmp::Ordering {
    if a.time != b.time { b.time.cmp(&a.time) } else { b.id.cmp(&a.id) }
}
fn read_day(d: NaiveDate) -> Vec<Item> {
    let Ok(b) = std::fs::read_to_string(day_file(d)) else { return vec![] };
    let mut list: Vec<Item> = b.lines().filter_map(|l| serde_json::from_str::<J>(l.trim()).ok()).filter(|o| o.is_object()).map(|o| from_json(&o)).filter(|i| !i.id.is_empty()).collect();
    list.sort_by(newer_first);
    list
}

fn class_threshold(c: Category, group: &str) -> f64 {
    match c {
        Category::Index => 1.0,
        Category::Stock => 2.0,
        Category::Commodity => 2.0,
        Category::Crypto => 3.0,
        Category::Forex => if group == "Majors" { 0.5 } else { f64::NAN },
        Category::Bond => f64::NAN,
    }
}
pub fn threshold(symbol: &str) -> f64 {
    instruments::find(symbol).map(|i| class_threshold(i.category, i.group)).unwrap_or(f64::NAN)
}

// ------------------------------------------------------------------------------------------------ state
struct Feed {
    id: &'static str,
    name: &'static str,
    url: &'static str,
    active_sec: i64,
    idle_sec: i64,
    last: Option<DateTime<Utc>>,
    error: String,
    busy: bool,
}
#[derive(Default)]
struct State {
    feeds: Vec<Feed>,
    owners: HashMap<String, bool>,
    live: Vec<Item>,
    ids: HashSet<String>,
    level: HashMap<String, i32>,
    move_since: HashMap<String, DateTime<Utc>>,
    universe: Vec<String>,
    last_received: Option<DateTime<Utc>>,
    last_fetch: Option<DateTime<Utc>>,
    inflight: i32,
    started: bool,
    /// Feed index → hash of the last body parsed and its parse error: the same body again adds nothing.
    parsed: HashMap<usize, (u64, String)>,
}
fn st() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(Default::default)
}
fn wake() -> &'static Notify {
    static N: OnceLock<Notify> = OnceLock::new();
    N.get_or_init(Notify::new)
}
impl State {
    fn any_active(&self) -> bool {
        self.owners.values().any(|a| *a)
    }
}

/// Loads the archive's live days, then runs the feeds, the movers and the releases for the whole session.
pub fn start() {
    {
        let mut s = st().lock();
        if s.started {
            return;
        }
        s.started = true;
        s.feeds = vec![
            Feed { id: "fj", name: "FinancialJuice", url: "https://www.financialjuice.com/feed.ashx?xy=rss", active_sec: 60, idle_sec: 600, last: None, error: String::new(), busy: false },
            Feed { id: "il", name: "investingLive", url: "https://investinglive.com/feed/", active_sec: 120, idle_sec: 900, last: None, error: String::new(), busy: false },
            Feed { id: "fed", name: "Federal Reserve", url: "https://www.federalreserve.gov/feeds/press_all.xml", active_sec: 600, idle_sec: 1800, last: None, error: String::new(), busy: false },
            Feed { id: "ecb", name: "ECB", url: "https://www.ecb.europa.eu/rss/press.html", active_sec: 600, idle_sec: 1800, last: None, error: String::new(), busy: false },
            Feed { id: "boe", name: "Bank of England", url: "https://www.bankofengland.co.uk/rss/news", active_sec: 600, idle_sec: 1800, last: None, error: String::new(), busy: false },
        ];
        let today = Utc::now().date_naive();
        let mut live = vec![];
        for d in 0..=LIVE_DAYS {
            for i in read_day(today - Duration::days(d)) {
                if s.ids.insert(i.id.clone()) {
                    live.push(i);
                }
            }
        }
        live.sort_by(newer_first);
        for i in &live {
            if i.kind != Kind::Mover || !i.change_pct.is_finite() {
                continue;
            }
            let thr = threshold(&i.symbol);
            if !thr.is_finite() {
                continue;
            }
            s.level.entry(i.symbol.clone()).or_insert((i.change_pct / thr).trunc() as i32);
            let e = s.move_since.entry(i.symbol.clone()).or_insert(i.time);
            if *e < i.time {
                *e = i.time;
            }
        }
        s.live = live;
        s.universe = instruments::instruments().iter().filter(|i| class_threshold(i.category, i.group).is_finite() && i.symbol != "VIX").map(|i| i.symbol.to_string()).collect();
    }
    std::thread::spawn(prune);
    let universe = st().lock().universe.clone();
    tokio::spawn(async move {
        dw_market::quotes::subscribe("wire", &universe, false, false).await;
    });
    // quotes → movers
    tokio::spawn(async {
        let mut rx = events::subscribe();
        loop {
            match rx.recv().await {
                Ok(e) if e.topic == "quotes" => {
                    let syms: Vec<String> = e.payload["quotes"].as_array().into_iter().flatten().filter_map(|q| q["symbol"].as_str().map(str::to_string)).collect();
                    on_quotes(&syms);
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                _ => {}
            }
        }
    });
    tokio::spawn(schedule_loop());
    calendar_changed();
}

fn prune() {
    let limit = Utc::now().date_naive() - Duration::days(ARCHIVE_DAYS);
    for e in std::fs::read_dir(paths::data("wire")).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        if let Some(d) = n.strip_suffix(".jsonl").and_then(crate::util::parse_date) {
            if d < limit {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

async fn schedule_loop() {
    loop {
        let now = Utc::now();
        let (due, next) = {
            let mut s = st().lock();
            let act = s.any_active();
            let mut due = vec![];
            let mut next: Option<DateTime<Utc>> = None;
            for (i, f) in s.feeds.iter_mut().enumerate() {
                let pace = Duration::seconds(if act { f.active_sec } else { f.idle_sec });
                let at = f.last.map(|l| l + pace).unwrap_or(now);
                if !f.busy && at <= now {
                    due.push(i);
                    f.busy = true;
                    f.last = Some(now);
                }
                let d2 = f.last.map(|l| l + pace).unwrap_or(now + Duration::seconds(5));
                if next.map(|n| d2 < n).unwrap_or(true) {
                    next = Some(d2);
                }
            }
            (due, next)
        };
        for i in due {
            tokio::spawn(fetch(i));
        }
        let ms = next.map(|n| (n - Utc::now()).num_milliseconds() + 50).unwrap_or(30_000).clamp(1000, 30 * 60 * 1000);
        tokio::select! {
            _ = tokio::time::sleep(std::time::Duration::from_millis(ms as u64)) => {}
            _ = wake().notified() => {}
        }
    }
}

async fn fetch(i: usize) {
    let (id, name, url, active_sec) = {
        let mut s = st().lock();
        s.inflight += 1;
        let f = &s.feeds[i];
        (f.id, f.name, f.url, f.active_sec)
    };
    let rep = net::fetch(net::Request::get(url).ttl((active_sec - 5).max(1) as u64).stale_on_error(false)).await;
    if !rep.ok() {
        {
            let mut s = st().lock();
            s.feeds[i].busy = false;
            s.feeds[i].error = rep.describe();
            s.inflight -= 1;
        }
        events::emit("wire", json!({ "added": [] }));
        return;
    }
    let hash = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        rep.body.hash(&mut h);
        h.finish()
    };
    // the body this feed gave last time: its items are all known already (ingest would add none), its error the same
    let known = st().lock().parsed.get(&i).filter(|(h, _)| *h == hash).map(|(_, e)| e.clone());
    let (items, error) = match known {
        Some(error) => (vec![], error),
        None => {
            let body = rep.body.clone();
            tokio::task::spawn_blocking(move || parse_feed(&body, id, name)).await.unwrap_or_default()
        }
    };
    {
        let mut s = st().lock();
        s.feeds[i].busy = false;
        s.feeds[i].error = error.clone();
        if error.is_empty() {
            s.last_fetch = Some(Utc::now());
        }
        s.inflight -= 1;
        s.parsed.insert(i, (hash, error));
    }
    if !ingest(items) {
        events::emit("wire", json!({ "added": [] }));
    }
}

/// Takes into `live` the items not seen yet, newest first, and drops the items (and their ids) that left the live days:
/// `ids` stays the ids of `live`, not every id of the session. An item older than the live days is not news, seen
/// before or not (one pruned and sent again by its feed is not announced again).
fn admit(s: &mut State, input: Vec<Item>, now: DateTime<Utc>) -> Vec<Item> {
    let floor = now - Duration::days(LIVE_DAYS);
    let mut fresh = vec![];
    for mut i in input {
        if i.time < floor {
            continue;
        }
        if i.time > now + Duration::seconds(120) {
            i.time = now;
        }
        if !s.ids.insert(i.id.clone()) {
            continue;
        }
        fresh.push(i);
    }
    fresh.sort_by(newer_first);
    s.live.extend(fresh.iter().cloned());
    s.live.sort_by(newer_first);
    let keep = s.live.partition_point(|l| l.time >= floor);
    for old in s.live.split_off(keep) {
        s.ids.remove(&old.id);
    }
    fresh
}

/// True when something new was added.
fn ingest(input: Vec<Item>) -> bool {
    let now = Utc::now();
    let fresh = {
        let mut s = st().lock();
        let fresh = admit(&mut s, input, now);
        if fresh.is_empty() {
            return false;
        }
        append(&fresh);
        for i in &fresh {
            if s.last_received.map(|l| i.time > l).unwrap_or(true) {
                s.last_received = Some(i.time);
            }
        }
        fresh
    };
    calendar::read_headlines(&fresh);
    events::emit("wire", json!({ "added": fresh.iter().map(view).collect::<Vec<_>>() }));
    true
}

fn append(items: &[Item]) {
    use std::io::Write;
    let mut chunks: HashMap<NaiveDate, String> = HashMap::new();
    for i in items {
        let c = chunks.entry(i.time.date_naive()).or_default();
        c.push_str(&serde_json::to_string(&to_json(i)).unwrap_or_default());
        c.push('\n');
    }
    for (d, c) in chunks {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(day_file(d)) {
            let _ = f.write_all(c.as_bytes());
        }
    }
}

fn on_quotes(symbols: &[String]) {
    let now = Utc::now();
    let mut fresh = vec![];
    let mut moved = false;
    {
        let mut s = st().lock();
        for sym in symbols {
            if !s.universe.contains(sym) {
                continue;
            }
            moved = true;
            let Some(q) = dw_market::quotes::quote(sym) else { continue };
            let (Some(price), Some(chg)) = (q.price, q.change_pct) else { continue };
            if q.time <= 0 {
                continue;
            }
            let thr = threshold(sym);
            let lvl = (chg / thr).trunc() as i32;
            if lvl == 0 {
                s.level.remove(sym);
                continue;
            }
            let qt = Utc.timestamp_opt(q.time, 0).single().unwrap_or(now);
            let t = if (now - qt).num_seconds() > 1800 { qt } else { now };
            let had = s.level.get(sym).copied().unwrap_or(0);
            if (had > 0) == (lvl > 0) && lvl.abs() <= had.abs() {
                continue;
            }
            s.level.insert(sym.clone(), lvl);
            let inst = instruments::find(sym);
            let name = inst.map(|i| i.name).unwrap_or(sym);
            let dec = inst.map(|i| i.decimals as usize).unwrap_or(2);
            let pct = format!("{}{:.2}%", if chg > 0.0 { "+" } else if chg < 0.0 { "-" } else { "" }, chg.abs());
            fresh.push(Item {
                kind: Kind::Mover, time: t, symbol: sym.clone(), change_pct: chg, price, source: "Deepwater".into(),
                id: format!("mv:{}:{}:{}", sym, t.format("%Y%m%d"), lvl),
                text: format!("{} {} — now {}", name, pct, grouped(price, dec)),
                ..Default::default()
            });
            s.move_since.insert(sym.clone(), t);
        }
    }
    if !fresh.is_empty() {
        ingest(fresh);
    }
    if moved {
        events::emit("wire.movers", json!({}));
    }
}

/// Coalesced (200 ms) re-read of the calendar's released figures (the Qt app's ReleaseSource::changed).
pub fn calendar_changed() {
    static ARMED: OnceLock<Mutex<bool>> = OnceLock::new();
    let a = ARMED.get_or_init(|| Mutex::new(false));
    {
        let mut g = a.lock();
        if *g {
            return;
        }
        *g = true;
    }
    if let Ok(rt) = tokio::runtime::Handle::try_current() {
        rt.spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            *a.lock() = false;
            on_releases();
            events::emit("wire.releases", json!({}));
        });
    } else {
        *a.lock() = false;
    }
}

/// Test hook DW_WIRE_RELEASES=<file.json> (the Qt app's ReleaseSource FileSource): the releases are read from a JSON
/// array of real events captured from a calendar ([{"time":"2026-11-13T13:30:00Z","currency":"USD","title":"CPI m/m",
/// "impact":3,"actual":"0.3%","forecast":"0.2%","previous":"0.4%"}, …]) instead of the calendar. Test profiles only: a
/// fixture must never feed the user's real wire archive.
fn release_fixture() -> Option<&'static Vec<Item>> {
    static F: OnceLock<Option<Vec<Item>>> = OnceLock::new();
    F.get_or_init(|| {
        let path = std::env::var("DW_WIRE_RELEASES").ok().filter(|p| !p.is_empty())?;
        if !dw_core::settings::is_test_profile() {
            return None;
        }
        let arr: Vec<J> = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let s = |o: &J, k: &str| o[k].as_str().unwrap_or_default().to_string();
        Some(
            arr.iter()
                .filter_map(|o| {
                    let time = DateTime::parse_from_rfc3339(o["time"].as_str()?).ok()?.with_timezone(&Utc);
                    let (ccy, title, a, f, p) = (s(o, "currency"), s(o, "title"), s(o, "actual"), s(o, "forecast"), s(o, "previous"));
                    Some(Item {
                        kind: Kind::Release, time, id: format!("rel:{}|{}|{}", s(o, "time"), ccy, title), impact: o["impact"].as_i64().unwrap_or(0) as i32,
                        text: release_text(&ccy, &title, &a, &f, &p), currency: ccy, actual: a, forecast: f, previous: p,
                        source: "test file (DW_WIRE_RELEASES)".into(), ..Default::default()
                    })
                })
                .collect(),
        )
    })
    .as_ref()
}

fn on_releases() {
    if !st().lock().started {
        return;
    }
    let now = Utc::now();
    if let Some(fx) = release_fixture() {
        let from = now - Duration::days(LIVE_DAYS);
        ingest(fx.iter().filter(|i| !i.actual.is_empty() && i.impact > 0 && i.time >= from && i.time < now + Duration::seconds(60)).cloned().collect());
        return;
    }
    let attribution = attribution();
    let fresh: Vec<Item> = calendar::events_between(now - Duration::days(LIVE_DAYS), now + Duration::seconds(60))
        .into_iter()
        .filter(|e| e.released() && e.impact as i32 > 0)
        .map(|e| Item {
            kind: Kind::Release, time: e.time, id: format!("rel:{}", e.key), currency: e.currency.clone(), impact: e.impact as i32,
            actual: e.actual.text.clone(), forecast: e.forecast.text.clone(), previous: e.previous.text.clone(), source: attribution.clone(),
            text: release_text(&e.currency, &e.title, &e.actual.text, &e.forecast.text, &e.previous.text), ..Default::default()
        })
        .collect();
    ingest(fresh);
}

pub fn attribution() -> String {
    if release_fixture().is_some() {
        return "test file (DW_WIRE_RELEASES)".into();
    }
    tr("news", "ForexFactory weekly calendar · actuals: Myfxbook, wire headlines, official series")
}

// ------------------------------------------------------------------------------------------------ reads
pub fn set_active(owner: &str, active: bool) {
    let (was, now) = {
        let mut s = st().lock();
        let was = s.any_active();
        if active {
            s.owners.insert(owner.to_string(), true);
        } else {
            s.owners.remove(owner);
        }
        (was, s.any_active())
    };
    if was != now {
        tokio::spawn(async move { dw_market::quotes::set_active("wire", now).await });
        if now {
            let u = st().lock().universe.clone();
            on_quotes(&u);
            wake().notify_one();
        }
    }
}

/// Polls now every feed whose last request is older than its active pace (never faster).
pub fn refresh_now() {
    let now = Utc::now();
    let due: Vec<usize> = {
        let mut s = st().lock();
        let mut due = vec![];
        for (i, f) in s.feeds.iter_mut().enumerate() {
            if !f.busy && f.last.map(|l| (now - l).num_seconds() >= f.active_sec).unwrap_or(true) {
                f.busy = true;
                f.last = Some(now);
                due.push(i);
            }
        }
        due
    };
    for i in due {
        tokio::spawn(fetch(i));
    }
}
pub fn busy() -> bool {
    st().lock().inflight > 0
}

fn kept(f: Filter, k: Kind) -> bool {
    match f {
        Filter::All => true,
        Filter::Data => k == Kind::Headline,
        Filter::Movers => k == Kind::Mover,
        Filter::Releases => k == Kind::Release,
    }
}

/// Live items (last 24 h, at least the newest 150), newest first. max < 0: all.
pub fn items(f: Filter, max: i64) -> Vec<Item> {
    let s = st().lock();
    items_of(&s.live, f, max)
}
fn items_of(live: &[Item], f: Filter, max: i64) -> Vec<Item> {
    let floor = Utc::now() - Duration::hours(24);
    let mut out: Vec<Item> = vec![];
    for i in live {
        if i.time < floor && out.len() >= 150 {
            break;
        }
        if kept(f, i.kind) {
            out.push(i.clone());
        }
        if max >= 0 && out.len() as i64 >= max {
            break;
        }
    }
    if f != Filter::All && max < 0 {
        let all = items_of(live, Filter::All, -1);
        if let Some(oldest) = all.last().map(|i| i.time) {
            while out.last().map(|l| l.time < oldest).unwrap_or(false) {
                out.pop();
            }
        }
    }
    out
}
/// count(All), count(Data), count(Movers), count(Releases).
pub fn counts() -> [usize; 4] {
    let s = st().lock();
    [Filter::All, Filter::Data, Filter::Movers, Filter::Releases].map(|f| items_of(&s.live, f, -1).len())
}

/// Archived items with from <= time < to (reads the day files it needs), newest first.
pub fn between(from: DateTime<Utc>, to: DateTime<Utc>) -> Vec<Item> {
    let mut out = vec![];
    if to <= from {
        return out;
    }
    let mut seen = HashSet::new();
    let mut d = from.date_naive();
    while d <= to.date_naive() {
        for i in read_day(d) {
            if i.time >= from && i.time < to && seen.insert(i.id.clone()) {
                out.push(i);
            }
        }
        d += Duration::days(1);
    }
    out.sort_by(newer_first);
    out
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Move {
    pub symbol: String,
    pub name: String,
    pub change_pct: f64,
    pub price: f64,
    pub decimals: u8,
    /// When the current level was first crossed (the mover item's time).
    pub since: Option<DateTime<Utc>>,
}
/// Instruments beyond their threshold right now, most recent level first.
pub fn movers() -> Vec<Move> {
    let s = st().lock();
    let mut out = vec![];
    for sym in &s.universe {
        let Some(q) = dw_market::quotes::quote(sym) else { continue };
        let (Some(price), Some(chg)) = (q.price, q.change_pct) else { continue };
        if chg.abs() < threshold(sym) {
            continue;
        }
        let inst = instruments::find(sym);
        out.push(Move {
            symbol: sym.clone(), name: inst.map(|i| i.name.to_string()).unwrap_or(sym.clone()), change_pct: chg, price,
            decimals: inst.map(|i| i.decimals).unwrap_or(2),
            since: s.move_since.get(sym).copied().or_else(|| Utc.timestamp_opt(q.time, 0).single()),
        });
    }
    out.sort_by(|a, b| b.since.cmp(&a.since));
    out
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub last_received: Option<DateTime<Utc>>,
    pub last_fetch: Option<DateTime<Utc>>,
    pub releases_connected: bool,
    pub calendar_refresh: Option<DateTime<Utc>>,
    pub attribution: String,
    /// "investingLive: HTTP 503" …
    pub feed_errors: Vec<String>,
    pub busy: bool,
    pub counts: [usize; 4],
}
pub fn status() -> Status {
    let (lr, lf, errs, busy) = {
        let s = st().lock();
        (s.last_received, s.last_fetch, s.feeds.iter().filter(|f| !f.error.is_empty()).map(|f| format!("{}: {}", f.name, f.error)).collect(), s.inflight > 0)
    };
    Status { last_received: lr, last_fetch: lf, releases_connected: true, calendar_refresh: calendar::last_refresh(), attribution: attribution(), feed_errors: errs, busy, counts: counts() }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dates() {
        assert_eq!(parse_rfc822("Sat, 14 Nov 2026 15:09:00 GMT").unwrap().to_rfc3339(), "2026-11-14T15:09:00+00:00");
        assert_eq!(parse_rfc822("Sat, 14 Nov 2026 10:09 EST").unwrap().to_rfc3339(), "2026-11-14T15:09:00+00:00");
        assert_eq!(parse_rfc822("Sat, 14 Nov 2026 16:09:00 +0100").unwrap().to_rfc3339(), "2026-11-14T15:09:00+00:00");
        assert_eq!(parse_rfc822("2026-11-14T15:09:00Z").unwrap().to_rfc3339(), "2026-11-14T15:09:00+00:00");
        // five bytes, not five ASCII characters: no panic, the offset is not read
        assert_eq!(parse_rfc822("Sat, 14 Nov 2026 15:09:00 +1é1").unwrap().to_rfc3339(), "2026-11-14T15:09:00+00:00");
    }
    #[test]
    fn pruned_items_leave_the_dedup_set() {
        let now = Utc.with_ymd_and_hms(2026, 12, 10, 12, 0, 0).unwrap();
        let it = |id: &str, hours: i64| Item { id: id.into(), time: now - Duration::hours(hours), ..Default::default() };
        let mut s = State::default();
        let old = 24 * LIVE_DAYS - 22;
        assert_eq!(admit(&mut s, vec![it("a", 1), it("b", old)], now).len(), 2);
        // seen: not added twice
        assert!(admit(&mut s, vec![it("a", 1)], now).is_empty());
        // a day later "b" leaves the live days, its id with it; "a" is still deduplicated
        let later = now + Duration::days(1);
        assert_eq!(admit(&mut s, vec![it("c", -23)], later).len(), 1);
        assert_eq!(s.live.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), vec!["c", "a"]);
        assert_eq!(s.ids.len(), 2);
        assert!(!s.ids.contains("b"));
        assert!(admit(&mut s, vec![it("a", 1)], later).is_empty());
        // "b" sent again by its feed: too old to be news, not announced again
        assert!(admit(&mut s, vec![it("b", old)], later).is_empty());
        assert!(!s.ids.contains("b"));
    }
    #[test]
    fn feed() {
        let xml = br#"<?xml version="1.0"?><rss><channel><item><title>FinancialJuice: US CPI &amp; more</title><link>https://x/1</link>
            <guid>abc</guid><pubDate>Sat, 14 Nov 2026 15:09:00 GMT</pubDate></item></channel></rss>"#;
        let (items, err) = parse_feed(xml, "fj", "FinancialJuice");
        assert!(err.is_empty());
        assert_eq!(items[0].text, "US CPI & more");
        assert_eq!(items[0].id, "fj:abc");
        assert_eq!(release_text("USD", "CPI m/m", "0.3%", "", "0.4%"), "US CPI m/m Actual 0.3% (Forecast -, Previous 0.4%)");
    }
}
