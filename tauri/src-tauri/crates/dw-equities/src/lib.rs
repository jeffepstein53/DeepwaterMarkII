//! Stocks, funds, Congress and US economy: the data of the widgets added after the comparison with the QFI Terminal
//! demo (docs/reference/qfi-comparison.md). Each module declares its sources next to its code.
//!
//!   nasdaq     one stock's ownership, insiders, analysts and profile; the corporate calendar (earnings with their
//!              surprise, splits, IPOs); market movers (api.nasdaq.com, already a source of the Charts tab)
//!   indexes    the members of the S&P 500 (Wikipedia, with their GICS sector), NASDAQ-100 (Nasdaq) and DJIA (fixed)
//!   fundamentals  a company's reported figures over the years (SEC EDGAR XBRL company facts)
//!   funds      13F portfolios of institutions and well-known investors (SEC EDGAR, needs the user's contact)
//!   congress   the House of Representatives' periodic transaction reports (Clerk of the House)
//!   fred       US economic series (FRED, the user's free key)
//!   crypto     the crypto Fear & Greed index (Alternative.me) and the market's total value (CoinGecko)
//!
//! Methods `equities.*`, `funds.*`, `congress.*`, `fred.*`, `cryptosentiment.*` (typed wrappers in ui/api/equities.ts).
use dw_core::Registry;

pub mod congress;
pub mod crypto;
pub mod fred;
pub mod fundamentals;
pub mod funds;
pub mod indexes;
pub mod nasdaq;

pub fn register(r: &mut Registry) {
    nasdaq::register(r);
    indexes::register(r);
    fundamentals::register(r);
    funds::register(r);
    congress::register(r);
    fred::register(r);
    crypto::register(r);
}

/// "$1,234.50", "1.919%", "(2.5)", "N/A" → number (None when there is none).
pub fn num(s: &str) -> Option<f64> {
    let t = s.trim();
    let neg = t.starts_with('(') && t.ends_with(')') || t.starts_with('-');
    let digits: String = t.chars().filter(|c| c.is_ascii_digit() || *c == '.').collect();
    if digits.is_empty() || digits == "." {
        return None;
    }
    let v: f64 = digits.parse().ok()?;
    Some(if neg { -v } else { v })
}

/// A JSON value as a number: numbers as they are, texts through [`num`].
pub fn jnum(v: &serde_json::Value) -> Option<f64> {
    match v {
        serde_json::Value::Number(n) => n.as_f64(),
        serde_json::Value::String(s) => num(s),
        _ => None,
    }
}

/// A JSON value as a text ("" for null).
pub fn jstr(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.trim().to_string(),
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// "MM/DD/YYYY" (Nasdaq, House) → "YYYY-MM-DD"; other texts unchanged.
pub fn us_date(s: &str) -> String {
    let p: Vec<&str> = s.trim().split('/').collect();
    if p.len() == 3 {
        if let (Ok(m), Ok(d), Ok(y)) = (p[0].parse::<u32>(), p[1].parse::<u32>(), p[2].parse::<i32>()) {
            return format!("{y:04}-{m:02}-{d:02}");
        }
    }
    s.trim().to_string()
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_dates() {
        assert_eq!(num("$1,234.50"), Some(1234.5));
        assert_eq!(num("-0.0065"), Some(-0.0065));
        assert_eq!(num("1.919%"), Some(1.919));
        assert_eq!(num("(2.5)"), Some(-2.5));
        assert_eq!(num("N/A"), None);
        assert_eq!(num(""), None);
        assert_eq!(us_date("12/31/2025"), "2025-12-31");
        assert_eq!(us_date("7/3/2026"), "2026-07-03");
    }
}
