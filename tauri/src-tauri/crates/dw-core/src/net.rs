//! One HTTP client for the whole app: per-host pacing from [`crate::sources`], disk cache with TTL, stale fallback when
//! the network fails, health recorded per host. Identical GET/HEAD requests in flight share one network request.
//!
//! ```ignore
//! let rep = net::fetch(net::Request::get("https://publicreporting.cftc.gov/resource/6dca-aqww.json").ttl(3600)).await;
//! if rep.ok() { let v: serde_json::Value = rep.json()?; }
//! ```
//! Never call the network another way: pacing, the Sources tab's health and the switches depend on it.
use crate::sources::{self, Access};
use chrono::{DateTime, Utc};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::{oneshot, Semaphore};

pub const USER_AGENT: &str = "Deepwater/1.0 (desktop market terminal)";
/// A shorter Retry-After delays the host's queue, a longer one fails it fast (stale copies served).
pub const HOLD_MAX_SEC: i64 = 10;
pub const RETRY_AFTER_CAP_SEC: i64 = 3600;
/// A 429 / 503 without Retry-After leaves the host alone this long, doubled at each one in a row up to BACKOFF_MAX_SEC.
pub const BACKOFF_FIRST_SEC: i64 = 60;
pub const BACKOFF_MAX_SEC: i64 = 900;
/// A refusal read in a 200's body (Request::refused_if) holds the host this long.
pub const REFUSED_HOLD_SEC: i64 = 3600;

pub type RefusedIf = Arc<dyn Fn(&[u8]) -> Option<String> + Send + Sync>;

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
    pub timeout_ms: u64,
    /// Default: method + url (+ body hash).
    pub cache_key: String,
    /// Not written to the disk cache (polls refreshing what is already shown).
    pub no_store: bool,
    /// Reads a 2xx body; Some(text) makes it a refusal (a server saying no with a 200, e.g. a daily quota): not cached,
    /// counted as failing, stale copy served, host held REFUSED_HOLD_SEC.
    pub refused_if: Option<RefusedIf>,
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
    fn key(&self) -> String {
        if !self.cache_key.is_empty() {
            return self.cache_key.clone();
        }
        let mut k = format!("{} {}", self.method, self.url);
        if !self.body.is_empty() {
            k.push(' ');
            k.push_str(&hex::encode(Sha256::digest(&self.body)));
        }
        k
    }
    fn inflight_key(&self) -> String {
        let mut k = self.key();
        for (a, b) in &self.headers {
            k.push_str(&format!("\n{a}:{b}"));
        }
        k
    }
    fn host(&self) -> String {
        url::Url::parse(&self.url).ok().and_then(|u| u.host_str().map(|h| h.to_lowercase())).unwrap_or_default()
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

// --------------------------------------------------------------------------------------------- client and hosts
pub fn client() -> &'static reqwest::Client {
    static C: OnceLock<reqwest::Client> = OnceLock::new();
    C.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .cookie_store(true)
            .connect_timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::custom(|a| {
                // a redirect to another host is checked like a request
                let host = a.url().host_str().unwrap_or("").to_lowercase();
                if a.previous().len() > 8 {
                    return a.error("too many redirects");
                }
                if sources::for_host(&host).map(|s| s.access == Access::Forbidden).unwrap_or(false) || sources::is_host_disabled(&host) {
                    return a.stop();
                }
                a.follow()
            }))
            .build()
            .expect("http client")
    })
}

struct Host {
    sem: Arc<Semaphore>,
    next: tokio::sync::Mutex<Instant>,
    hold_until: Mutex<Option<Instant>>,
    backoff_sec: Mutex<i64>,
}

fn host_state(host: &str) -> Arc<Host> {
    static H: OnceLock<Mutex<HashMap<String, Arc<Host>>>> = OnceLock::new();
    let m = H.get_or_init(Default::default);
    m.lock()
        .entry(host.to_string())
        .or_insert_with(|| {
            Arc::new(Host {
                sem: Arc::new(Semaphore::new(sources::parallel_for_host(host))),
                next: tokio::sync::Mutex::new(Instant::now()),
                hold_until: Mutex::new(None),
                backoff_sec: Mutex::new(0),
            })
        })
        .clone()
}

fn warn_undeclared(host: &str) {
    static W: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    if W.get_or_init(Default::default).lock().insert(host.to_string()) {
        log::warn!("[net] undeclared host {host}");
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

fn cache_paths(key: &str) -> (PathBuf, PathBuf) {
    let h = hex::encode(Sha256::digest(key.as_bytes()));
    let dir = crate::paths::cache("http").join(&h[..2]);
    (dir.join(format!("{h}.json")), dir.join(format!("{h}.body")))
}

/// Cached answer (any age) or None; does not touch the network.
pub fn cached(r: &Request) -> Option<Reply> {
    let (m, b) = cache_paths(&r.key());
    let meta: Meta = serde_json::from_slice(&std::fs::read(m).ok()?).ok()?;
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

fn store_cache(r: &Request, rep: &Reply) {
    let (m, b) = cache_paths(&r.key());
    let meta = Meta { status: rep.status, fetched: rep.fetched.unwrap_or_else(Utc::now), url: r.url.clone(), content_type: rep.content_type.clone() };
    if crate::paths::write_atomic(&b, &rep.body).is_ok() {
        let _ = crate::paths::write_atomic(&m, &serde_json::to_vec(&meta).unwrap_or_default());
    }
}

/// The Retry-After header (delay-seconds or an HTTP-date) in seconds from now, capped; None when absent or unreadable.
pub fn retry_after_seconds(value: &str, now: DateTime<Utc>) -> Option<i64> {
    let v = value.trim();
    if v.is_empty() {
        return None;
    }
    if let Ok(n) = v.parse::<i64>() {
        return Some(n.clamp(0, RETRY_AFTER_CAP_SEC));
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

/// The request through the cache, the host's pacing and the switches.
pub async fn fetch(r: Request) -> Reply {
    let host = r.host();
    if host.is_empty() {
        return Reply::fail(0, "bad URL");
    }
    match sources::for_host(&host) {
        None => warn_undeclared(&host),
        Some(s) if s.access == Access::Forbidden => return Reply::fail(0, format!("{} is not used (forbidden by its terms)", s.publisher)),
        _ => {}
    }
    if sources::is_host_disabled(&host) {
        return Reply::fail(0, "source switched off in Sources");
    }
    if r.ttl_sec > 0 {
        if let Some(c) = cached(&r) {
            let fresh = c.fetched.map(|f| (Utc::now() - f).num_seconds() < r.ttl_sec as i64).unwrap_or(false);
            if fresh && c.status < 300 && r.refused_if.as_ref().map(|f| f(&c.body).is_none()).unwrap_or(true) {
                return c;
            }
        }
    }
    let shareable = r.method == "GET" || r.method == "HEAD";
    let ik = r.inflight_key();
    if shareable {
        if let Some(rx) = join_inflight(&ik) {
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
    let rep = network(&r, &host).await;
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

fn stale_or(r: &Request, mut fail: Reply) -> Reply {
    if r.stale_on_error {
        if let Some(mut c) = cached(r) {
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

async fn network(r: &Request, host: &str) -> Reply {
    let hs = host_state(host);
    // a host asking us to wait: short waits delay the queue, long ones fail fast with the stale copy
    let held: Option<Instant> = { *hs.hold_until.lock() };
    if let Some(until) = held {
        let now = Instant::now();
        if until > now {
            let left = (until - now).as_secs() as i64;
            if left > HOLD_MAX_SEC {
                let mut f = Reply::fail(429, format!("{host} asked to wait {left} s"));
                f.retry_after_sec = Some(left);
                return stale_or(r, f);
            }
            tokio::time::sleep(until - now).await;
        }
    }
    let _permit = hs.sem.clone().acquire_owned().await;
    {
        let pace = Duration::from_millis(sources::pace_for_host(host).unwrap_or(1000));
        let mut next = hs.next.lock().await;
        let now = Instant::now();
        if *next > now {
            tokio::time::sleep(*next - now).await;
        }
        *next = Instant::now() + pace;
    }
    let method = reqwest::Method::from_bytes(r.method.as_bytes()).unwrap_or(reqwest::Method::GET);
    let mut rb = client().request(method, &r.url).timeout(Duration::from_millis(r.timeout_ms));
    for (k, v) in &r.headers {
        rb = rb.header(k, v);
    }
    if !r.body.is_empty() {
        rb = rb.body(r.body.clone());
    }
    let resp = match rb.send().await {
        Ok(x) => x,
        Err(e) => {
            let msg = if e.is_timeout() { "timeout".to_string() } else if e.is_connect() { format!("cannot connect to {host}") } else { e.to_string() };
            sources::record_result(host, false, &msg);
            return stale_or(r, Reply::fail(0, msg));
        }
    };
    let status = resp.status().as_u16();
    let final_url = resp.url().to_string();
    let content_type = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let retry_after = resp.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| retry_after_seconds(v, Utc::now()));
    let body = match resp.bytes().await {
        Ok(b) => b.to_vec(),
        Err(e) => {
            sources::record_result(host, false, &e.to_string());
            return stale_or(r, Reply::fail(status, e.to_string()));
        }
    };
    if status == 429 || status == 503 {
        let wait = match retry_after {
            Some(s) => s,
            None => {
                let mut b = hs.backoff_sec.lock();
                *b = if *b == 0 { BACKOFF_FIRST_SEC } else { (*b * 2).min(BACKOFF_MAX_SEC) };
                *b
            }
        };
        *hs.hold_until.lock() = Some(Instant::now() + Duration::from_secs(wait as u64));
        sources::record_result(host, false, &format!("HTTP {status}"));
        let mut f = Reply::fail(status, format!("HTTP {status}"));
        f.retry_after_sec = Some(wait);
        return stale_or(r, f);
    }
    *hs.backoff_sec.lock() = 0;
    if !(200..300).contains(&status) {
        // a 3xx stopped by the redirect policy (another host switched off) or an HTTP error
        sources::record_result(host, false, &format!("HTTP {status}"));
        return stale_or(r, Reply { status, error: format!("HTTP {status}"), final_url, content_type, ..Default::default() });
    }
    if let Some(why) = r.refused_if.as_ref().and_then(|f| f(&body)) {
        *hs.hold_until.lock() = Some(Instant::now() + Duration::from_secs(REFUSED_HOLD_SEC as u64));
        sources::record_result(host, false, &why);
        return stale_or(r, Reply::fail(status, why));
    }
    sources::record_result(host, true, "");
    let rep = Reply {
        status,
        body: Arc::new(body),
        fetched: Some(Utc::now()),
        content_type,
        final_url,
        ..Default::default()
    };
    if !r.no_store {
        store_cache(r, &rep);
    }
    rep
}

#[cfg(test)]
mod tests {
    use super::*;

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
