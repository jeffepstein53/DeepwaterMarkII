//! Published tables of what the market prices for the next policy meetings, read where no futures feed is open to the
//! app (the Qt app's macro/RateTables): Trading Economics' implied-rates page, investingLive's weekly article, and which
//! bank a calendar event's decision belongs to. FinancialJuice's probability pictures need OCR (Apple Vision in the Qt
//! app): not read here (see banks.rs).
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

#[cfg(test)]
mod tests {
    use super::*;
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
