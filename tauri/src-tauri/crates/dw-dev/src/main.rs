//! Dev bridge. `cargo run -p dw-dev` (port DW_BRIDGE_PORT, default 1421):
//!   POST /rpc     {"method": "...", "args": {...}}  →  {"ok": value} | {"error": "text"}
//!   GET  /events  server-sent events, one `data: {"topic", "payload"}` per event
//! Loopback only, and only for the Vite dev server's page (DW_UI_PORT, default 1420: vite.config.ts) or a client
//! with no Origin (curl, node): it serves every method, keys and settings included. The interface uses it when it runs
//! outside Tauri (ui/core/ipc.ts).
use axum::{
    extract::{Json, Request, State},
    http::{header, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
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

#[derive(Clone, Copy)]
struct Ports {
    bridge: u16,
    ui: u16,
}

/// The Host a request to this bridge carries: a name other than the loopback ones is a page on another site whose name
/// was rebound to 127.0.0.1 (DNS rebinding), which the browser treats as same-origin and lets read the answers.
fn host_allowed(host: &str, bridge: u16) -> bool {
    let Some((name, port)) = host.rsplit_once(':') else { return false };
    port.parse() == Ok(bridge) && (name == "127.0.0.1" || name.eq_ignore_ascii_case("localhost"))
}

/// The pages allowed to call: the Vite dev server's, under either loopback name (tauri.conf.json's devUrl says
/// localhost, vite.config.ts and tools/shot.mjs 127.0.0.1). Any other local page (another dev server, a local file)
/// would otherwise get keys, settings and the AI.
fn origin_allowed(origin: &[u8], ui: u16) -> bool {
    origin == format!("http://127.0.0.1:{ui}").as_bytes() || origin == format!("http://localhost:{ui}").as_bytes()
}

async fn guard(State(p): State<Ports>, req: Request, next: Next) -> Response {
    let host_ok = req.headers().get(header::HOST).and_then(|h| h.to_str().ok()).is_some_and(|h| host_allowed(h, p.bridge));
    // refused outright, not only left without CORS headers: a "simple" request from another page would still run
    let origin_ok = req.headers().get(header::ORIGIN).is_none_or(|o| origin_allowed(o.as_bytes(), p.ui));
    if !host_ok || !origin_ok {
        log::warn!("[dev] refused a request (Host {:?}, Origin {:?})", req.headers().get(header::HOST), req.headers().get(header::ORIGIN));
        return StatusCode::FORBIDDEN.into_response();
    }
    next.run(req).await
}

fn env_port(name: &str, default: u16) -> u16 {
    std::env::var(name).ok().and_then(|p| p.parse().ok()).unwrap_or(default)
}

#[tokio::main]
async fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    dw_registry::install();
    // the ports tools/shot.mjs and vite.config.ts use (several worktrees at once: both set)
    let ports = Ports { bridge: env_port("DW_BRIDGE_PORT", 1421), ui: env_port("DW_UI_PORT", 1420) };
    let port = ports.bridge;
    let cors = tower_http::cors::CorsLayer::new()
        .allow_origin(tower_http::cors::AllowOrigin::predicate(move |o, _| origin_allowed(o.as_bytes(), ports.ui)))
        .allow_methods(tower_http::cors::Any)
        .allow_headers(tower_http::cors::Any);
    let app = Router::new()
        .route("/rpc", post(rpc))
        .route("/events", get(events))
        .layer(cors)
        .layer(axum::middleware::from_fn_with_state(ports, guard));
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let l = tokio::net::TcpListener::bind(addr).await.expect("bind");
    log::info!("dw-dev bridge on http://{addr} ({} methods)", dw_core::rpc::method_names().len());
    axum::serve(l, app).await.unwrap();
}

#[cfg(test)]
mod tests {
    use super::{host_allowed, origin_allowed};

    #[test]
    fn only_loopback_hosts_on_the_bridge_port() {
        assert!(host_allowed("127.0.0.1:1421", 1421));
        assert!(host_allowed("localhost:1421", 1421));
        assert!(host_allowed("LocalHost:1421", 1421));
        assert!(!host_allowed("127.0.0.1:1422", 1421));
        assert!(!host_allowed("127.0.0.1", 1421));
        assert!(!host_allowed("evil.example:1421", 1421));
        assert!(!host_allowed("localhost.evil.example:1421", 1421));
    }

    #[test]
    fn only_the_vite_page_as_origin() {
        assert!(origin_allowed(b"http://127.0.0.1:1420", 1420));
        assert!(origin_allowed(b"http://localhost:1420", 1420));
        assert!(!origin_allowed(b"http://localhost:3000", 1420));
        assert!(!origin_allowed(b"http://127.0.0.1:14200", 1420));
        assert!(!origin_allowed(b"null", 1420));
        assert!(!origin_allowed(b"http://evil.example", 1420));
    }
}
