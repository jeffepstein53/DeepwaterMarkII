//! Where the app keeps files.
//!
//! The folder is the Qt app's own (`AppDataLocation` of organisation "deepwater-terminal", application "Deepwater"), so
//! a user's journal, alerts, archives and databases carry over from the Qt version:
//! - macOS: `~/Library/Application Support/deepwater-terminal/Deepwater`
//! - Windows: `%APPDATA%\deepwater-terminal\Deepwater`
//! - Linux: `~/.local/share/deepwater-terminal/Deepwater`
//! - iOS: `<app container>/Library/Application Support/deepwater-terminal/Deepwater` (dirs reads $HOME, which iOS sets to
//!   the app's container; the Qt iOS app's AppDataLocation too, so installing over it keeps the data)
//! - Android: `/data/data/com.deepwater_terminal.Deepwater/files` (the app's private files folder)
//!
//! `DW_PROFILE=<dir>` moves user data under `<dir>/data` (tests: never touch the user's files).
//! `DW_CACHE_DIR=<dir>` overrides the HTTP cache folder (tests may share one cache to spare the sources).
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

fn root() -> &'static PathBuf {
    static R: OnceLock<PathBuf> = OnceLock::new();
    R.get_or_init(|| {
        if let Some(p) = profile_dir() {
            return p.join("data");
        }
        // Android: the app's own files folder (Qt's AppDataLocation there: getFilesDir(), no organisation/app levels);
        // HOME is unset, so dirs::data_dir() has nothing to offer
        #[cfg(target_os = "android")]
        if let Some(app) = android_app_dir() {
            return app.join("files");
        }
        let base = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
        base.join("deepwater-terminal").join("Deepwater")
    })
}

/// The test profile folder (`DW_PROFILE`), if any. A `cargo test` binary (target/<profile>/deps/…) without
/// `DW_PROFILE` gets a temporary profile of its own: tests never read or write the user's data (a test once created
/// the user's settings.json, 2026-11-29).
pub fn profile_dir() -> Option<PathBuf> {
    static P: OnceLock<Option<PathBuf>> = OnceLock::new();
    P.get_or_init(|| {
        if let Some(p) = std::env::var_os("DW_PROFILE").filter(|v| !v.is_empty()) {
            return Some(PathBuf::from(p));
        }
        let exe = std::env::current_exe().ok()?;
        let in_deps = exe.parent().and_then(|p| p.file_name()).map(|n| n == "deps").unwrap_or(false);
        let in_target = exe.components().any(|c| c.as_os_str() == "target");
        if in_deps && in_target {
            return Some(std::env::temp_dir().join(format!("deepwater-cargo-test-{}", std::process::id())));
        }
        None
    })
    .clone()
}

/// Android: the app's private folder `/data/data/<package>` (its `files` and `cache` inside), from the package name the
/// process carries (`/proc/self/cmdline`; a secondary process adds `:name`).
#[cfg(target_os = "android")]
pub fn android_app_dir() -> Option<PathBuf> {
    let cmd = std::fs::read("/proc/self/cmdline").ok()?;
    let name = String::from_utf8_lossy(cmd.split(|b| *b == 0).next()?).into_owned();
    let pkg = name.split(':').next()?.trim();
    if pkg.is_empty() || pkg.contains('/') {
        return None;
    }
    let dir = PathBuf::from("/data/data").join(pkg);
    dir.is_dir().then_some(dir)
}

fn ensure(p: PathBuf) -> PathBuf {
    let _ = std::fs::create_dir_all(&p);
    p
}

/// Durable user data (`""` for the root), created on demand.
pub fn data(sub: &str) -> PathBuf {
    ensure(if sub.is_empty() { root().clone() } else { root().join(sub) })
}

/// Re-downloadable data, created on demand.
pub fn cache(sub: &str) -> PathBuf {
    let base = std::env::var_os("DW_CACHE_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| root().join("cache"));
    ensure(if sub.is_empty() { base } else { base.join(sub) })
}

/// Writes a file atomically (temporary file in the same folder, then rename). Drops a symbolic link at `path` first.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    drop_link(path);
    let tmp = path.with_extension(format!(
        "{}tmp{}",
        path.extension().and_then(|e| e.to_str()).map(|e| format!("{e}.")).unwrap_or_default(),
        std::process::id()
    ));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

/// True when `path` is no symbolic link and lies inside `folder` once resolved (a missing file: its parent does).
/// For folders a sandboxed child process can write (ML runs, AI environments).
pub fn inside_no_link(folder: &Path, path: &Path) -> bool {
    let Ok(root) = folder.canonicalize() else { return false };
    if std::fs::symlink_metadata(path).map(|m| m.file_type().is_symlink()).unwrap_or(false) {
        return false;
    }
    let real = if path.exists() {
        path.canonicalize().ok()
    } else {
        path.parent().and_then(|p| p.canonicalize().ok()).and_then(|p| path.file_name().map(|n| p.join(n)))
    };
    real.map(|r| r.starts_with(&root)).unwrap_or(false)
}

/// Removes a symbolic link sitting at `path` (the link itself, not its target).
pub fn drop_link(path: &Path) {
    if std::fs::symlink_metadata(path).map(|m| m.file_type().is_symlink()).unwrap_or(false) {
        let _ = std::fs::remove_file(path);
    }
}

/// A database moved to a new name: when `to` does not exist and `from` does, renames it with its `-wal` / `-shm`.
pub fn move_database(from: &Path, to: &Path) -> bool {
    if to.exists() || !from.exists() {
        return true;
    }
    if let Some(p) = to.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    let mut moved: Vec<&str> = vec![];
    for ext in ["-wal", "-shm", ""] {
        let a = PathBuf::from(format!("{}{ext}", from.display()));
        let b = PathBuf::from(format!("{}{ext}", to.display()));
        if !a.exists() {
            continue;
        }
        if std::fs::rename(&a, &b).is_err() {
            for e in moved {
                let _ = std::fs::rename(format!("{}{e}", to.display()), format!("{}{e}", from.display()));
            }
            return false;
        }
        moved.push(ext);
    }
    if let Some(p) = from.parent() {
        let _ = std::fs::remove_dir(p);
    }
    true
}
