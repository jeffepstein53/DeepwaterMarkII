//! Data › Technical data (port of src/technicaldata): market bars of the recorded pairs on chosen timeframes, their
//! indicators (Charts' engine), the footprint, book depth and open interest archives, and the live book, in
//! <data>/technical-data/technical-data.sqlite (the Qt app's file and schema).
//!
//! Public Rust API for other crates: `store()`, `bars::{stored_market, newest_bars, magnifier_bars,
//! recorded_footprint, recorded_footprint_candles}`, `orderflow::OrderFlowFeatures`, `live::live_minutes`.
pub mod archive;
pub mod bars;
pub mod collector;
pub mod dukascopy;
pub mod footprint;
pub mod forex;
pub mod indicators;
pub mod live;
pub mod orderflow;
pub mod perp;
pub mod qtjson;
mod rpc;
pub mod spec;
pub mod store;
#[cfg(test)]
mod tests;
pub mod types;

pub use store::store;

use dw_core::{Access, Registry, Source};
use std::sync::{Arc, OnceLock};

pub struct Services {
    pub collector: Arc<collector::Collector>,
    pub forex: Arc<forex::ForexCollector>,
    pub archive: Arc<archive::ArchiveCollector>,
    pub indicators: Arc<indicators::Indicators>,
}
static SERVICES: OnceLock<Services> = OnceLock::new();

pub fn services() -> &'static Services {
    SERVICES.get_or_init(|| {
        let st = store();
        Services {
            collector: collector::Collector::new(st),
            forex: forex::ForexCollector::new(st),
            archive: archive::ArchiveCollector::new(st),
            indicators: indicators::Indicators::new(st),
        }
    })
}

pub fn register(r: &mut Registry) {
    let page = vec!["data/technical-data".to_string()];
    r.source(Source {
        id: "binance".into(),
        publisher: "Binance (spot market data API)".into(),
        hosts: vec!["api.binance.com".into()],
        access: Access::Keyless,
        pace_ms: 200,
        data: "Market bars of every timeframe since the exchange's first day (Data › Technical data)".into(),
        pages: page.clone(),
        ..Default::default()
    });
    r.source(Source {
        id: "binance-vision".into(),
        publisher: "Binance (public market-data mirror)".into(),
        hosts: vec!["data-api.binance.vision".into()],
        access: Access::Keyless,
        pace_ms: 200,
        pages: page.clone(),
        ..Default::default()
    });
    // one file took ~15 s in 2026-11, and it often answered 503: two on the wire at once, a second apart
    r.source(Source {
        id: "dukascopy".into(),
        publisher: "Dukascopy Bank (historical data feed)".into(),
        hosts: vec!["datafeed.dukascopy.com".into()],
        access: Access::Keyless,
        pace_ms: 1000,
        data: "Forex bars (bid) since 2003: monthly hour files and daily minute files (Data › Technical data)".into(),
        terms: "Public historical data feed, no key (what its own JForex platform downloads); personal use".into(),
        pages: page.clone(),
        parallel: 2,
        ..Default::default()
    });
    r.source(Source {
        id: "binance-archive".into(),
        publisher: "Binance (public data archives)".into(),
        hosts: vec!["data.binance.vision".into()],
        access: Access::Keyless,
        pace_ms: 250,
        data: "One zip a day per market: every trade (footprint history), and for the USD-M perpetual its order book depth and open interest (Data › Technical data)".into(),
        terms: "Binance's public market-data downloads (data.binance.vision), no key".into(),
        pages: page,
        parallel: archive::IN_FLIGHT,
        ..Default::default()
    });
    rpc::register(r);
    r.on_start(on_start);
    r.on_quit(on_quit);
}

/// Closing (the Qt app's CollectorStartup aboutToQuit): the downloads stop (an answer still coming writes nothing), the
/// indicators finish their piece (up to 20 s), then the writes queued so far are done. Every write is a transaction, so
/// a run killed outright loses at most what was not committed, and the next one goes on from what is stored.
fn on_quit() {
    if let Some(s) = SERVICES.get() {
        s.collector.stop();
        s.forex.stop();
        s.archive.stop();
        if let Some(l) = live::live_opened() {
            l.stop();
        }
        s.indicators.shutdown_wait(std::time::Duration::from_secs(20));
    }
    if let Some(st) = store::opened() {
        st.wait_blocking();
    }
}

/// At launch: catch up what was missed while Deepwater was closed, then keep up every minute. Not in test profiles
/// unless asked (DW_TECHNICALDATA_COLLECT=1): a first catch-up is thousands of requests.
fn on_start() {
    tokio::spawn(async {
        // the store opens (and seeds the first pairs) off the runtime
        let _ = tokio::task::spawn_blocking(store).await;
        tokio::time::sleep(std::time::Duration::from_secs(20)).await;
        if dw_core::settings::is_test_profile() && std::env::var("DW_TECHNICALDATA_COLLECT").as_deref() != Ok("1") {
            return;
        }
        let s = services();
        if let Ok(only) = std::env::var("DW_TECHNICALDATA_ONLY") {
            // test hook: only these pairs (comma-separated)
            let only: Vec<String> = only.split(',').filter(|x| !x.is_empty()).map(String::from).collect();
            let (fx, crypto): (Vec<String>, Vec<String>) = only.iter().cloned().partition(|m| dukascopy::is_forex(m));
            let none = || vec!["NONE:NONE".to_string()];
            s.collector.set_markets(if crypto.is_empty() { none() } else { crypto.clone() });
            s.forex.set_markets(if fx.is_empty() { none() } else { fx });
            s.archive.set_markets(if crypto.is_empty() { none() } else { crypto.clone() });
            live::live().set_markets(if crypto.is_empty() { none() } else { crypto });
            s.indicators.set_markets(only);
        }
        if !dw_core::sources::is_disabled("binance") {
            s.collector.start();
        }
        if !dw_core::sources::is_disabled("dukascopy") {
            s.forex.start();
        }
        if !dw_core::sources::is_disabled("binance-archive") {
            s.archive.start();
        }
        if !dw_core::sources::is_disabled("binance") {
            live::live().start();
        }
        s.indicators.start();
    });
}
