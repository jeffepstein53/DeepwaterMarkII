//! A copy of the settings and of the user's own records once a day (the Qt app's src/app/Backup), in a folder of the
//! user's home: `DEEPWATER MARK II - Saves/<yyyy-MM-dd>/` (test profile: `<DW_PROFILE>/sauvegardes`), owner only on
//! Unix (folders 0700, files 0600: the copy holds the user's records). The last fourteen
//! days are kept. Not copied: what can be downloaded again or is too large (cache, technical data, macro data) and
//! Claude's connection (mcp). No credential is copied: the settings' copy leaves out every secret preference
//! (`dw_core::settings::is_secret`: the API keys, the secrets, the Myfxbook email and session), and the files holding
//! keys or tokens are not copied (`charts/feeds.json`, the AI environments' `mcp.json`). The models are not in
//! the days: one copy of them beside the days (`modeles/`), copied again only when one changes. SQLite databases are
//! copied by SQLite itself (`VACUUM INTO`), whole and consistent while Deepwater writes to them.
//!
//! The Tauri app keeps its settings in `<data>/settings.json`: the copy holds it as `reglages.json` (without the
//! credentials), and the restore note says so.
use chrono::{DateTime, Local, NaiveDate};
use dw_core::i18n::{tr, trf};
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const LEFT_OUT: [&str; 4] = ["cache", "technical-data", "macro-data", "mcp"];
/// Sub-folders the app makes again when missing, left out too: the ML Python environment (about 1 GB, reinstalled by
/// the ML page) would otherwise be most of every day's copy.
const REMADE: [&str; 1] = ["ml/venv/"];
const MODELS: &str = "models";
const MODELS_COPY: &str = "modeles";
/// Files of the data folder holding credentials, never copied: your own data feed keys, the local charts API's key (made
/// again when missing), and the AI environments' MCP configuration (a bearer token; written again at each use).
fn holds_credentials(rel: &str) -> bool {
    rel == "charts/feeds.json" || rel == "charts/api-token" || (rel.starts_with("ai/env-") && rel.ends_with("/mcp.json"))
}

/// Folders of the copy: owner only on Unix (0700), created so (no moment where others could list them).
fn private_dir(dir: &Path) -> bool {
    dw_core::paths::create_private_dir_all(dir).is_ok()
}
/// A copied file: owner read/write only on Unix (0600; a copy keeps its source's mode, often 0644).
fn private_file(path: &Path) {
    dw_core::paths::make_private(path);
}

struct State {
    started: bool,
    running: bool,
    error: String,
}
fn state() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(State { started: false, running: false, error: String::new() }))
}

pub fn folder() -> PathBuf {
    match dw_core::paths::profile_dir() {
        Some(p) => p.join("sauvegardes"),
        None => dirs::home_dir().unwrap_or_default().join("DEEPWATER MARK II - Saves"),
    }
}

fn is_day(name: &str) -> bool {
    NaiveDate::parse_from_str(name, "%Y-%m-%d").is_ok() && name.len() == 10
}

/// Local time of the newest copy.
pub fn last() -> Option<DateTime<Local>> {
    let rd = std::fs::read_dir(folder()).ok()?;
    rd.filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir() && is_day(&e.file_name().to_string_lossy()))
        .filter_map(|e| std::fs::metadata(e.path().join("LISEZ-MOI.txt")).and_then(|m| m.modified()).ok())
        .map(DateTime::<Local>::from)
        .max()
}

pub fn status() -> Value {
    let s = state().lock();
    json!({ "running": s.running, "error": s.error, "last": last().map(|t| t.timestamp_millis()), "folder": folder().display().to_string() })
}

/// Once: a first look two minutes after it starts, then every hour. Not on iOS and Android (the Qt app's Backup::start
/// under Q_OS_IOS), where Options shows no BACKUP section: a daily copy of the whole data folder, 14 days kept, would
/// fill the phone's storage without the user ever seeing it.
pub fn start() {
    // not on a phone (the Qt app's 2.5.0, iOS; Android is the same phone app): Options shows no BACKUP section there,
    // and a daily copy of the whole data folder, 14 days kept, would fill the phone's storage unseen
    if cfg!(any(target_os = "ios", target_os = "android")) {
        return;
    }
    {
        let mut s = state().lock();
        if s.started {
            return;
        }
        s.started = true;
    }
    tokio::spawn(async {
        tokio::time::sleep(std::time::Duration::from_secs(120)).await;
        loop {
            let today = Local::now().date_naive();
            if last().map(|l| l.date_naive() != today).unwrap_or(true) {
                run_now();
            }
            tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
        }
    });
}

pub fn run_now() {
    {
        let mut s = state().lock();
        if s.running {
            return;
        }
        s.running = true;
        s.error.clear();
    }
    dw_core::events::emit("backup", json!({}));
    tokio::spawn(async {
        let data = dw_core::paths::data("");
        let settings_file = settings_file();
        let err = tokio::task::spawn_blocking(move || run(&data, &settings_file, &folder(), Local::now().date_naive(), 14)).await.unwrap_or_else(|e| e.to_string());
        {
            let mut s = state().lock();
            s.running = false;
            s.error = err;
        }
        dw_core::events::emit("backup", json!({}));
    });
}

/// The settings file, with the changes of the last instant written first (they are coalesced: dw_core::settings).
fn settings_file() -> PathBuf {
    dw_core::settings::flush();
    match dw_core::paths::profile_dir() {
        Some(p) => p.join("settings.json"),
        None => dw_core::paths::data("").join("settings.json"),
    }
}

fn files_of(dir: &Path) -> Vec<String> {
    fn walk(root: &Path, d: &Path, out: &mut Vec<String>) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        for e in rd.filter_map(|e| e.ok()) {
            let p = e.path();
            let Ok(m) = std::fs::symlink_metadata(&p) else { continue };
            if m.file_type().is_symlink() {
                continue;
            }
            if m.is_dir() {
                walk(root, &p, out);
            } else if let Ok(rel) = p.strip_prefix(root) {
                let rel = rel.to_string_lossy().replace('\\', "/");
                let top = rel.split('/').next().unwrap_or("");
                if !LEFT_OUT.contains(&top) && !REMADE.iter().any(|d| rel.starts_with(d)) && !rel.ends_with(".lock") && rel != "settings.json" && !holds_credentials(&rel) {
                    out.push(rel);
                }
            }
        }
    }
    let mut out = vec![];
    walk(dir, dir, &mut out);
    out.sort();
    out
}

// A model in the shared copy: left as it is when it has the source's size and time; otherwise copied again beside it,
// then put in its place (a copy cut short never replaces the good one), with the source's time.
fn keep_model(src: &Path, dst: &Path) -> bool {
    let (Ok(s), d) = (std::fs::metadata(src), std::fs::metadata(dst)) else { return false };
    if let Ok(d) = d {
        if d.len() == s.len() {
            if let (Ok(a), Ok(b)) = (d.modified(), s.modified()) {
                let diff = a.duration_since(b).or_else(|_| b.duration_since(a)).unwrap_or_default();
                if diff.as_millis() < 2000 {
                    return true;
                }
            }
        }
    }
    let _ = private_dir(dst.parent().unwrap_or(Path::new(".")));
    let part = PathBuf::from(format!("{}.partiel", dst.display()));
    let _ = std::fs::remove_file(&part);
    if std::fs::copy(src, &part).is_err() {
        return false;
    }
    private_file(&part);
    if let Ok(t) = s.modified() {
        if let Ok(f) = std::fs::File::options().write(true).open(&part) {
            let _ = f.set_modified(t);
        }
    }
    let _ = std::fs::remove_file(dst);
    std::fs::rename(&part, dst).is_ok()
}

fn copy_database(src: &Path, dst: &Path) -> bool {
    let ok = (|| -> rusqlite::Result<()> {
        let db = rusqlite::Connection::open_with_flags(src, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        db.busy_timeout(std::time::Duration::from_secs(10))?;
        db.execute("VACUUM INTO ?1", [dst.to_string_lossy().as_ref()])?;
        Ok(())
    })()
    .is_ok();
    if ok {
        return true;
    }
    let _ = std::fs::remove_file(dst);
    if std::fs::copy(src, dst).is_err() {
        return false;
    }
    for s in ["-wal", "-shm"] {
        let a = PathBuf::from(format!("{}{s}", src.display()));
        if a.exists() {
            let _ = std::fs::copy(&a, format!("{}{s}", dst.display()));
        }
    }
    true
}

// The settings without any credential (Deepwater Mark II, 2.5.0: the Myfxbook sign-in; now every secret preference,
// the API keys included).
fn save_settings(settings: &Path, to: &Path) -> bool {
    let mut v: Value = match std::fs::read(settings) {
        Ok(b) => serde_json::from_slice(&b).unwrap_or(Value::Object(Default::default())),
        Err(_) => Value::Object(Default::default()), // none yet: an empty copy
    };
    if let Some(o) = v.as_object_mut() {
        o.retain(|k, _| !dw_core::settings::is_secret(k));
    }
    dw_core::paths::write_atomic_private(&to.join("reglages.json"), &serde_json::to_vec_pretty(&v).unwrap_or_default()).is_ok()
}

/// The work itself, off the async runtime: copies, checks, removes the copies too old. Empty: done.
pub fn run(data_dir: &Path, settings: &Path, folder: &Path, day: NaiveDate, keep: usize) -> String {
    let name = day.format("%Y-%m-%d").to_string();
    let part = folder.join(format!("{name}.partiel"));
    let to = folder.join(&name);
    let _ = std::fs::remove_dir_all(&part);
    let cant_write = || trf("backup", "The folder %1 cannot be written.", &[&folder.display().to_string()]);
    if !private_dir(folder) {
        return cant_write();
    }
    // the copies an older version made readable by others (0755): the folder closes them all
    dw_core::paths::make_private(folder);
    if !private_dir(&part) || !private_dir(&part.join("donnees")) {
        return cant_write();
    }
    if !save_settings(settings, &part) {
        let _ = std::fs::remove_dir_all(&part);
        return tr("backup", "The settings could not be copied.");
    }
    let (mut n, mut models, mut bytes) = (0usize, 0usize, 0u64);
    let files = files_of(data_dir);
    for rel in &files {
        let base = rel.trim_end_matches("-wal").trim_end_matches("-shm").trim_end_matches("-journal");
        if base != rel && files.iter().any(|f| f == base) {
            continue; // in its database's copy
        }
        let src = data_dir.join(rel);
        if rel.split('/').next() == Some(MODELS) {
            let sub = rel.splitn(2, '/').nth(1).unwrap_or("");
            if !keep_model(&src, &folder.join(MODELS_COPY).join(sub)) {
                if !src.exists() {
                    continue;
                }
                let _ = std::fs::remove_dir_all(&part);
                return trf("backup", "%1 could not be copied.", &[rel]);
            }
            models += 1;
            continue;
        }
        let dst = part.join("donnees").join(rel);
        let _ = private_dir(dst.parent().unwrap());
        let ok = if rel.ends_with(".sqlite") { copy_database(&src, &dst) } else { std::fs::copy(&src, &dst).is_ok() };
        if ok {
            private_file(&dst);
            for s in ["-wal", "-shm"] {
                private_file(Path::new(&format!("{}{s}", dst.display())));
            }
        }
        if !ok {
            if !src.exists() {
                continue; // removed meanwhile
            }
            let _ = std::fs::remove_dir_all(&part);
            return trf("backup", "%1 could not be copied.", &[rel]);
        }
        n += 1;
        bytes += std::fs::metadata(&dst).map(|m| m.len()).unwrap_or(0);
    }
    let mut lines = vec![
        trf("backup", "Deepwater's settings and records on %1: %2 files, %3 KB.", &[&name, &n.to_string(), &(bytes / 1024).to_string()]),
        trf("backup", "To put them back: 1. quit Deepwater; 2. copy reglages.json into %1 under the name settings.json (the settings); 3. copy what is in the folder donnees into %1.",
            &[&data_dir.display().to_string()]),
        tr("backup", "Your API keys, your own data feed keys (charts/feeds.json) and your Myfxbook sign-in are not in the copy: after putting it back, enter them again if they are missing."),
    ];
    if models > 0 {
        lines.push(trf("backup", "The models are in the folder modeles, beside the days, copied again only when they change. To put them back, copy what is in it into %1.",
            &[&data_dir.join(MODELS).display().to_string()]));
    }
    if dw_core::paths::write_atomic_private(&part.join("LISEZ-MOI.txt"), format!("{}\r\n", lines.join("\r\n")).as_bytes()).is_err() {
        let _ = std::fs::remove_dir_all(&part);
        return cant_write();
    }
    let _ = std::fs::remove_dir_all(&to); // today's earlier copy
    if std::fs::rename(&part, &to).is_err() {
        return cant_write();
    }
    // the copies too old: only folders this service named
    let mut days: Vec<String> = std::fs::read_dir(folder)
        .map(|rd| rd.filter_map(|e| e.ok()).filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| is_day(n)).collect())
        .unwrap_or_default();
    days.sort();
    while days.len() > keep {
        let d = days.remove(0);
        let _ = std::fs::remove_dir_all(folder.join(d));
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copies_and_keeps_fourteen() {
        crate::test_profile();
        let base = std::env::temp_dir().join(format!("dw-backup-test-{}", std::process::id()));
        let data = base.join("data");
        let out = base.join("saves");
        std::fs::create_dir_all(data.join("account")).unwrap();
        std::fs::create_dir_all(data.join("cache")).unwrap();
        std::fs::write(data.join("account/journal.json"), b"{}").unwrap();
        std::fs::write(data.join("cache/x.bin"), b"x").unwrap();
        let settings = base.join("settings.json");
        std::fs::write(&settings, br#"{"ui.theme":"ember","positioning.myfxbookSession":"secret","positioning.myfxbookEmail":"secret@x",
            "keys.fred":"secretkey","secret.thing":"secret"}"#).unwrap();
        std::fs::create_dir_all(data.join("charts")).unwrap();
        std::fs::write(data.join("charts/feeds.json"), br#"{"polygon":{"apiKey":"secret"}}"#).unwrap();
        std::fs::write(data.join("charts/alerts.json"), b"[]").unwrap();
        std::fs::write(data.join("charts/api-token"), b"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef").unwrap();
        std::fs::create_dir_all(data.join("ai/env-1")).unwrap();
        std::fs::write(data.join("ai/env-1/mcp.json"), b"{\"token\":\"secret\"}").unwrap();
        for d in 1..=16 {
            let day = NaiveDate::from_ymd_opt(2026, 11, d).unwrap();
            assert_eq!(run(&data, &settings, &out, day, 14), "");
        }
        let days: Vec<_> = std::fs::read_dir(&out).unwrap().filter_map(|e| e.ok()).collect();
        assert_eq!(days.len(), 14);
        let last = out.join("2026-11-16");
        assert!(last.join("donnees/account/journal.json").exists());
        assert!(!last.join("donnees/cache").exists());
        let r = std::fs::read_to_string(last.join("reglages.json")).unwrap();
        assert!(r.contains("ember") && !r.contains("secret"), "{r}");
        // no file holding credentials, the user's records still there
        assert!(last.join("donnees/charts/alerts.json").exists());
        assert!(!last.join("donnees/charts/feeds.json").exists());
        assert!(!last.join("donnees/charts/api-token").exists());
        assert!(!last.join("donnees/ai/env-1/mcp.json").exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&out), 0o700);
            assert_eq!(mode(&last), 0o700);
            assert_eq!(mode(&last.join("donnees/account")), 0o700);
            assert_eq!(mode(&last.join("donnees/account/journal.json")), 0o600);
            assert_eq!(mode(&last.join("reglages.json")), 0o600);
            assert_eq!(mode(&last.join("LISEZ-MOI.txt")), 0o600);
        }
        let _ = std::fs::remove_dir_all(&base);
    }
}
