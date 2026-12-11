//! Runs the model of one AI › Agents environment (the Qt app's ai::Engine): one deepwater-llm process per lit cube
//! (dw-llm-helper, the Tauri sidecar found next to the app's executable), started inside a sandbox (sandbox.rs: macOS's
//! sandbox-exec, Landlock and seccomp on Linux, an AppContainer and a job on Windows). No network, no other file, no
//! other process, nothing of another environment.
//!
//! The conversation belongs to the environment: <data>/ai/env-N/conversation.json (the Qt app's file), sent whole at each
//! turn (the runner reuses its cache for the part it has already read). The model is told it is offline and sees no data.
//!
//! Skills: the system prompt lists the tools of the skills the environment grants (dw_core::tools), in the <tool_call>
//! format most open models are trained on (Hermes / Qwen). When an answer holds tool calls, the app checks the skill
//! again, runs them, records them (role "tool", <env>/tool-journal.jsonl) and asks the model to go on, at most 6 rounds.
//!
//! Claude Code in a cube (claudecode.rs): no resident process. Each question runs `claude -p` in the environment's folder,
//! stream-json out, with every built-in tool off (--tools ""), no settings, hooks, plugins or MCP servers of the user's own
//! (--setting-sources "", --strict-mcp-config) except Deepwater's (mcp_server.rs: the tools of the cube's skills, checked
//! again at each call, recorded through record_tool). The conversation goes on with --resume (<env>/claude-session.json).
//!
//! Start policy: dropping a model on a cube starts its engine (the model loads in memory); at app start the cubes are
//! restored but their engines start only when needed (first message, or opening the chat). EJECT stops the process.
//! Events: "ai" {kind: "engine" | "messages" | "text" | "tool", env}.
use crate::clock::{self, EXTERNAL_RULE};
use crate::{blind, claudecode, mcp_server, modelhub, sandbox, slots};
use chrono::{DateTime, Local, Utc};
use dw_core::i18n::{tr, trf};
use dw_core::{paths, settings};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub enum State {
    #[default]
    Off,
    Starting,
    Ready,
    Busy,
    Failed,
}

/// Translated short label for pills.
pub fn state_label(s: State) -> String {
    match s {
        State::Off => tr("ai", "STANDBY"),
        State::Starting => tr("ai", "LOADING"),
        State::Ready => tr("ai", "READY"),
        State::Busy => tr("ai", "ANSWERING"),
        State::Failed => tr("ai", "FAILED"),
    }
}

/// One message of conversation.json: role "user" | "assistant" | "tool" (a tool call made by the app for the model, and
/// its result) | "clock" (the evaluation clock changed here) | "report" (the app's own report, never sent to the model).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Msg {
    pub role: String,
    #[serde(default)]
    pub text: String,
    /// ISO, the local time without offset (the Qt app's QDateTime::currentDateTime().toString(Qt::ISODate))
    #[serde(default)]
    pub at: String,
    /// assistant: file name of the model that answered
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model: String,
    /// assistant: the runner's done event (tokens, ms, reason); clock: {as_of, blind}
    #[serde(default, skip_serializing_if = "is_empty_obj")]
    pub stats: Value,
    /// tool: {"name", "arguments"}
    #[serde(default, skip_serializing_if = "is_empty_obj")]
    pub call: Value,
    /// tool: false when refused or failed
    #[serde(default = "yes", skip_serializing_if = "skip_ok")]
    pub ok: bool,
}
fn yes() -> bool {
    true
}
fn is_empty_obj(v: &Value) -> bool {
    v.is_null() || v.as_object().map(|o| o.is_empty()).unwrap_or(false)
}
fn skip_ok(_: &bool) -> bool {
    false
}
impl Msg {
    pub(crate) fn new(role: &str, text: &str) -> Msg {
        Msg { role: role.into(), text: text.into(), at: now_local(), stats: Value::Null, call: Value::Null, ok: true, model: String::new() }
    }
    pub fn at_ms(&self) -> i64 {
        parse_at(&self.at)
    }
}
fn now_local() -> String {
    Local::now().format("%Y-%m-%dT%H:%M:%S").to_string()
}
/// Unix ms of an "at" (with or without an offset; without: local time).
pub fn parse_at(s: &str) -> i64 {
    if let Ok(t) = DateTime::parse_from_rfc3339(s) {
        return t.timestamp_millis();
    }
    chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f")
        .ok()
        .and_then(|n| n.and_local_timezone(Local).earliest())
        .map(|t| t.timestamp_millis())
        .unwrap_or(0)
}

const MAX_ROUNDS: u32 = 6;
const MAX_CLAUDE_CALLS: u32 = 20;
// The conversation keeps its latest messages only: it is written whole to conversation.json at every event and sent
// whole to the model, and a model in a tool loop adds thousands of characters a round.
const KEEP_MESSAGES: usize = 400;
const KEEP_CHARS: usize = 1_000_000;

struct Runner {
    id: u64,
    tx: mpsc::UnboundedSender<String>,
    retire: Option<oneshot::Sender<()>>,
}
struct Cc {
    id: u64,
    pid: Option<u32>,
    retire: Option<oneshot::Sender<()>>,
    /// the Claude session this run was started on (on_claude_line: a late "init" of a replaced session is ignored)
    sid: String,
}

#[derive(Default)]
struct St {
    state: State,
    error: String,
    device: String,
    ctx: i64,
    model_file: String,
    model_path: String,
    tps: f64,
    pending: bool,
    messages: Vec<Msg>,
    req_id: i64,
    gen: u64,
    round: u32,
    failed_rounds: u32,
    cancel_tools: bool,
    question_id: String,
    question_calls: u32,
    runner: Option<Runner>,
    next_id: u64,
    exiting: u32,
    start_when_free: bool,
    err_tail: String,
    cc: Option<Cc>,
    cc_err: String,
    cc_thinking: bool,
    cc_result: bool,
    cc_retried: bool,
    cc_stopped: bool,
    cc_calls: u32,
    active_tool: Value,
    active_since: Option<DateTime<Utc>>,
}

pub struct Engine {
    index: usize,
    s: Mutex<St>,
}

pub fn engines() -> &'static [Arc<Engine>] {
    static E: OnceLock<Vec<Arc<Engine>>> = OnceLock::new();
    E.get_or_init(|| (0..slots::COUNT).map(|i| Arc::new(Engine::new(i))).collect())
}
pub fn at(i: usize) -> Option<Arc<Engine>> {
    engines().get(i).cloned()
}

/// A model dropped on a cube loads at once; EJECT or a move stops the process that held it.
pub fn slot_changed(i: usize) {
    if let Some(e) = at(i) {
        e.stop();
        if !slots::slot(i).is_empty() {
            e.start();
        }
    }
}
/// The evaluation clock changed (on, off, another date, blind): what the model read before must not follow it, or a
/// conversation begun in the present would carry the future into the evaluation.
pub fn clock_changed(i: usize) {
    if let Some(e) = at(i) {
        let (busy, pending) = { let s = e.s.lock(); (s.state == State::Busy, s.pending) };
        if busy || pending {
            e.cancel();
        }
        e.sync_clock(false);
    }
}

fn fingerprint16(text: &str) -> String {
    hex::encode(Sha256::digest(text.as_bytes()))[..16].to_string()
}

/// The answer as the model should see it again: without its reasoning block (<think>…</think>).
pub fn without_thinking(t: &str) -> String {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    let re = RE.get_or_init(|| regex::Regex::new(r"(?s)<think>.*?</think>\s*").unwrap());
    let mut o = re.replace_all(t, "").to_string();
    if let Some(open) = o.find("<think>") {
        o.truncate(open); // an answer stopped while still thinking
    }
    o.trim().to_string()
}

/// The <tool_call>{"name":…,"arguments":{…}}</tool_call> blocks of an answer (an unclosed last block counts too).
pub fn tool_calls(answer: &str) -> Vec<Value> {
    let mut out = vec![];
    let mut from = 0;
    while let Some(a) = answer[from..].find("<tool_call>").map(|x| x + from) {
        let b = answer[a..].find("</tool_call>").map(|x| x + a);
        let body = answer[a + 11..b.unwrap_or(answer.len())].trim();
        let mut o = serde_json::from_str::<Value>(body).ok().filter(|v| v.is_object()).unwrap_or(Value::Object(Map::new()));
        // some models send the arguments as a JSON string
        if let Some(s) = o.get("arguments").and_then(|v| v.as_str()).map(String::from) {
            o["arguments"] = serde_json::from_str::<Value>(&s).ok().filter(|v| v.is_object()).unwrap_or(json!({}));
        }
        if o.as_object().map(|m| m.is_empty()).unwrap_or(true) {
            o = json!({ "name": "", "raw": body.chars().take(300).collect::<String>() });
        }
        out.push(o);
        match b {
            Some(b) => from = b + 12,
            None => break,
        }
    }
    out
}

fn trim_conversation(msgs: &mut Vec<Msg>) {
    let mut chars: usize = msgs.iter().map(|m| m.text.chars().count()).sum();
    let mut drop = 0;
    while drop < msgs.len() && (msgs.len() - drop > KEEP_MESSAGES || chars > KEEP_CHARS) {
        chars -= msgs[drop].text.chars().count();
        drop += 1;
    }
    // from a question on: an answer or a tool result without the question it belongs to would mislead the model
    if drop > 0 {
        while drop < msgs.len() && msgs[drop].role != "user" {
            drop += 1;
        }
        msgs.drain(..drop);
    }
}

fn lang_name() -> &'static str {
    if dw_core::i18n::code() == "fr" { "French" } else { "English" }
}

/// "Today is …", or in evaluation mode the moment the tools answer as of (the model is told; the tools enforce it).
fn today_line(env: usize) -> String {
    let as_of = slots::as_of(env);
    if as_of <= 0 {
        return format!("Today is {}.", Local::now().format("%Y-%m-%d"));
    }
    let m = clock::mask_for(env as i32);
    if m.on {
        return format!("EVALUATION MODE, BLIND: the date is {} UTC. The market is called {}; its name, the dates and its price level are masked on purpose. Every tool answers as of that moment and refuses anything later; the tools that only know the present are off. Reason only from what the tools give you.", blind::shift_date(&m, as_of), blind::alias(&m));
    }
    format!("EVALUATION MODE: the date is {}. Every tool answers as of that moment and refuses anything later; the tools that only know the present are off. Reason only from what the tools give you: do not use anything you may remember about markets or events after that date.", clock::as_of_stamp(as_of))
}

pub fn system_prompt(env: usize) -> String {
    let tools = clock::for_skills(&slots::skills(env));
    if !tools.is_empty() {
        let sigs: Vec<String> = tools
            .iter()
            .map(|t| json!({ "type": "function", "function": { "name": t.name, "description": t.description, "parameters": t.parameters } }).to_string())
            .collect();
        return format!(
            "You are a local AI model running offline inside Deepwater, a trading terminal, in isolated environment {}. You have no internet access and no access to the user's files. You can read the data Deepwater shows, but ONLY through the tools below: you do not know any current price, figure, date of release or news until a tool result gives it to you. Rules: call a tool before answering any question about markets, news, the economy or positioning; quote figures exactly as the tool results give them, with their time; never invent or estimate a missing figure: say what you could not read. {EXTERNAL_RULE} {} Answer in the language of the user's message (the app is set to {}).\n\n# Tools\n\nYou may call one or more functions to assist with the user query.\n\nYou are provided with function signatures within <tools></tools> XML tags:\n<tools>\n{}\n</tools>\n\nFor each function call, return a json object with function name and arguments within <tool_call></tool_call> XML tags:\n<tool_call>\n{{\"name\": <function-name>, \"arguments\": <args-json-object>}}\n</tool_call>",
            env + 1,
            today_line(env),
            lang_name(),
            sigs.join("\n")
        );
    }
    format!(
        "You are a local AI model running offline inside Deepwater, a trading terminal, in isolated environment {}. You have no internet access and no access to Deepwater's data, market prices, news or the user's files, and you have no tools. Never make up prices, figures, news or events: when asked for them, say you cannot see them. {} Answer in the language of the user's message (the app is set to {}).",
        env + 1,
        today_line(env),
        lang_name()
    )
}

pub fn claude_system_prompt(env: usize) -> String {
    format!(
        "You are Claude, running through Claude Code inside Deepwater, a trading terminal, in its AI environment {}. Your built-in tools (shell, files, web search and fetch, sub-agents) are switched off. You can read Deepwater's data ONLY through the tools of the MCP server \"deepwater\", when this environment grants them: if you have none, you cannot see any Deepwater data. You do not know any current price, figure, release or news until a tool result gives it to you. Rules: call a tool before answering any question about markets, news, the economy or positioning; quote figures exactly as the tool results give them, with their time; never invent or estimate a missing figure: say what you could not read. {EXTERNAL_RULE} {} Answer in the language of the user's message (the app is set to {}), concisely, in Markdown.",
        env + 1,
        today_line(env),
        lang_name()
    )
}

impl Engine {
    fn new(index: usize) -> Engine {
        let e = Engine { index, s: Mutex::new(St::default()) };
        e.load();
        e
    }
    pub fn index(&self) -> usize {
        self.index
    }
    fn folder(&self) -> PathBuf {
        slots::folder(self.index)
    }
    fn emit(&self, kind: &str) {
        dw_core::events::emit("ai", json!({ "kind": kind, "env": self.index }));
    }
    pub fn is_claude(&self) -> bool {
        let s = slots::slot(self.index);
        claudecode::is_key(&s.repo, &s.file)
    }
    pub fn state(&self) -> State {
        self.s.lock().state
    }
    pub fn pending(&self) -> bool {
        self.s.lock().pending
    }
    pub fn device(&self) -> String {
        self.s.lock().device.clone()
    }
    pub fn messages(&self) -> Vec<Msg> {
        self.s.lock().messages.clone()
    }
    pub fn message_count(&self) -> usize {
        self.s.lock().messages.len()
    }
    pub fn question_id(&self) -> String {
        self.s.lock().question_id.clone()
    }
    pub fn active_tool(&self) -> (Value, Option<DateTime<Utc>>) {
        let s = self.s.lock();
        (s.active_tool.clone(), s.active_since)
    }

    /// For the interface: the engine's state and the messages from `from` on.
    pub fn view(&self, from: usize) -> Value {
        let s = self.s.lock();
        let msgs: Vec<Value> = s.messages.iter().enumerate().skip(from).map(|(i, m)| {
            let mut v = serde_json::to_value(m).unwrap_or(Value::Null);
            v["atMs"] = json!(m.at_ms());
            v["index"] = json!(i);
            v["ok"] = json!(m.ok);
            v
        }).collect();
        json!({
            "env": self.index, "state": s.state, "stateLabel": state_label(s.state), "error": s.error, "device": s.device, "context": s.ctx,
            "tps": s.tps, "pending": s.pending, "modelFile": s.model_file, "count": s.messages.len(), "from": from, "messages": msgs,
            "questionId": s.question_id, "activeTool": s.active_tool, "activeSince": s.active_since.map(|t| t.timestamp_millis()),
            "isClaude": self.is_claude(),
        })
    }

    fn set_state(&self, s: &mut St, st: State, err: &str) -> bool {
        if st == State::Failed {
            s.pending = false; // nothing will answer it; ask() takes a new question again
        }
        if s.state == st && s.error == err {
            return false;
        }
        s.state = st;
        s.error = err.into();
        true
    }
    fn set_state_emit(&self, st: State, err: &str) {
        let changed = { let mut s = self.s.lock(); self.set_state(&mut s, st, err) };
        if changed {
            self.emit("engine");
        }
    }

    // -------------------------------------------------------------------------------------- conversation file
    fn load(&self) {
        let path = self.folder().join("conversation.json");
        if !paths::inside_no_link(&self.folder(), &path) {
            return; // a link could load any file into the chat
        }
        let Ok(b) = std::fs::read(&path) else { return };
        let v: Value = serde_json::from_slice(&b).unwrap_or(Value::Null);
        let msgs: Vec<Msg> = v["messages"].as_array().into_iter().flatten().filter_map(|m| serde_json::from_value(m.clone()).ok()).collect();
        self.s.lock().messages = msgs;
    }
    fn save_locked(&self, s: &St) {
        let a: Vec<Value> = s.messages.iter().map(|m| {
            let mut o = json!({ "role": m.role, "text": m.text, "at": m.at });
            if !m.model.is_empty() { o["model"] = json!(m.model); }
            if !is_empty_obj(&m.stats) { o["stats"] = m.stats.clone(); }
            if !is_empty_obj(&m.call) { o["call"] = m.call.clone(); o["ok"] = json!(m.ok); }
            o
        }).collect();
        let _ = paths::write_atomic(&self.folder().join("conversation.json"), serde_json::to_string_pretty(&json!({ "messages": a })).unwrap_or_default().as_bytes());
    }
    pub fn append_note(&self, role: &str, text: &str) {
        {
            let mut s = self.s.lock();
            s.messages.push(Msg::new(role, text));
            self.save_locked(&s);
        }
        self.emit("messages");
    }

    // -------------------------------------------------------------------------------------- the clock
    /// The clock the conversation was held under (the last "clock" message's, 0 = the present) against the environment's
    /// now: when they differ, a "clock" message and a new Claude Code session. Also called at each question.
    pub fn sync_clock(&self, force: bool) {
        let now = slots::as_of(self.index);
        let blind_now = if now > 0 { slots::blind_seed(self.index) as f64 } else { 0.0 };
        {
            let mut s = self.s.lock();
            let mut held = 0i64;
            let mut held_blind = 0.0;
            for m in &s.messages {
                if m.role == "clock" {
                    held = m.stats["as_of"].as_f64().unwrap_or(0.0) as i64;
                    held_blind = m.stats["blind"].as_f64().unwrap_or(0.0);
                }
            }
            if !force && held == now && held_blind == blind_now {
                return;
            }
            self.set_claude_session(&uuid::Uuid::new_v4().to_string(), false);
            let mut m = Msg::new("clock", "");
            m.stats = json!({ "as_of": now as f64, "blind": blind_now });
            s.messages.push(m);
            self.save_locked(&s);
        }
        self.emit("messages");
    }
    /// The next question starts afresh (a "clock" line, a new Claude session).
    pub fn fresh_context(&self) {
        self.sync_clock(true);
    }

    // -------------------------------------------------------------------------------------- start / stop
    /// For the environment's current model; no-op when already running it.
    pub fn start(self: &Arc<Self>) {
        let slot = slots::slot(self.index);
        if slot.is_empty() {
            self.stop();
            return;
        }
        if self.is_claude() {
            // nothing stays in memory: each question runs its own `claude -p`
            let has_runner = self.s.lock().runner.is_some();
            if has_runner {
                self.stop();
            }
            let mut s = self.s.lock();
            s.model_file = slot.display_name();
            if s.cc.is_some() {
                return;
            }
            if claudecode::binary().is_none() {
                let ch = self.set_state(&mut s, State::Failed, &tr("ai", "Claude Code is not installed on this computer: see AI › LLM › Integration."));
                drop(s);
                if ch { self.emit("engine"); }
                return;
            }
            if s.device.is_empty() {
                s.device = "Claude Code".into();
            }
            let ch = self.set_state(&mut s, State::Ready, "");
            drop(s);
            if ch { self.emit("engine"); }
            return;
        }
        if self.s.lock().cc.is_some() {
            self.stop();
        }
        let path = modelhub::path_of(&slot.repo, &slot.file).unwrap_or_default();
        let model = std::fs::canonicalize(&path).map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
        {
            let s = self.s.lock();
            if s.runner.is_some() && s.model_path == model && s.state != State::Failed {
                return;
            }
        }
        // a question asked while the model was off waits for it: stop() must not drop it
        let pending = self.s.lock().pending;
        self.stop();
        let mut s = self.s.lock();
        s.pending = pending;
        s.model_file = slot.file.clone();
        s.model_path = model.clone();
        if model.is_empty() {
            let ch = self.set_state(&mut s, State::Failed, &tr("ai", "The model file is missing: download it again in AI › LLM › Local models."));
            drop(s);
            if ch { self.emit("engine"); }
            return;
        }
        // the model stopped before is still freeing its memory: load this one once it is gone
        if s.exiting > 0 {
            s.start_when_free = true;
            let ch = self.set_state(&mut s, State::Starting, "");
            drop(s);
            if ch { self.emit("engine"); }
            return;
        }
        let Some(helper) = dw_llm_helper::path() else {
            let ch = self.set_state(&mut s, State::Failed, &tr("ai", "The model runner (deepwater-llm) is missing from the app."));
            drop(s);
            if ch { self.emit("engine"); }
            return;
        };
        let folder = self.folder();
        let _ = std::fs::create_dir_all(&folder);
        s.next_id += 1;
        let id = s.next_id;
        s.err_tail.clear();
        s.device.clear();
        s.ctx = 0;
        let ctx = (settings::f64("ai.ctx", 16384.0) as i64).clamp(1024, 131072);
        let args = vec!["--model".to_string(), model.clone(), "--ctx".into(), ctx.to_string()];
        let child = match sandbox::spawn_runner(&helper, std::path::Path::new(&model), &args, &folder) {
            Ok(c) => c,
            Err(why) => {
                let ch = self.set_state(&mut s, State::Failed, &why);
                drop(s);
                if ch { self.emit("engine"); }
                return;
            }
        };
        let (tx, rx) = mpsc::unbounded_channel::<String>();
        let (retire_tx, retire_rx) = oneshot::channel::<()>();
        s.runner = Some(Runner { id, tx, retire: Some(retire_tx) });
        let ch = self.set_state(&mut s, State::Starting, "");
        drop(s);
        if ch { self.emit("engine"); }
        let g = dw_core::procs::track(child.id());
        let me = self.clone();
        tokio::spawn(async move { let _g = g; run_runner(me, id, child, rx, retire_rx).await });
    }

    /// Ends the process (EJECT, model change). A stopped process exits on its own (the runner when its input closes,
    /// `claude` on SIGTERM); it is killed if it is still there after 1.5 s.
    pub fn stop(&self) {
        let mut s = self.s.lock();
        s.gen += 1; // a tool round of the process that ends here must not go on with the next one
        s.pending = false;
        s.start_when_free = false;
        if let Some(mut cc) = s.cc.take() {
            terminate(cc.pid);
            if let Some(r) = cc.retire.take() {
                let _ = r.send(());
            }
            s.exiting += 1;
            if !s.messages.is_empty() {
                self.save_locked(&s);
            }
            s.device.clear();
            let ch = self.set_state(&mut s, State::Off, "");
            drop(s);
            if ch { self.emit("engine"); }
            return;
        }
        let Some(mut r) = s.runner.take() else {
            let ch = if s.state != State::Off { self.set_state(&mut s, State::Off, "") } else { false };
            drop(s);
            if ch { self.emit("engine"); }
            return;
        };
        // the runner exits when its input closes (the sender dropped); killed after 1.5 s
        if let Some(t) = r.retire.take() {
            let _ = t.send(());
        }
        drop(r);
        s.exiting += 1;
        // an answer cut short stays in the conversation as it is
        if s.messages.last().map(|m| m.role == "assistant").unwrap_or(false) && s.state == State::Busy {
            self.save_locked(&s);
        }
        let ch = self.set_state(&mut s, State::Off, "");
        drop(s);
        if ch { self.emit("engine"); }
    }

    fn process_gone(self: &Arc<Self>) {
        let start = {
            let mut s = self.s.lock();
            s.exiting = s.exiting.saturating_sub(1);
            if s.exiting == 0 && s.start_when_free {
                s.start_when_free = false;
                true
            } else {
                false
            }
        };
        if start {
            self.start();
        }
    }

    fn on_runner_finished(self: &Arc<Self>, id: u64, code: Option<i32>, crashed: bool) {
        let mut s = self.s.lock();
        if s.runner.as_ref().map(|r| r.id) != Some(id) {
            drop(s);
            return self.process_gone();
        }
        s.runner = None;
        s.gen += 1; // a tool round still waiting ends without touching the Failed state below
        s.pending = false;
        let mut why = s.error.clone();
        if why.is_empty() {
            let tail: Vec<&str> = s.err_tail.trim().lines().collect();
            let tail = tail[tail.len().saturating_sub(3)..].join("\n");
            why = if crashed { tr("ai", "The model runner stopped unexpectedly.") } else { trf("ai", "The model runner exited (code %1).", &[&code.unwrap_or(-1).to_string()]) };
            if !tail.is_empty() {
                why = format!("{why}\n{tail}");
            }
        }
        // the error text is kept: set_state compares it
        s.error.clear();
        self.set_state(&mut s, State::Failed, &why);
        drop(s);
        self.emit("engine");
    }

    fn on_runner_line(self: &Arc<Self>, id: u64, line: &str) {
        let j: Value = serde_json::from_str(line).unwrap_or(Value::Null);
        let ev = j["event"].as_str().unwrap_or("");
        let mut s = self.s.lock();
        if s.runner.as_ref().map(|r| r.id) != Some(id) {
            return;
        }
        match ev {
            "ready" => {
                s.ctx = j["ctx"].as_i64().unwrap_or(0);
                s.device = j["device"].as_str().unwrap_or("").into();
                self.set_state(&mut s, State::Ready, "");
                let pending = s.pending;
                drop(s);
                self.emit("engine");
                if pending {
                    self.send_pending();
                }
            }
            "error" => {
                // the process exits after it: on_runner_finished reports it
                let code = j["code"].as_str().unwrap_or("");
                s.error = match code {
                    "load" => tr("ai", "llama.cpp cannot run this file as a text model: it may be an image, audio or vision model, or an architecture this version does not know."),
                    "context" => tr("ai", "Not enough memory to open the model's context. Free some memory (eject another cube) and retry."),
                    _ => j["message"].as_str().unwrap_or("").into(),
                };
            }
            "token" => {
                if j["id"].as_i64() != Some(s.req_id) || s.messages.last().map(|m| m.role != "assistant").unwrap_or(true) {
                    return;
                }
                let t = j["text"].as_str().unwrap_or("").to_string();
                s.messages.last_mut().unwrap().text.push_str(&t);
                drop(s);
                self.emit("text");
            }
            "done" => {
                if j["id"].as_i64() != Some(s.req_id) {
                    return;
                }
                if let Some(last) = s.messages.last_mut().filter(|m| m.role == "assistant") {
                    last.stats = j.clone();
                    if last.text.is_empty() && j["reason"].as_str() == Some("context") {
                        last.text = tr("ai", "(The message is too long for this model's context.)");
                    }
                }
                let ms = j["gen_ms"].as_f64().unwrap_or(0.0);
                if ms > 0.0 {
                    s.tps = j["gen_tokens"].as_f64().unwrap_or(0.0) * 1000.0 / ms;
                }
                self.save_locked(&s);
                let reason = j["reason"].as_str().unwrap_or("").to_string();
                let calls = s.messages.last().filter(|m| m.role == "assistant").map(|m| !tool_calls(&without_thinking(&m.text)).is_empty()).unwrap_or(false);
                let cancel = s.cancel_tools;
                drop(s);
                self.emit("text");
                if reason == "eog" && calls && !cancel {
                    self.clone().run_tools();
                    return;
                }
                self.journal_answer(&reason);
                self.set_state_emit(State::Ready, "");
            }
            _ => {}
        }
    }

    // -------------------------------------------------------------------------------------- questions
    /// Adds the user's message and asks for an answer (starts the engine if needed). False when not taken.
    pub fn ask(self: &Arc<Self>, text: &str) -> bool {
        let text = text.trim();
        {
            let s = self.s.lock();
            if text.is_empty() || s.state == State::Busy || s.pending {
                return false;
            }
        }
        if slots::slot(self.index).is_empty() {
            return false;
        }
        {
            let mut s = self.s.lock();
            trim_conversation(&mut s.messages); // between two questions: no answer or tool round is under way
        }
        self.sync_clock(false); // the evaluation clock changed since the last question: start afresh
        {
            let mut s = self.s.lock();
            s.messages.push(Msg::new("user", text));
        }
        self.journal_question(text);
        {
            let mut s = self.s.lock();
            s.round = 0;
            s.failed_rounds = 0;
            s.cancel_tools = false;
            s.gen += 1;
            self.save_locked(&s);
        }
        self.emit("messages");
        if self.is_claude() {
            self.clone().run_claude(false);
            return true;
        }
        let ready = {
            let mut s = self.s.lock();
            s.pending = true;
            s.state == State::Ready && s.runner.is_some()
        };
        if ready { self.send_pending() } else { self.start() }
        true
    }

    fn send_pending(&self) {
        let env = self.index;
        let prompt = system_prompt(env);
        let mut s = self.s.lock();
        s.pending = false;
        if s.runner.is_none() || s.messages.last().map(|m| m.role != "user" && m.role != "tool").unwrap_or(true) {
            return;
        }
        let mut msgs = vec![json!({ "role": "system", "content": prompt })];
        let mut responses = String::new(); // consecutive tool results go back as one user turn of <tool_response> blocks
        let flush = |msgs: &mut Vec<Value>, responses: &mut String| {
            if !responses.is_empty() {
                msgs.push(json!({ "role": "user", "content": responses.trim() }));
                responses.clear();
            }
        };
        // after the last change of the evaluation clock: nothing read before it is sent
        let from = s.messages.iter().rposition(|m| m.role == "clock").map(|i| i + 1).unwrap_or(0);
        for m in &s.messages[from..] {
            if m.role == "report" || m.role == "clock" {
                continue; // the app's own notes are not the model's conversation
            }
            if m.role == "tool" {
                if m.call["name"].as_str() == Some("—") {
                    continue; // the app's own stop notes
                }
                responses.push_str(&format!("<tool_response>\n{}\n</tool_response>\n", json!({ "name": m.call["name"].as_str().unwrap_or(""), "content": m.text })));
                continue;
            }
            flush(&mut msgs, &mut responses);
            let t = if m.role == "assistant" { without_thinking(&m.text) } else { m.text.clone() };
            if !t.is_empty() {
                msgs.push(json!({ "role": m.role, "content": t }));
            }
        }
        flush(&mut msgs, &mut responses);
        s.req_id += 1;
        let req = json!({ "cmd": "chat", "id": s.req_id, "messages": msgs,
                          "max_tokens": (settings::f64("ai.maxTokens", 2048.0) as i64).clamp(64, 32768),
                          "temperature": settings::f64("ai.temperature", 0.7) });
        let mut a = Msg::new("assistant", "");
        a.model = s.model_file.clone();
        s.messages.push(a);
        self.set_state(&mut s, State::Busy, "");
        if let Some(r) = &s.runner {
            let _ = r.tx.send(req.to_string() + "\n");
        }
        drop(s);
        self.emit("messages");
        self.emit("engine");
    }

    /// Ends the answer being written.
    pub fn cancel(&self) {
        let mut s = self.s.lock();
        if let Some(cc) = &s.cc {
            let pid = cc.pid;
            s.cc_stopped = true;
            drop(s);
            terminate(pid); // Claude Code ends cleanly on SIGTERM (Windows: killed)
            return;
        }
        if s.state == State::Busy {
            s.cancel_tools = true; // also ends a tool round between two calls
        }
        if s.state == State::Busy && s.runner.is_some() {
            // the request id: a stop read by the runner before it started this answer must not be lost
            let line = format!("{{\"cmd\":\"stop\",\"id\":{}}}\n", s.req_id);
            if let Some(r) = &s.runner {
                let _ = r.tx.send(line);
            }
        } else if s.pending {
            s.pending = false; // still loading: forget the question's answer, keep the question
            drop(s);
            self.emit("engine");
        }
    }

    /// Empties the conversation.
    pub fn clear(&self) {
        {
            let mut s = self.s.lock();
            if s.state == State::Busy {
                return;
            }
            s.messages.clear();
            let _ = std::fs::remove_file(self.folder().join("claude-session.json"));
            claudecode::clear_transcripts(&self.folder(), None); // Claude Code's own copy of the conversation
            self.save_locked(&s);
        }
        self.emit("messages");
    }

    // -------------------------------------------------------------------------------------- tool rounds
    fn run_tools(self: Arc<Self>) {
        let (calls, gen) = {
            let mut s = self.s.lock();
            let calls = s.messages.last().map(|m| tool_calls(&without_thinking(&m.text))).unwrap_or_default();
            s.round += 1;
            if s.round > MAX_ROUNDS {
                let mut m = Msg::new("tool", &trf("ai", "Stopped: the model kept calling tools (%1 rounds).", &[&MAX_ROUNDS.to_string()]));
                m.call = json!({ "name": "—" });
                m.ok = false;
                s.messages.push(m);
                self.save_locked(&s);
                self.set_state(&mut s, State::Ready, "");
                drop(s);
                self.emit("messages");
                self.emit("engine");
                return;
            }
            (calls.into_iter().take(5).collect::<Vec<_>>(), s.gen)
        };
        tokio::spawn(async move {
            let mut any_ok = false;
            // several calls that only read (the read_data skill: quotes, news, calendar, banks…) run together: a round
            // then lasts as long as its slowest call, not the sum. Their answers keep the calls' order.
            let reads_only = calls.len() > 1
                && calls.iter().all(|c| clock::find(c["name"].as_str().unwrap_or("")).map(|t| t.skill == "read_data").unwrap_or(false));
            if reads_only {
                {
                    let mut s = self.s.lock();
                    if gen != s.gen {
                        return;
                    }
                    if s.cancel_tools || s.runner.is_none() {
                        s.cancel_tools = false;
                        self.save_locked(&s);
                        let st = if s.runner.is_some() { State::Ready } else { State::Off };
                        self.set_state(&mut s, st, "");
                        drop(s);
                        self.emit("engine");
                        return;
                    }
                }
                self.begin_tool(&calls[0]); // the page shows the first call while they all run
                let done = futures::future::join_all(calls.iter().map(|call| {
                    let me = self.clone();
                    async move {
                        let t0 = std::time::Instant::now();
                        let r = me.run_call(call, false).await;
                        (r, t0.elapsed().as_millis() as i64)
                    }
                }))
                .await;
                self.end_tool();
                let cur = self.s.lock().gen;
                for (call, (r, ms)) in calls.iter().zip(done) {
                    if gen != cur {
                        self.journal(call, r.ok, &r.text, ms); // the calls ran: journaled, but their round is over
                        continue;
                    }
                    {
                        let mut s = self.s.lock();
                        let mut m = Msg::new("tool", &r.text);
                        m.call = call.clone();
                        m.ok = r.ok;
                        s.messages.push(m);
                        self.save_locked(&s);
                    }
                    any_ok |= r.ok;
                    self.journal(call, r.ok, &r.text, ms);
                }
                if gen != cur {
                    return;
                }
                self.emit("messages");
            }
            for call in if reads_only { vec![] } else { calls } {
                {
                    let mut s = self.s.lock();
                    if gen != s.gen {
                        return;
                    }
                    if s.cancel_tools || s.runner.is_none() {
                        s.cancel_tools = false;
                        self.save_locked(&s);
                        let st = if s.runner.is_some() { State::Ready } else { State::Off };
                        self.set_state(&mut s, st, "");
                        drop(s);
                        self.emit("engine");
                        return;
                    }
                }
                let r = self.run_call(&call, true).await;
                self.end_tool();
                let ms = self.s.lock().active_since.map(|t| (Utc::now() - t).num_milliseconds()).unwrap_or(0);
                let cur = self.s.lock().gen;
                if gen != cur {
                    self.journal(&call, r.ok, &r.text, ms); // the call ran: journaled, but its round is over
                    return;
                }
                {
                    let mut s = self.s.lock();
                    let mut m = Msg::new("tool", &r.text);
                    m.call = call.clone();
                    m.ok = r.ok;
                    s.messages.push(m);
                    self.save_locked(&s);
                }
                if r.ok {
                    any_ok = true;
                }
                self.journal(&call, r.ok, &r.text, ms);
                self.emit("messages");
            }
            let mut s = self.s.lock();
            if gen != s.gen {
                return;
            }
            if s.cancel_tools || s.runner.is_none() {
                s.cancel_tools = false;
                self.save_locked(&s);
                let st = if s.runner.is_some() { State::Ready } else { State::Off };
                self.set_state(&mut s, st, "");
                drop(s);
                self.emit("engine");
                return;
            }
            s.failed_rounds = if any_ok { 0 } else { s.failed_rounds + 1 };
            if s.failed_rounds >= 2 {
                // two rounds where every call failed: the model is stuck
                let mut m = Msg::new("tool", &tr("ai", "Stopped: every tool call failed twice in a row."));
                m.call = json!({ "name": "—" });
                m.ok = false;
                s.messages.push(m);
                self.save_locked(&s);
                self.set_state(&mut s, State::Ready, "");
                drop(s);
                self.emit("messages");
                self.emit("engine");
                return;
            }
            s.pending = true;
            drop(s);
            self.send_pending();
        });
    }

    /// One tool call checked and run: the tool known, its skill still granted, the evaluation clock's gate, then the
    /// call itself (masked both ways, its time limit, third parties' text marked: clock::run). `show`: the page's
    /// active tool follows it.
    async fn run_call(&self, call: &Value, show: bool) -> dw_core::tools::ToolResult {
        let name = call["name"].as_str().unwrap_or("").to_string();
        let tool = clock::find(&name);
        let mask = clock::mask_for(self.index as i32); // blind trials: masked both ways
        let refused = |text: String| dw_core::tools::ToolResult { ok: false, text: crate::blind::out(&mask, &text) };
        match tool {
            None => refused(if name.is_empty() { "error: the tool call is not valid JSON {\"name\": …, \"arguments\": {…}}".to_string() } else { format!("error: there is no tool named \"{name}\"") }),
            // checked again at the call, not only in the prompt
            Some(t) if !slots::has_skill(self.index, &t.skill) => refused(format!("refused: this environment does not grant the skill \"{}\" any more", t.skill)),
            Some(t) => match clock::clock_gate(t, slots::as_of(self.index)) {
                Some(why) => refused(why), // the evaluation clock
                None => {
                    let model = self.s.lock().model_file.clone();
                    if show {
                        self.begin_tool(call);
                    }
                    clock::run(t, call.get("arguments").cloned().unwrap_or(json!({})), clock::caller(self.index as i32, &model), &mask).await
                }
            },
        }
    }

    pub fn begin_tool(&self, call: &Value) {
        {
            let mut s = self.s.lock();
            s.active_tool = call.clone();
            s.active_since = Some(Utc::now());
        }
        self.emit("tool");
    }
    fn end_tool(&self) {
        let was = {
            let mut s = self.s.lock();
            let was = !s.active_tool.is_null();
            s.active_tool = Value::Null;
            was
        };
        if was {
            self.emit("tool");
        }
    }

    // -------------------------------------------------------------------------------------- the journal
    // The replayable journal, <env>/tool-journal.jsonl: one line per question (its fingerprint and text, the system prompt's
    // fingerprint, the skills, the evaluation clock, the app's version), per tool call (arguments, the exact result's
    // fingerprint, its clock class, how long it took) and per answer (its fingerprint, the model and its version), all tied
    // by question_id. tools/replay_journal.py calls the tools again at the same clock and checks the fingerprints.
    fn journal_line(&self, mut o: Value) {
        use std::io::Write;
        let path = self.folder().join("tool-journal.jsonl");
        paths::drop_link(&path); // an append follows a link (one left by an older runner that could write here)
        let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) else { return };
        o["at"] = json!(Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string());
        o["question_id"] = json!(self.s.lock().question_id);
        let _ = f.write_all((o.to_string() + "\n").as_bytes());
    }
    fn journal_question(&self, question: &str) {
        let prompt = if self.is_claude() { claude_system_prompt(self.index) } else { system_prompt(self.index) };
        {
            let mut s = self.s.lock();
            s.question_id = uuid::Uuid::new_v4().to_string();
            s.question_calls = 0;
        }
        self.journal_line(json!({ "kind": "question", "model": slots::slot(self.index).display_name(), "question": question.chars().take(4000).collect::<String>(),
            "question_sha": fingerprint16(question), "system_prompt_sha": fingerprint16(&prompt), "skills": slots::skills(self.index),
            "as_of": slots::as_of(self.index) as f64, "app_version": dw_core::VERSION }));
    }
    fn journal_answer(&self, reason: &str) {
        let (qid, text, model, device, calls) = {
            let s = self.s.lock();
            let mut text = String::new();
            for m in s.messages.iter().rev() {
                if m.role == "user" {
                    break;
                }
                if m.role == "assistant" {
                    text.insert_str(0, &m.text);
                }
            }
            (s.question_id.clone(), text, s.model_file.clone(), s.device.clone(), s.question_calls)
        };
        if qid.is_empty() {
            return;
        }
        self.journal_line(json!({ "kind": "answer", "model": model, "device": device, "reason": reason, "answer_sha": fingerprint16(&text),
            "answer_chars": text.chars().count(), "tool_calls": calls }));
    }
    fn journal(&self, call: &Value, ok: bool, result: &str, ms: i64) {
        let name = call["name"].as_str().unwrap_or("").to_string();
        let t = clock::find(&name);
        let model = {
            let mut s = self.s.lock();
            s.question_calls += 1;
            s.model_file.clone()
        };
        self.journal_line(json!({ "kind": "tool", "model": model, "tool": name, "arguments": call.get("arguments").cloned().unwrap_or(Value::Null),
            "ok": ok, "result_chars": result.chars().count(), "result_sha": fingerprint16(result), "as_of": slots::as_of(self.index) as f64,
            "clock": clock::clock_class(t), "blind": clock::mask_for(self.index as i32).on, "external": t.map(|t| t.external).unwrap_or(false),
            "ms": ms as f64 }));
    }

    // -------------------------------------------------------------------------------------- Claude Code
    fn claude_session(&self) -> (String, bool) {
        let path = self.folder().join("claude-session.json");
        if paths::inside_no_link(&self.folder(), &path) {
            if let Ok(b) = std::fs::read(&path) {
                let o: Value = serde_json::from_slice(&b).unwrap_or(Value::Null);
                if let Some(id) = o["id"].as_str().filter(|i| uuid::Uuid::parse_str(i).is_ok()) {
                    return (id.into(), o["used"].as_bool().unwrap_or(false));
                }
            }
        }
        (uuid::Uuid::new_v4().to_string(), false)
    }
    fn set_claude_session(&self, id: &str, used: bool) {
        let _ = paths::write_atomic(&self.folder().join("claude-session.json"), serde_json::to_string_pretty(&json!({ "id": id, "used": used })).unwrap_or_default().as_bytes());
    }

    fn run_claude(self: Arc<Self>, fresh: bool) {
        let Some(bin) = claudecode::binary() else {
            self.set_state_emit(State::Failed, &tr("ai", "Claude Code is not installed on this computer: see AI › LLM › Integration."));
            return;
        };
        let question = self.s.lock().messages.iter().rev().find(|m| m.role == "user").map(|m| m.text.clone()).unwrap_or_default();
        if question.is_empty() {
            return;
        }
        let env = self.index;
        self.s.lock().model_file = slots::slot(env).display_name();
        let (mut sid, mut used) = self.claude_session();
        if fresh {
            sid = uuid::Uuid::new_v4().to_string();
            used = false;
        }
        self.set_claude_session(&sid, used);
        let run_sid = sid.clone();
        let mut args: Vec<String> = [
            "-p", "--output-format", "stream-json", "--verbose", "--include-partial-messages",
            "--tools", "",                 // no built-in tool: no shell, files, web, sub-agents
            "--setting-sources", "",       // none of the user's settings, hooks or permissions
            "--strict-mcp-config",         // none of the user's MCP servers
            "--disable-slash-commands",
            "--permission-mode", "dontAsk", "--permission-prompts", "none",
        ].iter().map(|s| s.to_string()).collect();
        args.push("--system-prompt".into());
        args.push(claude_system_prompt(env));
        args.push("--system-prompt-snapshot".into());
        args.push("off".into());
        args.push(if used { "--resume" } else { "--session-id" }.into());
        args.push(sid);
        if !clock::for_skills(&slots::skills(env)).is_empty() {
            if let Some(cfg) = mcp_server::write_config(env) {
                args.extend(["--mcp-config".into(), cfg.to_string_lossy().to_string(), "--allowedTools".into(), "mcp__deepwater".into()]);
            }
        }
        let m = claudecode::model();
        if !m.is_empty() {
            args.extend(["--model".into(), m]);
        }
        let e = claudecode::effort();
        if !e.is_empty() {
            args.extend(["--effort".into(), e]);
        }
        let args = claudecode::without_unsupported(&args); // options this Claude Code refused earlier (an older version)
        let mut cmd = tokio::process::Command::new(&bin);
        cmd.args(&args).env_clear().envs(claudecode::environment()).env("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1").current_dir(self.folder())
            .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW); // no console window for claude.exe / node (the Qt app's QProcess)
        let mut s = self.s.lock();
        s.cc_err.clear();
        s.cc_thinking = false;
        s.cc_result = false;
        s.cc_stopped = false;
        s.cc_calls = 0;
        if !fresh {
            s.cc_retried = false;
        }
        let mut a = Msg::new("assistant", "");
        a.model = s.model_file.clone();
        s.messages.push(a);
        let child = match cmd.spawn() {
            Ok(c) => c,
            Err(_) => {
                s.messages.pop();
                self.set_state(&mut s, State::Failed, &tr("ai", "Claude Code could not start."));
                drop(s);
                self.emit("engine");
                return;
            }
        };
        s.next_id += 1;
        let id = s.next_id;
        let (rtx, rrx) = oneshot::channel();
        s.cc = Some(Cc { id, pid: child.id(), retire: Some(rtx), sid: run_sid });
        self.set_state(&mut s, State::Busy, "");
        drop(s);
        self.emit("messages");
        self.emit("engine");
        let g = dw_core::procs::track(child.id());
        let me = self.clone();
        tokio::spawn(async move { let _g = g; run_claude_process(me, id, child, question, rrx).await });
    }

    fn current_assistant<'a>(&self, s: &'a mut St) -> (&'a mut Msg, bool) {
        let mut added = false;
        if s.messages.last().map(|m| m.role != "assistant").unwrap_or(true) {
            let mut a = Msg::new("assistant", "");
            a.model = s.model_file.clone();
            s.messages.push(a);
            added = true;
        }
        (s.messages.last_mut().unwrap(), added)
    }

    fn on_claude_line(&self, id: u64, j: &Value) {
        let mut s = self.s.lock();
        if s.cc.as_ref().map(|c| c.id) != Some(id) {
            return;
        }
        let ty = j["type"].as_str().unwrap_or("");
        if ty == "system" && j["subtype"].as_str() == Some("init") {
            let (sid, _) = self.claude_session();
            // a clock change stops the run and puts a new session in place (clock_changed → cancel, sync_clock) before
            // the process has ended: its late init must not bring the old session, which read the other clock, back.
            // Both happen under the lock, so the comparison cannot race.
            if s.cc.as_ref().map(|c| c.sid == sid).unwrap_or(false) {
                self.set_claude_session(j["session_id"].as_str().unwrap_or(&sid), true);
            }
            let v = j["claude_code_version"].as_str().unwrap_or("");
            let model = j["model"].as_str().unwrap_or("");
            s.device = format!("Claude Code{}{}", if v.is_empty() { String::new() } else { format!(" {v}") }, if model.is_empty() { String::new() } else { format!(" · {model}") });
            drop(s);
            self.emit("engine");
            return;
        }
        if ty == "stream_event" {
            let ev = &j["event"];
            let et = ev["type"].as_str().unwrap_or("");
            let mut changed = false;
            let mut added = false;
            if et == "content_block_start" {
                if ev["content_block"]["type"].as_str() == Some("thinking") {
                    let (m, a) = self.current_assistant(&mut s);
                    m.text.push_str("<think>");
                    added = a;
                    s.cc_thinking = true;
                }
            } else if et == "content_block_delta" {
                let d = &ev["delta"];
                let piece = match d["type"].as_str() {
                    Some("text_delta") => d["text"].as_str().unwrap_or(""),
                    Some("thinking_delta") => d["thinking"].as_str().unwrap_or(""),
                    _ => return,
                }
                .to_string();
                let (m, a) = self.current_assistant(&mut s);
                m.text.push_str(&piece);
                added = a;
                changed = true;
            } else if et == "content_block_stop" && s.cc_thinking {
                s.cc_thinking = false;
                let (m, a) = self.current_assistant(&mut s);
                m.text.push_str("</think>\n");
                added = a;
                changed = true;
            }
            drop(s);
            if added {
                self.emit("messages");
            }
            if changed {
                self.emit("text");
            }
            return;
        }
        if ty == "result" {
            s.cc_result = true;
            let u = &j["usage"];
            let err = j["is_error"].as_bool().unwrap_or(false) || j["subtype"].as_str() != Some("success");
            let stopped = s.cc_stopped;
            let (m, added) = self.current_assistant(&mut s);
            if without_thinking(&m.text).is_empty() && !j["result"].as_str().unwrap_or("").is_empty() {
                m.text.push_str(j["result"].as_str().unwrap_or(""));
            }
            if err && m.text.trim().is_empty() {
                m.text = trf("ai", "Claude Code stopped with an error (%1).", &[j["subtype"].as_str().unwrap_or("")]);
            }
            m.stats = json!({ "gen_tokens": u["output_tokens"].as_i64().unwrap_or(0), "duration_ms": j["duration_ms"].as_f64().unwrap_or(0.0),
                              "reason": if stopped { "stopped" } else if err { "error" } else { "eog" },
                              "cost_usd": j["total_cost_usd"].as_f64().unwrap_or(0.0), "turns": j["num_turns"].as_i64().unwrap_or(0) });
            self.save_locked(&s);
            drop(s);
            if added {
                self.emit("messages");
            }
            self.emit("text");
        }
    }

    fn on_claude_finished(self: &Arc<Self>, id: u64, code: Option<i32>, crashed: bool, stderr: String) {
        let mut s = self.s.lock();
        if s.cc.as_ref().map(|c| c.id) != Some(id) {
            drop(s);
            return self.process_gone();
        }
        s.cc = None;
        let err = stderr.trim().to_string();
        // an older Claude Code that does not know an optional option: ask again without it (once per option)
        if !s.cc_result && !s.cc_stopped && claudecode::mark_unsupported(&err) {
            if s.messages.last().map(|m| m.role == "assistant" && m.text.is_empty()).unwrap_or(false) {
                s.messages.pop();
            }
            drop(s);
            self.clone().run_claude(false);
            return;
        }
        // the saved session is gone (Claude Code's history cleaned up): start a new one once, the question stays
        if !s.cc_result && !s.cc_stopped && !s.cc_retried && err.contains("No conversation found") {
            s.cc_retried = true;
            if s.messages.last().map(|m| m.role == "assistant" && m.text.is_empty()).unwrap_or(false) {
                s.messages.pop();
            }
            drop(s);
            self.clone().run_claude(true);
            return;
        }
        let stopped = s.cc_stopped;
        let thinking = s.cc_thinking;
        s.cc_thinking = false;
        if let Some(m) = s.messages.last_mut().filter(|m| m.role == "assistant") {
            if thinking {
                m.text.push_str("</think>\n");
            }
            if is_empty_obj(&m.stats) {
                m.stats = json!({ "reason": if stopped { "stopped" } else { "error" } });
            }
        }
        self.save_locked(&s);
        let result = s.cc_result;
        drop(s);
        self.emit("text");
        self.journal_answer(if result { "eog" } else if stopped { "stopped" } else { "error" });
        if result || stopped {
            self.set_state_emit(State::Ready, "");
            return;
        }
        let mut why = if crashed { tr("ai", "Claude Code stopped unexpectedly.") } else { trf("ai", "Claude Code exited (code %1).", &[&code.unwrap_or(-1).to_string()]) };
        let opt = claudecode::unknown_option(&err);
        if !opt.is_empty() {
            // a required option: too old to run safely
            why = format!("{why}\n{}", trf("ai", "This Claude Code is too old for Deepwater (it does not know %1). Update it: run `claude update` in a terminal.", &[&opt]));
        }
        let lines: Vec<&str> = err.lines().collect();
        let tail = lines[lines.len().saturating_sub(3)..].join("\n");
        if !tail.is_empty() {
            why = format!("{why}\n{tail}");
        }
        self.set_state_emit(State::Failed, &why);
    }

    /// Claude Code's tool calls arrive through the MCP server: why a call is refused (None = go on, and it counts).
    pub fn tool_gate(&self) -> Option<String> {
        let claude = self.is_claude();
        let mut s = self.s.lock();
        if !claude || s.cc.is_none() || s.state != State::Busy {
            return Some("refused: no question of this environment is being answered".into());
        }
        s.cc_calls += 1;
        if s.cc_calls > MAX_CLAUDE_CALLS {
            return Some(format!("refused: the limit of {MAX_CLAUDE_CALLS} tool calls per question is reached; answer with what you have read"));
        }
        None
    }

    /// Adds a call made through the MCP server and its result to the conversation and the journal.
    pub fn record_tool(&self, call: &Value, ok: bool, text: &str) {
        let ms = self.s.lock().active_since.map(|t| (Utc::now() - t).num_milliseconds()).unwrap_or(0);
        self.end_tool();
        {
            let mut s = self.s.lock();
            let thinking = s.cc_thinking;
            s.cc_thinking = false;
            if let Some(a) = s.messages.last_mut().filter(|m| m.role == "assistant") {
                // the text written before the call is complete
                if thinking {
                    a.text.push_str("</think>\n");
                }
                if is_empty_obj(&a.stats) {
                    a.stats = json!({ "partial": true });
                }
            }
            let mut m = Msg::new("tool", text);
            m.call = call.clone();
            m.ok = ok;
            s.messages.push(m);
            self.save_locked(&s);
        }
        self.journal(call, ok, text, ms);
        self.emit("messages");
    }
}

/// Windows' CREATE_NO_WINDOW: a console program started by the app (which has no console in a release build) opens no
/// console window, as with the Qt app's QProcess.
#[cfg(windows)]
pub(crate) const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub(crate) fn terminate(pid: Option<u32>) {
    #[cfg(unix)]
    if let Some(p) = pid {
        unsafe {
            libc::kill(p as libc::pid_t, libc::SIGTERM);
        }
    }
    // Windows: killed at once (the Qt app's Engine::cancel: m_cc->kill()), since a console program (claude.exe / node)
    // never reads the WM_CLOSE a gentle stop would post, and the answer went on. Its whole tree: `claude.cmd` runs node
    // under cmd.exe.
    #[cfg(windows)]
    if let Some(p) = pid {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("taskkill").args(["/PID", &p.to_string(), "/T", "/F"]).creation_flags(CREATE_NO_WINDOW)
            .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
    }
    #[cfg(not(any(unix, windows)))]
    let _ = pid;
}

/// The runner process: its stdin from the channel (closed when the engine drops the sender), its stdout lines to the
/// engine, its stderr kept (8 KB) for errors; killed 1.5 s after a retire if it is still there.
async fn run_runner(e: Arc<Engine>, id: u64, mut child: sandbox::Runner, mut rx: mpsc::UnboundedReceiver<String>, retire: oneshot::Receiver<()>) {
    let mut stdin = child.stdin.take();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let writer = tokio::spawn(async move {
        while let Some(line) = rx.recv().await {
            let Some(w) = stdin.as_mut() else { break };
            if w.write_all(line.as_bytes()).await.is_err() || w.flush().await.is_err() {
                break;
            }
        }
        drop(stdin); // the runner exits when its input closes
    });
    let e2 = e.clone();
    let reader = tokio::spawn(async move {
        let Some(out) = stdout else { return };
        let mut r = tokio::io::BufReader::new(out);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            // one line is one JSON event: a runner that sends 8 MB with no newline is broken (or worse), not a long answer
            match (&mut r).take(8 << 20).read_until(b'\n', &mut buf).await {
                Ok(0) => break,
                Ok(_) => {
                    if !buf.ends_with(b"\n") && buf.len() >= 8 << 20 {
                        let mut s = e2.s.lock();
                        if s.runner.as_ref().map(|x| x.id) == Some(id) {
                            s.error = tr("ai", "The model runner sent a line over 8 MB: stopped.");
                        }
                        break;
                    }
                    let line = String::from_utf8_lossy(&buf).trim().to_string();
                    if !line.is_empty() {
                        e2.on_runner_line(id, &line);
                    }
                }
                Err(_) => break,
            }
        }
    });
    let e3 = e.clone();
    let err_reader = tokio::spawn(async move {
        let Some(mut er) = stderr else { return };
        let mut chunk = [0u8; 4096];
        while let Ok(n) = er.read(&mut chunk).await {
            if n == 0 {
                break;
            }
            let mut s = e3.s.lock();
            if s.runner.as_ref().map(|x| x.id) == Some(id) {
                s.err_tail.push_str(&String::from_utf8_lossy(&chunk[..n]));
                let len = s.err_tail.len();
                if len > 8192 {
                    let cut = s.err_tail.char_indices().find(|(i, _)| *i >= len - 8192).map(|(i, _)| i).unwrap_or(0);
                    s.err_tail = s.err_tail[cut..].to_string();
                }
            }
        }
    });
    let status = tokio::select! {
        st = child.wait() => st.ok(),
        _ = retire => {
            match tokio::time::timeout(std::time::Duration::from_millis(1500), child.wait()).await {
                Ok(st) => st.ok(),
                Err(_) => {
                    // Windows: the tree (node.exe under an npm claude.cmd), not only the cmd.exe
                    if let Some(p) = child.id().filter(|_| cfg!(windows)) {
                        dw_core::procs::kill_tree(p);
                    }
                    let _ = child.kill().await;
                    child.wait().await.ok()
                }
            }
        }
    };
    let _ = reader.await;
    let _ = err_reader.await;
    writer.abort();
    let (code, crashed) = exit_of(status);
    e.on_runner_finished(id, code, crashed);
}

pub(crate) fn exit_of(status: Option<std::process::ExitStatus>) -> (Option<i32>, bool) {
    match status {
        Some(st) => {
            #[cfg(unix)]
            {
                use std::os::unix::process::ExitStatusExt;
                if st.signal().is_some() {
                    return (None, true);
                }
            }
            (st.code(), false)
        }
        None => (None, true),
    }
}

async fn run_claude_process(e: Arc<Engine>, id: u64, mut child: tokio::process::Child, question: String, retire: oneshot::Receiver<()>) {
    if let Some(mut w) = child.stdin.take() {
        let _ = w.write_all(question.as_bytes()).await;
        drop(w);
    }
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let e2 = e.clone();
    let reader = tokio::spawn(async move {
        let Some(out) = stdout else { return };
        let mut r = tokio::io::BufReader::new(out);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            match (&mut r).take(8 << 20).read_until(b'\n', &mut buf).await {
                Ok(0) => break,
                Ok(_) => {
                    if !buf.ends_with(b"\n") && buf.len() >= 8 << 20 {
                        break; // one JSON event per line: 8 MB without one is broken
                    }
                    if let Ok(j) = serde_json::from_slice::<Value>(&buf) {
                        if j.is_object() {
                            e2.on_claude_line(id, &j);
                        }
                    }
                }
                Err(_) => break,
            }
        }
    });
    let err_task = tokio::spawn(async move {
        let mut s = String::new();
        if let Some(mut er) = stderr {
            let mut b = Vec::new();
            let _ = er.read_to_end(&mut b).await;
            s = String::from_utf8_lossy(&b).to_string();
            if s.len() > 8192 {
                let cut = s.char_indices().find(|(i, _)| *i >= s.len() - 8192).map(|(i, _)| i).unwrap_or(0);
                s = s[cut..].to_string();
            }
        }
        s
    });
    let status = tokio::select! {
        st = child.wait() => st.ok(),
        _ = retire => {
            match tokio::time::timeout(std::time::Duration::from_millis(1500), child.wait()).await {
                Ok(st) => st.ok(),
                Err(_) => {
                    // Windows: the tree (node.exe under an npm claude.cmd), not only the cmd.exe
                    if let Some(p) = child.id().filter(|_| cfg!(windows)) {
                        dw_core::procs::kill_tree(p);
                    }
                    let _ = child.kill().await;
                    child.wait().await.ok()
                }
            }
        }
    };
    if cfg!(windows) {
        let _ = child.kill().await;
    }
    let _ = reader.await;
    let err = err_task.await.unwrap_or_default();
    let (code, crashed) = exit_of(status);
    e.on_claude_finished(id, code, crashed, err);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calls_and_thinking() {
        let a = "<think>let me see</think>\nI will read.<tool_call>\n{\"name\": \"get_quotes\", \"arguments\": \"{\\\"symbols\\\": [\\\"EURUSD\\\"]}\"}\n</tool_call><tool_call>{oops";
        let w = without_thinking(a);
        assert!(w.starts_with("I will read."));
        let c = tool_calls(&w);
        assert_eq!(c.len(), 2);
        assert_eq!(c[0]["name"], "get_quotes");
        assert_eq!(c[0]["arguments"]["symbols"][0], "EURUSD");
        assert_eq!(c[1]["name"], "");
        assert_eq!(without_thinking("ok <think>still"), "ok");
    }
    #[test]
    fn trimming_keeps_whole_questions() {
        let mut m: Vec<Msg> = (0..450).map(|i| Msg::new(if i % 3 == 0 { "user" } else { "assistant" }, "x")).collect();
        trim_conversation(&mut m);
        assert!(m.len() <= KEEP_MESSAGES);
        assert_eq!(m[0].role, "user");
    }
    #[test]
    fn late_init_of_a_replaced_session_ignored() {
        let e = Engine::new(slots::COUNT - 1);
        let old = uuid::Uuid::new_v4().to_string();
        e.set_claude_session(&old, false);
        e.s.lock().cc = Some(Cc { id: 7, pid: None, retire: None, sid: old.clone() });
        let init = json!({ "type": "system", "subtype": "init", "session_id": old });
        e.on_claude_line(7, &init);
        assert_eq!(e.claude_session(), (old.clone(), true), "the run's own session: marked used");
        e.sync_clock(true); // the clock changed while the run was being stopped
        let fresh = e.claude_session();
        assert_ne!(fresh.0, old);
        e.on_claude_line(7, &init);
        assert_eq!(e.claude_session(), fresh, "the old run's late init must not bring its session back");
    }
    #[test]
    fn at_round_trip() {
        let m = Msg::new("user", "x");
        assert!((m.at_ms() - Utc::now().timestamp_millis()).abs() < 2000);
        assert_eq!(parse_at("2026-11-20T10:00:00Z"), 1795168800000);
    }
}
