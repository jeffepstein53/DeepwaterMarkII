//! The economies the app follows (82), grouped by region, with the institution that sets their policy rate (the Qt
//! app's macro/Registry). Shared by Economy › Macro (globe registry) and Global › Overview (Asset Registry panel).
//! The watch list (settings key `macro.watchlist`, ISO-2 codes comma-separated in the user's order) is the ☆ WATCH tab.
use dw_core::i18n::tr;
use dw_core::settings;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Region {
    America,
    Europe,
    Africa,
    Asia,
    Oceania,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Economy {
    pub iso2: &'static str,
    pub iso3: &'static str,
    /// Registry name (English key).
    pub name: &'static str,
    pub long_name: &'static str,
    pub region: Region,
    pub g20: bool,
    /// Central bank code when the app follows it: FED ECB BOE BOJ SNB BOC RBA RBNZ (euro members: ECB).
    pub bank: &'static str,
    pub bank_name: &'static str,
    /// BIS area code with a CBPOL policy-rate series, empty if none.
    pub bis: &'static str,
    /// OECD area code, empty if the OECD does not cover it.
    pub oecd: &'static str,
    pub currency: &'static str,
    pub lat: f64,
    pub lon: f64,
}

const fn e(iso2: &'static str, iso3: &'static str, name: &'static str, long_name: &'static str, region: Region, g20: bool, bank: &'static str,
    bank_name: &'static str, bis: &'static str, oecd: &'static str, currency: &'static str, lat: f64, lon: f64) -> Economy {
    Economy { iso2, iso3, name, long_name, region, g20, bank, bank_name, bis, oecd, currency, lat, lon }
}
use Region::*;
pub static ECONOMIES: &[Economy] = &[
    e("us", "USA", "United States", "United States of America", America, true, "FED", "Federal Reserve", "US", "USA", "USD", 39.0, -98.0),
    e("ca", "CAN", "Canada", "Canada", America, true, "BOC", "Bank of Canada", "CA", "CAN", "CAD", 57.0, -101.0),
    e("mx", "MEX", "Mexico", "Mexico", America, true, "", "Banco de México", "MX", "MEX", "MXN", 23.0, -102.0),
    e("br", "BRA", "Brazil", "Brazil", America, true, "", "Banco Central do Brasil", "BR", "BRA", "BRL", -10.0, -52.0),
    e("ar", "ARG", "Argentina", "Argentina", America, true, "", "Banco Central de la República Argentina", "AR", "ARG", "ARS", -35.0, -65.0),
    e("cl", "CHL", "Chile", "Chile", America, false, "", "Banco Central de Chile", "CL", "CHL", "CLP", -33.0, -71.0),
    e("co", "COL", "Colombia", "Colombia", America, false, "", "Banco de la República", "CO", "COL", "COP", 4.0, -73.0),
    e("pe", "PER", "Peru", "Peru", America, false, "", "Banco Central de Reserva del Perú", "PE", "", "PEN", -9.0, -75.0),
    e("uy", "URY", "Uruguay", "Uruguay", America, false, "", "Banco Central del Uruguay", "", "", "UYU", -33.0, -56.0),
    e("ec", "ECU", "Ecuador", "Ecuador", America, false, "", "", "", "", "USD", -1.5, -78.0),
    e("ve", "VEN", "Venezuela", "Venezuela", America, false, "", "Banco Central de Venezuela", "", "", "VES", 7.0, -66.0),
    e("cr", "CRI", "Costa Rica", "Costa Rica", America, false, "", "Banco Central de Costa Rica", "", "CRI", "CRC", 10.0, -84.0),
    e("pa", "PAN", "Panama", "Panama", America, false, "", "", "", "", "PAB", 8.5, -80.0),
    e("gt", "GTM", "Guatemala", "Guatemala", America, false, "", "Banco de Guatemala", "", "", "GTQ", 15.5, -90.0),
    e("do", "DOM", "Dominican Rep.", "Dominican Republic", America, false, "", "Banco Central de la República Dominicana", "", "", "DOP", 19.0, -70.5),
    e("jm", "JAM", "Jamaica", "Jamaica", America, false, "", "Bank of Jamaica", "", "", "JMD", 18.0, -77.3),
    e("ez", "EMU", "Euro Zone", "Euro Area", Europe, true, "ECB", "European Central Bank", "XM", "EA20", "EUR", 48.0, 9.0),
    e("de", "DEU", "Germany", "Germany", Europe, true, "ECB", "European Central Bank", "XM", "DEU", "EUR", 51.0, 10.0),
    e("fr", "FRA", "France", "France", Europe, true, "ECB", "European Central Bank", "XM", "FRA", "EUR", 46.5, 2.5),
    e("it", "ITA", "Italy", "Italy", Europe, true, "ECB", "European Central Bank", "XM", "ITA", "EUR", 42.5, 12.5),
    e("es", "ESP", "Spain", "Spain", Europe, true, "ECB", "European Central Bank", "XM", "ESP", "EUR", 40.0, -3.7),
    e("nl", "NLD", "Netherlands", "Netherlands", Europe, false, "ECB", "European Central Bank", "XM", "NLD", "EUR", 52.2, 5.5),
    e("be", "BEL", "Belgium", "Belgium", Europe, false, "ECB", "European Central Bank", "XM", "BEL", "EUR", 50.6, 4.6),
    e("at", "AUT", "Austria", "Austria", Europe, false, "ECB", "European Central Bank", "XM", "AUT", "EUR", 47.6, 14.1),
    e("ie", "IRL", "Ireland", "Ireland", Europe, false, "ECB", "European Central Bank", "XM", "IRL", "EUR", 53.2, -8.0),
    e("pt", "PRT", "Portugal", "Portugal", Europe, false, "ECB", "European Central Bank", "XM", "PRT", "EUR", 39.6, -8.0),
    e("gr", "GRC", "Greece", "Greece", Europe, false, "ECB", "European Central Bank", "XM", "GRC", "EUR", 39.0, 22.0),
    e("fi", "FIN", "Finland", "Finland", Europe, false, "ECB", "European Central Bank", "XM", "FIN", "EUR", 64.0, 26.0),
    e("sk", "SVK", "Slovakia", "Slovakia", Europe, false, "ECB", "European Central Bank", "XM", "SVK", "EUR", 48.7, 19.5),
    e("si", "SVN", "Slovenia", "Slovenia", Europe, false, "ECB", "European Central Bank", "XM", "SVN", "EUR", 46.1, 14.8),
    e("lt", "LTU", "Lithuania", "Lithuania", Europe, false, "ECB", "European Central Bank", "XM", "LTU", "EUR", 55.3, 23.9),
    e("lv", "LVA", "Latvia", "Latvia", Europe, false, "ECB", "European Central Bank", "XM", "LVA", "EUR", 56.9, 24.6),
    e("ee", "EST", "Estonia", "Estonia", Europe, false, "ECB", "European Central Bank", "XM", "EST", "EUR", 58.6, 25.0),
    e("hr", "HRV", "Croatia", "Croatia", Europe, false, "ECB", "European Central Bank", "XM", "HRV", "EUR", 45.1, 15.2),
    e("bg", "BGR", "Bulgaria", "Bulgaria", Europe, false, "ECB", "European Central Bank", "XM", "BGR", "EUR", 42.7, 25.5),
    e("gb", "GBR", "United Kingdom", "United Kingdom", Europe, true, "BOE", "Bank of England", "GB", "GBR", "GBP", 54.0, -2.0),
    e("ch", "CHE", "Switzerland", "Switzerland", Europe, true, "SNB", "Swiss National Bank", "CH", "CHE", "CHF", 46.8, 8.2),
    e("se", "SWE", "Sweden", "Sweden", Europe, false, "", "Sveriges Riksbank", "SE", "SWE", "SEK", 62.0, 15.0),
    e("no", "NOR", "Norway", "Norway", Europe, false, "", "Norges Bank", "NO", "NOR", "NOK", 61.0, 9.0),
    e("dk", "DNK", "Denmark", "Denmark", Europe, false, "", "Danmarks Nationalbank", "DK", "DNK", "DKK", 56.0, 10.0),
    e("pl", "POL", "Poland", "Poland", Europe, false, "", "Narodowy Bank Polski", "PL", "POL", "PLN", 52.0, 19.0),
    e("cz", "CZE", "Czechia", "Czech Republic", Europe, false, "", "Česká národní banka", "CZ", "CZE", "CZK", 49.8, 15.5),
    e("hu", "HUN", "Hungary", "Hungary", Europe, false, "", "Magyar Nemzeti Bank", "HU", "HUN", "HUF", 47.2, 19.5),
    e("ro", "ROU", "Romania", "Romania", Europe, false, "", "Banca Națională a României", "RO", "ROU", "RON", 45.9, 25.0),
    e("rs", "SRB", "Serbia", "Serbia", Europe, false, "", "National Bank of Serbia", "RS", "", "RSD", 44.0, 21.0),
    e("is", "ISL", "Iceland", "Iceland", Europe, false, "", "Seðlabanki Íslands", "IS", "ISL", "ISK", 65.0, -18.0),
    e("tr", "TUR", "Turkey", "Türkiye", Europe, true, "", "Central Bank of the Republic of Türkiye", "TR", "TUR", "TRY", 39.0, 35.0),
    e("ru", "RUS", "Russia", "Russian Federation", Europe, true, "", "Bank of Russia", "RU", "RUS", "RUB", 60.0, 90.0),
    e("za", "ZAF", "South Africa", "South Africa", Africa, true, "", "South African Reserve Bank", "ZA", "ZAF", "ZAR", -29.0, 25.0),
    e("ng", "NGA", "Nigeria", "Nigeria", Africa, false, "", "Central Bank of Nigeria", "", "", "NGN", 9.5, 8.0),
    e("eg", "EGY", "Egypt", "Egypt", Africa, false, "", "Central Bank of Egypt", "", "", "EGP", 26.5, 30.0),
    e("ma", "MAR", "Morocco", "Morocco", Africa, false, "", "Bank Al-Maghrib", "MA", "", "MAD", 31.8, -7.0),
    e("ke", "KEN", "Kenya", "Kenya", Africa, false, "", "Central Bank of Kenya", "", "", "KES", 0.5, 38.0),
    e("gh", "GHA", "Ghana", "Ghana", Africa, false, "", "Bank of Ghana", "", "", "GHS", 7.9, -1.0),
    e("dz", "DZA", "Algeria", "Algeria", Africa, false, "", "Banque d'Algérie", "", "", "DZD", 28.0, 2.6),
    e("et", "ETH", "Ethiopia", "Ethiopia", Africa, false, "", "National Bank of Ethiopia", "", "", "ETB", 9.0, 39.5),
    e("tn", "TUN", "Tunisia", "Tunisia", Africa, false, "", "Banque Centrale de Tunisie", "", "", "TND", 34.0, 9.5),
    e("ci", "CIV", "Côte d'Ivoire", "Côte d'Ivoire", Africa, false, "", "BCEAO", "", "", "XOF", 7.6, -5.5),
    e("cn", "CHN", "China", "People's Republic of China", Asia, true, "", "People's Bank of China", "CN", "CHN", "CNY", 35.0, 104.0),
    e("jp", "JPN", "Japan", "Japan", Asia, true, "BOJ", "Bank of Japan", "JP", "JPN", "JPY", 37.0, 139.0),
    e("in", "IND", "India", "India", Asia, true, "", "Reserve Bank of India", "IN", "IND", "INR", 22.0, 79.0),
    e("kr", "KOR", "South Korea", "Republic of Korea", Asia, true, "", "Bank of Korea", "KR", "KOR", "KRW", 36.5, 127.8),
    e("id", "IDN", "Indonesia", "Indonesia", Asia, true, "", "Bank Indonesia", "ID", "IDN", "IDR", -2.0, 118.0),
    e("sa", "SAU", "Saudi Arabia", "Saudi Arabia", Asia, true, "", "Saudi Central Bank", "SA", "SAU", "SAR", 24.0, 45.0),
    e("sg", "SGP", "Singapore", "Singapore", Asia, true, "", "Monetary Authority of Singapore", "", "", "SGD", 1.35, 103.8),
    e("hk", "HKG", "Hong Kong", "Hong Kong SAR, China", Asia, false, "", "Hong Kong Monetary Authority", "HK", "", "HKD", 22.3, 114.2),
    e("my", "MYS", "Malaysia", "Malaysia", Asia, false, "", "Bank Negara Malaysia", "MY", "", "MYR", 4.0, 102.0),
    e("th", "THA", "Thailand", "Thailand", Asia, false, "", "Bank of Thailand", "TH", "", "THB", 15.0, 101.0),
    e("ph", "PHL", "Philippines", "Philippines", Asia, false, "", "Bangko Sentral ng Pilipinas", "PH", "", "PHP", 12.0, 122.0),
    e("il", "ISR", "Israel", "Israel", Asia, false, "", "Bank of Israel", "IL", "ISR", "ILS", 31.4, 35.0),
    e("ae", "ARE", "U.A.E.", "United Arab Emirates", Asia, false, "", "Central Bank of the UAE", "", "", "AED", 24.0, 54.0),
    e("vn", "VNM", "Vietnam", "Viet Nam", Asia, false, "", "State Bank of Vietnam", "", "", "VND", 16.0, 107.0),
    e("pk", "PAK", "Pakistan", "Pakistan", Asia, false, "", "State Bank of Pakistan", "", "", "PKR", 30.0, 70.0),
    e("kw", "KWT", "Kuwait", "Kuwait", Asia, false, "", "Central Bank of Kuwait", "KW", "", "KWD", 29.3, 47.6),
    e("qa", "QAT", "Qatar", "Qatar", Asia, false, "", "Qatar Central Bank", "", "", "QAR", 25.3, 51.2),
    e("au", "AUS", "Australia", "Australia", Oceania, true, "RBA", "Reserve Bank of Australia", "AU", "AUS", "AUD", -25.0, 134.0),
    e("fj", "FJI", "Fiji", "Fiji", Oceania, false, "", "Reserve Bank of Fiji", "", "", "FJD", -17.8, 178.0),
    e("nc", "NCL", "New Caledonia", "New Caledonia", Oceania, false, "", "", "", "", "XPF", -21.3, 165.5),
    e("nz", "NZL", "New Zealand", "New Zealand", Oceania, false, "RBNZ", "Reserve Bank of New Zealand", "NZ", "NZL", "NZD", -41.5, 173.0),
    e("pg", "PNG", "Papua New Guinea", "Papua New Guinea", Oceania, false, "", "Bank of Papua New Guinea", "", "", "PGK", -6.5, 145.0),
    e("sb", "SLB", "Solomon Is.", "Solomon Islands", Oceania, false, "", "Central Bank of Solomon Islands", "", "", "SBD", -9.6, 160.0),
    e("vu", "VUT", "Vanuatu", "Vanuatu", Oceania, false, "", "Reserve Bank of Vanuatu", "", "", "VUV", -16.0, 167.5),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
pub enum Group {
    G20,
    America,
    Europe,
    Africa,
    Asia,
    Oceania,
    Watch,
}
pub const GROUPS: [Group; 7] = [Group::G20, Group::America, Group::Europe, Group::Africa, Group::Asia, Group::Oceania, Group::Watch];

pub fn economies() -> &'static [Economy] {
    ECONOMIES
}
/// Case-insensitive; also accepts ISO-3 and "EU"/"EA".
pub fn economy(code: &str) -> Option<&'static Economy> {
    let c = code.to_lowercase();
    if let Some(e) = ECONOMIES.iter().find(|e| e.iso2 == c) {
        return Some(e);
    }
    if matches!(c.as_str(), "eu" | "ea" | "xm" | "emu" | "ea20") {
        return economy("ez");
    }
    if c == "uk" {
        return economy("gb");
    }
    ECONOMIES.iter().find(|e| e.iso3.eq_ignore_ascii_case(code))
}
pub fn economy_for_currency(ccy: &str) -> Option<&'static Economy> {
    let c = ccy.to_uppercase();
    if c == "EUR" {
        return economy("ez");
    }
    if c == "USD" {
        return economy("us");
    }
    ECONOMIES.iter().find(|e| e.currency == c)
}
pub fn registry(g: Group) -> Vec<&'static Economy> {
    match g {
        Group::G20 => ["us", "ez", "cn", "jp", "de", "gb", "fr", "in", "it", "br", "ca", "kr", "ru", "es", "au", "mx", "id", "tr", "ch", "sa", "ar", "za", "sg"]
            .iter()
            .filter_map(|c| economy(c))
            .collect(),
        Group::Watch => watchlist().iter().filter_map(|c| economy(c)).collect(),
        _ => {
            let r = match g {
                Group::America => America,
                Group::Europe => Europe,
                Group::Africa => Africa,
                Group::Asia => Asia,
                _ => Oceania,
            };
            let mut out: Vec<&Economy> = ECONOMIES.iter().filter(|e| e.region == r).collect();
            if r == Oceania {
                out.sort_by(|a, b| a.name.cmp(b.name));
            }
            out
        }
    }
}
pub fn group_label(g: Group) -> String {
    match g {
        Group::G20 => "★ G20".into(),
        Group::America => tr("economy", "AMERICA"),
        Group::Europe => tr("economy", "EUROPE"),
        Group::Africa => tr("economy", "AFRICA"),
        Group::Asia => tr("economy", "ASIA"),
        Group::Oceania => tr("economy", "OCEANIA"),
        Group::Watch => format!("☆ {}", tr("economy", "WATCH")),
    }
}
pub fn region_name(r: Region) -> String {
    tr("economy", match r {
        America => "America",
        Europe => "Europe",
        Africa => "Africa",
        Asia => "Asia",
        Oceania => "Oceania",
    })
}
pub fn is_euro_member(e: &Economy) -> bool {
    e.bank == "ECB" && e.iso2 != "ez"
}
/// Bank code, else "BIS" when BIS publishes its rate, else "WB".
pub fn rate_badge(e: &Economy) -> String {
    if !e.bank.is_empty() {
        e.bank.into()
    } else if !e.bis.is_empty() {
        "BIS".into()
    } else {
        "WB".into()
    }
}
pub fn has_policy_rate(e: &Economy) -> bool {
    !e.bank.is_empty() || !e.bis.is_empty()
}

pub fn watchlist() -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for c in settings::string("macro.watchlist", "").split(',') {
        if let Some(e) = economy(c.trim()) {
            if !out.iter().any(|x| x == e.iso2) {
                out.push(e.iso2.into());
            }
        }
    }
    out
}
pub fn toggle_watch(code: &str) -> Vec<String> {
    let Some(e) = economy(code) else { return watchlist() };
    let mut w = watchlist();
    if let Some(p) = w.iter().position(|x| x == e.iso2) {
        w.remove(p);
    } else {
        w.push(e.iso2.into());
    }
    settings::set_value("macro.watchlist", serde_json::Value::String(w.join(",")));
    dw_core::events::emit("macro.watchlist", &w);
    w
}

/// Flags of public/macro/flags (the Qt app's resources/macro/flags), used before public/flags.
pub const MACRO_FLAGS: &[&str] = &["bg", "ci", "cr", "do", "dz", "ec", "ee", "eg", "et", "fj", "gh", "gt", "hr", "is", "jm", "ke", "kw", "lt", "lv", "ma",
    "nc", "ng", "pa", "pe", "pg", "pk", "qa", "ro", "rs", "sb", "si", "sk", "tn", "uy", "ve", "vn", "vu"];

/// An economy with its names in the interface language.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EconomyView {
    #[serde(flatten)]
    pub economy: Economy,
    pub display_name: String,
    pub display_long_name: String,
    pub display_bank_name: String,
    pub badge: String,
    pub has_policy_rate: bool,
    pub euro_member: bool,
    pub region_name: String,
    /// The flag file in public/: "/flags/us.svg", or "/macro/flags/fj.svg" for the smaller countries.
    pub flag: String,
}
pub fn view(e: &Economy) -> EconomyView {
    let iso = if e.iso2 == "ez" { "eu" } else { e.iso2 };
    let flag = if MACRO_FLAGS.contains(&iso) { format!("/macro/flags/{iso}.svg") } else { format!("/flags/{iso}.svg") };
    EconomyView {
        economy: e.clone(),
        display_name: tr("economy", e.name),
        display_long_name: tr("economy", e.long_name),
        display_bank_name: if e.bank_name.is_empty() { String::new() } else { tr("economy", e.bank_name) },
        badge: rate_badge(e),
        has_policy_rate: has_policy_rate(e),
        euro_member: is_euro_member(e),
        region_name: region_name(e.region),
        flag,
    }
}
