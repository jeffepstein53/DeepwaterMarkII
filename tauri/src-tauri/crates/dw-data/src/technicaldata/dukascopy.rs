//! Forex pairs of Data › Technical data (port of src/technicaldata/Dukascopy): the seven majors from Dukascopy's public
//! historical data feed (no key; https://datafeed.dukascopy.com, the files its own JForex platform reads), bid prices,
//! the trading day cut at 17:00 New York (five daily bars a week, the summer time of New York followed).
//!
//! Files (LZMA "alone" .bi5, rows of 24 bytes big-endian: seconds from the file's start, open, close, low, high as
//! integers of `point`, volume as a float; months are 0-based in the paths):
//!   <PAIR>/<YYYY>/<MM-1>/BID_candles_hour_1.bi5         one month of hour bars
//!   <PAIR>/<YYYY>/<MM-1>/<DD>/BID_candles_min_1.bi5     one UTC day of minute bars (published once the day is over)
//! Closed-market rows (weekend, holidays) come filled with the last price and no volume: left out. The 5m and 15m bars
//! are the day's minutes put together; 4h, 1D and 1W the stored hours put together, cut at 17:00 New York.
use super::types::Kline;
use chrono::{Datelike, Duration, NaiveDate, TimeZone, Timelike};
use chrono_tz::America::New_York;

pub struct Instrument {
    pub symbol: &'static str,
    pub base: &'static str,
    pub quote: &'static str,
    /// a price unit of the files: 1e-5, 1e-3 for the yen
    pub point: f64,
    /// about when Dukascopy's history starts
    pub first: (i32, u32, u32),
}
impl Instrument {
    pub fn first_day(&self) -> NaiveDate {
        NaiveDate::from_ymd_opt(self.first.0, self.first.1, self.first.2).unwrap()
    }
}
pub const PREFIX: &str = "DUKASCOPY:";

/// EURUSD GBPUSD USDJPY USDCHF AUDUSD USDCAD NZDUSD
pub fn majors() -> &'static [Instrument] {
    static M: [Instrument; 7] = [
        Instrument { symbol: "EURUSD", base: "EUR", quote: "USD", point: 1e-5, first: (2003, 5, 4) },
        Instrument { symbol: "GBPUSD", base: "GBP", quote: "USD", point: 1e-5, first: (2003, 5, 4) },
        Instrument { symbol: "USDJPY", base: "USD", quote: "JPY", point: 1e-3, first: (2003, 5, 4) },
        Instrument { symbol: "USDCHF", base: "USD", quote: "CHF", point: 1e-5, first: (2003, 5, 4) },
        Instrument { symbol: "AUDUSD", base: "AUD", quote: "USD", point: 1e-5, first: (2003, 8, 3) },
        Instrument { symbol: "USDCAD", base: "USD", quote: "CAD", point: 1e-5, first: (2003, 8, 3) },
        Instrument { symbol: "NZDUSD", base: "NZD", quote: "USD", point: 1e-5, first: (2003, 8, 3) },
    ];
    &M
}
/// "EURUSD", "EUR/USD", "DUKASCOPY:EURUSD"; None when not one
pub fn instrument(symbol: &str) -> Option<&'static Instrument> {
    let mut s: String = symbol.trim().to_uppercase().chars().filter(|c| *c != '/' && *c != '-' && *c != '_').collect();
    if let Some((_, rest)) = s.split_once(':') {
        s = rest.to_string();
    }
    majors().iter().find(|i| i.symbol == s)
}
pub fn is_forex(market: &str) -> bool {
    market.starts_with(PREFIX)
}
/// "DUKASCOPY:EURUSD"
pub fn market_of(symbol: &str) -> String {
    instrument(symbol).map(|i| format!("{PREFIX}{}", i.symbol)).unwrap_or_default()
}
/// month 1-12
pub fn hours_url(symbol: &str, year: i32, month: u32) -> String {
    format!("https://datafeed.dukascopy.com/datafeed/{symbol}/{year}/{:02}/BID_candles_hour_1.bi5", month - 1)
}
pub fn minutes_url(symbol: &str, day: NaiveDate) -> String {
    format!("https://datafeed.dukascopy.com/datafeed/{symbol}/{}/{:02}/{:02}/BID_candles_min_1.bi5", day.year(), day.month() - 1, day.day())
}

pub fn lzma_decode(alone: &[u8]) -> Result<Vec<u8>, String> {
    if alone.len() < 13 {
        return Err("not an LZMA file".into());
    }
    let mut out = vec![];
    let mut r = std::io::BufReader::new(alone);
    lzma_rs::lzma_decompress(&mut r, &mut out).map_err(|e| format!("LZMA error {e}"))?;
    Ok(out)
}

/// A .bi5 file → bars (the closed market's rows left out); start = the file's first second, UTC. Empty body = no row.
pub fn parse(bi5: &[u8], start: i64, point: f64) -> Result<Vec<Kline>, String> {
    if bi5.is_empty() {
        return Ok(vec![]); // Dukascopy's empty file: no row
    }
    let raw = lzma_decode(bi5)?;
    if raw.is_empty() {
        return Ok(vec![]);
    }
    if raw.len() % 24 != 0 {
        return Err("unexpected file size".into());
    }
    let dec = 10f64.powf((-point.log10()).round());
    let i32at = |p: &[u8]| i32::from_be_bytes([p[0], p[1], p[2], p[3]]);
    let mut out = Vec::with_capacity(raw.len() / 24);
    for row in raw.chunks_exact(24) {
        let t = i32at(&row[0..4]);
        let (o, c, l, h) = (i32at(&row[4..8]), i32at(&row[8..12]), i32at(&row[12..16]), i32at(&row[16..20]));
        let v = f32::from_be_bytes([row[20], row[21], row[22], row[23]]);
        if !(v > 0.0) {
            continue; // the market closed: the last price repeated, nothing traded
        }
        // integers of `point` → prices, rounded to its decimals (1.10366, not 1.1036600000000001)
        let px = |x: i32| (x as f64 * point * dec).round() / dec;
        out.push(Kline { t: start + t as i64, o: px(o), h: px(h), l: px(l), c: px(c), v: v as f64, ..Default::default() });
    }
    Ok(out)
}

// ------------------------------------------------------------------------------------------------ the forex week
fn ny_date(t: i64) -> (NaiveDate, u32) {
    let d = New_York.timestamp_opt(t, 0).single().unwrap();
    (d.date_naive(), d.hour() * 60 + d.minute())
}
fn at17(d: NaiveDate) -> i64 {
    New_York.from_local_datetime(&d.and_hms_opt(17, 0, 0).unwrap()).earliest().map(|x| x.timestamp()).unwrap_or(0)
}
fn dow(d: NaiveDate) -> u32 {
    d.weekday().number_from_monday() // 1 Monday … 7 Sunday
}
/// inside the weekend: open from Sunday 17:00 to Friday 17:00 New York
pub fn closed(t: i64) -> bool {
    let (d, mins) = ny_date(t);
    match dow(d) {
        6 => true,
        5 => mins >= 17 * 60,
        7 => mins < 17 * 60,
        _ => false,
    }
}
/// the 17:00 New York at or before t
pub fn session_start(t: i64) -> i64 {
    let (d, _) = ny_date(t);
    let today = at17(d);
    if today <= t {
        today
    } else {
        at17(d - Duration::days(1))
    }
}
/// the bar t falls in: 14400 / 86400 / 604800 from 17:00 New York, else t - t % tf
pub fn bucket_start(t: i64, tf: i32) -> i64 {
    let tf64 = tf as i64;
    match tf {
        14400 => {
            let s = session_start(t);
            s + (t - s) / 14400 * 14400
        }
        86400 => session_start(t),
        604800 => {
            let (d, _) = ny_date(session_start(t));
            at17(d - Duration::days((dow(d) % 7) as i64)) // back to Sunday
        }
        _ => t - (((t % tf64) + tf64) % tf64),
    }
}
/// when that bar's trading ends (a week: Friday 17:00)
pub fn bucket_end(start: i64, tf: i32) -> i64 {
    let (d, _) = ny_date(start);
    match tf {
        86400 => at17(d + Duration::days(1)),
        604800 => at17(d + Duration::days(5)),
        14400 => {
            let (sd, _) = ny_date(session_start(start));
            let next = at17(sd + Duration::days(1));
            (start + 14400).min(next)
        }
        _ => start + tf as i64,
    }
}
/// the bar after the one at t, the weekend skipped (holes: anything later)
pub fn next_expected(t: i64, tf: i32) -> i64 {
    let mut n = match tf {
        86400 => at17(ny_date(t).0 + Duration::days(1)),
        604800 => at17(ny_date(t).0 + Duration::days(7)),
        14400 => bucket_end(t, tf),
        _ => t + tf as i64,
    };
    // the weekend: the market opens again on Sunday at 17:00 New York
    if closed(n) {
        let mut d = ny_date(n).0;
        while dow(d) != 7 {
            d += Duration::days(1);
        }
        n = n.max(at17(d));
    }
    n
}
/// bars of a finer timeframe (sorted) → bars of tf; only those whose bucket_end ≤ covered_until (complete)
pub fn aggregate(bars: &[Kline], tf: i32, covered_until: i64) -> Vec<Kline> {
    let mut out = vec![];
    let mut cur = i64::MIN;
    let mut k = Kline::default();
    for b in bars {
        let s = bucket_start(b.t, tf);
        if s != cur {
            if cur != i64::MIN && bucket_end(cur, tf) <= covered_until {
                out.push(k);
            }
            cur = s;
            k = Kline { t: s, o: b.o, h: b.h, l: b.l, c: b.c, v: b.v, ..Default::default() };
            continue;
        }
        k.h = k.h.max(b.h);
        k.l = k.l.min(b.l);
        k.c = b.c;
        k.v += b.v;
    }
    if cur != i64::MIN && bucket_end(cur, tf) <= covered_until {
        out.push(k);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn utc(y: i32, m: u32, d: u32, h: u32, mi: u32) -> i64 {
        chrono::Utc.with_ymd_and_hms(y, m, d, h, mi, 0).unwrap().timestamp()
    }
    fn fixture(rel: &str) -> Vec<u8> {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../tests/technicaldata/fixtures/dukascopy").join(rel);
        std::fs::read(p).unwrap()
    }

    #[test]
    fn files_are_read_and_the_week_is_cut_at_17_new_york() {
        // the fixtures of the Qt tests (tests/technicaldata/fixtures/make_dukascopy.py)
        let raw = fixture("EURUSD/2024/01/BID_candles_hour_1.bi5");
        let start = utc(2024, 2, 1, 0, 0);
        let bars = parse(&raw, start, 1e-5).unwrap();
        assert!(!bars.is_empty());
        assert!(bars.iter().all(|b| b.v > 0.0 && b.t >= start));
        // prices rounded to the point's decimals
        for b in &bars {
            assert_eq!((b.o * 1e5).round() / 1e5, b.o);
        }
        // winter: 17:00 New York is 22:00 UTC; summer 21:00 UTC
        assert_eq!(session_start(utc(2024, 1, 10, 23, 0)), utc(2024, 1, 10, 22, 0));
        assert_eq!(session_start(utc(2024, 7, 10, 20, 0)), utc(2024, 7, 9, 21, 0));
        assert_eq!(bucket_start(utc(2024, 1, 10, 23, 30), 86400), utc(2024, 1, 10, 22, 0));
        assert_eq!(bucket_start(utc(2024, 1, 11, 3, 0), 14400), utc(2024, 1, 11, 2, 0));
        // the week from Sunday 17:00 to Friday 17:00
        assert_eq!(bucket_start(utc(2024, 1, 10, 12, 0), 604800), utc(2024, 1, 7, 22, 0));
        assert_eq!(bucket_end(utc(2024, 1, 7, 22, 0), 604800), utc(2024, 1, 12, 22, 0));
        assert!(closed(utc(2024, 1, 13, 12, 0)));
        assert!(!closed(utc(2024, 1, 14, 22, 30)));
        // Friday's last bar: the next is Sunday evening
        assert_eq!(next_expected(utc(2024, 1, 12, 21, 0), 3600), utc(2024, 1, 14, 22, 0));
        // the day the summer time starts (2024-03-10): the 4h bar of the shortened day ends at the next 17:00
        let s = bucket_start(utc(2024, 3, 10, 21, 30), 14400);
        assert_eq!(s, utc(2024, 3, 10, 21, 0));
        assert!(bucket_end(utc(2024, 3, 10, 13, 0), 14400) <= utc(2024, 3, 10, 21, 0));
    }

    #[test]
    fn minutes_aggregate_into_complete_bars_only() {
        let t0 = utc(2024, 1, 10, 0, 0);
        let mins: Vec<Kline> = (0..30).map(|i| Kline::ohlcv(t0 + i * 60, 1.0 + i as f64, 2.0 + i as f64, 0.5, 1.5 + i as f64, 1.0)).collect();
        let five = aggregate(&mins, 300, t0 + 30 * 60);
        assert_eq!(five.len(), 6);
        assert_eq!(five[0].o, 1.0);
        assert_eq!(five[0].c, 5.5);
        assert_eq!(five[0].h, 6.0);
        assert_eq!(five[0].v, 5.0);
        let part = aggregate(&mins, 300, t0 + 28 * 60);
        assert_eq!(part.len(), 5); // the last one not complete
        let minutes = parse(&fixture("EURUSD/2024/02/01/BID_candles_min_1.bi5"), utc(2024, 3, 1, 0, 0), 1e-5).unwrap();
        assert!(!minutes.is_empty());
    }
}
