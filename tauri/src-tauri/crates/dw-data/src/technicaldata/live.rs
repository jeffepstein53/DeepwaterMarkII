//! Data › Technical data, the live book (port of src/technicaldata/LiveBook + LiveFootprint): for every Binance pair whose
//! settings ask for it (PairSpec::live_book), the executed trades of its spot market and of its USD-M perpetual are kept
//! in memory while Deepwater runs (Charts' trade streams, never written to disk — user's rule 2026-11-20), folded every
//! 30 s into 1-minute footprints on the basis-point levels of the stored history (footprint.rs's DayBuilder: the same
//! minutes Binance's archive of that day will give), the last 48 hours kept: the bars of today the daily archives
//! publish only tomorrow. Only whole minutes the tape covers without a hole count.
//!
//! Not ported yet: the live order book bands (Charts' DepthStream has no Rust port in dw-charts): `stream_bands` says so.
use super::footprint::{self as fp, AggTrade, DayBuilder, Minute};
use super::spec::spec_from_json;
use super::store::{Store, StoreEvent};
use super::types::binance_symbol;
use dw_charts::core::flow::ticks::TickScale;
use dw_charts::core::flow::trades::{Side, Trade, TradeTape};
use dw_charts::data::flow::{self as cflow, FlowMarket, Venue};
use parking_lot::Mutex;
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

pub const KEPT: i64 = 48 * 3600;

#[derive(Clone, Debug, Default)]
pub struct LiveFootprint {
    /// by open time (Unix s); minutes with trades
    pub minutes: BTreeMap<i64, Minute>,
    /// whole minutes known, [from, to), ascending, disjoint
    pub covered: Vec<(i64, i64)>,
}
impl LiveFootprint {
    /// every minute of [from, to)
    pub fn covers(&self, from: i64, to: i64) -> bool {
        self.covered.iter().any(|x| x.0 <= from && to <= x.1)
    }
}
/// what the last fold saw
#[derive(Clone, Copy, Debug)]
pub struct LiveFold {
    pub first_id: i64,
    pub missing: i64,
    pub last_to: i64,
}
impl Default for LiveFold {
    fn default() -> Self {
        LiveFold { first_id: -1, missing: 0, last_to: 0 }
    }
}

fn floor_div(a: i64, b: i64) -> i64 {
    a.div_euclid(b)
}
fn add_span(s: &mut Vec<(i64, i64)>, a: i64, b: i64) {
    if b <= a {
        return;
    }
    s.push((a, b));
    s.sort();
    let mut out: Vec<(i64, i64)> = vec![];
    for x in s.iter() {
        match out.last_mut() {
            Some(l) if x.0 <= l.1 => l.1 = l.1.max(x.1),
            _ => out.push(*x),
        }
    }
    *s = out;
}
fn cut_span(s: &mut Vec<(i64, i64)>, a: i64, b: i64) {
    if b <= a {
        return;
    }
    let mut out = vec![];
    for x in s.iter() {
        if x.1 <= a || x.0 >= b {
            out.push(*x);
            continue;
        }
        if x.0 < a {
            out.push((x.0, a));
        }
        if x.1 > b {
            out.push((b, x.1));
        }
    }
    *s = out;
}

/// Folds the tape's whole minutes into f: only those after the last fold, unless older trades came in since (history
/// pages, a hole filled); then drops what is older than now_sec − KEPT. Pure.
pub fn fold_trades(tape: &TradeTape, ticks: &TickScale, f: &mut LiveFootprint, st: &mut LiveFold, now_sec: i64) {
    if !tape.is_empty() && ticks.valid() {
        let front_s = floor_div(tape.front().time_ms, 1000);
        let back_s = floor_div(tape.back().time_ms, 1000);
        let from = front_s - (front_s - floor_div(front_s, 60) * 60) + 60; // the first trade's minute may be partial
        let to = floor_div(back_s, 60) * 60; // the last trade's minute is still open
        // only the minutes after the last fold, unless older trades came in since
        let mut start = from;
        if st.first_id >= 0 && tape.first_id() >= st.first_id && tape.missing() == st.missing && st.last_to > from {
            start = from.max(st.last_to);
        }
        if to > start {
            let mut built: Vec<Minute> = vec![];
            let mut day: Option<DayBuilder> = None;
            let mut day_start = 0i64;
            let mut i = tape.lower_bound_time(start * 1000);
            while i < tape.len() {
                let t = tape.get(i);
                i += 1;
                if t.time_ms >= to * 1000 {
                    break;
                }
                if t.side != Side::Buy && t.side != Side::Sell {
                    continue;
                }
                let d = floor_div(floor_div(t.time_ms, 1000), 86400) * 86400;
                if day.is_none() || d != day_start {
                    if let Some(b) = day.take() {
                        built.extend(b.finish().0);
                    }
                    day = Some(DayBuilder::new(d));
                    day_start = d;
                }
                day.as_mut().unwrap().add(&AggTrade { id: t.id, price: ticks.price_of(t.ticks), qty: t.qty, time_ms: t.time_ms, buyer_maker: t.side == Side::Sell });
            }
            if let Some(b) = day.take() {
                built.extend(b.finish().0);
            }
            let drop: Vec<i64> = f.minutes.range(start..to).map(|(k, _)| *k).collect();
            for k in drop {
                f.minutes.remove(&k);
            }
            for m in built {
                f.minutes.insert(m.t, m);
            }
            add_span(&mut f.covered, start, to);
            // the minutes around a hole of the tape (ids missing) are not whole
            for g in tape.gaps() {
                let after = tape.lower_bound(g.from);
                if after == 0 || after >= tape.len() {
                    continue;
                }
                let a = floor_div(floor_div(tape.get(after - 1).time_ms, 1000), 60) * 60;
                let b = floor_div(floor_div(tape.get(after).time_ms, 1000), 60) * 60 + 60;
                cut_span(&mut f.covered, a, b);
                let drop: Vec<i64> = f.minutes.range(a..b).map(|(k, _)| *k).collect();
                for k in drop {
                    f.minutes.remove(&k);
                }
            }
        }
        *st = LiveFold { first_id: tape.first_id(), missing: tape.missing(), last_to: st.last_to.max(to) };
    }
    let cut = floor_div(now_sec - KEPT, 60) * 60;
    let drop: Vec<i64> = f.minutes.range(..cut).map(|(k, _)| *k).collect();
    for k in drop {
        f.minutes.remove(&k);
    }
    cut_span(&mut f.covered, i64::MIN / 2, cut);
}

// ------------------------------------------------------------------------------------------------ the service
struct Market {
    stream: Arc<cflow::Stream>,
    chart_symbol: String,
    scale: Option<TickScale>,
    tape: TradeTape,
    fp: LiveFootprint,
    fold: LiveFold,
}

#[derive(Default)]
struct Book {
    markets: HashMap<String, Market>,
    only: Vec<String>,
}

pub struct LiveBook {
    store: &'static Store,
    book: Mutex<Book>,
    started: AtomicBool,
}

static LIVE: OnceLock<Arc<LiveBook>> = OnceLock::new();

/// The live book when it exists (quit).
pub fn live_opened() -> Option<&'static Arc<LiveBook>> {
    LIVE.get()
}

pub fn live() -> &'static Arc<LiveBook> {
    LIVE.get_or_init(|| Arc::new(LiveBook { store: super::store::store(), book: Mutex::new(Book::default()), started: AtomicBool::new(false) }))
}

impl LiveBook {
    pub fn set_markets(&self, m: Vec<String>) {
        self.book.lock().only = m;
    }
    pub fn started(&self) -> bool {
        self.started.load(Ordering::SeqCst)
    }
    /// the pairs whose book is kept now
    pub fn pairs(&self) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        for k in self.book.lock().markets.keys() {
            let p = k.split('|').next().unwrap_or("").to_string();
            if !out.contains(&p) {
                out.push(p);
            }
        }
        out
    }
    pub fn start(self: &Arc<Self>) {
        if self.started.swap(true, Ordering::SeqCst) {
            return;
        }
        let me = self.clone();
        let mut rx = self.store.subscribe();
        tokio::spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(StoreEvent::PairsChanged(_)) | Ok(StoreEvent::PausedChanged(_)) => me.sync(),
                    Ok(_) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(_) => break,
                }
                if !me.started() {
                    break;
                }
            }
        });
        let me = self.clone();
        tokio::spawn(async move {
            while me.started() {
                tokio::time::sleep(std::time::Duration::from_secs(30)).await;
                me.fold_all().await;
            }
        });
        self.sync();
    }
    pub fn stop(&self) {
        self.started.store(false, Ordering::SeqCst);
        self.sync();
    }
    fn sync(&self) {
        let mut keep: Vec<(String, FlowMarket)> = vec![];
        if self.started() {
            let only = self.book.lock().only.clone();
            let pairs = if only.is_empty() { self.store.pairs() } else { only };
            for pair in pairs {
                if !pair.starts_with("BINANCE:") || self.store.is_paused(&pair) || !spec_from_json(&self.store.pair_spec(&pair)).live_book {
                    continue;
                }
                for (venue, kind) in [("spot", Venue::BinanceSpot), ("perp", Venue::BinanceUsdm)] {
                    keep.push((format!("{pair}|{venue}"), FlowMarket { venue: kind, symbol: binance_symbol(&pair) }));
                }
            }
        }
        let mut b = self.book.lock();
        // the ones no longer wanted are let go, with their order book (Charts' depth stream, memory only)
        b.markets.retain(|k, _| {
            let wanted = keep.iter().any(|(x, _)| x == k);
            if !wanted {
                dw_charts::data::depth::release(&book_owner(k));
            }
            wanted
        });
        for (k, m) in keep {
            if !b.markets.contains_key(&k) {
                // the live book: the Qt LiveBook holds a DepthStream per kept market, never recorded (bands in memory, 24 h)
                if let Err(e) = dw_charts::data::depth::hold(&book_owner(&k), &m.chart_symbol(), false, 1) {
                    log::warn!("technicaldata live book {k}: {e}");
                }
            }
            b.markets.entry(k).or_insert_with(|| Market {
                stream: cflow::acquire(&m, cflow::DEFAULT_BUDGET),
                chart_symbol: m.chart_symbol(),
                scale: None,
                tape: TradeTape::new(2 * cflow::DEFAULT_BUDGET),
                fp: LiveFootprint::default(),
                fold: LiveFold::default(),
            });
        }
        drop(b);
        dw_core::events::emit("technicaldata", serde_json::json!({ "kind": "live" }));
    }
    /// The chart symbol of the order book kept for `pair` on `venue` ("spot" | "perp"), when the live book keeps it.
    pub fn book_symbol(&self, pair: &str, venue: &str) -> Option<String> {
        self.book.lock().markets.get(&format!("{pair}|{venue}")).map(|m| m.chart_symbol.clone())
    }
    /// pulls the new trades of each stream into its tape, then folds the whole minutes
    async fn fold_all(&self) {
        let keys: Vec<(String, String)> = self.book.lock().markets.iter().map(|(k, m)| (k.clone(), m.chart_symbol.clone())).collect();
        for (k, sym) in keys {
            let need_scale = self.book.lock().markets.get(&k).map(|m| m.scale.is_none()).unwrap_or(false);
            if need_scale {
                if let Some(fm) = FlowMarket::from_chart_symbol(&sym) {
                    if let Ok(t) = cflow::fetch_tick_size(&fm).await {
                        if let Some(m) = self.book.lock().markets.get_mut(&k) {
                            m.scale = Some(TickScale::new(t));
                        }
                    }
                }
            }
            let mut b = self.book.lock();
            let Some(m) = b.markets.get_mut(&k) else { continue };
            let _ = &m.stream;
            let Some(scale) = m.scale else { continue };
            let after = m.tape.last_id();
            let rows = cflow::trades_after(&sym, after, 10_000);
            let mut add: Vec<Trade> = vec![];
            for r in rows.as_array().cloned().unwrap_or_default() {
                let a = r.as_array().cloned().unwrap_or_default();
                if a.len() < 5 {
                    continue;
                }
                let side = match a[4].as_i64().unwrap_or(0) {
                    1 => Side::Buy,
                    -1 => Side::Sell,
                    _ => Side::Unknown,
                };
                add.push(Trade {
                    id: a[0].as_i64().unwrap_or(0),
                    time_ms: a[1].as_i64().unwrap_or(0),
                    ticks: scale.ticks_of_f64(a[2].as_f64().unwrap_or(0.0)),
                    qty: a[3].as_f64().unwrap_or(0.0),
                    side,
                    ..Default::default()
                });
            }
            if !add.is_empty() {
                let n = add.len();
                m.tape.merge(&add, n);
            }
            let now = chrono::Utc::now().timestamp();
            fold_trades(&m.tape, &scale, &mut m.fp, &mut m.fold, now);
        }
    }
    /// The live footprint of a pair's market, its newest trades folded first; None when not kept.
    pub async fn footprint(&self, pair: &str, venue: &str) -> Option<LiveFootprint> {
        let k = format!("{pair}|{venue}");
        if !self.book.lock().markets.contains_key(&k) {
            return None;
        }
        self.fold_all().await;
        self.book.lock().markets.get(&k).map(|m| m.fp.clone())
    }
}

/// The minutes the live tape covers in [from, to) (whole minutes only), for the agents and Charts.
pub async fn live_minutes(pair: &str, venue: &str, from: i64, to: i64) -> Vec<Minute> {
    let Some(f) = live().footprint(pair, venue).await else { return vec![] };
    f.minutes.range(from..to).filter(|(t, _)| f.covers(**t, **t + 60)).map(|(_, m)| m.clone()).collect()
}
/// Unused venue id check kept with the archive's (spot / perp).
pub fn venue_ok(v: &str) -> bool {
    fp::venue_from_id(v).is_some()
}

/// The owner name of a kept market's order book in Charts' depth streams.
fn book_owner(key: &str) -> String { format!("technicaldata-live:{key}") }
