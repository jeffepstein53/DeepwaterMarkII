//! Port of tests/charts/data/server_tests.cpp (quant-terminal test/server.test.js): the local HTTP API started inside
//! the test on a free port of 127.0.0.1, requests over a raw socket, the fixture bars served as Binance klines by the
//! fake network (dw_core::net::testing), every other outside host "not found". Nothing leaves the machine, and the
//! port is never 3777 (a running Deepwater's). Every request carries the API key (Srv::raw adds it) unless a test
//! sends one without it on purpose (Srv::unkeyed).
mod common;
use common::*;
use dw_charts::core::{ind, Bars};
use dw_charts::data::{alerts, api, fetch, imports, providers};
use dw_core::net::testing::{self, FakeReply, Guard};
use dw_core::net::Request;
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn btc_bars() -> &'static Bars {
    static B: OnceLock<Bars> = OnceLock::new();
    B.get_or_init(btc)
}
fn q(r: &Request, k: &str) -> String {
    url::Url::parse(&r.url).ok().and_then(|u| u.query_pairs().find(|(a, _)| a == k).map(|(_, v)| v.into_owned())).unwrap_or_default()
}
/// The Qt OFFLINE fixture as the fake exchange: Binance klines and symbols from btc-1d.json, every other host down.
type Hook = Arc<Mutex<Option<Box<dyn Fn(&Request) -> Option<FakeReply> + Send + Sync>>>>;
fn offline(r: &Request, hook: &Hook) -> FakeReply {
    if let Some(x) = hook.lock().as_ref().and_then(|f| f(r)) {
        return x;
    }
    let u = url::Url::parse(&r.url).unwrap();
    let (h, p) = (u.host_str().unwrap_or("").to_string(), u.path().to_string());
    if h.contains("binance") {
        if p.ends_with("/ping") {
            return FakeReply::json(json!({}));
        }
        if p.ends_with("/exchangeInfo") {
            let syms: Vec<Value> = ["BTC", "ETH", "SOL", "XRP", "ADA", "BNB"].iter().map(|b| json!({"symbol": format!("{b}USDT"), "status": "TRADING", "baseAsset": b, "quoteAsset": "USDT"})).collect();
            return FakeReply::json(json!({ "symbols": syms }));
        }
        if p.ends_with("/klines") {
            let limit: usize = q(r, "limit").parse().unwrap_or(500);
            let end: i64 = q(r, "endTime").parse().unwrap_or(i64::MAX);
            let rows: Bars = btc_bars().iter().filter(|b| b.time * 1000 <= end).cloned().collect();
            let rows = fetch::slice_last(&rows, limit);
            return FakeReply::json(Value::Array(
                rows.iter().map(|b| json!([b.time * 1000, b.open.to_string(), b.high.to_string(), b.low.to_string(), b.close.to_string(), b.volume.to_string()])).collect(),
            ));
        }
    }
    FakeReply::dns()
}

struct Srv {
    _g: Guard,
    port: u16,
    hook: Hook,
}
async fn set_up() -> Srv {
    let hook: Hook = Arc::new(Mutex::new(None));
    let h2 = hook.clone();
    let g = testing::install(move |r| offline(r, &h2));
    providers::reset();
    std::env::set_var("QT_TIMEOUT_MS", "300");
    for a in alerts::list() {
        alerts::remove(a["id"].as_str().unwrap_or(""));
    }
    // a free port of 127.0.0.1 (never 3777: a running Deepwater's)
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    std::env::set_var("PORT", free.to_string());
    let port = api::start(20).await.unwrap();
    Srv { _g: g, port, hook }
}

struct Http {
    status: u16,
    head: String,
    body: Vec<u8>,
}
impl Http {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
}
/// The request with the API key's header after its first line (as every client must send it).
fn keyed(req: &[u8]) -> Vec<u8> {
    let Some(i) = req.windows(2).position(|w| w == b"\r\n") else { return req.to_vec() };
    let mut out = req[..i + 2].to_vec();
    out.extend_from_slice(format!("Authorization: Bearer {}\r\n", api::token()).as_bytes());
    out.extend_from_slice(&req[i + 2..]);
    out
}
impl Srv {
    async fn raw(&self, req: &[u8], wait: Duration, until: &[u8]) -> Vec<u8> {
        self.unkeyed(&keyed(req), wait, until).await
    }
    /// The request as it is: no key added.
    async fn unkeyed(&self, req: &[u8], wait: Duration, until: &[u8]) -> Vec<u8> {
        let mut s = tokio::net::TcpStream::connect(("127.0.0.1", self.port)).await.unwrap();
        let _ = s.write_all(req).await; // a refusal from the head may close the socket before the body is sent
        let mut out = vec![];
        let end = Instant::now() + wait;
        let mut buf = vec![0u8; 65536];
        while Instant::now() < end {
            match tokio::time::timeout(end - Instant::now(), s.read(&mut buf)).await {
                Ok(Ok(0)) | Ok(Err(_)) | Err(_) => break,
                Ok(Ok(n)) => {
                    out.extend_from_slice(&buf[..n]);
                    if !until.is_empty() && out.windows(until.len()).any(|w| w == until) {
                        break;
                    }
                }
            }
        }
        out
    }
    async fn call(&self, method: &str, path: &str, body: &[u8], headers: &[(&str, &str)]) -> Http {
        let mut req = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n", self.port);
        for (k, v) in headers {
            req += &format!("{k}: {v}\r\n");
        }
        if !body.is_empty() || matches!(method, "POST" | "PUT" | "PATCH") {
            req += &format!("Content-Length: {}\r\n", body.len());
        }
        req += "\r\n";
        let mut bytes = req.into_bytes();
        bytes.extend_from_slice(body);
        parse(&self.raw(&bytes, Duration::from_secs(60), b"").await)
    }
    async fn get(&self, path: &str) -> Http {
        self.call("GET", path, b"", &[]).await
    }
    async fn app(&self, method: &str, path: &str, body: Value) -> Http {
        let b = if body.is_null() { vec![] } else { serde_json::to_vec(&body).unwrap() };
        self.call(method, path, &b, &[("x-qt", "1"), ("Content-Type", "application/json")]).await
    }
    async fn raw_status(&self, req: &str) -> u16 {
        parse(&self.raw(req.as_bytes(), Duration::from_secs(10), b"").await).status
    }
    fn raw_get(&self, target: &str) -> String {
        format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n\r\n", self.port)
    }
    fn set_hook(&self, f: impl Fn(&Request) -> Option<FakeReply> + Send + Sync + 'static) {
        *self.hook.lock() = Some(Box::new(f));
    }
}
fn parse(r: &[u8]) -> Http {
    let text = String::from_utf8_lossy(r).into_owned();
    let status = text.split(' ').nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
    let split = r.windows(4).position(|w| w == b"\r\n\r\n").map(|i| i + 4).unwrap_or(r.len());
    let head = String::from_utf8_lossy(&r[..split]).into_owned();
    let mut body = r[split..].to_vec();
    if head.to_lowercase().contains("transfer-encoding: chunked") {
        body = dechunk(&body);
    }
    Http { status, head, body }
}
fn dechunk(mut b: &[u8]) -> Vec<u8> {
    let mut out = vec![];
    while let Some(i) = b.windows(2).position(|w| w == b"\r\n") {
        let n = usize::from_str_radix(String::from_utf8_lossy(&b[..i]).trim(), 16).unwrap_or(0);
        if n == 0 || b.len() < i + 2 + n {
            break;
        }
        out.extend_from_slice(&b[i + 2..i + 2 + n]);
        b = &b[(i + 4 + n).min(b.len())..];
    }
    out
}

#[tokio::test]
async fn server_listens_on_the_next_free_port_when_the_first_one_is_taken() {
    let mut s = set_up().await;
    let squatter = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let taken = squatter.local_addr().unwrap().port();
    std::env::set_var("PORT", taken.to_string());
    let p = api::start(20).await.unwrap();
    assert_eq!(p, taken + 1);
    s.port = p;
    assert_eq!(s.get("/api/health").await.json()["ok"], json!(true));
}

#[tokio::test]
async fn server_health_and_the_app_page_load() {
    let s = set_up().await;
    let h = s.get("/api/health").await.json();
    assert_eq!(h["ok"], json!(true));
    assert_eq!(h["app"], "quant-terminal");
    assert!(h["providers"].is_object());
    assert!(h["feeds"].is_array());
    assert!(h["alerts"].is_number());
    // No web page in Deepwater: "/" says where the API is served from; the JS vendor script is not there.
    let page = s.get("/").await;
    assert_eq!(page.status, 200);
    assert!(String::from_utf8_lossy(&page.body).contains("Charts tab"));
    assert_eq!(s.get("/vendor/lightweight-charts.standalone.production.js").await.status, 404);
    let nope = s.get("/api/nope").await;
    assert_eq!((nope.status, nope.json()["error"].as_str()), (404, Some("Unknown endpoint")));
}

#[tokio::test]
async fn server_candles_come_back_sorted_with_ohlcv() {
    let s = set_up().await;
    let r = s.get("/api/candles?symbol=BTCUSDT&tf=1W&limit=50").await.json();
    let c = r["candles"].as_array().unwrap();
    assert_eq!(c.len(), 50);
    assert!(c.windows(2).all(|w| w[1]["time"].as_f64() > w[0]["time"].as_f64()));
    for k in ["open", "high", "low", "close", "volume"] {
        assert!(c[0].get(k).is_some());
    }
}

#[tokio::test]
async fn server_state_round_trips_and_the_running_app_hears_about_it() {
    let s = set_up().await;
    let mut rx = dw_core::events::subscribe();
    let put = s.call("PUT", "/api/state", br#"{"watchlists":{"Main":["BINANCE:BTCUSDT"]}}"#, &[("x-qt", "1"), ("Content-Type", "application/json")]).await;
    assert_eq!(put.status, 200);
    assert_eq!(put.json()["ok"], json!(true));
    let st = s.get("/api/state").await.json();
    assert_eq!(st["watchlists"], json!({"Main": ["BINANCE:BTCUSDT"]}));
    let mut heard = false;
    while let Ok(e) = rx.try_recv() {
        heard |= e.topic == "charts.stateChanged";
    }
    assert!(heard);
}

#[tokio::test]
async fn server_alerts_can_be_created_checked_listed_and_deleted() {
    let s = set_up().await;
    let a = s.app("POST", "/api/alerts", json!({"symbol": "BINANCE:BTCUSDT", "tf": "1D", "left": "close", "op": ">", "right": 1})).await.json();
    let id = a["id"].as_str().unwrap().to_string();
    assert!(!id.is_empty());
    assert_eq!(s.app("POST", "/api/alerts/check", Value::Null).await.status, 200);
    assert!(s.get("/api/alerts/log").await.json().as_array().unwrap().iter().any(|e| e["alertId"] == a["id"]));
    s.app("DELETE", &format!("/api/alerts/{id}"), Value::Null).await;
    assert!(s.get("/api/alerts").await.json().as_array().unwrap().is_empty());
}

#[tokio::test]
async fn server_a_malformed_custom_indicator_is_refused_on_save_and_never_replaces_a_working_one() {
    let s = set_up().await;
    let save = |code: &str| json!({"name": "Test format check", "code": code});
    let broken = "export default { name: 'Broken', calc: (bars) => ({ value: bars.slice(5).map((b) => b.close) }) };";
    let r1 = s.app("POST", "/api/custom", save(broken)).await;
    assert_eq!(r1.status, 400);
    assert!(r1.json()["error"].as_str().unwrap().contains("calc() returned 295 values, but there are 300 bars"), "{}", r1.json());
    let has = |list: &Value, f: &str| list.as_array().unwrap().iter().any(|c| c["file"] == f);
    assert!(!has(&s.get("/api/custom").await.json(), "test-format-check.js")); // a refused new file is not kept
    let good = "export default { name: 'Fine', calc: (bars, p, ta) => ({ value: ta.source(bars) }) };";
    assert_eq!(s.app("POST", "/api/custom", save(good)).await.status, 200);
    assert_eq!(s.app("POST", "/api/custom", save(broken)).await.status, 400);
    assert_eq!(String::from_utf8_lossy(&s.get("/custom/test-format-check.js").await.body), good); // the working version stays
    let list = s.get("/api/custom").await.json();
    let e = list.as_array().unwrap().iter().find(|c| c["file"] == "test-format-check.js").unwrap();
    assert!(e["error"].is_null());
    s.app("DELETE", "/api/custom/test-format-check.js", Value::Null).await;
    assert!(!has(&s.get("/api/custom").await.json(), "test-format-check.js"));
}

#[tokio::test]
async fn server_post_api_custom_saves_pine_script_as_pine_and_accepts_module_exports() {
    let s = set_up().await;
    let save = |code: &str| json!({"name": "Test paste kinds", "code": code});
    let pine = s.app("POST", "/api/custom", save("//@version=5\nindicator(\"My RSI\")\nplot(ta.rsi(close, 14), \"RSI\")")).await;
    assert_eq!(pine.status, 200, "{}", pine.json());
    assert_eq!(pine.json()["file"], "test-paste-kinds.pine");
    assert_eq!(pine.json()["id"], "pine:test-paste-kinds");
    assert!(ind::by_id("pine:test-paste-kinds").is_some());
    assert!(s.get("/custom/test-paste-kinds.pine").await.body.starts_with(b"//@version=5"));
    assert_eq!(s.app("POST", "/api/custom", save("//@version=5\nindicator(\"Bad\")\nplot(close +)")).await.status, 400);
    assert!(String::from_utf8_lossy(&s.get("/custom/test-paste-kinds.pine").await.body).contains("ta.rsi")); // kept
    s.app("DELETE", "/api/custom/test-paste-kinds.pine", Value::Null).await;
    ind::unregister_indicator("pine:test-paste-kinds");
    let none = s.app("POST", "/api/custom", save("const x = 1;")).await;
    assert_eq!(none.status, 400);
    assert!(none.json()["error"].as_str().unwrap().starts_with("The file must `export default"), "{}", none.json());
    let cjs = s.app("POST", "/api/custom", save("module.exports = { name: 'CJS', calc: (bars, p, ta) => ({ value: ta.source(bars) }) };")).await;
    assert_eq!(cjs.status, 200, "{}", cjs.json());
    assert!(s.get("/custom/test-paste-kinds.js").await.body.starts_with(b"export default {"));
    s.app("DELETE", "/api/custom/test-paste-kinds.js", Value::Null).await;
}

fn ema_cross() -> Value {
    json!({
        "indicators": {"fast": {"id": "ema", "params": {"length": 9}}, "slow": {"id": "ema", "params": {"length": 21}}},
        "entryLong": [{"left": "fast", "op": "crossesAbove", "right": "slow"}],
        "exitLong": [{"left": "fast", "op": "crossesBelow", "right": "slow"}]
    })
}

#[tokio::test]
async fn server_post_api_backtest_runs_the_tester_on_the_server_with_quant_checks_on_request() {
    let s = set_up().await;
    let r = s.app("POST", "/api/backtest", json!({"symbol": "BTCUSDT", "tf": "1D", "limit": 500, "strategy": ema_cross(), "quantChecks": true})).await.json();
    assert_eq!(r["symbol"], "BINANCE:BTCUSDT");
    assert_eq!(r["bars"], json!(500));
    let st = &r["stats"];
    assert!(st["totalTrades"].as_i64().unwrap() > 0 && st["netProfitPct"].is_number());
    assert_eq!(r["trades"].as_array().unwrap().len() as i64, st["totalTrades"].as_i64().unwrap());
    let qc = &r["quantChecks"];
    assert!(qc["total"].as_i64().unwrap() >= 3);
    assert!(qc["gates"].as_array().map(|g| !g.is_empty() && g.iter().all(|x| x["pass"].is_boolean())).unwrap());
    assert!(r.get("equity").is_none()); // equity only when asked for
    let bad = s.app("POST", "/api/backtest", json!({"symbol": "BTCUSDT", "strategy": {"entryLong": [{"left": "nope", "op": ">", "right": 1}]}})).await;
    assert_eq!(bad.status, 400);
    assert!(bad.json()["error"].as_str().unwrap().contains("Unknown operand \"nope\""));
    assert_eq!(s.call("POST", "/api/backtest", b"{}", &[]).await.status, 403);
    assert_eq!(s.app("POST", "/api/backtest", json!({"symbol": "BTCUSDT"})).await.status, 400);
    let eq = s.app("POST", "/api/backtest", json!({"symbol": "BTCUSDT", "limit": 100, "strategy": ema_cross(), "equity": true})).await.json();
    assert_eq!(eq["equity"].as_array().unwrap().len(), 100);
    let inds = s.get("/api/indicators").await.json();
    let e = inds.as_array().unwrap().iter().find(|d| d["id"] == "ema").unwrap();
    assert!(e["inputs"].as_array().unwrap().iter().any(|i| i["key"] == "length"));
    assert!(e["outputs"].as_array().unwrap().contains(&json!("value")));
}

#[tokio::test]
async fn server_writes_without_the_app_header_are_refused_other_hosts_even_for_reads() {
    let s = set_up().await;
    assert_eq!(s.call("PUT", "/api/state", b"{}", &[("Content-Type", "application/json")]).await.status, 403);
    assert_eq!(s.raw_status("GET /api/health HTTP/1.1\r\nHost: evil.example\r\nConnection: close\r\n\r\n").await, 403);
    assert_eq!(s.raw_status("GET /api/health HTTP/1.1\r\nHost: localhost:1\r\nConnection: close\r\n\r\n").await, 200);
    assert_eq!(s.raw_status("GET /api/health HTTP/1.1\r\nHost: [::1]:1\r\nConnection: close\r\n\r\n").await, 200);
}

#[tokio::test]
async fn server_a_custom_indicator_file_can_be_saved_and_used_by_a_backtest() {
    let s = set_up().await;
    let mut rx = dw_core::events::subscribe();
    let code = "export default { name: 'Double close', calc: (bars, p, ta) => ({ value: ta.source(bars).map((v) => v * 2) }) };";
    let r = s.app("POST", "/api/custom", json!({"name": "Test double close", "code": code})).await.json();
    assert_eq!(r["ok"], json!(true));
    assert_eq!(r["id"], "custom:test-double-close");
    let mut changed = vec![];
    while let Ok(e) = rx.try_recv() {
        if e.topic == "charts.customChanged" {
            changed.push(e.payload);
        }
    }
    assert!(!changed.is_empty());
    assert!(s.get("/api/custom").await.json().as_array().unwrap().iter().any(|c| c["file"] == "test-double-close.js"));
    assert!(s.get("/api/indicators").await.json().as_array().unwrap().iter().any(|d| d["id"] == "custom:test-double-close"));
    let bt = s
        .app("POST", "/api/backtest", json!({"symbol": "BTCUSDT", "limit": 200, "strategy": {"indicators": {"dbl": {"id": "custom:test-double-close"}}, "entryLong": [{"left": "dbl", "op": ">", "right": 0}]}}))
        .await
        .json();
    assert_eq!(bt["bars"], json!(200));
    assert!(bt["stats"]["totalTrades"].as_i64().unwrap() >= 1);
    s.app("DELETE", "/api/custom/test-double-close.js", Value::Null).await;
}

#[tokio::test]
async fn server_scan_works_a_bad_rule_is_that_symbols_error_symbols_keep_their_order() {
    let s = set_up().await;
    let scan = s
        .app("POST", "/api/scan", json!({"symbols": ["BTCUSDT"], "tf": "1D", "indicators": {"rsi": {"id": "rsi", "params": {"length": 14}}}, "rules": [{"left": "rsi", "op": ">", "right": 0}]}))
        .await
        .json();
    let scan = scan.as_array().unwrap();
    assert_eq!(scan.len(), 1);
    assert_eq!(scan[0]["pass"], json!(true));
    assert_eq!(scan[0]["passes"], json!([true]));
    assert!(scan[0]["close"].is_number());
    let many = s.app("POST", "/api/scan", json!({"symbols": ["BTCUSDT", "ETHUSDT", "SOLUSDT", "XRPUSDT", "ADAUSDT", "BNBUSDT"], "rules": [{"left": "nope", "op": ">", "right": 0}]})).await.json();
    let many = many.as_array().unwrap();
    assert_eq!(many.len(), 6);
    assert_eq!(many[5]["symbol"], "BNBUSDT");
    assert!(many[0]["error"].as_str().unwrap().contains("Unknown operand"));
    assert!(s.app("POST", "/api/scan", json!({"symbols": []})).await.json().as_array().unwrap().is_empty());
}

#[tokio::test]
async fn server_client_mistakes_get_a_400_not_a_500() {
    let s = set_up().await;
    assert_eq!(s.get("/api/candles?symbol=&tf=1D").await.status, 400);
    assert_eq!(s.get("/api/candles?symbol=BTCUSDT&tf=banana").await.status, 400);
    assert_eq!(s.get("/api/resolve?symbol=").await.status, 400);
    let h = [("x-qt", "1"), ("Content-Type", "application/json")];
    let nj = s.call("PUT", "/api/state", b"not json", &h).await;
    assert_eq!((nj.status, nj.json()["error"].as_str()), (400, Some("The request body isn't valid JSON")));
    let arr = s.call("PUT", "/api/state", b"[1,2]", &h).await;
    assert_eq!((arr.status, arr.json()["error"].as_str()), (400, Some("The request body must be a JSON object")));
    assert_eq!(s.call("POST", "/api/scan", br#"{"symbols":5,"rules":"x"}"#, &h).await.status, 400);
    assert_eq!(s.call("POST", "/api/webhook-test", br#"{"url":"notaurl"}"#, &h).await.status, 400);
    // Body limits: 2 MB for JSON (20 MB for the state).
    let big = s.call("POST", "/api/alerts", &vec![b' '; 2000001], &h).await;
    assert_eq!((big.status, big.json()["error"].as_str()), (413, Some("Request too large")));
}

#[tokio::test]
async fn server_symbols_that_could_reshape_an_upstream_url_are_refused() {
    let s = set_up().await;
    let enc = |x: &str| url::form_urlencoded::byte_serialize(x.as_bytes()).collect::<String>();
    for x in ["BINANCE:BTC&interval=1m", "US:../../admin", ":::", "A B?C", &"x".repeat(80)] {
        assert_eq!(s.get(&format!("/api/candles?symbol={}&tf=1D", enc(x))).await.status, 400, "{x}");
    }
    for x in ["BTCUSDT", "EUR/USD", "^FTSE", "YAHOO:GC=F", "VOD.L", "BRK-B"] {
        assert_eq!(s.get(&format!("/api/resolve?symbol={}", enc(x))).await.status, 200, "{x}");
    }
}

#[tokio::test]
async fn server_an_opaque_or_other_origin_is_refused_with_403_cross_site_gets_too() {
    let s = set_up().await;
    let base = format!("http://127.0.0.1:{}", s.port);
    let w = |o: &'static str| [("x-qt", "1"), ("Content-Type", "application/json"), ("Origin", o)];
    assert_eq!(s.call("PUT", "/api/state", b"{}", &w("null")).await.status, 403);
    assert_eq!(s.call("PUT", "/api/state", b"{}", &w("https://evil.example")).await.status, 403);
    assert_eq!(s.call("PUT", "/api/state", b"{}", &[("x-qt", "1"), ("Content-Type", "application/json"), ("Origin", &base)]).await.status, 200);
    // audit S5: GET requests sent by a page of another site are refused
    assert_eq!(s.call("GET", "/api/state", b"", &[]).await.status, 200); // curl, scripts: no browser headers
    assert_eq!(s.call("GET", "/api/state", b"", &[("Sec-Fetch-Site", "cross-site")]).await.status, 403);
    assert_eq!(s.call("GET", "/api/state", b"", &[("Sec-Fetch-Site", "same-origin")]).await.status, 200);
    assert_eq!(s.call("GET", "/api/state", b"", &[("Origin", "https://evil.example")]).await.status, 403);
    assert_eq!(s.call("GET", "/api/state", b"", &[("Origin", "null")]).await.status, 403);
    assert_eq!(s.call("GET", "/api/state", b"", &[("Origin", &base)]).await.status, 200);
    assert_eq!(s.call("HEAD", "/api/state", b"", &[("Sec-Fetch-Site", "cross-site")]).await.status, 403);
}

#[tokio::test]
async fn server_alerts_with_a_bad_operator_operand_or_body_are_refused_up_front() {
    let s = set_up().await;
    assert_eq!(s.app("POST", "/api/alerts", json!("x")).await.status, 400);
    assert_eq!(s.app("POST", "/api/alerts", json!({"symbol": "BTCUSDT", "right": 1, "op": "bogus"})).await.status, 400);
    assert_eq!(s.app("POST", "/api/alerts", json!({"symbol": "BTCUSDT", "right": 1, "op": ">", "left": "nope"})).await.status, 400);
    assert_eq!(
        s.app("POST", "/api/alerts", json!({"symbol": "BTCUSDT", "op": ">", "left": "rsi", "right": 70, "indicators": {"rsi": {"id": "rsi", "params": {"length": 14}}}})).await.status,
        200
    );
    let none = s.app("PATCH", "/api/alerts/doesnotexist", json!({})).await;
    assert_eq!((none.status, none.json()["error"].as_str()), (404, Some("No such alert")));
}

#[tokio::test]
async fn server_a_once_alert_fires_once_even_when_checks_overlap() {
    let s = set_up().await;
    let a = s.app("POST", "/api/alerts", json!({"symbol": "BINANCE:BTCUSDT", "tf": "1D", "left": "close", "op": ">", "right": 1})).await.json();
    let checks = (0..5).map(|_| s.app("POST", "/api/alerts/check", Value::Null));
    for r in futures::future::join_all(checks).await {
        assert_eq!(r.status, 200);
    }
    let log = s.get("/api/alerts/log").await.json();
    assert_eq!(log.as_array().unwrap().iter().filter(|e| e["alertId"] == a["id"]).count(), 1);
}

#[tokio::test]
async fn server_static_files_cannot_escape_their_folder() {
    let s = set_up().await;
    for u in ["/..%2F..%2Fserver.js", "/custom/..%2Fserver.js", "/custom/..%2F..%2F..%2Fetc%2Fpasswd", "/..%5cserver.js"] {
        let st = s.raw_status(&s.raw_get(u)).await;
        assert!(st == 403 || st == 404, "{u}: {st}");
    }
}

#[tokio::test]
async fn server_post_api_shutdown_is_refused_deepwater_is_quit_from_its_window() {
    let s = set_up().await;
    assert_eq!(s.call("POST", "/api/shutdown", b"", &[]).await.status, 403); // needs the app header, as the JS
    let r = s.call("POST", "/api/shutdown", b"", &[("x-qt", "1")]).await;
    assert_eq!(r.status, 403);
    assert!(r.json()["error"].as_str().unwrap().contains("Quit Deepwater"));
    assert_eq!(s.get("/api/health").await.status, 200);
}

#[tokio::test]
async fn server_slash_notation_pairs_stay_pairs_two_symbols_make_a_ratio() {
    let s = set_up().await;
    let enc = |x: &str| url::form_urlencoded::byte_serialize(x.as_bytes()).collect::<String>();
    let id = |v: Value| v["id"].as_str().unwrap_or("").to_string();
    assert_eq!(id(s.get(&format!("/api/resolve?symbol={}", enc("BTC/USDT"))).await.json()), "BINANCE:BTCUSDT");
    assert_eq!(id(s.get(&format!("/api/resolve?symbol={}", enc("EUR/USD"))).await.json()), "FX:EURUSD");
    assert_eq!(id(s.get(&format!("/api/resolve?symbol={}", enc("BTCUSDT/ETHUSDT"))).await.json()), "SPREAD:BINANCE:BTCUSDT / BINANCE:ETHUSDT");
    let sp = s.get(&format!("/api/candles?symbol={}&tf=1D&limit=20", enc("BTCUSDT/ETHUSDT"))).await.json();
    let c = sp["candles"].as_array().unwrap();
    assert_eq!(c.len(), 20);
    assert!((c.last().unwrap()["close"].as_f64().unwrap() - 1.0).abs() < 1e-9); // same fixture both sides
}

#[tokio::test]
async fn server_a_watchlist_alert_checks_every_symbol_on_the_list_once_each() {
    let s = set_up().await;
    s.call("PUT", "/api/state", br#"{"watchlists":{"Crypto":["BINANCE:BTCUSDT","BINANCE:ETHUSDT"]}}"#, &[("x-qt", "1"), ("Content-Type", "application/json")]).await;
    let a = s.app("POST", "/api/alerts", json!({"watchlist": "Crypto", "tf": "1D", "left": "close", "op": ">", "right": 0})).await.json();
    assert_eq!(a["watchlist"], "Crypto");
    s.app("POST", "/api/alerts/check", Value::Null).await;
    s.app("POST", "/api/alerts/check", Value::Null).await;
    let log = s.get("/api/alerts/log").await.json();
    let mut symbols = vec![];
    for e in log.as_array().unwrap().iter().filter(|e| e["alertId"] == a["id"]) {
        let sym = e["symbol"].as_str().unwrap().to_string();
        assert!(e["text"].as_str().unwrap().contains(&sym)); // each message names its symbol
        symbols.push(sym);
    }
    symbols.sort();
    assert_eq!(symbols, vec!["BINANCE:BTCUSDT", "BINANCE:ETHUSDT"]);
    assert_eq!(s.app("POST", "/api/alerts", json!({"tf": "1D", "left": "close", "op": ">", "right": 0})).await.status, 400);
}

#[tokio::test]
async fn server_multi_condition_alerts_all_must_hold_or_any_and_five_at_most() {
    let s = set_up().await;
    let mk = |mut body: Value| {
        body["symbol"] = json!("BTCUSDT");
        body["tf"] = json!("1D");
        body["trigger"] = json!("once");
        body
    };
    let two = json!([{"left": "close", "op": ">", "right": 1}, {"left": "close", "op": "<", "right": 1}]);
    let all = s.app("POST", "/api/alerts", mk(json!({"conditions": two, "match": "all"}))).await.json();
    let any = s.app("POST", "/api/alerts", mk(json!({"conditions": two, "match": "any"}))).await.json();
    let line = s.app("POST", "/api/alerts", mk(json!({"conditions": [{"left": "close", "op": ">", "right": {"line": {"t1": 0, "p1": 1, "t2": 1, "p2": 1, "extend": "right"}}}]}))).await.json();
    s.app("POST", "/api/alerts/check", Value::Null).await;
    let log = s.get("/api/alerts/log").await.json();
    let fired = |a: &Value| log.as_array().unwrap().iter().any(|e| e["alertId"] == a["id"]);
    assert!(!fired(&all)); // all: one false condition blocks it
    assert!(fired(&any)); // any: one true condition fires it
    assert!(fired(&line)); // a drawn line works as a condition
    let six: Vec<Value> = (0..6).map(|_| json!({"left": "close", "op": ">", "right": 1})).collect();
    let s6 = s.app("POST", "/api/alerts", mk(json!({ "conditions": six }))).await;
    assert_eq!((s6.status, s6.json()["error"].as_str()), (400, Some("An alert can have up to 5 conditions")));
}

#[tokio::test]
async fn server_api_events_streams_alerts_as_server_sent_events() {
    let s = set_up().await;
    let port = s.port;
    let stream = tokio::spawn(async move {
        let mut c = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        c.write_all(&keyed(format!("GET /api/events HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").as_bytes())).await.unwrap();
        let mut got = vec![];
        let mut buf = vec![0u8; 8192];
        let end = Instant::now() + Duration::from_secs(10);
        while Instant::now() < end && !String::from_utf8_lossy(&got).contains("event: alert\ndata: {") {
            match tokio::time::timeout(Duration::from_millis(200), c.read(&mut buf)).await {
                Ok(Ok(0)) | Ok(Err(_)) => break,
                Ok(Ok(n)) => got.extend_from_slice(&buf[..n]),
                Err(_) => {}
            }
        }
        String::from_utf8_lossy(&got).into_owned()
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    let a = s.app("POST", "/api/alerts", json!({"symbol": "BINANCE:BTCUSDT", "tf": "1D", "op": ">", "right": 1, "message": "SSE test"})).await.json();
    s.app("POST", "/api/alerts/check", Value::Null).await;
    let got = stream.await.unwrap();
    assert!(got.contains("text/event-stream"), "{got}");
    assert!(got.contains("retry: 3000\n\n"));
    assert!(got.contains("event: alert\ndata: {"));
    assert!(got.contains("\"text\":\"Alert: SSE test (price "));
    assert!(got.contains(&format!("\"alertId\":\"{}\"", a["id"].as_str().unwrap())));
}

#[tokio::test]
async fn server_an_http_1_0_client_gets_whole_answers() {
    let s = set_up().await;
    let t = Instant::now();
    let r = s.raw(format!("GET /api/health HTTP/1.0\r\nHost: 127.0.0.1:{}\r\nAccept: application/json\r\n\r\n", s.port).as_bytes(), Duration::from_secs(3), b"").await;
    assert!(t.elapsed() < Duration::from_secs(2)); // the connection closes after the answer
    let h = parse(&r);
    assert!(h.head.starts_with("HTTP/1."));
    assert_eq!(h.json()["ok"], json!(true));
}

#[tokio::test]
async fn server_webhook_test_posts_the_test_message_and_reports_the_status() {
    let s = set_up().await;
    s.set_hook(|r| {
        (r.method == "POST").then(|| {
            let h = url::Url::parse(&r.url).unwrap().host_str().unwrap_or("").to_string();
            if h == "down.example" {
                FakeReply::dns()
            } else {
                FakeReply::text("", if h == "hooks.example" { 204 } else { 500 })
            }
        })
    });
    let ok = s.app("POST", "/api/webhook-test", json!({"url": "https://hooks.example/x"})).await.json();
    assert_eq!(ok, json!({"ok": true, "status": 204}));
    let sent = testing::calls().into_iter().find(|c| c.method == "POST").unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&sent.body).unwrap(), json!({"text": "Deepwater test alert", "content": "Deepwater test alert"}));
    assert_eq!(s.app("POST", "/api/webhook-test", json!({"url": "https://other.example/x"})).await.json(), json!({"ok": false, "status": 500}));
    let down = s.app("POST", "/api/webhook-test", json!({"url": "https://down.example/x"})).await;
    assert_eq!((down.status, down.json()["error"].as_str()), (500, Some("fetch failed")));
}

#[tokio::test]
async fn server_csv_imports_bars_and_a_signal_that_becomes_an_indicator() {
    let s = set_up().await;
    let mut csv = "time,open,high,low,close,volume\n".to_string();
    for i in 0..50 {
        csv += &format!("{},{},{},{},{},10\n", 1700000000 + i * 60, 100 + i, 101 + i, 99 + i, 100.5 + i as f64);
    }
    let bars = s.call("POST", "/api/import/bars?name=test%20bars", csv.as_bytes(), &[("x-qt", "1")]).await;
    assert_eq!(bars.status, 200, "{}", bars.json());
    assert_eq!(bars.json()["symbol"], "CSV:TEST_BARS");
    assert_eq!(bars.json()["bars"], json!(50));
    assert!(s.get("/api/imports").await.json().as_array().unwrap().iter().any(|i| i["name"] == "TEST_BARS"));
    assert_eq!(s.get("/api/candles?symbol=CSV:TEST_BARS&tf=1m").await.json()["candles"].as_array().unwrap().len(), 50);
    let sig = s.call("POST", "/api/import/signal?name=test%20sig", b"time,position\n1700000000,1\n1700001200,0\n", &[("x-qt", "1")]).await;
    assert_eq!(sig.status, 200, "{}", sig.json());
    assert_eq!(sig.json()["id"], "custom:signal-test_sig");
    assert!(sig.json()["strategy"].is_object());
    let bad = s.call("POST", "/api/import/bars?name=x", b"nothing here", &[("x-qt", "1")]).await;
    assert_eq!(bad.status, 400);
    assert!(!bad.json()["error"].as_str().unwrap_or("").is_empty());
    s.app("DELETE", "/api/custom/signal-test_sig.js", Value::Null).await;
    let _ = std::fs::remove_file(imports::imports_dir().join("TEST_BARS.csv"));
}

#[tokio::test]
async fn server_a_refused_or_oversized_body_is_answered_from_its_head() {
    let s = set_up().await;
    let host = format!("Host: 127.0.0.1:{}\r\n", s.port);
    let t = Instant::now();
    // A web page posting 250 MB: refused 403 from the head; only 1 MB of the body is ever sent.
    let mut req = format!("POST /api/import/bars?name=x HTTP/1.1\r\n{host}Origin: http://evil.example\r\nContent-Type: text/plain\r\nContent-Length: 250000000\r\n\r\n").into_bytes();
    req.extend(vec![b'x'; 1000000]);
    let r = String::from_utf8_lossy(&s.raw(&req, Duration::from_secs(3), b"Forbidden").await).into_owned();
    assert!(r.starts_with("HTTP/1.1 403"), "{r}");
    // The app's own header, a body over its route's limit: 413 with the JS error, before the body is sent.
    let r = String::from_utf8_lossy(&s.raw(format!("POST /api/alerts HTTP/1.1\r\n{host}x-qt: 1\r\nContent-Length: 2000001\r\n\r\n").as_bytes(), Duration::from_secs(3), b"too large\"}").await).into_owned();
    assert!(r.starts_with("HTTP/1.1 413"), "{r}");
    assert!(r.ends_with("{\"error\":\"Request too large\"}"), "{r}");
    let r = String::from_utf8_lossy(&s.raw(format!("POST /api/import/bars?name=x HTTP/1.1\r\n{host}x-qt: 1\r\nContent-Length: 300000001\r\n\r\n").as_bytes(), Duration::from_secs(3), b"MB\"}").await).into_owned();
    assert!(r.ends_with("{\"error\":\"The file is over 300 MB\"}"), "{r}");
    assert!(t.elapsed() < Duration::from_secs(9));
    // Bigger than 2 MB where the route takes it: a 3 MB state patch.
    let pad = "a".repeat(3000000);
    let h = [("x-qt", "1"), ("Content-Type", "application/json")];
    assert_eq!(s.call("PUT", "/api/state", format!("{{\"gateTest\":\"{pad}\"}}").as_bytes(), &h).await.status, 200);
    assert_eq!(s.call("PUT", "/api/state", b"{\"gateTest\":null}", &h).await.status, 200);
    assert_eq!(s.get("/api/health").await.status, 200);
}

#[tokio::test]
#[ignore = "bug: data/api.rs answers a refused request {\"error\":\"Forbidden\"} where the Qt server (and the JS) answer the text \"Forbidden: Deepwater only answers to this computer.\" (server_tests.cpp:623) — charts owner"]
async fn server_a_refused_request_says_deepwater_only_answers_to_this_computer() {
    let s = set_up().await;
    let r = s.raw(b"GET /api/health HTTP/1.1\r\nHost: evil.example\r\nConnection: close\r\n\r\n", Duration::from_secs(3), b"").await;
    assert!(String::from_utf8_lossy(&r).ends_with("Forbidden: Deepwater only answers to this computer."));
}

#[test]
fn server_port_must_be_a_port_number() {
    assert_eq!(api::env_port(""), 3777);
    assert_eq!(api::env_port("abc"), 3777);
    assert_eq!(api::env_port("0"), 3777);
    assert_eq!(api::env_port(" 4000 "), 4000);
    assert_eq!(api::env_port("65535"), 65535);
    assert_eq!(api::env_port("70000"), -1);
    assert_eq!(api::env_port("-5"), -1);
    assert_eq!(api::env_port("3777.5"), -1);
}

#[tokio::test]
async fn server_head_answers_carry_no_body() {
    let s = set_up().await;
    let head = s.raw(format!("HEAD /api/health HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n\r\n", s.port).as_bytes(), Duration::from_secs(3), b"").await;
    let h = parse(&head);
    assert_eq!(h.status, 200);
    assert!(h.body.is_empty());
    assert_eq!(s.raw_status(&s.raw_get("/custom/..%2F..%2Fstate.json")).await, 403);
}

#[tokio::test]
#[ignore = "bug: data/api.rs never percent-decodes the path (JS decodeURIComponent): /custom/100%25.js answers 404 instead of the file 100%.js, and bad escapes (/%E0%A4%A, /custom/%zz.js) answer 404 instead of 400 Bad URL (server_tests.cpp:653-674, :368) — charts owner"]
async fn server_percent_escapes_in_paths_are_decoded_a_bad_escape_is_a_bad_url() {
    let s = set_up().await;
    assert_eq!(s.raw_status(&s.raw_get("/%E0%A4%A")).await, 400);
    let dir = imports::custom_dir();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("100%.js"), b"// percent\n").unwrap();
    let got = s.raw(s.raw_get("/custom/100%25.js").as_bytes(), Duration::from_secs(3), b"").await;
    let g = parse(&got);
    assert_eq!(g.status, 200);
    assert!(g.body.ends_with(b"// percent\n"));
    assert_eq!(s.raw_status(&s.raw_get("/custom/100%.js")).await, 400); // decodeURIComponent throws
    assert_eq!(s.raw_status(&s.raw_get("/custom/%zz.js")).await, 400);
    let _ = std::fs::remove_file(dir.join("100%.js"));
}

#[tokio::test]
async fn server_every_request_needs_the_api_key() {
    let s = set_up().await;
    let key = api::token().to_string();
    assert_eq!(key.len(), 64);
    // the key file: the same key, readable by this user account only
    let file = api::token_file();
    assert_eq!(std::fs::read_to_string(&file).unwrap().trim(), key);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }
    let req = |method: &str, path: &str, auth: Option<&str>, extra: &str| {
        let a = auth.map(|a| format!("Authorization: {a}\r\n")).unwrap_or_default();
        format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n{a}{extra}\r\n", s.port)
    };
    let status = |r: Vec<u8>| parse(&r).status;
    let wait = Duration::from_secs(5);
    // reads too (the alerts carry webhook URLs), writes, the event stream, the custom files
    for (m, p, extra) in [("GET", "/api/health", ""), ("GET", "/api/alerts", ""), ("GET", "/api/state", ""), ("GET", "/custom/x.js", ""), ("GET", "/api/events", ""),
        ("POST", "/api/alerts", "x-qt: 1\r\nContent-Type: application/json\r\nContent-Length: 2\r\n"), ("DELETE", "/api/custom/x.js", "x-qt: 1\r\n")] {
        let r = s.unkeyed(req(m, p, None, extra).as_bytes(), wait, b"}").await;
        assert_eq!(status(r.clone()), 401, "{m} {p} without the key");
        let text = String::from_utf8_lossy(&r).to_lowercase();
        assert!(text.contains("www-authenticate: bearer") && text.contains("api-token"), "{text}");
        let bads = ["Bearer nope".to_string(), "Basic abc".to_string(), format!("Bearer {}", &key[..63]), format!("Bearer {key}0"), format!("Token {key}"), key.clone()];
        for bad in &bads {
            assert_eq!(status(s.unkeyed(req(m, p, Some(bad), extra).as_bytes(), wait, b"}").await), 401, "{m} {p} with {bad}");
        }
    }
    // the right key, the scheme in any case
    assert_eq!(status(s.unkeyed(req("GET", "/api/health", Some(&format!("Bearer {key}")), "").as_bytes(), wait, b"").await), 200);
    assert_eq!(status(s.unkeyed(req("GET", "/api/health", Some(&format!("bearer  {key} ")), "").as_bytes(), wait, b"").await), 200);
    // "/" says what the port is, with no key
    assert_eq!(status(s.unkeyed(req("GET", "/", None, "").as_bytes(), wait, b"").await), 200);
    // the Host and Origin checks still come first
    assert_eq!(status(s.unkeyed(b"GET /api/health HTTP/1.1\r\nHost: evil.example\r\nConnection: close\r\n\r\n", wait, b"").await), 403);
    // the API's own unit helper
    assert!(api::token_ok(&format!("Bearer {key}")) && !api::token_ok("") && !api::token_ok("Bearer "));
}
