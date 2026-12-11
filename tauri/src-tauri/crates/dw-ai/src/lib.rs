//! The AI tab's services (the Qt app's src/ai, except MlTools / MlCompare which are the ML half's, dw-ml):
//! - modelhub: local models from the Hugging Face Hub (search, licence, quantised files, resumable checked downloads)
//! - slots / skills: the four environments of AI › Agents, what each holds and grants
//! - engine: one sandboxed deepwater-llm runner per lit cube (dw-llm-helper, the Tauri sidecar), or Claude Code
//! - tools (data, orderflow, backtest) and clock: the tools of the read_data and backtest skills, the dispatch rules
//! - mcp_server / mcp_bridge: the loopback MCP server (cubes holding Claude Code, Claude outside Deepwater) and
//!   `Deepwater --mcp-stdio`
//! - blind / evaluation: blind trials, the evaluation protocol, the knowledge probe, the forward test
//! The interface's methods are "ai.*" (ui/api/ai.ts); pushes on the event "ai" {kind, env?}.
pub mod assistant;
pub mod blind;
pub mod claudecode;
pub mod clock;
pub mod engine;
pub mod evaluation;
pub mod mcp_bridge;
pub mod mcp_server;
pub mod modelhub;
pub mod sandbox;
pub mod skills;
pub mod slots;
pub mod tools;
#[cfg(test)]
mod tests;

use dw_core::{Access, Registry, Source};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct EnvArg {
    env: usize,
    from: usize,
    text: String,
    id: String,
    on: bool,
    repo: String,
    file: String,
    to: i64,
    as_of: i64,
    blind: bool,
    step_hours: i64,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct HubArg {
    query: String,
    gguf: bool,
    sort: String,
    repo: String,
    file: Option<modelhub::HubFile>,
    path: String,
    license: String,
    key: String,
    token: String,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct ClaudeArg {
    alias: String,
    on: bool,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct ToolTest {
    calls: Vec<(String, Value)>,
    env: i32,
}

fn slots_view() -> Value {
    let inst = modelhub::installed();
    let total = slots::memory_total();
    let list: Vec<Value> = slots::all().iter().map(|s| {
        let e = engine::at(s.index).unwrap();
        let size = inst.iter().find(|m| m.repo == s.repo && m.file == s.file).map(|m| m.size).unwrap_or(0);
        json!({ "index": s.index, "repo": s.repo, "file": s.file, "empty": s.is_empty(), "displayName": s.display_name(), "integration": s.is_integration(),
                "quant": modelhub::quant_of(&s.file), "size": size, "state": e.state(), "stateLabel": if s.is_empty() { dw_core::i18n::tr("ai", "OFF") } else { engine::state_label(e.state()) },
                "error": e.view(usize::MAX)["error"], "skills": slots::skills(s.index), "asOf": slots::as_of(s.index), "blind": slots::blind_seed(s.index) != 0,
                "ramPct": if total > 0 && size > 0 { Some(100.0 * size as f64 / total as f64) } else { None } })
    }).collect();
    json!({ "slots": list, "memoryTotal": total, "memoryLoaded": slots::memory_loaded(), "installed": inst, "sandboxed": sandbox::sandboxed(),
            "runner": dw_llm_helper::path().is_some(), "testProfile": dw_core::settings::is_test_profile() })
}

fn mcp_view() -> Value {
    let cc = claudecode::binary().is_some();
    json!({ "external": mcp_server::external_enabled(), "calls": mcp_server::external_calls(), "perMinute": mcp_server::EXT_PER_MINUTE,
            "claudeInstalled": cc, "inClaudeCode": mcp_bridge::in_claude_code(), "desktopInstalled": !mcp_bridge::claude_desktop_configs().is_empty(),
            "inClaudeDesktop": mcp_bridge::in_claude_desktop(), "program": mcp_bridge::program(),
            "programName": std::path::Path::new(&mcp_bridge::program()).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
            "journal": dw_core::paths::data("mcp").join("journal.jsonl").to_string_lossy() })
}

/// Runs tools as a test caller (env < 0 unless given: no try written, no journal): the Qt app's DW_AI_TOOLTEST.
async fn tool_test(t: ToolTest) -> String {
    let calls = if t.calls.is_empty() { default_tool_calls() } else { t.calls };
    let mut out = String::new();
    for (name, args) in calls {
        let head = format!("### {name} {}", args);
        let r = match clock::find(&name) {
            None => dw_core::tools::ToolResult::err("no such tool"),
            Some(tool) => {
                let c = clock::caller(t.env, "test");
                match tokio::time::timeout(std::time::Duration::from_secs(40), (tool.run)(args, c)).await {
                    Ok(r) => r,
                    Err(_) => dw_core::tools::ToolResult::err("timeout 40 s"),
                }
            }
        };
        out += &format!("{head}{}\n{}\n\n", if r.ok { "  [ok]" } else { "  [FAILED]" }, r.text);
    }
    out
}
fn default_tool_calls() -> Vec<(String, Value)> {
    [
        ("get_quotes", json!({ "symbols": ["EURUSD", "gold", "SPX", "nonsense"] })),
        ("get_price_history", json!({ "symbol": "EURUSD", "bars": 5 })),
        ("get_economic_calendar", json!({ "days_ahead": 3, "min_impact": "high" })),
        ("get_news", json!({ "max": 3 })),
        ("get_squawk", json!({ "max": 5 })),
        ("get_macro_data", json!({ "country": "France" })),
        ("get_macro_data", json!({ "country": "USD", "indicator": "inflation" })),
        ("get_central_banks", json!({})),
        ("get_central_banks", json!({ "bank": "ECB" })),
        ("get_cot", json!({ "market": "EUR", "weeks": 3 })),
        ("get_retail_sentiment", json!({ "symbol": "EURUSD" })),
        ("get_risk_sentiment", json!({})),
        ("get_bank_forecasts", json!({ "market": "EURUSD" })),
        ("get_bank_research", json!({ "max": 3 })),
        ("get_market_hours", json!({})),
        ("get_technical_read", json!({ "symbol": "XAUUSD" })),
        ("get_liquidity_pools", json!({ "symbol": "EURUSD" })),
        ("get_seasonality", json!({ "symbol": "XAUUSD" })),
        ("get_fundamental_scores", json!({})),
        ("get_track_record", json!({ "trades": 3 })),
        ("get_technical_coverage", json!({})),
        ("get_technical_data", json!({})),
        ("get_technical_data", json!({ "timeframe": "3h" })),
        ("get_technical_data", json!({ "columns": ["nonsense"] })),
        ("get_footprint", json!({ "timeframe": "15m", "bars": 6, "ladder": "last" })),
        ("get_order_book", json!({ "end": "2026-11-18 14:00" })),
        ("get_open_interest", json!({ "rows": 6 })),
        ("get_macro_chains", json!({})),
        ("get_macro_chains", json!({ "query": "united states inflation" })),
        ("get_macro_facts", json!({ "chain": "rate:us", "last": 6 })),
        ("get_macro_facts", json!({ "chain": "nonsense" })),
        ("bt_indicators", json!({ "query": "rsi" })),
        ("bt_trials", json!({})),
    ]
    .into_iter()
    .map(|(n, a)| (n.to_string(), a))
    .collect()
}

/// The Qt app's DW_AI_MLTEST=<file>: the "ml" skill's tools one after the other as environment 1 (the trainings are named
/// after it), "@last" standing for the run the last ml_train started; DW_AI_MLTEST_CALLS=<json file> ([["tool", {args}], …])
/// replaces the list, DW_AI_MLTEST_SKIP=<n> starts at call n. Each result written as "### name args" then "[ok] " or
/// "[REFUSED/FAILED] " and the text.
async fn ml_test(calls: Vec<(String, Value)>, skip: usize) -> String {
    let calls = if calls.is_empty() { default_ml_calls() } else { calls };
    let run_re = regex::Regex::new(r"run (\d{8}-\d{6}-[0-9a-f]+)").unwrap();
    let mut last = String::new();
    let mut out = String::new();
    for (name, mut args) in calls.into_iter().skip(skip) {
        if args.get("run_id").and_then(|v| v.as_str()) == Some("@last") {
            args["run_id"] = json!(last);
        }
        out += &format!("### {name} {args}\n");
        let Some(tool) = clock::find(&name) else {
            out += "no such tool\n\n";
            continue;
        };
        let r = (tool.run)(args, clock::caller(0, "test")).await;
        out += &format!("{}{}\n\n", if r.ok { "[ok] " } else { "[REFUSED/FAILED] " }, r.text);
        if name == "ml_train" {
            if let Some(m) = run_re.captures(&r.text) {
                last = m[1].to_string();
            }
        }
    }
    out
}
fn default_ml_calls() -> Vec<(String, Value)> {
    let ds = "prices-eurusd-1d";
    [
        ("ml_status", json!({})),
        ("ml_methods", json!({})),
        ("ml_methods", json!({ "family": "reinforcement" })),
        ("ml_load_dataset", json!({ "source": "prices", "key": "EURUSD", "interval": "1d" })),
        ("ml_datasets", json!({})),
        ("ml_read_dataset", json!({ "dataset_id": ds, "columns": ["close", "rsi_14"], "last_rows": 3 })),
        ("ml_read_dataset", json!({ "dataset_id": "../../Preferences/x" })),
        ("ml_train", json!({ "dataset_id": ds, "family": "supervised", "algorithm": "kmeans", "target": "close" })),
        ("ml_train", json!({ "dataset_id": ds, "family": "supervised", "algorithm": "hist_gb", "target": "closing_price" })),
        ("ml_train", json!({ "dataset_id": ds, "family": "supervised", "algorithm": "hist_gb", "target": "close", "features": ["rsi_14", "sentiment"] })),
        ("ml_train", json!({ "dataset_id": ds, "family": "supervised", "algorithm": "hist_gb", "target": "close", "params": { "n_trees": 50 } })),
        ("ml_train", json!({ "dataset_id": ds, "family": "supervised", "algorithm": "hist_gb", "target": "close", "target_transform": "direction", "horizon": 5,
                             "params": { "n_estimators": 99999, "learning_rate": 0.1 } })),
        ("ml_train", json!({ "dataset_id": ds, "family": "unsupervised", "algorithm": "kmeans" })),
        ("ml_run", json!({ "run_id": "@last", "wait_seconds": 25 })),
        ("ml_run_rows", json!({ "run_id": "@last", "last_rows": 3 })),
        ("ml_train", json!({ "dataset_id": ds, "family": "reinforcement", "algorithm": "q_learning", "target": "close", "params": { "episodes": 20 } })),
        ("ml_run", json!({ "run_id": "@last", "wait_seconds": 25 })),
        ("ml_runs", json!({ "last": 3 })),
    ]
    .into_iter()
    .map(|(n, a)| (n.to_string(), a))
    .collect()
}

pub fn register(r: &mut Registry) {
    // the CDN hosts a download is redirected to (seen 2026-11-16: us.aws.cdn.hf.co)
    r.source(Source {
        id: "huggingface".into(),
        publisher: "Hugging Face Hub".into(),
        hosts: ["huggingface.co", "us.aws.cdn.hf.co", "eu.aws.cdn.hf.co", "cas-bridge.xethub.hf.co", "cdn-lfs.hf.co", "cdn-lfs-us-1.hf.co", "cdn-lfs-eu-1.hf.co",
            "cdn-lfs.huggingface.co", "cdn-lfs-us-1.huggingface.co"].iter().map(|s| s.to_string()).collect(),
        access: Access::Keyless,
        pace_ms: 500,
        data: "Model search, model cards and files of local models (GGUF); downloads come from Hugging Face's CDN".into(),
        terms: "Public Hub API (robots.txt allows all). Each model has its own licence, shown before download; gated models need the user's token and their acceptance of the model's terms on huggingface.co".into(),
        pages: vec!["ai/models".into()],
        key_name: "huggingface".into(),
        ..Default::default()
    });
    // the Claude window with the user's own API key (assistant.rs); nothing is sent before a question
    r.source(Source {
        id: assistant::SOURCE_ID.into(),
        publisher: "Anthropic (Claude API)".into(),
        hosts: vec![assistant::HOST.into()],
        access: Access::Key,
        key_name: assistant::SOURCE_ID.into(),
        pace_ms: 0,
        parallel: 4,
        data: "The Claude window (Cmd+M) when it is set to an API key: the conversation, and the Deepwater data Claude's tools read to answer it, are sent to Claude".into(),
        terms: "The user's own API key (platform.claude.com › API keys), billed per token by Anthropic under its commercial terms; nothing is sent until a question is asked in the window".into(),
        pages: vec!["ai/models".into()],
        ..Default::default()
    });
    for t in tools::all() {
        r.tool(t);
    }

    r.on_start(|| {
        let _ = engine::engines(); // conversations loaded
        slots::apply_hooks();
        mcp_server::start_external();
        evaluation::resume_forward();
        evaluation::apply_hooks();
        tokio::task::spawn_blocking(tools::backtest::import_ledgers);
        // the login shell's PATH (claudecode::environment) asked now, off the requests that will need it
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        tokio::task::spawn_blocking(claudecode::login_path);
        if let Ok(f) = std::env::var("DW_AI_MLTEST") {
            let calls: Vec<(String, Value)> = std::env::var("DW_AI_MLTEST_CALLS").ok().and_then(|p| std::fs::read(p).ok())
                .and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
            let skip: usize = std::env::var("DW_AI_MLTEST_SKIP").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
            tokio::spawn(async move {
                if skip == 0 {
                    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                }
                let out = ml_test(calls, skip).await;
                let _ = std::fs::write(f, out);
            });
        }
        if let Ok(f) = std::env::var("DW_AI_TOOLTEST") {
            tokio::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                let out = tool_test(ToolTest { calls: vec![], env: -1 }).await;
                let _ = std::fs::write(f, out);
            });
        }
    });

    // ------------------------------------------------------------------------------------------- skills and slots
    r.method("ai.skills", |_: Value| async { Ok(skills::skills()) });
    r.method("ai.slots", |_: Value| async { Ok(slots_view()) });
    r.method("ai.load", |a: EnvArg| async move {
        slots::load(a.env, &a.repo, &a.file);
        Ok(slots_view())
    });
    r.method("ai.eject", |a: EnvArg| async move {
        slots::eject(a.env);
        Ok(slots_view())
    });
    // a lit cube dropped on another: its model moves
    r.method("ai.move", |a: EnvArg| async move {
        let to = a.to.max(0) as usize;
        let s = slots::slot(a.env);
        if !s.is_empty() && to != a.env && to < slots::COUNT {
            slots::eject(a.env);
            slots::load(to, &s.repo, &s.file);
        }
        Ok(slots_view())
    });
    r.method("ai.setSkill", |a: EnvArg| async move {
        slots::set_skill(a.env, &a.id, a.on);
        Ok(slots::skills(a.env))
    });
    // the EVALUATION dialog's OK: on (a moment) or off, and blind (a new secret seed, or the one it had)
    r.method("ai.setAsOf", |a: EnvArg| async move {
        let seed = slots::blind_seed(a.env);
        let on = a.as_of > 0;
        let new_seed = if on && a.blind { if seed != 0 { seed } else { (uuid::Uuid::new_v4().as_u128() as u32) | 1 } } else { 0 };
        slots::set_blind(a.env, new_seed);
        slots::set_as_of(a.env, if on { a.as_of } else { 0 });
        Ok(slots_view())
    });

    // ------------------------------------------------------------------------------------------- the conversation
    r.method("ai.chat", |a: EnvArg| async move { Ok(engine::at(a.env).map(|e| e.view(a.from)).unwrap_or(Value::Null)) });
    r.method("ai.start", |a: EnvArg| async move {
        if let Some(e) = engine::at(a.env) {
            e.start();
        }
        Ok(())
    });
    r.method("ai.ask", |a: EnvArg| async move { Ok(engine::at(a.env).map(|e| e.ask(&a.text)).unwrap_or(false)) });
    r.method("ai.cancel", |a: EnvArg| async move {
        if let Some(e) = engine::at(a.env) {
            e.cancel();
        }
        Ok(())
    });
    r.method("ai.clear", |a: EnvArg| async move {
        if let Some(e) = engine::at(a.env) {
            e.clear();
        }
        Ok(())
    });
    r.method("ai.systemPrompt", |a: EnvArg| async move {
        Ok(if engine::at(a.env).map(|e| e.is_claude()).unwrap_or(false) { engine::claude_system_prompt(a.env) } else { engine::system_prompt(a.env) })
    });
    r.method("ai.tools", |_: Value| async { Ok(dw_core::tools::all().iter().map(dw_core::tools::info).collect::<Vec<_>>()) });
    r.method("ai.toolTest", |a: ToolTest| async move { Ok(tool_test(a).await) });
    // the same as DW_AI_MLTEST, on demand: {calls?: [["tool", {args}], …], skip?: n}
    r.method("ai.mlTest", |a: Value| async move {
        let calls: Vec<(String, Value)> = serde_json::from_value(a["calls"].clone()).unwrap_or_default();
        Ok(ml_test(calls, a["skip"].as_u64().unwrap_or(0) as usize).await)
    });

    // ------------------------------------------------------------------------------------------- the model hub
    r.method("ai.hub.search", |a: HubArg| async move {
        let (models, error) = modelhub::search(&a.query, a.gguf, &a.sort).await;
        Ok(json!({ "models": models, "error": error }))
    });
    r.method("ai.hub.details", |a: HubArg| async move { Ok(modelhub::details(&a.repo).await) });
    r.method("ai.hub.state", |_: Value| async { Ok(modelhub::state()) });
    r.method("ai.hub.download", |a: HubArg| async move {
        let f = a.file.ok_or_else(|| anyhow::anyhow!("no file"))?;
        modelhub::download(&a.repo, &f, &a.license);
        Ok(modelhub::state())
    });
    r.method("ai.hub.pause", |a: HubArg| async move {
        modelhub::pause(&a.key);
        Ok(modelhub::state())
    });
    r.method("ai.hub.resume", |a: HubArg| async move {
        modelhub::resume(&a.key);
        Ok(modelhub::state())
    });
    r.method("ai.hub.cancel", |a: HubArg| async move {
        modelhub::cancel(&a.key);
        Ok(modelhub::state())
    });
    r.method("ai.hub.remove", |a: HubArg| async move {
        let file = a.file.as_ref().map(|f| f.path.clone()).unwrap_or_else(|| a.path.clone());
        // off the async workers: it waits up to 3 s for a runner to let the file go
        tokio::task::spawn_blocking(move || modelhub::remove(&a.repo, &file)).await?.map_err(anyhow::Error::msg)?;
        Ok(modelhub::state())
    });
    r.method("ai.hub.setToken", |a: HubArg| async move {
        modelhub::set_token(&a.token);
        Ok(modelhub::has_token())
    });

    // ------------------------------------------------------------------------------------------- Claude Code, MCP
    r.method("ai.claude.status", |_: Value| async {
        Ok(json!({ "status": claudecode::status(), "model": claudecode::model(), "effort": claudecode::effort(), "models": claudecode::MODELS, "efforts": claudecode::EFFORTS }))
    });
    r.method("ai.claude.refresh", |_: Value| async {
        claudecode::refresh().await;
        Ok(claudecode::status())
    });
    r.method("ai.claude.setModel", |a: ClaudeArg| async move {
        claudecode::set_model(&a.alias);
        Ok(())
    });
    r.method("ai.claude.setEffort", |a: ClaudeArg| async move {
        claudecode::set_effort(&a.alias);
        Ok(())
    });
    // ------------------------------------------------------------------------------------------- the Claude window
    r.method("ai.assistant.view", |a: EnvArg| async move { Ok(assistant::view(a.from)) });
    r.method("ai.assistant.ask", |a: EnvArg| async move { Ok(assistant::ask(&a.text)) });
    r.method("ai.assistant.cancel", |_: Value| async {
        assistant::cancel();
        Ok(())
    });
    r.method("ai.assistant.clear", |_: Value| async { Ok(assistant::clear()) });
    r.method("ai.assistant.config", |_: Value| async { Ok(assistant::config()) });
    r.method("ai.assistant.setConfig", |a: Value| async move {
        assistant::set_config(&a);
        Ok(assistant::config())
    });
    r.method("ai.assistant.test", |_: Value| async { Ok(assistant::test().await) });
    r.method("ai.mcp.state", |_: Value| async { Ok(mcp_view()) });
    r.method("ai.mcp.setExternal", |a: ClaudeArg| async move {
        mcp_server::set_external_enabled(a.on);
        Ok(mcp_view())
    });
    r.method("ai.mcp.setClaudeCode", |a: ClaudeArg| async move {
        let r = mcp_bridge::set_in_claude_code(a.on).await;
        Ok(json!({ "ok": r.is_ok(), "error": r.err().unwrap_or_default(), "state": mcp_view() }))
    });
    r.method("ai.mcp.setClaudeDesktop", |a: ClaudeArg| async move {
        let r = mcp_bridge::set_in_claude_desktop(a.on);
        Ok(json!({ "ok": r.is_ok(), "error": r.err().unwrap_or_default(), "state": mcp_view() }))
    });

    // ------------------------------------------------------------------------------------------- evaluation
    r.method("ai.eval.status", |a: EnvArg| async move { Ok(evaluation::status(a.env)) });
    r.method("ai.eval.probe", |a: EnvArg| async move { Ok(evaluation::start_probe(a.env)) });
    r.method("ai.eval.run", |a: evaluation::EvalSpec| async move { Ok(evaluation::start_protocol(a)) });
    r.method("ai.eval.stop", |_: Value| async {
        evaluation::stop();
        Ok(())
    });
    r.method("ai.eval.forward", |a: Value| async move {
        let spec: evaluation::EvalSpec = serde_json::from_value(a["spec"].clone()).unwrap_or_default();
        Ok(evaluation::start_forward(spec, a["stepHours"].as_i64().unwrap_or(6)))
    });
    r.method("ai.eval.stopForward", |a: EnvArg| async move {
        evaluation::stop_forward(a.env);
        Ok(())
    });
}

/// `Deepwater --mcp-stdio`: the read_data tools listed without the app's registry, then the stdio loop. The exit code.
pub fn mcp_stdio() -> i32 {
    mcp_bridge::run(tools::read_data().into_iter().filter(mcp_server::external_tool).collect())
}
