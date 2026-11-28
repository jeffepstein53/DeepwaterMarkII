//! Retail positioning from the Myfxbook community outlook API (https://www.myfxbook.com/api), which needs the user's
//! own Myfxbook account (port of the Qt app's src/positioning/Retail):
//!   login.json?email&password  → session token (the password is sent once and never stored)
//!   get-community-outlook.json?session → per symbol: long/short %, volume (lots), positions, average entry prices
//!   logout.json?session
//! Settings: positioning.myfxbookEmail (secret, prefill), positioning.myfxbookSession (secret token, cleared on logout /
//! expiry), positioning.myfxbookLastRequest (UTC ISO time of the last outlook request: at most one per 30 minutes).
//!
//! Every outlook answer is recorded under `<data>/positioning/myfxbook/outlook-YYYY-MM.jsonl` (the Qt app's files), so
//! 24 h changes and history charts come from the app's own recordings.
//!
//! Test hook (test profiles only): DW_MYFXBOOK_FIXTURE=<file.json> replaces the network with a recorded answer (one
//! answer, or {"snapshots":[{"time":ISO,"response":{…}}, …]}); DW_MYFXBOOK_STATE=disconnected shows the login form.
use crate::text::{jnum, pct_encode};
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use dw_core::i18n::tr;
use dw_core::{net, paths, settings};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::sync::OnceLock;

pub const MIN_INTERVAL_SEC: i64 = 30 * 60;
pub const KEEP_DAYS: i64 = 60;
const K_EMAIL: &str = "positioning.myfxbookEmail";
const K_SESSION: &str = "positioning.myfxbookSession";
const K_LAST: &str = "positioning.myfxbookLastRequest";

fn tp(s: &str) -> String {
    tr("positioning", s)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RetailSymbol {
    /// Myfxbook symbol, "EURUSD", "XAUUSD".
    pub name: String,
    pub long_pct: Option<f64>,
    pub short_pct: Option<f64>,
    pub long_volume: Option<f64>,
    pub short_volume: Option<f64>,
    pub long_positions: Option<f64>,
    pub short_positions: Option<f64>,
    pub total_positions: Option<f64>,
    pub avg_long: Option<f64>,
    pub avg_short: Option<f64>,
}

impl RetailSymbol {
    /// "EUR/USD" for six-letter pairs.
    pub fn display(&self) -> String {
        let n = self.name.to_uppercase();
        let b = n.as_bytes();
        if b.len() == 6 && b[0].is_ascii_alphabetic() && b[5].is_ascii_alphabetic() {
            format!("{}/{}", &n[..3], &n[3..])
        } else {
            n
        }
    }
    /// "FX", "Commodities", "Crypto", "Indices", "Other".
    pub fn group(&self) -> &'static str {
        const CCY: [&str; 23] = ["USD", "EUR", "GBP", "JPY", "CHF", "CAD", "AUD", "NZD", "SEK", "NOK", "DKK", "PLN", "HUF", "CZK", "TRY", "ZAR",
            "MXN", "SGD", "HKD", "CNH", "RUB", "ILS", "THB"];
        const METALS: [&str; 7] = ["XAU", "XAG", "XPT", "XPD", "XTI", "XBR", "XNG"];
        const CRYPTO: [&str; 13] = ["BTC", "ETH", "LTC", "XRP", "BCH", "DOG", "ADA", "SOL", "DOT", "LNK", "BNB", "EOS", "XLM"];
        let n = self.name.to_uppercase();
        if METALS.iter().any(|m| n.starts_with(m)) {
            return "Commodities";
        }
        if ["OIL", "WTI", "BRENT", "NGAS", "COPPER"].iter().any(|k| n.contains(k)) {
            return "Commodities";
        }
        if CRYPTO.iter().any(|c| n.starts_with(c)) {
            return "Crypto";
        }
        if n.len() == 6 && n.is_ascii() && CCY.contains(&&n[..3]) && CCY.contains(&&n[3..]) {
            return "FX";
        }
        if n.chars().any(|c| c.is_ascii_digit()) {
            return "Indices";
        }
        "Other"
    }
    fn to_record(&self) -> Value {
        let mut o = Map::new();
        o.insert("n".into(), json!(self.name));
        let mut put = |k: &str, v: Option<f64>| {
            if let Some(x) = v {
                o.insert(k.into(), json!(x));
            }
        };
        put("lp", self.long_pct);
        put("sp", self.short_pct);
        put("lv", self.long_volume);
        put("sv", self.short_volume);
        put("lpos", self.long_positions);
        put("spos", self.short_positions);
        put("tpos", self.total_positions);
        put("al", self.avg_long);
        put("as", self.avg_short);
        Value::Object(o)
    }
    fn from_record(o: &Value) -> RetailSymbol {
        let g = |k: &str| o.get(k).and_then(|v| v.as_f64());
        RetailSymbol {
            name: o.get("n").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            long_pct: g("lp"),
            short_pct: g("sp"),
            long_volume: g("lv"),
            short_volume: g("sv"),
            long_positions: g("lpos"),
            short_positions: g("spos"),
            total_positions: g("tpos"),
            avg_long: g("al"),
            avg_short: g("as"),
        }
    }
}

/// A symbol as the interface gets it: the Myfxbook figures plus its display name and group.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RetailSymbolOut {
    #[serde(flatten)]
    pub s: RetailSymbol,
    pub display: String,
    pub group: &'static str,
}
impl From<&RetailSymbol> for RetailSymbolOut {
    fn from(s: &RetailSymbol) -> Self {
        RetailSymbolOut { display: s.display(), group: s.group(), s: s.clone() }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub time: Option<DateTime<Utc>>,
    pub symbols: Vec<RetailSymbol>,
}
impl Snapshot {
    pub fn is_empty(&self) -> bool {
        self.symbols.is_empty()
    }
    pub fn find(&self, name: &str) -> Option<&RetailSymbol> {
        let k = name.to_uppercase().replace('/', "");
        self.symbols.iter().find(|s| s.name.to_uppercase() == k)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    NotConnected,
    LoggingIn,
    Connected,
    Expired,
    Error,
}

#[derive(Default)]
struct Retail {
    state: Option<State>,
    message: String,
    fixture: bool,
    busy: bool,
    latest: Snapshot,
    history: Vec<Snapshot>,
    active: HashSet<String>,
}

fn st() -> &'static Mutex<Retail> {
    static S: OnceLock<Mutex<Retail>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(init()))
}

fn dir() -> std::path::PathBuf {
    paths::data("positioning/myfxbook")
}

fn init() -> Retail {
    let mut r = Retail::default();
    if let Ok(fx) = std::env::var("DW_MYFXBOOK_FIXTURE") {
        if !fx.is_empty() && settings::is_test_profile() {
            load_fixture(&mut r, &fx);
            return r;
        }
    }
    // recordings are read off the runtime by start(); a test without it reads them here
    let _ = settings::secret_value(K_EMAIL); // seals what an older version wrote in clear (Windows)
    r.state = Some(if settings::secret_value(K_SESSION).is_empty() { State::NotConnected } else { State::Connected });
    r
}

/// Background part, started by the registry: recordings of the last 60 days, then a check once a minute whether the
/// 30-minute window has passed while a page shows the data.
pub fn start() {
    tokio::spawn(async {
        let fixture = st().lock().fixture;
        if !fixture {
            let from = Utc::now() - Duration::days(KEEP_DAYS);
            let path = dir();
            let read = tokio::task::spawn_blocking(move || read_recordings(&path, from)).await.unwrap_or_default();
            {
                let mut r = st().lock();
                // answers recorded while the files were read are newer: keep them after
                let last_read = read.last().and_then(|s| s.time);
                let mut h = read;
                for s in r.history.drain(..) {
                    if last_read.map(|l| s.time > Some(l)).unwrap_or(true) {
                        h.push(s);
                    }
                }
                r.history = h;
                if let Some(last) = r.history.last() {
                    if r.latest.is_empty() || r.latest.time < last.time {
                        r.latest = last.clone();
                    }
                }
            }
            changed();
        }
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(60));
        tick.tick().await;
        loop {
            tick.tick().await;
            if !st().lock().active.is_empty() {
                refresh().await;
            }
        }
    });
}

fn changed() {
    dw_core::events::emit("retail", json!({}));
}

fn set_state(s: State, msg: &str) {
    {
        let mut r = st().lock();
        r.state = Some(s);
        r.message = msg.to_string();
    }
    changed();
}

pub fn state() -> State {
    st().lock().state.unwrap_or(State::NotConnected)
}

pub fn last_request() -> Option<DateTime<Utc>> {
    let v = settings::value(K_LAST)?;
    match v {
        Value::Number(n) => {
            let n = n.as_i64()?;
            if n > 100_000_000_000 { DateTime::from_timestamp_millis(n) } else { DateTime::from_timestamp(n, 0) }
        }
        Value::String(s) => {
            if let Ok(n) = s.parse::<i64>() {
                return if n > 100_000_000_000 { DateTime::from_timestamp_millis(n) } else { DateTime::from_timestamp(n, 0) };
            }
            parse_iso(&s)
        }
        _ => None,
    }
}

/// ISO dates as Qt writes them ("2026-11-20T10:00:00Z", with or without zone; no zone = UTC).
pub fn parse_iso(s: &str) -> Option<DateTime<Utc>> {
    let s = s.trim();
    if let Ok(d) = DateTime::parse_from_rfc3339(s) {
        return Some(d.with_timezone(&Utc));
    }
    for f in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%dT%H:%M"] {
        if let Ok(n) = chrono::NaiveDateTime::parse_from_str(s, f) {
            return Some(n.and_utc());
        }
    }
    None
}

fn iso(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Secs, true)
}

pub fn next_allowed() -> DateTime<Utc> {
    last_request().map(|l| l + Duration::seconds(MIN_INTERVAL_SEC)).unwrap_or_else(Utc::now)
}

pub fn set_active(owner: &str, active: bool) {
    let go = {
        let mut r = st().lock();
        if active {
            r.active.insert(owner.to_string())
        } else {
            r.active.remove(owner);
            false
        }
    };
    if active || go {
        tokio::spawn(refresh());
    }
}

pub async fn login(email: &str, password: &str) {
    if st().lock().fixture {
        set_state(State::Connected, "");
        return;
    }
    if email.trim().is_empty() || password.is_empty() {
        set_state(State::Error, &tp("Enter your Myfxbook email and password."));
        return;
    }
    settings::set_secret_value(K_EMAIL, email.trim());
    set_state(State::LoggingIn, "");
    // Myfxbook's API takes the credentials as GET parameters (HTTPS). Never cached, never logged.
    let url = format!("https://www.myfxbook.com/api/login.json?email={}&password={}", pct_encode(email.trim()), pct_encode(password));
    let rep = net::fetch(net::Request::get(url).ttl(0).stale_on_error(false).cache_key("myfxbook login").no_store()).await;
    if !rep.ok() {
        set_state(State::Error, &dw_core::i18n::fill(&tp("Myfxbook did not answer (%1)."), &[&rep.describe()]));
        return;
    }
    let o: Value = rep.json().unwrap_or(Value::Null);
    if o.get("error").and_then(|e| e.as_bool()).unwrap_or(true) {
        let m = o.get("message").and_then(|m| m.as_str()).unwrap_or("");
        // Myfxbook's own message is shown as it comes
        set_state(State::Error, &if m.is_empty() { tp("Login refused by Myfxbook.") } else { m.to_string() });
        return;
    }
    let session = o.get("session").and_then(|s| s.as_str()).unwrap_or("");
    if session.is_empty() {
        set_state(State::Error, &tp("Myfxbook returned no session."));
        return;
    }
    if !settings::set_secret_value(K_SESSION, session) {
        set_state(State::Error, &tp("Windows could not encrypt the Myfxbook session: it is not kept."));
        return;
    }
    set_state(State::Connected, "");
    refresh().await;
}

pub async fn logout() {
    if st().lock().fixture {
        set_state(State::NotConnected, "");
        return;
    }
    let session = settings::secret_value(K_SESSION);
    settings::remove(K_SESSION);
    set_state(State::NotConnected, "");
    if session.is_empty() {
        return;
    }
    let url = format!("https://www.myfxbook.com/api/logout.json?session={session}");
    let _ = net::fetch(net::Request::get(url).ttl(0).stale_on_error(false).cache_key("myfxbook logout").no_store()).await;
}

/// Requests the outlook now if 30 minutes have passed (and connected).
pub async fn refresh() {
    {
        let mut r = st().lock();
        if r.fixture || r.busy || r.state != Some(State::Connected) {
            return;
        }
        if Utc::now() < next_allowed() {
            return;
        }
        r.busy = true;
    }
    request().await;
}

async fn request() {
    let session = settings::secret_value(K_SESSION);
    if session.is_empty() {
        st().lock().busy = false;
        set_state(State::NotConnected, "");
        return;
    }
    settings::set_value(K_LAST, Value::String(iso(Utc::now())));
    // the session is passed exactly as Myfxbook returned it (it may already be percent-encoded)
    let url = format!("https://www.myfxbook.com/api/get-community-outlook.json?session={session}");
    let rep = net::fetch(net::Request::get(url).ttl(0).stale_on_error(false).cache_key("myfxbook outlook").no_store()).await;
    st().lock().busy = false;
    if !rep.ok() {
        st().lock().message = dw_core::i18n::fill(&tp("Myfxbook did not answer (%1)."), &[&rep.describe()]);
        changed();
        return;
    }
    let body = rep.body.clone();
    let parsed = tokio::task::spawn_blocking(move || parse(&body)).await;
    let Ok((mut s, err, session_err)) = parsed else { return };
    if session_err {
        settings::remove(K_SESSION);
        set_state(State::Expired, &err);
        return;
    }
    if !err.is_empty() {
        st().lock().message = err;
        changed();
        return;
    }
    s.time = Some(rep.fetched.unwrap_or_else(Utc::now));
    {
        let mut r = st().lock();
        r.latest = s.clone();
        record(&mut r, &s);
        r.message.clear();
    }
    changed();
}

/// Parses a Myfxbook outlook answer: (snapshot, error text, session error).
pub fn parse(body: &[u8]) -> (Snapshot, String, bool) {
    let mut s = Snapshot::default();
    let o: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let Some(obj) = o.as_object().filter(|m| !m.is_empty()) else {
        return (s, tp("Unreadable answer from Myfxbook."), false);
    };
    if obj.get("error").and_then(|e| e.as_bool()).unwrap_or(false) {
        let m = obj.get("message").and_then(|m| m.as_str()).unwrap_or("");
        let session = m.to_lowercase().contains("session");
        return (s, if m.is_empty() { tp("Myfxbook refused the request.") } else { m.to_string() }, session);
    }
    for x in obj.get("symbols").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
        let name = x.get("name").and_then(|n| n.as_str()).unwrap_or("").to_uppercase();
        if name.is_empty() {
            continue;
        }
        let g = |k: &str| x.get(k).and_then(jnum);
        let mut r = RetailSymbol {
            name,
            long_pct: g("longPercentage"),
            short_pct: g("shortPercentage"),
            long_volume: g("longVolume"),
            short_volume: g("shortVolume"),
            long_positions: g("longPositions"),
            short_positions: g("shortPositions"),
            total_positions: g("totalPositions"),
            avg_long: g("avgLongPrice"),
            avg_short: g("avgShortPrice"),
        };
        if r.total_positions.is_none() {
            if let (Some(a), Some(b)) = (r.long_positions, r.short_positions) {
                r.total_positions = Some(a + b);
            }
        }
        s.symbols.push(r);
    }
    let err = if s.symbols.is_empty() { tp("Myfxbook returned no symbols.") } else { String::new() };
    (s, err, false)
}

fn record(r: &mut Retail, s: &Snapshot) {
    r.history.push(s.clone());
    // memory holds the last KEEP_DAYS only (the files keep everything)
    let from = Utc::now() - Duration::days(KEEP_DAYS);
    r.history.retain(|x| x.time.map(|t| t >= from).unwrap_or(false));
    let Some(t) = s.time else { return };
    let line = json!({"t": iso(t), "symbols": s.symbols.iter().map(|x| x.to_record()).collect::<Vec<_>>()});
    let file = dir().join(format!("outlook-{}.jsonl", t.format("%Y-%m")));
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
        let _ = writeln!(f, "{}", serde_json::to_string(&line).unwrap_or_default());
    }
}

/// Snapshots of the monthly files from `from` on, oldest first.
pub fn read_recordings(path: &std::path::Path, from: DateTime<Utc>) -> Vec<Snapshot> {
    let mut out = vec![];
    let first_file = format!("outlook-{}.jsonl", from.format("%Y-%m"));
    let mut names: Vec<String> = std::fs::read_dir(path)
        .map(|d| d.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    names.retain(|n| n.starts_with("outlook-") && n.ends_with(".jsonl") && *n >= first_file);
    names.sort();
    for n in names {
        let Ok(text) = std::fs::read_to_string(path.join(&n)) else { continue };
        for line in text.lines() {
            let Ok(o) = serde_json::from_str::<Value>(line) else { continue };
            let Some(t) = o.get("t").and_then(|v| v.as_str()).and_then(parse_iso) else { continue };
            if t < from {
                continue;
            }
            let symbols: Vec<RetailSymbol> = o.get("symbols").and_then(|v| v.as_array()).map(|a| a.iter().map(RetailSymbol::from_record).collect()).unwrap_or_default();
            if !symbols.is_empty() {
                out.push(Snapshot { time: Some(t), symbols });
            }
        }
    }
    out.sort_by_key(|s| s.time);
    out
}

fn load_fixture(r: &mut Retail, path: &str) {
    r.fixture = true;
    let Ok(bytes) = std::fs::read(path) else {
        r.state = Some(State::Error);
        r.message = format!("fixture not found: {path}"); // test hook only (not translated)
        return;
    };
    let doc: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    if let Some(snaps) = doc.get("snapshots").and_then(|v| v.as_array()) {
        for o in snaps {
            let body = serde_json::to_vec(o.get("response").unwrap_or(&Value::Null)).unwrap_or_default();
            let (mut s, _, _) = parse(&body);
            s.time = o.get("time").and_then(|v| v.as_str()).and_then(parse_iso);
            if !s.is_empty() && s.time.is_some() {
                r.history.push(s);
            }
        }
        r.history.sort_by_key(|s| s.time);
    } else {
        let (mut s, _, _) = parse(&bytes);
        s.time = Some(Utc::now());
        if !s.is_empty() {
            r.history.push(s);
        }
    }
    if let Some(l) = r.history.last() {
        r.latest = l.clone();
    }
    let disconnected = std::env::var("DW_MYFXBOOK_STATE").map(|v| v == "disconnected").unwrap_or(false);
    r.state = Some(if disconnected { State::NotConnected } else if r.history.is_empty() { State::Error } else { State::Connected });
    if disconnected {
        r.latest = Snapshot::default();
        r.history.clear();
    }
    r.message = if r.history.is_empty() { "fixture has no symbols".into() } else { String::new() };
}

/// Recorded value of one symbol closest to time t (within tolerance), with the snapshot's time.
pub fn symbol_at(history: &[Snapshot], name: &str, t: DateTime<Utc>, tol_sec: i64) -> Option<(RetailSymbol, DateTime<Utc>)> {
    let lo = t - Duration::seconds(tol_sec);
    let start = history.partition_point(|s| s.time.map(|x| x < lo).unwrap_or(true));
    let mut best: Option<(&Snapshot, i64)> = None;
    for s in &history[start..] {
        let Some(st) = s.time else { continue };
        let dd = (st - t).num_seconds().abs();
        if st > t && dd > tol_sec {
            break;
        }
        if dd <= tol_sec && best.map(|b| dd < b.1).unwrap_or(true) && s.find(name).is_some() {
            best = Some((s, dd));
        }
    }
    best.and_then(|(s, _)| s.find(name).map(|x| (x.clone(), s.time.unwrap())))
}

// ------------------------------------------------------------------------------------------------ RPC views
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DayAgo {
    pub long_pct: Option<f64>,
    pub time: DateTime<Utc>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RetailView {
    pub state: State,
    pub message: String,
    pub fixture: bool,
    pub last_request: Option<DateTime<Utc>>,
    pub next_allowed: DateTime<Utc>,
    /// Time of the latest snapshot (None: no data).
    pub time: Option<DateTime<Utc>>,
    pub symbols: Vec<RetailSymbolOut>,
    /// The app's recordings in memory (last 60 days): how many, the first one's time.
    pub recordings: usize,
    pub first_recording: Option<DateTime<Utc>>,
    /// Per symbol: the recording closest to 24 h before the latest snapshot (± 3 h), for the 24 h change.
    pub day_ago: std::collections::BTreeMap<String, DayAgo>,
}

pub fn view() -> RetailView {
    let r = st().lock();
    let mut day_ago = std::collections::BTreeMap::new();
    if let Some(t) = r.latest.time {
        for s in &r.latest.symbols {
            if s.long_pct.is_none() {
                continue;
            }
            if let Some((old, when)) = symbol_at(&r.history, &s.name, t - Duration::hours(24), 3 * 3600) {
                day_ago.insert(s.name.clone(), DayAgo { long_pct: old.long_pct, time: when });
            }
        }
    }
    RetailView {
        state: r.state.unwrap_or(State::NotConnected),
        message: r.message.clone(),
        fixture: r.fixture,
        last_request: last_request(),
        next_allowed: next_allowed(),
        time: r.latest.time,
        symbols: r.latest.symbols.iter().map(RetailSymbolOut::from).collect(),
        recordings: r.history.len(),
        first_recording: r.history.first().and_then(|s| s.time).or(r.latest.time),
        day_ago,
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryPoint {
    pub time: DateTime<Utc>,
    pub symbol: RetailSymbol,
}

/// One symbol in every recording (oldest first).
pub fn history(name: &str) -> Vec<HistoryPoint> {
    let r = st().lock();
    r.history.iter().filter_map(|s| Some(HistoryPoint { time: s.time?, symbol: s.find(name)?.clone() })).collect()
}

/// The saved email (prefill of the login form).
pub fn email() -> String {
    if st().lock().fixture {
        return String::new();
    }
    settings::secret_value(K_EMAIL)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parse_fixture_and_groups() {
        crate::test_env();
        let body = include_bytes!("../../../../../src/positioning/testdata/myfxbook-outlook-fixture.json");
        let (s, err, se) = parse(body);
        assert!(err.is_empty() && !se);
        assert!(s.symbols.len() > 10);
        let e = s.find("EUR/USD").unwrap();
        assert_eq!(e.long_pct, Some(84.0));
        assert_eq!(e.total_positions, Some(41240.0));
        assert_eq!(e.display(), "EUR/USD");
        assert_eq!(e.group(), "FX");
        let g = |n: &str| RetailSymbol { name: n.into(), ..Default::default() }.group();
        assert_eq!(g("XAUUSD"), "Commodities");
        assert_eq!(g("BTCUSD"), "Crypto");
        assert_eq!(g("US30"), "Indices");
        assert_eq!(g("WTIUSD"), "Commodities");
        assert_eq!(g("ABCDEF"), "Other");
        let (_, err, se) = parse(br#"{"error":true,"message":"Invalid session."}"#);
        assert!(se && err == "Invalid session.");
        let (_, err, _) = parse(b"<html>");
        assert!(!err.is_empty());
        // strings with thousands separators
        let (s, _, _) = parse(br#"{"error":false,"symbols":[{"name":"eurusd","longPositions":"1,000","shortPositions":500}]}"#);
        assert_eq!(s.symbols[0].total_positions, Some(1500.0));
        assert_eq!(s.symbols[0].name, "EURUSD");
    }

    #[test]
    fn recordings_round_trip_and_symbol_at() {
        crate::test_env();
        let dir = std::env::temp_dir().join(format!("dw-retail-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let t0 = parse_iso("2026-11-01T10:00:00Z").unwrap();
        let mut lines = String::new();
        for k in 0..60 {
            let t = t0 + Duration::minutes(30 * k);
            let s = RetailSymbol { name: "EURUSD".into(), long_pct: Some(50.0 + k as f64), ..Default::default() };
            lines += &format!("{}\n", json!({"t": iso(t), "symbols": [s.to_record()]}));
        }
        std::fs::write(dir.join("outlook-2026-11.jsonl"), lines).unwrap();
        let h = read_recordings(&dir, t0 - Duration::days(1));
        assert_eq!(h.len(), 60);
        let (s, when) = symbol_at(&h, "EURUSD", t0 + Duration::hours(5), 3 * 3600).unwrap();
        assert_eq!(when, t0 + Duration::hours(5));
        assert_eq!(s.long_pct, Some(60.0));
        assert!(symbol_at(&h, "EURUSD", t0 - Duration::hours(10), 3 * 3600).is_none());
        assert!(symbol_at(&h, "GBPUSD", t0, 3 * 3600).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
