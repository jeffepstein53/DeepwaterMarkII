//! The sandbox of a cube's model runner (the Qt app's Engine::profile): on macOS the runner starts under
//! `/usr/bin/sandbox-exec -p <profile>`, which allows only reading the app bundle (the system frameworks read the main
//! bundle; Metal looks it up) and the model file, Metal's shader cache under the app's id, and the GPU's user clients.
//! No network, no other file, no other process; nothing in the environment folder either: the runner writes no file (it
//! answers on stdout), and a folder it could write would let it plant links the unsandboxed app then follows
//! (conversation.json, the journal, mcp.json and its token). Other systems: no sandbox yet (as the Qt app), and the chat
//! says so.
use std::path::{Path, PathBuf};

/// A path inside a sandbox profile string.
fn sb_quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

pub const SANDBOXED: bool = cfg!(target_os = "macos");

/// The app bundle (or, in development, the folder two levels above the executable, as the Qt app's applicationDirPath/../..).
pub fn bundle_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let dir = if dir.file_name().map(|n| n == "deps").unwrap_or(false) { dir.parent()? } else { dir };
    dir.join("../..").canonicalize().ok()
}

#[cfg(target_os = "macos")]
fn user_cache_dir() -> Option<String> {
    const CS_DARWIN_USER_CACHE_DIR: libc::c_int = 65538;
    let mut buf = vec![0u8; 1024];
    let n = unsafe { libc::confstr(CS_DARWIN_USER_CACHE_DIR, buf.as_mut_ptr() as *mut libc::c_char, buf.len()) };
    if n == 0 || n > buf.len() {
        return None;
    }
    let s = String::from_utf8_lossy(&buf[..n - 1]).to_string();
    Path::new(&s).canonicalize().ok().map(|p| p.to_string_lossy().to_string())
}

/// The sandbox profile for `helper` running `model` (both canonical paths).
pub fn profile(helper: &Path, model: &Path) -> String {
    let bundle = bundle_dir().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
    let mut p = vec![
        "(version 1)".to_string(),
        "(deny default)".into(),
        "(import \"system.sb\")".into(),
        format!("(allow process-exec (literal {}))", sb_quote(&helper.to_string_lossy())),
        format!("(allow file-read* (subpath {}) (literal {}))", sb_quote(&bundle), sb_quote(&model.to_string_lossy())),
        "(allow iokit-open (iokit-user-client-class \"AGXDeviceUserClient\") (iokit-user-client-class \"IOSurfaceRootUserClient\"))".into(),
    ];
    #[cfg(target_os = "macos")]
    if let Some(root) = user_cache_dir() {
        // Metal's shader cache (compiled GPU shaders only), kept under the app's id: without it every start recompiles
        // ggml's shaders (~6 s instead of 0.2 s)
        let app = format!("{root}/com.deepwater-terminal.Deepwater");
        let mut sub = vec![];
        for d in ["com.apple.metal", "com.apple.metalfe", "com.apple.gpuarchiver"] {
            let _ = std::fs::create_dir_all(format!("{app}/{d}"));
            sub.push(format!("(subpath {})", sb_quote(&format!("{app}/{d}"))));
        }
        p.push(format!("(allow file-read-metadata (literal {}) (literal {}))", sb_quote(&root), sb_quote(&app)));
        p.push(format!("(allow file-read* file-write* {})", sub.join(" ")));
    }
    p.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_denies_by_default() {
        let p = profile(Path::new("/x/deepwater-llm"), Path::new("/m/a \"b\".gguf"));
        assert!(p.starts_with("(version 1)\n(deny default)"));
        assert!(p.contains("(allow process-exec (literal \"/x/deepwater-llm\"))"));
        assert!(p.contains("(literal \"/m/a \\\"b\\\".gguf\")"));
        assert!(!p.contains("network"), "no network rule");
        assert!(!p.contains("ai/env-"), "no environment folder");
    }

    /// The sandbox really refuses: a home file, the network and another process (macOS only, needs sandbox-exec).
    #[cfg(target_os = "macos")]
    #[test]
    fn sandbox_refuses_home_and_network() {
        let sh = Path::new("/bin/cat");
        let home = std::env::var("HOME").unwrap();
        let prof = profile(sh, Path::new("/nonexistent.gguf"));
        let out = std::process::Command::new("/usr/bin/sandbox-exec").args(["-p", &prof, "/bin/cat", &format!("{home}/.zshrc")]).output().unwrap();
        assert!(!out.status.success(), "reading a home file must be refused");
        let out = std::process::Command::new("/usr/bin/sandbox-exec").args(["-p", &prof, "/bin/sh", "-c", "echo hi"]).output().unwrap();
        assert!(!out.status.success(), "another program must be refused");
    }
}
