//! App preferences, one JSON object in `<data>/settings.json` (keys with dots: `ui.theme`, `keys.fred`,
//! `<tab>.<page>.<name>`).
//!
//! First run: the Qt app's preferences are imported once (macOS: `~/Library/Preferences/com.deepwater-terminal.Deepwater.plist`;
//! Windows: the registry key `HKCU\Software\deepwater-terminal\Deepwater`; Linux: `~/.config/deepwater-terminal/Deepwater.conf`;
//! see qt_prefs.rs), so a user keeps theme, language, keys, layouts.
//!
//! Writes are coalesced: a change is in memory (and announced by the event `settings` = `{key, value}`) at once, and the
//! file is written by one writer thread ~250 ms after the last change, outside the lock ([`flush`] writes it now; the
//! quit path calls it). Loading a preset (35 keys) is then one write, not 35 of the whole file under the lock that every
//! network request also takes (sources' disabled hosts).
//!
//! The background daemon (`Deepwater --daemon`, crates/dw-daemon) reads them and never writes: [`set_read_only`] keeps
//! its changes in memory, so a preference the user sets in the app is never overwritten by the daemon's older copy.
//!
//! Test runs set `DW_PROFILE=<dir>`: reads and writes use `<dir>/settings.json` only; the one exception is API keys
//! (`keys.*`), read (never written) from the user's own store. Sessions and other state are never borrowed.
use parking_lot::Mutex;
use serde_json::{Map, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

static READ_ONLY: AtomicBool = AtomicBool::new(false);

/// From now on nothing is written to settings.json (the daemon): changes stay in this process's memory.
pub fn set_read_only() {
    READ_ONLY.store(true, Ordering::SeqCst);
}

struct Store {
    file: PathBuf,
    values: Map<String, Value>,
    /// Changed since the file was last written.
    dirty: bool,
    /// The file is there but could not be read (no permission, a file locked by another program, an I/O error): this
    /// session starts from the defaults and never writes over it, so the user's preferences and keys are not lost.
    unreadable: bool,
}

impl Store {
    /// The store this process writes: a settings file that is there but cannot be read as a map (a write cut by a crash
    /// or a power loss, an edit by hand gone wrong) is set aside as `settings.json.corrupt-<time>` and said in the log,
    /// not overwritten by the next change with the near-empty map the app starts from.
    fn load_own(file: PathBuf) -> Store {
        // a read refused for a moment (Windows: a backup or sync program holding the file) is tried again
        let mut read = std::fs::read(&file);
        for _ in 0..4 {
            match &read {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    std::thread::sleep(std::time::Duration::from_millis(250));
                    read = std::fs::read(&file);
                }
                _ => break,
            }
        }
        if let Err(e) = &read {
            if e.kind() != std::io::ErrorKind::NotFound {
                log::error!("[settings] {} cannot be read ({e}): the defaults are used and the file is left as it is", file.display());
                return Store { file, values: Map::new(), dirty: false, unreadable: true };
            }
        }
        if let Ok(b) = read {
            let ok = serde_json::from_slice::<Value>(&b).ok().is_some_and(|v| v.is_object());
            if !ok {
                let aside = file.with_extension(format!("json.corrupt-{}", chrono::Utc::now().format("%Y%m%d-%H%M%S")));
                match std::fs::rename(&file, &aside) {
                    Ok(()) => log::error!("[settings] {} could not be read: set aside as {}, starting from the defaults", file.display(), aside.display()),
                    Err(e) => log::error!("[settings] {} could not be read, nor set aside ({e})", file.display()),
                }
            }
        }
        Store::load(file)
    }
    fn load(file: PathBuf) -> Store {
        let values = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        Store { file, values, dirty: false, unreadable: false }
    }
    fn save(&self) {
        if READ_ONLY.load(Ordering::SeqCst) || self.unreadable {
            return;
        }
        // the map itself (the same text as the Value::Object of it), not a copy of every preference per write
        let bytes = serde_json::to_vec_pretty(&self.values).unwrap_or_default();
        // the API keys are in it: owner only (0600 on Unix) from the file's creation
        if let Err(e) = crate::paths::write_atomic_private(&self.file, &bytes) {
            log::warn!("[settings] cannot write {}: {e}", self.file.display());
        }
    }
}

fn user_file() -> PathBuf {
    crate::paths::data("").join("settings.json")
}

fn store() -> &'static Mutex<Store> {
    static S: OnceLock<Mutex<Store>> = OnceLock::new();
    S.get_or_init(|| {
        if let Some(p) = crate::paths::profile_dir() {
            let _ = crate::paths::create_private_dir_all(&p);
            let file = p.join("settings.json");
            crate::paths::make_private(&file);
            return Mutex::new(Store::load_own(file));
        }
        let file = user_file();
        // a file an older version wrote readable by others (0644): owner only from now on
        crate::paths::make_private(&file);
        let fresh = !file.exists();
        let mut s = Store::load_own(file);
        if fresh {
            let imported = import_qt();
            if !imported.is_empty() {
                log::info!("[settings] imported {} preferences from the Qt app", imported.len());
                s.values = imported;
                s.save();
            }
        }
        Mutex::new(s)
    })
}

/// The user's own store, read only, for a test profile's `keys.*`.
fn user_keys() -> &'static Map<String, Value> {
    static K: OnceLock<Map<String, Value>> = OnceLock::new();
    K.get_or_init(|| {
        let mut m = Store::load(user_file()).values;
        if m.is_empty() {
            m = import_qt();
        }
        m.retain(|k, _| k.starts_with("keys."));
        m
    })
}

pub fn is_test_profile() -> bool {
    crate::paths::profile_dir().is_some()
}

/// A key removed in a test profile (the Qt app's `__removed/<key>`): it no longer falls back to the user's store.
const REMOVED: &str = "__removed.";

pub fn value(key: &str) -> Option<Value> {
    {
        let s = store().lock();
        if let Some(v) = s.values.get(key) {
            return Some(v.clone());
        }
        if s.values.contains_key(&format!("{REMOVED}{key}")) {
            return None;
        }
    }
    if is_test_profile() && key.starts_with("keys.") {
        return user_keys().get(key).cloned();
    }
    None
}

pub fn string(key: &str, def: &str) -> String {
    match value(key) {
        Some(Value::String(s)) => s,
        Some(Value::Null) | None => def.to_string(),
        Some(v) => v.to_string(),
    }
}
pub fn bool(key: &str, def: bool) -> bool {
    match value(key) {
        Some(Value::Bool(b)) => b,
        Some(Value::String(s)) => s == "true" || s == "1",
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0) != 0.0,
        _ => def,
    }
}
pub fn f64(key: &str, def: f64) -> f64 {
    match value(key) {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(def),
        Some(Value::String(s)) => s.parse().unwrap_or(def),
        _ => def,
    }
}
pub fn string_list(key: &str) -> Vec<String> {
    match value(key) {
        Some(Value::Array(a)) => a.into_iter().filter_map(|v| v.as_str().map(str::to_string)).collect(),
        Some(Value::String(s)) if !s.is_empty() => vec![s],
        _ => vec![],
    }
}

/// The file written soon (by the writer thread, after a quiet 250 ms).
fn schedule_write() {
    static TX: OnceLock<std::sync::mpsc::Sender<()>> = OnceLock::new();
    let tx = TX.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let spawned = std::thread::Builder::new().name("dw-settings".into()).spawn(move || {
            while rx.recv().is_ok() {
                // a burst of changes (a preset, a slider) is one write
                loop {
                    std::thread::sleep(std::time::Duration::from_millis(250));
                    if rx.try_recv().is_err() {
                        break;
                    }
                    while rx.try_recv().is_ok() {}
                }
                flush();
            }
        });
        if let Err(e) = spawned {
            log::warn!("[settings] no writer thread ({e}): changes are written as they come");
        }
        tx
    });
    if tx.send(()).is_err() {
        flush();
    }
}

/// Writes the changes not written yet, now (the quit path; a backup about to copy the file).
pub fn flush() {
    if READ_ONLY.load(Ordering::SeqCst) {
        return;
    }
    // one writer at a time (the thread and a quit), so an older text never lands after a newer one
    static WRITING: Mutex<()> = Mutex::new(());
    let _w = WRITING.lock();
    let (file, bytes) = {
        let mut s = store().lock();
        if !s.dirty || s.unreadable {
            return;
        }
        s.dirty = false;
        // the map itself (the same text as the Value::Object of it), not a copy of every preference per write
        (s.file.clone(), serde_json::to_vec_pretty(&s.values).unwrap_or_default())
    };
    // outside the lock: readers and setters never wait for the disk
    if let Err(e) = crate::paths::write_atomic_private(&file, &bytes) {
        log::warn!("[settings] cannot write {}: {e} (tried again in 5 s)", file.display());
        store().lock().dirty = true;
        // tried again a little later, not only at the next change or at quit (Windows: a program holding the file)
        let _ = std::thread::Builder::new().name("dw-settings-retry".into()).spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(5));
            schedule_write();
        });
    }
}

/// The event announcing a change, with the new value (none for a secret: the interface never reads those).
fn announce(key: &str) {
    let mut p = serde_json::json!({ "key": key });
    if !is_secret(key) {
        p["value"] = value(key).unwrap_or(Value::Null);
    }
    crate::events::emit("settings", p);
}

/// Puts a value in the map; whether the stored value changed (a removal marker dropped makes it dirty only).
fn put(s: &mut Store, key: &str, v: Value) -> bool {
    if s.values.remove(&format!("{REMOVED}{key}")).is_some() {
        s.dirty = true;
    }
    if s.values.get(key) == Some(&v) {
        return false;
    }
    s.values.insert(key.to_string(), v);
    s.dirty = true;
    true
}

/// Takes a key out of the map (a test profile keeps a marker: no fallback to the user's key); whether anything changed.
fn take(s: &mut Store, key: &str) -> bool {
    let mut changed = s.values.remove(key).is_some();
    if is_test_profile() {
        changed |= s.values.insert(format!("{REMOVED}{key}"), Value::Bool(true)).is_none();
    }
    s.dirty |= changed;
    changed
}

pub fn set_value(key: &str, v: Value) {
    let (changed, dirty) = {
        let mut s = store().lock();
        let c = put(&mut s, key, v);
        (c, s.dirty)
    };
    if dirty {
        schedule_write();
    }
    if changed {
        announce(key);
    }
}

/// Several preferences at once (a preset): a null value removes the key. One write; one event per key changed.
pub fn set_many(values: Map<String, Value>) {
    let (changed, dirty) = {
        let mut s = store().lock();
        let mut changed = vec![];
        for (k, v) in values {
            let c = if v.is_null() { take(&mut s, &k) } else { put(&mut s, &k, v) };
            if c {
                changed.push(k);
            }
        }
        (changed, s.dirty)
    };
    if dirty {
        schedule_write();
    }
    for k in changed {
        announce(&k);
    }
}

/// Removes a preference. In a test profile a removed `keys.*` stays removed (no fallback to the user's key).
pub fn remove(key: &str) {
    let changed = take(&mut store().lock(), key);
    if changed {
        schedule_write();
        announce(key);
    }
}

pub fn contains(key: &str) -> bool {
    value(key).is_some()
}

/// The preferences that are credentials, the one list of them: API keys (`keys.*`), secrets (`secret.*`) and the
/// Myfxbook sign-in (address and session, written with [`set_secret_value`] by dw-positioning). They are never read
/// back by the interface (`settings.get`, `settings.snapshot`), never changed through its generic `settings.set` /
/// `settings.remove` (each has its own method: `sources.setKey`, the Myfxbook sign-in and sign-out), and never copied
/// into a backup.
pub fn is_secret(key: &str) -> bool {
    const EXACT: [&str; 2] = ["positioning.myfxbookEmail", "positioning.myfxbookSession"];
    let key = key.strip_prefix(REMOVED).unwrap_or(key);
    key.starts_with("keys.") || key.starts_with("secret.") || EXACT.contains(&key)
}

/// Every preference except keys and secrets (the interface's startup snapshot).
pub fn snapshot() -> Map<String, Value> {
    let mut m = store().lock().values.clone();
    m.retain(|k, _| !is_secret(k) && !k.starts_with(REMOVED));
    m
}

/// API key saved by the user (`keys.<name>`), empty if none. Never log the result.
pub fn api_key(name: &str) -> String {
    string(&format!("keys.{name}"), "").trim().to_string()
}

/// A secret (a password-like value): sealed with the OS when it is written (Windows DPAPI, the Qt app's format
/// `dpapi:<base64>`, so values carried over from it still open); plain elsewhere, like the Qt app. Never log it.
pub fn secret_value(key: &str) -> String {
    let stored = string(key, "");
    if stored.is_empty() {
        return stored;
    }
    let plain = crate::settings::secret::open(&stored);
    if !crate::settings::secret::is_sealed(&stored) && cfg!(windows) {
        set_secret_value(key, &plain);
    }
    plain
}
/// False: Windows could not seal it, nothing is written.
pub fn set_secret_value(key: &str, v: &str) -> bool {
    let s = secret::seal(v);
    if s.is_empty() && !v.is_empty() {
        return false;
    }
    set_value(key, Value::String(s));
    true
}

pub mod secret {
    const MARK: &str = "dpapi:";
    pub fn is_sealed(stored: &str) -> bool {
        stored.starts_with(MARK)
    }
    #[cfg(not(windows))]
    pub fn seal(plain: &str) -> String {
        plain.to_string()
    }
    #[cfg(not(windows))]
    pub fn open(stored: &str) -> String {
        stored.to_string()
    }
    // Windows: DPAPI CryptProtectData / CryptUnprotectData for the current user, with the entropy "Deepwater Mark 4" and
    // CRYPTPROTECT_UI_FORBIDDEN, stored as "dpapi:" + standard base64 (the Qt app's src/core/Secret.cpp), so a value the
    // Qt app sealed opens here and the other way round. Plain on failure to open (empty), nothing written on failure
    // to seal (empty: set_secret_value refuses).
    #[cfg(windows)]
    mod dpapi {
        use std::ffi::c_void;
        #[repr(C)]
        struct DataBlob {
            cb_data: u32,
            pb_data: *mut u8,
        }
        const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;
        #[link(name = "crypt32")]
        extern "system" {
            fn CryptProtectData(input: *const DataBlob, descr: *const u16, entropy: *const DataBlob, reserved: *mut c_void,
                prompt: *mut c_void, flags: u32, out: *mut DataBlob) -> i32;
            fn CryptUnprotectData(input: *const DataBlob, descr: *mut *mut u16, entropy: *const DataBlob, reserved: *mut c_void,
                prompt: *mut c_void, flags: u32, out: *mut DataBlob) -> i32;
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn LocalFree(mem: *mut c_void) -> *mut c_void;
        }
        pub fn crypt(input: &[u8], seal: bool) -> Option<Vec<u8>> {
            let mut salt = b"Deepwater Mark 4".to_vec();
            let src = DataBlob { cb_data: input.len() as u32, pb_data: input.as_ptr() as *mut u8 };
            let key = DataBlob { cb_data: salt.len() as u32, pb_data: salt.as_mut_ptr() };
            let mut out = DataBlob { cb_data: 0, pb_data: std::ptr::null_mut() };
            // SAFETY: the blobs point at live buffers for the call; the output is copied then freed with LocalFree.
            let ok = unsafe {
                if seal {
                    CryptProtectData(&src, std::ptr::null(), &key, std::ptr::null_mut(), std::ptr::null_mut(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
                } else {
                    CryptUnprotectData(&src, std::ptr::null_mut(), &key, std::ptr::null_mut(), std::ptr::null_mut(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
                }
            };
            if ok == 0 || out.pb_data.is_null() {
                return None;
            }
            // SAFETY: out.pb_data holds out.cb_data bytes allocated by DPAPI.
            let r = unsafe {
                let s = std::slice::from_raw_parts_mut(out.pb_data, out.cb_data as usize);
                let v = s.to_vec();
                s.fill(0);
                LocalFree(out.pb_data as *mut c_void);
                v
            };
            Some(r)
        }
        const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        pub fn b64(b: &[u8]) -> String {
            let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
            for c in b.chunks(3) {
                let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
                for i in 0..4 {
                    s.push(if i <= c.len() { T[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
                }
            }
            s
        }
        /// QByteArray::fromBase64: unknown characters skipped, padding optional.
        pub fn unb64(s: &str) -> Vec<u8> {
            let mut out = vec![];
            let (mut acc, mut bits) = (0u32, 0u32);
            for ch in s.bytes() {
                let Some(v) = T.iter().position(|&x| x == ch) else { continue };
                acc = acc << 6 | v as u32;
                bits += 6;
                if bits >= 8 {
                    bits -= 8;
                    out.push((acc >> bits & 0xff) as u8);
                }
            }
            out
        }
    }
    #[cfg(windows)]
    pub fn seal(plain: &str) -> String {
        if plain.is_empty() {
            return String::new();
        }
        dpapi::crypt(plain.as_bytes(), true).map(|c| format!("{MARK}{}", dpapi::b64(&c))).unwrap_or_default()
    }
    #[cfg(windows)]
    pub fn open(stored: &str) -> String {
        let Some(b) = stored.strip_prefix(MARK) else { return stored.to_string() };
        dpapi::crypt(&dpapi::unb64(b), false).map(|v| String::from_utf8_lossy(&v).into_owned()).unwrap_or_default()
    }
}

/// The Qt app's preferences, flattened to dotted keys (qt_prefs: the macOS plist, the Windows registry, the Linux INI).
fn import_qt() -> Map<String, Value> {
    crate::qt_prefs::import()
}

#[cfg(test)]
mod tests {
    // A settings file that cannot be read is set aside, not overwritten by the next change.
    #[test]
    fn a_corrupt_settings_file_is_set_aside() {
        let dir = std::env::temp_dir().join(format!("dw-settings-corrupt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        std::fs::write(&file, b"{\"keys.fred\": \"abc\", \"ui.zo").unwrap(); // cut mid-write
        let s = super::Store::load_own(file.clone());
        assert!(s.values.is_empty());
        assert!(!file.exists());
        let aside: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        assert!(aside.iter().any(|n| n.starts_with("settings.json.corrupt-")), "{aside:?}");
        // a good file is read as it is and stays
        std::fs::write(&file, b"{\"a\": 1}").unwrap();
        assert_eq!(super::Store::load_own(file.clone()).values.get("a"), Some(&serde_json::json!(1)));
        assert!(file.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    // A key removed in a test profile stays removed (the Qt app's __removed/ marker): no fallback to the user's store.
    #[test]
    fn removed_key_stays_removed_in_a_test_profile() {
        assert!(super::is_test_profile());
        super::set_value("keys.dwtestremoved", serde_json::json!("abc"));
        assert_eq!(super::api_key("dwtestremoved"), "abc");
        super::remove("keys.dwtestremoved");
        assert_eq!(super::value("keys.dwtestremoved"), None);
        assert!(!super::snapshot().keys().any(|k| k.starts_with("__removed.")));
        super::set_value("keys.dwtestremoved", serde_json::json!("def"));
        assert_eq!(super::api_key("dwtestremoved"), "def");
    }

    // The credentials are one list: API keys, secrets and the Myfxbook sign-in; nothing else (a page's own setting).
    #[test]
    fn secrets_are_left_out_of_the_snapshot() {
        for k in ["keys.fred", "secret.x", "positioning.myfxbookEmail", "positioning.myfxbookSession", "__removed.keys.fred"] {
            assert!(super::is_secret(k), "{k}");
        }
        for k in ["ui.theme", "positioning.myfxbookLastRequest", "sessions.day", "ai.maxTokens", "liquidity.sessions", "keysets"] {
            assert!(!super::is_secret(k), "{k}");
        }
        super::set_value("positioning.myfxbookSession", serde_json::json!("dwtest-session"));
        super::set_value("dwtest.visible", serde_json::json!(1));
        let snap = super::snapshot();
        assert!(snap.contains_key("dwtest.visible"));
        assert!(!snap.keys().any(|k| super::is_secret(k)));
    }

    // a change is in memory at once and on disk after flush (or the writer thread's quiet 250 ms); several at once
    // (a preset) land together, a null removing its key
    #[test]
    fn writes_are_coalesced_and_flushed() {
        super::set_value("dwtest.coalesce.a", serde_json::json!(1));
        let mut m = serde_json::Map::new();
        m.insert("dwtest.coalesce.b".into(), serde_json::json!([1, 2]));
        m.insert("dwtest.coalesce.a".into(), serde_json::Value::Null);
        super::set_many(m);
        assert_eq!(super::value("dwtest.coalesce.b"), Some(serde_json::json!([1, 2])));
        assert_eq!(super::value("dwtest.coalesce.a"), None);
        super::flush();
        let file = super::store().lock().file.clone();
        let on_disk: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(on_disk["dwtest.coalesce.b"], serde_json::json!([1, 2]));
        assert!(on_disk.get("dwtest.coalesce.a").is_none());
        assert!(!super::store().lock().dirty);
        super::remove("dwtest.coalesce.b");
        super::flush();
    }

    // settings.json holds the keys: owner only (0600) from its creation, and an older file readable by others is tightened.
    #[cfg(unix)]
    #[test]
    fn settings_file_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        super::set_value("keys.dwtestmode", serde_json::json!("k"));
        super::flush();
        let file = super::store().lock().file.clone();
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        let dir = std::env::temp_dir().join(format!("dw-settings-mode-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        crate::paths::create_private_dir_all(&dir.join("a/b")).unwrap();
        assert_eq!(std::fs::metadata(dir.join("a/b")).unwrap().permissions().mode() & 0o777, 0o700);
        let f = dir.join("old.json");
        std::fs::write(&f, b"{}").unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644)).unwrap();
        crate::paths::make_private(&f);
        assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
        // a leftover temporary file readable by others (an older version's name) does not pass its mode on: every write
        // has a temporary file of its own
        let tmp = dir.join(format!("new.json.tmp{}", std::process::id()));
        std::fs::write(&tmp, b"old").unwrap();
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o644)).unwrap();
        crate::paths::write_atomic_private(&dir.join("new.json"), b"{}").unwrap();
        assert_eq!(std::fs::metadata(dir.join("new.json")).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::read(dir.join("new.json")).unwrap(), b"{}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
