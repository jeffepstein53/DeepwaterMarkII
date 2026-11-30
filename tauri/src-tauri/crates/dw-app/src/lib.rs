//! App services (the Qt app's src/app): the data watchdog (header ⚠, Sources › Data Sources), alerts (system
//! notifications through the shell), the daily backup, updates (GitHub releases + ntfy), and data kept fresh in the
//! background. RPC methods `checks.*`, `alerts.*`, `backup.*`, `update.*`, `background.*` (ui/api/app.ts).
pub mod alerts;
pub mod audit;
pub mod backup;
pub mod updater;
pub mod watchdog;
#[cfg(windows)]
mod winnotify;

use dw_core::Registry;
use serde::Deserialize;
use serde_json::{json, Value};

/// The quotes kept warm while no page shows them (the Qt app's Background::coreSymbols).
pub fn core_symbols() -> Vec<String> {
    ["EURUSD", "GBPUSD", "USDJPY", "USDCHF", "AUDUSD", "USDCAD", "NZDUSD", "EURJPY", "GBPJPY", "EURGBP", "SPX", "NDX", "VIX", "DXY", "DAX",
        "FTSE", "NIKKEI", "XAUUSD", "XAGUSD", "BRENT", "CL", "BTCUSD", "ETHUSD", "US10Y"]
        .iter()
        .filter(|s| dw_market::instruments::find(s).is_some()) // a symbol this build does not know is left out
        .map(|s| s.to_string())
        .collect()
}

/// Settings key `data.keepFresh`, on by default (Options › Data).
pub fn keep_fresh() -> bool {
    dw_core::settings::bool("data.keepFresh", true)
}

// Keeps the data warm while the page that shows it is not on screen (the Qt app's app/Background, Options › Data, on by
// default). It never goes faster than a source's own pace, it only keeps those paces running when no page is shown:
//   - the ~24 main quotes asked again every minute when older than 55 s (a shown page polls its own every 20 s),
//   - the news feed kept active (each source at its own pace; the calendar's actuals run all the time in dw-news),
//   - the risk sentiment inputs reloaded when older than 15 min, the central banks' loader following its own paces.
// The other domains are reached through their RPC methods (no compile-time link); the `background` event ({on}) tells
// any other service that keeps its own pace.
const OWNER: &str = "app.background";
const RISK_EVERY_SEC: i64 = 15 * 60;
static BACKGROUND_STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) async fn optional(method: &str, args: Value) -> Option<Value> {
    if !dw_core::rpc::method_names().iter().any(|m| m == method) {
        return None;
    }
    dw_core::rpc::call(method, args).await.ok()
}

/// Starts or stops the work at once (the start, a change of the setting).
async fn background_apply() {
    let on = keep_fresh();
    optional("feed.setActive", json!({ "owner": OWNER, "active": on })).await;
    dw_core::events::emit("background", json!({ "on": on }));
    if on {
        background_tick().await;
    }
}

async fn background_tick() {
    if !keep_fresh() {
        return;
    }
    // not "urgent": it must not queue ahead of a page
    dw_market::quotes::refresh_stale_with(&core_symbols(), 55_000, false).await;
    // the risk index: reloaded when its inputs are older than 15 min (a load in progress is shared, not doubled)
    let updated = optional("risk.current", Value::Null).await.and_then(|r| r.get("updated").and_then(|u| u.as_str()).map(str::to_string));
    let age = updated
        .and_then(|u| chrono::DateTime::parse_from_rfc3339(&u).ok())
        .map(|t| (chrono::Utc::now() - t.with_timezone(&chrono::Utc)).num_seconds())
        .unwrap_or(i64::MAX);
    if age > RISK_EVERY_SEC {
        tokio::spawn(async { optional("risk.index", json!({ "ttl": RISK_EVERY_SEC })).await });
    }
    // the central banks: each of their series has its own pace inside (not the whole list built and thrown away)
    optional("centralbanks.ensure", Value::Null).await;
    dw_core::events::emit("background", json!({ "on": true }));
}

fn background_start() {
    if BACKGROUND_STARTED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    tokio::spawn(async {
        background_apply().await;
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(60));
        tick.tick().await; // the first tick is immediate: background_apply did it
        loop {
            tick.tick().await;
            background_tick().await;
        }
    });
}

#[derive(Deserialize)]
struct On {
    on: bool,
}
#[derive(Deserialize)]
struct KindOn {
    kind: String,
    on: bool,
}

pub fn register(r: &mut Registry) {
    updater::register_sources(r);
    updater::on_launch(); // --update-failed (Windows): the update window opens with the reason
    #[cfg(windows)]
    r.on_quit(winnotify::remove); // the notification-area icon goes with the app
    r.on_start(|| {
        // 2.5.0: the Myfxbook address and session an older version left in clear are sealed by Windows at launch, not only
        // once a Myfxbook page is opened (settings::secret_value seals on its first reading; nothing is logged)
        for k in ["positioning.myfxbookEmail", "positioning.myfxbookSession"] {
            let _ = dw_core::settings::secret_value(k);
        }
        // not during the audits, which measure pages (the Qt app's main.cpp)
        if std::env::var_os("DW_AUDIT").is_none() {
            updater::start();
        }
        // after the first page and the launch's requests (the Qt app's main.cpp: 20 s)
        let quiet = std::env::var("DW_NO_SERVICES").is_ok();
        if !quiet {
            tokio::spawn(async {
                tokio::time::sleep(std::time::Duration::from_secs(20)).await;
                background_start();
                alerts::start();
                watchdog::start();
                backup::start();
            });
        }
    });

    // ---- data check
    r.method("checks.issues", |_: Value| async { Ok(watchdog::issues()) });
    r.method("checks.look", |_: Value| async {
        watchdog::look().await;
        Ok(watchdog::issues())
    });
    // the key figures compared by the economy domain (`checks.items` / `checks.summary` when registered)
    r.method("checks.figures", |_: Value| async {
        let names = dw_core::rpc::method_names();
        let has = |m: &str| names.iter().any(|x| x == m);
        if !has("checks.items") {
            return Ok(json!({ "available": false, "items": [], "summary": null }));
        }
        let items = dw_core::rpc::call("checks.items", Value::Null).await.unwrap_or(Value::Array(vec![]));
        let summary = if has("checks.summary") { dw_core::rpc::call("checks.summary", Value::Null).await.unwrap_or(Value::Null) } else { Value::Null };
        Ok(json!({ "available": true, "items": items, "summary": summary }))
    });

    // ---- alerts
    r.method("alerts.get", |_: Value| async {
        Ok(json!({ "results": alerts::on(alerts::Kind::Results), "problems": alerts::on(alerts::Kind::Problems), "sound": alerts::on(alerts::Kind::Sound) }))
    });
    r.method("alerts.set", |a: KindOn| async move {
        let key = match a.kind.as_str() {
            "results" => "alerts.results",
            "problems" => "alerts.problems",
            "sound" => "alerts.sound",
            _ => anyhow::bail!("unknown alert kind"),
        };
        dw_core::settings::set_value(key, json!(a.on));
        Ok(())
    });
    r.method("alerts.try", |_: Value| async {
        alerts::try_one();
        Ok(())
    });

    // ---- backup
    r.method("backup.status", |_: Value| async { Ok(backup::status()) });
    r.method("backup.run", |_: Value| async {
        backup::run_now();
        Ok(backup::status())
    });
    r.method("backup.folder", |_: Value| async {
        let f = backup::folder();
        let _ = std::fs::create_dir_all(&f);
        Ok(f.display().to_string())
    });

    // ---- updates
    r.method("update.status", |_: Value| async { Ok(updater::status()) });
    r.method("update.check", |_: Value| async {
        tokio::spawn(updater::check());
        Ok(())
    });
    r.method("update.install", |_: Value| async {
        tokio::spawn(updater::install());
        Ok(())
    });

    // ---- background
    r.method("background.get", |_: Value| async { Ok(keep_fresh()) });
    r.method("background.set", |a: On| async move {
        dw_core::settings::set_value("data.keepFresh", json!(a.on));
        if BACKGROUND_STARTED.load(std::sync::atomic::Ordering::SeqCst) {
            background_apply().await; // started or stopped at once (the Qt app's Background::setEnabled)
        }
        Ok(())
    });

    // ---- the window's self-test (DW_SELFTEST=1 in a test profile, or `--selftest file`): what the browser bridge
    // cannot check (the rpc command and dw-event events in the webview, the plugins' permissions, the menu, the
    // children killed on quit) and this platform's engines (the Qt app's app/SelfTest: a PDF written, read back by
    // the PDF reader, its page read by the OCR). The interface pings (an event comes back), then reports; the report
    // goes to the --selftest file (else <data>/selftest.json) and the app quits (src-tauri/src/lib.rs listens to
    // `app.selftest.done` {ok}).
    r.method("app.selftest.ping", |a: Value| async move {
        dw_core::events::emit("app.selftest", json!({ "nonce": a.get("nonce").cloned().unwrap_or(Value::Null) }));
        Ok(())
    });
    r.method("app.selftest.report", |a: Value| async move {
        let out = std::env::var("DW_SELFTEST_OUT").ok().filter(|f| !f.is_empty());
        if out.is_none() && (!dw_core::settings::is_test_profile() || std::env::var_os("DW_SELFTEST").is_none()) {
            anyhow::bail!("self-test only with --selftest, or in a test profile with DW_SELFTEST");
        }
        let f = out.map(std::path::PathBuf::from).unwrap_or_else(|| dw_core::paths::data("").join("selftest.json"));
        dw_core::paths::write_atomic(&f, &serde_json::to_vec_pretty(&a)?)?;
        let ok = a.get("ok").and_then(|v| v.as_bool()).unwrap_or(true);
        log::info!("[selftest] {} ({})", if ok { "ok" } else { "FAILED" }, f.display());
        dw_core::events::emit("app.selftest.done", json!({ "file": f.display().to_string(), "ok": ok }));
        Ok(f.display().to_string())
    });
    // the on-device OCR the RBA / RBNZ pictures use (dw-economy ocr), on a page the interface rendered with pdf.js
    r.method("app.selftest.ocr", |a: audit::Png| async move { audit::ocr(a).await });

    // ---- the audits (--layout-audit, --perf-audit: ui/shell/audit.ts drives them): their files, the process's cost
    r.method("app.audit.write", |a: audit::Write| async move { audit::write(a) });
    r.method("app.audit.process", |_: Value| async { Ok(audit::process()) });
    r.method("app.audit.done", |_: Value| async {
        dw_core::events::emit("app.audit.done", json!({}));
        Ok(())
    });

    // ---- notifications from the interface or another service (shown by the app shell)
    r.method("app.notify", |a: Value| async move {
        let s = |k: &str| a.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
        alerts::send(&s("title"), &s("body"), &s("page"), a.get("warning").and_then(|v| v.as_bool()).unwrap_or(false));
        Ok(())
    });
}

/// Tests run in a test profile: never the user's files.
#[cfg(test)]
pub(crate) fn test_profile() {
    static O: std::sync::Once = std::sync::Once::new();
    O.call_once(|| {
        let d = std::env::temp_dir().join(format!("dw-app-tests-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        std::env::set_var("DW_PROFILE", &d);
    });
}
