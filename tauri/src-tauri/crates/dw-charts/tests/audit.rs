//! Ports of tests/charts/core/audit_2026_11_18_tests.cpp (memory errors, crashes and endless loops of the pure layer)
//! and audit_batch3_tests.cpp (look-ahead outputs refused in rules, SMI Ergodic against Pine's ta.tsi, Pine
//! registration and check agreeing, the Pine cache after a reload, Pine on a small-stack thread). The heatmap file
//! case of batch 3 (D13) is in orderflow.rs.
mod common;
use common::*;
use dw_charts::core::backtest::Resolver;
use dw_charts::core::flow::liquidation::{LiqBar, LiqGrid, LiqParams, LiquidationModel};
use dw_charts::core::flow::ticks::{parse_decimal, Decimal, TickScale};
use dw_charts::core::ind::{self, Def, IndResult};
use dw_charts::core::pine::{self, Options};
use dw_charts::core::series::{parse_tf, range_bars, renko};
use dw_charts::core::{custom_js as custom, pine_ind, Bar, Bars, Params, Series};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

fn walk(n: usize, start: f64, step: f64) -> Bars {
    let mut b = vec![];
    let mut p = start;
    for i in 0..n {
        let o = p;
        p += if i % 7 < 4 { step } else { -step };
        b.push(Bar { time: 1700000000 + i as i64 * 60, open: o, high: o.max(p) + step / 2.0, low: o.min(p) - step / 2.0, close: p, volume: 10.0 });
    }
    b
}
fn dec(s: &str) -> Decimal {
    parse_decimal(s)
}
fn p(v: Value) -> Params {
    v.as_object().cloned().unwrap()
}
fn days() -> &'static Bars {
    static B: OnceLock<Bars> = OnceLock::new();
    B.get_or_init(btc)
}

#[test]
fn audit_m3_a_def_held_through_by_id_stays_valid_while_another_thread_re_registers_and_removes_its_id() {
    let d = Def {
        id: "custom:audit-m3".into(),
        name: "Audit M3".into(),
        calc: Some(Arc::new(|b: &[Bar], _: &Params| {
            let mut r = IndResult::default();
            r.put("value", ind::sma(&ind::source(b, "close"), 3));
            Ok(r)
        })),
        ..Default::default()
    };
    assert!(ind::register_indicator(&d, false).is_empty());
    let held = ind::by_id("custom:audit-m3").unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let (d2, st) = (d.clone(), stop.clone());
    let writer = std::thread::spawn(move || {
        let mut x = d2;
        for k in 0..300 {
            if st.load(Ordering::Relaxed) {
                break;
            }
            x.name = format!("Audit M3 v{k}");
            ind::register_indicator(&x, false);
            let _ = ind::all();
        }
        ind::unregister_indicator("custom:audit-m3");
    });
    let b = walk(50, 100.0, 0.5);
    let mut ok = 0;
    for _ in 0..300 {
        // the held Def is the first registration, whatever the writer does
        if held.name == "Audit M3" && held.calc.as_ref().unwrap()(&b, &Params::new()).unwrap().value("value").len() == 50 {
            ok += 1;
        }
        for x in ind::all() {
            let _ = x.id.len() + x.name.len();
        }
    }
    stop.store(true, Ordering::Relaxed);
    writer.join().unwrap();
    assert_eq!(ok, 300);
    assert!(ind::by_id("custom:audit-m3").is_none());
    assert_eq!(held.name, "Audit M3");
}

#[test]
fn audit_m4_absurd_lengths_and_offsets_finish_at_once_with_no_huge_allocation() {
    let b = walk(300, 100.0, 0.5);
    let t = Instant::now();
    for len in [1e9, -1e9, f64::NAN, 1e300] {
        let prm = p(json!({ "length": if len.is_nan() { json!("abc") } else { json!(len) } }));
        let rci = ind::compute("rci", &b, &prm).unwrap().value("value");
        assert_eq!(rci.len(), b.len());
        assert_eq!(ind::compute("trendstrength", &b, &prm).unwrap().value("value").len(), b.len());
        if len > 0.0 {
            assert!(rci.iter().all(|v| v.is_nan())); // never fills
        }
    }
    assert_eq!(ind::compute("fisher", &b, &p(json!({"length": -1e9}))).unwrap().value("fisher").len(), b.len());
    // shifts: capped 100,000 bars ahead (1e9 allocated 8 GB per output)
    assert!(ind::compute("ichimoku", &b, &p(json!({"displacement": 1e9}))).unwrap().value("spanA").len() <= b.len() + 100000);
    assert!(ind::compute("ichimoku", &b, &p(json!({"displacement": -1e9}))).unwrap().value("lagging").len() <= b.len() + 100000);
    assert!(ind::compute("alligator", &b, &p(json!({"jawOffset": 1e9}))).unwrap().value("jaw").len() <= b.len() + 100000);
    assert!(ind::compute("dpo", &b, &p(json!({"length": -1e9}))).unwrap().value("value").len() <= b.len() + 100000);
    assert!(t.elapsed() < Duration::from_secs(5));
    // sane parameters are unchanged: the window of the default rci fills from bar 8
    let rci9 = ind::compute("rci", &b, &Params::new()).unwrap().value("value");
    assert!(rci9[7].is_nan() && rci9[8].is_finite());
}

#[test]
fn audit_m7_decimals_with_absurd_exponents_are_refused_tick_counts_that_dont_fit_give_nothing() {
    assert!(!dec(&format!("0.{}1", "0".repeat(130))).ok);
    assert!(dec(&format!("0.{}1", "0".repeat(20))).ok); // 21 fraction digits: still a decimal
    let cent = TickScale::new(dec("0.01"));
    assert_eq!(cent.ticks_of(&dec("63972.09")), 6397209);
    // an exponent gap of 19 digits would overflow the 128-bit product
    assert!(cent.try_ticks_of(&dec(&format!("1{}", "0".repeat(19)))).is_none());
    let tiny = TickScale::new(dec(&format!("0.{}1", "0".repeat(25))));
    assert!(tiny.try_ticks_of(&dec("100")).is_none());
    assert_eq!(cent.ticks_of_f64(f64::NAN), 0);
    assert_eq!(cent.ticks_of_f64(1e300), 0);
}

#[test]
fn audit_m9_timeframes_with_absurd_counts_are_refused() {
    assert!(parse_tf("99999999m").is_err());
    assert!(parse_tf(&format!("1{}m", "0".repeat(400))).is_err());
    assert_eq!(parse_tf("1000000m").unwrap().n, 1000000.0);
}

#[test]
fn audit_m11_renko_and_range_bars_end_on_boxes_below_the_price_resolution_and_keep_a_brick_budget() {
    // flat history except float noise: the default box (ATR 14) is ~1e-14 on a price of 1e6
    let mut flat: Bars = (0..200)
        .map(|i| {
            let px = 1e6 + if i % 2 == 1 { 1e-9 } else { 0.0 };
            Bar { time: 1700000000 + i * 60, open: px, high: px, low: px, close: px, volume: 1.0 }
        })
        .collect();
    flat.push(Bar { time: 1700000000 + 200 * 60, open: 1e6, high: 2e6, low: 1e6, close: 2e6, volume: 1.0 }); // one big move after it
    let t = Instant::now();
    assert!(renko(&flat, 0.0).bars.len() <= 200000);
    assert!(range_bars(&flat, 0.0).bars.len() <= 200000);
    // only the noise: any box that fits the budget is below the resolution of 1e6, so nothing to draw
    let noise = &flat[..200];
    assert!(renko(noise, 1e-14).bars.is_empty());
    assert!(range_bars(noise, 1e-14).bars.is_empty());
    // a tiny but representable box on a long path: raised to fit the budget
    let b = walk(20000, 100.0, 50.0);
    assert!(renko(&b, 1e-3).bars.len() <= 200001);
    assert!(range_bars(&b, 1e-3).bars.len() <= 200001);
    assert!(t.elapsed() < Duration::from_secs(10));
    // sane boxes are unchanged
    let r = renko(&walk(200, 100.0, 0.5), 1.0);
    assert!(!r.bars.is_empty() && r.box_size == 1.0);
}

#[test]
fn audit_m13_the_liquidation_model_ignores_a_grid_with_no_row_height() {
    let mut m = LiquidationModel::new(LiqGrid { price_low: 100.0, row_height: 0.0, rows: 10 }, LiqParams::default());
    for i in 0..5 {
        m.step(&LiqBar { open: 100.0, high: 101.0, low: 99.0, close: 100.0, volume: 1000.0, oi: 5000.0 + i as f64 * 100.0, ratio: 1.0 }, true);
    }
    assert_eq!(m.bars, 5);
}

#[test]
fn audit_s11_ranks_by_sorting_equal_the_pair_count_ties_and_nan_included() {
    // the former n² definition, kept here as the reference
    let pair_ranks = |v: &[f64]| -> Series {
        v.iter()
            .map(|x| {
                let less = v.iter().filter(|b| *b < x).count() as f64;
                let eq = v.iter().filter(|b| *b == x).count() as f64;
                less + (eq + 1.0) / 2.0
            })
            .collect()
    };
    let nan = f64::NAN;
    for v in [vec![3.0, 1.0, 2.0], vec![5.0, 5.0, 5.0, 1.0], vec![2.0, nan, 2.0, 7.0, -1.0, 7.0, 7.0], vec![], vec![nan]] {
        let (a, b) = (ind::avg_ranks(&v), pair_ranks(&v));
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(&b) {
            assert!(x == y, "{v:?}: {a:?} vs {b:?}");
        }
    }
    // rci on a long window finishes quickly now (n log n per bar, window at most 1000)
    let b = walk(20000, 100.0, 0.5);
    let t = Instant::now();
    let r = ind::compute("rci", &b, &p(json!({"length": 5000}))).unwrap().value("value");
    assert_eq!(r.len(), b.len());
    assert!(r.last().unwrap().is_finite());
    assert!(t.elapsed() < Duration::from_secs(20));
}

#[test]
fn audit_s6_a_custom_indicator_cannot_import_a_file_outside_its_own_folder() {
    let abs = custom::check("import x from '/etc/hosts';\nexport default { name: 'x', calc() { return {}; } };\n", "check.js");
    assert!(!abs.is_empty() && abs.join(" ").contains("only files of the custom indicators folder"), "{abs:?}");
    let up = custom::check("import x from '../../outside.js';\nexport default { name: 'x', calc() { return {}; } };\n", "check.js");
    assert!(!up.is_empty() && up.join(" ").contains("only files of the custom indicators folder"), "{up:?}");
}

// A file of the custom indicators folder may be imported (on Windows every import was refused: canonicalize's `\\?\`
// paths never matched the folder as text).
#[test]
fn a_custom_indicator_imports_a_file_of_its_own_folder() {
    let dir = std::env::temp_dir().join(format!("dw-import-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("lib.js"), "export const k = 2;\n").unwrap();
    let main = dir.join("main.js");
    std::fs::write(&main, "import { k } from './lib.js';\nexport default { name: 'x', calc() { return { v: k }; } };\n").unwrap();
    let (_, l) = custom::build(&main);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!l.problems.join(" ").contains("only files of the custom indicators folder"), "{:?}", l.problems);
}

// ------------------------------------------------------------------------------------------------ batch 3

/// The message an operand is refused with ("" = accepted).
fn refusal(operand: &str, indicators: Value) -> String {
    match Resolver::new(days(), indicators.as_object().cloned().unwrap()).get(Some(&json!(operand))) {
        Ok(_) => String::new(),
        Err(e) => e.to_string(),
    }
}

#[test]
fn audit_d12_outputs_computed_from_later_bars_are_refused_in_rules_with_the_reason() {
    let ind = json!({"ichi": {"id": "ichimoku"}, "zz": {"id": "zigzag"}, "dpoC": {"id": "dpo", "params": {"centered": "On"}}, "dpo": {"id": "dpo"}});
    assert!(refusal("ichi.lagging", ind.clone()).contains("later bars"));
    assert!(refusal("zz", ind.clone()).contains("later bars"));
    assert!(refusal("dpoC", ind.clone()).contains("later bars"));
    // the same indicators' other outputs and settings stay usable
    assert_eq!(refusal("ichi.conversion", ind.clone()), "");
    assert_eq!(refusal("ichi.spanA", ind.clone()), ""); // shifted forward: drawn from past bars
    assert_eq!(refusal("dpo", ind), "");
    // a lagging span of 1 bar is not shifted at all
    assert_eq!(refusal("i1.lagging", json!({"i1": {"id": "ichimoku", "params": {"displacement": 1}}})), "");
}

#[test]
fn audit_d19_smi_ergodic_is_pines_ta_tsi_close_short_long_long_ema_first_then_short() {
    let src = "//@version=5\nindicator(\"smi check\")\nlng = input.int(20, \"long\")\nsht = input.int(5, \"short\")\nplot(ta.tsi(close, sht, lng), \"smi\")\n";
    for params in [json!({}), json!({"long": 30, "short": 8})] {
        let mine = ind::compute("smiergodic", days(), &p(params.clone())).unwrap();
        let rf = pine::run(src, days(), &Options { inputs: p(params), timeout_ms: 60000, ..Default::default() });
        assert!(rf.ok(), "{}", rf.error);
        let pl = rf.plot("smi").unwrap();
        let a = mine.value("smi");
        assert_eq!(a.len(), pl.values.len());
        let (mut compared, mut worst) = (0, 0f64);
        for (x, y) in a.iter().zip(&pl.values) {
            if x.is_finite() && y.is_finite() {
                compared += 1;
                worst = worst.max((x - y).abs());
            }
        }
        assert!(compared > days().len() / 2);
        assert!(worst < 1e-6, "{worst}"); // PineTS rounds to its precision
    }
}

struct Unregister(String);
impl Drop for Unregister {
    fn drop(&mut self) {
        ind::unregister_indicator(&self.0);
        pine_ind::forget(&self.0);
    }
}

#[test]
fn audit_d19_a_pine_script_with_linewidth_5_or_a_long_title_registers_and_check_says_the_same() {
    let title = "A very long indicator title ".repeat(4); // > 80 characters
    let src = format!("//@version=5\nindicator(\"{title}\")\nplot(ta.sma(close, 10), \"ma\", linewidth=5)\n");
    assert_eq!(pine_ind::check(&src), "");
    let path = temp_dir("d19-wide").join("wide-line.pine");
    std::fs::write(&path, &src).unwrap();
    let l = pine_ind::load_file(&path);
    let _g = Unregister(l.id.clone());
    assert!(l.error.is_empty(), "{}", l.error);
    let d = ind::by_id(&l.id).unwrap();
    assert!(d.name.chars().count() <= 80);
    assert_eq!(d.outputs[0].line_width, 4);
    // a script registration refuses is refused by check() too (same rules): no outputs to draw
    assert!(!pine_ind::check("//@version=5\nindicator(\"x\")\nbgcolor(color.red)\n").is_empty());
}

#[test]
fn audit_d19_after_a_reload_the_pine_cache_never_serves_the_old_scripts_result() {
    let path = temp_dir("d19-reload").join("reload.pine");
    let put = |k: i32| std::fs::write(&path, format!("//@version=5\nindicator(\"r\")\nplot(close * 0 + {k}, \"v\")\n")).unwrap();
    put(1);
    let l = pine_ind::load_file(&path);
    let _g = Unregister(l.id.clone());
    assert!(l.error.is_empty(), "{}", l.error);
    assert_eq!(ind::compute(&l.id, days(), &Params::new()).unwrap().value("v")[5], 1.0); // no chart: computed now and kept
    put(2);
    assert!(pine_ind::load_file(&path).error.is_empty());
    assert_eq!(ind::compute(&l.id, days(), &Params::new()).unwrap().value("v")[5], 2.0);
}

#[test]
fn audit_d19_a_pine_indicator_computed_on_a_small_stack_thread_runs_on_a_big_stack() {
    let path = temp_dir("d19-pool").join("pool.pine");
    std::fs::write(&path, "//@version=5\nindicator(\"p\")\nplot(ta.rsi(close, 14), \"rsi\")\n").unwrap();
    let l = pine_ind::load_file(&path);
    let _g = Unregister(l.id.clone());
    assert!(l.error.is_empty(), "{}", l.error);
    let id = l.id.clone();
    // 512 KB: the stack of the Qt pool threads (and smaller than tokio's blocking threads)
    let r = std::thread::Builder::new().stack_size(512 * 1024).spawn(move || ind::compute(&id, days(), &Params::new()).unwrap()).unwrap().join().unwrap();
    assert_eq!(r.error, "");
    assert_eq!(r.value("rsi").len(), days().len());
}
