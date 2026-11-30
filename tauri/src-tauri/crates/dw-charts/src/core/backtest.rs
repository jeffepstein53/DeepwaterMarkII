//! Port of quant-terminal public/lib/backtest.js (MIT, Copyright (c) 2026 Lewis Jackson) through the Qt port
//! src/charts/core/Backtest.{h,cpp}. Strategy tester. A strategy is plain JSON so the UI, alerts and your AI agent can
//! all write one:
//!
//! ```text
//! { name: 'EMA cross',
//!   indicators: { fast: { id: 'ema', params: { length: 9 } }, slow: { id: 'ema', params: { length: 21 } } },
//!   entryLong:  [ { left: 'fast', op: 'crossesAbove', right: 'slow' } ],   // all must be true
//!   exitLong:   [ { left: 'fast', op: 'crossesBelow', right: 'slow' } ],
//!   entryShort: [], exitShort: [],
//!   exitMatch: 'all',        // 'any': exit on whichever exit condition fires first
//!   maxBarsInTrade: 0,       // time exit: close after this many bars if nothing else has (0 = off)
//!   stopLossPct: 0, takeProfitPct: 0, trailingStopPct: 0,
//!   initialCapital: 10000, positionPct: 100, feePct: 0.1, slippagePct: 0.05,
//!   spreadPct: 0,            // bid to ask: buys fill at the ask, sells at the bid, stops trigger on that side
//!   intrabar: 'worst' }      // how stops and targets fill inside a bar, see FILLS below
//! ```
//! Operands: a number, a price field (open/high/low/close/volume/hl2/hlc3/ohlc4), an indicator key ('fast'), an
//! indicator output ('macd.signal'), or a drawn line { line: { t1, p1, t2, p2, extend } }. Signals are read on a
//! bar's close and filled at the NEXT bar's open, so the test never trades on information it could not have had.
use crate::core::ind::{self, IndResult};
use crate::core::series::{iso_string, js_max2 as js_max, js_min2 as js_min, num_str, to_fixed};
use crate::core::types::*;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

// ---------------------------------------------------------------- JS values

/// Number(string): StringToNumber of the spec (whitespace trimmed, "" → 0, Infinity, 0x / 0o / 0b, decimals).
pub fn number_from_string(raw: &str) -> f64 {
    let s = raw.trim();
    if s.is_empty() {
        return 0.0;
    }
    static DEC: OnceLock<Regex> = OnceLock::new();
    static RADIX: OnceLock<Regex> = OnceLock::new();
    let dec = DEC.get_or_init(|| Regex::new(r"^[+-]?(?:(?:[0-9]+\.?[0-9]*|\.[0-9]+)(?:[eE][+-]?[0-9]+)?|Infinity)$").unwrap());
    if dec.is_match(s) {
        if s.ends_with("Infinity") {
            return if s.starts_with('-') { f64::NEG_INFINITY } else { f64::INFINITY };
        }
        return s.parse::<f64>().unwrap_or(NAN);
    }
    let radix = RADIX.get_or_init(|| Regex::new("^0([xXoObB])([0-9a-fA-F]+)$").unwrap());
    if let Some(m) = radix.captures(s) {
        let base = match m[1].to_ascii_lowercase().as_str() {
            "x" => 16,
            "o" => 8,
            _ => 2,
        };
        let mut v = 0.0;
        for c in m[2].chars() {
            let d = c.to_digit(16).unwrap();
            if d >= base {
                return NAN;
            }
            v = v * base as f64 + d as f64;
        }
        return v;
    }
    NAN
}

/// Number(v): null → 0, bool → 0/1, "12" → 12, "" → 0, undefined (None) → NaN.
pub fn js_num(v: Option<&Value>) -> f64 {
    match v {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(NAN),
        Some(Value::Bool(b)) => {
            if *b {
                1.0
            } else {
                0.0
            }
        }
        Some(Value::Null) => 0.0,
        Some(Value::String(s)) => number_from_string(s),
        Some(a @ Value::Array(_)) => number_from_string(&js_string(Some(a))),
        _ => NAN,
    }
}
/// if (v): 0, NaN, "", null, undefined, false are falsy.
pub fn js_truthy(v: Option<&Value>) -> bool {
    match v {
        Some(Value::Number(n)) => n.as_f64().map(|d| d != 0.0 && !d.is_nan()).unwrap_or(false),
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(_)) | Some(Value::Object(_)) => true,
        _ => false,
    }
}
/// `${v}`: numbers as JS prints them, null → "null", objects "[object Object]".
pub fn js_string(v: Option<&Value>) -> String {
    match v {
        Some(Value::Number(n)) => num_str(n.as_f64().unwrap_or(NAN)),
        Some(Value::Bool(b)) => if *b { "true" } else { "false" }.into(),
        Some(Value::Null) => "null".into(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Object(_)) => "[object Object]".into(),
        Some(Value::Array(a)) => a.iter().map(|x| if x.is_null() { String::new() } else { js_string(Some(x)) }).collect::<Vec<_>>().join(","),
        None => "undefined".into(),
    }
}

/// JSON.stringify of a number: NaN / Infinity → null, -0 → 0.
pub fn jn(v: f64) -> Value {
    jnum(if v == 0.0 { 0.0 } else { v })
}

pub const OPS: [&str; 7] = [">", "<", ">=", "<=", "crossesAbove", "crossesBelow", "crosses"];
pub const INTRABAR: [&str; 3] = ["worst", "ohlc", "magnifier"];
const PRICE_FIELDS: [&str; 9] = ["open", "high", "low", "close", "volume", "hl2", "hlc3", "ohlc4", "hlcc4"];

// ---------------------------------------------------------------- operands

/// A drawn line as an operand: { line: { t1, p1, t2, p2, extend: 'none' | 'right' | 'both' } }. Its price at time t,
/// or NaN where the line doesn't reach (a trend line outside its two points, a ray behind its start).
pub fn line_price(line: &Map<String, Value>) -> impl Fn(f64) -> f64 {
    let (t1, p1) = (js_num(line.get("t1")), js_num(line.get("p1")));
    let (t2, p2) = (js_num(line.get("t2")), js_num(line.get("p2")));
    let ext = line.get("extend");
    // extend = "none" is the destructuring default: only a missing extend gets it.
    let ext_none = match ext {
        None => true,
        Some(Value::String(s)) => s == "none",
        _ => false,
    };
    let ext_right = matches!(ext, Some(Value::String(s)) if s == "right");
    let slope = if t2 != t1 { (p2 - p1) / (t2 - t1) } else { 0.0 };
    let (lo, hi) = (js_min(t1, t2), js_max(t1, t2));
    move |t: f64| {
        if ext_none && (t < lo || t > hi) {
            return NAN;
        }
        if ext_right && t2 != t1 && (t - t1) * (t2 - t1) < 0.0 {
            return NAN;
        }
        p1 + slope * (t - t1)
    }
}

/// Value on bar i; NaN = JS NaN / undefined.
#[derive(Clone)]
pub enum Operand {
    Const(f64),
    Series(Arc<Series>),
}
impl Operand {
    #[inline]
    pub fn at(&self, i: i64) -> f64 {
        match self {
            Operand::Const(v) => *v,
            Operand::Series(s) => {
                if i >= 0 && (i as usize) < s.len() {
                    s[i as usize]
                } else {
                    NAN
                }
            }
        }
    }
}

/// Series already computed for one set of bars (JS `cache`): price fields by name, indicators by "@key".
#[derive(Default)]
pub struct OperandCache {
    pub prices: HashMap<String, Arc<Series>>,
    pub indicators: HashMap<String, IndResult>,
}

/// resolveSeries(bars, indicators, cache): turns operands into per-bar values.
pub struct Resolver<'a> {
    pub bars: &'a [Bar],
    pub indicators: Params,
    pub cache: OperandCache,
}

impl<'a> Resolver<'a> {
    pub fn new(bars: &'a [Bar], indicators: Params) -> Self {
        Resolver { bars, indicators, cache: OperandCache::default() }
    }
    /// Errors for an unknown operand or indicator output.
    pub fn get(&mut self, operand: Option<&Value>) -> anyhow::Result<Operand> {
        let bars = self.bars;
        if let Some(Value::Object(o)) = operand {
            if js_truthy(o.get("line")) {
                let line = o.get("line").and_then(|l| l.as_object()).cloned().unwrap_or_default();
                let at = line_price(&line);
                return Ok(Operand::Series(Arc::new(bars.iter().map(|b| at(b.time as f64)).collect())));
            }
        }
        if let Some(Value::Number(n)) = operand {
            return Ok(Operand::Const(n.as_f64().unwrap_or(NAN)));
        }
        if let Some(Value::String(s)) = operand {
            if !s.trim().is_empty() && !number_from_string(s).is_nan() {
                return Ok(Operand::Const(number_from_string(s)));
            }
            if PRICE_FIELDS.contains(&s.as_str()) {
                let e = self.cache.prices.entry(s.clone()).or_insert_with(|| Arc::new(ind::source(bars, s)));
                return Ok(Operand::Series(e.clone()));
            }
        }
        // const [key, out] = String(operand).split(".");
        let text = js_string(operand);
        let parts: Vec<&str> = text.split('.').collect();
        let key = parts[0].to_string();
        let out = parts.get(1).map(|s| s.to_string());
        let spec = self.indicators.get(&key).cloned();
        if !js_truthy(spec.as_ref()) {
            anyhow::bail!("Unknown operand \"{text}\". Define it under indicators or use a price field or number.");
        }
        let sp = spec.and_then(|v| v.as_object().cloned()).unwrap_or_default();
        let id = js_string(sp.get("id"));
        let ck = format!("@{key}");
        let params: Params = if js_truthy(sp.get("params")) { sp.get("params").and_then(|v| v.as_object().cloned()).unwrap_or_default() } else { Params::new() };
        if !self.cache.indicators.contains_key(&ck) {
            let r = ind::compute(&id, bars, &params)?;
            self.cache.indicators.insert(ck.clone(), r);
        }
        let res = &self.cache.indicators[&ck];
        let out_key = match out.filter(|o| !o.is_empty()) {
            Some(o) => o,
            None => {
                if js_truthy(sp.get("output")) {
                    js_string(sp.get("output"))
                } else {
                    ind::by_id(&id).and_then(|d| d.outputs.first().map(|o| o.key.clone())).filter(|k| !k.is_empty()).unwrap_or_else(|| "value".into())
                }
            }
        };
        let Some(s) = res.series.get(&out_key) else {
            anyhow::bail!("Indicator \"{key}\" ({id}) has no output \"{out_key}\"");
        };
        // Outputs drawn from later bars (Ichimoku's lagging span, a centred DPO, Zig Zag) would let a rule see the
        // future (audit D12): refused, with the reason.
        if let Some(def) = ind::by_id(&id) {
            if ind::reads_ahead(&def, &out_key, &params) {
                anyhow::bail!("Indicator \"{key}\" ({id}): output \"{out_key}\" is computed from later bars (it is only for the chart), so a rule can't use it");
            }
        }
        Ok(Operand::Series(Arc::new(s.clone())))
    }

    /// rule = { left, op, right }. Operands resolve now; an unknown operator errors when tested on a bar where both
    /// sides have a value (as the JS).
    pub fn condition(&mut self, rule: &Value) -> anyhow::Result<Condition> {
        let l = self.get(rule.get("left"))?;
        let r = self.get(rule.get("right"))?;
        let opv = rule.get("op");
        let op = match opv {
            Some(Value::String(s)) => OPS.iter().position(|o| o == s).map(|x| x as i32).unwrap_or(-1),
            _ => -1,
        };
        Ok(Condition { l, r, op, op_name: js_string(opv) })
    }
}

#[derive(Clone)]
pub struct Condition {
    pub l: Operand,
    pub r: Operand,
    pub op: i32,
    pub op_name: String,
}
impl Condition {
    pub fn test(&self, i: i64) -> anyhow::Result<bool> {
        let (l, r) = (self.l.at(i), self.r.at(i));
        if l.is_nan() || r.is_nan() {
            return Ok(false);
        }
        let (pl, pr) = (self.l.at(i - 1), self.r.at(i - 1));
        Ok(match self.op {
            0 => l > r,
            1 => l < r,
            2 => l >= r,
            3 => l <= r,
            4 => i > 0 && l > r && pl <= pr,
            5 => i > 0 && l < r && pl >= pr,
            6 => i > 0 && ((l > r && pl <= pr) || (l < r && pl >= pr)),
            _ => anyhow::bail!("Unknown operator \"{}\"", self.op_name),
        })
    }
}

fn all_of(fns: &[Condition], i: i64) -> anyhow::Result<bool> {
    if fns.is_empty() {
        return Ok(false);
    }
    for f in fns {
        if !f.test(i)? {
            return Ok(false);
        }
    }
    Ok(true)
}
fn any_of(fns: &[Condition], i: i64) -> anyhow::Result<bool> {
    for f in fns {
        if f.test(i)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The lower timeframe the magnifier uses: the finest that covers the whole test in at most `max` bars.
pub fn magnifier_tf(tf_seconds: f64, span_seconds: f64, max: f64) -> Option<(String, i64)> {
    for (tf, sec) in [("1m", 60), ("5m", 300), ("15m", 900), ("1h", 3600), ("4h", 14400)] {
        if (sec as f64) < tf_seconds && span_seconds / sec as f64 <= max {
            return Some((tf.into(), sec));
        }
    }
    None
}

// ---------------------------------------------------------------- results

#[derive(Clone, Debug, Default)]
pub struct Trade {
    /// "long" | "short"
    pub side: String,
    pub entry_time: i64,
    pub exit_time: i64,
    pub entry_price: f64,
    pub exit_price: f64,
    pub qty: f64,
    pub pnl: f64,
    pub pnl_pct: f64,
    pub bars: i64,
    /// "Long entry", "Short entry", "Exit long", "Reverse", "Stop", "Target", "Time exit", "End of data"...
    pub entry_reason: String,
    pub exit_reason: String,
}
impl Trade {
    pub fn to_json(&self) -> Value {
        json!({ "side": self.side, "entryTime": self.entry_time, "exitTime": self.exit_time, "entryPrice": jn(self.entry_price),
            "exitPrice": jn(self.exit_price), "qty": jn(self.qty), "pnl": jn(self.pnl), "pnlPct": jn(self.pnl_pct), "bars": self.bars,
            "entryReason": self.entry_reason, "exitReason": self.exit_reason })
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct EquityPoint {
    pub time: i64,
    pub value: f64,
}

/// Numbers rounded to 2 decimals like the JS (Number(v.toFixed(2))); NaN = JS null.
#[derive(Clone, Debug)]
pub struct Stats {
    pub net_profit: f64,
    pub net_profit_pct: f64,
    pub buy_hold_pct: f64,
    pub cagr_pct: f64,
    pub total_trades: i64,
    pub win_rate_pct: f64,
    pub profit_factor: f64,
    pub max_drawdown_pct: f64,
    pub avg_trade_pct: f64,
    pub avg_win_pct: f64,
    pub avg_loss_pct: f64,
    pub largest_win: f64,
    pub largest_loss: f64,
    pub sharpe: f64,
    pub sortino: f64,
    pub exposure_pct: f64,
    /// "0.1% fee + 0.05% slippage per side[ + 0.2% spread]"
    pub fees_and_slippage: String,
    /// set by backtest() (absent from stats() alone)
    pub has_fills: bool,
    pub fills: String,
    pub intrabar_covered: i64,
}
impl Default for Stats {
    fn default() -> Self {
        Stats {
            net_profit: NAN,
            net_profit_pct: NAN,
            buy_hold_pct: NAN,
            cagr_pct: NAN,
            total_trades: 0,
            win_rate_pct: NAN,
            profit_factor: NAN,
            max_drawdown_pct: NAN,
            avg_trade_pct: NAN,
            avg_win_pct: NAN,
            avg_loss_pct: NAN,
            largest_win: NAN,
            largest_loss: NAN,
            sharpe: NAN,
            sortino: NAN,
            exposure_pct: NAN,
            fees_and_slippage: String::new(),
            has_fills: false,
            fills: String::new(),
            intrabar_covered: 0,
        }
    }
}
impl Stats {
    pub fn to_json(&self) -> Value {
        let mut o = json!({ "netProfit": jn(self.net_profit), "netProfitPct": jn(self.net_profit_pct), "buyHoldPct": jn(self.buy_hold_pct),
            "cagrPct": jn(self.cagr_pct), "totalTrades": self.total_trades, "winRatePct": jn(self.win_rate_pct),
            "profitFactor": jn(self.profit_factor), "maxDrawdownPct": jn(self.max_drawdown_pct), "avgTradePct": jn(self.avg_trade_pct),
            "avgWinPct": jn(self.avg_win_pct), "avgLossPct": jn(self.avg_loss_pct), "largestWin": jn(self.largest_win),
            "largestLoss": jn(self.largest_loss), "sharpe": jn(self.sharpe), "sortino": jn(self.sortino),
            "exposurePct": jn(self.exposure_pct), "feesAndSlippage": self.fees_and_slippage });
        if self.has_fills {
            o["fills"] = json!(self.fills);
            o["intrabarCovered"] = json!(self.intrabar_covered);
        }
        o
    }
}

#[derive(Clone, Debug, Default)]
pub struct BtResult {
    pub trades: Vec<Trade>,
    /// one point per bar, the last one = final cash
    pub equity: Vec<EquityPoint>,
    pub stats: Stats,
}
impl BtResult {
    /// { trades, equity, stats } exactly as the JS returns it
    pub fn to_json(&self) -> Value {
        json!({
            "trades": self.trades.iter().map(|t| t.to_json()).collect::<Vec<_>>(),
            "equity": self.equity.iter().map(|p| json!({ "time": p.time, "value": jn(p.value) })).collect::<Vec<_>>(),
            "stats": self.stats.to_json(),
        })
    }
}

fn rules_of(s: &Params, key: &str) -> anyhow::Result<Vec<Value>> {
    match s.get(key) {
        Some(Value::Array(a)) => Ok(a.clone()),
        _ => anyhow::bail!("s.{key}.map is not a function"),
    }
}

fn periods_per_year(bars: &[Bar]) -> f64 {
    if bars.len() < 2 {
        return 252.0;
    }
    let step = (bars.last().unwrap().time - bars[0].time) as f64 / (bars.len() - 1) as f64;
    (365.0 * 86400.0) / step
}

/// FILLS: a bar only gives open, high, low and close, so where a stop or target filled inside it is a guess.
///   'worst'      stop first whenever a bar touches both (cautious)
///   'ohlc'       TradingView's broker emulator: open, then whichever of high or low is nearer the open, then the
///                other, then close
///   'magnifier'  TradingView's bar magnifier: walk the real lower-timeframe bars inside each bar, each on the 'ohlc'
///                path. Pass them as backtest(bars, strategy, sub_bars); bars without any use 'ohlc'.
fn path_of(x: &Bar) -> [f64; 4] {
    if (x.open - x.high).abs() < (x.open - x.low).abs() {
        [x.open, x.high, x.low, x.close]
    } else {
        [x.open, x.low, x.high, x.close]
    }
}

/// The defaults merged under a strategy (JS { ...defaults, ...strategy }).
pub fn with_defaults(strategy: &Params) -> Params {
    let mut s = json!({ "initialCapital": 10000, "positionPct": 100, "feePct": 0.1, "slippagePct": 0.05, "spreadPct": 0,
        "intrabar": "worst", "stopLossPct": 0, "takeProfitPct": 0, "trailingStopPct": 0, "exitMatch": "all", "maxBarsInTrade": 0,
        "entryLong": [], "exitLong": [], "entryShort": [], "exitShort": [] })
    .as_object()
    .cloned()
    .unwrap();
    for (k, v) in strategy {
        s.insert(k.clone(), v.clone());
    }
    s
}

struct Pos {
    side: i32,
    qty: f64,
    entry: f64,
    entry_time: i64,
    entry_index: usize,
    reason: String,
    peak: f64,
    stop: Option<f64>,
    target: Option<f64>,
}
struct Pending {
    close: bool,
    side: i32,
    reason: String,
}

/// sub_bars: lower-timeframe bars for intrabar 'magnifier' (empty = none, JS null).
pub fn backtest(bars: &[Bar], strategy: &Params, sub_bars: &[Bar]) -> anyhow::Result<BtResult> {
    let s = with_defaults(strategy);
    let indicators = if js_truthy(s.get("indicators")) { s.get("indicators").and_then(|v| v.as_object().cloned()).unwrap_or_default() } else { Params::new() };
    let mut res_ = Resolver::new(bars, indicators);
    let any_exit = matches!(s.get("exitMatch"), Some(Value::String(x)) if x == "any");
    let mut build = |key: &str| -> anyhow::Result<Vec<Condition>> { rules_of(&s, key)?.iter().map(|r| res_.condition(&Value::Object(r.as_object().cloned().unwrap_or_default()))).collect() };
    let e_l = build("entryLong")?;
    let x_l = build("exitLong")?;
    let e_s = build("entryShort")?;
    let x_s = build("exitShort")?;
    let xl = |i: i64| if any_exit { any_of(&x_l, i) } else { all_of(&x_l, i) };
    let xs = |i: i64| if any_exit { any_of(&x_s, i) } else { all_of(&x_s, i) };
    let fee = js_num(s.get("feePct")) / 100.0;
    let slip = js_num(s.get("slippagePct")) / 100.0;
    let half = js_num(s.get("spreadPct")) / 200.0;
    let position_pct = js_num(s.get("positionPct"));
    let has_stop = js_truthy(s.get("stopLossPct"));
    let has_target = js_truthy(s.get("takeProfitPct"));
    let has_trail = js_truthy(s.get("trailingStopPct"));
    let stop_pct = js_num(s.get("stopLossPct"));
    let target_pct = js_num(s.get("takeProfitPct"));
    let trail_pct = js_num(s.get("trailingStopPct"));
    let max_bars_in_trade = js_num(s.get("maxBarsInTrade"));
    let intrabar = match s.get("intrabar") {
        Some(Value::String(x)) => x.clone(),
        _ => String::new(),
    };
    let walk = intrabar == "ohlc" || intrabar == "magnifier";

    // Sub-bars inside each bar, for the magnifier: sub_at[i] = [from, to) into sub_bars.
    let mut sub_at: Vec<(usize, usize)> = vec![];
    let mut covered = 0i64;
    if intrabar == "magnifier" && !sub_bars.is_empty() {
        let mut j = 0usize;
        for i in 0..bars.len() {
            let end = if i + 1 < bars.len() { bars[i + 1].time } else { bars[i].time + if i > 0 { bars[i].time - bars[i - 1].time } else { 86400 } };
            while j < sub_bars.len() && sub_bars[j].time < bars[i].time {
                j += 1;
            }
            let from = j;
            while j < sub_bars.len() && sub_bars[j].time < end {
                j += 1;
            }
            sub_at.push((from, j));
            if j > from {
                covered += 1;
            }
        }
    }

    let mut cash = js_num(s.get("initialCapital"));
    let mut pos: Option<Pos> = None;
    let mut result = BtResult::default();
    result.equity.reserve(bars.len());
    let mut pending: Option<Pending> = None;

    // What the position would really fill at: the ask to buy, the bid to sell (price is the mid).
    let exit_quote = |pos: &Pos, price: f64| price * (1.0 - pos.side as f64 * half);
    let open_pos = |cash: &mut f64, pos: &mut Option<Pos>, i: usize, side: i32, price: f64, reason: &str| {
        let sd = side as f64;
        let fill = price * (1.0 + sd * half) * (1.0 + sd * slip);
        let alloc = (*cash * position_pct) / 100.0;
        let qty = alloc / (fill * (1.0 + fee));
        if qty <= 0.0 {
            return;
        }
        *cash -= qty * fill * (1.0 + fee);
        *pos = Some(Pos {
            side,
            qty,
            entry: fill,
            entry_time: bars[i].time,
            entry_index: i,
            reason: reason.into(),
            peak: fill,
            stop: if has_stop { Some(fill * (1.0 - (sd * stop_pct) / 100.0)) } else { None },
            target: if has_target { Some(fill * (1.0 + (sd * target_pct) / 100.0)) } else { None },
        });
    };
    let close_pos = |cash: &mut f64, pos: &mut Option<Pos>, trades: &mut Vec<Trade>, i: usize, price: f64, reason: &str| {
        let p = pos.take().unwrap();
        let fill = price * (1.0 - p.side as f64 * slip);
        let proceeds = if p.side == 1 { p.qty * fill } else { p.qty * (2.0 * p.entry - fill) };
        let net = proceeds * (1.0 - fee);
        let cost = p.qty * p.entry * (1.0 + fee);
        *cash += net;
        trades.push(Trade {
            side: if p.side == 1 { "long" } else { "short" }.into(),
            entry_time: p.entry_time,
            exit_time: bars[i].time,
            entry_price: p.entry,
            exit_price: fill,
            qty: p.qty,
            pnl: net - cost,
            pnl_pct: ((net - cost) / cost) * 100.0,
            bars: i as i64 - p.entry_index as i64,
            entry_reason: p.reason,
            exit_reason: reason.into(),
        });
    };
    let trail = |p: &mut Pos, x: f64| {
        p.peak = if p.side == 1 { js_max(p.peak, x) } else { js_min(p.peak, x) };
        let t = p.peak * (1.0 - (p.side as f64 * trail_pct) / 100.0);
        p.stop = Some(match p.stop {
            None => t,
            Some(st) => {
                if p.side == 1 {
                    js_max(st, t)
                } else {
                    js_min(st, t)
                }
            }
        });
    };
    let beyond = |p: &Pos, x: f64, level: Option<f64>, favour: bool| match level {
        Some(l) => {
            if (p.side == 1) == favour {
                x >= l
            } else {
                x <= l
            }
        }
        None => false,
    };

    for i in 0..bars.len() {
        let b = &bars[i];
        // 1. fill orders decided on the previous close
        if let Some(pd) = pending.take() {
            if pd.close && pos.is_some() {
                let q = exit_quote(pos.as_ref().unwrap(), b.open);
                close_pos(&mut cash, &mut pos, &mut result.trades, i, q, &pd.reason);
            }
            if pd.side != 0 && pos.is_none() {
                open_pos(&mut cash, &mut pos, i, pd.side, b.open, &pd.reason);
            }
        }
        // 2. stops and targets inside this bar (see FILLS)
        if pos.as_ref().map(|p| p.stop.is_some() || p.target.is_some() || has_trail).unwrap_or(false) {
            if walk {
                let r = sub_at.get(i).copied().unwrap_or((0, 0));
                let segs: &[Bar] = if r.1 > r.0 { &sub_bars[r.0..r.1] } else { std::slice::from_ref(b) };
                'segs: for seg in segs {
                    let p0 = pos.as_ref().unwrap();
                    let pts: Vec<f64> = path_of(seg).iter().map(|&x| exit_quote(p0, x)).collect();
                    for k in 0..4 {
                        let x = pts[k];
                        let p = pos.as_mut().unwrap();
                        if k == 0 {
                            // A segment that opens past a level gapped through it: filled at the open.
                            if has_trail {
                                trail(p, x);
                            }
                            if beyond(p, x, p.stop, false) {
                                close_pos(&mut cash, &mut pos, &mut result.trades, i, x, "Stop");
                                break 'segs;
                            }
                            if beyond(p, x, p.target, true) {
                                close_pos(&mut cash, &mut pos, &mut result.trades, i, x, "Target");
                                break 'segs;
                            }
                            continue;
                        }
                        let favour = if p.side == 1 { x > pts[k - 1] } else { x < pts[k - 1] };
                        if favour {
                            if beyond(p, x, p.target, true) {
                                let t = p.target.unwrap();
                                close_pos(&mut cash, &mut pos, &mut result.trades, i, t, "Target");
                                break 'segs;
                            }
                            if has_trail {
                                trail(p, x);
                            }
                        } else if beyond(p, x, p.stop, false) {
                            let st = p.stop.unwrap();
                            close_pos(&mut cash, &mut pos, &mut result.trades, i, st, "Stop");
                            break 'segs;
                        }
                    }
                }
            } else {
                // 'worst': one look at the bar, stop first when both are touched.
                let p = pos.as_mut().unwrap();
                let (hi, lo, op) = (exit_quote(p, b.high), exit_quote(p, b.low), exit_quote(p, b.open));
                if has_trail {
                    trail(p, if p.side == 1 { hi } else { lo });
                }
                if beyond(p, if p.side == 1 { lo } else { hi }, p.stop, false) {
                    let st = p.stop.unwrap();
                    let px = if p.side == 1 { js_min(st, op) } else { js_max(st, op) };
                    close_pos(&mut cash, &mut pos, &mut result.trades, i, px, "Stop");
                } else if beyond(p, if p.side == 1 { hi } else { lo }, p.target, true) {
                    let t = p.target.unwrap();
                    let px = if p.side == 1 { js_max(t, op) } else { js_min(t, op) };
                    close_pos(&mut cash, &mut pos, &mut result.trades, i, px, "Target");
                }
            }
        }
        // 3. signals on this close → orders for the next open
        let ii = i as i64;
        if i + 1 < bars.len() {
            let side = pos.as_ref().map(|p| p.side).unwrap_or(0);
            if side == 1 && (xl(ii)? || all_of(&e_s, ii)?) {
                pending = Some(Pending { close: true, side: if all_of(&e_s, ii)? { -1 } else { 0 }, reason: if xl(ii)? { "Exit long" } else { "Reverse" }.into() });
            } else if side == -1 && (xs(ii)? || all_of(&e_l, ii)?) {
                pending = Some(Pending { close: true, side: if all_of(&e_l, ii)? { 1 } else { 0 }, reason: if xs(ii)? { "Exit short" } else { "Reverse" }.into() });
            } else if side != 0 && max_bars_in_trade > 0.0 && (ii - pos.as_ref().unwrap().entry_index as i64 + 1) as f64 >= max_bars_in_trade {
                // Time exit: the position has been open maxBarsInTrade bars at this close, so it goes at the next open.
                pending = Some(Pending { close: true, side: 0, reason: "Time exit".into() });
            } else if side == 0 && all_of(&e_l, ii)? {
                pending = Some(Pending { close: false, side: 1, reason: "Long entry".into() });
            } else if side == 0 && all_of(&e_s, ii)? {
                pending = Some(Pending { close: false, side: -1, reason: "Short entry".into() });
            }
        }
        // 4. mark to market
        let mtm = match &pos {
            Some(p) => {
                if p.side == 1 {
                    p.qty * b.close
                } else {
                    p.qty * (2.0 * p.entry - b.close)
                }
            }
            None => 0.0,
        };
        result.equity.push(EquityPoint { time: b.time, value: cash + mtm });
    }
    if pos.is_some() {
        let q = exit_quote(pos.as_ref().unwrap(), bars.last().unwrap().close);
        close_pos(&mut cash, &mut pos, &mut result.trades, bars.len() - 1, q, "End of data");
    }
    if let Some(e) = result.equity.last_mut() {
        e.value = cash;
    }

    result.stats = stats(bars, &result.trades, &result.equity, &s);
    let st = &mut result.stats;
    st.has_fills = true;
    st.fills = if intrabar == "magnifier" {
        format!(
            "Bar magnifier: lower-timeframe bars inside {} of {} bars{}",
            covered,
            bars.len(),
            if (covered as usize) < bars.len() { ", the rest on the OHLC path" } else { "" }
        )
    } else if intrabar == "ohlc" {
        "OHLC path: open, nearer extreme, far extreme, close".into()
    } else {
        "Stop first when a bar touches both".into()
    };
    st.intrabar_covered = covered;
    Ok(result)
}

/// s: the strategy merged with the defaults; reads initialCapital, feePct, slippagePct, spreadPct.
pub fn stats(bars: &[Bar], trades: &[Trade], equity: &[EquityPoint], s: &Params) -> Stats {
    let start = js_num(s.get("initialCapital"));
    let end = equity.last().map(|e| e.value).unwrap_or(start);
    let (mut peak, mut max_dd) = (f64::NEG_INFINITY, 0.0);
    for e in equity {
        peak = js_max(peak, e.value);
        max_dd = js_max(max_dd, (peak - e.value) / peak);
    }
    let rets: Vec<f64> = (1..equity.len()).map(|i| equity[i].value / equity[i - 1].value - 1.0).collect();
    let cnt = if rets.is_empty() { 1.0 } else { rets.len() as f64 };
    let sum: f64 = rets.iter().sum();
    let mean = sum / cnt;
    let (mut sq, mut dq) = (0.0, 0.0);
    for &r in &rets {
        sq += (r - mean) * (r - mean);
        let m = js_min(r, 0.0);
        dq += m * m;
    }
    let sd = (sq / cnt).sqrt();
    let downside = (dq / cnt).sqrt();
    let ppy = periods_per_year(bars);
    let wins: Vec<&Trade> = trades.iter().filter(|t| t.pnl > 0.0).collect();
    let losses: Vec<&Trade> = trades.iter().filter(|t| t.pnl <= 0.0).collect();
    let gross_win: f64 = wins.iter().map(|t| t.pnl).sum();
    let gross_loss = -losses.iter().map(|t| t.pnl).sum::<f64>();
    let years = if bars.len() > 1 { (bars.last().unwrap().time - bars[0].time) as f64 / (365.0 * 86400.0) } else { 0.0 };
    let in_market: i64 = trades.iter().map(|t| t.bars).sum();
    let round = |v: f64| if v.is_finite() { to_fixed(v, 2).parse::<f64>().unwrap_or(NAN) } else { NAN };
    let avg_pct = |ts: &[&Trade]| ts.iter().map(|t| t.pnl_pct).sum::<f64>() / ts.len() as f64;
    let spread = s.get("spreadPct");
    Stats {
        net_profit: round(end - start),
        net_profit_pct: round(((end - start) / start) * 100.0),
        buy_hold_pct: if bars.is_empty() { NAN } else { round(((bars.last().unwrap().close - bars[0].close) / bars[0].close) * 100.0) },
        cagr_pct: if years > 0.0 && end > 0.0 { round(((end / start).powf(1.0 / years) - 1.0) * 100.0) } else { NAN },
        total_trades: trades.len() as i64,
        win_rate_pct: if trades.is_empty() { NAN } else { round((wins.len() as f64 / trades.len() as f64) * 100.0) },
        profit_factor: if gross_loss > 0.0 {
            round(gross_win / gross_loss)
        } else if !wins.is_empty() {
            NAN
        } else {
            0.0
        },
        max_drawdown_pct: round(max_dd * 100.0),
        avg_trade_pct: if trades.is_empty() { NAN } else { round(trades.iter().map(|t| t.pnl_pct).sum::<f64>() / trades.len() as f64) },
        avg_win_pct: if wins.is_empty() { NAN } else { round(avg_pct(&wins)) },
        avg_loss_pct: if losses.is_empty() { NAN } else { round(avg_pct(&losses)) },
        largest_win: if wins.is_empty() { NAN } else { round(wins.iter().fold(f64::NEG_INFINITY, |m, t| js_max(m, t.pnl))) },
        largest_loss: if losses.is_empty() { NAN } else { round(losses.iter().fold(f64::INFINITY, |m, t| js_min(m, t.pnl))) },
        sharpe: if sd > 0.0 { round((mean / sd) * ppy.sqrt()) } else { NAN },
        sortino: if downside > 0.0 { round((mean / downside) * ppy.sqrt()) } else { NAN },
        exposure_pct: if bars.is_empty() { NAN } else { round((in_market as f64 / bars.len() as f64) * 100.0) },
        fees_and_slippage: format!(
            "{}% fee + {}% slippage per side{}",
            js_string(s.get("feePct")),
            js_string(s.get("slippagePct")),
            if js_truthy(spread) { format!(" + {}% spread", js_string(spread)) } else { String::new() }
        ),
        ..Default::default()
    }
}

pub fn trades_csv(trades: &[Trade]) -> anyhow::Result<String> {
    let mut lines = vec!["side,entry_time,exit_time,entry_price,exit_price,qty,pnl,pnl_pct,bars,entry_reason,exit_reason".to_string()];
    for t in trades {
        lines.push(
            [
                t.side.clone(),
                iso_string(t.entry_time)?,
                iso_string(t.exit_time)?,
                num_str(t.entry_price),
                num_str(t.exit_price),
                num_str(t.qty),
                to_fixed(t.pnl, 2),
                to_fixed(t.pnl_pct, 2),
                t.bars.to_string(),
                t.entry_reason.clone(),
                t.exit_reason.clone(),
            ]
            .join(","),
        );
    }
    Ok(lines.join("\n"))
}

/// The five examples of the strategy tester, in the JS order (name, strategy).
pub fn example_strategies() -> &'static Vec<(String, Params)> {
    static L: OnceLock<Vec<(String, Params)>> = OnceLock::new();
    L.get_or_init(|| {
        let o = |v: Value| v.as_object().cloned().unwrap();
        vec![
            (
                "EMA cross (9/21)".into(),
                o(json!({ "indicators": { "fast": { "id": "ema", "params": { "length": 9 } }, "slow": { "id": "ema", "params": { "length": 21 } } },
                    "entryLong": [{ "left": "fast", "op": "crossesAbove", "right": "slow" }],
                    "exitLong": [{ "left": "fast", "op": "crossesBelow", "right": "slow" }] })),
            ),
            (
                "RSI mean reversion (30/55)".into(),
                o(json!({ "indicators": { "rsi": { "id": "rsi", "params": { "length": 14 } } },
                    "entryLong": [{ "left": "rsi", "op": "crossesAbove", "right": 30 }],
                    "exitLong": [{ "left": "rsi", "op": "crossesAbove", "right": 55 }], "stopLossPct": 8 })),
            ),
            (
                "Supertrend follow".into(),
                o(json!({ "indicators": { "st": { "id": "supertrend", "params": { "atrLength": 10, "factor": 3 }, "output": "direction" } },
                    "entryLong": [{ "left": "st", "op": "<", "right": 0 }], "exitLong": [{ "left": "st", "op": ">", "right": 0 }] })),
            ),
            (
                "MACD + 200 EMA trend filter".into(),
                o(json!({ "indicators": { "macd": { "id": "macd", "params": {} }, "trend": { "id": "ema", "params": { "length": 200 } } },
                    "entryLong": [{ "left": "macd.macd", "op": "crossesAbove", "right": "macd.signal" }, { "left": "close", "op": ">", "right": "trend" }],
                    "exitLong": [{ "left": "macd.macd", "op": "crossesBelow", "right": "macd.signal" }] })),
            ),
            (
                "Bollinger breakout".into(),
                o(json!({ "indicators": { "bb": { "id": "bb", "params": { "length": 20, "mult": 2 } } },
                    "entryLong": [{ "left": "close", "op": "crossesAbove", "right": "bb.upper" }],
                    "exitLong": [{ "left": "close", "op": "crossesBelow", "right": "bb.basis" }], "trailingStopPct": 10 })),
            ),
        ]
    })
}
pub fn example_strategy(name: &str) -> Params {
    example_strategies().iter().find(|(n, _)| n == name).map(|(_, s)| s.clone()).unwrap_or_default()
}
