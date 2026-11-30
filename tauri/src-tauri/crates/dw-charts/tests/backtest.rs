//! Port of tests/charts/core/backtest_tests.cpp (itself quant-terminal test/backtest.test.js): same cases, same values.
mod common;
use common::*;
use dw_charts::core::backtest::*;
use dw_charts::core::{Bar, Bars, Params, NAN};
use serde_json::{json, Value};

fn j(v: Value) -> Params {
    v.as_object().cloned().unwrap()
}
fn merge(mut a: Params, b: Value) -> Params {
    for (k, v) in b.as_object().unwrap() {
        a.insert(k.clone(), v.clone());
    }
    a
}
fn flat(closes: &[f64]) -> Bars {
    closes.iter().enumerate().map(|(i, &c)| Bar { time: 1700000000 + i as i64 * 86400, open: c, high: c, low: c, close: c, volume: 1.0 }).collect()
}
fn day(i: i64, o: f64, h: f64, l: f64, c: f64) -> Bar {
    Bar { time: 1700000000 + i * 86400, open: o, high: h, low: l, close: c, volume: 1.0 }
}
fn no_costs() -> Params {
    j(json!({"feePct": 0, "slippagePct": 0}))
}
fn run(bars: &[Bar], s: &Params) -> BtResult {
    backtest(bars, s, &[]).unwrap()
}

#[test]
fn fills_on_the_next_bar_open_never_the_signal_bar() {
    let bars = btc();
    let r = run(&bars, &example_strategy("EMA cross (9/21)"));
    assert!(r.trades.len() > 5);
    for t in &r.trades {
        let i = bars.iter().position(|b| b.time == t.entry_time).map(|x| x as i64).unwrap_or(-1);
        assert!(i > 0);
        assert!((t.entry_price - bars[i as usize].open * 1.0005).abs() < 1e-6); // entry = open x (1 + slippage)
    }
}

#[test]
fn equity_curve_accounts_for_every_trade() {
    let r = run(&btc(), &merge(example_strategy("RSI mean reversion (30/55)"), json!({"initialCapital": 10000})));
    let sum: f64 = r.trades.iter().map(|t| t.pnl).sum();
    assert!((10000.0 + sum - r.equity.last().unwrap().value).abs() < 1e-6);
    assert_eq!(r.stats.total_trades, r.trades.len() as i64);
}

#[test]
fn stops_cap_the_loss_of_a_losing_trade() {
    let r = run(&btc(), &merge(example_strategy("EMA cross (9/21)"), json!({"stopLossPct": 2, "feePct": 0, "slippagePct": 0})));
    let mut stopped = 0;
    for t in &r.trades {
        if t.exit_reason == "Stop" {
            stopped += 1;
            assert!(t.pnl_pct >= -2.0 - 15.0); // gap through the stop is the only way past -2%
        }
    }
    assert!(stopped > 0);
}

#[test]
fn shorts_make_money_when_price_falls() {
    let down: Bars = (0..60).map(|i| Bar { time: i * 86400, open: 100.0 - i as f64, high: 101.0 - i as f64, low: 99.0 - i as f64, close: 100.0 - i as f64, volume: 1.0 }).collect();
    let r = run(
        &down,
        &j(json!({"indicators": {}, "entryShort": [{"left": "close", "op": "<", "right": 95}],
            "exitShort": [{"left": "close", "op": "<", "right": 50}], "feePct": 0, "slippagePct": 0})),
    );
    assert_eq!(r.trades[0].side, "short");
    assert!(r.trades[0].pnl > 0.0);
}

#[test]
fn every_example_strategy_runs_and_the_trades_export_to_csv() {
    let bars = btc();
    for (_, s) in example_strategies() {
        let r = run(&bars, s);
        assert_eq!(r.equity.len(), bars.len());
        assert!(trades_csv(&r.trades).unwrap().starts_with("side,"));
    }
}

#[test]
fn a_drawn_line_gives_its_price_at_any_time_within_its_reach() {
    let trend = line_price(&j(json!({"t1": 100, "p1": 10, "t2": 200, "p2": 20, "extend": "none"})));
    assert_eq!(trend(150.0), 15.0);
    assert!(trend(250.0).is_nan()); // a trend line stops at its second point
    let ray = line_price(&j(json!({"t1": 100, "p1": 10, "t2": 200, "p2": 20, "extend": "right"})));
    assert_eq!(ray(300.0), 30.0);
    assert!(ray(50.0).is_nan()); // a ray has nothing behind its start
    let ext = line_price(&j(json!({"t1": 100, "p1": 10, "t2": 200, "p2": 20, "extend": "both"})));
    assert_eq!(ext(0.0), 0.0);
}

#[test]
fn price_crossing_a_drawn_line_is_detected_bar_by_bar() {
    let series: Bars = [5.0, 6.0, 7.0, 12.0, 13.0].iter().enumerate().map(|(i, &c)| Bar { time: i as i64 * 10, open: c, high: c, low: c, close: c, volume: 1.0 }).collect();
    let rule = json!({"left": "close", "op": "crossesAbove", "right": {"line": {"t1": 0, "p1": 8, "t2": 40, "p2": 12, "extend": "right"}}}); // 8, 9, 10, 11, 12
    let test = Resolver::new(&series, Params::new()).condition(&rule).unwrap();
    let got: Vec<bool> = (0..5).map(|i| test.test(i).unwrap()).collect();
    assert_eq!(got, vec![false, false, false, true, false]);
}

// Jeff's asks: exit on whichever rule fires first, and a time exit when nothing else has.
#[test]
fn exit_match_any_exits_on_whichever_exit_condition_fires_first_all_waits_for_both() {
    let b = flat(&[100.0, 100.0, 120.0, 130.0, 125.0, 90.0, 80.0, 80.0]);
    let s = merge(
        no_costs(),
        json!({"entryLong": [{"left": "close", "op": ">", "right": 110}],
            "exitLong": [{"left": "close", "op": "<", "right": 128}, {"left": "close", "op": "<", "right": 100}]}),
    );
    // Long from bar 3's open (signal on bar 2). Bar 4 closes at 125: only the first rule is true; bar 5 at 90: both.
    assert_eq!(run(&b, &merge(s.clone(), json!({"exitMatch": "any"}))).trades[0].exit_time, b[5].time);
    assert_eq!(run(&b, &s).trades[0].exit_time, b[6].time);
    assert_eq!(run(&b, &merge(s, json!({"exitMatch": "any"}))).trades[0].exit_reason, "Exit long");
}

#[test]
fn max_bars_in_trade_closes_a_trade_after_that_many_bars_unless_an_exit_fires_first() {
    let closes: Vec<f64> = (0..30).map(|i| 100.0 + i as f64).collect();
    let b = flat(&closes);
    let s = merge(no_costs(), json!({"entryLong": [{"left": "close", "op": ">", "right": 0}], "maxBarsInTrade": 5}));
    let r = run(&b, &s);
    assert!(r.trades.len() > 2);
    for t in &r.trades[..r.trades.len() - 1] {
        assert_eq!(t.bars, 5);
        assert_eq!(t.exit_reason, "Time exit");
    }
    let early = run(&b, &merge(s.clone(), json!({"exitLong": [{"left": "close", "op": ">=", "right": 103}]}))).trades[0].clone();
    assert_eq!(early.exit_reason, "Exit long");
    assert!(early.bars < 5);
    assert_eq!(run(&b, &merge(s, json!({"maxBarsInTrade": 0}))).trades.len(), 1); // 0 turns it off
}

// @mats8038: real tick and spread simulation.
#[test]
fn the_spread_fills_buys_at_the_ask_and_sells_at_the_bid() {
    let b = vec![day(0, 100.0, 100.0, 100.0, 100.0), day(1, 100.0, 100.0, 100.0, 100.0), day(2, 100.0, 100.0, 100.0, 100.0), day(3, 100.0, 100.0, 100.0, 100.0)];
    let s = merge(no_costs(), json!({"spreadPct": 0.2, "entryLong": [{"left": "close", "op": ">", "right": 0}], "exitLong": [{"left": "close", "op": ">", "right": 0}]}));
    let t = run(&b, &s).trades[0].clone();
    assert!((t.entry_price - 100.1).abs() < 1e-9);
    assert!((t.exit_price - 99.9).abs() < 1e-9);
    assert!(run(&b, &s).stats.fees_and_slippage.contains("0.2% spread"));
}

#[test]
fn a_longs_stop_triggers_on_the_bid_so_the_spread_can_set_it_off_when_the_mid_doesnt() {
    let b = vec![day(0, 100.0, 100.0, 100.0, 100.0), day(1, 100.0, 100.0, 98.15, 99.0), day(2, 99.0, 99.0, 99.0, 99.0)];
    let s = merge(no_costs(), json!({"stopLossPct": 2, "entryLong": [{"left": "close", "op": ">", "right": 0}]}));
    assert_eq!(run(&b, &s).trades[0].exit_reason, "End of data");
    assert_eq!(run(&b, &merge(s, json!({"spreadPct": 0.2}))).trades[0].exit_reason, "Stop"); // bid 98.05 < stop 98.098
}

#[test]
fn fills_inside_a_bar_cautious_tradingview_path_and_the_bar_magnifier() {
    // Bar 1 touches both the 2% stop (98) and the 2% target (102); its high is nearer the open than its low.
    let b = vec![day(0, 100.0, 100.0, 100.0, 100.0), day(1, 100.0, 102.5, 97.0, 100.0), day(2, 100.0, 100.0, 100.0, 100.0)];
    let s = merge(no_costs(), json!({"stopLossPct": 2, "takeProfitPct": 2, "entryLong": [{"left": "close", "op": ">", "right": 0}]}));
    assert_eq!(run(&b, &s).trades[0].exit_reason, "Stop");
    assert_eq!(run(&b, &merge(s.clone(), json!({"intrabar": "ohlc"}))).trades[0].exit_reason, "Target");
    // The real lower-timeframe bars show it fell first.
    let t1 = b[1].time;
    let sub = vec![
        Bar { time: t1, open: 100.0, high: 100.0, low: 97.0, close: 97.5, volume: NAN },
        Bar { time: t1 + 43200, open: 97.5, high: 102.5, low: 97.5, close: 100.0, volume: NAN },
    ];
    let m = backtest(&b, &merge(s.clone(), json!({"intrabar": "magnifier"})), &sub).unwrap();
    assert_eq!(m.trades[0].exit_reason, "Stop");
    assert_eq!(m.trades[0].exit_price, 98.0);
    assert_eq!(m.stats.intrabar_covered, 1);
    assert!(m.stats.fills.contains("inside 1 of 3 bars, the rest on the OHLC path"), "{}", m.stats.fills);
    // Rising first inside the bar: the target fills.
    let up = vec![
        Bar { time: t1, open: 100.0, high: 102.5, low: 100.0, close: 101.0, volume: NAN },
        Bar { time: t1 + 43200, open: 101.0, high: 101.0, low: 97.0, close: 100.0, volume: NAN },
    ];
    assert_eq!(backtest(&b, &merge(s, json!({"intrabar": "magnifier"})), &up).unwrap().trades[0].exit_reason, "Target");
}

#[test]
fn a_bar_that_opens_past_the_stop_fills_at_the_open_on_every_fill_setting() {
    let b = vec![day(0, 100.0, 100.0, 100.0, 100.0), day(1, 100.0, 100.0, 99.0, 99.0), day(2, 95.0, 96.0, 94.0, 95.0), day(3, 95.0, 95.0, 95.0, 95.0)];
    let s = merge(no_costs(), json!({"stopLossPct": 2, "entryLong": [{"left": "close", "op": ">", "right": 0}]}));
    for intrabar in ["worst", "ohlc", "magnifier"] {
        let t = run(&b, &merge(s.clone(), json!({ "intrabar": intrabar }))).trades[0].clone();
        assert_eq!(t.exit_reason, "Stop");
        assert_eq!(t.exit_price, 95.0);
    }
}

#[test]
fn the_magnifier_picks_the_finest_timeframe_that_covers_the_test_in_20000_bars() {
    let tf = |a: f64, b: f64| magnifier_tf(a, b, 20000.0).map(|x| x.0);
    assert_eq!(tf(14400.0, 1000.0 * 14400.0).as_deref(), Some("15m"));
    assert_eq!(tf(86400.0, 1000.0 * 86400.0).as_deref(), Some("4h"));
    assert_eq!(tf(3600.0, 300.0 * 3600.0).as_deref(), Some("1m"));
    assert_eq!(tf(3600.0, 500.0 * 3600.0).as_deref(), Some("5m"));
    assert!(tf(60.0, 1000.0 * 60.0).is_none());
}

// ---- port-specific checks
#[test]
fn js_value_semantics_of_strategy_fields() {
    assert_eq!(js_num(Some(&json!(" 12 "))), 12.0);
    assert_eq!(js_num(Some(&json!("0x10"))), 16.0);
    assert_eq!(js_num(Some(&json!(""))), 0.0);
    assert!(js_num(Some(&json!("1,5"))).is_nan());
    assert!(js_num(Some(&json!("inf"))).is_nan());
    assert_eq!(js_num(Some(&json!("-Infinity"))), f64::NEG_INFINITY);
    assert_eq!(js_num(Some(&Value::Null)), 0.0);
    assert!(js_truthy(Some(&json!("0"))));
    assert!(!js_truthy(Some(&json!(0))));
    assert_eq!(js_string(Some(&json!(0.1))), "0.1");
    assert_eq!(js_string(None), "undefined");
}

#[test]
fn errors_carry_the_js_messages() {
    let bars = btc();
    let msg = |rule: Value, ind: Value| -> String {
        let mut res = Resolver::new(&bars, ind.as_object().cloned().unwrap_or_default());
        match res.condition(&rule) {
            Err(e) => e.to_string(),
            Ok(f) => {
                for i in 0..bars.len() as i64 {
                    if let Err(e) = f.test(i) {
                        return e.to_string();
                    }
                }
                String::new()
            }
        }
    };
    assert_eq!(
        msg(json!({"left": "nope", "op": ">", "right": 1}), json!({})),
        "Unknown operand \"nope\". Define it under indicators or use a price field or number."
    );
    assert_eq!(msg(json!({"left": "close", "op": "=>", "right": 1}), json!({})), "Unknown operator \"=>\"");
    assert!(msg(json!({"left": "x", "op": ">", "right": 1}), json!({"x": {"id": "nope"}})).starts_with("Unknown indicator"));
    assert!(backtest(&bars, &j(json!({"entryLong": null})), &[]).is_err());
}
