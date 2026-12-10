//! Blind trials (the Qt app's ai/Blind): an environment in evaluation mode can also be blind. Between the tools and the
//! model, Deepwater rewrites what would let the model recognise the market or the moment, so its memory of what followed
//! cannot help it (arXiv 2504.14765: a model recognised companies in 100 % of anonymised earnings calls when only names
//! were masked):
//!   dates     every date shifted by a whole number of years into the future (9 to 13, from the seed)
//!   names     the market and its exchange replaced (BINANCE:BTCUSDT → MARKET:ASSET1, Bitcoin → the asset…)
//!   prices    the numbers of the market's price level (half to twice the close at the moment) multiplied by a secret
//!             factor (0.005 to 0.05 from the seed); percentages, ratios, small quantities are left alone
//! The model's arguments go the other way (its dates shifted back, ASSET1 back to the market) before a tool runs.
//! Limits, said in the report: a number of the price's order that is not a price (an open interest in coins) is scaled
//! too; a price written in a strategy rule by the model is not scaled back; the asset's behaviour itself is not masked.
use chrono::{Datelike, NaiveDate, TimeZone, Utc};
use fancy_regex::Regex;
use serde_json::{Map, Value};
use std::sync::OnceLock;

#[derive(Clone, Debug)]
pub struct Mask {
    pub on: bool,
    /// the date shift
    pub years: i32,
    /// prices × factor
    pub factor: f64,
    /// the close at the moment: the price level's numbers are within [ref / 2, ref × 2]
    pub ref_price: f64,
    /// "BINANCE:BTCUSDT"
    pub market: String,
}
impl Default for Mask {
    fn default() -> Self {
        Mask { on: false, years: 11, factor: 0.02, ref_price: 0.0, market: String::new() }
    }
}

/// Years and factor drawn from the seed.
pub fn make(seed: u32, market: &str, ref_price: f64) -> Mask {
    let mut x = seed.wrapping_mul(2654435761).wrapping_add(1013904223);
    let years = 9 + (x % 5) as i32;
    x = x.wrapping_mul(1664525).wrapping_add(1013904223);
    let factor = 10f64.powf(-2.3 + (x % 10000) as f64 / 10000.0); // 0.005 … 0.05
    Mask { on: true, years, factor, ref_price, market: market.into() }
}

pub fn alias(_m: &Mask) -> String {
    "MARKET:ASSET1".into()
}

fn add_years(d: NaiveDate, years: i32) -> NaiveDate {
    let y = d.year() + years;
    d.with_year(y).unwrap_or_else(|| NaiveDate::from_ymd_opt(y, d.month(), 28).unwrap_or(d))
}

/// "2037-11-14 13:20" for the prompts.
pub fn shift_date(m: &Mask, t: i64) -> String {
    let dt = Utc.timestamp_opt(t, 0).single().unwrap_or_default();
    let d = add_years(dt.date_naive(), m.years);
    format!("{} {}", d.format("%Y-%m-%d"), dt.format("%H:%M"))
}

// the names to hide, longest first (a shorter one inside a longer one is replaced with it)
fn names(m: &Mask) -> Vec<(String, String)> {
    let sym = m.market.rsplit(':').next().unwrap_or("").to_string(); // BTCUSDT
    let mut base = sym.clone();
    for q in ["USDT", "USDC", "BUSD", "USD", "EUR"] {
        if base.ends_with(q) && base.len() > q.len() {
            base.truncate(base.len() - q.len());
            break;
        }
    }
    vec![
        (m.market.clone(), alias(m)),
        (sym, "ASSET1".into()),
        (format!("{base}/USDT"), "ASSET1".into()),
        (format!("{base}/USD"), "ASSET1".into()),
        (format!("{base}USD"), "ASSET1".into()),
        ("Bitcoin".into(), "the asset".into()),
        ("bitcoin".into(), "the asset".into()),
        ("Binance".into(), "the exchange".into()),
        ("BINANCE".into(), "EXCHANGE".into()),
        (base, "ASSET1".into()),
    ]
}

// "2026-11-14", "2026-11-14 13:20", "2026-11-14T13:20:05", "2026-11": years shifted (the time of day kept)
fn date_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?<![\d.])(\d{4})-(\d{2})(?:-(\d{2})((?:[ T]\d{2}:\d{2}(?::\d{2})?)?))?(?![\d-])").unwrap())
}
fn shift_all(text: &str, years: i32) -> String {
    let mut out = String::new();
    let mut last = 0;
    for c in date_re().captures_iter(text).flatten() {
        let whole = c.get(0).unwrap();
        let y: i32 = c[1].parse().unwrap_or(0);
        if !(1990..=2100).contains(&y) {
            continue; // not a year: a number like 4500-12
        }
        let mo: u32 = c[2].parse().unwrap_or(0);
        let rep = match c.get(3) {
            None => format!("{:04}-{:02}", y + years, mo), // a month
            Some(dd) => match NaiveDate::from_ymd_opt(y, mo, dd.as_str().parse().unwrap_or(0)) {
                Some(day) => format!("{}{}", add_years(day, years).format("%Y-%m-%d"), c.get(4).map(|x| x.as_str()).unwrap_or("")),
                None => whole.as_str().to_string(),
            },
        };
        out.push_str(&text[last..whole.start()]);
        out.push_str(&rep);
        last = whole.end();
    }
    out.push_str(&text[last..]);
    shift_years(&out, years)
}

// the periods Data › Macro data writes without a month (tools/data.rs period_text): "2026-Q3" and "2026 (year)". Only
// these marked forms: a bare 4-digit number in a text is as often a count or a price as a year.
fn year_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?<![\d.])(\d{4})(?=-Q[1-4](?!\d)| \(year\))").unwrap())
}
fn shift_years(text: &str, years: i32) -> String {
    let mut out = String::new();
    let mut last = 0;
    for c in year_re().captures_iter(text).flatten() {
        let g = c.get(1).unwrap();
        let y: i32 = g.as_str().parse().unwrap_or(0);
        if !(1990..=2100).contains(&y) {
            continue;
        }
        out.push_str(&text[last..g.start()]);
        out.push_str(&format!("{:04}", y + years));
        last = g.end();
    }
    out.push_str(&text[last..]);
    out
}

/// The tool's text → what the model sees.
pub fn out(m: &Mask, text_in: &str) -> String {
    if !m.on {
        return text_in.to_string();
    }
    let mut text = shift_all(text_in, m.years);
    for (from, to) in names(m) {
        if !from.is_empty() {
            text = text.replace(&from, &to);
        }
    }
    if m.ref_price > 0.0 {
        // the price level's numbers, scaled, with as many decimals as they had
        static NUM: OnceLock<Regex> = OnceLock::new();
        let num = NUM.get_or_init(|| Regex::new(r"(?<![\w.\-:])(\d{1,7}(?:\.\d+)?)(?![\w.]|-\d)").unwrap());
        let mut o = String::new();
        let mut last = 0;
        for c in num.captures_iter(&text).flatten() {
            let g = c.get(1).unwrap();
            let s = g.as_str();
            let v: f64 = s.parse().unwrap_or(f64::NAN);
            if !(v >= m.ref_price / 2.0 && v <= m.ref_price * 2.0) {
                continue;
            }
            let dec = s.find('.').map(|d| s.len() - d - 1).unwrap_or(0);
            let w = v * m.factor;
            // a scaled price keeps enough digits to stay a price (66998 × 0.0137 = 917.87, not 918)
            let keep = dec.max(if w < 10.0 { 4 } else if w < 1000.0 { 2 } else { 0 });
            o.push_str(&text[last..g.start()]);
            o.push_str(&format!("{w:.keep$}"));
            last = g.end();
        }
        o.push_str(&text[last..]);
        text = o;
    }
    text
}

/// The model's arguments → what the tool gets.
pub fn input(m: &Mask, args: &Value) -> Value {
    if !m.on {
        return args.clone();
    }
    input_value(m, args)
}
// every string, at any depth: a list argument (markets, dates) is as masked as a single one
fn input_value(m: &Mask, v: &Value) -> Value {
    match v {
        Value::String(s) => {
            let mut s = shift_all(s, -m.years);
            if s.contains("ASSET1") || s.eq_ignore_ascii_case("the asset") {
                s = if s.contains("MARKET:") { m.market.clone() } else { m.market.rsplit(':').next().unwrap_or("").to_string() };
            }
            Value::String(s)
        }
        Value::Object(obj) => Value::Object(obj.iter().map(|(k, x)| (k.clone(), input_value(m, x))).collect::<Map<String, Value>>()),
        Value::Array(xs) => Value::Array(xs.iter().map(|x| input_value(m, x)).collect()),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn masks_and_unmasks() {
        let m = make(12345, "BINANCE:BTCUSDT", 66000.0);
        assert!((9..=13).contains(&m.years));
        assert!(m.factor >= 0.005 && m.factor <= 0.0501);
        let t = out(&m, "BINANCE:BTCUSDT 1h bars, Bitcoin on Binance, 2026-11-14 13:20 close 66998.5 rsi 54.2 2026-11");
        assert!(!t.contains("BTC") && !t.contains("Bitcoin") && !t.contains("Binance") && !t.contains("2026"));
        assert!(t.contains("MARKET:ASSET1"));
        assert!(t.contains(&format!("{}-11-14 13:20", 2026 + m.years)));
        assert!(t.contains(&format!("{}-11", 2026 + m.years)));
        assert!(t.contains("rsi 54.2"), "small numbers kept: {t}");
        assert!(!t.contains("66998.5"));
        let a = input(&m, &json!({ "market": "MARKET:ASSET1", "end": format!("{}-11-14 13:00", 2026 + m.years), "n": 5, "s": { "x": "ASSET1" } }));
        assert_eq!(a["market"], "BINANCE:BTCUSDT");
        assert_eq!(a["end"], "2026-11-14 13:00");
        assert_eq!(a["s"]["x"], "BTCUSDT");
        assert_eq!(a["n"], 5);
        assert_eq!(shift_date(&m, 1763126400), format!("{}-11-14 13:20", 2025 + m.years));
    }

    #[test]
    fn leap_day_and_non_years() {
        let m = make(7, "BINANCE:BTCUSDT", 0.0);
        let t = out(&m, "2024-02-29 and 4500-12 and 12345-01");
        assert!(t.contains("4500-12"));
        assert!(t.contains("12345-01"));
        assert!(!t.contains("2024-02-29"));
    }

    #[test]
    fn quarters_and_years_of_macro_periods_shifted() {
        let m = Mask { on: true, years: 11, market: "BINANCE:BTCUSDT".into(), ..Default::default() };
        let t = out(&m, "2024-Q1 | 3.1\n2023 (year) → 2024-Q4 | bars 2024 | Q 2024-Q5");
        assert!(t.contains("2035-Q1 | 3.1"), "{t}");
        assert!(t.contains("2034 (year) → 2035-Q4"), "{t}");
        assert!(t.contains("bars 2024 | Q 2024-Q5"), "a bare number and a non-quarter left alone: {t}");
        let a = input(&m, &json!({ "from": "2035-Q1", "to": "2035 (year)" }));
        assert_eq!(a["from"], "2024-Q1");
        assert_eq!(a["to"], "2024 (year)");
    }

    #[test]
    fn arrays_unmasked_too() {
        let m = Mask { on: true, years: 11, market: "BINANCE:BTCUSDT".into(), ..Default::default() };
        let a = input(&m, &json!({ "markets": ["MARKET:ASSET1", "ETHUSDT"], "legs": [{ "market": "ASSET1", "end": "2037-01-02" }], "n": [1, 2] }));
        assert_eq!(a["markets"], json!(["BINANCE:BTCUSDT", "ETHUSDT"]));
        assert_eq!(a["legs"][0]["market"], "BTCUSDT");
        assert_eq!(a["legs"][0]["end"], "2026-01-02");
        assert_eq!(a["n"], json!([1, 2]));
    }
}
