//! `Deepwater --mcp-stdio` (the Qt app's ai/McpBridge): the MCP server Claude Code and Claude Desktop start. No window, no
//! Dock icon: it reads JSON-RPC messages from its standard input, one per line (MCP's stdio transport), and writes the
//! answers to its standard output. The handshake (initialize, tools/list, ping) is answered here, Deepwater open or not, so
//! the client always has the tools; each tools/call is posted to the Deepwater that is open on this computer (mcp_server.rs,
//! /mcp/ext, port and key from <data>/mcp/connection.json, re-read for every call so an app opened or restarted meanwhile is
//! found). When the app is closed or "Claude outside Deepwater" is off, the call answers an error that says so; it never
//! starts the app. Diagnostics go to standard error (Claude's MCP log).
//!
//! Declaring the bridge to the clients (AI › LLM › Integration buttons), under the name "deepwater":
//!   Claude Code: `claude mcp add --scope user deepwater -- <this program> --mcp-stdio` (its own command, so its config stays
//!   its own); Claude Desktop: the "deepwater" entry of claude_desktop_config.json's mcpServers, in every copy of that file
//!   the machine has, each copied to claude_desktop_config.json.deepwater-backup before the first change. Neither holds a key.
use crate::claudecode::{self, desktop};
use crate::mcp_server;
use dw_core::i18n::tr;
use dw_core::tools::ToolDef;
use serde_json::{json, Value};
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};

const CLOSED: &str = "Deepwater is not open on this computer, or \"Claude outside Deepwater\" is off (AI › LLM › Integration). Ask the user to open Deepwater with that switch on, then call the tool again: nothing to reconnect or restart.";

/// --mcp-stdio among the arguments.
pub fn wanted(args: &[String]) -> bool {
    args.iter().skip(1).any(|a| a == "--mcp-stdio")
}

fn out(w: &mut impl Write, line: &str) {
    let _ = w.write_all(line.as_bytes());
    let _ = w.write_all(b"\n");
    let _ = w.flush();
}
fn rpc_result(id: &Value, r: Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "result": r }).to_string()
}
fn rpc_error(id: &Value, msg: &str, code: i64) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": msg } }).to_string()
}
// a tool call that could not reach the app: an answer Claude reads (isError), not a broken server
fn tool_error(id: &Value, msg: &str) -> String {
    rpc_result(id, json!({ "content": [{ "type": "text", "text": msg }], "isError": true }))
}

/// One HTTP POST to the app; None when it could not be reached.
fn post(body: &str) -> Option<(u16, Vec<u8>)> {
    let c: Value = serde_json::from_slice(&std::fs::read(mcp_server::connection_file()).ok()?).ok()?;
    let port = c["port"].as_u64().unwrap_or(0) as u16;
    let token = c["token"].as_str().unwrap_or("").to_string();
    let path = c["path"].as_str().unwrap_or("/mcp/ext").to_string();
    if port == 0 || token.is_empty() {
        return None;
    }
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let mut s = std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_secs(3)).ok()?;
    s.set_write_timeout(Some(std::time::Duration::from_secs(5))).ok()?;
    // a tool may take up to a few minutes (its own time limit decides): wait as long as the socket stays open
    s.set_read_timeout(Some(std::time::Duration::from_secs(310))).ok()?;
    let req = format!("POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    s.write_all(req.as_bytes()).ok()?;
    let mut buf = vec![];
    let mut chunk = [0u8; 16384];
    let mut head_end: Option<usize> = None;
    let mut len: Option<usize> = None;
    let mut status = 0u16;
    loop {
        let n = match s.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => n,
            Err(_) => break,
        };
        buf.extend_from_slice(&chunk[..n]);
        if head_end.is_none() {
            if let Some(e) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                head_end = Some(e);
                let head = String::from_utf8_lossy(&buf[..e]).to_string();
                status = head.get(9..12).and_then(|x| x.parse().ok()).unwrap_or(0);
                for l in head.lines() {
                    if l.to_lowercase().starts_with("content-length:") {
                        len = l[15..].trim().parse().ok();
                    }
                }
            }
        }
        if let (Some(e), Some(l)) = (head_end, len) {
            if buf.len() >= e + 4 + l {
                break;
            }
        }
    }
    let e = head_end?;
    let body = match len {
        Some(l) => buf[e + 4..(e + 4 + l).min(buf.len())].to_vec(),
        None => buf[e + 4..].to_vec(),
    };
    Some((status, body))
}

/// Runs until standard input ends; the exit code. `tools`: the read_data tools (built without the app's registry).
pub fn run(tools: Vec<ToolDef>) -> i32 {
    let refs: Vec<&ToolDef> = tools.iter().collect();
    let list = mcp_server::tool_list_of(&refs);
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut w = stdout.lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let msg = line.trim();
        if msg.is_empty() {
            continue;
        }
        let rq: Value = serde_json::from_str(msg).unwrap_or(Value::Null);
        let Some(id) = rq.get("id").cloned() else { continue }; // notifications: nothing to answer, nothing to do
        let m = rq["method"].as_str().unwrap_or("");
        // the handshake never depends on the app: a client that asked while Deepwater was closed took the error for a dead
        // server, dropped its tools and never asked again, even once Deepwater was open
        match m {
            "initialize" => out(&mut w, &rpc_result(&id, mcp_server::initialize_result(rq["params"]["protocolVersion"].as_str().unwrap_or("")))),
            "ping" => out(&mut w, &rpc_result(&id, json!({}))),
            "tools/list" => out(&mut w, &rpc_result(&id, json!({ "tools": list }))),
            "tools/call" => match post(msg) {
                Some((status, answer)) if status != 404 && status != 401 => {
                    let a = String::from_utf8_lossy(&answer).trim().to_string();
                    if a.is_empty() {
                        out(&mut w, &tool_error(&id, &format!("Deepwater answered HTTP {status} without a body")));
                    } else {
                        out(&mut w, &a);
                    }
                }
                _ => {
                    eprintln!("[deepwater] {CLOSED}");
                    out(&mut w, &tool_error(&id, CLOSED));
                }
            },
            _ => out(&mut w, &rpc_error(&id, &format!("method not found: {m}"), -32601)),
        }
    }
    0
}

/// This program's path, as the clients start it (native separators). Under the Qt app's name (…/MacOS/Deepwater,
/// Deepwater.exe) when that name opens this same file (the default, case-insensitive volumes): the entries the Qt app
/// wrote into the clients' settings stay valid and identical, and the Integration text reads "Deepwater --mcp-stdio".
/// On a case-sensitive volume, the file's own name (the bundle's binary is "deepwater").
pub fn program() -> String {
    let Ok(exe) = std::env::current_exe() else { return String::new() };
    let qt = exe.with_file_name(if cfg!(windows) { "Deepwater.exe" } else { "Deepwater" });
    let p = if exe.file_name() != qt.file_name() && same_file(&exe, &qt) { qt } else { exe };
    p.to_string_lossy().to_string()
}

fn same_file(a: &Path, b: &Path) -> bool {
    let (Ok(ma), Ok(mb)) = (std::fs::metadata(a), std::fs::metadata(b)) else { return false };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ma.dev() == mb.dev() && ma.ino() == mb.ino()
    }
    #[cfg(not(unix))]
    {
        // Windows volumes are case-insensitive: both names open one file
        ma.len() == mb.len() && ma.modified().ok() == mb.modified().ok()
    }
}

fn home() -> PathBuf {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default()
}

/// ~/.claude.json declares "deepwater" (user scope).
pub fn in_claude_code() -> bool {
    std::fs::read(home().join(".claude.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).map(|v| v["mcpServers"].get("deepwater").is_some()).unwrap_or(false)
}

/// A test profile never writes the user's own Claude settings (they are not the profile's).
fn test_profile_guard() -> Result<(), String> {
    if dw_core::settings::is_test_profile() {
        return Err("not in a test profile (DW_PROFILE): Claude's own settings belong to the user".into());
    }
    Ok(())
}

async fn run_claude(args: &[&str]) -> (i32, String) {
    let Some(bin) = claudecode::binary() else { return (-1, tr("ai", "Claude Code could not start.")) };
    let mut c = tokio::process::Command::new(bin);
    c.args(args).env_clear().envs(claudecode::environment()).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).kill_on_drop(true);
    #[cfg(windows)]
    c.creation_flags(crate::engine::CREATE_NO_WINDOW); // no console window for ADD / REMOVE (the Qt app's QProcess)
    let Ok(child) = c.spawn() else { return (-1, tr("ai", "Claude Code could not start.")) };
    let pid = child.id();
    match tokio::time::timeout(std::time::Duration::from_secs(30), child.wait_with_output()).await {
        Ok(Ok(o)) => {
            let mut s = String::from_utf8_lossy(&o.stdout).to_string();
            s.push_str(&String::from_utf8_lossy(&o.stderr));
            (o.status.code().unwrap_or(-1), s.trim().to_string())
        }
        _ => {
            // timed out: its whole tree ended (Windows: node.exe under an npm claude.cmd)
            if let Some(p) = pid.filter(|_| cfg!(windows)) {
                dw_core::procs::kill_tree(p);
            }
            (-1, String::new())
        }
    }
}
fn last_lines(s: &str, n: usize) -> String {
    let l: Vec<&str> = s.lines().collect();
    l[l.len().saturating_sub(n)..].join("\n")
}

/// Runs `claude mcp remove/add`: Ok, or the error to show.
pub async fn set_in_claude_code(on: bool) -> Result<(), String> {
    test_profile_guard()?;
    if claudecode::binary().is_none() {
        return Err(tr("ai", "Claude Code is not installed on this computer."));
    }
    // removed first in both cases: an entry left by an older copy of the app (another path) is replaced, not kept
    let (code, out) = run_claude(&["mcp", "remove", "--scope", "user", "deepwater"]).await;
    let gone = code == 0 || out.contains("No MCP server");
    if !on {
        return if gone { Ok(()) } else { Err(last_lines(&out, 2)) };
    }
    let prog = program();
    let (code, out) = run_claude(&["mcp", "add", "--scope", "user", "deepwater", "--", &prog, "--mcp-stdio"]).await;
    if code == 0 { Ok(()) } else { Err(last_lines(&out, 2)) }
}

pub fn claude_desktop_configs() -> Vec<PathBuf> {
    desktop::config_files()
}
pub fn in_claude_desktop() -> bool {
    claude_desktop_configs().iter().any(|p| desktop::has_entry(p, "deepwater"))
}
pub fn set_in_claude_desktop(on: bool) -> Result<(), String> {
    test_profile_guard()?;
    let paths = claude_desktop_configs();
    if paths.is_empty() {
        return Err(tr("ai", "Claude Desktop is not installed on this computer."));
    }
    // a file Deepwater cannot read is never overwritten: the user's other servers are in it
    desktop::set_entry(&paths, "deepwater", &json!({ "command": program(), "args": ["--mcp-stdio"] }), on, &tr("ai", "%1 is not valid JSON: fix it or add the entry by hand."))
}
