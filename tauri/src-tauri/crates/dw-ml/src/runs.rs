//! AI › ML trainings (port of src/ml/Runs). A run = a folder <data>/ml/runs/<id>/ holding run.json (name, state, data
//! set), log.txt and stderr.txt, written by the app only, and work/: what was asked (job.json) and the outcome
//! (result.json, predictions.csv, model.joblib...), the one folder the trainer can write. The data set it learns from is
//! one of the app's own (<data>/ml/datasets): the sandbox lets the trainer read that one file, read-only; any other file
//! is copied to work/data.csv. Runs made before 2026-11-19 have everything in the run folder itself (work == dir). One
//! training at a time. A training an AI started (by not empty) is stopped after AI_RUN_LIMIT_MS. Files of work/ are read
//! through run_file(): never through a symbolic link (the trainer could have planted one).
//!
//! The trainer (public/ml/train.py, written to <data>/ml/train.py) runs with the environment's Python inside
//! sandbox-exec: deny by default; it may read the Python installation, the environment, OpenMP and the script, and read
//! and write its own run folder; nothing else: no network, no preferences (API keys), no other file, no other process.
//! Elsewhere than macOS a training is refused (no such sandbox yet), as in the Qt app.
use crate::environment as env;
use chrono::{Local, NaiveDateTime, TimeZone};
use dw_core::i18n::{tr, trf};
use dw_core::{events, paths};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, OnceLock};
use tokio::io::AsyncReadExt;
use tokio::sync::Notify;

pub const AI_RUN_LIMIT_MS: u64 = 30 * 60 * 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RunState {
    Running,
    Done,
    Failed,
    Stopped,
}
fn state_key(s: RunState) -> &'static str {
    match s {
        RunState::Running => "running",
        RunState::Done => "done",
        RunState::Failed => "failed",
        RunState::Stopped => "stopped",
    }
}
fn state_of(k: &str) -> RunState {
    match k {
        "done" => RunState::Done,
        "stopped" => RunState::Stopped,
        "running" => RunState::Running,
        _ => RunState::Failed,
    }
}
/// translated: RUNNING, DONE, FAILED, STOPPED
pub fn state_name(s: RunState) -> String {
    tr(
        "ai",
        match s {
            RunState::Running => "RUNNING",
            RunState::Done => "DONE",
            RunState::Failed => "FAILED",
            RunState::Stopped => "STOPPED",
        },
    )
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub id: String,
    pub dir: String,
    pub name: String,
    /// title shown ("EUR/USD · 1d")
    pub dataset: String,
    /// the trainer's folder (dir + "/work", or dir for older runs)
    pub work: String,
    /// "" (the user, from the page) or "environment 2 · Claude Code" (an AI's ML skill)
    pub by: String,
    /// the app's data set read in place (run.json "data_path"); empty when copied to work/data.csv
    pub data_path: String,
    /// local time, "yyyy-MM-ddTHH:mm:ss" (Qt::ISODate)
    pub created: String,
    #[serde(skip)]
    pub created_at: Option<NaiveDateTime>,
    pub job: Value,
    pub result: Value,
    pub state: RunState,
    pub stage: String,
    pub error: String,
    pub pct: f64,
    /// the trainer's live curve ("cv_mae", "loss", "return") and its points {x, values: {line: number or null}}
    pub curve: String,
    pub points: Vec<Value>,
    #[serde(skip)]
    pub points_read: bool,
}
impl Run {
    pub(crate) fn empty() -> Run {
        Run {
            id: String::new(),
            dir: String::new(),
            name: String::new(),
            dataset: String::new(),
            work: String::new(),
            by: String::new(),
            data_path: String::new(),
            created: String::new(),
            created_at: None,
            job: Value::Object(Map::new()),
            result: Value::Object(Map::new()),
            state: RunState::Running,
            stage: String::new(),
            error: String::new(),
            pct: 0.0,
            curve: String::new(),
            points: vec![],
            points_read: false,
        }
    }
    pub fn has_result(&self) -> bool {
        self.result.as_object().map(|o| !o.is_empty()).unwrap_or(false)
    }
    pub fn family(&self) -> String {
        self.job["family"].as_str().unwrap_or("supervised").to_string()
    }
    /// Unix s of its creation (local time)
    pub fn created_secs(&self) -> Option<i64> {
        self.created_at.and_then(|d| Local.from_local_datetime(&d).earliest()).map(|d| d.timestamp())
    }
}

struct Inner {
    loaded: bool,
    runs: Vec<Run>,
    current: String,
    /// canonical path of the set being read
    dataset: String,
    kill: Option<Arc<Notify>>,
    refs_running: bool,
    refs_added: i32,
    refs_refused: i32,
}
fn inner() -> &'static Mutex<Inner> {
    static S: OnceLock<Mutex<Inner>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(Inner { loaded: false, runs: vec![], current: String::new(), dataset: String::new(), kill: None, refs_running: false, refs_added: 0, refs_refused: 0 }))
}
fn with<R>(f: impl FnOnce(&mut Inner) -> R) -> R {
    let mut g = inner().lock();
    if !g.loaded {
        g.runs = load();
        g.loaded = true;
    }
    f(&mut g)
}

pub fn runs_dir() -> PathBuf {
    paths::data("ml/runs")
}

fn read_json(path: &Path) -> Value {
    if path.as_os_str().is_empty() {
        return Value::Object(Map::new());
    }
    std::fs::read(path).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).filter(|v| v.is_object()).unwrap_or(Value::Object(Map::new()))
}
/// QJsonDocument::toJson(): indented by four spaces
fn write_json(path: &Path, o: &Value) -> bool {
    let mut buf = Vec::new();
    let fmt = serde_json::ser::PrettyFormatter::with_indent(b"    ");
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
    if o.serialize(&mut ser).is_err() {
        return false;
    }
    buf.push(b'\n');
    paths::write_atomic(path, &buf).is_ok()
}

/// <work>/<name> of a run, or empty when that file is a symbolic link or resolves outside the work folder.
pub fn run_file(r: &Run, name: &str) -> String {
    let work = if r.work.is_empty() { &r.dir } else { &r.work };
    let path = Path::new(work).join(name);
    if paths::inside_no_link(Path::new(work), &path) {
        path.to_string_lossy().to_string()
    } else {
        String::new()
    }
}

/// Quit hook: the training running now is marked interrupted (its process is killed by dw_core::procs).
pub fn on_quit() {
    with(|g| {
        if g.kill.is_none() {
            return;
        }
        let cur = g.current.clone();
        if let Some(run) = g.runs.iter_mut().find(|x| x.id == cur) {
            run.state = RunState::Stopped;
            run.error = interrupted();
            save_meta(run);
        }
    });
}

fn interrupted() -> String {
    tr("ai", "Interrupted: Deepwater was closed during the training.")
}

fn load() -> Vec<Run> {
    let mut out = vec![];
    let dir = runs_dir();
    let mut ids: Vec<String> = std::fs::read_dir(&dir)
        .map(|it| it.flatten().filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false)).map(|e| e.file_name().to_string_lossy().to_string()).collect())
        .unwrap_or_default();
    ids.sort();
    ids.reverse(); // newest first (ids start with the date)
    for id in ids {
        let d = dir.join(&id);
        let meta = read_json(&d.join("run.json"));
        if meta.as_object().map(|o| o.is_empty()).unwrap_or(true) {
            continue;
        }
        let mut r = Run::empty();
        r.id = id.clone();
        r.dir = d.to_string_lossy().to_string();
        let wd = d.join("work");
        let wmeta = std::fs::symlink_metadata(&wd);
        r.work = if wmeta.map(|m| m.is_dir() && !m.file_type().is_symlink()).unwrap_or(false) { wd.to_string_lossy().to_string() } else { r.dir.clone() };
        r.name = meta["name"].as_str().unwrap_or("").into();
        r.dataset = meta["dataset"].as_str().unwrap_or("").into();
        r.created = meta["created"].as_str().unwrap_or("").into();
        r.created_at = parse_iso_local(&r.created);
        r.state = state_of(meta["state"].as_str().unwrap_or(""));
        r.error = meta["error"].as_str().unwrap_or("").into();
        r.by = meta["by"].as_str().unwrap_or("").into();
        r.data_path = meta["data_path"].as_str().unwrap_or("").into();
        if r.state == RunState::Running {
            // the app closed while it trained
            r.state = RunState::Stopped;
            r.error = interrupted();
            save_meta(&r);
        }
        r.job = read_json(Path::new(&run_file(&r, "job.json")));
        r.result = read_json(Path::new(&run_file(&r, "result.json")));
        r.pct = if r.state == RunState::Done { 100.0 } else { 0.0 };
        out.push(r);
    }
    out
}

fn parse_iso_local(s: &str) -> Option<NaiveDateTime> {
    let s = s.trim();
    // Qt::ISODate of a local time: "2026-11-19T14:03:12" (an offset, when written elsewhere, is dropped)
    let base: String = s.chars().take(19).collect();
    NaiveDateTime::parse_from_str(&base, "%Y-%m-%dT%H:%M:%S").ok()
}

fn save_meta(r: &Run) {
    write_json(
        &Path::new(&r.dir).join("run.json"),
        &json!({ "name": r.name, "dataset": r.dataset, "created": r.created, "state": state_key(r.state), "error": r.error, "by": r.by, "data_path": r.data_path }),
    );
}

// ------------------------------------------------------------------------------------------------ reading
/// newest first
pub fn list() -> Vec<Run> {
    with(|g| g.runs.clone())
}
pub fn find(id: &str) -> Option<Run> {
    with(|g| g.runs.iter().find(|r| r.id == id).cloned())
}
pub fn running() -> bool {
    with(|g| g.kill.is_some())
}
pub fn current() -> String {
    with(|g| if g.kill.is_some() { g.current.clone() } else { String::new() })
}
/// canonical path of the set being read by the training now
pub fn running_dataset() -> String {
    // never blocks on the lock while a data set is pruned from a training's start
    match inner().try_lock() {
        Some(g) if g.kill.is_some() => g.dataset.clone(),
        _ => String::new(),
    }
}
pub fn predictions_path(id: &str) -> String {
    find(id).map(|r| run_file(&r, "predictions.csv")).unwrap_or_default()
}

/// find(), with the curve read from log.txt for a run from an earlier session
pub fn with_points(id: &str) -> Option<Run> {
    let needs = with(|g| g.runs.iter().find(|r| r.id == id).map(|r| (!r.points_read, r.dir.clone())))?;
    if needs.0 {
        let log = Path::new(&needs.1).join("log.txt");
        paths::drop_link(&log);
        let (mut curve, mut pts) = (String::new(), vec![]);
        if std::fs::metadata(&log).map(|m| m.len() <= 64 << 20).unwrap_or(false) {
            if let Ok(text) = std::fs::read_to_string(&log) {
                for line in text.lines() {
                    if pts.len() >= 5000 {
                        break;
                    }
                    if !line.contains("\"point\"") {
                        continue;
                    }
                    let Ok(j) = serde_json::from_str::<Value>(line) else { continue };
                    if j["event"] != "point" {
                        continue;
                    }
                    curve = j["curve"].as_str().unwrap_or("").chars().take(40).collect();
                    pts.push(json!({ "x": j["x"], "values": j["values"] }));
                }
            }
        }
        with(|g| {
            if let Some(r) = g.runs.iter_mut().find(|r| r.id == id) {
                if !r.points_read {
                    r.points_read = true;
                    r.curve = curve;
                    r.points = pts;
                }
            }
        });
    }
    find(id)
}

fn emit_list() {
    events::emit("ml", json!({ "kind": "list" }));
}
fn emit_run(r: &Run) {
    events::emit("ml", json!({ "kind": "run", "runId": r.id, "state": r.state, "stage": r.stage, "pct": r.pct, "error": r.error }));
}

// ------------------------------------------------------------------------------------------------ the sandbox
fn sb_quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}
fn canon(p: &Path) -> String {
    p.canonicalize().map(|c| c.to_string_lossy().to_string()).unwrap_or_default()
}

/// The trainer's sandbox-exec profile: read the Python installation, the environment, OpenMP and the script (and the
/// data set, read only); read and write the work folder only.
pub fn sandbox_profile(run_dir: &Path, script: &Path, data: &str) -> String {
    let venv = canon(&env::venv_dir());
    let mut reads = vec![venv];
    let exe = canon(&env::python());
    if !exe.is_empty() {
        if let Some(parent) = Path::new(&exe).parent() {
            reads.push(canon(&parent.join("..")));
        }
    }
    // pyvenv.cfg's `home` is the folder of the Python the environment was made from: often a shared bin folder
    // (/opt/homebrew/bin, /usr/local/bin), whose parent is the whole Homebrew tree. The interpreter there is followed to
    // its real installation (Cellar/…, Python.framework/…) and only that is granted.
    if let Ok(cfg) = std::fs::read_to_string(env::venv_dir().join("pyvenv.cfg")) {
        for line in cfg.lines() {
            if line.starts_with("home") {
                let home = line.split_once('=').map(|x| x.1.trim()).unwrap_or("");
                for name in ["python3", "python"] {
                    let real = canon(&Path::new(home).join(name));
                    if real.is_empty() {
                        continue;
                    }
                    let root = Path::new(&real).parent().map(|p| canon(&p.join(".."))).unwrap_or_default();
                    // never a top-level tree ("/usr", "/opt/homebrew", "/usr/local"): those hold everything else installed
                    if root.matches('/').count() >= 3 {
                        reads.push(root);
                    }
                    break;
                }
            }
        }
    }
    // OpenMP for LightGBM / XGBoost (Homebrew)
    for omp in ["/opt/homebrew/opt/libomp", "/usr/local/opt/libomp"] {
        if !Path::new(omp).exists() {
            continue;
        }
        reads.push(omp.into());
        reads.push(canon(Path::new(omp)));
    }
    reads.retain(|r| !r.is_empty());
    let mut seen = std::collections::HashSet::new();
    reads.retain(|r| seen.insert(r.clone()));
    let sub: Vec<String> = reads.iter().map(|r| format!("(subpath {})", sb_quote(r))).collect();
    let sub = sub.join(" ");
    let mut p = vec![
        "(version 1)".to_string(),
        "(deny default)".into(),
        "(import \"system.sb\")".into(),
        "(allow file-read-metadata)".into(), // path resolution (realpath) walks parent folders: names and dates only
        format!("(allow process-exec {sub})"),
        format!(
            "(allow file-read* {sub} (literal {}){})",
            sb_quote(&canon(script)),
            if data.is_empty() { String::new() } else { format!(" (literal {})", sb_quote(data)) }
        ),
        format!("(allow file-read* file-write* (subpath {}))", sb_quote(&canon(run_dir))),
    ];
    p.dedup();
    p.join("\n")
}

/// <data>/ml/train.py from the app's own copy (overwritten each time: always the app's version)
fn write_script() -> Option<PathBuf> {
    let p = paths::data("ml").join("train.py");
    paths::write_atomic(&p, env::TRAIN_PY.as_bytes()).ok()?;
    Some(p)
}

fn trainer_command(work: &str, script: &Path, data: &str, threads: &str, refs: bool) -> tokio::process::Command {
    let mut args = vec!["-p".to_string(), sandbox_profile(Path::new(work), script, data), env::python().to_string_lossy().to_string(), "-I".into(),
        script.to_string_lossy().to_string(), work.to_string()];
    if !data.is_empty() {
        args.push(data.into()); // train.py reads it instead of <work>/data.csv
    }
    if refs {
        args.push("--refs".into());
    }
    let mut cmd = tokio::process::Command::new("/usr/bin/sandbox-exec");
    cmd.args(&args)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", work)
        .env("TMPDIR", work)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env("PYTHONNOUSERSITE", "1")
        .env("LANG", "en_US.UTF-8")
        .env("OMP_NUM_THREADS", threads)
        .current_dir(work)
        .stdin(Stdio::null())
        .kill_on_drop(true);
    cmd
}

fn random_hex() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    format!("{:x}", 0x1000 + (h.finish() % (0xffff - 0x1000)))
}

// ------------------------------------------------------------------------------------------------ start / stop
/// Starts training on the data set in a new run folder; returns the run id, or the reason it cannot.
pub fn start(job_in: &Value, dataset_path: &str, dataset_title: &str, name: &str, by: &str) -> Result<String, String> {
    let mut job = job_in.clone();
    if !job.is_object() {
        job = Value::Object(Map::new());
    }
    // supervised, semi-supervised, self-supervised probes: the predictions are also traded on the test rows after costs.
    // The cost a side, unless given: Binance crypto 15 bp (0.10 % taker fee + 0.05 % slippage), forex 2 bp, anything else 5
    let fam = job["family"].as_str().unwrap_or("").to_string();
    if (fam == "supervised" || fam == "semi_supervised" || fam == "self_supervised") && job.get("cost_bp").is_none() {
        let file = Path::new(dataset_path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let what = format!("{dataset_title} {file}").to_lowercase();
        let cost = if what.contains("binance") || what.contains("usdt") {
            15.0
        } else if what.contains("dukascopy") || what.contains("forex") || dataset_title.contains('/') {
            2.0
        } else {
            5.0
        };
        job["cost_bp"] = json!(cost);
    }
    if running() {
        return Err(tr("ai", "A training is already running."));
    }
    if !env::supported() {
        // the trainer runs only inside macOS's sandbox; elsewhere it would start with the user's full rights
        return Err(tr("ai", "Trainings run in a sandbox that exists only on macOS for now."));
    }
    if !env::status().ready() {
        return Err(tr("ai", "The Python environment is not installed."));
    }
    let Some(script) = write_script() else { return Err(tr("ai", "The trainer script cannot be written.")) };
    let now = Local::now().naive_local();
    let mut r = Run::empty();
    r.created_at = Some(now);
    r.created = now.format("%Y-%m-%dT%H:%M:%S").to_string();
    r.id = format!("{}-{}", now.format("%Y%m%d-%H%M%S"), random_hex());
    let dir = runs_dir().join(&r.id);
    r.dir = dir.to_string_lossy().to_string();
    r.work = dir.join("work").to_string_lossy().to_string();
    r.name = name.into();
    r.dataset = dataset_title.into();
    r.job = job.clone();
    r.by = by.into();
    r.stage = tr("ai", "starting");
    r.points_read = true; // its points arrive live
    if std::fs::create_dir_all(&r.work).is_err() {
        return Err(tr("ai", "The run folder cannot be created."));
    }
    // one of the app's data sets (a plain file in its folder, no link): read in place, read-only; anything else is copied
    let dp = Path::new(dataset_path);
    let is_plain = std::fs::symlink_metadata(dp).map(|m| m.is_file() && !m.file_type().is_symlink()).unwrap_or(false);
    let mut data = if is_plain { canon(dp) } else { String::new() };
    let data_dir = canon(&paths::data("ml/datasets"));
    if data.is_empty() || data_dir.is_empty() || Path::new(&data).parent().map(|p| p.to_string_lossy().to_string()) != Some(data_dir) {
        data.clear();
    }
    if data.is_empty() && std::fs::copy(dataset_path, Path::new(&r.work).join("data.csv")).is_err() {
        return Err(tr("ai", "The data set cannot be copied."));
    }
    r.data_path = data.clone();
    write_json(&Path::new(&r.work).join("job.json"), &job);
    save_meta(&r);
    let id = r.id.clone();
    let work = r.work.clone();
    let rdir = r.dir.clone();
    let kill = Arc::new(Notify::new());
    with(|g| {
        g.runs.insert(0, r.clone());
        g.current = id.clone();
        g.dataset = if data.is_empty() { canon(&Path::new(&work).join("data.csv")) } else { data.clone() };
        g.kill = Some(kill.clone());
    });
    emit_list();

    let mut cmd = trainer_command(&work, &script, &data, "4", false);
    let stderr = std::fs::File::create(Path::new(&rdir).join("stderr.txt")).map(Stdio::from).unwrap_or(Stdio::null());
    cmd.stdout(Stdio::piped()).stderr(stderr);
    let child = cmd.spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(_) => {
            with(|g| {
                if let Some(run) = g.runs.iter_mut().find(|x| x.id == id) {
                    run.state = RunState::Failed;
                    run.error = tr("ai", "The trainer could not start.");
                    save_meta(run);
                }
                g.kill = None;
                g.current.clear();
            });
            emit_list();
            return Ok(id);
        }
    };
    // every training is killed on quit (procs). The guard lives with the task that waits for the child and is dropped
    // the moment it has ended: held longer, a pid the system gave to another process since could be killed at quit.
    let proc_guard = dw_core::procs::track(child.id());
    // an AI's training: a wall-clock limit (a looping model would otherwise keep the one trainer for itself)
    if !by.is_empty() {
        let (id2, kill2) = (id.clone(), kill.clone());
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(AI_RUN_LIMIT_MS)).await;
            let still = with(|g| {
                if g.kill.is_none() || g.current != id2 {
                    return false;
                }
                if let Some(run) = g.runs.iter_mut().find(|x| x.id == id2) {
                    run.state = RunState::Stopped;
                    run.error = trf("ai", "Stopped: a training started by an AI may run %1 minutes at most.", &[&(AI_RUN_LIMIT_MS / 60000).to_string()]);
                    save_meta(run);
                    emit_run(run);
                }
                true
            });
            if still {
                kill2.notify_one();
            }
        });
    }
    let id2 = id.clone();
    tokio::spawn(async move {
        // stdout read apart: whole lines (Some), or None for a line over 8 MB
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Option<Vec<u8>>>();
        if let Some(mut out) = child.stdout.take() {
            tokio::spawn(async move {
                let mut buf: Vec<u8> = vec![];
                let mut chunk = vec![0u8; 64 * 1024];
                loop {
                    let n = match out.read(&mut chunk).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => n,
                    };
                    buf.extend_from_slice(&chunk[..n]);
                    if buf.len() > (8 << 20) && !buf.contains(&b'\n') {
                        // one JSON event per line: 8 MB without one is broken
                        buf.clear();
                        let _ = tx.send(None);
                        continue;
                    }
                    while let Some(nl) = buf.iter().position(|b| *b == b'\n') {
                        let mut line: Vec<u8> = buf.drain(..=nl).collect();
                        line.pop();
                        let _ = tx.send(Some(line));
                    }
                }
            });
        } else {
            drop(tx);
        }
        loop {
            tokio::select! {
                m = rx.recv() => match m {
                    Some(Some(line)) => on_line(&id2, &line),
                    Some(None) => {
                        with(|g| if let Some(run) = g.runs.iter_mut().find(|x| x.id == id2) {
                            run.error = tr("ai", "The trainer sent a line over 8 MB: stopped.");
                        });
                        let _ = child.start_kill();
                    }
                    None => break,
                },
                _ = kill.notified() => { let _ = child.start_kill(); }
            }
        }
        let status = tokio::select! {
            st = child.wait() => st,
            _ = kill.notified() => { let _ = child.start_kill(); child.wait().await }
        };
        drop(proc_guard);
        finish(&id2, status.ok());
    });
    Ok(id)
}

fn on_line(id: &str, line: &[u8]) {
    let j: Value = serde_json::from_slice(line).unwrap_or(Value::Null);
    let ev = j["event"].as_str().unwrap_or("").to_string();
    let snapshot = with(|g| {
        let run = g.runs.iter_mut().find(|x| x.id == id)?;
        let log = Path::new(&run.dir).join("log.txt");
        paths::drop_link(&log);
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&log) {
            use std::io::Write;
            let _ = f.write_all(line);
            let _ = f.write_all(b"\n");
        }
        let mut point = None;
        if ev == "progress" {
            run.stage = j["stage"].as_str().unwrap_or("").into();
            run.pct = j["pct"].as_f64().unwrap_or(0.0);
        } else if ev == "point" && run.points.len() < 5000 {
            run.curve = j["curve"].as_str().unwrap_or("").chars().take(40).collect();
            let p = json!({ "x": j["x"], "values": j["values"] });
            run.points.push(p.clone());
            point = Some((run.curve.clone(), p));
        } else if ev == "error" {
            run.error = j["message"].as_str().unwrap_or("").into();
        }
        Some((run.clone(), point))
    });
    if let Some((run, point)) = snapshot {
        if let Some((curve, p)) = point {
            events::emit("ml", json!({ "kind": "point", "runId": id, "curve": curve, "point": p }));
        } else {
            emit_run(&run);
        }
    }
}

fn finish(id: &str, status: Option<std::process::ExitStatus>) {
    let done = with(|g| {
        g.kill = None;
        g.current.clear();
        let run = g.runs.iter_mut().find(|x| x.id == id)?;
        if run.state == RunState::Stopped {
        } else if status.map(|s| s.success()).unwrap_or(false) {
            run.result = read_json(Path::new(&run_file(run, "result.json")));
            let empty = !run.has_result();
            run.state = if empty { RunState::Failed } else { RunState::Done };
            if empty {
                run.error = tr("ai", "The trainer gave no result.");
            }
            run.pct = 100.0;
        } else {
            run.state = RunState::Failed;
            if run.error.is_empty() {
                let text = std::fs::read_to_string(Path::new(&run.dir).join("stderr.txt")).unwrap_or_default();
                let lines: Vec<&str> = text.trim().lines().collect();
                let tail = lines[lines.len().saturating_sub(2)..].join("\n");
                let code = status.and_then(|s| s.code()).unwrap_or(-1);
                run.error = trf("ai", "The trainer stopped (code %1).", &[&code.to_string()]) + &if tail.is_empty() { String::new() } else { format!("\n{tail}") };
            }
        }
        save_meta(run);
        Some(run.clone())
    });
    if let Some(r) = done {
        if r.state == RunState::Done {
            crate::comparison::record_trial(&r); // one try in the trial registry, whoever started it
        }
        emit_run(&r);
        events::emit("ml", json!({ "kind": "result", "runId": r.id, "state": r.state, "error": r.error }));
    }
    emit_list();
}

/// Stops the training running now.
pub fn stop() {
    let k = with(|g| {
        let k = g.kill.clone()?;
        let cur = g.current.clone();
        if let Some(run) = g.runs.iter_mut().find(|x| x.id == cur) {
            run.state = RunState::Stopped;
            run.error = tr("ai", "Stopped by you.");
            save_meta(run);
        }
        Some(k)
    });
    if let Some(k) = k {
        k.notify_one();
    }
}

/// Deletes a run's folder (only folders under runs_dir(), named by the app); never the one training.
pub fn remove(id: &str) -> bool {
    let gone = with(|g| {
        if g.kill.is_some() && g.current == id {
            return false;
        }
        let Some(i) = g.runs.iter().position(|r| r.id == id) else { return false };
        let dir = canon(Path::new(&g.runs[i].dir));
        let root = canon(&runs_dir());
        if !dir.is_empty() && !root.is_empty() && dir.starts_with(&format!("{root}/")) {
            let _ = std::fs::remove_dir_all(&dir);
        }
        g.runs.remove(i);
        true
    });
    if gone {
        emit_list();
    }
    gone
}

// ------------------------------------------------------------------------------------------------ older runs' references
/// Supervised and semi-supervised runs made before the references (no_skill, persistence, data fingerprint) were written
/// get them, one at a time in the trainer's sandbox (train.py --refs), only where the data set still gives exactly their
/// test rows (checked by the trainer; refs.json says why not). Started once after launch.
pub async fn complete_references() {
    if !env::supported() {
        return;
    }
    {
        let mut g = inner().lock();
        if g.refs_running {
            return;
        }
        g.refs_running = true;
    }
    let st = env::wait_probed(120_000).await;
    if !st.ready() {
        log::info!("[ml] references: the Python environment is not ready");
        refs_done();
        return;
    }
    loop {
        let todo = with(|g| {
            for r in &g.runs {
                let fam = r.family();
                if r.state != RunState::Done || (fam != "supervised" && fam != "semi_supervised") || !r.has_result() {
                    continue;
                }
                let tried = run_file(r, "refs.json");
                if r.result.get("persistence").is_some() || (!tried.is_empty() && Path::new(&tried).exists()) {
                    continue; // done, or tried
                }
                return Some(r.clone());
            }
            None
        });
        let Some(r) = todo else { break };
        // the data it learned from: its copy, the set it read in place, or (runs before data_path was kept) the set of that title
        let mut data = String::new();
        if !Path::new(&r.work).join("data.csv").exists() {
            if !r.data_path.is_empty() && Path::new(&r.data_path).is_file() {
                data = canon(Path::new(&r.data_path));
            } else {
                let title = r.dataset.clone();
                let sets = tokio::task::spawn_blocking(crate::datasets::list_datasets).await.unwrap_or_default();
                if let Some(d) = sets.iter().find(|d| d.title == title) {
                    data = canon(Path::new(&d.path));
                }
            }
            let data_dir = canon(&paths::data("ml/datasets"));
            if data.is_empty() || Path::new(&data).parent().map(|p| p.to_string_lossy().to_string()) != Some(data_dir) {
                write_json(&Path::new(&r.work).join("refs.json"), &json!({ "ok": false, "why": "its data set is no longer on disk" }));
                inner().lock().refs_refused += 1;
                log::info!("[ml] references: {} refused: its data set is no longer on disk", r.id);
                continue;
            }
        }
        let Some(script) = write_script() else { break };
        let mut cmd = trainer_command(&r.work, &script, &data, "2", true);
        let stderr = std::fs::File::create(Path::new(&r.dir).join("refs-stderr.txt")).map(Stdio::from).unwrap_or(Stdio::null());
        cmd.stdout(Stdio::null()).stderr(stderr);
        if let Ok(mut child) = cmd.spawn() {
            // killed on quit like a training (procs), forgotten as soon as it has ended
            let _g = dw_core::procs::track(child.id());
            let _ = child.wait().await;
        }
        let said_path = run_file(&r, "refs.json");
        if said_path.is_empty() || !Path::new(&said_path).exists() {
            // it stopped before saying: not tried again at each launch
            write_json(&Path::new(&r.work).join("refs.json"), &json!({ "ok": false, "why": "the trainer stopped while adding them" }));
        }
        let said = read_json(Path::new(&run_file(&r, "refs.json")));
        let ok = said["ok"].as_bool().unwrap_or(false);
        let updated = with(|g| {
            if ok {
                g.refs_added += 1;
            } else {
                g.refs_refused += 1;
            }
            let run = g.runs.iter_mut().find(|x| x.id == r.id)?;
            run.result = read_json(Path::new(&run_file(run, "result.json")));
            Some(run.clone())
        });
        log::info!("[ml] references: {} {}{}", r.id, if ok { "added" } else { "refused: " }, said["why"].as_str().unwrap_or(""));
        if let Some(u) = updated {
            emit_run(&u);
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
    refs_done();
}
fn refs_done() {
    let (a, r) = {
        let mut g = inner().lock();
        g.refs_running = false;
        (g.refs_added, g.refs_refused)
    };
    events::emit("ml", json!({ "kind": "referencesDone", "added": a, "refused": r }));
}

/// The rows a finished training wrote: predictions (supervised), groups per row (unsupervised / self-supervised),
/// simulated equity (reinforcement). Embedding columns left out. (file, header, rows)
pub fn rows_file(r: &Run) -> &'static str {
    let fam = r.family();
    if fam == "reinforcement" {
        "equity.csv"
    } else if fam == "unsupervised" || fam == "self_supervised" {
        "assignments.csv"
    } else {
        "predictions.csv"
    }
}
