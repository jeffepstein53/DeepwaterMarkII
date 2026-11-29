//! Data › Technical data, Binance's public daily archives (data.binance.vision) as part of the collection (port of
//! src/technicaldata/ArchiveCollector). For every Binance pair whose settings ask for them, from each archive's first day
//! to yesterday:
//!   footprint spot / perp   aggTrades → 1-minute footprint (footprint.rs) → fp_days
//!   depth                   USD-M bookDepth, ±0.2 … ±5 % every ~30 s (perp.rs) → depth_days
//!   oi                      USD-M metrics: open interest and ratios every 5 min → oi, oi_days
//!   - Newest day first, every kind of a day together, back to the first day; then each new day once Binance publishes
//!     it (the morning after, UTC: an archive not out yet is asked again an hour later).
//!   - Up to four days on the way at once, at most one of them a footprint day (its zip is 13-100 MB): each its
//!     .CHECKSUM, then the zip, checked against the sha256, read by a worker thread and stored.
//!   - A day the archives lack (404 / 403 on a day older than three days) is recorded as missing and not asked again;
//!     a refusal or a broken file is tried again on the next turn.
use super::collector::{net_fetch, wall_clock, Clock, Fetch};
use super::footprint::{self as fp, day_start};
use super::perp;
use super::spec::spec_from_json;
use super::store::{Store, StoreEvent};
use super::types::*;
use chrono::{Duration, NaiveDate};
use parking_lot::Mutex;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    FootprintSpot,
    FootprintPerp,
    Depth,
    OpenInterest,
}
/// "spot", "perp", "depth", "oi" (the footprint's venues keep their names)
pub fn kind_id(k: Kind) -> &'static str {
    match k {
        Kind::FootprintSpot => "spot",
        Kind::FootprintPerp => "perp",
        Kind::Depth => "depth",
        Kind::OpenInterest => "oi",
    }
}
fn is_footprint(k: Kind) -> bool {
    matches!(k, Kind::FootprintSpot | Kind::FootprintPerp)
}
fn venue_of(k: Kind) -> fp::Venue {
    if k == Kind::FootprintSpot {
        fp::Venue::Spot
    } else {
        fp::Venue::Perp
    }
}
fn zip_url(k: Kind, symbol: &str, day: NaiveDate) -> String {
    match k {
        Kind::Depth => perp::depth_url(symbol, day),
        Kind::OpenInterest => perp::metrics_url(symbol, day),
        _ => fp::daily_url(venue_of(k), symbol, day),
    }
}
fn day_of(t: i64) -> NaiveDate {
    chrono::DateTime::from_timestamp(t, 0).unwrap_or_default().date_naive()
}
pub const IN_FLIGHT: usize = 4;

#[derive(Default)]
pub struct Built {
    pub data: Vec<u8>,
    pub fp_info: FpDay,
    pub info: ArchDay,
    pub oi: Vec<perp::OiRow>,
    pub error: String,
}
/// A downloaded zip → what is stored (pure; on a worker thread).
pub fn build(k: Kind, zip: &[u8], day: NaiveDate, built_at: i64) -> Built {
    let mut b = Built::default();
    if is_footprint(k) {
        let r = fp::build_day(zip, day);
        if !r.error.is_empty() {
            b.error = r.error;
            return b;
        }
        if r.bad > 0 || r.outside > 0 {
            // never seen: a file of another format, or a damaged one, is not stored
            b.error = format!("{} unreadable lines, {} trades of another day", r.bad, r.outside);
            return b;
        }
        b.data = fp::encode_day(&r.minutes);
        b.fp_info = FpDay {
            day: day_start(day),
            minutes: r.minutes.len() as i32,
            trades: r.trades,
            levels: r.minutes.iter().map(|m| m.levels.len() as i64).sum(),
            bytes: b.data.len() as i64,
            zip_bytes: zip.len() as i64,
            built: built_at,
        };
        return b;
    }
    // depth and metrics files are small (≤ 1 MB unzipped): read whole
    let mut csv: Vec<u8> = vec![];
    if let Err(e) = fp::inflate_zip(zip, |p| csv.extend_from_slice(p)) {
        b.error = e;
        return b;
    }
    b.info.day = day_start(day);
    b.info.zip_bytes = zip.len() as i64;
    b.info.built = built_at;
    if k == Kind::Depth {
        let (s, bad) = perp::parse_depth(&csv, b.info.day);
        if bad > 0 || s.is_empty() {
            b.error = format!("{bad} unreadable lines, {} snapshots", s.len());
            return b;
        }
        b.data = perp::encode_depth(&s);
        b.info.rows = s.len() as i32;
        b.info.bytes = b.data.len() as i64;
    } else {
        let (rows, bad) = perp::parse_metrics(&csv, b.info.day);
        if bad > 0 || rows.is_empty() {
            b.error = format!("{bad} unreadable lines, {} rows", rows.len());
            return b;
        }
        b.info.rows = rows.len() as i32;
        b.oi = rows;
    }
    b
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub market: String,
    /// "spot" / "perp" / "depth" / "oi"
    pub kind: String,
    /// the days wanted (to = the last day published)
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub wanted: i32,
    pub stored: i32,
    pub missing: i32,
    /// of the last three days, not stored yet: Binance publishes a day the morning after
    pub unpublished: i32,
    pub first: Option<NaiveDate>,
    pub last: Option<NaiveDate>,
    pub bytes: i64,
    /// trades (footprint), snapshots (depth), rows (oi)
    pub rows: i64,
    pub running: bool,
    pub queued: bool,
    pub paused: bool,
    /// the day on its way
    pub current: Option<NaiveDate>,
    /// the last failure, cleared once a day is stored
    pub error: String,
}

#[derive(Clone, Debug, PartialEq)]
struct Job {
    market: String,
    kind: Kind,
    day: NaiveDate,
}
struct Want {
    kind: Kind,
    from: NaiveDate,
    have: HashSet<i64>,
}

#[derive(Default)]
struct State {
    markets: Vec<String>,
    queue: Vec<Job>,
    in_flight: Vec<Job>,
    errors: HashMap<String, String>,
    retry_at: HashMap<String, i64>,
}

pub struct ArchiveCollector {
    store: &'static Store,
    st: Mutex<State>,
    fetch: Mutex<Fetch>,
    clock: Mutex<Clock>,
    started: AtomicBool,
    /// stop() and settings changes: answers and builds of an older generation are dropped
    gen: AtomicU64,
    life: AtomicU64,
}

fn key(market: &str, k: Kind) -> String {
    format!("{market}|{}", kind_id(k))
}
fn day_key(market: &str, k: Kind, d: NaiveDate) -> String {
    format!("{}|{}", key(market, k), d.format("%Y-%m-%d"))
}

impl ArchiveCollector {
    pub fn new(store: &'static Store) -> Arc<ArchiveCollector> {
        Arc::new(ArchiveCollector {
            store,
            st: Mutex::new(State::default()),
            fetch: Mutex::new(net_fetch(60_000)),
            clock: Mutex::new(wall_clock()),
            started: AtomicBool::new(false),
            gen: AtomicU64::new(0),
            life: AtomicU64::new(0),
        })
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
    fn now(&self) -> i64 {
        (self.clock.lock())()
    }
    pub fn started(&self) -> bool {
        self.started.load(Ordering::SeqCst)
    }
    pub fn busy(&self) -> bool {
        let s = self.st.lock();
        !s.in_flight.is_empty() || !s.queue.is_empty()
    }
    /// yesterday UTC
    fn last_published(&self) -> NaiveDate {
        day_of(self.now() / 1000) - Duration::days(1)
    }
    fn pairs(&self) -> Vec<String> {
        let m = self.st.lock().markets.clone();
        if m.is_empty() {
            self.store.pairs()
        } else {
            m
        }
    }
    /// the store's Binance pairs that ask for an archive
    pub fn markets(&self) -> Vec<String> {
        self.pairs()
            .into_iter()
            .filter(|m| {
                if !m.starts_with("BINANCE:") {
                    return false;
                }
                let s = spec_from_json(&self.store.pair_spec(m));
                !s.footprint.is_empty() || s.depth || s.open_interest
            })
            .collect()
    }
    fn active(&self, market: &str) -> bool {
        !self.store.is_paused(market)
    }
    fn wants(&self, market: &str) -> Vec<Want> {
        let mut out = vec![];
        let spec = spec_from_json(&self.store.pair_spec(market));
        let symbol = binance_symbol(market);
        for id in &spec.footprint {
            let Some(v) = fp::venue_from_id(id) else { continue };
            let mut from = fp::first_day(v, &symbol);
            if spec.footprint_start > 0 {
                from = from.max(day_of(spec.footprint_start));
            }
            let mut w = Want { kind: if v == fp::Venue::Spot { Kind::FootprintSpot } else { Kind::FootprintPerp }, from, have: HashSet::new() };
            for d in self.store.footprint_days(market, id) {
                w.have.insert(d.day);
            }
            for d in self.store.footprint_missing(market, id).keys() {
                w.have.insert(*d);
            }
            out.push(w);
        }
        let mut arch = |on: bool, k: Kind, first: NaiveDate| {
            if !on {
                return;
            }
            let mut w = Want { kind: k, from: first, have: HashSet::new() };
            for d in self.store.archive_days(market, kind_id(k)) {
                w.have.insert(d.day);
            }
            for d in self.store.archive_missing(market, kind_id(k)).keys() {
                w.have.insert(*d);
            }
            out.push(w);
        };
        arch(spec.depth, Kind::Depth, perp::first_depth_day());
        arch(spec.open_interest, Kind::OpenInterest, perp::first_metrics_day());
        out
    }
    fn todo(&self, market: &str) -> Vec<Job> {
        let mut out = vec![];
        if !self.active(market) {
            return out;
        }
        let ws = self.wants(market);
        let to = self.last_published();
        let ms = self.now();
        let from = ws.iter().map(|w| w.from).min().unwrap_or(to).min(to);
        let st = self.st.lock();
        // newest day first, every kind of a day together
        let mut d = to;
        while d >= from {
            for w in &ws {
                if d < w.from || w.have.contains(&day_start(d)) {
                    continue;
                }
                if st.retry_at.get(&day_key(market, w.kind, d)).copied().unwrap_or(0) > ms {
                    continue;
                }
                if st.in_flight.iter().any(|j| j.market == market && j.kind == w.kind && j.day == d) {
                    continue; // on its way
                }
                out.push(Job { market: market.to_string(), kind: w.kind, day: d });
            }
            d -= Duration::days(1);
        }
        out
    }

    pub fn start(self: &Arc<Self>) {
        if self.started.swap(true, Ordering::SeqCst) {
            return;
        }
        let life = self.life.fetch_add(1, Ordering::SeqCst) + 1;
        let me = self.clone();
        let mut rx = self.store.subscribe();
        tokio::spawn(async move {
            loop {
                let ev = match rx.recv().await {
                    Ok(e) => e,
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                };
                if me.life.load(Ordering::SeqCst) != life {
                    break;
                }
                let market = match ev {
                    StoreEvent::PairsChanged(m) | StoreEvent::PausedChanged(m) => m,
                    _ => continue,
                };
                // its settings, its pause: what it lacks is listed again; the days on their way are dropped
                let hit = market.is_empty() || me.st.lock().in_flight.iter().any(|j| j.market == market);
                if hit {
                    me.gen.fetch_add(1, Ordering::SeqCst);
                    me.st.lock().in_flight.clear();
                }
                me.st.lock().queue.clear();
                if me.started() {
                    me.sync_now();
                }
                super::store::notify_ui("progress", "", 0);
            }
        });
        let me = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(15 * 60)).await; // a new day published, a day to ask again
                if me.life.load(Ordering::SeqCst) != life {
                    break;
                }
                me.sync_now();
            }
        });
        self.sync_now();
    }
    pub fn stop(&self) {
        self.started.store(false, Ordering::SeqCst);
        self.life.fetch_add(1, Ordering::SeqCst);
        self.gen.fetch_add(1, Ordering::SeqCst);
        let mut s = self.st.lock();
        s.queue.clear();
        s.in_flight.clear();
        drop(s);
        super::store::notify_ui("progress", "", 0);
    }
    pub fn sync_now(self: &Arc<Self>) {
        if !self.started() {
            return;
        }
        let mut q = vec![];
        for m in self.markets() {
            q.extend(self.todo(&m));
        }
        self.st.lock().queue = q;
        super::store::notify_ui("progress", "", 0);
        self.next();
    }
    fn next(self: &Arc<Self>) {
        let mut started = vec![];
        {
            let mut s = self.st.lock();
            let q: Vec<Job> = s.queue.drain(..).collect();
            s.queue = q.into_iter().filter(|j| !self.store.is_paused(&j.market)).collect();
            while s.in_flight.len() < IN_FLIGHT {
                let big = s.in_flight.iter().any(|j| is_footprint(j.kind)); // one footprint day at a time
                let Some(pick) = s.queue.iter().position(|j| !(big && is_footprint(j.kind))) else { break };
                let j = s.queue.remove(pick);
                s.in_flight.push(j.clone());
                started.push(j);
            }
        }
        for j in started {
            let me = self.clone();
            tokio::spawn(async move { me.run(j).await });
        }
        super::store::notify_ui("progress", "", 0);
    }

    async fn run(self: Arc<Self>, j: Job) {
        let gen = self.gen.load(Ordering::SeqCst);
        let symbol = binance_symbol(&j.market);
        let fetch = self.fetch.lock().clone();
        let (status, sum_file, err) = fetch(zip_url(j.kind, &symbol, j.day) + ".CHECKSUM").await;
        if self.gen.load(Ordering::SeqCst) != gen {
            return;
        }
        if status == 404 || status == 403 {
            // no archive for that day (S3 answers 403 or 404 for a missing file)
            if j.day < self.last_published() - Duration::days(2) {
                if is_footprint(j.kind) {
                    self.store.set_footprint_missing(&j.market, kind_id(j.kind), day_start(j.day), "no archive").await;
                } else {
                    self.store.set_archive_missing(&j.market, kind_id(j.kind), day_start(j.day), "no archive").await;
                }
            } else {
                // not published yet: in an hour
                self.st.lock().retry_at.insert(day_key(&j.market, j.kind, j.day), self.now() + 3600 * 1000);
            }
            return self.finish(&j, "", false, false);
        }
        if status != 200 {
            return self.finish(&j, &if err.is_empty() { format!("HTTP {status}") } else { err }, true, false);
        }
        let sha = fp::checksum_of(&sum_file);
        if sha.is_empty() {
            return self.finish(&j, "unreadable checksum file", false, false);
        }
        let (status, zip, err) = fetch(zip_url(j.kind, &symbol, j.day)).await;
        if self.gen.load(Ordering::SeqCst) != gen {
            return;
        }
        if status != 200 {
            return self.finish(&j, &if err.is_empty() { format!("HTTP {status}") } else { err }, true, false);
        }
        let kind = j.kind;
        let day = j.day;
        let built_at = chrono::Utc::now().timestamp_millis();
        let b = tokio::task::spawn_blocking(move || {
            if hex::encode(Sha256::digest(&zip)) != sha {
                let mut b = Built::default();
                b.error = "the archive does not match its checksum".into();
                return b;
            }
            build(kind, &zip, day, built_at)
        })
        .await
        .unwrap_or_default();
        if self.gen.load(Ordering::SeqCst) != gen {
            return;
        }
        if !b.error.is_empty() {
            return self.finish(&j, &b.error, false, false);
        }
        if is_footprint(j.kind) {
            self.store.add_footprint_day(&j.market, kind_id(j.kind), b.fp_info, b.data).await;
        } else if j.kind == Kind::Depth {
            self.store.add_depth_day(&j.market, b.info, b.data).await;
        } else {
            self.store.add_oi_day(&j.market, b.info, b.oi).await;
        }
        if self.gen.load(Ordering::SeqCst) == gen {
            self.finish(&j, "", false, true);
        }
    }

    /// error "" = done (stored, or known missing); stop_turn: the network or the server failed, the next turn goes on;
    /// stored: the day was written (the last failure shown is cleared only then)
    fn finish(self: &Arc<Self>, j: &Job, error: &str, stop_turn: bool, stored: bool) {
        {
            let mut s = self.st.lock();
            if let Some(i) = s.in_flight.iter().position(|x| x == j) {
                s.in_flight.remove(i);
            }
            let k = key(&j.market, j.kind);
            if stored {
                s.errors.remove(&k);
            } else if !error.is_empty() {
                s.errors.insert(k, error.to_string());
                s.retry_at.insert(day_key(&j.market, j.kind, j.day), self.now() + 10 * 60 * 1000); // on a later turn
                if stop_turn {
                    s.queue.clear(); // the network or the server failing: the turn stops, the timer starts the next one
                }
            }
        }
        self.next();
    }

    pub fn progress(&self) -> Vec<Progress> {
        let mut out = vec![];
        let to = self.last_published();
        for market in self.pairs() {
            if !market.starts_with("BINANCE:") {
                continue;
            }
            for w in self.wants(&market) {
                let mut p = Progress { market: market.clone(), kind: kind_id(w.kind).into(), from: Some(w.from), to: Some(to), ..Default::default() };
                p.wanted = if w.from <= to { (to - w.from).num_days() as i32 + 1 } else { 0 };
                let mut day = |d: i64, bytes: i64, rows: i64| {
                    p.stored += 1;
                    p.bytes += bytes;
                    p.rows += rows;
                    let x = day_of(d);
                    if p.first.map(|f| x < f).unwrap_or(true) {
                        p.first = Some(x);
                    }
                    if p.last.map(|l| x > l).unwrap_or(true) {
                        p.last = Some(x);
                    }
                };
                if is_footprint(w.kind) {
                    for d in self.store.footprint_days(&market, kind_id(w.kind)) {
                        day(d.day, d.bytes, d.trades);
                    }
                    p.missing = self.store.footprint_missing(&market, kind_id(w.kind)).len() as i32;
                } else {
                    for d in self.store.archive_days(&market, kind_id(w.kind)) {
                        day(d.day, d.bytes, d.rows as i64);
                    }
                    p.missing = self.store.archive_missing(&market, kind_id(w.kind)).len() as i32;
                }
                let mut d = to;
                while d >= w.from.max(to - Duration::days(2)) {
                    p.unpublished += !w.have.contains(&day_start(d)) as i32;
                    d -= Duration::days(1);
                }
                p.paused = self.store.is_paused(&market);
                let s = self.st.lock();
                for j in &s.in_flight {
                    if j.market == market && j.kind == w.kind {
                        p.running = true;
                        p.current = Some(j.day);
                    }
                }
                p.queued = s.queue.iter().any(|j| j.market == market && j.kind == w.kind);
                p.error = s.errors.get(&key(&market, w.kind)).cloned().unwrap_or_default();
                out.push(p);
            }
        }
        out
    }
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
