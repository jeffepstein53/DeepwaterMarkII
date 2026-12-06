//! Port of lib/providers.js through src/charts/data/Providers.{h,cpp}. Market data from free, keyless public sources,
//! each with fallbacks. Keys you add yourself (<data>/charts/feeds.json, see feeds) go in front of them.
//!
//! ```text
//!   Crypto  BINANCE:BTCUSDT   Binance -> Binance market-data mirror -> Coinbase -> Kraken -> Binance.US
//!   Perps   BINANCE:BTCUSDT.P Binance USD-M futures -> Bybit linear perpetuals
//!   Stocks  US:AAPL           Your Alpaca / Polygon key -> Yahoo / Nasdaq (daily: Nasdaq first)
//!   Forex   FX:EURUSD         Your OANDA key -> Yahoo -> Kraken
//!   OANDA   OANDA:XAU_USD     Your OANDA key only
//!   Futures CME:NQ1!          Your Polygon key -> Yahoo, about 10 minutes delayed
//!   Global  YAHOO:^FTSE       Yahoo only (indices, futures, non-US stocks)
//!   Files   CSV:NAME          Your own imported bars (imports)
//! ```
//! Symbols are "EXCHANGE:TICKER" strings, like TradingView's. resolve() turns what a person types ("btc", "aapl",
//! "eurusd", "VOD.L") into one.
use super::feeds;
use super::fetch::*;
use crate::core::series;
use crate::core::types::*;
use chrono::{TimeZone, Timelike};
use futures::future::{join_all, BoxFuture, FutureExt};
use parking_lot::Mutex;
use regex::Regex;
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, OnceLock};

// ------------------------------------------------------------------------------------------------ sources
pub fn sources() -> Vec<dw_core::Source> {
    use dw_core::{Access, Source};
    let page = || vec!["charts/charts".to_string()];
    let src = |id: &str, publisher: &str, host: &str, pace: u64, data: &str, terms: &str| Source {
        id: id.into(),
        publisher: publisher.into(),
        hosts: vec![host.into()],
        access: Access::Keyless,
        pace_ms: pace,
        data: data.into(),
        terms: terms.into(),
        pages: page(),
        ..Default::default()
    };
    vec![
        src("binance", "Binance (spot market data API)", "api.binance.com", 200,
            "Crypto spot candles (klines), 24h tickers, best bid/ask, symbol list; live klines over WebSocket",
            "Public market-data endpoints without key; Binance allows 6000 request weight per minute per IP (klines cost 2, the symbol list 20); we send at most 5 requests per second. Blocked in some countries (HTTP 451), then the mirror and the other exchanges take over"),
        src("binance-vision", "Binance (public market-data mirror)", "data-api.binance.vision", 200,
            "The same spot market data as api.binance.com, from Binance's public mirror",
            "Binance's mirror published for market data only, same limits as the main API; tried when api.binance.com doesn't answer"),
        src("binance-us", "Binance.US (market data API)", "api.binance.us", 200,
            "Crypto spot candles and tickers from Binance.US (a separate exchange with its own prices): last resort",
            "Public market-data endpoints without key; 1200 request weight per minute per IP; we send at most 5 per second"),
        src("binance-futures", "Binance USD-M futures (market data API)", "fapi.binance.com", 200,
            "Crypto perpetual futures candles (BTCUSDT.P), best bid/ask, perpetual symbol list; live klines over WebSocket; open interest and long/short account ratio every 5 minutes, funding rates, live liquidation orders (liquidation heatmap)",
            "Public market-data endpoints without key; 2400 request weight per minute per IP; we send at most 5 per second. The statistics keep only 30 days (1000 requests per 5 minutes, weight 0): Deepwater stores them as they come"),
        src("bybit", "Bybit (v5 market API)", "api.bybit.com", 200,
            "Linear perpetual candles, the fallback for crypto perpetuals where Binance futures is blocked",
            "Public market endpoints without key; Bybit allows 600 requests per 5 s per IP; we send at most 5 per second"),
        src("coinbase", "Coinbase Exchange (public API)", "api.exchange.coinbase.com", 350,
            "Crypto candles (300 per request), ticker bid/ask, product list",
            "Public endpoints without key; Coinbase allows 10 requests per second per IP; we send about 3"),
        src("kraken", "Kraken (public REST API)", "api.kraken.com", 1000,
            "Crypto and forex candles (last 720 bars), tickers, asset pairs",
            "Public endpoints without key; Kraken's public call limit is about one per second, which we keep"),
        src("nasdaq-api", "Nasdaq (api.nasdaq.com, the data behind nasdaq.com)", "api.nasdaq.com", 1000,
            "US stocks, ETFs and indices: daily history (10 years), today's intraday points, live watchlist quotes, screener lists, symbol search",
            "Undocumented JSON endpoints that nasdaq.com's own pages call, without key; asked on the user's request only (no crawling), one request per second, with the Origin/Referer headers the API requires. Its robots.txt disallows all crawlers (to keep the endpoints out of search engines)"),
        src("yahoo", "Yahoo Finance", "query1.finance.yahoo.com", 350,
            "Candles for global indices, futures, non-US stocks, forex, metals; symbol search",
            "Public endpoints without key, personal non-commercial display; data delayed for some exchanges"),
        src("forexfactory", "Forex Factory (Fair Economy)", "nfs.faireconomy.media", 300000,
            "Weekly economic calendar: time, currency, impact, forecast, previous",
            "Public weekly calendar export offered by Forex Factory for third-party use; asks for low request rates (one download per 5 minutes at most; cached 30 min)"),
    ]
}

// ------------------------------------------------------------------------------------------------ plumbing
const FIAT: [&str; 8] = ["USD", "EUR", "GBP", "JPY", "CHF", "CAD", "AUD", "NZD"];
/// Spot metals, quoted like forex (XAUUSD). Yahoo's futures first; gold falls back to PAXG, a token backed one-to-one
/// by gold, so the chart still loads when Yahoo is rate limiting.
struct Metal {
    ticker: &'static str,
    name: &'static str,
    word: &'static str,
    yahoo: &'static str,
    token: &'static str,
}
const METALS: [Metal; 2] = [
    Metal { ticker: "XAUUSD", name: "Gold / USD", word: "GOLD", yahoo: "GC=F", token: "PAXG" },
    Metal { ticker: "XAGUSD", name: "Silver / USD", word: "SILVER", yahoo: "SI=F", token: "" },
];
fn metal(t: &str) -> Option<&'static Metal> {
    METALS.iter().find(|m| m.ticker == t)
}
#[derive(Clone, Debug, Serialize)]
pub struct FuturesInfo {
    pub root: &'static str,
    pub name: &'static str,
    pub yahoo: &'static str,
}
/// CME equity index futures as continuous front-month charts (NQ1!). JS FUTURES, in its order.
pub const FUTURES: [FuturesInfo; 4] = [
    FuturesInfo { root: "NQ", name: "E-mini Nasdaq-100 futures", yahoo: "NQ=F" },
    FuturesInfo { root: "MNQ", name: "Micro E-mini Nasdaq-100 futures", yahoo: "MNQ=F" },
    FuturesInfo { root: "ES", name: "E-mini S&P 500 futures", yahoo: "ES=F" },
    FuturesInfo { root: "MES", name: "Micro E-mini S&P 500 futures", yahoo: "MES=F" },
];
fn futures_of(root: &str) -> Option<&'static FuturesInfo> {
    FUTURES.iter().find(|f| f.root == root)
}
const MAJOR_CRYPTO: [&str; 33] = [
    "BTC", "ETH", "SOL", "XRP", "BNB", "DOGE", "ADA", "AVAX", "LINK", "DOT", "LTC", "BCH", "TRX", "XLM", "ATOM", "UNI", "NEAR", "APT", "ARB", "OP", "SUI", "PEPE", "SHIB", "AAVE", "ETC", "FIL", "HBAR",
    "ICP", "INJ", "TON", "XMR", "ZEC", "HYPE",
];

fn rx(p: &str) -> Regex {
    static C: OnceLock<Mutex<HashMap<String, Regex>>> = OnceLock::new();
    let m = C.get_or_init(Default::default);
    let mut g = m.lock();
    g.entry(p.to_string()).or_insert_with(|| Regex::new(p).unwrap()).clone()
}
fn test(p: &str, s: &str) -> bool {
    rx(p).is_match(s)
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct HealthEntry {
    pub ok: bool,
    pub at: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub error: String,
}
fn health_map() -> &'static Mutex<BTreeMap<String, HealthEntry>> {
    static H: OnceLock<Mutex<BTreeMap<String, HealthEntry>>> = OnceLock::new();
    H.get_or_init(Default::default)
}
/// The JS `health` map: last outcome per provider ("binance", "binance-futures", "coinbase", "kraken", "yahoo",
/// "nasdaq", "calendar").
pub fn health_json() -> Value {
    serde_json::to_value(&*health_map().lock()).unwrap_or(Value::Null)
}
pub fn mark(name: &str, ok: bool, err: Option<&DataError>) {
    health_map().lock().insert(name.into(), HealthEntry { ok, at: iso_now(), error: err.map(|e| e.message.chars().take(200).collect()).unwrap_or_default() });
}
/// Origin / Referer of www.nasdaq.com, which api.nasdaq.com requires
pub const NQ_HEADERS: [(&str, &str); 2] = [("Origin", "https://www.nasdaq.com"), ("Referer", "https://www.nasdaq.com/")];

fn ratio_of(tf: &str, base: &str) -> usize {
    1.max((tf_seconds(tf) / tf_seconds(base)).round() as i64) as usize
}
fn finish_tf(out: &[Bar], base: &str, tf: &str, limit: usize) -> Bars {
    if base == tf {
        slice_last(out, limit)
    } else {
        slice_last(&resample_to(out, tf), limit)
    }
}
fn bar_of_kline(k: &Value) -> Option<Bar> {
    let t = plus(&k[0]);
    if !t.is_finite() {
        return None; // a row without a usable time
    }
    Some(Bar { time: clamp_to_int64(t / 1000.0, 0), open: plus(&k[1]), high: plus(&k[2]), low: plus(&k[3]), close: plus(&k[4]), volume: plus(&k[5]) })
}

// ------------------------------------------------------------------------------------------------ JSON shapes
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Symbol {
    pub id: String,
    pub exchange: String,
    pub ticker: String,
}
fn sym3(ex: &str, t: &str) -> Symbol {
    Symbol { id: format!("{ex}:{t}"), exchange: ex.into(), ticker: t.into() }
}

#[derive(Clone, Debug, Default)]
pub struct CandlesResult {
    pub symbol: String,
    pub tf: String,
    pub provider: String,
    pub candles: Bars,
    pub notes: Vec<String>,
}
impl CandlesResult {
    /// {symbol, tf, provider, candles:[{time,open,high,low,close,volume}], notes}
    pub fn to_json(&self) -> Value {
        json!({ "symbol": self.symbol, "tf": self.tf, "provider": self.provider, "candles": candles_json(&self.candles), "notes": self.notes })
    }
}

#[derive(Clone, Debug, Default)]
pub struct Quote {
    pub price: f64,
    pub change_pct: f64,
    pub volume: f64,
    /// Nasdaq's marketStatus (only from the Nasdaq watchlist)
    pub status: Option<String>,
    /// non-empty: {error}
    pub error: String,
}
impl Quote {
    pub fn to_json(&self) -> Value {
        if !self.error.is_empty() {
            return json!({ "error": self.error });
        }
        let mut o = json!({ "price": jnum(self.price), "changePct": jnum(self.change_pct), "volume": jnum(self.volume) });
        if let Some(s) = &self.status {
            o["status"] = json!(s);
        }
        o
    }
}
pub type Quotes = BTreeMap<String, Quote>;
pub fn quotes_to_json(q: &Quotes) -> Value {
    Value::Object(q.iter().map(|(k, v)| (k.clone(), v.to_json())).collect())
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpreadQuote {
    pub symbol: String,
    pub bid: f64,
    pub ask: f64,
    pub spread_pct: f64,
    pub source: String,
}
#[derive(Clone, Debug, Default, Serialize)]
pub struct SearchHit {
    pub symbol: String,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub exchange: String,
}
fn hit(symbol: String, name: String, kind: &str, exchange: &str) -> SearchHit {
    SearchHit { symbol, name, kind: kind.into(), exchange: exchange.into() }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum RowKind {
    #[default]
    Stock,
    Crypto,
    CryptoNoRange,
    /// a fixture's row, given as it is (offline mode)
    Raw,
}
/// Stocks: {ticker, symbol, name, price, changePct, volume, marketCap, sector, industry, country, live}
/// Crypto (Binance): {ticker, symbol, name, price, changePct, volume, high, low, sector}; Kraken has no high/low.
#[derive(Clone, Debug, Default)]
pub struct ScreenerRow {
    pub ticker: String,
    pub symbol: String,
    pub name: String,
    pub sector: String,
    pub industry: String,
    pub country: String,
    pub price: f64,
    pub change_pct: f64,
    pub volume: f64,
    pub market_cap: f64,
    pub high: f64,
    pub low: f64,
    pub live: bool,
    pub kind: RowKind,
    /// RowKind::Raw: the row itself
    pub raw: Value,
}
impl ScreenerRow {
    pub fn to_json(&self) -> Value {
        match self.kind {
            RowKind::Raw => self.raw.clone(),
            RowKind::Stock => json!({ "ticker": self.ticker, "symbol": self.symbol, "name": self.name, "price": jnum(self.price), "changePct": jnum(self.change_pct),
                "volume": jnum(self.volume), "marketCap": jnum(self.market_cap), "sector": self.sector, "industry": self.industry, "country": self.country, "live": self.live }),
            RowKind::Crypto => json!({ "ticker": self.ticker, "symbol": self.symbol, "name": self.name, "price": jnum(self.price), "changePct": jnum(self.change_pct),
                "volume": jnum(self.volume), "high": jnum(self.high), "low": jnum(self.low), "sector": self.sector }),
            RowKind::CryptoNoRange => json!({ "ticker": self.ticker, "symbol": self.symbol, "name": self.name, "price": jnum(self.price), "changePct": jnum(self.change_pct),
                "volume": jnum(self.volume), "sector": self.sector }),
        }
    }
}
pub fn rows_to_json(rows: &[ScreenerRow]) -> Value {
    Value::Array(rows.iter().map(|r| r.to_json()).collect())
}

// ------------------------------------------------------------------------------------------------ offline fixtures
// The JS QT_OFFLINE=1 mode (Qt charts::data::testing::setOffline, the stand-alone harness's --offline): the providers
// answer from quant-terminal/test/fixtures (btc-1d.json for every chart, resampled to its timeframe; screener-us.json,
// screener-crypto.json; Binance lists BTCUSDT and ETHUSDT; no calendar, no search beyond the built-in lists), so
// screenshots and checks chart with no network. On with DW_CHARTS_OFFLINE=1 (the repository's fixtures) or
// DW_CHARTS_OFFLINE=<folder>, or set_offline(); it also sets QT_OFFLINE=1 for market_info (news, earnings: empty).
fn fixtures_dir() -> &'static Mutex<Option<std::path::PathBuf>> {
    static D: OnceLock<Mutex<Option<std::path::PathBuf>>> = OnceLock::new();
    D.get_or_init(|| {
        Mutex::new(std::env::var("DW_CHARTS_OFFLINE").ok().filter(|v| !v.is_empty() && v != "0").map(|v| {
            std::env::set_var("QT_OFFLINE", "1");
            if v == "1" { default_fixtures() } else { std::path::PathBuf::from(v) }
        }))
    })
}
/// quant-terminal/test/fixtures of this repository
pub fn default_fixtures() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../quant-terminal/test/fixtures")
}
/// Offline from now on (Some), or online again (None).
pub fn set_offline(dir: Option<std::path::PathBuf>) {
    if dir.is_some() {
        std::env::set_var("QT_OFFLINE", "1");
    } else {
        std::env::remove_var("QT_OFFLINE");
    }
    *fixtures_dir().lock() = dir;
}
pub fn offline() -> bool {
    fixtures_dir().lock().is_some()
}
fn fixture(name: &str) -> Value {
    let Some(d) = fixtures_dir().lock().clone() else { return Value::Null };
    std::fs::read(d.join(name)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null)
}
fn fixture_rows(name: &str) -> Vec<ScreenerRow> {
    fixture(name)
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|o| ScreenerRow { ticker: js_str(&o["ticker"]), symbol: js_str(&o["symbol"]), kind: RowKind::Raw, raw: o, ..Default::default() })
        .collect()
}
fn fixture_candles(sym: &Symbol, tf: &str, limit: usize) -> DResult<CandlesResult> {
    let bars: Bars = serde_json::from_value(fixture("btc-1d.json")).unwrap_or_default();
    let bars = if tf == "1D" { bars } else { series::resample(&bars, tf).map_err(|e| DataError::bad_input(e.to_string()))? };
    let from = bars.len().saturating_sub(limit);
    Ok(CandlesResult { symbol: sym.id.clone(), tf: tf.into(), provider: "fixture".into(), candles: bars[from..].to_vec(), notes: vec![] })
}

// ------------------------------------------------------------------------------------------------ Binance
const BINANCE_HOSTS: [&str; 3] = ["https://api.binance.com", "https://data-api.binance.vision", "https://api.binance.us"];
const BINANCE_US: usize = 2;
#[derive(Default)]
struct BinanceState {
    /// the global host (0 or 1) that answered last: never Binance.US
    host_idx: usize,
    known_good: bool,
    probe_at: i64,
    probe_ok: [bool; 3],
}
fn binance() -> &'static Mutex<BinanceState> {
    static B: OnceLock<Mutex<BinanceState>> = OnceLock::new();
    B.get_or_init(Default::default)
}
fn probe_lock() -> &'static tokio::sync::Mutex<()> {
    static L: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    L.get_or_init(|| tokio::sync::Mutex::new(()))
}
const PROBE_VALID_MS: i64 = 60000;
#[derive(Clone, Copy, PartialEq)]
enum Hosts {
    All,
    Global,
    Us,
}

/// Audit G11: while no host was known good, a small request (/api/v3/ping) goes to the three first; the requests made
/// meanwhile wait for it, then go to one host at a time in order, skipping those the probe found unreachable.
async fn probe_binance() {
    let _g = probe_lock().lock().await;
    {
        let b = binance().lock();
        if b.known_good || (b.probe_at > 0 && now_ms() - b.probe_at < PROBE_VALID_MS) {
            return;
        }
    }
    let mut set = futures::stream::FuturesUnordered::new();
    for (i, h) in BINANCE_HOSTS.iter().enumerate() {
        let url = format!("{h}/api/v3/ping");
        set.push(async move { (i, get_json(&url, &[], GetOpts::default()).await.is_ok()) });
    }
    use futures::StreamExt;
    let mut ok = [false; 3];
    while let Some((i, good)) = set.next().await {
        ok[i] = good;
        if good && i != BINANCE_US {
            // the first global host to answer is the preferred one: the waiting requests go now
            let mut b = binance().lock();
            b.host_idx = i;
            b.known_good = true;
            b.probe_ok = ok;
            b.probe_at = now_ms();
            // the slower pings finish in the background
            tokio::spawn(async move { while set.next().await.is_some() {} });
            return;
        }
    }
    let mut b = binance().lock();
    b.probe_ok = ok;
    b.probe_at = now_ms();
}

async fn binance_get(p: &str, o: GetOpts, which: Hosts) -> DResult<Value> {
    let need_probe = {
        let b = binance().lock();
        !b.known_good && which != Hosts::Us && (b.probe_at == 0 || now_ms() - b.probe_at >= PROBE_VALID_MS)
    };
    if need_probe {
        probe_binance().await;
    }
    let (mut order, known_good, probe_ok) = {
        let b = binance().lock();
        let mut order = vec![];
        if which != Hosts::Us {
            order.push(b.host_idx);
            order.push(1 - b.host_idx);
        }
        if which != Hosts::Global {
            order.push(BINANCE_US);
        }
        (order, b.known_good, b.probe_ok)
    };
    // no host known good: the hosts the last probe reached, in the same order (all of them, racing, if none)
    let mut race = false;
    if !known_good && order.len() > 1 {
        let reached: Vec<usize> = order.iter().copied().filter(|i| probe_ok[*i]).collect();
        if reached.is_empty() {
            race = true;
        } else {
            order = reached;
        }
    }
    // 400 = bad symbol on the global hosts (don't hop hosts for that); 451/403 = blocked in your country: the next host.
    let bad_request = |idx: usize, e: &DataError| idx != BINANCE_US && e.status == 400;
    let finish_ok = |idx: usize| {
        if idx != BINANCE_US {
            let mut b = binance().lock();
            b.host_idx = idx;
            b.known_good = true;
        }
        mark("binance", true, None);
    };
    let mut last_err = DataError::new("Binance couldn't be reached");
    if race {
        let rs = join_all(order.iter().map(|&i| {
            let url = format!("{}{p}", BINANCE_HOSTS[i]);
            async move { get_json(&url, &[], o).await }
        }))
        .await;
        for (k, r) in rs.into_iter().enumerate() {
            match r {
                Ok(v) => {
                    finish_ok(order[k]);
                    return Ok(v);
                }
                Err(e) => {
                    if bad_request(order[k], &e) {
                        return Err(e);
                    }
                    last_err = e;
                }
            }
        }
    } else {
        for &idx in &order {
            match get_json(&format!("{}{p}", BINANCE_HOSTS[idx]), &[], o).await {
                Ok(v) => {
                    finish_ok(idx);
                    return Ok(v);
                }
                Err(e) => {
                    if bad_request(idx, &e) {
                        return Err(e);
                    }
                    last_err = e;
                }
            }
        }
    }
    if which != Hosts::Us {
        binance().lock().known_good = false;
    }
    mark("binance", false, Some(&last_err));
    Err(last_err)
}

const BINANCE_NATIVE: [&str; 16] = ["1s", "1m", "3m", "5m", "15m", "30m", "1h", "2h", "4h", "6h", "8h", "12h", "1D", "3D", "1W", "1M"];
fn binance_interval(tf: &str) -> String {
    match tf {
        "1D" => "1d".into(),
        "3D" => "3d".into(),
        "1W" => "1w".into(),
        _ => tf.into(),
    }
}
async fn binance_futures_get(p: &str, o: GetOpts) -> DResult<Value> {
    let r = get_json(&format!("https://fapi.binance.com{p}"), &[], o).await;
    match &r {
        Ok(_) => mark("binance-futures", true, None),
        Err(e) => mark("binance-futures", false, Some(e)),
    }
    r
}

async fn binance_candles(ticker: String, tf: String, limit: usize, fut: bool, hosts: Hosts) -> DResult<Bars> {
    let natives: Vec<&str> = if fut { BINANCE_NATIVE[1..].to_vec() } else { BINANCE_NATIVE.to_vec() };
    let Some(base) = native_base_of(&tf, &natives) else { return Err(DataError::new(format!("Binance can't build a {tf} chart"))) };
    let ratio = ratio_of(&tf, &base);
    let want = (limit * ratio + ratio).min(20000);
    let mut out: Bars = vec![];
    let mut end_time: i64 = -1;
    while out.len() < want {
        let n = 1000.min(want - out.len());
        let q = format!(
            "/klines?symbol={}&interval={}&limit={n}{}",
            encode_uri_component(&ticker),
            binance_interval(&base),
            if end_time >= 0 { format!("&endTime={end_time}") } else { String::new() }
        );
        let j = if fut { binance_futures_get(&format!("/fapi/v1{q}"), GetOpts::default()).await? } else { binance_get(&format!("/api/v3{q}"), GetOpts::default(), hosts).await? };
        let rows = j.as_array().cloned().unwrap_or_default();
        if rows.is_empty() {
            break;
        }
        let mut page: Bars = rows.iter().filter_map(bar_of_kline).collect();
        page.extend(out);
        out = page;
        end_time = clamp_to_int64(plus(&rows[0][0]), 0) - 1;
        if rows.len() < n {
            break;
        }
    }
    Ok(finish_tf(&out, &base, &tf, limit))
}

#[derive(Clone, Debug, Default)]
pub struct BinanceSymbols {
    /// in Binance's own order (search ranks by it)
    pub order: Vec<String>,
    /// ticker → (base, quote)
    pub map: HashMap<String, (String, String)>,
}
impl BinanceSymbols {
    pub fn has(&self, t: &str) -> bool {
        self.map.contains_key(t)
    }
}
fn last_binance_symbols() -> &'static Mutex<Option<BinanceSymbols>> {
    static S: OnceLock<Mutex<Option<BinanceSymbols>>> = OnceLock::new();
    S.get_or_init(Default::default)
}
/// Binance spot symbols that are TRADING; never fails: empty when Binance is unreachable.
pub async fn binance_symbol_map() -> BinanceSymbols {
    if offline() {
        let mut s = BinanceSymbols::default();
        s.order = vec!["BTCUSDT".into(), "ETHUSDT".into()];
        s.map.insert("BTCUSDT".into(), ("BTC".into(), "USDT".into()));
        s.map.insert("ETHUSDT".into(), ("ETH".into(), "USDT".into()));
        return s;
    }
    let r = cached("binance:symbols", 6 * 3600000, async {
        // The symbol list is large (~10 MB); the disk cache keeps it across restarts for the same 6 hours.
        let j = binance_get("/api/v3/exchangeInfo", GetOpts { ttl_sec: 6 * 3600, stale_on_error: false }, Hosts::All).await?;
        let s = tokio::task::spawn_blocking(move || {
            let mut s = BinanceSymbols::default();
            for o in j["symbols"].as_array().cloned().unwrap_or_default() {
                if o["status"] != "TRADING" {
                    continue;
                }
                let t = o["symbol"].as_str().unwrap_or("").to_string();
                if !s.map.contains_key(&t) {
                    s.order.push(t.clone());
                }
                s.map.insert(t, (o["baseAsset"].as_str().unwrap_or("").into(), o["quoteAsset"].as_str().unwrap_or("").into()));
            }
            s
        })
        .await
        .unwrap_or_default();
        *last_binance_symbols().lock() = Some(s.clone());
        Ok(s)
    })
    .await;
    r.unwrap_or_else(|_| last_binance_symbols().lock().clone().unwrap_or_default())
}
/// Binance USD-M perpetuals; never fails.
pub async fn perp_symbols() -> HashSet<String> {
    if offline() {
        return ["BTCUSDT".to_string(), "ETHUSDT".to_string()].into_iter().collect();
    }
    cached("binance:perps", 6 * 3600000, async {
        let j = binance_futures_get("/fapi/v1/exchangeInfo", GetOpts { ttl_sec: 6 * 3600, stale_on_error: false }).await?;
        Ok(j["symbols"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter(|o| o["contractType"] == "PERPETUAL" && o["status"] == "TRADING")
            .map(|o| o["symbol"].as_str().unwrap_or("").to_string())
            .collect::<HashSet<String>>())
    })
    .await
    .unwrap_or_default()
}

// ------------------------------------------------------------------------------------------------ Bybit
const BYBIT_NATIVE: [(&str, &str); 12] = [
    ("1m", "1"),
    ("3m", "3"),
    ("5m", "5"),
    ("15m", "15"),
    ("30m", "30"),
    ("1h", "60"),
    ("2h", "120"),
    ("4h", "240"),
    ("6h", "360"),
    ("12h", "720"),
    ("1D", "D"),
    ("1W", "W"),
];
async fn bybit_candles(ticker: String, tf: String, limit: usize) -> DResult<Bars> {
    let keys: Vec<&str> = BYBIT_NATIVE.iter().map(|x| x.0).collect();
    let Some(base) = native_base_of(&tf, &keys) else { return Err(DataError::new(format!("Bybit can't build a {tf} chart"))) };
    let ratio = ratio_of(&tf, &base);
    let want = (limit * ratio + ratio).min(20000);
    let iv = BYBIT_NATIVE.iter().find(|x| x.0 == base).unwrap().1;
    let mut out: Bars = vec![];
    let mut end: i64 = -1;
    while out.len() < want {
        let n = 1000.min(want - out.len());
        let j = get_json(
            &format!(
                "https://api.bybit.com/v5/market/kline?category=linear&symbol={}&interval={iv}&limit={n}{}",
                encode_uri_component(&ticker),
                if end >= 0 { format!("&end={end}") } else { String::new() }
            ),
            &[],
            GetOpts::default(),
        )
        .await?;
        if truthy(&j["retCode"]) {
            return Err(DataError::new(format!("Bybit: {}", js_str(&j["retMsg"]))));
        }
        let rows = j["result"]["list"].as_array().cloned().unwrap_or_default();
        if rows.is_empty() {
            break;
        }
        let mut page: Bars = rows.iter().rev().filter_map(bar_of_kline).collect(); // newest first: reversed
        page.extend(out);
        out = page;
        end = clamp_to_int64(plus(&rows.last().unwrap()[0]), 0) - 1;
        if rows.len() < n {
            break;
        }
    }
    Ok(finish_tf(&dedupe(&out), &base, &tf, limit))
}

// ------------------------------------------------------------------------------------------------ Coinbase
const COINBASE_NATIVE: [(&str, i64); 6] = [("1m", 60), ("5m", 300), ("15m", 900), ("1h", 3600), ("6h", 21600), ("1D", 86400)];
async fn coinbase_candles(product: String, tf: String, limit: usize) -> DResult<Bars> {
    let keys: Vec<&str> = COINBASE_NATIVE.iter().map(|x| x.0).collect();
    let Some(base) = native_base_of(&tf, &keys) else { return Err(DataError::new(format!("Coinbase can't build a {tf} chart"))) };
    let g = COINBASE_NATIVE.iter().find(|x| x.0 == base).unwrap().1;
    let ratio = 1.max((tf_seconds(&tf) / g as f64).round() as i64) as usize;
    let want = (limit * ratio).min(1500);
    // Pages of 300 periods: twice the full count at most (a thinly traded product, audit G11).
    let max_pages = 2 * want.div_ceil(300) + 1;
    let mut out: Bars = vec![];
    let mut end = now_ms() / 1000;
    let mut pages = 0;
    while out.len() < want && pages < max_pages {
        pages += 1;
        let start = end - 300 * g;
        let r = get_json(
            &format!("https://api.exchange.coinbase.com/products/{}/candles?granularity={g}&start={}&end={}", encode_uri_component(&product), iso_ms(start * 1000), iso_ms(end * 1000)),
            &[],
            GetOpts::default(),
        )
        .await;
        let j = match r {
            Ok(j) => j,
            Err(e) => {
                mark("coinbase", false, Some(&e));
                return Err(e);
            }
        };
        let rows = j.as_array().cloned().unwrap_or_default();
        if rows.is_empty() {
            break;
        }
        let num = |v: &Value| v.as_f64().unwrap_or(NAN);
        let mut page: Bars = rows.iter().rev().map(|x| Bar { time: num(&x[0]) as i64, open: num(&x[3]), high: num(&x[2]), low: num(&x[1]), close: num(&x[4]), volume: num(&x[5]) }).collect();
        page.extend(out);
        out = page;
        end = start;
    }
    mark("coinbase", true, None);
    Ok(finish_tf(&dedupe(&out), &base, &tf, limit))
}
async fn coinbase_products() -> HashSet<String> {
    cached("coinbase:products", 6 * 3600000, async {
        let j = get_json("https://api.exchange.coinbase.com/products", &[], GetOpts::default()).await?;
        Ok(j.as_array().cloned().unwrap_or_default().iter().filter(|v| v["status"] == "online").map(|v| v["id"].as_str().unwrap_or("").to_string()).collect::<HashSet<String>>())
    })
    .await
    .unwrap_or_default()
}

// ------------------------------------------------------------------------------------------------ Kraken
const KRAKEN_NATIVE: [(&str, i64); 7] = [("1m", 1), ("5m", 5), ("15m", 15), ("30m", 30), ("1h", 60), ("4h", 240), ("1D", 1440)];
fn kraken_asset(a: &str) -> String {
    if a == "BTC" {
        "XBT".into()
    } else {
        a.into()
    }
}
fn kraken_errors(j: &Value) -> String {
    j["error"].as_array().map(|a| a.iter().map(js_str).collect::<Vec<_>>().join(", ")).unwrap_or_default()
}
/// "BTCUSD" → "XBTUSD": Kraken's own name for the pair, keyed by the names everyone else uses.
pub fn kraken_pair_map(result: &Map<String, Value>) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for p in result.values() {
        if !truthy(&p["wsname"]) || p["status"] == "delisted" {
            continue;
        }
        let ws = p["wsname"].as_str().unwrap_or("");
        let mut bq = ws.split('/');
        let mut b = bq.next().unwrap_or("").to_string();
        let q = bq.next().unwrap_or("");
        if b == "XBT" {
            b = "BTC".into();
        } else if b == "XDG" {
            b = "DOGE".into();
        }
        m.insert(format!("{b}{q}"), js_str(&p["altname"]));
    }
    m
}
async fn kraken_pairs() -> HashMap<String, String> {
    cached("kraken:pairs", 6 * 3600000, async {
        let j = get_json("https://api.kraken.com/0/public/AssetPairs", &[], GetOpts::default()).await?;
        if j["error"].as_array().map(|a| !a.is_empty()).unwrap_or(false) {
            return Err(DataError::new(kraken_errors(&j)));
        }
        Ok(kraken_pair_map(&j["result"].as_object().cloned().unwrap_or_default()))
    })
    .await
    .unwrap_or_default()
}
async fn kraken_candles(pair: String, tf: String, limit: usize) -> DResult<Bars> {
    let keys: Vec<&str> = KRAKEN_NATIVE.iter().map(|x| x.0).collect();
    let Some(base) = native_base_of(&tf, &keys) else { return Err(DataError::new(format!("Kraken can't build a {tf} chart"))) };
    let iv = KRAKEN_NATIVE.iter().find(|x| x.0 == base).unwrap().1;
    let fail = |e: DataError| {
        mark("kraken", false, Some(&e));
        Err(e)
    };
    let j = match get_json(&format!("https://api.kraken.com/0/public/OHLC?pair={}&interval={iv}", encode_uri_component(&pair)), &[], GetOpts::default()).await {
        Ok(j) => j,
        Err(e) => return fail(e),
    };
    if j["error"].as_array().map(|a| !a.is_empty()).unwrap_or(false) {
        return fail(DataError::new(format!("Kraken: {}", kraken_errors(&j))));
    }
    let res = j["result"].as_object().cloned().unwrap_or_default();
    let Some(key) = res.keys().find(|k| *k != "last").cloned() else { return fail(DataError::new("Cannot read properties of undefined (reading 'map')")) };
    let out: Bars = res[&key]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|x| Bar { time: x[0].as_f64().unwrap_or(0.0) as i64, open: plus(&x[1]), high: plus(&x[2]), low: plus(&x[3]), close: plus(&x[4]), volume: plus(&x[6]) })
        .collect();
    mark("kraken", true, None);
    Ok(finish_tf(&out, &base, &tf, limit))
}

// ------------------------------------------------------------------------------------------------ Yahoo
static YAHOO_DOWN_UNTIL: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
pub fn yahoo_available() -> bool {
    now_ms() > YAHOO_DOWN_UNTIL.load(std::sync::atomic::Ordering::Relaxed)
}
fn yahoo_rate_limited() {
    YAHOO_DOWN_UNTIL.store(now_ms() + 10 * 60000, std::sync::atomic::Ordering::Relaxed);
}
const YAHOO_NATIVE: [(&str, (&str, &str)); 9] = [
    ("1m", ("1m", "7d")),
    ("2m", ("2m", "60d")),
    ("5m", ("5m", "60d")),
    ("15m", ("15m", "60d")),
    ("30m", ("30m", "60d")),
    ("1h", ("60m", "730d")),
    ("1D", ("1d", "20y")),
    ("1W", ("1wk", "max")),
    ("1M", ("1mo", "max")),
];
async fn yahoo_candles(symbol: String, tf: String, limit: usize) -> DResult<Bars> {
    if !yahoo_available() {
        return Err(DataError::new("Yahoo is rate limiting this connection (retrying in a few minutes)"));
    }
    let keys: Vec<&str> = YAHOO_NATIVE.iter().map(|x| x.0).collect();
    let Some(base) = native_base_of(&tf, &keys) else { return Err(DataError::new(format!("Yahoo can't build a {tf} chart"))) };
    let (interval, range) = YAHOO_NATIVE.iter().find(|x| x.0 == base).unwrap().1;
    let r = get_json(
        &format!("https://query1.finance.yahoo.com/v8/finance/chart/{}?interval={interval}&range={range}&includePrePost=false", encode_uri_component(&symbol)),
        &[],
        GetOpts::default(),
    )
    .await;
    let j = match r {
        Ok(j) => j,
        Err(e) => {
            if e.status == 429 {
                yahoo_rate_limited();
            }
            mark("yahoo", false, Some(&e));
            return Err(e);
        }
    };
    let out = parse_yahoo(&j, &base)?;
    mark("yahoo", true, None);
    Ok(finish_tf(&out, &base, &tf, limit))
}
/// Yahoo's chart JSON → bars (daily bars at the exchange's local date, UTC midnight). Error: Yahoo's message.
pub fn parse_yahoo(j: &Value, tf: &str) -> DResult<Bars> {
    let chart = &j["chart"];
    let r = &chart["result"][0];
    if !r.is_object() {
        let d = &chart["error"]["description"];
        return Err(DataError::new(if truthy(d) { js_str(d) } else { "Yahoo returned no data for that symbol".into() }));
    }
    let q = &r["indicators"]["quote"][0];
    let meta = &r["meta"];
    let off = meta["gmtoffset"].as_f64().unwrap_or(0.0);
    // gmtoffset is the exchange's offset NOW: the exchange's zone gives the offset of each bar's own date (audit D19).
    let zone = meta["exchangeTimezoneName"].as_str().and_then(|z| z.parse::<chrono_tz::Tz>().ok());
    let offset_at = |t: f64| -> f64 {
        use chrono::Offset;
        match zone {
            Some(z) => z.timestamp_opt(t as i64, 0).single().map(|d| d.offset().fix().local_minus_utc() as f64).unwrap_or(off),
            None => off,
        }
    };
    let daily = !intraday(tf);
    let ts = r["timestamp"].as_array().cloned().unwrap_or_default();
    let col = |k: &str| q[k].as_array().cloned().unwrap_or_default();
    let (o, h, l, c, v) = (col("open"), col("high"), col("low"), col("close"), col("volume"));
    let is_null = |a: &Vec<Value>, i: usize| a.get(i).map(|x| x.is_null()).unwrap_or(true);
    let mut out = vec![];
    for (i, t) in ts.iter().enumerate() {
        if is_null(&c, i) || is_null(&o, i) {
            continue;
        }
        let t = t.as_f64().unwrap_or(0.0);
        let time = if daily { ((t + offset_at(t)) / 86400.0).floor() as i64 * 86400 } else { t as i64 };
        let vv = v.get(i).cloned().unwrap_or(Value::Null);
        out.push(Bar {
            time,
            open: o[i].as_f64().unwrap_or(0.0),
            high: h.get(i).and_then(|x| x.as_f64()).unwrap_or(NAN),
            low: l.get(i).and_then(|x| x.as_f64()).unwrap_or(NAN),
            close: c[i].as_f64().unwrap_or(0.0),
            volume: if truthy(&vv) { vv.as_f64().unwrap_or(0.0) } else { 0.0 },
        });
    }
    Ok(dedupe(&out))
}

// ------------------------------------------------------------------------------------------------ Nasdaq
fn nq_class() -> &'static Mutex<HashMap<String, String>> {
    static M: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    M.get_or_init(Default::default)
}
/// Nasdaq's numbers come as "$1,234.50", "12.3%"; anything unreadable is 0.
pub fn nq_num(s: &Value) -> f64 {
    let text = match s {
        Value::Null => return 0.0,
        Value::Bool(b) => b.to_string(),
        _ => js_str(s),
    };
    let stripped: String = text.chars().filter(|c| !matches!(c, '$' | ',' | '%') && !c.is_whitespace()).collect();
    let Some(m) = rx(r"^[+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?").find(&stripped) else { return 0.0 };
    let v: f64 = m.as_str().parse().unwrap_or(0.0);
    if v.is_finite() {
        v
    } else {
        0.0
    }
}
/// Nasdaq stamps intraday points with New York wall-clock time written as if it were UTC.
pub fn ny_wall_to_utc(ms: i64) -> i64 {
    let wall_hour = chrono::DateTime::from_timestamp_millis(ms).map(|d| d.hour()).unwrap_or(0);
    for h in [4, 5] {
        let utc = ms + h * 3600000;
        if chrono_tz::America::New_York.timestamp_millis_opt(utc).single().map(|d| d.hour()) == Some(wall_hour) {
            return utc;
        }
    }
    ms + 5 * 3600000
}
async fn nasdaq_query(ticker: &str, path_fn: impl Fn(&str) -> String) -> DResult<(Value, String)> {
    let mut classes: Vec<String> = vec![];
    let known = nq_class().lock().get(ticker).cloned().unwrap_or_default();
    for c in [known.as_str(), "stocks", "etf", "index"] {
        if !c.is_empty() && !classes.iter().any(|x| x == c) {
            classes.push(c.into());
        }
    }
    let mut last_err: Option<DataError> = None;
    for cls in classes {
        match get_json(&path_fn(&cls), &NQ_HEADERS, GetOpts::default()).await {
            Ok(j) => {
                if truthy(&j["data"]) {
                    nq_class().lock().insert(ticker.into(), cls.clone());
                    mark("nasdaq", true, None);
                    return Ok((j, cls));
                }
                let msg = &j["status"]["bCodeMessage"][0]["errorMessage"];
                last_err = Some(DataError::new(if truthy(msg) { js_str(msg) } else { format!("Nasdaq has no data for {ticker}") }));
            }
            Err(e) => last_err = Some(e),
        }
    }
    let has_status = last_err.as_ref().map(|e| e.status != 0).unwrap_or(false);
    mark("nasdaq", !has_status, if has_status { last_err.as_ref() } else { None });
    Err(last_err.unwrap_or_else(|| DataError::new(format!("Nasdaq has no data for {ticker}"))))
}
struct NqToday {
    pts: Vec<(f64, f64)>,
    volume: f64,
}
async fn nasdaq_today(ticker: &str) -> DResult<NqToday> {
    let t = ticker.to_string();
    let (j, _) = nasdaq_query(ticker, |cls| format!("https://api.nasdaq.com/api/quote/{}/chart?assetclass={cls}", encode_uri_component(&t))).await?;
    let data = &j["data"];
    let mut pts = vec![];
    for p in data["chart"].as_array().cloned().unwrap_or_default() {
        let x = p["x"].as_f64().unwrap_or(NAN);
        if !x.is_finite() {
            continue;
        }
        let d = chrono::DateTime::from_timestamp_millis(clamp_to_int64(x, 0)).unwrap_or_default();
        let mins = d.hour() * 60 + d.minute();
        if (570..960).contains(&mins) {
            pts.push((x, p["y"].as_f64().unwrap_or(NAN))); // 09:30-16:00 New York
        }
    }
    Ok(NqToday { pts, volume: nq_num(&data["volume"]) })
}
async fn nasdaq_candles(ticker: String, tf: String, limit: usize) -> DResult<Bars> {
    if intraday(&tf) {
        let t = nasdaq_today(&ticker).await?;
        let minute: Bars = t
            .pts
            .iter()
            .map(|&(x, y)| {
                let tm = ((ny_wall_to_utc(x as i64) as f64 / 1000.0 / 60.0).floor() as i64) * 60;
                Bar { time: tm, open: y, high: y, low: y, close: y, volume: 0.0 }
            })
            .collect();
        return Ok(slice_last(&resample_to(&dedupe(&minute), &tf), limit));
    }
    let to = now_ms();
    let from = to - 3653 * 86400000; // Nasdaq serves up to ~10 years
    let t = ticker.clone();
    let (j, _) = nasdaq_query(&ticker, |cls| {
        format!("https://api.nasdaq.com/api/quote/{}/historical?assetclass={cls}&fromdate={}&limit=9999&todate={}", encode_uri_component(&t), iso_date(from), iso_date(to))
    })
    .await?;
    let rows = j["data"]["tradesTable"]["rows"].as_array().cloned().unwrap_or_default();
    let mut daily: Bars = vec![];
    for row in rows.iter().rev() {
        let date = row["date"].as_str().unwrap_or("");
        let mdy: Vec<&str> = date.split('/').collect();
        if mdy.len() < 3 {
            continue;
        }
        let time = series::utc_seconds(mdy[2].parse().unwrap_or(0), mdy[0].parse::<i64>().unwrap_or(1) - 1, mdy[1].parse().unwrap_or(1));
        let mut b = Bar { time, open: nq_num(&row["open"]), high: nq_num(&row["high"]), low: nq_num(&row["low"]), close: nq_num(&row["close"]), volume: nq_num(&row["volume"]) };
        if !(b.close > 0.0) {
            continue;
        }
        if b.open == 0.0 {
            b.open = b.close;
            if b.high == 0.0 {
                b.high = b.close;
            }
            if b.low == 0.0 {
                b.low = b.close;
            }
        }
        daily.push(b);
    }
    // Today's session isn't in the history table until the close, so build it from the intraday feed.
    if let Ok(t) = nasdaq_today(&ticker).await {
        if !t.pts.is_empty() {
            let day = (t.pts[0].0 / 86400e3).floor() as i64 * 86400;
            if daily.last().map(|l| l.time < day).unwrap_or(true) {
                let hi = t.pts.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
                let lo = t.pts.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
                daily.push(Bar { time: day, open: t.pts[0].1, high: hi, low: lo, close: t.pts.last().unwrap().1, volume: t.volume });
            }
        }
    }
    Ok(if tf == "1D" { slice_last(&daily, limit) } else { slice_last(&resample_to(&daily, &tf), limit) })
}

/// The full screener list (last-close data, with sectors), without the live overlay.
async fn full_screener(kind: &str) -> DResult<Vec<ScreenerRow>> {
    if offline() {
        return Ok(fixture_rows("screener-us.json"));
    }
    let k = kind.to_string();
    let r = cached(&format!("nq:screener-full:{kind}"), 6 * 3600000, async move {
        let j = get_json(&format!("https://api.nasdaq.com/api/screener/{k}?tableonly=true&limit=25&offset=0&download=true"), &NQ_HEADERS, GetOpts::default()).await?;
        let k2 = k.clone();
        Ok(tokio::task::spawn_blocking(move || {
            let data = &j["data"];
            let raw = if truthy(&data["rows"]) { data["rows"].as_array().cloned() } else { data["data"]["rows"].as_array().cloned() }.unwrap_or_default();
            let mut rows = Vec::with_capacity(raw.len());
            for o in raw {
                let ticker = o["symbol"].as_str().unwrap_or("").trim().to_string();
                if ticker.is_empty() || ticker.contains('^') || ticker.contains('/') {
                    continue;
                }
                let pick = |a: &str, b: &str| if o.get(a).map(|v| !v.is_null()).unwrap_or(false) { o[a].clone() } else { o[b].clone() };
                rows.push(ScreenerRow {
                    symbol: format!("US:{ticker}"),
                    ticker,
                    name: or_str(&[&o["name"], &o["companyName"]], ""),
                    price: nq_num(&pick("lastsale", "lastSalePrice")),
                    change_pct: nq_num(&pick("pctchange", "percentageChange")),
                    volume: nq_num(&o["volume"]),
                    market_cap: nq_num(&o["marketCap"]),
                    sector: or_str(&[&o["sector"]], if k2 == "etf" { "ETF" } else { "" }),
                    industry: or_str(&[&o["industry"]], ""),
                    country: or_str(&[&o["country"]], ""),
                    kind: RowKind::Stock,
                    ..Default::default()
                });
            }
            rows
        })
        .await
        .unwrap_or_default())
    })
    .await;
    if r.is_ok() {
        mark("nasdaq", true, None);
    }
    r
}
fn us_tickers() -> &'static Mutex<Option<HashSet<String>>> {
    static S: OnceLock<Mutex<Option<HashSet<String>>>> = OnceLock::new();
    S.get_or_init(Default::default)
}
/// Only a list that came is kept for the session (audit D10); a failure answers empty for this call.
async fn us_ticker_set() -> HashSet<String> {
    if let Some(s) = us_tickers().lock().clone() {
        return s;
    }
    match full_screener("stocks").await {
        Ok(rows) => {
            let s: HashSet<String> = rows.iter().map(|r| r.ticker.clone()).collect();
            *us_tickers().lock() = Some(s.clone());
            s
        }
        Err(_) => HashSet::new(),
    }
}
/// Live quotes for US symbols, 20 per request.
async fn nasdaq_live_quotes(tickers: &[String], default_class: &str) -> DResult<Quotes> {
    let etfs: HashSet<String> = if default_class.is_empty() { full_screener("etf").await.map(|r| r.into_iter().map(|x| x.ticker).collect()).unwrap_or_default() } else { HashSet::new() };
    let mut out = Quotes::new();
    let mut err: Option<DataError> = None;
    let chunks: Vec<Vec<String>> = tickers.chunks(20).map(|c| c.to_vec()).collect();
    let futs = chunks.iter().map(|chunk| {
        let qs: Vec<String> = chunk
            .iter()
            .map(|t| {
                let known = nq_class().lock().get(t).cloned().unwrap_or_default();
                let cls = if !known.is_empty() {
                    known
                } else if !default_class.is_empty() {
                    default_class.into()
                } else if etfs.contains(t) {
                    "etf".into()
                } else if ["NDX", "COMP", "RUT", "DJI"].contains(&t.as_str()) {
                    "index".into()
                } else {
                    "stocks".into()
                };
                format!("symbol={}", encode_uri_component(&format!("{}|{cls}", t.to_lowercase())))
            })
            .collect();
        let q = qs.join("&");
        async move { cached(&format!("nq:wl:{q}"), 5000, { let q = q.clone(); async move { get_json(&format!("https://api.nasdaq.com/api/quote/watchlist?{q}"), &NQ_HEADERS, GetOpts::default()).await } }).await }
    });
    for r in join_all(futs).await {
        match r {
            Ok(j) => {
                for o in j["data"].as_array().cloned().unwrap_or_default() {
                    out.insert(
                        js_str(&o["symbol"]),
                        Quote {
                            price: nq_num(&o["lastSalePrice"]),
                            change_pct: nq_num(&o["percentageChange"]),
                            volume: nq_num(&o["volume"]),
                            status: o.get("marketStatus").map(js_str),
                            error: String::new(),
                        },
                    );
                }
            }
            Err(e) => {
                if err.is_none() {
                    err = Some(e);
                }
            }
        }
    }
    match err {
        Some(e) => Err(e),
        None => Ok(out),
    }
}

// ------------------------------------------------------------------------------------------------ spreads
#[derive(Clone, Debug, PartialEq)]
pub struct SpreadParts {
    pub a: String,
    pub op: String,
    pub b: String,
}
fn is_num_str(x: &str) -> bool {
    test(r"^-?\d+(\.\d+)?$", x.trim())
}
/// Spreads and ratios, like TradingView's BTCUSDT/ETHUSDT or AAPL - MSFT: one operator between two symbols (or a
/// symbol and a number). Canonical id: "SPREAD:<id> <op> <id>", spaces around op.
pub fn parse_spread(raw: &str) -> Option<SpreadParts> {
    let s = raw.trim().to_uppercase();
    if s.starts_with("SPREAD:") {
        let m = rx(r"^SPREAD:(.+?) ([/*+-]) (.+)$").captures(&s)?;
        return Some(SpreadParts { a: m[1].into(), op: m[2].into(), b: m[3].into() });
    }
    if let Some(fx) = rx(r"^([A-Z]{3})/([A-Z]{3})$").captures(&s) {
        if FIAT.contains(&&fx[1]) && FIAT.contains(&&fx[2]) {
            return None; // EUR/USD is a pair, not a ratio
        }
    }
    // SOL/USDT, BTC/USD: a quote currency on the right means a trading pair, not a ratio.
    if test(r"^[A-Z0-9]{2,12}/(USDT|USDC|FDUSD|BUSD|USD)$", &s) {
        return None;
    }
    for re in [r"^(.+?)\s*([/*])\s*(.+)$", r"^(.+?)\s+([+-])\s+(.+)$"] {
        if let Some(m) = rx(re).captures(&s) {
            if !m[1].trim().is_empty() && !m[3].trim().is_empty() {
                return Some(SpreadParts { a: m[1].trim().into(), op: m[2].into(), b: m[3].trim().into() });
            }
        }
    }
    None
}
/// "crypto" | "fx" | "stock" | "global"
pub fn kind_of(id: &str) -> &'static str {
    let ex = id.split(':').next().unwrap_or("");
    match ex {
        "BINANCE" | "COINBASE" | "KRAKEN" => "crypto",
        "FX" => "fx",
        "US" => "stock",
        _ => "global",
    }
}
fn crypto_parts(ticker: &str) -> (String, String) {
    match rx(r"^(.+?)(USDT|USDC|FDUSD|USD|BTC|ETH|EUR|BNB)$").captures(ticker) {
        Some(m) => (m[1].into(), m[2].into()),
        None => (ticker.into(), "USDT".into()),
    }
}

// ------------------------------------------------------------------------------------------------ resolve
fn resolve_symbol(raw: String) -> BoxFuture<'static, DResult<Symbol>> {
    async move {
        let input: String = raw.trim().to_uppercase().chars().filter(|c| !c.is_whitespace()).collect();
        if input.is_empty() {
            return Err(DataError::bad_input("Empty symbol"));
        }
        // NQ1!, CME_MINI:NQ1!, MNQ: futures. A bare root that is also a US stock ticker (ES) stays the stock.
        if let Some(f) = rx(r"^(CME(?:_MINI)?:)?([A-Z]{2,3})(1!)?$").captures(&input) {
            if futures_of(&f[2]).is_some() {
                let s = sym3("CME", &format!("{}1!", &f[2]));
                if f.get(1).is_some() || f.get(3).is_some() || !us_ticker_set().await.contains(&f[2]) {
                    return Ok(s);
                }
            }
        }
        // BTCUSDT.P, BTC.P, BTCPERP, BINANCE:ETHUSDT.P: crypto perpetual futures, TradingView's ".P".
        if let Some(p) = rx(r"^(?:BINANCE:)?([A-Z0-9]{2,15}?)(USDT|USDC)?[-/]?(?:\.P|PERP)$").captures(&input) {
            let t = format!("{}{}.P", &p[1], p.get(2).map(|x| x.as_str()).unwrap_or("USDT"));
            return Ok(sym3("BINANCE", &t));
        }
        // Tickers go into upstream URLs, so only the characters real tickers use are allowed.
        let mut check = input.clone();
        if let Some(m) = rx(r"(^|:)\^").captures(&input) {
            let whole = m.get(0).unwrap();
            check.replace_range(whole.range(), &format!("{}A", &m[1]));
        }
        if !test(r"^([A-Z0-9_]{1,20}:)?[A-Z0-9][A-Z0-9.\-_^=/]{0,29}$", &check) {
            return Err(DataError::bad_input(format!("\"{}\" isn't a symbol", raw.chars().take(40).collect::<String>())));
        }
        if input.contains(':') {
            let mut parts = input.split(':');
            let ex = parts.next().unwrap_or("").to_string();
            let t = parts.next().unwrap_or("").to_string();
            return Ok(Symbol { id: format!("{ex}:{t}"), exchange: ex, ticker: t });
        }
        let fx = input.replacen('/', "", 1);
        if test("^[A-Z]{6}$", &fx) && FIAT.contains(&&fx[..3]) && FIAT.contains(&&fx[3..]) {
            return Ok(sym3("FX", &fx));
        }
        if metal(&fx).is_some() {
            return Ok(sym3("FX", &fx));
        }
        if test("[=^.]", &input) {
            return Ok(sym3("YAHOO", &input));
        }
        let bin = binance_symbol_map().await;
        if bin.map.is_empty() {
            // Binance unreachable (blocked country, firewall): recognise crypto without its symbol list.
            if let Some(p) = rx(r"^([A-Z0-9]{2,12})[-/]?(USDT|USDC|FDUSD)$").captures(&input) {
                return Ok(sym3("BINANCE", &format!("{}{}", &p[1], &p[2])));
            }
            let base = rx(r"[-/]?USD$").replace(&input, "").to_string();
            if MAJOR_CRYPTO.contains(&base.as_str()) {
                return Ok(sym3("BINANCE", &format!("{base}USDT")));
            }
        }
        if let Some(sp) = rx(r"^([A-Z0-9]{2,12})/([A-Z0-9]{2,6})$").captures(&input) {
            let t = format!("{}{}", &sp[1], &sp[2]);
            if bin.has(&t) {
                return Ok(sym3("BINANCE", &t));
            }
        }
        if bin.has(&input) {
            return Ok(sym3("BINANCE", &input));
        }
        let crypto = rx("[-/]").replace_all(&input, "").to_string();
        if bin.has(&format!("{crypto}USDT")) && !us_ticker_set().await.contains(&input) {
            return Ok(sym3("BINANCE", &format!("{crypto}USDT")));
        }
        if test(r"^[A-Z]{2,10}-USD$", &input) {
            return Ok(sym3("COINBASE", &input));
        }
        Ok(sym3("US", &input))
    }
    .boxed()
}
fn resolve_spread(sp: SpreadParts) -> BoxFuture<'static, DResult<Symbol>> {
    async move {
        if parse_spread(&sp.a).is_some() || parse_spread(&sp.b).is_some() {
            return Err(DataError::bad_input("Use one operator per spread, like BTCUSDT/ETHUSDT"));
        }
        if is_num_str(&sp.a) && is_num_str(&sp.b) {
            return Err(DataError::bad_input("A spread needs at least one symbol"));
        }
        let side = |p: String| async move {
            if is_num_str(&p) {
                Ok(series::num_str(p.trim().parse::<f64>().unwrap_or(NAN)))
            } else {
                resolve(&p).await.map(|s| s.id)
            }
        };
        let (a, b) = futures::join!(side(sp.a.clone()), side(sp.b.clone()));
        let (a, b) = (a?, b?);
        Ok(Symbol { id: format!("SPREAD:{a} {} {b}", sp.op), exchange: "SPREAD".into(), ticker: format!("{a} {} {b}", sp.op) })
    }
    .boxed()
}
/// What a person typed → an "EXCHANGE:TICKER" symbol.
pub fn resolve(raw: &str) -> BoxFuture<'static, DResult<Symbol>> {
    let raw = raw.to_string();
    async move {
        let sp = parse_spread(&raw);
        // ETH/BTC is Binance's ETHBTC pair when Binance lists it; otherwise it's a ratio.
        if let Some(sp) = &sp {
            if sp.op == "/" && test("^[A-Z0-9]{2,12}$", &sp.a) && test("^[A-Z0-9]{2,6}$", &sp.b) {
                if binance_symbol_map().await.has(&format!("{}{}", sp.a, sp.b)) {
                    return resolve_symbol(raw).await;
                }
                return resolve_spread(sp.clone()).await;
            }
        }
        match sp {
            Some(sp) => resolve_spread(sp).await,
            None => resolve_symbol(raw).await,
        }
    }
    .boxed()
}

// ------------------------------------------------------------------------------------------------ candles
fn ttl_for(tf: &str) -> i64 {
    let s = tf_seconds(tf);
    if s < 60.0 {
        1500
    } else if s < 3600.0 {
        4000
    } else if s < 86400.0 {
        15000
    } else {
        60000
    }
}

async fn spread_candles(sym: Symbol, tf: String, limit: usize) -> DResult<CandlesResult> {
    let Some(sp) = parse_spread(&sym.id) else {
        return Err(DataError::status(format!("\"{}\" isn't a spread", sym.id.chars().take(40).collect::<String>()), 500));
    };
    let side = |p: String, tf: String| async move {
        if is_num_str(&p) {
            Ok((Some(p.trim().parse::<f64>().unwrap_or(NAN)), CandlesResult::default()))
        } else {
            get_candles(&p, &tf, limit).await.map(|r| (None, r))
        }
    };
    let (ra, rb) = futures::join!(side(sp.a.clone(), tf.clone()), side(sp.b.clone(), tf.clone()));
    let (ra, rb) = (ra?, rb?);
    let op = sp.op.clone();
    let f = move |x: f64, y: f64| match op.as_str() {
        "/" => x / y,
        "*" => x * y,
        "+" => x + y,
        _ => x - y,
    };
    let combine = |ba: &Bar, bb: &Bar, time: i64| {
        let o = f(ba.open, bb.open);
        let c = f(ba.close, bb.close);
        let (mut hi, mut lo) = (f64::NEG_INFINITY, f64::INFINITY);
        for p in [o, c, f(ba.high, bb.high), f(ba.low, bb.low)] {
            if p.is_finite() {
                hi = hi.max(p);
                lo = lo.min(p);
            }
        }
        Bar { time, open: o, high: hi, low: lo, close: c, volume: 0.0 }
    };
    let k = |v: f64| Bar { time: 0, open: v, high: v, low: v, close: v, volume: 0.0 };
    let mut candles = vec![];
    if let Some(ca) = ra.0 {
        for x in &rb.1.candles {
            candles.push(combine(&k(ca), x, x.time));
        }
    } else if let Some(cb) = rb.0 {
        for x in &ra.1.candles {
            candles.push(combine(x, &k(cb), x.time));
        }
    } else {
        let by_time: HashMap<i64, Bar> = rb.1.candles.iter().map(|b| (b.time, *b)).collect();
        for x in &ra.1.candles {
            if let Some(y) = by_time.get(&x.time) {
                candles.push(combine(x, y, x.time));
            }
        }
    }
    let kept: Bars = candles.into_iter().filter(|b| b.open.is_finite() && b.close.is_finite()).collect();
    if kept.is_empty() {
        return Err(DataError::status("The two symbols have no bars at the same times", 422));
    }
    let from: Vec<String> = [ra.1.provider, rb.1.provider].into_iter().filter(|p| !p.is_empty()).collect();
    Ok(CandlesResult {
        symbol: sym.id,
        tf,
        provider: if from.is_empty() { "constant".into() } else { from.join(" + ") },
        candles: slice_last(&kept, limit),
        notes: vec!["Spread built from both symbols' bars at matching times.".into()],
    })
}

/// Same provider chains, order, notes and in-memory cache TTLs as the JS. tf like "1D", "15m"; limit 10..20000.
pub fn get_candles(raw_symbol: &str, tf: &str, limit_in: usize) -> BoxFuture<'static, DResult<CandlesResult>> {
    let (raw, tf) = (raw_symbol.to_string(), tf.to_string());
    async move {
        if let Err(e) = series::parse_tf(&tf) {
            return Err(DataError::bad_input(e.to_string()));
        }
        let limit = (if limit_in == 0 { 1500 } else { limit_in }).clamp(10, 20000);
        let sym = resolve(&raw).await?;
        if sym.exchange == "SPREAD" {
            return spread_candles(sym, tf, limit).await;
        }
        // Your own imported bars (<data>/charts/imports/<NAME>.csv), read on a worker (audit P8)
        if sym.exchange == "CSV" {
            let (t, f) = (sym.ticker.clone(), tf.clone());
            return tokio::task::spawn_blocking(move || super::imports::csv_candles(&t, &f, limit as i64))
                .await
                .map_err(|e| DataError::new(e.to_string()))?
                .map(|c| CandlesResult { symbol: c.symbol, tf: c.tf, provider: c.provider, candles: c.candles, notes: c.notes })
                .map_err(|e| DataError::status(e.message, e.status));
        }
        if offline() {
            return fixture_candles(&sym, &tf, limit);
        }
        let key = format!("candles:{}:{tf}:{limit}", sym.id);
        cached(&key, ttl_for(&tf), load_candles(sym, tf, limit)).await
    }
    .boxed()
}

async fn load_candles(sym: Symbol, tf: String, limit: usize) -> DResult<CandlesResult> {
    let t = sym.ticker.clone();
    let mut chain: Vec<ChainStep> = vec![];
    macro_rules! st {
        ($name:expr, $f:expr) => {{
            let (t2, tf2) = (t.clone(), tf.clone());
            let _ = &t2;
            chain.push(step($name, move || $f(t2, tf2)));
        }};
    }
    if sym.exchange == "BINANCE" && t.ends_with(".P") {
        let pair = t[..t.len() - 2].to_string();
        let (p1, p2, tf1, tf2) = (pair.clone(), pair, tf.clone(), tf.clone());
        chain.push(step("Binance futures", move || binance_candles(p1, tf1, limit, true, Hosts::Global)));
        chain.push(step("Bybit", move || bybit_candles(p2, tf2, limit)));
    } else if sym.exchange == "BINANCE" {
        let (base, quote) = crypto_parts(&t);
        let usd_quote = ["USDT", "USDC", "FDUSD", "USD"].contains(&quote.as_str());
        st!("Binance", |t, tf| binance_candles(t, tf, limit, false, Hosts::Global));
        if usd_quote {
            let (b1, b2, tf1, tf2) = (format!("{base}-USD"), format!("{}USD", kraken_asset(&base)), tf.clone(), tf.clone());
            chain.push(step("Coinbase", move || coinbase_candles(b1, tf1, limit)));
            chain.push(step("Kraken", move || kraken_candles(b2, tf2, limit)));
        }
        // Binance.US last, under its own name: its prices are its own
        st!("Binance.US", |t, tf| binance_candles(t, tf, limit, false, Hosts::Us));
    } else if sym.exchange == "COINBASE" {
        st!("Coinbase", |t, tf| coinbase_candles(t, tf, limit));
    } else if sym.exchange == "KRAKEN" {
        st!("Kraken", |t, tf| kraken_candles(t, tf, limit));
    } else if sym.exchange == "FX" && metal(&t).is_some() {
        let m = metal(&t).unwrap();
        chain = feeds::fx_chain(&t, &tf, limit);
        let (y, tf1) = (m.yahoo.to_string(), tf.clone());
        chain.push(step("Yahoo", move || yahoo_candles(y, tf1, limit)));
        if !m.token.is_empty() {
            let (a, b, tf2, tf3) = (format!("{}USDT", m.token), format!("{}-USD", m.token), tf.clone(), tf.clone());
            chain.push(step("Binance", move || binance_candles(a, tf2, limit, false, Hosts::Global)));
            chain.push(step("Coinbase", move || coinbase_candles(b, tf3, limit)));
        }
    } else if sym.exchange == "FX" {
        chain = feeds::fx_chain(&t, &tf, limit);
        let (y, tf1) = (format!("{t}=X"), tf.clone());
        chain.push(step("Yahoo", move || yahoo_candles(y, tf1, limit)));
        st!("Kraken", |t, tf| kraken_candles(t, tf, limit));
    } else if sym.exchange == "OANDA" {
        if !feeds::has_oanda() {
            return Err(DataError::bad_input("OANDA symbols need your own OANDA token in data/feeds.json. See the README's own data feed section."));
        }
        st!("OANDA", |t, tf| feeds::oanda_candles(t, tf, limit));
    } else if sym.exchange == "CME" && futures_of(t.trim_end_matches("1!")).is_some() {
        let root = t.trim_end_matches("1!").to_string();
        let yahoo = futures_of(&root).unwrap().yahoo.to_string();
        chain = feeds::futures_chain(&root, &tf, limit);
        let tf1 = tf.clone();
        chain.push(step("Yahoo (delayed)", move || yahoo_candles(yahoo, tf1, limit)));
    } else if sym.exchange == "US" {
        // Your own keys (feeds.json) go first; the public sources stay behind them.
        chain = feeds::stock_chain(&t, &tf, limit);
        if intraday(&tf) {
            st!("Yahoo", |t, tf| yahoo_candles(t, tf, limit));
            st!("Nasdaq", |t, tf| nasdaq_candles(t, tf, limit));
        } else {
            st!("Nasdaq", |t, tf| nasdaq_candles(t, tf, limit));
            st!("Yahoo", |t, tf| yahoo_candles(t, tf, limit));
        }
    } else {
        st!("Yahoo", |t, tf| yahoo_candles(t, tf, limit));
    }
    let res = try_chain(chain).await?;
    let mut notes = vec![];
    // Plain words on the chart; the technical reason stays in the log and the health map.
    let mut public_fails = vec![];
    for f in &res.fallbacks {
        if !feeds::is_key_provider(f) {
            public_fails.push(f.clone());
            continue;
        }
        let why = rx(r"^[^:]*:\s*").replace(f, "").to_string();
        let mut cap = why.clone();
        if let Some(c) = why.chars().next() {
            cap = c.to_uppercase().collect::<String>() + &why[c.len_utf8()..];
        }
        notes.push(format!("{cap}, so this chart uses {}.", res.provider));
    }
    if !public_fails.is_empty() {
        let mut busy: Vec<String> = vec![];
        for f in &public_fails {
            let name = f.split(':').next().unwrap_or("").trim().to_string();
            if !busy.contains(&name) {
                busy.push(name);
            }
        }
        notes.push(format!("{} isn't answering right now, so this chart uses {}.", busy.join(" and "), res.provider));
    }
    if res.provider == "Yahoo (delayed)" {
        notes.push("Delayed about 10 minutes, because CME charges for live futures data. Your own Polygon futures key in data/feeds.json makes it live.".into());
    }
    if sym.exchange == "CME" && res.provider.starts_with("Polygon ") {
        notes.push(format!(
            "Front contract {} from your Polygon key, not joined to older contracts. Whether it's live depends on your Polygon futures plan.",
            &res.provider[8..]
        ));
    }
    if res.provider == "Alpaca (IEX)" {
        notes.push("Live from your Alpaca key on the free IEX feed: prices are live, volume counts IEX trades only.".into());
    }
    if res.provider == "OANDA" {
        notes.push("OANDA's own prices from your token, not exchange data: volume counts price changes, not contracts or shares.".into());
    }
    if let Some(m) = metal(&t) {
        if res.provider != "Yahoo" && res.provider != "OANDA" {
            notes.push(format!("This chart follows {}, a token backed by real gold, until Yahoo's gold feed is back.", if m.token.is_empty() { "undefined" } else { m.token }));
        }
    }
    if sym.exchange == "US" && res.provider == "Nasdaq" && intraday(&tf) {
        notes.push("Free intraday stock data covers today only and has no volume per bar. Older bars and volume appear when Yahoo is back.".into());
    }
    if res.provider == "Kraken" {
        notes.push("Kraken's free feed shows the last 720 bars.".into());
    }
    Ok(CandlesResult { symbol: sym.id, tf, provider: res.provider, candles: res.candles, notes })
}

// ------------------------------------------------------------------------------------------------ quotes
/// Latest price and day change for a list of symbols (watchlists, paper trading, heatmaps).
pub async fn get_quotes(symbols: &[String]) -> Quotes {
    let resolved: Vec<Option<Symbol>> = join_all(symbols.iter().map(|s| resolve(s))).await.into_iter().map(|r| r.ok()).collect();
    let mut out = Quotes::new();
    let mut binance: Vec<String> = resolved.iter().flatten().filter(|r| r.exchange == "BINANCE" && !r.ticker.ends_with(".P")).map(|r| r.ticker.clone()).collect();
    if !binance.is_empty() && !offline() {
        binance.sort();
        let json = format!("[{}]", binance.iter().map(|b| format!("\"{b}\"")).collect::<Vec<_>>().join(","));
        let url = format!("/api/v3/ticker/24hr?symbols={}", encode_uri_component(&json));
        if let Ok(j) = cached(&format!("binance:24h:{}", binance.join(",")), 3000, async move { binance_get(&url, GetOpts::default(), Hosts::All).await }).await {
            for o in j.as_array().cloned().unwrap_or_default() {
                out.insert(
                    format!("BINANCE:{}", o["symbol"].as_str().unwrap_or("")),
                    Quote { price: plus(&o["lastPrice"]), change_pct: plus(&o["priceChangePercent"]), volume: plus(&o["quoteVolume"]), ..Default::default() },
                );
            }
        }
    }
    let us: Vec<Symbol> = resolved.iter().flatten().filter(|r| r.exchange == "US").cloned().collect();
    if !us.is_empty() && !offline() {
        let tickers: Vec<String> = us.iter().map(|s| s.ticker.clone()).collect();
        if let Ok(live) = nasdaq_live_quotes(&tickers, "").await {
            for s in &us {
                if let Some(q) = live.get(&s.ticker) {
                    out.insert(s.id.clone(), q.clone());
                }
            }
        }
    }
    let rest: Vec<Symbol> = resolved.iter().flatten().filter(|r| !out.contains_key(&r.id)).cloned().collect();
    // at most 6 at a time: a watchlist sends up to 200 symbols every 5 s, and the 1D cache lives 60 s; all at once,
    // a burst would hit Yahoo with ~200 requests and one 429 turns Yahoo off app-wide for 10 minutes
    let got: Vec<_> = {
        use futures::StreamExt;
        // owned ids: a future borrowing `rest` inside the stream would not be Send for every lifetime (axum, rpc)
        let ids: Vec<String> = rest.iter().map(|r| r.id.clone()).collect();
        futures::stream::iter(ids).map(|id| async move { get_candles(&id, "1D", 3).await }).buffered(6).collect().await
    };
    for (r, c) in rest.iter().zip(got) {
        let q = match c {
            Err(e) => Quote { error: e.message, ..Default::default() },
            Ok(c) if c.candles.is_empty() => Quote { error: "Cannot read properties of undefined (reading 'close')".into(), ..Default::default() },
            Ok(c) => {
                let last = *c.candles.last().unwrap();
                let n = c.candles.len();
                Quote { price: last.close, change_pct: if n > 1 { (last.close - c.candles[n - 2].close) / c.candles[n - 2].close * 100.0 } else { 0.0 }, volume: last.volume, ..Default::default() }
            }
        };
        out.entry(r.id.clone()).or_insert(q);
    }
    out
}

/// Live bid and ask for the tester's spread setting. Only the crypto exchanges publish one for free.
pub async fn get_spread(raw: &str) -> DResult<SpreadQuote> {
    let sym = resolve(raw).await?;
    let finish = |bid: f64, ask: f64, source: &str| -> DResult<SpreadQuote> {
        if !(bid > 0.0 && ask >= bid) {
            return Err(DataError::new(format!("{source} sent no usable bid and ask")));
        }
        Ok(SpreadQuote { symbol: sym.id.clone(), bid, ask, spread_pct: (200.0 * (ask - bid)) / (ask + bid), source: source.into() })
    };
    if sym.exchange == "BINANCE" && sym.ticker.ends_with(".P") {
        let d = binance_futures_get(&format!("/fapi/v1/ticker/bookTicker?symbol={}", encode_uri_component(&sym.ticker[..sym.ticker.len() - 2])), GetOpts::default()).await?;
        finish(plus(&d["bidPrice"]), plus(&d["askPrice"]), "Binance futures")
    } else if sym.exchange == "BINANCE" {
        let d = binance_get(&format!("/api/v3/ticker/bookTicker?symbol={}", encode_uri_component(&sym.ticker)), GetOpts::default(), Hosts::All).await?;
        finish(plus(&d["bidPrice"]), plus(&d["askPrice"]), "Binance")
    } else if sym.exchange == "COINBASE" {
        let d = get_json(&format!("https://api.exchange.coinbase.com/products/{}/ticker", encode_uri_component(&sym.ticker)), &[], GetOpts::default()).await?;
        finish(plus(&d["bid"]), plus(&d["ask"]), "Coinbase")
    } else if sym.exchange == "KRAKEN" {
        let j = get_json(&format!("https://api.kraken.com/0/public/Ticker?pair={}", encode_uri_component(&sym.ticker)), &[], GetOpts::default()).await?;
        if j["error"].as_array().map(|a| !a.is_empty()).unwrap_or(false) {
            return Err(DataError::new(format!("Kraken: {}", kraken_errors(&j))));
        }
        let r = j["result"].as_object().and_then(|o| o.values().next().cloned()).unwrap_or(Value::Null);
        finish(plus(&r["b"][0]), plus(&r["a"][0]), "Kraken")
    } else {
        Err(DataError::bad_input("A live spread is only published for crypto (Binance, Coinbase and Kraken). Enter one by hand for this market."))
    }
}

// ------------------------------------------------------------------------------------------------ search
pub async fn search(q: &str) -> Vec<SearchHit> {
    let query = q.trim().to_uppercase();
    if query.is_empty() {
        return vec![];
    }
    let mut results: Vec<SearchHit> = vec![];
    let csv_query = rx("^CSV:").replace(&query, "").to_string();
    for f in super::imports::list_imports_ready() {
        if f.error.is_empty() && (f.name.contains(&csv_query) || query == "CSV") {
            results.push(hit(f.symbol.clone(), format!("Your file, {} {} bars", group_thousands(f.bars as i64), f.tf), "your data", "CSV"));
        }
    }
    if query.starts_with("OANDA:") && query.len() > 6 {
        results.push(hit(query.clone(), "From your OANDA token".into(), "your feed", "OANDA"));
    }
    let root = rx("1!?$").replace(&rx("^CME(_MINI)?:").replace(&query, ""), "").to_string();
    for f in FUTURES.iter() {
        if (root.len() >= 2 && f.root.starts_with(&root)) || (query.len() >= 4 && f.name.to_uppercase().contains(&query)) {
            results.push(hit(format!("CME:{}1!", f.root), f.name.into(), "futures", "CME"));
        }
    }
    let q_no_slash = query.replacen('/', "", 1);
    for m in METALS.iter() {
        if query.len() >= 2 && (m.ticker.starts_with(&q_no_slash) || m.word.starts_with(&query)) {
            results.push(hit(format!("FX:{}", m.ticker), m.name.into(), "commodity", "FX"));
        }
    }
    let bin = binance_symbol_map().await;
    let coin = rx(r"[-/]?(\.P|PERP)$").replace(&rx("^BINANCE:").replace(&query, ""), "").to_string();
    let mut hits_t: Vec<String> = bin.order.iter().filter(|t| t.starts_with(&coin) || bin.map[*t].0 == coin).cloned().collect();
    hits_t.sort_by(|a, b| {
        let ua = if bin.map[a].1 == "USDT" { -1 } else { 0 };
        let ub = if bin.map[b].1 == "USDT" { -1 } else { 0 };
        ua.cmp(&ub).then(a.len().cmp(&b.len()))
    });
    let crypto_hits: Vec<SearchHit> = hits_t.iter().take(8).map(|t| hit(format!("BINANCE:{t}"), format!("{} / {}", bin.map[t].0, bin.map[t].1), "crypto", "Binance")).collect();
    let mut bases: Vec<String> = vec![];
    for h in &crypto_hits {
        let b = h.name.split(" / ").next().unwrap_or("").to_string();
        if !bases.contains(&b) {
            bases.push(b);
        }
    }
    bases.truncate(3);
    let (cbl, krl, perps) = if bases.is_empty() { (HashSet::new(), HashMap::new(), HashSet::new()) } else { if offline() { (HashSet::new(), HashMap::new(), perp_symbols().await) } else { futures::join!(coinbase_products(), kraken_pairs(), perp_symbols()) } };
    let mut feed_hits = vec![];
    for b in &bases {
        if cbl.contains(&format!("{b}-USD")) {
            feed_hits.push(hit(format!("COINBASE:{b}-USD"), format!("{b} / USD"), "crypto", "Coinbase"));
        }
        if let Some(k) = krl.get(&format!("{b}USD")) {
            feed_hits.push(hit(format!("KRAKEN:{k}"), format!("{b} / USD"), "crypto", "Kraken"));
        }
    }
    // The perpetual future for the same coin, as TradingView lists BTCUSDT.P under BTCUSDT.
    for b in &bases {
        if perps.contains(&format!("{b}USDT")) {
            feed_hits.push(hit(format!("BINANCE:{b}USDT.P"), format!("{b} / USDT perpetual"), "futures", "Binance"));
        }
    }
    let q_no_ex = rx("^BINANCE:").replace(&query, "").to_string();
    let perp_first = coin != q_no_ex;
    let is_perp = |f: &SearchHit| f.symbol.ends_with(".P");
    if perp_first {
        results.extend(feed_hits.iter().filter(|f| is_perp(f)).cloned());
    }
    results.extend(crypto_hits.iter().take(1).cloned());
    results.extend(feed_hits.iter().filter(|f| !perp_first || !is_perp(f)).cloned());
    results.extend(crypto_hits.iter().skip(1).cloned());
    for a in FIAT {
        for b in FIAT {
            if a != b && format!("{a}{b}").starts_with(&q_no_slash) {
                results.push(hit(format!("FX:{a}{b}"), format!("{a} / {b}"), "forex", "FX"));
            }
        }
    }
    let nq = async {
        let mut out = vec![];
        if let Ok(j) = get_json(&format!("https://api.nasdaq.com/api/autocomplete/slookup/10?search={}", encode_uri_component(q)), &NQ_HEADERS, GetOpts::default()).await {
            for o in j["data"].as_array().cloned().unwrap_or_default() {
                out.push(SearchHit {
                    symbol: format!("US:{}", js_str(&o["symbol"])),
                    name: js_str(&o["name"]),
                    kind: or_str(&[&o["asset"], &o["subCategory"]], "stock").to_lowercase(),
                    exchange: or_str(&[&o["exchange"]], "US"),
                });
            }
        }
        out
    };
    let yh = async {
        let mut out = vec![];
        if !yahoo_available() {
            return out;
        }
        match get_json(&format!("https://query1.finance.yahoo.com/v1/finance/search?q={}&quotesCount=8&newsCount=0", encode_uri_component(q)), &[], GetOpts::default()).await {
            Err(e) => {
                if e.status == 429 {
                    yahoo_rate_limited();
                }
            }
            Ok(j) => {
                for o in j["quotes"].as_array().cloned().unwrap_or_default() {
                    let s = js_str(&o["symbol"]);
                    if s.is_empty() || test("^[A-Z]+$", &s) || o["quoteType"] == "CRYPTOCURRENCY" {
                        continue;
                    }
                    out.push(SearchHit {
                        symbol: format!("YAHOO:{s}"),
                        name: or_str(&[&o["shortname"], &o["longname"]], &s),
                        kind: js_str(&o["quoteType"]).to_lowercase(),
                        exchange: or_str(&[&o["exchDisp"]], "Yahoo"),
                    });
                }
            }
        }
        out
    };
    let (n, y) = if offline() { (vec![], vec![]) } else { futures::join!(nq, yh) };
    results.extend(n);
    results.extend(y);
    let mut seen = HashSet::new();
    let mut out = vec![];
    for r in results {
        if seen.insert(r.symbol.clone()) {
            out.push(r);
            if out.len() == 30 {
                break;
            }
        }
    }
    out
}
fn group_thousands(n: i64) -> String {
    let s = n.abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 {
        format!("-{out}")
    } else {
        out
    }
}

// ------------------------------------------------------------------------------------------------ screeners
/// kind "stocks" | "etf": the full list with live quotes overlaid on the 200 biggest.
pub async fn nasdaq_screener(kind: &str) -> DResult<Vec<ScreenerRow>> {
    if offline() {
        return full_screener(kind).await;
    }
    let k = kind.to_string();
    cached(&format!("nq:screener:{kind}"), 60000, async move {
        let mut rows = full_screener(&k).await?;
        // The full list (with sectors) is last-close data, so overlay live quotes on the 200 biggest.
        let mut idx: Vec<usize> = (0..rows.len()).collect();
        idx.sort_by(|&x, &y| rows[y].market_cap.partial_cmp(&rows[x].market_cap).unwrap_or(std::cmp::Ordering::Equal));
        idx.truncate(200);
        let top: Vec<String> = idx.iter().map(|&i| rows[i].ticker.clone()).collect();
        if let Ok(live) = nasdaq_live_quotes(&top, if k == "etf" { "etf" } else { "stocks" }).await {
            for &i in &idx {
                let row = &mut rows[i];
                if let Some(q) = live.get(&row.ticker) {
                    if q.price == 0.0 {
                        continue;
                    }
                    row.price = q.price;
                    row.change_pct = q.change_pct;
                    if q.volume != 0.0 {
                        row.volume = q.volume;
                    }
                    row.live = true;
                }
            }
        }
        Ok(rows)
    })
    .await
}

pub async fn crypto_screener() -> DResult<Vec<ScreenerRow>> {
    if offline() {
        return Ok(fixture_rows("screener-crypto.json"));
    }
    cached("screener:crypto", 20000, async {
        let bin = binance_symbol_map().await;
        match binance_get("/api/v3/ticker/24hr", GetOpts::default(), Hosts::All).await {
            Ok(j) => {
                let mut rows = vec![];
                for o in j.as_array().cloned().unwrap_or_default() {
                    let t = o["symbol"].as_str().unwrap_or("").to_string();
                    let Some((base, quote)) = bin.map.get(&t) else { continue };
                    if quote != "USDT" || test("(UP|DOWN|BULL|BEAR)USDT$", &t) || !(plus(&o["quoteVolume"]) > 0.0) {
                        continue;
                    }
                    rows.push(ScreenerRow {
                        symbol: format!("BINANCE:{t}"),
                        ticker: t,
                        name: base.clone(),
                        price: plus(&o["lastPrice"]),
                        change_pct: plus(&o["priceChangePercent"]),
                        volume: plus(&o["quoteVolume"]),
                        high: plus(&o["highPrice"]),
                        low: plus(&o["lowPrice"]),
                        sector: "Crypto".into(),
                        kind: RowKind::Crypto,
                        ..Default::default()
                    });
                }
                Ok(rows)
            }
            Err(_) => {
                // Binance blocked: Kraken's ticker (change measured from today's UTC open)
                let j = get_json("https://api.kraken.com/0/public/Ticker", &[], GetOpts::default()).await?;
                let mut rows = vec![];
                for (k, v) in j["result"].as_object().cloned().unwrap_or_default() {
                    if !test("USD$", &k) || test("USDT?USD$|^Z|EURUSD|GBPUSD", &k) {
                        continue;
                    }
                    let price = plus(&v["c"][0]);
                    let open = plus(&v["o"]);
                    let name = rx("USD$").replace(&k, "").to_string();
                    let name = if name.len() == 4 && name.starts_with('X') { name[1..].to_string() } else { name };
                    rows.push(ScreenerRow {
                        symbol: format!("KRAKEN:{k}"),
                        ticker: k.clone(),
                        name,
                        price,
                        change_pct: (price - open) / open * 100.0,
                        volume: plus(&v["v"][1]) * plus(&v["p"][1]),
                        sector: "Crypto".into(),
                        kind: RowKind::CryptoNoRange,
                        ..Default::default()
                    });
                }
                Ok(rows)
            }
        }
    })
    .await
}

// ------------------------------------------------------------------------------------------------ calendar, probes
/// Forex Factory's weekly export, the events as it sends them ({title, country, date, impact, forecast, previous}).
pub async fn economic_calendar() -> DResult<Vec<Value>> {
    if offline() {
        return Ok(vec![]);
    }
    cached("calendar", 30 * 60000, async {
        // Same URL as the news calendar: the disk cache answers both within 30 minutes.
        let j = get_json("https://nfs.faireconomy.media/ff_calendar_thisweek.json", &[], GetOpts { ttl_sec: 30 * 60, stale_on_error: false }).await?;
        mark("calendar", true, None);
        Ok(j.as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|o| {
                let mut x = Map::new();
                for k in ["title", "country", "date", "impact", "forecast", "previous"] {
                    if let Some(v) = o.get(k) {
                        x.insert(k.into(), v.clone());
                    }
                }
                Value::Object(x)
            })
            .collect::<Vec<Value>>())
    })
    .await
}

/// Asks every source now: { name: { ok, ms, error } }
pub async fn probe_all() -> Value {
    let mut checks: Vec<(String, BoxFuture<'static, DResult<Value>>)> = vec![
        ("Binance (crypto)".into(), async { binance_get("/api/v3/ping", GetOpts::default(), Hosts::All).await }.boxed()),
        ("Coinbase (crypto fallback)".into(), async { get_json("https://api.exchange.coinbase.com/products/BTC-USD/ticker", &[], GetOpts::default()).await }.boxed()),
        ("Kraken (crypto + forex)".into(), async { get_json("https://api.kraken.com/0/public/Time", &[], GetOpts::default()).await }.boxed()),
        ("Nasdaq (US stocks)".into(), async { get_json("https://api.nasdaq.com/api/quote/AAPL/info?assetclass=stocks", &NQ_HEADERS, GetOpts::default()).await }.boxed()),
        ("Yahoo (global, intraday stocks)".into(), async { get_json("https://query1.finance.yahoo.com/v8/finance/chart/SPY?interval=1d&range=5d", &[], GetOpts::default()).await }.boxed()),
        (
            "Economic calendar".into(),
            async { get_json("https://nfs.faireconomy.media/ff_calendar_thisweek.json", &[], GetOpts { ttl_sec: 30 * 60, stale_on_error: false }).await }.boxed(),
        ),
    ];
    checks.extend(feeds::probes());
    let names: Vec<String> = checks.iter().map(|c| c.0.clone()).collect();
    let res = join_all(checks.into_iter().map(|(_, f)| async move {
        let t = std::time::Instant::now();
        let r = f.await;
        (r, t.elapsed().as_millis() as i64)
    }))
    .await;
    let mut o = Map::new();
    for (name, (r, ms)) in names.into_iter().zip(res) {
        o.insert(name, match r {
            Ok(_) => json!({ "ok": true, "ms": ms }),
            Err(e) => json!({ "ok": false, "error": e.message }),
        });
    }
    Value::Object(o)
}

/// Clears every module state (caches, hosts down, Yahoo backoff, health…) — tests.
pub fn reset() {
    clear_cache();
    super::fetch::clear_hosts_down();
    health_map().lock().clear();
    *binance().lock() = BinanceState::default();
    *last_binance_symbols().lock() = None;
    *us_tickers().lock() = None;
    nq_class().lock().clear();
    YAHOO_DOWN_UNTIL.store(0, std::sync::atomic::Ordering::Relaxed);
}
#[allow(dead_code)]
fn _unused(_: Arc<()>) {}

#[cfg(test)]
mod offline_tests {
    use super::*;
    #[test]
    fn fixtures_answer_with_no_network() {
        set_offline(Some(default_fixtures()));
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let (d, w, q, crypto, us, cal) = rt.block_on(async {
            (
                get_candles("BINANCE:BTCUSDT", "1D", 50).await,
                get_candles("BINANCE:BTCUSDT", "1W", 10).await,
                get_quotes(&["BINANCE:BTCUSDT".to_string()]).await,
                crypto_screener().await,
                nasdaq_screener("stocks").await,
                economic_calendar().await,
            )
        });
        set_offline(None);
        let d = d.unwrap();
        assert_eq!(d.provider, "fixture");
        assert_eq!(d.candles.len(), 50);
        let w = w.unwrap();
        assert!(!w.candles.is_empty() && w.candles.len() <= 10);
        assert!(w.candles[1].time - w.candles[0].time >= 7 * 86400 - 1);
        assert!(q["BINANCE:BTCUSDT"].price > 0.0);
        let c = crypto.unwrap();
        assert_eq!(c[0].to_json()["ticker"], "BTCUSDT");
        assert!(!us.unwrap().is_empty());
        assert!(cal.unwrap().is_empty());
    }
}
