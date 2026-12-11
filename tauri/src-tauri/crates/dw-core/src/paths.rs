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

/// Android: the app's private folder `/data/user/<user>/<package>` (its `files` and `cache` inside), from the package
/// name the process carries (`/proc/self/cmdline`; a secondary process adds `:name`) and the Android user it runs as
/// (its uid / 100000: 0 the owner, 10+ a work profile, Private Space, a second user, Samsung's Secure Folder…).
/// `/data/data/<package>` is the owner's only: in another profile it was another user's folder (refused) or none, and
/// nothing was saved.
#[cfg(target_os = "android")]
pub fn android_app_dir() -> Option<PathBuf> {
    let cmd = std::fs::read("/proc/self/cmdline").ok()?;
    let name = String::from_utf8_lossy(cmd.split(|b| *b == 0).next()?).into_owned();
    let pkg = name.split(':').next()?.trim();
    if pkg.is_empty() || pkg.contains('/') {
        return None;
    }
    let user = android_uid().map(|u| u / 100_000).unwrap_or(0);
    let dir = PathBuf::from(format!("/data/user/{user}")).join(pkg);
    if dir.is_dir() {
        return Some(dir);
    }
    // the owner's own (an older system without /data/user)
    let legacy = PathBuf::from("/data/data").join(pkg);
    (user == 0 && legacy.is_dir()).then_some(legacy)
}

/// The process's real uid, from /proc/self/status (no libc call needed).
#[cfg(target_os = "android")]
fn android_uid() -> Option<u32> {
    let st = std::fs::read_to_string("/proc/self/status").ok()?;
    st.lines().find_map(|l| l.strip_prefix("Uid:")).and_then(|v| v.split_whitespace().next()).and_then(|v| v.parse().ok())
}

fn ensure(p: PathBuf) -> PathBuf {
    ensure_root();
    let _ = std::fs::create_dir_all(&p);
    p
}

/// The data folder, when this app creates it: owner only (0700 on Unix; it holds settings.json with the API keys). A
/// folder that already exists (the Qt app's, the user's) keeps its mode; the secret files in it are 0600 themselves.
fn ensure_root() {
    static DONE: OnceLock<()> = OnceLock::new();
    DONE.get_or_init(|| {
        let _ = create_private_dir_all(root());
    });
}

/// Creates `dir` and its missing parents, the ones created here owner only (0700 on Unix; plain elsewhere).
pub fn create_private_dir_all(dir: &Path) -> std::io::Result<()> {
    if dir.is_dir() {
        return Ok(());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir_all(dir)
    }
}

/// Tightens an existing file to owner read/write (0600), or a folder to 0700, on Unix when others could read it. A
/// symbolic link is left alone (its target is not ours to change). No-op elsewhere (Windows: the profile's ACLs).
pub fn make_private(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let Ok(m) = std::fs::symlink_metadata(path) else { return };
        if m.file_type().is_symlink() {
            return;
        }
        let want = if m.is_dir() { 0o700 } else { 0o600 };
        if m.permissions().mode() & 0o077 != 0 {
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(want));
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Durable user data (`""` for the root), created on demand.
pub fn data(sub: &str) -> PathBuf {
    ensure(if sub.is_empty() { root().clone() } else { root().join(sub) })
}

/// The lock the app holds while it is open (one Deepwater per data folder; the background daemon ends when it is taken).
pub fn instance_lock() -> PathBuf {
    data("").join("instance.lock")
}

/// Re-downloadable data, created on demand.
pub fn cache(sub: &str) -> PathBuf {
    let base = std::env::var_os("DW_CACHE_DIR").filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(cache_root);
    ensure(if sub.is_empty() { base } else { base.join(sub) })
}

/// The cache's own folder: beside the data, except on iOS, where the data folder (Library/Application Support) goes to
/// the user's iCloud and device backups: there Library/Caches, which no backup takes (iOS may empty it when the phone
/// runs short of space: all of it is downloaded again). The cache an older version kept with the data is removed once.
fn cache_root() -> PathBuf {
    #[cfg(target_os = "ios")]
    if profile_dir().is_none() {
        if let Some(c) = dirs::cache_dir() {
            static OLD: std::sync::Once = std::sync::Once::new();
            OLD.call_once(|| {
                let old = root().join("cache");
                if old.is_dir() {
                    let _ = std::thread::Builder::new().name("dw-old-cache".into()).spawn(move || {
                        let _ = std::fs::remove_dir_all(&old);
                    });
                }
            });
            return c.join("deepwater-terminal").join("Deepwater");
        }
    }
    root().join("cache")
}

/// Writes a file atomically (temporary file in the same folder, then rename). Drops a symbolic link at `path` first.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_atomic_mode(path, bytes, None)
}

/// [`write_atomic`] for a file holding secrets (keys, tokens): owner read/write only (0600 on Unix) from its creation,
/// so it is never readable by others, not even between the write and a chmod.
pub fn write_atomic_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_atomic_mode(path, bytes, Some(0o600))
}

fn write_atomic_mode(path: &Path, bytes: &[u8], mode: Option<u32>) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    drop_link(path);
    // one temporary file per write, not per process: two writes of the same file at once (two tasks) would otherwise
    // share it, one truncating or renaming away the other's text
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let tmp = path.with_extension(format!(
        "{}tmp{}-{}",
        path.extension().and_then(|e| e.to_str()).map(|e| format!("{e}.")).unwrap_or_default(),
        std::process::id(),
        SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    if let Some(_m) = mode {
        // a leftover temporary file (or a link put there) would keep its own mode: a new file only
        let _ = std::fs::remove_file(&tmp);
        o.create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, _m);
    }
    // a private file (settings, keys) is flushed to the disk before it replaces the old one: a crash or power loss
    // right after the rename must not leave an empty or cut file in place of the user's keys
    let written = o.open(&tmp).and_then(|mut f| {
        f.write_all(bytes)?;
        if mode.is_some() {
            f.sync_all()?;
        }
        Ok(())
    });
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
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
