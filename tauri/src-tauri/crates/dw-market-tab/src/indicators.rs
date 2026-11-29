//! Plain indicator maths over bar series (oldest first), port of the Qt app's src/analytics/Indicators. Every output
//! vector has the input's length; values before the warm-up are NaN.
pub use dw_market::candles::Bar;

pub fn closes(b: &[Bar]) -> Vec<f64> {
    b.iter().map(|x| x.c).collect()
}

pub fn sma(v: &[f64], n: usize) -> Vec<f64> {
    let mut o = vec![f64::NAN; v.len()];
    if n == 0 {
        return o;
    }
    let (mut s, mut cnt) = (0.0, 0);
    for i in 0..v.len() {
        s += v[i];
        cnt += 1;
        if cnt > n {
            s -= v[i - n];
            cnt -= 1;
        }
        if cnt == n {
            o[i] = s / n as f64;
        }
    }
    o
}

/// EMA seeded with the SMA of the first n values (the usual charting convention).
pub fn ema(v: &[f64], n: usize) -> Vec<f64> {
    let mut o = vec![f64::NAN; v.len()];
    if n == 0 || v.len() < n {
        return o;
    }
    let mut e = v[..n].iter().sum::<f64>() / n as f64;
    o[n - 1] = e;
    let k = 2.0 / (n as f64 + 1.0);
    for i in n..v.len() {
        e += k * (v[i] - e);
        o[i] = e;
    }
    o
}

/// Wilder RSI: average gain / loss smoothed with alpha = 1/n, seeded with the simple mean of the first n changes.
pub fn rsi(v: &[f64], n: usize) -> Vec<f64> {
    let mut o = vec![f64::NAN; v.len()];
    if n == 0 || v.len() <= n {
        return o;
    }
    let (mut g, mut l) = (0.0, 0.0);
    for i in 1..=n {
        let d = v[i] - v[i - 1];
        if d > 0.0 {
            g += d.abs();
        } else {
            l += d.abs();
        }
    }
    g /= n as f64;
    l /= n as f64;
    let val = |g: f64, l: f64| if l == 0.0 { if g == 0.0 { 50.0 } else { 100.0 } } else { 100.0 - 100.0 / (1.0 + g / l) };
    o[n] = val(g, l);
    let nf = n as f64;
    for i in n + 1..v.len() {
        let d = v[i] - v[i - 1];
        g = (g * (nf - 1.0) + if d > 0.0 { d } else { 0.0 }) / nf;
        l = (l * (nf - 1.0) + if d < 0.0 { -d } else { 0.0 }) / nf;
        o[i] = val(g, l);
    }
    o
}

/// Wilder ATR over true range (high-low, |high-prev close|, |low-prev close|).
pub fn atr(b: &[Bar], n: usize) -> Vec<f64> {
    let mut o = vec![f64::NAN; b.len()];
    if n == 0 || b.len() <= n {
        return o;
    }
    let tr = |i: usize| {
        let hl = b[i].h - b[i].l;
        if i == 0 {
            return hl;
        }
        hl.max((b[i].h - b[i - 1].c).abs()).max((b[i].l - b[i - 1].c).abs())
    };
    let nf = n as f64;
    let mut a = (1..=n).map(tr).sum::<f64>() / nf;
    o[n] = a;
    for i in n + 1..b.len() {
        a = (a * (nf - 1.0) + tr(i)) / nf;
        o[i] = a;
    }
    o
}

/// Rate of change in percent over n bars.
pub fn roc(v: &[f64], n: usize) -> Vec<f64> {
    let mut o = vec![f64::NAN; v.len()];
    for i in n..v.len() {
        if v[i - n] != 0.0 {
            o[i] = (v[i] / v[i - n] - 1.0) * 100.0;
        }
    }
    o
}

/// Standard deviation of log returns over the last n returns ending at each bar, annualised, in percent.
pub fn realized_vol(c: &[f64], n: usize, ppy: f64) -> Vec<f64> {
    let mut o = vec![f64::NAN; c.len()];
    if n < 2 {
        return o;
    }
    let mut r = vec![f64::NAN; c.len()];
    for i in 1..c.len() {
        if c[i] > 0.0 && c[i - 1] > 0.0 {
            r[i] = (c[i] / c[i - 1]).ln();
        }
    }
    for i in n..c.len() {
        let (mut s, mut s2, mut k) = (0.0, 0.0, 0usize);
        for &x in &r[i + 1 - n..=i] {
            if x.is_finite() {
                s += x;
                s2 += x * x;
                k += 1;
            }
        }
        if k < n / 2 + 1 {
            continue;
        }
        let m = s / k as f64;
        let var = ((s2 - k as f64 * m * m) / (k as f64 - 1.0)).max(0.0);
        o[i] = var.sqrt() * ppy.sqrt() * 100.0;
    }
    o
}

/// Share (0..100) of the finite values of v[from..to) that are <= x. NaN if none.
pub fn percentile_rank(v: &[f64], from: i64, to: i64, x: f64) -> f64 {
    let from = from.max(0) as usize;
    let to = (to.max(0) as usize).min(v.len());
    let (mut n, mut le) = (0, 0);
    for &y in v.get(from..to).unwrap_or(&[]) {
        if y.is_finite() {
            n += 1;
            if y <= x {
                le += 1;
            }
        }
    }
    if n > 0 { 100.0 * le as f64 / n as f64 } else { f64::NAN }
}

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Swing {
    pub index: usize,
    pub price: f64,
    pub high: bool,
}

/// 3-bar (order 1) or 5-bar (order 2) fractal swings: a bar whose high is strictly above the highs of the `order` bars
/// on each side is a swing high (equal neighbours make no swing); lows mirror it. The last `order` bars hold none.
pub fn swings(b: &[Bar], order: usize) -> Vec<Swing> {
    let mut out = vec![];
    if b.len() < 2 * order + 1 {
        return out;
    }
    for i in order..b.len() - order {
        let (mut hi, mut lo) = (true, true);
        for k in 1..=order {
            if !(hi || lo) {
                break;
            }
            if !(b[i].h > b[i - k].h && b[i].h > b[i + k].h) {
                hi = false;
            }
            if !(b[i].l < b[i - k].l && b[i].l < b[i + k].l) {
                lo = false;
            }
        }
        if hi {
            out.push(Swing { index: i, price: b[i].h, high: true });
        }
        if lo {
            out.push(Swing { index: i, price: b[i].l, high: false });
        }
    }
    out
}

pub fn last(v: &[f64]) -> f64 {
    v.last().copied().unwrap_or(f64::NAN)
}
