//! The Qt app's preferences (QSettings of organisation "deepwater-terminal", application "Deepwater"), read once on the
//! first run so a user keeps theme, language, keys, layouts (settings.rs). Keys come out with dots, as the callers
//! wrote them (`ui.theme`; Qt stored them with '/'):
//! - macOS: the plist `~/Library/Preferences/com.deepwater-terminal.Deepwater.plist` (Qt already shows '/' as '.');
//! - Windows: the registry key `HKCU\Software\deepwater-terminal\Deepwater` (one sub-key per '/' of a key);
//! - Linux and the other Unix: the INI file `~/.config/deepwater-terminal/Deepwater.conf` (`[ui]` then `theme=…`).
//!
//! Values: Qt's text forms are decoded as Qt reads them back (`true`/`false`, `@@` for a text starting with '@',
//! `@ByteArray(…)`, comma lists in the INI file); a whole number or a decimal written as text (the INI file, a double
//! in the registry) becomes a number when it reads back identical; API keys and secrets stay text. Data Qt wrote in its
//! own binary form (`@Variant(…)`, byte arrays) is kept as `@data:<base64>` under the same key.
// the INI reader serves Linux (and the tests), the text forms every desktop
#![cfg_attr(any(target_os = "macos", windows, target_os = "ios", target_os = "android"), allow(dead_code))]
use serde_json::{Map, Value};

pub fn import() -> Map<String, Value> {
    #[cfg(target_os = "macos")]
    return macos();
    #[cfg(windows)]
    return windows();
    #[cfg(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))]
    return linux();
    #[allow(unreachable_code)]
    Map::new()
}

// ------------------------------------------------------------------------------------------------ macOS
#[cfg(target_os = "macos")]
fn macos() -> Map<String, Value> {
    let mut out = Map::new();
    if let Some(home) = dirs::home_dir() {
        let f = home.join("Library/Preferences/com.deepwater-terminal.Deepwater.plist");
        if let Ok(plist::Value::Dictionary(d)) = plist::Value::from_file(&f) {
            for (k, v) in d {
                let key = k.replace('/', ".");
                if let Some(j) = plist_to_json(&v) {
                    out.insert(key.clone(), j);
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
        P::String(s) => qt_text(s),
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
        P::Data(b) => Value::String(format!("@data:{}", base64(b))),
        _ => return None,
    })
}

// ------------------------------------------------------------------------------------------------ Qt's text forms
/// A value Qt wrote as text (QSettingsPrivate::stringToVariant): `@@x` → "@x", `@ByteArray(x)` → x, `@Invalid()` →
/// null, `@Variant(…)` → kept as data; `true` / `false` → booleans.
pub(crate) fn qt_text(s: &str) -> Value {
    if let Some(rest) = s.strip_prefix("@@") {
        return Value::String(format!("@{rest}"));
    }
    if s == "@Invalid()" {
        return Value::Null;
    }
    if let Some(b) = s.strip_prefix("@ByteArray(").and_then(|r| r.strip_suffix(')')) {
        return Value::String(b.to_string());
    }
    if s.starts_with("@Variant(") && s.ends_with(')') {
        return Value::String(format!("@data:{}", base64(&s.as_bytes()[9..s.len() - 1])));
    }
    match s {
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        _ => Value::String(s.to_string()),
    }
}

/// Text that is a number written by Qt (QString::number): the number, when it reads back as the same text.
pub(crate) fn number_of(key: &str, v: Value) -> Value {
    let Value::String(s) = &v else { return v };
    if key.starts_with("keys.") || key.starts_with("secret.") || key.to_lowercase().contains("password") || key.to_lowercase().contains("session") {
        return v;
    }
    if let Ok(i) = s.parse::<i64>() {
        if i.to_string() == *s {
            return Value::from(i);
        }
    }
    if s.contains('.') && !s.ends_with('.') && !s.starts_with('.') {
        if let Ok(f) = s.parse::<f64>() {
            if f.is_finite() && Value::from(f).to_string() == *s {
                return Value::from(f);
            }
        }
    }
    v
}

pub(crate) fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            s.push(if i <= c.len() { T[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    s
}

// ------------------------------------------------------------------------------------------------ INI (Linux)
/// Qt's INI format (QSettings::IniFormat / the native format on Unix): `[group]` then `key=value`; a key's '/' after
/// its group is written '\'; `[General]` holds the keys without a group; keys and groups are %-encoded beyond ASCII.
/// Values: "quoted" or plain, \-escapes (\n \t \" \\ \xhhhh), a comma outside quotes makes a list.
pub(crate) fn parse_ini(text: &str) -> Map<String, Value> {
    let mut out = Map::new();
    let mut group = String::new();
    let mut lines = text.lines().peekable();
    while let Some(raw) = lines.next() {
        let mut line = raw.trim().to_string();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            if let Some(end) = line.find(']') {
                let g = unescape_key(&line[1..end]);
                group = if g == "General" { String::new() } else if g == "%General" { "General".into() } else { g };
            }
            continue;
        }
        // a value continued on the next line (a trailing backslash)
        while line.ends_with('\\') && !line.ends_with("\\\\") {
            line.pop();
            match lines.next() {
                Some(n) => line.push_str(n.trim()),
                None => break,
            }
        }
        let Some(eq) = line.find('=') else { continue };
        let k = unescape_key(line[..eq].trim());
        let full = if group.is_empty() { k } else { format!("{group}/{k}") };
        let key = full.replace('/', ".");
        let items = ini_values(line[eq + 1..].trim());
        let v = if items.len() == 1 {
            number_of(&key, qt_text(&items[0]))
        } else {
            Value::Array(items.iter().map(|s| qt_text(s)).collect())
        };
        out.insert(key, v);
    }
    out
}

/// A key or group: '\' is a '/', %XX a byte of UTF-8, %UXXXX a UTF-16 unit.
fn unescape_key(s: &str) -> String {
    let b = s.as_bytes();
    let mut bytes: Vec<u8> = vec![];
    let mut units: Vec<u16> = vec![];
    let flush_units = |units: &mut Vec<u16>, bytes: &mut Vec<u8>| {
        if !units.is_empty() {
            bytes.extend(String::from_utf16_lossy(units).as_bytes());
            units.clear();
        }
    };
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\\' => {
                flush_units(&mut units, &mut bytes);
                bytes.push(b'/');
                i += 1;
            }
            b'%' if b.get(i + 1) == Some(&b'U') && s.get(i + 2..i + 6).and_then(|h| u16::from_str_radix(h, 16).ok()).is_some() => {
                units.push(u16::from_str_radix(&s[i + 2..i + 6], 16).unwrap_or(0));
                i += 6;
            }
            b'%' if s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()).is_some() => {
                flush_units(&mut units, &mut bytes);
                bytes.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap_or(b'?'));
                i += 3;
            }
            c => {
                flush_units(&mut units, &mut bytes);
                bytes.push(c);
                i += 1;
            }
        }
    }
    flush_units(&mut units, &mut bytes);
    String::from_utf8_lossy(&bytes).into_owned()
}

/// A value: its items (one unless a comma outside quotes splits it), unescaped.
fn ini_values(s: &str) -> Vec<String> {
    let mut items = vec![];
    let mut cur = String::new();
    let mut quoted = false;
    let mut kept = 0usize; // cur's bytes from quotes or escapes: never trimmed
    // spaces outside quotes around an item are dropped, those inside kept
    let end_item = |cur: &mut String, kept: &mut usize| -> String {
        let tail = cur[*kept..].trim_end().len();
        cur.truncate(*kept + tail);
        *kept = 0;
        std::mem::take(cur)
    };
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '"' && c != '\\' && !quoted && c.is_whitespace() && cur.is_empty() {
            continue;
        }
        let before = cur.len();
        match c {
            '"' => {
                quoted = !quoted;
                kept = cur.len();
            }
            '\\' => match chars.next() {
                Some('n') => cur.push('\n'),
                Some('t') => cur.push('\t'),
                Some('r') => cur.push('\r'),
                Some('a') => cur.push('\u{7}'),
                Some('b') => cur.push('\u{8}'),
                Some('f') => cur.push('\u{c}'),
                Some('v') => cur.push('\u{b}'),
                Some('0') => cur.push('\0'),
                Some('x') => {
                    let mut h = String::new();
                    while let Some(&d) = chars.peek() {
                        if d.is_ascii_hexdigit() && h.len() < 4 {
                            h.push(d);
                            chars.next();
                        } else {
                            break;
                        }
                    }
                    if let Some(ch) = u32::from_str_radix(&h, 16).ok().and_then(char::from_u32) {
                        cur.push(ch);
                    }
                }
                Some(o) => cur.push(o),
                None => {}
            },
            ',' if !quoted => {
                items.push(end_item(&mut cur, &mut kept));
                continue;
            }
            ';' if !quoted => break, // a comment after the value
            _ => cur.push(c),
        }
        if (quoted || c == '\\') && cur.len() > before {
            kept = cur.len();
        }
    }
    items.push(end_item(&mut cur, &mut kept));
    items
}

#[cfg(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))]
fn linux() -> Map<String, Value> {
    let base = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()).map(std::path::PathBuf::from).or_else(|| dirs::home_dir().map(|h| h.join(".config")));
    let Some(base) = base else { return Map::new() };
    match std::fs::read(base.join("deepwater-terminal").join("Deepwater.conf")) {
        Ok(b) => parse_ini(&String::from_utf8_lossy(&b)),
        Err(_) => Map::new(),
    }
}

// ------------------------------------------------------------------------------------------------ Windows registry
#[cfg(windows)]
fn windows() -> Map<String, Value> {
    let mut out = Map::new();
    if let Some(k) = reg::Key::open_user("Software\\deepwater-terminal\\Deepwater") {
        reg::walk(&k, "", &mut out);
    }
    out
}

#[cfg(windows)]
mod reg {
    use serde_json::{Map, Value};
    use std::ffi::c_void;
    type Hkey = *mut c_void;
    const HKEY_CURRENT_USER: Hkey = 0x8000_0001u32 as usize as Hkey;
    const KEY_READ: u32 = 0x20019;
    const REG_SZ: u32 = 1;
    const REG_EXPAND_SZ: u32 = 2;
    const REG_BINARY: u32 = 3;
    const REG_DWORD: u32 = 4;
    const REG_MULTI_SZ: u32 = 7;
    const REG_QWORD: u32 = 11;
    const ERROR_SUCCESS: i32 = 0;
    const ERROR_MORE_DATA: i32 = 234;
    #[link(name = "advapi32")]
    extern "system" {
        fn RegOpenKeyExW(key: Hkey, sub: *const u16, options: u32, sam: u32, out: *mut Hkey) -> i32;
        fn RegCloseKey(key: Hkey) -> i32;
        fn RegEnumKeyExW(key: Hkey, index: u32, name: *mut u16, name_len: *mut u32, reserved: *mut u32, class: *mut u16, class_len: *mut u32,
            time: *mut c_void) -> i32;
        fn RegEnumValueW(key: Hkey, index: u32, name: *mut u16, name_len: *mut u32, reserved: *mut u32, kind: *mut u32, data: *mut u8,
            data_len: *mut u32) -> i32;
    }
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }
    pub struct Key(Hkey);
    impl Drop for Key {
        fn drop(&mut self) {
            // SAFETY: the handle came from RegOpenKeyExW and is closed once.
            unsafe { RegCloseKey(self.0) };
        }
    }
    impl Key {
        pub fn open_user(path: &str) -> Option<Key> {
            Key::open(HKEY_CURRENT_USER, path)
        }
        fn open(parent: Hkey, path: &str) -> Option<Key> {
            let mut h: Hkey = std::ptr::null_mut();
            let p = wide(path);
            // SAFETY: p is NUL-terminated and lives for the call; h receives the opened key.
            let r = unsafe { RegOpenKeyExW(parent, p.as_ptr(), 0, KEY_READ, &mut h) };
            (r == ERROR_SUCCESS).then_some(Key(h))
        }
        fn subkeys(&self) -> Vec<String> {
            let mut out = vec![];
            for i in 0.. {
                let mut name = vec![0u16; 512];
                let mut len = name.len() as u32;
                // SAFETY: name holds len units; the optional outputs are null.
                let r = unsafe {
                    RegEnumKeyExW(self.0, i, name.as_mut_ptr(), &mut len, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(),
                        std::ptr::null_mut())
                };
                if r != ERROR_SUCCESS {
                    break;
                }
                out.push(String::from_utf16_lossy(&name[..len as usize]));
            }
            out
        }
        fn values(&self) -> Vec<(String, u32, Vec<u8>)> {
            let mut out = vec![];
            let mut i = 0;
            loop {
                let mut name = vec![0u16; 16384];
                let mut data = vec![0u8; 4096];
                let (mut nlen, mut dlen, mut kind) = (name.len() as u32, data.len() as u32, 0u32);
                // SAFETY: name and data hold nlen units / dlen bytes for the call.
                let mut r = unsafe {
                    RegEnumValueW(self.0, i, name.as_mut_ptr(), &mut nlen, std::ptr::null_mut(), &mut kind, data.as_mut_ptr(), &mut dlen)
                };
                if r == ERROR_MORE_DATA {
                    data = vec![0u8; dlen as usize + 2];
                    nlen = name.len() as u32;
                    dlen = data.len() as u32;
                    // SAFETY: as above, with a buffer of the size the first call asked for.
                    r = unsafe {
                        RegEnumValueW(self.0, i, name.as_mut_ptr(), &mut nlen, std::ptr::null_mut(), &mut kind, data.as_mut_ptr(), &mut dlen)
                    };
                }
                if r != ERROR_SUCCESS {
                    break;
                }
                data.truncate(dlen as usize);
                out.push((String::from_utf16_lossy(&name[..nlen as usize]), kind, data));
                i += 1;
            }
            out
        }
    }
    fn utf16(b: &[u8]) -> String {
        let u: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&u)
    }
    /// Qt's registry values (qsettings_win.cpp): text as REG_SZ (REG_BINARY when it holds a NUL), lists as
    /// REG_MULTI_SZ, int as REG_DWORD, qlonglong as REG_QWORD.
    fn decode(key: &str, kind: u32, data: &[u8]) -> Option<Value> {
        Some(match kind {
            REG_SZ | REG_EXPAND_SZ | REG_BINARY => {
                let s = utf16(data);
                let s = if kind == REG_BINARY { s } else { s.trim_end_matches('\0').to_string() };
                super::number_of(key, super::qt_text(&s))
            }
            REG_MULTI_SZ => {
                let s = utf16(data);
                Value::Array(s.trim_end_matches('\0').split('\0').filter(|x| !x.is_empty()).map(super::qt_text).collect())
            }
            REG_DWORD if data.len() >= 4 => Value::from(i32::from_le_bytes([data[0], data[1], data[2], data[3]])),
            REG_QWORD if data.len() >= 8 => {
                let mut b = [0u8; 8];
                b.copy_from_slice(&data[..8]);
                Value::from(i64::from_le_bytes(b))
            }
            _ => return None,
        })
    }
    pub fn walk(k: &Key, prefix: &str, out: &mut Map<String, Value>) {
        for (name, kind, data) in k.values() {
            if name.is_empty() {
                continue; // the key's default value: Qt never writes it
            }
            let key = format!("{prefix}{}", name.replace('/', "."));
            if let Some(v) = decode(&key, kind, &data) {
                out.insert(key, v);
            }
        }
        for sub in k.subkeys() {
            if let Some(child) = Key::open(k.0, &sub) {
                walk(&child, &format!("{prefix}{sub}."), out);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ini_groups_keys_and_values() {
        let ini = "[General]\nlast=1\n\n[ui]\ntheme=ember\npage=global/overview\nzoom=125\n\n[account]\nimport\\lastDir=/home/me/Statements\n\
                   [keys]\nfred=0123\n[charts]\nratio=0.5\nwide=true\nlist=EURUSD, GBPUSD, \"A, B\"\nquoted=\"  spaced  \"\nat=@@home\n\
                   bytes=@ByteArray(abc)\nnone=@Invalid()\nesc=\"line\\nnext \\\"q\\\"\"\n[%General]\nx=1\n[caf%C3%A9]\nk%U00E9y=v\n";
        let m = parse_ini(ini);
        assert_eq!(m["last"], json!(1));
        assert_eq!(m["ui.theme"], json!("ember"));
        assert_eq!(m["ui.page"], json!("global/overview"));
        assert_eq!(m["ui.zoom"], json!(125));
        assert_eq!(m["account.import.lastDir"], json!("/home/me/Statements"));
        assert_eq!(m["keys.fred"], json!("0123"), "API keys stay text");
        assert_eq!(m["charts.ratio"], json!(0.5));
        assert_eq!(m["charts.wide"], json!(true));
        assert_eq!(m["charts.list"], json!(["EURUSD", "GBPUSD", "A, B"]));
        assert_eq!(m["charts.quoted"], json!("  spaced  "));
        assert_eq!(m["charts.at"], json!("@home"));
        assert_eq!(m["charts.bytes"], json!("abc"));
        assert_eq!(m["charts.none"], Value::Null);
        assert_eq!(m["charts.esc"], json!("line\nnext \"q\""));
        assert_eq!(m["General.x"], json!(1));
        assert_eq!(m["café.kéy"], json!("v"));
    }

    #[test]
    fn numbers_only_when_they_read_back_the_same() {
        assert_eq!(number_of("a.b", json!("007")), json!("007"));
        assert_eq!(number_of("a.b", json!("1.50")), json!("1.50"));
        assert_eq!(number_of("a.b", json!("1.5")), json!(1.5));
        assert_eq!(number_of("a.b", json!("-3")), json!(-3));
        assert_eq!(number_of("keys.fred", json!("12")), json!("12"));
        assert_eq!(number_of("positioning.myfxbookSession", json!("12")), json!("12"));
        assert_eq!(qt_text("@Variant(\0\0\0\u{7f})"), json!("@data:AAAAfw=="));
    }
}
