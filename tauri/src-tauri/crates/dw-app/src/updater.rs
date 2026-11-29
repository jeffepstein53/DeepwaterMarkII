//! Deepwater's updates (header icon, the update dialog), from the GitHub releases of a public repository (the Qt app's
//! src/app/Updater: one release per version, checked at launch and on a notification, never by polling).
//!
//! 2.5.0 (2026-11-28): switched off, as in the Qt app. No repository and no topic are set (REPO and TOPIC empty):
//! State::Off, nothing is asked of anyone. What follows holds once they are set.
//!
//!   Releases   tag vX.Y.Z; the Tauri builds' assets (.github/workflows/tauri.yml): Deepwater-X.Y.Z-macos.dmg,
//!              -win64-setup.exe (NSIS), -linux.AppImage. Drafts and pre-releases are ignored; the newest version above
//!              this one that has this platform's file is offered. Its `digest` (sha256) is required.
//!   Detection  one check 6 s after launch, then the ntfy.sh topic the release workflow posts to, read as a JSON stream
//!              (one HTTP connection held open, reconnected 5 s … 5 min apart): a message only triggers a check against
//!              GitHub, so it needn't be trusted.
//!   Install    downloaded to the cache, its sha256 compared with GitHub's, then per platform:
//!              macOS   the .dmg mounted (hdiutil), its app's CFBundleShortVersionString checked, copied (ditto) beside
//!                      this one and swapped in (a copy outside an .app, e.g. `cargo run`, installs to /Applications), then
//!                      a shell waits for this process to end, removes the old app and opens the new one.
//!              Windows the NSIS installer run silently (/S) once Deepwater has quit, with the administrator's consent,
//!                      its fingerprint compared again just before; then Deepwater starts again.
//!              Linux   an AppImage ($APPIMAGE) is replaced by the new one (written beside it, then renamed) and started;
//!                      other installs (.deb) get the release page.
//!   Sources    "github-releases" and "ntfy" in the Sources tab; switched off there, nothing is asked.
//!   Test hooks DW_UPDATE_API=<base url> (a fake GitHub), DW_UPDATE_NTFY=<url>|off, DW_UPDATE_AUTO=1.
use chrono::{DateTime, Utc};
use dw_core::i18n::{tr, trf};
use dw_core::net;
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const REPO: &str = "";
const TOPIC: &str = "";

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading,
    Installing,
    Failed,
    Off,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    pub version: String,
    pub tag: String,
    pub name: String,
    pub notes: String,
    pub page: String,
    pub asset: String,
    pub asset_name: String,
    pub size: u64,
    pub sha256: String,
    pub published: Option<i64>,
}

struct U {
    state: State,
    latest: Release,
    error: String,
    progress: f64,
    last_check: Option<DateTime<Utc>>,
    started: bool,
    auto_install: bool,
}
fn u() -> &'static Mutex<U> {
    static S: OnceLock<Mutex<U>> = OnceLock::new();
    S.get_or_init(|| {
        Mutex::new(U { state: if switched_off() { State::Off } else { State::Idle }, latest: Release::default(), error: String::new(), progress: 0.0,
            last_check: None, started: false, auto_install: false })
    })
}

fn switched_off() -> bool {
    REPO.is_empty() && std::env::var("DW_UPDATE_API").map(|v| v.is_empty()).unwrap_or(true)
}
fn api_base() -> String {
    std::env::var("DW_UPDATE_API").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| "https://api.github.com".into())
}

pub fn platform_suffix() -> &'static str {
    if cfg!(target_os = "macos") {
        "-macos.dmg"
    } else if cfg!(windows) {
        "-win64-setup.exe"
    } else if cfg!(target_os = "android") {
        // tauri-android.yml's Deepwater-X.Y.Z-android.apk; an app cannot install itself: the release page is offered
        "-android.apk"
    } else if cfg!(target_os = "linux") {
        "-linux.AppImage"
    } else {
        ""
    }
}

/// macOS, Windows, and Linux when running from an AppImage.
pub fn can_install_itself() -> bool {
    if cfg!(target_os = "linux") {
        return std::env::var_os("APPIMAGE").is_some();
    }
    cfg!(target_os = "macos") || cfg!(windows)
}

fn version_tuple(v: &str) -> Option<(u64, u64, u64)> {
    let mut it = v.split('.').map(|x| x.parse::<u64>());
    let a = it.next()?.ok()?;
    let b = it.next().map(|x| x.ok()).unwrap_or(Some(0))?;
    let c = it.next().map(|x| x.ok()).unwrap_or(Some(0))?;
    if it.next().is_some() {
        return None;
    }
    Some((a, b, c))
}

fn set(state: State, error: &str) {
    {
        let mut g = u().lock();
        g.state = state;
        g.error = error.to_string();
    }
    dw_core::events::emit("update", json!({}));
}

pub fn status() -> Value {
    let g = u().lock();
    json!({
        "state": g.state, "current": dw_core::VERSION, "latest": g.latest, "error": g.error, "progress": g.progress,
        "lastCheck": g.last_check.map(|t| t.timestamp_millis()), "canInstallItself": can_install_itself(), "os": std::env::consts::OS,
    })
}

pub fn register_sources(r: &mut dw_core::Registry) {
    r.source(dw_core::Source {
        id: "github-releases".into(),
        publisher: "GitHub (Deepwater's releases)".into(),
        hosts: ["api.github.com", "github.com", "objects.githubusercontent.com", "release-assets.githubusercontent.com"].map(String::from).to_vec(),
        access: dw_core::Access::Keyless,
        pace_ms: 1000,
        data: "Deepwater's new versions: the update check and its download".into(),
        terms: "Public repository; GitHub's REST API without a token (60 requests an hour per address)".into(),
        ..Default::default()
    });
    r.source(dw_core::Source {
        id: "ntfy".into(),
        publisher: "ntfy.sh".into(),
        hosts: vec!["ntfy.sh".into()],
        access: dw_core::Access::Keyless,
        pace_ms: 1000,
        data: "A message when a new Deepwater version is published (one WebSocket, no polling)".into(),
        terms: "Public notification service; the topic carries only the new version's tag".into(),
        ..Default::default()
    });
}

pub fn start() {
    {
        let mut g = u().lock();
        if g.started {
            return;
        }
        g.started = true;
        g.auto_install = std::env::var("DW_UPDATE_AUTO").ok().as_deref() == Some("1");
    }
    // what an update left beside the app (the shell that started the new one removes it; a crash may not have)
    #[cfg(target_os = "macos")]
    if let Some(bundle) = app_bundle() {
        if let Some(parent) = bundle.parent() {
            let _ = std::fs::remove_dir_all(parent.join(".Deepwater-old.app"));
        }
    }
    if switched_off() {
        set(State::Off, "");
        return;
    }
    tokio::spawn(async {
        tokio::time::sleep(std::time::Duration::from_secs(6)).await;
        check().await;
        listen().await;
    });
}

pub async fn check() {
    if switched_off() {
        return;
    }
    let before = {
        let g = u().lock();
        if matches!(g.state, State::Checking | State::Downloading | State::Installing) {
            return;
        }
        g.state
    };
    if dw_core::sources::is_disabled("github-releases") {
        set(State::Failed, &tr("update", "The GitHub source is switched off in the Sources tab."));
        return;
    }
    set(State::Checking, "");
    let req = net::Request::get(format!("{}/repos/{}/releases?per_page=20", api_base(), REPO))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .stale_on_error(false)
        .no_store();
    let rep = net::fetch(req).await;
    u().lock().last_check = Some(Utc::now());
    if rep.ok() {
        on_releases(&rep.body);
        return;
    }
    let why = if rep.status == 403 || rep.status == 429 {
        tr("update", "GitHub limits how often it is asked; try again later.")
    } else if rep.error.is_empty() {
        format!("HTTP {}", rep.status)
    } else {
        rep.error.clone()
    };
    // a version already found stays offered
    let keep = before == State::Available && !u().lock().latest.version.is_empty();
    set(if keep { State::Available } else { State::Failed }, &why);
}

fn on_releases(body: &[u8]) {
    let list: Vec<Value> = serde_json::from_slice(body).unwrap_or_default();
    let suffix = platform_suffix();
    let cur = version_tuple(dw_core::VERSION).unwrap_or((0, 0, 0));
    let mut best: Option<((u64, u64, u64), Release)> = None;
    for o in &list {
        if o["draft"].as_bool().unwrap_or(false) || o["prerelease"].as_bool().unwrap_or(false) {
            continue;
        }
        let tag = o["tag_name"].as_str().unwrap_or("");
        let Some(ver) = tag.strip_prefix('v').and_then(version_tuple) else { continue }; // windows-0.1.0, ios-0.1.0: before the update system
        if best.as_ref().map(|(b, _)| ver <= *b).unwrap_or(false) {
            continue;
        }
        for a in o["assets"].as_array().cloned().unwrap_or_default() {
            let name = a["name"].as_str().unwrap_or("");
            if suffix.is_empty() || !name.to_lowercase().ends_with(&suffix.to_lowercase()) {
                continue;
            }
            let digest = a["digest"].as_str().unwrap_or("");
            let sha = digest.strip_prefix("sha256:").filter(|h| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit())).unwrap_or("").to_lowercase();
            best = Some((ver, Release {
                version: tag[1..].to_string(),
                tag: tag.into(),
                name: o["name"].as_str().unwrap_or("").into(),
                notes: o["body"].as_str().unwrap_or("").into(),
                page: o["html_url"].as_str().unwrap_or("").into(),
                asset: a["browser_download_url"].as_str().unwrap_or("").into(),
                asset_name: name.into(),
                size: a["size"].as_u64().unwrap_or(0),
                sha256: sha,
                published: o["published_at"].as_str().and_then(|s| DateTime::parse_from_rfc3339(s).ok()).map(|t| t.timestamp_millis()),
            }));
            break;
        }
    }
    match best {
        Some((v, r)) if v > cur => {
            let auto = {
                let mut g = u().lock();
                g.latest = r;
                std::mem::take(&mut g.auto_install)
            };
            set(State::Available, "");
            if auto {
                tokio::spawn(install());
            }
        }
        _ => {
            u().lock().latest = Release::default();
            set(State::UpToDate, "");
        }
    }
}

// The release topic as a JSON stream: one line per event ("open", "keepalive", "message"); only a message means a release.
// The stream is long-lived, so it is read with the shared client directly (dw_core::net::client), its host's switch and
// health respected as net::fetch would.
async fn listen() {
    let env = std::env::var("DW_UPDATE_NTFY").unwrap_or_default();
    if env == "off" || (env.is_empty() && TOPIC.is_empty()) {
        return;
    }
    let url = if env.is_empty() { format!("https://ntfy.sh/{TOPIC}/json") } else { env };
    let mut backoff = 5u64;
    let mut was_connected = false;
    loop {
        if dw_core::sources::is_disabled("ntfy") {
            return;
        }
        if let Ok(resp) = net::client().get(&url).header("User-Agent", net::USER_AGENT).send().await {
            if resp.status().is_success() {
                dw_core::sources::record_result("ntfy.sh", true, "");
                backoff = 5;
                if was_connected {
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                    check().await; // a release may have been published while the connection was down
                }
                was_connected = true;
                let mut resp = resp;
                let mut buf = Vec::new();
                while let Ok(Some(chunk)) = resp.chunk().await {
                    buf.extend_from_slice(&chunk);
                    while let Some(nl) = buf.iter().position(|&b| b == b'\n') {
                        let line: Vec<u8> = buf.drain(..=nl).collect();
                        if serde_json::from_slice::<Value>(&line).ok().and_then(|v| v["event"].as_str().map(|s| s == "message")).unwrap_or(false) {
                            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                            check().await;
                        }
                    }
                }
            } else {
                dw_core::sources::record_result("ntfy.sh", false, &format!("HTTP {}", resp.status().as_u16()));
            }
        }
        tokio::time::sleep(std::time::Duration::from_secs(backoff)).await;
        backoff = (backoff * 2).min(300);
    }
}

fn sha256_file(p: &Path) -> String {
    std::fs::read(p).map(|b| hex::encode(Sha256::digest(&b))).unwrap_or_default()
}

/// Download + install + start again (macOS, Windows, AppImage); otherwise the release page is opened by the interface.
pub async fn install() {
    let r = {
        let g = u().lock();
        if g.state != State::Available || g.latest.version.is_empty() {
            return;
        }
        g.latest.clone()
    };
    if !can_install_itself() {
        return;
    }
    if r.sha256.is_empty() {
        set(State::Available, &tr("update", "GitHub gives no fingerprint for this file: it is not installed."));
        return;
    }
    let dir = dw_core::paths::cache("updates");
    let file = dir.join(&r.asset_name);
    if std::fs::metadata(&file).map(|m| m.len() == r.size && r.size > 0).unwrap_or(false) && sha256_file(&file) == r.sha256 {
        install_file(file, r).await;
        return;
    }
    let host = url::Url::parse(&r.asset).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default();
    if dw_core::sources::is_host_disabled(&host) {
        set(State::Available, &tr("update", "The GitHub source is switched off in the Sources tab."));
        return;
    }
    u().lock().progress = 0.0;
    set(State::Downloading, "");
    let rep = net::fetch(net::Request::get(&r.asset).header("Accept", "application/octet-stream").timeout_ms(30 * 60 * 1000).no_store().stale_on_error(false)).await;
    u().lock().progress = 1.0;
    if !rep.ok() {
        let e = if rep.error.is_empty() { format!("HTTP {}", rep.status) } else { rep.error.clone() };
        set(State::Available, &e);
        return;
    }
    if r.size > 0 && rep.body.len() as u64 != r.size {
        set(State::Available, &tr("update", "The download was incomplete; try again."));
        return;
    }
    if hex::encode(Sha256::digest(rep.body.as_slice())) != r.sha256 {
        set(State::Available, &tr("update", "The downloaded file is not the one GitHub describes (its fingerprint differs): it has been deleted."));
        return;
    }
    let part = dir.join(format!("{}.part", r.asset_name));
    if std::fs::write(&part, rep.body.as_slice()).is_err() || std::fs::rename(&part, &file).is_err() {
        set(State::Available, &tr("update", "The downloaded file could not be kept."));
        return;
    }
    install_file(file, r).await;
}

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

#[cfg(target_os = "macos")]
fn app_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    let b = exe.parent()?.parent()?.parent()?.to_path_buf();
    b.extension().map(|e| e == "app").unwrap_or(false).then_some(b)
}

async fn install_file(file: PathBuf, r: Release) {
    set(State::Installing, "");
    let res = tokio::task::spawn_blocking(move || put_in_place(&file, &r)).await.unwrap_or_else(|e| Err(e.to_string()));
    match res {
        Ok(()) => std::process::exit(0), // the detached script waits for this process to end, then starts the new one
        Err(e) => set(State::Available, &e),
    }
}

#[cfg(target_os = "macos")]
fn put_in_place(dmg: &Path, r: &Release) -> Result<(), String> {
    use std::process::Command;
    let run = |prog: &str, args: &[&str]| -> Result<(), String> {
        let o = Command::new(prog).args(args).output().map_err(|e| format!("{prog}: {e}"))?;
        if o.status.success() { Ok(()) } else {
            Err(format!("{}: {}", Path::new(prog).file_name().unwrap_or_default().to_string_lossy(), String::from_utf8_lossy(&o.stdout).trim().chars().take(300).collect::<String>()))
        }
    };
    let mnt = std::env::temp_dir().join(format!("deepwater-update-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&mnt);
    let mnt_s = mnt.display().to_string();
    run("/usr/bin/hdiutil", &["attach", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint", &mnt_s, &dmg.display().to_string()])?;
    let detach = || {
        let _ = Command::new("/usr/bin/hdiutil").args(["detach", &mnt_s, "-force"]).output();
        let _ = std::fs::remove_dir(&mnt);
    };
    let src = mnt.join("Deepwater.app");
    let plist = std::fs::read_to_string(src.join("Contents/Info.plist")).unwrap_or_default();
    let version = regex::Regex::new(r"<key>CFBundleShortVersionString</key>\s*<string>([^<]+)</string>").unwrap()
        .captures(&plist).map(|c| c[1].trim().to_string()).unwrap_or_default();
    if version != r.version {
        detach();
        return Err(trf("update", "The downloaded app is version %1, not %2.", &[if version.is_empty() { "?" } else { &version }, &r.version]));
    }
    // a copy outside an .app bundle (a development build): installs to /Applications instead
    let target = match app_bundle() {
        Some(b) if b.parent().map(|p| std::fs::metadata(p).map(|m| !m.permissions().readonly()).unwrap_or(false)).unwrap_or(false) => b,
        _ => {
            let apps = PathBuf::from("/Applications");
            let t = if std::fs::metadata(&apps).map(|m| !m.permissions().readonly()).unwrap_or(false) { apps } else { dirs::home_dir().unwrap_or_default().join("Applications") };
            let _ = std::fs::create_dir_all(&t);
            t.join("Deepwater.app")
        }
    };
    let parent = target.parent().unwrap().to_path_buf();
    let staged = parent.join(".Deepwater-update.app");
    let old = parent.join(".Deepwater-old.app");
    let _ = std::fs::remove_dir_all(&staged);
    if let Err(e) = run("/usr/bin/ditto", &[&src.display().to_string(), &staged.display().to_string()]) {
        detach();
        let _ = std::fs::remove_dir_all(&staged);
        return Err(e);
    }
    detach();
    let _ = std::fs::remove_dir_all(&old);
    let no_perm = || trf("update", "%1 could not be replaced (no permission to write there).", &[&target.display().to_string()]);
    if target.exists() && std::fs::rename(&target, &old).is_err() {
        let _ = std::fs::remove_dir_all(&staged);
        return Err(no_perm());
    }
    if std::fs::rename(&staged, &target).is_err() {
        let _ = std::fs::rename(&old, &target);
        return Err(no_perm());
    }
    // once this process has quit: remove the old app, start the new one (directly in a test profile, so it keeps the
    // profile's environment; otherwise through Launch Services)
    let start = if dw_core::paths::profile_dir().is_some() {
        format!("{} >/dev/null 2>&1 &", shell_quote(&target.join("Contents/MacOS/deepwater").display().to_string()))
    } else {
        format!("/usr/bin/open -n {}", shell_quote(&target.display().to_string()))
    };
    let script = format!("while kill -0 {} 2>/dev/null; do sleep 0.2; done; rm -rf {}; {}", std::process::id(), shell_quote(&old.display().to_string()), start);
    Command::new("/bin/sh").args(["-c", &script]).spawn().map(|_| ()).map_err(|_| trf("update", "Installed in %1; start it from there.", &[&target.display().to_string()]))
}

#[cfg(windows)]
fn put_in_place(exe: &Path, r: &Release) -> Result<(), String> {
    // The NSIS installer replaces the files Deepwater runs from: it starts once this process has quit, with the
    // administrator's consent, silently (/S); its fingerprint is compared once more just before it runs.
    let ps = |s: &str| format!("'{}'", s.replace('\'', "''"));
    let me = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
    let script = format!(
        "Wait-Process -Id {pid} -ErrorAction SilentlyContinue; \
         if ((Get-FileHash -LiteralPath {exe} -Algorithm SHA256).Hash -eq '{sha}') {{ \
           try {{ $p = Start-Process -FilePath {exe} -ArgumentList '/S' -Verb RunAs -Wait -PassThru -ErrorAction Stop }} catch {{ $p = $null }} }}; \
         Start-Process -FilePath {me}",
        pid = std::process::id(), exe = ps(&exe.display().to_string()), sha = r.sha256.to_uppercase(), me = ps(&me));
    std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-Command", &script])
        .spawn()
        .map(|_| ())
        .map_err(|_| trf("update", "The installer could not be started; run %1 yourself.", &[&exe.display().to_string()]))
}

#[cfg(target_os = "linux")]
fn put_in_place(file: &Path, _r: &Release) -> Result<(), String> {
    let Some(app) = std::env::var_os("APPIMAGE").map(PathBuf::from) else { return Err(String::new()) };
    let staged = app.with_extension("AppImage.update");
    std::fs::copy(file, &staged).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o755));
    }
    std::fs::rename(&staged, &app).map_err(|_| trf("update", "%1 could not be replaced (no permission to write there).", &[&app.display().to_string()]))?;
    let script = format!("while kill -0 {} 2>/dev/null; do sleep 0.2; done; {} >/dev/null 2>&1 &", std::process::id(), shell_quote(&app.display().to_string()));
    std::process::Command::new("/bin/sh").args(["-c", &script]).spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
fn put_in_place(_file: &Path, _r: &Release) -> Result<(), String> {
    Err(String::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions() {
        assert!(version_tuple("2.5.1").unwrap() > version_tuple("2.5.0").unwrap());
        assert_eq!(version_tuple("3"), Some((3, 0, 0)));
        assert!(version_tuple("2.x").is_none());
    }
}
