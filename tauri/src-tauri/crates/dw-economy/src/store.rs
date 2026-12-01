//! Macro indicators by economy, real recorded values from official agencies, history back to 2000 where it exists (the
//! Qt app's macro::MacroStore). Data sets: BIS CBPOL (policy rates, monthly + daily) and WS_LONG_CPI, OECD QNA / LFS /
//! CLI / FINMARK / PRICES / INDSERV, World Bank WDI, ECB, Eurostat, Bank of Canada, SNB, e-Stat (key); over them the
//! statistics offices' own series (national.rs) and, until a series has its new period, the release calendar's figure.
//! Loading is progressive (one bulk request per data set, paced, cached on disk); pushes `macro` = `{ deep }` when a data
//! set arrived. `deep()`: the same data sets with their whole history (no start date), for the Data tab's importer.
use crate::banks;
use crate::national;
use crate::registry::{self, economies, economy, economy_for_currency, is_euro_member, rate_badge};
use crate::util::{add_months, col, csv, csv_each, fmt_date, ser_f64, ymd};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use dw_core::i18n::{tr, trf};
use dw_core::{events, net, settings, Access, Registry, Source};
use dw_news::official;
use parking_lot::Mutex;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as J};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

pub fn register_sources(r: &mut Registry) {
    let pages = |p: &[&str]| p.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    r.source(Source { id: "bis".into(), publisher: "Bank for International Settlements (BIS Data Portal)".into(), hosts: vec!["stats.bis.org".into()],
        access: Access::Keyless, pace_ms: 1500, data: "Central bank policy rates (WS_CBPOL, daily and monthly), consumer prices y/y (WS_LONG_CPI)".into(),
        terms: "BIS terms of use: free reuse with attribution (\"Source: BIS\"); no key; one bulk request per data set".into(),
        pages: pages(&["economy/macro", "economy/rates", "global/overview", "market/fundamental-heatmap", "market/markets-watch"]), ..Default::default() });
    r.source(Source { id: "oecd".into(), publisher: "OECD Data Explorer (SDMX API)".into(), hosts: vec!["sdmx.oecd.org".into()], access: Access::Keyless,
        pace_ms: 3500, data: "Quarterly GDP growth, monthly unemployment, business/consumer confidence, 10Y and 3M rates".into(),
        terms: "OECD terms: free reuse with attribution (CC BY 4.0); the API allows about 20 requests per minute, so requests are spaced 3.5 s and bulk (all countries at once)".into(),
        pages: pages(&["economy/macro", "market/fundamental-heatmap", "market/markets-watch"]), ..Default::default() });
    r.source(Source { id: "worldbank".into(), publisher: "World Bank (World Development Indicators API)".into(), hosts: vec!["api.worldbank.org".into()],
        access: Access::Keyless, pace_ms: 1000, data: "Annual GDP, GDP per capita, population, growth, unemployment, current account, government debt, FX reserves".into(),
        terms: "World Bank open data, CC BY 4.0; country/all requests only (lists are WAF-blocked)".into(),
        pages: pages(&["economy/macro", "market/fundamental-heatmap", "market/markets-watch"]), ..Default::default() });
    r.source(Source { id: "eurostat".into(), publisher: "Eurostat (dissemination API)".into(), hosts: vec!["ec.europa.eu".into()], access: Access::Keyless,
        pace_ms: 1500, data: "HICP excluding energy and food, annual rate, euro area".into(), terms: "Eurostat copyright notice: free reuse with the source acknowledged".into(),
        pages: pages(&["economy/macro", "market/fundamental-heatmap", "market/markets-watch"]), ..Default::default() });
    r.source(Source { id: "estat".into(), publisher: "Statistics Bureau of Japan (e-Stat API)".into(), hosts: vec!["api.e-stat.go.jp".into()], access: Access::Key,
        pace_ms: 3000, data: "CPI less fresh food and energy, y/y (table 0004052037)".into(),
        terms: "e-Stat terms: free use with credit; needs the user's application id (settings key keys.e-stat)".into(),
        pages: pages(&["economy/macro", "market/fundamental-heatmap", "market/markets-watch"]), key_name: "e-stat".into(), ..Default::default() });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
pub enum Ind {
    PolicyRate,
    GdpQoq,
    GdpYoy,
    Inflation,
    Unemployment,
    BusinessConf,
    ConsumerConf,
    Yield10y,
    Rate3m,
    GdpUsd,
    GdpPerCapita,
    Population,
    RealGrowth,
    InflationAnnual,
    UnemploymentAnnual,
    CurrentAccount,
    GovDebt,
    FxReserves,
    CoreInflation,
    RetailSalesYoy,
}
pub const ALL_IND: [Ind; 20] = [Ind::PolicyRate, Ind::GdpQoq, Ind::GdpYoy, Ind::Inflation, Ind::Unemployment, Ind::BusinessConf, Ind::ConsumerConf, Ind::Yield10y,
    Ind::Rate3m, Ind::GdpUsd, Ind::GdpPerCapita, Ind::Population, Ind::RealGrowth, Ind::InflationAnnual, Ind::UnemploymentAnnual, Ind::CurrentAccount, Ind::GovDebt,
    Ind::FxReserves, Ind::CoreInflation, Ind::RetailSalesYoy];

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Point {
    pub date: NaiveDate,
    #[serde(serialize_with = "ser_f64")]
    pub value: f64,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Series {
    pub ind: Ind,
    pub iso2: String,
    pub pts: Vec<Point>,
    /// 'D' 'M' 'Q' 'A'
    pub freq: char,
    pub source: String,
    pub dataset: String,
}
impl Default for Series {
    fn default() -> Self {
        Series { ind: Ind::PolicyRate, iso2: String::new(), pts: vec![], freq: 'M', source: String::new(), dataset: String::new() }
    }
}
impl Series {
    pub fn ok(&self) -> bool {
        !self.pts.is_empty()
    }
    pub fn last(&self) -> Point {
        self.pts.last().cloned().unwrap_or(Point { date: NaiveDate::MIN, value: f64::NAN })
    }
    pub fn prior(&self) -> Point {
        if self.pts.len() < 2 { Point { date: NaiveDate::MIN, value: f64::NAN } } else { self.pts[self.pts.len() - 2].clone() }
    }
}

#[derive(Clone, Debug)]
pub struct CalendarFigure {
    pub iso2: String,
    pub ind: Ind,
    pub period: NaiveDate,
    pub freq: char,
    pub value: f64,
    pub source: String,
    pub published: DateTime<Utc>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Latest {
    #[serde(serialize_with = "ser_f64")]
    pub value: f64,
    #[serde(serialize_with = "ser_f64")]
    pub prior: f64,
    pub period: Option<NaiveDate>,
    pub freq: char,
    pub source: String,
}
impl Default for Latest {
    fn default() -> Self {
        Latest { value: f64::NAN, prior: f64::NAN, period: None, freq: 'M', source: String::new() }
    }
}
impl Latest {
    pub fn valid(&self) -> bool {
        self.value.is_finite()
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IndicatorInfo {
    pub ind: Ind,
    pub name: String,
    pub short_name: String,
    pub unit: &'static str,
    pub decimals: i32,
    pub good_when_up: i32,
    pub level: bool,
    pub source: &'static str,
    pub note: String,
}
pub fn info(i: Ind) -> IndicatorInfo {
    let (name, short, unit, dec, good, level, source, note): (&str, &str, &'static str, i32, i32, bool, &'static str, &str) = match i {
        Ind::PolicyRate => ("Interest Rate", "POLICY RATE", "%", 2, 0, false, "BIS", "Central bank policy rate. BIS policy-rate series (monthly history, daily latest); the central bank's own feed overrides it where the app follows the bank."),
        Ind::GdpQoq => ("GDP (Quarter q/q)", "GDP Q/Q", "%", 1, 1, false, "OECD", "Real GDP, quarter on quarter growth, seasonally adjusted, not annualised (OECD Quarterly National Accounts)."),
        Ind::GdpYoy => ("GDP (Annual y/y)", "GDP Y/Y", "%", 1, 1, false, "OECD", "Real GDP, growth over the same quarter of the previous year (OECD Quarterly National Accounts)."),
        Ind::Inflation => ("Inflation Rate (Annual)", "INFLATION", "%", 1, -1, false, "BIS", "Consumer prices, year-on-year change, as the statistics office publishes it (BLS, Eurostat, ONS, Statistics Bureau of Japan, BFS, Statistics Canada, ABS); elsewhere and for the older history, the BIS long series."),
        Ind::Unemployment => ("Unemployment Rate", "UNEMPLOYMENT", "%", 1, -1, false, "OECD", "Unemployment rate, % of labour force, seasonally adjusted, as the statistics office publishes it (BLS, ONS, SECO, Statistics Canada, ABS); elsewhere the OECD's series (quarterly for New Zealand)."),
        Ind::BusinessConf => ("Business Confidence (OECD)", "BUSINESS CONF.", "", 1, 1, false, "OECD", "OECD business confidence indicator, amplitude adjusted (100 = long-term average). Shown in place of a PMI: S&P Global / ISM PMIs have no free source."),
        Ind::ConsumerConf => ("Consumer Confidence (OECD)", "CONSUMER CONF.", "", 1, 1, false, "OECD", "OECD consumer confidence indicator, amplitude adjusted (100 = long-term average)."),
        Ind::Yield10y => ("10Y Government Yield", "10Y GOV. YIELD", "%", 2, 0, false, "OECD", "Long-term (10-year) government bond yield, monthly average (OECD Financial market statistics)."),
        Ind::Rate3m => ("3M Interbank Rate", "3M RATE", "%", 2, 0, false, "OECD", "Short-term (3-month) interbank rate, monthly average (OECD Financial market statistics)."),
        Ind::GdpUsd => ("GDP", "GDP", "USD", 2, 1, true, "World Bank", "GDP at current US$ (World Bank WDI NY.GDP.MKTP.CD)."),
        Ind::GdpPerCapita => ("GDP per Capita", "GDP PER CAPITA", "USD", 0, 1, true, "World Bank", "GDP per capita, current US$ (World Bank WDI NY.GDP.PCAP.CD)."),
        Ind::Population => ("Population", "POPULATION", "", 1, 0, true, "World Bank", "Total population (World Bank WDI SP.POP.TOTL)."),
        Ind::RealGrowth => ("Real GDP Growth", "REAL GDP GROWTH", "%", 1, 1, false, "World Bank", "Real GDP growth, annual % (World Bank WDI NY.GDP.MKTP.KD.ZG)."),
        Ind::InflationAnnual => ("Inflation (Annual Average)", "INFLATION", "%", 1, -1, false, "World Bank", "Consumer prices, annual average % (World Bank WDI FP.CPI.TOTL.ZG)."),
        Ind::UnemploymentAnnual => ("Unemployment (ILO, Annual)", "UNEMPLOYMENT", "%", 1, -1, false, "World Bank", "Unemployment, % of labour force, ILO modelled estimate (World Bank WDI SL.UEM.TOTL.ZS)."),
        Ind::CurrentAccount => ("Current Account (% of GDP)", "CURRENT ACCOUNT", "%", 1, 1, false, "World Bank", "Current account balance, % of GDP (World Bank WDI BN.CAB.XOKA.GD.ZS)."),
        Ind::GovDebt => ("Gov. Debt / GDP", "GOV. DEBT / GDP", "%", 0, -1, false, "World Bank", "Central government debt, total, % of GDP (World Bank WDI GC.DOD.TOTL.GD.ZS)."),
        Ind::FxReserves => ("FX Reserves", "FX RESERVES", "USD", 2, 1, true, "World Bank", "Total reserves including gold, current US$ (World Bank WDI FI.RES.TOTL.CD)."),
        Ind::CoreInflation => ("Core Inflation Rate (Annual)", "CORE INFLATION", "%", 1, -1, false, "OECD", "Core consumer prices, year-on-year, in each country's own definition: BLS less food and energy, Eurostat less energy and food, ONS less energy, food, alcohol and tobacco, Japan less fresh food, BoC CPI-XFET, BFS core inflation 1 via the SNB, ABS trimmed mean; elsewhere the OECD's (less food and energy)."),
        Ind::RetailSalesYoy => ("Retail Sales (Annual y/y)", "RETAIL SALES", "%", 1, 1, false, "OECD", "Retail trade volume, seasonally adjusted, change over 12 months, computed by Deepwater from the OECD index (quarterly where no monthly series exists). Australia: ABS household spending at current prices, which replaced retail trade in 2025."),
    };
    IndicatorInfo { ind: i, name: tr("economy", name), short_name: tr("economy", short), unit, decimals: dec, good_when_up: good, level, source, note: tr("economy", note) }
}

fn money(v: f64) -> String {
    let a = v.abs();
    let s = if v < 0.0 { "-$" } else { "$" };
    if a >= 1e12 {
        format!("{s}{:.2}T", a / 1e12)
    } else if a >= 1e9 {
        format!("{s}{:.2}B", a / 1e9)
    } else if a >= 1e6 {
        format!("{s}{:.2}M", a / 1e6)
    } else {
        format!("{s}{}", crate::util::grouped(a, 0))
    }
}
/// "3.7%", "$30.77T", "341.8M", "100.4"; "—" when not finite.
pub fn format_value(i: Ind, v: f64) -> String {
    if !v.is_finite() {
        return "—".into();
    }
    let inf = info(i);
    if i == Ind::GdpPerCapita {
        return format!("{}${}", if v < 0.0 { "-" } else { "" }, crate::util::grouped(v.abs(), 0));
    }
    if inf.unit == "USD" {
        return money(v);
    }
    if i == Ind::Population {
        if v >= 1e9 {
            return format!("{:.2}B", v / 1e9);
        }
        if v >= 1e6 {
            return format!("{:.1}M", v / 1e6);
        }
        return format!("{}K", crate::util::grouped(v / 1e3, 1));
    }
    let v = if v.abs() * 10f64.powi(inf.decimals) < 0.5 { 0.0 } else { v };
    let d = inf.decimals as usize;
    if inf.unit == "%" { format!("{v:.d$}%") } else { format!("{v:.d$}") }
}
/// "Sep 2026", "Q3 2026", "2025", "12 Nov 2026".
pub fn format_period(d: Option<NaiveDate>, freq: char) -> String {
    let Some(d) = d.filter(|d| *d != NaiveDate::MIN) else { return "—".into() };
    match freq {
        'A' => d.year().to_string(),
        'Q' => trf("economy", "Q%1 %2", &[&((d.month() - 1) / 3 + 1).to_string(), &d.year().to_string()]),
        'D' => fmt_date(d, "d MMM yyyy"),
        _ => fmt_date(d, "MMM yyyy"),
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PolicyRate {
    #[serde(serialize_with = "ser_f64")]
    pub rate: f64,
    pub as_of: Option<NaiveDate>,
    pub badge: String,
    pub source_name: String,
    pub fetched: Option<DateTime<Utc>>,
}
impl Default for PolicyRate {
    fn default() -> Self {
        PolicyRate { rate: f64::NAN, as_of: None, badge: String::new(), source_name: String::new(), fetched: None }
    }
}
impl PolicyRate {
    pub fn valid(&self) -> bool {
        self.rate.is_finite()
    }
}

#[derive(Clone, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CurrencyMacro {
    pub currency: String,
    pub iso2: String,
    pub policy: PolicyRate,
    pub gdp_qoq: Latest,
    pub inflation: Latest,
    pub unemployment: Latest,
    pub business_confidence: Latest,
    pub consumer_confidence: Latest,
    pub yield10y: Latest,
    /// PMI composite (S&P Global) has no free source: always invalid, shown "—" with pmiNote.
    pub pmi_composite: Latest,
    pub core_inflation: Latest,
    pub retail_sales: Latest,
    pub pmi_note: String,
}

type Data = HashMap<String, HashMap<Ind, Series>>;

#[derive(Default)]
pub struct Store {
    deep: bool,
    data: Data,
    national: Data,
    readings: HashMap<String, HashMap<Ind, HashMap<String, Series>>>,
    calendar: HashMap<String, HashMap<Ind, CalendarFigure>>,
    national_pending: HashMap<String, i32>,
    bis_daily: HashMap<String, Point>,
    bis_daily_fetched: Option<DateTime<Utc>>,
    loaded: HashSet<String>,
    started: HashMap<String, i64>,
    retry_at: HashMap<String, i64>,
    pending: i32,
    parsing: i32,
    error: String,
    calendar_watched: bool,
}

fn cell(deep: bool) -> &'static Mutex<Store> {
    static S: OnceLock<Mutex<Store>> = OnceLock::new();
    static D: OnceLock<Mutex<Store>> = OnceLock::new();
    if deep { D.get_or_init(|| Mutex::new(Store { deep: true, ..Default::default() })) } else { S.get_or_init(Default::default) }
}
pub fn store() -> &'static Mutex<Store> {
    cell(false)
}

fn changed(deep: bool) {
    events::emit("macro", json!({ "deep": deep }));
}

/// The request URL, start dates removed for the deep store.
fn u(deep: bool, url: &str) -> String {
    if !deep {
        return url.to_string();
    }
    static START: OnceLock<Regex> = OnceLock::new();
    static OTHER: OnceLock<Regex> = OnceLock::new();
    let mut x = START.get_or_init(|| Regex::new(r"startPeriod=[^&]*&?").unwrap()).replace_all(url, "").into_owned();
    x = OTHER.get_or_init(|| Regex::new(r"[?&](start_date|fromDate)=[^&]*").unwrap()).replace_all(&x, "").into_owned();
    x = x.replace("date=2000:", "date=1960:");
    while x.ends_with('?') || x.ends_with('&') {
        x.pop();
    }
    x
}

fn period_date(p: &str) -> Option<(NaiveDate, char)> {
    let b = p.as_bytes();
    match b.len() {
        10 => crate::util::ymd(p[..4].parse().ok()?, p[5..7].parse().ok()?, p[8..10].parse().ok()?).map(|d| (d, 'D')),
        7 if b[4] == b'-' && b[5] == b'Q' => ymd(p[..4].parse().ok()?, (p[6..].parse::<u32>().ok()? - 1) * 3 + 1, 1).map(|d| (d, 'Q')),
        7 => ymd(p[..4].parse().ok()?, p[5..].parse().ok()?, 1).map(|d| (d, 'M')),
        4 => ymd(p.parse().ok()?, 1, 1).map(|d| (d, 'A')),
        _ => None,
    }
}
fn sort_series(d: &mut Data) {
    for m in d.values_mut() {
        for s in m.values_mut() {
            s.pts.sort_by(|a, b| a.date.cmp(&b.date));
            let mut u: Vec<Point> = Vec::with_capacity(s.pts.len());
            for p in s.pts.drain(..) {
                match u.last_mut() {
                    Some(l) if l.date == p.date => *l = p,
                    _ => u.push(p),
                }
            }
            s.pts = u;
        }
    }
}

/// BIS CSV detail=dataonly: FREQ,REF_AREA,[UNIT_MEASURE,]TIME_PERIOD,OBS_VALUE.
pub fn parse_bis(body: &[u8], ind: Ind, policy: bool) -> Data {
    let mut d = Data::new();
    let mut area_to: HashMap<String, Vec<&str>> = HashMap::new();
    for e in economies() {
        if policy {
            if !e.bis.is_empty() {
                area_to.entry(e.bis.into()).or_default().push(e.iso2);
            }
        } else {
            area_to.entry(e.iso2.to_uppercase()).or_default().push(e.iso2);
        }
    }
    if !policy {
        area_to.insert("XM".into(), vec!["ez"]);
    }
    let us_mid = ymd(2008, 12, 16).unwrap();
    // the header's columns; None after a header without them (nothing read)
    let mut cols: Option<Option<(usize, usize, usize)>> = None;
    csv_each(body, b',', |row| {
        let Some(c) = cols else {
            cols = Some(match (col(row, "REF_AREA"), col(row, "TIME_PERIOD"), col(row, "OBS_VALUE")) {
                (Some(a), Some(t), Some(v)) => Some((a, t, v)),
                _ => None,
            });
            return;
        };
        let Some((ia, it, iv)) = c else { return };
        if row.len() <= ia.max(it).max(iv) {
            return;
        }
        let Ok(v) = row[iv].parse::<f64>() else { return };
        if !v.is_finite() {
            return;
        }
        let Some((dt, f)) = period_date(&row[it]) else { return };
        let val = if policy && row[ia] == "US" && dt >= us_mid { v + 0.125 } else { v };
        for iso in area_to.get(&row[ia]).into_iter().flatten() {
            let s = d.entry(iso.to_string()).or_default().entry(ind).or_insert_with(|| Series {
                ind, iso2: iso.to_string(), freq: f, source: "BIS".into(), dataset: if policy { "WS_CBPOL".into() } else { "WS_LONG_CPI".into() }, ..Default::default()
            });
            s.freq = f;
            s.pts.push(Point { date: dt, value: val });
        }
    });
    sort_series(&mut d);
    d
}

/// OECD SDMX CSV (format=csv): column codes; `pick` maps a code of column `col` to an indicator.
pub fn parse_oecd(body: &[u8], colname: &str, pick: &[(&str, Ind)], dataset: &str) -> Data {
    let mut d = Data::new();
    let mut area_to: HashMap<&str, &str> = HashMap::new();
    for e in economies() {
        if !e.oecd.is_empty() {
            area_to.insert(e.oecd, e.iso2);
        }
        area_to.entry(e.iso3).or_insert(e.iso2);
    }
    area_to.insert("EA20", "ez");
    area_to.insert("EA", "ez");
    area_to.remove("EMU");
    // the header's columns; None after a header without them (nothing read)
    let mut cols: Option<Option<(usize, usize, usize, usize)>> = None;
    csv_each(body, b',', |row| {
        let Some(c) = cols else {
            cols = Some(match (col(row, "REF_AREA"), col(row, "TIME_PERIOD"), col(row, "OBS_VALUE"), col(row, colname)) {
                (Some(a), Some(t), Some(v), Some(c)) => Some((a, t, v, c)),
                _ => None,
            });
            return;
        };
        let Some((ia, it, iv, ic)) = c else { return };
        if row.len() <= ia.max(it).max(iv).max(ic) {
            return;
        }
        let Some((_, ind)) = pick.iter().find(|(c, _)| *c == row[ic]) else { return };
        let Some(iso) = area_to.get(row[ia].as_str()) else { return };
        let Ok(v) = row[iv].parse::<f64>() else { return };
        if !v.is_finite() {
            return;
        }
        let Some((dt, f)) = period_date(&row[it]) else { return };
        let s = d.entry(iso.to_string()).or_default().entry(*ind).or_insert_with(|| Series {
            ind: *ind, iso2: iso.to_string(), freq: f, source: "OECD".into(), dataset: dataset.into(), ..Default::default()
        });
        s.freq = f;
        s.pts.push(Point { date: dt, value: v });
    });
    sort_series(&mut d);
    d
}

pub fn parse_wb(body: &[u8], ind: Ind, code: &str) -> Data {
    /// The three fields read of a row (the others, the nested indicator and country among them, are skipped unread).
    #[derive(Deserialize)]
    struct Row {
        #[serde(default)]
        value: J,
        #[serde(default)]
        countryiso3code: J,
        #[serde(default)]
        date: J,
    }
    let mut d = Data::new();
    // [page info, rows]: read as rows of three fields, not as a whole JSON tree (~17 000 objects of ten fields); an
    // answer of another shape goes through the tree as before
    let rows: Vec<Row> = match serde_json::from_slice::<(serde::de::IgnoredAny, Option<Vec<Row>>)>(body) {
        Ok((_, rows)) => rows.unwrap_or_default(),
        Err(_) => {
            let doc: J = serde_json::from_slice(body).unwrap_or(J::Null);
            let Some(arr) = doc.as_array().filter(|a| a.len() >= 2) else { return d };
            arr[1]
                .as_array()
                .into_iter()
                .flatten()
                .map(|o| Row { value: o["value"].clone(), countryiso3code: o["countryiso3code"].clone(), date: o["date"].clone() })
                .collect()
        }
    };
    let iso3_to: HashMap<&str, &str> = economies().iter().map(|e| (e.iso3, e.iso2)).collect();
    for o in &rows {
        let Some(v) = o.value.as_f64() else { continue };
        let Some(iso) = o.countryiso3code.as_str().and_then(|c| iso3_to.get(c)) else { continue };
        let Some(y) = o.date.as_str().and_then(|y| y.parse::<i32>().ok()) else { continue };
        let s = d.entry(iso.to_string()).or_default().entry(ind).or_insert_with(|| Series {
            ind, iso2: iso.to_string(), freq: 'A', source: "World Bank".into(), dataset: format!("WDI {code}"), ..Default::default()
        });
        s.pts.push(Point { date: ymd(y, 1, 1).unwrap(), value: v });
    }
    sort_series(&mut d);
    d
}

impl Store {
    fn remember(&mut self, iso2: &str, s: &Series) {
        const EIGHT: [&str; 8] = ["us", "ez", "gb", "jp", "ch", "ca", "au", "nz"];
        if self.deep || !s.ok() || !EIGHT.contains(&iso2) || !matches!(s.ind, Ind::Inflation | Ind::CoreInflation | Ind::Unemployment | Ind::GdpQoq) {
            return;
        }
        self.readings.entry(iso2.into()).or_default().entry(s.ind).or_default().insert(s.source.clone(), s.clone());
    }
    fn merge(&mut self, add: Data, key: &str) {
        for (iso, m) in add {
            for (ind, s) in m {
                self.remember(&iso, &s);
                self.data.entry(iso.clone()).or_default().insert(ind, s);
            }
        }
        self.loaded.insert(key.into());
        if self.parsing > 0 {
            self.parsing -= 1;
        }
        self.apply_national();
    }
    fn failed(&mut self, key: &str) {
        self.retry_at.insert(key.into(), Utc::now().timestamp_millis() + 5 * 60 * 1000);
    }
    fn apply_national(&mut self) {
        if self.deep {
            return;
        }
        let nat = self.national.clone();
        for (iso, m) in nat {
            for (ind, s) in m {
                let instead = national::DEFS.iter().any(|d| d.iso2 == iso && d.ind == ind && d.instead);
                let cur = self.data.entry(iso.clone()).or_default().entry(ind).or_default();
                *cur = national::overlay(cur, &s, instead);
            }
        }
    }
    /// Replaces a series only if the new one ends later (keeping the older history before it).
    fn put_if_fresher(&mut self, iso: &str, s: Series) {
        if !s.ok() {
            return;
        }
        self.remember(iso, &s);
        let nat_src = self.national.get(iso).and_then(|m| m.get(&s.ind)).filter(|n| n.ok()).map(|n| n.source.clone());
        let cur = self.data.entry(iso.into()).or_default().entry(s.ind).or_default();
        if nat_src.as_deref() == Some(cur.source.as_str()) {
            *cur = Series::default();
        }
        if !cur.ok() || s.last().date > cur.last().date {
            let mut merged = s.clone();
            if cur.ok() && cur.freq == s.freq {
                let first = s.pts[0].date;
                let head: Vec<Point> = cur.pts.iter().filter(|p| p.date < first).cloned().collect();
                if !head.is_empty() {
                    merged.dataset = format!("{} (history: {} {})", s.dataset, cur.source, cur.dataset);
                }
                let mut pts = head;
                pts.extend(s.pts);
                merged.pts = pts;
            }
            *cur = merged;
        }
        self.apply_national();
    }

    pub fn series(&self, iso2: &str, i: Ind) -> Series {
        let iso = iso2.to_lowercase();
        let mut s = self.data.get(&iso).and_then(|m| m.get(&i)).cloned().unwrap_or_default();
        if let Some(f) = self.calendar.get(&iso).and_then(|m| m.get(&i)) {
            s = national::with_flash(&s, f, &Utc::now());
        }
        if i == Ind::PolicyRate {
            let pr = self.policy_rate(&iso);
            if let (true, Some(as_of)) = (pr.valid(), pr.as_of) {
                let m = ymd(as_of.year(), as_of.month(), 1).unwrap();
                if s.pts.last().map(|l| l.date == m).unwrap_or(false) {
                    s.pts.last_mut().unwrap().value = pr.rate;
                } else if s.pts.last().map(|l| l.date < m).unwrap_or(true) {
                    s.pts.push(Point { date: m, value: pr.rate });
                }
                s.ind = i;
                s.iso2 = iso.clone();
                s.freq = 'M';
                if s.source.is_empty() {
                    s.source = pr.badge;
                }
            }
        }
        s
    }
    pub fn raw_series(&self, iso2: &str, i: Ind) -> Series {
        self.data.get(&iso2.to_lowercase()).and_then(|m| m.get(&i)).cloned().unwrap_or_default()
    }
    pub fn other_readings(&self, iso2: &str, i: Ind) -> Vec<Series> {
        self.readings.get(&iso2.to_lowercase()).and_then(|m| m.get(&i)).map(|m| m.values().cloned().collect()).unwrap_or_default()
    }
    pub fn bis_daily(&self, iso2: &str) -> Option<Point> {
        self.bis_daily.get(&iso2.to_lowercase()).cloned()
    }
    pub fn latest(&self, iso2: &str, i: Ind) -> Latest {
        let mut l = Latest::default();
        if i == Ind::PolicyRate {
            let pr = self.policy_rate(iso2);
            l.value = pr.rate;
            l.period = pr.as_of;
            l.freq = 'D';
            l.source = pr.badge;
            let s = self.raw_series(iso2, i);
            for p in s.pts.iter().rev() {
                if (p.value - pr.rate).abs() > 1e-9 {
                    l.prior = p.value;
                    break;
                }
            }
            return l;
        }
        let s = self.series(iso2, i);
        if !s.ok() {
            return l;
        }
        l.value = s.last().value;
        l.prior = s.prior().value;
        l.period = Some(s.last().date);
        l.freq = s.freq;
        l.source = s.source;
        l
    }
    /// Central-bank feed (banks.rs) else BIS daily else BIS monthly else invalid.
    pub fn policy_rate(&self, iso2: &str) -> PolicyRate {
        let mut pr = PolicyRate::default();
        let Some(e) = economy(iso2) else { return pr };
        pr.badge = rate_badge(e);
        if !e.bank.is_empty() {
            if let Some(b) = banks::bank(e.bank).filter(|b| b.rate.is_finite()) {
                pr.rate = b.rate;
                pr.as_of = b.rate_as_of;
                pr.source_name = b.rate_source.clone();
                pr.fetched = b.rate_fetched;
                return pr;
            }
        }
        if let Some(p) = self.bis_daily.get(e.iso2) {
            pr.rate = p.value;
            pr.as_of = Some(p.date);
            pr.fetched = self.bis_daily_fetched;
            pr.source_name = tr("economy", "BIS central bank policy rates (daily)");
            if pr.badge == "WB" {
                pr.badge = "BIS".into();
            }
            return pr;
        }
        let s = self.raw_series(e.iso2, Ind::PolicyRate);
        if s.ok() {
            pr.rate = s.last().value;
            pr.as_of = Some(s.last().date);
            pr.source_name = tr("economy", "BIS central bank policy rates (monthly)");
        }
        pr
    }
    pub fn for_currency(&self, ccy: &str) -> CurrencyMacro {
        let mut c = CurrencyMacro {
            currency: ccy.to_uppercase(),
            pmi_note: tr("economy", "PMI composite (S&P Global) has no free source; OECD business confidence is the closest official series."),
            ..Default::default()
        };
        let Some(e) = economy_for_currency(ccy) else { return c };
        c.iso2 = e.iso2.into();
        c.policy = self.policy_rate(e.iso2);
        c.gdp_qoq = self.latest(e.iso2, Ind::GdpQoq);
        c.inflation = self.latest(e.iso2, Ind::Inflation);
        c.unemployment = self.latest(e.iso2, Ind::Unemployment);
        if !c.unemployment.valid() {
            c.unemployment = self.latest(e.iso2, Ind::UnemploymentAnnual);
        }
        c.business_confidence = self.latest(e.iso2, Ind::BusinessConf);
        c.consumer_confidence = self.latest(e.iso2, Ind::ConsumerConf);
        c.yield10y = self.latest(e.iso2, Ind::Yield10y);
        c.core_inflation = self.latest(e.iso2, Ind::CoreInflation);
        c.retail_sales = self.latest(e.iso2, Ind::RetailSalesYoy);
        c
    }
    pub fn loading(&self) -> bool {
        self.pending + self.parsing > 0
    }
    pub fn national_loading(&self, iso2: &str) -> bool {
        self.national_pending.get(&iso2.to_lowercase()).copied().unwrap_or(0) > 0
    }
    pub fn datasets_loaded(&self) -> usize {
        self.loaded.len()
    }
    pub fn last_error(&self) -> String {
        self.error.clone()
    }
    pub fn coverage(&self) -> Coverage {
        let mut c = Coverage { economies: economies().len(), monthly: 0, live_feeds: 0 };
        for e in economies() {
            let m = self.data.get(e.iso2);
            let monthly = [Ind::Inflation, Ind::Unemployment, Ind::PolicyRate, Ind::BusinessConf]
                .iter()
                .any(|k| m.and_then(|m| m.get(k)).map(|s| s.ok() && s.freq == 'M').unwrap_or(false));
            if monthly {
                c.monthly += 1;
            }
            if is_euro_member(e) {
                continue;
            }
            if self.bis_daily.contains_key(e.iso2) || (!e.bank.is_empty() && banks::bank(e.bank).is_some()) {
                c.live_feeds += 1;
            }
        }
        c
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Coverage {
    pub economies: usize,
    pub monthly: usize,
    pub live_feeds: usize,
}

// ------------------------------------------------------------------------------------------------ loading
/// Starts every data set once; later calls refresh the stale ones. Idempotent.
pub fn ensure_loaded(deep: bool) {
    let now = Utc::now().timestamp_millis();
    const H: i64 = 3600 * 1000;
    let mut due_list: Vec<&'static str> = vec![];
    {
        let mut s = cell(deep).lock();
        let mut due = |k: &'static str, every: i64| {
            if let Some(r) = s.retry_at.get(k).copied() {
                if now < r {
                    return;
                }
                s.retry_at.remove(k);
            } else if s.started.get(k).map(|t| now - t < every).unwrap_or(false) {
                return;
            }
            s.started.insert(k.into(), now);
            due_list.push(k);
        };
        if !deep {
            due("bis.cbpol.d", 3 * H);
        }
        for k in ["bis.cbpol.m", "bis.cpi", "oecd.qna", "oecd.lfs", "oecd.cli", "oecd.fin", "core-retail"] {
            due(k, 12 * H);
        }
        for (_, code) in WB {
            due(code, 24 * H);
        }
        if !deep {
            due("oecd.lfs.q", 12 * H);
            due("national", 3 * H);
        }
    }
    banks::ensure_loaded();
    for k in due_list {
        tokio::spawn(load(deep, k));
    }
    if !deep {
        let watch = {
            let mut s = store().lock();
            let w = !s.calendar_watched;
            s.calendar_watched = true;
            w
        };
        if watch {
            tokio::spawn(async {
                read_calendar();
                let mut rx = events::subscribe();
                loop {
                    match rx.recv().await {
                        Ok(e) if e.topic == "calendar" => read_calendar(),
                        Ok(e) if e.topic == "calendar.actual" => {
                            // a figure read at the office itself: its copy of the whole series is fresh in the cache
                            if e.payload["quality"].as_i64() == Some(9) {
                                if let Some(c) = e.payload["currency"].as_str().and_then(economy_for_currency) {
                                    tokio::spawn(load_national(Some(c.iso2.to_string())));
                                }
                            }
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                        _ => {}
                    }
                }
            });
        }
    }
}

const WB: [(Ind, &str); 9] = [
    (Ind::GdpUsd, "NY.GDP.MKTP.CD"), (Ind::GdpPerCapita, "NY.GDP.PCAP.CD"), (Ind::Population, "SP.POP.TOTL"), (Ind::RealGrowth, "NY.GDP.MKTP.KD.ZG"),
    (Ind::InflationAnnual, "FP.CPI.TOTL.ZG"), (Ind::UnemploymentAnnual, "SL.UEM.TOTL.ZS"), (Ind::CurrentAccount, "BN.CAB.XOKA.GD.ZS"),
    (Ind::GovDebt, "GC.DOD.TOTL.GD.ZS"), (Ind::FxReserves, "FI.RES.TOTL.CD"),
];

async fn load(deep: bool, key: &'static str) {
    match key {
        "bis.cbpol.d" => load_bis_daily().await,
        "bis.cbpol.m" => {
            load_bis(deep, key, "https://stats.bis.org/api/v1/data/WS_CBPOL/M/all?startPeriod=2000-01&format=csv&detail=dataonly", Ind::PolicyRate, true, "BIS policy rates").await
        }
        "bis.cpi" => {
            load_bis(deep, key, "https://stats.bis.org/api/v1/data/WS_LONG_CPI/M..771/all?startPeriod=2000-01&format=csv&detail=dataonly", Ind::Inflation, false, "BIS consumer prices").await
        }
        "oecd.qna" => load_oecd(deep, key, "https://sdmx.oecd.org/public/rest/data/OECD.SDD.NAD,DSD_NAMAIN1@DF_QNA_EXPENDITURE_GROWTH_OECD,/Q.Y..S1.S1.B1GQ._Z._Z._Z.PC.L.G1+GY.?startPeriod=2000-Q1&format=csv").await,
        "oecd.lfs" => load_oecd(deep, key, "https://sdmx.oecd.org/public/rest/data/OECD.SDD.TPS,DSD_LFS@DF_IALFS_UNE_M,1.0/..._Z.Y._T.Y_GE15..M?startPeriod=2000-01&format=csv").await,
        "oecd.cli" => load_oecd(deep, key, "https://sdmx.oecd.org/public/rest/data/OECD.SDD.STES,DSD_STES@DF_CLI,/.M.BCICP+CCICP...AA...H?startPeriod=2000-01&format=csv").await,
        "oecd.fin" => load_oecd(deep, key, "https://sdmx.oecd.org/public/rest/data/OECD.SDD.STES,DSD_STES@DF_FINMARK,/.M.IRLT+IR3TIB.PA.....?startPeriod=2000-01&format=csv").await,
        "oecd.lfs.q" => load_oecd(deep, key, "https://sdmx.oecd.org/public/rest/data/OECD.SDD.TPS,DSD_LFS@DF_IALFS_UNE_M,1.0/NZL..._Z.Y._T.Y_GE15..Q?startPeriod=2000-Q1&format=csv").await,
        "core-retail" => load_core_and_retail(deep).await,
        "national" => load_national(None).await,
        code => {
            if let Some((ind, _)) = WB.iter().find(|(_, c)| *c == code) {
                load_world_bank(deep, *ind, code).await;
            }
        }
    }
}

async fn fetch_counted(deep: bool, req: net::Request) -> net::Reply {
    cell(deep).lock().pending += 1;
    let rep = net::fetch(req).await;
    let mut s = cell(deep).lock();
    s.pending -= 1;
    if rep.ok() {
        s.parsing += 1;
    }
    rep
}

async fn load_bis(deep: bool, key: &'static str, url: &str, ind: Ind, policy: bool, what: &str) {
    let rep = fetch_counted(deep, net::Request::get(u(deep, url)).ttl(24 * 3600)).await;
    if !rep.ok() {
        let mut s = cell(deep).lock();
        s.error = format!("{what}: {}", rep.describe());
        s.failed(key);
        drop(s);
        changed(deep);
        return;
    }
    let body = rep.body.clone();
    let d = tokio::task::spawn_blocking(move || parse_bis(&body, ind, policy)).await.unwrap_or_default();
    cell(deep).lock().merge(d, key);
    changed(deep);
}

async fn load_bis_daily() {
    let from = (Utc::now().date_naive() - Duration::days(120)).format("%Y-%m-%d");
    let rep = fetch_counted(false, net::Request::get(format!("https://stats.bis.org/api/v1/data/WS_CBPOL/D/all?startPeriod={from}&format=csv&detail=dataonly")).ttl(3 * 3600)).await;
    if !rep.ok() {
        let mut s = store().lock();
        s.error = format!("BIS daily policy rates: {}", rep.describe());
        s.failed("bis.cbpol.d");
        drop(s);
        changed(false);
        return;
    }
    let body = rep.body.clone();
    let d = tokio::task::spawn_blocking(move || parse_bis(&body, Ind::PolicyRate, true)).await.unwrap_or_default();
    {
        let mut s = store().lock();
        for (iso, m) in d {
            if let Some(ser) = m.get(&Ind::PolicyRate).filter(|s| s.ok()) {
                s.bis_daily.insert(iso, ser.last());
            }
        }
        s.bis_daily_fetched = rep.fetched;
        s.loaded.insert("bis.cbpol.d".into());
        if s.parsing > 0 {
            s.parsing -= 1;
        }
    }
    changed(false);
}

fn oecd_req(deep: bool, url: &str) -> net::Request {
    net::Request::get(u(deep, url)).ttl(24 * 3600).timeout_ms(90_000).header("Accept-Language", "en").header("Accept", "text/csv, */*")
}

async fn load_oecd(deep: bool, key: &'static str, url: &str) {
    let rep = fetch_counted(deep, oecd_req(deep, url)).await;
    if !rep.ok() || !rep.body.starts_with(b"DATAFLOW") {
        let mut s = cell(deep).lock();
        if rep.ok() {
            s.parsing -= 1;
        }
        s.error = format!("OECD {key}: {}", if rep.ok() { "unexpected answer".to_string() } else { rep.describe() });
        log::warn!("[macro] {} {}", s.error, rep.status);
        s.failed(key);
        drop(s);
        changed(deep);
        return;
    }
    let (colname, pick, ds): (&str, Vec<(&str, Ind)>, &str) = match key {
        "oecd.qna" => ("TRANSFORMATION", vec![("G1", Ind::GdpQoq), ("GY", Ind::GdpYoy)], "QNA"),
        "oecd.lfs" | "oecd.lfs.q" => ("MEASURE", vec![("UNE_LF_M", Ind::Unemployment)], "LFS"),
        "oecd.cli" => ("MEASURE", vec![("BCICP", Ind::BusinessConf), ("CCICP", Ind::ConsumerConf)], "MEI/CLI"),
        _ => ("MEASURE", vec![("IRLT", Ind::Yield10y), ("IR3TIB", Ind::Rate3m)], "FINMARK"),
    };
    let body = rep.body.clone();
    let d = tokio::task::spawn_blocking(move || parse_oecd(&body, colname, &pick, ds)).await.unwrap_or_default();
    cell(deep).lock().merge(d, key);
    changed(deep);
}

async fn load_world_bank(deep: bool, ind: Ind, code: &'static str) {
    let year = Utc::now().year();
    let url = format!("https://api.worldbank.org/v2/country/all/indicator/{code}?format=json&per_page=20000&date=2000:{year}");
    let rep = fetch_counted(deep, net::Request::get(u(deep, &url)).ttl(7 * 24 * 3600).timeout_ms(60_000)).await;
    if !rep.ok() || !rep.body.starts_with(b"[") {
        let mut s = cell(deep).lock();
        if rep.ok() {
            s.parsing -= 1;
        }
        s.error = format!("World Bank {code}: {}", if rep.ok() { "blocked".to_string() } else { rep.describe() });
        s.failed(code);
        drop(s);
        changed(deep);
        return;
    }
    let body = rep.body.clone();
    let d = tokio::task::spawn_blocking(move || parse_wb(&body, ind, code)).await.unwrap_or_default();
    cell(deep).lock().merge(d, code);
    changed(deep);
}

/// The statistics offices' own series (national.rs); one country or all.
async fn load_national(iso2: Option<String>) {
    let defs: Vec<&national::Def> = national::DEFS.iter().filter(|d| iso2.as_deref().map(|i| d.iso2 == i).unwrap_or(true)).collect();
    {
        let mut s = store().lock();
        for d in &defs {
            s.pending += 1;
            *s.national_pending.entry(d.iso2.into()).or_default() += 1;
        }
    }
    futures::future::join_all(defs.into_iter().map(|d| async move {
        let a = official::fetch(&official::Id::new(d.agency, d.key), national::ttl_sec(d.agency)).await;
        let ser = national::build(d, &a);
        {
            let mut s = store().lock();
            s.pending -= 1;
            if let Some(n) = s.national_pending.get_mut(d.iso2) {
                if *n > 0 {
                    *n -= 1;
                }
            }
            if a.ok() && ser.ok() {
                s.national.entry(d.iso2.into()).or_default().insert(d.ind, ser);
                s.apply_national();
            } else {
                log::warn!("[macro] {} {} {}", official::agency_name(d.agency), d.key, if a.error.is_empty() { "empty answer" } else { &a.error });
                s.failed("national");
            }
        }
        changed(false);
    }))
    .await;
}

/// The release calendar's latest figures (last four weeks).
fn read_calendar() {
    let now = Utc::now();
    let mut found: HashMap<String, HashMap<Ind, CalendarFigure>> = HashMap::new();
    let mut keep = |f: Option<CalendarFigure>| {
        let Some(f) = f else { return };
        let cur = found.entry(f.iso2.clone()).or_default();
        match cur.get(&f.ind) {
            Some(c) if !(f.period > c.period || (f.period == c.period && f.published > c.published)) => {}
            _ => {
                cur.insert(f.ind, f);
            }
        }
    };
    let cur = dw_news::calendar::current_week();
    for w in 0..4 {
        for e in dw_news::calendar::events_of(cur - Duration::days(7 * w)) {
            if e.time > now {
                continue;
            }
            let src = e.actual_source.replace(" headline", "").replace(" official series", "");
            if e.actual.num() && e.actual.suffix == "%" {
                keep(national::flash_of(&e.currency, &e.title, e.actual.v, &e.time, &src));
            }
            for d in &e.details {
                let v = dw_news::value::parse_value(&d.actual);
                if v.num() && v.suffix == "%" {
                    keep(national::flash_of_detail(&e.currency, &d.name, v.v, &e.time, &d.source));
                }
            }
        }
    }
    store().lock().calendar = found;
    changed(false);
}

fn eurostat_series(body: &[u8], ind: Ind, source: &str, dataset: &str) -> Series {
    let o: J = serde_json::from_slice(body).unwrap_or(J::Null);
    let tix = &o["dimension"]["time"]["category"]["index"];
    let vals = &o["value"];
    let mut s = Series { ind, iso2: "ez".into(), freq: 'M', source: source.into(), dataset: dataset.into(), ..Default::default() };
    if let Some(m) = tix.as_object() {
        for (k, v) in m {
            let idx = v.as_i64().unwrap_or(-1).to_string();
            if let Some(x) = vals.get(&idx).and_then(|x| x.as_f64()) {
                if let Some(d) = crate::util::ymd(k.get(..4).and_then(|y| y.parse().ok()).unwrap_or(0), k.get(5..7).and_then(|m| m.parse().ok()).unwrap_or(0), 1) {
                    s.pts.push(Point { date: d, value: x });
                }
            }
        }
    }
    s.pts.sort_by(|a, b| a.date.cmp(&b.date));
    s
}

/// CoreInflation + RetailSalesYoy (OECD, ECB, Eurostat, BoC, SNB, e-Stat).
async fn load_core_and_retail(deep: bool) {
    let oecd = |key: &'static str, url: &'static str, kind: u8| async move {
        let rep = fetch_counted(deep, oecd_req(deep, url)).await;
        if !rep.ok() || !rep.body.starts_with(b"DATAFLOW") {
            let mut s = cell(deep).lock();
            if rep.ok() {
                s.parsing -= 1;
            }
            s.error = format!("OECD {key}: {}", if rep.ok() { "unexpected answer".to_string() } else { rep.describe() });
            s.failed("core-retail");
            drop(s);
            changed(deep);
            return;
        }
        let body = rep.body.clone();
        let d = tokio::task::spawn_blocking(move || match kind {
            0 => parse_oecd(&body, "TRANSFORMATION", &[("GY", Ind::CoreInflation)], "PRICES_ALL (CPI ex food & energy)"),
            1 => parse_oecd(&body, "TRANSFORMATION", &[("GY", Ind::CoreInflation)], "PRICES_ALL (CPI ex food & energy, quarterly)"),
            _ => {
                let idx = parse_oecd(&body, "FREQ", &[("M", Ind::RetailSalesYoy)], "INDSERV TOVM G47");
                let q = parse_oecd(&body, "FREQ", &[("Q", Ind::RetailSalesYoy)], "INDSERV TOVM G47 (quarterly)");
                let yoy = |s: &Series| {
                    let mut y = s.clone();
                    y.pts.clear();
                    y.source = "OECD (y/y computed by Deepwater)".into();
                    let by: HashMap<NaiveDate, f64> = s.pts.iter().map(|p| (p.date, p.value)).collect();
                    for p in &s.pts {
                        if let Some(prev) = by.get(&add_months(p.date, -12)).filter(|v| **v != 0.0) {
                            y.pts.push(Point { date: p.date, value: (p.value / prev - 1.0) * 100.0 });
                        }
                    }
                    y
                };
                let mut out = Data::new();
                let two_years = add_months(Utc::now().date_naive(), -24);
                for (iso, m) in &idx {
                    if let Some(s) = m.get(&Ind::RetailSalesYoy).filter(|s| s.ok() && s.last().date >= two_years) {
                        out.entry(iso.clone()).or_default().insert(Ind::RetailSalesYoy, yoy(s));
                    }
                }
                for (iso, m) in &q {
                    if out.get(iso).map(|x| x.contains_key(&Ind::RetailSalesYoy)).unwrap_or(false) {
                        continue;
                    }
                    if let Some(s) = m.get(&Ind::RetailSalesYoy) {
                        out.entry(iso.clone()).or_default().insert(Ind::RetailSalesYoy, yoy(s));
                    }
                }
                out
            }
        })
        .await
        .unwrap_or_default();
        {
            let mut s = cell(deep).lock();
            for (iso, m) in d {
                for (_, ser) in m {
                    s.put_if_fresher(&iso, ser);
                }
            }
            s.loaded.insert(key.into());
            if s.parsing > 0 {
                s.parsing -= 1;
            }
        }
        changed(deep);
    };
    let ecb = async move {
        let rep = net::fetch(net::Request::get(u(deep, "https://data-api.ecb.europa.eu/service/data/ICP/M.U2.N.XEF000.4.ANR?startPeriod=2000-01&format=csvdata")).ttl(24 * 3600)).await;
        let rows = csv(&rep.body, b',');
        if !rep.ok() || rows.len() < 2 {
            return;
        }
        let (Some(it), Some(iv)) = (col(&rows[0], "TIME_PERIOD"), col(&rows[0], "OBS_VALUE")) else { return };
        let mut s = Series { ind: Ind::CoreInflation, iso2: "ez".into(), freq: 'M', source: "ECB".into(), dataset: "ICP XEF000 (HICP ex energy & food)".into(), ..Default::default() };
        for r in &rows[1..] {
            let (Some(v), Some(p)) = (r.get(iv).and_then(|v| v.parse::<f64>().ok()), r.get(it)) else { continue };
            if let Some((d, _)) = period_date(p) {
                s.pts.push(Point { date: d, value: v });
            }
        }
        s.pts.sort_by(|a, b| a.date.cmp(&b.date));
        cell(deep).lock().put_if_fresher("ez", s);
        changed(deep);
        let er = net::fetch(net::Request::get(u(deep, "https://ec.europa.eu/eurostat/api/dissemination/statistics/1.0/data/prc_hicp_minr?format=JSON&lang=EN&geo=EA&coicop18=TOT_X_NRG_FOOD&unit=RCH_A&sinceTimePeriod=2024-01")).ttl(24 * 3600)).await;
        if er.ok() {
            let s2 = eurostat_series(&er.body, Ind::CoreInflation, "Eurostat", "HICP ex energy & food (prc_hicp_minr)");
            if s2.ok() {
                cell(deep).lock().put_if_fresher("ez", s2);
                changed(deep);
            }
        }
    };
    let eurostat_headline = async move {
        if deep {
            return;
        }
        let er = net::fetch(net::Request::get("https://ec.europa.eu/eurostat/api/dissemination/statistics/1.0/data/prc_hicp_minr?format=JSON&lang=EN&geo=EA&coicop18=TOTAL&unit=RCH_A&sinceTimePeriod=2016-01").ttl(3 * 3600)).await;
        if !er.ok() {
            return;
        }
        let s = eurostat_series(&er.body, Ind::Inflation, "Eurostat", "HICP all items (prc_hicp_minr)");
        if !s.ok() {
            return;
        }
        {
            let mut st = store().lock();
            st.national.entry("ez".into()).or_default().insert(Ind::Inflation, s);
            st.apply_national();
        }
        changed(false);
    };
    let boc = async move {
        let rep = net::fetch(net::Request::get(u(deep, "https://www.bankofcanada.ca/valet/observations/STATIC_CPIXFET/json?start_date=2000-01-01")).ttl(24 * 3600)).await;
        let o: J = serde_json::from_slice(&rep.body).unwrap_or(J::Null);
        let Some(obs) = o["observations"].as_array().filter(|a| rep.ok() && !a.is_empty()) else { return };
        let mut s = Series { ind: Ind::CoreInflation, iso2: "ca".into(), freq: 'M', source: "Bank of Canada".into(), dataset: "CPI-XFET y/y".into(), ..Default::default() };
        for v in obs {
            let x = v["STATIC_CPIXFET"]["v"].as_str().unwrap_or("");
            if let (Ok(x), Some(d)) = (x.parse::<f64>(), v["d"].as_str().and_then(dw_news::util::parse_date)) {
                s.pts.push(Point { date: d, value: x });
            }
        }
        cell(deep).lock().put_if_fresher("ca", s);
        changed(deep);
    };
    let snb = async move {
        let rep = net::fetch(net::Request::get(u(deep, "https://data.snb.ch/api/cube/plkoprinfla/data/csv/en?fromDate=2000-01")).ttl(24 * 3600)).await;
        if !rep.ok() {
            return;
        }
        let mut s = Series { ind: Ind::CoreInflation, iso2: "ch".into(), freq: 'M', source: "BFS via SNB".into(), dataset: "core inflation 1".into(), ..Default::default() };
        for row in csv(&rep.body, b';') {
            if row.len() < 3 || row[1] != "K1" {
                continue;
            }
            if let (Ok(v), Some((d, _))) = (row[2].parse::<f64>(), period_date(&row[0])) {
                s.pts.push(Point { date: d, value: v });
            }
        }
        cell(deep).lock().put_if_fresher("ch", s);
        changed(deep);
    };
    let estat = async move {
        let key = settings::api_key("e-stat");
        if key.is_empty() {
            return;
        }
        let enc: String = key.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
        // e-Stat takes the key only in the query: net keeps appId out of the disk cache (net::without_credentials) and
        // out of its error texts; the cache key below names no key either
        let url = format!("https://api.e-stat.go.jp/rest/3.0/app/json/getStatsData?appId={enc}&statsDataId=0004052037&cdCat01=0178&cdTab=3&cdArea=00000&lang=E");
        let rep = net::fetch(net::Request::get(u(deep, &url)).ttl(24 * 3600).timeout_ms(60_000).cache_key("e-stat 0004052037 0178 tab3")).await;
        let o: J = serde_json::from_slice(&rep.body).unwrap_or(J::Null);
        let data = &o["GET_STATS_DATA"]["STATISTICAL_DATA"]["DATA_INF"]["VALUE"];
        let vals: Vec<&J> = match data {
            J::Array(a) => a.iter().collect(),
            J::Null => vec![],
            x => vec![x],
        };
        if !rep.ok() || vals.is_empty() {
            return;
        }
        let mut s = Series { ind: Ind::CoreInflation, iso2: "jp".into(), freq: 'M', source: "e-Stat (Statistics Bureau of Japan)".into(), dataset: "CPI less fresh food and energy y/y".into(), ..Default::default() };
        for v in vals {
            let t = v["@time"].as_str().unwrap_or("");
            let (Some(x), true) = (v["$"].as_str().and_then(|x| x.parse::<f64>().ok()), t.len() >= 10) else { continue };
            if let Some(d) = ymd(t[..4].parse().unwrap_or(0), t[t.len() - 2..].parse().unwrap_or(0), 1) {
                s.pts.push(Point { date: d, value: x });
            }
        }
        s.pts.sort_by(|a, b| a.date.cmp(&b.date));
        cell(deep).lock().put_if_fresher("jp", s);
        changed(deep);
    };
    tokio::join!(
        oecd("oecd.core.m", "https://sdmx.oecd.org/public/rest/data/OECD.SDD.TPS,DSD_PRICES@DF_PRICES_ALL,1.0/.M.N.CPI.PA._TXCP01_NRG.N.GY?startPeriod=2000-01&format=csv", 0),
        oecd("oecd.core.q", "https://sdmx.oecd.org/public/rest/data/OECD.SDD.TPS,DSD_PRICES@DF_PRICES_ALL,1.0/NZL.Q.N.CPI.PA._TXCP01_NRG.N.GY?startPeriod=2000-Q1&format=csv", 1),
        oecd("oecd.retail", "https://sdmx.oecd.org/public/rest/data/OECD.SDD.STES,DSD_STES@DF_INDSERV,/.M+Q.TOVM.IX.G47.Y......?startPeriod=1999-01&format=csv", 2),
        ecb,
        eurostat_headline,
        boc,
        snb,
        estat
    );
}

// ------------------------------------------------------------------------------------------------ reads for RPC
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoreStatus {
    pub loading: bool,
    pub datasets_loaded: usize,
    pub last_error: String,
    pub coverage: Coverage,
}
pub fn status(deep: bool) -> StoreStatus {
    let s = cell(deep).lock();
    StoreStatus { loading: s.loading(), datasets_loaded: s.datasets_loaded(), last_error: s.last_error(), coverage: s.coverage() }
}
pub fn with<R>(deep: bool, f: impl FnOnce(&Store) -> R) -> R {
    f(&cell(deep).lock())
}

/// Everything the Macro page's Asset File shows for one economy: every indicator's series (as shown) and latest value.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EconomySheet {
    pub economy: registry::EconomyView,
    pub policy: PolicyRate,
    pub indicators: Vec<IndicatorSheet>,
    pub loading: bool,
    pub national_loading: bool,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IndicatorSheet {
    pub info: IndicatorInfo,
    pub series: Series,
    pub latest: Latest,
    pub value_text: String,
    pub period_text: String,
}
pub fn sheet(iso2: &str) -> Option<EconomySheet> {
    let e = economy(iso2)?;
    let s = store().lock();
    let indicators = ALL_IND
        .iter()
        .map(|i| {
            let latest = s.latest(e.iso2, *i);
            let series = s.series(e.iso2, *i);
            IndicatorSheet { info: info(*i), value_text: format_value(*i, latest.value), period_text: format_period(latest.period, latest.freq), series, latest }
        })
        .collect();
    Some(EconomySheet { economy: registry::view(e), policy: s.policy_rate(e.iso2), indicators, loading: s.loading(), national_loading: s.national_loading(e.iso2) })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bis_and_formats() {
        let body = b"FREQ,REF_AREA,TIME_PERIOD,OBS_VALUE\nM,US,2008-11,1.0\nM,US,2026-10,3.875\nM,XM,2026-10,2.0\n";
        let d = parse_bis(body, Ind::PolicyRate, true);
        assert_eq!(d["us"][&Ind::PolicyRate].last().value, 4.0);
        assert_eq!(d["us"][&Ind::PolicyRate].pts[0].value, 1.0);
        assert!(d["de"].contains_key(&Ind::PolicyRate) && d["ez"].contains_key(&Ind::PolicyRate));
        assert_eq!(format_value(Ind::GdpUsd, 30.77e12), "$30.77T");
        assert_eq!(format_value(Ind::Population, 341.8e6), "341.8M");
        assert_eq!(format_value(Ind::Inflation, -0.04), "0.0%");
        assert_eq!(u(true, "https://x/y?startPeriod=2000-01&format=csv"), "https://x/y?format=csv");
    }

    // The World Bank's rows are read field by field; other shapes (an error object, null rows, a third element) as a
    // JSON tree, with the same result.
    #[test]
    fn world_bank_shapes() {
        let rows = r#"[{"indicator":{"id":"X","value":"x"},"country":{"id":"US","value":"United States"},"countryiso3code":"USA","date":"2024","value":29184.9,"unit":"","obs_status":"","decimal":0},
            {"countryiso3code":"USA","date":"2023","value":27720},{"countryiso3code":"USA","date":"2022","value":null},{"countryiso3code":"FRA","date":"2024","value":"3.1"},
            {"countryiso3code":"GBR","date":2024,"value":1.5},{"countryiso3code":"JPN","value":4.0},{"countryiso3code":"DEU","date":"2021","value":2}]"#;
        let typed = parse_wb(format!(r#"[{{"page":1,"pages":1}},{rows}]"#).as_bytes(), Ind::GdpUsd, "X");
        assert_eq!(typed["us"][&Ind::GdpUsd].pts.iter().map(|p| (p.date.year(), p.value)).collect::<Vec<_>>(), vec![(2023, 27720.0), (2024, 29184.9)]);
        assert_eq!(typed["de"][&Ind::GdpUsd].pts.len(), 1);
        assert!(!typed.contains_key("fr") && !typed.contains_key("gb") && !typed.contains_key("jp"));
        // a null row among them: the tree, same series
        let tree = parse_wb(format!(r#"[{{"page":1}},{}]"#, rows.replacen("[", "[null,", 1)).as_bytes(), Ind::GdpUsd, "X");
        assert_eq!(tree["us"][&Ind::GdpUsd].pts, typed["us"][&Ind::GdpUsd].pts);
        assert_eq!(tree.len(), typed.len());
        for body in [&br#"[{"message":[{"id":"120","value":"Invalid value"}]}]"#[..], br#"[{"page":0},null]"#, b"<html>blocked</html>", br#"[{"page":1},[],3]"#] {
            assert!(parse_wb(body, Ind::GdpUsd, "X").is_empty());
        }
    }
}
