//! Port of lib/alerts.js through src/charts/data/Alerts.{h,cpp}. Alerts run in the app's data layer, so they keep
//! firing while the Charts tab is hidden (as long as Deepwater is running). An alert is a condition in the strategy
//! tester's format:
//! ```text
//! { symbol: 'BINANCE:BTCUSDT', tf: '1h', left: 'close', op: 'crossesAbove', right: 100000,
//!   indicators: {}, trigger: 'once' | 'oncePerBar' | 'oncePerBarClose', webhook: 'https://...', message: '...' }
//! ```
//! `watchlist: 'Main'` instead of a symbol checks every symbol on that list (read fresh from state.json each time).
//! Files: <data>/charts/alerts.json (the list) and alert-log.json (the last 500 fired events, newest first). The files
//! are the shared truth: every change re-reads the file when it changed since this instance last read or wrote it,
//! applies the change to that fresh list and writes it back, under a short lock file <data>/charts/alerts.lock.
//! Events: `charts.alertFired` (the fired event) and `charts.alertsChanged`.
use super::fetch::*;
use super::{providers, store};
use crate::core::backtest::{self as bt, js_num, js_string, js_truthy};
use crate::core::types::*;
use parking_lot::Mutex;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime};

pub fn sources() -> Vec<dw_core::Source> {
    use dw_core::{Access, Source};
    let page = || vec!["charts/charts".to_string()];
    let s = |id: &str, publisher: &str, hosts: &[&str], data: &str, terms: &str| Source {
        id: id.into(),
        publisher: publisher.into(),
        hosts: hosts.iter().map(|h| h.to_string()).collect(),
        access: Access::Account,
        pace_ms: 1000,
        data: data.into(),
        terms: terms.into(),
        pages: page(),
        ..Default::default()
    };
    vec![
        s("discord-webhook", "Discord (incoming webhooks)", &["discord.com", "discordapp.com"], "Nothing is read: fired alerts are posted to the webhook URL you gave an alert",
          "Your own webhook URL, created in your Discord server's settings; Discord limits a webhook to about 5 messages per 2 s, an alert sends one message when it fires"),
        s("slack-webhook", "Slack (incoming webhooks)", &["hooks.slack.com"], "Nothing is read: fired alerts are posted to the webhook URL you gave an alert",
          "Your own incoming-webhook URL from a Slack app you installed; Slack allows about one message per second per webhook, an alert sends one message when it fires"),
        s("telegram-bot", "Telegram (Bot API)", &["api.telegram.org"], "Nothing is read: fired alerts are posted to the bot URL you gave an alert (sendMessage)",
          "Your own bot token in the URL (BotFather); Telegram allows about 30 messages per second per bot and one per second per chat, an alert sends one message when it fires"),
        s("webhook", "Your own webhook URLs (alerts)", &[], "Nothing is read: fired alerts are posted as JSON to the webhook URL you gave an alert",
          "A URL you chose yourself; Deepwater posts one message per fired alert to it and reads nothing back"),
    ]
}

fn bad(m: impl Into<String>, status: u16) -> DataError {
    DataError::status(m, status)
}
fn truthy(v: Option<&Value>) -> bool {
    js_truthy(v)
}
fn or_else(v: Option<&Value>, def: Value) -> Value {
    if truthy(v) {
        v.cloned().unwrap()
    } else {
        def
    }
}
fn nullish(v: Option<&Value>) -> bool {
    matches!(v, None | Some(Value::Null))
}
fn uuid() -> String {
    use sha2::{Digest, Sha256};
    let seed = format!("{:?}{}{:?}", SystemTime::now(), std::process::id(), std::thread::current().id());
    let h = Sha256::digest(seed.as_bytes());
    let b = &h[..16];
    format!(
        "{}-{}-4{}-{}{}-{}",
        hex::encode(&b[0..4]),
        hex::encode(&b[4..6]),
        &hex::encode(&b[6..8])[1..],
        ["8", "9", "a", "b"][(b[8] & 3) as usize],
        &hex::encode(&b[8..10])[1..],
        hex::encode(&b[10..16])
    )
}
fn indicators_of(a: &Map<String, Value>) -> Params {
    a.get("indicators").and_then(|v| v.as_object().cloned()).unwrap_or_default()
}

/// A short synthetic series is enough to check that every operand and indicator in a rule exists.
fn probe() -> &'static Bars {
    static P: OnceLock<Bars> = OnceLock::new();
    P.get_or_init(|| {
        (0..300)
            .map(|t| {
                let c = 100.0 + 10.0 * (t as f64 / 7.0).sin();
                Bar { time: t * 60, open: c - 1.0, high: c + 2.0, low: c - 2.0, close: c, volume: (1000 + t) as f64 }
            })
            .collect()
    })
}

// ---------------------------------------------------------------------------------------------- the files
#[derive(Default, Clone)]
struct Disk {
    exists: bool,
    stamp: Option<(u64, SystemTime)>,
    bytes: Vec<u8>,
    known: bool,
    bad_copied: Vec<u8>,
}
#[derive(Default)]
struct State {
    alerts: Vec<Value>,
    log: Vec<Value>,
    alerts_disk: Disk,
    log_disk: Disk,
}
fn state() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(|| {
        let mut s = State::default();
        sync_file("alerts", &mut s.alerts, &mut s.alerts_disk, true);
        sync_file("alert-log", &mut s.log, &mut s.log_disk, true);
        Mutex::new(s)
    })
}
fn file_of(name: &str) -> PathBuf {
    store::data_dir().join(format!("{name}.json"))
}
fn stamp_of(p: &PathBuf) -> Option<(u64, SystemTime)> {
    let m = std::fs::metadata(p).ok()?;
    m.is_file().then_some(())?;
    Some((m.len(), m.modified().ok()?))
}
/// Re-reads <name>.json into `into` when it differs from `d`. true when `into` changed.
fn sync_file(name: &str, into: &mut Vec<Value>, d: &mut Disk, force: bool) -> bool {
    let file = file_of(name);
    let st = stamp_of(&file);
    if !force && d.known && st.is_some() == d.exists && st == d.stamp {
        return false;
    }
    let bytes = if st.is_some() {
        match std::fs::read(&file) {
            Ok(b) => b,
            Err(_) => return false, // can't read it now: keep what we have, try again next time
        }
    } else {
        vec![]
    };
    if d.known && st.is_some() == d.exists && bytes == d.bytes {
        d.stamp = st;
        return false;
    }
    let mut next = vec![];
    if st.is_some() {
        match serde_json::from_str::<Value>(&String::from_utf8_lossy(&bytes)) {
            Ok(Value::Array(a)) => next = a,
            Ok(_) => {}
            Err(_) => {
                // Text that isn't JSON: keep the list we have; a copy keeps what the user had (audit D22).
                if bytes != d.bad_copied && store::keep_aside(name).is_some() {
                    d.bad_copied = bytes.clone();
                }
                if !d.known {
                    d.known = true;
                    d.exists = st.is_some();
                    d.stamp = st;
                    d.bytes = bytes;
                }
                return false;
            }
        }
    }
    d.known = true;
    d.exists = st.is_some();
    d.stamp = st;
    d.bytes = bytes;
    if next == *into {
        return false;
    }
    *into = next;
    true
}
/// Writes value unless the file already holds exactly that (audit G11). True when it wrote.
fn write_file(name: &str, value: &[Value], d: &mut Disk) -> bool {
    let bytes = store::stringify(&Value::Array(value.to_vec()), 2).into_bytes();
    if d.known && d.exists && bytes == d.bytes && stamp_of(&file_of(name)) == d.stamp {
        return false;
    }
    if store::write(name, &Value::Array(value.to_vec())).is_err() {
        return false;
    }
    d.known = true;
    d.exists = true;
    d.stamp = stamp_of(&file_of(name));
    d.bytes = bytes;
    true
}

/// Held for the few ms of a read-modify-write; other processes wait for it (up to 2 s, then go ahead without it).
/// Within this process the callers queue on a mutex (no polling); only another process's lock is polled, and that
/// wait does not hold up an async worker (block_in_place).
struct Lock(Option<PathBuf>, #[allow(dead_code)] parking_lot::MutexGuard<'static, ()>);
impl Lock {
    fn take() -> Lock {
        static HERE: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
        let here = HERE.lock();
        let p = store::data_dir().join("alerts.lock");
        let file = move || {
            let start = Instant::now();
            loop {
                match std::fs::OpenOptions::new().write(true).create_new(true).open(&p) {
                    Ok(mut f) => {
                        use std::io::Write;
                        let _ = write!(f, "{}", std::process::id());
                        return Some(p);
                    }
                    Err(_) => {
                        // a crashed holder's lock is taken over after 10 s
                        let stale = std::fs::metadata(&p).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).map(|e| e > Duration::from_secs(10)).unwrap_or(false);
                        if stale {
                            let _ = std::fs::remove_file(&p);
                            continue;
                        }
                        if start.elapsed() > Duration::from_secs(2) {
                            log::warn!("[charts] alerts.lock busy: changing the alerts without it");
                            return None;
                        }
                        std::thread::sleep(Duration::from_millis(20));
                    }
                }
            }
        };
        let held = match tokio::runtime::Handle::try_current() {
            Ok(h) if h.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread => tokio::task::block_in_place(file),
            _ => file(),
        };
        Lock(held, here)
    }
}
impl Drop for Lock {
    fn drop(&mut self) {
        if let Some(p) = &self.0 {
            let _ = std::fs::remove_file(p);
        }
    }
}
/// The lock, then the fresh lists (force-synced).
fn with_locked<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let _l = Lock::take();
    let mut s = state().lock();
    let st = &mut *s;
    sync_file("alerts", &mut st.alerts, &mut st.alerts_disk, true);
    sync_file("alert-log", &mut st.log, &mut st.log_disk, true);
    f(st)
}
fn changed() {
    dw_core::events::emit("charts.alertsChanged", Value::Null);
}
/// Re-reads both files if they changed on disk (another Deepwater, a hand edit); emits charts.alertsChanged if so.
pub fn sync_from_disk() {
    let mut s = state().lock();
    let st = &mut *s;
    let a = sync_file("alerts", &mut st.alerts, &mut st.alerts_disk, false);
    let b = sync_file("alert-log", &mut st.log, &mut st.log_disk, false);
    if a || b {
        changed();
    }
}

/// every alert (JS list())
pub fn list() -> Vec<Value> {
    sync_from_disk();
    state().lock().alerts.clone()
}
/// fired events, newest first (JS history())
pub fn history() -> Vec<Value> {
    sync_from_disk();
    state().lock().log.clone()
}
pub fn find(id: &str) -> Option<Value> {
    list().into_iter().find(|a| a["id"].as_str() == Some(id))
}
fn index_of(alerts: &[Value], id: &str) -> Option<usize> {
    alerts.iter().position(|a| a["id"].as_str() == Some(id))
}

/// Up to five conditions; `match` says whether all or any must hold. Older alerts with a single left/op/right work.
pub fn conditions_of(a: &Map<String, Value>) -> Vec<Value> {
    if let Some(Value::Array(c)) = a.get("conditions") {
        if !c.is_empty() {
            return c.clone();
        }
    }
    let mut one = Map::new();
    for k in ["left", "op", "right"] {
        if let Some(v) = a.get(k) {
            one.insert(k.into(), v.clone());
        }
    }
    vec![Value::Object(one)]
}

/// The JS validate: None when the alert is fine, else Error{message, 400}.
pub fn validate(a: &Map<String, Value>) -> Option<DataError> {
    let wl = a.get("watchlist");
    if wl.is_some() && !matches!(wl, Some(Value::String(s)) if !s.is_empty()) {
        return Some(bad("watchlist must be the name of one of your watchlists", 400));
    }
    let sym = a.get("symbol");
    if !truthy(wl) && (!truthy(sym) || !matches!(sym, Some(Value::String(_)))) {
        return Some(bad("An alert needs a symbol or a watchlist", 400));
    }
    let conds = conditions_of(a);
    if conds.len() > 5 {
        return Some(bad("An alert can have up to 5 conditions", 400));
    }
    let m = or_else(a.get("match"), json!("all"));
    if m != "all" && m != "any" {
        return Some(bad("match must be \"all\" or \"any\"", 400));
    }
    match a.get("tf") {
        None => {}
        Some(Value::String(tf)) => {
            if let Err(e) = crate::core::series::parse_tf(tf) {
                return Some(bad(e.to_string(), 400));
            }
        }
        Some(_) => return Some(bad("tf must be a timeframe such as 1m, 4h or 1D", 400)),
    }
    let hook = a.get("webhook");
    if truthy(hook) && !regex::RegexBuilder::new(r"^https?://\S+$").case_insensitive(true).build().unwrap().is_match(&js_string(hook)) {
        return Some(bad("Webhook must be an http(s) URL", 400));
    }
    for c in &conds {
        let right = c.get("right");
        if nullish(right) || right == Some(&json!("")) {
            return Some(bad("An alert needs something to compare against", 400));
        }
        let op = c.get("op");
        if !matches!(op, Some(Value::String(s)) if bt::OPS.contains(&s.as_str())) {
            return Some(bad(format!("Unknown operator \"{}\". Use one of {}", js_string(op), bt::OPS.join(", ")), 400));
        }
        let mut r = bt::Resolver::new(probe(), indicators_of(a));
        if let Err(e) = r.condition(c).and_then(|f| f.test(299)) {
            return Some(bad(e.to_string(), 400));
        }
    }
    None
}

/// input as sent to POST /api/alerts: the stored alert (with id, createdAt, ...).
pub fn add(input_v: &Value) -> DResult<Value> {
    if !input_v.is_object() && !input_v.is_array() {
        return Err(bad("Send the alert as a JSON object", 400));
    }
    let input = input_v.as_object().cloned().unwrap_or_default();
    let conds = input.get("conditions");
    let first = conds.and_then(|c| c.as_array()).and_then(|a| a.first()).and_then(|f| f.as_object()).cloned().unwrap_or_default();
    let mut a = Map::new();
    a.insert("id".into(), json!(uuid()));
    let wl = input.get("watchlist");
    if truthy(wl) {
        a.insert("symbol".into(), json!(""));
        a.insert("watchlist".into(), wl.cloned().unwrap());
    } else if let Some(s) = input.get("symbol") {
        a.insert("symbol".into(), s.clone());
    }
    a.insert("tf".into(), or_else(input.get("tf"), json!("1m")));
    let mut left = input.get("left").cloned();
    if nullish(left.as_ref()) {
        left = first.get("left").cloned();
    }
    a.insert("left".into(), if nullish(left.as_ref()) { json!("close") } else { left.unwrap() });
    a.insert("op".into(), or_else(input.get("op"), or_else(first.get("op"), json!("crossesAbove"))));
    let mut right = input.get("right").cloned();
    if nullish(right.as_ref()) {
        right = first.get("right").cloned();
    }
    if let Some(r) = right {
        a.insert("right".into(), r);
    }
    if let Some(Value::Array(c)) = conds {
        a.insert("conditions".into(), Value::Array(c.clone()));
    }
    a.insert("match".into(), or_else(input.get("match"), json!("all")));
    a.insert("indicators".into(), or_else(input.get("indicators"), json!({})));
    a.insert("trigger".into(), or_else(input.get("trigger"), json!("once")));
    a.insert("webhook".into(), or_else(input.get("webhook"), json!("")));
    a.insert("message".into(), or_else(input.get("message"), json!("")));
    a.insert("active".into(), json!(true));
    a.insert("createdAt".into(), json!(iso_now()));
    a.insert("lastBar".into(), Value::Null);
    a.insert("fired".into(), json!(0));
    if let Some(e) = validate(&a) {
        return Err(e);
    }
    let v = Value::Object(a);
    with_locked(|s| {
        s.alerts.push(v.clone());
        write_file("alerts", &s.alerts, &mut s.alerts_disk);
    });
    changed();
    Ok(v)
}

/// Error 404 "No such alert", or the validate() message for the merged alert.
pub fn update(id: &str, patch: &Map<String, Value>) -> DResult<Value> {
    let r = with_locked(|s| {
        let Some(i) = index_of(&s.alerts, id) else { return Err(bad("No such alert", 404)) };
        let mut a = s.alerts[i].as_object().cloned().unwrap_or_default();
        for (k, v) in patch {
            a.insert(k.clone(), v.clone());
        }
        if let Some(e) = validate(&a) {
            return Err(e);
        }
        a.insert("id".into(), json!(id));
        s.alerts[i] = Value::Object(a.clone());
        write_file("alerts", &s.alerts, &mut s.alerts_disk);
        Ok(Value::Object(a))
    });
    if r.is_ok() {
        changed();
    }
    r
}

pub fn remove(id: &str) {
    with_locked(|s| {
        s.alerts.retain(|a| a["id"].as_str() != Some(id));
        write_file("alerts", &s.alerts, &mut s.alerts_disk);
    });
    changed();
}

/// "BTC broke 100k" / "BINANCE:BTCUSDT 1h: close crosses above 100000" (symbol defaults to a.symbol).
pub fn describe(a: &Map<String, Value>, symbol: Option<&str>) -> String {
    let symbol = symbol.map(|s| s.to_string()).unwrap_or_else(|| js_string(a.get("symbol")));
    let ops = |op: &str| -> String {
        match op {
            ">" => "is above",
            "<" => "is below",
            ">=" => "is at or above",
            "<=" => "is at or below",
            "crossesAbove" => "crosses above",
            "crossesBelow" => "crosses below",
            "crosses" => "crosses",
            o => return o.to_string(),
        }
        .into()
    };
    let name = |o: Option<&Value>| -> String {
        if let Some(Value::Object(m)) = o {
            if truthy(m.get("line")) {
                return "your drawn line".into();
            }
        }
        js_string(o)
    };
    let parts: Vec<String> = conditions_of(a).iter().map(|c| format!("{} {} {}", name(c.get("left")), ops(&js_string(c.get("op"))), name(c.get("right")))).collect();
    if truthy(a.get("message")) {
        return if truthy(a.get("watchlist")) { format!("{symbol}: {}", js_string(a.get("message"))) } else { js_string(a.get("message")) };
    }
    format!("{symbol} {}: {}", js_string(a.get("tf")), parts.join(if a.get("match") == Some(&json!("any")) { " or " } else { " and " }))
}

/// The JSON body a webhook gets: Discord {content}, Slack {text}, Telegram {text}, anything else {text, content, ...payload}.
pub fn webhook_body(url: &str, text: &str, payload: &Map<String, Value>) -> Value {
    let host = host_of(url);
    if host.contains("discord") {
        return json!({ "content": text });
    }
    if host.contains("slack.com") || host.contains("telegram.org") {
        return json!({ "text": text });
    }
    let mut body = json!({ "text": text, "content": text }).as_object().cloned().unwrap();
    for (k, v) in payload {
        body.insert(k.clone(), v.clone());
    }
    Value::Object(body)
}
/// POSTs JSON to a webhook URL (10 s timeout, never cached). (status, error): status 0 = no answer, then error is the
/// JS fetch message ("fetch failed", "The operation was aborted due to timeout", "Invalid URL").
pub async fn post_json(url: &str, body: &Value) -> (u16, String) {
    let ok = url::Url::parse(url).ok().filter(|u| (u.scheme() == "http" || u.scheme() == "https") && u.host_str().map(|h| !h.is_empty()).unwrap_or(false));
    if ok.is_none() {
        return (0, "Invalid URL".into());
    }
    let mut r = dw_core::net::Request::post(url, store::stringify(body, 0).into_bytes()).stale_on_error(false).timeout_ms(10000).no_store();
    r.headers = vec![("Content-Type".into(), "application/json".into())];
    let rep = send(r).await;
    if rep.status == 0 {
        let e = rep.error.to_lowercase();
        return (0, if e.contains("timeout") || e.contains("timed out") { "The operation was aborted due to timeout".into() } else { "fetch failed".into() });
    }
    (rep.status, String::new())
}
/// Empty = sent, else "Webhook returned HTTP 500" or the network error.
pub async fn send_webhook(url: &str, text: &str, payload: &Map<String, Value>) -> String {
    let (status, error) = post_json(url, &webhook_body(url, text, payload)).await;
    if status == 0 {
        error
    } else if !(200..300).contains(&status) {
        format!("Webhook returned HTTP {status}")
    } else {
        String::new()
    }
}

/// The alert's changes are made on the list as it is on disk now and written at once; mark() adds the run's own.
async fn fire(id: &str, bar: &Bar, price: f64, symbol: &str, mark: impl FnOnce(&mut Map<String, Value>)) {
    let a = with_locked(|s| {
        let i = index_of(&s.alerts, id)?;
        let mut a = s.alerts[i].as_object().cloned().unwrap_or_default();
        mark(&mut a);
        a.insert("fired".into(), jnum(js_num(a.get("fired")) + 1.0));
        a.insert("lastFiredAt".into(), json!(iso_now()));
        if a.get("trigger") == Some(&json!("once")) && !truthy(a.get("watchlist")) {
            a.insert("active".into(), json!(false));
        }
        s.alerts[i] = Value::Object(a.clone());
        write_file("alerts", &s.alerts, &mut s.alerts_disk);
        Some(a)
    });
    let Some(a) = a else { return }; // deleted meanwhile
    let text = format!("Alert: {} (price {})", describe(&a, Some(symbol)), store::number_to_string(price));
    let mut event = json!({ "id": uuid(), "alertId": a.get("id").cloned().unwrap_or(Value::Null), "symbol": symbol, "tf": a.get("tf").cloned().unwrap_or(Value::Null),
        "text": text, "price": jnum(price), "barTime": bar.time, "at": a.get("lastFiredAt").cloned().unwrap_or(Value::Null) });
    if truthy(a.get("webhook")) {
        let payload = json!({ "alert": Value::Object(a.clone()), "event": event.clone() }).as_object().cloned().unwrap();
        let err = send_webhook(&js_string(a.get("webhook")), &text, &payload).await;
        event["webhook"] = json!(if err.is_empty() { "sent".to_string() } else { format!("failed: {err}") });
    }
    with_locked(|s| {
        s.log.insert(0, event.clone());
        s.log.truncate(500);
        write_file("alert-log", &s.log, &mut s.log_disk);
    });
    dw_core::events::emit("charts.alertFired", &event);
    notify_fired(&a, symbol, price);
}

/// The system notification of a fired alert (the Qt app's ChartsApp::systemNotify, "Deepwater alert"), sent whatever
/// page is on screen: the app shell shows `app.notify`. A test profile never notifies (it logs), as dw-app's alerts.
fn notify_fired(a: &Map<String, Value>, symbol: &str, price: f64) {
    let title = dw_core::i18n::tr("charts", "Deepwater alert");
    let body = dw_core::i18n::trf("charts", "Alert: %1 (price %2)", &[&describe(a, Some(symbol)), &store::number_to_string(price)]);
    if dw_core::settings::is_test_profile() && std::env::var("DW_ALERT_SHOW").ok().as_deref() != Some("1") {
        log::info!("[charts alert] {title} | {body}");
        return;
    }
    dw_core::events::emit("app.notify", json!({ "title": title, "body": body, "page": "charts/charts", "warning": false, "sound": true }));
}

fn note_load_errors(errors: &[(String, String)]) {
    let differs = |b: &Value, error: &str| if error.is_empty() { b.get("loadError").is_some() } else { b["loadError"].as_str() != Some(error) };
    {
        let s = state().lock();
        if !errors.iter().any(|(id, e)| index_of(&s.alerts, id).map(|j| differs(&s.alerts[j], e)).unwrap_or(false)) {
            return; // written only when it changes, not at every check
        }
    }
    with_locked(|s| {
        let mut any = false;
        for (id, error) in errors {
            let Some(j) = index_of(&s.alerts, id) else { continue };
            if !differs(&s.alerts[j], error) {
                continue;
            }
            let o = s.alerts[j].as_object_mut().unwrap();
            if error.is_empty() {
                o.remove("loadError");
            } else {
                o.insert("loadError".into(), json!(error));
            }
            any = true;
        }
        if any {
            write_file("alerts", &s.alerts, &mut s.alerts_disk);
        }
    });
}

/// Each alert's load error over all its groups (a watchlist alert is in one group per symbol): the first symbol that
/// failed, named, or "" when all loaded. One result per alert, so loadError isn't set by one group and cleared by the
/// next within a check (and alerts.json written twice).
fn load_errors_by_alert(groups: &[(String, String, Vec<String>)], errors: &[String], watchlist: &HashSet<String>) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    let mut at: HashMap<&str, usize> = HashMap::new();
    for ((symbol, _, ids), e) in groups.iter().zip(errors) {
        for id in ids {
            let k = *at.entry(id.as_str()).or_insert_with(|| {
                out.push((id.clone(), String::new()));
                out.len() - 1
            });
            if out[k].1.is_empty() && !e.is_empty() {
                out[k].1 = if watchlist.contains(id) { format!("{symbol}: {e}") } else { e.clone() };
            }
        }
    }
    out
}

fn eval_lock() -> &'static tokio::sync::Mutex<()> {
    static L: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    L.get_or_init(|| tokio::sync::Mutex::new(()))
}
/// One evaluation at a time: the timer and a manual "check now" must not both fire a "once" alert. Returns when the
/// current (or just started) evaluation finishes.
pub async fn evaluate() {
    let Ok(g) = eval_lock().try_lock() else {
        let _ = eval_lock().lock().await; // the run under way ended
        return;
    };
    evaluate_once().await;
    drop(g);
}

async fn evaluate_once() {
    let alerts = {
        let mut s = state().lock();
        let st = &mut *s;
        sync_file("alerts", &mut st.alerts, &mut st.alerts_disk, true);
        st.alerts.clone()
    };
    let mut lists: Option<Map<String, Value>> = None; // the watchlists in state.json, read when an alert follows one
    let mut groups: Vec<(String, String, Vec<String>)> = vec![];
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut watchlist: HashSet<String> = HashSet::new();
    for a in &alerts {
        let Some(a) = a.as_object() else { continue };
        if !truthy(a.get("active")) {
            continue;
        }
        let mut symbols = vec![];
        if truthy(a.get("watchlist")) {
            let l = lists.get_or_insert_with(|| store::read("state", json!({})).0["watchlists"].as_object().cloned().unwrap_or_default());
            let mut seen = HashSet::new();
            for s in l.get(&js_string(a.get("watchlist"))).and_then(|v| v.as_array()).cloned().unwrap_or_default() {
                let sym = js_string(Some(&s));
                if seen.insert(sym.clone()) {
                    symbols.push(sym);
                }
            }
        } else {
            symbols.push(js_string(a.get("symbol")));
        }
        if truthy(a.get("watchlist")) {
            watchlist.insert(js_string(a.get("id")));
        }
        let tf = js_string(a.get("tf"));
        for symbol in symbols {
            let key = format!("{symbol}|{tf}");
            let g = *at.entry(key).or_insert_with(|| {
                groups.push((symbol.clone(), tf.clone(), vec![]));
                groups.len() - 1
            });
            groups[g].2.push(js_string(a.get("id")));
        }
    }
    // every group's candles asked 4 at a time (as the scanner), then the alerts checked in their order: one group after
    // another, a long watchlist alert took a round trip per symbol, as long as the check interval
    let fetched: Vec<_> = {
        use futures::StreamExt;
        let asks: Vec<(String, String)> = groups.iter().map(|(s, tf, _)| (s.clone(), tf.clone())).collect();
        futures::stream::iter(asks).map(|(s, tf)| async move { providers::get_candles(&s, &tf, 400).await }).buffered(4).collect().await
    };
    // Recorded on the alerts (audit D19): an alert whose candles never load failed silently forever.
    let errors: Vec<String> = fetched
        .iter()
        .map(|r| match r {
            Ok(c) if c.candles.len() >= 3 => String::new(),
            Ok(_) => "Not enough candles to check this alert".into(),
            Err(e) => e.message.clone(),
        })
        .collect();
    note_load_errors(&load_errors_by_alert(&groups, &errors, &watchlist));
    for ((symbol, _tf, ids), r) in groups.iter().zip(fetched) {
        let Ok(c) = r else { continue };
        if c.candles.len() < 3 {
            continue;
        }
        let bars = c.candles;
        for id in ids {
            sync_from_disk(); // edited elsewhere while the candles loaded: check the new rule
            let Some(a) = state().lock().alerts.iter().find(|x| x["id"].as_str() == Some(id)).and_then(|x| x.as_object().cloned()) else { continue };
            let res: anyhow::Result<()> = async {
                let mut resolver = bt::Resolver::new(&bars, indicators_of(&a));
                // the indicators computed for this symbol as on its chart (its exchange's trading day for VWAP / pivots,
                // Pine's syminfo); a thread-local scope, so it ends here, before any await
                let tests: Vec<bt::Condition> = {
                    let _scope = crate::core::pine_ind::SymbolScope::new(symbol);
                    conditions_of(&a).iter().map(|c| resolver.condition(c)).collect::<anyhow::Result<_>>()?
                };
                let any = a.get("match") == Some(&json!("any"));
                let test = |i: i64| -> anyhow::Result<bool> {
                    for t in &tests {
                        let v = t.test(i)?;
                        if any && v {
                            return Ok(true);
                        }
                        if !any && !v {
                            return Ok(false);
                        }
                    }
                    Ok(!any)
                };
                let trigger = js_string(a.get("trigger"));
                let i = if trigger == "oncePerBarClose" { bars.len() as i64 - 2 } else { bars.len() as i64 - 1 };
                let bar = bars[i as usize];
                // the alert as it is now (re-read above): paused while the candles loaded, it doesn't fire, watchlist or not
                if !truthy(a.get("active")) {
                    return Ok(());
                }
                if truthy(a.get("watchlist")) {
                    let last_bars = a.get("lastBars").and_then(|v| v.as_object().cloned()).unwrap_or_default();
                    if !truthy(a.get("lastBars")) {
                        // JS a.lastBars ||= {}: kept even when nothing fires
                        with_locked(|s| {
                            if let Some(j) = index_of(&s.alerts, id) {
                                let b = s.alerts[j].as_object_mut().unwrap();
                                if !truthy(b.get("lastBars")) {
                                    b.insert("lastBars".into(), json!({}));
                                    write_file("alerts", &s.alerts, &mut s.alerts_disk);
                                }
                            }
                        });
                    }
                    let seen = last_bars.get(symbol);
                    let skip = if trigger == "once" { last_bars.contains_key(symbol) } else { seen.and_then(|v| v.as_f64()) == Some(bar.time as f64) };
                    if skip || !test(i)? {
                        return Ok(());
                    }
                    let (sym, t) = (symbol.clone(), bar.time);
                    fire(id, &bar, bar.close, symbol, move |b| {
                        let mut lb = b.get("lastBars").and_then(|v| v.as_object().cloned()).unwrap_or_default();
                        lb.insert(sym, json!(t));
                        b.insert("lastBars".into(), Value::Object(lb));
                    })
                    .await;
                    return Ok(());
                }
                let last_bar = a.get("lastBar").and_then(|v| v.as_f64());
                if trigger != "once" && last_bar == Some(bar.time as f64) {
                    return Ok(());
                }
                if test(i)? {
                    let t = bar.time;
                    fire(id, &bar, bar.close, &js_string(a.get("symbol")), move |b| {
                        b.insert("lastBar".into(), json!(t));
                    })
                    .await;
                }
                Ok(())
            }
            .await;
            if let Err(e) = res {
                with_locked(|s| {
                    if let Some(j) = index_of(&s.alerts, id) {
                        s.alerts[j].as_object_mut().unwrap().insert("error".into(), json!(e.to_string()));
                        write_file("alerts", &s.alerts, &mut s.alerts_disk);
                    }
                });
            }
        }
    }
    if !groups.is_empty() {
        let wrote = with_locked(|s| write_file("alerts", &s.alerts, &mut s.alerts_disk));
        let _ = wrote;
        changed();
    }
}

const WATCH_MS: u64 = 1000;
/// The checker: first check 2 s after start, then every interval after the previous check ended. Off with
/// DW_CHARTS_API=0 (as the Qt app). A second Deepwater on the same data folder leaves the checking to the first one
/// (the API server's lock decides, see api).
pub fn start(interval_ms: u64) {
    // alerts.json and alert-log.json watched on disk (Qt: a QFileSystemWatcher on the data folder): a change by another
    // Deepwater or a hand edit shows within a second, not at the next 15 s check. A stat of the two files a second
    // (re-read only when their stamp moved), on any platform.
    tokio::spawn(async {
        loop {
            tokio::time::sleep(Duration::from_millis(WATCH_MS)).await;
            let _ = tokio::task::spawn_blocking(sync_from_disk).await;
        }
    });
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(2)).await;
        loop {
            if super::api::is_checker() {
                evaluate().await;
            }
            tokio::time::sleep(Duration::from_millis(interval_ms)).await;
            sync_from_disk();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_watchlist_alert_gets_one_load_error_over_all_its_symbols() {
        let g = |s: &str, ids: &[&str]| (s.to_string(), "1h".to_string(), ids.iter().map(|x| x.to_string()).collect::<Vec<_>>());
        let groups = vec![g("AAA", &["w", "a"]), g("BBB", &["w"]), g("CCC", &["w", "c"])];
        let errors = vec![String::new(), "HTTP 404".to_string(), String::new()];
        let watch: HashSet<String> = ["w".to_string()].into();
        let out = load_errors_by_alert(&groups, &errors, &watch);
        // the failing symbol is not cleared by the ones after it; each alert once
        assert_eq!(out, vec![("w".into(), "BBB: HTTP 404".into()), ("a".into(), String::new()), ("c".into(), String::new())]);
        let ok = load_errors_by_alert(&groups, &[String::new(), String::new(), String::new()], &watch);
        assert!(ok.iter().all(|(_, e)| e.is_empty()) && ok.len() == 3);
        // a single-symbol alert keeps the bare message
        assert_eq!(load_errors_by_alert(&[g("AAA", &["a"])], &["Not enough".into()], &watch), vec![("a".into(), "Not enough".into())]);
    }
}
