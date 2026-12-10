//! Shared value types of the pure computing layer (port of src/charts/core/Types.h; Charts tab, port of
//! quant-terminal, MIT, Copyright (c) 2026 Lewis Jackson — see docs/charts/NOTICE.md). No network, deterministic.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// One OHLCV bar. time = Unix seconds, UTC, start of the bar (as quant-terminal's bars).
/// A NaN price or volume goes out as JSON `null` (renko/kagi bricks, indicator warm-up), so `null` reads back as NaN.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Bar {
    pub time: i64,
    #[serde(deserialize_with = "nan_if_null")]
    pub open: f64,
    #[serde(deserialize_with = "nan_if_null")]
    pub high: f64,
    #[serde(deserialize_with = "nan_if_null")]
    pub low: f64,
    #[serde(deserialize_with = "nan_if_null")]
    pub close: f64,
    #[serde(default, deserialize_with = "nan_if_null")]
    pub volume: f64,
}
fn nan_if_null<'de, D: serde::Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    Ok(Option::<f64>::deserialize(d)?.unwrap_or(f64::NAN))
}
pub type Bars = Vec<Bar>;

/// A numeric series aligned with Bars; NaN = no value (JS NaN / undefined / null).
pub type Series = Vec<f64>;

pub const NAN: f64 = f64::NAN;

/// JS Number.isFinite.
#[inline]
pub fn is_num(v: f64) -> bool {
    v.is_finite()
}

/// double → int for indexes and counts: clamped to ±1e9 first (NaN gives `nan_value`).
#[inline]
pub fn clamp_to_int(v: f64, nan_value: i64) -> i64 {
    if v.is_nan() {
        nan_value
    } else {
        v.clamp(-1e9, 1e9) as i64
    }
}
/// The same for times in ms or s: ±9e18.
#[inline]
pub fn clamp_to_int64(v: f64, nan_value: i64) -> i64 {
    if v.is_nan() {
        nan_value
    } else {
        v.clamp(-9e18, 9e18) as i64
    }
}

/// Indicator / strategy parameters: the same JSON objects quant-terminal passes around ({length: 14, source: "close"}).
/// (serde_json's map keeps its keys sorted, as Qt's QJsonObject.)
pub type Params = Map<String, Value>;

/// Qt's QString::toDouble on a trimmed text (None when it is not a number).
pub fn parse_number(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    let l = t.to_ascii_lowercase();
    match l.as_str() {
        "inf" | "+inf" | "infinity" | "+infinity" => return Some(f64::INFINITY),
        "-inf" | "-infinity" => return Some(f64::NEG_INFINITY),
        "nan" => return Some(f64::NAN),
        _ => {}
    }
    t.parse::<f64>().ok()
}

/// charts::num: a number param (bool → 1/0, numeric text → its number), `def` otherwise.
pub fn num(p: &Params, k: &str, def: f64) -> f64 {
    num_of(p.get(k), def)
}
pub fn num_of(v: Option<&Value>, def: f64) -> f64 {
    match v {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(def),
        Some(Value::Bool(b)) => {
            if *b {
                1.0
            } else {
                0.0
            }
        }
        Some(Value::String(s)) => parse_number(s).unwrap_or(def),
        _ => def,
    }
}
pub fn inum(p: &Params, k: &str, def: i64) -> i64 {
    let d = num(p, k, NAN);
    if is_num(d) {
        d as i64
    } else {
        def
    }
}
/// charts::str: text param (a number is written as Qt's QString::number does).
pub fn str_of(p: &Params, k: &str, def: &str) -> String {
    match p.get(k) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => qt_number(n.as_f64().unwrap_or(0.0)),
        _ => def.to_string(),
    }
}

/// Qt's QString::number(double) ('g', 6 significant digits).
pub fn qt_number(v: f64) -> String {
    if v.is_nan() {
        return "nan".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "inf".into() } else { "-inf".into() };
    }
    if v == 0.0 {
        return "0".into();
    }
    let exp = v.abs().log10().floor() as i32;
    let p = 6;
    if exp < -5 || exp >= p {
        // scientific with up to 6 significant digits, trailing zeros removed, exponent at least two digits
        let s = format!("{:.*e}", (p - 1) as usize, v);
        let (mant, e) = s.split_once('e').unwrap_or((&s, "0"));
        let mant = if mant.contains('.') { mant.trim_end_matches('0').trim_end_matches('.') } else { mant };
        let ev: i32 = e.parse().unwrap_or(0);
        format!("{mant}e{}{:02}", if ev < 0 { '-' } else { '+' }, ev.abs())
    } else {
        let decimals = (p - 1 - exp).max(0) as usize;
        let s = format!("{:.*}", decimals, v);
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            s
        }
    }
}

/// A JSON number (NaN and infinities become null, as QJsonDocument writes them). Whole numbers are written without a
/// fraction (JSON.stringify(2) is "2"), so they compare equal to a parsed "2".
pub fn jnum(v: f64) -> Value {
    if v.is_finite() && v.fract() == 0.0 && v.abs() < 9.007_199_254_740_992e15 {
        return Value::from(v as i64);
    }
    serde_json::Number::from_f64(v).map(Value::Number).unwrap_or(Value::Null)
}

/// Two JSON values equal as JSON (numbers by value: 2 == 2.0).
pub fn json_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| json_eq(p, q)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).map(|w| json_eq(v, w)).unwrap_or(false)),
        _ => a == b,
    }
}

#[cfg(test)]
mod bar_tests {
    use super::*;

    #[test]
    fn a_bar_reads_null_as_nan_and_a_missing_volume_as_zero() {
        // what the UI sends back for renko bricks (volume NaN → null) and for an indicator on an indicator (warm-up)
        let b: Bar = serde_json::from_str(r#"{"time":1,"open":null,"high":2,"low":1,"close":1.5,"volume":null}"#).unwrap();
        assert!(b.open.is_nan() && b.volume.is_nan());
        assert_eq!((b.high, b.low, b.close), (2.0, 1.0, 1.5));
        let b: Bar = serde_json::from_str(r#"{"time":1,"open":1,"high":2,"low":1,"close":1.5}"#).unwrap();
        assert_eq!(b.volume, 0.0);
        let round: Bar = serde_json::from_str(&serde_json::to_string(&Bar { volume: NAN, ..b }).unwrap()).unwrap();
        assert!(round.volume.is_nan());
    }
}
