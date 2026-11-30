//! News aggregation from public RSS/Atom feeds (the Qt app's news::Feed): News › News Feed; usable by Squawk, Session
//! Recap, Overview. Each story keeps what its feed gives (headline, summary, sanitised body HTML, image, source,
//! author, time, link); topics and impact are computed by Deepwater with keyword rules (`classify`). Stories are
//! archived 4 days in `paths::data("news/feed")/stories.json` (the Qt app's file). Polled only while a page is active
//! (`feed.setActive`). Pushes `feed` = `{}` when the stories or the errors changed.
use crate::rss;
use crate::util::{iso, parse_iso, simplified};
use chrono::{DateTime, Duration, NaiveDateTime, TimeZone, Utc};
use dw_core::i18n::tr;
use dw_core::{events, net, paths, settings, Access, Registry, Source};
use fancy_regex::Regex as FRegex;
use parking_lot::Mutex;
use regex::Regex;
use serde::Serialize;
use serde_json::{json, Value as J};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

pub fn register_sources(r: &mut Registry) {
    let s = |id: &str, publisher: &str, hosts: &[&str], pace: u64, data: &str, terms: &str, pages: &[&str]| Source {
        id: id.into(), publisher: publisher.into(), hosts: hosts.iter().map(|h| h.to_string()).collect(), access: Access::Keyless, pace_ms: pace,
        data: data.into(), terms: terms.into(), pages: pages.iter().map(|p| p.to_string()).collect(), ..Default::default()
    };
    r.source(s("investing-rss", "Investing.com", &["www.investing.com"], 20_000, "News RSS (all news, economy, economic indicators, forex, stock market)",
        "RSS feeds published by Investing.com for readers; headlines link back to the site; polled every 5 min", &["news/news-feed"]));
    r.source(s("investinglive", "investingLive (ex-ForexLive)", &["investinglive.com", "www.investinglive.com"], 10_000, "Breaking FX news RSS with the article body",
        "Public RSS feed; robots.txt allows feeds for ordinary agents; shown with the source name and a link", &["news/news-feed"]));
    r.source(s("yahoo-rss", "Yahoo Finance", &["feeds.finance.yahoo.com"], 20_000, "Headline RSS for S&P 500, Dow, Nasdaq, EUR/USD, gold, crude",
        "Public RSS for personal use with attribution", &["news/news-feed"]));
    r.source(s("cnbc-rss", "CNBC", &["www.cnbc.com"], 20_000, "Top news, economy, finance and earnings RSS",
        "Public RSS feeds for personal, non-commercial use with attribution", &["news/news-feed"]));
    r.source(s("marketwatch-rss", "MarketWatch (Dow Jones)", &["feeds.content.dowjones.io"], 20_000, "Top stories, MarketPulse and real-time headline RSS",
        "Public RSS feeds for personal, non-commercial use with attribution", &["news/news-feed"]));
    r.source(s("financialjuice", "FinancialJuice", &["www.financialjuice.com"], 60_000, "Headline wire RSS",
        "Public RSS feed; the publisher asks for one request per minute at most", &["news/news-feed", "news/squawk"]));
    r.source(s("nasdaq-rss", "Nasdaq", &["www.nasdaq.com"], 30_000, "Markets RSS", "Public RSS; robots.txt asks a 30 s crawl delay", &["news/news-feed"]));
    r.source(s("fed-rss", "Federal Reserve", &["www.federalreserve.gov"], 5000, "Press releases RSS", "US government work, public domain", &["news/news-feed"]));
    r.source(s("ecb-rss", "European Central Bank", &["www.ecb.europa.eu"], 5000, "Press releases and speeches RSS",
        "ECB website content may be reused with the source acknowledged", &["news/news-feed"]));
    r.source(s("boe-rss", "Bank of England", &["www.bankofengland.co.uk"], 5000, "News RSS",
        "Bank of England website terms: reuse with attribution (Open Government Licence for most content)", &["news/news-feed"]));
    r.source(s("news-images", "Feed images (publishers' CDNs)",
        &["content-media.investing.com", "i-invdn-com.investing.com", "images.mktw.net", "s.yimg.com", "media.zenfs.com", "image.cnbcfm.com", "investinglive.com"],
        300, "Story images referenced by the RSS feeds (enclosure / media:content)",
        "Shown next to the story with its source, as an RSS reader does; cached 7 days", &["news/news-feed"]));
}

// ------------------------------------------------------------------------------------------------ topics
pub const CENTRAL_BANK: u32 = 1;
pub const INFLATION: u32 = 2;
pub const EMPLOYMENT: u32 = 4;
pub const GDP: u32 = 8;
pub const PMI: u32 = 16;
pub const RETAIL_SALES: u32 = 32;
pub const EARNINGS: u32 = 64;
pub const ALL_TOPICS: [u32; 7] = [CENTRAL_BANK, INFLATION, EMPLOYMENT, GDP, PMI, RETAIL_SALES, EARNINGS];
pub fn topic_name(t: u32) -> String {
    tr("news", match t {
        CENTRAL_BANK => "CENTRAL BANK",
        INFLATION => "INFLATION",
        EMPLOYMENT => "EMPLOYMENT",
        GDP => "GDP",
        PMI => "PMI",
        RETAIL_SALES => "RETAIL SALES",
        EARNINGS => "EARNINGS",
        _ => return String::new(),
    })
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Story {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub content_html: String,
    pub image: String,
    pub source_id: String,
    pub source: String,
    pub author: String,
    pub time: Option<DateTime<Utc>>,
    pub link: String,
    /// Bit set of the topics (1 central bank, 2 inflation, 4 employment, 8 GDP, 16 PMI, 32 retail sales, 64 earnings).
    pub topics: u32,
    /// 0 none, 1 important, 2 high.
    pub impact: i32,
    pub score: i32,
    pub market: i32,
    pub lifestyle: bool,
}
impl Story {
    pub fn primary_topic(&self) -> u32 {
        ALL_TOPICS.into_iter().find(|t| self.topics & t != 0).unwrap_or(0)
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedSource {
    pub id: &'static str,
    pub name: String,
    pub site: &'static str,
    pub urls: Vec<&'static str>,
    pub poll_sec: i64,
}

fn re(p: &str) -> Regex {
    Regex::new(p).unwrap()
}

/// Topic and impact rules (exposed so other pages tag their own headlines the same way).
pub fn classify(s: &mut Story) {
    struct R {
        cb: FRegex,
        infl: Regex,
        emp: Regex,
        gdp: Regex,
        pmi: Regex,
        retail: Regex,
        earn: Regex,
        decision: Regex,
        data: Regex,
        major: Regex,
        mkt: Regex,
        life: Regex,
        life401: Regex,
        first_person_q: Regex,
    }
    static RS: OnceLock<R> = OnceLock::new();
    let r = RS.get_or_init(|| R {
        cb: FRegex::new(r"(?i)\b(fed(?! up)|feds|fomc|federal reserve|ecb|boe|boj|snb|rba|rbnz|boc|pboc|central banks?|bank of (england|japan|canada)|reserve bank|powell|lagarde|bailey|ueda|macklem|bullock|warsh|rate (hikes?|cuts?|decision)|interest rates?|monetary policy|policy rate|hawkish|dovish|fomc minutes|bank rate)\b").unwrap(),
        infl: re(r"(?i)\b(inflation|cpi|pce|ppi|consumer prices?|price index|deflation|disinflation|hicp)\b"),
        emp: re(r"(?i)\b(jobs?|payrolls?|nonfarm|non-farm|unemployment|jobless|employment|labou?r market|wages?|hiring|layoffs?|claimant)\b"),
        gdp: re(r"(?i)\b(gdp|gross domestic product|economic growth|recession|economy (grew|shrank|contract\w*|expand\w*))\b"),
        pmi: re(r"(?i)\b(pmi|ism|purchasing managers)\b"),
        retail: re(r"(?i)\b(retail sales|consumer spending|retail spending)\b"),
        earn: re(r"(?i)\b(earnings|quarterly results|q[1-4] results|eps|quarterly profit|profit warning|guidance|beats estimates|misses estimates|revenue forecast)\b"),
        decision: re(r"(?i)\b(rate decision|raises rates|hikes rates|cuts rates|holds rates|leaves rates|keeps rates|rate hike|rate cut|fomc|policy meeting|minutes|press conference|basis points?|bps)\b"),
        data: re(r"(?i)(\d[\d.,]*\s?%?\s*(vs|versus)\.?\s*[-+]?\d)|\b(expected|estimates?|forecast|consensus)\b"),
        major: re(r"(?i)\b(us|u\.s\.|united states|euro ?zone|euro area|uk|britain|british|japan|china|germany|canada|australia|fed|ecb|boj|boe)\b"),
        mkt: re(r"(?i)\b(stocks?|equit(y|ies)|shares|yields?|treasur(y|ies)|bonds?|dollar|euro|yen|sterling|currenc(y|ies)|forex|fx|oil|crude|opec|gold|copper|s&p|nasdaq|dow|futures|markets?|tariffs?|recession|economy|economic|gdp|inflation|rates?|fed|ecb|boj|boe|central bank|bitcoin|earnings|guidance)\b"),
        life: re(r"(?i)\b(my (husband|wife|brother|sister|mother|mom|father|dad|parents|daughter|son|partner|boyfriend|girlfriend|ex)|i'?m \d\d|retire(e|es|ment)?|social security|401\(k\)|\bira\b|inheritance|estate plan|will\b.*\b(sister|brother)|moneyist|dear|should i\b|credit cards?|savings accounts?|cd rates|mortgage rates today|wedding|divorce|recipe|vacation|travel tips|millionaire|best .* to buy|stocks? to buy|buy this|should you (buy|invest)|here'?s why|what'?s the catch|dividend stocks?|growth stocks? to|passive income|motley fool|medicare|caregiv\w*|enroll\w*|tips (for|to)|ways to|your (money|finances|savings|paycheck|retirement)|how much (you|to)|nest egg|annuit\w*|financial advisers?|financial planners?|widow\w*|in-laws|stepchildren|stepkids|estranged)\b"),
        life401: re(r"(?i)(\b401\(k|\bIRA\b|\bRoth\b)"),
        first_person_q: re(r#"(?i)(^|[\s«"“])(i|i've|i'm|i’m|we|my)\b.*\?\s*$"#),
    });
    let summary: String = s.summary.chars().take(280).collect();
    let text = format!("{} {}", s.title, summary);
    let mut t = 0;
    if r.cb.is_match(&text).unwrap_or(false) {
        t |= CENTRAL_BANK;
    }
    if r.infl.is_match(&text) {
        t |= INFLATION;
    }
    if r.emp.is_match(&text) {
        t |= EMPLOYMENT;
    }
    if r.gdp.is_match(&text) {
        t |= GDP;
    }
    if r.pmi.is_match(&text) {
        t |= PMI;
    }
    if r.retail.is_match(&text) {
        t |= RETAIL_SALES;
    }
    if r.earn.is_match(&s.title) {
        t |= EARNINGS;
    }
    s.topics = t;
    let mut score = 0;
    if t & CENTRAL_BANK != 0 {
        score += 2;
    }
    if r.decision.is_match(&s.title) && t & CENTRAL_BANK != 0 {
        score += 2;
    }
    if t & (INFLATION | EMPLOYMENT | GDP) != 0 {
        score += 2;
    }
    if t & (PMI | RETAIL_SALES) != 0 {
        score += 1;
    }
    if t & EARNINGS != 0 {
        score += 1;
    }
    if t != 0 && r.data.is_match(&s.title) {
        score += 1;
    }
    if t != 0 && r.major.is_match(&s.title) {
        score += 1;
    }
    s.score = score;
    let s200: String = s.summary.chars().take(200).collect();
    s.market = r.mkt.find_iter(&format!("{} {}", s.title, s200)).count() as i32;
    let tt = s.title.replace('\u{2019}', "'");
    s.lifestyle = r.life.is_match(&tt) || r.life401.is_match(&tt) || r.first_person_q.is_match(&tt) || s.link.contains("fool.com") || s.link.contains("/personal-finance/");
    s.impact = if score >= 5 { 2 } else if score >= 2 { 1 } else { 0 };
}

// ------------------------------------------------------------------------------------------------ parsing
fn decode_entities(s: &str) -> String {
    static NUM: OnceLock<Regex> = OnceLock::new();
    let num = NUM.get_or_init(|| re(r"&#(x?[0-9a-fA-F]+);"));
    let out = num.replace_all(s, |c: &regex::Captures| {
        let n = &c[1];
        let cp = if let Some(h) = n.strip_prefix('x') { u32::from_str_radix(h, 16).ok() } else { n.parse().ok() };
        cp.and_then(char::from_u32).map(|c| c.to_string()).unwrap_or_default()
    });
    out.replace("&nbsp;", " ").replace("&quot;", "\"").replace("&apos;", "'").replace("&#39;", "'").replace("&lt;", "<").replace("&gt;", ">")
        .replace("&rsquo;", "’").replace("&lsquo;", "‘").replace("&ldquo;", "“").replace("&rdquo;", "”").replace("&mdash;", "—").replace("&ndash;", "–")
        .replace("&hellip;", "…").replace("&amp;", "&")
}
pub fn plain(html: &str) -> String {
    static BR: OnceLock<Regex> = OnceLock::new();
    static TAGS: OnceLock<Regex> = OnceLock::new();
    let s = BR.get_or_init(|| re(r"(?i)<\s*(br|/p|/li|/h\d)\s*/?>")).replace_all(html, " ");
    let s = TAGS.get_or_init(|| re(r"<[^>]*>")).replace_all(&s, "");
    simplified(&decode_entities(&s))
}
fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}
/// A small safe subset of tags for the reader.
fn sanitize(html: &str, first_image: &mut String) -> String {
    static DROP: OnceLock<FRegex> = OnceLock::new();
    static IMG: OnceLock<Regex> = OnceLock::new();
    static TAG: OnceLock<Regex> = OnceLock::new();
    static HREF: OnceLock<Regex> = OnceLock::new();
    let drop = DROP.get_or_init(|| FRegex::new(r"(?is)<(script|style|iframe|noscript|form|svg|video|object)[^>]*>.*?</\1>").unwrap());
    let s = drop.replace_all(html, "").into_owned();
    if let Some(m) = IMG.get_or_init(|| re(r#"(?i)<img[^>]*\bsrc\s*=\s*["']([^"']+)["']"#)).captures(&s) {
        *first_image = decode_entities(&m[1]);
    }
    const KEEP: &[&str] = &["p", "h1", "h2", "h3", "h4", "ul", "ol", "li", "b", "strong", "i", "em", "br", "blockquote", "a"];
    let tag = TAG.get_or_init(|| re(r"<(/?)([a-zA-Z0-9]+)([^>]*)>"));
    let href = HREF.get_or_init(|| re(r#"(?i)\bhref\s*=\s*["']([^"']+)["']"#));
    let mut out = String::new();
    let mut last = 0;
    for m in tag.captures_iter(&s) {
        let all = m.get(0).unwrap();
        out.push_str(&s[last..all.start()]);
        last = all.end();
        let mut name = m[2].to_lowercase();
        if name == "h1" {
            name = "h2".into();
        }
        if !KEEP.contains(&name.as_str()) {
            continue;
        }
        if name == "a" && m[1].is_empty() {
            match href.captures(&m[3]) {
                Some(h) => out.push_str(&format!("<a href=\"{}\">", html_escape(&h[1]))),
                None => out.push_str("<a>"),
            }
        } else {
            out.push_str(&format!("<{}{}>", &m[1], name));
        }
    }
    out.push_str(&s[last..]);
    out.trim().to_string()
}
fn parse_date(s: &str) -> Option<DateTime<Utc>> {
    let mut s = s.trim().to_string();
    if let Some(t) = parse_iso(&s).filter(|_| s.contains('T')) {
        return Some(t);
    }
    if let Ok(t) = NaiveDateTime::parse_from_str(&s, "%Y-%m-%d %H:%M:%S") {
        return Some(Utc.from_utc_datetime(&t));
    }
    for (a, b) in [(" GMT", " +0000"), (" UTC", " +0000"), (" UT", " +0000"), (" Z", " +0000"), (" EST", " -0500"), (" EDT", " -0400"), (" CET", " +0100"), (" CEST", " +0200")] {
        if s.ends_with(a) {
            s = format!("{}{b}", &s[..s.len() - a.len()]);
            break;
        }
    }
    if let Ok(t) = DateTime::parse_from_rfc2822(&s) {
        return Some(t.with_timezone(&Utc));
    }
    static NOSEC: OnceLock<Regex> = OnceLock::new();
    let m = NOSEC.get_or_init(|| re(r"^(?:\w+, )?(\d{1,2}) (\w{3}) (\d{4}) (\d{2}):(\d{2}) ([+-]\d{4})$")).captures(&s)?;
    let t = NaiveDateTime::parse_from_str(&format!("{} {} {} {}:{}", &m[1], &m[2], &m[3], &m[4], &m[5]), "%d %b %Y %H:%M").ok()?;
    let z = &m[6];
    let off = z[1..3].parse::<i64>().ok()? * 3600 + z[3..5].parse::<i64>().ok()? * 60;
    Some(Utc.from_utc_datetime(&t) - Duration::seconds(if z.starts_with('-') { -off } else { off }))
}

fn parse_feed(body: &[u8], src: &FeedSource) -> Vec<Story> {
    let Ok(nodes) = rss::items(body) else { return vec![] };
    static FJ: OnceLock<Regex> = OnceLock::new();
    let fj = FJ.get_or_init(|| re(r"^FinancialJuice:\s*"));
    let mut out = vec![];
    for n in nodes {
        let mut cur = Story::default();
        let (mut desc, mut content) = (String::new(), String::new());
        for c in &n.children {
            let (name, q) = (c.name.as_str(), c.qname.as_str());
            match name {
                "title" => cur.title = simplified(&decode_entities(&c.text)),
                "link" => {
                    if let Some(h) = c.attr("href").filter(|h| !h.is_empty()) {
                        if cur.link.is_empty() || c.attr("rel") == Some("alternate") {
                            cur.link = h.to_string();
                        }
                    } else {
                        cur.link = c.text.trim().to_string();
                    }
                }
                "guid" | "id" => {
                    if cur.id.is_empty() {
                        cur.id = c.text.trim().to_string();
                    }
                }
                "pubDate" | "published" => cur.time = parse_date(&c.text),
                "updated" if cur.time.is_none() => cur.time = parse_date(&c.text),
                "date" if q == "dc:date" && cur.time.is_none() => cur.time = parse_date(&c.text),
                "description" | "summary" => desc = c.text.clone(),
                "encoded" | "content" if q == "content:encoded" || name == "content" => {
                    if let Some(u) = c.attr("url") {
                        if cur.image.is_empty() {
                            cur.image = u.to_string();
                        }
                    } else {
                        content = c.text.clone();
                    }
                }
                "creator" | "author" => {
                    let a = simplified(&c.text);
                    if cur.author.is_empty() && !a.contains(".com") && !a.is_empty() {
                        cur.author = a;
                    }
                }
                "enclosure" | "thumbnail" => {
                    let ty = c.attr("type").unwrap_or("");
                    if cur.image.is_empty() && (ty.is_empty() || ty.starts_with("image")) {
                        cur.image = c.attr("url").unwrap_or("").to_string();
                    }
                }
                _ => {}
            }
        }
        if cur.title.is_empty() {
            continue;
        }
        if src.id == "financialjuice" {
            cur.title = fj.replace(&cur.title, "").into_owned();
        }
        let body = if content.len() > desc.len() { &content } else { &desc };
        let mut img = String::new();
        if body.contains('<') {
            cur.content_html = sanitize(body, &mut img);
            if plain(&cur.content_html).chars().count() < 400 {
                cur.content_html.clear();
            }
        }
        if cur.image.is_empty() && !img.is_empty() {
            cur.image = img;
        }
        cur.summary = plain(if desc.is_empty() { &content } else { &desc });
        if cur.summary == cur.title {
            cur.summary.clear();
        }
        if cur.summary.chars().count() > 600 {
            let cut: String = cur.summary.chars().take(600).collect();
            cur.summary = format!("{}…", cut.rsplit_once(' ').map(|x| x.0).unwrap_or(&cut));
        }
        if !cur.link.is_empty() {
            cur.id = cur.link.clone();
        }
        if cur.id.is_empty() {
            cur.id = format!("{}:{}", src.id, cur.title);
        }
        if cur.time.is_none() {
            cur.time = Some(Utc::now());
        }
        cur.source_id = src.id.into();
        cur.source = src.name.clone();
        if src.id == "centralbanks" {
            let h = url_host(&cur.link);
            cur.author = if h.contains("federalreserve") { "Federal Reserve" } else if h.contains("ecb") { "ECB" } else if h.contains("bankofengland") { "Bank of England" } else { "" }.into();
        }
        classify(&mut cur);
        central_bank_boost(&mut cur);
        out.push(cur);
    }
    out
}
fn url_host(u: &str) -> String {
    u.split("://").nth(1).and_then(|r| r.split('/').next()).unwrap_or("").to_lowercase()
}
fn central_bank_boost(s: &mut Story) {
    if s.source_id == "centralbanks" {
        s.topics |= CENTRAL_BANK;
        if s.score < 2 {
            s.score = 2;
            s.impact = 1;
        }
    }
}

pub fn sources() -> Vec<FeedSource> {
    vec![
        FeedSource { id: "investing", name: "INVESTING.COM".into(), site: "investing.com", urls: vec!["https://www.investing.com/rss/news.rss", "https://www.investing.com/rss/news_14.rss",
            "https://www.investing.com/rss/news_95.rss", "https://www.investing.com/rss/news_1.rss", "https://www.investing.com/rss/news_25.rss"], poll_sec: 300 },
        FeedSource { id: "investinglive", name: "INVESTINGLIVE".into(), site: "investinglive.com", urls: vec!["https://investinglive.com/feed/"], poll_sec: 120 },
        FeedSource { id: "yahoo", name: "YAHOO FINANCE".into(), site: "finance.yahoo.com",
            urls: vec!["https://feeds.finance.yahoo.com/rss/2.0/headline?s=%5EGSPC,%5EDJI,%5EIXIC,EURUSD=X,GC=F,CL=F&region=US&lang=en-US"], poll_sec: 300 },
        FeedSource { id: "cnbc", name: "CNBC".into(), site: "cnbc.com", urls: vec!["https://www.cnbc.com/id/100003114/device/rss/rss.html", "https://www.cnbc.com/id/20910258/device/rss/rss.html",
            "https://www.cnbc.com/id/10000664/device/rss/rss.html", "https://www.cnbc.com/id/15839135/device/rss/rss.html"], poll_sec: 120 },
        FeedSource { id: "marketwatch", name: "MARKETWATCH".into(), site: "marketwatch.com", urls: vec!["https://feeds.content.dowjones.io/public/rss/mw_topstories",
            "https://feeds.content.dowjones.io/public/rss/mw_marketpulse", "https://feeds.content.dowjones.io/public/rss/mw_realtimeheadlines"], poll_sec: 120 },
        FeedSource { id: "centralbanks", name: tr("news", "CENTRAL BANKS"), site: "federalreserve.gov · ecb.europa.eu · bankofengland.co.uk",
            urls: vec!["https://www.federalreserve.gov/feeds/press_all.xml", "https://www.ecb.europa.eu/rss/press.html", "https://www.bankofengland.co.uk/rss/news"], poll_sec: 300 },
        FeedSource { id: "financialjuice", name: "FINANCIALJUICE".into(), site: "financialjuice.com", urls: vec!["https://www.financialjuice.com/feed.ashx?xy=rss"], poll_sec: 120 },
        FeedSource { id: "nasdaq", name: "NASDAQ".into(), site: "nasdaq.com", urls: vec!["https://www.nasdaq.com/feed/rssoutbound?category=Markets"], poll_sec: 600 },
    ]
}
/// Off by default: FinancialJuice and Nasdaq, Investing.com (its robots.txt answers 403 to our user agent).
pub fn default_sources_off() -> Vec<String> {
    vec!["financialjuice".into(), "nasdaq".into(), "investing".into()]
}

// ------------------------------------------------------------------------------------------------ state
#[derive(Default)]
struct State {
    stories: Vec<Story>,
    index: HashMap<String, usize>,
    last_poll: HashMap<String, DateTime<Utc>>,
    errors: HashMap<(String, String), String>,
    active: HashSet<String>,
    last_refresh: Option<DateTime<Utc>>,
    inflight: i32,
    loaded: bool,
    save_armed: bool,
    timer: bool,
    /// Feed URL → hash of the last body parsed and merged: the same body again holds nothing new.
    parsed: HashMap<String, u64>,
}
fn st() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(Default::default)
}
fn archive_file() -> std::path::PathBuf {
    paths::data("news/feed").join("stories.json")
}
fn ensure_loaded() {
    let mut s = st().lock();
    if s.loaded {
        return;
    }
    s.loaded = true;
    let Ok(b) = std::fs::read(archive_file()) else { return };
    let a: J = serde_json::from_slice(&b).unwrap_or(J::Null);
    let cut = Utc::now() - Duration::days(4);
    let srcs = sources();
    let mut list = vec![];
    for o in a.as_array().into_iter().flatten() {
        let g = |k: &str| o[k].as_str().unwrap_or("").to_string();
        let mut st = Story { id: g("id"), title: g("t"), summary: g("s"), content_html: g("c"), image: g("img"), source_id: g("src"), author: g("a"),
            time: parse_iso(&g("time")), link: g("link"), ..Default::default() };
        if st.time.map(|t| t < cut).unwrap_or(true) {
            continue;
        }
        let Some(src) = srcs.iter().find(|x| x.id == st.source_id) else { continue };
        st.source = src.name.clone();
        classify(&mut st);
        central_bank_boost(&mut st);
        list.push(st);
    }
    merge_into(&mut s, list);
}
fn merge_into(s: &mut State, input: Vec<Story>) -> bool {
    let mut changed = false;
    let future = Utc::now() + Duration::seconds(600);
    for mut x in input {
        if x.time.map(|t| t > future).unwrap_or(false) {
            x.time = Some(Utc::now());
        }
        if let Some(&i) = s.index.get(&x.id) {
            let old = &mut s.stories[i];
            if old.image.is_empty() && !x.image.is_empty() {
                old.image = x.image;
                changed = true;
            }
            if old.content_html.is_empty() && !x.content_html.is_empty() {
                old.content_html = x.content_html;
                changed = true;
            }
            continue;
        }
        if s.stories.iter().any(|o| o.source_id == x.source_id && o.title == x.title) {
            continue;
        }
        s.index.insert(x.id.clone(), s.stories.len());
        s.stories.push(x);
        changed = true;
    }
    if !changed {
        return false;
    }
    s.stories.sort_by(|a, b| b.time.cmp(&a.time));
    let cut = Utc::now() - Duration::days(4);
    while s.stories.len() > 900 || s.stories.last().map(|l| l.time.map(|t| t < cut).unwrap_or(true)).unwrap_or(false) {
        s.stories.pop();
    }
    s.index = s.stories.iter().enumerate().map(|(i, x)| (x.id.clone(), i)).collect();
    true
}
fn merge(list: Vec<Story>) {
    let arm = {
        let mut s = st().lock();
        if !merge_into(&mut s, list) {
            return;
        }
        let arm = !s.save_armed;
        s.save_armed = true;
        arm
    };
    if arm {
        tokio::spawn(async {
            tokio::time::sleep(std::time::Duration::from_secs(4)).await;
            let a = {
                let mut s = st().lock();
                s.save_armed = false;
                J::Array(s.stories.iter().map(|x| json!({"id": x.id, "t": x.title, "s": x.summary, "c": x.content_html, "img": x.image, "src": x.source_id,
                    "a": x.author, "time": x.time.as_ref().map(iso).unwrap_or_default(), "link": x.link})).collect())
            };
            let _ = paths::write_atomic(&archive_file(), &serde_json::to_vec(&a).unwrap_or_default());
        });
    }
    events::emit("feed", json!({}));
}

pub fn sources_off() -> Vec<String> {
    if settings::contains("news.feed.sourcesOff") { settings::string_list("news.feed.sourcesOff") } else { default_sources_off() }
}

/// Downloads every feed due (`force`: all of them now); returns when every download has come back.
pub async fn poll(force: bool) {
    ensure_loaded();
    let now = Utc::now();
    let off = sources_off();
    let mut jobs = vec![];
    {
        let mut s = st().lock();
        for src in sources() {
            if off.contains(&src.id.to_string()) {
                continue;
            }
            for u in &src.urls {
                let last = s.last_poll.get(*u).copied();
                if !force && last.map(|l| (now - l).num_seconds() < src.poll_sec).unwrap_or(false) {
                    continue;
                }
                s.last_poll.insert(u.to_string(), now);
                s.inflight += 1;
                jobs.push((src.clone(), u.to_string()));
            }
        }
    }
    futures::future::join_all(jobs.into_iter().map(|(src, u)| fetch(src, u))).await;
}

async fn fetch(src: FeedSource, url: String) {
    let rep = net::fetch(net::Request::get(url.clone()).ttl((src.poll_sec - 5) as u64)).await;
    let key = (src.id.to_string(), url);
    if !rep.ok() || rep.body.is_empty() {
        {
            let mut s = st().lock();
            s.errors.insert(key, if !rep.error.is_empty() { rep.error.clone() } else if rep.ok() { "empty answer".into() } else { format!("HTTP {}", rep.status) });
            s.inflight -= 1;
        }
        events::emit("feed", json!({}));
        return;
    }
    let hash = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        rep.body.hash(&mut h);
        h.finish()
    };
    // the body this feed gave last time, already parsed and merged: parsing it again would add nothing
    let same = {
        let mut s = st().lock();
        if rep.stale {
            s.errors.insert(key.clone(), "served from cache after a failure".into());
        } else {
            s.errors.remove(&key);
        }
        s.parsed.get(&key.1) == Some(&hash)
    };
    let list = if same {
        None
    } else {
        let body = rep.body.clone();
        let s2 = src.clone();
        Some(tokio::task::spawn_blocking(move || parse_feed(&body, &s2)).await.unwrap_or_default())
    };
    {
        let mut s = st().lock();
        if !rep.from_cache || s.last_refresh.is_none() {
            s.last_refresh = s.last_refresh.max(rep.fetched);
        }
        s.inflight -= 1;
        if list.is_some() {
            s.parsed.insert(key.1, hash);
        }
    }
    if let Some(list) = list {
        merge(list);
    }
}

/// A page showing the feed is on screen: polled (every 30 s for the feeds due) while at least one owner is active.
pub fn set_active(owner: &str, active: bool) {
    let start = {
        let mut s = st().lock();
        let was = !s.active.is_empty();
        if active {
            s.active.insert(owner.into());
        } else {
            s.active.remove(owner);
        }
        let now = !s.active.is_empty();
        let start = now && !was && !s.timer;
        if start {
            s.timer = true;
        }
        start
    };
    if start {
        tokio::spawn(async {
            loop {
                poll(false).await;
                tokio::time::sleep(std::time::Duration::from_secs(30)).await;
                let mut s = st().lock();
                if s.active.is_empty() {
                    s.timer = false;
                    break;
                }
            }
        });
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub stories: Vec<Story>,
    pub last_refresh: Option<DateTime<Utc>>,
    /// Source id → the first failing feed's error.
    pub errors: HashMap<String, String>,
    pub sources: Vec<FeedSource>,
    pub sources_off: Vec<String>,
    pub busy: bool,
    pub topic_names: Vec<(u32, String)>,
}
pub fn snapshot(limit: Option<usize>) -> Snapshot {
    ensure_loaded();
    let s = st().lock();
    let mut errors = HashMap::new();
    for ((id, _), e) in &s.errors {
        errors.entry(id.clone()).or_insert(e.clone());
    }
    Snapshot {
        stories: s.stories.iter().take(limit.unwrap_or(usize::MAX)).cloned().collect(),
        last_refresh: s.last_refresh,
        errors,
        sources: sources(),
        sources_off: sources_off(),
        busy: s.inflight > 0,
        topic_names: ALL_TOPICS.iter().map(|t| (*t, topic_name(*t))).collect(),
    }
}
pub fn find(id: &str) -> Option<Story> {
    ensure_loaded();
    let s = st().lock();
    s.index.get(id).map(|&i| s.stories[i].clone())
}

/// A story image (cached 7 days) as a data URL, or None.
pub async fn image(url: &str) -> Option<String> {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return None;
    }
    let rep = net::fetch(net::Request::get(url).ttl(7 * 86400)).await;
    if !rep.ok() || rep.body.is_empty() {
        return None;
    }
    let ct = if rep.content_type.starts_with("image/") { rep.content_type.split(';').next().unwrap_or("image/jpeg").to_string() } else { "image/jpeg".into() };
    Some(format!("data:{ct};base64,{}", crate::util::base64(&rep.body)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn classify_rules() {
        let mut s = Story { title: "Fed holds rates, Powell says inflation still too high".into(), ..Default::default() };
        classify(&mut s);
        assert!(s.topics & CENTRAL_BANK != 0 && s.topics & INFLATION != 0);
        assert_eq!(s.impact, 2);
        let mut l = Story { title: "My husband wants to retire at 55. Should I worry?".into(), ..Default::default() };
        classify(&mut l);
        assert!(l.lifestyle);
        let mut f = Story { title: "Fed up with tariffs, shoppers stay home".into(), ..Default::default() };
        classify(&mut f);
        assert_eq!(f.topics & CENTRAL_BANK, 0);
    }
}
