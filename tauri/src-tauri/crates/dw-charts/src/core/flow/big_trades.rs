//! Big Trades — large aggressive orders found in the trade tape (port of charts/core/BigTrades.h/.cpp).
//!
//!   Aggregator         consecutive trades of the same side within a time window (from the FIRST trade of the group)
//!                      and at the same price — or, in sweep mode, walking the book in the aggressive direction — make
//!                      one aggregated trade.
//!   RollingPercentile  a percentile of the last N minutes of aggregated sizes (sorted blocks of ≤ 512).
//!   MinuteAtr          ATR(14) / ATR(120) on 1-minute bars built from the trades: the volatility factor in [0.5, 2].
//!   Detector           manual (min ≤ volume ≤ max) or auto (strictly above the window's percentile × the factor);
//!                      each aggregate is judged with the threshold computed WITHOUT it, then added (no look-ahead).
use super::trades::{Side, SideFrom, Trade};
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AggregatedTrade {
    pub start_ms: i64,
    pub end_ms: i64,
    pub side: Side,
    pub volume: f64,
    /// volume-weighted average price, in ticks
    pub vwap_ticks: f64,
    pub min_ticks: i64,
    pub max_ticks: i64,
    pub executions: i32,
    pub first_id: i64,
    pub last_id: i64,
    pub approximate: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AggregatorParams {
    /// 0 = only trades with exactly the same timestamp
    pub window_ms: i64,
    /// false: same price only; true: several levels in the aggressive direction
    pub sweep: bool,
}
impl Default for AggregatorParams {
    fn default() -> Self {
        AggregatorParams { window_ms: 50, sweep: false }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Aggregator {
    p: AggregatorParams,
    open: bool,
    cur: AggregatedTrade,
    last_ticks: i64,
    sum_px_vol: f64,
}

impl Aggregator {
    pub fn new(p: AggregatorParams) -> Aggregator {
        Aggregator { p, ..Default::default() }
    }
    fn fits(&self, t: &Trade) -> bool {
        if !self.open || t.side != self.cur.side {
            return false;
        }
        if if self.p.window_ms <= 0 { t.time_ms != self.cur.start_ms } else { t.time_ms - self.cur.start_ms > self.p.window_ms } {
            return false;
        }
        if !self.p.sweep {
            return t.ticks == self.last_ticks;
        }
        match t.side {
            Side::Buy => t.ticks >= self.last_ticks,
            Side::Sell => t.ticks <= self.last_ticks,
            Side::Unknown => t.ticks == self.last_ticks,
        }
    }
    /// Adds a trade (in id order). Returns the aggregate it closed, if the trade does not fit the open one.
    pub fn add(&mut self, t: &Trade) -> Option<AggregatedTrade> {
        if self.fits(t) {
            let c = &mut self.cur;
            c.end_ms = t.time_ms;
            c.volume += t.qty;
            self.sum_px_vol += t.qty * t.ticks as f64;
            c.vwap_ticks = if c.volume > 0.0 { self.sum_px_vol / c.volume } else { t.ticks as f64 };
            c.min_ticks = c.min_ticks.min(t.ticks);
            c.max_ticks = c.max_ticks.max(t.ticks);
            c.executions += 1;
            c.last_id = t.id;
            c.approximate = c.approximate || t.from != SideFrom::Exact;
            self.last_ticks = t.ticks;
            return None;
        }
        let closed = self.open.then_some(self.cur);
        self.cur = AggregatedTrade {
            start_ms: t.time_ms,
            end_ms: t.time_ms,
            side: t.side,
            volume: t.qty,
            vwap_ticks: t.ticks as f64,
            min_ticks: t.ticks,
            max_ticks: t.ticks,
            executions: 1,
            first_id: t.id,
            last_id: t.id,
            approximate: t.from != SideFrom::Exact,
        };
        self.sum_px_vol = t.qty * t.ticks as f64;
        self.last_ticks = t.ticks;
        self.open = true;
        closed
    }
    /// Closes the open aggregate if no trade can join it any more at time now_ms.
    pub fn flush(&mut self, now_ms: i64) -> Option<AggregatedTrade> {
        if !self.open {
            return None;
        }
        let done = if self.p.window_ms <= 0 { now_ms > self.cur.start_ms } else { now_ms - self.cur.start_ms > self.p.window_ms };
        if !done {
            return None;
        }
        self.open = false;
        Some(self.cur)
    }
    pub fn has_open(&self) -> bool {
        self.open
    }
    pub fn reset(&mut self) {
        self.open = false;
    }
}

#[derive(Clone, Debug, Default)]
pub struct RollingPercentile {
    blocks: Vec<Vec<f64>>,
    fifo: VecDeque<(i64, f64)>,
    n: usize,
}

impl RollingPercentile {
    pub const BLOCK: usize = 512;
    pub fn len(&self) -> usize {
        self.n
    }
    pub fn is_empty(&self) -> bool {
        self.n == 0
    }
    pub fn blocks(&self) -> usize {
        self.blocks.len()
    }
    pub fn clear(&mut self) {
        self.blocks.clear();
        self.fifo.clear();
        self.n = 0;
    }
    fn insert_sorted(&mut self, v: f64) {
        if self.blocks.is_empty() {
            let mut b = Vec::with_capacity(Self::BLOCK);
            b.push(v);
            self.blocks.push(b);
            return;
        }
        let mut k = self.blocks.partition_point(|b| *b.last().unwrap() < v);
        if k == self.blocks.len() {
            k -= 1;
        }
        let b = &mut self.blocks[k];
        let at = b.partition_point(|x| *x <= v);
        b.insert(at, v);
        if b.len() > 2 * Self::BLOCK {
            let tail = b.split_off(Self::BLOCK);
            self.blocks.insert(k + 1, tail);
        }
    }
    fn erase_sorted(&mut self, v: f64) {
        let mut k = self.blocks.partition_point(|b| *b.last().unwrap() < v);
        while k < self.blocks.len() {
            let b = &mut self.blocks[k];
            let pos = b.partition_point(|x| *x < v);
            if pos < b.len() && b[pos] == v {
                b.remove(pos);
                if b.is_empty() {
                    self.blocks.remove(k);
                }
                return;
            }
            k += 1;
        }
    }
    pub fn add(&mut self, ms: i64, v: f64) {
        self.fifo.push_back((ms, v));
        self.insert_sorted(v);
        self.n += 1;
    }
    /// Drops values added at a time < ms.
    pub fn expire_before(&mut self, ms: i64) {
        while let Some(&(t, v)) = self.fifo.front() {
            if t >= ms {
                break;
            }
            self.erase_sorted(v);
            self.fifo.pop_front();
            self.n -= 1;
        }
    }
    /// Linear interpolation between closest ranks (numpy's default). NaN when empty.
    pub fn quantile(&self, pct: f64) -> f64 {
        if self.n == 0 {
            return f64::NAN;
        }
        let rank = pct.clamp(0.0, 100.0) / 100.0 * (self.n - 1) as f64;
        let lo = rank.floor() as usize;
        let frac = rank - lo as f64;
        let at = |mut k: usize| {
            for b in &self.blocks {
                if k < b.len() {
                    return b[k];
                }
                k -= b.len();
            }
            *self.blocks.last().unwrap().last().unwrap()
        };
        let a = at(lo);
        if frac > 0.0 && lo + 1 < self.n {
            a + (at(lo + 1) - a) * frac
        } else {
            a
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct MinuteAtr {
    have: bool,
    have_prev: bool,
    minute: i64,
    lo: i64,
    hi: i64,
    last: i64,
    prev_close: i64,
    trs: VecDeque<f64>,
}

impl MinuteAtr {
    fn close(&mut self) {
        if !self.have {
            return;
        }
        let mut tr = (self.hi - self.lo) as f64;
        if self.have_prev {
            tr = tr.max(((self.hi - self.prev_close) as f64).abs()).max(((self.lo - self.prev_close) as f64).abs());
        }
        self.trs.push_back(tr);
        if self.trs.len() > 120 {
            self.trs.pop_front();
        }
        self.prev_close = self.last;
        self.have_prev = true;
        self.have = false;
    }
    pub fn add(&mut self, ms: i64, low_ticks: i64, high_ticks: i64, last_ticks: i64) {
        let m = if ms >= 0 { ms / 60000 } else { -((-ms + 59999) / 60000) };
        if self.have && m != self.minute {
            self.close();
        }
        if !self.have {
            self.have = true;
            self.minute = m;
            self.lo = low_ticks;
            self.hi = high_ticks;
        } else {
            self.lo = self.lo.min(low_ticks);
            self.hi = self.hi.max(high_ticks);
        }
        self.last = last_ticks;
    }
    pub fn short_atr(&self) -> f64 {
        if self.trs.len() < 14 {
            return f64::NAN;
        }
        self.trs.iter().skip(self.trs.len() - 14).sum::<f64>() / 14.0
    }
    pub fn long_atr(&self) -> f64 {
        if self.trs.len() < 120 {
            return f64::NAN;
        }
        self.trs.iter().sum::<f64>() / 120.0
    }
    pub fn closed_minutes(&self) -> usize {
        self.trs.len()
    }
    pub fn factor(&self) -> f64 {
        let (l, s) = (self.long_atr(), self.short_atr());
        if !l.is_finite() || !s.is_finite() || l <= 0.0 {
            return 1.0;
        }
        (s / l).clamp(0.5, 2.0)
    }
    pub fn clear(&mut self) {
        *self = MinuteAtr::default();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Manual,
    Auto,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DetectorParams {
    pub mode: Mode,
    /// manual threshold; also the fallback during the auto warm-up (0 = nothing shown)
    pub min_volume: f64,
    /// 0 = no maximum
    pub max_volume: f64,
    pub percentile: f64,
    pub window_ms: i64,
    pub volatility: bool,
    pub min_samples: usize,
}
impl Default for DetectorParams {
    fn default() -> Self {
        DetectorParams { mode: Mode::Auto, min_volume: 0.0, max_volume: 0.0, percentile: 99.0, window_ms: 30 * 60 * 1000, volatility: true, min_samples: 100 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Verdict {
    pub big: bool,
    /// the minimum used (NaN while warming up with no fallback)
    pub threshold: f64,
    pub percentile_value: f64,
    pub factor: f64,
    pub warm: bool,
}
impl Default for Verdict {
    fn default() -> Self {
        Verdict { big: false, threshold: 0.0, percentile_value: 0.0, factor: 1.0, warm: false }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Detector {
    p: DetectorParams,
    window: RollingPercentile,
    atr: MinuteAtr,
}

impl Detector {
    pub fn new(p: DetectorParams) -> Detector {
        Detector { p, ..Default::default() }
    }
    pub fn params(&self) -> &DetectorParams {
        &self.p
    }
    pub fn samples(&self) -> usize {
        self.window.len()
    }
    pub fn reset(&mut self) {
        self.window.clear();
        self.atr.clear();
    }
    fn threshold(&mut self, now_ms: i64) -> Verdict {
        let mut v = Verdict::default();
        if self.p.mode == Mode::Manual {
            v.threshold = if self.p.min_volume > 0.0 { self.p.min_volume } else { f64::NAN };
            v.warm = true;
            return v;
        }
        self.window.expire_before(now_ms - self.p.window_ms);
        v.factor = if self.p.volatility { self.atr.factor() } else { 1.0 };
        if self.window.len() >= self.p.min_samples.max(1) {
            v.warm = true;
            v.percentile_value = self.window.quantile(self.p.percentile);
            v.threshold = v.percentile_value * v.factor;
        } else {
            v.threshold = if self.p.min_volume > 0.0 { self.p.min_volume } else { f64::NAN };
        }
        v
    }
    /// Judges a closed aggregate with what came before it, then adds it to the window and the ATR.
    pub fn judge(&mut self, a: &AggregatedTrade) -> Verdict {
        let mut v = self.threshold(a.end_ms);
        let under_max = self.p.max_volume <= 0.0 || a.volume <= self.p.max_volume;
        let above = if v.warm && self.p.mode == Mode::Auto { a.volume > v.threshold } else { a.volume >= v.threshold };
        v.big = v.threshold.is_finite() && a.volume > 0.0 && above && under_max;
        if self.p.mode == Mode::Auto {
            self.window.add(a.end_ms, a.volume);
            self.atr.add(a.end_ms, a.min_ticks, a.max_ticks, if a.side == Side::Buy { a.max_ticks } else { a.min_ticks });
        }
        v
    }
    /// The threshold the next aggregate would be judged with, at time now_ms.
    pub fn current(&mut self, now_ms: i64) -> Verdict {
        self.threshold(now_ms)
    }
}

/// The alert of a big order: its volume is at least `factor` (≥ 1) times the threshold it passed.
pub fn big_trade_alert(volume: f64, threshold: f64, factor: f64) -> bool {
    if !threshold.is_finite() || threshold <= 0.0 || !factor.is_finite() {
        return false;
    }
    volume >= factor.max(1.0) * threshold
}

/// Bubble diameter (px): area proportional to volume, from min_d at the reference volume up to max_d.
pub fn bubble_diameter(volume: f64, reference: f64, min_d: f64, max_d: f64) -> f64 {
    if !(volume > 0.0) || !(reference > 0.0) {
        return min_d;
    }
    (min_d * (volume / reference).sqrt()).clamp(min_d, min_d.max(max_d))
}

/// Opacity from min_opacity (smallest bubble) to 1 (largest), following the diameter.
pub fn bubble_opacity(diameter: f64, min_d: f64, max_d: f64, min_opacity: f64) -> f64 {
    if !(max_d > min_d) {
        return 1.0;
    }
    let t = ((diameter - min_d) / (max_d - min_d)).clamp(0.0, 1.0);
    (min_opacity + (1.0 - min_opacity) * t).clamp(0.0, 1.0)
}
