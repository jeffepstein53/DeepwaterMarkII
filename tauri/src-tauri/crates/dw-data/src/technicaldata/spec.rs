//! What Data › Technical data records for one pair (port of src/technicaldata/TechnicalDataSpec): which timeframes, from
//! which day, and which indicators. Kept as JSON in technical-data.sqlite's pairs table, one row a pair:
//!   {"timeframes": [60, 300, …], "start": 0, "indicators": [{"id": "rsi", "params": {"length": 14}}, …]}
//!   - start: Unix seconds UTC of the first bar wanted, 0 = the pair's first day on the exchange.
//!   - indicators: any Charts indicator (dw_charts::core::ind, the one engine) with its settings; each gives one column
//!     per output kept ("outputs", all when absent). "running": true marks a running sum (OBV) carried over from the
//!     bar before a piece; "tfs" lists the timeframes it is stored on when not all.
//! Column names: the indicator, its first number, its other settings when not the default, then the output unless it
//! is "value": rsi7, rsi7_ma, ema100_hl2, bb20_mult2p5_upper. The first pair, BINANCE:BTCUSDT, gets default_spec():
//! the seven timeframes, the whole history and the 23 columns it had before pairs could be chosen.
//!
//! An indicator is only accepted when check_indicator() finds, by computing it, that it can be stored as a series: it
//! never looks ahead, and computed from OVERLAP bars before a piece it gives the whole series' values (or them plus a
//! constant: a running sum, carried over).
use super::indicators::{indicator_columns, IndColumn, OVERLAP, WARMUP};
use super::qtjson;
use super::types::{timeframes, tf_name};
use dw_charts::core::ind;
use dw_charts::core::{Bar, Params};
use dw_core::i18n::{tr, trf};
use parking_lot::Mutex;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct IndSpec {
    /// Charts indicator, e.g. "rsi"
    pub id: String,
    /// its settings (missing ones: the indicator's defaults)
    pub params: Params,
    /// a running sum from the first bar (OBV): carried over between pieces
    pub running: bool,
    /// stored on these timeframes only; empty = every timeframe of the pair
    pub tfs: Vec<i32>,
    /// the outputs stored (keys); empty = all of them
    pub outputs: Vec<String>,
}
impl IndSpec {
    pub fn new(id: &str, params: Value) -> IndSpec {
        IndSpec { id: id.into(), params: params.as_object().cloned().unwrap_or_default(), ..Default::default() }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PairSpec {
    /// seconds, in timeframes() order
    pub timeframes: Vec<i32>,
    /// Unix seconds UTC; 0 = from the exchange's first bar
    pub start: i64,
    pub indicators: Vec<IndSpec>,
    /// collection paused (kept as the store has it when the spec is saved)
    pub paused: bool,
    /// footprint history: the markets ("spot", "perp") whose 1-minute footprint is built from Binance's daily archives,
    /// from this day (Unix s, 0 = each market's first archive)
    pub footprint: Vec<String>,
    pub footprint_start: i64,
    /// the perpetual's bookDepth (from 2023-01-01) and metrics (open interest, from 2020-09-01)
    pub depth: bool,
    pub open_interest: bool,
    /// the live order book kept in memory while Deepwater runs, never written to disk
    pub live_book: bool,
}
impl PairSpec {
    pub fn valid(&self) -> bool {
        !self.timeframes.is_empty()
    }
    pub fn of(timeframes: Vec<i32>, start: i64, indicators: Vec<IndSpec>) -> PairSpec {
        PairSpec { timeframes, start, indicators, ..Default::default() }
    }
}

#[cfg(test)]
fn p(v: Value) -> Params {
    v.as_object().cloned().unwrap_or_default()
}
/// the 23 columns BTCUSDT had before pairs could be chosen, as indicator settings
fn default_indicators() -> Vec<IndSpec> {
    let mut v = vec![];
    for n in [20, 50, 200] {
        v.push(IndSpec::new("sma", json!({ "length": n })));
    }
    for n in [20, 50, 200] {
        v.push(IndSpec::new("ema", json!({ "length": n })));
    }
    v.push(IndSpec::new("bb", json!({"length": 20, "mult": 2})));
    v.push(IndSpec::new("bbpb", json!({"length": 20, "mult": 2})));
    v.push(IndSpec::new("bbw", json!({"length": 20, "mult": 2})));
    v.push(IndSpec::new("rsi", json!({"length": 14})));
    v.push(IndSpec::new("macd", json!({"fast": 12, "slow": 26, "signal": 9})));
    v.push(IndSpec::new("atr", json!({"length": 14})));
    v.push(IndSpec::new("dmi", json!({"diLength": 14, "adxSmoothing": 14})));
    v.push(IndSpec::new("stoch", json!({"k": 14, "smoothK": 1, "d": 3})));
    let mut obv = IndSpec::new("obv", json!({}));
    obv.running = true;
    v.push(obv);
    v.push(IndSpec::new("vwap", json!({"source": "hlc3", "anchor": "day"})));
    v
}

pub fn default_spec() -> PairSpec {
    PairSpec::of(timeframes().iter().map(|t| t.seconds).collect(), 0, default_indicators())
}
/// a forex pair: 5m to 1W from Dukascopy's first day, the same 23 columns
pub fn default_forex_spec() -> PairSpec {
    PairSpec::of(vec![300, 900, 3600, 14400, 86400, 604800], 0, default_indicators())
}
/// forex: 4h, 1D and 1W are made from the stored hours, so 1h comes with any of them
pub fn with_forex_hours(mut s: PairSpec) -> PairSpec {
    let derived = s.timeframes.iter().any(|&t| t > 3600);
    if derived && !s.timeframes.contains(&3600) {
        s.timeframes = timeframes().iter().map(|t| t.seconds).filter(|&x| s.timeframes.contains(&x) || x == 3600).collect();
    }
    s
}

fn to_f(v: Option<&Value>, def: f64) -> f64 {
    match v {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(def),
        _ => def,
    }
}
fn to_i(v: &Value) -> i32 {
    to_f(Some(v), 0.0) as i32
}

pub fn ind_to_json(i: &IndSpec) -> Value {
    let mut o = Map::new();
    o.insert("id".into(), Value::String(i.id.clone()));
    o.insert("params".into(), Value::Object(i.params.clone()));
    if i.running {
        o.insert("running".into(), Value::Bool(true));
    }
    if !i.tfs.is_empty() {
        o.insert("tfs".into(), json!(i.tfs));
    }
    if !i.outputs.is_empty() {
        o.insert("outputs".into(), json!(i.outputs));
    }
    Value::Object(o)
}
pub fn ind_from_json(o: &Value) -> IndSpec {
    IndSpec {
        id: o.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        params: o.get("params").and_then(|v| v.as_object()).cloned().unwrap_or_default(),
        running: o.get("running").and_then(|v| v.as_bool()).unwrap_or(false),
        tfs: o.get("tfs").and_then(|v| v.as_array()).map(|a| a.iter().map(to_i).collect()).unwrap_or_default(),
        outputs: o.get("outputs").and_then(|v| v.as_array()).map(|a| a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default(),
    }
}
pub fn spec_from_json(o: &Value) -> PairSpec {
    let mut s = PairSpec::default();
    let want: Vec<i32> = o.get("timeframes").and_then(|v| v.as_array()).map(|a| a.iter().map(to_i).collect()).unwrap_or_default();
    s.timeframes = timeframes().iter().map(|t| t.seconds).filter(|x| want.contains(x)).collect();
    s.start = to_f(o.get("start"), 0.0) as i64;
    s.paused = o.get("paused").and_then(|v| v.as_bool()).unwrap_or(false);
    let fp = o.get("footprint").cloned().unwrap_or(Value::Null);
    let venues: Vec<String> = fp.get("venues").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    for v in ["spot", "perp"] {
        if venues.iter().any(|x| x == v) {
            s.footprint.push(v.into());
        }
    }
    s.footprint_start = to_f(fp.get("start"), 0.0) as i64;
    let perp = o.get("perp").cloned().unwrap_or(Value::Null);
    s.depth = perp.get("depth").and_then(|v| v.as_bool()).unwrap_or(false);
    s.open_interest = perp.get("oi").and_then(|v| v.as_bool()).unwrap_or(false);
    s.live_book = o.get("liveBook").and_then(|v| v.as_bool()).unwrap_or(false);
    for v in o.get("indicators").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
        let i = ind_from_json(&v);
        if !i.id.is_empty() {
            s.indicators.push(i);
        }
    }
    s
}
pub fn spec_to_json(s: &PairSpec) -> Value {
    let mut o = Map::new();
    o.insert("timeframes".into(), json!(s.timeframes));
    o.insert("start".into(), json!(s.start));
    o.insert("indicators".into(), Value::Array(s.indicators.iter().map(ind_to_json).collect()));
    if s.paused {
        o.insert("paused".into(), Value::Bool(true));
    }
    if !s.footprint.is_empty() {
        o.insert("footprint".into(), json!({"venues": s.footprint, "start": s.footprint_start}));
    }
    if s.depth || s.open_interest {
        let mut perp = Map::new();
        if s.depth {
            perp.insert("depth".into(), Value::Bool(true));
        }
        if s.open_interest {
            perp.insert("oi".into(), Value::Bool(true));
        }
        o.insert("perp".into(), Value::Object(perp));
    }
    if s.live_book {
        o.insert("liveBook".into(), Value::Bool(true));
    }
    Value::Object(o)
}

/// the indicator's settings with its defaults filled in (what it is computed with)
pub fn full_params(id: &str, params: &Params) -> Params {
    let mut out = ind::defaults(id);
    for (k, v) in params {
        out.insert(k.clone(), v.clone());
    }
    out
}

fn numeric(kind: &str) -> bool {
    kind == "int" || kind == "float"
}
/// QString::number(v, 'g', 10) with '.' → 'p' and '-' → 'm'
fn num_text(v: f64) -> String {
    g10(v).replace('.', "p").replace('-', "m")
}
/// printf %.10g
pub fn g10(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    if !v.is_finite() {
        return if v.is_nan() { "nan".into() } else if v > 0.0 { "inf".into() } else { "-inf".into() };
    }
    let s = format!("{:.9e}", v);
    let (mant, exp) = s.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap_or(0);
    if exp < -4 || exp >= 10 {
        let m = mant.trim_end_matches('0').trim_end_matches('.');
        return format!("{m}e{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs());
    }
    let dec = (9 - exp).max(0) as usize;
    let f = format!("{:.*}", dec, v);
    if f.contains('.') {
        f.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        f
    }
}
fn clean(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '_').collect()
}
fn variant_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.as_f64().map(|d| qtjson::number(d)).unwrap_or_default(),
        _ => String::new(),
    }
}
/// QJsonValue's sameValue of the Qt code (a number and a numeric text compare as numbers, one way)
fn same_value(a: &Value, b: &Value) -> bool {
    if a.is_number() || b.is_number() {
        let ad = a.as_f64().unwrap_or(f64::NAN);
        let bd = b.as_f64().unwrap_or(f64::NAN);
        return ad == bd || (a.is_string() && a.as_str().and_then(|s| s.trim().parse::<f64>().ok()).unwrap_or(f64::NAN) == bd);
    }
    a == b
}
fn same_params(id: &str, a: &Params, b: &Params) -> bool {
    let x = full_params(id, a);
    let y = full_params(id, b);
    let xk: Vec<&String> = x.keys().collect();
    let yk: Vec<&String> = y.keys().collect();
    if xk != yk {
        return false;
    }
    x.iter().all(|(k, v)| same_value(v, &y[k]))
}
fn value_f(v: &Value) -> f64 {
    match v {
        Value::String(s) => s.trim().parse::<f64>().unwrap_or(0.0),
        _ => v.as_f64().unwrap_or(0.0),
    }
}

/// the columns of one indicator, named as the table stores them ("rsi14", "ema100", "bb_upper")
pub fn columns_of_ind(i: &IndSpec) -> Vec<IndColumn> {
    let mut out = vec![];
    // the columns BTCUSDT had: their names and settings as they were
    for c in indicator_columns() {
        if c.id == i.id && same_params(&i.id, &c.params, &i.params) && (i.outputs.is_empty() || i.outputs.contains(&c.output)) {
            let mut x = c.clone();
            x.running = i.running || c.id == "obv";
            x.tfs = i.tfs.clone();
            out.push(x);
        }
    }
    if !out.is_empty() {
        return out;
    }
    let Some(d) = ind::by_id(&i.id) else { return out };
    let full = full_params(&i.id, &i.params);
    let mut base = clean(&i.id);
    let mut first = true;
    for inp in &d.inputs {
        if inp.kind == "time" {
            continue;
        }
        let v = full.get(&inp.key).cloned().unwrap_or(Value::Null);
        let x = value_f(&v);
        if numeric(&inp.kind) && first {
            base += &num_text(x);
            first = false;
            continue;
        }
        if same_value(&v, &inp.def) {
            continue;
        }
        base += "_";
        base += &if numeric(&inp.kind) { format!("{}{}", clean(&inp.key), num_text(x)) } else { clean(&variant_text(&v)) };
    }
    for o in &d.outputs {
        if !i.outputs.is_empty() && !i.outputs.contains(&o.key) {
            continue;
        }
        out.push(IndColumn {
            name: if d.outputs.len() > 1 && o.key != "value" { format!("{base}_{}", clean(&o.key)) } else { base.clone() },
            id: i.id.clone(),
            params: i.params.clone(),
            output: o.key.clone(),
            intraday_only: false,
            running: i.running,
            tfs: i.tfs.clone(),
        });
    }
    out
}
/// the columns of a pair (a name once)
pub fn columns_of(s: &PairSpec) -> Vec<IndColumn> {
    let mut out: Vec<IndColumn> = vec![];
    for i in &s.indicators {
        for c in columns_of_ind(i) {
            if !out.iter().any(|x| x.name == c.name) {
                out.push(c);
            }
        }
    }
    out
}
pub fn column_names(s: &PairSpec) -> Vec<String> {
    columns_of(s).into_iter().map(|c| c.name).collect()
}
/// bars: 3 × the longest whole-number setting, at least WARMUP, at most OVERLAP
pub fn warmup_of(s: &PairSpec) -> i32 {
    let mut longest = 0.0f64;
    for i in &s.indicators {
        let Some(d) = ind::by_id(&i.id) else { continue };
        let full = full_params(&i.id, &i.params);
        for inp in &d.inputs {
            if inp.kind == "int" {
                longest = longest.max(full.get(&inp.key).and_then(|v| v.as_f64()).unwrap_or(0.0));
            }
        }
    }
    (3.0 * longest).clamp(WARMUP as f64, OVERLAP as f64) as i32
}
/// the indicators' definitions: another version = computed again (the same text as the Qt app: its rows stay)
pub fn version_of(s: &PairSpec) -> String {
    let mut a: Vec<Value> = vec![];
    for c in columns_of(s) {
        let mut o = Map::new();
        o.insert("name".into(), Value::String(c.name.clone()));
        o.insert("id".into(), Value::String(c.id.clone()));
        o.insert("params".into(), Value::Object(c.params.clone()));
        o.insert("output".into(), Value::String(c.output.clone()));
        o.insert("intraday".into(), Value::Bool(c.intraday_only));
        if !c.tfs.is_empty() {
            o.insert("tfs".into(), json!(c.tfs));
        }
        a.push(Value::Object(o));
    }
    a.push(json!({"engine": "charts::ind 2026-11-18 stdev two-pass", "overlap": OVERLAP, "warmup": warmup_of(s)}));
    if s.start != 0 {
        a.push(json!({ "start": s.start as f64 }));
    }
    qtjson::sha1_12(&qtjson::compact(&Value::Array(a)))
}
/// "RSI · length 14 · close", for lists
pub fn describe(i: &IndSpec) -> String {
    let Some(d) = ind::by_id(&i.id) else { return i.id.clone() };
    let mut parts = vec![tr("charts", &d.name)];
    let full = full_params(&i.id, &i.params);
    for inp in &d.inputs {
        if inp.kind == "time" {
            continue;
        }
        let v = full.get(&inp.key).cloned().unwrap_or(Value::Null);
        let val = if numeric(&inp.kind) { g10(value_f(&v)) } else { tr("charts", &variant_text(&v)) };
        parts.push(format!("{} {}", tr("charts", &inp.label).to_lowercase(), val));
    }
    parts.join(" · ")
}

// ------------------------------------------------------------------------------------------------ check
/// offered at all: a built-in Charts indicator with lines and no anchor time
pub fn storable(id: &str) -> bool {
    let Some(d) = ind::by_id(id) else { return false };
    if d.custom || d.outputs.is_empty() || d.calc.is_none() {
        return false;
    }
    !d.inputs.iter().any(|i| i.kind == "time")
}
pub fn is_overlay(id: &str) -> bool {
    ind::by_id(id).map(|d| d.overlay).unwrap_or(false)
}

/// a random walk of n bars of tf seconds from 2020-01-01 UTC (Monday 2019-12-30 for weeks), the same every time
pub fn synthetic(tf: i32, n: usize) -> Vec<Bar> {
    let mut b = Vec::with_capacity(n);
    let mut s: u64 = 0x9E37_79B9_7F4A_7C15u64 ^ tf as u64;
    let mut u = || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s >> 11) as f64 / (1u64 << 53) as f64
    };
    let t0: i64 = if tf >= 604800 { 1577664000 } else { 1577836800 };
    let mut close = 30000.0f64;
    let step = 0.004 * 1f64.max(tf as f64 / 60.0).sqrt();
    for i in 0..n {
        let open = close;
        close = 1f64.max(open * ((u() - 0.5) * 2.0 * 0.08f64.min(step)).exp());
        let hi = open.max(close) * (1.0 + u() * 0.03f64.min(step));
        let lo = open.min(close) * (1.0 - u() * 0.03f64.min(step));
        let vol = 10.0 + 90.0 * u();
        b.push(Bar { time: t0 + i as i64 * tf as i64, open, high: hi, low: lo, close, volume: vol });
    }
    b
}
fn same(a: f64, b: f64) -> bool {
    if a.is_nan() || b.is_nan() {
        return a.is_nan() && b.is_nan();
    }
    if a.is_infinite() || b.is_infinite() {
        return a == b;
    }
    (a - b).abs() <= 1e-9 * 1f64.max(b.abs())
}
fn output_keys(id: &str) -> Vec<String> {
    ind::by_id(id).map(|d| d.outputs.iter().map(|o| o.key.clone()).collect()).unwrap_or_default()
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IndCheck {
    pub ok: bool,
    pub running: bool,
    /// timeframes it can be stored on (of those asked)
    pub tfs: Vec<i32>,
    /// the outputs that can be stored
    pub outputs: Vec<String>,
    /// the outputs refused because they look ahead
    pub ahead: Vec<String>,
    /// why not (translated), or what is left out when ok
    pub reason: String,
}

/// The check of an indicator before it is stored, on generated bars (deterministic, nothing leaves the machine).
pub fn check_indicator(id: &str, params: &Params, tfs_asked: &[i32]) -> IndCheck {
    static CACHE: OnceLock<Mutex<HashMap<String, IndCheck>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let key = format!("{id}{}{}{}", qtjson::compact(&Value::Object(full_params(id, params))), tfs_asked.iter().map(|x| format!("{x},")).collect::<String>(), dw_core::i18n::code());
    if let Some(c) = cache.lock().get(&key) {
        return c.clone();
    }
    let out = check_uncached(id, params, tfs_asked);
    cache.lock().insert(key, out.clone());
    out
}

fn check_uncached(id: &str, params: &Params, tfs_asked: &[i32]) -> IndCheck {
    let mut out = IndCheck::default();
    if !storable(id) {
        out.reason = tr("data", "Not offered: only Charts' built-in indicators that draw lines and need no anchor time can be stored.");
        return out;
    }
    let def = ind::by_id(id).unwrap();
    let label = |o: &str| -> String { def.outputs.iter().find(|x| x.key == o).map(|x| tr("charts", &x.label)).unwrap_or_else(|| o.to_string()) };
    let full = full_params(id, params);
    let run = || -> anyhow::Result<IndCheck> {
        let mut out = IndCheck::default();
        // 1. never looks ahead: on fewer bars, the earlier values stay the same (output by output)
        let hours = synthetic(3600, 3000);
        let whole = ind::compute(id, &hours, &full)?;
        let mut outs: Vec<String> = output_keys(id).into_iter().filter(|o| whole.value(o).iter().any(|v| v.is_finite())).collect();
        if outs.is_empty() {
            out.reason = tr("data", "It gives no value on test bars with these settings.");
            return Ok(out);
        }
        for cut in [2999usize, 2997, 2990, 2960, 2700] {
            let part = ind::compute(id, &hours[..cut], &full)?;
            for o in &outs {
                if out.ahead.contains(o) {
                    continue;
                }
                let (a, b) = (whole.value(o), part.value(o));
                for i in 0..cut {
                    if !same(a.get(i).copied().unwrap_or(f64::NAN), b.get(i).copied().unwrap_or(f64::NAN)) {
                        out.ahead.push(o.clone());
                        break;
                    }
                }
            }
        }
        outs.retain(|o| !out.ahead.contains(o));
        let ahead_labels: Vec<String> = out.ahead.iter().map(|o| label(o)).collect();
        if outs.is_empty() {
            out.reason = tr(
                "data",
                "It looks ahead: its values change once later bars come (it uses bars after the one it is drawn on), so a stored history would hold what was not known at the time.",
            );
            return Ok(out);
        }
        // 2. computed from OVERLAP bars before a piece it gives the whole series' values (or them plus a constant)
        let mut left: Vec<String> = vec![];
        for &tf in tfs_asked {
            let n = OVERLAP as usize + 2500;
            let from = n - 2000;
            let cut = from - OVERLAP as usize;
            let bars = synthetic(tf, n);
            let w = ind::compute(id, &bars, &full)?;
            let s = ind::compute(id, &bars[cut..], &full)?;
            let (mut equal, mut shifted) = (true, true);
            for o in &outs {
                let (a, b) = (w.value(o), s.value(o));
                let mut shift = f64::NAN;
                for i in from..n {
                    let x = a.get(i).copied().unwrap_or(f64::NAN);
                    let y = b.get(i - cut).copied().unwrap_or(f64::NAN);
                    if !same(x, y) {
                        equal = false;
                    }
                    if x.is_nan() != y.is_nan() {
                        shifted = false;
                        continue;
                    }
                    if x.is_nan() {
                        continue;
                    }
                    if shift.is_nan() {
                        shift = x - y;
                    } else if ((x - y) - shift).abs() > 1e-9 * 1f64.max(x.abs()) {
                        shifted = false;
                    }
                }
            }
            if equal {
                out.tfs.push(tf);
            } else if shifted {
                out.tfs.push(tf);
                out.running = true;
            } else {
                left.push(tf_name(tf));
            }
        }
        if out.tfs.is_empty() {
            out.reason = trf(
                "data",
                "It depends on more than the %1 bars Deepwater computes again before new ones (a very long window, or the whole history), so stored values would differ from the chart's.",
                &[&OVERLAP.to_string()],
            );
            return Ok(out);
        }
        out.ok = true;
        out.outputs = outs;
        let mut notes: Vec<String> = vec![];
        if !ahead_labels.is_empty() {
            notes.push(trf("data", "%1 left out: it looks ahead (its values change once later bars come).", &[&ahead_labels.join(", ")]));
        }
        if !left.is_empty() {
            notes.push(trf(
                "data",
                "Not stored on %1: there its window is longer than the %2 bars Deepwater computes again.",
                &[&left.join(", "), &OVERLAP.to_string()],
            ));
        }
        out.reason = notes.join(" ");
        Ok(out)
    };
    match run() {
        Ok(o) => o,
        Err(e) => {
            out.reason = trf("data", "It fails with these settings: %1", &[&e.to_string()]);
            out
        }
    }
}

/// How a column's values follow the market's scale: Free (RSI, %B: the same), Price (an average, the ATR: ten times
/// larger), Other (the OBV: volume; anything else). Machine learning leaves levels out by default.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Scale {
    Free,
    Price,
    Other,
}
pub fn scale_of(c: &IndColumn) -> Scale {
    static CACHE: OnceLock<Mutex<HashMap<String, Scale>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let full = full_params(&c.id, &c.params);
    let k = format!("{}{}.{}", c.id, qtjson::compact(&Value::Object(full.clone())), c.output);
    if let Some(s) = cache.lock().get(&k) {
        return *s;
    }
    let mut out = Scale::Other;
    let base = synthetic(3600, 1500);
    let mut prices = base.clone();
    let mut volumes = base.clone();
    for b in prices.iter_mut() {
        b.open *= 10.0;
        b.high *= 10.0;
        b.low *= 10.0;
        b.close *= 10.0;
    }
    for b in volumes.iter_mut() {
        b.volume *= 10.0;
    }
    if let (Ok(a), Ok(pp), Ok(vv)) = (ind::compute(&c.id, &base, &full), ind::compute(&c.id, &prices, &full), ind::compute(&c.id, &volumes, &full)) {
        let (a, pp, vv) = (a.value(&c.output), pp.value(&c.output), vv.value(&c.output));
        let (mut free, mut price, mut any) = (true, true, false);
        for i in 0..a.len() {
            let x = a[i];
            let y = pp.get(i).copied().unwrap_or(f64::NAN);
            let z = vv.get(i).copied().unwrap_or(f64::NAN);
            if !x.is_finite() {
                continue;
            }
            any = true;
            if !same(x, z) {
                free = false;
                price = false;
                break;
            }
            if !same(x, y) {
                free = false;
            }
            if !same(10.0 * x, y) {
                price = false;
            }
        }
        if any {
            out = if free { Scale::Free } else if price { Scale::Price } else { Scale::Other };
        }
    }
    cache.lock().insert(k, out);
    out
}

/// Size on disk, from technical-data.sqlite as measured (2026-11-18, BTCUSDT: 6.26 M bars in 596 MB, the indicator
/// rows of 23 columns in 1.6 GB): about 95 bytes a bar, 26 an indicator row, 10 a value.
pub fn estimate_bars(tf: i32, from: i64, to: i64) -> i64 {
    if tf > 0 && to > from {
        (to - from) / tf as i64
    } else {
        0
    }
}
pub fn estimate_bytes(bars: i64, columns: i32) -> i64 {
    bars * (95 + if columns > 0 { 26 + 10 * columns as i64 } else { 0 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::technicaldata::indicators::{indicator_column_names, indicator_version};

    #[test]
    fn btcusdt_default_columns_names_and_version_as_the_qt_app() {
        let d = default_spec();
        assert_eq!(d.timeframes.len(), 7);
        assert_eq!(column_names(&d), indicator_column_names());
        // the Qt app's version of these 23 columns (QJsonDocument + SHA-1, from a probe against Qt 6.12)
        assert_eq!(indicator_version(), "5ea3c9fd3309");
        assert_eq!(version_of(&d), indicator_version());
        assert_eq!(warmup_of(&d), WARMUP);
        assert_eq!(spec_to_json(&spec_from_json(&spec_to_json(&d))), spec_to_json(&d));
        // the same indicator written with all its settings is the same column
        assert_eq!(column_names(&PairSpec::of(vec![60], 0, vec![IndSpec { id: "sma".into(), params: full_params("sma", &Params::new()), ..Default::default() }])), vec!["sma20"]);
        assert_eq!(column_names(&PairSpec::of(vec![60], 0, vec![IndSpec::new("bb", json!({"length": 20, "mult": 2, "source": "close"}))])), vec!["bb_upper", "bb_basis", "bb_lower"]);
        // others: named from their settings
        assert_eq!(column_names(&PairSpec::of(vec![60], 0, vec![IndSpec::new("rsi", json!({"length": 7}))])), vec!["rsi7", "rsi7_ma"]);
        let mut rsi_only = IndSpec::new("rsi", json!({"length": 7}));
        rsi_only.outputs = vec!["value".into()];
        assert_eq!(column_names(&PairSpec::of(vec![60], 0, vec![rsi_only])), vec!["rsi7"]);
        assert_eq!(column_names(&PairSpec::of(vec![60], 0, vec![IndSpec::new("ema", json!({"length": 100, "source": "hl2"}))])), vec!["ema100_hl2"]);
        let bb = column_names(&PairSpec::of(vec![60], 0, vec![IndSpec::new("bb", json!({"length": 20, "mult": 2.5}))]));
        assert_eq!(bb.len(), 3);
        assert!(bb[0].starts_with("bb20_mult2p5_"));
        let mut upper = IndSpec::new("bb", json!({"length": 20, "mult": 2}));
        upper.outputs = vec!["upper".into()];
        assert_eq!(column_names(&PairSpec::of(vec![60], 0, vec![upper])), vec!["bb_upper"]);
        assert_eq!(warmup_of(&PairSpec::of(vec![60], 0, vec![IndSpec::new("ema", json!({"length": 400}))])), 1200);
        // the first day is in the version (warm-up and running sums start there), the timeframes are not
        let mut later = d.clone();
        later.start = 1600000000;
        assert_eq!(version_of(&later), "bea9731d40a6"); // the Qt app's
        let mut later = d.clone();
        later.timeframes = vec![3600];
        assert_eq!(version_of(&later), version_of(&d));
    }

    #[test]
    fn every_indicator_checked_by_computing_it() {
        let tfs = crate::technicaldata::types::all_tfs();
        for i in default_spec().indicators {
            let c = check_indicator(&i.id, &i.params, &tfs);
            assert!(c.ok, "{}: {}", i.id, c.reason);
            assert_eq!(c.running, i.id == "obv", "{}", i.id);
        }
        let z = check_indicator("zigzag", &Params::new(), &tfs);
        assert!(!z.ok || !z.ahead.is_empty(), "zigzag looks ahead");
        let ichimoku = check_indicator("ichimoku", &Params::new(), &[3600]);
        assert!(ichimoku.ok && !ichimoku.ahead.is_empty() && !ichimoku.outputs.is_empty()); // the lagging span only
        let long_ema = check_indicator("ema", &p(json!({"length": 3000})), &[3600]);
        assert!(!long_ema.ok);
    }

    #[test]
    fn g10_as_printf() {
        assert_eq!(g10(2.5), "2.5");
        assert_eq!(g10(20.0), "20");
        assert_eq!(g10(0.015), "0.015");
        assert_eq!(g10(-1.0), "-1");
        assert_eq!(num_text(-0.5), "m0p5");
        assert_eq!(g10(1e-7), "1e-07");
        assert_eq!(g10(12345678901.0), "1.23456789e+10");
    }
}
