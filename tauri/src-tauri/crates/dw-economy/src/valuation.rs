//! Valuation bias (a widget of the Bias category, beside the carry, the trend and the positioning): how cheap or dear
//! each currency, the S&P 500 and the US bonds are against their own last 10 years, read against the price. A SLOW,
//! LONG-HORIZON bias (several quarters to several years) from monthly data: it moves little from one month to the next.
//!
//! MEASURE X, per asset class covered (one value a month):
//!   Forex    GAP(c, M) = (REER(c, M) / mean of REER(c) over the `meanMonths` months ending at M − 1) × 100, in %:
//!            the BIS real effective exchange rate, broad basket (WS_EER, M.R.B), at least ¾ of the window's months
//!            present. A pair: X = GAP(base) − GAP(quote), both of month M. CNH reads China's REER (CN). A high gap = the
//!            currency dear in real terms. DXY (the dollar index) reads the USD's gap alone.
//!   S&P 500  (SPX) ERP(M) = 100 / CAPE(M) − real 10-year yield(M), in points: Shiller's cyclically adjusted P/E (his
//!            monthly row: the month's average price over 10 years of real earnings) and the month's average of the US
//!            Treasury's daily 10-year real par yield (TIPS). A high ERP = equities cheap against bonds.
//!   US yields US5Y, US10Y, US30Y: the month's average of the Treasury's daily real par yield of the same maturity, in %
//!            (a month averaged over at least 10 daily readings). A high real yield = bonds cheap. The score is in the
//!            LONG-BOND sense (as the carry's): + favours holding the bond, that is a FALL of the yield shown.
//!   Others   US13W, VIX, commodities, crypto: "Not applicable"; the other indices, the stocks and a currency the BIS
//!            does not cover: "Not available" (no free 10-year valuation history).
//!
//! PUBLICATION: no value is used before the day it was public.
//!   REER of month M           from day `reerLagDays` of M+1 (the BIS publishes it between the 17th and the 22nd)
//!   Shiller's row of month M  from the 1st of M+`shillerLagMonths` (his file shows the month under way, partial, and
//!                             estimates for the last ones)
//!   Treasury month average    from the month's last day + `treasuryLagDays` (a day's yield is published that evening)
//!   A pair's month: its legs share the date; the ERP's month: the later of Shiller's and the Treasury's.
//!
//! READ at day t (today): M* = the measure's last month public at t. Z = (X(M*) − mean) / sample standard deviation of X
//!   over the months of the `zMonths` ending at M* (at least `zMinMonths` of them, else no read).
//!   SCORE = round(s × 100 × clamp(Z / zBound, ±1)), −100 … +100: s = −1 for the currencies (contrarian: dear → negative,
//!   cheap → positive), s = +1 for the ERP and the real yields (a high value is cheap). BULLISH ≥ 15, BEARISH ≤ −15
//!   (the other biases' scale). A month ago: the same read at t − 1 month.
//! Revisions: each source is read as it stands today (the BIS revises its weights, Shiller's last months are estimates):
//! no vintage is kept; only the publication dates are respected.
//!
//! Sources: the BIS (registered by store.rs), the US Treasury (curves.rs), Shiller's ie_data.xls (registered here: the
//! page shillerdata.com names the file's current address, which changes; the file is kept in
//! data/macro/shiller-ie_data.xls and asked again at most once a week). The scan is read again after 6 hours.
//!
//! Parameters (settings key `bias.valuation.params`, defaults below): {"zMonths": 120, "zMinMonths": 60, "zBound": 2,
//! "meanMonths": 120, "reerLagDays": 25, "shillerLagMonths": 2, "treasuryLagDays": 1}.
use crate::util::{add_months, col, csv};
use calamine::{Data, Reader};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use dw_core::{net, paths, settings, sources, Registry};
use dw_market::instruments::{self, Category, Instrument};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

pub const SETTINGS_KEY: &str = "bias.valuation.params";
const FRESH_SECS: i64 = 6 * 3600;
pub const SOURCE_ID: &str = "shiller";
const SHILLER_PAGE: &str = "https://shillerdata.com/";
const SHILLER_MAX_AGE_SECS: u64 = 7 * 86400;
/// The Treasury's real curve starts in 2003.
const REAL_FIRST_YEAR: i32 = 2003;
/// The real par yields' maturities read: 5, 10 and 30 years.
pub const TENORS: [u32; 3] = [5, 10, 30];
/// A month's average needs this many daily readings.
const MIN_DAYS_IN_MONTH: usize = 10;

pub const NOT_AVAILABLE: &str = "Not available";
pub const NOT_APPLICABLE: &str = "Not applicable";
const E_BIS: &str = "The BIS exchange rates could not be read.";
const E_NO_REER: &str = "No real effective exchange rate for one of the currencies.";
const E_TREASURY: &str = "The US Treasury real yields could not be read.";
const E_SHILLER: &str = "Shiller's data could not be read.";
const E_SHORT: &str = "Too little history for the Z.";
const E_NOTHING: &str = "Nothing published yet.";

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Params {
    pub z_months: usize,
    pub z_min_months: usize,
    pub z_bound: f64,
    /// The REER's average, for the gap.
    pub mean_months: usize,
    /// The REER of month M is public from this day of M+1.
    pub reer_lag_days: u32,
    /// Shiller's month M is public from the 1st of M + this.
    pub shiller_lag_months: u32,
    /// A Treasury month's average is public this many days after the month's last day.
    pub treasury_lag_days: i64,
}
impl Default for Params {
    fn default() -> Self {
        Params { z_months: 120, z_min_months: 60, z_bound: 2.0, mean_months: 120, reer_lag_days: 25, shiller_lag_months: 2, treasury_lag_days: 1 }
    }
}
impl Params {
    /// From the settings' JSON: each field checked, the default where it is missing or out of range.
    pub fn from_json(v: &Value) -> Params {
        let d = Params::default();
        let num = |k: &str, lo: f64, hi: f64| v[k].as_f64().filter(|x| x.is_finite() && *x >= lo && *x <= hi);
        let mut p = Params {
            z_months: num("zMonths", 24.0, 360.0).map(|x| x as usize).unwrap_or(d.z_months),
            z_min_months: num("zMinMonths", 12.0, 360.0).map(|x| x as usize).unwrap_or(d.z_min_months),
            z_bound: num("zBound", 0.1, 10.0).unwrap_or(d.z_bound),
            mean_months: num("meanMonths", 12.0, 360.0).map(|x| x as usize).unwrap_or(d.mean_months),
            reer_lag_days: num("reerLagDays", 1.0, 28.0).map(|x| x as u32).unwrap_or(d.reer_lag_days),
            shiller_lag_months: num("shillerLagMonths", 1.0, 12.0).map(|x| x as u32).unwrap_or(d.shiller_lag_months),
            treasury_lag_days: num("treasuryLagDays", 0.0, 60.0).map(|x| x as i64).unwrap_or(d.treasury_lag_days),
        };
        // the minimum can't exceed the window
        p.z_min_months = p.z_min_months.min(p.z_months);
        p
    }
}
pub fn params() -> Params {
    Params::from_json(&settings::value(SETTINGS_KEY).unwrap_or(Value::Null))
}

pub fn register(r: &mut Registry) {
    r.source(sources::Source {
        id: SOURCE_ID.into(),
        publisher: "Robert J. Shiller, Online Data (Yale)".into(),
        // the page names the file, served by its host's CDN
        hosts: vec!["shillerdata.com".into(), "img1.wsimg.com".into()],
        access: sources::Access::Keyless,
        pace_ms: 2000,
        parallel: 1,
        data: "The monthly S&P 500 price, earnings and cyclically adjusted P/E (CAPE) since 1871 (ie_data.xls), for the valuation bias".into(),
        terms: "Robert Shiller's data, published free for research and teaching; one file, asked at most once a week; data shown in the app, not redistributed".into(),
        pages: vec!["widgets/bias".into()],
        ..Default::default()
    });
}

// ------------------------------------------------------------------------------------------------ dates
/// The 1st of the month of `d`.
pub fn month_of(d: NaiveDate) -> NaiveDate {
    d.with_day(1).unwrap_or(d)
}
/// The REER of month `m` is public from day `day` of the next month.
pub fn reer_known(m: NaiveDate, day: u32) -> NaiveDate {
    let n = add_months(month_of(m), 1);
    n.with_day(day.clamp(1, 28)).unwrap_or(n)
}
/// A month's average of daily values is public `lag` days after its last day.
pub fn month_end_known(m: NaiveDate, lag: i64) -> NaiveDate {
    add_months(month_of(m), 1) - Duration::days(1) + Duration::days(lag)
}
/// Shiller's month `m` is public from the 1st of m + `lag` months.
pub fn shiller_known(m: NaiveDate, lag: u32) -> NaiveDate {
    add_months(month_of(m), lag as i32)
}

// ------------------------------------------------------------------------------------------------ the calculation
/// A monthly series: (the month's 1st, value), oldest first.
pub type Monthly = Vec<(NaiveDate, f64)>;

/// The pieces a month's measure is made of (those of its kind).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Detail {
    /// Gap of the base currency's REER to its average, % (and the REER itself, index 2020 = 100).
    pub base_gap: Option<f64>,
    pub base_reer: Option<f64>,
    pub quote_gap: Option<f64>,
    pub quote_reer: Option<f64>,
    pub cape: Option<f64>,
    /// 100 / CAPE, %.
    pub earnings_yield: Option<f64>,
    /// The month's average real yield, %.
    pub real_yield: Option<f64>,
}

/// A month's measure and the day it became public.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Obs {
    pub month: NaiveDate,
    pub value: f64,
    pub known: NaiveDate,
    pub detail: Detail,
}

/// A currency's REER gap: (month, gap %, REER).
pub type Gap = (NaiveDate, f64, f64);

/// GAP(M) = (REER(M) / mean of the `mean` months ending at M − 1) × 100, where at least ¾ of those months are present.
pub fn gaps(levels: &[(NaiveDate, f64)], mean: usize) -> Vec<Gap> {
    let need = (mean * 3).div_ceil(4).max(1);
    let mut out = vec![];
    for (i, &(m, v)) in levels.iter().enumerate() {
        // the months before M only: M inside its own mean would pull every gap toward zero
        let lo = add_months(m, -(mean as i32));
        let from = levels[..i].partition_point(|x| x.0 < lo);
        let w = &levels[from..i];
        if w.len() < need || !v.is_finite() {
            continue;
        }
        let avg = w.iter().map(|x| x.1).sum::<f64>() / w.len() as f64;
        if avg > 0.0 {
            out.push((m, (v / avg - 1.0) * 100.0, v));
        }
    }
    out
}

/// A pair's measure GAP(base) − GAP(quote) per month both have (`quote` None: the base's gap alone), public from day
/// `lag_day` of the next month.
pub fn fx_obs(base: &[Gap], quote: Option<&[Gap]>, lag_day: u32) -> Vec<Obs> {
    let q: Option<HashMap<NaiveDate, (f64, f64)>> = quote.map(|q| q.iter().map(|x| (x.0, (x.1, x.2))).collect());
    base.iter()
        .filter_map(|&(m, g, r)| {
            let (value, detail) = match &q {
                Some(q) => {
                    let &(qg, qr) = q.get(&m)?;
                    (g - qg, Detail { base_gap: Some(g), base_reer: Some(r), quote_gap: Some(qg), quote_reer: Some(qr), ..Default::default() })
                }
                None => (g, Detail { base_gap: Some(g), base_reer: Some(r), ..Default::default() }),
            };
            Some(Obs { month: m, value, known: reer_known(m, lag_day), detail })
        })
        .collect()
}

/// The months' averages of daily values (oldest first), months with at least `min_days` of them.
pub fn month_averages(daily: &[(NaiveDate, f64)], min_days: usize) -> Monthly {
    let mut acc: std::collections::BTreeMap<NaiveDate, (f64, usize)> = Default::default();
    for &(d, v) in daily.iter().filter(|x| x.1.is_finite()) {
        let e = acc.entry(month_of(d)).or_default();
        e.0 += v;
        e.1 += 1;
    }
    acc.into_iter().filter(|(_, (_, n))| *n >= min_days.max(1)).map(|(m, (s, n))| (m, s / n as f64)).collect()
}

/// A bond's measure: the month's average real yield, public `lag` days after the month's end.
pub fn real_obs(avg: &[(NaiveDate, f64)], lag: i64) -> Vec<Obs> {
    avg.iter().map(|&(m, v)| Obs { month: m, value: v, known: month_end_known(m, lag), detail: Detail { real_yield: Some(v), ..Default::default() } }).collect()
}

/// The S&P 500's measure: 100 / CAPE − the month's average real 10-year yield, public when both are.
pub fn erp_obs(cape: &[(NaiveDate, f64)], real10: &[(NaiveDate, f64)], p: &Params) -> Vec<Obs> {
    let ry: HashMap<NaiveDate, f64> = real10.iter().copied().collect();
    cape.iter()
        .filter(|x| x.1.is_finite() && x.1 > 0.0)
        .filter_map(|&(m, c)| {
            let r = *ry.get(&m)?;
            let ey = 100.0 / c;
            let known = shiller_known(m, p.shiller_lag_months).max(month_end_known(m, p.treasury_lag_days));
            Some(Obs { month: m, value: ey - r, known, detail: Detail { cape: Some(c), earnings_yield: Some(ey), real_yield: Some(r), ..Default::default() } })
        })
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Read {
    /// The month read (its 1st) and the day it became public.
    pub month: NaiveDate,
    pub known_from: NaiveDate,
    /// GAP % (a pair, a currency), ERP points (the S&P 500), real yield % (a bond).
    pub measure: f64,
    pub z: f64,
    /// Months the z was measured over, the first of them, their mean and standard deviation.
    pub z_months: usize,
    pub z_first: NaiveDate,
    pub z_mean: f64,
    pub z_sd: f64,
    /// −100 … +100
    pub score: i32,
    /// "BULLISH" | "BEARISH" | "NEUTRAL"
    pub label: String,
    /// The score read the same way a month earlier.
    pub month_ago: Option<i32>,
    pub detail: Detail,
}

#[derive(Clone, Debug, PartialEq)]
pub enum NoRead {
    /// Nothing public yet at the day read.
    Nothing,
    /// Fewer than `zMinMonths` months, or no spread.
    TooShort,
}

fn label(score: i32) -> &'static str {
    if score >= 15 {
        "BULLISH"
    } else if score <= -15 {
        "BEARISH"
    } else {
        "NEUTRAL"
    }
}

/// The score of a z: s × 100 × clamp(z / bound, ±1), s = `sign`.
pub fn score_of(z: f64, sign: f64, bound: f64) -> i32 {
    (sign * 100.0 * (z / bound).clamp(-1.0, 1.0)).round() as i32
}

/// The read at day `t`: only the months public by `t` are seen.
pub fn read_at(obs: &[Obs], t: NaiveDate, sign: f64, p: &Params) -> Result<Read, NoRead> {
    let mut known: Vec<&Obs> = obs.iter().filter(|o| o.known <= t && o.value.is_finite()).collect();
    known.sort_by_key(|o| o.month);
    let Some(&last) = known.last() else { return Err(NoRead::Nothing) };
    let lo = add_months(last.month, -(p.z_months as i32 - 1));
    let w: Vec<&Obs> = known.into_iter().filter(|o| o.month >= lo).collect();
    let n = w.len();
    if n < p.z_min_months.max(2) {
        return Err(NoRead::TooShort);
    }
    let mean = w.iter().map(|o| o.value).sum::<f64>() / n as f64;
    let sd = (w.iter().map(|o| (o.value - mean).powi(2)).sum::<f64>() / (n - 1) as f64).sqrt();
    if sd.is_nan() || sd <= 1e-12 {
        return Err(NoRead::TooShort);
    }
    let z = (last.value - mean) / sd;
    let score = score_of(z, sign, p.z_bound);
    Ok(Read {
        month: last.month,
        known_from: last.known,
        measure: last.value,
        z,
        z_months: n,
        z_first: w[0].month,
        z_mean: mean,
        z_sd: sd,
        score,
        label: label(score).into(),
        month_ago: None,
        detail: last.detail,
    })
}

/// [`read_at`] with the score of a month earlier.
pub fn read(obs: &[Obs], t: NaiveDate, sign: f64, p: &Params) -> Result<Read, NoRead> {
    let mut r = read_at(obs, t, sign, p)?;
    r.month_ago = read_at(obs, add_months(t, -1), sign, p).ok().map(|x| x.score);
    Ok(r)
}

// ------------------------------------------------------------------------------------------------ what each instrument reads
/// The BIS area of a currency's REER.
pub fn reer_area(ccy: &str) -> Option<&'static str> {
    Some(match ccy {
        "USD" => "US",
        "EUR" => "XM",
        "GBP" => "GB",
        "JPY" => "JP",
        "CHF" => "CH",
        "CAD" => "CA",
        "AUD" => "AU",
        "NZD" => "NZ",
        "SEK" => "SE",
        "NOK" => "NO",
        "PLN" => "PL",
        "MXN" => "MX",
        "ZAR" => "ZA",
        "TRY" => "TR",
        "INR" => "IN",
        "BRL" => "BR",
        "CNY" | "CNH" => "CN",
        "HKD" => "HK",
        "SGD" => "SG",
        _ => return None,
    })
}
const AREAS: [&str; 19] = ["US", "XM", "GB", "JP", "CH", "CA", "AU", "NZ", "SE", "NO", "PL", "MX", "ZA", "TR", "IN", "BR", "CN", "HK", "SG"];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// A pair: the base's and the quote's BIS areas.
    Pair(&'static str, &'static str),
    /// One currency's gap (DXY: the USD).
    Ccy(&'static str),
    /// The S&P 500's ERP.
    Erp,
    /// A US yield: the real yield of this maturity (an index of [`TENORS`]).
    Real(usize),
    /// Not read: the fixed reason.
    Out(&'static str),
}
impl Kind {
    pub fn name(&self) -> &'static str {
        match self {
            Kind::Pair(..) => "PAIR",
            Kind::Ccy(_) => "CCY",
            Kind::Erp => "ERP",
            Kind::Real(_) => "REAL",
            Kind::Out(_) => "",
        }
    }
    /// −1 for the currencies (dear → bearish), +1 where a high value is cheap.
    pub fn sign(&self) -> f64 {
        if matches!(self, Kind::Pair(..) | Kind::Ccy(_)) { -1.0 } else { 1.0 }
    }
}

pub fn kind_of(ins: &Instrument) -> Kind {
    match ins.category {
        Category::Forex => match (reer_area(ins.base), reer_area(ins.quote)) {
            (Some(b), Some(q)) => Kind::Pair(b, q),
            _ => Kind::Out(NOT_AVAILABLE),
        },
        Category::Index => match ins.symbol {
            "SPX" => Kind::Erp,
            "DXY" => Kind::Ccy("US"),
            "VIX" => Kind::Out(NOT_APPLICABLE),
            _ => Kind::Out(NOT_AVAILABLE),
        },
        Category::Bond => match ins.symbol {
            "US5Y" => Kind::Real(0),
            "US10Y" => Kind::Real(1),
            "US30Y" => Kind::Real(2),
            _ => Kind::Out(NOT_APPLICABLE),
        },
        Category::Stock => Kind::Out(NOT_AVAILABLE),
        Category::Commodity | Category::Crypto => Kind::Out(NOT_APPLICABLE),
    }
}

// ------------------------------------------------------------------------------------------------ the sources' files
/// The BIS's WS_EER CSV: each area's monthly REER.
pub fn parse_reer(body: &[u8]) -> HashMap<String, Monthly> {
    let rows = csv(body, b',');
    let mut out: HashMap<String, Monthly> = HashMap::new();
    let Some(h) = rows.first() else { return out };
    let (Some(ia), Some(it), Some(iv)) = (col(h, "REF_AREA"), col(h, "TIME_PERIOD"), col(h, "OBS_VALUE")) else { return out };
    let it_type = col(h, "EER_TYPE");
    for r in &rows[1..] {
        if it_type.and_then(|i| r.get(i)).is_some_and(|t| t != "R") {
            continue;
        }
        let (Some(a), Some(tp), Some(v)) = (r.get(ia), r.get(it), r.get(iv)) else { continue };
        let Ok(v) = v.parse::<f64>() else { continue };
        let Ok(m) = NaiveDate::parse_from_str(&format!("{tp}-01"), "%Y-%m-%d") else { continue };
        if v.is_finite() && v > 0.0 {
            out.entry(a.clone()).or_default().push((m, v));
        }
    }
    for s in out.values_mut() {
        s.sort_by_key(|x| x.0);
        s.dedup_by_key(|x| x.0);
    }
    out
}

/// One year's CSV of the Treasury's daily real par yields: (day, the 5-, 10- and 30-year real yields where given).
/// The columns are found by name ("10 YR"); the 30-year is missing before 2010.
pub fn parse_real(body: &[u8]) -> Vec<(NaiveDate, [Option<f64>; 3])> {
    let rows = csv(body, b',');
    let Some(h) = rows.first() else { return vec![] };
    if h.first().map(|s| s.trim()) != Some("Date") {
        return vec![];
    }
    let idx: Vec<Option<usize>> = TENORS.iter().map(|t| h.iter().position(|c| c.trim().eq_ignore_ascii_case(&format!("{t} YR")))).collect();
    if idx.iter().all(|i| i.is_none()) {
        return vec![];
    }
    let mut out: Vec<(NaiveDate, [Option<f64>; 3])> = rows[1..]
        .iter()
        .filter_map(|r| {
            let d = NaiveDate::parse_from_str(r.first()?.trim(), "%m/%d/%Y").ok()?;
            let mut v = [None; 3];
            for (k, i) in idx.iter().enumerate() {
                v[k] = i.and_then(|i| r.get(i)).and_then(|s| s.trim().parse::<f64>().ok()).filter(|x| x.is_finite());
            }
            v.iter().any(|x| x.is_some()).then_some((d, v))
        })
        .collect();
    out.sort_by_key(|x| x.0);
    out
}

/// The address of ie_data.xls named by shillerdata.com's page ("//img1.wsimg.com/…/ie_data.xls?ver=…").
pub fn find_xls_link(html: &str) -> Option<String> {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    let re = RE.get_or_init(|| regex::Regex::new(r#"(?:https?:)?//[^"'\s<>]+/ie_data\.xls[^"'\s<>]*"#).unwrap());
    let u = re.find(html)?.as_str().replace("&amp;", "&");
    Some(if u.starts_with("//") { format!("https:{u}") } else { u })
}

fn cell_num(d: &Data) -> Option<f64> {
    match d {
        Data::Float(x) => Some(*x),
        Data::Int(i) => Some(*i as f64),
        Data::String(s) => s.trim().parse().ok(),
        _ => None,
    }
    .filter(|x: &f64| x.is_finite())
}
/// Shiller's date 2026.01 → January 2026; 2026.1 → October 2026.
pub fn shiller_month(x: f64) -> Option<NaiveDate> {
    let y = x.floor();
    let m = ((x - y) * 100.0).round() as u32;
    NaiveDate::from_ymd_opt(y as i32, m, 1).filter(|_| (1..=12).contains(&m))
}
/// The sheet "Data"'s rows: (month, CAPE) from the header row whose first cell is "Date" (the CAPE column found by its
/// name), down to the first row without a date; "NA" CAPEs (before 1881) left out.
pub fn shiller_rows(rows: &[Vec<Data>]) -> Result<Monthly, String> {
    let name = |d: &Data| if let Data::String(s) = d { s.trim().to_string() } else { String::new() };
    let h = rows.iter().position(|r| r.first().map(name).as_deref() == Some("Date")).ok_or("no header row \"Date\"")?;
    let ic = rows[h].iter().position(|c| name(c) == "CAPE").ok_or("no CAPE column")?;
    let mut out: Monthly = vec![];
    for r in &rows[h + 1..] {
        let Some(m) = r.first().and_then(cell_num).and_then(shiller_month) else {
            if out.is_empty() {
                continue;
            }
            break;
        };
        if let Some(c) = r.get(ic).and_then(cell_num).filter(|c| *c > 0.0) {
            out.push((m, c));
        }
    }
    out.sort_by_key(|x| x.0);
    out.dedup_by_key(|x| x.0);
    if out.is_empty() { Err("no CAPE value".into()) } else { Ok(out) }
}
pub fn parse_shiller(bytes: &[u8]) -> Result<Monthly, String> {
    let mut wb = calamine::open_workbook_auto_from_rs(std::io::Cursor::new(bytes)).map_err(|e| format!("not a workbook: {e}"))?;
    let range = wb.worksheet_range("Data").map_err(|e| format!("no sheet \"Data\": {e}"))?;
    let rows: Vec<Vec<Data>> = range.rows().map(|r| r.to_vec()).collect();
    shiller_rows(&rows)
}

fn shiller_file() -> std::path::PathBuf {
    paths::data("macro").join("shiller-ie_data.xls")
}
async fn download_shiller() -> Result<Vec<u8>, String> {
    let page = net::fetch(net::Request::get(SHILLER_PAGE).ttl(86400).timeout_ms(30_000)).await;
    if !page.ok() {
        return Err(format!("shillerdata.com: {}", page.describe()));
    }
    let url = find_xls_link(&page.text()).ok_or("no ie_data.xls link on shillerdata.com")?;
    let rep = net::fetch(net::Request::get(url).no_store().timeout_ms(90_000)).await;
    if !rep.ok() {
        return Err(format!("ie_data.xls: {}", rep.describe()));
    }
    let body = rep.body.to_vec();
    let b2 = body.clone();
    tokio::task::spawn_blocking(move || parse_shiller(&b2)).await.map_err(|e| e.to_string())??;
    Ok(body)
}
/// Shiller's monthly CAPE: the file kept on disk, downloaded again when older than a week (the kept one if that fails).
async fn shiller_cape() -> Result<Monthly, String> {
    let path = shiller_file();
    let old = std::fs::read(&path).ok();
    let fresh = std::fs::metadata(&path).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|e| e.as_secs() < SHILLER_MAX_AGE_SECS);
    let bytes = match old {
        Some(b) if fresh => b,
        old => match download_shiller().await {
            Ok(b) => {
                if let Err(e) = paths::write_atomic(&path, &b) {
                    log::warn!("[valuation] keeping Shiller's file: {e}");
                }
                b
            }
            Err(e) => {
                log::warn!("[valuation] Shiller's data: {e}");
                old.ok_or(e)?
            }
        },
    };
    tokio::task::spawn_blocking(move || parse_shiller(&bytes)).await.map_err(|e| e.to_string())?
}

async fn bis_reer(from: NaiveDate) -> Result<HashMap<String, Monthly>, String> {
    let url = format!("https://stats.bis.org/api/v1/data/WS_EER/M.R.B.{}/all?startPeriod={}&format=csv&detail=dataonly", AREAS.join("+"), from.format("%Y-%m"));
    let rep = net::fetch(net::Request::get(url).ttl(12 * 3600).timeout_ms(60_000)).await;
    if !rep.ok() {
        return Err(rep.describe());
    }
    let m = parse_reer(&rep.body);
    if m.is_empty() { Err("no REER in the answer".into()) } else { Ok(m) }
}

/// The Treasury's real yields' month averages, per maturity of [`TENORS`].
async fn treasury_real(years: std::ops::RangeInclusive<i32>, this_year: i32, min_days: usize) -> Result<[Monthly; 3], String> {
    let futs = years.map(|y| async move {
        let url = format!("https://home.treasury.gov/resource-center/data-chart-center/interest-rates/daily-treasury-rates.csv/{y}/all?type=daily_treasury_real_yield_curve&field_tdr_date_value={y}&page&_format=csv");
        // a past year no longer changes
        let rep = net::fetch(net::Request::get(url).ttl(if y == this_year { 3 * 3600 } else { 7 * 86400 })).await;
        if rep.ok() { (parse_real(&rep.body), String::new()) } else { (vec![], format!("{y}: {}", rep.describe())) }
    });
    let mut all = vec![];
    for (k, e) in futures::future::join_all(futs).await {
        all.extend(k);
        if !e.is_empty() {
            log::warn!("[valuation] US Treasury real yields {e}");
        }
    }
    if all.is_empty() {
        return Err("no real yield read".into());
    }
    all.sort_by_key(|x| x.0);
    all.dedup_by_key(|x| x.0);
    let per = |k: usize| -> Monthly { month_averages(&all.iter().filter_map(|(d, v)| Some((*d, v[k]?))).collect::<Vec<_>>(), min_days) };
    Ok([per(0), per(1), per(2)])
}

// ------------------------------------------------------------------------------------------------ the scan
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ValRow {
    pub symbol: String,
    pub name: String,
    /// "Forex" | "Indices" | "Bonds" | … (all the terminal's instruments)
    pub category: String,
    pub group: String,
    /// "PAIR" | "CCY" | "ERP" | "REAL" | "" (not read)
    pub kind: String,
    /// The currencies read (a pair's two, DXY's USD).
    pub legs: Vec<String>,
    pub read: Option<Read>,
    /// English; the interface translates it (context "bias").
    pub error: String,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Valuation {
    pub params: Option<Params>,
    pub rows: Vec<ValRow>,
    /// Sources still being read (of 3: the BIS, the Treasury, Shiller).
    pub pending: usize,
    pub updated: Option<DateTime<Utc>>,
}

/// What the scan has read so far: None until a source answers.
#[derive(Default)]
struct Inputs {
    reer: Option<Result<HashMap<String, Vec<Gap>>, ()>>,
    real: Option<Result<[Monthly; 3], ()>>,
    cape: Option<Result<Monthly, ()>>,
}

#[derive(Default)]
struct Scan {
    val: Valuation,
    gen: u64,
    started: Option<DateTime<Utc>>,
}
fn scan() -> &'static Mutex<Scan> {
    static S: OnceLock<Mutex<Scan>> = OnceLock::new();
    S.get_or_init(Default::default)
}

fn row_of(ins: &Instrument) -> ValRow {
    let k = kind_of(ins);
    let legs = match k {
        Kind::Pair(..) => vec![ins.base.to_string(), ins.quote.to_string()],
        Kind::Ccy(_) => vec!["USD".to_string()],
        _ => vec![],
    };
    let error = if let Kind::Out(e) = k { e.to_string() } else { String::new() };
    ValRow { symbol: ins.symbol.into(), name: ins.name.into(), category: ins.category.name().into(), group: ins.group.into(), kind: k.name().into(), legs, read: None, error }
}

/// An instrument's row from what has been read; None while a source it needs has not answered.
fn row_from(ins: &Instrument, inp: &Inputs, p: &Params, today: NaiveDate) -> Option<ValRow> {
    let mut row = row_of(ins);
    let k = kind_of(ins);
    let obs: Result<Vec<Obs>, &str> = match k {
        Kind::Out(_) => return Some(row),
        Kind::Pair(..) | Kind::Ccy(_) => match inp.reer.as_ref()? {
            Err(()) => Err(E_BIS),
            Ok(g) => {
                let (b, q) = match k {
                    Kind::Pair(b, q) => (g.get(b), Some(g.get(q))),
                    Kind::Ccy(b) => (g.get(b), None),
                    _ => unreachable!(),
                };
                match (b, q) {
                    (Some(b), None) => Ok(fx_obs(b, None, p.reer_lag_days)),
                    (Some(b), Some(Some(q))) => Ok(fx_obs(b, Some(q.as_slice()), p.reer_lag_days)),
                    _ => Err(E_NO_REER),
                }
            }
        },
        Kind::Real(i) => match inp.real.as_ref()? {
            Err(()) => Err(E_TREASURY),
            Ok(r) => Ok(real_obs(&r[i], p.treasury_lag_days)),
        },
        Kind::Erp => match (inp.cape.as_ref()?, inp.real.as_ref()?) {
            (Err(()), _) => Err(E_SHILLER),
            (_, Err(())) => Err(E_TREASURY),
            (Ok(c), Ok(r)) => Ok(erp_obs(c, &r[1], p)),
        },
    };
    match obs {
        Err(e) => row.error = e.into(),
        Ok(o) => match read(&o, today, k.sign(), p) {
            Ok(r) => row.read = Some(r),
            Err(NoRead::Nothing) => row.error = E_NOTHING.into(),
            Err(NoRead::TooShort) => row.error = E_SHORT.into(),
        },
    }
    Some(row)
}

fn emit(done: bool) {
    dw_core::events::emit("bias.valuation", json!({ "done": done }));
}

/// The rows now; a new scan starts when the last one is older than 6 hours, the parameters changed, or `force`.
pub fn state(force: bool) -> Valuation {
    let p = params();
    let now = Utc::now();
    let start = {
        let s = scan().lock();
        let running = s.val.pending > 0;
        let stale = s.started.map(|t| (now - t).num_seconds() > FRESH_SECS).unwrap_or(true);
        !running && (force || stale || s.val.params.as_ref() != Some(&p))
    };
    if start {
        start_scan(p);
    }
    scan().lock().val.clone()
}

/// Every row that can be read with what has arrived (one source more each time), then one source fewer pending.
fn fill(gen: u64, inp: &Inputs, p: &Params, today: NaiveDate) {
    let list = instruments::instruments();
    let rows: Vec<Option<ValRow>> = list.iter().map(|i| row_from(i, inp, p, today)).collect();
    let mut s = scan().lock();
    if s.gen != gen {
        return;
    }
    for (i, r) in rows.into_iter().enumerate() {
        if let (Some(r), Some(slot)) = (r, s.val.rows.get_mut(i)) {
            *slot = r;
        }
    }
    s.val.pending = s.val.pending.saturating_sub(1);
    if s.val.pending == 0 {
        s.val.updated = Some(Utc::now());
    }
    let done = s.val.pending == 0;
    drop(s);
    emit(done);
}

fn start_scan(p: Params) {
    let list = instruments::instruments();
    let gen = {
        let mut s = scan().lock();
        s.gen += 1;
        s.started = Some(Utc::now());
        if s.val.rows.len() != list.len() || s.val.params.as_ref() != Some(&p) {
            s.val.rows = list.iter().map(row_of).collect();
        }
        s.val.params = Some(p.clone());
        s.val.pending = 3;
        s.gen
    };
    emit(false);
    tokio::spawn(async move {
        let today = Utc::now().date_naive();
        let inp = Arc::new(Mutex::new(Inputs::default()));
        // the REER since its average and its z fit (2000 at least, the BIS's series start in 1994)
        let reer_from = add_months(month_of(today), -((p.mean_months + p.z_months) as i32 + 14)).min(NaiveDate::from_ymd_opt(2000, 1, 1).unwrap_or(today)).max(NaiveDate::from_ymd_opt(1994, 1, 1).unwrap_or(today));
        let real_from = add_months(month_of(today), -(p.z_months as i32 + 14)).year().max(REAL_FIRST_YEAR);
        let reer = {
            let (inp, p) = (inp.clone(), p.clone());
            async move {
                let r = bis_reer(reer_from).await;
                let mean = p.mean_months;
                let g = tokio::task::spawn_blocking(move || r.map(|m| m.into_iter().map(|(a, s)| (a, gaps(&s, mean))).collect::<HashMap<_, _>>())).await.unwrap_or_else(|e| Err(e.to_string()));
                let mut i = inp.lock();
                i.reer = Some(g.map_err(|e| log::warn!("[valuation] BIS REER: {e}")));
                fill(gen, &i, &p, today);
            }
        };
        let real = {
            let (inp, p) = (inp.clone(), p.clone());
            async move {
                let r = treasury_real(real_from..=today.year(), today.year(), MIN_DAYS_IN_MONTH).await;
                let mut i = inp.lock();
                i.real = Some(r.map_err(|e| log::warn!("[valuation] US Treasury real yields: {e}")));
                fill(gen, &i, &p, today);
            }
        };
        let cape = {
            let (inp, p) = (inp.clone(), p.clone());
            async move {
                let r = shiller_cape().await;
                let mut i = inp.lock();
                i.cape = Some(r.map_err(|e| log::warn!("[valuation] Shiller: {e}")));
                fill(gen, &i, &p, today);
            }
        };
        futures::join!(reer, real, cape);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }
    /// `n` months from January 2000, value f(i).
    fn months(n: usize, f: impl Fn(usize) -> f64) -> Monthly {
        (0..n).map(|i| (add_months(d(2000, 1, 1), i as i32), f(i))).collect()
    }
    fn p() -> Params {
        Params::default()
    }

    #[test]
    fn parameters_from_the_settings() {
        assert_eq!(Params::from_json(&Value::Null), Params::default());
        let q = Params::from_json(&json!({ "zMonths": 60, "zMinMonths": 100, "zBound": -1, "meanMonths": 5, "reerLagDays": 20, "shillerLagMonths": 3, "treasuryLagDays": 0 }));
        assert_eq!((q.z_months, q.z_min_months, q.z_bound, q.mean_months, q.reer_lag_days, q.shiller_lag_months, q.treasury_lag_days), (60, 60, 2.0, 120, 20, 3, 0), "minimum capped at the window, bad values → defaults");
        assert_eq!(Params::from_json(&json!({ "reerLagDays": 31, "zMonths": "x" })), Params::default());
    }

    #[test]
    fn publication_dates() {
        assert_eq!(reer_known(d(2026, 10, 1), 25), d(2026, 11, 25));
        assert_eq!(reer_known(d(2026, 12, 1), 25), d(2027, 1, 25), "December's REER in late January");
        assert_eq!(month_end_known(d(2026, 2, 1), 1), d(2026, 3, 1));
        assert_eq!(month_end_known(d(2026, 12, 1), 1), d(2027, 1, 1));
        assert_eq!(shiller_known(d(2026, 10, 1), 2), d(2026, 12, 1));
        assert_eq!(shiller_known(d(2026, 11, 1), 2), d(2027, 1, 1));
    }

    #[test]
    fn gap_by_hand() {
        // 120 months at 100, then 110: the mean of the 120 months before it = 100, so a gap of 10 %
        let mut s = months(120, |_| 100.0);
        s.push((d(2010, 1, 1), 110.0));
        let g = gaps(&s, 120);
        assert_eq!(g.first().map(|x| x.0), Some(d(2007, 7, 1)), "from 90 months (¾ of 120) before on");
        let last = g.last().unwrap();
        assert_eq!(last.0, d(2010, 1, 1));
        assert!((last.1 - 10.0).abs() < 1e-12);
        assert_eq!(last.2, 110.0);
        assert!(g[..g.len() - 1].iter().all(|x| x.1.abs() < 1e-12));
        // a missing month: the window is counted in calendar months
        let holes: Monthly = s.iter().copied().filter(|x| x.0.month() != 3).collect();
        let g2 = gaps(&holes, 12);
        assert!(g2.iter().all(|x| x.0.month() != 3));
        assert!(gaps(&s[..5], 12).is_empty(), "too few months for the average");
        // the window is the `mean` months M − mean … M − 1: the month 13 back is out of it
        let w: Monthly = months(14, |i| if i == 0 { 1000.0 } else { 100.0 });
        let g3 = gaps(&w, 12);
        assert_eq!(g3.last().map(|x| (x.0, x.1)), Some((d(2001, 2, 1), 0.0)));
        let jan = g3.iter().find(|x| x.0 == d(2001, 1, 1)).unwrap();
        assert!((jan.1 - (100.0 / 175.0 - 1.0) * 100.0).abs() < 1e-12, "January 2000 is in January 2001's window");
    }

    #[test]
    fn a_pair_is_the_base_gap_minus_the_quote_gap() {
        let b: Vec<Gap> = vec![(d(2026, 9, 1), 5.0, 105.0), (d(2026, 10, 1), 6.0, 106.0)];
        let q: Vec<Gap> = vec![(d(2026, 10, 1), -2.0, 98.0), (d(2026, 11, 1), -3.0, 97.0)];
        let o = fx_obs(&b, Some(&q), 25);
        assert_eq!(o.len(), 1, "only the months both have");
        assert_eq!((o[0].month, o[0].value, o[0].known), (d(2026, 10, 1), 8.0, d(2026, 11, 25)));
        assert_eq!((o[0].detail.base_gap, o[0].detail.quote_gap, o[0].detail.quote_reer), (Some(6.0), Some(-2.0), Some(98.0)));
        let one = fx_obs(&b, None, 25);
        assert_eq!((one.len(), one[1].value, one[1].detail.quote_gap), (2, 6.0, None));
    }

    #[test]
    fn z_and_contrarian_score_by_hand() {
        // 59 months alternating 0 / 2, then 4: z against those 60 months
        let mut xs: Vec<f64> = (0..59).map(|i| if i % 2 == 0 { 0.0 } else { 2.0 }).collect();
        xs.push(4.0);
        let o: Vec<Obs> = xs.iter().enumerate().map(|(i, &v)| Obs { month: add_months(d(2020, 1, 1), i as i32), value: v, known: reer_known(add_months(d(2020, 1, 1), i as i32), 25), detail: Detail::default() }).collect();
        let t = d(2030, 1, 1);
        let r = read_at(&o, t, -1.0, &p()).unwrap();
        let m = xs.iter().sum::<f64>() / 60.0;
        let sd = (xs.iter().map(|x| (x - m).powi(2)).sum::<f64>() / 59.0).sqrt();
        assert_eq!(r.z_months, 60);
        assert!((r.z - (4.0 - m) / sd).abs() < 1e-12 && (r.z_mean - m).abs() < 1e-12 && (r.z_sd - sd).abs() < 1e-12);
        assert_eq!(r.score, (-100.0 * (r.z / 2.0).clamp(-1.0, 1.0)).round() as i32);
        assert!(r.z > 2.0 && r.score == -100 && r.label == "BEARISH", "a dear currency reads bearish: {r:?}");
        // cheap is positive where a high value is cheap
        assert_eq!(read_at(&o, t, 1.0, &p()).unwrap().score, 100);
        assert_eq!(score_of(0.5, 1.0, 2.0), 25);
        assert_eq!(score_of(-0.2, 1.0, 2.0), -10);
        assert_eq!(label(score_of(-0.2, 1.0, 2.0)), "NEUTRAL");
        assert_eq!(label(15), "BULLISH");
        assert_eq!(label(-15), "BEARISH");
        // the window: 120 months at most
        let long: Vec<Obs> = (0..200).map(|i| Obs { month: add_months(d(2000, 1, 1), i), value: (i % 7) as f64, known: add_months(d(2000, 2, 1), i), detail: Detail::default() }).collect();
        let r = read_at(&long, d(2030, 1, 1), 1.0, &p()).unwrap();
        assert_eq!((r.z_months, r.z_first, r.month), (120, add_months(d(2000, 1, 1), 80), add_months(d(2000, 1, 1), 199)));
    }

    #[test]
    fn too_short_or_nothing_known() {
        let o: Vec<Obs> = (0..59).map(|i| Obs { month: add_months(d(2020, 1, 1), i), value: (i % 3) as f64, known: add_months(d(2020, 2, 1), i), detail: Detail::default() }).collect();
        assert_eq!(read_at(&o, d(2030, 1, 1), 1.0, &p()), Err(NoRead::TooShort), "59 months < 60");
        assert!(read_at(&o, d(2030, 1, 1), 1.0, &Params { z_min_months: 59, ..p() }).is_ok());
        assert_eq!(read_at(&o, d(2019, 1, 1), 1.0, &p()), Err(NoRead::Nothing));
        let flat: Vec<Obs> = o.iter().map(|x| Obs { value: 1.0, ..*x }).collect();
        assert_eq!(read_at(&flat, d(2030, 1, 1), 1.0, &Params { z_min_months: 12, ..p() }), Err(NoRead::TooShort), "no spread, no z");
    }

    #[test]
    fn nothing_published_after_the_day_read_is_seen() {
        let reer = months(300, |i| 100.0 + ((i * 7) % 13) as f64 + i as f64 * 0.02);
        let quote = months(300, |i| 95.0 + ((i * 5) % 11) as f64);
        let (gb, gq) = (gaps(&reer, 120), gaps(&quote, 120));
        let obs = fx_obs(&gb, Some(&gq), 25);
        // day read: 24 November 2018: October 2018's REER (public on the 25th) is not seen yet, September's is
        let t = d(2018, 11, 24);
        let before = read(&obs, t, -1.0, &p()).unwrap();
        assert_eq!(before.month, d(2018, 9, 1));
        assert_eq!(read(&obs, d(2018, 11, 25), -1.0, &p()).unwrap().month, d(2018, 10, 1));
        // every value published after t changed (October 2018 on, its REER and the later ones): same read at t
        let cut = d(2018, 10, 1);
        let reer2: Monthly = reer.iter().map(|&(m, v)| (m, if m >= cut { v * 3.0 } else { v })).collect();
        let obs2 = fx_obs(&gaps(&reer2, 120), Some(&gq), 25);
        assert_eq!(read(&obs2, t, -1.0, &p()).unwrap(), before);
        // fewer months (the data stopping at t) give the same read too
        let cut_obs: Vec<Obs> = obs.iter().copied().filter(|o| o.known <= t).collect();
        assert_eq!(read(&cut_obs, t, -1.0, &p()).unwrap(), before);
        assert_ne!(read(&obs2, d(2019, 6, 1), -1.0, &p()).unwrap().measure, read(&obs, d(2019, 6, 1), -1.0, &p()).unwrap().measure);
        // the ERP: Shiller's October is not seen before December 1st, even with the Treasury's October known
        let cape = months(300, |i| 20.0 + (i % 9) as f64);
        let real = months(300, |i| 1.0 + (i % 5) as f64 * 0.1);
        let e = erp_obs(&cape, &real, &p());
        let t = d(2018, 11, 30);
        let r = read(&e, t, 1.0, &p()).unwrap();
        assert_eq!(r.month, d(2018, 9, 1));
        let cape2: Monthly = cape.iter().map(|&(m, v)| (m, if m >= d(2018, 10, 1) { 99.0 } else { v })).collect();
        assert_eq!(read(&erp_obs(&cape2, &real, &p()), t, 1.0, &p()).unwrap(), r);
        // a Treasury month's average: not before the month's end
        let b = real_obs(&real, 1);
        assert_eq!(read(&b, d(2018, 10, 31), 1.0, &p()).unwrap().month, d(2018, 9, 1));
        assert_eq!(read(&b, d(2018, 11, 1), 1.0, &p()).unwrap().month, d(2018, 10, 1));
    }

    #[test]
    fn a_month_ago_is_read_the_same_way() {
        let o = real_obs(&months(200, |i| ((i * 3) % 17) as f64 / 4.0), 1);
        let t = d(2015, 6, 15);
        let r = read(&o, t, 1.0, &p()).unwrap();
        assert_eq!(r.month_ago, Some(read_at(&o, d(2015, 5, 15), 1.0, &p()).unwrap().score));
    }

    #[test]
    fn equity_risk_premium_by_hand() {
        let cape = vec![(d(2026, 9, 1), 40.0), (d(2026, 10, 1), 25.0), (d(2026, 11, 1), -1.0)];
        let real = vec![(d(2026, 10, 1), 1.8), (d(2026, 11, 1), 1.7)];
        let e = erp_obs(&cape, &real, &p());
        assert_eq!(e.len(), 1, "a month needs both, and a positive CAPE");
        assert!((e[0].value - (4.0 - 1.8)).abs() < 1e-12);
        assert_eq!(e[0].known, d(2026, 12, 1), "the later of Shiller's (Dec 1st) and the Treasury's (Nov 1st)");
        assert_eq!((e[0].detail.cape, e[0].detail.earnings_yield, e[0].detail.real_yield), (Some(25.0), Some(4.0), Some(1.8)));
        // a longer Treasury lag can be the later one
        let e = erp_obs(&cape, &real, &Params { shiller_lag_months: 1, treasury_lag_days: 5, ..p() });
        assert_eq!(e[0].known, d(2026, 11, 5));
    }

    #[test]
    fn month_averages_need_enough_days() {
        let mut daily: Vec<(NaiveDate, f64)> = (1..=20).map(|i| (d(2026, 10, i), if i <= 10 { 1.0 } else { 2.0 })).collect();
        daily.extend((1..=5).map(|i| (d(2026, 11, i), 9.0)));
        daily.push((d(2026, 10, 21), f64::NAN));
        let m = month_averages(&daily, 10);
        assert_eq!(m, vec![(d(2026, 10, 1), 1.5)]);
        assert_eq!(month_averages(&daily, 5).len(), 2);
    }

    #[test]
    fn bis_csv() {
        let body = b"FREQ,EER_TYPE,EER_BASKET,REF_AREA,TIME_PERIOD,OBS_VALUE\nM,R,B,CN,2000-02,75.89\nM,R,B,CN,2000-01,73.94\nM,N,B,CN,2000-01,50\nM,R,B,XM,2026-10,101.82\nM,R,B,XM,2026-11,NaN\n";
        let m = parse_reer(body);
        assert_eq!(m["CN"], vec![(d(2000, 1, 1), 73.94), (d(2000, 2, 1), 75.89)], "sorted, the nominal rate left out");
        assert_eq!(m["XM"], vec![(d(2026, 10, 1), 101.82)]);
        assert!(parse_reer(b"<html>").is_empty());
    }

    #[test]
    fn treasury_real_csv() {
        let new = b"Date,\"5 YR\",\"7 YR\",\"10 YR\",\"20 YR\",\"30 YR\"\n12/08/2026,2.72,2.79,2.88,3.11,3.24\n12/07/2026,2.73,2.80,2.89,3.12,\n";
        let k = parse_real(new);
        assert_eq!(k.len(), 2);
        assert_eq!(k[0], (d(2026, 12, 7), [Some(2.73), Some(2.89), None]));
        assert_eq!(k[1].1, [Some(2.72), Some(2.88), Some(3.24)]);
        let old = b"Date,\"5 YR\",\"7 YR\",\"10 YR\"\n12/31/2003,1.22,1.62,2.00\n";
        assert_eq!(parse_real(old), vec![(d(2003, 12, 31), [Some(1.22), Some(2.0), None])], "no 30-year before 2010");
        assert!(parse_real(b"<html>").is_empty());
    }

    #[test]
    fn shiller_link_and_sheet() {
        let html = r#"<li>File is ie_data.xls below:</li><a href="//img1.wsimg.com/blobby/go/e5e7/downloads/0d05/ie_data.xls?ver=1796408277969" target="_blank">"#;
        assert_eq!(find_xls_link(html).as_deref(), Some("https://img1.wsimg.com/blobby/go/e5e7/downloads/0d05/ie_data.xls?ver=1796408277969"));
        assert_eq!(find_xls_link("<a href=\"/other.xls\">"), None);
        assert_eq!(shiller_month(2026.1), Some(d(2026, 10, 1)), "2026.1 is October");
        assert_eq!(shiller_month(2026.01), Some(d(2026, 1, 1)));
        assert_eq!(shiller_month(1871.12), Some(d(1871, 12, 1)));
        assert_eq!(shiller_month(2026.13), None);
        let s = |x: &str| Data::String(x.into());
        let rows = vec![
            vec![s("Stock Market Data"), Data::Empty, Data::Empty],
            vec![Data::Empty, s("P/E10 or"), Data::Empty],
            vec![s("Date"), s("P"), s("CAPE"), s("TR CAPE")],
            vec![Data::Float(1871.01), Data::Float(4.44), s("NA"), s("NA")],
            vec![Data::Float(2026.09), Data::Float(7669.4), Data::Float(40.34), Data::Float(43.0)],
            vec![Data::Float(2026.1), Data::Float(7726.7), Data::Float(40.27), Data::Float(42.9)],
            vec![Data::Empty, s("Dec price is Dec 3rd close")],
            vec![Data::Float(2020.06), Data::Float(3104.0), Data::Float(28.8)],
        ];
        assert_eq!(shiller_rows(&rows), Ok(vec![(d(2026, 9, 1), 40.34), (d(2026, 10, 1), 40.27)]), "the CAPE column by name, stops at the notes");
        assert!(shiller_rows(&rows[3..]).is_err(), "no header");
        assert!(parse_shiller(b"not a workbook").is_err());
    }

    #[test]
    fn what_each_instrument_reads() {
        let by = |s: &str| kind_of(instruments::instruments().iter().find(|i| i.symbol == s).unwrap());
        assert_eq!(by("EURUSD"), Kind::Pair("XM", "US"));
        assert_eq!(by("USDCNH"), Kind::Pair("US", "CN"), "CNH reads China's REER");
        assert_eq!(by("SPX"), Kind::Erp);
        assert_eq!(by("DXY"), Kind::Ccy("US"));
        assert_eq!(by("NDX"), Kind::Out(NOT_AVAILABLE));
        assert_eq!(by("VIX"), Kind::Out(NOT_APPLICABLE));
        assert_eq!(by("US10Y"), Kind::Real(1));
        assert_eq!(by("US30Y"), Kind::Real(2));
        assert_eq!(by("US13W"), Kind::Out(NOT_APPLICABLE));
        assert_eq!((by("EURUSD").sign(), by("SPX").sign(), by("US5Y").sign()), (-1.0, 1.0, 1.0));
        // every currency of the terminal's pairs has a BIS area
        for i in instruments::instruments().iter().filter(|i| i.category == Category::Forex) {
            assert!(matches!(kind_of(i), Kind::Pair(..)), "{}", i.symbol);
        }
        for i in instruments::instruments() {
            match i.category {
                Category::Commodity | Category::Crypto => assert_eq!(kind_of(i), Kind::Out(NOT_APPLICABLE)),
                Category::Stock => assert_eq!(kind_of(i), Kind::Out(NOT_AVAILABLE)),
                _ => {}
            }
        }
    }

    #[test]
    fn rows_wait_for_their_sources() {
        let ins = |s: &str| instruments::instruments().iter().find(|i| i.symbol == s).unwrap();
        let mut inp = Inputs::default();
        let t = d(2026, 12, 9);
        assert!(row_from(ins("EURUSD"), &inp, &p(), t).is_none(), "the BIS not in yet");
        assert_eq!(row_from(ins("VIX"), &inp, &p(), t).unwrap().error, NOT_APPLICABLE);
        inp.reer = Some(Err(()));
        inp.real = Some(Ok([vec![], months(300, |i| (i % 7) as f64), vec![]]));
        assert_eq!(row_from(ins("EURUSD"), &inp, &p(), t).unwrap().error, E_BIS);
        assert!(row_from(ins("SPX"), &inp, &p(), t).is_none(), "Shiller not in yet");
        assert_eq!(row_from(ins("US5Y"), &inp, &p(), t).unwrap().error, E_NOTHING);
        let r = row_from(ins("US10Y"), &inp, &p(), t).unwrap();
        assert!(r.read.is_some() && r.kind == "REAL", "{r:?}");
        inp.cape = Some(Err(()));
        assert_eq!(row_from(ins("SPX"), &inp, &p(), t).unwrap().error, E_SHILLER);
        let mut g = HashMap::new();
        g.insert("US".to_string(), gaps(&months(300, |i| 100.0 + (i % 11) as f64), 120));
        inp.reer = Some(Ok(g));
        assert_eq!(row_from(ins("EURUSD"), &inp, &p(), t).unwrap().error, E_NO_REER);
        let dxy = row_from(ins("DXY"), &inp, &p(), t).unwrap();
        assert!(dxy.read.is_some() && dxy.legs == ["USD"]);
    }
}
