//! deepwater-llm, the local model runner of AI › Agents (the Qt app's helpers/llm/main.cpp on the vendored
//! third_party/llama.cpp, MIT). `build.rs` builds it with CMake (the Qt app's llama.cpp options: Metal on Apple,
//! GGML_NATIVE off, static) and puts it
//!   - next to the executables of this build (target/<profile>/deepwater-llm), where the app and the dev bridge find it
//!     at run time, as the Qt app finds Deepwater.app/Contents/MacOS/deepwater-llm;
//!   - in src-tauri/binaries/deepwater-llm-<target triple>, the Tauri sidecar (tauri.conf.json bundle.externalBin), which
//!     the bundler copies next to the app's executable (as `deepwater-llm`).
//! `DW_LLM_SKIP=1` skips the build (no local model can run then: AI › Agents says the runner is missing). Never built for
//! iOS or Android (an app cannot start another program there; the Qt app's CMakeLists.txt `if(NOT IOS)`).
use std::path::PathBuf;

/// File name of the runner on this system.
pub const NAME: &str = if cfg!(windows) { "deepwater-llm.exe" } else { "deepwater-llm" };

/// The runner next to the running executable (the app bundle's Contents/MacOS, or target/<profile> in development; a
/// test binary in target/<profile>/deps looks one folder up).
pub fn path() -> Option<PathBuf> {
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
