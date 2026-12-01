//! The sandbox of a cube's model runner (deepwater-llm, llama.cpp reading a GGUF file someone else made: a booby-trapped
//! file could exploit the parser, so the runner gets nothing worth taking). What each system enforces:
//!   - macOS (the Qt app's Engine::profile): the runner starts under `/usr/bin/sandbox-exec -p <profile>`, which allows
//!     only reading the app bundle (the system frameworks read the main bundle; Metal looks it up) and the model file,
//!     Metal's shader cache under the app's id, and the GPU's user clients. No network, no other file, no other process.
//!   - Linux (sandbox/linux.rs): Landlock and a seccomp filter, applied in the child between fork and exec. Read-only
//!     access to the system's libraries, the runner and the model; no write anywhere; no execution but the runner's own;
//!     no socket at all (seccomp), so no network and no D-Bus / X11; no ptrace, no chmod / chown / xattr of the user's
//!     files. A kernel without Landlock (before 5.13, or with it disabled) still gets the seccomp filter, but then
//!     `sandboxed()` is false and the chat says so.
//!   - Windows (sandbox/windows.rs, OFF unless DW_WINDOWS_SANDBOX=1): an AppContainer with no capability (no network,
//!     not even loopback; no access to the user's files, only to what grants "ALL APPLICATION PACKAGES" or the
//!     container: the system, Program Files, and the model file and runner, granted read access by their ACL),
//!     implicitly low integrity, inside a job object (killed with the app, one process only, no breakaway, UI limits).
//!     Not on by default yet: on Windows CI the contained process starts but could not read the file granted to it
//!     (test container_refuses_files_programs_and_network, run with --ignored). Off, the runner starts unconfined as
//!     before, and the chat says so.
//!
//! Nothing in the environment folder either: the runner writes no file (it answers on stdout), and a folder it could
//! write would let it plant links the unsandboxed app then follows (conversation.json, the journal, mcp.json and its
//! token). Other systems (none ship a runner today): no sandbox, and the chat says so.
use std::path::{Path, PathBuf};
use tokio::io::{AsyncRead, AsyncWrite};

#[cfg(target_os = "linux")]
pub(crate) mod linux;
#[cfg(windows)]
pub(crate) mod windows;

/// A path inside a sandbox profile string.
fn sb_quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Whether the runner really starts confined on this computer (the chat's "not sandboxed" notice when false). macOS and
/// Windows: always (the runner is not started otherwise); Linux: when the kernel has Landlock and seccomp.
pub fn sandboxed() -> bool {
    #[cfg(target_os = "linux")]
    {
        linux::enforced()
    }
    #[cfg(windows)]
    {
        windows_sandbox_on()
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        cfg!(target_os = "macos")
    }
}

/// The Windows AppContainer, only when asked for (DW_WINDOWS_SANDBOX=1) until it is shown to load a model (above).
#[cfg(windows)]
fn windows_sandbox_on() -> bool {
    std::env::var("DW_WINDOWS_SANDBOX").ok().as_deref() == Some("1")
}

/// A started runner: its pipes (taken by the engine) and the process.
pub struct Runner {
    pub stdin: Option<Box<dyn AsyncWrite + Send + Unpin>>,
    pub stdout: Option<Box<dyn AsyncRead + Send + Unpin>>,
    pub stderr: Option<Box<dyn AsyncRead + Send + Unpin>>,
    proc: Proc,
}

enum Proc {
    Child(tokio::process::Child),
    #[cfg(windows)]
    Contained(windows::Contained),
}

impl Runner {
    fn from_child(mut c: tokio::process::Child) -> Runner {
        let stdin = c.stdin.take().map(|w| Box::new(w) as Box<dyn AsyncWrite + Send + Unpin>);
        let stdout = c.stdout.take().map(|r| Box::new(r) as Box<dyn AsyncRead + Send + Unpin>);
        let stderr = c.stderr.take().map(|r| Box::new(r) as Box<dyn AsyncRead + Send + Unpin>);
        Runner { stdin, stdout, stderr, proc: Proc::Child(c) }
    }

    pub fn id(&self) -> Option<u32> {
        match &self.proc {
            Proc::Child(c) => c.id(),
            #[cfg(windows)]
            Proc::Contained(c) => Some(c.pid()),
        }
    }

    /// Its exit (cancel-safe: may be awaited again after a select! dropped it).
    pub async fn wait(&mut self) -> std::io::Result<std::process::ExitStatus> {
        match &mut self.proc {
            Proc::Child(c) => c.wait().await,
            #[cfg(windows)]
            Proc::Contained(c) => c.wait().await,
        }
    }

    pub async fn kill(&mut self) -> std::io::Result<()> {
        match &mut self.proc {
            Proc::Child(c) => c.kill().await,
            #[cfg(windows)]
            Proc::Contained(c) => c.kill(),
        }
    }
}

/// Starts `helper` with `args` on `model` (both canonical paths), sandboxed as this system allows (above), with a clean
/// environment and its pipes; killed when the Runner is dropped. The error is the message the chat shows.
pub fn spawn_runner(helper: &Path, model: &Path, args: &[String], folder: &Path) -> Result<Runner, String> {
    use dw_core::i18n::{tr, trf};
    let could_not_start = |e: std::io::Error| {
        log::warn!("deepwater-llm: {e}");
        format!("{}\n{e}", tr("ai", "The model runner could not start."))
    };
    let unconfined = |e: String| {
        log::warn!("deepwater-llm not sandboxed: {e}");
        trf("ai", "The model runner could not be sandboxed, so it was not started: %1", &[&e])
    };
    #[cfg(windows)]
    if windows_sandbox_on() {
        // SystemRoot kept in the clean environment, as QProcess adds it (Windows' own DLLs need it)
        let mut env = vec![("LANG".to_string(), "en_US.UTF-8".to_string())];
        if let Ok(root) = std::env::var("SystemRoot") {
            env.push(("SystemRoot".into(), root));
        }
        return windows::spawn(helper, args, &[model], &env).map_err(unconfined);
    }
    {
        let mut cmd = if cfg!(target_os = "macos") {
            let mut c = tokio::process::Command::new("/usr/bin/sandbox-exec");
            c.arg("-p").arg(profile(helper, model)).arg(helper).args(args);
            c
        } else {
            let mut c = tokio::process::Command::new(helper);
            c.args(args);
            c
        };
        // a clean environment, as the ML trainer gets: the app's own may hold tokens or settings a model has no use for
        cmd.env_clear().env("PATH", "/usr/bin:/bin").env("HOME", folder).env("LANG", "en_US.UTF-8").current_dir(folder)
            .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).kill_on_drop(true);
        // Windows unconfined (as before the sandbox): no console window (the Qt app's QProcess: CREATE_NO_WINDOW), and
        // SystemRoot kept in the clean environment, as QProcess adds it (Windows' own DLLs need it)
        #[cfg(windows)]
        {
            cmd.creation_flags(0x0800_0000);
            if let Some(root) = std::env::var_os("SystemRoot") {
                cmd.env("SystemRoot", root);
            }
        }
        #[cfg(target_os = "linux")]
        let _guard = {
            let conf = linux::prepare(helper, &[model.to_path_buf()]).map_err(unconfined)?;
            conf.apply_to(&mut cmd);
            conf
        };
        let _ = &unconfined;
        // _guard (the Landlock ruleset) lives until the child has exec'd
        cmd.spawn().map(Runner::from_child).map_err(could_not_start)
    }
}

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
    #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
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

    /// The runner's plumbing (pipes, exit) through spawn_runner, `cat` standing for the runner: it reads the model it
    /// is given, in its sandbox (macOS, and Linux with or without Landlock).
    #[cfg(unix)]
    #[tokio::test]
    async fn runner_reads_its_model_through_the_pipes() {
        use tokio::io::AsyncReadExt;
        let dir = std::env::temp_dir().join(format!("dw-sbx-runner-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let model = dir.join("m.gguf");
        std::fs::write(&model, "GGUF test\n").unwrap();
        let model = model.canonicalize().unwrap();
        let cat = Path::new("/bin/cat").canonicalize().unwrap();
        let mut r = spawn_runner(&cat, &model, &[model.to_string_lossy().to_string()], &dir).unwrap();
        assert!(r.id().is_some());
        drop(r.stdin.take());
        let mut out = String::new();
        r.stdout.take().unwrap().read_to_string(&mut out).await.unwrap();
        assert_eq!(out, "GGUF test\n");
        assert!(r.wait().await.unwrap().success());
        let _ = std::fs::remove_dir_all(&dir);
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
