//! CFTC Commitments of Traders, futures only, from the CFTC's public Socrata API (publicreporting.cftc.gov), port of
//! the Qt app's src/positioning/Cot + CotPace:
//!   Legacy report            dataset 6dca-aqww  (Commercials / Large Speculators / Small Traders)
//!   Traders in Financial Fut dataset gpe5-46if  (Dealer / Asset Manager / Leveraged Funds / Other) — currencies, indices
//!   Disaggregated            dataset 72hh-3qpy  (Producer / Swap Dealers / Managed Money / Other)  — commodities
//! One request per dataset and market, about five years of weekly rows, cached 6 hours (the report is weekly: Tuesday
//! positions, published Friday 15:30 ET), except while a published report is missing from the copy in hand: then it is
//! asked again at once, then every 10 minutes ([`pace`]).
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use dw_core::net;
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, OnceLock};

/// How old a COT answer may be before it is asked again (CotPace.h). Pure arithmetic.
///
/// The CFTC publishes on Friday at 15:30 New York time the positions of that week's Tuesday; after a bank holiday it is
/// a following day at the same hour. The report in hand being the one expected: 6 hours; that report missing: 10
/// minutes during the three hours after 15:30 on a weekday, an hour the rest of the time.
pub mod pace {
    use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveTime, TimeZone, Utc};
    use chrono_tz::America::New_York;
    pub const UP_TO_DATE_SEC: i64 = 6 * 3600;
    pub const IN_WINDOW_SEC: i64 = 10 * 60;
    pub const MISSING_SEC: i64 = 3600;

    /// The Tuesday of the last report that should be out at `now` (one minute after 15:30 on Friday, New York).
    pub fn expected_report(now: DateTime<Utc>) -> NaiveDate {
        let ny = now.with_timezone(&New_York);
        let d = ny.date_naive();
        let dow = d.weekday().number_from_monday() as i64; // 1 = Monday
        let mut friday = d - Duration::days((dow - 5 + 7) % 7);
        if friday == d && ny.time() < NaiveTime::from_hms_opt(15, 31, 0).unwrap() {
            friday -= Duration::days(7);
        }
        friday - Duration::days(3)
    }
    /// True when `last` (date of the newest report in hand) is the expected one (a holiday moves the as-of day to Monday).
    pub fn up_to_date(last: Option<NaiveDate>, now: DateTime<Utc>) -> bool {
        last.map(|l| l >= expected_report(now) - Duration::days(1)).unwrap_or(false)
    }
    pub fn max_age_sec(last: Option<NaiveDate>, now: DateTime<Utc>) -> i64 {
        if last.is_none() || up_to_date(last, now) {
            return UP_TO_DATE_SEC;
        }
        let ny = now.with_timezone(&New_York);
        if ny.date_naive().weekday().number_from_monday() > 5 {
            return MISSING_SEC;
        }
        let Some(start) = New_York.from_local_datetime(&ny.date_naive().and_hms_opt(15, 31, 0).unwrap()).single() else { return MISSING_SEC };
        let since = (ny - start).num_seconds();
        if !(0..=3 * 3600).contains(&since) {
            return MISSING_SEC;
        }
        // a copy fetched before 15:31 is old at once, then one request per 10 minutes
        since.clamp(1, IN_WINDOW_SEC)
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CotSide {
    /// Contracts.
    pub pos: Option<f64>,
    /// Change vs the previous report.
    pub chg: Option<f64>,
    /// % of open interest.
    pub pct_oi: Option<f64>,
    /// Number of traders (None when the CFTC does not publish it).
    pub traders: Option<f64>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CotCategory {
    /// English ("Commercials", "Leveraged Funds"…); the interface translates it (context "positioning").
    pub name: String,
    pub lng: CotSide,
    pub sht: CotSide,
    pub spread: Option<f64>,
}
impl CotCategory {
    pub fn net(&self) -> Option<f64> {
        Some(self.lng.pos? - self.sht.pos?)
    }
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CotWeek {
    /// Report date (positions as of that Tuesday), "YYYY-MM-DD".
    pub date: NaiveDate,
    pub oi: Option<f64>,
    pub oi_chg: Option<f64>,
    pub traders: Option<f64>,
    /// When the CFTC published it (Socrata :created_at), UTC.
    pub released: Option<DateTime<Utc>>,
    /// Commercials, Large Speculators, Total Reportable, Small Traders.
    pub legacy: Vec<CotCategory>,
    /// TFF or Disaggregated rows (6), empty when that report has no row for the week.
    pub second: Vec<CotCategory>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Report {
    Tff,
    Disaggregated,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CotMarket {
    /// "USD", "EUR", "GOLD", "ES"… (stable, used in settings)
    pub id: &'static str,
    /// Button label (English; the interface translates it, context "positioning").
    pub label: &'static str,
    /// "fx", "commodities", "indices"
    pub asset_class: &'static str,
    /// CFTC contract market code.
    pub code: &'static str,
    pub contract: &'static str,
    pub short_name: &'static str,
    /// Yahoo ticker of the contract's continuous future (price panel).
    pub futures: &'static str,
    /// Flag code, empty for none.
    pub flag_code: &'static str,
    pub second: Report,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CotHistory {
    pub market: CotMarket,
    /// Oldest first.
    pub weeks: Vec<CotWeek>,
    pub error: String,
    /// One of the two reports failed: the history is partial (not kept).
    pub warning: String,
    pub stale: bool,
    pub fetched: Option<DateTime<Utc>>,
    /// "TFF" or "DISAGGREGATED".
    pub second_name: &'static str,
    /// Category names of the second report (6).
    pub second_names: Vec<&'static str>,
}
impl CotHistory {
    pub fn ok(&self) -> bool {
        self.error.is_empty() && !self.weeks.is_empty()
    }
    fn empty(m: &CotMarket) -> CotHistory {
        CotHistory {
            market: m.clone(),
            weeks: vec![],
            error: String::new(),
            warning: String::new(),
            stale: false,
            fetched: None,
            second_name: if m.second == Report::Tff { "TFF" } else { "DISAGGREGATED" },
            second_names: second_fields(m.second).iter().map(|f| f.name).collect(),
        }
    }
    /// Net of category `idx` of the legacy (second = false) or second report, last `n` weeks (0: all).
    pub fn net_series(&self, second: bool, idx: usize, n: usize) -> Vec<Option<f64>> {
        let from = if n > 0 { self.weeks.len().saturating_sub(n) } else { 0 };
        self.weeks[from..].iter().map(|w| (if second { &w.second } else { &w.legacy }).get(idx).and_then(|c| c.net())).collect()
    }
    /// Position of the latest net within the min..max of the last `n` weekly nets, 0..100.
    pub fn range_position(&self, second: bool, idx: usize, n: usize) -> Option<f64> {
        let s = self.net_series(second, idx, n);
        let last = (*s.last()?)?;
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for v in s.iter().flatten() {
            lo = lo.min(*v);
            hi = hi.max(*v);
        }
        if !(hi > lo) {
            return None;
        }
        Some((last - lo) / (hi - lo) * 100.0)
    }
}

// --------------------------------------------------------------------------------------------- fields
/// Field names of one category in one Socrata dataset (empty = not published for that category).
struct Fields {
    name: &'static str,
    l: &'static str,
    s: &'static str,
    sp: &'static str,
    cl: &'static str,
    cs: &'static str,
    pl: &'static str,
    ps: &'static str,
    tl: &'static str,
    ts: &'static str,
}
const fn f(name: &'static str, l: &'static str, s: &'static str, sp: &'static str, cl: &'static str, cs: &'static str, pl: &'static str, ps: &'static str, tl: &'static str, ts: &'static str) -> Fields {
    Fields { name, l, s, sp, cl, cs, pl, ps, tl, ts }
}

static LEGACY: [Fields; 4] = [
    f("Commercials", "comm_positions_long_all", "comm_positions_short_all", "", "change_in_comm_long_all", "change_in_comm_short_all",
        "pct_of_oi_comm_long_all", "pct_of_oi_comm_short_all", "traders_comm_long_all", "traders_comm_short_all"),
    f("Large Speculators", "noncomm_positions_long_all", "noncomm_positions_short_all", "noncomm_postions_spread_all", "change_in_noncomm_long_all",
        "change_in_noncomm_short_all", "pct_of_oi_noncomm_long_all", "pct_of_oi_noncomm_short_all", "traders_noncomm_long_all", "traders_noncomm_short_all"),
    f("Total Reportable", "tot_rept_positions_long_all", "tot_rept_positions_short", "", "change_in_tot_rept_long_all", "change_in_tot_rept_short",
        "pct_of_oi_tot_rept_long_all", "pct_of_oi_tot_rept_short", "traders_tot_rept_long_all", "traders_tot_rept_short_all"),
    f("Small Traders", "nonrept_positions_long_all", "nonrept_positions_short_all", "", "change_in_nonrept_long_all", "change_in_nonrept_short_all",
        "pct_of_oi_nonrept_long_all", "pct_of_oi_nonrept_short_all", "", ""),
];
const TOTAL: Fields = f("Total Reportable", "tot_rept_positions_long_all", "tot_rept_positions_short", "", "change_in_tot_rept_long_all",
    "change_in_tot_rept_short", "pct_of_oi_tot_rept_long_all", "pct_of_oi_tot_rept_short", "traders_tot_rept_long_all", "traders_tot_rept_short_all");
const NONREP: Fields = f("Nonreportable", "nonrept_positions_long_all", "nonrept_positions_short_all", "", "change_in_nonrept_long_all",
    "change_in_nonrept_short_all", "pct_of_oi_nonrept_long_all", "pct_of_oi_nonrept_short_all", "", "");
const OTHER: Fields = f("Other Reportables", "other_rept_positions_long", "other_rept_positions_short", "other_rept_positions_spread",
    "change_in_other_rept_long", "change_in_other_rept_short", "pct_of_oi_other_rept_long", "pct_of_oi_other_rept_short",
    "traders_other_rept_long_all", "traders_other_rept_short");
static TFF: [Fields; 6] = [
    f("Dealer/Intermediary", "dealer_positions_long_all", "dealer_positions_short_all", "dealer_positions_spread_all", "change_in_dealer_long_all",
        "change_in_dealer_short_all", "pct_of_oi_dealer_long_all", "pct_of_oi_dealer_short_all", "traders_dealer_long_all", "traders_dealer_short_all"),
    f("Asset Manager", "asset_mgr_positions_long", "asset_mgr_positions_short", "asset_mgr_positions_spread", "change_in_asset_mgr_long",
        "change_in_asset_mgr_short", "pct_of_oi_asset_mgr_long", "pct_of_oi_asset_mgr_short", "traders_asset_mgr_long_all", "traders_asset_mgr_short_all"),
    f("Leveraged Funds", "lev_money_positions_long", "lev_money_positions_short", "lev_money_positions_spread", "change_in_lev_money_long",
        "change_in_lev_money_short", "pct_of_oi_lev_money_long", "pct_of_oi_lev_money_short", "traders_lev_money_long_all", "traders_lev_money_short_all"),
    OTHER,
    TOTAL,
    NONREP,
];
static DIS: [Fields; 6] = [
    f("Producer/Merchant", "prod_merc_positions_long", "prod_merc_positions_short", "", "change_in_prod_merc_long", "change_in_prod_merc_short",
        "pct_of_oi_prod_merc_long", "pct_of_oi_prod_merc_short", "traders_prod_merc_long_all", "traders_prod_merc_short_all"),
    f("Swap Dealers", "swap_positions_long_all", "swap__positions_short_all", "swap__positions_spread_all", "change_in_swap_long_all",
        "change_in_swap_short_all", "pct_of_oi_swap_long_all", "pct_of_oi_swap_short_all", "traders_swap_long_all", "traders_swap_short_all"),
    f("Managed Money", "m_money_positions_long_all", "m_money_positions_short_all", "m_money_positions_spread", "change_in_m_money_long_all",
        "change_in_m_money_short_all", "pct_of_oi_m_money_long_all", "pct_of_oi_m_money_short_all", "traders_m_money_long_all", "traders_m_money_short_all"),
    OTHER,
    TOTAL,
    NONREP,
];
fn second_fields(r: Report) -> &'static [Fields] {
    if r == Report::Tff { &TFF } else { &DIS }
}

fn select_of(fs: &[Fields]) -> String {
    let mut s: Vec<&str> = vec!["report_date_as_yyyy_mm_dd", "open_interest_all", "change_in_open_interest_all", "traders_tot_all"];
    for f in fs {
        for k in [f.l, f.s, f.sp, f.cl, f.cs, f.pl, f.ps, f.tl, f.ts] {
            if !k.is_empty() && !s.contains(&k) {
                s.push(k);
            }
        }
    }
    s.join(",")
}

fn num(o: &Value, k: &str) -> Option<f64> {
    if k.is_empty() {
        return None;
    }
    match o.get(k)? {
        Value::String(s) => s.trim().parse().ok(),
        Value::Number(n) => n.as_f64(),
        _ => None,
    }
}

fn category(o: &Value, f: &Fields) -> CotCategory {
    CotCategory {
        name: f.name.to_string(),
        lng: CotSide { pos: num(o, f.l), chg: num(o, f.cl), pct_oi: num(o, f.pl), traders: num(o, f.tl) },
        sht: CotSide { pos: num(o, f.s), chg: num(o, f.cs), pct_oi: num(o, f.ps), traders: num(o, f.ts) },
        spread: num(o, f.sp),
    }
}

fn enc(s: &str) -> String {
    let mut o = String::new();
    for &c in s.as_bytes() {
        if c.is_ascii_alphanumeric() || b"-._~,:$".contains(&c) {
            o.push(c as char);
        } else {
            o.push_str(&format!("%{c:02X}"));
        }
    }
    o
}

fn url_of(dataset: &str, code: &str, fs: &[Fields], deep: bool, today: NaiveDate) -> String {
    // first day of the month 5 years and 2 months ago: stable within a month, so the cache key stays the same;
    // deep: everything the CFTC publishes (the legacy report starts in 1986)
    let since = if deep {
        NaiveDate::from_ymd_opt(1986, 1, 1).unwrap()
    } else {
        let m0 = today.year() * 12 + today.month0() as i32 - 62;
        NaiveDate::from_ymd_opt(m0.div_euclid(12), m0.rem_euclid(12) as u32 + 1, 1).unwrap()
    };
    // :created_at (Socrata system field) = when the CFTC published the row; only for the page's window
    let select = select_of(fs) + if deep { "" } else { ",:created_at" };
    let wh = format!("cftc_contract_market_code='{code}' AND report_date_as_yyyy_mm_dd>='{}'", since.format("%Y-%m-%d"));
    format!(
        "https://publicreporting.cftc.gov/resource/{dataset}.json?$select={}&$where={}&$order=report_date_as_yyyy_mm_dd&$limit={}",
        enc(&select),
        enc(&wh),
        if deep { 5000 } else { 2000 }
    )
}

// --------------------------------------------------------------------------------------------- catalogue
const fn m(id: &'static str, label: &'static str, asset_class: &'static str, code: &'static str, contract: &'static str, short_name: &'static str,
    futures: &'static str, flag_code: &'static str, second: Report) -> CotMarket {
    CotMarket { id, label, asset_class, code, contract, short_name, futures, flag_code, second }
}
use Report::{Disaggregated as D, Tff as T};
pub static MARKETS: [CotMarket; 23] = [
    m("USD", "USD", "fx", "098662", "ICE US Dollar Index (cash)", "USD INDEX", "DX-Y.NYB", "USD", T),
    m("EUR", "EUR", "fx", "099741", "EUR FX Futures (6E)", "EURO FX", "6E=F", "EUR", T),
    m("GBP", "GBP", "fx", "096742", "British Pound Futures (6B)", "BRITISH POUND", "6B=F", "GBP", T),
    m("JPY", "JPY", "fx", "097741", "Japanese Yen Futures (6J)", "JAPANESE YEN", "6J=F", "JPY", T),
    m("CHF", "CHF", "fx", "092741", "Swiss Franc Futures (6S)", "SWISS FRANC", "6S=F", "CHF", T),
    m("CAD", "CAD", "fx", "090741", "Canadian Dollar Futures (6C)", "CANADIAN DOLLAR", "6C=F", "CAD", T),
    m("AUD", "AUD", "fx", "232741", "Australian Dollar Futures (6A)", "AUSTRALIAN DOLLAR", "6A=F", "AUD", T),
    m("NZD", "NZD", "fx", "112741", "NZ Dollar Futures (6N)", "NZ DOLLAR", "6N=F", "NZD", T),
    m("GOLD", "GOLD", "commodities", "088691", "COMEX Gold (GC)", "GOLD", "GC=F", "", D),
    m("SILVER", "SILVER", "commodities", "084691", "COMEX Silver (SI)", "SILVER", "SI=F", "", D),
    m("COPPER", "COPPER", "commodities", "085692", "COMEX Copper (HG)", "COPPER", "HG=F", "", D),
    m("WTI", "WTI", "commodities", "067651", "NYMEX WTI Crude (CL)", "WTI CRUDE", "CL=F", "", D),
    m("NATGAS", "NAT GAS", "commodities", "023651", "NYMEX Natural Gas (NG)", "NATURAL GAS", "NG=F", "", D),
    m("CORN", "CORN", "commodities", "002602", "CBOT Corn (ZC)", "CORN", "ZC=F", "", D),
    m("WHEAT", "WHEAT", "commodities", "001602", "CBOT SRW Wheat (ZW)", "WHEAT", "ZW=F", "", D),
    m("SOY", "SOYBEANS", "commodities", "005602", "CBOT Soybeans (ZS)", "SOYBEANS", "ZS=F", "", D),
    m("ES", "S&P 500", "indices", "13874A", "CME E-mini S&P 500 (ES)", "E-MINI S&P 500", "ES=F", "USD", T),
    m("NQ", "NASDAQ 100", "indices", "209742", "CME E-mini Nasdaq-100 (NQ)", "NASDAQ MINI", "NQ=F", "USD", T),
    m("YM", "DOW", "indices", "124603", "CBOT E-mini Dow ($5) (YM)", "DJIA x $5", "YM=F", "USD", T),
    m("RTY", "RUSSELL 2000", "indices", "239742", "CME E-mini Russell 2000 (RTY)", "RUSSELL E-MINI", "RTY=F", "USD", T),
    m("NIKKEI", "NIKKEI", "indices", "240743", "CME Nikkei 225 Yen (NIY)", "NIKKEI YEN", "NIY=F", "JPY", T),
    m("VIX", "VIX", "indices", "1170E1", "CBOE VIX Futures (VX)", "VIX FUTURES", "^VIX", "", T),
    m("BTC", "BITCOIN", "indices", "133741", "CME Bitcoin Futures (BTC)", "BITCOIN", "BTC=F", "", T),
];

pub fn market(id: &str) -> Option<&'static CotMarket> {
    MARKETS.iter().find(|m| m.id == id)
}
pub fn markets_of(cls: &str) -> Vec<&'static CotMarket> {
    MARKETS.iter().filter(|m| m.asset_class == cls).collect()
}
/// Matching standalone contract for a Myfxbook / app symbol ("EURUSD" → EUR, "XAUUSD" → GOLD); None for crosses.
pub fn market_for_symbol(symbol: &str) -> Option<&'static CotMarket> {
    let s = symbol.to_uppercase().replace('/', "");
    if s.starts_with("XAU") {
        return market("GOLD");
    }
    if s.starts_with("XAG") {
        return market("SILVER");
    }
    if s.starts_with("BTC") {
        return market("BTC");
    }
    if s.contains("WTI") || s.contains("OIL") {
        return market("WTI");
    }
    if s.len() != 6 || !s.is_ascii() {
        return None;
    }
    let (a, b) = (&s[..3], &s[3..]);
    // only pairs against USD have a matching standalone CME currency future
    if b == "USD" && a != "USD" {
        return market(a);
    }
    if a == "USD" && b != "USD" {
        return market(b);
    }
    None
}

// --------------------------------------------------------------------------------------------- loading
/// Both reports merged by date (parsing off the runtime: the deep history is a few MB of JSON).
pub fn parse(m: &CotMarket, legacy: &[u8], second: &[u8]) -> CotHistory {
    let mut h = CotHistory::empty(m);
    let mut by_date: BTreeMap<NaiveDate, CotWeek> = BTreeMap::new();
    let date_of = |o: &Value| {
        o.get("report_date_as_yyyy_mm_dd").and_then(|v| v.as_str()).and_then(|s| NaiveDate::parse_from_str(s.get(..10)?, "%Y-%m-%d").ok())
    };
    let legacy: Value = serde_json::from_slice(legacy).unwrap_or(Value::Null);
    for o in legacy.as_array().into_iter().flatten() {
        let Some(date) = date_of(o) else { continue };
        let released = o.get(":created_at").and_then(|v| v.as_str()).and_then(|s| {
            DateTime::parse_from_rfc3339(s).map(|d| d.with_timezone(&Utc)).ok().or_else(|| {
                chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f").ok().map(|n| n.and_utc())
            })
        });
        by_date.insert(
            date,
            CotWeek {
                date,
                oi: num(o, "open_interest_all"),
                oi_chg: num(o, "change_in_open_interest_all"),
                traders: num(o, "traders_tot_all"),
                released,
                legacy: LEGACY.iter().map(|f| category(o, f)).collect(),
                second: vec![],
            },
        );
    }
    let second: Value = serde_json::from_slice(second).unwrap_or(Value::Null);
    let fs = second_fields(m.second);
    for o in second.as_array().into_iter().flatten() {
        let Some(d) = date_of(o) else { continue };
        if let Some(w) = by_date.get_mut(&d) {
            w.second = fs.iter().map(|f| category(o, f)).collect();
        }
    }
    h.weeks = by_date.into_values().collect();
    h
}

fn done() -> &'static Mutex<HashMap<String, CotHistory>> {
    static D: OnceLock<Mutex<HashMap<String, CotHistory>>> = OnceLock::new();
    D.get_or_init(Default::default)
}
fn key_lock(key: &str) -> Arc<tokio::sync::Mutex<()>> {
    static L: OnceLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> = OnceLock::new();
    L.get_or_init(Default::default).lock().entry(key.to_string()).or_default().clone()
}

/// The history kept in memory, if any.
pub fn cached_history(id: &str) -> Option<CotHistory> {
    done().lock().get(id).cloned()
}
/// True when asking history(id) now would go to the CFTC.
pub fn due(id: &str) -> bool {
    let now = Utc::now();
    match done().lock().get(id) {
        None => true,
        Some(h) => h.fetched.map(|f| (now - f).num_seconds()).unwrap_or(i64::MAX) >= pace::max_age_sec(h.weeks.last().map(|w| w.date), now),
    }
}

/// Weekly history of one market (both reports merged by date); `deep`: the whole history the CFTC publishes (legacy since
/// 1986, kept apart from the pages' 5-year history). Answers from memory while young enough (the 5-year history only:
/// a whole history, ~2 MB a market, is read once by the Macro data import or an ML dataset, from the HTTP cache).
pub async fn history(id: &str, deep: bool) -> CotHistory {
    let Some(mk) = market(id) else {
        let mut h = CotHistory::empty(&MARKETS[0]);
        h.error = format!("unknown market {id}");
        return h;
    };
    let key = if deep { format!("{id}#deep") } else { id.to_string() };
    let lock = key_lock(&key);
    let _g = lock.lock().await; // callers asking for the same key wait for the first one's answer
    let now = Utc::now();
    let known = done().lock().get(&key).cloned();
    let max_age = match &known {
        Some(k) if !deep => pace::max_age_sec(k.weeks.last().map(|w| w.date), now),
        _ => pace::UP_TO_DATE_SEC,
    };
    if let Some(k) = &known {
        if k.fetched.map(|f| (now - f).num_seconds() < max_age).unwrap_or(false) {
            return k.clone();
        }
    }
    let mut ttl = if deep { 24 * 3600 } else { max_age };
    let mut again = false;
    loop {
        let today = Utc::now().date_naive();
        let (dl, ds) = (if mk.second == Report::Tff { "gpe5-46if" } else { "72hh-3qpy" }, second_fields(mk.second));
        let timeout = if deep { 120_000 } else { 45_000 };
        let r1 = net::Request::get(url_of("6dca-aqww", mk.code, &LEGACY, deep, today)).ttl(ttl as u64).timeout_ms(timeout);
        let r2 = net::Request::get(url_of(dl, mk.code, ds, deep, today)).ttl(ttl as u64).timeout_ms(timeout);
        let (a, b) = futures::join!(net::fetch(r1), net::fetch(r2));
        let mut error = String::new();
        for r in [&a, &b] {
            if !r.ok() {
                error = r.describe();
            }
        }
        let stale = a.stale || b.stale;
        let fetched = match (a.fetched, b.fetched) {
            (Some(x), Some(y)) => Some(x.min(y)),
            (x, y) => x.or(y),
        };
        let (la, lb) = (if a.ok() { a.body.clone() } else { Default::default() }, if b.ok() { b.body.clone() } else { Default::default() });
        let mut h = tokio::task::spawn_blocking(move || parse(mk, &la, &lb)).await.unwrap_or_else(|_| CotHistory::empty(mk));
        // served from the cache, and a report published since is not in it: asked again, once, before answering
        if !deep && !again && !stale && error.is_empty() {
            let now = Utc::now();
            let ma = pace::max_age_sec(h.weeks.last().map(|w| w.date), now);
            if fetched.map(|f| (now - f).num_seconds() >= ma).unwrap_or(false) {
                again = true;
                ttl = ma;
                continue;
            }
        }
        h.stale = stale;
        h.fetched = fetched;
        if h.weeks.is_empty() {
            h.error = if error.is_empty() { format!("no CFTC rows for {}", mk.code) } else { error };
        } else if !error.is_empty() {
            h.warning = error; // one report missing: shown, but asked again next time
        }
        // only a complete history is kept: a partial one would leave the other report's panels empty for hours; a whole
        // history is not kept (every market's since 1986 held ~50 MB after the first Macro data import)
        if h.ok() && h.warning.is_empty() && !deep {
            done().lock().insert(key.clone(), h.clone());
        }
        return h;
    }
}

// --------------------------------------------------------------------------------------------- price panel
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PriceSeries {
    pub bars: Vec<dw_market::candles::Bar>,
    pub decimals: u32,
    /// English template already filled; the interface shows it as the panel's subtitle.
    pub note: String,
    pub timezone: String,
    pub error: String,
}

/// The COT page's price panel: the contract's continuous future (daily, 1 year), or for a currency (`index`) its
/// unweighted index: geometric mean of the currency against the seven other majors (from the USD pairs), rebased to 100
/// on the first day, computed by Deepwater from Yahoo daily candles.
pub async fn price(id: &str, index: bool) -> PriceSeries {
    use dw_core::i18n::{fill, tr};
    let Some(mk) = market(id) else { return PriceSeries { error: format!("unknown market {id}"), ..Default::default() } };
    if !(index && mk.asset_class == "fx") {
        let s = dw_market::candles::candles(mk.futures, "1d", "1y", None).await;
        let v = s.bars.last().map(|b| b.c).unwrap_or(1.0);
        let dec = if v < 0.1 { 6 } else if v < 10.0 { 4 } else if v < 1000.0 { 2 } else { 1 };
        return PriceSeries {
            note: fill(&tr("positioning", "%1 · continuous future · daily candles (COT measures %2) · Yahoo Finance"), &[mk.futures, mk.contract]),
            decimals: dec,
            timezone: s.timezone.clone(),
            error: s.error.clone(),
            bars: s.bars,
        };
    }
    const PAIRS: [&str; 7] = ["EURUSD", "GBPUSD", "USDJPY", "USDCHF", "USDCAD", "AUDUSD", "NZDUSD"];
    let series = futures::future::join_all(PAIRS.iter().map(|p| dw_market::candles::candles(p, "1d", "1y", None))).await;
    let ccy = mk.id;
    let (bars, first) = tokio::task::spawn_blocking(move || {
        // USD value of one unit of each currency, per session day, for O/H/L/C
        let mut by_day: BTreeMap<NaiveDate, HashMap<String, [f64; 4]>> = BTreeMap::new();
        for (p, ser) in PAIRS.iter().zip(series.iter()) {
            let inv = p.starts_with("USD");
            let cur = if inv { &p[3..] } else { &p[..3] };
            for (bi, b0) in ser.bars.iter().enumerate() {
                let mut b = *b0;
                // Yahoo's daily FX open ≈ close: a 24 h market opens at the previous close
                if bi > 0 {
                    b.o = ser.bars[bi - 1].c;
                    b.h = b.h.max(b.o);
                    b.l = b.l.min(b.o);
                }
                let d = dw_market::candles::session_day(&ser.timezone, b.t);
                let v = if inv { [1.0 / b.o, 1.0 / b.l, 1.0 / b.h, 1.0 / b.c] } else { [b.o, b.h, b.l, b.c] };
                by_day.entry(d).or_default().insert(cur.to_string(), v);
            }
        }
        const ALL: [&str; 8] = ["USD", "EUR", "GBP", "JPY", "CHF", "CAD", "AUD", "NZD"];
        let mut bars = vec![];
        let mut base = f64::NAN;
        for (day, m) in &by_day {
            if m.len() < 7 {
                continue;
            }
            let val = |c: &str, k: usize| if c == "USD" { 1.0 } else { m[c][k] };
            let mut out = [0.0f64; 4];
            for x in ALL.iter().filter(|x| **x != ccy) {
                for (k, o) in out.iter_mut().enumerate() {
                    *o += (val(ccy, k) / val(x, k)).ln() / 7.0;
                }
            }
            for o in out.iter_mut() {
                *o = o.exp();
            }
            if !base.is_finite() {
                base = out[0];
            }
            let s = |v: f64| v / base * 100.0;
            let (o, h0, l0, c) = (s(out[0]), s(out[1]), s(out[2]), s(out[3]));
            bars.push(dw_market::candles::Bar {
                t: day.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp(),
                o,
                h: h0.max(l0).max(o).max(c),
                l: h0.min(l0).min(o).min(c),
                c,
                v: 0.0,
            });
        }
        (bars, by_day.keys().next().map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default())
    })
    .await
    .unwrap_or_default();
    PriceSeries {
        note: fill(
            &tr("positioning", "%1 index · unweighted · daily candles (COT measures %2) · computed by Deepwater from Yahoo FX, 100 = %3"),
            &[ccy, mk.contract, &first],
        ),
        decimals: 2,
        timezone: "UTC".into(),
        error: if bars.is_empty() { "no data".into() } else { String::new() },
        bars,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use chrono_tz::America::New_York;
    fn ny(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<Utc> {
        New_York.with_ymd_and_hms(y, mo, d, h, mi, 0).single().unwrap().with_timezone(&Utc)
    }
    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn expected_report_and_pace() {
        crate::test_env();
        // Friday 2026-11-20: before 15:31 the expected report is the previous week's (Tue 2026-11-10)
        assert_eq!(pace::expected_report(ny(2026, 11, 20, 15, 0)), day(2026, 11, 10));
        assert_eq!(pace::expected_report(ny(2026, 11, 20, 15, 31)), day(2026, 11, 17));
        assert_eq!(pace::expected_report(ny(2026, 11, 22, 12, 0)), day(2026, 11, 17));
        assert_eq!(pace::expected_report(ny(2026, 11, 24, 9, 0)), day(2026, 11, 17));
        // in hand: 6 hours
        assert_eq!(pace::max_age_sec(Some(day(2026, 11, 17)), ny(2026, 11, 20, 16, 0)), pace::UP_TO_DATE_SEC);
        // holiday: as-of on Monday counts
        assert!(pace::up_to_date(Some(day(2026, 11, 16)), ny(2026, 11, 20, 16, 0)));
        // missing, in the window: 10 minutes at most, 1 s right after 15:31
        assert_eq!(pace::max_age_sec(Some(day(2026, 11, 10)), ny(2026, 11, 20, 15, 45)), 600);
        assert_eq!(pace::max_age_sec(Some(day(2026, 11, 10)), ny(2026, 11, 20, 15, 35)), 240);
        // missing, outside the window or on the weekend: an hour
        assert_eq!(pace::max_age_sec(Some(day(2026, 11, 10)), ny(2026, 11, 20, 19, 0)), pace::MISSING_SEC);
        assert_eq!(pace::max_age_sec(Some(day(2026, 11, 10)), ny(2026, 11, 21, 16, 0)), pace::MISSING_SEC);
        assert_eq!(pace::max_age_sec(None, ny(2026, 11, 21, 16, 0)), pace::UP_TO_DATE_SEC);
    }

    #[test]
    fn markets_and_symbols() {
        crate::test_env();
        assert_eq!(MARKETS.len(), 23);
        assert_eq!(market_for_symbol("EURUSD").unwrap().id, "EUR");
        assert_eq!(market_for_symbol("USD/JPY").unwrap().id, "JPY");
        assert_eq!(market_for_symbol("XAUUSD").unwrap().id, "GOLD");
        assert_eq!(market_for_symbol("BTCUSD").unwrap().id, "BTC");
        assert!(market_for_symbol("EURGBP").is_none());
        assert_eq!(markets_of("fx").len(), 8);
        let u = url_of("6dca-aqww", "099741", &LEGACY, false, day(2026, 11, 29));
        assert!(u.contains("2021-09-01"), "{u}");
        assert!(u.contains("%3E%3D") && u.contains(":created_at"));
    }

    #[test]
    fn parse_merges_reports() {
        crate::test_env();
        let leg = r#"[{"report_date_as_yyyy_mm_dd":"2026-11-10T00:00:00.000","open_interest_all":"1000","comm_positions_long_all":"300",
            "comm_positions_short_all":"500","noncomm_positions_long_all":"400","noncomm_positions_short_all":"100",":created_at":"2026-11-14T20:30:12.345Z"},
            {"report_date_as_yyyy_mm_dd":"2026-11-17T00:00:00.000","open_interest_all":"1100","comm_positions_long_all":"320","comm_positions_short_all":"480",
            "noncomm_positions_long_all":"380","noncomm_positions_short_all":"120"}]"#;
        let sec = r#"[{"report_date_as_yyyy_mm_dd":"2026-11-17T00:00:00.000","lev_money_positions_long":"50","lev_money_positions_short":"90"}]"#;
        let h = parse(market("EUR").unwrap(), leg.as_bytes(), sec.as_bytes());
        assert_eq!(h.weeks.len(), 2);
        assert_eq!(h.weeks[0].legacy.len(), 4);
        assert!(h.weeks[0].second.is_empty());
        assert_eq!(h.weeks[1].second.len(), 6);
        assert_eq!(h.weeks[1].second[2].net(), Some(-40.0));
        assert_eq!(h.weeks[0].legacy[0].net(), Some(-200.0));
        assert!(h.weeks[0].released.is_some());
        assert_eq!(h.net_series(false, 1, 0), vec![Some(300.0), Some(260.0)]);
        assert_eq!(h.range_position(false, 1, 52), Some(0.0));
        assert_eq!(h.second_names[2], "Leveraged Funds");
    }
}
