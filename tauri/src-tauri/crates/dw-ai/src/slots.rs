//! AI › Agents: four isolated environments ("cubes"), each holding at most one local model or one integration (repo
//! "integration", file "claude-code": see claudecode.rs). The Qt app's ai::Slots.
//!
//! An environment owns its folder <data>/ai/env-<n>/ (environment.json, conversation.json, tool-journal.jsonl,
//! mcp.json, claude-session.json, evaluations/…) and shares nothing with the others; the model file stays where the
//! model hub put it and is only referenced. Settings (the Qt app's keys, so a user's cubes carry over):
//!   ai.slots   list of 4 "owner/repo/file" or ""
//!   ai.skills  list of 4 comma-separated skill ids (a new environment grants nothing)
//!   ai.asof    list of 4 Unix seconds or "" (evaluation mode: the moment the tools answer as of)
//!   ai.blind   list of 4 seeds or "" (blind trials, with evaluation mode)
//! Skills belong to the environment, not to the model: a model moved to another cube gets that cube's skills.
use crate::claudecode;
use chrono::{DateTime, Utc};
use dw_core::settings;
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::OnceLock;

pub const COUNT: usize = 4;

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Slot {
    pub index: usize,
    pub repo: String,
    pub file: String,
    #[serde(skip)]
    pub loaded_at: Option<DateTime<Utc>>,
}

impl Slot {
    pub fn is_empty(&self) -> bool {
        self.file.is_empty()
    }
    pub fn is_integration(&self) -> bool {
        self.repo == claudecode::REPO
    }
    /// "Qwen3-4B-Q4_K_M", "Claude Code".
    pub fn display_name(&self) -> String {
        display_name(&self.repo, &self.file)
    }
    pub fn key(&self) -> String {
        if self.is_empty() { String::new() } else { format!("{}/{}", self.repo, self.file) }
    }
}

/// QFileInfo(file).completeBaseName(): the file's name without its last extension.
pub fn display_name(repo: &str, file: &str) -> String {
    if claudecode::is_key(repo, file) {
        return "Claude Code".into();
    }
    let name = file.rsplit('/').next().unwrap_or(file);
    match name.rfind('.') {
        Some(i) if i > 0 => name[..i].to_string(),
        _ => name.to_string(),
    }
}

struct State {
    slots: Vec<Slot>,
    skills: Vec<Vec<String>>,
    as_of: Vec<i64>,
    blind: Vec<u32>,
}

fn st() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(|| {
        let mut s = State {
            slots: (0..COUNT).map(|i| Slot { index: i, ..Default::default() }).collect(),
            skills: vec![vec![]; COUNT],
            as_of: vec![0; COUNT],
            blind: vec![0; COUNT],
        };
        for (i, v) in list("ai.blind").into_iter().enumerate().take(COUNT) {
            s.blind[i] = v.trim().parse().unwrap_or(0);
        }
        for (i, v) in list("ai.asof").into_iter().enumerate().take(COUNT) {
            s.as_of[i] = v.trim().parse::<i64>().unwrap_or(0).max(0);
        }
        for (i, v) in list("ai.skills").into_iter().enumerate().take(COUNT) {
            s.skills[i] = v.split(',').map(str::trim).filter(|x| !x.is_empty()).map(String::from).collect();
        }
        let saved = list("ai.slots");
        for i in 0..COUNT {
            let k = saved.get(i).cloned().unwrap_or_default();
            if k == format!("{}/{}", claudecode::REPO, claudecode::FILE) {
                s.slots[i].repo = claudecode::REPO.into();
                s.slots[i].file = claudecode::FILE.into();
                continue;
            }
            // "owner/repo/file…"
            let Some(first) = k.find('/') else { continue };
            let Some(second) = k[first + 1..].find('/').map(|x| x + first + 1) else { continue };
            let (repo, file) = (&k[..second], &k[second + 1..]);
            if crate::modelhub::is_installed(repo, file) {
                s.slots[i].repo = repo.into();
                s.slots[i].file = file.into();
            }
        }
        Mutex::new(s)
    })
}

/// A QStringList setting (an empty QStringList item can come back as null).
fn list(key: &str) -> Vec<String> {
    match settings::value(key) {
        Some(Value::Array(a)) => a.into_iter().map(|v| match v {
            Value::String(s) => s,
            Value::Null => String::new(),
            other => other.to_string(),
        }).collect(),
        Some(Value::String(s)) => vec![s],
        _ => vec![],
    }
}

fn notify(kind: &str, env: usize) {
    dw_core::events::emit("ai", json!({ "kind": kind, "env": env }));
}

pub fn slot(i: usize) -> Slot {
    st().lock().slots.get(i).cloned().unwrap_or_default()
}
pub fn all() -> Vec<Slot> {
    st().lock().slots.clone()
}

/// <data>/ai/env-<n>/, created on demand.
pub fn folder(i: usize) -> PathBuf {
    dw_core::paths::data(&format!("ai/env-{}", i + 1))
}

fn save_slots(s: &State) {
    settings::set_value("ai.slots", Value::Array(s.slots.iter().map(|x| Value::String(x.key())).collect()));
}

pub fn load(i: usize, repo: &str, file: &str) {
    if i >= COUNT {
        return;
    }
    {
        let mut s = st().lock();
        if s.slots[i].repo == repo && s.slots[i].file == file {
            return;
        }
        let at = Utc::now();
        s.slots[i].repo = repo.into();
        s.slots[i].file = file.into();
        s.slots[i].loaded_at = Some(at);
        // the environment's own record of what it holds (its folder is private to it)
        let rec = json!({ "environment": i + 1, "repo": repo, "file": file, "loadedAt": at.format("%Y-%m-%dT%H:%M:%SZ").to_string() });
        let _ = dw_core::paths::write_atomic(&folder(i).join("environment.json"), serde_json::to_string_pretty(&rec).unwrap_or_default().as_bytes());
        save_slots(&s);
    }
    notify("slots", i);
    crate::engine::slot_changed(i);
}

pub fn eject(i: usize) {
    if i >= COUNT {
        return;
    }
    {
        let mut s = st().lock();
        if s.slots[i].is_empty() {
            return;
        }
        s.slots[i].repo.clear();
        s.slots[i].file.clear();
        s.slots[i].loaded_at = None;
        let _ = std::fs::remove_file(folder(i).join("environment.json"));
        save_slots(&s);
    }
    notify("slots", i);
    crate::engine::slot_changed(i);
}

pub fn skills(i: usize) -> Vec<String> {
    st().lock().skills.get(i).cloned().unwrap_or_default()
}
pub fn has_skill(i: usize, id: &str) -> bool {
    skills(i).iter().any(|s| s == id)
}
pub fn set_skill(i: usize, id: &str, on: bool) {
    if i >= COUNT {
        return;
    }
    {
        let mut s = st().lock();
        let has = s.skills[i].iter().any(|x| x == id);
        if has == on {
            return;
        }
        if on { s.skills[i].push(id.into()) } else { s.skills[i].retain(|x| x != id) }
        settings::set_value("ai.skills", Value::Array(s.skills.iter().map(|k| Value::String(k.join(","))).collect()));
    }
    notify("skills", i);
}

/// Evaluation mode: the past moment (Unix s, UTC) the environment's tools answer as of; 0 = off, the present.
pub fn as_of(i: usize) -> i64 {
    st().lock().as_of.get(i).copied().unwrap_or(0)
}
pub fn set_as_of(i: usize, secs: i64) {
    if i >= COUNT {
        return;
    }
    let secs = secs.max(0);
    {
        let mut s = st().lock();
        if s.as_of[i] == secs {
            return;
        }
        s.as_of[i] = secs;
        settings::set_value("ai.asof", Value::Array(s.as_of.iter().map(|v| Value::String(if *v > 0 { v.to_string() } else { String::new() })).collect()));
    }
    notify("asof", i);
    crate::engine::clock_changed(i);
}

/// Blind trials (blind.rs): with evaluation mode, the tools' dates, the market's name and its price level are masked;
/// seed: the secret shift and factor (0 = off).
pub fn blind_seed(i: usize) -> u32 {
    st().lock().blind.get(i).copied().unwrap_or(0)
}
pub fn set_blind(i: usize, seed: u32) {
    if i >= COUNT {
        return;
    }
    {
        let mut s = st().lock();
        if s.blind[i] == seed {
            return;
        }
        s.blind[i] = seed;
        settings::set_value("ai.blind", Value::Array(s.blind.iter().map(|v| Value::String(if *v != 0 { v.to_string() } else { String::new() })).collect()));
    }
    notify("asof", i);
    // what the model sees changes as with the clock: a fresh context (engine syncClock)
    crate::engine::clock_changed(i);
}

/// Physical memory in bytes (0 = unknown).
pub fn memory_total() -> u64 {
    #[cfg(target_os = "macos")]
    unsafe {
        let mut mem: u64 = 0;
        let mut len = std::mem::size_of::<u64>();
        let name = std::ffi::CString::new("hw.memsize").unwrap();
        if libc::sysctlbyname(name.as_ptr(), &mut mem as *mut u64 as *mut libc::c_void, &mut len, std::ptr::null_mut(), 0) == 0 {
            return mem;
        }
    }
    #[cfg(target_os = "linux")]
    unsafe {
        let pages = libc::sysconf(libc::_SC_PHYS_PAGES);
        let size = libc::sysconf(libc::_SC_PAGESIZE);
        if pages > 0 && size > 0 {
            return pages as u64 * size as u64;
        }
    }
    // Windows: GlobalMemoryStatusEx (the Qt app's Slots.cpp, its 2.5.0 fix for the Agents page's RAM gauge)
    #[cfg(windows)]
    {
        #[repr(C)]
        struct MemoryStatusEx {
            length: u32,
            memory_load: u32,
            total_phys: u64,
            avail_phys: u64,
            total_page_file: u64,
            avail_page_file: u64,
            total_virtual: u64,
            avail_virtual: u64,
            avail_extended_virtual: u64,
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GlobalMemoryStatusEx(buffer: *mut MemoryStatusEx) -> i32;
        }
        // SAFETY: a zeroed MEMORYSTATUSEX with its dwLength set, as the call requires.
        unsafe {
            let mut m: MemoryStatusEx = std::mem::zeroed();
            m.length = std::mem::size_of::<MemoryStatusEx>() as u32;
            if GlobalMemoryStatusEx(&mut m) != 0 {
                return m.total_phys;
            }
        }
    }
    0
}

/// Sum of the loaded models' file sizes (rough memory need).
pub fn memory_loaded() -> u64 {
    let inst = crate::modelhub::installed();
    all().iter().filter(|s| !s.is_empty()).map(|s| inst.iter().find(|m| m.repo == s.repo && m.file == s.file).map(|m| m.size).unwrap_or(0)).sum()
}

/// A model deleted in AI › LLM leaves its cube (EJECT stops the process that held it).
pub fn installed_changed() {
    for s in all() {
        if !s.is_empty() && !claudecode::is_key(&s.repo, &s.file) && !crate::modelhub::is_installed(&s.repo, &s.file) {
            eject(s.index);
        }
    }
}

/// Test hooks (the Qt app's AgentsPage::applyHookSlots, run at start): DW_AI_BLIND="0:12345", DW_AI_ASOF="0:2026-11-10 00:00;1:",
/// DW_AI_SKILLS="2:read_data;3:", DW_AI_SLOTS="0:owner/repo/file;1:integration/claude-code".
pub fn apply_hooks() {
    let env = |k: &str| std::env::var(k).unwrap_or_default();
    for part in env("DW_AI_BLIND").split(';').filter(|p| !p.is_empty()) {
        if let Some((i, s)) = part.split_once(':') {
            if let Ok(i) = i.parse::<usize>() {
                set_blind(i, s.trim().parse().unwrap_or(0));
            }
        }
    }
    for part in env("DW_AI_ASOF").split(';').filter(|p| !p.is_empty()) {
        if let Some((i, t)) = part.split_once(':') {
            if let Ok(i) = i.parse::<usize>() {
                let secs = chrono::NaiveDateTime::parse_from_str(t.trim(), "%Y-%m-%d %H:%M").map(|d| d.and_utc().timestamp()).unwrap_or(0);
                set_as_of(i, secs);
            }
        }
    }
    for part in env("DW_AI_SKILLS").split(';').filter(|p| !p.is_empty()) {
        if let Some((i, want)) = part.split_once(':') {
            if let Ok(i) = i.parse::<usize>() {
                let want: Vec<&str> = want.split(',').filter(|x| !x.is_empty()).collect();
                for sk in crate::skills::skills() {
                    set_skill(i, &sk.id, want.contains(&sk.id.as_str()));
                }
            }
        }
    }
    for part in env("DW_AI_SLOTS").split(';').filter(|p| !p.is_empty()) {
        let Some((i, key)) = part.split_once(':') else { continue };
        let Ok(i) = i.parse::<usize>() else { continue };
        if key == format!("{}/{}", claudecode::REPO, claudecode::FILE) {
            load(i, claudecode::REPO, claudecode::FILE);
            continue;
        }
        if let Some(first) = key.find('/') {
            if let Some(second) = key[first + 1..].find('/').map(|x| x + first + 1) {
                load(i, &key[..second], &key[second + 1..]);
            }
        }
    }
}
