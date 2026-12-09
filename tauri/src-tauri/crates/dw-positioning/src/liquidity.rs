//! Liquidity bias (a widget of the Bias category): how abundant global liquidity is, from financial conditions, the
//! high-yield spread and the Fed, ECB and BoJ balance sheets, and which instruments that favours.
//!
//! COMPONENTS (each a value known at a time t, from what was public at t only):
//!   NFCI     mean of the Chicago Fed NFCI's credit and leverage sub-indexes (FRED NFCICREDIT, NFCILEVERAGE), not the
//!            full NFCI: its "risk" sub-index overlaps the risk regime's VIX. Higher = tighter → orientation −1. Weekly,
//!            the week ending Friday, published the next Wednesday 08:30 New York: counted from that Wednesday 13:30 UTC.
//!            FRED revises the whole history every week: the revised history is used as it is (a small look-back bias
//!            that cannot be avoided with FRED's data).
//!   HY       ICE BofA US high-yield option-adjusted spread (FRED BAMLH0A0HYM2), %, daily: a day's value counts from
//!            the next day 17:00 UTC. Higher = tighter → −1. FRED serves only about 3 years of it: each read is merged
//!            into a local ledger (data/macro/liquidity-hy.json) so the history grows. It partly overlaps the risk
//!            regime's "credit" component.
//!   BALANCE  % change over `changeWeeks` (13) of SUM = Fed + ECB × EURUSD + BoJ × 1e8 / USDJPY, in dollars, each term
//!            the latest value public at that time: Fed total assets (FRED WALCL, USD millions, Wednesday level, public
//!            Thursday 16:30 New York → counted from Friday 00:00 UTC); Eurosystem total assets (ECB ILM weekly, EUR
//!            millions, week reference Friday, published Tuesday → counted from Wednesday 00:00 UTC); Bank of Japan total
//!            assets (BoJ BS01 MABJMTA, monthly, 100 million yen, month-end level → counted from 5 days after the
//!            month's end); ECB reference rates (USD and JPY per EUR, a day's rate counted from the next day 00:00 UTC),
//!            USDJPY = JPY per EUR / USD per EUR. Also computed at constant exchange rates (the rates known at the read's
//!            time for every term): `balanceFx` "usd" (default) or "constant" picks which one enters the score; the
//!            dollar change is mostly the exchange rates'. Higher = more abundant → +1. A bank that cannot be read
//!            (the Fed without a FRED key) is left out of the sum, and the component is flagged PARTIAL.
//!   BASIS    EUR/USD and USD/JPY 3-month cross-currency basis: no free source, listed "Not available (no free source)".
//! A value counts at t only if the period it measures is recent enough (days): NFCI 21, HY 10, Fed 21, ECB 21, BoJ 70,
//! exchange rates 10; otherwise the component has no value at t.
//!
//! READ at time t (now, and the same read 4 weeks earlier):
//!   GRID     t, t − 7 days, t − 14 days … : `windowWeeks` (156) weekly points ending at t.
//!   Z        (value at t − mean) / sample standard deviation of the component's values at the grid points (those it
//!            has, at least `minWeeks`, 78 = 1.5 years; else the component is unavailable). ORIENTED Z = orientation × Z
//!            (+ = abundant liquidity).
//!   L        mean of the available components' oriented Z (a missing component is left out and named); no read with
//!            fewer than `minComponents` (2) available ("Too few…": the balance sheets alone, without a FRED key).
//!   SCORE    round(100 × clamp(L / `zBound`, ±1)), zBound 1.5: ABUNDANT ≥ 15, TIGHT ≤ −15, else NEUTRAL.
//!   4W       the same score read at t − 28 days.
//! PER INSTRUMENT: score = round(clamp(SCORE × sensitivity, ±100)), BULLISH ≥ 15, BEARISH ≤ −15. Sensitivity
//! (`sensitivity` in the settings): a symbol's own entry first ("VIX" −1, "XAUUSD" gold 0.3, "XAGUSD" silver 0.5),
//! then DXY = the USD's currency entry, a pair = base currency's − quote currency's (USD −1, JPY −0.5, CHF −0.5,
//! EUR 0, GBP 0.25, AUD 0.75, NZD 0.75, CAD 0.5, NOK 0.5, SEK 0.5, MXN 0.75, ZAR 0.75, BRL 0.75, others 0), else the
//! category's (Indices 1, Stocks 1, Crypto 1, Commodities 0.5, Bonds 0). A category at 0 reads "Not applicable"; a
//! symbol or a pair at 0 reads 0 (NEUTRAL).
//!
//! Parameters (settings key `bias.liquidity.params`, defaults): {"windowWeeks": 156, "minWeeks": 78, "zBound": 1.5,
//! "changeWeeks": 13, "balanceFx": "usd", "minComponents": 2, "sensitivity": {"categories": {…}, "symbols": {…}, "currencies": {…}}}
//! (a sensitivity entry given replaces the default's, −2 … 2).
use chrono::{DateTime, Datelike, Duration, NaiveDate, TimeZone, Utc, Weekday};
use dw_core::{net, paths, settings};
use dw_market::instruments::{self, Category, Instrument};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::OnceLock;

pub const SETTINGS_KEY: &str = "bias.liquidity.params";
const FRESH_SECS: i64 = 3600;

// the fixed English sentences the interface translates (context "bias")
pub const NEEDS_FRED_KEY: &str = "Needs a FRED key (Sources).";
const FRED_OFF: &str = "FRED is switched off (Sources).";
const FRED_FAILED: &str = "FRED could not be read.";
const ECB_SHEET_FAILED: &str = "The ECB balance sheet could not be read.";
const ECB_FX_FAILED: &str = "The ECB exchange rates could not be read.";
const BOJ_FAILED: &str = "The Bank of Japan balance sheet could not be read.";
const NO_SHEET: &str = "No central bank balance sheet could be read.";
pub const NO_SOURCE: &str = "Not available (no free source)";
const NO_RECENT: &str = "No recent value.";
const TOO_SHORT: &str = "Too few weeks of history.";
const FLAT: &str = "No spread in its history.";
pub const NOT_APPLICABLE: &str = "Not applicable";
const NO_COMPONENT: &str = "No liquidity component is available.";
const TOO_FEW: &str = "Too few liquidity components for a read (a FRED key adds three).";

// how old (days) the period a value measures may be at the time it is used
const AGE_NFCI: i64 = 21;
const AGE_HY: i64 = 10;
const AGE_FED: i64 = 21;
const AGE_ECB: i64 = 21;
const AGE_BOJ: i64 = 70;
const AGE_FX: i64 = 10;

// ------------------------------------------------------------------------------------------------ parameters
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sensitivity {
    /// By category name ("Indices", "Stocks", "Crypto", "Commodities", "Bonds").
    pub categories: BTreeMap<String, f64>,
    /// By terminal symbol (first).
    pub symbols: BTreeMap<String, f64>,
    /// By currency: a pair reads base − quote, DXY the USD's.
    pub currencies: BTreeMap<String, f64>,
}
impl Default for Sensitivity {
    fn default() -> Self {
        let m = |v: &[(&str, f64)]| v.iter().map(|(k, x)| (k.to_string(), *x)).collect::<BTreeMap<_, _>>();
        Sensitivity {
            categories: m(&[("Indices", 1.0), ("Stocks", 1.0), ("Crypto", 1.0), ("Commodities", 0.5), ("Bonds", 0.0)]),
            symbols: m(&[("VIX", -1.0), ("XAUUSD", 0.3), ("XAGUSD", 0.5)]),
            currencies: m(&[
                ("USD", -1.0), ("JPY", -0.5), ("CHF", -0.5), ("EUR", 0.0), ("GBP", 0.25), ("AUD", 0.75), ("NZD", 0.75), ("CAD", 0.5),
                ("NOK", 0.5), ("SEK", 0.5), ("MXN", 0.75), ("ZAR", 0.75), ("BRL", 0.75),
            ]),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Params {
    pub window_weeks: usize,
    pub min_weeks: usize,
    pub z_bound: f64,
    pub change_weeks: usize,
    /// "usd" (the dollar sum's change) | "constant" (at the exchange rates known at the read's time)
    pub balance_fx: String,
    pub sensitivity: Sensitivity,
    /// the components a read needs at least (one alone, such as the balance sheets without a FRED key, says too little)
    pub min_components: usize,
}
impl Default for Params {
    fn default() -> Self {
        Params { window_weeks: 156, min_weeks: 78, z_bound: 1.5, change_weeks: 13, balance_fx: "usd".into(), sensitivity: Sensitivity::default(), min_components: 2 }
    }
}
impl Params {
    /// From the settings' JSON: each field checked, the default where it is missing or out of range.
    pub fn from_json(v: &Value) -> Params {
        let d = Params::default();
        let num = |k: &str, lo: f64, hi: f64| v[k].as_f64().filter(|x| x.is_finite() && *x >= lo && *x <= hi);
        let window_weeks = num("windowWeeks", 26.0, 520.0).map(|x| x as usize).unwrap_or(d.window_weeks);
        let min_weeks = num("minWeeks", 13.0, 520.0).map(|x| x as usize).unwrap_or(d.min_weeks).min(window_weeks);
        let mut sensitivity = d.sensitivity.clone();
        let merge = |into: &mut BTreeMap<String, f64>, o: &Value, upper: bool| {
            if let Some(o) = o.as_object() {
                for (k, x) in o {
                    if let Some(x) = x.as_f64().filter(|x| x.is_finite() && (-2.0..=2.0).contains(x)) {
                        into.insert(if upper { k.trim().to_uppercase() } else { k.trim().to_string() }, x);
                    }
                }
            }
        };
        let s = &v["sensitivity"];
        merge(&mut sensitivity.categories, &s["categories"], false);
        merge(&mut sensitivity.symbols, &s["symbols"], true);
        merge(&mut sensitivity.currencies, &s["currencies"], true);
        Params {
            window_weeks,
            min_weeks,
            z_bound: num("zBound", 0.1, 10.0).unwrap_or(d.z_bound),
            change_weeks: num("changeWeeks", 1.0, 52.0).map(|x| x as usize).unwrap_or(d.change_weeks),
            balance_fx: v["balanceFx"].as_str().filter(|x| ["usd", "constant"].contains(x)).map(str::to_string).unwrap_or(d.balance_fx),
            sensitivity,
            min_components: num("minComponents", 1.0, 3.0).map(|x| x as usize).unwrap_or(d.min_components),
        }
    }
    fn constant_fx(&self) -> bool {
        self.balance_fx == "constant"
    }
    /// How far back the sources are read: the window, the change, the 4-week-ago read and a margin.
    pub fn history_days(&self) -> i64 {
        (self.window_weeks + self.change_weeks + 4 + 6) as i64 * 7 + 40
    }
}
pub fn params() -> Params {
    Params::from_json(&settings::value(SETTINGS_KEY).unwrap_or(Value::Null))
}

// ------------------------------------------------------------------------------------------------ observations
/// A value, the period it measures (`of`) and the time it became public.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Obs {
    pub of: NaiveDate,
    pub public: DateTime<Utc>,
    pub value: f64,
}

fn utc(d: NaiveDate, h: u32, m: u32) -> DateTime<Utc> {
    Utc.from_utc_datetime(&d.and_hms_opt(h, m, 0).unwrap_or_default())
}
/// The first `wd` strictly after `d`.
fn next_weekday(d: NaiveDate, wd: Weekday) -> NaiveDate {
    let k = (wd.num_days_from_monday() as i64 - d.weekday().num_days_from_monday() as i64).rem_euclid(7);
    d + Duration::days(if k == 0 { 7 } else { k })
}
/// NFCI week ending Friday → the next Wednesday 13:30 UTC (08:30 New York).
pub fn nfci_public(of: NaiveDate) -> DateTime<Utc> {
    utc(next_weekday(of, Weekday::Wed), 13, 30)
}
/// A high-yield spread day → the next day 17:00 UTC.
pub fn hy_public(of: NaiveDate) -> DateTime<Utc> {
    utc(of + Duration::days(1), 17, 0)
}
/// The Fed's Wednesday level (H.4.1, Thursday 16:30 New York) → the Friday 00:00 UTC.
pub fn fed_public(of: NaiveDate) -> DateTime<Utc> {
    utc(next_weekday(of, Weekday::Fri), 0, 0)
}
/// The Eurosystem's week (reference Friday, published Tuesday) → the Wednesday after the Friday, 00:00 UTC.
pub fn ecb_public(of: NaiveDate) -> DateTime<Utc> {
    utc(next_weekday(of, Weekday::Wed), 0, 0)
}
/// The BoJ's month-end level → 5 days after the month's end, 00:00 UTC.
pub fn boj_public(month_end: NaiveDate) -> DateTime<Utc> {
    utc(month_end + Duration::days(5), 0, 0)
}
/// An ECB reference rate (16:00 CET) → the next day 00:00 UTC.
pub fn fx_public(of: NaiveDate) -> DateTime<Utc> {
    utc(of + Duration::days(1), 0, 0)
}

/// Finite values, ordered by publication.
fn sorted(mut v: Vec<Obs>) -> Vec<Obs> {
    v.retain(|o| o.value.is_finite());
    v.sort_by_key(|o| (o.public, o.of));
    v.dedup_by_key(|o| o.of);
    v
}
/// The latest value public at `t`, if the period it measures is at most `max_age` days old then.
pub fn known(v: &[Obs], t: DateTime<Utc>, max_age: i64) -> Option<Obs> {
    let i = v.partition_point(|o| o.public <= t);
    let o = *v.get(i.checked_sub(1)?)?;
    ((t.date_naive() - o.of).num_days() <= max_age).then_some(o)
}

/// FRED's [date, value] points as observations with a publication rule.
pub fn fred_obs(points: &[(String, f64)], public: fn(NaiveDate) -> DateTime<Utc>) -> Vec<Obs> {
    sorted(points.iter().filter_map(|(d, v)| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok().map(|of| Obs { of, public: public(of), value: *v })).collect())
}
fn pairs_obs(points: &[(NaiveDate, f64)], public: fn(NaiveDate) -> DateTime<Utc>) -> Vec<Obs> {
    sorted(points.iter().map(|(of, v)| Obs { of: *of, public: public(*of), value: *v }).collect())
}
/// The NFCI's credit and leverage sub-indexes averaged, for the weeks both have; public when both are.
pub fn combine_nfci(credit: &[Obs], leverage: &[Obs]) -> Vec<Obs> {
    let lev: BTreeMap<NaiveDate, Obs> = leverage.iter().map(|o| (o.of, *o)).collect();
    sorted(credit.iter().filter_map(|c| lev.get(&c.of).map(|l| Obs { of: c.of, public: c.public.max(l.public), value: (c.value + l.value) / 2.0 })).collect())
}

/// A small CSV reader (quoted fields allowed).
fn csv_rows(body: &[u8]) -> Vec<Vec<String>> {
    let text = String::from_utf8_lossy(body);
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|line| {
            let mut out = vec![];
            let mut cur = String::new();
            let mut quoted = false;
            let mut chars = line.chars().peekable();
            while let Some(c) = chars.next() {
                match c {
                    '"' if quoted && chars.peek() == Some(&'"') => {
                        cur.push('"');
                        chars.next();
                    }
                    '"' => quoted = !quoted,
                    ',' if !quoted => out.push(std::mem::take(&mut cur)),
                    _ => cur.push(c),
                }
            }
            out.push(cur);
            out
        })
        .collect()
}
fn col(h: &[String], name: &str) -> Option<usize> {
    h.iter().position(|x| x.trim() == name)
}

/// The ECB's weekly Eurosystem balance sheet (csvdata, TIME_PERIOD "2026-W49"): EUR millions, dated the week's Friday.
pub fn parse_ecb_sheet(body: &[u8]) -> Vec<Obs> {
    let rows = csv_rows(body);
    let Some(h) = rows.first() else { return vec![] };
    let (Some(it), Some(iv)) = (col(h, "TIME_PERIOD"), col(h, "OBS_VALUE")) else { return vec![] };
    sorted(
        rows[1..]
            .iter()
            .filter_map(|r| {
                let (y, w) = r.get(it)?.split_once("-W")?;
                let of = NaiveDate::from_isoywd_opt(y.parse().ok()?, w.parse().ok()?, Weekday::Fri)?;
                Some(Obs { of, public: ecb_public(of), value: r.get(iv)?.parse().ok()? })
            })
            .collect(),
    )
}

/// The ECB reference rates (csvdata, CURRENCY USD / JPY against EUR): (USD per EUR, JPY per EUR).
pub fn parse_ecb_fx(body: &[u8]) -> (Vec<Obs>, Vec<Obs>) {
    let rows = csv_rows(body);
    let Some(h) = rows.first() else { return (vec![], vec![]) };
    let (Some(ic), Some(it), Some(iv)) = (col(h, "CURRENCY"), col(h, "TIME_PERIOD"), col(h, "OBS_VALUE")) else { return (vec![], vec![]) };
    let (mut usd, mut jpy) = (vec![], vec![]);
    for r in &rows[1..] {
        let (Some(c), Some(d), Some(v)) = (r.get(ic), r.get(it), r.get(iv)) else { continue };
        let (Ok(of), Ok(value)) = (NaiveDate::parse_from_str(d, "%Y-%m-%d"), v.parse::<f64>()) else { continue };
        if value <= 0.0 {
            continue;
        }
        let o = Obs { of, public: fx_public(of), value };
        match c.as_str() {
            "USD" => usd.push(o),
            "JPY" => jpy.push(o),
            _ => {}
        }
    }
    (sorted(usd), sorted(jpy))
}

/// The BoJ's monthly total assets (getDataCode JSON): 100 million yen, dated the month's end.
pub fn parse_boj(body: &[u8]) -> Vec<Obs> {
    let v: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let s = &v["RESULTSET"][0]["VALUES"];
    let (Some(ds), Some(vs)) = (s["SURVEY_DATES"].as_array(), s["VALUES"].as_array()) else { return vec![] };
    sorted(
        ds.iter()
            .zip(vs.iter())
            .filter_map(|(d, x)| {
                let ym = d.as_i64().or_else(|| d.as_str()?.parse().ok())?;
                let (y, m) = ((ym / 100) as i32, (ym % 100) as u32);
                let first_next = if m == 12 { NaiveDate::from_ymd_opt(y + 1, 1, 1) } else { NaiveDate::from_ymd_opt(y, m + 1, 1) }?;
                let end = first_next - Duration::days(1);
                Some(Obs { of: end, public: boj_public(end), value: x.as_f64()? })
            })
            .collect(),
    )
}

/// The high-yield ledger merged with a new read: a day read again takes the new value (FRED's revisions).
pub fn merge_points(old: &[(NaiveDate, f64)], new: &[(NaiveDate, f64)]) -> Vec<(NaiveDate, f64)> {
    let mut m: BTreeMap<NaiveDate, f64> = old.iter().copied().filter(|x| x.1.is_finite()).collect();
    m.extend(new.iter().copied().filter(|x| x.1.is_finite()));
    m.into_iter().collect()
}

// ------------------------------------------------------------------------------------------------ the calculation
/// One source as read: its observations, or the fixed sentence saying why there are none.
#[derive(Clone, Debug, Default)]
pub struct Src {
    pub obs: Vec<Obs>,
    pub error: String,
}
impl Src {
    pub fn ok(obs: Vec<Obs>) -> Src {
        Src { obs, error: String::new() }
    }
    pub fn err(e: &str) -> Src {
        Src { obs: vec![], error: e.into() }
    }
    fn usable(&self) -> bool {
        !self.obs.is_empty()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Inputs {
    /// Credit and leverage already averaged.
    pub nfci: Src,
    pub hy: Src,
    pub fed: Src,
    pub ecb: Src,
    pub boj: Src,
    /// USD per EUR, JPY per EUR.
    pub eurusd: Src,
    pub eurjpy: Src,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Nfci,
    Hy,
    Balance,
}
impl Kind {
    fn id(self) -> &'static str {
        match self {
            Kind::Nfci => "nfci",
            Kind::Hy => "hy",
            Kind::Balance => "balance",
        }
    }
    fn orientation(self) -> f64 {
        if self == Kind::Balance { 1.0 } else { -1.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Bank {
    Fed,
    Ecb,
    Boj,
}
impl Bank {
    fn name(self) -> &'static str {
        match self {
            Bank::Fed => "Fed",
            Bank::Ecb => "ECB",
            Bank::Boj => "BoJ",
        }
    }
}
const BANKS: [Bank; 3] = [Bank::Fed, Bank::Ecb, Bank::Boj];

/// Whether a bank can enter the sum, else the sentence saying why not.
fn bank_status(inp: &Inputs, b: Bank) -> Result<(), String> {
    let fx = |need_jpy: bool| -> Result<(), String> {
        if !inp.eurusd.usable() || (need_jpy && !inp.eurjpy.usable()) {
            Err(ECB_FX_FAILED.into())
        } else {
            Ok(())
        }
    };
    let own = |s: &Src, dflt: &str| if s.usable() { Ok(()) } else { Err(if s.error.is_empty() { dflt.to_string() } else { s.error.clone() }) };
    match b {
        Bank::Fed => own(&inp.fed, FRED_FAILED),
        Bank::Ecb => own(&inp.ecb, ECB_SHEET_FAILED).and_then(|_| fx(false)),
        Bank::Boj => own(&inp.boj, BOJ_FAILED).and_then(|_| fx(true)),
    }
}

/// The exchange rates known at `t`: (USD per EUR, USD per JPY's inverse = JPY per USD).
pub fn rates_at(inp: &Inputs, t: DateTime<Utc>) -> (Option<Obs>, Option<f64>) {
    let eu = known(&inp.eurusd.obs, t, AGE_FX);
    let ej = known(&inp.eurjpy.obs, t, AGE_FX);
    let usdjpy = match (eu, ej) {
        (Some(a), Some(b)) if a.value > 0.0 => Some(b.value / a.value),
        _ => None,
    };
    (eu, usdjpy)
}

/// One bank's assets known at `s`, in USD millions, converted at the rates known at `fx_at`; with its own observation.
pub fn bank_usd(inp: &Inputs, b: Bank, s: DateTime<Utc>, fx_at: DateTime<Utc>) -> Option<(f64, Obs)> {
    match b {
        Bank::Fed => known(&inp.fed.obs, s, AGE_FED).map(|o| (o.value, o)),
        Bank::Ecb => {
            let o = known(&inp.ecb.obs, s, AGE_ECB)?;
            Some((o.value * rates_at(inp, fx_at).0?.value, o))
        }
        Bank::Boj => {
            let o = known(&inp.boj.obs, s, AGE_BOJ)?;
            // 100 million yen × 1e8 / (yen per dollar) = dollars; / 1e6 = millions
            Some((o.value * 100.0 / rates_at(inp, fx_at).1?, o))
        }
    }
}

/// SUM of the banks in `banks` at `s` (USD millions); None if one of them has no value then.
pub fn sum_at(inp: &Inputs, banks: &[Bank], s: DateTime<Utc>, fx_at: DateTime<Utc>) -> Option<f64> {
    if banks.is_empty() {
        return None;
    }
    banks.iter().map(|b| bank_usd(inp, *b, s, fx_at).map(|x| x.0)).sum()
}

/// The sum's % change over `weeks` ending at `s`; rates at each end's own time, or all at `constant` when given.
pub fn balance_change(inp: &Inputs, banks: &[Bank], s: DateTime<Utc>, weeks: usize, constant: Option<DateTime<Utc>>) -> Option<f64> {
    let b = s - Duration::weeks(weeks as i64);
    let now = sum_at(inp, banks, s, constant.unwrap_or(s))?;
    let then = sum_at(inp, banks, b, constant.unwrap_or(b))?;
    (then > 0.0).then(|| (now / then - 1.0) * 100.0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Z {
    pub z: f64,
    pub weeks: usize,
    pub mean: f64,
    pub sd: f64,
}
/// z of `vals[0]` (the value at t) against the values present in `vals` (t, t − 1 week …), sample sd.
pub fn zscore(vals: &[Option<f64>], min: usize) -> Result<Z, &'static str> {
    let Some(Some(x)) = vals.first().copied() else { return Err(NO_RECENT) };
    let w: Vec<f64> = vals.iter().flatten().copied().collect();
    if w.len() < min.max(2) {
        return Err(TOO_SHORT);
    }
    let n = w.len() as f64;
    let mean = w.iter().sum::<f64>() / n;
    let sd = (w.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.0)).sqrt();
    if sd.is_nan() || sd <= 1e-12 {
        return Err(FLAT);
    }
    Ok(Z { z: (x - mean) / sd, weeks: w.len(), mean, sd })
}

/// What the read works with: the inputs, the parameters and the banks in the sum.
pub struct Ctx<'a> {
    pub inp: &'a Inputs,
    pub p: &'a Params,
    pub banks: Vec<Bank>,
}
impl<'a> Ctx<'a> {
    pub fn new(inp: &'a Inputs, p: &'a Params) -> Ctx<'a> {
        Ctx { inp, p, banks: BANKS.iter().copied().filter(|b| bank_status(inp, *b).is_ok()).collect() }
    }
    /// The component's value at grid point `s` of the read at `t` (constant rates: those known at `t`).
    pub fn value(&self, k: Kind, s: DateTime<Utc>, t: DateTime<Utc>) -> Option<f64> {
        match k {
            Kind::Nfci => known(&self.inp.nfci.obs, s, AGE_NFCI).map(|o| o.value),
            Kind::Hy => known(&self.inp.hy.obs, s, AGE_HY).map(|o| o.value),
            Kind::Balance => balance_change(self.inp, &self.banks, s, self.p.change_weeks, self.p.constant_fx().then_some(t)),
        }
    }
    fn source_error(&self, k: Kind) -> Option<String> {
        let e = |s: &Src| (!s.usable()).then(|| if s.error.is_empty() { FRED_FAILED.to_string() } else { s.error.clone() });
        match k {
            Kind::Nfci => e(&self.inp.nfci),
            Kind::Hy => e(&self.inp.hy),
            Kind::Balance => self.banks.is_empty().then(|| NO_SHEET.to_string()),
        }
    }
    /// The component's z read at `t` (only what was public at `t`).
    pub fn read(&self, k: Kind, t: DateTime<Utc>) -> Result<Z, String> {
        if let Some(e) = self.source_error(k) {
            return Err(e);
        }
        let vals: Vec<Option<f64>> = (0..self.p.window_weeks).map(|i| self.value(k, t - Duration::weeks(i as i64), t)).collect();
        zscore(&vals, self.p.min_weeks).map_err(str::to_string)
    }
    /// L and the global score at `t`, with each component's oriented z (None when unavailable).
    pub fn global(&self, t: DateTime<Utc>) -> GlobalAt {
        let reads: Vec<(Kind, Result<Z, String>)> = [Kind::Nfci, Kind::Hy, Kind::Balance].into_iter().map(|k| (k, self.read(k, t))).collect();
        let oz: Vec<f64> = reads.iter().filter_map(|(k, r)| r.as_ref().ok().map(|z| k.orientation() * z.z)).collect();
        if oz.is_empty() || oz.len() < self.p.min_components {
            return (None, None, reads);
        }
        let l = oz.iter().sum::<f64>() / oz.len() as f64;
        (Some(l), Some(global_score(l, self.p.z_bound)), reads)
    }
}

/// L, the score, and each component's read.
pub type GlobalAt = (Option<f64>, Option<i32>, Vec<(Kind, Result<Z, String>)>);

pub fn global_score(l: f64, bound: f64) -> i32 {
    (100.0 * (l / bound).clamp(-1.0, 1.0)).round() as i32
}
pub fn global_label(score: i32) -> &'static str {
    if score >= 15 {
        "ABUNDANT"
    } else if score <= -15 {
        "TIGHT"
    } else {
        "NEUTRAL"
    }
}
pub fn label(score: i32) -> &'static str {
    if score >= 15 {
        "BULLISH"
    } else if score <= -15 {
        "BEARISH"
    } else {
        "NEUTRAL"
    }
}

// ------------------------------------------------------------------------------------------------ what is shown
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BankOut {
    /// "Fed" | "ECB" | "BoJ"
    pub bank: String,
    pub included: bool,
    /// English, context "bias"; why it is left out.
    pub error: String,
    /// In its own unit: USD millions, EUR millions, 100 million yen.
    pub native: Option<f64>,
    pub usd_bn: Option<f64>,
    pub as_of: Option<NaiveDate>,
    pub public_from: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Component {
    /// "nfci" | "hy" | "balance" | "basis"
    pub id: String,
    /// −1: higher = tighter; +1: higher = more abundant.
    pub orientation: i8,
    /// NFCI: index (0 = average); HY: %; balance: % change over `changeWeeks` (the one `balanceFx` picks).
    pub value: Option<f64>,
    /// The period the value measures (for the balance, the latest of the banks') and when it became public.
    pub as_of: Option<NaiveDate>,
    pub public_from: Option<DateTime<Utc>>,
    pub z: Option<f64>,
    pub oriented: Option<f64>,
    /// The oriented z 4 weeks ago.
    pub oriented4w: Option<f64>,
    pub weeks: usize,
    pub mean: Option<f64>,
    pub sd: Option<f64>,
    /// "OK" | "PARTIAL" | "UNAVAILABLE"
    pub status: String,
    /// English, context "bias".
    pub error: String,
    /// Balance only: the change in dollars and at constant rates, the sum now (USD bn), each bank, the rates.
    pub change_usd: Option<f64>,
    pub change_constant: Option<f64>,
    pub sum_usd_bn: Option<f64>,
    pub banks: Vec<BankOut>,
    pub eurusd: Option<f64>,
    pub usdjpy: Option<f64>,
    pub fx_as_of: Option<NaiveDate>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Global {
    pub at: Option<DateTime<Utc>>,
    /// Mean of the oriented z.
    pub l: Option<f64>,
    pub score: Option<i32>,
    /// "ABUNDANT" | "TIGHT" | "NEUTRAL"
    pub label: String,
    pub score4w: Option<i32>,
    /// Component ids in the score, and those left out.
    pub used: Vec<String>,
    pub missing: Vec<String>,
}

/// The components and the global reading at `now`.
pub fn compute(inp: &Inputs, p: &Params, now: DateTime<Utc>) -> (Vec<Component>, Global) {
    let ctx = Ctx::new(inp, p);
    let (l, score, reads) = ctx.global(now);
    let ago = now - Duration::weeks(4);
    let (_, score4w, reads4w) = ctx.global(ago);
    let mut comps = vec![];
    for (k, r) in &reads {
        let k = *k;
        let mut c = Component { id: k.id().into(), orientation: k.orientation() as i8, ..Default::default() };
        c.value = ctx.value(k, now, now);
        match k {
            Kind::Nfci => {
                if let Some(o) = known(&inp.nfci.obs, now, AGE_NFCI) {
                    (c.as_of, c.public_from) = (Some(o.of), Some(o.public));
                }
            }
            Kind::Hy => {
                if let Some(o) = known(&inp.hy.obs, now, AGE_HY) {
                    (c.as_of, c.public_from) = (Some(o.of), Some(o.public));
                }
            }
            Kind::Balance => {
                c.change_usd = balance_change(inp, &ctx.banks, now, p.change_weeks, None);
                c.change_constant = balance_change(inp, &ctx.banks, now, p.change_weeks, Some(now));
                c.sum_usd_bn = sum_at(inp, &ctx.banks, now, now).map(|x| x / 1000.0);
                let (eu, uj) = rates_at(inp, now);
                (c.eurusd, c.usdjpy, c.fx_as_of) = (eu.map(|o| o.value), uj, eu.map(|o| o.of));
                for b in BANKS {
                    let st = bank_status(inp, b);
                    let x = bank_usd(inp, b, now, now);
                    let mut bo = BankOut { bank: b.name().into(), included: st.is_ok(), error: st.err().unwrap_or_default(), ..Default::default() };
                    if let Some((usd, o)) = x {
                        (bo.native, bo.usd_bn, bo.as_of, bo.public_from) = (Some(o.value), Some(usd / 1000.0), Some(o.of), Some(o.public));
                    } else if bo.included {
                        bo.error = NO_RECENT.into();
                    }
                    if bo.included && bo.as_of > c.as_of {
                        (c.as_of, c.public_from) = (bo.as_of, bo.public_from);
                    }
                    c.banks.push(bo);
                }
            }
        }
        match r {
            Ok(z) => {
                c.z = Some(z.z);
                c.oriented = Some(k.orientation() * z.z);
                (c.weeks, c.mean, c.sd) = (z.weeks, Some(z.mean), Some(z.sd));
                c.status = if k == Kind::Balance && ctx.banks.len() < BANKS.len() { "PARTIAL" } else { "OK" }.into();
            }
            Err(e) => {
                c.status = "UNAVAILABLE".into();
                c.error = e.clone();
            }
        }
        c.oriented4w = reads4w.iter().find(|x| x.0 == k).and_then(|x| x.1.as_ref().ok()).map(|z| k.orientation() * z.z);
        comps.push(c);
    }
    comps.push(Component { id: "basis".into(), orientation: 1, status: "UNAVAILABLE".into(), error: NO_SOURCE.into(), ..Default::default() });
    let g = Global {
        at: Some(now),
        l,
        score,
        label: score.map(|s| global_label(s).to_string()).unwrap_or_default(),
        score4w,
        used: comps.iter().filter(|c| c.oriented.is_some()).map(|c| c.id.clone()).collect(),
        missing: comps.iter().filter(|c| c.oriented.is_none()).map(|c| c.id.clone()).collect(),
    };
    (comps, g)
}

// ------------------------------------------------------------------------------------------------ the instruments
/// An instrument's sensitivity and the rule that gave it: "symbol" | "dxy" | "pair" | "category".
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sens {
    pub value: f64,
    pub rule: String,
    /// A pair's two currencies' entries.
    pub base: Option<f64>,
    pub quote: Option<f64>,
}
pub fn sensitivity_of(ins: &Instrument, s: &Sensitivity) -> Sens {
    let ccy = |c: &str| s.currencies.get(&c.to_uppercase()).copied().unwrap_or(0.0);
    if let Some(v) = s.symbols.get(&ins.symbol.to_uppercase()) {
        return Sens { value: *v, rule: "symbol".into(), ..Default::default() };
    }
    if ins.symbol == "DXY" {
        return Sens { value: ccy("USD"), rule: "dxy".into(), ..Default::default() };
    }
    if ins.category == Category::Forex {
        let (b, q) = (ccy(ins.base), ccy(ins.quote));
        return Sens { value: b - q, rule: "pair".into(), base: Some(b), quote: Some(q) };
    }
    Sens { value: s.categories.get(ins.category.name()).copied().unwrap_or(0.0), rule: "category".into(), ..Default::default() }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Read {
    /// −100 … +100
    pub score: i32,
    /// "BULLISH" | "BEARISH" | "NEUTRAL"
    pub label: String,
    pub score4w: Option<i32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiqRow {
    pub symbol: String,
    pub name: String,
    pub category: String,
    pub sensitivity: Option<Sens>,
    pub read: Option<Read>,
    /// English, context "bias".
    pub error: String,
}

pub fn instrument_score(global: i32, sens: f64) -> i32 {
    (global as f64 * sens).clamp(-100.0, 100.0).round() as i32
}

fn row_of(ins: &Instrument) -> LiqRow {
    LiqRow { symbol: ins.symbol.into(), name: ins.name.into(), category: ins.category.name().into(), ..Default::default() }
}

/// One row per instrument of the terminal from the global reading.
pub fn rows(g: &Global, p: &Params) -> Vec<LiqRow> {
    instruments::instruments()
        .iter()
        .map(|ins| {
            let mut r = row_of(ins);
            let s = sensitivity_of(ins, &p.sensitivity);
            if s.rule == "category" && s.value == 0.0 {
                r.error = NOT_APPLICABLE.into();
                return r;
            }
            match g.score {
                Some(gs) => {
                    let sc = instrument_score(gs, s.value);
                    r.read = Some(Read { score: sc, label: label(sc).into(), score4w: g.score4w.map(|x| instrument_score(x, s.value)) });
                }
                None => r.error = if g.used.is_empty() { NO_COMPONENT.into() } else { TOO_FEW.into() },
            }
            r.sensitivity = Some(s);
            r
        })
        .collect()
}

// ------------------------------------------------------------------------------------------------ the sources
fn hy_file() -> std::path::PathBuf {
    paths::data("macro").join("liquidity-hy.json")
}
#[derive(Serialize, Deserialize, Default)]
struct HyLedger {
    points: Vec<(NaiveDate, f64)>,
}
fn hy_ledger() -> Vec<(NaiveDate, f64)> {
    std::fs::read(hy_file()).ok().and_then(|b| serde_json::from_slice::<HyLedger>(&b).ok()).map(|l| l.points).unwrap_or_default()
}
fn save_hy(points: &[(NaiveDate, f64)]) {
    let body = serde_json::to_vec(&HyLedger { points: points.to_vec() }).unwrap_or_default();
    if let Err(e) = paths::write_atomic(&hy_file(), &body) {
        log::warn!("[bias.liquidity] high-yield ledger not saved: {e}");
    }
}

/// FRED: (NFCI averaged, HY with its ledger, Fed).
async fn read_fred(start: NaiveDate) -> (Src, Src, Src) {
    let ids = ["NFCICREDIT", "NFCILEVERAGE", "BAMLH0A0HYM2", "WALCL"];
    let res = dw_equities::fred::series(dw_equities::fred::SeriesArgs { ids: ids.iter().map(|s| s.to_string()).collect(), start: start.format("%Y-%m-%d").to_string() }).await;
    let obs = match res {
        Ok(o) => o,
        Err(e) => {
            let msg = e.to_string();
            let fixed = if msg.contains("API key") { NEEDS_FRED_KEY } else if msg.contains("switched off") { FRED_OFF } else { FRED_FAILED };
            if fixed == FRED_FAILED {
                log::warn!("[bias.liquidity] FRED: {msg}");
            }
            return (Src::err(fixed), Src::err(fixed), Src::err(fixed));
        }
    };
    let get = |id: &str| obs.iter().find(|o| o.id == id);
    let one = |id: &str, public: fn(NaiveDate) -> DateTime<Utc>| -> Src {
        match get(id) {
            Some(o) if o.error.is_empty() && !o.points.is_empty() => Src::ok(fred_obs(&o.points, public)),
            Some(o) => {
                log::warn!("[bias.liquidity] FRED {id}: {}", if o.error.is_empty() { "no observation" } else { &o.error });
                Src::err(FRED_FAILED)
            }
            None => Src::err(FRED_FAILED),
        }
    };
    let credit = one("NFCICREDIT", nfci_public);
    let lev = one("NFCILEVERAGE", nfci_public);
    let nfci = if credit.usable() && lev.usable() { Src::ok(combine_nfci(&credit.obs, &lev.obs)) } else { Src::err(FRED_FAILED) };
    // the high-yield spread: the new days merged into the ledger, which keeps the history FRED no longer serves
    let new: Vec<(NaiveDate, f64)> = get("BAMLH0A0HYM2")
        .filter(|o| o.error.is_empty())
        .map(|o| o.points.iter().filter_map(|(d, v)| Some((NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()?, *v))).collect())
        .unwrap_or_default();
    if new.is_empty() {
        log::warn!("[bias.liquidity] FRED BAMLH0A0HYM2: {}", get("BAMLH0A0HYM2").map(|o| o.error.as_str()).unwrap_or("missing"));
    }
    let merged = tokio::task::spawn_blocking(move || {
        let m = merge_points(&hy_ledger(), &new);
        if !new.is_empty() {
            save_hy(&m);
        }
        m
    })
    .await
    .unwrap_or_default();
    let hy = if merged.is_empty() { Src::err(FRED_FAILED) } else { Src::ok(pairs_obs(&merged, hy_public)) };
    (nfci, hy, one("WALCL", fed_public))
}

async fn read_ecb_sheet(start: NaiveDate) -> Src {
    let url = format!("https://data-api.ecb.europa.eu/service/data/ILM/W.U2.C.T000000.Z5.Z01?format=csvdata&detail=dataonly&startPeriod={}", start.format("%Y-%m-%d"));
    let rep = net::fetch(net::Request::get(url).ttl(3 * 3600).timeout_ms(30_000)).await;
    let o = if rep.ok() { parse_ecb_sheet(&rep.body) } else { vec![] };
    if o.is_empty() {
        log::warn!("[bias.liquidity] ECB ILM: {}", rep.describe());
        return Src::err(ECB_SHEET_FAILED);
    }
    Src::ok(o)
}

async fn read_ecb_fx(start: NaiveDate) -> (Src, Src) {
    let url = format!("https://data-api.ecb.europa.eu/service/data/EXR/D.USD+JPY.EUR.SP00.A?format=csvdata&detail=dataonly&startPeriod={}", start.format("%Y-%m-%d"));
    let rep = net::fetch(net::Request::get(url).ttl(3 * 3600).timeout_ms(30_000)).await;
    let (u, j) = if rep.ok() { parse_ecb_fx(&rep.body) } else { (vec![], vec![]) };
    if u.is_empty() || j.is_empty() {
        log::warn!("[bias.liquidity] ECB EXR: {}", rep.describe());
        return (Src::err(ECB_FX_FAILED), Src::err(ECB_FX_FAILED));
    }
    (Src::ok(u), Src::ok(j))
}

async fn read_boj(start: NaiveDate) -> Src {
    let url = format!("https://www.stat-search.boj.or.jp/api/v1/getDataCode?format=json&lang=en&db=BS01&code=MABJMTA&startDate={}", start.format("%Y%m"));
    let rep = net::fetch(net::Request::get(url).ttl(6 * 3600).timeout_ms(30_000)).await;
    let o = if rep.ok() { parse_boj(&rep.body) } else { vec![] };
    if o.is_empty() {
        log::warn!("[bias.liquidity] BoJ BS01: {}", rep.describe());
        return Src::err(BOJ_FAILED);
    }
    Src::ok(o)
}

// ------------------------------------------------------------------------------------------------ the scan
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Liquidity {
    pub params: Option<Params>,
    pub components: Vec<Component>,
    pub global: Option<Global>,
    pub rows: Vec<LiqRow>,
    /// Sources still being read (4: FRED, the ECB's balance sheet, its exchange rates, the BoJ).
    pub pending: usize,
    pub sources: usize,
    pub updated: Option<DateTime<Utc>>,
    /// English, context "bias": set when no component could be read.
    pub error: String,
}

#[derive(Default)]
struct Scan {
    out: Liquidity,
    gen: u64,
    started: Option<DateTime<Utc>>,
}
fn scan() -> &'static Mutex<Scan> {
    static S: OnceLock<Mutex<Scan>> = OnceLock::new();
    S.get_or_init(Default::default)
}

fn emit(done: bool) {
    dw_core::events::emit("bias.liquidity", json!({ "done": done }));
}

/// The reading now; a new read starts when the last one is older than an hour, the parameters changed, or `force`.
pub fn state(force: bool) -> Liquidity {
    let p = params();
    let now = Utc::now();
    let start = {
        let s = scan().lock();
        let running = s.out.pending > 0;
        let stale = s.started.map(|t| (now - t).num_seconds() > FRESH_SECS).unwrap_or(true);
        !running && (force || stale || s.out.params.as_ref() != Some(&p))
    };
    if start {
        start_scan(p);
    }
    scan().lock().out.clone()
}

const SOURCES: usize = 4;

fn start_scan(p: Params) {
    let gen = {
        let mut s = scan().lock();
        s.gen += 1;
        s.started = Some(Utc::now());
        if s.out.rows.is_empty() || s.out.params.as_ref() != Some(&p) {
            s.out.rows = instruments::instruments().iter().map(row_of).collect();
            s.out.components.clear();
            s.out.global = None;
        }
        s.out.params = Some(p.clone());
        s.out.pending = SOURCES;
        s.out.sources = SOURCES;
        s.gen
    };
    emit(false);
    // one source read: one step less (the last one waits for the calculation)
    let step = move || {
        let mut s = scan().lock();
        if s.gen == gen {
            s.out.pending = s.out.pending.saturating_sub(1).max(1);
            drop(s);
            emit(false);
        }
    };
    tokio::spawn(async move {
        let start = Utc::now().date_naive() - Duration::days(p.history_days());
        let (fred, sheet, fx, boj) = futures::join!(
            async {
                let x = read_fred(start).await;
                step();
                x
            },
            async {
                let x = read_ecb_sheet(start).await;
                step();
                x
            },
            async {
                let x = read_ecb_fx(start).await;
                step();
                x
            },
            async {
                let x = read_boj(start - Duration::days(31)).await;
                step();
                x
            },
        );
        let inp = Inputs { nfci: fred.0, hy: fred.1, fed: fred.2, ecb: sheet, boj, eurusd: fx.0, eurjpy: fx.1 };
        let pc = p.clone();
        let res = tokio::task::spawn_blocking(move || {
            let (c, g) = compute(&inp, &pc, Utc::now());
            let r = rows(&g, &pc);
            (c, g, r)
        })
        .await;
        let mut s = scan().lock();
        if s.gen != gen {
            return;
        }
        match res {
            Ok((c, g, r)) => {
                s.out.error = if g.score.is_some() { String::new() } else if g.used.is_empty() { NO_COMPONENT.into() } else { TOO_FEW.into() };
                s.out.components = c;
                s.out.global = Some(g);
                s.out.rows = r;
            }
            Err(e) => log::warn!("[bias.liquidity] calculation: {e}"),
        }
        s.out.pending = 0;
        s.out.updated = Some(Utc::now());
        drop(s);
        emit(true);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }
    fn t(y: i32, m: u32, dd: u32, h: u32) -> DateTime<Utc> {
        utc(d(y, m, dd), h, 0)
    }

    /// Synthetic sources: ~4 years up to `end`; `f(i)` a slow wave by week index, `tight` scaling a late tightening.
    fn inputs(end: NaiveDate, tight: f64) -> Inputs {
        let weeks = 220;
        let first_fri = next_weekday(end - Duration::weeks(weeks), Weekday::Fri);
        let wave = |i: i64| (i as f64 / 9.0).sin() + 0.3 * (i as f64 / 3.7).cos();
        let late = |i: i64| if i > weeks - 10 { tight * (i - (weeks - 10)) as f64 } else { 0.0 };
        let mut nfci = vec![];
        let mut fed = vec![];
        let mut ecb = vec![];
        for i in 0..weeks {
            let fri = first_fri + Duration::weeks(i);
            if fri > end {
                break;
            }
            nfci.push(Obs { of: fri, public: nfci_public(fri), value: -0.4 + 0.1 * wave(i) + 0.05 * late(i) });
            let wed = fri - Duration::days(2);
            fed.push(Obs { of: wed, public: fed_public(wed), value: 7_000_000.0 * (1.0 + 0.01 * wave(i)) - 20_000.0 * late(i) });
            ecb.push(Obs { of: fri, public: ecb_public(fri), value: 6_000_000.0 * (1.0 + 0.01 * wave(i + 3)) - 15_000.0 * late(i) });
        }
        let mut hy = vec![];
        let mut eu = vec![];
        let mut ej = vec![];
        let mut day = first_fri;
        let mut k = 0i64;
        while day <= end {
            if day.weekday().num_days_from_monday() < 5 {
                let i = (day - first_fri).num_days() / 7;
                hy.push(Obs { of: day, public: hy_public(day), value: 3.5 + 0.4 * wave(i) + 0.1 * late(i) });
                eu.push(Obs { of: day, public: fx_public(day), value: 1.08 + 0.02 * (k as f64 / 40.0).sin() });
                ej.push(Obs { of: day, public: fx_public(day), value: 160.0 + 5.0 * (k as f64 / 55.0).cos() });
                k += 1;
            }
            day += Duration::days(1);
        }
        let mut boj = vec![];
        let mut m = d(first_fri.year(), first_fri.month(), 1);
        let mut j = 0;
        while m < end {
            let next = if m.month() == 12 { d(m.year() + 1, 1, 1) } else { d(m.year(), m.month() + 1, 1) };
            let me = next - Duration::days(1);
            boj.push(Obs { of: me, public: boj_public(me), value: 7_000_000.0 - 5_000.0 * j as f64 + 30_000.0 * (j as f64 / 2.0).sin() });
            m = next;
            j += 1;
        }
        Inputs {
            nfci: Src::ok(sorted(nfci)),
            hy: Src::ok(sorted(hy)),
            fed: Src::ok(sorted(fed)),
            ecb: Src::ok(sorted(ecb)),
            boj: Src::ok(sorted(boj)),
            eurusd: Src::ok(sorted(eu)),
            eurjpy: Src::ok(sorted(ej)),
        }
    }

    #[test]
    fn parameters_from_the_settings() {
        assert_eq!(Params::from_json(&Value::Null), Params::default());
        let q = Params::from_json(&json!({ "windowWeeks": 104, "minWeeks": 200, "zBound": -1, "changeWeeks": 26, "balanceFx": "constant",
            "sensitivity": { "categories": { "Bonds": -0.5 }, "symbols": { "spx": 0.8, "VIX": 9 }, "currencies": { "nok": 1 } } }));
        assert_eq!((q.window_weeks, q.min_weeks, q.z_bound, q.change_weeks, q.balance_fx.as_str()), (104, 104, 1.5, 26, "constant"));
        assert_eq!(q.sensitivity.categories["Bonds"], -0.5);
        assert_eq!(q.sensitivity.symbols["SPX"], 0.8);
        assert_eq!(q.sensitivity.symbols["VIX"], -1.0, "out of range: the default stays");
        assert_eq!(q.sensitivity.currencies["NOK"], 1.0);
        assert_eq!(q.sensitivity.currencies["USD"], -1.0, "entries not given keep the default");
        assert_eq!(Params::from_json(&json!({ "balanceFx": "eur" })).balance_fx, "usd");
    }

    #[test]
    fn publication_rules() {
        // NFCI week ending Fri 4 Dec 2026 → Wed 9 Dec 13:30 UTC
        assert_eq!(nfci_public(d(2026, 12, 4)), utc(d(2026, 12, 9), 13, 30));
        // HY Tue 8 Dec → Wed 9 Dec 17:00 UTC
        assert_eq!(hy_public(d(2026, 12, 8)), t(2026, 12, 9, 17));
        // Fed Wed 2 Dec → Fri 4 Dec 00:00 UTC
        assert_eq!(fed_public(d(2026, 12, 2)), t(2026, 12, 4, 0));
        // ECB week ref Fri 4 Dec → Wed 9 Dec 00:00 UTC
        assert_eq!(ecb_public(d(2026, 12, 4)), t(2026, 12, 9, 0));
        // BoJ November (30th) → 5 December
        assert_eq!(boj_public(d(2026, 11, 30)), t(2026, 12, 5, 0));
        assert_eq!(fx_public(d(2026, 12, 8)), t(2026, 12, 9, 0));
        // known: the boundary is inclusive, and a value too old is not used
        let v = vec![Obs { of: d(2026, 12, 4), public: nfci_public(d(2026, 12, 4)), value: 1.0 }];
        assert_eq!(known(&v, utc(d(2026, 12, 9), 13, 29), 21), None);
        assert_eq!(known(&v, utc(d(2026, 12, 9), 13, 30), 21).map(|o| o.value), Some(1.0));
        assert_eq!(known(&v, t(2026, 12, 26, 0), 21), None, "22 days old");
    }

    #[test]
    fn parsers() {
        let csv = b"KEY,FREQ,REF_AREA,TIME_PERIOD,OBS_VALUE\nILM.W,W,U2,2026-W48,5917480\nILM.W,W,U2,2026-W49,5891667\n";
        let o = parse_ecb_sheet(csv);
        assert_eq!(o.len(), 2);
        assert_eq!(o[1].of, d(2026, 12, 4), "week 49's Friday");
        assert_eq!(o[1].public, t(2026, 12, 9, 0));
        assert_eq!(o[1].value, 5891667.0);
        assert!(parse_ecb_sheet(b"<html>").is_empty());
        // quoted fields with commas do not shift the columns
        let fx = b"KEY,CURRENCY,TITLE,TIME_PERIOD,OBS_VALUE\nX,JPY,\"a, b\",2026-12-08,174.25\nX,USD,\"c\",2026-12-08,1.0846\nX,USD,c,2026-12-07,1.0865\n";
        let (u, j) = parse_ecb_fx(fx);
        assert_eq!((u.len(), j.len()), (2, 1));
        assert_eq!(u[1].value, 1.0846);
        assert_eq!(j[0].public, t(2026, 12, 9, 0));
        let boj = br#"{"RESULTSET":[{"VALUES":{"SURVEY_DATES":[202510,202511,202512],"VALUES":[6261882,6274633,null]}}]}"#;
        let b = parse_boj(boj);
        assert_eq!(b.len(), 2, "a null month is left out");
        assert_eq!((b[1].of, b[1].value), (d(2025, 11, 30), 6274633.0));
        assert_eq!(b[0].of, d(2025, 10, 31));
        // NFCI: weeks both sub-indexes have, averaged
        let c = fred_obs(&[("2026-11-27".into(), -0.2), ("2026-12-04".into(), -0.4)], nfci_public);
        let l = fred_obs(&[("2026-12-04".into(), -0.6)], nfci_public);
        let n = combine_nfci(&c, &l);
        assert_eq!(n.len(), 1);
        assert!((n[0].value + 0.5).abs() < 1e-12);
        // the ledger keeps old days and takes the new values
        let m = merge_points(&[(d(2023, 1, 2), 4.0), (d(2026, 12, 7), 3.0)], &[(d(2026, 12, 7), 3.1), (d(2026, 12, 8), 3.2)]);
        assert_eq!(m, vec![(d(2023, 1, 2), 4.0), (d(2026, 12, 7), 3.1), (d(2026, 12, 8), 3.2)]);
    }

    #[test]
    fn zscore_by_hand() {
        let z = zscore(&[Some(10.0), Some(4.0), None, Some(3.0), Some(2.0)], 3).unwrap();
        let w = [10.0, 4.0, 3.0, 2.0];
        let m = 4.75;
        let sd = (w.iter().map(|x: &f64| (x - m).powi(2)).sum::<f64>() / 3.0).sqrt();
        assert_eq!(z.weeks, 4);
        assert!((z.z - (10.0 - m) / sd).abs() < 1e-12);
        assert_eq!(zscore(&[None, Some(1.0), Some(2.0)], 2), Err(NO_RECENT));
        assert_eq!(zscore(&[Some(1.0), Some(2.0)], 3), Err(TOO_SHORT));
        assert_eq!(zscore(&[Some(1.0); 5], 3), Err(FLAT));
    }

    #[test]
    fn balance_sum_by_hand() {
        let o = |of: NaiveDate, v: f64| Obs { of, public: utc(of, 0, 0), value: v };
        let inp = Inputs {
            fed: Src::ok(vec![o(d(2026, 9, 1), 6_000_000.0), o(d(2026, 12, 1), 6_100_000.0)]),
            ecb: Src::ok(vec![o(d(2026, 9, 1), 5_000_000.0), o(d(2026, 12, 1), 5_000_000.0)]),
            boj: Src::ok(vec![o(d(2026, 9, 1), 6_000_000.0), o(d(2026, 12, 1), 6_000_000.0)]),
            eurusd: Src::ok(vec![o(d(2026, 9, 1), 1.0), o(d(2026, 12, 1), 1.1)]),
            eurjpy: Src::ok(vec![o(d(2026, 9, 1), 150.0), o(d(2026, 12, 1), 165.0)]),
            ..Default::default()
        };
        let all = [Bank::Fed, Bank::Ecb, Bank::Boj];
        let now = t(2026, 12, 2, 0);
        // USDJPY = 165 / 1.1 = 150; BoJ = 6e6 × 100 / 150 = 4e6 USD mn
        let s = sum_at(&inp, &all, now, now).unwrap();
        assert!((s - (6_100_000.0 + 5_000_000.0 * 1.1 + 4_000_000.0)).abs() < 1e-6);
        // 13 weeks earlier (2 Sep): EURUSD 1, USDJPY 150 → 6e6 + 5e6 + 4e6
        let then = now - Duration::weeks(13);
        assert!((sum_at(&inp, &all, then, then).unwrap() - 15_000_000.0).abs() < 1e-6);
        let usd = balance_change(&inp, &all, now, 13, None).unwrap();
        assert!((usd - (15_600_000.0 / 15_000_000.0 - 1.0) * 100.0).abs() < 1e-9);
        // at today's rates both ends: only the Fed moved
        let cst = balance_change(&inp, &all, now, 13, Some(now)).unwrap();
        assert!((cst - (15_600_000.0 / 15_500_000.0 - 1.0) * 100.0).abs() < 1e-9);
        // without the Fed: ECB + BoJ only
        let part = balance_change(&inp, &[Bank::Ecb, Bank::Boj], now, 13, None).unwrap();
        assert!((part - (9_500_000.0 / 9_000_000.0 - 1.0) * 100.0).abs() < 1e-9);
    }

    #[test]
    fn tightening_reads_tight_and_favours_the_dollar() {
        let end = d(2026, 12, 9);
        let now = t(2026, 12, 9, 20);
        let p = Params::default();
        let (c, g) = compute(&inputs(end, 1.0), &p, now);
        let by = |id: &str| c.iter().find(|x| x.id == id).unwrap().clone();
        assert!(by("nfci").z.unwrap() > 0.0 && by("nfci").oriented.unwrap() < 0.0, "{:?}", by("nfci"));
        assert!(by("hy").oriented.unwrap() < 0.0);
        assert!(by("balance").oriented.unwrap() < 0.0);
        assert_eq!(by("basis").error, NO_SOURCE);
        assert_eq!(by("balance").status, "OK");
        assert_eq!(g.used, vec!["nfci", "hy", "balance"]);
        assert_eq!(g.missing, vec!["basis"]);
        let l = (by("nfci").oriented.unwrap() + by("hy").oriented.unwrap() + by("balance").oriented.unwrap()) / 3.0;
        assert!((g.l.unwrap() - l).abs() < 1e-12);
        assert_eq!(g.score, Some(global_score(l, 1.5)));
        let s = g.score.unwrap();
        assert!(s <= -15 && g.label == "TIGHT", "{g:?}");
        assert!(g.score4w.unwrap() > s, "before the tightening it read looser");
        // instruments
        let rs = rows(&g, &p);
        let r = |sym: &str| rs.iter().find(|x| x.symbol == sym).unwrap().clone();
        assert_eq!(r("SPX").read.unwrap().score, s);
        assert_eq!(r("VIX").read.unwrap().score, -s);
        assert_eq!(r("DXY").read.unwrap().score, -s, "DXY reads the USD's −1");
        assert_eq!(r("DXY").sensitivity.unwrap().rule, "dxy");
        assert_eq!(r("EURUSD").sensitivity.unwrap().value, 1.0, "0 − (−1)");
        assert_eq!(r("USDJPY").sensitivity.unwrap().value, -0.5);
        assert_eq!(r("XAUUSD").read.unwrap().score, (s as f64 * 0.3).round() as i32);
        assert_eq!(r("WTI").sensitivity.unwrap().value, 0.5);
        assert_eq!(r("US10Y").error, NOT_APPLICABLE);
        assert!(r("US10Y").read.is_none());
        assert_eq!(r("EURCHF").sensitivity.unwrap().value, 0.5);
        assert_eq!(r("BTCUSD").read.unwrap().label, "BEARISH");
        assert_eq!(r("USDHKD").sensitivity.unwrap().value, -1.0, "HKD has no entry: 0");
        // an explicit 0 on a symbol reads neutral, not "not applicable"
        let mut p0 = p.clone();
        p0.sensitivity.symbols.insert("SPX".into(), 0.0);
        let r0 = rows(&g, &p0).into_iter().find(|x| x.symbol == "SPX").unwrap();
        assert_eq!((r0.read.unwrap().score, r0.error.as_str()), (0, ""));
        // loosening reads the other way
        let (_, g2) = compute(&inputs(end, -1.0), &p, now);
        assert!(g2.score.unwrap() >= 15 && g2.label == "ABUNDANT", "{g2:?}");
    }

    #[test]
    fn without_fred_the_balance_is_partial_and_the_others_carry_the_score() {
        let end = d(2026, 12, 9);
        let now = t(2026, 12, 9, 20);
        let mut inp = inputs(end, 1.0);
        inp.nfci = Src::err(NEEDS_FRED_KEY);
        inp.hy = Src::err(NEEDS_FRED_KEY);
        inp.fed = Src::err(NEEDS_FRED_KEY);
        // one component left: too few for a read by default
        let (_, g0) = compute(&inp, &Params::default(), now);
        assert_eq!((g0.score, g0.used.clone()), (None, vec!["balance".to_string()]));
        assert!(rows(&g0, &Params::default()).iter().filter(|r| r.error != NOT_APPLICABLE).all(|r| r.error == TOO_FEW && r.read.is_none()));
        let p1 = Params { min_components: 1, ..Default::default() };
        let (c, g) = compute(&inp, &p1, now);
        let by = |id: &str| c.iter().find(|x| x.id == id).unwrap().clone();
        assert_eq!((by("nfci").status.as_str(), by("nfci").error.as_str()), ("UNAVAILABLE", NEEDS_FRED_KEY));
        let b = by("balance");
        assert_eq!(b.status, "PARTIAL");
        let fed = b.banks.iter().find(|x| x.bank == "Fed").unwrap();
        assert!(!fed.included && fed.error == NEEDS_FRED_KEY);
        assert!(b.banks.iter().filter(|x| x.bank != "Fed").all(|x| x.included && x.usd_bn.is_some()));
        assert_eq!(g.used, vec!["balance"]);
        assert_eq!(g.missing, vec!["nfci", "hy", "basis"]);
        assert_eq!(g.score, Some(global_score(b.oriented.unwrap(), 1.5)));
        // the exchange rates missing too: nothing to convert, no sheet in the sum
        inp.eurusd = Src::err(ECB_FX_FAILED);
        let (c, g) = compute(&inp, &Params::default(), now);
        assert_eq!(c.iter().find(|x| x.id == "balance").unwrap().error, NO_SHEET);
        assert_eq!(g.score, None);
        assert!(rows(&g, &Params::default()).iter().filter(|r| r.error != NOT_APPLICABLE).all(|r| r.error == NO_COMPONENT));
    }

    #[test]
    fn short_or_stale_history_makes_a_component_unavailable() {
        let end = d(2026, 12, 9);
        let now = t(2026, 12, 9, 20);
        let mut inp = inputs(end, 1.0);
        // a year of HY only (the ledger just started): fewer than 78 weeks
        inp.hy.obs.retain(|o| o.of > end - Duration::days(365));
        // the NFCI stopped two months ago
        inp.nfci.obs.retain(|o| o.of < end - Duration::days(60));
        let (c, g) = compute(&inp, &Params::default(), now);
        let by = |id: &str| c.iter().find(|x| x.id == id).unwrap().clone();
        assert_eq!(by("hy").error, TOO_SHORT);
        assert!(by("hy").value.is_some(), "the value is shown even without a z");
        assert_eq!(by("nfci").error, NO_RECENT);
        assert_eq!(g.used, vec!["balance"]);
    }

    #[test]
    fn constant_rates_pick_the_other_change() {
        let end = d(2026, 12, 9);
        let now = t(2026, 12, 9, 20);
        let inp = inputs(end, 0.5);
        let (c, _) = compute(&inp, &Params::default(), now);
        let b = c.iter().find(|x| x.id == "balance").unwrap().clone();
        assert_eq!(b.value, b.change_usd);
        assert!(b.change_usd != b.change_constant);
        let pc = Params { balance_fx: "constant".into(), ..Default::default() };
        let (c2, _) = compute(&inp, &pc, now);
        let b2 = c2.iter().find(|x| x.id == "balance").unwrap().clone();
        assert_eq!(b2.value, b2.change_constant);
        assert_eq!((b2.change_usd, b2.change_constant), (b.change_usd, b.change_constant));
        assert!(b2.z != b.z);
    }

    #[test]
    fn nothing_published_after_the_read_is_used() {
        let end = d(2026, 12, 9);
        let full = inputs(end, 1.0);
        let p = Params::default();
        // a read on Monday 23 November 12:00 UTC
        let at = t(2026, 11, 23, 12);
        let cut = |s: &Src| Src::ok(s.obs.iter().copied().filter(|o| o.public <= at).collect());
        let before = Inputs { nfci: cut(&full.nfci), hy: cut(&full.hy), fed: cut(&full.fed), ecb: cut(&full.ecb), boj: cut(&full.boj), eurusd: cut(&full.eurusd), eurjpy: cut(&full.eurjpy) };
        // everything published later, wildly altered: the read at `at` is the same
        let wild = |s: &Src| Src::ok(s.obs.iter().map(|o| if o.public > at { Obs { value: o.value * 3.0 + 50.0, ..*o } } else { *o }).collect());
        let altered = Inputs { nfci: wild(&full.nfci), hy: wild(&full.hy), fed: wild(&full.fed), ecb: wild(&full.ecb), boj: wild(&full.boj), eurusd: wild(&full.eurusd), eurjpy: wild(&full.eurjpy) };
        let a = compute(&before, &p, at);
        assert_eq!(a, compute(&full, &p, at));
        assert_eq!(a, compute(&altered, &p, at));
        let pc = Params { balance_fx: "constant".into(), ..Default::default() };
        assert_eq!(compute(&before, &pc, at), compute(&altered, &pc, at));
        // a value measured before `at` but published after is not seen: Friday 20 Nov's NFCI comes out Wed 25th
        let c = a.0.iter().find(|x| x.id == "nfci").unwrap();
        assert_eq!(c.as_of, Some(d(2026, 11, 13)));
        // the Friday 20th HY of day 20 is public on the 21st: seen; the 23rd's is not
        assert_eq!(a.0.iter().find(|x| x.id == "hy").unwrap().as_of, Some(d(2026, 11, 20)));
        // and the read does use the data: the full set read at the end differs
        assert_ne!(compute(&full, &p, t(2026, 12, 9, 20)).1.score, None);
    }
}
