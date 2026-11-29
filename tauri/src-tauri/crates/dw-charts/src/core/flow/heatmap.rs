//! Order flow, the liquidity heatmap's pure parts (the Qt app's src/charts/core/OrderBook, Heatmap, HeatmapStore's
//! encoding and HeatmapRender): the local order book and Binance's sync procedure, the sampler that turns the book into
//! fixed columns of 512 price rows, the 16-bit quantity codes and the 1064-byte records (the same bytes as the Qt
//! app's .dwhm files), and the rasterisation of records into pixels with a palette and an automatic contrast.
use std::collections::BTreeMap;

// ------------------------------------------------------------------------------------------------ order book
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BookLevel {
    pub ticks: i64,
    pub qty: f64,
}

/// Quantities per price in ticks, bids and asks (a sorted map per side: a 5000-level snapshot and 10 updates a second).
#[derive(Default)]
pub struct OrderBook {
    pub bids: BTreeMap<i64, f64>,
    pub asks: BTreeMap<i64, f64>,
}
impl OrderBook {
    pub fn clear(&mut self) {
        self.bids.clear();
        self.asks.clear();
    }
    /// qty <= 0 removes the level.
    pub fn set(&mut self, bid: bool, ticks: i64, qty: f64) {
        let m = if bid { &mut self.bids } else { &mut self.asks };
        if qty > 0.0 {
            m.insert(ticks, qty);
        } else {
            m.remove(&ticks);
        }
    }
    pub fn best_bid(&self) -> Option<i64> { self.bids.keys().next_back().copied() }
    pub fn best_ask(&self) -> Option<i64> { self.asks.keys().next().copied() }
    pub fn crossed(&self) -> bool { matches!((self.best_bid(), self.best_ask()), (Some(b), Some(a)) if b >= a) }
    pub fn levels(&self) -> usize { self.bids.len() + self.asks.len() }
}

pub struct DepthDiff {
    pub first: i64,
    pub last: i64,
    /// futures: last update id of the previous event (-1 on spot)
    pub prev: i64,
    pub event_ms: i64,
    pub bids: Vec<BookLevel>,
    pub asks: Vec<BookLevel>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncResult { Applied, Buffered, Ignored, Gap, Synced, SnapshotTooOld }

/// Binance's procedure to build a correct local book from a REST snapshot and the WebSocket diffs.
///   spot     buffer events; a snapshot older than the first buffered event's U → another one; drop buffered events
///            with u <= lastUpdateId; then u <= L → ignore; U > L + 1 → gap; else apply, L = u.
///   futures  drop u < lastUpdateId; the first applied must have U <= lastUpdateId <= u; then pu must equal the
///            previous u. A crossed book is a gap too.
pub struct BookSync {
    pub futures: bool,
    pub synced: bool,
    last: i64,
    first: bool,
    buffer: Vec<DepthDiff>,
    pub gaps: i32,
}
impl BookSync {
    pub fn new(futures: bool) -> Self { BookSync { futures, synced: false, last: -1, first: true, buffer: vec![], gaps: 0 } }
    pub fn reset(&mut self, book: &mut OrderBook) {
        book.clear();
        self.synced = false;
        self.last = -1;
        self.first = true;
        self.buffer.clear();
    }
    pub fn buffered(&self) -> usize { self.buffer.len() }
    fn gap(&mut self, book: &mut OrderBook) -> SyncResult {
        self.gaps += 1;
        self.reset(book);
        SyncResult::Gap
    }
    fn apply(&mut self, e: &DepthDiff, book: &mut OrderBook) -> SyncResult {
        for l in &e.bids { book.set(true, l.ticks, l.qty) }
        for l in &e.asks { book.set(false, l.ticks, l.qty) }
        self.last = e.last;
        if book.crossed() {
            return self.gap(book);
        }
        SyncResult::Applied
    }
    pub fn on_event(&mut self, e: DepthDiff, book: &mut OrderBook) -> SyncResult {
        if !self.synced {
            if self.buffer.len() > 5000 {
                self.buffer.remove(0);
            }
            self.buffer.push(e);
            return SyncResult::Buffered;
        }
        self.step(&e, book)
    }
    fn step(&mut self, e: &DepthDiff, book: &mut OrderBook) -> SyncResult {
        if self.futures {
            if e.last < self.last {
                return SyncResult::Ignored;
            }
            if self.first {
                if !(e.first <= self.last && self.last <= e.last) {
                    if e.first > self.last { return self.gap(book) }
                    return SyncResult::Ignored;
                }
                self.first = false;
                return self.apply(e, book);
            }
            if e.prev != self.last {
                return self.gap(book);
            }
            return self.apply(e, book);
        }
        if e.last <= self.last {
            return SyncResult::Ignored;
        }
        if e.first > self.last + 1 {
            return self.gap(book);
        }
        self.apply(e, book)
    }
    pub fn on_snapshot(&mut self, last_update_id: i64, bids: &[BookLevel], asks: &[BookLevel], book: &mut OrderBook) -> SyncResult {
        if !self.futures {
            if let Some(f) = self.buffer.first() {
                if last_update_id < f.first {
                    return SyncResult::SnapshotTooOld;
                }
            }
        }
        book.clear();
        for l in bids { book.set(true, l.ticks, l.qty) }
        for l in asks { book.set(false, l.ticks, l.qty) }
        self.last = last_update_id;
        self.first = true;
        self.synced = true;
        let buf = std::mem::take(&mut self.buffer);
        for e in &buf {
            if self.step(e, book) == SyncResult::Gap {
                return SyncResult::Gap;
            }
        }
        SyncResult::Synced
    }
}

// ------------------------------------------------------------------------------------------------ columns
pub const ROWS: usize = 512;
pub const MISSING: u8 = 1;
pub const REANCHORED: u8 = 2;
const QMIN: f64 = 1e-8;
const STEPS_PER_DOUBLING: f64 = 512.0;

/// Code 0 = nothing resting; c >= 1 = 1e-8 × 2^((c − 1) / 512).
pub fn encode_qty(q: f64) -> u16 {
    if !(q > 0.0) {
        return 0;
    }
    (1.0 + (STEPS_PER_DOUBLING * (q / QMIN).log2()).round()).clamp(1.0, 65535.0) as u16
}
pub fn decode_qty(code: u16) -> f64 { if code == 0 { 0.0 } else { QMIN * ((code as f64 - 1.0) / STEPS_PER_DOUBLING).exp2() } }

/// A column as stored (DepthRecord): 1064 bytes.
#[derive(Clone)]
pub struct Record {
    pub time_ms: i64,
    pub base_ticks: i64,
    pub best_bid: i64,
    pub best_ask: i64,
    pub row_ticks: i32,
    pub flags: u8,
    pub codes: [u16; ROWS],
}
pub const RECORD_BYTES: usize = 4 * 8 + 4 + 4 + ROWS * 2;
impl Record {
    pub fn to_bytes(&self, o: &mut [u8]) {
        o[0..8].copy_from_slice(&self.time_ms.to_le_bytes());
        o[8..16].copy_from_slice(&self.base_ticks.to_le_bytes());
        o[16..24].copy_from_slice(&self.best_bid.to_le_bytes());
        o[24..32].copy_from_slice(&self.best_ask.to_le_bytes());
        o[32..36].copy_from_slice(&(self.row_ticks as u32).to_le_bytes());
        o[36] = self.flags;
        o[37] = 0;
        o[38] = 0;
        o[39] = 0;
        for (i, c) in self.codes.iter().enumerate() {
            o[40 + 2 * i..42 + 2 * i].copy_from_slice(&c.to_le_bytes());
        }
    }
    pub fn from_bytes(b: &[u8]) -> Record {
        let i64_at = |k: usize| i64::from_le_bytes(b[k..k + 8].try_into().unwrap());
        let mut codes = [0u16; ROWS];
        for (i, c) in codes.iter_mut().enumerate() {
            *c = u16::from_le_bytes([b[40 + 2 * i], b[41 + 2 * i]]);
        }
        Record { time_ms: i64_at(0), base_ticks: i64_at(8), best_bid: i64_at(16), best_ask: i64_at(24), row_ticks: u32::from_le_bytes(b[32..36].try_into().unwrap()) as i32, flags: b[36], codes }
    }
}

/// Book → column. The band of rows stays while the mid is in its middle half (consecutive columns line up), moves when
/// the price leaves it. Rows: given ticks, or Auto: about 2e-5 of the price, rounded to 1-2-5 × 10^k ticks.
#[derive(Default)]
pub struct DepthSampler {
    pub fixed_rows: i64,
    pub row_ticks: i64,
    pub base: i64,
    anchored: bool,
}
impl DepthSampler {
    pub fn auto_row_ticks(mid: i64) -> i64 {
        let want = (mid as f64 * 2e-5).max(1.0);
        let mut mag = 1i64;
        while mag <= 100_000_000 {
            for s in [1, 2, 5] {
                if (s * mag) as f64 >= want * 0.75 {
                    return s * mag;
                }
            }
            mag *= 10;
        }
        1_000_000_000
    }
    pub fn sample(&mut self, book: &OrderBook, synced: bool, time_ms: i64) -> Record {
        let mut out = Record { time_ms, base_ticks: self.base, best_bid: 0, best_ask: 0, row_ticks: self.row_ticks.max(1) as i32, flags: 0, codes: [0; ROWS] };
        let (bb, ba) = (book.best_bid(), book.best_ask());
        if !synced || (bb.is_none() && ba.is_none()) {
            out.flags |= MISSING;
            return out;
        }
        out.best_bid = bb.unwrap_or(0);
        out.best_ask = ba.unwrap_or(0);
        let mid = match (bb, ba) { (Some(b), Some(a)) => b + (a - b) / 2, (Some(b), None) => b, (None, Some(a)) => a, _ => 0 };
        if self.row_ticks == 0 {
            self.row_ticks = (if self.fixed_rows > 0 { self.fixed_rows } else { Self::auto_row_ticks(mid) }).clamp(1, 1_000_000_000);
        }
        let rt = self.row_ticks;
        let span = ROWS as i64 * rt;
        if !self.anchored || mid < self.base + span / 4 || mid >= self.base + 3 * span / 4 {
            self.base = mid.div_euclid(rt) * rt - (ROWS as i64 / 2) * rt;
            if self.anchored {
                out.flags |= REANCHORED;
            }
            self.anchored = true;
        }
        out.base_ticks = self.base;
        out.row_ticks = rt as i32;
        let (lo, hi) = (self.base, self.base + span - 1);
        let mut q = [0f64; ROWS];
        for (t, v) in book.bids.range(lo..=hi).chain(book.asks.range(lo..=hi)) {
            q[((t - lo) / rt) as usize] += *v;
        }
        // the Qt column holds floats, encoded on write: the same rounding
        for (c, v) in out.codes.iter_mut().zip(q.iter()) {
            *c = encode_qty(*v as f32 as f64);
        }
        out
    }
}

// ------------------------------------------------------------------------------------------------ rendering
/// Palettes: colour stops in increasing brightness, ARGB (the low end half transparent so the chart reads under it).
pub fn palette(which: &str) -> Vec<(f64, u32)> {
    match which {
        "Thermal" => vec![(0.0, 0x50200a3a), (0.30, 0xc06a1b9a), (0.60, 0xe0e0452c), (0.85, 0xf0f9c33c), (1.0, 0xfffffde0)],
        "Mono" => vec![(0.0, 0x40404040), (1.0, 0xffffffff)],
        _ => vec![(0.0, 0x5010204a), (0.25, 0xc0124a8c), (0.50, 0xe01ea7b8), (0.75, 0xf0f2c94c), (0.92, 0xffef6b2b), (1.0, 0xffffffff)],
    }
}
fn mix(a: u32, b: u32, t: f64) -> u32 {
    let ch = |s: u32| ((((a >> s) & 255) as f64 * (1.0 - t) + ((b >> s) & 255) as f64 * t).round() as u32) << s;
    ch(24) | ch(16) | ch(8) | ch(0)
}
pub const NO_DATA: u16 = 0;
pub const HATCH: u16 = 65535;

/// The low / high codes of the visible data: percentiles of the non-zero codes.
pub fn contrast_of(h: &[u32], low_pct: f64, high_pct: f64) -> (u16, u16) {
    let total: u64 = h.iter().skip(1).map(|&x| x as u64).sum();
    let (mut low, mut high) = (1u16, 65535u16);
    if total == 0 {
        return (low, high);
    }
    let lo = ((total - 1) as f64 * low_pct / 100.0).floor() as u64;
    let hi = ((total - 1) as f64 * high_pct / 100.0).floor() as u64;
    let mut seen = 0u64;
    let mut have_low = false;
    for (c, &n) in h.iter().enumerate().skip(1) {
        if n == 0 {
            continue;
        }
        let next = seen + n as u64;
        if !have_low && next > lo {
            low = c as u16;
            have_low = true;
        }
        if next > hi {
            high = c as u16;
            break;
        }
        seen = next;
    }
    if high <= low {
        high = (low as u32 + 512).min(65535) as u16;
    }
    (low, high)
}

/// The ramp's position of a code (None: transparent, below the low code), linear on quantities or on codes, bent by gamma.
pub fn ramp(code: u16, low: u16, high: u16, linear: bool, gamma: f64) -> Option<f64> {
    let low = low.max(1);
    let high = high.max(low + 1);
    if code < low || code == HATCH || code == 0 {
        return None;
    }
    let mut t = if linear { (decode_qty(code) - decode_qty(low)) / (decode_qty(high) - decode_qty(low)) } else { (code - low) as f64 / (high - low) as f64 };
    t = t.clamp(0.0, 1.0);
    if gamma > 0.0 && gamma != 1.0 {
        t = t.powf(gamma);
    }
    Some(t)
}
/// The colour (straight ARGB) at a ramp position, opacity applied.
pub fn colour_at(pal: &[(f64, u32)], t: f64, opacity: f64) -> u32 {
    let mut k = 1;
    while k + 1 < pal.len() && pal[k].0 < t {
        k += 1;
    }
    let (a, b) = (pal[k - 1], pal[k]);
    let u = if b.0 > a.0 { (t - a.0) / (b.0 - a.0) } else { 1.0 };
    let mut argb = mix(a.1, b.1, u.clamp(0.0, 1.0));
    let op = opacity.clamp(0.0, 1.0);
    if op < 1.0 {
        argb = ((((argb >> 24) as f64 * op).round() as u32) << 24) | (argb & 0xffffff);
    }
    argb
}

/// One pixel column → one code per pixel row (top to bottom): the records of its time slice (the largest when several),
/// the tick range of every pixel row (several price rows in one pixel: their largest, or their sum). NO_DATA where no
/// record covers the pixel, HATCH where the slice is only Missing records.
pub fn raster_codes(recs: &[&Record], row_top: &[i64], row_bottom: &[i64], sum: bool, out: &mut [u16]) {
    let any_data = recs.iter().any(|r| r.flags & MISSING == 0);
    for y in 0..out.len() {
        if recs.is_empty() {
            out[y] = NO_DATA;
            continue;
        }
        if !any_data {
            out[y] = HATCH;
            continue;
        }
        if y > 0 && row_top[y] == row_top[y - 1] && row_bottom[y] == row_bottom[y - 1] {
            out[y] = out[y - 1];
            continue;
        }
        let (mut best, mut best_sum, mut covered) = (0u16, 0f64, false);
        for r in recs {
            if r.flags & MISSING != 0 {
                continue;
            }
            let rt = (r.row_ticks as i64).max(1);
            let r0 = (row_bottom[y] - r.base_ticks).div_euclid(rt);
            let r1 = (row_top[y] - r.base_ticks).div_euclid(rt);
            if r1 < 0 || r0 >= ROWS as i64 {
                continue;
            }
            covered = true;
            let (a, z) = (r0.max(0) as usize, r1.min(ROWS as i64 - 1) as usize);
            if sum {
                best_sum = best_sum.max(r.codes[a..=z].iter().map(|&c| decode_qty(c)).sum());
            } else {
                best = best.max(*r.codes[a..=z].iter().max().unwrap());
            }
        }
        if sum {
            best = encode_qty(best_sum).min(HATCH - 1);
        }
        out[y] = if covered { best } else { NO_DATA };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn codes_round_trip_within_a_fraction() {
        for q in [1e-6, 0.5, 1.0, 3.25, 1234.5, 1e7] {
            let d = decode_qty(encode_qty(q));
            assert!((d - q).abs() / q < 0.0007, "{q} → {d}");
        }
        assert_eq!(encode_qty(0.0), 0);
    }
    #[test]
    fn record_bytes_round_trip() {
        let mut r = Record { time_ms: 1_700_000_000_123, base_ticks: -42, best_bid: 5, best_ask: 7, row_ticks: 100, flags: REANCHORED, codes: [0; ROWS] };
        r.codes[3] = 999;
        r.codes[511] = 65534;
        let mut b = vec![0u8; RECORD_BYTES];
        r.to_bytes(&mut b);
        assert_eq!(RECORD_BYTES, 1064);
        let s = Record::from_bytes(&b);
        assert_eq!((s.time_ms, s.base_ticks, s.best_bid, s.best_ask, s.row_ticks, s.flags), (r.time_ms, -42, 5, 7, 100, REANCHORED));
        assert_eq!(s.codes[3], 999);
        assert_eq!(s.codes[511], 65534);
    }
    #[test]
    fn spot_sync_and_gap() {
        let mut book = OrderBook::default();
        let mut s = BookSync::new(false);
        let ev = |u0: i64, u1: i64, bid: i64, q: f64| DepthDiff { first: u0, last: u1, prev: -1, event_ms: 0, bids: vec![BookLevel { ticks: bid, qty: q }], asks: vec![] };
        assert_eq!(s.on_event(ev(10, 12, 100, 1.0), &mut book), SyncResult::Buffered);
        assert_eq!(s.on_event(ev(13, 15, 101, 2.0), &mut book), SyncResult::Buffered);
        assert_eq!(s.on_snapshot(5, &[], &[], &mut book), SyncResult::SnapshotTooOld);
        assert_eq!(s.on_snapshot(12, &[BookLevel { ticks: 99, qty: 3.0 }], &[BookLevel { ticks: 200, qty: 1.0 }], &mut book), SyncResult::Synced);
        assert_eq!(book.best_bid(), Some(101), "the buffered event after the snapshot applied");
        assert_eq!(s.on_event(ev(14, 15, 102, 1.0), &mut book), SyncResult::Ignored);
        assert_eq!(s.on_event(ev(20, 21, 102, 1.0), &mut book), SyncResult::Gap);
        assert!(!s.synced);
    }
    #[test]
    fn sampler_rows_and_band() {
        let mut book = OrderBook::default();
        book.set(true, 6_000_000, 1.5);
        book.set(false, 6_000_001, 2.0);
        book.set(false, 6_000_300, 4.0);
        let mut s = DepthSampler::default();
        let r = s.sample(&book, true, 1000);
        assert_eq!(s.row_ticks, 100, "≈ 2e-5 of 6 000 000 ticks, 1-2-5 rounded");
        let row = |t: i64| ((t - r.base_ticks) / 100) as usize;
        assert!((decode_qty(r.codes[row(6_000_000)]) - 3.5).abs() < 0.01, "bid 1.5 + ask 2.0 in one row");
        assert!(r.codes[row(6_000_300)] > 0);
        assert_eq!(s.sample(&book, false, 1100).flags & MISSING, MISSING);
    }
}
