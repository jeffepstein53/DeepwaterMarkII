//! Economic data headlines from the wire, parsed into figures (fills calendar actuals) — the Qt app's news/DataHeadline.
//!
//!   investingLive: "US October PPI +6.5% vs +6.6% expected"
//!   FinancialJuice: "US Initial Jobless Claims Actual 224K (Forecast 220K, Previous 218K)"
//!
//! The parser only reads what the headline states; matching it to an event is the calendar's (calendar::apply_headline).
use crate::util::simplified;
use crate::value::{parse_value, Value};
use fancy_regex::Regex as FRegex;
use regex::Regex;
use std::sync::OnceLock;

#[derive(Clone, Debug, Default)]
pub struct DataHeadline {
    pub currency: String,
    /// Words between the region and the figures, lowercased ("october ppi").
    pub indicator: String,
    /// "y/y", "m/m", "q/q" when the headline states it.
    pub period: String,
    pub actual: Value,
    pub forecast: Value,
    pub previous: Value,
    pub revised: Value,
    pub country: String,
    /// The headline's words before its figures.
    pub name: String,
    /// FinancialJuice's fixed format, every figure labelled.
    pub structured: bool,
}

const NUM: &str = r"(?<![A-Za-z0-9.])[-+]?(?:C\$|A\$|NZ\$|\$|€|£|¥)?\d[\d,]*(?:\.\d+)?(?:\s?(?:%|bn\b|million\b|billion\b|trillion\b|[KkMmBbTt](?![/A-Za-z])))?";
const PER: &str = r"(?:y/y|m/m|q/q|yoy|mom|qoq|annuali[sz]ed|saar)";

fn to_value(s: &str) -> Value {
    static CUR: OnceLock<Regex> = OnceLock::new();
    static MIL: OnceLock<Regex> = OnceLock::new();
    static BIL: OnceLock<Regex> = OnceLock::new();
    static TRI: OnceLock<Regex> = OnceLock::new();
    static SP: OnceLock<Regex> = OnceLock::new();
    let mut s = s.trim().to_string();
    s = CUR.get_or_init(|| Regex::new(r"C\$|A\$|NZ\$|\$|€|£|¥").unwrap()).replace_all(&s, "").into_owned();
    s = MIL.get_or_init(|| Regex::new(r"(?i)\s?million$").unwrap()).replace(&s, "M").into_owned();
    s = BIL.get_or_init(|| Regex::new(r"(?i)\s?billion$|\s?bn$").unwrap()).replace(&s, "B").into_owned();
    s = TRI.get_or_init(|| Regex::new(r"(?i)\s?trillion$").unwrap()).replace(&s, "T").into_owned();
    s = SP.get_or_init(|| Regex::new(r"\s+([%KkMmBbTt])$").unwrap()).replace(&s, "$1").into_owned();
    if let Some(last) = s.chars().last() {
        if matches!(last, 'k' | 'm' | 'b' | 't') {
            s.pop();
            s.push(last.to_ascii_uppercase());
        }
    }
    if s.starts_with('+') {
        s.remove(0);
    }
    parse_value(&s)
}

struct Region {
    re: &'static str,
    ccy: &'static str,
    country: &'static str,
}
const REGIONS: &[Region] = &[
    Region { re: r"\b(US|U\.S\.|United States|American)\b", ccy: "USD", country: "US" },
    Region { re: r"\b(Canada|Canadian)\b", ccy: "CAD", country: "CA" },
    Region { re: r"\b(UK|U\.K\.|Britain|British)\b", ccy: "GBP", country: "GB" },
    Region { re: r"\b(Eurozone|Euro ?zone|Euro area|EZ)\b", ccy: "EUR", country: "EZ" },
    Region { re: r"\b(Germany|German)\b", ccy: "EUR", country: "DE" },
    Region { re: r"\b(France|French)\b", ccy: "EUR", country: "FR" },
    Region { re: r"\b(Italy|Italian)\b", ccy: "EUR", country: "IT" },
    Region { re: r"\b(Spain|Spanish)\b", ccy: "EUR", country: "ES" },
    Region { re: r"\b(Japan|Japanese|Tokyo)\b", ccy: "JPY", country: "JP" },
    Region { re: r"\b(Australia|Australian)\b", ccy: "AUD", country: "AU" },
    Region { re: r"\b(NZ|New Zealand)\b", ccy: "NZD", country: "NZ" },
    Region { re: r"\b(Switzerland|Swiss)\b", ccy: "CHF", country: "CH" },
    Region { re: r"\b(China|Chinese)\b", ccy: "CNY", country: "CN" },
];
const US_ONLY: &str = r"(?i)\b(JOLTS|EIA|ISM|UMich|University of Michigan|ADP|Richmond Fed|Philly Fed|Philadelphia Fed|Empire State|Case-Shiller|FHFA|Chicago PMI|crude oil inventories|initial jobless claims|non-?farm payrolls)\b";

fn region_res() -> &'static Vec<Regex> {
    static R: OnceLock<Vec<Regex>> = OnceLock::new();
    R.get_or_init(|| REGIONS.iter().map(|r| Regex::new(&format!("(?i){}", r.re)).unwrap()).collect())
}

fn clean_indicator(s: &str) -> String {
    static MONTHS: OnceLock<Regex> = OnceLock::new();
    static NOISE: OnceLock<Regex> = OnceLock::new();
    let mut s = s.to_lowercase();
    s = MONTHS
        .get_or_init(|| Regex::new(r"\b(january|february|march|april|may|june|july|august|september|october|november|december|jan|feb|mar|apr|jun|jul|aug|sep|sept|oct|nov|dec)\b").unwrap())
        .replace_all(&s, "")
        .into_owned();
    s = NOISE
        .get_or_init(|| Regex::new(r"\b(20\d\d|q[1-4]|for|the|weekly|of|at|in|month|reading|data)\b|[,:()–—-]+").unwrap())
        .replace_all(&s, "")
        .into_owned();
    for r in region_res() {
        s = r.replace_all(&s, "").into_owned();
    }
    simplified(&s)
}

fn fj_re() -> &'static FRegex {
    static R: OnceLock<FRegex> = OnceLock::new();
    R.get_or_init(|| {
        FRegex::new(&format!(
            r"(?i)^(.*?)\s+Actual\s+({NUM})\s*\(\s*Forecast\s+({NUM}|-|N/A)?\s*,\s*Previous\s+({NUM}|-|N/A)\s*(?:,\s*Revis(?:ed|ion)\s+({NUM}|-|N/A)\s*)?\)"
        ))
        .unwrap()
    })
}
fn vs_re() -> &'static FRegex {
    static R: OnceLock<FRegex> = OnceLock::new();
    R.get_or_init(|| {
        FRegex::new(&format!(
            r"(?i)^(.*?)\s*({NUM})\s*({PER})?\s*,?\s*(?:vs\.?|versus)\s+({NUM})\s*({PER})?\s*(expected|exp\.?|estimates?|est\.?|consensus|forecast|prior|previous|prelim(?:inary)?)\b"
        ))
        .unwrap()
    })
}
fn exp_re() -> &'static FRegex {
    static R: OnceLock<FRegex> = OnceLock::new();
    R.get_or_init(|| {
        FRegex::new(&format!(
            r"(?i)^(.*?)\s*({NUM})\s*({PER})?\s*,?\s*(?:expected|exp\.?|estimate|est\.?)\s+({NUM})(?:\s*,?\s*prior\s+({NUM}))?"
        ))
        .unwrap()
    })
}

fn not_na(s: &str) -> bool {
    !s.is_empty() && s != "-" && !s.eq_ignore_ascii_case("N/A")
}

pub fn parse_data_headline(input: &str) -> Option<DataHeadline> {
    let t = simplified(input).replace('−', "-").replace('–', "-");
    let mut h = DataHeadline::default();
    let head: String;
    let cap = |c: &fancy_regex::Captures, i: usize| c.get(i).map(|m| m.as_str().to_string()).unwrap_or_default();
    if let Ok(Some(m)) = fj_re().captures(&t) {
        head = cap(&m, 1);
        h.actual = to_value(&cap(&m, 2));
        if not_na(&cap(&m, 3)) {
            h.forecast = to_value(&cap(&m, 3));
        }
        if not_na(&cap(&m, 4)) {
            h.previous = to_value(&cap(&m, 4));
        }
        if not_na(&cap(&m, 5)) {
            h.revised = to_value(&cap(&m, 5));
        }
        h.structured = true;
    } else if let Ok(Some(m)) = vs_re().captures(&t) {
        head = cap(&m, 1);
        h.actual = to_value(&cap(&m, 2));
        let label = cap(&m, 6).to_lowercase();
        let second = to_value(&cap(&m, 4));
        if label.starts_with("prior") || label.starts_with("previous") || label.starts_with("prelim") {
            h.previous = second;
        } else {
            h.forecast = second;
        }
        h.period = if cap(&m, 3).is_empty() { cap(&m, 5) } else { cap(&m, 3) }.to_lowercase();
    } else if let Ok(Some(m)) = exp_re().captures(&t) {
        head = cap(&m, 1);
        h.actual = to_value(&cap(&m, 2));
        h.forecast = to_value(&cap(&m, 4));
        if !cap(&m, 5).is_empty() {
            h.previous = to_value(&cap(&m, 5));
        }
        h.period = cap(&m, 3).to_lowercase();
    } else {
        return None;
    }
    if !h.actual.num() || (!h.forecast.num() && !h.previous.num()) {
        return None;
    }
    static NOT_DATA: OnceLock<Regex> = OnceLock::new();
    if NOT_DATA
        .get_or_init(|| Regex::new(r"(?i)\b(sets|reference rate|fixing|mid-?point|is expected to|will|to set|preview|poll)\b").unwrap())
        .is_match(&head)
    {
        return None;
    }
    if h.period.is_empty() {
        static PERRE: OnceLock<Regex> = OnceLock::new();
        if let Some(pm) = PERRE.get_or_init(|| Regex::new(&format!("(?i){PER}")).unwrap()).find(&t) {
            h.period = pm.as_str().to_lowercase();
        }
    }
    h.period = match h.period.as_str() {
        "yoy" => "y/y".into(),
        "mom" => "m/m".into(),
        "qoq" => "q/q".into(),
        _ => h.period,
    };
    for (i, r) in region_res().iter().enumerate() {
        if r.is_match(&head) {
            h.currency = REGIONS[i].ccy.into();
            h.country = REGIONS[i].country.into();
            break;
        }
    }
    static US: OnceLock<Regex> = OnceLock::new();
    if h.currency.is_empty() && US.get_or_init(|| Regex::new(US_ONLY).unwrap()).is_match(&head) {
        h.currency = "USD".into();
        h.country = "US".into();
    }
    if h.currency.is_empty() {
        return None;
    }
    h.name = simplified(&head);
    h.indicator = clean_indicator(&head);
    if h.indicator.is_empty() {
        return None;
    }
    Some(h)
}

/// The Qt app's selfTestDataHeadlines cases (DW_NEWS_SELFTEST): real headlines (investingLive, the wire archive and its
/// latest-news sitemap, Nov 2026), plus negative cases. (text, Some((currency, actual, forecast, previous, period)))
pub const SELFTEST_CASES: &[(&str, Option<(&str, &str, &str, &str, &str)>)] = &[
            ("US October PPI +6.5% vs +6.6% expected", Some(("USD", "6.5%", "6.6%", "", ""))),
            ("Germany October wholesale price index +0.4% vs +1.9% m/m prior", Some(("EUR", "0.4%", "", "1.9%", "m/m"))),
            ("Crude oil inventories +4.657 million versus -1.109 million estimate", Some(("USD", "4.657M", "-1.109M", "", ""))),
            ("China October 2026 CPI 0.7% y/y, expected 0.8%, prior 0.9%", Some(("CNY", "0.7%", "0.8%", "0.9%", "y/y"))),
            ("Canada employment change for October 4.7K vs 13.6K estimate", Some(("CAD", "4.7K", "13.6K", "", ""))),
            ("US new home sales for September 0.676m annualized vs 0.650m estimate", Some(("USD", "0.676M", "0.650M", "", "annualized"))),
            ("US Initial Jobless Claims Actual 224K (Forecast 220K, Previous 218K)", Some(("USD", "224K", "220K", "218K", ""))),
            ("Italy Q3 preliminary GDP 0.0% vs 0.1% q/q expected", Some(("EUR", "0.0%", "0.1%", "", "q/q"))),
            ("US ADP Wkly Employment Change Actual 21k (Forecast -, Previous 23.75k, Revised 23k)", Some(("USD", "21K", "", "23.75K", ""))),
            ("US PCE Price Index YoY Actual 3.8% (Forecast 3.8%, Previous 3.6% ,Revision 3.7%)", Some(("USD", "3.8%", "3.8%", "3.6%", "y/y"))),
            ("German Service PMI Flash Actual 54 (Forecast 52.3, Previous 52.5)", Some(("EUR", "54", "52.3", "52.5", ""))),
            (" PBOC sets USD/ CNY reference rate for today at 6.7152 (vs. estimate at 6.6756)", None),
            ("PBOC is expected to set the USD/CNY reference rate at 6.6756 – Reuters estimate", None),
            ("Eurozone Q3 GDP unchanged in second estimate as uneven growth clouds the outlook", None),
            ("Fed's Collins: essential for Fed to reduce inflation to 2%", None),
            ("BoE's Pill says market expectations implying rates near 5% in 2027 are 'not outrageous' - FT", None),
        ];

fn summary(r: &DataHeadline) -> String {
    format!("{} a={} f={} p={} per={}", r.currency, r.actual.text, r.forecast.text, r.previous.text, r.period)
}

/// DW_NEWS_SELFTEST (the Qt app's selfTestDataHeadlines): the sample cases (PASS/FAIL on stderr), then every archived
/// wire headline of this profile (`paths::data("wire")/*.jsonl`, k == 0) with what the parser reads, for review (no
/// expectation), and the total. Returns the number of failed cases (the process's exit code).
pub fn self_test() -> i32 {
    let mut fails = 0;
    for (text, want) in SELFTEST_CASES {
        let got = parse_data_headline(text).map(|r| summary(&r)).unwrap_or_else(|| "none".into());
        let want = want.map(|(c, a, f, p, per)| format!("{c} a={a} f={f} p={p} per={per}")).unwrap_or_else(|| "none".into());
        let ok = got == want;
        if !ok {
            fails += 1;
        }
        eprintln!("[headline-test] {}  {}\n    got  {}\n    want {}", if ok { "PASS" } else { "FAIL" }, text, got, want);
    }
    let mut files: Vec<_> = std::fs::read_dir(dw_core::paths::data("wire"))
        .map(|d| d.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "jsonl")).collect())
        .unwrap_or_default();
    files.sort();
    let (mut seen, mut parsed) = (0, 0);
    for f in files {
        let Ok(body) = std::fs::read_to_string(&f) else { continue };
        for line in body.lines() {
            let Ok(o) = serde_json::from_str::<serde_json::Value>(line) else { continue };
            if !o.is_object() || o["k"].as_i64().unwrap_or(0) != 0 {
                continue;
            }
            seen += 1;
            let x = o["x"].as_str().unwrap_or_default();
            if let Some(r) = parse_data_headline(x) {
                parsed += 1;
                eprintln!("[headline-archive] {} → {} a={} f={} p={} per={} ind='{}'", x, r.currency, r.actual.text, r.forecast.text, r.previous.text, r.period, r.indicator);
            }
        }
    }
    eprintln!("[headline-archive] {seen} headlines, {parsed} parsed as data");
    fails
}

#[cfg(test)]
mod tests {
    use super::*;
    // The Qt app's selfTestDataHeadlines (DW_NEWS_SELFTEST): its sample cases.
    #[test]
    fn real_headlines() {
        let mut fails = vec![];
        for (text, want) in SELFTEST_CASES {
            let got = parse_data_headline(text).map(|r| summary(&r));
            let want = want.map(|(c, a, f, p, per)| format!("{c} a={a} f={f} p={p} per={per}"));
            if got != want {
                fails.push(format!("{text}\n  got  {got:?}\n  want {want:?}"));
            }
        }
        assert!(fails.is_empty(), "{}", fails.join("\n"));
    }
}
