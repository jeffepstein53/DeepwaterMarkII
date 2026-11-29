//! The Tauri app: one command `rpc` reaching the registry (crates/dw-registry), events forwarded to the window as
//! `dw-event`. Pages and services never add commands here: they register methods in their own crate.
//!
//! Besides, the window itself (the Qt app's main.cpp and MainWindow):
//! - one Deepwater per data folder: a lock file `<data>/instance.lock` (the Qt app's app/SingleInstance); a second one
//!   says so and ends. A test profile (DW_PROFILE) has its own folder.
//! - the macOS menu bar: Deepwater › Settings… (Cmd+,), Edit (the text fields' shortcuts), View › Zoom in / Zoom out /
//!   Actual size (Cmd+= / Cmd+- / Cmd+0), Help › Deepwater documentation (F1). Its items reach the interface as the
//!   event `app.menu` {id}; elsewhere the interface's own keyboard shortcuts do the same (no menu bar in the window).
//! - dev flags (unknown ones are ignored): --page tab/sub, --lang en|fr, --theme id (saved, like the Options dialog),
//!   --size WxH (below 640x480 the minimum is lifted, to see the phone layout), --options, --updates,
//!   --help-page chapter[#section], --help-search text, --goto tab/sub [--goto-at ms], --quit-after ms. The interface opens the asked window from DW_SHELL_OPEN.
use tauri::Manager;

#[tauri::command]
async fn rpc(method: String, args: Option<serde_json::Value>) -> Result<serde_json::Value, String> {
    dw_core::rpc::call(&method, args.unwrap_or(serde_json::Value::Null)).await
}

struct Flags {
    size: Option<(f64, f64)>,
    quit_after: Option<u64>,
}

fn flag(args: &[String], name: &str) -> Option<String> {
    let i = args.iter().position(|a| a == name)?;
    args.get(i + 1).cloned()
}

/// The dev flags that act before the window shows (settings) or tell the interface what to open.
fn read_flags() -> Flags {
    let args: Vec<String> = std::env::args().collect();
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
    let size = flag(&args, "--size").and_then(|s| {
        let (w, h) = s.split_once('x')?;
        Some((w.parse().ok()?, h.parse().ok()?))
    });
    let quit_after = flag(&args, "--quit-after").and_then(|v| v.parse().ok());
    Flags { size, quit_after }
}

/// The lock of this data folder, or None when another Deepwater holds it (kept until the process ends: however it ends,
/// the next Deepwater finds it free).
fn acquire_instance() -> Option<std::fs::File> {
    let path = dw_core::paths::data("").join("instance.lock");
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
    let settings = MenuItem::with_id(app, "settings", tr("options", "Settings…"), true, Some("CmdOrCtrl+,"))?;
    let sep = || PredefinedMenuItem::separator(app);
    let app_menu = Submenu::with_items(app, "Deepwater", true, &[
        &PredefinedMenuItem::about(app, None, None)?, &sep()?, &settings, &sep()?, &PredefinedMenuItem::services(app, None)?, &sep()?,
        &PredefinedMenuItem::hide(app, None)?, &PredefinedMenuItem::hide_others(app, None)?, &PredefinedMenuItem::show_all(app, None)?, &sep()?,
        &PredefinedMenuItem::quit(app, None)?,
    ])?;
    let edit = Submenu::with_items(app, "Edit", true, &[
        &PredefinedMenuItem::undo(app, None)?, &PredefinedMenuItem::redo(app, None)?, &sep()?, &PredefinedMenuItem::cut(app, None)?,
        &PredefinedMenuItem::copy(app, None)?, &PredefinedMenuItem::paste(app, None)?, &PredefinedMenuItem::select_all(app, None)?,
    ])?;
    let view = Submenu::with_items(app, tr("options", "View"), true, &[
        &MenuItem::with_id(app, "zoom-in", tr("options", "Zoom in"), true, Some("CmdOrCtrl+="))?,
        &MenuItem::with_id(app, "zoom-out", tr("options", "Zoom out"), true, Some("CmdOrCtrl+-"))?,
        &MenuItem::with_id(app, "zoom-reset", tr("options", "Actual size"), true, Some("CmdOrCtrl+0"))?,
        &sep()?, &PredefinedMenuItem::fullscreen(app, None)?,
    ])?;
    let window = Submenu::with_items(app, "Window", true, &[&PredefinedMenuItem::minimize(app, None)?, &PredefinedMenuItem::maximize(app, None)?])?;
    let help = Submenu::with_items(app, tr("help", "Help"), true, &[
        &MenuItem::with_id(app, "help", tr("help", "Deepwater documentation"), true, Some("F1"))?,
    ])?;
    app.set_menu(Menu::with_items(app, &[&app_menu, &edit, &view, &window, &help])?)?;
    app.on_menu_event(|_, e| dw_core::events::emit("app.menu", serde_json::json!({ "id": e.id().0 })));
    Ok(())
}

/// DW_SELFTEST=1 in a test profile: a tracked child process (it must be gone once the app has quit), the menu's state
/// and the window's for the interface's report (ShellLayer: `app.env` hands it the DW_SELFTEST_* values), then the app
/// quits when the report is written (`app.selftest.done`), through the normal exit (children killed, quit hooks run).
fn selftest(app: &tauri::App) {
    #[cfg(unix)]
    if let Ok(child) = std::process::Command::new("sleep").arg("600").spawn() {
        std::env::set_var("DW_SELFTEST_CHILD", child.id().to_string());
        std::mem::forget(dw_core::procs::track(Some(child.id())));
        std::mem::forget(child);
    }
    #[cfg(target_os = "macos")]
    std::env::set_var("DW_SELFTEST_MENU", app.handle().menu().map(|m| m.items().map(|i| i.len()).unwrap_or(0)).unwrap_or(0).to_string());
    if let Some(w) = app.get_webview_window("main") {
        std::env::set_var("DW_SELFTEST_WINDOW", format!("{}", w.inner_size().map(|s| format!("{}x{}", s.width, s.height)).unwrap_or_default()));
    }
    let handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        let mut rx = dw_core::events::subscribe();
        while let Ok(e) = rx.recv().await {
            if e.topic == "app.selftest.done" {
                tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                handle.exit(0);
                break;
            }
        }
    });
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

    /// The temporary folder: Rust's default on Android (/data/local/tmp) is not the app's to write.
    pub fn set_temp_dir() {
        if let Some(app) = dw_core::paths::android_app_dir() {
            let tmp = app.join("cache").join("tmp");
            let _ = std::fs::create_dir_all(&tmp);
            std::env::set_var("TMPDIR", tmp);
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(target_os = "android")]
    {
        android::set_temp_dir();
        android::init_tls();
    }
    let builder = tauri::Builder::default();
    #[cfg(target_os = "android")]
    let builder = builder.plugin(android::plugin());
    builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_fs::init())
        .setup(|app| {
            use tauri::Emitter;
            #[cfg(not(any(target_os = "ios", target_os = "android")))]
            {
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
            let flags = read_flags();
            // installed before the window exists: its first calls (settings, page hooks) find the registry, and the
            // dev flags' settings are in the snapshot it loads
            tauri::async_runtime::block_on(async {
                #[cfg(target_os = "android")]
                {
                    let mut r = dw_registry::build();
                    android::register(&mut r);
                    dw_core::rpc::install(r);
                }
                #[cfg(not(target_os = "android"))]
                dw_registry::install();
            });
            // the window, 1600x1042 (a 1600x966 page, the reference size) within the screen, or --size
            let (wd, ht, min) = match flags.size {
                Some((w, h)) => (w, h, if w < 640.0 || h < 480.0 { (1.0, 1.0) } else { (640.0, 480.0) }),
                None => {
                    let s = app.primary_monitor().ok().flatten().map(|m| m.size().to_logical::<f64>(m.scale_factor()));
                    let (sw, sh) = s.map(|s| (s.width, s.height)).unwrap_or((1600.0, 1042.0));
                    (sw.min(1600.0), sh.min(1042.0), (640.0, 480.0))
                }
            };
            tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::default())
                .title("Deepwater")
                .inner_size(wd, ht)
                .min_inner_size(min.0, min.1)
                .background_color(tauri::window::Color(6, 4, 2, 255))
                .build()?;
            #[cfg(target_os = "macos")]
            menu(app)?;
            if let Some(ms) = flags.quit_after {
                // --quit-after ms (profiling runs): the normal exit, children killed
                let h = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
                    h.exit(0);
                });
            }
            if std::env::var_os("DW_SELFTEST").is_some() && dw_core::settings::is_test_profile() {
                selftest(app);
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
        .invoke_handler(tauri::generate_handler![rpc])
        .build(tauri::generate_context!())
        .expect("error while building Deepwater")
        .run(|_, e| {
            // children (trainer, pip, model runners) never outlive the app; hooks mark what they interrupt
            if let tauri::RunEvent::Exit = e {
                dw_core::procs::quit();
            }
        });
}
