//! Official statistics read at the agency that publishes them, with no key and no account (the Qt app's macro/Official).
//! Used where the international compilations (OECD, BIS) come weeks later: the calendar's actuals (history.rs) and the
//! macro indicators (dw-economy). One figure per period, as published; nothing is estimated.
use crate::util::{add_months, month_index, ymd};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use dw_core::{net, Access, Registry, Source};
use parking_lot::Mutex;
use serde_json::Value as J;
use std::collections::HashMap;
use std::sync::OnceLock;
use tokio::sync::oneshot;

pub type Points = Vec<(NaiveDate, f64)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Agency {
    Ons,
    StatCan,
    Abs,
    Census,
    Umich,
    Bls,
    SnbCube,
    EstatDashboard,
}

#[derive(Clone, Debug)]
pub struct Id {
    pub agency: Agency,
    pub key: String,
}
impl Id {
    pub fn new(agency: Agency, key: &str) -> Id {
        Id { agency, key: key.into() }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Answer {
    pub pts: Points,
    pub fetched: Option<DateTime<Utc>>,
    pub error: String,
}
impl Answer {
    pub fn ok(&self) -> bool {
        self.error.is_empty() && !self.pts.is_empty()
    }
}

pub fn agency_name(a: Agency) -> &'static str {
    match a {
        Agency::Ons => "ONS",
        Agency::StatCan => "Statistics Canada",
        Agency::Abs => "ABS",
        Agency::Census => "US Census Bureau",
        Agency::Umich => "University of Michigan",
        Agency::Bls => "BLS",
        Agency::SnbCube => "SNB data portal",
        Agency::EstatDashboard => "Statistics Bureau of Japan",
    }
}

pub fn register_sources(r: &mut Registry) {
    let s = |id: &str, publisher: &str, host: &str, pace: u64, data: &str, terms: &str, pages: &[&str]| Source {
        id: id.into(),
        publisher: publisher.into(),
        hosts: vec![host.into()],
        access: Access::Keyless,
        pace_ms: pace,
        data: data.into(),
        terms: terms.into(),
        pages: pages.iter().map(|p| p.to_string()).collect(),
        ..Default::default()
    };
    r.source(s("ons", "UK Office for National Statistics", "www.ons.gov.uk", 3000,
        "UK consumer prices, unemployment, earnings, GDP and retail sales as published",
        "Open Government Licence v3.0: free reuse with attribution", &["news/calendar", "economy/macro"]));
    r.source(s("statcan", "Statistics Canada", "www150.statcan.gc.ca", 3000,
        "Canadian employment, unemployment, consumer prices and monthly GDP as published (web data service)",
        "Statistics Canada Open Licence: free reuse with attribution", &["news/calendar", "economy/macro"]));
    r.source(s("abs", "Australian Bureau of Statistics", "data.api.abs.gov.au", 3000,
        "Australian consumer prices, employment, unemployment and wages as published (data API)",
        "Creative Commons Attribution 4.0", &["news/calendar", "economy/macro"]));
    r.source(s("census", "US Census Bureau", "www.census.gov", 3000, "US advance retail sales, seasonally adjusted",
        "US government work, public domain", &["news/calendar"]));
    r.source(s("umich", "University of Michigan, Surveys of Consumers", "www.sca.isr.umich.edu", 5000,
        "US consumer sentiment and inflation expectations", "Public data files; reuse with attribution", &["news/calendar"]));
    r.source(s("estat-dashboard", "Statistics Bureau of Japan (Statistics Dashboard API)", "dashboard.e-stat.go.jp", 3000,
        "Japanese consumer prices, all items and less fresh food, y/y, as published",
        "Government of Japan Standard Terms of Use: free reuse with the source stated", &["news/calendar", "economy/macro"]));
    // BLS (api.bls.gov) is declared with the calendar's history (history.rs), the same host.
}

fn number(s: &str) -> Option<f64> {
    s.trim().replace(',', "").parse::<f64>().ok()
}

/// "2026-10", "2026-Q3", "2026 Q3" or "2026-10-01" → the first day of the period.
fn period_start(p: &str) -> Option<NaiveDate> {
    let b = p.as_bytes();
    if b.len() >= 7 && b[5] == b'Q' {
        let y = p.get(..4)?.parse().ok()?;
        let q: u32 = p.get(6..7)?.parse().ok()?;
        return ymd(y, (q - 1) * 3 + 1, 1);
    }
    if b.len() >= 7 && b[4] == b'-' {
        return ymd(p.get(..4)?.parse().ok()?, p.get(5..7)?.parse().ok()?, 1);
    }
    None
}

pub fn sort_unique(v: &mut Points) {
    v.sort_by(|a, b| a.0.cmp(&b.0));
    let mut u: Points = Vec::with_capacity(v.len());
    for p in v.drain(..) {
        match u.last_mut() {
            Some(l) if l.0 == p.0 => *l = p,
            _ => u.push(p),
        }
    }
    *v = u;
}

pub fn parse_ons(body: &[u8]) -> Points {
    let mut out = vec![];
    let o: J = serde_json::from_slice(body).unwrap_or(J::Null);
    let read = |a: &J, quarters: bool, out: &mut Points| {
        for m in a.as_array().into_iter().flatten() {
            let d: Vec<&str> = m["date"].as_str().unwrap_or("").split_whitespace().collect();
            let Some(x) = m["value"].as_str().and_then(number) else { continue };
            if d.len() != 2 {
                continue;
            }
            let month = if quarters {
                if d[1].starts_with('Q') { d[1][1..].parse::<u32>().ok().map(|q| (q - 1) * 3 + 1).unwrap_or(0) } else { 0 }
            } else {
                month_index(d[1]).unwrap_or(0)
            };
            if let Some(day) = d[0].parse().ok().and_then(|y| ymd(y, month, 1)) {
                out.push((day, x));
            }
        }
    };
    read(&o["months"], false, &mut out);
    if out.is_empty() {
        read(&o["quarters"], true, &mut out);
    }
    sort_unique(&mut out);
    out
}

pub fn parse_statcan(body: &[u8]) -> Points {
    let mut out = vec![];
    let a: J = serde_json::from_slice(body).unwrap_or(J::Null);
    for ao in a.as_array().into_iter().flatten() {
        if ao["status"].as_str() != Some("SUCCESS") {
            continue;
        }
        for p in ao["object"]["vectorDataPoint"].as_array().into_iter().flatten() {
            let d = p["refPer"].as_str().and_then(crate::util::parse_date);
            if let (Some(d), Some(v)) = (d, p["value"].as_f64()) {
                out.push((d, v));
            }
        }
    }
    sort_unique(&mut out);
    out
}

/// SDMX csv of ONE series, columns found by name.
pub fn parse_abs(body: &[u8]) -> Points {
    let text = String::from_utf8_lossy(body);
    let mut lines = text.split('\n');
    let Some(head) = lines.next() else { return vec![] };
    let head: Vec<&str> = head.trim().split(',').collect();
    let (Some(ti), Some(vi)) = (head.iter().position(|h| *h == "TIME_PERIOD"), head.iter().position(|h| *h == "OBS_VALUE")) else { return vec![] };
    let mut out = vec![];
    let mut first_key: Option<String> = None;
    for line in lines {
        let f: Vec<&str> = line.trim().split(',').collect();
        if f.len() <= ti.max(vi) {
            continue;
        }
        let key = f[..ti].join(",");
        match &first_key {
            None => first_key = Some(key),
            Some(k) if *k != key => return vec![],
            _ => {}
        }
        if let (Some(v), Some(d)) = (f[vi].parse::<f64>().ok(), period_start(f[ti])) {
            out.push((d, v));
        }
    }
    sort_unique(&mut out);
    out
}

/// "2026   729915   740502 …": the first table of the file (adjusted sales); seasonal factors follow.
pub fn parse_census(body: &[u8]) -> Points {
    let text = String::from_utf8_lossy(body);
    let mut out = vec![];
    let mut last_year = 0;
    for raw in text.split('\n') {
        let f: Vec<&str> = raw.split_whitespace().collect();
        if f.is_empty() {
            continue;
        }
        let year = f[0].parse::<i32>().ok().filter(|y| (1990..=2100).contains(y));
        let Some(year) = year else {
            if last_year != 0 && !f[0].starts_with(|c: char| c.is_ascii_digit()) {
                break;
            }
            continue;
        };
        if last_year != 0 && (year - last_year).abs() != 1 {
            break;
        }
        last_year = year;
        for m in 1..f.len().min(13) {
            if let Some(v) = number(f[m]).filter(|v| *v > 1000.0) {
                if let Some(d) = ymd(year, m as u32, 1) {
                    out.push((d, v));
                }
            }
        }
    }
    sort_unique(&mut out);
    out
}

/// "November,2026,51.5" or "November,2026,3.7,3.3".
pub fn parse_umich(body: &[u8], column: usize) -> Points {
    let text = String::from_utf8_lossy(body);
    let mut out = vec![];
    for raw in text.split('\n') {
        let f: Vec<&str> = raw.trim().split(',').collect();
        if f.len() < 3 + column {
            continue;
        }
        let (Some(m), Ok(y), Some(v)) = (month_index(f[0]), f[1].trim().parse::<i32>(), number(f[2 + column])) else { continue };
        if let Some(d) = ymd(y, m, 1) {
            out.push((d, v));
        }
    }
    sort_unique(&mut out);
    out
}

pub fn parse_bls(body: &[u8]) -> Points {
    let o: J = serde_json::from_slice(body).unwrap_or(J::Null);
    parse_bls_json(&o, None)
}
fn parse_bls_json(o: &J, only: Option<&str>) -> Points {
    let mut out = vec![];
    for s in o["Results"]["series"].as_array().into_iter().flatten() {
        if let Some(id) = only {
            if s["seriesID"].as_str() != Some(id) {
                continue;
            }
        }
        for v in s["data"].as_array().into_iter().flatten() {
            let per = v["period"].as_str().unwrap_or("");
            if !per.starts_with('M') || per == "M13" {
                continue;
            }
            let (Some(x), Some(y), Ok(m)) = (v["value"].as_str().and_then(number), v["year"].as_str().and_then(|y| y.parse().ok()), per[1..].parse::<u32>()) else { continue };
            if let Some(d) = ymd(y, m, 1) {
                out.push((d, x));
            }
        }
    }
    sort_unique(&mut out);
    out
}

/// `"2026-10";"D0 value";"D1 value";"2.9"` lines of a cube; `dims` = the values the columns after the date must have.
pub fn parse_snb(body: &[u8], dims: &[String]) -> Points {
    let text = String::from_utf8_lossy(body);
    let mut out = vec![];
    for raw in text.split('\n') {
        let line = raw.trim().replace('"', "");
        let f: Vec<&str> = line.split(';').collect();
        if f.len() < 2 + dims.len() {
            continue;
        }
        if dims.iter().enumerate().any(|(i, d)| f[1 + i] != d) {
            continue;
        }
        if let (Some(v), Some(d)) = (number(f[1 + dims.len()]), period_start(f[0])) {
            out.push((d, v));
        }
    }
    sort_unique(&mut out);
    out
}

/// codes[0] is the current series; the ones after it only give the dates before it starts.
pub fn parse_estat_dashboard(body: &[u8], codes: &[String]) -> Points {
    let o: J = serde_json::from_slice(body).unwrap_or(J::Null);
    let obj = &o["GET_STATS"]["STATISTICAL_DATA"]["DATA_INF"]["DATA_OBJ"];
    let rows: Vec<&J> = match obj {
        J::Array(a) => a.iter().collect(),
        J::Null => vec![],
        x => vec![x],
    };
    let mut by: HashMap<String, Points> = HashMap::new();
    for r in rows {
        let v = &r["VALUE"];
        let t = v["@time"].as_str().unwrap_or("");
        let Some(x) = v["$"].as_str().and_then(number) else { continue };
        if t.len() < 6 {
            continue;
        }
        // checked slices: six bytes need not be six ASCII characters
        if let Some(d) = t.get(..4).and_then(|y| y.parse().ok()).and_then(|y| t.get(4..6).and_then(|m| m.parse().ok()).and_then(|m| ymd(y, m, 1))) {
            by.entry(v["@indicator"].as_str().unwrap_or("").to_string()).or_default().push((d, x));
        }
    }
    let mut out: Points = vec![];
    for c in codes {
        let mut p = by.remove(c).unwrap_or_default();
        sort_unique(&mut p);
        if out.is_empty() {
            out = p;
            continue;
        }
        let first = out[0].0;
        let mut head: Points = p.into_iter().filter(|q| q.0 < first).collect();
        head.extend(out);
        out = head;
    }
    out
}

/// Percent change over `lag` points of a series (1: on the previous period; 12: over a year of months; 4: of
/// quarters). A hole gives no figure rather than one over the wrong span.
pub fn pct_change(level: &Points, lag: i32) -> Points {
    let mut out = vec![];
    if level.len() < 2 || lag < 1 {
        return out;
    }
    let mut step = 12;
    let mut by: HashMap<NaiveDate, f64> = HashMap::new();
    for i in 0..level.len() {
        by.insert(level[i].0, level[i].1);
        if i == 0 || i + 8 < level.len() {
            continue;
        }
        let (a, b) = (level[i - 1].0, level[i].0);
        let months = (b.year() - a.year()) * 12 + b.month() as i32 - a.month() as i32;
        if months > 0 {
            step = step.min(months);
        }
    }
    for (d, v) in level {
        let Some(p) = by.get(&add_months(*d, -step * lag)) else { continue };
        if *p == 0.0 {
            continue;
        }
        out.push((*d, (v / p - 1.0) * 100.0));
    }
    out
}

/// Difference with the previous period.
pub fn diff(level: &Points) -> Points {
    let mut out = vec![];
    for i in 1..level.len() {
        let (a, b) = (level[i - 1].0, level[i].0);
        if add_months(a, 1) == b || add_months(a, 3) == b {
            out.push((b, level[i].1 - level[i - 1].1));
        }
    }
    out
}

// ------------------------------------------------------------------------------------------------ BLS batching
/// The keyless API v1 allows 25 queries a day from one address: the series asked within a second and a half go in one
/// POST with every series Deepwater reads, so one cached answer serves the macro data and the calendar alike.
const BLS_SERIES: &[&str] = &[
    "CES0000000001", "CES0500000003", "CUSR0000SA0", "CUSR0000SA0L1E", "CUUR0000SA0", "CUUR0000SA0L1E", "LNS12500000",
    "LNS12600000", "LNS14000000", "WPSFD4", "WPSFD49104",
];
struct BlsAsk {
    key: String,
    ttl: u64,
    tx: oneshot::Sender<Answer>,
}
fn bls_asks() -> &'static Mutex<(Vec<BlsAsk>, bool)> {
    static A: OnceLock<Mutex<(Vec<BlsAsk>, bool)>> = OnceLock::new();
    A.get_or_init(Default::default)
}

fn bls_refusal(body: &[u8]) -> Option<String> {
    let o: J = serde_json::from_slice(body).ok()?;
    let status = o["status"].as_str().unwrap_or("");
    if status.is_empty() || status == "REQUEST_SUCCEEDED" {
        return None;
    }
    let m = o["message"].as_array().and_then(|a| a.first()).and_then(|x| x.as_str()).map(|s| s.chars().take(160).collect::<String>());
    Some(format!("BLS: {}", m.unwrap_or_else(|| status.to_string())))
}

async fn bls_flush() {
    let mut asks: Vec<BlsAsk> = {
        let mut g = bls_asks().lock();
        g.1 = false;
        std::mem::take(&mut g.0)
    };
    while !asks.is_empty() {
        let mut keys: Vec<String> = BLS_SERIES.iter().map(|s| s.to_string()).collect();
        let mut batch = vec![];
        let mut rest = vec![];
        for a in asks.drain(..) {
            if !keys.contains(&a.key) && keys.len() >= 25 {
                rest.push(a);
                continue;
            }
            if !keys.contains(&a.key) {
                keys.push(a.key.clone());
            }
            batch.push(a);
        }
        asks = rest;
        keys.sort();
        let ttl = batch.iter().map(|a| a.ttl).min().unwrap_or(3600);
        let year = Utc::now().year();
        let body = serde_json::json!({"seriesid": keys, "startyear": (year - 9).to_string(), "endyear": year.to_string()});
        let req = net::Request::post("https://api.bls.gov/publicAPI/v1/timeseries/data/", serde_json::to_vec(&body).unwrap_or_default())
            .ttl(ttl)
            .timeout_ms(60_000)
            .header("Content-Type", "application/json")
            .cache_key(format!("BLS v1 {}-{} {}", year - 9, year, keys.join(",")))
            .refused_if(bls_refusal);
        let rep = net::fetch(req).await;
        let parsed: J = if !rep.body.is_empty() && bls_refusal(&rep.body).is_none() { serde_json::from_slice(&rep.body).unwrap_or(J::Null) } else { J::Null };
        for a in batch {
            let mut ans = Answer { fetched: rep.fetched, ..Default::default() };
            if !parsed.is_null() {
                ans.pts = parse_bls_json(&parsed, Some(&a.key));
            }
            if ans.pts.is_empty() {
                ans.error = if rep.error.is_empty() { "unexpected answer".into() } else { rep.error.clone() };
            }
            let _ = a.tx.send(ans);
        }
    }
}

/// A copy younger than ttl_sec is served without a request.
pub async fn fetch(id: &Id, ttl_sec: u64) -> Answer {
    if id.agency == Agency::Bls {
        let (tx, rx) = oneshot::channel();
        let arm = {
            let mut g = bls_asks().lock();
            g.0.push(BlsAsk { key: id.key.clone(), ttl: ttl_sec, tx });
            let arm = !g.1;
            g.1 = true;
            arm
        };
        if arm {
            tokio::spawn(async {
                tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
                bls_flush().await;
            });
        }
        return rx.await.unwrap_or_else(|_| Answer { error: "request dropped".into(), ..Default::default() });
    }
    let year = Utc::now().year();
    let mut req;
    let key = id.key.clone();
    let parse: Box<dyn Fn(&[u8]) -> Points + Send> = match id.agency {
        Agency::Ons => {
            req = net::Request::get(format!("https://www.ons.gov.uk/{}/data", key));
            Box::new(parse_ons)
        }
        Agency::StatCan => {
            req = net::Request::get(format!(
                "https://www150.statcan.gc.ca/t1/wds/rest/getDataFromVectorByReferencePeriodRange?vectorIds=%22{key}%22&startRefPeriod={}-01-01&endReferencePeriod={}-12-31",
                year - 10,
                year
            ));
            Box::new(parse_statcan)
        }
        Agency::Abs => {
            req = net::Request::get(format!("https://data.api.abs.gov.au/rest/data/{key}?startPeriod={}&format=csv", year - 10))
                .header("Accept", "application/vnd.sdmx.data+csv");
            Box::new(parse_abs)
        }
        Agency::Census => {
            req = net::Request::get(format!("https://www.census.gov/retail/marts/www/{key}"));
            Box::new(parse_census)
        }
        Agency::Umich => {
            let (file, col) = key.split_once('#').unwrap_or((key.as_str(), "0"));
            let column: usize = col.parse().unwrap_or(0);
            req = net::Request::get(format!("https://www.sca.isr.umich.edu/files/{file}"));
            Box::new(move |b: &[u8]| parse_umich(b, column))
        }
        Agency::SnbCube => {
            let mut dims: Vec<String> = key.split(';').map(str::to_string).collect();
            let cube = dims.remove(0);
            req = net::Request::get(format!("https://data.snb.ch/api/cube/{cube}/data/csv/en?fromDate={}-01", year - 10));
            Box::new(move |b: &[u8]| parse_snb(b, &dims))
        }
        Agency::EstatDashboard => {
            let codes: Vec<String> = key.split(';').map(str::to_string).collect();
            req = net::Request::get(format!(
                "https://dashboard.e-stat.go.jp/api/1.0/Json/getData?Lang=EN&IndicatorCode={}&RegionalRank=2&Cycle=1&TimeFrom={}0101",
                codes.join(","),
                year - 10
            ));
            Box::new(move |b: &[u8]| parse_estat_dashboard(b, &codes))
        }
        Agency::Bls => unreachable!(),
    };
    req = req.ttl(ttl_sec).timeout_ms(60_000);
    let rep = net::fetch(req).await;
    let body = rep.body.clone();
    let pts = if body.is_empty() { vec![] } else { tokio::task::spawn_blocking(move || parse(&body)).await.unwrap_or_default() };
    let mut a = Answer { pts, fetched: rep.fetched, error: String::new() };
    if a.pts.is_empty() {
        a.error = if rep.describe().is_empty() { "unexpected answer".into() } else { rep.describe() };
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    fn d(y: i32, m: u32) -> NaiveDate {
        ymd(y, m, 1).unwrap()
    }
    #[test]
    fn estat_times_that_are_not_ascii_are_skipped() {
        let v = |t: &str| serde_json::json!({"@time": t, "$": "1.5", "@indicator": "X"});
        let body = serde_json::json!({"GET_STATS":{"STATISTICAL_DATA":{"DATA_INF":{"DATA_OBJ":[
            {"VALUE": v("20é101")}, {"VALUE": v("2é2601")}, {"VALUE": v("202603xx")}]}}}});
        let p = parse_estat_dashboard(&serde_json::to_vec(&body).unwrap(), &["X".to_string()]);
        assert_eq!(p, vec![(d(2026, 3), 1.5)]);
    }
    #[test]
    fn pct_change_skips_holes() {
        let mut level: Points = (1..=12).map(|m| (d(2025, m), 100.0 + m as f64)).collect();
        level.extend((1..=12).filter(|m| *m != 10).map(|m| (d(2026, m), 110.0 + m as f64)));
        let y = pct_change(&level, 12);
        assert!(y.iter().all(|p| p.0.year() == 2026));
        assert_eq!(y.len(), 11);
        assert!((y[0].1 - (111.0 / 101.0 - 1.0) * 100.0).abs() < 1e-9);
        let df = diff(&vec![(d(2026, 1), 10.0), (d(2026, 2), 12.5), (d(2026, 4), 13.0)]);
        assert_eq!(df, vec![(d(2026, 2), 2.5)]);
    }
    #[test]
    fn parsers() {
        let ons = br#"{"months":[{"date":"2026 OCT","value":"3.6"},{"date":"2026 SEP","value":"3.8"}]}"#;
        assert_eq!(parse_ons(ons), vec![(d(2026, 9), 3.8), (d(2026, 10), 3.6)]);
        let snb = b"\"2026-10\";\"VVP\";\"0.1\"\n\"2026-10\";\"X\";\"9\"\n";
        assert_eq!(parse_snb(snb, &["VVP".to_string()]), vec![(d(2026, 10), 0.1)]);
        let um = b"November,2026,51.5\nOctober,2026,53.6\n";
        assert_eq!(parse_umich(um, 0), vec![(d(2026, 10), 53.6), (d(2026, 11), 51.5)]);
    }
}
