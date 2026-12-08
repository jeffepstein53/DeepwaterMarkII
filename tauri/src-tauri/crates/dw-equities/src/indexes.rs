//! The members of the three US indices the widgets filter by.
//!
//!   sp500  Wikipedia's "List of S&P 500 companies" (its wikitext through the MediaWiki API): symbol, name, GICS sector
//!          and sub-industry, SEC CIK. Kept a week.
//!   ndx    Nasdaq's own NASDAQ-100 list (api.nasdaq.com). Kept a day.
//!   djia   the 30 Dow Jones Industrial Average members: Wikipedia's "Dow Jones Industrial Average companies" template,
//!          its links matched to the S&P 500 list's; the fixed list below when it cannot be read (Wikipedia's
//!          template on 2026-12-08).
//!
//! Method `equities.index {index}` → `Index { index, members: [{symbol, name, sector, industry, cik}] }`.
use crate::{jstr, nasdaq};
use anyhow::bail;
use dw_core::{net, sources, Registry};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

pub const WIKI_SOURCE: &str = "wikipedia";
const WIKI_HOST: &str = "en.wikipedia.org";
const SP500_URL: &str = "https://en.wikipedia.org/w/api.php?action=parse&page=List_of_S%26P_500_companies&prop=wikitext&format=json&formatversion=2";
const DJIA_URL: &str = "https://en.wikipedia.org/w/api.php?action=parse&page=Template:Dow_Jones_Industrial_Average_companies&prop=wikitext&format=json&formatversion=2";

/// DJIA members (symbol, name) when Wikipedia's template cannot be read; sectors come from the S&P 500 list.
pub const DJIA: &[(&str, &str)] = &[
    ("AAPL", "Apple"), ("AMGN", "Amgen"), ("AMZN", "Amazon"), ("AXP", "American Express"), ("BA", "Boeing"),
    ("CAT", "Caterpillar"), ("CRM", "Salesforce"), ("CSCO", "Cisco"), ("CVX", "Chevron"), ("DIS", "Disney"),
    ("GOOGL", "Alphabet"), ("GS", "Goldman Sachs"), ("HD", "Home Depot"), ("HON", "Honeywell"), ("IBM", "IBM"),
    ("JNJ", "Johnson & Johnson"), ("JPM", "JPMorgan Chase"), ("KO", "Coca-Cola"), ("MCD", "McDonald's"), ("MMM", "3M"),
    ("MRK", "Merck"), ("MSFT", "Microsoft"), ("NKE", "Nike"), ("NVDA", "Nvidia"), ("PG", "Procter & Gamble"),
    ("SHW", "Sherwin-Williams"), ("TRV", "Travelers"), ("UNH", "UnitedHealth"), ("V", "Visa"), ("WMT", "Walmart"),
];

pub fn register(r: &mut Registry) {
    r.source(sources::Source {
        id: WIKI_SOURCE.into(),
        publisher: "Wikipedia (MediaWiki API)".into(),
        hosts: vec![WIKI_HOST.into()],
        access: sources::Access::Keyless,
        pace_ms: 1000,
        data: "The S&P 500 members with their GICS sector and sub-industry (\"List of S&P 500 companies\")".into(),
        terms: "Wikipedia's API is open to programs that name themselves and go slowly (one request at a time); text under CC BY-SA 4.0, cited as Wikipedia; read once a week".into(),
        pages: vec!["widgets/equities".into()],
        ..Default::default()
    });
    r.method("equities.index", |a: IndexArgs| async move { index(&a.index).await });
}

#[derive(Deserialize)]
pub struct IndexArgs {
    pub index: String,
}

#[derive(Serialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub symbol: String,
    pub name: String,
    /// GICS sector ("" when not known)
    pub sector: String,
    pub industry: String,
    /// SEC Central Index Key, 10 digits ("" when not known)
    pub cik: String,
    /// the Wikipedia article it links to (matches the DJIA template's links)
    #[serde(skip)]
    pub page: String,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Index {
    pub index: String,
    pub members: Vec<Member>,
}

/// The S&P 500 table of the wikitext: rows `|| {{NyseSymbol|MMM}} || [[3M]] || Industrials || … || CIK || …`.
pub fn parse_sp500(wikitext: &str) -> Vec<Member> {
    static SYM: OnceLock<Regex> = OnceLock::new();
    let sym = SYM.get_or_init(|| Regex::new(r"\{\{(?:NyseSymbol|NasdaqSymbol|nyse|nasdaq|NYSE|Nasdaq)\|([A-Za-z.\-]+)").unwrap());
    let link = |s: &str| -> (String, String) {
        // [[Target|Shown]] → (Target, Shown), [[Target]] → (Target, Target)
        let t = s.trim();
        let inner = t.trim_start_matches("[[").split("]]").next().unwrap_or(t);
        let target = inner.split('|').next().unwrap_or(inner).trim().to_string();
        (target, inner.rsplit('|').next().unwrap_or(inner).trim().to_string())
    };
    let mut out = vec![];
    for row in wikitext.split("\n|-") {
        let Some(c) = sym.captures(row) else { continue };
        // the cells after the symbol's: split on "||" or new lines starting with "|"
        let cells: Vec<&str> = row.split(['\n']).flat_map(|l| l.split("||")).map(|c| c.trim().trim_start_matches('|').trim()).filter(|c| !c.is_empty()).collect();
        let i = cells.iter().position(|c| sym.is_match(c)).unwrap_or(0);
        let get = |k: usize| cells.get(i + k).map(|s| s.to_string()).unwrap_or_default();
        let cik = cells.iter().skip(i).find(|c| c.len() == 10 && c.chars().all(|x| x.is_ascii_digit())).map(|s| s.to_string()).unwrap_or_default();
        let (page, name) = link(&get(1));
        out.push(Member { symbol: c[1].to_uppercase(), name, sector: get(2), industry: get(3), cik, page });
    }
    out
}

async fn sp500() -> anyhow::Result<Vec<Member>> {
    if sources::is_disabled(WIKI_SOURCE) {
        bail!("Wikipedia is switched off in Sources");
    }
    let rep = net::fetch(net::Request::get(SP500_URL).ttl(7 * 86400)).await;
    if !rep.ok() {
        bail!("Wikipedia: {}", rep.describe());
    }
    let v: serde_json::Value = rep.json()?;
    let m = parse_sp500(v["parse"]["wikitext"].as_str().unwrap_or(""));
    if m.len() < 400 {
        bail!("Wikipedia's S&P 500 list could not be read ({} rows)", m.len());
    }
    Ok(m)
}

async fn ndx() -> anyhow::Result<Vec<Member>> {
    let d = nasdaq::get("/api/quote/list-type/nasdaq100", 86400).await?;
    let rows = d["data"]["rows"].as_array().cloned().unwrap_or_default();
    Ok(rows
        .iter()
        .map(|r| Member {
            symbol: jstr(&r["symbol"]),
            name: jstr(&r["companyName"]).replace(" Common Stock", "").replace(" Class A", "").replace(" Class C", ""),
            ..Default::default()
        })
        .filter(|m| !m.symbol.is_empty())
        .collect())
}

/// The DJIA template's article links, in order.
pub fn parse_djia_template(wikitext: &str) -> Vec<String> {
    wikitext
        .lines()
        .filter_map(|l| l.trim().strip_prefix("* [["))
        .map(|l| l.split("]]").next().unwrap_or(l).split('|').next().unwrap_or(l).trim().to_string())
        .collect()
}

async fn djia(sp: &[Member]) -> Vec<Member> {
    let fixed = || -> Vec<Member> {
        let d = DJIA.iter().map(|(s, n)| Member { symbol: s.to_string(), name: n.to_string(), ..Default::default() }).collect();
        with_sectors(d, sp)
    };
    if sp.is_empty() || sources::is_disabled(WIKI_SOURCE) {
        return fixed();
    }
    let rep = net::fetch(net::Request::get(DJIA_URL).ttl(7 * 86400)).await;
    let Ok(v) = rep.json::<serde_json::Value>() else { return fixed() };
    let links = parse_djia_template(v["parse"]["wikitext"].as_str().unwrap_or(""));
    // an article can hold two share classes (Alphabet: GOOGL, GOOG): the first listed
    let m: Vec<Member> = links.iter().filter_map(|l| sp.iter().find(|s| &s.page == l).cloned()).collect();
    if m.len() < 28 {
        return fixed();
    }
    m
}

/// Fills sectors, industries and CIKs from the S&P 500 list where a member is in it.
fn with_sectors(mut m: Vec<Member>, sp: &[Member]) -> Vec<Member> {
    for x in &mut m {
        if let Some(s) = sp.iter().find(|s| s.symbol == x.symbol) {
            x.sector = s.sector.clone();
            x.industry = s.industry.clone();
            x.cik = s.cik.clone();
            if x.name.is_empty() {
                x.name = s.name.clone();
            }
        }
    }
    m
}

pub async fn index(name: &str) -> anyhow::Result<Index> {
    let members = match name {
        "sp500" => sp500().await?,
        "ndx" => {
            let n = ndx().await?;
            let sp = sp500().await.unwrap_or_default();
            with_sectors(n, &sp)
        }
        "djia" => {
            let sp = sp500().await.unwrap_or_default();
            djia(&sp).await
        }
        _ => bail!("Unknown index {name}: sp500, ndx or djia"),
    };
    Ok(Index { index: name.into(), members })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sp500_rows() {
        let w = "{| class=\"wikitable sortable\" id=\"constituents\"\n|-\n![[Ticker symbol|Symbol]]\n! Security !! GICS Sector\n|-\n|| {{NyseSymbol|MMM}}\n|| [[3M]]\n|| Industrials \n|| Industrial Conglomerates \n|| [[Saint Paul, Minnesota]] \n|| 1957-03-04 \n|| 0000066740\n|| 1902\n|-\n|| {{NasdaqSymbol|ADBE}}\n|| [[Adobe Inc.]]\n|| Information Technology \n|| Application Software \n|| [[San Jose, California]] \n|| 1997-05-05 \n|| 0000796343 \n|| 1982\n|-\n|| {{NyseSymbol|BRK.B}}\n|| [[Berkshire Hathaway|Berkshire Hathaway Inc.]]\n|| Financials \n|| Multi-Sector Holdings \n|| [[Omaha]] \n|| 2010-02-16 \n|| 0001067983 \n|| 1839\n|}";
        let m = parse_sp500(w);
        assert_eq!(m.len(), 3);
        assert_eq!(m[0].symbol, "MMM");
        assert_eq!(m[0].name, "3M");
        assert_eq!(m[0].sector, "Industrials");
        assert_eq!(m[0].industry, "Industrial Conglomerates");
        assert_eq!(m[0].cik, "0000066740");
        assert_eq!(m[1].sector, "Information Technology");
        assert_eq!(m[2].symbol, "BRK.B");
        assert_eq!(m[2].name, "Berkshire Hathaway Inc.");
        assert_eq!(m[2].page, "Berkshire Hathaway");
    }

    #[test]
    fn djia_template() {
        assert_eq!(DJIA.len(), 30);
        let w = "{{ navbox\n| list1  = \n* [[3M]]\n* [[Alphabet Inc.|Alphabet]]\n* [[Apple Inc.|Apple]]\n}}";
        assert_eq!(parse_djia_template(w), vec!["3M", "Alphabet Inc.", "Apple Inc."]);
    }
}
