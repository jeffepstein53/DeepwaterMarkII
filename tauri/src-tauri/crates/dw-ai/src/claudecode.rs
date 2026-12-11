//! Claude Code (Anthropic's command-line agent) as an integration of AI › LLM › Integration, loadable into an AI › Agents
//! environment like a local model (slot repo "integration", file "claude-code"). The Qt app's ai::claudecode.
//!
//! Deepwater never holds a key for it: the `claude` program installed on this computer runs with the user's own sign-in.
//! In a cube, the engine runs one `claude -p` per question with every built-in tool switched off (no shell, no files, no
//! web) and only Deepwater's MCP server (mcp_server.rs), which offers the tools of the skills the cube grants. What it
//! reads is sent to Anthropic: the cube and the Integration page say so.
//!
//! Its transcripts (CLEAR of an environment) and Claude Desktop's config files are here too.
use dw_core::settings;
use parking_lot::Mutex;
use regex::Regex;
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const REPO: &str = "integration";
pub const FILE: &str = "claude-code";
pub fn is_key(repo: &str, file: &str) -> bool {
    repo == REPO && file == FILE
}

fn home() -> PathBuf {
    dirs_home().unwrap_or_else(|| PathBuf::from("."))
}
fn dirs_home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}
const SEP: char = if cfg!(windows) { ';' } else { ':' };

/// PATH completed for a GUI app (Finder starts apps with a bare PATH); the rest of the environment as it is. The child
/// gets it too: `claude` installed with npm is a `#!/usr/bin/env node` script, which needs node's folder on its PATH.
pub fn environment() -> HashMap<String, String> {
    let mut env: HashMap<String, String> = std::env::vars().collect();
    let h = home();
    // Windows names it "Path" (names are case-insensitive there): taken whatever its case and put back as the one
    // "PATH" key. Left as it was, the child got both, in a random order, and half the time only the two added folders
    // (npm's claude.cmd then found no node)
    let key = env.keys().find(|k| k.eq_ignore_ascii_case("PATH")).cloned();
    let current = key.and_then(|k| env.remove(&k));
    let mut path: Vec<String> = current.map(|p| p.split(SEP).filter(|x| !x.is_empty()).map(String::from).collect()).unwrap_or_default();
    let extra: Vec<String> = if cfg!(windows) {
        vec![h.join(".local/bin").to_string_lossy().into(), format!("{}/npm", std::env::var("APPDATA").unwrap_or_default())]
    } else {
        // the user's own PATH (their shell's profile), then the usual places, then the Node version managers' (whose
        // setup is often in the interactive rc file a login shell does not read)
        let mut v = login_path().clone();
        v.extend([h.join(".local/bin").to_string_lossy().into(), h.join(".claude/local").to_string_lossy().into(), "/opt/homebrew/bin".into(), "/usr/local/bin".into(), "/usr/bin".into(), "/bin".into()]);
        v.extend(node_manager_bins(&h));
        v
    };
    for d in extra {
        if !path.contains(&d) {
            path.push(d);
        }
    }
    env.insert("PATH".into(), path.join(&SEP.to_string()));
    env
}

/// The PATH of the user's login shell ($SHELL -lc), asked once (3 s at most, empty if it fails); macOS and Linux only.
/// Warmed at start (lib.rs) so that no caller waits for it.
pub fn login_path() -> &'static Vec<String> {
    static P: OnceLock<Vec<String>> = OnceLock::new();
    P.get_or_init(|| {
        if !cfg!(any(target_os = "macos", target_os = "linux")) {
            return vec![];
        }
        let shell = std::env::var("SHELL").ok().filter(|s| s.starts_with('/')).unwrap_or_else(|| if cfg!(target_os = "macos") { "/bin/zsh".into() } else { "/bin/sh".into() });
        let out = run_with_timeout(std::process::Command::new(&shell).args(["-lc", &format!("printf '\\n%s' {MARK}\"$PATH\"")]), std::time::Duration::from_secs(3));
        let path = out.as_deref().map(path_after_mark).unwrap_or_default();
        log::info!("[ai] login shell PATH: {} folders", path.len());
        path
    })
}
/// Marks where the PATH starts in the shell's output (a profile may print things of its own before it).
const MARK: &str = "__DW_PATH__";
fn path_after_mark(out: &str) -> Vec<String> {
    let Some(i) = out.rfind(MARK) else { return vec![] };
    out[i + MARK.len()..].trim_end_matches(['\n', '\r']).split(':').filter(|d| d.starts_with('/')).map(String::from).collect()
}
fn run_with_timeout(c: &mut std::process::Command, limit: std::time::Duration) -> Option<String> {
    use std::io::Read;
    let mut child = c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().ok()?;
    let t = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if t.elapsed() < limit => std::thread::sleep(std::time::Duration::from_millis(20)),
            _ => {
                // a profile that waits for input or hangs on the network
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let mut out = String::new();
    child.stdout.take()?.read_to_string(&mut out).ok()?;
    Some(out)
}

/// The Node version managers' folders that exist: nvm's versions (newest first), Volta, fnm's default, npm's own
/// global prefix, Bun.
fn node_manager_bins(h: &Path) -> Vec<String> {
    let nvm = std::env::var_os("NVM_DIR").map(PathBuf::from).unwrap_or_else(|| h.join(".nvm"));
    let mut v = nvm_bins(&nvm.join("versions/node"));
    for d in [h.join(".volta/bin"), h.join(".local/share/fnm/aliases/default/bin"), h.join("Library/Application Support/fnm/aliases/default/bin"),
              h.join(".fnm/aliases/default/bin"), h.join(".npm-global/bin"), h.join(".bun/bin")] {
        if d.is_dir() {
            v.push(d.to_string_lossy().into());
        }
    }
    v
}
/// <nvm>/versions/node/v*/bin, the newest version first.
fn nvm_bins(root: &Path) -> Vec<String> {
    let version = |n: &str| -> Vec<u64> { n.trim_start_matches('v').split('.').map(|x| x.parse().unwrap_or(0)).collect() };
    let mut found: Vec<(Vec<u64>, PathBuf)> = std::fs::read_dir(root).into_iter().flatten().flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let bin = e.path().join("bin");
            (name.starts_with('v') && bin.is_dir()).then(|| (version(&name), bin))
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found.into_iter().map(|(_, p)| p.to_string_lossy().into()).collect()
}

fn executable(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(p).map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        p.is_file()
    }
}

/// The `claude` program, searched where its installers put it; None if none.
pub fn binary() -> Option<PathBuf> {
    if cfg!(any(target_os = "ios", target_os = "android")) {
        return None;
    }
    let h = home();
    for p in [h.join(".local/bin/claude"), h.join(".claude/local/claude"), PathBuf::from("/opt/homebrew/bin/claude"), PathBuf::from("/usr/local/bin/claude")] {
        if executable(&p) {
            return Some(p);
        }
    }
    let path = environment().remove("PATH").unwrap_or_default();
    for d in path.split(SEP) {
        for name in if cfg!(windows) { vec!["claude.exe", "claude.cmd"] } else { vec!["claude"] } {
            let p = Path::new(d).join(name);
            if executable(&p) {
                return Some(p);
            }
        }
    }
    None
}

// ------------------------------------------------------------------------------------------------ optional options
// Options of `claude -p` that an older Claude Code may not know (a 2026-11 report: one stopped with "error: unknown option
// '--permission-prompts'"). None of them keeps Claude's own tools off (--tools "", --setting-sources "", --strict-mcp-config
// and --permission-mode dontAsk do, and stay required): when `claude` refuses one, it is dropped for the rest of the
// session and the question is asked again.
fn optional(o: &str) -> Option<usize> {
    match o {
        "--permission-prompts" | "--system-prompt-snapshot" | "--effort" => Some(1),
        "--disable-slash-commands" => Some(0),
        _ => None,
    }
}
fn unsupported() -> &'static Mutex<HashSet<String>> {
    static U: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    U.get_or_init(Default::default)
}
/// "--tools" from "error: unknown option '--tools'", empty if none.
pub fn unknown_option(err: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"unknown option '(--[A-Za-z0-9-]+)'").unwrap()).captures(err).map(|c| c[1].to_string()).unwrap_or_default()
}
/// True when the error names an optional option not dropped yet.
pub fn mark_unsupported(err: &str) -> bool {
    let o = unknown_option(err);
    if o.is_empty() || optional(&o).is_none() {
        return false;
    }
    unsupported().lock().insert(o)
}
/// The arguments minus the options found unsupported (and their values).
pub fn without_unsupported(args: &[String]) -> Vec<String> {
    let u = unsupported().lock();
    let mut out = vec![];
    let mut i = 0;
    while i < args.len() {
        if u.contains(&args[i]) {
            i += 1 + optional(&args[i]).unwrap_or(0);
            continue;
        }
        out.push(args[i].clone());
        i += 1;
    }
    out
}

// ------------------------------------------------------------------------------------------------ settings
pub const MODELS: [&str; 5] = ["", "opus", "sonnet", "fable", "haiku"];
pub const EFFORTS: [&str; 6] = ["", "low", "medium", "high", "xhigh", "max"];
pub fn model() -> String {
    let m = settings::string("ai.claude.model", "");
    if MODELS.contains(&m.as_str()) { m } else { String::new() }
}
pub fn effort() -> String {
    let e = settings::string("ai.claude.effort", "");
    if EFFORTS.contains(&e.as_str()) { e } else { String::new() }
}
pub fn set_model(alias: &str) {
    settings::set_value("ai.claude.model", Value::String(alias.into()));
}
pub fn set_effort(level: &str) {
    settings::set_value("ai.claude.effort", Value::String(level.into()));
}

// ------------------------------------------------------------------------------------------------ probe
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// a check has finished at least once
    pub probed: bool,
    pub checking: bool,
    /// empty: not found
    pub path: String,
    /// "2.1.325"
    pub version: String,
    pub logged_in: bool,
    /// "claude.ai", "api key", … (never the account's e-mail)
    pub auth_method: String,
    pub error: String,
}

fn status_cell() -> &'static Mutex<(Status, u64)> {
    static S: OnceLock<Mutex<(Status, u64)>> = OnceLock::new();
    S.get_or_init(Default::default)
}
pub fn status() -> Status {
    status_cell().lock().0.clone()
}

async fn run_one(bin: &Path, args: &[&str]) -> Option<(i32, Vec<u8>)> {
    let mut c = tokio::process::Command::new(bin);
    c.args(args).env_clear().envs(environment()).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    c.creation_flags(crate::engine::CREATE_NO_WINDOW); // no console window for each check (the Qt app's QProcess)
    let child = c.spawn().ok()?;
    let pid = child.id();
    match tokio::time::timeout(std::time::Duration::from_secs(15), child.wait_with_output()).await {
        Ok(Ok(o)) => Some((o.status.code().unwrap_or(-1), o.stdout)),
        _ => {
            // timed out: its whole tree ended (Windows: an npm claude.cmd's node.exe outlived the cmd.exe kill_on_drop ends)
            if let Some(p) = pid.filter(|_| cfg!(windows)) {
                dw_core::procs::kill_tree(p);
            }
            Some((-1, vec![]))
        }
    }
}

/// Runs `claude --version` and `claude auth status` (a few hundred ms); "ai" {kind: "claude"} when done.
pub async fn refresh() {
    let run = {
        let mut s = status_cell().lock();
        s.1 += 1;
        s.0.checking = true;
        s.0.path = binary().map(|p| p.to_string_lossy().into()).unwrap_or_default();
        s.1
    };
    dw_core::events::emit("ai", json!({ "kind": "claude" }));
    let Some(bin) = binary() else {
        status_cell().lock().0 = Status { probed: true, ..Default::default() };
        dw_core::events::emit("ai", json!({ "kind": "claude" }));
        return;
    };
    let v = run_one(&bin, &["--version"]).await;
    if status_cell().lock().1 != run {
        return;
    }
    match v {
        Some((0, out)) => {
            let ver = String::from_utf8_lossy(&out).trim().split(' ').next().unwrap_or("").to_string();
            let auth = run_one(&bin, &["auth", "status"]).await.map(|x| x.1).unwrap_or_default();
            let j: Value = serde_json::from_slice(&auth).unwrap_or(Value::Null);
            let mut s = status_cell().lock();
            if s.1 != run {
                return;
            }
            s.0.version = ver;
            s.0.logged_in = j["loggedIn"].as_bool().unwrap_or(false);
            s.0.auth_method = j["authMethod"].as_str().unwrap_or("").into();
            s.0.error.clear();
            s.0.probed = true;
            s.0.checking = false;
        }
        _ => {
            let mut s = status_cell().lock();
            s.0.probed = true;
            s.0.checking = false;
            s.0.error = "claude --version failed".into();
        }
    }
    dw_core::events::emit("ai", json!({ "kind": "claude" }));
}

// ------------------------------------------------------------------------------------------------ transcripts
// Claude Code keeps its own transcript of every session under <config>/projects/<slug>/<session-id>.jsonl, where
// <config> is $CLAUDE_CONFIG_DIR or ~/.claude and <slug> is the working directory with every character that is not an
// ASCII letter or digit turned into "-" (slugs over 200 characters get a hash that cannot be rebuilt).
fn slug(path: &str) -> String {
    path.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}
/// The "cwd" a transcript records (its first lines may be summaries without one).
fn recorded_cwd(file: &Path) -> String {
    use std::io::BufRead;
    let Ok(f) = std::fs::File::open(file) else { return String::new() };
    for line in std::io::BufReader::new(f).lines().take(50).map_while(Result::ok) {
        if line.len() > 4 << 20 {
            continue;
        }
        if let Ok(o) = serde_json::from_str::<Value>(&line) {
            if let Some(c) = o.get("cwd") {
                return c.as_str().unwrap_or("").to_string();
            }
        }
    }
    String::new()
}
fn clean(p: &Path) -> String {
    let s = p.to_string_lossy().to_string();
    if s.len() > 1 { s.trim_end_matches('/').to_string() } else { s }
}
fn is_link(p: &Path) -> bool {
    std::fs::symlink_metadata(p).map(|m| m.file_type().is_symlink()).unwrap_or(false)
}

/// CLEAR of an environment: removes the transcripts Claude Code wrote for that environment's folder, and nothing else.
/// Only the one folder named after the environment's own path, directly under <config>/projects; only the *.jsonl files
/// in it whose recorded "cwd" is that environment folder (and their <session-id>/ side folder); the folder itself when it
/// is then empty. Symbolic links are never followed nor removed. Returns the number of transcripts removed.
pub fn clear_transcripts(env_folder: &Path, config_dir: Option<&Path>) -> usize {
    let config = config_dir.map(Path::to_path_buf).or_else(|| std::env::var_os("CLAUDE_CONFIG_DIR").filter(|v| !v.is_empty()).map(PathBuf::from)).unwrap_or_else(|| home().join(".claude"));
    let projects_p = config.join("projects");
    if !projects_p.is_dir() || is_link(&projects_p) {
        return 0;
    }
    let Ok(projects) = projects_p.canonicalize() else { return 0 };
    // the paths Claude Code may have recorded for the folder: as given and with links resolved (/tmp → /private/tmp)
    let mut cwds: Vec<String> = vec![];
    let abs = if env_folder.is_absolute() { env_folder.to_path_buf() } else { std::env::current_dir().unwrap_or_default().join(env_folder) };
    for p in [Some(abs.clone()), env_folder.canonicalize().ok()].into_iter().flatten() {
        let c = clean(&p);
        if !c.is_empty() && !cwds.contains(&c) {
            cwds.push(c);
        }
    }
    let mut removed = 0;
    let mut done: Vec<String> = vec![];
    for cwd in &cwds {
        let name = slug(cwd);
        if name.len() > 200 || name.chars().all(|c| c == '-') || done.contains(&name) {
            continue;
        }
        done.push(name.clone());
        let dir = projects.join(&name);
        if !dir.is_dir() || is_link(&dir) {
            continue;
        }
        if dir.canonicalize().ok().and_then(|c| c.parent().map(Path::to_path_buf)) != Some(projects.clone()) {
            continue; // directly under projects/, nowhere else
        }
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if is_link(&p) || !p.is_file() || p.extension().map(|x| x != "jsonl").unwrap_or(true) {
                continue;
            }
            let rec = recorded_cwd(&p);
            if !cwds.contains(&clean(Path::new(&rec))) || rec.is_empty() {
                continue;
            }
            if std::fs::remove_file(&p).is_err() {
                continue;
            }
            removed += 1;
            // the session's side folder (tool results, sub-agents), named after its id
            let id = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let side = dir.join(&id);
            if uuid::Uuid::parse_str(&id).is_ok() && side.is_dir() && !is_link(&side) {
                let _ = std::fs::remove_dir_all(&side);
            }
        }
        if std::fs::read_dir(&dir).map(|mut r| r.next().is_none()).unwrap_or(false) {
            let _ = std::fs::remove_dir(&dir);
        }
    }
    removed
}

// ------------------------------------------------------------------------------------------------ Claude Desktop files
// Where Claude Desktop keeps the "mcpServers" Deepwater adds itself to (Deepwater in Claude, Claude Desktop ADD). On
// Windows the packaged app has had two homes for its claude_desktop_config.json (%LOCALAPPDATA%\Packages\Claude_*\
// LocalCache\Roaming\Claude and %LOCALAPPDATA%\Claude-Data\claude_*): the entry goes in every one that exists.
pub mod desktop {
    use super::*;

    /// The configuration files to read and write, most likely first (Windows layout, testable on made-up folders).
    pub fn config_files_windows(local_app_data: &Path, app_data: &Path) -> Vec<PathBuf> {
        let name = "claude_desktop_config.json";
        let mut out = vec![];
        let sorted = |dir: &Path, prefix: &str| -> Vec<PathBuf> {
            let mut v: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten()
                .filter(|e| e.path().is_dir() && e.file_name().to_string_lossy().starts_with(prefix)).map(|e| e.path()).collect();
            v.sort();
            v
        };
        // the newer versions: only where the file exists (it holds the preferences: never created from nothing)
        for d in sorted(&local_app_data.join("Claude-Data"), "claude_") {
            if d.join(name).exists() {
                out.push(d.join(name));
            }
        }
        // the packaged app's private %APPDATA%\Claude
        let pk = sorted(&local_app_data.join("Packages"), "Claude_");
        for d in &pk {
            out.push(d.join("LocalCache/Roaming/Claude").join(name));
        }
        // not packaged: the usual %APPDATA%\Claude, when the folder is there
        if pk.is_empty() && app_data.join("Claude").exists() {
            out.push(app_data.join("Claude").join(name));
        }
        out
    }

    /// Claude Desktop's config files on this system; empty when it is not installed.
    pub fn config_files() -> Vec<PathBuf> {
        if cfg!(windows) {
            return config_files_windows(Path::new(&std::env::var("LOCALAPPDATA").unwrap_or_default()), Path::new(&std::env::var("APPDATA").unwrap_or_default()));
        }
        if cfg!(target_os = "macos") {
            let dir = home().join("Library/Application Support/Claude");
            if !dir.exists() && !Path::new("/Applications/Claude.app").exists() {
                return vec![];
            }
            return vec![dir.join("claude_desktop_config.json")];
        }
        let dir = home().join(".config/Claude");
        if !dir.exists() {
            return vec![];
        }
        vec![dir.join("claude_desktop_config.json")]
    }

    pub fn has_entry(path: &Path, server: &str) -> bool {
        std::fs::read(path).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).map(|v| v["mcpServers"].get(server).is_some()).unwrap_or(false)
    }

    /// A file's JSON object (empty when it does not exist yet), or the reason it cannot be changed. A file that cannot be
    /// read is never overwritten: the user's other servers and settings are in it.
    fn load(path: &Path, not_json: &str) -> Result<Map<String, Value>, String> {
        if !path.exists() {
            return Ok(Map::new());
        }
        let b = std::fs::read(path).map_err(|e| e.to_string())?;
        match serde_json::from_slice::<Value>(&b) {
            Ok(Value::Object(o)) => Ok(o),
            _ => Err(dw_core::i18n::fill(not_json, &[&path.to_string_lossy()])),
        }
    }

    /// Adds (on) or removes the `server` entry in every file of `paths`; everything else in them stays as it is. All the
    /// files are read first: if one cannot be, none is written. The first change to a file copies it to
    /// <file>.deepwater-backup. `not_json` is the sentence for an unreadable file, with %1 for its path.
    pub fn set_entry(paths: &[PathBuf], server: &str, entry: &Value, on: bool, not_json: &str) -> Result<(), String> {
        let mut configs = vec![];
        for p in paths {
            configs.push(load(p, not_json)?);
        }
        for (p, mut cfg) in paths.iter().zip(configs) {
            if !on && !cfg.contains_key("mcpServers") {
                continue; // nothing to take out of a file that never had the list
            }
            let mut servers = cfg.get("mcpServers").and_then(|v| v.as_object()).cloned().unwrap_or_default();
            if on { servers.insert(server.into(), entry.clone()); } else { servers.remove(server); }
            cfg.insert("mcpServers".into(), Value::Object(servers));
            let mut backup = p.clone().into_os_string();
            backup.push(".deepwater-backup");
            let backup = PathBuf::from(backup);
            if p.exists() && !backup.exists() {
                let _ = std::fs::copy(p, &backup);
            }
            let bytes = serde_json::to_vec_pretty(&Value::Object(cfg)).map_err(|e| e.to_string())?;
            dw_core::paths::write_atomic(p, &bytes).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_path_read_after_the_mark() {
        assert_eq!(path_after_mark("Welcome!\n__DW_PATH__/a/bin:/usr/bin:relative\n"), vec!["/a/bin", "/usr/bin"]);
        assert!(path_after_mark("no mark").is_empty());
    }
    #[test]
    fn nvm_versions_newest_first() {
        let root = std::env::temp_dir().join(format!("dw-nvm-{}", std::process::id()));
        for v in ["v9.11.2", "v22.11.0", "v18.20.4", "system"] {
            std::fs::create_dir_all(root.join(v).join("bin")).unwrap();
        }
        let got: Vec<String> = nvm_bins(&root).into_iter().map(|p| Path::new(&p).parent().unwrap().file_name().unwrap().to_string_lossy().into()).collect();
        assert_eq!(got, vec!["v22.11.0", "v18.20.4", "v9.11.2"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("dw-ai-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn options() {
        assert_eq!(unknown_option("error: unknown option '--permission-prompts'"), "--permission-prompts");
        assert!(!mark_unsupported("error: unknown option '--tools'"), "a required option is never dropped");
        assert!(mark_unsupported("error: unknown option '--system-prompt-snapshot'"));
        assert!(!mark_unsupported("error: unknown option '--system-prompt-snapshot'"), "once");
        let a: Vec<String> = ["-p", "--system-prompt-snapshot", "off", "--tools", ""].iter().map(|s| s.to_string()).collect();
        assert_eq!(without_unsupported(&a), vec!["-p", "--tools", ""]);
    }

    #[test]
    fn transcripts_only_the_environment_s() {
        let root = tmp("tr");
        let env = root.join("env-1");
        std::fs::create_dir_all(&env).unwrap();
        let other = root.join("env-2");
        std::fs::create_dir_all(&other).unwrap();
        let cfg = root.join("cfg");
        let envc = env.canonicalize().unwrap();
        let dir = cfg.join("projects").join(slug(&clean(&envc)));
        std::fs::create_dir_all(&dir).unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        std::fs::write(dir.join(format!("{id}.jsonl")), format!("{{\"type\":\"summary\"}}\n{{\"cwd\":{}}}\n", serde_json::to_string(&envc.to_string_lossy()).unwrap())).unwrap();
        std::fs::create_dir_all(dir.join(&id)).unwrap();
        // a transcript of another folder that landed in the same slug folder: kept
        std::fs::write(dir.join("other.jsonl"), format!("{{\"cwd\":{}}}\n", serde_json::to_string(&other.to_string_lossy()).unwrap())).unwrap();
        assert_eq!(clear_transcripts(&env, Some(&cfg)), 1);
        assert!(!dir.join(format!("{id}.jsonl")).exists());
        assert!(!dir.join(&id).exists());
        assert!(dir.join("other.jsonl").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn desktop_entries() {
        let root = tmp("cd");
        let local = root.join("Local");
        let roaming = root.join("Roaming");
        std::fs::create_dir_all(local.join("Packages/Claude_abc")).unwrap();
        std::fs::create_dir_all(local.join("Claude-Data/claude_1")).unwrap();
        std::fs::write(local.join("Claude-Data/claude_1/claude_desktop_config.json"), r#"{"mcpServers":{"other":{"command":"x"}},"prefs":1}"#).unwrap();
        let files = desktop::config_files_windows(&local, &roaming);
        assert_eq!(files.len(), 2);
        let entry = json!({ "command": "Deepwater.exe", "args": ["--mcp-stdio"] });
        desktop::set_entry(&files, "deepwater", &entry, true, "%1 is not valid JSON").unwrap();
        for f in &files {
            assert!(desktop::has_entry(f, "deepwater"));
        }
        let kept: Value = serde_json::from_slice(&std::fs::read(&files[0]).unwrap()).unwrap();
        assert_eq!(kept["prefs"], 1);
        assert!(kept["mcpServers"]["other"].is_object());
        assert!(PathBuf::from(format!("{}.deepwater-backup", files[0].display())).exists());
        // an unreadable file: nothing written anywhere
        std::fs::write(&files[1], "{oops").unwrap();
        assert!(desktop::set_entry(&files, "deepwater", &entry, false, "%1 is not valid JSON").is_err());
        assert!(desktop::has_entry(&files[0], "deepwater"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
