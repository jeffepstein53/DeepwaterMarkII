//! Order flow: the order book of one Binance market kept live and sampled into heatmap columns (the Qt app's
//! src/charts/data/DepthStream and core/HeatmapStore's files), one stream per market however many charts use it.
//!
//!   socket     <symbol>@depth@100ms (spot stream.binance.com:9443 / data-stream.binance.vision, USD-M fstream);
//!   snapshot   REST depth (spot 5000 levels, weight 250; USD-M 1000, weight 20): at most one every 10 s, 20 s … 5 min
//!              while they fail; a snapshot older than the first buffered event is asked again after 3 s, 6 s …;
//!   sampling   every 100 ms a 512-row column (core::flow::heatmap): a book not synced gives Missing columns (holes);
//!   memory     live = every sample of the last 10 minutes; history = one column a second over the last 6 hours (the
//!              recorded files at start, then the live columns on whole seconds);
//!   recording  on by default (the heatmap's "Record to disk"): every whole second appended to the hourly file
//!              <data>/charts/depth/<spot|usdm>-<SYMBOL>/<yyyy-MM-ddTHH>.dwhm (the Qt app's format, byte for byte),
//!              flushed every 5 s; files older than the days kept are deleted when a stream starts.
//! RPC: charts.heatmap.open / close (a chart holds the stream), charts.heatmap.frame (the picture of the area on screen).
use super::fetch;
use super::flow::{fetch_tick_size, FlowMarket, Venue};
use crate::core::flow::heatmap::*;
use crate::core::flow::ticks::{parse_decimal, Decimal, TickScale};
use futures::{SinkExt, StreamExt};
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock, Weak};
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;

const SAMPLE_MS: i64 = 100;
const LIVE_COLUMNS: usize = 10 * 60 * 10;
const HISTORY_COLUMNS: usize = 6 * 3600;
const HEADER: usize = 64;

fn now_ms() -> i64 { chrono::Utc::now().timestamp_millis() }

struct State {
    scale: TickScale,
    book: OrderBook,
    sync: BookSync,
    sampler: DepthSampler,
    live: VecDeque<Record>,
    hist: VecDeque<Record>,
    feed: &'static str,
    error: String,
    events: i64,
    snapshots: i32,
    want_snapshot: bool,
    record: bool,
    keep_days: i64,
    writer: Option<Writer>,
}
struct Shared {
    market: FlowMarket,
    state: Mutex<State>,
}
pub struct Stream {
    shared: Arc<Shared>,
    task: Mutex<Option<tokio::task::JoinHandle<()>>>,
}
impl Drop for Stream {
    fn drop(&mut self) {
        if let Some(t) = self.task.lock().take() {
            t.abort();
        }
        if let Some(w) = self.shared.state.lock().writer.as_mut() {
            w.flush();
        }
    }
}
fn registry() -> &'static Mutex<HashMap<String, Weak<Stream>>> {
    static R: OnceLock<Mutex<HashMap<String, Weak<Stream>>>> = OnceLock::new();
    R.get_or_init(Default::default)
}
fn holders() -> &'static Mutex<HashMap<String, Arc<Stream>>> {
    static H: OnceLock<Mutex<HashMap<String, Arc<Stream>>>> = OnceLock::new();
    H.get_or_init(Default::default)
}
pub fn record_dir(m: &FlowMarket) -> PathBuf {
    dw_core::paths::data("charts/depth").join(format!("{}-{}", if m.venue == Venue::BinanceUsdm { "usdm" } else { "spot" }, m.symbol))
}

/// Chart `id` holds the depth stream of `symbol` until close(id). record / keepDays: the heatmap's settings.
pub fn open(id: &str, symbol: &str, record: bool, keep_days: i64) -> Result<(), String> {
    let m = FlowMarket::from_chart_symbol(symbol).ok_or_else(|| "The heatmap needs a Binance order book (spot or USD-M perpetual)".to_string())?;
    let s = {
        let mut reg = registry().lock();
        match reg.get(&m.key()).and_then(|w| w.upgrade()) {
            Some(s) => s,
            None => {
                reg.retain(|_, w| w.strong_count() > 0);
                let shared = Arc::new(Shared {
                    market: m.clone(),
                    state: Mutex::new(State {
                        scale: TickScale::new(Decimal::default()), book: OrderBook::default(), sync: BookSync::new(m.venue == Venue::BinanceUsdm),
                        sampler: DepthSampler::default(), live: VecDeque::new(), hist: VecDeque::new(), feed: "closed", error: String::new(), events: 0,
                        snapshots: 0, want_snapshot: false, record, keep_days: keep_days.max(1), writer: None,
                    }),
                });
                let s = Arc::new(Stream { shared: shared.clone(), task: Mutex::new(None) });
                *s.task.lock() = Some(tokio::spawn(run(shared)));
                reg.insert(m.key(), Arc::downgrade(&s));
                s
            }
        }
    };
    {
        let mut st = s.shared.state.lock();
        st.record = st.record || record;
        st.keep_days = st.keep_days.max(keep_days.max(1));
    }
    holders().lock().insert(id.to_string(), s);
    Ok(())
}
pub fn close(id: &str) {
    let s = holders().lock().remove(id);
    drop(s);
}
fn existing(m: &FlowMarket) -> Option<Arc<Stream>> { registry().lock().get(&m.key()).and_then(|w| w.upgrade()) }

// ------------------------------------------------------------------------------------------------ files
fn file_name(time_ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(time_ms).map(|d| d.format("%Y-%m-%dT%H.dwhm").to_string()).unwrap_or_default()
}
fn header(m: &FlowMarket, tick: &Decimal, interval_ms: u32) -> [u8; HEADER] {
    let mut h = [0u8; HEADER];
    h[0..8].copy_from_slice(b"DWHEATM1");
    h[8..10].copy_from_slice(&1u16.to_le_bytes());
    h[10..12].copy_from_slice(&(ROWS as u16).to_le_bytes());
    h[12..16].copy_from_slice(&(RECORD_BYTES as u32).to_le_bytes());
    h[16..20].copy_from_slice(&interval_ms.to_le_bytes());
    h[20..28].copy_from_slice(&tick.mant.to_le_bytes());
    h[28] = tick.exp as i8 as u8;
    h[29] = if m.venue == Venue::BinanceUsdm { 1 } else { 0 };
    let sym = m.symbol.as_bytes();
    h[30..30 + sym.len().min(16)].copy_from_slice(&sym[..sym.len().min(16)]);
    h
}
/// Hourly files of fixed-size records; a file of the hour with another header is moved aside, never appended to.
struct Writer {
    dir: PathBuf,
    head: [u8; HEADER],
    hour: i64,
    file: Option<std::io::BufWriter<std::fs::File>>,
    last_flush: i64,
}
impl Writer {
    fn new(dir: PathBuf, head: [u8; HEADER]) -> Self { Writer { dir, head, hour: i64::MIN, file: None, last_flush: 0 } }
    fn open_for(&mut self, hour_ms: i64) -> bool {
        self.flush();
        self.file = None;
        let _ = std::fs::create_dir_all(&self.dir);
        let path = self.dir.join(file_name(hour_ms));
        if let Ok(mut f) = std::fs::File::open(&path) {
            let mut h = [0u8; HEADER];
            let ok = f.read_exact(&mut h).is_ok() && h == self.head;
            if !ok {
                for n in 1..100 {
                    let aside = self.dir.join(format!("{}-{n}.dwhm", file_name(hour_ms).trim_end_matches(".dwhm")));
                    if !aside.exists() {
                        let _ = std::fs::rename(&path, aside);
                        break;
                    }
                }
            }
        }
        let Ok(mut f) = std::fs::OpenOptions::new().create(true).read(true).append(true).open(&path) else { return false };
        let len = f.metadata().map(|m| m.len()).unwrap_or(0);
        if len == 0 {
            if f.write_all(&self.head).is_err() {
                return false;
            }
        } else if len > HEADER as u64 && (len - HEADER as u64) % RECORD_BYTES as u64 != 0 {
            // a cut last record (a crash): cut it so the hour stays aligned on whole records
            let whole = HEADER as u64 + (len - HEADER as u64) / RECORD_BYTES as u64 * RECORD_BYTES as u64;
            drop(f);
            if let Ok(g) = std::fs::OpenOptions::new().write(true).open(&path) {
                let _ = g.set_len(whole);
            }
            let Ok(g) = std::fs::OpenOptions::new().append(true).open(&path) else { return false };
            f = g;
        }
        self.file = Some(std::io::BufWriter::new(f));
        self.hour = hour_ms;
        true
    }
    fn append(&mut self, r: &Record) {
        let hour = r.time_ms - r.time_ms.rem_euclid(3_600_000);
        if (hour != self.hour || self.file.is_none()) && !self.open_for(hour) {
            return;
        }
        let mut b = vec![0u8; RECORD_BYTES];
        r.to_bytes(&mut b);
        if self.file.as_mut().map(|f| f.write_all(&b).is_err()).unwrap_or(true) {
            self.file = None;
        }
        if r.time_ms - self.last_flush >= 5000 {
            self.flush();
            self.last_flush = r.time_ms;
        }
    }
    fn flush(&mut self) {
        if let Some(f) = self.file.as_mut() {
            if f.flush().is_err() {
                self.file = None;
            }
        }
    }
}
/// The records with from_ms ≤ time < to_ms in the hourly files of dir, in time order (files of another tick size left out).
pub fn load_range(dir: &std::path::Path, from_ms: i64, to_ms: i64, head: Option<&[u8; HEADER]>) -> Vec<Record> {
    let mut out = vec![];
    let mut h = from_ms - from_ms.rem_euclid(3_600_000);
    while h < to_ms {
        let path = dir.join(file_name(h));
        if let Ok(mut f) = std::fs::File::open(&path) {
            let mut hd = [0u8; HEADER];
            let same = f.read_exact(&mut hd).is_ok() && &hd[0..8] == b"DWHEATM1" && hd[12..16] == (RECORD_BYTES as u32).to_le_bytes()
                && head.map(|x| x[20..29] == hd[20..29]).unwrap_or(true);
            if same {
                let mut data = vec![];
                if f.seek(SeekFrom::Start(HEADER as u64)).is_ok() && f.read_to_end(&mut data).is_ok() {
                    for chunk in data.chunks_exact(RECORD_BYTES) {
                        let r = Record::from_bytes(chunk);
                        if r.time_ms >= from_ms && r.time_ms < to_ms {
                            out.push(r);
                        }
                    }
                }
            }
        }
        h += 3_600_000;
    }
    out.sort_by_key(|r| r.time_ms);
    out
}
/// Deletes the hourly files older than keep_days (by their name).
pub fn prune(dir: &std::path::Path, keep_days: i64, now: i64) -> usize {
    let cut = file_name(now - keep_days * 86_400_000);
    let mut n = 0;
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.ends_with(".dwhm") && name.len() >= 13 && name[..13] < cut[..13] && std::fs::remove_file(e.path()).is_ok() {
                n += 1;
            }
        }
    }
    n
}

// ------------------------------------------------------------------------------------------------ the stream
fn socket_urls(m: &FlowMarket) -> Vec<String> {
    let s = format!("{}@depth@100ms", m.symbol.to_lowercase());
    if m.venue == Venue::BinanceUsdm {
        return vec![format!("wss://fstream.binance.com/public/ws/{s}"), format!("wss://fstream.binance.com/ws/{s}")];
    }
    vec![format!("wss://stream.binance.com:9443/ws/{s}"), format!("wss://data-stream.binance.vision/ws/{s}")]
}
fn snapshot_urls(m: &FlowMarket) -> Vec<String> {
    if m.venue == Venue::BinanceUsdm {
        return vec![format!("https://fapi.binance.com/fapi/v1/depth?symbol={}&limit=1000", m.symbol)];
    }
    vec![
        format!("https://api.binance.com/api/v3/depth?symbol={}&limit=5000", m.symbol),
        format!("https://data-api.binance.vision/api/v3/depth?symbol={}&limit=5000", m.symbol),
    ]
}
fn levels(v: &Value, scale: &TickScale) -> Vec<BookLevel> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|l| {
                    let p = parse_decimal(l.get(0)?.as_str()?);
                    let q = l.get(1)?.as_str()?.parse::<f64>().ok()?;
                    Some(BookLevel { ticks: scale.try_ticks_of(&p)?, qty: q })
                })
                .collect()
        })
        .unwrap_or_default()
}

async fn run(sh: Arc<Shared>) {
    let mut fails = 0u32;
    let tick = loop {
        match fetch_tick_size(&sh.market).await {
            Ok(d) => break d,
            Err(e) => {
                sh.state.lock().error = e.message;
                tokio::time::sleep(Duration::from_millis(300_000u64.min(10_000u64 << fails.min(5)))).await;
                fails += 1;
            }
        }
    };
    let dir = record_dir(&sh.market);
    let head = header(&sh.market, &tick, 1000);
    {
        let mut st = sh.state.lock();
        st.scale = TickScale::new(tick);
        st.error.clear();
        let keep = st.keep_days;
        prune(&dir, keep, now_ms());
        // the last 6 hours from the files: the history ring
        let now = now_ms();
        let recs = load_range(&dir, now - HISTORY_COLUMNS as i64 * 1000, now, Some(&head));
        st.hist.extend(recs);
        st.writer = Some(Writer::new(dir, head));
    }
    tokio::join!(socket_loop(sh.clone()), snapshot_loop(sh.clone()), sample_loop(sh.clone()));
}

async fn socket_loop(sh: Arc<Shared>) {
    let urls = socket_urls(&sh.market);
    let mut fails = 0u32;
    loop {
        sh.state.lock().feed = "connecting";
        let mut opened = false;
        for url in &urls {
            let host = url::Url::parse(url).ok().and_then(|u| u.host_str().map(String::from)).unwrap_or_default();
            if dw_core::sources::is_host_disabled(&host) {
                continue;
            }
            let Ok(mut req) = tokio_tungstenite::tungstenite::client::IntoClientRequest::into_client_request(url.as_str()) else { continue };
            if let Ok(v) = dw_core::net::USER_AGENT.parse() {
                req.headers_mut().insert("User-Agent", v);
            }
            let Ok(Ok((ws, _))) = tokio::time::timeout(Duration::from_secs(10), tokio_tungstenite::connect_async(req)).await else { continue };
            opened = true;
            dw_core::sources::record_result(&host, true, "");
            {
                let mut st = sh.state.lock();
                st.feed = "open";
                let State { sync, book, .. } = &mut *st;
                sync.reset(book);
                st.want_snapshot = true;
            }
            fails = 0;
            let (mut tx, mut rx) = ws.split();
            let mut ping = tokio::time::interval(Duration::from_secs(30));
            let renew = tokio::time::sleep(Duration::from_secs((23 * 60 + 50) * 60));
            tokio::pin!(renew);
            loop {
                tokio::select! {
                    m = rx.next() => match m {
                        Some(Ok(Message::Text(t))) => on_message(&sh, t.as_bytes()),
                        Some(Ok(Message::Ping(d))) => { let _ = tx.send(Message::Pong(d)).await; }
                        Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                        _ => {}
                    },
                    _ = ping.tick() => { if tx.send(Message::Ping(Vec::new().into())).await.is_err() { break } },
                    _ = &mut renew => break,
                }
            }
            break;
        }
        {
            let mut st = sh.state.lock();
            st.feed = "closed";
            let State { sync, book, .. } = &mut *st;
            sync.reset(book);
        }
        if !opened {
            fails += 1;
        }
        tokio::time::sleep(Duration::from_millis(60_000u64.min(1000u64 << fails.min(6)))).await;
    }
}

fn on_message(sh: &Shared, body: &[u8]) {
    let Ok(v) = serde_json::from_slice::<Value>(body) else { return };
    let mut st = sh.state.lock();
    if !st.scale.valid() {
        return;
    }
    let e = DepthDiff {
        first: v["U"].as_i64().unwrap_or(0), last: v["u"].as_i64().unwrap_or(0), prev: v["pu"].as_i64().unwrap_or(-1), event_ms: v["E"].as_i64().unwrap_or(0),
        bids: levels(&v["b"], &st.scale), asks: levels(&v["a"], &st.scale),
    };
    st.events += 1;
    let State { sync, book, .. } = &mut *st;
    if sync.on_event(e, book) == SyncResult::Gap {
        st.want_snapshot = true;
    }
}

async fn snapshot_loop(sh: Arc<Shared>) {
    let mut fails = 0u32;
    loop {
        tokio::time::sleep(Duration::from_millis(250)).await;
        let want = { let st = sh.state.lock(); st.want_snapshot && st.feed == "open" && st.sync.buffered() > 0 };
        if !want {
            continue;
        }
        let mut body = None;
        for url in snapshot_urls(&sh.market) {
            let host = fetch::host_of(&url);
            if fetch::is_host_down(&host) {
                continue;
            }
            let r = dw_core::net::Request::get(&url).no_store().stale_on_error(false).timeout_ms(fetch::timeout_ms());
            let rep = fetch::send(r).await;
            fetch::note_host_result(&host, &rep);
            if (200..300).contains(&rep.status) {
                body = serde_json::from_slice::<Value>(&rep.body).ok();
                break;
            }
            sh.state.lock().error = if rep.status > 0 { format!("{host} returned HTTP {}", rep.status) } else { format!("{host} couldn't be reached ({})", rep.error) };
        }
        let Some(v) = body else {
            fails += 1;
            tokio::time::sleep(Duration::from_millis(300_000u64.min(10_000u64 << fails.min(5)))).await;
            continue;
        };
        let res = {
            let mut st = sh.state.lock();
            let (bids, asks) = (levels(&v["bids"], &st.scale), levels(&v["asks"], &st.scale));
            let id = v["lastUpdateId"].as_i64().unwrap_or(0);
            st.snapshots += 1;
            let State { sync, book, .. } = &mut *st;
            let r = sync.on_snapshot(id, &bids, &asks, book);
            st.want_snapshot = r != SyncResult::Synced;
            if r == SyncResult::Synced {
                st.error.clear();
            }
            r
        };
        if res == SyncResult::Synced {
            fails = 0;
            // the next resync no sooner than 10 s from now
            tokio::time::sleep(Duration::from_secs(10)).await;
        } else {
            fails += 1;
            tokio::time::sleep(Duration::from_millis(300_000u64.min(3000u64 << fails.min(6)))).await;
        }
    }
}

async fn sample_loop(sh: Arc<Shared>) {
    let mut iv = tokio::time::interval(Duration::from_millis(SAMPLE_MS as u64));
    iv.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        iv.tick().await;
        let t = now_ms() / SAMPLE_MS * SAMPLE_MS;
        let mut st = sh.state.lock();
        let synced = st.sync.synced;
        let State { sampler, book, .. } = &mut *st;
        let r = sampler.sample(book, synced, t);
        if t % 1000 == 0 {
            if st.record {
                if let Some(w) = st.writer.as_mut() {
                    w.append(&r);
                }
            }
            st.hist.push_back(r.clone());
            while st.hist.len() > HISTORY_COLUMNS {
                st.hist.pop_front();
            }
        }
        st.live.push_back(r);
        while st.live.len() > LIVE_COLUMNS {
            st.live.pop_front();
        }
    }
}

// ------------------------------------------------------------------------------------------------ the picture
fn status_text(st: &State) -> String {
    if st.feed != "open" {
        return if st.error.is_empty() { "connecting…".into() } else { "reconnecting…".into() };
    }
    if !st.sync.synced {
        return "syncing the order book…".into();
    }
    if st.record { "recording".into() } else { String::new() }
}

fn lower_bound(r: &VecDeque<Record>, t: i64) -> usize {
    let (mut lo, mut hi) = (0usize, r.len());
    while lo < hi {
        let m = (lo + hi) / 2;
        if r[m].time_ms < t { lo = m + 1 } else { hi = m }
    }
    lo
}

/// The heatmap of the area on screen: `xTimes` (W + 1 times in ms, the pixel columns' edges), `prices` (H + 1 prices,
/// the pixel rows' edges from the top), the heatmap's inputs; `from` > 0 redraws only the columns from there (the newest)
/// with the contrast given (low, high) instead of measuring it. Answers one byte per pixel (0 transparent, 1…253 the
/// ramp, 254 hatched: no data), the 256 colours (RGBA), the best bid / ask per column (prices) and the newest time drawn.
pub fn frame(a: &Value) -> Result<Value, String> {
    let symbol = a["symbol"].as_str().unwrap_or("");
    let m = FlowMarket::from_chart_symbol(symbol).ok_or("The heatmap needs a Binance order book (spot or USD-M perpetual)")?;
    let Some(s) = existing(&m) else { return Ok(json!({ "ready": false, "status": "connecting…" })) };
    let inp = &a["inputs"];
    let xt: Vec<i64> = a["xTimes"].as_array().map(|v| v.iter().map(|x| x.as_f64().unwrap_or(0.0) as i64).collect()).unwrap_or_default();
    let prices: Vec<f64> = a["prices"].as_array().map(|v| v.iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect()).unwrap_or_default();
    if xt.len() < 2 || prices.len() < 2 {
        return Ok(json!({ "ready": false, "status": "" }));
    }
    let (w, h) = (xt.len() - 1, prices.len() - 1);
    let from = (a["from"].as_u64().unwrap_or(0) as usize).min(w);
    let cutoff = a["cutoffMs"].as_i64().unwrap_or(i64::MAX);
    let st = s.shared.state.lock();
    let status = status_text(&st);
    if !st.scale.valid() || (st.live.is_empty() && st.hist.is_empty()) {
        return Ok(json!({ "ready": false, "status": status }));
    }
    let tick = st.scale.step;
    // tick range of every pixel row (a price step widens it to whole steps)
    let step_ticks = inp["step"].as_f64().filter(|x| *x > 0.0).map(|x| (x / tick).clamp(1.0, (1i64 << 40) as f64).round() as i64).unwrap_or(0);
    let to_ticks = |v: f64| ((v / tick).clamp(-4e18, 4e18) + 0.5).floor() as i64;
    let (mut top, mut bot) = (vec![0i64; h], vec![0i64; h]);
    for y in 0..h {
        let (a1, b1) = (to_ticks(prices[y]), to_ticks(prices[y + 1]));
        let mut t = a1.max(b1);
        let mut b = a1.min(b1) + if a1 != b1 { 1 } else { 0 };
        if b > t { b = t }
        if step_ticks > 1 {
            if t - b + 1 < step_ticks {
                b = (b + (t - b) / 2).div_euclid(step_ticks) * step_ticks;
                t = b + step_ticks - 1;
            } else {
                b = b.div_euclid(step_ticks) * step_ticks;
                t = t.div_euclid(step_ticks) * step_ticks + step_ticks - 1;
            }
        }
        top[y] = t;
        bot[y] = b;
    }
    let newest = (cutoff - 1).min(st.live.back().or(st.hist.back()).map(|r| r.time_ms).unwrap_or(0));
    let live_start = st.live.front().map(|r| r.time_ms).unwrap_or(i64::MAX);
    let hist_start = st.hist.front().map(|r| r.time_ms).unwrap_or(i64::MAX);
    // older than the history in memory: the recorded files
    let disk: Vec<Record> = if xt[from] < hist_start.min(live_start) {
        let head = header(&m, &st.scale.tick, 1000);
        load_range(&record_dir(&m), xt[from], hist_start.min(live_start).min(xt[w]), Some(&head))
    } else {
        vec![]
    };
    let sum = inp["combine"].as_str() == Some("Sum");
    let mut codes = vec![NO_DATA; (w - from) * h];
    let mut bid = vec![Value::Null; w - from];
    let mut ask = vec![Value::Null; w - from];
    let mut col = vec![0u16; h];
    let mut merged: Vec<Record> = vec![];
    for x in from..w {
        let (t0, t1) = (xt[x], xt[x + 1]);
        if t0 > newest {
            continue;
        }
        let use_live = t1 > live_start;
        let (src, span): (Vec<&Record>, i64) = if use_live || t0 >= hist_start {
            let ring = if use_live { &st.live } else { &st.hist };
            let span = if use_live { 250 } else { 2500 };
            let a0 = lower_bound(ring, t0);
            let b0 = lower_bound(ring, t1.min(cutoff));
            if a0 == b0 {
                (if a0 > 0 && t0 - ring[a0 - 1].time_ms < span && ring[a0 - 1].time_ms < cutoff { vec![&ring[a0 - 1]] } else { vec![] }, span)
            } else {
                (ring.range(a0..b0).collect(), span)
            }
        } else {
            let a0 = disk.partition_point(|r| r.time_ms < t0);
            let b0 = disk.partition_point(|r| r.time_ms < t1.min(cutoff));
            if a0 == b0 {
                (if a0 > 0 && t0 - disk[a0 - 1].time_ms < 2500 { vec![&disk[a0 - 1]] } else { vec![] }, 2500)
            } else {
                (disk[a0..b0].iter().collect(), 2500)
            }
        };
        let _ = span;
        // runs of records on the same band merged into one (largest code per row, the newest best bid / ask)
        merged.clear();
        let mut i = 0;
        while i < src.len() {
            let first = src[i];
            let mut j = i + 1;
            while j < src.len() && src[j].base_ticks == first.base_ticks && src[j].row_ticks == first.row_ticks && (src[j].flags & MISSING) == (first.flags & MISSING) {
                j += 1;
            }
            let mut mr = first.clone();
            for r in &src[i + 1..j] {
                for (c, d) in mr.codes.iter_mut().zip(r.codes.iter()) {
                    *c = (*c).max(*d);
                }
            }
            let last = src[j - 1];
            mr.time_ms = last.time_ms;
            mr.best_bid = last.best_bid;
            mr.best_ask = last.best_ask;
            merged.push(mr);
            i = j;
        }
        let refs: Vec<&Record> = merged.iter().collect();
        raster_codes(&refs, &top, &bot, sum, &mut col);
        for y in 0..h {
            codes[y * (w - from) + (x - from)] = col[y];
        }
        if let Some(r) = refs.last() {
            if r.flags & MISSING == 0 && r.best_bid != 0 && r.best_ask != 0 {
                bid[x - from] = json!(st.scale.price_of(r.best_bid));
                ask[x - from] = json!(st.scale.price_of(r.best_ask));
            }
        }
    }
    drop(st);
    // the contrast from what is drawn (a quantity in the settings wins over its percentile); given on an update
    let (low, high) = if from > 0 && a["low"].as_u64().is_some() {
        (a["low"].as_u64().unwrap() as u16, a["high"].as_u64().unwrap_or(65535) as u16)
    } else {
        let mut hist = vec![0u32; 65536];
        for &c in &codes {
            if c != NO_DATA && c != HATCH {
                hist[c as usize] += 1;
            }
        }
        let (mut lo, mut hi) = contrast_of(&hist, inp["low"].as_f64().unwrap_or(50.0), inp["high"].as_f64().unwrap_or(99.5));
        if let Some(q) = inp["minQty"].as_f64().filter(|q| *q > 0.0) { lo = encode_qty(q) }
        if let Some(q) = inp["maxQty"].as_f64().filter(|q| *q > 0.0) { hi = encode_qty(q) }
        (lo, hi)
    };
    let linear = inp["scale"].as_str() == Some("Linear");
    let gamma = inp["gamma"].as_f64().unwrap_or(1.4);
    let pal = palette(inp["palette"].as_str().unwrap_or("Deep"));
    // codes → 1 byte: 0 transparent, 1…253 the ramp, 254 no data (hatched)
    let mut idx = vec![0u8; codes.len()];
    for (o, &c) in idx.iter_mut().zip(codes.iter()) {
        *o = if c == HATCH { 254 } else { ramp(c, low, high, linear, gamma).map(|t| 1 + (t * 252.0).round() as u8).unwrap_or(0) };
    }
    let colours: Vec<u32> = (0..256u32).map(|k| if k == 0 { 0 } else if k == 254 { 0x40202020 } else if k == 255 { 0 } else { colour_at(&pal, (k - 1) as f64 / 252.0, 1.0) }).collect();
    use base64::Engine as _;
    Ok(json!({
        "ready": true, "status": status, "w": w, "h": h, "from": from, "low": low, "high": high, "newest": newest,
        "idx": base64::engine::general_purpose::STANDARD.encode(&idx), "colours": colours, "bid": bid, "ask": ask,
    }))
}
