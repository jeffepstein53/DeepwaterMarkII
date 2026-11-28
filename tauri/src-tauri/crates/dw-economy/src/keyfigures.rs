//! The key figures of the eight currencies (policy rate, inflation, core inflation, unemployment, GDP, what the market
//! prices for the next meeting and its date), each against the other publishers Deepwater already reads (the Qt app's
//! macro/KeyFigures and macro/CrossCheck). Nothing is requested for it; both values are shown when two sources differ.
use crate::banks;
use crate::national;
use crate::registry::economy_for_currency;
use crate::store::{self, format_period, Ind, Series};
use crate::util::fmt_date;
use chrono::{DateTime, Duration, NaiveDate, Utc};
use dw_core::i18n::{tr, trf};
use regex::Regex;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

fn tx(s: &str) -> String {
    tr("checks", s)
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reading {
    pub source: String,
    #[serde(serialize_with = "crate::util::ser_f64")]
    pub value: f64,
    #[serde(serialize_with = "crate::util::ser_f64")]
    pub ours: f64,
    pub period: Option<NaiveDate>,
    pub judged: bool,
    pub note: String,
    #[serde(serialize_with = "crate::util::ser_f64")]
    pub tol: f64,
    #[serde(serialize_with = "crate::util::ser_f64")]
    pub gap: f64,
}
fn rd(source: &str, value: f64, ours: f64, period: Option<NaiveDate>) -> Reading {
    Reading { source: source.into(), value, ours, period, judged: true, note: String::new(), tol: f64::NAN, gap: f64::NAN }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Verdict {
    Agree,
    Differ,
    Alone,
    Late,
    Missing,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub ccy: String,
    /// English key: "Policy rate", "CPI y/y", "Core CPI y/y", "Unemployment", "GDP q/q", "Odds", "Meeting".
    pub figure: String,
    #[serde(serialize_with = "crate::util::ser_f64")]
    pub value: f64,
    pub source: String,
    pub period: Option<NaiveDate>,
    pub freq: char,
    pub unit: String,
    pub decimals: i32,
    pub tolerance: f64,
    pub others: Vec<Reading>,
    pub due: Option<NaiveDate>,
    pub each: bool,
    pub verdict: Verdict,
    pub on: Option<NaiveDate>,
    pub earlier: bool,
    pub against: String,
}
fn item(ccy: &str, figure: &str) -> Item {
    Item { ccy: ccy.into(), figure: figure.into(), value: f64::NAN, source: String::new(), period: None, freq: 'M', unit: String::new(), decimals: 1, tolerance: 0.11,
        others: vec![], due: None, each: false, verdict: Verdict::Missing, on: None, earlier: false, against: String::new() }
}

/// "4.9%", "-0.3 bp", "17 Dec 2026".
pub fn figure_text(it: &Item, v: f64) -> String {
    if !v.is_finite() {
        return "—".into();
    }
    if it.figure == "Meeting" {
        return NaiveDate::from_num_days_from_ce_opt(v as i32).map(|d| fmt_date(d, "d MMM yyyy")).unwrap_or_default();
    }
    let d = it.decimals.max(0) as usize;
    let mut s = format!("{v:.d$}");
    if s.starts_with('-') && s.parse::<f64>().unwrap_or(1.0) == 0.0 {
        s.remove(0);
    }
    if it.unit == "%" { format!("{s}%") } else if it.unit.is_empty() { s } else { format!("{s} {}", it.unit) }
}

pub fn judge(it: &mut Item) {
    it.against.clear();
    it.on = it.period;
    it.earlier = false;
    if !it.value.is_finite() {
        it.verdict = Verdict::Missing;
        return;
    }
    let usable = |r: &Reading| r.judged && r.value.is_finite() && r.ours.is_finite();
    let mut on: Option<NaiveDate> = it.others.iter().filter(|r| usable(r) && r.period == it.period).map(|_| it.period).next().flatten();
    if on.is_none() {
        on = it.others.iter().filter(|r| usable(r) && r.period < it.period).filter_map(|r| r.period).max();
    }
    let mut diff = vec![];
    let mut same = 0;
    if on.is_some() {
        for r in &it.others {
            if !usable(r) || r.period != on {
                continue;
            }
            let gap = if r.gap.is_finite() { r.gap } else { r.value - r.ours };
            let tol = if r.tol.is_finite() { r.tol } else { it.tolerance };
            if gap.abs() > tol + 1e-9 {
                diff.push(format!("{} {}", r.source, figure_text(it, r.value)));
            } else {
                same += 1;
            }
        }
    }
    it.on = on.or(it.period);
    it.earlier = on.is_some() && on != it.period;
    it.against = diff.join(", ");
    it.verdict = if it.due.is_some() && it.due > it.period {
        Verdict::Late
    } else if !diff.is_empty() && !(it.each && same > 0) {
        Verdict::Differ
    } else if same > 0 {
        Verdict::Agree
    } else {
        Verdict::Alone
    };
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Summary {
    pub figures: usize,
    pub agree: usize,
    pub differ: usize,
    pub alone: usize,
    pub late: usize,
    pub missing: usize,
}
pub fn summary(items: &[Item]) -> Summary {
    let mut s = Summary::default();
    for it in items {
        s.figures += 1;
        match it.verdict {
            Verdict::Agree => s.agree += 1,
            Verdict::Differ => s.differ += 1,
            Verdict::Alone => s.alone += 1,
            Verdict::Late => s.late += 1,
            Verdict::Missing => s.missing += 1,
        }
    }
    s
}

const CURRENCIES: [&str; 8] = ["USD", "EUR", "GBP", "JPY", "CHF", "CAD", "AUD", "NZD"];

fn value_at(s: &Series, d: NaiveDate) -> f64 {
    for p in s.pts.iter().rev() {
        if p.date == d {
            return p.value;
        }
        if p.date < d {
            break;
        }
    }
    f64::NAN
}
fn comparable(iso: &str, i: Ind, source: &str) -> bool {
    match i {
        Ind::Inflation => source == "BIS" && iso != "au" && iso != "nz",
        Ind::Unemployment => source == "OECD" && iso != "ch",
        Ind::CoreInflation => match iso {
            "us" | "ca" => source == "OECD",
            "ez" => source == "ECB",
            _ => false,
        },
        _ => false,
    }
}
fn is_second_estimate(title: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)\b(prelim|final|flash|advance|revised|second)\b").unwrap()).is_match(title)
}
fn rate_event(ccy: &str) -> Option<(&'static str, f64)> {
    Some(match ccy {
        "USD" => ("Federal Funds Rate", 0.0),
        "EUR" => ("Main Refinancing Rate", -0.15),
        "GBP" => ("Official Bank Rate", 0.0),
        "JPY" => ("BOJ Policy Rate", 0.0),
        "CHF" => ("SNB Policy Rate", 0.0),
        "CAD" => ("Overnight Rate", 0.0),
        "AUD" => ("Cash Rate", 0.0),
        "NZD" => ("Official Cash Rate", 0.0),
        _ => return None,
    })
}
fn event_day(ccy: &str, utc: &DateTime<Utc>) -> NaiveDate {
    let east = matches!(ccy, "JPY" | "AUD" | "NZD");
    (*utc + Duration::hours(if east { 9 } else { 0 })).date_naive()
}

struct CalendarReading {
    period: NaiveDate,
    value: f64,
    source: String,
    previous: bool,
    also: Vec<String>,
    other: String,
    freq: char,
    official: bool,
}

fn statistic(it: &mut Item, iso: &str, ind: Ind, cal: &[CalendarReading], now: &DateTime<Utc>) {
    let (s, others) = store::with(false, |m| (m.series(iso, ind), m.other_readings(iso, ind)));
    if !s.ok() {
        return;
    }
    it.value = s.last().value;
    it.period = Some(s.last().date);
    it.freq = s.freq;
    it.source = s.source.clone();
    let cal_suffix = trf("economy", "%1 (calendar)", &[""]).trim().to_string();
    let from_calendar = it.source.ends_with(&cal_suffix);
    let from_office = !from_calendar && it.source != "BIS" && it.source != "OECD";
    let gdp = ind == Ind::GdpQoq;
    let period = s.last().date;
    for o in &others {
        if o.source == s.source || o.freq != s.freq {
            continue;
        }
        if !gdp && !comparable(iso, ind, &o.source) {
            continue;
        }
        let d = o.last().date.min(period);
        if crate::util::add_months(d, 6) < period {
            continue;
        }
        let mut r = rd(&o.source, value_at(o, d), value_at(&s, d), Some(d));
        if gdp && from_calendar {
            r.judged = false;
            r.note = tx("earlier estimate");
        }
        if r.value.is_finite() && r.ours.is_finite() {
            it.others.push(r);
        }
    }
    let mut seen = HashSet::new();
    let tol = if gdp { 0.15 } else { 0.06 };
    for c in cal {
        if c.freq != s.freq {
            continue;
        }
        if c.period > period && !c.previous {
            it.due = Some(it.due.map(|d| d.max(c.period)).unwrap_or(c.period));
        }
        let step = if s.freq == 'Q' { 3 } else { 1 };
        if c.period > period || crate::util::add_months(c.period, step) < period {
            continue;
        }
        let ours = value_at(&s, c.period);
        if !ours.is_finite() {
            continue;
        }
        let same = (!c.source.is_empty() && it.source.starts_with(&c.source)) || (c.official && from_office);
        let name = if c.previous { tx("calendar, next release") } else { c.source.clone() };
        let key = format!("{name}{}", c.period);
        if !same && seen.insert(key) {
            let mut r = rd(&name, c.value, ours, Some(c.period));
            r.tol = tol;
            it.others.push(r);
        }
        if c.period != period || c.previous {
            continue;
        }
        for a in &c.also {
            if !it.source.starts_with(a.as_str()) && seen.insert(a.clone()) {
                let mut r = rd(a, c.value, ours, Some(c.period));
                r.tol = tol;
                it.others.push(r);
            }
        }
        if !c.other.is_empty() {
            if let Some(sp) = c.other.rfind(' ') {
                let v = dw_news::value::parse_value(&c.other[sp + 1..]);
                let src = &c.other[..sp];
                if v.num() && v.suffix == "%" && !it.source.starts_with(src) {
                    let mut r = rd(src, v.v, ours, Some(c.period));
                    r.tol = tol;
                    it.others.push(r);
                }
            }
        }
    }
    let age = (now.date_naive() - period).num_days();
    if it.due.is_none() && age > if s.freq == 'Q' { 265 } else { 140 } {
        it.due = Some(crate::util::add_months(period, if s.freq == 'Q' { 3 } else { 1 }));
    }
}

fn started_at() -> DateTime<Utc> {
    static S: OnceLock<DateTime<Utc>> = OnceLock::new();
    *S.get_or_init(Utc::now)
}

/// Every key figure of the eight currencies, judged (computed now from what the stores hold).
pub fn compute() -> Vec<Item> {
    let from = started_at();
    let now = Utc::now();
    let mut stats: HashMap<String, HashMap<Ind, Vec<CalendarReading>>> = HashMap::new();
    struct RateReading {
        at: DateTime<Utc>,
        rate: f64,
        decided: bool,
        source: String,
    }
    let mut rates: HashMap<String, Vec<RateReading>> = HashMap::new();
    let mut meeting_day: HashMap<String, NaiveDate> = HashMap::new();
    let cur = dw_news::calendar::current_week();
    for w in (-6..=1).rev() {
        for e in dw_news::calendar::events_of(cur + Duration::days(7 * w)) {
            let Some((title, add)) = rate_event(&e.currency) else { continue };
            if e.all_day && e.time > now + Duration::days(8) {
                continue;
            }
            if e.title.eq_ignore_ascii_case(title) {
                if e.time <= now && e.actual.num() && e.actual.suffix == "%" {
                    rates.entry(e.currency.clone()).or_default().push(RateReading { at: e.time, rate: e.actual.v + add, decided: true, source: dw_news::calendar::source_of(&e) });
                } else if e.time > now && e.previous.num() && e.previous.suffix == "%" {
                    rates.entry(e.currency.clone()).or_default().push(RateReading { at: now, rate: e.previous.v + add, decided: false, source: String::new() });
                }
                let d = event_day(&e.currency, &e.time);
                if e.time > now && meeting_day.get(&e.currency).map(|m| d < *m).unwrap_or(true) {
                    meeting_day.insert(e.currency.clone(), d);
                }
                continue;
            }
            if e.actual.num() && e.actual.suffix == "%" && e.time <= now {
                if let Some(f) = national::flash_of(&e.currency, &e.title, e.actual.v, &e.time, &dw_news::calendar::source_of(&e)) {
                    stats.entry(f.iso2.clone()).or_default().entry(f.ind).or_default().push(CalendarReading {
                        period: f.period, value: f.value, source: f.source, previous: false, also: e.also.clone(), other: e.other.clone(), freq: f.freq, official: e.quality == 9,
                    });
                }
            } else if e.time > now && e.previous.num() && e.previous.suffix == "%" && !is_second_estimate(&e.title) {
                if let Some(f) = national::flash_of(&e.currency, &e.title, e.previous.v, &e.time, "") {
                    stats.entry(f.iso2.clone()).or_default().entry(f.ind).or_default().push(CalendarReading {
                        period: crate::util::add_months(f.period, if f.freq == 'Q' { -3 } else { -1 }), value: f.value, source: String::new(), previous: true, also: vec![],
                        other: String::new(), freq: f.freq, official: false,
                    });
                }
            }
        }
    }
    let mut out = vec![];
    for ccy in CURRENCIES {
        let (Some(eco), Some(b)) = (economy_for_currency(ccy), banks::bank(ccy)) else { continue };
        let iso = eco.iso2;
        let today = now.date_naive();
        let last_decision = b.meetings.iter().filter(|m| m.decision <= today).map(|m| m.decision).last();
        {
            let mut it = item(ccy, "Policy rate");
            it.freq = 'D';
            it.unit = "%".into();
            it.decimals = 2;
            it.tolerance = 0.01;
            it.value = b.rate;
            it.source = b.rate_source.clone();
            it.period = b.rate_as_of;
            if b.rate.is_finite() {
                if let Some(d) = store::with(false, |m| m.bis_daily(iso)).filter(|_| !b.rate_source_en.starts_with("BIS")) {
                    let mut r = rd("BIS", d.value, b.rate, it.period);
                    r.judged = last_decision.map(|l| d.date > l + Duration::days(1)).unwrap_or(true);
                    r.note = fmt_date(d.date, "d MMM");
                    it.others.push(r);
                }
                let mut one = false;
                for c in rates.get(ccy).into_iter().flatten() {
                    if one || (b.rate_source_en.starts_with("Release calendar") && c.decided) {
                        continue;
                    }
                    let mut r = rd(&if c.decided { c.source.clone() } else { tx("calendar, next release") }, c.rate, b.rate, it.period);
                    r.judged = !c.decided || last_decision.map(|l| c.at.date_naive() >= l - Duration::days(1)).unwrap_or(true);
                    if !r.judged {
                        continue;
                    }
                    it.others.push(r);
                    one = true;
                }
            }
            out.push(it);
        }
        for (name, ind) in [("CPI y/y", Ind::Inflation), ("Core CPI y/y", Ind::CoreInflation), ("Unemployment", Ind::Unemployment), ("GDP q/q", Ind::GdpQoq)] {
            let mut it = item(ccy, name);
            it.unit = "%".into();
            it.tolerance = if ind == Ind::GdpQoq { 0.15 } else { 0.11 };
            let cal = stats.get(iso).and_then(|m| m.get(&ind)).map(|v| v.as_slice()).unwrap_or(&[]);
            statistic(&mut it, iso, ind, cal, &now);
            out.push(it);
        }
        let next = b.next_meeting();
        let others = banks::other_odds(&b.id);
        {
            let mut it = item(ccy, "Odds");
            it.unit = "bp".into();
            it.decimals = 1;
            it.tolerance = 4.0;
            it.freq = 'D';
            it.each = true;
            it.value = if b.priced { b.implied_bp } else { f64::NAN };
            it.source = b.pricing_source.clone();
            it.period = next.as_ref().map(|n| n.decision);
            let settled = (now - from).num_seconds() > 600 || others.iter().any(|o| o.source == "FinancialJuice");
            for o in &others {
                let mut r = rd(&o.source, o.bp, it.value, it.period);
                r.judged = o.fresh && !o.used && settled;
                let local = o.at.with_timezone(&chrono::Local);
                r.note = if (now.date_naive() - o.at.date_naive()).num_days() > 0 { fmt_date(local.date_naive(), "d MMM") } else { local.format("%H:%M").to_string() };
                let apart = o.level * 100.0 - (b.overnight * 100.0 + it.value);
                if apart.is_finite() && apart.abs() < (o.bp - it.value).abs() {
                    r.gap = apart;
                    if apart.abs() <= it.tolerance && (o.bp - it.value).abs() > it.tolerance {
                        r.note += &format!(", {}", trf("checks", "same rate expected: %1%", &[&format!("{:.2}", o.level)]));
                    }
                }
                it.others.push(r);
            }
            out.push(it);
        }
        {
            let mut it = item(ccy, "Meeting");
            it.tolerance = 0.0;
            it.freq = 'D';
            it.decimals = 0;
            if let Some(n) = &next {
                let jd = |d: NaiveDate| chrono::Datelike::num_days_from_ce(&d) as f64;
                it.value = jd(n.decision);
                it.period = Some(n.decision);
                it.source = if n.verified { tx("bank's schedule") } else { tx("secondary source") };
                if let Some(d) = meeting_day.get(ccy) {
                    it.others.push(rd(&tx("calendar"), jd(*d), it.value, it.period));
                }
                for o in &others {
                    if let Some(m) = o.meeting {
                        let mut r = rd(&o.source, jd(m), it.value, it.period);
                        r.judged = o.fresh;
                        it.others.push(r);
                    }
                }
            }
            out.push(it);
        }
    }
    for it in out.iter_mut() {
        judge(it);
    }
    out
}

// ------------------------------------------------------------------------------------------------ texts
pub fn check_value(it: &Item, v: f64) -> String {
    let t = figure_text(it, v);
    match t.strip_suffix(" bp") {
        Some(x) => format!("{x} {}", tx("bp")),
        None => t,
    }
}
pub fn check_source(s: &str) -> String {
    if matches!(s, "BIS" | "OECD" | "ECB") { tx(s) } else { s.into() }
}
pub fn check_figure_name(f: &str) -> String {
    match f {
        "Policy rate" => tx("Policy rate"),
        "CPI y/y" => tx("Inflation (12 months)"),
        "Core CPI y/y" => tx("Core inflation (12 months)"),
        "Unemployment" => tx("Unemployment"),
        "GDP q/q" => tx("GDP (quarter)"),
        "Odds" => tx("Next meeting, priced"),
        "Meeting" => tx("Next meeting, date"),
        _ => f.into(),
    }
}
pub fn check_verdict_name(v: Verdict) -> String {
    tx(match v {
        Verdict::Agree => "CONFIRMED",
        Verdict::Differ => "DIFFERS",
        Verdict::Alone => "ONE SOURCE",
        Verdict::Late => "LATE",
        Verdict::Missing => "MISSING",
    })
}
pub fn check_period(it: &Item) -> String {
    match it.period {
        None => "—".into(),
        Some(p) if it.freq == 'D' => fmt_date(p, "d MMM yyyy"),
        Some(p) => format_period(Some(p), it.freq),
    }
}
pub fn check_others(it: &Item) -> String {
    let mut out: Vec<String> = vec![];
    for r in &it.others {
        let mut t = format!("{} {}", check_source(&r.source), check_value(it, r.value));
        let mut inn = vec![];
        if r.period != it.period && it.freq != 'D' {
            inn.push(format_period(r.period, it.freq));
        }
        if !r.note.is_empty() {
            inn.push(r.note.clone());
        }
        if !inn.is_empty() {
            t += &format!(" ({})", inn.join(", "));
        }
        if !out.contains(&t) {
            out.push(t);
        }
    }
    out.join(" · ")
}
pub fn check_line(it: &Item) -> String {
    let mut against = it.against.clone();
    for r in &it.others {
        against = against.replace(&format!("{} ", r.source), &format!("{} ", check_source(&r.source)));
    }
    if it.unit == "bp" {
        against = against.replace(" bp", &format!(" {}", tx("bp")));
    }
    let p = if it.freq == 'D' || it.on.is_none() { String::new() } else { format!(" ({})", format_period(it.on, it.freq)) };
    match it.verdict {
        Verdict::Differ => {
            let mut ours = it.value;
            for r in &it.others {
                if r.period == it.on && r.ours.is_finite() {
                    ours = r.ours;
                }
            }
            trf("checks", "Two sources differ: %1 here, %2", &[&check_value(it, ours), &against]) + &p
        }
        Verdict::Agree => {
            let mut who: Vec<String> = vec![];
            for r in &it.others {
                let s = check_source(&r.source);
                if r.judged && r.period == it.on && !who.contains(&s) && !it.against.contains(&format!("{} ", r.source)) {
                    who.push(s);
                }
            }
            let mut t = trf("checks", "Confirmed by a second source: %1", &[&who.join(", ")]) + &p;
            if !against.is_empty() {
                t += &format!(" · {}", trf("checks", "apart: %1", &[&against]));
            }
            t
        }
        Verdict::Late => trf("checks", "A newer figure has been published: this one is %1", &[&check_period(it)]),
        Verdict::Missing => tx("No figure"),
        Verdict::Alone => String::new(),
    }
}
pub fn check_tip(it: &Item) -> String {
    let mut t = vec![];
    let l = check_line(it);
    if !l.is_empty() {
        t.push(l);
    }
    let o = check_others(it);
    if !o.is_empty() && it.verdict != Verdict::Agree {
        t.push(trf("checks", "Other sources: %1", &[&o]));
    }
    t.join("\n")
}

/// An item with every text a page shows.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemView {
    #[serde(flatten)]
    pub item: Item,
    pub value_text: String,
    pub source_text: String,
    pub figure_name: String,
    pub verdict_name: String,
    pub period_text: String,
    pub others_text: String,
    pub line: String,
    pub tip: String,
}
pub fn view(it: &Item) -> ItemView {
    ItemView {
        value_text: check_value(it, it.value),
        source_text: check_source(&it.source),
        figure_name: check_figure_name(&it.figure),
        verdict_name: check_verdict_name(it.verdict),
        period_text: check_period(it),
        others_text: check_others(it),
        line: check_line(it),
        tip: check_tip(it),
        item: it.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // tests/calendar of the Qt app: CrossCheck::judge
    #[test]
    fn verdicts() {
        let d = NaiveDate::from_ymd_opt(2026, 10, 1);
        let mut it = item("USD", "CPI y/y");
        it.unit = "%".into();
        it.value = 3.0;
        it.period = d;
        it.others = vec![rd("BIS", 3.0, 3.0, d)];
        judge(&mut it);
        assert_eq!(it.verdict, Verdict::Agree);
        it.others = vec![rd("BIS", 3.3, 3.0, d)];
        judge(&mut it);
        assert_eq!(it.verdict, Verdict::Differ);
        assert_eq!(it.against, "BIS 3.3%");
        it.others = vec![];
        judge(&mut it);
        assert_eq!(it.verdict, Verdict::Alone);
        it.due = NaiveDate::from_ymd_opt(2026, 11, 1);
        judge(&mut it);
        assert_eq!(it.verdict, Verdict::Late);
        it.value = f64::NAN;
        judge(&mut it);
        assert_eq!(it.verdict, Verdict::Missing);
        // odds: every publisher computes its own; one that agrees settles it
        let mut o = item("USD", "Odds");
        o.unit = "bp".into();
        o.tolerance = 4.0;
        o.each = true;
        o.value = -10.0;
        o.period = d;
        o.others = vec![rd("FinancialJuice", -9.0, -10.0, d), rd("investingLive", -20.0, -10.0, d)];
        judge(&mut o);
        assert_eq!(o.verdict, Verdict::Agree);
        assert_eq!(o.against, "investingLive -20.0 bp");
    }
}
