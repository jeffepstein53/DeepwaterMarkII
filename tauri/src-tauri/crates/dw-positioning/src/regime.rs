//! Risk regime bias (a widget of the Bias category): which of the eight majors the current risk regime favours.
//!
//! The regime is the composite risk appetite of risk.rs (0–100):
//!   LEVEL = (value − 50) / 50        TREND = clamp(mean(value − week ago, value − month ago) / 20, ±1)
//!   SIGNAL = (LEVEL + TREND) / 2, −1 (deep and deepening risk-off) … +1 (risk-on and rising).
//! Each currency's sensitivity is measured, not assumed: its strength (log price against the seven others, from the
//! seven USD pairs' daily closes on Yahoo Finance) is correlated with the composite over the last year, on overlapping
//! 5-day changes. AUD and NZD usually come out positive (they rise with appetite), JPY and CHF negative.
//!   SCORE = 100 × SIGNAL × correlation / the largest |correlation|; FAVOURED ≥ 15, HURT ≤ −15.
use crate::risk::{self, RiskData};
use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use std::collections::HashMap;

pub const MAJORS: [&str; 8] = ["USD", "EUR", "GBP", "JPY", "CHF", "CAD", "AUD", "NZD"];
/// (Yahoo symbol, currency, +1: the price is the currency in USD, −1: USD in the currency)
pub const PAIRS: [(&str, &str, f64); 7] = [
    ("EURUSD=X", "EUR", 1.0), ("GBPUSD=X", "GBP", 1.0), ("AUDUSD=X", "AUD", 1.0), ("NZDUSD=X", "NZD", 1.0),
    ("JPY=X", "JPY", -1.0), ("CHF=X", "CHF", -1.0), ("CAD=X", "CAD", -1.0),
];
const STEP: usize = 5;
const SHOWN_DAYS: usize = 90;

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegimeRow {
    pub ccy: String,
    /// Correlation of the currency's strength with the risk composite (5-day changes, a year), −1…+1.
    pub correlation: Option<f64>,
    /// Strength move for +10 points of risk appetite, %.
    pub beta: Option<f64>,
    /// −100 (the regime hurts it most) … +100.
    pub score: Option<i32>,
    /// "FAVOURED" | "HURT" | "NEUTRAL" | ""
    pub label: String,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Regime {
    pub value: Option<f64>,
    pub week_ago: Option<f64>,
    pub month_ago: Option<f64>,
    pub zone: usize,
    pub zone_label: String,
    /// "RISING" | "FALLING" | "STEADY" | ""
    pub trend: String,
    pub level: Option<f64>,
    pub trend_score: Option<f64>,
    pub signal: Option<f64>,
    pub rows: Vec<RegimeRow>,
    /// How many 5-day changes the correlations rest on.
    pub samples: usize,
    /// The composite's last SHOWN_DAYS days (for the widget's chart).
    pub dates: Vec<NaiveDate>,
    pub composite: Vec<Option<f64>>,
    pub updated: Option<DateTime<Utc>>,
    /// English; the interface translates it (context "positioning").
    pub error: String,
}

fn corr_beta(x: &[f64], y: &[f64]) -> (f64, f64) {
    let n = x.len() as f64;
    let (mx, my) = (x.iter().sum::<f64>() / n, y.iter().sum::<f64>() / n);
    let (mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0);
    for (a, b) in x.iter().zip(y) {
        sxy += (a - mx) * (b - my);
        sxx += (a - mx) * (a - mx);
        syy += (b - my) * (b - my);
    }
    if sxx <= 0.0 || syy <= 0.0 {
        return (f64::NAN, f64::NAN);
    }
    (sxy / (sxx * syy).sqrt(), sxy / sxx)
}

/// closes: per Yahoo symbol of PAIRS, (day, close) oldest first.
pub fn compute(r: &RiskData, closes: &HashMap<String, Vec<(NaiveDate, f64)>>) -> Regime {
    let mut g = Regime { value: r.value, week_ago: r.week_ago, month_ago: r.month_ago, zone: r.zone, zone_label: r.zone_label.clone(), updated: r.updated, ..Default::default() };
    let n = r.dates.len();
    g.dates = r.dates[n.saturating_sub(SHOWN_DAYS)..].to_vec();
    g.composite = r.composite[n.saturating_sub(SHOWN_DAYS)..].to_vec();
    if let Some(v) = r.value {
        let level = (v - 50.0) / 50.0;
        let ds: Vec<f64> = [r.week_ago, r.month_ago].iter().flatten().map(|p| v - p).collect();
        let trend = if ds.is_empty() { 0.0 } else { (ds.iter().sum::<f64>() / ds.len() as f64 / 20.0).clamp(-1.0, 1.0) };
        g.level = Some(level);
        g.trend_score = Some(trend);
        g.signal = Some((level + trend) / 2.0);
        g.trend = match r.month_ago.or(r.week_ago) {
            Some(p) if v - p >= 5.0 => "RISING",
            Some(p) if v - p <= -5.0 => "FALLING",
            Some(_) => "STEADY",
            None => "",
        }
        .into();
    } else {
        g.error = if r.error.is_empty() { "The risk index is not computed yet.".into() } else { r.error.clone() };
    }
    // each currency's strength (log price vs the 8 currencies' mean) on the composite's days
    let price_on = |sym: &str, d: NaiveDate| -> Option<f64> {
        let s = closes.get(sym)?;
        let i = s.partition_point(|(x, _)| *x <= d);
        (i > 0).then(|| s[i - 1]).filter(|(x, _)| (d - *x).num_days() <= 4).map(|(_, c)| c).filter(|c| *c > 0.0)
    };
    let mut days = vec![];
    let mut strength: Vec<[f64; 8]> = vec![];
    let mut risk_v = vec![];
    for (d, c) in r.dates.iter().zip(&r.composite) {
        let Some(c) = c else { continue };
        let mut lp = [0.0; 8]; // USD = 0
        let mut ok = true;
        for (sym, ccy, sign) in PAIRS {
            match price_on(sym, *d) {
                Some(p) => lp[MAJORS.iter().position(|m| *m == ccy).unwrap()] = sign * p.ln(),
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if !ok {
            continue;
        }
        let mean = lp.iter().sum::<f64>() / 8.0;
        days.push(*d);
        strength.push(lp.map(|x| x - mean));
        risk_v.push(*c);
    }
    if days.len() <= STEP + 20 {
        if g.error.is_empty() {
            g.error = "Not enough currency closes to measure the sensitivities yet.".into();
        }
        g.rows = MAJORS.iter().map(|c| RegimeRow { ccy: c.to_string(), ..Default::default() }).collect();
        return g;
    }
    let dr: Vec<f64> = (STEP..risk_v.len()).map(|i| risk_v[i] - risk_v[i - STEP]).collect();
    g.samples = dr.len();
    let mut rows: Vec<RegimeRow> = MAJORS
        .iter()
        .enumerate()
        .map(|(k, c)| {
            let ds: Vec<f64> = (STEP..strength.len()).map(|i| (strength[i][k] - strength[i - STEP][k]) * 100.0).collect();
            let (rho, beta) = corr_beta(&dr, &ds);
            RegimeRow { ccy: c.to_string(), correlation: rho.is_finite().then_some(rho), beta: beta.is_finite().then_some(beta * 10.0), score: None, label: String::new() }
        })
        .collect();
    let top = rows.iter().filter_map(|r| r.correlation).map(f64::abs).fold(0.0, f64::max);
    if let Some(sig) = g.signal {
        for r in &mut rows {
            if let (Some(rho), true) = (r.correlation, top > 0.0) {
                let s = (100.0 * sig * rho / top).round() as i32;
                r.score = Some(s);
                r.label = (if s >= 15 { "FAVOURED" } else if s <= -15 { "HURT" } else { "NEUTRAL" }).into();
            }
        }
    }
    g.rows = rows;
    g
}

/// The risk index (loaded as risk.index does) and the seven USD pairs' daily closes over two years.
pub async fn load(ttl: u64) -> Regime {
    let r = match risk::current().filter(|d| d.updated.map(|u| (Utc::now() - u).num_seconds() < ttl as i64).unwrap_or(false)) {
        Some(d) => d,
        None => risk::load(ttl).await,
    };
    let series = futures::future::join_all(PAIRS.iter().map(|(s, _, _)| dw_market::candles::candles(s, "1d", "2y", Some(ttl)))).await;
    let mut closes = HashMap::new();
    for ((sym, _, _), ser) in PAIRS.iter().zip(series) {
        let mut out: Vec<(NaiveDate, f64)> = vec![];
        if ser.ok() {
            for b in &ser.bars {
                let day = dw_market::candles::session_day(&ser.timezone, b.t);
                match out.last_mut() {
                    Some(last) if last.0 == day => last.1 = b.c,
                    Some(last) if day < last.0 => {}
                    _ => out.push((day, b.c)),
                }
            }
        }
        closes.insert(sym.to_string(), out);
    }
    tokio::task::spawn_blocking(move || compute(&r, &closes)).await.unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    #[test]
    fn sensitivities_follow_the_data() {
        crate::test_env();
        let today = NaiveDate::from_ymd_opt(2026, 11, 27).unwrap();
        let days: Vec<NaiveDate> = (0..300).rev().map(|k| today - Duration::days(k)).collect();
        // the composite swings; AUD follows it, JPY moves against it, the others drift
        let comp: Vec<f64> = (0..300).map(|i| 50.0 + 30.0 * ((i as f64) / 9.0).sin()).collect();
        let mut closes = HashMap::new();
        for (sym, ccy, sign) in PAIRS {
            let s: Vec<(NaiveDate, f64)> = days
                .iter()
                .enumerate()
                .map(|(i, d)| {
                    let x = match ccy { "AUD" => 0.002 * comp[i], "JPY" => -0.002 * comp[i], _ => 0.0001 * i as f64 };
                    // the price of the pair: currency in USD (sign +1) or its inverse
                    (*d, (sign * x).exp())
                })
                .collect();
            closes.insert(sym.to_string(), s);
        }
        let r = RiskData { dates: days.clone(), composite: comp.iter().map(|v| Some(*v)).collect(), value: Some(75.0), week_ago: Some(65.0), month_ago: Some(55.0), ..Default::default() };
        let g = compute(&r, &closes);
        assert!(g.error.is_empty(), "{}", g.error);
        assert_eq!(g.trend, "RISING");
        let row = |c: &str| g.rows.iter().find(|r| r.ccy == c).unwrap().clone();
        assert!(row("AUD").correlation.unwrap() > 0.9);
        assert!(row("JPY").correlation.unwrap() < -0.9);
        // risk-on and rising: AUD favoured, JPY hurt
        assert_eq!(row("AUD").label, "FAVOURED");
        assert_eq!(row("JPY").label, "HURT");
        assert!(row("AUD").score.unwrap() > 50 && row("JPY").score.unwrap() < -50);
        assert_eq!(g.dates.len(), SHOWN_DAYS);
        // no closes: the rows are there, empty, with a reason
        let g = compute(&r, &HashMap::new());
        assert_eq!(g.rows.len(), 8);
        assert!(g.rows.iter().all(|r| r.score.is_none()));
        assert!(!g.error.is_empty());
    }
}
