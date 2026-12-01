//! The custom indicator files and the signal import (port of src/charts/data/CustomFiles.{h,cpp}, itself quant-terminal
//! server.js: slug, listCustom, loadCustom, customErrors, POST /api/custom, DELETE /api/custom/:file, POST
//! /api/import/signal). Shared by the indicator editor, the tester and the local HTTP API: one customErrors map.
//! Files live in <data>/charts/custom (the JS custom/ folder), seeded with quant-terminal's example on first run.
use super::imports::{self, custom_dir, ImportError, Signals};
use crate::core::{custom_js, pine_ind};
use parking_lot::Mutex;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// quant-terminal's bundled example, copied into an empty custom folder on first run (as the Qt resource).
pub const EXAMPLE: &str = include_str!("../../assets/custom/ema-ribbon-squeeze.js");

fn custom_errors() -> &'static Mutex<HashMap<String, String>> {
    static E: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    E.get_or_init(Default::default)
}
fn dir() -> PathBuf {
    custom_dir()
}
fn is_pine(file: &str) -> bool {
    file.ends_with(".pine")
}

/// Seeds the folder with the example the first time (a folder that was never made).
pub fn seed() {
    let d = dir();
    let marker = d.join(".seeded");
    if marker.exists() {
        return;
    }
    let empty = std::fs::read_dir(&d).map(|r| r.count() == 0).unwrap_or(true);
    if empty {
        let _ = std::fs::write(d.join("ema-ribbon-squeeze.js"), EXAMPLE);
    }
    let _ = std::fs::write(marker, b"");
}

/// JS slug(name): lower case, runs of other characters to "-", trimmed, at most 60 characters, "indicator" if empty.
pub fn custom_slug(name: &str) -> String {
    let s = Regex::new("[^a-z0-9]+").unwrap().replace_all(&name.to_lowercase(), "-").to_string();
    let s = s.strip_prefix('-').unwrap_or(&s).to_string();
    let s = s.strip_suffix('-').unwrap_or(&s).to_string();
    let s: String = s.chars().take(60).collect();
    if s.is_empty() {
        "indicator".into()
    } else {
        s
    }
}

/// The indicator id of a file of the folder: "custom:<name>" for .js, "pine:<name>" for .pine.
pub fn custom_id_of(file: &str) -> String {
    let f = Path::new(file).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    if is_pine(&f) {
        pine_ind::id_for(&f)
    } else {
        custom_js::id_for(&f)
    }
}

/// GET /api/custom: every *.js and *.pine file of the folder (name order): [{file, id, mtime, error}]
pub fn list_custom() -> Vec<Value> {
    let mut files: Vec<(String, f64)> = std::fs::read_dir(dir())
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| e.path().is_file())
                .map(|e| {
                    let m = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as f64).unwrap_or(0.0);
                    (e.file_name().to_string_lossy().into_owned(), m)
                })
                .filter(|(f, _)| f.ends_with(".js") || f.ends_with(".pine"))
                .collect()
        })
        .unwrap_or_default();
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let errs = custom_errors().lock();
    files
        .into_iter()
        .map(|(f, m)| json!({ "file": f, "id": custom_id_of(&f), "mtime": m, "error": errs.get(&f).cloned().map(Value::String).unwrap_or(Value::Null) }))
        .collect()
}

/// The path of custom/<file> when `file` is a plain .js or .pine file name of the custom folder: no folder separator, no
/// "..", no drive or absolute path, and once links are resolved still inside the folder (a link to elsewhere is
/// refused). What is loaded is run by the script engine, so nothing outside the folder may be.
pub fn custom_file_path(file: &str) -> Result<PathBuf, String> {
    let bad = || Err(format!("not a file of the custom indicators folder: {}", file.chars().take(80).collect::<String>()));
    if file.is_empty() || file.len() > 255 || file.contains(['/', '\\', ':', '\0']) || file.contains("..") || !(file.ends_with(".js") || is_pine(file)) {
        return bad();
    }
    let base = dir();
    let path = base.join(file);
    if Path::new(file).file_name().map(|f| f != std::ffi::OsStr::new(file)).unwrap_or(true) {
        return bad();
    }
    if std::fs::symlink_metadata(&path).is_ok() {
        let inside = path.canonicalize().ok().zip(base.canonicalize().ok()).map(|(f, b)| f.starts_with(b)).unwrap_or(false);
        if !inside {
            return bad();
        }
    }
    Ok(path)
}

/// server.js loadCustom(file): loads and registers custom/<file> (.js or .pine); remembers or clears customErrors[file].
/// Returns the error message (empty = registered). Runs scripts: call from a blocking thread.
pub fn load_custom(file: &str) -> String {
    let path = match custom_file_path(file) {
        Ok(p) => p,
        Err(e) => return e, // nothing remembered under a name that is not one of the folder's files
    };
    let error = if is_pine(file) { pine_ind::load_file(&path).error } else { custom_js::load_file(&path).error };
    let mut e = custom_errors().lock();
    if error.is_empty() {
        e.remove(file);
    } else {
        e.insert(file.into(), error.clone());
    }
    error
}
/// server.js start: every file of the folder, .js first (quick), then the .pine ones.
pub fn load_all_custom() {
    load_all_custom_with(|_, _| {}, || {});
}
/// load_all_custom, telling each .pine file once it is loaded (its error, empty = registered) and when the .js files are
/// done (the Qt app's launch(): the charts refresh for each Pine file through customChanged, a failure is reported).
pub fn load_all_custom_with(mut pine_done: impl FnMut(&str, &str), js_done: impl FnOnce()) {
    seed();
    let files: Vec<String> = list_custom().iter().map(|e| e["file"].as_str().unwrap_or("").to_string()).collect();
    for f in files.iter().filter(|f| !is_pine(f)) {
        load_custom(f);
    }
    js_done();
    for f in files.iter().filter(|f| is_pine(f)) {
        let e = load_custom(f);
        pine_done(f, &e);
    }
}
/// customErrors[file] (empty = none)
pub fn custom_error(file: &str) -> String {
    custom_errors().lock().get(file).cloned().unwrap_or_default()
}

/// The problems a save would be refused for, from the candidate code alone. JavaScript is built from a sibling
/// temporary file, so imports of the custom folder resolve as they will for the saved file.
fn check_candidate(code: &str, file: &str) -> String {
    if is_pine(file) {
        return pine_ind::check(code);
    }
    let tmp = dir().join(format!(".{file}.check.tmp"));
    if let Err(e) = std::fs::write(&tmp, code) {
        return e.to_string();
    }
    let (_, l) = custom_js::build(&tmp);
    let _ = std::fs::remove_file(&tmp);
    l.error.replace(&format!(".{file}.check.tmp"), file)
}

/// POST /api/custom {name, code} answer.
#[derive(Clone, Debug, Default)]
pub struct CustomSave {
    /// 200 ok, 400 refused
    pub status: u16,
    pub file: String,
    pub id: String,
    pub error: String,
}
impl CustomSave {
    /// 200: {ok: true, file, id}; 400 before writing: {error}; 400 after: {error, file}
    pub fn to_json(&self) -> Value {
        if self.status == 200 {
            json!({ "ok": true, "file": self.file, "id": self.id })
        } else if self.file.is_empty() {
            json!({ "error": self.error })
        } else {
            json!({ "error": self.error, "file": self.file })
        }
    }
}
/// POST /api/custom: CommonJS `module.exports =` is taken as `export default`; Pine Script (a //@version line or an
/// indicator() / strategy() call, no `export default`) goes to custom/<slug>.pine; other code without `export default`
/// is refused; JavaScript to custom/<slug>.js; then loaded, and a refused file puts back what was there before.
pub fn save_custom(name: &str, code_in: &str) -> CustomSave {
    let export_default = Regex::new(r"export\s+default").unwrap();
    let module_exports = Regex::new(r"module\.exports\s*=").unwrap();
    let pine = Regex::new(r"(?m)//\s*@version|^\s*(indicator|study|strategy)\s*\(").unwrap();
    let mut code = code_in.to_string();
    // Agents often write CommonJS; it means the same thing, so take it.
    if !export_default.is_match(&code) {
        if let Some(m) = module_exports.find(&code) {
            code.replace_range(m.range(), "export default");
        }
    }
    let pine_code = !export_default.is_match(&code) && pine.is_match(&code);
    if !pine_code && !export_default.is_match(&code) {
        return CustomSave {
            status: 400,
            error: "The file must `export default { name, calc(bars, params, ta) { ... } }`. Start from the template (New indicator), or ask your Claude or Codex to write it in the format in docs/custom-indicators.md.".into(),
            ..Default::default()
        };
    }
    let file = format!("{}{}", custom_slug(name), if pine_code { ".pine" } else { ".js" });
    let full = dir().join(&file);
    let refuse = |why: String| CustomSave { status: 400, error: why, file: file.clone(), ..Default::default() };
    // Checked before the user's file is touched (audit D22).
    let why = check_candidate(&code, &file);
    if !why.is_empty() {
        return refuse(why);
    }
    let before = std::fs::read(&full).ok();
    if let Err(e) = dw_core::paths::write_atomic(&full, code.as_bytes()) {
        return refuse(e.to_string());
    }
    let error = load_custom(&file);
    if !error.is_empty() {
        // Refused at registration: put back what was there (or nothing), so a broken save never replaces a working file.
        match &before {
            None => {
                let _ = std::fs::remove_file(&full);
            }
            Some(b) => {
                let _ = dw_core::paths::write_atomic(&full, b);
            }
        }
        custom_errors().lock().remove(&file);
        return refuse(error);
    }
    CustomSave { status: 200, id: custom_id_of(&file), file, error: String::new() }
}

/// DELETE /api/custom/<file>: path.basename(file) removed from the folder (no error when missing), unregistered.
pub fn delete_custom(file: &str) {
    let f = Path::new(file).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    let _ = std::fs::remove_file(dir().join(&f));
    crate::core::ind::unregister_indicator(&custom_id_of(&f));
    if is_pine(&f) {
        pine_ind::forget(&custom_id_of(&f));
    }
    custom_errors().lock().remove(&f);
}

/// GET /custom/<file>: the file's text (None when missing).
pub fn read_custom(file: &str) -> Option<String> {
    let f = Path::new(file).file_name()?.to_string_lossy().into_owned();
    std::fs::read_to_string(dir().join(f)).ok()
}

/// POST /api/import/signal?name=<rawName> with the CSV text: parse, write custom/signal-<name>.js, load it, put the old
/// file back when it fails. Returns {ok, name, id, file, rows, changes, from, to, strategy}.
pub fn import_signal(raw_name: &str, text: &str) -> Result<Value, ImportError> {
    imports::clean_name(raw_name)?; // the name is checked before the file is read, as the JS
    let sig = imports::parse_signals(text)?;
    import_signal_parsed(raw_name, &sig)
}
pub fn import_signal_parsed(raw_name: &str, sig: &Signals) -> Result<Value, ImportError> {
    let name = imports::clean_name(raw_name)?;
    let f = imports::write_signal_indicator(&name, sig, raw_name)?;
    load_custom(&f.file);
    let error = custom_error(&f.file);
    if !error.is_empty() {
        imports::restore_signal_indicator(&f);
        custom_errors().lock().remove(&f.file);
        return Err(ImportError { message: error, status: 400 });
    }
    Ok(imports::signal_import_result(&name, &f, sig))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_files_of_the_custom_folder_are_loaded() {
        let d = dir();
        std::fs::create_dir_all(&d).unwrap();
        // outside the folder: a script the engine must never run
        let outside = d.parent().unwrap().join("outside-custom.js");
        std::fs::write(&outside, "export default { name: 'Out', calc: () => ({}) };").unwrap();
        for bad in ["../outside-custom.js", "..\\outside-custom.js", "sub/../../outside-custom.js", outside.to_str().unwrap(), "/etc/passwd.js", "C:x.js", "x.txt", "x", "", "a\0.js", "..js"] {
            assert!(custom_file_path(bad).is_err(), "{bad}");
            let e = load_custom(bad);
            assert!(e.starts_with("not a file of the custom indicators folder"), "{bad}: {e}");
            assert!(custom_error(bad).is_empty(), "nothing remembered for {bad}");
        }
        // a link inside the folder to a file outside
        #[cfg(unix)]
        {
            let link = d.join("link-out.js");
            let _ = std::fs::remove_file(&link);
            std::os::unix::fs::symlink(&outside, &link).unwrap();
            assert!(custom_file_path("link-out.js").is_err());
            let _ = std::fs::remove_file(&link);
        }
        // the folder's own files (a missing one too: the loader reports it)
        assert_eq!(custom_file_path("good.js").unwrap(), d.join("good.js"));
        assert_eq!(custom_file_path("signal-x.pine").unwrap(), d.join("signal-x.pine"));
        let _ = std::fs::remove_file(&outside);
    }
}
