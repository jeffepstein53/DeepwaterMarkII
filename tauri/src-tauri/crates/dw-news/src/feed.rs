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
    // the central banks' press feeds are the wire's sources too (wire.rs): one id each, merged with the wire's
    // declaration (its pages added, the slower pace kept)
    r.source(s("fed-press", "Federal Reserve Board", &["www.federalreserve.gov"], 5000, "Press releases (RSS press_all)", "US government work, public domain", &["news/news-feed"]));
    r.source(s("ecb-press", "European Central Bank", &["www.ecb.europa.eu"], 5000, "Press releases, speeches, interviews (RSS)",
        "ECB website content may be reused with the source acknowledged", &["news/news-feed"]));
    r.source(s("boe-news", "Bank of England", &["www.bankofengland.co.uk"], 5000, "News and press releases (RSS)",
        "Bank of England website terms: reuse with attribution (Open Government Licence for most content)", &["news/news-feed"]));
    // the article a reader opens and the stories' preview pictures (article.rs): the pages of the feeds' own sites, each
    // under its feed's declaration above (its pace and switch); the sites the feeds link to that no feed declares here
    r.source(s("news-articles", "Article pages (Yahoo Finance, MarketWatch)", &["finance.yahoo.com", "www.marketwatch.com"], 3000,
        "The page of a story opened in the reader, and its preview picture (og:image) for the story's card",
        "Fetched once per article (kept 7 days) when the story is opened or its card shown, like a browser would; the site's robots.txt obeyed \
        (MarketWatch's closes its pages to programs: not fetched); the text is shown with the source's name and a link to the original",
        &["news/news-feed"]));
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
pub(crate) fn decode_entities(s: &str) -> String {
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
        save_soon();
    }
    events::emit("feed", json!({}));
}
/// The archive written 4 s from now (changes coming together are written once).
fn save_soon() {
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

/// A story's picture found on its article page (article.rs, og:image) when its feed gives none: kept with the story
/// (and in the archive). No `feed` event: the page that asked shows it already, the next snapshot carries it.
pub fn set_image(id: &str, url: &str) {
    let arm = {
        let mut s = st().lock();
        let Some(&i) = s.index.get(id) else { return };
        if !s.stories[i].image.is_empty() || url.is_empty() {
            return;
        }
        s.stories[i].image = url.to_string();
        let arm = !s.save_armed;
        s.save_armed = true;
        arm
    };
    if arm {
        save_soon();
    }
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

// ------------------------------------------------------------------------------------------------ story images
// feed.image takes any URL from the webview, so it is fetched as an untrusted address: http(s) only, the public internet
// only (a name is resolved by PublicDns, which keeps its public addresses and fails without one, so a DNS answer that
// changes between a check and the connection cannot reach the local network; an address written in the URL is checked
// here), every redirect checked the same way, no proxy, an image only, IMAGE_MAX_BYTES at most once decoded.

/// The largest story image (decoded bytes).
pub const IMAGE_MAX_BYTES: usize = 8 << 20;
const IMAGE_REDIRECTS: usize = 5;
const IMAGE_CACHE_BYTES: usize = 48 << 20;

/// False for this computer, the local network and the addresses no public server has: loopback, private (10/8,
/// 172.16/12, 192.168/16), shared CGNAT (100.64/10), link-local (169.254/16: the cloud metadata service, fe80::/10),
/// unique-local (fc00::/7), unspecified, broadcast, multicast, documentation, benchmarking and reserved ranges, and an
/// IPv4 address carried inside IPv6 (mapped, compatible, NAT64, 6to4) when that IPv4 address is not public.
pub fn is_public_ip(ip: std::net::IpAddr) -> bool {
    use std::net::{IpAddr, Ipv4Addr};
    fn v4(a: Ipv4Addr) -> bool {
        let o = a.octets();
        !(o[0] == 0
            || o[0] == 10
            || o[0] == 127
            || (o[0] == 100 && (64..128).contains(&o[1]))
            || (o[0] == 169 && o[1] == 254)
            || (o[0] == 172 && (16..32).contains(&o[1]))
            || (o[0] == 192 && o[1] == 0 && (o[2] == 0 || o[2] == 2))
            || (o[0] == 192 && o[1] == 88 && o[2] == 99)
            || (o[0] == 192 && o[1] == 168)
            || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
            || (o[0] == 198 && o[1] == 51 && o[2] == 100)
            || (o[0] == 203 && o[1] == 0 && o[2] == 113)
            || o[0] >= 224)
    }
    let v4_of = |hi: u16, lo: u16| Ipv4Addr::new((hi >> 8) as u8, hi as u8, (lo >> 8) as u8, lo as u8);
    match ip {
        IpAddr::V4(a) => v4(a),
        IpAddr::V6(a) => {
            let s = a.segments();
            if a.is_unspecified() || a.is_loopback() || a.is_multicast() {
                return false;
            }
            // unique-local, link-local, the old site-local, documentation
            if (s[0] & 0xfe00) == 0xfc00 || (s[0] & 0xffc0) == 0xfe80 || (s[0] & 0xffc0) == 0xfec0 || (s[0] == 0x2001 && s[1] == 0x0db8) {
                return false;
            }
            if s[..5].iter().all(|x| *x == 0) && (s[5] == 0xffff || s[5] == 0) {
                return v4(v4_of(s[6], s[7])); // IPv4-mapped, IPv4-compatible
            }
            if s[0] == 0x64 && s[1] == 0xff9b {
                return v4(v4_of(s[6], s[7])); // NAT64
            }
            if s[0] == 0x2002 {
                return v4(v4_of(s[1], s[2])); // 6to4
            }
            true
        }
    }
}

const NOT_PUBLIC: &str = "is not a public internet address";

/// The resolver of the image client: the public addresses of a name, an error when it has none.
struct PublicDns(fn(std::net::IpAddr) -> bool);
impl reqwest::dns::Resolve for PublicDns {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_string();
        let allow = self.0;
        Box::pin(async move {
            let ok: Vec<std::net::SocketAddr> = tokio::net::lookup_host((host.as_str(), 0)).await?.filter(|a| allow(a.ip())).collect();
            if ok.is_empty() {
                let e = std::io::Error::new(std::io::ErrorKind::PermissionDenied, format!("{host} {NOT_PUBLIC}"));
                return Err(Box::new(e) as Box<dyn std::error::Error + Send + Sync>);
            }
            Ok(Box::new(ok.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

fn image_client_with(allow: fn(std::net::IpAddr) -> bool) -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(net::USER_AGENT)
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .dns_resolver(PublicDns(allow))
        .build()
        .expect("http client")
}
fn image_client() -> &'static reqwest::Client {
    static C: OnceLock<reqwest::Client> = OnceLock::new();
    C.get_or_init(|| image_client_with(is_public_ip))
}

/// Why this hop may not be requested: not http(s), no host, an address in the URL that is not public, a host switched
/// off in the Sources tab.
fn image_url_refusal(u: &reqwest::Url, allow: fn(std::net::IpAddr) -> bool) -> Option<String> {
    if !matches!(u.scheme(), "http" | "https") {
        return Some("only http and https addresses are requested".into());
    }
    let ip = match u.host() {
        None => return Some("no host".into()),
        Some(url::Host::Ipv4(a)) => Some(std::net::IpAddr::V4(a)),
        Some(url::Host::Ipv6(a)) => Some(std::net::IpAddr::V6(a)),
        Some(url::Host::Domain(_)) => None,
    };
    if let Some(ip) = ip.filter(|ip| !allow(*ip)) {
        return Some(format!("{ip} {NOT_PUBLIC}"));
    }
    let why = net::refusal(&u.host_str().unwrap_or("").to_lowercase());
    (!why.is_empty()).then_some(why)
}

/// The image's media type: an image/* Content-Type, else (none, octet-stream) what its first bytes say; None = not one.
fn image_type(content_type: &str, body: &[u8]) -> Option<String> {
    let ct = content_type.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    if ct.starts_with("image/") && ct.len() > 6 && ct.bytes().all(|c| c.is_ascii_alphanumeric() || b"/.+-".contains(&c)) {
        return Some(ct);
    }
    if !(ct.is_empty() || ct == "application/octet-stream" || ct == "binary/octet-stream") {
        return None;
    }
    let sniff: [(&[u8], &str); 5] = [(b"\xff\xd8\xff", "image/jpeg"), (b"\x89PNG", "image/png"), (b"GIF8", "image/gif"), (b"BM", "image/bmp"), (b"\0\0\x01\0", "image/x-icon")];
    if body.len() >= 12 && &body[..4] == b"RIFF" && &body[8..12] == b"WEBP" {
        return Some("image/webp".into());
    }
    sniff.iter().find(|(m, _)| body.starts_with(m)).map(|(_, t)| t.to_string())
}

/// Fetches an untrusted image URL as described above: (media type, bytes) or why not.
async fn fetch_image(client: &reqwest::Client, url: &str, allow: fn(std::net::IpAddr) -> bool) -> Result<(String, Vec<u8>), String> {
    let mut u = reqwest::Url::parse(url).map_err(|_| "bad URL".to_string())?;
    for _ in 0..=IMAGE_REDIRECTS {
        if let Some(why) = image_url_refusal(&u, allow) {
            return Err(why);
        }
        let mut resp = match client.get(u.clone()).header("Accept", "image/*").send().await {
            Ok(r) => r,
            Err(e) => {
                let mut src: Option<&(dyn std::error::Error + 'static)> = std::error::Error::source(&e);
                while let Some(x) = src {
                    if x.to_string().ends_with(NOT_PUBLIC) {
                        return Err(x.to_string());
                    }
                    src = x.source();
                }
                return Err(if e.is_timeout() { "timeout".into() } else { e.to_string() });
            }
        };
        let status = resp.status();
        if status.is_redirection() {
            let to = resp.headers().get(reqwest::header::LOCATION).and_then(|v| v.to_str().ok()).and_then(|l| u.join(l).ok()).ok_or("redirect without a target")?;
            if u.scheme() == "https" && to.scheme() != "https" {
                return Err("redirect to a less safe URL refused".into());
            }
            u = to;
            continue;
        }
        if !status.is_success() {
            return Err(format!("HTTP {}", status.as_u16()));
        }
        let ct = resp.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        if !ct.is_empty() && image_type(&ct, &[]).is_none() && !ct.to_ascii_lowercase().contains("octet-stream") {
            return Err(format!("not an image ({})", ct.chars().take(60).collect::<String>()));
        }
        if resp.content_length().map(|n| n > IMAGE_MAX_BYTES as u64).unwrap_or(false) {
            return Err("image too large".into());
        }
        let mut body = Vec::new();
        while let Some(c) = resp.chunk().await.map_err(|e| e.to_string())? {
            if body.len() + c.len() > IMAGE_MAX_BYTES {
                return Err("image too large".into());
            }
            body.extend_from_slice(&c);
        }
        let ty = image_type(&ct, &body).ok_or("not an image")?;
        return Ok((ty, body));
    }
    Err("too many redirects".into())
}

/// Story images of this run, as data URLs (at most IMAGE_CACHE_BYTES, the oldest dropped first).
/// (URLs oldest first, URL → data URL, total size of the data URLs)
type ImageCache = (std::collections::VecDeque<String>, HashMap<String, String>, usize);
fn image_cache() -> &'static Mutex<ImageCache> {
    static C: OnceLock<Mutex<ImageCache>> = OnceLock::new();
    C.get_or_init(Default::default)
}

// Story images are kept on disk too, `paths::cache("news/images")`, one file per URL (named by its FNV-1a hash): the URL,
// a newline, the media type, a newline, the bytes. The daemon fills it ahead of the feed (preload.rs), the app adds what
// it fetches itself; the next launch shows them at once. Files go after IMAGE_DISK_DAYS, the oldest first past
// IMAGE_DISK_BYTES.
const IMAGE_DISK_DAYS: u64 = 7;
const IMAGE_DISK_BYTES: u64 = 160 << 20;
fn image_dir() -> std::path::PathBuf {
    paths::cache("news/images")
}
fn image_file(url: &str) -> std::path::PathBuf {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in url.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
    }
    image_dir().join(format!("{h:016x}"))
}
/// The image of `url` on disk: (media type, bytes).
fn image_from_disk(url: &str) -> Option<(String, Vec<u8>)> {
    let b = std::fs::read(image_file(url)).ok()?;
    let mut it = b.splitn(3, |c| *c == b'\n');
    let (u, ty, body) = (it.next()?, it.next()?, it.next()?);
    if u != url.as_bytes() {
        return None;
    }
    let ty = std::str::from_utf8(ty).ok()?;
    // written by image_to_disk: still checked, it ends up in the webview
    image_type(ty, body)?;
    Some((ty.to_string(), body.to_vec()))
}
fn image_to_disk(url: &str, ty: &str, body: &[u8]) {
    if url.contains('\n') {
        return;
    }
    let mut b = Vec::with_capacity(url.len() + ty.len() + 2 + body.len());
    b.extend_from_slice(url.as_bytes());
    b.push(b'\n');
    b.extend_from_slice(ty.as_bytes());
    b.push(b'\n');
    b.extend_from_slice(body);
    let _ = paths::write_atomic(&image_file(url), &b);
}
/// Whether the image of `url` is on disk.
pub fn image_cached(url: &str) -> bool {
    image_file(url).is_file()
}
/// Old images removed: past IMAGE_DISK_DAYS, then the oldest past IMAGE_DISK_BYTES (blocking: file system work).
pub fn prune_images() {
    let Ok(rd) = std::fs::read_dir(image_dir()) else { return };
    let now = std::time::SystemTime::now();
    let mut files: Vec<(std::time::SystemTime, u64, std::path::PathBuf)> = vec![];
    for e in rd.flatten() {
        let Ok(m) = e.metadata() else { continue };
        if !m.is_file() {
            continue;
        }
        let t = m.modified().unwrap_or(now);
        if now.duration_since(t).map(|d| d.as_secs() > IMAGE_DISK_DAYS * 86_400).unwrap_or(false) {
            let _ = std::fs::remove_file(e.path());
            continue;
        }
        files.push((t, m.len(), e.path()));
    }
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort_by_key(|f| f.0);
    for (_, n, p) in files {
        if total <= IMAGE_DISK_BYTES {
            break;
        }
        let _ = std::fs::remove_file(p);
        total -= n;
    }
}

/// The same picture asked twice at once (the split view, a page built again, the preload) is downloaded once: the
/// second waits for the first and then finds it in a cache. Holds the URL's turn while alive.
pub(crate) struct Flight {
    url: String,
    _turn: tokio::sync::OwnedMutexGuard<()>,
}
type Flights = Mutex<HashMap<String, std::sync::Arc<tokio::sync::Mutex<()>>>>;
fn flights() -> &'static Flights {
    static IN_FLIGHT: OnceLock<Flights> = OnceLock::new();
    IN_FLIGHT.get_or_init(Default::default)
}
pub(crate) async fn flight(url: &str) -> Flight {
    let one = flights().lock().entry(url.to_string()).or_default().clone();
    Flight { url: url.to_string(), _turn: one.lock_owned().await }
}
impl Drop for Flight {
    fn drop(&mut self) {
        let mut m = flights().lock();
        // the last one out removes the entry (the map holds one Arc, each waiter another, this guard a third)
        if m.get(&self.url).map(|a| std::sync::Arc::strong_count(a) <= 2).unwrap_or(false) {
            m.remove(&self.url);
        }
    }
}

/// Downloads a story image, a few at a time (a page of stories asks for many at once).
async fn download_image(url: &str) -> Option<(String, Vec<u8>)> {
    static GATE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(6);
    let _turn = GATE.acquire().await.ok()?;
    match fetch_image(image_client(), url, is_public_ip).await {
        Ok(x) => Some(x),
        Err(e) => {
            log::debug!("[news] image not loaded: {e}");
            None
        }
    }
}

/// A story image as a data URL, or None (not an image, too large, not on the public internet, unreachable).
pub async fn image(url: &str) -> Option<String> {
    if let Some(d) = image_cache().lock().1.get(url) {
        return Some(d.clone());
    }
    let _flight = flight(url).await;
    if let Some(d) = image_cache().lock().1.get(url) {
        return Some(d.clone());
    }
    let u = url.to_string();
    let (ty, body) = match tokio::task::spawn_blocking(move || image_from_disk(&u)).await.ok().flatten() {
        Some(x) => x,
        None => {
            let (ty, body) = download_image(url).await?;
            let (u, t, b) = (url.to_string(), ty.clone(), body.clone());
            tokio::task::spawn_blocking(move || image_to_disk(&u, &t, &b));
            (ty, body)
        }
    };
    let data = format!("data:{ty};base64,{}", crate::util::base64(&body));
    let mut c = image_cache().lock();
    let (order, map, size) = &mut *c;
    if map.insert(url.to_string(), data.clone()).is_none() {
        order.push_back(url.to_string());
        *size += data.len();
    }
    while *size > IMAGE_CACHE_BYTES {
        let Some(old) = order.pop_front() else { break };
        if let Some(d) = map.remove(&old) {
            *size -= d.len();
        }
    }
    Some(data)
}

/// A story image saved on disk ahead of the page (the daemon's preload; not kept in memory): whether it is there now.
pub async fn preload_image(url: &str) -> bool {
    if image_cached(url) {
        return true;
    }
    let _flight = flight(url).await;
    if image_cached(url) {
        return true;
    }
    let Some((ty, body)) = download_image(url).await else { return false };
    let u = url.to_string();
    tokio::task::spawn_blocking(move || image_to_disk(&u, &ty, &body)).await.is_ok()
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

    #[test]
    fn public_addresses() {
        let p = |s: &str| is_public_ip(s.parse().unwrap());
        for a in ["127.0.0.1", "10.1.2.3", "172.16.0.1", "172.31.255.255", "192.168.1.1", "169.254.169.254", "100.64.0.1", "0.0.0.0", "255.255.255.255",
            "224.0.0.1", "::1", "::", "fe80::1", "fd00:ec2::254", "fc00::1", "::ffff:127.0.0.1", "::ffff:169.254.169.254", "64:ff9b::a00:1", "2002:c0a8:101::1", "2001:db8::1"] {
            assert!(!p(a), "{a} must be refused");
        }
        for a in ["8.8.8.8", "1.1.1.1", "172.32.0.1", "100.128.0.1", "2606:4700:4700::1111", "::ffff:8.8.8.8"] {
            assert!(p(a), "{a} is public");
        }
    }

    #[test]
    fn image_types() {
        assert_eq!(image_type("image/png; charset=x", b"").as_deref(), Some("image/png"));
        assert_eq!(image_type("text/html", b"\x89PNG...."), None);
        assert_eq!(image_type("", b"\xff\xd8\xff\xe0").as_deref(), Some("image/jpeg"));
        assert_eq!(image_type("application/octet-stream", b"RIFF\0\0\0\0WEBPVP8 ").as_deref(), Some("image/webp"));
        assert_eq!(image_type("application/octet-stream", b"<html>"), None);
        assert_eq!(image_type("image/\"><script>", b""), None);
    }

    /// A local server: /png answers an image, /html a page, /big an image over the cap, /to-private redirects to [::1],
    /// /to-metadata to 169.254.169.254. Counts the requests that reached it.
    async fn image_server() -> (u16, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let h = hits.clone();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                h.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let n = s.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let head = |extra: &str| format!("HTTP/1.1 200 OK\r\nConnection: close\r\n{extra}\r\n");
                    if req.starts_with("GET /png") {
                        let _ = s.write_all(head("Content-Type: image/png\r\nContent-Length: 8\r\n").as_bytes()).await;
                        let _ = s.write_all(b"\x89PNG\r\n\x1a\n").await;
                    } else if req.starts_with("GET /html") {
                        let _ = s.write_all(head("Content-Type: text/html\r\nContent-Length: 6\r\n").as_bytes()).await;
                        let _ = s.write_all(b"secret").await;
                    } else if req.starts_with("GET /big") {
                        let _ = s.write_all(head("Content-Type: image/png\r\nTransfer-Encoding: chunked\r\n").as_bytes()).await;
                        let chunk = vec![b'z'; 65536];
                        loop {
                            if s.write_all(b"10000\r\n").await.is_err() || s.write_all(&chunk).await.is_err() || s.write_all(b"\r\n").await.is_err() {
                                return;
                            }
                        }
                    } else if req.starts_with("GET /to-private") {
                        let _ = s.write_all(format!("HTTP/1.1 302 Found\r\nLocation: http://[::1]:{port}/png\r\nContent-Length: 0\r\n\r\n").as_bytes()).await;
                    } else if req.starts_with("GET /to-metadata") {
                        let _ = s.write_all(b"HTTP/1.1 302 Found\r\nLocation: http://169.254.169.254/latest/meta-data/\r\nContent-Length: 0\r\n\r\n").await;
                    }
                });
            }
        });
        (port, hits)
    }

    #[tokio::test]
    async fn image_refuses_private_addresses_and_non_images() {
        let (port, hits) = image_server().await;
        // the real rules: this computer is refused before anything is sent, by address and by name (the resolver)
        let c = image_client_with(is_public_ip);
        for u in [format!("http://127.0.0.1:{port}/png"), format!("http://[::1]:{port}/png"), format!("http://localhost:{port}/png"), "http://169.254.169.254/latest/meta-data/".to_string(), "http://10.0.0.1/".to_string()] {
            let e = fetch_image(&c, &u, is_public_ip).await.unwrap_err();
            assert!(e.ends_with(NOT_PUBLIC), "{u}: {e}");
        }
        assert_eq!(fetch_image(&c, "file:///etc/passwd", is_public_ip).await.unwrap_err(), "only http and https addresses are requested");
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 0, "nothing reached the local server");
        assert_eq!(image("http://127.0.0.1:1/x.png").await, None);
        // the local server standing in for a public one (127.0.0.1 allowed, nothing else private): content and redirects
        fn only_test_server(ip: std::net::IpAddr) -> bool {
            is_public_ip(ip) || ip == std::net::IpAddr::from([127, 0, 0, 1])
        }
        let c = image_client_with(only_test_server);
        let base = format!("http://127.0.0.1:{port}");
        let (ty, body) = fetch_image(&c, &format!("{base}/png"), only_test_server).await.unwrap();
        assert_eq!((ty.as_str(), body.len()), ("image/png", 8));
        assert!(fetch_image(&c, &format!("{base}/html"), only_test_server).await.unwrap_err().starts_with("not an image"));
        assert_eq!(fetch_image(&c, &format!("{base}/big"), only_test_server).await.unwrap_err(), "image too large");
        assert_eq!(fetch_image(&c, &format!("{base}/to-private"), only_test_server).await.unwrap_err(), format!("::1 {NOT_PUBLIC}"));
        assert_eq!(fetch_image(&c, &format!("{base}/to-metadata"), only_test_server).await.unwrap_err(), format!("169.254.169.254 {NOT_PUBLIC}"));
    }
}
