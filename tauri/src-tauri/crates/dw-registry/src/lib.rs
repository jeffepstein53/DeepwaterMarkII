//! The full registry: every domain crate's methods, sources and start hooks.
use dw_core::Registry;

pub fn build() -> Registry {
    let mut r = Registry::new();
    dw_core::register(&mut r);
    dw_market::register(&mut r);
    dw_global::register(&mut r);
    dw_news::register(&mut r);
    dw_economy::register(&mut r);
    dw_geo::register(&mut r);
    dw_positioning::register(&mut r);
    dw_market_tab::register(&mut r);
    dw_charts::register(&mut r);
    dw_account::register(&mut r);
    dw_data::register(&mut r);
    dw_ml::register(&mut r);
    dw_ai::register(&mut r);
    dw_sources::register(&mut r);
    dw_app::register(&mut r);
    r
}

/// Builds and installs the registry, then runs the start hooks. Call once, inside the tokio runtime.
pub fn install() {
    dw_core::rpc::install(build());
}
