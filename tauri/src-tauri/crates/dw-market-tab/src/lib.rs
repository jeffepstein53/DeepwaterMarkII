//! Services of the "market-tab" domain (ported from the Qt app's src/analytics and src/seasonality):
//! - [`indicators`]: SMA, EMA, Wilder RSI / ATR, ROC, realised volatility, percentile rank, fractal swings.
//! - [`liquidity`]: liquidity pools (BSL / SSL), sweeps, reversals, stop-run likelihood, session extremes.
//! - [`technical`]: the Technical Heatmap's reads (trend, momentum, volatility, volume, structure, liquidity, radar) and
//!   the scanner over the 127-instrument catalogue.
//! - [`seasonality`]: calendar-slot seasonality (year paths, average path, period statistics).
//! - [`trend`]: the trend bias (volatility-scaled returns over three horizons) of the Bias widgets.
//!
//! RPC methods: see `register` (typed wrappers in ui/api/analytics.ts and ui/api/seasonality.ts).
pub mod indicators;
pub mod liquidity;
pub mod seasonality;
pub mod technical;
pub mod seasonbias;
pub mod tot;
pub mod trend;
#[cfg(test)]
mod tests;

use dw_core::Registry;
use indicators::Bar;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
struct Symbol {
    symbol: String,
}
#[derive(Deserialize, Clone, Copy)]
struct BarIn {
    t: i64,
    o: f64,
    h: f64,
    l: f64,
    c: f64,
    #[serde(default)]
    v: f64,
}
impl From<BarIn> for Bar {
    fn from(b: BarIn) -> Bar {
        Bar { t: b.t, o: b.o, h: b.h, l: b.l, c: b.c, v: b.v }
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Analyze {
    symbol: String,
    #[serde(default = "d1")]
    interval: String,
    #[serde(default = "y1")]
    range: String,
    #[serde(default)]
    params: liquidity::PoolParams,
}
fn d1() -> String {
    "1h".into()
}
fn y1() -> String {
    "1mo".into()
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BarsArgs {
    bars: Vec<BarIn>,
    #[serde(default)]
    params: liquidity::PoolParams,
    #[serde(default)]
    today: Option<chrono::NaiveDate>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SeasonArgs {
    symbol: String,
    #[serde(default = "ten")]
    years: usize,
}
fn ten() -> usize {
    10
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StatsArgs {
    symbol: String,
    #[serde(default = "ten")]
    years: usize,
    #[serde(default)]
    a: usize,
    #[serde(default = "last_slot")]
    b: usize,
    #[serde(default)]
    exclude_outliers: bool,
}
fn last_slot() -> usize {
    seasonality::SLOTS - 1
}

fn to_bars(b: Vec<BarIn>) -> Vec<Bar> {
    b.into_iter().map(Bar::from).collect()
}

pub fn register(r: &mut Registry) {
    // ---------------------------------------------------------------- technical scanner
    r.method("technical.start", |_: Value| async {
        technical::start();
        Ok(())
    });
    // the background daemon: a whole scan, waited for (its snapshot is what the app opens on)
    r.method("technical.run", |_: Value| async {
        technical::run().await;
        Ok(())
    });
    // ---------------------------------------------------------------- trend bias (Bias widgets)
    r.method("bias.tot", |a: Value| async move { Ok(tot::state(a["force"].as_bool().unwrap_or(false))) });
    r.method("bias.seasonality", |a: Value| async move { Ok(seasonbias::state(a["force"].as_bool().unwrap_or(false))) });
    r.method("bias.trend", |a: Value| async move { Ok(trend::state(a["force"].as_bool().unwrap_or(false))) });
    r.method("technical.state", |_: Value| async { Ok(technical::state_shown()) });
    r.method("technical.read", |a: Symbol| async move { Ok(technical::read_one(&a.symbol).await) });
    r.method("technical.volumeSources", |a: Symbol| async move { Ok(technical::volume_sources(&a.symbol)) });
    r.method("technical.proxies", |_: Value| async { Ok(technical::proxy_tickers()) });

    // ---------------------------------------------------------------- liquidity
    r.method("liquidity.analyze", |a: Analyze| async move {
        let s = dw_market::candles::candles(&a.symbol, &a.interval, &a.range, None).await;
        let (bars, p) = (s.bars.clone(), a.params);
        let intraday = a.interval.ends_with('m') && a.interval != "1mo" && a.interval != "3mo" || a.interval == "1h" || a.interval == "60m";
        let out = tokio::task::spawn_blocking(move || {
            let pools = liquidity::find_pools(&bars, &p);
            let atr = indicators::last(&indicators::atr(&bars, p.atr_period));
            let last = bars.last().map(|b| b.c).unwrap_or(f64::NAN);
            let sr = liquidity::stop_run(&pools, last, atr);
            let sessions = intraday.then(|| liquidity::session_extremes(&bars, chrono::Utc::now().date_naive()));
            json!({ "pools": pools, "stopRun": sr, "atr": atr.is_finite().then_some(atr), "last": last.is_finite().then_some(last), "sessions": sessions })
        })
        .await?;
        let mut o = out;
        o["series"] = serde_json::to_value(&s)?;
        Ok(o)
    });
    r.method("liquidity.pools", |a: BarsArgs| async move {
        let b = to_bars(a.bars);
        Ok(tokio::task::spawn_blocking(move || liquidity::find_pools(&b, &a.params)).await?)
    });
    r.method("liquidity.sessions", |a: BarsArgs| async move {
        let b = to_bars(a.bars);
        let today = a.today.unwrap_or_else(|| chrono::Utc::now().date_naive());
        Ok(liquidity::session_extremes(&b, today))
    });
    r.method("liquidity.read", |a: BarsArgs| async move {
        let b = to_bars(a.bars);
        Ok(liquidity::liquidity_read(&b, 3))
    });

    // ---------------------------------------------------------------- seasonality
    r.method("seasonality.history", |a: SeasonArgs| async move {
        let (closes, error, stale) = seasonality::load_history(&a.symbol, a.years).await;
        Ok(json!({ "closes": closes, "error": error, "stale": stale }))
    });
    r.method("seasonality.paths", |a: SeasonArgs| async move { Ok(seasonality::paths(&a.symbol, a.years).await) });
    r.method("seasonality.stats", |a: StatsArgs| async move {
        Ok(seasonality::stats(&a.symbol, a.years, seasonality::Period::custom(a.a, a.b), a.exclude_outliers).await)
    });
}
