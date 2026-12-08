//! Stock trades of members of the US House of Representatives, from their periodic transaction reports (STOCK Act:
//! a trade above $1,000 is reported within 45 days, its amount as a range).
//!
//!   index     the Clerk's yearly list of filings (disclosures-clerk.house.gov, {year}FD.zip → {year}FD.xml): member,
//!             state and district, filing date, document id. This year's list is read every 6 hours, last year's
//!             once a month
//!   reports   each report filed in the last 13 months (ptr-pdfs/{year}/{id}.pdf), its text extracted and its trades
//!             read: asset, ticker, owner (SP spouse, JT joint, DC child), purchase or sale, dates, amount range. Paper
//!             reports (scanned images, ids not starting with 2) cannot be read: they are counted and linked, not
//!             parsed. Each report is read once and kept in `<cache>/equities/congress.json`; the first time about
//!             450 reports, a few minutes in the background (the widget shows the progress)
//!   senate    the Senate's reports sit behind a consent form programs cannot pass: not read
//!
//! Method `congress.overview` → status, progress, the trades (newest first) and the paper reports.
use crate::{now_ms, us_date};
use anyhow::{bail, Context};
use dw_core::{net, sources, Registry};
use parking_lot::Mutex;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::Read;
use std::sync::{Arc, OnceLock};

pub const SOURCE_ID: &str = "house-clerk";
const BASE: &str = "https://disclosures-clerk.house.gov/public_disc";
const WINDOW_DAYS: i64 = 400;
const MAX_TRADES: usize = 8000;

pub fn register(r: &mut Registry) {
    r.source(sources::Source {
        id: SOURCE_ID.into(),
        publisher: "Clerk of the U.S. House of Representatives (financial disclosure reports)".into(),
        hosts: vec!["disclosures-clerk.house.gov".into()],
        access: sources::Access::Keyless,
        pace_ms: 600,
        data: "Members' periodic transaction reports (stock trades) of the last 13 months: the yearly index and each electronic report".into(),
        terms: "Public records under the STOCK Act. 5 U.S.C. § 13107 forbids using them for any commercial purpose or to establish anyone's credit rating, or for solicitation: shown for the user's own information only".into(),
        pages: vec!["widgets/investors".into()],
        ..Default::default()
    });
    r.method("congress.overview", |_: Value| async move { overview().await });
}

// ------------------------------------------------------------------------------------------------ parsing
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Filing {
    pub doc_id: String,
    pub member: String,
    pub state: String,
    /// YYYY-MM-DD
    pub filed: String,
    pub year: String,
}

impl Filing {
    pub fn paper(&self) -> bool {
        !self.doc_id.starts_with('2')
    }
    pub fn url(&self) -> String {
        format!("{BASE}/ptr-pdfs/{}/{}.pdf", self.year, self.doc_id)
    }
}

/// The periodic transaction reports (FilingType P) of a yearly index.
pub fn parse_index(xml: &str) -> Vec<Filing> {
    static MEMBER: OnceLock<Regex> = OnceLock::new();
    let member = MEMBER.get_or_init(|| Regex::new(r"(?s)<Member>(.*?)</Member>").unwrap());
    let field = |block: &str, tag: &str| -> String {
        let open = format!("<{tag}>");
        block.find(&open).and_then(|i| block[i + open.len()..].split('<').next()).map(|s| s.trim().replace("&amp;", "&")).unwrap_or_default()
    };
    member
        .captures_iter(xml)
        .filter_map(|c| {
            let b = c.get(1)?.as_str();
            if field(b, "FilingType") != "P" {
                return None;
            }
            let name = [field(b, "First"), field(b, "Last"), field(b, "Suffix")].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" ");
            Some(Filing {
                doc_id: field(b, "DocID"),
                member: name,
                state: field(b, "StateDst"),
                filed: us_date(&field(b, "FilingDate")),
                year: field(b, "Year"),
            })
        })
        .filter(|f| !f.doc_id.is_empty() && f.doc_id.chars().all(|c| c.is_ascii_digit()))
        .collect()
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Trade {
    /// SP spouse, JT joint, DC dependent child, "" the member
    pub owner: String,
    pub asset: String,
    pub ticker: String,
    /// ST stock, OP option, GS government security, EF fund…
    pub asset_type: String,
    /// P purchase, S sale, S (partial), E exchange
    pub kind: String,
    pub date: String,
    pub notified: String,
    pub low: f64,
    pub high: f64,
}

fn amount(s: &str) -> (f64, f64) {
    let nums: Vec<f64> = s.split('-').filter_map(crate::num).collect();
    match nums.as_slice() {
        [a, b, ..] => (*a, *b),
        [a] => (*a, *a),
        _ => (0.0, 0.0),
    }
}

/// The trades of a report's text: each is a block (between blank lines) holding "asset [XX] kind date date amount".
pub fn parse_report(text: &str) -> Vec<Trade> {
    static ROW: OnceLock<Regex> = OnceLock::new();
    static TICKER: OnceLock<Regex> = OnceLock::new();
    let row = ROW.get_or_init(|| {
        Regex::new(r"(?s)^(.*?)\[([A-Z]{2})\]\s*(P|S \(partial\)|S|E)\s+(\d{2}/\d{2}/\d{4})\s+(\d{2}/\d{2}/\d{4})\s+((?:Over\s+)?\$[\d,]+(?:\s*-\s*\$[\d,]+)?)").unwrap()
    });
    let ticker = TICKER.get_or_init(|| Regex::new(r"\(([A-Z][A-Z0-9.\-]{0,6})\)").unwrap());
    let text = text.replace('\r', "");
    let mut out = vec![];
    for block in text.split("\n\n") {
        let flat = block.split_whitespace().collect::<Vec<_>>().join(" ");
        let Some(c) = row.captures(&flat) else { continue };
        let mut asset = c[1].trim().to_string();
        let mut owner = String::new();
        for o in ["SP ", "JT ", "DC "] {
            if let Some(rest) = asset.strip_prefix(o) {
                owner = o.trim().to_string();
                asset = rest.trim().to_string();
            }
        }
        if asset.is_empty() || asset.starts_with("ID Owner") {
            continue;
        }
        let tk = ticker.captures_iter(&asset).last().map(|t| t[1].to_string()).unwrap_or_default();
        let (low, high) = amount(&c[6]);
        out.push(Trade {
            owner,
            ticker: tk,
            asset,
            asset_type: c[2].to_string(),
            kind: c[3].to_string(),
            date: trade_date(&us_date(&c[4]), &us_date(&c[5])),
            notified: us_date(&c[5]),
            low,
            high,
        });
    }
    out
}

/// The transaction date, a year earlier when the member typed it more than six months after the notification date (a
/// December trade notified in January written with the new year).
fn trade_date(date: &str, notified: &str) -> String {
    use chrono::{Datelike, NaiveDate};
    let p = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok();
    if let (Some(d), Some(n)) = (p(date), p(notified)) {
        if (d - n).num_days() > 183 {
            if let Some(prev) = d.with_year(d.year() - 1) {
                return prev.format("%Y-%m-%d").to_string();
            }
        }
    }
    date.to_string()
}

// ------------------------------------------------------------------------------------------------ store
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Report {
    filing: Filing,
    trades: Vec<Trade>,
    error: String,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Store {
    /// doc id → its report (electronic ones read; paper ones listed)
    reports: BTreeMap<String, Report>,
    checked_ms: i64,
}

fn store_path() -> std::path::PathBuf {
    dw_core::paths::cache("equities").join("congress.json")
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
    let s = Arc::new(std::fs::read(store_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default());
    *m = Some(Arc::clone(&s));
    s
}

fn save(s: Store) {
    if let Ok(b) = serde_json::to_vec(&s) {
        let _ = dw_core::paths::write_atomic(&store_path(), &b);
    }
    *mem().lock() = Some(Arc::new(s));
}

fn progress() -> &'static Mutex<(usize, usize, bool, String)> {
    static P: OnceLock<Mutex<(usize, usize, bool, String)>> = OnceLock::new();
    P.get_or_init(Default::default)
}

// ------------------------------------------------------------------------------------------------ fetching
async fn index(year: i32, ttl: u64) -> anyhow::Result<Vec<Filing>> {
    let rep = net::fetch(net::Request::get(format!("{BASE}/financial-pdfs/{year}FD.zip")).ttl(ttl).timeout_ms(60_000).stale_on_error(true)).await;
    if !rep.ok() {
        bail!("House Clerk: {}", rep.describe());
    }
    let body = rep.body.clone();
    let xml = tokio::task::spawn_blocking(move || -> anyhow::Result<String> {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(body.as_slice()))?;
        let mut f = z.by_name(&format!("{year}FD.xml")).context("no index in the archive")?;
        let mut s = String::new();
        f.read_to_string(&mut s)?;
        Ok(s)
    })
    .await??;
    Ok(parse_index(&xml))
}

fn pdf_text(bytes: Vec<u8>) -> anyhow::Result<String> {
    // pdf-extract panics on some malformed files: a report it cannot read is skipped, not the app
    std::panic::catch_unwind(move || -> anyhow::Result<String> {
        let mut doc = pdf_extract::Document::load_mem(&bytes).map_err(|e| anyhow::anyhow!("{e}"))?;
        if doc.is_encrypted() && doc.decrypt("").is_err() {
            // most reports are RC4-encrypted with empty passwords but a /U entry that fails the standard check:
            // opened as a reader does with the owner password (empty), whose /O gives the user password, and
            // decrypted without that check
            let user = user_password_from_owner(&doc, b"").ok_or_else(|| anyhow::anyhow!("encrypted PDF"))?;
            decrypt_unchecked(&mut doc, &user).map_err(|e| anyhow::anyhow!("{e}"))?;
        }
        let mut s = String::new();
        {
            let mut out = pdf_extract::PlainTextOutput::new(&mut s);
            pdf_extract::output_doc(&doc, &mut out).map_err(|e| anyhow::anyhow!("{e}"))?;
        }
        Ok(s)
    })
    .map_err(|_| anyhow::anyhow!("unreadable PDF"))?
}

/// Decrypts a standard-handler RC4 document (revisions 2–4) with a user password, without checking it against /U
/// (some House reports carry a /U that fails the check every reader but the strictest ignores): PDF 1.7 algorithm 2
/// for the file key, algorithm 1 for each object's strings and streams.
fn decrypt_unchecked(doc: &mut pdf_extract::Document, password: &[u8]) -> Result<(), String> {
    use md5::{Digest, Md5};
    use pdf_extract::Object;
    let enc_id = doc.trailer.get(b"Encrypt").and_then(|o| o.as_reference()).map_err(|e| e.to_string())?;
    let (o, p, n, r) = {
        let enc = doc.get_encrypted().map_err(|e| e.to_string())?;
        let r = enc.get(b"R").and_then(|x| x.as_i64()).map_err(|e| e.to_string())?;
        let o = enc.get(b"O").and_then(|x| x.as_str()).map_err(|e| e.to_string())?.to_vec();
        let p = enc.get(b"P").and_then(|x| x.as_i64()).map_err(|e| e.to_string())? as i32;
        let n = if r == 2 { 5 } else { (enc.get(b"Length").ok().and_then(|l| l.as_i64().ok()).unwrap_or(40) / 8) as usize };
        if enc.get(b"V").and_then(|v| v.as_i64()).unwrap_or(0) > 2 {
            return Err("unsupported PDF encryption".into());
        }
        (o, p, n.clamp(5, 16), r)
    };
    let id0 = doc.trailer.get(b"ID").and_then(|x| x.as_array()).ok().and_then(|a| a.first()).and_then(|x| x.as_str().ok()).unwrap_or(&[]).to_vec();
    let len = password.len().min(32);
    let mut h = Md5::new();
    h.update(&password[..len]);
    h.update(&PAD[..32 - len]);
    h.update(&o);
    h.update(p.to_le_bytes());
    h.update(&id0);
    let mut key = h.finalize().to_vec();
    if r >= 3 {
        for _ in 0..50 {
            key = Md5::digest(&key[..n]).to_vec();
        }
    }
    key.truncate(n);
    fn walk(o: &mut Object, k: &[u8]) {
        match o {
            Object::String(b, _) => *b = rc4(k, b),
            Object::Array(a) => a.iter_mut().for_each(|x| walk(x, k)),
            Object::Dictionary(d) => d.iter_mut().for_each(|(_, x)| walk(x, k)),
            Object::Stream(s) => {
                s.dict.iter_mut().for_each(|(_, x)| walk(x, k));
                s.content = rc4(k, &s.content);
            }
            _ => {}
        }
    }
    for (&(num, gen), obj) in doc.objects.iter_mut() {
        if (num, gen) == enc_id {
            continue;
        }
        let mut h = Md5::new();
        h.update(&key);
        h.update(&num.to_le_bytes()[..3]);
        h.update(&gen.to_le_bytes()[..2]);
        let ok = h.finalize();
        walk(obj, &ok[..(n + 5).min(16)]);
    }
    doc.trailer.remove(b"Encrypt");
    doc.objects.remove(&enc_id);
    Ok(())
}

const PAD: [u8; 32] = [
    0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01, 0x08, 0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80, 0x2F, 0x0C,
    0xA9, 0xFE, 0x64, 0x53, 0x69, 0x7A,
];

fn rc4(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut s: [u8; 256] = std::array::from_fn(|i| i as u8);
    let mut j = 0u8;
    for i in 0..256 {
        j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]);
        s.swap(i, j as usize);
    }
    let (mut i, mut j) = (0u8, 0u8);
    data.iter()
        .map(|b| {
            i = i.wrapping_add(1);
            j = j.wrapping_add(s[i as usize]);
            s.swap(i as usize, j as usize);
            b ^ s[s[i as usize].wrapping_add(s[j as usize]) as usize]
        })
        .collect()
}

/// The padded user password of a standard-handler RC4 document (revisions 2–4) from its owner password: PDF 1.7
/// algorithm 7 (the owner key decrypts /O, 20 times for revision 3 and later).
pub fn user_password_from_owner(doc: &pdf_extract::Document, owner: &[u8]) -> Option<Vec<u8>> {
    let enc = doc.get_encrypted().ok()?;
    let r = enc.get(b"R").ok()?.as_i64().ok()?;
    if !(2..=4).contains(&r) {
        return None;
    }
    let o = enc.get(b"O").ok()?.as_str().ok()?.to_vec();
    let n = if r == 2 { 5 } else { (enc.get(b"Length").ok().and_then(|l| l.as_i64().ok()).unwrap_or(40) / 8) as usize };
    Some(owner_to_user(owner, &o, r, n))
}

fn owner_to_user(owner: &[u8], o: &[u8], r: i64, n: usize) -> Vec<u8> {
    use md5::{Digest, Md5};
    let len = owner.len().min(32);
    let mut h = Md5::new();
    h.update(&owner[..len]);
    h.update(&PAD[..32 - len]);
    let mut key = h.finalize().to_vec();
    if r >= 3 {
        for _ in 0..50 {
            key = Md5::digest(&key[..n]).to_vec();
        }
    }
    let key = &key[..n];
    if r == 2 {
        return rc4(key, o);
    }
    let mut out = o.to_vec();
    for i in (0..20u8).rev() {
        let k: Vec<u8> = key.iter().map(|b| b ^ i).collect();
        out = rc4(&k, &out);
    }
    out
}

async fn read_report(f: &Filing) -> Report {
    let mut r = Report { filing: f.clone(), ..Default::default() };
    if f.paper() {
        return r;
    }
    let rep = net::fetch(net::Request::get(f.url()).no_store().timeout_ms(60_000)).await;
    if !rep.ok() {
        r.error = format!("House Clerk: {}", rep.describe());
        return r;
    }
    let bytes = rep.body.to_vec();
    match tokio::task::spawn_blocking(move || pdf_text(bytes)).await {
        Ok(Ok(t)) => r.trades = parse_report(&t),
        Ok(Err(e)) => r.error = format!("{e:#}"),
        Err(e) => r.error = format!("{e}"),
    }
    r
}

fn gate() -> &'static tokio::sync::Mutex<()> {
    static G: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    G.get_or_init(Default::default)
}

async fn refresh() {
    let Ok(_g) = gate().try_lock() else { return };
    let base = load();
    if now_ms() - base.checked_ms < 3 * 3600 * 1000 {
        return;
    }
    let year = chrono::Utc::now().date_naive().format("%Y").to_string().parse::<i32>().unwrap_or(2026);
    let (cur, prev) = tokio::join!(index(year, 6 * 3600), index(year - 1, 30 * 86400));
    let mut filings = vec![];
    let mut err = String::new();
    for r in [cur, prev] {
        match r {
            Ok(f) => filings.extend(f),
            Err(e) => err = format!("{e:#}"),
        }
    }
    let since = (chrono::Utc::now().date_naive() - chrono::Duration::days(WINDOW_DAYS)).format("%Y-%m-%d").to_string();
    let mut st = (*base).clone();
    let todo: Vec<Filing> = filings.into_iter().filter(|f| f.filed >= since && st.reports.get(&f.doc_id).is_none_or(|r| !r.error.is_empty())).collect();
    *progress().lock() = (0, todo.len(), !todo.is_empty(), err.clone());
    for chunk in todo.chunks(8) {
        let got = futures::future::join_all(chunk.iter().map(read_report)).await;
        for r in got {
            st.reports.insert(r.filing.doc_id.clone(), r);
        }
        progress().lock().0 += chunk.len();
        save(st.clone());
    }
    // reports that left the window
    st.reports.retain(|_, r| r.filing.filed >= since);
    if err.is_empty() {
        st.checked_ms = now_ms();
    }
    save(st);
    progress().lock().2 = false;
}

// ------------------------------------------------------------------------------------------------ view
#[derive(Serialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub member: String,
    pub state: String,
    pub filed: String,
    pub url: String,
    #[serde(flatten)]
    pub trade: Trade,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub status: String,
    pub trades: Vec<Row>,
    /// reports filed on paper: [member, state, filed, url]
    pub paper: Vec<(String, String, String, String)>,
    pub reports: usize,
    pub done: usize,
    pub total: usize,
    pub running: bool,
    pub error: String,
}

pub async fn overview() -> anyhow::Result<Overview> {
    let mut o = Overview::default();
    if sources::is_disabled(SOURCE_ID) {
        o.status = "disabled".into();
        return Ok(o);
    }
    o.status = "ok".into();
    net::spawn(refresh());
    let s = load();
    for r in s.reports.values() {
        let f = &r.filing;
        if f.paper() {
            o.paper.push((f.member.clone(), f.state.clone(), f.filed.clone(), f.url()));
            continue;
        }
        for t in &r.trades {
            let mut t = t.clone();
            t.date = trade_date(&t.date, &t.notified); // reports read before the correction
            o.trades.push(Row { member: f.member.clone(), state: f.state.clone(), filed: f.filed.clone(), url: f.url(), trade: t });
        }
    }
    o.reports = s.reports.len();
    o.trades.sort_by(|a, b| b.trade.date.cmp(&a.trade.date).then(b.filed.cmp(&a.filed)));
    o.trades.truncate(MAX_TRADES);
    o.paper.sort_by(|a, b| b.2.cmp(&a.2));
    let p = progress().lock().clone();
    (o.done, o.total, o.running, o.error) = (p.0, p.1, p.2, p.3);
    Ok(o)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "Name: Hon. Gilbert Cisneros\n\nState/District: CA31\n\nID Owner Asset Transaction\nType Date Notification\nDate Amount Cap.\nGains >\n$200?\n\nAlexandria Real Estate Equities,\nInc. Common Stock (ARE) [ST] P 10/20/2026 11/09/2026 $1,001 - $15,000\n\nF      S     : New\n\nApplovin Corporation - Class A\nCommon Stock (APP) [ST] S (partial) 10/14/2026 11/09/2026 $15,001 -\n$50,000\n\nCalifornia Health Facilities\nFinancing Authority Rev Bonds\n[GS]\n P 10/23/2026 11/09/2026 $250,001 -\n$500,000\n\nSP Berkshire Hathaway Inc. New (BRK.B) [ST] E 10/01/2026 10/02/2026 Over $50,000,000\n";

    #[test]
    fn reads_trades() {
        let t = parse_report(TEXT);
        assert_eq!(t.len(), 4);
        assert_eq!(t[0].ticker, "ARE");
        assert_eq!(t[0].asset, "Alexandria Real Estate Equities, Inc. Common Stock (ARE)");
        assert_eq!((t[0].kind.as_str(), t[0].date.as_str(), t[0].low, t[0].high), ("P", "2026-10-20", 1001.0, 15000.0));
        assert_eq!(t[1].kind, "S (partial)");
        assert_eq!((t[1].low, t[1].high), (15001.0, 50000.0));
        assert_eq!((t[2].asset_type.as_str(), t[2].ticker.as_str()), ("GS", ""));
        assert_eq!((t[3].owner.as_str(), t[3].ticker.as_str(), t[3].kind.as_str()), ("SP", "BRK.B", "E"));
        assert_eq!(t[3].low, 50_000_000.0);
    }

    #[test]
    fn rc4_and_owner_password() {
        // RC4 test vector (Key / Plaintext → BBF316E8D940AF0AD3)
        assert_eq!(rc4(b"Key", b"Plaintext"), vec![0xBB, 0xF3, 0x16, 0xE8, 0xD9, 0x40, 0xAF, 0x0A, 0xD3]);
        // /O made from a user password with an empty owner password (algorithm 3) gives it back
        use md5::{Digest, Md5};
        let user = b"secret";
        let mut padded = user.to_vec();
        padded.extend_from_slice(&PAD[..32 - user.len()]);
        let mut key = Md5::digest(PAD).to_vec();
        for _ in 0..50 {
            key = Md5::digest(&key[..16]).to_vec();
        }
        let mut o = rc4(&key[..16], &padded);
        for i in 1..20u8 {
            let k: Vec<u8> = key[..16].iter().map(|b| b ^ i).collect();
            o = rc4(&k, &o);
        }
        assert_eq!(owner_to_user(b"", &o, 3, 16), padded);
    }

    /// DW_TEST_PDF=<a downloaded report> cargo test -p dw-equities real_report -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_report() {
        let b = std::fs::read(std::env::var("DW_TEST_PDF").unwrap()).unwrap();
        let text = pdf_text(b).unwrap();
        let t = parse_report(&text);
        println!("{} trades: {:?}", t.len(), t.first());
        assert!(!t.is_empty());
    }

    #[test]
    fn typed_year() {
        assert_eq!(trade_date("2026-12-26", "2026-01-21"), "2025-12-26");
        assert_eq!(trade_date("2026-06-11", "2026-06-11"), "2026-06-11");
        assert_eq!(trade_date("2026-07-31", "2026-07-13"), "2026-07-31");
    }

    #[test]
    fn reads_index() {
        let xml = "<FinancialDisclosure><Member><Prefix>Hon.</Prefix><Last>Yakym</Last><First>Rudy C.</First><Suffix>III</Suffix><FilingType>P</FilingType><StateDst>IN02</StateDst><Year>2026</Year><FilingDate>10/20/2026</FilingDate><DocID>20035691</DocID></Member><Member><Last>X</Last><First>Y</First><FilingType>O</FilingType><DocID>1</DocID></Member></FinancialDisclosure>";
        let f = parse_index(xml);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].member, "Rudy C. Yakym III");
        assert_eq!(f[0].filed, "2026-10-20");
        assert!(!f[0].paper());
        assert!(f[0].url().ends_with("/2026/20035691.pdf"));
    }
}
