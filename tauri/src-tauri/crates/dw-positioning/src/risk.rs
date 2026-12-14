//! Composite cross-asset risk appetite, 0–100, computed by Deepwater from Yahoo Finance daily closes (port of the Qt
//! app's src/positioning/RiskIndex).
//!
//! Seven components; each one's reading of the day is ranked against its own previous 252 trading days (percentile,
//! 0–100), oriented so that higher = more risk appetite:
//!   vix     Volatility (VIX)       ^VIX close, inverted (lower volatility = more appetite)
//!   trend   Equity trend           S&P 500 (^GSPC) vs its 125-day average, %
//!   credit  Credit appetite        HYG / LQD ratio, 20-day change, %
//!   audjpy  AUD/JPY                AUDJPY=X 20-day change, %
//!   cugold  Copper / Gold          HG=F / GC=F ratio, 20-day change, %
//!   stocks  Stocks vs safe haven   S&P 500 20-day return minus gold's 20-day return, points
//!   crypto  Crypto momentum        BTC-USD 20-day change, %
//! The composite is the plain average of the available components' percentiles, on the S&P 500's trading days.
use chrono::{DateTime, Local, NaiveDate, Utc};
use dw_core::i18n::tr;
use parking_lot::Mutex;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::OnceLock;

const LOOKBACK: usize = 252;
pub const INPUTS: [&str; 8] = ["^VIX", "^GSPC", "HYG", "LQD", "AUDJPY=X", "HG=F", "GC=F", "BTC-USD"];
const DEFS: [(&str, &str, &str); 7] = [
    ("vix", "Volatility (VIX)", "VIX level – lower volatility = more risk appetite"),
    ("trend", "Equity trend", "S&P 500 vs its 125-day average"),
    ("credit", "Credit appetite", "High-yield vs investment-grade bonds (HYG/LQD), 20-day change"),
    ("audjpy", "AUD/JPY", "Risk-sensitive AUD against the safe-haven JPY, 20-day change"),
    ("cugold", "Copper / Gold", "Copper (growth) against gold (safety), 20-day change of the ratio"),
    ("stocks", "Stocks vs safe haven", "S&P 500 20-day return minus gold's"),
    ("crypto", "Crypto momentum", "Bitcoin 20-day change"),
];

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RiskComponent {
    pub id: String,
    /// English source strings; the interface translates them (context "positioning").
    pub name: String,
    pub description: String,
    pub raw: Option<f64>,
    /// "19.5", "+0.81%", "+5.64 pts"
    pub raw_text: String,
    /// 0..100, oriented (higher = more risk appetite)
    pub percentile: Option<f64>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RiskData {
    /// Always 7, in the order above.
    pub components: Vec<RiskComponent>,
    /// Composite history (≈ 1 year of S&P 500 trading days), oldest first.
    pub dates: Vec<NaiveDate>,
    pub composite: Vec<Option<f64>>,
    pub value: Option<f64>,
    pub week_ago: Option<f64>,
    pub month_ago: Option<f64>,
    pub available: usize,
    pub spx_dates: Vec<NaiveDate>,
    pub spx: Vec<f64>,
    pub vix_dates: Vec<NaiveDate>,
    pub vix: Vec<f64>,
    /// When the inputs were fetched.
    pub updated: Option<DateTime<Utc>>,
    /// Non-empty when nothing could be computed (English; translate with context "positioning").
    pub error: String,
    /// Zone of the value: 0 EXTREME OFF … 4 EXTREME ON, and its label in the interface language.
    pub zone: usize,
    pub zone_label: String,
}

#[derive(Clone, Default)]
pub struct Series {
    pub d: Vec<NaiveDate>,
    pub c: Vec<f64>,
}

/// Zone of a 0–100 value: 0 EXTREME OFF (<20), 1 RISK-OFF (<40), 2 NEUTRAL (40–59), 3 RISK-ON (60–79), 4 EXTREME ON.
pub fn zone(v: Option<f64>) -> usize {
    match v {
        None => 2,
        Some(v) if v < 20.0 => 0,
        Some(v) if v < 40.0 => 1,
        Some(v) if v < 60.0 => 2,
        Some(v) if v < 80.0 => 3,
        _ => 4,
    }
}
pub fn zone_label(v: Option<f64>) -> String {
    const L: [&str; 5] = ["EXTREME OFF", "RISK-OFF", "NEUTRAL", "RISK-ON", "EXTREME ON"];
    tr("positioning", L[zone(v)])
}

/// Value of a series at the last date <= day (not older than max_age_days).
fn at(d: &[NaiveDate], v: &[f64], day: NaiveDate, max_age: i64) -> f64 {
    let i = d.partition_point(|x| *x <= day);
    if i == 0 {
        return f64::NAN;
    }
    if (day - d[i - 1]).num_days() > max_age {
        return f64::NAN;
    }
    v[i - 1]
}

/// Percentile of r[i] within r[i-252 .. i-1] (ties count half), for every i with a full window.
pub fn percentiles(r: &[f64]) -> Vec<f64> {
    let mut out = vec![f64::NAN; r.len()];
    for i in LOOKBACK..r.len() {
        if !r[i].is_finite() {
            continue;
        }
        let (mut below, mut equal, mut n) = (0usize, 0usize, 0usize);
        for &x in &r[i - LOOKBACK..i] {
            if !x.is_finite() {
                continue;
            }
            n += 1;
            if x < r[i] {
                below += 1;
            } else if x == r[i] {
                equal += 1;
            }
        }
        if n >= LOOKBACK / 2 {
            out[i] = (below as f64 + 0.5 * equal as f64) / n as f64 * 100.0;
        }
    }
    out
}

fn change(c: &[f64], n: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; c.len()];
    for i in n..c.len() {
        if c[i - n] > 0.0 {
            out[i] = (c[i] / c[i - n] - 1.0) * 100.0;
        }
    }
    out
}

fn fmt_num(v: f64, d: usize) -> String {
    let s = format!("{:.*}", d, v);
    if s.starts_with('-') && s[1..].chars().all(|c| c == '0' || c == '.') { s[1..].to_string() } else { s }
}
fn signed(v: f64, d: usize) -> String {
    let a = fmt_num(v.abs(), d);
    if a == fmt_num(0.0, d) { a } else if v > 0.0 { format!("+{a}") } else { format!("-{a}") }
}

/// The composite from the eight input series (keys = INPUTS), on `today`'s calendar.
pub fn compute(inp: &HashMap<String, Series>, today: NaiveDate) -> RiskData {
    let mut d = RiskData::default();
    let get = |k: &str| inp.get(k).cloned().unwrap_or_default();
    let (spx, vix, hyg, lqd, aj, hg, gc, btc) = (get("^GSPC"), get("^VIX"), get("HYG"), get("LQD"), get("AUDJPY=X"), get("HG=F"), get("GC=F"), get("BTC-USD"));
    #[derive(Default, Clone)]
    struct R {
        d: Vec<NaiveDate>,
        r: Vec<f64>,
        raw: Vec<f64>,
    }
    let mut reads: Vec<R> = vec![R::default(); 7];
    // vix: inverted level
    for i in 0..vix.c.len() {
        reads[0].d.push(vix.d[i]);
        reads[0].r.push(-vix.c[i]);
        reads[0].raw.push(vix.c[i]);
    }
    // trend: S&P vs 125-day average
    let mut sum = 0.0;
    for i in 0..spx.c.len() {
        sum += spx.c[i];
        if i >= 125 {
            sum -= spx.c[i - 125];
        }
        let v = if i >= 124 { (spx.c[i] / (sum / 125.0) - 1.0) * 100.0 } else { f64::NAN };
        reads[1].d.push(spx.d[i]);
        reads[1].r.push(v);
        reads[1].raw.push(v);
    }
    let ratio20 = |a: &Series, b: &Series| {
        let mut out = R::default();
        let mut rt = vec![];
        for i in 0..a.c.len() {
            let bv = at(&b.d, &b.c, a.d[i], 4);
            if !bv.is_finite() || bv <= 0.0 {
                continue;
            }
            out.d.push(a.d[i]);
            rt.push(a.c[i] / bv);
        }
        out.r = change(&rt, 20);
        out.raw = out.r.clone();
        out
    };
    reads[2] = ratio20(&hyg, &lqd);
    reads[3] = R { d: aj.d.clone(), r: change(&aj.c, 20), raw: change(&aj.c, 20) };
    reads[4] = ratio20(&hg, &gc);
    {
        let g: Vec<f64> = spx.d.iter().map(|day| at(&gc.d, &gc.c, *day, 4)).collect();
        let (rs, rg) = (change(&spx.c, 20), change(&g, 20));
        reads[5].d = spx.d.clone();
        reads[5].r = rs.iter().zip(&rg).map(|(a, b)| if a.is_finite() && b.is_finite() { a - b } else { f64::NAN }).collect();
        reads[5].raw = reads[5].r.clone();
    }
    reads[6] = R { d: btc.d.clone(), r: change(&btc.c, 20), raw: change(&btc.c, 20) };

    let mut pct: Vec<Vec<f64>> = vec![];
    for (k, rd) in reads.iter().enumerate() {
        let p = percentiles(&rd.r);
        let mut c = RiskComponent { id: DEFS[k].0.into(), name: DEFS[k].1.into(), description: DEFS[k].2.into(), ..Default::default() };
        for i in (0..rd.r.len()).rev() {
            if !p[i].is_finite() {
                continue;
            }
            if (today - rd.d[i]).num_days() > 10 {
                break; // too old: treat as unavailable
            }
            c.raw = Some(rd.raw[i]);
            c.percentile = Some(p[i]);
            break;
        }
        c.raw_text = match c.raw {
            Some(r) if k == 0 => fmt_num(r, 1),
            Some(r) if k == 5 => format!("{} pts", signed(r, 2)),
            Some(r) => format!("{}%", signed(r, 2)),
            None => "—".into(),
        };
        d.components.push(c);
        pct.push(p);
    }

    // composite on the S&P 500's trading days, last year (+ 21 days for the 1M comparison)
    let n = spx.d.len();
    let from = n.saturating_sub(LOOKBACK + 22);
    let mut days = vec![];
    let mut comp: Vec<Option<f64>> = vec![];
    for i in from..n {
        let (mut s, mut m) = (0.0, 0);
        for k in 0..7 {
            let v = at(&reads[k].d, &pct[k], spx.d[i], 7);
            if v.is_finite() {
                s += v;
                m += 1;
            }
        }
        days.push(spx.d[i]);
        comp.push(if m > 0 { Some(s / m as f64) } else { None });
    }
    // today's composite uses the components' latest readings (FX and crypto may be newer than the S&P close)
    let ok: Vec<f64> = d.components.iter().filter_map(|c| c.percentile).collect();
    d.available = ok.len();
    if !ok.is_empty() {
        let v = ok.iter().sum::<f64>() / ok.len() as f64;
        d.value = Some(v);
        if let Some(l) = comp.last_mut() {
            *l = Some(v);
        }
    }
    let keep = LOOKBACK.min(days.len());
    d.dates = days[days.len() - keep..].to_vec();
    d.composite = comp[comp.len() - keep..].to_vec();
    if comp.len() > 5 {
        d.week_ago = comp[comp.len() - 1 - 5];
    }
    if comp.len() > 21 {
        d.month_ago = comp[comp.len() - 1 - 21];
    }
    let year_ago = today.checked_sub_months(chrono::Months::new(12)).unwrap_or(today);
    for i in 0..spx.d.len() {
        if spx.d[i] >= year_ago {
            d.spx_dates.push(spx.d[i]);
            d.spx.push(spx.c[i]);
        }
    }
    for i in 0..vix.d.len() {
        if vix.d[i] >= year_ago {
            d.vix_dates.push(vix.d[i]);
            d.vix.push(vix.c[i]);
        }
    }
    if d.value.is_none() {
        d.error = "Yahoo Finance daily closes unavailable".into(); // translated where shown
    }
    d.zone = zone(d.value);
    d.zone_label = zone_label(d.value);
    d
}

fn state() -> &'static Mutex<Option<RiskData>> {
    static S: OnceLock<Mutex<Option<RiskData>>> = OnceLock::new();
    S.get_or_init(Default::default)
}

/// Fetches the inputs (a cached answer younger than ttl is used) and recomputes. Concurrent callers share one load.
pub async fn load(ttl: u64) -> RiskData {
    static L: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    let asked = Utc::now();
    let _g = L.get_or_init(Default::default).lock().await;
    // a load that ended while this caller waited for its turn is this caller's answer too (the page, the background
    // tick and a preload asking at once: one load, one event), as cot::history does
    if let Some(d) = state().lock().clone() {
        if d.updated.map(|u| u >= asked).unwrap_or(false) {
            return d;
        }
    }
    let series = futures::future::join_all(INPUTS.iter().map(|s| dw_market::candles::candles(s, "1d", "5y", Some(ttl)))).await;
    let mut inp = HashMap::new();
    for (k, ser) in INPUTS.iter().zip(series) {
        let mut out = Series::default();
        if ser.ok() {
            for b in &ser.bars {
                let day = dw_market::candles::session_day(&ser.timezone, b.t); // exchange-local session day
                if let Some(&last) = out.d.last() {
                    if last == day {
                        *out.c.last_mut().unwrap() = b.c;
                        continue;
                    }
                    if day < last {
                        continue;
                    }
                }
                out.d.push(day);
                out.c.push(b.c);
            }
        }
        inp.insert(k.to_string(), out);
    }
    let today = Local::now().date_naive();
    let mut d = tokio::task::spawn_blocking(move || compute(&inp, today)).await.unwrap_or_default();
    d.updated = Some(Utc::now());
    *state().lock() = Some(d.clone());
    if d.value.is_some() {
        dw_core::snapshot::save(SNAPSHOT, &d);
    }
    dw_core::events::emit("risk", serde_json::json!({}));
    d
}

const SNAPSHOT: &str = "risk";

/// The index for a page: the last one at once (from memory, else the one kept on disk by the last run or by the
/// background daemon) while a newer one is computed in the background (event `risk` when it is there); computed now
/// only when there is none yet, or when `wait` asks for it.
pub async fn index(ttl: u64, wait: bool) -> serde_json::Value {
    let fresh = |d: &RiskData| d.updated.map(|u| (Utc::now() - u).num_seconds() < ttl as i64).unwrap_or(false);
    let now = state().lock().clone();
    let shown = match now {
        Some(d) if fresh(&d) => return serde_json::to_value(d).unwrap_or_default(),
        Some(d) if !wait && d.value.is_some() => Some(serde_json::to_value(d).unwrap_or_default()),
        Some(_) => None,
        None if !wait => snapshot(),
        None => None,
    };
    match shown {
        Some(v) => {
            dw_core::snapshot::refresh_once("risk", async move {
                load(ttl).await;
            });
            v
        }
        None => serde_json::to_value(load(ttl).await).unwrap_or_default(),
    }
}

/// The index kept on disk (the last run's, or the daemon's), as a page reads it.
pub fn snapshot() -> Option<serde_json::Value> {
    dw_core::snapshot::load(SNAPSHOT).map(|(_, v)| v).filter(|v| v.get("value").map(|x| !x.is_null()).unwrap_or(false))
}

/// The last computed data, without loading.
pub fn current() -> Option<RiskData> {
    state().lock().clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn percentile_ties_and_window() {
        crate::test_env();
        let r: Vec<f64> = (0..300).map(|i| i as f64).collect();
        let p = percentiles(&r);
        assert!(p[251].is_nan());
        assert_eq!(p[252], 100.0); // above all 252 before it
        let flat = vec![1.0; 300];
        assert_eq!(percentiles(&flat)[260], 50.0); // ties count half
        assert_eq!(zone(Some(19.9)), 0);
        assert_eq!(zone(Some(40.0)), 2);
        assert_eq!(zone(Some(80.0)), 4);
        assert_eq!(zone(None), 2);
    }
    #[test]
    fn composite_from_synthetic_series() {
        crate::test_env();
        let today = NaiveDate::from_ymd_opt(2026, 11, 27).unwrap();
        let mut inp = HashMap::new();
        let days: Vec<NaiveDate> = (0..600).rev().map(|k| today - chrono::Duration::days(k)).collect();
        for (k, s) in INPUTS.iter().enumerate() {
            let c: Vec<f64> = (0..600).map(|i| 100.0 + i as f64 * 0.1 * (k as f64 + 1.0)).collect();
            inp.insert(s.to_string(), Series { d: days.clone(), c });
        }
        let d = compute(&inp, today);
        assert_eq!(d.components.len(), 7);
        assert!(d.value.is_some());
        assert_eq!(d.dates.len(), 252);
        // rising VIX = falling appetite: lowest percentile; rising S&P: top of its range
        assert_eq!(d.components[0].percentile, Some(0.0));
        assert_eq!(d.components[0].raw_text, "159.9");
        assert!(d.components[5].raw_text.ends_with(" pts"));
        assert!(d.week_ago.is_some() && d.month_ago.is_some());
    }
}
