//! Port of server.js through src/charts/data/ApiServer.{h,cpp}: the local HTTP API, served by Deepwater while it runs
//! (docs/charts/api.md).
//!
//!   http://127.0.0.1:3777 (or the next free port, up to 20 more; env PORT picks the first one)
//!
//! Same routes, status codes, error JSON ({ "error": "..." }), body limits and security check as the JS (this computer
//! only: Host must be localhost / 127.0.0.1 / ::1; writes need the header x-qt: 1 and a same-host Origin; a browser's
//! cross-site request is refused), no CORS headers. Deepwater adds a key Quant Terminal does not have: every request but "/"
//! carries `Authorization: Bearer <key>`, the key being the text of <data>/charts/api-token (made at the first start,
//! readable by this user account only), so another program or another user account of the computer that does not hold it
//! cannot read the webhooks or drive the app (401). Left out: the PTQ routes and the web UI's static files ("/" answers
//! a short JSON saying so). POST /api/shutdown is refused (403). The routes are checked in the JS order, in one handler,
//! so a method a route doesn't take falls through to the next routes and finally to 404 "Unknown endpoint".
use super::fetch::*;
use super::{alerts, custom_files, imports, market_info, providers, scan, store};
use crate::core::backtest::{self as bt, js_num, js_string, js_truthy};
use crate::core::types::*;
use crate::core::{ind, quant};
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, Response, StatusCode};
use serde_json::{json, Map, Value};
use std::convert::Infallible;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::OnceLock;

/// The Quant Terminal release the API follows.
pub const PORTED_VERSION: &str = "1.0.0";
pub const DEFAULT_BODY_LIMIT: usize = 2_000_000;
static PORT: AtomicU16 = AtomicU16::new(0);
static CHECKER: AtomicBool = AtomicBool::new(false);

/// Pages another domain serves on the local API (Qt Server::setPage: the Windows TV pane at /squawk-tv on localhost):
/// GET <path> answers the HTML. An empty page removes it.
pub fn set_page(path: &str, html: Vec<u8>) {
    let mut p = pages().lock();
    if html.is_empty() {
        p.remove(path);
    } else {
        p.insert(path.to_string(), html);
    }
}
fn pages() -> &'static parking_lot::Mutex<std::collections::HashMap<String, Vec<u8>>> {
    static P: OnceLock<parking_lot::Mutex<std::collections::HashMap<String, Vec<u8>>>> = OnceLock::new();
    P.get_or_init(Default::default)
}
/// The API's URL ("http://localhost:<port>"), empty while it does not listen.
pub fn url() -> String {
    match port() {
        0 => String::new(),
        p => format!("http://localhost:{p}"),
    }
}
/// The port the API listens on (0 = not listening).
pub fn port() -> u16 {
    PORT.load(Ordering::Relaxed)
}
/// This instance checks the alerts of the data folder (one checker per folder: a lock file held for the run).
pub fn is_checker() -> bool {
    CHECKER.load(Ordering::Relaxed)
}
fn take_checker_lock() -> bool {
    static F: OnceLock<Option<std::fs::File>> = OnceLock::new();
    F.get_or_init(|| {
        let p = store::data_dir().join("alerts-checker.lock");
        let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(p).ok()?;
        f.try_lock().ok()?;
        Some(f)
    })
    .is_some()
}

// ------------------------------------------------------------------------------------------------ the key
/// The file holding the API's key (64 hex characters): <data>/charts/api-token, mode 0600 on macOS and Linux. Made at the
/// first start, kept across launches so scripts can read it once; deleting it makes a new key at the next launch.
pub fn token_file() -> std::path::PathBuf {
    store::data_dir().join("api-token")
}
fn valid_token(t: &str) -> bool {
    t.len() == 64 && t.bytes().all(|c| c.is_ascii_hexdigit())
}
fn new_token() -> String {
    let a = uuid::Uuid::new_v4();
    let b = uuid::Uuid::new_v4();
    hex::encode([a.as_bytes().as_slice(), b.as_bytes().as_slice()].concat())
}
#[cfg(unix)]
fn private(path: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
}
#[cfg(not(unix))]
fn private(_: &std::path::Path) {}
/// Reads the key from its file, or makes it: created exclusively (another Deepwater of the same data folder starting at the
/// same time reads the one that won), never through a link, owner-only.
fn load_or_make_token(path: &std::path::Path) -> String {
    use std::io::Write;
    dw_core::paths::drop_link(path);
    for _ in 0..20 {
        if let Ok(t) = std::fs::read_to_string(path) {
            let t = t.trim().to_string();
            if valid_token(&t) {
                private(path);
                return t;
            }
            if !t.is_empty() {
                break; // not a key: replaced below
            }
            std::thread::sleep(std::time::Duration::from_millis(25)); // another start is writing it
            continue;
        }
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        match o.open(path) {
            Ok(mut f) => {
                let t = new_token();
                if f.write_all(t.as_bytes()).is_ok() {
                    private(path);
                    return t;
                }
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => break,
        }
    }
    // not a key, or still empty after half a second: replaced (owner only from creation); what the file then holds is
    // the key, should another start have written it meanwhile
    let t = new_token();
    if dw_core::paths::write_atomic_private(path, t.as_bytes()).is_err() {
        log::warn!("[charts] the local API key could not be written to {}", path.display());
    }
    match std::fs::read_to_string(path).map(|s| s.trim().to_string()) {
        Ok(f) if valid_token(&f) => f,
        _ => t,
    }
}
/// The API's key (read or made once per run).
pub fn token() -> &'static str {
    static T: OnceLock<String> = OnceLock::new();
    T.get_or_init(|| load_or_make_token(&token_file()))
}
fn ct_eq(want: &[u8], got: &[u8]) -> bool {
    // compared in constant time: how long a wrong key takes to refuse must not tell how much of it was right
    let mut diff: u8 = if got.len() == want.len() { 0 } else { 1 };
    for (i, w) in want.iter().enumerate() {
        diff |= w ^ got.get(i).copied().unwrap_or(0);
    }
    diff == 0
}
/// Whether the Authorization header carries the key ("Bearer <key>", the scheme in any case).
pub fn token_ok(authorization: &str) -> bool {
    let a = authorization.trim();
    let got = if a.len() > 7 && a[..7].eq_ignore_ascii_case("bearer ") { a[7..].trim() } else { "" };
    ct_eq(token().as_bytes(), got.as_bytes())
}
/// Requests answered without the key: "/" (says what the port is) and the pages the app itself registers (set_page),
/// which an <iframe> of the app loads and which hold nothing of the user's.
fn open_without_token(method: &str, path: &str) -> bool {
    matches!(method, "GET" | "HEAD") && (path == "/" || path == "/index.html" || pages().lock().contains_key(path))
}

/// The JS allowed(req): Host header, method, x-qt header, Origin header, plus Sec-Fetch-Site: a request a web page
/// sends from another site is refused for GET too (audit 2026-11-18).
pub fn allowed(host_header: &str, method: &str, xqt: &str, origin: Option<&str>, fetch_site: &str) -> bool {
    let host = regex::Regex::new(r":\d+$").unwrap().replace(host_header, "").to_string();
    let host = host.trim_start_matches('[').trim_end_matches(']').to_string();
    if !["localhost", "127.0.0.1", "::1"].contains(&host.as_str()) {
        return false;
    }
    if fetch_site.trim().eq_ignore_ascii_case("cross-site") {
        return false;
    }
    if let Some(o) = origin.filter(|o| !o.is_empty()) {
        // new URL(origin).host === req.headers.host; "null" and other opaque origins don't parse
        let ok = url::Url::parse(o)
            .ok()
            .and_then(|u| {
                let h = u.host_str()?.to_lowercase();
                let h = if h.contains(':') && !h.starts_with('[') { format!("[{h}]") } else { h };
                Some(match u.port() {
                    Some(p) => format!("{h}:{p}"),
                    None => h,
                })
            })
            .map(|h| h == host_header)
            .unwrap_or(false);
        if !ok {
            return false;
        }
    }
    if method != "GET" && method != "HEAD" && xqt != "1" {
        return false;
    }
    true
}

/// Number(PORT) || 3777, and -1 for a number that isn't a port (1..65535, whole).
pub fn env_port(value: &str) -> i64 {
    let d: f64 = match value.trim().parse() {
        Ok(d) => d,
        Err(_) => return 3777,
    };
    if d == 0.0 {
        return 3777;
    }
    if (1.0..=65535.0).contains(&d) && d.trunc() == d {
        d as i64
    } else {
        -1
    }
}
/// The JS body limits (readBody / readText).
pub fn body_limit(method: &str, path: &str) -> (usize, &'static str) {
    match (method, path) {
        ("POST", "/api/import/bars") => (300_000_000, "The file is over 300 MB"),
        ("POST", "/api/import/signal") => (100_000_000, "The file is over 100 MB"),
        ("PUT", "/api/state") => (20_000_000, "Request too large"),
        _ => (DEFAULT_BODY_LIMIT, "Request too large"),
    }
}
/// Whether the route reads the request body (the JS readBody / readText).
pub fn reads_body(m: &str, p: &str) -> bool {
    match m {
        "POST" => ["/api/scan", "/api/backtest", "/api/import/bars", "/api/import/signal", "/api/alerts", "/api/webhook-test", "/api/custom"].contains(&p),
        "PUT" => p == "/api/state",
        "PATCH" => p.starts_with("/api/alerts/") && p != "/api/alerts/log",
        _ => false,
    }
}

fn send_raw(status: u16, body: Vec<u8>, ty: &str, cache: &str) -> Response<Body> {
    Response::builder()
        .status(StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR))
        .header("content-type", ty)
        .header("cache-control", cache)
        .body(Body::from(body))
        .unwrap()
}
/// The JS send(res, status, body): JSON.stringify(body).
fn send_json(status: u16, v: &Value) -> Response<Body> {
    send_raw(status, store::stringify(v, 0).into_bytes(), "application/json", "no-store")
}
fn send_text(status: u16, t: &str) -> Response<Body> {
    send_raw(status, t.as_bytes().to_vec(), "text/plain; charset=utf-8", "no-store")
}
/// The JS catch: upstream failures are a bad gateway, whatever status the provider used.
fn send_error(e: &DataError) -> Response<Body> {
    let code = if e.upstream {
        502
    } else if (400..600).contains(&e.status) {
        e.status
    } else {
        500
    };
    send_json(code, &json!({ "error": e.message }))
}
fn http_error(status: u16, m: &str) -> DataError {
    DataError::status(m, status)
}
fn answer<T>(r: DResult<T>, to: impl FnOnce(T) -> Value) -> Response<Body> {
    match r {
        Ok(v) => send_json(200, &to(v)),
        Err(e) => send_error(&e),
    }
}
/// The JS readBody(req, limit): {} for an empty body, else a JSON object.
fn read_body(raw: &[u8], limit: usize) -> DResult<Map<String, Value>> {
    if raw.len() > limit {
        return Err(http_error(413, "Request too large"));
    }
    let text = String::from_utf8_lossy(raw);
    if text.is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(o)) => Ok(o),
        Ok(_) => Err(http_error(400, "The request body must be a JSON object")),
        Err(_) => Err(http_error(400, "The request body isn't valid JSON")),
    }
}
fn or_else(v: Option<&Value>, def: Value) -> Value {
    if js_truthy(v) {
        v.cloned().unwrap()
    } else {
        def
    }
}
/// Number(x) || def as an int for the providers' limits (they clamp it).
fn limit_of(v: Option<&Value>, def: i64) -> usize {
    let d = js_num(v);
    if !d.is_finite() || d == 0.0 {
        return def as usize;
    }
    d.clamp(1.0, 1e9) as usize
}
fn parse_query(raw: &str) -> std::collections::HashMap<String, String> {
    let mut q = std::collections::HashMap::new();
    for part in raw.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = part.split_once('=').unwrap_or((part, ""));
        let dec = |x: &str| percent_decode(&x.replace('+', " "));
        q.insert(dec(k), dec(v));
    }
    q
}
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() + 0 && i + 2 <= b.len() - 1 + 1 {
            if let (Some(h), Some(l)) = ((b.get(i + 1).copied().map(|c| (c as char).to_digit(16))).flatten(), (b.get(i + 2).copied().map(|c| (c as char).to_digit(16))).flatten()) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
fn platform_name() -> &'static str {
    if cfg!(target_os = "ios") {
        "ios"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(windows) {
        "win32"
    } else {
        "linux"
    }
}
fn mime_of(file: &str) -> &'static str {
    match file.rsplit('.').next().unwrap_or("").to_lowercase().as_str() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "txt" | "pine" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// The /api/backtest body → {symbol, tf, provider, bars, from, to, stats, trades, equity?, quantChecks?}.
pub async fn run_backtest(body: &Map<String, Value>, raw: &[u8]) -> DResult<Value> {
    let Some(Value::Object(strategy)) = body.get("strategy").cloned() else {
        return Err(http_error(400, "Send { symbol, tf, strategy: { indicators, entryLong, exitLong, ... } }"));
    };
    if !js_truthy(body.get("symbol")) {
        return Err(http_error(400, "Send { symbol, tf, strategy: { indicators, entryLong, exitLong, ... } }"));
    }
    let tf = js_string(Some(&or_else(body.get("tf"), json!("1D"))));
    // JS iterates strategy.indicators in insertion order (it picks the quant checks' tunables): read it from the text.
    let order = market_info::json_keys_in_order(raw, &["strategy", "indicators"]);
    let c = providers::get_candles(&js_string(body.get("symbol")), &tf, limit_of(Some(&or_else(body.get("limit"), json!(1500))), 1500)).await?;
    if c.candles.len() < 2 {
        return Err(http_error(422, "Not enough bars to test on"));
    }
    let mut sub: Bars = vec![];
    if strategy.get("intrabar") == Some(&json!("magnifier")) {
        let sec = tf_seconds(&tf);
        let span = (c.candles.last().unwrap().time - c.candles[0].time) as f64 + sec;
        if let Some((mtf, msec)) = bt::magnifier_tf(sec, span, 20000.0) {
            let (from, to) = (c.candles[0].time, c.candles.last().unwrap().time);
            let s = providers::get_candles(&c.symbol, &mtf, (span / msec as f64).ceil() as usize + 10).await?;
            sub = s.candles.into_iter().filter(|x| x.time >= from && (x.time as f64) < to as f64 + sec).collect();
        }
    }
    let want_checks = js_truthy(body.get("quantChecks"));
    let want_equity = js_truthy(body.get("equity"));
    tokio::task::spawn_blocking(move || -> DResult<Value> {
        // the market's trading days (VWAP resets, pivots) and Pine's syminfo, as on its chart
        let _sym = crate::core::pine_ind::SymbolScope::new(&c.symbol);
        let r = bt::backtest(&c.candles, &strategy, &sub).map_err(|e| http_error(400, &e.to_string()))?;
        let rj = r.to_json();
        let mut out = json!({ "symbol": c.symbol, "tf": tf, "provider": c.provider, "bars": c.candles.len(), "from": c.candles[0].time,
            "to": c.candles.last().unwrap().time, "stats": rj["stats"], "trades": rj["trades"] });
        if want_equity {
            out["equity"] = rj["equity"].clone();
        }
        if want_checks {
            let o = quant::Options { mc_runs: 2000, sub_bars: sub, indicator_order: order };
            let qj = quant::quant_checks(&c.candles, &strategy, &o, None).map_err(|e| http_error(400, &e.to_string()))?.to_json();
            let gates: Vec<Value> = qj["gates"].as_array().cloned().unwrap_or_default().iter().map(|g| json!({ "label": g["label"], "value": g["value"], "pass": g["pass"] })).collect();
            out["quantChecks"] = json!({ "passed": qj["passed"], "total": gates.len(), "gates": gates, "walkForward": qj["walkForward"], "monteCarlo": qj["monteCarlo"] });
        }
        Ok(out)
    })
    .await
    .map_err(|e| DataError::new(e.to_string()))?
}

/// GET /api/indicators: every indicator id with its inputs (key, type, default, options) and output keys.
pub fn indicators_json() -> Value {
    Value::Array(
        ind::all()
            .iter()
            .map(|d| {
                let inputs: Vec<Value> = d
                    .inputs
                    .iter()
                    .map(|i| {
                        let mut o = json!({ "key": i.key, "type": i.kind, "default": i.def });
                        if !i.options.is_empty() {
                            o["options"] = json!(i.options);
                        }
                        o
                    })
                    .collect();
                json!({ "id": d.id, "name": d.name, "inputs": inputs, "outputs": d.outputs.iter().map(|o| o.key.clone()).collect::<Vec<_>>() })
            })
            .collect(),
    )
}

async fn route(method: &str, path: &str, q: std::collections::HashMap<String, String>, raw: Vec<u8>) -> Response<Body> {
    let (p, m) = (path, method);
    let qv = |k: &str| q.get(k).cloned().unwrap_or_default();
    if !p.starts_with("/api/") {
        if p == "/" || p == "/index.html" {
            return send_json(200, &json!({ "ok": true, "app": "quant-terminal", "server": "Deepwater",
                "message": "The Charts tab's local API (same routes as Quant Terminal), served by Deepwater while it runs. There is no web page here: use the Charts tab, or call /api/... (docs/charts/api.md)." }));
        }
        if m == "GET" {
            if let Some(html) = pages().lock().get(p).cloned() {
                return send_raw(200, html, "text/html; charset=utf-8", "no-cache");
            }
        }
        if let Some(rest) = p.strip_prefix("/custom/") {
            let base = imports::custom_dir();
            let file = base.join(rest);
            let ok = file.canonicalize().ok().zip(base.canonicalize().ok()).map(|(f, b)| f.starts_with(&b)).unwrap_or(false);
            if rest.contains("..") || (file.exists() && !ok) {
                return send_text(403, "Forbidden");
            }
            return match std::fs::read(&file) {
                Ok(b) if file.is_file() => send_raw(200, b, mime_of(rest), "no-cache"),
                _ => send_text(404, "Not found"),
            };
        }
        return send_text(404, "Not found");
    }
    if p == "/api/health" {
        let active = alerts::list().iter().filter(|a| js_truthy(a.get("active"))).count();
        return send_json(200, &json!({ "ok": true, "app": "quant-terminal", "server": "Deepwater", "deepwater": dw_core::VERSION,
            "root": std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.display().to_string())).unwrap_or_default(),
            "dataDir": store::data_dir().display().to_string(), "version": PORTED_VERSION, "qt": "tauri", "platform": platform_name(),
            "providers": providers::health_json(), "feeds": super::feeds::configured(),
            "yahoo": if providers::yahoo_available() { "available" } else { "rate limited" }, "alerts": active }));
    }
    if p == "/api/probe" {
        return send_json(200, &providers::probe_all().await);
    }
    if p == "/api/resolve" {
        return answer(providers::resolve(&qv("symbol")).await, |s| json!(s));
    }
    if p == "/api/search" {
        return send_json(200, &json!(providers::search(&qv("q")).await));
    }
    if p == "/api/spread" {
        return answer(providers::get_spread(&qv("symbol")).await, |s| json!(s));
    }
    if p == "/api/candles" {
        let tf = if qv("tf").is_empty() { "1D".to_string() } else { qv("tf") };
        let limit = if q.contains_key("limit") { limit_of(Some(&crate::core::jnum(imports::js_number(&qv("limit")))), 1500) } else { 1500 };
        return answer(providers::get_candles(&qv("symbol"), &tf, limit).await, |c| c.to_json());
    }
    if p == "/api/quotes" {
        let symbols: Vec<String> = qv("symbols").split(',').filter(|s| !s.is_empty()).take(200).map(String::from).collect();
        return send_json(200, &providers::quotes_to_json(&providers::get_quotes(&symbols).await));
    }
    if p == "/api/calendar" {
        return answer(providers::economic_calendar().await, Value::Array);
    }
    if p == "/api/earnings" || p == "/api/dividends" {
        let days = limit_of(Some(&crate::core::jnum(imports::js_number(&qv("days")))), 5) as i64;
        let a = if p == "/api/earnings" { market_info::earnings(days).await } else { market_info::dividends(days).await };
        return send_json(200, &Value::Array(a));
    }
    if p == "/api/news" {
        return answer(market_info::news(&qv("symbol")).await, |v| v);
    }
    if p == "/api/financials" {
        let f = if q.contains_key("frequency") { qv("frequency") } else { "annual".into() };
        return answer(market_info::financials(&qv("symbol"), &f).await, |v| v);
    }
    if p == "/api/screener" {
        let u = if qv("universe").is_empty() { "crypto".to_string() } else { qv("universe") };
        let r = if u == "crypto" { providers::crypto_screener().await } else { providers::nasdaq_screener(if u == "etf" { "etf" } else { "stocks" }).await };
        return answer(r, |rows| providers::rows_to_json(&rows));
    }
    if p == "/api/scan" && m == "POST" {
        let b = match read_body(&raw, DEFAULT_BODY_LIMIT) {
            Ok(b) => b,
            Err(e) => return send_error(&e),
        };
        let rules = b.get("rules");
        let rules_ok = matches!(rules, None | Some(Value::Null) | Some(Value::Array(_)));
        let Some(Value::Array(symbols)) = b.get("symbols") else { return send_error(&http_error(400, "Send { symbols: [...], rules: [...] }")) };
        if !rules_ok {
            return send_error(&http_error(400, "Send { symbols: [...], rules: [...] }"));
        }
        let tf = js_string(Some(&or_else(b.get("tf"), json!("1D"))));
        let inds = or_else(b.get("indicators"), json!({})).as_object().cloned().unwrap_or_default();
        let rules = rules.and_then(|r| r.as_array()).cloned().unwrap_or_default();
        return send_json(200, &Value::Array(scan::scan(symbols, &tf, &inds, &rules).await));
    }
    if p == "/api/backtest" && m == "POST" {
        let b = match read_body(&raw, DEFAULT_BODY_LIMIT) {
            Ok(b) => b,
            Err(e) => return send_error(&e),
        };
        return answer(run_backtest(&b, &raw).await, |v| v);
    }
    if p == "/api/imports" {
        let a = tokio::task::spawn_blocking(imports::list_imports_json).await.unwrap_or(Value::Array(vec![]));
        return send_json(200, &a);
    }
    if p == "/api/import/bars" && m == "POST" {
        let name = qv("name");
        let r = tokio::task::spawn_blocking(move || imports::import_bars(&name, &String::from_utf8_lossy(&raw))).await;
        return match r {
            Ok(Ok(s)) => send_json(200, &s.to_json()),
            Ok(Err(e)) => send_error(&http_error(e.status, &e.message)),
            Err(e) => send_error(&DataError::new(e.to_string())),
        };
    }
    if p == "/api/import/signal" && m == "POST" {
        let name = qv("name");
        let r = tokio::task::spawn_blocking(move || custom_files::import_signal(&name, &String::from_utf8_lossy(&raw))).await;
        return match r {
            Ok(Ok(v)) => {
                dw_core::events::emit("charts.customChanged", json!({ "file": v["file"] }));
                send_json(200, &v)
            }
            Ok(Err(e)) => send_error(&http_error(e.status, &e.message)),
            Err(e) => send_error(&DataError::new(e.to_string())),
        };
    }
    if p == "/api/indicators" {
        return send_json(200, &indicators_json());
    }
    if p == "/api/state" {
        if m == "GET" {
            return send_json(200, &store::read("state", json!({})).0);
        }
        if m == "PUT" {
            let b = match read_body(&raw, body_limit(m, p).0) {
                Ok(b) => b,
                Err(e) => return send_error(&e),
            };
            let (next, err) = store::merge_state(&b);
            if let Some(e) = err {
                return send_json(500, &json!({ "error": e }));
            }
            dw_core::events::emit("charts.stateChanged", json!({ "state": next, "patch": b }));
            return send_json(200, &json!({ "ok": true }));
        }
    }
    if p == "/api/alerts" {
        if m == "GET" {
            return send_json(200, &Value::Array(alerts::list()));
        }
        if m == "POST" {
            let b = match read_body(&raw, DEFAULT_BODY_LIMIT) {
                Ok(b) => b,
                Err(e) => return send_error(&e),
            };
            return answer(alerts::add(&Value::Object(b)), |v| v);
        }
    }
    if p == "/api/alerts/log" {
        return send_json(200, &Value::Array(alerts::history()));
    }
    if p == "/api/alerts/check" && m == "POST" {
        alerts::evaluate().await;
        return send_json(200, &json!({ "ok": true }));
    }
    if let Some(rest) = p.strip_prefix("/api/alerts/") {
        let id = rest.split('/').next().unwrap_or("");
        if m == "DELETE" {
            alerts::remove(id);
            return send_json(200, &json!({ "ok": true }));
        }
        if m == "PATCH" {
            let b = match read_body(&raw, DEFAULT_BODY_LIMIT) {
                Ok(b) => b,
                Err(e) => return send_error(&e),
            };
            return answer(alerts::update(id, &b), |v| v);
        }
    }
    if p == "/api/webhook-test" && m == "POST" {
        let b = match read_body(&raw, DEFAULT_BODY_LIMIT) {
            Ok(b) => b,
            Err(e) => return send_error(&e),
        };
        let hook = if js_truthy(b.get("url")) { js_string(b.get("url")) } else { String::new() };
        if !regex::RegexBuilder::new(r"^https?://[^\s]+$").case_insensitive(true).build().unwrap().is_match(&hook) {
            return send_error(&http_error(400, "Webhook must be an http(s) URL"));
        }
        let (status, error) = alerts::post_json(&hook, &json!({ "text": "Deepwater test alert", "content": "Deepwater test alert" })).await;
        return if status == 0 { send_json(500, &json!({ "error": error })) } else { send_json(200, &json!({ "ok": (200..300).contains(&status), "status": status })) };
    }
    if p == "/api/custom" {
        if m == "GET" {
            return send_json(200, &Value::Array(custom_files::list_custom()));
        }
        if m == "POST" {
            let b = match read_body(&raw, DEFAULT_BODY_LIMIT) {
                Ok(b) => b,
                Err(e) => return send_error(&e),
            };
            let name = js_string(b.get("name"));
            let code = if js_truthy(b.get("code")) { js_string(b.get("code")) } else { String::new() };
            let r = tokio::task::spawn_blocking(move || custom_files::save_custom(&name, &code)).await.unwrap_or_default();
            if r.status == 200 {
                dw_core::events::emit("charts.customChanged", json!({ "file": r.file }));
            }
            return send_json(if r.status == 0 { 500 } else { r.status }, &r.to_json());
        }
    }
    if let Some(file) = p.strip_prefix("/api/custom/") {
        if m == "DELETE" {
            let f = std::path::Path::new(file).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
            custom_files::delete_custom(&f);
            dw_core::events::emit("charts.customChanged", json!({ "file": f }));
            return send_json(200, &json!({ "ok": true }));
        }
    }
    if p == "/api/shutdown" && m == "POST" {
        return send_json(403, &json!({ "error": "Deepwater serves this API while it runs and isn't shut down over HTTP. Quit Deepwater to stop it." }));
    }
    send_json(404, &json!({ "error": "Unknown endpoint" }))
}

/// GET /api/events: server-sent events, `retry: 3000`, a `: keep-alive` comment every 25 s, an `alert` event each time
/// one fires.
fn events_stream() -> Response<Body> {
    let mut rx = dw_core::events::subscribe();
    let stream = async_stream(move |tx| async move {
        let _ = tx.send(Ok::<_, Infallible>(bytes_of("retry: 3000\n\n"))).await;
        let mut keep = tokio::time::interval(std::time::Duration::from_secs(25));
        keep.tick().await;
        loop {
            tokio::select! {
                ev = rx.recv() => match ev {
                    Ok(e) if e.topic == "charts.alertFired" => {
                        if tx.send(Ok(bytes_of(&format!("event: alert\ndata: {}\n\n", store::stringify(&e.payload, 0))))).await.is_err() { break; }
                    }
                    Ok(_) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(_) => break,
                },
                _ = keep.tick() => {
                    if tx.send(Ok(bytes_of(": keep-alive\n\n"))).await.is_err() { break; }
                }
            }
        }
    });
    Response::builder()
        .status(200)
        .header("content-type", "text/event-stream")
        .header("cache-control", "no-cache")
        .header("connection", "keep-alive")
        .body(Body::from_stream(stream))
        .unwrap()
}
fn bytes_of(s: &str) -> axum::body::Bytes {
    axum::body::Bytes::from(s.to_string())
}
fn async_stream<F, Fut>(f: F) -> impl futures::Stream<Item = Result<axum::body::Bytes, Infallible>>
where
    F: FnOnce(tokio::sync::mpsc::Sender<Result<axum::body::Bytes, Infallible>>) -> Fut,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let (tx, rx) = tokio::sync::mpsc::channel(16);
    tokio::spawn(f(tx));
    futures::stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|x| (x, rx)) })
}

async fn handle(req: Request<Body>) -> Response<Body> {
    let method = req.method().as_str().to_string();
    let path = req.uri().path().to_string();
    let query = req.uri().query().unwrap_or("").to_string();
    let h: &HeaderMap = req.headers();
    let get = |k: &str| h.get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let host = get("host");
    let origin = h.get("origin").and_then(|v| v.to_str().ok()).map(String::from);
    if !allowed(&host, &method, &get("x-qt"), origin.as_deref(), &get("sec-fetch-site")) {
        return send_json(403, &json!({ "error": "Forbidden" }));
    }
    // the key, from the head: a request without it is refused before its body is read
    if !open_without_token(&method, &path) && !token_ok(&get("authorization")) {
        let mut r = send_json(401, &json!({ "error": format!("Missing or wrong API key: send the header Authorization: Bearer <key>, the key being the text of {}", token_file().display()) }));
        r.headers_mut().insert("www-authenticate", axum::http::HeaderValue::from_static("Bearer"));
        return r;
    }
    let head = req.method() == Method::HEAD;
    let reads = reads_body(&method, &path);
    let (limit, msg) = body_limit(&method, &path);
    if reads {
        if let Some(len) = h.get("content-length").and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<usize>().ok()) {
            if len > limit {
                return send_json(413, &json!({ "error": msg }));
            }
        }
    }
    let raw = if reads {
        match axum::body::to_bytes(req.into_body(), limit).await {
            Ok(b) => b.to_vec(),
            Err(_) => return send_json(413, &json!({ "error": msg })),
        }
    } else {
        vec![] // a route that takes no body ignores one of any size
    };
    if path == "/api/events" {
        return events_stream();
    }
    let method = if head { "GET".to_string() } else { method };
    let mut r = route(&method, &path, parse_query(&query), raw).await;
    if head {
        *r.body_mut() = Body::empty();
    }
    r
}

/// Listens on 127.0.0.1: port from env PORT, else 3777; the next free one up to `tries` more. Returns the port.
pub async fn start(tries: u16) -> Result<u16, String> {
    let env = std::env::var("PORT").unwrap_or_default();
    let mut port = env_port(&env);
    if port < 0 {
        log::warn!("[charts] PORT {} isn't a port number (1 to 65535): using 3777", env.trim());
        port = 3777;
    }
    let mut port = port as u16;
    let mut left = tries;
    let listener = loop {
        match tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
            Ok(l) => break l,
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse && left > 0 && port < 65535 => {
                port += 1;
                left -= 1;
            }
            Err(e) => return Err(e.to_string()),
        }
    };
    let app = axum::Router::new().fallback(handle);
    token(); // the key file exists before the port answers
    PORT.store(port, Ordering::Relaxed);
    tokio::spawn(async move {
        // a failing accept waits longer each time (up to 10 s) and is logged once per run of failures, not every 100 ms
        let mut pause_ms = 100u64;
        loop {
            let (stream, _) = match listener.accept().await {
                Ok(x) => {
                    pause_ms = 100;
                    x
                }
                Err(e) => {
                    if pause_ms == 100 {
                        log::warn!("[charts] local API: {e}");
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(pause_ms)).await;
                    pause_ms = (pause_ms * 2).min(10_000);
                    continue;
                }
            };
            let app = app.clone();
            tokio::spawn(serve_connection(stream, app));
        }
    });
    log::info!("[charts] local API on http://localhost:{port}");
    Ok(port)
}

/// One connection: HTTP/1.1 through hyper, then a lingering close. A request refused from its head (413, 403) leaves
/// its body unread; closing a socket with unread data makes Windows send a reset that also throws away the answer the
/// client has not read yet. So the write side is shut first and what still comes is read and dropped (at most 2 s or
/// 8 MB), as web servers do, before the socket closes.
async fn serve_connection(stream: tokio::net::TcpStream, app: axum::Router) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let svc = hyper::service::service_fn(move |req: hyper::Request<hyper::body::Incoming>| {
        let app = app.clone();
        async move { tower::ServiceExt::oneshot(app, req.map(Body::new)).await }
    });
    let conn = hyper::server::conn::http1::Builder::new().serve_connection(hyper_util::rt::TokioIo::new(stream), svc).without_shutdown();
    let Ok(parts) = conn.await else { return };
    let mut s = parts.io.into_inner();
    let _ = s.shutdown().await;
    let mut buf = vec![0u8; 64 * 1024];
    let mut left: usize = 8 << 20;
    let end = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
    while left > 0 {
        match tokio::time::timeout_at(end, s.read(&mut buf)).await {
            Ok(Ok(n)) if n > 0 => left = left.saturating_sub(n),
            _ => break,
        }
    }
}

/// What the app does at launch (the Qt launch()): load the custom indicators, start the alerts checker (one per data
/// folder), and start the server if the setting charts.api is on (default true). DW_CHARTS_API=0 turns both off.
pub fn launch() {
    if std::env::var("DW_CHARTS_API").map(|v| v == "0").unwrap_or(false) {
        return;
    }
    tokio::spawn(async {
        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
        // the server starts alongside the load: a slow .pine file (seconds each) does not keep the API down
        if dw_core::settings::bool("charts.api", true) {
            tokio::spawn(async {
                if let Err(e) = start(20).await {
                    log::warn!("[charts] local API not started: {e}");
                }
            });
        }
        // The custom indicators, the .pine ones checked off the async runtime; the alerts checker starts once they are
        // registered, so a rule naming one finds it. A Charts page already open refreshes its definitions when the .js
        // files are in and for each Pine file (charts.customChanged { file, startup, error }), and reports a failure.
        let _ = tokio::task::spawn_blocking(|| {
            custom_files::load_all_custom_with(
                |file, error| dw_core::events::emit("charts.customChanged", serde_json::json!({ "file": file, "startup": true, "error": error })),
                || dw_core::events::emit("charts.customChanged", serde_json::json!({ "file": "", "startup": true, "error": "" })),
            )
        })
        .await;
        if take_checker_lock() {
            CHECKER.store(true, Ordering::Relaxed);
        } else {
            log::warn!("[charts] another Deepwater checks the alerts of this data folder: not checking them here");
        }
        alerts::start(15000);
    });
}
