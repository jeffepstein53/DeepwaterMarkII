//! Snapshots: the last result of a slow computation (the risk index, the currency strength, the technical scan, the
//! central banks' odds…), kept on disk as the very JSON its method answers, so that a page opened at launch shows it at
//! once while it is computed again in the background (the method's event then brings the new one). The background
//! daemon (dw-daemon) computes them while the app is closed: the app opens on minutes-old results, not on a blank page.
//!
//! `<cache>/snapshots/<name>.json` = {"at": RFC 3339, "data": …}, written atomically. The app and the daemon never run
//! at once (the daemon stops when the app opens), so no two writers meet.
use chrono::{DateTime, Utc};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;
use std::future::Future;
use std::path::PathBuf;
use std::sync::OnceLock;

fn valid(name: &str) -> bool {
    !name.is_empty() && name.len() <= 96 && !name.starts_with('.') && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}
fn file(name: &str) -> Option<PathBuf> {
    valid(name).then(|| crate::paths::cache("snapshots").join(format!("{name}.json")))
}

/// Keeps `v` as the snapshot `name` (a failure is logged, never fatal: the snapshot is only a head start).
pub fn save<T: Serialize + ?Sized>(name: &str, v: &T) {
    if let Some(p) = file(name) {
        save_to(&p, name, v);
    }
}
fn save_to<T: Serialize + ?Sized>(p: &std::path::Path, name: &str, v: &T) {
    let Ok(data) = serde_json::to_value(v) else { return };
    let doc = serde_json::json!({ "at": Utc::now().to_rfc3339(), "data": data });
    match serde_json::to_vec(&doc) {
        Ok(b) => {
            if let Err(e) = crate::paths::write_atomic(p, &b) {
                log::warn!("[snapshot] {name}: {e}");
            }
        }
        Err(e) => log::warn!("[snapshot] {name}: {e}"),
    }
}

/// The snapshot `name` and when it was made, if there is a readable one.
pub fn load(name: &str) -> Option<(DateTime<Utc>, Value)> {
    load_from(&file(name)?)
}
fn load_from(p: &std::path::Path) -> Option<(DateTime<Utc>, Value)> {
    let b = std::fs::read(p).ok()?;
    let mut v: Value = serde_json::from_slice(&b).ok()?;
    let at = DateTime::parse_from_rfc3339(v.get("at")?.as_str()?).ok()?.with_timezone(&Utc);
    Some((at, v.get_mut("data")?.take()))
}

/// Runs `f` in the background unless a run of the same `key` is under way (a page and a preload asking for the same
/// refresh at once start one).
pub fn refresh_once<F>(key: &str, f: F)
where
    F: Future<Output = ()> + Send + 'static,
{
    static RUNNING: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    let running = RUNNING.get_or_init(Default::default);
    if !running.lock().insert(key.to_string()) {
        return;
    }
    let key = key.to_string();
    crate::net::spawn(async move {
        struct Done(String);
        impl Drop for Done {
            fn drop(&mut self) {
                if let Some(r) = RUNNING.get() {
                    r.lock().remove(&self.0);
                }
            }
        }
        let _d = Done(key);
        f.await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_and_loads() {
        let dir = std::env::temp_dir().join(format!("dw-snap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("t-one.json");
        save_to(&p, "t-one", &serde_json::json!({ "a": [1, 2] }));
        let (at, v) = load_from(&p).unwrap();
        assert_eq!(v["a"][1], 2);
        assert!((Utc::now() - at).num_seconds() < 5);
        assert!(load_from(&dir.join("missing.json")).is_none());
        std::fs::write(dir.join("bad.json"), b"{nope").unwrap();
        assert!(load_from(&dir.join("bad.json")).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn names_stay_in_the_folder() {
        assert!(valid("risk") && valid("fxstrength-1H") && valid("technical.scan"));
        assert!(!valid("../x") && !valid("a/b") && !valid("") && !valid(".hidden"));
    }

    #[tokio::test]
    async fn one_refresh_at_a_time() {
        let n = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        for _ in 0..3 {
            let n = n.clone();
            refresh_once("t-once", async move {
                n.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            });
        }
        tokio::time::sleep(std::time::Duration::from_millis(120)).await;
        assert_eq!(n.load(std::sync::atomic::Ordering::SeqCst), 1);
        let n2 = n.clone();
        refresh_once("t-once", async move { n2.fetch_add(1, std::sync::atomic::Ordering::SeqCst); });
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        assert_eq!(n.load(std::sync::atomic::Ordering::SeqCst), 2);
    }
}
