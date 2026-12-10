//! Deepwater's MCP server for the Claude Code integration (the Qt app's ai::McpServer): MCP "Streamable HTTP" with plain
//! JSON replies, on 127.0.0.1 only, on a free port chosen at the first use. One endpoint per environment, /mcp/<n>, each
//! with its own random token (new at every launch, written only to that environment's private mcp.json, mode 0600).
//!
//! What it offers is the cube's permission and nothing else: tools/list = the tools of the skills the environment grants
//! now; tools/call checks the skill again, refuses when no question of that environment is being answered by Claude Code,
//! caps the calls per question (engine.rs), and hands each call to Engine::record_tool (chat line + tool journal).
//! Requests with an Origin header (browsers) or a Host other than 127.0.0.1/localhost are refused; the token is compared in
//! constant time; third parties' text in a result is marked as data (clock::wrap_external).
//!
//! Outside Deepwater (Claude Code and Claude Desktop started by the user, not by a cube): off by default (ai.mcp.external).
//! When on, /mcp/ext answers with its own key, written with the port to <data>/mcp/connection.json (mode 0600, new at each
//! launch); the clients do not hold the key: they start `Deepwater --mcp-stdio` (mcp_bridge.rs), which reads that file and
//! relays each JSON-RPC line here. Only the read_data skill, less the user's own data (EXT_PERSONAL: the trading journal), at
//! most 30 calls a minute, each written to <data>/mcp/journal.jsonl (which tool, its arguments, whether it answered: not
//! the data). ML and backtests stay with the cubes (they are named after an environment).
//!
//! The Claude window (assistant.rs) with Claude Code: /mcp/chat, its own token (written only to <data>/ai/chat/mcp.json,
//! mode 0600), the read_data skill whole, each call checked and recorded by the window (none while it is not answering).
use crate::clock::{self, EXTERNAL_RULE};
use crate::{assistant, engine, slots};
use dw_core::tools::ToolDef;
use dw_core::{paths, settings};
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, AtomicU16, Ordering};
use std::sync::OnceLock;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub const EXT_PER_MINUTE: usize = 30;
pub const EXT_SKILLS: [&str; 1] = ["read_data"];
/// Tools of those skills that read the user's own data (the trading journal and its account): kept for Deepwater's own
/// assistant, never offered outside. An outside client reads third parties' text (news headlines, research notes) in the
/// same conversation, and a prompt hidden there could otherwise have it send the journal somewhere.
pub const EXT_PERSONAL: [&str; 1] = ["get_track_record"];

/// Whether an outside client (/mcp/ext, the stdio bridge) may see and call this tool.
pub fn external_tool(t: &ToolDef) -> bool {
    EXT_SKILLS.contains(&t.skill.as_str()) && !EXT_PERSONAL.contains(&t.name.as_str())
}
const MAX_REQUEST: usize = 1 << 20; // a JSON-RPC request is a few hundred bytes

struct Server {
    port: AtomicU16,
    tokens: Vec<String>,
    ext_token: String,
    chat_token: String,
    ext_times: Mutex<VecDeque<i64>>,
    ext_calls: AtomicU32,
    listen_lock: Mutex<()>,
}

pub fn random_token() -> String {
    let a = uuid::Uuid::new_v4();
    let b = uuid::Uuid::new_v4();
    hex::encode([a.as_bytes().as_slice(), b.as_bytes().as_slice()].concat())
}

fn server() -> &'static Server {
    static S: OnceLock<Server> = OnceLock::new();
    S.get_or_init(|| Server {
        port: AtomicU16::new(0),
        tokens: (0..slots::COUNT).map(|_| random_token()).collect(),
        ext_token: random_token(),
        chat_token: random_token(),
        ext_times: Mutex::new(VecDeque::new()),
        ext_calls: AtomicU32::new(0),
        listen_lock: Mutex::new(()),
    })
}

pub fn port() -> u16 {
    server().port.load(Ordering::Relaxed)
}
pub fn connection_file() -> PathBuf {
    paths::data("mcp").join("connection.json")
}
pub fn external_enabled() -> bool {
    settings::bool("ai.mcp.external", false)
}
pub fn external_calls() -> u32 {
    server().ext_calls.load(Ordering::Relaxed)
}

/// What /mcp/ext says of itself, the same with or without a window: the bridge answers the handshake with these, so a
/// client started before Deepwater still gets its tools.
pub fn initialize_result(v: &str) -> Value {
    json!({
        "protocolVersion": if v.is_empty() { "2025-06-18" } else { v },
        "capabilities": { "tools": { "listChanged": false } },
        "serverInfo": { "name": "deepwater", "version": "1.0" },
        "instructions": format!("Deepwater's data, as the trading terminal open on this computer shows it (markets, news, calendar, economy, positioning…). Quote figures as the tools give them, with their time; never invent a missing one. {EXTERNAL_RULE}"),
    })
}
pub fn tool_list_of(tools: &[&ToolDef]) -> Value {
    Value::Array(tools.iter().map(|t| json!({ "name": t.name, "description": t.description, "inputSchema": t.parameters })).collect())
}
fn ext_tools() -> Vec<&'static ToolDef> {
    clock::for_skills(&EXT_SKILLS.iter().map(|s| s.to_string()).collect::<Vec<_>>()).into_iter().filter(|t| external_tool(t)).collect()
}

/// A file holding a token: owner read/write only (0600 on Unix) from its creation, never readable in between.
fn write_private(path: &std::path::Path, v: &Value) -> bool {
    paths::write_atomic_private(path, serde_json::to_string_pretty(v).unwrap_or_default().as_bytes()).is_ok()
}

fn write_connection() -> bool {
    write_private(&connection_file(), &json!({ "port": port(), "token": server().ext_token, "path": "/mcp/ext", "pid": std::process::id() as f64 }))
}

/// At launch: listens when the setting is on (and writes connection.json), else removes the file.
pub fn start_external() {
    if !external_enabled() {
        let _ = std::fs::remove_file(connection_file());
        return;
    }
    if listen() {
        write_connection();
    }
    dw_core::events::emit("ai", json!({ "kind": "mcp" }));
}
pub fn set_external_enabled(on: bool) {
    settings::set_value("ai.mcp.external", Value::Bool(on));
    start_external();
    dw_core::events::emit("ai", json!({ "kind": "mcp" }));
}

/// Starts listening if needed (inside the async runtime).
pub fn listen() -> bool {
    let s = server();
    let _g = s.listen_lock.lock();
    if s.port.load(Ordering::Relaxed) != 0 {
        return true;
    }
    let Ok(l) = std::net::TcpListener::bind("127.0.0.1:0") else { return false };
    let Ok(addr) = l.local_addr() else { return false };
    if l.set_nonblocking(true).is_err() {
        return false;
    }
    let Ok(h) = tokio::runtime::Handle::try_current() else { return false };
    let _enter = h.enter();
    let Ok(tl) = tokio::net::TcpListener::from_std(l) else { return false };
    s.port.store(addr.port(), Ordering::Relaxed);
    h.spawn(async move {
        loop {
            let sock = match tl.accept().await {
                Ok((sock, _)) => sock,
                Err(_) => {
                    // an error that lasts (EMFILE: out of file descriptors) would otherwise spin a core; a pause lets
                    // connections close
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                    continue;
                }
            };
            tokio::spawn(connection(sock));
        }
    });
    true
}

/// Writes <env folder>/mcp.json for `claude --mcp-config`; None on failure.
pub fn write_config(env: usize) -> Option<PathBuf> {
    if env >= slots::COUNT || !listen() {
        return None;
    }
    let dir = slots::folder(env);
    let cfg = json!({ "mcpServers": { "deepwater": { "type": "http", "url": format!("http://127.0.0.1:{}/mcp/{}", port(), env + 1),
        "headers": { "Authorization": format!("Bearer {}", server().tokens[env]) } } } });
    let path = dir.join("mcp.json");
    // write_atomic drops a link first: the token must not land elsewhere
    if write_private(&path, &cfg) { Some(path) } else { None }
}

/// Writes <dir>/mcp.json for the Claude window's `claude --mcp-config`; None on failure.
pub fn write_chat_config(dir: &std::path::Path) -> Option<PathBuf> {
    if !listen() {
        return None;
    }
    let cfg = json!({ "mcpServers": { "deepwater": { "type": "http", "url": format!("http://127.0.0.1:{}/mcp/chat", port()),
        "headers": { "Authorization": format!("Bearer {}", server().chat_token) } } } });
    let path = dir.join("mcp.json");
    if write_private(&path, &cfg) { Some(path) } else { None }
}

fn ct_eq(want: &[u8], got: &[u8]) -> bool {
    // compared in constant time: how long a wrong token takes to refuse must not tell how much of it was right
    let mut diff: u8 = if got.len() == want.len() { 0 } else { 1 };
    for (i, w) in want.iter().enumerate() {
        diff |= w ^ got.get(i).copied().unwrap_or(0);
    }
    diff == 0
}

/// 0 when a request may go on, else the HTTP status to refuse it with: decided from the head alone, before any body.
fn gate(path: &str, h: &HashMap<String, String>) -> u16 {
    // only local programs that hold the token: no browser page (Origin), no DNS-rebound host name
    let host_port = h.get("host").cloned().unwrap_or_default();
    let host = host_port.split(':').next().unwrap_or("");
    if h.contains_key("origin") || (host != "127.0.0.1" && host != "localhost") {
        return 403;
    }
    if !path.starts_with("/mcp/") {
        return 404;
    }
    let got = h.get("authorization").cloned().unwrap_or_default();
    if path == "/mcp/ext" {
        if !external_enabled() {
            return 404;
        }
        return if ct_eq(format!("Bearer {}", server().ext_token).as_bytes(), got.as_bytes()) { 0 } else { 401 };
    }
    if path == "/mcp/chat" {
        return if ct_eq(format!("Bearer {}", server().chat_token).as_bytes(), got.as_bytes()) { 0 } else { 401 };
    }
    let env: i64 = path[5..].parse().unwrap_or(0) - 1;
    if env < 0 || env >= slots::COUNT as i64 {
        return 404;
    }
    let tok = &server().tokens[env as usize];
    if tok.is_empty() || !ct_eq(format!("Bearer {tok}").as_bytes(), got.as_bytes()) {
        return 401;
    }
    0
}

fn reply(code: u16, body: &[u8], extra: &str) -> Vec<u8> {
    let text = match code { 200 => "OK", 202 => "Accepted", 400 => "Bad Request", 401 => "Unauthorized", 403 => "Forbidden", 404 => "Not Found", 405 => "Method Not Allowed", _ => "Error" };
    let mut head = format!("HTTP/1.1 {code} {text}\r\n");
    if !body.is_empty() {
        head.push_str("Content-Type: application/json\r\n");
    }
    head.push_str(&format!("Content-Length: {}\r\n{extra}Cache-Control: no-store\r\n\r\n", body.len()));
    let mut out = head.into_bytes();
    out.extend_from_slice(body);
    out
}
fn rpc_result(id: &Value, result: Value) -> Vec<u8> {
    json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string().into_bytes()
}
fn rpc_error(id: &Value, code: i64, msg: &str) -> Vec<u8> {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": msg } }).to_string().into_bytes()
}
fn tool_text(id: &Value, ok: bool, text: &str) -> Vec<u8> {
    rpc_result(id, json!({ "content": [{ "type": "text", "text": text }], "isError": !ok }))
}

async fn connection(mut sock: tokio::net::TcpStream) {
    let mut buf: Vec<u8> = vec![];
    let mut chunk = vec![0u8; 16384];
    loop {
        // a connection that sends nothing for 30 s is closed
        let n = match tokio::time::timeout(std::time::Duration::from_secs(30), sock.read(&mut chunk)).await {
            Ok(Ok(n)) if n > 0 => n,
            _ => return,
        };
        buf.extend_from_slice(&chunk[..n]);
        loop {
            let Some(end) = find(&buf, b"\r\n\r\n") else {
                if buf.len() > 16384 {
                    return;
                }
                break;
            };
            let head = String::from_utf8_lossy(&buf[..end]).to_string();
            let mut lines = head.split('\n');
            let req: Vec<String> = lines.next().unwrap_or("").trim().split(' ').map(String::from).collect();
            let mut h = HashMap::new();
            for l in lines {
                if let Some((k, v)) = l.split_once(':') {
                    h.insert(k.trim().to_lowercase(), v.trim().to_string());
                }
            }
            let len: i64 = h.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
            if len < 0 || len as usize > MAX_REQUEST || req.len() < 2 {
                return;
            }
            // the head decides: a request without the token is refused before its body is buffered
            let code = gate(&req[1], &h);
            if code != 0 {
                let _ = sock.write_all(&reply(code, b"", "")).await;
                return;
            }
            if buf.len() < end + 4 + len as usize {
                break; // body still arriving
            }
            let body = buf[end + 4..end + 4 + len as usize].to_vec();
            buf.drain(..end + 4 + len as usize);
            let out = handle(&req[0], &req[1], &h, &body).await;
            if sock.write_all(&out).await.is_err() {
                return;
            }
        }
    }
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

async fn handle(method: &str, path: &str, h: &HashMap<String, String>, body: &[u8]) -> Vec<u8> {
    let code = gate(path, h);
    if code != 0 {
        return reply(code, b"", "");
    }
    let ext = path == "/mcp/ext";
    let chat = path == "/mcp/chat";
    let env: usize = if ext || chat { 0 } else { (path[5..].parse::<usize>().unwrap_or(1)).saturating_sub(1) };
    if method == "DELETE" {
        return reply(200, b"", "");
    }
    if method != "POST" {
        return reply(405, b"", "Allow: POST, DELETE\r\n");
    }
    let Ok(rq) = serde_json::from_slice::<Value>(body) else { return reply(400, &rpc_error(&Value::Null, -32700, "parse error"), "") };
    if !rq.is_object() {
        return reply(400, &rpc_error(&Value::Null, -32700, "parse error"), "");
    }
    let m = rq["method"].as_str().unwrap_or("").to_string();
    let Some(id) = rq.get("id").cloned() else { return reply(202, b"", "") }; // notifications (initialized, cancelled…)
    let params = rq.get("params").cloned().unwrap_or(json!({}));
    let ok = |b: Vec<u8>| reply(200, &b, "");
    match m.as_str() {
        "initialize" if ext => ok(rpc_result(&id, initialize_result(params["protocolVersion"].as_str().unwrap_or("")))),
        "initialize" => {
            let v = params["protocolVersion"].as_str().unwrap_or("");
            ok(rpc_result(&id, json!({ "protocolVersion": if v.is_empty() { "2025-06-18" } else { v }, "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": "deepwater", "version": "1.0" },
                "instructions": "Deepwater's data, as the trading terminal shows it. Only the tools this environment's skills grant." })))
        }
        "ping" => ok(rpc_result(&id, json!({}))),
        "tools/list" if chat => ok(rpc_result(&id, json!({ "tools": tool_list_of(&assistant::tools()) }))),
        "tools/call" if chat => {
            let (good, text) = assistant::mcp_call(&params).await;
            ok(tool_text(&id, good, &text))
        }
        "tools/list" if ext => ok(rpc_result(&id, json!({ "tools": tool_list_of(&ext_tools()) }))),
        "tools/list" => ok(rpc_result(&id, json!({ "tools": tool_list_of(&clock::for_skills(&slots::skills(env))) }))),
        "tools/call" if ext => ok(external_call(&id, &params).await),
        "tools/call" => ok(env_call(env, &id, &params).await),
        _ => ok(rpc_error(&id, -32601, &format!("method not found: {m}"))),
    }
}

async fn env_call(env: usize, id: &Value, params: &Value) -> Vec<u8> {
    let name = params["name"].as_str().unwrap_or("").to_string();
    let args = params.get("arguments").cloned().filter(|a| a.is_object()).unwrap_or(json!({}));
    let call = json!({ "name": name, "arguments": args });
    let mask = clock::mask_for(env as i32); // blind trials: dates, the market's name and price level masked both ways
    // a call refused before it runs is answered without a "TOOL" line in the conversation (anything holding the token could
    // otherwise write lines there)
    let Some(e) = engine::at(env) else { return tool_text(id, false, "refused: no such environment") };
    if let Some(why) = e.tool_gate() {
        return tool_text(id, false, &why);
    }
    let Some(tool) = clock::find(&name) else { return tool_text(id, false, &format!("error: there is no tool named \"{name}\"")) };
    if !slots::has_skill(env, &tool.skill) {
        return tool_text(id, false, &format!("refused: this environment does not grant the skill \"{}\" any more", tool.skill));
    }
    // the evaluation clock: a tool that only knows the present is refused, and the refusal is journaled
    if let Some(why) = clock::clock_gate(tool, slots::as_of(env)) {
        let text = crate::blind::out(&mask, &why);
        e.record_tool(&call, false, &text);
        return tool_text(id, false, &text);
    }
    e.begin_tool(&call);
    let r = clock::run(tool, args, clock::caller(env as i32, "Claude Code"), &mask).await;
    e.record_tool(&call, r.ok, &r.text);
    tool_text(id, r.ok, &r.text)
}

async fn external_call(id: &Value, params: &Value) -> Vec<u8> {
    let name = params["name"].as_str().unwrap_or("").to_string();
    let args = params.get("arguments").cloned().filter(|a| a.is_object()).unwrap_or(json!({}));
    let tool = clock::find(&name).filter(|t| external_tool(t));
    let Some(tool) = tool else { return tool_text(id, false, &format!("error: there is no tool named \"{name}\"")) };
    let now = chrono::Utc::now().timestamp_millis();
    {
        let mut t = server().ext_times.lock();
        while t.front().map(|x| now - x > 60000).unwrap_or(false) {
            t.pop_front();
        }
        if t.len() >= EXT_PER_MINUTE {
            return tool_text(id, false, &format!("refused: at most {EXT_PER_MINUTE} Deepwater tool calls a minute; wait a little and answer with what you have read"));
        }
        t.push_back(now);
    }
    server().ext_calls.fetch_add(1, Ordering::Relaxed);
    dw_core::events::emit("ai", json!({ "kind": "mcp" }));
    let r = clock::run(tool, args.clone(), clock::caller(-1, "Claude (outside Deepwater)"), &crate::blind::Mask::default()).await;
    // the journal: which tool, its arguments, whether it answered (not the data itself)
    {
        use std::io::Write;
        let path = paths::data("mcp").join("journal.jsonl");
        paths::drop_link(&path);
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
            let line = json!({ "at": chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(), "tool": name, "arguments": args, "ok": r.ok, "chars": r.text.chars().count() });
            let _ = f.write_all((line.to_string() + "\n").as_bytes());
        }
    }
    tool_text(id, r.ok, &r.text)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gates() {
        let mut h = HashMap::new();
        h.insert("host".to_string(), "127.0.0.1:5000".to_string());
        assert_eq!(gate("/mcp/1", &h), 401, "no token");
        h.insert("authorization".to_string(), format!("Bearer {}", server().tokens[0]));
        assert_eq!(gate("/mcp/1", &h), 0);
        assert_eq!(gate("/mcp/2", &h), 401, "another environment's token");
        assert_eq!(gate("/mcp/9", &h), 404);
        assert_eq!(gate("/other", &h), 404);
        let mut o = h.clone();
        o.insert("origin".into(), "http://evil.example".into());
        assert_eq!(gate("/mcp/1", &o), 403, "a browser page");
        let mut r = h.clone();
        r.insert("host".into(), "evil.example:5000".into());
        assert_eq!(gate("/mcp/1", &r), 403, "a rebound host name");
        assert_eq!(gate("/mcp/ext", &h), 404, "off by default");
        assert_eq!(gate("/mcp/chat", &h), 401, "an environment's token is not the window's");
        let mut c = h.clone();
        c.insert("authorization".into(), format!("Bearer {}", server().chat_token));
        assert_eq!(gate("/mcp/chat", &c), 0);
        assert_eq!(gate("/mcp/1", &c), 401, "the window's token is not an environment's");
        assert!(ct_eq(b"abc", b"abc") && !ct_eq(b"abc", b"abd") && !ct_eq(b"abc", b"ab"));
    }
    #[test]
    fn external_list_has_no_personal_data() {
        // the bridge's list (built without the registry) and the server's own
        let bridge: Vec<String> = crate::tools::read_data().into_iter().filter(external_tool).map(|t| t.name).collect();
        assert!(!bridge.is_empty() && bridge.iter().any(|n| n == "get_news"));
        assert!(!bridge.iter().any(|n| n == "get_track_record"), "the trading journal stays inside Deepwater");
        // the in-app assistant keeps it
        assert!(crate::tools::read_data().iter().any(|t| t.name == "get_track_record"));
    }
    // a file with a token is never readable by others, not even for a moment (no chmod after the write)
    #[cfg(unix)]
    #[test]
    fn token_files_are_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("dw-mcp-token-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let f = dir.join("connection.json");
        assert!(write_private(&f, &json!({ "token": "t" })));
        assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
