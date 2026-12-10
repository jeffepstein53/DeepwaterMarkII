//! Sovereign yield curves from official publishers, latest day (the Qt app's macro::YieldCurves): us — US Treasury par
//! yield curve; ez — ECB AAA spot curve; jp — Ministry of Finance JGB yields; ca — Bank of Canada T-bills + benchmark
//! bonds; gb — Bank of England gilt par yields (5/10/20Y). Other economies: OECD monthly 3-month and 10-year rates (two
//! points, labelled as such).
use crate::store::{self, Ind};
use crate::util::{col, csv};
use chrono::{Datelike, Duration, Local, NaiveDate};
use dw_core::i18n::tr;
use dw_core::{net, Access, Registry, Source};
use serde::Serialize;
use serde_json::Value as J;

pub fn register_sources(r: &mut Registry) {
    r.source(Source { id: "ustreasury".into(), publisher: "U.S. Department of the Treasury (daily interest rate data)".into(), hosts: vec!["home.treasury.gov".into()],
        access: Access::Keyless, pace_ms: 2000, data: "Daily Treasury par yield curve rates".into(), terms: "US government work, public domain".into(),
        pages: vec!["economy/macro".into()], ..Default::default() });
    r.source(Source { id: "mof-japan".into(), publisher: "Ministry of Finance Japan (JGB interest rates)".into(), hosts: vec!["www.mof.go.jp".into()], access: Access::Keyless,
        pace_ms: 3000, data: "Japanese government bond yields by maturity (daily, CSV)".into(),
        terms: "Public statistics, reuse with source (Government of Japan standard terms, CC BY 4.0 compatible)".into(), pages: vec!["economy/macro".into()], ..Default::default() });
}

#[derive(Clone, Debug, Serialize)]
pub struct CurvePoint {
    pub label: String,
    pub years: f64,
    #[serde(rename = "yield")]
    pub yld: f64,
}
#[derive(Clone, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Curve {
    pub iso2: String,
    pub as_of: Option<NaiveDate>,
    pub pts: Vec<CurvePoint>,
    pub source: String,
    /// OECD fallback (monthly averages, two points).
    pub monthly: bool,
    /// OECD data still loading: asked again shortly.
    pub pending: bool,
}

fn years_of(l: &str) -> f64 {
    let s = l.to_lowercase();
    let n: f64 = s.chars().filter(|c| c.is_ascii_digit() || *c == '.').collect::<String>().parse().unwrap_or(0.0);
    if s.contains("mo") || s.ends_with('m') { n / 12.0 } else { n }
}

fn fallback(iso: &str) -> Curve {
    store::ensure_loaded(false);
    let (s, l, loading) = store::with(false, |m| (m.latest(iso, Ind::Rate3m), m.latest(iso, Ind::Yield10y), m.loading()));
    let mut c = Curve { iso2: iso.into(), monthly: true, source: tr("economy", "OECD monthly averages (3-month interbank, 10-year government)"), ..Default::default() };
    if s.valid() {
        c.pts.push(CurvePoint { label: "3 Mo".into(), years: 0.25, yld: s.value });
    }
    if l.valid() {
        c.pts.push(CurvePoint { label: "10 Yr".into(), years: 10.0, yld: l.value });
    }
    c.as_of = if l.valid() { l.period } else { s.period };
    c.pending = loading;
    c
}

/// The US Treasury's par yield curve of the last day in year `y`'s file (None: not read, or no day in it yet).
async fn us_curve(y: i32) -> Option<Curve> {
    let url = format!("https://home.treasury.gov/resource-center/data-chart-center/interest-rates/daily-treasury-rates.csv/{y}/all?type=daily_treasury_yield_curve&field_tdr_date_value={y}&page&_format=csv");
    let rep = net::fetch(net::Request::get(url).ttl(3 * 3600)).await;
    let rows = csv(&rep.body, b',');
    if !rep.ok() || rows.len() < 2 || rows[0].first().map(|s| s.as_str()) != Some("Date") {
        return None;
    }
    let mut c = Curve { iso2: "us".into(), source: tr("economy", "US Treasury daily par yield curve"), ..Default::default() };
    c.as_of = NaiveDate::parse_from_str(&rows[1][0], "%m/%d/%Y").ok();
    for (head, cell) in rows[0].iter().zip(&rows[1]).skip(1) {
        let Ok(v) = cell.parse::<f64>() else { continue };
        let lab = head.replace("Month", "Mo");
        c.pts.push(CurvePoint { years: years_of(&lab), label: lab, yld: v });
    }
    Some(c)
}

/// The latest curve of an economy (official where the app reads one, else the OECD's two points).
pub async fn curve(code: &str) -> Curve {
    let iso = code.to_lowercase();
    match iso.as_str() {
        "us" => {
            let y = Local::now().date_naive().year();
            // the year's file has no day yet on its first days (Jan 1–2): the last day of the year before, still daily
            for y in [y, y - 1] {
                if let Some(c) = us_curve(y).await {
                    return c;
                }
            }
            fallback("us")
        }
        "ez" => {
            let rep = net::fetch(net::Request::get("https://data-api.ecb.europa.eu/service/data/YC/B.U2.EUR.4F.G_N_A.SV_C_YM.SR_3M+SR_6M+SR_1Y+SR_2Y+SR_3Y+SR_5Y+SR_7Y+SR_10Y+SR_15Y+SR_20Y+SR_30Y?lastNObservations=1&format=csvdata").ttl(3 * 3600)).await;
            let rows = csv(&rep.body, b',');
            if !rep.ok() || rows.len() < 2 {
                return fallback("ez");
            }
            let (Some(ik), Some(it), Some(iv)) = (col(&rows[0], "KEY"), col(&rows[0], "TIME_PERIOD"), col(&rows[0], "OBS_VALUE")) else { return fallback("ez") };
            let mut c = Curve { iso2: "ez".into(), source: tr("economy", "ECB euro area yield curve (AAA-rated central government bonds, spot rates)"), ..Default::default() };
            for r in &rows[1..] {
                if r.len() <= ik.max(it).max(iv) {
                    continue;
                }
                let t = r[ik].split("SR_").nth(1).unwrap_or("");
                let m = t.ends_with('M');
                let n: i32 = t[..t.len().saturating_sub(1)].parse().unwrap_or(0);
                c.pts.push(CurvePoint { label: format!("{n} {}", if m { "Mo" } else { "Yr" }), years: if m { n as f64 / 12.0 } else { n as f64 }, yld: r[iv].parse().unwrap_or(f64::NAN) });
                c.as_of = dw_news::util::parse_date(&r[it]);
            }
            c.pts.sort_by(|a, b| a.years.partial_cmp(&b.years).unwrap());
            if c.pts.is_empty() { fallback("ez") } else { c }
        }
        "jp" => {
            let parse = |body: &[u8]| -> Curve {
                let mut c = Curve { iso2: "jp".into(), source: tr("economy", "Ministry of Finance Japan, JGB yields (constant maturity)"), ..Default::default() };
                let rows = csv(body, b',');
                let Some(hdr) = rows.iter().position(|r| r.first().map(|s| s.as_str()) == Some("Date")) else { return c };
                for r in rows[hdr + 1..].iter().rev() {
                    let Some(d) = r.first().and_then(|s| NaiveDate::parse_from_str(s, "%Y/%m/%d").ok()) else { continue };
                    for k in 1..rows[hdr].len().min(r.len()) {
                        if let Ok(v) = r[k].parse::<f64>() {
                            c.pts.push(CurvePoint { label: rows[hdr][k].replace('Y', " Yr"), years: years_of(&rows[hdr][k]), yld: v });
                        }
                    }
                    c.as_of = Some(d);
                    break;
                }
                c
            };
            let rep = net::fetch(net::Request::get("https://www.mof.go.jp/english/policy/jgbs/reference/interest_rate/jgbcme.csv").ttl(3 * 3600)).await;
            let c = if rep.ok() { parse(&rep.body) } else { Curve::default() };
            if !c.pts.is_empty() {
                return c;
            }
            let a = net::fetch(net::Request::get("https://www.mof.go.jp/english/policy/jgbs/reference/interest_rate/historical/jgbcme_all.csv").ttl(24 * 3600).timeout_ms(60_000)).await;
            let c2 = if a.ok() { parse(&a.body) } else { Curve::default() };
            if c2.pts.is_empty() { fallback("jp") } else { c2 }
        }
        "ca" => {
            let mut c = Curve { iso2: "ca".into(), source: tr("economy", "Bank of Canada (Treasury bills and benchmark bond yields)"), ..Default::default() };
            let (b, t) = tokio::join!(
                net::fetch(net::Request::get("https://www.bankofcanada.ca/valet/observations/group/bond_yields_all/json?recent=1").ttl(3 * 3600)),
                net::fetch(net::Request::get("https://www.bankofcanada.ca/valet/observations/group/tbill_all/json?recent=1").ttl(3 * 3600))
            );
            let last = |rep: &net::Reply| -> Option<J> {
                let o: J = serde_json::from_slice(&rep.body).ok()?;
                o["observations"].as_array().filter(|a| rep.ok() && !a.is_empty()).and_then(|a| a.last().cloned())
            };
            if let Some(o) = last(&b) {
                for (k, lab, y) in [("BD.CDN.2YR.DQ.YLD", "2 Yr", 2.0), ("BD.CDN.3YR.DQ.YLD", "3 Yr", 3.0), ("BD.CDN.5YR.DQ.YLD", "5 Yr", 5.0), ("BD.CDN.7YR.DQ.YLD", "7 Yr", 7.0),
                    ("BD.CDN.10YR.DQ.YLD", "10 Yr", 10.0), ("BD.CDN.LONG.DQ.YLD", "Long", 30.0)] {
                    if let Some(v) = o[k]["v"].as_str().and_then(|v| v.parse::<f64>().ok()) {
                        c.pts.push(CurvePoint { label: lab.into(), years: y, yld: v });
                    }
                }
                c.as_of = o["d"].as_str().and_then(dw_news::util::parse_date);
            }
            if let Some(o) = last(&t) {
                for (k, lab, y) in [("V80691303", "3 Mo", 0.25), ("V80691304", "6 Mo", 0.5), ("V80691305", "1 Yr", 1.0)] {
                    if let Some(v) = o[k]["v"].as_str().and_then(|v| v.parse::<f64>().ok()) {
                        c.pts.push(CurvePoint { label: lab.into(), years: y, yld: v });
                    }
                }
            }
            c.pts.sort_by(|a, b| a.years.partial_cmp(&b.years).unwrap());
            if c.pts.is_empty() { fallback("ca") } else { c }
        }
        "gb" => {
            let d = Local::now().date_naive() - Duration::days(20);
            let from = format!("{:02}/{}/{}", chrono::Datelike::day(&d), crate::util::short_month_en(chrono::Datelike::month(&d)), chrono::Datelike::year(&d));
            let url = format!("https://www.bankofengland.co.uk/boeapps/database/_iadb-fromshowcolumns.asp?csv.x=yes&Datefrom={from}&Dateto=now&SeriesCodes=IUDSNPY,IUDMNPY,IUDLNPY&CSVF=TN&UsingCodes=Y&VPD=Y&VFD=N");
            let rep = net::fetch(net::Request::get(url).ttl(3 * 3600)).await;
            let rows = csv(&rep.body, b',');
            if !rep.ok() || rows.len() < 2 || rows[0].first().map(|s| s.as_str()) != Some("DATE") {
                return fallback("gb");
            }
            let mut c = Curve { iso2: "gb".into(), source: tr("economy", "Bank of England nominal gilt par yields"), ..Default::default() };
            for r in rows[1..].iter().rev() {
                if r.get(1).and_then(|v| v.parse::<f64>().ok()).is_none() {
                    continue;
                }
                for (k, (lab, y)) in [("5 Yr", 5.0), ("10 Yr", 10.0), ("20 Yr", 20.0)].iter().enumerate() {
                    c.pts.push(CurvePoint { label: lab.to_string(), years: *y, yld: r.get(k + 1).and_then(|v| v.parse().ok()).unwrap_or(f64::NAN) });
                }
                c.as_of = NaiveDate::parse_from_str(&r[0], "%d %b %Y").ok();
                break;
            }
            if c.pts.is_empty() { fallback("gb") } else { c }
        }
        _ => fallback(&iso),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_us_curve_reads_the_year_before_when_the_year_has_no_day_yet() {
        use dw_core::net::testing::{self, FakeReply};
        let y = Local::now().date_naive().year();
        let _g = testing::install(move |r| {
            if r.url.contains(&format!("/{y}/")) {
                FakeReply::text("Date,1 Mo,10 Yr\n", 200)
            } else if r.url.contains(&format!("/{}/", y - 1)) {
                FakeReply::text(format!("Date,1 Mo,10 Yr\n12/31/{},4.10,4.55\n12/30/{},4.11,4.50\n", y - 1, y - 1), 200)
            } else {
                FakeReply::text("", 404)
            }
        });
        let c = curve("us").await;
        assert!(!c.monthly, "the Treasury's daily curve, not the OECD's two points");
        assert_eq!(c.as_of, NaiveDate::from_ymd_opt(y - 1, 12, 31));
        assert_eq!(c.pts.iter().map(|p| (p.label.as_str(), p.yld)).collect::<Vec<_>>(), vec![("1 Mo", 4.10), ("10 Yr", 4.55)]);
    }
}
