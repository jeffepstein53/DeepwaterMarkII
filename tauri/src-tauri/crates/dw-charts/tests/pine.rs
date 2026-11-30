//! Ports of tests/charts/core/pine_reference_tests.cpp, pine_indicators_tests.cpp, pine_strategy_tests.cpp and
//! pine_quant_tests.cpp.
//!
//! The user's rule (2026-11-18): Pine is the definition of an indicator, Charts' engine executes it. Every indicator
//! with a definition in docs/charts/pine/<id>.pine is computed both ways on real BTCUSDT bars from Binance
//! (tests/charts/core/fixtures/binance-btcusdt-{1d,1h,5m,1m}.csv) with its defaults and some other settings, and every
//! output must agree: the same bars without a value (na), every value within 1e-9 relative.
mod common;
use common::*;
use dw_charts::core::backtest as bt;
use dw_charts::core::ind::{self, IndResult};
use dw_charts::core::pine::{self, Options};
use dw_charts::core::pine_ind::{self, ChartScope};
use dw_charts::core::pine_strategy;
use dw_charts::core::quant;
use dw_charts::core::{Bar, Bars, Params};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

fn p(v: Value) -> Params {
    v.as_object().cloned().unwrap()
}
fn btc_days() -> &'static Bars {
    static B: OnceLock<Bars> = OnceLock::new();
    B.get_or_init(btc)
}
fn days() -> &'static Bars {
    static B: OnceLock<Bars> = OnceLock::new();
    B.get_or_init(|| csv_bars("binance-btcusdt-1d.csv"))
}
fn sets() -> &'static Vec<(&'static str, Bars)> {
    static S: OnceLock<Vec<(&'static str, Bars)>> = OnceLock::new();
    S.get_or_init(|| {
        vec![
            ("1D", csv_bars("binance-btcusdt-1d.csv")),
            ("1h", csv_bars("binance-btcusdt-1h.csv")),
            ("5m", csv_bars("binance-btcusdt-5m.csv")),
            ("1m", csv_bars("binance-btcusdt-1m.csv")),
        ]
    })
}
fn definition(id: &str) -> String {
    std::fs::read_to_string(pine_definitions().join(format!("{id}.pine"))).unwrap_or_default()
}
fn cases() -> Vec<(&'static str, Params)> {
    vec![
        ("sma", p(json!({}))),
        ("sma", p(json!({"length": 50}))),
        ("sma", p(json!({"length": 200}))),
        ("sma", p(json!({"length": 20, "source": "hl2"}))),
        ("ema", p(json!({}))),
        ("ema", p(json!({"length": 20}))),
        ("ema", p(json!({"length": 50}))),
        ("ema", p(json!({"length": 200}))),
        ("bb", p(json!({}))),
        ("bb", p(json!({"length": 50, "mult": 2.5}))),
        ("bb", p(json!({"source": "hlc3"}))),
        ("bbpb", p(json!({}))),
        ("bbw", p(json!({}))),
        ("rsi", p(json!({}))),
        ("rsi", p(json!({"length": 7, "maLength": 0}))),
        ("macd", p(json!({}))),
        ("macd", p(json!({"fast": 5, "slow": 35, "signal": 5}))),
        ("atr", p(json!({}))),
        ("atr", p(json!({"length": 7}))),
        ("dmi", p(json!({}))),
        ("dmi", p(json!({"diLength": 10, "adxSmoothing": 20}))),
        ("stoch", p(json!({}))),
        ("stoch", p(json!({"smoothK": 3}))),
        ("obv", p(json!({}))),
        ("vwap", p(json!({}))),
        ("vwap", p(json!({"anchor": "week"}))),
        ("vwap", p(json!({"anchor": "month"}))),
    ]
}

#[derive(Default)]
struct Outcome {
    where_: String,
    error: String,
    worst: f64,
    values: usize,
}

fn compare(id: &str, params: &Params, set: &str, bars: &[Bar], source: &str) -> Outcome {
    let mut o = Outcome { where_: format!("{id} {set} {}", Value::Object(params.clone())), ..Default::default() };
    let mine = match ind::compute(id, bars, params) {
        Ok(r) => r,
        Err(e) => {
            o.error = format!("Charts threw: {e}");
            return o;
        }
    };
    let opt = Options { symbol: "BINANCE:BTCUSDT".into(), inputs: params.clone(), timeout_ms: 120000, ..Default::default() };
    let r = pine::run(source, bars, &opt);
    if !r.ok() {
        o.error = format!("Pine: {}", r.error);
        return o;
    }
    let def = ind::by_id(id).unwrap();
    for out in &def.outputs {
        let Some(pl) = r.plot(&out.key) else {
            o.error = format!("no Pine plot \"{}\"", out.key);
            return o;
        };
        let m = mine.value(&out.key);
        if m.len() != pl.values.len() {
            o.error = format!("{}: {} values vs {}", out.key, m.len(), pl.values.len());
            return o;
        }
        for (i, (&a, &b)) in m.iter().zip(&pl.values).enumerate() {
            o.values += 1;
            if a.is_nan() != b.is_nan() {
                o.error = format!("{}[{i}]: Charts {a}, Pine {b} (one has no value)", out.key);
                return o;
            }
            if a.is_nan() {
                continue;
            }
            let rel = (a - b).abs() / 1f64.max(b.abs());
            o.worst = o.worst.max(rel);
            if rel > 1e-9 {
                o.error = format!("{}[{i}]: Charts {a}, Pine {b}", out.key);
                return o;
            }
        }
    }
    o
}

// ------------------------------------------------------------------------------------------------ pine reference

#[test]
fn pine_reference_the_fixtures_are_real_btcusdt_bars_the_definitions_are_there() {
    assert_eq!(sets()[0].1.len(), 3379);
    assert_eq!(sets()[0].1[0].time, 1502928000); // 2017-08-17, Binance's first BTCUSDT day
    for s in &sets()[1..] {
        assert_eq!(s.1.len(), 5000);
    }
    let ids: HashSet<&str> = cases().iter().map(|c| c.0).collect();
    for id in &ids {
        assert!(!definition(id).is_empty(), "{id}.pine");
        assert!(ind::by_id(id).is_some(), "{id}");
    }
    // every definition file is tested
    for e in std::fs::read_dir(pine_definitions()).unwrap().flatten() {
        let path = e.path();
        if path.extension().map(|x| x == "pine").unwrap_or(false) {
            let stem = path.file_stem().unwrap().to_string_lossy().into_owned();
            assert!(ids.contains(stem.as_str()), "{stem}.pine is not tested");
        }
    }
}

#[test]
fn pine_reference_every_charts_indicator_with_a_pine_definition_equals_it_on_1d_1h_5m_1m_btcusdt() {
    let jobs: Vec<(&str, Params, &str, &Bars)> = cases().into_iter().flat_map(|(id, prm)| sets().iter().map(move |s| (id, prm.clone(), s.0, &s.1))).collect();
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).max(2);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results = parking_lot::Mutex::new(Vec::new());
    let clock = Instant::now();
    std::thread::scope(|sc| {
        for _ in 0..threads {
            std::thread::Builder::new()
                .stack_size(16 << 20)
                .spawn_scoped(sc, || loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    let Some((id, prm, set, bars)) = jobs.get(k) else { break };
                    let o = compare(id, prm, set, bars, &definition(id));
                    results.lock().push(o);
                })
                .unwrap();
        }
    });
    let results = results.into_inner();
    assert_eq!(results.len(), jobs.len());
    let mut worst: BTreeMap<String, f64> = BTreeMap::new();
    let mut values = 0;
    let mut fails = vec![];
    for o in &results {
        if !o.error.is_empty() {
            fails.push(format!("{}: {}", o.where_, o.error));
        }
        let id = o.where_.split(' ').next().unwrap().to_string();
        let w = worst.entry(id).or_insert(0.0);
        *w = w.max(o.worst);
        values += o.values;
    }
    println!(
        "    {} runs, {values} values, {:.1} s; largest relative difference per indicator: {}",
        results.len(),
        clock.elapsed().as_secs_f64(),
        worst.iter().map(|(k, v)| format!("{k} {v:.2e}")).collect::<Vec<_>>().join(", ")
    );
    assert!(fails.is_empty(), "{}", fails.join("\n"));
}

// ------------------------------------------------------------------------------------------------ pine indicators

const SCRIPT: &str = r#"//@version=5
indicator("Test MAs", shorttitle="TMA", overlay=true)
len = input.int(14, "Length", minval=1, maxval=400)
mult = input.float(2.0, "Mult", step=0.5)
src = input.source(close, "Source")
on = input.bool(true, "Show")
kind = input.string("EMA", "Kind", options=["SMA", "EMA"])
col = input.color(color.red, "Colour")
ma = kind == "SMA" ? ta.sma(src, len) : ta.ema(src, len)
plot(on ? ma : na, "MA", color = ma > ma[1] ? color.green : color.red, linewidth=2)
plot(ta.stdev(src, len) * mult, "Dev", style=plot.style_histogram, color=color.gray)
plot(ma, "Dots", style=plot.style_circles)
hline(50000, "Level")
plotshape(ta.crossover(close, ma), "Up", shape.triangleup, location.belowbar, color.green, text="buy")
plotchar(ta.crossunder(close, ma), "Down", "x", location.abovebar, color.red)
barcolor(close > open ? color.teal : na)
bgcolor(close > ma ? color.new(color.green, 90) : na)
"#;

fn write_temp(tag: &str, name: &str, text: &str) -> std::path::PathBuf {
    let path = temp_dir(tag).join(name);
    std::fs::write(&path, text).unwrap();
    path
}
/// Unregisters what a test loaded (other tests walk the whole registry).
struct Unregister(Vec<String>);
impl Drop for Unregister {
    fn drop(&mut self) {
        for id in &self.0 {
            ind::unregister_indicator(id);
            pine_ind::forget(id);
        }
    }
}
/// calc on a thread of its own (the off-chart path: the script runs and the call waits).
fn calc_on_thread(d: &ind::DefPtr, bars: &[Bar], params: &Params) -> IndResult {
    let (d, bars, params) = (d.clone(), bars.to_vec(), params.clone());
    std::thread::Builder::new().stack_size(16 << 20).spawn(move || d.calc.as_ref().unwrap()(&bars, &params).unwrap()).unwrap().join().unwrap()
}
/// Waits for the event charts.pineReady (the Qt Cache::ready signal).
fn wait_ready(rx: &mut tokio::sync::broadcast::Receiver<dw_core::events::Event>, ms: u64) -> bool {
    let until = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < until {
        match rx.try_recv() {
            Ok(e) if e.topic == "charts.pineReady" => return true,
            Ok(_) => {}
            Err(tokio::sync::broadcast::error::TryRecvError::Empty) => std::thread::sleep(Duration::from_millis(10)),
            Err(tokio::sync::broadcast::error::TryRecvError::Lagged(_)) => {}
            Err(_) => return false,
        }
    }
    false
}

#[test]
fn pine_indicators_a_pine_file_loads_as_indicator_pine_name_with_its_inputs_outputs_and_levels() {
    let l = pine_ind::load_file(&write_temp("pi1", "test-mas.pine", SCRIPT));
    let _g = Unregister(vec![l.id.clone()]);
    assert!(l.error.is_empty(), "{}", l.error);
    assert_eq!(l.id, "pine:test-mas");
    let d = ind::by_id(&l.id).unwrap();
    assert_eq!(d.name, "Test MAs (TMA)");
    assert!(d.overlay);
    assert_eq!(d.group, "Pine Script");
    let keys: Vec<&str> = d.inputs.iter().map(|i| i.key.as_str()).collect();
    let types: Vec<&str> = d.inputs.iter().map(|i| i.kind.as_str()).collect();
    // the colour input is not editable yet; the first source input is "source"
    assert_eq!(keys, vec!["Length", "Mult", "source", "Show", "Kind"]);
    assert_eq!(types, vec!["int", "float", "source", "select", "select"]);
    assert_eq!(d.inputs[0].def.as_f64(), Some(14.0));
    assert_eq!(d.inputs[0].min, 1.0);
    assert_eq!(d.inputs[0].max, 400.0);
    assert_eq!(d.inputs[3].options, vec!["true", "false"]);
    assert_eq!(d.inputs[4].options, vec!["SMA", "EMA"]);
    let outs: Vec<&str> = d.outputs.iter().map(|o| o.key.as_str()).collect();
    let kinds: Vec<&str> = d.outputs.iter().map(|o| o.kind.as_str()).collect();
    assert_eq!(outs, vec!["MA", "Dev", "Dots"]);
    assert_eq!(kinds, vec!["line", "histogram", "line"]);
    assert_eq!(d.outputs[2].extra.get("dots").and_then(|v| v.as_bool()), Some(true));
    assert_eq!(d.outputs[0].line_width, 2);
    assert_eq!(d.levels, vec![50000.0]);
}

#[test]
fn pine_indicators_off_a_chart_calc_runs_the_script_and_gives_outputs_colours_markers_and_bar_colours() {
    let l = pine_ind::load_file(&write_temp("pi2", "test-mas2.pine", SCRIPT));
    let _g = Unregister(vec![l.id.clone()]);
    assert!(l.error.is_empty(), "{}", l.error);
    let d = ind::by_id(&l.id).unwrap();
    let b = btc_days();
    let r = calc_on_thread(&d, b, &ind::defaults(&l.id));
    assert!(r.error.is_empty(), "{}", r.error);
    assert!(!r.pending);
    assert!(r.series.contains_key("MA") && r.series.contains_key("Dev") && r.series.contains_key("Dots"));
    assert_eq!(r.value("MA").len(), b.len());
    // EMA 14 of the closes, the first value at bar 13
    assert!(r.value("MA")[12].is_nan() && r.value("MA")[13].is_finite());
    let colors = r.series_colors.get("MA").cloned().unwrap_or_default();
    assert_eq!(colors.len(), b.len()); // green / red by slope
    assert!(colors.iter().any(|c| c.eq_ignore_ascii_case("#4CAF50")));
    assert!(!r.markers.is_empty());
    assert!(r.markers.iter().any(|m| m.shape == "arrowUp" && m.position == "belowBar" && m.text == "buy"));
    assert!(r.markers.iter().any(|m| m.position == "aboveBar" && m.text == "x"));
    assert_eq!(r.bar_colors.len(), b.len());
    let mut teal = 0;
    for (i, c) in r.bar_colors.iter().enumerate() {
        if !c.is_empty() {
            teal += 1;
            assert!(b[i].close > b[i].open);
        }
    }
    assert!(teal > 100);
}

#[test]
fn pine_indicators_settings_reach_the_script_length_a_switch_a_select_the_source() {
    let l = pine_ind::load_file(&write_temp("pi3", "test-mas3.pine", SCRIPT));
    let _g = Unregister(vec![l.id.clone()]);
    let d = ind::by_id(&l.id).unwrap();
    let b = btc_days();
    let mut prm = ind::defaults(&l.id);
    prm.insert("Length".into(), json!(30));
    prm.insert("Kind".into(), json!("SMA"));
    prm.insert("source".into(), json!("high"));
    let a = calc_on_thread(&d, b, &prm);
    // SMA 30 of the highs at the last bar
    let s: f64 = b[b.len() - 30..].iter().map(|x| x.high).sum();
    assert!(close(*a.value("MA").last().unwrap(), s / 30.0, 1e-6));
    prm.insert("Show".into(), json!("false"));
    let r = calc_on_thread(&d, b, &prm);
    assert!(r.value("MA").last().unwrap().is_nan());
}

#[test]
fn pine_indicators_while_a_chart_draws_the_first_call_is_pending_the_result_comes_with_ready() {
    let l = pine_ind::load_file(&write_temp("pi4", "test-async.pine", SCRIPT));
    let _g = Unregister(vec![l.id.clone()]);
    let d = ind::by_id(&l.id).unwrap();
    let calc = d.calc.clone().unwrap();
    let prm = ind::defaults(&l.id);
    let mut rx = dw_core::events::subscribe();
    let _chart = ChartScope::new("BINANCE:BTCUSDT");
    let t = Instant::now();
    let first = calc(btc_days(), &prm).unwrap();
    assert!(t.elapsed() < Duration::from_millis(200)); // never waits for the script
    assert!(first.pending);
    assert!(wait_ready(&mut rx, 30000));
    let second = calc(btc_days(), &prm).unwrap();
    assert!(!second.pending);
    assert!(second.series.contains_key("MA"));
    // one more bar: no wait, the last result padded with a blank at the new bar, then the new one
    let mut more = btc_days().clone();
    let mut nb = *more.last().unwrap();
    nb.time += 86400;
    more.push(nb);
    let stale = calc(&more, &prm).unwrap();
    assert!(!stale.pending);
    assert_eq!(stale.value("MA").len(), more.len());
    assert!(stale.value("MA").last().unwrap().is_nan());
    assert!(wait_ready(&mut rx, 30000));
    let fresh = calc(&more, &prm).unwrap();
    assert!(fresh.value("MA").last().unwrap().is_finite());
}

#[test]
fn pine_indicators_outside_a_chart_calc_answers_at_once_and_the_chart_finds_it_after() {
    let l = pine_ind::load_file(&write_temp("pi5", "test-sync.pine", SCRIPT));
    let _g = Unregister(vec![l.id.clone()]);
    let d = ind::by_id(&l.id).unwrap();
    let calc = d.calc.clone().unwrap();
    let mut prm = ind::defaults(&l.id);
    prm.insert("Length".into(), json!(21));
    let now = calc(btc_days(), &prm).unwrap(); // no chart scope
    assert!(!now.pending);
    assert!(now.value("MA").last().unwrap().is_finite());
    let t = Instant::now();
    let _chart = ChartScope::new("");
    let again = calc(btc_days(), &prm).unwrap();
    assert!(!again.pending);
    assert!(t.elapsed() < Duration::from_millis(50)); // kept: no second run
    assert_eq!(again.value("MA").last(), now.value("MA").last());
}

#[test]
fn pine_indicators_titles_with_spaces_become_valid_keys_the_shorttitle_names_it_a_2nd_source_is_a_select() {
    let l = pine_ind::load_file(&write_temp(
        "pi6",
        "spaces.pine",
        "//@version=5\nindicator(\"Two EMAs crossing\", shorttitle=\"2EMA\", overlay=true)\n\
         fastLen = input.int(9, \"Fast EMA\")\nslowLen = input.int(21, \"Slow EMA\")\n\
         a = input.source(close, \"Source A\")\nb = input.source(open, \"Source B\")\n\
         plot(ta.ema(a, fastLen), \"Fast line\")\nplot(ta.ema(b, slowLen), \"Slow line\")\n",
    ));
    let _g = Unregister(vec![l.id.clone()]);
    assert!(l.error.is_empty(), "{}", l.error);
    let d = ind::by_id(&l.id).unwrap();
    assert_eq!(d.name, "Two EMAs crossing (2EMA)");
    let keys: Vec<&str> = d.inputs.iter().map(|i| i.key.as_str()).collect();
    let types: Vec<&str> = d.inputs.iter().map(|i| i.kind.as_str()).collect();
    assert_eq!(keys, vec!["Fast_EMA", "Slow_EMA", "source", "Source_B"]);
    assert_eq!(types, vec!["int", "int", "source", "select"]);
    assert_eq!(d.inputs[0].label, "Fast EMA");
    let outs: Vec<&str> = d.outputs.iter().map(|o| o.key.as_str()).collect();
    assert_eq!(outs, vec!["Fast_line", "Slow_line"]);
    let mut prm = ind::defaults(&l.id);
    prm.insert("Slow_EMA".into(), json!(5));
    prm.insert("Source_B".into(), json!("high"));
    let r = calc_on_thread(&d, btc_days(), &prm);
    assert!(r.series.contains_key("Fast_line") && r.series.contains_key("Slow_line"));
    // EMA 5 of the highs: seeded with the SMA of the first 5, then recursive
    let b = btc_days();
    let mut e = b[..5].iter().map(|x| x.high).sum::<f64>() / 5.0;
    for x in &b[5..] {
        e += (x.high - e) * (2.0 / 6.0);
    }
    assert!(close(*r.value("Slow_line").last().unwrap(), e, 1e-6));
}

#[test]
fn pine_indicators_a_broken_script_is_refused_with_the_error_a_library_too() {
    let bad = pine_ind::load_file(&write_temp("pi7", "bad.pine", "//@version=5\nindicator(\"Bad\")\nplot(close +)\n"));
    let _g = Unregister(vec![bad.id.clone()]);
    assert!(!bad.error.is_empty());
    assert!(ind::by_id(&bad.id).is_none());
    let lib = pine_ind::load_file(&write_temp("pi8", "lib.pine", "//@version=5\nlibrary(\"Lib\")\nexport f(x) => x * 2\n"));
    let _g2 = Unregister(vec![lib.id.clone()]);
    assert!(!lib.error.is_empty());
    assert!(pine_ind::check("//@version=5\nindicator(\"Fine\")\nplot(close)\n").is_empty());
}

// ------------------------------------------------------------------------------------------------ pine strategy

const EMA_CROSS: &str = r#"//@version=5
strategy("EMA cross", overlay=true, initial_capital=10000, default_qty_type=strategy.percent_of_equity, default_qty_value=100)
fast = ta.ema(close, 9)
slow = ta.ema(close, 21)
if ta.crossover(fast, slow)
    strategy.entry("Long", strategy.long)
if ta.crossunder(fast, slow)
    strategy.close("Long", comment="Cross down")
"#;

fn rules_strategy() -> Params {
    p(json!({
        "indicators": {"fast": {"id": "ema", "params": {"length": 9}}, "slow": {"id": "ema", "params": {"length": 21}}},
        "entryLong": [{"left": "fast", "op": "crossesAbove", "right": "slow"}],
        "exitLong": [{"left": "fast", "op": "crossesBelow", "right": "slow"}],
        "initialCapital": 10000, "positionPct": 100, "feePct": 0, "slippagePct": 0, "spreadPct": 0
    }))
}

#[test]
fn pine_strategy_an_ema_cross_in_pine_trades_on_the_same_bars_at_the_same_prices_as_the_same_rules() {
    let bars = days();
    assert!(bars.len() > 3000);
    let ps = pine_strategy::run_strategy(EMA_CROSS, bars, &Options { symbol: "BINANCE:BTCUSDT".into(), ..Default::default() });
    assert!(ps.ok(), "{}", ps.error);
    let rules = bt::backtest(bars, &rules_strategy(), &[]).unwrap();
    // Charts closes a trade still open at the end ("End of data"); Pine keeps it open (valued at the last close)
    let (a, b) = (&ps.result.trades, &rules.trades);
    assert!(a.len() > 50);
    assert_eq!(a.len(), b.len());
    for (i, (x, y)) in a.iter().zip(b).enumerate() {
        assert!(
            x.side == y.side && x.entry_time == y.entry_time && x.exit_time == y.exit_time && x.entry_price == y.entry_price && x.exit_price == y.exit_price,
            "trade {i}: Pine {} {}→{} {}→{}, rules {} {}→{} {}→{}",
            x.side,
            x.entry_time,
            x.exit_time,
            x.entry_price,
            x.exit_price,
            y.side,
            y.entry_time,
            y.exit_time,
            y.entry_price,
            y.exit_price
        );
    }
}

#[test]
fn pine_strategy_the_equity_curve_ends_at_pinets_own_equity_trades_stats_and_costs_are_filled_in() {
    let bars = days();
    let ps = pine_strategy::run_strategy(EMA_CROSS, bars, &Options::default());
    assert!(ps.ok(), "{}", ps.error);
    let r = &ps.result;
    assert_eq!(r.equity.len(), bars.len());
    assert_eq!(r.equity[0].time, bars[0].time);
    let num = |k: &str| ps.totals.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0);
    let pine_equity = num("equity") + num("openprofit");
    assert!((r.equity.last().unwrap().value - pine_equity).abs() <= 1e-6 * pine_equity.abs().max(1.0));
    assert_eq!(r.stats.total_trades, r.trades.len() as i64);
    assert!(r.stats.net_profit_pct.is_finite());
    assert!(r.stats.max_drawdown_pct.is_finite());
    assert!(r.stats.fees_and_slippage.contains("no commission"), "{}", r.stats.fees_and_slippage);
    assert!(r.stats.has_fills);
    for t in &r.trades {
        assert_eq!(t.side, "long");
        assert!(t.qty > 0.0);
        assert!(t.bars >= 0);
        if t.exit_reason != "Open" {
            assert_eq!(t.exit_reason, "Cross down");
        }
    }
    assert_eq!(ps.config.get("initial_capital").and_then(|v| v.as_f64()), Some(10000.0));
}

#[test]
fn pine_strategy_a_trade_still_open_at_the_end_is_kept_as_open_valued_at_the_last_close_shorts_are_shorts() {
    let bars = days();
    let ps = pine_strategy::run_strategy(
        "//@version=5\nstrategy(\"Short once\", initial_capital=1000, commission_type=strategy.commission.percent, commission_value=0.1)\nif bar_index == 100\n    strategy.entry(\"S\", strategy.short, qty=0.01)\n",
        bars,
        &Options::default(),
    );
    assert!(ps.ok(), "{}", ps.error);
    assert_eq!(ps.result.trades.len(), 1);
    let t = &ps.result.trades[0];
    assert_eq!(t.side, "short");
    assert_eq!(t.exit_reason, "Open");
    assert_eq!(t.exit_time, bars.last().unwrap().time);
    assert!(close(t.qty, 0.01, 1e-12));
    // short: gains when the price falls, minus the entry commission (0.1 % of the entry value)
    assert!(close(t.pnl, 0.01 * (t.entry_price - bars.last().unwrap().close) - 0.001 * 0.01 * t.entry_price, 1e-6));
    assert!(ps.result.stats.fees_and_slippage.contains("0.1% commission"));
}

#[test]
fn pine_strategy_an_indicator_is_not_a_strategy_the_text_check_tells_them_apart() {
    assert!(!pine_strategy::run_strategy("//@version=5\nindicator(\"I\")\nplot(close)\n", days(), &Options::default()).ok());
    assert!(pine_strategy::is_strategy_source(EMA_CROSS));
    assert!(!pine_strategy::is_strategy_source("//@version=5\nindicator(\"I\")\nplot(close)\n"));
}

#[test]
fn pine_strategy_added_to_a_chart_as_an_indicator_it_takes_its_strategy_title_and_overlay() {
    let l = pine_ind::load_file(&write_temp("ps1", "ema-cross.pine", &format!("{EMA_CROSS}plot(ta.ema(close, 9), \"Fast\")\n")));
    let _g = Unregister(vec![l.id.clone()]);
    assert!(l.error.is_empty(), "{}", l.error);
    let d = ind::by_id(&l.id).unwrap();
    assert!(d.name == "EMA cross" && d.overlay);
}

#[test]
fn pine_strategy_a_pine_indicator_in_a_rule_strategy_gives_the_same_trades_as_the_built_in_it_copies() {
    let l = pine_ind::load_file(&write_temp(
        "ps2",
        "my-ema-rule.pine",
        "//@version=5\nindicator(\"My EMA\", overlay=true)\nlength = input.int(9, \"length\")\nplot(ta.ema(close, length), \"value\")\n",
    ));
    let _g = Unregister(vec![l.id.clone()]);
    assert!(l.error.is_empty(), "{}", l.error);
    // the tester runs outside any chart: the Pine values come at once, not "pending"
    let mut with_pine = rules_strategy();
    with_pine.insert("indicators".into(), json!({"fast": {"id": l.id, "params": {"length": 9}}, "slow": {"id": l.id, "params": {"length": 21}}}));
    let a = bt::backtest(days(), &with_pine, &[]).unwrap();
    let b = bt::backtest(days(), &rules_strategy(), &[]).unwrap();
    assert!(a.trades.len() > 50);
    assert_eq!(a.trades.len(), b.trades.len());
    assert!(a.trades.iter().zip(&b.trades).all(|(x, y)| x.entry_time == y.entry_time && x.exit_time == y.exit_time));
    assert!(close(a.stats.net_profit_pct, b.stats.net_profit_pct, 0.01));
}

// ------------------------------------------------------------------------------------------------ pine quant

const PINE: &str = r#"//@version=5
strategy("EMA cross", overlay=true, initial_capital=10000, default_qty_type=strategy.percent_of_equity, default_qty_value=100)
fastLen = input.int(9, "Fast")
slowLen = input.int(21, "Slow")
fast = ta.ema(close, fastLen)
slow = ta.ema(close, slowLen)
if ta.crossover(fast, slow)
    strategy.entry("Long", strategy.long)
if ta.crossunder(fast, slow)
    strategy.close("Long")
"#;

fn gate<'a>(c: &'a quant::Checks, key: &str) -> Option<&'a quant::Gate> {
    c.gates.iter().find(|g| g.key == key)
}

#[test]
fn pine_quant_an_ema_cross_in_pine_gets_the_same_settings_trades_and_verdicts_as_the_same_rules() {
    let pr = pine_strategy::quant_checks(PINE, days(), &Options { symbol: "BINANCE:BTCUSDT".into(), ..Default::default() }, 500, None);
    assert!(pr.error.is_empty(), "{}", pr.error);
    let qo = quant::Options { mc_runs: 500, indicator_order: vec!["fast".into(), "slow".into()], ..Default::default() };
    let r = quant::quant_checks(days(), &rules_strategy(), &qo, None).unwrap();
    let c = pr.checks.as_ref().unwrap();
    println!("    {} PineTS runs in {:.1} s", pr.runs, pr.seconds);
    // the same settings tried: Fast 5 7 9 11 13 × Slow 13 17 21 25 29
    assert_eq!(c.tunables.len(), 2);
    assert_eq!(c.variants.len(), 25);
    assert_eq!(c.variants.len(), r.variants.len());
    assert_eq!(c.tunables[0].values, vec![5.0, 7.0, 9.0, 11.0, 13.0]);
    assert_eq!(c.tunables[1].values, vec![13.0, 17.0, 21.0, 25.0, 29.0]);
    // each setting: the same number of trades, about the same Sharpe (Pine sizes at the signal's close, Charts at the fill)
    let mut worst_sharpe = 0f64;
    for (a, b) in c.variants.iter().zip(&r.variants) {
        assert_eq!(a.values, b.values);
        assert_eq!(a.trades, b.trades, "trades of {:?}", a.values);
        worst_sharpe = worst_sharpe.max((a.sharpe - b.sharpe).abs());
    }
    assert!(worst_sharpe < 0.02, "{worst_sharpe}");
    // the verdicts
    let (cw, rw) = (c.walk_forward.as_ref().unwrap(), r.walk_forward.as_ref().unwrap());
    for (a, b) in cw.folds.iter().zip(&rw.folds) {
        assert_eq!(a.chosen, b.chosen);
    }
    assert!(close(cw.oos_sharpe, rw.oos_sharpe, 0.02));
    assert!(close(c.pbo.unwrap().pbo, r.pbo.unwrap().pbo, 0.05));
    assert!(close(c.dsr, r.dsr, 0.02));
    assert!(close(c.robustness.as_ref().unwrap().share, r.robustness.as_ref().unwrap().share, 5.0));
    for k in ["wf", "pbo", "dsr", "robust"] {
        assert_eq!(gate(c, k).unwrap().pass, gate(&r, k).unwrap().pass, "gate {k}");
    }
    // cost stress: a run with the costs raised, worse than the base
    assert!(gate(c, "cost").unwrap().value.contains("ticks of slippage"));
    assert!(c.cost_stress < c.base_net_pct);
    assert!(c.monte_carlo.is_some());
}

#[test]
fn pine_quant_a_strategy_without_whole_number_inputs_still_gets_the_checks_that_apply_an_indicator_none() {
    let pr = pine_strategy::quant_checks(
        "//@version=5\nstrategy(\"Fixed\", initial_capital=10000, default_qty_type=strategy.percent_of_equity, default_qty_value=50, commission_type=strategy.commission.percent, commission_value=0.1)\nif ta.crossover(ta.sma(close, 10), ta.sma(close, 30))\n    strategy.entry(\"L\", strategy.long)\nif ta.crossunder(ta.sma(close, 10), ta.sma(close, 30))\n    strategy.close(\"L\")\n",
        days(),
        &Options::default(),
        200,
        None,
    );
    assert!(pr.error.is_empty(), "{}", pr.error);
    let c = pr.checks.as_ref().unwrap();
    assert!(c.tunables.is_empty());
    assert_eq!(c.variants.len(), 1);
    assert!(gate(c, "cost").is_some() && gate(c, "dsr").is_some());
    assert!(gate(c, "wf").is_none() && gate(c, "robust").is_none());
    assert!(gate(c, "cost").unwrap().value.contains("0.2% commission"));
    assert!(!pine_strategy::quant_checks("//@version=5\nindicator(\"I\")\nplot(close)\n", days(), &Options::default(), 2000, None).error.is_empty());
}

// A superseded quant-checks run can stop: the flag is read between the backtests (rules) and by every PineTS run's
// interrupt handler (Pine). The panel sets it when a newer request replaces the run.
#[test]
fn quant_checks_a_cancel_flag_stops_the_rule_and_the_pine_checks() {
    let stop = AtomicBool::new(true);
    let r = quant::quant_checks(days(), &rules_strategy(), &quant::Options::new(), Some(&stop)).unwrap();
    assert!(r.cancelled);
    assert!(r.variants.is_empty());
    stop.store(false, Ordering::Relaxed);
    let qo = quant::Options { mc_runs: 50, ..Default::default() };
    assert!(!quant::quant_checks(days(), &rules_strategy(), &qo, Some(&stop)).unwrap().cancelled); // not set: to the end
    // Pine: set while the 25 runs are under way
    let later = Arc::new(AtomicBool::new(false));
    let l2 = later.clone();
    let t = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(150));
        l2.store(true, Ordering::Relaxed);
    });
    let pr = pine_strategy::quant_checks(PINE, days(), &Options::default(), 50, Some(later));
    t.join().unwrap();
    assert!(pr.cancelled);
    assert!(!pr.error.is_empty());
}
