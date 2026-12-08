//! The history of sea traffic (Geo › History), from IMF PortWatch: ships counted from AIS by the UN Global Platform and
//! the IMF, published as public ArcGIS tables (no key).
//!
//!   transits   Daily_Chokepoints_Data: the ships through each of 28 chokepoints each day since 2019-01-01, by type
//!              (container, dry bulk, general cargo, ro-ro, tanker). A ship is counted again at one chokepoint only after
//!              48 hours (PortWatch's method).
//!   port calls Daily_Ports_Data summed over its 2071 ports each day (ArcGIS statistics, grouped by date): the world's
//!              port calls by the same types.
//!   store      `<cache>/geo/portwatch.json`: the first call fetches everything (~10 requests), later ones only the last
//!              14 days (PortWatch revises its recent days), at most every 6 hours. A failed refresh keeps the stored
//!              days and says so.
//!   lag        PortWatch publishes each day with a few days' delay (2 to 7 in practice).
//!
//! Method `geo.history` (typed wrapper in ui/api/geo.ts).
use anyhow::{anyhow, bail, Context};
use dw_core::{net, sources, Registry};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

pub const SOURCE_ID: &str = "portwatch";
pub const HOST: &str = "services9.arcgis.com";
pub(crate) const BASE: &str = "https://services9.arcgis.com/weJ1QsnbMYJlCHdG/arcgis/rest/services";
/// The first day PortWatch has.
pub const FIRST_DAY: &str = "2019-01-01";
const REFRESH_MS: i64 = 6 * 3600 * 1000;
const OVERLAP_DAYS: i64 = 14;
const STORE: &str = "portwatch.json";
/// The vessel types, in the order of every count array.
pub const TYPES: [&str; 5] = ["container", "dry_bulk", "general_cargo", "roro", "tanker"];

/// Counts by type, in the order of [`TYPES`].
pub type Counts = [u32; 5];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Chokepoint {
    pub id: String,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Store {
    fetched_ms: i64,
    chokepoints: Vec<Chokepoint>,
    /// date → chokepoint id → transits
    transits: BTreeMap<String, BTreeMap<String, Counts>>,
    /// date → the world's port calls
    calls: BTreeMap<String, Counts>,
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn store_path() -> std::path::PathBuf {
    dw_core::paths::cache("geo").join(STORE)
}

fn mem() -> &'static Mutex<Option<Arc<Store>>> {
    static M: OnceLock<Mutex<Option<Arc<Store>>>> = OnceLock::new();
    M.get_or_init(Default::default)
}

/// One refresh at a time.
fn gate() -> &'static tokio::sync::Mutex<()> {
    static G: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    G.get_or_init(Default::default)
}

// ------------------------------------------------------------------------------------------------ ArcGIS
pub(crate) fn query_url(service: &str, params: &[(&str, &str)]) -> String {
    let mut q = url::form_urlencoded::Serializer::new(String::new());
    for (k, v) in params {
        q.append_pair(k, v);
    }
    q.append_pair("f", "json");
    format!("{BASE}/{service}/FeatureServer/0/query?{}", q.finish())
}

/// The features' attributes, and whether more rows remain (ArcGIS pages its answers).
pub(crate) fn parse_page(body: &[u8]) -> anyhow::Result<(Vec<Value>, bool)> {
    let v: Value = serde_json::from_slice(body).context("PortWatch sent something that is not JSON")?;
    if let Some(e) = v.get("error") {
        bail!("PortWatch: {}", e.get("message").and_then(|m| m.as_str()).unwrap_or("error"));
    }
    let rows = v["features"].as_array().map(|a| a.iter().map(|f| f["attributes"].clone()).collect()).unwrap_or_default();
    Ok((rows, v["exceededTransferLimit"].as_bool().unwrap_or(false)))
}

/// Every row of a query, page after page.
pub(crate) async fn query_all(service: &str, params: &[(&str, &str)], page: usize) -> anyhow::Result<Vec<Value>> {
    let mut out = vec![];
    let size = page.to_string();
    loop {
        let offset = out.len().to_string();
        let mut p = params.to_vec();
        p.push(("resultOffset", &offset));
        p.push(("resultRecordCount", &size));
        let rep = net::fetch(net::Request::get(query_url(service, &p)).no_store().stale_on_error(false).timeout_ms(90_000)).await;
        if !rep.ok() {
            bail!("PortWatch: {}", rep.describe());
        }
        let (rows, more) = parse_page(&rep.body)?;
        let n = rows.len();
        out.extend(rows);
        if !more || n == 0 {
            return Ok(out);
        }
        if out.len() > 2_000_000 {
            bail!("PortWatch: too many rows");
        }
    }
}

pub(crate) fn count(v: &Value) -> u32 {
    v.as_f64().filter(|x| x.is_finite() && *x >= 0.0).map(|x| x.round() as u32).unwrap_or(0)
}

pub(crate) fn date_of(v: &Value) -> Option<String> {
    // DateOnly fields come as "2026-12-06"; a date-time field would come as epoch milliseconds
    match v {
        Value::String(s) if s.len() >= 10 => Some(s[..10].to_string()),
        Value::Number(n) => chrono::DateTime::from_timestamp_millis(n.as_i64()?).map(|d| d.format("%Y-%m-%d").to_string()),
        _ => None,
    }
}

fn parse_chokepoints(rows: &[Value]) -> Vec<Chokepoint> {
    let mut out: Vec<Chokepoint> = rows
        .iter()
        .filter_map(|r| {
            Some(Chokepoint {
                id: r["portid"].as_str()?.to_string(),
                name: r["portname"].as_str()?.trim().to_string(),
                lat: r["lat"].as_f64()?,
                lon: r["lon"].as_f64()?,
            })
        })
        .collect();
    // chokepoint1, chokepoint2 … chokepoint28 in their number's order
    out.sort_by_key(|c| (c.id.trim_start_matches(|ch: char| !ch.is_ascii_digit()).parse::<u32>().unwrap_or(u32::MAX), c.id.clone()));
    out
}

fn parse_transits(rows: &[Value]) -> Vec<(String, String, Counts)> {
    rows.iter()
        .filter_map(|r| {
            let c = TYPES.map(|t| count(&r[format!("n_{t}")]));
            Some((date_of(&r["date"])?, r["portid"].as_str()?.to_string(), c))
        })
        .collect()
}

fn parse_calls(rows: &[Value]) -> Vec<(String, Counts)> {
    rows.iter().filter_map(|r| Some((date_of(&r["date"])?, TYPES.map(|t| count(&r[t]))))).collect()
}

fn since(st: &Store) -> String {
    let last = st.transits.keys().next_back().min(st.calls.keys().next_back());
    match last.and_then(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()) {
        Some(d) => (d - chrono::Duration::days(OVERLAP_DAYS)).format("%Y-%m-%d").to_string(),
        None => FIRST_DAY.to_string(),
    }
}

/// The store brought up to date from `since` on.
async fn fetch_into(mut st: Store) -> anyhow::Result<Store> {
    let from = since(&st);
    let where_ = format!("date >= DATE '{from}'");
    let points = async {
        let rep = net::fetch(
            net::Request::get(query_url("PortWatch_chokepoints_database", &[("where", "1=1"), ("outFields", "portid,portname,lat,lon"), ("returnGeometry", "false")]))
                .ttl(7 * 86400),
        )
        .await;
        if !rep.ok() {
            bail!("PortWatch: {}", rep.describe());
        }
        Ok(parse_chokepoints(&parse_page(&rep.body)?.0))
    };
    let tp = [("where", where_.as_str()), ("outFields", "date,portid,n_container,n_dry_bulk,n_general_cargo,n_roro,n_tanker"), ("orderByFields", "date,portid")];
    let transits = query_all("Daily_Chokepoints_Data", &tp, 10_000);
    let stats = json!(TYPES.map(|t| json!({ "statisticType": "sum", "onStatisticField": format!("portcalls_{t}"), "outStatisticFieldName": t })))
        .to_string();
    let cp = [("where", where_.as_str()), ("groupByFieldsForStatistics", "date"), ("outStatistics", stats.as_str()), ("orderByFields", "date")];
    let calls = query_all("Daily_Ports_Data", &cp, 1000);
    let (points, transits, calls) = tokio::join!(points, transits, calls);
    let (points, transits, calls) = (points?, transits?, calls?);
    if !points.is_empty() {
        st.chokepoints = points;
    }
    for (d, id, c) in parse_transits(&transits) {
        st.transits.entry(d).or_default().insert(id, c);
    }
    for (d, c) in parse_calls(&calls) {
        st.calls.insert(d, c);
    }
    if st.transits.is_empty() {
        bail!("PortWatch sent no transits");
    }
    st.fetched_ms = now_ms();
    Ok(st)
}

/// The stored history, refreshed when it is 6 hours old; Err only when there is none at all. The text: a failed
/// refresh (the stored days are still shown).
async fn history_store() -> anyhow::Result<(Arc<Store>, String)> {
    let _g = gate().lock().await;
    let mut cur = mem().lock().clone();
    if cur.is_none() {
        let read = tokio::task::spawn_blocking(|| std::fs::read(store_path()).ok().and_then(|b| serde_json::from_slice::<Store>(&b).ok())).await?;
        cur = read.map(Arc::new);
    }
    if let Some(c) = &cur {
        if now_ms() - c.fetched_ms < REFRESH_MS && !c.chokepoints.is_empty() {
            *mem().lock() = cur.clone();
            return Ok((c.clone(), String::new()));
        }
    }
    let base = cur.as_deref().cloned().unwrap_or_default();
    match fetch_into(base).await {
        Ok(st) => {
            let bytes = serde_json::to_vec(&st)?;
            tokio::task::spawn_blocking(move || dw_core::paths::write_atomic(&store_path(), &bytes)).await??;
            let st = Arc::new(st);
            *mem().lock() = Some(st.clone());
            Ok((st, String::new()))
        }
        Err(e) => {
            log::warn!("[geo] {e:#}");
            match cur {
                Some(c) if !c.transits.is_empty() => {
                    *mem().lock() = Some(c.clone());
                    Ok((c, format!("{e:#}")))
                }
                _ => Err(e),
            }
        }
    }
}

// ------------------------------------------------------------------------------------------------ the view
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct HistoryArgs {
    /// First day wanted ("YYYY-MM-DD"); empty: everything since 2019.
    pub from: String,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ChokeSeries {
    #[serde(flatten)]
    pub point: Chokepoint,
    /// One entry per day of `days`; null where PortWatch has no row.
    pub transits: Vec<Option<Counts>>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct History {
    pub types: [&'static str; 5],
    /// Every day from `from` (or 2019-01-01) to the last one PortWatch published.
    pub days: Vec<String>,
    pub chokepoints: Vec<ChokeSeries>,
    /// The world's port calls, one entry per day of `days`.
    pub calls: Vec<Option<Counts>>,
    /// When PortWatch was last read (ms).
    pub fetched_ms: i64,
    /// A refresh that failed (the stored days are shown).
    pub error: String,
}

fn view(st: &Store, from: &str, error: String) -> History {
    let first = st.transits.keys().next().cloned().unwrap_or_else(|| FIRST_DAY.into());
    let last = st.transits.keys().next_back().max(st.calls.keys().next_back()).cloned().unwrap_or_default();
    let start = if from.len() == 10 && from > first.as_str() { from.to_string() } else { first };
    let mut days = vec![];
    if let (Ok(mut d), Ok(end)) = (chrono::NaiveDate::parse_from_str(&start, "%Y-%m-%d"), chrono::NaiveDate::parse_from_str(&last, "%Y-%m-%d")) {
        while d <= end {
            days.push(d.format("%Y-%m-%d").to_string());
            d += chrono::Duration::days(1);
        }
    }
    let chokepoints = st
        .chokepoints
        .iter()
        .map(|c| ChokeSeries { point: c.clone(), transits: days.iter().map(|d| st.transits.get(d).and_then(|m| m.get(&c.id)).copied()).collect() })
        .collect();
    let calls = days.iter().map(|d| st.calls.get(d).copied()).collect();
    History { types: TYPES, days, chokepoints, calls, fetched_ms: st.fetched_ms, error }
}

pub async fn history(a: HistoryArgs) -> anyhow::Result<History> {
    let (st, error) = history_store().await.map_err(|e| anyhow!("{e:#}"))?;
    Ok(view(&st, &a.from, error))
}

pub fn register(r: &mut Registry) {
    r.source(sources::Source {
        id: SOURCE_ID.into(),
        publisher: "IMF PortWatch (UN Global Platform AIS)".into(),
        hosts: vec![HOST.into()],
        access: sources::Access::Keyless,
        pace_ms: 500,
        data: "Daily ship transits through 28 chokepoints, the world's daily port calls by vessel type, and the tonnes \
               loaded on tankers at Russia's ports, since 2019 (estimated from AIS by the IMF and the UN Global Platform)"
            .into(),
        terms: "Public ArcGIS tables of IMF PortWatch, IMF terms of use (imf.org/external/terms.htm); cited as \
                \"Sources: UN Global Platform; IMF PortWatch\""
            .into(),
        pages: vec!["geo/history".into()],
        ..Default::default()
    });
    r.method("geo.history", |a: HistoryArgs| async move { history(a).await });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rows_and_pages() {
        let body = br#"{"exceededTransferLimit":true,"features":[
            {"attributes":{"date":"2026-12-06","portid":"chokepoint1","n_container":15,"n_dry_bulk":9,"n_general_cargo":5,"n_roro":3,"n_tanker":17,"n_total":49}},
            {"attributes":{"date":"2026-12-06","portid":"chokepoint4","n_container":null,"n_dry_bulk":2,"n_general_cargo":0,"n_roro":0,"n_tanker":4}}]}"#;
        let (rows, more) = parse_page(body).unwrap();
        assert!(more);
        let t = parse_transits(&rows);
        assert_eq!(t[0], ("2026-12-06".into(), "chokepoint1".into(), [15, 9, 5, 3, 17]));
        assert_eq!(t[1].2, [0, 2, 0, 0, 4]);
        assert!(parse_page(br#"{"error":{"code":400,"message":"Invalid query"}}"#).unwrap_err().to_string().contains("Invalid query"));
        let calls = parse_calls(&[json!({"date":"2026-12-04","container":1227.0,"dry_bulk":677,"general_cargo":997,"roro":292,"tanker":1487})]);
        assert_eq!(calls, vec![("2026-12-04".into(), [1227, 677, 997, 292, 1487])]);
        assert_eq!(date_of(&json!(1764979200000i64)).as_deref(), Some("2025-12-06"));
    }

    #[test]
    fn chokepoints_in_number_order() {
        let rows = [
            json!({"portid":"chokepoint10","portname":"Oresund Strait","lat":55.5,"lon":12.8}),
            json!({"portid":"chokepoint2","portname":"Panama Canal ","lat":9.1,"lon":-79.7}),
            json!({"portid":"chokepoint1","portname":"Suez Canal","lat":30.5,"lon":32.4}),
        ];
        let c = parse_chokepoints(&rows);
        assert_eq!(c.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["chokepoint1", "chokepoint2", "chokepoint10"]);
        assert_eq!(c[1].name, "Panama Canal");
    }

    #[test]
    fn refreshes_from_two_weeks_before_the_last_day() {
        let mut st = Store::default();
        assert_eq!(since(&st), FIRST_DAY);
        st.transits.entry("2026-12-06".into()).or_default().insert("chokepoint1".into(), [1, 2, 3, 4, 5]);
        st.calls.insert("2026-12-04".into(), [1; 5]);
        assert_eq!(since(&st), "2026-11-20");
    }

    #[test]
    fn the_view_has_one_entry_per_day() {
        let mut st = Store { chokepoints: vec![Chokepoint { id: "chokepoint1".into(), name: "Suez Canal".into(), lat: 30.5, lon: 32.4 }], ..Default::default() };
        st.transits.entry("2026-12-01".into()).or_default().insert("chokepoint1".into(), [1, 0, 0, 0, 2]);
        st.transits.entry("2026-12-04".into()).or_default().insert("chokepoint1".into(), [3, 0, 0, 0, 4]);
        st.calls.insert("2026-12-02".into(), [10; 5]);
        let v = view(&st, "", String::new());
        assert_eq!(v.days, ["2026-12-01", "2026-12-02", "2026-12-03", "2026-12-04"]);
        assert_eq!(v.chokepoints[0].transits, vec![Some([1, 0, 0, 0, 2]), None, None, Some([3, 0, 0, 0, 4])]);
        assert_eq!(v.calls, vec![None, Some([10; 5]), None, None]);
        let v = view(&st, "2026-12-03", String::new());
        assert_eq!(v.days, ["2026-12-03", "2026-12-04"]);
    }

    #[tokio::test]
    async fn fetches_everything_then_only_the_last_days() {
        use dw_core::net::testing::{self, FakeReply};
        let _g = testing::install(|r| {
            let u = url::Url::parse(&r.url).unwrap();
            let p = |k: &str| u.query_pairs().find(|(a, _)| a == k).map(|(_, v)| v.into_owned()).unwrap_or_default();
            let offset: usize = p("resultOffset").parse().unwrap_or(0);
            if r.url.contains("PortWatch_chokepoints_database") {
                FakeReply::json(json!({"features":[{"attributes":{"portid":"chokepoint1","portname":"Suez Canal","lat":30.5,"lon":32.4}}]}))
            } else if r.url.contains("Daily_Chokepoints_Data") {
                // two pages
                let d = if offset == 0 { "2026-12-01" } else { "2026-12-02" };
                FakeReply::json(json!({"exceededTransferLimit": offset == 0, "features":[{"attributes":{"date":d,"portid":"chokepoint1","n_container":1,"n_dry_bulk":1,"n_general_cargo":1,"n_roro":1,"n_tanker":1}}]}))
            } else {
                assert!(p("outStatistics").contains("portcalls_tanker"));
                FakeReply::json(json!({"features":[{"attributes":{"date":"2026-12-01","container":5,"dry_bulk":5,"general_cargo":5,"roro":5,"tanker":5}}]}))
            }
        });
        let st = fetch_into(Store::default()).await.unwrap();
        assert_eq!(st.transits.len(), 2);
        assert_eq!(st.calls.len(), 1);
        assert_eq!(st.chokepoints.len(), 1);
        let wheres: Vec<String> = testing::calls().iter().filter(|c| c.url.contains("Daily_Chokepoints")).filter_map(|c| c.param("where")).collect();
        assert_eq!(wheres[0], "date >= DATE '2019-01-01'");
        testing::clear_calls();
        let _ = fetch_into(st).await.unwrap();
        let wheres: Vec<String> = testing::calls().iter().filter(|c| c.url.contains("Daily_Chokepoints")).filter_map(|c| c.param("where")).collect();
        assert_eq!(wheres[0], "date >= DATE '2026-11-17'");
    }
}
