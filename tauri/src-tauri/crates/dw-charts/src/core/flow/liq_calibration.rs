//! Order flow, chantier E, steps E2 and E4 (port of src/charts/core/FuturesData's forceOrder reader, LiqRender's
//! prepareLiq and LiqCalibration): the real liquidations Binance publishes, the model's inputs from chart bars, and the
//! check of the estimate against the real liquidations that chooses the leverage mix matching them best. Pure.
//!
//!   score_model  for every real liquidation, the model's column of the bar BEFORE it (what the heatmap showed before it
//!                happened), on the liquidated side: is its price row, or a neighbour, among the column's densest rows
//!                (the top `top_share` of all rows, 5 % by default)? The share of liquidated QUANTITY in those rows.
//!   calibrate    the 70 mixes of 5×, 10×, 25×, 50×, 100× in steps of 25 %: each run on the bars and judged on the first
//!                two thirds of the real liquidations (in time) by RANK (where, among the rows the bar crossed, the
//!                liquidation's row stands in the model's density — 0.5 is chance); the best one is then scored on the
//!                last third, which it never saw (the honest number), next to the default mix. Below 30 real
//!                liquidations in the bars' time, nothing is chosen.
//! Binance publishes at most one liquidation per symbol per second, so these are a sample; large cascades are
//! under-counted: the score is a comparison between mixes, not a measure of the real share.
use super::liquidation::{align, LiqBar, LiqGrid, LiqParams, LiquidationModel};
use crate::core::types::Bar;

/// A real liquidation order (Binance's forceOrder stream; also the on-disk record of liquidations.dat: i64 time, f64
/// price, f64 qty, i32 long, i32 pad).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LiqEvent {
    pub time_ms: i64,
    /// average fill price
    pub price: f64,
    /// filled quantity (base)
    pub qty: f64,
    /// a long was liquidated (a SELL order); false: a short (BUY)
    pub long_liquidated: bool,
}

// ---- long histories (Binance's public archive, data.binance.vision; Qt LiqCalibration.h) ----
// Archive files (CSV inside daily zips), as published:
//   klines         open_time,open,high,low,close,volume,close_time,…   (older files have no header line)
//   metrics        create_time (UTC "YYYY-MM-DD HH:MM:SS", end of the 5 min period),symbol,sum_open_interest,
//                  sum_open_interest_value,count_toptrader_long_short_ratio,sum_toptrader_long_short_ratio,
//                  count_long_short_ratio,sum_taker_long_short_vol_ratio — rows not always in time order; the
//                  accounts ratio is empty for COIN-M
//   liquidationSnapshot (COIN-M only, 2023-06-25 … 2024-10-14)  time,side,order_type,time_in_force,original_quantity,
//                  price,average_price,order_status,last_fill_quantity,accumulated_fill_quantity — some lines repeated
//                  exactly (one fill reported twice): kept once
fn each_row(csv: &[u8], mut f: impl FnMut(&[&str])) {
    for line in String::from_utf8_lossy(csv).lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        let cells: Vec<&str> = line.split(',').map(|c| c.trim()).collect();
        f(&cells);
    }
}
fn num(s: &str) -> f64 {
    s.parse().unwrap_or(0.0)
}
/// klines: the bars in time order (open time in seconds).
pub fn parse_archive_klines(csv: &[u8]) -> Vec<Bar> {
    let mut out = vec![];
    each_row(csv, |c| {
        if c.len() < 6 {
            return;
        }
        let Ok(t) = c[0].parse::<i64>() else { return }; // the header line
        out.push(Bar { time: t / 1000, open: num(c[1]), high: num(c[2]), low: num(c[3]), close: num(c[4]), volume: num(c[5]) });
    });
    out.sort_by_key(|b| b.time);
    out
}
/// metrics: open interest (ms, contracts, value) and the accounts ratio (ms, long/short, long share), by time, one per time.
pub fn parse_archive_metrics(csv: &[u8]) -> (Vec<(i64, f64, f64)>, Vec<(i64, f64, f64)>) {
    let (mut oi, mut ratios) = (vec![], vec![]);
    each_row(csv, |c| {
        if c.len() < 4 {
            return;
        }
        let Ok(t) = chrono::NaiveDateTime::parse_from_str(c[0], "%Y-%m-%d %H:%M:%S") else { return }; // the header line
        let ms = t.and_utc().timestamp_millis();
        if let Ok(o) = c[2].parse::<f64>() {
            oi.push((ms, o, num(c[3])));
        }
        if c.len() > 6 {
            if let Ok(r) = c[6].parse::<f64>() {
                if r > 0.0 {
                    ratios.push((ms, r, r / (1.0 + r)));
                }
            }
        }
    });
    oi.sort_by_key(|x| x.0);
    ratios.sort_by_key(|x| x.0);
    oi.dedup_by_key(|x| x.0);
    ratios.dedup_by_key(|x| x.0);
    (oi, ratios)
}
/// liquidationSnapshot: the filled liquidation orders, by time, each once.
pub fn parse_archive_liquidations(csv: &[u8]) -> Vec<LiqEvent> {
    let mut out: Vec<LiqEvent> = vec![];
    each_row(csv, |c| {
        if c.len() < 10 {
            return;
        }
        let Ok(t) = c[0].parse::<i64>() else { return };
        let mut price = num(c[6]);
        if !(price > 0.0) {
            price = num(c[5]);
        }
        let e = LiqEvent { time_ms: t, long_liquidated: c[1] == "SELL", price, qty: num(c[9]) };
        if e.qty > 0.0 && e.price > 0.0 {
            out.push(e);
        }
    });
    let key = |a: &LiqEvent| (a.time_ms, a.long_liquidated, a.price, a.qty);
    out.sort_by(|a, b| key(a).partial_cmp(&key(b)).unwrap_or(std::cmp::Ordering::Equal));
    out.dedup_by(|a, b| key(a) == key(b));
    out
}

/// One forceOrder message → the event and its symbol. None for anything else, or an order not filled at all.
pub fn parse_force_order(json: &[u8]) -> Option<(LiqEvent, String)> {
    let root: serde_json::Value = serde_json::from_slice(json).ok()?;
    if root["e"].as_str() != Some("forceOrder") {
        return None;
    }
    let o = &root["o"];
    let side = o["S"].as_str()?;
    if side != "SELL" && side != "BUY" {
        return None;
    }
    let num = |v: &serde_json::Value| v.as_str().and_then(|s| s.parse::<f64>().ok()).or_else(|| v.as_f64()).unwrap_or(f64::NAN);
    let time_ms = o["T"].as_i64().or_else(|| o["T"].as_str().and_then(|s| s.parse().ok())).unwrap_or(0);
    let mut price = num(&o["ap"]);
    if !(price > 0.0) {
        price = num(&o["p"]);
    }
    let qty = num(&o["z"]);
    if !(qty > 0.0) || time_ms <= 0 || !(price > 0.0) {
        return None;
    }
    Some((LiqEvent { time_ms, price, qty, long_liquidated: side == "SELL" }, o["s"].as_str().unwrap_or("").to_string()))
}

/// The model's inputs: the chart's CLOSED bars (the last max_bars), each with the open interest and accounts ratio
/// published at or before its close (older than 15 min: unknown), and the price grid (the bars' range widened by the
/// farthest liquidation the leverages can produce, 1 / lowest leverage + 2 %, in `rows` rows).
#[derive(Clone, Debug, Default)]
pub struct LiqInput {
    pub bars: Vec<LiqBar>,
    pub open_ms: Vec<i64>,
    pub bar_ms: i64,
    pub grid: LiqGrid,
    pub oi_known: usize,
}
pub fn prepare_liq(bars: &[Bar], bar_ms: i64, now_ms: i64, oi: &[(i64, f64)], ratios: &[(i64, f64)], p: &LiqParams, max_bars: usize, rows: i32, use_ratio: bool) -> LiqInput {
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
    let oi_known = oiv.iter().filter(|x| x.is_finite()).count();
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for b in sl {
        if b.low > 0.0 {
            lo = lo.min(b.low)
        }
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
    LiqInput {
        bars: sl.iter().enumerate().map(|(i, b)| LiqBar { open: b.open, high: b.high, low: b.low, close: b.close, volume: b.volume, oi: oiv[i], ratio: rv[i] }).collect(),
        open_ms: sl.iter().map(|b| b.time * 1000).collect(),
        bar_ms,
        grid,
        oi_known,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CalibScore {
    /// share of liquidated quantity in the dense rows (0 … 1)
    pub hit: f64,
    pub qty: f64,
    pub events: i32,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct RankScore {
    pub rank: f64,
    pub qty: f64,
    pub events: i32,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct StreamScores {
    pub train_model: CalibScore,
    pub test_model: CalibScore,
    pub train_near: CalibScore,
    pub test_near: CalibScore,
    pub train_rank: RankScore,
    pub test_rank: RankScore,
}
#[derive(Clone, Debug, Default)]
pub struct Calibration {
    /// enough liquidations to choose
    pub ok: bool,
    /// the chosen mix (the default one when not ok)
    pub best: Vec<(f64, f64)>,
    pub train_default: CalibScore,
    pub train_best: CalibScore,
    pub test_default: CalibScore,
    pub test_best: CalibScore,
    pub rank_train_default: f64,
    pub rank_train_best: f64,
    pub rank_test_default: f64,
    pub rank_test_best: f64,
    pub candidates: i32,
    pub events_in_range: i32,
}

/// The leverages tried and their default weights.
pub fn calibration_leverages() -> Vec<(f64, f64)> { vec![(5.0, 0.30), (10.0, 0.30), (25.0, 0.20), (50.0, 0.12), (100.0, 0.08)] }

/// Every split of 4 quarters among the 5 leverages (70 mixes).
pub fn calibration_mixes() -> Vec<Vec<(f64, f64)>> {
    let lev = calibration_leverages();
    let mut out = vec![];
    for a in 0..=4 {
        for b in 0..=(4 - a) {
            for c in 0..=(4 - a - b) {
                for d in 0..=(4 - a - b - c) {
                    let e = 4 - a - b - c - d;
                    let q = [a, b, c, d, e];
                    out.push((0..5).filter(|&i| q[i] > 0).map(|i| (lev[i].0, q[i] as f64 * 0.25)).collect());
                }
            }
        }
    }
    out
}

/// the k-th largest of v (k ≥ 1), never below the smallest positive value (zero never counts)
fn threshold<T: Copy + PartialOrd + Into<f64>>(v: &[T], k: usize, scratch: &mut Vec<f64>) -> f64 {
    scratch.clear();
    scratch.extend(v.iter().map(|x| (*x).into()));
    let k = k.min(scratch.len()).max(1);
    scratch.select_nth_unstable_by(k - 1, |a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
    scratch[k - 1].max(f64::MIN_POSITIVE)
}

pub fn score_model(m: &LiquidationModel, open_ms: &[i64], bar_ms: i64, events: &[LiqEvent], top_share: f64) -> CalibScore {
    let mut s = CalibScore::default();
    let g = m.grid;
    let rows = g.rows.max(0) as usize;
    if rows == 0 || open_ms.is_empty() || bar_ms <= 0 {
        return s;
    }
    let k = ((top_share * g.rows as f64).ceil() as usize).max(1);
    let mut scratch = vec![];
    let mut hit_qty = 0.0;
    for e in events {
        let bar = open_ms.partition_point(|&t| t <= e.time_ms) as i64 - 1;
        if bar < 1 || bar >= m.bars as i64 || e.time_ms >= open_ms[bar as usize] + bar_ms {
            continue;
        }
        let c = (bar - 1) as usize;
        let col = if e.long_liquidated { &m.long_cols[c * rows..(c + 1) * rows] } else { &m.short_cols[c * rows..(c + 1) * rows] };
        let row = g.row_of(e.price);
        s.events += 1;
        s.qty += e.qty;
        if row < 0 {
            continue;
        }
        let th = threshold(col, k, &mut scratch);
        let hit = ((row - 1).max(0)..=(row + 1).min(g.rows - 1)).any(|r| col[r as usize] as f64 >= th);
        if hit {
            hit_qty += e.qty;
        }
    }
    s.hit = if s.qty > 0.0 { hit_qty / s.qty } else { 0.0 };
    s
}

/// One mix over the bars without keeping columns: each bar's real liquidations scored against the levels as they stood
/// before that bar — by the model (its densest rows), by a baseline that knows only the price (the same number of rows
/// next to the bar's open on the liquidated side), and by rank among the rows the bar crossed. Events before cut_ms are
/// "train", the others "test".
pub fn score_stream(input: &LiqInput, p: &LiqParams, events: &[LiqEvent], cut_ms: i64, top_share: f64) -> StreamScores {
    let mut out = StreamScores::default();
    let g = input.grid;
    let mut m = LiquidationModel::new(g, p.clone());
    let k = ((top_share * g.rows as f64).ceil() as i32).max(1);
    let mut scratch = vec![];
    let (mut hit_train_m, mut hit_test_m, mut hit_train_n, mut hit_test_n, mut rank_train, mut rank_test) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    let mut e = 0usize;
    let n = input.bars.len().min(input.open_ms.len());
    for i in 0..n {
        while e < events.len() && events[e].time_ms < input.open_ms[i] {
            e += 1;
        }
        let end = input.open_ms[i] + input.bar_ms;
        if i > 0 {
            while e < events.len() && events[e].time_ms < end {
                let ev = events[e];
                e += 1;
                let train = ev.time_ms < cut_ms;
                {
                    let sm = if train { &mut out.train_model } else { &mut out.test_model };
                    sm.events += 1;
                    sm.qty += ev.qty;
                    let sn = if train { &mut out.train_near } else { &mut out.test_near };
                    sn.events += 1;
                    sn.qty += ev.qty;
                }
                let row = g.row_of(ev.price);
                if row < 0 {
                    continue;
                }
                let col: &[f64] = if ev.long_liquidated { &m.longs } else { &m.shorts };
                let th = threshold(col, k as usize, &mut scratch);
                let hit = ((row - 1).max(0)..=(row + 1).min(g.rows - 1)).any(|r| col[r as usize] >= th);
                if hit {
                    if train { hit_train_m += ev.qty } else { hit_test_m += ev.qty }
                }
                // rank among the rows the bar crossed
                let b = &input.bars[i];
                let rl = g.row_of(b.low).max(0);
                let rh = if g.row_of(b.high) < 0 { g.rows - 1 } else { g.row_of(b.high) };
                if rh > rl && row >= rl && row <= rh {
                    let v = col[row as usize];
                    let (mut less, mut equal) = (0, 0);
                    for r in rl..=rh {
                        let x = col[r as usize];
                        if x < v {
                            less += 1;
                        }
                        if x == v {
                            equal += 1;
                        }
                    }
                    let pct = (less as f64 + 0.5 * (equal - 1) as f64) / (rh - rl) as f64;
                    let rs = if train { &mut out.train_rank } else { &mut out.test_rank };
                    rs.events += 1;
                    rs.qty += ev.qty;
                    if train { rank_train += pct * ev.qty } else { rank_test += pct * ev.qty }
                }
                // the baseline: the k rows next to the bar's open on the liquidated side (± 1 row, as for the model)
                let open_row = g.row_of(b.open);
                if open_row >= 0 {
                    let (lo, hi) = if ev.long_liquidated { (open_row - k + 1, open_row) } else { (open_row, open_row + k - 1) };
                    if row >= lo - 1 && row <= hi + 1 {
                        if train { hit_train_n += ev.qty } else { hit_test_n += ev.qty }
                    }
                }
            }
        }
        m.step(&input.bars[i], false);
    }
    let fin = |c: &mut CalibScore, hit: f64| c.hit = if c.qty > 0.0 { hit / c.qty } else { 0.0 };
    fin(&mut out.train_model, hit_train_m);
    fin(&mut out.test_model, hit_test_m);
    fin(&mut out.train_near, hit_train_n);
    fin(&mut out.test_near, hit_test_n);
    out.train_rank.rank = if out.train_rank.qty > 0.0 { rank_train / out.train_rank.qty } else { 0.0 };
    out.test_rank.rank = if out.test_rank.qty > 0.0 { rank_test / out.test_rank.qty } else { 0.0 };
    out
}

pub fn calibrate(input: &LiqInput, base: &LiqParams, events: &[LiqEvent], top_share: f64) -> Calibration {
    let mut c = Calibration { best: calibration_leverages(), ..Default::default() };
    if input.bars.is_empty() || input.grid.rows <= 0 {
        return c;
    }
    // the liquidations within the bars (after the first one: they need a column before them)
    let from = if input.open_ms.len() > 1 { input.open_ms[1] } else { i64::MAX };
    let to = input.open_ms.last().copied().unwrap_or(0) + input.bar_ms;
    let mut ev: Vec<LiqEvent> = events.iter().filter(|e| e.time_ms >= from && e.time_ms < to).copied().collect();
    ev.sort_by_key(|e| e.time_ms);
    c.events_in_range = ev.len() as i32;
    if ev.len() < 30 {
        return c;
    }
    let cut = ev[ev.len() * 2 / 3].time_ms;
    let score = |mix: &Vec<(f64, f64)>| {
        let mut p = base.clone();
        p.leverages = mix.clone();
        score_stream(input, &p, &ev, cut, top_share)
    };
    let def = score(&calibration_leverages());
    c.train_default = def.train_model;
    c.test_default = def.test_model;
    c.rank_train_default = def.train_rank.rank;
    c.rank_test_default = def.test_rank.rank;
    let all = calibration_mixes();
    c.candidates = all.len() as i32;
    // the mixes are independent: scored over the cores, then read in their order, so the tie rule is unchanged
    let scored: Vec<parking_lot::Mutex<Option<StreamScores>>> = all.iter().map(|_| parking_lot::Mutex::new(None)).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).min(all.len().max(1));
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(m) = all.get(i) else { break };
                *scored[i].lock() = Some(score(m));
            });
        }
    });
    let mut best_rank = -1.0;
    let mut best_s = StreamScores::default();
    for (m, s) in all.iter().zip(scored) {
        let s = s.into_inner().unwrap_or_default();
        if s.train_rank.rank > best_rank + 1e-12 {
            // ties: the first one tried keeps it
            best_rank = s.train_rank.rank;
            c.best = m.clone();
            best_s = s;
        }
    }
    c.train_best = best_s.train_model;
    c.test_best = best_s.test_model;
    c.rank_train_best = best_s.train_rank.rank;
    c.rank_test_best = best_s.test_rank.rank;
    c.ok = true;
    c
}

#[cfg(test)]
mod tests {
    // tests/charts/core/liqcalibration_tests.cpp and futuresdata_tests.cpp (forceOrder)
    use super::*;

    const NAN: f64 = f64::NAN;
    fn lb(o: f64, h: f64, l: f64, c: f64, v: f64, oi: f64, ratio: f64) -> LiqBar { LiqBar { open: o, high: h, low: l, close: c, volume: v, oi, ratio } }
    fn ev(t: i64, price: f64, qty: f64, long: bool) -> LiqEvent { LiqEvent { time_ms: t, price, qty, long_liquidated: long } }

    #[test]
    fn score_counts_dense_rows_of_the_bar_before() {
        let p = LiqParams { leverages: vec![(10.0, 1.0)], ..Default::default() };
        let mut m = LiquidationModel::new(LiqGrid { price_low: 49.5, row_height: 1.0, rows: 100 }, p);
        m.step(&lb(100.0, 100.0, 100.0, 100.0, 1e9, 1000.0, NAN), true);
        m.step(&lb(100.0, 100.0, 100.0, 100.0, 1e9, 1100.0, NAN), true);
        m.step(&lb(100.0, 100.0, 100.0, 100.0, 1e9, 1100.0, NAN), true);
        let open = [0i64, 60000, 120000];
        let evs = [ev(130000, 90.2, 2.0, true), ev(130000, 91.1, 1.0, true), ev(130000, 75.0, 3.0, true), ev(130000, 110.0, 4.0, false), ev(130000, 90.0, 5.0, false), ev(10000, 90.0, 7.0, true)];
        let s = score_model(&m, &open, 60000, &evs, 0.05);
        assert_eq!(s.events, 5);
        assert_eq!(s.qty, 15.0);
        assert!((s.hit - (2.0 + 1.0 + 4.0) / 15.0).abs() < 1e-12);
    }

    /// a market where everyone uses `truth`: bars of a random walk, open interest that only grows, and the liquidations
    /// that market's model produces (a deterministic generator instead of the C++ mt19937: same shape, own numbers)
    struct Market {
        input: LiqInput,
        events: Vec<LiqEvent>,
    }
    fn market(n: usize, truth: Vec<(f64, f64)>) -> Market {
        let mut seed: u64 = 3;
        let mut u = move || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 11) as f64) / ((1u64 << 53) as f64)
        };
        let grid = LiqGrid { price_low: 40000.0, row_height: 50.0, rows: 400 };
        let tp = LiqParams { leverages: truth, ..Default::default() };
        let mut m = LiquidationModel::new(grid, tp);
        // (the C++ test starts at 60 000 with its own generator; this walk starts mid-grid so it stays on the grid)
        let (mut p, mut oi) = (50000.0f64, 50000.0f64);
        let mut input = LiqInput { bar_ms: 3_600_000, grid, ..Default::default() };
        let mut events = vec![];
        for i in 0..n {
            // a normal-ish return of sd 0.6 % (sum of 12 uniforms)
            let z: f64 = (0..12).map(|_| u()).sum::<f64>() - 6.0;
            let close = p * (0.006 * z).exp();
            let (h, l) = (p.max(close) * (1.0 + 0.003 * u()), p.min(close) * (1.0 - 0.003 * u()));
            oi += 50.0 + 100.0 * u();
            let prev_oi = input.bars.last().map(|b| b.oi).unwrap_or(NAN);
            input.bars.push(lb(p, h, l, close, 1e9, oi, NAN));
            input.open_ms.push(i as i64 * 3_600_000);
            let mut probe = m.clone();
            probe.step(&lb(p, h, l, close, 0.0, if i > 0 { prev_oi } else { NAN }, NAN), false);
            if i > 0 {
                for r in 0..grid.rows as usize {
                    let (gl, gs) = (m.longs[r] - probe.longs[r], m.shorts[r] - probe.shorts[r]);
                    let price = grid.price_low + (r as f64 + 0.5) * grid.row_height;
                    if gl > 1e-9 {
                        events.push(ev(*input.open_ms.last().unwrap() + 1_800_000, price, gl, true));
                    }
                    if gs > 1e-9 {
                        events.push(ev(*input.open_ms.last().unwrap() + 1_800_000, price, gs, false));
                    }
                }
            }
            m.step(&lb(p, h, l, close, 1e9, oi, NAN), false);
            p = close;
        }
        Market { input, events }
    }

    #[test]
    fn calibration_finds_the_leverage_of_the_market() {
        let mk = market(500, vec![(25.0, 1.0)]);
        let (lo, hi) = mk.input.bars.iter().fold((f64::MAX, 0f64), |a, b| (a.0.min(b.low), a.1.max(b.high)));
        assert!(mk.events.len() > 60, "events {} range {lo} {hi}", mk.events.len());
        let c = calibrate(&mk.input, &LiqParams::default(), &mk.events, 0.05);
        assert!(c.ok);
        assert_eq!(c.candidates, 70);
        let w25 = c.best.iter().find(|l| l.0 == 25.0).map(|l| l.1).unwrap_or(0.0);
        assert!(w25 >= 0.5, "w25 {w25}");
        assert!(c.rank_test_best > c.rank_test_default);
        assert!(c.rank_test_best > 0.75, "rank {}", c.rank_test_best);
    }

    #[test]
    fn calibration_needs_30_liquidations() {
        let mk = market(60, vec![(25.0, 1.0)]);
        let few: Vec<LiqEvent> = mk.events.iter().take(10).copied().collect();
        let c = calibrate(&mk.input, &LiqParams::default(), &few, 0.05);
        assert!(!c.ok);
        assert_eq!(c.best.len(), calibration_leverages().len());
        assert_eq!(c.candidates, 0);
    }

    #[test]
    fn force_order_messages() {
        let (e, sym) = parse_force_order(br#"{"e":"forceOrder","E":1795030327233,"o":{"s":"BTCUSDT","S":"SELL","o":"LIMIT","f":"IOC","q":"0.367","p":"62520.00","ap":"62766.70","X":"FILLED","l":"0.367","z":"0.367","T":1795030327122,"ps":"BTCUSDT","st":1}}"#).unwrap();
        assert_eq!(sym, "BTCUSDT");
        assert_eq!(e.time_ms, 1795030327122);
        assert_eq!(e.price, 62766.70);
        assert_eq!(e.qty, 0.367);
        assert!(e.long_liquidated);
        let (e, _) = parse_force_order(br#"{"e":"forceOrder","o":{"s":"ETHUSDT","S":"BUY","p":"1800","ap":"0","z":"2","T":5}}"#).unwrap();
        assert!(!e.long_liquidated);
        assert_eq!(e.price, 1800.0);
        assert!(parse_force_order(br#"{"e":"forceOrder","o":{"s":"ETHUSDT","S":"BUY","p":"1800","ap":"0","z":"0","T":5}}"#).is_none());
        assert!(parse_force_order(br#"{"e":"aggTrade","o":{}}"#).is_none());
        assert!(parse_force_order(b"not json").is_none());
    }

    #[test]
    fn mixes_are_seventy_quarters() {
        let all = calibration_mixes();
        assert_eq!(all.len(), 70);
        for m in &all {
            assert!((m.iter().map(|l| l.1).sum::<f64>() - 1.0).abs() < 1e-12);
        }
    }
}

#[cfg(test)]
mod archive_tests {
    use super::*;
    #[test]
    fn archive_files() {
        let k = b"open_time,open,high,low,close,volume,close_time\n1700000060000,2,3,1,2.5,10,1\n1700000000000,1,2,0.5,1.5,5,1\n";
        let bars = parse_archive_klines(k);
        assert_eq!(bars.len(), 2);
        assert_eq!(bars[0].time, 1_700_000_000);
        assert_eq!(bars[1].close, 2.5);
        let m = b"create_time,symbol,sum_open_interest,sum_open_interest_value,a,b,count_long_short_ratio,c\n\
2024-01-01 00:05:00,BTCUSD_PERP,100,5000000,1,1,1.5,1\n2024-01-01 00:00:00,BTCUSD_PERP,90,4500000,1,1,,1\n2024-01-01 00:05:00,BTCUSD_PERP,100,5000000,1,1,1.5,1\n";
        let (oi, ratios) = parse_archive_metrics(m);
        assert_eq!(oi.len(), 2);
        assert_eq!(oi[0].0, 1_704_067_200_000);
        assert_eq!(oi[1].1, 100.0);
        assert_eq!(ratios.len(), 1, "an empty ratio (COIN-M) is left out");
        assert!((ratios[0].2 - 0.6).abs() < 1e-12);
        let l = b"time,side,order_type,time_in_force,original_quantity,price,average_price,order_status,last_fill_quantity,accumulated_fill_quantity\n\
1700000000000,SELL,LIMIT,IOC,3,100,99,FILLED,3,3\n1700000000000,SELL,LIMIT,IOC,3,100,99,FILLED,3,3\n1700000001000,BUY,LIMIT,IOC,2,101,0,FILLED,2,2\n1700000002000,BUY,LIMIT,IOC,2,101,0,EXPIRED,0,0\n";
        let ev = parse_archive_liquidations(l);
        assert_eq!(ev.len(), 2, "a line repeated is kept once, an unfilled order left out");
        assert!(ev[0].long_liquidated && ev[0].price == 99.0 && ev[0].qty == 3.0);
        assert!(!ev[1].long_liquidated && ev[1].price == 101.0, "no average price: the order's price");
    }
}
