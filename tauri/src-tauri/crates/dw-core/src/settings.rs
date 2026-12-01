//! App preferences, one JSON object in `<data>/settings.json` (keys with dots: `ui.theme`, `keys.fred`,
//! `<tab>.<page>.<name>`).
//!
//! First run: the Qt app's preferences are imported once (macOS: `~/Library/Preferences/com.deepwater-terminal.Deepwater.plist`;
//! Windows: the registry key `HKCU\Software\deepwater-terminal\Deepwater`; Linux: `~/.config/deepwater-terminal/Deepwater.conf`;
//! see qt_prefs.rs), so a user keeps theme, language, keys, layouts.
//!
//! Test runs set `DW_PROFILE=<dir>`: reads and writes use `<dir>/settings.json` only; the one exception is API keys
//! (`keys.*`), read (never written) from the user's own store. Sessions and other state are never borrowed.
use parking_lot::Mutex;
use serde_json::{Map, Value};
use std::path::PathBuf;
use std::sync::OnceLock;

struct Store {
    file: PathBuf,
    values: Map<String, Value>,
}

impl Store {
    fn load(file: PathBuf) -> Store {
        let values = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        Store { file, values }
    }
    fn save(&self) {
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
            return Mutex::new(Store::load(file));
        }
        let file = user_file();
        // a file an older version wrote readable by others (0644): owner only from now on
        crate::paths::make_private(&file);
        let fresh = !file.exists();
        let mut s = Store::load(file);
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

pub fn set_value(key: &str, v: Value) {
    let mut s = store().lock();
    let marker = s.values.remove(&format!("{REMOVED}{key}")).is_some();
    if s.values.get(key) == Some(&v) {
        if marker {
            s.save();
        }
        return;
    }
    s.values.insert(key.to_string(), v);
    s.save();
    drop(s);
    crate::events::emit("settings", serde_json::json!({ "key": key }));
}

/// Removes a preference. In a test profile a removed `keys.*` stays removed (no fallback to the user's key).
pub fn remove(key: &str) {
    let mut s = store().lock();
    let mut changed = s.values.remove(key).is_some();
    if is_test_profile() {
        changed |= s.values.insert(format!("{REMOVED}{key}"), Value::Bool(true)).is_none();
    }
    if !changed {
        return;
    }
    s.save();
    drop(s);
    crate::events::emit("settings", serde_json::json!({ "key": key }));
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

    // settings.json holds the keys: owner only (0600) from its creation, and an older file readable by others is tightened.
    #[cfg(unix)]
    #[test]
    fn settings_file_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        super::set_value("keys.dwtestmode", serde_json::json!("k"));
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
        // a leftover temporary file readable by others does not pass its mode on
        let tmp = dir.join(format!("new.json.tmp{}", std::process::id()));
        std::fs::write(&tmp, b"old").unwrap();
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o644)).unwrap();
        crate::paths::write_atomic_private(&dir.join("new.json"), b"{}").unwrap();
        assert_eq!(std::fs::metadata(dir.join("new.json")).unwrap().permissions().mode() & 0o777, 0o600);
        assert!(!tmp.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
