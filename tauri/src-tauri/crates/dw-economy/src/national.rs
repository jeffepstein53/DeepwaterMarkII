//! National series laid over the international compilations (BIS, OECD): the statistics office's own figure, read the
//! day it is published, and the release calendar's figure for the few days when neither has the new period yet (the Qt
//! app's macro/National).
use crate::store::{CalendarFigure, Ind, Point, Series};
use crate::util::{add_months, ymd};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use dw_core::i18n::trf;
use dw_news::official::{self, Agency};
use regex::Regex;
use std::sync::OnceLock;

#[derive(Clone, Debug)]
pub struct Def {
    pub iso2: &'static str,
    pub ind: Ind,
    pub agency: Agency,
    pub key: &'static str,
    /// Index level: the figure is its 12-month change.
    pub yoy: bool,
    pub dataset: &'static str,
    /// Another definition than the compilation's: nothing is spliced.
    pub instead: bool,
}
const fn d(iso2: &'static str, ind: Ind, agency: Agency, key: &'static str, yoy: bool, dataset: &'static str, instead: bool) -> Def {
    Def { iso2, ind, agency, key, yoy, dataset, instead }
}
use Agency as A;
pub static DEFS: &[Def] = &[
    d("us", Ind::Inflation, A::Bls, "CUUR0000SA0", true, "CPI-U all items, y/y", false),
    d("us", Ind::CoreInflation, A::Bls, "CUUR0000SA0L1E", true, "CPI-U less food and energy, y/y", false),
    d("us", Ind::Unemployment, A::Bls, "LNS14000000", false, "unemployment rate, SA", false),
    d("gb", Ind::Inflation, A::Ons, "economy/inflationandpriceindices/timeseries/d7g7/mm23", false, "CPI, y/y", false),
    d("gb", Ind::CoreInflation, A::Ons, "economy/inflationandpriceindices/timeseries/dko8/mm23", false, "CPI less energy, food, alcohol and tobacco, y/y", false),
    d("gb", Ind::Unemployment, A::Ons, "employmentandlabourmarket/peoplenotinwork/unemployment/timeseries/mgsx/lms", false, "unemployment rate, three-month average (middle month)", false),
    d("jp", Ind::Inflation, A::EstatDashboard, "0703010601010030000;0703010501010030000", false, "CPI all items, y/y", false),
    d("jp", Ind::CoreInflation, A::EstatDashboard, "0703010601010030010;0703010501010030010", false, "CPI less fresh food, y/y", true),
    d("ch", Ind::Inflation, A::SnbCube, "plkopr;VVP", false, "CPI, y/y", false),
    d("ch", Ind::Unemployment, A::SnbCube, "amarbma;S1", false, "registered unemployment rate (SECO), SA", false),
    d("ca", Ind::Inflation, A::StatCan, "41690973", true, "CPI all items, y/y", false),
    d("ca", Ind::Unemployment, A::StatCan, "2062815", false, "unemployment rate, SA", false),
    d("au", Ind::Inflation, A::Abs, "CPI/3.10001.10.50.M", false, "CPI all groups, y/y", false),
    d("au", Ind::CoreInflation, A::Abs, "CPI/3.999902.20.50.M", false, "trimmed mean CPI, y/y", true),
    d("au", Ind::Unemployment, A::Abs, "LF/M13.3.1599.20.AUS.M", false, "unemployment rate, SA", false),
    d("au", Ind::RetailSalesYoy, A::Abs, "HSI_M/9.TOT.CUR.20.AUS.M", false, "household spending, current prices, SA, y/y (replaces retail trade, ended 2025)", true),
];

pub fn ttl_sec(a: Agency) -> u64 {
    if a == A::Bls { 12 * 3600 } else { 3 * 3600 }
}

pub fn build(d: &Def, a: &official::Answer) -> Series {
    let mut s = Series { ind: d.ind, iso2: d.iso2.into(), source: official::agency_name(d.agency).into(), dataset: d.dataset.into(), ..Default::default() };
    if d.agency == A::SnbCube {
        s.source = if d.ind == Ind::Unemployment { "SECO via SNB".into() } else { "BFS via SNB".into() };
    }
    let pts = if d.yoy { official::pct_change(&a.pts, 12) } else { a.pts.clone() };
    s.pts = pts.into_iter().filter(|p| p.1.is_finite()).map(|(date, value)| Point { date, value }).collect();
    let n = s.pts.len();
    s.freq = if n >= 2 && add_months(s.pts[n - 2].date, 3) <= s.pts[n - 1].date { 'Q' } else { 'M' };
    s
}

/// The national series with the compilation's older history before it.
pub fn overlay(base: &Series, nat: &Series, instead: bool) -> Series {
    if !nat.ok() {
        return base.clone();
    }
    if instead || !base.ok() {
        return nat.clone();
    }
    if base.freq == nat.freq && base.last().date > nat.last().date {
        return base.clone();
    }
    let mut out = nat.clone();
    let first = nat.pts[0].date;
    let head: Vec<Point> = if base.freq == nat.freq { base.pts.iter().filter(|p| p.date < first).cloned().collect() } else { vec![] };
    let had = !head.is_empty();
    out.pts = head;
    out.pts.extend(nat.pts.iter().cloned());
    if had && !base.dataset.contains("history: ") && base.source != nat.source {
        out.dataset = format!("{} (history: {} {})", nat.dataset, base.source, base.dataset);
    } else if had && base.source == nat.source {
        out.dataset = base.dataset.clone();
    }
    out
}

struct Rule {
    ccy: &'static str,
    iso2: &'static str,
    rx: Regex,
    ind: Ind,
    freq: char,
}
fn rules() -> &'static Vec<Rule> {
    static R: OnceLock<Vec<Rule>> = OnceLock::new();
    R.get_or_init(|| {
        let r = |ccy, iso2, re: &str, ind, freq| Rule { ccy, iso2, rx: Regex::new(re).unwrap(), ind, freq };
        vec![
            r("USD", "us", "^cpi y/y$", Ind::Inflation, 'M'),
            r("USD", "us", "^core cpi y/y$", Ind::CoreInflation, 'M'),
            r("USD", "us", "^unemployment rate$", Ind::Unemployment, 'M'),
            r("USD", "us", "^(advance|prelim|final) gdp q/q$", Ind::GdpQoq, 'Q'),
            r("EUR", "ez", "^(cpi flash estimate|final cpi) y/y$", Ind::Inflation, 'M'),
            r("EUR", "ez", "^(core cpi flash estimate|final core cpi) y/y$", Ind::CoreInflation, 'M'),
            r("EUR", "ez", "^unemployment rate$", Ind::Unemployment, 'M'),
            r("EUR", "ez", "^((prelim |flash |prelim flash |revised |final )?gdp) q/q$", Ind::GdpQoq, 'Q'),
            r("GBP", "gb", "^cpi y/y$", Ind::Inflation, 'M'),
            r("GBP", "gb", "^core cpi y/y$", Ind::CoreInflation, 'M'),
            r("GBP", "gb", "^unemployment rate$", Ind::Unemployment, 'M'),
            r("GBP", "gb", "^(prelim |final |revised )?gdp q/q$", Ind::GdpQoq, 'Q'),
            r("JPY", "jp", "^national core cpi y/y$", Ind::CoreInflation, 'M'),
            r("JPY", "jp", "^unemployment rate$", Ind::Unemployment, 'M'),
            r("JPY", "jp", "^(prelim |final |revised )?gdp q/q$", Ind::GdpQoq, 'Q'),
            r("CHF", "ch", "^unemployment rate$", Ind::Unemployment, 'M'),
            r("CHF", "ch", "^(prelim |final |flash )?gdp q/q$", Ind::GdpQoq, 'Q'),
            r("CAD", "ca", "^cpi y/y$", Ind::Inflation, 'M'),
            r("CAD", "ca", "^unemployment rate$", Ind::Unemployment, 'M'),
            r("AUD", "au", "^cpi y/y$", Ind::Inflation, 'M'),
            r("AUD", "au", "^trimmed mean cpi y/y$", Ind::CoreInflation, 'M'),
            r("AUD", "au", "^unemployment rate$", Ind::Unemployment, 'M'),
            r("AUD", "au", "^gdp q/q$", Ind::GdpQoq, 'Q'),
            r("NZD", "nz", "^unemployment rate$", Ind::Unemployment, 'Q'),
            r("NZD", "nz", "^gdp q/q$", Ind::GdpQoq, 'Q'),
        ]
    })
}
fn local_date(ccy: &str, utc: &DateTime<Utc>) -> NaiveDate {
    let east = matches!(ccy, "JPY" | "AUD" | "NZD");
    (*utc + Duration::hours(if east { 9 } else { 0 })).date_naive()
}

/// The month or quarter a release measures.
pub fn period_of(ccy: &str, title: &str, freq: char, utc: &DateTime<Utc>) -> NaiveDate {
    let d = local_date(ccy, utc);
    if freq == 'Q' {
        return add_months(ymd(d.year(), ((d.month() - 1) / 3) * 3 + 1, 1).unwrap(), -3);
    }
    let first = ymd(d.year(), d.month(), 1).unwrap();
    let t = title.to_lowercase();
    let lag = if t.contains("flash estimate") && d.day() >= 25 {
        0
    } else if ccy == "GBP" && t == "unemployment rate" {
        3
    } else if (ccy == "EUR" || ccy == "JPY") && t == "unemployment rate" && d.day() <= 12 {
        2
    } else {
        1
    };
    add_months(first, -lag)
}

/// `ccy` and `title` as in the calendar ("USD", "Prelim GDP q/q"); `value` in percent. None when the event is not one
/// of the indicators above. US GDP is published annualised: the quarter's own growth is computed.
pub fn flash_of(ccy: &str, title: &str, value: f64, utc: &DateTime<Utc>, source: &str) -> Option<CalendarFigure> {
    if !value.is_finite() {
        return None;
    }
    let t = title.trim().to_lowercase();
    let r = rules().iter().find(|r| r.ccy == ccy && r.rx.is_match(&t))?;
    Some(CalendarFigure {
        iso2: r.iso2.into(),
        ind: r.ind,
        freq: r.freq,
        period: period_of(ccy, &t, r.freq, utc),
        value: if ccy == "USD" && r.ind == Ind::GdpQoq { ((1.0 + value / 100.0).powf(0.25) - 1.0) * 100.0 } else { value },
        source: source.into(),
        published: *utc,
    })
}
/// The same for another figure of a release ("New Zealand Retail Sales YoY").
pub fn flash_of_detail(ccy: &str, name: &str, value: f64, utc: &DateTime<Utc>, source: &str) -> Option<CalendarFigure> {
    static NZ: OnceLock<Regex> = OnceLock::new();
    let nz = NZ.get_or_init(|| Regex::new(r"(?i)^(new zealand|nz) retail sales (yoy|y/y)$").unwrap());
    if ccy == "NZD" && value.is_finite() && nz.is_match(name.trim()) {
        return Some(CalendarFigure { iso2: "nz".into(), ind: Ind::RetailSalesYoy, freq: 'Q', period: period_of(ccy, name, 'Q', utc), value, source: source.into(), published: *utc });
    }
    None
}

/// The series with the calendar's figure when it is for a later period (or, for GDP, a newer estimate of the same one).
pub fn with_flash(s: &Series, f: &CalendarFigure, now: &DateTime<Utc>) -> Series {
    let mut out = s.clone();
    let source = trf("economy", "%1 (calendar)", &[&f.source]);
    if !s.ok() {
        return Series { ind: f.ind, iso2: f.iso2.clone(), freq: f.freq, source, dataset: "release calendar".into(), pts: vec![Point { date: f.period, value: f.value }] };
    }
    if s.freq != f.freq {
        return s.clone();
    }
    if f.period > s.last().date {
        if add_months(s.last().date, 13) < f.period {
            return Series { ind: f.ind, iso2: f.iso2.clone(), freq: f.freq, source, dataset: "release calendar".into(), pts: vec![Point { date: f.period, value: f.value }] };
        }
        out.pts.push(Point { date: f.period, value: f.value });
        out.source = source;
        return out;
    }
    if f.ind == Ind::GdpQoq && f.period == s.last().date && (now.date_naive() - f.published.date_naive()).num_days() <= 25 && (f.value - s.last().value).abs() >= 0.1 {
        out.pts.last_mut().unwrap().value = f.value;
        out.source = source;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    #[test]
    fn periods() {
        let t = Utc.with_ymd_and_hms(2026, 11, 13, 13, 30, 0).unwrap();
        assert_eq!(period_of("USD", "cpi y/y", 'M', &t), ymd(2026, 10, 1).unwrap());
        assert_eq!(period_of("GBP", "unemployment rate", 'M', &t), ymd(2026, 8, 1).unwrap());
        assert_eq!(period_of("EUR", "cpi flash estimate y/y", 'M', &Utc.with_ymd_and_hms(2026, 11, 28, 10, 0, 0).unwrap()), ymd(2026, 11, 1).unwrap());
        let f = flash_of("USD", "Advance GDP q/q", 4.0, &t, "BEA").unwrap();
        assert_eq!(f.period, ymd(2026, 7, 1).unwrap());
        assert!((f.value - 0.985).abs() < 0.01);
        let base = Series { freq: 'M', source: "BIS".into(), dataset: "WS_LONG_CPI".into(), pts: vec![Point { date: ymd(2026, 8, 1).unwrap(), value: 2.9 }], ..Default::default() };
        let s = with_flash(&base, &flash_of("USD", "CPI y/y", 3.0, &t, "Myfxbook").unwrap(), &t);
        assert_eq!(s.pts.len(), 2);
        assert_eq!(s.source, "Myfxbook (calendar)");
    }
}
