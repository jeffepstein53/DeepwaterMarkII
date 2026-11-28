//! Charts domain (port of the Qt app's src/charts, itself a C++ port of quant-terminal, MIT, Copyright (c) 2026
//! Lewis Jackson — see docs/charts/NOTICE.md), and src/trials.
//!
//! - [`core`]: the pure computing layer (indicators, series transforms, backtest, quant checks, seasonals, custom JS
//!   and Pine Script, order-flow models). Public Rust API for other crates: `dw_charts::core::ind::compute(id, &bars, &params)`.
//! - `data`: providers, feeds, store, alerts, imports, local HTTP API.
//! - `trials`: the trial registry (ML / AI wave).
pub mod core;

use dw_core::Registry;

pub fn register(_r: &mut Registry) {}
