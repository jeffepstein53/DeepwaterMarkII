//! Live quotes for the whole app (Yahoo Finance spark endpoint, 20 symbols per request), polled every 20 s for the
//! symbols of active owners only. The interface subscribes per owner (a page or a widget) and marks it active while
//! it is on screen (`ui/core/quotes.ts` does this from the page's visibility); every landing batch is pushed as the
//! event `quotes` = `{ quotes: [Quote…] }`.
use crate::instruments::{app_symbol, yahoo_of};
use dw_core::net;
use parking_lot::Mutex;
use serde::Serialize;
use std::collections::{BTreeSet, HashMap};
use std::sync::OnceLock;

pub const INTERVAL_MS: u64 = 20_000;

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Quote {
    pub symbol: String,
    pub price: Option<f64>,
    pub prev_close: Option<f64>,
    pub change: Option<f64>,
    pub change_pct: Option<f64>,
    pub day_high: Option<f64>,
    pub day_low: Option<f64>,
    pub volume: Option<f64>,
    pub high52: Option<f64>,
    pub low52: Option<f64>,
    /// Last trade time, UTC seconds.
    pub time: i64,
    pub currency: String,
    pub exchange_tz: String,
    /// From a cached answer served because the poll failed (offline): not a live quote.
    pub stale: bool,
}

#[derive(Default)]
struct Sub {
    symbols: BTreeSet<String>,
    active: bool,
    urgent: bool,
}

#[derive(Default)]
struct Hub {
    subs: HashMap<String, Sub>,
    quotes: HashMap<String, Quote>,
    /// When a live (not stale) answer last landed, ms since epoch.
    fetched: HashMap<String, i64>,
}

fn hub() -> &'static Mutex<Hub> {
    static H: OnceLock<Mutex<Hub>> = OnceLock::new();
    H.get_or_init(Default::default)
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// The poll loop (started by the registry's on_start).
pub(crate) fn start() {
    tokio::spawn(async {
        let mut tick = tokio::time::interval(std::time::Duration::from_millis(INTERVAL_MS));
        // a poll that took longer than the interval (a busy Yahoo queue) is followed by the next one a full interval
        // later, not by catch-up polls back to back
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        tick.tick().await;
        loop {
            tick.tick().await;
            poll().await;
        }
    });
}

async fn poll() {
    let want: Vec<String> = {
        let h = hub().lock();
        let mut s = BTreeSet::new();
        for sub in h.subs.values().filter(|s| s.active) {
            s.extend(sub.symbols.iter().cloned());
        }
        s.into_iter().map(|a| yahoo_of(&a)).collect()
    };
    // the symbols of pages on screen: ahead of the host's ordinary queue (a Technical Heatmap scan queues ~150 Yahoo
    // charts; behind them the quotes would be a minute late). About 7 requests every 20 s.
    if !want.is_empty() {
        request(want, true, true).await;
    }
}

/// Subscribes `owner` to symbols (app symbols or Yahoo tickers), in place of the ones it had; returns the quotes already known.
pub async fn subscribe(owner: &str, symbols: &[String], active: bool, urgent: bool) -> Vec<Quote> {
    let (fresh, known) = {
        let mut h = hub().lock();
        let mut fresh = vec![];
        let mut known = vec![];
        let mut add = vec![];
        for x in symbols {
            add.push(app_symbol(x));
        }
        for a in &add {
            match h.quotes.get(a) {
                Some(q) => known.push(q.clone()),
                None => fresh.push(yahoo_of(a)),
            }
        }
        let s = h.subs.entry(owner.to_string()).or_default();
        // the owner's symbols are these now: one it showed before and no longer does (a watchlist edited, a widget moved
        // to another instrument) stops being polled
        s.symbols = add.into_iter().collect();
        s.active = active;
        s.urgent = urgent;
        (fresh, known)
    };
    if active && !fresh.is_empty() {
        // an urgent owner's first quotes go ahead of the Yahoo queue (the Overview's tape)
        tokio::spawn(async move { request(fresh, false, urgent).await });
    }
    known
}

pub async fn set_active(owner: &str, active: bool) {
    let (fresh, stale, urgent) = {
        let mut h = hub().lock();
        let now = now_ms();
        let Hub { subs, quotes, fetched } = &mut *h;
        let Some(s) = subs.get_mut(owner) else { return };
        if s.active == active {
            return;
        }
        s.active = active;
        if !active {
            return;
        }
        // a page coming back: refresh what is older than one interval; never quoted yet: a first load
        let mut fresh = vec![];
        let mut stale = vec![];
        for a in &s.symbols {
            if !quotes.contains_key(a) {
                fresh.push(yahoo_of(a));
            } else if now - fetched.get(a).copied().unwrap_or(0) > INTERVAL_MS as i64 {
                stale.push(yahoo_of(a));
            }
        }
        (fresh, stale, s.urgent)
    };
    // never quoted yet: a first load (an urgent owner's goes ahead of the queue: the tape subscribes inactive and
    // activates on show), not a refresh
    if !fresh.is_empty() {
        tokio::spawn(async move { request(fresh, false, urgent).await });
    }
    // a page coming back on screen: its refresh goes ahead like the poll's
    if !stale.is_empty() {
        tokio::spawn(async move { request(stale, true, true).await });
    }
}

pub fn unsubscribe(owner: &str) {
    hub().lock().subs.remove(owner);
}

pub fn quote(symbol: &str) -> Option<Quote> {
    hub().lock().quotes.get(&app_symbol(symbol)).cloned()
}

/// Age (ms) of the symbol's last live answer; None when none has landed.
pub fn age_ms(symbol: &str) -> Option<i64> {
    hub().lock().fetched.get(&app_symbol(symbol)).map(|t| now_ms() - t)
}

/// Asks again every symbol whose last live answer is older than max_age_ms (or has none), and waits for the answers.
/// For tools (agents) that must not answer with a quote nothing refreshed: ahead of the Yahoo queue, someone waits for
/// it (the Qt app's refreshStale default). Returns how many were asked.
pub async fn refresh_stale(symbols: &[String], max_age_ms: i64) -> usize {
    refresh_stale_with(symbols, max_age_ms, true).await
}

/// [`refresh_stale`] with `priority` false for work nobody waits for (the background keeping quotes warm must not
/// queue ahead of a page).
pub async fn refresh_stale_with(symbols: &[String], max_age_ms: i64, priority: bool) -> usize {
    let stale: Vec<String> = symbols
        .iter()
        .filter(|s| age_ms(s).map(|a| a > max_age_ms).unwrap_or(true))
        .map(|s| yahoo_of(s))
        .collect();
    let n = stale.len();
    if n > 0 {
        request(stale, true, priority).await;
    }
    n
}

/// Quotes for symbols, fetching (and waiting for) the ones never quoted.
pub async fn quotes_now(symbols: &[String]) -> Vec<Quote> {
    let missing: Vec<String> = symbols.iter().filter(|s| quote(s).is_none()).map(|s| yahoo_of(s)).collect();
    if !missing.is_empty() {
        request(missing, false, false).await;
    }
    symbols.iter().filter_map(|s| quote(s)).collect()
}

/// `priority`: ahead of the host's ordinary queued requests (dw_core::net::Request::priority).
async fn request(symbols: Vec<String>, force: bool, priority: bool) {
    // sorted and deduplicated: the chunk URLs are the HTTP cache keys
    let mut y = symbols;
    y.sort();
    y.dedup();
    let chunks: Vec<Vec<String>> = y.chunks(20).map(|c| c.to_vec()).collect();
    let batch = force && chunks.len() > 1;
    let mut all_changed: Vec<Quote> = vec![];
    let futs = chunks.into_iter().map(|chunk| async move {
        let mut u = url::Url::parse("https://query1.finance.yahoo.com/v7/finance/spark").unwrap();
        u.query_pairs_mut().append_pair("symbols", &chunk.join(",")).append_pair("range", "1d").append_pair("interval", "5m");
        let unquoted = !force || chunk.iter().any(|y| quote(y).is_none());
        let mut r = net::Request::get(u.to_string()).ttl(if force { 0 } else { 15 }).stale_on_error(unquoted).priority(priority);
        if force && !unquoted {
            r = r.no_store();
        }
        let rep = net::fetch(r).await;
        let changed = if rep.ok() { absorb(&rep) } else { vec![] };
        if !batch && !changed.is_empty() {
            dw_core::events::emit("quotes", serde_json::json!({ "quotes": changed }));
        }
        changed
    });
    // all chunks queue at once (net's per-host queue still sends them one by one, paced): awaited in turn, each would
    // join the queue only once the previous had answered, behind everything queued meanwhile
    for c in futures::future::join_all(futs).await {
        all_changed.extend(c);
    }
    if batch && !all_changed.is_empty() {
        dw_core::events::emit("quotes", serde_json::json!({ "quotes": all_changed }));
    }
}

fn absorb(rep: &net::Reply) -> Vec<Quote> {
    let stale = rep.stale;
    let Ok(v) = rep.json::<serde_json::Value>() else { return vec![] };
    let mut changed = vec![];
    let Some(res) = v.pointer("/spark/result").and_then(|r| r.as_array()) else { return vec![] };
    let mut h = hub().lock();
    for o in res {
        let Some(r0) = o.pointer("/response/0") else { continue };
        let m = &r0["meta"];
        let num = |k: &str| m.get(k).and_then(|x| x.as_f64()).filter(|x| x.is_finite());
        let mut q = Quote { symbol: app_symbol(o["symbol"].as_str().unwrap_or("")), stale, ..Default::default() };
        if stale && h.quotes.contains_key(&q.symbol) {
            continue;
        }
        q.price = num("regularMarketPrice");
        q.prev_close = num("chartPreviousClose").or_else(|| num("previousClose"));
        q.change_pct = num("regularMarketChangePercent");
        // Yahoo's percentage and previous close do not always start from the same point (crypto: 24 h vs 00:00 UTC):
        // the previous close is then the one the percentage uses
        if let (Some(p), Some(pc), Some(cp)) = (q.price, q.prev_close, q.change_pct) {
            if pc != 0.0 && cp > -100.0 && ((p / pc - 1.0) * 100.0 - cp).abs() > 0.005 {
                q.prev_close = Some(p / (1.0 + cp / 100.0));
            }
        }
        if let (Some(p), Some(pc)) = (q.price, q.prev_close) {
            if pc != 0.0 {
                q.change = Some(p - pc);
                if q.change_pct.is_none() {
                    q.change_pct = Some((p - pc) / pc * 100.0);
                }
            }
        }
        if let (Some(cp), None, Some(p)) = (q.change_pct, q.change, q.price) {
            q.change = Some(p - p / (1.0 + cp / 100.0));
        }
        q.day_high = num("regularMarketDayHigh");
        q.day_low = num("regularMarketDayLow");
        q.volume = num("regularMarketVolume");
        q.high52 = num("fiftyTwoWeekHigh");
        q.low52 = num("fiftyTwoWeekLow");
        q.time = m.get("regularMarketTime").and_then(|x| x.as_f64()).unwrap_or(0.0) as i64;
        q.currency = m.get("currency").and_then(|x| x.as_str()).unwrap_or("").into();
        q.exchange_tz = m.get("exchangeTimezoneName").and_then(|x| x.as_str()).unwrap_or("").into();
        // the answer's 5-minute closes are not kept: nothing draws them, and they were ~95% of every quote pushed
        if q.price.is_none() {
            continue;
        }
        if !stale {
            h.fetched.insert(q.symbol.clone(), now_ms());
        }
        h.quotes.insert(q.symbol.clone(), q.clone());
        changed.push(q);
    }
    changed
}

/// Daily closes of a period for many symbols at once (Yahoo spark, 20 per request, cached 30 min): Markets Watch's
/// 1W / 1M changes (the Qt app's WatchHistory).
#[derive(Clone, Debug, Serialize)]
pub struct DailyCloses {
    pub symbol: String,
    pub dates: Vec<String>,
    pub closes: Vec<f64>,
}

pub async fn daily_closes(symbols: &[String], range: &str) -> Vec<DailyCloses> {
    let mut y: Vec<String> = symbols.iter().map(|s| yahoo_of(s)).collect();
    y.sort();
    y.dedup();
    let mut out = vec![];
    // the chunks queue together (see request), read in their order
    let reps = futures::future::join_all(y.chunks(20).map(|chunk| {
        let mut u = url::Url::parse("https://query1.finance.yahoo.com/v7/finance/spark").unwrap();
        u.query_pairs_mut().append_pair("symbols", &chunk.join(",")).append_pair("range", range).append_pair("interval", "1d");
        net::fetch(net::Request::get(u.to_string()).ttl(1800))
    }))
    .await;
    for rep in reps {
        if !rep.ok() {
            continue;
        }
        let Ok(v) = rep.json::<serde_json::Value>() else { continue };
        for o in v.pointer("/spark/result").and_then(|r| r.as_array()).map(|a| a.as_slice()).unwrap_or(&[]) {
            let Some(r0) = o.pointer("/response/0") else { continue };
            let off = r0.pointer("/meta/gmtoffset").and_then(|x| x.as_i64()).unwrap_or(0);
            let ts: &[serde_json::Value] = r0["timestamp"].as_array().map(|a| a.as_slice()).unwrap_or(&[]);
            let cl: &[serde_json::Value] = r0.pointer("/indicators/quote/0/close").and_then(|c| c.as_array()).map(|a| a.as_slice()).unwrap_or(&[]);
            let mut d = DailyCloses { symbol: app_symbol(o["symbol"].as_str().unwrap_or("")), dates: vec![], closes: vec![] };
            for (t, c) in ts.iter().zip(cl.iter()) {
                let (Some(t), Some(c)) = (t.as_i64(), c.as_f64()) else { continue };
                if let Some(day) = chrono::DateTime::from_timestamp(t + off, 0) {
                    d.dates.push(day.format("%Y-%m-%d").to_string());
                    d.closes.push(c);
                }
            }
            out.push(d);
        }
    }
    out
}

#[cfg(test)]
mod subscribe_tests {
    use super::*;

    // An owner subscribing again with fewer symbols stops polling the ones it dropped.
    #[tokio::test]
    async fn a_new_subscription_replaces_the_owners_symbols() {
        let owner = "test#replace";
        subscribe(owner, &["EURUSD".to_string(), "GBPUSD".to_string()], false, false).await;
        subscribe(owner, &["EURUSD".to_string()], false, false).await;
        let h = hub().lock();
        let got: Vec<&String> = h.subs[owner].symbols.iter().collect();
        assert_eq!(got, vec![&app_symbol("EURUSD")]);
    }
}
