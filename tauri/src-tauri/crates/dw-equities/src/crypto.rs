//! Crypto sentiment: the crypto Fear & Greed index and the whole market's value.
//!
//!   fear & greed   Alternative.me's index (0 extreme fear … 100 extreme greed) from volatility, momentum, volume,
//!                  social media, dominance and trends, daily since February 2018; kept an hour
//!   global         CoinGecko's total market value of every coin, its 24-hour change, bitcoin's and ether's shares;
//!                  CoinGecko gives no keyless history of the total, so each day's first reading is kept in
//!                  `<cache>/equities/crypto-global.json` and the history grows from the first use
//!   bitcoin        bitcoin's own market value over the last year (CoinGecko, daily)
//!   coins          the 60 largest coins (CoinGecko), for the altcoin season index the widget computes from Binance's
//!                  daily candles (stablecoins and wrapped coins left out there)
//!
//! Method `cryptosentiment.get`.
use dw_core::{net, sources, Registry};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::OnceLock;

pub const FNG_SOURCE: &str = "alternative-me";
pub const CG_SOURCE: &str = "coingecko";
const FNG_URL: &str = "https://api.alternative.me/fng/?limit=0&format=json";
const CG: &str = "https://api.coingecko.com/api/v3";

pub fn register(r: &mut Registry) {
    r.source(sources::Source {
        id: FNG_SOURCE.into(),
        publisher: "Alternative.me (Crypto Fear & Greed Index)".into(),
        hosts: vec!["api.alternative.me".into()],
        access: sources::Access::Keyless,
        pace_ms: 2000,
        data: "The crypto Fear & Greed index, daily since 2018".into(),
        terms: "Free public API; Alternative.me asks that the index be credited to it next to the data; read at most hourly".into(),
        pages: vec!["widgets/useconomy".into()],
        ..Default::default()
    });
    r.source(sources::Source {
        id: CG_SOURCE.into(),
        publisher: "CoinGecko (public API)".into(),
        hosts: vec!["api.coingecko.com".into()],
        access: sources::Access::Keyless,
        pace_ms: 6000,
        data: "Total crypto market value and bitcoin's share, bitcoin's market value over a year, the 60 largest coins".into(),
        terms: "Keyless public API (about 10 calls a minute), attribution \"Data provided by CoinGecko\"; read at most every 15 minutes".into(),
        pages: vec!["widgets/useconomy".into()],
        ..Default::default()
    });
    r.method("cryptosentiment.get", |_: Value| async move { get().await });
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Global {
    /// dollars
    pub total_cap: Option<f64>,
    pub total_volume: Option<f64>,
    pub change_24h_pct: Option<f64>,
    pub btc_dominance: Option<f64>,
    pub eth_dominance: Option<f64>,
}
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Coin {
    pub symbol: String,
    pub name: String,
    pub cap: Option<f64>,
}
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Sentiment {
    /// [unix s, value] oldest first
    pub fng: Vec<(i64, f64)>,
    pub fng_class: String,
    pub global: Global,
    /// [date, total cap, btc dominance] kept by Deepwater since its first reading
    pub snapshots: Vec<(String, f64, f64)>,
    /// [unix ms, bitcoin market cap]
    pub btc_cap: Vec<(i64, f64)>,
    pub coins: Vec<Coin>,
    pub errors: Vec<String>,
}

pub fn parse_fng(v: &Value) -> (Vec<(i64, f64)>, String) {
    let rows = v["data"].as_array().cloned().unwrap_or_default();
    let class = rows.first().and_then(|r| r["value_classification"].as_str()).unwrap_or("").to_string();
    let mut out: Vec<(i64, f64)> = rows
        .iter()
        .filter_map(|r| Some((r["timestamp"].as_str()?.parse().ok()?, r["value"].as_str()?.parse().ok()?)))
        .collect();
    out.sort_by_key(|x| x.0);
    (out, class)
}

pub fn parse_global(v: &Value) -> Global {
    let d = &v["data"];
    Global {
        total_cap: d["total_market_cap"]["usd"].as_f64(),
        total_volume: d["total_volume"]["usd"].as_f64(),
        change_24h_pct: d["market_cap_change_percentage_24h_usd"].as_f64(),
        btc_dominance: d["market_cap_percentage"]["btc"].as_f64(),
        eth_dominance: d["market_cap_percentage"]["eth"].as_f64(),
    }
}

#[derive(Serialize, Deserialize, Default)]
struct Store {
    /// date → (total cap, btc dominance)
    days: BTreeMap<String, (f64, f64)>,
}

fn store_path() -> std::path::PathBuf {
    dw_core::paths::cache("equities").join("crypto-global.json")
}

fn store() -> &'static Mutex<Option<Store>> {
    static S: OnceLock<Mutex<Option<Store>>> = OnceLock::new();
    S.get_or_init(Default::default)
}

fn remember(g: &Global) -> Vec<(String, f64, f64)> {
    let mut lock = store().lock();
    let s = lock.get_or_insert_with(|| std::fs::read(store_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default());
    if let (Some(c), Some(d)) = (g.total_cap, g.btc_dominance) {
        let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
        if let std::collections::btree_map::Entry::Vacant(e) = s.days.entry(today) {
            e.insert((c, d));
            if let Ok(b) = serde_json::to_vec(&*s) {
                let _ = dw_core::paths::write_atomic(&store_path(), &b);
            }
        }
    }
    s.days.iter().map(|(k, v)| (k.clone(), v.0, v.1)).collect()
}

async fn json(url: &str, ttl: u64, what: &str) -> Result<Value, String> {
    let rep = net::fetch(net::Request::get(url).ttl(ttl).timeout_ms(20_000)).await;
    if !rep.ok() {
        return Err(format!("{what}: {}", rep.describe()));
    }
    rep.json::<Value>().map_err(|e| format!("{what}: {e}"))
}

pub async fn get() -> anyhow::Result<Sentiment> {
    let mut s = Sentiment::default();
    if !sources::is_disabled(FNG_SOURCE) {
        match json(FNG_URL, 3600, "Alternative.me").await {
            Ok(v) => (s.fng, s.fng_class) = parse_fng(&v),
            Err(e) => s.errors.push(e),
        }
    }
    if !sources::is_disabled(CG_SOURCE) {
        let (gu, bu, cu) = (
            format!("{CG}/global"),
            format!("{CG}/coins/bitcoin/market_chart?vs_currency=usd&days=365&interval=daily"),
            format!("{CG}/coins/markets?vs_currency=usd&order=market_cap_desc&per_page=60&page=1"),
        );
        let (g, b, c) = tokio::join!(json(&gu, 900, "CoinGecko"), json(&bu, 6 * 3600, "CoinGecko"), json(&cu, 6 * 3600, "CoinGecko"));
        match g {
            Ok(v) => {
                s.global = parse_global(&v);
                s.snapshots = remember(&s.global);
            }
            Err(e) => s.errors.push(e),
        }
        match b {
            Ok(v) => s.btc_cap = v["market_caps"].as_array().map(|a| a.iter().filter_map(|p| Some((p[0].as_f64()? as i64, p[1].as_f64()?))).collect()).unwrap_or_default(),
            Err(e) => s.errors.push(e),
        }
        match c {
            Ok(v) => {
                s.coins = v
                    .as_array()
                    .map(|a| a.iter().map(|c| Coin { symbol: c["symbol"].as_str().unwrap_or("").to_uppercase(), name: c["name"].as_str().unwrap_or("").into(), cap: c["market_cap"].as_f64() }).collect())
                    .unwrap_or_default()
            }
            Err(e) => s.errors.push(e),
        }
    }
    s.errors.dedup();
    if s.fng.is_empty() && s.global.total_cap.is_none() && !s.errors.is_empty() {
        anyhow::bail!("{}", s.errors.join("; "));
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn fng_and_global() {
        let v = json!({"data": [{"value": "7", "value_classification": "Extreme Fear", "timestamp": "1796688000"}, {"value": "6", "value_classification": "Extreme Fear", "timestamp": "1796601600"}]});
        let (f, c) = parse_fng(&v);
        assert_eq!(c, "Extreme Fear");
        assert_eq!(f, vec![(1796601600, 6.0), (1796688000, 7.0)]);
        let g = parse_global(&json!({"data": {"total_market_cap": {"usd": 2.4e12}, "market_cap_percentage": {"btc": 56.1, "eth": 9.2}, "market_cap_change_percentage_24h_usd": -1.5}}));
        assert_eq!(g.total_cap, Some(2.4e12));
        assert_eq!(g.btc_dominance, Some(56.1));
        assert_eq!(g.change_24h_pct, Some(-1.5));
    }
}
