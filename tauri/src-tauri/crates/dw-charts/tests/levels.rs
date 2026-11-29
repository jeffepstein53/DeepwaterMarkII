//! Ports of tests/charts/core/liquiditylevels_tests.cpp (pivots by window and zigzag, equal highs / lows, sweeps by wick
//! or close, tests, bar by bar == all at once), resampler_tests.cpp (the incremental resampler, missing bars, the live
//! bar, session days across the 2026 changes of clock) and sessionlevels_tests.cpp (previous day / week, London /
//! New York sessions). The allocation counts of the Qt tests have no Rust counterpart.
mod common;
use chrono::{NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;
use common::*;
use dw_charts::core::series;
use dw_charts::core::smc::*;
use dw_charts::core::{Bar, Bars};

fn hl(h: f64, l: f64, t: i64) -> Bar {
    Bar { time: t, open: (h + l) / 2.0, high: h, low: l, close: (h + l) / 2.0, volume: 1.0 }
}
fn ohlc(o: f64, h: f64, l: f64, c: f64, t: i64) -> Bar {
    Bar { time: t, open: o, high: h, low: l, close: c, volume: 1.0 }
}
fn from_highs(highs: &[f64]) -> Vec<Bar> {
    highs.iter().enumerate().map(|(i, &h)| hl(h, h - 1.0, 1000 + 60 * (i as i64 + 1))).collect()
}
fn window(l: i32, r: i32) -> SwingParams {
    SwingParams { left: l, right: r, ..Default::default() }
}
fn utc(y: i32, m: u32, d: u32, h: u32, mi: u32) -> i64 {
    Utc.with_ymd_and_hms(y, m, d, h, mi, 0).unwrap().timestamp()
}
fn utc_d(y: i32, m: u32, d: u32) -> i64 {
    utc(y, m, d, 0, 0)
}
fn hm(h: u32, m: u32) -> NaiveTime {
    NaiveTime::from_hms_opt(h, m, 0).unwrap()
}

// ------------------------------------------------------------------------------------------------ swings and levels

#[test]
fn swings_window_a_high_is_a_pivot_over_n_bars_each_side_confirmed_n_bars_later_edges_equal_tops() {
    //                        0    1    2    3    4    5    6    7    8    9
    let bars = from_highs(&[1.0, 2.0, 5.0, 3.0, 2.0, 4.0, 4.0, 1.0, 2.0, 6.0]);
    let r = detect_swings(&bars, &window(2, 2));
    let highs: Vec<i32> = r.confirmed.iter().filter(|p| p.high).map(|p| p.index).collect();
    assert_eq!(highs, vec![2, 5]); // 4 and 4: the left one (strictly above its left, at least as high as its right)
    let p2 = r.confirmed.iter().find(|p| p.high && p.index == 2).unwrap();
    assert_eq!(p2.confirmed_at, 4); // two bars later
    assert_eq!(p2.time, bars[2].time);
    // the last bar (6) is a high so far, but only provisional: no bars after it yet
    assert!(r.provisional.iter().any(|p| p.high && p.index == 9 && p.confirmed_at == -1));
    // the first bars can't be pivots (no full window before them), even the highest
    let first = detect_swings(&from_highs(&[9.0, 1.0, 2.0, 1.0, 1.0, 1.0]), &window(2, 2));
    assert!(first.confirmed.iter().all(|p| !(p.high && p.index < 2)));
    // lows mirrored (lows = high − 1)
    assert!(r.confirmed.iter().any(|p| !p.high && p.index == 7 && p.price == 0.0));
}

#[test]
fn swings_zigzag_a_high_confirmed_when_the_price_falls_back_by_the_percentage_or_atrs() {
    let p = SwingParams { method: PivotMethod::Percent, percent: 5.0, ..Default::default() };
    // up to 110 (bar 3), down: 104.6 isn't 5 % below 110, 104.4 is → confirmed on bar 5; then up 5 % from the low → low
    let b = vec![hl(100.0, 99.0, 1), hl(105.0, 101.0, 2), hl(108.0, 104.0, 3), hl(110.0, 106.0, 4), hl(108.0, 104.6, 5), hl(106.0, 104.4, 6), hl(105.0, 103.0, 7), hl(109.0, 104.0, 8)];
    let r = detect_swings(&b, &p);
    // first: the low of bar 0 (99), confirmed by bar 1 rising 5 % above it (105 ≥ 103.95)
    assert!(!r.confirmed[0].high);
    assert_eq!((r.confirmed[0].index, r.confirmed[0].confirmed_at), (0, 1));
    assert!(r.confirmed.len() >= 3);
    assert!(r.confirmed[1].high);
    assert_eq!((r.confirmed[1].index, r.confirmed[1].price, r.confirmed[1].confirmed_at), (3, 110.0, 5));
    // the low: 103 at bar 6 (index 6), confirmed when 103 × 1.05 = 108.15 is reached (bar 7: 109)
    assert!(r.confirmed.iter().any(|q| !q.high && q.index == 6 && q.confirmed_at == 7));
    // ATR: nothing confirmed before the ATR exists (14 bars), then reversals of 1.5 ATR
    let a = SwingParams { method: PivotMethod::Atr, ..Default::default() };
    let walk: Vec<Bar> = (0..40).map(|i| hl(100.0 + 10.0 * (i as f64 / 4.0).sin() + 1.0, 100.0 + 10.0 * (i as f64 / 4.0).sin() - 1.0, i)).collect();
    let ra = detect_swings(&walk, &a);
    assert!(!ra.confirmed.is_empty());
    assert!(ra.confirmed[0].confirmed_at >= 13);
}

fn pct(tol: f64, thick: f64, rule: SweepRule) -> EngineParams {
    EngineParams { swing: window(1, 1), tolerance_unit: SizeUnit::Percent, tolerance: tol, thickness_unit: SizeUnit::Percent, thickness: thick, sweep: rule, ..Default::default() }
}
// two tops of 100 and 100.05 apart from each other, then quiet bars under them
fn two_tops() -> Vec<Bar> {
    vec![hl(98.0, 97.0, 0), hl(100.0, 98.0, 0), hl(98.0, 96.0, 0), hl(100.05, 98.0, 0), hl(98.0, 96.5, 0), hl(98.5, 97.0, 0)]
}

#[test]
fn levels_equal_highs_grouped_within_the_tolerance_most_extreme_price_members_stable_id_or_not() {
    let mut wide = LiquidityLevelEngine::new(&pct(0.1, 0.1, SweepRule::Wick));
    wide.run(&two_tops());
    assert_eq!(wide.active(LevelSide::BuySide).len(), 1);
    let l = wide.levels()[wide.active(LevelSide::BuySide)[0] as usize].clone();
    assert_eq!(l.members, 2);
    assert_eq!(l.kind, LevelKind::Equal);
    assert_eq!(l.price, 100.05); // the stops sit above the higher top
    assert_eq!(l.id, 0); // the first top's id, kept
    assert_eq!(l.origin_index, 1);
    assert!((l.zone_high - (100.05 + 0.10005)).abs() < 1e-9); // zone above it, 0.1 % thick
    // the second top a little lower: the level stays at the higher first one
    let mut lower = LiquidityLevelEngine::new(&pct(0.1, 0.1, SweepRule::Wick));
    lower.run(&[hl(98.0, 97.0, 0), hl(100.05, 98.0, 0), hl(98.0, 96.0, 0), hl(100.0, 98.0, 0), hl(98.0, 96.5, 0), hl(98.5, 97.0, 0)]);
    let ll = &lower.levels()[lower.active(LevelSide::BuySide)[0] as usize];
    assert_eq!((ll.price, ll.members), (100.05, 2));
    // 0.01 %: 100 and 100.05 (0.05 % apart) are not equal — the second top went through the first: two levels, the
    // first swept by the second's bar
    let mut tight = LiquidityLevelEngine::new(&pct(0.01, 0.1, SweepRule::Wick));
    tight.run(&two_tops());
    let buy: Vec<Level> = tight.levels().iter().filter(|x| x.side == LevelSide::BuySide).cloned().collect();
    assert_eq!(buy.len(), 2);
    assert_eq!(tight.active(LevelSide::BuySide).len(), 1);
    assert!(buy[0].swept);
    assert_eq!(buy[0].swept_index, 3);
    assert_eq!((buy[1].price, buy[1].members), (100.05, 1));
    assert!(wide.score(&l) > tight.score(&buy[1]));
}

#[test]
fn levels_swept_by_a_wick_or_only_by_a_close_tests_counted_once_per_bar_depth_and_sweeping_bar_kept_gaps() {
    // one top at 100 (zone 100 … 100.1)
    let base = vec![hl(98.0, 97.0, 1), hl(100.0, 98.0, 2), hl(98.0, 96.0, 3)];
    let poke = ohlc(98.0, 100.5, 97.5, 99.8, 4); // wick above, close below
    let close_above = ohlc(99.0, 100.3, 98.5, 100.2, 5); // closes above
    let mut w = LiquidityLevelEngine::new(&pct(0.01, 0.1, SweepRule::Wick));
    w.run(&base);
    w.step(&poke);
    assert!(w.levels()[0].swept);
    assert_eq!((w.levels()[0].swept_index, w.levels()[0].swept_time), (3, 4));
    assert!((w.levels()[0].depth - 0.5).abs() < 1e-12);
    assert!(w.active(LevelSide::BuySide).is_empty());
    let mut c = LiquidityLevelEngine::new(&pct(0.01, 0.1, SweepRule::Close));
    c.run(&base);
    c.step(&poke);
    assert!(!c.levels()[0].swept); // a wick through is a test, not a sweep
    assert_eq!(c.levels()[0].tests, 1);
    c.step(&close_above);
    assert!(c.levels()[0].swept);
    assert_eq!(c.levels()[0].swept_index, 4);
    assert!((c.levels()[0].depth - 0.3).abs() < 1e-12);
    // reaching the zone from below without going through
    let mut t = LiquidityLevelEngine::new(&pct(0.01, 1.0, SweepRule::Wick)); // zone 1 % thick above 100
    t.run(&base);
    t.step(&ohlc(98.0, 99.99, 97.0, 98.0, 6)); // under the price: not even in the zone (zone is above the price)
    assert_eq!(t.levels()[0].tests, 0);
    // sell-side mirror: a low at 96 (bar 2), zone below it; a bar to 95.9 sweeps it
    assert_eq!(t.active(LevelSide::SellSide).len(), 1);
    t.step(&ohlc(97.0, 97.5, 95.9, 97.0, 7));
    assert!(t.levels().last().unwrap().swept || t.active(LevelSide::SellSide).is_empty());
    // a gap over a buy-side level (the whole bar above it) sweeps it too
    let mut g = LiquidityLevelEngine::new(&pct(0.01, 0.1, SweepRule::Wick));
    g.run(&base);
    g.step(&ohlc(103.0, 104.0, 102.0, 103.5, 8));
    assert!(g.levels()[0].swept);
    assert!((g.levels()[0].depth - 4.0).abs() < 1e-12);
}

#[test]
fn levels_a_test_is_a_bar_entering_the_zone_without_sweeping_counted_once_per_bar_and_raises_the_score() {
    let base = vec![hl(98.0, 97.0, 1), hl(100.0, 98.0, 2), hl(98.0, 96.0, 3)];
    let mut c = LiquidityLevelEngine::new(&pct(0.01, 0.5, SweepRule::Close));
    c.run(&base);
    let s0 = c.score(&c.levels()[0]);
    c.step(&ohlc(99.0, 100.2, 98.0, 99.5, 4));
    c.step(&ohlc(99.0, 100.4, 98.0, 99.9, 5));
    assert_eq!(c.levels()[0].tests, 2);
    assert!(c.score(&c.levels()[0]) > s0 + 0.99);
    assert!(!c.levels()[0].swept);
}

fn walk(n: usize, seed: u64) -> Vec<Bar> {
    let mut rng = TestRng(seed);
    let mut v = vec![];
    let mut p = 60000.0;
    for i in 0..n {
        let c = p * rng.normal(0.004).exp();
        v.push(Bar { time: i as i64 * 60, open: p, high: p.max(c) * (1.0 + 0.002 * rng.uniform()), low: p.min(c) * (1.0 - 0.002 * rng.uniform()), close: c, volume: 1.0 });
        p = c;
    }
    v
}
fn same_levels(a: &LiquidityLevelEngine, b: &LiquidityLevelEngine) -> bool {
    a.levels().len() == b.levels().len()
        && a.levels().iter().zip(b.levels()).all(|(x, y)| {
            x.id == y.id
                && x.side == y.side
                && x.kind == y.kind
                && x.price == y.price
                && x.zone_low == y.zone_low
                && x.zone_high == y.zone_high
                && x.origin_index == y.origin_index
                && x.origin_time == y.origin_time
                && x.members == y.members
                && x.tests == y.tests
                && x.swept == y.swept
                && x.swept_index == y.swept_index
                && x.swept_time == y.swept_time
                && x.depth == y.depth
        })
        && a.active(LevelSide::BuySide) == b.active(LevelSide::BuySide)
        && a.active(LevelSide::SellSide) == b.active(LevelSide::SellSide)
}

#[test]
fn levels_bar_by_bar_or_all_at_once_the_same_levels_the_engines_pivots_are_detect_swings_ones() {
    let bars = walk(3000, 5);
    for rule in [SweepRule::Wick, SweepRule::Close] {
        let p = EngineParams { swing: window(5, 5), sweep: rule, ..Default::default() };
        let (mut all, mut parts) = (LiquidityLevelEngine::new(&p), LiquidityLevelEngine::new(&p));
        all.run(&bars);
        parts.run(&bars[..1234]);
        for b in &bars[1234..] {
            parts.step(b);
        }
        assert!(same_levels(&all, &parts));
        assert!(all.levels().len() > 50);
        assert!(all.levels().iter().any(|l| l.swept));
        assert!(all.levels().iter().any(|l| l.kind == LevelKind::Equal));
        // sorted by price per side
        for s in [LevelSide::BuySide, LevelSide::SellSide] {
            let act = all.active(s);
            assert!(act.windows(2).all(|w| all.levels()[w[0] as usize].price <= all.levels()[w[1] as usize].price));
        }
    }
    // every confirmed pivot reached the engine: members over all levels = confirmed pivots
    let p = EngineParams { swing: window(5, 5), ..Default::default() };
    let mut e = LiquidityLevelEngine::new(&p);
    e.run(&bars);
    let members: i32 = e.levels().iter().map(|l| l.members).sum();
    assert_eq!(members as usize, detect_swings(&bars, &p.swing).confirmed.len());
}

// ------------------------------------------------------------------------------------------------ resampler

fn minute_walk(from: i64, n: usize, seed: u64, skip_every: usize) -> Bars {
    let mut rng = TestRng(seed);
    let mut v = vec![];
    let mut p = 100.0;
    for i in 0..n {
        if skip_every > 0 && i % skip_every == 3 {
            continue;
        }
        let c = p * rng.normal(0.001).exp();
        v.push(Bar { time: from + i as i64 * 60, open: p, high: p.max(c) * (1.0 + 0.001 * rng.uniform()), low: p.min(c) * (1.0 - 0.001 * rng.uniform()), close: c, volume: 1.0 + 10.0 * rng.uniform() });
        p = c;
    }
    v
}
fn same(a: &[Bar], b: &[Bar]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.time == y.time && x.open == y.open && x.high == y.high && x.low == y.low && x.close == y.close && (x.volume - y.volume).abs() <= 1e-9 * x.volume.max(1.0)
        })
}
const UTC_TZ: Tz = chrono_tz::UTC;

#[test]
fn resampler_in_utc_the_same_bars_as_series_resample_one_bar_at_a_time() {
    let src = minute_walk(utc(2026, 1, 28, 22, 7), 60 * 24 * 70, 4, 0); // 70 days of minutes, across month ends
    for tf in ["5m", "15m", "1h", "4h", "1D", "2D", "1W", "2W", "1M"] {
        let want = series::resample(&src, tf).unwrap();
        assert!(same(&resample_bars(&src, tf, UTC_TZ, 0).unwrap(), &want), "{tf}");
        // incremental: closed bars as they close, then the forming one
        let mut r = Resampler::new(tf, UTC_TZ, 0).unwrap();
        let mut got: Vec<Bar> = src.iter().filter_map(|b| r.push(b)).collect();
        got.push(r.forming().unwrap());
        assert!(same(&got, &want), "{tf} incremental");
    }
}

#[test]
fn resampler_missing_source_bars_a_bucket_keeps_the_bars_it_has_an_empty_bucket_gives_no_bar() {
    // 10:00 … 10:14 with 10:03, 10:08, 10:13 missing; then nothing until 10:30
    let mut src = minute_walk(utc(2026, 5, 4, 10, 0), 15, 7, 5);
    src.push(Bar { time: utc(2026, 5, 4, 10, 31), open: 50.0, high: 51.0, low: 49.0, close: 50.5, volume: 2.0 });
    let out = resample_bars(&src, "5m", UTC_TZ, 0).unwrap();
    assert_eq!(out.len(), 4); // 10:00, 10:05, 10:10, 10:30 — no 10:15, 10:20, 10:25
    assert_eq!(out[3].time, utc(2026, 5, 4, 10, 30));
    assert_eq!(out[3].open, 50.0);
    // 10:00 bucket: bars 10:00, 10:01, 10:02, 10:04 (10:03 missing)
    let hi = src[..4].iter().map(|b| b.high).fold(-1.0, f64::max);
    let vol: f64 = src[..4].iter().map(|b| b.volume).sum();
    assert_eq!(out[0].high, hi);
    assert!((out[0].volume - vol).abs() < 1e-9);
    assert_eq!(out[0].close, src[3].close);
}

#[test]
fn resampler_the_forming_source_bar_updating_replaces_itself_older_bars_ignored() {
    let mut r = Resampler::new("5m", UTC_TZ, 0).unwrap();
    let t = utc(2026, 5, 4, 10, 0);
    let b = |t: i64, o: f64, h: f64, l: f64, c: f64, v: f64| Bar { time: t, open: o, high: h, low: l, close: c, volume: v };
    r.push(&b(t, 10.0, 11.0, 9.0, 10.5, 3.0));
    r.push(&b(t + 60, 10.5, 10.6, 10.4, 10.5, 1.0));
    r.push(&b(t + 60, 10.5, 12.0, 10.4, 11.8, 2.0)); // the same minute, later: higher high, more volume
    r.push(&b(t + 60, 10.5, 12.0, 10.1, 11.0, 4.0));
    let f = r.forming().unwrap();
    assert_eq!((f.time, f.open, f.high, f.low, f.close, f.volume), (t, 10.0, 12.0, 9.0, 11.0, 7.0)); // 3 + the last version's 4
    r.push(&b(t + 30, 1.0, 1.0, 1.0, 1.0, 100.0)); // older than the last: ignored
    assert_eq!(r.ignored, 1);
    assert_eq!(r.forming().unwrap().volume, 7.0);
    let closed = r.push(&b(t + 300, 11.0, 11.0, 11.0, 11.0, 1.0)).unwrap();
    assert_eq!((closed.volume, closed.time), (7.0, t));
}

#[test]
fn resampler_session_days_in_a_time_zone_across_the_2026_changes_of_clock() {
    let ny: Tz = chrono_tz::America::New_York;
    let paris: Tz = chrono_tz::Europe::Paris;
    // New York, days from 17:00: US clocks go back on 1 November 2026 (EDT → EST) and forward on 8 March 2026
    let fx = Resampler::new("1D", ny, 17 * 60).unwrap();
    let s1 = fx.bucket_start(utc(2026, 11, 1, 12, 0)); // Sunday noon UTC: the day that began Saturday 17:00 EDT
    assert_eq!(s1, utc(2026, 10, 31, 21, 0)); // 17:00 EDT = 21:00 UTC
    assert_eq!(fx.bucket_end(s1), utc(2026, 11, 1, 22, 0)); // Sunday 17:00 EST = 22:00 UTC: 25 hours
    assert_eq!(fx.bucket_start(utc(2026, 11, 1, 21, 59)), s1);
    assert_eq!(fx.bucket_start(utc(2026, 11, 1, 22, 0)), utc(2026, 11, 1, 22, 0));
    let s2 = fx.bucket_start(utc(2026, 3, 8, 12, 0));
    assert_eq!(s2, utc(2026, 3, 7, 22, 0)); // Saturday 17:00 EST
    assert_eq!(fx.bucket_end(s2), utc(2026, 3, 8, 21, 0)); // Sunday 17:00 EDT: 23 hours
    // Paris, days from midnight: Europe changes on 29 March and 25 October 2026
    let eu = Resampler::new("1D", paris, 0).unwrap();
    let m = eu.bucket_start(utc(2026, 3, 29, 12, 0));
    assert_eq!(m, utc(2026, 3, 28, 23, 0)); // 00:00 CET
    assert_eq!(eu.bucket_end(m), utc(2026, 3, 29, 22, 0)); // next 00:00 CEST: 23 hours
    let o = eu.bucket_start(utc(2026, 10, 25, 12, 0));
    assert_eq!(o, utc(2026, 10, 24, 22, 0));
    assert_eq!(eu.bucket_end(o), utc(2026, 10, 25, 23, 0)); // 25 hours
    // weeks from Monday 00:00 Paris, months from the 1st
    assert_eq!(Resampler::new("1W", paris, 0).unwrap().bucket_start(utc(2026, 11, 18, 12, 0)), utc(2026, 11, 15, 23, 0));
    assert_eq!(Resampler::new("1M", paris, 0).unwrap().bucket_start(utc(2026, 11, 18, 12, 0)), utc(2026, 10, 31, 23, 0));
    // minutes across the US change, resampled to New York days: the 25-hour day holds 25 × 60 minutes
    let mins = minute_walk(utc_d(2026, 10, 30), 60 * 24 * 4, 2, 0);
    let days = resample_bars(&mins, "1D", ny, 17 * 60).unwrap();
    assert_eq!(days.iter().filter(|d| d.time == utc(2026, 10, 31, 21, 0)).count(), 1);
    let vol: f64 = mins.iter().filter(|b| b.time >= utc(2026, 10, 31, 21, 0) && b.time < utc(2026, 11, 1, 22, 0)).map(|b| b.volume).sum();
    for d in &days {
        if d.time == utc(2026, 10, 31, 21, 0) {
            assert!((d.volume - vol).abs() < 1e-6);
        }
    }
}

// ------------------------------------------------------------------------------------------------ sessions and periods

fn london() -> SessionDef {
    SessionDef { kind: LevelKind::London, tz: chrono_tz::Europe::London, start: hm(8, 0), end: hm(16, 30) }
}
fn new_york() -> SessionDef {
    SessionDef { kind: LevelKind::NewYork, tz: chrono_tz::America::New_York, start: hm(9, 30), end: hm(16, 0) }
}
fn asia_overnight() -> SessionDef {
    SessionDef { kind: LevelKind::Asia, tz: chrono_tz::America::New_York, start: hm(20, 0), end: hm(0, 0) } // ICT's Asia range
}
// minute bars from `from`, price = minutes since `from` (so the high/low tell where in time they were made)
fn minutes(from: i64, n: usize) -> Vec<Bar> {
    (0..n)
        .map(|i| {
            let p = 1000.0 + i as f64;
            Bar { time: from + i as i64 * 60, open: p, high: p + 0.5, low: p - 0.5, close: p, volume: 1.0 }
        })
        .collect()
}
fn run_tracker(t: &mut SessionLevelTracker, bars: &[Bar]) -> Vec<PeriodLevel> {
    let (mut out, mut all) = (vec![], vec![]);
    for (i, b) in bars.iter().enumerate() {
        t.step(b, i as i32, &mut out);
        all.extend(out.iter().cloned());
    }
    all
}

#[test]
fn sessions_london_and_new_york_opens_in_utc_through_both_changes_of_clock_2026() {
    let open_of = |s: &SessionDef, at: i64| SessionLevelTracker::session_at(s, at).unwrap().0;
    // winter: London 08:00 GMT, New York 09:30 EST = 14:30 UTC (6 h 30 apart)
    assert_eq!(open_of(&london(), utc(2026, 3, 2, 12, 0)), utc(2026, 3, 2, 8, 0));
    assert_eq!(open_of(&new_york(), utc(2026, 3, 2, 15, 0)), utc(2026, 3, 2, 14, 30));
    // 9 March (US already on summer time, Europe not yet): New York 13:30 UTC, London still 08:00 — 5 h 30 apart
    assert_eq!(open_of(&new_york(), utc(2026, 3, 9, 15, 0)), utc(2026, 3, 9, 13, 30));
    assert_eq!(open_of(&london(), utc(2026, 3, 9, 12, 0)), utc(2026, 3, 9, 8, 0));
    // 30 March (both on summer time): London 07:00 UTC
    assert_eq!(open_of(&london(), utc(2026, 3, 30, 12, 0)), utc(2026, 3, 30, 7, 0));
    // 26 October (Europe back on winter time, US not yet): London 08:00, New York still 13:30 UTC
    assert_eq!(open_of(&london(), utc(2026, 10, 26, 12, 0)), utc(2026, 10, 26, 8, 0));
    assert_eq!(open_of(&new_york(), utc(2026, 10, 26, 15, 0)), utc(2026, 10, 26, 13, 30));
    // 2 November: New York 14:30 UTC again
    assert_eq!(open_of(&new_york(), utc(2026, 11, 2, 15, 0)), utc(2026, 11, 2, 14, 30));
    // outside the hours: nothing; a session running past midnight belongs to the day it started
    assert!(SessionLevelTracker::session_at(&london(), utc(2026, 3, 2, 17, 0)).is_none());
    let asia = SessionLevelTracker::session_at(&asia_overnight(), utc(2026, 11, 3, 3, 30)).unwrap(); // 22:30 NY on 2 November
    assert_eq!(asia, (utc(2026, 11, 3, 1, 0), utc(2026, 11, 3, 5, 0))); // 20:00 EST … 00:00 EST
}

#[test]
fn sessions_each_finished_session_gives_its_high_and_low_with_where_they_were_made() {
    let p = PeriodParams { day: false, week: false, sessions: vec![london()], ..Default::default() };
    let mut t = SessionLevelTracker::new(&p);
    // two days of minutes from Monday 2 March 00:00 UTC
    let all = run_tracker(&mut t, &minutes(utc_d(2026, 3, 2), 2 * 1440));
    assert_eq!(all.len(), 2); // Monday's and Tuesday's London sessions (Tuesday's ends 16:30)
    let mon = &all[0];
    assert_eq!(mon.kind, LevelKind::London);
    assert_eq!((mon.start, mon.end), (utc(2026, 3, 2, 8, 0), utc(2026, 3, 2, 16, 30)));
    // prices rise one a minute: the low at the first minute of the session, the high at its last (16:29)
    assert_eq!(mon.low_time, utc(2026, 3, 2, 8, 0));
    assert_eq!(mon.high_time, utc(2026, 3, 2, 16, 29));
    assert_eq!(mon.high, 1000.0 + (16 * 60 + 29) as f64 + 0.5);
    assert_eq!(mon.low, 1000.0 + (8 * 60) as f64 - 0.5);
}

#[test]
fn periods_previous_day_and_week_utc_and_new_york_days_from_17_00_across_1_november_2026() {
    let p = PeriodParams { sessions: vec![], ..Default::default() };
    let mut t = SessionLevelTracker::new(&p);
    // Monday 2 March 2026 … Tuesday 10 March 00:05 UTC
    let all = run_tracker(&mut t, &minutes(utc_d(2026, 3, 2), 8 * 1440 + 6));
    assert_eq!(all.iter().filter(|l| l.kind == LevelKind::PrevDay).count(), 8); // 2 … 9 March
    assert_eq!(all.iter().filter(|l| l.kind == LevelKind::PrevWeek).count(), 1); // the week of 2 March
    for l in all.iter().filter(|l| l.kind == LevelKind::PrevWeek) {
        assert_eq!((l.start, l.end), (utc_d(2026, 3, 2), utc_d(2026, 3, 9)));
    }
    // New York days from 17:00: the day that began Saturday 31 October 17:00 EDT lasts 25 hours
    let ny = PeriodParams { week: false, tz: chrono_tz::America::New_York, day_start_minutes: 17 * 60, sessions: vec![], ..Default::default() };
    let mut tn = SessionLevelTracker::new(&ny);
    let all = run_tracker(&mut tn, &minutes(utc(2026, 10, 31, 20, 0), 30 * 60));
    assert!(all.iter().any(|l| l.start == utc(2026, 10, 31, 21, 0) && l.end - l.start == 25 * 3600));
}

#[test]
fn engine_with_periods_yesterdays_high_is_a_level_of_its_own_kind_swept_by_todays_move_same_bits_bar_by_bar() {
    let mut e = EngineParams { period_levels: true, ..Default::default() };
    e.swing.left = 50;
    e.swing.right = 50; // few pivots: the period levels are what this checks
    e.periods.sessions = vec![london(), new_york()];
    // day 1 flat around 100 (high 101), day 2 opens at 100 then goes to 102
    let d1 = utc_d(2026, 5, 4);
    let mut bars = vec![];
    for i in 0..1440 {
        bars.push(Bar { time: d1 + i * 60, open: 100.0, high: if i == 700 { 101.0 } else { 100.2 }, low: 99.5, close: 100.0, volume: 1.0 });
    }
    for i in 0..600 {
        bars.push(Bar { time: d1 + 86400 + i * 60, open: 100.0, high: 100.2 + if i > 500 { 2.0 } else { 0.0 }, low: 99.8, close: 100.0, volume: 1.0 });
    }
    let mut all = LiquidityLevelEngine::new(&e);
    all.run(&bars);
    let prev_high = all.levels().iter().filter(|l| l.kind == LevelKind::PrevDay && l.side == LevelSide::BuySide).last().unwrap();
    assert_eq!(prev_high.price, 101.0);
    assert_eq!(prev_high.origin_time, d1 + 700 * 60);
    assert!(prev_high.swept);
    assert_eq!(prev_high.swept_time, d1 + 86400 + 501 * 60);
    assert_eq!(all.levels().iter().filter(|l| l.kind == LevelKind::London).count(), 2); // day 1's London session (high and low)
    let mut parts = LiquidityLevelEngine::new(&e);
    parts.run(&bars[..777]);
    for b in &bars[777..] {
        parts.step(b);
    }
    assert_eq!(parts.levels().len(), all.levels().len());
    assert!(all
        .levels()
        .iter()
        .zip(parts.levels())
        .all(|(a, b)| a.price == b.price && a.swept == b.swept && a.kind == b.kind && a.swept_index == b.swept_index));
}
