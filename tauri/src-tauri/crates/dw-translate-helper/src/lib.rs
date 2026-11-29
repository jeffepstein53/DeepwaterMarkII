//! dw-translate, the on-device EN→FR translator of the news pages (the Qt app's src/news/translate/dw-translate.swift,
//! Apple Translation framework). `build.rs` builds it with swiftc on macOS and puts it
//!   - next to the executables of this build (target/<profile>/dw-translate), where the app and the dev bridge find it
//!     at run time, as the Qt app finds Deepwater.app/Contents/MacOS/dw-translate;
//!   - in src-tauri/binaries/dw-translate-<target triple>, the Tauri sidecar (tauri.macos.conf.json bundle.externalBin),
//!     which the bundler copies next to the app's executable (as `dw-translate`).
//! Not built on other systems, nor with `DW_TRANSLATE_SKIP=1` (headlines then stay in English).
use std::path::PathBuf;

/// File name of the helper.
pub const NAME: &str = "dw-translate";

/// The helper next to the running executable (the app bundle's Contents/MacOS, or target/<profile> in development; a
/// test binary in target/<profile>/deps looks one folder up). None on systems without it.
pub fn path() -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let mut cands = vec![dir.join(NAME)];
    if dir.file_name().map(|n| n == "deps").unwrap_or(false) {
        if let Some(p) = dir.parent() {
            cands.push(p.join(NAME));
        }
    }
    cands.into_iter().find(|c| c.is_file()).and_then(|c| c.canonicalize().ok())
}

/// iOS: the translator inside the app (swift/DWTranslateIOS.swift, linked by build.rs), the same line protocol as the
/// helper's stdin/stdout. `start` once with a sink that gets every line the translator sends (the status line first,
/// then one answer per request), from the translator's own threads; `request` hands it one request line.
#[cfg(target_os = "ios")]
pub mod ios {
    use std::ffi::{c_char, CStr, CString};

    extern "C" {
        fn dw_translate_start(line: extern "C" fn(*const c_char));
        fn dw_translate_request(json_line: *const c_char);
    }

    type Sink = Box<dyn Fn(String) + Send + Sync>;
    static SINK: std::sync::OnceLock<Sink> = std::sync::OnceLock::new();

    extern "C" fn on_line(line: *const c_char) {
        if line.is_null() {
            return;
        }
        // SAFETY: the translator hands a NUL-terminated UTF-8 string, valid for the duration of the call
        let s = unsafe { CStr::from_ptr(line) }.to_string_lossy().into_owned();
        if let Some(f) = SINK.get() {
            f(s);
        }
    }

    /// Starts the translator (once; later calls do nothing).
    pub fn start(sink: impl Fn(String) + Send + Sync + 'static) {
        if SINK.set(Box::new(sink)).is_ok() {
            // SAFETY: on_line is a plain function that lives as long as the program
            unsafe { dw_translate_start(on_line) }
        }
    }

    /// One request line, `{"id":7,"text":"…"}`.
    pub fn request(line: &str) {
        if let Ok(c) = CString::new(line) {
            // SAFETY: the translator copies the string (String(cString:)) before returning
            unsafe { dw_translate_request(c.as_ptr()) }
        }
    }
}
