//! Data › Technical data, the perpetual's order book and positioning history (port of src/technicaldata/PerpArchive),
//! from Binance's public daily archives of the USD-M perpetual (data.binance.vision, futures/um):
//!   bookDepth  every ~30 s, the cumulative order book depth (base asset) from the price out to ±0.2 %, ±1 … ±5 %. From
//!              2023-01-01; ±0.2 % only on later days (missing bands are NaN). CSV "timestamp,percentage,depth,notional".
//!   metrics    every 5 minutes: open interest (base and USD), top traders' long/short ratio by accounts and by
//!              positions, all accounts' long/short ratio, takers' buy/sell volume ratio. From 2020-09-01 (the first
//!              months list each row twice: kept once).
//! Pure (no network, no database).
use super::footprint::{q_compress, q_uncompress};
use chrono::NaiveDate;
use dw_charts::core::flow::ticks::parse_decimal_prefix;
use serde::Serialize;
use std::collections::BTreeMap;

/// The bands, in this order everywhere: bids −5 … −0.2 %, asks +0.2 … +5 %.
pub const BANDS: usize = 12;
pub fn band_percents() -> &'static [f64; BANDS] {
    &[-5.0, -4.0, -3.0, -2.0, -1.0, -0.2, 0.2, 1.0, 2.0, 3.0, 4.0, 5.0]
}
/// None if not one of them
pub fn band_of(percent: f64) -> Option<usize> {
    band_percents().iter().position(|b| (b - percent).abs() < 1e-9)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DepthSample {
    /// Unix seconds UTC
    pub t: i64,
    /// cumulative base quantity per band (NaN: the file has no such band then)
    pub depth: [f32; BANDS],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OiRow {
    /// Unix seconds UTC (on the 5-minute grid)
    pub t: i64,
    /// open interest, base asset and USD
    #[serde(serialize_with = "crate::ser_f64")]
    pub oi: f64,
    #[serde(serialize_with = "crate::ser_f64")]
    pub oi_value: f64,
    /// top traders' long/short ratio, by accounts
    #[serde(serialize_with = "crate::ser_f64")]
    pub top_accounts: f64,
    /// top traders' long/short ratio, by positions
    #[serde(serialize_with = "crate::ser_f64")]
    pub top_positions: f64,
    /// all accounts' long/short ratio
    #[serde(serialize_with = "crate::ser_f64")]
    pub accounts: f64,
    /// takers' buy / sell volume
    #[serde(serialize_with = "crate::ser_f64")]
    pub taker_ratio: f64,
}

fn path(kind: &str, symbol: &str, day: NaiveDate) -> String {
    format!("https://data.binance.vision/data/futures/um/daily/{kind}/{symbol}/{symbol}-{kind}-{}.zip", day.format("%Y-%m-%d"))
}
pub fn depth_url(symbol: &str, day: NaiveDate) -> String {
    path("bookDepth", symbol, day)
}
pub fn metrics_url(symbol: &str, day: NaiveDate) -> String {
    path("metrics", symbol, day)
}
pub fn first_depth_day() -> NaiveDate {
    NaiveDate::from_ymd_opt(2023, 1, 1).unwrap()
}
pub fn first_metrics_day() -> NaiveDate {
    NaiveDate::from_ymd_opt(2020, 9, 1).unwrap()
}

// days since 1970-01-01 of a civil date (Howard Hinnant's algorithm)
fn days_from_civil(mut y: i64, m: i64, d: i64) -> i64 {
    y -= (m <= 2) as i64;
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}
/// "2026-11-18 00:00:07" → Unix seconds; None if it isn't that
fn time_of(b: &[u8]) -> Option<i64> {
    if b.len() != 19 || b[4] != b'-' || b[7] != b'-' || b[10] != b' ' || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let num = |at: usize, n: usize| -> Option<i64> {
        let mut v = 0i64;
        for c in &b[at..at + n] {
            if !c.is_ascii_digit() {
                return None;
            }
            v = v * 10 + (c - b'0') as i64;
        }
        Some(v)
    };
    let (y, mo, d, h, mi, s) = (num(0, 4)?, num(5, 2)?, num(8, 2)?, num(11, 2)?, num(14, 2)?, num(17, 2)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || s > 60 {
        return None;
    }
    Some(days_from_civil(y, mo, d) * 86400 + h * 3600 + mi * 60 + s)
}
fn real(s: &[u8]) -> Option<f64> {
    let (d, used) = parse_decimal_prefix(s);
    if !d.ok || used != s.len() {
        return None;
    }
    Some(d.to_f64())
}
/// The lines of a CSV and their comma-separated fields (no quoting in Binance's files).
fn each_line(csv: &[u8], mut f: impl FnMut(&[&[u8]])) {
    for line in csv.split(|&c| c == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.is_empty() {
            continue;
        }
        let fields: Vec<&[u8]> = line.splitn(10, |&c| c == b',').take(9).collect();
        f(&fields);
    }
}

/// CSV → rows of that day (UTC, [day_start, day_start + 86400)); bad: lines that could not be read.
pub fn parse_depth(csv: &[u8], day_start: i64) -> (Vec<DepthSample>, i32) {
    let mut by: BTreeMap<i64, DepthSample> = BTreeMap::new();
    let mut bad = 0;
    each_line(csv, |f| {
        if !f.is_empty() && !f[0].first().map(|c| c.is_ascii_digit()).unwrap_or(false) {
            return; // the header
        }
        let t = if f.len() >= 3 { time_of(f[0]) } else { None };
        let (Some(t), Some(pct), Some(depth)) = (t, f.get(1).and_then(|x| real(x)), f.get(2).and_then(|x| real(x))) else {
            bad += 1;
            return;
        };
        let Some(b) = band_of(pct) else {
            bad += 1;
            return;
        };
        if t < day_start || t >= day_start + 86400 {
            bad += 1;
            return;
        }
        let s = by.entry(t).or_insert(DepthSample { t, depth: [f32::NAN; BANDS] });
        s.depth[b] = depth as f32;
    });
    (by.into_values().collect(), bad)
}

pub fn parse_metrics(csv: &[u8], day_start: i64) -> (Vec<OiRow>, i32) {
    let mut by: BTreeMap<i64, OiRow> = BTreeMap::new();
    let mut bad = 0;
    each_line(csv, |f| {
        if !f.is_empty() && !f[0].first().map(|c| c.is_ascii_digit()).unwrap_or(false) {
            return;
        }
        let t = if f.len() >= 8 { time_of(f[0]) } else { None };
        // empty ratio fields happen in some early files: NaN, the row kept
        let opt = |i: usize| -> Option<f64> {
            let x = f.get(i)?;
            if x.is_empty() {
                Some(f64::NAN)
            } else {
                real(x)
            }
        };
        let row = (|| {
            let t = t?;
            Some(OiRow { t, oi: real(f[2])?, oi_value: real(f[3])?, top_accounts: opt(4)?, top_positions: opt(5)?, accounts: opt(6)?, taker_ratio: opt(7)? })
        })();
        match row {
            Some(r) if r.t >= day_start && r.t < day_start + 86400 => {
                by.insert(r.t, r);
            }
            _ => bad += 1,
        }
    });
    (by.into_values().collect(), bad)
}

/// v1, little-endian: "PDD1", u32 n, u32 seconds of the day [n], then band by band f32 depth [n]; qCompress.
pub fn encode_depth(s: &[DepthSample]) -> Vec<u8> {
    let mut b: Vec<u8> = Vec::with_capacity(8 + s.len() * (4 + 4 * BANDS));
    b.extend_from_slice(b"PDD1");
    b.extend_from_slice(&(s.len() as u32).to_le_bytes());
    for x in s {
        b.extend_from_slice(&(x.t.rem_euclid(86400) as u32).to_le_bytes());
    }
    for k in 0..BANDS {
        for x in s {
            b.extend_from_slice(&x.depth[k].to_bits().to_le_bytes());
        }
    }
    q_compress(&b)
}
pub fn decode_depth(blob: &[u8], day_start: i64) -> Option<Vec<DepthSample>> {
    let raw = q_uncompress(blob);
    if raw.len() < 8 || &raw[..4] != b"PDD1" {
        return None;
    }
    let n = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]) as usize;
    if n > 86400 || 8 + n * 4 * (1 + BANDS) != raw.len() {
        return None;
    }
    let u = |i: usize| u32::from_le_bytes([raw[i], raw[i + 1], raw[i + 2], raw[i + 3]]);
    let mut out: Vec<DepthSample> = (0..n).map(|i| DepthSample { t: day_start + u(8 + i * 4) as i64, depth: [f32::NAN; BANDS] }).collect();
    let mut q = 8 + n * 4;
    for k in 0..BANDS {
        for x in out.iter_mut() {
            x.depth[k] = f32::from_bits(u(q));
            q += 4;
        }
    }
    Some(out)
}

/// bid / (bid + ask) out to a band (0.5 = balanced), from the pair of bands ±p. ask_band 6 … 11; NaN without both sides
pub fn imbalance(s: &DepthSample, ask_band: usize) -> f64 {
    if !(BANDS / 2..BANDS).contains(&ask_band) {
        return f64::NAN;
    }
    let ask = s.depth[ask_band] as f64;
    let bid = s.depth[BANDS - 1 - ask_band] as f64;
    if !ask.is_finite() || !bid.is_finite() || bid + ask <= 0.0 {
        return f64::NAN;
    }
    bid / (bid + ask)
}
