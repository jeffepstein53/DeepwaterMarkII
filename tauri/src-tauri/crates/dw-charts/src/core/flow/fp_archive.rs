//! The footprint history of Data › Technical data (technical-data.sqlite's fp_days, built from Binance's daily
//! archives) as chart footprint candles: the minutes of a bar merged level by level (levels of one basis point: price
//! g^k … g^(k+1), g = 1.0001), each level placed at the tick nearest its middle price. Port of the parts of the Qt app's
//! src/technicaldata/FootprintArchive (merge, tickCandle) that the Charts tab's FootprintFeed uses; dw-data keeps the
//! store, dw-charts reads it through the RPC technicaldata.footprint (no crate dependency: dw-data depends on dw-charts).
use super::footprint::{FootprintCandle, FootprintCell};
use super::ticks::TickScale;

pub const GROWTH: f64 = 1.0001;
fn ln_g() -> f64 { GROWTH.ln() }
/// the level's middle price
pub fn level_mid(k: i32) -> f64 { ((k as f64 + 0.5) * ln_g()).exp() }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Minute {
    /// open time, Unix seconds UTC
    pub t: i64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    /// aggressive buy (ask) / sell (bid) volume, base asset
    pub buy: f64,
    pub sell: f64,
    pub trades: u32,
    pub first_id: i64,
    pub last_id: i64,
    /// level of bid[0] / ask[0]
    pub base: i32,
    /// dense, ascending price
    pub bid: Vec<f32>,
    pub ask: Vec<f32>,
}
impl Minute {
    /// One minute of technicaldata.footprint's answer.
    pub fn from_json(v: &serde_json::Value) -> Option<Minute> {
        let f = |k: &str| v[k].as_f64().unwrap_or(0.0);
        let arr = |k: &str| v[k].as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect::<Vec<f32>>()).unwrap_or_default();
        let (bid, ask) = (arr("bid"), arr("ask"));
        if bid.len() != ask.len() {
            return None;
        }
        Some(Minute {
            t: v["t"].as_i64()?, open: f("open"), high: f("high"), low: f("low"), close: f("close"), buy: f("buy"), sell: f("sell"),
            trades: v["trades"].as_u64().unwrap_or(0) as u32, first_id: v["firstId"].as_i64().unwrap_or(0), last_id: v["lastId"].as_i64().unwrap_or(0),
            base: v["base"].as_i64().unwrap_or(0) as i32, bid, ask,
        })
    }
}

/// b added into a (FootprintArchive's merge): open / first id from the earlier one, close / last id from the later one.
pub fn merge(a: &mut Minute, b: &Minute) {
    if b.trades == 0 && b.bid.is_empty() {
        return;
    }
    if a.trades == 0 && a.bid.is_empty() {
        *a = b.clone();
        return;
    }
    if b.t >= a.t {
        a.close = b.close;
        a.last_id = a.last_id.max(b.last_id);
    } else {
        a.open = b.open;
        a.first_id = a.first_id.min(b.first_id);
        a.t = b.t;
    }
    a.high = a.high.max(b.high);
    a.low = a.low.min(b.low);
    a.buy += b.buy;
    a.sell += b.sell;
    a.trades += b.trades;
    if b.bid.is_empty() {
        return;
    }
    let a_hi = a.base + a.bid.len() as i32 - 1;
    let b_hi = b.base + b.bid.len() as i32 - 1;
    let (lo, hi) = if a.bid.is_empty() { (b.base, b_hi) } else { (a.base.min(b.base), a_hi.max(b_hi)) };
    if a.bid.is_empty() || lo != a.base || hi != a_hi {
        let n = (hi - lo + 1) as usize;
        let (mut gb, mut ga) = (vec![0f32; n], vec![0f32; n]);
        for i in 0..a.bid.len() {
            gb[(a.base - lo) as usize + i] = a.bid[i];
            ga[(a.base - lo) as usize + i] = a.ask[i];
        }
        a.bid = gb;
        a.ask = ga;
        a.base = lo;
    }
    for i in 0..b.bid.len() {
        let k = (b.base - a.base) as usize + i;
        a.bid[k] += b.bid[i];
        a.ask[k] += b.ask[i];
    }
}

/// A merged bar on a market's own tick grid: each level at the tick nearest its middle price (inside the bar's range),
/// levels landing on the same tick added up.
pub fn tick_candle(m: &Minute, ticks: &TickScale, start_ms: i64) -> FootprintCandle {
    let mut c = FootprintCandle {
        start_ms,
        open: ticks.ticks_of_f64(m.open),
        high: ticks.ticks_of_f64(m.high),
        low: ticks.ticks_of_f64(m.low),
        close: ticks.ticks_of_f64(m.close),
        open_id: m.first_id,
        close_id: m.last_id,
        bid_volume: m.sell,
        ask_volume: m.buy,
        trades: m.trades as i64,
        ..Default::default()
    };
    for i in 0..m.bid.len() {
        let (b, a) = (m.bid[i], m.ask[i]);
        if !(b > 0.0 || a > 0.0) {
            continue;
        }
        let t = ticks.ticks_of_f64(level_mid(m.base + i as i32)).clamp(c.low, c.low.max(c.high));
        match c.cells.last_mut() {
            Some(last) if last.ticks == t => {
                last.bid += b as f64;
                last.ask += a as f64;
            }
            _ => c.cells.push(FootprintCell { ticks: t, bid: b as f64, ask: a as f64 }),
        }
    }
    c
}

/// Ticks of one level at that price: rows of stored bars are never finer (FootprintFeed::archiveMinGroup).
pub fn min_group(price: f64, tick: f64) -> i64 {
    if !(price > 0.0) || !(tick > 0.0) {
        return 0;
    }
    (price * (GROWTH - 1.0) / tick).ceil() as i64
}
/// The smallest 1-2-5 × 10^k grouping at least `lv` ticks (FootprintLayer: stored bars' rows never finer than a level).
pub fn group_125_at_least(lv: i64) -> i64 {
    let mut m = 1i64;
    loop {
        if m >= lv {
            return m;
        }
        if 2 * m >= lv {
            return 2 * m;
        }
        if 5 * m >= lv {
            return 5 * m;
        }
        if m > 1_000_000_000_000 {
            return m;
        }
        m *= 10;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::flow::ticks::Decimal;

    fn minute(t: i64, base: i32, bid: &[f32], ask: &[f32], o: f64, h: f64, l: f64, c: f64) -> Minute {
        Minute { t, open: o, high: h, low: l, close: c, buy: ask.iter().map(|x| *x as f64).sum(), sell: bid.iter().map(|x| *x as f64).sum(),
            trades: 3, first_id: t, last_id: t + 2, base, bid: bid.to_vec(), ask: ask.to_vec() }
    }

    #[test]
    fn merge_grows_the_levels_and_keeps_open_close() {
        let mut a = minute(120, 10, &[1.0, 2.0], &[0.5, 0.0], 100.0, 101.0, 99.0, 100.5);
        let b = minute(60, 9, &[1.0, 1.0, 1.0, 1.0], &[0.0, 1.0, 0.0, 2.0], 98.0, 100.0, 97.0, 99.5);
        merge(&mut a, &b);
        assert_eq!(a.t, 60);
        assert_eq!(a.open, 98.0);
        assert_eq!(a.close, 100.5);
        assert_eq!(a.high, 101.0);
        assert_eq!(a.low, 97.0);
        assert_eq!(a.base, 9);
        assert_eq!(a.bid, vec![1.0, 2.0, 3.0, 1.0]);
        assert_eq!(a.ask, vec![0.0, 1.5, 0.0, 2.0]);
        assert_eq!(a.trades, 6);
        assert_eq!(a.first_id, 60);
        assert_eq!(a.last_id, 122);
        let mut e = Minute::default();
        merge(&mut e, &b);
        assert_eq!(e, b);
    }

    #[test]
    fn tick_candle_places_levels_at_their_middle() {
        // levels near 100 000 (one level ≈ 10 USDT), ticks of 0.1: each level lands on its own tick
        let k = (100000f64.ln() / GROWTH.ln()).floor() as i32;
        let sc = TickScale::new(Decimal { mant: 1, exp: -1, ok: true });
        let m = minute(0, k, &[1.0, 0.0, 2.0], &[0.5, 0.0, 0.0], 100000.0, 100040.0, 99990.0, 100020.0);
        let c = tick_candle(&m, &sc, 60_000);
        assert_eq!(c.start_ms, 60_000);
        assert_eq!(c.cells.len(), 2);
        assert_eq!(c.cells[0].ticks, sc.ticks_of_f64(level_mid(k)).clamp(c.low, c.high));
        assert_eq!(c.cells[1].bid, 2.0);
        assert_eq!(c.bid_volume, 3.0);
        assert_eq!(c.ask_volume, 0.5);
        // with 1000-USDT ticks every level falls on the same tick
        let big = TickScale::new(Decimal { mant: 1, exp: 3, ok: true });
        let c = tick_candle(&m, &big, 0);
        assert_eq!(c.cells.len(), 1);
        assert_eq!(c.cells[0].bid, 3.0);
    }

    #[test]
    fn rows_never_finer_than_a_level() {
        assert_eq!(min_group(100000.0, 0.1), 100);
        assert_eq!(group_125_at_least(100), 100);
        assert_eq!(group_125_at_least(101), 200);
        assert_eq!(group_125_at_least(3), 5);
        assert_eq!(group_125_at_least(1), 1);
        assert_eq!(group_125_at_least(0), 1);
    }
}
