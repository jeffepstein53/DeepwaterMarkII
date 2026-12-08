//! One US stock's research and the market's corporate calendar, from Nasdaq's public JSON API (the requests behind
//! nasdaq.com's own pages; the Charts tab already reads it as source "nasdaq-api", whose pacing — one request a second
//! — applies here too: a declared id is merged).
//!
//!   equities.ownership {symbol}  institutional ownership (summary, increased / decreased / new / sold-out positions,
//!                                the largest holders from 13F filings) and insiders (Form 4 counts and transactions)
//!   equities.analysts {symbol}   consensus price target (low / mean / high), buy / hold / sell counts and their monthly
//!                                history with the price, the firms covering it, the last quarters' earnings surprises
//!   equities.profile {symbol}    company card: description, sector, industry, site, key quote figures
//!   equities.corporate {}        earnings of the last and next five weekdays (with surprise for reported ones),
//!                                upcoming splits, IPOs priced, upcoming and filed this month
//!   equities.movers {}           most active (shares, dollars), most advanced, most declined (US stocks, day)
//!
//! Answers are cached on disk by dw_core::net (ttl per request); a failure keeps the last answer.
use crate::{jnum, jstr, us_date};
use anyhow::{anyhow, bail};
use chrono::{Datelike, Duration, NaiveDate, Utc, Weekday};
use dw_core::{net, sources, Registry};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(test)]
use serde_json::json;

pub const SOURCE_ID: &str = "nasdaq-api";
const HOST: &str = "api.nasdaq.com";

pub fn register(r: &mut Registry) {
    r.source(sources::Source {
        id: SOURCE_ID.into(),
        publisher: "Nasdaq".into(),
        hosts: vec![HOST.into()],
        access: sources::Access::Keyless,
        pace_ms: 1000,
        data: "One stock's institutional holders, insider transactions, analysts' price targets and ratings, earnings surprises and profile; earnings, splits and IPO calendars; market movers; NASDAQ-100 members".into(),
        terms: "Public JSON API behind nasdaq.com's own pages, no key; not a documented API and Nasdaq's site terms are for personal, non-commercial use: one request a second at most, answers cached, shown with Nasdaq named as the source, never redistributed".into(),
        pages: vec!["widgets/equities".into()],
        ..Default::default()
    });
    r.method("equities.ownership", |a: SymArgs| async move { ownership(&a.symbol).await });
    r.method("equities.analysts", |a: SymArgs| async move { analysts(&a.symbol).await });
    r.method("equities.profile", |a: SymArgs| async move { profile(&a.symbol).await });
    r.method("equities.corporate", |_: Value| async move { corporate().await });
    r.method("equities.movers", |_: Value| async move { movers().await });
}

#[derive(Deserialize)]
pub struct SymArgs {
    pub symbol: String,
}

/// "US:AAPL", "aapl", "BRK.B" → "AAPL", "BRK.B" (Nasdaq's own spelling of share classes is "BRK.B" as well).
pub fn ticker(s: &str) -> anyhow::Result<String> {
    let t = s.rsplit(':').next().unwrap_or("").trim().to_uppercase();
    if t.is_empty() || t.len() > 12 || !t.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '/') {
        bail!("Not a US stock ticker: {s}");
    }
    Ok(t)
}

/// GET a Nasdaq API path, cached `ttl` seconds; its `data` object (Nasdaq answers 200 with `data: null` and a status
/// message for an unknown symbol).
pub async fn get(path_and_query: impl AsRef<str>, ttl: u64) -> anyhow::Result<Value> {
    if sources::is_disabled(SOURCE_ID) {
        bail!("Nasdaq is switched off in Sources");
    }
    let url = format!("https://{HOST}{}", path_and_query.as_ref());
    let rep = net::fetch(
        net::Request::get(url)
            .ttl(ttl)
            .timeout_ms(20_000)
            .header("Accept", "application/json, text/plain, */*")
            .header("Accept-Language", "en-US,en;q=0.9")
            .header("Origin", "https://www.nasdaq.com")
            .header("Referer", "https://www.nasdaq.com/"),
    )
    .await;
    if !rep.ok() {
        bail!("Nasdaq: {}", rep.describe());
    }
    let v: Value = rep.json()?;
    match v.get("data") {
        Some(d) if !d.is_null() => Ok(d.clone()),
        _ => {
            let msg = v["status"]["bCodeMessage"][0]["errorMessage"].as_str().unwrap_or("no data").to_string();
            Err(anyhow!("Nasdaq: {msg}"))
        }
    }
}

fn rows(v: &Value) -> &[Value] {
    v.as_array().map(|a| a.as_slice()).unwrap_or(&[])
}

// ------------------------------------------------------------------------------------------------ ownership
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Holder {
    pub name: String,
    pub date: String,
    pub shares: Option<f64>,
    pub change: Option<f64>,
    pub change_pct: Option<f64>,
    /// dollars
    pub value: Option<f64>,
}
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PositionRow {
    pub label: String,
    pub holders: Option<f64>,
    pub shares: Option<f64>,
}
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct InsiderTrade {
    pub insider: String,
    pub relation: String,
    pub date: String,
    /// as Nasdaq words it: Buy, Sell, Automatic Sell, Option Execute, Gift…
    pub kind: String,
    pub own: String,
    pub shares: Option<f64>,
    pub price: Option<f64>,
    pub held: Option<f64>,
}
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Count {
    pub label: String,
    pub m3: Option<f64>,
    pub m12: Option<f64>,
}
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Ownership {
    pub symbol: String,
    /// % of shares held by institutions
    pub institutional_pct: Option<f64>,
    /// millions
    pub shares_outstanding_m: Option<f64>,
    /// millions of dollars
    pub institutional_value_m: Option<f64>,
    pub holders_count: Option<f64>,
    pub positions: Vec<PositionRow>,
    pub holders: Vec<Holder>,
    pub insider_counts: Vec<Count>,
    pub insider_shares: Vec<Count>,
    pub insider_trades: Vec<InsiderTrade>,
    /// what could not be read (the other half is still shown)
    pub error: String,
}

pub fn parse_holdings(d: &Value, o: &mut Ownership) {
    let s = &d["ownershipSummary"];
    o.institutional_pct = jnum(&s["SharesOutstandingPCT"]["value"]);
    o.shares_outstanding_m = jnum(&s["ShareoutstandingTotal"]["value"]);
    o.institutional_value_m = jnum(&s["TotalHoldingsValue"]["value"]);
    o.holders_count = jnum(&d["holdingsTransactions"]["totalRecords"]);
    for t in ["activePositions", "newSoldOutPositions"] {
        for r in rows(&d[t]["rows"]) {
            o.positions.push(PositionRow { label: jstr(&r["positions"]), holders: jnum(&r["holders"]), shares: jnum(&r["shares"]) });
        }
    }
    for r in rows(&d["holdingsTransactions"]["table"]["rows"]) {
        o.holders.push(Holder {
            name: jstr(&r["ownerName"]),
            date: us_date(&jstr(&r["date"])),
            shares: jnum(&r["sharesHeld"]),
            change: jnum(&r["sharesChange"]),
            change_pct: jnum(&r["sharesChangePCT"]),
            // "Value (In 1,000s)"
            value: jnum(&r["marketValue"]).map(|v| v * 1000.0),
        });
    }
}

pub fn parse_insiders(d: &Value, o: &mut Ownership) {
    let counts = |t: &Value| -> Vec<Count> {
        rows(&t["rows"]).iter().map(|r| Count { label: jstr(&r["insiderTrade"]), m3: jnum(&r["months3"]), m12: jnum(&r["months12"]) }).collect()
    };
    o.insider_counts = counts(&d["numberOfTrades"]);
    o.insider_shares = counts(&d["numberOfSharesTraded"]);
    for r in rows(&d["transactionTable"]["table"]["rows"]) {
        o.insider_trades.push(InsiderTrade {
            insider: jstr(&r["insider"]),
            relation: jstr(&r["relation"]),
            date: us_date(&jstr(&r["lastDate"])),
            kind: jstr(&r["transactionType"]),
            own: jstr(&r["ownType"]),
            shares: jnum(&r["sharesTraded"]),
            price: jnum(&r["lastPrice"]),
            held: jnum(&r["sharesHeld"]),
        });
    }
}

pub async fn ownership(symbol: &str) -> anyhow::Result<Ownership> {
    let t = ticker(symbol)?;
    let (h, i) = tokio::join!(
        get(format!("/api/company/{t}/institutional-holdings?limit=25&type=TOTAL&sortColumn=marketValue&sortOrder=DESC"), 6 * 3600),
        get(format!("/api/company/{t}/insider-trades?limit=100&type=ALL&sortColumn=lastDate&sortOrder=DESC"), 3 * 3600)
    );
    let mut o = Ownership { symbol: t, ..Default::default() };
    let mut errs = vec![];
    match h {
        Ok(d) => parse_holdings(&d, &mut o),
        Err(e) => errs.push(format!("{e:#}")),
    }
    match i {
        Ok(d) => parse_insiders(&d, &mut o),
        Err(e) => errs.push(format!("{e:#}")),
    }
    if errs.len() == 2 {
        bail!("{}", errs[0]);
    }
    o.error = errs.join("; ");
    Ok(o)
}

// ------------------------------------------------------------------------------------------------ analysts
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ConsensusMonth {
    pub date: String,
    pub buy: Option<f64>,
    pub hold: Option<f64>,
    pub sell: Option<f64>,
    pub consensus: String,
    /// the stock's price that month
    pub price: Option<f64>,
}
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Surprise {
    pub quarter: String,
    pub reported: String,
    pub eps: Option<f64>,
    pub forecast: Option<f64>,
    pub surprise_pct: Option<f64>,
}
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Analysts {
    pub symbol: String,
    /// Nasdaq's word for the mean rating: Strong Buy, Buy, Hold, Sell, Strong Sell
    pub mean_rating: String,
    pub summary: String,
    pub firms: Vec<String>,
    pub target_low: Option<f64>,
    pub target_mean: Option<f64>,
    pub target_high: Option<f64>,
    pub buy: Option<f64>,
    pub hold: Option<f64>,
    pub sell: Option<f64>,
    pub history: Vec<ConsensusMonth>,
    pub surprises: Vec<Surprise>,
    pub error: String,
}

pub fn parse_targets(d: &Value, a: &mut Analysts) {
    let c = &d["consensusOverview"];
    a.target_low = jnum(&c["lowPriceTarget"]);
    a.target_mean = jnum(&c["priceTarget"]);
    a.target_high = jnum(&c["highPriceTarget"]);
    a.buy = jnum(&c["buy"]);
    a.hold = jnum(&c["hold"]);
    a.sell = jnum(&c["sell"]);
    for h in rows(&d["historicalConsensus"]) {
        let z = &h["z"];
        a.history.push(ConsensusMonth {
            date: us_date(&jstr(&z["date"])),
            buy: jnum(&z["buy"]),
            hold: jnum(&z["hold"]),
            sell: jnum(&z["sell"]),
            consensus: jstr(&z["consensus"]),
            price: jnum(&h["y"]),
        });
    }
}

pub async fn analysts(symbol: &str) -> anyhow::Result<Analysts> {
    let t = ticker(symbol)?;
    let (r, p, s) = tokio::join!(
        get(format!("/api/analyst/{t}/ratings"), 6 * 3600),
        get(format!("/api/analyst/{t}/targetprice"), 6 * 3600),
        get(format!("/api/company/{t}/earnings-surprise"), 12 * 3600)
    );
    let mut a = Analysts { symbol: t, ..Default::default() };
    let mut errs = vec![];
    match r {
        Ok(d) => {
            a.mean_rating = jstr(&d["meanRatingType"]);
            a.summary = jstr(&d["ratingsSummary"]);
            a.firms = rows(&d["brokerNames"]).iter().map(jstr).filter(|s| !s.is_empty()).collect();
        }
        Err(e) => errs.push(format!("{e:#}")),
    }
    match p {
        Ok(d) => parse_targets(&d, &mut a),
        Err(e) => errs.push(format!("{e:#}")),
    }
    if let Ok(d) = s {
        for r in rows(&d["earningsSurpriseTable"]["rows"]) {
            a.surprises.push(Surprise {
                quarter: jstr(&r["fiscalQtrEnd"]),
                reported: us_date(&jstr(&r["dateReported"])),
                eps: jnum(&r["eps"]),
                forecast: jnum(&r["consensusForecast"]),
                surprise_pct: jnum(&r["percentageSurprise"]),
            });
        }
    }
    if errs.len() == 2 {
        bail!("{}", errs[0]);
    }
    a.error = errs.join("; ");
    Ok(a)
}

// ------------------------------------------------------------------------------------------------ profile
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub symbol: String,
    pub name: String,
    pub description: String,
    pub sector: String,
    pub industry: String,
    pub region: String,
    pub website: String,
    pub exchange: String,
    pub market_cap: Option<f64>,
    pub target_1y: Option<f64>,
    pub prev_close: Option<f64>,
    pub high_52w: Option<f64>,
    pub low_52w: Option<f64>,
    pub dividend: Option<f64>,
    pub yield_pct: Option<f64>,
    pub ex_dividend: String,
    pub pay_date: String,
}

pub async fn profile(symbol: &str) -> anyhow::Result<Profile> {
    let t = ticker(symbol)?;
    let (p, s) = tokio::join!(
        get(format!("/api/company/{t}/company-profile"), 7 * 86400),
        get(format!("/api/quote/{t}/summary?assetclass=stocks"), 900)
    );
    let mut o = Profile { symbol: t.clone(), ..Default::default() };
    let ok_p = p.is_ok();
    if let Ok(d) = &p {
        o.name = jstr(&d["CompanyName"]["value"]);
        o.description = jstr(&d["CompanyDescription"]["value"]);
        o.sector = jstr(&d["Sector"]["value"]);
        o.industry = jstr(&d["Industry"]["value"]);
        o.region = jstr(&d["Region"]["value"]);
        o.website = jstr(&d["CompanyUrl"]["value"]);
    }
    match s {
        Ok(d) => {
            let v = &d["summaryData"];
            let val = |k: &str| jstr(&v[k]["value"]);
            o.exchange = val("Exchange");
            if o.sector.is_empty() {
                o.sector = val("Sector");
                o.industry = val("Industry");
            }
            o.market_cap = crate::num(&val("MarketCap"));
            o.target_1y = crate::num(&val("OneYrTarget"));
            o.prev_close = crate::num(&val("PreviousClose"));
            if let Some((h, l)) = val("FiftTwoWeekHighLow").split_once('/') {
                o.high_52w = crate::num(h);
                o.low_52w = crate::num(l);
            }
            o.dividend = crate::num(&val("AnnualizedDividend"));
            o.yield_pct = crate::num(&val("Yield"));
            o.ex_dividend = val("ExDividendDate");
            o.pay_date = val("DividendPaymentDate");
        }
        Err(e) if !ok_p => return Err(e),
        Err(_) => {}
    }
    if o.name.is_empty() {
        o.name = t;
    }
    Ok(o)
}

// ------------------------------------------------------------------------------------------------ corporate calendar
#[derive(Serialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct EarningsRow {
    pub date: String,
    pub symbol: String,
    pub name: String,
    /// before the open, after the close, or not given
    pub time: String,
    pub market_cap: Option<f64>,
    pub quarter: String,
    pub forecast: Option<f64>,
    pub estimates: Option<f64>,
    /// reported ones
    pub eps: Option<f64>,
    pub surprise_pct: Option<f64>,
    pub last_year_eps: Option<f64>,
}
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Split {
    pub symbol: String,
    pub name: String,
    pub ratio: String,
    pub date: String,
}
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Ipo {
    pub symbol: String,
    pub name: String,
    pub exchange: String,
    pub price: String,
    pub shares: Option<f64>,
    /// dollars
    pub value: Option<f64>,
    pub date: String,
    /// priced, upcoming, filed, withdrawn
    pub status: String,
}
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Corporate {
    pub upcoming: Vec<EarningsRow>,
    pub reported: Vec<EarningsRow>,
    pub splits: Vec<Split>,
    pub ipos: Vec<Ipo>,
    pub errors: Vec<String>,
}

pub fn earnings_rows(d: &Value, date: &str) -> Vec<EarningsRow> {
    rows(&d["rows"])
        .iter()
        .map(|r| EarningsRow {
            date: date.to_string(),
            symbol: jstr(&r["symbol"]),
            name: jstr(&r["name"]),
            time: match jstr(&r["time"]).as_str() {
                "time-pre-market" => "before open".into(),
                "time-after-hours" => "after close".into(),
                _ => String::new(),
            },
            market_cap: jnum(&r["marketCap"]),
            quarter: jstr(&r["fiscalQuarterEnding"]),
            forecast: jnum(&r["epsForecast"]),
            estimates: jnum(&r["noOfEsts"]),
            eps: jnum(&r["eps"]),
            surprise_pct: jnum(&r["surprise"]),
            last_year_eps: jnum(&r["lastYearEPS"]),
        })
        .filter(|e| !e.symbol.is_empty())
        .collect()
}

/// `n` weekdays from `from` going `step` days (1 forward, -1 back), `from` included when it is a weekday.
pub fn weekdays(from: NaiveDate, n: usize, step: i64) -> Vec<NaiveDate> {
    let mut out = vec![];
    let mut d = from;
    while out.len() < n {
        if !matches!(d.weekday(), Weekday::Sat | Weekday::Sun) {
            out.push(d);
        }
        d += Duration::days(step);
    }
    out
}

pub fn ipo_rows(d: &Value) -> Vec<Ipo> {
    let mut out = vec![];
    let tables = [("priced", &d["priced"]), ("upcoming", &d["upcoming"]["upcomingTable"]), ("filed", &d["filed"]), ("withdrawn", &d["withdrawn"])];
    for (status, t) in tables {
        for r in rows(&t["rows"]) {
            let date = ["pricedDate", "expectedPriceDate", "filedDate", "withdrawDate"].iter().map(|k| jstr(&r[*k])).find(|s| !s.is_empty()).unwrap_or_default();
            out.push(Ipo {
                symbol: jstr(&r["proposedTickerSymbol"]),
                name: jstr(&r["companyName"]),
                exchange: jstr(&r["proposedExchange"]),
                price: jstr(&r["proposedSharePrice"]),
                shares: jnum(&r["sharesOffered"]),
                value: jnum(&r["dollarValueOfSharesOffered"]),
                date: us_date(&date),
                status: status.into(),
            });
        }
    }
    out
}

pub async fn corporate() -> anyhow::Result<Corporate> {
    let today = Utc::now().date_naive();
    let mut c = Corporate::default();
    let ahead = weekdays(today, 5, 1);
    let back = weekdays(today - Duration::days(1), 5, -1);
    let cal = |d: NaiveDate| async move {
        let day = d.format("%Y-%m-%d").to_string();
        // the past does not change; today's and later days do
        let ttl = if d < Utc::now().date_naive() { 7 * 86400 } else { 1800 };
        get(&format!("/api/calendar/earnings?date={day}"), ttl).await.map(|v| earnings_rows(&v, &day))
    };
    let up = futures::future::join_all(ahead.into_iter().map(cal)).await;
    let past = futures::future::join_all(back.into_iter().map(cal)).await;
    for r in up {
        match r {
            Ok(v) => c.upcoming.extend(v),
            Err(e) => c.errors.push(format!("{e:#}")),
        }
    }
    for r in past {
        match r {
            Ok(v) => c.reported.extend(v.into_iter().filter(|e| e.eps.is_some())),
            Err(e) => c.errors.push(format!("{e:#}")),
        }
    }
    match get(&format!("/api/calendar/splits?date={}", today.format("%Y-%m-%d")), 6 * 3600).await {
        Ok(d) => {
            for r in rows(&d["rows"]) {
                c.splits.push(Split { symbol: jstr(&r["symbol"]), name: jstr(&r["name"]), ratio: jstr(&r["ratio"]), date: us_date(&jstr(&r["executionDate"])) });
            }
        }
        Err(e) => c.errors.push(format!("{e:#}")),
    }
    let next = (today.with_day(1).unwrap_or(today) + Duration::days(32)).with_day(1).unwrap_or(today);
    for m in [today, next] {
        match get(&format!("/api/ipo/calendar?date={}", m.format("%Y-%m")), 6 * 3600).await {
            Ok(d) => c.ipos.extend(ipo_rows(&d)),
            Err(e) => c.errors.push(format!("{e:#}")),
        }
    }
    // the same deal can be listed twice (this month's and next month's answers)
    let mut seen = std::collections::HashSet::new();
    c.ipos.retain(|i| seen.insert((i.symbol.clone(), i.name.clone(), i.status.clone())));
    c.errors.dedup();
    if c.upcoming.is_empty() && c.reported.is_empty() && c.splits.is_empty() && c.ipos.is_empty() {
        if let Some(e) = c.errors.first() {
            bail!("{e}");
        }
    }
    Ok(c)
}

// ------------------------------------------------------------------------------------------------ movers
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Mover {
    pub symbol: String,
    pub name: String,
    pub price: Option<f64>,
    pub change: Option<f64>,
    /// % change (gainers, losers)
    pub change_pct: Option<f64>,
    /// shares (most active by volume) or dollars (by dollar volume)
    pub volume: Option<f64>,
}
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Movers {
    pub as_of: String,
    pub active: Vec<Mover>,
    pub active_dollars: Vec<Mover>,
    pub gainers: Vec<Mover>,
    pub losers: Vec<Mover>,
}

pub fn parse_movers(d: &Value) -> Movers {
    let s = &d["STOCKS"];
    let list = |k: &str, pct: bool| -> Vec<Mover> {
        rows(&s[k]["table"]["rows"])
            .iter()
            .map(|r| {
                let ch = jnum(&r["change"]);
                let (price, change) = (jnum(&r["lastSalePrice"]), jnum(&r["lastSaleChange"]));
                // the share-volume list gives the volume where the others give the % change: derived from the price
                let derived = match (price, change) {
                    (Some(p), Some(c)) if p - c > 0.0 => Some(c / (p - c) * 100.0),
                    _ => None,
                };
                Mover {
                    symbol: jstr(&r["symbol"]),
                    name: jstr(&r["name"]),
                    price,
                    change,
                    change_pct: if pct { ch } else { derived },
                    volume: if pct { None } else { ch },
                }
            })
            .collect()
    };
    Movers {
        as_of: jstr(&s["MostAdvanced"]["dataAsOf"]).trim_start_matches("Data as of ").to_string(),
        active: list("MostActiveByShareVolume", false),
        active_dollars: list("MostActiveByDollarVolume", true),
        gainers: list("MostAdvanced", true),
        losers: list("MostDeclined", true),
    }
}

pub async fn movers() -> anyhow::Result<Movers> {
    let d = get("/api/marketmovers?assetclass=stocks", 300).await?;
    Ok(parse_movers(&d))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tickers() {
        assert_eq!(ticker("US:aapl").unwrap(), "AAPL");
        assert_eq!(ticker("BRK.B").unwrap(), "BRK.B");
        assert!(ticker("A B").is_err());
        assert!(ticker("").is_err());
    }

    #[test]
    fn holdings_and_insiders() {
        let h = json!({
            "ownershipSummary": {"SharesOutstandingPCT": {"value": "76.83%"}, "ShareoutstandingTotal": {"value": "14,532"}, "TotalHoldingsValue": {"value": "$3,901,947"}},
            "activePositions": {"rows": [{"positions": "Increased Positions", "holders": "2,693", "shares": "278,146,591"}]},
            "newSoldOutPositions": {"rows": [{"positions": "New Positions", "holders": "182", "shares": "41,070,314"}]},
            "holdingsTransactions": {"totalRecords": "6528", "table": {"rows": [{"ownerName": "Vanguard Group Inc", "date": "12/31/2025", "sharesHeld": "1,426,283,914", "sharesChange": "26,856,752", "sharesChangePCT": "1.919%", "marketValue": "$498,429,177"}]}}
        });
        let mut o = Ownership::default();
        parse_holdings(&h, &mut o);
        assert_eq!(o.institutional_pct, Some(76.83));
        assert_eq!(o.holders_count, Some(6528.0));
        assert_eq!(o.positions.len(), 2);
        assert_eq!(o.holders[0].date, "2025-12-31");
        assert_eq!(o.holders[0].value, Some(498_429_177_000.0));
        let i = json!({
            "numberOfTrades": {"rows": [{"insiderTrade": "Number of Sells", "months3": "29", "months12": "52"}]},
            "transactionTable": {"table": {"rows": [{"insider": "KHAN SABIH", "relation": "Officer", "lastDate": "11/27/2026", "transactionType": "Sell", "ownType": "Direct", "sharesTraded": "55,000", "lastPrice": "$356.26", "sharesHeld": "1,010,919"}]}}
        });
        parse_insiders(&i, &mut o);
        assert_eq!(o.insider_counts[0].m12, Some(52.0));
        assert_eq!(o.insider_trades[0].price, Some(356.26));
        assert_eq!(o.insider_trades[0].date, "2026-11-27");
    }

    #[test]
    fn earnings_and_ipos() {
        let e = json!({"rows": [
            {"eps": "$2.95", "surprise": "0.34", "time": "time-pre-market", "symbol": "RY", "name": "Royal Bank", "marketCap": "$260,415,111,000", "fiscalQuarterEnding": "Oct/2026", "epsForecast": "$2.94", "noOfEsts": "4"},
            {"time": "time-after-hours", "symbol": "COST", "name": "Costco", "marketCap": "$489,675,653,000", "epsForecast": "$4.90", "lastYearEPS": "$4.34"}
        ]});
        let r = earnings_rows(&e, "2026-12-03");
        assert_eq!(r[0].eps, Some(2.95));
        assert_eq!(r[0].time, "before open");
        assert_eq!(r[1].eps, None);
        assert_eq!(r[1].last_year_eps, Some(4.34));
        let i = json!({"priced": {"rows": [{"proposedTickerSymbol": "RACV", "companyName": "Research Alliance", "proposedExchange": "NASDAQ Capital", "proposedSharePrice": "10.00", "sharesOffered": "6,200,000", "pricedDate": "12/02/2026", "dollarValueOfSharesOffered": "$62,000,000"}]}, "upcoming": {"upcomingTable": {"rows": null}}, "filed": {"rows": [{"proposedTickerSymbol": "FFM", "companyName": "Fairmount", "filedDate": "12/02/2026", "dollarValueOfSharesOffered": "$75,000,000.00"}]}});
        let p = ipo_rows(&i);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].date, "2026-12-02");
        assert_eq!(p[1].status, "filed");
        assert_eq!(p[1].value, Some(75_000_000.0));
    }

    #[test]
    fn weekdays_skip_weekends() {
        let fri = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        let d = weekdays(fri, 3, 1);
        assert_eq!(d.iter().map(|d| d.day()).collect::<Vec<_>>(), vec![4, 7, 8]);
        let back = weekdays(NaiveDate::from_ymd_opt(2026, 12, 6).unwrap(), 2, -1);
        assert_eq!(back.iter().map(|d| d.day()).collect::<Vec<_>>(), vec![4, 3]);
    }

    #[test]
    fn movers_parse() {
        let d = json!({"STOCKS": {"MostAdvanced": {"dataAsOf": "Data as of Dec 7, 2026 8:32 PM ET", "table": {"rows": [{"symbol": "AGXI", "name": "Ace", "lastSalePrice": "$130", "lastSaleChange": "+108.3", "change": "+499.0783%"}]}},
            "MostActiveByShareVolume": {"table": {"rows": [{"symbol": "ZCMD", "name": "Z", "lastSalePrice": "$0.0508", "lastSaleChange": "-0.0412", "change": "425,839,832.433808"}]}}}});
        let m = parse_movers(&d);
        assert_eq!(m.as_of, "Dec 7, 2026 8:32 PM ET");
        assert_eq!(m.gainers[0].change_pct, Some(499.0783));
        assert_eq!(m.active[0].volume.map(|v| v.round()), Some(425_839_832.0));
        assert_eq!(m.active[0].change, Some(-0.0412));
    }
}
