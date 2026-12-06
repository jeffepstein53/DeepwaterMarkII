//! Live AIS positions of large merchant ships (Geo tab), from AISStream.io's websocket.
//!
//!   source     wss://stream.aisstream.io/v0/stream, the user's key (Sources tab, settings key `keys.aisstream`); the
//!              subscription asks for the whole world and two message types: PositionReport (class A position, every few
//!              seconds under way) and ShipStaticData (type, size, destination, every 6 minutes).
//!   on demand  the socket opens on the first `geo.ships` call and closes 60 s after the last one: the page polls while
//!              it is visible, so a hidden page or a minimised window streams nothing. What was received stays in
//!              memory (a ship seen once keeps its type), and the next visit starts from it.
//!   kinds      AIS ship types 70–79 are cargo ships (container ships and bulk carriers alike: AIS does not tell them
//!              apart), 80–89 tankers. A ship is classified once its static data has arrived; until then it is counted
//!              but not drawn. Length = AIS dimensions A + B.
//!   memory     positions older than 3 hours are not returned; ships silent for 6 hours are dropped.
//!   coverage   AISStream relays terrestrial receivers: ships far out at sea are out of range and show their last
//!              position with its age.
use dw_core::{settings, sources, Registry};
use futures::{SinkExt, StreamExt};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;

pub const SOURCE_ID: &str = "aisstream";
pub const HOST: &str = "stream.aisstream.io";
const URL: &str = "wss://stream.aisstream.io/v0/stream";
/// The socket closes when no `geo.ships` call came for this long.
const IDLE_MS: i64 = 60_000;
/// Positions older than this are not returned.
const SHOW_MS: i64 = 3 * 3600 * 1000;
/// Ships silent for this long are dropped from memory.
const KEEP_MS: i64 = 6 * 3600 * 1000;
/// At most this many ships in one answer (the longest first).
const MAX_SHIPS: usize = 6000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Cargo,
    Tanker,
}

impl Kind {
    /// AIS "type of ship and cargo": 70–79 cargo, 80–89 tanker (ITU-R M.1371).
    pub fn from_ais(t: u64) -> Option<Kind> {
        match t {
            70..=79 => Some(Kind::Cargo),
            80..=89 => Some(Kind::Tanker),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Feed {
    /// Not asked for (or not since a minute).
    #[default]
    Idle,
    /// No key in the Sources tab.
    NoKey,
    /// Switched off in the Sources tab.
    Disabled,
    Connecting,
    Open,
    /// The last attempt failed (see `error`); it tries again.
    Error,
}

#[derive(Clone, Debug, Default)]
struct Vessel {
    lat: f64,
    lon: f64,
    sog: Option<f64>,
    cog: Option<f64>,
    pos_ms: i64,
    name: String,
    /// None until the static data came, or for a ship of another type.
    kind: Option<Kind>,
    has_static: bool,
    len: Option<u32>,
    dest: String,
    seen_ms: i64,
}

#[derive(Default)]
struct State {
    vessels: HashMap<u64, Vessel>,
    feed: Feed,
    error: String,
    wanted_ms: i64,
    running: bool,
    messages: u64,
}

fn state() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(State::default()))
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// AIS writes "not available" as 91° / 181°, a speed of 102.3 and a course of 360.
fn valid_position(lat: f64, lon: f64) -> bool {
    lat.is_finite() && lon.is_finite() && lat.abs() <= 90.0 && lon.abs() <= 180.0 && !(lat == 0.0 && lon == 0.0)
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").trim().trim_end_matches('@').trim().to_string()
}

/// One message of the stream. Err(text) when the server reports an error (a refused key): it closes the socket after.
#[cfg(test)]
fn on_message(st: &mut State, body: &str, now: i64) -> Result<(), String> {
    let Ok(v) = serde_json::from_str::<Value>(body) else { return Ok(()) };
    on_value(st, &v, now)
}

/// [`on_message`] once parsed: the stream parses outside the state's lock (a world-wide stream sends hundreds a second,
/// and `geo.ships` reads that state).
fn on_value(st: &mut State, v: &Value, now: i64) -> Result<(), String> {
    if let Some(e) = v.get("error").and_then(|e| e.as_str()) {
        return Err(e.to_string());
    }
    let Some(mmsi) = v["MetaData"]["MMSI"].as_u64() else { return Ok(()) };
    st.messages += 1;
    match v["MessageType"].as_str() {
        Some("PositionReport") => {
            let p = &v["Message"]["PositionReport"];
            let (Some(lat), Some(lon)) = (p["Latitude"].as_f64(), p["Longitude"].as_f64()) else { return Ok(()) };
            if !valid_position(lat, lon) {
                return Ok(());
            }
            let s = st.vessels.entry(mmsi).or_default();
            s.lat = lat;
            s.lon = lon;
            s.sog = p["Sog"].as_f64().filter(|x| (0.0..102.2).contains(x));
            s.cog = p["Cog"].as_f64().filter(|x| (0.0..360.0).contains(x));
            s.pos_ms = now;
            s.seen_ms = now;
            if s.name.is_empty() {
                s.name = text(&v["MetaData"]["ShipName"]);
            }
        }
        Some("ShipStaticData") => {
            let d = &v["Message"]["ShipStaticData"];
            let s = st.vessels.entry(mmsi).or_default();
            s.has_static = true;
            s.kind = d["Type"].as_u64().and_then(Kind::from_ais);
            let a = d["Dimension"]["A"].as_u64().unwrap_or(0);
            let b = d["Dimension"]["B"].as_u64().unwrap_or(0);
            // A and B are 9-bit fields: 511 means "511 m or more", 0 means unknown
            s.len = (a > 0 && b > 0 && a < 511 && b < 511).then(|| (a + b) as u32);
            let name = text(&d["Name"]);
            if !name.is_empty() {
                s.name = name;
            }
            s.dest = text(&d["Destination"]);
            s.seen_ms = now;
        }
        _ => {}
    }
    Ok(())
}

fn prune(st: &mut State, now: i64) {
    st.vessels.retain(|_, s| now - s.seen_ms < KEEP_MS);
}

#[derive(Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ShipsArgs {
    /// Ships shorter than this (metres) are left out; ships of unknown length are kept when it is 0.
    pub min_length: u32,
    pub kinds: Vec<Kind>,
}
impl Default for ShipsArgs {
    fn default() -> Self {
        ShipsArgs { min_length: 0, kinds: vec![Kind::Cargo, Kind::Tanker] }
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ShipView {
    pub mmsi: u64,
    pub name: String,
    pub kind: Kind,
    pub lat: f64,
    pub lon: f64,
    pub sog: Option<f64>,
    pub cog: Option<f64>,
    pub length: Option<u32>,
    pub destination: String,
    pub age_s: i64,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ShipsView {
    pub feed: Feed,
    pub error: String,
    pub has_key: bool,
    /// Ships with a position (any type).
    pub tracked: usize,
    /// Ships whose type is known.
    pub classified: usize,
    pub cargo: usize,
    pub tankers: usize,
    pub messages: u64,
    pub ships: Vec<ShipView>,
}

fn view(st: &State, a: &ShipsArgs, now: i64, has_key: bool) -> ShipsView {
    // the ships kept are picked first (length, MMSI: no copy), and only the MAX_SHIPS drawn are copied out
    let mut picked: Vec<(u32, u64)> = vec![];
    let (mut tracked, mut classified, mut cargo, mut tankers) = (0, 0, 0, 0);
    for (&mmsi, s) in &st.vessels {
        let positioned = s.pos_ms > 0 && now - s.pos_ms < SHOW_MS;
        if positioned {
            tracked += 1;
            if s.has_static {
                classified += 1;
            }
        }
        let Some(kind) = s.kind else { continue };
        if !positioned {
            continue;
        }
        match kind {
            Kind::Cargo => cargo += 1,
            Kind::Tanker => tankers += 1,
        }
        if !a.kinds.contains(&kind) || (a.min_length > 0 && s.len.is_none_or(|l| l < a.min_length)) {
            continue;
        }
        picked.push((s.len.unwrap_or(0), mmsi));
    }
    picked.sort_unstable_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    picked.truncate(MAX_SHIPS);
    let ships: Vec<ShipView> = picked
        .iter()
        .filter_map(|(_, mmsi)| {
            let s = st.vessels.get(mmsi)?;
            Some(ShipView {
                mmsi: *mmsi, name: s.name.clone(), kind: s.kind?, lat: s.lat, lon: s.lon, sog: s.sog, cog: s.cog, length: s.len,
                destination: s.dest.clone(), age_s: (now - s.pos_ms) / 1000,
            })
        })
        .collect();
    ShipsView { feed: st.feed, error: st.error.clone(), has_key, tracked, classified, cargo, tankers, messages: st.messages, ships }
}

/// The ships to draw; also keeps the stream open (or opens it) for another minute.
pub fn ships(a: &ShipsArgs) -> ShipsView {
    let now = now_ms();
    let has_key = !settings::api_key(SOURCE_ID).is_empty();
    let mut st = state().lock();
    st.wanted_ms = now;
    if !st.running {
        if let Ok(rt) = tokio::runtime::Handle::try_current() {
            st.running = true;
            rt.spawn(run());
        }
    }
    let mut v = view(&st, a, now, has_key);
    // say at once what the loop is about to find
    if v.feed == Feed::Idle {
        v.feed = if !has_key { Feed::NoKey } else if sources::is_disabled(SOURCE_ID) { Feed::Disabled } else { Feed::Connecting };
    }
    v
}

fn set_feed(feed: Feed, error: &str) {
    let mut st = state().lock();
    st.feed = feed;
    st.error = error.to_string();
}

/// Whether the page stopped asking: then the loop ends (and says so under the lock, so a new call starts another).
fn idle_stop() -> bool {
    let mut st = state().lock();
    if now_ms() - st.wanted_ms > IDLE_MS {
        st.running = false;
        st.feed = Feed::Idle;
        st.error.clear();
        return true;
    }
    false
}

async fn run() {
    let mut fails = 0u32;
    loop {
        if idle_stop() {
            return;
        }
        let key = settings::api_key(SOURCE_ID);
        if key.is_empty() {
            set_feed(Feed::NoKey, "");
            tokio::time::sleep(Duration::from_secs(5)).await;
            continue;
        }
        if sources::is_disabled(SOURCE_ID) {
            set_feed(Feed::Disabled, "");
            tokio::time::sleep(Duration::from_secs(5)).await;
            continue;
        }
        // after a failure the error stays on show while it tries again
        if fails == 0 {
            set_feed(Feed::Connecting, "");
        }
        match session(&key).await {
            Ok(()) => fails = 0,
            Err(e) => {
                fails += 1;
                sources::record_result(HOST, false, &e);
                set_feed(Feed::Error, &e);
                log::warn!("[geo] AISStream: {e}");
            }
        }
        // back off 2 s, 4 s … 60 s while it fails; still stop when the page stops asking
        let wait = 60_000u64.min(1000u64 << fails.clamp(1, 6));
        let until = now_ms() + wait as i64;
        while now_ms() < until {
            if idle_stop() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(1000)).await;
        }
    }
}

/// One connection, until it drops, the server refuses it, or the page stops asking (Ok).
async fn session(key: &str) -> Result<(), String> {
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    let mut req = URL.into_client_request().map_err(|e| e.to_string())?;
    if let Ok(v) = dw_core::net::USER_AGENT.parse() {
        req.headers_mut().insert("User-Agent", v);
    }
    let (ws, _) = match tokio::time::timeout(Duration::from_secs(15), tokio_tungstenite::connect_async(req)).await {
        Ok(Ok(c)) => c,
        Ok(Err(e)) => return Err(format!("connection failed: {e}")),
        Err(_) => return Err("connection timed out".into()),
    };
    let (mut tx, mut rx) = ws.split();
    // the subscription must arrive within 3 s of the connection
    let sub = json!({ "APIKey": key, "BoundingBoxes": [[[-90.0, -180.0], [90.0, 180.0]]],
        "FilterMessageTypes": ["PositionReport", "ShipStaticData"] });
    tx.send(Message::Text(sub.to_string().into())).await.map_err(|e| format!("subscription failed: {e}"))?;
    let mut ok_recorded = false;
    let mut tick = tokio::time::interval(Duration::from_secs(5));
    let mut last_prune = now_ms();
    loop {
        tokio::select! {
            m = rx.next() => {
                let body = match m {
                    Some(Ok(Message::Text(t))) => t.to_string(),
                    Some(Ok(Message::Binary(b))) => String::from_utf8_lossy(&b).into_owned(),
                    Some(Ok(Message::Ping(d))) => { let _ = tx.send(Message::Pong(d)).await; continue }
                    Some(Ok(Message::Close(_))) if !ok_recorded => return Err(refused()),
                    Some(Ok(Message::Close(f))) => {
                        let why = f.map(|f| f.reason.to_string()).unwrap_or_default();
                        return Err(if why.is_empty() { "closed by the server".into() } else { format!("closed by the server: {why}") });
                    }
                    Some(Err(_)) | None if !ok_recorded => return Err(refused()),
                    Some(Err(e)) => return Err(format!("connection lost: {e}")),
                    None => return Err("connection lost".into()),
                    _ => continue,
                };
                let r = match serde_json::from_str::<Value>(&body) {
                    Ok(v) => { let mut st = state().lock(); on_value(&mut st, &v, now_ms()) }
                    Err(_) => Ok(()),
                };
                match r {
                    Err(e) => return Err(format!("AISStream: {e}")),
                    Ok(()) if !ok_recorded => { ok_recorded = true; set_feed(Feed::Open, ""); sources::record_result(HOST, true, "") }
                    Ok(()) => {}
                }
            }
            _ = tick.tick() => {
                let now = now_ms();
                if now - last_prune > 60_000 {
                    last_prune = now;
                    prune(&mut state().lock(), now);
                }
                if now - state().lock().wanted_ms > IDLE_MS {
                    let _ = tx.send(Message::Close(None)).await;
                    return Ok(());
                }
            }
        }
    }
}

/// AISStream drops the connection of a key it refuses without a word.
fn refused() -> String {
    dw_core::i18n::tr("geo", "the server closed the connection before sending any data: check the key in Sources")
}

pub fn register(r: &mut Registry) {
    r.source(sources::Source {
        id: SOURCE_ID.into(),
        publisher: "AISStream.io (live AIS ship positions)".into(),
        hosts: vec![HOST.into()],
        access: sources::Access::Key,
        pace_ms: 1000,
        data: "Live AIS positions and static data (type, size, destination) of cargo ships and tankers, worldwide; \
               streamed only while Geo is on screen"
            .into(),
        terms: "Free API with the user's own key (sign in at aisstream.io with GitHub), aisstream.io terms of use; \
                settings key keys.aisstream"
            .into(),
        pages: vec!["geo/geo".into()],
        key_name: SOURCE_ID.into(),
        ..Default::default()
    });
    r.method("geo.ships", |a: ShipsArgs| async move { Ok(ships(&a)) });
}

#[cfg(test)]
mod tests {
    use super::*;

    const POS: &str = r#"{"MessageType":"PositionReport","MetaData":{"MMSI":636019825,"ShipName":"MSC TEST    ","latitude":1.2,"longitude":103.8,"time_utc":"2026-12-04 10:00:00 +0000 UTC"},
        "Message":{"PositionReport":{"Cog":271.5,"Latitude":1.2,"Longitude":103.8,"Sog":14.2,"TrueHeading":270,"UserID":636019825}}}"#;
    const STATIC: &str = r#"{"MessageType":"ShipStaticData","MetaData":{"MMSI":636019825,"ShipName":"MSC TEST"},
        "Message":{"ShipStaticData":{"Type":71,"Dimension":{"A":300,"B":99,"C":30,"D":31},"Destination":"ROTTERDAM@@@@","Name":"MSC TEST@@@@"}}}"#;

    fn args(min_length: u32, kinds: Vec<Kind>) -> ShipsArgs {
        ShipsArgs { min_length, kinds }
    }

    #[test]
    fn ais_types_map_to_kinds() {
        assert_eq!(Kind::from_ais(70), Some(Kind::Cargo));
        assert_eq!(Kind::from_ais(79), Some(Kind::Cargo));
        assert_eq!(Kind::from_ais(80), Some(Kind::Tanker));
        assert_eq!(Kind::from_ais(89), Some(Kind::Tanker));
        assert_eq!(Kind::from_ais(60), None);
        assert_eq!(Kind::from_ais(90), None);
    }

    #[test]
    fn a_ship_is_drawn_once_its_static_data_came() {
        let mut st = State::default();
        let now = 1_000_000_000;
        on_message(&mut st, POS, now).unwrap();
        let v = view(&st, &ShipsArgs::default(), now, true);
        assert_eq!((v.tracked, v.classified, v.ships.len()), (1, 0, 0));
        on_message(&mut st, STATIC, now + 1000).unwrap();
        let v = view(&st, &ShipsArgs::default(), now + 1000, true);
        assert_eq!((v.tracked, v.classified, v.cargo, v.tankers), (1, 1, 1, 0));
        let s = &v.ships[0];
        assert_eq!(s.name, "MSC TEST");
        assert_eq!(s.destination, "ROTTERDAM");
        assert_eq!(s.length, Some(399));
        assert_eq!(s.kind, Kind::Cargo);
        assert_eq!(s.sog, Some(14.2));
        assert_eq!(s.cog, Some(271.5));
        assert_eq!(st.messages, 2);
    }

    #[test]
    fn filters_by_kind_and_length() {
        let mut st = State::default();
        let now = 1_000_000_000;
        on_message(&mut st, POS, now).unwrap();
        on_message(&mut st, STATIC, now).unwrap();
        assert_eq!(view(&st, &args(0, vec![Kind::Tanker]), now, true).ships.len(), 0);
        assert_eq!(view(&st, &args(400, vec![Kind::Cargo]), now, true).ships.len(), 0);
        assert_eq!(view(&st, &args(300, vec![Kind::Cargo]), now, true).ships.len(), 1);
    }

    #[test]
    fn old_positions_are_hidden_then_dropped() {
        let mut st = State::default();
        let now = 1_000_000_000;
        on_message(&mut st, POS, now).unwrap();
        on_message(&mut st, STATIC, now).unwrap();
        assert_eq!(view(&st, &ShipsArgs::default(), now + SHOW_MS + 1, true).ships.len(), 0);
        prune(&mut st, now + KEEP_MS - 1);
        assert_eq!(st.vessels.len(), 1);
        prune(&mut st, now + KEEP_MS);
        assert!(st.vessels.is_empty());
    }

    #[test]
    fn unavailable_values_are_ignored() {
        let mut st = State::default();
        let bad = POS.replace("\"Latitude\":1.2", "\"Latitude\":91").replace("\"Sog\":14.2", "\"Sog\":102.3");
        on_message(&mut st, &bad, 1).unwrap();
        assert!(st.vessels.is_empty());
        let slow = POS.replace("\"Sog\":14.2", "\"Sog\":102.3").replace("\"Cog\":271.5", "\"Cog\":360");
        on_message(&mut st, &slow, 1).unwrap();
        let s = st.vessels.values().next().unwrap();
        assert_eq!((s.sog, s.cog), (None, None));
    }

    #[test]
    fn unknown_length_and_server_errors() {
        let mut st = State::default();
        on_message(&mut st, POS, 1).unwrap();
        on_message(&mut st, &STATIC.replace("\"A\":300", "\"A\":0"), 1).unwrap();
        assert_eq!(st.vessels.values().next().unwrap().len, None);
        assert_eq!(view(&st, &args(0, vec![Kind::Cargo]), 1, true).ships.len(), 1);
        assert_eq!(view(&st, &args(200, vec![Kind::Cargo]), 1, true).ships.len(), 0);
        assert_eq!(on_message(&mut st, r#"{"error":"Api Key Is Not Valid"}"#, 1), Err("Api Key Is Not Valid".into()));
    }
}
