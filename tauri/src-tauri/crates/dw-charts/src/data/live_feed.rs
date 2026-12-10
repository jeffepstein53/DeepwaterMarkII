//! Live bars for one chart (port of src/charts/data/LiveFeed.{h,cpp}, the data part of chart.js startLive / openSocket /
//! poll / stopLive). A Binance chart (spot or USD-M perpetual) listens to Binance's kline WebSocket; everything else
//! polls getCandles(symbol, tf, 5) every 3 s (crypto exchanges) or 10 s. The chart merges what arrives (same time as
//! its last bar = replace it, later = append), as the JS merge().
//!
//! Socket rules, as the JS: try stream.binance.com:9443, then data-stream.binance.vision (spot) or fstream.binance.com
//! (perpetuals); a host that never opened passes to the next, and when none opened the chart polls instead and tries
//! the socket again in the background (5 s, 10 s … 5 min) until one opens, then stops polling. A socket that was open
//! and closed reconnects after 3 s. An open socket is pinged every 30 s; without a pong in 15 s it is dropped.
//!
//! Pushed as the event `charts.live` { id, bars: [bar…], socket: bool, url } (`charts.liveOpen` { id, url } when a
//! socket opens). Start with charts.liveStart { id, symbol, tf, provider }, stop with charts.liveStop { id }.
use super::fetch::now_ms;
use super::providers;
use crate::core::types::*;
use futures::{SinkExt, StreamExt};
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;

pub fn sources() -> Vec<dw_core::Source> {
    use dw_core::{Access, Source};
    let page = || vec!["charts/charts".to_string()];
    vec![
        Source { id: "binance".into(), publisher: "Binance (spot market data API)".into(), hosts: vec!["stream.binance.com".into()], access: Access::Keyless, pace_ms: 200,
            data: "Live klines over WebSocket".into(), terms: "Public market streams without key (one connection per chart; 300 connections per 5 min per IP allowed)".into(), pages: page(), ..Default::default() },
        Source { id: "binance-vision".into(), publisher: "Binance (public market-data mirror)".into(), hosts: vec!["data-stream.binance.vision".into()], access: Access::Keyless, pace_ms: 200,
            data: "Live klines over WebSocket (mirror)".into(), terms: "Binance's public market-data stream mirror".into(), pages: page(), ..Default::default() },
        Source { id: "binance-futures".into(), publisher: "Binance USD-M futures (market data API)".into(), hosts: vec!["fstream.binance.com".into()], access: Access::Keyless, pace_ms: 200,
            data: "Live perpetual klines over WebSocket".into(), terms: "Public market streams without key".into(), pages: page(), ..Default::default() },
    ]
}

const SPOT_HOSTS: [&str; 2] = ["wss://stream.binance.com:9443/ws/", "wss://data-stream.binance.vision/ws/"];
/// Futures market streams moved to /market/ws/ (the legacy /ws/ path sends no kline data since 2026-04-23).
const FUTURES_HOSTS: [&str; 1] = ["wss://fstream.binance.com/market/ws/"];

/// JS BINANCE_WS_TF: the kline intervals Binance streams; None = none (then the chart polls).
pub fn binance_ws_tf(tf: &str) -> Option<&'static str> {
    Some(match tf {
        "1s" => "1s",
        "1m" => "1m",
        "3m" => "3m",
        "5m" => "5m",
        "15m" => "15m",
        "30m" => "30m",
        "1h" => "1h",
        "2h" => "2h",
        "4h" => "4h",
        "6h" => "6h",
        "8h" => "8h",
        "12h" => "12h",
        "1D" => "1d",
        "3D" => "3d",
        "1W" => "1w",
        "1M" => "1M",
        _ => return None,
    })
}
/// Poll interval in ms for a symbol: 3000 for BINANCE/COINBASE/KRAKEN, else 10000.
pub fn poll_ms(symbol: &str) -> u64 {
    let ex = symbol.split(':').next().unwrap_or("");
    if symbol.contains(':') && ["BINANCE", "COINBASE", "KRAKEN"].contains(&ex) {
        3000
    } else {
        10000
    }
}

fn feeds() -> &'static Mutex<HashMap<String, tokio::task::JoinHandle<()>>> {
    static F: OnceLock<Mutex<HashMap<String, tokio::task::JoinHandle<()>>>> = OnceLock::new();
    F.get_or_init(Default::default)
}

fn emit_bars(id: &str, bars: &[Bar], socket: bool, url: &str) {
    dw_core::events::emit("charts.live", json!({ "id": id, "bars": super::fetch::candles_json(bars), "socket": socket, "url": url }));
}

/// One socket session: Ok(true) when it was open and then closed (reconnect after 3 s), Ok(false) when it never opened.
async fn socket_session(id: &str, url: &str) -> bool {
    let host = url::Url::parse(url).ok().and_then(|u| u.host_str().map(String::from)).unwrap_or_default();
    if dw_core::sources::is_host_disabled(&host) {
        return false;
    }
    let mut req = match tokio_tungstenite::tungstenite::client::IntoClientRequest::into_client_request(url) {
        Ok(r) => r,
        Err(_) => return false,
    };
    if let Ok(v) = dw_core::net::USER_AGENT.parse() {
        req.headers_mut().insert("User-Agent", v);
    }
    let conn = tokio::time::timeout(Duration::from_secs(10), tokio_tungstenite::connect_async(req)).await;
    let Ok(Ok((ws, _))) = conn else { return false };
    dw_core::sources::record_result(&host, true, "");
    dw_core::events::emit("charts.liveOpen", json!({ "id": id, "url": url }));
    let (mut tx, mut rx) = ws.split();
    let mut ping = tokio::time::interval(Duration::from_secs(30));
    ping.tick().await;
    let mut waiting_pong: Option<tokio::time::Instant> = None;
    loop {
        let deadline = waiting_pong.map(|t| t + Duration::from_secs(15));
        tokio::select! {
            m = rx.next() => match m {
                Some(Ok(Message::Text(t))) => {
                    let v: Value = serde_json::from_str(t.as_str()).unwrap_or(Value::Null);
                    let k = &v["k"];
                    if !k.is_object() { continue; }
                    let p = |x: &Value| super::fetch::plus(x);
                    let bar = Bar { time: (p(&k["t"]) / 1000.0) as i64, open: p(&k["o"]), high: p(&k["h"]), low: p(&k["l"]), close: p(&k["c"]), volume: p(&k["v"]) };
                    emit_bars(id, &[bar], true, url);
                }
                Some(Ok(Message::Pong(_))) => waiting_pong = None,
                Some(Ok(Message::Ping(d))) => { let _ = tx.send(Message::Pong(d)).await; }
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return true,
                _ => {}
            },
            _ = ping.tick() => {
                if waiting_pong.is_some() { return true; }
                waiting_pong = Some(tokio::time::Instant::now());
                if tx.send(Message::Ping(Vec::new().into())).await.is_err() { return true; }
            },
            _ = async { match deadline { Some(d) => tokio::time::sleep_until(d).await, None => futures::future::pending::<()>().await } } => {
                return true; // a connection that died without a close frame (sleep, Wi-Fi change)
            }
        }
    }
}

async fn run(id: String, symbol: String, tf: String, provider: String) {
    let ex = symbol.split(':').next().unwrap_or("").to_string();
    let ticker = symbol.split_once(':').map(|x| x.1).unwrap_or(&symbol).to_lowercase();
    let ws_tf = binance_ws_tf(&tf);
    let socket: Option<(String, Vec<&str>)> = match ws_tf {
        Some(iv) if ex == "BINANCE" && provider == "Binance" => Some((format!("{ticker}@kline_{iv}"), SPOT_HOSTS.to_vec())),
        Some(iv) if ex == "BINANCE" && provider == "Binance futures" && iv != "1s" => Some((format!("{}@kline_{iv}", ticker.trim_end_matches(".p")), FUTURES_HOSTS.to_vec())),
        _ => None,
    };
    let poll = |id: String, symbol: String, tf: String| async move {
        if let Ok(r) = providers::get_candles(&symbol, &tf, 5).await {
            emit_bars(&id, &r.candles, false, ""); // errors: keep trying
        }
    };
    let Some((stream, hosts)) = socket else {
        loop {
            tokio::time::sleep(Duration::from_millis(poll_ms(&symbol))).await;
            poll(id.clone(), symbol.clone(), tf.clone()).await;
        }
    };
    let (mut fails, mut drops) = (0u32, 0u32);
    loop {
        let mut opened_any = false;
        for h in &hosts {
            let url = format!("{h}{stream}");
            let t0 = std::time::Instant::now();
            if socket_session(&id, &url).await {
                opened_any = true;
                fails = 0;
                // was open and closed: reconnect after 3 s, longer each time it drops within a minute of opening (a host
                // over Binance's connection limit takes the connection and closes it at once: not asked every 3 s)
                drops = if t0.elapsed() >= Duration::from_secs(60) { 0 } else { drops + 1 };
                tokio::time::sleep(Duration::from_millis(60_000u64.min(3000u64 << drops.saturating_sub(1).min(5)))).await;
                break;
            }
        }
        if opened_any {
            continue;
        }
        // No host opened: poll meanwhile, and try the socket again later (audit D19)
        let wait = 300_000u64.min(5000u64 << fails.min(6));
        fails += 1;
        let until = now_ms() + wait as i64;
        while now_ms() < until {
            tokio::time::sleep(Duration::from_millis(poll_ms(&symbol))).await;
            poll(id.clone(), symbol.clone(), tf.clone()).await;
        }
    }
}

/// Starts (or restarts) the live bars of chart `id`.
pub fn start(id: &str, symbol: &str, tf: &str, provider: &str) {
    // one lock for the old one's abort and the new one's place: two starts of the same chart at once leave one feed,
    // not a second one nobody can stop
    let mut f = feeds().lock();
    if let Some(old) = f.remove(id) {
        old.abort();
    }
    f.insert(id.into(), tokio::spawn(run(id.into(), symbol.into(), tf.into(), provider.into())));
}
pub fn stop(id: &str) {
    if let Some(h) = feeds().lock().remove(id) {
        h.abort();
    }
}
