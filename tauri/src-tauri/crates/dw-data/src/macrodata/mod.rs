//! Data › Macro data (port of src/macrodata): every economic fact Deepwater records, real or forecast, linked in chains
//! per indicator, in <data>/macro-data/macro-data.sqlite (the Qt app's file and schema). Public Rust API:
//! `store::store()` (chains, facts, monthly cells), `importer::{start, status}`.
pub mod importer;
pub mod store;

use dw_core::Registry;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use store::{store, Chain, Fact};

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct ChainArg {
    chain: i64,
    key: String,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct MonthlyArg {
    /// chain ids; empty with family "" = every chain
    chains: Vec<i64>,
    /// "macro": every chain of that family
    family: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FactView {
    #[serde(flatten)]
    fact: Fact,
    /// the text as shown: decisions are stored in English, shown in the interface's language
    shown: String,
}

fn facts_view(c: &Chain) -> Vec<FactView> {
    store()
        .facts(c.id)
        .into_iter()
        .map(|f| {
            let shown = if c.def.key.starts_with("decision:") { dw_economy::banks::decision_text_shown(&f.text) } else { f.text.clone() };
            FactView { fact: f, shown }
        })
        .collect()
}

pub fn register(r: &mut Registry) {
    // closing: the queued batches are written before the app ends (store::shutdown)
    r.on_quit(store::shutdown);
    r.method("macrodata.chains", |_: Value| async {
        let chains = tokio::task::spawn_blocking(|| store().chains()).await?;
        let (n, rev): (i64, i64) = chains.iter().fold((0, 0), |a, c| (a.0 + c.count, a.1 + c.revisions));
        Ok(json!({ "chains": chains, "facts": n, "revisions": rev, "families": importer::families() }))
    });
    r.method("macrodata.facts", |a: ChainArg| async move {
        tokio::task::spawn_blocking(move || {
            let c = if !a.key.is_empty() { store().chain(&a.key) } else { store().chains().into_iter().find(|c| c.id == a.chain) };
            match c {
                Some(c) => Ok(json!({ "chain": c, "facts": facts_view(&c) })),
                None => Ok(json!({ "chain": Value::Null, "facts": [] })),
            }
        })
        .await?
    });
    r.method("macrodata.monthly", |a: MonthlyArg| async move {
        Ok(tokio::task::spawn_blocking(move || {
            let ids: Option<Vec<i64>> = if !a.family.is_empty() {
                Some(store().chains().into_iter().filter(|c| c.def.family == a.family).map(|c| c.id).collect())
            } else if !a.chains.is_empty() {
                Some(a.chains)
            } else {
                None
            };
            let m = store().monthly(ids.as_deref());
            // columnar, ranks in thousandths with three decimals (the hover note rounds rank × 100 as the Qt app does: a
            // rank cut to 1/1000 first moved 12.45 to 13); the value is the month's own figure
            let mut out = serde_json::Map::new();
            for (id, cells) in m {
                out.insert(
                    id.to_string(),
                    json!({
                        "months": cells.iter().map(|c| c.month).collect::<Vec<_>>(),
                        "values": cells.iter().map(|c| if c.value.is_finite() { json!(c.value) } else { Value::Null }).collect::<Vec<_>>(),
                        "ranks": cells.iter().map(|c| (c.rank as f64 * 1e6).round() / 1000.0).collect::<Vec<_>>(),
                        "revisions": cells.iter().map(|c| c.revisions).collect::<Vec<_>>(),
                        "counts": cells.iter().map(|c| c.count).collect::<Vec<_>>(),
                    }),
                );
            }
            Value::Object(out)
        })
        .await?)
    });
    r.method("macrodata.status", |_: Value| async {
        let s = importer::status();
        Ok(json!({ "running": s.running, "status": s.status, "step": s.step, "steps": s.steps, "busy": store().busy() }))
    });
    r.method("macrodata.start", |_: Value| async {
        importer::start();
        Ok(())
    });
    r.on_start(importer::on_launch);
}
