//! Fills technical-data.sqlite with the forex pairs (port of src/technicaldata/ForexCollector), next to the Binance
//! collector, on its own (Dukascopy answers slowly, ~15 s a file: it must not hold the minute updates of the crypto
//! pairs back).
//!
//! A pair's turn, up to `chunk` files (then the next pair: they all move forward together):
//!   1. hours: the monthly hour files, from the pair's first day to the last whole month → 1h, and from them 4h, 1D, 1W.
//!      A month Dukascopy does not have yet stops here; the days below cover it meanwhile.
//!   2. recent days: the minute files of each day after those months, up to yesterday → their hours.
//!   3. minute history, when the pair records 1m, 5m or 15m: the minute files from its first day on, in order, up to
//!      yesterday (written in order, so their indicators are computed once).
//! Where it stands is kept in the store's meta table (fx.hours / fx.recent / fx.minutes:<market>, last day done). A
//! file Dukascopy refuses (503, no answer) is asked again five times over about nine minutes; then the turn ends and
//! that pair is tried again 10 minutes later (every pair every 30 minutes). Saturdays are skipped (closed).
use super::collector::{net_fetch, wall_clock, Clock, Fetch, Progress};
use super::dukascopy::*;
use super::spec::{spec_from_json, PairSpec};
use super::store::{Store, StoreEvent};
use super::types::*;
use chrono::{Datelike, Duration, NaiveDate};
use dw_core::i18n::{tr, trf};
use futures::stream::{FuturesUnordered, StreamExt};
use parking_lot::Mutex;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

fn day_start(d: NaiveDate) -> i64 {
    super::footprint::day_start(d)
}
fn day_of(t: i64) -> NaiveDate {
    chrono::DateTime::from_timestamp(t, 0).unwrap_or_default().date_naive()
}
fn key(what: &str, market: &str) -> String {
    format!("fx.{what}:{market}")
}
fn iso(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}
fn parse_day(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
}
fn add_months(d: NaiveDate, n: i32) -> NaiveDate {
    let m = d.year() * 12 + d.month() as i32 - 1 + n;
    let (y, mo) = (m.div_euclid(12), m.rem_euclid(12) as u32 + 1);
    let last = NaiveDate::from_ymd_opt(if mo == 12 { y + 1 } else { y }, if mo == 12 { 1 } else { mo + 1 }, 1).unwrap() - Duration::days(1);
    NaiveDate::from_ymd_opt(y, mo, d.day().min(last.day())).unwrap()
}
fn saturday(d: NaiveDate) -> bool {
    d.weekday().number_from_monday() == 6
}

#[derive(Clone)]
struct File {
    url: String,
    start: i64,
    day: NaiveDate,
}

struct Turn {
    market: String,
    spec: PairSpec,
    inst: &'static Instrument,
    start_day: NaiveDate,
    yesterday: NaiveDate,
    need_hour: bool,
    minute_tfs: Vec<i32>,
    derived_tfs: Vec<i32>,
    budget: i32,
    hours_done: bool,
    recent_done: bool,
    unpublished: bool,
    hours: NaiveDate,
    recent: Option<NaiveDate>,
    minutes: NaiveDate,
    tail: Vec<Kline>,
    file_failed: bool,
    abort_gen: u64,
}

#[derive(Default)]
struct State {
    markets: Vec<String>,
    queue: Vec<String>,
    running: bool,
    current: String,
    status: String,
    errors: HashMap<String, String>,
    files: HashMap<String, i64>,
    scanned: HashSet<String>,
    phase_tfs: Vec<i32>,
}

pub struct ForexCollector {
    store: &'static Store,
    st: Mutex<State>,
    fetch: Mutex<Fetch>,
    clock: Mutex<Clock>,
    chunk: Mutex<i32>,
    retry: Mutex<(Vec<u64>, u64)>,
    started: AtomicBool,
    gen: AtomicU64,
    abort: AtomicU64,
    kick: tokio::sync::Notify,
}

impl ForexCollector {
    pub fn new(store: &'static Store) -> Arc<ForexCollector> {
        Arc::new(ForexCollector {
            store,
            st: Mutex::new(State::default()),
            fetch: Mutex::new(net_fetch(60_000)),
            clock: Mutex::new(wall_clock()),
            chunk: Mutex::new(120),
            retry: Mutex::new((vec![10_000, 30_000, 60_000, 120_000, 300_000], 10 * 60 * 1000)),
            started: AtomicBool::new(false),
            gen: AtomicU64::new(0),
            abort: AtomicU64::new(0),
            kick: tokio::sync::Notify::new(),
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
    pub fn set_chunk(&self, n: i32) {
        *self.chunk.lock() = n;
    }
    pub fn set_retry_delays(&self, ms: Vec<u64>, turn_ms: u64) {
        *self.retry.lock() = (ms, turn_ms);
    }
    fn now(&self) -> i64 {
        (self.clock.lock())()
    }
    fn yesterday(&self) -> NaiveDate {
        day_of(self.now() / 1000) - Duration::days(1)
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
    /// the forex pairs, paused or not
    fn recorded(&self) -> Vec<String> {
        let m = self.st.lock().markets.clone();
        if !m.is_empty() {
            return m;
        }
        self.store.pairs().into_iter().filter(|m| is_forex(m)).collect()
    }
    pub fn markets(&self) -> Vec<String> {
        self.recorded().into_iter().filter(|m| !self.store.is_paused(m)).collect()
    }
    fn active(&self, market: &str) -> bool {
        self.started() && !self.store.is_paused(market) && self.recorded().iter().any(|m| m == market)
    }
    fn alive(&self, t: &Turn) -> bool {
        self.active(&t.market) && self.abort.load(Ordering::SeqCst) == t.abort_gen
    }

    pub fn start(self: &Arc<Self>) {
        if self.started.swap(true, Ordering::SeqCst) {
            return;
        }
        let gen = self.gen.fetch_add(1, Ordering::SeqCst) + 1;
        let me = self.clone();
        let mut rx = self.store.subscribe();
        tokio::spawn(async move {
            loop {
                let ev = match rx.recv().await {
                    Ok(e) => e,
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                };
                if me.gen.load(Ordering::SeqCst) != gen {
                    break;
                }
                match ev {
                    StoreEvent::PairsChanged(m) if is_forex(&m) => {
                        let running_it = {
                            let mut s = me.st.lock();
                            s.scanned.retain(|k| !k.starts_with(&format!("{m}|")));
                            s.queue.retain(|x| *x != m);
                            s.running && s.current == m
                        };
                        // its settings changed: its turn starts again (queued first)
                        if me.started() && me.markets().contains(&m) {
                            me.enqueue(&m);
                        }
                        if running_it {
                            me.abort.fetch_add(1, Ordering::SeqCst);
                        }
                        super::store::notify_ui("progress", "", 0);
                    }
                    StoreEvent::PausedChanged(m) if m.is_empty() || is_forex(&m) => {
                        let q: Vec<String> = me.st.lock().queue.clone();
                        let keep: Vec<String> = q.into_iter().filter(|x| me.active(x)).collect();
                        me.st.lock().queue = keep;
                        if me.started() {
                            for x in me.markets() {
                                if m.is_empty() || x == m {
                                    me.enqueue(&x);
                                }
                            }
                        }
                        let cur = me.st.lock().current.clone();
                        if me.st.lock().running && !me.active(&cur) {
                            me.abort.fetch_add(1, Ordering::SeqCst);
                        }
                        super::store::notify_ui("progress", "", 0);
                    }
                    _ => {}
                }
            }
        });
        let me = self.clone();
        tokio::spawn(async move { me.work(gen).await });
        let me = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(30 * 60)).await;
                if me.gen.load(Ordering::SeqCst) != gen {
                    break;
                }
                me.sync_now();
            }
        });
        self.sync_now();
    }
    pub fn stop(&self) {
        self.started.store(false, Ordering::SeqCst);
        self.gen.fetch_add(1, Ordering::SeqCst);
        self.abort.fetch_add(1, Ordering::SeqCst);
        self.st.lock().queue.clear();
        self.kick.notify_waiters();
    }
    /// every pair gets a turn
    pub fn sync_now(&self) {
        for m in self.markets() {
            self.enqueue(&m);
        }
    }
    fn enqueue(&self, market: &str) {
        {
            let mut s = self.st.lock();
            if s.queue.iter().any(|x| x == market) {
                return;
            }
            s.queue.push(market.to_string());
        }
        super::store::notify_ui("progress", "", 0);
        self.kick.notify_one();
    }
    async fn work(self: Arc<Self>, gen: u64) {
        loop {
            if self.gen.load(Ordering::SeqCst) != gen {
                return;
            }
            let m = {
                let mut s = self.st.lock();
                if s.queue.is_empty() {
                    s.status.clear();
                    None
                } else {
                    let m = s.queue.remove(0);
                    s.running = true;
                    s.current = m.clone();
                    Some(m)
                }
            };
            let Some(m) = m else {
                super::store::notify_ui("progress", "", 0);
                tokio::select! {
                    _ = self.kick.notified() => {}
                    _ = tokio::time::sleep(std::time::Duration::from_secs(5)) => {}
                }
                continue;
            };
            super::store::notify_ui("progress", "", 0);
            let more = self.run(&m).await;
            // Dukascopy kept refusing a file: that pair again in 10 minutes (the others meanwhile)
            if self.st.lock().errors.contains_key(&m) && self.started() {
                let me = self.clone();
                let mm = m.clone();
                let wait = self.retry.lock().1;
                tokio::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
                    if me.started() && me.markets().contains(&mm) {
                        me.enqueue(&mm);
                    }
                });
            }
            {
                let mut s = self.st.lock();
                s.running = false;
                s.current.clear();
                s.phase_tfs.clear();
                if more && self.started() {
                    s.queue.push(m.clone());
                }
            }
            super::store::notify_ui("progress", "", 0);
        }
    }
    fn set_status(&self, s: String) {
        self.st.lock().status = s;
        super::store::notify_ui("progress", "", 0);
    }

    /// One turn; true: more to do (queued again after the others)
    async fn run(&self, market: &str) -> bool {
        let spec = spec_from_json(&self.store.pair_spec(market));
        let Some(inst) = instrument(market) else { return false };
        if !spec.valid() || !self.active(market) {
            return false;
        }
        let start_day = if spec.start != 0 { day_of(spec.start) } else { inst.first_day() };
        let mut t = Turn {
            market: market.to_string(),
            minute_tfs: spec.timeframes.iter().copied().filter(|&x| x < 3600).collect(),
            derived_tfs: spec.timeframes.iter().copied().filter(|&x| x > 3600).collect(),
            need_hour: false,
            spec,
            inst,
            start_day,
            yesterday: self.yesterday(),
            budget: *self.chunk.lock(),
            hours_done: false,
            recent_done: false,
            unpublished: false,
            hours: start_day,
            recent: None,
            minutes: start_day,
            tail: vec![],
            file_failed: false,
            abort_gen: self.abort.load(Ordering::SeqCst),
        };
        t.need_hour = t.spec.timeframes.contains(&3600) || !t.derived_tfs.is_empty();
        // once what is queued is written (a change just saved, the last turn's pages)
        self.store.wait().await;
        if !self.active(market) {
            return false;
        }
        t.hours = parse_day(&self.store.meta(&key("hours", market))).unwrap_or(t.start_day - Duration::days(1));
        t.recent = parse_day(&self.store.meta(&key("recent", market)));
        t.minutes = parse_day(&self.store.meta(&key("minutes", market))).unwrap_or(t.start_day - Duration::days(1));
        // a timeframe made from the stored hours but still empty (just added): made from them now, nothing to download
        if t.need_hour && self.store.state(market, 3600).count > 0 {
            for &tf in &t.derived_tfs {
                if self.store.state(market, tf).count == 0 {
                    // every stored hour since 2003 (~140k rows) read and folded: not on an async worker's time
                    off_worker(|| {
                        let hours = self.store.range(market, 3600, 0, i64::MAX, -1);
                        let until = hours.last().map(|h| h.t + 3600).unwrap_or(0);
                        let agg = aggregate(&hours, tf, until);
                        if !agg.is_empty() {
                            let _ = self.store.add(market, tf, agg);
                        }
                    });
                }
            }
        }
        t.tail = self.store.last(market, 3600, 8 * 24);
        let more = self.phase_hours(&mut t).await;
        self.hold_hours(&t, false).await;
        more
    }

    async fn hold_hours(&self, t: &Turn, on: bool) {
        let tfs: Vec<i32> = t.spec.timeframes.iter().copied().filter(|&x| x >= 3600).collect();
        if on {
            for tf in tfs {
                self.store.set_backfilling(&t.market, tf, true);
            }
            return;
        }
        // once the hours queued so far are written: the computation then sees them all
        self.store.wait().await;
        for tf in tfs {
            self.store.set_backfilling(&t.market, tf, false);
        }
    }

    async fn phase_hours(&self, t: &mut Turn) -> bool {
        self.st.lock().phase_tfs = t.spec.timeframes.iter().copied().filter(|&x| x >= 3600).collect();
        if !t.need_hour {
            t.hours_done = true;
            t.recent_done = true;
            return self.phase_minutes(t).await;
        }
        let m = t.market.clone();
        // the hours deleted (1h added back, an earlier first day): from the first day again
        if self.store.state(&m, 3600).count == 0 && t.hours >= t.start_day {
            t.hours = t.start_day - Duration::days(1);
            t.recent = None;
            self.store.set_meta(&key("hours", &m), &iso(t.hours)).await;
            self.store.set_meta(&key("recent", &m), "").await;
        }
        // an earlier first day: the monthly files are read again from it, each one before the stored hours; their
        // indicators wait until the hours have caught up
        let behind = t.spec.timeframes.iter().filter(|&&tf| tf >= 3600).any(|&tf| {
            let s = self.store.state(&m, tf);
            s.count > 0 && day_of(s.last) > add_months(t.hours, 3)
        });
        self.hold_hours(t, behind).await;
        let today = day_of(self.now() / 1000);
        let last_month_end = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap() - Duration::days(1);
        let mut files: Vec<File> = vec![];
        let next = t.hours + Duration::days(1);
        let mut ms = NaiveDate::from_ymd_opt(next.year(), next.month(), 1).unwrap();
        while ms <= last_month_end && (files.len() as i32) < t.budget {
            let me = add_months(ms, 1) - Duration::days(1);
            if let Some(r) = t.recent {
                if me <= r {
                    // its days were read one by one already
                    if me > t.hours {
                        t.hours = me;
                        self.store.set_meta(&key("hours", &m), &iso(me)).await;
                    }
                    ms = add_months(ms, 1);
                    continue;
                }
            }
            files.push(File { url: hours_url(t.inst.symbol, ms.year(), ms.month()), start: day_start(ms), day: me });
            ms = add_months(ms, 1);
        }
        if files.is_empty() {
            t.hours_done = true;
            self.hold_hours(t, false).await;
            return self.phase_recent(t).await;
        }
        let reaches_end = files.last().unwrap().day == last_month_end;
        t.budget -= files.len() as i32;
        let failed = self
            .fetch_ordered(t, files, |me, t, f, status, body| {
                let m = t.market.clone();
                if status == 404 {
                    // a month Dukascopy has no file for: before its history, or not published yet
                    if f.day < add_months(last_month_end, -2) {
                        t.hours = f.day;
                        let _ = me.store.set_meta(&key("hours", &m), &iso(f.day));
                        return true;
                    }
                    t.hours_done = true;
                    return false;
                }
                let bars = match parse(body, f.start, t.inst.point) {
                    Ok(b) => b,
                    Err(e) => {
                        me.st.lock().errors.insert(m.clone(), e);
                        t.file_failed = true;
                        return false;
                    }
                };
                me.set_status(trf("data", "%1: hours of %2 (Dukascopy's monthly files)", &[t.inst.symbol, &f.day.format("%Y-%m").to_string()]));
                off_worker(|| me.write_hours(t, &bars, day_start(f.day + Duration::days(1))));
                t.hours = f.day;
                let _ = me.store.set_meta(&key("hours", &m), &iso(f.day));
                *me.st.lock().files.entry(m).or_insert(0) += 1;
                true
            })
            .await;
        if failed {
            return false;
        }
        if !t.hours_done && !reaches_end {
            return true; // more months: the next pair's turn first
        }
        t.hours_done = true;
        self.hold_hours(t, false).await;
        self.phase_recent(t).await
    }

    async fn phase_recent(&self, t: &mut Turn) -> bool {
        let mut from = t.hours;
        if let Some(r) = t.recent {
            if r > from {
                from = r;
            }
        }
        let mut files: Vec<File> = vec![];
        let mut d = (from + Duration::days(1)).max(t.start_day);
        while d <= t.yesterday && (files.len() as i32) < t.budget.max(40) {
            if !saturday(d) {
                files.push(File { url: minutes_url(t.inst.symbol, d), start: day_start(d), day: d });
            }
            d += Duration::days(1);
        }
        if files.is_empty() {
            t.recent_done = true;
            return self.phase_minutes(t).await;
        }
        let last_needed = if saturday(t.yesterday) { t.yesterday - Duration::days(1) } else { t.yesterday };
        let reaches_end = files.last().unwrap().day >= last_needed;
        t.budget -= files.len() as i32;
        let failed = self
            .fetch_ordered(t, files, |me, t, f, status, body| {
                let m = t.market.clone();
                if status == 404 {
                    if f.day < t.yesterday - Duration::days(3) {
                        t.recent = Some(f.day);
                        let _ = me.store.set_meta(&key("recent", &m), &iso(f.day));
                        return true;
                    }
                    t.unpublished = true; // not published yet: the next check
                    return false;
                }
                let minutes = match parse(body, f.start, t.inst.point) {
                    Ok(b) => b,
                    Err(e) => {
                        me.st.lock().errors.insert(m.clone(), e);
                        t.file_failed = true;
                        return false;
                    }
                };
                me.set_status(trf("data", "%1: hours of %2 (Dukascopy's minute files)", &[t.inst.symbol, &iso(f.day)]));
                let end = day_start(f.day + Duration::days(1));
                off_worker(|| me.write_hours(t, &aggregate(&minutes, 3600, end), end));
                t.recent = Some(f.day);
                let _ = me.store.set_meta(&key("recent", &m), &iso(f.day));
                *me.st.lock().files.entry(m).or_insert(0) += 1;
                true
            })
            .await;
        if failed {
            return false;
        }
        t.recent_done = reaches_end && !t.unpublished;
        t.unpublished = false;
        self.phase_minutes(t).await
    }

    async fn phase_minutes(&self, t: &mut Turn) -> bool {
        loop {
            self.st.lock().phase_tfs = t.minute_tfs.clone();
            let m = t.market.clone();
            // the hours are up to date: their history is whole, and their holes (holidays) are known
            let scan_h = t.need_hour && t.hours_done && t.recent_done && self.st.lock().scanned.insert(format!("{m}|h"));
            if scan_h {
                for tf in t.spec.timeframes.clone() {
                    if tf >= 3600 {
                        self.store.set_history_done(&m, tf).await;
                        self.store.scan_gaps(&m, tf).await;
                    }
                }
                super::store::notify_ui("progress", "", 0);
            }
            if t.minute_tfs.is_empty() || t.budget <= 0 {
                return !t.minute_tfs.is_empty() && t.budget <= 0;
            }
            let emptied = t.minute_tfs.iter().any(|&tf| self.store.state(&m, tf).count == 0);
            if emptied && t.minutes >= t.start_day {
                // a minute timeframe added (or deleted): its history from the first day
                t.minutes = t.start_day - Duration::days(1);
                self.store.set_meta(&key("minutes", &m), &iso(t.minutes)).await;
                self.st.lock().scanned.remove(&format!("{m}|m"));
            }
            let mut files: Vec<File> = vec![];
            let mut d = t.minutes + Duration::days(1);
            while d <= t.yesterday && (files.len() as i32) < t.budget {
                if !saturday(d) {
                    files.push(File { url: minutes_url(t.inst.symbol, d), start: day_start(d), day: d });
                }
                d += Duration::days(1);
            }
            if files.is_empty() {
                if self.st.lock().scanned.insert(format!("{m}|m")) {
                    for tf in t.minute_tfs.clone() {
                        self.store.set_history_done(&m, tf).await;
                        self.store.scan_gaps(&m, tf).await;
                    }
                    super::store::notify_ui("progress", "", 0);
                }
                return false;
            }
            let last_needed = if saturday(t.yesterday) { t.yesterday - Duration::days(1) } else { t.yesterday };
            let reaches_end = files.last().unwrap().day >= last_needed;
            t.budget -= files.len() as i32;
            let failed = self
                .fetch_ordered(t, files, |me, t, f, status, body| {
                    let m = t.market.clone();
                    if status == 404 {
                        if f.day < t.yesterday - Duration::days(3) {
                            t.minutes = f.day;
                            let _ = me.store.set_meta(&key("minutes", &m), &iso(f.day));
                            return true;
                        }
                        t.unpublished = true;
                        return false;
                    }
                    let minutes = match parse(body, f.start, t.inst.point) {
                        Ok(b) => b,
                        Err(e) => {
                            me.st.lock().errors.insert(m.clone(), e);
                            t.file_failed = true;
                            return false;
                        }
                    };
                    me.set_status(trf("data", "%1: minutes of %2 (Dukascopy's minute files)", &[t.inst.symbol, &iso(f.day)]));
                    let end = day_start(f.day + Duration::days(1));
                    for &tf in &t.minute_tfs {
                        let bars = if tf == 60 { minutes.clone() } else { aggregate(&minutes, tf, end) };
                        if !bars.is_empty() {
                            let _ = me.store.add(&m, tf, bars);
                        }
                    }
                    t.minutes = f.day;
                    let _ = me.store.set_meta(&key("minutes", &m), &iso(f.day));
                    *me.st.lock().files.entry(m).or_insert(0) += 1;
                    true
                })
                .await;
            if failed || t.unpublished {
                return false;
            }
            if !reaches_end {
                return true;
            }
            // up to date: the history is whole, its holes are looked for (the next loop)
        }
    }

    /// hours → the store, and the 4h, 1D, 1W bars they complete (from the turn's last stored hours and these)
    fn write_hours(&self, t: &mut Turn, hours: &[Kline], covered_until: i64) {
        if hours.is_empty() {
            return;
        }
        let market = t.market.clone();
        if t.spec.timeframes.contains(&3600) {
            let _ = self.store.add(&market, 3600, hours.to_vec());
        }
        let first = hours[0].t;
        // the tail must be the week right before these hours: after a jump it is read from the store
        if !t.derived_tfs.is_empty() && (t.tail.is_empty() || t.tail.last().unwrap().t >= first || t.tail.last().unwrap().t < first - 8 * 86400) {
            self.store.wait_blocking();
            t.tail = self.store.range(&market, 3600, first - 8 * 86400, first - 1, -1);
        }
        let mut all = t.tail.clone();
        for k in hours {
            if all.last().map(|l| k.t > l.t).unwrap_or(true) {
                all.push(*k);
            }
        }
        for &tf in &t.derived_tfs {
            let first = bucket_start(hours[0].t, tf);
            let bars: Vec<Kline> = aggregate(&all, tf, covered_until).into_iter().filter(|k| k.t >= first).collect();
            if !bars.is_empty() {
                let _ = self.store.add(&market, tf, bars);
            }
        }
        let n = all.len();
        t.tail = all[n.saturating_sub(8 * 24)..].to_vec();
    }

    /// fetches files in order (up to six on the way, net paces Dukascopy's few at once), hands each answer in order to
    /// use() (false: stop here); true when the turn ends as failed (a file still did not come after the retries, a
    /// refusal, paused or changed meanwhile)
    async fn fetch_ordered(&self, t: &mut Turn, files: Vec<File>, mut use_: impl FnMut(&Self, &mut Turn, &File, u16, &[u8]) -> bool) -> bool {
        let fetch = self.fetch.lock().clone();
        let (retry, _) = self.retry.lock().clone();
        let m = t.market.clone();
        let mut inflight = FuturesUnordered::new();
        let mut got: BTreeMap<usize, (u16, Vec<u8>)> = BTreeMap::new();
        let mut tries: HashMap<usize, usize> = HashMap::new();
        let (mut issued, mut used) = (0usize, 0usize);
        let issue = |i: usize, delay: u64| {
            let f = fetch.clone();
            let url = files[i].url.clone();
            async move {
                if delay > 0 {
                    tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
                }
                let (s, b, e) = f(url).await;
                (i, s, b, e)
            }
        };
        loop {
            if !self.alive(t) {
                return true; // paused, settings changed, closing: nothing more is written (no error: not retried)
            }
            while let Some((s, b)) = got.remove(&used) {
                let before = self.st.lock().errors.contains_key(&m);
                if !use_(self, t, &files[used], s, &b) {
                    return t.file_failed; // stopped, or a file unreadable
                }
                if !before || s == 200 {
                    self.st.lock().errors.remove(&m); // a file came: the last failure is over
                }
                used += 1;
            }
            if used == files.len() {
                self.st.lock().errors.remove(&m);
                return false;
            }
            while issued < files.len() && issued - used < 6 {
                inflight.push(issue(issued, 0));
                issued += 1;
            }
            let next = tokio::select! {
                r = inflight.next() => r,
                _ = tokio::time::sleep(std::time::Duration::from_millis(250)) => continue,
            };
            let Some((i, status, body, err)) = next else { continue };
            if !self.alive(t) {
                return true;
            }
            if status != 0 && status != 200 && status != 404 && status != 429 && status < 500 {
                // 403 …: not a file, not retried
                self.st.lock().errors.insert(m.clone(), format!("HTTP {status}"));
                return true;
            }
            let retry_it = status == 0 || status == 429 || status >= 500;
            if retry_it {
                let n = tries.entry(i).or_insert(0);
                *n += 1;
                if *n <= retry.len() {
                    inflight.push(issue(i, retry[*n - 1]));
                    continue;
                }
                self.st.lock().errors.insert(
                    m.clone(),
                    if status != 0 { format!("HTTP {status}") } else if err.is_empty() { tr("data", "no answer") } else { err },
                );
                return true;
            }
            got.insert(i, (if status == 200 { 200 } else { status }, body));
        }
    }

    pub fn progress(&self) -> Vec<Progress> {
        let mut out = vec![];
        for m in self.recorded() {
            let spec = spec_from_json(&self.store.pair_spec(&m));
            for tf in timeframes() {
                if !spec.timeframes.contains(&tf.seconds) {
                    continue;
                }
                let s = self.st.lock();
                out.push(Progress {
                    market: m.clone(),
                    tf: tf.name.into(),
                    seconds: tf.seconds,
                    state: self.store.state(&m, tf.seconds),
                    running: s.running && s.current == m && s.phase_tfs.contains(&tf.seconds),
                    paused: self.store.is_paused(&m),
                    cancelled: self.store.cancelled(&m),
                    queued: s.queue.contains(&m),
                    pages_done: s.files.get(&m).copied().unwrap_or(0),
                    error: s.errors.get(&m).cloned().unwrap_or_default(),
                    ..Default::default()
                });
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

/// Runs blocking work (a wait for the store's writer, a long read) from async code without holding up an async worker:
/// on the multi-thread runtime its other tasks move to other workers meanwhile (block_in_place); elsewhere it just runs.
fn off_worker<R>(f: impl FnOnce() -> R) -> R {
    match tokio::runtime::Handle::try_current() {
        Ok(h) if h.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread => tokio::task::block_in_place(f),
        _ => f(),
    }
}
