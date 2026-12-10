//! The async plumbing shared by the providers and feeds (port of src/charts/data/Fetch.{h,cpp}: the JS promises,
//! errors, `cached` and `tryChain`). Requests go through dw_core::net::fetch (per-host pacing, disk cache, health).
use crate::core::series;
use crate::core::types::*;
use futures::future::{BoxFuture, FutureExt, Shared};
use parking_lot::Mutex;
use serde_json::Value;
use std::any::Any;
use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// A JS Error as the providers throw it: message (the text shown to the user), status (HTTP status the local API
/// answers with, or the upstream's; 0 = none), upstream (the server answers 502), detail (for logs only).
#[derive(Clone, Debug, Default)]
pub struct DataError {
    pub message: String,
    pub status: u16,
    pub upstream: bool,
    pub detail: String,
}
impl DataError {
    pub fn new(m: impl Into<String>) -> Self {
        DataError { message: m.into(), ..Default::default() }
    }
    pub fn status(m: impl Into<String>, status: u16) -> Self {
        DataError { message: m.into(), status, ..Default::default() }
    }
    pub fn upstream(m: impl Into<String>, status: u16) -> Self {
        DataError { message: m.into(), status, upstream: true, ..Default::default() }
    }
    pub fn bad_input(m: impl Into<String>) -> Self {
        Self::status(m, 400)
    }
    /// The status the local API answers with.
    pub fn http_status(&self) -> u16 {
        if self.upstream {
            502
        } else if self.status >= 400 {
            self.status
        } else {
            500
        }
    }
}
impl std::fmt::Display for DataError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for DataError {}
pub type DResult<T> = Result<T, DataError>;

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// JS TIMEOUT_MS: env QT_TIMEOUT_MS or 10000
pub fn timeout_ms() -> u64 {
    std::env::var("QT_TIMEOUT_MS").ok().and_then(|v| v.parse::<u64>().ok()).filter(|v| *v > 0).unwrap_or(10000)
}

// A host that timed out or couldn't be reached is skipped for a minute, so a firewall that silently drops one
// provider costs one timeout, not one per chart, before the fallback runs.
fn host_down() -> &'static Mutex<HashMap<String, (i64, u16)>> {
    static H: OnceLock<Mutex<HashMap<String, (i64, u16)>>> = OnceLock::new();
    H.get_or_init(Default::default)
}
fn down_text(host: &str) -> String {
    let st = host_down().lock().get(host).map(|x| x.1).unwrap_or(0);
    if st == 429 || st == 418 {
        format!("{host} asked us to slow down (HTTP {st}); trying again later")
    } else {
        format!("{host} isn't reachable from here (trying again in a minute)")
    }
}
/// The preflight's answer for a request queued behind the one that found its host down.
const SKIPPED_DOWN: &str = "charts: host marked down";
/// Forgets the hosts marked down (tests, and providers::reset).
pub fn clear_hosts_down() {
    host_down().lock().clear();
}
pub fn is_host_down(host: &str) -> bool {
    host_down().lock().get(host).map(|x| x.0 > now_ms()).unwrap_or(false)
}
/// The one-minute "host down" mark after a status-0 failure, after HTTP 429 / 418 for the server's Retry-After (else
/// 1 / 5 minutes); cleared after any other answer.
pub fn note_host_result(host: &str, rep: &dw_core::net::Reply) {
    if rep.error.starts_with("source ") || rep.error.contains("is not used") {
        return;
    }
    let mut m = host_down().lock();
    if rep.status == 0 && !rep.error.is_empty() {
        m.insert(host.into(), (now_ms() + 60000, 0));
    } else if rep.status == 429 || rep.status == 418 {
        let fallback = if rep.status == 418 { 300000 } else { 60000 };
        let until = now_ms() + rep.retry_after_sec.filter(|s| *s > 0).map(|s| s * 1000).unwrap_or(fallback);
        m.insert(host.into(), (until, rep.status));
    } else {
        m.remove(host);
    }
}
pub fn host_of(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .map(|u| match u.port() {
            Some(p) => format!("{}:{p}", u.host_str().unwrap_or("")),
            None => u.host_str().unwrap_or("").to_string(),
        })
        .unwrap_or_default()
}
fn why_of(e: &str) -> String {
    let l = e.to_lowercase();
    if l.contains("timeout") || l.contains("timed out") {
        "timed out".into()
    } else if l.contains("cannot connect") || l.contains("refused") {
        "ECONNREFUSED".into()
    } else if l.contains("dns") || l.contains("not found") {
        "ENOTFOUND".into()
    } else {
        e.into()
    }
}

#[derive(Clone, Copy, Default)]
pub struct GetOpts {
    /// > 0: the disk cache serves an answer younger than this
    pub ttl_sec: u64,
    /// JS has no stale fallback: off by default so errors reach the chains
    pub stale_on_error: bool,
}

/// Raw request through the shared client (the JS fetch), with the module's timeout.
pub async fn send(r: dw_core::net::Request) -> dw_core::net::Reply {
    dw_core::net::fetch(r).await
}

/// The JS getJson: an upstream error for a host that can't be reached (skipped for a minute) or answers an HTTP error
/// ("<host> returned HTTP 451"); otherwise the parsed JSON.
pub async fn get_json(url: &str, headers: &[(&str, &str)], o: GetOpts) -> DResult<Value> {
    let host = host_of(url);
    if is_host_down(&host) {
        return Err(DataError::upstream(down_text(&host), 0));
    }
    // requests queued to the host behind one that found it down fail at once (audit W12), not one timeout each
    let h2 = host.clone();
    let mut r = dw_core::net::Request::get(url)
        .ttl(o.ttl_sec)
        .stale_on_error(o.stale_on_error)
        .timeout_ms(timeout_ms())
        .preflight(move || is_host_down(&h2).then(|| SKIPPED_DOWN.to_string()));
    let mut hs: Vec<(String, String)> = vec![("Accept".into(), "application/json, text/plain, */*".into()), ("Accept-Language".into(), "en-US,en;q=0.9".into())];
    for (k, v) in headers {
        if let Some(x) = hs.iter_mut().find(|x| x.0.eq_ignore_ascii_case(k)) {
            x.1 = v.to_string();
        } else {
            hs.push((k.to_string(), v.to_string()));
        }
    }
    r.headers = hs;
    let rep = send(r.clone()).await;
    if rep.error == SKIPPED_DOWN {
        return Err(DataError::upstream(down_text(&host), 0));
    }
    note_host_result(&host, &rep);
    if rep.status == 0 && !rep.error.is_empty() {
        if rep.error.starts_with("source ") || rep.error.contains("is not used") {
            return Err(DataError::upstream(format!("{host}: {}", rep.error), 0));
        }
        if rep.error.contains("asked to wait") {
            return Err(DataError::upstream(down_text(&host), 429));
        }
        return Err(DataError::upstream(format!("{host} couldn't be reached ({})", why_of(&rep.error)), 0));
    }
    if !(200..300).contains(&rep.status) {
        return Err(DataError::upstream(format!("{host} returned HTTP {}", rep.status), rep.status));
    }
    let body = rep.body.clone();
    let parsed = if body.len() < 256 * 1024 {
        serde_json::from_slice::<Value>(&body).map_err(|e| e.to_string())
    } else {
        tokio::task::spawn_blocking(move || serde_json::from_slice::<Value>(&body).map_err(|e| e.to_string())).await.unwrap_or_else(|e| Err(e.to_string()))
    };
    match parsed {
        Ok(v) => Ok(v),
        Err(e) => {
            // A 200 that isn't JSON must not stay in the disk cache for its TTL.
            if o.ttl_sec > 0 || o.stale_on_error {
                dw_core::net::invalidate(&r);
            }
            Err(DataError::new(format!("{host} sent an answer that isn't JSON ({e})")))
        }
    }
}

// ---------- cache ----------
type AnyVal = Arc<dyn Any + Send + Sync>;
type SharedFut = Shared<BoxFuture<'static, DResult<AnyVal>>>;
struct Entry {
    fut: SharedFut,
    seq: u64,
    /// When the answer came (ms), set by the request's own task; 0 while in flight. The TTL counts from it, and only
    /// from it: a hit never extends it, and a request every caller gave up on still settles.
    done: Arc<AtomicI64>,
}
impl Entry {
    fn settled(&self) -> bool {
        self.done.load(Ordering::Acquire) != 0
    }
}
type Cache = (HashMap<String, Entry>, Vec<String>, u64);
fn cache() -> &'static Mutex<Cache> {
    static C: OnceLock<Mutex<Cache>> = OnceLock::new();
    C.get_or_init(Default::default)
}
const CACHE_MAX: usize = 400;

/// Takes a failed request out of the cache (errors are not kept), if the entry is still that request.
fn forget(c: &mut Cache, key: &str, seq: u64) {
    if c.0.get(key).is_some_and(|e| e.seq == seq) {
        c.0.remove(key);
        c.1.retain(|x| x != key);
    }
}

/// The JS `cached(key, ttlMs, fn)`: in-memory, with in-flight de-duplication (ten charts asking for the same thing
/// make one request), bounded to 400 entries (oldest settled ones go first). Errors are not kept.
pub async fn cached<T, F>(key: &str, ttl_ms: i64, f: F) -> DResult<T>
where
    T: Clone + Send + Sync + 'static,
    F: std::future::Future<Output = DResult<T>> + Send + 'static,
{
    let fut = {
        let mut c = cache().lock();
        let now = now_ms();
        let reuse = c.0.get(key).and_then(|e| {
            let done = e.done.load(Ordering::Acquire);
            if done == 0 || now - done < ttl_ms {
                Some(e.fut.clone())
            } else {
                None
            }
        });
        match reuse {
            Some(x) => x,
            None => {
                if c.0.len() >= CACHE_MAX {
                    let order = c.1.clone();
                    for k in order {
                        if c.0.len() < (CACHE_MAX as f64 * 0.9) as usize {
                            break;
                        }
                        if c.0.get(&k).map(|e| e.settled()).unwrap_or(true) {
                            c.0.remove(&k);
                            c.1.retain(|x| x != &k);
                        }
                    }
                }
                c.2 += 1;
                let seq = c.2;
                let done = Arc::new(AtomicI64::new(0));
                // Run on its own task: if every caller goes away (a page closed, an AI tool's time limit), a future
                // nobody polls would keep its ticket in the host's net queue, take the host's place on the wire when
                // its turn came and never give it back (Nasdaq, one at a time, then stuck until restart). The task also
                // settles the entry itself, so an answer nobody waited for still starts its TTL (or is dropped if it failed).
                let (k, d) = (key.to_string(), done.clone());
                let task = tokio::spawn(async move {
                    let r = f.await.map(|v| Arc::new(v) as AnyVal);
                    let mut c = cache().lock();
                    if r.is_ok() {
                        d.store(now_ms().max(1), Ordering::Release);
                    } else {
                        forget(&mut c, &k, seq);
                    }
                    r
                });
                let k = key.to_string();
                let fut: SharedFut = async move {
                    task.await.unwrap_or_else(|e| {
                        forget(&mut cache().lock(), &k, seq);
                        Err(DataError::new(format!("request task failed: {e}")))
                    })
                }
                .boxed()
                .shared();
                if !c.0.contains_key(key) {
                    c.1.push(key.to_string());
                }
                c.0.insert(key.to_string(), Entry { fut: fut.clone(), seq, done });
                fut
            }
        }
    };
    let r = fut.await;
    r.map(|v| v.downcast_ref::<T>().cloned().expect("cached type"))
}
pub fn clear_cache() {
    let mut c = cache().lock();
    c.0.clear();
    c.1.clear();
}

// ---------- chains ----------
pub type Step = (String, BoxFuture<'static, DResult<Bars>>);
#[derive(Clone, Debug, Default)]
pub struct ChainResult {
    pub candles: Bars,
    pub provider: String,
    /// "Provider: why" for every provider tried before
    pub fallbacks: Vec<String>,
}
/// Lazily built chain step (only run when the ones before failed).
pub struct ChainStep {
    pub provider: String,
    pub run: Box<dyn FnOnce() -> BoxFuture<'static, DResult<Bars>> + Send>,
}
pub fn step<F, Fut>(name: &str, f: F) -> ChainStep
where
    F: FnOnce() -> Fut + Send + 'static,
    Fut: std::future::Future<Output = DResult<Bars>> + Send + 'static,
{
    ChainStep { provider: name.into(), run: Box::new(move || f().boxed()) }
}
/// The JS tryChain: providers in order until one gives bars; "<provider>: no data" for an empty answer; when all fail,
/// Error 502 "No source could load this chart. A: why | B: why".
pub async fn try_chain(chain: Vec<ChainStep>) -> DResult<ChainResult> {
    let mut errors = vec![];
    for s in chain {
        match (s.run)().await {
            Ok(b) if !b.is_empty() => return Ok(ChainResult { candles: b, provider: s.provider, fallbacks: errors }),
            Ok(_) => errors.push(format!("{}: no data", s.provider)),
            Err(e) => errors.push(format!("{}: {}", s.provider, e.message)),
        }
    }
    Err(DataError::status(format!("No source could load this chart. {}", errors.join(" | ")), 502))
}

// ---------- timeframe and JS helpers ----------
pub fn tf_seconds(tf: &str) -> f64 {
    series::parse_tf(tf).map(|t| t.seconds).unwrap_or(NAN)
}
pub fn intraday(tf: &str) -> bool {
    series::is_intraday(tf).unwrap_or(false)
}
pub fn resample_to(bars: &[Bar], tf: &str) -> Bars {
    series::resample(bars, tf).unwrap_or_default()
}
pub fn native_base_of(tf: &str, natives: &[&str]) -> Option<String> {
    series::native_base(tf, natives).ok().flatten()
}
/// JS slice(-limit)
pub fn slice_last(b: &[Bar], limit: usize) -> Bars {
    if limit == 0 || limit >= b.len() {
        b.to_vec()
    } else {
        b[b.len() - limit..].to_vec()
    }
}
/// providers.js dedupe: ascending, last bar of a time wins
pub fn dedupe(bars: &[Bar]) -> Bars {
    let mut out: Bars = Vec::with_capacity(bars.len());
    for b in bars {
        if let Some(l) = out.last_mut() {
            if b.time <= l.time {
                if b.time == l.time {
                    *l = *b;
                }
                continue;
            }
        }
        out.push(*b);
    }
    out
}
pub fn iso_ms(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms).map(|d| d.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()).unwrap_or_default()
}
pub fn iso_now() -> String {
    iso_ms(now_ms())
}
pub fn iso_date(ms: i64) -> String {
    iso_ms(ms).chars().take(10).collect()
}
/// Date.parse of an ISO 8601 time (any fraction digits); NaN if bad
pub fn parse_iso_ms(s: &str) -> f64 {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    let re = RE.get_or_init(|| regex::Regex::new(r"^(\d{4})-(\d{2})-(\d{2})(?:[T ](\d{2}):(\d{2})(?::(\d{2})(?:\.(\d+))?)?)?(Z|[+-]\d{2}:?\d{2})?$").unwrap());
    let Some(m) = re.captures(s.trim()) else { return NAN };
    let g = |i: usize| m.get(i).map(|x| x.as_str().parse::<u32>().unwrap_or(0)).unwrap_or(0);
    let Some(d) = chrono::NaiveDate::from_ymd_opt(g(1) as i32, g(2), g(3)) else { return NAN };
    let Some(t) = chrono::NaiveTime::from_hms_opt(g(4), g(5), g(6)) else { return NAN };
    let mut ms = d.and_time(t).and_utc().timestamp_millis();
    if let Some(f) = m.get(7) {
        let f3: String = format!("{}00", f.as_str()).chars().take(3).collect();
        ms += f3.parse::<i64>().unwrap_or(0);
    }
    if let Some(z) = m.get(8) {
        let z = z.as_str();
        if z != "Z" {
            let digits: String = z.chars().filter(|c| *c != ':').collect();
            let off = digits[1..3].parse::<i64>().unwrap_or(0) * 60 + digits[3..5].parse::<i64>().unwrap_or(0);
            ms -= if z.starts_with('-') { -1 } else { 1 } * off * 60000;
        }
    }
    ms as f64
}
/// JS encodeURIComponent
pub fn encode_uri_component(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        let c = b as char;
        if c.is_ascii_alphanumeric() || "-_.!~*'()".contains(c) {
            out.push(c);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}
/// URLSearchParams.toString()
pub fn form_encode(q: &[(&str, String)]) -> String {
    let enc = |x: &str| {
        let mut out = String::new();
        for b in x.bytes() {
            let c = b as char;
            if c.is_ascii_alphanumeric() || "*-._".contains(c) {
                out.push(c);
            } else if c == ' ' {
                out.push('+');
            } else {
                out.push_str(&format!("%{b:02X}"));
            }
        }
        out
    };
    q.iter().map(|(k, v)| format!("{}={}", enc(k), enc(v))).collect::<Vec<_>>().join("&")
}

// ---------- JS values on JSON ----------
/// JS unary plus on a JSON value.
pub fn plus(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(NAN),
        Value::Null => 0.0,
        Value::Bool(b) => *b as i32 as f64,
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                0.0
            } else {
                t.parse::<f64>().unwrap_or(NAN)
            }
        }
        _ => NAN,
    }
}
pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Object(_) | Value::Array(_) => true,
        Value::String(s) => !s.is_empty(),
        Value::Number(n) => n.as_f64().map(|d| d != 0.0 && !d.is_nan()).unwrap_or(false),
        Value::Bool(b) => *b,
        Value::Null => false,
    }
}
pub fn js_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => series::num_str(n.as_f64().unwrap_or(NAN)),
        _ => String::new(),
    }
}
/// `a || b || def`: the first truthy value as text.
pub fn or_str(vs: &[&Value], def: &str) -> String {
    vs.iter().find(|v| truthy(v)).map(|v| js_str(v)).unwrap_or_else(|| def.into())
}
pub fn candles_json(bars: &[Bar]) -> Value {
    Value::Array(
        bars.iter()
            .map(|b| serde_json::json!({ "time": b.time, "open": jnum(b.open), "high": jnum(b.high), "low": jnum(b.low), "close": jnum(b.close), "volume": jnum(b.volume) }))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// The TTL counts from the answer: callers coming back faster than the TTL do not keep an old answer alive.
    #[tokio::test]
    async fn hits_do_not_extend_the_ttl() {
        static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let key = "test:ttl";
        let get = || cached(key, 120, async { Ok::<usize, DataError>(CALLS.fetch_add(1, Ordering::SeqCst)) });
        assert_eq!(get().await.unwrap(), 0);
        for _ in 0..4 {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            get().await.unwrap();
        }
        // 200 ms after the first answer, with a hit every 50 ms: the 120 ms TTL ran out, a new request was made
        assert!(CALLS.load(Ordering::SeqCst) >= 2);
    }

    /// A request nobody waits for any more settles anyway: its TTL starts when it answers, not never.
    #[tokio::test]
    async fn an_abandoned_answer_expires() {
        static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let key = "test:abandoned-ttl";
        let slow = async {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            Ok::<usize, DataError>(CALLS.fetch_add(1, Ordering::SeqCst))
        };
        let _ = tokio::time::timeout(std::time::Duration::from_millis(5), cached(key, 100, slow)).await;
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        let v = cached(key, 100, async { Ok::<usize, DataError>(CALLS.fetch_add(1, Ordering::SeqCst)) }).await.unwrap();
        assert_eq!(v, 1, "the abandoned answer is older than its TTL: asked again");
    }

    /// A failed request is not kept, even when nobody waited for it.
    #[tokio::test]
    async fn an_abandoned_error_is_not_kept() {
        let key = "test:abandoned-err";
        let failing = async {
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
            Err::<i32, DataError>(DataError::new("down"))
        };
        let _ = tokio::time::timeout(std::time::Duration::from_millis(5), cached(key, 60_000, failing)).await;
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        assert_eq!(cached(key, 60_000, async { Ok::<i32, DataError>(3) }).await.unwrap(), 3);
    }

    /// A request whose every caller went away still runs to its end (its place in the host's net queue is given back),
    /// and the next caller of the same key gets its answer.
    #[tokio::test]
    async fn abandoned_request_still_finishes() {
        static DONE: AtomicBool = AtomicBool::new(false);
        let key = "test:abandoned";
        let slow = async {
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
            DONE.store(true, Ordering::SeqCst);
            Ok::<i32, DataError>(7)
        };
        let gave_up = tokio::time::timeout(std::time::Duration::from_millis(20), cached(key, 60_000, slow)).await;
        assert!(gave_up.is_err(), "the caller gave up first");
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        assert!(DONE.load(Ordering::SeqCst), "the request ran to its end with nobody waiting");
        let again = cached(key, 60_000, async { Ok::<i32, DataError>(0) }).await.expect("answer");
        assert_eq!(again, 7, "the finished answer is served from the cache");
    }
}
