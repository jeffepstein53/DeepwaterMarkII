//! Tools the AI models call (the Qt app's ai::ToolDef / ai::Tools, src/ai/Tools.h). Any domain declares its tools in
//! its own `register` with `r.tool(ToolDef { … })`; ai::Engine (the cubes' models) and the MCP server (Claude Code /
//! Desktop) list and run them from here, so a domain's tools need no edit of the AI crate.
//!
//! The user's rule: data reaches a model only through a skill's tool, never pasted into the prompt or the question.
//! Each tool belongs to one skill (a tick box on a cube); the dispatcher checks it again when the call arrives.
//! Clock (the evaluation mode): Live tools are REFUSED in evaluation mode; AsOf tools honour `caller.as_of`;
//! Timeless tools hold no market data. A new tool is Live (closed by default) until it honours the clock.
use serde::Serialize;
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Clock {
    #[default]
    Live,
    AsOf,
    Timeless,
}

/// Who calls a tool (set by the dispatcher).
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCaller {
    /// The cube (environment) index, -1 for Claude Code / Desktop through MCP.
    pub env: i32,
    pub model: String,
    /// Evaluation mode: the moment the tools must answer as of (nothing later).
    pub as_of: Option<chrono::DateTime<chrono::Utc>>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ToolResult {
    pub ok: bool,
    /// What the model reads (plain text / small tables / JSON).
    pub text: String,
}
impl ToolResult {
    pub fn ok(text: impl Into<String>) -> Self {
        ToolResult { ok: true, text: text.into() }
    }
    pub fn err(text: impl Into<String>) -> Self {
        ToolResult { ok: false, text: text.into() }
    }
}

pub type ToolFut = Pin<Box<dyn Future<Output = ToolResult> + Send>>;
pub type ToolFn = Arc<dyn Fn(Value, ToolCaller) -> ToolFut + Send + Sync>;

#[derive(Clone)]
pub struct ToolDef {
    /// read_page
    pub name: String,
    /// read_data
    pub skill: String,
    /// For the model (English).
    pub description: String,
    /// JSON schema of the arguments.
    pub parameters: Value,
    pub run: ToolFn,
    /// How long the dispatchers wait for the answer (a backtest can run for minutes).
    pub timeout_ms: u64,
    pub clock: Clock,
    /// Third parties' text in the result (news, wire, research): the dispatchers wrap it as data, never instructions.
    pub external: bool,
}

impl ToolDef {
    /// A tool with defaults (30 s, Live, not external); `run` is an async fn(args, caller) -> ToolResult.
    pub fn new<F, Fut>(name: &str, skill: &str, description: &str, parameters: Value, run: F) -> Self
    where
        F: Fn(Value, ToolCaller) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ToolResult> + Send + 'static,
    {
        let run = Arc::new(run);
        ToolDef {
            name: name.into(),
            skill: skill.into(),
            description: description.into(),
            parameters,
            run: Arc::new(move |a, c| {
                let run = run.clone();
                Box::pin(crate::i18n::english(async move { run(a, c).await }))
            }),
            timeout_ms: 30_000,
            clock: Clock::Live,
            external: false,
        }
    }
    pub fn timeout_ms(mut self, ms: u64) -> Self {
        self.timeout_ms = ms;
        self
    }
    pub fn clock(mut self, c: Clock) -> Self {
        self.clock = c;
        self
    }
    pub fn external(mut self) -> Self {
        self.external = true;
        self
    }
}

/// A tool as listed (no handler).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolInfo {
    pub name: String,
    pub skill: String,
    pub description: String,
    pub parameters: Value,
    pub timeout_ms: u64,
    pub clock: Clock,
    pub external: bool,
}

static TOOLS: parking_lot::RwLock<&'static [ToolDef]> = parking_lot::RwLock::new(&[]);

pub(crate) fn install(list: Vec<ToolDef>) {
    let mut all: Vec<ToolDef> = self::all().to_vec();
    all.extend(list);
    let mut seen = std::collections::HashSet::new();
    for t in &all {
        if !seen.insert(t.name.clone()) {
            panic!("tool {} registered twice", t.name);
        }
    }
    // one leak per install (see sources::install)
    *TOOLS.write() = Box::leak(all.into_boxed_slice());
}

pub fn all() -> &'static [ToolDef] {
    *TOOLS.read()
}
pub fn find(name: &str) -> Option<&'static ToolDef> {
    all().iter().find(|t| t.name == name)
}
pub fn for_skills(skills: &[String]) -> Vec<&'static ToolDef> {
    all().iter().filter(|t| skills.iter().any(|s| s == &t.skill)).collect()
}
pub fn info(t: &ToolDef) -> ToolInfo {
    ToolInfo {
        name: t.name.clone(),
        skill: t.skill.clone(),
        description: t.description.clone(),
        parameters: t.parameters.clone(),
        timeout_ms: t.timeout_ms,
        clock: t.clock,
        external: t.external,
    }
}

/// Runs a tool with its timeout and the clock rule (no skill check: the dispatcher does it, it knows the cube).
pub async fn run(name: &str, args: Value, caller: ToolCaller) -> ToolResult {
    let Some(t) = find(name) else { return ToolResult::err(format!("unknown tool {name}")) };
    if caller.as_of.is_some() && t.clock == Clock::Live {
        return ToolResult::err(format!("{name} reads the present: not available in evaluation mode"));
    }
    match tokio::time::timeout(std::time::Duration::from_millis(t.timeout_ms), (t.run)(args, caller)).await {
        Ok(r) => r,
        Err(_) => ToolResult::err(format!("{name} gave no answer within {} s", t.timeout_ms / 1000)),
    }
}
