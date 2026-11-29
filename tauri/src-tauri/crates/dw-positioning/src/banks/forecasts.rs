//! Banks' published forecasts per market and quarter, and the bias Deepwater derives from them (port of the Qt app's
//! src/banks/Forecasts).
//!
//! A "call" is NOT a bank's own trade recommendation: Deepwater compares the bank's forecast for the nearest quarter end
//! with the current spot price (QuoteHub) and labels it LONG (forecast above spot by more than the class threshold),
//! SHORT (below) or RANGE (within). Rates are read as bond calls: a forecast yield lower than today's yield is LONG.
use chrono::{Datelike, Months, NaiveDate, Utc};
use dw_core::i18n::{fill, tr};
use dw_core::net;
use parking_lot::Mutex;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AssetClass {
    FX,
    AsiaEmFx,
    Commodities,
    Indices,
    Rates,
    Crypto,
}
pub const CLASSES: [AssetClass; 6] = [AssetClass::FX, AssetClass::AsiaEmFx, AssetClass::Commodities, AssetClass::Indices, AssetClass::Rates, AssetClass::Crypto];

pub fn class_name(c: AssetClass) -> String {
    tr("banks", match c {
        AssetClass::FX => "FX",
        AssetClass::AsiaEmFx => "ASIA & EM FX",
        AssetClass::Commodities => "COMMODITIES",
        AssetClass::Indices => "INDICES",
        AssetClass::Rates => "RATES",
        AssetClass::Crypto => "CRYPTO",
    })
}
pub fn class_subtitle(c: AssetClass) -> String {
    tr("banks", match c {
        AssetClass::FX => "G10 MAJORS, CROSSES & THE DOLLAR",
        AssetClass::AsiaEmFx => "ASIA, SCANDIES, CEE, LATAM",
        AssetClass::Commodities => "METALS, ENERGY",
        AssetClass::Indices => "US, EUROPE, ASIA",
        AssetClass::Rates => "GOVERNMENT BOND YIELDS",
        AssetClass::Crypto => "MAJORS",
    })
}
/// % move (yield points for rates) that separates LONG/SHORT from RANGE.
pub fn class_threshold(c: AssetClass) -> f64 {
    match c {
        AssetClass::FX => 1.0,
        AssetClass::AsiaEmFx => 1.5,
        AssetClass::Commodities => 3.0,
        AssetClass::Indices => 3.0,
        AssetClass::Rates => 0.15,
        AssetClass::Crypto => 5.0,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Quarter {
    pub year: i32,
    pub q: u32,
}
impl Quarter {
    pub fn valid(&self) -> bool {
        self.year > 0 && (1..=4).contains(&self.q)
    }
    /// Last day of the quarter.
    pub fn end(&self) -> Option<NaiveDate> {
        if !self.valid() {
            return None;
        }
        NaiveDate::from_ymd_opt(self.year, self.q * 3, 1)?.checked_add_months(Months::new(1))?.pred_opt()
    }
    /// "Q4 '26"
    pub fn label(&self) -> String {
        if !self.valid() {
            return String::new();
        }
        fill(&tr("banks", "Q%1 '%2"), &[&self.q.to_string(), &format!("{:02}", self.year % 100)])
    }
    pub fn of(d: NaiveDate) -> Quarter {
        Quarter { year: d.year(), q: (d.month() - 1) / 3 + 1 }
    }
    /// "4Q26", "4Q26F", "Q4 '26"
    pub fn parse(s: &str) -> Quarter {
        static RE: OnceLock<(Regex, Regex)> = OnceLock::new();
        let (a, b) = RE.get_or_init(|| (Regex::new(r"^\s*([1-4])Q(\d{2})F?\s*$").unwrap(), Regex::new(r"^\s*Q([1-4])\s*'?(\d{2})\s*$").unwrap()));
        if let Some(m) = a.captures(s) {
            return Quarter { year: 2000 + m[2].parse::<i32>().unwrap(), q: m[1].parse().unwrap() };
        }
        if let Some(m) = b.captures(s) {
            return Quarter { year: 2000 + m[2].parse::<i32>().unwrap(), q: m[1].parse().unwrap() };
        }
        Quarter::default()
    }
    fn next(self) -> Quarter {
        if self.q == 4 { Quarter { year: self.year + 1, q: 1 } } else { Quarter { year: self.year, q: self.q + 1 } }
    }
    /// The overlay's columns: the current quarter and the next n-2, plus Q4 two years ahead.
    pub fn upcoming(n: usize, today: NaiveDate) -> Vec<Quarter> {
        let mut out = vec![];
        let mut q = Quarter::of(today);
        for _ in 0..n.saturating_sub(1).max(1) {
            out.push(q);
            q = q.next();
        }
        out.push(Quarter { year: Quarter::of(today).year + 2, q: 4 });
        out
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Market {
    /// "EURUSD", "XAUUSD", "US10Y", "COPPER"
    pub id: String,
    /// English display ("EUR/USD", "Gold"); `name` is translated.
    pub display: String,
    pub cls: AssetClass,
    /// Symbol for QuoteHub / candles (app symbol or Yahoo ticker), empty if none.
    pub spot: String,
    /// Multiply the spot quote to get the forecast unit (copper $/lb → $/t).
    pub spot_to_forecast: f64,
    /// "$/oz", "%", empty for FX.
    pub unit: String,
    pub decimals: u32,
}

fn build_markets() -> Vec<Market> {
    use AssetClass::*;
    let fx = |id: &str, c: AssetClass, spot: &str, dec: u32| Market {
        id: id.into(),
        display: format!("{}/{}", &id[..3], &id[3..]),
        cls: c,
        spot: spot.into(),
        spot_to_forecast: 1.0,
        unit: String::new(),
        decimals: dec,
    };
    let o = |id: &str, d: &str, c: AssetClass, spot: &str, k: f64, unit: &str, dec: u32| Market {
        id: id.into(),
        display: d.into(),
        cls: c,
        spot: spot.into(),
        spot_to_forecast: k,
        unit: unit.into(),
        decimals: dec,
    };
    vec![
        fx("EURUSD", FX, "EURUSD", 4), fx("USDJPY", FX, "USDJPY", 2), fx("GBPUSD", FX, "GBPUSD", 4),
        fx("AUDUSD", FX, "AUDUSD", 4), fx("NZDUSD", FX, "NZDUSD", 4), fx("USDCAD", FX, "USDCAD", 4),
        fx("USDCHF", FX, "USDCHF", 4), fx("EURGBP", FX, "EURGBP", 4), fx("EURJPY", FX, "EURJPY", 2),
        fx("EURCHF", FX, "EURCHF", 4), fx("EURDKK", FX, "EURDKK=X", 4),
        fx("EURSEK", AsiaEmFx, "EURSEK", 4), fx("EURNOK", AsiaEmFx, "EURNOK", 4), fx("EURPLN", AsiaEmFx, "EURPLN", 4),
        fx("EURHUF", AsiaEmFx, "EURHUF=X", 2), fx("EURCZK", AsiaEmFx, "EURCZK=X", 3), fx("EURRON", AsiaEmFx, "EURRON=X", 4),
        fx("USDTRY", AsiaEmFx, "USDTRY", 3), fx("USDZAR", AsiaEmFx, "USDZAR", 3), fx("USDILS", AsiaEmFx, "USDILS=X", 4),
        fx("USDMXN", AsiaEmFx, "USDMXN", 3), fx("USDBRL", AsiaEmFx, "USDBRL", 3), fx("USDCLP", AsiaEmFx, "USDCLP=X", 1),
        fx("USDCNY", AsiaEmFx, "USDCNY=X", 4), fx("USDINR", AsiaEmFx, "USDINR", 2), fx("USDIDR", AsiaEmFx, "USDIDR=X", 0),
        fx("USDKRW", AsiaEmFx, "USDKRW=X", 1), fx("USDPHP", AsiaEmFx, "USDPHP=X", 2), fx("USDSGD", AsiaEmFx, "USDSGD", 4),
        fx("USDTWD", AsiaEmFx, "USDTWD=X", 3), fx("USDTHB", AsiaEmFx, "USDTHB=X", 2), fx("USDMYR", AsiaEmFx, "USDMYR=X", 4),
        o("XAUUSD", "Gold", Commodities, "XAUUSD", 1.0, "$/oz", 0),
        o("XAGUSD", "Silver", Commodities, "XAGUSD", 1.0, "$/oz", 2),
        o("COPPER", "Copper", Commodities, "COPPER", 2204.62262, "$/t", 0),
        o("ALUMINIUM", "Aluminium", Commodities, "ALI=F", 1.0, "$/t", 0),
        o("BRENT", "Brent", Commodities, "BRENT", 1.0, "$/bbl", 1),
        o("WTI", "WTI", Commodities, "WTI", 1.0, "$/bbl", 1),
        o("TTF", "Dutch TTF gas", Commodities, "TTF=F", 1.0, "EUR/MWh", 1),
        o("SPX", "S&P 500", Indices, "SPX", 1.0, "", 0), o("NDX", "Nasdaq 100", Indices, "NDX", 1.0, "", 0),
        o("DOW", "Dow Jones", Indices, "DOW", 1.0, "", 0), o("STOXX50", "Euro Stoxx 50", Indices, "STOXX50", 1.0, "", 0),
        o("DAX", "DAX", Indices, "DAX", 1.0, "", 0), o("FTSE", "FTSE 100", Indices, "FTSE", 1.0, "", 0),
        o("NIKKEI", "Nikkei 225", Indices, "NIKKEI", 1.0, "", 0), o("HSI", "Hang Seng", Indices, "HSI", 1.0, "", 0),
        o("US5Y", "UST 5Y", Rates, "US5Y", 1.0, "%", 2), o("US10Y", "UST 10Y", Rates, "US10Y", 1.0, "%", 2),
        o("US30Y", "UST 30Y", Rates, "US30Y", 1.0, "%", 2),
        o("BTCUSD", "Bitcoin", Crypto, "BTCUSD", 1.0, "", 0), o("ETHUSD", "Ether", Crypto, "ETHUSD", 1.0, "", 0),
        o("SOLUSD", "Solana", Crypto, "SOLUSD", 1.0, "", 2),
    ]
}
pub fn markets() -> &'static [Market] {
    static M: OnceLock<Vec<Market>> = OnceLock::new();
    M.get_or_init(build_markets)
}
pub fn market(id: &str) -> Option<&'static Market> {
    markets().iter().find(|m| m.id == id)
}
pub fn markets_of(c: AssetClass) -> Vec<&'static Market> {
    markets().iter().filter(|m| m.cls == c).collect()
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Forecast {
    pub bank_id: String,
    pub market_id: String,
    pub quarter: Quarter,
    pub value: f64,
    /// Quarterly average (commodities at ING) rather than end of period.
    pub average: bool,
    /// "Last updated" of the bank's table.
    pub revised: Option<NaiveDate>,
    /// URL of the table.
    pub source: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Bias {
    #[serde(rename = "LONG")]
    Long,
    #[serde(rename = "SHORT")]
    Short,
    #[serde(rename = "RANGE")]
    Range,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Call {
    pub bank_id: String,
    pub market_id: String,
    pub bias: Bias,
    pub horizon: Quarter,
    pub forecast: f64,
    pub spot: f64,
    /// % (or yield points for rates) from spot to forecast.
    pub change: f64,
    pub revised: Option<NaiveDate>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassSummary {
    pub longs: usize,
    pub shorts: usize,
    pub ranges: usize,
    /// Banks with at least one call in the class.
    pub banks: usize,
    /// Markets with at least one call.
    pub covered: usize,
    /// Markets in the class.
    pub universe: usize,
}

#[derive(Default)]
struct St {
    all: Vec<Forecast>,
    loaded: bool,
    error: String,
}
fn st() -> &'static Mutex<St> {
    static S: OnceLock<Mutex<St>> = OnceLock::new();
    S.get_or_init(Default::default)
}

// --------------------------------------------------------------------------------------------- ING tables
struct Table {
    title: String,
    updated: Option<NaiveDate>,
    head: Vec<String>,
    rows: Vec<Vec<String>>,
}

fn cell_text(s: &str) -> String {
    static TAG: OnceLock<Regex> = OnceLock::new();
    let t = TAG.get_or_init(|| Regex::new("<[^>]*>").unwrap()).replace_all(s, "");
    let t = t.replace("&nbsp;", " ").replace("&amp;", "&").replace("&#039;", "'").replace("&quot;", "\"").replace("&lt;", "<").replace("&gt;", ">");
    crate::text::simplified(&t)
}

fn parse_tables(h: &str, today: NaiveDate) -> Vec<Table> {
    static RE: OnceLock<[Regex; 4]> = OnceLock::new();
    let [tbl, row, td, h2] = RE.get_or_init(|| {
        [
            Regex::new(r"(?s)<table.*?</table>").unwrap(),
            Regex::new(r"(?s)<tr.*?</tr>").unwrap(),
            Regex::new(r"(?s)<t[hd][^>]*>(.*?)</t[hd]>").unwrap(),
            Regex::new(r"<h2[^>]*>([^<]*)</h2>\s*<p>\s*Last updated:\s*([^<]+)</p>").unwrap(),
        ]
    });
    let mut heads: Vec<(usize, String, Option<NaiveDate>)> = vec![];
    for m in h2.captures_iter(h) {
        let mut d = NaiveDate::parse_from_str(&format!("{} {}", m[2].trim(), today.year()), "%d %B %Y").ok();
        if let Some(x) = d {
            if x > today {
                d = x.with_year(x.year() - 1);
            }
        }
        heads.push((m.get(0).unwrap().start(), cell_text(&m[1]), d));
    }
    let mut out = vec![];
    for m in tbl.find_iter(h) {
        let mut t = Table { title: String::new(), updated: None, head: vec![], rows: vec![] };
        for (pos, title, d) in &heads {
            if *pos < m.start() {
                t.title = title.clone();
                t.updated = *d;
            }
        }
        let mut first = true;
        for r in row.find_iter(m.as_str()) {
            let cells: Vec<String> = td.captures_iter(r.as_str()).map(|c| cell_text(&c[1])).collect();
            if first {
                t.head = cells;
                first = false;
            } else {
                t.rows.push(cells);
            }
        }
        out.push(t);
    }
    out
}

fn num(s: &str) -> Option<f64> {
    s.replace(',', "").trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

/// The forecasts of think.ing.com/forecasts/ (FX, Commodities, Bonds tables).
pub fn parse_ing(html: &str, today: NaiveDate) -> Vec<Forecast> {
    static PAIR: OnceLock<Regex> = OnceLock::new();
    let pair = PAIR.get_or_init(|| Regex::new(r"^([A-Z]{3})/([A-Z]{3})$").unwrap());
    let commodity: HashMap<&str, &str> = [("Brent ($/bbl)", "BRENT"), ("Dutch TTF (EUR/MWh)", "TTF"), ("Copper ($/t)", "COPPER"), ("Aluminium ($/t)", "ALUMINIUM"),
        ("Gold ($/oz)", "XAUUSD"), ("Silver ($/oz)", "XAGUSD")].into_iter().collect();
    let bonds: HashMap<&str, &str> = [("UST 5Y", "US5Y"), ("UST 10Y", "US10Y"), ("UST 30Y", "US30Y")].into_iter().collect();
    let src = "https://think.ing.com/forecasts/";
    let mut out = vec![];
    let mut add = |m: &str, t: &Table, cells: &[String], first: usize, avg: bool| {
        for c in first..cells.len().min(t.head.len()) {
            let q = Quarter::parse(&t.head[c]);
            let Some(v) = num(&cells[c]) else { continue };
            if !q.valid() {
                continue; // yearly columns (2026F) are skipped
            }
            out.push(Forecast { bank_id: "ing".into(), market_id: m.into(), quarter: q, value: v, average: avg, revised: t.updated, source: src.into() });
        }
    };
    for t in parse_tables(html, today) {
        for r in &t.rows {
            if r.len() < 3 {
                continue;
            }
            if t.title == "FX" {
                if let Some(m) = pair.captures(r.get(1).map(|s| s.as_str()).unwrap_or("")) {
                    let id = format!("{}{}", &m[1], &m[2]);
                    if market(&id).is_some() {
                        add(&id, &t, r, 2, false);
                    }
                }
            } else if t.title == "Commodities" {
                if let Some(id) = commodity.get(r[0].as_str()) {
                    add(id, &t, r, 1, true);
                }
            } else if t.title.starts_with("Bonds") {
                if let Some(id) = bonds.get(r[0].as_str()) {
                    add(id, &t, r, 1, false);
                }
            }
        }
    }
    out
}

/// Reads every included bank's forecast tables (ING THINK, cached 6 h). `banks` event when done.
pub async fn refresh() {
    let r = net::get("https://think.ing.com/forecasts/", 6 * 3600).await;
    if !r.ok() {
        let mut s = st().lock();
        s.error = fill(&tr("banks", "ING THINK forecasts unavailable: %1"), &[&r.describe()]);
        drop(s);
        dw_core::events::emit("banks", serde_json::json!({ "kind": "forecasts" }));
        return;
    }
    let today = r.fetched.map(|f| f.date_naive()).unwrap_or_else(|| Utc::now().date_naive());
    let body = r.body.clone();
    let out = tokio::task::spawn_blocking(move || parse_ing(&String::from_utf8_lossy(&body), today)).await.unwrap_or_default();
    {
        let mut s = st().lock();
        if out.is_empty() {
            s.error = tr("banks", "ING THINK forecasts: no table recognised (page layout changed?)");
        } else {
            s.error.clear();
            s.all.retain(|f| f.bank_id != "ing");
            s.all.extend(out);
        }
        s.loaded = true;
    }
    dw_core::events::emit("banks", serde_json::json!({ "kind": "forecasts" }));
}

pub fn loaded() -> bool {
    st().lock().loaded
}
pub fn error() -> String {
    st().lock().error.clone()
}
pub fn forecasts(id: &str) -> Vec<Forecast> {
    st().lock().all.iter().filter(|f| id.is_empty() || f.market_id == id).cloned().collect()
}
/// Sorted by bank legal name.
pub fn banks_for(id: &str) -> Vec<String> {
    let mut b: Vec<String> = vec![];
    for f in st().lock().all.iter().filter(|f| f.market_id == id) {
        if !b.contains(&f.bank_id) {
            b.push(f.bank_id.clone());
        }
    }
    let name = |x: &str| super::registry::bank(x).map(|b| b.legal_name.to_lowercase()).unwrap_or_else(|| x.to_lowercase());
    b.sort_by_key(|a| name(a));
    b
}
pub fn banks_included() -> Vec<String> {
    let mut b: Vec<String> = vec![];
    for f in st().lock().all.iter() {
        if !b.contains(&f.bank_id) {
            b.push(f.bank_id.clone());
        }
    }
    b
}

/// One call per bank × market of a class; `spot_of` gives the latest quote of a spot symbol.
pub fn calls_with(all: &[Forecast], c: AssetClass, today: NaiveDate, spot_of: &dyn Fn(&str) -> Option<f64>) -> Vec<Call> {
    let mut out = vec![];
    for m in markets_of(c) {
        if m.spot.is_empty() {
            continue;
        }
        let Some(spot) = spot_of(&m.spot).map(|s| s * m.spot_to_forecast).filter(|s| s.is_finite() && *s > 0.0) else { continue };
        // per bank: the forecast of the nearest quarter that has not ended yet
        let mut best: Vec<&Forecast> = vec![];
        for f in all.iter().filter(|f| f.market_id == m.id && f.quarter.end().map(|e| e >= today).unwrap_or(false)) {
            match best.iter_mut().find(|b| b.bank_id == f.bank_id) {
                Some(b) => {
                    if f.quarter < b.quarter {
                        *b = f;
                    }
                }
                None => best.push(f),
            }
        }
        let th = class_threshold(c);
        for f in best {
            let (change, bias) = if c == AssetClass::Rates {
                let ch = f.value - spot; // yield points
                (ch, if ch < -th { Bias::Long } else if ch > th { Bias::Short } else { Bias::Range })
            } else {
                let ch = (f.value / spot - 1.0) * 100.0;
                (ch, if ch > th { Bias::Long } else if ch < -th { Bias::Short } else { Bias::Range })
            };
            out.push(Call { bank_id: f.bank_id.clone(), market_id: m.id.clone(), bias, horizon: f.quarter, forecast: f.value, spot, change, revised: f.revised });
        }
    }
    out
}

fn spot_from_hub(sym: &str) -> Option<f64> {
    dw_market::quotes::quote(sym).and_then(|q| q.price)
}

/// Calls of a class from the live quotes of the QuoteHub (or `spots`, symbol → price, when given).
pub fn calls(c: AssetClass, spots: &HashMap<String, f64>) -> Vec<Call> {
    let all = st().lock().all.clone();
    let f = |s: &str| spots.get(s).copied().or_else(|| spot_from_hub(s));
    calls_with(&all, c, chrono::Local::now().date_naive(), &f)
}

pub fn summary_of(c: AssetClass, calls: &[Call]) -> ClassSummary {
    let mut s = ClassSummary { universe: markets_of(c).len(), ..Default::default() };
    let (mut bk, mut mk) = (HashSet::new(), HashSet::new());
    for k in calls {
        match k.bias {
            Bias::Long => s.longs += 1,
            Bias::Short => s.shorts += 1,
            Bias::Range => s.ranges += 1,
        }
        bk.insert(k.bank_id.clone());
        mk.insert(k.market_id.clone());
    }
    s.banks = bk.len();
    s.covered = mk.len();
    s
}

pub fn spot_symbols() -> Vec<String> {
    markets().iter().filter(|m| !m.spot.is_empty()).map(|m| m.spot.clone()).collect()
}

/// FX + Asia/EM pairs with forecasts, most covered first, then the universe order.
pub fn fx_pairs() -> Vec<String> {
    let mut cover: HashMap<String, HashSet<String>> = HashMap::new();
    for f in st().lock().all.iter() {
        if let Some(m) = market(&f.market_id) {
            if m.cls == AssetClass::FX || m.cls == AssetClass::AsiaEmFx {
                cover.entry(f.market_id.clone()).or_default().insert(f.bank_id.clone());
            }
        }
    }
    let order = |id: &str| markets().iter().position(|m| m.id == id).unwrap_or(999);
    let mut ids: Vec<String> = cover.keys().cloned().collect();
    ids.sort_by(|a, b| cover[b].len().cmp(&cover[a].len()).then(order(a).cmp(&order(b))));
    ids
}

#[cfg(test)]
mod tests {
    use super::*;
    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }
    #[test]
    fn quarters() {
        crate::test_env();
        assert_eq!(Quarter::parse("4Q26"), Quarter { year: 2026, q: 4 });
        assert_eq!(Quarter::parse("1Q27F"), Quarter { year: 2027, q: 1 });
        assert_eq!(Quarter::parse("Q2 '27"), Quarter { year: 2027, q: 2 });
        assert!(!Quarter::parse("2026F").valid());
        assert_eq!(Quarter { year: 2026, q: 4 }.end(), Some(d(2026, 12, 31)));
        assert_eq!(Quarter { year: 2027, q: 1 }.end(), Some(d(2027, 3, 31)));
        assert_eq!(Quarter { year: 2026, q: 4 }.label(), "Q4 '26");
        let u = Quarter::upcoming(6, d(2026, 11, 29));
        assert_eq!(u.len(), 6);
        assert_eq!(u[0], Quarter { year: 2026, q: 4 });
        assert_eq!(u[4], Quarter { year: 2027, q: 4 });
        assert_eq!(u[5], Quarter { year: 2028, q: 4 });
    }
    #[test]
    fn ing_tables_and_calls() {
        crate::test_env();
        let html = r#"<h2>FX</h2><p>Last updated: 5 November</p><table><tr><th>Region</th><th>Pair</th><th>4Q26</th><th>1Q27</th><th>2026F</th></tr>
            <tr><td>G10</td><td>EUR/USD</td><td>1.18</td><td>1.20</td><td>1.17</td></tr><tr><td>G10</td><td>XXX/YYY</td><td>1</td><td>1</td></tr></table>
            <h2>Commodities</h2><p>Last updated: 1 November</p><table><tr><th>x</th><th>4Q26</th><th>1Q27</th></tr>
            <tr><td>Gold ($/oz)</td><td>4,100</td><td>4,200</td></tr></table>
            <h2>Bonds (US)</h2><p>Last updated: 30 December</p><table><tr><th>x</th><th>4Q26</th></tr><tr><td>UST 10Y</td><td>4.10</td><td>-</td></tr></table>"#;
        let f = parse_ing(html, d(2026, 11, 29));
        assert_eq!(f.len(), 5);
        assert_eq!(f[0].revised, Some(d(2026, 11, 5)));
        assert_eq!(f[2].market_id, "XAUUSD");
        assert_eq!(f[2].value, 4100.0);
        assert!(f[2].average);
        // "30 December" after today: last year's
        assert_eq!(f[4].revised, Some(d(2025, 12, 30)));
        let spot = |s: &str| match s {
            "EURUSD" => Some(1.16),
            "XAUUSD" => Some(4000.0),
            "US10Y" => Some(4.0),
            _ => None,
        };
        let c = calls_with(&f, AssetClass::FX, d(2026, 11, 29), &spot);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].horizon, Quarter { year: 2026, q: 4 });
        assert_eq!(c[0].bias, Bias::Long); // 1.18 vs 1.16: +1.7 %
        let c = calls_with(&f, AssetClass::Commodities, d(2026, 11, 29), &spot);
        assert_eq!(c[0].bias, Bias::Range); // +2.5 % < 3 %
        let r = calls_with(&f, AssetClass::Rates, d(2026, 11, 29), &spot);
        assert_eq!(r[0].bias, Bias::Range); // +10 bp
        let s = summary_of(AssetClass::FX, &calls_with(&f, AssetClass::FX, d(2026, 11, 29), &spot));
        assert_eq!((s.longs, s.banks, s.covered, s.universe), (1, 1, 1, 11));
    }
}
