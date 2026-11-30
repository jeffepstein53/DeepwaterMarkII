//! Launch timings: the Rust side marks its steps (`mark("registry")`), the interface reports its own once the first page
//! is painted (`app.startup` {marks}), and one line goes to the log:
//!   [startup] first page global/overview painted 612 ms after launch (rust: registry 41, window 52; ui: …)
//! The times count from `launch()` (the top of `run()`), the interface's from the webview's navigation start, given in
//! the same clock (Unix ms) so both line up. DW_STARTUP_OUT=<file>: the same as JSON (measuring scripts).
use parking_lot::Mutex;
use serde_json::{json, Map, Value};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

static LAUNCH: OnceLock<f64> = OnceLock::new();
static MARKS: Mutex<Vec<(String, f64)>> = Mutex::new(Vec::new());

fn now_ms() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0)
}

/// The launch's clock starts (first thing in `run()`); later calls keep the first time.
pub fn launch() {
    LAUNCH.get_or_init(now_ms);
}

/// The Unix time (ms) of the launch.
pub fn launched_at() -> f64 {
    *LAUNCH.get_or_init(now_ms)
}

/// A step of the launch, in ms since `launch()`.
pub fn mark(name: &str) {
    let t = now_ms() - launched_at();
    MARKS.lock().push((name.to_string(), t));
}

/// The interface's report (`app.startup`): `marks` {name: Unix ms}, `page`. Logged once; returned for the caller.
pub fn report(page: &str, ui: &Map<String, Value>) -> Value {
    let t0 = launched_at();
    let rust: Vec<(String, f64)> = MARKS.lock().clone();
    let mut ui_rel: Vec<(String, f64)> = ui.iter().filter_map(|(k, v)| Some((k.clone(), v.as_f64()? - t0))).collect();
    ui_rel.sort_by(|a, b| a.1.total_cmp(&b.1));
    let painted = ui_rel.iter().find(|(k, _)| k == "painted").map(|(_, v)| *v).unwrap_or(f64::NAN);
    let fmt = |v: &[(String, f64)]| v.iter().map(|(k, t)| format!("{k} {t:.0}")).collect::<Vec<_>>().join(", ");
    log::info!("[startup] first page {page} painted {painted:.0} ms after launch (rust: {}; ui: {})", fmt(&rust), fmt(&ui_rel));
    let obj = |v: &[(String, f64)]| Value::Object(v.iter().map(|(k, t)| (k.clone(), json!((t * 10.0).round() / 10.0))).collect());
    let out = json!({ "page": page, "launchedAt": t0, "paintedMs": painted, "rust": obj(&rust), "ui": obj(&ui_rel) });
    if let Ok(f) = std::env::var("DW_STARTUP_OUT") {
        let _ = std::fs::write(f, serde_json::to_vec_pretty(&out).unwrap_or_default());
    }
    out
}
