//! Dev bridge. `cargo run -p dw-dev` (port DW_BRIDGE_PORT, default 1421):
//!   POST /rpc     {"method": "...", "args": {...}}  →  {"ok": value} | {"error": "text"}
//!   GET  /events  server-sent events, one `data: {"topic", "payload"}` per event
//! Loopback only. The interface uses it when it runs outside Tauri (ui/core/ipc.ts).
use axum::{
    extract::Json,
    response::sse::{Event, KeepAlive, Sse},
    routing::{get, post},
    Router,
};
use futures::stream::Stream;
use serde_json::{json, Value};
use tokio_stream::{wrappers::BroadcastStream, StreamExt};

async fn rpc(Json(body): Json<Value>) -> Json<Value> {
    let method = body["method"].as_str().unwrap_or("").to_string();
    let args = body.get("args").cloned().unwrap_or(Value::Null);
    let bg = body.get("bg").and_then(|v| v.as_str()).map(str::to_string);
    match dw_core::rpc::call_tagged(&method, args, bg).await {
        Ok(v) => Json(json!({ "ok": v })),
        Err(e) => Json(json!({ "error": e })),
    }
}

async fn events() -> Sse<impl Stream<Item = Result<Event, std::convert::Infallible>>> {
    let rx = dw_core::events::subscribe();
    let s = BroadcastStream::new(rx).filter_map(|e| e.ok()).map(|e| Ok(Event::default().data(serde_json::to_string(&e).unwrap_or_default())));
    Sse::new(s).keep_alive(KeepAlive::default())
}

#[tokio::main]
async fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    dw_registry::install();
    let port: u16 = std::env::var("DW_BRIDGE_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(1421);
    let cors = tower_http::cors::CorsLayer::new()
        .allow_origin(tower_http::cors::AllowOrigin::predicate(|o, _| {
            let o = o.as_bytes();
            o.starts_with(b"http://localhost:") || o.starts_with(b"http://127.0.0.1:")
        }))
        .allow_methods(tower_http::cors::Any)
        .allow_headers(tower_http::cors::Any);
    let app = Router::new().route("/rpc", post(rpc)).route("/events", get(events)).layer(cors);
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let l = tokio::net::TcpListener::bind(addr).await.expect("bind");
    log::info!("dw-dev bridge on http://{addr} ({} methods)", dw_core::rpc::method_names().len());
    axum::serve(l, app).await.unwrap();
}
