//! Positioning bias (a widget of the Bias category): how crowded the speculators' futures position is in each
//! instrument, read as a contrarian signal that only acts at the extremes.
//!
//! From the CFTC's weekly Commitments of Traders (cot.rs: futures only, about five years of weeks):
//!   SPECULATORS  Leveraged Funds of the Traders in Financial Futures report for the financial contracts (currencies,
//!                indices, the dollar index, bitcoin, VIX), Non-Commercials ("Large Speculators") of the Legacy report
//!                for the commodities
//!   NET %        (long − short) / open interest × 100, the instrument's sign: a USD/XXX pair reads the XXX contract
//!                reversed (long yen futures = short USD/JPY)
//!   Z            (NET % − mean) / standard deviation over the last `window` published weeks (156), itself included,
//!                at least `minWeeks`
//!   SCORE        0 while |Z| ≤ `threshold` (1.5); beyond it −sign(Z) × 100 × min(1, (|Z| − threshold) / (`full` −
//!                threshold)): a saturated long gives a negative bias, a saturated short a positive one, stronger with
//!                the excess, at the end of the scale from |Z| = `full` (3). BULLISH ≥ 15, BEARISH ≤ −15.
//!   4W           NET % now less 4 published weeks earlier, points.
//! A week holds the positions of its Tuesday and is published on the Friday at 15:30 New York time (later after a
//! holiday): it is used only from its publication (the CFTC's own time where it is known and plausible, else that
//! Friday's), never from its Tuesday.
//!
//! The terminal's instruments and their contracts: [`MAP`]; the others read "not available".
//! Parameters (settings key `bias.positioning.params`): {"window": 156, "minWeeks": 104, "threshold": 1.5, "full": 3}.
use crate::cot::{self, CotWeek, Report};
use chrono::{DateTime, Datelike, Duration, NaiveDate, TimeZone, Utc};
use dw_core::settings;
use dw_market::instruments::{self, Instrument};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::OnceLock;

pub const SETTINGS_KEY: &str = "bias.positioning.params";
const FRESH_SECS: i64 = 30 * 60;

/// Terminal symbol → (COT market id of cot.rs, sign: −1 when the instrument moves against the contract).
pub const MAP: [(&str, &str, i8); 22] = [
    // currencies: the CME futures are each currency in dollars
    ("EURUSD", "EUR", 1), ("GBPUSD", "GBP", 1), ("AUDUSD", "AUD", 1), ("NZDUSD", "NZD", 1),
    ("USDJPY", "JPY", -1), ("USDCHF", "CHF", -1), ("USDCAD", "CAD", -1),
    ("DXY", "USD", 1),
    // commodities
    ("XAUUSD", "GOLD", 1), ("XAGUSD", "SILVER", 1), ("COPPER", "COPPER", 1), ("WTI", "WTI", 1), ("NATGAS", "NATGAS", 1),
    ("CORN", "CORN", 1), ("WHEAT", "WHEAT", 1), ("SOYBEAN", "SOY", 1),
    // indices and the rest
    ("SPX", "ES", 1), ("NDX", "NQ", 1), ("DOW", "YM", 1), ("RUT", "RTY", 1), ("NIKKEI", "NIKKEI", 1), ("VIX", "VIX", 1),
];
/// Bitcoin's contract, kept apart from the table above only for its length (same rule).
pub const MAP_CRYPTO: [(&str, &str, i8); 1] = [("BTCUSD", "BTC", 1)];

pub fn contract_of(symbol: &str) -> Option<(&'static str, i8)> {
    MAP.iter().chain(MAP_CRYPTO.iter()).find(|m| m.0 == symbol).map(|m| (m.1, m.2))
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Params {
    pub window: usize,
    pub min_weeks: usize,
    pub threshold: f64,
    pub full: f64,
}
impl Default for Params {
    fn default() -> Self {
        Params { window: 156, min_weeks: 104, threshold: 1.5, full: 3.0 }
    }
}
impl Params {
    pub fn from_json(v: &Value) -> Params {
        let d = Params::default();
        let num = |k: &str, lo: f64, hi: f64| v[k].as_f64().filter(|x| x.is_finite() && *x >= lo && *x <= hi);
        let window = num("window", 26.0, 260.0).map(|x| x as usize).unwrap_or(d.window);
        let min_weeks = num("minWeeks", 13.0, 260.0).map(|x| x as usize).unwrap_or(d.min_weeks).min(window);
        let threshold = num("threshold", 0.0, 5.0).unwrap_or(d.threshold);
        let full = num("full", 0.1, 10.0).filter(|f| *f > threshold).unwrap_or(if d.full > threshold { d.full } else { threshold + 1.5 });
        Params { window, min_weeks, threshold, full }
    }
}
pub fn params() -> Params {
    Params::from_json(&settings::value(SETTINGS_KEY).unwrap_or(Value::Null))
}

// ------------------------------------------------------------------------------------------------ the calculation
/// One week of the speculators' position, as the calculation reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct Week {
    /// The Tuesday the positions are of.
    pub date: NaiveDate,
    /// When it was published.
    pub available: DateTime<Utc>,
    pub net: f64,
    pub oi: f64,
}

/// The Friday after a report's Tuesday at 15:30 New York time.
pub fn friday_release(report: NaiveDate) -> DateTime<Utc> {
    let fri = report + Duration::days(3);
    chrono_tz::America::New_York
        .with_ymd_and_hms(fri.year(), fri.month(), fri.day(), 15, 30, 0)
        .single()
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or_else(|| fri.and_hms_opt(20, 30, 0).unwrap().and_utc())
}
/// When a week became public: the CFTC's time when it is known and plausible (after the Tuesday, within 10 days),
/// else the Friday's 15:30 New York.
pub fn available(report: NaiveDate, released: Option<DateTime<Utc>>) -> DateTime<Utc> {
    let fri = friday_release(report);
    match released {
        Some(r) if r.date_naive() > report && r <= fri + Duration::days(7) => r,
        _ => fri,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Read {
    /// The week read: its Tuesday and its publication.
    pub date: Option<NaiveDate>,
    pub published: Option<DateTime<Utc>>,
    /// Net speculative position, % of open interest (in the instrument's sign), and in contracts (the contract's).
    pub net_pct: f64,
    pub net: f64,
    pub oi: f64,
    /// The raw z of NET % (in the instrument's sign) and the weeks it was measured over.
    pub z: f64,
    pub weeks: usize,
    /// NET % now less 4 published weeks earlier, points.
    pub change4w: Option<f64>,
    /// −100 … +100
    pub score: i32,
    /// "BULLISH" | "BEARISH" | "NEUTRAL"
    pub label: String,
    /// "CROWDED LONG" | "CROWDED SHORT" | ""
    pub extreme: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum NoRead {
    TooShort { have: usize, need: usize },
    Flat,
}

/// The contrarian score of a z: 0 inside ±threshold, then growing to ∓100 at ±full.
pub fn score_of(z: f64, p: &Params) -> i32 {
    let a = z.abs();
    if !(a > p.threshold) {
        return 0;
    }
    let k = ((a - p.threshold) / (p.full - p.threshold)).min(1.0);
    (-z.signum() * 100.0 * k).round() as i32
}

/// The read at `now` from the weeks (oldest first, any order of publication), in the instrument's sign: only the weeks
/// published by `now` count.
pub fn read(weeks: &[Week], sign: i8, now: DateTime<Utc>, p: &Params) -> Result<Read, NoRead> {
    let mut w: Vec<&Week> = weeks.iter().filter(|w| w.available <= now && w.oi > 0.0 && w.net.is_finite()).collect();
    w.sort_by_key(|w| w.date);
    if w.len() < p.min_weeks {
        return Err(NoRead::TooShort { have: w.len(), need: p.min_weeks });
    }
    let s = sign as f64;
    let x: Vec<f64> = w.iter().map(|w| s * 100.0 * w.net / w.oi).collect();
    let n = x.len().min(p.window);
    let win = &x[x.len() - n..];
    let m = win.iter().sum::<f64>() / n as f64;
    let sd = (win.iter().map(|v| (v - m).powi(2)).sum::<f64>() / (n - 1) as f64).sqrt();
    if !(sd > 1e-9) {
        return Err(NoRead::Flat);
    }
    let last = *x.last().unwrap();
    let z = (last - m) / sd;
    let score = score_of(z, p);
    let lw = w.last().unwrap();
    Ok(Read {
        date: Some(lw.date),
        published: Some(lw.available),
        net_pct: last,
        net: lw.net,
        oi: lw.oi,
        z,
        weeks: n,
        change4w: (x.len() > 4).then(|| last - x[x.len() - 5]),
        score,
        label: if score >= 15 { "BULLISH" } else if score <= -15 { "BEARISH" } else { "NEUTRAL" }.into(),
        extreme: if z > p.threshold { "CROWDED LONG" } else if z < -p.threshold { "CROWDED SHORT" } else { "" }.into(),
    })
}

/// The speculators' weeks of a contract's history: Leveraged Funds (TFF) for a financial contract, Large Speculators
/// (Legacy non-commercials) for a commodity.
pub fn weeks_of(h: &[CotWeek], report: Report) -> Vec<Week> {
    let (list, name): (fn(&CotWeek) -> &Vec<cot::CotCategory>, &str) =
        if report == Report::Tff { (|w| &w.second, "Leveraged Funds") } else { (|w| &w.legacy, "Large Speculators") };
    h.iter()
        .filter_map(|wk| {
            let c = list(wk).iter().find(|c| c.name == name)?;
            Some(Week { date: wk.date, available: available(wk.date, wk.released), net: c.net()?, oi: wk.oi? })
        })
        .collect()
}

// ------------------------------------------------------------------------------------------------ the scan
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PosRow {
    pub symbol: String,
    pub name: String,
    pub category: String,
    /// The CFTC contract ("EUR FX Futures (6E)") and its market code; empty when none.
    pub contract: String,
    pub code: String,
    /// "Leveraged Funds" | "Large Speculators"
    pub group: String,
    /// The instrument moves against the contract (USD/XXX).
    pub reversed: bool,
    pub read: Option<Read>,
    /// English, context "bias"; "Not available" when the instrument has no contract.
    pub error: String,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Positioning {
    pub params: Option<Params>,
    pub rows: Vec<PosRow>,
    pub pending: usize,
    pub updated: Option<DateTime<Utc>>,
}

#[derive(Default)]
struct Scan {
    out: Positioning,
    gen: u64,
    started: Option<DateTime<Utc>>,
}
fn scan() -> &'static Mutex<Scan> {
    static S: OnceLock<Mutex<Scan>> = OnceLock::new();
    S.get_or_init(Default::default)
}

fn row_of(ins: &Instrument) -> PosRow {
    let mut r = PosRow { symbol: ins.symbol.into(), name: ins.name.into(), category: ins.category.name().into(), ..Default::default() };
    match contract_of(ins.symbol).and_then(|(id, s)| cot::market(id).map(|m| (m, s))) {
        Some((m, s)) => {
            r.contract = m.contract.into();
            r.code = m.code.into();
            r.group = if m.second == Report::Tff { "Leveraged Funds" } else { "Large Speculators" }.into();
            r.reversed = s < 0;
        }
        None => r.error = "Not available".into(),
    }
    r
}

fn emit(done: bool) {
    dw_core::events::emit("bias.positioning", json!({ "done": done }));
}

/// The rows now; a new read starts when the last one is older than 30 minutes, the parameters changed, or `force`.
pub fn state(force: bool) -> Positioning {
    let p = params();
    let now = Utc::now();
    let start = {
        let s = scan().lock();
        let running = s.out.pending > 0;
        let stale = s.started.map(|t| (now - t).num_seconds() > FRESH_SECS).unwrap_or(true);
        !running && (force || stale || s.out.params.as_ref() != Some(&p))
    };
    if start {
        start_scan(p);
    }
    scan().lock().out.clone()
}

fn start_scan(p: Params) {
    let list = instruments::instruments();
    let ids: Vec<&'static str> = {
        let mut v: Vec<&str> = MAP.iter().chain(MAP_CRYPTO.iter()).map(|m| m.1).collect();
        v.sort();
        v.dedup();
        v
    };
    let gen = {
        let mut s = scan().lock();
        s.gen += 1;
        s.started = Some(Utc::now());
        if s.out.rows.len() != list.len() || s.out.params.as_ref() != Some(&p) {
            s.out.rows = list.iter().map(row_of).collect();
        }
        s.out.params = Some(p.clone());
        s.out.pending = ids.len();
        s.gen
    };
    emit(false);
    tokio::spawn(async move {
        let futs = ids.into_iter().map(|id| {
            let p = p.clone();
            async move {
                let h = cot::history(id, false).await;
                let mut s = scan().lock();
                if s.gen != gen {
                    return;
                }
                let now = Utc::now();
                for (i, ins) in list.iter().enumerate() {
                    let Some((cid, sign)) = contract_of(ins.symbol) else { continue };
                    if cid != id {
                        continue;
                    }
                    let mut r = row_of(ins);
                    if h.weeks.is_empty() {
                        if !h.error.is_empty() {
                            log::warn!("[bias.positioning] {id}: {}", h.error);
                        }
                        r.error = "The CFTC report could not be read.".into();
                    } else {
                        match read(&weeks_of(&h.weeks, h.market.second), sign, now, &p) {
                            Ok(x) => r.read = Some(x),
                            Err(NoRead::TooShort { .. }) => r.error = "Too few weeks of positions.".into(),
                            Err(NoRead::Flat) => r.error = "The position did not move.".into(),
                        }
                    }
                    s.out.rows[i] = r;
                }
                s.out.pending = s.out.pending.saturating_sub(1);
                if s.out.pending == 0 {
                    s.out.updated = Some(Utc::now());
                }
                let done = s.out.pending == 0;
                drop(s);
                emit(done);
            }
        });
        futures::future::join_all(futs).await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }
    /// Weekly rows from net % values (OI 1000), Tuesdays from 2023-01-03, each published its Friday.
    fn weeks(pct: &[f64]) -> Vec<Week> {
        pct.iter()
            .enumerate()
            .map(|(i, v)| {
                let date = d(2023, 1, 3) + Duration::weeks(i as i64);
                Week { date, available: friday_release(date), net: v * 10.0, oi: 1000.0 }
            })
            .collect()
    }
    fn wave(n: usize) -> Vec<f64> {
        (0..n).map(|i| 10.0 * ((i as f64) / 5.0).sin()).collect()
    }

    #[test]
    fn released_on_friday_afternoon_new_york() {
        // Tuesday 2 Dec 2025 → Friday 5 Dec 15:30 EST = 20:30 UTC; in summer 15:30 EDT = 19:30 UTC
        assert_eq!(friday_release(d(2025, 12, 2)), Utc.with_ymd_and_hms(2025, 12, 5, 20, 30, 0).unwrap());
        assert_eq!(friday_release(d(2025, 7, 1)), Utc.with_ymd_and_hms(2025, 7, 4, 19, 30, 0).unwrap());
        // a holiday's Monday release is taken from the CFTC; a bulk reload long after is not
        let monday = Utc.with_ymd_and_hms(2025, 12, 29, 20, 30, 0).unwrap();
        assert_eq!(available(d(2025, 12, 23), Some(monday)), monday);
        assert_eq!(available(d(2023, 1, 3), Some(Utc.with_ymd_and_hms(2024, 6, 1, 0, 0, 0).unwrap())), friday_release(d(2023, 1, 3)));
    }

    #[test]
    fn neutral_inside_the_band_contrarian_beyond() {
        let p = Params::default();
        assert_eq!(score_of(1.4, &p), 0);
        assert_eq!(score_of(-1.5, &p), 0);
        assert_eq!(score_of(2.25, &p), -50);
        assert_eq!(score_of(-2.25, &p), 50);
        assert_eq!(score_of(4.0, &p), -100);
        assert_eq!(score_of(-9.0, &p), 100);
    }

    #[test]
    fn z_by_hand_and_the_four_weeks() {
        let p = Params { window: 156, min_weeks: 20, ..Default::default() };
        let mut v = wave(200);
        v.push(40.0); // a crowded long
        let w = weeks(&v);
        let now = w.last().unwrap().available;
        let r = read(&w, 1, now, &p).unwrap();
        let win = &v[v.len() - 156..];
        let m = win.iter().sum::<f64>() / 156.0;
        let sd = (win.iter().map(|x| (x - m).powi(2)).sum::<f64>() / 155.0).sqrt();
        assert!((r.z - (40.0 - m) / sd).abs() < 1e-9);
        assert_eq!(r.weeks, 156);
        assert!((r.net_pct - 40.0).abs() < 1e-9 && r.net == 400.0 && r.oi == 1000.0);
        assert!((r.change4w.unwrap() - (40.0 - v[v.len() - 5])).abs() < 1e-9);
        assert!(r.score < 0 && r.extreme == "CROWDED LONG" && r.label == "BEARISH");
        // the same contract read for a USD/XXX pair: everything reversed
        let rr = read(&w, -1, now, &p).unwrap();
        assert!((rr.z + r.z).abs() < 1e-12 && rr.score == -r.score && rr.extreme == "CROWDED SHORT");
    }

    #[test]
    fn a_week_counts_only_once_published() {
        let p = Params { min_weeks: 20, ..Default::default() };
        let mut v = wave(200);
        v.push(60.0);
        let w = weeks(&v);
        let last = w.last().unwrap();
        // Thursday after its Tuesday: not out yet, the read is the week before
        let thursday = last.date.and_hms_opt(23, 0, 0).unwrap().and_utc() + Duration::days(2);
        let before = read(&w, 1, thursday, &p).unwrap();
        assert_eq!(before.date, Some(w[w.len() - 2].date));
        assert_eq!(before, read(&w[..w.len() - 1], 1, thursday, &p).unwrap());
        // Friday 15:30 New York: out
        assert_eq!(read(&w, 1, last.available, &p).unwrap().date, Some(last.date));
    }

    #[test]
    fn short_or_flat_histories() {
        let p = Params::default();
        let w = weeks(&wave(50));
        assert_eq!(read(&w, 1, Utc::now(), &p), Err(NoRead::TooShort { have: 50, need: 104 }));
        assert_eq!(read(&weeks(&[5.0; 120]), 1, Utc::now(), &p), Err(NoRead::Flat));
    }

    #[test]
    fn mapping_and_parameters() {
        assert_eq!(contract_of("USDJPY"), Some(("JPY", -1)));
        assert_eq!(contract_of("EURJPY"), None, "a cross has no contract of its own");
        for (s, id, _) in MAP.iter().chain(MAP_CRYPTO.iter()) {
            assert!(cot::market(id).is_some(), "{s} → {id}");
            assert!(instruments::find(s).is_some(), "{s} is in the catalogue");
        }
        assert_eq!(Params::from_json(&Value::Null), Params::default());
        let q = Params::from_json(&json!({ "window": 104, "threshold": 2, "full": 1 }));
        assert_eq!((q.window, q.min_weeks, q.threshold, q.full), (104, 104, 2.0, 3.0));
    }
}
