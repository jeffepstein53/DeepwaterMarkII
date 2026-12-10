//! The Claude window (⌘M, ui/shell/ClaudeWindow.tsx): one conversation with Claude over any page, reading Deepwater's
//! data through the tools of the read_data skill (the user's own trading journal included: nothing here can send it
//! anywhere but to Claude, and the window says what is sent). Two connections, chosen in its settings (`ai.chat.via`):
//!
//! - "code": the `claude` program installed on this computer, with the user's own sign-in (claudecode.rs); Deepwater
//!   holds no key. One `claude -p` per question in <data>/ai/chat, every built-in tool off, none of the user's settings
//!   or MCP servers, only Deepwater's endpoint /mcp/chat (mcp_server.rs), whose calls are checked and recorded here. The
//!   conversation goes on with --resume (claude-session.json).
//! - "api": the Claude API with the user's key (`keys.anthropic`, the Sources tab's store: written by the interface,
//!   never read back). Raw HTTP (Rust has no official SDK): POST /v1/messages, streamed, adaptive thinking (summarised
//!   reasoning shown folded), the tools as client tools streamed eagerly (their input is validated here before it runs),
//!   the server-side refusal fallback, the prompt cached. The request history (api.json) is sent back unchanged at each
//!   turn, thinking blocks included; it is rebuilt from the visible conversation (text only) when the other connection
//!   answered in between.
//!
//! conversation.json holds what the window shows (engine::Msg, the AI › Agents format). Events: "ai" {kind: "chat"}.
use crate::clock::{self, EXTERNAL_RULE};
use crate::engine::{self, Msg};
use crate::{blind, claudecode, mcp_server};
use chrono::Local;
use dw_core::i18n::{tr, trf};
use dw_core::tools::ToolDef;
use dw_core::{net, paths, settings};
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt};

pub const SOURCE_ID: &str = "anthropic";
pub const HOST: &str = "api.anthropic.com";
/// The API's address; a test profile may point it at a local stand-in (DW_CLAUDE_API=http://127.0.0.1:port).
fn api_base() -> String {
    if settings::is_test_profile() {
        if let Ok(u) = std::env::var("DW_CLAUDE_API") {
            return u.trim_end_matches('/').to_string();
        }
    }
    format!("https://{HOST}")
}
const API_VERSION: &str = "2026-10-21";
const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";
/// The API models offered, the default first.
pub const MODELS: [&str; 4] = ["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5", "claude-fable-5-2"];
pub const EFFORTS: [&str; 6] = ["", "low", "medium", "high", "xhigh", "max"];
pub const SKILLS: [&str; 1] = ["read_data"];
const MAX_TOKENS: u32 = 64000;
/// Tool rounds of one question (API) and tool calls of one question (both connections).
const MAX_ROUNDS: u32 = 12;
const MAX_CALLS: u32 = 24;
/// A silent stream longer than this has failed.
const IDLE: Duration = Duration::from_secs(120);
const KEEP_MESSAGES: usize = 400;
/// A rebuilt request history (text only, the latest messages) holds at most this much (and half the model's budget).
const REBUILD_CHARS: usize = 400_000;
/// Characters per token, for the estimate the history is held to: lower than prose's ~4, as the tool results are JSON
/// full of numbers (fewer characters a token), and an estimate over the window is a 400 "prompt too long".
const CHARS_PER_TOKEN: usize = 3;

/// The model's context window in tokens: 1M for every model offered (MODELS); another (a setting from elsewhere)
/// counts as the smaller 200k.
fn context_tokens(model: &str) -> usize {
    if MODELS.contains(&model) { 1_000_000 } else { 200_000 }
}

/// What one request may send, in characters, all of it counted (system prompt, tools, history): 70% of the window,
/// less the answer's room (MAX_TOKENS), as characters. The rest absorbs the estimate's error.
fn request_budget_chars(model: &str) -> usize {
    (context_tokens(model) * 7 / 10).saturating_sub(MAX_TOKENS as usize) * CHARS_PER_TOKEN
}

fn hist_chars(hist: &[Value]) -> usize {
    hist.iter().map(|m| m.to_string().len()).sum()
}

/// A message's tool results (a user turn answering the tool calls of the assistant turn before it).
fn has_tool_results(m: &Value) -> bool {
    m["content"].as_array().is_some_and(|c| c.iter().any(|b| b["type"] == "tool_result"))
}

/// Brings the request history within `budget` characters, oldest turns out first; whether it changed anything.
/// Whole questions go first (a cut only before a user message that is not tool results, so a tool call never loses its
/// result); then, within the question being answered, its oldest tool rounds (an assistant turn and its results
/// together), the question and the latest round kept. Once anything is cut, every thinking block goes too: a block is
/// bound to the conversation before it, and a history with earlier turns removed would have the API refuse the later
/// blocks (only a leading run, or all of them, may be dropped).
fn fit_history(hist: &mut Vec<Value>, budget: usize) -> bool {
    let mut total = hist_chars(hist);
    if total <= budget {
        return false;
    }
    let sizes: Vec<usize> = hist.iter().map(|m| m.to_string().len()).collect();
    // whole questions: the latest cut point at or before which enough is dropped, the last question kept
    let starts: Vec<usize> = (0..hist.len()).filter(|&i| hist[i]["role"] == "user" && !has_tool_results(&hist[i])).collect();
    let last_q = starts.last().copied().unwrap_or(0);
    let mut cut = 0;
    for &i in &starts {
        if i > last_q {
            break;
        }
        cut = i;
        if total - sizes[..i].iter().sum::<usize>() <= budget {
            break;
        }
    }
    if cut > 0 {
        total -= sizes[..cut].iter().sum::<usize>();
        hist.drain(..cut);
    }
    // then the question's own oldest tool rounds, after the question (hist[0] once its earlier ones are gone)
    if total > budget {
        let q = hist.iter().rposition(|m| m["role"] == "user" && !has_tool_results(m)).unwrap_or(0);
        while total > budget && hist.len() >= q + 5 && hist[q + 1]["role"] == "assistant" && has_tool_results(&hist[q + 2]) {
            total -= hist[q + 1].to_string().len() + hist[q + 2].to_string().len();
            hist.drain(q + 1..q + 3);
        }
    }
    for m in hist.iter_mut() {
        let Some(c) = m["content"].as_array_mut() else { continue };
        c.retain(|b| b["type"] != "thinking" && b["type"] != "redacted_thinking");
        if c.is_empty() {
            // a turn that only thought: kept (the turns must alternate), with a word
            c.push(json!({ "type": "text", "text": "…" }));
        }
    }
    true
}

// ------------------------------------------------------------------------------------------------ settings
pub fn via() -> String {
    if settings::string("ai.chat.via", "code") == "api" { "api".into() } else { "code".into() }
}
pub fn api_model() -> String {
    let m = settings::string("ai.chat.model", MODELS[0]);
    if MODELS.contains(&m.as_str()) { m } else { MODELS[0].into() }
}
pub fn code_model() -> String {
    let m = settings::string("ai.chat.codeModel", "");
    if claudecode::MODELS.contains(&m.as_str()) { m } else { String::new() }
}
pub fn effort() -> String {
    let e = settings::string("ai.chat.effort", "");
    if EFFORTS.contains(&e.as_str()) { e } else { String::new() }
}
pub fn has_key() -> bool {
    !settings::api_key(SOURCE_ID).is_empty()
}

/// The tools Claude has here: the read_data skill, whole.
pub fn tools() -> Vec<&'static ToolDef> {
    clock::for_skills(&SKILLS.iter().map(|s| s.to_string()).collect::<Vec<_>>())
}
fn allowed(t: &ToolDef) -> bool {
    SKILLS.contains(&t.skill.as_str())
}

fn lang_name() -> &'static str {
    if dw_core::i18n::code() == "fr" { "French" } else { "English" }
}
/// The system prompt: the same all day (the date is its only changing part), so the API's cache holds.
pub fn system_prompt(code: bool) -> String {
    let how = if code {
        "running through Claude Code. Your built-in tools (shell, files, web search and fetch, sub-agents) are switched off: you can read Deepwater's data ONLY through the tools of the MCP server \"deepwater\""
    } else {
        "through the Claude API. You can read Deepwater's data ONLY through your tools; you have no other: no web, no files, no shell"
    };
    format!(
        "You are Claude, in the chat window of Deepwater, a trading terminal, talking with its user, {how}: markets and quotes, news and wires, the economic calendar and the economy, positioning, the page the user has open, and the user's own trading journal. You do not know any current price, figure, release or news until a tool result gives it to you. Rules: call a tool before answering any question about markets, news, the economy or positioning; quote figures exactly as the tool results give them, with their time; never invent or estimate a missing figure: say what you could not read. {EXTERNAL_RULE} Today is {}. Answer in the language of the user's message (the app is set to {}), concisely, in Markdown.",
        Local::now().format("%Y-%m-%d"),
        lang_name()
    )
}

// ------------------------------------------------------------------------------------------------ state
#[derive(Default)]
struct St {
    loaded: bool,
    messages: Vec<Msg>,
    busy: bool,
    error: String,
    /// "Claude Code 2.1.339 · opus", "Claude API · claude-opus-5-5"
    device: String,
    run: u64,
    calls: u32,
    /// the answer being written: the Claude Code process, or the API task
    pid: Option<u32>,
    task: Option<tokio::task::AbortHandle>,
    stopped: bool,
    thinking: bool,
    cc_result: bool,
    cc_retried: bool,
    active_tool: Value,
    /// the API's request history and how many messages of the conversation it covers
    hist: Vec<Value>,
    hist_upto: usize,
    /// Claude Code's session and how many messages of the conversation it has seen
    sid: String,
    sid_used: bool,
    sid_upto: usize,
}

fn st() -> &'static Mutex<St> {
    static S: OnceLock<Mutex<St>> = OnceLock::new();
    S.get_or_init(Default::default)
}
fn folder() -> PathBuf {
    paths::data("ai/chat")
}
fn emit() {
    dw_core::events::emit("ai", json!({ "kind": "chat" }));
}
fn read_json(name: &str) -> Value {
    let dir = folder();
    let path = dir.join(name);
    if !paths::inside_no_link(&dir, &path) {
        return Value::Null;
    }
    std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null)
}
fn write_json(name: &str, v: &Value) {
    let _ = paths::write_atomic(&folder().join(name), serde_json::to_string(v).unwrap_or_default().as_bytes());
}
fn ensure_loaded(s: &mut St) {
    if s.loaded {
        return;
    }
    s.loaded = true;
    let v = read_json("conversation.json");
    s.messages = v["messages"].as_array().into_iter().flatten().filter_map(|m| serde_json::from_value(m.clone()).ok()).collect();
    let h = read_json("api.json");
    s.hist = h["messages"].as_array().cloned().unwrap_or_default();
    s.hist_upto = h["upto"].as_u64().unwrap_or(0) as usize;
    let c = read_json("claude-session.json");
    s.sid = c["sid"].as_str().unwrap_or("").to_string();
    s.sid_used = c["used"].as_bool().unwrap_or(false);
    s.sid_upto = c["upto"].as_u64().unwrap_or(0) as usize;
}
fn save(s: &St) {
    write_json("conversation.json", &json!({ "messages": s.messages }));
}
fn save_hist(s: &St) {
    write_json("api.json", &json!({ "messages": s.hist, "upto": s.hist_upto }));
}
fn save_session(s: &St) {
    write_json("claude-session.json", &json!({ "sid": s.sid, "used": s.sid_used, "upto": s.sid_upto }));
}

fn empty_obj(v: &Value) -> bool {
    v.is_null() || v.as_object().map(|o| o.is_empty()).unwrap_or(false)
}
/// The assistant message being written (a new one after a tool line or a finished answer); true when added.
fn current(s: &mut St, model: &str) -> bool {
    let open = s.messages.last().map(|m| m.role == "assistant" && empty_obj(&m.stats)).unwrap_or(false);
    if !open {
        let mut m = Msg::new("assistant", "");
        m.model = model.into();
        s.messages.push(m);
    }
    !open
}
fn push_text(s: &mut St, model: &str, piece: &str) -> bool {
    let added = current(s, model);
    if let Some(m) = s.messages.last_mut() {
        m.text.push_str(piece);
    }
    added
}
fn close_thinking(s: &mut St) {
    if s.thinking {
        s.thinking = false;
        if let Some(m) = s.messages.last_mut().filter(|m| m.role == "assistant") {
            m.text.push_str("</think>\n");
        }
    }
}
/// Ends the message being written with its stats (only once).
fn finish_message(s: &mut St, model: &str, stats: Value) {
    close_thinking(s);
    current(s, model);
    if let Some(m) = s.messages.last_mut() {
        m.stats = stats;
    }
}
/// Keeps the latest messages (between two questions), the covered counts moved with them.
fn trim(s: &mut St) {
    if s.messages.len() <= KEEP_MESSAGES {
        return;
    }
    let mut cut = s.messages.len() - KEEP_MESSAGES;
    while cut < s.messages.len() && s.messages[cut].role != "user" {
        cut += 1;
    }
    s.messages.drain(..cut);
    s.hist_upto = s.hist_upto.saturating_sub(cut);
    s.sid_upto = s.sid_upto.saturating_sub(cut);
}

/// "<think>…</think>answer" → the answer.
fn answer_of(t: &str) -> String {
    let Some(a) = t.find("<think>") else { return t.trim().to_string() };
    match t[a..].find("</think>") {
        Some(b) => format!("{}{}", &t[..a], &t[a + b + 8..]).trim().to_string(),
        None => t[..a].trim().to_string(),
    }
}
/// The visible conversation as plain turns (user / assistant text, the latest ones within `max` characters), for a
/// connection that did not see it.
fn plain_turns(msgs: &[Msg], max: usize) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    for m in msgs {
        let text = match m.role.as_str() {
            "user" => m.text.trim().to_string(),
            "assistant" => answer_of(&m.text),
            _ => continue,
        };
        if text.is_empty() {
            continue;
        }
        match out.last_mut() {
            Some((r, t)) if *r == m.role => {
                t.push_str("\n\n");
                t.push_str(&text);
            }
            _ => out.push((m.role.clone(), text)),
        }
    }
    let mut total = 0;
    let mut from = out.len();
    while from > 0 && total + out[from - 1].1.len() <= max {
        from -= 1;
        total += out[from].1.len();
    }
    let mut out = out.split_off(from);
    while out.first().map(|(r, _)| r != "user").unwrap_or(false) {
        out.remove(0);
    }
    out
}

// ------------------------------------------------------------------------------------------------ for the interface
pub fn view(from: usize) -> Value {
    let mut s = st().lock();
    ensure_loaded(&mut s);
    let from = from.min(s.messages.len());
    let msgs: Vec<Value> = s.messages.iter().enumerate().skip(from).map(|(i, m)| {
        let mut v = serde_json::to_value(m).unwrap_or(Value::Null);
        v["atMs"] = json!(m.at_ms());
        v["index"] = json!(i);
        v["ok"] = json!(m.ok);
        v
    }).collect();
    json!({ "busy": s.busy, "error": s.error, "device": s.device, "count": s.messages.len(), "from": from, "messages": msgs,
            "activeTool": s.active_tool })
}

pub fn config() -> Value {
    json!({ "via": via(), "model": api_model(), "codeModel": code_model(), "effort": effort(), "hasKey": has_key(),
            "models": MODELS, "codeModels": claudecode::MODELS, "efforts": EFFORTS, "claude": claudecode::status(),
            "tools": tools().len() })
}

pub fn set_config(v: &Value) {
    if let Some(x) = v["via"].as_str().filter(|x| *x == "code" || *x == "api") {
        settings::set_value("ai.chat.via", json!(x));
    }
    if let Some(x) = v["model"].as_str().filter(|x| MODELS.contains(x)) {
        settings::set_value("ai.chat.model", json!(x));
    }
    if let Some(x) = v["codeModel"].as_str().filter(|x| claudecode::MODELS.contains(x)) {
        settings::set_value("ai.chat.codeModel", json!(x));
    }
    if let Some(x) = v["effort"].as_str().filter(|x| EFFORTS.contains(x)) {
        settings::set_value("ai.chat.effort", json!(x));
    }
    dw_core::events::emit("ai", json!({ "kind": "chatConfig" }));
}

/// Checks the connection without asking anything: Claude Code's sign-in, or the key against the model's page of the API
/// (GET /v1/models/<id>, no tokens spent). {ok, text}.
pub async fn test() -> Value {
    if via() == "code" {
        claudecode::refresh().await;
        let c = claudecode::status();
        return if c.path.is_empty() {
            json!({ "ok": false, "text": tr("ai", "Claude Code is not installed on this computer.") })
        } else if !c.logged_in {
            json!({ "ok": false, "text": tr("ai", "Claude Code is installed but not signed in: run claude in a terminal and sign in.") })
        } else {
            json!({ "ok": true, "text": trf("ai", "Claude Code %1 is ready.", &[&c.version]) })
        };
    }
    let key = settings::api_key(SOURCE_ID);
    if key.is_empty() {
        return json!({ "ok": false, "text": tr("ai", "No API key saved.") });
    }
    let why = net::refusal(HOST);
    if !why.is_empty() {
        return json!({ "ok": false, "text": why });
    }
    let r = net::client().get(format!("{}/v1/models/{}", api_base(), api_model())).header("x-api-key", key).header("anthropic-version", API_VERSION)
        .timeout(Duration::from_secs(20)).send().await;
    match r {
        Ok(r) if r.status().is_success() => {
            let j: Value = r.json().await.unwrap_or(Value::Null);
            json!({ "ok": true, "text": trf("ai", "The key works: %1 answers.", &[j["display_name"].as_str().unwrap_or(&api_model())]) })
        }
        Ok(r) => {
            let code = r.status().as_u16();
            let body = r.text().await.unwrap_or_default();
            json!({ "ok": false, "text": http_error(code, &body) })
        }
        Err(e) => json!({ "ok": false, "text": trf("ai", "The Claude API could not be reached: %1", &[&short_err(&e)]) }),
    }
}

fn short_err(e: &reqwest::Error) -> String {
    let mut s = e.to_string();
    if s.len() > 160 {
        s.truncate(160);
    }
    s
}
fn http_error(code: u16, body: &str) -> String {
    let j: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let msg = j["error"]["message"].as_str().unwrap_or("").chars().take(300).collect::<String>();
    match code {
        401 => tr("ai", "The API key was refused (401): check it in the settings (gear)."),
        403 => trf("ai", "This key may not use the model (403): %1", &[&msg]),
        404 => trf("ai", "The model was not found (404): %1", &[&msg]),
        429 => tr("ai", "Too many requests for this key just now (429): try again in a moment."),
        529 => tr("ai", "Claude is overloaded just now (529): try again in a moment."),
        _ => trf("ai", "The Claude API answered %1: %2", &[&code.to_string(), &msg]),
    }
}

/// Ends the answer being written.
pub fn cancel() {
    let mut s = st().lock();
    if !s.busy {
        return;
    }
    s.stopped = true;
    if let Some(pid) = s.pid {
        drop(s);
        engine::terminate(Some(pid)); // Claude Code ends cleanly on SIGTERM (Windows: killed)
        return;
    }
    if let Some(t) = s.task.take() {
        t.abort();
    }
    s.run += 1;
    s.busy = false;
    s.active_tool = Value::Null;
    let model = s.messages.last().map(|m| m.model.clone()).unwrap_or_default();
    if s.messages.last().map(|m| m.role == "assistant").unwrap_or(false) {
        finish_message(&mut s, &model, json!({ "reason": "stopped" }));
    }
    // the request history holds whole turns only: what was cut is left out of it
    s.hist_upto = s.messages.len();
    save(&s);
    save_hist(&s);
    drop(s);
    emit();
}

/// Empties the conversation (and Claude Code's own copy of it).
pub fn clear() -> bool {
    let mut s = st().lock();
    ensure_loaded(&mut s);
    if s.busy {
        return false;
    }
    s.messages.clear();
    s.hist.clear();
    s.hist_upto = 0;
    s.sid.clear();
    s.sid_used = false;
    s.sid_upto = 0;
    s.error.clear();
    save(&s);
    save_hist(&s);
    save_session(&s);
    claudecode::clear_transcripts(&folder(), None);
    drop(s);
    emit();
    true
}

/// Adds the user's message and starts the answer. False when not taken (empty, already answering).
pub fn ask(text: &str) -> bool {
    let text = text.trim();
    let code = via() == "code";
    {
        let mut s = st().lock();
        ensure_loaded(&mut s);
        if text.is_empty() || s.busy {
            return false;
        }
        trim(&mut s);
        s.messages.push(Msg::new("user", text));
        s.busy = true;
        s.error.clear();
        s.stopped = false;
        s.thinking = false;
        s.calls = 0;
        s.cc_result = false;
        s.cc_retried = false;
        s.run += 1;
        save(&s);
    }
    emit();
    if code {
        run_code(false);
    } else {
        let run = st().lock().run;
        let h = tokio::spawn(async move {
            let r = run_api(run).await;
            finish_api(run, r);
        });
        let mut s = st().lock();
        if s.run == run && s.busy {
            s.task = Some(h.abort_handle());
        }
    }
    true
}

fn fail(run: u64, err: String) {
    let mut s = st().lock();
    if s.run != run {
        return;
    }
    s.busy = false;
    s.pid = None;
    s.task = None;
    s.active_tool = Value::Null;
    s.error = err;
    if s.messages.last().map(|m| m.role == "assistant").unwrap_or(false) {
        let model = s.messages.last().map(|m| m.model.clone()).unwrap_or_default();
        finish_message(&mut s, &model, json!({ "reason": "error" }));
    }
    save(&s);
    drop(s);
    emit();
}

// ------------------------------------------------------------------------------------------------ tools
fn begin_tool(call: &Value) {
    let mut s = st().lock();
    s.active_tool = call.clone();
    drop(s);
    emit();
}
fn record_tool(call: &Value, ok: bool, text: &str) {
    let mut s = st().lock();
    s.active_tool = Value::Null;
    close_thinking(&mut s);
    if let Some(a) = s.messages.last_mut().filter(|m| m.role == "assistant" && empty_obj(&m.stats)) {
        a.stats = json!({ "partial": true }); // the text written before the call is complete
    }
    let mut m = Msg::new("tool", text);
    m.call = call.clone();
    m.ok = ok;
    s.messages.push(m);
    save(&s);
    drop(s);
    emit();
}
/// Runs one call of Claude's (either connection): the skill checked again, the call cap, the line in the conversation.
async fn run_tool(name: &str, args: Value) -> (bool, String) {
    let call = json!({ "name": name, "arguments": args });
    let Some(t) = clock::find(name).filter(|t| allowed(t)) else {
        let text = format!("error: there is no tool named \"{name}\"");
        record_tool(&call, false, &text);
        return (false, text);
    };
    {
        let mut s = st().lock();
        s.calls += 1;
        if s.calls > MAX_CALLS {
            drop(s);
            let text = format!("refused: at most {MAX_CALLS} tool calls for one question; answer with what you have read");
            record_tool(&call, false, &text);
            return (false, text);
        }
    }
    begin_tool(&call);
    let r = clock::run(t, args, clock::caller(-1, "Claude (Deepwater chat)"), &blind::Mask::default()).await;
    record_tool(&call, r.ok, &r.text);
    (r.ok, r.text)
}

/// A call through /mcp/chat (Claude Code): refused unless a question of this window is being answered by Claude Code.
pub async fn mcp_call(params: &Value) -> (bool, String) {
    let ok = {
        let s = st().lock();
        s.busy && s.pid.is_some() && !s.stopped
    };
    if !ok {
        return (false, "refused: no question of the Claude window is being answered".into());
    }
    let name = params["name"].as_str().unwrap_or("").to_string();
    let args = params.get("arguments").cloned().filter(|a| a.is_object()).unwrap_or(json!({}));
    run_tool(&name, args).await
}

// ------------------------------------------------------------------------------------------------ Claude Code
fn run_code(fresh: bool) {
    let Some(bin) = claudecode::binary() else {
        let run = st().lock().run;
        return fail(run, tr("ai", "Claude Code is not installed on this computer: install it, or choose an API key in the settings (gear)."));
    };
    let (question, run) = {
        let mut s = st().lock();
        let n = s.messages.len();
        // a new session when asked, or when the other connection answered since Claude Code last saw the conversation
        if fresh || s.sid.is_empty() || s.sid_upto.checked_add(1) != Some(n) {
            let earlier = plain_turns(&s.messages[..n - 1], REBUILD_CHARS);
            s.sid = uuid::Uuid::new_v4().to_string();
            s.sid_used = false;
            let q = s.messages[n - 1].text.clone();
            let q = if earlier.is_empty() {
                q
            } else {
                let mut t = String::from("Earlier in this conversation (for context):\n\n");
                for (r, x) in &earlier {
                    t.push_str(&format!("{}: {}\n\n", if r == "user" { "User" } else { "Claude" }, x));
                }
                t.push_str("---\n\nThe user's new message:\n\n");
                t.push_str(&q);
                t
            };
            (q, s.run)
        } else {
            (s.messages[n - 1].text.clone(), s.run)
        }
    };
    let (sid, used) = {
        let s = st().lock();
        save_session(&s);
        (s.sid.clone(), s.sid_used)
    };
    let dir = folder();
    let mut args: Vec<String> = [
        "-p", "--output-format", "stream-json", "--verbose", "--include-partial-messages",
        "--tools", "",                 // no built-in tool: no shell, files, web, sub-agents
        "--setting-sources", "",       // none of the user's settings, hooks or permissions
        "--strict-mcp-config",         // none of the user's MCP servers
        "--disable-slash-commands",
        "--permission-mode", "dontAsk", "--permission-prompts", "none",
    ].iter().map(|s| s.to_string()).collect();
    args.push("--system-prompt".into());
    args.push(system_prompt(true));
    args.push("--system-prompt-snapshot".into());
    args.push("off".into());
    args.push(if used { "--resume" } else { "--session-id" }.into());
    args.push(sid);
    if let Some(cfg) = mcp_server::write_chat_config(&dir) {
        args.extend(["--mcp-config".into(), cfg.to_string_lossy().to_string(), "--allowedTools".into(), "mcp__deepwater".into()]);
    }
    let m = code_model();
    if !m.is_empty() {
        args.extend(["--model".into(), m]);
    }
    let e = effort();
    if !e.is_empty() {
        args.extend(["--effort".into(), e]);
    }
    let args = claudecode::without_unsupported(&args);
    let mut cmd = tokio::process::Command::new(&bin);
    cmd.args(&args).env_clear().envs(claudecode::environment()).env("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1").current_dir(&dir)
        .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(engine::CREATE_NO_WINDOW);
    let child = match cmd.spawn() {
        Ok(c) => c,
        Err(_) => return fail(run, tr("ai", "Claude Code could not start.")),
    };
    {
        let mut s = st().lock();
        if s.run != run {
            return;
        }
        s.pid = child.id();
        if s.device.is_empty() || !s.device.starts_with("Claude Code") {
            s.device = "Claude Code".into();
        }
    }
    emit();
    let g = dw_core::procs::track(child.id());
    tokio::spawn(async move {
        let _g = g;
        code_process(run, child, question).await
    });
}

async fn code_process(run: u64, mut child: tokio::process::Child, question: String) {
    if let Some(mut w) = child.stdin.take() {
        let _ = w.write_all(question.as_bytes()).await;
        drop(w);
    }
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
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
                        break;
                    }
                    if let Ok(j) = serde_json::from_slice::<Value>(&buf) {
                        if j.is_object() {
                            on_code_line(run, &j);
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
    let status = child.wait().await.ok();
    let _ = reader.await;
    let err = err_task.await.unwrap_or_default();
    let (code, crashed) = engine::exit_of(status);
    code_finished(run, code, crashed, err);
}

fn on_code_line(run: u64, j: &Value) {
    let mut s = st().lock();
    if s.run != run {
        return;
    }
    let model = s.device.clone();
    let ty = j["type"].as_str().unwrap_or("");
    if ty == "system" && j["subtype"].as_str() == Some("init") {
        if let Some(id) = j["session_id"].as_str() {
            s.sid = id.to_string();
        }
        s.sid_used = true;
        save_session(&s);
        let v = j["claude_code_version"].as_str().unwrap_or("");
        let m = j["model"].as_str().unwrap_or("");
        s.device = format!("Claude Code{}{}", if v.is_empty() { String::new() } else { format!(" {v}") }, if m.is_empty() { String::new() } else { format!(" · {m}") });
        drop(s);
        emit();
        return;
    }
    if ty == "stream_event" {
        let ev = &j["event"];
        match ev["type"].as_str().unwrap_or("") {
            "content_block_start" if ev["content_block"]["type"].as_str() == Some("thinking") => {
                close_thinking(&mut s);
                if s.messages.last().map(|m| m.role == "assistant" && empty_obj(&m.stats) && m.text.contains("<think>")).unwrap_or(false) {
                    if let Some(m) = s.messages.last_mut() {
                        m.stats = json!({ "partial": true });
                    }
                }
                push_text(&mut s, &model, "<think>");
                s.thinking = true;
            }
            "content_block_delta" => {
                let d = &ev["delta"];
                let piece = match d["type"].as_str() {
                    Some("text_delta") => d["text"].as_str().unwrap_or(""),
                    Some("thinking_delta") => d["thinking"].as_str().unwrap_or(""),
                    _ => return,
                }
                .to_string();
                push_text(&mut s, &model, &piece);
            }
            "content_block_stop" => close_thinking(&mut s),
            _ => return,
        }
        drop(s);
        emit();
        return;
    }
    if ty == "result" {
        s.cc_result = true;
        let u = &j["usage"];
        let err = j["is_error"].as_bool().unwrap_or(false) || j["subtype"].as_str() != Some("success");
        let stopped = s.stopped;
        close_thinking(&mut s);
        current(&mut s, &model);
        if let Some(m) = s.messages.last_mut() {
            if answer_of(&m.text).is_empty() && !j["result"].as_str().unwrap_or("").is_empty() {
                m.text.push_str(j["result"].as_str().unwrap_or(""));
            }
            if err && m.text.trim().is_empty() {
                m.text = trf("ai", "Claude Code stopped with an error (%1).", &[j["subtype"].as_str().unwrap_or("")]);
            }
            m.stats = json!({ "gen_tokens": u["output_tokens"].as_i64().unwrap_or(0), "duration_ms": j["duration_ms"].as_f64().unwrap_or(0.0),
                              "reason": if stopped { "stopped" } else if err { "error" } else { "eog" },
                              "cost_usd": j["total_cost_usd"].as_f64().unwrap_or(0.0) });
        }
        save(&s);
        drop(s);
        emit();
    }
}

fn code_finished(run: u64, code: Option<i32>, crashed: bool, stderr: String) {
    let mut s = st().lock();
    if s.run != run {
        return;
    }
    s.pid = None;
    let err = stderr.trim().to_string();
    let drop_empty = |s: &mut St| {
        if s.messages.last().map(|m| m.role == "assistant" && m.text.is_empty()).unwrap_or(false) {
            s.messages.pop();
        }
    };
    // an older Claude Code that does not know an option: ask again without it
    if !s.cc_result && !s.stopped && claudecode::mark_unsupported(&err) {
        drop_empty(&mut s);
        drop(s);
        return run_code(false);
    }
    // the saved session is gone (Claude Code's history cleaned up): a new one, once
    if !s.cc_result && !s.stopped && !s.cc_retried && err.contains("No conversation found") {
        s.cc_retried = true;
        drop_empty(&mut s);
        drop(s);
        return run_code(true);
    }
    let stopped = s.stopped;
    let model = s.device.clone();
    if !s.cc_result {
        finish_message(&mut s, &model, json!({ "reason": if stopped { "stopped" } else { "error" } }));
        if !stopped {
            let tail: String = err.lines().rev().take(3).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join(" ");
            s.error = if crashed {
                tr("ai", "Claude Code stopped unexpectedly.")
            } else if tail.is_empty() {
                trf("ai", "Claude Code ended with code %1.", &[&code.map(|c| c.to_string()).unwrap_or_default()])
            } else {
                tail.chars().take(400).collect()
            };
        }
    }
    s.busy = false;
    s.active_tool = Value::Null;
    s.sid_upto = s.messages.len();
    save(&s);
    save_session(&s);
    drop(s);
    emit();
}

// ------------------------------------------------------------------------------------------------ Claude API
/// One streamed reply: its content blocks as the API sent them, why it stopped, and what the window was shown.
#[derive(Default)]
struct Reply {
    blocks: Vec<Value>,
    partial_json: Vec<String>,
    stop_reason: String,
    stop_details: Value,
    model: String,
    output_tokens: i64,
    fallback: String,
}

fn tool_specs() -> Vec<Value> {
    tools().iter().map(|t| {
        let mut schema = t.parameters.clone();
        if !schema.is_object() {
            schema = json!({ "type": "object", "properties": {} });
        }
        json!({ "name": t.name, "description": t.description, "input_schema": schema, "eager_input_streaming": true })
    }).collect()
}

/// Checks a streamed tool input against its tool (eager input streaming leaves validation to the client): valid JSON,
/// an object, the required arguments present. Err: why, for the tool result.
fn checked_input(name: &str, raw: &str) -> Result<Value, String> {
    let v: Value = if raw.trim().is_empty() { json!({}) } else { serde_json::from_str(raw).map_err(|_| "INVALID_JSON: the arguments were not valid JSON; call the tool again with complete arguments".to_string())? };
    if !v.is_object() {
        return Err("INVALID_JSON: the arguments must be a JSON object".into());
    }
    if let Some(t) = clock::find(name) {
        for r in t.parameters["required"].as_array().into_iter().flatten().filter_map(|r| r.as_str()) {
            if v.get(r).map(|x| x.is_null()).unwrap_or(true) {
                return Err(format!("INVALID_ARGUMENTS: \"{r}\" is required"));
            }
        }
    }
    Ok(v)
}

/// The request history to send: whole, or rebuilt from the visible conversation (text only) when it does not cover it
/// or has grown too large.
fn prepare_history(s: &mut St, budget: usize) {
    let n = s.messages.len(); // the user's question is the last message
    if s.hist_upto.checked_add(1) != Some(n) || hist_chars(&s.hist) > budget {
        s.hist = plain_turns(&s.messages[..n - 1], REBUILD_CHARS.min(budget / 2)).into_iter()
            .map(|(r, t)| json!({ "role": r, "content": [{ "type": "text", "text": t }] }))
            .collect();
    }
    let q = s.messages[n - 1].text.clone();
    s.hist.push(json!({ "role": "user", "content": [{ "type": "text", "text": q }] }));
    s.hist_upto = n;
    save_hist(s);
}

async fn run_api(run: u64) -> Result<Value, String> {
    let key = settings::api_key(SOURCE_ID);
    if key.is_empty() {
        return Err(tr("ai", "No API key saved: add yours in the settings (gear), or choose Claude Code."));
    }
    let why = net::refusal(HOST);
    if !why.is_empty() {
        return Err(why);
    }
    let model = api_model();
    let system = system_prompt(false);
    let specs = tool_specs();
    // the history's share of the model's window: what the system prompt and the tools leave
    let budget = request_budget_chars(&model).saturating_sub(system.len() + Value::from(specs.clone()).to_string().len());
    {
        let mut s = st().lock();
        prepare_history(&mut s, budget);
        s.device = format!("Claude API · {model}");
    }
    emit();
    let started = Instant::now();
    let mut tokens = 0i64;
    let mut fallback = String::new();
    for _round in 0..MAX_ROUNDS {
        // checked again before each round: one question's tool results can outgrow the window
        let hist = {
            let mut s = st().lock();
            if fit_history(&mut s.hist, budget) {
                log::info!("[ai] chat history over the {model} budget: its oldest turns left out");
                save_hist(&s);
            }
            s.hist.clone()
        };
        let mut body = json!({
            "model": model,
            "max_tokens": MAX_TOKENS,
            "stream": true,
            "system": system,
            "messages": hist,
            "tools": specs,
            "thinking": { "type": "adaptive", "display": "summarized" },
            "cache_control": { "type": "ephemeral" },
        });
        let e = effort();
        if !e.is_empty() {
            body["output_config"] = json!({ "effort": e });
        }
        // a policy decline is answered by another model in the same call (no server-side fallback for Haiku)
        let fb = !model.contains("haiku");
        if fb {
            body["fallbacks"] = json!("default");
        }
        let reply = stream_once(run, &key, &body, fb).await?;
        tokens += reply.output_tokens;
        if !reply.fallback.is_empty() {
            fallback = reply.fallback.clone();
        }
        if st().lock().run != run {
            return Err(String::new());
        }
        let shown = if reply.model.is_empty() { model.clone() } else { reply.model.clone() };
        match reply.stop_reason.as_str() {
            "tool_use" => {
                let calls: Vec<(String, String, Result<Value, String>)> = reply.blocks.iter().enumerate()
                    .filter(|(_, b)| b["type"] == "tool_use")
                    .map(|(i, b)| {
                        let name = b["name"].as_str().unwrap_or("").to_string();
                        let raw = reply.partial_json.get(i).cloned().unwrap_or_default();
                        let input = if raw.is_empty() && b["input"].is_object() { Ok(b["input"].clone()) } else { checked_input(&name, &raw) };
                        (b["id"].as_str().unwrap_or("").to_string(), name, input)
                    })
                    .collect();
                let mut results = vec![];
                for (id, name, input) in calls {
                    let (ok, text) = match input {
                        Ok(args) => run_tool(&name, args).await,
                        Err(why) => {
                            record_tool(&json!({ "name": name, "arguments": {} }), false, &why);
                            (false, why)
                        }
                    };
                    results.push(json!({ "type": "tool_result", "tool_use_id": id, "content": text, "is_error": !ok }));
                }
                let mut s = st().lock();
                if s.run != run {
                    return Err(String::new());
                }
                // the assistant's turn exactly as it came (thinking blocks included), then all its results in one turn
                let content: Vec<Value> = reply.blocks.into_iter().filter(|b| !b.is_null()).map(|mut b| {
                    if b["type"] == "tool_use" && !b["input"].is_object() {
                        b["input"] = json!({});
                    }
                    b
                }).collect();
                s.hist.push(json!({ "role": "assistant", "content": content }));
                s.hist.push(json!({ "role": "user", "content": results }));
                s.hist_upto = s.messages.len();
                save_hist(&s);
                continue;
            }
            "refusal" => {
                let cat = reply.stop_details["category"].as_str().unwrap_or("").to_string();
                let mut s = st().lock();
                let text = if cat.is_empty() { tr("ai", "Claude declined to answer this question.") } else { trf("ai", "Claude declined to answer this question (%1).", &[&cat]) };
                push_text(&mut s, &shown, &format!("\n\n*{text}*"));
                s.hist_upto = s.messages.len(); // the declined turn stays out of the history
                save_hist(&s);
                return Ok(json!({ "gen_tokens": tokens, "duration_ms": started.elapsed().as_millis() as f64, "reason": "refusal", "fallback": fallback }));
            }
            other => {
                let mut s = st().lock();
                // a reply cut by the length limit may end in an unfinished call: it has no result, so it is left out
                let content: Vec<Value> = reply.blocks.into_iter().filter(|b| !b.is_null() && b["type"] != "tool_use").collect();
                if !content.is_empty() {
                    s.hist.push(json!({ "role": "assistant", "content": content }));
                }
                s.hist_upto = s.messages.len();
                save_hist(&s);
                let reason = if other == "max_tokens" { "length" } else { "eog" };
                return Ok(json!({ "gen_tokens": tokens, "duration_ms": started.elapsed().as_millis() as f64, "reason": reason, "fallback": fallback }));
            }
        }
    }
    let text = trf("ai", "Stopped: the model kept calling tools (%1 rounds).", &[&MAX_ROUNDS.to_string()]);
    record_tool(&json!({ "name": "—" }), false, &text);
    st().lock().hist_upto = usize::MAX; // the last round's calls have no answer: rebuilt at the next question
    Ok(json!({ "gen_tokens": tokens, "duration_ms": started.elapsed().as_millis() as f64, "reason": "error" }))
}

fn finish_api(run: u64, r: Result<Value, String>) {
    match r {
        Ok(stats) => {
            let mut s = st().lock();
            if s.run != run {
                return;
            }
            let model = s.device.trim_start_matches("Claude API · ").to_string();
            let model = s.messages.last().filter(|m| m.role == "assistant").map(|m| m.model.clone()).unwrap_or(model);
            finish_message(&mut s, &model, stats);
            s.busy = false;
            s.task = None;
            s.active_tool = Value::Null;
            if s.hist_upto != usize::MAX {
                s.hist_upto = s.messages.len();
            }
            save(&s);
            save_hist(&s);
            drop(s);
            emit();
        }
        Err(e) if e.is_empty() => {} // cancelled or replaced
        Err(e) => {
            {
                let mut s = st().lock();
                if s.run == run {
                    s.hist_upto = usize::MAX; // a turn may be missing: rebuilt at the next question
                }
            }
            fail(run, e)
        }
    }
}

/// One streamed request (retried on overload and rate limits before anything arrived).
async fn stream_once(run: u64, key: &str, body: &Value, fallback: bool) -> Result<Reply, String> {
    let mut attempt = 0;
    let resp = loop {
        attempt += 1;
        let mut rq = net::client().post(format!("{}/v1/messages", api_base())).header("x-api-key", key).header("anthropic-version", API_VERSION)
            .header("content-type", "application/json").body(body.to_string());
        if fallback {
            rq = rq.header("anthropic-beta", FALLBACK_BETA);
        }
        let r = rq.send().await;
        let retry = match &r {
            Ok(x) => matches!(x.status().as_u16(), 429 | 500 | 502 | 503 | 504 | 529),
            Err(e) => e.is_connect() || e.is_timeout(),
        };
        if retry && attempt < 3 {
            let wait = r.as_ref().ok().and_then(|x| x.headers().get("retry-after")).and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(2 * attempt as u64).min(20);
            tokio::time::sleep(Duration::from_secs(wait)).await;
            if st().lock().run != run {
                return Err(String::new());
            }
            continue;
        }
        match r {
            Ok(x) if x.status().is_success() => break x,
            Ok(x) => {
                let code = x.status().as_u16();
                let b = x.text().await.unwrap_or_default();
                return Err(http_error(code, &b));
            }
            Err(e) => return Err(trf("ai", "The Claude API could not be reached: %1", &[&short_err(&e)])),
        }
    };
    let mut resp = resp;
    let mut rep = Reply::default();
    let mut buf: Vec<u8> = vec![];
    loop {
        let chunk = match tokio::time::timeout(IDLE, resp.chunk()).await {
            Err(_) => return Err(tr("ai", "The Claude API stopped sending (no data for two minutes).")),
            Ok(Err(e)) => return Err(trf("ai", "The answer was cut: %1", &[&short_err(&e)])),
            Ok(Ok(None)) => break,
            Ok(Ok(Some(c))) => c,
        };
        buf.extend_from_slice(&chunk);
        // server-sent events: blocks separated by a blank line, the JSON in their "data:" lines
        while let Some(end) = find_event_end(&buf) {
            let ev: Vec<u8> = buf.drain(..end.0 + end.1).collect();
            let text = String::from_utf8_lossy(&ev[..end.0]).to_string();
            let data: String = text.lines().filter_map(|l| l.strip_prefix("data:")).map(|l| l.trim_start()).collect::<Vec<_>>().join("\n");
            if data.is_empty() {
                continue;
            }
            let Ok(j) = serde_json::from_str::<Value>(&data) else { continue };
            if st().lock().run != run {
                return Err(String::new());
            }
            if let Some(err) = on_api_event(&mut rep, &j) {
                return Err(err);
            }
        }
    }
    if rep.stop_reason.is_empty() {
        return Err(tr("ai", "The answer was cut before its end."));
    }
    Ok(rep)
}
/// The end of the first event in the buffer: (its length, the separator's).
fn find_event_end(b: &[u8]) -> Option<(usize, usize)> {
    let a = b.windows(2).position(|w| w == b"\n\n").map(|i| (i, 2));
    let c = b.windows(4).position(|w| w == b"\r\n\r\n").map(|i| (i, 4));
    match (a, c) {
        (Some(x), Some(y)) => Some(if x.0 <= y.0 { x } else { y }),
        (x, y) => x.or(y),
    }
}

/// One event of the stream: the blocks rebuilt as sent, the window's text grown. Some(error) ends the stream.
fn on_api_event(rep: &mut Reply, j: &Value) -> Option<String> {
    let ty = j["type"].as_str().unwrap_or("");
    let mut s = st().lock();
    let shown = if rep.model.is_empty() { api_model() } else { rep.model.clone() };
    let mut changed = false;
    match ty {
        "message_start" => {
            rep.model = j["message"]["model"].as_str().unwrap_or("").to_string();
        }
        "content_block_start" => {
            let i = j["index"].as_u64().unwrap_or(0) as usize;
            let b = j["content_block"].clone();
            while rep.blocks.len() <= i {
                rep.blocks.push(Value::Null);
                rep.partial_json.push(String::new());
            }
            match b["type"].as_str().unwrap_or("") {
                "thinking" => {
                    close_thinking(&mut s);
                    // a second reasoning in one message: a new message (the window folds one per message)
                    if s.messages.last().map(|m| m.role == "assistant" && empty_obj(&m.stats) && m.text.contains("<think>")).unwrap_or(false) {
                        if let Some(m) = s.messages.last_mut() {
                            m.stats = json!({ "partial": true });
                        }
                    }
                    push_text(&mut s, &shown, "<think>");
                    s.thinking = true;
                    if let Some(t) = b["thinking"].as_str().filter(|t| !t.is_empty()) {
                        push_text(&mut s, &shown, t);
                    }
                    changed = true;
                }
                "text" => {
                    close_thinking(&mut s);
                    if let Some(t) = b["text"].as_str().filter(|t| !t.is_empty()) {
                        push_text(&mut s, &shown, t);
                    }
                    changed = true;
                }
                "fallback" => {
                    rep.fallback = b["to"]["model"].as_str().unwrap_or("").to_string();
                    let from = b["from"]["model"].as_str().unwrap_or("");
                    close_thinking(&mut s);
                    let note = trf("ai", "%1 declined; %2 answers instead.", &[from, &rep.fallback]);
                    push_text(&mut s, &shown, &format!("\n\n*{note}*\n\n"));
                    changed = true;
                }
                _ => close_thinking(&mut s),
            }
            rep.blocks[i] = b;
        }
        "content_block_delta" => {
            let i = j["index"].as_u64().unwrap_or(0) as usize;
            let d = &j["delta"];
            let Some(b) = rep.blocks.get_mut(i) else { return None };
            match d["type"].as_str().unwrap_or("") {
                "text_delta" => {
                    let t = d["text"].as_str().unwrap_or("");
                    b["text"] = json!(format!("{}{t}", b["text"].as_str().unwrap_or("")));
                    push_text(&mut s, &shown, t);
                    changed = true;
                }
                "thinking_delta" => {
                    let t = d["thinking"].as_str().unwrap_or("");
                    b["thinking"] = json!(format!("{}{t}", b["thinking"].as_str().unwrap_or("")));
                    push_text(&mut s, &shown, t);
                    changed = true;
                }
                "signature_delta" => {
                    let t = d["signature"].as_str().unwrap_or("");
                    b["signature"] = json!(format!("{}{t}", b["signature"].as_str().unwrap_or("")));
                }
                "input_json_delta" => {
                    if let Some(p) = rep.partial_json.get_mut(i) {
                        p.push_str(d["partial_json"].as_str().unwrap_or(""));
                    }
                }
                _ => {}
            }
        }
        "content_block_stop" => {
            let i = j["index"].as_u64().unwrap_or(0) as usize;
            if let Some(b) = rep.blocks.get_mut(i) {
                if b["type"] == "tool_use" {
                    let raw = rep.partial_json.get(i).cloned().unwrap_or_default();
                    // what Claude sent, kept as it came for the history (an invalid one is answered with an error)
                    b["input"] = if raw.trim().is_empty() { json!({}) } else { serde_json::from_str::<Value>(&raw).ok().filter(|v| v.is_object()).unwrap_or(json!({})) };
                }
                if b["type"] == "thinking" {
                    close_thinking(&mut s);
                    changed = true;
                }
            }
        }
        "message_delta" => {
            if let Some(r) = j["delta"]["stop_reason"].as_str() {
                rep.stop_reason = r.to_string();
            }
            if !j["delta"]["stop_details"].is_null() {
                rep.stop_details = j["delta"]["stop_details"].clone();
            }
            rep.output_tokens = j["usage"]["output_tokens"].as_i64().unwrap_or(rep.output_tokens);
        }
        "error" => {
            let m = j["error"]["message"].as_str().unwrap_or("").to_string();
            let t = j["error"]["type"].as_str().unwrap_or("");
            return Some(if t == "overloaded_error" { tr("ai", "Claude is overloaded just now (529): try again in a moment.") } else { trf("ai", "The Claude API answered %1: %2", &[t, &m]) });
        }
        _ => {}
    }
    drop(s);
    if changed {
        emit();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plain_turns_merge_and_start_with_the_user() {
        let mut a = Msg::new("assistant", "orphan");
        a.stats = json!({ "reason": "eog" });
        let msgs = vec![a, Msg::new("user", "q1"), Msg::new("assistant", "<think>hmm</think>A1"), Msg::new("tool", "data"), Msg::new("assistant", "A2"), Msg::new("user", "q2")];
        let t = plain_turns(&msgs, 10_000);
        assert_eq!(t.len(), 3);
        assert_eq!(t[0], ("user".to_string(), "q1".to_string()));
        assert_eq!(t[1].1, "A1\n\nA2");
        assert_eq!(t[2].0, "user");
        assert!(plain_turns(&msgs, 3).iter().all(|(_, x)| x.len() <= 3));
    }
    #[test]
    fn events_split_on_blank_lines() {
        assert_eq!(find_event_end(b"event: a\ndata: {}\n\nrest"), Some((17, 2)));
        assert_eq!(find_event_end(b"data: {}\r\n\r\n"), Some((8, 4)));
        assert_eq!(find_event_end(b"data: {"), None);
    }
    #[test]
    fn inputs_are_checked() {
        assert!(checked_input("nope", "").unwrap().is_object());
        assert!(checked_input("nope", "{\"a\":").unwrap_err().starts_with("INVALID_JSON"));
        assert!(checked_input("nope", "[1]").is_err());
    }
    #[test]
    fn history_held_to_the_budget_whole_turns_out() {
        let text = |r: &str, t: &str| json!({ "role": r, "content": [{ "type": "text", "text": t }] });
        let call = |id: &str| json!({ "role": "assistant", "content": [
            { "type": "thinking", "thinking": "x", "signature": "s" },
            { "type": "tool_use", "id": id, "name": "t", "input": {} }] });
        let result = |id: &str, n: usize| json!({ "role": "user", "content": [{ "type": "tool_result", "tool_use_id": id, "content": "9".repeat(n) }] });
        let mut h = vec![text("user", "q1"), text("assistant", "a1"), text("user", "q2"), call("a"), result("a", 5000), call("b"), result("b", 5000)];
        // within the budget: untouched, thinking kept
        assert!(!fit_history(&mut h.clone(), 1_000_000));
        // the first question out, then the current question's oldest round; the latest round stays
        let mut cut = h.clone();
        assert!(fit_history(&mut cut, 6000));
        assert_eq!(cut[0], text("user", "q2"));
        assert_eq!(cut.len(), 3);
        assert_eq!(cut[1]["content"][0]["id"], "b");
        assert!(has_tool_results(&cut[2]));
        assert!(cut.iter().all(|m| m["content"].as_array().unwrap().iter().all(|b| b["type"] != "thinking")), "thinking stripped once cut");
        // never below the question and its latest round, never a result without its call
        assert!(fit_history(&mut h, 10));
        assert_eq!(h.len(), 3);
        assert_eq!(h[1]["content"][0]["type"], "tool_use");
        assert_eq!(h[2]["content"][0]["tool_use_id"], "b");
    }
    #[test]
    fn budget_follows_the_window() {
        assert!(request_budget_chars("claude-opus-5-5") > 1_500_000);
        assert!(request_budget_chars("claude-haiku-4-5") < request_budget_chars("claude-haiku-5-5"));
        assert!(request_budget_chars("claude-haiku-4-5") / CHARS_PER_TOKEN + MAX_TOKENS as usize <= 200_000);
    }
    #[test]
    fn answer_without_reasoning() {
        assert_eq!(answer_of("<think>x</think>\nYes"), "Yes");
        assert_eq!(answer_of("<think>still"), "");
        assert_eq!(answer_of("plain"), "plain");
    }
}
