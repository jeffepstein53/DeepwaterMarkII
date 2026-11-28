//! Catalogue of the markets the app knows (Markets Watch shows them all; other pages pick from it).
//! `symbol`: the app's own id ("EURUSD", "SPX", "XAUUSD", "AAPL", "BTCUSD"); `yahoo`: Yahoo Finance ticker.
use serde::Serialize;
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
pub enum Category {
    Forex,
    Index,
    Commodity,
    Stock,
    Crypto,
    Bond,
}

impl Category {
    pub fn name(self) -> &'static str {
        match self {
            Category::Forex => "Forex",
            Category::Index => "Indices",
            Category::Commodity => "Commodities",
            Category::Stock => "Stocks",
            Category::Crypto => "Crypto",
            Category::Bond => "Bonds",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Instrument {
    pub symbol: &'static str,
    pub yahoo: &'static str,
    pub name: &'static str,
    pub category: Category,
    /// Finer group: "Majors", "Crosses", "Exotics", "US", "Europe", "Asia", "Energy", "Metals", "Agriculture", "Tech"…
    pub group: &'static str,
    pub decimals: u8,
    /// Forex legs ("EUR", "USD"); empty otherwise.
    pub base: &'static str,
    pub quote: &'static str,
}

const fn i(symbol: &'static str, yahoo: &'static str, name: &'static str, category: Category, group: &'static str, decimals: u8, base: &'static str, quote: &'static str) -> Instrument {
    Instrument { symbol, yahoo, name, category, group, decimals, base, quote }
}

use Category::*;
pub static INSTRUMENTS: &[Instrument] = &[
    i("EURGBP", "EURGBP=X", "EUR/GBP", Forex, "Crosses", 5, "EUR", "GBP"),
    i("EURAUD", "EURAUD=X", "EUR/AUD", Forex, "Crosses", 5, "EUR", "AUD"),
    i("EURNZD", "EURNZD=X", "EUR/NZD", Forex, "Crosses", 5, "EUR", "NZD"),
    i("EURUSD", "EURUSD=X", "EUR/USD", Forex, "Majors", 5, "EUR", "USD"),
    i("EURCAD", "EURCAD=X", "EUR/CAD", Forex, "Crosses", 5, "EUR", "CAD"),
    i("EURCHF", "EURCHF=X", "EUR/CHF", Forex, "Crosses", 5, "EUR", "CHF"),
    i("EURJPY", "EURJPY=X", "EUR/JPY", Forex, "Crosses", 3, "EUR", "JPY"),
    i("GBPAUD", "GBPAUD=X", "GBP/AUD", Forex, "Crosses", 5, "GBP", "AUD"),
    i("GBPNZD", "GBPNZD=X", "GBP/NZD", Forex, "Crosses", 5, "GBP", "NZD"),
    i("GBPUSD", "GBPUSD=X", "GBP/USD", Forex, "Majors", 5, "GBP", "USD"),
    i("GBPCAD", "GBPCAD=X", "GBP/CAD", Forex, "Crosses", 5, "GBP", "CAD"),
    i("GBPCHF", "GBPCHF=X", "GBP/CHF", Forex, "Crosses", 5, "GBP", "CHF"),
    i("GBPJPY", "GBPJPY=X", "GBP/JPY", Forex, "Crosses", 3, "GBP", "JPY"),
    i("AUDNZD", "AUDNZD=X", "AUD/NZD", Forex, "Crosses", 5, "AUD", "NZD"),
    i("AUDUSD", "AUDUSD=X", "AUD/USD", Forex, "Majors", 5, "AUD", "USD"),
    i("AUDCAD", "AUDCAD=X", "AUD/CAD", Forex, "Crosses", 5, "AUD", "CAD"),
    i("AUDCHF", "AUDCHF=X", "AUD/CHF", Forex, "Crosses", 5, "AUD", "CHF"),
    i("AUDJPY", "AUDJPY=X", "AUD/JPY", Forex, "Crosses", 3, "AUD", "JPY"),
    i("NZDUSD", "NZDUSD=X", "NZD/USD", Forex, "Majors", 5, "NZD", "USD"),
    i("NZDCAD", "NZDCAD=X", "NZD/CAD", Forex, "Crosses", 5, "NZD", "CAD"),
    i("NZDCHF", "NZDCHF=X", "NZD/CHF", Forex, "Crosses", 5, "NZD", "CHF"),
    i("NZDJPY", "NZDJPY=X", "NZD/JPY", Forex, "Crosses", 3, "NZD", "JPY"),
    i("USDCAD", "USDCAD=X", "USD/CAD", Forex, "Majors", 5, "USD", "CAD"),
    i("USDCHF", "USDCHF=X", "USD/CHF", Forex, "Majors", 5, "USD", "CHF"),
    i("USDJPY", "USDJPY=X", "USD/JPY", Forex, "Majors", 3, "USD", "JPY"),
    i("CADCHF", "CADCHF=X", "CAD/CHF", Forex, "Crosses", 5, "CAD", "CHF"),
    i("CADJPY", "CADJPY=X", "CAD/JPY", Forex, "Crosses", 3, "CAD", "JPY"),
    i("CHFJPY", "CHFJPY=X", "CHF/JPY", Forex, "Crosses", 3, "CHF", "JPY"),
    i("USDCNH", "USDCNH=X", "USD/CNH", Forex, "Exotics", 4, "USD", "CNH"),
    i("USDMXN", "USDMXN=X", "USD/MXN", Forex, "Exotics", 3, "USD", "MXN"),
    i("USDZAR", "USDZAR=X", "USD/ZAR", Forex, "Exotics", 3, "USD", "ZAR"),
    i("USDTRY", "USDTRY=X", "USD/TRY", Forex, "Exotics", 3, "USD", "TRY"),
    i("USDSEK", "USDSEK=X", "USD/SEK", Forex, "Exotics", 4, "USD", "SEK"),
    i("USDNOK", "USDNOK=X", "USD/NOK", Forex, "Exotics", 4, "USD", "NOK"),
    i("USDSGD", "USDSGD=X", "USD/SGD", Forex, "Exotics", 4, "USD", "SGD"),
    i("USDHKD", "USDHKD=X", "USD/HKD", Forex, "Exotics", 4, "USD", "HKD"),
    i("EURSEK", "EURSEK=X", "EUR/SEK", Forex, "Exotics", 4, "EUR", "SEK"),
    i("EURNOK", "EURNOK=X", "EUR/NOK", Forex, "Exotics", 4, "EUR", "NOK"),
    i("EURPLN", "EURPLN=X", "EUR/PLN", Forex, "Exotics", 4, "EUR", "PLN"),
    i("USDPLN", "USDPLN=X", "USD/PLN", Forex, "Exotics", 4, "USD", "PLN"),
    i("USDINR", "USDINR=X", "USD/INR", Forex, "Exotics", 3, "USD", "INR"),
    i("USDBRL", "USDBRL=X", "USD/BRL", Forex, "Exotics", 3, "USD", "BRL"),
    i("SPX", "^GSPC", "S&P 500", Index, "US", 2, "", ""),
    i("NDX", "^NDX", "Nasdaq 100", Index, "US", 2, "", ""),
    i("NASDAQ", "^IXIC", "Nasdaq Composite", Index, "US", 2, "", ""),
    i("DOW", "^DJI", "Dow Jones 30", Index, "US", 2, "", ""),
    i("RUT", "^RUT", "Russell 2000", Index, "US", 2, "", ""),
    i("VIX", "^VIX", "CBOE Volatility", Index, "US", 2, "", ""),
    i("DXY", "DX-Y.NYB", "US Dollar Index", Index, "US", 3, "", ""),
    i("TSX", "^GSPTSE", "S&P/TSX", Index, "Americas", 2, "", ""),
    i("BOVESPA", "^BVSP", "Ibovespa", Index, "Americas", 0, "", ""),
    i("DAX", "^GDAXI", "DAX 40", Index, "Europe", 2, "", ""),
    i("FTSE", "^FTSE", "FTSE 100", Index, "Europe", 2, "", ""),
    i("CAC", "^FCHI", "CAC 40", Index, "Europe", 2, "", ""),
    i("STOXX50", "^STOXX50E", "Euro Stoxx 50", Index, "Europe", 2, "", ""),
    i("IBEX", "^IBEX", "IBEX 35", Index, "Europe", 2, "", ""),
    i("FTSEMIB", "FTSEMIB.MI", "FTSE MIB", Index, "Europe", 0, "", ""),
    i("SMI", "^SSMI", "SMI", Index, "Europe", 2, "", ""),
    i("AEX", "^AEX", "AEX", Index, "Europe", 2, "", ""),
    i("NIKKEI", "^N225", "Nikkei 225", Index, "Asia", 2, "", ""),
    i("HSI", "^HSI", "Hang Seng", Index, "Asia", 2, "", ""),
    i("SSEC", "000001.SS", "Shanghai Composite", Index, "Asia", 2, "", ""),
    i("ASX200", "^AXJO", "ASX 200", Index, "Asia", 2, "", ""),
    i("KOSPI", "^KS11", "KOSPI", Index, "Asia", 2, "", ""),
    i("SENSEX", "^BSESN", "BSE Sensex", Index, "Asia", 2, "", ""),
    i("XAUUSD", "GC=F", "Gold", Commodity, "Metals", 2, "", ""),
    i("XAGUSD", "SI=F", "Silver", Commodity, "Metals", 3, "", ""),
    i("XPTUSD", "PL=F", "Platinum", Commodity, "Metals", 2, "", ""),
    i("XPDUSD", "PA=F", "Palladium", Commodity, "Metals", 2, "", ""),
    i("COPPER", "HG=F", "Copper", Commodity, "Metals", 4, "", ""),
    i("WTI", "CL=F", "WTI Crude", Commodity, "Energy", 2, "", ""),
    i("BRENT", "BZ=F", "Brent Crude", Commodity, "Energy", 2, "", ""),
    i("NATGAS", "NG=F", "Natural Gas", Commodity, "Energy", 3, "", ""),
    i("GASOLINE", "RB=F", "RBOB Gasoline", Commodity, "Energy", 4, "", ""),
    i("HEATOIL", "HO=F", "Heating Oil", Commodity, "Energy", 4, "", ""),
    i("CORN", "ZC=F", "Corn", Commodity, "Agriculture", 2, "", ""),
    i("WHEAT", "ZW=F", "Wheat", Commodity, "Agriculture", 2, "", ""),
    i("SOYBEAN", "ZS=F", "Soybeans", Commodity, "Agriculture", 2, "", ""),
    i("COFFEE", "KC=F", "Coffee", Commodity, "Agriculture", 2, "", ""),
    i("SUGAR", "SB=F", "Sugar", Commodity, "Agriculture", 2, "", ""),
    i("COCOA", "CC=F", "Cocoa", Commodity, "Agriculture", 0, "", ""),
    i("COTTON", "CT=F", "Cotton", Commodity, "Agriculture", 2, "", ""),
    i("CATTLE", "LE=F", "Live Cattle", Commodity, "Agriculture", 3, "", ""),
    i("US13W", "^IRX", "US 13-Week Yield", Bond, "US", 3, "", ""),
    i("US5Y", "^FVX", "US 5-Year Yield", Bond, "US", 3, "", ""),
    i("US10Y", "^TNX", "US 10-Year Yield", Bond, "US", 3, "", ""),
    i("US30Y", "^TYX", "US 30-Year Yield", Bond, "US", 3, "", ""),
    i("AAPL", "AAPL", "Apple", Stock, "US", 2, "", ""),
    i("MSFT", "MSFT", "Microsoft", Stock, "US", 2, "", ""),
    i("NVDA", "NVDA", "NVIDIA", Stock, "US", 2, "", ""),
    i("AMZN", "AMZN", "Amazon", Stock, "US", 2, "", ""),
    i("GOOGL", "GOOGL", "Alphabet", Stock, "US", 2, "", ""),
    i("META", "META", "Meta Platforms", Stock, "US", 2, "", ""),
    i("TSLA", "TSLA", "Tesla", Stock, "US", 2, "", ""),
    i("AVGO", "AVGO", "Broadcom", Stock, "US", 2, "", ""),
    i("BRK.B", "BRK-B", "Berkshire Hathaway", Stock, "US", 2, "", ""),
    i("JPM", "JPM", "JPMorgan Chase", Stock, "US", 2, "", ""),
    i("V", "V", "Visa", Stock, "US", 2, "", ""),
    i("MA", "MA", "Mastercard", Stock, "US", 2, "", ""),
    i("UNH", "UNH", "UnitedHealth", Stock, "US", 2, "", ""),
    i("XOM", "XOM", "Exxon Mobil", Stock, "US", 2, "", ""),
    i("JNJ", "JNJ", "Johnson & Johnson", Stock, "US", 2, "", ""),
    i("WMT", "WMT", "Walmart", Stock, "US", 2, "", ""),
    i("PG", "PG", "Procter & Gamble", Stock, "US", 2, "", ""),
    i("HD", "HD", "Home Depot", Stock, "US", 2, "", ""),
    i("BAC", "BAC", "Bank of America", Stock, "US", 2, "", ""),
    i("KO", "KO", "Coca-Cola", Stock, "US", 2, "", ""),
    i("NFLX", "NFLX", "Netflix", Stock, "US", 2, "", ""),
    i("AMD", "AMD", "AMD", Stock, "US", 2, "", ""),
    i("INTC", "INTC", "Intel", Stock, "US", 2, "", ""),
    i("ORCL", "ORCL", "Oracle", Stock, "US", 2, "", ""),
    i("CRM", "CRM", "Salesforce", Stock, "US", 2, "", ""),
    i("GS", "GS", "Goldman Sachs", Stock, "US", 2, "", ""),
    i("DIS", "DIS", "Walt Disney", Stock, "US", 2, "", ""),
    i("BA", "BA", "Boeing", Stock, "US", 2, "", ""),
    i("BTCUSD", "BTC-USD", "Bitcoin", Crypto, "Crypto", 2, "", ""),
    i("ETHUSD", "ETH-USD", "Ethereum", Crypto, "Crypto", 2, "", ""),
    i("SOLUSD", "SOL-USD", "Solana", Crypto, "Crypto", 2, "", ""),
    i("XRPUSD", "XRP-USD", "XRP", Crypto, "Crypto", 4, "", ""),
    i("BNBUSD", "BNB-USD", "BNB", Crypto, "Crypto", 2, "", ""),
    i("ADAUSD", "ADA-USD", "Cardano", Crypto, "Crypto", 4, "", ""),
    i("DOGEUSD", "DOGE-USD", "Dogecoin", Crypto, "Crypto", 4, "", ""),
    i("AVAXUSD", "AVAX-USD", "Avalanche", Crypto, "Crypto", 2, "", ""),
    i("DOTUSD", "DOT-USD", "Polkadot", Crypto, "Crypto", 2, "", ""),
    i("LINKUSD", "LINK-USD", "Chainlink", Crypto, "Crypto", 2, "", ""),
    i("LTCUSD", "LTC-USD", "Litecoin", Crypto, "Crypto", 2, "", ""),
    i("TRXUSD", "TRX-USD", "TRON", Crypto, "Crypto", 4, "", ""),
];

pub fn instruments() -> &'static [Instrument] {
    INSTRUMENTS
}

/// By app symbol, Yahoo ticker or "EUR/USD" (case ignored).
pub fn find(s: &str) -> Option<&'static Instrument> {
    static IDX: OnceLock<HashMap<String, usize>> = OnceLock::new();
    let idx = IDX.get_or_init(|| {
        let mut h = HashMap::new();
        for (n, x) in INSTRUMENTS.iter().enumerate() {
            h.insert(x.symbol.to_uppercase(), n);
            h.insert(x.yahoo.to_uppercase(), n);
        }
        h
    });
    idx.get(&s.to_uppercase().replace('/', "")).map(|&n| &INSTRUMENTS[n])
}

pub fn by_category(c: Category) -> Vec<&'static Instrument> {
    INSTRUMENTS.iter().filter(|x| x.category == c).collect()
}

/// "EUR/USD" for pairs, the symbol otherwise.
pub fn display(symbol: &str) -> String {
    match find(symbol) {
        Some(x) if x.category == Category::Forex => format!("{}/{}", x.base, x.quote),
        Some(x) => x.symbol.to_string(),
        None => symbol.to_string(),
    }
}

pub fn major_currencies() -> [&'static str; 8] {
    ["USD", "EUR", "GBP", "JPY", "CHF", "CAD", "AUD", "NZD"]
}

/// App symbol of a symbol or Yahoo ticker (upper-cased input when unknown).
pub fn app_symbol(s: &str) -> String {
    find(s).map(|x| x.symbol.to_string()).unwrap_or_else(|| s.to_uppercase())
}
/// Yahoo ticker of an app symbol (the input when unknown).
pub fn yahoo_of(s: &str) -> String {
    find(s).map(|x| x.yahoo.to_string()).unwrap_or_else(|| s.to_string())
}
