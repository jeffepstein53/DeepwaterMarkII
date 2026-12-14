//! Deepwater core: what every domain crate builds on.
//!
//! - [`paths`]: data and cache folders (`DW_PROFILE`, `DW_CACHE_DIR` for tests).
//! - [`settings`]: preferences, keys with dots (`<tab>.<page>.<name>`), API keys `keys.<name>`.
//! - [`rpc`]: the method registry the interface calls (`call("news.feed", {...})`), self-registered per crate.
//! - [`events`]: pushes from Rust to the interface (`events::emit("quotes", payload)`).
//! - [`sources`]: the registry of every outside source (hosts, pace, access, terms) and their health.
//! - [`net`]: the one HTTP client (per-host pacing, disk cache with TTL, stale fallback, health records).
//! - [`tools`]: the AI models' tools, declared by any domain (`r.tool(ToolDef::new(…))`).
//! - [`i18n`]: interface language and the French translations shared with the interface.
pub mod events;
pub mod i18n;
pub mod lifecycle;
pub mod net;
pub mod paths;
pub mod procs;
pub mod rpc;
pub mod settings;
pub mod snapshot;
pub mod sources;
pub mod startup;
pub mod tools;
mod core_methods;
mod qt_prefs;

pub use rpc::Registry;
pub use sources::{Access, Source};

/// Version of the app (workspace version, the same as the Qt app's CMake project()).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Methods and sources of the core itself (settings, sources tab, app info).
pub fn register(r: &mut Registry) {
    core_methods::register(r);
}
