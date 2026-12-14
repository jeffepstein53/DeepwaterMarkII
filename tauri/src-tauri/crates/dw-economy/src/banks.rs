//! The 8 central banks of the FX majors (the Qt app's macro::CentralBanks): policy rate, meeting calendar,
//! market-implied odds, implied path, committees and decisions. Used by Economy › Rates, Global › Overview, the
//! Fundamental Heatmap and the Markets Watch sheet.
//!
//! Odds are computed by Deepwater from futures (piecewise-constant expected overnight rate between meetings fitted to
//! each contract's average; 25 bp steps; meetings independent): Fed — CME 30-day fed funds (Yahoo ZQ…CBT); ECB — CME
//! 3-month €STR (Yahoo ESR…CME); BoC — Montréal Exchange CORRA (CRA); BoE — the Bank of England's OIS forward curve;
//! BoJ — JPX 3-month TONA; SNB — Eurex 3M SARON. RBA / RBNZ: FinancialJuice's probability pictures read by OCR (Apple
//! Vision, ocr.rs, on macOS / iOS; elsewhere a picture is "rejected"), else the next meeting from investingLive's weekly
//! article or (RBA, opt-in) Trading Economics, and from tables the Qt app recorded in `macro/fj-tables.json`.
//! Pushes `centralbanks` = `{}` when anything changed.
use crate::ratetables;
use crate::solver::{self, imm, month_code, odds_from_path, solve_meeting_rates, Odds, OisCurve, RateContract};
use crate::util::{csv, col, fmt_date, shown_time};
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, TimeZone, Utc};
use dw_core::i18n::{tr, trf};
use dw_core::{events, net, paths, sources, Access, Registry, Source};
use parking_lot::Mutex;
use regex::Regex;
use serde::Serialize;
use serde_json::{json, Map, Value as J};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;

pub fn register_sources(r: &mut Registry) {
    let pages = |extra: &[&str]| -> Vec<String> {
        let mut v: Vec<String> = ["economy/rates", "economy/macro", "global/overview", "market/fundamental-heatmap", "market/markets-watch"].iter().map(|s| s.to_string()).collect();
        v.retain(|p| extra.is_empty() || extra.contains(&p.as_str()));
        v
    };
    let s = |id: &str, publisher: &str, hosts: &[&str], pace: u64, data: &str, terms: &str, pages: Vec<String>| Source {
        id: id.into(), publisher: publisher.into(), hosts: hosts.iter().map(|h| h.to_string()).collect(), access: Access::Keyless, pace_ms: pace,
        data: data.into(), terms: terms.into(), pages, ..Default::default()
    };
    r.source(s("nyfed", "Federal Reserve Bank of New York (Markets Data API)", &["markets.newyorkfed.org"], 2000, "Effective federal funds rate and FOMC target range",
        "Public reference rates, free to use with attribution", pages(&[])));
    r.source(s("federalreserve", "Board of Governors of the Federal Reserve System", &["www.federalreserve.gov"], 3000,
        "FOMC meeting calendar, monetary-policy press releases (statements, votes)", "US government work, public domain", pages(&[])));
    r.source(s("ecb", "European Central Bank (Data Portal API, website)", &["data-api.ecb.europa.eu", "www.ecb.europa.eu"], 1500,
        "Key ECB interest rates, €STR, euro area yield curve, meeting calendar", "ECB statistics reuse policy: free reuse with source mentioned", pages(&[])));
    r.source(s("boe", "Bank of England (Interactive Database, website, RSS)", &["www.bankofengland.co.uk"], 3000,
        "Bank Rate, SONIA, gilt par yields, MPC dates, Monetary Policy Summaries (votes)", "BoE terms: data may be reused with attribution for personal/display use; paced, cached", pages(&[])));
    r.source(s("boc", "Bank of Canada (Valet API, website)", &["www.bankofcanada.ca"], 1500, "Target overnight rate, CORRA, bond yields, rate-announcement schedule",
        "Bank of Canada terms (bankofcanada.ca/terms): free use with attribution", pages(&[])));
    r.source(s("snb", "Swiss National Bank (data portal)", &["data.snb.ch", "www.snb.ch"], 2000, "SNB policy rate, SARON, event schedule",
        "SNB data portal terms: free use with source mentioned", pages(&[])));
    r.source(s("boj", "Bank of Japan (website)", &["www.boj.or.jp"], 3000, "Monetary Policy Meeting schedule", "Public information, source mentioned", pages(&[])));
    r.source(s("montreal-exchange", "Montréal Exchange (TMX) delayed quotes page", &["www.m-x.ca"], 60_000, "3-month CORRA futures (CRA) settlement prices",
        "Public delayed quotes for personal display; one page per hour at most, cached", pages(&["economy/rates", "global/overview"])));
    r.source(s("polymarket", "Polymarket (Gamma API)", &["gamma-api.polymarket.com", "clob.polymarket.com"], 5000, "Central-bank decision markets (probe only)",
        "Public read API. On this network the TLS certificate is reported expired: never bypassed, the Rates page says so", pages(&["economy/rates", "global/overview"])));
    r.source(s("jpx", "Japan Exchange Group (JPX / OSE) daily settlement prices", &["www.jpx.co.jp"], 5000, "3-month TONA futures settlement prices (daily CSV of all OSE derivatives)",
        "Public file on jpx.co.jp (robots.txt allows all); JPX terms: information for personal use, source credited; one index page + one CSV per day, cached", pages(&["economy/rates", "global/overview"])));
    r.source(s("boj-stat", "Bank of Japan Time-Series Data Search (API)", &["www.stat-search.boj.or.jp"], 3000, "Uncollateralized overnight call rate (TONA), daily",
        "BoJ statistics: free use with the source credited", pages(&["economy/rates", "global/overview"])));
    r.source(s("eurex", "Eurex (Deutsche Börse) public product statistics", &["www.eurex.com"], 30_000, "3M SARON futures (FSR3) daily settlement prices",
        "Delayed public data from Eurex's own product page API, personal display; robots.txt crawl-delay 30 s respected (requests 30 s apart), past days cached 30 days", pages(&["economy/rates", "global/overview"])));
    r.source(Source { id: "tradingeconomics".into(), publisher: "Trading Economics (implied rates page)".into(), hosts: vec!["tradingeconomics.com".into()], access: Access::Keyless,
        pace_ms: 60_000, data: "What the market prices for the RBA's next meeting".into(),
        terms: "Public page, robots.txt restricts nothing; personal display, the source credited; off until it is switched on in the Sources tab; one page at most every 2 hours, not asked again the same day after a refusal".into(),
        pages: vec!["economy/rates".into(), "global/overview".into()], opt_in: true, ..Default::default() });
}

// ------------------------------------------------------------------------------------------------ model
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingDate {
    pub decision: NaiveDate,
    pub first: NaiveDate,
    pub verified: bool,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PathPoint {
    pub meeting: MeetingDate,
    #[serde(serialize_with = "crate::util::ser_f64")]
    pub rate: f64,
    #[serde(serialize_with = "crate::util::ser_f64")]
    pub bp: f64,
    pub odds: Odds,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OddsSample {
    pub t: DateTime<Utc>,
    pub meetings: Vec<Odds>,
    /// The implied rate after each of those meetings at t (the solver's space: `overnight`, not the policy rate; NaN
    /// where unknown): bias.rs reads how the path was repriced since.
    pub levels: Vec<f64>,
}
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Decision {
    pub date: Option<NaiveDate>,
    pub text: String,
    pub text_en: String,
    pub vote: String,
    pub unanimous: bool,
    pub dissent: String,
    pub url: String,
    pub inferred: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bank {
    pub id: String,
    pub code: String,
    pub name: String,
    pub iso2: String,
    pub currency: String,
    pub committee: String,
    pub committee_note: String,
    pub head_title: String,
    pub head: String,
    pub schedule_url: String,
    pub official_url: String,
    #[serde(serialize_with = "crate::util::ser_f64")]
    pub rate: f64,
    pub rate_text: String,
    pub rate_as_of: Option<NaiveDate>,
    pub rate_note: String,
    pub rate_source: String,
    pub rate_source_en: String,
    pub rate_fetched: Option<DateTime<Utc>>,
    pub rate_since: Option<NaiveDate>,
    pub meetings: Vec<MeetingDate>,
    pub priced: bool,
    pub pricing_source: String,
    pub pricing_source_en: String,
    pub pricing_note: String,
    pub priced_at: Option<DateTime<Utc>>,
    pub priced_day: Option<NaiveDate>,
    #[serde(serialize_with = "crate::util::ser_f64")]
    pub overnight: f64,
    pub path: Vec<PathPoint>,
    #[serde(serialize_with = "crate::util::ser_f64")]
    pub implied_bp: f64,
    #[serde(serialize_with = "crate::util::ser_f64")]
    pub implied_bp_week_ago: f64,
    pub history: Vec<OddsSample>,
    pub history_source: String,
    pub decisions: Vec<Decision>,
}
impl Bank {
    pub(crate) fn new(id: &str, code: &str, name: &str, iso: &str, ccy: &str, com: &str, note: &str, url: &str) -> Bank {
        Bank {
            id: id.into(), code: code.into(), name: name.into(), iso2: iso.into(), currency: ccy.into(), committee: com.into(), committee_note: note.into(),
            head_title: String::new(), head: String::new(), schedule_url: String::new(), official_url: url.into(), rate: f64::NAN, rate_text: String::new(),
            rate_as_of: None, rate_note: String::new(), rate_source: String::new(), rate_source_en: String::new(), rate_fetched: None, rate_since: None,
            meetings: vec![], priced: false, pricing_source: String::new(), pricing_source_en: String::new(), pricing_note: String::new(), priced_at: None,
            priced_day: None, overnight: f64::NAN, path: vec![], implied_bp: f64::NAN, implied_bp_week_ago: f64::NAN, history: vec![], history_source: String::new(),
            decisions: vec![],
        }
    }
    pub fn next_meeting(&self) -> Option<MeetingDate> {
        let today = Local::now().date_naive();
        self.meetings.iter().find(|m| m.decision >= today).cloned()
    }
    pub fn days_to_next(&self) -> i64 {
        self.next_meeting().map(|m| (m.decision - Local::now().date_naive()).num_days().max(0)).unwrap_or(-1)
    }
    pub fn upcoming(&self, n: usize) -> Vec<MeetingDate> {
        let today = Local::now().date_naive();
        self.meetings.iter().filter(|m| m.decision >= today).take(n).cloned().collect()
    }
    pub fn next_odds(&self) -> Odds {
        self.path.first().map(|p| p.odds).unwrap_or_default()
    }
    /// "Cut" / "Hold" / "Hike" (most likely outcome), "" if not priced.
    pub fn action(&self) -> &'static str {
        let o = self.next_odds();
        if !o.valid() {
            return "";
        }
        if o.hike() > o.hold && o.hike() >= o.cut() {
            return "Hike";
        }
        if o.cut() > o.hold && o.cut() > o.hike() {
            return "Cut";
        }
        "Hold"
    }
    /// "HAWKISH" (P(hike) ≥ 10%), "DOVISH" (P(cut) ≥ 10%), else "NEUTRAL"; with the percent.
    pub fn bias(&self) -> (&'static str, i32) {
        let o = self.next_odds();
        if !o.valid() {
            return ("", -1);
        }
        if o.hike() >= 0.10 && o.hike() >= o.cut() {
            return ("HAWKISH", (o.hike() * 100.0).round() as i32);
        }
        if o.cut() >= 0.10 {
            return ("DOVISH", (o.cut() * 100.0).round() as i32);
        }
        ("NEUTRAL", (o.hold * 100.0).round() as i32)
    }
    pub fn shown_code(&self) -> String {
        tr("economy", &self.code)
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OtherOdds {
    pub source: String,
    #[serde(serialize_with = "crate::util::ser_f64")]
    pub bp: f64,
    pub at: DateTime<Utc>,
    pub meeting: Option<NaiveDate>,
    pub fresh: bool,
    pub used: bool,
    #[serde(serialize_with = "crate::util::ser_f64")]
    pub level: f64,
}

#[derive(Default)]
struct Gather {
    daily: HashMap<String, Vec<(i64, f64)>>,
    hourly: HashMap<String, Vec<(i64, f64)>>,
}

#[derive(Default, Clone, Copy)]
struct PictureTry {
    tries: i32,
    last: i64,
    busy: bool,
    done: bool,
}

#[derive(Default)]
struct State {
    banks: Vec<Bank>,
    rate_hist: HashMap<String, Vec<(NaiveDate, f64)>>,
    started: HashMap<String, i64>,
    active: HashSet<String>,
    poly_ok: bool,
    poly_status: String,
    split: HashMap<String, Option<DateTime<Utc>>>,
    te_asked: i64,
    te_refused: Option<NaiveDate>,
    sonia: Vec<(NaiveDate, f64)>,
    fed_waits: i32,
    boe_no_sonia: bool,
    weekly_tried: HashMap<String, i32>,
    /// FinancialJuice item id → its reading (the Qt app's m_pictures)
    pictures: HashMap<String, PictureTry>,
    /// banks whose picture is to be read, one at a time (FED ECB BOE BOJ BOC SNB)
    picture_queue: Vec<String>,
    picture_timer: bool,
    watching: bool,
    timer: bool,
}
fn st() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(|| {
        let mut s = State::default();
        s.banks = initial_banks();
        s.poly_status = tr("economy", "Not checked yet");
        Mutex::new(s)
    })
}
fn mutate<R>(id: &str, f: impl FnOnce(&mut Bank) -> R) -> Option<R> {
    let mut s = st().lock();
    s.banks.iter_mut().find(|b| b.id == id).map(f)
}
fn get(id: &str) -> Option<Bank> {
    st().lock().banks.iter().find(|b| b.id == id).cloned()
}
fn changed() {
    static ARMED: OnceLock<Mutex<bool>> = OnceLock::new();
    let a = ARMED.get_or_init(|| Mutex::new(false));
    {
        let mut g = a.lock();
        if *g {
            return;
        }
        *g = true;
    }
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        *a.lock() = false;
        dw_core::snapshot::save(SNAPSHOT, &shown());
        events::emit("centralbanks", json!({}));
    });
}

// ------------------------------------------------------------------------------------------------ kept views
// The banks as the pages last saw them (the last run's, or the background daemon's), kept on disk: until this run has
// read a bank's rate, its pricing, its meetings or its decisions, the page shows the kept ones (each with its own date:
// rateFetched, pricedAt), so the Rates page and the Overview open full at launch instead of on placeholders.
const SNAPSHOT: &str = "centralbanks";
const RATE: &[&str] = &["rate", "rateText", "rateAsOf", "rateNote", "rateSource", "rateSourceEn", "rateFetched", "rateSince"];
const PRICING: &[&str] = &["priced", "pricingSource", "pricingSourceEn", "pricingNote", "pricedAt", "pricedDay", "overnight", "path",
    "impliedBp", "impliedBpWeekAgo", "history", "historySource", "nextOdds", "action", "bias", "biasPct", "otherOdds"];
const MEETINGS: &[&str] = &["meetings", "nextMeeting", "daysToNext", "upcoming"];

fn kept() -> &'static HashMap<String, serde_json::Value> {
    static K: OnceLock<HashMap<String, serde_json::Value>> = OnceLock::new();
    K.get_or_init(|| {
        let Some((at, v)) = dw_core::snapshot::load(SNAPSHOT) else { return HashMap::new() };
        if (Utc::now() - at).num_days() > 7 {
            return HashMap::new(); // too old to stand in for anything
        }
        v.as_array().into_iter().flatten().filter_map(|b| Some((b["id"].as_str()?.to_string(), b.clone()))).collect()
    })
}

/// One bank's view, its parts this run has not read yet taken from the kept view.
fn merged(live: serde_json::Value) -> serde_json::Value {
    let Some(k) = live["id"].as_str().and_then(|id| kept().get(id)) else { return live };
    let empty = |x: &serde_json::Value| x.is_null() || x.as_array().map(|a| a.is_empty()).unwrap_or(false);
    let groups: [(&[&str], bool); 4] = [
        (RATE, live["rateFetched"].is_null() && !k["rateFetched"].is_null()),
        (PRICING, live["pricedAt"].is_null() && !k["pricedAt"].is_null()),
        (MEETINGS, empty(&live["meetings"]) && !empty(&k["meetings"])),
        (&["decisions"], empty(&live["decisions"]) && !empty(&k["decisions"])),
    ];
    let mut v = live;
    for (fields, missing) in groups {
        if missing {
            for f in fields {
                if let Some(x) = k.get(*f) {
                    v[*f] = x.clone();
                }
            }
        }
    }
    v
}

/// Every bank as a page shows it.
pub fn shown() -> Vec<serde_json::Value> {
    banks().iter().map(|b| merged(serde_json::to_value(view(b)).unwrap_or_default())).collect()
}
/// One bank as a page shows it.
pub fn shown_one(key: &str) -> Option<serde_json::Value> {
    bank(key).map(|b| merged(serde_json::to_value(view(&b)).unwrap_or_default()))
}

fn initial_banks() -> Vec<Bank> {
    let mut banks = vec![
        Bank::new("FED", "Fed", "Federal Reserve", "us", "USD", "FOMC", "Each statement lists every member's vote and names any dissent.", "https://www.federalreserve.gov/newsevents/pressreleases.htm"),
        Bank::new("ECB", "ECB", "European Central Bank", "ez", "EUR", "Governing Council", "Individual votes are not published.", "https://www.ecb.europa.eu/press/pr/html/index.en.html"),
        Bank::new("BOE", "BoE", "Bank of England", "gb", "GBP", "MPC", "The minutes name each member's vote.", "https://www.bankofengland.co.uk/monetary-policy-summary-and-minutes/monetary-policy-summary-and-minutes"),
        Bank::new("BOJ", "BoJ", "Bank of Japan", "jp", "JPY", "Policy Board", "The vote count is in each statement (PDF).", "https://www.boj.or.jp/en/mopo/mpmdeci/index.htm"),
        Bank::new("SNB", "SNB", "Swiss National Bank", "ch", "CHF", "Governing Board", "Decided by the Governing Board; no vote is published.", "https://www.snb.ch/en/the-snb/mandates-goals/monetary-policy/decisions"),
        Bank::new("RBA", "RBA", "Reserve Bank of Australia", "au", "AUD", "Monetary Policy Board", "The statement gives the vote count; rba.gov.au refuses programs.", "https://www.rba.gov.au/media-releases/"),
        Bank::new("RBNZ", "RBNZ", "Reserve Bank of New Zealand", "nz", "NZD", "Monetary Policy Committee", "Decisions by consensus; rbnz.govt.nz refuses programs.", "https://www.rbnz.govt.nz/monetary-policy/monetary-policy-decisions"),
        Bank::new("BOC", "BoC", "Bank of Canada", "ca", "CAD", "Governing Council", "Decisions by consensus; no vote is published.", "https://www.bankofcanada.ca/core-functions/monetary-policy/key-interest-rate/"),
    ];
    let o: J = serde_json::from_str(include_str!("../data/meetings.json")).unwrap_or(J::Null);
    for b in banks.iter_mut() {
        b.pricing_note = "Reading what the market prices…".into();
        let j = &o["banks"][&b.id];
        b.schedule_url = j["source"].as_str().unwrap_or("").into();
        let unv: HashSet<&str> = j["unverified"].as_array().into_iter().flatten().filter_map(|x| x.as_str()).collect();
        for m in j["meetings"].as_array().into_iter().flatten() {
            let a = m.as_array().cloned().unwrap_or_default();
            let last = a.last().and_then(|x| x.as_str()).unwrap_or("");
            let first = a.first().and_then(|x| x.as_str()).unwrap_or("");
            if let (Some(dd), Some(ff)) = (dw_news::util::parse_date(last), dw_news::util::parse_date(first)) {
                b.meetings.push(MeetingDate { decision: dd, first: ff, verified: !unv.contains(last) });
            }
        }
        if let Some(h) = o["heads"][&b.id].as_array().filter(|h| h.len() == 2) {
            b.head_title = h[0].as_str().unwrap_or("").into();
            b.head = h[1].as_str().unwrap_or("").into();
        }
    }
    banks
}

/// The bank by id, code, currency or iso2 (case-insensitive).
pub fn bank(key: &str) -> Option<Bank> {
    let s = st().lock();
    s.banks
        .iter()
        .find(|b| b.id.eq_ignore_ascii_case(key) || b.code.eq_ignore_ascii_case(key) || b.currency.eq_ignore_ascii_case(key) || b.iso2.eq_ignore_ascii_case(key))
        .cloned()
}
pub fn banks() -> Vec<Bank> {
    st().lock().banks.clone()
}
pub fn polymarket() -> (bool, String) {
    let s = st().lock();
    (s.poly_ok, s.poly_status.clone())
}

// ------------------------------------------------------------------------------------------------ texts
fn pct2(v: f64) -> String {
    format!("{v:.2}%")
}
fn txe(s: &str, en: bool) -> String {
    if en { s.to_string() } else { tr("economy", s) }
}
fn as_of(d: NaiveDate) -> String {
    trf("economy", "as of %1", &[&fmt_date(d, &tr("economy", "MMM d"))])
}
fn move_text(delta: f64, after: f64, deposit: bool, en: bool) -> String {
    let bp = (delta * 100.0).round() as i64;
    let (hold, up, down) = if deposit {
        ("Held the deposit facility rate at %1", "Raised the deposit facility rate by %1bp to %2", "Cut the deposit facility rate by %1bp to %2")
    } else {
        ("Held the policy rate at %1", "Raised the policy rate by %1bp to %2", "Cut the policy rate by %1bp to %2")
    };
    if bp == 0 {
        return dw_core::i18n::fill(&txe(hold, en), &[&pct2(after)]);
    }
    dw_core::i18n::fill(&txe(if bp > 0 { up } else { down }, en), &[&bp.abs().to_string(), &pct2(after)])
}
/// A decision's English text (as Facts stores it) in the interface language; unchanged when it is not one of ours.
pub fn decision_text_shown(en: &str) -> String {
    const T: &[&str] = &[
        "Held the deposit facility rate at %1", "Raised the deposit facility rate by %1bp to %2", "Cut the deposit facility rate by %1bp to %2", "Held the policy rate at %1",
        "Raised the policy rate by %1bp to %2", "Cut the policy rate by %1bp to %2", "Raised the three key rates by %1bp — deposit facility %2",
        "Cut the three key rates by %1bp — deposit facility %2", "Held the target range at %1", "Raised the target range by %1bp to %2", "Cut the target range by %1bp to %2",
        "Held Bank Rate at %1", "Raised Bank Rate by %1bp to %2", "Cut Bank Rate by %1bp to %2",
    ];
    static VOTE: OnceLock<Regex> = OnceLock::new();
    let vm = VOTE.get_or_init(|| Regex::new(r"^(.*?)( \(vote [^)]*\))?$").unwrap()).captures(en);
    let (body, vote) = vm.map(|m| (m.get(1).map(|x| x.as_str()).unwrap_or(""), m.get(2).map(|x| x.as_str()).unwrap_or(""))).unwrap_or((en, ""));
    for t in T {
        let pat = format!("^{}$", regex::escape(t).replace("%1", "(.+?)").replace("%2", "(.+?)"));
        let Ok(rx) = Regex::new(&pat) else { continue };
        if let Some(m) = rx.captures(body) {
            let args: Vec<String> = (1..m.len()).map(|k| m.get(k).map(|x| x.as_str().to_string()).unwrap_or_default()).collect();
            let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
            return format!("{}{vote}", dw_core::i18n::fill(&tr("economy", t), &refs));
        }
    }
    en.to_string()
}

fn plain_text(html: &[u8]) -> String {
    static SCRIPT: OnceLock<Regex> = OnceLock::new();
    static STYLE: OnceLock<Regex> = OnceLock::new();
    static TAG: OnceLock<Regex> = OnceLock::new();
    static NUM: OnceLock<Regex> = OnceLock::new();
    let s = String::from_utf8_lossy(html);
    let s = SCRIPT.get_or_init(|| Regex::new(r"(?s)<script.*?</script>").unwrap()).replace_all(&s, "");
    let s = STYLE.get_or_init(|| Regex::new(r"(?s)<style.*?</style>").unwrap()).replace_all(&s, "");
    let s = TAG.get_or_init(|| Regex::new(r"<[^>]+>").unwrap()).replace_all(&s, " ");
    let s = NUM.get_or_init(|| Regex::new(r"&#(x?[0-9a-fA-F]+);").unwrap()).replace_all(&s, |c: &regex::Captures| {
        let n = &c[1];
        let cp = if let Some(h) = n.strip_prefix('x') { u32::from_str_radix(h, 16).ok() } else { n.parse().ok() };
        cp.and_then(char::from_u32).map(|c| c.to_string()).unwrap_or_default()
    });
    let s = s.replace("&nbsp;", " ").replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&rsquo;", "’")
        .replace("&ndash;", "–").replace("&mdash;", "—").replace('\u{A0}', " ");
    dw_news::util::simplified(&s)
}
/// "3-3/4" → 3.75, "4" → 4, "1/4" → 0.25
fn parse_frac(s: &str) -> f64 {
    let s = s.trim();
    let dash = s.find('-');
    if s.contains('/') {
        let f = match dash { Some(d) => &s[d + 1..], None => s };
        let whole: f64 = dash.map(|d| s[..d].parse().unwrap_or(0.0)).unwrap_or(0.0);
        let (a, b) = f.split_once('/').unwrap_or((f, "1"));
        let b: f64 = b.parse().unwrap_or(0.0);
        whole + if b != 0.0 { a.parse::<f64>().unwrap_or(0.0) / b } else { 0.0 }
    } else {
        s.parse().unwrap_or(0.0)
    }
}
fn en_date(s: &str, f: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s.trim(), f).ok()
}

// ------------------------------------------------------------------------------------------------ service
pub fn ensure_loaded() {
    let now = Utc::now().timestamp_millis();
    const M: i64 = 60 * 1000;
    let mut due = vec![];
    {
        let mut s = st().lock();
        let shown = !s.active.is_empty();
        let mut d = |k: &'static str, every: i64| {
            if s.started.get(k).map(|t| now - t < every).unwrap_or(false) {
                return;
            }
            s.started.insert(k.into(), now);
            due.push(k);
        };
        d("rates", 30 * M);
        d("fedschedule", 24 * 60 * M);
        d("fedpricing", if shown { 5 } else { 15 } * M);
        d("ecbpricing", if shown { 5 } else { 60 } * M);
        d("bocpricing", 30 * M);
        d("boepricing", 30 * M);
        d("bojpricing", 30 * M);
        d("snbpricing", 30 * M);
        d("fjpricing", 30 * M);
        d("decisions", 6 * 60 * M);
        d("poly", 6 * 60 * M);
    }
    watch();
    for k in due {
        tokio::spawn(async move {
            match k {
                "rates" => load_rates().await,
                "fedschedule" => load_fed_schedule().await,
                "fedpricing" => load_fed_pricing().await,
                "ecbpricing" => load_ecb_pricing().await,
                "bocpricing" => load_boc_pricing().await,
                "boepricing" => load_boe_pricing().await,
                "bojpricing" => load_boj_pricing().await,
                "snbpricing" => load_snb_pricing().await,
                "fjpricing" => load_fj_pricing().await,
                "decisions" => load_decisions().await,
                _ => probe_polymarket().await,
            }
        });
    }
}
fn again(k: &str) {
    st().lock().started.remove(k);
    ensure_loaded();
}

/// The calendar, the wire's pictures/articles and the interface language are followed once.
fn watch() {
    {
        let mut s = st().lock();
        if s.watching {
            return;
        }
        s.watching = true;
    }
    tokio::spawn(async {
        let mut rx = events::subscribe();
        loop {
            match rx.recv().await {
                Ok(e) if e.topic == "calendar" => read_calendar_decisions(),
                Ok(e) if e.topic == "calendar.actual" => {
                    if !ratetables::decision_of(e.payload["currency"].as_str().unwrap_or(""), e.payload["title"].as_str().unwrap_or("")).is_empty() {
                        read_calendar_decisions();
                    }
                }
                Ok(e) if e.topic == "wire" => {
                    let any = e.payload["added"].as_array().into_iter().flatten().any(|i| {
                        let (src, text, url) = (i["source"].as_str().unwrap_or(""), i["text"].as_str().unwrap_or(""), i["url"].as_str().unwrap_or(""));
                        is_picture(src, text, url) || is_weekly(src, text, url)
                    });
                    if any {
                        tokio::spawn(async {
                            tokio::time::sleep(std::time::Duration::from_secs(20)).await;
                            load_fj_pricing().await;
                        });
                    }
                }
                Ok(e) if e.topic == "settings" && e.payload["key"].as_str() == Some("ui.language") => {
                    // the language changed: every text is rebuilt (loaders run again from the HTTP cache)
                    {
                        let mut s = st().lock();
                        for b in s.banks.iter_mut() {
                            if !b.priced {
                                b.pricing_note = tr("economy", "Reading what the market prices…");
                            }
                        }
                        s.poly_status = tr("economy", "Not checked yet");
                        s.started.clear();
                    }
                    ensure_loaded();
                    changed();
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                _ => {}
            }
        }
    });
}

/// A page showing the odds is on screen: the Fed's and the ECB's are asked every 5 min instead of 15 min / 1 h.
pub fn set_active(owner: &str, active: bool) {
    let start = {
        let mut s = st().lock();
        if active {
            s.active.insert(owner.into());
        } else {
            s.active.remove(owner);
        }
        let start = !s.active.is_empty() && !s.timer;
        if start {
            s.timer = true;
        }
        start
    };
    if active {
        ensure_loaded();
    }
    if start {
        tokio::spawn(async {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                {
                    let mut s = st().lock();
                    if s.active.is_empty() {
                        s.timer = false;
                        break;
                    }
                }
                ensure_loaded();
            }
        });
    }
}
/// Fed and ECB odds older than `max_age_sec` are asked again now.
pub fn refresh_odds(max_age_sec: i64) {
    let now = Utc::now().timestamp_millis();
    {
        let mut s = st().lock();
        for k in ["fedpricing", "ecbpricing"] {
            if s.started.get(k).map(|t| now - t >= max_age_sec * 1000).unwrap_or(false) {
                s.started.remove(k);
            }
        }
    }
    ensure_loaded();
}

// ------------------------------------------------------------------------------------------------ rates
async fn load_rates() {
    let bis = async {
        let from = (Local::now().date_naive() - Duration::days(420)).format("%Y-%m-%d");
        let rep = net::fetch(net::Request::get(format!("https://stats.bis.org/api/v1/data/WS_CBPOL/D.US+XM+GB+JP+CH+AU+NZ+CA/all?startPeriod={from}&format=csv&detail=dataonly")).ttl(3 * 3600)).await;
        if !rep.ok() {
            return;
        }
        let rows = csv(&rep.body, b',');
        let Some(head) = rows.first() else { return };
        let (Some(ia), Some(it), Some(iv)) = (col(head, "REF_AREA"), col(head, "TIME_PERIOD"), col(head, "OBS_VALUE")) else { return };
        let area = |a: &str| -> Option<&'static str> {
            Some(match a { "US" => "FED", "XM" => "ECB", "GB" => "BOE", "JP" => "BOJ", "CH" => "SNB", "AU" => "RBA", "NZ" => "RBNZ", "CA" => "BOC", _ => return None })
        };
        let mut hist: HashMap<&str, Vec<(NaiveDate, f64)>> = HashMap::new();
        for row in &rows[1..] {
            if row.len() <= ia.max(it).max(iv) {
                continue;
            }
            let (Ok(v), Some(d), Some(id)) = (row[iv].parse::<f64>(), dw_news::util::parse_date(&row[it]), area(&row[ia])) else { continue };
            hist.entry(id).or_default().push((d, if row[ia] == "US" { v + 0.125 } else { v }));
        }
        {
            let mut s = st().lock();
            for (id, mut h) in hist {
                h.sort_by(|a, b| a.0.cmp(&b.0));
                s.rate_hist.insert(id.into(), h.clone());
                let Some(b) = s.banks.iter_mut().find(|b| b.id == id) else { continue };
                let Some(last) = h.last() else { continue };
                if !b.rate.is_finite() || b.rate_source_en.starts_with("BIS") || (b.rate_source_en.starts_with("Release calendar") && Some(last.0) > b.rate_as_of) {
                    b.rate = last.1;
                    b.rate_as_of = Some(last.0);
                    b.rate_fetched = rep.fetched;
                    b.rate_source_en = "BIS central bank policy rates (daily)".into();
                    b.rate_source = tr("economy", "BIS central bank policy rates (daily)");
                    b.rate_note = as_of(last.0);
                }
            }
            let ids: Vec<String> = s.banks.iter().map(|b| b.id.clone()).collect();
            for id in ids {
                derive(&mut s, &id);
            }
        }
        read_calendar_decisions();
        apply_fj_table("RBA");
        apply_fj_table("RBNZ");
        changed();
    };
    let fed = async {
        let rep = net::fetch(net::Request::get("https://markets.newyorkfed.org/api/rates/unsecured/effr/last/1.json").ttl(1800)).await;
        let o: J = serde_json::from_slice(&rep.body).unwrap_or(J::Null);
        let Some(r) = o["refRates"].as_array().and_then(|a| a.first()).filter(|_| rep.ok()) else { return };
        let waits = mutate("FED", |b| {
            b.rate = r["targetRateTo"].as_f64().unwrap_or(f64::NAN);
            b.rate_text = format!("{:.2}–{:.2}%", r["targetRateFrom"].as_f64().unwrap_or(f64::NAN), b.rate);
            b.overnight = r["percentRate"].as_f64().unwrap_or(f64::NAN);
            b.rate_as_of = r["effectiveDate"].as_str().and_then(dw_news::util::parse_date);
            if let Some(d) = b.rate_as_of {
                b.rate_note = as_of(d);
            }
            b.rate_source_en = "Federal Reserve Bank of New York (EFFR, target range upper bound)".into();
            b.rate_source = tr("economy", "Federal Reserve Bank of New York (EFFR, target range upper bound)");
            b.rate_fetched = rep.fetched;
        });
        let _ = waits;
        let gave_up = {
            let mut s = st().lock();
            let g = s.fed_waits > 15;
            if g {
                s.fed_waits = 0;
            }
            g
        };
        if gave_up {
            again("fedpricing");
        }
        changed();
    };
    let ecb = async {
        let rep = net::fetch(net::Request::get("https://data-api.ecb.europa.eu/service/data/FM/B.U2.EUR.4F.KR.DFR.LEV?lastNObservations=12&format=csvdata").ttl(3600)).await;
        let rows = csv(&rep.body, b',');
        if rep.ok() && rows.len() >= 2 {
            if let (Some(it), Some(iv)) = (col(&rows[0], "TIME_PERIOD"), col(&rows[0], "OBS_VALUE")) {
                let mut ch: Vec<(NaiveDate, f64)> = rows[1..].iter().filter(|r| r.len() > it.max(iv)).filter_map(|r| Some((dw_news::util::parse_date(&r[it])?, r[iv].parse().ok()?))).collect();
                ch.sort_by(|a, b| a.0.cmp(&b.0));
                if let Some(last) = ch.last().cloned() {
                    mutate("ECB", |b| {
                        b.rate = last.1;
                        b.rate_as_of = Some(Local::now().date_naive());
                        b.rate_note = trf("economy", "since %1", &[&fmt_date(last.0, &tr("economy", "MMM d"))]);
                        b.rate_since = Some(last.0);
                        b.rate_source_en = "ECB deposit facility rate (ECB Data Portal)".into();
                        b.rate_source = tr("economy", "ECB deposit facility rate (ECB Data Portal)");
                        b.rate_fetched = rep.fetched;
                    });
                    changed();
                }
            }
        }
        let er = net::fetch(net::Request::get("https://data-api.ecb.europa.eu/service/data/EST/B.EU000A2X2A25.WT?lastNObservations=1&format=csvdata").ttl(3600)).await;
        let rows = csv(&er.body, b',');
        if er.ok() && rows.len() >= 2 {
            if let Some(iv) = col(&rows[0], "OBS_VALUE") {
                if let Some(v) = rows.last().and_then(|r| r.get(iv)).and_then(|v| v.parse::<f64>().ok()) {
                    mutate("ECB", |b| b.overnight = v);
                    load_ecb_pricing().await;
                }
            }
        }
    };
    let boe = async {
        let from = format!("{:02}/{}/{}", (Local::now().date_naive() - Duration::days(30)).day(), crate::util::short_month_en((Local::now().date_naive() - Duration::days(30)).month()), (Local::now().date_naive() - Duration::days(30)).year());
        let url = format!("https://www.bankofengland.co.uk/boeapps/database/_iadb-fromshowcolumns.asp?csv.x=yes&Datefrom={from}&Dateto=now&SeriesCodes=IUDBEDR,IUDSOIA&CSVF=TN&UsingCodes=Y&VPD=Y&VFD=N");
        let rep = net::fetch(net::Request::get(url).ttl(3600)).await;
        let rows = csv(&rep.body, b',');
        if !rep.ok() || rows.len() < 2 || rows[0].first().map(|s| s.as_str()) != Some("DATE") {
            return;
        }
        let rerun = {
            let mut s = st().lock();
            if let Some(b) = s.banks.iter_mut().find(|b| b.id == "BOE") {
                for r in rows[1..].iter().rev() {
                    let Some(v) = r.get(1).and_then(|v| v.parse::<f64>().ok()) else { continue };
                    b.rate = v;
                    b.rate_as_of = en_date(&r[0], "%d %b %Y");
                    if let Some(d) = b.rate_as_of {
                        b.rate_note = as_of(d);
                    }
                    b.rate_source_en = "Bank of England Bank Rate (IADB IUDBEDR)".into();
                    b.rate_source = tr("economy", "Bank of England Bank Rate (IADB IUDBEDR)");
                    b.rate_fetched = rep.fetched;
                    break;
                }
            }
            let mut sonia: Vec<(NaiveDate, f64)> = rows[1..].iter().filter_map(|r| Some((en_date(r.first()?, "%d %b %Y")?, r.get(2)?.parse().ok()?))).collect();
            sonia.sort_by(|a, b| a.0.cmp(&b.0));
            let mut rerun = false;
            if let Some(last) = sonia.last().cloned() {
                s.sonia = sonia;
                if let Some(b) = s.banks.iter_mut().find(|b| b.id == "BOE") {
                    b.overnight = last.1;
                }
                rerun = s.boe_no_sonia;
                s.boe_no_sonia = false;
            }
            rerun
        };
        changed();
        if rerun {
            load_boe_pricing().await;
        }
    };
    let boc = async {
        let rep = net::fetch(net::Request::get("https://www.bankofcanada.ca/valet/observations/V39079,AVG.INTWO/json?recent=10").ttl(3600)).await;
        let o: J = serde_json::from_slice(&rep.body).unwrap_or(J::Null);
        let Some(obs) = o["observations"].as_array().filter(|a| rep.ok() && !a.is_empty()) else { return };
        mutate("BOC", |b| {
            let (mut got_rate, mut got_on) = (false, false);
            for v in obs.iter().rev() {
                if let Some(t) = v["V39079"]["v"].as_str().filter(|t| !t.is_empty() && !got_rate) {
                    got_rate = true;
                    b.rate = t.parse().unwrap_or(f64::NAN);
                    b.rate_as_of = v["d"].as_str().and_then(dw_news::util::parse_date);
                    if let Some(d) = b.rate_as_of {
                        b.rate_note = as_of(d);
                    }
                    b.rate_source_en = "Bank of Canada target for the overnight rate (Valet V39079)".into();
                    b.rate_source = tr("economy", "Bank of Canada target for the overnight rate (Valet V39079)");
                    b.rate_fetched = rep.fetched;
                }
                if let Some(c) = v["AVG.INTWO"]["v"].as_str().filter(|c| !c.is_empty() && !got_on) {
                    got_on = true;
                    b.overnight = c.parse().unwrap_or(f64::NAN);
                }
            }
        });
        changed();
        load_boc_pricing().await;
    };
    let snb = async {
        let from = (Local::now().date_naive() - Duration::days(40)).format("%Y-%m-%d");
        let rep = net::fetch(net::Request::get(format!("https://data.snb.ch/api/cube/snbgwdzid/data/csv/en?fromDate={from}")).ttl(3600)).await;
        if !rep.ok() {
            return;
        }
        let rows = csv(&rep.body, b';');
        mutate("SNB", |b| {
            for r in &rows {
                if r.len() < 3 {
                    continue;
                }
                let Some(d) = dw_news::util::parse_date(&r[0]).filter(|_| r[0].len() == 10) else { continue };
                if r[1] == "LZ" && (b.rate_as_of.is_none() || Some(d) >= b.rate_as_of || b.rate_source_en.starts_with("BIS")) {
                    b.rate = r[2].parse().unwrap_or(f64::NAN);
                    b.rate_as_of = Some(d);
                    b.rate_note = as_of(d);
                    b.rate_source_en = "SNB policy rate (SNB data portal)".into();
                    b.rate_source = tr("economy", "SNB policy rate (SNB data portal)");
                    b.rate_fetched = rep.fetched;
                }
                if r[1] == "SARON" {
                    b.overnight = r[2].parse().unwrap_or(f64::NAN);
                }
            }
        });
        changed();
    };
    tokio::join!(bis, fed, ecb, boe, boc, snb);
}

fn read_calendar_decisions() {
    let now = Utc::now();
    let cur = dw_news::calendar::current_week();
    let mut any = false;
    for w in (0..=3).rev() {
        for e in dw_news::calendar::events_of(cur - Duration::days(7 * w)) {
            let id = ratetables::decision_of(&e.currency, &e.title);
            if id.is_empty() || e.time > now || !e.actual.num() || e.actual.suffix != "%" || e.actual.v.abs() > 20.0 {
                continue;
            }
            let day = e.time.date_naive();
            let mut s = st().lock();
            let Some(b) = s.banks.iter_mut().find(|b| b.id == id) else { continue };
            if b.rate_as_of.map(|a| a >= day).unwrap_or(false) {
                continue;
            }
            let src = e.actual_source.replace(" headline", "").replace(" official series", "");
            b.rate = e.actual.v;
            b.rate_as_of = Some(day);
            b.rate_fetched = Some(now);
            b.rate_text.clear();
            b.rate_note = as_of(day);
            b.rate_source_en = "Release calendar, decision of the day".into();
            b.rate_source = trf("economy", "Release calendar, decision of the day (%1)", &[&src]);
            let h = s.rate_hist.entry(id.into()).or_default();
            if h.last().map(|l| l.0 <= day).unwrap_or(true) {
                h.push((day + Duration::days(1), e.actual.v));
            }
            derive(&mut s, id);
            any = true;
        }
    }
    if any {
        changed();
    }
}

async fn load_fed_schedule() {
    let rep = net::fetch(net::Request::get("https://www.federalreserve.gov/monetarypolicy/fomccalendars.htm").ttl(24 * 3600)).await;
    if !rep.ok() {
        return;
    }
    let s = rep.text();
    static RH: OnceLock<Regex> = OnceLock::new();
    static RM: OnceLock<Regex> = OnceLock::new();
    static RD: OnceLock<Regex> = OnceLock::new();
    let rh = RH.get_or_init(|| Regex::new(r"(\d{4}) FOMC Meetings").unwrap());
    let rm = RM.get_or_init(|| Regex::new(r"fomc-meeting__month[^>]*>\s*<strong>([^<]+)</strong>").unwrap());
    let rd = RD.get_or_init(|| Regex::new(r"fomc-meeting__date[^>]*>([^<]+)<").unwrap());
    let mut heads: Vec<(usize, i32)> = rh.captures_iter(&s).map(|m| (m.get(0).unwrap().start(), m[1].parse().unwrap_or(0))).collect();
    heads.sort();
    let mut out: Vec<MeetingDate> = vec![];
    let this_year = Local::now().year();
    for i in 0..heads.len() {
        let y = heads[i].1;
        if y < this_year - 1 {
            continue;
        }
        let seg = &s[heads[i].0..if i + 1 < heads.len() { heads[i + 1].0 } else { s.len() }];
        let months: Vec<String> = rm.captures_iter(seg).map(|m| m[1].trim().to_string()).collect();
        let dates: Vec<String> = rd.captures_iter(seg).map(|m| m[1].trim().to_string()).collect();
        for k in 0..months.len().min(dates.len()) {
            if dates[k].contains("notation") || dates[k].to_lowercase().contains("unscheduled") {
                continue;
            }
            let mm: Vec<&str> = months[k].split('/').collect();
            let d = dates[k].replace('*', "");
            let d = d.split(' ').next().unwrap_or("");
            let dd: Vec<&str> = d.split('-').collect();
            let (Some(m1), Some(m2)) = (dw_news::util::month_index(mm[0]), dw_news::util::month_index(mm[mm.len() - 1])) else { continue };
            let (Some(first), Some(dec)) = (
                dw_news::util::ymd(y, m1, dd[0].trim().parse().unwrap_or(0)),
                dw_news::util::ymd(y, m2, dd[dd.len() - 1].trim().parse().unwrap_or(0)),
            ) else { continue };
            out.push(MeetingDate { decision: dec, first, verified: true });
        }
    }
    if out.len() < 6 {
        return;
    }
    out.sort_by(|a, b| a.decision.cmp(&b.decision));
    mutate("FED", |b| b.meetings = out);
    changed();
    load_fed_pricing().await;
}

// ------------------------------------------------------------------------------------------------ pricing
type Hint = Box<dyn Fn(i64) -> Vec<f64> + Send + Sync>;

fn apply_rates(b: &mut Bank, meets: &[MeetingDate], r0: f64, r: &[f64]) {
    let odds = odds_from_path(r0, r);
    b.path.clear();
    let mut prev = r0;
    for i in 0..odds.len().min(meets.len()).min(10) {
        b.path.push(PathPoint { meeting: meets[i].clone(), rate: b.rate + (r[i] - r0), bp: (r[i] - prev) * 100.0, odds: odds[i] });
        prev = r[i];
    }
    b.priced = !b.path.is_empty();
    b.implied_bp = if b.priced { b.path[0].bp } else { f64::NAN };
    b.priced_at = Some(Utc::now());
}

fn compute_from_quotes(b: &mut Bank, eff: &[NaiveDate], meets: &[MeetingDate], contracts: &[(String, RateContract)], g: &Gather, hint: Option<&Hint>) {
    let solve_at = |t_max: i64, hourly: bool| -> Vec<f64> {
        let mut cs = vec![];
        for (sym, c0) in contracts {
            let s = if hourly { g.hourly.get(sym) } else { g.daily.get(sym) };
            let mut px = f64::NAN;
            for (t, c) in s.into_iter().flatten() {
                if *t <= t_max {
                    px = *c;
                }
            }
            if !px.is_finite() {
                continue;
            }
            let mut c = *c0;
            c.avg = 100.0 - px;
            cs.push(c);
        }
        solve_meeting_rates(b.overnight, eff, &cs, &hint.map(|h| h(t_max)).unwrap_or_default())
    };
    let now = Utc::now().timestamp();
    let r = solve_at(now + 86400, false);
    let odds = odds_from_path(b.overnight, &r);
    b.path.clear();
    let mut prev = b.overnight;
    for i in 0..odds.len().min(meets.len()).min(10) {
        b.path.push(PathPoint { meeting: meets[i].clone(), rate: b.rate + (r[i] - b.overnight), bp: (r[i] - prev) * 100.0, odds: odds[i] });
        prev = r[i];
    }
    b.priced = !b.path.is_empty();
    b.implied_bp = if b.priced { b.path[0].bp } else { f64::NAN };
    b.priced_at = Some(Utc::now());
    let rw = solve_at(now - 7 * 86400, false);
    b.implied_bp_week_ago = rw.first().filter(|v| v.is_finite()).map(|v| (v - b.overnight) * 100.0).unwrap_or(f64::NAN);
    let use_hourly = g.hourly.values().any(|s| s.len() > 24);
    let mut ts: Vec<i64> = (if use_hourly { &g.hourly } else { &g.daily }).values().flatten().map(|(t, _)| *t).filter(|t| *t > now - 31 * 86400).collect();
    ts.sort();
    ts.dedup();
    b.history.clear();
    for t in ts {
        let rt = solve_at(t, use_hourly);
        let o = odds_from_path(b.overnight, &rt);
        if o.is_empty() {
            continue;
        }
        let n = b.path.len();
        b.history.push(OddsSample { t: Utc.timestamp_opt(t, 0).unwrap(), meetings: o.into_iter().take(n).collect(), levels: rt.into_iter().take(n).collect() });
    }
    b.history_source = if use_hourly { "hourly closes".into() } else { "daily settlements".into() };
}

/// Two priced meetings inside one 3-month contract: its move is shared (caveat appended to the note).
fn with_shared_contract_caveat(note: &str, b: &Bank, eff: &[NaiveDate], contracts: &[(String, RateContract)], split_at: Option<DateTime<Utc>>) -> (String, bool) {
    if !b.priced {
        return (note.into(), false);
    }
    let n = eff.len().min(b.path.len());
    for (_, c) in contracts {
        for i in 0..n.saturating_sub(1) {
            if c.start < eff[i] && eff[i + 1] < c.end {
                let cav = match split_at {
                    Some(t) => trf("economy", "Two meetings fall inside one 3-month contract: its move is shared between them as in FinancialJuice's table of %1.", &[&shown_time(&t)]),
                    None => tr("economy", "Two meetings fall inside one 3-month contract: a move priced only for the second one is shown split between both (the futures can't tell them apart)."),
                };
                return (if note.is_empty() { cav } else { format!("{note} {cav}") }, true);
            }
        }
    }
    (note.into(), false)
}

async fn gather_candles(contracts: &[(String, RateContract)], intervals: &[(&str, &str, u64, bool)]) -> Gather {
    let mut g = Gather::default();
    let jobs = contracts.iter().flat_map(|(sym, _)| intervals.iter().map(move |(iv, range, ttl, hourly)| (sym.clone(), *iv, *range, *ttl, *hourly)));
    let res = futures::future::join_all(jobs.map(|(sym, iv, range, ttl, hourly)| async move {
        let s = dw_market::candles::candles(&sym, iv, range, Some(ttl)).await;
        (sym, hourly, s.bars.iter().map(|b| (b.t, b.c)).collect::<Vec<_>>())
    }))
    .await;
    for (sym, hourly, bars) in res {
        if hourly { g.hourly.insert(sym, bars) } else { g.daily.insert(sym, bars) };
    }
    g
}

async fn load_fed_pricing() {
    let Some(b) = get("FED") else { return };
    let meets = b.upcoming(10);
    if meets.is_empty() {
        return;
    }
    let eff: Vec<NaiveDate> = meets.iter().map(|m| m.decision + Duration::days(1)).collect();
    let today = Local::now().date_naive();
    let mut contracts = vec![];
    let mut m = dw_news::util::first_of_month(today);
    let last = dw_news::util::add_months(meets.last().unwrap().decision, 2);
    while m <= last && contracts.len() < 16 {
        contracts.push((format!("ZQ{}{:02}.CBT", month_code(m.month()), m.year() % 100), RateContract { start: m, end: dw_news::util::add_months(m, 1), avg: f64::NAN }));
        m = dw_news::util::add_months(m, 1);
    }
    // the daily series carries today's price (under 4 min old); the hourly one only draws the history
    let g = gather_candles(&contracts, &[("1d", "3mo", 240, false), ("1h", "1mo", 1800, true)]).await;
    let Some(fb) = get("FED") else { return };
    if !fb.overnight.is_finite() || !fb.rate.is_finite() {
        let waits = {
            let mut s = st().lock();
            s.fed_waits += 1;
            s.fed_waits
        };
        if waits <= 15 {
            tokio::spawn(async {
                tokio::time::sleep(std::time::Duration::from_secs(4)).await;
                again("fedpricing");
            });
        } else if !fb.priced {
            mutate("FED", |b| b.pricing_note = tr("economy", "The NY Fed effective rate (EFFR) did not answer: no odds without today's level."));
            changed();
        }
        return;
    }
    st().lock().fed_waits = 0;
    mutate("FED", |b| {
        compute_from_quotes(b, &eff, &meets, &contracts, &g, None);
        b.pricing_source_en = "computed by Deepwater from CME 30-day fed funds futures (ZQ, via Yahoo Finance)".into();
        b.pricing_source = tr("economy", "computed by Deepwater from CME 30-day fed funds futures (ZQ, via Yahoo Finance)");
        b.pricing_note = if b.priced { String::new() } else { tr("economy", "Fed funds futures did not answer.") };
    });
    changed();
}

async fn load_ecb_pricing() {
    let Some(b) = get("ECB") else { return };
    if !b.overnight.is_finite() {
        return;
    }
    let meets = b.upcoming(10);
    if meets.is_empty() {
        return;
    }
    let eff: Vec<NaiveDate> = meets.iter().map(|m| m.decision + Duration::days(6)).collect();
    let today = Local::now().date_naive();
    // from the contract whose 3-month reference period holds today (it starts at the IMM date of the quarter month
    // before today's quarter: on Oct 1, Sep 16 → Dec 16, which prices the late-October meeting); one ended is dropped
    let q = ((today.month() - 1) / 3) * 3;
    let (mut y, mut m) = if q == 0 { (today.year() - 1, 12) } else { (today.year(), q) };
    let mut contracts = vec![];
    for _ in 0..8 {
        let s = imm(y, m);
        let e = if m + 3 > 12 { imm(y + 1, m - 9) } else { imm(y, m + 3) };
        if e > today {
            contracts.push((format!("ESR{}{:02}.CME", month_code(m), y % 100), RateContract { start: s, end: e, avg: f64::NAN }));
        }
        m += 3;
        if m > 12 {
            m -= 12;
            y += 1;
        }
    }
    let g = gather_candles(&contracts, &[("1d", "6mo", 240, false)]).await;
    let Some(eb) = get("ECB") else { return };
    if !eb.rate.is_finite() {
        return;
    }
    let (hint, split_at) = picture_hint(&eb, &meets);
    mutate("ECB", |b| {
        compute_from_quotes(b, &eff, &meets, &contracts, &g, hint.as_ref());
        b.pricing_source_en = "computed by Deepwater from CME 3-month €STR futures (ESR, via Yahoo Finance)".into();
        b.pricing_source = tr("economy", "computed by Deepwater from CME 3-month €STR futures (ESR, via Yahoo Finance)");
        let note = if b.priced { tr("economy", "Thin market: few trades per day, odds can lag.") } else { tr("economy", "€STR futures did not answer.") };
        let (n, shared) = with_shared_contract_caveat(&note, b, &eff, &contracts, split_at);
        b.pricing_note = n;
        shared
    })
    .map(|shared| st().lock().split.insert("ECB".into(), if shared { split_at } else { None }));
    changed();
}

fn plausible_corra(px: f64) -> bool {
    px.is_finite() && px > 80.0 && px < 101.0
}

async fn load_boc_pricing() {
    let Some(b) = get("BOC") else { return };
    if !b.overnight.is_finite() || !b.rate.is_finite() {
        return;
    }
    let rep = net::fetch(net::Request::get("https://www.m-x.ca/en/trading/data/quotes?symbol=CRA*").ttl(3600)).await;
    if !rep.ok() {
        return;
    }
    let s = rep.text();
    static RX: OnceLock<Regex> = OnceLock::new();
    let rx = RX.get_or_init(|| Regex::new(r"data-row='([^']*)'").unwrap());
    let fetched = rep.fetched.map(|f| f.timestamp()).unwrap_or_else(|| Utc::now().timestamp());
    let mut contracts = vec![];
    let mut g = Gather::default();
    let today = Local::now().date_naive();
    for m in rx.captures_iter(&s) {
        let js = m[1].replace("&quot;", "\"").replace("&amp;", "&");
        let o: J = serde_json::from_str(&js).unwrap_or(J::Null);
        let sym = o["symbol"].as_str().unwrap_or("").to_string();
        let exp = o["expiry_date"].as_str().and_then(dw_news::util::parse_date);
        let num = |k: &str| o[k].as_f64().or_else(|| o[k].as_str().and_then(|x| x.parse().ok())).unwrap_or(f64::NAN);
        let px = ["settlement_price", "last_price", "last_close_price"].iter().map(|f| num(f)).find(|v| plausible_corra(*v)).unwrap_or(0.0);
        let Some(exp) = exp else { continue };
        if sym.len() < 6 || px <= 0.0 || exp <= today {
            continue;
        }
        let Some(mon) = "FGHJKMNQUVXZ".find(&sym[3..4]).map(|i| i as u32 + 1) else { continue };
        let yr = 2000 + sym[4..6].parse::<i32>().unwrap_or(0);
        contracts.push((sym.clone(), RateContract { start: imm(yr, mon), end: exp, avg: f64::NAN }));
        g.daily.insert(sym, vec![(fetched, px)]);
    }
    if contracts.is_empty() {
        return;
    }
    // the terminal's own odds history for the BoC: one snapshot per hour at most, kept 120 days
    let file = paths::data("macro").join("odds-boc.json");
    let (hist, read_ok) = read_json(&file);
    let mut hist: Vec<J> = hist.as_array().cloned().unwrap_or_default();
    let mut dropped = false;
    for h in hist.iter_mut() {
        if let Some(px) = h["px"].as_object_mut() {
            let before = px.len();
            px.retain(|_, v| plausible_corra(v.as_f64().unwrap_or(f64::NAN)));
            dropped |= px.len() != before;
        }
    }
    hist.retain(|h| h["px"].as_object().map(|o| !o.is_empty()).unwrap_or(false));
    if read_ok && dropped {
        write_json(&file, &J::Array(hist.clone()));
    }
    let last_t = hist.last().and_then(|h| h["t"].as_f64()).unwrap_or(0.0) as i64;
    if read_ok && fetched - last_t > 50 * 60 {
        let px: Map<String, J> = g.daily.iter().map(|(k, v)| (k.clone(), json!(v.last().map(|x| x.1).unwrap_or(0.0)))).collect();
        hist.push(json!({"t": fetched as f64, "px": px}));
        while hist.first().map(|h| fetched - h["t"].as_f64().unwrap_or(0.0) as i64 > 120 * 86400).unwrap_or(false) {
            hist.remove(0);
        }
        write_json(&file, &J::Array(hist.clone()));
    }
    for h in &hist {
        let t = h["t"].as_f64().unwrap_or(0.0) as i64;
        if t == fetched {
            continue;
        }
        for (k, v) in h["px"].as_object().into_iter().flatten() {
            if let Some(ser) = g.daily.get_mut(k) {
                ser.push((t, v.as_f64().unwrap_or(f64::NAN)));
            }
        }
    }
    for ser in g.daily.values_mut() {
        ser.sort_by(|a, b| a.0.cmp(&b.0));
    }
    let Some(bb) = get("BOC") else { return };
    let meets = bb.upcoming(10);
    let eff: Vec<NaiveDate> = meets.iter().map(|m| m.decision + Duration::days(1)).collect();
    let (hint, split_at) = picture_hint(&bb, &meets);
    let shared = mutate("BOC", |b| {
        compute_from_quotes(b, &eff, &meets, &contracts, &g, hint.as_ref());
        b.pricing_source_en = "computed by Deepwater from Montréal Exchange 3-month CORRA futures (CRA, settlement prices)".into();
        b.pricing_source = tr("economy", "computed by Deepwater from Montréal Exchange 3-month CORRA futures (CRA, settlement prices)");
        let note = if b.priced { String::new() } else { tr("economy", "CORRA futures did not answer.") };
        let (n, shared) = with_shared_contract_caveat(&note, b, &eff, &contracts, split_at);
        b.pricing_note = n;
        b.history_source = "snapshots recorded by this app".into();
        shared
    });
    st().lock().split.insert("BOC".into(), if shared == Some(true) { split_at } else { None });
    changed();
}

/// A file of months of snapshots that can't be downloaded again: one that does not parse is set aside
/// (`<file>.unreadable-<UTC time>`, never overwritten) and read as empty; false when it can't be read or set aside.
fn read_json(file: &std::path::Path) -> (J, bool) {
    if !file.exists() {
        return (J::Null, true);
    }
    let Ok(b) = std::fs::read(file) else { return (J::Null, false) };
    if b.iter().all(|c| c.is_ascii_whitespace()) {
        return (J::Null, true);
    }
    match serde_json::from_slice::<J>(&b) {
        Ok(v) => (v, true),
        Err(_) => {
            let aside = format!("{}.unreadable-{}", file.display(), Utc::now().format("%Y%m%d%H%M%S"));
            log::warn!("[macro] {} does not parse, moved to {aside}", file.display());
            (J::Null, std::fs::rename(file, aside).is_ok())
        }
    }
}
fn write_json(file: &std::path::Path, v: &J) -> bool {
    paths::write_atomic(file, &serde_json::to_vec(v).unwrap_or_default()).is_ok()
}

/// Appends one snapshot of prices to paths::data("macro")/<name> (if the last is older than 50 min, keeps 120 days) and
/// merges every recorded snapshot into g.daily.
fn record_snapshots(name: &str, fetched: i64, g: &mut Gather) {
    let file = paths::data("macro").join(name);
    let (h, ok) = read_json(&file);
    let mut hist: Vec<J> = h.as_array().cloned().unwrap_or_default();
    let last_t = hist.last().and_then(|x| x["t"].as_f64()).unwrap_or(0.0) as i64;
    if ok && (fetched - last_t).abs() > 50 * 60 && fetched > last_t {
        let px: Map<String, J> = g.daily.iter().filter_map(|(k, v)| v.last().map(|x| (k.clone(), json!(x.1)))).collect();
        hist.push(json!({"t": fetched as f64, "px": px}));
        while hist.first().map(|x| fetched - x["t"].as_f64().unwrap_or(0.0) as i64 > 120 * 86400).unwrap_or(false) {
            hist.remove(0);
        }
        write_json(&file, &J::Array(hist.clone()));
    }
    for x in &hist {
        let t = x["t"].as_f64().unwrap_or(0.0) as i64;
        if t == fetched {
            continue;
        }
        for (k, v) in x["px"].as_object().into_iter().flatten() {
            if let Some(ser) = g.daily.get_mut(k) {
                ser.push((t, v.as_f64().unwrap_or(f64::NAN)));
            }
        }
    }
    for ser in g.daily.values_mut() {
        ser.sort_by(|a, b| a.0.cmp(&b.0));
    }
}

async fn load_boe_pricing() {
    // today's level is SONIA (IADB): waited for a minute, then the curve's own level (and say so)
    for _ in 0..12 {
        let ready = {
            let s = st().lock();
            s.banks.iter().find(|b| b.id == "BOE").map(|b| b.rate.is_finite()).unwrap_or(false) && !s.sonia.is_empty()
        };
        if ready {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    }
    if !get("BOE").map(|b| b.rate.is_finite()).unwrap_or(false) {
        return;
    }
    let rep = net::fetch(net::Request::get("https://www.bankofengland.co.uk/-/media/boe/files/statistics/yield-curves/latest-yield-curve-data.zip").ttl(2 * 3600).timeout_ms(60_000)).await;
    if !rep.ok() {
        mutate("BOE", |b| b.pricing_note = trf("economy", "Bank of England yield-curve file did not answer (%1).", &[&rep.describe()]));
        changed();
        return;
    }
    let body = rep.body.clone();
    let rows: Vec<OisCurve> = tokio::task::spawn_blocking(move || {
        let files = crate::xlsx::unzip(&body, &[]);
        let Some(file) = files.iter().find(|(k, _)| k.starts_with("OIS daily data")).map(|(_, v)| v.clone()) else { return vec![] };
        let Some(sheet) = crate::xlsx::sheet(&file, "1. fwds, short end") else { return vec![] };
        let mut out = vec![];
        let mut months: Vec<f64> = vec![];
        for row in sheet {
            if row.is_empty() {
                continue;
            }
            if row[0].text() == "months:" {
                months = row[1..].iter().map(|c| c.num().unwrap_or(f64::NAN)).collect();
                continue;
            }
            let Some(serial) = row[0].num() else { continue };
            if months.is_empty() {
                continue;
            }
            let mut c = OisCurve { date: NaiveDate::from_ymd_opt(1899, 12, 30).unwrap() + Duration::days(serial as i64), months: vec![], fwd: vec![] };
            for (i, cell) in row.iter().enumerate().skip(1) {
                if i - 1 >= months.len() {
                    break;
                }
                if let Some(v) = cell.num() {
                    c.months.push(months[i - 1]);
                    c.fwd.push(v);
                }
            }
            if c.fwd.len() >= 6 {
                out.push(c);
            }
        }
        out
    })
    .await
    .unwrap_or_default();
    if rows.is_empty() {
        mutate("BOE", |b| b.pricing_note = tr("economy", "Bank of England OIS forward curve: sheet not found in the file."));
        changed();
        return;
    }
    let Some(bb) = get("BOE") else { return };
    let meets = bb.upcoming(10);
    if meets.is_empty() {
        return;
    }
    let dec: Vec<NaiveDate> = meets.iter().map(|m| m.decision).collect();
    let sonia = st().lock().sonia.clone();
    let sonia_on = |d: NaiveDate| -> f64 {
        let mut v = f64::NAN;
        for (dt, x) in &sonia {
            if *dt <= d && (d - *dt).num_days() <= 7 {
                v = *x;
            }
        }
        v
    };
    let solve = |row: &OisCurve| {
        let past = bb.meetings.iter().any(|m| m.decision > row.date && m.decision < dec[0]);
        solver::boe_meeting_rates(row, &dec, if past { f64::NAN } else { sonia_on(row.date) })
    };
    let last = rows.last().unwrap();
    let (r, r0) = solve(last);
    if !r0.is_finite() {
        return;
    }
    let no_sonia = !sonia_on(last.date).is_finite();
    st().lock().boe_no_sonia = no_sonia;
    let mut week_ago = f64::NAN;
    for row in rows.iter().rev() {
        if row.date <= last.date - Duration::days(7) {
            let (rw, w0) = solve(row);
            if let Some(v) = rw.first().filter(|v| v.is_finite()) {
                week_ago = (v - w0) * 100.0;
            }
            break;
        }
    }
    let hist: Vec<(NaiveDate, Vec<Odds>, Vec<f64>)> = rows.iter().map(|row| {
        let (rh, h0) = solve(row);
        (row.date, odds_from_path(h0, &rh), rh)
    }).collect();
    let last_date = last.date;
    mutate("BOE", |b| {
        apply_rates(b, &meets, r0, &r);
        b.priced_day = Some(last_date);
        b.implied_bp_week_ago = week_ago;
        b.history = hist
            .into_iter()
            .filter(|(_, o, _)| !o.is_empty())
            .map(|(d, o, l)| OddsSample { t: Utc.from_utc_datetime(&d.and_hms_opt(16, 30, 0).unwrap()), meetings: o.into_iter().take(b.path.len()).collect(), levels: l.into_iter().take(b.path.len()).collect() })
            .collect();
        b.history_source = "daily curves of the current month".into();
        b.pricing_source_en = "computed by Deepwater from the Bank of England's daily OIS (SONIA) instantaneous forward curve".into();
        b.pricing_source = trf("economy", "computed by Deepwater from the Bank of England's daily OIS (SONIA) instantaneous forward curve (Bank calculations from Bloomberg data; BoE terms: personal display), curve of %1", &[&last_date.format("%Y-%m-%d").to_string()]);
        b.pricing_note = if no_sonia { tr("economy", "SONIA (Bank of England IADB) did not answer: today's level is read from the curve, so a move priced for a meeting less than a month away can show as Hold.") } else { String::new() };
    });
    changed();
}

async fn load_boj_pricing() {
    let start = dw_news::util::add_months(Local::now().date_naive(), -1).format("%Y%m");
    let t = net::fetch(net::Request::get(format!("https://www.stat-search.boj.or.jp/api/v1/getDataCode?format=json&lang=en&db=FM01&code=STRDCLUCON&startDate={start}")).ttl(6 * 3600)).await;
    let o: J = serde_json::from_slice(&t.body).unwrap_or(J::Null);
    if t.ok() {
        if let Some(vals) = o["RESULTSET"][0]["VALUES"]["VALUES"].as_array() {
            if let Some(v) = vals.iter().rev().find_map(|v| v.as_f64()) {
                mutate("BOJ", |b| b.overnight = v);
            }
        }
    }
    if !get("BOJ").map(|b| b.overnight.is_finite()).unwrap_or(false) {
        mutate("BOJ", |b| b.pricing_note = tr("economy", "Bank of Japan TONA series did not answer."));
        changed();
        return;
    }
    let ix = net::fetch(net::Request::get("https://www.jpx.co.jp/english/markets/derivatives/settlement-price/index.html").ttl(3600)).await;
    static RX: OnceLock<Regex> = OnceLock::new();
    let rx = RX.get_or_init(|| Regex::new(r#"href="([^"]*rb_e(\d{8})\.csv)""#).unwrap());
    let ixt = ix.text();
    let Some(m) = rx.captures(&ixt).filter(|_| ix.ok()) else {
        mutate("BOJ", |b| b.pricing_note = tr("economy", "JPX settlement-price page did not answer."));
        changed();
        return;
    };
    let Ok(file_date) = NaiveDate::parse_from_str(&m[2], "%Y%m%d") else { return };
    let cr = net::fetch(net::Request::get(format!("https://www.jpx.co.jp{}", &m[1])).ttl(14 * 24 * 3600).timeout_ms(90_000)).await;
    if !cr.ok() {
        mutate("BOJ", |b| b.pricing_note = trf("economy", "JPX settlement file did not answer (%1).", &[&cr.describe()]));
        changed();
        return;
    }
    if !get("BOJ").map(|b| b.rate.is_finite()).unwrap_or(false) {
        tokio::spawn(async {
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            again("bojpricing");
        });
        return;
    }
    let t0 = Utc.from_utc_datetime(&file_date.and_hms_opt(6, 15, 0).unwrap()).timestamp();
    let mut contracts = vec![];
    let mut g = Gather::default();
    for line in String::from_utf8_lossy(&cr.body).lines() {
        if !line.contains("FUT_TOA3M_") {
            continue;
        }
        let f: Vec<&str> = line.split(',').collect();
        if f.len() < 6 {
            continue;
        }
        let name = f[1].to_string();
        let last = name.split('_').nth(2).and_then(|x| NaiveDate::parse_from_str(&format!("20{x}"), "%Y%m%d").ok());
        let cm = f[3];
        let (Some(last), Ok(px)) = (last, f[5].trim().parse::<f64>()) else { continue };
        if cm.len() != 6 {
            continue;
        }
        let start = imm(cm[..4].parse().unwrap_or(2000), cm[4..].parse().unwrap_or(1));
        contracts.push((name.clone(), RateContract { start, end: last + Duration::days(1), avg: f64::NAN }));
        g.daily.insert(name, vec![(t0, px)]);
    }
    if contracts.is_empty() {
        mutate("BOJ", |b| b.pricing_note = tr("economy", "No 3-month TONA futures in today's JPX file."));
        changed();
        return;
    }
    record_snapshots("odds-boj.json", t0, &mut g);
    let Some(bb) = get("BOJ") else { return };
    let meets = bb.upcoming(10);
    let eff: Vec<NaiveDate> = meets.iter().map(|m| m.decision + Duration::days(1)).collect();
    let (hint, split_at) = picture_hint(&bb, &meets);
    let shared = mutate("BOJ", |b| {
        compute_from_quotes(b, &eff, &meets, &contracts, &g, hint.as_ref());
        b.priced_day = Some(file_date);
        b.pricing_source_en = "computed by Deepwater from JPX/OSE 3-month TONA futures settlement prices and the BoJ's TONA".into();
        b.pricing_source = trf("economy", "computed by Deepwater from JPX/OSE 3-month TONA futures settlement prices of %1 (jpx.co.jp) and the BoJ's TONA", &[&file_date.format("%Y-%m-%d").to_string()]);
        let note = if b.priced { String::new() } else { tr("economy", "3-month TONA futures did not cover the next meeting.") };
        let (n, shared) = with_shared_contract_caveat(&note, b, &eff, &contracts, split_at);
        b.pricing_note = n;
        b.history_source = "daily settlements recorded by this app".into();
        shared
    });
    st().lock().split.insert("BOJ".into(), if shared == Some(true) { split_at } else { None });
    changed();
}

async fn load_snb_pricing() {
    for _ in 0..12 {
        if get("SNB").map(|b| b.rate.is_finite() && b.overnight.is_finite()).unwrap_or(false) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    }
    if !get("SNB").map(|b| b.rate.is_finite() && b.overnight.is_finite()).unwrap_or(false) {
        st().lock().started.remove("snbpricing");
        return;
    }
    fn parse(body: &[u8]) -> (HashMap<String, f64>, Option<NaiveDate>, Vec<String>) {
        let o: J = serde_json::from_slice(body).unwrap_or(J::Null);
        let mut px = HashMap::new();
        for r in o["dataRows"].as_array().into_iter().flatten() {
            let v = r["dSettle"].as_f64().unwrap_or(0.0);
            if v > 50.0 && r["contractType"].as_str() == Some("M") {
                px.insert(r["date"].as_str().unwrap_or("").to_string(), v);
            }
        }
        let td: Vec<String> = o["header"]["tradingDates"].as_array().into_iter().flatten().filter_map(|d| d.as_str().map(|s| s.chars().take(10).collect())).collect();
        let date = td.first().and_then(|d| NaiveDate::parse_from_str(d, "%d-%m-%Y").ok());
        (px, date, td)
    }
    let rep = net::fetch(net::Request::get("https://www.eurex.com/api/v1/overallstatistics/1410330?filtertype=overview").ttl(2 * 3600)).await;
    if !rep.ok() {
        mutate("SNB", |b| b.pricing_note = trf("economy", "Eurex statistics did not answer (%1).", &[&rep.describe()]));
        changed();
        return;
    }
    let (px, d, td) = parse(&rep.body);
    let Some(d) = d.filter(|_| !px.is_empty()) else {
        mutate("SNB", |b| b.pricing_note = tr("economy", "Eurex returned no 3M SARON settlements."));
        changed();
        return;
    };
    let mut days: BTreeMap<NaiveDate, HashMap<String, f64>> = BTreeMap::new();
    days.insert(d, px);
    compute_snb(&days);
    // back-fill the previous trading days (one request every 30 s, past days cached 30 days)
    for k in 1..td.len().min(23) {
        let Ok(pd) = NaiveDate::parse_from_str(&td[k], "%d-%m-%Y") else { continue };
        let h = net::fetch(net::Request::get(format!("https://www.eurex.com/api/v1/overallstatistics/1410330?busdate={}&filtertype=overview", pd.format("%Y%m%d"))).ttl(30 * 24 * 3600)).await;
        if !h.ok() {
            continue;
        }
        let (p2, _, _) = parse(&h.body);
        if !p2.is_empty() {
            days.insert(pd, p2);
            compute_snb(&days);
        }
    }
}
fn compute_snb(days: &BTreeMap<NaiveDate, HashMap<String, f64>>) {
    let Some(b) = get("SNB") else { return };
    if days.is_empty() || !b.overnight.is_finite() || !b.rate.is_finite() {
        return;
    }
    let mut keys: Vec<String> = days.values().flat_map(|d| d.keys().cloned()).collect();
    keys.sort();
    keys.dedup();
    let ymd8 = |s: &str| NaiveDate::parse_from_str(s, "%Y%m%d").ok();
    let mut contracts = vec![];
    for i in 0..keys.len() {
        let Some(s) = ymd8(&keys[i]) else { continue };
        let e = if i + 1 < keys.len() { ymd8(&keys[i + 1]).unwrap_or(s) } else {
            let n = dw_news::util::add_months(s, 3);
            imm(n.year(), n.month())
        };
        contracts.push((keys[i].clone(), RateContract { start: s, end: e, avg: f64::NAN }));
    }
    let mut g = Gather::default();
    for (d, px) in days {
        let t = Utc.from_utc_datetime(&d.and_hms_opt(16, 15, 0).unwrap()).timestamp();
        for (k, v) in px {
            g.daily.entry(k.clone()).or_default().push((t, *v));
        }
    }
    let meets = b.upcoming(10);
    let eff: Vec<NaiveDate> = meets.iter().map(|m| m.decision + Duration::days(1)).collect();
    let (hint, split_at) = picture_hint(&b, &meets);
    let last_day = *days.keys().last().unwrap();
    let shared = mutate("SNB", |b| {
        compute_from_quotes(b, &eff, &meets, &contracts, &g, hint.as_ref());
        b.priced_day = Some(last_day);
        b.pricing_source_en = "computed by Deepwater from Eurex 3M SARON futures (FSR3) daily settlement prices and the SNB's SARON".into();
        b.pricing_source = trf("economy", "computed by Deepwater from Eurex 3M SARON futures (FSR3) daily settlement prices of %1 (eurex.com, delayed public data) and the SNB's SARON", &[&last_day.format("%Y-%m-%d").to_string()]);
        let note = if b.priced { tr("economy", "Settlements come from bid/ask quotes on most days (few trades).") } else { tr("economy", "3M SARON futures did not cover the next meeting.") };
        let (n, shared) = with_shared_contract_caveat(&note, b, &eff, &contracts, split_at);
        b.pricing_note = n;
        b.history_source = "daily settlements".into();
        shared
    });
    st().lock().split.insert("SNB".into(), if shared == Some(true) { split_at } else { None });
    changed();
}

// ------------------------------------------------------------------------------------------------ RBA / RBNZ, pictures
const PICTURE_FRESH_SEC: i64 = 36 * 3600;
fn tables_file() -> std::path::PathBuf {
    paths::data("macro").join("fj-tables.json")
}
/// All eight banks' FinancialJuice tables of the last weeks (recorded by the Qt app's OCR; read here, never lost).
fn tables() -> (Map<String, J>, bool) {
    let (v, ok) = read_json(&tables_file());
    (v.as_object().cloned().unwrap_or_default(), ok)
}
fn picture_rx() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)^(RBA|RBNZ|Fed|FOMC|ECB|BoE|BoJ|BoC|SNB)\b.*Interest Rate Probabilit").unwrap())
}
fn is_picture(source: &str, text: &str, url: &str) -> bool {
    source == "FinancialJuice" && !url.is_empty() && picture_rx().is_match(text)
}
fn picture_bank(text: &str) -> String {
    let id = picture_rx().captures(text).map(|m| m[1].to_uppercase()).unwrap_or_default();
    if id == "FOMC" { "FED".into() } else { id }
}
fn is_weekly(source: &str, text: &str, url: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    source == "investingLive" && !url.is_empty() && R.get_or_init(|| Regex::new(r"(?i)^How have interest rate expectations changed").unwrap()).is_match(text)
}
fn when(o: &J) -> Option<DateTime<Utc>> {
    o["published"].as_str().and_then(dw_news::util::parse_iso)
}
fn te_rba_bp(te: &J, rate: f64) -> f64 {
    if te.get("next").is_none() {
        return te["bp"].as_f64().unwrap_or(f64::NAN);
    }
    let next: Vec<ratetables::Outcome> = te["next"].as_array().into_iter().flatten().map(|v| ratetables::Outcome { rate: v["rate"].as_f64().unwrap_or(f64::NAN), p: v["p"].as_f64().unwrap_or(f64::NAN) }).collect();
    ratetables::expected_bp(&next, rate)
}
/// What is known was published since the bank's last decision.
fn usable_since(o: &J, b: &Bank) -> bool {
    let today = Local::now().date_naive();
    let last = b.meetings.iter().filter(|m| m.decision < today).map(|m| m.decision).last();
    when(o).map(|t| last.map(|l| t.date_naive() >= l).unwrap_or(true)).unwrap_or(false)
}

/// The bank's FinancialJuice tables as a hint for these meetings; None when the newest is older than the last decision
/// or than five market days.
fn picture_hint(b: &Bank, meets: &[MeetingDate]) -> (Option<Hint>, Option<DateTime<Utc>>) {
    let (all, _) = tables();
    let pic = all.get(&b.id).cloned().unwrap_or(J::Null);
    let now = Utc::now();
    let Some(at) = when(&pic) else { return (None, None) };
    if !usable_since(&pic, b) || solver::market_seconds(at, now) > 5 * 24 * 3600 {
        return (None, None);
    }
    let mut list: Vec<J> = pic["older"].as_array().cloned().unwrap_or_default();
    list.push(pic.clone());
    let mut tabs: Vec<(i64, Vec<f64>)> = vec![];
    for o in &list {
        let Some(t) = when(o) else { continue };
        let by: HashMap<String, f64> = o["rows"].as_array().into_iter().flatten().map(|r| (r["month"].as_str().unwrap_or("").to_string(), r["move"].as_f64().unwrap_or(f64::NAN))).collect();
        tabs.push((t.timestamp(), meets.iter().map(|m| by.get(&m.decision.format("%Y-%m").to_string()).copied().unwrap_or(f64::NAN) / 100.0).collect()));
    }
    if tabs.is_empty() || !tabs.last().unwrap().1.first().map(|v| v.is_finite()).unwrap_or(false) {
        return (None, None);
    }
    tabs.sort_by(|a, b| a.0.cmp(&b.0));
    let hint: Hint = Box::new(move |t: i64| {
        let mut best = &tabs[0];
        for x in &tabs {
            if x.0 <= t {
                best = x;
            }
        }
        best.1.clone()
    });
    (Some(hint), Some(at))
}

/// The newest table read from the bank's FinancialJuice picture (UTC).
pub fn picture_at(id: &str) -> Option<DateTime<Utc>> {
    when(&tables().0.get(id).cloned().unwrap_or(J::Null))
}

/// What other sources price for the next meeting, beside the odds shown.
pub fn other_odds(id: &str) -> Vec<OtherOdds> {
    let mut out = vec![];
    let Some(b) = bank(id) else { return out };
    let Some(next) = b.next_meeting() else { return out };
    let now = Utc::now();
    let (all, _) = tables();
    let split = st().lock().split.get(&b.id).cloned().flatten();
    let add = |out: &mut Vec<OtherOdds>, source: &str, bp: f64, at: Option<DateTime<Utc>>, meeting: Option<NaiveDate>, used: bool| -> bool {
        if let (true, Some(at)) = (bp.is_finite(), at) {
            out.push(OtherOdds { source: source.into(), bp, at, meeting, fresh: solver::market_seconds(at, now) <= PICTURE_FRESH_SEC, used, level: f64::NAN });
            return true;
        }
        false
    };
    let pic = all.get(&b.id).cloned().unwrap_or(J::Null);
    if usable_since(&pic, &b) {
        let month = next.decision.format("%Y-%m").to_string();
        if let Some(r) = pic["rows"].as_array().into_iter().flatten().find(|r| r["month"].as_str() == Some(month.as_str())) {
            let own = b.pricing_source_en.starts_with("FinancialJuice");
            add(&mut out, "FinancialJuice", r["move"].as_f64().unwrap_or(f64::NAN), when(&pic), None, own || split.is_some());
        }
    }
    let te = all.get("TE").cloned().unwrap_or(J::Null);
    if usable_since(&te, &b) {
        let own = b.pricing_source_en.starts_with("Trading Economics");
        let o = &te["banks"][&b.id];
        let meeting = o["meeting"].as_str().and_then(dw_news::util::parse_date);
        let wired = if b.id == "RBA" { te_rba_bp(&te, b.rate) } else { f64::NAN };
        let added = add(&mut out, "Trading Economics", if wired.is_finite() { wired } else { o["bp"].as_f64().unwrap_or(f64::NAN) }, when(&te), meeting, own);
        if !wired.is_finite() && added {
            out.last_mut().unwrap().level = o["rate"].as_f64().unwrap_or(f64::NAN);
        }
    }
    let wk = all.get("weekly").cloned().unwrap_or(J::Null);
    if usable_since(&wk, &b) {
        add(&mut out, "investingLive", wk["banks"][&b.id]["nextBp"].as_f64().unwrap_or(f64::NAN), when(&wk), None, b.pricing_source_en.starts_with("investingLive"));
    }
    out
}

fn apply_fj_table(id: &str) {
    let (all, _) = tables();
    let Some(b) = get(id) else { return };
    if !b.rate.is_finite() {
        return;
    }
    let now = Utc::now();
    let pic = all.get(id).cloned().unwrap_or(J::Null);
    struct Single {
        at: DateTime<Utc>,
        bp: f64,
        en: String,
        shown: String,
    }
    let mut best: Option<Single> = None;
    let mut offer = |s: Single| {
        if s.bp.is_finite() && best.as_ref().map(|b| s.at > b.at).unwrap_or(true) {
            best = Some(s);
        }
    };
    let te = all.get("TE").cloned().unwrap_or(J::Null);
    if id == "RBA" && usable_since(&te, &b) {
        if let Some(at) = when(&te) {
            offer(Single { at, bp: te_rba_bp(&te, b.rate), en: "Trading Economics, Australia implied rates".into(),
                shown: trf("economy", "source: Trading Economics, page read on %1 (next meeting only)", &[&shown_time(&at)]) });
        }
    }
    let wk = all.get("weekly").cloned().unwrap_or(J::Null);
    if usable_since(&wk, &b) {
        let o = &wk["banks"][id];
        if let (Some(at), Some(bp)) = (when(&wk), o["nextBp"].as_f64()) {
            offer(Single { at, bp, en: "investingLive weekly article on rate expectations".into(),
                shown: trf("economy", "source: investingLive, weekly article of %1 (next meeting only)", &[&shown_time(&at)]) });
        }
    }
    let today = Local::now().date_naive();
    let mut meets = vec![];
    let mut r = vec![];
    let mut eff = f64::NAN;
    let mut published = None;
    if usable_since(&pic, &b) {
        published = when(&pic);
        eff = pic["effective"].as_f64().unwrap_or(f64::NAN);
        for ro in pic["rows"].as_array().into_iter().flatten() {
            let Some(month) = ro["month"].as_str().and_then(|m| dw_news::util::parse_date(&format!("{m}-01"))) else { continue };
            let md = b.meetings.iter().filter(|k| k.decision.year() == month.year() && k.decision.month() == month.month()).last().cloned();
            match md {
                Some(md) if md.decision < today => continue,
                Some(md) => {
                    meets.push(md);
                    r.push(eff + ro["total"].as_f64().unwrap_or(f64::NAN) / 100.0);
                }
                None => break,
            }
        }
    }
    let picture_used = !meets.is_empty()
        && published.map(|p| solver::market_seconds(p, now) <= PICTURE_FRESH_SEC || best.is_none() || best.as_ref().map(|x| p >= x.at).unwrap_or(true)).unwrap_or(false);
    let mut s = st().lock();
    let Some(bm) = s.banks.iter_mut().find(|x| x.id == id) else { return };
    if picture_used {
        let published = published.unwrap();
        bm.overnight = eff;
        apply_rates(bm, &meets, eff, &r);
        bm.priced_at = Some(published);
        bm.history.clear();
        bm.implied_bp_week_ago = f64::NAN;
        let first_month = meets[0].decision.format("%Y-%m").to_string();
        let mut hist: Vec<J> = pic["older"].as_array().cloned().unwrap_or_default();
        hist.push(pic.clone());
        for ho in &hist {
            let Some(t) = when(ho) else { continue };
            let e0 = ho["effective"].as_f64().unwrap_or(f64::NAN);
            let mut hr = vec![];
            let mut first = f64::NAN;
            for ro in ho["rows"].as_array().into_iter().flatten() {
                let m = ro["month"].as_str().unwrap_or("");
                if m < first_month.as_str() {
                    continue;
                }
                if m == first_month {
                    first = ro["move"].as_f64().unwrap_or(f64::NAN);
                }
                hr.push(e0 + ro["total"].as_f64().unwrap_or(f64::NAN) / 100.0);
            }
            if hr.is_empty() {
                continue;
            }
            let n = bm.path.len();
            bm.history.push(OddsSample { t, meetings: odds_from_path(e0, &hr).into_iter().take(n).collect(), levels: hr.iter().copied().take(n).collect() });
            if t.date_naive() <= published.date_naive() - Duration::days(7) && first.is_finite() {
                bm.implied_bp_week_ago = first;
            }
        }
        bm.history_source = "one table per published picture".into();
        bm.pricing_source_en = "FinancialJuice probability pictures, read by Deepwater (OCR, validated)".into();
        bm.pricing_source = trf("economy", "source: FinancialJuice picture of %1, OCR by Deepwater (validated)", &[&shown_time(&published)]);
        bm.pricing_note.clear();
        bm.priced_day = None;
        return;
    }
    if let Some(best) = best {
        let up = bm.upcoming(1);
        if !up.is_empty() {
            bm.overnight = bm.rate;
            let rate = bm.rate;
            apply_rates(bm, &up, rate, &[rate + best.bp / 100.0]);
            bm.priced_at = Some(best.at);
            bm.history.clear();
            bm.implied_bp_week_ago = f64::NAN;
            bm.history_source.clear();
            bm.pricing_source_en = best.en;
            bm.pricing_source = best.shown;
            bm.pricing_note = tr("economy", "No FinancialJuice picture less than 36 hours old.");
            bm.priced_day = None;
            return;
        }
    }
    if !pic.is_null() && !usable_since(&pic, bm) {
        bm.priced = false;
        bm.path.clear();
        if let Some(t) = when(&pic) {
            bm.pricing_note = trf("economy", "The last FinancialJuice table (%1) is older than the last decision.", &[&shown_time(&t)]);
        }
    }
}

async fn load_fj_pricing() {
    let now = Utc::now();
    let items = tokio::task::spawn_blocking(move || dw_news::wire::between(now - Duration::days(10), now + Duration::seconds(60))).await.unwrap_or_default();
    let (all, _) = tables();
    for id in ["RBA", "RBNZ"] {
        apply_fj_table(id);
        let mut mine: Vec<&dw_news::wire::Item> = items.iter().filter(|it| is_picture(&it.source, &it.text, &it.url) && picture_bank(&it.text) == id && it.time > now - Duration::days(7)).collect();
        mine.sort_by(|a, b| b.time.cmp(&a.time));
        let have = when(&all.get(id).cloned().unwrap_or(J::Null)).is_some();
        let Some(b) = get(id) else { continue };
        if !b.priced && !have {
            let note = match mine.first() {
                None => Some(trf("economy", "No FinancialJuice \"%1 Interest Rate Probabilities\" picture on the wire in the last 7 days (ASX and the RBA/RBNZ sites forbid programs).", &[&b.shown_code()])),
                // without OCR (other than Apple platforms) the picture is rejected without being downloaded
                Some(p) if !crate::ocr::AVAILABLE => Some(trf("economy", "Latest FinancialJuice picture (%1) rejected: %2.", &[&shown_time(&p.time), &tr("economy", "the picture is not a table")])),
                Some(p) if !st().lock().pictures.contains_key(&p.id) => Some(trf("economy", "Reading the FinancialJuice picture of %1…", &[&shown_time(&p.time)])),
                _ => None,
            };
            if let Some(note) = note {
                mutate(id, |b| b.pricing_note = note);
            }
        }
        if crate::ocr::AVAILABLE {
            let mine: Vec<dw_news::wire::Item> = mine.into_iter().cloned().collect();
            let id = id.to_string();
            tokio::spawn(async move { read_pictures(&id, &mine).await });
        }
    }
    changed();
    // the six other banks' pictures, behind everything else and one at a time: their host also carries the wire
    if crate::ocr::AVAILABLE {
        let start = {
            let mut s = st().lock();
            for id in ["FED", "ECB", "BOE", "BOJ", "BOC", "SNB"] {
                if !s.picture_queue.iter().any(|x| x == id) {
                    s.picture_queue.push(id.into());
                }
            }
            !std::mem::replace(&mut s.picture_timer, true)
        };
        if start {
            tokio::spawn(async {
                let mut wait = 60u64;
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
                    match next_picture().await {
                        true => wait = 4 * 60,
                        false => break,
                    }
                }
                st().lock().picture_timer = false;
            });
        }
    }
    // the weekly article (all eight banks), one reading per article
    if let Some(week) = items.iter().filter(|it| is_weekly(&it.source, &it.text, &it.url)).max_by_key(|it| it.time) {
        load_weekly_article(&week.url, week.time).await;
    }
    load_trading_economics().await;
}

/// The next of the six other banks' pictures (one every four minutes); false when the queue is done.
async fn next_picture() -> bool {
    let now = Utc::now();
    let items = tokio::task::spawn_blocking(move || dw_news::wire::between(now - Duration::days(4), now + Duration::seconds(60))).await.unwrap_or_default();
    loop {
        let Some(id) = ({
            let mut s = st().lock();
            if s.picture_queue.is_empty() { None } else { Some(s.picture_queue.remove(0)) }
        }) else {
            return false;
        };
        let Some(newest) = items.iter().filter(|it| is_picture(&it.source, &it.text, &it.url) && picture_bank(&it.text) == id).max_by_key(|it| it.time) else { continue };
        if picture_at(&id).map(|have| newest.time <= have).unwrap_or(false) {
            continue;
        }
        let t = st().lock().pictures.get(&newest.id).copied().unwrap_or_default();
        if t.busy || t.done || (t.tries > 0 && Utc::now().timestamp_millis() - t.last < 20 * 60 * 1000) {
            continue;
        }
        read_pictures(&id, std::slice::from_ref(newest)).await;
        return true;
    }
}

/// The newest picture not yet read; an older one only while it is newer than the table in hand.
async fn read_pictures(id: &str, items: &[dw_news::wire::Item]) {
    loop {
        let have = picture_at(id);
        let now_ms = Utc::now().timestamp_millis();
        let mut pick = None;
        {
            let mut s = st().lock();
            for it in items.iter().take(4) {
                if have.map(|h| it.time <= h).unwrap_or(false) {
                    return;
                }
                let t = s.pictures.entry(it.id.clone()).or_default();
                if t.busy {
                    return;
                }
                if t.done {
                    continue;
                }
                if t.tries > 0 && now_ms - t.last < 20 * 60 * 1000 {
                    continue; // asked again in 20 min; meanwhile the one before it
                }
                t.busy = true;
                t.last = now_ms;
                t.tries += 1;
                pick = Some((it.clone(), t.tries > 1));
                break;
            }
        }
        let Some((it, retry)) = pick else { return };
        read_picture(id, &it, retry).await;
    }
}

/// One picture: downloaded (its address holds the item's number; the item's page names it otherwise), read by OCR,
/// validated, and kept in fj-tables.json (the newest valid table per bank, older ones one a day for 45 entries).
async fn read_picture(id: &str, it: &dw_news::wire::Item, retry: bool) {
    let failed = |why: String, last: bool| {
        {
            let mut s = st().lock();
            let t = s.pictures.entry(it.id.clone()).or_default();
            t.busy = false;
            if last || t.tries >= 4 {
                t.done = true;
            }
        }
        log::warn!("[macro] {id} picture of {} not read: {why}", dw_news::util::iso(&it.time));
        mutate(id, |b| {
            if !b.priced {
                b.pricing_note = trf("economy", "Latest FinancialJuice picture (%1) rejected: %2.", &[&shown_time(&it.time), &why]);
            }
        });
        changed();
    };
    // the picture's bytes: its address first (not for RBA / RBNZ, whose odds wait for it: their page always names the
    // right picture), the item's page (og:image) when that fails
    static NUM: OnceLock<Regex> = OnceLock::new();
    let num = NUM.get_or_init(|| Regex::new(r"/News/(\d+)/").unwrap()).captures(&it.url).map(|m| m[1].to_string());
    let mut picture: Option<std::sync::Arc<Vec<u8>>> = None;
    if let (false, Some(n)) = (id == "RBA" || id == "RBNZ", num) {
        let r = net::fetch(net::Request::get(format!("https://www.financialjuice.com/images/{n}.png")).ttl(30 * 24 * 3600)).await;
        if r.ok() && (r.body.starts_with(b"\x89PNG") || r.body.starts_with(b"\xff\xd8")) {
            picture = Some(r.body);
        }
    }
    if picture.is_none() {
        let page = net::fetch(net::Request::get(&it.url).ttl(if retry { 600 } else { 30 * 24 * 3600 })).await;
        if !page.ok() {
            return failed(tr("economy", "its page did not answer"), false);
        }
        let html = String::from_utf8_lossy(&page.body);
        static OG1: OnceLock<Regex> = OnceLock::new();
        static OG2: OnceLock<Regex> = OnceLock::new();
        let m = OG1.get_or_init(|| Regex::new(r#"property="og:image"\s+content="([^"]+)""#).unwrap()).captures(&html)
            .or_else(|| OG2.get_or_init(|| Regex::new(r#"content="([^"]+)"\s+property="og:image""#).unwrap()).captures(&html));
        let Some(m) = m else { return failed(tr("economy", "its page shows no picture yet"), false) };
        let im = net::fetch(net::Request::get(&m[1]).ttl(30 * 24 * 3600)).await;
        if !im.ok() {
            return failed(tr("economy", "the picture did not load"), false);
        }
        picture = Some(im.body);
    }
    let bank_id = id.to_string();
    let bytes = picture.unwrap_or_default();
    let t = tokio::task::spawn_blocking(move || ratetables::read_picture(&crate::ocr::recognize_kept(bytes.as_slice()), &bank_id, f64::NAN)).await;
    let Ok(t) = t else { return failed(tr("economy", "the picture is not a table"), false) };
    let rate = get(id).map(|b| b.rate).unwrap_or(f64::NAN);
    let off = t.ok() && rate.is_finite() && (t.effective - rate).abs() > 0.35;
    if !t.ok() || off {
        let why = if off || t.fault == ratetables::Fault::Inconsistent {
            tr("economy", "the recognised table did not validate (moves do not add up to the totals or rates are inconsistent)")
        } else if t.fault == ratetables::Fault::OtherBank {
            tr("economy", "the picture is another bank's table")
        } else {
            tr("economy", "the picture is not a table")
        };
        return failed(why, false);
    }
    {
        let mut s = st().lock();
        let tr = s.pictures.entry(it.id.clone()).or_default();
        tr.busy = false;
        tr.done = true;
    }
    let (mut all, ok) = tables();
    if !ok {
        return; // the file can't be read: never overwrite it
    }
    let prev = all.get(id).cloned().unwrap_or(J::Null);
    if when(&prev).map(|p| p >= it.time).unwrap_or(false) {
        return; // keep the newest valid table
    }
    let rows: Vec<J> = t.rows.iter().map(|r| json!({"month": r.month.format("%Y-%m").to_string(), "implied": r.implied, "move": r.mv, "total": r.total})).collect();
    let mut older: Vec<J> = prev["older"].as_array().cloned().unwrap_or_default();
    if let Some(pw) = when(&prev) {
        let mut p = prev.as_object().cloned().unwrap_or_default();
        p.remove("older");
        p.remove("url");
        if older.last().and_then(when).map(|l| l.date_naive() == pw.date_naive()).unwrap_or(false) {
            older.pop(); // one a day
        }
        older.push(J::Object(p));
    }
    while older.len() > 45 {
        older.remove(0);
    }
    all.insert(id.into(), json!({"published": dw_news::util::iso(&it.time), "url": it.url, "effective": t.effective, "rows": rows, "older": older}));
    write_json(&tables_file(), &J::Object(all));
    if id == "RBA" || id == "RBNZ" {
        apply_fj_table(id);
    } else {
        // how it shares a 3-month contract between two meetings: the odds are computed again, from the cache
        match id {
            "ECB" => again("ecbpricing"),
            "BOC" => again("bocpricing"),
            "BOJ" => again("bojpricing"),
            "SNB" => again("snbpricing"),
            _ => {}
        }
    }
    changed();
}

async fn load_weekly_article(url: &str, published: DateTime<Utc>) {
    let (all, ok) = tables();
    let have = when(&all.get("weekly").cloned().unwrap_or(J::Null));
    {
        let mut s = st().lock();
        if !ok || have.map(|h| h >= published).unwrap_or(false) || s.weekly_tried.get(url).copied().unwrap_or(0) >= 3 {
            return;
        }
        *s.weekly_tried.entry(url.into()).or_default() += 1;
    }
    let rep = net::fetch(net::Request::get(url).ttl(30 * 24 * 3600).timeout_ms(30_000)).await;
    let banks = if rep.ok() { ratetables::read_weekly(&rep.body) } else { HashMap::new() };
    if banks.is_empty() {
        log::warn!("[macro] weekly rate expectations not read: {}", if rep.ok() { "no figures in the article".to_string() } else { rep.describe() });
        return;
    }
    let (mut all, ok) = tables();
    if !ok {
        return;
    }
    let o: Map<String, J> = banks
        .iter()
        .map(|(k, w)| (k.clone(), json!({"nextBp": w.next_bp, "chance": w.chance, "what": w.what, "yearEndBp": w.year_end_bp, "nextYearBp": if w.next_year_bp.is_finite() { json!(w.next_year_bp) } else { J::Null }})))
        .collect();
    all.insert("weekly".into(), json!({"published": dw_news::util::iso(&published), "url": url, "banks": o}));
    write_json(&tables_file(), &J::Object(all));
    apply_fj_table("RBA");
    apply_fj_table("RBNZ");
    changed();
}

async fn load_trading_economics() {
    let today = Local::now().date_naive();
    {
        let mut s = st().lock();
        if sources::is_disabled("tradingeconomics") || s.te_refused == Some(today) {
            return;
        }
        let now = Utc::now().timestamp_millis();
        if s.te_asked != 0 && now - s.te_asked < 2 * 3600 * 1000 {
            return;
        }
        s.te_asked = now;
    }
    let rep = net::fetch(net::Request::get("https://tradingeconomics.com/australia/implied-rates").ttl(2 * 3600).timeout_ms(30_000)).await;
    if !rep.ok() {
        if matches!(rep.status, 401 | 403 | 429) {
            st().lock().te_refused = Some(today);
        }
        return;
    }
    let page = ratetables::read_trading_economics(&rep.body);
    if page.next.is_empty() && page.banks.is_empty() {
        log::warn!("[macro] Trading Economics: no table on the page");
        return;
    }
    let (mut all, ok) = tables();
    if !ok {
        return;
    }
    let banks: Map<String, J> = page
        .banks
        .iter()
        .map(|(k, i)| (k.clone(), json!({"current": i.current, "rate": i.rate, "bp": i.bp, "meeting": i.meeting.map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default()})))
        .collect();
    let next: Vec<J> = page.next.iter().map(|o| json!({"rate": o.rate, "p": o.p})).collect();
    all.insert("TE".into(), json!({"published": dw_news::util::iso(&rep.fetched.unwrap_or_else(Utc::now)), "banks": banks, "next": next}));
    write_json(&tables_file(), &J::Object(all));
    apply_fj_table("RBA");
    changed();
}

// ------------------------------------------------------------------------------------------------ decisions
/// Decisions from the rate history where no statement is parsed (all but the Fed and the BoE once theirs are read).
fn derive(s: &mut State, id: &str) {
    let h = s.rate_hist.get(id).cloned().unwrap_or_default();
    let Some(b) = s.banks.iter_mut().find(|b| b.id == id) else { return };
    if (b.id == "FED" || b.id == "BOE") && !b.decisions.is_empty() {
        return;
    }
    if h.is_empty() {
        return;
    }
    let today = Local::now().date_naive();
    let mut out = vec![];
    for m in b.meetings.iter().rev() {
        if out.len() >= 2 {
            break;
        }
        let d = m.decision;
        if d >= today {
            continue;
        }
        let before = h.iter().filter(|(dt, _)| *dt < d).map(|x| x.1).last();
        let after = h.iter().filter(|(dt, _)| *dt > d && *dt <= d + Duration::days(8)).map(|x| x.1).last();
        let (Some(before), Some(after)) = (before, after) else { continue };
        let mut dc = Decision { date: Some(d), inferred: true, url: b.official_url.clone(), ..Default::default() };
        for en in [false, true] {
            let mut t = move_text(after - before, after, b.id == "ECB", en);
            if b.id == "ECB" && (after - before).abs() > 1e-9 {
                let tpl = if after > before { "Raised the three key rates by %1bp — deposit facility %2" } else { "Cut the three key rates by %1bp — deposit facility %2" };
                t = dw_core::i18n::fill(&txe(tpl, en), &[&(((after - before).abs() * 100.0).round() as i64).to_string(), &pct2(after)]);
            }
            if en { dc.text_en = t } else { dc.text = t }
        }
        out.push(dc);
    }
    if !out.is_empty() {
        b.decisions = out;
    }
}

async fn load_decisions() {
    let fed = async {
        let rep = net::fetch(net::Request::get("https://www.federalreserve.gov/feeds/press_monetary.xml").ttl(3 * 3600)).await;
        if !rep.ok() {
            return;
        }
        let x = rep.text();
        static RI: OnceLock<Regex> = OnceLock::new();
        static RL: OnceLock<Regex> = OnceLock::new();
        let ri = RI.get_or_init(|| Regex::new(r"(?s)<item>(.*?)</item>").unwrap());
        let rl = RL.get_or_init(|| Regex::new(r"<link>(?:<!\[CDATA\[)?([^<\]]+)").unwrap());
        let links: Vec<String> = ri.captures_iter(&x).filter(|m| m[1].contains("FOMC statement")).filter_map(|m| rl.captures(&m[1]).map(|l| l[1].trim().to_string())).take(2).collect();
        let mut results: BTreeMap<NaiveDate, Decision> = BTreeMap::new();
        for link in links {
            let sr = net::fetch(net::Request::get(link.clone()).ttl(7 * 24 * 3600)).await;
            if !sr.ok() {
                continue;
            }
            let t = plain_text(&sr.body);
            let mut d = Decision { url: link, ..Default::default() };
            static MD: OnceLock<Regex> = OnceLock::new();
            static MV: OnceLock<Regex> = OnceLock::new();
            static VC: OnceLock<Regex> = OnceLock::new();
            static VA: OnceLock<Regex> = OnceLock::new();
            if let Some(m) = MD.get_or_init(|| Regex::new(r"(January|February|March|April|May|June|July|August|September|October|November|December) (\d{1,2}), (\d{4}) Federal Reserve issues FOMC statement").unwrap()).captures(&t) {
                d.date = NaiveDate::parse_from_str(&format!("{} {} {}", &m[1], &m[2], &m[3]), "%B %d %Y").ok();
            }
            if let Some(m) = MV.get_or_init(|| Regex::new(r"decided to (maintain|raise|lower) the target range for the federal funds rate(?: by ([\d/]+) percentage point)? (?:at|to) ([\d\-/]+) to ([\d\-/]+) percent").unwrap()).captures(&t) {
                let range = format!("{:.2}–{:.2}%", parse_frac(&m[3]), parse_frac(&m[4]));
                for en in [false, true] {
                    let bp = (parse_frac(m.get(2).map(|x| x.as_str()).unwrap_or("0")) * 100.0).round() as i64;
                    let s = match &m[1] {
                        "maintain" => dw_core::i18n::fill(&txe("Held the target range at %1", en), &[&range]),
                        "raise" => dw_core::i18n::fill(&txe("Raised the target range by %1bp to %2", en), &[&bp.to_string(), &range]),
                        _ => dw_core::i18n::fill(&txe("Cut the target range by %1bp to %2", en), &[&bp.to_string(), &range]),
                    };
                    if en { d.text_en = s } else { d.text = s }
                }
            }
            if let Some(m) = VC.get_or_init(|| Regex::new(r"by an? (\d+)\s*[–-]\s*(\d+) vote").unwrap()).captures(&t) {
                d.vote = format!("{}–{}", &m[1], &m[2]);
                d.unanimous = &m[2] == "0";
            }
            if let Some(m) = VA.get_or_init(|| Regex::new(r"Voting against (?:the|this) (?:monetary policy )?action (?:were|was) (.+?)(?: For media inquiries| Implementation Note|$)").unwrap()).captures(&t) {
                let names: Vec<String> = solver::fomc_dissenters(&m[1])
                    .into_iter()
                    .map(|(n, bp)| {
                        let dir = match bp {
                            None => String::new(),
                            Some(b) if b > 0 => trf("economy", "+%1bp hike", &[&b.to_string()]),
                            Some(b) if b < 0 => trf("economy", "-%1bp cut", &[&(-b).to_string()]),
                            _ => tr("economy", "hold"),
                        };
                        if dir.is_empty() { n } else { format!("{n} ({dir})") }
                    })
                    .collect();
                d.dissent = names.join(", ");
                if d.vote.is_empty() && !names.is_empty() {
                    d.vote = trf("economy", "%1 against", &[&names.len().to_string()]);
                }
            } else if d.vote.is_empty() && t.contains("Voting for the monetary policy action were") {
                d.unanimous = true;
            }
            if d.vote.is_empty() && d.unanimous {
                d.vote = tr("economy", "Unanimous");
            }
            if let (Some(date), false) = (d.date, d.text.is_empty()) {
                results.insert(date, d);
            }
        }
        if !results.is_empty() {
            mutate("FED", |b| b.decisions = results.into_values().rev().collect());
            changed();
        }
    };
    let boe = async {
        let rep = net::fetch(net::Request::get("https://www.bankofengland.co.uk/rss/news").ttl(3 * 3600)).await;
        if !rep.ok() {
            return;
        }
        let x = rep.text();
        static RI: OnceLock<Regex> = OnceLock::new();
        static RL: OnceLock<Regex> = OnceLock::new();
        let ri = RI.get_or_init(|| Regex::new(r"(?s)<item>(.*?)</item>").unwrap());
        let rl = RL.get_or_init(|| Regex::new(r"<link>([^<]+)</link>").unwrap());
        let mut links: Vec<String> = vec![];
        for m in ri.captures_iter(&x) {
            if links.len() >= 3 {
                break;
            }
            if !m[1].contains("Monetary Policy Summary") {
                continue;
            }
            if let Some(l) = rl.captures(&m[1]) {
                let l = l[1].trim().to_string();
                if l.contains("monetary-policy-summary-and-minutes") && !links.contains(&l) {
                    links.push(l);
                }
            }
        }
        let mut results: BTreeMap<NaiveDate, Decision> = BTreeMap::new();
        for link in links {
            let sr = net::fetch(net::Request::get(link.clone()).ttl(7 * 24 * 3600)).await;
            if !sr.ok() {
                continue;
            }
            let t = plain_text(&sr.body);
            let mut d = Decision { url: link, ..Default::default() };
            static MP: OnceLock<Regex> = OnceLock::new();
            static MV: OnceLock<Regex> = OnceLock::new();
            static RD: OnceLock<Regex> = OnceLock::new();
            if let Some(m) = MP.get_or_init(|| Regex::new(r"Published on (\d{1,2} \w+ \d{4})").unwrap()).captures(&t) {
                d.date = NaiveDate::parse_from_str(&m[1], "%d %B %Y").ok();
            }
            if let Some(m) = MV.get_or_init(|| Regex::new(r"voted (unanimously|by a majority of (\d+)\s*[–-]\s*(\d+)) to (increase|reduce|maintain) Bank Rate(?: by ([\d.]+) percentage points?)?,? (?:to|at) ([\d.]+)%").unwrap()).captures(&t) {
                let lvl: f64 = m[6].parse().unwrap_or(f64::NAN);
                let bp = (m.get(5).map(|x| x.as_str().parse::<f64>().unwrap_or(0.0)).unwrap_or(0.0) * 100.0).round() as i64;
                for en in [false, true] {
                    let s = match &m[4] {
                        "maintain" => dw_core::i18n::fill(&txe("Held Bank Rate at %1", en), &[&pct2(lvl)]),
                        "increase" => dw_core::i18n::fill(&txe("Raised Bank Rate by %1bp to %2", en), &[&bp.to_string(), &pct2(lvl)]),
                        _ => dw_core::i18n::fill(&txe("Cut Bank Rate by %1bp to %2", en), &[&bp.to_string(), &pct2(lvl)]),
                    };
                    if en { d.text_en = s } else { d.text = s }
                }
                if &m[1] == "unanimously" {
                    d.vote = "9–0".into();
                    d.unanimous = true;
                } else {
                    d.vote = format!("{}–{}", &m[2], &m[3]);
                }
            }
            let rd = RD.get_or_init(|| Regex::new(r"(?:([A-Z][\w.' ]+?)|\w+ members \(([^)]+)\)) voted against (?:the|this) proposition, preferring to (increase|reduce|maintain) Bank Rate(?: by ([\d.]+) percentage points?)?").unwrap());
            let mut dis = vec![];
            for m in rd.captures_iter(&t) {
                let who = m.get(2).or(m.get(1)).map(|x| x.as_str()).unwrap_or("");
                let who = who.rsplit(". ").next().unwrap_or(who).trim().to_string();
                let bp = (m.get(4).map(|x| x.as_str().parse::<f64>().unwrap_or(0.0)).unwrap_or(0.0) * 100.0).round() as i64;
                let dir = match &m[3] {
                    "increase" => trf("economy", "+%1bp hike", &[&bp.to_string()]),
                    "reduce" => trf("economy", "-%1bp cut", &[&bp.to_string()]),
                    _ => tr("economy", "hold"),
                };
                static SP: OnceLock<Regex> = OnceLock::new();
                for n in SP.get_or_init(|| Regex::new(r",\s*|\s+and\s+").unwrap()).split(&who).filter(|n| !n.trim().is_empty()) {
                    dis.push(format!("{} ({dir})", n.trim()));
                }
            }
            d.dissent = dis.join(", ");
            if let (Some(date), false) = (d.date, d.text.is_empty()) {
                results.insert(date, d);
            }
        }
        if !results.is_empty() {
            mutate("BOE", |b| b.decisions = results.into_values().rev().collect());
            changed();
        }
    };
    tokio::join!(fed, boe);
}

async fn probe_polymarket() {
    let rep = net::fetch(net::Request::get("https://gamma-api.polymarket.com/events?limit=1&tag_slug=fed").ttl(3600).stale_on_error(false).timeout_ms(15_000)).await;
    {
        let mut s = st().lock();
        s.poly_ok = rep.ok();
        s.poly_status = if rep.ok() {
            tr("economy", "Polymarket answers, but its markets are not wired in this build.")
        } else {
            let e = if rep.describe().is_empty() { tr("economy", "no answer") } else { rep.describe() };
            trf("economy", "Polymarket is unreachable from this network (%1). The connection is not forced; odds above are computed from futures.", &[&e])
        };
    }
    changed();
    if rep.ok() || rep.status != 0 {
        return;
    }
    // no answer at all: the certificate the address shows tells a network that blocks the site (in France the ANJ's
    // block page, *.anj.fr) from Polymarket's failing; read from the handshake, which is then refused (nothing is sent)
    if let Some(who) = tokio::time::timeout(std::time::Duration::from_secs(15), foreign_certificate("gamma-api.polymarket.com")).await.ok().flatten() {
        st().lock().poly_status = trf("economy", "Polymarket is blocked on this network: its address answers with the certificate of %1 (a block page, as the ANJ's in France). The connection is not forced; odds above are computed from futures.", &[&who]);
        changed();
    }
}

/// The (last) name of the certificate `host`:443 shows when it is not valid for `host` (None when it is, or on no answer).
async fn foreign_certificate(host: &str) -> Option<String> {
    use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
    use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
    #[derive(Debug)]
    struct Peek(std::sync::Arc<Mutex<Option<Vec<u8>>>>, std::sync::Arc<rustls::crypto::CryptoProvider>);
    impl ServerCertVerifier for Peek {
        fn verify_server_cert(&self, ee: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: &ServerName<'_>, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
            *self.0.lock() = Some(ee.to_vec());
            Err(rustls::Error::General("certificate read, handshake refused".into()))
        }
        fn verify_tls12_signature(&self, _: &[u8], _: &CertificateDer<'_>, _: &rustls::DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
            Err(rustls::Error::General("refused".into()))
        }
        fn verify_tls13_signature(&self, _: &[u8], _: &CertificateDer<'_>, _: &rustls::DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
            Err(rustls::Error::General("refused".into()))
        }
        fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
            self.1.signature_verification_algorithms.supported_schemes()
        }
    }
    let provider = std::sync::Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let seen = std::sync::Arc::new(Mutex::new(None));
    let cfg = rustls::ClientConfig::builder_with_provider(provider.clone()).with_safe_default_protocol_versions().ok()?
        .dangerous().with_custom_certificate_verifier(std::sync::Arc::new(Peek(seen.clone(), provider))).with_no_client_auth();
    let tcp = tokio::net::TcpStream::connect((host, 443)).await.ok()?;
    let name = ServerName::try_from(host.to_string()).ok()?;
    let _ = tokio_rustls::TlsConnector::from(std::sync::Arc::new(cfg)).connect(name.clone(), tcp).await;
    let der = seen.lock().take()?;
    let der = CertificateDer::from(der);
    let cert = webpki::EndEntityCert::try_from(&der).ok()?;
    if cert.verify_is_valid_for_subject_name(&name).is_ok() {
        return None;
    }
    // the name Qt shows: QMultiMap::values lists the last inserted first
    let first = cert.valid_dns_names().last().map(|s| s.to_string());
    first
}

// ------------------------------------------------------------------------------------------------ views
/// A bank with what pages compute from it (next meeting, action, bias, other odds), texts in the interface language.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BankView {
    #[serde(flatten)]
    pub bank: Bank,
    pub shown_code: String,
    pub shown_name: String,
    pub shown_committee: String,
    pub shown_committee_note: String,
    pub next_meeting: Option<MeetingDate>,
    pub days_to_next: i64,
    pub upcoming: Vec<MeetingDate>,
    pub next_odds: Odds,
    /// "Cut" / "Hold" / "Hike" (English key), "" when not priced.
    pub action: String,
    /// "HAWKISH" / "DOVISH" / "NEUTRAL" (English key), "" when not priced.
    pub bias: String,
    pub bias_pct: i32,
    pub other_odds: Vec<OtherOdds>,
    pub picture_at: Option<DateTime<Utc>>,
}
pub fn view(b: &Bank) -> BankView {
    let (bias, pct) = b.bias();
    BankView {
        shown_code: b.shown_code(),
        shown_name: tr("economy", &b.name),
        shown_committee: tr("economy", &b.committee),
        shown_committee_note: tr("economy", &b.committee_note),
        next_meeting: b.next_meeting(),
        days_to_next: b.days_to_next(),
        upcoming: b.upcoming(10),
        next_odds: b.next_odds(),
        action: b.action().into(),
        bias: bias.into(),
        bias_pct: pct,
        other_odds: other_odds(&b.id),
        picture_at: picture_at(&b.id),
        bank: Bank { pricing_note: if b.pricing_note == "Reading what the market prices…" { tr("economy", &b.pricing_note) } else { b.pricing_note.clone() }, ..b.clone() },
    }
}
