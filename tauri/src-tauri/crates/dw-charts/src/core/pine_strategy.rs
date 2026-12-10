//! A Pine strategy() run as a Strategy tester result (port of src/charts/core/PineStrategy.{h,cpp}). The orders, fills,
//! sizes and commissions are PineTS's broker emulator (TradingView's rules). Deepwater turns its trades into
//! backtest::Trade, rebuilds the equity curve bar by bar (cash after the closed trades, plus the open trades valued at
//! each close, minus their entry commission) and computes the tester's stats on them with backtest::stats, so a Pine
//! strategy shows like a rule strategy: stats, equity curve, trades, marks on the chart.
//! Then the quant checks of a Pine strategy (port of PineQuant.{h,cpp}).
use crate::core::backtest::{self as bt, BtResult, EquityPoint, Trade};
use crate::core::pine::{self, Options, PineResult};
use crate::core::quant::{self, Checks, RunOne, RunSet, Tunable};
use crate::core::series::{num_str, to_fixed};
use crate::core::types::*;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

#[derive(Clone, Debug, Default)]
pub struct StrategyResult {
    /// the run failed, or the script is not a strategy()
    pub error: String,
    /// trades (closed, then the open ones valued at the last close, exit reason "Open"), equity, stats
    pub result: BtResult,
    /// strategy() arguments as PineTS read them (initial_capital, commission…)
    pub config: Map<String, Value>,
    /// PineTS's own totals: netprofit, equity, grossprofit, grossloss, max_drawdown…
    pub totals: Map<String, Value>,
    pub log: Vec<String>,
    pub ms: f64,
}
impl StrategyResult {
    pub fn ok(&self) -> bool {
        self.error.is_empty()
    }
    pub fn to_json(&self) -> Value {
        json!({ "error": self.error, "result": self.result.to_json(), "config": self.config, "totals": self.totals, "log": self.log, "ms": self.ms })
    }
}

fn num(o: &Map<String, Value>, k: &str, def: f64) -> f64 {
    o.get(k).and_then(|v| v.as_f64()).unwrap_or(def)
}
fn text(o: &Map<String, Value>, k: &str) -> String {
    o.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string()
}
/// the bar index of a time (ms), or -1
fn bar_at(bars: &[Bar], ms: f64) -> i64 {
    let t = (ms / 1000.0).round() as i64;
    let i = bars.partition_point(|b| b.time < t);
    if i < bars.len() && bars[i].time == t {
        i as i64
    } else {
        -1
    }
}

fn to_trade(t: &Map<String, Value>, bars: &[Bar], open: bool) -> Trade {
    let size = num(t, "size", 0.0);
    let mut x = Trade { side: if size < 0.0 { "short" } else { "long" }.into(), qty: size.abs(), entry_price: num(t, "entry_price", 0.0), ..Default::default() };
    x.entry_time = (num(t, "entry_time", 0.0) / 1000.0).round() as i64;
    let mut entry_bar = num(t, "entry_bar_index", -1.0) as i64;
    if entry_bar < 0 {
        entry_bar = bar_at(bars, num(t, "entry_time", 0.0));
    }
    x.entry_reason = if text(t, "entry_comment").is_empty() { text(t, "entry_id") } else { text(t, "entry_comment") };
    if open {
        // valued at the last close, as TradingView's open P&L (entry commission paid)
        let last = bars.last().unwrap();
        x.exit_price = last.close;
        x.exit_time = last.time;
        x.pnl = (if size < 0.0 { -1.0 } else { 1.0 }) * x.qty * (last.close - x.entry_price) - num(t, "entry_commission", num(t, "commission", 0.0));
        x.bars = if entry_bar >= 0 { bars.len() as i64 - 1 - entry_bar } else { 0 };
        x.exit_reason = "Open".into();
    } else {
        x.exit_price = num(t, "exit_price", 0.0);
        x.exit_time = (num(t, "exit_time", 0.0) / 1000.0).round() as i64;
        let mut exit_bar = num(t, "exit_bar_index", -1.0) as i64;
        if exit_bar < 0 {
            exit_bar = bar_at(bars, num(t, "exit_time", 0.0));
        }
        x.pnl = num(t, "profit", 0.0);
        x.bars = if entry_bar >= 0 && exit_bar >= 0 { exit_bar - entry_bar } else { 0 };
        x.exit_reason = if text(t, "exit_comment").is_empty() { text(t, "exit_id") } else { text(t, "exit_comment") };
    }
    let notional = x.entry_price * x.qty;
    x.pnl_pct = if notional > 0.0 { x.pnl / notional * 100.0 } else { 0.0 };
    x
}

fn fees_text(cfg: &Map<String, Value>) -> String {
    let ty = text(cfg, "commission_type");
    let value = num(cfg, "commission_value", 0.0);
    let slip = num(cfg, "slippage", 0.0);
    let v = qt_number(value);
    let fee = if value == 0.0 {
        "no commission".to_string()
    } else if ty == "percent" {
        format!("{v}% commission per order")
    } else if ty == "cash_per_contract" {
        format!("{v} commission per contract")
    } else {
        format!("{v} commission per order")
    };
    format!("Pine strategy: {fee}, {} ticks of slippage", qt_number(slip))
}

/// Does a source declare a strategy()? (a quick look at the text, no run)
pub fn is_strategy_source(source: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?m)^\s*strategy\s*\(").unwrap()).is_match(source)
}

/// The tester result of a run (the run must come from these bars)
pub fn from_run(run: &PineResult, bars: &[Bar]) -> StrategyResult {
    let mut out = StrategyResult { log: run.log.clone(), ms: run.ms, ..Default::default() };
    if !run.ok() {
        out.error = run.error.clone();
        return out;
    }
    if run.strategy.is_empty() || bars.is_empty() {
        out.error = "This script is not a strategy(): it places no orders. Add it to the chart as an indicator.".into();
        return out;
    }
    let st = &run.strategy;
    out.config = st.get("config").and_then(|v| v.as_object().cloned()).unwrap_or_default();
    out.totals = st.clone();
    for k in ["config", "closedtrades", "opentrades"] {
        out.totals.remove(k);
    }
    let capital = num(st, "initial_capital", num(&out.config, "initial_capital", 1_000_000.0));
    let closed: Vec<Map<String, Value>> = st.get("closedtrades").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|t| t.as_object().cloned()).collect()).unwrap_or_default();
    let open: Vec<Map<String, Value>> = st.get("opentrades").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|t| t.as_object().cloned()).collect()).unwrap_or_default();
    let r = &mut out.result;
    for t in &closed {
        r.trades.push(to_trade(t, bars, false));
    }
    for t in &open {
        r.trades.push(to_trade(t, bars, true));
    }
    // equity at each close: cash after the trades closed on or before the bar, plus the open ones at that close
    let n = bars.len() as i64;
    let mut realized = vec![0.0; n as usize + 1];
    struct Live {
        from: i64,
        to: i64,
        size: f64,
        entry: f64,
        entry_fee: f64,
    }
    let mut live: Vec<Live> = vec![];
    for t in &closed {
        let mut e = num(t, "entry_bar_index", -1.0) as i64;
        let mut x = num(t, "exit_bar_index", -1.0) as i64;
        if e < 0 {
            e = bar_at(bars, num(t, "entry_time", 0.0));
        }
        if x < 0 {
            x = bar_at(bars, num(t, "exit_time", 0.0));
        }
        if x >= 0 && x < n {
            realized[x as usize] += num(t, "profit", 0.0);
        }
        if e >= 0 && x > e {
            live.push(Live { from: e, to: x, size: num(t, "size", 0.0), entry: num(t, "entry_price", 0.0), entry_fee: num(t, "entry_commission", 0.0) });
        }
    }
    for t in &open {
        let mut e = num(t, "entry_bar_index", -1.0) as i64;
        if e < 0 {
            e = bar_at(bars, num(t, "entry_time", 0.0));
        }
        if e >= 0 {
            live.push(Live { from: e, to: n, size: num(t, "size", 0.0), entry: num(t, "entry_price", 0.0), entry_fee: num(t, "entry_commission", num(t, "commission", 0.0)) });
        }
    }
    let mut cash = capital;
    for i in 0..n {
        cash += realized[i as usize];
        let unreal: f64 = live.iter().filter(|l| i >= l.from && i < l.to).map(|l| l.size * (bars[i as usize].close - l.entry) - l.entry_fee).sum();
        r.equity.push(EquityPoint { time: bars[i as usize].time, value: cash + unreal });
    }
    // the tester's stats on these trades, with the script's own costs named
    let s = json!({ "initialCapital": jnum(capital), "feePct": 0, "slippagePct": 0, "spreadPct": 0 }).as_object().cloned().unwrap();
    r.stats = bt::stats(bars, &r.trades, &r.equity, &s);
    r.stats.fees_and_slippage = fees_text(&out.config);
    r.stats.has_fills = true;
    r.stats.fills = "orders filled by PineTS's broker emulator, as TradingView fills them".into();
    out
}

/// Runs and converts. Any thread.
pub fn run_strategy(source: &str, bars: &[Bar], options: &Options) -> StrategyResult {
    from_run(&pine::run(source, bars, options), bars)
}

// ------------------------------------------------------------------------------------------------ quant checks
/// PineTS's tick when the data says none (syminfo.mintick ?? 0.01)
const TICK: f64 = 0.01;

#[derive(Clone, Debug, Default)]
pub struct QuantResult {
    /// the base run failed, or the script is not a strategy()
    pub error: String,
    pub checks: Option<Checks>,
    /// PineTS runs made
    pub runs: i64,
    pub seconds: f64,
    /// stopped by the cancel flag: checks is empty
    pub cancelled: bool,
}

/// Quant checks of a Pine strategy() (the gold box of the Strategy tester): the same checks and gates as a rule
/// strategy, on versions of the script that PineTS runs:
///   - nearby settings: its first two whole-number inputs (input.int with a default of 2 or more), each ×0.6 … ×1.4
///     rounded (at least 2); every combination is one run (25 at most);
///   - cost stress: commission doubled; slippage tripled and at least 0.05 % of the median close a side, in ticks;
///   - every run with its own QuickJS runtime, all at once on the machine's cores.
pub fn quant_checks(source: &str, bars: &[Bar], options_in: &Options, mc_runs: usize, cancel: Option<Arc<AtomicBool>>) -> QuantResult {
    let clock = Instant::now();
    let mut options = options_in.clone();
    if cancel.is_some() {
        options.cancel = cancel;
    }
    let stopped = || options.cancel.as_ref().map(|c| c.load(Ordering::Relaxed)).unwrap_or(false);
    let cancelled = || QuantResult { cancelled: true, error: "The checks were stopped.".into(), seconds: clock.elapsed().as_secs_f64(), ..Default::default() };
    let fail = |e: String| QuantResult { error: e, ..Default::default() };
    if !is_strategy_source(source) {
        return fail("This script is not a strategy(): it places no orders. Add it to the chart as an indicator.".into());
    }
    let sc = pine::describe(source);
    if !sc.ok() {
        return fail(sc.error);
    }
    // the first two whole-number inputs (defaults of 2 or more), with the base run's values
    let mut tun: Vec<(String, f64)> = vec![];
    for m in &sc.inputs {
        if m["type"].as_str() != Some("int") {
            continue;
        }
        let title = m["title"].as_str().filter(|t| !t.is_empty()).or_else(|| m["name"].as_str()).unwrap_or("").to_string();
        let base = options.inputs.get(&title).and_then(|v| v.as_f64()).unwrap_or_else(|| m["defval"].as_f64().unwrap_or(NAN));
        if title.is_empty() || !(base >= 2.0) {
            continue;
        }
        tun.push((title, base));
        if tun.len() == 2 {
            break;
        }
    }
    const MULT: [f64; 5] = [0.6, 0.8, 1.0, 1.2, 1.4];
    let axes: Vec<Vec<f64>> = tun
        .iter()
        .map(|t| {
            let mut ax = vec![];
            for m in MULT {
                let v = 2.0f64.max((t.1 * m + 0.5).floor());
                if !ax.contains(&v) {
                    ax.push(v);
                }
            }
            ax
        })
        .collect();
    let tunables: Vec<Tunable> = tun.iter().zip(&axes).map(|(t, ax)| Tunable { label: t.0.clone(), base: t.1, values: ax.clone() }).collect();
    let grid: Vec<Vec<f64>> = match tun.len() {
        0 => vec![vec![]],
        1 => axes[0].iter().map(|&v| vec![v]).collect(),
        _ => axes[0].iter().flat_map(|&a| axes[1].iter().map(move |&b| vec![a, b])).collect(),
    };
    // every run: index 0 = the base, then the grid's other settings
    struct Job {
        inputs: Map<String, Value>,
        props: Map<String, Value>,
        is_base: bool,
        values: Vec<f64>,
    }
    let mut jobs: Vec<Job> = vec![Job { inputs: options.inputs.clone(), props: options.props.clone(), is_base: true, values: vec![] }];
    for vals in &grid {
        let mut inp = options.inputs.clone();
        let mut is_base = true;
        for (k, t) in tun.iter().enumerate() {
            inp.insert(t.0.clone(), jnum(vals[k]));
            if vals[k] != t.1 {
                is_base = false;
            }
        }
        if is_base {
            jobs[0].values = vals.clone();
            continue;
        }
        jobs.push(Job { inputs: inp, props: options.props.clone(), is_base: false, values: vals.clone() });
    }
    // cost stress needs the base config first: run the grid now, all at once
    let run_all = |jobs: &[Job]| -> Vec<StrategyResult> {
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).max(2);
        let results: Vec<parking_lot::Mutex<Option<StrategyResult>>> = jobs.iter().map(|_| parking_lot::Mutex::new(None)).collect();
        let next = std::sync::atomic::AtomicUsize::new(0);
        // the caller's symbol (syminfo, trading days) goes with the work to each thread
        let symbol = crate::core::pine_ind::current_symbol();
        std::thread::scope(|s| {
            for _ in 0..threads.min(jobs.len()) {
                s.spawn(|| {
                    let _sym = crate::core::pine_ind::SymbolScope::new(&symbol);
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= jobs.len() {
                            break;
                        }
                        if stopped() {
                            continue; // superseded: the runs not started yet are skipped
                        }
                        let mut o = options.clone();
                        o.inputs = jobs[i].inputs.clone();
                        o.props = jobs[i].props.clone();
                        *results[i].lock() = Some(run_strategy(source, bars, &o));
                    }
                });
            }
        });
        results.into_iter().map(|m| m.into_inner().unwrap_or_default()).collect()
    };
    let res = run_all(&jobs);
    if stopped() {
        return cancelled();
    }
    if !res[0].ok() {
        return fail(res[0].error.clone());
    }
    let mut variants = vec![];
    for vals in &grid {
        let mut one = RunOne { values: vals.clone(), is_base: false, result: BtResult::default() };
        if let Some((j, r)) = jobs.iter().zip(&res).find(|(j, _)| &j.values == vals) {
            one.is_base = j.is_base;
            if !j.is_base {
                if !r.ok() {
                    return fail(r.error.clone());
                }
                one.result = r.result.clone();
            }
        }
        variants.push(one);
    }
    // cost stress: the script's costs raised, the base settings run again
    let cfg = res[0].config.clone();
    let commission = num(&cfg, "commission_value", 0.0);
    let slippage = num(&cfg, "slippage", 0.0);
    let mut closes: Vec<f64> = bars.iter().map(|b| b.close).collect();
    closes.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let med = if closes.is_empty() { NAN } else { closes[closes.len() / 2] };
    let ticks = (slippage * 3.0).max(if med.is_finite() { (med * 0.0005 / TICK).round() } else { 0.0 });
    let slip_pct = if med.is_finite() && med > 0.0 { ticks * TICK / med * 100.0 } else { NAN };
    let mut stress_props = options.props.clone();
    stress_props.insert("commission_value".into(), jnum(commission * 2.0));
    stress_props.insert("slippage".into(), jnum(ticks));
    let stressed = run_all(&[Job { inputs: options.inputs.clone(), props: stress_props, is_base: false, values: vec![] }]).remove(0);
    if stopped() {
        return cancelled();
    }
    if !stressed.ok() {
        return fail(stressed.error);
    }
    let ty = text(&cfg, "commission_type");
    let cost_text = Box::new(move |np: f64| {
        let np_text = if np.is_nan() { "n/a".to_string() } else { format!("{}{}", if np >= 0.0 { "+" } else { "" }, num_str(np)) };
        let fee = if commission == 0.0 {
            "no commission to double".to_string()
        } else if ty == "percent" {
            format!("{}% commission", num_str(commission * 2.0))
        } else {
            format!("{} commission", num_str(commission * 2.0))
        };
        format!("{np_text}% with {fee} and {} ticks of slippage, {}% a side (needs above 0)", num_str(ticks), num_str(to_fixed(slip_pct, 3).parse::<f64>().unwrap_or(NAN)))
    });
    // Monte Carlo: the account moves by the share the script put in, measured on the base run's trades
    let base = res[0].result.clone();
    let equity_at: HashMap<i64, f64> = base.equity.iter().map(|e| (e.time, e.value)).collect();
    let (mut sum, mut n) = (0.0, 0);
    for t in &base.trades {
        let eq = equity_at.get(&t.entry_time).copied().unwrap_or(NAN);
        if eq.is_finite() && eq > 0.0 {
            sum += t.entry_price * t.qty / eq * 100.0;
            n += 1;
        }
    }
    let size_pct = if n > 0 { sum / n as f64 } else { 100.0 };
    let runs = RunSet { base, tunables, variants, stressed: stressed.result, cost_text, size_pct };
    match quant::checks_from(bars, &runs, mc_runs) {
        Ok(c) => QuantResult { checks: Some(c), runs: jobs.len() as i64 + 1, seconds: clock.elapsed().as_secs_f64(), ..Default::default() },
        Err(e) => fail(e.to_string()),
    }
}
