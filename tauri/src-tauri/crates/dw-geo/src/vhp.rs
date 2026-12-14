//! Crop health (Geo › Geo), from NOAA STAR's Vegetation Health Products (VHP): satellite vegetation indices averaged
//! over one province's land under one crop (NOAA's crop masks), every week since 1982 (AVHRR, then VIIRS from 2013).
//!
//!   VCI  vegetation condition: this week's greenness (NDVI) between the lowest (0) and highest (100) seen in that week
//!        of the year since 1982.
//!   TCI  temperature condition: the same for heat (100 = coolest, 0 = hottest), so it reads as stress from heat.
//!   VHI  vegetation health: the mean of the two. NOAA's reading: below 40 the vegetation is stressed (drought), below
//!        20 severely; above 60 it is in good health.
//!   week week n covers the days of the year 7n-6 to 7n (NOAA's definition); a week is published about 6 days after it
//!        ends.
//!
//! A region is "<ISO3>-<NOAA province number>-<crop mask>", e.g. "USA-16-MAIZ" (Iowa, corn land): the sites of
//! public/geo/sites.json name theirs (`vhp`). Store `<cache>/geo/vhp.json`: a region's whole history the first time
//! (one request), then from the year before its last week, at most every 12 hours. A failed refresh keeps the stored
//! weeks and says so.
//!
//! Method `geo.crops` (typed wrapper in ui/api/geo.ts).
use anyhow::{anyhow, bail};
use dw_core::{net, sources, Registry};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

pub const SOURCE_ID: &str = "noaa-vhp";
pub const HOST: &str = "www.star.nesdis.noaa.gov";
const URL: &str = "https://www.star.nesdis.noaa.gov/smcd/emb/vci/VH/get_TS_admin.php";
const FIRST_YEAR: i32 = 1981;
const REFRESH_MS: i64 = 12 * 3600 * 1000;
const STORE: &str = "vhp.json";
/// NOAA's crop masks: wheat, maize, soybeans, cotton, sugar cane, sugar beet, arabica and robusta coffee, cocoa, rice.
pub const MASKS: [&str; 10] = ["WHEA", "MAIZ", "SOYB", "COTT", "SUGC", "SUGB", "ACOF", "RCOF", "COCO", "RICE"];
/// The most regions one call may ask for.
const MAX_REGIONS: usize = 80;
/// The weeks of history a region's view carries (two years).
const SERIES_WEEKS: usize = 104;

/// A week: year * 100 + week number.
type WeekId = u32;
/// A week and its [VCI, TCI, VHI].
type Week = (WeekId, [f32; 3]);

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
struct Region {
    fetched_ms: i64,
    /// NOAA's name of the province.
    name: String,
    /// week → [VCI, TCI, VHI]
    weeks: BTreeMap<WeekId, [f32; 3]>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Store {
    regions: BTreeMap<String, Region>,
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

/// (ISO3, province, mask) of a region key, or None when it is not one.
pub fn parse_key(k: &str) -> Option<(&str, u32, &str)> {
    let mut it = k.split('-');
    let (c, p, m) = (it.next()?, it.next()?, it.next()?);
    if it.next().is_some() || c.len() != 3 || !c.bytes().all(|b| b.is_ascii_uppercase()) || !MASKS.contains(&m) {
        return None;
    }
    let p: u32 = p.parse().ok().filter(|p| (1..1000).contains(p))?;
    Some((c, p, m))
}

fn url(country: &str, province: u32, mask: &str, year1: i32, year2: i32) -> String {
    format!(
        "{URL}?provinceID={province}&country={country}&adminVHversion=GC_current&yearlyTag=Weekly&type=Mean\
         &TagCropland={mask}&year1={year1}&year2={year2}"
    )
}

/// The province's name and its weeks, from NOAA's page (a header line, then "year,week, SMN,SMT,VCI,TCI, VHI," rows
/// in a <pre>; a week not measured yet is all -1).
fn parse(body: &[u8]) -> anyhow::Result<(String, Vec<Week>)> {
    // the province names are Latin-1
    let text: String = body.iter().map(|&b| b as char).collect();
    if !text.contains("VHI") {
        bail!("NOAA VHP sent no vegetation table");
    }
    let name = text
        .split_once("Province=")
        .and_then(|(_, r)| r.split_once(':'))
        .and_then(|(_, r)| r.split(',').next())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let mut weeks = vec![];
    for line in text.lines() {
        let line = line.trim_start_matches("<tt><pre>").trim();
        let f: Vec<&str> = line.split(',').map(str::trim).collect();
        if f.len() < 7 {
            continue;
        }
        let (Ok(year), Ok(week)) = (f[0].parse::<u32>(), f[1].parse::<u32>()) else { continue };
        let v: Vec<f32> = f[4..7].iter().filter_map(|s| s.parse::<f32>().ok()).collect();
        if !(1980..2200).contains(&year) || !(1..=53).contains(&week) || v.len() != 3 || v.iter().any(|x| !(0.0..=100.0).contains(x)) {
            continue;
        }
        weeks.push((year * 100 + week, [v[0], v[1], v[2]]));
    }
    Ok((name, weeks))
}

async fn fetch_region(key: String, mut r: Region) -> (String, anyhow::Result<Region>) {
    let Some((c, p, m)) = parse_key(&key) else { return (key, Err(anyhow!("not a region"))) };
    let year2 = chrono::Datelike::year(&chrono::Utc::now().date_naive());
    let year1 = r.weeks.keys().next_back().map(|w| (*w / 100) as i32 - 1).unwrap_or(FIRST_YEAR).clamp(FIRST_YEAR, year2);
    let rep = net::fetch(net::Request::get(url(c, p, m, year1, year2)).no_store().stale_on_error(false).timeout_ms(90_000)).await;
    let res = (|| {
        if !rep.ok() {
            bail!("NOAA VHP: {}", rep.describe());
        }
        let (name, weeks) = parse(&rep.body)?;
        if weeks.is_empty() && r.weeks.is_empty() {
            bail!("NOAA VHP has no weeks for {key}");
        }
        if !name.is_empty() {
            r.name = name;
        }
        r.weeks.extend(weeks);
        r.fetched_ms = now_ms();
        Ok(r)
    })();
    (key, res)
}

/// The store with these regions brought up to date (those 12 hours old or never read); the text: the regions whose
/// refresh failed.
async fn refreshed(keys: &[String]) -> anyhow::Result<(Arc<Store>, String)> {
    let _g = gate().lock().await;
    let mut cur = mem().lock().clone();
    if cur.is_none() {
        let read = tokio::task::spawn_blocking(|| std::fs::read(store_path()).ok().and_then(|b| serde_json::from_slice::<Store>(&b).ok())).await?;
        cur = Some(Arc::new(read.unwrap_or_default()));
    }
    let cur = cur.unwrap_or_default();
    let now = now_ms();
    let stale: Vec<String> = keys
        .iter()
        .filter(|k| cur.regions.get(*k).is_none_or(|r| now - r.fetched_ms >= REFRESH_MS || r.weeks.is_empty()))
        .cloned()
        .collect();
    if stale.is_empty() {
        *mem().lock() = Some(cur.clone());
        return Ok((cur, String::new()));
    }
    let jobs = stale.into_iter().map(|k| {
        let r = cur.regions.get(&k).cloned().unwrap_or_default();
        fetch_region(k, r)
    });
    let mut st = (*cur).clone();
    let mut failed = vec![];
    let mut changed = false;
    for (k, res) in futures::future::join_all(jobs).await {
        match res {
            Ok(r) => {
                st.regions.insert(k, r);
                changed = true;
            }
            Err(e) => {
                log::warn!("[geo] {e:#}");
                failed.push(format!("{e:#}"));
            }
        }
    }
    let st = Arc::new(st);
    if changed {
        let bytes = serde_json::to_vec(&*st)?;
        tokio::task::spawn_blocking(move || dw_core::paths::write_atomic(&store_path(), &bytes)).await??;
    }
    *mem().lock() = Some(st.clone());
    let error = match failed.len() {
        0 => String::new(),
        1 => failed.remove(0),
        n => format!("{} (and {} other regions)", failed[0], n - 1),
    };
    Ok((st, error))
}

// ------------------------------------------------------------------------------------------------ the view
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct CropsArgs {
    /// Region keys ("USA-16-MAIZ").
    pub regions: Vec<String>,
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WeekPoint {
    pub year: u32,
    pub week: u32,
    pub vhi: f32,
    /// The mean VHI of this week of the year over the earlier years.
    pub normal: Option<f32>,
}

#[derive(Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct CropHealth {
    pub key: String,
    /// NOAA's name of the province.
    pub name: String,
    /// The last week measured (0 when none).
    pub year: u32,
    pub week: u32,
    /// Its first and last day ("YYYY-MM-DD").
    pub from: String,
    pub to: String,
    pub vci: f32,
    pub tci: f32,
    pub vhi: f32,
    /// VHI four weeks earlier.
    pub vhi4: Option<f32>,
    /// VHI of the same week a year earlier.
    pub last_year: Option<f32>,
    /// The mean VHI of this week of the year over the earlier years, and how many years that is.
    pub normal: Option<f32>,
    pub years: u32,
    /// The share of earlier years whose VHI for this week was lower (0 to 1).
    pub rank: Option<f32>,
    /// The last two years, week by week.
    pub series: Vec<WeekPoint>,
}

#[derive(Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Crops {
    pub regions: Vec<CropHealth>,
    /// Regions whose refresh failed (their stored weeks are shown).
    pub error: String,
}

/// The first and last day of NOAA's week `week` of `year` (week n: days of the year 7n-6 to 7n).
pub fn week_days(year: u32, week: u32) -> (String, String) {
    let Some(jan1) = chrono::NaiveDate::from_ymd_opt(year as i32, 1, 1) else { return Default::default() };
    let a = jan1 + chrono::Duration::days(7 * (week as i64 - 1));
    let b = a + chrono::Duration::days(6);
    (a.format("%Y-%m-%d").to_string(), b.format("%Y-%m-%d").to_string())
}

/// Two decimals are all NOAA gives.
fn r2(v: f32) -> f32 {
    (v * 100.0).round() / 100.0
}

fn view(key: &str, r: &Region) -> CropHealth {
    let Some((&last, &[vci, tci, vhi])) = r.weeks.iter().next_back() else {
        return CropHealth { key: key.into(), name: r.name.clone(), ..Default::default() };
    };
    let (year, week) = (last / 100, last % 100);
    // this week of the year in the earlier years; each week's normal for the series
    let mut by_week: BTreeMap<u32, Vec<(u32, f32)>> = BTreeMap::new();
    for (&w, v) in &r.weeks {
        by_week.entry(w % 100).or_default().push((w / 100, v[2]));
    }
    let normal_of = |y: u32, wk: u32| -> (Option<f32>, u32) {
        let past: Vec<f32> = by_week.get(&wk).map(|l| l.iter().filter(|(yy, _)| *yy < y).map(|(_, v)| *v).collect()).unwrap_or_default();
        if past.is_empty() {
            (None, 0)
        } else {
            (Some(r2(past.iter().sum::<f32>() / past.len() as f32)), past.len() as u32)
        }
    };
    let (normal, years) = normal_of(year, week);
    let earlier: Vec<f32> = by_week.get(&week).map(|l| l.iter().filter(|(y, _)| *y < year).map(|(_, v)| *v).collect()).unwrap_or_default();
    let rank = (!earlier.is_empty()).then(|| r2(earlier.iter().filter(|v| **v < vhi).count() as f32 / earlier.len() as f32));
    let keys: Vec<WeekId> = r.weeks.keys().copied().collect();
    let vhi4 = keys.len().checked_sub(5).map(|i| r.weeks[&keys[i]][2]);
    let last_year = r.weeks.get(&((year - 1) * 100 + week)).map(|v| v[2]);
    let series = keys[keys.len().saturating_sub(SERIES_WEEKS)..]
        .iter()
        .map(|w| WeekPoint { year: w / 100, week: w % 100, vhi: r.weeks[w][2], normal: normal_of(w / 100, w % 100).0 })
        .collect();
    let (from, to) = week_days(year, week);
    CropHealth { key: key.into(), name: r.name.clone(), year, week, from, to, vci, tci, vhi, vhi4, last_year, normal, years, rank, series }
}

/// The crop regions of the Geo tab's sites (public/geo/sites.json, the file the page reads: built in).
fn site_regions() -> Vec<String> {
    let v: serde_json::Value = serde_json::from_str(include_str!("../../../../public/geo/sites.json")).unwrap_or_default();
    v.as_array().into_iter().flatten().filter_map(|s| s["vhp"].as_str().map(str::to_string)).collect()
}

pub async fn crops(a: CropsArgs) -> anyhow::Result<Crops> {
    // none asked (the background daemon): every crop region of the Geo tab's sites
    let asked = if a.regions.is_empty() { site_regions() } else { a.regions };
    let mut keys: Vec<String> = asked.into_iter().filter(|k| parse_key(k).is_some()).collect();
    keys.sort();
    keys.dedup();
    if keys.len() > MAX_REGIONS {
        bail!("too many regions ({}, at most {MAX_REGIONS})", keys.len());
    }
    let (st, error) = refreshed(&keys).await?;
    let regions = keys.iter().filter_map(|k| st.regions.get(k).map(|r| view(k, r))).collect();
    Ok(Crops { regions, error })
}

pub fn register(r: &mut Registry) {
    r.source(sources::Source {
        id: SOURCE_ID.into(),
        publisher: "NOAA STAR (Vegetation Health Products)".into(),
        hosts: vec![HOST.into()],
        access: sources::Access::Keyless,
        pace_ms: 300,
        parallel: 3,
        data: "Weekly satellite vegetation health (VHI, VCI, TCI) of the crop land of the main growing regions of grains \
               and softs, since 1982"
            .into(),
        terms: "Public data of the US National Oceanic and Atmospheric Administration (NOAA STAR), cited as \
                \"NOAA STAR Vegetation Health Products\""
            .into(),
        pages: vec!["geo/geo".into()],
        ..Default::default()
    });
    r.method("geo.crops", |a: CropsArgs| async move { crops(a).await });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_sites_name_their_regions() {
        let mut r = site_regions();
        r.sort();
        r.dedup();
        assert!(r.len() >= 20 && r.len() <= MAX_REGIONS, "{}", r.len());
        assert!(r.iter().all(|k| parse_key(k).is_some()));
    }

    const PAGE: &[u8] = b"Mean data for USA  Province= 16: Iowa,  from 2025 to 2026, weekly; version='GC_current'<br>for   area with 'MAIZ' <br>\n\
year,week, SMN,SMT,VCI,TCI, VHI<br>\n\
<tt><pre>2025, 47, 0.101,268.98, 63.74, 28.44, 46.09,\n\
2025,48, 0.102,269.10, 67.75, 27.68, 47.72,\n\
2026,48, 0.173,279.83, 89.21,  4.08, 46.65,\n\
2026,49,-1.000, -1.00, -1.00, -1.00, -1.00,\n\
</pre></tt>";

    #[test]
    fn parses_noaa_page() {
        let (name, w) = parse(PAGE).unwrap();
        assert_eq!(name, "Iowa");
        assert_eq!(w, vec![(202547, [63.74, 28.44, 46.09]), (202548, [67.75, 27.68, 47.72]), (202648, [89.21, 4.08, 46.65])]);
        assert!(parse(b"<html>Not found</html>").is_err());
        // Latin-1 names
        let (name, _) = parse(b"Mean data for VNM  Province= 8: T\xe2y Nguy\xean,  from 2026 VHI\n").unwrap();
        assert_eq!(name, "T\u{e2}y Nguy\u{ea}n");
    }

    #[test]
    fn region_keys() {
        assert_eq!(parse_key("USA-16-MAIZ"), Some(("USA", 16, "MAIZ")));
        for bad in ["usa-16-MAIZ", "USA-0-MAIZ", "USA-16-OATS", "USA-16", "USA-16-MAIZ-1", "US-16-MAIZ", "USA-x-MAIZ"] {
            assert_eq!(parse_key(bad), None, "{bad}");
        }
    }

    #[test]
    fn weeks_are_days_of_the_year() {
        assert_eq!(week_days(2026, 1), ("2026-01-01".into(), "2026-01-07".into()));
        assert_eq!(week_days(2026, 48), ("2026-11-26".into(), "2026-12-02".into()));
    }

    #[test]
    fn view_compares_with_the_same_week_of_earlier_years() {
        let mut r = Region { name: "Iowa".into(), ..Default::default() };
        for (y, v) in [(2022, 30.0), (2023, 50.0), (2024, 70.0), (2025, 60.0)] {
            r.weeks.insert(y * 100 + 48, [0.0, 0.0, v]);
        }
        for w in 44..48 {
            r.weeks.insert(2026 * 100 + w, [0.0, 0.0, 40.0 + w as f32]);
        }
        r.weeks.insert(202648, [61.0, 39.0, 55.0]);
        let v = view("USA-16-MAIZ", &r);
        assert_eq!((v.year, v.week, v.vhi), (2026, 48, 55.0));
        assert_eq!(v.normal, Some(52.5));
        assert_eq!(v.years, 4);
        assert_eq!(v.rank, Some(0.5));
        assert_eq!(v.last_year, Some(60.0));
        assert_eq!(v.vhi4, Some(84.0)); // week 44 of 2026
        assert_eq!(v.to, "2026-12-02");
        assert_eq!(v.series.last().unwrap(), &WeekPoint { year: 2026, week: 48, vhi: 55.0, normal: Some(52.5) });
    }

    #[tokio::test]
    async fn fetches_all_years_then_only_the_last() {
        use dw_core::net::testing::{self, FakeReply};
        let _g = testing::install(|_| FakeReply::text(PAGE.to_vec(), 200));
        let (k, r) = fetch_region("USA-16-MAIZ".into(), Region::default()).await;
        let r = r.unwrap();
        assert_eq!((k.as_str(), r.weeks.len()), ("USA-16-MAIZ", 3));
        let c = testing::calls();
        assert_eq!(c[0].param("year1").as_deref(), Some("1981"));
        assert_eq!(c[0].param("TagCropland").as_deref(), Some("MAIZ"));
        testing::clear_calls();
        let _ = fetch_region("USA-16-MAIZ".into(), r).await.1.unwrap();
        assert_eq!(testing::calls()[0].param("year1").as_deref(), Some("2025"));
    }
}
