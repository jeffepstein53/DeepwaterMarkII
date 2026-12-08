//! Russia's seaborne tanker exports (Geo › History), from IMF PortWatch's Daily_Ports_Data: the tonnes loaded on
//! tankers (crude oil, refined products, liquefied gas and chemicals together) at each Russian port each day since 2019,
//! estimated by the IMF from AIS (the ship's draught before and after its call).
//!
//!   ports  PortWatch_ports_database's 48 Russian ports, grouped by sea from their position: Baltic (Primorsk,
//!          Ust-Luga, Vysotsk, St Petersburg…), Black Sea and Azov (Novorossiysk, Tuapse, Taman…), Arctic (Murmansk,
//!          Sabetta…), Pacific (Kozmino is counted in Nakhodka, De Kastri, Korsakov…), Caspian.
//!   limits AIS undercounts ships that switch it off or fake their position (the "shadow fleet"): the level is a floor,
//!          and a change of behaviour moves it as much as a change of trade. Some terminals are not PortWatch ports
//!          (the CPC terminal near Novorossiysk, which loads mostly Kazakh crude). Use the trend, not the level.
//!   store  `<cache>/geo/exports-rus.json`: everything the first time (~35 requests), then from 14 days before the
//!          last day, at most every 6 hours. A failed refresh keeps the stored days and says so.
//!
//! Method `geo.exports` (typed wrapper in ui/api/geo.ts).
use crate::portwatch::{count, date_of, query_all, query_url, parse_page, FIRST_DAY};
use anyhow::{anyhow, bail};
use dw_core::net;
use dw_core::Registry;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

const REFRESH_MS: i64 = 6 * 3600 * 1000;
const OVERLAP_DAYS: i64 = 14;
const STORE: &str = "exports-rus.json";
/// The seas, in the order of every array.
pub const SEAS: [&str; 6] = ["baltic", "black", "arctic", "pacific", "caspian", "other"];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Port {
    pub id: String,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub sea: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Store {
    fetched_ms: i64,
    ports: Vec<Port>,
    /// The last day PortWatch has.
    last: String,
    /// date → port id → [tonnes, tanker calls]; a port missing on a day exported nothing.
    days: BTreeMap<String, BTreeMap<String, [u64; 2]>>,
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

fn gate() -> &'static tokio::sync::Mutex<()> {
    static G: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    G.get_or_init(Default::default)
}

/// The sea of a Russian port, from its position.
pub fn sea_of(lat: f64, lon: f64) -> &'static str {
    if lat > 64.0 {
        "arctic"
    } else if lon > 120.0 || lon < -160.0 {
        "pacific"
    } else if lat > 53.5 && lon < 32.0 {
        "baltic"
    } else if lat < 48.0 && (35.5..41.5).contains(&lon) {
        "black"
    } else if lat < 48.0 && (44.0..52.0).contains(&lon) {
        "caspian"
    } else {
        "other"
    }
}

fn parse_ports(rows: &[Value]) -> Vec<Port> {
    let mut out: Vec<Port> = rows
        .iter()
        .filter_map(|r| {
            let (lat, lon) = (r["lat"].as_f64()?, r["lon"].as_f64()?);
            Some(Port { id: r["portid"].as_str()?.to_string(), name: r["portname"].as_str()?.trim().to_string(), lat, lon, sea: sea_of(lat, lon).into() })
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

fn tonnes(v: &Value) -> u64 {
    v.as_f64().filter(|x| x.is_finite() && *x > 0.0).map(|x| x.round() as u64).unwrap_or(0)
}

fn parse_rows(rows: &[Value]) -> Vec<(String, String, [u64; 2])> {
    rows.iter()
        .filter_map(|r| Some((date_of(&r["date"])?, r["portid"].as_str()?.to_string(), [tonnes(&r["export_tanker"]), count(&r["portcalls_tanker"]) as u64])))
        .collect()
}

fn since(st: &Store) -> String {
    match chrono::NaiveDate::parse_from_str(&st.last, "%Y-%m-%d") {
        Ok(d) => (d - chrono::Duration::days(OVERLAP_DAYS)).format("%Y-%m-%d").to_string(),
        Err(_) => FIRST_DAY.to_string(),
    }
}

async fn fetch_into(mut st: Store) -> anyhow::Result<Store> {
    let from = since(&st);
    let ports = async {
        let rep = net::fetch(
            net::Request::get(query_url("PortWatch_ports_database", &[("where", "ISO3='RUS'"), ("outFields", "portid,portname,lat,lon"), ("returnGeometry", "false")]))
                .ttl(7 * 86400),
        )
        .await;
        if !rep.ok() {
            bail!("PortWatch: {}", rep.describe());
        }
        Ok(parse_ports(&parse_page(&rep.body)?.0))
    };
    let where_ = format!("ISO3='RUS' AND export_tanker > 0 AND date >= DATE '{from}'");
    let p = [("where", where_.as_str()), ("outFields", "date,portid,export_tanker,portcalls_tanker"), ("orderByFields", "date,portid")];
    let rows = query_all("Daily_Ports_Data", &p, 1000);
    // the table's last day, whatever Russia did on it
    let last = async {
        let stats = r#"[{"statisticType":"max","onStatisticField":"date","outStatisticFieldName":"last"}]"#;
        let rep = net::fetch(net::Request::get(query_url("Daily_Ports_Data", &[("where", "ISO3='RUS'"), ("outStatistics", stats)])).no_store().stale_on_error(false)).await;
        if !rep.ok() {
            bail!("PortWatch: {}", rep.describe());
        }
        parse_page(&rep.body)?.0.first().and_then(|r| date_of(&r["last"])).ok_or_else(|| anyhow!("PortWatch gave no last day"))
    };
    let (ports, rows, last) = tokio::join!(ports, rows, last);
    let (ports, rows, last) = (ports?, rows?, last?);
    if !ports.is_empty() {
        st.ports = ports;
    }
    // the days read again are replaced (a revision may have set a day to nothing)
    st.days.retain(|d, _| d.as_str() < from.as_str());
    for (d, id, v) in parse_rows(&rows) {
        st.days.entry(d).or_default().insert(id, v);
    }
    if st.days.is_empty() {
        bail!("PortWatch sent no Russian tanker exports");
    }
    st.last = last;
    st.fetched_ms = now_ms();
    Ok(st)
}

async fn store() -> anyhow::Result<(Arc<Store>, String)> {
    let _g = gate().lock().await;
    let mut cur = mem().lock().clone();
    if cur.is_none() {
        let read = tokio::task::spawn_blocking(|| std::fs::read(store_path()).ok().and_then(|b| serde_json::from_slice::<Store>(&b).ok())).await?;
        cur = read.map(Arc::new);
    }
    if let Some(c) = &cur {
        if now_ms() - c.fetched_ms < REFRESH_MS && !c.ports.is_empty() {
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
                Some(c) if !c.days.is_empty() => {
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
#[serde(default)]
pub struct ExportsArgs {
    /// First day wanted ("YYYY-MM-DD"); empty: everything since 2019.
    pub from: String,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PortTotal {
    #[serde(flatten)]
    pub port: Port,
    /// Tonnes over the last 28 days, and over the same 28 days a year earlier.
    pub last28: u64,
    pub year_before: u64,
}

#[derive(Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Exports {
    pub seas: Vec<&'static str>,
    /// Every day from `from` (or 2019-01-01) to the last one PortWatch published.
    pub days: Vec<String>,
    /// Tonnes a day by sea (the order of `seas`), one entry per day.
    pub tonnes: Vec<[u64; 6]>,
    /// Tanker calls a day, all ports.
    pub calls: Vec<u64>,
    /// The ports that exported in the last 28 days or the same days a year earlier, the largest first.
    pub ports: Vec<PortTotal>,
    pub fetched_ms: i64,
    pub error: String,
}

fn day_range(a: &str, b: &str) -> Vec<String> {
    let mut out = vec![];
    if let (Ok(mut d), Ok(end)) = (chrono::NaiveDate::parse_from_str(a, "%Y-%m-%d"), chrono::NaiveDate::parse_from_str(b, "%Y-%m-%d")) {
        while d <= end {
            out.push(d.format("%Y-%m-%d").to_string());
            d += chrono::Duration::days(1);
        }
    }
    out
}

fn shift(day: &str, days: i64) -> String {
    chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").map(|d| (d + chrono::Duration::days(days)).format("%Y-%m-%d").to_string()).unwrap_or_default()
}

fn view(st: &Store, from: &str, error: String) -> Exports {
    let first = st.days.keys().next().cloned().unwrap_or_else(|| FIRST_DAY.into());
    let start = if from.len() == 10 && from > first.as_str() { from.to_string() } else { first };
    let days = day_range(&start, &st.last);
    let sea: BTreeMap<&str, usize> = st.ports.iter().map(|p| (p.id.as_str(), SEAS.iter().position(|s| *s == p.sea).unwrap_or(5))).collect();
    let mut tonnes = vec![];
    let mut calls = vec![];
    for d in &days {
        let mut t = [0u64; 6];
        let mut c = 0;
        for (id, v) in st.days.get(d).into_iter().flatten() {
            t[sea.get(id.as_str()).copied().unwrap_or(5)] += v[0];
            c += v[1];
        }
        tonnes.push(t);
        calls.push(c);
    }
    let sum_port = |a: &str, b: &str| {
        let mut m: BTreeMap<&str, u64> = BTreeMap::new();
        for (_, ports) in st.days.range(a.to_string()..=b.to_string()) {
            for (id, v) in ports {
                *m.entry(id.as_str()).or_default() += v[0];
            }
        }
        m
    };
    let (a, b) = (shift(&st.last, -27), st.last.clone());
    let now = sum_port(&a, &b);
    let before = sum_port(&shift(&a, -364), &shift(&b, -364));
    let mut ports: Vec<PortTotal> = st
        .ports
        .iter()
        .map(|p| PortTotal { port: p.clone(), last28: now.get(p.id.as_str()).copied().unwrap_or(0), year_before: before.get(p.id.as_str()).copied().unwrap_or(0) })
        .filter(|p| p.last28 > 0 || p.year_before > 0)
        .collect();
    ports.sort_by(|a, b| b.last28.cmp(&a.last28).then(b.year_before.cmp(&a.year_before)));
    Exports { seas: SEAS.to_vec(), days, tonnes, calls, ports, fetched_ms: st.fetched_ms, error }
}

pub async fn exports(a: ExportsArgs) -> anyhow::Result<Exports> {
    let (st, error) = store().await.map_err(|e| anyhow!("{e:#}"))?;
    Ok(view(&st, &a.from, error))
}

pub fn register(r: &mut Registry) {
    // the source is PortWatch's (portwatch.rs), which lists geo/history among its pages
    r.method("geo.exports", |a: ExportsArgs| async move { exports(a).await });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ports_are_grouped_by_sea() {
        let cases = [
            ("Primorsk", 60.34, 28.73, "baltic"),
            ("Kaliningrad", 54.7, 20.45, "baltic"),
            ("Novorossiysk", 44.72, 37.81, "black"),
            ("Rostov-Na-Donu", 47.19, 39.68, "black"),
            ("Murmansk", 68.99, 33.05, "arctic"),
            ("Sabetta", 71.27, 72.11, "arctic"),
            ("Nakhodka", 42.8, 132.89, "pacific"),
            ("Egvekinot", 66.32, -179.11, "arctic"),
            ("Makhachkala", 43.01, 47.47, "caspian"),
            ("Offshore Oil Terminal 1", 44.42, 49.03, "caspian"),
            ("Kondopoga", 62.18, 34.27, "other"),
        ];
        for (n, lat, lon, s) in cases {
            assert_eq!(sea_of(lat, lon), s, "{n}");
        }
    }

    #[test]
    fn view_sums_seas_and_ports() {
        let mut st = Store {
            last: "2026-12-04".into(),
            ports: parse_ports(&[
                json!({"portid":"port1020","portname":"Primorsk","lat":60.34,"lon":28.73}),
                json!({"portid":"port833","portname":"Novorossiysk","lat":44.72,"lon":37.81}),
            ]),
            ..Default::default()
        };
        st.days.entry("2026-12-02".into()).or_default().insert("port1020".into(), [100_000, 1]);
        st.days.entry("2026-12-02".into()).or_default().insert("port833".into(), [50_000, 1]);
        st.days.entry("2025-12-04".into()).or_default().insert("port1020".into(), [70_000, 1]);
        let v = view(&st, "2026-12-01", String::new());
        assert_eq!(v.days, ["2026-12-01", "2026-12-02", "2026-12-03", "2026-12-04"]);
        assert_eq!(v.tonnes[1], [100_000, 50_000, 0, 0, 0, 0]);
        assert_eq!(v.tonnes[2], [0; 6]);
        assert_eq!(v.calls, [0, 2, 0, 0]);
        assert_eq!(v.ports[0].port.name, "Primorsk");
        // the year-earlier window: 2025-11-08 to 2025-12-05 (the last 28 days, 364 days before)
        assert_eq!((v.ports[0].last28, v.ports[0].year_before), (100_000, 70_000));
        assert_eq!(v.ports[1].last28, 50_000);
    }

    #[tokio::test]
    async fn fetches_everything_then_replaces_the_last_days() {
        use dw_core::net::testing::{self, FakeReply};
        let _g = testing::install(|r| {
            if r.url.contains("PortWatch_ports_database") {
                FakeReply::json(json!({"features":[{"attributes":{"portid":"port1020","portname":"Primorsk","lat":60.34,"lon":28.73}}]}))
            } else if r.url.contains("outStatistics") {
                FakeReply::json(json!({"features":[{"attributes":{"last":"2026-12-04"}}]}))
            } else {
                FakeReply::json(json!({"features":[{"attributes":{"date":"2026-12-03","portid":"port1020","export_tanker":95000.4,"portcalls_tanker":1}}]}))
            }
        });
        let mut st = Store::default();
        st.days.entry("2026-12-01".into()).or_default().insert("port1020".into(), [1, 1]);
        st.last = "2026-12-02".into();
        let st = fetch_into(st).await.unwrap();
        // 2026-12-01 was read again (from 2026-11-18 on) and PortWatch no longer has it
        assert!(!st.days.contains_key("2026-12-01"));
        assert_eq!(st.days["2026-12-03"]["port1020"], [95_000, 1]);
        assert_eq!(st.last, "2026-12-04");
        let w: Vec<String> = testing::calls().iter().filter(|c| c.url.contains("orderByFields")).filter_map(|c| c.param("where")).collect();
        assert_eq!(w[0], "ISO3='RUS' AND export_tanker > 0 AND date >= DATE '2026-11-18'");
    }
}
