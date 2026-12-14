//! Currency strength of the eight majors (USD EUR GBP JPY CHF CAD AUD NZD), computed by Deepwater from the 28 major
//! pairs (Yahoo candles; the interface moves the last bar with live quotes). Port of the Qt app's src/global/FxStrength.
//! A currency's value between two bars is the unweighted mean of its % moves against the seven others:
//!   strength(c, from, i) = mean_k ( P_ck(i) / P_ck(from) - 1 ) × 100,  P_ck = price of c in units of k.
//! The eight values sum to ≈ 0. Charts re-base on the first bar on screen by passing it as `from`.
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use dw_core::i18n::{fill, tr};
use dw_market::instruments::{instruments, Category};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

/// Display order.
pub const CURRENCIES: [&str; 8] = ["CAD", "NZD", "AUD", "GBP", "JPY", "CHF", "USD", "EUR"];
pub const TIMEFRAME_LABELS: [&str; 6] = ["5m", "15m", "1H", "4H", "D", "W"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Timeframe {
    M5,
    M15,
    H1,
    H4,
    D1,
    W1,
}
impl Timeframe {
    pub fn index(self) -> usize {
        self as usize
    }
    pub fn seconds(self) -> i64 {
        match self {
            Timeframe::M5 => 300,
            Timeframe::M15 => 900,
            Timeframe::H1 => 3600,
            Timeframe::H4 => 14400,
            Timeframe::D1 => 86400,
            Timeframe::W1 => 7 * 86400,
        }
    }
    /// (Yahoo interval, range, refresh seconds)
    pub fn spec(self) -> (&'static str, &'static str, i64) {
        match self {
            Timeframe::M5 => ("5m", "5d", 120),
            Timeframe::M15 => ("15m", "1mo", 300),
            Timeframe::H1 => ("1h", "3mo", 600),
            Timeframe::H4 => ("1h", "6mo", 1800), // Yahoo has no 4h bars: 1h aggregated
            Timeframe::D1 => ("1d", "2y", 1800),
            Timeframe::W1 => ("1wk", "10y", 3600),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pair {
    pub symbol: String,
    /// Indexes in CURRENCIES.
    pub base: usize,
    pub quote: usize,
}

pub fn pairs() -> Vec<Pair> {
    let mut out = vec![];
    for i in instruments() {
        if i.category != Category::Forex {
            continue;
        }
        let (Some(b), Some(q)) = (CURRENCIES.iter().position(|c| *c == i.base), CURRENCIES.iter().position(|c| *c == i.quote)) else { continue };
        out.push(Pair { symbol: i.symbol.to_string(), base: b, quote: q });
    }
    out
}

/// Bar bucket of a timestamp. Days and weeks follow the London calendar date (Yahoo stamps a finished daily FX bar at
/// the London midnight and today's open bar with the current time); Saturday goes to Friday, Sunday (the evening open)
/// to Monday; weeks start on Monday.
pub fn bucket(t: i64, tf: Timeframe) -> i64 {
    if tf == Timeframe::D1 || tf == Timeframe::W1 {
        let mut d: NaiveDate = DateTime::from_timestamp(t, 0).map(|x| x.with_timezone(&chrono_tz::Europe::London).date_naive()).unwrap_or_default();
        match d.weekday().number_from_monday() {
            6 => d = d.pred_opt().unwrap_or(d),
            7 => d = d.succ_opt().unwrap_or(d),
            _ => {}
        }
        let day = (d - NaiveDate::from_ymd_opt(1970, 1, 1).unwrap()).num_days(); // 1970-01-01 is a Thursday
        if tf == Timeframe::D1 {
            return day * 86400;
        }
        return (day - (day + 3).rem_euclid(7)) * 86400;
    }
    let s = tf.seconds();
    t.div_euclid(s) * s
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Strength {
    pub timeframe: Option<Timeframe>,
    pub currencies: Vec<&'static str>,
    pub pairs: Vec<Pair>,
    /// Bar open times, UTC seconds.
    pub times: Vec<i64>,
    /// [pair][bar] closes, forward-filled (back-filled at a late start).
    pub close: Vec<Vec<Option<f64>>>,
    pub error: String,
    pub loaded: usize,
    pub total: usize,
    pub source_note: String,
    pub loaded_at: Option<DateTime<Utc>>,
}

/// Bucketed closes of every pair on the bars most pairs traded.
pub fn rebuild(raw: &[Vec<(i64, f64)>], tf: Timeframe) -> (Vec<i64>, Vec<Vec<Option<f64>>>) {
    let np = raw.len();
    let mut by_bucket: Vec<BTreeMap<i64, f64>> = vec![BTreeMap::new(); np];
    let mut count: HashMap<i64, usize> = HashMap::new();
    for p in 0..np {
        for &(t, c) in &raw[p] {
            by_bucket[p].insert(bucket(t, tf), c);
        }
        for k in by_bucket[p].keys() {
            *count.entry(*k).or_default() += 1;
        }
    }
    // keep the bars most pairs traded (drops stray weekend ticks of a single pair)
    let mut times: Vec<i64> = count.into_iter().filter(|(_, n)| *n >= np * 2 / 3).map(|(k, _)| k).collect();
    times.sort();
    let mut close = vec![vec![None; times.len()]; np];
    for p in 0..np {
        let mut last = None;
        for (i, t) in times.iter().enumerate() {
            if let Some(v) = by_bucket[p].get(t) {
                last = Some(*v);
            }
            close[p][i] = last;
        }
        let first = close[p].iter().flatten().next().copied();
        for v in close[p].iter_mut() {
            if v.is_some() {
                break;
            }
            *v = first;
        }
    }
    (times, close)
}

/// % strength of currency `ccy` since bar `from` at bar `i`.
pub fn value(pairs: &[Pair], close: &[Vec<Option<f64>>], ccy: usize, from: usize, i: usize) -> Option<f64> {
    let (mut sum, mut n) = (0.0, 0);
    for (p, pr) in pairs.iter().enumerate() {
        if pr.base != ccy && pr.quote != ccy {
            continue;
        }
        let (Some(a), Some(b)) = (close[p].get(from).copied().flatten(), close[p].get(i).copied().flatten()) else { continue };
        if !(a > 0.0 && b > 0.0) {
            continue;
        }
        sum += if pr.base == ccy { b / a - 1.0 } else { a / b - 1.0 };
        n += 1;
    }
    (n > 0).then(|| sum / n as f64 * 100.0)
}

struct Cache {
    data: HashMap<Timeframe, Strength>,
}
fn cache() -> &'static Mutex<Cache> {
    static C: OnceLock<Mutex<Cache>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(Cache { data: HashMap::new() }))
}
fn lock(tf: Timeframe) -> std::sync::Arc<tokio::sync::Mutex<()>> {
    static L: OnceLock<Mutex<HashMap<Timeframe, std::sync::Arc<tokio::sync::Mutex<()>>>>> = OnceLock::new();
    L.get_or_init(Default::default).lock().entry(tf).or_default().clone()
}

/// The strength data of a timeframe: from memory while younger than its refresh period (`refresh` forces a reload).
/// Progress events `fxStrength` = {timeframe, loaded, total} while the 28 pairs load.
pub async fn load(tf: Timeframe, refresh: bool) -> Strength {
    let l = lock(tf);
    let _g = l.lock().await;
    let (iv, range, refresh_sec) = tf.spec();
    if !refresh {
        if let Some(s) = cache().lock().data.get(&tf) {
            if s.loaded_at.map(|t| (Utc::now() - t).num_seconds() < refresh_sec).unwrap_or(false) {
                return s.clone();
            }
        }
    }
    let ps = pairs();
    let total = ps.len();
    let done = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let futs = ps.iter().map(|p| {
        let done = done.clone();
        let sym = p.symbol.clone();
        async move {
            let s = dw_market::candles::candles(&sym, iv, range, None).await;
            let n = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            dw_core::events::emit("fxStrength", serde_json::json!({ "timeframe": tf, "loaded": n, "total": total }));
            s
        }
    });
    let series = futures::future::join_all(futs).await;
    let mut failures = 0;
    let raw: Vec<Vec<(i64, f64)>> = series
        .iter()
        .map(|s| {
            if !s.ok() {
                failures += 1;
                return vec![];
            }
            s.bars.iter().filter(|b| b.c.is_finite() && b.c > 0.0).map(|b| (b.t, b.c)).collect()
        })
        .collect();
    let mut out = Strength {
        timeframe: Some(tf),
        currencies: CURRENCIES.to_vec(),
        pairs: ps.clone(),
        loaded: total,
        total,
        source_note: fill(&tr("global", "Computed by Deepwater from %1 Yahoo Finance pairs · %2 bars"), &[&total.to_string(), TIMEFRAME_LABELS[tf.index()]]),
        ..Default::default()
    };
    if failures > 4 {
        // too many missing pairs: an honest mean needs (almost) all of them; the last good data stays
        if let Some(prev) = cache().lock().data.get(&tf) {
            let mut p = prev.clone();
            p.error.clear();
            return p;
        }
        out.error = fill(&tr("global", "%1 of 28 pairs unavailable"), &[&failures.to_string()]);
        return out;
    }
    let (times, close) = tokio::task::spawn_blocking(move || rebuild(&raw, tf)).await.unwrap_or_default();
    out.times = times;
    out.close = close;
    out.loaded_at = Some(Utc::now());
    cache().lock().data.insert(tf, out.clone());
    dw_core::snapshot::save(&snapshot_name(tf), &out);
    dw_core::events::emit("fxStrength", serde_json::json!({ "timeframe": tf, "done": true }));
    out
}

fn snapshot_name(tf: Timeframe) -> String {
    format!("fxstrength-{}", TIMEFRAME_LABELS[tf.index()])
}

/// The strength for a page: the last data at once (from memory, else the one kept on disk by the last run or by the
/// background daemon) while newer data loads in the background (event `fxStrength` {timeframe, done} when it is
/// there); loaded now when there is none yet, or when `refresh` / `wait` asks for it.
pub async fn serve(tf: Timeframe, refresh: bool, wait: bool) -> serde_json::Value {
    let json = |s: &Strength| serde_json::to_value(s).unwrap_or_default();
    if refresh || wait {
        return json(&load(tf, refresh).await);
    }
    let (_, _, refresh_sec) = tf.spec();
    let now = cache().lock().data.get(&tf).cloned();
    let shown = match now {
        Some(s) if s.loaded_at.map(|t| (Utc::now() - t).num_seconds() < refresh_sec).unwrap_or(false) => return json(&s),
        Some(s) if !s.times.is_empty() => Some(json(&s)),
        Some(_) => None,
        None => dw_core::snapshot::load(&snapshot_name(tf)).map(|(_, v)| v).filter(|v| v["times"].as_array().map(|a| !a.is_empty()).unwrap_or(false)),
    };
    match shown {
        Some(v) => {
            dw_core::snapshot::refresh_once(&snapshot_name(tf), async move {
                load(tf, true).await;
            });
            v
        }
        None => json(&load(tf, false).await),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn buckets() {
        // 2026-11-27 (Friday) 23:00 UTC = London midnight → Saturday 28 in London → Friday's bucket
        let fri = DateTime::parse_from_rfc3339("2026-11-27T12:00:00Z").unwrap().timestamp();
        let sat = DateTime::parse_from_rfc3339("2026-11-28T10:00:00Z").unwrap().timestamp();
        let sun = DateTime::parse_from_rfc3339("2026-11-29T22:00:00Z").unwrap().timestamp();
        let mon = DateTime::parse_from_rfc3339("2026-11-30T10:00:00Z").unwrap().timestamp();
        assert_eq!(bucket(sat, Timeframe::D1), bucket(fri, Timeframe::D1));
        assert_eq!(bucket(sun, Timeframe::D1), bucket(mon, Timeframe::D1));
        assert_eq!(bucket(fri, Timeframe::W1), DateTime::parse_from_rfc3339("2026-11-23T00:00:00Z").unwrap().timestamp());
        assert_eq!(bucket(fri + 1799, Timeframe::H1), fri);
        assert_eq!(pairs().len(), 28);
    }
    #[test]
    fn strength_sums_to_zero() {
        let ps = pairs();
        // EUR up 1 % against everything, others flat
        let eur = CURRENCIES.iter().position(|c| *c == "EUR").unwrap();
        let raw: Vec<Vec<(i64, f64)>> = ps
            .iter()
            .map(|p| {
                let k = if p.base == eur { 1.01 } else if p.quote == eur { 1.0 / 1.01 } else { 1.0 };
                vec![(0, 1.0), (3600, k)]
            })
            .collect();
        let (times, close) = rebuild(&raw, Timeframe::H1);
        assert_eq!(times.len(), 2);
        let v = value(&ps, &close, eur, 0, 1).unwrap();
        assert!((v - 1.0).abs() < 1e-9);
        let sum: f64 = (0..8).map(|c| value(&ps, &close, c, 0, 1).unwrap()).sum();
        assert!(sum.abs() < 0.01, "{sum}");
    }
}
