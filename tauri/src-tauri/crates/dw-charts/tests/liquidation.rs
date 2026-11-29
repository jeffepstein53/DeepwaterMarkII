//! Order flow, steps E1 and E3: the liquidation model on hand-made bars, and chart bars → the model's inputs (ports of
//! tests/charts/core/liquidation_tests.cpp and liqrender_tests.cpp; the COIN-M inverse case and the allocation count
//! are left out: the Charts tab only reads Binance USD-M).
use dw_charts::core::flow::liq_calibration::prepare_liq;
use dw_charts::core::flow::liquidation::{bracket_for, liquidation_price, LeverageBracket, LiqBar, LiqGrid, LiqParams, LiquidationModel};
use dw_charts::core::types::Bar;

const NAN: f64 = f64::NAN;
fn flat(p: f64, oi: f64) -> LiqBar { flat_v(p, oi, 1e9, NAN) }
fn flat_v(p: f64, oi: f64, vol: f64, ratio: f64) -> LiqBar { LiqBar { open: p, high: p, low: p, close: p, volume: vol, oi, ratio } }
fn bar(o: f64, h: f64, l: f64, c: f64, vol: f64, oi: f64) -> LiqBar { LiqBar { open: o, high: h, low: l, close: c, volume: vol, oi, ratio: NAN } }
fn only(lev: f64) -> LiqParams { LiqParams { leverages: vec![(lev, 1.0)], ..Default::default() } }
/// rows of height 1 centred on whole prices: price 90 is in row 40 whatever the last bit of 100 × 0.9
fn unit_grid() -> LiqGrid { LiqGrid { price_low: 49.5, row_height: 1.0, rows: 100 } }
fn near(a: f64, b: f64) -> bool { (a - b).abs() <= 1e-9 * b.abs().max(1.0) }
fn col(m: &LiquidationModel, long: bool, c: usize, r: usize) -> f32 {
    let rows = m.grid.rows as usize;
    if long { m.long_cols[c * rows + r] } else { m.short_cols[c * rows + r] }
}

#[test]
fn liquidation_price_is_binances_isolated_formula() {
    let binance = |ep: f64, lev: f64, side: f64, mmr: f64, cum: f64, notional: f64| {
        let q = notional / ep;
        let wb = q * ep / lev;
        (wb + cum - side * q * ep) / (q * mmr - side * q)
    };
    assert!(near(liquidation_price(60000.0, 10.0, true, 0.004, 0.0, 10000.0), binance(60000.0, 10.0, 1.0, 0.004, 0.0, 10000.0)));
    assert!(near(liquidation_price(60000.0, 10.0, false, 0.004, 0.0, 10000.0), binance(60000.0, 10.0, -1.0, 0.004, 0.0, 10000.0)));
    assert!(near(liquidation_price(60000.0, 10.0, true, 0.005, 50.0, 100000.0), binance(60000.0, 10.0, 1.0, 0.005, 50.0, 100000.0)));
    assert!(near(liquidation_price(60000.0, 25.0, false, 0.01, 1300.0, 600000.0), binance(60000.0, 25.0, -1.0, 0.01, 1300.0, 600000.0)));
    assert!(near(liquidation_price(60000.0, 10.0, true, 0.004, 0.0, 10000.0), 60000.0 * 0.9 / 0.996));
    assert!(near(liquidation_price(100.0, 10.0, true, 0.0, 0.0, 1.0), 90.0));
    assert!(near(liquidation_price(100.0, 10.0, false, 0.0, 0.0, 1.0), 110.0));
    let br = [
        LeverageBracket { notional_cap: 50000.0, max_leverage: 125, mmr: 0.004, cum: 0.0 },
        LeverageBracket { notional_cap: 600000.0, max_leverage: 100, mmr: 0.005, cum: 50.0 },
        LeverageBracket { notional_cap: 3000000.0, max_leverage: 75, mmr: 0.0065, cum: 950.0 },
    ];
    assert_eq!(bracket_for(&br, 10000.0).unwrap().notional_cap, 50000.0);
    assert_eq!(bracket_for(&br, 50000.0).unwrap().notional_cap, 50000.0);
    assert_eq!(bracket_for(&br, 50001.0).unwrap().notional_cap, 600000.0);
    assert_eq!(bracket_for(&br, 1e9).unwrap().notional_cap, 3000000.0);
    assert!(bracket_for(&[], 1.0).is_none());
}

#[test]
fn open_interest_rises_then_the_price_falls_through_the_longs() {
    let mut m = LiquidationModel::new(unit_grid(), only(10.0));
    m.step(&flat(100.0, 1000.0), true);
    assert_eq!(m.longs[40], 0.0);
    m.step(&bar(100.0, 101.0, 99.0, 100.0, 500.0, 1100.0), true);
    assert!(near(m.longs[40], 100.0));
    assert!(near(m.shorts[60], 100.0));
    assert!(near(col(&m, true, 1, 40) as f64, 100.0));
    assert_eq!(m.liq_long[1], 0.0);
    // even when that bar's own range spans both levels
    let mut wide = LiquidationModel::new(unit_grid(), only(10.0));
    wide.step(&flat(100.0, 1000.0), true);
    wide.step(&bar(100.0, 111.0, 89.0, 100.0, 1e9, 1100.0), true);
    assert!(near(wide.longs[40], 100.0));
    assert!(near(wide.shorts[60], 100.0));
    assert_eq!(wide.liq_long[1] + wide.liq_short[1], 0.0);
    m.step(&bar(100.0, 100.0, 89.0, 90.0, 0.0, 1100.0), true);
    assert_eq!(m.longs[40], 0.0);
    assert!(near(m.liq_long[2], 100.0));
    assert!(near(m.shorts[60], 100.0));
    assert_eq!(m.liq_short[2], 0.0);
    assert!(near(col(&m, true, 1, 40) as f64, 100.0));
    assert_eq!(col(&m, true, 2, 40), 0.0);
    m.step(&bar(90.0, 111.0, 90.0, 111.0, 0.0, 1100.0), true);
    assert!(near(m.liq_short[3], 100.0));
    assert_eq!(m.bars, 4);
}

#[test]
fn a_bar_reaching_into_a_row_takes_that_part() {
    let mut m = LiquidationModel::new(LiqGrid { price_low: 49.5, row_height: 2.0, rows: 50 }, only(10.0));
    m.step(&flat(100.0, 1000.0), true);
    m.step(&bar(100.0, 100.0, 100.0, 100.0, 1e9, 1100.0), true);
    assert!(near(m.longs[20], 100.0));
    m.step(&bar(100.0, 100.0, 90.5, 95.0, 0.0, 1100.0), true);
    assert!(near(m.longs[20], 50.0));
    assert!(near(m.liq_long[2], 50.0));
    m.step(&bar(95.0, 110.0, 95.0, 100.0, 0.0, 1100.0), true);
    assert!(near(m.shorts[30], 75.0));
    assert!(near(m.liq_short[3], 25.0));
    let p = LiqParams { consume: 0.5, ..only(10.0) };
    let mut h = LiquidationModel::new(unit_grid(), p);
    h.step(&flat(100.0, 1000.0), true);
    h.step(&flat(100.0, 1100.0), true);
    h.step(&bar(100.0, 100.0, 80.0, 85.0, 0.0, 1100.0), true);
    assert!(near(h.longs[40], 50.0));
}

#[test]
fn falling_open_interest_shrinks_levels_volume_caps_what_opened() {
    let mut m = LiquidationModel::new(unit_grid(), only(10.0));
    m.step(&flat(100.0, 1000.0), true);
    m.step(&flat(100.0, 1100.0), true);
    m.step(&flat(100.0, 1045.0), true);
    assert!(near(m.longs[40], 95.0));
    assert!(near(m.shorts[60], 95.0));
    let mut v = LiquidationModel::new(unit_grid(), only(10.0));
    v.step(&flat(100.0, 1000.0), true);
    v.step(&flat_v(100.0, 1100.0, 30.0, NAN), true);
    assert!(near(v.longs[40], 30.0));
    v.step(&flat(100.0, NAN), true);
    v.step(&flat(100.0, 1110.0), true);
    assert!(near(v.longs[40], 40.0));
}

#[test]
fn accounts_ratio_and_candle_tilt() {
    let mut m = LiquidationModel::new(unit_grid(), only(10.0));
    m.step(&flat(100.0, 1000.0), true);
    m.step(&flat_v(100.0, 1100.0, 1e9, 3.0), true);
    assert!(near(m.longs[40], 150.0));
    assert!(near(m.shorts[60], 50.0));
    let p = LiqParams { candle_bias: 0.5, ..only(10.0) };
    let mut c = LiquidationModel::new(unit_grid(), p);
    c.step(&flat(100.0, 1000.0), true);
    c.step(&bar(99.0, 101.0, 99.0, 101.0, 1e9, 1100.0), true);
    let entry = (101.0 + 99.0 + 101.0) / 3.0;
    assert!(near(c.longs[unit_grid().row_of(entry * 0.9) as usize], 190.0));
    assert!(near(c.shorts[unit_grid().row_of(entry * 1.1) as usize], 10.0));
}

#[test]
fn leverage_spread_bracket_cap_fading_outside_the_grid() {
    let two = LiqParams { leverages: vec![(10.0, 3.0), (25.0, 1.0)], ..Default::default() };
    let mut m = LiquidationModel::new(unit_grid(), two);
    m.step(&flat(100.0, 1000.0), true);
    m.step(&flat(100.0, 1100.0), true);
    assert!(near(m.longs[40], 75.0));
    assert!(near(m.longs[46], 25.0));
    assert!(near(m.shorts[54], 25.0));
    m.step(&bar(100.0, 100.0, 10.0, 20.0, 0.0, 1100.0), true);
    assert!(near(m.liq_long[2], 100.0));
    m.step(&bar(20.0, 500.0, 20.0, 400.0, 0.0, 1100.0), true);
    assert!(near(m.liq_short[3], 100.0));
    let capped = LiqParams { brackets: vec![LeverageBracket { notional_cap: 50000.0, max_leverage: 50, mmr: 0.01, cum: 0.0 }], ..only(125.0) };
    let mut b = LiquidationModel::new(unit_grid(), capped);
    b.step(&flat(100.0, 1000.0), true);
    b.step(&flat(100.0, 1100.0), true);
    assert!(near(b.longs[unit_grid().row_of(100.0 * 0.98 / 0.99) as usize], 100.0));
    let fade = LiqParams { decay_half_life_bars: 2.0, ..only(10.0) };
    let mut f = LiquidationModel::new(unit_grid(), fade);
    for oi in [1000.0, 1100.0, 1100.0, 1100.0] {
        f.step(&flat(100.0, oi), true);
    }
    assert!((f.longs[40] - 50.0).abs() < 1e-10);
    let mut o = LiquidationModel::new(LiqGrid { price_low: 85.0, row_height: 1.0, rows: 50 }, only(5.0));
    o.step(&flat(100.0, 1000.0), true);
    o.step(&flat(100.0, 1100.0), true);
    assert!(near(o.out_of_grid, 100.0));
    assert!(near(o.shorts[35], 100.0));
}

#[test]
fn inputs_closed_bars_last_max_bars_statistics_at_each_close() {
    let t0: i64 = 1795000200;
    let five = 300_000;
    let bars: Vec<Bar> = (0..10)
        .map(|i| Bar { time: t0 + i * 300, open: 100.0, high: 101.0 + (i % 3) as f64, low: 99.0 - (i % 2) as f64, close: 100.5, volume: 10.0 })
        .collect();
    let oi: Vec<(i64, f64)> = (0..10).filter(|i| *i != 4).map(|i| ((t0 + 300 * (i + 1)) * 1000, 1000.0 + i as f64)).collect();
    let ratio = vec![((t0 + 300) * 1000, 2.0)];
    let now = (t0 + 300 * 9 + 100) * 1000;
    let inp = prepare_liq(&bars, five, now, &oi, &ratio, &LiqParams::default(), 1000, 400, true);
    assert_eq!(inp.bars.len(), 9);
    assert_eq!(inp.open_ms[0], t0 * 1000);
    assert_eq!(inp.bars[0].oi, 1000.0);
    assert_eq!(inp.bars[4].oi, 1003.0);
    assert_eq!(inp.bars[8].oi, 1008.0);
    assert_eq!(inp.oi_known, 9);
    assert_eq!(inp.bars[0].ratio, 2.0);
    assert_eq!(inp.bars[3].ratio, 2.0);
    assert!(inp.bars[4].ratio.is_nan());
    let last3 = prepare_liq(&bars, five, now, &oi, &ratio, &LiqParams::default(), 3, 400, false);
    assert_eq!(last3.bars.len(), 3);
    assert_eq!(last3.open_ms[0], (t0 + 300 * 6) * 1000);
    assert!(last3.bars[0].ratio.is_nan());
    assert!((inp.grid.price_low - 98.0 * 0.78).abs() < 1e-9);
    assert!((inp.grid.price_low + inp.grid.row_height * inp.grid.rows as f64 - 103.0 * 1.22).abs() < 1e-9);
    assert_eq!(inp.grid.rows, 400);
    let high = LiqParams { leverages: vec![(25.0, 1.0), (100.0, 1.0)], ..Default::default() };
    let tight = prepare_liq(&bars, five, now, &oi, &ratio, &high, 1000, 400, true);
    assert!((tight.grid.price_low - 98.0 * 0.94).abs() < 1e-9);
    let none = prepare_liq(&bars[..1], five, t0 * 1000 + 1000, &oi, &ratio, &LiqParams::default(), 1000, 400, true);
    assert!(none.bars.is_empty());
    assert_eq!(none.grid.rows, 0);
}
