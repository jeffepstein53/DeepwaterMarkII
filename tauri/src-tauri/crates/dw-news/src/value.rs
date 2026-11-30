//! One published figure, kept as the source wrote it ("3.1%", "30.3K", "-4.10", "4.095%") — the Qt app's news::Value.
use regex::Regex;
use serde::{Serialize, Serializer};
use std::sync::OnceLock;

#[derive(Clone, Debug, PartialEq)]
pub struct Value {
    /// Empty when the source has none.
    pub text: String,
    /// Number in the unit of `text` (3.1 for "3.1%", 30.3 for "30.3K"); NaN when not a number.
    pub v: f64,
    /// "%", "K", "M", "B", "T" or "".
    pub suffix: String,
    pub decimals: i32,
}
impl Default for Value {
    fn default() -> Self {
        Value { text: String::new(), v: f64::NAN, suffix: String::new(), decimals: 0 }
    }
}
impl Serialize for Value {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut st = s.serialize_struct("Value", 4)?;
        st.serialize_field("text", &self.text)?;
        st.serialize_field("v", &if self.v.is_finite() { Some(self.v) } else { None })?;
        st.serialize_field("suffix", &self.suffix)?;
        st.serialize_field("decimals", &self.decimals)?;
        st.end()
    }
}

pub fn mult(s: &str) -> f64 {
    match s {
        "K" => 1e3,
        "M" => 1e6,
        "B" => 1e9,
        "T" => 1e12,
        _ => 1.0,
    }
}

impl Value {
    pub fn has(&self) -> bool {
        !self.text.is_empty()
    }
    pub fn num(&self) -> bool {
        self.v.is_finite()
    }
    /// v times the suffix multiplier (K = 1e3 …); % stays as is.
    pub fn scaled(&self) -> f64 {
        self.v * mult(&self.suffix)
    }
    pub fn with(v: f64, suffix: &str, decimals: i32) -> Value {
        Value { text: String::new(), v, suffix: suffix.into(), decimals }
    }
}

pub fn parse_value(input: &str) -> Value {
    let mut out = Value { text: input.trim().to_string(), ..Default::default() };
    if out.text == "&nbsp;" || out.text == "-" || out.text == "—" {
        out.text.clear();
    }
    if out.text.is_empty() {
        return out;
    }
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"(?i)^([<>]?)\s*([+-]?)\s*([0-9][0-9,]*\.?[0-9]*|\.[0-9]+)\s*(%|[KMBT])?").unwrap());
    let Some(m) = re.captures(&out.text) else { return out };
    let n: String = m.get(3).map(|x| x.as_str()).unwrap_or("").replace(',', "");
    let Ok(mut v) = n.parse::<f64>() else { return out };
    if m.get(2).map(|x| x.as_str()) == Some("-") {
        v = -v;
    }
    out.v = v;
    out.suffix = m.get(4).map(|x| x.as_str().to_uppercase()).unwrap_or_default();
    out.decimals = match n.find('.') {
        Some(d) => (n.len() - d - 1) as i32,
        None => 0,
    };
    out
}

/// Same unit/decimals as `like` ("+" when sign and positive; never "-0.0").
pub fn format_like(v: f64, like: &Value, sign: bool) -> String {
    if !v.is_finite() {
        return String::new();
    }
    let mut s = crate::util::grouped(v.abs(), like.decimals.max(0) as usize);
    let zero = !s.chars().any(|c| c.is_ascii_digit() && c != '0');
    if !zero && v < 0.0 {
        s.insert(0, '-');
    } else if !zero && sign {
        s.insert(0, '+');
    }
    s + &like.suffix
}

/// "54" next to a forecast of 52.4 reads 54.0.
pub fn same_decimals(v: &Value, like: &Value) -> Value {
    if !v.num() || !like.num() || v.suffix != like.suffix || v.decimals >= like.decimals {
        return v.clone();
    }
    parse_value(&format_like(v.v, like, false))
}

/// The two figures are the same number at the coarser of their precisions.
pub fn same_figure(a: &Value, b: &Value) -> bool {
    if !a.num() || !b.num() || (a.suffix == "%") != (b.suffix == "%") {
        return false;
    }
    let unit = (mult(&a.suffix) / 10f64.powi(a.decimals)).max(mult(&b.suffix) / 10f64.powi(b.decimals));
    (a.scaled() - b.scaled()).abs() <= 0.5 * unit + 1e-9
}

/// v in the unit of `like` (0.676M → 676K), with the digits it had.
pub fn convert_like(v: &Value, like: &Value) -> Value {
    if !v.num() || v.suffix == like.suffix || like.suffix.is_empty() || like.suffix == "%" || v.suffix == "%" {
        return v.clone();
    }
    let mut conv = like.clone();
    let shift = (mult(&like.suffix) / mult(&v.suffix)).log10().round() as i32;
    conv.decimals = (v.decimals + shift).max(0);
    parse_value(&format_like(v.scaled() / mult(&like.suffix), &conv, false))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn values() {
        let v = parse_value("30.3K");
        assert_eq!((v.v, v.suffix.as_str(), v.decimals), (30.3, "K", 1));
        let v = parse_value("-4.10");
        assert_eq!((v.v, v.decimals), (-4.1, 2));
        assert!(!parse_value("-").has());
        assert_eq!(format_like(-0.04, &parse_value("0.1%"), false), "0.0%");
        assert_eq!(format_like(1234.5, &parse_value("1.0K"), true), "+1,234.5K");
        assert_eq!(convert_like(&parse_value("0.676M"), &parse_value("650K")).text, "676K");
        assert!(same_figure(&parse_value("3.1%"), &parse_value("3.10%")));
    }
}
