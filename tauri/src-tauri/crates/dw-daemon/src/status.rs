//! `<data>/daemon-status.json`: what the daemon did last (Options › Data shows it). Written at its start and stop,
//! after a phone's pass, and otherwise at most every 5 minutes (not a disk write for each job).
use chrono::{DateTime, Utc};
use parking_lot::Mutex;
use serde_json::{json, Map, Value};
use std::time::{Duration, Instant};

struct St {
    v: Map<String, Value>,
    saved: Option<Instant>,
}
fn st() -> &'static Mutex<St> {
    static S: std::sync::OnceLock<Mutex<St>> = std::sync::OnceLock::new();
    S.get_or_init(|| Mutex::new(St { v: read().as_object().cloned().unwrap_or_default(), saved: None }))
}
fn file() -> std::path::PathBuf {
    dw_core::paths::data("").join("daemon-status.json")
}
fn now() -> Value {
    json!(Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}
fn save(s: &mut St) {
    s.saved = Some(Instant::now());
    let _ = dw_core::paths::write_atomic(&file(), &serde_json::to_vec_pretty(&s.v).unwrap_or_default());
}
fn save_soon(s: &mut St) {
    if s.saved.map(|t| t.elapsed() >= Duration::from_secs(300)).unwrap_or(true) {
        save(s);
    }
}

/// The file as last written (null when the daemon never ran).
pub fn read() -> Value {
    std::fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null)
}

/// The desktop daemon started.
pub fn started() {
    let mut s = st().lock();
    s.v.insert("pid".into(), json!(std::process::id()));
    s.v.insert("started".into(), now());
    s.v.insert("running".into(), json!(true));
    s.v.remove("standby");
    s.v.remove("stopped");
    s.v.remove("reason");
    save(&mut s);
}

/// The desktop daemon waits for the app to close.
pub fn standby() {
    let mut s = st().lock();
    s.v.insert("pid".into(), json!(std::process::id()));
    s.v.insert("running".into(), json!(false));
    s.v.insert("standby".into(), json!(true));
    save(&mut s);
}

/// The desktop daemon stopped (the app opened…).
pub fn stopped(reason: &str) {
    let mut s = st().lock();
    s.v.insert("running".into(), json!(false));
    s.v.insert("stopped".into(), now());
    s.v.insert("reason".into(), json!(reason));
    save(&mut s);
}

/// One job ran (a refresh of the banks, the risk index…).
pub fn job(name: &str, ok: bool, took: Duration) {
    let mut s = st().lock();
    let jobs = s.v.entry("jobs").or_insert_with(|| json!({}));
    if let Some(m) = jobs.as_object_mut() {
        m.insert(name.into(), json!({ "at": now(), "ok": ok, "ms": took.as_millis() as u64 }));
    }
    s.v.insert("last".into(), now());
    save_soon(&mut s);
}

/// A phone's background pass ended.
pub fn pass(ok: bool, took: Duration) {
    let mut s = st().lock();
    s.v.insert("pass".into(), json!({ "at": now(), "ok": ok, "ms": took.as_millis() as u64 }));
    s.v.insert("last".into(), now());
    save(&mut s);
}

/// When the daemon last refreshed anything.
pub fn last() -> Option<DateTime<Utc>> {
    read().get("last").and_then(|v| v.as_str()).and_then(|t| DateTime::parse_from_rfc3339(t).ok()).map(|t| t.with_timezone(&Utc))
}
