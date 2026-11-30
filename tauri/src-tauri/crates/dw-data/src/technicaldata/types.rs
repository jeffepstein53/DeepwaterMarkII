//! Shared types of Data › Technical data (src/technicaldata/TechnicalDataStore.h, Collector.h).
use serde::{Deserialize, Serialize};

/// One closed bar. t = open time, Unix seconds UTC; v base volume, qv quote volume, n trades, tbv / tbqv taker-buy
/// base / quote volume (Binance gives them all: who hit the ask, i.e. aggressive buying).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Kline {
    pub t: i64,
    pub o: f64,
    pub h: f64,
    pub l: f64,
    pub c: f64,
    pub v: f64,
    pub qv: f64,
    pub n: i64,
    pub tbv: f64,
    pub tbqv: f64,
}
impl Kline {
    pub fn ohlcv(t: i64, o: f64, h: f64, l: f64, c: f64, v: f64) -> Kline {
        Kline { t, o, h, l, c, v, ..Default::default() }
    }
}

/// One stored day of footprint (its blob apart: footprint_data).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FpDay {
    /// Unix seconds UTC, midnight
    pub day: i64,
    pub minutes: i32,
    /// aggregate trades, levels stored (all minutes)
    pub trades: i64,
    pub levels: i64,
    /// stored, and the archive's size
    pub bytes: i64,
    pub zip_bytes: i64,
    /// when, Unix ms
    pub built: i64,
}

/// One stored day of a perpetual archive (depth_days, oi_days).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchDay {
    pub day: i64,
    /// depth snapshots, or oi rows
    pub rows: i32,
    pub bytes: i64,
    pub zip_bytes: i64,
    pub built: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncState {
    /// open times of the first and last stored bars (0 = none)
    pub first: i64,
    pub last: i64,
    pub count: i64,
    /// everything from the exchange's first bar to the last closed one is in
    pub history_done: bool,
    /// last write, ms since epoch
    pub updated: i64,
    /// the first day the history was asked from (0 = the exchange's first bar)
    pub start_req: i64,
}

/// bars `from` and `to` stored, between them `missing`
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Gap {
    pub from: i64,
    pub to: i64,
    pub missing: i64,
    pub checked: bool,
}

/// Indicator values of one bar (one per column, NaN = none).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct IndRow {
    pub t: i64,
    /// inside the warm-up: long averages not settled yet
    pub warm: bool,
    pub v: Vec<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IndState {
    pub last: i64,
    pub count: i64,
    pub version: String,
}

/// "1h", 3600, "1h"
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Timeframe {
    pub name: &'static str,
    pub seconds: i32,
    pub binance: &'static str,
}
/// 1m 5m 15m 1h 4h 1D 1W
pub fn timeframes() -> &'static [Timeframe] {
    static T: [Timeframe; 7] = [
        Timeframe { name: "1m", seconds: 60, binance: "1m" },
        Timeframe { name: "5m", seconds: 300, binance: "5m" },
        Timeframe { name: "15m", seconds: 900, binance: "15m" },
        Timeframe { name: "1h", seconds: 3600, binance: "1h" },
        Timeframe { name: "4h", seconds: 14400, binance: "4h" },
        Timeframe { name: "1D", seconds: 86400, binance: "1d" },
        Timeframe { name: "1W", seconds: 604800, binance: "1w" },
    ];
    &T
}
pub fn tf_name(seconds: i32) -> String {
    timeframes().iter().find(|t| t.seconds == seconds).map(|t| t.name.to_string()).unwrap_or_else(|| seconds.to_string())
}
pub fn all_tfs() -> Vec<i32> {
    timeframes().iter().map(|t| t.seconds).collect()
}
/// "BINANCE:BTCUSDT" → "BTCUSDT"
pub fn binance_symbol(market: &str) -> String {
    market.split_once(':').map(|(_, s)| s.to_string()).unwrap_or_default()
}
