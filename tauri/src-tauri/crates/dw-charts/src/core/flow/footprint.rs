//! Footprint: bid × ask volume per price level, per candle (port of charts/core/Footprint.h/.cpp).
//!
//!   bid volume of a level  = volume of aggressive SELLS there; ask volume = aggressive BUYS; delta = ask − bid
//!   POC                    = the level with the largest bid + ask volume; ties → the lowest price
//!   buy imbalance at row r : ask(r) ≥ ratio × bid(r − 1); sell imbalance at row r: bid(r) ≥ ratio × ask(r + 1)
//!     (no buy imbalance on the lowest row, no sell imbalance on the highest; an untraded row inside counts as 0; the
//!     compared volume must be > 0 and ≥ minVolume)
//!   stacked imbalances     = at least stackMin consecutive rows with an imbalance of the same side → one zone.
//! Candle OHLC come from the trades themselves; unknown-side trades count in the volume, not in a cell.
use super::ticks::group_floor;
use super::trades::{Side, SideFrom, Trade};
use std::collections::VecDeque;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FootprintCell {
    pub ticks: i64,
    pub bid: f64,
    pub ask: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FootprintCandle {
    pub start_ms: i64,
    /// ascending ticks, only traded prices
    pub cells: Vec<FootprintCell>,
    pub open: i64,
    pub high: i64,
    pub low: i64,
    pub close: i64,
    pub open_id: i64,
    pub close_id: i64,
    pub bid_volume: f64,
    pub ask_volume: f64,
    pub unknown_volume: f64,
    pub trades: i64,
    pub approx_trades: i64,
}
impl FootprintCandle {
    pub fn volume(&self) -> f64 {
        self.bid_volume + self.ask_volume + self.unknown_volume
    }
    pub fn delta(&self) -> f64 {
        self.ask_volume - self.bid_volume
    }
}

pub type BucketFn = Arc<dyn Fn(i64) -> i64 + Send + Sync>;

#[derive(Clone)]
pub struct FootprintBook {
    bucket_of: BucketFn,
    candles: VecDeque<FootprintCandle>,
    covered_from: i64,
}

impl FootprintBook {
    /// bucket_of(timeMs) = start (ms) of the chart bar holding that time.
    pub fn new(bucket_of: BucketFn) -> FootprintBook {
        FootprintBook { bucket_of, candles: VecDeque::new(), covered_from: i64::MIN / 2 }
    }
    pub fn fixed_buckets(bar_ms: i64) -> BucketFn {
        Arc::new(move |ms: i64| {
            let mut q = ms / bar_ms;
            if ms % bar_ms != 0 && ms < 0 {
                q -= 1;
            }
            q * bar_ms
        })
    }
    pub fn clear(&mut self) {
        self.candles.clear();
        self.covered_from = i64::MIN / 2;
    }
    pub fn candles(&self) -> &VecDeque<FootprintCandle> {
        &self.candles
    }
    pub fn find(&self, start_ms: i64) -> Option<&FootprintCandle> {
        let k = self.candles.partition_point(|c| c.start_ms < start_ms);
        self.candles.get(k).filter(|c| c.start_ms == start_ms)
    }
    pub fn set_covered_from(&mut self, first_trade_ms: i64) {
        self.covered_from = first_trade_ms;
    }
    /// Bars that started before the first trade we have are partial.
    pub fn partial(&self, c: &FootprintCandle) -> bool {
        c.start_ms < self.covered_from
    }
    fn candle_for(&mut self, start_ms: i64) -> &mut FootprintCandle {
        if self.candles.back().map(|c| c.start_ms < start_ms).unwrap_or(true) {
            self.candles.push_back(FootprintCandle { start_ms, ..Default::default() });
            return self.candles.back_mut().unwrap();
        }
        if self.candles.back().unwrap().start_ms == start_ms {
            return self.candles.back_mut().unwrap();
        }
        let k = self.candles.partition_point(|c| c.start_ms < start_ms);
        if self.candles[k].start_ms != start_ms {
            self.candles.insert(k, FootprintCandle { start_ms, ..Default::default() });
        }
        &mut self.candles[k]
    }
    /// Adds one trade to its candle (made when needed).
    pub fn add(&mut self, t: &Trade) {
        let start = (self.bucket_of)(t.time_ms);
        let c = self.candle_for(start);
        if c.trades == 0 {
            c.open = t.ticks;
            c.high = t.ticks;
            c.low = t.ticks;
            c.close = t.ticks;
            c.open_id = t.id;
            c.close_id = t.id;
        } else {
            if t.id < c.open_id {
                c.open_id = t.id;
                c.open = t.ticks;
            }
            if t.id > c.close_id {
                c.close_id = t.id;
                c.close = t.ticks;
            }
            c.high = c.high.max(t.ticks);
            c.low = c.low.min(t.ticks);
        }
        c.trades += 1;
        if t.from != SideFrom::Exact {
            c.approx_trades += 1;
        }
        if t.side == Side::Unknown {
            c.unknown_volume += t.qty;
            return;
        }
        let k = c.cells.partition_point(|x| x.ticks < t.ticks);
        if k == c.cells.len() || c.cells[k].ticks != t.ticks {
            c.cells.insert(k, FootprintCell { ticks: t.ticks, bid: 0.0, ask: 0.0 });
        }
        if t.side == Side::Buy {
            c.cells[k].ask += t.qty;
            c.ask_volume += t.qty;
        } else {
            c.cells[k].bid += t.qty;
            c.bid_volume += t.qty;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FootprintParams {
    /// a row = this many ticks
    pub group_ticks: i64,
    /// diagonal imbalance ratio
    pub ratio: f64,
    /// a level's compared volume below this never makes an imbalance
    pub min_volume: f64,
    /// consecutive imbalances of one side that make a stacked zone
    pub stack_min: i32,
}
impl Default for FootprintParams {
    fn default() -> Self {
        FootprintParams { group_ticks: 1, ratio: 3.0, min_volume: 0.0, stack_min: 3 }
    }
}

pub const BUY_IMBALANCE: u8 = 1;
pub const SELL_IMBALANCE: u8 = 2;
pub const POC: u8 = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FootprintRow {
    /// lowest tick of the row (a multiple of group_ticks)
    pub ticks: i64,
    pub bid: f64,
    pub ask: f64,
    pub flags: u8,
}
impl FootprintRow {
    pub fn volume(&self) -> f64 {
        self.bid + self.ask
    }
    pub fn delta(&self) -> f64 {
        self.ask - self.bid
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FootprintStack {
    pub from_row: i32,
    pub to_row: i32,
    pub side: Side,
}

/// What a candle shows at one grouping. Rows are dense from the candle's lowest row to its highest.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FootprintView {
    pub rows: Vec<FootprintRow>,
    pub stacks: Vec<FootprintStack>,
    pub poc: i32,
    pub max_row_volume: f64,
    pub max_abs_row_delta: f64,
    pub volume: f64,
    pub delta: f64,
    pub open: i64,
    pub high: i64,
    pub low: i64,
    pub close: i64,
}

pub fn analyze(c: &FootprintCandle, p: &FootprintParams, out: &mut FootprintView) {
    out.rows.clear();
    out.stacks.clear();
    out.poc = -1;
    out.max_row_volume = 0.0;
    out.max_abs_row_delta = 0.0;
    out.volume = c.volume();
    out.delta = c.delta();
    out.open = c.open;
    out.high = c.high;
    out.low = c.low;
    out.close = c.close;
    if c.trades == 0 {
        return;
    }
    let g = p.group_ticks.max(1);
    let (low_row, high_row) = (group_floor(c.low, g), group_floor(c.high, g));
    let n = ((high_row - low_row) / g + 1) as usize;
    out.rows.extend((0..n).map(|i| FootprintRow { ticks: low_row + i as i64 * g, ..Default::default() }));
    for cell in &c.cells {
        let r = &mut out.rows[((group_floor(cell.ticks, g) - low_row) / g) as usize];
        r.bid += cell.bid;
        r.ask += cell.ask;
    }
    for i in 0..n {
        let v = out.rows[i].volume();
        if v > 0.0 && (out.poc < 0 || v > out.rows[out.poc as usize].volume()) {
            out.poc = i as i32;
        }
        out.max_row_volume = out.max_row_volume.max(v);
        out.max_abs_row_delta = out.max_abs_row_delta.max(out.rows[i].delta().abs());
    }
    if out.poc >= 0 {
        out.rows[out.poc as usize].flags |= POC;
    }
    let strong = |v: f64| v > 0.0 && v >= p.min_volume;
    for i in 0..n {
        let r = out.rows[i];
        let mut f = 0;
        if i > 0 && strong(r.ask) && r.ask >= p.ratio * out.rows[i - 1].bid {
            f |= BUY_IMBALANCE;
        }
        if i + 1 < n && strong(r.bid) && r.bid >= p.ratio * out.rows[i + 1].ask {
            f |= SELL_IMBALANCE;
        }
        out.rows[i].flags |= f;
    }
    let need = p.stack_min.max(1) as usize;
    for (flag, side) in [(BUY_IMBALANCE, Side::Buy), (SELL_IMBALANCE, Side::Sell)] {
        let mut i = 0;
        while i < n {
            if out.rows[i].flags & flag == 0 {
                i += 1;
                continue;
            }
            let mut j = i;
            while j + 1 < n && out.rows[j + 1].flags & flag != 0 {
                j += 1;
            }
            if j - i + 1 >= need {
                out.stacks.push(FootprintStack { from_row: i as i32, to_row: j as i32, side });
            }
            i = j + 1;
        }
    }
}
