//! Order flow: the live order book reduced to Binance's bookDepth bands (port of src/charts/core/BookBands.h; user's
//! request 2026-11-20: the live book kept in memory for live trading, never on disk). The cumulative depth (base asset)
//! from the mid price out to ±0.2 %, ±1 … ±5 %: bids below, asks above, in the order of Data › Technical data's archived
//! bands (technicaldata perp band percents), so a model trained on the archived bands reads the live ones the same way.
//!
//! What the local book knows: Binance's REST snapshot holds 1000 levels on the perpetual, 5000 on spot; past the deepest
//! of them a level is only known once the stream updates it. cover = how far from the mid the snapshot reached on each
//! side, in %: bands beyond it may be short of what Binance's own bookDepth counts.
use super::heatmap::OrderBook;
use super::ticks::TickScale;
use serde::Serialize;

pub const BANDS: usize = 12;
/// each side, inward to outward
pub const PERCENTS: [f64; 6] = [0.2, 1.0, 2.0, 3.0, 4.0, 5.0];

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BookBands {
    /// exchange clock (ms)
    pub time_ms: i64,
    pub best_bid: f64,
    pub best_ask: f64,
    pub mid: f64,
    /// −5 −4 −3 −2 −1 −0.2 (bids) +0.2 +1 +2 +3 +4 +5 (asks); NaN (null in JSON): no book
    #[serde(serialize_with = "nan_as_null")]
    pub depth: [f32; BANDS],
    /// % from the mid the snapshot reached (0 = unknown)
    pub cover_bid: f32,
    pub cover_ask: f32,
}
fn nan_as_null<S: serde::Serializer>(d: &[f32; BANDS], s: S) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeSeq;
    let mut q = s.serialize_seq(Some(BANDS))?;
    for x in d {
        if x.is_finite() { q.serialize_element(&(*x as f64))? } else { q.serialize_element(&Option::<f64>::None)? }
    }
    q.end()
}
impl Default for BookBands {
    fn default() -> Self {
        BookBands { time_ms: 0, best_bid: 0.0, best_ask: 0.0, mid: 0.0, depth: [f32::NAN; BANDS], cover_bid: 0.0, cover_ask: 0.0 }
    }
}
impl BookBands {
    pub fn ok(&self) -> bool { self.mid > 0.0 }
}

/// The bands of a book (cover_*_ticks: the last snapshot's deepest bid / ask, 0 = unknown).
pub fn book_bands(b: &OrderBook, sc: &TickScale, cover_bid_ticks: i64, cover_ask_ticks: i64, time_ms: i64) -> BookBands {
    let mut o = BookBands { time_ms, ..Default::default() };
    let (Some(bb), Some(ba)) = (b.best_bid(), b.best_ask()) else { return o };
    if !sc.valid() {
        return o;
    }
    o.best_bid = sc.price_of(bb);
    o.best_ask = sc.price_of(ba);
    o.mid = (o.best_bid + o.best_ask) / 2.0;
    if !(o.mid > 0.0) {
        return o;
    }
    let outer = PERCENTS[5];
    let (mut bid, mut ask) = ([0f64; 6], [0f64; 6]);
    let lo = sc.ticks_of_f64(o.mid * (1.0 - outer / 100.0)) - 1;
    for (&t, &q) in b.bids.range(lo.min(bb)..=bb) {
        let pct = (o.mid - sc.price_of(t)) / o.mid * 100.0;
        for k in 0..6 {
            if pct <= PERCENTS[k] + 1e-12 {
                bid[k] += q;
            }
        }
    }
    let hi = sc.ticks_of_f64(o.mid * (1.0 + outer / 100.0)) + 1;
    for (&t, &q) in b.asks.range(ba..=hi.max(ba)) {
        let pct = (sc.price_of(t) - o.mid) / o.mid * 100.0;
        for k in 0..6 {
            if pct <= PERCENTS[k] + 1e-12 {
                ask[k] += q;
            }
        }
    }
    for k in 0..6 {
        o.depth[5 - k] = bid[k] as f32;
        o.depth[6 + k] = ask[k] as f32;
    }
    if cover_bid_ticks > 0 {
        o.cover_bid = ((o.mid - sc.price_of(cover_bid_ticks)) / o.mid * 100.0).max(0.0) as f32;
    }
    if cover_ask_ticks > 0 {
        o.cover_ask = ((sc.price_of(cover_ask_ticks) - o.mid) / o.mid * 100.0).max(0.0) as f32;
    }
    o
}

#[cfg(test)]
mod tests {
    // tests/charts/core/bookbands_tests.cpp
    use super::*;
    use crate::core::flow::ticks::Decimal;

    fn near(a: f64, b: f64, e: f64) -> bool { (a - b).abs() <= e }

    #[test]
    fn a_wide_spread_does_not_panic() {
        // best ask 12 % above best bid: the bid side's 5 % floor is above the best bid
        let sc = TickScale::new(Decimal { mant: 1, exp: -1, ok: true });
        let mut b = OrderBook::default();
        b.set(true, sc.ticks_of_f64(100.0), 1.0);
        b.set(false, sc.ticks_of_f64(112.0), 2.0);
        let o = book_bands(&b, &sc, 0, 0, 0);
        assert!(near(o.mid, 106.0, 1e-9));
        assert_eq!(o.depth[0], 0.0); // the bid is 5.7 % under the mid: outside every band
    }

    #[test]
    fn cumulative_depth_bids_below_asks_above() {
        let sc = TickScale::new(Decimal { mant: 1, exp: -1, ok: true });
        let mut b = OrderBook::default();
        let t = |p: f64| sc.ticks_of_f64(p);
        b.set(true, t(99999.9), 1.0);
        b.set(true, t(99850.0), 2.0);
        b.set(true, t(99500.0), 4.0);
        b.set(true, t(99000.0), 8.0);
        b.set(true, t(96000.0), 16.0);
        b.set(true, t(94000.0), 32.0);
        b.set(false, t(100000.1), 1.0);
        b.set(false, t(101500.0), 3.0);
        b.set(false, t(105000.0), 5.0);
        let o = book_bands(&b, &sc, t(99000.0), t(102000.0), 1234);
        assert!(o.ok());
        assert!(near(o.mid, 100000.0, 1e-6));
        assert_eq!(o.time_ms, 1234);
        let d = |k: usize| o.depth[k] as f64;
        assert!(near(d(5), 3.0, 1e-9));
        assert!(near(d(4), 15.0, 1e-9));
        assert!(near(d(3), 15.0, 1e-9));
        assert!(near(d(2), 15.0, 1e-9));
        assert!(near(d(1), 31.0, 1e-9));
        assert!(near(d(0), 31.0, 1e-9));
        assert!(near(d(6), 1.0, 1e-9));
        assert!(near(d(7), 1.0, 1e-9));
        assert!(near(d(8), 4.0, 1e-9));
        assert!(near(d(10), 4.0, 1e-9));
        assert!(near(d(11), 9.0, 1e-9));
        assert!(near(o.cover_bid as f64, 1.0, 1e-6));
        assert!(near(o.cover_ask as f64, 2.0, 1e-6));
        for k in 0..5 {
            assert!(o.depth[k] >= o.depth[k + 1] && o.depth[11 - k] >= o.depth[10 - k]);
        }
    }

    #[test]
    fn no_book_no_bands_unknown_reach_zero() {
        let sc = TickScale::new(Decimal { mant: 1, exp: -2, ok: true });
        let mut b = OrderBook::default();
        let o = book_bands(&b, &sc, 0, 0, 5);
        assert!(!o.ok());
        assert!(o.depth[0].is_nan() && o.depth[11].is_nan());
        b.set(true, sc.ticks_of_f64(49.99), 2.0);
        b.set(false, sc.ticks_of_f64(50.01), 3.0);
        let o = book_bands(&b, &sc, 0, 0, 6);
        assert!(o.ok() && o.cover_bid == 0.0 && o.cover_ask == 0.0);
        assert!(near(o.depth[5] as f64, 2.0, 1e-9));
        assert!(near(o.depth[6] as f64, 3.0, 1e-9));
        let j = serde_json::to_value(o).unwrap();
        assert!(j["depth"][0].is_number());
    }
}
