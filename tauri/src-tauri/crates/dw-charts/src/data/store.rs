//! Port of lib/store.js through src/charts/data/Store.{h,cpp}. Everything the Charts tab saves (layouts, watchlists,
//! drawings, alerts, paper account) lives in <data>/charts as plain JSON files the user owns. Writes go to a temp file
//! first (atomic rename) so a crash can't corrupt them.
use serde_json::{Map, Value};
use std::path::PathBuf;

/// paths::data("charts") (JS DATA_DIR)
pub fn data_dir() -> PathBuf {
    dw_core::paths::data("charts")
}

/// What read() found: the fallback comes for Missing as for Unreadable and Unparsable; writers must tell them apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadState {
    Ok,
    Missing,
    Unreadable,
    Unparsable,
}

/// <name>.json parsed (any JSON value, scalars too), or fallback when it is missing or isn't valid JSON.
pub fn read(name: &str, fallback: Value) -> (Value, ReadState) {
    let f = data_dir().join(format!("{name}.json"));
    if !f.exists() {
        return (fallback, ReadState::Missing);
    }
    let Ok(bytes) = std::fs::read(&f) else { return (fallback, ReadState::Unreadable) };
    // Node reads the file as UTF-8 (bad bytes become U+FFFD)
    let text = String::from_utf8_lossy(&bytes);
    match serde_json::from_str::<Value>(&text) {
        Ok(v) => (v, ReadState::Ok),
        Err(_) => (fallback, ReadState::Unparsable),
    }
}

/// Writes <name>.json as JSON.stringify(value, null, 2), atomically. Err when it can't be written (the old file is
/// then untouched).
pub fn write(name: &str, value: &Value) -> Result<(), String> {
    let f = data_dir().join(format!("{name}.json"));
    dw_core::paths::write_atomic(&f, stringify(value, 2).as_bytes()).map_err(|e| e.to_string())
}

/// Copies <name>.json to <name>.json.bad-<UTC yyyyMMdd-HHmmss>; the copy's path, or None when it failed.
pub fn keep_aside(name: &str) -> Option<PathBuf> {
    let file = data_dir().join(format!("{name}.json"));
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S").to_string();
    let mut bad = PathBuf::from(format!("{}.bad-{stamp}", file.display()));
    let mut n = 2;
    while bad.exists() {
        bad = PathBuf::from(format!("{}.bad-{stamp}-{n}", file.display()));
        n += 1;
    }
    std::fs::copy(&file, &bad).ok().map(|_| bad)
}

/// server.js /api/state PUT: next = { ...read("state", {}), ...patch }, written back; returns next (and an error text
/// when nothing was saved). A state.json that exists but can't be read or parsed is never merged into: an unparsable
/// one is copied aside and removed, so the next save starts afresh (audit D22).
pub fn merge_state(patch: &Map<String, Value>) -> (Map<String, Value>, Option<String>) {
    // one save at a time (the page's statePut and the local API's PUT /api/state can meet): read, merged and written as
    // one step, so neither loses the other's change
    static SAVING: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
    let _one = SAVING.lock();
    let (old, rs) = read("state", Value::Object(Map::new()));
    match rs {
        ReadState::Unparsable => {
            let Some(bad) = keep_aside("state") else {
                return (patch.clone(), Some("state.json can't be read and couldn't be copied aside; nothing was saved".into()));
            };
            let name = bad.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
            let err = if std::fs::remove_file(data_dir().join("state.json")).is_ok() {
                format!("state.json couldn't be read; it was kept as {name} and this save was skipped")
            } else {
                format!("state.json couldn't be read; a copy is in {name}; nothing was saved")
            };
            return (patch.clone(), Some(err));
        }
        ReadState::Unreadable => return (patch.clone(), Some("state.json exists but can't be read; nothing was saved".into())),
        _ => {}
    }
    // { ...old, ...patch }: an object's own keys; an array spreads its indexes, a string its characters.
    let mut next = Map::new();
    match old {
        Value::Object(o) => next = o,
        Value::Array(a) => {
            for (i, v) in a.into_iter().enumerate() {
                next.insert(i.to_string(), v);
            }
        }
        Value::String(s) => {
            for (i, c) in s.encode_utf16().enumerate() {
                next.insert(i.to_string(), Value::String(String::from_utf16_lossy(&[c])));
            }
        }
        _ => {}
    }
    for (k, v) in patch {
        next.insert(k.clone(), v.clone());
    }
    let err = write("state", &Value::Object(next.clone())).err();
    (next, err)
}

/// JS String(number); NaN/Infinity as JS ("NaN", "Infinity")
pub fn number_to_string(v: f64) -> String {
    crate::core::ind::number_to_string(v)
}

fn quote(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}
fn put(out: &mut String, v: &Value, indent: usize, level: usize) {
    let pad = if indent > 0 { format!("\n{}", " ".repeat(indent * (level + 1))) } else { String::new() };
    let end = if indent > 0 { format!("\n{}", " ".repeat(indent * level)) } else { String::new() };
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                out.push_str(&i.to_string());
            } else if let Some(u) = n.as_u64() {
                out.push_str(&number_to_string(u as f64));
            } else {
                let d = n.as_f64().unwrap_or(f64::NAN);
                out.push_str(&if d.is_finite() { number_to_string(d) } else { "null".into() });
            }
        }
        Value::String(s) => quote(s, out),
        Value::Array(a) => {
            if a.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&pad);
                put(out, x, indent, level + 1);
            }
            out.push_str(&end);
            out.push(']');
        }
        Value::Object(o) => {
            if o.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push('{');
            for (i, (k, x)) in o.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&pad);
                quote(k, out);
                out.push_str(if indent > 0 { ": " } else { ":" });
                put(out, x, indent, level + 1);
            }
            out.push_str(&end);
            out.push('}');
        }
    }
}
/// JSON.stringify(value, null, indent) (indent 0 = compact): 2-space layout, JS number formatting, JS string escaping.
/// Keys come out in serde_json's (sorted) order, as the Qt app's QJsonObject.
pub fn stringify(v: &Value, indent: usize) -> String {
    let mut out = String::new();
    put(&mut out, v, indent, 0);
    out
}
