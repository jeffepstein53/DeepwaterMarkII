//! A company's reported figures over the years, from SEC EDGAR's XBRL "company facts" (every value of every 10-K and
//! 10-Q since 2009, as filed).
//!
//!   ticker → CIK   EDGAR's own company search (efts.sec.gov), the ticker matched exactly; kept 30 days
//!   facts          data.sec.gov/api/xbrl/companyfacts/CIK##########.json, kept a day
//!   periods        SEC's "frames": each value is placed on the calendar year (CY2025) or quarter (CY2025Q3) it mostly
//!                  covers, one value per frame (the latest filed). A fiscal year's fourth quarter is seldom filed on
//!                  its own: it is the year less its three quarters. Balance-sheet values are the ones at each
//!                  period's end.
//!   metrics        revenue, gross profit, operating income, net income, EPS (basic, diluted), D&A, R&D, operating
//!                  cash flow, capex, assets, liabilities, equity, cash, debt, diluted shares, dividends a share. A
//!                  metric reported under several tags over the years (Revenues, then RevenueFromContract…) takes, for
//!                  each period, the first tag that has it.
//!
//! Method `equities.fundamentals {symbol}` → `Fundamentals { symbol, cik, name, annual, quarterly }`; each a table of
//! periods (label, end date) and per metric a value per period (null when not filed).
use crate::nasdaq::ticker;
use anyhow::{anyhow, bail};
use chrono::{Datelike, NaiveDate};
use dw_core::{net, sources, Registry};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

pub const SOURCE_ID: &str = "sec-edgar";
const SEARCH_HOST: &str = "efts.sec.gov";
const DATA_HOST: &str = "data.sec.gov";

pub fn register(r: &mut Registry) {
    r.source(sources::Source {
        id: SOURCE_ID.into(),
        publisher: "U.S. Securities and Exchange Commission (EDGAR XBRL API)".into(),
        hosts: vec![DATA_HOST.into(), SEARCH_HOST.into()],
        access: sources::Access::Keyless,
        pace_ms: 250,
        data: "Companies' reported figures by year and quarter (XBRL company facts); the ticker → CIK lookup of EDGAR's company search".into(),
        terms: "Public domain (US government data). SEC fair-access policy: ≤ 10 requests/s and a descriptive User-Agent; answers cached a day".into(),
        pages: vec!["widgets/equities".into()],
        ..Default::default()
    });
    r.method("equities.fundamentals", |a: crate::nasdaq::SymArgs| async move { fundamentals(&a.symbol).await });
}

/// Flow metrics that are an average over the period, not a sum: a year is not the sum of its quarters.
const AVERAGES: &[&str] = &["shares"];
/// (key, kind, tags in order of preference). kind: 'f' a flow over the period, 'i' an instant at its end.
pub const METRICS: &[(&str, char, &[&str])] = &[
    ("revenue", 'f', &["Revenues", "RevenueFromContractWithCustomerExcludingAssessedTax", "SalesRevenueNet", "RevenueFromContractWithCustomerIncludingAssessedTax", "SalesRevenueGoodsNet"]),
    ("grossProfit", 'f', &["GrossProfit"]),
    ("operatingIncome", 'f', &["OperatingIncomeLoss"]),
    ("netIncome", 'f', &["NetIncomeLoss", "ProfitLoss", "NetIncomeLossAvailableToCommonStockholdersBasic"]),
    ("eps", 'f', &["EarningsPerShareBasic"]),
    ("epsDiluted", 'f', &["EarningsPerShareDiluted"]),
    ("dna", 'f', &["DepreciationDepletionAndAmortization", "DepreciationAndAmortization", "DepreciationAmortizationAndAccretionNet", "Depreciation"]),
    ("rnd", 'f', &["ResearchAndDevelopmentExpense"]),
    ("operatingCashFlow", 'f', &["NetCashProvidedByUsedInOperatingActivities"]),
    ("capex", 'f', &["PaymentsToAcquirePropertyPlantAndEquipment", "PaymentsToAcquireProductiveAssets"]),
    ("dividendsPerShare", 'f', &["CommonStockDividendsPerShareDeclared", "CommonStockDividendsPerShareCashPaid"]),
    ("shares", 'f', &["WeightedAverageNumberOfDilutedSharesOutstanding"]),
    ("assets", 'i', &["Assets"]),
    ("liabilities", 'i', &["Liabilities"]),
    ("equity", 'i', &["StockholdersEquity", "StockholdersEquityIncludingPortionAttributableToNoncontrollingInterest"]),
    ("cash", 'i', &["CashAndCashEquivalentsAtCarryingValue", "CashCashEquivalentsRestrictedCashAndRestrictedCashEquivalents"]),
    ("debt", 'i', &["LongTermDebt", "LongTermDebtNoncurrent", "LongTermDebtAndCapitalLeaseObligations"]),
];
const LIABILITIES_AND_EQUITY: &str = "LiabilitiesAndStockholdersEquity";

#[derive(Clone, Debug)]
pub struct Fact {
    pub start: Option<NaiveDate>,
    pub end: NaiveDate,
    pub val: f64,
    pub frame: String,
}

/// A tag's facts (its first unit: USD, USD/shares or shares).
pub fn facts_of(gaap: &Value, tag: &str) -> Vec<Fact> {
    let Some(units) = gaap[tag]["units"].as_object() else { return vec![] };
    let Some((_, rows)) = units.iter().next() else { return vec![] };
    let date = |v: &Value| v.as_str().and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok());
    rows.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|r| {
                    Some(Fact { start: date(&r["start"]), end: date(&r["end"])?, val: r["val"].as_f64()?, frame: r["frame"].as_str().unwrap_or("").to_string() })
                })
                .collect()
        })
        .unwrap_or_default()
}

#[derive(Serialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Period {
    /// "2025" or "2025 Q3" (calendar, as SEC frames it)
    pub label: String,
    /// the period's last day
    pub end: String,
}
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Table {
    pub periods: Vec<Period>,
    pub metrics: BTreeMap<String, Vec<Option<f64>>>,
}
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Fundamentals {
    pub symbol: String,
    pub cik: String,
    pub name: String,
    pub annual: Table,
    pub quarterly: Table,
}

fn days(f: &Fact) -> i64 {
    f.start.map(|s| (f.end - s).num_days()).unwrap_or(0)
}

/// Frame → (period end, value) of a flow tag, fourth quarters derived from the year when not filed.
/// Frame → (period end, value).
pub type Frames = BTreeMap<String, (NaiveDate, f64)>;
/// A flow metric's values by frame: (years, quarters).
type FlowValues = (BTreeMap<String, f64>, BTreeMap<String, f64>);

/// `additive`: the year is the sum of its quarters (revenue, income, EPS within rounding), so a quarter not filed is
/// derived from the year; an average over the period (diluted shares) is not, and a missing quarter stays missing.
pub fn flow_frames(facts: &[Fact], additive: bool) -> (Frames, Frames) {
    let mut years = BTreeMap::new();
    let mut quarters = BTreeMap::new();
    for f in facts {
        let fr = &f.frame;
        if fr.len() == 6 && fr.starts_with("CY") && (330..=400).contains(&days(f)) {
            years.insert(fr.clone(), (f.end, f.val));
        } else if fr.len() == 8 && fr.starts_with("CY") && &fr[6..7] == "Q" && (75..=105).contains(&days(f)) {
            quarters.insert(fr.clone(), (f.end, f.val));
        }
    }
    // the missing quarter of a year: the year's value less its three filed quarters
    for f in facts.iter().filter(|f| additive && f.frame.len() == 6 && (330..=400).contains(&days(f))) {
        let Some(start) = f.start else { continue };
        let inside: Vec<(String, NaiveDate)> = facts
            .iter()
            .filter(|q| q.frame.len() == 8 && (75..=105).contains(&days(q)) && q.start.is_some_and(|s| s >= start) && q.end <= f.end)
            .map(|q| (q.frame.clone(), q.end))
            .collect::<std::collections::BTreeMap<_, _>>()
            .into_iter()
            .collect();
        if inside.len() != 3 {
            continue;
        }
        let sum: f64 = inside.iter().filter_map(|(fr, _)| quarters.get(fr).map(|x| x.1)).sum();
        // the missing quarter is the one ending with the year (the usual case) or the first one
        let last_end = inside.iter().map(|x| x.1).max().unwrap();
        let (q_end, q_mid) = if last_end < f.end {
            (f.end, last_end + chrono::Duration::days(((f.end - last_end).num_days() / 2).max(1)))
        } else {
            let first_end = inside.iter().map(|x| x.1).min().unwrap();
            (first_end - chrono::Duration::days(91), start + chrono::Duration::days(45))
        };
        let frame = format!("CY{}Q{}", q_mid.year(), (q_mid.month() - 1) / 3 + 1);
        quarters.entry(frame).or_insert((q_end, f.val - sum));
    }
    (years, quarters)
}

/// Instant tag: value at each date.
pub fn instants(facts: &[Fact]) -> BTreeMap<NaiveDate, f64> {
    facts.iter().filter(|f| f.start.is_none()).map(|f| (f.end, f.val)).collect()
}

fn label(frame: &str) -> String {
    // CY2025 → 2025, CY2025Q3 → 2025 Q3
    let y = frame.get(2..6).unwrap_or("");
    match frame.get(6..8) {
        Some(q) if q.starts_with('Q') => format!("{y} {q}"),
        _ => y.to_string(),
    }
}

pub fn build(gaap: &Value) -> (Table, Table) {
    // the periods: every frame of any flow metric
    let mut year_ends: BTreeMap<String, NaiveDate> = BTreeMap::new();
    let mut quarter_ends: BTreeMap<String, NaiveDate> = BTreeMap::new();
    let mut flows: BTreeMap<&str, FlowValues> = BTreeMap::new();
    let mut inst: BTreeMap<&str, BTreeMap<NaiveDate, f64>> = BTreeMap::new();
    for (key, kind, tags) in METRICS {
        if *kind == 'f' {
            let (mut ys, mut qs) = (BTreeMap::new(), BTreeMap::new());
            for tag in *tags {
                let (y, q) = flow_frames(&facts_of(gaap, tag), !AVERAGES.contains(key));
                for (fr, (end, v)) in y {
                    year_ends.entry(fr.clone()).or_insert(end);
                    ys.entry(fr).or_insert(v);
                }
                for (fr, (end, v)) in q {
                    quarter_ends.entry(fr.clone()).or_insert(end);
                    qs.entry(fr).or_insert(v);
                }
            }
            flows.insert(key, (ys, qs));
        } else {
            let mut m = BTreeMap::new();
            for tag in *tags {
                for (d, v) in instants(&facts_of(gaap, tag)) {
                    m.entry(d).or_insert(v);
                }
            }
            inst.insert(key, m);
        }
    }
    // liabilities when only "liabilities and equity" is filed
    let le = instants(&facts_of(gaap, LIABILITIES_AND_EQUITY));
    if let (Some(eq), Some(li)) = (inst.get("equity").cloned(), inst.get_mut("liabilities")) {
        for (d, total) in le {
            if let Some(e) = eq.get(&d) {
                li.entry(d).or_insert(total - e);
            }
        }
    }
    let table = |ends: &BTreeMap<String, NaiveDate>, annual: bool| -> Table {
        let mut t = Table::default();
        let frames: Vec<&String> = ends.keys().collect();
        for fr in &frames {
            t.periods.push(Period { label: label(fr), end: ends[*fr].format("%Y-%m-%d").to_string() });
        }
        for (key, kind, _) in METRICS {
            let col: Vec<Option<f64>> = frames
                .iter()
                .map(|fr| {
                    if *kind == 'f' {
                        let (ys, qs) = &flows[key];
                        if annual { ys.get(*fr).copied() } else { qs.get(*fr).copied() }
                    } else {
                        // the balance at the period's end, or within 10 days of it
                        let end = ends[*fr];
                        let m = &inst[key];
                        m.get(&end).copied().or_else(|| m.range(end - chrono::Duration::days(10)..=end + chrono::Duration::days(10)).next().map(|x| *x.1))
                    }
                })
                .collect();
            t.metrics.insert(key.to_string(), col);
        }
        t
    };
    (table(&year_ends, true), table(&quarter_ends, false))
}

/// The CIK of a ticker, from EDGAR's company search (the hit whose tickers hold it exactly).
pub async fn cik_of(t: &str) -> anyhow::Result<(String, String)> {
    let url = format!("https://{SEARCH_HOST}/LATEST/search-index?keysTyped={}", url::form_urlencoded::byte_serialize(t.as_bytes()).collect::<String>());
    let rep = net::fetch(crate::funds::sec_request(url).ttl(30 * 86400)).await;
    if !rep.ok() {
        bail!("SEC EDGAR search: {}", rep.describe());
    }
    let v: Value = rep.json()?;
    let hits = v["hits"]["hits"].as_array().cloned().unwrap_or_default();
    for h in &hits {
        let tickers = h["_source"]["tickers"].as_str().unwrap_or("");
        if tickers.split([',', ' ']).any(|x| x.trim().eq_ignore_ascii_case(t)) {
            let cik = h["_id"].as_str().map(|s| s.to_string()).or_else(|| h["_id"].as_u64().map(|n| n.to_string())).unwrap_or_default();
            let name = h["_source"]["entity"].as_str().unwrap_or("").to_string();
            return Ok((format!("{:0>10}", cik), name));
        }
    }
    Err(anyhow!("SEC EDGAR has no company with the ticker {t}"))
}

pub async fn fundamentals(symbol: &str) -> anyhow::Result<Fundamentals> {
    if sources::is_disabled(SOURCE_ID) {
        bail!("SEC EDGAR is switched off in Sources");
    }
    let t = ticker(symbol)?;
    let (cik, name) = cik_of(&t).await?;
    let rep = net::fetch(crate::funds::sec_request(format!("https://{DATA_HOST}/api/xbrl/companyfacts/CIK{cik}.json")).ttl(86400).timeout_ms(60_000)).await;
    if !rep.ok() {
        bail!("SEC EDGAR company facts: {}", rep.describe());
    }
    let v: Value = rep.json()?;
    let (annual, quarterly) = build(&v["facts"]["us-gaap"]);
    if annual.periods.is_empty() && quarterly.periods.is_empty() {
        bail!("SEC EDGAR has no US GAAP figures for {t} (a foreign filer reporting under IFRS?)");
    }
    let name = v["entityName"].as_str().map(|s| s.to_string()).unwrap_or(name);
    Ok(Fundamentals { symbol: t, cik, name, annual, quarterly })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row(start: &str, end: &str, val: f64, frame: &str) -> Value {
        let mut r = json!({"end": end, "val": val});
        if !start.is_empty() {
            r["start"] = json!(start);
        }
        if !frame.is_empty() {
            r["frame"] = json!(frame);
        }
        r
    }

    #[test]
    fn derives_the_fourth_quarter_and_merges_tags() {
        let gaap = json!({
            "Revenues": {"units": {"USD": [row("2017-10-01", "2018-09-29", 100.0, "CY2018")]}},
            "RevenueFromContractWithCustomerExcludingAssessedTax": {"units": {"USD": [
                row("2018-09-30", "2019-09-28", 200.0, "CY2019"),
                row("2018-09-30", "2018-12-29", 60.0, "CY2018Q4"),
                row("2018-12-30", "2019-03-30", 45.0, "CY2019Q1"),
                row("2019-03-31", "2019-06-29", 40.0, "CY2019Q2"),
                // a nine-month value: not a quarter
                row("2018-09-30", "2019-06-29", 145.0, "")
            ]}},
            "Assets": {"units": {"USD": [row("", "2019-09-28", 900.0, "CY2019Q3I"), row("", "2018-09-29", 800.0, "CY2018Q3I")]}},
            "LiabilitiesAndStockholdersEquity": {"units": {"USD": [row("", "2019-09-28", 900.0, "")]}},
            "StockholdersEquity": {"units": {"USD": [row("", "2019-09-28", 300.0, "")]}}
        });
        let (a, q) = build(&gaap);
        assert_eq!(a.periods.iter().map(|p| p.label.as_str()).collect::<Vec<_>>(), vec!["2018", "2019"]);
        assert_eq!(a.metrics["revenue"], vec![Some(100.0), Some(200.0)]);
        assert_eq!(a.metrics["assets"], vec![Some(800.0), Some(900.0)]);
        assert_eq!(a.metrics["liabilities"], vec![None, Some(600.0)]);
        let labels: Vec<&str> = q.periods.iter().map(|p| p.label.as_str()).collect();
        assert_eq!(labels, vec!["2018 Q4", "2019 Q1", "2019 Q2", "2019 Q3"]);
        // the fourth fiscal quarter: 200 − (60 + 45 + 40)
        assert_eq!(q.metrics["revenue"][3], Some(55.0));
        assert_eq!(q.periods[3].end, "2019-09-28");
    }

    #[test]
    fn an_average_is_not_derived_for_the_missing_quarter() {
        // diluted shares: ~15.4 every quarter, the year's average 15.4; "year less three quarters" would give −30.8
        let shares = json!([
            row("2018-09-30", "2019-09-28", 15.4, "CY2019"),
            row("2018-09-30", "2018-12-29", 15.5, "CY2018Q4"),
            row("2018-12-30", "2019-03-30", 15.4, "CY2019Q1"),
            row("2019-03-31", "2019-06-29", 15.3, "CY2019Q2")
        ]);
        let gaap = json!({
            "Revenues": {"units": {"USD": [
                row("2018-09-30", "2019-09-28", 200.0, "CY2019"),
                row("2018-09-30", "2018-12-29", 60.0, "CY2018Q4"),
                row("2018-12-30", "2019-03-30", 45.0, "CY2019Q1"),
                row("2019-03-31", "2019-06-29", 40.0, "CY2019Q2")
            ]}},
            "WeightedAverageNumberOfDilutedSharesOutstanding": {"units": {"shares": shares}}
        });
        let (_, q) = build(&gaap);
        assert_eq!(q.metrics["revenue"][3], Some(55.0));
        assert_eq!(q.metrics["shares"], vec![Some(15.5), Some(15.4), Some(15.3), None]);
    }

    #[test]
    fn labels() {
        assert_eq!(label("CY2025"), "2025");
        assert_eq!(label("CY2025Q3"), "2025 Q3");
    }
}
