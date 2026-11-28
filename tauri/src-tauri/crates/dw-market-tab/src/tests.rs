//! Unit tests of the analytics engine (port of the Qt app's src/analytics/tests/analytics_tests.cc) and of the
//! seasonality engine.
use crate::indicators::*;
use crate::liquidity::*;
use crate::seasonality as se;
use crate::technical::*;
use chrono::NaiveDate;

fn env() {
    static O: std::sync::Once = std::sync::Once::new();
    O.call_once(|| std::env::set_var("DW_PROFILE", std::env::temp_dir().join(format!("dw-market-tab-tests-{}", std::process::id()))));
}
fn near(a: f64, b: f64, eps: f64) -> bool {
    (a - b).abs() <= eps
}
fn bar(t: i64, o: f64, h: f64, l: f64, c: f64, v: f64) -> Bar {
    Bar { t, o, h, l, c, v }
}
fn from_closes(c: &[f64]) -> Vec<Bar> {
    let (t0, step) = (1_700_000_000i64, 86400);
    (0..c.len())
        .map(|i| {
            let o = if i > 0 { c[i - 1] } else { c[i] };
            bar(t0 + i as i64 * step, o, o.max(c[i]) + 0.1, o.min(c[i]) - 0.1, c[i], 1000.0)
        })
        .collect()
}

#[test]
fn averages() {
    let v = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
    let s = sma(&v, 3);
    assert!(!s[1].is_finite());
    assert!(near(s[2], 2.0, 1e-9) && near(s[5], 5.0, 1e-9));
    let e = ema(&v, 3);
    assert!(near(e[2], 2.0, 1e-9) && near(e[3], 3.0, 1e-9) && near(e[5], 5.0, 1e-9));
    let r = roc(&v, 2);
    assert!(near(r[2], 200.0, 1e-9) && near(r[5], 50.0, 1e-9));
}

#[test]
fn rsi_values() {
    let up: Vec<f64> = (0..30).map(|i| 100.0 + i as f64).collect();
    assert!(near(last(&rsi(&up, 14)), 100.0, 1e-9));
    let dn: Vec<f64> = (0..30).map(|i| 100.0 - i as f64).collect();
    assert!(near(last(&rsi(&dn, 14)), 0.0, 1e-9));
    let zz: Vec<f64> = (0..40).map(|i| 100.0 + (i % 2) as f64).collect();
    let x = last(&rsi(&zz, 14));
    assert!(x > 40.0 && x < 60.0);
    // Wilder's classic example (first RSI of his table ≈ 70.53)
    let w = [44.34, 44.09, 44.15, 43.61, 44.33, 44.83, 45.10, 45.42, 45.84, 46.08, 45.89, 46.03, 45.61, 46.28, 46.28];
    assert!(near(rsi(&w, 14)[14], 70.5, 0.1));
}

#[test]
fn atr_vol() {
    let b: Vec<Bar> = (0..20).map(|i| bar(i, 10.0, 11.0, 9.0, 10.0, 0.0)).collect();
    assert!(near(last(&atr(&b, 14)), 2.0, 1e-9));
    let c = vec![100.0; 30];
    assert!(near(last(&realized_vol(&c, 20, 252.0)), 0.0, 1e-9));
    let p = [1.0, 2.0, 3.0, 4.0, 5.0];
    assert!(near(percentile_rank(&p, 0, 5, 3.0), 60.0, 1e-9));
    assert!(near(percentile_rank(&p, -10, 50, 5.0), 100.0, 1e-9));
}

#[test]
fn swing_points() {
    let b = vec![
        bar(0, 1.0, 2.0, 0.5, 1.0, 0.0),
        bar(1, 1.0, 3.0, 0.6, 1.0, 0.0),
        bar(2, 1.0, 5.0, 0.7, 1.0, 0.0),
        bar(3, 1.0, 4.0, 0.4, 1.0, 0.0),
        bar(4, 1.0, 3.5, 0.1, 1.0, 0.0),
        bar(5, 1.0, 3.6, 0.3, 1.0, 0.0),
        bar(6, 1.0, 3.7, 0.35, 1.0, 0.0),
    ];
    let s = swings(&b, 1);
    assert_eq!(s.len(), 2);
    assert!(s.iter().any(|x| x.high && x.index == 2));
    assert!(s.iter().any(|x| !x.high && x.index == 4));
    let f = vec![bar(0, 1.0, 1.0, 0.0, 1.0, 0.0), bar(1, 1.0, 2.0, 0.0, 1.0, 0.0), bar(2, 1.0, 2.0, 0.0, 1.0, 0.0), bar(3, 1.0, 1.0, 0.0, 1.0, 0.0)];
    assert!(swings(&f, 1).iter().all(|x| !x.high));
}

/// Two equal highs at 1.1000 / 1.1005 (within 0.06 %), then price stays below → untested BSL ×2.
fn two_tops(after: Option<f64>) -> Vec<Bar> {
    let mut b = vec![];
    let mut t = 0;
    let mut add = |h: f64, l: f64, c: f64| {
        b.push(bar(t, (h + l) / 2.0, h, l, c, 0.0));
        t += 3600;
    };
    add(1.0950, 1.0900, 1.0940);
    add(1.1000, 1.0930, 1.0960);
    add(1.0970, 1.0920, 1.0930);
    add(1.0960, 1.0880, 1.0900);
    add(1.1005, 1.0940, 1.0950);
    add(1.0980, 1.0910, 1.0920);
    add(1.0950, 1.0890, 1.0900);
    if let Some(a) = after {
        add(a, 1.0900, 1.0960); // pierces 1.1005 and closes back below → sweep
    }
    for i in 0..8 {
        let k = i as f64 * 0.002;
        add(1.0940 - k, 1.0880 - k, 1.0890 - k);
    }
    b
}

#[test]
fn pools() {
    env();
    let p = PoolParams::default();
    let pools = find_pools(&two_tops(None), &p);
    let bsl: Vec<&Pool> = pools.iter().filter(|x| x.side == PoolSide::BuySide).collect();
    assert_eq!(bsl.len(), 1);
    assert_eq!(bsl[0].members, 2);
    assert!(near(bsl[0].level, 1.1005, 1e-12));
    assert_eq!(bsl[0].state, PoolState::Untested);
    assert_eq!(bsl[0].touches, 1);
    for x in find_pools(&two_tops(Some(1.1010)), &p).iter().filter(|x| x.side == PoolSide::BuySide) {
        assert_eq!(x.state, PoolState::Swept);
        assert_eq!(x.event_index, Some(7));
        assert_ne!(x.reversal, Reversal::None);
    }
    // a close above the level is a break, not a sweep
    let mut b = two_tops(None);
    b.insert(7, bar(7 * 3600, 1.0950, 1.1030, 1.0940, 1.1020, 0.0));
    for x in find_pools(&b, &p).iter().filter(|x| x.side == PoolSide::BuySide) {
        assert_eq!(x.state, PoolState::Broken);
    }
    // tolerance: 0.05 % apart with a 0.01 % tolerance → no pool
    let tight = PoolParams { tol_pct: 0.01, ..Default::default() };
    assert_eq!(find_pools(&two_tops(None), &tight).iter().filter(|x| x.side == PoolSide::BuySide).count(), 0);
    let s = stop_run(&pools, 1.1000, 0.0005);
    assert!(s.pool_index.is_some());
    assert_eq!(s.level, StopRunLevel::High); // 0.0005 away = 1 ATR
    assert_eq!(stop_run(&pools, 1.0700, 0.0005).level, StopRunLevel::Low);
}

#[test]
fn sessions() {
    env();
    // two UTC days of hourly bars; day 2 has bars 00:00..13:00
    let d1 = NaiveDate::from_ymd_opt(2026, 10, 21).unwrap().and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
    let mut b = vec![];
    for h in 0..24 {
        b.push(bar(d1 + h * 3600, 1.0, 1.0 + h as f64 * 0.001, 0.9 - h as f64 * 0.001, 1.0, 0.0));
    }
    for h in 0..14 {
        b.push(bar(d1 + 86400 + h * 3600, 1.0, 2.0 + h as f64, 0.5 - h as f64 * 0.01, 1.0, 0.0));
    }
    let t = session_extremes(&b, NaiveDate::from_ymd_opt(2026, 10, 22).unwrap());
    assert_eq!(t.rows.len(), 6);
    // Sydney: the session that opened most recently (21 Oct 20:00 → 22 Oct 05:00 UTC, AEDT). The Qt test still expected
    // an empty row from before that rule ("21:00 → not started"); the Qt code (and this port) fill it.
    assert!(near(t.rows[0].high.unwrap(), 2.0 + 4.0, 1e-9));
    assert!(near(t.rows[1].high.unwrap(), 2.0 + 8.0, 1e-9)); // Tokyo 00..08
    assert!(near(t.rows[2].high.unwrap(), 2.0 + 13.0, 1e-9)); // London 07..13 so far
    assert!(near(t.rows[3].low.unwrap(), 0.5 - 0.13, 1e-9)); // New York 12..13
    assert!(near(t.pdh.unwrap(), 1.023, 1e-9) && near(t.pdl.unwrap(), 0.877, 1e-9));
    assert_eq!(t.rows[1].sub, "today · UTC");
    assert_eq!(t.rows[4].sub, "2026-10-21");
}

#[test]
fn volume() {
    let mut b: Vec<Bar> = (0..30).map(|i| bar(i * 86400, 1.0, 1.0, 1.0, 1.0, 100.0)).collect();
    b.last_mut().unwrap().v = 200.0;
    assert!(near(volume_ratio(&b, 1000).unwrap(), 2.0, 1e-9));
    assert!(near(volume_ratio(&b, 29).unwrap(), 1.0, 1e-9)); // last bar is today → previous complete day
    assert_eq!(volume_sources("EURUSD"), vec!["FXE"]);
    assert_eq!(volume_sources("USDJPY"), vec!["FXY"]);
    assert_eq!(volume_sources("GBPCHF"), vec!["FXB", "FXF"]);
    assert_eq!(volume_sources("GBPNZD"), vec!["FXB"]);
    assert_eq!(volume_sources("BRENT"), vec!["BNO"]);
    assert!(volume_sources("MSFT").is_empty());
    assert_eq!(volume_sources("US10Y"), vec!["-"]);
    for t in proxy_tickers() {
        assert!(dw_market::instruments::find(&t).is_none(), "{t} collides with an app symbol");
    }
}

#[test]
fn technical() {
    env();
    let c: Vec<f64> = (0..300).map(|i| 100.0 * 1.003f64.powi(i) + (i as f64 / 3.0).sin()).collect();
    let b = from_closes(&c);
    let r = technical_read(&b, &[VolumeInput { ticker: "X".into(), bars: b.clone() }], false, 1 << 30);
    assert!(r.ok);
    assert_eq!(r.trend, Lean::Bull);
    assert!(r.trend_pct.unwrap() > 0.1);
    assert!(r.rsi.unwrap() > 50.0);
    assert_eq!(r.volume, VolumeRead::Average);
    assert!(near(r.vol_ratio.unwrap(), 1.0, 1e-9));
    assert_eq!(r.vol_ticker, "X");
    assert!(r.radar.iter().all(|x| (0.0..=100.0).contains(x)));
    let d: Vec<f64> = (0..300).map(|i| 100.0 * 0.997f64.powi(i) + (i as f64 / 3.0).sin()).collect();
    let q = technical_read(&from_closes(&d), &[], false, 1 << 30);
    assert_eq!(q.trend, Lean::Bear);
    assert_eq!(q.volume, VolumeRead::NA);
    assert!(near(q.radar[3], 50.0, 1e-9));
    assert!(!technical_read(&from_closes(&[1.0, 2.0, 3.0]), &[], false, 0).ok);
}

// ------------------------------------------------------------------------------------------------ seasonality
fn day(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}
/// Weekday closes: each year starts at 100 and rises 1 per trading day... reset each Jan 1 by its base.
fn synthetic(from: NaiveDate, to: NaiveDate) -> Vec<se::DailyClose> {
    let mut out = vec![];
    let mut d = from;
    let mut v = 100.0;
    while d <= to {
        use chrono::Datelike;
        if d.weekday().number_from_monday() <= 5 {
            v *= 1.001;
            out.push(se::DailyClose { date: d, close: v });
        }
        d = d.succ_opt().unwrap();
    }
    out
}

#[test]
fn slots_and_periods() {
    assert_eq!(se::slot_of(day(2023, 1, 1)), 0);
    assert_eq!(se::slot_of(day(2024, 2, 29)), 59);
    assert_eq!(se::slot_of(day(2023, 3, 1)), 60);
    assert_eq!(se::slot_of(day(2023, 12, 31)), 365);
    assert_eq!(se::date_of_slot(59, 2023), day(2023, 2, 28));
    assert_eq!(se::month_last_slot(2), 59);
    assert_eq!(se::month_first_slot(12), 335);
    assert_eq!(se::month_of_slot(365), 12);
    assert_eq!(se::Period::custom(200, 10), se::Period { a: 10, b: 200 });
    assert_eq!(se::Period { a: 0, b: 90 }.months(), vec![1, 2, 3]);
}

#[test]
fn seasonality_stats() {
    let today = day(2026, 11, 27);
    let closes = synthetic(day(2015, 12, 1), today);
    let ds = se::build(&closes, 10, today, "X");
    assert_eq!(ds.years.len(), 10);
    assert_eq!(ds.years[0].year, 2017);
    let cur = ds.years.last().unwrap();
    assert_eq!(cur.year, 2026);
    assert!(!cur.finished);
    assert_eq!(cur.reach, se::slot_of(day(2026, 11, 27)));
    let avg = se::average_path(&ds);
    assert!(avg[365].is_finite() && avg[365] > 0.0);
    let yp = se::year_path(&ds, 2026);
    assert!(yp[se::slot_of(day(2026, 12, 15))].is_nan());
    // every year rises: win rate 1, the current year not counted for the full year
    let st = se::compute(&ds, &avg, se::Period::full(), false);
    assert_eq!(st.years_counted, 9);
    assert_eq!(st.win_rate, Some(1.0));
    assert_eq!(st.per_year.len(), 10);
    assert!(!st.per_year.last().unwrap().counted);
    assert_eq!(st.max_drawdown, Some(0.0));
    assert!(st.vol_ratio.is_some());
    // January (done in 2026 too): counted for 10 years
    let jan = se::compute(&ds, &avg, se::Period { a: 0, b: 30 }, false);
    assert_eq!(jan.years_counted, 10);
    assert_eq!(jan.months.len(), 1);
    let m = se::monthly_averages(&ds, true);
    assert_eq!(m.len(), 12);
    assert!(m[0].mean.unwrap() > 0.0);
    // smoothing keeps a straight line straight
    let s = se::smooth_path(&[1.0, 2.0, 3.0, f64::NAN], 1.0, 1);
    assert!(near(s[1], 2.0, 1e-12) && s[3].is_nan());
    assert!(near(se::path_change(&[10.0, 21.0], 1, 1), 10.0, 1e-9));
}
