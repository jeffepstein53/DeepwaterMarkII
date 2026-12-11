//! One HTTP client for the whole app (the Qt app's net::get, src/net/Http.cpp): per-host queues paced from
//! [`crate::sources`], disk cache with TTL, stale fallback when the network fails, health recorded per host. Identical
//! GET/HEAD requests in flight share one network request.
//!
//! ```ignore
//! let rep = net::fetch(net::Request::get("https://publicreporting.cftc.gov/resource/6dca-aqww.json").ttl(3600)).await;
//! if rep.ok() { let v: serde_json::Value = rep.json()?; }
//! ```
//! Never call the network another way: pacing, the Sources tab's health and the switches depend on it.
//!
//! - Each host has one queue: priority requests first, then ordinary ones, then background ones (a page preloaded
//!   before anyone looks at it: [`background`] scope, or `Request::background`), each in arrival order. A foreground
//!   caller asking for what a background request is fetching, or [`promote`] when that page is opened, brings it back
//!   into line.
//! - A host asking to wait (429 / 503 Retry-After, a refusal in a 200's body, a 429 with no wait named: 60 s doubled up
//!   to 900 s) is checked when a request leaves the queue: a short wait (≤ 10 s) holds the queue, a longer one answers
//!   every queued request at once (a stale copy when there is one).
//! - Redirects are followed here, each hop checked like a request: http(s) only, never https → http, the target host
//!   switched off or forbidden refused, the target host paced (refused when it would wait more than 20 s).
//! - `timeout_ms` is a transfer timeout (Qt's setTransferTimeout): the request fails after that long with nothing
//!   received, however long a body that keeps arriving takes.
//! - The disk cache (`<cache>/http/xx/<sha256>.json` + `.body`) is pruned 60 s after its first use, then daily: files
//!   older than 30 days removed, then the oldest until the folder is under 1 GB (the Qt app's `.bin` entries included).
//! - `DW_NET_LOG=1`: one line per network request on stderr (host and path only, a query may hold a key), with the time
//!   since start, the wait in the host's queue, the time on the wire and the size.
use crate::sources::{self, Access};
use chrono::{DateTime, Utc};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime};
use tokio::sync::oneshot;

pub const USER_AGENT: &str = "Deepwater/1.0 (desktop market terminal)";
/// A shorter Retry-After delays the host's queue, a longer one fails it fast (stale copies served).
pub const HOLD_MAX_SEC: i64 = 10;
pub const RETRY_AFTER_CAP_SEC: i64 = 3600;
/// A 429 / 503 without Retry-After leaves the host alone this long, doubled at each one in a row up to BACKOFF_MAX_SEC.
pub const BACKOFF_FIRST_SEC: i64 = 60;
pub const BACKOFF_MAX_SEC: i64 = 900;
/// A refusal read in a 200's body (Request::refused_if) holds the host this long.
pub const REFUSED_HOLD_SEC: i64 = 3600;
/// The pace of a host no source declares (the Qt app's paceFor).
pub const UNDECLARED_PACE_MS: u64 = 250;
/// A redirect whose target host would have to wait longer than this for its pace is refused.
pub const REDIRECT_WAIT_MAX_MS: u64 = 20_000;
pub const MAX_REDIRECTS: usize = 10;
/// The disk cache's limits (the Qt app's DiskCache::schedulePrune).
pub const CACHE_MAX_AGE_SEC: u64 = 30 * 24 * 3600;
/// 1 GB on a computer, 256 MB on a phone (its storage is shared with everything else, and Android counts it as the
/// app's own data).
pub const CACHE_MAX_BYTES: u64 = if cfg!(any(target_os = "ios", target_os = "android")) { 256 << 20 } else { 1 << 30 };
/// The most a response body may weigh once decoded (gzip, brotli and deflate are undone as it arrives): past it the
/// transfer is aborted, so an endless answer or a compression bomb cannot fill the memory. A request that needs more
/// says so ([`Request::max_body`]); big files (models, updates) stream through [`client`] to the disk instead.
pub const MAX_BODY_BYTES: u64 = 64 << 20;

pub type RefusedIf = Arc<dyn Fn(&[u8]) -> Option<String> + Send + Sync>;
pub type Preflight = Arc<dyn Fn() -> Option<String> + Send + Sync>;

#[derive(Clone)]
pub struct Request {
    pub url: String,
    pub method: String,
    pub body: Vec<u8>,
    pub headers: Vec<(String, String)>,
    /// > 0: a cached answer younger than this is served without a request.
    pub ttl_sec: u64,
    /// Serve any cached answer if the request fails.
    pub stale_on_error: bool,
    /// Transfer timeout: fails after this long with nothing received.
    pub timeout_ms: u64,
    /// Default: method + url (+ body hash).
    pub cache_key: String,
    /// Not written to the disk cache (polls refreshing what is already shown).
    pub no_store: bool,
    /// Reads a 2xx body; Some(text) makes it a refusal (a server saying no with a 200, e.g. a daily quota): not cached,
    /// counted as failing, stale copy served, host held REFUSED_HOLD_SEC.
    pub refused_if: Option<RefusedIf>,
    /// Ahead of the host's other queued requests (priority ones keep their order).
    pub priority: bool,
    /// Behind every other request to the host, even ones queued later: preloading a page nobody looks at yet (the
    /// page's id as the tag). Set from the [`background`] scope when not given.
    pub background: Option<String>,
    /// Asked once the request's turn has come (after the host's queue and pacing), right before it is sent;
    /// Some(text) fails it with that text, nothing sent (the Qt Request::preflight: requests queued behind one that
    /// found the host down fail at once instead of each waiting for its own timeout).
    pub preflight: Option<Preflight>,
    /// The decoded body's limit in bytes (default [`MAX_BODY_BYTES`]): past it the request fails, nothing kept.
    pub max_body: u64,
}

impl Request {
    pub fn get(url: impl Into<String>) -> Self {
        Request {
            url: url.into(),
            method: "GET".into(),
            body: vec![],
            headers: vec![],
            ttl_sec: 0,
            stale_on_error: true,
            timeout_ms: 30_000,
            cache_key: String::new(),
            no_store: false,
            refused_if: None,
            priority: false,
            background: None,
            preflight: None,
            max_body: MAX_BODY_BYTES,
        }
    }
    pub fn post(url: impl Into<String>, body: impl Into<Vec<u8>>) -> Self {
        let mut r = Self::get(url);
        r.method = "POST".into();
        r.body = body.into();
        r
    }
    pub fn ttl(mut self, sec: u64) -> Self {
        self.ttl_sec = sec;
        self
    }
    pub fn header(mut self, k: &str, v: &str) -> Self {
        self.headers.push((k.into(), v.into()));
        self
    }
    pub fn timeout_ms(mut self, ms: u64) -> Self {
        self.timeout_ms = ms;
        self
    }
    pub fn cache_key(mut self, k: impl Into<String>) -> Self {
        self.cache_key = k.into();
        self
    }
    pub fn stale_on_error(mut self, b: bool) -> Self {
        self.stale_on_error = b;
        self
    }
    pub fn no_store(mut self) -> Self {
        self.no_store = true;
        self
    }
    pub fn refused_if(mut self, f: impl Fn(&[u8]) -> Option<String> + Send + Sync + 'static) -> Self {
        self.refused_if = Some(Arc::new(f));
        self
    }
    /// Ahead of the host's ordinary queued requests (a quote the user waits for).
    pub fn priority(mut self, on: bool) -> Self {
        self.priority = on;
        self
    }
    pub fn preflight(mut self, f: impl Fn() -> Option<String> + Send + Sync + 'static) -> Self {
        self.preflight = Some(Arc::new(f));
        self
    }
    /// A body limit other than [`MAX_BODY_BYTES`] (decoded bytes).
    pub fn max_body(mut self, bytes: u64) -> Self {
        self.max_body = bytes.max(1);
        self
    }
    /// Behind the host's other requests until [`promote`]`(tag)` or a foreground caller asks for the same.
    pub fn background(mut self, tag: impl Into<String>) -> Self {
        self.background = Some(tag.into());
        self
    }
    fn key(&self) -> String {
        if !self.cache_key.is_empty() {
            return self.cache_key.clone();
        }
        let mut k = format!("{} {}", self.method, without_credentials(&self.url));
        if !self.body.is_empty() {
            k.push(' ');
            k.push_str(&hex::encode(Sha256::digest(&self.body)));
        }
        k
    }
    /// Two requests share one answer while in flight only when they are the same request: method, URL, body and
    /// headers, never a shared `cache_key` alone (a login made again with other credentials, under one cache key,
    /// would get the first one's refusal).
    fn inflight_key(&self) -> String {
        let mut k = format!("{} {}", self.method, self.url);
        if !self.body.is_empty() {
            k.push(' ');
            k.push_str(&hex::encode(Sha256::digest(&self.body)));
        }
        k.push('\n');
        k.push_str(&self.cache_key);
        for (a, b) in &self.headers {
            k.push_str(&format!("\n{a}:{b}"));
        }
        k
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reply {
    pub status: u16,
    #[serde(skip)]
    pub body: Arc<Vec<u8>>,
    /// Empty when ok.
    pub error: String,
    pub from_cache: bool,
    /// Served from cache after a failure.
    pub stale: bool,
    /// When the body was downloaded (UTC).
    pub fetched: Option<DateTime<Utc>>,
    /// A 429 / 503's Retry-After in seconds.
    pub retry_after_sec: Option<i64>,
    pub content_type: String,
    pub final_url: String,
}

impl Reply {
    pub fn ok(&self) -> bool {
        self.error.is_empty() && (200..300).contains(&self.status)
    }
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
    pub fn json<T: serde::de::DeserializeOwned>(&self) -> anyhow::Result<T> {
        Ok(serde_json::from_slice(&self.body)?)
    }
    fn fail(status: u16, error: impl Into<String>) -> Reply {
        Reply { status, error: error.into(), ..Default::default() }
    }
    /// The error as a page shows it ("HTTP 404", "timeout"…), or "" when ok.
    pub fn describe(&self) -> String {
        if self.ok() {
            String::new()
        } else if !self.error.is_empty() {
            self.error.clone()
        } else {
            format!("HTTP {}", self.status)
        }
    }
}

// --------------------------------------------------------------------------------------------- background scope
tokio::task_local! {
    static SCOPE: Option<String>;
}

/// Every request `f` makes (in this task: not in tasks it spawns) is a background request tagged `tag` (the Qt app's
/// net::BackgroundScope): the services a page uses can be started ahead of the page without changing them.
pub async fn background<F: Future>(tag: impl Into<String>, f: F) -> F::Output {
    SCOPE.scope(Some(tag.into()), f).await
}

/// `tokio::spawn` that keeps the running task's background tag: a service starting its loader in a task of its own
/// (`net::spawn(load())` instead of `tokio::spawn(load())`) still queues that loader's requests behind the shown page
/// when a preload asked for it (in the Qt app every request issued under the scope was tagged).
pub fn spawn<F>(f: F) -> tokio::task::JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    match background_tag() {
        Some(tag) => tokio::spawn(SCOPE.scope(Some(tag), f)),
        None => tokio::spawn(f),
    }
}

/// The background tag of the running task, if any.
pub fn background_tag() -> Option<String> {
    SCOPE.try_with(|s| s.clone()).ok().flatten()
}

/// The background requests with this tag still queued become ordinary ones (the page they were preloading for is now
/// on screen). Returns how many.
pub fn promote(tag: &str) -> usize {
    let hosts: Vec<Arc<Host>> = hosts().lock().values().cloned().collect();
    let mut n = 0;
    for h in hosts {
        let mut q = h.q.lock();
        let mut lifted = vec![];
        let mut i = 0;
        while i < q.queue.len() {
            if q.queue[i].background.as_deref() == Some(tag) {
                let mut t = q.queue.remove(i).expect("index checked");
                t.background = None;
                lifted.push(t);
            } else {
                i += 1;
            }
        }
        n += lifted.len();
        for t in lifted {
            insert_by_rank(&mut q.queue, t);
        }
    }
    n
}

// --------------------------------------------------------------------------------------------- client and hosts
/// The HTTP client for the code that must hold a connection itself (a WebSocket-like stream): redirects at most 10,
/// never to a less safe URL, a host switched off or forbidden. Requests go through [`fetch`], not here.
pub fn client() -> &'static reqwest::Client {
    static C: OnceLock<reqwest::Client> = OnceLock::new();
    C.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .cookie_store(true)
            .connect_timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::custom(|a| {
                let host = a.url().host_str().unwrap_or("").to_lowercase();
                let downgrade = a.previous().last().map(|p| p.scheme() == "https").unwrap_or(false) && a.url().scheme() != "https";
                if a.previous().len() > MAX_REDIRECTS || downgrade || !matches!(a.url().scheme(), "http" | "https") {
                    return a.stop();
                }
                if !refusal(&host).is_empty() {
                    return a.stop();
                }
                a.follow()
            }))
            .build()
            .expect("http client")
    })
}

/// The client `fetch` sends with: redirects are followed by `send`, hop by hop.
fn wire() -> &'static reqwest::Client {
    static C: OnceLock<reqwest::Client> = OnceLock::new();
    C.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .cookie_store(true)
            .connect_timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("http client")
    })
}

/// Why a host may not be contacted (switched off in the Sources tab, forbidden by its terms); empty when it may.
pub fn refusal(host: &str) -> String {
    if sources::is_host_disabled(host) {
        return crate::i18n::tr("sources", "source switched off in the Sources tab");
    }
    match sources::for_host(host) {
        Some(s) if s.access == Access::Forbidden => crate::i18n::trf("sources", "source closed to programs by its terms: %1", &[&s.id]),
        _ => String::new(),
    }
}

fn pace_ms(host: &str) -> u64 {
    match sources::pace_for_host(host) {
        Some(p) => p,
        None => {
            warn_undeclared(host);
            UNDECLARED_PACE_MS
        }
    }
}

fn warn_undeclared(host: &str) {
    static W: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    if W.get_or_init(Default::default).lock().insert(host.to_string()) {
        log::warn!("[net] undeclared host {host}");
    }
}

/// What a queued request is told when it leaves the queue.
enum Go {
    /// Send it now; the slot frees the host's place on the wire when dropped.
    Send(Slot),
    /// The host asked to be left alone this many more seconds.
    Held(i64),
}

struct Ticket {
    priority: bool,
    background: Option<String>,
    /// The in-flight key (identical requests join the one queued).
    merge: String,
    tx: oneshot::Sender<Go>,
}

/// Order in a host's queue: priority, then ordinary, then background requests, each in arrival order. A background
/// request is never ahead of the shown page, even a "priority" one (it keeps it once promoted).
fn rank(t: &Ticket) -> u8 {
    if t.background.is_some() {
        2
    } else if t.priority {
        0
    } else {
        1
    }
}

fn insert_by_rank(q: &mut VecDeque<Ticket>, t: Ticket) {
    let r = rank(&t);
    let at = q.iter().position(|x| rank(x) > r).unwrap_or(q.len());
    q.insert(at, t);
}

#[derive(Default)]
struct HostQ {
    queue: VecDeque<Ticket>,
    inflight: usize,
    /// When the last request was sent (the pace counts from it).
    last: Option<Instant>,
    /// The host asked to wait until then.
    hold_until: Option<Instant>,
    timer_armed: bool,
    /// 429 / 503 without Retry-After in a row.
    strikes: u32,
}

struct Host {
    name: String,
    q: Mutex<HostQ>,
}

struct Slot {
    host: Arc<Host>,
    armed: bool,
}
impl Drop for Slot {
    fn drop(&mut self) {
        if self.armed {
            {
                let mut q = self.host.q.lock();
                q.inflight = q.inflight.saturating_sub(1);
            }
            pump(&self.host);
        }
    }
}

fn hosts() -> &'static Mutex<HashMap<String, Arc<Host>>> {
    static H: OnceLock<Mutex<HashMap<String, Arc<Host>>>> = OnceLock::new();
    H.get_or_init(Default::default)
}

fn host_state(host: &str) -> Arc<Host> {
    hosts().lock().entry(host.to_string()).or_insert_with(|| Arc::new(Host { name: host.to_string(), q: Mutex::new(HostQ::default()) })).clone()
}

fn arm(h: &Arc<Host>, q: &mut HostQ, wait: Duration) {
    if q.timer_armed {
        return;
    }
    let Ok(rt) = tokio::runtime::Handle::try_current() else { return };
    q.timer_armed = true;
    let h = h.clone();
    rt.spawn(async move {
        tokio::time::sleep(wait + Duration::from_millis(1)).await;
        h.q.lock().timer_armed = false;
        pump(&h);
    });
}

/// Sends what the host's queue allows now: its places on the wire, its pace, the wait it asked for.
fn pump(h: &Arc<Host>) {
    let parallel = sources::parallel_for_host(&h.name).max(1);
    let pace = Duration::from_millis(pace_ms(&h.name));
    let mut q = h.q.lock();
    loop {
        if q.inflight >= parallel || q.queue.is_empty() {
            return;
        }
        let now = Instant::now();
        if let Some(until) = q.hold_until {
            if until > now {
                let left = until - now;
                if left <= Duration::from_secs(HOLD_MAX_SEC as u64) {
                    arm(h, &mut q, left);
                    return;
                }
                // a long wait: every queued request answered now, so callers don't sit on a queue for minutes
                let secs = (left.as_millis() as i64 + 999) / 1000;
                for t in q.queue.drain(..) {
                    let _ = t.tx.send(Go::Held(secs));
                }
                return;
            }
            q.hold_until = None;
        }
        if let Some(last) = q.last {
            let since = now.saturating_duration_since(last);
            if since < pace {
                arm(h, &mut q, pace - since);
                return;
            }
        }
        let t = q.queue.pop_front().expect("queue not empty");
        match t.tx.send(Go::Send(Slot { host: h.clone(), armed: true })) {
            Ok(()) => {
                q.inflight += 1;
                q.last = Some(now);
            }
            // nobody waits for it any more (its caller went away)
            Err(Go::Send(mut s)) => s.armed = false,
            Err(Go::Held(_)) => {}
        }
    }
}

/// A caller joined a queued request: it takes the caller's priority, and a foreground caller brings a background one
/// back into line.
fn bump(host: &str, merge: &str, priority: bool, foreground: bool) {
    let h = host_state(host);
    let mut q = h.q.lock();
    let Some(i) = q.queue.iter().position(|t| t.merge == merge) else { return };
    let was = rank(&q.queue[i]);
    let mut t = q.queue.remove(i).expect("index checked");
    t.priority |= priority;
    if foreground {
        t.background = None;
    }
    if rank(&t) == was {
        q.queue.insert(i, t);
    } else {
        insert_by_rank(&mut q.queue, t);
    }
}

/// Waits for the request's turn in its host's queue: Ok(slot) to send it, Err(seconds) when the host asked to wait.
async fn queue_turn(h: &Arc<Host>, r: &Request, merge: &str) -> Result<Slot, i64> {
    let (tx, rx) = oneshot::channel();
    insert_by_rank(&mut h.q.lock().queue, Ticket { priority: r.priority, background: r.background.clone(), merge: merge.to_string(), tx });
    pump(h);
    match rx.await {
        Ok(Go::Send(s)) => Ok(s),
        Ok(Go::Held(s)) => Err(s),
        Err(_) => Err(0),
    }
}

// --------------------------------------------------------------------------------------------- disk cache
#[derive(Serialize, Deserialize)]
struct Meta {
    status: u16,
    fetched: DateTime<Utc>,
    url: String,
    #[serde(default)]
    content_type: String,
}

fn cache_root() -> PathBuf {
    let root = crate::paths::cache("http");
    static PRUNE: std::sync::Once = std::sync::Once::new();
    PRUNE.call_once(|| schedule_prune(root.clone()));
    root
}

fn cache_paths(key: &str) -> (PathBuf, PathBuf) {
    let h = hex::encode(Sha256::digest(key.as_bytes()));
    let dir = cache_root().join(&h[..2]);
    (dir.join(format!("{h}.json")), dir.join(format!("{h}.body")))
}

/// Nothing else ever deletes cache files (a user's Qt cache reached 390 MB in a week): pruned 60 s after the first use,
/// so start-up I/O is not slowed, then once a day for sessions left open (every 2 h on a phone, whose app can stay
/// alive in the background for days with a smaller cap).
fn schedule_prune(root: PathBuf) {
    let _ = std::thread::Builder::new().name("dw-cache-prune".into()).spawn(move || {
        std::thread::sleep(Duration::from_secs(60));
        loop {
            let (removed, kept) = prune(&root, SystemTime::now(), CACHE_MAX_AGE_SEC, CACHE_MAX_BYTES);
            if removed > 0 {
                log::info!("[net] cache: {removed} files removed, {} MB kept", kept >> 20);
            }
            std::thread::sleep(Duration::from_secs(if cfg!(any(target_os = "ios", target_os = "android")) { 2 * 3600 } else { 24 * 3600 }));
        }
    });
}

/// Removes the cache entries older than `max_age_sec`, then the oldest until the folder holds at most `max_bytes`.
/// An entry is this app's `<hash>.json` + `<hash>.body` (removed together) or a Qt app's `<hash>.bin`; temporary files
/// of a write that never ended go after a day. Only files of the cache folder are looked at: everything is
/// re-downloadable. Returns (files removed, bytes kept).
pub fn prune(root: &Path, now: SystemTime, max_age_sec: u64, max_bytes: u64) -> (usize, u64) {
    struct Entry {
        files: Vec<(PathBuf, u64)>,
        mtime: SystemTime,
    }
    let mut entries: HashMap<PathBuf, Entry> = HashMap::new();
    let mut removed = 0;
    let age = |m: SystemTime| now.duration_since(m).map(|d| d.as_secs()).unwrap_or(0);
    let Ok(dirs) = std::fs::read_dir(root) else { return (0, 0) };
    for d in dirs.flatten() {
        let Ok(files) = std::fs::read_dir(d.path()) else { continue };
        for f in files.flatten() {
            let p = f.path();
            let Ok(md) = f.metadata() else { continue };
            if !md.is_file() {
                continue;
            }
            let mtime = md.modified().unwrap_or(now);
            let name = f.file_name().to_string_lossy().into_owned();
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
            if matches!(ext, "json" | "body" | "bin") {
                let e = entries.entry(p.with_extension("")).or_insert(Entry { files: vec![], mtime });
                e.files.push((p.clone(), md.len()));
                e.mtime = e.mtime.max(mtime);
            } else if name.contains(".tmp") && age(mtime) > 24 * 3600 && std::fs::remove_file(&p).is_ok() {
                removed += 1;
            }
        }
    }
    let mut list: Vec<Entry> = vec![];
    for (_, e) in entries {
        if age(e.mtime) > max_age_sec {
            for (p, _) in &e.files {
                if std::fs::remove_file(p).is_ok() {
                    removed += 1;
                }
            }
        } else {
            list.push(e);
        }
    }
    let mut total: u64 = list.iter().flat_map(|e| e.files.iter().map(|f| f.1)).sum();
    if total > max_bytes {
        list.sort_by_key(|e| e.mtime);
        for e in &list {
            if total <= max_bytes {
                break;
            }
            for (p, size) in &e.files {
                if std::fs::remove_file(p).is_ok() {
                    removed += 1;
                    total = total.saturating_sub(*size);
                }
            }
        }
    }
    (removed, total)
}

/// Cached answer (any age) or None; does not touch the network.
pub fn cached(r: &Request) -> Option<Reply> {
    cached_if(r, |_| true)
}

/// The cached answer when its metadata passes `keep`; the body (up to tens of MB) is read only then.
fn cached_if(r: &Request, keep: impl FnOnce(&Meta) -> bool) -> Option<Reply> {
    cached_key_if(&r.key(), keep)
}

fn cached_key_if(key: &str, keep: impl FnOnce(&Meta) -> bool) -> Option<Reply> {
    let (m, b) = cache_paths(key);
    let meta: Meta = serde_json::from_slice(&std::fs::read(m).ok()?).ok()?;
    if !keep(&meta) {
        return None;
    }
    let body = std::fs::read(b).ok()?;
    Some(Reply {
        status: meta.status,
        body: Arc::new(body),
        from_cache: true,
        fetched: Some(meta.fetched),
        content_type: meta.content_type,
        final_url: meta.url,
        ..Default::default()
    })
}

/// Drops a cached answer (e.g. a 200 error page).
pub fn invalidate(r: &Request) {
    let (m, b) = cache_paths(&r.key());
    let _ = std::fs::remove_file(m);
    let _ = std::fs::remove_file(b);
}

/// Query parameters that carry a credential (e-Stat's `appId`, an `api_key`, a session): never written to the disk
/// cache, neither in an entry's metadata nor in the key its file name is hashed from (the answer does not depend on them).
const CREDENTIAL_PARAMS: [&str; 9] = ["appid", "api_key", "apikey", "access_key", "access_token", "token", "session", "password", "client_secret"];

/// `url` without its credential query parameters ([`CREDENTIAL_PARAMS`], any case); the other parameters keep their
/// order and spelling. Text that is no URL, or has no such parameter, comes back as it is.
pub fn without_credentials(url: &str) -> String {
    let Some((head, rest)) = url.split_once('?') else { return url.to_string() };
    let (query, frag) = match rest.split_once('#') {
        Some((q, f)) => (q, Some(f)),
        None => (rest, None),
    };
    let is_credential = |pair: &str| {
        let name = pair.split('=').next().unwrap_or("");
        CREDENTIAL_PARAMS.iter().any(|c| name.eq_ignore_ascii_case(c))
    };
    if !query.split('&').any(is_credential) {
        return url.to_string();
    }
    let kept: Vec<&str> = query.split('&').filter(|p| !p.is_empty() && !is_credential(p)).collect();
    let mut out = head.to_string();
    if !kept.is_empty() {
        out.push('?');
        out.push_str(&kept.join("&"));
    }
    if let Some(f) = frag {
        out.push('#');
        out.push_str(f);
    }
    out
}

fn store_cache(r: &Request, rep: &Reply) {
    let (key, meta, body) = cache_entry(r, rep);
    write_cache(&key, &meta, &body);
}

fn cache_entry(r: &Request, rep: &Reply) -> (String, Meta, Arc<Vec<u8>>) {
    let meta = Meta { status: rep.status, fetched: rep.fetched.unwrap_or_else(Utc::now), url: without_credentials(&r.url), content_type: rep.content_type.clone() };
    (r.key(), meta, rep.body.clone())
}

fn write_cache(key: &str, meta: &Meta, body: &[u8]) {
    let (m, b) = cache_paths(key);
    if crate::paths::write_atomic(&b, body).is_ok() {
        let _ = crate::paths::write_atomic(&m, &serde_json::to_vec(meta).unwrap_or_default());
    }
}

/// [`store_cache`] on a blocking thread: the async workers do not wait for the disk (bodies up to tens of MB).
async fn store_cache_off(r: &Request, rep: &Reply) {
    let (key, meta, body) = cache_entry(r, rep);
    if tokio::task::spawn_blocking(move || write_cache(&key, &meta, &body)).await.is_err() {
        store_cache(r, rep);
    }
}

/// The fresh cached answer of `r` (younger than its TTL, not refused), if any; the files read on a blocking thread. An
/// answer dated after now (the clock was set back since) is not fresh: it would stay so until the clock caught up.
async fn fresh_cached_off(r: &Request) -> Option<Reply> {
    if r.ttl_sec == 0 {
        return None;
    }
    let (key, ttl) = (r.key(), r.ttl_sec as i64);
    let c = tokio::task::spawn_blocking(move || cached_key_if(&key, |m| (0..ttl).contains(&(Utc::now() - m.fetched).num_seconds()) && m.status < 300)).await.ok().flatten()?;
    r.refused_if.as_ref().map(|f| f(&c.body).is_none()).unwrap_or(true).then_some(c)
}

/// The Retry-After header (delay-seconds or an HTTP-date) in seconds from now, capped; None when absent or unreadable.
pub fn retry_after_seconds(value: &str, now: DateTime<Utc>) -> Option<i64> {
    let v = value.trim();
    if v.is_empty() {
        return None;
    }
    if v.bytes().all(|c| c.is_ascii_digit()) {
        return Some(v.parse::<i64>().unwrap_or(RETRY_AFTER_CAP_SEC).clamp(0, RETRY_AFTER_CAP_SEC));
    }
    DateTime::parse_from_rfc2822(v).ok().map(|d| (d.with_timezone(&Utc) - now).num_seconds().clamp(0, RETRY_AFTER_CAP_SEC))
}

// --------------------------------------------------------------------------------------------- requests
fn inflight() -> &'static Mutex<HashMap<String, Vec<oneshot::Sender<Reply>>>> {
    static I: OnceLock<Mutex<HashMap<String, Vec<oneshot::Sender<Reply>>>>> = OnceLock::new();
    I.get_or_init(Default::default)
}

/// Some(receiver) when an identical request is on the wire (its answer will be shared); None: this one leads.
fn join_inflight(key: &str) -> Option<oneshot::Receiver<Reply>> {
    let mut m = inflight().lock();
    if let Some(waiters) = m.get_mut(key) {
        let (tx, rx) = oneshot::channel();
        waiters.push(tx);
        return Some(rx);
    }
    m.insert(key.to_string(), vec![]);
    None
}

/// Shorthand: GET `url` with a TTL.
pub async fn get(url: impl Into<String>, ttl_sec: u64) -> Reply {
    fetch(Request::get(url).ttl(ttl_sec)).await
}

fn net_log() -> bool {
    static L: OnceLock<bool> = OnceLock::new();
    *L.get_or_init(|| std::env::var_os("DW_NET_LOG").is_some())
}
fn app_clock() -> Instant {
    static T: OnceLock<Instant> = OnceLock::new();
    *T.get_or_init(Instant::now)
}

static PAUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static RESUMED: tokio::sync::Notify = tokio::sync::Notify::const_new();

/// No request goes out while paused: each waits, before its host's queue, until [`set_paused`]`(false)` (cached answers
/// are still served). Android, in a process its background job started with no app in it (src-tauri/src/lib.rs): the
/// data domains' own services, started for the job's pass, would otherwise keep polling between passes, outside the
/// job's network and battery conditions, until Android ends the process.
pub fn set_paused(on: bool) {
    if PAUSED.swap(on, std::sync::atomic::Ordering::SeqCst) != on {
        log::info!("[net] requests {}", if on { "paused until the next background run or the app" } else { "resumed" });
    }
    if !on {
        RESUMED.notify_waiters();
    }
}

async fn until_resumed() {
    loop {
        let n = RESUMED.notified();
        if !PAUSED.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        n.await;
    }
}

/// The request through the cache, the host's queue and pacing, and the switches.
pub async fn fetch(mut r: Request) -> Reply {
    app_clock();
    if r.background.is_none() {
        r.background = background_tag();
    }
    let Ok(u) = url::Url::parse(&r.url) else { return Reply::fail(0, "bad URL") };
    // web requests only: URLs from feeds (images, links) could name file://, ftp:// or an app scheme
    let host = u.host_str().map(|h| h.to_lowercase()).unwrap_or_default();
    if !matches!(u.scheme(), "http" | "https") || host.is_empty() {
        return Reply::fail(0, "only http and https addresses are requested");
    }
    if sources::for_host(&host).is_none() {
        warn_undeclared(&host);
    }
    let why = refusal(&host);
    if !why.is_empty() {
        return Reply::fail(0, why);
    }
    #[cfg(any(test, feature = "test-net"))]
    if let Some(rep) = testing::intercept(&r, &host).await {
        return rep;
    }
    if let Some(c) = fresh_cached_off(&r).await {
        return c;
    }
    let shareable = r.method == "GET" || r.method == "HEAD";
    let ik = r.inflight_key();
    if shareable {
        if let Some(rx) = join_inflight(&ik) {
            // the request it joins takes this caller's place in line
            bump(&host, &ik, r.priority, r.background.is_none());
            // the leader's caller went away (a page closed, its RPC dropped): ask again ourselves
            return match rx.await {
                Ok(rep) => rep,
                Err(_) => Box::pin(fetch(r)).await,
            };
        }
    }
    // While this request leads, its key stays in the in-flight table; if this future is dropped before the answer,
    // the guard removes the key (and with it the waiters' senders, so they ask again) instead of leaving every later
    // identical request waiting forever.
    let mut lead = Lead(shareable.then(|| ik.clone()));
    let rep = network(&r, &host, &ik).await;
    if let Some(key) = lead.0.take() {
        if let Some(waiters) = inflight().lock().remove(&key) {
            for w in waiters {
                let _ = w.send(rep.clone());
            }
        }
    }
    rep
}

struct Lead(Option<String>);
impl Drop for Lead {
    fn drop(&mut self) {
        if let Some(k) = self.0.take() {
            inflight().lock().remove(&k);
        }
    }
}

/// The failure, or the stale cached answer when the request allows it; the copy (up to tens of MB) is read on a
/// blocking thread: a hold ending answers its whole queue at once.
async fn stale_or(r: &Request, mut fail: Reply) -> Reply {
    if r.stale_on_error {
        let key = r.key();
        if let Some(mut c) = tokio::task::spawn_blocking(move || cached_key_if(&key, |_| true)).await.ok().flatten() {
            if c.status < 300 && r.refused_if.as_ref().map(|f| f(&c.body).is_none()).unwrap_or(true) {
                c.stale = true;
                c.retry_after_sec = fail.retry_after_sec;
                return c;
            }
        }
    }
    fail.error = sources::redact_urls(&fail.error);
    fail
}

/// What came back from the wire (after the redirects).
struct Wired {
    status: u16,
    final_url: String,
    content_type: String,
    retry_after: Option<i64>,
    body: Vec<u8>,
}

/// A redirect leaves the host the request was paced for: the target is checked like a request of its own (switched
/// off, forbidden, pace); https → http is refused.
async fn check_redirect(from: &url::Url, to: &url::Url, host: &str) -> Result<(), String> {
    let scheme = to.scheme();
    if !matches!(scheme, "http" | "https") || (from.scheme() == "https" && scheme != "https") {
        return Err("redirect to a less safe URL refused".into());
    }
    let th = to.host_str().map(|h| h.to_lowercase()).unwrap_or_default();
    if th == host || Some(th.as_str()) == from.host_str().map(|h| h.to_lowercase()).as_deref() {
        return Ok(());
    }
    let why = refusal(&th);
    if !why.is_empty() {
        return Err(format!("redirect to {th}: {why}"));
    }
    let pace = Duration::from_millis(pace_ms(&th));
    let t = host_state(&th);
    let wait = {
        let mut q = t.q.lock();
        // the target asked to be left alone (a 429 / 503 or a refusal it sent): not contacted through a redirect either
        if let Some(left) = q.hold_until.map(|h| h.saturating_duration_since(Instant::now())).filter(|d| !d.is_zero()) {
            return Err(format!("redirect to {th} refused: the server asked to wait {} s", left.as_secs().max(1)));
        }
        let wait = q.last.map(|l| pace.saturating_sub(l.elapsed())).unwrap_or_default();
        if wait.is_zero() {
            q.last = Some(Instant::now());
            return Ok(());
        }
        wait
    };
    if wait > Duration::from_millis(REDIRECT_WAIT_MAX_MS) {
        return Err(format!("redirect to {th} refused: too soon for its request pace"));
    }
    tokio::time::sleep(wait + Duration::from_millis(1)).await;
    t.q.lock().last = Some(Instant::now());
    Ok(())
}

fn send_error(e: &reqwest::Error, host: &str) -> String {
    if e.is_timeout() {
        "timeout".to_string()
    } else if e.is_connect() {
        format!("cannot connect to {host}")
    } else {
        // reqwest names the URL, query and its credentials included: the host only
        crate::sources::redact_urls(&e.to_string())
    }
}

/// Sends the request, following its redirects hop by hop; the transfer timeout counts from the last bytes received.
/// `answered`: the host of the last hop (the one whose answer, or silence, this is).
async fn send(r: &Request, host: &str, answered: &mut String) -> Result<Wired, (u16, String)> {
    let idle = Duration::from_millis(r.timeout_ms.max(1));
    let mut url = url::Url::parse(&r.url).map_err(|_| (0, "bad URL".to_string()))?;
    let mut method = reqwest::Method::from_bytes(r.method.as_bytes()).unwrap_or(reqwest::Method::GET);
    let mut body = r.body.clone();
    let mut headers = r.headers.clone();
    for _ in 0..=MAX_REDIRECTS {
        let mut rb = wire().request(method.clone(), url.clone());
        for (k, v) in &headers {
            rb = rb.header(k, v);
        }
        if !body.is_empty() {
            rb = rb.body(body.clone());
        }
        let mut resp = match tokio::time::timeout(idle, rb.send()).await {
            Err(_) => return Err((0, "timeout".into())),
            Ok(Err(e)) => return Err((0, send_error(&e, host))),
            Ok(Ok(x)) => x,
        };
        let status = resp.status();
        let location = resp.headers().get(reqwest::header::LOCATION).and_then(|v| v.to_str().ok()).map(str::to_string);
        if status.is_redirection() && status.as_u16() != 304 {
            if let Some(to) = location.and_then(|l| url.join(&l).ok()) {
                check_redirect(&url, &to, host).await.map_err(|e| (0, e))?;
                let code = status.as_u16();
                if code == 303 || ((code == 301 || code == 302) && method == reqwest::Method::POST) {
                    method = reqwest::Method::GET;
                    body.clear();
                    headers.retain(|(k, _)| !k.eq_ignore_ascii_case("content-type") && !k.eq_ignore_ascii_case("content-length"));
                }
                if to.host_str() != url.host_str() {
                    // credentials stay with the host they were meant for
                    headers.retain(|(k, _)| !["authorization", "cookie", "proxy-authorization"].iter().any(|s| k.eq_ignore_ascii_case(s)));
                }
                url = to;
                *answered = url.host_str().map(|h| h.to_lowercase()).unwrap_or_else(|| host.to_string());
                continue;
            }
        }
        let content_type = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        let retry_after = resp.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| retry_after_seconds(v, Utc::now()));
        // the body is capped once decoded: a declared length over the cap is refused before reading, and an endless or
        // inflating one is cut at the chunk that goes over (the connection dropped with the response)
        let cap = r.max_body.max(1);
        let too_big = || (status.as_u16(), format!("response larger than {} MB", cap.div_ceil(1 << 20)));
        if resp.content_length().map(|n| n > cap).unwrap_or(false) {
            return Err(too_big());
        }
        let mut buf: Vec<u8> = Vec::with_capacity(resp.content_length().unwrap_or(0).min(cap).min(64 << 20) as usize);
        loop {
            match tokio::time::timeout(idle, resp.chunk()).await {
                Err(_) => return Err((status.as_u16(), "timeout".into())),
                Ok(Err(e)) => return Err((status.as_u16(), send_error(&e, host))),
                Ok(Ok(None)) => break,
                Ok(Ok(Some(c))) => {
                    if buf.len() as u64 + c.len() as u64 > cap {
                        return Err(too_big());
                    }
                    buf.extend_from_slice(&c)
                }
            }
        }
        return Ok(Wired { status: status.as_u16(), final_url: url.to_string(), content_type, retry_after, body: buf });
    }
    Err((0, "too many redirects".into()))
}

async fn network(r: &Request, host: &str, merge: &str) -> Reply {
    until_resumed().await;
    let hs = host_state(host);
    let queued = Instant::now();
    let slot = match queue_turn(&hs, r, merge).await {
        Ok(s) => s,
        Err(left) => {
            let mut f = Reply::fail(429, format!("HTTP 429 (the server asked to wait {left} s)"));
            f.retry_after_sec = Some(left);
            return stale_or(r, f).await;
        }
    };
    // its turn has come: a preflight failing here sends nothing
    if let Some(why) = r.preflight.as_ref().and_then(|f| f()) {
        return Reply::fail(0, why);
    }
    // an identical request answered while this one waited: its fresh cached answer is served (the next one goes)
    if let Some(c) = fresh_cached_off(r).await {
        return c;
    }
    let sent = Instant::now();
    let mut answered = host.to_string();
    let res = send(r, host, &mut answered).await;
    let now_ms = Instant::now();
    // a redirect to another host: the wait it asks for, and its health in Sources, are that host's (a declared source;
    // an undeclared one counts for the host the request was for)
    let (hs_at, host_at) = if answered != host && sources::for_host(&answered).is_some() {
        (host_state(&answered), answered.as_str())
    } else {
        (hs.clone(), host)
    };
    let mut rep = match res {
        Err((status, msg)) => Reply::fail(status, msg),
        Ok(w) => {
            let mut rep = Reply { status: w.status, fetched: Some(Utc::now()), content_type: w.content_type, final_url: w.final_url, ..Default::default() };
            if w.status == 429 || w.status == 503 {
                rep.retry_after_sec = w.retry_after;
            }
            if !(200..300).contains(&w.status) {
                rep.error = format!("HTTP {}", w.status);
            }
            rep.body = Arc::new(w.body);
            rep
        }
    };
    // a refusal sent as a 200 (a daily quota), and a 429 / 503 that names no wait: the host is left alone a while, its
    // queue served stale copies; an answer that goes through ends the run
    {
        let mut q = hs_at.q.lock();
        let hold = |q: &mut HostQ, sec: i64| {
            let until = Instant::now() + Duration::from_secs(sec.max(0) as u64);
            q.hold_until = Some(q.hold_until.map(|h| h.max(until)).unwrap_or(until));
        };
        if rep.status == 429 || rep.status == 503 {
            match rep.retry_after_sec {
                Some(s) if s > 0 => hold(&mut q, s),
                _ => {
                    let wait = (BACKOFF_FIRST_SEC << q.strikes.min(4)).min(BACKOFF_MAX_SEC);
                    q.strikes += 1;
                    hold(&mut q, wait);
                    rep.retry_after_sec = Some(wait);
                    if net_log() || q.strikes == 1 {
                        log::info!("[net] {host_at} refused (HTTP {}): left alone {wait} s", rep.status);
                    }
                }
            }
        } else if rep.ok() {
            if let Some(why) = r.refused_if.as_ref().and_then(|f| f(&rep.body)) {
                rep.error = why;
                hold(&mut q, REFUSED_HOLD_SEC);
            } else {
                q.strikes = 0;
            }
        }
    }
    // the host's next request may go (its pace counts from this one's start), once a hold this answer asks for is set:
    // released before, the next one went out to a server that had just said to wait
    drop(slot);
    sources::record_result(host_at, rep.ok(), &sources::redact_urls(&rep.error));
    if net_log() {
        let path = url::Url::parse(&r.url).map(|u| u.path().to_string()).unwrap_or_default();
        let what = if rep.ok() { "ok".to_string() } else { sources::redact_urls(&rep.error).chars().take(60).collect() };
        // the queue it waited in: priority, or the page a background preload asked for
        let line = if r.priority { "  priority".to_string() } else { r.background.as_ref().map(|t| format!("  background {t}")).unwrap_or_default() };
        eprintln!(
            "[net] {:>6} ms  {host}{path}  {what}  queued {} ms  wire {} ms  {} B{line}",
            app_clock().elapsed().as_millis(),
            sent.duration_since(queued).as_millis(),
            now_ms.duration_since(sent).as_millis(),
            rep.body.len()
        );
    }
    if !rep.ok() {
        let mut f = Reply::fail(rep.status, rep.error.clone());
        f.retry_after_sec = rep.retry_after_sec;
        f.final_url = rep.final_url.clone();
        f.content_type = rep.content_type.clone();
        return stale_or(r, f).await;
    }
    if !r.no_store {
        store_cache_off(r, &rep).await;
    }
    rep
}

// --------------------------------------------------------------------------------------------- tests only
#[cfg(all(feature = "test-net", not(debug_assertions)))]
compile_error!("dw-core's test-net feature (the fake network of the tests) cannot be built into a release build");

/// The fake network of the tests (port of tests/charts/data/FakeNet.h and Qt's charts::data::testing::setTransport):
/// while a handler is installed every [`fetch`] is answered by it — nothing leaves the machine, no pacing, no disk
/// cache (read or written), no shared in-flight request. The source switches still apply. Compiled only for
/// dw-core's own tests and with the `test-net` feature, which other crates enable in their `[dev-dependencies]`
/// (never in a release build: see the compile_error above).
///
/// ```ignore
/// let _net = dw_core::net::testing::install(|r| FakeReply::json(json!({"ok": 1})));  // serialises the tests
/// … the code under test …
/// assert_eq!(dw_core::net::testing::calls()[0].host, "api.binance.com");
/// ```
#[cfg(any(test, feature = "test-net"))]
pub mod testing {
    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
    pub enum Kind {
        #[default]
        Normal,
        /// A dropped connection: nothing until the request's own timeout, then "timeout".
        Drop,
        /// A host that cannot be resolved (what reqwest reports for a DNS failure: "cannot connect to <host>").
        Dns,
    }

    #[derive(Clone, Debug, Default)]
    pub struct FakeReply {
        pub status: u16,
        pub body: Vec<u8>,
        pub headers: Vec<(String, String)>,
        pub kind: Kind,
        /// The answer comes after this long (a slow server).
        pub delay_ms: u64,
    }
    impl FakeReply {
        pub fn json(v: serde_json::Value) -> Self {
            Self::json_status(v, 200)
        }
        pub fn json_status(v: serde_json::Value, status: u16) -> Self {
            FakeReply { status, body: serde_json::to_vec(&v).unwrap_or_default(), headers: vec![("content-type".into(), "application/json".into())], ..Default::default() }
        }
        pub fn text(body: impl Into<Vec<u8>>, status: u16) -> Self {
            FakeReply { status, body: body.into(), ..Default::default() }
        }
        pub fn drop() -> Self {
            FakeReply { kind: Kind::Drop, ..Default::default() }
        }
        pub fn dns() -> Self {
            FakeReply { kind: Kind::Dns, ..Default::default() }
        }
        pub fn header(mut self, k: &str, v: &str) -> Self {
            self.headers.push((k.into(), v.into()));
            self
        }
        pub fn delay(mut self, ms: u64) -> Self {
            self.delay_ms = ms;
            self
        }
    }

    /// One request the fake answered.
    #[derive(Clone, Debug)]
    pub struct Call {
        pub host: String,
        pub url: String,
        pub method: String,
        pub headers: Vec<(String, String)>,
        pub body: Vec<u8>,
    }
    impl Call {
        pub fn header(&self, name: &str) -> Option<String> {
            self.headers.iter().find(|h| h.0.eq_ignore_ascii_case(name)).map(|h| h.1.clone())
        }
        /// A query parameter of the URL, decoded.
        pub fn param(&self, k: &str) -> Option<String> {
            url::Url::parse(&self.url).ok()?.query_pairs().find(|(a, _)| a == k).map(|(_, v)| v.into_owned())
        }
    }

    pub type Handler = Arc<dyn Fn(&Request) -> FakeReply + Send + Sync>;

    fn handler() -> &'static Mutex<Option<Handler>> {
        static H: OnceLock<Mutex<Option<Handler>>> = OnceLock::new();
        H.get_or_init(Default::default)
    }
    fn log() -> &'static Mutex<Vec<Call>> {
        static C: OnceLock<Mutex<Vec<Call>>> = OnceLock::new();
        C.get_or_init(Default::default)
    }
    fn serial() -> &'static Mutex<()> {
        static S: OnceLock<Mutex<()>> = OnceLock::new();
        S.get_or_init(Default::default)
    }

    /// While alive: the fake answers, and no other test of the binary installs its own (they wait for this one).
    pub struct Guard {
        _serial: parking_lot::MutexGuard<'static, ()>,
    }
    impl Drop for Guard {
        fn drop(&mut self) {
            *handler().lock() = None;
            log().lock().clear();
        }
    }

    /// Installs `h` as the network until the guard is dropped; the calls recorded so far are forgotten.
    pub fn install(h: impl Fn(&Request) -> FakeReply + Send + Sync + 'static) -> Guard {
        let g = Guard { _serial: serial().lock() };
        log().lock().clear();
        *handler().lock() = Some(Arc::new(h));
        g
    }
    /// Replaces the handler of the installed fake (the test keeps its guard).
    pub fn set_handler(h: impl Fn(&Request) -> FakeReply + Send + Sync + 'static) {
        *handler().lock() = Some(Arc::new(h));
    }
    /// The requests answered since install (or since the last clear_calls).
    pub fn calls() -> Vec<Call> {
        log().lock().clone()
    }
    pub fn clear_calls() {
        log().lock().clear();
    }
    pub fn installed() -> bool {
        handler().lock().is_some()
    }

    /// Serialises a test that uses the REAL network (a local server) with the fake's tests: nothing is installed.
    pub fn exclusive() -> Guard {
        let g = Guard { _serial: serial().lock() };
        *handler().lock() = None;
        g
    }

    pub(super) async fn intercept(r: &Request, host: &str) -> Option<Reply> {
        let h = handler().lock().clone()?;
        if let Some(why) = r.preflight.as_ref().and_then(|f| f()) {
            return Some(Reply::fail(0, why));
        }
        log().lock().push(Call { host: host.to_string(), url: r.url.clone(), method: r.method.clone(), headers: r.headers.clone(), body: r.body.clone() });
        let f = h(r);
        if f.delay_ms > 0 {
            tokio::time::sleep(Duration::from_millis(f.delay_ms)).await;
        }
        match f.kind {
            Kind::Drop => {
                tokio::time::sleep(Duration::from_millis(r.timeout_ms)).await;
                sources::record_result(host, false, "timeout");
                return Some(Reply::fail(0, "timeout"));
            }
            Kind::Dns => {
                let msg = format!("cannot connect to {host}");
                sources::record_result(host, false, &msg);
                return Some(Reply::fail(0, msg));
            }
            Kind::Normal => {}
        }
        let head = |k: &str| f.headers.iter().find(|h| h.0.eq_ignore_ascii_case(k)).map(|h| h.1.clone());
        let content_type = head("content-type").unwrap_or_default();
        let mut retry_after = head("retry-after").and_then(|v| retry_after_seconds(&v, Utc::now()));
        let ok = (200..300).contains(&f.status);
        if f.status == 429 || f.status == 503 {
            retry_after = Some(retry_after.unwrap_or(BACKOFF_FIRST_SEC));
        }
        let refused = if ok { r.refused_if.as_ref().and_then(|g| g(&f.body)) } else { None };
        sources::record_result(host, ok && refused.is_none(), &refused.clone().unwrap_or_else(|| if ok { String::new() } else { format!("HTTP {}", f.status) }));
        Some(Reply {
            status: f.status,
            body: Arc::new(if ok && refused.is_none() { f.body } else { vec![] }),
            error: refused.unwrap_or_else(|| if ok { String::new() } else { format!("HTTP {}", f.status) }),
            fetched: Some(Utc::now()),
            retry_after_sec: retry_after,
            content_type,
            final_url: r.url.clone(),
            ..Default::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // a background run's process with no app (Android): paused, a request waits before its host's queue until resumed
    #[tokio::test]
    async fn paused_requests_wait_for_the_resume() {
        set_paused(true);
        let w = tokio::spawn(until_resumed());
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(!w.is_finished());
        set_paused(false);
        tokio::time::timeout(Duration::from_secs(1), w).await.expect("resumed").unwrap();
    }

    // a redirect to a host that asked to be left alone is not followed
    #[tokio::test]
    async fn a_redirect_to_a_held_host_is_refused() {
        let from = url::Url::parse("https://a.example/x").unwrap();
        let to = url::Url::parse("https://held.example/y").unwrap();
        host_state("held.example").q.lock().hold_until = Some(Instant::now() + Duration::from_secs(60));
        let e = check_redirect(&from, &to, "a.example").await.unwrap_err();
        assert!(e.contains("asked to wait"), "{e}");
        host_state("held.example").q.lock().hold_until = None;
        assert!(check_redirect(&from, &to, "a.example").await.is_ok());
    }

    // e-Stat's appId (and any credential parameter) is neither in the cache key nor in the metadata written to disk
    #[test]
    fn credentials_stay_out_of_the_cache() {
        let u = "https://api.e-stat.go.jp/rest/3.0/app/json/getStatsData?appId=SECRET123&statsDataId=0004052037&lang=E";
        assert_eq!(without_credentials(u), "https://api.e-stat.go.jp/rest/3.0/app/json/getStatsData?statsDataId=0004052037&lang=E");
        assert_eq!(without_credentials("https://x.org/a?API_KEY=s&id=1#f"), "https://x.org/a?id=1#f");
        assert_eq!(without_credentials("https://x.org/a?token=s"), "https://x.org/a");
        assert_eq!(without_credentials("https://x.org/a?key=1&page_token=2"), "https://x.org/a?key=1&page_token=2");
        let a = Request::get(u);
        let b = Request::get(u.replace("SECRET123", "OTHER"));
        assert!(!a.key().contains("SECRET123"));
        assert_eq!(a.key(), b.key());
        assert_ne!(Request::get("https://x.org/a?id=1").key(), Request::get("https://x.org/a?id=2").key());
        // what is written to disk: the metadata names the URL without the key
        let r = Request::get(u).cache_key("dwtest e-stat credentials");
        store_cache(&r, &Reply { status: 200, body: Arc::new(b"{}".to_vec()), ..Default::default() });
        let (m, _) = cache_paths(&r.key());
        let meta = std::fs::read_to_string(&m).unwrap();
        assert!(meta.contains("statsDataId") && !meta.contains("SECRET123"), "{meta}");
        assert!(!cached(&r).unwrap().final_url.contains("SECRET123"));
        invalidate(&r);
    }

    // A leading request dropped before its answer must not leave its key behind (later identical requests would wait
    // forever).
    #[tokio::test]
    async fn dropped_leader_frees_its_key() {
        let _x = testing::exclusive();
        let key = "GET test://dropped".to_string();
        assert!(join_inflight(&key).is_none()); // this call leads
        {
            let _lead = Lead(Some(key.clone()));
        } // the leader's future dropped here
        assert!(!inflight().lock().contains_key(&key));
        let rx = {
            assert!(join_inflight(&key).is_none());
            let l = Lead(Some(key.clone()));
            let rx = join_inflight(&key).expect("a follower");
            drop(l);
            rx
        };
        assert!(rx.await.is_err(), "the follower learns the leader is gone and asks again");
    }

    fn ticket(priority: bool, bg: Option<&str>, merge: &str) -> (Ticket, oneshot::Receiver<Go>) {
        let (tx, rx) = oneshot::channel();
        (Ticket { priority, background: bg.map(str::to_string), merge: merge.into(), tx }, rx)
    }
    fn order(h: &Arc<Host>) -> Vec<String> {
        h.q.lock().queue.iter().map(|t| t.merge.clone()).collect()
    }

    // The Qt app's rank: priority, then ordinary, then background, each in arrival order; promote and a foreground
    // caller bring a background request back into line.
    #[test]
    fn queue_order_promote_and_bump() {
        let h = host_state("queue-order.test");
        let mut keep = vec![];
        for (p, bg, m) in [(false, Some("market/x"), "bg1"), (false, None, "a"), (true, None, "p1"), (false, Some("economy/y"), "bg2"), (false, None, "b"), (true, None, "p2"), (true, Some("market/x"), "bgp")] {
            let (t, rx) = ticket(p, bg, m);
            keep.push(rx);
            insert_by_rank(&mut h.q.lock().queue, t);
        }
        assert_eq!(order(&h), ["p1", "p2", "a", "b", "bg1", "bg2", "bgp"]);
        assert_eq!(promote("market/x"), 2);
        // bg1 is ordinary now, bgp keeps its priority once promoted
        assert_eq!(order(&h), ["p1", "p2", "bgp", "a", "b", "bg1", "bg2"]);
        bump("queue-order.test", "bg2", false, true);
        assert_eq!(order(&h), ["p1", "p2", "bgp", "a", "b", "bg1", "bg2"]);
        assert!(h.q.lock().queue.iter().all(|t| t.background.is_none()));
        bump("queue-order.test", "bg1", true, true);
        assert_eq!(order(&h), ["p1", "p2", "bgp", "bg1", "a", "b", "bg2"]);
        h.q.lock().queue.clear();
    }

    // A host that asked to wait long answers the requests already queued at once (they are never sent); a short wait
    // holds them.
    #[tokio::test]
    async fn hold_applies_to_queued_requests() {
        let _x = testing::exclusive();
        let h = host_state("hold.test");
        h.q.lock().hold_until = Some(Instant::now() + Duration::from_secs(120));
        let r = Request::get("https://hold.test/a");
        let (a, b) = tokio::join!(queue_turn(&h, &r, "a"), queue_turn(&h, &r, "b"));
        assert!(matches!(a, Err(s) if (119..=120).contains(&s)));
        assert!(matches!(b, Err(_)));
        assert!(h.q.lock().queue.is_empty());
        assert_eq!(h.q.lock().inflight, 0);

        let h = host_state("hold-short.test");
        h.q.lock().hold_until = Some(Instant::now() + Duration::from_millis(300));
        let t0 = Instant::now();
        let s = queue_turn(&h, &r, "c").await.ok().expect("sent after the short wait");
        assert!(t0.elapsed() >= Duration::from_millis(290));
        assert_eq!(h.q.lock().inflight, 1);
        drop(s);
        assert_eq!(h.q.lock().inflight, 0);
    }

    // A caller that went away while queued does not keep the host's place on the wire.
    #[tokio::test]
    async fn abandoned_ticket_frees_its_place() {
        let _x = testing::exclusive();
        let h = host_state("abandon.test");
        let r = Request::get("https://abandon.test/");
        let first = queue_turn(&h, &r, "1").await.ok().expect("first goes at once");
        {
            let f = queue_turn(&h, &r, "2");
            let _ = tokio::time::timeout(Duration::from_millis(10), f).await; // dropped while queued
        }
        drop(first);
        tokio::time::sleep(Duration::from_millis(UNDECLARED_PACE_MS + 50)).await;
        let q = h.q.lock();
        assert_eq!(q.inflight, 0);
        assert!(q.queue.is_empty());
    }

    #[tokio::test]
    async fn redirect_checks() {
        let _x = testing::exclusive();
        let u = |s: &str| url::Url::parse(s).unwrap();
        assert_eq!(check_redirect(&u("https://a.test/x"), &u("http://a.test/y"), "a.test").await.unwrap_err(), "redirect to a less safe URL refused");
        assert!(check_redirect(&u("https://a.test/x"), &u("ftp://a.test/y"), "a.test").await.is_err());
        assert!(check_redirect(&u("http://a.test/x"), &u("https://a.test/y"), "a.test").await.is_ok());
        // another host is paced: just used, an undeclared host waits its 250 ms
        let t0 = Instant::now();
        assert!(check_redirect(&u("https://a.test/x"), &u("https://redirect-target.test/y"), "a.test").await.is_ok());
        assert!(check_redirect(&u("https://a.test/x"), &u("https://redirect-target.test/z"), "a.test").await.is_ok());
        assert!(t0.elapsed() >= Duration::from_millis(UNDECLARED_PACE_MS - 5));
    }

    #[test]
    fn retry_after() {
        let now = Utc::now();
        assert_eq!(retry_after_seconds("120", now), Some(120));
        assert_eq!(retry_after_seconds("99999999999", now), Some(RETRY_AFTER_CAP_SEC));
        assert_eq!(retry_after_seconds("", now), None);
        assert_eq!(retry_after_seconds("soon", now), None);
        assert_eq!(retry_after_seconds("-5", now), None);
    }

    #[test]
    fn prune_age_size_and_qt_leftovers() {
        let root = std::env::temp_dir().join(format!("dw-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let d = root.join("ab");
        std::fs::create_dir_all(&d).unwrap();
        let now = SystemTime::now();
        let write = |name: &str, size: usize, age_days: u64| {
            let p = d.join(name);
            std::fs::write(&p, vec![0u8; size]).unwrap();
            let f = std::fs::File::options().write(true).open(&p).unwrap();
            f.set_modified(now - Duration::from_secs(age_days * 86400)).unwrap();
        };
        write("old.json", 10, 40);
        write("old.body", 100, 40);
        write("qt-old.bin", 100, 31);
        write("a.json", 10, 3);
        write("a.body", 1000, 3);
        write("b.json", 10, 2);
        write("b.body", 1000, 2);
        write("qt-new.bin", 500, 1);
        write("x.body.tmp123", 5, 2);
        let (removed, kept) = prune(&root, now, CACHE_MAX_AGE_SEC, 2000);
        let left: HashSet<String> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        // too old: gone; then the oldest entry (a, both files) until under 2000 bytes
        assert_eq!(left, ["b.json", "b.body", "qt-new.bin"].iter().map(|s| s.to_string()).collect());
        assert_eq!(removed, 6);
        assert_eq!(kept, 1510);
        let _ = std::fs::remove_dir_all(&root);
    }

    // The transfer timeout counts from the last bytes received: a body that keeps arriving is not cut off.
    #[tokio::test]
    async fn transfer_timeout_is_idle_time() {
        let _x = testing::exclusive();
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let n = s.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    if req.starts_with("GET /slow") {
                        let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\n").await;
                        for _ in 0..6 {
                            tokio::time::sleep(Duration::from_millis(150)).await;
                            let _ = s.write_all(b"x").await;
                        }
                    } else if req.starts_with("GET /silent") {
                        tokio::time::sleep(Duration::from_secs(3)).await;
                    } else if req.starts_with("GET /moved") {
                        let _ = s.write_all(b"HTTP/1.1 302 Found\r\nLocation: /slow\r\nContent-Length: 0\r\n\r\n").await;
                    }
                });
            }
        });
        let base = format!("http://127.0.0.1:{port}");
        let rep = fetch(Request::get(format!("{base}/slow")).timeout_ms(400).no_store().stale_on_error(false)).await;
        assert!(rep.ok(), "{}", rep.describe());
        assert_eq!(rep.body.len(), 6);
        let rep = fetch(Request::get(format!("{base}/silent")).timeout_ms(300).no_store().stale_on_error(false)).await;
        assert_eq!(rep.error, "timeout");
        let rep = fetch(Request::get(format!("{base}/moved")).timeout_ms(400).no_store().stale_on_error(false)).await;
        assert!(rep.ok(), "{}", rep.describe());
        assert!(rep.final_url.ends_with("/slow"));
        let rep = fetch(Request::get("file:///etc/hosts")).await;
        assert_eq!(rep.error, "only http and https addresses are requested");
    }

    // A body over the cap is refused from its Content-Length, or cut at the chunk that goes over when it never ends.
    #[tokio::test]
    async fn oversized_body_is_aborted() {
        let _x = testing::exclusive();
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let n = s.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    if req.starts_with("GET /declared") {
                        let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5000\r\n\r\n").await;
                        let _ = s.write_all(&[b'x'; 5000]).await;
                    } else if req.starts_with("GET /endless") {
                        // chunked, never ends: 16 KB chunks until the client goes away
                        if s.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n").await.is_err() {
                            return;
                        }
                        let chunk = [b'y'; 16384];
                        loop {
                            if s.write_all(b"4000\r\n").await.is_err() || s.write_all(&chunk).await.is_err() || s.write_all(b"\r\n").await.is_err() {
                                return;
                            }
                        }
                    } else {
                        let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc").await;
                    }
                });
            }
        });
        let base = format!("http://127.0.0.1:{port}");
        let get = |p: &str| Request::get(format!("{base}{p}")).timeout_ms(3000).no_store().stale_on_error(false);
        let rep = fetch(get("/declared").max_body(4000)).await;
        assert!(!rep.ok() && rep.error.starts_with("response larger than"), "{}", rep.describe());
        assert!(rep.body.is_empty());
        let rep = fetch(get("/declared").max_body(5000)).await;
        assert!(rep.ok(), "at the cap itself: {}", rep.describe());
        let rep = fetch(get("/endless").max_body(1 << 20)).await;
        assert!(!rep.ok() && rep.error.starts_with("response larger than 1 MB"), "{}", rep.describe());
        let rep = fetch(get("/small")).await;
        assert_eq!((rep.ok(), rep.body.len()), (true, 3));
        assert_eq!(Request::get("https://x.example/").max_body, MAX_BODY_BYTES);
    }
}

#[cfg(test)]
mod tests_fake_net {
    use super::*;

    #[tokio::test]
    async fn fake_network_answers_and_records_without_cache() {
        let _net = testing::install(|r| {
            if r.url.contains("/down") {
                testing::FakeReply::dns()
            } else if r.url.contains("/slow") {
                testing::FakeReply::text("wait", 429).header("Retry-After", "7")
            } else {
                testing::FakeReply::json(serde_json::json!({"ok": 1}))
            }
        });
        let a = fetch(Request::get("https://fake.example/a?x=1%202").ttl(3600)).await;
        assert!(a.ok());
        assert!(!a.from_cache);
        assert_eq!(a.json::<serde_json::Value>().unwrap()["ok"], 1);
        assert!(cached(&Request::get("https://fake.example/a?x=1%202")).is_none(), "nothing written to the disk cache");
        let b = fetch(Request::get("https://fake.example/slow")).await;
        assert_eq!((b.status, b.error.as_str(), b.retry_after_sec), (429, "HTTP 429", Some(7)));
        let c = fetch(Request::get("https://fake.example/down")).await;
        assert_eq!((c.status, c.error.as_str()), (0, "cannot connect to fake.example"));
        let calls = testing::calls();
        assert_eq!(calls.len(), 3);
        assert_eq!(calls[0].host, "fake.example");
        assert_eq!(calls[0].param("x").as_deref(), Some("1 2"));
    }

    // ---- ports of tests/charts/data/netfix_tests.cpp: the real client against a local server (127.0.0.1 only) ----

    /// "cut": 200 with a Content-Length longer than the body, then closes; "hang": never answers; "429:<ra>": 429 with
    /// that Retry-After. Counts the requests that reached it.
    struct LocalServer {
        port: u16,
        hits: Arc<std::sync::atomic::AtomicUsize>,
    }
    impl LocalServer {
        async fn start(mode: &str, on: &str) -> LocalServer {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let l = tokio::net::TcpListener::bind((on, 0)).await.unwrap();
            let port = l.local_addr().unwrap().port();
            let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let (mode, h) = (mode.to_string(), hits.clone());
            tokio::spawn(async move {
                let mut held = vec![];
                loop {
                    let Ok((mut s, _)) = l.accept().await else { return };
                    let mut buf = [0u8; 4096];
                    let _ = s.read(&mut buf).await;
                    h.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    if mode == "hang" {
                        held.push(s);
                        continue;
                    }
                    let answer = if mode == "cut" {
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 1000\r\n\r\n{\"cut\":".to_string()
                    } else {
                        format!("HTTP/1.1 429 Too Many Requests\r\nRetry-After: {}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n", mode.trim_start_matches("429:"))
                    };
                    let _ = s.write_all(answer.as_bytes()).await;
                    let _ = s.flush().await;
                    drop(s);
                }
            });
            LocalServer { port, hits }
        }
        fn url(&self, host: &str, path: &str) -> String {
            format!("http://{host}:{}{path}", self.port)
        }
        fn hits(&self) -> usize {
            self.hits.load(std::sync::atomic::Ordering::SeqCst)
        }
    }
    fn once(url: &str) -> Request {
        Request::get(url).timeout_ms(3000).stale_on_error(false)
    }

    #[test]
    fn retry_after_seconds_and_http_date_are_read_capped_garbage_ignored() {
        let now = DateTime::parse_from_rfc3339("2026-11-19T07:28:00Z").unwrap().with_timezone(&Utc);
        assert_eq!(retry_after_seconds("120", now), Some(120));
        assert_eq!(retry_after_seconds(" 5 ", now), Some(5));
        assert_eq!(retry_after_seconds("0", now), Some(0));
        assert_eq!(retry_after_seconds("999999", now), Some(RETRY_AFTER_CAP_SEC));
        assert_eq!(retry_after_seconds("99999999999999999999", now), Some(RETRY_AFTER_CAP_SEC));
        assert_eq!(retry_after_seconds("Thu, 19 Nov 2026 07:29:30 GMT", now), Some(90));
        assert_eq!(retry_after_seconds("Thu, 19 Nov 2026 07:00:00 GMT", now), Some(0)); // already past
        assert_eq!(retry_after_seconds("", now), None);
        assert_eq!(retry_after_seconds("-3", now), None);
        assert_eq!(retry_after_seconds("soon", now), None);
    }

    #[tokio::test]
    async fn retry_after_a_short_wait_holds_the_hosts_next_request_until_it_has_passed() {
        let _x = testing::exclusive();
        let srv = LocalServer::start("429:1", "127.0.0.1").await;
        let a = fetch(once(&srv.url("127.0.0.1", "/a"))).await;
        assert_eq!((a.status, a.retry_after_sec), (429, Some(1)));
        let t = Instant::now();
        let _b = fetch(once(&srv.url("127.0.0.1", "/b"))).await;
        assert_eq!(srv.hits(), 2); // it was sent, once the wait was over
        assert!(t.elapsed() >= Duration::from_millis(800)); // not before
    }

    #[tokio::test]
    async fn retry_after_a_long_wait_answers_the_hosts_next_requests_429_at_once_without_sending_them() {
        let _x = testing::exclusive();
        // "localhost", not 127.0.0.1: the hold is per host name and would otherwise last into the other tests
        let srv = LocalServer::start("429:30", "127.0.0.1").await;
        let a = fetch(once(&srv.url("localhost", "/a"))).await;
        assert_eq!(a.retry_after_sec, Some(30), "{}", a.error);
        let t = Instant::now();
        let b = fetch(once(&srv.url("localhost", "/b"))).await;
        assert_eq!(b.status, 429);
        assert!(matches!(b.retry_after_sec, Some(29..=30)));
        assert!(!b.ok());
        assert_eq!(srv.hits(), 1);
        assert!(t.elapsed() < Duration::from_millis(500));
    }

    // audit W3: a 200 whose body is cut off is a failure and isn't cached
    #[tokio::test]
    async fn a_200_whose_body_is_cut_off_is_a_failure_and_isnt_cached() {
        let _x = testing::exclusive();
        let srv = LocalServer::start("cut", "127.0.0.1").await;
        let r = Request::get(srv.url("127.0.0.1", "/cut")).ttl(3600).timeout_ms(3000);
        let got = fetch(r.clone()).await;
        assert!(!got.ok());
        assert!(cached(&r).is_none());
    }

    // audit W12: requests queued to a host that never answers fail after one timeout, not one each (the preflight of
    // the requests behind the first one sees the host marked down)
    #[tokio::test]
    async fn requests_queued_to_a_host_that_never_answers_fail_after_one_timeout_with_a_preflight() {
        let _x = testing::exclusive();
        let srv = LocalServer::start("hang", "127.0.0.1").await;
        let down = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let t = Instant::now();
        let reqs = (0..3).map(|i| {
            let d = down.clone();
            let r = Request::get(srv.url("127.0.0.1", &format!("/q{i}"))).timeout_ms(1000).stale_on_error(false).preflight({
                let d = d.clone();
                move || d.load(std::sync::atomic::Ordering::SeqCst).then(|| "host marked down".to_string())
            });
            async move {
                let rep = fetch(r).await;
                if rep.status == 0 && !rep.error.is_empty() {
                    d.store(true, std::sync::atomic::Ordering::SeqCst);
                }
                (rep, t.elapsed())
            }
        });
        let done = futures::future::join_all(reqs).await;
        assert!(done.iter().all(|(r, _)| !r.ok()));
        // (the first may wait for the pace of an earlier test's request to 127.0.0.1: measured from its answer)
        let (first, last) = (done.iter().map(|d| d.1).min().unwrap(), done.iter().map(|d| d.1).max().unwrap());
        assert!(last - first < Duration::from_millis(500), "{:?}", done.iter().map(|d| d.1).collect::<Vec<_>>());
        assert!(first < Duration::from_millis(2300));
        assert_eq!(done.iter().filter(|(r, _)| r.error == "host marked down").count(), 2);
    }

    // A leading request dropped before its answer must not leave its key behind (later identical requests would wait
    // forever).
    #[tokio::test]
    async fn dropped_leader_frees_its_key() {
        let key = "GET test://dropped".to_string();
        assert!(join_inflight(&key).is_none()); // this call leads
        {
            let _lead = Lead(Some(key.clone()));
        } // the leader's future dropped here
        assert!(!inflight().lock().contains_key(&key));
        let rx = {
            assert!(join_inflight(&key).is_none());
            let l = Lead(Some(key.clone()));
            let rx = join_inflight(&key).expect("a follower");
            drop(l);
            rx
        };
        assert!(rx.await.is_err(), "the follower learns the leader is gone and asks again");
    }
}
