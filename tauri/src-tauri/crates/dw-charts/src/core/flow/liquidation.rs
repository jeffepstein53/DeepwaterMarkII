//! Order flow, chantier E: where leveraged positions would be liquidated (the Qt app's src/charts/core/Liquidation,
//! FuturesData's brackets and alignment, LiqCalibration's prepareLiq). An ESTIMATE from public series:
//!   1. open interest rising over a bar = that many contracts opened (one long and one short each), capped by the bar's
//!      volume; falling = every resting level shrinks by the same fraction;
//!   2. the long / short accounts ratio splits them (L = ratio / (1 + ratio), 50/50 unknown), optionally tilted by the
//!      candle (bias × (close − open) / (high − low)), kept within 5 %…95 %;
//!   3. at the bar's typical price (high + low + close) / 3;
//!   4. with a spread of leverages and weights, each capped by the margin bracket's maximum;
//!   5. dying at Binance's isolated liquidation price for a position of a typical notional (the bracket's maintenance
//!      rate and amount): long LP = (E(1 − 1/lev) − cum/Q) / (1 − mmr), short LP = (E(1 + 1/lev) + cum/Q) / (1 + mmr);
//!   6. a level stays until the price reaches it (a row partly inside the bar loses that part); positions opened in a bar
//!      are not liquidated by that bar; optionally levels fade (half-life in bars).
use super::super::types::Bar;

#[derive(Clone, Copy, Debug)]
pub struct LeverageBracket { pub notional_cap: f64, pub max_leverage: i32, pub mmr: f64, pub cum: f64 }

pub fn fill_maintenance_amounts(b: &mut [LeverageBracket]) {
    let (mut cum, mut floor, mut prev) = (0.0, 0.0, 0.0);
    for i in 0..b.len() {
        if i > 0 {
            cum += floor * (b[i].mmr - prev);
        }
        b[i].cum = cum;
        floor = b[i].notional_cap;
        prev = b[i].mmr;
    }
}
/// Binance USD-M brackets: BTCUSDT as published in 2024 (the endpoint needs an API key); others one assumed bracket.
pub fn binance_brackets(symbol: &str) -> Vec<LeverageBracket> {
    let br = |c: f64, l: i32, m: f64| LeverageBracket { notional_cap: c, max_leverage: l, mmr: m, cum: 0.0 };
    if symbol == "BTCUSDT" {
        let mut t = vec![br(50000.0, 125, 0.004), br(600000.0, 100, 0.005), br(3000000.0, 75, 0.0065), br(12000000.0, 50, 0.01), br(70000000.0, 25, 0.02),
            br(100000000.0, 20, 0.025), br(230000000.0, 10, 0.05), br(480000000.0, 5, 0.1), br(600000000.0, 4, 0.125), br(800000000.0, 3, 0.15),
            br(1200000000.0, 2, 0.25), br(1800000000.0, 1, 0.5)];
        fill_maintenance_amounts(&mut t);
        return t;
    }
    vec![br(1e18, 50, 0.005)]
}
pub fn bracket_for(b: &[LeverageBracket], notional: f64) -> Option<&LeverageBracket> {
    if b.is_empty() {
        return None;
    }
    b.iter().find(|x| notional <= x.notional_cap).or(b.last())
}
pub fn liquidation_price(entry: f64, lev: f64, long: bool, mmr: f64, cum: f64, notional: f64) -> f64 {
    let per_unit = if notional > 0.0 { cum * entry / notional } else { 0.0 };
    if long { (entry * (1.0 - 1.0 / lev) - per_unit) / (1.0 - mmr) } else { (entry * (1.0 + 1.0 / lev) + per_unit) / (1.0 + mmr) }
}

/// The same for an inverse contract (COIN-M: margin and profit in the coin). From the margin equation — margin + profit =
/// maintenance, all in coin, maintenance on the value at the liquidation price:
///   long  LP = E · (1 + mmr) / (1 + 1/lev)        short  LP = E · (1 − mmr) / (1 − 1/lev)   (maintenance amount ignored)
pub fn liquidation_price_inverse(entry: f64, lev: f64, long: bool, mmr: f64) -> f64 {
    if long { entry * (1.0 + mmr) / (1.0 + 1.0 / lev) } else { entry * (1.0 - mmr) / (1.0 - 1.0 / lev) }
}

#[derive(Clone, Debug)]
pub struct LiqParams {
    pub leverages: Vec<(f64, f64)>,
    pub position_notional: f64,
    pub brackets: Vec<LeverageBracket>,
    pub candle_bias: f64,
    pub decay_half_life_bars: f64,
    pub consume: f64,
    /// COIN-M contracts (liquidation_price_inverse)
    pub inverse: bool,
}
impl Default for LiqParams {
    fn default() -> Self {
        LiqParams { leverages: vec![(5.0, 0.30), (10.0, 0.30), (25.0, 0.20), (50.0, 0.12), (100.0, 0.08)], position_notional: 10000.0, brackets: vec![],
            candle_bias: 0.0, decay_half_life_bars: 0.0, consume: 1.0, inverse: false }
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct LiqGrid { pub price_low: f64, pub row_height: f64, pub rows: i32 }
impl LiqGrid {
    pub fn row_of(&self, price: f64) -> i32 {
        if !(self.row_height > 0.0) || !price.is_finite() {
            return -1;
        }
        let r = ((price - self.price_low) / self.row_height).floor();
        if r >= 0.0 && r < self.rows as f64 { r as i32 } else { -1 }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct LiqBar { pub open: f64, pub high: f64, pub low: f64, pub close: f64, pub volume: f64, pub oi: f64, pub ratio: f64 }

#[derive(Clone)]
pub struct LiquidationModel {
    pub grid: LiqGrid,
    p: LiqParams,
    levels: Vec<(f64, f64, f64)>,
    decay: f64,
    pub longs: Vec<f64>,
    pub shorts: Vec<f64>,
    pub long_cols: Vec<f32>,
    pub short_cols: Vec<f32>,
    pub liq_long: Vec<f64>,
    pub liq_short: Vec<f64>,
    prev_oi: f64,
    have_oi: bool,
    pub out_of_grid: f64,
    pub bars: i32,
}
impl LiquidationModel {
    pub fn new(grid: LiqGrid, p: LiqParams) -> Self {
        let rows = grid.rows.max(0) as usize;
        let (mmr, cum, maxl) = bracket_for(&p.brackets, p.position_notional).map(|b| (b.mmr, b.cum, Some(b.max_leverage as f64))).unwrap_or((0.0, 0.0, None));
        let total: f64 = p.leverages.iter().map(|l| l.1.max(0.0)).sum();
        let mut levels = vec![];
        for &(lev, w) in &p.leverages {
            if !(w > 0.0) || !(lev >= 1.0) {
                continue;
            }
            let lev = maxl.map(|m| lev.min(m)).unwrap_or(lev);
            if p.inverse {
                levels.push((liquidation_price_inverse(1.0, lev, true, mmr), liquidation_price_inverse(1.0, lev, false, mmr), w / total));
            } else {
                levels.push((liquidation_price(1.0, lev, true, mmr, cum, p.position_notional), liquidation_price(1.0, lev, false, mmr, cum, p.position_notional), w / total));
            }
        }
        let decay = if p.decay_half_life_bars > 0.0 { (-1.0 / p.decay_half_life_bars).exp2() } else { 1.0 };
        LiquidationModel { grid, p, levels, decay, longs: vec![0.0; rows], shorts: vec![0.0; rows], long_cols: vec![], short_cols: vec![], liq_long: vec![], liq_short: vec![],
            prev_oi: 0.0, have_oi: false, out_of_grid: 0.0, bars: 0 }
    }
    fn deposit(grid: &LiqGrid, side: &mut [f64], out: &mut f64, price: f64, qty: f64) {
        let r = grid.row_of(price);
        if r < 0 { *out += qty } else { side[r as usize] += qty }
    }
    fn consume(&mut self, low: f64, high: f64) -> (f64, f64) {
        let (h, k, rows) = (self.grid.row_height, self.p.consume.clamp(0.0, 1.0), self.grid.rows);
        let (mut ll, mut ls) = (0.0, 0.0);
        if !(h > 0.0) || rows <= 0 {
            return (0.0, 0.0);
        }
        if low.is_finite() {
            let rl = (low - self.grid.price_low) / h;
            let first = if rl < 0.0 { 0 } else if rl >= rows as f64 { rows } else { rl.floor() as i32 };
            for r in first..rows {
                let covered = ((r + 1) as f64 - rl).clamp(0.0, 1.0);
                let take = self.longs[r as usize] * covered * k;
                self.longs[r as usize] -= take;
                ll += take;
            }
        }
        if high.is_finite() {
            let rh = (high - self.grid.price_low) / h;
            let last = if rh < 0.0 { -1 } else if rh >= rows as f64 { rows - 1 } else { rh.floor() as i32 };
            for r in 0..=last {
                if r < 0 { break }
                let covered = (rh - r as f64).clamp(0.0, 1.0);
                let take = self.shorts[r as usize] * covered * k;
                self.shorts[r as usize] -= take;
                ls += take;
            }
        }
        (ll, ls)
    }
    pub fn step(&mut self, b: &LiqBar, keep_columns: bool) {
        if self.decay != 1.0 {
            for v in self.longs.iter_mut().chain(self.shorts.iter_mut()) {
                *v *= self.decay;
            }
        }
        let (ll, ls) = self.consume(b.low, b.high);
        if b.oi.is_finite() {
            if self.have_oi {
                let d = b.oi - self.prev_oi;
                if d < 0.0 && self.prev_oi > 0.0 {
                    let keep = (b.oi / self.prev_oi).max(0.0);
                    for v in self.longs.iter_mut().chain(self.shorts.iter_mut()) {
                        *v *= keep;
                    }
                } else if d > 0.0 {
                    let opened = if b.volume.is_finite() { d.min(b.volume.max(0.0)) } else { d };
                    let mut l = if b.ratio.is_finite() && b.ratio > 0.0 { b.ratio / (1.0 + b.ratio) } else { 0.5 };
                    if self.p.candle_bias != 0.0 && b.high > b.low {
                        l += self.p.candle_bias * (b.close - b.open) / (b.high - b.low);
                    }
                    l = l.clamp(0.05, 0.95);
                    let entry = (b.high + b.low + b.close) / 3.0;
                    let (lq, sq) = (opened * 2.0 * l, opened * 2.0 * (1.0 - l));
                    let grid = self.grid;
                    for &(lf, sf, w) in &self.levels {
                        Self::deposit(&grid, &mut self.longs, &mut self.out_of_grid, entry * lf, lq * w);
                        Self::deposit(&grid, &mut self.shorts, &mut self.out_of_grid, entry * sf, sq * w);
                    }
                }
            }
            self.prev_oi = b.oi;
            self.have_oi = true;
        }
        if keep_columns {
            self.long_cols.extend(self.longs.iter().map(|&x| x as f32));
            self.short_cols.extend(self.shorts.iter().map(|&x| x as f32));
        }
        self.liq_long.push(ll);
        self.liq_short.push(ls);
        self.bars += 1;
    }
}

/// Values of time-stamped points at each bar's close: the last point at or before it, no older than max_age.
pub fn align(close_ms: &[i64], pts: &[(i64, f64)], max_age: i64) -> Vec<f64> {
    let mut out = vec![f64::NAN; close_ms.len()];
    let mut j = 0;
    for (i, &c) in close_ms.iter().enumerate() {
        while j < pts.len() && pts[j].0 <= c {
            j += 1;
        }
        if j > 0 && c - pts[j - 1].0 <= max_age {
            out[i] = pts[j - 1].1;
        }
    }
    out
}

/// The model run over the chart's closed bars (at most max_bars), the grid from the bars' range plus the farthest level
/// the lowest leverage can make. Returns the model and the bars' open times and how many bars had open interest.
pub fn run_liq(bars: &[Bar], bar_ms: i64, now_ms: i64, oi: &[(i64, f64)], ratios: &[(i64, f64)], p: &LiqParams, max_bars: usize, rows: i32, use_ratio: bool) -> (LiquidationModel, Vec<i64>, usize) {
    let mut end = bars.len();
    while end > 0 && bars[end - 1].time * 1000 + bar_ms > now_ms {
        end -= 1;
    }
    let begin = end.saturating_sub(max_bars.max(1));
    let sl = &bars[begin..end];
    let close_ms: Vec<i64> = sl.iter().map(|b| b.time * 1000 + bar_ms).collect();
    const MAX_AGE: i64 = 15 * 60 * 1000;
    let oiv = align(&close_ms, oi, MAX_AGE);
    let rv = if use_ratio { align(&close_ms, ratios, MAX_AGE) } else { vec![f64::NAN; sl.len()] };
    let known = oiv.iter().filter(|x| x.is_finite()).count();
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for b in sl {
        if b.low > 0.0 { lo = lo.min(b.low) }
        hi = hi.max(b.high);
    }
    let min_lev = p.leverages.iter().filter(|l| l.1 > 0.0).map(|l| l.0).fold(1e9, f64::min);
    let reach = (if min_lev < 1e9 { 1.0 / min_lev.max(1.0) } else { 0.2 }) + 0.02;
    let mut grid = LiqGrid::default();
    if !sl.is_empty() && lo.is_finite() && hi > 0.0 {
        let (g_lo, g_hi) = (lo * (1.0 - reach), hi * (1.0 + reach));
        grid.rows = rows.max(10);
        grid.price_low = g_lo;
        grid.row_height = (g_hi - g_lo) / grid.rows as f64;
    }
    let mut m = LiquidationModel::new(grid, p.clone());
    if grid.rows > 0 {
        for (i, b) in sl.iter().enumerate() {
            m.step(&LiqBar { open: b.open, high: b.high, low: b.low, close: b.close, volume: b.volume, oi: oiv[i], ratio: rv[i] }, true);
        }
    }
    (m, sl.iter().map(|b| b.time * 1000).collect(), known)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn liquidation_prices() {
        // 10× long from 100 with no maintenance: 90; short: 110
        assert!((liquidation_price(100.0, 10.0, true, 0.0, 0.0, 1e4) - 90.0).abs() < 1e-9);
        assert!((liquidation_price(100.0, 10.0, false, 0.0, 0.0, 1e4) - 110.0).abs() < 1e-9);
        let b = binance_brackets("BTCUSDT");
        assert_eq!(b[1].cum, 50000.0 * (0.005 - 0.004));
        // inverse (COIN-M): 10× long from 100, no maintenance: 100 / 1.1; short: 100 / 0.9
        assert!((liquidation_price_inverse(100.0, 10.0, true, 0.0) - 100.0 / 1.1).abs() < 1e-9);
        assert!((liquidation_price_inverse(100.0, 10.0, false, 0.0) - 100.0 / 0.9).abs() < 1e-9);
        assert!((liquidation_price_inverse(100.0, 10.0, true, 0.004) - 100.0 * 1.004 / 1.1).abs() < 1e-9);
    }
    #[test]
    fn rising_oi_deposits_and_price_consumes() {
        let grid = LiqGrid { price_low: 50.0, row_height: 1.0, rows: 100 };
        let p = LiqParams { leverages: vec![(10.0, 1.0)], ..Default::default() };
        let mut m = LiquidationModel::new(grid, p);
        let bar = |l: f64, h: f64, oi: f64| LiqBar { open: 100.0, high: h, low: l, close: 100.0, volume: 1e9, oi, ratio: f64::NAN };
        m.step(&bar(99.0, 101.0, 1000.0), true);
        m.step(&bar(99.0, 101.0, 1100.0), true); // +100 contracts at ≈100.33: longs ≈ 90.3, shorts ≈ 110.4
        let long_row = grid.row_of((100.0 + 101.0 + 99.0) / 3.0 * 0.9) as usize;
        assert!((m.longs[long_row] - 100.0).abs() < 1e-9, "100 opened × 2 × 50 %");
        m.step(&bar(85.0, 101.0, 1100.0), true); // the low goes through the long level
        assert!(m.longs[long_row] < 1e-9);
        assert!((m.liq_long[2] - 100.0).abs() < 1e-9);
    }
}
