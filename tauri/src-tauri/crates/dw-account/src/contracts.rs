//! Contract specifications used by the journal and the risk calculator, on top of dw_market's instruments (the Qt app's
//! src/account/Contracts). Values are the common MT4/MT5/cTrader CFD conventions (1 FX lot = 100,000 base units, 1 gold
//! lot = 100 oz, index CFDs 1 unit per point, crypto 1 coin, stocks 1 share). Brokers can differ: the pages always print
//! the contract size they assume.
use dw_market::instruments::{self, Category};
use serde::Serialize;
use std::cell::RefCell;
use std::collections::HashMap;

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Spec {
    /// dw_market symbol ("EURUSD", "XAUUSD", "NDX"); empty when unknown.
    pub app: String,
    /// "EUR/USD", "Gold", "Nasdaq 100".
    pub display: String,
    /// FX, IDX, METAL, ENERGY, AGRI, CRYPTO, STOCK, BOND, "—".
    pub tag: String,
    /// Units per 1.00 lot.
    pub contract: f64,
    pub unit: String,
    /// Money per 1.0 of price per unit (0.01 when the price is in cents): P&L = move × lots × contract × price_unit.
    pub price_unit: f64,
    pub pip: f64,
    pub decimals: i32,
    pub quote_ccy: String,
}

impl Default for Spec {
    fn default() -> Self {
        Spec { app: String::new(), display: String::new(), tag: String::new(), contract: 1.0, unit: String::new(), price_unit: 1.0,
            pip: 0.0001, decimals: 5, quote_ccy: String::new() }
    }
}

fn alias(s: &str) -> Option<&'static str> {
    Some(match s {
        "GOLD" => "XAUUSD", "SILVER" => "XAGUSD", "XAUUSD" => "XAUUSD", "XAGUSD" => "XAGUSD",
        "US100" | "NAS100" | "USTEC" | "NDX100" | "NASDAQ100" | "NQ" => "NDX",
        "US500" | "SPX500" | "SP500" | "US500CASH" | "ES" => "SPX",
        "US30" | "DJ30" | "DJI30" | "WS30" => "DOW", "US2000" => "RUT",
        "GER40" | "DE40" | "GER30" | "DE30" | "DAX40" => "DAX",
        "UK100" => "FTSE", "FRA40" | "FR40" => "CAC", "EU50" | "ESTX50" => "STOXX50",
        "JP225" | "JPN225" => "NIKKEI", "HK50" => "HSI", "AUS200" => "ASX200", "SPA35" | "ES35" => "IBEX",
        "SWI20" => "SMI", "NETH25" => "AEX",
        "USOIL" | "WTI" | "XTIUSD" => "WTI", "UKOIL" | "XBRUSD" | "BRENT" => "BRENT",
        "NGAS" | "XNGUSD" => "NATGAS", "XPTUSD" => "XPTUSD", "XPDUSD" => "XPDUSD", "COPPER" => "COPPER",
        "BTCUSD" | "BTCUSDT" => "BTCUSD", "ETHUSD" | "ETHUSDT" => "ETHUSD",
        _ => return None,
    })
}

fn index_ccy(app: &str) -> &'static str {
    match app {
        "DAX" | "CAC" | "STOXX50" | "IBEX" | "FTSEMIB" | "AEX" => "EUR",
        "FTSE" => "GBP", "SMI" => "CHF", "NIKKEI" => "JPY", "HSI" => "HKD", "SSEC" => "CNY", "ASX200" => "AUD",
        "KOSPI" => "KRW", "SENSEX" => "INR", "TSX" => "CAD", "BOVESPA" => "BRL",
        _ => "USD",
    }
}

fn known(t: &str) -> bool {
    let u = t.to_uppercase();
    instruments::find(&u).is_some() || alias(&u).is_some()
}

fn clean_symbol(raw: &str) -> String {
    let mut s: String = raw.trim().chars().filter(|&c| c != '/').collect();
    if known(&s) {
        return s.to_uppercase();
    }
    s = s.trim_start_matches(['#', '.']).to_string();
    if known(&s) {
        return s.to_uppercase();
    }
    // EURUSD.r, EURUSD-pro, EURUSD_i, EURUSD#
    if let Some(sep) = s.char_indices().find(|(_, c)| matches!(c, '.' | '_' | '#' | '-' | '+' | '!')).map(|(i, _)| i) {
        if sep > 1 && known(&s[..sep]) {
            return s[..sep].to_uppercase();
        }
    }
    // EURUSDm, EURUSDpro (lower-case broker suffix)
    let t = s.trim_end_matches(|c: char| c.is_ascii_lowercase());
    if t.chars().count() > 1 && known(t) {
        return t.to_uppercase();
    }
    let u = s.to_uppercase();
    if u.chars().count() > 6 {
        let six: String = u.chars().take(6).collect();
        if instruments::find(&six).is_some() {
            return six;
        }
    }
    u
}

thread_local! {
    static MEMO: RefCell<HashMap<String, Spec>> = RefCell::new(HashMap::new());
}

/// Broker symbol ("EURUSD.r", "XAUUSDm", "US100", "GER40") → spec. Unknown symbols keep the raw name.
pub fn spec(raw: &str) -> Spec {
    if let Some(s) = MEMO.with(|m| m.borrow().get(raw).cloned()) {
        return s;
    }
    let s = spec_of(raw);
    MEMO.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() > 4096 {
            m.clear();
        }
        m.insert(raw.to_string(), s.clone());
    });
    s
}

fn spec_of(raw: &str) -> Spec {
    let mut c = Spec::default();
    let clean = clean_symbol(raw);
    let app = alias(&clean).map(str::to_string).unwrap_or_else(|| clean.clone());
    let Some(inp) = instruments::find(&app) else {
        // unknown 6-letter FX pair (exotics the catalogue lacks)
        let upper6 = clean.len() == 6 && clean.chars().all(|ch| ch.is_ascii_uppercase());
        if upper6 && instruments::major_currencies().contains(&&clean[3..]) {
            c.display = format!("{}/{}", &clean[..3], &clean[3..]);
            c.tag = "FX".into();
            c.contract = 100000.0;
            c.unit = "units".into();
            c.quote_ccy = clean[3..].to_string();
            c.pip = if c.quote_ccy == "JPY" { 0.01 } else { 0.0001 };
            c.decimals = if c.quote_ccy == "JPY" { 3 } else { 5 };
            return c;
        }
        c.display = raw.trim().to_string();
        c.tag = "—".into();
        c.quote_ccy = "USD".into();
        c.decimals = 2;
        c.pip = 0.01;
        c.unit = "units".into();
        return c;
    };
    c.app = inp.symbol.to_string();
    c.decimals = inp.decimals as i32;
    match inp.category {
        Category::Forex => {
            c.display = format!("{}/{}", inp.base, inp.quote);
            c.tag = "FX".into();
            c.contract = 100000.0;
            c.unit = "units".into();
            c.quote_ccy = inp.quote.to_string();
            c.pip = if inp.quote == "JPY" || inp.quote == "HUF" { 0.01 } else { 0.0001 };
        }
        Category::Index => {
            c.display = inp.name.into();
            c.tag = "IDX".into();
            c.contract = 1.0;
            c.unit = "units".into();
            c.quote_ccy = index_ccy(inp.symbol).into();
            c.pip = 1.0;
        }
        Category::Commodity => {
            c.display = inp.name.into();
            c.quote_ccy = "USD".into();
            c.pip = 0.01;
            let (contract, unit, tag, pip): (f64, &str, &str, f64) = match inp.symbol {
                "XAUUSD" => (100.0, "oz", "METAL", 0.01),
                "XAGUSD" => (5000.0, "oz", "METAL", 0.001),
                "XPTUSD" | "XPDUSD" => (100.0, "oz", "METAL", 0.01),
                "COPPER" => (25000.0, "lb", "METAL", 0.0001),
                "NATGAS" => (10000.0, "MMBtu", "ENERGY", 0.001),
                // quoted in USD per gallon (RB=F, HO=F)
                "GASOLINE" | "HEATOIL" => (42000.0, "gallons", "ENERGY", 0.0001),
                _ if inp.group == "Energy" => (1000.0, "barrels", "ENERGY", 0.01),
                _ => (0.0, "", "AGRI", 0.01),
            };
            if tag == "AGRI" {
                // exchange contract sizes (CBOT / ICE / CME) and the quote unit of the prices shown (Yahoo futures):
                // grains in US cents per bushel, softs and cattle in cents per pound, cocoa in USD per tonne
                c.tag = "AGRI".into();
                c.contract = 1.0;
                c.unit = "contracts".into();
                let agri: [(&str, f64, &str, f64); 8] = [
                    ("CORN", 5000.0, "bushels", 0.01), ("WHEAT", 5000.0, "bushels", 0.01), ("SOYBEAN", 5000.0, "bushels", 0.01),
                    ("COFFEE", 37500.0, "lb", 0.01), ("SUGAR", 112000.0, "lb", 0.01), ("COTTON", 50000.0, "lb", 0.01),
                    ("CATTLE", 40000.0, "lb", 0.01), ("COCOA", 10.0, "tonnes", 1.0),
                ];
                for (sym, k, u, pu) in agri {
                    if inp.symbol == sym {
                        c.contract = k;
                        c.unit = u.into();
                        c.price_unit = pu;
                    }
                }
            } else {
                c.contract = contract;
                c.unit = unit.into();
                c.tag = tag.into();
                c.pip = pip;
            }
        }
        Category::Crypto => {
            c.display = inp.name.into();
            c.tag = "CRYPTO".into();
            c.contract = 1.0;
            c.unit = "coins".into();
            c.quote_ccy = "USD".into();
            c.pip = 1.0;
        }
        Category::Stock => {
            c.display = inp.name.into();
            c.tag = "STOCK".into();
            c.contract = 1.0;
            c.unit = "shares".into();
            c.quote_ccy = "USD".into();
            c.pip = 0.01;
        }
        Category::Bond => {
            c.display = inp.name.into();
            c.tag = "BOND".into();
            c.contract = 1.0;
            c.unit = "units".into();
            c.quote_ccy = "USD".into();
            c.pip = 0.001;
        }
    }
    c
}

pub fn display_symbol(raw: &str) -> String {
    spec(raw).display
}

fn pair_price(sym: &str) -> Option<f64> {
    dw_market::quotes::quote(sym).and_then(|q| q.price).filter(|p| *p > 0.0)
}

/// Live conversion rate: 1 unit of `from` in `to` (None while not loaded).
pub fn fx_rate(from: &str, to: &str) -> Option<f64> {
    if from.is_empty() || to.is_empty() || from == to {
        return Some(1.0);
    }
    if instruments::find(&format!("{from}{to}")).is_some() {
        if let Some(p) = pair_price(&format!("{from}{to}")) {
            return Some(p);
        }
    }
    if instruments::find(&format!("{to}{from}")).is_some() {
        if let Some(p) = pair_price(&format!("{to}{from}")) {
            return Some(1.0 / p);
        }
    }
    if from != "USD" && to != "USD" {
        if let (Some(a), Some(b)) = (fx_rate(from, "USD"), fx_rate("USD", to)) {
            return Some(a * b);
        }
    }
    None
}

/// Quote symbols needed to convert `from` into `to` (direct, inverse or through USD).
pub fn fx_symbols_for(from: &str, to: &str) -> Vec<String> {
    if from.is_empty() || to.is_empty() || from == to {
        return vec![];
    }
    if instruments::find(&format!("{from}{to}")).is_some() {
        return vec![format!("{from}{to}")];
    }
    if instruments::find(&format!("{to}{from}")).is_some() {
        return vec![format!("{to}{from}")];
    }
    let mut out = vec![];
    if from != "USD" {
        out.extend(fx_symbols_for(from, "USD"));
    }
    if to != "USD" {
        out.extend(fx_symbols_for("USD", to));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn broker_symbols() {
        crate::test_profile();
        assert_eq!(spec("EURUSD.r").display, "EUR/USD");
        assert_eq!(spec("EURUSDm").display, "EUR/USD");
        assert_eq!(spec("GOLD").app, "XAUUSD");
        assert_eq!(spec("XAUUSD").contract, 100.0);
        assert_eq!(spec("US100").app, "NDX");
        assert_eq!(spec("GER40").quote_ccy, "EUR");
        assert_eq!(spec("USDJPY").pip, 0.01);
        let x = spec("XYZ123");
        assert_eq!(x.tag, "—");
        assert_eq!(x.display, "XYZ123");
    }
}
