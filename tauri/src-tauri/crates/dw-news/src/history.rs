//! Release history of a calendar indicator (News › Calendar inline chart) and the official figure of a past release
//! (the Qt app's news/History). Official statistics first (OECD SDMX, Bank of Canada Valet, BLS), dated by reference
//! period; indicators without an official mapping fall back to the actuals Deepwater recorded ("recorded calendar
//! releases"), dated by release time.
use crate::calendar::{self, Detail, Event};
use crate::official::{self, Agency, Points};
use crate::util::{add_months, fixed, ymd, MONTHS};
use crate::value::{format_like, parse_value, Value};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use dw_core::i18n::{tr, trf};
use dw_core::{net, Access, Registry, Source};
use parking_lot::Mutex;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

pub fn register_sources(r: &mut Registry) {
    r.source(Source { id: "oecd".into(), publisher: "OECD".into(), hosts: vec!["sdmx.oecd.org".into()], access: Access::Keyless, pace_ms: 3500,
        data: "Consumer prices, unemployment rates and GDP growth by country (release histories)".into(),
        terms: "OECD data are free to reuse with attribution (CC BY 4.0); the API allows 20 requests per minute".into(),
        pages: vec!["news/calendar".into()], ..Default::default() });
    r.source(Source { id: "boc-valet".into(), publisher: "Bank of Canada".into(), hosts: vec!["www.bankofcanada.ca".into()], access: Access::Keyless,
        pace_ms: 1000, data: "Core CPI measures (CPI-trim, CPI-median, CPI-common)".into(),
        terms: "Bank of Canada terms: data may be reproduced with attribution".into(), pages: vec!["news/calendar".into()], ..Default::default() });
    r.source(Source { id: "bls".into(), publisher: "US Bureau of Labor Statistics".into(), hosts: vec!["api.bls.gov".into()], access: Access::Keyless,
        pace_ms: 2000, data: "Nonfarm payrolls (CES0000000001)".into(),
        terms: "US government work, public domain; keyless API v1 (25 queries a day)".into(), pages: vec!["news/calendar".into()], ..Default::default() });
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Series {
    pub title: String,
    pub country: String,
    pub unit: String,
    /// In the interface language.
    pub source: String,
    /// Period start (or release day when recorded), oldest first.
    pub dates: Vec<NaiveDate>,
    pub values: Vec<f64>,
    pub recorded: bool,
    pub quarterly: bool,
    pub error: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Prov {
    Oecd,
    Valet,
    Bls,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tf {
    None,
    PctChange,
    Annualize,
    DiffK,
    Yoy,
}
#[derive(Clone, Debug)]
struct Def {
    id: String,
    ccy: String,
    titles: Vec<String>,
    prov: Prov,
    query: String,
    tf: Tf,
    unit: String,
    source: &'static str,
    q: bool,
}

const PRICES: &str = "OECD.SDD.TPS,DSD_PRICES@DF_PRICES_ALL,1.0/";
const LFS: &str = "OECD.SDD.TPS,DSD_LFS@DF_IALFS_UNE_M,1.0/";
const QNA: &str = "OECD.SDD.NAD,DSD_NAMAIN1@DF_QNA_EXPENDITURE_GROWTH_OECD,1.1/";

fn sv(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

fn defs() -> &'static Vec<Def> {
    static D: OnceLock<Vec<Def>> = OnceLock::new();
    D.get_or_init(|| {
        let mut d = vec![];
        let mk = |id: String, ccy: &str, titles: Vec<String>, prov, query: String, tf, unit: &str, source, q| Def { id, ccy: ccy.into(), titles, prov, query, tf, unit: unit.into(), source, q };
        for (ccy, iso) in [("USD", "USA"), ("EUR", "EA20"), ("GBP", "GBR"), ("JPY", "JPN"), ("CHF", "CHE"), ("CAD", "CAN"), ("AUD", "AUS"), ("NZD", "NZL")] {
            let mut yy = sv(&["cpi y/y"]);
            let mut core = sv(&["core cpi y/y"]);
            if ccy == "EUR" {
                yy.extend(sv(&["cpi flash estimate y/y", "final cpi y/y"]));
                core.extend(sv(&["core cpi flash estimate y/y", "final core cpi y/y"]));
            }
            if ccy == "AUD" {
                yy.push("monthly cpi indicator y/y".into());
            }
            d.push(mk(format!("cpi-yy-{iso}"), ccy, yy, Prov::Oecd, format!("{PRICES}{iso}.M.N.CPI.PA._T.N.GY"), Tf::None, "%", "OECD · consumer prices, all items, y/y", false));
            d.push(mk(format!("core-yy-{iso}"), ccy, core, Prov::Oecd, format!("{PRICES}{iso}.M.N.CPI.PA._TXCP01_NRG.N.GY"), Tf::None, "%", "OECD · consumer prices less food and energy, y/y", false));
            if ccy == "USD" {
                d.push(mk("cpi-mm-USA".into(), "USD", sv(&["cpi m/m"]), Prov::Oecd, format!("{PRICES}USA.M.N.CPI.IX._T.S._Z"), Tf::PctChange, "%", "OECD · consumer prices, seasonally adjusted index, m/m (computed)", false));
            } else if ccy != "NZD" && ccy != "AUD" {
                d.push(mk(format!("cpi-mm-{iso}"), ccy, sv(&["cpi m/m"]), Prov::Oecd, format!("{PRICES}{iso}.M.N.CPI.PC._T.N.G1"), Tf::None, "%", "OECD · consumer prices, all items, m/m", false));
            }
            if ccy == "NZD" {
                d.push(mk("cpi-qq-NZL".into(), "NZD", sv(&["cpi q/q"]), Prov::Oecd, format!("{PRICES}NZL.Q.N.CPI.PC._T.N.G1"), Tf::None, "%", "OECD · consumer prices, all items, q/q", true));
            }
            if ccy != "CHF" && ccy != "NZD" {
                d.push(mk(format!("une-{iso}"), ccy, sv(&["unemployment rate"]), Prov::Oecd, format!("{LFS}{iso}.UNE_LF_M.PT_LF_SUB._Z.Y._T.Y_GE15._Z.M"), Tf::None, "%", "OECD · harmonised unemployment rate, % of labour force", false));
            }
            let gdp = if ccy == "USD" {
                sv(&["advance gdp q/q", "prelim gdp q/q", "final gdp q/q"])
            } else {
                sv(&["gdp q/q", "prelim gdp q/q", "flash gdp q/q", "prelim flash gdp q/q", "revised gdp q/q", "final gdp q/q", "second estimate gdp q/q"])
            };
            let us = ccy == "USD";
            d.push(mk(format!("gdp-{iso}"), ccy, gdp, Prov::Oecd, format!("{QNA}Q.Y.{iso}.S1.S1.B1GQ._Z._Z._Z.PC.L.G1.T0102"),
                if us { Tf::Annualize } else { Tf::None }, "%", if us { "OECD · real GDP, q/q annualised (computed)" } else { "OECD · real GDP, q/q" }, true));
        }
        d.push(mk("cpi-trim".into(), "CAD", sv(&["trimmed cpi y/y"]), Prov::Valet, "CPI_TRIM".into(), Tf::None, "%", "Bank of Canada · CPI-trim, y/y", false));
        d.push(mk("cpi-median".into(), "CAD", sv(&["median cpi y/y"]), Prov::Valet, "CPI_MEDIAN".into(), Tf::None, "%", "Bank of Canada · CPI-median, y/y", false));
        d.push(mk("cpi-common".into(), "CAD", sv(&["common cpi y/y"]), Prov::Valet, "CPI_COMMON".into(), Tf::None, "%", "Bank of Canada · CPI-common, y/y", false));
        d.push(mk("nfp".into(), "USD", sv(&["non-farm employment change"]), Prov::Bls, "CES0000000001".into(), Tf::DiffK, "K", "BLS · total nonfarm payrolls, monthly change", false));
        d
    })
}

fn def_for(e: &Event) -> Option<&'static Def> {
    let t = e.title.to_lowercase();
    defs().iter().find(|d| d.ccy == e.currency && d.titles.contains(&t))
}

fn period_date(p: &str) -> Option<NaiveDate> {
    let b = p.as_bytes();
    if b.len() == 7 && b[4] == b'-' && b[5] == b'Q' {
        return ymd(p[..4].parse().ok()?, (p[6..].parse::<u32>().ok()? - 1) * 3 + 1, 1);
    }
    if b.len() == 7 && b[4] == b'-' {
        return ymd(p[..4].parse().ok()?, p[5..].parse().ok()?, 1);
    }
    crate::util::parse_date(p)
}

/// OECD SDMX csv: keep the series with the most observations.
pub fn parse_oecd(body: &[u8]) -> Points {
    let text = String::from_utf8_lossy(body);
    let mut lines = text.split('\n');
    let Some(head) = lines.next() else { return vec![] };
    let head: Vec<&str> = head.trim().split(',').collect();
    let (Some(ti), Some(vi)) = (head.iter().position(|h| *h == "TIME_PERIOD"), head.iter().position(|h| *h == "OBS_VALUE")) else { return vec![] };
    let mut series: BTreeMap<String, BTreeMap<NaiveDate, f64>> = BTreeMap::new();
    for line in lines {
        let f: Vec<&str> = line.trim().split(',').collect();
        if f.len() <= ti.max(vi) {
            continue;
        }
        let (Ok(v), Some(d)) = (f[vi].parse::<f64>(), period_date(f[ti])) else { continue };
        let key: String = f[..ti].iter().map(|k| format!("{k},")).collect();
        series.entry(key).or_default().insert(d, v);
    }
    let best = series.values().fold(None::<&BTreeMap<NaiveDate, f64>>, |b, s| if b.map(|b| s.len() > b.len()).unwrap_or(true) { Some(s) } else { b });
    best.map(|b| b.iter().map(|(d, v)| (*d, *v)).collect()).unwrap_or_default()
}

pub fn parse_valet(body: &[u8], id: &str) -> Points {
    let o: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
    let mut out = vec![];
    for obs in o["observations"].as_array().into_iter().flatten() {
        let v = obs[id]["v"].as_str().and_then(|s| s.parse::<f64>().ok());
        let d = obs["d"].as_str().and_then(crate::util::parse_date);
        if let (Some(v), Some(d)) = (v, d) {
            out.push((d, v));
        }
    }
    out
}

fn transform(s: &mut Points, tf: Tf) {
    if tf == Tf::None {
        return;
    }
    let mut out = vec![];
    for i in 0..s.len() {
        if tf == Tf::Annualize {
            out.push((s[i].0, ((1.0 + s[i].1 / 100.0).powi(4) - 1.0) * 100.0));
            continue;
        }
        if i == 0 {
            continue;
        }
        if tf == Tf::PctChange {
            out.push((s[i].0, (s[i].1 / s[i - 1].1 - 1.0) * 100.0));
        } else {
            out.push((s[i].0, s[i].1 - s[i - 1].1));
        }
    }
    *s = out;
}

fn oecd_request(query: &str, ttl: u64) -> net::Request {
    net::Request::get(format!("https://sdmx.oecd.org/public/rest/data/{query}?startPeriod=2000-01&dimensionAtObservation=AllDimensions&format=csv"))
        .ttl(ttl)
        .header("Accept-Language", "en")
}

fn cache() -> &'static Mutex<HashMap<String, (Series, i64)>> {
    static C: OnceLock<Mutex<HashMap<String, (Series, i64)>>> = OnceLock::new();
    C.get_or_init(Default::default)
}

pub fn has_official(e: &Event) -> bool {
    def_for(e).is_some()
}

fn recorded(e: &Event, base: &Series) -> Series {
    let mut s = base.clone();
    s.recorded = true;
    s.unit = if e.actual.has() { e.actual.suffix.clone() } else { e.previous.suffix.clone() };
    s.source = tr("news", "recorded calendar releases");
    for (t, v) in calendar::recorded_releases(&e.series_key) {
        s.dates.push(t.date_naive());
        s.values.push(v.v);
    }
    if s.values.is_empty() {
        s.error = tr("news", "No release history yet: no official series is mapped to this indicator, and Deepwater records each actual from now on.");
    }
    s
}

/// [`recorded`] on a blocking thread: it reads the recorded calendar weeks from disk.
async fn recorded_off(e: &Event, base: &Series) -> Series {
    let (e2, b2) = (e.clone(), base.clone());
    tokio::task::spawn_blocking(move || recorded(&e2, &b2)).await.unwrap_or_else(|_| recorded(e, base))
}

/// The release history of the event's indicator.
pub async fn fetch(e: &Event) -> Series {
    let base = Series { title: e.name.clone(), country: calendar::country_of(&e.currency), ..Default::default() };
    let Some(d) = def_for(e) else { return recorded_off(e, &base).await };
    let now = Utc::now().timestamp_millis();
    {
        let mut c = cache().lock();
        if let Some((s, at)) = c.get(&d.id) {
            if now - at <= 12 * 3600 * 1000 {
                let mut s = s.clone();
                s.title = base.title.clone();
                s.country = base.country.clone();
                return s;
            }
            c.remove(&d.id);
        }
    }
    let (mut pts, err): (Points, String) = match d.prov {
        Prov::Oecd => {
            let r = oecd_request(&d.query, 12 * 3600);
            let mut rep = net::fetch(r.clone()).await;
            // the OECD API answers 500/429 now and then under load: one retry after a few seconds
            if rep.body.is_empty() && (rep.status >= 500 || rep.status == 429 || rep.status == 0) {
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                rep = net::fetch(r).await;
            }
            let err = if rep.ok() || rep.stale { String::new() } else { format!("OECD HTTP {}", rep.status) };
            let body = rep.body.clone();
            (tokio::task::spawn_blocking(move || parse_oecd(&body)).await.unwrap_or_default(), err)
        }
        Prov::Valet => {
            let rep = net::fetch(net::Request::get(format!("https://www.bankofcanada.ca/valet/observations/{}/json?start_date=2000-01-01", d.query)).ttl(12 * 3600)).await;
            let err = if rep.ok() { String::new() } else { format!("Bank of Canada HTTP {}", rep.status) };
            (parse_valet(&rep.body, &d.query), err)
        }
        Prov::Bls => {
            // BLS v1 answers at most 10 years per request: two requests cover 20 years
            let y = Utc::now().year();
            let mut parts: Points = vec![];
            for k in 0..2 {
                let url = format!("https://api.bls.gov/publicAPI/v1/timeseries/data/{}?startyear={}&endyear={}", d.query, y - 19 + 10 * k, y - 10 + 10 * k);
                let rep = net::fetch(net::Request::get(url).ttl(12 * 3600)).await;
                parts.extend(official::parse_bls(&rep.body));
            }
            parts.sort_by(|a, b| a.0.cmp(&b.0));
            parts.dedup_by(|b, a| a.0 == b.0);
            (parts, String::new())
        }
    };
    transform(&mut pts, d.tf);
    let mut s = base.clone();
    s.unit = d.unit.clone();
    s.source = tr("news", d.source);
    s.quarterly = d.q;
    for (dt, v) in pts {
        if dt.year() >= 2000 {
            s.dates.push(dt);
            s.values.push(v);
        }
    }
    if s.values.is_empty() {
        s = recorded_off(e, &base).await;
        if !err.is_empty() && s.values.is_empty() {
            s.error = trf("news", "Official series unavailable (%1).", &[&err]);
        }
    } else {
        cache().lock().insert(d.id.clone(), (s.clone(), now));
    }
    s
}

// ------------------------------------------------------------------------------------------------ official actuals
#[derive(Clone, Debug, Default)]
pub struct OfficialActual {
    pub value: Value,
    pub revised: Value,
    /// "<publisher> official series\n<series, period = raw value>".
    pub note: String,
}

#[derive(Clone, Debug)]
struct ActualDef {
    def: Def,
    prov_label: String,
    agency: Option<official::Id>,
    lag: i32,
    tol: f64,
    same_month: bool,
}

fn actual_defs() -> &'static Vec<ActualDef> {
    static A: OnceLock<Vec<ActualDef>> = OnceLock::new();
    A.get_or_init(|| {
        let mut out: Vec<ActualDef> = vec![];
        let mut add = |id: &str, ccy: &str, titles: &[&str], agency: Agency, key: &str, tf: Tf, unit: &str, source: &'static str, lag: i32, tol: f64, q: bool| {
            out.push(ActualDef {
                def: Def { id: id.into(), ccy: ccy.into(), titles: sv(titles), prov: Prov::Oecd, query: String::new(), tf, unit: unit.into(), source, q },
                prov_label: official::agency_name(agency).into(),
                agency: Some(official::Id::new(agency, key)),
                lag,
                tol,
                same_month: agency == Agency::Umich,
            });
        };
        use Agency as A;
        add("ons-cpi-yy", "GBP", &["cpi y/y"], A::Ons, "economy/inflationandpriceindices/timeseries/d7g7/mm23", Tf::None, "%", "ONS · consumer prices, y/y", 1, 0.1, false);
        add("ons-core-yy", "GBP", &["core cpi y/y"], A::Ons, "economy/inflationandpriceindices/timeseries/dko8/mm23", Tf::None, "%", "ONS · core consumer prices, y/y", 1, 0.1, false);
        add("ons-cpi-mm", "GBP", &["cpi m/m"], A::Ons, "economy/inflationandpriceindices/timeseries/d7oe/mm23", Tf::None, "%", "ONS · consumer prices, m/m", 1, 0.1, false);
        add("ons-une", "GBP", &["unemployment rate"], A::Ons, "employmentandlabourmarket/peoplenotinwork/unemployment/timeseries/mgsx/lms", Tf::None, "%", "ONS · unemployment rate, three months", 3, 0.1, false);
        add("ons-awe", "GBP", &["average earnings index 3m/y"], A::Ons, "employmentandlabourmarket/peopleinwork/earningsandworkinghours/timeseries/kac3/lms", Tf::None, "%", "ONS · average weekly earnings, total pay, three months, y/y", 2, 0.3, false);
        add("ons-gdp-mm", "GBP", &["gdp m/m"], A::Ons, "economy/grossdomesticproductgdp/timeseries/ecyx/mgdp", Tf::None, "%", "ONS · monthly GDP, m/m", 2, 0.3, false);
        add("ons-gdp-qq", "GBP", &["prelim gdp q/q", "final gdp q/q"], A::Ons, "economy/grossdomesticproductgdp/timeseries/ihyq/pn2", Tf::None, "%", "ONS · GDP, q/q", 1, 0.3, true);
        add("can-emp", "CAD", &["employment change"], A::StatCan, "2062811", Tf::DiffK, "K", "Statistics Canada · employment, monthly change", 1, 5.0, false);
        add("can-une", "CAD", &["unemployment rate"], A::StatCan, "2062815", Tf::None, "%", "Statistics Canada · unemployment rate", 1, 0.1, false);
        add("can-cpi-mm", "CAD", &["cpi m/m"], A::StatCan, "41690973", Tf::PctChange, "%", "Statistics Canada · consumer prices, m/m (computed from the index)", 1, 0.0, false);
        add("can-cpi-yy", "CAD", &["cpi y/y"], A::StatCan, "41690973", Tf::Yoy, "%", "Statistics Canada · consumer prices, y/y (computed from the index)", 1, 0.0, false);
        add("can-gdp-mm", "CAD", &["gdp m/m"], A::StatCan, "65201210", Tf::PctChange, "%", "Statistics Canada · GDP by industry, m/m (computed)", 2, 0.2, false);
        add("abs-cpi-yy", "AUD", &["cpi y/y", "monthly cpi indicator y/y"], A::Abs, "CPI/3.10001.10.50.M", Tf::None, "%", "ABS · consumer prices, y/y", 1, 0.1, false);
        add("abs-cpi-mm", "AUD", &["cpi m/m"], A::Abs, "CPI/2.10001.10.50.M", Tf::None, "%", "ABS · consumer prices, m/m", 1, 0.1, false);
        add("abs-tm-mm", "AUD", &["trimmed mean cpi m/m"], A::Abs, "CPI/2.999902.20.50.M", Tf::None, "%", "ABS · trimmed mean consumer prices, m/m", 1, 0.2, false);
        add("abs-tm-yy", "AUD", &["trimmed mean cpi y/y"], A::Abs, "CPI/3.999902.20.50.M", Tf::None, "%", "ABS · trimmed mean consumer prices, y/y", 1, 0.2, false);
        add("abs-emp", "AUD", &["employment change"], A::Abs, "LF/M3.3.1599.20.AUS.M", Tf::DiffK, "K", "ABS · employment, monthly change", 1, 5.0, false);
        add("abs-une", "AUD", &["unemployment rate"], A::Abs, "LF/M13.3.1599.20.AUS.M", Tf::None, "%", "ABS · unemployment rate", 1, 0.1, false);
        add("abs-wpi", "AUD", &["wage price index q/q"], A::Abs, "WPI/2.THRPEB.7.TOT.20.AUS.Q", Tf::None, "%", "ABS · wage price index, q/q", 1, 0.2, true);
        add("abs-gdp", "AUD", &["gdp q/q"], A::Abs, "ANA_AGG/M2.GPM.20.AUS.Q", Tf::None, "%", "ABS · GDP, q/q", 1, 0.3, true);
        add("us-retail", "USD", &["retail sales m/m"], A::Census, "adv44X72.txt", Tf::PctChange, "%", "US Census Bureau · advance retail sales, m/m (computed)", 1, 0.4, false);
        add("us-core-retail", "USD", &["core retail sales m/m"], A::Census, "adv44Y72.txt", Tf::PctChange, "%", "US Census Bureau · advance retail sales excluding motor vehicles, m/m (computed)", 1, 0.4, false);
        add("uom-sent", "USD", &["prelim uom consumer sentiment", "revised uom consumer sentiment"], A::Umich, "tbmics.csv#0", Tf::None, "", "University of Michigan · consumer sentiment", 0, 0.5, false);
        add("uom-infl", "USD", &["prelim uom inflation expectations", "revised uom inflation expectations"], A::Umich, "tbmpx1px5.csv#0", Tf::None, "%", "University of Michigan · inflation expectations, one year", 0, 0.3, false);
        add("bls-nfp", "USD", &["non-farm employment change"], A::Bls, "CES0000000001", Tf::DiffK, "K", "BLS · total nonfarm payrolls, monthly change", 1, 150.0, false);
        add("bls-une", "USD", &["unemployment rate"], A::Bls, "LNS14000000", Tf::None, "%", "BLS · unemployment rate", 1, 0.1, false);
        add("bls-ahe", "USD", &["average hourly earnings m/m"], A::Bls, "CES0500000003", Tf::PctChange, "%", "BLS · average hourly earnings, m/m (computed)", 1, 0.2, false);
        add("bls-cpi-sa", "USD", &["cpi m/m"], A::Bls, "CUSR0000SA0", Tf::PctChange, "%", "BLS · CPI-U, SA, m/m", 1, 0.1, false);
        add("bls-core-sa", "USD", &["core cpi m/m"], A::Bls, "CUSR0000SA0L1E", Tf::PctChange, "%", "BLS · core CPI-U, SA, m/m", 1, 0.1, false);
        add("bls-cpi-yy", "USD", &["cpi y/y"], A::Bls, "CUUR0000SA0", Tf::Yoy, "%", "BLS · CPI-U, y/y", 1, 0.0, false);
        add("bls-core-yy", "USD", &["core cpi y/y"], A::Bls, "CUUR0000SA0L1E", Tf::Yoy, "%", "BLS · core CPI-U, y/y", 1, 0.0, false);
        add("bls-ppi-sa", "USD", &["ppi m/m"], A::Bls, "WPSFD4", Tf::PctChange, "%", "BLS · PPI final demand, SA, m/m", 1, 0.3, false);
        add("bls-coreppi-sa", "USD", &["core ppi m/m"], A::Bls, "WPSFD49104", Tf::PctChange, "%", "BLS · PPI final demand less foods and energy, SA, m/m", 1, 0.3, false);
        for d in defs() {
            if d.tf != Tf::None || (d.ccy == "GBP" && d.id.starts_with("une-")) {
                continue;
            }
            out.push(ActualDef {
                def: d.clone(),
                prov_label: if d.prov == Prov::Valet { "Bank of Canada Valet".into() } else { "OECD".into() },
                agency: None,
                lag: 1,
                tol: if d.prov == Prov::Valet { 0.2 } else { 0.0 },
                same_month: false,
            });
        }
        for (id, titles, query, source) in [
            ("deu-cpi-mm", ["german prelim cpi m/m", "german final cpi m/m"], format!("{PRICES}DEU.M.N.CPI.PC._T.N.G1"), "OECD · Germany consumer prices, m/m"),
            ("deu-cpi-yy", ["german prelim cpi y/y", "german final cpi y/y"], format!("{PRICES}DEU.M.N.CPI.PA._T.N.GY"), "OECD · Germany consumer prices, y/y"),
        ] {
            out.push(ActualDef {
                def: Def { id: id.into(), ccy: "EUR".into(), titles: sv(&titles), prov: Prov::Oecd, query, tf: Tf::None, unit: "%".into(), source, q: false },
                prov_label: "OECD".into(),
                agency: None,
                lag: 1,
                tol: 0.0,
                same_month: false,
            });
        }
        out
    })
}

fn actual_defs_for(e: &Event) -> Vec<&'static ActualDef> {
    let t = e.title.to_lowercase();
    actual_defs().iter().filter(|d| d.def.ccy == e.currency && d.def.titles.contains(&t)).collect()
}

/// A copy downloaded before the release is useless, one from just after it is asked again soon, an old one seldom.
fn official_ttl(e: &Event, bls: bool) -> u64 {
    let since = (Utc::now() - e.time).num_seconds();
    (since / 3).clamp(if bls { 600 } else { 60 }, 3 * 3600) as u64
}

fn decide(e: &Event, ad: &ActualDef, mut pts: Points, fetched: Option<DateTime<Utc>>) -> OfficialActual {
    let none = OfficialActual::default();
    let def = &ad.def;
    if let Some(id) = &ad.agency {
        if fetched.map(|f| f < e.time).unwrap_or(false) {
            return none;
        }
        if id.agency == Agency::Bls && (def.tf == Tf::PctChange || def.tf == Tf::Yoy) {
            for p in pts.iter_mut() {
                p.1 = (p.1 * 1000.0).round() / 1000.0;
            }
        }
        pts = match def.tf {
            Tf::PctChange => official::pct_change(&pts, 1),
            Tf::Yoy => official::pct_change(&pts, 12),
            Tf::DiffK => official::diff(&pts),
            _ => pts,
        };
    }
    let rel = e.time.date_naive();
    let target = if def.q {
        let qs = ymd(rel.year(), ((rel.month() - 1) / 3) * 3 + 1, 1).unwrap();
        let t = add_months(qs, -3);
        if (rel - add_months(t, 3)).num_days() > 100 {
            return none;
        }
        t
    } else {
        let mut t = add_months(ymd(rel.year(), rel.month(), 1).unwrap(), -ad.lag);
        let tl = e.title.to_lowercase();
        let early = ad.agency.is_none() && (tl.contains("flash") || tl.contains("prelim"));
        if early && rel.day() >= 15 {
            t = ymd(rel.year(), rel.month(), 1).unwrap();
        }
        t
    };
    let Some(i) = pts.iter().rposition(|p| p.0 == target) else { return none };
    let like = if e.previous.num() { &e.previous } else { &e.forecast };
    let dec = (if e.previous.num() { e.previous.decimals } else { 0 }).max(if e.forecast.num() { e.forecast.decimals } else { 0 });
    if like.suffix != def.unit {
        return none;
    }
    let tl = e.title.to_lowercase();
    let is_final = tl.starts_with("final") || e.title.contains(" Final ") || tl.contains(" final ") || tl.starts_with("revised");
    let mut o = OfficialActual::default();
    if e.previous.num() {
        let j = if is_final { i as i64 } else { i as i64 - 1 };
        if j < 0 {
            return none;
        }
        let f = 10f64.powi(e.previous.decimals);
        let seen = (pts[j as usize].1 * f).round() / f;
        let gap = (seen - e.previous.v).abs();
        let tol = if is_final && ad.same_month { if def.unit == "%" { 1.0 } else { 6.0 } } else { ad.tol };
        if gap > tol.max(0.5 / f) + 1e-9 {
            return none;
        }
        if is_final && ad.same_month && gap < 0.5 / f && fetched.map(|x| (x - e.time).num_seconds() < 2 * 3600).unwrap_or(false) {
            return none;
        }
        if !is_final && gap >= 0.5 / f {
            o.revised = parse_value(&format_like(seen, &e.previous, false));
        }
    } else if is_final {
        return none;
    }
    if def.tf != Tf::None || ad.agency.is_none() {
        let f = 10f64.powi(dec);
        let x = pts[i].1.abs() * f;
        if (x - x.floor() - 0.5).abs() < 0.02 {
            return none;
        }
    }
    let mut v = like.clone();
    v.decimals = dec;
    v.text = format_like(pts[i].1, &v, false);
    o.value = parse_value(&v.text);
    let per = if def.q {
        format!("Q{} {}", (target.month() - 1) / 3 + 1, target.year())
    } else {
        format!("{} {}", MONTHS[target.month0() as usize], target.year())
    };
    o.note = format!("{} official series\n{}, {} = {} (previous checked against the calendar)", ad.prov_label, def.source, per, fixed(pts[i].1, 3));
    o
}

pub fn can_official(e: &Event) -> bool {
    !actual_defs_for(e).is_empty()
}

/// The official figure of a past release, when an official series publishes it (the office itself first, the
/// international compilation when it does not have it). Never estimates: an empty value when the series does not prove it.
pub async fn official_actual(e: &Event) -> OfficialActual {
    let list = actual_defs_for(e);
    if list.is_empty() || e.actual.has() || e.time > Utc::now() || (!e.previous.num() && !e.forecast.num()) {
        return OfficialActual::default();
    }
    for ad in list {
        let (pts, fetched) = if let Some(id) = &ad.agency {
            let a = official::fetch(id, official_ttl(e, id.agency == Agency::Bls)).await;
            (a.pts, a.fetched)
        } else if ad.def.prov == Prov::Oecd {
            let rep = net::fetch(oecd_request(&ad.def.query, 3 * 3600)).await;
            let body = rep.body.clone();
            (tokio::task::spawn_blocking(move || parse_oecd(&body)).await.unwrap_or_default(), None)
        } else {
            let url = format!("https://www.bankofcanada.ca/valet/observations/{}/json?start_date=2000-01-01", ad.def.query);
            let rep = net::fetch(net::Request::get(url).ttl(official_ttl(e, false))).await;
            (parse_valet(&rep.body, &ad.def.query), None)
        };
        let o = decide(e, ad, pts, fetched);
        if o.value.has() {
            return o;
        }
    }
    OfficialActual::default()
}

struct SplitDef {
    ccy: &'static str,
    title: &'static str,
    agency: Agency,
    full: &'static str,
    part: &'static str,
}
const SPLITS: &[SplitDef] = &[
    SplitDef { ccy: "AUD", title: "employment change", agency: Agency::Abs, full: "LF/M1.3.1599.20.AUS.M", part: "LF/M2.3.1599.20.AUS.M" },
    SplitDef { ccy: "CAD", title: "employment change", agency: Agency::StatCan, full: "2062812", part: "2062813" },
    SplitDef { ccy: "USD", title: "non-farm employment change", agency: Agency::Bls, full: "LNS12500000", part: "LNS12600000" },
];
fn split_for(e: &Event) -> Option<&'static SplitDef> {
    let t = e.title.to_lowercase();
    SPLITS.iter().find(|d| e.currency == d.ccy && t == d.title)
}
pub fn has_official_details(e: &Event) -> bool {
    split_for(e).is_some()
}
pub fn official_details_source(e: &Event) -> String {
    split_for(e).map(|d| official::agency_name(d.agency).to_string()).unwrap_or_default()
}

/// Full-time and part-time jobs behind an employment change, from the same office (AUD, CAD, USD).
pub async fn official_details(e: &Event) -> Vec<Detail> {
    let Some(d) = split_for(e) else { return vec![] };
    if e.time > Utc::now() {
        return vec![];
    }
    let rel = e.time.date_naive();
    let target = add_months(ymd(rel.year(), rel.month(), 1).unwrap(), -1);
    let ttl = official_ttl(e, d.agency == Agency::Bls);
    let full = official::fetch(&official::Id::new(d.agency, d.full), ttl).await;
    let part = official::fetch(&official::Id::new(d.agency, d.part), ttl).await;
    let read = |a: &official::Answer, name: &str| -> Option<Detail> {
        if !a.ok() || a.fetched.map(|f| f < e.time).unwrap_or(false) {
            return None;
        }
        let ch = official::diff(&a.pts);
        let mut x = None;
        for i in 1..ch.len() {
            if ch[i].0 != target {
                continue;
            }
            let like = Value::with(f64::NAN, "K", 1);
            x = Some(Detail {
                name: name.into(),
                actual: format_like(ch[i].1, &like, true),
                forecast: String::new(),
                previous: format_like(ch[i - 1].1, &like, true),
                revised: String::new(),
                source: official::agency_name(d.agency).into(),
                at: a.fetched,
            });
        }
        x
    };
    match (read(&full, "Full-time jobs"), read(&part, "Part-time jobs")) {
        (Some(f), Some(p)) => vec![f, p],
        _ => vec![],
    }
}
