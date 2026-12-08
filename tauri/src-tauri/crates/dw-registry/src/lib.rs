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
    dw_sources::register(r);
    dw_app::register(r);
    dw_daemon::register(r);
    dw_equities::register(r);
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
pub fn install_rest_or_all(extra: impl FnOnce(&mut Registry)) {
    if dw_core::rpc::installed() {
        let mut r = build_rest();
        extra(&mut r);
        dw_core::rpc::extend(r);
    } else {
        let mut r = build();
        extra(&mut r);
        dw_core::rpc::install(r);
    }
}
