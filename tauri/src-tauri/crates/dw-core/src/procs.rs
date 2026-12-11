//! Child processes the app must not leave behind when it quits (the ML trainer, pip, local model runners), and the
//! quit hooks (the Qt app killed its children in its destructors; a Tauri app exits without running Rust destructors).
//!
//! ```ignore
//! let child = cmd.spawn()?;
//! let guard = dw_core::procs::track(child.id());   // keep it with the child; dropped → forgotten
//! ```
//! `quit()` (called by the app on exit) runs the quit hooks (`Registry::on_quit`), then kills every tracked process.
use parking_lot::Mutex;
use std::collections::HashSet;
use std::sync::OnceLock;

fn tracked() -> &'static Mutex<HashSet<u32>> {
    static T: OnceLock<Mutex<HashSet<u32>>> = OnceLock::new();
    T.get_or_init(Default::default)
}

type Hook = Box<dyn FnOnce() + Send>;
fn hooks() -> &'static Mutex<Vec<Hook>> {
    static H: OnceLock<Mutex<Vec<Hook>>> = OnceLock::new();
    H.get_or_init(Default::default)
}

pub(crate) fn add_hooks(list: Vec<Hook>) {
    hooks().lock().extend(list);
}

pub type SaveHook = std::sync::Arc<dyn Fn() + Send + Sync>;
fn save_hooks() -> &'static Mutex<Vec<SaveHook>> {
    static H: OnceLock<Mutex<Vec<SaveHook>>> = OnceLock::new();
    H.get_or_init(Default::default)
}
pub(crate) fn add_save_hooks(list: Vec<SaveHook>) {
    save_hooks().lock().extend(list);
}

/// Writes now what the services keep in memory (the preferences, then each `Registry::on_save` hook), nothing
/// stopped. Phones, as the app goes to the background: iOS suspends it and may end it without notice, Android may end
/// its process, and neither runs the quit hooks then. One at a time (a second call waits for the first).
pub fn save_now() {
    static ONE: Mutex<()> = parking_lot::const_mutex(());
    let _one = ONE.lock();
    let t = std::time::Instant::now();
    crate::settings::flush();
    let hs: Vec<SaveHook> = save_hooks().lock().clone();
    for h in hs {
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| h())).is_err() {
            log::error!("[app] a save hook panicked");
        }
    }
    log::info!("[app] saved for the background in {} ms", t.elapsed().as_millis());
}

/// Forgets the process when dropped (it ended normally).
pub struct ProcGuard(Option<u32>);
impl Drop for ProcGuard {
    fn drop(&mut self) {
        if let Some(p) = self.0 {
            tracked().lock().remove(&p);
        }
    }
}

/// Tracks a child process (None: the spawn gave no pid) until the guard is dropped.
pub fn track(pid: Option<u32>) -> ProcGuard {
    if let Some(p) = pid {
        tracked().lock().insert(p);
    }
    ProcGuard(pid)
}

/// Kills a process and, on Windows, every process it started (taskkill /T): a `claude.cmd` killed alone left its
/// node.exe running. Unix: the process itself (`kill -9`).
pub fn kill_tree(pid: u32) {
    kill(pid)
}

fn kill(pid: u32) {
    #[cfg(unix)]
    {
        let _ = std::process::Command::new("kill").args(["-9", &pid.to_string()]).status();
    }
    #[cfg(windows)]
    {
        // CREATE_NO_WINDOW: no console window flashing for each child at quit (the app has no console)
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("taskkill").args(["/PID", &pid.to_string(), "/T", "/F"]).creation_flags(0x0800_0000)
            .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
    }
}

/// The longest the quit hooks may take together: past it the app goes on quitting (a store's queued writes are cut; each
/// write is a transaction, so nothing is half-written). Waited on without limit, a slow one kept the instance lock (a
/// relaunch said "already open") and left the children running when the system killed the slow-quitting app.
pub const QUIT_HOOKS_MAX: std::time::Duration = std::time::Duration::from_secs(10);

/// On quit: the preferences written, the hooks (mark a training interrupted, flush the stores…) side by side for
/// [`QUIT_HOOKS_MAX`] at most, then every tracked process killed. Safe to call twice.
pub fn quit() {
    // the preferences changed in the last instant (their writes are coalesced): first, whatever the hooks take
    crate::settings::flush();
    let hs: Vec<Hook> = std::mem::take(&mut *hooks().lock());
    let n = hs.len();
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    for h in hs {
        let done = tx.clone();
        let cell = std::sync::Arc::new(Mutex::new(Some(h)));
        let run = cell.clone();
        let spawned = std::thread::Builder::new().name("dw-quit-hook".into()).spawn(move || {
            if let Some(h) = run.lock().take() {
                h();
            }
            let _ = done.send(());
        });
        if spawned.is_err() {
            // no thread: run here
            if let Some(h) = cell.lock().take() {
                h();
            }
            let _ = tx.send(());
        }
    }
    let deadline = std::time::Instant::now() + QUIT_HOOKS_MAX;
    for i in 0..n {
        if rx.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now())).is_err() {
            log::warn!("[quit] {} of {n} quit hooks still running after {} s: quitting without them", n - i, QUIT_HOOKS_MAX.as_secs());
            break;
        }
    }
    // what the hooks changed
    crate::settings::flush();
    let pids: Vec<u32> = tracked().lock().drain().collect();
    for p in pids {
        kill(p);
    }
}
