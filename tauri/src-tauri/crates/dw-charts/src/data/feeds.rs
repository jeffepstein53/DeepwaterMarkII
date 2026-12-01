//! Port of lib/feeds.js through src/charts/data/Feeds.{h,cpp}. Your own market data keys, optional. The free public
//! sources stay the default; a key you add takes over the charts it covers, and the public sources stay behind it.
//!
//! Keys live in <data>/charts/feeds.json (the JS data/feeds.json). Each key is only ever sent to its own provider, in a
//! request header:
//! ```text
//!   { "alpaca":  { "keyId": "PK...", "secretKey": "...", "feed": "iex" },
//!     "polygon": { "apiKey": "..." },
//!     "oanda":   { "token": "...", "account": "practice" } }
//! ```
use super::fetch::*;
use crate::core::types::*;
use chrono::{Datelike, TimeZone, Timelike};
use parking_lot::Mutex;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::OnceLock;

const ALPACA: &str = "https://data.alpaca.markets";
const POLYGON: &str = "https://api.massive.com";
const OANDA_PRACTICE: &str = "https://api-fxpractice.oanda.com";
const OANDA_LIVE: &str = "https://api-fxtrade.oanda.com";

pub fn sources() -> Vec<dw_core::Source> {
    use dw_core::{Access, Source};
    let page = vec!["charts/charts".to_string()];
    vec![
        Source {
            id: "alpaca".into(),
            publisher: "Alpaca Markets (market data API)".into(),
            hosts: vec!["data.alpaca.markets".into()],
            access: Access::Key,
            pace_ms: 350,
            data: "US stock bars (IEX feed on a free account, SIP on a paid one), with the user's own key".into(),
            terms: "Used only with the user's own Alpaca key from <data>/charts/feeds.json, under the user's Alpaca account terms (free plan: 200 requests per minute; we stay under 3 per second)".into(),
            pages: page.clone(),
            ..Default::default()
        },
        Source {
            id: "polygon".into(),
            publisher: "Massive (ex-Polygon.io)".into(),
            hosts: vec!["api.massive.com".into()],
            access: Access::Key,
            pace_ms: 250,
            data: "US stock aggregates and CME futures aggregates (NQ, MNQ, ES, MES), with the user's own key".into(),
            terms: "Used only with the user's own Polygon/Massive key from <data>/charts/feeds.json, under the user's plan (the free plan allows 5 requests per minute and is end-of-day only; paid plans are unlimited)".into(),
            pages: page.clone(),
            ..Default::default()
        },
        Source {
            id: "oanda".into(),
            publisher: "OANDA v20 REST API".into(),
            hosts: vec!["api-fxpractice.oanda.com".into(), "api-fxtrade.oanda.com".into()],
            access: Access::Key,
            pace_ms: 100,
            data: "Forex, metals and CFD candles (mid prices) for the instruments of the user's account".into(),
            terms: "Used only with the user's own OANDA token from <data>/charts/feeds.json (practice or live server), under the user's OANDA account terms; OANDA allows 120 requests per second per connection, we stay far below".into(),
            pages: page,
            ..Default::default()
        },
    ]
}

/// <data>/charts/feeds.json (JS FEEDS_FILE)
pub fn feeds_file() -> std::path::PathBuf {
    dw_core::paths::data("charts").join("feeds.json")
}

struct Memo {
    mtime: Option<std::time::SystemTime>,
    value: Map<String, Value>,
}
fn memo() -> &'static Mutex<Memo> {
    static M: OnceLock<Mutex<Memo>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(Memo { mtime: None, value: Map::new() }))
}
/// The parsed file, re-read when its modification time changes (a key you add works without a restart).
pub fn feed_config() -> Map<String, Value> {
    let f = feeds_file();
    let Ok(meta) = std::fs::metadata(&f) else { return Map::new() };
    let mtime = meta.modified().ok();
    let mut m = memo().lock();
    if m.mtime != mtime || m.mtime.is_none() {
        // the user writes this file (an editor's default: readable by others); it holds keys: owner only (0600 on Unix)
        dw_core::paths::make_private(&f);
        let value = match std::fs::read(&f).map(|b| serde_json::from_slice::<Value>(&b)) {
            Ok(Ok(Value::Object(o))) => o,
            Ok(Err(e)) => {
                log::warn!("data/feeds.json isn't valid JSON, so your own keys are off: {e}");
                Map::new()
            }
            _ => Map::new(),
        };
        *m = Memo { mtime, value };
    }
    m.value.clone()
}
fn s(o: &Map<String, Value>, k: &str) -> String {
    match o.get(k) {
        Some(Value::String(x)) => x.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}
fn alpaca_cfg() -> Option<Map<String, Value>> {
    let a = feed_config().get("alpaca").and_then(|v| v.as_object().cloned())?;
    (!s(&a, "keyId").is_empty() && !s(&a, "secretKey").is_empty()).then_some(a)
}
fn polygon_cfg() -> Option<Map<String, Value>> {
    let c = feed_config();
    let p = match c.get("polygon") {
        Some(v) if !v.is_null() => v.as_object().cloned(),
        _ => c.get("massive").and_then(|v| v.as_object().cloned()),
    }?;
    (!s(&p, "apiKey").is_empty()).then_some(p)
}
fn oanda_cfg() -> Option<Map<String, Value>> {
    let o = feed_config().get("oanda").and_then(|v| v.as_object().cloned())?;
    (!s(&o, "token").is_empty()).then_some(o)
}
fn oanda_host() -> &'static str {
    if oanda_cfg().map(|o| s(&o, "account") == "live").unwrap_or(false) {
        OANDA_LIVE
    } else {
        OANDA_PRACTICE
    }
}
pub fn has_oanda() -> bool {
    oanda_cfg().is_some()
}
/// names only ("alpaca", "polygon", "oanda"): the keys never leave this module
pub fn configured() -> Vec<String> {
    let mut out = vec![];
    if alpaca_cfg().is_some() {
        out.push("alpaca".into());
    }
    if polygon_cfg().is_some() {
        out.push("polygon".into());
    }
    if oanda_cfg().is_some() {
        out.push("oanda".into());
    }
    out
}
/// "Alpaca (IEX)" / "Alpaca (SIP)"
pub fn alpaca_name() -> String {
    let feed = alpaca_cfg().map(|a| s(&a, "feed")).unwrap_or_default();
    format!("Alpaca ({})", if feed.is_empty() { "iex".to_string() } else { feed }.to_uppercase())
}
/// /^(Alpaca|Polygon|OANDA)\b/
pub fn is_key_provider(name: &str) -> bool {
    ["Alpaca", "Polygon", "OANDA"].iter().any(|p| name.starts_with(p) && name[p.len()..].chars().next().map(|c| !c.is_alphanumeric() && c != '_').unwrap_or(true))
}

// ---------- requests ----------
fn resting() -> &'static Mutex<HashMap<String, (i64, String, u16)>> {
    static R: OnceLock<Mutex<HashMap<String, (i64, String, u16)>>> = OnceLock::new();
    R.get_or_init(Default::default)
}
/// A provider that rate limits or refuses the key is skipped for a minute; the public sources carry the charts.
async fn get_feed(name: &str, url: &str, headers: Vec<(String, String)>) -> DResult<Value> {
    if let Some((until, why, st)) = resting().lock().get(name).cloned() {
        if until > now_ms() {
            return Err(DataError::upstream(why, st));
        }
    }
    let mut r = dw_core::net::Request::get(url).stale_on_error(false).timeout_ms(timeout_ms()).no_store();
    r.headers = vec![("Accept".into(), "application/json".into())];
    r.headers.extend(headers);
    let rep = send(r).await;
    if rep.status == 0 && !rep.error.is_empty() {
        return Err(DataError::upstream(format!("{name} couldn't be reached"), 0));
    }
    if !(200..300).contains(&rep.status) {
        let j: Value = serde_json::from_slice(&rep.body).unwrap_or(Value::Null);
        let detail = ["message", "errorMessage", "error"].iter().map(|k| js_str(&j[*k])).find(|x| !x.is_empty()).unwrap_or_default();
        let st = rep.status;
        let why = match st {
            401 => format!("{name} refused your key"),
            403 => format!("your {name} plan doesn't include this"),
            429 => format!("{name} is rate limiting your key"),
            _ => format!("{name} returned an error"),
        };
        if st == 401 || st == 429 {
            resting().lock().insert(name.into(), (now_ms() + 60000, why.clone(), st));
        }
        let mut e = DataError::upstream(why, st);
        e.detail = detail.chars().take(200).collect();
        return Err(e);
    }
    serde_json::from_slice(&rep.body).map_err(|e| DataError::new(format!("{name} sent an answer that isn't JSON ({e})")))
}

// ---------- shared ----------
/// New York's UTC offset (4 or 5) for the day of `sec`.
pub fn ny_offset_hours(sec: i64) -> i64 {
    let day = sec.div_euclid(86400);
    let t = chrono_tz::America::New_York.timestamp_opt(day * 86400 + 12 * 3600, 0).single();
    t.map(|d| 12 - d.hour() as i64).unwrap_or(5)
}
/// 09:30 to 16:00 New York, the same session the free sources chart.
pub fn in_us_session(sec: i64) -> bool {
    let local = (sec - ny_offset_hours(sec) * 3600).rem_euclid(86400);
    (34200..57600).contains(&local)
}
/// How far back to ask for `want` bars of `base`, with room for weekends, holidays and a stock's 6.5-hour day.
fn start_for(base: &str, want: f64, earliest_ms: i64) -> String {
    let sec = tf_seconds(base);
    let trading_days = if intraday(base) { want / (23400.0 / sec) } else { want };
    let days = (trading_days * 1.5).ceil() + 5.0;
    let t = ((now_ms() as f64 - days * 86400e3) as i64).max(earliest_ms);
    iso_date(t)
}
fn day_of(sec: i64) -> i64 {
    sec.div_euclid(86400) * 86400
}
fn finish(mut bars: Bars, base: &str, tf: &str, limit: usize) -> Bars {
    bars.sort_by_key(|b| b.time);
    let mut out: Bars = vec![];
    for b in bars {
        if out.last().map(|l| b.time > l.time).unwrap_or(true) {
            out.push(b);
        }
    }
    if base == tf {
        slice_last(&out, limit)
    } else {
        slice_last(&resample_to(&out, tf), limit)
    }
}
fn utc_ms(y: i32, m0: u32, d: u32, h: u32, mi: u32) -> i64 {
    chrono::Utc.with_ymd_and_hms(y, m0 + 1, d, h, mi, 0).single().map(|t| t.timestamp_millis()).unwrap_or(0)
}
fn num_or0(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        Value::String(x) => x.parse().unwrap_or(0.0),
        _ => 0.0,
    }
}
fn ratio(tf: &str, base: &str) -> usize {
    1.max((tf_seconds(tf) / tf_seconds(base)).round() as i64) as usize
}

const ALPACA_TF: [(&str, &str); 5] = [("1m", "1Min"), ("5m", "5Min"), ("15m", "15Min"), ("30m", "30Min"), ("1D", "1Day")];
const POLYGON_TF: [(&str, (i32, &str)); 5] = [("1m", (1, "minute")), ("5m", (5, "minute")), ("15m", (15, "minute")), ("30m", (30, "minute")), ("1D", (1, "day"))];
const FUT_RES: [(&str, &str); 6] = [("1m", "1min"), ("5m", "5min"), ("15m", "15min"), ("30m", "30min"), ("1h", "1hour"), ("1D", "1session")];
const OANDA_TF: [(&str, &str); 7] = [("1m", "M1"), ("5m", "M5"), ("15m", "M15"), ("30m", "M30"), ("1h", "H1"), ("4h", "H4"), ("1D", "D")];
fn keys<V>(l: &[(&'static str, V)]) -> Vec<&'static str> {
    l.iter().map(|p| p.0).collect()
}

/// Loop over Polygon's pages (at most 6, until `want` rows were taken). each_row returns true for a row it kept.
async fn polygon_pages(first_url: String, want: usize, mut each_row: impl FnMut(&Value) -> bool) -> DResult<()> {
    let key = polygon_cfg().map(|p| s(&p, "apiKey")).unwrap_or_default();
    let mut url = first_url;
    let (mut page, mut n) = (0, 0);
    while !url.is_empty() && page < 6 && n < want {
        page += 1;
        let j = get_feed("Polygon", &url, vec![("Authorization".into(), format!("Bearer {key}"))]).await?;
        for r in j["results"].as_array().cloned().unwrap_or_default() {
            if each_row(&r) {
                n += 1;
            }
        }
        // next_url is Polygon's own link to the next page; the key goes in the header, never the URL.
        let next = j["next_url"].as_str().unwrap_or("").to_string();
        url = match url::Url::parse(&next) {
            Ok(u) if u.scheme() == "https" && u.host_str() == Some("api.massive.com") => next,
            _ => String::new(),
        };
    }
    Ok(())
}

// ---------- Alpaca (US stocks) ----------
pub async fn alpaca_candles(ticker: String, tf: String, limit: usize) -> DResult<Bars> {
    let Some(k) = alpaca_cfg() else { return Err(DataError::new("No Alpaca key in data/feeds.json")) };
    let Some(base) = native_base_of(&tf, &keys(&ALPACA_TF)) else { return Err(DataError::new(format!("Alpaca can't build a {tf} chart"))) };
    let is_intra = intraday(&base);
    let r = ratio(&tf, &base);
    let want = (limit * r + r).min(60000);
    let headers = vec![("APCA-API-KEY-ID".to_string(), s(&k, "keyId")), ("APCA-API-SECRET-KEY".to_string(), s(&k, "secretKey"))];
    let feed = if s(&k, "feed").is_empty() { "iex".to_string() } else { s(&k, "feed") };
    let start = start_for(&base, want as f64, utc_ms(2016, 0, 1, 0, 0));
    let tfv = ALPACA_TF.iter().find(|x| x.0 == base).unwrap().1;
    let mut out: Bars = vec![];
    let mut token = String::new();
    let mut page = 0;
    while page < 12 && out.len() < want {
        let mut q = vec![("symbols", ticker.clone()), ("timeframe", tfv.to_string()), ("start", start.clone()), ("limit", "10000".to_string()), ("feed", feed.clone()), ("adjustment", "split".to_string()), ("sort", "desc".to_string())];
        if !token.is_empty() {
            q.push(("page_token", token.clone()));
        }
        page += 1;
        let j = get_feed("Alpaca", &format!("{ALPACA}/v2/stocks/bars?{}", form_encode(&q)), headers.clone()).await?;
        for b in j["bars"][&ticker].as_array().cloned().unwrap_or_default() {
            let ms = parse_iso_ms(b["t"].as_str().unwrap_or(""));
            if ms.is_nan() {
                continue;
            }
            let t = (ms / 1000.0).floor() as i64;
            if is_intra && !in_us_session(t) {
                continue;
            }
            out.push(Bar { time: if is_intra { t } else { day_of(t) }, open: plus(&b["o"]), high: plus(&b["h"]), low: plus(&b["l"]), close: plus(&b["c"]), volume: num_or0(&b["v"]) });
        }
        token = j["next_page_token"].as_str().unwrap_or("").to_string();
        if token.is_empty() {
            break;
        }
    }
    Ok(finish(out, &base, &tf, limit))
}

// ---------- Polygon / Massive (US stocks) ----------
pub async fn polygon_candles(ticker: String, tf: String, limit: usize) -> DResult<Bars> {
    if polygon_cfg().is_none() {
        return Err(DataError::new("No Polygon key in data/feeds.json"));
    }
    let Some(base) = native_base_of(&tf, &keys(&POLYGON_TF)) else { return Err(DataError::new(format!("Polygon can't build a {tf} chart"))) };
    let is_intra = intraday(&base);
    let r = ratio(&tf, &base);
    let want = (limit * r + r).min(60000);
    let (mult, span) = POLYGON_TF.iter().find(|x| x.0 == base).unwrap().1;
    let from = start_for(&base, want as f64, utc_ms(2003, 0, 1, 0, 0));
    let to = iso_date(now_ms() + 86400000);
    let mut out: Bars = vec![];
    polygon_pages(format!("{POLYGON}/v2/aggs/ticker/{}/range/{mult}/{span}/{from}/{to}?adjusted=true&sort=desc&limit=50000", encode_uri_component(&ticker)), want, |r| {
        let t = (plus(&r["t"]) / 1000.0).floor() as i64;
        if is_intra && !in_us_session(t) {
            return false;
        }
        out.push(Bar { time: if is_intra { t } else { day_of(t) }, open: plus(&r["o"]), high: plus(&r["h"]), low: plus(&r["l"]), close: plus(&r["c"]), volume: num_or0(&r["v"]) });
        true
    })
    .await?;
    Ok(finish(out, &base, &tf, limit))
}

/// Sources to try before the public ones for a US stock, in this order (Alpaca, then Polygon).
pub fn stock_chain(ticker: &str, tf: &str, limit: usize) -> Vec<ChainStep> {
    let mut chain = vec![];
    if alpaca_cfg().is_some() {
        let (t, f) = (ticker.to_string(), tf.to_string());
        chain.push(step(&alpaca_name(), move || alpaca_candles(t, f, limit)));
    }
    if polygon_cfg().is_some() {
        let (t, f) = (ticker.to_string(), tf.to_string());
        chain.push(step("Polygon", move || polygon_candles(t, f, limit)));
    }
    chain
}

// ---------- Polygon / Massive (CME futures) ----------
/// Equity index futures expire on the third Friday of March, June, September and December; trading moves to the next
/// contract 8 days before expiry.
fn third_friday(y: i32, m0: u32) -> i64 {
    let first = chrono::NaiveDate::from_ymd_opt(y, m0 + 1, 1).map(|d| d.weekday().num_days_from_sunday()).unwrap_or(0) as i64;
    utc_ms(y, m0, (1 + ((12 - first).rem_euclid(7)) + 14) as u32, 13, 30)
}
/// Front contract of an equity index future ("NQZ6"). now_ms < 0 = now.
pub fn front_contract(root: &str, now: i64) -> String {
    const CODES: &[u8] = b"FGHJKMNQUVXZ";
    let now = if now < 0 { now_ms() } else { now };
    let mut y = chrono::DateTime::from_timestamp_millis(now).map(|d| d.year()).unwrap_or(1970);
    for k in 0..12 {
        let m = 2 + 3 * (k % 4) as u32;
        if k != 0 && k % 4 == 0 {
            y += 1;
        }
        if now < third_friday(y, m) - 8 * 86400000 {
            return format!("{root}{}{}", CODES[m as usize] as char, y.rem_euclid(10));
        }
    }
    String::new()
}
pub async fn polygon_futures_candles(contract: String, tf: String, limit: usize) -> DResult<Bars> {
    if polygon_cfg().is_none() {
        return Err(DataError::new("No Polygon key in data/feeds.json"));
    }
    let Some(base) = native_base_of(&tf, &keys(&FUT_RES)) else { return Err(DataError::new(format!("Polygon can't build a {tf} futures chart"))) };
    let is_intra = intraday(&base);
    let sec = tf_seconds(&base);
    let r = ratio(&tf, &base);
    let want = (limit * r + r).min(60000);
    // Futures trade about 23 hours a day, 5 days a week.
    let days = if is_intra { ((want as f64 * sec / 82800.0) * 1.5).ceil() + 4.0 } else { (want as f64 * 1.5).ceil() + 5.0 };
    let since = iso_date((now_ms() as f64 - days * 86400e3) as i64);
    let res = FUT_RES.iter().find(|x| x.0 == base).unwrap().1;
    let mut out: Bars = vec![];
    polygon_pages(
        format!("{POLYGON}/futures/v1/aggs/{}?resolution={res}&window_start.gte={since}&sort=window_start.desc&limit=50000", encode_uri_component(&contract)),
        want,
        |r| {
            let t = if is_intra {
                (plus(&r["window_start"]) / 1e9).floor()
            } else {
                parse_iso_ms(&format!("{}T00:00:00Z", r["session_end_date"].as_str().unwrap_or(""))) / 1000.0
            };
            if !t.is_finite() || r["close"].is_null() {
                return false;
            }
            out.push(Bar { time: t as i64, open: plus(&r["open"]), high: plus(&r["high"]), low: plus(&r["low"]), close: plus(&r["close"]), volume: num_or0(&r["volume"]) });
            true
        },
    )
    .await?;
    Ok(finish(out, &base, &tf, limit))
}
/// [["Polygon NQZ6", …]] with a Polygon key, else empty.
pub fn futures_chain(root: &str, tf: &str, limit: usize) -> Vec<ChainStep> {
    if polygon_cfg().is_none() {
        return vec![];
    }
    let contract = front_contract(root, -1);
    let (c, f) = (contract.clone(), tf.to_string());
    vec![step(&format!("Polygon {contract}"), move || polygon_futures_candles(c, f, limit))]
}

// ---------- OANDA ----------
pub async fn oanda_candles(instrument: String, tf: String, limit: usize) -> DResult<Bars> {
    let Some(k) = oanda_cfg() else { return Err(DataError::new("No OANDA token in data/feeds.json")) };
    let Some(base) = native_base_of(&tf, &keys(&OANDA_TF)) else { return Err(DataError::new(format!("OANDA can't build a {tf} chart"))) };
    let r = ratio(&tf, &base);
    let gran = OANDA_TF.iter().find(|x| x.0 == base).unwrap().1;
    let mut q = vec![("price", "M".to_string()), ("granularity", gran.to_string()), ("count", (limit * r + r).min(5000).to_string())];
    // Daily bars start at UTC midnight, like every other source, rather than OANDA's 5pm New York.
    if base == "1D" {
        q.push(("dailyAlignment", "0".into()));
        q.push(("alignmentTimezone", "UTC".into()));
    }
    let j = get_feed(
        "OANDA",
        &format!("{}/v3/instruments/{}/candles?{}", oanda_host(), encode_uri_component(&instrument), form_encode(&q)),
        vec![("Authorization".into(), format!("Bearer {}", s(&k, "token")))],
    )
    .await?;
    let mut out = vec![];
    for c in j["candles"].as_array().cloned().unwrap_or_default() {
        let ms = parse_iso_ms(c["time"].as_str().unwrap_or(""));
        if !ms.is_finite() || !c["mid"].is_object() {
            continue;
        }
        let mid = &c["mid"];
        out.push(Bar { time: (ms / 1000.0).floor() as i64, open: num_or0(&mid["o"]), high: num_or0(&mid["h"]), low: num_or0(&mid["l"]), close: num_or0(&mid["c"]), volume: num_or0(&c["volume"]) });
    }
    Ok(finish(out, &base, &tf, limit))
}
/// Your OANDA key in front of the public sources for a forex pair or metal: EURUSD is EUR_USD there.
pub fn fx_chain(pair: &str, tf: &str, limit: usize) -> Vec<ChainStep> {
    if oanda_cfg().is_none() || pair.len() < 6 {
        return vec![];
    }
    let instrument = format!("{}_{}", &pair[..3], &pair[3..]);
    let f = tf.to_string();
    vec![step("OANDA", move || oanda_candles(instrument, f, limit))]
}

/// For the doctor / probeAll: does each key you added work? (name, check)
pub fn probes() -> Vec<(String, futures::future::BoxFuture<'static, DResult<Value>>)> {
    use futures::FutureExt;
    let mut out = vec![];
    let now = now_ms();
    let since = iso_date(now - 10 * 86400000);
    if let Some(k) = alpaca_cfg() {
        let feed = if s(&k, "feed").is_empty() { "iex".to_string() } else { s(&k, "feed") };
        let h = vec![("APCA-API-KEY-ID".to_string(), s(&k, "keyId")), ("APCA-API-SECRET-KEY".to_string(), s(&k, "secretKey"))];
        let url = format!("{ALPACA}/v2/stocks/bars?symbols=SPY&timeframe=1Day&limit=1&start={since}&feed={}", encode_uri_component(&feed));
        out.push(("Alpaca (your key)".to_string(), async move { get_feed("Alpaca", &url, h).await }.boxed()));
    }
    if let Some(p) = polygon_cfg() {
        let h = vec![("Authorization".to_string(), format!("Bearer {}", s(&p, "apiKey")))];
        let url = format!("{POLYGON}/v2/aggs/ticker/SPY/range/1/day/{since}/{}?limit=1", iso_date(now));
        out.push(("Polygon (your key)".to_string(), async move { get_feed("Polygon", &url, h).await }.boxed()));
    }
    if let Some(o) = oanda_cfg() {
        let h = vec![("Authorization".to_string(), format!("Bearer {}", s(&o, "token")))];
        let url = format!("{}/v3/instruments/EUR_USD/candles?granularity=D&count=1", oanda_host());
        out.push(("OANDA (your key)".to_string(), async move { get_feed("OANDA", &url, h).await }.boxed()));
    }
    out
}

#[cfg(test)]
mod tests {
    // feeds.json holds the user's keys: once read, it is owner only (0600), whatever mode the editor gave it
    #[cfg(unix)]
    #[test]
    fn feeds_file_is_made_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let f = super::feeds_file();
        // no usable key in it: the other tests of this process keep the public sources
        std::fs::write(&f, br#"{"polygon":{"note":"k"}}"#).unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644)).unwrap();
        *super::memo().lock() = super::Memo { mtime: None, value: Default::default() };
        assert!(super::feed_config().contains_key("polygon"));
        assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
        let _ = std::fs::remove_file(&f);
    }
}
