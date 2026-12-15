//! Rail freight (the Economy widget "Rail Freight", ui/pages/economy/rail): how much freight the railways of the main
//! economies carry, month by month where it is published, and what goods it is.
//!
//!   US     monthly carloads and intermodal units, seasonally adjusted: the Bureau of Transportation Statistics
//!          (data.bts.gov, from the AAR's weekly reports; FRED's RAILFRTCARLOADSD11 is this series, but FRED's keyless
//!          downloads refuse programs and its API needs a key, so the publisher is read). By goods: the Surface
//!          Transportation Board's EP 724 weekly carloads of each Class I railroad by 22 commodity groups (one
//!          workbook of every week since 2017, renamed each week: the page that links it is read first).
//!   CA     Statistics Canada table 23-10-0216-01, monthly tonnes loaded, 64 commodities plus intermodal.
//!   EU     Eurostat: rail_go_quartal (DE FR IT PL ES, quarterly tonnes and tonne-km) and rail_go_grpgood (annual
//!          tonnes by NST 2007 group). The EU-27 total stopped in 2012: left out.
//!   others the OECD's International Transport Forum, tonne-km: monthly for Japan, Korea and Mexico (and Canada's,
//!          the US's quarterly), annual for China, the UK and Australia (no monthly series that answers: China's
//!          statistics office refuses programs, Russia and India publish press releases only; India's ITF series
//!          stops in 2017).
//!
//! Everything is kept in one file (`<cache>/economy/rail.json`, about 1 MB) and each source is asked again once a day
//! (an hour after a failure): the data are monthly to annual and lag by months. The STB workbook (8 MB) is downloaded
//! only when the page links a new one, once a week. A source that fails keeps its last data. The answer comes at once
//! from that file; a stale source is refreshed in the background and the event `rail` says when there is more.
//!
//! Method `rail.freight {wait}` (typed wrapper ui/api/rail.ts); the daemon calls it with wait = true.
pub mod goods;
pub mod parse;

use anyhow::{anyhow, bail};
use chrono::{NaiveDate, TimeZone, Utc};
use dw_core::{net, sources, Registry};
use parking_lot::Mutex;
use parse::{es_key, Bag, Pts};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

pub const PAGE: &str = "widgets/rail-freight";
const STORE: &str = "rail.json";
/// Bumped when the stored series change meaning: an older file is read again from the sources.
const VERSION: u32 = 1;
const DAY_MS: i64 = 24 * 3600 * 1000;
const RETRY_MS: i64 = 3600 * 1000;

const BTS_HOST: &str = "data.bts.gov";
const STB_HOST: &str = "www.stb.gov";
const STB_PAGE: &str = "https://www.stb.gov/reports-data/rail-service-data/";
const BTS_URL: &str = "https://data.bts.gov/resource/bw6n-ddqk.json?$select=obs_date,rail_frt_carloads_d11,rail_frt_intermodal_d11\
    &$where=obs_date%20%3E%3D%20%272000-01-01%27&$order=obs_date&$limit=5000";
const STATCAN_URL: &str = "https://www150.statcan.gc.ca/t1/wds/rest/getDataFromCubePidCoordAndLatestNPeriods";
const STATCAN_TABLE: u64 = 23100216;
const EUROSTAT: &str = "https://ec.europa.eu/eurostat/api/dissemination/statistics/1.0/data";
const EU: [&str; 5] = ["DE", "FR", "IT", "PL", "ES"];
const ITF_ST_URL: &str =
    "https://sdmx.oecd.org/public/rest/data/OECD.ITF,DSD_ST@DF_STFREIGHT,/CAN+JPN+KOR+MEX+USA.M+Q.FREIGHT.TKM.RAIL._T._T._T?startPeriod=2000-01&format=csv";
const ITF_TRENDS_URL: &str = "https://sdmx.oecd.org/public/rest/data/OECD.ITF,DSD_TRENDS@DF_TRENDSFREIGHT,/CHN+GBR+AUS.A.FREIGHT.TKM.RAIL._T._T?startPeriod=1990&format=csv";

/// The parts of the store, one per request (or two for the STB: its page, then the workbook it links).
const PARTS: [&str; 7] = ["bts", "statcan", "eurostat-q", "eurostat-goods", "itf-st", "itf-trends", "stb"];

// ------------------------------------------------------------------------------------------------ the store
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Part {
    /// When it was last asked, and last answered with data (ms).
    checked_ms: i64,
    ok_ms: i64,
    error: String,
    /// The STB: the date in the workbook's name (a new name, a new download).
    stamp: String,
    series: Bag,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Store {
    version: u32,
    parts: BTreeMap<String, Part>,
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

/// The store in memory, read from disk the first time (an unreadable or older file: an empty store).
async fn current() -> Arc<Store> {
    if let Some(s) = mem().lock().clone() {
        return s;
    }
    let read = tokio::task::spawn_blocking(|| std::fs::read(store_path()).ok().and_then(|b| serde_json::from_slice::<Store>(&b).ok()))
        .await
        .ok()
        .flatten()
        .filter(|s| s.version == VERSION)
        .unwrap_or(Store { version: VERSION, ..Default::default() });
    let s = Arc::new(read);
    mem().lock().get_or_insert(s).clone()
}

/// Whether a part is due: never read, a day since it was asked, or an hour since a failure.
fn due(p: Option<&Part>, now: i64) -> bool {
    match p {
        None => true,
        Some(p) => now - p.checked_ms >= if p.error.is_empty() { DAY_MS } else { RETRY_MS },
    }
}
fn stale(st: &Store, now: i64) -> bool {
    PARTS.iter().any(|k| due(st.parts.get(*k), now))
}

// ------------------------------------------------------------------------------------------------ the sources
async fn get(url: &str, accept: &str, timeout_ms: u64) -> anyhow::Result<Arc<Vec<u8>>> {
    // no HTTP cache: this module's store is the cache (the parsed series, not the 8 MB workbook twice)
    let rep = net::fetch(net::Request::get(url).header("Accept", accept).timeout_ms(timeout_ms).no_store()).await;
    if !rep.ok() {
        bail!("{}", rep.describe());
    }
    Ok(rep.body)
}

/// Parsing out of the async runtime (the STB workbook holds a 60 MB sheet).
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> anyhow::Result<T> + Send + 'static) -> anyhow::Result<T> {
    tokio::task::spawn_blocking(f).await.map_err(|e| anyhow!("{e}"))?
}

async fn fetch_bts() -> anyhow::Result<Bag> {
    let body = get(BTS_URL, "application/json", 60_000).await?;
    blocking(move || parse::bts(&body)).await
}

/// The non-intermodal and intermodal totals over their whole history, the components over 5 years (enough for the
/// 3-month window, its year earlier and three years of sparklines), in tonnes, Canada as a whole, in one request.
fn statcan_body() -> Vec<u8> {
    let coord = |m: u32, n: u32| serde_json::json!({ "productId": STATCAN_TABLE, "coordinate": format!("1.{m}.2.0.0.0.0.0.0.0"), "latestN": n });
    let mut list = vec![coord(goods::CA_NON_INTERMODAL, 400), coord(goods::CA_INTERMODAL, 400)];
    list.extend(goods::CA_COMPONENTS.iter().filter(|c| c.0 != goods::CA_INTERMODAL).map(|c| coord(c.0, 60)));
    serde_json::to_vec(&list).unwrap_or_default()
}
async fn fetch_statcan() -> anyhow::Result<Bag> {
    let rep = net::fetch(net::Request::post(STATCAN_URL, statcan_body()).header("Content-Type", "application/json").timeout_ms(60_000).no_store()).await;
    if !rep.ok() {
        bail!("{}", rep.describe());
    }
    let body = rep.body;
    blocking(move || Ok(parse::statcan(&body)?.into_iter().map(|(m, p)| (m.to_string(), p)).collect())).await
}

fn eurostat_url(dataset: &str, extra: &str, since: &str) -> String {
    let geos: String = EU.iter().map(|g| format!("&geo={g}")).collect();
    format!("{EUROSTAT}/{dataset}?format=JSON&lang=EN{geos}{extra}&sinceTimePeriod={since}")
}
async fn fetch_eurostat(dataset: &str, extra: &str, since: &str) -> anyhow::Result<Bag> {
    let body = get(&eurostat_url(dataset, extra, since), "application/json", 60_000).await?;
    blocking(move || parse::eurostat(&body)).await
}

async fn fetch_itf(url: &'static str) -> anyhow::Result<Bag> {
    let body = get(url, "text/csv, */*", 90_000).await?;
    blocking(move || parse::itf(&body)).await
}

/// The STB: the page, then the workbook it links when its name changed. `stamp`: the name's date already read.
/// Ok(None): the same workbook, nothing new.
async fn fetch_stb(stamp: &str) -> anyhow::Result<Option<(Bag, String)>> {
    let page = get(STB_PAGE, "text/html", 60_000).await?;
    let (url, date) = parse::stb_link(&String::from_utf8_lossy(&page)).ok_or_else(|| anyhow!("no EP 724 workbook linked on the STB's Rail Service Data page"))?;
    if date == stamp {
        return Ok(None);
    }
    let xlsx = get(&url, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet, */*", 120_000).await?;
    let bag = blocking(move || parse::ep724(&xlsx)).await?;
    Ok(Some((bag, date)))
}

/// One part asked again: its new state (a failure keeps the series it had).
async fn refresh_part(key: &str, old: Part) -> Part {
    let now = now_ms();
    let got: anyhow::Result<Option<(Bag, String)>> = match key {
        "bts" => fetch_bts().await.map(|b| Some((b, String::new()))),
        "statcan" => fetch_statcan().await.map(|b| Some((b, String::new()))),
        "eurostat-q" => fetch_eurostat("rail_go_quartal", "", "2000-Q1").await.map(|b| Some((b, String::new()))),
        "eurostat-goods" => fetch_eurostat("rail_go_grpgood", "&unit=THS_T", "2008").await.map(|b| Some((b, String::new()))),
        "itf-st" => fetch_itf(ITF_ST_URL).await.map(|b| Some((b, String::new()))),
        "itf-trends" => fetch_itf(ITF_TRENDS_URL).await.map(|b| Some((b, String::new()))),
        "stb" => fetch_stb(if old.series.is_empty() { "" } else { &old.stamp }).await,
        _ => Ok(None),
    };
    match got {
        Ok(Some((series, stamp))) => Part { checked_ms: now, ok_ms: now, error: String::new(), stamp, series },
        Ok(None) => Part { checked_ms: now, ok_ms: now, error: String::new(), ..old },
        Err(e) => {
            log::warn!("[rail] {key}: {e:#}");
            Part { checked_ms: now, error: format!("{e:#}"), ..old }
        }
    }
}

/// The due parts asked again (all at once: they are on different hosts, the two OECD ones wait in their host's queue),
/// saved, and the store returned. One refresh at a time.
async fn refresh() -> anyhow::Result<Arc<Store>> {
    let _g = gate().lock().await;
    let cur = current().await;
    let now = now_ms();
    let todo: Vec<&str> = PARTS.iter().copied().filter(|k| due(cur.parts.get(*k), now)).collect();
    if todo.is_empty() {
        return Ok(cur);
    }
    let jobs = todo.iter().map(|k| {
        let old = cur.parts.get(*k).cloned().unwrap_or_default();
        async move { (k.to_string(), refresh_part(k, old).await) }
    });
    let mut st = (*cur).clone();
    st.version = VERSION;
    for (k, p) in futures::future::join_all(jobs).await {
        st.parts.insert(k, p);
    }
    let st = Arc::new(st);
    let bytes = serde_json::to_vec(&*st)?;
    tokio::task::spawn_blocking(move || dw_core::paths::write_atomic(&store_path(), &bytes)).await??;
    *mem().lock() = Some(st.clone());
    dw_core::events::emit("rail", serde_json::json!({ "updated": now }));
    Ok(st)
}

// ------------------------------------------------------------------------------------------------ the view
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub label: String,
    pub points: Pts,
    /// Its last period, value, and change on the same period a year earlier (0.05 = +5%; None without one).
    pub last: Option<String>,
    pub value: Option<f64>,
    pub yoy: Option<f64>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Measure {
    /// "units" (carloads and intermodal units), "t" (tonnes), "tkm" (tonne-km)
    pub id: String,
    pub label: String,
    pub unit: String,
    /// "M", "Q" or "A"
    pub freq: String,
    pub source: String,
    pub adjusted: bool,
    pub lines: Vec<Line>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Country {
    pub code: String,
    pub name: String,
    /// The first is the one COMPARE uses.
    pub measures: Vec<Measure>,
    pub goods: Option<goods::Goods>,
    /// The source of its breakdown by goods ("" when it publishes none), for the panel's message when not loaded.
    pub goods_source: String,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SourceState {
    pub id: String,
    pub name: String,
    pub ok_at: Option<String>,
    pub error: String,
}

#[derive(Serialize, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RailFreight {
    pub countries: Vec<Country>,
    /// id, English name, in their default order
    pub families: Vec<(String, String)>,
    pub sources: Vec<SourceState>,
    /// A refresh runs in the background: the event `rail` comes when it ends.
    pub refreshing: bool,
}

fn parse_day(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s.get(..10)?, "%Y-%m-%d").ok()
}

/// A line with its last value and its change on the same period a year earlier.
pub fn line(label: &str, points: Pts) -> Line {
    let last = points.last().cloned();
    let yoy = last.as_ref().and_then(|(d, v)| {
        let back = parse_day(d).map(|x| crate::util::add_months(x, -12).format("%Y-%m-%d").to_string())?;
        let p = points.iter().rev().find(|q| q.0 == back)?.1;
        (p > 0.0).then(|| v / p - 1.0)
    });
    Line { label: label.into(), last: last.as_ref().map(|x| x.0.clone()), value: last.map(|x| x.1), yoy, points }
}

fn scaled(p: Option<&Pts>, k: f64) -> Pts {
    p.map(|p| p.iter().map(|(d, v)| (d.clone(), v * k)).collect()).unwrap_or_default()
}

fn measure(id: &str, label: &str, unit: &str, freq: &str, source: &str, adjusted: bool, lines: Vec<Line>) -> Option<Measure> {
    let lines: Vec<Line> = lines.into_iter().filter(|l| !l.points.is_empty()).collect();
    (!lines.is_empty()).then(|| Measure { id: id.into(), label: label.into(), unit: unit.into(), freq: freq.into(), source: source.into(), adjusted, lines })
}

const ITF: &str = "OECD International Transport Forum (ITF), rail freight tonne-km";

fn itf_measure(st: &Store, part: &str, area: &str, freq: &str) -> Option<Measure> {
    let p = st.parts.get(part)?.series.get(&format!("{area}|{freq}"))?;
    measure("tkm", "Tonne-km", "tkm", freq, ITF, false, vec![line("", p.clone())])
}

/// The countries, in the widget's order, each with what it publishes.
fn build(st: &Store) -> Vec<Country> {
    let part = |k: &str| st.parts.get(k).map(|p| &p.series);
    let mut out = vec![];
    let mut push = |code: &str, name: &str, measures: Vec<Option<Measure>>, goods: Option<goods::Goods>, goods_source: &str| {
        let measures: Vec<Measure> = measures.into_iter().flatten().collect();
        if !measures.is_empty() {
            out.push(Country { code: code.into(), name: name.into(), measures, goods, goods_source: goods_source.into() });
        }
    };
    // US
    let bts = part("bts");
    let us_goods = part("stb").and_then(goods::us);
    push(
        "US",
        "United States",
        vec![
            measure("units", "Carloads & intermodal units", "units", "M", "US Bureau of Transportation Statistics, from the AAR's weekly reports", true, vec![
                line("Carloads", bts.and_then(|b| b.get("carloads")).cloned().unwrap_or_default()),
                line("Intermodal units", bts.and_then(|b| b.get("intermodal")).cloned().unwrap_or_default()),
            ]),
            itf_measure(st, "itf-st", "USA", "Q"),
        ],
        us_goods,
        "STB EP 724",
    );
    push("CN", "China", vec![itf_measure(st, "itf-trends", "CHN", "A")], None, "");
    // the EU countries
    let esq = part("eurostat-q");
    let esg = part("eurostat-goods");
    for (code, name) in [("DE", "Germany"), ("FR", "France"), ("IT", "Italy"), ("PL", "Poland"), ("ES", "Spain")] {
        let get = |unit: &str| esq.and_then(|b| b.get(&es_key(&[("geo", code), ("unit", unit)])));
        let groups: BTreeMap<String, Pts> = goods::NST
            .iter()
            .filter_map(|n| esg.and_then(|b| b.get(&es_key(&[("geo", code), ("nst07", n.0), ("unit", "THS_T")]))).map(|p| (n.0.to_string(), p.clone())))
            .collect();
        push(
            code,
            name,
            vec![
                measure("t", "Tonnes", "t", "Q", "Eurostat, rail_go_quartal", false, vec![line("", scaled(get("THS_T"), 1e3))]),
                measure("tkm", "Tonne-km", "tkm", "Q", "Eurostat, rail_go_quartal", false, vec![line("", scaled(get("MIO_TKM"), 1e6))]),
            ],
            goods::eu(&groups),
            "Eurostat rail_go_grpgood",
        );
    }
    push("GB", "United Kingdom", vec![itf_measure(st, "itf-trends", "GBR", "A")], None, "");
    // Canada
    let sc: BTreeMap<u32, Pts> = part("statcan").map(|b| b.iter().filter_map(|(k, p)| k.parse::<u32>().ok().map(|m| (m, p.clone()))).collect()).unwrap_or_default();
    push(
        "CA",
        "Canada",
        vec![
            measure("t", "Tonnes loaded", "t", "M", "Statistics Canada, table 23-10-0216-01", false, vec![
                line("Carload", sc.get(&goods::CA_NON_INTERMODAL).cloned().unwrap_or_default()),
                line("Intermodal", sc.get(&goods::CA_INTERMODAL).cloned().unwrap_or_default()),
            ]),
            itf_measure(st, "itf-st", "CAN", "M"),
        ],
        goods::ca(&sc),
        "Statistics Canada 23-10-0216-01",
    );
    push("JP", "Japan", vec![itf_measure(st, "itf-st", "JPN", "M")], None, "");
    push("MX", "Mexico", vec![itf_measure(st, "itf-st", "MEX", "M")], None, "");
    push("KR", "South Korea", vec![itf_measure(st, "itf-st", "KOR", "M")], None, "");
    push("AU", "Australia", vec![itf_measure(st, "itf-trends", "AUS", "A")], None, "");
    out
}

const SOURCE_NAMES: [(&str, &str); 7] = [
    ("bts", "US Bureau of Transportation Statistics"),
    ("stb", "US Surface Transportation Board (EP 724)"),
    ("statcan", "Statistics Canada"),
    ("eurostat-q", "Eurostat (quarterly)"),
    ("eurostat-goods", "Eurostat (by goods)"),
    ("itf-st", "OECD ITF (monthly and quarterly)"),
    ("itf-trends", "OECD ITF (annual)"),
];

fn view(st: &Store, refreshing: bool) -> RailFreight {
    let iso = |ms: i64| Utc.timestamp_millis_opt(ms).single().map(|d| d.to_rfc3339());
    RailFreight {
        countries: build(st),
        families: goods::FAMILIES.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
        sources: SOURCE_NAMES
            .iter()
            .map(|(id, name)| {
                let p = st.parts.get(*id);
                SourceState {
                    id: id.to_string(),
                    name: name.to_string(),
                    ok_at: p.filter(|p| p.ok_ms > 0).and_then(|p| iso(p.ok_ms)),
                    error: p.map(|p| p.error.clone()).unwrap_or_default(),
                }
            })
            .collect(),
        refreshing,
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct FreightArgs {
    /// Refresh the due sources before answering (the daemon); otherwise answer at once and refresh in the background.
    pub wait: bool,
}

pub async fn freight(a: FreightArgs) -> anyhow::Result<RailFreight> {
    let cur = current().await;
    let empty = cur.parts.values().all(|p| p.series.is_empty());
    if a.wait || empty {
        let st = refresh().await?;
        return Ok(view(&st, false));
    }
    let refreshing = stale(&cur, now_ms());
    if refreshing {
        dw_core::snapshot::refresh_once("rail-freight", async {
            if let Err(e) = refresh().await {
                log::warn!("[rail] refresh: {e:#}");
            }
        });
    }
    Ok(view(&cur, refreshing))
}

pub fn register(r: &mut Registry) {
    let pages = vec![PAGE.to_string()];
    r.source(sources::Source {
        id: "bts".into(),
        publisher: "US Bureau of Transportation Statistics (data.bts.gov)".into(),
        hosts: vec![BTS_HOST.into()],
        pace_ms: 1000,
        data: "US rail freight carloads and intermodal units, monthly, seasonally adjusted (Transportation Services Index \
               data set), for the Rail Freight widget"
            .into(),
        terms: "US government work, public domain; Socrata open data API, no key; robots.txt asks 1 s between requests; one \
                request a day"
            .into(),
        pages: pages.clone(),
        ..Default::default()
    });
    r.source(sources::Source {
        id: "stb".into(),
        publisher: "US Surface Transportation Board (Rail Service Data, EP 724)".into(),
        hosts: vec![STB_HOST.into()],
        pace_ms: 2000,
        data: "Weekly carloads of each Class I railroad by 22 commodity groups (EP 724 consolidated workbook), for the Rail \
               Freight widget"
            .into(),
        terms: "US government work, public domain; robots.txt allows everything; the page is read once a day and the \
                workbook (8 MB) only when a new week is linked"
            .into(),
        pages: pages.clone(),
        ..Default::default()
    });
    // hosts other declarations already name (the same ids merge): this widget added to their pages
    r.source(sources::Source { id: "statcan".into(), publisher: "Statistics Canada".into(), hosts: vec!["www150.statcan.gc.ca".into()], pace_ms: 3000,
        data: "Railway carloadings by commodity, monthly (table 23-10-0216-01)".into(), terms: "Statistics Canada Open Licence: free reuse with attribution".into(),
        pages: pages.clone(), ..Default::default() });
    r.source(sources::Source { id: "eurostat".into(), publisher: "Eurostat (dissemination API)".into(), hosts: vec!["ec.europa.eu".into()], pace_ms: 1500,
        data: "Rail freight by country, quarterly (rail_go_quartal) and by type of goods, annual (rail_go_grpgood)".into(),
        terms: "Eurostat copyright notice: free reuse with the source acknowledged".into(), pages: pages.clone(), ..Default::default() });
    r.source(sources::Source { id: "oecd".into(), publisher: "OECD Data Explorer (SDMX API)".into(), hosts: vec!["sdmx.oecd.org".into()], pace_ms: 3500,
        data: "ITF rail freight tonne-km, monthly, quarterly and annual (DF_STFREIGHT, DF_TRENDSFREIGHT)".into(),
        terms: "OECD terms: free reuse with attribution (CC BY 4.0); requests spaced 3.5 s".into(), pages, ..Default::default() });
    r.method("rail.freight", freight);
}

#[cfg(test)]
mod tests;
