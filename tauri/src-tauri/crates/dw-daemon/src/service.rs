//! How the OS runs the daemon, installed and removed by the app ([`sync`], at each launch and when the switch of
//! Options › Data changes), started by the app as it quits ([`start`]):
//! - macOS: a LaunchAgent, `~/Library/LaunchAgents/<LABEL>.plist` (at login, background priority, restarted after a
//!   crash but not after its own exit, which is when the app opened);
//! - Windows: the value `DeepwaterDaemon` of `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (at login, no
//!   administrator rights needed);
//! - Linux: `~/.config/autostart/deepwater-daemon.desktop` (XDG autostart, every desktop session);
//! - iOS, Android: the OS schedules the background runs; the app's platform code is told through [`set_platform_hook`].
//! Each one points at this executable with `--daemon`; an app moved elsewhere rewrites it at its next launch. A test
//! profile (DW_PROFILE) or a debug build installs nothing unless DW_DAEMON_SERVICE=1.
use std::path::PathBuf;
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
use std::process::Command;

pub const LABEL: &str = "com.deepwater-terminal.Deepwater.daemon";

static HOOK: std::sync::OnceLock<fn(bool)> = std::sync::OnceLock::new();

/// Phones: the app's platform code that schedules or cancels the OS's background runs.
pub fn set_platform_hook(f: fn(bool)) {
    let _ = HOOK.set(f);
}

/// "launchagent" | "run-key" | "autostart" | "ios-background" | "android-work" | "".
pub fn mode() -> &'static str {
    if cfg!(target_os = "macos") {
        "launchagent"
    } else if cfg!(windows) {
        "run-key"
    } else if cfg!(target_os = "ios") {
        "ios-background"
    } else if cfg!(target_os = "android") {
        "android-work"
    } else if cfg!(target_os = "linux") {
        "autostart"
    } else {
        ""
    }
}

/// Whether this run may touch the OS's login items (not a test profile, not a debug build, unless asked).
fn allowed() -> bool {
    if std::env::var_os("DW_DAEMON_SERVICE").is_some_and(|v| v == "1") {
        return true;
    }
    dw_core::paths::profile_dir().is_none() && !cfg!(debug_assertions)
}

/// The command the OS runs: this executable (an AppImage: the image itself) with `--daemon`.
pub fn program() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("APPIMAGE").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(p));
    }
    std::env::current_exe().ok()
}

/// Installs (on) or removes (off) the OS's start of the daemon; idempotent, rewrites only what changed.
pub fn sync(on: bool) -> Result<(), String> {
    if cfg!(any(target_os = "ios", target_os = "android")) {
        if let Some(h) = HOOK.get() {
            h(on);
        }
        return Ok(());
    }
    if !allowed() {
        log::info!("[daemon] test profile or debug build: the login item is left as it is");
        return Ok(());
    }
    let r = if on { install() } else { remove() };
    if let Err(e) = &r {
        log::warn!("[daemon] {}: {e}", if on { "install" } else { "removal" });
    }
    r
}

/// Starts the daemon now (the app is quitting and has let its instance lock go).
pub fn start() {
    if !allowed() || cfg!(any(target_os = "ios", target_os = "android")) {
        return;
    }
    #[cfg(target_os = "macos")]
    {
        // through launchd, so it is the one instance launchd knows (restarted after a crash)
        if let Some(uid) = uid() {
            if Command::new("launchctl").args(["kickstart", &format!("gui/{uid}/{LABEL}")]).status().map(|s| s.success()).unwrap_or(false) {
                return;
            }
        }
    }
    spawn_detached();
}

pub(crate) fn spawn_detached() {
    let Some(exe) = program() else { return };
    let mut c = std::process::Command::new(exe);
    c.arg("--daemon").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // no console, not in the app's process group (it outlives the app)
        c.creation_flags(0x0800_0000 | 0x0000_0008 | 0x0000_0200); // CREATE_NO_WINDOW | DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0); // not in the app's group: a terminal's Ctrl+C on the app does not end it
    }
    if let Err(e) = c.spawn() {
        log::warn!("[daemon] cannot start it: {e}");
    }
}

// ------------------------------------------------------------------------------------------------ macOS
#[cfg(target_os = "macos")]
fn uid() -> Option<String> {
    let o = Command::new("id").arg("-u").output().ok()?;
    let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
    (!s.is_empty()).then_some(s)
}
#[cfg(target_os = "macos")]
fn plist_path() -> Option<PathBuf> {
    Some(dirs::home_dir()?.join("Library/LaunchAgents").join(format!("{LABEL}.plist")))
}
fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}
/// The LaunchAgent: at login, background priority (throttled CPU and I/O, coalesced timers), restarted after a crash
/// (not after its own exit: the app opened, or it is turned off).
pub fn plist(exe: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>{LABEL}</string>
	<key>ProgramArguments</key>
	<array>
		<string>{}</string>
		<string>--daemon</string>
	</array>
	<key>RunAtLoad</key>
	<true/>
	<key>KeepAlive</key>
	<dict>
		<key>SuccessfulExit</key>
		<false/>
	</dict>
	<key>ThrottleInterval</key>
	<integer>60</integer>
	<key>ProcessType</key>
	<string>Background</string>
	<key>LowPriorityIO</key>
	<true/>
	<key>Nice</key>
	<integer>10</integer>
</dict>
</plist>
"#,
        xml(exe)
    )
}

/// Why a LaunchAgent must not point at `exe` (None: it may): a copy macOS runs from a randomised read-only mount (App
/// Translocation, an app opened from Downloads before it was moved) is gone after the next reboot, and one on a mounted
/// volume (/Volumes: the disk image it came in, an external drive) is not there at login unless still mounted; the
/// daemon started at login would fail each time. The login item already installed, if any, is then kept.
pub fn transient_location(exe: &str) -> Option<&'static str> {
    if exe.contains("/AppTranslocation/") {
        Some("a translocated copy (move Deepwater to Applications)")
    } else if exe.starts_with("/Volumes/") {
        Some("a mounted volume (the disk image, or a drive that may not be there at login)")
    } else {
        None
    }
}

#[cfg(target_os = "macos")]
fn install() -> Result<(), String> {
    let exe = program().ok_or("no executable path")?;
    if let Some(why) = transient_location(&exe.to_string_lossy()) {
        log::info!("[daemon] running from {why}: the LaunchAgent is left as it is ({})", exe.display());
        return Ok(());
    }
    let path = plist_path().ok_or("no home folder")?;
    let text = plist(&exe.to_string_lossy());
    if std::fs::read_to_string(&path).ok().as_deref() == Some(text.as_str()) {
        return Ok(());
    }
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, &text).map_err(|e| e.to_string())?;
    let uid = uid().ok_or("no user id")?;
    // a previous one (another path) out first; then loaded: it starts at once, sees the app open and ends
    let _ = Command::new("launchctl").args(["bootout", &format!("gui/{uid}/{LABEL}")]).output();
    let o = Command::new("launchctl").args(["bootstrap", &format!("gui/{uid}"), &path.to_string_lossy()]).output().map_err(|e| e.to_string())?;
    if !o.status.success() {
        return Err(format!("launchctl bootstrap: {}", String::from_utf8_lossy(&o.stderr).trim()));
    }
    log::info!("[daemon] LaunchAgent installed ({})", path.display());
    Ok(())
}
#[cfg(target_os = "macos")]
fn remove() -> Result<(), String> {
    let path = plist_path().ok_or("no home folder")?;
    if let Some(uid) = uid() {
        let _ = Command::new("launchctl").args(["bootout", &format!("gui/{uid}/{LABEL}")]).output();
    }
    if path.exists() {
        std::fs::remove_file(&path).map_err(|e| e.to_string())?;
        log::info!("[daemon] LaunchAgent removed");
    }
    Ok(())
}
#[cfg(target_os = "macos")]
pub fn installed() -> bool {
    plist_path().map(|p| p.exists()).unwrap_or(false)
}

// ------------------------------------------------------------------------------------------------ Windows
#[cfg(windows)]
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(windows)]
const RUN_VALUE: &str = "DeepwaterDaemon";
#[cfg(windows)]
fn reg(args: &[&str]) -> std::io::Result<std::process::Output> {
    use std::os::windows::process::CommandExt;
    Command::new("reg").args(args).creation_flags(0x0800_0000).output()
}
#[cfg(windows)]
fn run_command() -> Option<String> {
    Some(format!("\"{}\" --daemon", program()?.to_string_lossy()))
}
#[cfg(windows)]
fn install() -> Result<(), String> {
    let cmd = run_command().ok_or("no executable path")?;
    if let Ok(o) = reg(&["query", RUN_KEY, "/v", RUN_VALUE]) {
        if o.status.success() && String::from_utf8_lossy(&o.stdout).contains(&cmd) {
            return Ok(());
        }
    }
    let o = reg(&["add", RUN_KEY, "/v", RUN_VALUE, "/t", "REG_SZ", "/d", &cmd, "/f"]).map_err(|e| e.to_string())?;
    if !o.status.success() {
        return Err(format!("reg add: {}", String::from_utf8_lossy(&o.stderr).trim()));
    }
    log::info!("[daemon] login item installed");
    Ok(())
}
#[cfg(windows)]
fn remove() -> Result<(), String> {
    if installed() {
        let o = reg(&["delete", RUN_KEY, "/v", RUN_VALUE, "/f"]).map_err(|e| e.to_string())?;
        if !o.status.success() {
            return Err(format!("reg delete: {}", String::from_utf8_lossy(&o.stderr).trim()));
        }
        log::info!("[daemon] login item removed");
    }
    Ok(())
}
#[cfg(windows)]
pub fn installed() -> bool {
    reg(&["query", RUN_KEY, "/v", RUN_VALUE]).map(|o| o.status.success()).unwrap_or(false)
}

// ------------------------------------------------------------------------------------------------ Linux
#[cfg(target_os = "linux")]
fn desktop_path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("autostart").join("deepwater-daemon.desktop"))
}
/// The XDG autostart entry (desktop entry spec: an argument with spaces is quoted, `"` `` ` `` `$` `\` escaped).
pub fn desktop_entry(exe: &str) -> String {
    let q = exe.replace('\\', "\\\\").replace('"', "\\\"").replace('`', "\\`").replace('$', "\\$");
    format!(
        "[Desktop Entry]\nType=Application\nName=Deepwater (background data)\nComment=Keeps Deepwater's data fresh while it is closed\nExec=\"{q}\" --daemon\nTerminal=false\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n"
    )
}
#[cfg(target_os = "linux")]
fn install() -> Result<(), String> {
    let exe = program().ok_or("no executable path")?;
    let path = desktop_path().ok_or("no config folder")?;
    let text = desktop_entry(&exe.to_string_lossy());
    if std::fs::read_to_string(&path).ok().as_deref() == Some(text.as_str()) {
        return Ok(());
    }
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    log::info!("[daemon] autostart entry installed ({})", path.display());
    Ok(())
}
#[cfg(target_os = "linux")]
fn remove() -> Result<(), String> {
    if let Some(p) = desktop_path().filter(|p| p.exists()) {
        std::fs::remove_file(&p).map_err(|e| e.to_string())?;
        log::info!("[daemon] autostart entry removed");
    }
    Ok(())
}
#[cfg(target_os = "linux")]
pub fn installed() -> bool {
    desktop_path().map(|p| p.exists()).unwrap_or(false)
}

// ------------------------------------------------------------------------------------------------ phones
#[cfg(any(target_os = "ios", target_os = "android"))]
fn install() -> Result<(), String> {
    Ok(())
}
#[cfg(any(target_os = "ios", target_os = "android"))]
fn remove() -> Result<(), String> {
    Ok(())
}
#[cfg(any(target_os = "ios", target_os = "android"))]
pub fn installed() -> bool {
    crate::enabled()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_items_quote_the_path() {
        let p = plist("/Applications/A & B.app/Contents/MacOS/deepwater");
        assert!(p.contains("<string>/Applications/A &amp; B.app/Contents/MacOS/deepwater</string>"));
        assert!(p.contains("<string>--daemon</string>") && p.contains(LABEL));
        let d = desktop_entry("/home/u/My Apps/Deepwater$1.AppImage");
        assert!(d.contains("Exec=\"/home/u/My Apps/Deepwater\\$1.AppImage\" --daemon"));
    }

    #[test]
    fn no_login_item_for_a_passing_copy() {
        assert!(transient_location("/private/var/folders/x1/abc/T/AppTranslocation/0F3A-11/d/Deepwater.app/Contents/MacOS/deepwater").is_some());
        assert!(transient_location("/Volumes/Deepwater/Deepwater.app/Contents/MacOS/deepwater").is_some());
        assert!(transient_location("/Applications/Deepwater.app/Contents/MacOS/deepwater").is_none());
        assert!(transient_location("/Users/u/Applications/Deepwater.app/Contents/MacOS/deepwater").is_none());
    }
}
