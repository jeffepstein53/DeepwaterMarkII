//! The trial registry and its figures (port of src/trials: Registry, Stats, AgentEval).
//!
//! Every strategy backtested and every ML training, whoever ran it (the user in Charts › Tester or AI › ML, an agent
//! through bt_run / bt_quant_checks / ml_train), is written here once it has a result. Trying many things on the same
//! data and keeping the best is how luck looks like an edge: the deflated Sharpe and ml_compare's correction count the
//! tries from here, so a try counts whoever made it and stays counted when its run is deleted.
//!
//! <data>/trials/trials.sqlite, table `trials`, append-only BY CONSTRUCTION: SQLite triggers abort any UPDATE or DELETE.
//! The same file and schema as the Qt app (a Qt user's tries carry over).
//!
//! Public Rust API for the ML / AI wave: [`Registry`], [`Trial`], [`backtest_family`], [`strategy_config`],
//! [`set_returns`], [`deflate`], [`tried`], [`with_registry_checks`], [`pbo_across`], [`visible_at`], [`agent_eval`].
pub mod agent_eval;
mod registry;
mod stats;

pub use registry::*;
pub use stats::*;

use crate::core::{backtest as bt, quant, Bar, Params};
use serde_json::{json, Value};

/// The RPC side of a tester run with quant checks: the registry's view of the tries on this data (no family: none).
pub fn with_registry(_bars: &[Bar], _strategy: &Params, _checks: &quant::Checks) -> Value {
    Value::Null
}

/// What a backtest writes to the registry (the agents' bt_run, the tester): its row, built from a run.
#[allow(clippy::too_many_arguments)]
pub fn backtest_trial(market: &str, tf: &str, tf_seconds: i64, strategy: &Params, result: &bt::BtResult, origin: &str, who: &str, place: &str) -> Trial {
    let mut t = Trial {
        at: chrono::Utc::now().timestamp(),
        kind: "backtest".into(),
        origin: origin.into(),
        who: who.into(),
        place: place.into(),
        family: backtest_family(market, tf_seconds),
        config: strategy_config(strategy),
        label: rule_label(strategy),
        market: market.into(),
        timeframe: tf.into(),
        net_pct: result.stats.net_profit_pct,
        detail: json!({ "strategy": strategy }).as_object().cloned().unwrap_or_default(),
        ..Default::default()
    };
    set_returns(&mut t, &result.equity);
    t
}
