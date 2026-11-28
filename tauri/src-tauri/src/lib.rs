//! The Tauri app: one command `rpc` reaching the registry (crates/dw-registry), events forwarded to the window as
//! `dw-event`. Pages and services never add commands here: they register methods in their own crate.
use tauri::Emitter;

#[tauri::command]
async fn rpc(method: String, args: Option<serde_json::Value>) -> Result<serde_json::Value, String> {
    dw_core::rpc::call(&method, args.unwrap_or(serde_json::Value::Null)).await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_fs::init())
        .setup(|app| {
            let handle = app.handle().clone();
            // installed before the window's first call (start hooks spawn on the runtime)
            tauri::async_runtime::block_on(async { dw_registry::install() });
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
        .run(tauri::generate_context!())
        .expect("error while running Deepwater");
}
