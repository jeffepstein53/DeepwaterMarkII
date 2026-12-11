//! RPC methods of the core: settings, app info, the sources registry and switches.
use crate::{settings, sources, Registry};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Deserialize)]
struct Key {
    key: String,
}
#[derive(Deserialize)]
struct KeyValue {
    key: String,
    value: Value,
}
#[derive(Deserialize)]
struct Id {
    id: String,
}
#[derive(Deserialize)]
struct Tag {
    tag: String,
}
#[derive(Deserialize)]
struct Startup {
    #[serde(default)]
    page: String,
    #[serde(default)]
    marks: serde_json::Map<String, Value>,
}
#[derive(Deserialize)]
struct Visible {
    visible: bool,
}
#[derive(Deserialize)]
struct Switch {
    id: String,
    disabled: bool,
}
#[derive(Deserialize)]
struct ApiKey {
    name: String,
    value: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SourceRow {
    #[serde(flatten)]
    source: sources::Source,
    status: sources::Status,
    health: sources::Health,
    has_key: bool,
    sharing_hosts: Vec<String>,
}

pub fn register(r: &mut Registry) {
    // settings: the credentials (settings::is_secret: keys.*, secret.*, the Myfxbook sign-in) are never read back by the
    // interface, nor changed or erased through these generic methods (sources.setKey, the Myfxbook sign-in / sign-out)
    r.method("settings.snapshot", |_: Value| async { Ok(settings::snapshot()) });
    r.method("settings.get", |a: Key| async move {
        anyhow::ensure!(!settings::is_secret(&a.key), "keys are not read by the interface");
        Ok(settings::value(&a.key))
    });
    r.method("settings.set", |a: KeyValue| async move {
        anyhow::ensure!(!settings::is_secret(&a.key), "use sources.setKey");
        if a.value.is_null() { settings::remove(&a.key) } else { settings::set_value(&a.key, a.value) }
        Ok(())
    });
    // several at once (Options › Presets): one write of the file, the keys' events as they change
    r.method("settings.setMany", |a: Value| async move {
        let Some(m) = a.get("values").and_then(|v| v.as_object()).cloned() else { anyhow::bail!("values: an object") };
        anyhow::ensure!(!m.keys().any(|k| settings::is_secret(k)), "use sources.setKey");
        settings::set_many(m);
        Ok(())
    });
    r.method("settings.remove", |a: Key| async move {
        anyhow::ensure!(!settings::is_secret(&a.key), "use sources.setKey");
        settings::remove(&a.key);
        Ok(())
    });
    r.method("app.info", |_: Value| async {
        Ok(json!({
            "version": crate::VERSION,
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "dataDir": crate::paths::data("").display().to_string(),
            "testProfile": settings::is_test_profile(),
            "methods": crate::rpc::method_names().len(),
        }))
    });
    r.method("sources.list", |_: Value| async {
        let rows: Vec<SourceRow> = sources::all()
            .iter()
            .map(|s| SourceRow {
                source: s.clone(),
                status: sources::status(&s.id),
                health: sources::health(&s.id),
                has_key: !s.key_name.is_empty() && !settings::api_key(&s.key_name).is_empty(),
                sharing_hosts: sources::sharing_hosts(&s.id),
            })
            .collect();
        Ok(rows)
    });
    r.method("sources.status", |a: Id| async move { Ok(json!({"status": sources::status(&a.id), "health": sources::health(&a.id)})) });
    r.method("sources.setDisabled", |a: Switch| async move {
        sources::set_disabled(&a.id, a.disabled);
        Ok(())
    });
    r.method("sources.silent", |_: Value| async { Ok(sources::silent(chrono::Utc::now())) });
    // API keys: written by the interface, never read back (only whether one is set)
    r.method("sources.setKey", |a: ApiKey| async move {
        let k = format!("keys.{}", a.name);
        if a.value.trim().is_empty() { settings::remove(&k) } else { settings::set_value(&k, Value::String(a.value.trim().into())) }
        crate::events::emit("sources", json!({}));
        Ok(())
    });
    r.method("sources.hasKey", |a: Id| async move { Ok(!settings::api_key(&a.id).is_empty()) });
    // the Qt app's DW_* page hooks, from the process environment (keys and paths of the test profile excluded)
    r.method("app.env", |_: Value| async {
        let m: serde_json::Map<String, Value> = std::env::vars()
            .filter(|(k, _)| k.starts_with("DW_") && !matches!(k.as_str(), "DW_PROFILE" | "DW_CACHE_DIR"))
            .map(|(k, v)| (k, Value::String(v)))
            .collect();
        Ok(m)
    });
    // the interface's launch timings, once the first page is painted (crate::startup: one line in the log)
    r.method("app.startup", |a: Startup| async move { Ok(crate::startup::report(&a.page, &a.marks)) });
    // the window on screen or out of sight (ui/core/page.ts, from the webview's visibility): crate::lifecycle
    r.method("app.visibility", |a: Visible| async move {
        crate::lifecycle::set_visible(a.visible);
        // a phone's app going to the background may be ended without notice: what is kept in memory written now
        // (iOS also does it from the system's own notice, src-tauri/src/lib.rs)
        if cfg!(any(target_os = "ios", target_os = "android")) && !a.visible {
            tokio::task::spawn_blocking(crate::procs::save_now);
        }
        Ok(())
    });
    r.method("rpc.methods", |_: Value| async { Ok(crate::rpc::method_names()) });
    // a page opened: what was being preloaded for it goes ahead of the other pages' preloads (the Qt app's net::promote)
    r.method("net.promote", |a: Tag| async move { Ok(crate::net::promote(&a.tag)) });
}
