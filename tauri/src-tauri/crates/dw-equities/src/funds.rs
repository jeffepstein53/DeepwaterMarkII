//! 13F portfolios: what institutions and well-known investors held at the end of each quarter, from their Form 13F-HR
//! filings on SEC EDGAR (every manager of more than $100M in US stocks files one within 45 days of a quarter's end).
//!
//!   managers   the list below: investors followed for their picks and the largest institutions (CIKs checked against
//!              EDGAR on 2026-12-08)
//!   filings    data.sec.gov submissions: the last two 13F-HR (amendments left out) and every one's report date
//!   holdings   the filing's information table (www.sec.gov/Archives), lines of one security summed (a filer lists a
//!              security once per sub-manager); options (puts, calls) kept apart. Values are in dollars (filings
//!              since January 2023; earlier ones in thousands, multiplied here)
//!   tickers    13F names securities by CUSIP: OpenFIGI maps each CUSIP of a portfolio's largest 40 lines to its US
//!              ticker (keyless: 25 requests of 10 CUSIPs a minute), kept for good
//!   contact    SEC asks programs reading www.sec.gov to say who runs them (a User-Agent with a name and an e-mail):
//!              the user's own contact, entered in Sources (settings key `keys.sec`). Without it www.sec.gov answers
//!              403 and the widget shows how to add it
//!   store      `<cache>/equities/funds.json`; refreshed at most every 12 hours, in the background (the first time,
//!              about 200 requests: a few minutes, the widget shows the progress)
//!
//! Methods `funds.overview` (managers, aggregates and progress) and `funds.portfolio {id}` (one manager's holdings and
//! the value of every filing since 2013).
use crate::now_ms;
use anyhow::bail;
use dw_core::{net, settings, sources, Registry};
use parking_lot::Mutex;
use quick_xml::events::Event;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, OnceLock};

pub const SOURCE_ID: &str = "sec-13f";
pub const FIGI_SOURCE: &str = "openfigi";
const WWW: &str = "www.sec.gov";
const DATA: &str = "data.sec.gov";
const FIGI_URL: &str = "https://api.openfigi.com/v3/mapping";
const REFRESH_MS: i64 = 12 * 3600 * 1000;
const MAPPED_LINES: usize = 40;

/// (id, person or team, firm, CIK, kind: "investor" or "institution")
pub const MANAGERS: &[(&str, &str, &str, &str, &str)] = &[
    ("berkshire", "Warren Buffett", "Berkshire Hathaway", "0001067983", "investor"),
    ("pershing", "Bill Ackman", "Pershing Square Capital Management", "0001336528", "investor"),
    ("scion", "Michael Burry", "Scion Asset Management", "0001649339", "investor"),
    ("bridgewater", "Ray Dalio", "Bridgewater Associates", "0001350694", "investor"),
    ("renaissance", "Jim Simons' firm", "Renaissance Technologies", "0001037389", "investor"),
    ("appaloosa", "David Tepper", "Appaloosa", "0001656456", "investor"),
    ("baupost", "Seth Klarman", "Baupost Group", "0001061768", "investor"),
    ("thirdpoint", "Dan Loeb", "Third Point", "0001040273", "investor"),
    ("icahn", "Carl Icahn", "Icahn Enterprises", "0000921669", "investor"),
    ("tiger", "Chase Coleman III", "Tiger Global Management", "0001167483", "investor"),
    ("lonepine", "Stephen Mandel", "Lone Pine Capital", "0001061165", "investor"),
    ("viking", "Ole Andreas Halvorsen", "Viking Global Investors", "0001103804", "investor"),
    ("coatue", "Philippe Laffont", "Coatue Management", "0001135730", "investor"),
    ("duquesne", "Stanley Druckenmiller", "Duquesne Family Office", "0001536411", "investor"),
    ("himalaya", "Li Lu", "Himalaya Capital Management", "0001709323", "investor"),
    ("hh", "Duan Yongping", "H&H International Investment", "0001759760", "investor"),
    ("fundsmith", "Terry Smith", "Fundsmith", "0001569205", "investor"),
    ("tci", "Chris Hohn", "TCI Fund Management", "0001647251", "investor"),
    ("gates", "Bill Gates", "Gates Foundation Trust", "0001166559", "investor"),
    ("dodgecox", "Dodge & Cox", "Dodge & Cox", "0000200217", "investor"),
    ("akre", "Chuck Akre", "Akre Capital Management", "0001112520", "investor"),
    ("polen", "David Polen", "Polen Capital Management", "0001034524", "investor"),
    ("gardnerrusso", "Thomas Russo", "Gardner Russo & Quinn", "0000860643", "investor"),
    ("pabrai", "Mohnish Pabrai", "Dalal Street", "0001549575", "investor"),
    ("tweedy", "Tweedy, Browne", "Tweedy, Browne", "0000732905", "investor"),
    ("oaktree", "Howard Marks", "Oaktree Capital Management", "0000949509", "investor"),
    ("elliott", "Paul Singer", "Elliott Investment Management", "0001791786", "investor"),
    ("valueact", "ValueAct", "ValueAct Holdings", "0001418814", "investor"),
    ("starboard", "Jeff Smith", "Starboard Value", "0001517137", "investor"),
    ("trian", "Nelson Peltz", "Trian Fund Management", "0001345471", "investor"),
    ("soros", "George Soros", "Soros Fund Management", "0001029160", "investor"),
    ("markel", "Tom Gayner", "Markel Group", "0001096343", "investor"),
    ("ruane", "Ruane, Cunniff & Goldfarb", "Ruane, Cunniff & Goldfarb", "0001720792", "investor"),
    ("eagle", "Ravenel Boykin Curry IV", "Eagle Capital Management", "0000945631", "investor"),
    ("cantillon", "William von Mueffling", "Cantillon Capital Management", "0001279936", "investor"),
    ("durable", "Henry Ellenbogen", "Durable Capital Partners", "0001798849", "investor"),
    ("abrams", "David Abrams", "Abrams Capital Management", "0001358706", "investor"),
    ("fairholme", "Bruce Berkowitz", "Fairholme Capital Management", "0001056831", "investor"),
    ("citadel", "Ken Griffin", "Citadel Advisors", "0001423053", "institution"),
    ("twosigma", "Two Sigma", "Two Sigma Investments", "0001179392", "institution"),
    ("deshaw", "D. E. Shaw", "D. E. Shaw & Co.", "0001009207", "institution"),
    ("millennium", "Izzy Englander", "Millennium Management", "0001273087", "institution"),
    ("aqr", "Cliff Asness", "AQR Capital Management", "0001167557", "institution"),
    ("vanguard", "Vanguard", "Vanguard Group", "0000102909", "institution"),
    ("blackrock", "BlackRock", "BlackRock, Inc.", "0002012383", "institution"),
    ("statestreet", "State Street", "State Street Corp", "0000093751", "institution"),
    ("fmr", "Fidelity", "FMR LLC", "0000315066", "institution"),
    ("geode", "Geode", "Geode Capital Management", "0001214717", "institution"),
    ("troweprice", "T. Rowe Price", "T. Rowe Price Associates", "0000080255", "institution"),
    ("norges", "Norway's oil fund", "Norges Bank", "0001374170", "institution"),
    ("jpm", "JPMorgan", "JPMorgan Chase & Co", "0000019617", "institution"),
    ("morganstanley", "Morgan Stanley", "Morgan Stanley", "0000895421", "institution"),
    ("goldman", "Goldman Sachs", "Goldman Sachs Group", "0000886982", "institution"),
];

pub fn register(r: &mut Registry) {
    r.source(sources::Source {
        id: SOURCE_ID.into(),
        publisher: "U.S. Securities and Exchange Commission (EDGAR filings)".into(),
        hosts: vec![WWW.into()],
        access: sources::Access::Key,
        key_name: "sec".into(),
        pace_ms: 150,
        parallel: 2,
        data: "Form 13F-HR holdings of 54 investors and institutions, every quarter (the filings' information tables)".into(),
        terms: "Public domain (US government data). SEC fair-access policy: at most 10 requests a second and a User-Agent naming who runs the program: the user's own name and e-mail, entered here, sent to SEC only".into(),
        pages: vec!["widgets/investors".into()],
        ..Default::default()
    });
    r.source(sources::Source {
        id: FIGI_SOURCE.into(),
        publisher: "OpenFIGI (Bloomberg's open symbology API)".into(),
        hosts: vec!["api.openfigi.com".into()],
        access: sources::Access::Keyless,
        pace_ms: 2500,
        data: "The US ticker of each CUSIP in the 13F portfolios".into(),
        terms: "Free keyless mapping API (25 requests of 10 identifiers a minute); FIGI data under the MIT-style OpenFIGI terms; answers kept for good".into(),
        pages: vec!["widgets/investors".into()],
        ..Default::default()
    });
    r.method("funds.overview", |_: Value| async move { overview().await });
    r.method("funds.portfolio", |a: PortfolioArgs| async move { portfolio(&a.id).await });
}

// ------------------------------------------------------------------------------------------------ parsing
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Line {
    pub cusip: String,
    pub issuer: String,
    pub class: String,
    /// "", "Put", "Call"
    pub put_call: String,
    pub shares: f64,
    /// dollars
    pub value: f64,
}

/// The information table's lines, summed by CUSIP and put/call. `thousands`: values in thousands (filed before 2023).
pub fn parse_infotable(xml: &str, thousands: bool) -> Vec<Line> {
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut out: Vec<Line> = vec![];
    let mut cur: Option<Line> = None;
    let mut text = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                if e.local_name().as_ref() == "infoTable" {
                    cur = Some(Line::default());
                }
                text.clear();
            }
            Ok(Event::Text(t)) => text.push_str(&t),
            Ok(Event::CData(t)) => text.push_str(&t),
            Ok(Event::GeneralRef(g)) => {
                match g.resolve_char_ref() {
                    Ok(Some(c)) => text.push(c),
                    _ => text.push_str(quick_xml::escape::resolve_predefined_entity(&g).unwrap_or("")),
                }
            }
            Ok(Event::End(e)) => {
                let name = e.local_name();
                let v = text.trim().to_string();
                if name.as_ref() == "infoTable" {
                    if let Some(mut l) = cur.take() {
                        if thousands {
                            l.value *= 1000.0;
                        }
                        if let Some(x) = out.iter_mut().find(|x| x.cusip == l.cusip && x.put_call == l.put_call) {
                            x.shares += l.shares;
                            x.value += l.value;
                        } else if !l.cusip.is_empty() {
                            out.push(l);
                        }
                    }
                } else if let Some(l) = cur.as_mut() {
                    match name.as_ref() {
                        "nameOfIssuer" => l.issuer = v,
                        "titleOfClass" => l.class = v,
                        "cusip" => l.cusip = v.to_uppercase(),
                        "value" => l.value = v.replace(',', "").parse().unwrap_or(0.0),
                        "sshPrnamt" => l.shares = v.replace(',', "").parse().unwrap_or(0.0),
                        "putCall" => l.put_call = v,
                        _ => {}
                    }
                }
                text.clear();
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    out.sort_by(|a, b| b.value.total_cmp(&a.value));
    out
}

/// The primary document's total value (dollars) and report date.
pub fn parse_primary(xml: &str, thousands: bool) -> Option<f64> {
    let i = xml.find("tableValueTotal>")?;
    let rest = &xml[i + "tableValueTotal>".len()..];
    let v: f64 = rest.split('<').next()?.trim().replace(',', "").parse().ok()?;
    Some(if thousands { v * 1000.0 } else { v })
}

/// Filings before 2023 gave values in thousands of dollars.
pub fn in_thousands(filed: &str) -> bool {
    filed < "2023-01-01"
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Filing {
    pub accession: String,
    pub report: String,
    pub filed: String,
    pub primary: String,
}

/// The 13F-HR filings of a submissions answer, newest first (amendments left out).
pub fn parse_filings(v: &Value) -> Vec<Filing> {
    let r = &v["filings"]["recent"];
    let col = |k: &str| r[k].as_array().cloned().unwrap_or_default();
    let (form, acc, rep, filed, prim) = (col("form"), col("accessionNumber"), col("reportDate"), col("filingDate"), col("primaryDocument"));
    let mut out = vec![];
    for (i, f) in form.iter().enumerate() {
        if f.as_str() == Some("13F-HR") {
            let s = |c: &Vec<Value>| c.get(i).and_then(|x| x.as_str()).unwrap_or("").to_string();
            out.push(Filing { accession: s(&acc), report: s(&rep), filed: s(&filed), primary: s(&prim) });
        }
    }
    // one filing a quarter: the latest filed
    let mut seen = HashSet::new();
    out.retain(|f| seen.insert(f.report.clone()));
    out
}

pub fn quarter_of(report: &str) -> String {
    let y = report.get(..4).unwrap_or("");
    let m: u32 = report.get(5..7).and_then(|s| s.parse().ok()).unwrap_or(0);
    if m == 0 {
        return report.to_string();
    }
    format!("{y} Q{}", (m - 1) / 3 + 1)
}

// ------------------------------------------------------------------------------------------------ store
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Manager {
    fetched_ms: i64,
    error: String,
    filings: Vec<Filing>,
    current: Vec<Line>,
    previous: Vec<Line>,
    /// report date → total value (dollars), from each filing's primary document
    history: BTreeMap<String, f64>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Store {
    managers: BTreeMap<String, Manager>,
    /// CUSIP → ticker ("" when OpenFIGI knows none)
    tickers: BTreeMap<String, String>,
}

fn store_path() -> std::path::PathBuf {
    dw_core::paths::cache("equities").join("funds.json")
}

fn mem() -> &'static Mutex<Option<Arc<Store>>> {
    static M: OnceLock<Mutex<Option<Arc<Store>>>> = OnceLock::new();
    M.get_or_init(Default::default)
}

fn load() -> Arc<Store> {
    let mut m = mem().lock();
    if let Some(s) = m.as_ref() {
        return s.clone();
    }
    let s: Store = std::fs::read(store_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let s = Arc::new(s);
    *m = Some(s.clone());
    s
}

fn save(s: Store) {
    if let Ok(b) = serde_json::to_vec(&s) {
        let _ = dw_core::paths::write_atomic(&store_path(), &b);
    }
    *mem().lock() = Some(Arc::new(s));
}

/// (done, total, running, last error) of the background refresh.
fn progress() -> &'static Mutex<(usize, usize, bool, String)> {
    static P: OnceLock<Mutex<(usize, usize, bool, String)>> = OnceLock::new();
    P.get_or_init(Default::default)
}

// ------------------------------------------------------------------------------------------------ fetching
fn contact() -> String {
    settings::api_key("sec")
}

/// A request to any SEC host (www, data, efts): with the User-Agent SEC's fair-access policy asks for, naming who runs
/// the program (the user's contact from Sources when given; SEC answers a generic one 403 "Undeclared Automated Tool").
pub fn sec_request(url: impl Into<String>) -> net::Request {
    let c = contact();
    let r = net::Request::get(url);
    if c.is_empty() { r } else { r.header("User-Agent", &format!("Deepwater {c}")) }
}

async fn www(url: &str, ttl: u64) -> anyhow::Result<String> {
    let c = contact();
    if c.is_empty() {
        bail!("SEC asks for your name and e-mail: add them in Sources");
    }
    let rep = net::fetch(net::Request::get(url).ttl(ttl).timeout_ms(60_000).header("User-Agent", &format!("Deepwater {c}"))).await;
    if rep.status == 403 {
        bail!("SEC refused the request: check the name and e-mail in Sources (SEC wants \"Name name@domain\")");
    }
    if !rep.ok() {
        bail!("SEC EDGAR: {}", rep.describe());
    }
    Ok(rep.text())
}

async fn submissions(cik: &str) -> anyhow::Result<Value> {
    let rep = net::fetch(sec_request(format!("https://{DATA}/submissions/CIK{cik}.json")).ttl(6 * 3600)).await;
    if !rep.ok() {
        bail!("SEC EDGAR: {}", rep.describe());
    }
    rep.json()
}

/// The information table of a filing (the .xml of its folder that is not the primary document).
async fn infotable(cik: &str, f: &Filing) -> anyhow::Result<Vec<Line>> {
    let n = cik.trim_start_matches('0');
    let folder = f.accession.replace('-', "");
    let idx = www(&format!("https://{WWW}/Archives/edgar/data/{n}/{folder}/index.json"), 30 * 86400).await?;
    let v: Value = serde_json::from_str(&idx)?;
    let names: Vec<String> = v["directory"]["item"].as_array().map(|a| a.iter().filter_map(|i| i["name"].as_str().map(|s| s.to_string())).collect()).unwrap_or_default();
    let prim = f.primary.rsplit('/').next().unwrap_or("primary_doc.xml").to_string();
    let file = names
        .iter()
        .filter(|n| n.to_lowercase().ends_with(".xml") && **n != prim && *n != "primary_doc.xml")
        .max_by_key(|n| n.to_lowercase().contains("info") as u8)
        .cloned();
    let Some(file) = file else { bail!("no information table in filing {}", f.accession) };
    let xml = www(&format!("https://{WWW}/Archives/edgar/data/{n}/{folder}/{file}"), 30 * 86400).await?;
    Ok(parse_infotable(&xml, in_thousands(&f.filed)))
}

async fn total_of(cik: &str, f: &Filing) -> Option<f64> {
    let n = cik.trim_start_matches('0');
    let folder = f.accession.replace('-', "");
    let xml = www(&format!("https://{WWW}/Archives/edgar/data/{n}/{folder}/primary_doc.xml"), 365 * 86400).await.ok()?;
    parse_primary(&xml, in_thousands(&f.filed))
}

/// Tickers of CUSIPs not known yet (10 a request).
async fn map_cusips(cusips: Vec<String>) -> Vec<(String, String)> {
    if sources::is_disabled(FIGI_SOURCE) {
        return vec![];
    }
    let mut out = vec![];
    for chunk in cusips.chunks(10) {
        let body: Vec<Value> = chunk.iter().map(|c| json!({"idType": "ID_CUSIP", "idValue": c, "exchCode": "US"})).collect();
        let rep = net::fetch(net::Request::post(FIGI_URL, serde_json::to_vec(&body).unwrap_or_default()).header("Content-Type", "application/json").no_store().timeout_ms(30_000)).await;
        let Ok(v) = rep.json::<Value>() else { continue };
        let Some(a) = v.as_array() else { continue };
        for (c, r) in chunk.iter().zip(a) {
            let t = r["data"].as_array().and_then(|d| d.iter().find_map(|x| x["ticker"].as_str())).unwrap_or("");
            // OpenFIGI writes share classes "BRK/B": the market's "BRK.B"
            out.push((c.clone(), t.replace('/', ".")));
        }
    }
    out
}

async fn refresh_one(id: &str, cik: &str, prev: Option<Manager>) -> Manager {
    let mut m = prev.unwrap_or_default();
    m.fetched_ms = now_ms();
    let v = match submissions(cik).await {
        Ok(v) => v,
        Err(e) => {
            m.error = format!("{e:#}");
            return m;
        }
    };
    let filings = parse_filings(&v);
    let same = m.filings.first().map(|f| &f.accession) == filings.first().map(|f| &f.accession) && !m.current.is_empty();
    m.filings = filings.clone();
    if same {
        m.error.clear();
        return m;
    }
    let (cur, prv) = (filings.first().cloned(), filings.get(1).cloned());
    m.error.clear();
    if let Some(f) = cur {
        match infotable(cik, &f).await {
            Ok(l) => m.current = l,
            Err(e) => m.error = format!("{e:#}"),
        }
    }
    if let Some(f) = prv {
        match infotable(cik, &f).await {
            Ok(l) => m.previous = l,
            Err(e) if m.error.is_empty() => m.error = format!("{e:#}"),
            Err(_) => {}
        }
    }
    log::info!("funds: {id} {} lines", m.current.len());
    m
}

fn gate() -> &'static tokio::sync::Mutex<()> {
    static G: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    G.get_or_init(Default::default)
}

/// The background refresh: every stale manager, then the tickers of their largest lines.
async fn refresh_all() {
    let Ok(_g) = gate().try_lock() else { return };
    let base = load();
    let stale: Vec<&(&str, &str, &str, &str, &str)> =
        MANAGERS.iter().filter(|m| base.managers.get(m.0).is_none_or(|x| now_ms() - x.fetched_ms > REFRESH_MS)).collect();
    if stale.is_empty() {
        return;
    }
    *progress().lock() = (0, stale.len() + 1, true, String::new());
    let mut st = (*base).clone();
    for chunk in stale.chunks(3) {
        let jobs = chunk.iter().map(|m| refresh_one(m.0, m.3, st.managers.get(m.0).cloned()));
        let done = futures::future::join_all(jobs).await;
        for (m, r) in chunk.iter().zip(done) {
            if !r.error.is_empty() {
                progress().lock().3 = r.error.clone();
            }
            st.managers.insert(m.0.to_string(), r);
        }
        progress().lock().0 += chunk.len();
        save(st.clone());
        // a refused contact: stop asking (every manager would fail the same way)
        if progress().lock().3.contains("SEC refused") || progress().lock().3.contains("name and e-mail") {
            break;
        }
    }
    // tickers of each portfolio's largest lines, both quarters
    let mut want: Vec<String> = vec![];
    for m in st.managers.values() {
        for l in m.current.iter().take(MAPPED_LINES).chain(m.previous.iter().take(MAPPED_LINES)) {
            if !st.tickers.contains_key(&l.cusip) && !want.contains(&l.cusip) {
                want.push(l.cusip.clone());
            }
        }
    }
    for chunk in want.chunks(50) {
        for (c, t) in map_cusips(chunk.to_vec()).await {
            st.tickers.insert(c, t);
        }
        save(st.clone());
    }
    let mut p = progress().lock();
    p.0 = p.1;
    p.2 = false;
}

fn start_refresh() {
    if contact().is_empty() || sources::is_disabled(SOURCE_ID) {
        return;
    }
    net::spawn(refresh_all());
}

// ------------------------------------------------------------------------------------------------ views
#[derive(Serialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ManagerRow {
    pub id: String,
    pub person: String,
    pub firm: String,
    pub kind: String,
    pub quarter: String,
    pub filed: String,
    pub value: f64,
    pub positions: usize,
    /// share of the portfolio in its 10 largest lines, %
    pub top10_pct: f64,
    pub error: String,
}

/// A holding with its change on the previous quarter. activity: new, add, reduce, hold, sold.
#[derive(Serialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Holding {
    pub cusip: String,
    pub ticker: String,
    pub issuer: String,
    pub class: String,
    pub put_call: String,
    pub shares: f64,
    pub value: f64,
    /// % of the portfolio
    pub weight: f64,
    pub prev_shares: f64,
    /// % change in shares
    pub change_pct: Option<f64>,
    pub activity: String,
}

pub fn holdings(cur: &[Line], prev: &[Line], tickers: &BTreeMap<String, String>) -> Vec<Holding> {
    let total: f64 = cur.iter().map(|l| l.value).sum();
    let key = |l: &Line| format!("{}|{}", l.cusip, l.put_call);
    let prev_map: HashMap<String, &Line> = prev.iter().map(|l| (key(l), l)).collect();
    let mut out: Vec<Holding> = cur
        .iter()
        .map(|l| {
            let p = prev_map.get(&key(l));
            let prev_shares = p.map(|p| p.shares).unwrap_or(0.0);
            let (activity, change) = match p {
                None if !prev.is_empty() => ("new", None),
                None => ("", None),
                Some(_) if prev_shares <= 0.0 => ("new", None),
                Some(_) => {
                    let c = (l.shares / prev_shares - 1.0) * 100.0;
                    (if c > 0.5 { "add" } else if c < -0.5 { "reduce" } else { "hold" }, Some(c))
                }
            };
            Holding {
                cusip: l.cusip.clone(),
                ticker: tickers.get(&l.cusip).cloned().unwrap_or_default(),
                issuer: l.issuer.clone(),
                class: l.class.clone(),
                put_call: l.put_call.clone(),
                shares: l.shares,
                value: l.value,
                weight: if total > 0.0 { l.value / total * 100.0 } else { 0.0 },
                prev_shares,
                change_pct: change,
                activity: activity.into(),
            }
        })
        .collect();
    let cur_keys: HashSet<String> = cur.iter().map(key).collect();
    for p in prev.iter().filter(|p| !cur_keys.contains(&key(p))) {
        out.push(Holding {
            cusip: p.cusip.clone(),
            ticker: tickers.get(&p.cusip).cloned().unwrap_or_default(),
            issuer: p.issuer.clone(),
            class: p.class.clone(),
            put_call: p.put_call.clone(),
            prev_shares: p.shares,
            change_pct: Some(-100.0),
            activity: "sold".into(),
            ..Default::default()
        });
    }
    out
}

#[derive(Serialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Move {
    pub manager: String,
    pub person: String,
    pub ticker: String,
    pub issuer: String,
    pub activity: String,
    pub change_pct: Option<f64>,
    pub weight: f64,
    pub value: f64,
    pub quarter: String,
}
#[derive(Serialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Tally {
    pub ticker: String,
    pub issuer: String,
    /// managers (counts) or dollars (biggest)
    pub n: f64,
    /// the manager of a weight
    pub person: String,
}
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    /// ok, nokey, disabled
    pub status: String,
    pub managers: Vec<ManagerRow>,
    /// investors' (not institutions') largest changes of the last quarter
    pub moves: Vec<Move>,
    pub most_bought: Vec<Tally>,
    pub most_sold: Vec<Tally>,
    pub most_owned: Vec<Tally>,
    pub biggest: Vec<Tally>,
    pub biggest_weight: Vec<Tally>,
    pub done: usize,
    pub total: usize,
    pub running: bool,
    pub error: String,
}

fn top(map: HashMap<String, (String, f64, String)>, n: usize) -> Vec<Tally> {
    let mut v: Vec<Tally> = map.into_iter().map(|(t, (issuer, n, person))| Tally { ticker: t, issuer, n, person }).collect();
    v.sort_by(|a, b| b.n.total_cmp(&a.n).then(a.ticker.cmp(&b.ticker)));
    v.truncate(n);
    v
}

pub async fn overview() -> anyhow::Result<Overview> {
    let mut o = Overview::default();
    if sources::is_disabled(SOURCE_ID) {
        o.status = "disabled".into();
        return Ok(o);
    }
    if contact().is_empty() {
        o.status = "nokey".into();
        return Ok(o);
    }
    o.status = "ok".into();
    start_refresh();
    let s = load();
    let (mut bought, mut sold, mut owned, mut biggest, mut weight) = (HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
    for (id, person, firm, _, kind) in MANAGERS {
        let Some(m) = s.managers.get(*id) else { continue };
        let total: f64 = m.current.iter().map(|l| l.value).sum();
        let top10: f64 = m.current.iter().take(10).map(|l| l.value).sum();
        let f = m.filings.first().cloned().unwrap_or_default();
        o.managers.push(ManagerRow {
            id: id.to_string(),
            person: person.to_string(),
            firm: firm.to_string(),
            kind: kind.to_string(),
            quarter: quarter_of(&f.report),
            filed: f.filed.clone(),
            value: total,
            positions: m.current.len(),
            top10_pct: if total > 0.0 { top10 / total * 100.0 } else { 0.0 },
            error: m.error.clone(),
        });
        if *kind != "investor" {
            continue;
        }
        for h in holdings(&m.current, &m.previous, &s.tickers) {
            // options are bets, not holdings: left out of the tallies
            if h.ticker.is_empty() || !h.put_call.is_empty() {
                continue;
            }
            let k = h.ticker.clone();
            if h.value > 0.0 {
                owned.entry(k.clone()).or_insert((h.issuer.clone(), 0.0, String::new())).1 += 1.0;
                biggest.entry(k.clone()).or_insert((h.issuer.clone(), 0.0, String::new())).1 += h.value;
                let w = weight.entry(k.clone()).or_insert((h.issuer.clone(), 0.0, String::new()));
                if h.weight > w.1 {
                    *w = (h.issuer.clone(), h.weight, person.to_string());
                }
            }
            match h.activity.as_str() {
                "new" | "add" => bought.entry(k.clone()).or_insert((h.issuer.clone(), 0.0, String::new())).1 += 1.0,
                "reduce" | "sold" => sold.entry(k.clone()).or_insert((h.issuer.clone(), 0.0, String::new())).1 += 1.0,
                _ => {}
            }
            let notable = matches!(h.activity.as_str(), "new" | "sold") || h.change_pct.is_some_and(|c| c.abs() >= 10.0);
            let w = if h.activity == "sold" {
                // what it weighed a quarter earlier
                let pt: f64 = m.previous.iter().map(|l| l.value).sum();
                m.previous.iter().find(|l| l.cusip == h.cusip && l.put_call.is_empty()).map(|l| if pt > 0.0 { l.value / pt * 100.0 } else { 0.0 }).unwrap_or(0.0)
            } else {
                h.weight
            };
            if notable && w >= 1.0 {
                o.moves.push(Move {
                    manager: id.to_string(),
                    person: person.to_string(),
                    ticker: h.ticker.clone(),
                    issuer: h.issuer.clone(),
                    activity: h.activity.clone(),
                    change_pct: h.change_pct,
                    weight: w,
                    value: h.value,
                    quarter: quarter_of(&f.report),
                });
            }
        }
    }
    o.moves.sort_by(|a, b| b.quarter.cmp(&a.quarter).then(b.weight.total_cmp(&a.weight)));
    o.moves.truncate(60);
    o.most_bought = top(bought, 15);
    o.most_sold = top(sold, 15);
    o.most_owned = top(owned, 15);
    o.biggest = top(biggest, 15);
    o.biggest_weight = top(weight, 15);
    o.managers.sort_by(|a, b| b.value.total_cmp(&a.value));
    let p = progress().lock().clone();
    (o.done, o.total, o.running, o.error) = (p.0, p.1, p.2, p.3);
    Ok(o)
}

#[derive(Deserialize)]
pub struct PortfolioArgs {
    pub id: String,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Portfolio {
    pub id: String,
    pub person: String,
    pub firm: String,
    pub quarter: String,
    pub previous_quarter: String,
    pub filed: String,
    pub value: f64,
    pub holdings: Vec<Holding>,
    /// [quarter, total value] of every filing since 2013
    pub history: Vec<(String, f64)>,
    pub error: String,
}

pub async fn portfolio(id: &str) -> anyhow::Result<Portfolio> {
    let Some((id, person, firm, cik, _)) = MANAGERS.iter().find(|m| m.0 == id) else { bail!("Unknown manager {id}") };
    let s = load();
    let Some(m) = s.managers.get(*id).cloned() else { bail!("{firm} is not read yet") };
    // the value of each past filing, read once and kept
    let missing: Vec<Filing> = m.filings.iter().filter(|f| f.report.as_str() >= "2013-01-01" && !m.history.contains_key(&f.report)).cloned().collect();
    let mut history = m.history.clone();
    if !missing.is_empty() && !contact().is_empty() {
        let got = futures::future::join_all(missing.iter().map(|f| async move { (f.report.clone(), total_of(cik, f).await) })).await;
        for (r, v) in got {
            if let Some(v) = v {
                history.insert(r, v);
            }
        }
        let mut st = (*load()).clone();
        if let Some(x) = st.managers.get_mut(*id) {
            x.history = history.clone();
        }
        save(st);
    }
    let f = m.filings.first().cloned().unwrap_or_default();
    let p = m.filings.get(1).cloned().unwrap_or_default();
    let mut h = holdings(&m.current, &m.previous, &s.tickers);
    h.sort_by(|a, b| b.value.total_cmp(&a.value));
    Ok(Portfolio {
        id: id.to_string(),
        person: person.to_string(),
        firm: firm.to_string(),
        quarter: quarter_of(&f.report),
        previous_quarter: quarter_of(&p.report),
        filed: f.filed,
        value: m.current.iter().map(|l| l.value).sum(),
        holdings: h,
        history: history.into_iter().map(|(r, v)| (quarter_of(&r), v)).collect(),
        error: m.error,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<ns1:informationTable xmlns:ns1="http://www.sec.gov/edgar/document/thirteenf/informationtable">
<ns1:infoTable><ns1:nameOfIssuer>APPLE INC</ns1:nameOfIssuer><ns1:titleOfClass>COM</ns1:titleOfClass><ns1:cusip>037833100</ns1:cusip><ns1:value>1000</ns1:value><ns1:shrsOrPrnAmt><ns1:sshPrnamt>10</ns1:sshPrnamt><ns1:sshPrnamtType>SH</ns1:sshPrnamtType></ns1:shrsOrPrnAmt></ns1:infoTable>
<ns1:infoTable><ns1:nameOfIssuer>APPLE INC</ns1:nameOfIssuer><ns1:titleOfClass>COM</ns1:titleOfClass><ns1:cusip>037833100</ns1:cusip><ns1:value>500</ns1:value><ns1:shrsOrPrnAmt><ns1:sshPrnamt>5</ns1:sshPrnamt></ns1:shrsOrPrnAmt></ns1:infoTable>
<ns1:infoTable><ns1:nameOfIssuer>AT&amp;T INC</ns1:nameOfIssuer><ns1:titleOfClass>COM</ns1:titleOfClass><ns1:cusip>00206r102</ns1:cusip><ns1:value>2000</ns1:value><ns1:shrsOrPrnAmt><ns1:sshPrnamt>100</ns1:sshPrnamt></ns1:shrsOrPrnAmt></ns1:infoTable>
<ns1:infoTable><ns1:nameOfIssuer>APPLE INC</ns1:nameOfIssuer><ns1:titleOfClass>COM</ns1:titleOfClass><ns1:cusip>037833100</ns1:cusip><ns1:value>300</ns1:value><ns1:shrsOrPrnAmt><ns1:sshPrnamt>3</ns1:sshPrnamt></ns1:shrsOrPrnAmt><ns1:putCall>Put</ns1:putCall></ns1:infoTable>
</ns1:informationTable>"#;

    #[test]
    fn infotable_sums_by_cusip() {
        let l = parse_infotable(XML, false);
        assert_eq!(l.len(), 3);
        assert_eq!(l[0].issuer, "AT&T INC");
        assert_eq!(l[0].cusip, "00206R102");
        assert_eq!((l[1].shares, l[1].value), (15.0, 1500.0));
        assert_eq!(l[2].put_call, "Put");
        assert_eq!(parse_infotable(XML, true)[0].value, 2_000_000.0);
    }

    #[test]
    fn changes_between_quarters() {
        let cur = vec![
            Line { cusip: "A".into(), shares: 110.0, value: 600.0, ..Default::default() },
            Line { cusip: "B".into(), shares: 50.0, value: 400.0, ..Default::default() },
        ];
        let prev = vec![Line { cusip: "A".into(), shares: 100.0, value: 500.0, ..Default::default() }, Line { cusip: "C".into(), shares: 7.0, value: 70.0, ..Default::default() }];
        let mut t = BTreeMap::new();
        t.insert("A".to_string(), "AAA".to_string());
        let h = holdings(&cur, &prev, &t);
        assert_eq!(h[0].ticker, "AAA");
        assert_eq!(h[0].activity, "add");
        assert!((h[0].change_pct.unwrap() - 10.0).abs() < 1e-9);
        assert!((h[0].weight - 60.0).abs() < 1e-9);
        assert_eq!(h[1].activity, "new");
        assert_eq!(h[2].activity, "sold");
        assert_eq!(h[2].cusip, "C");
    }

    #[test]
    fn filings_and_quarters() {
        let v = json!({"filings": {"recent": {
            "form": ["13F-HR", "10-K", "13F-HR/A", "13F-HR", "13F-HR"],
            "accessionNumber": ["a1", "x", "a2", "a3", "a4"],
            "reportDate": ["2026-09-30", "", "2026-06-30", "2026-06-30", "2026-06-30"],
            "filingDate": ["2026-11-16", "", "2026-09-01", "2026-08-14", "2026-08-10"],
            "primaryDocument": ["primary_doc.xml", "", "", "primary_doc.xml", ""]
        }}});
        let f = parse_filings(&v);
        assert_eq!(f.iter().map(|x| x.accession.as_str()).collect::<Vec<_>>(), vec!["a1", "a3"]);
        assert_eq!(quarter_of("2026-09-30"), "2026 Q3");
        assert_eq!(quarter_of("2025-12-31"), "2025 Q4");
        assert!(in_thousands("2022-11-14"));
        assert!(!in_thousands("2023-02-14"));
        assert_eq!(parse_primary("<summaryPage><tableValueTotal>1234</tableValueTotal></summaryPage>", true), Some(1_234_000.0));
    }

    #[test]
    fn managers_unique() {
        let mut seen = HashSet::new();
        for m in MANAGERS {
            assert!(seen.insert(m.0));
            assert_eq!(m.3.len(), 10);
        }
    }
}
