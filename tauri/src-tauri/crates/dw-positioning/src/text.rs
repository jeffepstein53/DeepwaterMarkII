//! Small text helpers: HTML fragments to plain text (the Qt app's QTextDocumentFragment::fromHtml().toPlainText()
//! followed by simplified()), percent-encoding of query values (QUrl::toPercentEncoding), number parsing.

/// Decodes the HTML entities of a text (named ones a feed uses, decimal and hexadecimal references).
pub fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let end = tail[1..].find(|c: char| c == ';' || c == '&' || c.is_whitespace()).map(|e| e + 1);
        if let Some(e) = end.filter(|&e| tail.as_bytes().get(e) == Some(&b';') && e <= 12) {
            let name = &tail[1..e];
            if let Some(c) = entity(name) {
                out.push_str(&c);
                rest = &tail[e + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &tail[1..];
    }
    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<String> {
    if let Some(n) = name.strip_prefix('#') {
        let v = if let Some(h) = n.strip_prefix('x').or_else(|| n.strip_prefix('X')) { u32::from_str_radix(h, 16).ok()? } else { n.parse().ok()? };
        return char::from_u32(v).map(|c| c.to_string());
    }
    let c = match name {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => "\u{a0}",
        "ndash" => "–",
        "mdash" => "—",
        "hellip" => "…",
        "rsquo" => "’",
        "lsquo" => "‘",
        "rdquo" => "”",
        "ldquo" => "“",
        "eacute" => "é",
        "egrave" => "è",
        "euro" => "€",
        "pound" => "£",
        "copy" => "©",
        "reg" => "®",
        "trade" => "™",
        "bull" => "•",
        "middot" => "·",
        "deg" => "°",
        "times" => "×",
        _ => return None,
    };
    Some(c.to_string())
}

/// Collapses runs of white space (including no-break spaces) into one space and trims (QString::simplified).
pub fn simplified(s: &str) -> String {
    s.split(|c: char| c.is_whitespace() || c == '\u{a0}').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// HTML fragment → plain text, simplified: tags dropped (block tags and <br> as spaces), entities decoded.
pub fn html_plain(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    let mut skip: Option<&str> = None; // inside <script> / <style>
    let lower = html.to_ascii_lowercase();
    let b = html.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if let Some(end) = skip {
            if lower[i..].starts_with(end) {
                skip = None;
                i += end.len();
            } else {
                i += 1;
            }
            continue;
        }
        let c = b[i];
        if in_tag {
            if c == b'>' {
                in_tag = false;
                out.push(' ');
            }
            i += 1;
            continue;
        }
        if c == b'<' && i + 1 < b.len() && (b[i + 1].is_ascii_alphabetic() || b[i + 1] == b'/' || b[i + 1] == b'!') {
            if lower[i..].starts_with("<script") {
                skip = Some("</script>");
            } else if lower[i..].starts_with("<style") {
                skip = Some("</style>");
            } else {
                in_tag = true;
            }
            i += 1;
            continue;
        }
        // copy one UTF-8 character
        let ch = html[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    simplified(&decode_entities(&out))
}

/// Every byte outside A-Z a-z 0-9 - . _ ~ as %XX (QUrl::toPercentEncoding).
pub fn pct_encode(s: &str) -> String {
    let mut o = String::with_capacity(s.len() * 3);
    for &c in s.as_bytes() {
        if c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.' | b'_' | b'~') {
            o.push(c as char);
        } else {
            o.push_str(&format!("%{c:02X}"));
        }
    }
    o
}

/// A JSON value as a number: numbers as they are, strings with thousands separators read ("1,234.5"); None otherwise.
pub fn jnum(v: &serde_json::Value) -> Option<f64> {
    match v {
        serde_json::Value::Number(n) => n.as_f64().filter(|x| x.is_finite()),
        serde_json::Value::String(s) => s.replace(',', "").trim().parse::<f64>().ok().filter(|x| x.is_finite()),
        _ => None,
    }
}

/// SHA-1 of the text, hexadecimal, first `n` characters (the Qt app's note ids and PDF cache names).
pub fn sha1_hex(s: &str, n: usize) -> String {
    use sha1::{Digest, Sha1};
    let h = hex::encode(Sha1::digest(s.as_bytes()));
    h[..n.min(h.len())].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plain_text() {
        crate::test_env();
        assert_eq!(html_plain("<p>Food &amp; Agri</p>\n<br/>  next&nbsp;line"), "Food & Agri next line");
        assert_eq!(html_plain("a<script>x<y</script>b"), "ab");
        assert_eq!(decode_entities("&#039;x&#x41;&unknown;"), "'xA&unknown;");
        assert_eq!(pct_encode("a b+c@d.e"), "a%20b%2Bc%40d.e");
        assert_eq!(sha1_hex("abc", 12), "a9993e364706");
    }
}
