//! Deepwater's updates (header icon, the update dialog), from the GitHub releases of a public repository (the Qt app's
//! src/app/Updater: one release per version, checked at launch and on a notification, never by polling).
//!
//! 2.5.0 (2026-11-28): switched off, as in the Qt app (REPO and TOPIC empty: State::Off, nothing is asked of anyone).
//! 2.6.0 (2026-11-30): REPO is this repository's GitHub releases; TOPIC stays empty, so the check is made at launch only
//! (no connection held open to ntfy.sh).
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
//!                      its fingerprint compared again just before, every process running the installed Deepwater.exe
//!                      stopped first (Claude Desktop's --mcp-stdio link held it), the installed version checked after;
//!                      then Deepwater starts again, or with `--update-failed <why>` when it was not installed. Only the
//!                      copy installed in Program Files\Deepwater installs itself (a .zip copy gets the release page).
//!              Linux   an AppImage ($APPIMAGE) is replaced by the new one (written beside it, then renamed) and started;
//!                      other installs (.deb) get the release page.
//!   Sources    "github-releases" and "ntfy" in the Sources tab; switched off there, nothing is asked.
//!   Download   streamed to <file>.part in the cache, its progress every 1 % (the header's ring, the update window).
//!   Test hooks DW_UPDATE_API=<base url> (a fake GitHub), DW_UPDATE_NTFY=<url>|off, DW_UPDATE_AUTO=1.
//!   Flag       --update-failed fingerprint|refused|incomplete|failed:<code> (Windows): started again by an update that
//!              was not installed; the update window opens and says why.
use chrono::{DateTime, Utc};
use dw_core::i18n::{tr, trf};
use dw_core::net;
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const REPO: &str = "jeffepstein53/DeepwaterMarkII";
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
    /// why the previous update was not installed (--update-failed), said with the next check's answer
    install_failed: String,
}
fn u() -> &'static Mutex<U> {
    static S: OnceLock<Mutex<U>> = OnceLock::new();
    S.get_or_init(|| {
        Mutex::new(U { state: if switched_off() { State::Off } else { State::Idle }, latest: Release::default(), error: String::new(), progress: 0.0,
            last_check: None, started: false, auto_install: false, install_failed: String::new() })
    })
}

fn switched_off() -> bool {
    REPO.is_empty() && std::env::var("DW_UPDATE_API").map(|v| v.is_empty()).unwrap_or(true)
}
fn api_base() -> String {
    std::env::var("DW_UPDATE_API").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| "https://api.github.com".into())
}

pub fn platform_suffix() -> &'static str {
    // iOS (the Qt app's Updater::platformSuffix): the unsigned .ipa; the app cannot install it, the release page opens
    if cfg!(target_os = "ios") {
        "-ios.ipa"
    } else if cfg!(target_os = "macos") {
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

/// macOS, Windows when running from its installed folder, and Linux when running from an AppImage.
pub fn can_install_itself() -> bool {
    if cfg!(target_os = "linux") {
        return std::env::var_os("APPIMAGE").is_some();
    }
    if cfg!(windows) {
        return runs_from_install();
    }
    cfg!(target_os = "macos")
}

/// Windows: the installer always installs to Program Files\Deepwater; a copy run from the .zip (anywhere else) would
/// stay as it is while a second one appeared there, so it is offered the release page instead (the Qt app's
/// Updater::runsFromInstall).
#[cfg(windows)]
fn installed_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("ProgramFiles").unwrap_or_else(|| "C:\\Program Files".into())).join("Deepwater")
}
#[cfg(windows)]
fn runs_from_install() -> bool {
    let norm = |p: &Path| p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase();
    let here = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)).unwrap_or_default();
    !here.as_os_str().is_empty() && norm(&here) == norm(&installed_dir())
}
#[cfg(not(windows))]
fn runs_from_install() -> bool {
    true
}

/// `--update-failed <why>` (Windows): this Deepwater was started again by an update that was not installed.
fn update_failed_flag() -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    let i = args.iter().position(|a| a == "--update-failed")?;
    Some(args.get(i + 1).cloned().unwrap_or_default())
}

/// Before the window opens: an update that was not installed opens the update window (the Qt app's main.cpp).
pub fn on_launch() {
    if update_failed_flag().is_some() && std::env::var_os("DW_SHELL_OPEN").is_none() {
        std::env::set_var("DW_SHELL_OPEN", "updates");
    }
}

fn failed_install_text(why: &str) -> String {
    match why {
        "fingerprint" => tr("update", "The update was not installed: just before it ran, the installer's fingerprint no longer matched the one GitHub gives."),
        "refused" => tr("update", "The update was not installed: Windows' administrator consent was refused, or the installer could not start."),
        "incomplete" => tr("update", "The update was only partly installed: Deepwater.exe was still in use and kept its old version. Close every Deepwater window and Claude Desktop, then install it again."),
        w if w.starts_with("failed:") => trf("update", "The update was not installed: the installer stopped with code %1.", &[&w["failed:".len()..]]),
        _ => tr("update", "The update was not installed."),
    }
}

/// The failed install's reason before `why` (said once, with a check's answer).
fn with_install_failed(why: &str) -> String {
    let f = std::mem::take(&mut u().lock().install_failed);
    match (f.is_empty(), why.is_empty()) {
        (true, _) => why.to_string(),
        (false, true) => f,
        (false, false) => format!("{f}\n{why}"),
    }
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
    if let Some(why) = update_failed_flag() {
        // started again by an update that was not installed (put_in_place on Windows); this version is still the one here
        log::warn!("[update] the previous update was not installed ({why})");
        let text = failed_install_text(&why);
        {
            let mut g = u().lock();
            g.install_failed = text.clone();
            g.auto_install = false; // not the same installer again by itself
        }
        set(State::Idle, &text); // the window: "looking for a new version" with the reason
    }
    // what an update left beside the app (the shell that started the new one removes it; a crash may not have)
    #[cfg(target_os = "macos")]
    if let Some(bundle) = app_bundle() {
        if let Some(parent) = bundle.parent() {
            let _ = std::fs::remove_dir_all(parent.join(".Deepwater-old.app"));
        }
    }
    if switched_off() {
        set(State::Off, &with_install_failed(""));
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
        set(State::Failed, &with_install_failed(&tr("update", "The GitHub source is switched off in the Sources tab.")));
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
    set(if keep { State::Available } else { State::Failed }, &with_install_failed(&why));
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
            set(State::Available, &with_install_failed(""));
            if auto {
                tokio::spawn(install());
            }
        }
        _ => {
            u().lock().latest = Release::default();
            set(State::UpToDate, &with_install_failed(""));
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
    if !can_install_itself() {
        return;
    }
    // Available → Downloading in one step under the lock: a second click (or DW_UPDATE_AUTO and a click) finds it taken
    // and does nothing, rather than a second install racing the first one
    let r = {
        let mut g = u().lock();
        if g.state != State::Available || g.latest.version.is_empty() {
            return;
        }
        g.state = State::Downloading;
        g.error.clear();
        g.progress = 0.0;
        g.latest.clone()
    };
    dw_core::events::emit("update", json!({}));
    if r.sha256.is_empty() {
        set(State::Available, &tr("update", "GitHub gives no fingerprint for this file: it is not installed."));
        return;
    }
    let dir = dw_core::paths::cache("updates");
    let file = dir.join(&r.asset_name);
    let cached = {
        let (file, size, sha) = (file.clone(), r.size, r.sha256.clone());
        // a 100+ MB file read off the async workers
        tokio::task::spawn_blocking(move || std::fs::metadata(&file).map(|m| m.len() == size && size > 0).unwrap_or(false) && sha256_file(&file) == sha)
            .await
            .unwrap_or(false)
    };
    if cached {
        install_file(file, r).await;
        return;
    }
    let host = url::Url::parse(&r.asset).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default();
    if dw_core::sources::is_host_disabled(&host) {
        set(State::Available, &tr("update", "The GitHub source is switched off in the Sources tab."));
        return;
    }
    let _ = std::fs::create_dir_all(&dir);
    let part = dir.join(format!("{}.part", r.asset_name));
    let got = download(&r, &host, &part).await;
    let fail = |e: String| {
        let _ = std::fs::remove_file(&part);
        set(State::Available, &e);
    };
    let (size, sha) = match got {
        Ok(v) => v,
        Err(e) => return fail(e),
    };
    if r.size > 0 && size != r.size {
        return fail(tr("update", "The download was incomplete; try again."));
    }
    if sha != r.sha256 {
        return fail(tr("update", "The downloaded file is not the one GitHub describes (its fingerprint differs): it has been deleted."));
    }
    let _ = std::fs::remove_file(&file);
    if std::fs::rename(&part, &file).is_err() {
        set(State::Available, &tr("update", "The downloaded file could not be kept."));
        return;
    }
    install_file(file, r).await;
}

/// The release's file streamed to `part` (the Qt app's Updater::download): progress every 1 %, nothing held in memory;
/// its size and sha256. A connection silent for 2 minutes ends it.
async fn download(r: &Release, host: &str, part: &Path) -> Result<(u64, String), String> {
    use tokio::io::AsyncWriteExt;
    let mut out = tokio::fs::File::create(part).await.map_err(|e| e.to_string())?;
    // the answer's headers within 2 minutes too: a proxy or CDN that takes the connection and never answers would
    // otherwise leave the state at Downloading for good (check and install both refuse then)
    let sent = net::client().get(&r.asset).header("User-Agent", net::USER_AGENT).header("Accept", "application/octet-stream").send();
    let resp = match tokio::time::timeout(std::time::Duration::from_secs(120), sent).await {
        Ok(r) => r,
        Err(_) => {
            dw_core::sources::record_result(host, false, "no answer in 2 minutes");
            return Err(tr("update", "The download was incomplete; try again."));
        }
    }
    .map_err(|e| {
        let e = dw_core::sources::redact_urls(&e.without_url().to_string());
        dw_core::sources::record_result(host, false, &e);
        e
    })?;
    if !resp.status().is_success() {
        let e = format!("HTTP {}", resp.status().as_u16());
        dw_core::sources::record_result(host, false, &e);
        return Err(e);
    }
    dw_core::sources::record_result(host, true, "");
    let total = resp.content_length().filter(|t| *t > 0).unwrap_or(r.size);
    let (mut resp, mut got, mut shown, mut hash) = (resp, 0u64, 0.0f64, Sha256::new());
    loop {
        let chunk = match tokio::time::timeout(std::time::Duration::from_secs(120), resp.chunk()).await {
            Ok(Ok(Some(c))) => c,
            Ok(Ok(None)) => break,
            Ok(Err(e)) => return Err(dw_core::sources::redact_urls(&e.without_url().to_string())),
            Err(_) => return Err(tr("update", "The download was incomplete; try again.")),
        };
        out.write_all(&chunk).await.map_err(|e| e.to_string())?;
        hash.update(&chunk);
        got += chunk.len() as u64;
        let p = if total > 0 { (got as f64 / total as f64).min(1.0) } else { 0.0 };
        if p - shown >= 0.01 || (p >= 1.0 && shown < 1.0) {
            shown = p;
            u().lock().progress = p;
            dw_core::events::emit("update", json!({}));
        }
    }
    out.flush().await.map_err(|e| e.to_string())?;
    drop(out);
    Ok((got, hex::encode(hash.finalize())))
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

#[cfg(target_os = "macos")]
fn app_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    let b = exe.parent()?.parent()?.parent()?.to_path_buf();
    b.extension().map(|e| e == "app").unwrap_or(false).then_some(b)
}

/// A bundle in a Cargo build folder (target/release/bundle/macos/Deepwater.app): Cargo marks its target folder with
/// CACHEDIR.TAG (the Qt app's insideBuildTree looked for CMakeCache.txt).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn inside_build_tree(bundle: &Path) -> bool {
    bundle.ancestors().skip(1).take(6).any(|d| d.join("CACHEDIR.TAG").is_file() || d.join("Cargo.lock").is_file())
}

async fn install_file(file: PathBuf, r: Release) {
    set(State::Installing, "");
    let res = tokio::task::spawn_blocking(move || put_in_place(&file, &r)).await.unwrap_or_else(|e| Err(e.to_string()));
    match res {
        Ok(()) => {
            // the detached script waits for this process to end, then starts the new one. The normal quit first (the Qt
            // app's qApp->quit()): the quit hooks run and the children are stopped, so no deepwater-llm.exe or Claude Code
            // is left holding the files the installer replaces
            dw_core::procs::quit();
            std::process::exit(0)
        }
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
    // the .dmg carries the AGPL licence agreement (bundle.licenseFile): hdiutil asks to agree and, with no answer on its
    // input, cancels the attach. The user agreed when installing; the update answers Y, as one would in Finder.
    {
        use std::io::Write;
        let mut child = Command::new("/usr/bin/hdiutil")
            .args(["attach", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint", &mnt_s, &dmg.display().to_string()])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| format!("hdiutil: {e}"))?;
        if let Some(mut i) = child.stdin.take() {
            let _ = i.write_all(&b"Y\n".repeat(2000)); // hdiutil stops reading once agreed: a broken pipe is fine
        }
        let o = child.wait_with_output().map_err(|e| format!("hdiutil: {e}"))?;
        if !o.status.success() {
            return Err(format!("hdiutil: {}", String::from_utf8_lossy(&o.stderr).trim().chars().take(300).collect::<String>()));
        }
    }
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
    // the new version may need a later macOS than this Mac's (4.1.3: macOS 13, the interface's WebKit): installed, it
    // would not open; this version is kept
    let min = regex::Regex::new(r"<key>LSMinimumSystemVersion</key>\s*<string>([^<]+)</string>").unwrap()
        .captures(&plist).map(|c| c[1].trim().to_string()).unwrap_or_default();
    let os = Command::new("/usr/sbin/sysctl").args(["-n", "kern.osproductversion"]).output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    if let (Some(need), Some(have)) = (version_tuple(&min), version_tuple(&os)) {
        if have < need {
            detach();
            return Err(trf("update", "Deepwater %1 needs macOS %2 or later; this Mac has macOS %3. This version stays installed.", &[&r.version, &min, &os]));
        }
    }
    // a copy outside an .app bundle, or one in a build folder (the next `tauri build` writes there): installs to
    // /Applications instead
    // a folder this user cannot write (a standard user's /Applications): ~/Applications
    let target = match app_bundle() {
        Some(b) if !inside_build_tree(&b) && b.parent().is_some_and(dir_writable) => b,
        _ => {
            let apps = PathBuf::from("/Applications");
            let t = if dir_writable(&apps) { apps } else { dirs::home_dir().unwrap_or_default().join("Applications") };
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

/// Whether this user can add and remove entries in `dir`, as the swap does: tried, with a file made and removed. The
/// mode bits alone (Permissions::readonly) say nothing of whose they are: /Applications (root:admin, rwxrwxr-x) reads
/// as writable for a standard user, whose swap then failed with "no permission" rather than going to ~/Applications.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn dir_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".deepwater-write-test-{}", std::process::id()));
    match std::fs::OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(f) => {
            drop(f);
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// The version the installed Deepwater.exe must carry afterwards, as PowerShell reads its ProductVersion with the
/// trailing ".0" parts cut (the Qt app's QVersionNumber::normalized): 2.6.0 → "2.6".
#[cfg_attr(not(windows), allow(dead_code))]
fn normalized_version(v: &str) -> String {
    let mut parts: Vec<&str> = v.split('.').collect();
    while parts.len() > 1 && parts.last().map(|p| p.chars().all(|c| c == '0')).unwrap_or(false) {
        parts.pop();
    }
    parts.join(".")
}

/// The PowerShell script that installs `exe` once process `pid` has ended (see put_in_place).
#[cfg_attr(not(windows), allow(dead_code))]
fn windows_script(pid: u32, exe: &str, sha256: &str, app: &str, me: &str, version: &str) -> String {
    let ps = |s: &str| format!("'{}'", s.replace('\'', "''"));
    format!(
        "Wait-Process -Id {pid} -ErrorAction SilentlyContinue; $why = 'fingerprint'; \
         if ((Get-FileHash -LiteralPath {exe} -Algorithm SHA256 -ErrorAction SilentlyContinue).Hash -eq '{sha}') {{ \
         $why = 'refused'; \
         $run = @(Get-CimInstance Win32_Process -ErrorAction SilentlyContinue | Where-Object {{ $_.ExecutablePath -eq {app} }} | ForEach-Object {{ $_.ProcessId }}); \
         if ($run) {{ Stop-Process -Id $run -Force -ErrorAction SilentlyContinue; Wait-Process -Id $run -Timeout 10 -ErrorAction SilentlyContinue }}; \
         try {{ $p = Start-Process -FilePath {exe} -ArgumentList '/S' -Verb RunAs -Wait -PassThru -ErrorAction Stop }} catch {{ $p = $null }}; \
         if ($p) {{ if ($p.ExitCode -eq 0) {{ $why = '' }} else {{ $why = 'failed:' + $p.ExitCode }} }}; \
         if ((-not $why) -and ((('' + (Get-Item -LiteralPath {app} -ErrorAction SilentlyContinue).VersionInfo.ProductVersion) -replace '(\\.0+)+$', '') -ne '{ver}')) {{ $why = 'incomplete' }} }}; \
         if (-not $why) {{ Start-Process -FilePath {app} }} \
         elseif (Test-Path -LiteralPath {me}) {{ Start-Process -FilePath {me} -ArgumentList '--update-failed', $why }} \
         elseif (Test-Path -LiteralPath {app}) {{ Start-Process -FilePath {app} -ArgumentList '--update-failed', $why }}",
        exe = ps(exe),
        sha = sha256.to_uppercase(),
        app = ps(app),
        me = ps(me),
        ver = normalized_version(version)
    )
}

#[cfg(windows)]
fn put_in_place(exe: &Path, r: &Release) -> Result<(), String> {
    // The installer replaces files Deepwater is running from (the Qt app's Updater::installWindows): it starts once this
    // process has quit, asks for the administrator's consent (Program Files), installs silently (/S), then Deepwater
    // starts from where it installed it. Its fingerprint is compared once more just before it runs. When it is not
    // installed (fingerprint differs, consent refused, installer failed), this Deepwater starts again with
    // --update-failed <why> (or the installed one, if the installer removed this one). The installer skips a file in use
    // without a word and still ends with 0 (Claude Desktop's link, Deepwater.exe --mcp-stdio, kept the old Deepwater.exe
    // in place while the rest was replaced): every process running the installed Deepwater.exe is stopped just before
    // the installer, and afterwards the installed Deepwater.exe must carry the new version, or it is "incomplete".
    use std::os::windows::process::CommandExt;
    let app = installed_dir().join("Deepwater.exe");
    let me = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
    let script = windows_script(std::process::id(), &exe.display().to_string(), &r.sha256, &app.display().to_string(), &me, &r.version);
    // CREATE_NO_WINDOW: no console flashing (-WindowStyle Hidden alone shows one for a moment); not tracked, it outlives
    // this process on purpose
    std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-Command", &script])
        .creation_flags(0x0800_0000)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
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
    #[test]
    fn installed_version_as_powershell_reads_it() {
        assert_eq!(normalized_version("2.6.0"), "2.6");
        assert_eq!(normalized_version("3.0.0"), "3");
        assert_eq!(normalized_version("2.6.1"), "2.6.1");
        assert_eq!(normalized_version("2.10.0"), "2.10");
    }
    #[test]
    fn failed_install_reasons() {
        assert!(failed_install_text("failed:1223").contains("1223"));
        assert!(failed_install_text("incomplete").contains("Deepwater.exe"));
        assert_eq!(failed_install_text("?"), "The update was not installed.");
    }
    #[tokio::test]
    async fn download_is_streamed_with_progress() {
        // a local server sending 400 KB in 40 pieces
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let body: Vec<u8> = (0..400_000u32).map(|i| (i % 251) as u8).collect();
        let sent = body.clone();
        tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf).await;
            s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: application/octet-stream\r\n\r\n", sent.len()).as_bytes()).await.unwrap();
            for c in sent.chunks(10_000) {
                s.write_all(c).await.unwrap();
                s.flush().await.unwrap();
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        });
        let mut rx = dw_core::events::subscribe();
        let r = Release { asset: format!("http://127.0.0.1:{port}/Deepwater-9.9.9-macos.dmg"), size: body.len() as u64, ..Default::default() };
        let part = std::env::temp_dir().join(format!("dw-update-test-{}.part", std::process::id()));
        let (size, sha) = download(&r, "127.0.0.1", &part).await.unwrap();
        assert_eq!(size, body.len() as u64);
        assert_eq!(sha, hex::encode(Sha256::digest(&body)));
        assert_eq!(std::fs::read(&part).unwrap(), body);
        let _ = std::fs::remove_file(&part);
        let mut updates = 0;
        while let Ok(e) = rx.try_recv() {
            updates += (e.topic == "update") as usize;
        }
        assert!(updates >= 10, "progress shown {updates} times");
        assert_eq!(u().lock().progress, 1.0);
    }
    #[test]
    fn writable_folders_are_tried_not_read_from_mode_bits() {
        let dir = std::env::temp_dir().join(format!("dw-writable-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(dir_writable(&dir));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "the probe is removed");
        assert!(!dir_writable(&dir.join("missing")));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // write bits for the group and others only (as /Applications for a user outside admin): not writable
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o577)).unwrap();
            assert!(!std::fs::metadata(&dir).unwrap().permissions().readonly(), "the mode bits say writable");
            // root writes anywhere
            if unsafe { libc::geteuid() } != 0 {
                assert!(!dir_writable(&dir));
            }
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn build_tree_bundles_are_not_replaced() {
        let root = std::env::temp_dir().join(format!("dw-build-tree-{}", std::process::id()));
        let built = root.join("target/release/bundle/macos/Deepwater.app");
        let apps = root.join("Applications/Deepwater.app");
        std::fs::create_dir_all(&built).unwrap();
        std::fs::create_dir_all(&apps).unwrap();
        std::fs::write(root.join("target/CACHEDIR.TAG"), "Signature: 8a477f597d28d172789f06886806bc55").unwrap();
        assert!(inside_build_tree(&built));
        assert!(!inside_build_tree(&apps));
        let _ = std::fs::remove_dir_all(&root);
    }
    #[test]
    fn windows_script_reports_why() {
        let s = windows_script(42, r"C:\Users\o'neil\AppData\Local\Deepwater\cache\updates\Deepwater-2.6.0-win64-setup.exe", "abc",
            r"C:\Program Files\Deepwater\Deepwater.exe", r"C:\Program Files\Deepwater\Deepwater.exe", "2.6.0");
        assert!(s.starts_with("Wait-Process -Id 42 "));
        assert!(s.contains("o''neil"), "quotes doubled for PowerShell");
        assert!(s.contains("-eq 'ABC'"));
        assert!(s.contains("-ne '2.6'"));
        assert!(s.contains("Stop-Process -Id $run"));
        assert!(s.contains("'--update-failed', $why"));
        assert!(s.contains(r"-replace '(\.0+)+$', ''"));
    }
}
