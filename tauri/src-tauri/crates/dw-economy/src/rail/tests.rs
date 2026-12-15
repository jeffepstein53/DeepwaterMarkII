//! Rail freight: each source's recorded answer (tests/fixtures/rail, trimmed real answers of 2026-12-15) read, the
//! goods windows, and a whole refresh on the fake network.
use super::*;
use crate::rail::goods::Goods;

macro_rules! fixture {
    ($f:literal) => {
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/rail/", $f)).as_slice()
    };
}

fn approx(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * b.abs().max(1.0)
}

#[test]
fn periods_become_their_first_day() {
    use parse::period_start as p;
    assert_eq!(p("2026-10-01T00:00:00.000").as_deref(), Some("2026-10-01"));
    assert_eq!(p("2026-07").as_deref(), Some("2026-07-01"));
    assert_eq!(p("2026-Q3").as_deref(), Some("2026-07-01"));
    assert_eq!(p("2026 Q4").as_deref(), Some("2026-10-01"));
    assert_eq!(p("2023").as_deref(), Some("2023-01-01"));
    assert_eq!(p("2026-12-09").as_deref(), Some("2026-12-09"));
    assert_eq!(p("2026-Q5"), None);
    assert_eq!(p("n/a"), None);
}

#[test]
fn reads_the_bts_monthly_carloads() {
    let b = parse::bts(fixture!("bts.json")).unwrap();
    let c = &b["carloads"];
    let i = &b["intermodal"];
    assert_eq!(c.first().unwrap(), &("2024-09-01".to_string(), 969004.0));
    assert_eq!(c.last().unwrap().0, "2026-10-01");
    assert_eq!(c.len(), i.len());
    assert!(parse::bts(b"[]").is_err());
    assert!(parse::bts(b"<html>").is_err());
}

#[test]
fn reads_statistics_canada_by_component() {
    let s = parse::statcan(fixture!("statcan.json")).unwrap();
    assert_eq!(s.keys().copied().collect::<Vec<_>>(), vec![2, 3, 28, 37, 73]);
    assert_eq!(s[&2].last().unwrap().0, "2026-09-01");
    assert_eq!(s[&2].len(), 14);
    assert!(s[&2].iter().all(|p| p.1 > 1e7), "tonnes, not thousands");
}

#[test]
fn reads_eurostat_whatever_the_order_of_dimensions() {
    let q = parse::eurostat(fixture!("eurostat_q.json")).unwrap();
    let de_t = &q[&es_key(&[("unit", "THS_T"), ("geo", "DE")])];
    assert_eq!(de_t.first().unwrap().0, "2024-07-01");
    assert!(q.contains_key("geo=DE|unit=MIO_TKM"));
    assert_eq!(q["geo=ES|unit=THS_T"].last().unwrap().0, "2026-07-01", "Spain has 2026-Q3");
    let g = parse::eurostat(fixture!("eurostat_goods.json")).unwrap();
    let total = &g["geo=DE|nst07=TOTAL|unit=THS_T"];
    let groups: f64 = goods::NST.iter().filter_map(|n| g.get(&es_key(&[("geo", "DE"), ("nst07", n.0), ("unit", "THS_T")]))).filter_map(|p| p.last()).map(|p| p.1).sum();
    // the groups add up to the total (thousand tonnes, rounded)
    assert!((groups - total.last().unwrap().1).abs() <= 3.0, "{groups} vs {:?}", total.last());
    assert!(parse::eurostat(br#"{"error":[{"status":400,"label":"bad geo"}]}"#).unwrap_err().to_string().contains("bad geo"));
}

#[test]
fn reads_the_itf_csv_in_tonne_km() {
    let s = parse::itf(fixture!("itf_st.csv")).unwrap();
    assert!(s.contains_key("CAN|M") && s.contains_key("JPN|M") && s.contains_key("USA|Q"));
    // millions of tonne-km × 10^6
    assert!(s["CAN|M"].iter().all(|p| p.1 > 1e9));
    assert!(s["CAN|M"].windows(2).all(|w| w[0].0 < w[1].0), "oldest first");
    let t = parse::itf(fixture!("itf_trends.csv")).unwrap();
    assert_eq!(t["CHN|A"].last().unwrap(), &("2023-01-01".to_string(), 3646039.0 * 1e6));
    assert!(t.contains_key("GBR|A"));
    assert!(parse::itf(b"<!DOCTYPE html>").is_err());
}

#[test]
fn finds_the_newest_ep724_workbook() {
    let (url, date) = parse::stb_link(&String::from_utf8_lossy(fixture!("stb.html"))).unwrap();
    assert_eq!(date, "2026-12-09");
    assert!(url.ends_with("EP724%20Consolidated%20Data%20through%202026-12-09.xlsx"));
    assert!(url.starts_with("https://www.stb.gov/"));
    assert_eq!(parse::stb_link("<a href=\"https://www.stb.gov/x/BNSF%20Data%202026-12-09.xlsx\">"), None);
}

#[test]
fn sums_the_class_i_railroads_originated_carloads() {
    let b = parse::ep724(fixture!("ep724.xlsx")).unwrap();
    assert_eq!(b.len(), 22, "{:?}", b.keys().collect::<Vec<_>>());
    let week = |d: &str| b.values().filter_map(|p| p.iter().find(|q| q.0 == d)).map(|q| q.1).sum::<f64>();
    // the 2026-12-09 week: the sum of the seven railroads' originated carloads (Received rows not counted)
    assert!(approx(week("2026-12-09"), 589350.0), "{}", week("2026-12-09"));
    assert!(approx(b["Coal"].last().unwrap().1, 60951.0));
    // CP and KCS report until 2025-05-07, CPKC from 2025-05-14: both weeks are whole, neither counted twice
    assert!(approx(week("2025-05-07"), 537833.0));
    assert!(approx(week("2025-05-14"), 537436.0));
    // the train speeds of the sheet's first rows are not carloads
    assert!(!b.contains_key("Intermodal"));
}

#[test]
fn us_goods_compare_13_weeks_with_the_same_weeks_a_year_earlier() {
    let g: Goods = goods::us(&parse::ep724(fixture!("ep724.xlsx")).unwrap()).unwrap();
    assert_eq!((g.periods, g.from.as_str(), g.to.as_str()), (13, "2026-09-16", "2026-12-09"));
    assert_eq!((g.prev_from.as_deref(), g.prev_to.as_deref()), (Some("2025-09-17"), Some("2025-12-10")));
    assert!(approx(g.total, 7345509.0), "{}", g.total);
    assert!(approx(g.prev_total.unwrap(), 6988105.0));
    let coal = g.families.iter().find(|f| f.id == "coal").unwrap();
    assert!(coal.members.contains(&"Coke".to_string()));
    assert!(approx(g.families.iter().map(|f| f.share).sum::<f64>(), 1.0));
    assert_eq!(g.families[0].id, "intermodal", "largest first");
    let im = &g.families[0];
    assert!(approx(im.value, 3935646.0) && approx(im.prev.unwrap(), 3656963.0));
    assert!(approx(im.change.unwrap(), 3935646.0 / 3656963.0 - 1.0));
    // 4-week sparklines, oldest first
    assert!(!im.spark.is_empty() && im.spark.windows(2).all(|w| w[0].0 < w[1].0));
}

fn pts(v: &[(&str, f64)]) -> Pts {
    v.iter().map(|(d, x)| (d.to_string(), *x)).collect()
}

#[test]
fn canada_compares_3_months_with_a_year_earlier() {
    let mut s: BTreeMap<u32, Pts> = BTreeMap::new();
    let months = ["2025-07-01", "2025-08-01", "2025-09-01", "2026-07-01", "2026-08-01", "2026-09-01"];
    s.insert(2, months.iter().map(|m| (m.to_string(), 300.0)).collect());
    s.insert(3, months.iter().map(|m| (m.to_string(), if m.starts_with("2026") { 120.0 } else { 100.0 })).collect()); // wheat
    s.insert(28, months.iter().map(|m| (m.to_string(), 200.0)).collect()); // coal
    s.insert(73, months.iter().map(|m| (m.to_string(), 50.0)).collect()); // intermodal
    let g = goods::ca(&s).unwrap();
    assert_eq!((g.from.as_str(), g.to.as_str(), g.prev_from.as_deref(), g.prev_to.as_deref()), ("2026-07-01", "2026-09-01", Some("2025-07-01"), Some("2025-09-01")));
    let agri = g.families.iter().find(|f| f.id == "agri").unwrap();
    assert!(approx(agri.value, 360.0) && approx(agri.change.unwrap(), 0.2));
    assert!(approx(g.total, 360.0 + 600.0 + 150.0));
    assert_eq!(g.families[0].id, "coal");
    // the non-intermodal total is not a family of its own
    assert!(g.families.iter().all(|f| !f.members.iter().any(|m| m.contains("non-intermodal"))));
}

#[test]
fn an_eu_country_compares_its_last_year_with_the_one_before() {
    let mut s: BTreeMap<String, Pts> = BTreeMap::new();
    s.insert("GT02".into(), pts(&[("2024-01-01", 100.0), ("2025-01-01", 80.0)]));
    s.insert("GT19".into(), pts(&[("2024-01-01", 50.0), ("2025-01-01", 60.0)]));
    s.insert("TOTAL".into(), pts(&[("2024-01-01", 150.0), ("2025-01-01", 140.0)]));
    let g = goods::eu(&s).unwrap();
    assert_eq!((g.to.as_str(), g.prev_to.as_deref(), g.unit.as_str()), ("2025-01-01", Some("2024-01-01"), "t"));
    assert!(approx(g.total, 140_000.0), "thousand tonnes → tonnes, TOTAL not counted again");
    let coal = g.families.iter().find(|f| f.id == "coal").unwrap();
    assert!(approx(coal.change.unwrap(), -0.2));
    assert_eq!(g.families.iter().find(|f| f.id == "intermodal").unwrap().spark.len(), 2);
}

#[test]
fn a_line_knows_its_change_on_a_year_earlier() {
    let l = line("x", pts(&[("2025-09-01", 100.0), ("2026-08-01", 90.0), ("2026-09-01", 110.0)]));
    assert_eq!((l.last.as_deref(), l.value), (Some("2026-09-01"), Some(110.0)));
    assert!(approx(l.yoy.unwrap(), 0.1));
    let q = line("q", pts(&[("2025-04-01", 10.0), ("2026-04-01", 12.0)]));
    assert!(approx(q.yoy.unwrap(), 0.2), "a quarter against the same quarter");
    assert_eq!(line("a", pts(&[("2026-01-01", 5.0)])).yoy, None);
}

#[tokio::test]
async fn refreshes_every_source_then_answers_from_the_store() {
    use dw_core::net::testing::{self, FakeReply};
    let _g = testing::install(|r| {
        let u = r.url.as_str();
        let body: &[u8] = if u.contains("data.bts.gov") {
            fixture!("bts.json")
        } else if u.contains("statcan") {
            fixture!("statcan.json")
        } else if u.contains("rail_go_quartal") {
            fixture!("eurostat_q.json")
        } else if u.contains("rail_go_grpgood") {
            fixture!("eurostat_goods.json")
        } else if u.contains("DF_STFREIGHT") {
            fixture!("itf_st.csv")
        } else if u.contains("DF_TRENDSFREIGHT") {
            fixture!("itf_trends.csv")
        } else if u.contains("rail-service-data") {
            fixture!("stb.html")
        } else if u.ends_with(".xlsx") {
            fixture!("ep724.xlsx")
        } else {
            return FakeReply::text("not found", 404);
        };
        FakeReply::text(body.to_vec(), 200)
    });
    *mem().lock() = Some(Arc::new(Store { version: VERSION, ..Default::default() }));
    let v = freight(FreightArgs { wait: false }).await.unwrap();
    let codes: Vec<&str> = v.countries.iter().map(|c| c.code.as_str()).collect();
    assert_eq!(codes, vec!["US", "CN", "DE", "ES", "GB", "CA", "JP"], "the countries the fixtures hold, in the widget's order");
    let us = &v.countries[0];
    assert_eq!(us.measures[0].lines.len(), 2);
    assert_eq!(us.measures[0].lines[0].last.as_deref(), Some("2026-10-01"));
    assert_eq!(us.measures[1].freq, "Q");
    assert_eq!(us.goods.as_ref().unwrap().to, "2026-12-09");
    let de = v.countries.iter().find(|c| c.code == "DE").unwrap();
    assert_eq!(de.measures.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), vec!["t", "tkm"]);
    assert!(de.goods.is_some());
    let ca = v.countries.iter().find(|c| c.code == "CA").unwrap();
    assert!(ca.goods.as_ref().unwrap().families.iter().any(|f| f.id == "chem"), "potash");
    assert!(v.countries.iter().find(|c| c.code == "JP").unwrap().goods.is_none());
    assert!(v.sources.iter().all(|s| s.error.is_empty() && s.ok_at.is_some()), "{:?}", v.sources);
    let calls = testing::calls();
    // StatCan's one POST asks the two totals and the components, tonnes, Canada
    let sc = calls.iter().find(|c| c.url.contains("statcan")).unwrap();
    assert_eq!(sc.method, "POST");
    let asked: serde_json::Value = serde_json::from_slice(&sc.body).unwrap();
    assert_eq!(asked.as_array().unwrap().len(), goods::CA_COMPONENTS.len() + 1);
    assert_eq!(asked[0]["coordinate"], "1.2.2.0.0.0.0.0.0.0");
    assert!(calls.iter().any(|c| c.url.ends_with("2026-12-09.xlsx")));

    // the next call within the day: from the store, nothing asked
    testing::clear_calls();
    let again = freight(FreightArgs { wait: false }).await.unwrap();
    assert!(!again.refreshing);
    assert_eq!(again.countries.len(), v.countries.len());
    assert!(testing::calls().is_empty());

    // a day later the same workbook is linked: the page is read, the workbook is not downloaded again
    {
        let mut st = (**mem().lock().as_ref().unwrap()).clone();
        for p in st.parts.values_mut() {
            p.checked_ms -= DAY_MS;
        }
        *mem().lock() = Some(Arc::new(st));
    }
    let _ = freight(FreightArgs { wait: true }).await.unwrap();
    let calls = testing::calls();
    assert!(calls.iter().any(|c| c.url.contains("rail-service-data")));
    assert!(!calls.iter().any(|c| c.url.ends_with(".xlsx")));

    // a source that fails keeps its data and says why
    testing::set_handler(|_| FakeReply::text("down", 503));
    {
        let mut st = (**mem().lock().as_ref().unwrap()).clone();
        st.parts.get_mut("bts").unwrap().checked_ms -= DAY_MS;
        *mem().lock() = Some(Arc::new(st));
    }
    let after = freight(FreightArgs { wait: true }).await.unwrap();
    assert_eq!(after.countries[0].measures[0].lines[0].points.len(), us.measures[0].lines[0].points.len());
    assert!(!after.sources.iter().find(|s| s.id == "bts").unwrap().error.is_empty());
    *mem().lock() = None;
}
