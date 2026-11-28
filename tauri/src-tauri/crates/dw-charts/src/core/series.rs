//! Port of quant-terminal public/lib/series.js (MIT, Copyright (c) 2026 Lewis Jackson) through the Qt port
//! src/charts/core/Series.{h,cpp}: timeframes, resampling and chart-type transforms. Shared by the chart, the data
//! services and the HTTP API.
//!
//! Conventions: errors carry the JS message (parse_tf, iso_string). A Bar whose volume is NaN has NO volume (the JS
//! bricks of renko / lineBreak / kagi / pointFigure carry no `volume` field): to_csv writes "" for it; resample
//! treats it as 0. The extra per-bar fields of the JS transforms (box, range, reversal, color, boxes, dir) live in
//! Transformed.
use crate::core::types::*;
use regex::Regex;
use serde::Serialize;
use std::sync::OnceLock;

/// JS Math.max / Math.min of two numbers: NaN wins, +0 beats -0.
pub fn js_max2(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        return NAN;
    }
    if a == b {
        return if a.is_sign_negative() { b } else { a };
    }
    if a > b {
        a
    } else {
        b
    }
}
pub fn js_min2(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        return NAN;
    }
    if a == b {
        return if a.is_sign_negative() { a } else { b };
    }
    if a < b {
        a
    } else {
        b
    }
}
fn js_round(x: f64) -> f64 {
    crate::core::ind::js_round(x)
}
/// JS `%` on numbers (sign of the dividend).
fn js_mod(a: f64, b: f64) -> f64 {
    a % b
}
/// `x || fallback` for a number: 0 and NaN are falsy.
fn or_else(x: f64, fallback: f64) -> f64 {
    if x == 0.0 || x.is_nan() {
        fallback
    } else {
        x
    }
}
fn unit_sec(u: &str) -> f64 {
    match u {
        "s" => 1.0,
        "m" => 60.0,
        "h" => 3600.0,
        "D" => 86400.0,
        "W" => 604800.0,
        _ => 2592000.0, // M
    }
}

/// Howard Hinnant's civil calendar algorithms (proleptic Gregorian, as JS Date). m 1..12.
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = y - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}
/// (year, month 1..12, day)
pub fn civil_from_days(z: i64) -> (i64, i64, i64) {
    crate::core::ind::civil_from_days(z)
}

/// A bar without a volume (JS bricks): volume NaN.
fn brick(time: i64, open: f64, high: f64, low: f64, close: f64) -> Bar {
    Bar { time, open, high, low, close, volume: NAN }
}

/// const uniqueTimes = () => { let last = -Infinity; return (t) => (last = Math.max(t, last + 1)); };
struct UniqueTimes {
    last: f64,
}
impl UniqueTimes {
    fn new() -> Self {
        UniqueTimes { last: f64::NEG_INFINITY }
    }
    fn stamp(&mut self, t: i64) -> i64 {
        self.last = js_max2(t as f64, self.last + 1.0);
        self.last as i64
    }
}

// ---------------------------------------------------------------- JS formatting helpers

/// String(number): 0.1, 1e+21, 1e-7, NaN, Infinity, -0 → "0".
pub fn num_str(v: f64) -> String {
    crate::core::ind::number_to_string(v)
}

/// Number.prototype.toFixed (exact decimal value, ties away from zero).
pub fn to_fixed(x: f64, f: usize) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.abs() >= 1e21 {
        return num_str(x);
    }
    if x < 0.0 {
        return format!("-{}", to_fixed(-x, f));
    }
    let x = if x == 0.0 { 0.0 } else { x }; // -0 prints as 0
    // The exact decimal value of the double, then the spec's rounding: the larger one on a tie.
    let s = format!("{:.1100}", x);
    let (int_part, frac) = s.split_once('.').unwrap();
    let mut keep: Vec<u8> = format!("{}{}", int_part, &frac[..f.min(frac.len())]).into_bytes();
    let up = f < frac.len() && frac.as_bytes()[f] >= b'5';
    if up {
        let mut i = keep.len() as i64 - 1;
        while i >= 0 && keep[i as usize] == b'9' {
            keep[i as usize] = b'0';
            i -= 1;
        }
        if i < 0 {
            keep.insert(0, b'1');
        } else {
            keep[i as usize] += 1;
        }
    }
    let keep = String::from_utf8(keep).unwrap();
    let int_len = keep.len() - f;
    let mut out = keep[..int_len].to_string();
    if f > 0 {
        out.push('.');
        out.push_str(&keep[int_len..]);
    }
    out
}

/// UTC calendar of a Unix time in seconds: (year, month 0..11, day 1..31).
pub fn utc_date(t: i64) -> (i64, i64, i64) {
    let (y, m, d) = civil_from_days(t.div_euclid(86400));
    (y, m - 1, d)
}

/// Date.UTC(year, month0, day) / 1000 for whole days (month0 may be outside 0..11, as in JS).
pub fn utc_seconds(year: i64, month0: i64, day: i64) -> i64 {
    let y = year + month0.div_euclid(12);
    let m = month0 - month0.div_euclid(12) * 12;
    (days_from_civil(y, m + 1, 1) + day - 1) * 86400
}

/// new Date(t * 1000).toISOString(); errors "Invalid time value" beyond the JS Date range.
pub fn iso_string(t: i64) -> anyhow::Result<String> {
    if !(-8_640_000_000_000..=8_640_000_000_000).contains(&t) {
        anyhow::bail!("Invalid time value");
    }
    let day = t.div_euclid(86400);
    let sec = t - day * 86400;
    let (y, m, d) = civil_from_days(day);
    Ok(if (0..=9999).contains(&y) {
        format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.000Z", y, m, d, sec / 3600, sec / 60 % 60, sec % 60)
    } else {
        format!("{}{:06}-{:02}-{:02}T{:02}:{:02}:{:02}.000Z", if y < 0 { '-' } else { '+' }, y.abs(), m, d, sec / 3600, sec / 60 % 60, sec % 60)
    })
}

// ---------------------------------------------------------------- timeframes

/// "15m" → { n: 15, unit: 'm', seconds: 900 }. Accepts 1s..59s, minutes, hours, D, W, M (M = 30 days).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tf {
    pub n: f64,
    pub unit: String,
    pub seconds: f64,
}

pub fn parse_tf(tf: &str) -> anyhow::Result<Tf> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new("^([0-9]+)?([smhDWM])$").unwrap());
    let Some(m) = re.captures(tf.trim()) else {
        anyhow::bail!("Bad timeframe \"{tf}\". Use forms like 1s, 5m, 4h, 1D, 1W, 1M.");
    };
    let n = m.get(1).map(|x| x.as_str().parse::<f64>().unwrap_or(f64::INFINITY)).unwrap_or(1.0);
    // above a million units the count only overflows later sums (bucket sizes, limit × ratio)
    if !(1.0..=1e6).contains(&n) {
        anyhow::bail!("Bad timeframe \"{tf}\"");
    }
    let unit = m[2].to_string();
    let seconds = n * unit_sec(&unit);
    Ok(Tf { n, unit, seconds })
}

pub fn is_intraday(tf: &str) -> anyhow::Result<bool> {
    Ok(parse_tf(tf)?.seconds < 86400.0)
}

/// Start of the bucket a bar at time t (UTC seconds) belongs to.
pub fn bucket_start_tf(t: i64, tf: &Tf) -> i64 {
    let n = tf.n;
    if tf.unit == "M" {
        let (y, mo, _) = utc_date(t);
        let months = y as f64 * 12.0 + mo as f64;
        let start = months - js_mod(months, n);
        return utc_seconds((start / 12.0).floor() as i64, js_mod(start, 12.0) as i64, 1);
    }
    if tf.unit == "W" {
        let day = (t as f64 / 86400.0).floor();
        let monday = day - js_mod(day + 3.0, 7.0); // 1970-01-01 was a Thursday
        let week = (monday / 7.0).floor();
        return ((monday - js_mod(week, n) * 7.0) * 86400.0) as i64;
    }
    let size = n * unit_sec(&tf.unit);
    ((t as f64 / size).floor() * size) as i64
}
pub fn bucket_start(t: i64, tf: &str) -> anyhow::Result<i64> {
    Ok(bucket_start_tf(t, &parse_tf(tf)?))
}

/// Merge bars into a larger timeframe. Bars must be sorted ascending.
pub fn resample(bars: &[Bar], tf: &str) -> anyhow::Result<Bars> {
    let mut out: Bars = vec![];
    if bars.is_empty() {
        return Ok(out);
    }
    let p = parse_tf(tf)?;
    for b in bars {
        let start = bucket_start_tf(b.time, &p);
        let vol = or_else(b.volume, 0.0);
        match out.last_mut() {
            Some(c) if c.time == start => {
                c.high = js_max2(c.high, b.high);
                c.low = js_min2(c.low, b.low);
                c.close = b.close;
                c.volume += vol;
            }
            _ => out.push(Bar { time: start, open: b.open, high: b.high, low: b.low, close: b.close, volume: vol }),
        }
    }
    Ok(out)
}

/// Pick the largest native timeframe that divides the requested one. None = none (JS null).
pub fn native_base(tf: &str, natives: &[&str]) -> anyhow::Result<Option<String>> {
    let want = parse_tf(tf)?;
    if natives.contains(&tf) {
        return Ok(Some(tf.to_string()));
    }
    let mut candidates: Vec<(String, Tf)> = vec![];
    for n in natives {
        let c = parse_tf(n)?;
        let keep = if want.unit == "M" {
            if c.unit == "M" {
                js_mod(want.n, c.n) == 0.0
            } else {
                c.seconds <= 86400.0
            }
        } else if want.unit == "W" {
            if c.unit == "W" {
                js_mod(want.n, c.n) == 0.0
            } else {
                c.seconds <= 86400.0 && js_mod(86400.0, c.seconds) == 0.0
            }
        } else {
            c.unit != "M" && c.unit != "W" && c.seconds <= want.seconds && js_mod(want.seconds, c.seconds) == 0.0
        };
        if keep {
            candidates.push((n.to_string(), c));
        }
    }
    candidates.sort_by(|a, b| b.1.seconds.partial_cmp(&a.1.seconds).unwrap_or(std::cmp::Ordering::Equal));
    Ok(candidates.into_iter().next().map(|c| c.0))
}

// ---------------------------------------------------------------- chart types

pub fn heikin_ashi(bars: &[Bar]) -> Bars {
    let mut out: Bars = Vec::with_capacity(bars.len());
    for (i, b) in bars.iter().enumerate() {
        let close = (b.open + b.high + b.low + b.close) / 4.0;
        let open = if i == 0 { (b.open + b.close) / 2.0 } else { (out[i - 1].open + out[i - 1].close) / 2.0 };
        out.push(Bar { time: b.time, open, close, high: js_max2(js_max2(b.high, open), close), low: js_min2(js_min2(b.low, open), close), volume: b.volume });
    }
    out
}

/// What the price-only transforms return: the bars plus the extra fields the JS puts on every bar.
#[derive(Clone, Debug, Default)]
pub struct Transformed {
    /// volume NaN (= absent) except for range bars
    pub bars: Bars,
    /// renko, pointFigure: b.box
    pub box_size: f64,
    /// rangeBars: b.range
    pub range: f64,
    /// kagi: b.reversal
    pub reversal: f64,
    /// kagi: b.color per point, "#089981" yang / "#f23645" yin
    pub colors: Vec<String>,
    /// pointFigure: b.boxes per column
    pub boxes: Vec<i64>,
    /// pointFigure: b.dir per column, 1 = X (up), -1 = O (down)
    pub dirs: Vec<i32>,
}
impl Transformed {
    fn new() -> Self {
        Transformed { box_size: NAN, range: NAN, reversal: NAN, ..Default::default() }
    }
}

/// Port guard for the brick / range charts (renko, range bars): the box or range made safe — nothing to draw (0)
/// below the prices' float resolution, raised so the whole path makes at most BRICK_BUDGET bricks.
const BRICK_BUDGET: f64 = 200000.0;
fn safe_box(bars: &[Bar], mut b: f64) -> f64 {
    if !(b > 0.0) || !b.is_finite() {
        return 0.0;
    }
    let (mut max_abs, mut path) = (0.0f64, 0.0f64);
    for (i, x) in bars.iter().enumerate() {
        for v in [x.open, x.high, x.low, x.close] {
            if v.is_finite() {
                max_abs = max_abs.max(v.abs());
            }
        }
        if x.high.is_finite() && x.low.is_finite() {
            path += 2.0 * (x.high - x.low).abs();
        }
        if i > 0 && x.open.is_finite() && bars[i - 1].close.is_finite() {
            path += (x.open - bars[i - 1].close).abs();
        }
    }
    if !path.is_finite() {
        return 0.0;
    }
    if path / b > BRICK_BUDGET {
        b = path / BRICK_BUDGET;
    }
    if !(max_abs + b * 1e6 > max_abs) || !(max_abs + b > max_abs) {
        return 0.0;
    }
    b
}

/// Renko from closes. box_size 0 = ATR(14) of the last bar. Bricks get unique, increasing times.
pub fn renko(bars: &[Bar], box_size: f64) -> Transformed {
    let mut res = Transformed::new();
    if bars.len() < 2 {
        return res;
    }
    let mut bx = box_size;
    if bx == 0.0 || bx.is_nan() {
        let n = 14.min(bars.len() - 1);
        let mut s = 0.0;
        for i in bars.len() - n..bars.len() {
            let (p, b) = (&bars[i - 1], &bars[i]);
            s += js_max2(js_max2(b.high - b.low, (b.high - p.close).abs()), (b.low - p.close).abs());
        }
        bx = or_else(s / n as f64, bars.last().unwrap().close * 0.01);
    }
    bx = safe_box(bars, bx);
    if !(bx > 0.0) {
        return res;
    }
    let mut base = bars[0].close;
    let mut last_time = f64::NEG_INFINITY;
    let mut dir = 0;
    for b in bars {
        loop {
            let (open, close);
            if b.close >= base + bx * if dir == -1 { 2.0 } else { 1.0 } {
                open = if dir == -1 { base + bx } else { base };
                close = open + bx;
                base = open + bx;
                dir = 1;
            } else if b.close <= base - bx * if dir == 1 { 2.0 } else { 1.0 } {
                open = if dir == 1 { base - bx } else { base };
                close = open - bx;
                base = open - bx;
                dir = -1;
            } else {
                break;
            }
            let time = js_max2(b.time as f64, last_time + 1.0);
            last_time = time;
            res.bars.push(brick(time as i64, open, js_max2(open, close), js_min2(open, close), close));
        }
    }
    res.box_size = bx;
    res
}

/// Three-line break. Bricks have no volume (NaN).
pub fn line_break(bars: &[Bar], lines: i64) -> Bars {
    let mut out: Bars = vec![];
    let mut last_time = f64::NEG_INFINITY;
    for b in bars {
        if out.is_empty() {
            out.push(brick(b.time, b.open, js_max2(b.open, b.close), js_min2(b.open, b.close), b.close));
            last_time = b.time as f64;
            continue;
        }
        // out.slice(-lines)
        let len = out.len() as i64;
        let k = -lines;
        let from = if k < 0 { (len + k).max(0) } else { k.min(len) };
        let (mut hi, mut lo) = (f64::NEG_INFINITY, f64::INFINITY);
        for j in from..len {
            hi = js_max2(hi, out[j as usize].high);
            lo = js_min2(lo, out[j as usize].low);
        }
        let last = *out.last().unwrap();
        let up = last.close > last.open;
        let mut have = None;
        if b.close > if up { last.close } else { hi } {
            have = Some((if up { last.close } else { last.open }, b.close));
        } else if b.close < if up { lo } else { last.close } {
            have = Some((if up { last.open } else { last.close }, b.close));
        }
        if let Some((bo, bc)) = have {
            let time = js_max2(b.time as f64, last_time + 1.0);
            last_time = time;
            out.push(brick(time as i64, bo, js_max2(bo, bc), js_min2(bo, bc), bc));
        }
    }
    out
}

/// One CSV column after the OHLCV ones (JS extraCols object, in insertion order).
pub type CsvColumns = Vec<(String, Series)>;
pub fn to_csv(bars: &[Bar], extra_cols: &CsvColumns) -> anyhow::Result<String> {
    let mut head: Vec<String> = ["time", "iso", "open", "high", "low", "close", "volume"].iter().map(|s| s.to_string()).collect();
    for c in extra_cols {
        head.push(c.0.clone());
    }
    let mut lines = vec![head.join(",")];
    for (i, b) in bars.iter().enumerate() {
        let mut row = vec![
            num_str(b.time as f64),
            iso_string(b.time)?,
            num_str(b.open),
            num_str(b.high),
            num_str(b.low),
            num_str(b.close),
            if b.volume.is_nan() { String::new() } else { num_str(b.volume) },
        ];
        for c in extra_cols {
            let v = c.1.get(i).copied().unwrap_or(NAN);
            row.push(if v.is_nan() { String::new() } else { num_str(v) });
        }
        lines.push(row.join(","));
    }
    Ok(lines.join("\n"))
}

/// Average true range of the last 14 bars, the default box/range size for the price-only charts.
pub fn recent_atr(bars: &[Bar], n: usize) -> f64 {
    let k = (n as i64).min(bars.len() as i64 - 1);
    if k < 1 {
        return if bars.is_empty() { 1.0 } else { bars[0].close * 0.01 };
    }
    let mut s = 0.0;
    for i in bars.len() - k as usize..bars.len() {
        let (p, b) = (&bars[i - 1], &bars[i]);
        s += js_max2(js_max2(b.high - b.low, (b.high - p.close).abs()), (b.low - p.close).abs());
    }
    or_else(s / k as f64, bars.last().unwrap().close * 0.01)
}

/// Range bars: a new bar starts each time price has covered `range` (default: ATR 14). Each source bar is walked
/// open → low → high → close (or open → high → low → close on down bars).
pub fn range_bars(bars: &[Bar], range: f64) -> Transformed {
    let mut res = Transformed::new();
    if bars.is_empty() {
        return res;
    }
    let r = safe_box(bars, or_else(range, recent_atr(bars, 14)));
    if !(r > 0.0) {
        return res;
    }
    let mut stamp = UniqueTimes::new();
    let mut cur = Bar::default();
    let mut have = false;
    let mut out: Bars = vec![];
    let emit = |cur: &Bar, out: &mut Bars, stamp: &mut UniqueTimes| {
        let mut e = *cur;
        e.time = stamp.stamp(cur.time);
        out.push(e);
    };
    for b in bars {
        let path = [b.open, if b.close >= b.open { b.low } else { b.high }, if b.close >= b.open { b.high } else { b.low }, b.close];
        for price in path {
            if !have {
                cur = Bar { time: b.time, open: price, high: price, low: price, close: price, volume: 0.0 };
                have = true;
                continue;
            }
            loop {
                if price > cur.high && price - cur.low >= r {
                    let top = cur.low + r;
                    cur.high = top;
                    cur.close = top;
                    emit(&cur, &mut out, &mut stamp);
                    cur = Bar { time: b.time, open: top, high: top, low: top, close: top, volume: 0.0 };
                } else if price < cur.low && cur.high - price >= r {
                    let bot = cur.high - r;
                    cur.low = bot;
                    cur.close = bot;
                    emit(&cur, &mut out, &mut stamp);
                    cur = Bar { time: b.time, open: bot, high: bot, low: bot, close: bot, volume: 0.0 };
                } else {
                    cur.high = js_max2(cur.high, price);
                    cur.low = js_min2(cur.low, price);
                    cur.close = price;
                    break;
                }
            }
        }
        cur.volume += or_else(b.volume, 0.0);
    }
    emit(&cur, &mut out, &mut stamp);
    res.bars = out;
    res.range = r;
    res
}

/// Kagi: turning points of the close, reversing after `reversal` (default ATR 14). Yang (green) once the line breaks
/// the previous high, yin (red) once it breaks the previous low.
pub fn kagi(bars: &[Bar], reversal: f64) -> Transformed {
    let mut res = Transformed::new();
    if bars.len() < 2 {
        return res;
    }
    let r = or_else(reversal, recent_atr(bars, 14));
    let mut stamp = UniqueTimes::new();
    let mut pts: Vec<(i64, f64, bool)> = vec![];
    let mut dir = 0;
    let mut extreme = bars[0].close;
    let mut extreme_time = bars[0].time;
    let mut yang = true;
    let (mut last_high, mut last_low) = (f64::INFINITY, f64::NEG_INFINITY);
    pts.push((stamp.stamp(bars[0].time), bars[0].close, yang));
    for b in &bars[1..] {
        let c = b.close;
        if dir >= 0 && c > extreme {
            extreme = c;
            extreme_time = b.time;
            if dir == 0 {
                dir = 1;
            }
            if c > last_high {
                yang = true;
            }
            continue;
        }
        if dir <= 0 && c < extreme {
            extreme = c;
            extreme_time = b.time;
            if dir == 0 {
                dir = -1;
            }
            if c < last_low {
                yang = false;
            }
            continue;
        }
        if dir == 1 && extreme - c >= r {
            pts.push((stamp.stamp(extreme_time), extreme, yang));
            last_high = extreme;
            dir = -1;
            extreme = c;
            extreme_time = b.time;
            if c < last_low {
                yang = false;
            }
        } else if dir == -1 && c - extreme >= r {
            pts.push((stamp.stamp(extreme_time), extreme, yang));
            last_low = extreme;
            dir = 1;
            extreme = c;
            extreme_time = b.time;
            if c > last_high {
                yang = true;
            }
        }
    }
    pts.push((stamp.stamp(extreme_time), extreme, yang));
    for (t, v, y) in pts {
        res.bars.push(brick(t, v, v, v, v));
        res.colors.push(if y { "#089981" } else { "#f23645" }.into());
    }
    res.reversal = r;
    res
}

/// Point & figure from closes: X columns up, O columns down, a box of `box` (default ATR 14) and a `reversal`-box
/// turn. Each column comes back as one candle spanning the column.
pub fn point_figure(bars: &[Bar], bx: f64, reversal: f64) -> Transformed {
    let mut res = Transformed::new();
    if bars.len() < 2 {
        return res;
    }
    let b_ = or_else(bx, recent_atr(bars, 14));
    let mut stamp = UniqueTimes::new();
    let fl = |v: f64| (v / b_ + 1e-9).floor() * b_;
    let ce = |v: f64| (v / b_ - 1e-9).ceil() * b_;
    #[derive(Clone, Copy)]
    struct Col {
        dir: i32,
        lo: f64,
        hi: f64,
        time: i64,
    }
    let mut cols: Vec<Col> = vec![];
    let base = fl(bars[0].close);
    let mut col: Option<Col> = None;
    for b in bars {
        let c = b.close;
        let Some(cl) = col.as_mut() else {
            if c >= base + b_ {
                col = Some(Col { dir: 1, lo: base, hi: fl(c), time: b.time });
            } else if c <= base - b_ {
                col = Some(Col { dir: -1, lo: ce(c), hi: base, time: b.time });
            }
            continue;
        };
        if cl.dir == 1 {
            if c >= cl.hi + b_ {
                cl.hi = fl(c);
            } else if c <= cl.hi - reversal * b_ {
                cols.push(*cl);
                *cl = Col { dir: -1, lo: ce(c), hi: cl.hi - b_, time: b.time };
            }
        } else if c <= cl.lo - b_ {
            cl.lo = ce(c);
        } else if c >= cl.lo + reversal * b_ {
            cols.push(*cl);
            *cl = Col { dir: 1, lo: cl.lo + b_, hi: fl(c), time: b.time };
        }
    }
    if let Some(c) = col {
        cols.push(c);
    }
    for k in cols {
        res.bars.push(brick(stamp.stamp(k.time), if k.dir == 1 { k.lo } else { k.hi }, k.hi, k.lo, if k.dir == 1 { k.hi } else { k.lo }));
        res.boxes.push((js_round((k.hi - k.lo) / b_) + 1.0).clamp(-1e9, 1e9) as i64);
        res.dirs.push(k.dir);
    }
    res.box_size = b_;
    res
}
