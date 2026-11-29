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
    pub timeout_ms: u64,
    /// Default: method + url (+ body hash).
    pub cache_key: String,
    /// Not written to the disk cache (polls refreshing what is already shown).
    pub no_store: bool,
    /// Reads a 2xx body; Some(text) makes it a refusal (a server saying no with a 200, e.g. a daily quota): not cached,
    /// counted as failing, stale copy served, host held REFUSED_HOLD_SEC.
    pub refused_if: Option<RefusedIf>,
    /// Asked once the request's turn has come (after the host's queue and pacing), right before it is sent;
    /// Some(text) fails it with that text, nothing sent (the Qt Request::preflight: requests queued behind one that
    /// found the host down fail at once instead of each waiting for its own timeout).
    pub preflight: Option<Preflight>,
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
            preflight: None,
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
    pub fn preflight(mut self, f: impl Fn() -> Option<String> + Send + Sync + 'static) -> Self {
        self.preflight = Some(Arc::new(f));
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
    // delay-seconds is 1*DIGIT: a sign is refused, a number too large for i64 is capped like any long wait
    if v.bytes().all(|b| b.is_ascii_digit()) {
        return Some(v.parse::<i64>().unwrap_or(i64::MAX).min(RETRY_AFTER_CAP_SEC));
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
    #[cfg(any(test, feature = "test-net"))]
    if let Some(rep) = testing::intercept(&r, &host).await {
        return rep;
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
        // its turn has come: a preflight failing here sends nothing and leaves the pace to the next request
        if let Some(why) = r.preflight.as_ref().and_then(|f| f()) {
            return Reply::fail(0, why);
        }
        let now = Instant::now();
        if *next > now {
            tokio::time::sleep(*next - now).await;
            if let Some(why) = r.preflight.as_ref().and_then(|f| f()) {
                return Reply::fail(0, why);
            }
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
