//! Ports of tests/charts/data/providers_tests.cpp, feeds_tests.cpp, alerts_tests.cpp and netfix_tests.cpp (C2) with
//! the fake network of dw_core::net::testing (the Qt FakeNet.h): provider fallback chains, blocked and dropped hosts,
//! your own keys (feeds.json), alert evaluation and webhooks. Nothing leaves the machine; the profile is a temporary
//! one (dw-core's test guard). The Qt OFFLINE fixture mode has no Rust counterpart: the fixture bars are served as
//! Binance klines by the fake exchange instead.
mod common;
use common::*;
use dw_charts::core::{Bar, Bars};
use dw_charts::data::fetch::{self, parse_iso_ms, slice_last, GetOpts};
use dw_charts::data::{alerts, feeds, providers, store};
use dw_core::net::testing::{self, FakeReply, Guard};
use dw_core::net::Request;
use parking_lot::Mutex;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

fn btc_bars() -> &'static Bars {
    static B: OnceLock<Bars> = OnceLock::new();
    B.get_or_init(btc)
}
fn query(r: &Request, k: &str) -> String {
    url::Url::parse(&r.url).ok().and_then(|u| u.query_pairs().find(|(a, _)| a == k).map(|(_, v)| v.into_owned())).unwrap_or_default()
}
fn host(r: &Request) -> String {
    url::Url::parse(&r.url).ok().and_then(|u| u.host_str().map(|h| h.to_string())).unwrap_or_default()
}
fn path(r: &Request) -> String {
    url::Url::parse(&r.url).map(|u| u.path().to_string()).unwrap_or_default()
}
fn kline(b: &Bar) -> Value {
    json!([b.time * 1000, b.open.to_string(), b.high.to_string(), b.low.to_string(), b.close.to_string(), b.volume.to_string()])
}

/// host → "drop" | "dns" | status; "*" = every host. `extra` answers first when it returns Some.
#[derive(Default)]
struct Net {
    mode: HashMap<String, Value>,
    extra: Option<Box<dyn Fn(&Request) -> Option<FakeReply> + Send + Sync>>,
    /// the fixture bars as Binance klines and exchange info (the Qt OFFLINE fixture mode)
    binance_fixture: bool,
}
type Shared = Arc<Mutex<Net>>;

fn handler(n: &Shared, r: &Request) -> FakeReply {
    let net = n.lock();
    if let Some(x) = net.extra.as_ref().and_then(|f| f(r)) {
        return x;
    }
    let h = host(r);
    let m = net.mode.get(&h).or_else(|| net.mode.get("*")).cloned();
    match m {
        Some(Value::String(s)) if s == "drop" => return FakeReply::drop(),
        Some(Value::String(s)) if s == "dns" => return FakeReply::dns(),
        Some(Value::Number(n)) => return FakeReply::text("blocked", n.as_u64().unwrap_or(500) as u16),
        _ => {}
    }
    if h == "api.exchange.coinbase.com" {
        let end = parse_iso_ms(&query(r, "end")) / 1000.0;
        let rows: Bars = btc_bars().iter().filter(|b| (b.time as f64) < end).cloned().collect();
        let rows = slice_last(&rows, 300);
        return FakeReply::json(Value::Array(rows.iter().rev().map(|b| json!([b.time, b.low, b.high, b.open, b.close, b.volume])).collect()));
    }
    if net.binance_fixture && h.contains("binance") {
        let p = path(r);
        if p.ends_with("/ping") {
            return FakeReply::json(json!({}));
        }
        if p.ends_with("/exchangeInfo") {
            return FakeReply::json(json!({"symbols": [
                {"symbol": "BTCUSDT", "status": "TRADING", "baseAsset": "BTC", "quoteAsset": "USDT"},
                {"symbol": "ETHUSDT", "status": "TRADING", "baseAsset": "ETH", "quoteAsset": "USDT"},
                {"symbol": "SOLUSDT", "status": "TRADING", "baseAsset": "SOL", "quoteAsset": "USDT"}]}));
        }
        if p.ends_with("/klines") {
            let limit: usize = query(r, "limit").parse().unwrap_or(500);
            let end: i64 = query(r, "endTime").parse().unwrap_or(i64::MAX);
            let rows: Bars = btc_bars().iter().filter(|b| b.time * 1000 <= end).cloned().collect();
            return FakeReply::json(Value::Array(slice_last(&rows, limit).iter().map(kline).collect()));
        }
    }
    FakeReply::text("not mocked", 404)
}

/// The fake network on, every module state reset, 300 ms timeouts (the Qt setUp()).
fn set_up() -> (Guard, Shared) {
    let n: Shared = Arc::new(Mutex::new(Net::default()));
    let n2 = n.clone();
    let g = testing::install(move |r| handler(&n2, r));
    providers::reset();
    std::env::set_var("QT_TIMEOUT_MS", "300");
    let _ = std::fs::remove_file(feeds::feeds_file()); // the public sources only
    (g, n)
}
fn set_mode(n: &Shared, m: &[(&str, Value)]) {
    n.lock().mode = m.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
}
fn set_extra(n: &Shared, f: impl Fn(&Request) -> Option<FakeReply> + Send + Sync + 'static) {
    n.lock().extra = Some(Box::new(f));
}
fn any_call(part: &str) -> bool {
    testing::calls().iter().any(|c| c.host.contains(part))
}
async fn exchange_of(s: &str) -> String {
    match providers::resolve(s).await {
        Ok(x) => x.exchange,
        Err(e) => format!("error: {}", e.message),
    }
}
async fn id_of(s: &str) -> String {
    match providers::resolve(s).await {
        Ok(x) => x.id,
        Err(e) => format!("error: {}", e.message),
    }
}
fn blocked_binance() -> Vec<(&'static str, Value)> {
    vec![("api.binance.com", json!(451)), ("data-api.binance.vision", json!(451)), ("api.binance.us", json!(451))]
}

// ------------------------------------------------------------------------------------------------ providers

#[tokio::test]
async fn providers_with_binance_blocked_crypto_still_resolves_as_crypto_and_loads_from_coinbase() {
    let (_g, n) = set_up();
    set_mode(&n, &blocked_binance());
    for s in ["BTCUSDT", "btc", "ETH-USD", "SOL/USDT"] {
        assert_eq!(exchange_of(s).await, "BINANCE", "{s}");
    }
    assert_eq!(exchange_of("AAPL").await, "US");
    let r = providers::get_candles("BTCUSDT", "1D", 100).await.unwrap();
    assert_eq!(r.provider, "Coinbase");
    assert_eq!(r.candles.len(), 100);
}

#[tokio::test]
async fn providers_a_silently_dropped_host_costs_one_timeout_then_is_skipped() {
    let (_g, n) = set_up();
    set_mode(&n, &[("api.binance.com", json!("drop")), ("data-api.binance.vision", json!("drop")), ("api.binance.us", json!("drop"))]);
    let t = Instant::now();
    let a = providers::get_candles("BINANCE:ETHUSDT", "1D", 50).await.unwrap();
    assert_eq!(a.provider, "Coinbase");
    assert!(t.elapsed() < Duration::from_millis(1500), "{:?}", t.elapsed()); // the hosts time out together
    let t = Instant::now();
    testing::clear_calls();
    let b = providers::get_candles("BINANCE:SOLUSDT", "1D", 50).await.unwrap();
    assert_eq!(b.provider, "Coinbase");
    assert!(t.elapsed() < Duration::from_millis(200)); // the second chart skips the dead hosts
    assert!(!any_call("binance")); // no new Binance calls while it is marked down
}

#[tokio::test]
async fn providers_network_failures_are_upstream_errors_the_server_answers_502() {
    let (_g, n) = set_up();
    set_mode(&n, &[("*", json!("dns"))]);
    let e = providers::economic_calendar().await.unwrap_err();
    assert!(e.upstream);
    assert_eq!(e.http_status(), 502);
}

#[tokio::test]
async fn providers_the_chart_note_for_a_fallback_is_plain_words_no_hostnames_or_http_codes() {
    let (_g, n) = set_up();
    set_mode(&n, &blocked_binance());
    let r = providers::get_candles("BTCUSDT", "1D", 100).await.unwrap();
    let text = r.notes.join(" ");
    assert!(text.contains("Binance isn't answering right now, so this chart uses Coinbase."), "{text}");
    assert!(!regex::Regex::new(r"HTTP|\.com|returned").unwrap().is_match(&text), "{text}");
}

#[test]
fn providers_kraken_pairs_are_keyed_by_the_names_everyone_else_uses_valued_by_krakens_own() {
    let m = providers::kraken_pair_map(
        json!({
            "XXBTZUSD": {"altname": "XBTUSD", "wsname": "XBT/USD", "status": "online"},
            "XDGUSD": {"altname": "XDGUSD", "wsname": "XDG/USD", "status": "online"},
            "SOLUSD": {"altname": "SOLUSD", "wsname": "SOL/USD", "status": "online"},
            "OLDUSD": {"altname": "OLDUSD", "wsname": "OLD/USD", "status": "delisted"}
        })
        .as_object()
        .unwrap(),
    );
    assert_eq!(m.get("BTCUSD").map(|s| s.as_str()), Some("XBTUSD"));
    assert_eq!(m.get("DOGEUSD").map(|s| s.as_str()), Some("XDGUSD"));
    assert_eq!(m.get("SOLUSD").map(|s| s.as_str()), Some("SOLUSD"));
    assert!(!m.contains_key("OLDUSD"));
}

#[tokio::test]
async fn providers_xauusd_charts_gold_and_falls_back_to_paxg_when_yahoo_is_down() {
    let (_g, n) = set_up();
    set_mode(&n, &[("query1.finance.yahoo.com", json!(429)), ("query2.finance.yahoo.com", json!(429))]);
    for s in ["XAUUSD", "xau/usd", "FX:XAUUSD"] {
        assert_eq!(id_of(s).await, "FX:XAUUSD", "{s}");
    }
    assert_eq!(id_of("XAGUSD").await, "FX:XAGUSD");
    assert_eq!(exchange_of("GOLD").await, "US"); // Barrick's ticker stays a stock
    for s in ["^FTSE", "YAHOO:^FTSE"] {
        assert_eq!(id_of(s).await, "YAHOO:^FTSE");
    }
    testing::clear_calls();
    let r = providers::get_candles("XAUUSD", "1D", 50).await;
    assert!(any_call("binance") || any_call("coinbase")); // gold tries the PAXG token feeds after Yahoo
    if let Ok(r) = r {
        assert!(r.notes.iter().any(|n| n.contains("PAXG")));
    }
}

#[tokio::test]
async fn providers_crypto_perpetuals_btcusdt_p_charts_binance_futures_then_bybit_where_it_is_blocked() {
    let (_g, n) = set_up();
    for (typed, id) in [("BTCUSDT.P", "BINANCE:BTCUSDT.P"), ("btc.p", "BINANCE:BTCUSDT.P"), ("ETHPERP", "BINANCE:ETHUSDT.P"), ("BINANCE:SOLUSDT.P", "BINANCE:SOLUSDT.P")] {
        assert_eq!(id_of(typed).await, id, "{typed}");
    }
    let fapi_blocked = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let fb = fapi_blocked.clone();
    set_extra(&n, move |r| {
        let h = host(r);
        if h == "fapi.binance.com" && !fb.load(std::sync::atomic::Ordering::SeqCst) {
            assert_eq!(query(r, "symbol"), "BTCUSDT");
            let limit: usize = query(r, "limit").parse().unwrap_or(500);
            return Some(FakeReply::json(Value::Array(slice_last(btc_bars(), limit).iter().map(kline).collect())));
        }
        if h == "fapi.binance.com" {
            return Some(FakeReply::text("blocked", 451));
        }
        if h == "api.bybit.com" {
            assert_eq!(query(r, "category"), "linear");
            let last = slice_last(btc_bars(), 60);
            return Some(FakeReply::json(json!({"retCode": 0, "result": {"list": last.iter().rev().map(kline).collect::<Vec<_>>()}})));
        }
        None
    });
    let a = providers::get_candles("BTCUSDT.P", "1D", 50).await.unwrap();
    assert_eq!(a.provider, "Binance futures");
    assert_eq!(a.candles.len(), 50);
    fapi_blocked.store(true, std::sync::atomic::Ordering::SeqCst);
    providers::reset();
    let b = providers::get_candles("BINANCE:BTCUSDT.P", "1W", 5).await.unwrap();
    assert_eq!(b.provider, "Bybit");
    assert!(b.notes.join(" ").contains("Binance futures isn't answering right now, so this chart uses Bybit."), "{:?}", b.notes);
}

#[tokio::test]
async fn providers_spreads_join_two_symbols_and_bad_input_is_refused_with_the_js_messages() {
    let (_g, n) = set_up();
    n.lock().binance_fixture = true;
    let r = providers::get_candles("BTCUSDT", "1D", 50).await.unwrap();
    assert_eq!((r.symbol.as_str(), r.provider.as_str(), r.candles.len()), ("BINANCE:BTCUSDT", "Binance", 50));
    let sp = providers::get_candles("BTCUSDT/ETHUSDT", "1D", 20).await.unwrap();
    assert_eq!(sp.symbol, "SPREAD:BINANCE:BTCUSDT / BINANCE:ETHUSDT");
    assert_eq!(sp.provider, "Binance + Binance");
    assert_eq!(sp.candles.len(), 20);
    assert!(close(sp.candles.last().unwrap().close, 1.0, 1e-12)); // the fake serves the same bars for both
    let k = providers::get_candles("BTCUSDT*2", "1D", 10).await.unwrap();
    assert_eq!(k.symbol, "SPREAD:BINANCE:BTCUSDT * 2");
    assert!(close(k.candles.last().unwrap().close, 2.0 * btc_bars().last().unwrap().close, 1e-9));
    assert_eq!(k.notes, vec!["Spread built from both symbols' bars at matching times.".to_string()]);
    let bad = providers::get_candles("2/3", "1D", 10).await.unwrap_err();
    assert_eq!((bad.message.as_str(), bad.status), ("A spread needs at least one symbol", 400));
    let tf = providers::get_candles("BTCUSDT", "7x", 10).await.unwrap_err();
    assert!(tf.status == 400 && tf.message.starts_with("Bad timeframe"), "{}", tf.message);
    assert_eq!(providers::get_candles("CSV:NOPE", "1D", 10).await.unwrap_err().status, 404); // no such import
    assert_eq!(providers::resolve("   ").await.unwrap_err().message, "Empty symbol");
    assert_eq!(providers::resolve("<script>").await.unwrap_err().message, "\"<script>\" isn't a symbol");
    let j = r.to_json();
    let keys: Vec<&String> = j.as_object().unwrap().keys().collect();
    assert_eq!(keys, vec!["candles", "notes", "provider", "symbol", "tf"]);
    let ck: Vec<&String> = j["candles"][0].as_object().unwrap().keys().collect();
    assert_eq!(ck, vec!["close", "high", "low", "open", "time", "volume"]);
}

// audit C2 (netfix_tests.cpp): a SPREAD: symbol that isn't a spread answers an error instead of crashing
#[tokio::test]
async fn audit_c2_a_spread_symbol_that_isnt_a_spread_answers_an_error() {
    let (_g, _n) = set_up();
    for s in ["SPREAD:FOO", "spread:a/b"] {
        let e = providers::get_candles(s, "1D", 100).await.unwrap_err();
        assert_eq!(e.http_status(), 500, "{s}: {}", e.message);
    }
}

fn klines(n: usize) -> FakeReply {
    let t0 = 1700000000000i64;
    FakeReply::json(Value::Array((0..n).map(|i| json!([t0 + i as i64 * 86400000, "100", "110", "90", "105", "12"])).collect()))
}

// audit D19: Binance.US is a separate exchange, the last resort under its own name, never the preferred host.
#[tokio::test]
async fn providers_binance_us_is_a_named_last_resort_never_sticky() {
    let (_g, n) = set_up();
    set_mode(&n, &[("*", json!(451))]);
    let global_up = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let gu = global_up.clone();
    set_extra(&n, move |r| {
        if !path(r).ends_with("/klines") {
            return None;
        }
        let h = host(r);
        if h == "api.binance.us" || (gu.load(std::sync::atomic::Ordering::SeqCst) && h == "api.binance.com") {
            return Some(klines(60));
        }
        None
    });
    let a = providers::get_candles("BINANCE:BTCUSDT", "1D", 50).await.unwrap();
    assert_eq!(a.provider, "Binance.US"); // not "Binance": the chart opens no global kline socket on it
    global_up.store(true, std::sync::atomic::Ordering::SeqCst);
    fetch::clear_hosts_down();
    fetch::clear_cache();
    testing::clear_calls();
    let b = providers::get_candles("BINANCE:BTCUSDT", "1D", 40).await.unwrap();
    assert_eq!(b.provider, "Binance");
    assert!(any_call("api.binance.com"));
    assert!(!any_call("api.binance.us")); // the global host came back: Binance.US is not asked
}

#[tokio::test]
async fn providers_http_429_marks_the_host_down_for_a_while_the_next_call_sends_nothing() {
    let (_g, n) = set_up();
    set_extra(&n, |r| (host(r) == "ratelimited.example").then(|| FakeReply::text("slow down", 429)));
    let a = fetch::get_json("https://ratelimited.example/x", &[], GetOpts::default()).await.unwrap_err();
    assert_eq!(a.status, 429);
    testing::clear_calls();
    let b = fetch::get_json("https://ratelimited.example/y", &[], GetOpts::default()).await.unwrap_err();
    assert!(b.message.contains("slow down"), "{}", b.message);
    assert!(!any_call("ratelimited.example"));
}

// netfix_tests.cpp: Charts marks the host down for the server's wait, not the one-minute guess
#[tokio::test]
async fn retry_after_charts_marks_the_host_down_for_the_servers_wait_not_the_one_minute_guess() {
    let (_g, _n) = set_up();
    let rep = dw_core::net::Reply { status: 429, retry_after_sec: Some(2), error: "HTTP 429".into(), ..Default::default() };
    fetch::note_host_result("ra.example", &rep);
    assert!(fetch::is_host_down("ra.example"));
    tokio::time::sleep(Duration::from_millis(2200)).await;
    assert!(!fetch::is_host_down("ra.example"));
}

#[test]
fn providers_yahoo_weekly_and_monthly_bars_keep_their_date_across_a_dst_change() {
    // 1 Oct 2023 00:00 New York (EDT, 04:00 UTC) and 1 Dec 2023 00:00 (EST, 05:00 UTC), read with today's offset EST
    let j = json!({"chart": {"result": [{
        "meta": {"gmtoffset": -18000, "exchangeTimezoneName": "America/New_York"},
        "timestamp": [1696132800, 1701406800],
        "indicators": {"quote": [{"open": [1, 2], "high": [1, 2], "low": [1, 2], "close": [1, 2], "volume": [10, 20]}]}}]}});
    let r = providers::parse_yahoo(&j, "1M").unwrap();
    assert_eq!(r.len(), 2);
    assert_eq!(r[0].time, 1696118400); // 2023-10-01, not 09-30
    assert_eq!(r[1].time, 1701388800); // 2023-12-01
}

// audit D10: one failed Nasdaq screener call made every US ticker resolve to crypto for the session.
#[tokio::test]
async fn providers_a_failed_us_ticker_list_is_not_kept_the_next_resolve_asks_again() {
    let (_g, n) = set_up();
    let nasdaq_up = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let nu = nasdaq_up.clone();
    set_extra(&n, move |r| {
        if path(r).ends_with("/exchangeInfo") {
            return Some(FakeReply::json(json!({"symbols": [
                {"symbol": "LINKUSDT", "status": "TRADING", "baseAsset": "LINK", "quoteAsset": "USDT"},
                {"symbol": "UNIUSDT", "status": "TRADING", "baseAsset": "UNI", "quoteAsset": "USDT"}]})));
        }
        if path(r).ends_with("/ping") {
            return Some(FakeReply::json(json!({})));
        }
        if host(r) == "api.nasdaq.com" && path(r).contains("/screener/") {
            if !nu.load(std::sync::atomic::Ordering::SeqCst) {
                return Some(FakeReply::text("down", 503));
            }
            return Some(FakeReply::json(json!({"data": {"rows": [{"symbol": "LINK", "name": "Link Inc"}, {"symbol": "UNI", "name": "Uni Corp"}]}})));
        }
        None
    });
    assert_eq!(id_of("LINK").await, "BINANCE:LINKUSDT"); // no US list: crypto
    nasdaq_up.store(true, std::sync::atomic::Ordering::SeqCst);
    fetch::clear_hosts_down(); // (the 503 marked nothing in Qt; here neither, but the mark is per host)
    assert_eq!(id_of("UNI").await, "US:UNI"); // the list came this time: the US stock
}

// audit D9: where api.binance.com is blocked, the tick size comes from the mirror.
#[tokio::test]
async fn providers_the_order_flow_tick_size_falls_back_to_the_other_binance_host() {
    let (_g, n) = set_up();
    set_mode(&n, &[("api.binance.com", json!(451))]);
    set_extra(&n, |r| {
        (host(r) == "data-api.binance.vision" && path(r).ends_with("/exchangeInfo")).then(|| {
            FakeReply::json(json!({"symbols": [{"symbol": "BTCUSDT", "filters": [{"filterType": "PRICE_FILTER", "tickSize": "0.01000000"}]}]}))
        })
    });
    let m = dw_charts::data::flow::FlowMarket::from_chart_symbol("BINANCE:BTCUSDT").unwrap();
    let d = dw_charts::data::flow::fetch_tick_size(&m).await.unwrap();
    assert_eq!((d.mant, d.exp), (1, -2));
    assert!(any_call("api.binance.com") && any_call("data-api.binance.vision"));
}

// audit G11: with no host known good, a ping to each host first, then the ~10 MB symbol list from one host only.
#[tokio::test]
async fn providers_no_binance_host_known_yet_a_ping_to_each_then_the_symbol_list_from_one_host_only() {
    let (_g, n) = set_up();
    n.lock().binance_fixture = true;
    let r = providers::binance_symbol_map().await;
    assert!(r.has("BTCUSDT"));
    let calls = testing::calls();
    assert_eq!(calls.iter().filter(|c| c.url.contains("/ping")).count(), 3);
    assert_eq!(calls.iter().filter(|c| c.url.contains("/exchangeInfo")).count(), 1);
    assert!(any_call("api.binance.com"));
    // known good now: the next request asks no ping
    testing::clear_calls();
    let _ = providers::get_candles("BINANCE:BTCUSDT", "1D", 10).await;
    assert!(testing::calls().iter().all(|c| !c.url.contains("/ping")));
}

// audit G11: Coinbase pages of 300 periods were asked until 1500 bars were found; a thin product walked back forever.
#[tokio::test]
async fn providers_coinbase_pagination_stops_after_a_bounded_number_of_pages() {
    let (_g, n) = set_up();
    set_extra(&n, |r| {
        (host(r) == "api.exchange.coinbase.com" && path(r).ends_with("/candles")).then(|| {
            let end = parse_iso_ms(&query(r, "end")) / 1000.0;
            FakeReply::json(json!([[(end / 60.0).floor() * 60.0 - 60.0, 1, 2, 1.5, 1.5, 3]])) // one trade a page
        })
    });
    let _ = providers::get_candles("COINBASE:THIN-USD", "1m", 1500).await;
    let pages = testing::calls().iter().filter(|c| c.url.contains("/candles")).count();
    assert!(pages > 0);
    assert!(pages <= 11, "{pages}"); // 2 × the 5 full pages 1500 bars need, + 1
}

// ------------------------------------------------------------------------------------------------ feeds

const KEY_ID: &str = "PKTESTKEYID";
const SECRET: &str = "TESTSECRET";
const API_KEY: &str = "POLYTESTKEY";
const TOKEN: &str = "OANDATESTTOKEN";

fn write_feeds(obj: Option<Value>) {
    let f = feeds::feeds_file();
    match obj {
        None => {
            let _ = std::fs::remove_file(&f);
        }
        Some(o) => {
            std::fs::write(&f, serde_json::to_vec(&o).unwrap()).unwrap();
            // a clearly newer mtime, whatever the file system's clock resolution
            static STAMP: Mutex<u64> = Mutex::new(0);
            let mut s = STAMP.lock();
            *s += 5;
            let t = std::time::SystemTime::now() + Duration::from_secs(*s);
            std::fs::File::options().write(true).open(&f).unwrap().set_modified(t).unwrap();
        }
    }
}
fn day() -> i64 {
    (parse_iso_ms("2026-10-14T00:00:00Z") / 1000.0) as i64
}
// 5-minute bars for one day, 08:00 to 19:55 New York (EDT, UTC-4): pre-market, the session, after hours.
fn five_min() -> Vec<i64> {
    (0..144).map(|i| day() + 12 * 3600 + i * 300).collect()
}
fn fbar(k: i64) -> Map<String, Value> {
    json!({"o": 100 + k, "h": 101 + k, "l": 99 + k, "c": 100.5 + k as f64, "v": 1000 + k}).as_object().cloned().unwrap()
}
fn iso(sec: i64) -> String {
    fetch::iso_ms(sec * 1000)
}
#[derive(Clone, Copy)]
struct Statuses {
    alpaca: u16,
    polygon_futures: u16,
    oanda: u16,
}
fn feeds_handler(st: &Mutex<Statuses>, r: &Request) -> Option<FakeReply> {
    let s = *st.lock();
    let h = host(r);
    if h == "data.alpaca.markets" {
        if s.alpaca != 200 {
            return Some(FakeReply::json_status(json!({"message": "forbidden."}), s.alpaca));
        }
        let sym = query(r, "symbols");
        let mut rows = vec![];
        if query(r, "timeframe") == "1Day" {
            for i in 0..30 {
                let mut b = fbar(i);
                b.insert("t".into(), json!(iso(day() - i * 86400 + 4 * 3600)));
                rows.push(Value::Object(b));
            }
        } else {
            let ts = five_min();
            for i in (0..ts.len()).rev() {
                let mut b = fbar(i as i64);
                b.insert("t".into(), json!(iso(ts[i])));
                rows.push(Value::Object(b));
            }
        }
        assert_eq!(query(r, "sort"), "desc");
        let page2 = query(r, "page_token") == "p2";
        let half = (rows.len() + 1) / 2;
        let part: Vec<Value> = if page2 { rows[half..].to_vec() } else { rows[..half].to_vec() };
        return Some(FakeReply::json(json!({"bars": {sym: part}, "next_page_token": if page2 { Value::Null } else { json!("p2") }})));
    }
    if h == "api.massive.com" && path(r).starts_with("/futures/") {
        if s.polygon_futures != 200 {
            return Some(FakeReply::json_status(json!({"status": "NOT_AUTHORIZED"}), s.polygon_futures));
        }
        assert_eq!(query(r, "sort"), "window_start.desc");
        let ts = five_min();
        let rows: Vec<Value> = (0..ts.len())
            .rev()
            .map(|i| json!({"window_start": ts[i] as f64 * 1e9, "open": 20000 + i, "high": 20001 + i, "low": 19999 + i, "close": 20000.5 + i as f64, "volume": 50}))
            .collect();
        return Some(FakeReply::json(json!({"results": rows, "status": "OK"})));
    }
    if h == "api-fxpractice.oanda.com" || h == "api-fxtrade.oanda.com" {
        if s.oanda != 200 {
            return Some(FakeReply::json_status(json!({"errorMessage": "Insufficient authorization"}), s.oanda));
        }
        let times: Vec<i64> = if query(r, "granularity") == "D" { (0..5).map(|i| day() + i * 86400).collect() } else { five_min() };
        let candles: Vec<Value> = times
            .iter()
            .enumerate()
            .map(|(i, &t)| {
                json!({"time": iso(t).replace(".000Z", ".000000000Z"), "complete": true, "volume": 12,
                    "mid": {"o": (2000 + i).to_string(), "h": (2001 + i).to_string(), "l": (1999 + i).to_string(), "c": format!("{}", 2000.5 + i as f64)}})
            })
            .collect();
        return Some(FakeReply::json(json!({ "candles": candles })));
    }
    if h == "query1.finance.yahoo.com" {
        let ts = five_min();
        let n = ts.len();
        return Some(FakeReply::json(json!({"chart": {"result": [{"meta": {"gmtoffset": -14400}, "timestamp": ts,
            "indicators": {"quote": [{"open": vec![25000; n], "high": vec![25010; n], "low": vec![24990; n], "close": vec![25005; n], "volume": vec![7; n]}]}}]}})));
    }
    if h == "api.massive.com" {
        let ts = five_min();
        let rows: Vec<Value> = (0..ts.len())
            .rev()
            .map(|i| {
                let mut b = fbar(i as i64);
                b.insert("t".into(), json!(ts[i] as f64 * 1000.0));
                Value::Object(b)
            })
            .collect();
        return Some(FakeReply::json(json!({"results": rows, "status": "OK"})));
    }
    None
}
fn feeds_set_up() -> (Guard, Shared, Arc<Mutex<Statuses>>) {
    let (g, n) = set_up();
    let st = Arc::new(Mutex::new(Statuses { alpaca: 200, polygon_futures: 200, oanda: 200 }));
    let s2 = st.clone();
    set_extra(&n, move |r| feeds_handler(&s2, r));
    (g, n, st)
}
/// Calls that carry a key to a host other than its own.
fn leaks() -> Vec<String> {
    let own: HashMap<&str, Vec<&str>> =
        [("data.alpaca.markets", vec![KEY_ID, SECRET]), ("api.massive.com", vec![API_KEY]), ("api-fxpractice.oanda.com", vec![TOKEN]), ("api-fxtrade.oanda.com", vec![TOKEN])].into_iter().collect();
    let mut out = vec![];
    for c in testing::calls() {
        let mut carries = c.url.clone();
        for (k, v) in &c.headers {
            carries += &format!("{k}:{v}");
        }
        for k in [KEY_ID, SECRET, API_KEY, TOKEN] {
            if carries.contains(k) && !own.get(c.host.as_str()).map(|o| o.contains(&k)).unwrap_or(false) {
                out.push(format!("{} got {k}", c.host));
            }
        }
    }
    out
}
fn calls_to(h: &str) -> Vec<testing::Call> {
    testing::calls().into_iter().filter(|c| c.host == h).collect()
}
fn any_note(r: &providers::CandlesResult, re: &str) -> bool {
    let rx = regex::Regex::new(re).unwrap();
    r.notes.iter().any(|n| rx.is_match(n))
}

#[tokio::test]
async fn feeds_with_no_feeds_json_stock_charts_use_only_the_public_sources() {
    let (_g, _n, _s) = feeds_set_up();
    write_feeds(None);
    assert!(feeds::configured().is_empty());
    assert!(feeds::stock_chain("AAPL", "1D", 100).is_empty());
}

#[tokio::test]
async fn feeds_an_alpaca_key_takes_over_us_stock_charts_session_bars_only_keys_in_headers_only() {
    let (_g, _n, st) = feeds_set_up();
    write_feeds(Some(json!({"alpaca": {"keyId": KEY_ID, "secretKey": SECRET}})));
    let r = providers::get_candles("US:AAPL", "5m", 50).await.unwrap();
    assert_eq!(r.provider, "Alpaca (IEX)", "{:?} {:?}", r.notes, testing::calls().iter().map(|c| c.url.clone()).collect::<Vec<_>>());
    assert_eq!(r.candles.len(), 50);
    assert!(r.candles.iter().all(|b| feeds::in_us_session(b.time))); // pre-market and after-hours bars are left out
    assert_eq!(r.candles.last().unwrap().time, day() + 19 * 3600 + 55 * 60); // last bar is 15:55 New York
    assert!(r.candles.windows(2).all(|w| w[1].time > w[0].time));
    assert!(any_note(&r, "IEX"));
    let alpaca = calls_to("data.alpaca.markets");
    assert_eq!(alpaca.len(), 2); // follows Alpaca's next_page_token
    assert_eq!(alpaca[0].header("APCA-API-KEY-ID").as_deref(), Some(KEY_ID));
    assert!(alpaca.iter().all(|c| !c.url.contains(SECRET) && !c.url.contains(KEY_ID))); // keys never go in the URL
    assert!(leaks().is_empty(), "{:?}", leaks());
    assert_eq!(feeds::configured(), vec!["alpaca".to_string()]); // health lists names, never keys
    // daily bars from a key land on the trading date at UTC midnight, like the public sources
    let d = providers::get_candles("US:MSFT", "1D", 20).await.unwrap();
    assert_eq!(d.provider, "Alpaca (IEX)");
    assert!(d.candles.iter().all(|b| b.time % 86400 == 0));
    assert_eq!(d.candles.last().unwrap().time, day());
    // weekly charts are built from the key's daily bars
    let w = providers::get_candles("US:NVDA", "1W", 3).await.unwrap();
    assert_eq!(w.provider, "Alpaca (IEX)");
    assert!(w.candles.len() >= 3);
    // (one test with the next: a refused key rests a minute in the feeds module, which providers::reset leaves)
    a_refused_alpaca_key_falls_back_to_polygon_and_the_chart_says_why_in_plain_words(&st).await;
}

async fn a_refused_alpaca_key_falls_back_to_polygon_and_the_chart_says_why_in_plain_words(st: &Mutex<Statuses>) {
    write_feeds(Some(json!({"alpaca": {"keyId": KEY_ID, "secretKey": SECRET}, "polygon": {"apiKey": API_KEY}})));
    st.lock().alpaca = 401;
    let r = providers::get_candles("US:TSLA", "15m", 10).await.unwrap();
    assert_eq!(r.provider, "Polygon");
    assert!(!r.candles.is_empty());
    assert!(r.candles.iter().all(|b| feeds::in_us_session(b.time)));
    assert!(r.notes.contains(&"Alpaca refused your key, so this chart uses Polygon.".to_string()), "{:?}", r.notes);
    assert!(!regex::Regex::new(r"HTTP|401|\.com").unwrap().is_match(&r.notes.join(" ")));
    let poly = calls_to("api.massive.com");
    assert!(!poly.is_empty());
    assert_eq!(poly[0].header("Authorization"), Some(format!("Bearer {API_KEY}")));
    assert!(!poly[0].url.contains(API_KEY)); // the Polygon key goes in a header, not the URL
    assert!(leaks().is_empty(), "{:?}", leaks());
    // A refused key rests for a minute instead of being asked again on every chart.
    testing::clear_calls();
    let _ = providers::get_candles("US:AMD", "15m", 10).await;
    assert!(calls_to("data.alpaca.markets").is_empty());
}

#[tokio::test]
async fn feeds_a_broken_feeds_json_leaves_the_public_sources_working() {
    let (_g, _n, _s) = feeds_set_up();
    write_feeds(Some(json!({})));
    std::fs::write(feeds::feeds_file(), b"{ not json").unwrap();
    std::fs::File::options().write(true).open(feeds::feeds_file()).unwrap().set_modified(std::time::SystemTime::now() + Duration::from_secs(3600)).unwrap();
    assert!(feeds::configured().is_empty());
}

#[test]
fn feeds_the_front_contract_rolls_8_days_before_the_third_friday_of_each_quarter_month() {
    let at = |d: &str| feeds::front_contract("NQ", parse_iso_ms(d) as i64);
    assert_eq!(at("2026-10-15T12:00:00Z"), "NQZ6");
    assert_eq!(at("2026-12-09T12:00:00Z"), "NQZ6");
    assert_eq!(at("2026-12-10T14:00:00Z"), "NQH7"); // Dec 2026 expires Fri 18th, so it rolls Thu 10th
    assert_eq!(at("2027-03-12T12:00:00Z"), "NQM7");
    assert_eq!(feeds::front_contract("MNQ", parse_iso_ms("2026-01-02T12:00:00Z") as i64), "MNQH6");
}

#[tokio::test]
async fn feeds_nq_mnq_es_and_mes_resolve_and_search_as_cme_futures() {
    let (_g, _n, _s) = feeds_set_up();
    for (typed, id) in [("NQ", "CME:NQ1!"), ("nq1!", "CME:NQ1!"), ("MNQ", "CME:MNQ1!"), ("CME_MINI:NQ1!", "CME:NQ1!"), ("CME:ES1!", "CME:ES1!"), ("MES1!", "CME:MES1!")] {
        assert_eq!(id_of(typed).await, id, "{typed}");
    }
    let mnq = providers::search("MNQ").await;
    assert_eq!(mnq[0].symbol, "CME:MNQ1!");
    let es = providers::search("ES").await;
    assert_eq!(es[0].symbol, "CME:ES1!");
    assert_eq!(es[0].kind, "futures");
}

#[tokio::test]
async fn feeds_futures_yahoo_delayed_without_a_polygon_key_live_front_contract_with_one_plan_without_futures_falls_back() {
    let (_g, _n, st) = feeds_set_up();
    write_feeds(None);
    let r = providers::get_candles("NQ1!", "5m", 30).await.unwrap();
    assert_eq!(r.provider, "Yahoo (delayed)");
    assert_eq!(r.candles.len(), 30);
    assert!(any_note(&r, "^Delayed about 10 minutes"));
    write_feeds(Some(json!({"polygon": {"apiKey": API_KEY}})));
    testing::clear_calls();
    let r = providers::get_candles("CME:MNQ1!", "15m", 20).await.unwrap();
    let contract = feeds::front_contract("MNQ", -1);
    assert_eq!(r.provider, format!("Polygon {contract}"));
    assert!(!r.candles.is_empty() && r.candles.len() <= 20);
    assert!(any_note(&r, &format!("Front contract {contract}")));
    let c = testing::calls().into_iter().find(|x| x.url.contains("/futures/v1/aggs/")).unwrap();
    assert!(c.url.contains(&format!("/futures/v1/aggs/{contract}?")), "{}", c.url);
    assert_eq!(c.header("Authorization"), Some(format!("Bearer {API_KEY}")));
    assert!(leaks().is_empty(), "{:?}", leaks());
    st.lock().polygon_futures = 403;
    let r = providers::get_candles("CME:ES1!", "1h", 20).await.unwrap();
    assert_eq!(r.provider, "Yahoo (delayed)");
    assert!(r.notes.contains(&"Your Polygon plan doesn't include this, so this chart uses Yahoo (delayed).".to_string()), "{:?}", r.notes);
}

#[tokio::test]
async fn feeds_oanda_token_practice_server_mid_prices_live_account_daily_alignment_forex_and_metals_first() {
    let (_g, _n, st) = feeds_set_up();
    write_feeds(Some(json!({"oanda": {"token": TOKEN}})));
    let r = providers::get_candles("OANDA:NAS100_USD", "5m", 30).await.unwrap();
    assert_eq!(r.provider, "OANDA");
    assert_eq!(r.candles.len(), 30);
    assert!(r.candles[0].close.is_finite() && r.candles[0].close > 0.0);
    assert!(any_note(&r, "not exchange data"));
    let c = calls_to("api-fxpractice.oanda.com");
    assert!(!c.is_empty() && c[0].url.contains("/v3/instruments/NAS100_USD/candles?"));
    assert_eq!(c[0].header("Authorization"), Some(format!("Bearer {TOKEN}")));
    assert!(leaks().is_empty(), "{:?}", leaks());
    // an OANDA token goes first for forex and metals; gold isn't called a token chart
    testing::clear_calls();
    let fx = providers::get_candles("EURUSD", "15m", 10).await.unwrap();
    assert_eq!(fx.provider, "OANDA");
    assert!(testing::calls().iter().any(|x| x.url.contains("/v3/instruments/EUR_USD/candles?")));
    let gold = providers::get_candles("XAUUSD", "15m", 10).await.unwrap();
    assert_eq!(gold.provider, "OANDA");
    assert!(!any_note(&gold, "backed by real gold"));
    // a live account uses the live server, and daily bars land on UTC midnight
    write_feeds(Some(json!({"oanda": {"token": TOKEN, "account": "live"}})));
    testing::clear_calls();
    let r = providers::get_candles("OANDA:XAU_USD", "1D", 5).await.unwrap();
    let c = calls_to("api-fxtrade.oanda.com");
    assert!(!c.is_empty() && c[0].url.contains("dailyAlignment=0") && c[0].url.contains("alignmentTimezone=UTC"));
    assert_eq!(r.candles[0].time % 86400, 0);
    // a refused token falls back to the public sources for forex and says why
    write_feeds(Some(json!({"oanda": {"token": TOKEN}})));
    st.lock().oanda = 401;
    let r = providers::get_candles("GBPUSD", "1h", 10).await;
    if let Ok(r) = &r {
        assert_ne!(r.provider, "OANDA");
        assert!(any_note(r, "^OANDA refused your key"), "{:?}", r.notes);
    }
    // OANDA: symbols without a token say what to do
    write_feeds(None);
    let e = providers::get_candles("OANDA:SPX500_USD", "1h", 10).await.unwrap_err();
    assert!(e.message.contains("need your own OANDA token"), "{}", e.message);
}

// ------------------------------------------------------------------------------------------------ alerts

fn alerts_set_up() -> (Guard, Shared, Arc<Mutex<u16>>) {
    let (g, n) = set_up();
    n.lock().binance_fixture = true;
    let hook = Arc::new(Mutex::new(200u16));
    let h2 = hook.clone();
    set_extra(&n, move |r| {
        if r.method != "POST" {
            return None;
        }
        if host(r) == "down.example" {
            return Some(FakeReply::dns());
        }
        Some(FakeReply::text("", *h2.lock()))
    });
    for a in alerts::list() {
        alerts::remove(a["id"].as_str().unwrap_or(""));
    }
    let _ = store::write("alert-log", &json!([]));
    (g, n, hook)
}
fn add_ok(v: Value) -> Map<String, Value> {
    alerts::add(&v).unwrap_or_else(|e| panic!("add: {}", e.message)).as_object().cloned().unwrap()
}
fn events_for(a: &Map<String, Value>) -> Vec<Value> {
    alerts::history().into_iter().filter(|e| e["alertId"] == a["id"]).collect()
}
fn base() -> Value {
    json!({"symbol": "BINANCE:BTCUSDT", "tf": "1D", "left": "close", "op": ">", "right": 1})
}
fn with(mut o: Value, more: Value) -> Value {
    for (k, v) in more.as_object().unwrap() {
        o[k] = v.clone();
    }
    o
}
fn posted() -> Vec<testing::Call> {
    testing::calls().into_iter().filter(|c| c.method == "POST").collect()
}
async fn fixture_bars() -> Bars {
    providers::get_candles("BINANCE:BTCUSDT", "1D", 400).await.unwrap().candles
}

#[tokio::test]
async fn alerts_add_fills_the_defaults_and_stores_the_js_shape_in_alerts_json() {
    let (_g, _n, _h) = alerts_set_up();
    let a = add_ok(json!({"symbol": "BINANCE:BTCUSDT", "right": 1}));
    assert!(regex::Regex::new("^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$").unwrap().is_match(a["id"].as_str().unwrap()));
    assert_eq!(a["symbol"], "BINANCE:BTCUSDT");
    assert_eq!(a["tf"], "1m");
    assert_eq!(a["left"], "close");
    assert_eq!(a["op"], "crossesAbove");
    assert_eq!(a["right"], json!(1));
    assert_eq!(a["match"], "all");
    assert_eq!(a["indicators"], json!({}));
    assert_eq!(a["trigger"], "once");
    assert_eq!(a["webhook"], "");
    assert_eq!(a["message"], "");
    assert_eq!(a["active"], json!(true));
    assert!(a["lastBar"].is_null());
    assert_eq!(a["fired"], json!(0));
    assert!(regex::Regex::new(r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$").unwrap().is_match(a["createdAt"].as_str().unwrap()));
    assert!(!a.contains_key("conditions") && !a.contains_key("watchlist"));
    let (stored, _) = store::read("alerts", json!([]));
    assert_eq!(stored.as_array().unwrap().len(), 1);
    assert_eq!(stored[0], Value::Object(a.clone()));
    // left / op / right come from the first condition when not given
    let c = add_ok(json!({"symbol": "X", "conditions": [{"left": "open", "op": "<", "right": 5}]}));
    assert_eq!((c["left"].as_str(), c["op"].as_str(), &c["right"]), (Some("open"), Some("<"), &json!(5)));
    assert!(c["conditions"].is_array());
    // a watchlist alert has an empty symbol
    let w = add_ok(json!({"watchlist": "Main", "symbol": "IGNORED", "right": 1}));
    assert_eq!((w["symbol"].as_str(), w["watchlist"].as_str()), (Some(""), Some("Main")));
    // refused
    for bad in [json!("x"), json!(5), Value::Null] {
        let e = alerts::add(&bad).unwrap_err();
        assert_eq!((e.message.as_str(), e.status), ("Send the alert as a JSON object", 400));
    }
    assert_eq!(alerts::add(&json!([1])).unwrap_err().message, "An alert needs a symbol or a watchlist");
    assert_eq!(alerts::list().len(), 3);
}

#[tokio::test]
async fn alerts_update_merges_and_keeps_the_id_remove_deletes() {
    let (_g, _n, _h) = alerts_set_up();
    let a = add_ok(base());
    let id = a["id"].as_str().unwrap().to_string();
    let u = alerts::update(&id, json!({"active": false, "id": "other", "message": "hi"}).as_object().unwrap()).unwrap();
    assert_eq!(u["id"], a["id"]);
    assert_eq!(u["active"], json!(false));
    assert_eq!(u["message"], "hi");
    assert_eq!(alerts::find(&id).unwrap()["message"], "hi");
    assert_eq!(alerts::update(&id, json!({"op": "nope"}).as_object().unwrap()).unwrap_err().status, 400);
    assert_eq!(alerts::find(&id).unwrap()["op"], ">"); // unchanged
    let none = alerts::update("doesnotexist", &Map::new()).unwrap_err();
    assert_eq!((none.status, none.message.as_str()), (404, "No such alert"));
    alerts::remove(&id);
    assert!(alerts::list().is_empty());
    assert_eq!(store::read("alerts", json!([])).0.as_array().unwrap().len(), 0);
}

#[test]
fn alerts_webhook_bodies_discord_content_slack_and_telegram_text_anything_else_the_whole_event() {
    let payload = json!({"alert": {"id": "a"}, "event": {"id": "e"}}).as_object().cloned().unwrap();
    assert_eq!(alerts::webhook_body("https://discord.com/api/webhooks/1/x", "hi", &payload), json!({"content": "hi"}));
    assert_eq!(alerts::webhook_body("https://discordapp.com/api/webhooks/1/x", "hi", &payload), json!({"content": "hi"}));
    assert_eq!(alerts::webhook_body("https://hooks.slack.com/services/T/B/x", "hi", &payload), json!({"text": "hi"}));
    assert_eq!(alerts::webhook_body("https://api.telegram.org/bot1:x/sendMessage?chat_id=5", "hi", &payload), json!({"text": "hi"}));
    assert_eq!(alerts::webhook_body("http://127.0.0.1:9000/hook", "hi", &payload), json!({"text": "hi", "content": "hi", "alert": {"id": "a"}, "event": {"id": "e"}}));
}

#[tokio::test]
async fn alerts_send_webhook_posts_json_and_reports_failures_like_the_js() {
    let (_g, _n, hook) = alerts_set_up();
    let p = json!({"event": {"id": "e"}}).as_object().cloned().unwrap();
    assert_eq!(alerts::send_webhook("https://hooks.slack.com/services/x", "hello", &p).await, "");
    let ps = posted();
    assert_eq!(ps.len(), 1);
    assert_eq!(ps[0].header("Content-Type").as_deref(), Some("application/json"));
    assert_eq!(ps[0].body, br#"{"text":"hello"}"#.to_vec());
    assert_eq!(alerts::send_webhook("https://my.example/hook", "hello", &p).await, "");
    assert_eq!(serde_json::from_slice::<Value>(&posted()[1].body).unwrap(), json!({"text": "hello", "content": "hello", "event": {"id": "e"}}));
    *hook.lock() = 500;
    assert_eq!(alerts::send_webhook("https://my.example/hook", "hello", &p).await, "Webhook returned HTTP 500");
    assert_eq!(alerts::send_webhook("https://down.example/hook", "hello", &p).await, "fetch failed");
    assert_eq!(alerts::send_webhook("http://[::1", "hello", &p).await, "Invalid URL");
}

#[tokio::test]
async fn alerts_once_fires_once_and_switches_off_the_event_has_the_js_shape() {
    let (_g, _n, _h) = alerts_set_up();
    let mut rx = dw_core::events::subscribe();
    let a = add_ok(base());
    alerts::evaluate().await;
    alerts::evaluate().await;
    let ev = events_for(&a);
    assert_eq!(ev.len(), 1);
    let mut heard = vec![];
    while let Ok(e) = rx.try_recv() {
        if e.topic == "charts.alertFired" {
            heard.push(e.payload);
        }
    }
    assert_eq!(heard, vec![ev[0].clone()]);
    let e = ev[0].as_object().unwrap();
    let mut keys: Vec<&String> = e.keys().collect();
    keys.sort();
    assert_eq!(keys, vec!["alertId", "at", "barTime", "id", "price", "symbol", "text", "tf"]);
    let bars = fixture_bars().await;
    let last = bars.last().unwrap();
    assert_eq!(e["barTime"].as_i64(), Some(last.time));
    assert_eq!(e["price"].as_f64(), Some(last.close));
    assert_eq!(e["symbol"], "BINANCE:BTCUSDT");
    assert_eq!(e["text"].as_str().unwrap(), format!("Alert: BINANCE:BTCUSDT 1D: close is above 1 (price {})", store::number_to_string(last.close)));
    let after = alerts::find(a["id"].as_str().unwrap()).unwrap();
    assert_eq!(after["active"], json!(false));
    assert_eq!(after["fired"], json!(1));
    assert_eq!(after["lastFiredAt"], e["at"]);
    assert_eq!(after["lastBar"].as_i64(), Some(last.time));
    assert_eq!(store::read("alert-log", json!([])).0[0], ev[0]);
}

#[tokio::test]
async fn alerts_once_per_bar_fires_once_per_bar_once_per_bar_close_reads_the_last_closed_bar() {
    let (_g, _n, _h) = alerts_set_up();
    let bars = fixture_bars().await;
    let a = add_ok(with(base(), json!({"trigger": "oncePerBar"})));
    let c = add_ok(with(base(), json!({"trigger": "oncePerBarClose"})));
    let id = a["id"].as_str().unwrap().to_string();
    alerts::evaluate().await;
    alerts::evaluate().await;
    assert_eq!(events_for(&a).len(), 1);
    let ec = events_for(&c);
    assert_eq!(ec.len(), 1);
    assert_eq!(ec[0]["barTime"].as_i64(), Some(bars[bars.len() - 2].time));
    assert_eq!(ec[0]["price"].as_f64(), Some(bars[bars.len() - 2].close));
    assert_eq!(alerts::find(&id).unwrap()["active"], json!(true)); // stays on
    // a new bar (here: an older lastBar) fires again
    alerts::update(&id, json!({"lastBar": 1}).as_object().unwrap()).unwrap();
    alerts::evaluate().await;
    assert_eq!(events_for(&a).len(), 2);
    // switched off: not checked
    alerts::update(&id, json!({"active": false, "lastBar": 1}).as_object().unwrap()).unwrap();
    alerts::evaluate().await;
    assert_eq!(events_for(&a).len(), 2);
    // a condition that does not hold never fires
    let never = add_ok(with(base(), json!({"op": "<", "trigger": "oncePerBar"})));
    alerts::evaluate().await;
    assert!(events_for(&never).is_empty());
}

#[tokio::test]
async fn alerts_a_watchlist_alert_fires_once_per_symbol_or_once_per_bar_per_symbol() {
    let (_g, _n, _h) = alerts_set_up();
    store::merge_state(json!({"watchlists": {"Crypto": ["BINANCE:BTCUSDT", "BINANCE:ETHUSDT", "BINANCE:BTCUSDT"]}}).as_object().unwrap());
    let a = add_ok(json!({"watchlist": "Crypto", "tf": "1D", "op": ">", "right": 0, "message": "Up"}));
    alerts::evaluate().await;
    alerts::evaluate().await;
    let ev = events_for(&a);
    assert_eq!(ev.len(), 2); // the duplicate symbol counts once
    let mut texts: Vec<String> = ev.iter().map(|e| e["text"].as_str().unwrap().to_string()).collect();
    texts.sort();
    assert!(texts[0].starts_with("Alert: BINANCE:BTCUSDT: Up (price "), "{texts:?}");
    assert!(texts[1].starts_with("Alert: BINANCE:ETHUSDT: Up (price "));
    let after = alerts::find(a["id"].as_str().unwrap()).unwrap();
    assert_eq!(after["active"], json!(true)); // "once" means once per symbol: it stays on
    assert_eq!(after["fired"], json!(2));
    let mut lb: Vec<&String> = after["lastBars"].as_object().unwrap().keys().collect();
    lb.sort();
    assert_eq!(lb, vec!["BINANCE:BTCUSDT", "BINANCE:ETHUSDT"]);
    // a symbol added to the list is checked on the next run
    store::merge_state(json!({"watchlists": {"Crypto": ["BINANCE:BTCUSDT", "BINANCE:SOLUSDT"]}}).as_object().unwrap());
    alerts::evaluate().await;
    assert_eq!(events_for(&a).len(), 3);
    // oncePerBar on a watchlist: same bar, no second fire
    let b = add_ok(json!({"watchlist": "Crypto", "tf": "1D", "op": ">", "right": 0, "trigger": "oncePerBar"}));
    alerts::evaluate().await;
    alerts::evaluate().await;
    assert_eq!(events_for(&b).len(), 2);
    // an unknown watchlist checks nothing
    let none = add_ok(json!({"watchlist": "Nope", "tf": "1D", "op": ">", "right": 0}));
    alerts::evaluate().await;
    assert!(events_for(&none).is_empty());
}

#[tokio::test]
async fn alerts_a_webhook_is_posted_when_an_alert_fires_and_the_event_says_how_it_went() {
    let (_g, _n, hook) = alerts_set_up();
    let a = add_ok(with(base(), json!({"webhook": "https://my.example/hook", "trigger": "oncePerBar"})));
    alerts::evaluate().await;
    let ps = posted();
    assert_eq!(ps.len(), 1);
    let body: Value = serde_json::from_slice(&ps[0].body).unwrap();
    let mut keys: Vec<&String> = body.as_object().unwrap().keys().collect();
    keys.sort();
    assert_eq!(keys, vec!["alert", "content", "event", "text"]);
    assert_eq!(body["alert"]["fired"], json!(1)); // the alert as it is after firing
    assert!(body["event"].get("webhook").is_none());
    assert_eq!(body["text"], body["event"]["text"]);
    assert_eq!(events_for(&a)[0]["webhook"], "sent");
    *hook.lock() = 404;
    alerts::update(a["id"].as_str().unwrap(), json!({"lastBar": 1}).as_object().unwrap()).unwrap();
    alerts::evaluate().await;
    assert_eq!(events_for(&a)[0]["webhook"], "failed: Webhook returned HTTP 404");
    let d = add_ok(with(base(), json!({"webhook": "https://discord.com/api/webhooks/1/x"})));
    alerts::evaluate().await;
    let last: Value = serde_json::from_slice(&posted().last().unwrap().body).unwrap();
    assert_eq!(last.as_object().unwrap().keys().collect::<Vec<_>>(), vec!["content"]);
    assert_eq!(events_for(&d).len(), 1);
}

#[tokio::test]
async fn alerts_the_log_keeps_the_last_500_events_newest_first() {
    let (_g, _n, _h) = alerts_set_up();
    let old: Vec<Value> = (0..500).map(|i| json!({"id": format!("old-{i}"), "alertId": "gone"})).collect();
    store::write("alert-log", &Value::Array(old)).unwrap();
    // (written behind the module's back with a newer content: list()/history() re-read it, as the Qt reload())
    assert_eq!(alerts::history().len(), 500);
    let a = add_ok(base());
    alerts::evaluate().await;
    let h = alerts::history();
    assert_eq!(h.len(), 500);
    assert_eq!(h[0]["alertId"], a["id"]);
    assert_eq!(h[1]["id"], "old-0");
    assert_eq!(h[499]["id"], "old-498");
    assert_eq!(store::read("alert-log", json!([])).0.as_array().unwrap().len(), 500);
}

#[tokio::test]
async fn alerts_one_evaluation_at_a_time_a_rule_that_breaks_at_check_time_records_its_error() {
    let (_g, _n, _h) = alerts_set_up();
    let a = add_ok(base());
    futures::future::join3(alerts::evaluate(), alerts::evaluate(), alerts::evaluate()).await;
    assert_eq!(events_for(&a).len(), 1);
    // an operator the file was edited to: validate never saw it, the check stores the JS error on the alert
    let mut list = alerts::list();
    list.push(with(base(), json!({"id": "edited", "op": "bogus", "active": true, "trigger": "oncePerBar"})));
    store::write("alerts", &Value::Array(list)).unwrap();
    alerts::evaluate().await;
    assert_eq!(alerts::find("edited").unwrap()["error"], "Unknown operator \"bogus\"");
}

// ------------------------------------------------------------------------------------------------ market info

// marketinfo_tests.cpp: financials, earnings and news go through the network with Nasdaq's headers
#[tokio::test]
async fn market_info_financials_earnings_and_news_go_through_the_network_with_nasdaqs_headers() {
    use dw_charts::data::market_info;
    let (_g, n) = set_up();
    let slurp = |name: &str| std::fs::read(data_fixture(name)).unwrap();
    let (fin, sum, ed, day, news) = (
        slurp("nasdaq-financials-aapl.json"),
        slurp("nasdaq-summary-aapl.json"),
        slurp("nasdaq-earnings-date-aapl.json"),
        slurp("nasdaq-earnings-day.json"),
        slurp("nasdaq-news-aapl.json"),
    );
    set_extra(&n, move |r| {
        if host(r) != "api.nasdaq.com" {
            return None;
        }
        let p = path(r);
        let body = if p.ends_with("/financials") {
            fin.clone()
        } else if p.ends_with("/summary") {
            sum.clone()
        } else if p.ends_with("/earnings-date") {
            ed.clone()
        } else if p.ends_with("/calendar/earnings") {
            day.clone()
        } else if p.ends_with("/articlebysymbol") && r.url.contains("stocks") {
            br#"{"data":{"rows":[]}}"#.to_vec()
        } else if p.ends_with("/articlebysymbol") {
            news.clone()
        } else {
            return None;
        };
        Some(FakeReply::text(body, 200))
    });
    let f = market_info::financials("US:AAPL", "quarterly").await.unwrap();
    assert_eq!(f["frequency"], "quarterly");
    let seen: Vec<testing::Call> = testing::calls().into_iter().filter(|c| c.host == "api.nasdaq.com").collect();
    assert_eq!(seen.len(), 3);
    let fc = seen.iter().find(|c| c.url.contains("/financials")).unwrap();
    assert!(fc.url.contains("/api/company/AAPL/financials?frequency=2"), "{}", fc.url);
    assert_eq!(fc.header("Origin").as_deref(), Some("https://www.nasdaq.com"));
    assert_eq!(fc.header("Referer").as_deref(), Some("https://www.nasdaq.com/"));
    assert_eq!(market_info::financials("BINANCE:BTCUSDT", "annual").await.unwrap_err().status, 422);
    testing::clear_calls();
    let earn = market_info::earnings(2).await;
    assert_eq!(testing::calls().iter().filter(|c| c.host == "api.nasdaq.com").count(), 2); // two weekdays, each its own request
    assert_eq!(earn.len(), 2 * read_json(&data_fixture("nasdaq-earnings-day.expected.json")).as_array().unwrap().len());
    testing::clear_calls();
    let nws = market_info::news("US:AAPL").await.unwrap();
    assert_eq!(testing::calls().iter().filter(|c| c.host == "api.nasdaq.com").count(), 2); // stocks had nothing, etf had headlines
    assert_eq!(nws["note"], "Headlines for AAPL from Nasdaq");
    assert_eq!(nws["items"].as_array().unwrap().len(), 30);
    let fx = market_info::news("FX:EURUSD").await.unwrap();
    assert_eq!(fx["note"], "Headlines are available for crypto and US stocks.");
}
