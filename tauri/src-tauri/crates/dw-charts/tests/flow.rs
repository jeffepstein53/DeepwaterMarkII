// Port of tests/charts/core/flow_trades_tests.cpp, bigtrades_tests.cpp and footprint_tests.cpp (order flow, pure).
// Binance messages are real ones captured 2026-11-18.
use dw_charts::core::flow::big_trades::*;
use dw_charts::core::flow::binance_msg::*;
use dw_charts::core::flow::footprint::*;
use dw_charts::core::flow::ticks::*;
use dw_charts::core::flow::trades::*;
use dw_charts::data::flow::{agg_trades_path, footprint_params, trade_socket_urls, FlowMarket, Venue};
use serde_json::json;

fn dec(s: &str) -> Decimal {
    parse_decimal(s)
}
fn scale(t: &str) -> TickScale {
    TickScale::new(dec(t))
}
fn tr(id: i64, ms: i64) -> Trade {
    Trade { id, time_ms: if ms != 0 { ms } else { id * 10 }, ticks: 100 + id, qty: 1.0, ..Default::default() }
}
fn ids(tp: &TradeTape) -> Vec<i64> {
    tp.iter().map(|t| t.id).collect()
}
fn gaps(tp: &TradeTape) -> Vec<(i64, i64)> {
    tp.gaps().iter().map(|g| (g.from, g.to)).collect()
}

const SPOT_WS: &str = r#"{"e":"aggTrade","E":1795011889809,"s":"BTCUSDT","a":4122255954,"p":"63972.09000000","q":"0.00050000","f":6876815826,"l":6876815826,"T":1795011889808,"m":true,"M":true}"#;
const FUT_WS: &str = r#"{"e":"aggTrade","E":1795011889422,"a":3530974501,"s":"BTCUSDT","p":"63942.30","q":"0.001","nq":"0.001","f":8293135965,"l":8293135965,"T":1795011889272,"m":true,"st":1}"#;
const SPOT_REST: &str = r#"[{"a":4122255946,"p":"63972.10000000","q":"0.00011000","f":6876815816,"l":6876815817,"T":1795011884438,"m":false,"M":true},{"a":4122255947,"p":"63972.10000000","q":"0.00418000","f":6876815818,"l":6876815819,"T":1795011884567,"m":false,"M":true},{"a":4122255948,"p":"63972.10000000","q":"0.00050000","f":6876815820,"l":6876815820,"T":1795011886115,"m":false,"M":true}]"#;
const FUT_REST: &str = r#"[{"a":3530974495,"p":"63942.40","q":"0.008","nq":"0.008","f":8293135943,"l":8293135943,"T":1795011886146,"m":false},{"a":3530974496,"p":"63942.30","q":"0.084","nq":"0.084","f":8293135944,"l":8293135947,"T":1795011886652,"m":true},{"a":3530974497,"p":"63942.40","q":"0.016","nq":"0.016","f":8293135948,"l":8293135948,"T":1795011886893,"m":false}]"#;

// ------------------------------------------------------------------------------------------------ decimals, ticks

#[test]
fn decimal_exact() {
    let d = dec("63951.20");
    assert!(d.ok && d.mant == 639512 && d.exp == -1);
    let d = dec("63981.93000000");
    assert!(d.mant == 6398193 && d.exp == -2);
    let d = dec("0.00000100");
    assert!(d.mant == 1 && d.exp == -6);
    let d = dec("100");
    assert!(d.mant == 100 && d.exp == 0);
    let d = dec("-1.50");
    assert!(d.mant == -15 && d.exp == -1);
    assert!(dec("0.0").ok && dec("0.0").mant == 0);
    assert!(!dec("").ok && !dec("-").ok && !dec("abc").ok);
    assert!(!dec("99999999999999999999").ok);
    let (d, stop) = parse_decimal_prefix(b"1.2.3");
    assert!(d.mant == 12 && d.exp == -1 && stop == 3);
}

#[test]
fn decimal_to_f64_is_strtod() {
    let mut x: u64 = 7;
    let mut bad = 0;
    for _ in 0..2000 {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let (ip, fp) = ((x >> 20) % 2_000_000, (x >> 5) % 100_000_000);
        let s = format!("{ip}.{fp:08}");
        if dec(&s).to_f64() != s.parse::<f64>().unwrap() {
            bad += 1;
        }
    }
    assert_eq!(bad, 0);
}

#[test]
fn ticks_with_integers() {
    let t01 = scale("0.01000000");
    assert!(t01.valid());
    assert_eq!(t01.ticks_of(&dec("63972.09000000")), 6397209);
    assert_eq!(t01.ticks_of(&dec("63972.1")), 6397210);
    let t1 = scale("0.10");
    assert_eq!(t1.ticks_of(&dec("63951.20")), 639512);
    assert_eq!(t1.ticks_of(&dec("63951.25")), 639513);
    assert_eq!(t1.ticks_of(&dec("63951.24")), 639512);
    assert_eq!(t1.ticks_of(&dec("-0.05")), -1);
    assert_eq!(t1.ticks_of(&dec("100")), 1000);
    assert_eq!(scale("0.00000001").ticks_of(&dec("0.00001234")), 1234);
    let t5 = scale("5");
    assert_eq!(t5.ticks_of(&dec("1235")), 247);
    assert_eq!(t5.ticks_of(&dec("1237.5")), 248);
    assert_eq!(t01.price_of(6397209), 63972.09);
    assert_eq!(t1.price_of(639512), 63951.2);
    assert_eq!(t01.ticks_of_f64(63972.09), 6397209);
    assert!(!scale("0").valid());
    for (t, n, w) in [(7, 4, 4), (8, 4, 8), (-1, 4, -4), (-4, 4, -4), (-5, 4, -8), (5, 1, 5)] {
        assert_eq!(group_floor(t, n), w);
    }
}

// ------------------------------------------------------------------------------------------------ aggTrade reader

#[test]
fn agg_trade_messages() {
    let a = parse_agg_trade(SPOT_WS.as_bytes()).unwrap();
    assert_eq!((a.id, a.first_id, a.last_id, a.time_ms, a.event_ms), (4122255954, 6876815826, 6876815826, 1795011889808, 1795011889809));
    assert_eq!(scale("0.01").ticks_of(&a.price), 6397209);
    assert_eq!(a.qty.to_f64(), 0.0005);
    assert!(a.buyer_maker);
    let a = parse_agg_trade(FUT_WS.as_bytes()).unwrap();
    assert_eq!(a.id, 3530974501);
    assert_eq!(scale("0.10").ticks_of(&a.price), 639423);
    assert_eq!(a.qty.to_f64(), 0.001);
    for body in [SPOT_REST, FUT_REST] {
        let mut v = vec![];
        assert!(parse_agg_trades_page(body.as_bytes(), &mut v));
        let r: serde_json::Value = serde_json::from_str(body).unwrap();
        let r = r.as_array().unwrap();
        assert_eq!(v.len(), r.len());
        for (t, o) in v.iter().zip(r) {
            assert_eq!(t.id, o["a"].as_i64().unwrap());
            assert_eq!(t.first_id, o["f"].as_i64().unwrap());
            assert_eq!(t.last_id, o["l"].as_i64().unwrap());
            assert_eq!(t.time_ms, o["T"].as_i64().unwrap());
            assert_eq!(t.price.to_f64(), o["p"].as_str().unwrap().parse::<f64>().unwrap());
            assert_eq!(t.qty.to_f64(), o["q"].as_str().unwrap().parse::<f64>().unwrap());
            assert_eq!(t.buyer_maker, o["m"].as_bool().unwrap());
            assert_eq!(t.event_ms, 0);
        }
    }
    let mut v = vec![];
    assert!(parse_agg_trades_page(b" [ ] ", &mut v) && v.is_empty());
}

#[test]
fn agg_trade_refuses_unknown() {
    for bad in [
        r#"{"e":"depthUpdate","E":1,"s":"BTCUSDT","U":1,"u":2,"b":[],"a":[]}"#,
        r#"{"a":1,"p":"1","q":"1","T":1}"#,
        r#"{"a":1,"p":"1","q":"1","T":1,"m":true} x"#,
        r#"{"a":1,"p":"1\"0","q":"1","T":1,"m":true}"#,
        r#"{"a":1,"p":"1x","q":"1","T":1,"m":true}"#,
        r#"{"a":1.5,"p":"1","q":"1","T":1,"m":true}"#,
        r#"{"a":1,"p":"1","q":"1","T":1,"m":true,"x":[1]}"#,
        r#"{"a":1,"p":"1","q":"1","T":1,"m":maybe}"#,
        r#"{"a":1,"p":"1","q":"1","T":1,"m":true"#,
        "",
    ] {
        assert!(parse_agg_trade(bad.as_bytes()).is_none(), "{bad}");
    }
    assert!(parse_agg_trade(br#" {"a":1,"p":"1","q":"1","T":1,"m":false} "#).is_some());
    let mut v = vec![];
    assert!(!parse_agg_trades_page(br#"[{"a":1,"p":"1","q":"1","T":1,"m":false},{"a":2}]"#, &mut v));
    assert_eq!(v.len(), 1);
    assert!(!parse_agg_trades_page(br#"{"code":-1121,"msg":"Invalid symbol."}"#, &mut v));
}

// ------------------------------------------------------------------------------------------------ side

#[test]
fn side_rules() {
    let mut c = SideClassifier::default();
    assert_eq!(c.classify(100, Side::Sell, None), Side::Sell);
    assert_eq!(c.classify(101, Side::Buy, None), Side::Buy);
    assert_eq!(c.last_from(), SideFrom::Exact);
    assert!(!c.approximate());
    let mut c = SideClassifier::default();
    let want = [Side::Unknown, Side::Buy, Side::Buy, Side::Sell, Side::Sell, Side::Buy, Side::Buy];
    for (px, w) in [100, 101, 101, 100, 100, 102, 102].into_iter().zip(want) {
        assert_eq!(c.classify(px, Side::Unknown, None), w);
    }
    assert_eq!(c.last_from(), SideFrom::TickRule);
    assert!(c.approximate());
    let mut m = SideClassifier::default();
    m.classify(100, Side::Sell, None);
    assert_eq!(m.classify(100, Side::Unknown, None), Side::Sell);
    assert_eq!(m.classify(99, Side::Unknown, None), Side::Sell);
    assert_eq!(m.classify(99, Side::Unknown, None), Side::Sell);
    assert_eq!(m.classify(100, Side::Unknown, None), Side::Buy);
    let mut c = SideClassifier::default();
    let q = Quote { bid: 99, ask: 101 };
    assert_eq!(c.classify(101, Side::Unknown, Some(&q)), Side::Buy);
    assert_eq!(c.classify(102, Side::Unknown, Some(&q)), Side::Buy);
    assert_eq!(c.classify(99, Side::Unknown, Some(&q)), Side::Sell);
    assert_eq!(c.classify(98, Side::Unknown, Some(&q)), Side::Sell);
    assert_eq!(c.last_from(), SideFrom::Quote);
    assert_eq!(c.classify(100, Side::Unknown, Some(&q)), Side::Buy);
    assert_eq!(c.last_from(), SideFrom::TickRule);
    let w = Quote { bid: 99, ask: 102 };
    assert_eq!(c.classify(101, Side::Unknown, Some(&w)), Side::Buy);
    assert_eq!(c.classify(100, Side::Unknown, Some(&w)), Side::Sell);
    let crossed = Quote { bid: 101, ask: 101 };
    assert_eq!(c.classify(101, Side::Unknown, Some(&crossed)), Side::Buy);
    assert_eq!(c.last_from(), SideFrom::TickRule);
}

// ------------------------------------------------------------------------------------------------ tape

#[test]
fn tape_live_gaps_duplicates() {
    let mut tp = TradeTape::new(10);
    for i in 1..=5 {
        assert!(tp.append(&tr(i, 0)));
    }
    assert!(tp.append(&tr(8, 0)));
    assert_eq!(gaps(&tp), vec![(6, 7)]);
    assert_eq!(tp.missing(), 2);
    assert!(!tp.append(&tr(7, 0)));
    assert!(!tp.append(&tr(8, 0)));
    let g = tp.generation();
    assert_eq!(tp.merge(&[tr(6, 0), tr(7, 0)], usize::MAX), 2);
    assert_eq!(ids(&tp), vec![1, 2, 3, 4, 5, 6, 7, 8]);
    assert!(tp.gaps().is_empty());
    assert_ne!(tp.generation(), g);
}

#[test]
fn tape_history_budget() {
    let mut tp = TradeTape::new(20);
    for i in 10..=12 {
        tp.append(&tr(i, 0));
    }
    let page: Vec<Trade> = (5..=9).map(|i| tr(i, 0)).collect();
    assert_eq!(tp.merge(&page, 3), 3);
    assert_eq!(ids(&tp), vec![7, 8, 9, 10, 11, 12]);
    assert_eq!(tp.merge(&[tr(1, 0), tr(2, 0)], usize::MAX), 2);
    assert_eq!(ids(&tp), vec![1, 2, 7, 8, 9, 10, 11, 12]);
    assert_eq!(gaps(&tp), vec![(3, 6)]);
    let mix: Vec<Trade> = [0, 3, 4, 5, 6, 13].iter().map(|&i| tr(i, if i == 0 { 1 } else { 0 })).collect();
    assert_eq!(tp.merge(&mix, usize::MAX), 6);
    assert_eq!(ids(&tp), (0..=13).collect::<Vec<_>>());
    assert!(tp.gaps().is_empty());
}

#[test]
fn tape_gap_filling() {
    let mut tp = TradeTape::new(20);
    for i in [1, 2, 5, 6, 9, 10] {
        tp.append(&tr(i, 0));
    }
    assert_eq!(gaps(&tp), vec![(3, 4), (7, 8)]);
    tp.merge(&[tr(4, 0)], usize::MAX);
    assert_eq!(gaps(&tp), vec![(3, 3), (7, 8)]);
    assert_eq!(tp.merge(&[tr(3, 0), tr(3, 0), tr(7, 0), tr(8, 0), tr(9, 0)], usize::MAX), 3);
    assert_eq!(ids(&tp), (1..=10).collect::<Vec<_>>());
    assert!(tp.gaps().is_empty());
    let mut sp = TradeTape::new(20);
    sp.append(&tr(1, 0));
    sp.append(&tr(10, 0));
    sp.merge(&[tr(5, 0)], usize::MAX);
    assert_eq!(gaps(&sp), vec![(2, 4), (6, 9)]);
    assert!(sp.forget_gap(2));
    assert_eq!(gaps(&sp), vec![(6, 9)]);
}

#[test]
fn tape_full_drops_oldest() {
    let mut tp = TradeTape::new(4);
    for i in [1, 2, 5, 6] {
        tp.append(&tr(i, 0));
    }
    assert_eq!(gaps(&tp), vec![(3, 4)]);
    tp.append(&tr(7, 0));
    assert_eq!(ids(&tp), vec![2, 5, 6, 7]);
    tp.append(&tr(8, 0));
    assert_eq!(ids(&tp), vec![5, 6, 7, 8]);
    assert!(tp.gaps().is_empty());
    assert_eq!(tp.dropped(), 2);
    assert_eq!(tp.merge(&[tr(4, 0)], usize::MAX), 0);
    let mut f = TradeTape::new(5);
    for i in [1, 2, 4, 5, 6] {
        f.append(&tr(i, 0));
    }
    assert_eq!(f.merge(&[tr(3, 0)], usize::MAX), 1);
    assert_eq!(ids(&f), vec![2, 3, 4, 5, 6]);
    let mut e = TradeTape::new(10);
    let page: Vec<Trade> = (1..=5).map(|i| tr(i, 0)).collect();
    assert_eq!(e.merge(&page, 2), 2);
    assert_eq!(ids(&e), vec![4, 5]);
}

#[test]
fn tape_lower_bounds() {
    let mut tp = TradeTape::new(10);
    for i in [3, 4, 7, 9] {
        tp.append(&tr(i, i * 100));
    }
    assert_eq!([0, 4, 5, 10].map(|i| tp.lower_bound(i)), [0, 1, 2, 4]);
    assert_eq!(tp.lower_bound_time(700), 2);
    assert_eq!(tp.lower_bound_time(701), 3);
}

#[test]
fn tape_random_order_ends_complete() {
    let mut x: u32 = 11;
    let mut rnd = move || {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        x
    };
    for _ in 0..200 {
        let n = 50 + (rnd() % 300) as i64;
        let mut tp = TradeTape::new(n as usize + 10);
        let all: Vec<i64> = (1..=n).collect();
        let mut missing = vec![];
        for &id in &all {
            if id != n && rnd() % 3 == 0 {
                missing.push(id);
            } else {
                tp.append(&tr(id, 0));
            }
        }
        for i in (1..missing.len()).rev() {
            missing.swap(i, rnd() as usize % (i + 1));
        }
        while !missing.is_empty() {
            let k = missing.len().min(1 + (rnd() % 8) as usize);
            let mut part: Vec<i64> = missing.split_off(missing.len() - k);
            part.sort();
            let mut page: Vec<Trade> = part.iter().map(|&i| tr(i, 0)).collect();
            if rnd() % 4 == 0 {
                page.push(tr(part[0], 0));
            }
            page.sort_by_key(|t| t.id);
            tp.merge(&page, usize::MAX);
        }
        assert_eq!(ids(&tp), all);
        assert!(tp.gaps().is_empty());
    }
}

// ------------------------------------------------------------------------------------------------ Big Trades

const B: Side = Side::Buy;
const S: Side = Side::Sell;
fn t(id: i64, ms: i64, ticks: i64, side: Side, qty: f64) -> Trade {
    Trade { id, time_ms: ms, ticks, side, qty, from: SideFrom::Exact }
}
fn aggregate(trades: &[Trade], p: AggregatorParams) -> Vec<AggregatedTrade> {
    let mut a = Aggregator::new(p);
    let mut out: Vec<AggregatedTrade> = trades.iter().filter_map(|x| a.add(x)).collect();
    out.extend(a.flush(i64::MAX));
    out
}
fn agg(ms: i64, volume: f64) -> AggregatedTrade {
    AggregatedTrade { start_ms: ms, end_ms: ms, side: B, volume, vwap_ticks: 1000.0, min_ticks: 1000, max_ticks: 1000, executions: 1, ..Default::default() }
}

#[test]
fn bigtrades_aggregation() {
    let d = AggregatorParams::default();
    let v = aggregate(&[t(1, 0, 100, B, 1.0), t(2, 10, 100, B, 2.0), t(3, 40, 100, B, 3.0)], d);
    assert_eq!(v.len(), 1);
    assert_eq!((v[0].volume, v[0].executions, v[0].start_ms, v[0].end_ms, v[0].first_id, v[0].last_id), (6.0, 3, 0, 40, 1, 3));
    assert!(!v[0].approximate);
    assert_eq!(aggregate(&[t(1, 0, 100, B, 1.0), t(2, 5, 100, S, 1.0), t(3, 6, 100, B, 1.0)], d).len(), 3);
    assert_eq!(aggregate(&[t(1, 0, 100, B, 1.0), t(2, 5, 101, B, 1.0)], d).len(), 2);
    let v = aggregate(&[t(1, 0, 100, B, 1.0), t(2, 30, 100, B, 1.0), t(3, 60, 100, B, 1.0)], d);
    assert_eq!((v.len(), v[0].volume, v[1].start_ms), (2, 2.0, 60));
    assert_eq!(aggregate(&[t(1, 0, 100, B, 1.0), t(2, 50, 100, B, 1.0)], d).len(), 1);
    let z = AggregatorParams { window_ms: 0, sweep: false };
    let v = aggregate(&[t(1, 7, 100, B, 1.0), t(2, 7, 100, B, 1.0), t(3, 8, 100, B, 1.0)], z);
    assert_eq!((v.len(), v[0].volume, v[1].volume), (2, 2.0, 1.0));
    let sw = AggregatorParams { sweep: true, ..d };
    let v = aggregate(&[t(1, 0, 100, B, 1.0), t(2, 1, 101, B, 1.0), t(3, 2, 104, B, 2.0)], sw);
    assert_eq!((v.len(), v[0].vwap_ticks, v[0].min_ticks, v[0].max_ticks, v[0].volume), (1, 102.25, 100, 104, 4.0));
    assert_eq!(aggregate(&[t(1, 0, 101, B, 1.0), t(2, 1, 100, B, 1.0)], sw).len(), 2);
    let v = aggregate(&[t(1, 0, 100, S, 1.0), t(2, 1, 99, S, 1.0), t(3, 2, 97, S, 1.0)], sw);
    assert_eq!((v.len(), v[0].min_ticks), (1, 97));
    assert_eq!(aggregate(&[t(1, 0, 100, S, 1.0), t(2, 1, 96, S, 3.0)], sw)[0].vwap_ticks, 97.0);
    assert_eq!(aggregate(&[t(1, 0, 100, S, 1.0), t(2, 1, 101, S, 1.0)], sw).len(), 2);
    assert_eq!(aggregate(&[t(1, 0, 100, S, 1.0), t(2, 1, 99, S, 1.0)], d).len(), 2);
    // flush only once the window has passed
    let mut a = Aggregator::new(d);
    assert!(a.add(&t(1, 1000, 100, B, 1.0)).is_none());
    assert!(a.flush(1050).is_none());
    assert_eq!(a.flush(1051).unwrap().volume, 1.0);
    assert!(!a.has_open() && a.flush(5000).is_none());
    let mut zz = Aggregator::new(z);
    zz.add(&t(1, 1000, 100, B, 1.0));
    assert!(zz.flush(1000).is_none());
    assert!(zz.flush(1001).is_some());
    // tick-rule sides are approximate
    let mut cls = SideClassifier::default();
    let trades: Vec<Trade> = [100, 101, 101, 101]
        .iter()
        .enumerate()
        .map(|(i, &px)| {
            let mut x = t(i as i64 + 1, i as i64, px, Side::Unknown, 1.0);
            x.side = cls.classify(x.ticks, Side::Unknown, None);
            x.from = cls.last_from();
            x
        })
        .collect();
    let v = aggregate(&trades, d);
    assert_eq!((v.len(), v[0].side, v[1].side, v[1].volume, v[1].approximate), (2, Side::Unknown, B, 3.0, true));
}

#[test]
fn bigtrades_percentile() {
    let mut r = RollingPercentile::default();
    for v in (1..=100).rev() {
        r.add(0, v as f64);
    }
    assert_eq!(r.len(), 100);
    assert!((r.quantile(99.0) - 99.01).abs() < 1e-12);
    assert!((r.quantile(50.0) - 50.5).abs() < 1e-12);
    assert_eq!(r.quantile(0.0), 1.0);
    assert_eq!(r.quantile(100.0), 100.0);
    let mut one = RollingPercentile::default();
    one.add(0, 7.0);
    assert_eq!(one.quantile(99.0), 7.0);
    assert!(RollingPercentile::default().quantile(50.0).is_nan());
    // the sliding window equals a full sort (20 000 random operations, many duplicates)
    let mut x: u32 = 4;
    let mut rnd = move || {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        x
    };
    let mut r = RollingPercentile::default();
    let mut refv: std::collections::VecDeque<(i64, f64)> = Default::default();
    let mut tm = 0i64;
    for i in 0..20000 {
        tm += (rnd() % 100) as i64;
        let v = (rnd() % 1000) as f64 / 8.0;
        r.add(tm, v);
        refv.push_back((tm, v));
        let cut = tm - 30000;
        r.expire_before(cut);
        while refv.front().map(|f| f.0 < cut).unwrap_or(false) {
            refv.pop_front();
        }
        if i % 37 == 0 {
            let mut s: Vec<f64> = refv.iter().map(|x| x.1).collect();
            s.sort_by(|a, b| a.partial_cmp(b).unwrap());
            for p in [0.0, 50.0, 90.0, 99.0, 99.9, 100.0] {
                let rank = p / 100.0 * (s.len() - 1) as f64;
                let lo = rank.floor() as usize;
                let want = if lo + 1 < s.len() { s[lo] + (s[lo + 1] - s[lo]) * (rank - lo as f64) } else { s[lo] };
                assert!((r.quantile(p) - want).abs() <= 1e-9);
            }
            assert_eq!(r.len(), s.len());
            assert!(r.blocks() * 2 * RollingPercentile::BLOCK >= r.len());
        }
    }
}

#[test]
fn bigtrades_volatility() {
    let run = |lo: i64, hi: i64, last: i64| {
        let mut a = MinuteAtr::default();
        let mut m = 0;
        while m < 134 {
            a.add(m * 60000 + 5, 1000, 1010, 1005);
            m += 1;
        }
        while m < 148 {
            a.add(m * 60000 + 5, lo, hi, last);
            m += 1;
        }
        a.add(m * 60000 + 5, 1005, 1005, 1005);
        a
    };
    let wild = run(1000, 1100, 1050);
    assert_eq!(wild.closed_minutes(), 120);
    assert_eq!(wild.short_atr(), 100.0);
    assert!((wild.long_atr() - 20.5).abs() < 1e-12);
    assert_eq!(wild.factor(), 2.0);
    let quiet = run(1004, 1005, 1005);
    assert!((quiet.long_atr() - 8.95).abs() < 1e-12);
    assert_eq!(quiet.factor(), 0.5);
    let mid = run(1000, 1015, 1005);
    assert!((mid.factor() - 15.0 / (1270.0 / 120.0)).abs() < 1e-12);
    let mut young = MinuteAtr::default();
    for m in 0..=100 {
        young.add(m * 60000, 1000, 1000 + m, 1000);
    }
    assert_eq!(young.factor(), 1.0);
}

#[test]
fn bigtrades_thresholds() {
    let manual = DetectorParams { mode: Mode::Manual, min_volume: 5.0, ..Default::default() };
    let mut d = Detector::new(manual);
    assert!(!d.judge(&agg(0, 4.9)).big);
    assert!(d.judge(&agg(0, 5.0)).big);
    assert!(d.judge(&agg(0, 1000.0)).big);
    let mut tr = Detector::new(DetectorParams { max_volume: 50.0, ..manual });
    assert!(tr.judge(&agg(0, 50.0)).big);
    assert!(!tr.judge(&agg(0, 50.5)).big);
    assert_eq!(tr.judge(&agg(0, 7.0)).threshold, 5.0);
    let mut z = Detector::new(DetectorParams { min_volume: 0.0, max_volume: 50.0, ..manual });
    assert!(!z.judge(&agg(0, 1000.0)).big);
    // auto: the 99th percentile of the window, judged without the order itself
    let p = DetectorParams { min_samples: 100, volatility: false, ..Default::default() };
    let mut d = Detector::new(p);
    for v in 1..=100 {
        d.judge(&agg(v, v as f64));
    }
    let v99 = d.judge(&agg(200, 99.0));
    assert!(v99.warm && (v99.threshold - 99.01).abs() < 1e-12 && !v99.big);
    let v100 = d.judge(&agg(201, 100.0));
    assert!((v100.threshold - 99.0).abs() < 1e-12 && v100.big);
    let mut lots = Detector::new(DetectorParams { min_samples: 10, ..p });
    for i in 0..200 {
        lots.judge(&agg(i, if i % 4 != 0 { 0.1 } else { 0.5 }));
    }
    let at_p = lots.judge(&agg(300, 0.5));
    assert!(at_p.threshold == 0.5 && !at_p.big);
    assert!(lots.judge(&agg(301, 0.51)).big);
    let mut e = Detector::new(DetectorParams { min_samples: 99, ..p });
    for v in 1..=99 {
        e.judge(&agg(v, v as f64));
    }
    let huge = e.judge(&agg(100, 1000.0));
    assert!((huge.threshold - 98.02).abs() < 1e-12 && huge.big);
    let after = e.judge(&agg(101, 99.0));
    assert!((after.threshold - (99.0 + 0.01 * 901.0)).abs() < 1e-9 && !after.big);
    // warm-up: the fallback minimum (0 = nothing)
    let mut none = Detector::new(DetectorParams { min_samples: 100, ..Default::default() });
    for i in 0..99 {
        let v = none.judge(&agg(i, 1e9));
        assert!(!v.big && !v.warm && v.threshold.is_nan());
    }
    assert!(!none.judge(&agg(99, 1e9)).warm);
    assert!(none.judge(&agg(100, 1e9)).warm);
    let mut fb = Detector::new(DetectorParams { min_samples: 100, min_volume: 5.0, ..Default::default() });
    assert!(fb.judge(&agg(0, 5.0)).big);
    assert!(!fb.judge(&agg(1, 4.0)).big);
    assert_eq!(fb.judge(&agg(2, 4.0)).threshold, 5.0);
    // old sizes leave the window after 30 minutes
    let mut w = Detector::new(DetectorParams { min_samples: 3, volatility: false, ..Default::default() });
    for i in 0..3 {
        w.judge(&agg(1000 + i, 10.0));
    }
    assert!(w.current(2000).warm && w.current(2000).threshold == 10.0);
    let later = w.judge(&agg(1002 + 30 * 60 * 1000 + 1, 1.0));
    assert!(!later.warm && !later.big);
}

#[test]
fn bigtrades_bubbles_and_alerts() {
    assert_eq!(bubble_diameter(10.0, 10.0, 8.0, 40.0), 8.0);
    assert_eq!(bubble_diameter(40.0, 10.0, 8.0, 40.0), 16.0);
    assert_eq!(bubble_diameter(90.0, 10.0, 8.0, 40.0), 24.0);
    assert_eq!(bubble_diameter(1e6, 10.0, 8.0, 40.0), 40.0);
    assert_eq!(bubble_diameter(1.0, 10.0, 8.0, 40.0), 8.0);
    assert_eq!(bubble_diameter(5.0, 0.0, 8.0, 40.0), 8.0);
    assert_eq!(bubble_opacity(8.0, 8.0, 40.0, 0.35), 0.35);
    assert_eq!(bubble_opacity(40.0, 8.0, 40.0, 0.35), 1.0);
    assert!((bubble_opacity(24.0, 8.0, 40.0, 0.35) - (0.35 + 0.65 * 0.5)).abs() < 1e-12);
    assert_eq!(bubble_opacity(20.0, 20.0, 20.0, 0.3), 1.0);
    assert!(!big_trade_alert(2.9, 1.0, 3.0));
    assert!(big_trade_alert(3.0, 1.0, 3.0));
    assert!(big_trade_alert(1.0, 1.0, 0.5));
    assert!(!big_trade_alert(0.9, 1.0, 0.5));
    assert!(!big_trade_alert(100.0, 0.0, 3.0));
    assert!(!big_trade_alert(100.0, f64::NAN, 3.0));
}

// ------------------------------------------------------------------------------------------------ footprint

fn ft(id: i64, ticks: i64, side: Side, qty: f64, ms: i64) -> Trade {
    Trade { id, time_ms: ms, ticks, qty, side, from: SideFrom::Exact }
}
fn main_candle() -> Vec<Trade> {
    [(1, 102, B, 4.0), (2, 102, S, 3.0), (3, 101, S, 4.0), (4, 101, B, 2.0), (5, 100, S, 12.0), (6, 100, B, 1.0), (7, 103, B, 12.0), (8, 103, S, 2.0), (9, 105, B, 4.0), (10, 105, S, 1.0), (11, 102, B, 5.0), (12, 104, S, 1.0), (13, 104, B, 9.0)]
        .iter()
        .map(|&(i, px, s, q)| ft(i, px, s, q, 1000))
        .collect()
}
fn book(trades: &[Trade]) -> FootprintBook {
    let mut b = FootprintBook::new(FootprintBook::fixed_buckets(60000));
    for x in trades {
        b.add(x);
    }
    b
}
fn view(c: &FootprintCandle, p: FootprintParams) -> FootprintView {
    let mut v = FootprintView::default();
    analyze(c, &p, &mut v);
    v
}
fn cells(v: &FootprintView) -> Vec<(f64, f64)> {
    v.rows.iter().map(|r| (r.bid, r.ask)).collect()
}
fn flagged(v: &FootprintView, f: u8) -> Vec<i64> {
    v.rows.iter().filter(|r| r.flags & f != 0).map(|r| r.ticks).collect()
}

#[test]
fn footprint_levels_delta_poc_imbalances() {
    let b = book(&main_candle());
    assert_eq!(b.candles().len(), 1);
    let c = &b.candles()[0];
    assert_eq!((c.start_ms, c.trades, c.bid_volume, c.ask_volume, c.volume(), c.delta()), (0, 13, 23.0, 37.0, 60.0, 14.0));
    assert_eq!((c.open, c.close, c.high, c.low, c.open_id, c.close_id), (102, 104, 105, 100, 1, 13));
    let d = FootprintParams::default();
    let v = view(c, d);
    assert_eq!(cells(&v), vec![(12.0, 1.0), (4.0, 2.0), (3.0, 9.0), (2.0, 12.0), (1.0, 9.0), (1.0, 4.0)]);
    assert_eq!(v.rows.iter().map(|r| r.delta()).collect::<Vec<_>>(), vec![-11.0, -2.0, 6.0, 10.0, 8.0, 3.0]);
    assert_eq!((v.poc, v.rows[3].ticks, v.max_row_volume, v.max_abs_row_delta, v.volume, v.delta), (3, 103, 14.0, 11.0, 60.0, 14.0));
    assert_eq!(flagged(&v, POC), vec![103]);
    assert_eq!(flagged(&v, BUY_IMBALANCE), vec![103, 104, 105]);
    assert_eq!(flagged(&v, SELL_IMBALANCE), vec![100]);
    let w = view(c, FootprintParams { ratio: 0.0, ..d });
    assert_eq!(flagged(&w, BUY_IMBALANCE), vec![101, 102, 103, 104, 105]);
    assert_eq!(flagged(&w, SELL_IMBALANCE), vec![100, 101, 102, 103, 104]);
    let mut rev = main_candle();
    rev.reverse();
    let r = book(&rev);
    assert_eq!((r.candles()[0].open, r.candles()[0].close), (102, 104));
    // stacks
    assert_eq!(v.stacks.len(), 1);
    assert_eq!((v.stacks[0].side, v.rows[v.stacks[0].from_row as usize].ticks, v.rows[v.stacks[0].to_row as usize].ticks), (B, 103, 105));
    assert!(view(c, FootprintParams { stack_min: 4, ..d }).stacks.is_empty());
    assert!(view(c, FootprintParams { min_volume: 5.0, ..d }).stacks.is_empty());
    let s2 = view(c, FootprintParams { min_volume: 5.0, stack_min: 2, ..d });
    assert_eq!((s2.rows[s2.stacks[0].from_row as usize].ticks, s2.rows[s2.stacks[0].to_row as usize].ticks), (103, 104));
    // grouping 2 and 4
    let g2 = view(c, FootprintParams { group_ticks: 2, ..d });
    assert_eq!(cells(&g2), vec![(16.0, 3.0), (5.0, 21.0), (2.0, 13.0)]);
    assert_eq!((g2.rows[1].ticks, g2.poc), (102, 1));
    assert!(flagged(&g2, BUY_IMBALANCE).is_empty() && flagged(&g2, SELL_IMBALANCE).is_empty());
    let g4 = view(c, FootprintParams { group_ticks: 4, ..d });
    assert_eq!(cells(&g4), vec![(21.0, 24.0), (2.0, 13.0)]);
    assert_eq!((g4.rows[1].ticks, g4.poc), (104, 0));
    let odd = book(&[ft(1, 101, B, 1.0, 1000), ft(2, 102, S, 2.0, 1000), ft(3, 103, B, 3.0, 1000)]);
    let o = view(&odd.candles()[0], FootprintParams { group_ticks: 2, ..d });
    assert_eq!(cells(&o), vec![(0.0, 1.0), (2.0, 3.0)]);
    assert_eq!((o.rows[0].ticks, o.rows[1].ticks), (100, 102));
}

#[test]
fn footprint_edges_ratio_ties_ticks_buckets() {
    let d = FootprintParams::default();
    let b = book(&[ft(1, 100, S, 5.0, 1000), ft(2, 102, B, 1.0, 1000)]);
    let v = view(&b.candles()[0], d);
    assert_eq!(cells(&v), vec![(5.0, 0.0), (0.0, 0.0), (0.0, 1.0)]);
    assert_eq!((flagged(&v, BUY_IMBALANCE), flagged(&v, SELL_IMBALANCE)), (vec![102], vec![100]));
    let m = view(&b.candles()[0], FootprintParams { min_volume: 2.0, ..d });
    assert!(flagged(&m, BUY_IMBALANCE).is_empty());
    let eq = view(&book(&[ft(1, 100, S, 3.0, 1000), ft(2, 101, B, 9.0, 1000)]).candles()[0], d);
    assert_eq!(flagged(&eq, BUY_IMBALANCE), vec![101]);
    let below = view(&book(&[ft(1, 100, S, 3.0, 1000), ft(2, 101, B, 8.5, 1000)]).candles()[0], d);
    assert!(flagged(&below, BUY_IMBALANCE).is_empty());
    let tie = view(&book(&[ft(1, 100, B, 2.0, 1000), ft(2, 101, S, 5.0, 1000), ft(3, 102, B, 5.0, 1000)]).candles()[0], d);
    assert_eq!(tie.poc, 1);
    // prices rounded to the tick before aggregation (tick 0.5)
    let sc = scale("0.5");
    let mut b = FootprintBook::new(FootprintBook::fixed_buckets(60000));
    for (i, px) in ["100.2", "100.0", "100.3", "100.25", "100.74", "100.76"].iter().enumerate() {
        b.add(&ft(i as i64 + 1, sc.ticks_of(&dec(px)), B, 1.0, 1000));
    }
    let v = view(&b.candles()[0], d);
    assert_eq!(cells(&v), vec![(0.0, 2.0), (0.0, 3.0), (0.0, 1.0)]);
    assert_eq!(v.rows[0].ticks, 200);
    assert_eq!(sc.price_of(v.rows[1].ticks), 100.5);
    // bars, history in front, partial first bar
    let mut b = FootprintBook::new(FootprintBook::fixed_buckets(60000));
    for x in [ft(10, 100, B, 1.0, 120000), ft(11, 101, B, 1.0, 179999), ft(12, 102, S, 1.0, 180000), ft(5, 99, S, 2.0, 60500), ft(3, 98, S, 1.0, 59999)] {
        b.add(&x);
    }
    assert_eq!(b.candles().iter().map(|c| c.start_ms).collect::<Vec<_>>(), vec![0, 60000, 120000, 180000]);
    assert_eq!(b.find(120000).unwrap().trades, 2);
    assert!(b.find(240000).is_none());
    b.set_covered_from(59999);
    assert!(b.partial(b.find(0).unwrap()) && !b.partial(b.find(60000).unwrap()));
    let bucket = FootprintBook::fixed_buckets(60000);
    assert_eq!((bucket(-1), bucket(-60000), bucket(59999)), (-60000, -60000, 0));
}

// ------------------------------------------------------------------------------------------------ markets, settings

#[test]
fn flow_markets_and_settings() {
    let m = FlowMarket::from_chart_symbol("binance:btcusdt.p").unwrap();
    assert_eq!((m.venue, m.symbol.as_str(), m.key(), m.chart_symbol()), (Venue::BinanceUsdm, "BTCUSDT", "binance-usdm:BTCUSDT".to_string(), "BINANCE:BTCUSDT.P".to_string()));
    assert_eq!(FlowMarket::from_chart_symbol("ETHUSDT").unwrap().key(), "binance-spot:ETHUSDT");
    assert!(FlowMarket::from_chart_symbol("COINBASE:BTC-USD").is_none());
    assert!(FlowMarket::from_chart_symbol("BINANCE:B").is_none());
    assert_eq!(trade_socket_urls(&m), vec!["wss://fstream.binance.com/market/ws/btcusdt@aggTrade"]);
    assert_eq!(agg_trades_path(&m, 5, 5000), "/aggTrades?symbol=BTCUSDT&limit=1000&fromId=5");
    let p = footprint_params(&json!({}), None);
    assert_eq!((p.group_ticks, p.ratio, p.min_volume, p.stack_min), (1, 3.0, 0.0, 3));
    let p = footprint_params(&json!({"rows": "4.7", "ratio": 500, "minVolume": -3, "stack": 1}), Some(16));
    assert_eq!((p.group_ticks, p.ratio, p.min_volume, p.stack_min), (4, 100.0, 0.0, 2));
    assert_eq!(footprint_params(&json!({"rows": 0}), Some(16)).group_ticks, 16);
}
