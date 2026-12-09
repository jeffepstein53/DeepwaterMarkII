//! Price history (Yahoo Finance chart endpoint), cached on disk.
//! interval: 1m 2m 5m 15m 30m 60m 1h 90m 1d 5d 1wk 1mo 3mo; range: 1d 5d 1mo 3mo 6mo 1y 2y 5y 10y ytd max.
//! Yahoo limits: 1m ≤ 7 days, intraday < 1h ≤ 60 days, 1h ≤ 730 days.
use crate::instruments::yahoo_of;
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use dw_core::net;
use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Bar {
    /// UTC seconds, bar open.
    pub t: i64,
    pub o: f64,
    pub h: f64,
    pub l: f64,
    pub c: f64,
    pub v: f64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Series {
    pub symbol: String,
    pub interval: String,
    pub range: String,
    pub bars: Vec<Bar>,
    pub error: String,
    pub stale: bool,
    /// Exchange time zone (IANA id).
    pub timezone: String,
}
impl Series {
    pub fn ok(&self) -> bool {
        self.error.is_empty() && !self.bars.is_empty()
    }
}

pub fn default_ttl(iv: &str) -> u64 {
    if iv.ends_with('m') && iv != "1mo" && iv != "3mo" {
        60
    } else if iv == "1h" || iv == "60m" || iv == "90m" {
        300
    } else if iv == "1d" {
        1800
    } else {
        6 * 3600
    }
}

fn parse(sym: &str, iv: &str, range: &str, rep: &net::Reply) -> Series {
    let mut s = Series { symbol: sym.into(), interval: iv.into(), range: range.into(), stale: rep.stale, ..Default::default() };
    if !rep.ok() {
        s.error = rep.describe();
        return s;
    }
    let Ok(v) = rep.json::<serde_json::Value>() else {
        s.error = "bad answer".into();
        return s;
    };
    let Some(r) = v.pointer("/chart/result/0") else {
        s.error = "no data".into();
        return s;
    };
    s.timezone = r.pointer("/meta/exchangeTimezoneName").and_then(|x| x.as_str()).unwrap_or("").into();
    // read in place (no copy of each column: a year of hourly bars is tens of thousands of values)
    let ts: &[serde_json::Value] = r["timestamp"].as_array().map(|a| a.as_slice()).unwrap_or(&[]);
    let q = r.pointer("/indicators/quote/0");
    let col = |k: &str| -> &[serde_json::Value] { q.and_then(|q| q[k].as_array()).map(|a| a.as_slice()).unwrap_or(&[]) };
    let (o, h, l, c, vol) = (col("open"), col("high"), col("low"), col("close"), col("volume"));
    s.bars.reserve(ts.len());
    for (i, t) in ts.iter().enumerate() {
        let (Some(cc), Some(oo)) = (c.get(i).and_then(|x| x.as_f64()), o.get(i).and_then(|x| x.as_f64())) else { continue };
        s.bars.push(Bar {
            t: t.as_f64().unwrap_or(0.0) as i64,
            o: oo,
            h: h.get(i).and_then(|x| x.as_f64()).unwrap_or(cc.max(oo)),
            l: l.get(i).and_then(|x| x.as_f64()).unwrap_or(cc.min(oo)),
            c: cc,
            v: vol.get(i).and_then(|x| x.as_f64()).unwrap_or(0.0),
        });
    }
    if s.bars.is_empty() {
        s.error = "no data".into();
    }
    s
}

fn chart_url(symbol: &str) -> url::Url {
    let mut u = url::Url::parse("https://query1.finance.yahoo.com/v8/finance/chart/").unwrap();
    u.path_segments_mut().unwrap().pop_if_empty().push(&yahoo_of(symbol));
    u
}

/// History for a range; ttl None = default from the interval.
pub async fn candles(symbol: &str, interval: &str, range: &str, ttl: Option<u64>) -> Series {
    let mut u = chart_url(symbol);
    u.query_pairs_mut().append_pair("interval", interval).append_pair("range", range).append_pair("includePrePost", "false");
    let rep = net::fetch(net::Request::get(u.to_string()).ttl(ttl.unwrap_or_else(|| default_ttl(interval)))).await;
    let (s, i, r) = (symbol.to_string(), interval.to_string(), range.to_string());
    tokio::task::spawn_blocking(move || parse(&s, &i, &r, &rep)).await.unwrap_or_default()
}

/// Bars between two dates (UTC seconds), for long seasonal history.
pub async fn candles_between(symbol: &str, interval: &str, from: i64, to: i64) -> Series {
    let mut u = chart_url(symbol);
    u.query_pairs_mut().append_pair("interval", interval).append_pair("period1", &from.to_string()).append_pair("period2", &to.to_string());
    // the cache key drops period2's seconds so a re-run the same day hits the cache
    let key = format!("candles {symbol} {interval} {from} {}", to / 86400);
    let rep = net::fetch(net::Request::get(u.to_string()).ttl(default_ttl(interval)).cache_key(key)).await;
    let (s, i) = (symbol.to_string(), interval.to_string());
    tokio::task::spawn_blocking(move || parse(&s, &i, "custom", &rep)).await.unwrap_or_default()
}

/// Session (trading) day of a daily/weekly/monthly bar stamped t: its date in the exchange's time zone. Without a
/// known time zone: the UTC date of t + 3 h.
/// One close per session day, oldest first, the sessions before `today` (in the exchange's time zone) only: Yahoo's last
/// daily bar is the session under way until it ends, so today's bar is left out even once the market has closed.
pub fn past_closes(bars: &[Bar], timezone: &str, today: NaiveDate) -> Vec<(NaiveDate, f64)> {
    let mut out: Vec<(NaiveDate, f64)> = vec![];
    for b in bars {
        if !b.c.is_finite() || b.c <= 0.0 {
            continue;
        }
        let day = session_day(timezone, b.t);
        if day >= today {
            continue;
        }
        match out.last_mut() {
            Some(last) if last.0 == day => last.1 = b.c,
            Some(last) if day < last.0 => {}
            _ => out.push((day, b.c)),
        }
    }
    out
}
/// Today in the exchange's time zone.
pub fn exchange_today(timezone: &str, now: DateTime<Utc>) -> NaiveDate {
    session_day(timezone, now.timestamp())
}

pub fn session_day(timezone: &str, t: i64) -> NaiveDate {
    if let Ok(tz) = timezone.parse::<chrono_tz::Tz>() {
        if let Some(d) = tz.timestamp_opt(t, 0).single() {
            return d.date_naive();
        }
    }
    chrono::DateTime::from_timestamp(t + 3 * 3600, 0).map(|d| d.date_naive()).unwrap_or_default()
}
