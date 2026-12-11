//! Local models from the Hugging Face Hub (public API, https://huggingface.co/docs/hub/api), the Qt app's ai::ModelHub:
//!   search    GET /api/models?search=…&filter=gguf&sort=…&direction=-1&limit=50
//!   details   GET /api/models/<repo> (licence, gated) and /api/models/<repo>/tree/main?recursive=1 (files, sizes, sha256)
//!   download  GET /<repo>/resolve/main/<file> → 302 to the CDN. The redirect is followed by hand so that the optional
//!             token (keys.huggingface, needed for gated models only) is sent to huggingface.co over https and never to the CDN.
//! Downloads stream to <data>/models/<owner>/<repo>/<file>.part (resumable with Range), are checked against the LFS sha256
//! when the Hub gives one, then renamed. One download runs at a time; the others wait in the queue. Installed models are
//! listed in <data>/models/index.json (the Qt app's file). Events: "ai" {kind: "downloads"} and {kind: "installed"}.
use chrono::{DateTime, SecondsFormat, Utc};
use dw_core::i18n::{tr, trf};
use dw_core::{net, paths, settings, sources};
use parking_lot::Mutex;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use tokio::io::AsyncWriteExt;

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HubModel {
    /// "Qwen/Qwen2.5-0.5B-Instruct-GGUF"
    pub id: String,
    pub downloads: i64,
    pub likes: i64,
    pub pipeline: String,
    /// "apache-2.0", "llama3.1", … (empty when not stated)
    pub license: String,
    /// "" (open), "auto" or "manual"
    pub gated: String,
    /// ISO, empty when unknown
    pub last_modified: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubFile {
    pub path: String,
    pub size: i64,
    /// LFS oid, empty for small non-LFS files
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub quant: String,
    #[serde(default)]
    pub gguf: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ModelDetails {
    pub model: HubModel,
    pub files: Vec<HubFile>,
    pub error: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub enum DlState {
    #[default]
    Queued,
    Running,
    Paused,
    Verifying,
    Failed,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Download {
    pub repo: String,
    pub file: String,
    pub total: i64,
    pub received: i64,
    pub bytes_per_sec: f64,
    pub state: DlState,
    pub error: String,
    pub key: String,
    #[serde(skip)]
    redirects: u32,
    #[serde(skip)]
    sha: String,
    #[serde(skip)]
    license: String,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalModel {
    pub repo: String,
    pub file: String,
    pub path: String,
    pub license: String,
    pub sha256: String,
    pub size: u64,
    /// ISO UTC
    pub downloaded_at: String,
    /// sha256 matched the Hub's
    pub verified: bool,
    pub quant: String,
}

/// "Q4_K_M", "F16", … parsed from the name, or "".
pub fn quant_of(path: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"(?i)(?:^|[-_.])((?:IQ|Q)\d+(?:_[A-Z0-9]+)*|F16|F32|BF16)(?:[-_.])").unwrap());
    let name = path.rsplit('/').next().unwrap_or(path);
    // the look-ahead of the Qt pattern ((?=[-_.]|\.gguf$)): matched here by the separator that follows, a ".gguf" end included
    re.captures(name).map(|c| c[1].to_uppercase()).unwrap_or_default()
}

fn is_gguf(p: &str) -> bool {
    p.to_lowercase().ends_with(".gguf")
}

struct Hub {
    queue: Vec<Download>,
    installed: Vec<LocalModel>,
    active: String,
    /// bumped to end the running download (pause, cancel)
    run_gen: u64,
}

fn hub() -> &'static Mutex<Hub> {
    static H: OnceLock<Mutex<Hub>> = OnceLock::new();
    H.get_or_init(|| Mutex::new(Hub { queue: vec![], installed: load_index(), active: String::new(), run_gen: 0 }))
}

pub fn models_dir() -> PathBuf {
    paths::data("models")
}

/// Free bytes on the models folder's volume.
pub fn free_space() -> u64 {
    #[cfg(unix)]
    unsafe {
        let p = std::ffi::CString::new(models_dir().to_string_lossy().as_bytes()).unwrap_or_default();
        let mut s: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(p.as_ptr(), &mut s) == 0 {
            return s.f_bavail as u64 * s.f_frsize as u64;
        }
    }
    // Windows: GetDiskFreeSpaceExW, the bytes this user may still write there (QStorageInfo::bytesAvailable), asked
    // of the nearest folder that exists (the models folder may not be made yet)
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "kernel32")]
        extern "system" {
            fn GetDiskFreeSpaceExW(dir: *const u16, free_to_caller: *mut u64, total: *mut u64, total_free: *mut u64) -> i32;
        }
        let dir = models_dir();
        if let Some(d) = dir.ancestors().find(|d| d.is_dir()) {
            let w: Vec<u16> = d.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
            let mut free: u64 = 0;
            // SAFETY: a NUL-terminated wide path and one out value; the other two may be null.
            if unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) } != 0 {
                return free;
            }
        }
    }
    0
}

/// keys.huggingface; never logged, never returned to the interface.
fn token() -> String {
    settings::api_key("huggingface")
}
pub fn has_token() -> bool {
    !token().is_empty()
}
pub fn set_token(t: &str) {
    let t = t.trim();
    if t.is_empty() { settings::remove("keys.huggingface") } else { settings::set_value("keys.huggingface", Value::String(t.into())) }
    dw_core::events::emit("ai", json!({ "kind": "token" }));
}

fn notify(kind: &str) {
    dw_core::events::emit("ai", json!({ "kind": kind }));
}

fn license_of(m: &Value) -> String {
    if let Some(l) = m["cardData"]["license"].as_str() {
        if !l.is_empty() {
            return l.into();
        }
    }
    m["tags"].as_array().into_iter().flatten().filter_map(|t| t.as_str()).find_map(|t| t.strip_prefix("license:").map(String::from)).unwrap_or_default()
}
fn gated_of(v: &Value) -> String {
    match v {
        Value::Bool(b) => if *b { "auto".into() } else { String::new() },
        Value::String(s) => s.clone(),
        _ => String::new(),
    }
}
fn model_of(o: &Value) -> HubModel {
    HubModel {
        id: o["id"].as_str().unwrap_or("").into(),
        downloads: o["downloads"].as_f64().unwrap_or(0.0) as i64,
        likes: o["likes"].as_f64().unwrap_or(0.0) as i64,
        pipeline: o["pipeline_tag"].as_str().unwrap_or("").into(),
        license: license_of(o),
        gated: gated_of(&o["gated"]),
        last_modified: o["lastModified"].as_str().unwrap_or("").into(),
    }
}

fn authed(mut r: net::Request) -> net::Request {
    let t = token();
    if !t.is_empty() {
        r = r.header("Authorization", &format!("Bearer {t}"));
    }
    r
}

/// sort: "downloads" | "likes" | "updated".
pub async fn search(query: &str, gguf_only: bool, sort: &str) -> (Vec<HubModel>, String) {
    let mut u = url::Url::parse("https://huggingface.co/api/models").unwrap();
    {
        let mut q = u.query_pairs_mut();
        if !query.trim().is_empty() {
            q.append_pair("search", query.trim());
        }
        if gguf_only {
            q.append_pair("filter", "gguf");
        }
        q.append_pair("sort", match sort { "likes" => "likes", "updated" => "lastModified", _ => "downloads" });
        q.append_pair("direction", "-1");
        q.append_pair("limit", "50");
    }
    // the token must not end up in the cache key
    let key = format!("hf search {}", u.query().unwrap_or(""));
    let rep = net::fetch(authed(net::Request::get(u.to_string()).ttl(300).cache_key(key))).await;
    if !rep.ok() {
        return (vec![], rep.describe());
    }
    let v: Value = rep.json().unwrap_or(Value::Null);
    let out = v.as_array().into_iter().flatten().map(model_of).filter(|m| !m.id.is_empty()).collect();
    (out, String::new())
}

pub async fn details(repo: &str) -> ModelDetails {
    let mut d = ModelDetails::default();
    let info = net::Request::get(format!("https://huggingface.co/api/models/{repo}")).ttl(600).cache_key(format!("hf model {repo}"));
    let tree = net::Request::get(format!("https://huggingface.co/api/models/{repo}/tree/main?recursive=1")).ttl(600).cache_key(format!("hf tree {repo}"));
    let (a, b) = tokio::join!(net::fetch(authed(info)), net::fetch(authed(tree)));
    if !a.ok() {
        d.error = a.describe();
    }
    let o: Value = a.json().unwrap_or(Value::Null);
    d.model = model_of(&o);
    d.model.id = repo.into();
    if !b.ok() && d.error.is_empty() {
        d.error = b.describe();
    }
    let t: Value = b.json().unwrap_or(Value::Null);
    for f in t.as_array().into_iter().flatten() {
        if f["type"].as_str() != Some("file") {
            continue;
        }
        let path = f["path"].as_str().unwrap_or("").to_string();
        let mut hf = HubFile { size: f["size"].as_f64().unwrap_or(0.0) as i64, ..Default::default() };
        if let Some(l) = f["lfs"].as_object() {
            hf.size = l.get("size").and_then(|v| v.as_f64()).unwrap_or(0.0) as i64;
            hf.sha256 = l.get("oid").and_then(|v| v.as_str()).unwrap_or("").into();
        }
        hf.quant = quant_of(&path);
        hf.gguf = is_gguf(&path);
        hf.path = path;
        d.files.push(hf);
    }
    d.files.sort_by(|a, b| b.gguf.cmp(&a.gguf).then(a.size.cmp(&b.size)));
    d
}

// ---------------------------------------------------------------------------------------------- downloads
/// A repo id or file path from the Hub's JSON (or index.json) that is safe to join under models_dir(): relative,
/// '/'-separated, no empty / "." / ".." component, no backslash or drive colon.
pub fn safe_relative(p: &str) -> bool {
    if p.is_empty() || p.starts_with('/') || p.contains('\\') || p.contains(':') || p.chars().count() > 512 {
        return false;
    }
    p.split('/').all(|part| !part.is_empty() && part != "." && part != ".." && !part.chars().any(|c| c.is_control()))
}
fn target_path(repo: &str, file: &str) -> PathBuf {
    models_dir().join(repo).join(file)
}
fn part_path(repo: &str, file: &str) -> PathBuf {
    let mut p = target_path(repo, file).into_os_string();
    p.push(".part");
    PathBuf::from(p)
}

pub fn downloads() -> Vec<Download> {
    hub().lock().queue.clone()
}

pub fn download(repo: &str, file: &HubFile, license: &str) {
    if NO_RUNNER {
        return;
    }
    let key = format!("{repo}/{}", file.path);
    {
        let mut h = hub().lock();
        if h.queue.iter().any(|d| d.key == key) {
            return;
        }
        let mut d = Download { repo: repo.into(), file: file.path.clone(), total: file.size, key: key.clone(), ..Default::default() };
        if !safe_relative(repo) || !safe_relative(&file.path) {
            // "../../.zshrc" from the API would be written outside the folder
            d.state = DlState::Failed;
            d.error = tr("ai", "Refused: the Hub gave a file name that would be saved outside the models folder.");
            h.queue.push(d);
            drop(h);
            notify("downloads");
            return;
        }
        d.received = std::fs::metadata(part_path(repo, &file.path)).map(|m| m.len() as i64).unwrap_or(0);
        d.sha = file.sha256.clone();
        d.license = license.into();
        h.queue.push(d);
    }
    notify("downloads");
    start_next();
}

fn start_next() {
    let mut started = None;
    {
        let mut h = hub().lock();
        if !h.active.is_empty() {
            return;
        }
        for d in h.queue.iter_mut() {
            if d.state != DlState::Queued {
                continue;
            }
            if sources::is_host_disabled("huggingface.co") {
                d.state = DlState::Failed;
                d.error = tr("ai", "Hugging Face is turned off in the Sources tab");
                continue;
            }
            d.redirects = 0;
            d.state = DlState::Running;
            d.error.clear();
            started = Some(d.key.clone());
            break;
        }
        if let Some(k) = &started {
            h.active = k.clone();
            h.run_gen += 1;
        }
    }
    notify("downloads");
    if let Some(k) = started {
        let gen = hub().lock().run_gen;
        tokio::spawn(run_download(k, gen));
    }
}

fn find<R>(key: &str, f: impl FnOnce(&mut Download) -> R) -> Option<R> {
    let mut h = hub().lock();
    h.queue.iter_mut().find(|d| d.key == key).map(f)
}

fn dl_client() -> &'static reqwest::Client {
    static C: OnceLock<reqwest::Client> = OnceLock::new();
    C.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(net::USER_AGENT)
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(std::time::Duration::from_secs(20))
            .build()
            .expect("download client")
    })
}

fn current(key: &str, gen: u64) -> bool {
    let h = hub().lock();
    h.active == key && h.run_gen == gen
}

async fn run_download(key: String, gen: u64) {
    let Some((repo, file)) = find(&key, |d| (d.repo.clone(), d.file.clone())) else { finish_active(&key); return };
    let enc: String = file.split('/').map(|s| url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>().replace('+', "%20")).collect::<Vec<_>>().join("/");
    let mut url = url::Url::parse(&format!("https://huggingface.co/{repo}/resolve/main/{enc}")).unwrap();
    let _ = std::fs::create_dir_all(target_path(&repo, &file).parent().unwrap_or(Path::new(".")));
    loop {
        let received = find(&key, |d| d.received).unwrap_or(0);
        let mut req = dl_client().get(url.clone());
        // the token only over https, and only to huggingface.co itself
        let t = token();
        if url.scheme() == "https" && url.host_str() == Some("huggingface.co") && !t.is_empty() {
            req = req.header("Authorization", format!("Bearer {t}"));
        }
        if received > 0 {
            req = req.header("Range", format!("bytes={received}-"));
        }
        let resp = match req.send().await {
            Ok(r) => r,
            Err(e) => {
                if !current(&key, gen) {
                    return paused_or_gone(&key);
                }
                if url.host_str() == Some("huggingface.co") {
                    sources::record_result("huggingface.co", false, &e.to_string());
                }
                return fail(&key, &e.to_string());
            }
        };
        let status = resp.status().as_u16();
        if (300..400).contains(&status) {
            // CDN redirect: followed without the token, https only, a bounded chain
            let loc = resp.headers().get("location").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
            let next = url.join(&loc).ok();
            let n = find(&key, |d| { d.redirects += 1; d.redirects }).unwrap_or(99);
            match next {
                Some(nx) if nx.scheme() == "https" && n <= 5 => {
                    sources::record_result("huggingface.co", true, "");
                    url = nx;
                    continue;
                }
                Some(nx) if nx.scheme() != "https" => return fail(&key, &tr("ai", "Refused: the download was redirected to an address that is not https.")),
                None => return fail(&key, &format!("HTTP {status}")),
                _ => return fail(&key, &tr("ai", "Refused: too many redirects.")),
            }
        }
        if status == 416 && received > 0 {
            // range not satisfiable: the .part is already whole (the app quit during the check) or longer than the file
            let total = find(&key, |d| d.total).unwrap_or(0);
            let have = std::fs::metadata(part_path(&repo, &file)).map(|m| m.len() as i64).unwrap_or(-1);
            if total > 0 && have == total {
                return verify_and_install(key, true).await;
            }
            return restart_from_zero(&key);
        }
        if status >= 400 {
            let err = if status == 401 || status == 403 {
                trf("ai", "Access refused (HTTP %1): this model is gated. Accept its terms on huggingface.co and save your token.", &[&status.to_string()])
            } else {
                format!("HTTP {status}")
            };
            if url.host_str() == Some("huggingface.co") {
                sources::record_result("huggingface.co", false, &err);
            }
            return fail(&key, &err);
        }
        if url.host_str() == Some("huggingface.co") {
            sources::record_result("huggingface.co", true, "");
        }
        // 206: append; 200: the server ignored Range, start over
        let append = status == 206;
        if !append {
            find(&key, |d| d.received = 0);
        }
        let len = resp.content_length().unwrap_or(0) as i64;
        if len > 0 {
            let base = find(&key, |d| d.received).unwrap_or(0);
            find(&key, |d| d.total = base + len);
        }
        let pp = part_path(&repo, &file);
        let f = tokio::fs::OpenOptions::new().create(true).write(true).append(append).truncate(!append).open(&pp).await;
        let mut out = match f {
            Ok(f) => f,
            Err(e) => return fail(&key, &e.to_string()),
        };
        // the SHA-256 computed as the bytes arrive, so a finished download is not read again (several GB) to verify it;
        // a resumed .part's prefix is read once now
        let mut hasher = if append {
            let pp2 = pp.clone();
            tokio::task::spawn_blocking(move || {
                let mut h = Sha256::new();
                let mut f = std::fs::File::open(&pp2).ok()?;
                std::io::copy(&mut f, &mut h).ok()?;
                Some(h)
            })
            .await
            .ok()
            .flatten()
        } else {
            Some(Sha256::new())
        };
        let mut resp = resp;
        let mut rate_t = std::time::Instant::now();
        let mut rate_b = 0i64;
        loop {
            if !current(&key, gen) {
                let _ = out.flush().await;
                return paused_or_gone(&key);
            }
            match resp.chunk().await {
                Ok(Some(chunk)) => {
                    if let Err(e) = out.write_all(&chunk).await {
                        return fail(&key, &e.to_string());
                    }
                    if let Some(h) = hasher.as_mut() {
                        h.update(&chunk);
                    }
                    rate_b += chunk.len() as i64;
                    let el = rate_t.elapsed().as_millis();
                    let mut tick = false;
                    find(&key, |d| {
                        d.received += chunk.len() as i64;
                        if el > 800 {
                            let rate = rate_b as f64 * 1000.0 / el as f64;
                            d.bytes_per_sec = if d.bytes_per_sec <= 0.0 { rate } else { d.bytes_per_sec * 0.6 + rate * 0.4 };
                            tick = true;
                        }
                    });
                    if tick {
                        rate_t = std::time::Instant::now();
                        rate_b = 0;
                        notify("downloads");
                    }
                }
                Ok(None) => break,
                Err(e) => {
                    let _ = out.flush().await;
                    if !current(&key, gen) {
                        return paused_or_gone(&key);
                    }
                    return fail(&key, &e.to_string());
                }
            }
        }
        let _ = out.flush().await;
        drop(out);
        if let Some(h) = hasher {
            digests().lock().insert(key.clone(), hex::encode(h.finalize()));
        }
        return verify_and_install(key, false).await;
    }
}

/// The running download ended by PAUSE (its entry Paused) or CANCEL (its entry gone): the next one starts.
fn paused_or_gone(key: &str) {
    finish_active(key);
}

fn finish_active(key: &str) {
    {
        let mut h = hub().lock();
        if h.active == key {
            h.active.clear();
        }
    }
    notify("downloads");
    start_next();
}

fn fail(key: &str, error: &str) {
    find(key, |d| {
        d.state = DlState::Failed;
        d.error = error.into();
    });
    finish_active(key);
}

fn restart_from_zero(key: &str) {
    if let Some((r, f)) = find(key, |d| {
        d.received = 0;
        d.state = DlState::Queued;
        d.error.clear();
        (d.repo.clone(), d.file.clone())
    }) {
        let _ = std::fs::remove_file(part_path(&r, &f));
    }
    finish_active(key);
}

/// The SHA-256 of downloads that just finished, computed while they arrived (download → verify_and_install).
fn digests() -> &'static parking_lot::Mutex<std::collections::HashMap<String, String>> {
    static D: OnceLock<parking_lot::Mutex<std::collections::HashMap<String, String>>> = OnceLock::new();
    D.get_or_init(Default::default)
}

async fn verify_and_install(key: String, restart_on_mismatch: bool) {
    let Some((repo, file, expected, license)) = find(&key, |d| {
        d.state = DlState::Verifying;
        (d.repo.clone(), d.file.clone(), d.sha.clone(), d.license.clone())
    }) else { return finish_active(&key) };
    notify("downloads");
    let pp = part_path(&repo, &file);
    let pp2 = pp.clone();
    let known = digests().lock().remove(&key);
    let got = match known {
        Some(d) => d,
        None => tokio::task::spawn_blocking(move || {
            let mut f = std::fs::File::open(&pp2).ok()?;
            let mut h = Sha256::new();
            std::io::copy(&mut f, &mut h).ok()?;
            Some(hex::encode(h.finalize()))
        })
        .await
        .ok()
        .flatten()
        .unwrap_or_default(),
    };
    if find(&key, |_| ()).is_none() {
        return finish_active(&key); // cancelled while verifying: the queue must not stall
    }
    if !expected.is_empty() && got != expected && restart_on_mismatch {
        return restart_from_zero(&key); // a stale .part
    }
    if !expected.is_empty() && got != expected {
        let _ = std::fs::remove_file(&pp);
        return fail(&key, &tr("ai", "Checksum mismatch: the file was corrupted in transit and was deleted; download it again."));
    }
    let fin = target_path(&repo, &file);
    let _ = std::fs::remove_file(&fin);
    if std::fs::rename(&pp, &fin).is_err() {
        return fail(&key, &tr("ai", "Could not move the file into place."));
    }
    let m = LocalModel {
        repo: repo.clone(),
        file: file.clone(),
        path: fin.to_string_lossy().into(),
        size: std::fs::metadata(&fin).map(|m| m.len()).unwrap_or(0),
        license,
        sha256: got,
        verified: !expected.is_empty(),
        downloaded_at: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
        quant: quant_of(&file),
    };
    {
        let mut h = hub().lock();
        h.installed.retain(|x| !(x.repo == m.repo && x.file == m.file));
        h.installed.push(m);
        save_index(&h.installed);
        h.queue.retain(|d| d.key != key);
    }
    finish_active(&key);
    notify("installed");
}

pub fn pause(key: &str) {
    let mut h = hub().lock();
    let active = h.active == key;
    if let Some(d) = h.queue.iter_mut().find(|d| d.key == key) {
        if active && d.state == DlState::Running {
            d.state = DlState::Paused;
            h.run_gen += 1; // ends the running request
        } else if d.state == DlState::Queued {
            d.state = DlState::Paused;
        }
    }
    drop(h);
    notify("downloads");
}

pub fn resume(key: &str) {
    {
        let mut h = hub().lock();
        let Some(d) = h.queue.iter_mut().find(|d| d.key == key) else { return };
        if d.state != DlState::Paused && d.state != DlState::Failed {
            return;
        }
        d.received = std::fs::metadata(part_path(&d.repo, &d.file)).map(|m| m.len() as i64).unwrap_or(0);
        d.state = DlState::Queued;
        d.error.clear();
    }
    notify("downloads");
    start_next();
}

/// Stops and deletes the partial file.
pub fn cancel(key: &str) {
    let part = {
        let mut h = hub().lock();
        let Some(i) = h.queue.iter().position(|d| d.key == key) else { return };
        let d = h.queue.remove(i);
        if h.active == key {
            h.run_gen += 1; // the request ends; finish_active moves on
        }
        part_path(&d.repo, &d.file)
    };
    let _ = std::fs::remove_file(part);
    notify("downloads");
}

// ---------------------------------------------------------------------------------------------- installed
#[derive(Deserialize)]
struct IndexEntry {
    #[serde(default)]
    repo: String,
    #[serde(default)]
    file: String,
    #[serde(default)]
    license: String,
    #[serde(default)]
    sha256: String,
    #[serde(default)]
    size: f64,
    #[serde(default)]
    verified: bool,
    #[serde(default)]
    at: String,
}

fn load_index() -> Vec<LocalModel> {
    let Ok(b) = std::fs::read(models_dir().join("index.json")) else { return vec![] };
    let list: Vec<IndexEntry> = serde_json::from_slice(&b).unwrap_or_default();
    list.into_iter()
        .filter(|m| safe_relative(&m.repo) && safe_relative(&m.file)) // an entry pointing outside the folder (edited by hand)
        .filter_map(|m| {
            let p = target_path(&m.repo, &m.file);
            if !p.exists() {
                return None; // a model deleted by hand drops out of the list
            }
            Some(LocalModel {
                quant: quant_of(&m.file),
                path: p.to_string_lossy().into(),
                repo: m.repo,
                file: m.file,
                license: m.license,
                sha256: m.sha256,
                size: m.size as u64,
                verified: m.verified,
                downloaded_at: m.at,
            })
        })
        .collect()
}

fn save_index(list: &[LocalModel]) {
    let a: Vec<Value> = list
        .iter()
        .map(|m| json!({ "repo": m.repo, "file": m.file, "license": m.license, "sha256": m.sha256, "size": m.size as f64,
                         "verified": m.verified, "at": m.downloaded_at }))
        .collect();
    let _ = paths::write_atomic(&models_dir().join("index.json"), serde_json::to_string_pretty(&a).unwrap_or_default().as_bytes());
}

pub fn installed() -> Vec<LocalModel> {
    hub().lock().installed.clone()
}
pub fn is_installed(repo: &str, file: &str) -> bool {
    hub().lock().installed.iter().any(|m| m.repo == repo && m.file == file)
}
pub fn path_of(repo: &str, file: &str) -> Option<String> {
    hub().lock().installed.iter().find(|m| m.repo == repo && m.file == file).map(|m| m.path.clone())
}

/// Deletes an installed model. The cubes that hold it are ejected first, and the file is deleted once their runner has
/// let it go: Windows refuses to delete a file a running deepwater-llm has open, and the model used to leave the list
/// while its GB stayed on disk. A file still held after 3 s stays listed, and the error says so.
pub fn remove(repo: &str, file: &str) -> Result<(), String> {
    if !safe_relative(repo) || !safe_relative(file) {
        return Ok(());
    }
    for s in crate::slots::all() {
        if !s.is_empty() && s.repo == repo && s.file == file {
            crate::slots::eject(s.index);
        }
    }
    let p = target_path(repo, file);
    let mut gone = false;
    for _ in 0..20 {
        match std::fs::remove_file(&p) {
            Ok(()) => gone = true,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => gone = true,
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(150)),
        }
        if gone {
            break;
        }
    }
    if !gone {
        return Err(tr("ai", "The model file is still in use: try again in a moment."));
    }
    {
        let mut h = hub().lock();
        h.installed.retain(|x| !(x.repo == repo && x.file == file));
        save_index(&h.installed);
    }
    // drop empty folders left behind (<models>/<owner>/<repo>)
    let root = models_dir();
    let mut dir = p.parent().map(Path::to_path_buf);
    while let Some(d) = dir {
        if d == root || !d.starts_with(&root) || std::fs::remove_dir(&d).is_err() {
            break;
        }
        dir = d.parent().map(Path::to_path_buf);
    }
    notify("installed");
    crate::slots::installed_changed();
    Ok(())
}

/// For the interface: every download and installed model, the disk use and free space.
pub fn state() -> Value {
    let inst = installed();
    let used: u64 = inst.iter().map(|m| m.size).sum();
    json!({ "downloads": downloads(), "installed": inst, "used": used, "free": free_space(), "dir": models_dir().to_string_lossy(),
            "token": has_token(), "noRunner": NO_RUNNER })
}

/// iOS (the Qt app's AiModelsPage under Q_OS_IOS): the system does not let an app start the model runner, so nothing
/// could load a model downloaded here: no download (the page says why).
pub const NO_RUNNER: bool = cfg!(target_os = "ios");

static SEQ: AtomicU64 = AtomicU64::new(0);
/// A number that grows at each search (the interface keeps the latest answer only).
pub fn next_seq() -> u64 {
    SEQ.fetch_add(1, Ordering::Relaxed) + 1
}

#[allow(dead_code)]
fn iso(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Secs, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quant_names() {
        assert_eq!(quant_of("qwen2.5-0.5b-instruct-q4_k_m.gguf"), "Q4_K_M");
        assert_eq!(quant_of("Qwen3-0.6B-Q8_0.gguf"), "Q8_0");
        assert_eq!(quant_of("model-F16.gguf"), "F16");
        assert_eq!(quant_of("x/IQ2_XXS-part.gguf"), "IQ2_XXS");
        assert_eq!(quant_of("README.md"), "");
    }
    #[test]
    fn safe_paths() {
        assert!(safe_relative("Qwen/Qwen2.5-0.5B-Instruct-GGUF"));
        assert!(safe_relative("sub/file.gguf"));
        for bad in ["../../.zshrc", "/etc/passwd", "a//b", "a/./b", "C:\\x", "a\\b", "a/\u{1}b", ""] {
            assert!(!safe_relative(bad), "{bad}");
        }
    }
}
