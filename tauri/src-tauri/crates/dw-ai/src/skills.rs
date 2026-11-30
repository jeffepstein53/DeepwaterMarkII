//! Skills: the tick boxes of a cube (slots::set_skill); each tool belongs to one skill (dw_core::tools). A model sees in
//! its system prompt only the tools of the skills its environment grants, and the dispatchers check the skill again
//! when the call arrives (a box unticked meanwhile: refused). The Qt app's ai::skills().
//!
//! The user's rule: data reaches a model only through a skill's tool, never pasted into the prompt or the question.
use dw_core::i18n::tr;
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct Skill {
    pub id: String,
    /// translated
    pub label: String,
    /// translated, for the tooltip
    pub description: String,
}

pub const IDS: [&str; 3] = ["read_data", "ml", "backtest"];

pub fn skills() -> Vec<Skill> {
    vec![
        Skill {
            id: "read_data".into(),
            label: tr("ai", "Read Deepwater's data"),
            description: tr("ai", "The model may read what Deepwater's pages show (markets, news, calendar, economy, positioning…), through tools checked at each call and written to the environment's journal. Never the Sources and AI pages, never keys or passwords."),
        },
        Skill {
            id: "ml".into(),
            label: tr("ai", "Machine learning"),
            description: tr("ai", "The model may use AI › ML: load data sets (prices, macro, COT), read them, train models of the five families in the same sandbox as the page (one at a time, named after this environment), read their results and compare them (figures computed by Deepwater). It cannot delete, stop or install anything, nor read files outside the data sets."),
        },
        Skill {
            id: "backtest".into(),
            label: tr("ai", "Backtest strategies"),
            description: tr("ai", "The model may backtest strategies with the Strategy tester (rule strategies, or Pine strategies it writes, run in PineTS's sandbox) and run the quant checks, on Data › Technical data' history or Charts' sources. Every figure comes from the engine; it saves nothing and places no order. Its tries are counted so the best one's Sharpe is deflated by them."),
        },
    ]
}
