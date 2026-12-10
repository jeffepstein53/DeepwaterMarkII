//! The full registry: every domain crate's methods, sources and start hooks.
//!
//! In two parts: the data domains (the background daemon's own registry, crates/dw-daemon: core, market, news,
//! economy, positioning) and the rest. The Android app opening in a process where its background run already installed
//! the first part adds the rest only ([`install_rest`]).
use dw_core::Registry;

/// Every domain but the data ones (crates/dw-daemon's `add_data`).
fn add_rest(r: &mut Registry) {
    dw_global::register(r);
    dw_geo::register(r);
    dw_market_tab::register(r);
    dw_charts::register(r);
    dw_account::register(r);
    dw_data::register(r);
    dw_ml::register(r);
    dw_ai::register(r);
    // also on the way out that skips the window's Exit event (an update installed: procs::quit, then exit)
    r.on_quit(remove_mcp_connection);
    dw_sources::register(r);
    dw_app::register(r);
    dw_daemon::register(r);
    dw_equities::register(r);
}

/// The MCP connection file (AI › LLM › Integration) goes with this process: removed at quit when it names this pid
/// (the Qt app's main.cpp aboutToQuit), so Claude's bridge finds no file rather than a dead port and token.
pub fn remove_mcp_connection() {
    let f = dw_ai::mcp_server::connection_file();
    let pid = std::fs::read(&f).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()).and_then(|v| v.get("pid").and_then(|p| p.as_f64()));
    if pid == Some(std::process::id() as f64) {
        let _ = std::fs::remove_file(&f);
    }
}

pub fn build() -> Registry {
    let mut r = Registry::new();
    dw_daemon::add_data(&mut r);
    add_rest(&mut r);
    r
}

/// The domains a background run left out (it installed `dw_daemon::registry()`).
pub fn build_rest() -> Registry {
    let mut r = Registry::new();
    add_rest(&mut r);
    r
}

/// Builds and installs the registry, then runs the start hooks. Call once, inside the tokio runtime.
pub fn install() {
    dw_core::rpc::install(build());
}

/// The app's registry in a process where the daemon's part may already be installed: completed, or installed whole.
/// The check and the install are one step (rpc::install_or_extend): the background job may be installing its part
/// from another thread right now.
pub fn install_rest_or_all(extra: impl FnOnce(&mut Registry)) {
    dw_core::rpc::install_or_extend(|installed| {
        let mut r = if installed { build_rest() } else { build() };
        extra(&mut r);
        r
    });
}
