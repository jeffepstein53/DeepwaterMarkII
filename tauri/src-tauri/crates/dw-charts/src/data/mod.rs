//! The data layer of the Charts tab (port of src/charts/data): providers with their fallback order, your own keys,
//! live bars, market info, imports, the store, alerts with webhooks and the local HTTP API on 127.0.0.1:3777.
pub mod alerts;
pub mod api;
pub mod custom_files;
pub mod depth;
pub mod feeds;
pub mod fetch;
pub mod flow;
pub mod futures;
pub mod imports;
pub mod live_feed;
pub mod market_info;
pub mod providers;
pub mod scan;
pub mod store;

/// Every outside source of the data layer, declared before any request (with its terms).
pub fn sources() -> Vec<dw_core::Source> {
    let mut v = providers::sources();
    v.extend(feeds::sources());
    v.extend(market_info::sources());
    v.extend(alerts::sources());
    v.extend(live_feed::sources());
    v
}
