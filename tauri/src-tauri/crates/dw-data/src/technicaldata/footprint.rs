//! Data › Technical data, footprint history (port of src/technicaldata/FootprintArchive): years of 1-minute footprint
//! (buyer / seller volume per price level) built from Binance's public trade archives (data.binance.vision, one zip of
//! CSV per day and market). Pure: no network, no database.
//!
//! User's choices (2026-11-20):
//!   - price levels are fractions of the price, not dollars: level k covers [g^k, g^(k+1)) with g = 1.0001 (1 basis
//!     point), the same grid for every minute, day and year, so minutes add up level by level;
//!   - both markets: spot and the USD-M perpetual.
//! A minute: open / high / low / close of its trades, aggressive buy and sell volume (exact sums), aggregate trades, the
//! first and last aggregate trade ids, and its levels from the lowest traded one to the highest (untraded ones inside
//! are 0 × 0): bid = volume of aggressive SELLS there, ask = aggressive BUYS, as the live footprint defines them.
//! The archives: spot "id,price,qty,first,last,time,isBuyerMaker,isBestMatch", no header, time in microseconds since
//! 2025 (milliseconds before), True / False; USD-M a header line, time in milliseconds, true / false. Every file is one
//! CSV in a zip (deflate), with a .CHECKSUM (sha256) beside it.
use chrono::{NaiveDate, TimeZone};
use dw_charts::core::flow::footprint::{analyze, FootprintCandle, FootprintCell, FootprintParams, FootprintView, BUY_IMBALANCE, SELL_IMBALANCE};
use dw_charts::core::flow::ticks::{parse_decimal_prefix, TickScale};
use dw_charts::core::flow::trades::Side;
use std::io::{Read, Write};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Venue {
    Spot,
    Perp,
}
pub fn venue_id(v: Venue) -> &'static str {
    if v == Venue::Spot {
        "spot"
    } else {
        "perp"
    }
}
pub fn venue_from_id(id: &str) -> Option<Venue> {
    match id {
        "spot" => Some(Venue::Spot),
        "perp" => Some(Venue::Perp),
        _ => None,
    }
}
fn archive_path(v: Venue, symbol: &str, day: NaiveDate) -> String {
    format!(
        "https://data.binance.vision/data/{}/daily/aggTrades/{symbol}/{symbol}-aggTrades-{}.zip",
        if v == Venue::Spot { "spot" } else { "futures/um" },
        day.format("%Y-%m-%d")
    )
}
/// data/spot/daily/aggTrades/BTCUSDT/BTCUSDT-aggTrades-2026-11-18.zip, data/futures/um/daily/aggTrades/…
pub fn daily_url(v: Venue, symbol: &str, day: NaiveDate) -> String {
    archive_path(v, symbol, day)
}
pub fn checksum_url(v: Venue, symbol: &str, day: NaiveDate) -> String {
    archive_path(v, symbol, day) + ".CHECKSUM"
}
/// The first day each market has an archive (BTCUSDT: spot 2017-08-17, USD-M 2019-12-31).
pub fn first_day(v: Venue, _symbol: &str) -> NaiveDate {
    if v == Venue::Spot {
        NaiveDate::from_ymd_opt(2017, 8, 17).unwrap()
    } else {
        NaiveDate::from_ymd_opt(2019, 12, 31).unwrap()
    }
}

// ------------------------------------------------------------------------------------------------ grid
pub const GROWTH: f64 = 1.0001;
fn ln_g() -> f64 {
    GROWTH.ln()
}
/// floor(ln p / ln g); price > 0
pub fn level_of(price: f64) -> i32 {
    if !(price > 0.0) {
        return 0;
    }
    (price.ln() / ln_g()).floor() as i32
}
/// g^k, the level's lowest price
pub fn level_low(k: i32) -> f64 {
    (k as f64 * ln_g()).exp()
}
/// the level's middle price
pub fn level_mid(k: i32) -> f64 {
    ((k as f64 + 0.5) * ln_g()).exp()
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Level {
    pub bid: f32,
    pub ask: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Minute {
    /// open time, Unix seconds UTC (a multiple of 60)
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
    /// level of levels[0]
    pub base: i32,
    /// dense, ascending price
    pub levels: Vec<Level>,
}
impl Minute {
    pub fn volume(&self) -> f64 {
        self.buy + self.sell
    }
    pub fn delta(&self) -> f64 {
        self.buy - self.sell
    }
}

/// Adds b to a (same minute or not: the later one's close, the earlier one's open): a longer bar, level by level.
pub fn merge(a: &mut Minute, b: &Minute) {
    if b.trades == 0 && b.levels.is_empty() {
        return;
    }
    if a.trades == 0 && a.levels.is_empty() {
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
    if b.levels.is_empty() {
        return;
    }
    let lo = if a.levels.is_empty() { b.base } else { a.base.min(b.base) };
    let hi = if a.levels.is_empty() { b.base + b.levels.len() as i32 - 1 } else { (a.base + a.levels.len() as i32 - 1).max(b.base + b.levels.len() as i32 - 1) };
    if a.levels.is_empty() || lo != a.base || hi != a.base + a.levels.len() as i32 - 1 {
        let mut grown = vec![Level::default(); (hi - lo + 1) as usize];
        for (i, l) in a.levels.iter().enumerate() {
            grown[(a.base - lo) as usize + i] = *l;
        }
        a.levels = grown;
        a.base = lo;
    }
    for (i, l) in b.levels.iter().enumerate() {
        let x = &mut a.levels[(b.base - a.base) as usize + i];
        x.bid += l.bid;
        x.ask += l.ask;
    }
}

// ------------------------------------------------------------------------------------------------ CSV
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AggTrade {
    pub id: i64,
    pub price: f64,
    pub qty: f64,
    pub time_ms: i64,
    /// true: the seller was the aggressor
    pub buyer_maker: bool,
}

/// The CSV of either market, fed in pieces of any size (a line may span two). Header and blank lines are skipped; a
/// line that can't be read counts in bad() and is skipped.
pub struct CsvReader<F: FnMut(&AggTrade)> {
    sink: F,
    carry: Vec<u8>,
    lines: i64,
    bad: i64,
}
impl<F: FnMut(&AggTrade)> CsvReader<F> {
    pub fn new(sink: F) -> Self {
        CsvReader { sink, carry: vec![], lines: 0, bad: 0 }
    }
    pub fn lines(&self) -> i64 {
        self.lines
    }
    pub fn bad(&self) -> i64 {
        self.bad
    }
    pub fn feed(&mut self, mut p: &[u8]) {
        while !p.is_empty() {
            let Some(nl) = p.iter().position(|&c| c == b'\n') else {
                self.carry.extend_from_slice(p);
                return;
            };
            if !self.carry.is_empty() {
                self.carry.extend_from_slice(&p[..nl]);
                let line = std::mem::take(&mut self.carry);
                self.line(&line);
            } else {
                self.line(&p[..nl]);
            }
            p = &p[nl + 1..];
        }
    }
    /// the last line, when the file does not end with a newline
    pub fn finish(&mut self) {
        if !self.carry.is_empty() {
            let line = std::mem::take(&mut self.carry);
            self.line(&line);
        }
    }
    fn line(&mut self, mut l: &[u8]) {
        if l.last() == Some(&b'\r') {
            l = &l[..l.len() - 1];
        }
        if l.is_empty() {
            return;
        }
        if !l[0].is_ascii_digit() {
            return; // the header line (USD-M), or anything that isn't a trade
        }
        self.lines += 1;
        // id,price,qty,first,last,time,isBuyerMaker[,isBestMatch]
        let f: Vec<&[u8]> = l.splitn(9, |&c| c == b',').take(8).collect();
        if f.len() < 7 {
            self.bad += 1;
            return;
        }
        let whole = |s: &[u8]| -> Option<i64> {
            let (d, used) = parse_decimal_prefix(s);
            if !d.ok || d.exp != 0 || used != s.len() {
                return None;
            }
            Some(d.mant)
        };
        let real = |s: &[u8]| -> Option<f64> {
            let (d, used) = parse_decimal_prefix(s);
            if !d.ok || used != s.len() {
                return None;
            }
            Some(d.to_f64())
        };
        let (Some(id), Some(price), Some(qty), Some(time)) = (whole(f[0]), real(f[1]), real(f[2]), whole(f[5])) else {
            self.bad += 1;
            return;
        };
        if !(price > 0.0) || qty < 0.0 {
            self.bad += 1;
            return;
        }
        // microseconds (spot since 2025) or milliseconds
        let time_ms = if time > 100_000_000_000_000 { time / 1000 } else { time };
        let b = f[6];
        let c = b.first().map(|c| c | 0x20).unwrap_or(0);
        let buyer_maker = if b.len() == 4 && c == b't' {
            true
        } else if b.len() == 5 && c == b'f' {
            false
        } else {
            self.bad += 1;
            return;
        };
        (self.sink)(&AggTrade { id, price, qty, time_ms, buyer_maker });
    }
}

/// The one file of a zip (Binance's archives), inflated as it is read: out gets the bytes in pieces. Checks the entry's
/// CRC-32 (from its header, or the data descriptor after it).
pub fn inflate_zip(zip: &[u8], mut out: impl FnMut(&[u8])) -> Result<(), String> {
    let le16 = |p: &[u8]| u16::from_le_bytes([p[0], p[1]]) as usize;
    let le32 = |p: &[u8]| u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
    let n = zip.len();
    if n < 30 || le32(zip) != 0x0403_4b50 {
        return Err("not a zip file".into());
    }
    let flags = le16(&zip[6..]);
    let method = le16(&zip[8..]);
    let mut crc = le32(&zip[14..]);
    let csize = le32(&zip[18..]) as usize;
    let start = 30 + le16(&zip[26..]) + le16(&zip[28..]);
    if start > n {
        return Err("truncated zip".into());
    }
    let mut running = crc32fast::Hasher::new();
    let used: usize;
    if method == 0 {
        if flags & 8 != 0 {
            return Err("stored entry of unknown size".into());
        }
        if start + csize > n {
            return Err("truncated zip".into());
        }
        running.update(&zip[start..start + csize]);
        out(&zip[start..start + csize]);
        used = csize;
    } else if method == 8 {
        let mut d = flate2::Decompress::new(false);
        let mut buf = vec![0u8; 1 << 16];
        let mut pos = start;
        loop {
            let before_in = d.total_in();
            let before_out = d.total_out();
            let st = d.decompress(&zip[pos..], &mut buf, flate2::FlushDecompress::None).map_err(|e| format!("corrupt zip data (inflate {e})"))?;
            let took = (d.total_in() - before_in) as usize;
            let made = (d.total_out() - before_out) as usize;
            pos += took;
            if made > 0 {
                running.update(&buf[..made]);
                out(&buf[..made]);
            }
            match st {
                flate2::Status::StreamEnd => break,
                _ => {
                    if took == 0 && made == 0 {
                        return Err("truncated zip".into());
                    }
                }
            }
        }
        used = pos - start;
    } else {
        return Err(format!("zip method {method} not supported"));
    }
    if flags & 8 != 0 {
        // the CRC comes after the data, in a descriptor (its signature optional)
        let mut q = start + used;
        if q + 4 <= n && le32(&zip[q..]) == 0x0807_4b50 {
            q += 4;
        }
        if q + 4 > n {
            return Err("truncated zip".into());
        }
        crc = le32(&zip[q..]);
    }
    if running.finalize() != crc {
        return Err("zip CRC mismatch".into());
    }
    Ok(())
}

/// The minutes of one UTC day, from its trades in file order (ascending ids).
pub struct DayBuilder {
    day: i64,
    minutes: Vec<Minute>,
    cur: Vec<(i32, f64, f64)>,
    trades: i64,
    outside: i64,
    id_gaps: i64,
    last_id: i64,
}
impl DayBuilder {
    pub fn new(day_start: i64) -> DayBuilder {
        DayBuilder { day: day_start, minutes: vec![], cur: vec![], trades: 0, outside: 0, id_gaps: 0, last_id: -1 }
    }
    pub fn trades(&self) -> i64 {
        self.trades
    }
    /// trades dated outside the day (none expected)
    pub fn outside(&self) -> i64 {
        self.outside
    }
    /// aggregate ids missing between two trades (none expected)
    pub fn id_gaps(&self) -> i64 {
        self.id_gaps
    }
    fn flush_levels(cur: &mut Vec<(i32, f64, f64)>, m: &mut Minute) {
        if cur.is_empty() {
            return;
        }
        let lo = cur.iter().map(|a| a.0).min().unwrap();
        let hi = cur.iter().map(|a| a.0).max().unwrap();
        m.base = lo;
        m.levels = vec![Level::default(); (hi - lo + 1) as usize];
        for a in cur.iter() {
            m.levels[(a.0 - lo) as usize] = Level { bid: a.1 as f32, ask: a.2 as f32 };
        }
        cur.clear();
    }
    pub fn add(&mut self, t: &AggTrade) {
        let sec = if t.time_ms >= 0 { t.time_ms / 1000 } else { -((-t.time_ms + 999) / 1000) };
        if sec < self.day || sec >= self.day + 86400 {
            self.outside += 1;
            return;
        }
        let minute = sec - ((sec - self.day) % 60);
        if self.last_id >= 0 && t.id > self.last_id + 1 {
            self.id_gaps += t.id - self.last_id - 1;
        }
        self.last_id = self.last_id.max(t.id);
        self.trades += 1;
        if self.minutes.last().map(|m| m.t != minute).unwrap_or(true) {
            if let Some(last) = self.minutes.last_mut() {
                if minute < last.t {
                    self.outside += 1; // out of order in the file: never seen
                    return;
                }
                Self::flush_levels(&mut self.cur, last);
            }
            self.minutes.push(Minute { t: minute, open: t.price, high: t.price, low: t.price, close: t.price, first_id: t.id, last_id: t.id, ..Default::default() });
        }
        let m = self.minutes.last_mut().unwrap();
        m.high = m.high.max(t.price);
        m.low = m.low.min(t.price);
        m.close = t.price;
        m.last_id = t.id;
        m.trades += 1;
        if t.buyer_maker {
            m.sell += t.qty;
        } else {
            m.buy += t.qty;
        }
        // the levels of a minute: a few dozen at most; adding to the last one used first (trades come in runs)
        let k = level_of(t.price);
        let idx = match self.cur.iter().rposition(|x| x.0 == k) {
            Some(i) => i,
            None => {
                self.cur.push((k, 0.0, 0.0));
                self.cur.len() - 1
            }
        };
        if t.buyer_maker {
            self.cur[idx].1 += t.qty;
        } else {
            self.cur[idx].2 += t.qty;
        }
    }
    /// ascending time; only minutes with trades
    pub fn finish(mut self) -> (Vec<Minute>, i64, i64, i64) {
        if let Some(last) = self.minutes.last_mut() {
            Self::flush_levels(&mut self.cur, last);
        }
        (self.minutes, self.trades, self.outside, self.id_gaps)
    }
}

#[derive(Clone, Debug, Default)]
pub struct DayResult {
    pub minutes: Vec<Minute>,
    pub trades: i64,
    pub bad: i64,
    pub outside: i64,
    pub id_gaps: i64,
    /// empty when the day was read
    pub error: String,
}
pub fn day_start(day: NaiveDate) -> i64 {
    chrono::Utc.from_utc_datetime(&day.and_hms_opt(0, 0, 0).unwrap()).timestamp()
}
/// A downloaded archive → its minutes (the zip inflated as it is parsed: the CSV never sits in memory whole).
pub fn build_day(zip: &[u8], day: NaiveDate) -> DayResult {
    let mut r = DayResult::default();
    let mut b = DayBuilder::new(day_start(day));
    let bad;
    {
        let mut csv = CsvReader::new(|t: &AggTrade| b.add(t));
        if let Err(e) = inflate_zip(zip, |p| csv.feed(p)) {
            r.error = e;
            return r;
        }
        csv.finish();
        bad = csv.bad();
    }
    let (minutes, trades, outside, id_gaps) = b.finish();
    r.minutes = minutes;
    r.trades = trades;
    r.bad = bad;
    r.outside = outside;
    r.id_gaps = id_gaps;
    if r.trades == 0 {
        r.error = "no trades in the file".into();
    }
    r
}
/// The sha256 a .CHECKSUM file gives ("<hex>  <name>"), lower case; empty if none.
pub fn checksum_of(file: &[u8]) -> String {
    let s = String::from_utf8_lossy(file).trim().to_string();
    let hex = s.split(' ').next().unwrap_or("").to_lowercase();
    if hex.len() != 64 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return String::new();
    }
    hex
}

// ------------------------------------------------------------------------------------------------ storage
/// Qt's qCompress: the uncompressed size (4 bytes, big-endian) then a zlib stream.
pub fn q_compress(raw: &[u8]) -> Vec<u8> {
    let mut out = (raw.len() as u32).to_be_bytes().to_vec();
    let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(9));
    let _ = e.write_all(raw);
    out.extend(e.finish().unwrap_or_default());
    out
}
pub fn q_uncompress(blob: &[u8]) -> Vec<u8> {
    if blob.len() < 4 {
        return vec![];
    }
    let expected = u32::from_be_bytes([blob[0], blob[1], blob[2], blob[3]]) as usize;
    let mut d = flate2::read::ZlibDecoder::new(&blob[4..]);
    let mut out = Vec::with_capacity(expected.min(64 << 20));
    if d.read_to_end(&mut out).is_err() {
        return vec![];
    }
    out
}

/// v1, little-endian: "FPD1", u32 n, then each column for all minutes: u16 minute of day, f64 open, high, low, close,
/// buy, sell, u32 trades, i64 first id, u32 last − first, i32 base, u16 levels; then per minute its bids then its asks
/// (f32). Compressed as Qt's qCompress.
pub fn encode_day(ms: &[Minute]) -> Vec<u8> {
    let levels: usize = ms.iter().map(|m| m.levels.len()).sum();
    let mut b: Vec<u8> = Vec::with_capacity(8 + ms.len() * 72 + levels * 8);
    b.extend_from_slice(b"FPD1");
    b.extend_from_slice(&(ms.len() as u32).to_le_bytes());
    for m in ms {
        b.extend_from_slice(&((m.t.rem_euclid(86400) / 60) as u16).to_le_bytes());
    }
    for f in [|m: &Minute| m.open, |m: &Minute| m.high, |m: &Minute| m.low, |m: &Minute| m.close, |m: &Minute| m.buy, |m: &Minute| m.sell] {
        for m in ms {
            b.extend_from_slice(&f(m).to_le_bytes());
        }
    }
    for m in ms {
        b.extend_from_slice(&m.trades.to_le_bytes());
    }
    for m in ms {
        b.extend_from_slice(&m.first_id.to_le_bytes());
    }
    for m in ms {
        b.extend_from_slice(&((m.last_id - m.first_id) as u32).to_le_bytes());
    }
    for m in ms {
        b.extend_from_slice(&m.base.to_le_bytes());
    }
    for m in ms {
        b.extend_from_slice(&(m.levels.len().min(65535) as u16).to_le_bytes());
    }
    for m in ms {
        let n = m.levels.len().min(65535);
        for l in &m.levels[..n] {
            b.extend_from_slice(&l.bid.to_le_bytes());
        }
        for l in &m.levels[..n] {
            b.extend_from_slice(&l.ask.to_le_bytes());
        }
    }
    q_compress(&b)
}

struct Reader<'a> {
    p: &'a [u8],
    ok: bool,
}
impl<'a> Reader<'a> {
    fn take<const N: usize>(&mut self) -> [u8; N] {
        if self.p.len() < N {
            self.ok = false;
            self.p = &[];
            return [0; N];
        }
        let mut a = [0u8; N];
        a.copy_from_slice(&self.p[..N]);
        self.p = &self.p[N..];
        a
    }
    fn u16(&mut self) -> u16 {
        u16::from_le_bytes(self.take::<2>())
    }
    fn u32(&mut self) -> u32 {
        u32::from_le_bytes(self.take::<4>())
    }
    fn i32(&mut self) -> i32 {
        i32::from_le_bytes(self.take::<4>())
    }
    fn i64(&mut self) -> i64 {
        i64::from_le_bytes(self.take::<8>())
    }
    fn f64(&mut self) -> f64 {
        f64::from_le_bytes(self.take::<8>())
    }
    fn f32(&mut self) -> f32 {
        f32::from_le_bytes(self.take::<4>())
    }
}

pub fn decode_day(blob: &[u8], day_start: i64) -> Option<Vec<Minute>> {
    let raw = q_uncompress(blob);
    if raw.len() < 8 || &raw[..4] != b"FPD1" {
        return None;
    }
    let mut r = Reader { p: &raw[4..], ok: true };
    let n = r.u32() as usize;
    if !r.ok || n > 1440 {
        return None;
    }
    let mut out = vec![Minute::default(); n];
    for m in out.iter_mut() {
        m.t = day_start + r.u16() as i64 * 60;
    }
    for m in out.iter_mut() {
        m.open = r.f64();
    }
    for m in out.iter_mut() {
        m.high = r.f64();
    }
    for m in out.iter_mut() {
        m.low = r.f64();
    }
    for m in out.iter_mut() {
        m.close = r.f64();
    }
    for m in out.iter_mut() {
        m.buy = r.f64();
    }
    for m in out.iter_mut() {
        m.sell = r.f64();
    }
    for m in out.iter_mut() {
        m.trades = r.u32();
    }
    for m in out.iter_mut() {
        m.first_id = r.i64();
    }
    for m in out.iter_mut() {
        m.last_id = m.first_id + r.u32() as i64;
    }
    for m in out.iter_mut() {
        m.base = r.i32();
    }
    for m in out.iter_mut() {
        m.levels = vec![Level::default(); r.u16() as usize];
    }
    if !r.ok {
        return None;
    }
    for m in out.iter_mut() {
        for l in m.levels.iter_mut() {
            l.bid = r.f32();
        }
        for l in m.levels.iter_mut() {
            l.ask = r.f32();
        }
    }
    if !r.ok || !r.p.is_empty() {
        return None;
    }
    Some(out)
}

// ------------------------------------------------------------------------------------------------ reading
/// The minute as a footprint candle whose "ticks" are its levels (1 bp each): analyze() then gives its rows, POC,
/// diagonal imbalances and stacks on the basis-point grid.
pub fn level_candle(m: &Minute) -> FootprintCandle {
    FootprintCandle {
        start_ms: m.t * 1000,
        cells: m
            .levels
            .iter()
            .enumerate()
            .filter(|(_, l)| l.bid > 0.0 || l.ask > 0.0)
            .map(|(i, l)| FootprintCell { ticks: m.base as i64 + i as i64, bid: l.bid as f64, ask: l.ask as f64 })
            .collect(),
        open: level_of(m.open) as i64,
        high: level_of(m.high) as i64,
        low: level_of(m.low) as i64,
        close: level_of(m.close) as i64,
        open_id: m.first_id,
        close_id: m.last_id,
        bid_volume: m.sell,
        ask_volume: m.buy,
        trades: m.trades as i64,
        ..Default::default()
    }
}
/// The minute on a market's own tick grid, for the Charts footprint: each level at the tick nearest its middle price,
/// kept inside the bar's low / high.
pub fn tick_candle(m: &Minute, ticks: &TickScale) -> FootprintCandle {
    let mut c = FootprintCandle {
        start_ms: m.t * 1000,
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
    for (i, l) in m.levels.iter().enumerate() {
        if !(l.bid > 0.0 || l.ask > 0.0) {
            continue;
        }
        let t = ticks.ticks_of_f64(level_mid(m.base + i as i32)).clamp(c.low, c.low.max(c.high));
        match c.cells.last_mut() {
            Some(last) if last.ticks == t => {
                last.bid += l.bid as f64;
                last.ask += l.ask as f64;
            }
            _ => c.cells.push(FootprintCell { ticks: t, bid: l.bid as f64, ask: l.ask as f64 }),
        }
    }
    c
}

/// What a minute (or a merged bar) shows, on the basis-point levels. Prices are the levels' middles.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub levels: i32,
    /// the level with the most volume (ties: the lowest)
    pub poc: f64,
    pub poc_volume: f64,
    /// value area: 70 % of the volume around the POC (the larger neighbour first)
    pub va_low: f64,
    pub va_high: f64,
    /// diagonal, ratio 3 (as the Charts footprint)
    pub buy_imbalances: i32,
    pub sell_imbalances: i32,
    /// 3 or more in a row
    pub buy_stacks: i32,
    pub sell_stacks: i32,
}
pub fn stats_of(m: &Minute) -> Stats {
    stats_with(m, 0.70, &FootprintParams::default())
}
pub fn stats_with(m: &Minute, value_area: f64, p: &FootprintParams) -> Stats {
    let mut s = Stats { levels: m.levels.len() as i32, ..Default::default() };
    if m.levels.is_empty() {
        return s;
    }
    let mut v = FootprintView::default();
    analyze(&level_candle(m), p, &mut v);
    for r in &v.rows {
        s.buy_imbalances += (r.flags & BUY_IMBALANCE != 0) as i32;
        s.sell_imbalances += (r.flags & SELL_IMBALANCE != 0) as i32;
    }
    for st in &v.stacks {
        if st.side == Side::Buy {
            s.buy_stacks += 1;
        } else {
            s.sell_stacks += 1;
        }
    }
    // POC and value area on the dense levels
    let vol = |i: usize| m.levels[i].bid as f64 + m.levels[i].ask as f64;
    let mut poc = 0usize;
    let mut total = 0.0;
    for i in 0..m.levels.len() {
        total += vol(i);
        if vol(i) > vol(poc) {
            poc = i;
        }
    }
    s.poc = level_mid(m.base + poc as i32);
    s.poc_volume = vol(poc);
    let (mut lo, mut hi) = (poc, poc);
    let mut inside = vol(poc);
    while inside < value_area * total && (lo > 0 || hi + 1 < m.levels.len()) {
        let down = if lo > 0 { vol(lo - 1) } else { -1.0 };
        let up = if hi + 1 < m.levels.len() { vol(hi + 1) } else { -1.0 };
        if up >= down {
            hi += 1;
            inside += vol(hi);
        } else {
            lo -= 1;
            inside += vol(lo);
        }
    }
    s.va_low = level_low(m.base + lo as i32);
    s.va_high = level_low(m.base + hi as i32 + 1);
    s
}
