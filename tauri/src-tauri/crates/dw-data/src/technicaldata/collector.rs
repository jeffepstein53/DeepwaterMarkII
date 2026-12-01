//! Fills technical-data.sqlite from Binance's public klines (port of src/technicaldata/Collector): for every pair and
//! each of its timeframes, the whole history from the pair's first day, every timeframe alike, then each new closed bar.
//!   - A first day moved earlier: the bars before the first stored one are fetched; moved later, a timeframe removed, a
//!     pair removed: the store deletes, and the pages still coming are dropped.
//!   - At launch (20 s after start) it catches up from the last stored bar; while the app runs it checks every minute.
//!   - Only closed bars are stored: never the bar still forming.
//!   - Pages of 1000 bars, forward from the last stored one, one request at a time, through dw_core::net (paced from the
//!     sources registry), no HTTP cache. api.binance.com first, its public mirror data-api.binance.vision when it
//!     doesn't answer.
//!   - Largest timeframe first, so the useful history comes in first; 1m last.
//!   - When a timeframe's history is in, its holes are listed and each is asked once more; what the exchange still
//!     lacks (its own outages) stays recorded as a known gap.
use super::spec::spec_from_json;
use super::store::{Store, StoreEvent};
use super::types::*;
use dw_core::i18n::trf;
use futures::future::BoxFuture;
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// The network: (status, body, error). Tests give a fake one.
pub type Fetch = Arc<dyn Fn(String) -> BoxFuture<'static, (u16, Vec<u8>, String)> + Send + Sync>;
pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

/// Through dw_core::net, no disk cache (thousands of pages, each read once). Up to 256 MB a body: the archive's
/// footprint zips (aggTrades) are 13-100 MB, over net's 64 MB default on a busy day.
pub fn net_fetch(timeout_ms: u64) -> Fetch {
    Arc::new(move |url: String| {
        Box::pin(async move {
            let r = dw_core::net::fetch(
                dw_core::net::Request::get(url).ttl(0).stale_on_error(false).no_store().timeout_ms(timeout_ms).max_body(256 << 20),
            )
            .await;
            let err = if r.ok() { String::new() } else { r.error.clone() };
            (r.status, r.body.to_vec(), err)
        })
    })
}
pub fn wall_clock() -> Clock {
    Arc::new(|| chrono::Utc::now().timestamp_millis())
}

const MAIN: &str = "https://api.binance.com";
const MIRROR: &str = "https://data-api.binance.vision";

fn num(v: &Value) -> f64 {
    match v {
        Value::String(s) => s.parse().unwrap_or(0.0),
        _ => v.as_f64().unwrap_or(0.0),
    }
}
/// Binance klines JSON → closed bars (close time before now_ms), whether the answer had a bar still forming, error
pub fn parse_klines(json: &[u8], now_ms: i64) -> (Vec<Kline>, bool, String) {
    let mut out = vec![];
    let mut forming = false;
    let d: Value = match serde_json::from_slice(json) {
        Ok(d) => d,
        Err(e) => return (out, false, e.to_string()),
    };
    let Some(a) = d.as_array() else {
        let msg = d.get("msg").and_then(|m| m.as_str()).unwrap_or("unexpected answer").to_string();
        return (out, false, msg);
    };
    for v in a {
        let Some(a) = v.as_array() else { continue };
        if a.len() < 11 {
            continue;
        }
        let close_ms = num(&a[6]) as i64;
        if close_ms >= now_ms {
            forming = true; // still forming
            continue;
        }
        out.push(Kline {
            t: num(&a[0]) as i64 / 1000,
            o: num(&a[1]),
            h: num(&a[2]),
            l: num(&a[3]),
            c: num(&a[4]),
            v: num(&a[5]),
            qv: num(&a[7]),
            n: num(&a[8]) as i64,
            tbv: num(&a[9]),
            tbqv: num(&a[10]),
        });
    }
    (out, forming, String::new())
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub market: String,
    pub tf: String,
    pub seconds: i32,
    pub state: SyncState,
    pub queued: bool,
    pub running: bool,
    /// the pair's collection, or everything's, is paused
    pub paused: bool,
    /// its collection was cancelled (paused, emptied) and not started again
    pub cancelled: bool,
    pub pages_done: i64,
    /// the last failure, cleared by the next success
    pub error: String,
    /// holes found / not asked again yet
    pub gaps: i32,
    pub gaps_open: i32,
}

#[derive(Clone, Debug, PartialEq)]
struct Job {
    market: String,
    tf: i32,
    gaps: bool,
}

#[derive(Default)]
struct State {
    markets: Vec<String>,
    tfs: Vec<Timeframe>,
    queue: VecDeque<Job>,
    running: bool,
    current: String,
    status: String,
    errors: HashMap<String, String>,
    pages: HashMap<String, i64>,
    gaps: HashMap<String, Vec<Gap>>,
}

pub struct Collector {
    store: &'static Store,
    st: Mutex<State>,
    fetch: Mutex<Fetch>,
    clock: Mutex<Clock>,
    page_size: Mutex<i32>,
    started: AtomicBool,
    kick: tokio::sync::Notify,
    gen: Mutex<u64>,
}

fn key(market: &str, tf: i32) -> String {
    format!("{market}|{tf}")
}

impl Collector {
    pub fn new(store: &'static Store) -> Arc<Collector> {
        let c = Arc::new(Collector {
            store,
            st: Mutex::new(State { tfs: timeframes().to_vec(), ..Default::default() }),
            fetch: Mutex::new(net_fetch(30_000)),
            clock: Mutex::new(wall_clock()),
            page_size: Mutex::new(1000),
            started: AtomicBool::new(false),
            kick: tokio::sync::Notify::new(),
            gen: Mutex::new(0),
        });
        c
    }
    pub fn set_markets(&self, m: Vec<String>) {
        self.st.lock().markets = m;
    }
    pub fn set_fetch(&self, f: Fetch) {
        *self.fetch.lock() = f;
    }
    pub fn set_clock(&self, c: Clock) {
        *self.clock.lock() = c;
    }
    pub fn set_page_size(&self, n: i32) {
        *self.page_size.lock() = n;
    }
    pub fn set_timeframes(&self, t: Vec<Timeframe>) {
        self.st.lock().tfs = t;
    }
    fn now(&self) -> i64 {
        (self.clock.lock())()
    }
    pub fn started(&self) -> bool {
        self.started.load(Ordering::SeqCst)
    }
    pub fn busy(&self) -> bool {
        let s = self.st.lock();
        s.running || !s.queue.is_empty()
    }
    pub fn status(&self) -> String {
        self.st.lock().status.clone()
    }
    /// Binance's pairs (the forex ones are the forex collector's)
    pub fn markets(&self) -> Vec<String> {
        let m = self.st.lock().markets.clone();
        if !m.is_empty() {
            return m;
        }
        self.store.pairs().into_iter().filter(|m| m.starts_with("BINANCE:")).collect()
    }
    /// what to collect now: none while paused
    fn timeframes_of(&self, market: &str) -> Vec<Timeframe> {
        if self.store.is_paused(market) {
            return vec![];
        }
        self.recorded_of(market)
    }
    /// the pair's own, paused or not
    fn recorded_of(&self, market: &str) -> Vec<Timeframe> {
        let spec = self.store.pair_spec(market);
        if spec.as_object().map(|o| o.is_empty()).unwrap_or(true) {
            return vec![]; // not a pair (any more)
        }
        let p = spec_from_json(&spec);
        self.st.lock().tfs.iter().filter(|t| p.timeframes.contains(&t.seconds)).cloned().collect()
    }
    fn start_of(&self, market: &str) -> i64 {
        spec_from_json(&self.store.pair_spec(market)).start
    }
    fn wanted(&self, j: &Job) -> bool {
        if !self.started() {
            return false; // stopped (closing): an answer still coming writes nothing more
        }
        self.timeframes_of(&j.market).iter().any(|t| t.seconds == j.tf)
    }

    /// catch up now, then every minute
    pub fn start(self: &Arc<Self>) {
        if self.started.swap(true, Ordering::SeqCst) {
            return;
        }
        let gen = {
            let mut g = self.gen.lock();
            *g += 1;
            *g
        };
        // a pair added, changed or removed: what it lacks now is fetched; paused: its jobs leave the queue
        let me = self.clone();
        let mut rx = self.store.subscribe();
        tokio::spawn(async move {
            loop {
                let ev = match rx.recv().await {
                    Ok(e) => e,
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                };
                if *me.gen.lock() != gen {
                    break;
                }
                match ev {
                    StoreEvent::PairsChanged(m) => me.pair_changed(&m),
                    StoreEvent::PausedChanged(m) => {
                        if !m.is_empty() {
                            me.pair_changed(&m);
                        } else {
                            for x in me.markets() {
                                me.pair_changed(&x);
                            }
                            me.drop_unwanted();
                        }
                    }
                    _ => {}
                }
            }
        });
        // largest timeframe first: the long history comes in quickly, 1m last
        for m in self.markets() {
            for t in self.timeframes_of(&m).iter().rev() {
                self.enqueue(&m, t.seconds, false);
            }
        }
        // the worker
        let me = self.clone();
        tokio::spawn(async move { me.work(gen).await });
        // the minute's check, a few seconds after the next minute, when its bars have closed
        let me = self.clone();
        tokio::spawn(async move {
            loop {
                let ms = me.now();
                tokio::time::sleep(std::time::Duration::from_millis((60_000 - ms.rem_euclid(60_000) + 3000) as u64)).await;
                if !me.started() || *me.gen.lock() != gen {
                    break;
                }
                me.sync_now();
            }
        });
    }
    pub fn stop(&self) {
        self.started.store(false, Ordering::SeqCst);
        *self.gen.lock() += 1;
        self.st.lock().queue.clear();
        self.kick.notify_waiters();
    }
    fn drop_unwanted(&self) {
        let q: Vec<Job> = self.st.lock().queue.drain(..).collect();
        let keep: VecDeque<Job> = q.into_iter().filter(|j| self.wanted(j)).collect();
        self.st.lock().queue = keep;
        super::store::notify_ui("progress", "", 0);
    }
    fn pair_changed(&self, market: &str) {
        let prefix = format!("{market}|");
        {
            let mut s = self.st.lock();
            s.gaps.retain(|k, _| !k.starts_with(&prefix));
            // a cancel or new settings: the last failure and the page count were of what was there before
            s.errors.retain(|k, _| !k.starts_with(&prefix));
            s.pages.retain(|k, _| !k.starts_with(&prefix));
        }
        self.drop_unwanted();
        if self.started() {
            for t in self.timeframes_of(market).iter().rev() {
                self.enqueue(market, t.seconds, false);
            }
        }
        super::store::notify_ui("progress", "", 0);
    }
    /// queue every timeframe that has a newer closed bar to fetch
    pub fn sync_now(&self) {
        let now_s = self.now() / 1000;
        for m in self.markets() {
            let start = self.start_of(&m);
            for t in self.timeframes_of(&m).iter().rev() {
                let s = self.store.state(&m, t.seconds);
                // a newer bar has closed when its close (last + 2 steps) has passed; a first day moved earlier
                if s.count == 0 || !s.history_done || now_s >= s.last + 2 * t.seconds as i64 || start < s.start_req {
                    self.enqueue(&m, t.seconds, false);
                }
            }
        }
    }
    fn enqueue(&self, market: &str, tf: i32, gaps: bool) {
        {
            let mut s = self.st.lock();
            if s.queue.iter().any(|j| j.market == market && j.tf == tf && j.gaps == gaps) {
                return;
            }
            if !gaps && s.running && s.current == key(market, tf) {
                return;
            }
            // looking for holes goes first: a short job, and the gaps should show before the long 1m history ends
            let j = Job { market: market.to_string(), tf, gaps };
            if gaps {
                s.queue.push_front(j);
            } else {
                s.queue.push_back(j);
            }
        }
        super::store::notify_ui("progress", "", 0);
        self.kick.notify_one();
    }

    async fn work(self: Arc<Self>, gen: u64) {
        loop {
            if *self.gen.lock() != gen {
                return;
            }
            let job = {
                let mut s = self.st.lock();
                let j = s.queue.pop_front();
                if let Some(j) = &j {
                    s.running = true;
                    s.current = key(&j.market, j.tf);
                } else {
                    s.status.clear();
                }
                j
            };
            let Some(j) = job else {
                super::store::notify_ui("progress", "", 0);
                tokio::select! {
                    _ = self.kick.notified() => {}
                    _ = tokio::time::sleep(std::time::Duration::from_secs(5)) => {}
                }
                continue;
            };
            super::store::notify_ui("progress", "", 0);
            if j.gaps {
                self.run_gaps(&j).await;
            } else {
                self.run_sync(&j).await;
            }
            {
                let mut s = self.st.lock();
                s.running = false;
                s.current.clear();
            }
        }
    }

    /// One page of klines from start_ms (and before end_ms if > 0); stores the closed bars; (more, last bar's time) —
    /// more: a full page came back whose bars have all closed.
    async fn page(&self, j: &Job, start_ms: i64, end_ms: i64) -> (bool, i64) {
        let tf_name = timeframes().iter().find(|t| t.seconds == j.tf).map(|t| t.binance).unwrap_or("");
        let page = *self.page_size.lock();
        let k = key(&j.market, j.tf);
        let fetch = self.fetch.lock().clone();
        for mirror in [false, true] {
            let mut url = format!(
                "{}/api/v3/klines?symbol={}&interval={}&startTime={}",
                if mirror { MIRROR } else { MAIN },
                binance_symbol(&j.market),
                tf_name,
                start_ms
            );
            if end_ms > 0 {
                url += &format!("&endTime={end_ms}");
            }
            url += &format!("&limit={page}");
            let (status, body, err) = fetch(url).await;
            if !err.is_empty() || !(200..300).contains(&status) {
                if !mirror {
                    continue; // the mirror, once
                }
                self.st.lock().errors.insert(k.clone(), if err.is_empty() { format!("HTTP {status}") } else { err });
                return (false, 0);
            }
            let (rows, forming, perr) = parse_klines(&body, self.now());
            if !perr.is_empty() {
                self.st.lock().errors.insert(k.clone(), perr);
                return (false, 0);
            }
            {
                let mut s = self.st.lock();
                s.errors.remove(&k);
                *s.pages.entry(k.clone()).or_insert(0) += 1;
            }
            let returned = serde_json::from_slice::<Value>(&body).ok().and_then(|v| v.as_array().map(|a| a.len())).unwrap_or(0) as i32;
            let more = returned >= page && !forming;
            if rows.is_empty() {
                return (more, 0);
            }
            let last_t = rows.last().unwrap().t;
            self.store.add(&j.market, j.tf, rows).await;
            return (more, last_t);
        }
        (false, 0)
    }
    fn failed(&self, j: &Job) -> bool {
        self.st.lock().errors.contains_key(&key(&j.market, j.tf))
    }
    fn set_status(&self, s: String) {
        self.st.lock().status = s;
        super::store::notify_ui("progress", "", 0);
    }

    /// The bars before the first stored one when the pair's first day moved earlier, then forward from the last one.
    async fn run_sync(&self, j: &Job) {
        let s0 = self.store.state(&j.market, j.tf);
        let start = self.start_of(&j.market);
        if s0.count == 0 || start >= s0.start_req {
            return self.run_forward(j).await;
        }
        let mut cursor = start;
        // its indicators are computed once at the end, not again after every page
        self.store.set_backfilling(&j.market, j.tf, true);
        loop {
            if !self.wanted(j) {
                self.store.set_backfilling(&j.market, j.tf, false); // what came is computed; the rest waits for its next turn
                return;
            }
            self.set_status(trf(
                "data",
                "%1 %2: earlier bars, from %3",
                &[&j.market, &tf_name(j.tf), &chrono::DateTime::from_timestamp(cursor, 0).unwrap_or_default().format("%Y-%m-%d %H:%M").to_string()],
            ));
            let (more, last_t) = self.page(j, cursor * 1000, s0.first * 1000 - 1).await;
            let failed = self.failed(j);
            if !failed && more && last_t > 0 {
                cursor = last_t + j.tf as i64;
                continue;
            }
            self.store.set_backfilling(&j.market, j.tf, false); // every page is written by now
            if failed {
                return; // asked again at the next minute's check
            }
            self.store.set_start_requested(&j.market, j.tf, start).await;
            self.st.lock().gaps.remove(&key(&j.market, j.tf)); // the junction is looked at with the rest
            return self.run_forward(j).await;
        }
    }

    async fn run_forward(&self, j: &Job) {
        loop {
            if !self.wanted(j) {
                return;
            }
            let s = self.store.state(&j.market, j.tf);
            // from the bar after the last stored one; from the pair's first day (0: the exchange's beginning) the first time
            let start = if s.count > 0 { (s.last + j.tf as i64) * 1000 } else { self.start_of(&j.market) * 1000 };
            self.set_status(trf(
                "data",
                "%1 %2: %3 bars, up to %4",
                &[
                    &j.market,
                    &tf_name(j.tf),
                    &crate::fmt_int(s.count),
                    &if s.last != 0 { chrono::DateTime::from_timestamp(s.last, 0).unwrap_or_default().format("%Y-%m-%d %H:%M").to_string() } else { "—".into() },
                ],
            ));
            let (more, _) = self.page(j, start, 0).await;
            if more && self.wanted(j) {
                continue;
            }
            let failed = self.failed(j);
            let s = self.store.state(&j.market, j.tf);
            if !self.wanted(j) {
            } else if !failed && !s.history_done && s.count > 0 {
                self.store.set_history_done(&j.market, j.tf).await;
                self.enqueue(&j.market, j.tf, true); // the whole history is in: look for holes
            } else if !failed && s.history_done && !self.st.lock().gaps.contains_key(&key(&j.market, j.tf)) {
                self.enqueue(&j.market, j.tf, true); // once per run: holes left from an earlier run
            }
            return;
        }
    }

    /// Each hole asked for again, page after page to its end. A hole whose asking went through and that is still there
    /// is the exchange's own: marked checked, never asked again. A failure leaves it open for the next run.
    async fn run_gaps(&self, j: &Job) {
        let found = self.store.scan_gaps(&j.market, j.tf).await;
        self.st.lock().gaps.insert(key(&j.market, j.tf), found.clone());
        let mut open: VecDeque<Gap> = found.iter().filter(|g| !g.checked).cloned().collect();
        let mut asked: Vec<(i64, i64)> = vec![]; // holes asked for in full, without a failure
        loop {
            if !self.wanted(j) {
                open.clear(); // paused or removed meanwhile: what is left waits
            }
            let Some(g) = open.pop_front() else { break };
            let (more, last_t) = self.page(j, (g.from + j.tf as i64) * 1000, g.to * 1000 - 1).await;
            let failed = self.failed(j);
            if !failed && self.wanted(j) {
                if more && last_t > 0 && last_t + (j.tf as i64) < g.to {
                    open.push_front(Gap { from: last_t, to: g.to, missing: 0, checked: false }); // a long hole: on
                } else {
                    asked.push((g.from, g.to));
                }
            }
        }
        // what is filled now leaves the list; what the exchange lacks stays, marked checked
        let mut kept = self.store.scan_gaps(&j.market, j.tf).await;
        for g in kept.iter_mut() {
            for a in &asked {
                if !g.checked && g.from >= a.0 && g.to <= a.1 {
                    g.checked = true;
                    self.store.set_gap_checked(&j.market, j.tf, g.from).await;
                }
            }
        }
        self.st.lock().gaps.insert(key(&j.market, j.tf), kept);
    }

    pub fn progress(&self) -> Vec<Progress> {
        let mut out = vec![];
        for m in self.markets() {
            for t in self.recorded_of(&m) {
                let k = key(&m, t.seconds);
                let s = self.st.lock();
                let mut p = Progress {
                    paused: self.store.is_paused(&m),
                    cancelled: self.store.cancelled(&m),
                    market: m.clone(),
                    tf: t.name.to_string(),
                    seconds: t.seconds,
                    state: self.store.state(&m, t.seconds),
                    running: s.running && s.current == k,
                    queued: s.queue.iter().any(|j| j.market == m && j.tf == t.seconds),
                    pages_done: s.pages.get(&k).copied().unwrap_or(0),
                    error: s.errors.get(&k).cloned().unwrap_or_default(),
                    ..Default::default()
                };
                if let Some(g) = s.gaps.get(&k) {
                    p.gaps = g.len() as i32;
                    p.gaps_open = g.iter().filter(|x| !x.checked).count() as i32;
                }
                out.push(p);
            }
        }
        out
    }

    /// Until nothing is queued or running (tests), up to ms.
    pub async fn wait_idle(&self, ms: u64) -> bool {
        let t0 = std::time::Instant::now();
        let mut quiet = 0;
        while t0.elapsed().as_millis() < ms as u128 {
            if !self.busy() {
                quiet += 1;
                if quiet > 3 {
                    self.store.wait().await;
                    return true;
                }
            } else {
                quiet = 0;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        false
    }
}
