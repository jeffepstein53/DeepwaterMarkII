//! Industrial activity seen from space (Economy › Activity): the nitrogen dioxide (NO2) over the main industrial regions,
//! day by day, from the TROPOMI instrument of ESA's Sentinel-5P, read through the Copernicus Data Space Ecosystem's
//! Sentinel Hub Statistical API (the mean of each region's box, computed on Copernicus's side).
//!
//!   why    NO2 comes from burning fuel (power plants, factories, trucks) and lives a few hours: its column over an
//!          industrial region follows the region's activity day by day, weeks before the official figures. Banque de
//!          France WP 847 (2021): it nowcasts industrial production better than the PMIs and flags turning points ~2.5
//!          months ahead; ECB WP 3198 (2026): it improves oil-demand nowcasts (most for China).
//!   read   Weather and season move NO2 as much as activity (winter doubles it, wind and rain sweep it away) and
//!          emissions controls lower it year after year: compare a 28-day mean with the same 28 days a year earlier,
//!          never levels across seasons. Cloudy or snowy days have no reading (their coverage is kept).
//!   key    the user's own free OAuth client of the Copernicus Data Space (Sentinel Hub dashboard › User settings ›
//!          OAuth clients), pasted in Sources as "<client id>:<client secret>" (settings key `keys.copernicus`); a token
//!          is asked with it (client credentials) and kept until shortly before it expires. Free quota: 10,000
//!          requests and 10,000 processing units a month; a region's day costs ~0.01 unit.
//!   data   band NO2 of `sentinel-5p-l2` (tropospheric column, mol/m², shown in µmol/m²), pixels of quality ≥ 75 %
//!          (Sentinel Hub's default), at 0.05° (~5 km, the instrument's own size). The near-real-time product (NRTI)
//!          comes within hours, replaced by the offline one (OFFL) a few days later: the last 10 days are read again.
//!   store  `<cache>/economy/no2.json`: every day since 2019-01-01 the first time (a year per request), then from 10
//!          days before each region's last day, at most every 6 hours.
//!
//! Method `activity.no2` (typed wrapper in ui/api/activity.ts).
use anyhow::{anyhow, bail};
use chrono::{Duration, NaiveDate, Utc};
use dw_core::{net, settings, sources, Registry};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

pub const SOURCE_ID: &str = "copernicus";
pub const AUTH_HOST: &str = "identity.dataspace.copernicus.eu";
pub const SH_HOST: &str = "sh.dataspace.copernicus.eu";
const TOKEN_URL: &str = "https://identity.dataspace.copernicus.eu/auth/realms/CDSE/protocol/openid-connect/token";
const STATS_URL: &str = "https://sh.dataspace.copernicus.eu/statistics/v1";
const FIRST_DAY: &str = "2019-01-01";
const REFRESH_MS: i64 = 6 * 3600 * 1000;
const OVERLAP_DAYS: i64 = 10;
/// Days per request.
const CHUNK_DAYS: i64 = 365;
const RES_DEG: f64 = 0.05;
/// mol/m² → µmol/m²
const MICRO: f64 = 1e6;
/// A day counts when at least this share of its region was seen.
const MIN_COVER: f64 = 0.2;
const WINDOW: i64 = 28;
const STORE: &str = "no2.json";

/// An industrial region: a box [west, south, east, north] in degrees.
pub struct Region {
    pub id: &'static str,
    pub name: &'static str,
    /// cn, in, em (other emerging), dm (advanced)
    pub group: &'static str,
    pub country: &'static str,
    pub bbox: [f64; 4],
}

/// The regions: the main industrial clusters of China, India, other emerging and advanced economies (boxes drawn by
/// Deepwater around each cluster's cities, power plants and steel works).
pub const REGIONS: &[Region] = &[
    Region { id: "cn-jjj", name: "Beijing–Tianjin–Hebei", group: "cn", country: "CN", bbox: [114.0, 36.5, 119.5, 40.5] },
    Region { id: "cn-sd", name: "Shandong", group: "cn", country: "CN", bbox: [115.5, 34.5, 122.0, 38.0] },
    Region { id: "cn-yrd", name: "Yangtze River Delta", group: "cn", country: "CN", bbox: [118.0, 29.5, 122.0, 33.0] },
    Region { id: "cn-prd", name: "Pearl River Delta", group: "cn", country: "CN", bbox: [112.5, 21.8, 114.6, 23.8] },
    Region { id: "cn-hen", name: "Henan", group: "cn", country: "CN", bbox: [112.0, 33.5, 115.5, 35.5] },
    Region { id: "cn-sx", name: "Shanxi", group: "cn", country: "CN", bbox: [111.0, 35.0, 114.0, 38.5] },
    Region { id: "cn-scq", name: "Chengdu–Chongqing", group: "cn", country: "CN", bbox: [103.5, 29.0, 107.0, 31.5] },
    Region { id: "cn-wh", name: "Wuhan", group: "cn", country: "CN", bbox: [113.5, 30.0, 115.5, 31.2] },
    Region { id: "in-ncr", name: "Delhi NCR", group: "in", country: "IN", bbox: [76.5, 28.0, 78.0, 29.2] },
    Region { id: "in-mum", name: "Mumbai–Pune", group: "in", country: "IN", bbox: [72.7, 18.3, 74.2, 19.4] },
    Region { id: "in-ej", name: "Odisha–Jharkhand", group: "in", country: "IN", bbox: [84.0, 21.0, 87.0, 23.5] },
    Region { id: "tr-mar", name: "Marmara (Istanbul–Kocaeli–Bursa)", group: "em", country: "TR", bbox: [28.0, 39.9, 30.5, 41.3] },
    Region { id: "mx-cen", name: "Mexico City–Bajío", group: "em", country: "MX", bbox: [-101.5, 19.0, -98.5, 21.0] },
    Region { id: "br-sp", name: "São Paulo", group: "em", country: "BR", bbox: [-47.5, -24.1, -45.8, -23.2] },
    Region { id: "za-hv", name: "Highveld (Gauteng–Mpumalanga)", group: "em", country: "ZA", bbox: [27.8, -27.0, 30.2, -25.5] },
    Region { id: "id-jkt", name: "Jakarta", group: "em", country: "ID", bbox: [106.4, -6.6, 107.3, -5.9] },
    Region { id: "us-mw", name: "US Midwest (Chicago–Detroit)", group: "dm", country: "US", bbox: [-88.5, 41.0, -82.5, 43.0] },
    Region { id: "us-hou", name: "Houston", group: "dm", country: "US", bbox: [-96.0, 29.2, -94.5, 30.2] },
    Region { id: "de-rr", name: "Rhine–Ruhr", group: "dm", country: "DE", bbox: [6.2, 50.7, 7.8, 51.8] },
    Region { id: "it-po", name: "Po Valley", group: "dm", country: "IT", bbox: [8.5, 44.8, 12.5, 45.8] },
    Region { id: "kr-sel", name: "Seoul–Incheon", group: "dm", country: "KR", bbox: [126.5, 37.2, 127.4, 37.8] },
    Region { id: "jp-tky", name: "Tokyo", group: "dm", country: "JP", bbox: [139.3, 35.3, 140.2, 35.9] },
];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct RegionStore {
    fetched_ms: i64,
    /// The last day read (inclusive), even when it had no reading.
    through: String,
    /// day → [mean NO2 µmol/m², share of the box seen]
    days: BTreeMap<String, [f32; 2]>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Store {
    regions: BTreeMap<String, RegionStore>,
}

fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

fn store_path() -> std::path::PathBuf {
    dw_core::paths::cache("economy").join(STORE)
}

fn mem() -> &'static Mutex<Option<Arc<Store>>> {
    static M: OnceLock<Mutex<Option<Arc<Store>>>> = OnceLock::new();
    M.get_or_init(Default::default)
}

fn gate() -> &'static tokio::sync::Mutex<()> {
    static G: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    G.get_or_init(Default::default)
}

fn day(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

fn parse_day(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s.get(..10)?, "%Y-%m-%d").ok()
}

// ------------------------------------------------------------------------------------------------ the key and token
/// The client id and secret of a key "<id>:<secret>" (or the two separated by spaces).
pub fn split_key(key: &str) -> Option<(String, String)> {
    let k = key.trim();
    let (id, secret) = k.split_once(':').or_else(|| k.split_once(char::is_whitespace))?;
    let (id, secret) = (id.trim(), secret.trim());
    (!id.is_empty() && !secret.is_empty()).then(|| (id.to_string(), secret.to_string()))
}

/// The token in hand: (the key it was asked with, the token, when it stops being used, ms).
fn token_slot() -> &'static Mutex<Option<(String, String, i64)>> {
    static T: OnceLock<Mutex<Option<(String, String, i64)>>> = OnceLock::new();
    T.get_or_init(Default::default)
}

fn form(pairs: &[(&str, &str)]) -> String {
    let mut q = url::form_urlencoded::Serializer::new(String::new());
    for (k, v) in pairs {
        q.append_pair(k, v);
    }
    q.finish()
}

async fn token(key: &str) -> anyhow::Result<String> {
    if let Some((k, t, until)) = token_slot().lock().clone() {
        if k == key && now_ms() < until {
            return Ok(t);
        }
    }
    let Some((id, secret)) = split_key(key) else {
        bail!("{}", dw_core::i18n::tr("economy", "The Copernicus key must be the client ID and the client secret, as <client id>:<client secret>"));
    };
    let body = form(&[("grant_type", "client_credentials"), ("client_id", &id), ("client_secret", &secret)]);
    let rep = net::fetch(
        net::Request::post(TOKEN_URL, body.into_bytes())
            .header("Content-Type", "application/x-www-form-urlencoded")
            .no_store()
            .stale_on_error(false)
            .timeout_ms(30_000),
    )
    .await;
    if matches!(rep.status, 400 | 401 | 403) {
        bail!("{}", dw_core::i18n::tr("economy", "Copernicus refused the client ID and secret: check them in Sources"));
    }
    if !rep.ok() {
        bail!("Copernicus: {}", rep.describe());
    }
    let v: Value = serde_json::from_slice(&rep.body).map_err(|_| anyhow!("Copernicus sent a token that is not JSON"))?;
    let t = v["access_token"].as_str().filter(|s| !s.is_empty()).ok_or_else(|| anyhow!("Copernicus sent no token"))?.to_string();
    // kept until a minute before it expires (Copernicus gives 10 minutes)
    let life = v["expires_in"].as_i64().unwrap_or(300).clamp(60, 3600);
    *token_slot().lock() = Some((key.to_string(), t.clone(), now_ms() + (life - 60) * 1000));
    Ok(t)
}

// ------------------------------------------------------------------------------------------------ the statistics
const EVALSCRIPT: &str = "//VERSION=3
function setup() {
  return { input: [{ bands: [\"NO2\", \"dataMask\"] }], output: [{ id: \"no2\", bands: 1, sampleType: \"FLOAT32\" }, { id: \"dataMask\", bands: 1 }] }
}
function evaluatePixel(s) {
  return { no2: [s.NO2], dataMask: [s.dataMask] }
}";

/// The Statistical API request of one region's daily means over [from, to) (days).
pub fn stats_body(bbox: [f64; 4], from: NaiveDate, to: NaiveDate) -> Value {
    json!({
        "input": {
            "bounds": { "bbox": bbox, "properties": { "crs": "http://www.opengis.net/def/crs/EPSG/0/4326" } },
            "data": [{ "type": "sentinel-5p-l2", "dataFilter": { "mosaickingOrder": "mostRecent" }, "processing": { "minQa": 75 } }]
        },
        "aggregation": {
            "timeRange": { "from": format!("{}T00:00:00Z", day(from)), "to": format!("{}T00:00:00Z", day(to)) },
            "aggregationInterval": { "of": "P1D" },
            "lastIntervalBehavior": "SHORTEN",
            "evalscript": EVALSCRIPT,
            "resx": RES_DEG,
            "resy": RES_DEG
        }
    })
}

fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
    .filter(|x| x.is_finite())
}

/// Each day's (mean µmol/m², share seen) from a Statistical API answer; a day with nothing seen is left out.
pub fn parse_stats(v: &Value) -> anyhow::Result<Vec<(String, [f32; 2])>> {
    if let Some(e) = v.get("error") {
        bail!("Copernicus: {}", e["message"].as_str().or(e.as_str()).unwrap_or("error"));
    }
    let Some(data) = v["data"].as_array() else { bail!("Copernicus sent no statistics") };
    let mut out = vec![];
    for d in data {
        let Some(date) = d["interval"]["from"].as_str().and_then(|s| s.get(..10)) else { continue };
        let st = &d["outputs"]["no2"]["bands"]["B0"]["stats"];
        let (Some(mean), Some(n)) = (number(&st["mean"]), number(&st["sampleCount"])) else { continue };
        let nodata = number(&st["noDataCount"]).unwrap_or(0.0);
        if n <= 0.0 || nodata >= n {
            continue;
        }
        out.push((date.to_string(), [(mean * MICRO) as f32, ((n - nodata) / n) as f32]));
    }
    Ok(out)
}

async fn fetch_chunk(token: &str, bbox: [f64; 4], from: NaiveDate, to: NaiveDate) -> anyhow::Result<Vec<(String, [f32; 2])>> {
    let rep = net::fetch(
        net::Request::post(STATS_URL, serde_json::to_vec(&stats_body(bbox, from, to))?)
            .header("Authorization", &format!("Bearer {token}"))
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .no_store()
            .stale_on_error(false)
            .timeout_ms(120_000),
    )
    .await;
    match rep.status {
        401 | 403 => {
            *token_slot().lock() = None;
            bail!("{}", dw_core::i18n::tr("economy", "Copernicus refused the request: check the OAuth client in Sources"));
        }
        429 => bail!("{}", dw_core::i18n::tr("economy", "The Copernicus quota or request limit is reached: try again later")),
        _ => {}
    }
    if !rep.ok() {
        let detail = serde_json::from_slice::<Value>(&rep.body).ok().and_then(|v| v["error"]["message"].as_str().map(String::from));
        bail!("Copernicus: {}{}", rep.describe(), detail.map(|d| format!(" ({d})")).unwrap_or_default());
    }
    parse_stats(&serde_json::from_slice(&rep.body).map_err(|_| anyhow!("Copernicus sent statistics that are not JSON"))?)
}

/// The days still to read for a region: [from, to) with `to` today (today is not over).
fn to_read(r: &RegionStore, today: NaiveDate) -> Option<(NaiveDate, NaiveDate)> {
    let first = parse_day(FIRST_DAY)?;
    let from = parse_day(&r.through).map(|d| d - Duration::days(OVERLAP_DAYS - 1)).unwrap_or(first).max(first);
    (from < today).then_some((from, today))
}

/// Reads a region's missing days a chunk at a time. A failed chunk stops the reading but keeps the chunks already read
/// (`through` is the last good chunk's last day, `fetched_ms` is left as it was so the region stays stale): the next
/// call resumes from there instead of reading again from 2019 and spending the Copernicus quota twice.
async fn fetch_region(key: &str, reg: &Region, mut r: RegionStore, today: NaiveDate) -> (RegionStore, Option<anyhow::Error>) {
    let Some((from, to)) = to_read(&r, today) else { return (r, None) };
    let mut a = from;
    while a < to {
        let b = (a + Duration::days(CHUNK_DAYS)).min(to);
        let days = match token(key).await {
            Ok(t) => fetch_chunk(&t, reg.bbox, a, b).await,
            Err(e) => Err(e),
        };
        let days = match days {
            Ok(days) => days,
            Err(e) => return (r, Some(e)),
        };
        // the days read again are replaced (a near-real-time reading becomes the offline one, or none)
        let (sa, sb) = (day(a), day(b));
        r.days.retain(|d, _| d.as_str() < sa.as_str() || d.as_str() >= sb.as_str());
        r.days.extend(days);
        r.through = day(b - Duration::days(1));
        a = b;
    }
    r.fetched_ms = now_ms();
    (r, None)
}

async fn refreshed(key: &str) -> anyhow::Result<(Arc<Store>, String)> {
    let _g = gate().lock().await;
    let mut cur = mem().lock().clone();
    if cur.is_none() {
        let read = tokio::task::spawn_blocking(|| std::fs::read(store_path()).ok().and_then(|b| serde_json::from_slice::<Store>(&b).ok())).await?;
        cur = Some(Arc::new(read.unwrap_or_default()));
    }
    let cur = cur.unwrap_or_default();
    let now = now_ms();
    let today = Utc::now().date_naive();
    let stale: Vec<&Region> = REGIONS.iter().filter(|g| cur.regions.get(g.id).is_none_or(|r| now - r.fetched_ms >= REFRESH_MS)).collect();
    if stale.is_empty() {
        *mem().lock() = Some(cur.clone());
        return Ok((cur, String::new()));
    }
    // one token for all the regions (Copernicus rate-limits token requests); a refused key stops here (the stored days
    // are still shown)
    if let Err(e) = token(key).await {
        if cur.regions.is_empty() {
            return Err(e);
        }
        *mem().lock() = Some(cur.clone());
        return Ok((cur, format!("{e:#}")));
    }
    let jobs = stale.into_iter().map(|g| {
        let r = cur.regions.get(g.id).cloned().unwrap_or_default();
        async move { (g.id, fetch_region(key, g, r, today).await) }
    });
    let mut st = (*cur).clone();
    let mut failed = vec![];
    let mut changed = false;
    for (id, (r, err)) in futures::future::join_all(jobs).await {
        let before = cur.regions.get(id).map_or("", |r| r.through.as_str());
        if let Some(e) = err {
            log::warn!("[economy] NO2 {id}: {e:#}");
            failed.push(format!("{e:#}"));
            // the chunks read before the failure are kept (and saved) all the same
            if r.through == before {
                continue;
            }
        }
        st.regions.insert(id.to_string(), r);
        changed = true;
    }
    let st = Arc::new(st);
    if changed {
        let bytes = serde_json::to_vec(&*st)?;
        tokio::task::spawn_blocking(move || dw_core::paths::write_atomic(&store_path(), &bytes)).await??;
    }
    *mem().lock() = Some(st.clone());
    failed.dedup();
    Ok((st, failed.first().cloned().unwrap_or_default()))
}

// ------------------------------------------------------------------------------------------------ the view
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct No2Args {
    /// First day of the series ("YYYY-MM-DD"); empty: three years back.
    pub from: String,
}

#[derive(Serialize, Debug, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Ok,
    /// No OAuth client in Sources.
    NoKey,
    /// Switched off in Sources.
    Disabled,
    Error,
}

#[derive(Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct RegionView {
    pub id: String,
    pub name: String,
    pub group: String,
    pub country: String,
    pub bbox: [f64; 4],
    /// The last day with a reading.
    pub last: String,
    /// The mean of the last 28 days' readings (µmol/m²), how many days had one, the same 28 days a year earlier, and
    /// their mean over every earlier year.
    pub now: Option<f64>,
    pub days: u32,
    pub year_ago: Option<f64>,
    pub normal: Option<f64>,
    /// now / year_ago - 1, now / normal - 1
    pub yoy: Option<f64>,
    pub vs_normal: Option<f64>,
    /// From `from` to the last day read: the 28-day mean of each day (null when under 7 readings in the 28 days).
    pub mean28: Vec<Option<f64>>,
    /// The same, 364 days earlier (52 weeks: the same weekdays).
    pub mean28_year_ago: Vec<Option<f64>>,
}

#[derive(Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct No2 {
    pub status: Status,
    pub error: String,
    /// The days of the series.
    pub days: Vec<String>,
    pub regions: Vec<RegionView>,
}

/// The mean of the readings of the WINDOW days ending on `end` (None under 7 readings).
fn mean28(r: &RegionStore, end: NaiveDate) -> (Option<f64>, u32) {
    let a = day(end - Duration::days(WINDOW - 1));
    let b = day(end);
    let v: Vec<f64> = r.days.range(a..=b).filter(|(_, x)| x[1] as f64 >= MIN_COVER).map(|(_, x)| x[0] as f64).collect();
    let n = v.len() as u32;
    ((n >= 7).then(|| v.iter().sum::<f64>() / n as f64), n)
}

fn r3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn view_region(reg: &Region, r: &RegionStore, days: &[NaiveDate]) -> RegionView {
    let last = r.days.iter().rev().find(|(_, x)| x[1] as f64 >= MIN_COVER).map(|(d, _)| d.clone()).unwrap_or_default();
    let mut v = RegionView { id: reg.id.into(), name: reg.name.into(), group: reg.group.into(), country: reg.country.into(), bbox: reg.bbox, last: last.clone(), ..Default::default() };
    if let Some(end) = parse_day(&r.through) {
        let (now, n) = mean28(r, end);
        v.now = now.map(r3);
        v.days = n;
        v.year_ago = mean28(r, end - Duration::days(364)).0.map(r3);
        let first = parse_day(FIRST_DAY).unwrap_or(end);
        let mut past = vec![];
        let mut k = 1;
        while end - Duration::days(364 * k) - Duration::days(WINDOW) >= first {
            if let (Some(x), _) = mean28(r, end - Duration::days(364 * k)) {
                past.push(x);
            }
            k += 1;
        }
        v.normal = (!past.is_empty()).then(|| r3(past.iter().sum::<f64>() / past.len() as f64));
        v.yoy = match (v.now, v.year_ago) {
            (Some(a), Some(b)) if b > 0.0 => Some(r3(a / b - 1.0)),
            _ => None,
        };
        v.vs_normal = match (v.now, v.normal) {
            (Some(a), Some(b)) if b > 0.0 => Some(r3(a / b - 1.0)),
            _ => None,
        };
    }
    v.mean28 = days.iter().map(|d| mean28(r, *d).0.map(r3)).collect();
    v.mean28_year_ago = days.iter().map(|d| mean28(r, *d - Duration::days(364)).0.map(r3)).collect();
    v
}

fn view(st: &Store, from: &str) -> (Vec<String>, Vec<RegionView>) {
    let through = st.regions.values().filter_map(|r| parse_day(&r.through)).max();
    let Some(end) = through else { return (vec![], vec![]) };
    let start = parse_day(from).unwrap_or(end - Duration::days(3 * 365)).max(parse_day(FIRST_DAY).unwrap_or(end));
    let mut days = vec![];
    let mut d = start;
    while d <= end {
        days.push(d);
        d += Duration::days(1);
    }
    let regions = REGIONS.iter().filter_map(|g| st.regions.get(g.id).map(|r| view_region(g, r, &days))).collect();
    (days.into_iter().map(day).collect(), regions)
}

pub async fn no2(a: No2Args) -> No2 {
    let key = settings::api_key(SOURCE_ID);
    if key.trim().is_empty() {
        return No2 { status: Status::NoKey, ..Default::default() };
    }
    if sources::is_disabled(SOURCE_ID) {
        return No2 { status: Status::Disabled, ..Default::default() };
    }
    match refreshed(&key).await {
        Ok((st, error)) => {
            let (days, regions) = view(&st, &a.from);
            let status = if regions.is_empty() && !error.is_empty() { Status::Error } else { Status::Ok };
            No2 { status, error, days, regions }
        }
        Err(e) => No2 { status: Status::Error, error: format!("{e:#}"), ..Default::default() },
    }
}

pub fn register(r: &mut Registry) {
    r.source(sources::Source {
        id: SOURCE_ID.into(),
        publisher: "Copernicus Data Space Ecosystem (Sentinel-5P TROPOMI, Sentinel Hub)".into(),
        hosts: vec![AUTH_HOST.into(), SH_HOST.into()],
        access: sources::Access::Key,
        pace_ms: 250,
        parallel: 3,
        data: "Daily nitrogen dioxide (NO2) over 22 industrial regions since 2019, from ESA's Sentinel-5P satellite, for \
               Economy › Activity"
            .into(),
        terms: "The user's own free OAuth client of the Copernicus Data Space Ecosystem (dataspace.copernicus.eu: free \
                account, Sentinel Hub dashboard › User settings › OAuth clients), pasted as <client id>:<client secret>; \
                Sentinel data free, full and open under the Copernicus licence, cited as \"Contains modified Copernicus \
                Sentinel data\"; settings key keys.copernicus"
            .into(),
        pages: vec!["economy/activity".into()],
        key_name: SOURCE_ID.into(),
        ..Default::default()
    });
    r.method("activity.no2", |a: No2Args| async move { Ok(no2(a).await) });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        parse_day(s).unwrap()
    }

    #[test]
    fn keys_hold_the_id_and_the_secret() {
        assert_eq!(split_key(" sh-1234:abc:def "), Some(("sh-1234".into(), "abc:def".into())));
        assert_eq!(split_key("sh-1234 abcdef"), Some(("sh-1234".into(), "abcdef".into())));
        assert_eq!(split_key("sh-1234"), None);
        assert_eq!(split_key(":abc"), None);
    }

    #[test]
    fn the_request_asks_daily_means_of_the_box() {
        let b = stats_body([114.0, 36.5, 119.5, 40.5], d("2026-01-01"), d("2026-12-08"));
        assert_eq!(b["input"]["data"][0]["type"], "sentinel-5p-l2");
        assert_eq!(b["input"]["bounds"]["bbox"][2], 119.5);
        assert_eq!(b["aggregation"]["aggregationInterval"]["of"], "P1D");
        assert_eq!(b["aggregation"]["timeRange"]["to"], "2026-12-08T00:00:00Z");
        assert!(b["aggregation"]["evalscript"].as_str().unwrap().contains("dataMask: [s.dataMask]"));
    }

    #[test]
    fn parses_the_statistics() {
        let v = json!({"data":[
            {"interval":{"from":"2026-12-01T00:00:00Z","to":"2026-12-02T00:00:00Z"},
             "outputs":{"no2":{"bands":{"B0":{"stats":{"min":0.0,"max":0.0003,"mean":0.000085,"stDev":0.00002,"sampleCount":8800,"noDataCount":2200}}}}}},
            {"interval":{"from":"2026-12-02T00:00:00Z","to":"2026-12-03T00:00:00Z"},
             "outputs":{"no2":{"bands":{"B0":{"stats":{"min":"NaN","max":"NaN","mean":"NaN","stDev":"NaN","sampleCount":8800,"noDataCount":8800}}}}}},
            {"interval":{"from":"2026-12-03T00:00:00Z","to":"2026-12-04T00:00:00Z"},"error":{"type":"EXECUTION_ERROR"}}
        ],"status":"OK"});
        let p = parse_stats(&v).unwrap();
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].0, "2026-12-01");
        assert!((p[0].1[0] - 85.0).abs() < 1e-3 && (p[0].1[1] - 0.75).abs() < 1e-6);
        assert!(parse_stats(&json!({"error":{"status":400,"message":"Bad bbox"}})).unwrap_err().to_string().contains("Bad bbox"));
    }

    #[test]
    fn reads_everything_once_then_the_last_ten_days() {
        let mut r = RegionStore::default();
        assert_eq!(to_read(&r, d("2026-12-08")), Some((d("2019-01-01"), d("2026-12-08"))));
        r.through = "2026-12-07".into();
        assert_eq!(to_read(&r, d("2026-12-08")), Some((d("2026-11-28"), d("2026-12-08"))));
    }

    #[test]
    fn compares_with_the_same_28_days_a_year_earlier() {
        let mut r = RegionStore { through: "2026-12-07".into(), ..Default::default() };
        let end = d("2026-12-07");
        for k in 0..WINDOW {
            r.days.insert(day(end - Duration::days(k)), [80.0, 0.9]);
            r.days.insert(day(end - Duration::days(364 + k)), [100.0, 0.9]);
            r.days.insert(day(end - Duration::days(728 + k)), [120.0, 0.9]);
        }
        // a cloudy day does not count
        r.days.insert(day(end - Duration::days(3)), [500.0, 0.05]);
        let v = view_region(&REGIONS[0], &r, &[end]);
        assert_eq!(v.now, Some(80.0));
        assert_eq!(v.days, 27);
        assert_eq!(v.year_ago, Some(100.0));
        assert_eq!(v.normal, Some(110.0));
        assert_eq!(v.yoy, Some(-0.2));
        assert_eq!(v.mean28, vec![Some(80.0)]);
        assert_eq!(v.mean28_year_ago, vec![Some(100.0)]);
        assert_eq!(v.last, "2026-12-07");
    }

    #[tokio::test]
    async fn asks_a_token_then_the_statistics() {
        use dw_core::net::testing::{self, FakeReply};
        *token_slot().lock() = None;
        let _g = testing::install(|r| {
            if r.url.contains("openid-connect/token") {
                FakeReply::json(json!({"access_token":"tok-1","expires_in":600,"token_type":"Bearer"}))
            } else {
                FakeReply::json(json!({"data":[{"interval":{"from":"2026-12-01T00:00:00Z"},
                    "outputs":{"no2":{"bands":{"B0":{"stats":{"mean":0.00005,"sampleCount":100,"noDataCount":0}}}}}}],"status":"OK"}))
            }
        });
        let r = RegionStore { through: "2026-12-05".into(), ..Default::default() };
        let (r, err) = fetch_region("sh-id:secret", &REGIONS[0], r, d("2026-12-08")).await;
        assert!(err.is_none());
        assert_eq!(r.through, "2026-12-07");
        assert_eq!(r.days["2026-12-01"][0], 50.0);
        let calls = testing::calls();
        let tok = calls.iter().find(|c| c.url.contains("token")).unwrap();
        let body = String::from_utf8_lossy(&tok.body).to_string();
        assert!(body.contains("grant_type=client_credentials") && body.contains("client_id=sh-id") && body.contains("client_secret=secret"));
        let st = calls.iter().find(|c| c.url.contains("statistics")).unwrap();
        assert_eq!(st.header("Authorization").as_deref(), Some("Bearer tok-1"));
        // the token is kept for the next request
        testing::clear_calls();
        assert_eq!(token("sh-id:secret").await.unwrap(), "tok-1");
        assert!(testing::calls().is_empty());
    }

    #[tokio::test]
    async fn a_failed_chunk_keeps_the_chunks_already_read() {
        use dw_core::net::testing::{self, FakeReply};
        use std::sync::atomic::{AtomicUsize, Ordering};
        let stats = Arc::new(AtomicUsize::new(0));
        let n = stats.clone();
        let _g = testing::install(move |r| {
            if r.url.contains("openid-connect/token") {
                FakeReply::json(json!({"access_token":"tok-2","expires_in":600,"token_type":"Bearer"}))
            } else if n.fetch_add(1, Ordering::SeqCst) < 2 {
                FakeReply::json(json!({"data":[],"status":"OK"}))
            } else {
                FakeReply::json_status(json!({"error":{"message":"quota"}}), 429)
            }
        });
        // cleared once the fake is installed (which serialises the tests): another test's token is not touched
        *token_slot().lock() = None;
        // a first reading from 2019: two years read, the third refused
        let (r, err) = fetch_region("sh-id:secret", &REGIONS[0], RegionStore::default(), d("2026-12-08")).await;
        assert!(err.is_some());
        assert_eq!(r.through, day(d("2019-01-01") + Duration::days(2 * CHUNK_DAYS - 1)));
        assert_eq!(r.fetched_ms, 0, "still stale, so the next call resumes");
        // the next call starts from the last good chunk, not from 2019
        assert_eq!(to_read(&r, d("2026-12-08")).unwrap().0, d("2019-01-01") + Duration::days(2 * CHUNK_DAYS - OVERLAP_DAYS));
        // no token of this fake left for the next test (which may have cleared the slot before waiting for the fake)
        *token_slot().lock() = None;
    }
}
