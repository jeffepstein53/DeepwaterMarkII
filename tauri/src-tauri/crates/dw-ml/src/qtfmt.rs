//! Numbers as the Qt code writes them (QString::number / QString::arg), so files, fingerprints and the agents' texts read
//! the same as the Qt app's: 'f' with a fixed number of decimals, 'g' with a precision (trailing zeros dropped, exponent
//! of at least two digits: "1e-05").

/// QString::number(v, 'f', dec)
pub fn f(v: f64, dec: usize) -> String {
    if v.is_nan() {
        return "nan".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "inf".into() } else { "-inf".into() };
    }
    let s = format!("{v:.dec$}");
    // Qt writes "-0.0" for tiny negatives as C's printf does; keep Rust's (the same)
    s
}

/// QString::number(v, 'g', prec)
pub fn g(v: f64, prec: usize) -> String {
    if v.is_nan() {
        return "nan".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "inf".into() } else { "-inf".into() };
    }
    if v == 0.0 {
        return if v.is_sign_negative() { "-0".into() } else { "0".into() };
    }
    let p = prec.max(1);
    // the exponent once rounded to p significant digits
    let e = format!("{:.*e}", p - 1, v);
    let (mant, exp) = e.split_once('e').unwrap_or((&e, "0"));
    let x: i32 = exp.parse().unwrap_or(0);
    if x < -4 || x >= p as i32 {
        let m = trim_zeros(mant);
        format!("{m}e{}{:02}", if x < 0 { '-' } else { '+' }, x.abs())
    } else {
        let dec = (p as i32 - 1 - x).max(0) as usize;
        trim_zeros(&format!("{v:.dec$}"))
    }
}

fn trim_zeros(s: &str) -> String {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s.to_string()
    }
}

/// QString::arg(double) with its defaults ('g', precision 6)
pub fn a(v: f64) -> String {
    g(v, 6)
}

/// qRound
pub fn round_i(v: f64) -> i64 {
    if v >= 0.0 {
        (v + 0.5).floor() as i64
    } else {
        (v - 0.5).ceil() as i64
    }
}

/// The data sets' cells: QString::number(v, 'g', 10), empty when not finite.
pub fn cell(v: f64) -> String {
    if v.is_finite() {
        g(v, 10)
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn qt_number_formats() {
        assert_eq!(g(0.001, 6), "0.001");
        assert_eq!(g(1e-5, 6), "1e-05");
        assert_eq!(g(2000.0, 6), "2000");
        assert_eq!(g(1234567.0, 6), "1.23457e+06");
        assert_eq!(g(1.0 / 3.0, 10), "0.3333333333");
        assert_eq!(g(-12.5, 10), "-12.5");
        assert_eq!(g(123456789012.0, 10), "1.23456789e+11");
        assert_eq!(f(0.12345, 3), "0.123");
        assert_eq!(f(2.0, 1), "2.0");
        assert_eq!(round_i(2.5), 3);
        assert_eq!(round_i(-2.5), -3);
        assert_eq!(cell(f64::NAN), "");
    }
}
