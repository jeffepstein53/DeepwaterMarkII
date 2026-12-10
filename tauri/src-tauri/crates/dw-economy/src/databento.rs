//! Databento (historical API, the user's own key): the daily closes of the first two contracts of the 18 commodities of
//! the catalogue, for the carry bias (carry.rs). Yahoo Finance serves the live contracts only, not the expired ones, so
//! the history of the spread between the first two comes from here.
//!
//! Requests (the official clients' form, https://hist.databento.com/v0/…, HTTP Basic with the key as user name):
//!   timeseries.get_range   POST dataset, symbols "GC.c.0,GC.c.1,…" (stype_in continuous: c = by expiry, the rule of
//!                          the parameter `futuresRoll`, v = by volume, n = by open interest), schema ohlcv-1d,
//!                          stype_out instrument_id, encoding csv, compression none → one bar per contract and UTC day
//!   symbology.resolve      POST continuous → instrument_id (which contract each rank was, day by day), then
//!                          instrument_id → raw_symbol (its month: "CLF7", "KC FMH0025!")
//! Two datasets: GLBX.MDP3 (CME Globex: metals, energy, grains, cattle) and IFUS.IMPACT (ICE Futures US: the softs).
//! Usage is billed by Databento per GB (new accounts get free credits): the daily bars of 36 series are a few MB over
//! years, and once the history is here only the last days are asked again, at most every 6 hours.
//!
//! Ledger: paths::data("macro")/carry-futures.json, per root the days with F1, F2 (the nearer and the farther of the two
//! contracts read) and their months.
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use dw_core::{net, paths, settings, sources, Registry};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;

pub const SOURCE_ID: &str = "databento";
const HOST: &str = "hist.databento.com";
pub const GLBX: &str = "GLBX.MDP3";
pub const IFUS: &str = "IFUS.IMPACT";
/// How often the last days are asked again.
const REFRESH_SECS: i64 = 6 * 3600;

/// (catalogue symbol, product root, dataset)
pub const ROOTS: [(&str, &str, &str); 18] = [
    ("XAUUSD", "GC", GLBX), ("XAGUSD", "SI", GLBX), ("XPTUSD", "PL", GLBX), ("XPDUSD", "PA", GLBX), ("COPPER", "HG", GLBX),
    ("WTI", "CL", GLBX), ("BRENT", "BZ", GLBX), ("NATGAS", "NG", GLBX), ("GASOLINE", "RB", GLBX), ("HEATOIL", "HO", GLBX),
    ("CORN", "ZC", GLBX), ("WHEAT", "ZW", GLBX), ("SOYBEAN", "ZS", GLBX), ("CATTLE", "LE", GLBX),
    ("COFFEE", "KC", IFUS), ("SUGAR", "SB", IFUS), ("COCOA", "CC", IFUS), ("COTTON", "CT", IFUS),
];
pub fn root_of(symbol: &str) -> Option<(&'static str, &'static str)> {
    ROOTS.iter().find(|r| r.0 == symbol).map(|r| (r.1, r.2))
}

pub fn register(r: &mut Registry) {
    r.source(sources::Source {
        id: SOURCE_ID.into(),
        publisher: "Databento (historical market data API)".into(),
        hosts: vec![HOST.into()],
        access: sources::Access::Key,
        key_name: SOURCE_ID.into(),
        pace_ms: 1000,
        parallel: 1,
        data: "Daily bars of the first two contracts of 18 commodity futures (CME Globex, ICE Futures US) and which contract each was, for the carry bias".into(),
        terms: "The user's own key (databento.com › API keys); usage billed by Databento per GB of data (new accounts get free credits), the history asked once then only its last days; data shown in the app, not redistributed".into(),
        pages: vec!["widgets/bias".into()],
        ..Default::default()
    });
}

pub fn key() -> String {
    settings::api_key(SOURCE_ID)
}
fn base() -> String {
    if settings::is_test_profile() {
        if let Ok(u) = std::env::var("DW_DATABENTO_API") {
            return u.trim_end_matches('/').to_string();
        }
    }
    format!("https://{HOST}")
}

fn basic(key: &str) -> String {
    use base64::Engine;
    format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{key}:")))
}

/// The error a reply carries, in English: Databento answers {"detail": …} (a string or an object with a message).
fn why(rep: &net::Reply) -> String {
    if rep.status == 401 || rep.status == 403 {
        return "Databento refused the key.".into();
    }
    if rep.status == 402 {
        return "Databento asks for payment (no credits left on the account).".into();
    }
    let v: Value = serde_json::from_slice(&rep.body).unwrap_or(Value::Null);
    let d = &v["detail"];
    let msg = d.as_str().map(str::to_string).or_else(|| d["message"].as_str().map(str::to_string)).unwrap_or_default();
    if msg.is_empty() { rep.describe() } else { format!("Databento: {msg}") }
}

/// Never cached: the ledger keeps what was read, and an answer must not outlive the key that asked for it.
async fn post(path: &str, form: &[(&str, String)], key: &str) -> Result<net::Reply, net::Reply> {
    let body = url::form_urlencoded::Serializer::new(String::new()).extend_pairs(form.iter().map(|(k, v)| (*k, v.as_str()))).finish();
    let req = net::Request::post(format!("{}/v0/{path}", base()), body.clone().into_bytes())
        .header("Authorization", &basic(key))
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("Accept", "application/json")
        .no_store()
        .stale_on_error(false)
        .timeout_ms(120_000)
        .max_body(200 * 1024 * 1024);
    let rep = net::fetch(req).await;
    if rep.ok() { Ok(rep) } else { Err(rep) }
}

// ------------------------------------------------------------------------------------------------ parsing
/// A daily bar of one contract.
#[derive(Clone, Debug, PartialEq)]
pub struct DayBar {
    pub instrument_id: u64,
    pub day: NaiveDate,
    pub close: f64,
}

/// A price as the CSV writes it: a fixed-point integer (×10⁻⁹) by default, a decimal when asked "pretty"; None if
/// undefined (i64::MAX) or unreadable.
pub fn price(s: &str) -> Option<f64> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if s.contains('.') || s.contains('e') || s.contains('E') {
        return s.parse::<f64>().ok().filter(|v| v.is_finite());
    }
    let v: i64 = s.parse().ok()?;
    (v != i64::MAX).then(|| v as f64 / 1e9)
}
/// A timestamp as the CSV writes it: nanoseconds since the epoch by default, ISO 8601 when asked "pretty".
pub fn day_of(s: &str) -> Option<NaiveDate> {
    let s = s.trim();
    if let Ok(ns) = s.parse::<i64>() {
        return DateTime::from_timestamp(ns.div_euclid(1_000_000_000), 0).map(|d| d.date_naive());
    }
    DateTime::parse_from_rfc3339(s).ok().map(|d| d.with_timezone(&Utc).date_naive()).or_else(|| NaiveDate::parse_from_str(s.get(..10)?, "%Y-%m-%d").ok())
}

/// ohlcv-1d in CSV: the columns found by name (ts_event, instrument_id, close).
pub fn parse_bars(body: &[u8]) -> Vec<DayBar> {
    let rows = crate::util::csv(body, b',');
    let Some(h) = rows.first() else { return vec![] };
    let (Some(it), Some(ii), Some(ic)) = (crate::util::col(h, "ts_event"), crate::util::col(h, "instrument_id"), crate::util::col(h, "close")) else { return vec![] };
    rows[1..]
        .iter()
        .filter_map(|r| {
            Some(DayBar { instrument_id: r.get(ii)?.trim().parse().ok()?, day: day_of(r.get(it)?)?, close: price(r.get(ic)?).filter(|c| *c > 0.0)? })
        })
        .collect()
}

/// symbology.resolve's `result`: per input symbol, [(d0, d1 exclusive, output symbol)].
pub fn parse_resolve(body: &[u8]) -> HashMap<String, Vec<(NaiveDate, NaiveDate, String)>> {
    let v: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let mut out = HashMap::new();
    if let Some(m) = v["result"].as_object() {
        for (k, list) in m {
            let spans: Vec<(NaiveDate, NaiveDate, String)> = list
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| {
                    let d0 = NaiveDate::parse_from_str(x["d0"].as_str()?, "%Y-%m-%d").ok()?;
                    let d1 = NaiveDate::parse_from_str(x["d1"].as_str()?, "%Y-%m-%d").ok()?;
                    let s = match &x["s"] {
                        Value::String(s) => s.clone(),
                        Value::Number(n) => n.to_string(),
                        _ => return None,
                    };
                    Some((d0, d1, s))
                })
                .collect();
            out.insert(k.clone(), spans);
        }
    }
    out
}
fn on(spans: &[(NaiveDate, NaiveDate, String)], d: NaiveDate) -> Option<&str> {
    spans.iter().find(|s| s.0 <= d && d < s.1).map(|s| s.2.as_str())
}

/// The contract month of a raw symbol: its last month code followed by digits ("CLF7" → January of the year ending in
/// 7 nearest after `near` − 2 years; "KC FMH0025!" → March 2025), as (year, month).
pub fn contract_month(raw: &str, near: NaiveDate) -> Option<(i32, u32)> {
    const CODES: &str = "FGHJKMNQUVXZ";
    let b: Vec<char> = raw.chars().collect();
    let mut found = None;
    for i in 0..b.len() {
        let Some(m) = CODES.find(b[i]) else { continue };
        let digits: String = b[i + 1..].iter().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() || digits.len() > 4 {
            continue;
        }
        let v: i32 = digits.parse().ok()?;
        let year = if digits.len() == 1 {
            // the year ending in v within [near − 2, near + 7]
            let lo = near.year() - 2;
            (lo..lo + 10).find(|y| y.rem_euclid(10) == v)?
        } else if v < 100 {
            2000 + v
        } else {
            v
        };
        found = Some((year, m as u32 + 1));
    }
    found
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spread {
    pub d: NaiveDate,
    /// The nearer contract's close and month ("2027-01"), the farther one's.
    pub f1: f64,
    pub m1: String,
    pub f2: f64,
    pub m2: String,
}
impl Spread {
    pub fn months(&self) -> i32 {
        let n = |m: &str| -> i32 { m.get(..4).and_then(|y| y.parse::<i32>().ok()).unwrap_or(0) * 12 + m.get(5..7).and_then(|x| x.parse::<i32>().ok()).unwrap_or(0) };
        n(&self.m2) - n(&self.m1)
    }
    /// (F1 − F2) / F2, annualised by the months between them, % a year: + = backwardation.
    pub fn carry(&self) -> Option<f64> {
        let m = self.months();
        (m > 0 && self.f2 > 0.0).then(|| (self.f1 - self.f2) / self.f2 * 12.0 / m as f64 * 100.0)
    }
}

/// The days of one root: for each day both ranks have a contract and a bar, the nearer of the two as F1.
pub fn spreads(
    root: &str, roll: &str, bars: &[DayBar], ranks: &HashMap<String, Vec<(NaiveDate, NaiveDate, String)>>, raws: &HashMap<String, Vec<(NaiveDate, NaiveDate, String)>>,
) -> Vec<Spread> {
    let (r0, r1) = (format!("{root}.{roll}.0"), format!("{root}.{roll}.1"));
    let (Some(s0), Some(s1)) = (ranks.get(&r0), ranks.get(&r1)) else { return vec![] };
    let mut close: HashMap<(u64, NaiveDate), f64> = HashMap::new();
    for b in bars {
        close.insert((b.instrument_id, b.day), b.close);
    }
    let mut days: Vec<NaiveDate> = bars.iter().map(|b| b.day).collect::<HashSet<_>>().into_iter().collect();
    days.sort();
    let month = |id: &str, d: NaiveDate| -> Option<String> {
        let raw = raws.get(id).and_then(|v| on(v, d).or_else(|| v.first().map(|x| x.2.as_str())))?;
        contract_month(raw, d).map(|(y, m)| format!("{y}-{m:02}"))
    };
    days.into_iter()
        .filter_map(|d| {
            let (a, b) = (on(s0, d)?, on(s1, d)?);
            if a == b {
                return None;
            }
            let (pa, pb) = (*close.get(&(a.parse().ok()?, d))?, *close.get(&(b.parse().ok()?, d))?);
            let (ma, mb) = (month(a, d)?, month(b, d)?);
            let s = if ma <= mb { Spread { d, f1: pa, m1: ma, f2: pb, m2: mb } } else { Spread { d, f1: pb, m1: mb, f2: pa, m2: ma } };
            (s.months() > 0).then_some(s)
        })
        .collect()
}

// ------------------------------------------------------------------------------------------------ the ledger
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Ledger {
    pub roll: String,
    pub rows: BTreeMap<String, Vec<Spread>>,
    /// Per dataset: when its last days were asked, and the error then (empty when fine).
    pub fetched: BTreeMap<String, DateTime<Utc>>,
    pub errors: BTreeMap<String, String>,
    /// Per dataset: the start of the history asked (the days before it are not asked again).
    #[serde(default)]
    pub since: BTreeMap<String, NaiveDate>,
}
fn ledger_file() -> std::path::PathBuf {
    paths::data("macro").join("carry-futures.json")
}
fn ledger() -> &'static Mutex<Option<Ledger>> {
    static L: OnceLock<Mutex<Option<Ledger>>> = OnceLock::new();
    L.get_or_init(|| Mutex::new(None))
}
/// The ledger as stored (read once from the disk).
pub fn read_ledger() -> Ledger {
    let mut g = ledger().lock();
    if g.is_none() {
        *g = Some(std::fs::read(ledger_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default());
    }
    g.clone().unwrap_or_default()
}
fn save(l: &Ledger) {
    *ledger().lock() = Some(l.clone());
    let _ = paths::write_atomic(&ledger_file(), &serde_json::to_vec(l).unwrap_or_default());
}

/// Merges newly read days into a root's list: the days from the first new one are replaced.
pub fn merge(old: &mut Vec<Spread>, new: Vec<Spread>) {
    let Some(first) = new.first().map(|s| s.d) else { return };
    old.retain(|s| s.d < first);
    old.extend(new);
    old.sort_by_key(|s| s.d);
    old.dedup_by_key(|s| s.d);
}

/// Brings the ledger up to date for each dataset (its history from `from` the first time, then the last 10 days), at
/// most every 6 hours unless the roll rule changed. Returns the ledger.
pub async fn update(roll: &str, from: NaiveDate) -> Ledger {
    let key = key();
    let mut l = read_ledger();
    if key.is_empty() {
        return l;
    }
    if l.roll != roll {
        l = Ledger { roll: roll.into(), ..Default::default() };
    }
    let today = Utc::now().date_naive();
    for ds in [GLBX, IFUS] {
        let roots: Vec<&str> = ROOTS.iter().filter(|r| r.2 == ds).map(|r| r.1).collect();
        let recent = l.fetched.get(ds).map(|t| (Utc::now() - *t).num_seconds() < REFRESH_SECS).unwrap_or(false);
        let have = l.since.get(ds).map(|s| *s <= from).unwrap_or(false);
        if recent && have {
            continue;
        }
        let mut failed = None;
        for (rs, start) in requests(&l, &roots, from, have) {
            match fetch(ds, &rs, roll, start, today, &key).await {
                Ok(by_root) => {
                    for (r, v) in by_root {
                        merge(l.rows.entry(r).or_default(), v);
                    }
                }
                Err(e) => {
                    log::warn!("[carry] Databento {ds}: {e}");
                    failed = Some(e);
                }
            }
        }
        match failed {
            None => {
                l.errors.remove(ds);
                if !have {
                    l.since.insert(ds.into(), from);
                }
            }
            Some(e) => {
                l.errors.insert(ds.into(), e);
            }
        }
        l.fetched.insert(ds.into(), Utc::now());
        save(&l);
    }
    l
}

/// The requests that bring a dataset's roots up to date, (roots, first day): all of them from `from` the first time;
/// then the roots that have rows from 10 days before the earliest of their last days, and apart, from `from`, those
/// that have none yet (a root whose first reading came back empty would otherwise never be read again, and asking
/// the others' whole history again for it would cost far more).
fn requests<'a>(l: &Ledger, roots: &[&'a str], from: NaiveDate, have: bool) -> Vec<(Vec<&'a str>, NaiveDate)> {
    if !have {
        return vec![(roots.to_vec(), from)];
    }
    let last = |r: &str| l.rows.get(r).and_then(|v| v.last()).map(|s| s.d);
    let (filled, empty): (Vec<&str>, Vec<&str>) = roots.iter().copied().partition(|r| last(r).is_some());
    let mut out = vec![];
    if let Some(min) = filled.iter().filter_map(|r| last(r)).min() {
        out.push((filled, min - Duration::days(10)));
    }
    if !empty.is_empty() {
        out.push((empty, from));
    }
    out
}

async fn fetch(ds: &str, roots: &[&str], roll: &str, start: NaiveDate, today: NaiveDate, key: &str) -> Result<Vec<(String, Vec<Spread>)>, String> {
    let symbols: Vec<String> = roots.iter().flat_map(|r| [format!("{r}.{roll}.0"), format!("{r}.{roll}.1")]).collect();
    let bars_of = |end: NaiveDate| {
        let form = vec![
            ("dataset", ds.to_string()),
            ("symbols", symbols.join(",")),
            ("schema", "ohlcv-1d".to_string()),
            ("stype_in", "continuous".to_string()),
            ("stype_out", "instrument_id".to_string()),
            ("encoding", "csv".to_string()),
            ("compression", "none".to_string()),
            ("start", start.format("%Y-%m-%d").to_string()),
            ("end", end.format("%Y-%m-%d").to_string()),
        ];
        async move { post("timeseries.get_range", &form, key).await }
    };
    // the end is exclusive (the last full UTC day); a day later than the dataset holds yet is refused: one day earlier
    let mut end = today;
    let rep = match bars_of(end).await {
        Ok(r) => r,
        Err(r) if r.status == 422 => {
            end = today - Duration::days(1);
            bars_of(end).await.map_err(|r| why(&r))?
        }
        Err(r) => return Err(why(&r)),
    };
    let bars = tokio::task::spawn_blocking(move || parse_bars(&rep.body)).await.unwrap_or_default();
    if bars.is_empty() {
        return Err("Databento sent no daily bars.".into());
    }
    let dates = |a: &str, b: &str| (a.to_string(), b.to_string());
    let (d0, d1) = dates(&start.format("%Y-%m-%d").to_string(), &end.format("%Y-%m-%d").to_string());
    let resolve = |syms: Vec<String>, stype_in: &str, stype_out: &str| {
        let form = vec![
            ("dataset", ds.to_string()),
            ("symbols", syms.join(",")),
            ("stype_in", stype_in.to_string()),
            ("stype_out", stype_out.to_string()),
            ("start_date", d0.clone()),
            ("end_date", d1.clone()),
        ];
        async move { post("symbology.resolve", &form, key).await }
    };
    let ranks = parse_resolve(&resolve(symbols.clone(), "continuous", "instrument_id").await.map_err(|r| why(&r))?.body);
    let mut ids: Vec<String> = ranks.values().flatten().map(|s| s.2.clone()).collect::<HashSet<_>>().into_iter().collect();
    ids.sort();
    let raws = parse_resolve(&resolve(ids, "instrument_id", "raw_symbol").await.map_err(|r| why(&r))?.body);
    Ok(roots.iter().map(|r| (r.to_string(), spreads(r, roll, &bars, &ranks, &raws))).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }

    #[test]
    fn prices_and_times_both_ways() {
        assert_eq!(price("75120000000"), Some(75.12));
        assert_eq!(price("75.12"), Some(75.12));
        assert_eq!(price("9223372036854775807"), None);
        assert_eq!(day_of("1733702400000000000"), Some(d(2024, 12, 9)));
        assert_eq!(day_of("2024-12-09T00:00:00.000000000Z"), Some(d(2024, 12, 9)));
    }

    #[test]
    fn contract_months() {
        assert_eq!(contract_month("CLF7", d(2026, 12, 9)), Some((2027, 1)));
        assert_eq!(contract_month("CLZ4", d(2024, 11, 1)), Some((2024, 12)));
        assert_eq!(contract_month("HGH7", d(2026, 12, 9)), Some((2027, 3)), "the root's letters are not the code");
        assert_eq!(contract_month("KC FMH0025!", d(2025, 1, 2)), Some((2025, 3)));
        assert_eq!(contract_month("GCZ26", d(2026, 1, 2)), Some((2026, 12)));
        assert_eq!(contract_month("??", d(2026, 1, 2)), None);
    }

    #[test]
    fn bars_from_csv() {
        let body = b"ts_event,rtype,publisher_id,instrument_id,open,high,low,close,volume\n1733702400000000000,35,1,42,70000000000,71000000000,69000000000,70500000000,1000\n1733702400000000000,35,1,43,1,1,1,9223372036854775807,0\n";
        assert_eq!(parse_bars(body), vec![DayBar { instrument_id: 42, day: d(2024, 12, 9), close: 70.5 }]);
        assert!(parse_bars(b"<html>").is_empty());
    }

    #[test]
    fn spreads_follow_the_contracts() {
        let ranks = parse_resolve(br#"{"result":{"CL.c.0":[{"d0":"2024-12-01","d1":"2024-12-20","s":"1"},{"d0":"2024-12-20","d1":"2025-01-10","s":"2"}],
            "CL.c.1":[{"d0":"2024-12-01","d1":"2024-12-20","s":"2"},{"d0":"2024-12-20","d1":"2025-01-10","s":3}]},"status":0}"#);
        let raws = parse_resolve(br#"{"result":{"1":[{"d0":"2024-12-01","d1":"2025-01-10","s":"CLF5"}],"2":[{"d0":"2024-12-01","d1":"2025-01-10","s":"CLG5"}],"3":[{"d0":"2024-12-01","d1":"2025-01-10","s":"CLH5"}]}}"#);
        let b = |id, day, close| DayBar { instrument_id: id, day, close };
        let bars = vec![b(1, d(2024, 12, 19), 70.0), b(2, d(2024, 12, 19), 69.0), b(2, d(2024, 12, 23), 71.0), b(3, d(2024, 12, 23), 72.0)];
        let s = spreads("CL", "c", &bars, &ranks, &raws);
        assert_eq!(s.len(), 2);
        // backwardation before the roll: + carry, 1 month apart → × 12
        assert_eq!((s[0].m1.as_str(), s[0].m2.as_str(), s[0].months()), ("2025-01", "2025-02", 1));
        assert!((s[0].carry().unwrap() - (70.0 - 69.0) / 69.0 * 12.0 * 100.0).abs() < 1e-9);
        // contango after it: − carry
        assert_eq!(s[1].m1, "2025-02");
        assert!(s[1].carry().unwrap() < 0.0);
        // by volume the ranks may come in either order: the nearer is still F1
        let swapped = parse_resolve(br#"{"result":{"CL.v.0":[{"d0":"2024-12-01","d1":"2025-01-10","s":"2"}],"CL.v.1":[{"d0":"2024-12-01","d1":"2025-01-10","s":"1"}]}}"#);
        let v = spreads("CL", "v", &bars[..2], &swapped, &raws);
        assert_eq!((v[0].f1, v[0].m1.as_str()), (70.0, "2025-01"));
    }

    #[test]
    fn merging_replaces_from_the_first_new_day() {
        let sp = |dd, f1| Spread { d: d(2024, 12, dd), f1, m1: "2025-01".into(), f2: 1.0, m2: "2025-02".into() };
        let mut old = vec![sp(1, 1.0), sp(2, 1.0), sp(3, 1.0)];
        merge(&mut old, vec![sp(2, 2.0), sp(4, 2.0)]);
        assert_eq!(old.iter().map(|s| (s.d.day(), s.f1)).collect::<Vec<_>>(), vec![(1, 1.0), (2, 2.0), (4, 2.0)]);
    }

    #[test]
    fn a_root_without_rows_is_read_again_from_the_start() {
        let sp = |dd| Spread { d: d(2024, 12, dd), f1: 1.0, m1: "2025-01".into(), f2: 1.0, m2: "2025-02".into() };
        let from = d(2015, 1, 1);
        let mut l = Ledger::default();
        l.rows.insert("CL".into(), vec![sp(20)]);
        l.rows.insert("NG".into(), vec![sp(10), sp(18)]);
        l.rows.insert("HO".into(), vec![]);
        // the first time: everything from `from`
        assert_eq!(requests(&l, &["CL", "NG", "HO", "RB"], from, false), vec![(vec!["CL", "NG", "HO", "RB"], from)]);
        // then the last days of the roots that have some, and the whole history of those that have none
        assert_eq!(
            requests(&l, &["CL", "NG", "HO", "RB"], from, true),
            vec![(vec!["CL", "NG"], d(2024, 12, 8)), (vec!["HO", "RB"], from)]
        );
        assert_eq!(requests(&l, &["CL"], from, true), vec![(vec!["CL"], d(2024, 12, 10))]);
    }
}
