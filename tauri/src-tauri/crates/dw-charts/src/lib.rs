//! Charts domain (port of the Qt app's src/charts, itself a C++ port of quant-terminal, MIT, Copyright (c) 2026
//! Lewis Jackson — see docs/charts/NOTICE.md), and src/trials.
//!
//! - [`core`]: the pure computing layer (92 indicators, series transforms, backtest, quant checks, seasonals, custom JS
//!   in QuickJS-ng and Pine Script through PineTS). Public Rust API for other crates:
//!   `dw_charts::core::ind::compute(id, &bars, &params)` (any indicator on bars), `dw_charts::core::ind::all()`.
//! - [`data`]: providers with their fallback order, your own keys, live bars, market info, imports, the store
//!   (<data>/charts, the Qt / quant-terminal files), alerts with webhooks, the local HTTP API on 127.0.0.1:3777.
//! - [`trials`]: the append-only trial registry (<data>/trials/trials.sqlite) and its figures (ML / AI wave).
//! - RPC methods `charts.*` (see rpc.rs and tauri/ui/api/charts.ts); events `charts.live`, `charts.liveOpen`,
//!   `charts.alertFired`, `charts.alertsChanged`, `charts.pineReady`, `charts.customChanged`, `charts.stateChanged`.
pub mod core;
pub mod data;
mod rpc;
pub mod trials;

pub use rpc::def_json;

use dw_core::Registry;

pub fn register(r: &mut Registry) {
    for s in data::sources() {
        r.source(s);
    }
    rpc::register(r);
    r.on_start(data::api::launch);
    // BTCUSDT's futures statistics (open interest, ratio, funding, real liquidations) recorded while Deepwater runs
    r.on_start(data::futures::start_collector);
    // at quit: the real liquidations received since the last 5 s flush, and the heatmap recordings' buffers, are written
    r.on_quit(|| {
        data::futures::flush_all();
        data::depth::flush_all();
    });
    // and as a phone's app goes to the background (it may be ended there without notice)
    r.on_save(|| {
        data::futures::flush_all();
        data::depth::flush_all();
    });
    // the heatmap recordings of every market pruned with its saved days kept (folders of markets no longer opened too)
    r.on_start(|| {
        tokio::spawn(async {
            let _ = tokio::task::spawn_blocking(|| data::depth::prune_all_recordings(chrono::Utc::now().timestamp_millis(), 7)).await;
        });
    });
}
