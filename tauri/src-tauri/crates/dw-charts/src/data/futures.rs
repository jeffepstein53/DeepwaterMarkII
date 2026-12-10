//! Order flow, chantier E: one futures symbol's statistics for the liquidation heatmap (the Qt app's
//! src/charts/data/FuturesStats and FuturesCollector), and the heatmap's picture (LiqMapModel + LiqMapLayer).
//!   open interest, 5 min   /futures/data/openInterestHist             Binance keeps 30 days: fetched from the last stored
//!   long/short accounts    /futures/data/globalLongShortAccountRatio  point (or 29.5 days back), windows of 500 periods
//!                                                                     (start and end: a start alone gives the latest)
//!   funding rates          /fapi/v1/fundingRate                       forward (a year back the first time), then again
//!                                                                     every 5 minutes (20 s after each period ends)
//!   real liquidations      wss://fstream.binance.com/market/ws/<symbol>@forceOrder (live; at most one a second per
//!                          symbol: a sample of them)
//! Files: <data>/charts/futures/<SYMBOL>/{oi5m,ratio5m,funding,liquidations}.dat (the Qt app's record files: "DWFS"
//! header, version 1, record size, kind; records { i64 timeMs, f64, f64 } or, for liquidations, { i64 timeMs, f64 price,
//! f64 qty, i32 long, i32 pad }), so the history grows past Binance's 30 days while Deepwater runs. New points are
//! appended; a point landing between stored ones (a hole filled) rewrites the file. Real liquidations older than a year
//! are dropped. Requests go one at a time through dw_core::net; an error waits (1 s … 5 min; 429: a minute at least,
//! 418: ten minutes); an old start Binance refuses (HTTP 400) moves the start to 29 days back, once per job.
//! BTCUSDT is kept recording from 25 s after launch (not in a test profile unless DW_FUTURES_COLLECT=1, not when
//! Binance futures is switched off in Sources); any other symbol while a liquidation heatmap uses it (an hour after its
//! last frame, it stops).
//! One writer per symbol folder across processes (<dir>/.lock, Qt FuturesStats::acquireLock): a second Deepwater on
//! the same data folder keeps its points in memory only; when the first one quits it takes the lock over at its next
//! flush, merges the files with what it holds and writes them whole (two appenders wrote the same points twice, out of
//! order). The pending real liquidations are written at quit ([`flush_all`]).
use super::fetch;
use crate::core::flow::heatmap::{colour_at, contrast_of, encode_qty, palette, ramp, HATCH, NO_DATA};
use crate::core::flow::liq_calibration::{calibrate, calibration_leverages, parse_force_order, prepare_liq, Calibration, LiqEvent};
use crate::core::flow::liquidation::{binance_brackets, LiqParams, LiquidationModel};
use crate::core::types::Bar;
use futures::{SinkExt, StreamExt};
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;

const FIVE_MIN: i64 = 300_000;
const PAGE: i64 = 500;
const KEPT_BY_BINANCE: i64 = (29.5 * 86400.0 * 1000.0) as i64;
const SAFE_START: i64 = 29 * 86_400_000;
const LIQ_KEEP_MS: i64 = 365 * 86_400_000;
const LIQ_SLACK_MS: i64 = 86_400_000;
const OI: u32 = 1;
const RATIO: u32 = 2;
const FUNDING: u32 = 3;
const LIQ: u32 = 4;

type Point = (i64, f64, f64);

#[derive(Default)]
struct Stats {
    oi: Vec<Point>,
    ratio: Vec<Point>,
    funding: Vec<Point>,
    liq: Vec<LiqEvent>,
    liq_saved: usize,
    liq_rewrite: bool,
    caught_up: bool,
    error: String,
    requests: i64,
    errors: i64,
    /// the liquidation stream: "open" | "connecting" | "closed"
    live: &'static str,
    started: bool,
    /// counts the starts: a liquidation stream of an earlier start that hasn't noticed the stop yet (it looks at its
    /// 5 s flush or after a reconnect wait of up to a minute) sees another number and ends, instead of carrying on beside
    /// the new one with every liquidation pushed twice
    run: u64,
    /// kept recording for the session (the collector's BTCUSDT)
    pinned: bool,
    used: i64,
    /// changes when points or liquidations are added (the frame cache's key)
    gen: u64,
    /// <dir>/.lock held: this process writes the folder's files
    lock: Option<std::fs::File>,
}
fn all() -> &'static Mutex<HashMap<String, Arc<Mutex<Stats>>>> {
    static S: OnceLock<Mutex<HashMap<String, Arc<Mutex<Stats>>>>> = OnceLock::new();
    S.get_or_init(Default::default)
}
fn now_ms() -> i64 { chrono::Utc::now().timestamp_millis() }
fn dir(symbol: &str) -> PathBuf { dw_core::paths::data("charts/futures").join(symbol) }
fn file(symbol: &str, kind: u32) -> PathBuf {
    dir(symbol).join(match kind {
        OI => "oi5m.dat",
        RATIO => "ratio5m.dat",
        FUNDING => "funding.dat",
        _ => "liquidations.dat",
    })
}

// ------------------------------------------------------------------------------------------------ record files
fn header(kind: u32, size: u32) -> [u8; 16] {
    let mut h = [0u8; 16];
    h[0..4].copy_from_slice(b"DWFS");
    h[4..8].copy_from_slice(&1u32.to_le_bytes());
    h[8..12].copy_from_slice(&size.to_le_bytes());
    h[12..16].copy_from_slice(&kind.to_le_bytes());
    h
}
fn load_raw(path: &PathBuf, kind: u32, size: usize) -> Vec<Vec<u8>> {
    let mut b = vec![];
    if std::fs::File::open(path).and_then(|mut f| f.read_to_end(&mut b)).is_err() || b.len() < 16 || b[0..16] != header(kind, size as u32) {
        return vec![];
    }
    b[16..].chunks_exact(size).map(|c| c.to_vec()).collect()
}
fn load_points(path: &PathBuf, kind: u32) -> Vec<Point> {
    load_raw(path, kind, 24)
        .iter()
        .map(|c| (i64::from_le_bytes(c[0..8].try_into().unwrap()), f64::from_le_bytes(c[8..16].try_into().unwrap()), f64::from_le_bytes(c[16..24].try_into().unwrap())))
        .collect()
}
fn load_liq(path: &PathBuf) -> Vec<LiqEvent> {
    load_raw(path, LIQ, 32)
        .iter()
        .map(|c| LiqEvent {
            time_ms: i64::from_le_bytes(c[0..8].try_into().unwrap()),
            price: f64::from_le_bytes(c[8..16].try_into().unwrap()),
            qty: f64::from_le_bytes(c[16..24].try_into().unwrap()),
            long_liquidated: i32::from_le_bytes(c[24..28].try_into().unwrap()) != 0,
        })
        .collect()
}
fn point_bytes(recs: &[Point]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(recs.len() * 24);
    for r in recs {
        buf.extend_from_slice(&r.0.to_le_bytes());
        buf.extend_from_slice(&r.1.to_le_bytes());
        buf.extend_from_slice(&r.2.to_le_bytes());
    }
    buf
}
fn liq_bytes(recs: &[LiqEvent]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(recs.len() * 32);
    for r in recs {
        buf.extend_from_slice(&r.time_ms.to_le_bytes());
        buf.extend_from_slice(&r.price.to_le_bytes());
        buf.extend_from_slice(&r.qty.to_le_bytes());
        buf.extend_from_slice(&(r.long_liquidated as i32).to_le_bytes());
        buf.extend_from_slice(&0i32.to_le_bytes());
    }
    buf
}
/// Appends whole records; a file with another header is started again; a record cut by a crash is dropped first.
fn append(path: &PathBuf, kind: u32, size: usize, body: &[u8]) -> bool {
    if body.is_empty() {
        return true;
    }
    let _ = std::fs::create_dir_all(path.parent().unwrap());
    let want = header(kind, size as u32);
    let mut h = [0u8; 16];
    let fresh = std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut h)).is_err() || h != want;
    if fresh {
        let mut all = want.to_vec();
        all.extend_from_slice(body);
        return dw_core::paths::write_atomic(path, &all).is_ok();
    }
    let Ok(f) = std::fs::OpenOptions::new().read(true).write(true).open(path) else { return false };
    let len = f.metadata().map(|m| m.len()).unwrap_or(16);
    let whole = 16 + (len.saturating_sub(16)) / size as u64 * size as u64;
    if whole != len && f.set_len(whole).is_err() {
        return false;
    }
    drop(f);
    let Ok(mut f) = std::fs::OpenOptions::new().append(true).open(path) else { return false };
    f.write_all(body).is_ok()
}
/// The whole series into a temporary file, then renamed over the old one (a crash never loses the history).
fn rewrite(path: &PathBuf, kind: u32, size: usize, body: &[u8]) -> bool {
    let _ = std::fs::create_dir_all(path.parent().unwrap());
    let mut all = header(kind, size as u32).to_vec();
    all.extend_from_slice(body);
    dw_core::paths::write_atomic(path, &all).is_ok()
}

/// Sorted merge by time: points of `add` replace those of `into` at the same time. Returns how many were new and
/// whether they all came after what was there (an append).
fn merge_by_time(into: &mut Vec<Point>, add: &[Point]) -> (usize, bool) {
    if add.is_empty() {
        return (0, true);
    }
    if into.is_empty() || add[0].0 > into.last().unwrap().0 {
        let mut n = 0;
        for p in add {
            if into.last().map(|l| p.0 > l.0).unwrap_or(true) {
                into.push(*p);
                n += 1;
            }
        }
        return (n, true);
    }
    let mut out: Vec<Point> = Vec::with_capacity(into.len() + add.len());
    let (mut i, mut j, mut added) = (0, 0, 0);
    while i < into.len() || j < add.len() {
        if j == add.len() || (i < into.len() && into[i].0 < add[j].0) {
            out.push(into[i]);
            i += 1;
        } else {
            if i < into.len() && into[i].0 == add[j].0 {
                i += 1;
            } else {
                added += 1;
            }
            if out.last().map(|l| l.0 == add[j].0).unwrap_or(false) {
                *out.last_mut().unwrap() = add[j];
            } else {
                out.push(add[j]);
            }
            j += 1;
        }
    }
    *into = out;
    (added, false)
}

fn parse_page(kind: u32, body: &[u8]) -> Option<Vec<Point>> {
    let v: Value = serde_json::from_slice(body).ok()?;
    let a = v.as_array()?;
    // Binance sends numbers as strings ("95624.789"), times as numbers
    let num = |x: &Value| x.as_str().and_then(|s| s.parse::<f64>().ok()).or_else(|| x.as_f64()).unwrap_or(f64::NAN);
    let ms = |x: &Value| x.as_i64().or_else(|| x.as_f64().map(|f| f as i64)).or_else(|| x.as_str().and_then(|s| s.parse().ok())).unwrap_or(0);
    let mut pts: Vec<Point> = a
        .iter()
        .filter_map(|o| {
            let p = match kind {
                OI => (ms(&o["timestamp"]), num(&o["sumOpenInterest"]), num(&o["sumOpenInterestValue"])),
                RATIO => (ms(&o["timestamp"]), num(&o["longShortRatio"]), num(&o["longAccount"])),
                _ => (ms(&o["fundingTime"]), num(&o["fundingRate"]), num(&o["markPrice"])),
            };
            (p.0 > 0 && p.1.is_finite()).then_some(p)
        })
        .collect();
    pts.sort_by_key(|p| p.0);
    Some(pts)
}

// ------------------------------------------------------------------------------------------------ collection
/// Symbols recorded at once (each: a polling task and a socket; one stops an hour after its last use) and symbols
/// remembered in all() (stopped ones are forgotten to make room): a caller asking for more (the webview, a script) gets
/// nothing started. Far above what a person browses in an hour.
pub const MAX_RUNNING: usize = 32;
pub const MAX_KNOWN: usize = 64;
static RUNNING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// A Binance USD-M symbol as the files and URLs use it: A-Z, 0-9, _ and -, 1 to 32 characters (it names a folder of
/// <data>/charts/futures and goes into Binance URLs).
pub fn valid_symbol(symbol: &str) -> bool {
    (1..=32).contains(&symbol.len()) && symbol.bytes().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_' || c == b'-')
}

/// Statistics that are not recorded (a refused symbol): empty, with why.
fn refused(why: &str) -> Arc<Mutex<Stats>> {
    Arc::new(Mutex::new(Stats { error: why.into(), live: "closed", ..Default::default() }))
}

/// The statistics of a symbol (started on first use).
fn acquire(symbol: &str) -> Arc<Mutex<Stats>> {
    if !valid_symbol(symbol) {
        return refused("not a Binance futures symbol");
    }
    let s = {
        let mut m = all().lock();
        if !m.contains_key(symbol) && m.len() >= MAX_KNOWN {
            m.retain(|_, st| st.try_lock().map(|st| st.started || st.pinned).unwrap_or(true));
        }
        if !m.contains_key(symbol) && m.len() >= MAX_KNOWN {
            return refused("too many futures symbols followed in this session");
        }
        m.entry(symbol.to_string()).or_default().clone()
    };
    {
        let mut st = s.lock();
        st.used = now_ms();
        if !st.started {
            if RUNNING.fetch_add(1, std::sync::atomic::Ordering::SeqCst) >= MAX_RUNNING {
                RUNNING.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                st.error = format!("at most {MAX_RUNNING} futures symbols are recorded at once");
                return s.clone();
            }
            st.started = true;
            st.run += 1;
            let run = st.run;
            st.oi = load_points(&file(symbol, OI), OI);
            st.ratio = load_points(&file(symbol, RATIO), RATIO);
            st.funding = load_points(&file(symbol, FUNDING), FUNDING);
            st.liq = load_liq(&file(symbol, LIQ));
            st.liq_saved = st.liq.len();
            drop_old_liquidations(&mut st);
            acquire_lock(symbol, &mut st);   // just loaded: nothing to merge if it is ours
            st.gen += 1;
            tokio::spawn(collect(symbol.to_string(), s.clone()));
            tokio::spawn(live_liquidations(symbol.to_string(), s.clone(), run));
        }
    }
    s
}

/// The collector (FuturesCollector): BTCUSDT's statistics kept recording while Deepwater runs, so the liquidation
/// heatmap's history grows past the 30 days Binance keeps. Not on a phone: a websocket and a poll for as long as the app
/// lives (Android keeps it in the background) for one market's history; a chart that shows them still records them.
pub fn start_collector() {
    if cfg!(any(target_os = "ios", target_os = "android")) {
        return;
    }
    tokio::spawn(async {
        tokio::time::sleep(Duration::from_secs(25)).await;
        if dw_core::settings::is_test_profile() && std::env::var("DW_FUTURES_COLLECT").ok().as_deref() != Some("1") {
            return;
        }
        if dw_core::sources::is_disabled("binance-futures") {
            return;
        }
        let s = acquire("BTCUSDT");
        s.lock().pinned = true;
    });
}

fn start_for(st: &Stats, kind: u32) -> i64 {
    let floor = now_ms() - KEPT_BY_BINANCE;
    let last = match kind {
        OI => st.oi.last(),
        RATIO => st.ratio.last(),
        _ => st.funding.last(),
    }
    .map(|p| p.0)
    .unwrap_or(0);
    if kind == FUNDING {
        // funding: a year the first time
        return if last > 0 { last + 1 } else { now_ms() - 365 * 86_400_000 };
    }
    (last + 1).max(floor)
}

struct Job {
    kind: u32,
    start: i64,
    moved: bool,
}

async fn collect(symbol: String, s: Arc<Mutex<Stats>>) {
    let mut fails = 0u32;
    loop {
        let mut jobs: VecDeque<Job> = {
            let st = s.lock();
            [OI, RATIO, FUNDING].iter().map(|&k| Job { kind: k, start: start_for(&st, k), moved: false }).collect()
        };
        while let Some(j) = jobs.front_mut() {
            let url = if j.kind == FUNDING {
                // with a start, up to 1000 rates forward from it
                format!("https://fapi.binance.com/fapi/v1/fundingRate?symbol={symbol}&limit=1000&startTime={}", j.start)
            } else {
                // a window of 500 periods: with a start alone Binance answers the LATEST 500, not those after it
                let path = if j.kind == OI { "/futures/data/openInterestHist" } else { "/futures/data/globalLongShortAccountRatio" };
                format!("https://fapi.binance.com{path}?symbol={symbol}&period=5m&limit={PAGE}&startTime={}&endTime={}", j.start, j.start + PAGE * FIVE_MIN - 1)
            };
            s.lock().requests += 1;
            let host = fetch::host_of(&url);
            let rep = fetch::send(dw_core::net::Request::get(&url).no_store().stale_on_error(false).timeout_ms(fetch::timeout_ms())).await;
            fetch::note_host_result(&host, &rep);
            if !(200..300).contains(&rep.status) {
                {
                    let mut st = s.lock();
                    st.errors += 1;
                    st.error = if rep.status > 0 { format!("{host} returned HTTP {}", rep.status) } else { format!("{host} couldn't be reached ({})", rep.error) };
                }
                if rep.status == 400 && j.kind != FUNDING && !j.moved && j.start < now_ms() - SAFE_START {
                    // Binance's 30 days counted differently from ours: start later, once
                    j.start = now_ms() - SAFE_START;
                    j.moved = true;
                    continue;
                }
                let mut wait = 300_000u64.min(1000u64 << fails.min(8));
                fails += 1;
                if rep.status == 429 {
                    wait = wait.max(60_000);
                }
                if rep.status == 418 {
                    wait = wait.max(600_000);
                }
                tokio::time::sleep(Duration::from_millis(wait)).await;
                continue;
            }
            fails = 0;
            let kind = j.kind;
            let start = j.start;
            let Some(page) = parse_page(kind, &rep.body) else {
                {
                    let mut st = s.lock();
                    st.errors += 1;
                    st.error = "Binance sent statistics we can't read".into();
                }
                jobs.pop_front();
                tokio::time::sleep(Duration::from_millis(250)).await;
                continue;
            };
            let got = page.len();
            let last = page.last().map(|p| p.0).unwrap_or(0);
            {
                let mut st = s.lock();
                st.error.clear();
                let series = match kind {
                    OI => &mut st.oi,
                    RATIO => &mut st.ratio,
                    _ => &mut st.funding,
                };
                let before = series.len();
                let (added, tail) = merge_by_time(series, &page);
                if added > 0 {
                    // without the lock the points stay in memory; take_over_files writes them if the other Deepwater quits
                    if st.lock.is_some() {
                        let path = file(&symbol, kind);
                        let series = match kind {
                            OI => &st.oi,
                            RATIO => &st.ratio,
                            _ => &st.funding,
                        };
                        if tail {
                            append(&path, kind, 24, &point_bytes(&series[before..]));
                        } else {
                            rewrite(&path, kind, 24, &point_bytes(series));
                        }
                    }
                    st.gen += 1;
                }
            }
            // the next window while this one ended before now; funding: the next page after a full one
            let j = jobs.front_mut().unwrap();
            if kind == FUNDING {
                if got >= 1000 && last + 1 > start {
                    j.start = last + 1;
                } else {
                    jobs.pop_front();
                }
            } else {
                let window_end = start + PAGE * FIVE_MIN - 1;
                if window_end < now_ms() {
                    j.start = window_end + 1;
                } else {
                    jobs.pop_front();
                }
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        s.lock().caught_up = true;
        // the next 5 min point is published a little after the period ends: ask 20 s after it
        let t = now_ms();
        tokio::time::sleep(Duration::from_millis(((FIVE_MIN - t % FIVE_MIN) + 20_000) as u64)).await;
        // nobody asked for an hour (and not the collector's): stop; the next use starts it again
        let mut st = s.lock();
        if !st.pinned && now_ms() - st.used > 3_600_000 {
            st.started = false;
            RUNNING.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
            return;
        }
    }
}

/// Drops the liquidations older than a year once the oldest is a day past it; the next flush rewrites the file.
fn drop_old_liquidations(st: &mut Stats) {
    let cut = now_ms() - LIQ_KEEP_MS;
    if st.liq.first().map(|e| e.time_ms >= cut - LIQ_SLACK_MS).unwrap_or(true) {
        return;
    }
    let keep = st.liq.partition_point(|e| e.time_ms < cut);
    st.liq.drain(..keep);
    st.liq_saved = 0;
    st.liq_rewrite = true;
}
/// <dir>/.lock, held while this process runs (the OS drops it with a process that is gone). false: another Deepwater
/// writes this folder.
fn acquire_lock(symbol: &str, st: &mut Stats) -> bool {
    if st.lock.is_some() {
        return true;
    }
    let d = dir(symbol);
    let _ = std::fs::create_dir_all(&d);
    let Ok(f) = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(d.join(".lock")) else { return false };
    if f.try_lock().is_err() {
        return false;
    }
    st.lock = Some(f);
    true
}
/// The other Deepwater wrote this folder until it quit: what it stored after this one loaded the files is merged with
/// what this one gathered meanwhile (the same points from Binance, ours win at equal times; liquidations deduplicated),
/// and every file is rewritten whole, so nothing is appended twice.
fn take_over_files(symbol: &str, st: &mut Stats) {
    let mut gained = 0usize;
    for kind in [OI, RATIO, FUNDING] {
        let path = file(symbol, kind);
        let mut merged = load_points(&path, kind);
        let on_disk = merged.len();
        let series = match kind {
            OI => &mut st.oi,
            RATIO => &mut st.ratio,
            _ => &mut st.funding,
        };
        merge_by_time(&mut merged, series);
        gained += merged.len().saturating_sub(series.len());
        *series = merged;
        if !series.is_empty() || on_disk > 0 {
            rewrite(&path, kind, 24, &point_bytes(series));
        }
    }
    let mut liq = load_liq(&file(symbol, LIQ));
    let before = st.liq.len();
    liq.extend(st.liq.iter().cloned());
    liq.sort_by_key(|e| e.time_ms);
    liq.dedup_by(|a, b| a.time_ms == b.time_ms && a.price == b.price && a.qty == b.qty && a.long_liquidated == b.long_liquidated);
    gained += liq.len().saturating_sub(before);
    st.liq = liq;
    st.liq_saved = 0;
    st.liq_rewrite = true; // flush_liquidations, right after, writes them whole
    drop_old_liquidations(st);
    if gained > 0 {
        st.gen += 1;
    }
}
fn flush_liquidations(symbol: &str, st: &mut Stats) {
    drop_old_liquidations(st);
    if st.lock.is_none() {
        if !acquire_lock(symbol, st) {
            return; // still written by another Deepwater
        }
        take_over_files(symbol, st);
    }
    if st.liq_saved == st.liq.len() && !st.liq_rewrite {
        return;
    }
    let path = file(symbol, LIQ);
    let ok = if (st.liq_saved == 0 || st.liq_rewrite) && path.exists() {
        rewrite(&path, LIQ, 32, &liq_bytes(&st.liq))
    } else {
        append(&path, LIQ, 32, &liq_bytes(&st.liq[st.liq_saved..]))
    };
    if ok {
        st.liq_saved = st.liq.len();
        st.liq_rewrite = false;
    }
}

/// At quit: the real liquidations received since the last 5 s flush are written (Qt: FuturesCollector's aboutToQuit).
pub fn flush_all() {
    let all: Vec<(String, Arc<Mutex<Stats>>)> = all().lock().iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    for (sym, s) in all {
        flush_liquidations(&sym, &mut s.lock());
    }
}

/// Whether start `run` is still on: neither stopped nor stopped and started again since.
fn current_run(st: &Stats, run: u64) -> bool {
    st.started && st.run == run
}

/// The live liquidation orders (forceOrder): one quiet socket, reconnecting 1 s … 60 s; flushed to disk every 5 s.
/// `run`: the start it belongs to (it ends when that start is over).
async fn live_liquidations(symbol: String, s: Arc<Mutex<Stats>>, run: u64) {
    let url = format!("wss://fstream.binance.com/market/ws/{}@forceOrder", symbol.to_lowercase());
    let mut fails = 0u32;
    loop {
        {
            let mut st = s.lock();
            if st.run != run {
                return; // started again: the new start's stream owns the flushes and the state shown
            }
            if !st.started {
                flush_liquidations(&symbol, &mut st);
                st.live = "closed";
                return;
            }
        }
        if dw_core::sources::is_host_disabled("fstream.binance.com") {
            s.lock().live = "closed";
            tokio::time::sleep(Duration::from_secs(60)).await;
            continue;
        }
        s.lock().live = "connecting";
        let mut req = match tokio_tungstenite::tungstenite::client::IntoClientRequest::into_client_request(url.as_str()) {
            Ok(r) => r,
            Err(_) => return,
        };
        if let Ok(v) = dw_core::net::USER_AGENT.parse() {
            req.headers_mut().insert("User-Agent", v);
        }
        match tokio::time::timeout(Duration::from_secs(10), tokio_tungstenite::connect_async(req)).await {
            Ok(Ok((ws, _))) => {
                dw_core::sources::record_result("fstream.binance.com", true, "");
                s.lock().live = "open";
                let up_since = std::time::Instant::now();
                let (mut tx, mut rx) = ws.split();
                let mut ping = tokio::time::interval(Duration::from_secs(30));
                let mut flush = tokio::time::interval(Duration::from_secs(5));
                let renew = tokio::time::sleep(Duration::from_secs((23 * 60 + 50) * 60));
                tokio::pin!(renew);
                loop {
                    tokio::select! {
                        m = rx.next() => match m {
                            Some(Ok(Message::Text(t))) => {
                                if let Some((e, sym)) = parse_force_order(t.as_bytes()) {
                                    if sym.is_empty() || sym.eq_ignore_ascii_case(&symbol) {
                                        let mut st = s.lock();
                                        if !current_run(&st, run) {
                                            break;
                                        }
                                        if st.liq.last().map(|l| e.time_ms < l.time_ms).unwrap_or(false) {
                                            // out of order (never seen; kept sorted anyway)
                                            let k = st.liq.partition_point(|x| x.time_ms <= e.time_ms);
                                            st.liq.insert(k, e);
                                            st.liq_saved = 0;
                                        } else {
                                            st.liq.push(e);
                                        }
                                        st.gen += 1;
                                    }
                                }
                            }
                            Some(Ok(Message::Ping(d))) => { let _ = tx.send(Message::Pong(d)).await; }
                            Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                            _ => {}
                        },
                        _ = ping.tick() => { if tx.send(Message::Ping(Vec::new().into())).await.is_err() { break } },
                        _ = flush.tick() => {
                            let mut st = s.lock();
                            flush_liquidations(&symbol, &mut st);
                            if !current_run(&st, run) { break }
                        },
                        _ = &mut renew => break,
                    }
                }
                flush_liquidations(&symbol, &mut s.lock());
                // the backoff starts over only after a minute up: a host that takes the connection and drops it at
                // once (over Binance's connection limit) is not asked again every second
                if up_since.elapsed() >= Duration::from_secs(60) {
                    fails = 0;
                }
            }
            Ok(Err(e)) => {
                dw_core::sources::record_result("fstream.binance.com", false, &e.to_string());
                s.lock().error = "liquidations: the live stream couldn't connect".into();
            }
            Err(_) => s.lock().error = "liquidations: the live stream timed out".into(),
        }
        {
            let mut st = s.lock();
            if st.run != run {
                return; // the new start's stream shows its own state
            }
            st.live = "closed";
        }
        tokio::time::sleep(Duration::from_millis(60_000u64.min(1000u64 << fails.min(6)))).await;
        fails += 1;
    }
}

// ------------------------------------------------------------------------------------------------ the model
struct ModelResult {
    model: LiquidationModel,
    open_ms: Vec<i64>,
    known: usize,
    calibration: Option<Arc<Calibration>>,
}
/// the last results (the model is computed again only when its inputs change: settings, a new closed bar, new points)
fn results() -> &'static Mutex<VecDeque<(String, Arc<ModelResult>)>> {
    static R: OnceLock<Mutex<VecDeque<(String, Arc<ModelResult>)>>> = OnceLock::new();
    R.get_or_init(Default::default)
}
/// the last calibration per symbol and what it was made from: liquidations seen, first bar, when
struct CalibMemo {
    calib: Arc<Calibration>,
    events: usize,
    first_bar: i64,
    at: i64,
}
fn calibrations() -> &'static Mutex<HashMap<String, CalibMemo>> {
    static C: OnceLock<Mutex<HashMap<String, CalibMemo>>> = OnceLock::new();
    C.get_or_init(Default::default)
}

/// The liquidation heatmap of the visible bars and prices: { symbol, tfSeconds, bars, inputs, fromTime / toTime (bar
/// times on screen), priceLo, priceHi, rowsOut, cutoffMs (bar replay: no real liquidation after it) } → one byte per
/// cell (0 transparent, 1…253 the ramp) over cols = the model's columns on screen × rows = rowsOut price rows (top
/// first), the 256 colours, `last` (the newest column is on screen: the levels resting now, carried to the right edge),
/// the real liquidations on screen (dots: [timeMs, price, qty, 1 long liquidated / 0 short]), and the legend's status
/// (`status` in English, `parts`: [English template, args…] to translate).
pub fn frame(a: &Value) -> Result<Value, String> {
    let chart = a["symbol"].as_str().unwrap_or("");
    let symbol = chart.strip_prefix("BINANCE:").unwrap_or(chart).trim_end_matches(".P").to_string();
    if !valid_symbol(&symbol) || !chart.starts_with("BINANCE:") {
        return Err("The liquidation heatmap needs a Binance crypto chart (it reads Binance USD-M statistics)".into());
    }
    let bars: Vec<Bar> = serde_json::from_value(a["bars"].clone()).unwrap_or_default();
    let tf_sec = a["tfSeconds"].as_f64().unwrap_or(60.0).max(1.0);
    let inp = &a["inputs"];
    let s = acquire(&symbol);
    let (oi, ratio, err, gen, n_liq) = {
        let st = s.lock();
        (
            st.oi.iter().filter(|p| p.1.is_finite()).map(|p| (p.0, p.1)).collect::<Vec<_>>(),
            st.ratio.iter().filter(|p| p.1.is_finite()).map(|p| (p.0, p.1)).collect::<Vec<_>>(),
            st.error.clone(),
            st.gen,
            st.liq.len(),
        )
    };
    let parts_of = |p: &[Vec<String>]| -> (String, Value) {
        let english = p.iter().map(|x| {
            let mut t = x[0].clone();
            for (k, arg) in x[1..].iter().enumerate() {
                t = t.replace(&format!("%{}", k + 1), arg);
            }
            t
        }).collect::<Vec<_>>().join(" · ");
        (english, json!(p))
    };
    if oi.is_empty() {
        let p = if err.is_empty() { vec![vec!["loading open interest…".to_string()]] } else { vec![vec![err]] };
        let (st, parts) = parts_of(&p);
        return Ok(json!({ "ready": false, "status": st, "parts": parts }));
    }
    let mix = inp["leverage"].as_str().unwrap_or("Standard (5–100×)");
    let mut p = LiqParams::default();
    if mix.starts_with("High") {
        p.leverages = vec![(25.0, 0.25), (50.0, 0.35), (75.0, 0.20), (100.0, 0.12), (125.0, 0.08)];
    } else if mix.starts_with("Low") {
        p.leverages = vec![(2.0, 0.30), (3.0, 0.25), (5.0, 0.25), (10.0, 0.15), (20.0, 0.05)];
    }
    let calibrated = mix.starts_with("Calibrated");
    if calibrated {
        // the grid must cover the widest mix tried (5×)
        p.leverages = calibration_leverages();
    }
    p.position_notional = inp["notional"].as_f64().unwrap_or(10000.0).max(10.0);
    p.brackets = binance_brackets(&symbol);
    p.candle_bias = inp["bias"].as_f64().unwrap_or(0.0).clamp(-1.0, 1.0);
    let bar_ms = (tf_sec * 1000.0) as i64;
    let hours = inp["halfLife"].as_f64().unwrap_or(0.0).max(0.0);
    p.decay_half_life_bars = if hours > 0.0 { hours * 3_600_000.0 / bar_ms as f64 } else { 0.0 };
    p.consume = inp["consume"].as_f64().unwrap_or(100.0).clamp(0.0, 100.0) / 100.0;
    let rows = inp["rows"].as_f64().unwrap_or(800.0).clamp(100.0, 2000.0) as i32;
    let use_ratio = inp["ratio"].as_str() != Some("50/50");

    // the model: from the cache while its inputs are the same (the closed bars, the points, the settings)
    let now = now_ms();
    let closed = bars.iter().filter(|b| b.time * 1000 + bar_ms <= now).count();
    let key = {
        let lastb = bars.get(closed.wrapping_sub(1)).map(|b| format!("{}:{}:{}:{}:{}", b.time, b.high, b.low, b.close, b.volume)).unwrap_or_default();
        format!("{symbol}|{bar_ms}|{closed}|{}|{lastb}|{gen}|{mix}|{}|{}|{}|{}|{rows}|{use_ratio}", bars.first().map(|b| b.time).unwrap_or(0), p.position_notional, p.candle_bias, hours, p.consume)
    };
    let cached = results().lock().iter().find(|(k, _)| *k == key).map(|(_, r)| r.clone());
    let res = match cached {
        Some(r) => r,
        None => {
            let input = prepare_liq(&bars, bar_ms, now, &oi, &ratio, &p, 3000, rows, use_ratio);
            let mut calibration = None;
            let mut params = p.clone();
            if calibrated {
                // the last calibration while it still holds (liquidations grew by less than 10 %, the same first bar, an
                // hour at most), else a new one (it runs the model 71 times)
                let first = bars.first().map(|b| b.time).unwrap_or(0);
                let memo_key = format!("{symbol}|{bar_ms}|{rows}");
                let fresh = calibrations().lock().get(&memo_key).filter(|m| n_liq < m.events + (m.events / 10).max(10) && m.first_bar == first && now - m.at < 3_600_000).map(|m| m.calib.clone());
                let c = match fresh {
                    Some(c) => c,
                    None => {
                        let events = s.lock().liq.clone();
                        let c = Arc::new(calibrate(&input, &p, &events, 0.05));
                        calibrations().lock().insert(memo_key, CalibMemo { calib: c.clone(), events: n_liq, first_bar: first, at: now });
                        c
                    }
                };
                params.leverages = c.best.clone();
                calibration = Some(c);
            }
            let mut model = LiquidationModel::new(input.grid, params);
            if input.grid.rows > 0 {
                for b in &input.bars {
                    model.step(b, true);
                }
            }
            let r = Arc::new(ModelResult { model, open_ms: input.open_ms, known: input.oi_known, calibration });
            let mut cache = results().lock();
            cache.push_back((key, r.clone()));
            while cache.len() > 6 {
                cache.pop_front();
            }
            r
        }
    };
    let m = &res.model;
    let open_ms = &res.open_ms;
    if m.bars == 0 {
        let (st, parts) = parts_of(&[vec!["computing…".into()]]);
        return Ok(json!({ "ready": false, "status": st, "parts": parts }));
    }
    if res.known == 0 {
        let (st, parts) = parts_of(&[vec!["no open interest for these bars (Binance keeps 30 days)".into()]]);
        return Ok(json!({ "ready": false, "status": st, "parts": parts }));
    }
    let mut parts: Vec<Vec<String>> = vec![vec!["estimate".into()]];
    if (res.known as i32) < m.bars {
        parts.push(vec!["open interest on %1 of %2 bars".into(), res.known.to_string(), m.bars.to_string()]);
    }
    if let Some(c) = &res.calibration {
        if !c.ok {
            parts.push(vec!["calibration needs 30 real liquidations in these bars (%1 so far): default mix".into(), c.events_in_range.to_string()]);
        } else {
            let mix: Vec<String> = c.best.iter().map(|l| format!("{}×{}", l.0, if l.1 < 1.0 { format!(" {} %", (l.1 * 100.0).round()) } else { String::new() })).collect();
            parts.push(vec![
                "calibrated (%1): later liquidations ranked %2 (0.5 = chance), default %3".into(),
                mix.join(", "),
                format!("{:.2}", c.rank_test_best),
                format!("{:.2}", c.rank_test_default),
            ]);
        }
    }
    let (status, parts_v) = parts_of(&parts);
    // the cells on screen: the model's columns of the bars [from, to] (by time), prices [lo, hi] in rowsOut rows
    let side = inp["side"].as_str().unwrap_or("Both");
    let (want_l, want_s) = (side != "Shorts", side != "Longs");
    let (plo, phi) = (a["priceLo"].as_f64().unwrap_or(0.0), a["priceHi"].as_f64().unwrap_or(0.0));
    let rows_out = a["rowsOut"].as_u64().unwrap_or(400).clamp(10, 2000) as usize;
    let t0 = a["fromTime"].as_i64().unwrap_or(0) * 1000;
    let t1 = a["toTime"].as_i64().unwrap_or(i64::MAX / 2000) * 1000;
    // the column under the first bar on screen (the last one before it when it is not a model bar), to the last
    let c0 = open_ms.partition_point(|&t| t <= t0).saturating_sub(1);
    let c1 = open_ms.partition_point(|&t| t <= t1);
    if c1 <= c0 || !(phi > plo) {
        return Ok(json!({ "ready": false, "status": status, "parts": parts_v }));
    }
    let cols = c1 - c0;
    let g = m.grid;
    let r = g.rows as usize;
    let mut codes = vec![NO_DATA; cols * rows_out];
    for (ci, c) in (c0..c1).enumerate() {
        let (lc, sc) = (&m.long_cols[c * r..(c + 1) * r], &m.short_cols[c * r..(c + 1) * r]);
        for y in 0..rows_out {
            let top = phi - (phi - plo) * y as f64 / rows_out as f64;
            let bot = phi - (phi - plo) * (y + 1) as f64 / rows_out as f64;
            let r0 = ((bot - g.price_low) / g.row_height).floor() as i64;
            let r1 = (((top - g.price_low) / g.row_height).ceil() as i64 - 1).max(r0);
            if r1 < 0 || r0 >= r as i64 {
                continue;
            }
            let mut best = 0f32;
            for k in r0.max(0)..=r1.min(r as i64 - 1) {
                let v = (if want_l { lc[k as usize] } else { 0.0 }) + (if want_s { sc[k as usize] } else { 0.0 });
                best = best.max(v);
            }
            codes[y * cols + ci] = if best > 0.0 { encode_qty(best as f64).min(HATCH - 1) } else { NO_DATA };
        }
    }
    let mut hist = vec![0u32; 65536];
    for &c in &codes {
        if c != NO_DATA {
            hist[c as usize] += 1;
        }
    }
    let low_pct = inp["low"].as_f64().unwrap_or(60.0).clamp(0.0, 99.0);
    let high_pct = inp["high"].as_f64().unwrap_or(99.5).clamp(low_pct + 0.1, 100.0);
    let (lo, hi) = contrast_of(&hist, low_pct, high_pct);
    let pal = palette(match inp["palette"].as_str().unwrap_or("Thermal") {
        "Deep" => "Deep",
        "Mono" => "Mono",
        _ => "Thermal",
    });
    // the layer's look: gamma 1.2 (LiqMapLayer::Look)
    let idx: Vec<u8> = codes.iter().map(|&c| ramp(c, lo, hi, false, 1.2).map(|t| 1 + (t * 252.0).round() as u8).unwrap_or(0)).collect();
    let colours: Vec<u32> = (0..256u32).map(|k| if k == 0 || k >= 254 { 0 } else { colour_at(&pal, (k - 1) as f64 / 252.0, 1.0) }).collect();
    // real liquidations (Binance's sample) on screen, up to the replayed bar's end
    let mut dots = vec![];
    if inp["real"].as_str() != Some("Off") {
        let from = open_ms[c0].min(t0);
        let to = a["cutoffMs"].as_i64().unwrap_or(i64::MAX).min(a["dotsToMs"].as_i64().unwrap_or(i64::MAX));
        let st = s.lock();
        let a0 = st.liq.partition_point(|e| e.time_ms < from);
        for e in st.liq[a0..].iter().take_while(|e| e.time_ms < to) {
            if (want_l || !e.long_liquidated) && (want_s || e.long_liquidated) {
                dots.push(json!([e.time_ms, e.price, e.qty, e.long_liquidated as i32]));
            }
        }
        if dots.len() > 20000 {
            dots.drain(..dots.len() - 20000);
        }
    }
    use base64::Engine as _;
    Ok(json!({
        "ready": true, "status": status, "parts": parts_v, "t0": open_ms[c0] / 1000, "t1": open_ms[c1 - 1] / 1000, "last": c1 == open_ms.len(),
        "priceLo": plo, "priceHi": phi, "cols": cols, "rows": rows_out,
        "idx": base64::engine::general_purpose::STANDARD.encode(&idx), "colours": colours, "dots": dots,
    }))
}

/// The statistics kept for a symbol (Data's and the AI's view; the liquidation heatmap's legend log): counts, the newest
/// points, the live stream's state.
pub fn stats(symbol: &str) -> Value {
    let Some(s) = all().lock().get(symbol).cloned() else { return json!({ "kept": false }) };
    let st = s.lock();
    json!({
        "kept": true, "started": st.started, "caughtUp": st.caught_up, "error": st.error, "requests": st.requests, "errors": st.errors, "live": st.live,
        "openInterest": st.oi.len(), "ratios": st.ratio.len(), "funding": st.funding.len(), "liquidations": st.liq.len(),
        "lastFunding": st.funding.last().map(|p| json!({ "timeMs": p.0, "rate": p.1, "markPrice": p.2 })),
        "lastOpenInterest": st.oi.last().map(|p| json!({ "timeMs": p.0, "oi": p.1, "value": p.2 })),
    })
}
/// Funding rates of a symbol from since_ms on: [timeMs, rate, markPrice]. Nothing for a name that is not a symbol.
pub fn funding(symbol: &str, since_ms: i64) -> Vec<Point> {
    if !valid_symbol(symbol) {
        return vec![];
    }
    let s = acquire(symbol);
    let st = s.lock();
    let a = st.funding.partition_point(|p| p.0 < since_ms);
    st.funding[a..].to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbols_are_checked_before_naming_a_folder() {
        for ok in ["BTCUSDT", "1000PEPEUSDT", "BTCUSDT_250328", "ETH-PERP"] {
            assert!(valid_symbol(ok), "{ok}");
        }
        for bad in ["", "../../etc", "..", "btcusdt", "BTC/USDT", "BTC\\USDT", "/tmp", "C:X", "BTC USDT", &"A".repeat(33), "BTC\0"] {
            assert!(!valid_symbol(bad), "{bad}");
            assert!(funding(bad, 0).is_empty());
            assert!(!all().lock().contains_key(bad), "nothing kept for {bad}");
        }
        assert!(frame(&json!({ "symbol": "BINANCE:../../x" })).is_err());
    }

    #[test]
    fn merge_appends_or_rewrites() {
        let mut v: Vec<Point> = vec![(1, 1.0, 0.0), (3, 3.0, 0.0)];
        assert_eq!(merge_by_time(&mut v, &[(4, 4.0, 0.0), (5, 5.0, 0.0)]), (2, true));
        assert_eq!(merge_by_time(&mut v, &[(2, 2.0, 0.0), (3, 30.0, 0.0)]), (1, false));
        assert_eq!(v.iter().map(|p| p.0).collect::<Vec<_>>(), vec![1, 2, 3, 4, 5]);
        assert_eq!(v[2].1, 30.0);
    }

    #[test]
    fn record_files_round_trip() {
        let p = std::env::temp_dir().join(format!("dw-fut-{}", std::process::id())).join("liquidations.dat");
        let ev = [LiqEvent { time_ms: 5, price: 100.5, qty: 2.0, long_liquidated: true }, LiqEvent { time_ms: 6, price: 99.0, qty: 1.0, long_liquidated: false }];
        assert!(append(&p, LIQ, 32, &liq_bytes(&ev[..1])));
        assert!(append(&p, LIQ, 32, &liq_bytes(&ev[1..])));
        assert_eq!(load_liq(&p), ev.to_vec());
        let q = p.with_file_name("funding.dat");
        assert!(rewrite(&q, FUNDING, 24, &point_bytes(&[(7, 0.0001, 60000.0)])));
        assert_eq!(load_points(&q, FUNDING), vec![(7, 0.0001, 60000.0)]);
        assert!(load_points(&q, OI).is_empty());   // another kind's header: ignored
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }

    #[tokio::test]
    async fn a_stream_of_an_earlier_start_ends_without_touching_the_new_one() {
        // stopped and started again before the old stream looked: it must not carry on beside the new one
        let s = Arc::new(Mutex::new(Stats { started: true, run: 2, live: "open", ..Default::default() }));
        tokio::time::timeout(Duration::from_secs(5), live_liquidations("BTCUSDT".into(), s.clone(), 1)).await.expect("ended at once");
        assert_eq!(s.lock().live, "open", "the new start's state is left alone");
        let st = s.lock();
        assert!(current_run(&st, 2) && !current_run(&st, 1));
        drop(st);
        s.lock().started = false;
        assert!(!current_run(&s.lock(), 2), "stopped");
    }

    #[test]
    fn pages_of_binance() {
        let oi = parse_page(OI, br#"[{"symbol":"BTCUSDT","sumOpenInterest":"95624.789","sumOpenInterestValue":"6123456789.1","timestamp":1795030200000}]"#).unwrap();
        assert_eq!(oi, vec![(1795030200000, 95624.789, 6123456789.1)]);
        let f = parse_page(FUNDING, br#"[{"symbol":"BTCUSDT","fundingTime":1795017600000,"fundingRate":"0.00010000","markPrice":"62000.1"}]"#).unwrap();
        assert_eq!(f, vec![(1795017600000, 0.0001, 62000.1)]);
        assert!(parse_page(OI, br#"{"code":-1130}"#).is_none());
        assert!(parse_page(OI, b"[]").unwrap().is_empty());
    }
}
