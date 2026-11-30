//! Published tables of what the market prices for the next policy meetings, read where no futures feed is open to the
//! app (the Qt app's macro/RateTables): Trading Economics' implied-rates page, investingLive's weekly article, and which
//! bank a calendar event's decision belongs to, and FinancialJuice's probability pictures once read by OCR (ocr.rs).
use chrono::NaiveDate;
use fancy_regex::Regex as FRegex;
use regex::Regex;
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug)]
pub struct Outcome {
    pub rate: f64,
    pub p: f64,
}
#[derive(Clone, Debug, Default)]
pub struct Implied {
    pub current: f64,
    pub rate: f64,
    pub bp: f64,
    pub meeting: Option<NaiveDate>,
}
#[derive(Clone, Debug, Default)]
pub struct Page {
    pub next: Vec<Outcome>,
    pub banks: HashMap<String, Implied>,
}
#[derive(Clone, Debug)]
pub struct Weekly {
    pub next_bp: f64,
    pub chance: f64,
    pub what: String,
    pub year_end_bp: f64,
    pub next_year_bp: f64,
}

fn month_of(t: &str) -> u32 {
    dw_news::util::month_index(t).unwrap_or(0)
}
fn plain(t: &str) -> String {
    t.replace('\u{2212}', "-").replace('\u{2013}', "-").replace(',', ".")
}
fn cell(s: &str) -> String {
    static TAG: OnceLock<Regex> = OnceLock::new();
    let s = TAG.get_or_init(|| Regex::new(r"<[^>]*>").unwrap()).replace_all(s, "");
    dw_news::util::simplified(&s.replace("&nbsp;", " ").replace("&amp;", "&").replace("&#8211;", "\u{2013}"))
}

fn read_sentence(page: &str, out: &mut Page) {
    static RX: OnceLock<Regex> = OnceLock::new();
    let rx = RX.get_or_init(|| {
        Regex::new(concat!(
            r"Reserve Bank of Australia(?:'|&#x27;|&#39;|&apos;)s policy rate stands at (\d+(?:\.\d+)?)%\. Interest rate futures price an ",
            r"implied rate of (\d+(?:\.\d+)?)% at the (\d{1,2} [A-Z][a-z]+ \d{4}) decision, ([^<>]{0,80}?)\. Markets assign an? ",
            r"(\d+(?:\.\d+)?)% probability to a cut, (\d+(?:\.\d+)?)% to no change and (\d+(?:\.\d+)?)% to a hike"
        ))
        .unwrap()
    });
    let Some(m) = rx.captures(page) else { return };
    static MOVE: OnceLock<Regex> = OnceLock::new();
    let mv = MOVE.get_or_init(|| Regex::new(r"(\d+(?:\.\d+)?) basis points? (above|below)").unwrap());
    let current: f64 = m[1].parse().unwrap_or(f64::NAN);
    let implied: f64 = m[2].parse().unwrap_or(f64::NAN);
    let bp = match mv.captures(&m[4]) {
        Some(mm) => (if &mm[2] == "below" { -1.0 } else { 1.0 }) * mm[1].parse::<f64>().unwrap_or(0.0),
        None => (implied - current) * 100.0,
    };
    let Ok(meeting) = NaiveDate::parse_from_str(&m[3], "%d %B %Y") else { return };
    if (bp - (implied - current) * 100.0).abs() > 1.5 {
        return;
    }
    out.banks.insert("RBA".into(), Implied { current, rate: implied, bp, meeting: Some(meeting) });
    let (cut, hold, hike): (f64, f64, f64) = (m[5].parse().unwrap_or(0.0), m[6].parse().unwrap_or(0.0), m[7].parse().unwrap_or(0.0));
    let sum = cut + hold + hike;
    if (sum - 100.0).abs() > 2.0 || (25.0 * (hike - cut) / sum - bp).abs() > 2.0 {
        return;
    }
    if cut > 0.0 {
        out.next.push(Outcome { rate: current - 0.25, p: cut / sum });
    }
    out.next.push(Outcome { rate: current, p: hold / sum });
    if hike > 0.0 {
        out.next.push(Outcome { rate: current + 0.25, p: hike / sum });
    }
}

pub fn read_trading_economics(html: &[u8]) -> Page {
    let mut out = Page::default();
    let s = String::from_utf8_lossy(html).into_owned();
    if let Some(at) = s.find("title=\"Target Rate") {
        let end = s[at..].find("</table>").map(|e| at + e).unwrap_or(s.len());
        let tab = &s[at..end];
        static ROW: OnceLock<Regex> = OnceLock::new();
        let row = ROW.get_or_init(|| Regex::new(r"(?s)<tr[^>]*>\s*<td[^>]*>(.*?)</td>\s*<td[^>]*>(.*?)</td>").unwrap());
        let mut sum = 0.0;
        for m in row.captures_iter(tab) {
            let (r, p) = (cell(&m[1]).replace('%', "").parse::<f64>(), cell(&m[2]).replace('%', "").parse::<f64>());
            if let (Ok(r), Ok(p)) = (r, p) {
                out.next.push(Outcome { rate: r, p: p / 100.0 });
                sum += p;
            }
        }
        if (sum - 100.0).abs() > 2.0 {
            out.next.clear();
        }
        for o in out.next.iter_mut() {
            o.p = o.p * 100.0 / sum;
        }
    }
    let countries: HashMap<&str, &str> = [("united-states", "FED"), ("euro-area", "ECB"), ("united-kingdom", "BOE"), ("japan", "BOJ"), ("canada", "BOC"), ("switzerland", "SNB"),
        ("australia", "RBA"), ("new-zealand", "RBNZ")].into_iter().collect();
    static LINE: OnceLock<FRegex> = OnceLock::new();
    static TD: OnceLock<Regex> = OnceLock::new();
    let line = LINE.get_or_init(|| FRegex::new(r#"(?s)href="/([a-z-]+)/implied-rates"((?:(?!</tr>).)*)</tr>"#).unwrap());
    let td = TD.get_or_init(|| Regex::new(r"(?s)<td[^>]*>(.*?)</td>").unwrap());
    for m in line.captures_iter(&s).flatten() {
        let Some(id) = countries.get(&m[1]) else { continue };
        if out.banks.contains_key(*id) {
            continue;
        }
        let c: Vec<String> = td.captures_iter(&m[2]).map(|x| cell(&x[1])).collect();
        if c.len() < 4 {
            continue;
        }
        let cur = c[0].replace('%', "");
        let cur = cur.rsplit('\u{2013}').next().unwrap_or("").trim().to_string();
        let (Ok(current), Ok(rate), Ok(bp)) = (cur.parse::<f64>(), c[1].replace('%', "").parse::<f64>(), plain(&c[2].replace("bp", "")).trim().parse::<f64>()) else { continue };
        let d: Vec<&str> = c[3].split_whitespace().collect();
        let meeting = if d.len() == 3 {
            dw_news::util::ymd(2000 + d[2][d[2].len().saturating_sub(2)..].parse::<i32>().unwrap_or(0), month_of(d[1]), d[0].parse().unwrap_or(0))
        } else {
            None
        };
        out.banks.insert(id.to_string(), Implied { current, rate, bp, meeting });
    }
    if out.next.is_empty() && out.banks.is_empty() {
        read_sentence(&s, &mut out);
    }
    out
}

/// Expected change at the next meeting, bp (outcomes against the rate in force); NaN when they are about another rate.
pub fn expected_bp(next: &[Outcome], rate: f64) -> f64 {
    if next.is_empty() || !rate.is_finite() {
        return f64::NAN;
    }
    let mut e = 0.0;
    let mut held = false;
    for o in next {
        e += o.p * (o.rate - rate) * 100.0;
        held |= (o.rate - rate).abs() < 0.03;
    }
    if held { e } else { f64::NAN }
}

/// The bank whose decision a calendar event is ("Cash Rate" of AUD: RBA), empty for any other event.
pub fn decision_of(currency: &str, title: &str) -> &'static str {
    static RX: OnceLock<Regex> = OnceLock::new();
    let rx = RX.get_or_init(|| Regex::new(r"(?i)^(?:(?:RBA|RBNZ|BoJ|SNB)\s+)?(?:(?:Official )?Cash Rate|Policy Rate|Interest Rate Decision)$").unwrap());
    let id = match currency.to_uppercase().as_str() {
        "AUD" => "RBA",
        "NZD" => "RBNZ",
        "JPY" => "BOJ",
        "CHF" => "SNB",
        _ => return "",
    };
    if rx.is_match(&dw_news::util::simplified(title)) { id } else { "" }
}

/// investingLive's weekly article on rate expectations: per bank the chance of a move at the next meeting.
pub fn read_weekly(html: &[u8]) -> HashMap<String, Weekly> {
    let mut out = HashMap::new();
    let s = String::from_utf8_lossy(html).into_owned();
    static START: OnceLock<Regex> = OnceLock::new();
    let Some(from) = START.get_or_init(|| Regex::new(r"(?i)Rate\s+(?:hikes|cuts)\s+by\s+year-end").unwrap()).find(&s).map(|m| m.start()) else { return out };
    let mut end = (from + 60000).min(s.len());
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    static TAG: OnceLock<Regex> = OnceLock::new();
    let t = TAG.get_or_init(|| Regex::new(r"<[^>]*>").unwrap()).replace_all(&s[from..end], " ");
    let t = dw_news::util::simplified(&t.replace("&nbsp;", " ").replace('\u{00A0}', " "));
    static RX: OnceLock<Regex> = OnceLock::new();
    let rx = RX.get_or_init(|| {
        Regex::new(concat!(
            r"(?i)(?P<head>Rate (?P<dir>hikes|cuts) by year-end)|",
            r"\b(?P<bank>Fed|ECB|BoE|BoJ|BoC|SNB|RBA|RBNZ)\s*:\s*(?P<bp>\d{1,3}(?:\.\d+)?)\s*bps?\s*\((?P<p>\d{1,3})\s*%\s*probability of\s*",
            r"(?P<what>rate hike|rate cut|no change)[^)]*\)(?:\s*20\d\d:\s*(?P<ny>\d{1,3})\s*bps?(?P<nycut>\s+of rate cuts)?)?"
        ))
        .unwrap()
    });
    let mut sign = 1.0;
    for m in rx.captures_iter(&t) {
        if m.name("head").is_some() {
            sign = if m["dir"].eq_ignore_ascii_case("cuts") { -1.0 } else { 1.0 };
            continue;
        }
        let id = m["bank"].to_uppercase();
        if out.contains_key(&id) {
            continue;
        }
        let chance = m["p"].parse::<f64>().unwrap_or(0.0) / 100.0;
        if chance > 1.0 {
            continue;
        }
        let what = m["what"].to_lowercase();
        let what = if what == "rate hike" { "hike" } else if what == "rate cut" { "cut" } else { "hold" };
        let next_bp = match what {
            "hike" => 25.0 * chance,
            "cut" => -25.0 * chance,
            _ => sign * 25.0 * (1.0 - chance),
        };
        let next_year_bp = m.name("ny").map(|ny| (if m.name("nycut").is_none() { sign } else { -1.0 }) * ny.as_str().parse::<f64>().unwrap_or(0.0)).unwrap_or(f64::NAN);
        out.insert(id, Weekly { next_bp, chance, what: what.into(), year_end_bp: sign * m["bp"].parse::<f64>().unwrap_or(0.0), next_year_bp });
    }
    out
}

// ------------------------------------------------------------------------------------------------ FinancialJuice pictures
/// One meeting of a FinancialJuice "<bank> Interest Rate Probabilities" picture. month: its first day; move, total in bp.
#[derive(Clone, Copy, Debug)]
pub struct Row {
    pub month: NaiveDate,
    pub implied: f64,
    pub mv: f64,
    pub total: f64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    None,
    NotATable,
    OtherBank,
    Inconsistent,
}
#[derive(Clone, Debug)]
pub struct Table {
    pub effective: f64,
    pub rows: Vec<Row>,
    pub fault: Fault,
}
impl Table {
    pub fn ok(&self) -> bool {
        !self.rows.is_empty()
    }
}

struct Token {
    text: String,
    x: f64,
    y: f64,
    h: f64,
}
// A recognised line can hold several cells ("Implied Move (bps) Total (bps)"): its words, placed in proportion.
fn tokens(lines: &[crate::ocr::Line]) -> Vec<Token> {
    let mut out = vec![];
    for l in lines {
        let t: Vec<char> = dw_news::util::simplified(&l.text).chars().collect();
        if t.is_empty() {
            continue;
        }
        let per = l.w / t.len() as f64;
        let mut from = 0usize;
        while from < t.len() {
            let to = (from..t.len()).find(|&i| t[i] == ' ').unwrap_or(t.len());
            out.push(Token { text: t[from..to].iter().collect(), x: l.x + per * (from + to) as f64 / 2.0, y: l.y + l.h / 2.0, h: l.h });
            from = to + 1;
        }
    }
    out
}
// "20.8", "-0.3", "(5.9)": the number, if the token is one.
fn number(t: &str) -> Option<f64> {
    static RX: OnceLock<Regex> = OnceLock::new();
    let rx = RX.get_or_init(|| Regex::new(r"^\(?([-+]?\d{1,3}(?:\.\d{1,3})?)\)?$").unwrap());
    rx.captures(&plain(t)).and_then(|m| m[1].parse().ok())
}
// "2.958%", "4.7480/0" (the percent sign misread): three decimals are printed.
fn rate_cell(t: &str) -> Option<f64> {
    static RX: OnceLock<Regex> = OnceLock::new();
    let rx = RX.get_or_init(|| Regex::new(r"^(-?\d{1,2}\.\d{3})").unwrap());
    rx.captures(&plain(t)).and_then(|m| m[1].parse().ok())
}
fn agree(x: f64, y: f64, tol: f64) -> bool {
    x.is_finite() && y.is_finite() && (x - y).abs() <= tol
}

/// FinancialJuice's picture, read by OCR: one row per meeting (month). A row is kept when two of its three readings agree:
/// the total, the previous total plus the move, the implied rate less the effective rate. The table stops at the first
/// row that does not hold together (the Qt app's ratetables::readPicture).
pub fn read_picture(lines: &[crate::ocr::Line], bank: &str, policy: f64) -> Table {
    let mut t = Table { effective: f64::NAN, rows: vec![], fault: Fault::NotATable };
    const BANKS: [&str; 8] = ["FED", "ECB", "BOE", "BOJ", "BOC", "RBA", "RBNZ", "SNB"];
    static EFF: OnceLock<Regex> = OnceLock::new();
    let eff_rx = EFF.get_or_init(|| Regex::new(r"(?i)Effective\s+Rate:?\s*(-?\d{1,2}[.,]\d{1,3})").unwrap());
    let mut header = f64::NAN;
    for l in lines {
        let s = dw_news::util::simplified(&l.text);
        let up = s.to_uppercase();
        if BANKS.contains(&up.as_str()) && up != bank.to_uppercase() {
            t.fault = Fault::OtherBank;
            return t;
        }
        if let Some(m) = eff_rx.captures(&s) {
            header = plain(&m[1]).parse().unwrap_or(f64::NAN);
        }
    }
    let all = tokens(lines);
    // the rows: a month at the left edge ("Dec-26")
    static MON: OnceLock<Regex> = OnceLock::new();
    let month_rx = MON.get_or_init(|| Regex::new(r"^([A-Za-z]{3})[-.\x{2013}\x{2014}]?(\d{2})$").unwrap());
    struct Found {
        month: NaiveDate,
        y: f64,
        h: f64,
    }
    let mut rows: Vec<Found> = vec![];
    for k in &all {
        if k.x > 0.15 {
            continue;
        }
        let Some(m) = month_rx.captures(&k.text) else { continue };
        let mo = month_of(&m[1]);
        if mo > 0 {
            if let Some(d) = NaiveDate::from_ymd_opt(2000 + m[2].parse::<i32>().unwrap_or(0), mo, 1) {
                rows.push(Found { month: d, y: k.y, h: k.h });
            }
        }
    }
    if rows.is_empty() {
        return t;
    }
    rows.sort_by(|a, b| a.y.partial_cmp(&b.y).unwrap_or(std::cmp::Ordering::Equal));
    let mut gap = rows[0].h; // half the smallest distance between two rows
    for i in 1..rows.len() {
        let g = (rows[i].y - rows[i - 1].y) / 2.0;
        gap = if i == 1 { g } else { gap.min(g) };
    }
    let mut eff = header;
    let mut total = 0.0;
    let (mut read, mut agreed) = (0usize, 0usize); // implied rates read, and those that go with the totals
    let mut level: Vec<f64> = vec![]; // the rate each row starts from (implied less total)
    let mut printed: Vec<f64> = vec![]; // the implied rates as printed
    let mut last: Option<NaiveDate> = None;
    for r in &rows {
        if last.map(|l| r.month <= l).unwrap_or(false) {
            break; // a misread month
        }
        let mut cells: Vec<&Token> = all.iter().filter(|k| (k.y - r.y).abs() < gap && k.x > 0.55).collect();
        cells.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));
        let mut implied = f64::NAN;
        let mut bp: Vec<f64> = vec![];
        for c in cells {
            if c.x < 0.76 {
                if let Some(v) = rate_cell(&c.text) {
                    implied = v;
                }
            } else if let Some(v) = number(&c.text) {
                bp.push(v);
            }
        }
        let (mv, sum) = if bp.len() == 2 { (bp[0], bp[1]) } else { (f64::NAN, f64::NAN) };
        if !eff.is_finite() && t.rows.is_empty() && implied.is_finite() && agree(mv, sum, 0.05) {
            eff = implied - sum / 100.0; // no header
        }
        let (a, b, c) = (sum, total + mv, (implied - eff) * 100.0);
        let mut kept = f64::NAN;
        if agree(a, b, 0.25) || agree(a, c, 0.6) {
            kept = a; // the implied rate has three decimals, the effective rate two
        } else if agree(b, c, 0.6) {
            kept = b;
        }
        if !kept.is_finite() {
            break;
        }
        let row = Row { month: r.month, total: kept, mv: kept - total, implied: if agree(kept, c, 0.6) { implied } else { eff + kept / 100.0 } };
        if implied.is_finite() {
            read += 1;
            if agree(kept, c, 0.6) {
                agreed += 1;
            }
            level.push(implied - kept / 100.0);
            printed.push(implied);
        } else {
            printed.push(f64::NAN);
        }
        t.rows.push(row);
        total = kept;
        last = Some(r.month);
    }
    // the rate in the title can be a day behind the table's own: when every row starts from one same rate close to it, that one
    if read >= 2 && agreed * 2 < read && eff.is_finite() {
        level.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let mid = level[level.len() / 2];
        if level[level.len() - 1] - level[0] <= 0.012 && (mid - eff).abs() <= 0.025 {
            eff = mid;
            agreed = read;
            for (i, row) in t.rows.iter_mut().enumerate() {
                row.implied = if printed[i].is_finite() { printed[i] } else { eff + row.total / 100.0 };
            }
        }
    }
    t.effective = eff;
    if t.rows.is_empty() || !eff.is_finite() || (read >= 2 && agreed * 2 < read) || (policy.is_finite() && (eff - policy).abs() > 0.35) {
        t.rows.clear();
        t.fault = Fault::Inconsistent;
        return t;
    }
    t.fault = Fault::None;
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ocr::Line;
    // a FinancialJuice RBA table as Vision returns it: title, header, then month / implied / move / total per row
    fn rba_lines() -> Vec<Line> {
        let mut l = vec![Line::new("RBA", 0.05, 0.02, 0.08, 0.04), Line::new("Interest Rate Probabilities", 0.15, 0.02, 0.5, 0.04),
            Line::new("Effective Rate: 3.60", 0.05, 0.08, 0.3, 0.03), Line::new("Implied Move (bps) Total (bps)", 0.56, 0.15, 0.42, 0.03)];
        let rows = [("Dec-26", "3.612%", "1.2", "1.2"), ("Feb-27", "3.689%", "7.7", "8.9"), ("Mar-27", "3.735%", "4.6", "13.5"), ("May-27", "3.802%", "6.7", "20.2")];
        for (i, (m, imp, mv, tot)) in rows.iter().enumerate() {
            let y = 0.22 + i as f64 * 0.1;
            l.push(Line::new(m, 0.03, y, 0.08, 0.03));
            l.push(Line::new(imp, 0.62, y, 0.1, 0.03));
            l.push(Line::new(mv, 0.80, y, 0.05, 0.03));
            l.push(Line::new(tot, 0.92, y, 0.05, 0.03));
        }
        l
    }
    #[test]
    fn picture_reads_and_validates() {
        let t = read_picture(&rba_lines(), "RBA", 3.60);
        assert_eq!(t.fault, Fault::None);
        assert_eq!(t.rows.len(), 4);
        assert!((t.effective - 3.60).abs() < 1e-9);
        assert_eq!(t.rows[1].month, NaiveDate::from_ymd_opt(2027, 2, 1).unwrap());
        assert!((t.rows[3].total - 20.2).abs() < 1e-9 && (t.rows[3].mv - 6.7).abs() < 1e-9 && (t.rows[3].implied - 3.802).abs() < 1e-9);
        // another bank's table, a page that is no table
        assert_eq!(read_picture(&rba_lines(), "RBNZ", f64::NAN).fault, Fault::OtherBank);
        assert_eq!(read_picture(&[Line::new("Hello", 0.1, 0.1, 0.2, 0.05)], "RBA", f64::NAN).fault, Fault::NotATable);
        // a row whose three readings disagree: the table stops there
        let mut bad = rba_lines();
        for l in bad.iter_mut() {
            if l.text == "8.9" {
                l.text = "18.9".into()
            }
            if l.text == "3.689%" {
                l.text = "3.650%".into()
            }
        }
        assert_eq!(read_picture(&bad, "RBA", f64::NAN).rows.len(), 1);
        // the policy rate too far from the effective rate
        assert_eq!(read_picture(&rba_lines(), "RBA", 4.1).fault, Fault::Inconsistent);
        // no header: the effective rate from the first row
        let nohead: Vec<Line> = rba_lines().into_iter().filter(|l| !l.text.starts_with("Effective")).collect();
        let t = read_picture(&nohead, "RBA", f64::NAN);
        assert_eq!(t.rows.len(), 4);
        assert!((t.effective - 3.60).abs() < 0.002);
    }
    #[test]
    fn picture_words_split_in_proportion() {
        let t = tokens(&[Line::new("Implied Move", 0.5, 0.1, 0.24, 0.02)]);
        assert_eq!(t.len(), 2);
        assert!((t[0].x - (0.5 + 0.02 * 3.5)).abs() < 1e-9 && (t[1].x - (0.5 + 0.02 * 10.0)).abs() < 1e-9);
        assert_eq!(number("(5.9)"), Some(5.9));
        assert_eq!(number("\u{2212}0.3"), Some(-0.3));
        assert_eq!(rate_cell("4.7480/0"), Some(4.748));
    }
    #[test]
    fn decisions_and_weekly() {
        assert_eq!(decision_of("AUD", "Cash Rate"), "RBA");
        assert_eq!(decision_of("NZD", "Official Cash Rate"), "RBNZ");
        assert_eq!(decision_of("USD", "Federal Funds Rate"), "");
        let html = b"<p>Rate cuts by year-end</p><p>Fed: 40 bps (80% probability of rate cut at the next meeting) 2027: 60 bps</p><p>Rate hikes by year-end</p><p>BoJ: 20 bps (60% probability of rate hike)</p>";
        let w = read_weekly(html);
        assert!((w["FED"].next_bp + 20.0).abs() < 1e-9 && (w["FED"].year_end_bp + 40.0).abs() < 1e-9 && (w["FED"].next_year_bp + 60.0).abs() < 1e-9);
        assert!((w["BOJ"].next_bp - 15.0).abs() < 1e-9);
        assert!((expected_bp(&[Outcome { rate: 3.85, p: 0.9 }, Outcome { rate: 3.6, p: 0.1 }], 3.85) + 2.5).abs() < 1e-9);
    }
}
