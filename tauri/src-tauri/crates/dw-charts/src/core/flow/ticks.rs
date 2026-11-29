//! Prices as whole numbers of ticks, never as floating-point keys (port of charts/core/Ticks.h).
//!
//! Exchanges write prices as decimal text ("63951.20"). [`parse_decimal`] keeps them exact (mantissa × 10^exp), and
//! [`TickScale::ticks_of`] turns one into its tick count with integer arithmetic only, so two trades at the same price
//! always land on the same level. Prices computed by the app (a zoom level, a grid row) use the double path, rounded to
//! the nearest tick.

/// value = mant × 10^exp, with exp <= 0 and trailing fraction zeros dropped ("63981.93000000" → 6398193, -2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Decimal {
    pub mant: i64,
    pub exp: i32,
    pub ok: bool,
}

const POW10: [f64; 23] = [1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16, 1e17, 1e18, 1e19, 1e20, 1e21, 1e22];

impl Decimal {
    /// Correctly rounded (the same double strtod gives) while |mant| < 2^53 and exp >= -22: both operands are exact
    /// doubles and IEEE division rounds once. Outside that range (never seen in Binance prices or sizes): pow.
    pub fn to_f64(&self) -> f64 {
        if !self.ok {
            return f64::NAN;
        }
        let lim = 1i64 << 53;
        if self.exp <= 0 && self.exp >= -22 && self.mant < lim && self.mant > -lim {
            return self.mant as f64 / POW10[(-self.exp) as usize];
        }
        self.mant as f64 * 10f64.powi(self.exp)
    }
}

/// Parses `s` from its first character: optional '-', digits, optional '.' and digits. No exponent, no spaces.
/// Returns the decimal and the number of bytes taken. ok = false for no digits or more significant digits than an
/// int64 holds.
pub fn parse_decimal_prefix(s: &[u8]) -> (Decimal, usize) {
    let mut d = Decimal::default();
    let (mut neg, mut any, mut frac) = (false, false, false);
    let mut pending_zeros = 0;
    let mut p = 0;
    if p < s.len() && s[p] == b'-' {
        neg = true;
        p += 1;
    }
    const K_MAX: i64 = i64::MAX / 10 - 9;
    const K_MIN_EXP: i32 = -30;
    while p < s.len() {
        let c = s[p];
        if c == b'.' && !frac {
            frac = true;
            p += 1;
            continue;
        }
        if !c.is_ascii_digit() {
            break;
        }
        any = true;
        let digit = (c - b'0') as i64;
        if frac && digit == 0 {
            pending_zeros += 1;
            p += 1;
            continue;
        }
        while pending_zeros > 0 {
            if d.mant > K_MAX || d.exp <= K_MIN_EXP {
                return (Decimal::default(), p);
            }
            d.mant *= 10;
            d.exp -= 1;
            pending_zeros -= 1;
        }
        if d.mant > K_MAX || (frac && d.exp <= K_MIN_EXP) {
            return (Decimal::default(), p);
        }
        d.mant = d.mant * 10 + digit;
        if frac {
            d.exp -= 1;
        }
        p += 1;
    }
    if !any {
        return (Decimal::default(), p);
    }
    if neg {
        d.mant = -d.mant;
    }
    d.ok = true;
    (d, p)
}

/// The decimal at the start of `s` (what follows it is ignored; [`parse_decimal_prefix`] says where it stopped).
pub fn parse_decimal(s: &str) -> Decimal {
    parse_decimal_prefix(s.as_bytes()).0
}

/// A price grid: one tick = `tick` (the exchange's PRICE_FILTER tickSize).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TickScale {
    pub tick: Decimal,
    pub step: f64,
}

impl TickScale {
    pub fn new(t: Decimal) -> TickScale {
        TickScale { tick: t, step: t.to_f64() }
    }
    pub fn valid(&self) -> bool {
        self.tick.ok && self.tick.mant > 0
    }
    /// Exact tick count of an exchange price: price / tick with integers (i128). A price between two ticks goes to the
    /// nearest one, halves away from 0. None when it can't be counted.
    pub fn try_ticks_of(&self, price: &Decimal) -> Option<i64> {
        if !price.ok || !self.valid() {
            return None;
        }
        let e = price.exp - self.tick.exp;
        if !(-18..=18).contains(&e) {
            return None;
        }
        let (mut num, mut den) = (price.mant as i128, self.tick.mant as i128);
        for _ in 0..e.max(0) {
            num *= 10;
        }
        for _ in 0..(-e).max(0) {
            den *= 10;
        }
        let mut q = num / den;
        let r = num % den;
        if r != 0 {
            let twice = r.abs() * 2;
            if twice >= den {
                q += if num < 0 { -1 } else { 1 };
            }
        }
        let lim = 1i128 << 62;
        if q > lim || q < -lim {
            return None;
        }
        Some(q as i64)
    }
    pub fn ticks_of(&self, price: &Decimal) -> i64 {
        self.try_ticks_of(price).unwrap_or(0)
    }
    /// A computed price (zoom, grid): nearest tick. Out of range or NaN gives 0.
    pub fn ticks_of_f64(&self, price: f64) -> i64 {
        let q = price / self.step;
        if q.abs() < 4e18 {
            q.round() as i64
        } else {
            0
        }
    }
    /// Price of a tick count. Correctly rounded while t·tm < 2^53.
    pub fn price_of(&self, t: i64) -> f64 {
        Decimal { mant: t.wrapping_mul(self.tick.mant), exp: self.tick.exp, ok: true }.to_f64()
    }
}

/// Level of t when levels are n ticks wide: floor(t / n) · n, also for negative t.
pub fn group_floor(t: i64, n: i64) -> i64 {
    if n <= 1 {
        return t;
    }
    let mut q = t / n;
    if t % n != 0 && ((t < 0) != (n < 0)) {
        q -= 1;
    }
    q * n
}
