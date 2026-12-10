//! The Tauri app: one command `rpc` reaching the registry (crates/dw-registry), events forwarded to the window as
//! `dw-event`. Pages and services never add commands here: they register methods in their own crate.
//!
//! Besides, the window itself (the Qt app's main.cpp and MainWindow):
//! - one Deepwater per data folder: a lock file `<data>/instance.lock` (the Qt app's app/SingleInstance); a second one
//!   says so and ends. A test profile (DW_PROFILE) has its own folder; the audits are left alone.
//! - the macOS menu bar: Deepwater › Settings… (Cmd+,), Edit (the text fields' shortcuts), View › Split view (Cmd+B) /
//!   Zoom in / Zoom out / Actual size (Cmd+= / Cmd+- / Cmd+0), Help › Deepwater documentation (F1). Its items reach the
//!   interface as the event `app.menu` {id}; elsewhere the interface's own keyboard shortcuts do the same (no menu bar in
//!   the window). Those keys are the defaults: the interface gives the items the user's own (Options › Keymap,
//!   ui/shell/keymap.ts) with the `menu_keys` command. Deepwater › Quit (Cmd+Q) quits, except while the window is split in two panes (the interface says so
//!   with the `split_view` command): it then closes the focused pane (`app.menu` {id: "close-pane"}, ui/App.tsx).
//! - a click on a system notification brings the window forward and opens the notification's page (event
//!   `app.notification.clicked` {page}; the Qt app's Alerts::openRequested).
//! - at quit: the children are killed, the quit hooks run, the MCP connection file is removed when it is this
//!   process's (another Deepwater may have written it since).
//! - the log on stderr (`RUST_LOG` filters it; info by default, as the Qt app's qInfo).
//! - dev flags (unknown ones are ignored): --page tab/sub, --lang en|fr, --theme id (saved, like the Options dialog),
//!   --size WxH (below 640x480 the minimum is lifted, to see the phone layout), --options, --updates,
//!   --help-page chapter[#section], --help-search text, --goto tab/sub [--goto-at ms], --quit-after ms. The interface
//!   opens the asked window from DW_SHELL_OPEN.
//!   --selftest file.json: the window's plumbing and this platform's engines (pdf.js, OCR), checked end to end for CI
//!   (ui/shell/selftest.ts), the result written to the file, then the app quits (exit code 1 when a check fails).
//!   --layout-audit dir [--audit-sizes WxH,…] [--audit-pages a/b,…] [--audit-load ms]: every page alone at each size,
//!   <dir>/report.txt (MIN, CUT, TEXT, HSCROLL: ui/shell/audit.ts); --perf-audit dir [--perf-load ms] [--perf-idle ms]
//!   [--audit-pages …]: <dir>/perf.tsv + report.txt. Use with DW_PROFILE. Services and preloads stay off.
//!   --complete-ml-references: no window; references added to older ML runs (dw-ml), then quit (main.rs).
use tauri::Manager;

/// `bg`: the page a hidden preload makes this call for (its requests wait behind the others until it is opened).
#[tauri::command]
async fn rpc(method: String, args: Option<serde_json::Value>, bg: Option<String>) -> Result<serde_json::Value, String> {
    dw_core::rpc::call_tagged(&method, args.unwrap_or(serde_json::Value::Null), bg).await
}

/// The window split in two panes (ui/App.tsx): the menu's Quit (Cmd+Q) closes the focused pane instead of quitting.
static SPLIT_VIEW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[tauri::command]
fn split_view(on: bool) {
    SPLIT_VIEW.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The macOS menu items that run a keymap action (ui/shell/keymap.ts), by id: their shortcut follows the keymap.
#[cfg(target_os = "macos")]
static MENU_ITEMS: std::sync::OnceLock<std::collections::HashMap<String, tauri::menu::MenuItem<tauri::Wry>>> = std::sync::OnceLock::new();

/// The keys of the menu's items, from the keymap (Options › Keymap): {item id: accelerator or null}. Null lifts it (none,
/// or Options recording a new key). Elsewhere (no menu bar) nothing to do.
#[tauri::command]
fn menu_keys(keys: std::collections::HashMap<String, Option<String>>) {
    #[cfg(target_os = "macos")]
    if let Some(items) = MENU_ITEMS.get() {
        for (id, accel) in keys {
            let Some(item) = items.get(&id) else { continue };
            if let Err(e) = item.set_accelerator(accel.as_deref()) {
                log::warn!("[menu] {id}: {accel:?}: {e}");
                let _ = item.set_accelerator(None::<&str>);
            }
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = keys;
}

/// Opens one of the folders Deepwater shows in Finder / Explorer (backups, AI models, ML runs, the bridge sources it
/// saved) or a bank-research PDF from its cache in the default viewer. The page has no `opener:allow-open-path`: a
/// script running in it could otherwise write a `.command` / `.app` / `.exe` and open it. Here:
/// - a folder inside Deepwater's data or cache folder, its backup folder, or a "Deepwater bridge" folder it exported,
///   is opened (never a macOS package: a folder named with an extension, such as `.app`, or holding `Contents/Info.plist`);
/// - a `.pdf` file in the bank-research cache is opened;
/// - anything else that exists is only revealed (shown selected in its folder: nothing is launched).
#[tauri::command]
async fn open_path(app: tauri::AppHandle, path: String) -> Result<(), String> {
    #[cfg(desktop)]
    {
        use tauri_plugin_opener::OpenerExt;
        let real = std::path::Path::new(&path).canonicalize().map_err(|e| format!("{path}: {e}"))?;
        let backups = dw_core::rpc::call_tagged("backup.folder", serde_json::Value::Null, None)
            .await
            .ok()
            .and_then(|v| v.as_str().map(std::path::PathBuf::from));
        let folders = [Some(dw_core::paths::data("")), Some(dw_core::paths::cache("")), backups];
        let open = opens(&real, &folders.into_iter().flatten().collect::<Vec<_>>(), &dw_core::paths::cache("banks/pdf"));
        let mut shown = real.to_string_lossy().into_owned();
        // Windows: canonicalize gives `\\?\C:\…`, which Explorer does not take; the plain drive path (a UNC one stays)
        if cfg!(windows) && shown.starts_with(r"\\?\") && shown.as_bytes().get(5) == Some(&b':') {
            shown.drain(..4);
        }
        if open {
            app.opener().open_path(shown, None::<&str>).map_err(|e| e.to_string())
        } else {
            log::info!("[open] {shown}: revealed, not opened (outside the folders Deepwater opens)");
            app.opener().reveal_item_in_dir(&real).map_err(|e| e.to_string())
        }
    }
    #[cfg(mobile)]
    {
        let _ = (app, path);
        Err("no folder to open on this device".into())
    }
}

/// `open_path`'s rule for a canonical path: true to open it, false to only reveal it. A folder inside one of `folders`,
/// or named "Deepwater bridge", and no package; or a `.pdf` file inside `pdfs`.
#[cfg_attr(mobile, allow(dead_code))]
fn opens(real: &std::path::Path, folders: &[std::path::PathBuf], pdfs: &std::path::Path) -> bool {
    let Ok(meta) = std::fs::metadata(real) else { return false };
    let inside = |root: &std::path::Path| root.canonicalize().map(|r| real.starts_with(r)).unwrap_or(false);
    if meta.is_dir() {
        let package = (cfg!(target_os = "macos") && real.extension().is_some()) || real.join("Contents").join("Info.plist").exists();
        let bridge = real.file_name().map(|n| n == "Deepwater bridge").unwrap_or(false);
        !package && (bridge || folders.iter().any(|f| inside(f)))
    } else {
        let pdf = real.extension().map(|e| e.eq_ignore_ascii_case("pdf")).unwrap_or(false);
        meta.is_file() && pdf && inside(pdfs)
    }
}

#[cfg(test)]
mod tests {
    use super::opens;

    #[test]
    fn opens_only_deepwater_folders_and_cached_pdfs() {
        let t = std::env::temp_dir().join(format!("dw-open-path-{}", std::process::id()));
        let data = t.join("data");
        let pdfs = data.join("cache").join("banks").join("pdf");
        let other = t.join("elsewhere");
        for d in [&data.join("ml").join("runs").join("r1"), &pdfs, &other.join("Deepwater bridge"), &data.join("X.app").join("Contents"), &data.join("plain").join("Contents")] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(data.join("plain").join("Contents").join("Info.plist"), "").unwrap();
        std::fs::write(pdfs.join("a.pdf"), "%PDF").unwrap();
        std::fs::write(pdfs.join("a.command"), "#!/bin/sh").unwrap();
        std::fs::write(other.join("b.pdf"), "%PDF").unwrap();
        let c = |p: std::path::PathBuf| p.canonicalize().unwrap();
        let folders = [data.clone()];
        let yes = |p: std::path::PathBuf| assert!(opens(&c(p.clone()), &folders, &pdfs), "{} should open", p.display());
        let no = |p: std::path::PathBuf| assert!(!opens(&c(p.clone()), &folders, &pdfs), "{} should only be revealed", p.display());
        yes(data.clone());
        yes(data.join("ml").join("runs").join("r1"));
        yes(other.join("Deepwater bridge"));
        yes(pdfs.join("a.pdf"));
        no(other.clone());
        no(pdfs.join("a.command"));
        no(other.join("b.pdf"));
        no(data.join("plain"));
        if cfg!(target_os = "macos") {
            no(data.join("X.app"));
        }
        #[cfg(unix)]
        {
            // a link named .pdf to a script: its target is what counts
            std::os::unix::fs::symlink(pdfs.join("a.command"), pdfs.join("link.pdf")).unwrap();
            no(pdfs.join("link.pdf"));
        }
        let _ = std::fs::remove_dir_all(&t);
    }
}

struct Flags {
    size: Option<(f64, f64)>,
    quit_after: Option<u64>,
    /// --selftest: the file the report goes to.
    selftest: Option<String>,
    /// --layout-audit / --perf-audit: the audits measure each page alone (no preload, no services, no instance lock).
    audit: bool,
    /// The smallest size an audit asks for (the window's minimum is lifted below 640x480).
    audit_min: Option<(f64, f64)>,
}

fn flag(args: &[String], name: &str) -> Option<String> {
    let i = args.iter().position(|a| a == name)?;
    args.get(i + 1).cloned()
}

fn size_of(s: &str) -> Option<(f64, f64)> {
    let (w, h) = s.trim().split_once('x')?;
    Some((w.parse().ok()?, h.parse().ok()?))
}

/// An absolute path for a flag's file or folder (the interface writes it through Rust, which may run elsewhere).
fn absolute(p: &str) -> String {
    std::path::absolute(p).map(|a| a.display().to_string()).unwrap_or_else(|_| p.to_string())
}

/// The dev flags that act before the window shows (settings, env) or tell the interface what to open. Read before the
/// registry is installed: the services read the env (DW_NO_SERVICES, DW_AUDIT) when they start.
fn read_flags(args: &[String]) -> Flags {
    let args = args.to_vec();
    let mut audit = false;
    let mut audit_min = None;
    if let Some(dir) = flag(&args, "--layout-audit") {
        audit = true;
        let sizes = flag(&args, "--audit-sizes").unwrap_or_else(|| "1024x600,1280x720,1440x900,1728x1052".into());
        audit_min = sizes.split(',').filter_map(size_of).reduce(|a, b| (a.0.min(b.0), a.1.min(b.1)));
        std::env::set_var("DW_LAYOUT_AUDIT", absolute(&dir));
        std::env::set_var("DW_AUDIT_SIZES", sizes);
        std::env::set_var("DW_AUDIT_LOAD", flag(&args, "--audit-load").unwrap_or_else(|| "5000".into()));
    }
    if let Some(dir) = flag(&args, "--perf-audit") {
        audit = true;
        std::env::set_var("DW_PERF_AUDIT", absolute(&dir));
        std::env::set_var("DW_PERF_LOAD", flag(&args, "--perf-load").unwrap_or_else(|| "6000".into()));
        std::env::set_var("DW_PERF_IDLE", flag(&args, "--perf-idle").unwrap_or_else(|| "8000".into()));
    }
    if audit {
        if let Some(p) = flag(&args, "--audit-pages") {
            std::env::set_var("DW_AUDIT_PAGES", p);
        }
        std::env::set_var("DW_AUDIT", "1");
        std::env::set_var("DW_NO_SERVICES", "1");
        std::env::set_var("DW_NO_PRELOAD", "1");
    }
    let selftest = flag(&args, "--selftest").map(|f| absolute(&f));
    if let Some(f) = &selftest {
        std::env::set_var("DW_SELFTEST", "1");
        std::env::set_var("DW_SELFTEST_OUT", f);
        std::env::set_var("DW_NO_PRELOAD", "1");
    }
    if let Some(p) = flag(&args, "--page") {
        dw_core::settings::set_value("ui.page", serde_json::json!(p));
    }
    if let Some(l) = flag(&args, "--lang") {
        dw_core::settings::set_value("ui.language", serde_json::json!(if l == "fr" { "fr" } else { "en" }));
    }
    if let Some(t) = flag(&args, "--theme") {
        dw_core::settings::set_value("ui.theme", serde_json::json!(t));
    }
    let open = if args.iter().any(|a| a == "--options") {
        Some("options".to_string())
    } else if args.iter().any(|a| a == "--updates") {
        Some("updates".to_string())
    } else {
        flag(&args, "--help-page").map(|h| format!("help:{h}"))
    };
    if let Some(o) = open {
        std::env::set_var("DW_SHELL_OPEN", o);
    }
    if let Some(q) = flag(&args, "--help-search") {
        std::env::set_var("DW_HELP_SEARCH", q);
    }
    // --goto tab/sub [--goto-at ms]: that page later (what a visit finds after the background preloads)
    if let Some(g) = flag(&args, "--goto") {
        std::env::set_var("DW_GOTO", g);
        std::env::set_var("DW_GOTO_AT", flag(&args, "--goto-at").unwrap_or_else(|| "5000".into()));
    }
    let size = flag(&args, "--size").and_then(|s| size_of(&s));
    let quit_after = flag(&args, "--quit-after").and_then(|v| v.parse().ok());
    Flags { size, quit_after, selftest, audit, audit_min }
}

/// The lock of this data folder, or None when another Deepwater holds it (kept until the process ends: however it ends,
/// the next Deepwater finds it free).
fn acquire_instance() -> Option<std::fs::File> {
    let path = dw_core::paths::instance_lock();
    let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&path).ok()?;
    // up to 1.5 s for a Deepwater that is just ending to let go (the Qt app's acquire(dataDir, 1500))
    let until = std::time::Instant::now() + std::time::Duration::from_millis(1500);
    loop {
        match f.try_lock() {
            Ok(()) => return Some(f),
            Err(std::fs::TryLockError::WouldBlock) if std::time::Instant::now() < until => std::thread::sleep(std::time::Duration::from_millis(100)),
            Err(std::fs::TryLockError::WouldBlock) => return None,
            Err(_) => return Some(f), // a file system without locks: open anyway (the Qt app's behaviour on a lock error)
        }
    }
}

#[cfg(target_os = "macos")]
fn menu(app: &tauri::App) -> tauri::Result<()> {
    use dw_core::i18n::tr;
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
    // the keymap's items (their keys follow Options › Keymap: menu_keys); these are the defaults until the window says
    let item = |id: &str, text: String, key: &str| MenuItem::with_id(app, id, text, true, Some(key));
    let settings = item("settings", tr("options", "Settings…"), "CmdOrCtrl+,")?;
    let quit = item("quit", tr("options", "Quit Deepwater"), "CmdOrCtrl+Q")?;
    let split = item("split", tr("options", "Split view"), "CmdOrCtrl+B")?;
    let zoom_in = item("zoom-in", tr("options", "Zoom in"), "CmdOrCtrl+=")?;
    let zoom_out = item("zoom-out", tr("options", "Zoom out"), "CmdOrCtrl+-")?;
    let zoom_reset = item("zoom-reset", tr("options", "Actual size"), "CmdOrCtrl+0")?;
    let help_item = item("help", tr("help", "Deepwater documentation"), "F1")?;
    // ⌘M opens the Claude window (keymap action "claude"): Minimize stays in the menu, without a key
    let claude = item("claude", tr("keymap", "Claude window (chat)"), "CmdOrCtrl+M")?;
    let minimize = MenuItem::with_id(app, "minimize", tr("options", "Minimize"), true, None::<&str>)?;
    let sep = || PredefinedMenuItem::separator(app);
    let app_menu = Submenu::with_items(app, "Deepwater", true, &[
        &PredefinedMenuItem::about(app, None, None)?, &sep()?, &settings, &sep()?, &PredefinedMenuItem::services(app, None)?, &sep()?,
        &PredefinedMenuItem::hide(app, None)?, &PredefinedMenuItem::hide_others(app, None)?, &PredefinedMenuItem::show_all(app, None)?, &sep()?,
        &quit,
    ])?;
    let edit = Submenu::with_items(app, "Edit", true, &[
        &PredefinedMenuItem::undo(app, None)?, &PredefinedMenuItem::redo(app, None)?, &sep()?, &PredefinedMenuItem::cut(app, None)?,
        &PredefinedMenuItem::copy(app, None)?, &PredefinedMenuItem::paste(app, None)?, &PredefinedMenuItem::select_all(app, None)?,
    ])?;
    let view = Submenu::with_items(app, tr("options", "View"), true, &[
        &split, &sep()?, &zoom_in, &zoom_out, &zoom_reset,
        &sep()?, &PredefinedMenuItem::fullscreen(app, None)?,
    ])?;
    let window = Submenu::with_items(app, "Window", true, &[&claude, &sep()?, &minimize, &PredefinedMenuItem::maximize(app, None)?])?;
    let help = Submenu::with_items(app, tr("help", "Help"), true, &[&help_item])?;
    let _ = MENU_ITEMS.set(
        [settings.clone(), quit.clone(), split.clone(), zoom_in.clone(), zoom_out.clone(), zoom_reset.clone(), help_item.clone(), claude.clone()]
            .into_iter()
            .map(|i| (i.id().0.clone(), i))
            .collect(),
    );
    app.set_menu(Menu::with_items(app, &[&app_menu, &edit, &view, &window, &help])?)?;
    app.on_menu_event(|app, e| {
        // Quit: the normal exit (children killed, quit hooks run), or the split view's focused pane closed
        if e.id().0 == "quit" && !SPLIT_VIEW.load(std::sync::atomic::Ordering::Relaxed) {
            app.exit(0);
            return;
        }
        if e.id().0 == "minimize" {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.minimize();
            }
            return;
        }
        let id = if e.id().0 == "quit" { "close-pane" } else { e.id().0.as_str() };
        dw_core::events::emit("app.menu", serde_json::json!({ "id": id }));
    });
    Ok(())
}

/// The window's self-test (DW_SELFTEST=1 in a test profile, or --selftest file): a tracked child process (it must be
/// gone once the app has quit), the menu's state and the window's for the interface's report (ShellLayer: `app.env`
/// hands it the DW_SELFTEST_* values), then the app quits when the report is written (`app.selftest.done` {ok}),
/// through the normal exit (children killed, quit hooks run): exit code 1 when --selftest found a check failing.
fn selftest(app: &tauri::App, strict: bool) {
    #[cfg(unix)]
    if let Ok(child) = std::process::Command::new("sleep").arg("600").spawn() {
        std::env::set_var("DW_SELFTEST_CHILD", child.id().to_string());
        std::mem::forget(dw_core::procs::track(Some(child.id())));
        std::mem::forget(child);
    }
    #[cfg(target_os = "macos")]
    std::env::set_var("DW_SELFTEST_MENU", app.handle().menu().map(|m| m.items().map(|i| i.len()).unwrap_or(0)).unwrap_or(0).to_string());
    if let Some(w) = app.get_webview_window("main") {
        std::env::set_var("DW_SELFTEST_WINDOW", w.inner_size().map(|s| format!("{}x{}", s.width, s.height)).unwrap_or_default());
    }
    let handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        let mut rx = dw_core::events::subscribe();
        // a burst of events (Lagged) skips some, it does not end the wait
        loop {
            let e = match rx.recv().await {
                Ok(e) => e,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => break,
            };
            if e.topic == "app.selftest.done" {
                let ok = e.payload.get("ok").and_then(|v| v.as_bool()).unwrap_or(true);
                tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                handle.exit(if strict && !ok { 1 } else { 0 });
                break;
            }
        }
    });
}

/// The audits end by `app.audit.done`: the app quits.
fn quit_when_audited(app: &tauri::App) {
    let handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        let mut rx = dw_core::events::subscribe();
        loop {
            let e = match rx.recv().await {
                Ok(e) => e,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => break,
            };
            if e.topic == "app.audit.done" {
                tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                handle.exit(0);
                break;
            }
        }
    });
}

/// A click on a notification (tauri-plugin-notification reports it on macOS, Windows and Linux, and on mobile): the
/// window comes forward and the interface opens the notification's page (`extra.page`, set by ui/shell/notify.ts).
fn notification_clicks(app: &tauri::App) {
    use tauri_plugin_notification::NotificationExt;
    let handle = app.handle().clone();
    let _ = app.notification().on_action(move |a| {
        if a.action_id() != "tap" {
            return;
        }
        let page = a.notification().and_then(|n| n.extra().get("page")).and_then(|v| v.as_str()).unwrap_or("").to_string();
        let h = handle.clone();
        let _ = handle.run_on_main_thread(move || {
            // a phone brings the app forward itself when its notification is tapped
            #[cfg(desktop)]
            if let Some(w) = h.get_webview_window("main") {
                if w.is_minimized().unwrap_or(false) {
                    let _ = w.unminimize();
                }
                let _ = w.show();
                let _ = w.set_focus();
            }
            dw_core::events::emit("app.notification.clicked", serde_json::json!({ "page": page }));
        });
    });
}

/// The MCP connection file (AI › LLM › Integration) goes with this process: removed at quit when it names this pid
/// (the Qt app's main.cpp aboutToQuit), so Claude's bridge finds no file rather than a dead port and token.
fn remove_mcp_connection() {
    dw_registry::remove_mcp_connection();
}

fn init_log() {
    let _ = env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info,tao=warn,wry=warn,tauri=warn,reqwest=warn,hyper=warn,hyper_util=warn"))
        .format_timestamp(None)
        .try_init();
}

/// `Deepwater --complete-ml-references`: no window, nothing else started; what the app does 20 s after launch for older
/// ML runs (no_skill / persistence / data fingerprint, verified by the trainer in its sandbox), for every run that needs
/// it, then the counts on stderr. Returns the exit code.
pub fn complete_ml_references() -> i32 {
    init_log();
    let rt = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("[ml] references: {e}");
            return 1;
        }
    };
    rt.block_on(async {
        let mut rx = dw_core::events::subscribe();
        dw_ml::runs::complete_references().await;
        let (mut added, mut refused) = (0, 0);
        while let Ok(e) = rx.try_recv() {
            if e.topic == "ml" && e.payload.get("kind").and_then(|k| k.as_str()) == Some("referencesDone") {
                added = e.payload.get("added").and_then(|v| v.as_i64()).unwrap_or(0);
                refused = e.payload.get("refused").and_then(|v| v.as_i64()).unwrap_or(0);
            }
        }
        log::info!("[ml] references: {added} added, {refused} refused");
    });
    dw_core::procs::quit();
    0
}

/// Android: Deepwater's own Kotlin plugin (gen/android/app/src/main/java/com/deepwater_terminal/Deepwater/
/// DeepwaterPlugin.kt), reached through rpc methods so the page needs no extra permission:
///   platform.printPdf {path, name} → null   the system print dialog for a PDF file (printer or "Save as PDF"; the
///                                           Qt app's print sheet on iOS, src/banks/Pdf.mm)
///   platform.displayName {uri} → name       the name of a file the picker gave as a content:// URI
#[cfg(target_os = "android")]
mod android {
    use std::sync::OnceLock;
    static HANDLE: OnceLock<tauri::plugin::PluginHandle<tauri::Wry>> = OnceLock::new();

    pub fn plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
        tauri::plugin::Builder::new("deepwater")
            .setup(|_app, api| {
                match api.register_android_plugin("com.deepwater_terminal.Deepwater", "DeepwaterPlugin") {
                    Ok(h) => {
                        let _ = HANDLE.set(h);
                    }
                    Err(e) => log::warn!("[android] DeepwaterPlugin not loaded: {e}"),
                }
                Ok(())
            })
            .build()
    }

    pub fn register(r: &mut dw_core::Registry) {
        r.method("platform.printPdf", |a: serde_json::Value| async move {
            let Some(h) = HANDLE.get() else { return Err(anyhow::anyhow!("no print service on this device")) };
            h.run_mobile_plugin_async::<serde_json::Value>("printPdf", a).await.map_err(|e| anyhow::anyhow!("{e}"))?;
            Ok(serde_json::Value::Null)
        });
        r.method("platform.displayName", |a: serde_json::Value| async move {
            let Some(h) = HANDLE.get() else { return Ok(String::new()) };
            let v = h.run_mobile_plugin_async::<serde_json::Value>("displayName", a).await.map_err(|e| anyhow::anyhow!("{e}"))?;
            Ok(v.get("name").and_then(|n| n.as_str()).unwrap_or_default().to_string())
        });
    }

    /// HTTPS certificates are checked by Android's own trust store (rustls-platform-verifier, under reqwest): it needs
    /// the JVM and the app's context before the first request (its Kotlin part is in gen/android/app/build.gradle.kts).
    pub fn init_tls() {
        let ctx = ndk_context::android_context();
        let vm = unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) };
        let r = vm.attach_current_thread(|env| -> Result<(), jni::errors::Error> {
            let context = unsafe { jni::objects::JObject::from_raw(env, ctx.context().cast()) };
            rustls_platform_verifier::android::init_with_env(env, context)
        });
        if let Err(e) = r {
            log::error!("[android] the certificate verifier could not start: {e}");
        }
    }

    /// The background daemon's job on or off (crates/dw-daemon service::sync, through DeepwaterPlugin).
    pub fn schedule_refresh(on: bool) {
        let Some(h) = HANDLE.get() else { return };
        if let Err(e) = h.run_mobile_plugin::<serde_json::Value>("backgroundRefresh", serde_json::json!({ "on": on })) {
            log::warn!("[daemon] background job not {}: {e}", if on { "scheduled" } else { "cancelled" });
        }
    }

    /// RefreshWorker.refresh (gen/android, RefreshWorker.kt): one pass of the background daemon, from WorkManager's
    /// thread. The process may have no activity (started for this job): the certificate verifier is set up from the
    /// job's context, and the data domains alone are installed; an activity opening later in the process adds the rest
    /// (dw_registry::install_rest_or_all). With the app on screen in this process, its own services already run.
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_deepwater_1terminal_Deepwater_RefreshWorker_refresh<'caller>(
        mut unowned_env: jni::EnvUnowned<'caller>,
        _this: jni::objects::JObject<'caller>,
        context: jni::objects::JObject<'caller>,
        budget_ms: jni::sys::jlong,
    ) -> jni::sys::jboolean {
        unowned_env
            .with_env(|env| -> Result<bool, jni::errors::Error> {
                super::init_log();
                set_temp_dir();
                rustls_platform_verifier::android::init_with_env(env, context)?;
                if !dw_daemon::enabled() {
                    return Ok(true);
                }
                let app_installed = dw_core::rpc::method_names().iter().any(|m| m == "daemon.status");
                if app_installed && dw_core::lifecycle::foreground() {
                    return Ok(true);
                }
                let budget = std::time::Duration::from_millis(budget_ms.clamp(5_000, 300_000) as u64);
                Ok(tauri::async_runtime::block_on(async move {
                    // checked and installed in one step: the activity may be installing the app's registry now
                    dw_core::rpc::install_if_absent(dw_daemon::registry);
                    dw_daemon::refresh_pass(budget).await
                }))
            })
            .resolve::<jni::errors::LogErrorAndDefault>()
    }

    /// The temporary folder: Rust's default on Android (/data/local/tmp) is not the app's to write.
    pub fn set_temp_dir() {
        if let Some(app) = dw_core::paths::android_app_dir() {
            let tmp = app.join("cache").join("tmp");
            let _ = std::fs::create_dir_all(&tmp);
            std::env::set_var("TMPDIR", tmp);
        }
    }
}

/// iOS: the background refreshes the daemon's work runs in (crates/dw-ios-platform, swift/DWBackgroundIOS.swift).
#[cfg(target_os = "ios")]
mod ios_background {
    /// iOS's run, on its queue: the pass on the app's runtime from a thread of its own, then iOS told (~30 s granted).
    extern "C" fn on_run(token: u64) {
        std::thread::spawn(move || {
            let ok = tauri::async_runtime::block_on(dw_daemon::mobile_pass(std::time::Duration::from_secs(25)));
            dw_ios_platform::background_done(token, ok);
        });
    }
    /// Before the app finishes launching (iOS's rule for registering a background task).
    pub fn register() {
        dw_ios_platform::background_register(on_run);
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    dw_core::startup::launch();
    init_log();
    #[cfg(target_os = "ios")]
    ios_background::register();
    #[cfg(target_os = "android")]
    {
        android::set_temp_dir();
        android::init_tls();
    }
    let args: Vec<String> = std::env::args().collect();
    dw_core::startup::mark("log");
    let builder = tauri::Builder::default();
    #[cfg(target_os = "android")]
    let builder = builder.plugin(android::plugin());
    builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_fs::init())
        .setup(move |app| {
            use tauri::Emitter;
            dw_core::startup::mark("setup");
            #[cfg(not(any(target_os = "ios", target_os = "android")))]
            if !args.iter().any(|a| a == "--layout-audit" || a == "--perf-audit") {
                match acquire_instance() {
                    Some(lock) => {
                        app.manage(std::sync::Mutex::new(lock));
                    }
                    None => {
                        use tauri_plugin_dialog::DialogExt;
                        log::info!("[app] another Deepwater holds this profile: not opening a second one");
                        app.dialog()
                            .message(dw_core::i18n::tr("app", "Deepwater is already open on this computer. Look for its window in the taskbar."))
                            .title("Deepwater")
                            .blocking_show();
                        std::process::exit(0);
                    }
                }
            }
            let flags = read_flags(&args);
            // installed before the window exists: its first calls (settings, page hooks) find the registry, and the
            // dev flags' settings are in the snapshot it loads
            tauri::async_runtime::block_on(async {
                // the background daemon's job may have installed the data domains in this process: the rest added
                #[cfg(target_os = "android")]
                dw_registry::install_rest_or_all(android::register);
                #[cfg(not(target_os = "android"))]
                dw_registry::install();
            });
            dw_core::startup::mark("registry");
            // the background daemon: its login item (desktop: rewritten when the app moved) or the OS's background runs
            // (phones), as the switch of Options › Data says
            #[cfg(target_os = "android")]
            dw_daemon::service::set_platform_hook(android::schedule_refresh);
            #[cfg(target_os = "ios")]
            dw_daemon::service::set_platform_hook(dw_ios_platform::background_schedule);
            if !flags.audit && flags.selftest.is_none() {
                std::thread::spawn(|| {
                    let _ = dw_daemon::service::sync(dw_daemon::enabled());
                });
            }
            // the window, 1600x1042 (a 1600x966 page, the reference size) within the screen's usable area (the menu bar
            // and the Dock or taskbar left out, the Qt app's availableGeometry), or --size
            let small = |w: f64, h: f64| w < 640.0 || h < 480.0;
            let (wd, ht, mut min) = match flags.size {
                Some((w, h)) => (w, h, if small(w, h) { (1.0, 1.0) } else { (640.0, 480.0) }),
                None => {
                    let s = app.primary_monitor().ok().flatten().map(|m| m.work_area().size.to_logical::<f64>(m.scale_factor()));
                    let (sw, sh) = s.map(|s| (s.width, s.height)).unwrap_or((1600.0, 1042.0));
                    (sw.min(1600.0), sh.min(1042.0), (640.0, 480.0))
                }
            };
            // phone sizes in an audit: the minimum is lifted, as --size 430x932 does
            if flags.audit_min.map(|(w, h)| small(w, h)).unwrap_or(false) {
                min = (1.0, 1.0);
            }
            let window = tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::default())
                .title("Deepwater")
                .inner_size(wd, ht)
                .min_inner_size(min.0, min.1)
                .background_color(tauri::window::Color(6, 4, 2, 255));
            // Windows: Tauri's file-drop handler replaces WebView2's own drop target, which stops the page's HTML5 drag and
            // drop (AI › Agents: a model dragged into a cube or from one cube to another). Off: the page takes no file
            // drops anyway (nor did the Qt app); the shell keeps a file dropped on the window from replacing the page.
            #[cfg(windows)]
            let window = window.disable_drag_drop_handler();
            window.build()?;
            dw_core::startup::mark("window");
            #[cfg(target_os = "macos")]
            menu(app)?;
            notification_clicks(app);
            dw_core::startup::mark("menu");
            if let Some(ms) = flags.quit_after {
                // --quit-after ms (profiling runs): the normal exit, children killed
                let h = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
                    h.exit(0);
                });
            }
            if flags.selftest.is_some() || (std::env::var_os("DW_SELFTEST").is_some() && dw_core::settings::is_test_profile()) {
                selftest(app, flags.selftest.is_some());
            }
            if flags.audit {
                quit_when_audited(app);
            }
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let mut rx = dw_core::events::subscribe();
                loop {
                    match rx.recv().await {
                        Ok(e) => {
                            let _ = handle.emit("dw-event", e);
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => log::warn!("[events] {n} dropped"),
                        Err(_) => break,
                    }
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![rpc, open_path, split_view, menu_keys])
        .build({
            let c = tauri::generate_context!();
            dw_core::startup::mark("context");
            c
        })
        .expect("error while building Deepwater")
        .run(|_app, e| {
            // children (trainer, pip, model runners) never outlive the app; hooks mark what they interrupt
            if let tauri::RunEvent::Exit = e {
                remove_mcp_connection();
                dw_core::procs::quit();
                // the background daemon takes over: the instance lock let go first (the daemon does not run while it is
                // held), the preferences written
                #[cfg(not(any(target_os = "ios", target_os = "android")))]
                if dw_daemon::enabled() {
                    use tauri::Manager;
                    dw_core::settings::flush();
                    if let Some(l) = _app.try_state::<std::sync::Mutex<std::fs::File>>() {
                        if let Ok(f) = l.lock() {
                            let _ = f.unlock();
                        }
                    }
                    dw_daemon::service::start();
                }
            }
        });
}
