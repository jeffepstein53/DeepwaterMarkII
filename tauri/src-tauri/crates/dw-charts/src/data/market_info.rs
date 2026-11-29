//! Port of lib/market-info.js through src/charts/data/MarketInfo.{h,cpp}. Earnings and dividend calendars, news,
//! financial statements and key stats: Nasdaq's public API for US stocks; Cointelegraph's and Decrypt's RSS feeds for
//! crypto headlines. Results are the exact JSON shapes of the JS (the local HTTP API returns them as is). Caches: the
//! JS `cached(...)` ones (earnings/dividends per day 30 min, news 10 min, financials 6 h). QT_OFFLINE=1 answers empty.
use super::fetch::*;
use super::providers::{self, Symbol, NQ_HEADERS};
use super::store;
use chrono::{Datelike, Duration, NaiveDate, TimeZone};
use futures::future::join_all;
use regex::{Regex, RegexBuilder};
use serde_json::{json, Map, Value};
use std::sync::OnceLock;

pub fn sources() -> Vec<dw_core::Source> {
    use dw_core::{Access, Source};
    let page = || vec!["charts/charts".to_string()];
    vec![
        Source {
            id: "nasdaq-api".into(),
            publisher: "Nasdaq".into(),
            hosts: vec!["api.nasdaq.com".into()],
            access: Access::Keyless,
            pace_ms: 1000,
            data: "Earnings and dividend calendars, headlines by symbol, financial statements and key stats (US stocks)".into(),
            terms: "Public JSON API behind nasdaq.com's own pages, no key; not a documented API and Nasdaq's site terms are for personal, non-commercial use: one request a second at most, answers cached in memory (30 min to 6 h), shown with Nasdaq named as the source, never redistributed".into(),
            pages: page(),
            ..Default::default()
        },
        Source {
            id: "nasdaq-rss".into(),
            publisher: "Nasdaq".into(),
            hosts: vec!["www.nasdaq.com".into()],
            access: Access::Keyless,
            pace_ms: 30000,
            data: "Headlines by symbol (api.nasdaq.com's news request redirects here)".into(),
            terms: "Public RSS; robots.txt asks a 30 s crawl delay".into(),
            pages: page(),
            ..Default::default()
        },
        Source {
            id: "cointelegraph-rss".into(),
            publisher: "Cointelegraph".into(),
            hosts: vec!["cointelegraph.com".into()],
            access: Access::Keyless,
            pace_ms: 30000,
            data: "Crypto headlines RSS (cointelegraph.com/rss)".into(),
            terms: "Public RSS feed published for readers; robots.txt allows /rss; fetched at most every 10 min, headlines shown with the source name and a link back to the article".into(),
            pages: page(),
            ..Default::default()
        },
        Source {
            id: "decrypt-rss".into(),
            publisher: "Decrypt".into(),
            hosts: vec!["decrypt.co".into()],
            access: Access::Keyless,
            pace_ms: 30000,
            data: "Crypto headlines RSS (decrypt.co/feed)".into(),
            terms: "Public RSS feed published for readers; robots.txt allows everything; fetched at most every 10 min, headlines shown with the source name and a link back to the article".into(),
            pages: page(),
            ..Default::default()
        },
    ]
}

fn offline() -> bool {
    super::providers::offline() || std::env::var("QT_OFFLINE").map(|v| v == "1").unwrap_or(false)
}
fn js_string(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => store::number_to_string(n.as_f64().unwrap_or(f64::NAN)),
        Value::String(s) => s.clone(),
        Value::Object(_) => "[object Object]".into(),
        Value::Array(a) => a.iter().map(|x| if x.is_null() { String::new() } else { js_string(x) }).collect::<Vec<_>>().join(","),
    }
}
fn or_empty(v: &Value) -> Value {
    if truthy(v) {
        v.clone()
    } else {
        Value::String(String::new())
    }
}
/// parseFloat
pub fn js_parse_float(s: &str) -> f64 {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"^[+-]?(?:Infinity|(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?)").unwrap());
    let t = s.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    let Some(m) = re.find(t) else { return f64::NAN };
    let x = m.as_str();
    if x.ends_with("Infinity") {
        return if x.starts_with('-') { f64::NEG_INFINITY } else { f64::INFINITY };
    }
    x.parse().unwrap_or(f64::NAN)
}
/// num(s): parseFloat of the text without $ , % and spaces; null when it isn't a number.
fn num(s: &Value) -> Value {
    let t = if s.is_null() { String::new() } else { js_string(s) };
    let t: String = t.chars().filter(|c| !matches!(c, '$' | ',' | '%') && !c.is_whitespace()).collect();
    let v = js_parse_float(&t);
    if v.is_finite() {
        crate::core::jnum(v)
    } else {
        Value::Null
    }
}
fn ms_or_null(ms: f64) -> Value {
    if ms.is_finite() && ms != 0.0 {
        json!(ms as i64)
    } else {
        Value::Null
    }
}

/// Date.parse (ISO, RFC 822 "Mon, 16 Nov 2026 13:31:49 +0000", "Nov 15, 2026", "11/16/2026 10:00 PM EST"), ms or NaN.
pub fn js_date_parse(raw: &str) -> f64 {
    let s = raw.trim();
    static ISO: OnceLock<Regex> = OnceLock::new();
    let iso = ISO.get_or_init(|| Regex::new(r"^([+-]\d{6}|\d{4})(?:-(\d{2})(?:-(\d{2}))?)?(?:T(\d{2}):(\d{2})(?::(\d{2})(?:\.(\d+))?)?(Z|[+-]\d{2}:\d{2})?)?$").unwrap());
    if let Some(m) = iso.captures(s) {
        let g = |i: usize, d: u32| m.get(i).map(|x| x.as_str().parse::<u32>().unwrap_or(d)).unwrap_or(d);
        let y: i32 = m[1].parse().unwrap_or(0);
        let (mo, d, hh, mi, ss) = (g(2, 1), g(3, 1), g(4, 0), g(5, 0), g(6, 0));
        let ms = m.get(7).map(|x| format!("{}00", x.as_str())[..3].parse::<i64>().unwrap_or(0)).unwrap_or(0);
        let has_time = m.get(4).is_some();
        let Some(date) = NaiveDate::from_ymd_opt(y, mo, d) else { return f64::NAN };
        if hh > 24 || mi > 59 || ss > 59 {
            return f64::NAN;
        }
        let ndt = date.and_hms_opt(hh % 24, mi, ss).unwrap() + Duration::days(if hh == 24 { 1 } else { 0 });
        let t = match m.get(8).map(|z| z.as_str()) {
            _ if !has_time => ndt.and_utc().timestamp_millis(),
            Some("Z") => ndt.and_utc().timestamp_millis(),
            Some(z) => {
                let off = (if z.starts_with('-') { -1 } else { 1 }) * (z[1..3].parse::<i64>().unwrap_or(0) * 3600 + z[4..6].parse::<i64>().unwrap_or(0) * 60);
                ndt.and_utc().timestamp_millis() - off * 1000
            }
            None => chrono::Local.from_local_datetime(&ndt).earliest().map(|d| d.timestamp_millis()).unwrap_or(0),
        };
        return (t + ms) as f64;
    }
    if let Ok(d) = chrono::DateTime::parse_from_rfc2822(s) {
        return d.timestamp_millis() as f64;
    }
    // V8's legacy parser, for the forms feeds use. Unknown words before the first number are skipped.
    const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let zones = |w: &str| -> Option<i64> {
        Some(match w {
            "ut" | "utc" | "gmt" | "z" => 0,
            "est" => -5,
            "edt" => -4,
            "cst" => -6,
            "cdt" => -5,
            "mst" => -7,
            "mdt" => -6,
            "pst" => -8,
            "pdt" => -7,
            _ => return None,
        })
    };
    let st = Regex::new(r"\([^)]*\)").unwrap().replace_all(s, "").to_string();
    let tok = Regex::new(r"(\d+)|([A-Za-z]+)|([+-])|(:)|(\.)|(/)|[\s,]+|(.)").unwrap();
    let toks: Vec<regex::Captures> = tok.captures_iter(&st).filter(|c| !c[0].trim().is_empty() && c[0].trim() != ",").collect();
    let (mut month, mut day, mut year, mut hh, mut mi, mut ss, mut ampm) = (-1i64, -1i64, -1i64, -1i64, 0i64, 0i64, 0);
    let (mut has_zone, mut saw_number, mut offset_min) = (false, false, 0i64);
    let mut nums: Vec<String> = vec![];
    let mut i = 0;
    while i < toks.len() {
        let m = &toks[i];
        if let Some(n) = m.get(1) {
            saw_number = true;
            if i + 1 < toks.len() && toks[i + 1].get(4).is_some() && hh < 0 {
                hh = n.as_str().parse().unwrap_or(0);
                let mut j = i + 2;
                if j < toks.len() && toks[j].get(1).is_some() {
                    mi = toks[j][1].parse().unwrap_or(0);
                    j += 1;
                } else {
                    return f64::NAN;
                }
                if j + 1 < toks.len() && toks[j].get(4).is_some() && toks[j + 1].get(1).is_some() {
                    ss = toks[j + 1][1].parse().unwrap_or(0);
                    j += 2;
                    if j + 1 < toks.len() && toks[j].get(5).is_some() && toks[j + 1].get(1).is_some() {
                        j += 2;
                    }
                }
                i = j;
                continue;
            }
            nums.push(n.as_str().into());
        } else if let Some(w) = m.get(2) {
            let w = w.as_str().to_lowercase();
            if w == "am" || w == "pm" {
                ampm = if w == "am" { 1 } else { 2 };
            } else if let Some(z) = zones(&w) {
                has_zone = true;
                offset_min = z * 60;
            } else if w == "t" && saw_number {
            } else if w.len() >= 3 && MONTHS.contains(&&w[..3]) {
                month = MONTHS.iter().position(|x| *x == &w[..3]).unwrap() as i64;
            } else if saw_number {
                return f64::NAN;
            }
        } else if let Some(sign) = m.get(3) {
            if i + 1 < toks.len() && toks[i + 1].get(1).is_some() && (hh >= 0 || has_zone) {
                let n = toks[i + 1][1].to_string();
                let (h, mm);
                if i + 3 < toks.len() && toks[i + 2].get(4).is_some() {
                    h = n.parse::<i64>().unwrap_or(0);
                    mm = toks[i + 3].get(1).map(|x| x.as_str().parse::<i64>().unwrap_or(0)).unwrap_or(0);
                    i += 3;
                } else {
                    let v: i64 = n.parse().unwrap_or(0);
                    if n.len() <= 2 {
                        h = v;
                        mm = 0;
                    } else {
                        h = v / 100;
                        mm = v % 100;
                    }
                    i += 1;
                }
                offset_min = (if sign.as_str() == "-" { -1 } else { 1 }) * (h * 60 + mm);
                has_zone = true;
            }
        }
        i += 1;
    }
    if month >= 0 {
        for n in &nums {
            let v: i64 = n.parse().unwrap_or(0);
            if n.len() >= 3 || v > 31 {
                if year < 0 {
                    year = v;
                } else {
                    return f64::NAN;
                }
            } else if day < 0 {
                day = v;
            } else if year < 0 {
                year = v;
            } else {
                return f64::NAN;
            }
        }
    } else if nums.len() == 3 {
        if nums[0].len() >= 3 {
            year = nums[0].parse().unwrap_or(0);
            month = nums[1].parse::<i64>().unwrap_or(1) - 1;
            day = nums[2].parse().unwrap_or(0);
        } else {
            month = nums[0].parse::<i64>().unwrap_or(1) - 1;
            day = nums[1].parse().unwrap_or(0);
            year = nums[2].parse().unwrap_or(0);
        }
    }
    if month < 0 || day < 0 || year < 0 {
        return f64::NAN;
    }
    if year < 50 {
        year += 2000;
    } else if year < 100 {
        year += 1900;
    }
    if hh < 0 {
        hh = 0;
    }
    if ampm == 2 && hh < 12 {
        hh += 12;
    }
    if ampm == 1 && hh == 12 {
        hh = 0;
    }
    let Some(date) = NaiveDate::from_ymd_opt(year as i32, month as u32 + 1, day as u32) else { return f64::NAN };
    if hh > 24 || mi > 59 || ss > 59 {
        return f64::NAN;
    }
    let ndt = date.and_hms_opt((hh % 24) as u32, mi as u32, ss as u32).unwrap() + Duration::days(if hh == 24 { 1 } else { 0 });
    (if has_zone { ndt.and_utc().timestamp_millis() - offset_min * 60000 } else { chrono::Local.from_local_datetime(&ndt).earliest().map(|d| d.timestamp_millis()).unwrap_or(0) }) as f64
}

/// Keys of the object at `path` in raw JSON text, in document order (JS Object.keys order: integer keys first).
pub fn json_keys_in_order(json: &[u8], path: &[&str]) -> Vec<String> {
    struct P<'a> {
        s: &'a [u8],
        i: usize,
    }
    impl<'a> P<'a> {
        fn ws(&mut self) {
            while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b'\t' | b'\n' | b'\r') {
                self.i += 1;
            }
        }
        fn string(&mut self) -> Option<String> {
            if self.i >= self.s.len() || self.s[self.i] != b'"' {
                return None;
            }
            let from = self.i;
            self.i += 1;
            while self.i < self.s.len() && self.s[self.i] != b'"' {
                self.i += if self.s[self.i] == b'\\' { 2 } else { 1 };
            }
            if self.i >= self.s.len() {
                return None;
            }
            self.i += 1;
            serde_json::from_slice::<String>(&self.s[from..self.i]).ok()
        }
        fn value(&mut self, depth: i64, path: &[&str], found: &mut Option<Vec<String>>) -> bool {
            self.ws();
            if self.i >= self.s.len() {
                return false;
            }
            match self.s[self.i] {
                b'"' => self.string().is_some(),
                b'[' => {
                    self.i += 1;
                    self.ws();
                    if self.i < self.s.len() && self.s[self.i] == b']' {
                        self.i += 1;
                        return true;
                    }
                    loop {
                        if !self.value(-1, path, &mut None) {
                            return false;
                        }
                        self.ws();
                        if self.i < self.s.len() && self.s[self.i] == b',' {
                            self.i += 1;
                            continue;
                        }
                        if self.i < self.s.len() && self.s[self.i] == b']' {
                            self.i += 1;
                            return true;
                        }
                        return false;
                    }
                }
                b'{' => {
                    self.i += 1;
                    self.ws();
                    let mut keys: Vec<String> = vec![];
                    if self.i < self.s.len() && self.s[self.i] == b'}' {
                        self.i += 1;
                        if depth == path.len() as i64 {
                            *found = Some(keys);
                        }
                        return true;
                    }
                    loop {
                        self.ws();
                        let Some(k) = self.string() else { return false };
                        self.ws();
                        if self.i >= self.s.len() || self.s[self.i] != b':' {
                            return false;
                        }
                        self.i += 1;
                        if !keys.contains(&k) {
                            keys.push(k.clone());
                        }
                        let follow = depth >= 0 && (depth as usize) < path.len() && k == path[depth as usize];
                        let ok = if follow { self.value(depth + 1, path, found) } else { self.value(-1, path, &mut None) };
                        if !ok {
                            return false;
                        }
                        self.ws();
                        if self.i < self.s.len() && self.s[self.i] == b',' {
                            self.i += 1;
                            continue;
                        }
                        if self.i < self.s.len() && self.s[self.i] == b'}' {
                            self.i += 1;
                            if depth == path.len() as i64 {
                                *found = Some(keys);
                            }
                            return true;
                        }
                        return false;
                    }
                }
                _ => {
                    while self.i < self.s.len() && !b",}] \n\r\t".contains(&self.s[self.i]) {
                        self.i += 1;
                    }
                    true
                }
            }
        }
    }
    let mut p = P { s: json, i: 0 };
    let mut found = None;
    p.value(0, path, &mut found);
    let found = found.unwrap_or_default();
    let is_index = |k: &str| Regex::new(r"^(0|[1-9]\d{0,9})$").unwrap().is_match(k) && k.parse::<u64>().map(|v| v < 4294967295).unwrap_or(false);
    let (mut ints, others): (Vec<String>, Vec<String>) = found.into_iter().partition(|k| is_index(k));
    ints.sort_by_key(|k| k.parse::<u64>().unwrap_or(0));
    ints.into_iter().chain(others).collect()
}

/// getJson that also keeps the raw body (serde_json sorts keys; the JS shows Nasdaq's key order). A failure gives None.
async fn get_raw(url: &str) -> Option<(Vec<u8>, Value)> {
    let host = host_of(url);
    if is_host_down(&host) {
        return None;
    }
    let mut r = dw_core::net::Request::get(url).stale_on_error(false).timeout_ms(timeout_ms());
    r.headers = vec![("Accept".into(), "application/json, text/plain, */*".into()), ("Accept-Language".into(), "en-US,en;q=0.9".into())];
    for (k, v) in NQ_HEADERS {
        r.headers.push((k.into(), v.into()));
    }
    let rep = send(r).await;
    note_host_result(&host, &rep);
    if !rep.ok() {
        return None;
    }
    let v: Value = serde_json::from_slice(&rep.body).ok()?;
    Some((rep.body.to_vec(), v))
}

/// The next n weekdays starting today (UTC), "YYYY-MM-DD".
pub fn weekdays(n: usize, today: Option<NaiveDate>) -> Vec<String> {
    let mut d = today.unwrap_or_else(|| chrono::Utc::now().date_naive());
    let mut out = vec![];
    while out.len() < n {
        if d.weekday().number_from_monday() < 6 {
            out.push(d.format("%Y-%m-%d").to_string());
        }
        d += Duration::days(1);
    }
    out
}
fn put(o: &mut Map<String, Value>, k: &str, v: &Value) {
    // undefined drops the key, as JSON.stringify (a missing field here)
    if !v.is_null() || false {
        o.insert(k.into(), v.clone());
    } else {
        o.insert(k.into(), Value::Null);
    }
}
fn put_present(o: &mut Map<String, Value>, k: &str, src: &Value, field: &str) {
    if let Some(v) = src.get(field) {
        put(o, k, v);
    }
}
pub fn earnings_rows(j: &Value, date: &str) -> Vec<Value> {
    let Some(rows) = j["data"]["rows"].as_array() else { return vec![] };
    let mut out = vec![];
    for r in rows {
        if !r.is_object() {
            return vec![];
        }
        let time = r["time"].as_str().unwrap_or("");
        let mut o = Map::new();
        o.insert("date".into(), json!(date));
        o.insert("symbol".into(), json!(format!("US:{}", js_string(r.get("symbol").unwrap_or(&Value::Null)))));
        o.insert(
            "when".into(),
            json!(match time {
                "time-pre-market" => "Before the open",
                "time-after-hours" => "After the close",
                _ => "Time not given",
            }),
        );
        o.insert("marketCap".into(), num(&r["marketCap"]));
        o.insert("epsForecast".into(), or_empty(&r["epsForecast"]));
        o.insert("quarter".into(), or_empty(&r["fiscalQuarterEnding"]));
        o.insert("lastYearEps".into(), or_empty(&r["lastYearEPS"]));
        put_present(&mut o, "ticker", r, "symbol");
        put_present(&mut o, "name", r, "name");
        out.push(Value::Object(o));
    }
    out
}
pub fn dividend_rows(j: &Value, date: &str) -> Vec<Value> {
    let Some(rows) = j["data"]["calendar"]["rows"].as_array() else { return vec![] };
    let mut out = vec![];
    for r in rows {
        if !r.is_object() {
            return vec![];
        }
        let mut o = Map::new();
        o.insert("date".into(), json!(date));
        o.insert("symbol".into(), json!(format!("US:{}", js_string(r.get("symbol").unwrap_or(&Value::Null)))));
        for (k, f) in [("ticker", "symbol"), ("name", "companyName"), ("exDate", "dividend_Ex_Date"), ("payDate", "payment_Date"), ("recordDate", "record_Date"), ("amount", "dividend_Rate"), ("annual", "indicated_Annual_Dividend")] {
            put_present(&mut o, k, r, f);
        }
        out.push(Value::Object(o));
    }
    out
}
/// Promise.all over the next weekdays, each day cached, a failed day gives [].
async fn calendar(kind: &'static str, days: i64, rows: fn(&Value, &str) -> Vec<Value>) -> Vec<Value> {
    if offline() {
        return vec![];
    }
    let dates = weekdays(days.clamp(1, 10) as usize, None);
    let per_day = join_all(dates.into_iter().map(|date| async move {
        let d2 = date.clone();
        cached(&format!("{kind}:{date}"), 30 * 60000, async move {
            match get_raw(&format!("https://api.nasdaq.com/api/calendar/{kind}?date={d2}")).await {
                Some((_, v)) => Ok(rows(&v, &d2)),
                None => Err(DataError::upstream("request failed", 0)),
            }
        })
        .await
        .unwrap_or_default()
    }))
    .await;
    per_day.into_iter().flatten().collect()
}
/// earnings items: {date, symbol:"US:T", ticker, name, when, marketCap, epsForecast, quarter, lastYearEps}
pub async fn earnings(days: i64) -> Vec<Value> {
    calendar("earnings", days, earnings_rows).await
}
/// dividends items: {date, symbol, ticker, name, exDate, payDate, recordDate, amount, annual}
pub async fn dividends(days: i64) -> Vec<Value> {
    calendar("dividends", days, dividend_rows).await
}

// ---------- news ----------
fn coin_names(base: &str) -> Vec<&'static str> {
    match base {
        "BTC" => vec!["bitcoin", "btc"],
        "ETH" => vec!["ethereum", "ether", "eth"],
        "SOL" => vec!["solana", "sol"],
        "XRP" => vec!["xrp", "ripple"],
        "BNB" => vec!["bnb", "binance coin"],
        "DOGE" => vec!["dogecoin", "doge"],
        "ADA" => vec!["cardano", "ada"],
        "AVAX" => vec!["avalanche", "avax"],
        "LINK" => vec!["chainlink", "link"],
        "DOT" => vec!["polkadot"],
        "LTC" => vec!["litecoin", "ltc"],
        "TRX" => vec!["tron", "trx"],
        "TON" => vec!["toncoin", "ton"],
        "SHIB" => vec!["shiba inu", "shib"],
        "PEPE" => vec!["pepe"],
        "SUI" => vec!["sui"],
        "NEAR" => vec!["near protocol", "near"],
        "ZEC" => vec!["zcash", "zec"],
        _ => vec![],
    }
}
fn decode(s: &str) -> String {
    let s = Regex::new(r"<!\[CDATA\[|\]\]>").unwrap().replace_all(s, "").to_string();
    let s = s.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"");
    let s = Regex::new("&#0?39;|&apos;").unwrap().replace_all(&s, "'").to_string();
    Regex::new("<[^>]+>").unwrap().replace_all(&s, "").trim().to_string()
}
/// RSS <item>s: {title, url, source, time (ms or null), summary (280 chars)}.
pub fn parse_rss(xml: &str, source: &str) -> Vec<Value> {
    let item = Regex::new(r"<item>([\s\S]*?)</item>").unwrap();
    let mut items = vec![];
    for c in item.captures_iter(xml) {
        let block = &c[1];
        let pick = |tag: &str| {
            let re = Regex::new(&format!(r"<{tag}[^>]*>([\s\S]*?)</{tag}>")).unwrap();
            re.captures(block).map(|m| decode(&m[1])).unwrap_or_default()
        };
        let title = pick("title");
        if title.is_empty() {
            continue;
        }
        // web links only: the side panel opens this when the card is clicked
        let mut link = pick("link").trim().to_string();
        let l = link.to_lowercase();
        if !l.starts_with("http://") && !l.starts_with("https://") {
            link.clear();
        }
        let summary = String::from_utf16_lossy(&pick("description").encode_utf16().take(280).collect::<Vec<u16>>());
        items.push(json!({ "title": title, "url": link, "source": source, "time": ms_or_null(js_date_parse(&pick("pubDate"))), "summary": summary }));
    }
    items
}

/// Cointelegraph + Decrypt headlines, newest first (cached 10 min).
pub async fn crypto_news() -> Vec<Value> {
    cached("news:crypto", 10 * 60000, async {
        let feeds = [("https://cointelegraph.com/rss", "Cointelegraph"), ("https://decrypt.co/feed", "Decrypt")];
        let lists = join_all(feeds.iter().map(|(u, name)| async move {
            let mut r = dw_core::net::Request::get(*u).stale_on_error(false).timeout_ms(10000);
            r.headers = vec![("User-Agent".into(), "Mozilla/5.0 Deepwater".into())];
            let rep = send(r).await;
            if rep.ok() {
                parse_rss(&rep.text(), name)
            } else {
                vec![]
            }
        }))
        .await;
        let mut all: Vec<Value> = lists.into_iter().flatten().collect();
        all.sort_by(|a, b| b["time"].as_f64().unwrap_or(0.0).partial_cmp(&a["time"].as_f64().unwrap_or(0.0)).unwrap_or(std::cmp::Ordering::Equal));
        Ok(all)
    })
    .await
    .unwrap_or_default()
}
/// The coin a crypto ticker is about ("BTCUSDT" → "BTC")
pub fn coin_base(ticker: &str) -> String {
    let t = Regex::new(r"-|\.P$").unwrap().replace_all(ticker, "").to_string();
    let t = Regex::new("(USDT|USDC|FDUSD|USD|BTC|ETH|EUR)$").unwrap().replace(&t, "").to_string();
    let t = if t == "XBT" { "BTC".to_string() } else { t };
    if t.is_empty() {
        "BTC".into()
    } else {
        t
    }
}
pub fn crypto_headlines(base: &str, all: &[Value]) -> Value {
    let words: Vec<String> = {
        let w = coin_names(base);
        if w.is_empty() {
            vec![base.to_lowercase()]
        } else {
            w.into_iter().map(String::from).collect()
        }
    };
    let esc: Vec<String> = words.iter().map(|w| regex::escape(w)).collect();
    let re = RegexBuilder::new(&format!(r"\b({})\b", esc.join("|"))).case_insensitive(true).build().unwrap();
    let hits: Vec<Value> = all.iter().filter(|n| re.is_match(&format!("{} {}", js_string(&n["title"]), js_string(&n["summary"])))).cloned().collect();
    if hits.len() >= 3 {
        json!({ "items": hits.into_iter().take(30).collect::<Vec<_>>(), "note": format!("Headlines mentioning {base}") })
    } else {
        json!({ "items": all.iter().take(30).cloned().collect::<Vec<_>>(), "note": format!("Few headlines mention {base} right now, so these are the latest crypto headlines") })
    }
}
pub fn nasdaq_news_rows(j: &Value) -> Vec<Value> {
    let Some(rows) = j["data"]["rows"].as_array() else { return vec![] };
    rows.iter()
        .map(|r| {
            let url = &r["url"];
            let mut o = Map::new();
            o.insert("url".into(), json!(if url.as_str().map(|u| u.starts_with("http")).unwrap_or(false) { url.as_str().unwrap().to_string() } else { format!("https://www.nasdaq.com{}", js_string(url)) }));
            o.insert("time".into(), ms_or_null(r["created"].as_str().map(js_date_parse).unwrap_or(f64::NAN)));
            o.insert("summary".into(), or_empty(&r["description"]));
            put_present(&mut o, "title", r, "title");
            put_present(&mut o, "source", r, "publisher");
            put_present(&mut o, "ago", r, "ago");
            Value::Object(o)
        })
        .collect()
}
/// {items, note}: crypto headlines for BINANCE/COINBASE/KRAKEN symbols, Nasdaq headlines for US ones.
pub async fn news_for(sym: &Symbol) -> Value {
    if offline() {
        return json!({ "items": [], "note": "" });
    }
    if ["BINANCE", "COINBASE", "KRAKEN"].contains(&sym.exchange.as_str()) {
        return crypto_headlines(&coin_base(&sym.ticker), &crypto_news().await);
    }
    if sym.exchange == "US" {
        let ticker = sym.ticker.clone();
        let t2 = ticker.clone();
        let items = cached(&format!("news:{ticker}"), 10 * 60000, async move {
            // stocks, then etf, then index: the first class with headlines wins
            for cls in ["stocks", "etf", "index"] {
                let q = encode_uri_component(&format!("{}|{cls}", t2.to_lowercase()));
                if let Some((_, v)) = get_raw(&format!("https://api.nasdaq.com/api/news/topic/articlebysymbol?q={q}&offset=0&limit=30&fallback=true")).await {
                    let items = nasdaq_news_rows(&v);
                    if !items.is_empty() {
                        return Ok(items);
                    }
                }
            }
            Ok(vec![])
        })
        .await
        .unwrap_or_default();
        let note = if items.is_empty() { format!("No headlines found for {ticker}") } else { format!("Headlines for {ticker} from Nasdaq") };
        return json!({ "items": items, "note": note });
    }
    json!({ "items": [], "note": "Headlines are available for crypto and US stocks." })
}
/// The string form resolves the symbol first, as the JS does; its errors come back as is.
pub async fn news(symbol: &str) -> DResult<Value> {
    if offline() {
        return Ok(json!({ "items": [], "note": "" }));
    }
    let sym = providers::resolve(symbol).await?;
    Ok(news_for(&sym).await)
}

// ---------- fundamentals ----------
fn table(t: &Value, header_keys: &[String]) -> Value {
    if !truthy(&t["headers"]) || !truthy(&t["rows"]) {
        return Value::Null;
    }
    let keys: Vec<&String> = header_keys.iter().filter(|k| *k != "value1").collect();
    let periods: Vec<Value> = keys.iter().map(|k| t["headers"].get(k.as_str()).cloned().unwrap_or(Value::Null)).collect();
    let rows: Vec<Value> = t["rows"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|r| {
            let values: Vec<Value> = keys.iter().map(|k| match r.get(k.as_str()) {
                None | Some(Value::Null) => json!(""),
                Some(v) => v.clone(),
            }).collect();
            let mut row = json!({ "values": values });
            if let Some(l) = r.get("value1") {
                row["label"] = l.clone();
            }
            row
        })
        .collect();
    json!({ "periods": periods, "rows": rows })
}
/// The three Nasdaq answers (raw bodies, empty = the request failed) to the JS object.
pub fn financials_from(sym: &Symbol, frequency: &str, fin_body: &[u8], sum_body: &[u8], ed_body: &[u8]) -> DResult<Value> {
    let parse = |b: &[u8]| serde_json::from_slice::<Value>(b).unwrap_or(Value::Null);
    let (fin, sum, ed) = (parse(fin_body), parse(sum_body), parse(ed_body));
    let d = if truthy(&fin["data"]) { fin["data"].clone() } else { json!({}) };
    let mut stats = vec![];
    if let Some(sd) = sum["data"]["summaryData"].as_object() {
        for k in json_keys_in_order(sum_body, &["data", "summaryData"]) {
            let x = &sd[&k];
            let value = &x["value"];
            if !truthy(value) || value == "N/A" {
                continue;
            }
            let mut s = Map::new();
            if let Some(l) = x.get("label") {
                s.insert("label".into(), l.clone());
            }
            s.insert("value".into(), value.clone());
            stats.push(Value::Object(s));
        }
    }
    let next = if truthy(&ed["data"]["reportText"]) { js_string(&ed["data"]["reportText"]) } else { String::new() };
    let next = Regex::new(r"\s+").unwrap().replace_all(&next, " ").trim().to_string();
    let tbl = |name: &str| table(&d[name], &json_keys_in_order(fin_body, &["data", name, "headers"]));
    let out = json!({ "symbol": sym.id, "frequency": frequency, "stats": stats, "nextEarnings": next,
        "income": tbl("incomeStatementTable"), "balance": tbl("balanceSheetTable"), "cashflow": tbl("cashFlowTable"), "ratios": tbl("financialRatiosTable"),
        "note": "Statement figures are in thousands of US dollars, as Nasdaq reports them." });
    if out["income"].is_null() && stats.is_empty() {
        return Err(DataError::status(format!("Nasdaq has no financials for {} (ETFs and funds don't file them).", sym.ticker), 404));
    }
    Ok(out)
}
/// {symbol, frequency, stats:[{label,value}], nextEarnings, income, balance, cashflow, ratios, note}. Errors: 422 not a
/// US stock, 404 Nasdaq has nothing. Offline: null.
pub async fn financials(symbol: &str, frequency: &str) -> DResult<Value> {
    if offline() {
        return Ok(Value::Null);
    }
    let sym = providers::resolve(symbol).await?;
    if sym.exchange != "US" {
        return Err(DataError::status("Financial statements are for US-listed stocks.", 422));
    }
    let f = if frequency == "quarterly" { 2 } else { 1 };
    let (s2, fr) = (sym.clone(), frequency.to_string());
    cached(&format!("fin:{}:{f}", sym.ticker), 6 * 3600000, async move {
        // the ticker comes from the user or the API: encoded, so "A/../../X" stays one path segment
        let t = encode_uri_component(&s2.ticker);
        let urls = [
            format!("https://api.nasdaq.com/api/company/{t}/financials?frequency={f}"),
            format!("https://api.nasdaq.com/api/quote/{t}/summary?assetclass=stocks"),
            format!("https://api.nasdaq.com/api/analyst/{t}/earnings-date"),
        ];
        let b = join_all(urls.iter().map(|u| get_raw(u))).await;
        let body = |i: usize| b[i].as_ref().map(|x| x.0.clone()).unwrap_or_default();
        financials_from(&s2, &fr, &body(0), &body(1), &body(2))
    })
    .await
}
