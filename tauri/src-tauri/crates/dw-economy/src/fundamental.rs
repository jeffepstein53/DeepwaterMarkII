//! Fundamental scoring of the eight major currencies (Market › Fundamental Heatmap), the Qt app's src/fundamental:
//! the scoring rules are in the Qt header and kept identical (six oriented signals in [-1, +1]; LEVEL = 100 × mean of
//! the available signals, "—" with fewer than 3; SCORE = LEVEL − mean LEVEL of the scored currencies; BIAS ±8).
//! Inputs come from the economy services (store.rs + banks.rs); `DW_FUND_INPUT=<file.json>` loads them from a test file.
use crate::banks;
use crate::registry::economy_for_currency;
use crate::store::{self, Ind};
use crate::util::fmt_date;
use chrono::{Datelike, Local, NaiveDate};
use dw_core::i18n::{tr, trf};
use regex::Regex;
use serde::{Serialize, Serializer};
use serde_json::Value as J;
use std::sync::OnceLock;

fn tw(k: &str) -> String {
    if k.is_empty() { String::new() } else { tr("seasonal", k) }
}
fn ser_nan<S: Serializer>(v: &f64, s: S) -> Result<S::Ok, S::Error> {
    crate::util::ser_f64(v, s)
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CurrencyMeta {
    pub ccy: &'static str,
    pub country: &'static str,
    pub bank_short: &'static str,
    pub bank_title: &'static str,
    pub target: f64,
    pub target_lo: f64,
    pub target_hi: f64,
    pub target_label: &'static str,
}
pub static CURRENCIES: &[CurrencyMeta] = &[
    CurrencyMeta { ccy: "USD", country: "UNITED STATES", bank_short: "FED", bank_title: "FEDERAL RESERVE", target: 2.0, target_lo: 2.0, target_hi: 2.0, target_label: "2%" },
    CurrencyMeta { ccy: "EUR", country: "EURO AREA", bank_short: "ECB", bank_title: "EUROPEAN CENTRAL BANK", target: 2.0, target_lo: 2.0, target_hi: 2.0, target_label: "2%" },
    CurrencyMeta { ccy: "GBP", country: "UNITED KINGDOM", bank_short: "BOE", bank_title: "BANK OF ENGLAND", target: 2.0, target_lo: 2.0, target_hi: 2.0, target_label: "2%" },
    CurrencyMeta { ccy: "JPY", country: "JAPAN", bank_short: "BOJ", bank_title: "BANK OF JAPAN", target: 2.0, target_lo: 2.0, target_hi: 2.0, target_label: "2%" },
    CurrencyMeta { ccy: "CHF", country: "SWITZERLAND", bank_short: "SNB", bank_title: "SWISS NATIONAL BANK", target: 1.0, target_lo: 0.0, target_hi: 2.0, target_label: "0–2%" },
    CurrencyMeta { ccy: "CAD", country: "CANADA", bank_short: "BOC", bank_title: "BANK OF CANADA", target: 2.0, target_lo: 1.0, target_hi: 3.0, target_label: "2%" },
    CurrencyMeta { ccy: "AUD", country: "AUSTRALIA", bank_short: "RBA", bank_title: "RBA", target: 2.5, target_lo: 2.0, target_hi: 3.0, target_label: "2–3%" },
    CurrencyMeta { ccy: "NZD", country: "NEW ZEALAND", bank_short: "RBNZ", bank_title: "RBNZ", target: 2.0, target_lo: 1.0, target_hi: 3.0, target_label: "2%" },
];
pub fn meta(ccy: &str) -> Option<&'static CurrencyMeta> {
    CURRENCIES.iter().find(|m| m.ccy == ccy)
}
pub fn bank_short_name(id: &str) -> String {
    match id {
        "FED" => "Fed".into(),
        "BOE" => "BoE".into(),
        "BOJ" => "BoJ".into(),
        "BOC" => "BoC".into(),
        "ECB" | "SNB" => tw(id),
        _ => id.into(),
    }
}
fn activity_label(name: &str) -> String {
    if name == "BCI" { tw("BCI") } else { name.into() }
}

#[derive(Clone, Debug, Serialize)]
pub struct Point {
    pub date: NaiveDate,
    #[serde(serialize_with = "ser_nan")]
    pub value: f64,
}
#[derive(Clone, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    #[serde(serialize_with = "ser_nan")]
    pub value: f64,
    #[serde(serialize_with = "ser_nan")]
    pub previous: f64,
    pub period: Option<NaiveDate>,
    pub released: Option<NaiveDate>,
    pub source: String,
    pub history: Vec<Point>,
    pub annual: bool,
    pub note: String,
}
impl Release {
    fn none() -> Release {
        Release { value: f64::NAN, previous: f64::NAN, ..Default::default() }
    }
    pub fn ok(&self) -> bool {
        self.value.is_finite()
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Inputs {
    pub ccy: String,
    #[serde(serialize_with = "ser_nan")]
    pub policy_rate: f64,
    #[serde(serialize_with = "ser_nan")]
    pub prior_rate: f64,
    pub last_decision: Option<NaiveDate>,
    pub next_meeting: Option<NaiveDate>,
    pub policy_history: Vec<Point>,
    pub policy_source: String,
    pub rate_source: String,
    pub rate_text: String,
    pub policy_note: String,
    pub cpi: Release,
    pub core_cpi: Release,
    pub cpi_history: Vec<Point>,
    pub cpi_source: String,
    pub gdp: Release,
    pub unemployment: Release,
    pub activity: Release,
    pub activity_name: String,
    pub activity_neutral: f64,
    pub confidence: Release,
    pub retail: Release,
}
impl Inputs {
    fn new(ccy: &str) -> Inputs {
        Inputs {
            ccy: ccy.into(), policy_rate: f64::NAN, prior_rate: f64::NAN, last_decision: None, next_meeting: None, policy_history: vec![],
            policy_source: "BIS monthly".into(), rate_source: String::new(), rate_text: String::new(), policy_note: String::new(), cpi: Release::none(),
            core_cpi: Release::none(), cpi_history: vec![], cpi_source: "BIS monthly".into(), gdp: Release::none(), unemployment: Release::none(),
            activity: Release::none(), activity_name: "PMI".into(), activity_neutral: 50.0, confidence: Release::none(), retail: Release::none(),
        }
    }
}

// ------------------------------------------------------------------------------------------------ signals
pub const COLUMNS: [&str; 6] = ["RATES", "INFLATION", "GROWTH", "LABOUR", "ACTIVITY", "SENTIMENT"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Shade {
    Missing,
    StrongPos,
    WeakPos,
    Neutral,
    WeakNeg,
    StrongNeg,
}
pub fn shade_of(v: f64) -> Shade {
    if !v.is_finite() {
        Shade::Missing
    } else if v >= 0.5 {
        Shade::StrongPos
    } else if v >= 0.15 {
        Shade::WeakPos
    } else if v > -0.15 {
        Shade::Neutral
    } else if v > -0.5 {
        Shade::WeakNeg
    } else {
        Shade::StrongNeg
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Signal {
    /// English key ("HIKE", "ABOVE TARGET"…, "—" when missing).
    pub word: String,
    /// The word in the interface language.
    pub word_shown: String,
    pub sub: String,
    #[serde(serialize_with = "ser_nan")]
    pub value: f64,
    pub shade: Shade,
    pub why: String,
}
fn missing(why: &str) -> Signal {
    Signal { word: "—".into(), word_shown: "—".into(), sub: String::new(), value: f64::NAN, shade: Shade::Missing, why: why.into() }
}
fn sig(word: &str, sub: String, value: f64, why: String) -> Signal {
    Signal { word: word.into(), word_shown: tw(word), sub, value, shade: shade_of(value), why }
}

pub fn trend_arrow(latest: f64, previous: f64, tol: f64) -> &'static str {
    if !latest.is_finite() || !previous.is_finite() {
        ""
    } else if latest > previous + tol {
        "↑"
    } else if latest < previous - tol {
        "↓"
    } else {
        ""
    }
}
fn trend(latest: f64, previous: f64) -> f64 {
    match trend_arrow(latest, previous, 0.05) {
        "↑" => 1.0,
        "↓" => -1.0,
        _ => 0.0,
    }
}
fn z_score(r: &Release) -> f64 {
    if r.history.len() < 12 || !r.ok() {
        return 0.0;
    }
    let base = r.period.unwrap_or(r.history.last().unwrap().date);
    let from = NaiveDate::from_ymd_opt(base.year() - 5, base.month(), base.day().min(28)).unwrap_or(base);
    let v: Vec<f64> = r.history.iter().filter(|p| p.date >= from && p.value.is_finite()).map(|p| p.value).collect();
    if v.len() < 12 {
        return 0.0;
    }
    let m = v.iter().sum::<f64>() / v.len() as f64;
    let s = (v.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / (v.len() - 1) as f64).sqrt();
    if s > 1e-9 { (r.value - m) / s } else { 0.0 }
}
fn typical_change(r: &Release) -> f64 {
    if r.history.len() < 12 {
        return 1.0;
    }
    let mut d: Vec<f64> = r.history.windows(2).filter(|w| w[0].value.is_finite() && w[1].value.is_finite()).map(|w| (w[1].value - w[0].value).abs()).collect();
    if d.is_empty() {
        return 1.0;
    }
    d.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let med = d[d.len() / 2];
    if med > 1e-9 { 2.0 * med } else { 1.0 }
}
/// Never "-0.0".
pub fn num(v: f64, d: usize) -> String {
    let s = format!("{v:.d$}");
    if s.starts_with('-') && s.parse::<f64>().unwrap_or(1.0) == 0.0 { s[1..].to_string() } else { s }
}
fn with_arrow(s: String, a: &str) -> String {
    if a.is_empty() { s } else { format!("{s} {a}") }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Move {
    Unknown,
    Hike,
    Hold,
    Cut,
}
pub fn last_move(i: &Inputs) -> Move {
    if !i.policy_rate.is_finite() || !i.prior_rate.is_finite() {
        Move::Unknown
    } else if i.policy_rate > i.prior_rate + 0.001 {
        Move::Hike
    } else if i.policy_rate < i.prior_rate - 0.001 {
        Move::Cut
    } else {
        Move::Hold
    }
}
fn move_word(m: Move) -> &'static str {
    match m {
        Move::Hike => "HIKE",
        Move::Cut => "CUT",
        Move::Hold => "HOLD",
        Move::Unknown => "—",
    }
}

fn rates_signal(i: &Inputs) -> Signal {
    if !i.policy_rate.is_finite() {
        return missing(&if i.policy_note.is_empty() { tw("No policy rate") } else { i.policy_note.clone() });
    }
    let m = last_move(i);
    let mv = match m { Move::Hike => 1.0, Move::Cut => -1.0, _ => 0.0 };
    let real = if i.cpi.ok() { i.policy_rate - i.cpi.value } else { 0.0 };
    let value = 0.7 * mv + 0.3 * (real / 2.0).tanh();
    let word = if m == Move::Unknown { "RATE" } else { move_word(m) };
    let mut sub = format!("{}%", num(i.policy_rate, 2));
    if matches!(m, Move::Hike | Move::Cut) {
        let bp = ((i.policy_rate - i.prior_rate) * 100.0).round() as i64;
        sub += &format!(" ({}{}bp)", if bp > 0 { "+" } else { "" }, bp);
    }
    let why = trf("seasonal", "Last decision %1; real rate %2 pt (policy − CPI)", &[&tw(word).to_lowercase(), &if i.cpi.ok() { num(real, 2) } else { tw("n/a") }]);
    sig(word, sub, value, why)
}
fn inflation_signal(i: &Inputs, cm: &CurrencyMeta) -> Signal {
    if !i.cpi.ok() {
        return missing(&if i.cpi.note.is_empty() { tw("No CPI release") } else { i.cpi.note.clone() });
    }
    let v = i.cpi.value;
    let value = 0.7 * ((v - cm.target) / 1.0).tanh() + 0.3 * trend(v, i.cpi.previous);
    let word = if v > cm.target_hi + 0.5 { "ABOVE TARGET" } else if v < cm.target_lo - 0.5 { "BELOW TARGET" } else { "NEAR TARGET" };
    let sub = with_arrow(trf("seasonal", "%1% y/y", &[&num(v, 1)]), trend_arrow(v, i.cpi.previous, 0.05));
    sig(word, sub, value, trf("seasonal", "Headline CPI %1% vs the %2 target", &[&num(v, 1), cm.target_label]))
}
fn growth_signal(i: &Inputs) -> Signal {
    if !i.gdp.ok() {
        return missing(&if i.gdp.note.is_empty() { tw("No GDP release") } else { i.gdp.note.clone() });
    }
    let v = i.gdp.value;
    let value = 0.7 * (v / 0.4).tanh() + 0.3 * trend(v, i.gdp.previous);
    let word = if v > 0.1 { "EXPANDING" } else if v < -0.1 { "CONTRACTING" } else { "FLAT" };
    sig(word, with_arrow(trf("seasonal", "%1% q/q", &[&num(v, 1)]), trend_arrow(v, i.gdp.previous, 0.05)), value, trf("seasonal", "Real GDP %1% q/q", &[&num(v, 1)]))
}
fn labour_signal(i: &Inputs) -> Signal {
    if !i.unemployment.ok() {
        return missing(&if i.unemployment.note.is_empty() { tw("No unemployment release") } else { i.unemployment.note.clone() });
    }
    let v = i.unemployment.value;
    let d = if i.unemployment.previous.is_finite() { v - i.unemployment.previous } else { 0.0 };
    let value = -0.7 * (d / 0.15).tanh() - 0.3 * z_score(&i.unemployment).tanh();
    let word = if d <= -0.1 + 1e-9 { "IMPROVING" } else if d >= 0.1 - 1e-9 { "SOFTENING" } else { "STABLE" };
    let sub = trf("seasonal", "%1% unemployment", &[&num(v, 1)]) + &if i.unemployment.annual { tw(" (yr)") } else { String::new() };
    sig(word, sub, value, trf("seasonal", "Unemployment %1% (%2 pt vs previous)", &[&num(v, 1), &format!("{}{}", if d >= 0.0 { "+" } else { "" }, num(d, 1))]))
}
fn activity_signal(i: &Inputs) -> Signal {
    if !i.activity.ok() {
        return missing(&if i.activity.note.is_empty() { tw("No PMI / business confidence release") } else { i.activity.note.clone() });
    }
    let (v, n) = (i.activity.value, i.activity_neutral);
    let scale = if n >= 90.0 { 1.0 } else { 3.0 };
    let value = 0.7 * ((v - n) / scale).tanh() + 0.3 * trend(v, i.activity.previous);
    let word = if v >= n { "EXPANSION" } else { "CONTRACTION" };
    sig(word, format!("{} {}", activity_label(&i.activity_name), num(v, 1)), value, trf("seasonal", "%1 %2 vs %3 neutral", &[&activity_label(&i.activity_name), &num(v, 1), &num(n, 0)]))
}
fn sentiment_signal(i: &Inputs) -> Signal {
    if !i.confidence.ok() {
        return missing(&if i.confidence.note.is_empty() { tw("No consumer confidence release") } else { i.confidence.note.clone() });
    }
    let v = i.confidence.value;
    let d = if i.confidence.previous.is_finite() { v - i.confidence.previous } else { 0.0 };
    let hist = i.confidence.history.len() >= 12;
    let t = (d / typical_change(&i.confidence)).tanh();
    let value = if hist { 0.6 * t + 0.4 * z_score(&i.confidence).tanh() } else { t };
    let word = if d > 1e-9 { "IMPROVING" } else if d < -1e-9 { "WEAKENING" } else { "STEADY" };
    sig(word, trf("seasonal", "confidence %1", &[&num(v, 1)]), value, trf("seasonal", "Consumer confidence %1 (%2 vs previous)", &[&num(v, 1), &format!("{}{}", if d >= 0.0 { "+" } else { "" }, num(d, 1))]))
}
fn bias_of(score: f64) -> &'static str {
    if !score.is_finite() {
        "—"
    } else if score >= 8.0 {
        "BULLISH"
    } else if score <= -8.0 {
        "BEARISH"
    } else {
        "NEUTRAL"
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Score {
    pub ccy: String,
    pub sig: Vec<Signal>,
    pub available: usize,
    #[serde(serialize_with = "ser_nan")]
    pub level: f64,
    #[serde(serialize_with = "ser_nan")]
    pub score: f64,
    pub bias: String,
    pub bias_shown: String,
    pub rank: usize,
}
pub fn score_one(i: &Inputs) -> Score {
    static FALLBACK: CurrencyMeta = CurrencyMeta { ccy: "", country: "", bank_short: "", bank_title: "", target: 2.0, target_lo: 2.0, target_hi: 2.0, target_label: "" };
    let m = meta(&i.ccy).unwrap_or(&FALLBACK);
    let sig = vec![rates_signal(i), inflation_signal(i, m), growth_signal(i), labour_signal(i), activity_signal(i), sentiment_signal(i)];
    let vals: Vec<f64> = sig.iter().map(|s| s.value).filter(|v| v.is_finite()).collect();
    let available = vals.len();
    let (level, score) = if available >= 3 {
        let l = 100.0 * vals.iter().sum::<f64>() / available as f64;
        (l, l.round() + 0.0)
    } else {
        (f64::NAN, f64::NAN)
    };
    let bias = bias_of(score);
    Score { ccy: i.ccy.clone(), sig, available, level, score, bias: bias.into(), bias_shown: tw(bias), rank: 0 }
}
/// Scores every input relative to the others and ranks them (best first; currencies without a score last).
pub fn score_all(inputs: &[Inputs]) -> Vec<Score> {
    let mut out: Vec<Score> = inputs.iter().map(score_one).collect();
    let lv: Vec<f64> = out.iter().map(|s| s.level).filter(|l| l.is_finite()).collect();
    let mean = if lv.is_empty() { 0.0 } else { lv.iter().sum::<f64>() / lv.len() as f64 };
    for s in out.iter_mut() {
        if !s.level.is_finite() {
            continue;
        }
        s.score = (s.level - mean).round() + 0.0;
        s.bias = bias_of(s.score).into();
        s.bias_shown = tw(&s.bias);
    }
    out.sort_by(|a, b| match (a.score.is_finite(), b.score.is_finite()) {
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        (true, true) => b.score.partial_cmp(&a.score).unwrap(),
        _ => std::cmp::Ordering::Equal,
    });
    for (i, s) in out.iter_mut().enumerate() {
        s.rank = i + 1;
    }
    out
}

// ------------------------------------------------------------------------------------------------ comparator
pub fn real_rate(i: &Inputs, core: bool) -> f64 {
    let p = if core { &i.core_cpi } else { &i.cpi };
    if i.policy_rate.is_finite() && p.ok() { i.policy_rate - p.value } else { f64::NAN }
}
fn period_text(r: &Release) -> String {
    let Some(p) = r.period else { return String::new() };
    if r.annual {
        return p.year().to_string();
    }
    let n = r.history.len();
    if n >= 2 && (r.history[n - 1].date - r.history[n - 2].date).num_days() > 80 {
        return trf("seasonal", "Q%1 %2", &[&((p.month() - 1) / 3 + 1).to_string(), &p.year().to_string()]);
    }
    fmt_date(p, "MMM yyyy")
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompareRow {
    pub label: String,
    #[serde(serialize_with = "ser_nan")]
    pub a: f64,
    #[serde(serialize_with = "ser_nan")]
    pub b: f64,
    pub better: i32,
    pub unit: String,
    pub decimals: i32,
    pub note: String,
}
#[derive(Clone, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Comparison {
    /// 7 counted rows then the 2 real-rate rows (shown, never counted).
    pub rows: Vec<CompareRow>,
    pub carry: String,
    pub leads_a: i32,
    pub leads_b: i32,
    pub counted: i32,
    pub verdict: String,
    pub winner: i32,
}
pub fn compare(a: &Inputs, b: &Inputs) -> Comparison {
    let mut c = Comparison::default();
    let row = |c: &mut Comparison, label: String, x: f64, y: f64, higher: bool, unit: &str, dec: i32| {
        let mut r = CompareRow { label, a: x, b: y, better: 0, unit: unit.into(), decimals: dec, note: String::new() };
        if x.is_finite() && y.is_finite() {
            c.counted += 1;
            if (x - y).abs() > 1e-9 {
                r.better = if (x > y) == higher { 1 } else { -1 };
                if r.better > 0 { c.leads_a += 1 } else { c.leads_b += 1 }
            }
        }
        c.rows.push(r);
    };
    row(&mut c, tw("Policy rate"), a.policy_rate, b.policy_rate, true, "%", 2);
    row(&mut c, tw("Headline CPI y/y"), a.cpi.value, b.cpi.value, true, "%", 1);
    row(&mut c, tw("Core CPI y/y"), a.core_cpi.value, b.core_cpi.value, true, "%", 1);
    row(&mut c, tw("GDP q/q"), a.gdp.value, b.gdp.value, true, "%", 1);
    row(&mut c, tw("Unemployment"), a.unemployment.value, b.unemployment.value, false, "%", 1);
    let same_activity = a.activity_name == b.activity_name && a.activity_neutral == b.activity_neutral;
    let act_label = if a.activity_name == "PMI" { tw("PMI manufacturing") } else if a.activity_name == "BCI" { tw("Business conf. (OECD)") } else { a.activity_name.clone() };
    row(&mut c, act_label, a.activity.value, if same_activity { b.activity.value } else { f64::NAN }, true, "", 1);
    row(&mut c, tw("Retail sales y/y"), a.retail.value, b.retail.value, true, "%", 2);
    let ra = [None, Some(&a.cpi), Some(&a.core_cpi), Some(&a.gdp), Some(&a.unemployment), Some(&a.activity), Some(&a.retail)];
    let rb = [None, Some(&b.cpi), Some(&b.core_cpi), Some(&b.gdp), Some(&b.unemployment), Some(&b.activity), Some(&b.retail)];
    for i in 0..c.rows.len().min(7) {
        let mut n = vec![];
        if i == 0 {
            if !a.policy_note.is_empty() {
                n.push(format!("{}: {}", a.ccy, a.policy_note));
            }
            if !b.policy_note.is_empty() {
                n.push(format!("{}: {}", b.ccy, b.policy_note));
            }
        } else {
            let (x, y) = (ra[i].unwrap(), rb[i].unwrap());
            if !x.ok() && !x.note.is_empty() {
                n.push(format!("{}: {}", a.ccy, x.note));
            }
            if !y.ok() && !y.note.is_empty() && (y.note != x.note || x.ok()) {
                n.push(format!("{}: {}", b.ccy, y.note));
            }
        }
        if i == 5 && !same_activity {
            n.push(tw("Different activity indices, not compared"));
        }
        c.rows[i].note = n.join("\n");
    }
    for core in [false, true] {
        let mut r = CompareRow { label: if core { tw("Real rate (core CPI)") } else { tw("Real rate (CPI)") }, a: real_rate(a, core), b: real_rate(b, core), better: 0, unit: "%".into(), decimals: 2, note: String::new() };
        if r.a.is_finite() && r.b.is_finite() && (r.a - r.b).abs() > 1e-9 {
            r.better = if r.a > r.b { 1 } else { -1 };
        }
        let mut n = vec![];
        for inp in [a, b] {
            let p = if core { &inp.core_cpi } else { &inp.cpi };
            if real_rate(inp, core).is_finite() {
                n.push(trf("seasonal", "%1: policy rate %2% − CPI %3% (%4) = %5%", &[&inp.ccy, &num(inp.policy_rate, 2), &num(p.value, 1), &period_text(p), &num(real_rate(inp, core), 2)]));
            } else {
                let why = if !inp.policy_rate.is_finite() && !inp.policy_note.is_empty() { inp.policy_note.clone() } else if !p.ok() && !p.note.is_empty() { p.note.clone() } else { "—".into() };
                n.push(format!("{}: {why}", inp.ccy));
            }
        }
        r.note = n.join("\n");
        let (ra_, rb_) = (r.a, r.b);
        c.rows.push(r);
        if core || !ra_.is_finite() || !rb_.is_finite() {
            continue;
        }
        let gap = ra_ - rb_;
        c.carry = if gap.abs() < 0.005 {
            trf("seasonal", "Carry: %1 and %2 yield the same after inflation", &[&a.ccy, &b.ccy])
        } else {
            trf("seasonal", "Carry: %1 yields %2 pt more than %3 after inflation", &[if gap > 0.0 { &a.ccy } else { &b.ccy }, &num(gap.abs(), 2), if gap > 0.0 { &b.ccy } else { &a.ccy }])
        };
    }
    c.winner = (c.leads_a - c.leads_b).signum();
    c.verdict = if c.counted == 0 {
        tw("Not enough releases to compare")
    } else if c.winner > 0 {
        trf("seasonal", "Fundamentals favour %1", &[&a.ccy])
    } else if c.winner < 0 {
        trf("seasonal", "Fundamentals favour %1", &[&b.ccy])
    } else {
        tw("Fundamentals balanced")
    };
    c
}

// ------------------------------------------------------------------------------------------------ automated read
#[derive(Clone, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Reading {
    pub headline: String,
    pub paragraph: String,
    pub bullets: Vec<String>,
    pub as_of: Option<NaiveDate>,
}
pub fn automated_read(i: &Inputs, s: &Score) -> Reading {
    let mut r = Reading::default();
    let bank_name = meta(&i.ccy).map(|m| bank_short_name(m.bank_short)).unwrap_or(i.ccy.clone());
    for x in [&i.cpi, &i.core_cpi, &i.gdp, &i.unemployment, &i.activity, &i.confidence, &i.retail] {
        if x.ok() {
            let d = x.released.or(x.period);
            if d > r.as_of {
                r.as_of = d;
            }
        }
    }
    if i.last_decision > r.as_of {
        r.as_of = i.last_decision;
    }
    let mv = last_move(i);
    let pr = num(i.policy_rate, 2);
    let policy = match mv {
        Move::Hike => trf("seasonal", "%1 hikes to %2%", &[&bank_name, &pr]),
        Move::Cut => trf("seasonal", "%1 cuts to %2%", &[&bank_name, &pr]),
        Move::Hold => trf("seasonal", "%1 holds at %2%", &[&bank_name, &pr]),
        Move::Unknown if i.policy_rate.is_finite() => trf("seasonal", "%1 policy rate %2%", &[&bank_name, &pr]),
        _ => String::new(),
    };
    let mut infl = String::new();
    let si = &s.sig[1];
    if si.value.is_finite() {
        infl = tw(match si.word.as_str() { "ABOVE TARGET" => "inflation above target", "BELOW TARGET" => "inflation below target", _ => "inflation near target" });
        match trend_arrow(i.cpi.value, i.cpi.previous, 0.05) {
            "↑" => infl += &tw(" and rising"),
            "↓" => infl += &tw(" and easing"),
            _ => {}
        }
    }
    let (mut weakest, mut strongest): (Option<usize>, Option<usize>) = (None, None);
    for c in 2..6 {
        if !s.sig[c].value.is_finite() {
            continue;
        }
        if weakest.map(|w| s.sig[c].value < s.sig[w].value).unwrap_or(true) {
            weakest = Some(c);
        }
        if strongest.map(|w| s.sig[c].value > s.sig[w].value).unwrap_or(true) {
            strongest = Some(c);
        }
    }
    let phrase = |c: usize, w: &str| -> String {
        tw(match c {
            2 => match w { "EXPANDING" => "growth expanding", "FLAT" => "growth flat", _ => "growth contracting" },
            3 => match w { "IMPROVING" => "labour market improving", "SOFTENING" => "labour market softening", _ => "labour market stable" },
            4 => if w == "EXPANSION" { "activity in expansion" } else { "activity in contraction" },
            _ => match w { "IMPROVING" => "confidence improving", "WEAKENING" => "confidence weakening", _ => "confidence steady" },
        })
    };
    let act = match (weakest, strongest) {
        (Some(w), _) if s.sig[w].value <= -0.15 => phrase(w, &s.sig[w].word),
        (_, Some(st)) if s.sig[st].value >= 0.15 => phrase(st, &s.sig[st].word),
        _ => String::new(),
    };
    let hp: Vec<String> = [policy, infl, act].into_iter().filter(|x| !x.is_empty()).collect();
    r.headline = hp.join(", ");
    if let Some(f) = r.headline.chars().next() {
        r.headline = f.to_uppercase().collect::<String>() + &r.headline[f.len_utf8()..];
    }
    let mut p = vec![];
    if i.policy_rate.is_finite() {
        let mut t = trf("seasonal", "The %1 policy rate stands at %2%", &[&bank_name, &pr]);
        let bp = if i.prior_rate.is_finite() { ((i.policy_rate - i.prior_rate) * 100.0).round().abs() as i64 } else { 0 };
        match mv {
            Move::Hike => t += &trf("seasonal", " after a hike of %1 bp", &[&bp.to_string()]),
            Move::Cut => t += &trf("seasonal", " after a cut of %1 bp", &[&bp.to_string()]),
            Move::Hold => t += &tw(" after a hold"),
            _ => {}
        }
        if let Some(d) = i.last_decision {
            t += &trf("seasonal", " on %1", &[&d.format("%Y-%m-%d").to_string()]);
        }
        if let Some(d) = i.next_meeting {
            t += &trf("seasonal", "; next decision %1", &[&d.format("%Y-%m-%d").to_string()]);
        }
        p.push(t + ".");
    }
    if i.cpi.ok() {
        let mut t = trf("seasonal", "Headline inflation is %1% y/y", &[&num(i.cpi.value, 1)]);
        if i.cpi.previous.is_finite() {
            t += &trf("seasonal", " (%1% before)", &[&num(i.cpi.previous, 1)]);
        }
        if i.core_cpi.ok() {
            t += &trf("seasonal", ", core %1%", &[&num(i.core_cpi.value, 1)]);
        }
        if let Some(d) = i.cpi.period {
            t += &trf("seasonal", " in %1", &[&fmt_date(d, "MMM yyyy")]);
        }
        p.push(t + ".");
    }
    let mut a2 = vec![];
    if i.gdp.ok() {
        a2.push(trf("seasonal", "GDP %1% q/q", &[&num(i.gdp.value, 1)]));
    }
    if i.unemployment.ok() {
        a2.push(trf("seasonal", "unemployment %1%", &[&num(i.unemployment.value, 1)]));
    }
    if i.activity.ok() {
        a2.push(format!("{} {}", activity_label(&i.activity_name), num(i.activity.value, 1)));
    }
    if i.confidence.ok() {
        a2.push(trf("seasonal", "consumer confidence %1", &[&num(i.confidence.value, 1)]));
    }
    if i.retail.ok() {
        a2.push(trf("seasonal", "retail sales %1% y/y", &[&num(i.retail.value, 1)]));
    }
    if !a2.is_empty() {
        p.push(trf("seasonal", "Latest releases: %1.", &[&a2.join(", ")]));
    }
    if s.score.is_finite() {
        p.push(trf("seasonal", "Score %1%2 (%3), mean of %4 oriented signals.", &[if s.score > 0.0 { "+" } else { "" }, &(s.score as i64).to_string(), &tw(&s.bias).to_lowercase(), &s.available.to_string()]));
    }
    r.paragraph = p.join(" ");
    let mut order: Vec<usize> = (0..6).filter(|c| s.sig[*c].value.is_finite()).collect();
    order.sort_by(|a, b| s.sig[*b].value.abs().partial_cmp(&s.sig[*a].value.abs()).unwrap());
    const TITLES: [&str; 6] = ["Rates", "Inflation", "Growth", "Labour", "Activity", "Sentiment"];
    for c in order.into_iter().take(3) {
        let g = &s.sig[c];
        let pat = if g.value >= 0.15 { "%1 supports %2: %3." } else if g.value <= -0.15 { "%1 weighs on %2: %3." } else { "%1 is neutral for %2: %3." };
        let why = g.why.trim_end_matches('.').to_string();
        r.bullets.push(trf("seasonal", pat, &[&tw(TITLES[c]), &i.ccy, &why]));
    }
    r
}

// ------------------------------------------------------------------------------------------------ inputs
fn to_series(s: &store::Series) -> Vec<Point> {
    s.pts.iter().filter(|p| p.value.is_finite()).map(|p| Point { date: p.date, value: p.value }).collect()
}
fn to_release(s: &store::Series, missing_key: &str) -> Release {
    let mut r = Release::none();
    if !s.ok() {
        r.note = tw(missing_key);
        return r;
    }
    r.history = to_series(s);
    let Some(last) = r.history.last().cloned() else {
        r.note = tw(missing_key);
        return r;
    };
    r.value = last.value;
    r.period = Some(last.date);
    if r.history.len() >= 2 {
        r.previous = r.history[r.history.len() - 2].value;
    }
    r.source = s.source.clone();
    r
}
/// "Raised the target range by 25bp to …" → +25; "Cut … by 25bp" → -25; "Held …" → 0; unknown → None.
pub fn decision_bp(text: &str) -> Option<i64> {
    static MV: OnceLock<Regex> = OnceLock::new();
    if let Some(m) = MV.get_or_init(|| Regex::new(r"(?i)^(Raised|Cut|Lowered|Reduced|Increased)\b.*?by\s+(\d+)\s*bp").unwrap()).captures(text) {
        let bp: i64 = m[2].parse().unwrap_or(0);
        let w = m[1].to_lowercase();
        return Some(if w == "raised" || w == "increased" { bp } else { -bp });
    }
    let t = text.to_lowercase();
    if t.starts_with("held") || t.contains("unchanged") || t.starts_with("maintained") {
        return Some(0);
    }
    None
}

/// The inputs of the eight currencies from the economy services (or `DW_FUND_INPUT`'s test file).
pub fn inputs() -> (Vec<Inputs>, bool, String) {
    if let Ok(f) = std::env::var("DW_FUND_INPUT") {
        if let Ok(b) = std::fs::read(&f) {
            let list = load_json(&b);
            if !list.is_empty() {
                return (list, true, String::new());
            }
        }
    }
    store::ensure_loaded(false);
    let mut out = vec![];
    let mut scored = 0;
    store::with(false, |ms| {
        for m in CURRENCIES {
            let mut inp = Inputs::new(m.ccy);
            let iso2 = economy_for_currency(m.ccy).map(|e| e.iso2).unwrap_or("");
            let b = banks::bank(m.ccy);
            let ph = ms.series(iso2, Ind::PolicyRate);
            inp.policy_history = to_series(&ph);
            if ph.ok() {
                inp.policy_source = if ph.freq == 'M' { trf("seasonal", "%1 monthly", &[&ph.source]) } else { ph.source.clone() };
            }
            match b.as_ref().filter(|b| b.rate.is_finite()) {
                Some(b) => {
                    inp.policy_rate = b.rate;
                    inp.rate_source = b.rate_source.clone();
                    inp.rate_text = b.rate_text.clone();
                    if let Some(a) = b.rate_as_of {
                        let m0 = NaiveDate::from_ymd_opt(a.year(), a.month(), 1).unwrap();
                        if inp.policy_history.last().map(|l| l.date < m0).unwrap_or(true) {
                            inp.policy_history.push(Point { date: a, value: b.rate });
                        }
                    }
                }
                None => {
                    let pr = ms.policy_rate(iso2);
                    if pr.valid() {
                        inp.policy_rate = pr.rate;
                        inp.rate_source = pr.source_name;
                    }
                }
            }
            if let Some(b) = &b {
                if let Some(d) = b.decisions.first() {
                    inp.last_decision = d.date;
                    if let (Some(bp), true) = (decision_bp(if d.text_en.is_empty() { &d.text } else { &d.text_en }), inp.policy_rate.is_finite()) {
                        inp.prior_rate = inp.policy_rate - bp as f64 / 100.0;
                    }
                }
                inp.next_meeting = b.next_meeting().map(|n| n.decision);
            }
            if !inp.policy_rate.is_finite() {
                inp.policy_note = tw("No policy rate from the central-bank feed or BIS yet");
            } else if !inp.prior_rate.is_finite() {
                inp.policy_note = tw("Last decision not published in the central-bank feed yet");
            }
            let cpi = ms.series(iso2, Ind::Inflation);
            inp.cpi = to_release(&cpi, "Headline CPI: no BIS series yet");
            inp.cpi_history = inp.cpi.history.clone();
            if cpi.ok() {
                inp.cpi_source = if cpi.freq == 'M' { trf("seasonal", "%1 monthly", &[&cpi.source]) } else { cpi.source.clone() };
            }
            inp.core_cpi = to_release(&ms.series(iso2, Ind::CoreInflation), "Core CPI (excl. food and energy): no series published for this economy yet");
            inp.retail = to_release(&ms.series(iso2, Ind::RetailSalesYoy), "Retail sales volume y/y: no series published for this economy yet");
            inp.gdp = to_release(&ms.series(iso2, Ind::GdpQoq), "GDP q/q: no OECD series yet");
            inp.unemployment = to_release(&ms.series(iso2, Ind::Unemployment), "Unemployment: no OECD monthly series");
            if !inp.unemployment.ok() {
                inp.unemployment = to_release(&ms.series(iso2, Ind::UnemploymentAnnual), "Unemployment: no OECD monthly or World Bank annual series");
                if inp.unemployment.ok() {
                    inp.unemployment.source += &format!(" {}", tw("annual"));
                    inp.unemployment.annual = true;
                }
            }
            inp.activity = to_release(&ms.series(iso2, Ind::BusinessConf), "Business confidence: no OECD series");
            inp.activity_name = "BCI".into();
            inp.activity_neutral = 100.0;
            inp.confidence = to_release(&ms.series(iso2, Ind::ConsumerConf), "Consumer confidence: no OECD series");
            if score_one(&inp).available >= 3 {
                scored += 1;
            }
            out.push(inp);
        }
    });
    let st = store::status(false);
    let status = if st.loading {
        trf("seasonal", "Loading macro data (%1 data sets so far)…", &[&st.datasets_loaded.to_string()])
    } else if !st.last_error.is_empty() {
        trf("seasonal", "Macro data unavailable: %1", &[&st.last_error])
    } else {
        tw("Waiting for macro data…")
    };
    (out, scored > 0, status)
}

/// JSON test fixture → Inputs (the Qt app's loadJson format).
pub fn load_json(b: &[u8]) -> Vec<Inputs> {
    let doc: J = serde_json::from_slice(b).unwrap_or(J::Null);
    let date = |v: &J| -> Option<NaiveDate> {
        let s = v.as_str()?;
        if s.len() == 7 { dw_news::util::parse_date(&format!("{s}-01")) } else { dw_news::util::parse_date(s) }
    };
    let dbl = |v: &J| v.as_f64().unwrap_or(f64::NAN);
    let series = |v: &J| -> Vec<Point> {
        v.as_array().into_iter().flatten().filter_map(|e| { let a = e.as_array()?; Some(Point { date: date(a.first()?)?, value: a.get(1).and_then(|x| x.as_f64()).unwrap_or(f64::NAN) }) }).collect()
    };
    let release = |v: &J| Release {
        value: dbl(&v["value"]), previous: dbl(&v["previous"]), period: date(&v["period"]), released: date(&v["released"]), source: v["source"].as_str().unwrap_or("").into(),
        history: series(&v["history"]), annual: false, note: String::new(),
    };
    let mut out = vec![];
    for o in doc["currencies"].as_array().into_iter().flatten() {
        let mut i = Inputs::new(o["ccy"].as_str().unwrap_or(""));
        if i.ccy.is_empty() {
            continue;
        }
        i.policy_rate = dbl(&o["policyRate"]);
        i.prior_rate = dbl(&o["priorRate"]);
        i.last_decision = date(&o["lastDecision"]);
        i.next_meeting = date(&o["nextMeeting"]);
        i.policy_history = series(&o["policyHistory"]);
        i.cpi = release(&o["cpi"]);
        i.core_cpi = release(&o["coreCpi"]);
        i.cpi_history = series(&o["cpiHistory"]);
        i.gdp = release(&o["gdp"]);
        i.unemployment = release(&o["unemployment"]);
        i.activity = release(&o["activity"]);
        if let Some(n) = o["activityName"].as_str() {
            i.activity_name = n.into();
        }
        if let Some(n) = o["activityNeutral"].as_f64() {
            i.activity_neutral = n;
        }
        i.confidence = release(&o["confidence"]);
        i.retail = release(&o["retail"]);
        out.push(i);
    }
    out
}

pub fn days_until(d: Option<NaiveDate>) -> Option<i64> {
    d.map(|d| (d - Local::now().date_naive()).num_days())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scoring() {
        let json = br#"{"currencies":[
          {"ccy":"AUD","policyRate":4.6,"priorRate":4.35,"cpi":{"value":4.0,"previous":3.8},"gdp":{"value":0.5,"previous":0.3},
           "unemployment":{"value":4.1,"previous":4.2},"activity":{"value":52,"previous":51},"confidence":{"value":90,"previous":88}},
          {"ccy":"CHF","policyRate":0.0,"priorRate":0.25,"cpi":{"value":0.2,"previous":0.4},"gdp":{"value":-0.2,"previous":0.1},
           "unemployment":{"value":2.9,"previous":2.8},"activity":{"value":47,"previous":48},"confidence":{"value":-40,"previous":-38}}]}"#;
        let inp = load_json(json);
        let s = score_all(&inp);
        assert_eq!(s[0].ccy, "AUD");
        assert_eq!(s[0].bias, "BULLISH");
        assert_eq!(s[1].bias, "BEARISH");
        assert_eq!(s[0].score, -s[1].score);
        assert_eq!(s[0].sig[0].word, "HIKE");
        assert_eq!(s[0].sig[0].sub, "4.60% (+25bp)");
        let c = compare(&inp[0], &inp[1]);
        assert_eq!(c.winner, 1);
        assert!(c.carry.contains("AUD yields"));
        assert_eq!(decision_bp("Cut the policy rate by 25bp to 4.35%"), Some(-25));
        assert_eq!(decision_bp("Held Bank Rate at 4.00%"), Some(0));
        let r = automated_read(&inp[0], &s[0]);
        assert!(r.headline.starts_with("RBA hikes to 4.60%"), "{}", r.headline);
    }
}
