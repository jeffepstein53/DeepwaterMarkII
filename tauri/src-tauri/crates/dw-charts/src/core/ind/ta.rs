//! Port of quant-terminal public/lib/indicators.js (MIT, Copyright (c) 2026 Lewis Jackson) through the Qt port
//! src/charts/core/Indicators.cpp: the ta primitives and the helpers the registry uses.
//!
//! Technical indicators. Pure functions, no dependencies.
//! Formulas follow the Pine Script reference (ta.* functions) so values line up with
//! TradingView's built-ins: RMA-based RSI/ATR/ADX, SMA-seeded EMA, population stdev.
//! Every series is a plain array the same length as the bars; missing values are NaN.
//!
//! Porting notes: the JS reads past either end of an array as `undefined`, which behaves like NaN in arithmetic and
//! makes every comparison false; at() gives NaN there. A JS write to a negative index (out[-1] = x) only sets a
//! property, never an element, so the loops below that the JS starts at n - 1 start at max(0, n - 1).
//! Lengths are i64 (the Qt port's int, without its overflow): a NaN length is K_NAN_LENGTH (see length_of).
use super::{IndResult, Marker};
use crate::core::types::*;

/// A NaN length (a non-numeric "abc" or +Infinity): in the JS every `i >= n` test is then false, so no window ever
/// fills and the results are NaN. Larger than any clamped length (±1e9).
pub const K_NAN_LENGTH: i64 = 1 << 30;

/// A JS number used as a length: whole number clamped to ±1e9; NaN and +Infinity give K_NAN_LENGTH.
pub fn length_of(d: f64) -> i64 {
    if d.is_nan() || d == f64::INFINITY {
        return K_NAN_LENGTH;
    }
    d.trunc().clamp(-1e9, 1e9) as i64
}

#[inline]
pub fn is_n(v: f64) -> bool {
    !v.is_nan()
}
/// `if (x)` on a number.
#[inline]
pub fn js_truthy(v: f64) -> bool {
    v != 0.0 && !v.is_nan()
}
/// `x || d` on a number.
#[inline]
pub fn js_or(v: f64, d: f64) -> f64 {
    if js_truthy(v) {
        v
    } else {
        d
    }
}
/// Math.max: NaN if any is NaN.
pub fn js_max(v: &[f64]) -> f64 {
    let mut m = f64::NEG_INFINITY;
    for &x in v {
        if x.is_nan() {
            return NAN;
        }
        if x > m {
            m = x;
        }
    }
    m
}
pub fn js_min(v: &[f64]) -> f64 {
    let mut m = f64::INFINITY;
    for &x in v {
        if x.is_nan() {
            return NAN;
        }
        if x < m {
            m = x;
        }
    }
    m
}
/// Math.round: halves go up (-2.5 → -2).
pub fn js_round(v: f64) -> f64 {
    if !v.is_finite() {
        return v;
    }
    let r = v.floor();
    if v - r >= 0.5 {
        r + 1.0
    } else {
        r
    }
}
pub fn js_sign(v: f64) -> f64 {
    if v.is_nan() {
        v
    } else if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        v
    }
}

/// String(number) as ECMAScript writes it: 0.1, 1e+21, NaN …
pub fn number_to_string(v: f64) -> String {
    if v.is_nan() {
        return "NaN".into();
    }
    if v == 0.0 {
        return "0".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    if v < 0.0 {
        return format!("-{}", number_to_string(-v));
    }
    // Shortest round-trip digits, then ECMAScript's Number::toString layout.
    let e = format!("{:e}", v); // d.ddde±X
    let (mant, ex) = e.split_once('e').unwrap();
    let mut digits: String = mant.chars().filter(|c| *c != '.').collect();
    while digits.len() > 1 && digits.ends_with('0') {
        digits.pop();
    }
    let k = digits.len() as i64;
    let n = ex.parse::<i64>().unwrap() + 1;
    if k <= n && n <= 21 {
        return format!("{digits}{}", "0".repeat((n - k) as usize));
    }
    if 0 < n && n <= 21 {
        return format!("{}.{}", &digits[..n as usize], &digits[n as usize..]);
    }
    if -6 < n && n <= 0 {
        return format!("0.{}{digits}", "0".repeat((-n) as usize));
    }
    let x = n - 1;
    format!(
        "{}{}e{}{}",
        &digits[..1],
        if k > 1 { format!(".{}", &digits[1..]) } else { String::new() },
        if x >= 0 { "+" } else { "-" },
        x.abs()
    )
}

#[inline]
pub fn at(s: &[f64], k: i64) -> f64 {
    if k >= 0 && (k as usize) < s.len() {
        s[k as usize]
    } else {
        NAN
    }
}
#[inline]
pub fn nans(n: usize) -> Series {
    vec![NAN; n]
}
pub fn mapi(n: usize, mut f: impl FnMut(usize) -> f64) -> Series {
    (0..n).map(&mut f).collect()
}
/// A JS read of a missing bar's field throws a TypeError; the port returns that error.
pub fn bar_at<'a>(bars: &'a [Bar], k: i64, field: &str) -> anyhow::Result<&'a Bar> {
    if k < 0 || k as usize >= bars.len() {
        anyhow::bail!("Cannot read properties of undefined (reading '{field}')");
    }
    Ok(&bars[k as usize])
}

// ---------- sources ----------
pub fn source(bars: &[Bar], name: &str) -> Series {
    bars.iter()
        .map(|b| match name {
            "open" => b.open,
            "high" => b.high,
            "low" => b.low,
            "volume" => b.volume,
            "hl2" => (b.high + b.low) / 2.0,
            "hlc3" => (b.high + b.low + b.close) / 3.0,
            "ohlc4" => (b.open + b.high + b.low + b.close) / 4.0,
            "hlcc4" => (b.high + b.low + 2.0 * b.close) / 4.0,
            _ => b.close,
        })
        .collect()
}

// ---------- building blocks (ta.*) ----------
pub fn change(src: &[f64], n: i64) -> Series {
    (0..src.len()).map(|i| if i as i64 >= n { src[i] - at(src, i as i64 - n) } else { NAN }).collect()
}

pub fn sum(src: &[f64], n: i64) -> Series {
    let mut out = nans(src.len());
    let mut s = 0.0;
    let mut valid: i64 = 0;
    for i in 0..src.len() {
        let ii = i as i64;
        if is_n(src[i]) {
            s += src[i];
            valid += 1;
        }
        if ii >= n && is_n(at(src, ii - n)) {
            s -= at(src, ii - n);
            valid -= 1;
        }
        if ii >= n - 1 && valid == n {
            out[i] = s;
        }
    }
    out
}

pub fn sma(src: &[f64], n: i64) -> Series {
    let mut out = sum(src, n);
    for v in out.iter_mut() {
        *v /= n as f64;
    }
    out
}

/// Shared core for EMA and RMA: seeded with the SMA of the first n valid values, as Pine does.
fn smoothed(src: &[f64], n: i64, alpha: f64) -> Series {
    let mut out = nans(src.len());
    let mut prev = NAN;
    let mut seed_sum = 0.0;
    let mut seed_count: i64 = 0;
    for i in 0..src.len() {
        let v = src[i];
        if !is_n(v) {
            continue;
        }
        if !is_n(prev) {
            seed_sum += v;
            seed_count += 1;
            if seed_count == n {
                prev = seed_sum / n as f64;
                out[i] = prev;
            }
            continue;
        }
        prev = alpha * v + (1.0 - alpha) * prev;
        out[i] = prev;
    }
    out
}
pub fn ema(src: &[f64], n: i64) -> Series {
    smoothed(src, n, 2.0 / (n as f64 + 1.0))
}
pub fn rma(src: &[f64], n: i64) -> Series {
    smoothed(src, n, 1.0 / n as f64)
}

pub fn wma(src: &[f64], n: i64) -> Series {
    let mut out = nans(src.len());
    let denom = (n as f64 * (n as f64 + 1.0)) / 2.0;
    let start = (n - 1).max(0) as usize;
    for i in start..src.len() {
        let mut s = 0.0;
        let mut ok = true;
        for j in 0..n {
            let v = at(src, i as i64 - j);
            if !is_n(v) {
                ok = false;
                break;
            }
            s += v * (n - j) as f64;
        }
        if ok {
            out[i] = s / denom;
        }
    }
    out
}

pub fn vwma(src: &[f64], vol: &[f64], n: i64) -> Series {
    let x: Series = (0..src.len()).map(|i| src[i] * at(vol, i as i64)).collect();
    let pv = sma(&x, n);
    let vv = sma(vol, n);
    (0..pv.len()).map(|i| if js_truthy(at(&vv, i as i64)) { pv[i] / vv[i] } else { NAN }).collect()
}

pub fn hma(src: &[f64], n: i64) -> Series {
    // Math.max(1, Math.floor(Math.sqrt(n))) is NaN for a negative n, and a NaN length gives an all-NaN wma.
    let root = (n as f64).sqrt().floor();
    if root.is_nan() {
        return nans(src.len());
    }
    let half = wma(src, 1.max((n as f64 / 2.0).floor() as i64));
    let full = wma(src, n);
    let d: Series = (0..half.len()).map(|i| 2.0 * half[i] - at(&full, i as i64)).collect();
    wma(&d, 1.max(root as i64))
}

pub fn dema(src: &[f64], n: i64) -> Series {
    let e1 = ema(src, n);
    let e2 = ema(&e1, n);
    (0..e1.len()).map(|i| 2.0 * e1[i] - e2[i]).collect()
}

pub fn tema(src: &[f64], n: i64) -> Series {
    let e1 = ema(src, n);
    let e2 = ema(&e1, n);
    let e3 = ema(&e2, n);
    (0..e1.len()).map(|i| 3.0 * (e1[i] - e2[i]) + e3[i]).collect()
}

pub fn alma(src: &[f64], n: i64, offset: f64, sigma: f64) -> Series {
    // No window fits (n > bars, or a NaN length): every value is NaN, as in the JS, without building n weights.
    if n > src.len() as i64 {
        return nans(src.len());
    }
    let m = offset * (n as f64 - 1.0);
    let s = n as f64 / sigma;
    let w: Vec<f64> = (0..n.max(0)).map(|i| (-((i as f64 - m) * (i as f64 - m)) / (2.0 * s * s)).exp()).collect();
    let norm: f64 = w.iter().sum();
    let mut out = nans(src.len());
    let start = (n - 1).max(0) as usize;
    for t in start..src.len() {
        let mut acc = 0.0;
        let mut ok = true;
        for i in 0..n {
            let v = at(src, t as i64 - (n - 1 - i));
            if !is_n(v) {
                ok = false;
                break;
            }
            acc += v * w[i as usize];
        }
        if ok {
            out[t] = acc / norm;
        }
    }
    out
}

pub fn linreg(src: &[f64], n: i64, offset: f64) -> Series {
    let mut out = nans(src.len());
    let dn = n as f64;
    let start = (n - 1).max(0) as usize;
    for t in start..src.len() {
        let (mut sx, mut sy, mut sxy, mut sxx) = (0.0, 0.0, 0.0, 0.0);
        let mut ok = true;
        for i in 0..n {
            let y = at(src, t as i64 - n + 1 + i);
            if !is_n(y) {
                ok = false;
                break;
            }
            let fi = i as f64;
            sx += fi;
            sy += y;
            sxy += fi * y;
            sxx += fi * fi;
        }
        if !ok {
            continue;
        }
        let slope = (dn * sxy - sx * sy) / (dn * sxx - sx * sx);
        let intercept = (sy - slope * sx) / dn;
        out[t] = intercept + slope * (dn - 1.0 - offset);
    }
    out
}

/// Pine's ta.stdev (biased), as TradingView publishes it and PineTS runs it: the window's mean, then the mean of the
/// squared deviations from it (two passes). quant-terminal's E[x²] − E[x]² (one pass) lost digits to cancellation.
pub fn stdev(src: &[f64], n: i64) -> Series {
    let m = sma(src, n);
    let mut out = nans(m.len());
    for i in 0..m.len() {
        let mean = m[i];
        if !is_n(mean) {
            continue;
        }
        let mut s = 0.0;
        for j in 0..n {
            let d = at(src, i as i64 - j) - mean;
            s += d * d;
        }
        out[i] = (s / n as f64).sqrt();
    }
    out
}

/// Mean absolute deviation (ta.dev), used by CCI.
pub fn dev(src: &[f64], n: i64) -> Series {
    let m = sma(src, n);
    let mut out = nans(m.len());
    for i in 0..m.len() {
        let mean = m[i];
        if !is_n(mean) {
            continue;
        }
        let mut s = 0.0;
        for j in 0..n {
            s += (at(src, i as i64 - j) - mean).abs();
        }
        out[i] = s / n as f64;
    }
    out
}

pub fn highest(src: &[f64], n: i64) -> Series {
    let mut out = nans(src.len());
    for i in (n - 1).max(0) as usize..src.len() {
        let mut h = f64::NEG_INFINITY;
        for j in 0..n {
            let v = at(src, i as i64 - j);
            if v > h {
                h = v;
            }
        }
        out[i] = h;
    }
    out
}

pub fn lowest(src: &[f64], n: i64) -> Series {
    let mut out = nans(src.len());
    for i in (n - 1).max(0) as usize..src.len() {
        let mut l = f64::INFINITY;
        for j in 0..n {
            let v = at(src, i as i64 - j);
            if v < l {
                l = v;
            }
        }
        out[i] = l;
    }
    out
}

/// Offset (0 or negative) of the highest/lowest value within the last n bars, like ta.highestbars.
pub fn extreme_bars(src: &[f64], n: i64, highest: bool) -> Series {
    let mut out = nans(src.len());
    for i in (n - 1).max(0) as usize..src.len() {
        let mut best = src[i];
        let mut off = 0.0;
        for j in 1..n {
            let v = at(src, i as i64 - j);
            if if highest { v > best } else { v < best } {
                best = v;
                off = -(j as f64);
            }
        }
        out[i] = off;
    }
    out
}

pub fn tr(bars: &[Bar]) -> Series {
    (0..bars.len())
        .map(|i| {
            let b = &bars[i];
            if i == 0 {
                b.high - b.low
            } else {
                js_max(&[b.high - b.low, (b.high - bars[i - 1].close).abs(), (b.low - bars[i - 1].close).abs()])
            }
        })
        .collect()
}

pub fn atr(bars: &[Bar], n: i64) -> Series {
    rma(&tr(bars), n)
}

pub fn crossover(a: &[f64], b: &[f64]) -> Vec<bool> {
    (0..a.len()).map(|i| i > 0 && a[i] > at(b, i as i64) && a[i - 1] <= at(b, i as i64 - 1)).collect()
}
pub fn crossunder(a: &[f64], b: &[f64]) -> Vec<bool> {
    (0..a.len()).map(|i| i > 0 && a[i] < at(b, i as i64) && a[i - 1] >= at(b, i as i64 - 1)).collect()
}
pub fn crossover_value(a: &[f64], b: f64) -> Vec<bool> {
    (0..a.len()).map(|i| i > 0 && a[i] > b && a[i - 1] <= b).collect()
}
pub fn crossunder_value(a: &[f64], b: f64) -> Vec<bool> {
    (0..a.len()).map(|i| i > 0 && a[i] < b && a[i - 1] >= b).collect()
}
/// true/false → 1/0
pub fn cross_numbers(b: &[bool]) -> Series {
    b.iter().map(|&x| if x { 1.0 } else { 0.0 }).collect()
}

/// JS rsiOf.
pub fn rsi(src: &[f64], n: i64) -> Series {
    let ch = change(src, 1);
    let u: Series = ch.iter().map(|&c| if is_n(c) { js_max(&[c, 0.0]) } else { NAN }).collect();
    let d: Series = ch.iter().map(|&c| if is_n(c) { js_max(&[-c, 0.0]) } else { NAN }).collect();
    let up = rma(&u, n);
    let dn = rma(&d, n);
    (0..up.len())
        .map(|i| {
            let (uu, dd) = (up[i], dn[i]);
            if !is_n(uu) || !is_n(dd) {
                NAN
            } else if dd == 0.0 {
                100.0
            } else if uu == 0.0 {
                0.0
            } else {
                100.0 - 100.0 / (1.0 + uu / dd)
            }
        })
        .collect()
}

pub fn stoch_of(src: &[f64], high: &[f64], low: &[f64], n: i64) -> Series {
    let hh = highest(high, n);
    let ll = lowest(low, n);
    (0..src.len())
        .map(|i| {
            let (h, l) = (at(&hh, i as i64), at(&ll, i as i64));
            if h - l == 0.0 {
                NAN
            } else {
                (100.0 * (src[i] - l)) / (h - l)
            }
        })
        .collect()
}

pub fn cum(src: &[f64]) -> Series {
    let mut s = 0.0;
    src.iter()
        .map(|&v| {
            s += if is_n(v) { v } else { 0.0 };
            s
        })
        .collect()
}

/// Value of bar i drawn at bar i + k (k may be negative); longer by max(0, k). A NaN k: new Array(NaN) throws in the JS.
pub fn shift_forward(src: &[f64], k: i64) -> anyhow::Result<Series> {
    if k == K_NAN_LENGTH {
        anyhow::bail!("Invalid array length");
    }
    // Capped at 100,000 bars ahead: nobody looks that far into the future, and a shift of 1e9 allocated 8 GB.
    let k = k.min(100_000);
    let mut out = nans(src.len() + k.max(0) as usize);
    for (i, &v) in src.iter().enumerate() {
        let j = i as i64 + k;
        if j >= 0 {
            out[j as usize] = v;
        }
    }
    Ok(out)
}

/// highest/lowest skip a NaN inside their window; Pine gives na until the whole window is real.
pub fn whole(out: &[f64], src: &[f64], n: i64) -> Series {
    (0..out.len())
        .map(|i| {
            for j in 0..n {
                if !is_n(at(src, i as i64 - j)) {
                    return NAN;
                }
            }
            out[i]
        })
        .collect()
}

/// Pearson correlation of two equal-length arrays (ta.correlation). NaN when either one is flat.
pub fn pearson(x: &[f64], y: &[f64]) -> f64 {
    let n = x.len();
    let (mut sx, mut sy) = (0.0, 0.0);
    for i in 0..n {
        sx += x[i];
        sy += at(y, i as i64);
    }
    let mx = sx / n as f64;
    let my = sy / n as f64;
    let (mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0);
    for i in 0..n {
        let dx = x[i] - mx;
        let dy = at(y, i as i64) - my;
        sxy += dx * dy;
        sxx += dx * dx;
        syy += dy * dy;
    }
    if js_truthy(sxx) && js_truthy(syy) {
        sxy / (sxx * syy).sqrt()
    } else {
        NAN
    }
}

/// Ranks 1..n from lowest to highest; tied values share the average of the ranks they span (by sorting; a NaN gets 0.5).
pub fn avg_ranks(v: &[f64]) -> Series {
    let mut out = vec![0.5; v.len()];
    let mut idx: Vec<usize> = (0..v.len()).filter(|&i| !v[i].is_nan()).collect();
    idx.sort_by(|&a, &b| v[a].partial_cmp(&v[b]).unwrap());
    let mut i = 0;
    while i < idx.len() {
        let mut j = i + 1;
        while j < idx.len() && v[idx[j]] == v[idx[i]] {
            j += 1;
        }
        let rank = i as f64 + ((j - i) as f64 + 1.0) / 2.0;
        for k in i..j {
            out[idx[k]] = rank;
        }
        i = j;
    }
    out
}

/// Share of the n values before this one that are lower or equal, in percent (ta.percentrank).
pub fn percent_rank(src: &[f64], n: i64) -> Series {
    (0..src.len())
        .map(|i| {
            let v = src[i];
            if (i as i64) < n || !is_n(v) {
                return NAN;
            }
            let mut less = 0;
            for j in 1..=n {
                let w = at(src, i as i64 - j);
                if !is_n(w) {
                    return NAN;
                }
                if w <= v {
                    less += 1;
                }
            }
            (100.0 * less as f64) / n as f64
        })
        .collect()
}

/// Consecutive-close streak: +1, +2, ... on up closes, -1, -2, ... on down closes, 0 when unchanged.
pub fn updown_streak(src: &[f64]) -> Series {
    let mut ud = 0.0;
    (0..src.len())
        .map(|i| {
            let v = src[i];
            if i == 0 || v == src[i - 1] {
                ud = 0.0;
            } else if v > src[i - 1] {
                ud = if ud <= 0.0 { 1.0 } else { ud + 1.0 };
            } else {
                ud = if ud >= 0.0 { -1.0 } else { ud - 1.0 };
            }
            ud
        })
        .collect()
}

/// ta.swma: weights 1, 2, 2, 1 over the last four values.
pub fn swma(src: &[f64]) -> Series {
    (0..src.len())
        .map(|i| if i >= 3 { (src[i - 3] + 2.0 * src[i - 2] + 2.0 * src[i - 1] + src[i]) / 6.0 } else { NAN })
        .collect()
}

fn floor_div(a: i64, b: i64) -> i64 {
    a.div_euclid(b)
}

/// A market's trading day when it isn't the UTC calendar day: its time zone and the minutes after local midnight it
/// starts at (at or after noon: the evening before the date it trades for, as smc::Resampler).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Session {
    pub tz: chrono_tz::Tz,
    pub day_start_minutes: i64,
}

/// The trading day of a symbol's exchange ("CME:ES1!"): the CME group's futures open at 17:00 Chicago the evening
/// before, so a UTC day reset the VWAP an hour or two into the session and mixed two sessions in the previous day's
/// high / low and the pivots. None (UTC days) for anything else, crypto included.
pub fn exchange_session(symbol: &str) -> Option<Session> {
    let (ex, _) = symbol.split_once(':')?;
    matches!(ex.to_ascii_uppercase().as_str(), "CME" | "CBOT" | "NYMEX" | "COMEX")
        .then_some(Session { tz: chrono_tz::America::Chicago, day_start_minutes: 17 * 60 })
}

/// The session of the symbol the indicators are computed for (the chart's, or charts.compute's: pine_ind's
/// ChartScope / SymbolScope); None where no symbol is set (the tester, the technical data), which keeps UTC days.
pub fn current_session() -> Option<Session> {
    exchange_session(&crate::core::pine_ind::current_symbol())
}

/// Period key used by VWAP resets and pivot points. Times are UTC seconds.
pub fn period_key(t: i64, period: &str) -> String {
    period_key_in(t, period, None)
}

/// period_key on a market's trading days (None: UTC days). Same keys; the date is the trading date.
pub fn period_key_in(t: i64, period: &str, session: Option<&Session>) -> String {
    if let Some(s) = session {
        if let Some(local) = chrono::DateTime::from_timestamp(t, 0).map(|d| d.with_timezone(&s.tz).naive_local()) {
            let m = s.day_start_minutes.rem_euclid(1440);
            let evening = if m >= 720 { 1440 } else { 0 };
            let date = (local + chrono::Duration::minutes(evening - m)).date();
            let day = (date - chrono::NaiveDate::from_ymd_opt(1970, 1, 1).unwrap()).num_days();
            return period_key_utc(day * 86400, period);
        }
    }
    period_key_utc(t, period)
}

fn period_key_utc(t: i64, period: &str) -> String {
    let day = floor_div(t, 86400);
    if period == "day" || period == "month" || period == "year" {
        // new Date(t * 1000) is an Invalid Date beyond ±8.64e15 ms.
        if !(-8_640_000_000_000..=8_640_000_000_000).contains(&t) {
            return match period {
                "day" => "NaN-NaN-NaN".into(),
                "month" => "NaN-NaN".into(),
                _ => "NaN".into(),
            };
        }
        let (y, m, d) = civil_from_days(day);
        return match period {
            "day" => format!("{}-{}-{}", y, m - 1, d),
            "month" => format!("{}-{}", y, m - 1),
            _ => y.to_string(),
        };
    }
    // ISO week, Monday start
    format!("w{}", floor_div(day + 3, 7))
}

/// Civil date (y, m 1-12, d) from days since 1970-01-01 (H. Hinnant's algorithm).
pub fn civil_from_days(day: i64) -> (i64, i64, i64) {
    let z = day + 719_468;
    let era = floor_div(z, 146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    (y, m, d)
}

fn marker(time: i64, position: &str, shape: &str, color: &str, text: &str) -> Marker {
    Marker { time, position: position.into(), shape: shape.into(), color: color.into(), text: text.into(), extra: Default::default() }
}

// ---------- candle patterns ----------
pub fn candle_patterns(bars: &[Bar]) -> Vec<Marker> {
    let mut markers = vec![];
    for i in 2..bars.len() {
        let (b, p, pp) = (&bars[i], &bars[i - 1], &bars[i - 2]);
        let body = (b.close - b.open).abs();
        let range = js_or(b.high - b.low, 1e-12);
        let upper = b.high - js_max(&[b.open, b.close]);
        let lower = js_min(&[b.open, b.close]) - b.low;
        let p_body = (p.close - p.open).abs();
        let bull = b.close > b.open;
        let p_bull = p.close > p.open;
        let mut name = "";
        let mut up = true;
        if !p_bull && bull && b.open <= p.close && b.close >= p.open && body > p_body {
            name = "Engulfing";
        } else if p_bull && !bull && b.open >= p.close && b.close <= p.open && body > p_body {
            name = "Engulfing";
            up = false;
        } else if lower >= 2.0 * body && upper <= body * 0.5 && body / range < 0.35 {
            name = "Hammer";
        } else if upper >= 2.0 * body && lower <= body * 0.5 && body / range < 0.35 {
            name = "Star";
            up = false;
        } else if pp.close < pp.open && (p.close - p.open).abs() / js_or(p.high - p.low, 1.0) < 0.3 && bull && b.close > (pp.open + pp.close) / 2.0 {
            name = "Star";
        } else if pp.close > pp.open && (p.close - p.open).abs() / js_or(p.high - p.low, 1.0) < 0.3 && !bull && b.close < (pp.open + pp.close) / 2.0 {
            name = "Star";
            up = false;
        }
        if !name.is_empty() {
            markers.push(marker(
                b.time,
                if up { "belowBar" } else { "aboveBar" },
                if up { "arrowUp" } else { "arrowDown" },
                if up { "#26a69a" } else { "#ef5350" },
                name,
            ));
        }
    }
    markers
}

/// Pivot highs and lows like ta.pivothigh / ta.pivotlow: a bar is a pivot once `right` later bars have closed and
/// nothing in its window of left + right + 1 bars beats it. Ties go to the earlier bar. The label shows its price.
pub fn pivot_markers(bars: &[Bar], left: i64, right: i64) -> anyhow::Result<Vec<Marker>> {
    let mut markers = vec![];
    let mut c = left;
    while c + right < bars.len() as i64 {
        let mut is_high = true;
        let mut is_low = true;
        for j in 1..=left {
            if bar_at(bars, c - j, "high")?.high >= bar_at(bars, c, "high")?.high {
                is_high = false;
            }
            if bar_at(bars, c - j, "low")?.low <= bar_at(bars, c, "low")?.low {
                is_low = false;
            }
        }
        for j in 1..=right {
            if bar_at(bars, c + j, "high")?.high > bar_at(bars, c, "high")?.high {
                is_high = false;
            }
            if bar_at(bars, c + j, "low")?.low < bar_at(bars, c, "low")?.low {
                is_low = false;
            }
        }
        if is_high {
            let b = bar_at(bars, c, "time")?;
            markers.push(marker(b.time, "aboveBar", "circle", "#ef5350", &number_to_string(b.high)));
        }
        if is_low {
            let b = bar_at(bars, c, "time")?;
            markers.push(marker(b.time, "belowBar", "circle", "#26a69a", &number_to_string(b.low)));
        }
        c += 1;
    }
    Ok(markers)
}

/// Williams fractals with the rules of TradingView's built-in: the n bars after the fractal bar must be strictly
/// lower (higher for a down fractal); before it there must be n strictly lower bars, optionally behind up to four
/// bars that only match it. Marked on the fractal bar, so the newest n bars never carry one.
pub fn fractal_markers(bars: &[Bar], n: i64) -> anyhow::Result<Vec<Marker>> {
    let len = bars.len() as i64;
    let high = |i: i64| if i >= 0 && i < len { bars[i as usize].high } else { NAN };
    let low = |i: i64| if i >= 0 && i < len { -bars[i as usize].low } else { NAN };
    let is_fractal = |c: i64, val: &dyn Fn(i64) -> f64| -> bool {
        let x = val(c);
        for j in 1..=n {
            if !(val(c + j) < x) {
                return false;
            }
        }
        for k in 0..=4 {
            let mut ok = true;
            for j in 1..=k {
                if !(val(c - j) <= x) {
                    ok = false;
                }
            }
            let mut j = 1;
            while j <= n && ok {
                if !(val(c - k - j) < x) {
                    ok = false;
                }
                j += 1;
            }
            if ok {
                return true;
            }
        }
        false
    };
    let mut markers = vec![];
    let mut c = n;
    while c + n < len {
        if is_fractal(c, &high) {
            markers.push(marker(bar_at(bars, c, "time")?.time, "aboveBar", "arrowDown", "#ef5350", ""));
        }
        if is_fractal(c, &low) {
            markers.push(marker(bar_at(bars, c, "time")?.time, "belowBar", "arrowUp", "#26a69a", ""));
        }
        c += 1;
    }
    Ok(markers)
}

pub struct Macd {
    pub macd: Series,
    pub signal: Series,
    pub hist: Series,
    pub colors: Vec<String>,
}
pub fn macd_from(s: &[f64], fast: i64, slow: i64, signal: i64) -> Macd {
    let f = ema(s, fast);
    let sl = ema(s, slow);
    let macd: Series = (0..f.len()).map(|i| f[i] - sl[i]).collect();
    let sig = ema(&macd, signal);
    let hist: Series = (0..macd.len()).map(|i| macd[i] - sig[i]).collect();
    let colors = (0..hist.len())
        .map(|i| {
            let v = hist[i];
            let prev = if i > 0 { hist[i - 1] } else { 0.0 };
            if v >= 0.0 {
                if v >= prev { "#26a69a" } else { "#b2dfdb" }
            } else if v <= prev {
                "#ef5350"
            } else {
                "#ffcdd2"
            }
            .to_string()
        })
        .collect();
    Macd { macd, signal: sig, hist, colors }
}

pub struct Dmi {
    pub plus: Series,
    pub minus: Series,
    pub adx: Series,
}
pub fn dmi_of(bars: &[Bar], di_len: i64, adx_len: i64) -> Dmi {
    let t = tr(bars);
    let n = bars.len();
    let (mut plus_dm, mut minus_dm, mut t1) = (nans(n), nans(n), nans(n));
    for i in 1..n {
        let up = bars[i].high - bars[i - 1].high;
        let down = bars[i - 1].low - bars[i].low;
        plus_dm[i] = if up > down && up > 0.0 { up } else { 0.0 };
        minus_dm[i] = if down > up && down > 0.0 { down } else { 0.0 };
        t1[i] = t[i];
    }
    let trur = rma(&t1, di_len);
    let mut plus = rma(&plus_dm, di_len);
    let mut minus = rma(&minus_dm, di_len);
    for i in 0..n {
        plus[i] = (100.0 * plus[i]) / trur[i];
        minus[i] = (100.0 * minus[i]) / trur[i];
    }
    let dx: Series = (0..n)
        .map(|i| {
            let s = plus[i] + minus[i];
            (plus[i] - minus[i]).abs() / if s == 0.0 { 1.0 } else { s }
        })
        .collect();
    let adx = rma(&dx, adx_len).into_iter().map(|v| 100.0 * v).collect();
    Dmi { plus, minus, adx }
}

pub fn psar_of(bars: &[Bar], start: f64, inc: f64, max: f64) -> Series {
    let mut out = nans(bars.len());
    if bars.len() < 2 {
        return out;
    }
    let mut up = bars[1].close >= bars[0].close;
    let mut af = start;
    let mut ep = if up { bars[0].high } else { bars[0].low };
    let mut sar = if up { bars[0].low } else { bars[0].high };
    for i in 1..bars.len() {
        let (b, p) = (&bars[i], &bars[i - 1]);
        sar += af * (ep - sar);
        if up {
            sar = js_min(&[sar, p.low, if i > 1 { bars[i - 2].low } else { p.low }]);
            if b.low < sar {
                up = false;
                sar = ep;
                ep = b.low;
                af = start;
            } else if b.high > ep {
                ep = b.high;
                af = js_min(&[af + inc, max]);
            }
        } else {
            sar = js_max(&[sar, p.high, if i > 1 { bars[i - 2].high } else { p.high }]);
            if b.high > sar {
                up = true;
                sar = ep;
                ep = b.high;
                af = start;
            } else if b.low < ep {
                ep = b.low;
                af = js_min(&[af + inc, max]);
            }
        }
        out[i] = sar;
    }
    out
}

pub struct Supertrend {
    pub st: Series,
    pub dir: Series,
}
pub fn supertrend_of(bars: &[Bar], factor: f64, atr_len: i64) -> Supertrend {
    let a = atr(bars, atr_len);
    let mut r = Supertrend { st: nans(bars.len()), dir: nans(bars.len()) };
    let (mut prev_upper, mut prev_lower, mut prev_st) = (NAN, NAN, NAN);
    for i in 0..bars.len() {
        let b = &bars[i];
        let mid = (b.high + b.low) / 2.0;
        if !is_n(a[i]) {
            continue;
        }
        let mut upper = mid + factor * a[i];
        let mut lower = mid - factor * a[i];
        let prev_close = if i > 0 { bars[i - 1].close } else { NAN };
        if is_n(prev_lower) {
            lower = if lower > prev_lower || prev_close < prev_lower { lower } else { prev_lower };
        }
        if is_n(prev_upper) {
            upper = if upper < prev_upper || prev_close > prev_upper { upper } else { prev_upper };
        }
        let d = if !is_n(prev_st) {
            1.0
        } else if prev_st == prev_upper {
            if b.close > upper { -1.0 } else { 1.0 }
        } else if b.close < lower {
            1.0
        } else {
            -1.0
        };
        r.st[i] = if d == -1.0 { lower } else { upper };
        r.dir[i] = d;
        prev_upper = upper;
        prev_lower = lower;
        prev_st = r.st[i];
    }
    r
}

/// Volatility Stop: a trailing stop that rides the best close of the trend minus a multiple of ATR, and flips
/// (restarting from the closing price) when the close crosses it. While ATR is still warming up it uses the raw true range.
pub fn vstop_of(bars: &[Bar], length: i64, factor: f64) -> IndResult {
    let a = atr(bars, length);
    let t = tr(bars);
    let mut up = nans(bars.len());
    let mut down = nans(bars.len());
    let (mut max, mut min, mut stop) = (NAN, NAN, NAN);
    let mut uptrend = true;
    for i in 0..bars.len() {
        let b = &bars[i];
        let m = if is_n(a[i]) { a[i] * factor } else { t[i] };
        max = if i > 0 { js_max(&[max, b.close]) } else { b.close };
        min = if i > 0 { js_min(&[min, b.close]) } else { b.close };
        stop = if !is_n(stop) {
            b.close
        } else if uptrend {
            js_max(&[stop, max - m])
        } else {
            js_min(&[stop, min + m])
        };
        let was = uptrend;
        uptrend = b.close - stop >= 0.0;
        if uptrend != was {
            max = b.close;
            min = b.close;
            stop = if uptrend { max - m } else { min + m };
        }
        if uptrend {
            up[i] = stop;
        } else {
            down[i] = stop;
        }
    }
    let mut r = IndResult::default();
    r.put("up", up);
    r.put("down", down);
    r
}

/// Zig Zag: follow the current leg's extreme and call it a pivot once price has reversed `deviation` percent from it,
/// provided the extreme is at least `depth` bars after the previous pivot. A move through the previous pivot's
/// price before that happens means the pivot was not the end of its swing, so it moves to the new extreme.
/// The line runs straight between pivots and the unconfirmed last leg ends at its latest extreme.
pub fn zigzag_of(bars: &[Bar], deviation: f64, depth: f64) -> Series {
    #[derive(Clone, Copy)]
    struct Piv {
        i: usize,
        price: f64,
    }
    let n = bars.len();
    let mut out = nans(n);
    let dev = deviation / 100.0;
    let mut piv: Vec<Piv> = vec![];
    let mut dir = 0;
    let mut ext = 0usize;
    let (mut hi_i, mut lo_i) = (0usize, 0usize);
    for i in 1..n {
        let b = &bars[i];
        if dir == 0 {
            if b.high > bars[hi_i].high {
                hi_i = i;
            }
            if b.low < bars[lo_i].low {
                lo_i = i;
            }
            if i > hi_i && b.low <= bars[hi_i].high * (1.0 - dev) {
                piv.push(Piv { i: hi_i, price: bars[hi_i].high });
                dir = -1;
                ext = i;
            } else if i > lo_i && b.high >= bars[lo_i].low * (1.0 + dev) {
                piv.push(Piv { i: lo_i, price: bars[lo_i].low });
                dir = 1;
                ext = i;
            }
            continue;
        }
        let last = *piv.last().unwrap();
        if dir == 1 {
            if b.high > bars[ext].high {
                ext = i;
            } else if b.low <= bars[ext].high * (1.0 - dev) && (ext as f64 - last.i as f64) >= depth {
                piv.push(Piv { i: ext, price: bars[ext].high });
                dir = -1;
                ext = i;
            } else if b.low < last.price {
                *piv.last_mut().unwrap() = Piv { i, price: b.low };
                ext = i;
            }
        } else if b.low < bars[ext].low {
            ext = i;
        } else if b.high >= bars[ext].low * (1.0 + dev) && (ext as f64 - last.i as f64) >= depth {
            piv.push(Piv { i: ext, price: bars[ext].low });
            dir = 1;
            ext = i;
        } else if b.high > last.price {
            *piv.last_mut().unwrap() = Piv { i, price: b.high };
            ext = i;
        }
    }
    if dir != 0 && ext > piv.last().unwrap().i {
        piv.push(Piv { i: ext, price: if dir == 1 { bars[ext].high } else { bars[ext].low } });
    }
    for k in 0..piv.len() {
        let a = piv[k];
        out[a.i] = a.price;
        if k + 1 < piv.len() {
            let b = piv[k + 1];
            for i in a.i + 1..b.i {
                out[i] = a.price + ((b.price - a.price) * (i - a.i) as f64) / (b.i - a.i) as f64;
            }
        }
    }
    out
}

pub fn pivots_of(bars: &[Bar], period: &str) -> IndResult {
    let session = current_session();
    let mut per = period.to_string();
    if per == "auto" {
        let step = if bars.len() > 1 { bars[1].time - bars[0].time } else { 86400 };
        per = if step <= 900 {
            "day"
        } else if step < 86400 {
            "week"
        } else if step < 7 * 86400 {
            "month"
        } else {
            "year"
        }
        .into();
    }
    let n = bars.len();
    let (mut pp, mut r1, mut s1, mut r2, mut s2, mut r3, mut s3) = (nans(n), nans(n), nans(n), nans(n), nans(n), nans(n), nans(n));
    let mut brk = vec![false; n];
    let mut key: Option<String> = None;
    let mut cur: Option<(f64, f64, f64)> = None;
    let mut prev: Option<(f64, f64, f64)> = None;
    for i in 0..n {
        let b = &bars[i];
        let k = period_key_in(b.time, &per, session.as_ref());
        if key.as_deref() != Some(k.as_str()) {
            if cur.is_some() {
                prev = cur;
            }
            cur = Some((b.high, b.low, b.close));
            key = Some(k);
            brk[i] = true;
        } else if let Some(c) = cur.as_mut() {
            c.0 = js_max(&[c.0, b.high]);
            c.1 = js_min(&[c.1, b.low]);
            c.2 = b.close;
        }
        if let Some((h, l, c)) = prev {
            let p = (h + l + c) / 3.0;
            pp[i] = p;
            r1[i] = 2.0 * p - l;
            s1[i] = 2.0 * p - h;
            r2[i] = p + (h - l);
            s2[i] = p - (h - l);
            r3[i] = h + 2.0 * (p - l);
            s3[i] = l - 2.0 * (h - p);
        }
    }
    let mut r = IndResult::default();
    r.put("p", pp);
    r.put("r1", r1);
    r.put("s1", s1);
    r.put("r2", r2);
    r.put("s2", s2);
    r.put("r3", r3);
    r.put("s3", s3);
    r.put_breaks(brk);
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(m: u32, d: u32, h: u32, mi: u32) -> i64 {
        chrono::NaiveDate::from_ymd_opt(2026, m, d).unwrap().and_hms_opt(h, mi, 0).unwrap().and_utc().timestamp()
    }

    #[test]
    fn cme_periods_follow_the_17_00_chicago_session() {
        let cme = exchange_session("CME:ES1!");
        assert_eq!(cme, Some(Session { tz: chrono_tz::America::Chicago, day_start_minutes: 17 * 60 }));
        assert!(exchange_session("BINANCE:BTCUSDT").is_none() && exchange_session("ES1!").is_none() && exchange_session("").is_none());
        let k = |t, p| period_key_in(t, p, cme.as_ref());
        // Sunday 7 June 2026 17:30 CDT (22:30 UTC) opens Monday 8 June's session; 16:59 Monday is still it, 17:00 is not
        assert_eq!(k(utc(6, 7, 22, 30), "day"), "2026-5-8");
        assert_eq!(k(utc(6, 8, 21, 59), "day"), "2026-5-8");
        assert_eq!(k(utc(6, 8, 22, 0), "day"), "2026-5-9");
        assert_eq!(k(utc(6, 5, 20, 59), "day"), "2026-5-5", "Friday 15:59 CDT");
        // the week from Sunday evening; Friday is the week before's
        assert_eq!(k(utc(6, 7, 22, 30), "week"), k(utc(6, 10, 15, 0), "week"));
        assert_ne!(k(utc(6, 7, 22, 30), "week"), k(utc(6, 5, 20, 0), "week"));
        // Sunday 31 May 18:00 CDT trades for June
        assert_eq!(k(utc(5, 31, 23, 0), "month"), "2026-5");
        // without a session: UTC days, as before
        assert_eq!(period_key_in(utc(6, 7, 22, 30), "day", None), period_key(utc(6, 7, 22, 30), "day"));
        assert_eq!(period_key(utc(6, 7, 22, 30), "day"), "2026-5-7");
    }

    #[test]
    fn vwap_of_a_cme_chart_resets_at_the_session_open() {
        // hourly bars from Monday 8 June 2026 20:00 UTC (15:00 CDT) to 00:00 UTC: the new session opens at 22:00 UTC
        let bars: Vec<Bar> = (0..5).map(|h| Bar { time: utc(6, 8, 20, 0) + h * 3600, open: 10.0, high: 10.0 + h as f64, low: 10.0, close: 10.0, volume: 1.0 }).collect();
        let fresh_at = |r: &IndResult| r.breaks.iter().position(|&b| b);
        let plain = crate::core::ind::compute("vwap", &bars, &Params::new()).unwrap();
        let cme = {
            let _s = crate::core::pine_ind::SymbolScope::new("CME:ES1!");
            crate::core::ind::compute("vwap", &bars, &Params::new()).unwrap()
        };
        assert_eq!(fresh_at(&plain), Some(4), "UTC: at 00:00 UTC");
        assert_eq!(fresh_at(&cme), Some(2), "CME: at 17:00 Chicago");
    }
}
