//! Ports of tests/charts/core/quant_tests.cpp (quant-terminal test/quant.test.js) and series_tests.cpp
//! (test/series.test.js: range bars, kagi, point & figure included; seasonals are in strategy.rs).
mod common;
use common::*;
use dw_charts::core::backtest as bt;
use dw_charts::core::quant::*;
use dw_charts::core::series::*;
use dw_charts::core::{Bar, Bars, Params, NAN};
use serde_json::json;
use std::sync::OnceLock;

fn bars() -> &'static Bars {
    static B: OnceLock<Bars> = OnceLock::new();
    B.get_or_init(btc)
}
fn merge(mut a: Params, b: serde_json::Value) -> Params {
    for (k, v) in b.as_object().unwrap() {
        a.insert(k.clone(), v.clone());
    }
    a
}
fn opts(mc: usize) -> Options {
    Options { mc_runs: mc, ..Default::default() }
}
// const seeded = (s) => () => ((s = (s * 16807) % 2147483647) / 2147483647) - 0.5;
struct Seeded(f64);
impl Seeded {
    fn next(&mut self) -> f64 {
        self.0 = (self.0 * 16807.0) % 2147483647.0;
        self.0 / 2147483647.0 - 0.5
    }
}

// ------------------------------------------------------------------------------------------------ quant

#[test]
fn quant_normal_distribution_helpers_match_known_values() {
    assert!((norm_cdf(0.0) - 0.5).abs() < 1e-7);
    assert!((norm_cdf(1.96) - 0.9750021).abs() < 1e-6);
    assert!((norm_inv(0.975) - 1.959964).abs() < 1e-6);
    for p in [0.001, 0.2, 0.5, 0.8, 0.999] {
        assert!((norm_cdf(norm_inv(p)) - p).abs() < 1e-6);
    }
}

#[test]
fn quant_psr_a_strong_steady_series_is_near_certain_noise_around_zero_is_a_coin_flip() {
    let steady: Vec<f64> = (0..500).map(|i| 0.002 + 0.001 * (i as f64).sin()).collect();
    assert!(psr(&steady, 0.0) > 0.999);
    let mut r = Seeded(42.0);
    let noise: Vec<f64> = (0..2000).map(|_| r.next() * 0.02).collect();
    let p = psr(&noise, 0.0);
    assert!(p > 0.05 && p < 0.95);
}

#[test]
fn quant_the_expected_best_sharpe_of_many_noise_trials_grows_with_the_number_of_trials() {
    assert!(expected_max_sharpe(100.0, 0.01) > expected_max_sharpe(10.0, 0.01));
    assert_eq!(expected_max_sharpe(1.0, 0.01), 0.0);
}

#[test]
fn quant_pbo_a_variant_better_everywhere_is_not_overfit_pure_noise_is_about_a_coin_flip() {
    let t = 400;
    let good: Vec<f64> = (0..t).map(|i| 0.01 + 0.002 * (i as f64).sin()).collect();
    let mut m = vec![good.clone()];
    for k in 0..5 {
        m.push((0..t).map(|i| 0.001 * ((i * (k + 2)) as f64).sin()).collect());
    }
    assert!(pbo(&m, 8).unwrap().pbo < 0.1);
    let mut r = Seeded(7.0);
    let noise: Vec<Vec<f64>> = (0..12).map(|_| (0..t).map(|_| r.next()).collect()).collect();
    let p = pbo(&noise, 8).unwrap().pbo;
    assert!(p > 0.2 && p < 0.8);
    assert!(pbo(&[good], 8).is_none()); // needs at least two variants
}

#[test]
fn quant_monte_carlo_is_reproducible_and_its_percentiles_are_ordered() {
    let trades = [5.0, -2.0, 3.0, -1.0, 8.0, -4.0, 2.0, 1.0, -3.0, 6.0];
    let (a, b) = (monte_carlo(&trades, 2000, 7.0).unwrap(), monte_carlo(&trades, 2000, 7.0).unwrap());
    assert_eq!(a.to_json(), b.to_json());
    assert!(a.p5 <= a.p50 && a.p50 <= a.p95);
    assert!(a.loss_prob >= 0.0 && a.loss_prob <= 100.0);
}

#[test]
fn quant_checks_run_on_a_real_strategy_and_report_every_gate() {
    let r = quant_checks(bars(), &bt::example_strategy("EMA cross (9/21)"), &opts(300), None).unwrap();
    assert_eq!(r.variants.len(), 25); // two lengths x five settings
    let mut keys: Vec<String> = r.gates.iter().map(|g| g.key.clone()).collect();
    keys.sort();
    assert_eq!(keys, vec!["cost", "dsr", "pbo", "robust", "wf"]);
    let p = r.pbo.unwrap();
    assert!(p.pbo >= 0.0 && p.pbo <= 1.0);
    assert_eq!(p.splits, 70);
    assert_eq!(r.walk_forward.as_ref().unwrap().folds.len(), 5);
    assert!(r.dsr <= r.psr + 1e-12); // deflating for 25 tries can only lower the probability
}

#[test]
fn quant_a_strategy_with_no_tunable_lengths_still_gets_the_checks_that_apply() {
    let s = json!({"indicators": {}, "entryLong": [{"left": "close", "op": "crossesAbove", "right": 30000}],
        "exitLong": [{"left": "close", "op": "crossesBelow", "right": 30000}]});
    let r = quant_checks(bars(), s.as_object().unwrap(), &opts(100), None).unwrap();
    assert_eq!(r.variants.len(), 1);
    assert!(r.gates.iter().any(|g| g.key == "cost"));
    assert!(r.pbo.is_none());
}

#[test]
fn quant_monte_carlo_scales_trades_by_position_size_and_cost_stress_adds_slippage_when_it_is_0() {
    let strat = merge(bt::example_strategy("EMA cross (9/21)"), json!({"slippagePct": 0}));
    let full = quant_checks(bars(), &merge(strat.clone(), json!({"positionPct": 100})), &opts(300), None).unwrap();
    let part = quant_checks(bars(), &merge(strat.clone(), json!({"positionPct": 20})), &opts(300), None).unwrap();
    // 20% sizing gives a much smaller drawdown
    assert!(part.monte_carlo.unwrap().dd_p50.abs() < full.monte_carlo.unwrap().dd_p50.abs() * 0.4);
    let no_cost = quant_checks(bars(), &merge(strat, json!({"feePct": 0})), &opts(100), None).unwrap();
    assert!(no_cost.cost_stress < no_cost.base_net_pct); // stress still costs something with zero fees and slippage
    for g in &no_cost.gates {
        if g.key == "cost" {
            assert!(g.value.contains("0.05% slippage"), "{}", g.value);
        }
    }
}

// ---- port-specific checks
#[test]
fn quant_indicator_order_reads_the_js_key_order_of_strategy_indicators() {
    assert_eq!(
        indicator_order(br#"{"name":"x","indicators":{"slow":{"id":"sma","params":{"length":[1,{"a":"}"}]}},"fast":{},"2":{},"10":{},"slow":1}}"#),
        vec!["2", "10", "slow", "fast"]
    );
    assert!(indicator_order(br#"{"entryLong":[]}"#).is_empty());
    assert_eq!(indicator_order(br#"{"indicators":{"a\"b":{}, "z":{}}}"#), vec!["a\"b", "z"]);
}

// ------------------------------------------------------------------------------------------------ series

#[test]
fn series_parses_timeframes() {
    assert_eq!(parse_tf("15m").unwrap().seconds, 900.0);
    assert_eq!(parse_tf("4h").unwrap().seconds, 14400.0);
    assert_eq!(parse_tf("1D").unwrap().seconds, 86400.0);
    assert!(parse_tf("banana").is_err());
}

#[test]
fn series_weekly_buckets_start_on_monday_utc() {
    let t = utc_seconds(2026, 9, 15) + 13 * 3600; // Thursday 15 Oct 2026
    assert_eq!(iso_string(bucket_start(t, "1W").unwrap()).unwrap(), "2026-10-12T00:00:00.000Z");
    assert_eq!(iso_string(bucket_start(t, "1M").unwrap()).unwrap(), "2026-10-01T00:00:00.000Z");
}

#[test]
fn series_resampling_keeps_ohlc_semantics_and_sums_volume() {
    let w = resample(bars(), "1W").unwrap();
    let first = w[1];
    let members: Vec<&Bar> = bars().iter().filter(|b| bucket_start(b.time, "1W").unwrap() == first.time).collect();
    assert_eq!(first.open, members[0].open);
    assert_eq!(first.close, members.last().unwrap().close);
    let hi = members.iter().map(|b| b.high).fold(-1e300, f64::max);
    let vol: f64 = members.iter().map(|b| b.volume).sum();
    assert_eq!(first.high, hi);
    assert!((first.volume - vol).abs() < 1e-6);
}

#[test]
fn series_picks_the_right_native_base_timeframe() {
    let n = ["1m", "5m", "15m", "1h", "4h", "1D", "1W", "1M"];
    let nb = |tf: &str| native_base(tf, &n).unwrap().unwrap_or_default();
    assert_eq!(nb("7m"), "1m");
    assert_eq!(nb("2h"), "1h");
    assert_eq!(nb("3D"), "1D");
    assert_eq!(nb("1W"), "1W");
    assert_eq!(nb("3M"), "1M");
}

#[test]
fn series_chart_type_transforms_produce_strictly_increasing_times() {
    for out in [heikin_ashi(bars()), renko(bars(), 0.0).bars, line_break(bars(), 3)] {
        assert!(out.len() > 10);
        for i in 1..out.len() {
            assert!(out[i].time > out[i - 1].time);
        }
    }
}

#[test]
fn series_csv_export_has_a_header_and_one_row_per_bar() {
    let csv = to_csv(&bars()[..5], &vec![("rsi".into(), vec![1.0, 2.0, 3.0, NAN, 5.0])]).unwrap();
    let lines: Vec<&str> = csv.split('\n').collect();
    assert_eq!(lines.len(), 6);
    assert!(lines[0].ends_with("rsi"));
}

#[test]
fn series_range_bars_each_span_the_set_range_except_the_last_one_still_forming() {
    let r = range_bars(bars(), 2000.0);
    assert!(r.bars.len() > 50);
    for b in &r.bars[..r.bars.len() - 1] {
        assert!((b.high - b.low - 2000.0).abs() < 1e-6);
    }
    for i in 1..r.bars.len() {
        assert!(r.bars[i].time > r.bars[i - 1].time);
    }
}

#[test]
fn series_kagi_turns_alternate_and_only_reverse_by_the_reversal_amount() {
    let k = kagi(bars(), 3000.0).bars;
    assert!(k.len() > 10);
    for i in 1..k.len() {
        assert!(k[i].time > k[i - 1].time);
    }
    for i in 2..k.len() - 1 {
        let (a, b) = (k[i - 1].close - k[i - 2].close, k[i].close - k[i - 1].close);
        assert!(a * b < 0.0); // consecutive moves change direction
        assert!(b.abs() >= 3000.0 - 1e-6);
    }
}

#[test]
fn series_point_and_figure_columns_alternate_and_reverse_by_at_least_three_boxes() {
    let p = point_figure(bars(), 1000.0, 3.0);
    assert!(p.bars.len() > 10);
    for i in 1..p.bars.len() {
        assert_ne!(p.dirs[i], p.dirs[i - 1]);
        assert!(p.bars[i].time > p.bars[i - 1].time);
    }
    for i in 1..p.bars.len() - 1 {
        assert!(p.boxes[i] >= 3);
    }
}

// ---- port-specific checks
#[test]
fn series_price_only_transforms_carry_no_volume_range_bars_and_heikin_ashi_do() {
    let b = bars();
    assert!(renko(b, 0.0).bars[0].volume.is_nan());
    assert!(line_break(b, 3)[0].volume.is_nan());
    assert!(kagi(b, 0.0).bars[0].volume.is_nan());
    assert!(point_figure(b, 0.0, 3.0).bars[0].volume.is_nan());
    assert!(!range_bars(b, 0.0).bars[0].volume.is_nan());
    assert_eq!(heikin_ashi(b)[5].volume, b[5].volume);
    // a brick's CSV row has an empty volume column, like JS `b.volume ?? ""`
    assert!(to_csv(&renko(b, 1000.0).bars, &vec![]).unwrap().split('\n').nth(1).unwrap().ends_with(','));
}

#[test]
fn series_transforms_that_would_loop_for_ever_in_the_js_return_nothing() {
    let flat: Bars = (0..5).map(|i| Bar { time: i * 86400, open: 0.0, high: 0.0, low: 0.0, close: 0.0, volume: 1.0 }).collect();
    assert!(renko(&flat, 0.0).bars.is_empty()); // ATR 0 and close 0: box 0
    assert!(range_bars(&flat, 0.0).bars.is_empty());
    assert!(renko(bars(), -5.0).bars.is_empty());
}
