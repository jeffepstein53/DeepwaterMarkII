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

/// On quit: the hooks (mark a training interrupted…), then every tracked process killed. Safe to call twice.
pub fn quit() {
    let hs: Vec<Hook> = std::mem::take(&mut *hooks().lock());
    for h in hs {
        h();
    }
    // the preferences changed in the last instant (their writes are coalesced)
    crate::settings::flush();
    let pids: Vec<u32> = tracked().lock().drain().collect();
    for p in pids {
        kill(p);
    }
}
