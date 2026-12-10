//! US economic series from FRED (Federal Reserve Bank of St. Louis), for the US economy widget: sentiment, growth,
//! inflation, employment, rates, housing, consumer, liquidity and global series, each with its own history.
//!
//!   key    the user's own free FRED API key (fredaccount.stlouisfed.org › API Keys), pasted in Sources (settings key
//!          `keys.fred`). FRED's keyless CSV downloads turn programs away, the API does not.
//!   data   /fred/series/observations, from the start asked (default 10 years back); missing values (".") left out.
//!          Kept 3 hours (daily series) to 12 hours (the rest): FRED updates a series when its agency publishes.
//!
//! Methods `fred.catalog` (the sections and their series, with units) and `fred.series {ids, start}`.
use anyhow::bail;
use dw_core::{net, settings, sources, Registry};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const SOURCE_ID: &str = "fred";
const HOST: &str = "api.stlouisfed.org";

pub fn register(r: &mut Registry) {
    r.source(sources::Source {
        id: SOURCE_ID.into(),
        publisher: "Federal Reserve Bank of St. Louis (FRED API)".into(),
        hosts: vec![HOST.into()],
        access: sources::Access::Key,
        key_name: SOURCE_ID.into(),
        pace_ms: 550,
        parallel: 2,
        data: "US economic series for the US economy widget: sentiment, growth, inflation, employment, rates, housing, consumer, liquidity, global (about 60 series)".into(),
        terms: "The user's own free API key (fredaccount.stlouisfed.org › API Keys), FRED API terms of use: at most 120 requests a minute, each series cited with its source agency; some series are copyrighted by their publisher (ICE BofA spreads, S&P CoreLogic Case-Shiller, University of Michigan) and shown, not redistributed".into(),
        pages: vec!["widgets/useconomy".into()],
        ..Default::default()
    });
    r.method("fred.catalog", |_: Value| async move { Ok(catalog()) });
    r.method("fred.series", |a: SeriesArgs| async move { series(a).await });
}

/// A series of the widget. `unit`: pct (a rate in %), idx (an index or a plain number), usd. `scale` brings FRED's
/// value to that unit's base (WALCL is in millions of dollars: 1e6). `show`: level, yoy (% change on a year earlier),
/// diff (change on the previous value: payrolls' monthly change).
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Series {
    pub id: &'static str,
    pub section: &'static str,
    pub title: &'static str,
    pub unit: &'static str,
    pub scale: f64,
    pub show: &'static str,
    /// what it is and who publishes it (English; the UI translates)
    pub note: &'static str,
}

const fn s(id: &'static str, section: &'static str, title: &'static str, unit: &'static str, scale: f64, show: &'static str, note: &'static str) -> Series {
    Series { id, section, title, unit, scale, show, note }
}

pub const SECTIONS: &[&str] = &["sentiment", "growth", "inflation", "employment", "rates", "housing", "consumer", "liquidity", "global"];

pub const SERIES: &[Series] = &[
    s("VIXCLS", "sentiment", "VIX volatility index", "idx", 1.0, "level", "Expected 30-day volatility of the S&P 500 from its options (Cboe), daily."),
    s("UMCSENT", "sentiment", "Michigan consumer sentiment", "idx", 1.0, "level", "University of Michigan survey of consumers, monthly (1966 Q1 = 100)."),
    s("STLFSI4", "sentiment", "Financial stress index", "idx", 1.0, "level", "St. Louis Fed financial stress index, weekly: 0 is normal, above 0 more stress than usual."),
    s("NFCI", "sentiment", "Financial conditions index", "idx", 1.0, "level", "Chicago Fed national financial conditions index, weekly: below 0 looser than average, above 0 tighter."),
    s("BAMLH0A0HYM2", "sentiment", "High-yield credit spread", "pct", 1.0, "level", "ICE BofA US high-yield index option-adjusted spread over Treasuries, daily."),
    s("USEPUINDXD", "sentiment", "Economic policy uncertainty", "idx", 1.0, "level", "Baker, Bloom and Davis's index of newspaper coverage of policy uncertainty, daily (noisy: read its average)."),
    s("A191RL1Q225SBEA", "growth", "Real GDP growth", "pct", 1.0, "level", "Real GDP, % change on the previous quarter at an annual rate (BEA), quarterly."),
    s("GDP", "growth", "GDP", "usd", 1e9, "level", "Nominal GDP at an annual rate (BEA), quarterly."),
    s("PCEC96", "growth", "Real personal consumption", "usd", 1e9, "level", "Real personal consumption expenditures, chained 2017 dollars at an annual rate (BEA), monthly."),
    s("INDPRO", "growth", "Industrial production", "idx", 1.0, "yoy", "Industrial production index (Federal Reserve), monthly; shown as its change on a year earlier."),
    s("TCU", "growth", "Capacity utilization", "pct", 1.0, "level", "Share of industrial capacity in use (Federal Reserve), monthly."),
    s("DGORDER", "growth", "Durable goods orders", "usd", 1e6, "level", "New orders for durable goods (Census), monthly."),
    s("CFNAI", "growth", "Chicago Fed activity index", "idx", 1.0, "level", "Chicago Fed national activity index from 85 indicators, monthly: 0 is trend growth."),
    s("CPIAUCSL", "inflation", "CPI", "idx", 1.0, "yoy", "Consumer price index, all items (BLS), monthly; shown as its change on a year earlier."),
    s("CPILFESL", "inflation", "Core CPI", "idx", 1.0, "yoy", "CPI less food and energy (BLS), monthly; change on a year earlier."),
    s("PCEPI", "inflation", "PCE prices", "idx", 1.0, "yoy", "Personal consumption expenditures price index (BEA), monthly; change on a year earlier."),
    s("PCEPILFE", "inflation", "Core PCE prices", "idx", 1.0, "yoy", "PCE prices less food and energy, the Fed's gauge (BEA), monthly; change on a year earlier."),
    s("PPIFIS", "inflation", "Producer prices", "idx", 1.0, "yoy", "Producer price index, final demand (BLS), monthly; change on a year earlier."),
    s("MICH", "inflation", "Inflation expected (1 year)", "pct", 1.0, "level", "Median inflation consumers expect over the next year (University of Michigan), monthly."),
    s("T5YIE", "inflation", "Breakeven inflation (5 years)", "pct", 1.0, "level", "5-year Treasury yield less the 5-year TIPS yield: the inflation markets price, daily."),
    s("UNRATE", "employment", "Unemployment rate", "pct", 1.0, "level", "Unemployment rate (BLS), monthly."),
    s("PAYEMS", "employment", "Nonfarm payrolls", "idx", 1000.0, "diff", "All employees on nonfarm payrolls (BLS), monthly; shown as the month's change in jobs."),
    s("ICSA", "employment", "Initial jobless claims", "idx", 1.0, "level", "New claims for unemployment insurance (Department of Labor), weekly."),
    s("CCSA", "employment", "Continuing claims", "idx", 1.0, "level", "People still claiming unemployment insurance (Department of Labor), weekly."),
    s("CIVPART", "employment", "Labor force participation", "pct", 1.0, "level", "Share of the population 16 and over in the labor force (BLS), monthly."),
    s("JTSJOL", "employment", "Job openings (JOLTS)", "idx", 1000.0, "level", "Job openings (BLS JOLTS survey), monthly."),
    s("SAHMREALTIME", "employment", "Sahm rule", "pct", 1.0, "level", "The 3-month average unemployment rate less its low of the past year: 0.5 or more has marked every recession since 1970."),
    s("DFF", "rates", "Fed funds rate", "pct", 1.0, "level", "Effective federal funds rate (New York Fed), daily."),
    s("DGS3MO", "rates", "3-month Treasury", "pct", 1.0, "level", "3-month Treasury bill yield, constant maturity, daily."),
    s("DGS2", "rates", "2-year Treasury", "pct", 1.0, "level", "2-year Treasury yield, constant maturity, daily."),
    s("DGS10", "rates", "10-year Treasury", "pct", 1.0, "level", "10-year Treasury yield, constant maturity, daily."),
    s("T10Y2Y", "rates", "Yield curve (10Y − 2Y)", "pct", 1.0, "level", "10-year less 2-year Treasury yields, daily: below 0 the curve is inverted."),
    s("T10Y3M", "rates", "Yield curve (10Y − 3M)", "pct", 1.0, "level", "10-year less 3-month Treasury yields, daily: the recession signal the New York Fed models."),
    s("BAMLC0A0CM", "rates", "Investment-grade spread", "pct", 1.0, "level", "ICE BofA US corporate index option-adjusted spread over Treasuries, daily."),
    s("HOUST", "housing", "Housing starts", "idx", 1000.0, "level", "New private homes started, at an annual rate (Census), monthly."),
    s("PERMIT", "housing", "Building permits", "idx", 1000.0, "level", "New private homes authorized by permits, at an annual rate (Census), monthly."),
    s("HSN1F", "housing", "New home sales", "idx", 1000.0, "level", "New single-family homes sold, at an annual rate (Census), monthly."),
    s("CSUSHPINSA", "housing", "Case-Shiller home prices", "idx", 1.0, "yoy", "S&P CoreLogic Case-Shiller US national home price index, monthly; change on a year earlier."),
    s("ACTLISCOUUS", "housing", "Active listings", "idx", 1.0, "level", "Homes for sale on Realtor.com, monthly."),
    s("MORTGAGE30US", "housing", "30-year mortgage rate", "pct", 1.0, "level", "Freddie Mac's average 30-year fixed mortgage rate, weekly."),
    s("RSAFS", "consumer", "Retail sales", "usd", 1e6, "yoy", "Retail and food services sales (Census), monthly; change on a year earlier."),
    s("RRSFS", "consumer", "Real retail sales", "usd", 1e6, "level", "Retail and food services sales in 1982–84 dollars (Census), monthly."),
    s("PSAVERT", "consumer", "Personal saving rate", "pct", 1.0, "level", "Saving as a share of disposable income (BEA), monthly."),
    s("TOTALSL", "consumer", "Consumer credit", "usd", 1e9, "level", "Consumer credit outstanding (Federal Reserve), monthly."),
    s("TDSP", "consumer", "Debt service ratio", "pct", 1.0, "level", "Household debt payments as a share of disposable income (Federal Reserve), quarterly."),
    s("WALCL", "liquidity", "Fed balance sheet", "usd", 1e6, "level", "Total assets of the Federal Reserve, weekly (Wednesday)."),
    s("WTREGEN", "liquidity", "Treasury General Account", "usd", 1e9, "level", "The Treasury's cash at the Fed, weekly: when it rises it drains reserves."),
    s("RRPONTSYD", "liquidity", "Reverse repo", "usd", 1e9, "level", "Overnight reverse repurchase agreements at the New York Fed, daily."),
    s("M2SL", "liquidity", "M2 money supply", "usd", 1e9, "level", "M2 money stock (Federal Reserve), monthly."),
    s("M2V", "liquidity", "M2 velocity", "idx", 1.0, "level", "GDP divided by M2, quarterly."),
    s("WRMFNS", "liquidity", "Retail money funds", "usd", 1e9, "level", "Retail money market funds (Federal Reserve), weekly."),
    s("DTWEXBGS", "global", "Broad dollar index", "idx", 1.0, "level", "Trade-weighted US dollar against a broad basket (Federal Reserve), daily (Jan 2006 = 100)."),
    s("DEXUSEU", "global", "EUR/USD", "idx", 1.0, "level", "Dollars per euro at noon in New York (Federal Reserve), daily."),
    s("DEXJPUS", "global", "USD/JPY", "idx", 1.0, "level", "Yen per dollar at noon in New York (Federal Reserve), daily."),
    s("DEXCHUS", "global", "USD/CNY", "idx", 1.0, "level", "Yuan per dollar at noon in New York (Federal Reserve), daily."),
    s("IRLTLT01DEM156N", "global", "Germany 10-year yield", "pct", 1.0, "level", "German long-term government bond yield (OECD), monthly."),
    s("IRLTLT01JPM156N", "global", "Japan 10-year yield", "pct", 1.0, "level", "Japanese long-term government bond yield (OECD), monthly."),
    s("CP0000EZ19M086NEST", "global", "Euro area inflation", "idx", 1.0, "yoy", "Euro area harmonised consumer prices (Eurostat), monthly; change on a year earlier."),
    s("DCOILBRENTEU", "global", "Brent oil", "usd", 1.0, "level", "Brent crude price, dollars a barrel (EIA), daily."),
];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    pub sections: Vec<&'static str>,
    pub series: Vec<Series>,
    /// ok, nokey, disabled
    pub status: &'static str,
}

pub fn catalog() -> Catalog {
    let status = if sources::is_disabled(SOURCE_ID) {
        "disabled"
    } else if settings::api_key(SOURCE_ID).is_empty() {
        "nokey"
    } else {
        "ok"
    };
    Catalog { sections: SECTIONS.to_vec(), series: SERIES.to_vec(), status }
}

#[derive(Deserialize)]
pub struct SeriesArgs {
    pub ids: Vec<String>,
    /// YYYY-MM-DD; default ten years back
    #[serde(default)]
    pub start: String,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Observations {
    pub id: String,
    /// [date, value] in FRED's own units (the catalog's scale applies)
    pub points: Vec<(String, f64)>,
    pub error: String,
}

pub fn parse_observations(v: &Value) -> Vec<(String, f64)> {
    v["observations"]
        .as_array()
        .map(|a| a.iter().filter_map(|o| Some((o["date"].as_str()?.to_string(), o["value"].as_str()?.parse::<f64>().ok()?))).collect())
        .unwrap_or_default()
}

async fn one(id: &str, start: &str, key: &str) -> Observations {
    let daily = SERIES.iter().find(|s| s.id == id).is_some_and(|s| s.note.contains("daily"));
    let url = format!(
        "https://{HOST}/fred/series/observations?series_id={id}&observation_start={start}&file_type=json&api_key={}",
        url::form_urlencoded::byte_serialize(key.as_bytes()).collect::<String>()
    );
    let rep = net::fetch(net::Request::get(url).ttl(if daily { 3 * 3600 } else { 12 * 3600 }).timeout_ms(30_000)).await;
    let mut o = Observations { id: id.into(), ..Default::default() };
    if !rep.ok() {
        let msg = rep.json::<Value>().ok().and_then(|v| v["error_message"].as_str().map(|s| s.to_string()));
        o.error = match (rep.status, msg) {
            (400, Some(m)) if m.contains("api_key") => "FRED refused the API key: check it in Sources".into(),
            (429, _) => "FRED's request limit is reached: try again in a minute".into(),
            (_, Some(m)) => format!("FRED: {m}"),
            _ => format!("FRED: {}", rep.describe()),
        };
        return o;
    }
    match rep.json::<Value>() {
        Ok(v) => o.points = parse_observations(&v),
        Err(e) => o.error = format!("FRED: {e}"),
    }
    o
}

pub async fn series(a: SeriesArgs) -> anyhow::Result<Vec<Observations>> {
    if sources::is_disabled(SOURCE_ID) {
        bail!("FRED is switched off in Sources");
    }
    let key = settings::api_key(SOURCE_ID);
    if key.is_empty() {
        bail!("FRED needs your free API key: add it in Sources");
    }
    let start = if a.start.len() == 10 {
        a.start
    } else {
        (chrono::Utc::now().date_naive() - chrono::Duration::days(3653)).format("%Y-%m-%d").to_string()
    };
    let ids: Vec<String> = a.ids.into_iter().filter(|i| i.chars().all(|c| c.is_ascii_alphanumeric()) && !i.is_empty()).take(40).collect();
    let out = futures::future::join_all(ids.iter().map(|id| one(id, &start, &key))).await;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn catalog_is_consistent() {
        let mut seen = std::collections::HashSet::new();
        for s in SERIES {
            assert!(SECTIONS.contains(&s.section), "{}", s.id);
            assert!(["pct", "idx", "usd"].contains(&s.unit), "{}", s.id);
            assert!(["level", "yoy", "diff"].contains(&s.show), "{}", s.id);
            assert!(seen.insert(s.id), "{} twice", s.id);
        }
    }

    #[test]
    fn observations_skip_missing() {
        let v = json!({"observations": [{"date": "2026-01-01", "value": "4.4"}, {"date": "2026-02-01", "value": "."}, {"date": "2026-03-01", "value": "4.3"}]});
        assert_eq!(parse_observations(&v), vec![("2026-01-01".to_string(), 4.4), ("2026-03-01".to_string(), 4.3)]);
    }
}
