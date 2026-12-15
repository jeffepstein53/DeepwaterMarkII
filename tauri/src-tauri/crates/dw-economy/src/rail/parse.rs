//! The rail freight sources' formats, each read into series of (period start "YYYY-MM-DD", value in base units: carloads,
//! tonnes, tonne-km). Pure functions, so the recorded answers of tests/fixtures/rail check them.
use anyhow::{anyhow, bail, Context};
use chrono::{Duration, NaiveDate};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// One series: (first day of the period, value), oldest first.
pub type Pts = Vec<(String, f64)>;
pub type Bag = BTreeMap<String, Pts>;

fn day(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

/// "2026-10-01T00:00:00.000", "2026-10-01", "2026-10", "2026-Q3", "2026 Q3" or "2026" → the period's first day.
pub fn period_start(p: &str) -> Option<String> {
    let p = p.trim();
    let year: i32 = p.get(..4)?.parse().ok()?;
    let rest = p.get(4..).unwrap_or("").trim_start_matches(['-', ' ']);
    let month = if rest.is_empty() {
        1
    } else if let Some(q) = rest.strip_prefix('Q') {
        let q: u32 = q.get(..1)?.parse().ok()?;
        if !(1..=4).contains(&q) {
            return None;
        }
        (q - 1) * 3 + 1
    } else {
        rest.get(..2)?.parse().ok()?
    };
    let d: u32 = if rest.len() >= 5 && rest.as_bytes()[2] == b'-' { rest.get(3..5)?.parse().ok()? } else { 1 };
    NaiveDate::from_ymd_opt(year, month, d).map(day)
}

fn sort(bag: &mut Bag) {
    for pts in bag.values_mut() {
        pts.sort_by(|a, b| a.0.cmp(&b.0));
        pts.dedup_by(|a, b| a.0 == b.0);
    }
    bag.retain(|_, p| !p.is_empty());
}

fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
    .filter(|x: &f64| x.is_finite())
}

// ------------------------------------------------------------------------------------------------ BTS (US, monthly)
/// The BTS "Transportation Services Index and Seasonally-Adjusted Transportation Data" rows (Socrata JSON): the
/// seasonally adjusted rail carloads and intermodal units (FRED's RAILFRTCARLOADSD11 / RAILFRTINTERMODALD11 come from
/// here). Keys "carloads", "intermodal". A month not yet published has no rail field: left out.
pub fn bts(body: &[u8]) -> anyhow::Result<Bag> {
    let rows: Vec<Value> = serde_json::from_slice(body).context("BTS: not a JSON list")?;
    let mut bag = Bag::new();
    for r in &rows {
        let Some(d) = r["obs_date"].as_str().and_then(period_start) else { continue };
        for (field, key) in [("rail_frt_carloads_d11", "carloads"), ("rail_frt_intermodal_d11", "intermodal")] {
            if let Some(v) = number(&r[field]) {
                bag.entry(key.into()).or_default().push((d.clone(), v));
            }
        }
    }
    sort(&mut bag);
    if bag.is_empty() {
        bail!("BTS sent no rail figures");
    }
    Ok(bag)
}

// ------------------------------------------------------------------------------------------------ Statistics Canada
/// The answer of WDS getDataFromCubePidCoordAndLatestNPeriods for table 23-10-0216-01: one series per coordinate, keyed
/// by the carloading component's member id (the coordinate's second number), in tonnes (scalar factor applied).
pub fn statcan(body: &[u8]) -> anyhow::Result<BTreeMap<u32, Pts>> {
    let list: Vec<Value> = serde_json::from_slice(body).context("Statistics Canada: not a JSON list")?;
    let mut out: BTreeMap<u32, Pts> = BTreeMap::new();
    for x in &list {
        if x["status"].as_str() != Some("SUCCESS") {
            continue;
        }
        let o = &x["object"];
        let Some(member) = o["coordinate"].as_str().and_then(|c| c.split('.').nth(1)).and_then(|m| m.parse::<u32>().ok()) else { continue };
        let pts = out.entry(member).or_default();
        for p in o["vectorDataPoint"].as_array().into_iter().flatten() {
            let (Some(d), Some(v)) = (p["refPer"].as_str().and_then(period_start), number(&p["value"])) else { continue };
            // scalar factor: 0 units, 3 thousands, 6 millions…
            let scale = 10f64.powi(p["scalarFactorCode"].as_i64().unwrap_or(0) as i32);
            pts.push((d, v * scale));
        }
    }
    for p in out.values_mut() {
        p.sort_by(|a, b| a.0.cmp(&b.0));
    }
    out.retain(|_, p| !p.is_empty());
    if out.is_empty() {
        bail!("Statistics Canada sent no data");
    }
    Ok(out)
}

// ------------------------------------------------------------------------------------------------ Eurostat (JSON-stat)
/// The key of a Eurostat series: "dimension=code" pairs sorted by dimension, joined with '|'.
pub fn es_key(pairs: &[(&str, &str)]) -> String {
    let mut v: Vec<String> = pairs.iter().map(|(d, c)| format!("{d}={c}")).collect();
    v.sort();
    v.join("|")
}

/// A Eurostat dissemination answer (JSON-stat 2.0): one series per combination of the dimensions other than freq and
/// time, keyed by "dimension=code" pairs in the dimensions' alphabetical order, joined with '|' (rail_go_quartal:
/// "geo=DE|unit=THS_T"; [`es_key`] builds one), so the key does not depend on the answer's order of dimensions.
/// Values as published (thousand tonnes, million tonne-km): the caller scales them.
pub fn eurostat(body: &[u8]) -> anyhow::Result<Bag> {
    let o: Value = serde_json::from_slice(body).context("Eurostat: not JSON")?;
    if let Some(e) = o.get("error").filter(|e| !e.is_null()) {
        let e = e.as_array().and_then(|a| a.first()).unwrap_or(e);
        bail!("Eurostat: {}", e["label"].as_str().unwrap_or("error"));
    }
    let ids: Vec<&str> = o["id"].as_array().ok_or_else(|| anyhow!("Eurostat: no dimensions"))?.iter().filter_map(|v| v.as_str()).collect();
    let sizes: Vec<usize> = o["size"].as_array().ok_or_else(|| anyhow!("Eurostat: no sizes"))?.iter().map(|v| v.as_u64().unwrap_or(0) as usize).collect();
    if ids.len() != sizes.len() || sizes.contains(&0) {
        bail!("Eurostat: empty answer");
    }
    // position → category code, per dimension
    let codes: Vec<Vec<String>> = ids
        .iter()
        .zip(&sizes)
        .map(|(id, n)| {
            let mut v = vec![String::new(); *n];
            if let Some(m) = o["dimension"][*id]["category"]["index"].as_object() {
                for (code, i) in m {
                    if let Some(slot) = i.as_u64().and_then(|i| v.get_mut(i as usize)) {
                        *slot = code.clone();
                    }
                }
            }
            v
        })
        .collect();
    let time = ids.iter().position(|d| *d == "time").ok_or_else(|| anyhow!("Eurostat: no time dimension"))?;
    let mut bag = Bag::new();
    let values = o["value"].as_object().ok_or_else(|| anyhow!("Eurostat: no values"))?;
    for (k, v) in values {
        let (Ok(mut flat), Some(x)) = (k.parse::<usize>(), number(v)) else { continue };
        let mut pos = vec![0usize; sizes.len()];
        for d in (0..sizes.len()).rev() {
            pos[d] = flat % sizes[d];
            flat /= sizes[d];
        }
        let Some(date) = period_start(&codes[time][pos[time]]) else { continue };
        let pairs: Vec<(&str, &str)> = (0..ids.len()).filter(|&d| d != time && ids[d] != "freq").map(|d| (ids[d], codes[d][pos[d]].as_str())).collect();
        bag.entry(es_key(&pairs)).or_default().push((date, x));
    }
    sort(&mut bag);
    if bag.is_empty() {
        bail!("Eurostat sent no values");
    }
    Ok(bag)
}

// ------------------------------------------------------------------------------------------------ OECD ITF (SDMX CSV)
/// An OECD SDMX CSV answer (format=csv) of the ITF freight flows: one series per "REF_AREA|FREQ", OBS_VALUE times
/// 10^UNIT_MULT (millions of tonne-km → tonne-km). Missing observations (empty OBS_VALUE) left out.
pub fn itf(body: &[u8]) -> anyhow::Result<Bag> {
    if !body.starts_with(b"DATAFLOW") {
        bail!("OECD: unexpected answer");
    }
    let mut head: Vec<String> = vec![];
    let col = |h: &[String], name: &str| h.iter().position(|x| x == name);
    let mut bag = Bag::new();
    let mut idx: Option<[usize; 5]> = None;
    crate::util::csv_each(body, b',', |r| {
        if head.is_empty() {
            head = r.to_vec();
            if let (Some(a), Some(f), Some(t), Some(v), Some(m)) =
                (col(&head, "REF_AREA"), col(&head, "FREQ"), col(&head, "TIME_PERIOD"), col(&head, "OBS_VALUE"), col(&head, "UNIT_MULT"))
            {
                idx = Some([a, f, t, v, m]);
            }
            return;
        }
        let Some([a, f, t, v, m]) = idx else { return };
        let (Some(area), Some(freq), Some(per), Some(val)) = (r.get(a), r.get(f), r.get(t), r.get(v)) else { return };
        let (Some(d), Ok(x)) = (period_start(per), val.trim().parse::<f64>()) else { return };
        let mult = r.get(m).and_then(|s| s.trim().parse::<i32>().ok()).unwrap_or(0);
        bag.entry(format!("{area}|{freq}")).or_default().push((d, x * 10f64.powi(mult)));
    });
    if idx.is_none() {
        bail!("OECD: no REF_AREA / TIME_PERIOD / OBS_VALUE columns");
    }
    sort(&mut bag);
    Ok(bag)
}

// ------------------------------------------------------------------------------------------------ STB EP 724
/// The newest consolidated EP 724 workbook linked from the STB's Rail Service Data page: its URL and the date in its
/// name ("…/EP724%20Consolidated%20Data%20through%202026-12-09.xlsx"). The name changes every week.
pub fn stb_link(html: &str) -> Option<(String, String)> {
    let re = regex::Regex::new(r#"href="(https://www\.stb\.gov/[^"]*EP724(?:%20|\s)Consolidated(?:%20|\s)Data(?:%20|\s)through(?:%20|\s)(\d{4}-\d{2}-\d{2})\.xlsx)""#).ok()?;
    re.captures_iter(html).map(|c| (c[1].to_string(), c[2].to_string())).max_by(|a, b| a.1.cmp(&b.1))
}

/// The Class I railroads' weekly reports of EP 724: who must report for a week's US total to be whole. CP and KCS
/// merged into CPKC in May 2025 (the sheet stops the two and starts CPKC the next week).
const ALWAYS: [&str; 5] = ["BNSF", "UP", "CSX", "NS", "CN"];
fn week_is_whole(who: &BTreeSet<String>) -> bool {
    ALWAYS.iter().all(|c| who.contains(*c)) && (who.contains("CPKC") || (who.contains("CP") && who.contains("KCS")))
}

/// The consolidated EP 724 workbook (one sheet: railroad, category no., sub-category, measure, variable, sub-variable,
/// then one column per week, the header holding the week's date as an Excel serial number): the US Class I railroads'
/// weekly carloads by the 22 commodity categories (20 carload groups, containers and trailers), summed over the
/// railroads. Only "Originated" counts: a car handed from one railroad to the next is also "Received" by the second,
/// so the totals would count it twice. A week in which a railroad did not report (a gap in the sheet) is left out
/// rather than shown too low. Keys: the category names as the sheet writes them.
pub fn ep724(xlsx: &[u8]) -> anyhow::Result<Bag> {
    use calamine::{DataRef, Reader, Xlsx};
    let mut wb: Xlsx<_> = calamine::open_workbook_from_rs(std::io::Cursor::new(xlsx)).map_err(|e| anyhow!("EP 724: not a workbook: {e}"))?;
    let name = wb.sheet_names().first().cloned().ok_or_else(|| anyhow!("EP 724: no sheet"))?;
    let mut cells = wb.worksheet_cells_reader(&name).map_err(|e| anyhow!("EP 724: {e}"))?;
    let text = |v: &DataRef| match v {
        DataRef::String(s) => s.trim().to_string(),
        DataRef::SharedString(s) => s.trim().to_string(),
        _ => String::new(),
    };
    let num = |v: &DataRef| match v {
        DataRef::Int(i) => Some(*i as f64),
        DataRef::Float(f) => Some(*f),
        DataRef::DateTime(d) => Some(d.as_f64()),
        DataRef::String(s) => s.trim().parse().ok(),
        DataRef::SharedString(s) => s.trim().parse().ok(),
        _ => None,
    };
    let epoch = NaiveDate::from_ymd_opt(1899, 12, 30).expect("date");
    // column → week; per (week, category) the sum; per week the railroads that reported a carload
    let mut weeks: BTreeMap<u32, NaiveDate> = BTreeMap::new();
    let mut sums: BTreeMap<(NaiveDate, String), f64> = BTreeMap::new();
    let mut who: BTreeMap<NaiveDate, BTreeSet<String>> = BTreeMap::new();
    // the row being read: its first six cells, then its weeks' numbers (a row is read cell by cell, left to right)
    let mut row = u32::MAX;
    let mut lead: Vec<String> = vec![String::new(); 6];
    let mut values: Vec<(u32, f64)> = vec![];
    let mut flush = |row: u32, lead: &[String], values: &mut Vec<(u32, f64)>, weeks: &BTreeMap<u32, NaiveDate>| {
        let take = row > 0 && lead[3].starts_with("Weekly Carloads By") && lead[3].contains("Commodity") && lead[5].eq_ignore_ascii_case("Originated");
        if take && !lead[4].is_empty() {
            for (c, v) in values.iter() {
                let Some(w) = weeks.get(c) else { continue };
                *sums.entry((*w, lead[4].clone())).or_default() += v;
                if *v > 0.0 {
                    who.entry(*w).or_default().insert(lead[0].clone());
                }
            }
        }
        values.clear();
    };
    while let Some(c) = cells.next_cell().map_err(|e| anyhow!("EP 724: {e}"))? {
        let (r, col) = c.get_position();
        if r != row {
            if row != u32::MAX {
                flush(row, &lead, &mut values, &weeks);
            }
            row = r;
            lead.iter_mut().for_each(String::clear);
        }
        let v = c.get_value();
        if col < 6 {
            lead[col as usize] = text(v);
        } else if r == 0 {
            // the header: Excel serial dates (days since 1899-12-30)
            if let Some(n) = num(v).filter(|n| (30000.0..80000.0).contains(n)) {
                weeks.insert(col, epoch + Duration::days(n as i64));
            }
        } else if let Some(n) = num(v) {
            values.push((col, n));
        }
    }
    if row != u32::MAX {
        flush(row, &lead, &mut values, &weeks);
    }
    if weeks.is_empty() {
        bail!("EP 724: no weeks in the header");
    }
    let mut bag = Bag::new();
    for ((w, cat), v) in sums {
        if who.get(&w).is_some_and(week_is_whole) {
            bag.entry(cat).or_default().push((day(w), v));
        }
    }
    sort(&mut bag);
    if bag.is_empty() {
        bail!("EP 724: no week with every Class I railroad's carloads");
    }
    Ok(bag)
}
