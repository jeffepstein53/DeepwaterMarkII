//! App preferences, one JSON object in `<data>/settings.json` (keys with dots: `ui.theme`, `keys.fred`,
//! `<tab>.<page>.<name>`).
//!
//! First run: the Qt app's preferences are imported once (macOS: `~/Library/Preferences/com.deepwater-terminal.Deepwater.plist`;
//! Windows: the registry key `HKCU\Software\deepwater-terminal\Deepwater`, see `import_qt`), so a user keeps theme, language,
//! keys, layouts.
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
        let bytes = serde_json::to_vec_pretty(&Value::Object(self.values.clone())).unwrap_or_default();
        if let Err(e) = crate::paths::write_atomic(&self.file, &bytes) {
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
            let _ = std::fs::create_dir_all(&p);
            return Mutex::new(Store::load(p.join("settings.json")));
        }
        let file = user_file();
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

pub fn value(key: &str) -> Option<Value> {
    if let Some(v) = store().lock().values.get(key) {
        return Some(v.clone());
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
    if s.values.get(key) == Some(&v) {
        return;
    }
    s.values.insert(key.to_string(), v);
    s.save();
    drop(s);
    crate::events::emit("settings", serde_json::json!({ "key": key }));
}

pub fn remove(key: &str) {
    let mut s = store().lock();
    if s.values.remove(key).is_some() {
        s.save();
    }
}

pub fn contains(key: &str) -> bool {
    value(key).is_some()
}

/// Every preference except keys and secrets (the interface's startup snapshot).
pub fn snapshot() -> Map<String, Value> {
    let mut m = store().lock().values.clone();
    m.retain(|k, _| !k.starts_with("keys.") && !k.starts_with("secret."));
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

/// The Qt app's preferences, flattened to dotted keys.
fn import_qt() -> Map<String, Value> {
    let mut out = Map::new();
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = dirs::home_dir() {
            let f = home.join("Library/Preferences/com.deepwater-terminal.Deepwater.plist");
            if let Ok(plist::Value::Dictionary(d)) = plist::Value::from_file(&f) {
                for (k, v) in d {
                    if let Some(j) = plist_to_json(&v) {
                        out.insert(k.replace('/', "."), j);
                    }
                }
            }
        }
    }
    out
}

#[cfg(target_os = "macos")]
fn plist_to_json(v: &plist::Value) -> Option<Value> {
    use plist::Value as P;
    Some(match v {
        P::Boolean(b) => Value::Bool(*b),
        P::Integer(i) => i.as_signed().map(Value::from).or_else(|| i.as_unsigned().map(Value::from))?,
        P::Real(r) => serde_json::Number::from_f64(*r).map(Value::Number)?,
        P::String(s) => match s.as_str() {
            "true" => Value::Bool(true),
            "false" => Value::Bool(false),
            _ => Value::String(s.clone()),
        },
        P::Array(a) => Value::Array(a.iter().filter_map(plist_to_json).collect()),
        P::Dictionary(d) => {
            let mut m = Map::new();
            for (k, x) in d {
                if let Some(j) = plist_to_json(x) {
                    m.insert(k.clone(), j);
                }
            }
            Value::Object(m)
        }
        P::Date(d) => Value::String(d.to_xml_format()),
        // QVariant types Qt writes as data (@Variant(...), byte arrays): kept as base64 text under the same key
        P::Data(b) => Value::String(format!("@data:{}", base64_encode(b))),
        _ => return None,
    })
}

#[cfg(target_os = "macos")]
fn base64_encode(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                s.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}
