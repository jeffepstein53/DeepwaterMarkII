//! Live, read-only sync with MT4 / MT5 / cTrader (the Qt app's src/account/BridgeSync). A small EA / cBot (sources in
//! resources/account/bridge) runs in the user's terminal and rewrites "Deepwater_<platform>_<login>.csv" in a folder
//! the app watches (MetaTrader: the terminals' Common/Files folder; cTrader: Documents/Deepwater). No password, no broker
//! API: the file only lists closed trades. Each file feeds one journal account (created on first sight).
//!
//! The folder is watched from launch while one is set (settings key `account.bridge.folder`, the Qt app's): a change in
//! it (the system's file events: FSEvents, inotify, ReadDirectoryChangesW, kqueue) starts a scan 700 ms later, so a file
//! the EA is still rewriting is read once complete; the delay is not restarted by later changes (another program
//! writing there more often than every 700 ms would otherwise postpone the scan for ever). A file is read again only
//! when its modification time changes. Where the system has no file events for that folder, it is listed every 2 s.
use crate::importers::import_data;
use crate::journal::{journal, Account};
use chrono::{DateTime, Utc};
use dw_core::i18n::{tr, trf};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::json;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::SystemTime;

#[derive(Clone, Copy, PartialEq, Debug)]
enum St {
    Off,
    NotFound,
    Watching,
    Synced,
}

struct Bridge {
    folder: String,
    st: St,
    arg: String,
    added: usize,
    last: Option<DateTime<Utc>>,
    seen: HashMap<PathBuf, SystemTime>,
    generation: u64,
    /// the folder's watcher (None: polled) and whether a scan is already due (the 700 ms single shot)
    watcher: Option<::notify::RecommendedWatcher>,
    armed: bool,
}

fn state() -> &'static Mutex<Bridge> {
    static B: OnceLock<Mutex<Bridge>> = OnceLock::new();
    B.get_or_init(|| Mutex::new(Bridge { folder: String::new(), st: St::Off, arg: String::new(), added: 0, last: None, seen: HashMap::new(), generation: 0, watcher: None, armed: false }))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeStatus {
    pub folder: String,
    pub status: String,
    pub last_sync: Option<i64>,
    pub candidates: Vec<String>,
}

pub fn status() -> BridgeStatus {
    let b = state().lock();
    let text = match b.st {
        St::Off => tr("account", "Live sync off"),
        St::NotFound => trf("account", "Folder not found: %1", &[&b.arg]),
        St::Watching => trf("account", "Watching %1", &[&b.arg]),
        St::Synced => {
            let f = if b.added == 1 { "Synced %1 · %2 new trade" } else { "Synced %1 · %2 new trades" };
            trf("account", f, &[&b.arg, &b.added.to_string()])
        }
    };
    BridgeStatus { folder: b.folder.clone(), status: text, last_sync: b.last.map(|t| t.timestamp_millis()), candidates: candidate_folders() }
}

fn notify() {
    dw_core::events::emit("account.bridge", json!({}));
}

/// From launch: resumes the folder saved by the user.
pub fn start() {
    let saved = dw_core::settings::string("account.bridge.folder", "");
    if !saved.is_empty() {
        set_folder(&saved);
    }
}

/// Empty: stop watching (saved under account.bridge.folder).
pub fn set_folder(dir: &str) {
    // the previous watcher ends outside the lock: its event thread may be waiting for it
    let old = state().lock().watcher.take();
    drop(old);
    let gen = {
        let mut b = state().lock();
        b.folder = dir.to_string();
        b.seen.clear();
        b.generation += 1;
        dw_core::settings::set_value("account.bridge.folder", json!(dir));
        if dir.is_empty() {
            b.st = St::Off;
            drop(b);
            notify();
            return;
        }
        if !Path::new(dir).is_dir() {
            b.st = St::NotFound;
            b.arg = dir.to_string();
            drop(b);
            notify();
            return;
        }
        b.st = St::Watching;
        b.arg = dir.to_string();
        b.generation
    };
    notify();
    if let Ok(rt) = tokio::runtime::Handle::try_current() {
        let watcher = watch(&rt, dir, gen);
        let polled = watcher.is_none();
        {
            let mut b = state().lock();
            if b.generation == gen {
                b.watcher = watcher;
            }
        }
        rt.spawn(async move {
            loop {
                if state().lock().generation != gen {
                    return;
                }
                let _ = tokio::task::spawn_blocking(scan).await;
                if !polled {
                    return; // the watcher's events start the next scans
                }
                tokio::time::sleep(std::time::Duration::from_millis(2000)).await;
            }
        });
    } else {
        scan();
    }
}

/// The folder's watcher: any change in it starts a scan 700 ms later (None: no file events here, it is polled).
fn watch(rt: &tokio::runtime::Handle, dir: &str, gen: u64) -> Option<::notify::RecommendedWatcher> {
    use ::notify::Watcher;
    let rt = rt.clone();
    let mut w = ::notify::recommended_watcher(move |res: ::notify::Result<::notify::Event>| {
        // a change only (created, written, renamed, removed), as QFileSystemWatcher::directoryChanged: reading the
        // folder (our own scan lists it) is an access event on some systems and must not start another scan
        if let Ok(e) = res {
            if !matches!(e.kind, ::notify::EventKind::Access(_)) {
                kick(&rt, gen);
            }
        }
    })
    .map_err(|e| log::warn!("[account] bridge folder not watched ({e}): listed every 2 s"))
    .ok()?;
    w.watch(Path::new(dir), ::notify::RecursiveMode::NonRecursive)
        .map_err(|e| log::warn!("[account] bridge folder not watched ({e}): listed every 2 s"))
        .ok()?;
    Some(w)
}

/// A change in the folder: one scan 700 ms later (the Qt app's single-shot debounce, not restarted by later changes).
fn kick(rt: &tokio::runtime::Handle, gen: u64) {
    {
        let mut b = state().lock();
        if b.generation != gen || b.armed {
            return;
        }
        b.armed = true;
    }
    rt.spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(700)).await;
        {
            let mut b = state().lock();
            b.armed = false;
            if b.generation != gen {
                return;
            }
        }
        let _ = tokio::task::spawn_blocking(scan).await;
    });
}

fn scan() {
    let folder = state().lock().folder.clone();
    if folder.is_empty() {
        return;
    }
    let Ok(rd) = std::fs::read_dir(&folder) else { return };
    let mut files: Vec<PathBuf> = rd
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            let n = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            n.starts_with("Deepwater_") && n.ends_with(".csv")
        })
        .collect();
    files.sort();
    for p in files {
        // any program can write the watched folder: a regular file only (no link, no FIFO), at most 64 MB
        let Ok(meta) = std::fs::symlink_metadata(&p) else { continue };
        if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > 64 << 20 {
            continue;
        }
        let Ok(modified) = meta.modified() else { continue };
        {
            let mut b = state().lock();
            if b.seen.get(&p) == Some(&modified) {
                continue;
            }
            b.seen.insert(p.clone(), modified);
        }
        read_file(&p);
    }
}

fn read_file(path: &Path) {
    let Ok(bytes) = std::fs::read(path) else { return };
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let r = import_data(&bytes, &name, 0);
    if r.format != "Deepwater bridge" || r.login.is_empty() {
        return;
    }
    let added = {
        let mut j = journal().lock();
        if j.bridge_file_ignored(&name) {
            return; // its account was removed by the user (A11)
        }
        let mut id = j.accounts.iter().find(|a| a.bridge_file == name).map(|a| a.id.clone()).unwrap_or_default();
        if id.is_empty() {
            let mut a = Account {
                name: format!("{} {}", if r.platform.is_empty() { "Bridge" } else { &r.platform }, r.login),
                platform: r.platform.clone(),
                login: r.login.clone(),
                broker: r.broker.clone(),
                currency: if r.currency.is_empty() { "USD".into() } else { r.currency.clone() },
                balance: if r.deposits.is_finite() && r.deposits > 0.0 { r.deposits } else { 0.0 }, // 0: unknown, % shown as "—"
                bridge_file: name.clone(),
                ..Default::default()
            };
            if !r.broker.is_empty() {
                a.name += &format!(" · {}", r.broker);
            }
            let cur = j.current.clone();
            id = j.add_account(a);
            if !cur.is_empty() {
                j.set_current(&cur); // a new bridge account does not steal the selection
            }
        } else if let Some(cur) = j.account(&id).cloned() {
            // the file's deposits follow new deposits, but never replace a balance the user typed, nor become 0 (A11)
            if !cur.balance_by_user && r.deposits.is_finite() && r.deposits > 0.0 && cur.balance != r.deposits {
                let mut a = cur;
                a.balance = r.deposits;
                j.update_account(&a);
            }
        }
        // a file whose times were converted with a verified offset also corrects trades synced earlier with a wrong one (A1)
        j.add_trades(&id, &r.trades, true, if r.times_verified { 90 * 60 } else { -1 }).0
    };
    {
        let mut b = state().lock();
        b.last = Some(Utc::now());
        b.st = St::Synced;
        b.arg = name;
        b.added = added;
    }
    dw_core::events::emit("account.synced", json!({ "added": added }));
    notify();
}

/// Folders where the terminals usually keep Common/Files (existing ones only).
pub fn candidate_folders() -> Vec<String> {
    let mut out: Vec<PathBuf> = vec![];
    let home = dirs::home_dir().unwrap_or_default();
    if cfg!(windows) {
        if let Some(app) = std::env::var_os("APPDATA") {
            out.push(PathBuf::from(app).join("MetaQuotes/Terminal/Common/Files"));
        }
    } else {
        // MetaTrader for macOS runs in Wine: one prefix per terminal build.
        for app in ["net.metaquotes.wine.metatrader5", "net.metaquotes.wine.metatrader4", "com.metaquotes.metatrader5"] {
            let base = home.join("Library/Application Support").join(app).join("drive_c/users");
            if let Ok(rd) = std::fs::read_dir(&base) {
                let mut users: Vec<PathBuf> = rd.filter_map(|e| e.ok()).filter(|e| e.path().is_dir()).map(|e| e.path()).collect();
                users.sort();
                for u in users {
                    out.push(u.join("AppData/Roaming/MetaQuotes/Terminal/Common/Files"));
                }
            }
        }
    }
    if let Some(docs) = dirs::document_dir() {
        out.push(docs.join("Deepwater"));
    }
    out.into_iter().filter(|p| p.is_dir()).map(|p| p.display().to_string()).collect()
}

const SOURCES: [(&str, &str); 4] = [
    ("DeepwaterBridge.mq4", include_str!("../../../../../resources/account/bridge/DeepwaterBridge.mq4")),
    ("DeepwaterBridge.mq5", include_str!("../../../../../resources/account/bridge/DeepwaterBridge.mq5")),
    ("DeepwaterBridge.cs", include_str!("../../../../../resources/account/bridge/DeepwaterBridge.cs")),
    ("README.txt", include_str!("../../../../../resources/account/bridge/README.txt")),
];

/// Writes the EA / cBot sources into dir; returns the files written.
pub fn export_sources(dir: &Path) -> Vec<String> {
    let _ = std::fs::create_dir_all(dir);
    let mut written = vec![];
    for (n, text) in SOURCES {
        let dst = dir.join(n);
        let _ = std::fs::remove_file(&dst);
        if std::fs::write(&dst, text).is_ok() {
            written.push(dst.display().to_string());
        }
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;
    // a file the EA writes into the watched folder is read about 700 ms later, from the folder's file events
    #[tokio::test(flavor = "multi_thread")]
    async fn watched_folder_reads_a_new_file() {
        crate::test_profile();
        let dir = std::env::temp_dir().join(format!("dw-bridge-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir_s = dir.to_string_lossy().to_string();
        set_folder(&dir_s);
        // the folder's own creation can still reach the watcher just after it starts (FSEvents delivers late): its
        // scan, 700 ms later, must be over before the timed change
        let t = std::time::Instant::now();
        while (state().lock().armed || t.elapsed() < std::time::Duration::from_millis(300)) && t.elapsed() < std::time::Duration::from_secs(3) {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        assert!(!state().lock().armed, "no scan pending before the change");
        assert!(state().lock().watcher.is_some(), "the folder has a watcher");
        assert_eq!(state().lock().st, St::Watching);
        let txt = "# Deepwater bridge\n#platform=MT5;login=7654321;currency=eur;broker=Demo;deposits=5000;times=verified\nticket;symbol;side;lots;open_utc;open_price;close_utc;close_price;sl;tp;commission;swap;profit;comment\n\
                   42;EURUSD;buy;0.10;1763280000;1.08;1763283600;1.09;0;0;-0.7;0;100;hello\n";
        let tmp = dir.join("Deepwater_MT5_7654321.tmp");
        // the delay counts from the folder's first change (the .tmp written: inotify reports it at once on Linux)
        let t0 = std::time::Instant::now();
        std::fs::write(&tmp, txt).unwrap();
        std::fs::rename(&tmp, dir.join("Deepwater_MT5_7654321.csv")).unwrap();
        while state().lock().st != St::Synced && t0.elapsed() < std::time::Duration::from_secs(5) {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        let took = t0.elapsed();
        assert_eq!(state().lock().st, St::Synced, "read after a change in the folder");
        assert!(took >= std::time::Duration::from_millis(600), "the 700 ms delay: {took:?}");
        assert!(journal().lock().accounts.iter().any(|a| a.bridge_file == "Deepwater_MT5_7654321.csv"));
        set_folder("");
        assert!(state().lock().watcher.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
