//! AI › ML: Deepwater's own Python environment, <data>/ml/venv, made from a Python 3.11+ already on this computer
//! (python.org, Homebrew) (port of src/ml/Environment). Created and filled from the ML page only (INSTALL), with pinned
//! versions and binary wheels only (pip --only-binary=:all: : no package code runs at install time), each wheel checked
//! against its sha256 in the lock files (pip --require-hashes, public/ml/*.lock embedded in the app). Training then runs
//! inside a sandbox (runs.rs). PyTorch is a separate, optional install (INSTALL PYTORCH), CPU only inside the sandbox.
//! LightGBM and XGBoost load OpenMP from Homebrew (libomp): when it is missing they are listed as unavailable with the
//! reason, and the other algorithms still work.
use dw_core::i18n::tr;
use dw_core::{events, paths};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, OnceLock};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::Notify;

pub const TRAIN_PY: &str = include_str!("../../../../public/ml/train.py");
const LOCK_BASE: &str = include_str!("../../../../public/ml/requirements-base.lock");
const LOCK_TORCH: &str = include_str!("../../../../public/ml/requirements-torch.lock");

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvStatus {
    pub probed: bool,
    /// the Python the environment is made from (empty: none found)
    pub base_python: String,
    /// "3.15.0"
    pub base_version: String,
    /// <data>/ml/venv/bin/python exists
    pub venv: bool,
    /// import name → version, for what imports
    pub packages: BTreeMap<String, String>,
    /// import name → why it does not import
    pub unavailable: BTreeMap<String, String>,
}
impl EnvStatus {
    pub fn ready(&self) -> bool {
        self.venv && self.packages.contains_key("sklearn") && self.packages.contains_key("pandas") && self.packages.contains_key("joblib")
    }
}

#[derive(Default)]
struct State {
    status: EnvStatus,
    installing: bool,
    cancel: Option<Arc<Notify>>,
    log: String,
    step: i32,
    refreshing: bool,
    refresh_again: bool,
    with_torch: bool,
    last_line: String,
    last_result: Option<(bool, String)>,
}
fn state() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(Default::default)
}

pub fn status() -> EnvStatus {
    state().lock().status.clone()
}
pub fn installing() -> bool {
    state().lock().installing
}
pub fn has_torch() -> bool {
    state().lock().status.packages.contains_key("torch")
}
pub fn venv_dir() -> PathBuf {
    paths::data("ml").join("venv")
}
/// <venv>/bin/python
pub fn python() -> PathBuf {
    venv_dir().join("bin").join("python")
}
pub fn install_steps() -> i32 {
    2
}
/// public/ml/requirements-<group>.lock ("base", "torch")
pub fn lock_text(group: &str) -> &'static str {
    match group {
        "base" => LOCK_BASE,
        "torch" => LOCK_TORCH,
        _ => "",
    }
}
/// "torch==<version>" from the lock (the one place versions are set: tools/ml_lock.py)
pub fn torch_requirements() -> Vec<String> {
    for line in lock_text("torch").lines() {
        if line.starts_with("torch==") {
            return vec![line.split(' ').next().unwrap_or("").to_string()];
        }
    }
    vec![]
}

/// The trainer runs only inside macOS's sandbox (runs.rs); elsewhere nothing installed here could be used.
pub fn supported() -> bool {
    cfg!(target_os = "macos")
}

fn emit_env() {
    events::emit("ml", json!({ "kind": "env" }));
}

fn run_python(py: &str, args: &[&str], ms: u64) -> String {
    use std::io::Read;
    let mut cmd = std::process::Command::new(py);
    cmd.args(args).stdout(Stdio::piped()).stderr(Stdio::null()).stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no console window (the Qt app's QProcess)
    }
    let Ok(mut child) = cmd.spawn() else {
        return String::new();
    };
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if start.elapsed().as_millis() as u64 > ms {
                    let _ = child.kill();
                    let _ = child.wait();
                    return String::new();
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            Err(_) => return String::new(),
        }
    }
    let mut out = String::new();
    if let Some(mut s) = child.stdout.take() {
        let _ = s.read_to_string(&mut out);
    }
    out.trim().to_string()
}

// What the environment holds: versions of what imports, the error of what does not (one line each).
const PROBE: &str = r#"
import json, importlib
ok, bad = {}, {}
for m in ("numpy", "pandas", "scipy", "sklearn", "joblib", "lightgbm", "xgboost", "torch"):
    try:
        ok[m] = getattr(importlib.import_module(m), "__version__", "?")
    except Exception as e:
        bad[m] = (str(e) or e.__class__.__name__).splitlines()[0][:300]
print(json.dumps({"ok": ok, "bad": bad}))
"#;

/// Newest Python ≥ 3.11 found, empty if none; its version.
pub fn find_python() -> (String, String) {
    let mut cands: Vec<String> = (11..=20).rev().map(|m| format!("/Library/Frameworks/Python.framework/Versions/3.{m}/bin/python3")).collect();
    cands.push("/opt/homebrew/bin/python3".into());
    cands.push("/usr/local/bin/python3".into());
    for c in cands {
        let exec = std::fs::metadata(&c).map(|m| {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                m.is_file() && m.permissions().mode() & 0o111 != 0
            }
            #[cfg(not(unix))]
            {
                m.is_file()
            }
        });
        if !exec.unwrap_or(false) {
            continue;
        }
        let v = run_python(&c, &["-I", "-c", "import sys; print('%d.%d.%d' % sys.version_info[:3])"], 5000);
        let p: Vec<&str> = v.split('.').collect();
        if p.len() == 3 && p[0].parse::<i32>().ok() == Some(3) && p[1].parse::<i32>().unwrap_or(0) >= 11 {
            return (c, v);
        }
    }
    (String::new(), String::new())
}

fn is_executable(p: &std::path::Path) -> bool {
    std::fs::metadata(p)
        .map(|m| {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                m.is_file() && m.permissions().mode() & 0o111 != 0
            }
            #[cfg(not(unix))]
            {
                m.is_file()
            }
        })
        .unwrap_or(false)
}

/// Finds Python, reads what the environment holds (a second or two, off the async runtime).
pub fn refresh() {
    {
        let mut s = state().lock();
        if s.refreshing {
            s.refresh_again = true;
            return;
        }
        s.refreshing = true;
    }
    let py = python();
    tokio::task::spawn(async move {
        let st = tokio::task::spawn_blocking(move || {
            let mut s = EnvStatus::default();
            let (b, v) = find_python();
            s.base_python = b;
            s.base_version = v;
            s.venv = is_executable(&py);
            if s.venv {
                let out = run_python(&py.to_string_lossy(), &["-I", "-c", PROBE], 60000);
                let o: Value = serde_json::from_str(&out).unwrap_or(Value::Null);
                if let Some(m) = o["ok"].as_object() {
                    for (k, v) in m {
                        s.packages.insert(k.clone(), v.as_str().unwrap_or("?").to_string());
                    }
                }
                if let Some(m) = o["bad"].as_object() {
                    for (k, v) in m {
                        s.unavailable.insert(k.clone(), v.as_str().unwrap_or("").to_string());
                    }
                }
            }
            s.probed = true;
            s
        })
        .await
        .unwrap_or_default();
        let again = {
            let mut s = state().lock();
            s.status = st;
            s.refreshing = false;
            std::mem::take(&mut s.refresh_again)
        };
        emit_env();
        if again {
            refresh();
        }
    });
}

/// Waits (at most `ms`) for the environment's first check to answer; starts it when nobody has.
pub async fn wait_probed(ms: u64) -> EnvStatus {
    if state().lock().status.probed {
        return status();
    }
    refresh();
    let start = std::time::Instant::now();
    while !state().lock().status.probed && (start.elapsed().as_millis() as u64) < ms {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    status()
}

fn write_lock(group: &str) -> Option<PathBuf> {
    let text = lock_text(group);
    if text.is_empty() {
        return None;
    }
    let path = paths::data("ml").join(format!("requirements-{group}.lock"));
    paths::write_atomic(&path, text.as_bytes()).ok()?;
    Some(path)
}

fn finished(ok: bool, error: String) {
    {
        let mut s = state().lock();
        s.installing = false;
        s.cancel = None;
        s.last_result = Some((ok, error.clone()));
    }
    events::emit("ml", json!({ "kind": "installFinished", "ok": ok, "error": error }));
    emit_env();
}

/// Creates the environment if needed and installs the pinned packages (~300 MB; PyTorch ~700 MB more).
pub fn install(with_torch: bool) -> Result<(), String> {
    if !supported() {
        return Err(tr("ai", "Trainings run in a sandbox that exists only on macOS for now."));
    }
    let step = {
        let mut s = state().lock();
        if s.installing {
            return Ok(());
        }
        s.with_torch = with_torch || s.status.packages.contains_key("torch"); // never remove it once there
        s.log.clear();
        s.last_line.clear();
        s.last_result = None;
        s.step = if is_executable(&python()) { 1 } else { 0 };
        s.installing = true;
        s.cancel = Some(Arc::new(Notify::new()));
        s.step
    };
    emit_env();
    tokio::spawn(run_steps(step));
    Ok(())
}

async fn run_steps(mut step: i32) {
    loop {
        let (exe, args): (String, Vec<String>) = if step == 0 {
            // the probe finds Python; pressed before that probe is done, the user is asked to wait
            let st = status();
            if !st.probed {
                refresh();
                finished(false, tr("ai", "Still looking for Python on this computer: try again in a few seconds."));
                return;
            }
            if st.base_python.is_empty() {
                finished(false, tr("ai", "No Python 3.11 or newer on this computer."));
                return;
            }
            let _ = std::fs::create_dir_all(paths::data("ml"));
            (st.base_python.clone(), vec!["-m".into(), "venv".into(), venv_dir().to_string_lossy().to_string()])
        } else {
            // --require-hashes: every package (dependencies included) must be in the lock files, with the sha256 of the
            // wheel pip downloads; a replaced or tampered wheel is refused
            let mut locks = vec!["base"];
            if state().lock().with_torch {
                locks.push("torch");
            }
            let mut args: Vec<String> = ["-m", "pip", "install", "--disable-pip-version-check", "--no-input", "--only-binary=:all:", "--require-hashes", "--progress-bar", "off"]
                .iter()
                .map(|s| s.to_string())
                .collect();
            for l in locks {
                let Some(p) = write_lock(l) else {
                    finished(false, tr("ai", "The list of verified packages could not be written next to the environment."));
                    return;
                };
                args.push("-r".into());
                args.push(p.to_string_lossy().to_string());
            }
            (python().to_string_lossy().to_string(), args)
        };
        {
            state().lock().step = step;
        }
        emit_env();
        let ok = run_one(&exe, &args).await;
        if !ok {
            let tail = {
                let s = state().lock();
                let lines: Vec<&str> = s.log.trim().lines().collect();
                lines[lines.len().saturating_sub(2)..].join("\n")
            };
            let head = if step == 0 { tr("ai", "Creating the environment failed.") } else { tr("ai", "Installing the packages failed.") };
            finished(false, if tail.is_empty() { head } else { format!("{head}\n{tail}") });
            refresh();
            return;
        }
        step += 1;
        if step < install_steps() {
            continue;
        }
        finished(true, String::new());
        refresh();
        return;
    }
}

async fn run_one(exe: &str, args: &[String]) -> bool {
    let cancel = state().lock().cancel.clone();
    let mut cmd = tokio::process::Command::new(exe);
    cmd.args(args).stdout(Stdio::piped()).stderr(Stdio::piped()).stdin(Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no console window for python / pip (the Qt app's QProcess)
    let Ok(mut child) = cmd.spawn() else { return false };
    let _proc_guard = dw_core::procs::track(child.id());
    let mut readers = vec![];
    if let Some(o) = child.stdout.take() {
        readers.push(tokio::spawn(read_lines(BufReader::new(o))));
    }
    if let Some(e) = child.stderr.take() {
        readers.push(tokio::spawn(read_lines(BufReader::new(e))));
    }
    let ok = tokio::select! {
        r = child.wait() => r.map(|s| s.success()).unwrap_or(false),
        _ = async { match &cancel { Some(c) => c.notified().await, None => std::future::pending().await } } => {
            let _ = child.kill().await;
            false
        }
    };
    for r in readers {
        let _ = r.await;
    }
    ok
}

async fn read_lines<R: tokio::io::AsyncRead + Unpin>(r: BufReader<R>) {
    let mut lines = r.lines();
    while let Ok(Some(l)) = lines.next_line().await {
        if l.trim().is_empty() {
            continue;
        }
        let line = l.trim().to_string();
        {
            let mut s = state().lock();
            s.log.push_str(&l);
            s.log.push('\n');
            if s.log.len() > 200_000 {
                let cut = s.log.len() - 100_000;
                let cut = (cut..s.log.len()).find(|i| s.log.is_char_boundary(*i)).unwrap_or(cut);
                s.log = s.log[cut..].to_string();
            }
            s.last_line = line.clone();
        }
        events::emit("ml", json!({ "kind": "installLine", "line": line }));
    }
}

pub fn cancel_install() {
    if let Some(c) = state().lock().cancel.clone() {
        c.notify_one();
    }
}

/// What the page shows of the environment.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvView {
    #[serde(flatten)]
    pub status: EnvStatus,
    pub ready: bool,
    pub installing: bool,
    pub install_step: i32,
    pub install_steps: i32,
    pub last_line: String,
    /// the last install's outcome: ok, error
    pub last_result: Option<(bool, String)>,
    /// "2.15.0"
    pub torch_version: String,
    /// the trainer's sandbox exists here (macOS)
    pub supported: bool,
    pub ios: bool,
    pub venv_dir: String,
}
pub fn view() -> EnvView {
    let s = state().lock();
    EnvView {
        status: s.status.clone(),
        ready: s.status.ready(),
        installing: s.installing,
        install_step: s.step,
        install_steps: install_steps(),
        last_line: s.last_line.clone(),
        last_result: s.last_result.clone(),
        torch_version: torch_requirements().first().and_then(|r| r.split("==").nth(1)).unwrap_or("").to_string(),
        supported: supported(),
        ios: cfg!(target_os = "ios"),
        venv_dir: venv_dir().to_string_lossy().to_string(),
    }
}
