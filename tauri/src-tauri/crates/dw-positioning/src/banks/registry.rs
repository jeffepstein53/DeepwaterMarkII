//! Banks known to the app (port of the Qt app's src/banks/Registry): the systemic-bank registry (total assets from SEC
//! EDGAR XBRL filings) and the banks whose research the app reads or links to.
//!
//! Total assets: the latest "Assets" fact of each bank's filings (us-gaap for US GAAP filers, ifrs-full for IFRS filers:
//! 10-K/10-Q, 20-F, 40-F/6-K), from data.sec.gov companyconcept. Values are in the filing currency.
use chrono::NaiveDate;
use dw_core::i18n::tr;
use dw_core::net;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Region {
    Americas,
    Europe,
    Asia,
}

/// How the app may use a bank's research (from its website terms, checked 2026-11).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Use {
    /// Notes listed, PDFs cached and shown in the app, forecasts parsed.
    Full,
    /// Only a link to the bank's own research page (terms forbid copying / reuse).
    LinkOnly,
    /// Not even linked: terms forbid automated access, deep links or citing, or the research is behind a login.
    Excluded,
    /// Not a research source (registry only).
    None,
}

/// Plain monogram tile (no trademark artwork is bundled): colour tile + initials, or a simple shape
/// (0 text, 1 ring, 2 bar, 3 dot, 4 flat square).
#[derive(Clone, Debug, Serialize)]
pub struct Logo {
    pub bg: &'static str,
    pub fg: &'static str,
    pub mark: &'static str,
    pub shape: u8,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bank {
    pub id: &'static str,
    /// "JPMORGAN" as shown in the registry.
    pub name: &'static str,
    pub legal_name: &'static str,
    pub short_name: &'static str,
    pub ticker: &'static str,
    /// SEC EDGAR CIK, 0 when the bank does not file with the SEC.
    pub cik: u32,
    pub taxonomy: &'static str,
    pub currency: &'static str,
    pub region: Region,
    pub country: &'static str,
    /// English (marked for translation, context "banks").
    pub city: &'static str,
    pub lat: f64,
    pub lon: f64,
    pub systemic: bool,
    /// FSB G-SIB list note (English, context "banks"), empty when none.
    pub fsb: &'static str,
    pub research: Use,
    pub research_name: &'static str,
    pub research_url: &'static str,
    /// Why it is included / excluded (English, context "banks").
    pub research_why: &'static str,
    pub logo: Logo,
}

const G: &str = "FSB G-SIB (Nov 2024 list)";
const N: &str = "Not on the FSB G-SIB list (domestic systemic bank)";

#[allow(clippy::too_many_arguments)]
const fn mk(id: &'static str, name: &'static str, legal: &'static str, short_name: &'static str, ticker: &'static str, cik: u32, taxonomy: &'static str,
    currency: &'static str, region: Region, country: &'static str, city: &'static str, lat: f64, lon: f64, systemic: bool, fsb: &'static str,
    bg: &'static str, fg: &'static str, mark: &'static str, shape: u8) -> Bank {
    Bank { id, name, legal_name: legal, short_name, ticker, cik, taxonomy, currency, region, country, city, lat, lon, systemic, fsb,
        research: Use::None, research_name: "", research_url: "", research_why: "", logo: Logo { bg, fg, mark, shape } }
}

fn build() -> Vec<Bank> {
    use Region::*;
    let mut l = vec![
        mk("jpm", "JPMORGAN", "JPMorgan Chase & Co.", "JPM", "JPM", 19617, "us-gaap", "USD", Americas, "us", "New York", 40.7557, -73.9755, true, G, "#6e4b33", "#f3e6d6", "J", 0),
        mk("bac", "BANK OF AMERICA", "Bank of America Corp.", "BOFA", "BAC", 70858, "us-gaap", "USD", Americas, "us", "Charlotte", 35.2271, -80.8431, true, G, "#f6f6f6", "#d4202c", "BA", 0),
        mk("c", "CITI", "Citigroup Inc.", "CITI", "C", 831001, "us-gaap", "USD", Americas, "us", "New York", 40.7206, -74.0110, true, G, "#f6f6f6", "#1a5fb4", "citi", 0),
        mk("wfc", "WELLS FARGO", "Wells Fargo & Company", "WFC", "WFC", 72971, "us-gaap", "USD", Americas, "us", "San Francisco", 37.7924, -122.4005, true, G, "#d71e28", "#ffcd41", "WF", 0),
        mk("gs", "GOLDMAN SACHS", "The Goldman Sachs Group, Inc.", "GS", "GS", 886982, "us-gaap", "USD", Americas, "us", "New York", 40.7145, -74.0146, true, G, "#f6f6f6", "#4b6c94", "GS", 0),
        mk("ms", "MORGAN STANLEY", "Morgan Stanley", "MS", "MS", 895421, "us-gaap", "USD", Americas, "us", "New York", 40.7601, -73.9857, true, G, "#f6f6f6", "#1c3f74", "MS", 0),
        mk("ry", "RBC", "Royal Bank of Canada", "RBC", "RY", 1000275, "ifrs-full", "CAD", Americas, "ca", "Toronto", 43.6490, -79.3810, true, G, "#005daa", "#ffd200", "RBC", 0),
        mk("td", "TD", "The Toronto-Dominion Bank", "TD", "TD", 947263, "ifrs-full", "CAD", Americas, "ca", "Toronto", 43.6475, -79.3810, true, G, "#2e8b32", "#ffffff", "TD", 0),
        mk("hsbc", "HSBC", "HSBC Holdings plc", "HSBC", "HSBC", 1089113, "ifrs-full", "USD", Europe, "gb", "London", 51.5048, -0.0195, true, G, "#f6f6f6", "#db0011", "◆", 0),
        mk("bcs", "BARCLAYS", "Barclays PLC", "BARCLAYS", "BCS", 312069, "ifrs-full", "GBP", Europe, "gb", "London", 51.5050, -0.0170, true, G, "#00aeef", "#ffffff", "B", 0),
        mk("lyg", "LLOYDS", "Lloyds Banking Group plc", "LLOYDS", "LYG", 1160106, "ifrs-full", "GBP", Europe, "gb", "London", 51.5152, -0.0920, true, N, "#f6f6f6", "#111111", "L", 0),
        mk("nwg", "NATWEST", "NatWest Group plc", "NATWEST", "NWG", 844150, "ifrs-full", "GBP", Europe, "gb", "Edinburgh", 55.9533, -3.1883, true, N, "#42145f", "#e90c2e", "N", 0),
        mk("db", "DEUTSCHE BANK", "Deutsche Bank AG", "DB", "DB", 1159508, "ifrs-full", "EUR", Europe, "de", "Frankfurt", 50.1109, 8.6700, true, G, "#f6f6f6", "#0018a8", "/", 0),
        mk("ubs", "UBS", "UBS Group AG", "UBS", "UBS", 1610520, "ifrs-full", "USD", Europe, "ch", "Zurich", 47.3700, 8.5390, true, G, "#f6f6f6", "#e60000", "UBS", 0),
        mk("san", "SANTANDER", "Banco Santander, S.A.", "SANTANDER", "SAN", 891478, "ifrs-full", "EUR", Europe, "es", "Madrid", 40.4000, -3.8700, true, G, "#ec0000", "#ffffff", "S", 0),
        mk("bbva", "BBVA", "Banco Bilbao Vizcaya Argentaria, S.A.", "BBVA", "BBVA", 842180, "ifrs-full", "EUR", Europe, "es", "Bilbao", 43.2630, -2.9350, true, N, "#f6f6f6", "#004481", "BB", 0),
        mk("ing", "ING", "ING Groep N.V.", "ING", "ING", 1039765, "ifrs-full", "EUR", Europe, "nl", "Amsterdam", 52.3360, 4.8900, true, G, "#ff6200", "#ffffff", "ING", 0),
        mk("mufg", "MUFG", "Mitsubishi UFJ Financial Group, Inc.", "MUFG", "MUFG", 67088, "us-gaap", "JPY", Asia, "jp", "Tokyo", 35.6812, 139.7600, true, G, "#f6f6f6", "#e60000", "", 1),
        mk("smfg", "SMBC GROUP", "Sumitomo Mitsui Financial Group, Inc.", "SMBC", "SMFG", 1022837, "ifrs-full", "JPY", Asia, "jp", "Tokyo", 35.6860, 139.7580, true, G, "#f6f6f6", "#c8102e", "", 3),
        mk("mfg", "MIZUHO", "Mizuho Financial Group, Inc.", "MIZUHO", "MFG", 1335730, "us-gaap", "JPY", Asia, "jp", "Tokyo", 35.6860, 139.7700, true, G, "#f6f6f6", "#1b2a7a", "M", 0),
        mk("nmr", "NOMURA", "Nomura Holdings, Inc.", "NOMURA", "NMR", 1163653, "us-gaap", "JPY", Asia, "jp", "Tokyo", 35.6800, 139.7720, true, N, "#e60012", "#ffffff", "", 4),
        // Research-only banks (not in the 21-bank registry)
        mk("danske", "DANSKE BANK", "Danske Bank A/S", "DANSKE", "", 0, "", "DKK", Europe, "dk", "Copenhagen", 55.6800, 12.5900, false, "", "#f6f6f6", "#003755", "", 2),
        mk("kbc", "KBC", "KBC Group NV", "KBC", "", 0, "", "EUR", Europe, "be", "Brussels", 50.8600, 4.3500, false, "", "#00aeef", "#ffffff", "KBC", 0),
        mk("bnp", "BNP PARIBAS", "BNP Paribas SA", "BNP", "", 0, "", "EUR", Europe, "fr", "Paris", 48.8700, 2.3300, false, "", "#00915a", "#ffffff", "BNP", 0),
        mk("wbc", "WESTPAC", "Westpac Banking Corporation", "WESTPAC", "", 0, "", "AUD", Asia, "au", "Sydney", -33.8650, 151.2090, false, "", "#da1710", "#ffffff", "W", 0),
        mk("abn", "ABN AMRO", "ABN AMRO Bank N.V.", "ABN AMRO", "", 0, "", "EUR", Europe, "nl", "Amsterdam", 52.3380, 4.8720, false, "", "#00857a", "#f2c500", "AA", 0),
        mk("swed", "SWEDBANK", "Swedbank AB", "SWEDBANK", "", 0, "", "SEK", Europe, "se", "Stockholm", 59.3500, 18.0300, false, "", "#ff5f00", "#ffffff", "S", 0),
        mk("cagr", "CREDIT AGRICOLE", "Crédit Agricole S.A.", "CA", "", 0, "", "EUR", Europe, "fr", "Montrouge", 48.8160, 2.3160, false, "", "#006a4e", "#ffffff", "CA", 0),
        mk("cbk", "COMMERZBANK", "Commerzbank AG", "CBK", "", 0, "", "EUR", Europe, "de", "Frankfurt", 50.1100, 8.6740, false, "", "#ffcc00", "#002e3c", "C", 0),
        mk("socgen", "SOCIETE GENERALE", "Société Générale S.A.", "SG", "", 0, "", "EUR", Europe, "fr", "Paris", 48.8900, 2.2400, false, "", "#e60028", "#ffffff", "SG", 0),
        mk("ucg", "UNICREDIT", "UniCredit S.p.A.", "UNICREDIT", "", 0, "", "EUR", Europe, "it", "Milan", 45.4840, 9.1900, false, "", "#e2001a", "#ffffff", "U", 0),
        mk("nordea", "NORDEA", "Nordea Bank Abp", "NORDEA", "", 0, "", "EUR", Europe, "fi", "Helsinki", 60.1700, 24.9400, false, "", "#0000a0", "#ffffff", "N", 0),
        mk("seb", "SEB", "Skandinaviska Enskilda Banken AB", "SEB", "", 0, "", "SEK", Europe, "se", "Stockholm", 59.3330, 18.0700, false, "", "#60cd18", "#ffffff", "SEB", 0),
        mk("dnb", "DNB", "DNB Bank ASA", "DNB", "", 0, "", "NOK", Europe, "no", "Oslo", 59.9080, 10.7600, false, "", "#007272", "#ffffff", "DNB", 0),
        mk("bns", "SCOTIABANK", "The Bank of Nova Scotia", "SCOTIA", "", 0, "", "CAD", Americas, "ca", "Toronto", 43.6490, -79.3790, false, "", "#ec111a", "#ffffff", "S", 0),
        mk("cibc", "CIBC", "Canadian Imperial Bank of Commerce", "CIBC", "", 0, "", "CAD", Americas, "ca", "Toronto", 43.6480, -79.3800, false, "", "#c41f3e", "#ffffff", "CIBC", 0),
    ];
    let mut set = |id: &str, u: Use, name: &'static str, url: &'static str, why: &'static str| {
        for b in l.iter_mut().filter(|b| b.id == id) {
            b.research = u;
            b.research_name = name;
            b.research_url = url;
            b.research_why = why;
        }
    };
    use Use::*;
    set("ing", Full, "ING THINK", "https://think.ing.com/",
        "Terms of use: ING grants a licence to use, distribute and reproduce its content when ING Bank N.V. is named as copyright owner");
    // Links only: terms forbid reproduction / redistribution (checked 2026-11-14)
    set("danske", LinkOnly, "DANSKE BANK RESEARCH", "https://research.danskebank.com/research/",
        "\"Any duplication or redistribution of the information on this site is prohibited\"; notes load through a private API");
    set("bnp", LinkOnly, "BNP PARIBAS ECONOMIC RESEARCH", "https://economic-research.bnpparibas.com/",
        "Terms: content may not be copied, downloaded or reproduced without written permission");
    set("wbc", LinkOnly, "WESTPAC IQ", "https://www.westpaciq.com.au/economics",
        "Material may not be copied or distributed to any other party without written permission");
    set("abn", LinkOnly, "ABN AMRO RESEARCH", "https://www.abnamro.com/research/en/our-research",
        "Commercial use needs permission; the PDFs may not be reproduced or redistributed");
    set("swed", LinkOnly, "SWEDBANK MACRO RESEARCH", "https://www.swedbank-research.com/english/archive.csp",
        "\"This material may not be reproduced without permission from Swedbank Macro Research\"");
    set("cagr", LinkOnly, "CREDIT AGRICOLE ECONOMIC RESEARCH", "https://etudes-economiques.credit-agricole.com/",
        "Any reproduction of the site, in whole or in part, is forbidden");
    set("cbk", LinkOnly, "COMMERZBANK RESEARCH", "https://www.commerzbank.de/group/research/",
        "Any reproduction of information or data is prohibited without prior consent (forecast PDF public, not parsed)");
    set("socgen", LinkOnly, "SOCIETE GENERALE ECONOMIC RESEARCH", "https://www.societegenerale.com/en/economic-research",
        "Any reproduction, including caching, is prohibited");
    set("ucg", LinkOnly, "UNICREDIT INVESTMENT INSTITUTE", "https://the-investment-institute.unicredit.eu/",
        "Contents may not be reproduced without written authorisation, personal use only");
    set("nordea", LinkOnly, "NORDEA ECONOMIC OUTLOOK", "https://www.nordea.com/en/economic-outlook",
        "Reproduction or storage forbidden except personal use; no parseable public table");
    set("seb", LinkOnly, "SEB RESEARCH", "https://research.sebgroup.com/",
        "Reproduction subject to the originator's consent; data only through an API that robots.txt disallows");
    set("dnb", LinkOnly, "DNB CARNEGIE ECONOMIC OUTLOOK", "https://www.dnb.no/en/markets/research/economic-outlook",
        "Site terms allow reproduction with DNB named as source, but the PDFs restrict reuse and robots.txt disallows *.pdf (borderline: ask DNB)");
    set("bns", LinkOnly, "SCOTIABANK ECONOMICS", "https://www.scotiabank.com/ca/en/about/economics/forecast-snapshot.html",
        "Copying only for personal use; forecast tables may not be reproduced without written consent");
    set("cibc", LinkOnly, "CIBC ECONOMICS", "https://thoughtleadership.cibc.com/series/cibc-economics/",
        "May not be copied or downloaded for public or commercial purposes without written permission");
    set("wfc", LinkOnly, "WELLS FARGO ECONOMICS", "https://www.wellsfargo.com/cib/insights/economics/",
        "Reports may not be redistributed; downloads for personal or internal business purposes only");
    set("jpm", LinkOnly, "J.P. MORGAN ASSET MANAGEMENT", "https://am.jpmorgan.com/us/en/asset-management/adv/insights/market-insights/guide-to-the-markets/",
        "May not be copied, transmitted or stored for subsequent use without written consent");
    set("ms", LinkOnly, "MORGAN STANLEY INSIGHTS", "https://www.morganstanley.com/insights", "Personal and non-commercial use only");
    set("bac", LinkOnly, "BANK OF AMERICA INSTITUTE", "https://institute.bankofamerica.com/economic-insights.html",
        "Bank of America terms forbid republishing or redistributing the content");
    set("bcs", LinkOnly, "BARCLAYS INSIGHTS", "https://www.ib.barclays/our-insights.html",
        "No copying or commercial use of information or data without written permission; research behind a login");
    // Excluded: automated access, deep links or citing forbidden by name, or no public content
    set("kbc", Excluded, "KBC ECONOMICS", "", "Terms forbid transfer or reproduction and even deep links without consent");
    set("mufg", Excluded, "MUFG RESEARCH", "", "Research \"may not be quoted, circulated or otherwise referred to\" without written consent");
    set("db", Excluded, "DEUTSCHE BANK RESEARCH", "", "Terms forbid scraping, extracting or downloading by any automated program");
    set("td", Excluded, "TD ECONOMICS", "", "Terms forbid copying content by robot, spider, scraper or any automated means");
    set("ry", Excluded, "RBC ECONOMICS", "", "Terms forbid gathering or extracting content by spiders or screen scraping");
    set("gs", Excluded, "GOLDMAN SACHS INSIGHTS", "", "Terms forbid robots or spiders that retrieve, index or scrape the site");
    set("c", Excluded, "CITI INSTITUTE", "", "Terms: data scraping is strictly prohibited");
    set("ubs", Excluded, "UBS", "", "ubs.com refused the app's requests (HTTP 403)");
    set("hsbc", Excluded, "HSBC GLOBAL RESEARCH", "", "Research behind a client login; website terms not verified");
    l
}

pub fn all() -> &'static [Bank] {
    static L: OnceLock<Vec<Bank>> = OnceLock::new();
    L.get_or_init(build)
}
/// Registry rows in display order (US, Canada, UK, Europe, Japan).
pub fn systemic() -> Vec<&'static Bank> {
    all().iter().filter(|b| b.systemic).collect()
}
pub fn research_banks(u: Use) -> Vec<&'static Bank> {
    all().iter().filter(|b| b.research == u).collect()
}
/// By id, US ticker or short name (case ignored).
pub fn bank(key: &str) -> Option<&'static Bank> {
    let k = key.to_lowercase();
    all().iter().find(|b| b.id == k || b.ticker.to_lowercase() == k || b.short_name.to_lowercase() == k)
}

/// A bank with its texts in the interface language.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BankView {
    #[serde(flatten)]
    pub bank: Bank,
    pub city_text: String,
    pub fsb_text: String,
    pub research_why_text: String,
    pub region_text: String,
}
pub fn view(b: &Bank) -> BankView {
    let t = |s: &str| if s.is_empty() { String::new() } else { tr("banks", s) };
    BankView {
        bank: b.clone(),
        city_text: t(b.city),
        fsb_text: t(b.fsb),
        research_why_text: t(b.research_why),
        region_text: tr("banks", match b.region { Region::Americas => "Americas", Region::Europe => "Europe", Region::Asia => "Asia" }),
    }
}

/// "$5.09T", "C$2.34T", "£944B", "¥426T"; "—" when unknown.
pub fn money_short(v: Option<f64>, ccy: &str) -> String {
    let Some(v) = v.filter(|v| v.is_finite()) else { return "—".into() };
    let sym = match ccy {
        "USD" => "$".to_string(),
        "CAD" => "C$".into(),
        "GBP" => "£".into(),
        "EUR" => "€".into(),
        "JPY" => "¥".into(),
        "CHF" => "CHF ".into(),
        c => format!("{c} "),
    };
    let (mut x, mut suf) = (v, "");
    if x >= 1e12 {
        x /= 1e12;
        suf = "T";
    } else if x >= 1e9 {
        x /= 1e9;
        suf = "B";
    } else if x >= 1e6 {
        x /= 1e6;
        suf = "M";
    }
    let dec = if x >= 100.0 { 0 } else if x >= 10.0 { 1 } else { 2 };
    format!("{sym}{x:.dec$}{suf}")
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Assets {
    pub value: Option<f64>,
    pub currency: String,
    /// Balance sheet date.
    pub as_of: Option<NaiveDate>,
    /// 10-Q, 10-K, 20-F, 6-K
    pub form: String,
    pub filed: Option<NaiveDate>,
    /// "$5.09T"
    pub text: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Filing {
    pub bank_id: String,
    /// 10-K, 10-Q, 20-F, 40-F, 6-K, 8-K
    pub form: String,
    pub filed: Option<NaiveDate>,
    pub description: String,
    /// Primary document on www.sec.gov (opened in the browser).
    pub url: String,
}

#[derive(Default)]
struct Reg {
    assets: HashMap<String, Assets>,
    filings: HashMap<String, Vec<Filing>>,
    /// Per bank id: when its assets / filings were last asked, and whether SEC answered.
    assets_asked: HashMap<&'static str, Asked>,
    filings_asked: HashMap<&'static str, Asked>,
}

/// A bank's last request to SEC: `at_ms` is set when it starts (so a request in flight is not asked twice) and again
/// when it is answered.
#[derive(Clone, Copy, Debug, Default)]
struct Asked {
    at_ms: i64,
    ok: bool,
}
/// An answer is kept a day (the data is one day old at most); a failure (offline, SEC refusing) is asked again after
/// 10 minutes, not at every call nor never.
const TTL_MS: i64 = 24 * 3600 * 1000;
const RETRY_MS: i64 = 10 * 60 * 1000;

fn due(a: Option<&Asked>, now_ms: i64) -> bool {
    a.is_none_or(|a| now_ms - a.at_ms >= if a.ok { TTL_MS } else { RETRY_MS })
}
fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
/// The systemic SEC filers due for a request (marked asked now), from the map `pick` chooses.
fn take_due(pick: fn(&mut Reg) -> &mut HashMap<&'static str, Asked>) -> Vec<&'static Bank> {
    let now = now_ms();
    let mut r = reg().lock();
    let asked = pick(&mut r);
    all()
        .iter()
        .filter(|b| b.systemic && b.cik != 0)
        .filter(|b| {
            let d = due(asked.get(b.id), now);
            if d {
                asked.insert(b.id, Asked { at_ms: now, ok: false });
            }
            d
        })
        .collect()
}
fn answered(pick: fn(&mut Reg) -> &mut HashMap<&'static str, Asked>, id: &'static str, ok: bool) {
    pick(&mut reg().lock()).insert(id, Asked { at_ms: now_ms(), ok });
}
fn reg() -> &'static Mutex<Reg> {
    static R: OnceLock<Mutex<Reg>> = OnceLock::new();
    R.get_or_init(Default::default)
}

pub const ASSETS_SOURCE: &str = "SEC EDGAR XBRL (data.sec.gov companyconcept)";

/// The latest Assets fact of a companyconcept answer: preferred unit = the filing currency, else the most recent fact.
pub fn parse_assets(body: &[u8], ccy: &str) -> Assets {
    let mut best = Assets::default();
    let v: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let Some(units) = v.get("units").and_then(|u| u.as_object()) else { return best };
    for (unit, facts) in units {
        for o in facts.as_array().into_iter().flatten() {
            let form = o.get("form").and_then(|f| f.as_str()).unwrap_or("");
            if !matches!(form, "10-K" | "10-Q" | "20-F" | "40-F" | "6-K") {
                continue;
            }
            let date = |k: &str| o.get(k).and_then(|f| f.as_str()).and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok());
            let (end, filed) = (date("end"), date("filed"));
            let preferred = unit == ccy;
            let better = best.value.is_none()
                || end > best.as_of
                || (end == best.as_of && preferred && best.currency != ccy)
                || (end == best.as_of && filed > best.filed && *unit == best.currency);
            if better {
                best.value = o.get("val").and_then(|x| x.as_f64());
                best.currency = unit.clone();
                best.as_of = end;
                best.form = form.into();
                best.filed = filed;
            }
        }
    }
    best.text = money_short(best.value, &best.currency);
    best
}

/// EDGAR total assets: one request per filer, paced; served from cache within a day. Each call asks again the banks
/// whose answer is a day old or whose last request failed 10 minutes ago or more; `banks` events as answers land.
pub fn refresh_assets() {
    for b in take_due(|r| &mut r.assets_asked) {
        tokio::spawn(async move {
            let url = format!("https://data.sec.gov/api/xbrl/companyconcept/CIK{:010}/{}/Assets.json", b.cik, b.taxonomy);
            let rep = net::fetch(dw_equities::funds::sec_request(url).ttl(24 * 3600).header("Accept", "application/json")).await;
            answered(|r| &mut r.assets_asked, b.id, rep.ok());
            if rep.ok() {
                let body = rep.body.clone();
                let ccy = b.currency;
                if let Ok(a) = tokio::task::spawn_blocking(move || parse_assets(&body, ccy)).await {
                    if a.value.is_some() {
                        reg().lock().assets.insert(b.id.to_string(), a);
                    }
                }
            }
            dw_core::events::emit("banks", serde_json::json!({ "kind": "assets" }));
        });
    }
}

pub fn assets() -> HashMap<String, Assets> {
    reg().lock().assets.clone()
}

/// Recent periodic and current reports of a submissions answer (at most 40).
pub fn parse_filings(id: &str, cik: u32, body: &[u8]) -> Vec<Filing> {
    let v: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    // the columns read in place (a bank's submissions list a thousand filings)
    let recent = v.pointer("/filings/recent");
    let col = |k: &str| -> &[Value] { recent.and_then(|r| r.get(k)).and_then(|x| x.as_array()).map(|a| a.as_slice()).unwrap_or(&[]) };
    let (form, date, acc, doc, desc) = (col("form"), col("filingDate"), col("accessionNumber"), col("primaryDocument"), col("primaryDocDescription"));
    let s = |a: &[Value], i: usize| a.get(i).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let mut out = vec![];
    for i in 0..form.len() {
        if out.len() >= 40 {
            break;
        }
        let f = s(&form, i);
        if !["10-K", "10-Q", "20-F", "40-F", "6-K", "8-K"].contains(&f.as_str()) {
            continue;
        }
        out.push(Filing {
            bank_id: id.into(),
            form: f,
            filed: NaiveDate::parse_from_str(&s(&date, i), "%Y-%m-%d").ok(),
            description: s(&desc, i),
            url: format!("https://www.sec.gov/Archives/edgar/data/{cik}/{}/{}", s(&acc, i).replace('-', ""), s(&doc, i)),
        });
    }
    out
}

/// Recent filings of the registry banks (data.sec.gov submissions, cached 1 day). Asked again as the assets are.
pub fn refresh_filings() {
    for b in take_due(|r| &mut r.filings_asked) {
        tokio::spawn(async move {
            let rep = net::fetch(dw_equities::funds::sec_request(format!("https://data.sec.gov/submissions/CIK{:010}.json", b.cik)).ttl(24 * 3600)).await;
            answered(|r| &mut r.filings_asked, b.id, rep.ok());
            if !rep.ok() {
                return;
            }
            let body = rep.body.clone();
            if let Ok(f) = tokio::task::spawn_blocking(move || parse_filings(b.id, b.cik, &body)).await {
                reg().lock().filings.insert(b.id.to_string(), f);
                dw_core::events::emit("banks", serde_json::json!({ "kind": "filings" }));
            }
        });
    }
}

/// Newest first.
pub fn filings() -> Vec<Filing> {
    let mut out: Vec<Filing> = reg().lock().filings.values().flatten().cloned().collect();
    out.sort_by(|a, b| b.filed.cmp(&a.filed));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registry_and_money() {
        crate::test_env();
        assert_eq!(systemic().len(), 21);
        assert_eq!(all().len(), 36);
        assert_eq!(bank("JPM").unwrap().id, "jpm");
        assert_eq!(bank("danske").unwrap().research, Use::LinkOnly);
        assert_eq!(research_banks(Use::Full).len(), 1);
        assert_eq!(money_short(Some(5.09e12), "USD"), "$5.09T");
        assert_eq!(money_short(Some(944e9), "GBP"), "£944B");
        assert_eq!(money_short(Some(23.4e9), "SEK"), "SEK 23.4B");
        assert_eq!(money_short(None, "USD"), "—");
    }
    #[test]
    fn assets_and_filings() {
        crate::test_env();
        let b = br#"{"units":{"USD":[{"end":"2026-06-30","val":4.5e12,"form":"10-Q","filed":"2026-08-01"},
            {"end":"2026-09-30","val":4.6e12,"form":"10-Q","filed":"2026-11-01"},{"end":"2026-12-31","val":1,"form":"8-K","filed":"2027-01-01"}]}}"#;
        let a = parse_assets(b, "USD");
        assert_eq!(a.value, Some(4.6e12));
        assert_eq!(a.text, "$4.60T");
        let s = br#"{"filings":{"recent":{"form":["4","10-Q","8-K"],"filingDate":["2026-11-02","2026-11-01","2026-10-15"],
            "accessionNumber":["x","0000019617-26-000123","y-z"],"primaryDocument":["a","jpm-20260930.htm","b.htm"],"primaryDocDescription":["","10-Q",""]}}}"#;
        let f = parse_filings("jpm", 19617, s);
        assert_eq!(f.len(), 2);
        assert_eq!(f[0].url, "https://www.sec.gov/Archives/edgar/data/19617/000001961726000123/jpm-20260930.htm");
    }
    #[test]
    fn asked_again_after_a_failure_or_a_day() {
        let t = 1_800_000_000_000;
        assert!(due(None, t), "never asked");
        let failed = Asked { at_ms: t, ok: false };
        assert!(!due(Some(&failed), t + RETRY_MS - 1), "in flight or just failed");
        assert!(due(Some(&failed), t + RETRY_MS));
        let read = Asked { at_ms: t, ok: true };
        assert!(!due(Some(&read), t + RETRY_MS));
        assert!(!due(Some(&read), t + TTL_MS - 1));
        assert!(due(Some(&read), t + TTL_MS), "a session open for days reads the new day");
    }
}
