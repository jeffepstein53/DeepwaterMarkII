//! Markets shared by every page: the instrument catalogue, live quotes (QuoteHub) and candles.
pub mod candles;
pub mod instruments;
pub mod quotes;

use dw_core::{Access, Registry, Source};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SubscribeArgs {
    owner: String,
    symbols: Vec<String>,
    #[serde(default = "yes")]
    active: bool,
    #[serde(default)]
    urgent: bool,
}
fn yes() -> bool {
    true
}
#[derive(Deserialize)]
struct OwnerActive {
    owner: String,
    active: bool,
}
#[derive(Deserialize)]
struct Owner {
    owner: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Symbols {
    symbols: Vec<String>,
    #[serde(default)]
    max_age_ms: Option<i64>,
}
#[derive(Deserialize)]
struct DailyArgs {
    symbols: Vec<String>,
    range: Option<String>,
}
#[derive(Deserialize)]
struct CandleArgs {
    symbol: String,
    interval: String,
    range: String,
    ttl: Option<u64>,
}
#[derive(Deserialize)]
struct BetweenArgs {
    symbol: String,
    interval: String,
    from: i64,
    to: i64,
}

pub fn register(r: &mut Registry) {
    r.source(Source {
        id: "yahoo".into(),
        publisher: "Yahoo Finance".into(),
        hosts: vec!["query1.finance.yahoo.com".into(), "query2.finance.yahoo.com".into()],
        access: Access::Keyless,
        pace_ms: 350,
        data: "Quotes (spark), candles (chart) for FX, indices, futures, stocks, crypto".into(),
        terms: "Public endpoints without key, personal non-commercial display; data delayed for some exchanges".into(),
        pages: [
            "market/markets-watch", "global/overview", "global/session-recap", "news/news-feed", "news/squawk", "economy/rates",
            "market/seasonality", "market/technical-heatmap", "market/liquidity", "positioning/risk-sentiment", "positioning/cot",
            "positioning/retail-sentiment", "positioning/bank-positioning", "account/track-record", "account/risk-calculator",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect(),
        ..Default::default()
    });
    r.on_start(quotes::start);

    r.method("market.instruments", |_: Value| async { Ok(instruments::instruments()) });
    r.method("quotes.subscribe", |a: SubscribeArgs| async move { Ok(quotes::subscribe(&a.owner, &a.symbols, a.active, a.urgent).await) });
    r.method("quotes.setActive", |a: OwnerActive| async move {
        quotes::set_active(&a.owner, a.active).await;
        Ok(())
    });
    r.method("quotes.unsubscribe", |a: Owner| async move {
        quotes::unsubscribe(&a.owner);
        Ok(())
    });
    r.method("quotes.get", |a: Symbols| async move { Ok(quotes::quotes_now(&a.symbols).await) });
    r.method("quotes.refreshStale", |a: Symbols| async move { Ok(quotes::refresh_stale(&a.symbols, a.max_age_ms.unwrap_or(60_000)).await) });
    r.method("quotes.dailyCloses", |a: DailyArgs| async move { Ok(quotes::daily_closes(&a.symbols, a.range.as_deref().unwrap_or("3mo")).await) });
    r.method("candles.get", |a: CandleArgs| async move { Ok(candles::candles(&a.symbol, &a.interval, &a.range, a.ttl).await) });
    r.method("candles.between", |a: BetweenArgs| async move { Ok(candles::candles_between(&a.symbol, &a.interval, a.from, a.to).await) });
}
