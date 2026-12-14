//! Technical reads of one instrument from its daily candles, computed by Deepwater (Technical Heatmap page). Port of
//! the Qt app's src/analytics/Technical and Scanner.
//!
//! RULES (the page footnote repeats them; keep both in sync):
//!  TREND      gap = (EMA20 − EMA50) / EMA50 × 100 on daily closes. gap ≥ +0.10 % BULLISH, ≤ −0.10 % BEARISH, otherwise
//!             NEUTRAL. Intensity = tanh(|gap| / (2 × ATR14%)).
//!  MOMENTUM   RSI(14) (Wilder). ≥ 70 OVERBOUGHT, ≤ 30 OVERSOLD, otherwise NEUTRAL. ROC(10) as context.
//!  VOLATILITY percentile of today's ATR14% among its last 252 daily values: ≥ 80th HIGH, ≤ 20th LOW, otherwise NORMAL.
//!             Detail = 20-day realised volatility of log returns, annualised (√365 crypto, √252 otherwise).
//!  VOLUME     ratio = volume of the last complete day / mean of the 20 days before it, for the instrument or its proxy
//!             (ETF volumes for FX legs and some commodities; two legs → mean of both ratios). ≥ 1.50 ABOVE AVG,
//!             < 0.75 BELOW AVG, otherwise AVERAGE; no usable volume → N/A.
//!  STRUCTURE  5-bar fractal swings: last two swing highs and lows both higher → BULLISH, both lower → BEARISH, else RANGING.
//!  LIQUIDITY  liquidity_read() on daily bars.
//!  RADAR      0..100, 50 neutral: trend 50 ± 50 × intensity; momentum = RSI; volatility = ATR percentile; volume = 50 ×
//!             ratio (capped, N/A = 50); structure 85 / 15 / 50; liquidity = 100 × exp(−|distance| / (2 × ATR14%)).
use crate::indicators::*;
use crate::liquidity::{liquidity_read, LiqRead, LiquidityRead};
use dw_core::i18n::tr;
use dw_market::instruments::{find, instruments, Category, Instrument};
use parking_lot::Mutex;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Lean {
    Neutral,
    Bull,
    Bear,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Momentum {
    Neutral,
    Overbought,
    Oversold,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Level3 {
    Normal,
    Low,
    High,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum VolumeRead {
    NA,
    Below,
    Average,
    Above,
}

pub struct VolumeInput {
    pub ticker: String,
    pub bars: Vec<Bar>,
}

fn opt(x: f64) -> Option<f64> {
    x.is_finite().then_some(x)
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TechRead {
    pub ok: bool,
    pub error: String,
    pub last: Option<f64>,
    pub last_time: i64,
    pub ema20: Option<f64>,
    pub ema50: Option<f64>,
    pub trend_pct: Option<f64>,
    pub trend_intensity: f64,
    pub trend: Lean,
    pub rsi: Option<f64>,
    pub roc10: Option<f64>,
    pub momentum: Momentum,
    pub atr_pct: Option<f64>,
    pub atr_pctile: Option<f64>,
    pub vol_ann: Option<f64>,
    pub vol: Level3,
    pub vol_ratio: Option<f64>,
    pub vol_ticker: String,
    pub volume: VolumeRead,
    pub structure: Lean,
    pub liq: Option<LiquidityRead>,
    /// trend, liquidity, structure, volume, volatility, momentum (clockwise from the top)
    pub radar: [f64; 6],
}
impl Default for TechRead {
    fn default() -> Self {
        TechRead {
            ok: false,
            error: String::new(),
            last: None,
            last_time: 0,
            ema20: None,
            ema50: None,
            trend_pct: None,
            trend_intensity: 0.0,
            trend: Lean::Neutral,
            rsi: None,
            roc10: None,
            momentum: Momentum::Neutral,
            atr_pct: None,
            atr_pctile: None,
            vol_ann: None,
            vol: Level3::Normal,
            vol_ratio: None,
            vol_ticker: String::new(),
            volume: VolumeRead::NA,
            structure: Lean::Neutral,
            liq: None,
            radar: [50.0; 6],
        }
    }
}

/// Volume ratio of one series: None when fewer than 15 usable days. `today`: UTC day number (a bar of that day is
/// incomplete).
pub fn volume_ratio(b: &[Bar], today: i64) -> Option<f64> {
    let mut k = b.len() as i64 - 1;
    while k >= 0 && (b[k as usize].t.div_euclid(86400) >= today || !(b[k as usize].v > 0.0)) {
        k -= 1;
    }
    if k < 15 {
        return None;
    }
    let k = k as usize;
    let (mut s, mut n) = (0.0, 0);
    for x in &b[k.saturating_sub(20)..k] {
        if x.v > 0.0 {
            s += x.v;
            n += 1;
        }
    }
    if n < 15 || s <= 0.0 {
        return None;
    }
    Some(b[k].v / (s / n as f64))
}

pub fn technical_read(d: &[Bar], volume: &[VolumeInput], crypto: bool, today: i64) -> TechRead {
    let mut r = TechRead::default();
    if d.len() < 60 {
        r.error = tr("technical", "not enough history");
        return r;
    }
    let c = closes(d);
    r.last = Some(d.last().unwrap().c);
    r.last_time = d.last().unwrap().t;
    let (e20, e50) = (last(&ema(&c, 20)), last(&ema(&c, 50)));
    r.ema20 = opt(e20);
    r.ema50 = opt(e50);
    let a = atr(d, 14);
    let atrp: Vec<f64> = (0..d.len()).map(|i| if a[i].is_finite() && c[i] > 0.0 { a[i] / c[i] * 100.0 } else { f64::NAN }).collect();
    let atr_pct = last(&atrp);
    r.atr_pct = opt(atr_pct);
    if e20.is_finite() && e50.is_finite() && e50 != 0.0 {
        let tp = (e20 - e50) / e50 * 100.0;
        r.trend_pct = Some(tp);
        r.trend = if tp >= 0.10 { Lean::Bull } else if tp <= -0.10 { Lean::Bear } else { Lean::Neutral };
        r.trend_intensity = if atr_pct.is_finite() && atr_pct > 0.0 { (tp.abs() / (2.0 * atr_pct)).tanh() } else { 0.0 };
    }
    let rs = last(&rsi(&c, 14));
    r.rsi = opt(rs);
    r.roc10 = opt(last(&roc(&c, 10)));
    if rs.is_finite() {
        r.momentum = if rs >= 70.0 { Momentum::Overbought } else if rs <= 30.0 { Momentum::Oversold } else { Momentum::Neutral };
    }
    let n = d.len() as i64;
    let pr = percentile_rank(&atrp, n - 252, n, atr_pct);
    r.atr_pctile = opt(pr);
    if pr.is_finite() {
        r.vol = if pr >= 80.0 { Level3::High } else if pr <= 20.0 { Level3::Low } else { Level3::Normal };
    }
    r.vol_ann = opt(last(&realized_vol(&c, 20, if crypto { 365.0 } else { 252.0 })));
    let mut tick = vec![];
    let (mut sum, mut cnt) = (0.0, 0);
    for v in volume {
        if let Some(x) = volume_ratio(&v.bars, today) {
            sum += x;
            cnt += 1;
            tick.push(v.ticker.clone());
        }
    }
    if cnt > 0 && cnt == volume.len() {
        let vr = sum / cnt as f64;
        r.vol_ratio = Some(vr);
        r.vol_ticker = tick.join("+");
        r.volume = if vr >= 1.5 { VolumeRead::Above } else if vr < 0.75 { VolumeRead::Below } else { VolumeRead::Average };
    }
    let sw = swings(d, 2);
    let hs: Vec<f64> = sw.iter().filter(|s| s.high).map(|s| s.price).collect();
    let ls: Vec<f64> = sw.iter().filter(|s| !s.high).map(|s| s.price).collect();
    if hs.len() >= 2 && ls.len() >= 2 {
        let (h1, h0, l1, l0) = (hs[hs.len() - 1], hs[hs.len() - 2], ls[ls.len() - 1], ls[ls.len() - 2]);
        r.structure = if h1 > h0 && l1 > l0 { Lean::Bull } else if h1 < h0 && l1 < l0 { Lean::Bear } else { Lean::Neutral };
    }
    let liq = liquidity_read(d, 3);
    let sgn = match r.trend {
        Lean::Bull => 1.0,
        Lean::Bear => -1.0,
        Lean::Neutral => {
            if r.trend_pct.map(|t| t < 0.0).unwrap_or(false) {
                -1.0
            } else {
                1.0
            }
        }
    };
    r.radar[0] = 50.0 + 50.0 * sgn * r.trend_intensity;
    r.radar[1] = if liq.state == LiqRead::None { 0.0 } else { liq.closeness };
    r.radar[2] = match r.structure {
        Lean::Bull => 85.0,
        Lean::Bear => 15.0,
        Lean::Neutral => 50.0,
    };
    r.radar[3] = r.vol_ratio.map(|v| (50.0 * v).clamp(0.0, 100.0)).unwrap_or(50.0);
    r.radar[4] = r.atr_pctile.unwrap_or(50.0);
    r.radar[5] = r.rsi.unwrap_or(50.0);
    for x in r.radar.iter_mut() {
        *x = x.clamp(0.0, 100.0);
    }
    r.liq = Some(liq);
    r.ok = true;
    r
}

fn leg_etf(c: &str) -> Option<&'static str> {
    Some(match c {
        "EUR" => "FXE",
        "GBP" => "FXB",
        "JPY" => "FXY",
        "CHF" => "FXF",
        "CAD" => "FXC",
        "AUD" => "FXA",
        "USD" => "UUP",
        _ => return None,
    })
}
/// No proxy shares its ticker with an app symbol (the Teucrium CORN ETF is therefore not used).
const SYMBOL_PROXY: [(&str, &str); 17] = [
    ("DXY", "UUP"), ("SPX", "SPY"), ("NDX", "QQQ"), ("DOW", "DIA"), ("RUT", "IWM"), ("XAUUSD", "GLD"), ("XAGUSD", "SLV"), ("XPTUSD", "PPLT"),
    ("XPDUSD", "PALL"), ("COPPER", "CPER"), ("WTI", "USO"), ("BRENT", "BNO"), ("NATGAS", "UNG"), ("GASOLINE", "UGA"), ("WHEAT", "WEAT"),
    ("SOYBEAN", "SOYB"), ("SUGAR", "CANE"),
];

/// Which Yahoo tickers give the volume read: empty → the instrument's own volume; ["-"] → none (N/A).
pub fn volume_sources(sym: &str) -> Vec<String> {
    let Some(ins) = find(sym) else { return vec!["-".into()] };
    if ins.category == Category::Forex {
        let (b, q) = (ins.base, ins.quote);
        let hb = leg_etf(b).filter(|_| b != "USD");
        let hq = leg_etf(q).filter(|_| q != "USD");
        return match (hb, hq) {
            (Some(x), Some(y)) => vec![x.into(), y.into()],
            (Some(x), None) => vec![x.into()],
            (None, Some(y)) => vec![y.into()],
            _ => vec!["UUP".into()],
        };
    }
    if let Some((_, p)) = SYMBOL_PROXY.iter().find(|(s, _)| *s == ins.symbol) {
        return vec![p.to_string()];
    }
    if ins.category == Category::Bond || ins.symbol == "VIX" {
        return vec!["-".into()];
    }
    vec![]
}

pub fn proxy_tickers() -> Vec<String> {
    let mut out: Vec<String> = ["EUR", "GBP", "JPY", "CHF", "CAD", "AUD", "USD"].iter().filter_map(|c| leg_etf(c)).map(String::from).collect();
    for (_, p) in SYMBOL_PROXY {
        if !out.iter().any(|x| x == p) {
            out.push(p.into());
        }
    }
    out.sort();
    out.dedup();
    out
}

// --------------------------------------------------------------------------------------------- scanner
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub ins: Instrument,
    pub read: Option<TechRead>,
    /// Read computed at least once.
    pub loaded: bool,
    pub failed: bool,
    pub error: String,
}

#[derive(Default)]
struct Scan {
    items: Vec<Item>,
    daily: HashMap<String, Vec<Bar>>,
    proxy: HashMap<String, Vec<Bar>>,
    pending: usize,
    requested: usize,
    generation: u64,
    /// per item, the number of reads started (the Qt Scanner's m_computeSeq): only the latest one is applied
    seq: Vec<u64>,
}
fn scan() -> &'static Mutex<Scan> {
    static S: OnceLock<Mutex<Scan>> = OnceLock::new();
    S.get_or_init(|| {
        Mutex::new(Scan {
            items: instruments().iter().map(|i| Item { ins: i.clone(), read: None, loaded: false, failed: false, error: String::new() }).collect(),
            ..Default::default()
        })
    })
}

/// The read of item `i` from the bars loaded so far, with its sequence number: a read started later (with more volume
/// proxies) supersedes it, whichever finishes first.
fn compute_item(i: usize) -> Option<(usize, Item, u64)> {
    let (bars, vol, crypto, mut item, seq) = {
        let mut s = scan().lock();
        let item = s.items[i].clone();
        let bars = s.daily.get(item.ins.symbol)?.clone();
        let src = volume_sources(item.ins.symbol);
        let vol: Vec<VolumeInput> = if src.is_empty() {
            vec![VolumeInput { ticker: item.ins.yahoo.into(), bars: bars.clone() }]
        } else if src[0] != "-" {
            src.iter().map(|t| VolumeInput { ticker: t.clone(), bars: s.proxy.get(t).cloned().unwrap_or_default() }).collect()
        } else {
            vec![]
        };
        if s.seq.len() <= i {
            let n = s.items.len().max(i + 1);
            s.seq.resize(n, 0);
        }
        s.seq[i] += 1;
        (bars, vol, item.ins.category == Category::Crypto, item, s.seq[i])
    };
    let today = chrono::Utc::now().timestamp().div_euclid(86400);
    let r = technical_read(&bars, &vol, crypto, today);
    item.loaded = r.ok;
    item.failed = !r.ok;
    item.error = r.error.clone();
    item.read = Some(r);
    Some((i, item, seq))
}

fn emit_item(i: usize, item: &Item) {
    dw_core::events::emit("technical", serde_json::json!({ "index": i, "item": item }));
}
fn emit_progress() {
    let s = scan().lock();
    dw_core::events::emit("technical", serde_json::json!({ "done": s.requested - s.pending, "total": s.requested, "running": s.pending > 0 }));
}

/// (Re)loads the daily candles of every catalogue instrument (plus the ETF volume proxies), paced and cached, and computes
/// their reads off the runtime. Events `technical` = {index, item} per read and {done, total, running} for progress.
pub fn start() {
    let gen = {
        let mut s = scan().lock();
        if s.pending > 0 {
            return;
        }
        s.generation += 1;
        s.generation
    };
    // request order: each instrument's proxies just before it, so rows appear from the first seconds
    let mut order: Vec<(bool, String, usize)> = vec![];
    let mut seen = HashSet::new();
    for (i, ins) in instruments().iter().enumerate() {
        for t in volume_sources(ins.symbol) {
            if t != "-" && seen.insert(t.clone()) {
                order.push((true, t, 0));
            }
        }
        order.push((false, ins.symbol.to_string(), i));
    }
    {
        let mut s = scan().lock();
        s.pending = order.len();
        s.requested = order.len();
    }
    emit_progress();
    tokio::spawn(async move {
        let futs = order.into_iter().map(|(proxy, key, idx)| async move {
            let ser = dw_market::candles::candles(&key, "1d", "2y", None).await;
            if scan().lock().generation != gen {
                return;
            }
            let recompute: Vec<usize> = if proxy {
                let mut s = scan().lock();
                s.proxy.insert(key.clone(), if ser.ok() { ser.bars.clone() } else { vec![] });
                // instruments already computed without this proxy
                (0..s.items.len()).filter(|&i| s.daily.contains_key(s.items[i].ins.symbol) && volume_sources(s.items[i].ins.symbol).contains(&key)).collect()
            } else if !ser.ok() {
                let mut s = scan().lock();
                if !s.items[idx].loaded {
                    s.items[idx].failed = true;
                    s.items[idx].error = ser.error.clone();
                    let it = s.items[idx].clone();
                    drop(s);
                    emit_item(idx, &it);
                }
                vec![]
            } else {
                scan().lock().daily.insert(key.clone(), ser.bars.clone());
                vec![idx]
            };
            for i in recompute {
                if let Ok(Some((i, item, seq))) = tokio::task::spawn_blocking(move || compute_item(i)).await {
                    let mut s = scan().lock();
                    if s.generation != gen {
                        return;
                    }
                    if s.seq.get(i) != Some(&seq) {
                        continue; // a newer read (with more proxies) was started: it alone is applied
                    }
                    s.items[i] = item.clone();
                    drop(s);
                    emit_item(i, &item);
                }
            }
            scan().lock().pending -= 1;
            emit_progress();
        });
        futures::future::join_all(futs).await;
        if scan().lock().generation == gen {
            dw_core::snapshot::save(SNAPSHOT, &state());
        }
    });
}

/// A scan run to its end (the background daemon: the snapshot below written when it returns).
pub async fn run() {
    start();
    while scan().lock().pending > 0 {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
}

const SNAPSHOT: &str = "technical-scan";

/// The reads of the last full scan kept on disk (the last run's, or the background daemon's), by symbol.
fn kept() -> &'static HashMap<String, serde_json::Value> {
    static K: OnceLock<HashMap<String, serde_json::Value>> = OnceLock::new();
    K.get_or_init(|| {
        let Some((_, v)) = dw_core::snapshot::load(SNAPSHOT) else { return HashMap::new() };
        v["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|it| it["loaded"].as_bool() == Some(true))
            .filter_map(|it| Some((it["ins"]["symbol"].as_str()?.to_string(), it.clone())))
            .collect()
    })
}

/// The scan for a page: each instrument's read of this run, or, until it is computed, the one the last scan kept (the
/// page shows every row at once; the rows are replaced one by one as the scan goes: events `technical`).
pub fn state_shown() -> serde_json::Value {
    let mut v = serde_json::to_value(state()).unwrap_or_default();
    let kept = kept();
    if kept.is_empty() {
        return v;
    }
    if let Some(items) = v.get_mut("items").and_then(|x| x.as_array_mut()) {
        for it in items.iter_mut() {
            if it["loaded"].as_bool() == Some(true) {
                continue;
            }
            if let Some(k) = it["ins"]["symbol"].as_str().and_then(|s| kept.get(s)) {
                *it = k.clone();
            }
        }
    }
    v
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanState {
    pub items: Vec<Item>,
    pub pending: usize,
    pub requested: usize,
    pub running: bool,
}
pub fn state() -> ScanState {
    let s = scan().lock();
    ScanState { items: s.items.clone(), pending: s.pending, requested: s.requested, running: s.pending > 0 }
}

/// One instrument's read now (its candles and proxies through the cache).
pub async fn read_one(symbol: &str) -> TechRead {
    let Some(ins) = find(symbol) else {
        return TechRead { error: format!("unknown symbol {symbol}"), ..Default::default() };
    };
    let d = dw_market::candles::candles(ins.symbol, "1d", "2y", None).await;
    if !d.ok() {
        return TechRead { error: d.error, ..Default::default() };
    }
    let src = volume_sources(ins.symbol);
    let mut vol = vec![];
    if src.is_empty() {
        vol.push(VolumeInput { ticker: ins.yahoo.into(), bars: d.bars.clone() });
    } else if src[0] != "-" {
        for t in src {
            let s = dw_market::candles::candles(&t, "1d", "2y", None).await;
            vol.push(VolumeInput { ticker: t, bars: if s.ok() { s.bars } else { vec![] } });
        }
    }
    let crypto = ins.category == Category::Crypto;
    let today = chrono::Utc::now().timestamp().div_euclid(86400);
    let bars = d.bars;
    tokio::task::spawn_blocking(move || technical_read(&bars, &vol, crypto, today)).await.unwrap_or_default()
}
