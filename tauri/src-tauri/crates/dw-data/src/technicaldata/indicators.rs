//! The key indicators of every stored bar, computed by Charts' engine (dw_charts::core::ind) and no other (user's rule:
//! one engine, the same values as the charts), stored in technical-data.sqlite's ind table, one column a value. Port of
//! src/technicaldata/TechnicalDataIndicators.
//!
//! Over the whole history of each timeframe, as if computed on all of it at once, in pieces that fit in memory: each
//! piece is computed from OVERLAP bars before its first one, the OBV (a running sum from the first bar) is carried over
//! from the bar before the piece, and a VWAP restarts every day, inside the overlap.
//!   - New bars: only the bars after the last computed one (and from a hole the collector filled, if older).
//!   - New definitions (another column, setting, start): the pair's version changes (version_of), its series are
//!     computed again, each row written over.
//!   - warm = 1 for the first WARMUP bars of a series: long averages are not settled yet.
//!   - VWAP only on intraday timeframes: empty on 1D and 1W.
use super::spec::{columns_of, spec_from_json, version_of, warmup_of};
use super::store::{Store, StoreEvent};
use super::types::{tf_name, IndRow, Kline};
use dw_charts::core::ind;
use dw_charts::core::{Bar, Params};
use dw_core::i18n::trf;
use parking_lot::Mutex;
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

pub const OVERLAP: i32 = 5000;
/// bars: three times the longest period (200); a pair with longer ones has more (warmup_of)
pub const WARMUP: i32 = 600;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct IndColumn {
    /// column, e.g. "bb_upper"
    pub name: String,
    /// Charts indicator, e.g. "bb"
    pub id: String,
    pub params: Params,
    /// its output key, e.g. "upper"
    pub output: String,
    pub intraday_only: bool,
    /// a running sum from the first bar (OBV): carried over from the bar before a piece
    pub running: bool,
    /// stored on these timeframes only (empty = all)
    pub tfs: Vec<i32>,
}
impl IndColumn {
    pub fn applies_to(&self, tf: i32) -> bool {
        !(self.intraday_only && tf >= 86400) && (self.tfs.is_empty() || self.tfs.contains(&tf))
    }
}

/// BTCUSDT's 23 columns (the default pair); each pair has its own (columns_of)
pub fn indicator_columns() -> &'static [IndColumn] {
    static C: OnceLock<Vec<IndColumn>> = OnceLock::new();
    C.get_or_init(|| {
        let c = |name: &str, id: &str, params: serde_json::Value, output: &str, intraday: bool| IndColumn {
            name: name.into(),
            id: id.into(),
            params: params.as_object().cloned().unwrap_or_default(),
            output: output.into(),
            intraday_only: intraday,
            running: false,
            tfs: vec![],
        };
        vec![
            c("sma20", "sma", json!({"length": 20}), "value", false),
            c("sma50", "sma", json!({"length": 50}), "value", false),
            c("sma200", "sma", json!({"length": 200}), "value", false),
            c("ema20", "ema", json!({"length": 20}), "value", false),
            c("ema50", "ema", json!({"length": 50}), "value", false),
            c("ema200", "ema", json!({"length": 200}), "value", false),
            c("bb_upper", "bb", json!({"length": 20, "mult": 2}), "upper", false),
            c("bb_basis", "bb", json!({"length": 20, "mult": 2}), "basis", false),
            c("bb_lower", "bb", json!({"length": 20, "mult": 2}), "lower", false),
            c("bb_pb", "bbpb", json!({"length": 20, "mult": 2}), "value", false),
            c("bb_width", "bbw", json!({"length": 20, "mult": 2}), "value", false),
            c("rsi14", "rsi", json!({"length": 14}), "value", false),
            c("macd", "macd", json!({"fast": 12, "slow": 26, "signal": 9}), "macd", false),
            c("macd_signal", "macd", json!({"fast": 12, "slow": 26, "signal": 9}), "signal", false),
            c("macd_hist", "macd", json!({"fast": 12, "slow": 26, "signal": 9}), "hist", false),
            c("atr14", "atr", json!({"length": 14}), "value", false),
            c("di_plus", "dmi", json!({"diLength": 14, "adxSmoothing": 14}), "plus", false),
            c("di_minus", "dmi", json!({"diLength": 14, "adxSmoothing": 14}), "minus", false),
            c("adx14", "dmi", json!({"diLength": 14, "adxSmoothing": 14}), "adx", false),
            c("stoch_k", "stoch", json!({"k": 14, "smoothK": 1, "d": 3}), "k", false),
            c("stoch_d", "stoch", json!({"k": 14, "smoothK": 1, "d": 3}), "d", false),
            c("obv", "obv", json!({}), "value", false),
            c("vwap", "vwap", json!({"source": "hlc3", "anchor": "day"}), "value", true),
        ]
    })
}
pub fn indicator_column_names() -> Vec<String> {
    indicator_columns().iter().map(|c| c.name.clone()).collect()
}
/// changes with the columns' definitions
pub fn indicator_version() -> String {
    version_of(&super::spec::default_spec())
}

fn report_failure(key: &str, why: &str) {
    static TOLD: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    if TOLD.get_or_init(Default::default).lock().insert(key.to_string()) {
        log::warn!("technicaldata: indicator {key} failed, its columns are stored empty: {why}");
    }
}

/// Computes the columns on bars [0, n) and returns the rows of bars [from, n); carried = the stored values of bar
/// from - 1, one per column (only running sums use theirs; NaN when from is 0 or unknown). Pure.
pub fn compute_rows(bars: &[Kline], from: usize, tf: i32, series_first: i64, cols: &[IndColumn], carried: &[f64], warmup: i32) -> Vec<IndRow> {
    let n = bars.len();
    if from >= n {
        return vec![];
    }
    let cb: Vec<Bar> = bars.iter().map(|k| Bar { time: k.t, open: k.o, high: k.h, low: k.l, close: k.c, volume: k.v }).collect();
    // one computation per indicator and settings (bb gives three columns)
    let mut done: HashMap<String, ind::IndResult> = HashMap::new();
    let mut series: Vec<Vec<f64>> = vec![vec![]; cols.len()];
    for (i, c) in cols.iter().enumerate() {
        if !c.applies_to(tf) {
            continue;
        }
        let key = format!("{}{}", c.id, serde_json::to_string(&c.params).unwrap_or_default());
        if !done.contains_key(&key) {
            let r = match ind::compute(&c.id, &cb, &c.params) {
                Ok(r) => r,
                Err(e) => {
                    report_failure(&key, &e.to_string());
                    ind::IndResult::default()
                }
            };
            done.insert(key.clone(), r);
        }
        series[i] = done[&key].value(&c.output);
    }
    // a running sum (OBV) starts from the first bar computed: carried over from the bar before this piece
    let mut shift = vec![0.0; cols.len()];
    for (i, c) in cols.iter().enumerate() {
        if c.running && from > 0 && i < carried.len() && carried[i].is_finite() && series[i].len() >= from && series[i][from - 1].is_finite() {
            shift[i] = carried[i] - series[i][from - 1];
        }
    }
    let warm_end = series_first + warmup as i64 * tf as i64;
    let mut out = Vec::with_capacity(n - from);
    for b in from..n {
        let t = bars[b].t;
        let v: Vec<f64> = (0..cols.len())
            .map(|i| {
                let x = series[i].get(b).copied().unwrap_or(f64::NAN);
                if x.is_finite() {
                    x + shift[i]
                } else {
                    x
                }
            })
            .collect();
        out.push(IndRow { t, warm: t < warm_end, v });
    }
    out
}

// ------------------------------------------------------------------------------------------------ engine
#[derive(Clone)]
struct Job {
    market: String,
    tf: i32,
    from: i64,
}

/// Follows the store: computes what is missing, then each new bar. One job at a time on a worker thread.
pub struct Indicators {
    store: &'static Store,
    markets: Mutex<Vec<String>>,
    tfs: Mutex<Vec<i32>>,
    piece: Mutex<usize>,
    overlap: Mutex<usize>,
    debounce_ms: Mutex<u64>,
    queue: Mutex<Vec<Job>>,
    pending: Mutex<HashMap<String, i64>>,
    held: Mutex<HashMap<String, i64>>,
    running: AtomicBool,
    started: AtomicBool,
    stopping: AtomicBool,
    debouncing: AtomicBool,
    status: Mutex<String>,
    idle: tokio::sync::Notify,
}

impl Indicators {
    pub fn new(store: &'static Store) -> Arc<Indicators> {
        Arc::new(Indicators {
            store,
            markets: Mutex::new(vec![]),
            tfs: Mutex::new(super::types::all_tfs()),
            piece: Mutex::new(200_000),
            overlap: Mutex::new(OVERLAP as usize),
            debounce_ms: Mutex::new(2000),
            queue: Mutex::new(vec![]),
            pending: Mutex::new(HashMap::new()),
            held: Mutex::new(HashMap::new()),
            running: AtomicBool::new(false),
            started: AtomicBool::new(false),
            stopping: AtomicBool::new(false),
            debouncing: AtomicBool::new(false),
            status: Mutex::new(String::new()),
            idle: tokio::sync::Notify::new(),
        })
    }
    pub fn set_markets(&self, m: Vec<String>) {
        *self.markets.lock() = m;
    }
    pub fn set_timeframes(&self, t: Vec<i32>) {
        *self.tfs.lock() = t;
    }
    pub fn set_piece(&self, n: usize) {
        *self.piece.lock() = n;
    }
    pub fn set_overlap(&self, n: usize) {
        *self.overlap.lock() = n;
    }
    pub fn set_debounce(&self, ms: u64) {
        *self.debounce_ms.lock() = ms;
    }
    pub fn status(&self) -> String {
        self.status.lock().clone()
    }
    pub fn started(&self) -> bool {
        self.started.load(Ordering::SeqCst)
    }
    pub fn busy(&self) -> bool {
        self.running.load(Ordering::SeqCst) || !self.queue.lock().is_empty() || self.debouncing.load(Ordering::SeqCst)
    }
    /// Waits until nothing is queued or running (tests), up to ms.
    pub async fn wait_idle(&self, ms: u64) -> bool {
        let t0 = std::time::Instant::now();
        loop {
            if !self.busy() {
                // a store event may still be on its way: settle once more
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                if !self.busy() {
                    self.store.wait().await;
                    return true;
                }
            }
            if t0.elapsed().as_millis() as u64 > ms {
                return false;
            }
            tokio::select! {
                _ = self.idle.notified() => {}
                _ = tokio::time::sleep(std::time::Duration::from_millis(50)) => {}
            }
        }
    }
    fn markets_list(&self) -> Vec<String> {
        let m = self.markets.lock().clone();
        if m.is_empty() {
            self.store.pairs()
        } else {
            m
        }
    }
    fn timeframes_of(&self, market: &str) -> Vec<i32> {
        let spec = spec_from_json(&self.store.pair_spec(market));
        let tfs = self.tfs.lock().clone();
        spec.timeframes.into_iter().filter(|t| tfs.contains(t)).collect()
    }

    pub fn start(self: &Arc<Self>) {
        if self.started.swap(true, Ordering::SeqCst) {
            return;
        }
        let mut rx = self.store.subscribe();
        let me = self.clone();
        tokio::spawn(async move {
            loop {
                let ev = match rx.recv().await {
                    Ok(e) => e,
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                };
                if me.stopping.load(Ordering::SeqCst) {
                    break;
                }
                match ev {
                    StoreEvent::Changed { market, tf, from } => {
                        if !me.markets_list().contains(&market) && !me.markets.lock().is_empty() {
                            continue;
                        }
                        // a first day moved earlier, its bars still coming page after page: kept until the backfill ends
                        if me.store.backfilling(&market, tf) {
                            let mut held = me.held.lock();
                            let h = held.entry(format!("{market}|{tf}")).or_insert(0);
                            *h = if *h > 0 { (*h).min(from) } else { from };
                            continue;
                        }
                        let s = me.store.ind_state(&market, tf);
                        me.schedule(&market, tf, if s.count > 0 && from <= s.last { from } else { 0 });
                    }
                    StoreEvent::BackfillDone { market, tf } => {
                        let from = me.held.lock().remove(&format!("{market}|{tf}")).unwrap_or(0);
                        if from <= 0 {
                            continue;
                        }
                        let s = me.store.ind_state(&market, tf);
                        me.schedule(&market, tf, if s.count > 0 && from <= s.last { from } else { 0 });
                    }
                    StoreEvent::PairsChanged(market) => {
                        for tf in me.timeframes_of(&market) {
                            me.schedule(&market, tf, 0);
                        }
                    }
                    _ => {}
                }
            }
        });
        for m in self.markets_list() {
            for tf in self.timeframes_of(&m) {
                self.schedule(&m, tf, 0);
            }
        }
    }

    /// from: an older bar changed (0 = after the last)
    pub fn schedule(self: &Arc<Self>, market: &str, tf: i32, from: i64) {
        {
            let mut p = self.pending.lock();
            let k = format!("{market}|{tf}");
            match p.get(&k).copied() {
                None => {
                    p.insert(k, from);
                }
                Some(v) => {
                    if from > 0 {
                        p.insert(k, if v > 0 { v.min(from) } else { from });
                    }
                }
            }
        }
        // after the first change, not the last: the collector writes a page every ~0.3 s for half an hour
        if !self.debouncing.swap(true, Ordering::SeqCst) {
            let me = self.clone();
            let ms = *self.debounce_ms.lock();
            tokio::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
                let pending: Vec<(String, i64)> = me.pending.lock().drain().collect();
                {
                    let mut q = me.queue.lock();
                    for (k, from) in pending {
                        let (market, tf) = k.rsplit_once('|').unwrap();
                        let tf: i32 = tf.parse().unwrap_or(0);
                        let mut merged = false;
                        for j in q.iter_mut() {
                            if j.market == market && j.tf == tf {
                                if from > 0 {
                                    j.from = if j.from > 0 { j.from.min(from) } else { from };
                                }
                                merged = true;
                            }
                        }
                        if !merged {
                            q.push(Job { market: market.to_string(), tf, from });
                        }
                    }
                }
                me.debouncing.store(false, Ordering::SeqCst);
                super::store::notify_ui("progress", "", 0);
                me.next();
            });
        }
    }

    /// Deepwater closing: nothing new starts, the computation running stops after its piece.
    pub fn shutdown(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        self.queue.lock().clear();
    }

    /// [`Self::shutdown`], then waits (at most `max`) for the piece being computed to be written (the Qt app's
    /// shutdown(20000) at quit).
    pub fn shutdown_wait(&self, max: std::time::Duration) {
        self.shutdown();
        let until = std::time::Instant::now() + max;
        while self.running.load(Ordering::SeqCst) && std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    fn next(self: &Arc<Self>) {
        if self.running.load(Ordering::SeqCst) || self.stopping.load(Ordering::SeqCst) {
            return;
        }
        let job = {
            let mut q = self.queue.lock();
            if q.is_empty() {
                None
            } else {
                Some(q.remove(0))
            }
        };
        let Some(j) = job else {
            self.status.lock().clear();
            super::store::notify_ui("progress", "", 0);
            self.idle.notify_waiters();
            return;
        };
        self.running.store(true, Ordering::SeqCst);
        let me = self.clone();
        let rt = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            me.run(&j);
            me.running.store(false, Ordering::SeqCst);
            super::store::notify_ui("progress", "", 0);
            let me2 = me.clone();
            // back on the runtime for the next one
            rt.spawn(async move { me2.next() });
        });
    }

    fn run(&self, j: &Job) {
        // the generation first: a cancel or new settings after this point drops what is computed from what is read here
        let gen = self.store.generation(&j.market);
        self.store.wait_blocking(); // the bars and rows queued so far are written
        let spec = spec_from_json(&self.store.pair_spec(&j.market));
        if !spec.timeframes.contains(&j.tf) {
            return;
        }
        let bars = self.store.state(&j.market, j.tf);
        if bars.count == 0 {
            return;
        }
        let ind_state = self.store.ind_state(&j.market, j.tf);
        let cols = columns_of(&spec);
        if cols.is_empty() {
            // no indicator kept: the old rows go
            if ind_state.count > 0 {
                self.store.clear_indicators(&j.market, j.tf);
            }
            self.store.wait_blocking();
            return;
        }
        let version = version_of(&spec);
        let warmup = warmup_of(&spec);
        let mut replace = ind_state.version != version || ind_state.count == 0;
        let mut start = if replace { bars.first } else { ind_state.last + j.tf as i64 };
        if !replace && j.from > 0 && j.from <= ind_state.last {
            start = j.from; // a hole filled in the past
        }
        if start > bars.last {
            return;
        }
        let names: Vec<String> = cols.iter().map(|c| c.name.clone()).collect();
        let any_running = cols.iter().any(|c| c.running);
        let mut carried: Vec<f64> = vec![];
        let mut carried_at = 0i64;
        let tf_n = tf_name(j.tf);
        let piece = *self.piece.lock();
        let overlap = *self.overlap.lock();
        loop {
            if self.stopping.load(Ordering::SeqCst) {
                break;
            }
            let after = self.store.range(&j.market, j.tf, start, i64::MAX, piece as i64);
            if after.is_empty() {
                break;
            }
            let before = self.store.before(&j.market, j.tf, start, overlap as i64);
            let mut all = before.clone();
            all.extend_from_slice(&after);
            let mut prev = vec![f64::NAN; cols.len()];
            if !before.is_empty() && any_running {
                let prev_t = before.last().unwrap().t;
                if carried_at == prev_t {
                    prev = carried.clone();
                } else if !replace {
                    // the stored row, of the same definitions
                    if let Some(r) = self.store.indicators(&j.market, j.tf, prev_t, prev_t, -1).into_iter().next() {
                        prev = r.v;
                    }
                }
            }
            let rows = compute_rows(&all, before.len(), j.tf, bars.first, &cols, &prev, warmup);
            if let Some(l) = rows.last() {
                carried = l.v.clone();
                carried_at = l.t;
            }
            let _ = self.store.add_indicators(&j.market, j.tf, names.clone(), rows, version.clone(), replace, gen);
            // one piece in flight at most
            self.store.wait_blocking();
            if self.store.generation(&j.market) != gen {
                break; // changed meanwhile: computed again from the new state
            }
            replace = false;
            let last_t = after.last().unwrap().t;
            *self.status.lock() = trf(
                "data",
                "Indicators %1 %2: up to %3",
                &[&j.market, &tf_n, &chrono::DateTime::from_timestamp(last_t, 0).unwrap_or_default().format("%Y-%m-%d %H:%M").to_string()],
            );
            super::store::notify_ui("progress", "", 0);
            if after.len() < piece {
                break;
            }
            start = last_t + j.tf as i64;
        }
        self.store.wait_blocking();
    }
}

