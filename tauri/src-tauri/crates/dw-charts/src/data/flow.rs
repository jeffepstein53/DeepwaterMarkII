//! Order flow: the executed trades of one Binance market, live and recent history, shared by every chart that needs
//! them (footprint, Big Trades). Port of src/charts/data/TradeStream + BinanceFeed (trades) and of the Charts tab's
//! FootprintFeed / BigTradesModel, which run here (Rust) so the UI only draws.
//!
//! What a stream does, in order: tick size (exchangeInfo) → live socket (<symbol>@aggTrade) → history from REST, newest
//! first, until the budget (trades kept from before the chart opened; live trades come on top, up to 2× the budget,
//! then the oldest go). Gaps (a reconnect, a page that failed) are filled from REST before more history. Reconnects
//! back off 1 s, 2 s, 4 s … 60 s; a connection that stayed up a minute resets that. Binance closes every socket after
//! 24 h: the stream reconnects itself at 23 h 50. REST 429 / 418 pause the history for a minute / five minutes.
//!
//! Hosts (declared in providers.rs / live_feed.rs): api.binance.com, data-api.binance.vision, fapi.binance.com (REST:
//! aggTrades weight 4 spot / 20 futures, paced 300 ms / 1 s), stream.binance.com:9443, data-stream.binance.vision,
//! fstream.binance.com (WebSocket).
//!
//! Event `charts.flow` { symbol, market, appended, history, status } at most every 100 ms while something changed;
//! `charts.flow.bigTradeAlert` { symbol, ...bubble } for a live order at least alertFactor × its threshold.
use super::fetch::{self, GetOpts};
use crate::core::flow::big_trades::{self as bt, AggregatedTrade, Aggregator, AggregatorParams, Detector, DetectorParams, Mode};
use crate::core::flow::binance_msg::{parse_agg_trade, parse_agg_trades_page, AggTrade};
use crate::core::flow::footprint::{analyze, BucketFn, FootprintBook, FootprintCandle, FootprintParams, FootprintView};
use crate::core::flow::fp_archive::{group_125_at_least, merge, min_group, tick_candle, Minute};
use crate::core::flow::ticks::{parse_decimal_prefix, Decimal, TickScale};
use crate::core::flow::trades::{Side, SideClassifier, SideFrom, Trade, TradeTape};
use crate::core::series;
use futures::{SinkExt, StreamExt};
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock, Weak};
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;

pub const DEFAULT_BUDGET: usize = 300_000;

// ------------------------------------------------------------------------------------------------ markets, endpoints

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Venue {
    BinanceSpot,
    BinanceUsdm,
}

/// A market whose trades we can stream: "BINANCE:BTCUSDT" (spot), "BINANCE:BTCUSDT.P" (USD-M perpetual).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowMarket {
    pub venue: Venue,
    pub symbol: String,
}

impl FlowMarket {
    pub fn from_chart_symbol(chart_symbol: &str) -> Option<FlowMarket> {
        let mut s = chart_symbol.trim().to_uppercase();
        if let Some((ex, rest)) = s.split_once(':') {
            if ex != "BINANCE" {
                return None;
            }
            s = rest.to_string();
        }
        let mut venue = Venue::BinanceSpot;
        if let Some(b) = s.strip_suffix(".P") {
            venue = Venue::BinanceUsdm;
            s = b.to_string();
        }
        let ok = (2..=20).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
        ok.then_some(FlowMarket { venue, symbol: s })
    }
    /// "binance-spot:BTCUSDT" / "binance-usdm:BTCUSDT"
    pub fn key(&self) -> String {
        format!("{}{}", if self.venue == Venue::BinanceUsdm { "binance-usdm:" } else { "binance-spot:" }, self.symbol)
    }
    pub fn chart_symbol(&self) -> String {
        format!("BINANCE:{}{}", self.symbol, if self.venue == Venue::BinanceUsdm { ".P" } else { "" })
    }
}

/// In the order to try. Futures market streams moved to /market/ws/ (the legacy /ws/ path stopped sending aggTrade).
pub fn trade_socket_urls(m: &FlowMarket) -> Vec<String> {
    let stream = format!("{}@aggTrade", m.symbol.to_lowercase());
    if m.venue == Venue::BinanceUsdm {
        return vec![format!("wss://fstream.binance.com/market/ws/{stream}")];
    }
    vec![format!("wss://stream.binance.com:9443/ws/{stream}"), format!("wss://data-stream.binance.vision/ws/{stream}")]
}
pub fn rest_bases(m: &FlowMarket) -> Vec<&'static str> {
    if m.venue == Venue::BinanceUsdm {
        return vec!["https://fapi.binance.com/fapi/v1"];
    }
    vec!["https://api.binance.com/api/v3", "https://data-api.binance.vision/api/v3"]
}
pub fn agg_trades_path(m: &FlowMarket, from_id: i64, limit: i64) -> String {
    let mut p = format!("/aggTrades?symbol={}&limit={}", m.symbol, limit.clamp(1, 1000));
    if from_id >= 0 {
        p += &format!("&fromId={from_id}");
    }
    p
}
/// Pause between two history pages: spot 4 weight × 200/min of 6000/min; futures 20 × 60/min of 2400/min.
pub fn history_pace_ms(m: &FlowMarket) -> u64 {
    if m.venue == Venue::BinanceUsdm {
        1000
    } else {
        300
    }
}
fn capacity_for(budget: usize) -> usize {
    (budget * 2).max(4096)
}
fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Which spot REST base answered last (both are the same exchange; keep using the one that works).
static SPOT_REST_IDX: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Debug)]
pub struct RestError {
    pub message: String,
    pub status: u16,
}

/// One REST page of trades, ascending: from_id >= 0 → from that id; < 0 → the latest ones. 429 / 418 / 400 never hop.
pub async fn fetch_trades(m: &FlowMarket, from_id: i64, limit: i64) -> Result<Vec<AggTrade>, RestError> {
    let bases = rest_bases(m);
    let spot = m.venue == Venue::BinanceSpot;
    let first = if spot { SPOT_REST_IDX.load(Ordering::Relaxed) % bases.len() } else { 0 };
    let path = agg_trades_path(m, from_id, limit);
    let mut last = RestError { message: String::new(), status: 0 };
    for tried in 0..bases.len() {
        let idx = (first + tried) % bases.len();
        let url = format!("{}{path}", bases[idx]);
        let host = fetch::host_of(&url);
        if fetch::is_host_down(&host) {
            last = RestError { message: format!("{host} couldn't be reached (skipped for a minute)"), status: 0 };
            continue;
        }
        let r = dw_core::net::Request::get(&url).no_store().stale_on_error(false).timeout_ms(fetch::timeout_ms());
        let rep = fetch::send(r).await;
        fetch::note_host_result(&host, &rep);
        if matches!(rep.status, 429 | 418 | 400) {
            return Err(RestError { message: format!("{host} returned HTTP {}", rep.status), status: rep.status });
        }
        if !(200..300).contains(&rep.status) {
            last = RestError {
                message: if rep.status > 0 { format!("{host} returned HTTP {}", rep.status) } else { format!("{host} couldn't be reached ({})", rep.error) },
                status: rep.status,
            };
            continue;
        }
        let mut page = Vec::with_capacity(1000);
        if !parse_agg_trades_page(&rep.body, &mut page) {
            return Err(RestError { message: format!("{host} sent trades we can't read"), status: 502 });
        }
        if spot {
            SPOT_REST_IDX.store(idx, Ordering::Relaxed);
        }
        return Ok(page);
    }
    Err(last)
}

/// The market's PRICE_FILTER tickSize. Spot asks the other base when one fails (not for 400 / 429 / 418).
pub async fn fetch_tick_size(m: &FlowMarket) -> Result<Decimal, RestError> {
    let fut = m.venue == Venue::BinanceUsdm;
    let bases = rest_bases(m);
    let first = if fut { 0 } else { SPOT_REST_IDX.load(Ordering::Relaxed) % 2 };
    let mut tried = 0;
    loop {
        let idx = (first + tried) % bases.len();
        // futures has no symbol filter: the whole list (~1 MB), cached 6 h
        let url = if fut { "https://fapi.binance.com/fapi/v1/exchangeInfo".to_string() } else { format!("{}/exchangeInfo?symbol={}", bases[idx], m.symbol) };
        match fetch::get_json(&url, &[], GetOpts { ttl_sec: if fut { 6 * 3600 } else { 24 * 3600 }, stale_on_error: true }).await {
            Err(e) => {
                let st = e.status;
                if !fut && tried + 1 < bases.len() && !matches!(st, 400 | 429 | 418) {
                    tried += 1;
                    continue;
                }
                return Err(RestError { message: e.message, status: st });
            }
            Ok(v) => {
                if !fut {
                    SPOT_REST_IDX.store(idx, Ordering::Relaxed);
                }
                for s in v["symbols"].as_array().into_iter().flatten() {
                    if s["symbol"].as_str() != Some(&m.symbol) {
                        continue;
                    }
                    for f in s["filters"].as_array().into_iter().flatten() {
                        if f["filterType"].as_str() != Some("PRICE_FILTER") {
                            continue;
                        }
                        let (d, _) = parse_decimal_prefix(f["tickSize"].as_str().unwrap_or("").as_bytes());
                        if d.ok && d.mant > 0 {
                            return Ok(d);
                        }
                    }
                }
                return Err(RestError { message: format!("Binance doesn't list {} (no tick size)", m.symbol), status: 404 });
            }
        }
    }
}

// ------------------------------------------------------------------------------------------------ stream state

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeedState {
    Closed,
    Connecting,
    Open,
}

#[derive(Clone, Debug)]
pub struct Status {
    pub feed: FeedState,
    /// live connections lost (planned 24 h renewals not counted)
    pub reconnects: i64,
    /// budget reached, or the exchange has no older trades
    pub history_done: bool,
    pub budget: usize,
    pub live_trades: i64,
    /// some side came from the quote or tick rule (never on Binance)
    pub approximate: bool,
    /// last problem, for the legend ("" = none)
    pub error: String,
}

const APPENDED: u8 = 1;
const HISTORY: u8 = 2;
const STATUS: u8 = 4;

struct FpFeed {
    book: FootprintBook,
    last_id: i64,
    ins_gen: u64,
    used: i64,
}

#[derive(Clone, Copy, PartialEq)]
pub struct BigConfig {
    pub agg: AggregatorParams,
    pub det: DetectorParams,
    /// live alerts: an order at least factor × its threshold, from the last minute (≤ 0: off)
    pub alert_factor: f64,
}

#[derive(Clone, Copy)]
pub struct Bubble {
    pub a: AggregatedTrade,
    /// the minimum it passed (the bubble's size reference)
    pub threshold: f64,
}

struct BigModel {
    cfg: BigConfig,
    agg: Aggregator,
    det: Detector,
    bubbles: Vec<Bubble>,
    last_id: i64,
    last_trade_ms: i64,
    last_trade_wall: i64,
    ins_gen: u64,
    built: bool,
    built_at: i64,
    used: i64,
}

struct State {
    scale: TickScale,
    tape: Option<TradeTape>,
    classifier: SideClassifier,
    status: Status,
    budget: usize,
    latest_done: bool,
    history_end: bool,
    gap_no_progress: i32,
    rest_fails: u32,
    opened_at: i64,
    dirty: u8,
    footprints: HashMap<String, FpFeed>,
    big: HashMap<String, BigModel>,
}

impl State {
    fn set_error(&mut self, e: &str) {
        if self.status.error != e {
            self.status.error = e.to_string();
            self.dirty |= STATUS;
        }
    }
    /// Insertions before the end (history, filled gaps, a rebuilt tape) change this; drops at the front don't.
    fn ins_gen(&self) -> u64 {
        self.tape.as_ref().map(|t| t.generation() - t.dropped()).unwrap_or(0)
    }
}

struct Shared {
    market: FlowMarket,
    state: Mutex<State>,
    wake: tokio::sync::Notify,
}

/// A stream of one market; dropping the last handle closes its socket and stops its REST pump.
pub struct Stream {
    shared: Arc<Shared>,
    task: Mutex<Option<tokio::task::JoinHandle<()>>>,
}
impl Drop for Stream {
    fn drop(&mut self) {
        if let Some(t) = self.task.lock().take() {
            t.abort();
        }
    }
}

fn registry() -> &'static Mutex<HashMap<String, Weak<Stream>>> {
    static R: OnceLock<Mutex<HashMap<String, Weak<Stream>>>> = OnceLock::new();
    R.get_or_init(Default::default)
}
/// chart id → the stream it holds
fn holders() -> &'static Mutex<HashMap<String, Arc<Stream>>> {
    static H: OnceLock<Mutex<HashMap<String, Arc<Stream>>>> = OnceLock::new();
    H.get_or_init(Default::default)
}

/// The stream of this market (made on first use). A larger budget than the stream's raises it.
pub fn acquire(m: &FlowMarket, budget: usize) -> Arc<Stream> {
    let budget = budget.max(1000);
    let mut reg = registry().lock();
    if let Some(s) = reg.get(&m.key()).and_then(|w| w.upgrade()) {
        raise_budget(&s.shared, budget);
        return s;
    }
    reg.retain(|_, w| w.strong_count() > 0);
    let shared = Arc::new(Shared {
        market: m.clone(),
        state: Mutex::new(State {
            scale: TickScale::default(),
            tape: None,
            classifier: SideClassifier::default(),
            status: Status { feed: FeedState::Closed, reconnects: 0, history_done: false, budget, live_trades: 0, approximate: false, error: String::new() },
            budget,
            latest_done: false,
            history_end: false,
            gap_no_progress: 0,
            rest_fails: 0,
            opened_at: 0,
            dirty: 0,
            footprints: HashMap::new(),
            big: HashMap::new(),
        }),
        wake: tokio::sync::Notify::new(),
    });
    let s = Arc::new(Stream { shared: shared.clone(), task: Mutex::new(None) });
    *s.task.lock() = Some(tokio::spawn(run(shared)));
    reg.insert(m.key(), Arc::downgrade(&s));
    s
}

/// The stream of a market if some chart holds it.
fn existing(m: &FlowMarket) -> Option<Arc<Stream>> {
    registry().lock().get(&m.key()).and_then(|w| w.upgrade())
}

/// Chart `id` uses the trades of `symbol` until close(id) (or another open with the same id).
pub fn open(id: &str, symbol: &str, budget: usize) -> Result<(), String> {
    let m = FlowMarket::from_chart_symbol(symbol).ok_or_else(|| format!("Order flow needs a Binance market (spot or .P perpetual), not {symbol}"))?;
    let s = acquire(&m, budget);
    holders().lock().insert(id.to_string(), s);
    Ok(())
}
pub fn close(id: &str) {
    let s = holders().lock().remove(id);
    drop(s);
}

fn raise_budget(sh: &Shared, budget: usize) {
    let mut st = sh.state.lock();
    if budget <= st.budget {
        return;
    }
    st.budget = budget;
    st.status.budget = budget;
    st.status.history_done = false;
    if let Some(tape) = &st.tape {
        if tape.capacity() < capacity_for(budget) {
            // a bigger ring: copy the trades over (the gaps are the id jumps, so they come back the same)
            let all: Vec<Trade> = tape.iter().copied().collect();
            let mut bigger = TradeTape::new(capacity_for(budget));
            bigger.merge(&all, usize::MAX);
            // a fresh tape restarts its counters: models compare insertion generations, so force their rebuild
            for f in st.footprints.values_mut() {
                f.last_id = -1;
            }
            for b in st.big.values_mut() {
                b.built = false;
            }
            st.tape = Some(bigger);
            st.dirty |= HISTORY;
        }
    }
    st.dirty |= STATUS;
    drop(st);
    sh.wake.notify_one();
}

fn to_trade(scale: &TickScale, a: &AggTrade) -> Trade {
    Trade {
        id: a.id,
        time_ms: a.time_ms,
        ticks: scale.ticks_of(&a.price),
        qty: a.qty.to_f64(),
        // Binance: m = the buyer was the maker → the seller was the aggressor
        side: if a.buyer_maker { Side::Sell } else { Side::Buy },
        from: SideFrom::Exact,
    }
}

fn on_trade(sh: &Shared, a: &AggTrade) {
    let mut st = sh.state.lock();
    let st = &mut *st;
    let Some(tape) = st.tape.as_mut() else { return };
    let mut t = to_trade(&st.scale, a);
    t.side = st.classifier.classify(t.ticks, t.side, None);
    t.from = st.classifier.last_from();
    st.status.live_trades += 1;
    let gaps_before = tape.gaps().len();
    if !tape.append(&t) {
        return;
    }
    let grew = tape.gaps().len() > gaps_before;
    if st.classifier.approximate() && !st.status.approximate {
        st.status.approximate = true;
        st.dirty |= STATUS;
    }
    st.dirty |= APPENDED;
    if grew {
        sh.wake.notify_one();
    }
}

// ------------------------------------------------------------------------------------------------ tasks

async fn run(sh: Arc<Shared>) {
    let mut fails = 0u32;
    let tick = loop {
        match fetch_tick_size(&sh.market).await {
            Ok(d) => break d,
            Err(e) => {
                // no tick size, no price grid: try again later (10 s, 20 s … 5 min)
                sh.state.lock().set_error(&e.message);
                emit_status(&sh, 0);
                let delay = 300_000u64.min(10_000u64 << fails.min(5));
                fails += 1;
                tokio::time::sleep(Duration::from_millis(delay)).await;
            }
        }
    };
    {
        let mut st = sh.state.lock();
        st.scale = TickScale::new(tick);
        st.tape = Some(TradeTape::new(capacity_for(st.budget)));
        st.set_error("");
        st.dirty |= STATUS | HISTORY;
    }
    sh.wake.notify_one();
    tokio::join!(socket_loop(sh.clone()), pump_loop(sh.clone()), notify_loop(sh.clone()));
}

enum SessionEnd {
    NeverOpened,
    Closed(String),
    Renewed,
}

async fn socket_session(sh: &Shared, url: &str) -> SessionEnd {
    let host = url::Url::parse(url).ok().and_then(|u| u.host_str().map(String::from)).unwrap_or_default();
    let mut req = match tokio_tungstenite::tungstenite::client::IntoClientRequest::into_client_request(url) {
        Ok(r) => r,
        Err(_) => return SessionEnd::NeverOpened,
    };
    if let Ok(v) = dw_core::net::USER_AGENT.parse() {
        req.headers_mut().insert("User-Agent", v);
    }
    let conn = tokio::time::timeout(Duration::from_secs(10), tokio_tungstenite::connect_async(req)).await;
    let Ok(Ok((ws, _))) = conn else { return SessionEnd::NeverOpened };
    dw_core::sources::record_result(&host, true, "");
    {
        let mut st = sh.state.lock();
        st.status.feed = FeedState::Open;
        st.opened_at = now_ms();
        if st.status.error.starts_with("live:") {
            st.status.error.clear();
        }
        st.dirty |= STATUS;
    }
    let (mut tx, mut rx) = ws.split();
    let mut ping = tokio::time::interval(Duration::from_secs(30));
    ping.tick().await;
    let mut waiting_pong: Option<tokio::time::Instant> = None;
    // Binance cuts every socket at 24 h: renewed before
    let renew = tokio::time::sleep(Duration::from_secs((23 * 60 + 50) * 60));
    tokio::pin!(renew);
    loop {
        let deadline = waiting_pong.map(|t| t + Duration::from_secs(15));
        tokio::select! {
            m = rx.next() => match m {
                Some(Ok(Message::Text(t))) => {
                    if let Some(a) = parse_agg_trade(t.as_bytes()) {
                        on_trade(sh, &a);
                    }
                }
                Some(Ok(Message::Pong(_))) => waiting_pong = None,
                Some(Ok(Message::Ping(d))) => { let _ = tx.send(Message::Pong(d)).await; }
                Some(Ok(Message::Close(f))) => return SessionEnd::Closed(f.map(|f| f.reason.to_string()).filter(|r| !r.is_empty()).unwrap_or_else(|| "closed by the server".into())),
                None => return SessionEnd::Closed("closed by the server".into()),
                Some(Err(e)) => return SessionEnd::Closed(e.to_string()),
                _ => {}
            },
            _ = ping.tick() => {
                if waiting_pong.is_some() { return SessionEnd::Closed("no answer to ping".into()); }
                waiting_pong = Some(tokio::time::Instant::now());
                if tx.send(Message::Ping(Vec::new().into())).await.is_err() { return SessionEnd::Closed("connection lost".into()); }
            },
            _ = async { match deadline { Some(d) => tokio::time::sleep_until(d).await, None => futures::future::pending::<()>().await } } => {
                return SessionEnd::Closed("no answer to ping".into());
            }
            _ = &mut renew => return SessionEnd::Renewed,
        }
    }
}

async fn socket_loop(sh: Arc<Shared>) {
    let urls = trade_socket_urls(&sh.market);
    let mut good = 0usize;
    let mut fails = 0u32;
    loop {
        {
            let mut st = sh.state.lock();
            st.status.feed = FeedState::Connecting;
            st.dirty |= STATUS;
        }
        let mut end = None;
        for (idx, url) in urls.iter().enumerate().skip(good) {
            let host = url::Url::parse(url).ok().and_then(|u| u.host_str().map(String::from)).unwrap_or_default();
            if dw_core::sources::is_host_disabled(&host) {
                continue;
            }
            match socket_session(&sh, url).await {
                SessionEnd::NeverOpened => continue,
                e => {
                    good = idx;
                    end = Some(e);
                    break;
                }
            }
        }
        if matches!(end, Some(SessionEnd::Renewed)) {
            continue; // planned: not a lost connection; the REST fill covers the switch
        }
        let why = match end {
            Some(SessionEnd::Closed(w)) => w,
            _ => {
                good = 0; // every host failed before opening (or is switched off): next time from the first again
                "no Binance stream host could be reached".to_string()
            }
        };
        let delay = {
            let mut st = sh.state.lock();
            st.status.feed = FeedState::Closed;
            if st.opened_at > 0 && now_ms() - st.opened_at >= 60_000 {
                fails = 0; // it had been up for a minute: start the backoff over
            }
            if st.opened_at > 0 {
                st.status.reconnects += 1;
            }
            st.opened_at = 0;
            st.status.error = format!("live: {why}");
            st.dirty |= STATUS;
            let d = 60_000u64.min(1000u64 << fails.min(6));
            fails += 1;
            d
        };
        // a reconnect leaves an id jump: the pump fills it from REST
        sh.wake.notify_one();
        tokio::time::sleep(Duration::from_millis(delay)).await;
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Job {
    Latest,
    Gap,
    History,
}

async fn pump_loop(sh: Arc<Shared>) {
    let pace = history_pace_ms(&sh.market);
    loop {
        // decide under the lock, fetch without it
        let next = {
            let mut st = sh.state.lock();
            let st = &mut *st;
            let Some(tape) = st.tape.as_mut() else { return };
            if !st.latest_done {
                Some((Job::Latest, -1i64, 1000i64, -1i64, tape.first_id()))
            } else if let Some(g) = tape.gaps().last().copied() {
                // the newest gap first, newest page first, only as far back as the budget reaches (audit D9)
                let newer = (tape.len() - tape.lower_bound(g.to + 1)) as i64;
                let keep = st.budget as i64 - newer;
                if keep <= 0 {
                    tape.forget_gap(g.from);
                    st.gap_no_progress = 0;
                    continue;
                }
                let from = g.from.max(g.to - keep.min(1000) + 1);
                Some((Job::Gap, from, g.to - from + 1, g.from, tape.first_id()))
            } else if !st.history_end && tape.len() < st.budget && tape.first_id() > 0 {
                let limit = 1000i64.min((st.budget - tape.len()) as i64);
                let from = 0i64.max(tape.first_id() - limit);
                Some((Job::History, from, tape.first_id() - from, -1, tape.first_id()))
            } else {
                if !st.status.history_done {
                    st.status.history_done = true;
                    st.dirty |= STATUS;
                }
                None
            }
        };
        let Some((kind, from_id, limit, gap_from, first_before)) = next else {
            sh.wake.notified().await;
            continue;
        };
        let r = fetch_trades(&sh.market, from_id, limit).await;
        let wait = {
            let mut st = sh.state.lock();
            let st = &mut *st;
            match r {
                Err(e) => {
                    st.set_error(&format!("history: {}", e.message));
                    if e.status == 400 && kind == Job::History {
                        st.history_end = true; // e.g. older than the exchange keeps
                        0
                    } else if e.status == 400 && kind == Job::Gap {
                        // a gap the exchange refuses to serve: asked again forever it blocked the history
                        if let Some(t) = st.tape.as_mut() {
                            t.forget_gap(gap_from);
                        }
                        st.gap_no_progress = 0;
                        0
                    } else if e.status == 429 {
                        60_000
                    } else if e.status == 418 {
                        300_000
                    } else {
                        let d = 60_000u64.min(2000u64 << st.rest_fails.min(5));
                        st.rest_fails += 1;
                        d
                    }
                }
                Ok(page) => {
                    st.rest_fails = 0;
                    if st.status.error.starts_with("history:") {
                        st.set_error("");
                    }
                    let scratch: Vec<Trade> = page.iter().map(|a| to_trade(&st.scale, a)).collect();
                    let tape = st.tape.as_mut().unwrap();
                    let room = st.budget.saturating_sub(tape.len());
                    let stored = tape.merge(&scratch, if kind == Job::History { room } else { st.budget });
                    match kind {
                        Job::Latest => st.latest_done = true,
                        Job::History => {
                            if scratch.is_empty() || scratch[0].id >= first_before || stored == 0 || from_id == 0 {
                                st.history_end = true;
                            }
                        }
                        Job::Gap => {
                            // ids the exchange doesn't return: after 3 tries, accept the hole
                            st.gap_no_progress = if stored > 0 { 0 } else { st.gap_no_progress + 1 };
                            if st.gap_no_progress >= 3 {
                                tape.forget_gap(gap_from);
                                st.gap_no_progress = 0;
                            }
                        }
                    }
                    if stored > 0 {
                        st.dirty |= HISTORY;
                    }
                    pace
                }
            }
        };
        if wait > 0 {
            tokio::time::sleep(Duration::from_millis(wait)).await;
        }
    }
}

fn status_json(st: &State) -> Value {
    let tape = st.tape.as_ref();
    json!({
        "ready": st.scale.valid() && tape.is_some(),
        "feed": match st.status.feed { FeedState::Closed => "closed", FeedState::Connecting => "connecting", FeedState::Open => "open" },
        "reconnects": st.status.reconnects,
        "historyDone": st.status.history_done,
        "budget": st.status.budget,
        "liveTrades": st.status.live_trades,
        "approximate": st.status.approximate,
        "error": st.status.error,
        "tick": if st.scale.valid() { json!(st.scale.step) } else { Value::Null },
        "trades": tape.map(|t| t.len()).unwrap_or(0),
        "missing": tape.map(|t| t.missing()).unwrap_or(0),
        "coveredFromMs": tape.filter(|t| !t.is_empty()).map(|t| t.front().time_ms).unwrap_or(0),
        "lastMs": tape.filter(|t| !t.is_empty()).map(|t| t.back().time_ms).unwrap_or(0),
    })
}

fn emit_status(sh: &Shared, flags: u8) {
    let status = status_json(&sh.state.lock());
    dw_core::events::emit(
        "charts.flow",
        json!({ "symbol": sh.market.chart_symbol(), "market": sh.market.key(), "appended": flags & APPENDED != 0, "history": flags & HISTORY != 0, "status": status }),
    );
}

/// Every 100 ms: the Big Trades models follow the tape (live alerts need no reader) and changes are announced.
async fn notify_loop(sh: Arc<Shared>) {
    let mut tick = tokio::time::interval(Duration::from_millis(100));
    loop {
        tick.tick().await;
        let (flags, alerts) = {
            let mut st = sh.state.lock();
            let alerts = follow_big(&mut st, false);
            let f = st.dirty;
            st.dirty = 0;
            (f, alerts)
        };
        for (b, scale) in alerts {
            dw_core::events::emit("charts.flow.bigTradeAlert", json!({ "symbol": sh.market.chart_symbol(), "bubble": bubble_json(&b, &scale) }));
        }
        if flags != 0 {
            emit_status(&sh, flags);
        }
    }
}

// ------------------------------------------------------------------------------------------------ Big Trades

fn compute_big(tape: &TradeTape, cfg: &BigConfig) -> (Aggregator, Detector, Vec<Bubble>, i64, i64) {
    let mut agg = Aggregator::new(cfg.agg);
    let mut det = Detector::new(cfg.det);
    let mut bubbles = vec![];
    for t in tape.iter() {
        if let Some(c) = agg.add(t) {
            let v = det.judge(&c);
            if v.big {
                bubbles.push(Bubble { a: c, threshold: v.threshold });
            }
        }
    }
    let (last_id, last_ms) = if tape.is_empty() { (-1, 0) } else { (tape.back().id, tape.back().time_ms) };
    (agg, det, bubbles, last_id, last_ms)
}

fn judge_live(m: &mut BigModel, a: &AggregatedTrade, alerts: &mut Vec<Bubble>) {
    let v = m.det.judge(a);
    if !v.big {
        return;
    }
    let b = Bubble { a: *a, threshold: v.threshold };
    if m.cfg.alert_factor > 0.0 && bt::big_trade_alert(a.volume, v.threshold, m.cfg.alert_factor) && m.last_trade_ms - a.end_ms < 60_000 {
        alerts.push(b);
    }
    if m.bubbles.last().map(|x| x.a.start_ms <= a.start_ms).unwrap_or(true) {
        m.bubbles.push(b);
    } else {
        let k = m.bubbles.partition_point(|x| x.a.start_ms <= a.start_ms);
        m.bubbles.insert(k, b);
    }
}

/// Brings every model up to the tape: a rebuild after history landed (at most every 2 s while it loads, at once when
/// `now` or never built), else the new trades and the flush of an order no trade can join any more.
fn follow_big(st: &mut State, now: bool) -> Vec<(Bubble, TickScale)> {
    let mut alerts = vec![];
    let ins = st.ins_gen();
    let scale = st.scale;
    let Some(tape) = st.tape.as_ref() else { return alerts };
    let wall = now_ms();
    for m in st.big.values_mut() {
        if !m.built || (m.ins_gen != ins && (now || wall - m.built_at >= 2000)) {
            let (agg, det, bubbles, last_id, last_ms) = compute_big(tape, &m.cfg);
            m.agg = agg;
            m.det = det;
            m.bubbles = bubbles;
            m.last_id = last_id;
            if last_ms > 0 {
                m.last_trade_ms = last_ms;
                m.last_trade_wall = wall;
            }
            m.ins_gen = ins;
            m.built = true;
            m.built_at = wall;
            continue;
        }
        let mut got = vec![];
        if m.last_id >= 0 {
            for i in tape.lower_bound(m.last_id + 1)..tape.len() {
                let t = *tape.get(i);
                if let Some(c) = m.agg.add(&t) {
                    judge_live(m, &c, &mut got);
                }
                m.last_id = t.id;
                m.last_trade_ms = t.time_ms;
                m.last_trade_wall = wall;
            }
        } else if !tape.is_empty() {
            m.built = false; // the last build saw an empty tape: live trades alone must start the history
        }
        // the exchange's clock now: the last trade's time plus what elapsed since it came
        if m.agg.has_open() && m.last_trade_wall > 0 {
            if let Some(c) = m.agg.flush(m.last_trade_ms + (wall - m.last_trade_wall)) {
                judge_live(m, &c, &mut got);
            }
        }
        // bubbles from before the tape's first trade would stay for good: dropped in batches
        if !tape.is_empty() {
            let keep = m.bubbles.partition_point(|b| b.a.start_ms < tape.front().time_ms);
            if keep >= 64 || (keep > 0 && keep * 8 >= m.bubbles.len()) {
                m.bubbles.drain(..keep);
            }
        }
        alerts.extend(got.into_iter().map(|b| (b, scale)));
    }
    alerts
}

fn bubble_json(b: &Bubble, s: &TickScale) -> Value {
    json!({
        "startMs": b.a.start_ms, "endMs": b.a.end_ms,
        "side": match b.a.side { Side::Buy => "buy", Side::Sell => "sell", Side::Unknown => "unknown" },
        "volume": b.a.volume, "price": if b.a.vwap_ticks.fract() == 0.0 { s.price_of(b.a.vwap_ticks as i64) } else { b.a.vwap_ticks * s.step }, "minPrice": s.price_of(b.a.min_ticks), "maxPrice": s.price_of(b.a.max_ticks),
        "executions": b.a.executions, "firstId": b.a.first_id, "lastId": b.a.last_id, "approximate": b.a.approximate, "threshold": b.threshold,
    })
}

fn num(v: &Value, k: &str, d: f64) -> f64 {
    v.get(k).and_then(|x| x.as_f64()).unwrap_or(d)
}

/// Big Trades settings from the indicator's inputs, i.e. the `bigTrades` object its compute returns (mode Auto|Manual,
/// percentile, window (min), volatility On|Off, min, max, aggWindow (ms), aggPrice "Same price"|"Sweep…", alert
/// Off|Visual|Sound|Sound and visual, alertFactor), clamped as the Qt chart pane does.
pub fn big_config(p: &Value) -> BigConfig {
    let s = |k: &str| p.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let alert = s("alert");
    let alerting = matches!(alert.as_str(), "Visual" | "Sound" | "Sound and visual");
    BigConfig {
        agg: AggregatorParams { window_ms: num(p, "aggWindow", 50.0).clamp(0.0, 5000.0) as i64, sweep: s("aggPrice").starts_with("Sweep") },
        det: DetectorParams {
            mode: if s("mode") == "Manual" { Mode::Manual } else { Mode::Auto },
            percentile: num(p, "percentile", 99.0).clamp(50.0, 99.99),
            window_ms: (num(p, "window", 30.0).clamp(1.0, 24.0 * 60.0) * 60_000.0) as i64,
            volatility: s("volatility") != "Off",
            min_volume: num(p, "min", 0.0).max(0.0),
            max_volume: num(p, "max", 0.0).max(0.0),
            ..DetectorParams::default()
        },
        alert_factor: if alerting { num(p, "alertFactor", 3.0).max(1.0) } else { 0.0 },
    }
}

fn config_key(c: &BigConfig) -> String {
    format!("{:?}|{:?}|{}", c.agg, c.det, c.alert_factor)
}

/// The big trades of `symbol` whose start is in [from_ms, to_ms) (to_ms 0 = no end), with the threshold the next
/// order would be judged with now.
pub fn big_trades(symbol: &str, cfg: BigConfig, from_ms: i64, to_ms: i64) -> Result<Value, String> {
    let m = FlowMarket::from_chart_symbol(symbol).ok_or_else(|| format!("Order flow needs a Binance market, not {symbol}"))?;
    let Some(s) = existing(&m) else { return Ok(json!({ "ready": false, "bubbles": [], "status": Value::Null })) };
    let mut st = s.shared.state.lock();
    let status = status_json(&st);
    if st.tape.is_none() {
        return Ok(json!({ "ready": false, "bubbles": [], "status": status }));
    }
    let key = config_key(&cfg);
    let wall = now_ms();
    if !st.big.contains_key(&key) {
        if st.big.len() >= 8 {
            // the least recently asked model goes
            if let Some(old) = st.big.iter().min_by_key(|(_, m)| m.used).map(|(k, _)| k.clone()) {
                st.big.remove(&old);
            }
        }
        st.big.insert(
            key.clone(),
            BigModel {
                cfg,
                agg: Aggregator::new(cfg.agg),
                det: Detector::new(cfg.det),
                bubbles: vec![],
                last_id: -1,
                last_trade_ms: 0,
                last_trade_wall: 0,
                ins_gen: 0,
                built: false,
                built_at: 0,
                used: wall,
            },
        );
    }
    let alerts = follow_big(&mut st, false);
    drop(alerts); // a reader never fires alerts twice: the notifier already did for these
    let scale = st.scale;
    let m = st.big.get_mut(&key).unwrap();
    m.used = wall;
    let lo = m.bubbles.partition_point(|b| b.a.start_ms < from_ms);
    let hi = if to_ms > 0 { m.bubbles.partition_point(|b| b.a.start_ms < to_ms) } else { m.bubbles.len() };
    let bubbles: Vec<Value> = m.bubbles[lo..hi.max(lo)].iter().map(|b| bubble_json(b, &scale)).collect();
    let now = if m.last_trade_wall > 0 { m.last_trade_ms + (wall - m.last_trade_wall) } else { 0 };
    let v = m.det.current(now);
    let samples = m.det.samples();
    Ok(json!({
        "ready": true, "bubbles": bubbles, "status": status, "samples": samples,
        "current": { "threshold": if v.threshold.is_finite() { json!(v.threshold) } else { Value::Null }, "percentileValue": v.percentile_value, "factor": v.factor, "warm": v.warm },
    }))
}

// ------------------------------------------------------------------------------------------------ footprint

/// Start (ms) of the chart bar holding a time, with the chart's own bucket rule (weeks on Monday, months on the 1st).
pub fn buckets_for(tf: &str) -> (BucketFn, i64) {
    let t = series::parse_tf(tf).or_else(|_| series::parse_tf("1m")).unwrap();
    if matches!(t.unit.as_str(), "s" | "m" | "h" | "D") {
        let sec = t.seconds as i64;
        return (FootprintBook::fixed_buckets(sec * 1000), sec);
    }
    (
        std::sync::Arc::new(move |ms: i64| {
            let sec = if ms >= 0 { ms / 1000 } else { -((-ms + 999) / 1000) };
            series::bucket_start_tf(sec, &t) * 1000
        }),
        0,
    )
}

fn update_footprint(st: &mut State, tf: &str) {
    let ins = st.ins_gen();
    let Some(tape) = st.tape.as_ref() else { return };
    let f = st.footprints.entry(tf.to_string()).or_insert_with(|| FpFeed { book: FootprintBook::new(buckets_for(tf).0), last_id: -1, ins_gen: 0, used: 0 });
    f.used = now_ms();
    let mut rebuild = f.last_id < 0 || f.ins_gen != ins;
    if !rebuild {
        for i in tape.lower_bound(f.last_id + 1)..tape.len() {
            f.book.add(tape.get(i));
        }
        f.last_id = tape.last_id();
        // the book only grows; candles wholly before the tape's first trade: once an eighth of the book, rebuild
        let candles = f.book.candles();
        if candles.len() > 1 && !tape.is_empty() {
            let from = tape.front().time_ms;
            let after = 1 + candles.range(1..).take_while(|c| c.start_ms <= from).count();
            let stale = after - 1;
            if stale > 0 && stale * 8 >= candles.len() {
                rebuild = true;
            }
        }
    }
    if rebuild {
        f.book.clear();
        for t in tape.iter() {
            f.book.add(t);
        }
        f.last_id = tape.last_id();
        if !tape.is_empty() {
            f.book.set_covered_from(tape.front().time_ms);
        }
        f.ins_gen = ins;
    }
}

/// One analyzed candle as the UI draws it.
fn candle_json(c: &FootprintCandle, p: &FootprintParams, view: &mut FootprintView, scale: &TickScale, time: i64, partial: bool, stored: bool) -> Value {
    analyze(c, p, view);
    let px = |t: i64| scale.price_of(t);
    json!({
        "time": time,
        "open": px(view.open), "high": px(view.high), "low": px(view.low), "close": px(view.close),
        "volume": view.volume, "delta": view.delta, "bidVolume": c.bid_volume, "askVolume": c.ask_volume,
        "trades": c.trades, "approxTrades": c.approx_trades, "partial": partial, "stored": stored,
        "poc": view.poc, "maxRowVolume": view.max_row_volume, "maxAbsRowDelta": view.max_abs_row_delta,
        // [price of the row's lowest tick, bid, ask, flags (1 buy imbalance, 2 sell imbalance, 4 POC)]
        "rows": view.rows.iter().map(|r| json!([px(r.ticks), r.bid, r.ask, r.flags])).collect::<Vec<_>>(),
        "stacks": view.stacks.iter().map(|s| json!({ "fromRow": s.from_row, "toRow": s.to_row, "side": if s.side == Side::Buy { "buy" } else { "sell" } })).collect::<Vec<_>>(),
    })
}

/// The footprint of the bars of `symbol` on `tf` whose time (Unix s) is in [from, to] (to 0 = no end), analyzed with
/// `p`. Prices are the exchange's (tick multiples); partial = the bar began before the first trade in memory.
pub fn footprint(symbol: &str, tf: &str, from: i64, to: i64, p: FootprintParams) -> Result<Value, String> {
    let m = FlowMarket::from_chart_symbol(symbol).ok_or_else(|| format!("Order flow needs a Binance market, not {symbol}"))?;
    series::parse_tf(tf).map_err(|e| e.to_string())?;
    let Some(s) = existing(&m) else { return Ok(json!({ "ready": false, "candles": [], "status": Value::Null })) };
    let mut st = s.shared.state.lock();
    let status = status_json(&st);
    if st.tape.is_none() {
        return Ok(json!({ "ready": false, "candles": [], "status": status }));
    }
    if st.footprints.len() >= 6 && !st.footprints.contains_key(tf) {
        if let Some(old) = st.footprints.iter().min_by_key(|(_, f)| f.used).map(|(k, _)| k.clone()) {
            st.footprints.remove(&old);
        }
    }
    update_footprint(&mut st, tf);
    let scale = st.scale;
    let f = &st.footprints[tf];
    let mut view = FootprintView::default();
    let mut out = vec![];
    let lo = f.book.candles().partition_point(|c| c.start_ms < from * 1000);
    for c in f.book.candles().range(lo..) {
        if to > 0 && c.start_ms > to * 1000 {
            break;
        }
        out.push(candle_json(c, &p, &mut view, &scale, c.start_ms / 1000, f.book.partial(c), false));
    }
    Ok(json!({ "ready": true, "tick": scale.step, "rowPrice": scale.step * p.group_ticks.max(1) as f64, "candles": out, "status": status }))
}

// ------------------------------------------------------------------------------------------------ stored footprints
// Bars the trades in memory do not cover come from the footprint history of Data › Technical data (the Qt app's
// FootprintFeed, user's request 2026-11-20) when the pair records that market: only whole bars of a fixed length
// (1m … 1D) whose days are all stored; rows never finer than one basis-point level. Read through the RPC registry
// (technicaldata.pairSpec / footprintDay / footprint): dw-data depends on dw-charts, not the other way.

struct StoredDays {
    at_ms: i64,
    days: Vec<i64>,
}
fn stored_days_cache() -> &'static Mutex<HashMap<String, StoredDays>> {
    static C: OnceLock<Mutex<HashMap<String, StoredDays>>> = OnceLock::new();
    C.get_or_init(Default::default)
}
/// bar time (s) → candle (None: no trade); per market, venue, bar length and tick
type BarCache = HashMap<String, HashMap<i64, Option<FootprintCandle>>>;
fn stored_bars_cache() -> &'static Mutex<BarCache> {
    static C: OnceLock<Mutex<BarCache>> = OnceLock::new();
    C.get_or_init(Default::default)
}
fn pair_venue(m: &FlowMarket) -> (String, &'static str) {
    (format!("BINANCE:{}", m.symbol), if m.venue == Venue::BinanceUsdm { "perp" } else { "spot" })
}

/// The days (Unix s, midnight UTC) of the market's stored footprint, ascending; empty when the pair does not record it
/// (or Data › Technical data is not there). Asked again after a minute.
pub async fn stored_days(m: &FlowMarket) -> Vec<i64> {
    let (pair, venue) = pair_venue(m);
    let key = format!("{pair}|{venue}");
    let now = now_ms();
    if let Some(c) = stored_days_cache().lock().get(&key) {
        if now - c.at_ms < 60_000 {
            return c.days.clone();
        }
    }
    let mut days = vec![];
    if let Ok(spec) = dw_core::rpc::call("technicaldata.pairSpec", json!({ "market": pair })).await {
        let venues = spec["footprint"]["venues"].as_array().cloned().unwrap_or_default();
        if venues.iter().any(|v| v.as_str() == Some(venue)) {
            if let Ok(d) = dw_core::rpc::call("technicaldata.footprintDay", json!({ "market": pair, "venue": venue, "day": 0 })).await {
                days = d["days"].as_array().map(|a| a.iter().filter_map(|x| x.as_i64()).collect()).unwrap_or_default();
            }
        }
    }
    let changed = {
        let mut cache = stored_days_cache().lock();
        let changed = cache.get(&key).map(|c| c.days != days).unwrap_or(false);
        cache.insert(key.clone(), StoredDays { at_ms: now, days: days.clone() });
        changed
    };
    if changed {
        // bars that lacked a day
        let prefix = format!("{key}|");
        stored_bars_cache().lock().retain(|k, _| !k.starts_with(&prefix));
    }
    days
}

fn days_of(t: i64, bar_sec: i64) -> impl Iterator<Item = i64> {
    let first = t - t.rem_euclid(86400);
    (0..).map(move |k| first + k * 86400).take_while(move |d| *d < t + bar_sec)
}

/// The stored candles of these bar times (bar_sec long, every day they touch stored), from the cache or read now (at
/// most `max_days` days read per call, the newest first; the rest at the next call). Returns the candles and whether
/// some bars are still to read.
async fn stored_candles(m: &FlowMarket, bar_sec: i64, bars: &[i64], days: &[i64], scale: &TickScale, max_days: usize) -> (Vec<(i64, FootprintCandle)>, bool) {
    let (pair, venue) = pair_venue(m);
    let key = format!("{pair}|{venue}|{bar_sec}|{}", scale.step);
    let day_set: std::collections::HashSet<i64> = days.iter().copied().collect();
    let mut found = vec![];
    let mut missing: Vec<i64> = vec![];
    {
        let cache = stored_bars_cache().lock();
        let c = cache.get(&key);
        for &t in bars {
            if !days_of(t, bar_sec).all(|d| day_set.contains(&d)) {
                continue;
            }
            match c.and_then(|c| c.get(&t)) {
                Some(Some(cd)) => found.push((t, cd.clone())),
                Some(None) => {}
                None => missing.push(t),
            }
        }
    }
    if missing.is_empty() {
        return (found, false);
    }
    missing.sort_unstable();
    let mut more = false;
    let mut want: Vec<i64> = vec![];
    'bars: for &t in missing.iter().rev() {
        for d in days_of(t, bar_sec) {
            if !want.contains(&d) {
                if want.len() >= max_days {
                    more = true;
                    break 'bars;
                }
                want.push(d);
            }
        }
    }
    want.sort_unstable();
    let mut minutes: Vec<Minute> = vec![];
    for &d in &want {
        let Ok(v) = dw_core::rpc::call("technicaldata.footprint", json!({ "market": pair, "venue": venue, "from": d, "to": d + 86400 })).await else { continue };
        if let Some(a) = v.as_array() {
            minutes.extend(a.iter().filter_map(Minute::from_json));
        }
    }
    minutes.sort_by_key(|x| x.t);
    let read: std::collections::HashSet<i64> = want.iter().copied().collect();
    let scale = *scale;
    let built = tokio::task::spawn_blocking(move || {
        let mut out: Vec<(i64, Option<FootprintCandle>)> = vec![];
        for t in missing {
            if !days_of(t, bar_sec).all(|d| read.contains(&d)) {
                continue;
            }
            let a = minutes.partition_point(|x| x.t < t);
            let mut merged = Minute::default();
            for x in minutes[a..].iter().take_while(|x| x.t < t + bar_sec) {
                merge(&mut merged, x);
            }
            out.push((t, (merged.trades > 0).then(|| tick_candle(&merged, &scale, t * 1000))));
        }
        out
    })
    .await
    .unwrap_or_default();
    let mut cache = stored_bars_cache().lock();
    if cache.values().map(|c| c.len()).sum::<usize>() > 50_000 {
        cache.clear();
    }
    let c = cache.entry(key).or_default();
    for (t, cd) in built {
        if let Some(cd) = &cd {
            found.push((t, cd.clone()));
        }
        c.insert(t, cd);
    }
    (found, more)
}

/// footprint() plus the stored history for the bars the trades in memory do not cover. `mid`: the price in the middle
/// of the chart (with a stored bar on screen, rows are never finer than a basis-point level there). Adds storedFrom
/// (the first stored day, Unix s) and storedPending (more stored days to read: ask again).
pub async fn footprint_with_history(symbol: String, tf: String, from: i64, to: i64, mut p: FootprintParams, mid: Option<f64>) -> Result<Value, String> {
    let (sym, tf2) = (symbol.clone(), tf.clone());
    let live = tokio::task::spawn_blocking(move || footprint(&sym, &tf2, from, to, p)).await.map_err(|e| e.to_string())??;
    let Some(m) = FlowMarket::from_chart_symbol(&symbol) else { return Ok(live) };
    let (_, bar_sec) = buckets_for(&tf);
    if bar_sec <= 0 || !live["ready"].as_bool().unwrap_or(false) || from <= 0 {
        return Ok(live);
    }
    let days = stored_days(&m).await;
    if days.is_empty() {
        return Ok(live);
    }
    let Some(scale) = existing(&m).map(|s| s.shared.state.lock().scale) else { return Ok(live) };
    if !scale.valid() {
        return Ok(live);
    }
    // the bars on screen that the trades in memory do not cover (none, or partial)
    let complete: std::collections::HashSet<i64> =
        live["candles"].as_array().map(|a| a.iter().filter(|c| !c["partial"].as_bool().unwrap_or(true)).filter_map(|c| c["time"].as_i64()).collect()).unwrap_or_default();
    let end = if to > 0 { to } else { now_ms() / 1000 };
    let last_day = *days.last().unwrap() + 86400;
    let mut want = vec![];
    let mut t = (from - from.rem_euclid(bar_sec)).max(days[0] - days[0].rem_euclid(bar_sec));
    while t <= end.min(last_day) && want.len() < 5000 {
        if !complete.contains(&t) {
            want.push(t);
        }
        t += bar_sec;
    }
    let (stored, more) = stored_candles(&m, bar_sec, &want, &days, &scale, 40).await;
    let mut out = live;
    out["storedFrom"] = json!(days[0]);
    if more {
        out["storedPending"] = json!(true);
    }
    if stored.is_empty() {
        return Ok(out);
    }
    // stored bars: rows of at least one level (a 1-2-5 step that tall); the live bars on screen follow
    let mid = mid.filter(|x| *x > 0.0).or_else(|| stored.last().map(|(_, c)| scale.price_of(c.close))).unwrap_or(0.0);
    let lv = min_group(mid, scale.step);
    if lv > p.group_ticks {
        p.group_ticks = group_125_at_least(lv);
        let (sym, tf2) = (symbol.clone(), tf.clone());
        let again = tokio::task::spawn_blocking(move || footprint(&sym, &tf2, from, to, p)).await.map_err(|e| e.to_string())??;
        out["candles"] = again["candles"].clone();
        out["rowPrice"] = json!(scale.step * p.group_ticks as f64);
    }
    let mut view = FootprintView::default();
    let stored_times: std::collections::HashSet<i64> = stored.iter().map(|(t, _)| *t).collect();
    let mut candles: Vec<Value> = out["candles"].as_array().cloned().unwrap_or_default();
    candles.retain(|c| !c["time"].as_i64().map(|t| stored_times.contains(&t)).unwrap_or(false));
    for (t, c) in &stored {
        candles.push(candle_json(c, &p, &mut view, &scale, *t, false, true));
    }
    candles.sort_by_key(|c| c["time"].as_i64().unwrap_or(0));
    out["candles"] = Value::Array(candles);
    Ok(out)
}

/// The pane's saved settings (cfg.footprint: rows 0 = Auto, ratio 1…100, minVolume ≥ 0, stack 2…20, as
/// FootprintSettings::fromJson) and the ticks per row the UI picked for the zoom when rows is Auto (`groupTicks`).
pub fn footprint_params(settings: &Value, group_ticks: Option<i64>) -> FootprintParams {
    let n = |k: &str, d: f64| {
        let v = &settings[k];
        v.as_f64().filter(|x| x.is_finite()).or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()).filter(|x| x.is_finite())).unwrap_or(d)
    };
    let rows = n("rows", 0.0);
    let rows = if rows >= 1.0 { rows.floor().min(1e9) as i64 } else { 0 };
    FootprintParams {
        group_ticks: if rows > 0 { rows } else { group_ticks.unwrap_or(1).max(1) },
        ratio: n("ratio", 3.0).clamp(1.0, 100.0),
        min_volume: n("minVolume", 0.0).max(0.0),
        stack_min: n("stack", 3.0).clamp(2.0, 20.0) as i32,
    }
}

pub fn status(symbol: &str) -> Value {
    FlowMarket::from_chart_symbol(symbol).and_then(|m| existing(&m)).map(|s| status_json(&s.shared.state.lock())).unwrap_or(Value::Null)
}

/// The raw trades of the tape after id `after` (at most `max`, newest kept): the tape view, a time-and-sales list.
pub fn trades_after(symbol: &str, after: i64, max: usize) -> Value {
    let Some(s) = FlowMarket::from_chart_symbol(symbol).and_then(|m| existing(&m)) else { return json!([]) };
    let st = s.shared.state.lock();
    let Some(tape) = st.tape.as_ref() else { return json!([]) };
    let start = tape.lower_bound(after + 1).max(tape.len().saturating_sub(max.clamp(1, 10_000)));
    let sc = st.scale;
    Value::Array(
        (start..tape.len())
            .map(|i| {
                let t = tape.get(i);
                json!([t.id, t.time_ms, sc.price_of(t.ticks), t.qty, t.side as i8])
            })
            .collect(),
    )
}
