//! Port of tests/charts/core/indicators_tests.cpp (quant-terminal test/indicators.test.js): the textbook formulas
//! against naive versions, every built-in on real data, registration and the custom format check.
mod common;
use common::*;
use dw_charts::core::ind::{self, defs, validate, Def, Input, IndResult, Marker, Output};
use dw_charts::core::{Bar, Bars, Params, Series, NAN};
use parking_lot::Mutex;
use serde_json::json;
use std::collections::HashSet;
use std::sync::{Arc, OnceLock};

fn bars() -> &'static Bars {
    static B: OnceLock<Bars> = OnceLock::new();
    B.get_or_init(btc)
}
fn closes() -> Series {
    bars().iter().map(|b| b.close).collect()
}
fn near(a: f64, b: f64) -> bool {
    near_tol(a, b, 1e-6)
}
fn near_tol(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * 1f64.max(b.abs())
}
fn p(v: serde_json::Value) -> Params {
    v.as_object().cloned().unwrap()
}
/// The registry is one per process: the tests that register indicators run one at a time.
fn registry_lock() -> parking_lot::MutexGuard<'static, ()> {
    static L: Mutex<()> = Mutex::new(());
    L.lock()
}

// Independent, deliberately naive versions of the textbook formulas.
fn naive_ema(src: &[f64], n: usize) -> Series {
    let mut out = vec![];
    let mut prev = 0.0;
    for i in 0..src.len() {
        if i < n - 1 {
            out.push(NAN);
            continue;
        }
        if i == n - 1 {
            prev = src[..n].iter().sum::<f64>() / n as f64;
            out.push(prev);
            continue;
        }
        prev = (src[i] - prev) * (2.0 / (n as f64 + 1.0)) + prev;
        out.push(prev);
    }
    out
}
fn naive_rsi(src: &[f64], n: usize) -> Series {
    // Wilder's original method: seed with simple averages, then smooth.
    let mut out = vec![NAN; src.len()];
    let (mut g, mut l) = (0.0, 0.0);
    for i in 1..=n {
        let d = src[i] - src[i - 1];
        g += d.max(0.0);
        l += (-d).max(0.0);
    }
    g /= n as f64;
    l /= n as f64;
    out[n] = 100.0 - 100.0 / (1.0 + g / l);
    for i in n + 1..src.len() {
        let d = src[i] - src[i - 1];
        g = (g * (n as f64 - 1.0) + d.max(0.0)) / n as f64;
        l = (l * (n as f64 - 1.0) + (-d).max(0.0)) / n as f64;
        out[i] = 100.0 - 100.0 / (1.0 + g / l);
    }
    out
}
fn naive_atr(b: &[Bar], n: usize) -> Series {
    let trs: Vec<f64> = (0..b.len())
        .map(|i| if i > 0 { (b[i].high - b[i].low).max((b[i].high - b[i - 1].close).abs()).max((b[i].low - b[i - 1].close).abs()) } else { b[i].high - b[i].low })
        .collect();
    let mut out = vec![NAN; b.len()];
    let mut a = trs[..n].iter().sum::<f64>() / n as f64;
    out[n - 1] = a;
    for i in n..b.len() {
        a = (a * (n as f64 - 1.0) + trs[i]) / n as f64;
        out[i] = a;
    }
    out
}

#[test]
fn sma_matches_a_plain_average() {
    let close = closes();
    let s = ind::sma(&close, 20);
    for i in [19usize, 100, 999] {
        assert!(near(s[i], close[i - 19..=i].iter().sum::<f64>() / 20.0));
    }
    assert!(s[18].is_nan());
}

#[test]
fn ema_is_seeded_with_the_sma_and_matches_the_textbook_recursion() {
    let (a, b) = (ind::ema(&closes(), 21), naive_ema(&closes(), 21));
    for i in [20usize, 21, 500, 999] {
        assert!(near(a[i], b[i]));
    }
}

#[test]
fn rsi_matches_wilders_method() {
    let a = ind::compute("rsi", bars(), &p(json!({"length": 14}))).unwrap().value("value");
    let b = naive_rsi(&closes(), 14);
    assert!(a[13].is_nan());
    for i in [14usize, 15, 200, 999] {
        assert!(near(a[i], b[i]));
    }
    for v in &a[14..] {
        assert!(*v >= 0.0 && *v <= 100.0);
    }
}

#[test]
fn atr_uses_wilder_smoothing() {
    let (a, b) = (ind::atr(bars(), 14), naive_atr(bars(), 14));
    for i in [13usize, 14, 500, 999] {
        assert!(near(a[i], b[i]));
    }
}

#[test]
fn macd_line_is_fast_ema_minus_slow_ema_histogram_is_macd_minus_signal() {
    let m = ind::compute("macd", bars(), &Params::new()).unwrap();
    let (f, s) = (naive_ema(&closes(), 12), naive_ema(&closes(), 26));
    assert!(near(m.value("macd")[999], f[999] - s[999]));
    assert!(near(m.value("hist")[999], m.value("macd")[999] - m.value("signal")[999]));
}

#[test]
fn bollinger_bands_use_population_standard_deviation() {
    let r = ind::compute("bb", bars(), &p(json!({"length": 20, "mult": 2}))).unwrap();
    let close = closes();
    let mean = close[980..1000].iter().sum::<f64>() / 20.0;
    let v: f64 = close[980..1000].iter().map(|c| (c - mean) * (c - mean)).sum();
    let sd = (v / 20.0).sqrt();
    assert!(near(r.value("basis")[999], mean));
    assert!(near_tol(r.value("upper")[999], mean + 2.0 * sd, 1e-5));
}

#[test]
fn every_built_in_indicator_runs_on_real_data_and_returns_full_length_series() {
    let mut builtins = 0;
    let mut fails = vec![];
    for def in ind::all() {
        if def.custom || def.id.starts_with("custom:") {
            continue;
        }
        builtins += 1;
        let out = ind::compute(&def.id, bars(), &Params::new()).unwrap();
        if def.extra.get("drawnOnly").and_then(|v| v.as_bool()).unwrap_or(false) {
            continue; // colour-only outputs (Big Trades: drawn from trades, no values)
        }
        for o in &def.outputs {
            assert!(out.series.contains_key(&o.key), "{}.{} missing", def.id, o.key);
            let s = out.value(&o.key);
            assert!(s.len() >= bars().len());
            if !s.iter().take(bars().len()).any(|v| v.is_finite()) {
                fails.push(format!("{}.{} has no values", def.id, o.key));
            }
        }
    }
    assert!(fails.is_empty(), "{fails:?}");
    assert!(builtins >= 50);
}

#[test]
fn supertrend_flips_direction_and_stays_on_the_right_side_of_price() {
    let r = ind::compute("supertrend", bars(), &Params::new()).unwrap();
    let (dir, up) = (r.value("direction"), r.value("up"));
    let flips = (1..dir.len()).filter(|&i| dir[i] != dir[i - 1] && dir[i - 1].is_finite()).count();
    assert!(flips > 3);
    for (i, b) in bars().iter().enumerate() {
        if up[i].is_finite() {
            assert!(up[i] <= b.high * 1.0001);
        }
    }
}

fn calc_of(f: impl Fn(&[Bar], &Params) -> anyhow::Result<IndResult> + Send + Sync + 'static) -> Option<ind::CalcFn> {
    Some(Arc::new(f))
}

#[test]
fn custom_indicators_can_be_registered_and_computed() {
    let _l = registry_lock();
    let mut d = Def {
        id: "custom:test".into(),
        name: "Test".into(),
        calc: calc_of(|b, _| {
            let mut r = IndResult::default();
            r.put("value", ind::sma(&ind::source(b, "close"), 3));
            Ok(r)
        }),
        ..Default::default()
    };
    assert!(ind::register_indicator(&d, true).is_empty());
    let v = ind::compute("custom:test", bars(), &Params::new()).unwrap().value("value");
    let c = closes();
    assert!(near(v[2], (c[0] + c[1] + c[2]) / 3.0));
    // registerIndicator's defaults: group Custom, one orange `value` line labelled with the name.
    let reg = ind::by_id("custom:test").unwrap();
    assert!(reg.group == "Custom" && reg.outputs.len() == 1 && reg.outputs[0].key == "value" && reg.outputs[0].label == "Test" && reg.outputs[0].color == "#ff9800");
    assert_eq!(ind::all().last().unwrap().id, "custom:test");
    // Registering the same id again replaces it in place.
    let count = ind::all().len();
    d.name = "Test 2".into();
    assert!(ind::register_indicator(&d, true).is_empty());
    assert_eq!(ind::all().len(), count);
    assert_eq!(ind::by_id("custom:test").unwrap().name, "Test 2");
    ind::unregister_indicator("custom:test");
    assert!(ind::by_id("custom:test").is_none());
    assert_eq!(ind::all().len(), count - 1);
    let mut no_id = d.clone();
    no_id.id.clear();
    assert_eq!(ind::register_indicator(&no_id, true), vec!["A custom indicator needs an id".to_string()]);
}

fn input(key: &str, kind: &str, def: serde_json::Value, options: &[&str]) -> Input {
    Input { key: key.into(), label: String::new(), kind: kind.into(), def, min: NAN, max: NAN, step: NAN, options: options.iter().map(|s| s.to_string()).collect() }
}

#[test]
fn a_malformed_definition_is_refused_with_each_problem_named() {
    let _l = registry_lock();
    let good = Def {
        name: "Ok".into(),
        inputs: vec![input("length", "int", json!(14), &[])],
        outputs: vec![defs::line("value", "", "#2962ff", 0)],
        calc: calc_of(|b, p| {
            let mut r = IndResult::default();
            r.put("value", ind::sma(&ind::source(b, "close"), dw_charts::core::inum(p, "length", 0)));
            Ok(r)
        }),
        ..Default::default()
    };
    assert_eq!(validate::problems(&good, true), Vec::<String>::new());
    let has = |d: &Def, text: &str| {
        let all = validate::problems(d, true).join("\n");
        assert!(all.contains(text), "expected \"{text}\" in: {all}");
    };
    let mut d = good.clone();
    d.calc = None;
    has(&d, "needs a `calc(bars, p, ta)` function");
    let mut d = good.clone();
    d.name = String::new();
    has(&d, "needs a `name`");
    let mut d = good.clone();
    d.name = "x".repeat(81);
    has(&d, "its `name` is longer than 80 characters");
    let mut d = good.clone();
    d.inputs = vec![input("length", "int", json!(2.5), &[])];
    has(&d, "input \"length\": an int input needs a whole-number default");
    let mut d = good.clone();
    d.inputs = vec![input("ma", "select", json!("EMA"), &["SMA"])];
    has(&d, "input \"ma\": its default must be one of its options");
    let mut d = good.clone();
    d.inputs = vec![input("src", "source", json!("close"), &[])];
    has(&d, "a source input's key must be \"source\"");
    let mut d = good.clone();
    d.inputs = vec![input("on", "bool", json!(true), &[])];
    has(&d, "`type` must be one of int, float, select, source, time");
    let mut d = good.clone();
    d.outputs[0].kind = "area".into();
    has(&d, "`kind` must be \"line\" or \"histogram\"");
    let mut d = good.clone();
    d.outputs[0].line_width = 5;
    has(&d, "`lineWidth` must be 1, 2, 3 or 4");
    let mut d = good.clone();
    d.outputs = vec![good.outputs[0].clone(), good.outputs[0].clone()];
    has(&d, "output \"value\": the key is used twice");
    let mut d = good.clone();
    d.calc = calc_of(|b, _| {
        let mut r = IndResult::default();
        r.put("value", ind::source(b, "close")[1..].to_vec());
        Ok(r)
    });
    has(&d, "output \"value\": calc() returned 299 values, but there are 300 bars");
    let mut d = good.clone();
    d.calc = calc_of(|_, _| Ok(IndResult::default()));
    has(&d, "output \"value\": calc() returned no list for it");
    let mut d = good.clone();
    d.calc = calc_of(|_, _| anyhow::bail!("boom"));
    has(&d, "calc() stopped with an error on test bars: boom");
    let mut d = good.clone();
    d.calc = calc_of(|b, _| {
        let mut r = IndResult::default();
        r.put("value", ind::source(b, "close"));
        r.put_markers(vec![Marker { time: b[0].time, position: "top".into(), shape: "arrowUp".into(), color: String::new(), text: String::new(), extra: Params::new() }]);
        Ok(r)
    });
    has(&d, "markers: each needs");
    let mut d = good.clone();
    d.levels = vec![NAN];
    has(&d, "`levels` must be a list of numbers");
    let mut d = good.clone();
    d.calc = calc_of(|b, _| {
        let mut r = IndResult::default();
        r.put("value", ind::source(b, "close"));
        r.put_bar_colors(vec!["#fff".to_string(); b.len() - 1]);
        Ok(r)
    });
    has(&d, "barColors: return one colour per bar");

    let mut broken = good.clone();
    broken.id = "custom:test-broken".into();
    broken.calc = calc_of(|_, _| Ok(IndResult::default()));
    let pr = ind::register_indicator(&broken, true);
    assert!(ind::format_problems(&pr).starts_with("This indicator doesn't follow the format (docs/custom-indicators.md):\n- output \"value\""));
    let e = validate::validate_indicator(&broken, true).unwrap_err().to_string();
    assert!(e.contains("doesn't follow the format (docs/custom-indicators.md):\n- output \"value\""));
    assert!(ind::by_id("custom:test-broken").is_none()); // a refused indicator is not registered
    let mut ok = good.clone();
    ok.id = "custom:test-ok".into();
    assert!(ind::register_indicator(&ok, true).is_empty());
    assert_eq!(ind::by_id("custom:test-ok").unwrap().id, "custom:test-ok");
    ind::unregister_indicator("custom:test-ok");
}

#[test]
fn every_built_in_definition_follows_the_custom_format_except_where_the_js_built_ins_do_not() {
    // Built-ins never go through the check in the JS; this documents which ones would fail it and why.
    let mut fails = vec![];
    for d in ind::all() {
        if d.custom {
            continue;
        }
        let pr = validate::problems(&d, false);
        if d.outputs.is_empty() {
            // rsibars, pivotshl, vpvr, svp, patterns, fractals draw no series
            assert!(pr.contains(&"`outputs` must be a list with at least one output".to_string()), "{}: {pr:?}", d.id);
        } else if !pr.is_empty() {
            fails.push(format!("{}: {}", d.id, pr.join("; ")));
        }
    }
    assert!(fails.is_empty(), "{fails:?}");
}

#[test]
fn rsi_candle_colours_each_candle_takes_the_colour_of_the_rsi_zone_it_closed_in() {
    let bar_colors = ind::compute("rsibars", bars(), &Params::new()).unwrap().bar_colors;
    let rsi = ind::compute("rsi", bars(), &p(json!({"maLength": 0}))).unwrap().value("value");
    let zones = ["#1565c0", "#26c6da", "#ef9a9a", "#a5d6a7", "#ff9800", "#d500f9"];
    assert_eq!(bar_colors.len(), bars().len());
    assert!(bar_colors[0].is_empty());
    for (i, &v) in rsi.iter().enumerate() {
        if !v.is_finite() {
            assert!(bar_colors[i].is_empty());
            continue;
        }
        let z = if v < 20.0 { 0 } else if v < 30.0 { 1 } else if v < 50.0 { 2 } else if v < 70.0 { 3 } else if v < 80.0 { 4 } else { 5 };
        assert_eq!(bar_colors[i], zones[z]);
    }
    let used: HashSet<&String> = bar_colors.iter().filter(|c| !c.is_empty()).collect();
    assert!(used.len() >= 4);
    // custom indicators can colour candles the same way
    let ok = Def {
        name: "Up red".into(),
        outputs: vec![Output { key: "value".into(), kind: "line".into(), ..Default::default() }],
        calc: calc_of(|b, _| {
            let mut r = IndResult::default();
            r.put("value", ind::source(b, "close"));
            r.put_bar_colors(b.iter().map(|x| if x.close > x.open { "#f00".to_string() } else { String::new() }).collect());
            Ok(r)
        }),
        ..Default::default()
    };
    assert_eq!(validate::problems(&ok, true), Vec::<String>::new());
}

#[test]
fn the_trial_bars_are_quant_terminals_300_made_up_bars() {
    let t = ind::trial_bars(300);
    assert_eq!(t.len(), 300);
    assert_eq!(t[0].time, 1577836800);
    assert_eq!(t[0].open, 100.0);
    assert_eq!(t[299].time, 1577836800 + 299 * 86400);
    // Values from node: trialBars() in indicators.js (not exported; computed with the same code).
    assert!(close(t[0].high, 100.52458710201297, 1e-12));
    assert!(close(t[0].low, 97.28059009891852, 1e-12));
    assert!(close(t[0].close, 98.00131483003558, 1e-12));
    assert_eq!(t[0].volume, 3370.0);
    assert!(close(t[299].open, 87.96680020665818, 1e-12));
    assert!(close(t[299].high, 90.25532215952053, 1e-12));
    assert!(close(t[299].low, 87.16467137624697, 1e-12));
    assert!(close(t[299].close, 89.66702538724705, 1e-12));
    assert_eq!(t[299].volume, 5779.0);
}
