//! "AUTOMATED READ": rule-based reading of a news text, no language model (the Qt app's news::AutoRead).
//! points: up to 5 sentences carrying figures; banks and countries mentioned (most mentioned first); symbols the text
//! is about (app instruments, for live quotes); tone -1 dovish/weak … +1 hawkish/strong from word counts.
use dw_core::i18n::tr;
use dw_market::instruments::{self, Category};
use fancy_regex::Regex as FRegex;
use regex::Regex;
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::sync::OnceLock;

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoRead {
    pub points: Vec<String>,
    pub banks: Vec<String>,
    /// In the interface language.
    pub countries: Vec<String>,
    pub symbols: Vec<String>,
    pub figures: Vec<String>,
    pub tone: i32,
    pub tone_words: String,
    pub words: usize,
    pub read_minutes: usize,
}

struct Rule {
    name: &'static str,
    re: Regex,
}
fn r(name: &'static str, p: &str) -> Rule {
    Rule { name, re: Regex::new(p).unwrap() }
}
fn bank_rules() -> &'static Vec<Rule> {
    static R: OnceLock<Vec<Rule>> = OnceLock::new();
    R.get_or_init(|| {
        vec![
            r("Fed", r"(?i)\b(fed|feds|fomc|federal reserve|powell|warsh)\b"),
            r("ECB", r"(?i)\b(ecb|european central bank|lagarde)\b"),
            r("BoE", r"(?i)\b(boe|bank of england|bailey)\b"),
            r("BoJ", r"(?i)\b(boj|bank of japan|ueda)\b"),
            r("SNB", r"(?i)\b(snb|swiss national bank)\b"),
            r("BoC", r"(?i)\b(boc|bank of canada|macklem)\b"),
            r("RBA", r"(?i)\b(rba|reserve bank of australia|bullock)\b"),
            r("RBNZ", r"(?i)\b(rbnz|reserve bank of new zealand)\b"),
            r("PBoC", r"(?i)\b(pboc|people's bank of china)\b"),
        ]
    })
}
fn country_rules() -> &'static Vec<Rule> {
    static R: OnceLock<Vec<Rule>> = OnceLock::new();
    R.get_or_init(|| {
        vec![
            r("United States", r"\b(US|U\.S\.|[Uu]nited [Ss]tates|American|America|Washington|Wall Street)\b"),
            r("Euro area", r"(?i)\b(euro ?zone|euro area|eurozone)\b"),
            r("Germany", r"(?i)\b(germany|german)\b"),
            r("France", r"(?i)\b(france|french)\b"),
            r("Italy", r"(?i)\b(italy|italian)\b"),
            r("United Kingdom", r"(?i)\b(uk|u\.k\.|britain|british|england)\b"),
            r("Japan", r"(?i)\b(japan|japanese|tokyo)\b"),
            r("China", r"(?i)\b(china|chinese|beijing)\b"),
            r("Canada", r"(?i)\b(canada|canadian)\b"),
            r("Australia", r"(?i)\b(australia|australian)\b"),
            r("New Zealand", r"(?i)\b(new zealand)\b"),
            r("Switzerland", r"(?i)\b(switzerland|swiss)\b"),
            r("Russia", r"(?i)\b(russia|russian|kremlin)\b"),
            r("Ukraine", r"(?i)\b(ukraine|ukrainian)\b"),
            r("Iran", r"(?i)\b(iran|iranian|tehran)\b"),
            r("Saudi Arabia", r"(?i)\b(saudi)\b"),
            r("India", r"(?i)\b(india|indian)\b"),
            r("Mexico", r"(?i)\b(mexico|mexican)\b"),
        ]
    })
}
fn symbol_rules() -> &'static Vec<Rule> {
    static R: OnceLock<Vec<Rule>> = OnceLock::new();
    R.get_or_init(|| {
        vec![
            r("XAUUSD", r"(?i)\b(gold|bullion|xau)\b"), r("XAGUSD", r"(?i)\bsilver\b"), r("WTI", r"(?i)\b(oil|crude|wti|opec)\b"), r("BRENT", r"(?i)\bbrent\b"),
            r("NATGAS", r"(?i)\bnatural gas\b"), r("COPPER", r"(?i)\bcopper\b"),
            r("DXY", r"(?i)\b(dollar index|dxy|greenback|the dollar|us dollar|u\.s\. dollar)\b"),
            r("EURUSD", r"(?i)\b(eur/usd|eurusd|the euro)\b"), r("USDJPY", r"(?i)\b(usd/jpy|usdjpy|the yen|japanese yen)\b"),
            r("GBPUSD", r"(?i)\b(gbp/usd|gbpusd|cable|sterling|the pound)\b"), r("AUDUSD", r"(?i)\b(aud/usd|audusd|aussie dollar|australian dollar)\b"),
            r("USDCAD", r"(?i)\b(usd/cad|usdcad|loonie|canadian dollar)\b"), r("USDCHF", r"(?i)\b(usd/chf|usdchf|swiss franc)\b"),
            r("NZDUSD", r"(?i)\b(nzd/usd|kiwi|new zealand dollar)\b"), r("SPX", r"(?i)\b(s&p 500|s&p500|s&p|spx|wall street)\b"),
            r("NDX", r"(?i)\b(nasdaq 100|nasdaq-100|ndx|nasdaq)\b"), r("DOW", r"(?i)\b(dow jones|the dow|djia)\b"), r("VIX", r"(?i)\b(vix|volatility index)\b"),
            r("US10Y", r"(?i)\b(10-year|ten-year|treasury yields?|treasuries|bond yields?)\b"), r("US13W", r"(?i)\b(t-bills?|bill auction)\b"),
            r("DAX", r"(?i)\bdax\b"), r("FTSE", r"(?i)\bftse\b"), r("NIKKEI", r"(?i)\bnikkei\b"), r("STOXX50", r"(?i)\b(euro stoxx|stoxx 50|european stocks)\b"),
            r("HSI", r"(?i)\bhang seng\b"), r("BTCUSD", r"(?i)\b(bitcoin|btc)\b"), r("ETHUSD", r"(?i)\b(ethereum|ether)\b"),
        ]
    })
}

pub fn auto_read(title: &str, text: &str) -> AutoRead {
    let mut out = AutoRead::default();
    let all = format!("{title}. {text}");
    out.words = text.split_whitespace().count();
    out.read_minutes = ((out.words + 220) / 230).max(1);
    let rank = |rules: &[Rule], max: usize| -> Vec<&'static str> {
        let mut hits: Vec<(usize, &'static str)> = rules.iter().map(|r| (r.re.find_iter(&all).count(), r.name)).filter(|h| h.0 > 0).collect();
        hits.sort_by(|a, b| b.0.cmp(&a.0));
        hits.into_iter().take(max).map(|h| h.1).collect()
    };
    out.banks = rank(bank_rules(), 4).into_iter().map(str::to_string).collect();
    out.countries = rank(country_rules(), 5).into_iter().map(|c| tr("news", c)).collect();
    let mut syms: Vec<String> = rank(symbol_rules(), 6).into_iter().map(str::to_string).collect();
    const FIRST_OK: &[&str] = &["JPMorgan", "Exxon", "Goldman", "Procter", "Coca-Cola", "Johnson"];
    // each stock's two patterns (its ticker, its name) built once, not at every read (~60 compiled per call)
    type StockRe = (&'static str, usize, Regex, Regex);
    static STOCKS: OnceLock<Vec<StockRe>> = OnceLock::new();
    let stocks = STOCKS.get_or_init(|| {
        instruments::instruments()
            .into_iter()
            .filter(|inst| inst.category == Category::Stock)
            .map(|inst| {
                let tick = Regex::new(&format!(r"(\(|\$|:){}\b", regex::escape(inst.symbol))).unwrap();
                let first = inst.name.split(' ').next().unwrap_or("");
                let one = !inst.name.contains(' ');
                let alt = if FIRST_OK.contains(&first) { format!("|{}", regex::escape(first)) } else { String::new() };
                let ci = if one && inst.name.len() >= 5 { "(?i)" } else { "" };
                let name = Regex::new(&format!(r"{ci}\b({}{alt})\b", regex::escape(inst.name))).unwrap();
                (inst.symbol, inst.name.len(), tick, name)
            })
            .collect()
    });
    for (symbol, name_len, tick, name) in stocks {
        if syms.len() >= 8 {
            continue;
        }
        if (tick.is_match(&all) || (*name_len > 2 && name.is_match(&all))) && !syms.iter().any(|s| s == symbol) {
            syms.push(symbol.to_string());
        }
    }
    for (bank, sym) in [("Fed", "DXY"), ("ECB", "EURUSD"), ("BoJ", "USDJPY"), ("BoE", "GBPUSD")] {
        if out.banks.iter().any(|b| b == bank) && !syms.iter().any(|s| s == sym) {
            syms.push(sym.into());
        }
    }
    syms.truncate(8);
    out.symbols = syms;

    static FIG: OnceLock<Regex> = OnceLock::new();
    static SENT: OnceLock<FRegex> = OnceLock::new();
    static EXPECT: OnceLock<Regex> = OnceLock::new();
    let fig = FIG.get_or_init(|| {
        Regex::new(r"(?i)(?:[$€£¥]\s?\d[\d,.]*\s?(?:billion|million|trillion|bn|mn|[kmbt]\b)?)|(?:[-+]?\d[\d,.]*\s?(?:%|percent|bps?\b|basis points?|pips?\b))|(?:\b\d[\d,.]*\s?(?:billion|million|trillion)\b)").unwrap()
    });
    let mut seen = HashSet::new();
    for m in fig.find_iter(&all) {
        let f = m.as_str().trim().to_string();
        if out.figures.len() < 12 && seen.insert(f.clone()) {
            out.figures.push(f);
        }
    }
    let sentence = SENT.get_or_init(|| FRegex::new(r#"(?<=[.!?])\s+(?=[A-Z“"'])"#).unwrap());
    let expect = EXPECT.get_or_init(|| Regex::new(r"(?i)\b(vs|versus|expected|estimate|forecast|prior|consensus)\b").unwrap());
    let mut sents = vec![];
    let mut last = 0;
    for m in sentence.find_iter(text).flatten() {
        sents.push(&text[last..m.start()]);
        last = m.end();
    }
    sents.push(&text[last..]);
    let mut scored: Vec<(i64, String)> = vec![];
    for (i, raw) in sents.iter().enumerate() {
        let mut s = crate::util::simplified(raw);
        if s.chars().count() < 30 {
            continue;
        }
        let mut sc = fig.find_iter(&s).count() as i64 * 2;
        if expect.is_match(&s) {
            sc += 2;
        }
        if bank_rules().iter().any(|r| r.re.is_match(&s)) {
            sc += 1;
        }
        if sc < 2 {
            continue;
        }
        if s.chars().count() > 190 {
            let cut: String = s.chars().take(187).collect();
            s = format!("{}…", cut.rsplit_once(' ').map(|x| x.0).unwrap_or(&cut));
        }
        scored.push((sc * 1000 - i as i64, s));
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, s) in scored {
        if out.points.len() < 5 && !out.points.contains(&s) {
            out.points.push(s);
        }
    }
    const WORDS: &[(&str, i32)] = &[
        ("hike", 1), ("hikes", 1), ("hawkish", 1), ("tighten", 1), ("tightening", 1), ("inflation", 1), ("strong", 1), ("beat", 1), ("beats", 1), ("surge", 1),
        ("surges", 1), ("higher", 1), ("rally", 1), ("cut", -1), ("cuts", -1), ("dovish", -1), ("easing", -1), ("weak", -1), ("weaker", -1), ("slowdown", -1),
        ("recession", -1), ("miss", -1), ("misses", -1), ("falls", -1), ("drop", -1), ("lower", -1), ("slump", -1),
    ];
    let low = all.to_lowercase();
    let mut cnt: BTreeMap<&str, i32> = BTreeMap::new();
    let mut tone = 0;
    static WORD_RE: OnceLock<Vec<Regex>> = OnceLock::new();
    let word_re = WORD_RE.get_or_init(|| WORDS.iter().map(|(w, _)| Regex::new(&format!(r"\b{w}\b")).unwrap()).collect());
    for ((w, s), re) in WORDS.iter().zip(word_re) {
        let n = re.find_iter(&low).count() as i32;
        if n > 0 {
            cnt.insert(w, n * s);
            tone += n * s;
        }
    }
    out.tone = if tone > 1 { 1 } else if tone < -1 { -1 } else { 0 };
    let mut top: Vec<(i32, &str)> = cnt.iter().map(|(k, v)| (v.abs(), *k)).collect();
    top.sort_by(|a, b| b.0.cmp(&a.0));
    out.tone_words = top.iter().take(4).map(|(n, w)| format!("{w} ×{n}")).collect::<Vec<_>>().join(", ");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn read() {
        let r = auto_read("Fed hikes by 25 bp", "The Federal Reserve raised rates by 25 bp to 4.5%, versus 4.25% expected. Powell said inflation is strong. Gold fell.");
        assert_eq!(r.banks.first().map(|s| s.as_str()), Some("Fed"));
        assert!(r.symbols.contains(&"DXY".to_string()) && r.symbols.contains(&"XAUUSD".to_string()));
        assert_eq!(r.tone, 1);
        assert!(!r.points.is_empty());
    }
}
