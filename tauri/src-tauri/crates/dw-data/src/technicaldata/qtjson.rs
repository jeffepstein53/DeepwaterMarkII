//! JSON text exactly as Qt's QJsonDocument::toJson(Compact) writes it: keys sorted, integral numbers without a decimal
//! point, other numbers in their shortest form ("2.5", "1e-05", "1e+21"). The indicator definitions' version
//! (versionOf) is a SHA-1 of that text: the same text means the rows the Qt app computed stay valid.
use serde_json::Value;
use sha1::{Digest, Sha1};

/// Qt's text of a double.
pub fn number(d: f64) -> String {
    if !d.is_finite() {
        return "null".into(); // Qt writes NaN / inf as null too
    }
    if d == d.trunc() && d.abs() < 9.007_199_254_740_992e15 {
        return format!("{}", d as i64);
    }
    // shortest digits that read back the same, then %g's rule (exponent form below 1e-4 or at 10^digits)
    let s = format!("{:e}", d); // e.g. "1.5e-5", "2.5e0"
    let (mant, exp) = s.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap_or(0);
    let digits: String = mant.chars().filter(|c| c.is_ascii_digit()).collect();
    let neg = d < 0.0;
    let p = digits.len() as i32;
    if exp < -4 || exp >= p.max(17) {
        let m = if digits.len() > 1 { format!("{}.{}", &digits[..1], &digits[1..]) } else { digits.clone() };
        return format!("{}{}e{}{:02}", if neg { "-" } else { "" }, m, if exp < 0 { '-' } else { '+' }, exp.abs());
    }
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    if exp < 0 {
        out.push_str("0.");
        for _ in 0..(-exp - 1) {
            out.push('0');
        }
        out.push_str(&digits);
    } else {
        let int_len = (exp + 1) as usize;
        if digits.len() <= int_len {
            out.push_str(&digits);
            for _ in digits.len()..int_len {
                out.push('0');
            }
        } else {
            out.push_str(&digits[..int_len]);
            out.push('.');
            out.push_str(&digits[int_len..]);
        }
    }
    out
}

fn string(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

pub fn write(v: &Value, out: &mut String) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                out.push_str(&i.to_string());
            } else if let Some(u) = n.as_u64() {
                out.push_str(&u.to_string());
            } else {
                out.push_str(&number(n.as_f64().unwrap_or(f64::NAN)));
            }
        }
        Value::String(s) => string(s, out),
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write(x, out);
            }
            out.push(']');
        }
        Value::Object(o) => {
            let mut keys: Vec<&String> = o.keys().collect();
            keys.sort();
            out.push('{');
            for (i, k) in keys.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                string(k, out);
                out.push(':');
                write(&o[*k], out);
            }
            out.push('}');
        }
    }
}

pub fn compact(v: &Value) -> String {
    let mut s = String::new();
    write(v, &mut s);
    s
}

pub fn sha1_12(text: &str) -> String {
    let h = Sha1::digest(text.as_bytes());
    hex::encode(h)[..12].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn numbers_as_qt_writes_them() {
        // the Qt app's output for these doubles (a probe compiled against Qt 6.12)
        let v: Vec<String> = [20.0, 2.5, 1600000000.0, 100000.0, 0.00001, 0.001, 1e15, 123456.0, 1e21, 0.5, 1786060800.0, 3e7].iter().map(|d| number(*d)).collect();
        assert_eq!(v.join(","), "20,2.5,1600000000,100000,1e-05,0.001,1000000000000000,123456,1e+21,0.5,1786060800,30000000");
        assert_eq!(compact(&json!({"b": 1, "a": [1, 2], "s": "é\"x"})), "{\"a\":[1,2],\"b\":1,\"s\":\"é\\\"x\"}");
    }
}
