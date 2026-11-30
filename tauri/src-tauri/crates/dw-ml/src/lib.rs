//! Machine learning (port of the Qt app's src/ml, src/ai/MlTools.cpp and src/ai/MlCompare.cpp):
//! - [`catalog`]: the algorithms of the five families and their parameters (labels in the interface language)
//! - [`datasets`]: Deepwater's data written as CSV tables under <data>/ml/datasets (prices, macro, COT, Data › Technical
//!   data, the user's CSV files), each with its <id>.meta.json
//! - [`environment`]: the trainer's own Python environment <data>/ml/venv (pinned, hash-checked wheels)
//! - [`runs`]: trainings in <data>/ml/runs/<id>/ (run.json, log.txt, stderr.txt, work/{job.json, result.json,
//!   predictions.csv…}), the trainer public/ml/train.py run inside macOS's sandbox-exec, one at a time
//! - [`compare`], [`comparison`]: ml_compare's figures and report (also the page's COMPARE), trial registry rows
//! - [`tools`]: the "ml" skill's tools for the AI models (ml_status … ml_compare)
//! RPC methods `ml.*` (rpc.rs, typed in ui/api/ml.ts); event "ml" {kind: list | run | point | result | env | installLine |
//! installFinished | referencesDone, runId, …}.
//! The same folders and file formats as the Qt app: a Qt user's runs, data sets and environment carry over.
pub mod catalog;
pub mod compare;
pub mod comparison;
pub mod datasets;
pub mod environment;
pub mod qtfmt;
pub mod rpc;
pub mod runs;
pub mod tools;
#[cfg(test)]
mod tests;

use dw_core::Registry;

pub fn register(r: &mut Registry) {
    rpc::register(r);
    tools::register(r);
    r.on_quit(runs::on_quit);
    r.on_start(|| {
        tokio::spawn(async {
            // runs made before the trial registry, once each; then older runs' references, once the app has settled
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            let _ = tokio::task::spawn_blocking(comparison::record_trials).await;
            tokio::time::sleep(std::time::Duration::from_secs(17)).await;
            runs::complete_references().await;
        });
    });
}
