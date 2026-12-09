//! Carry bias (a widget of the Bias category, beside the monetary bias, the economic surprises, the risk regime and the
//! trend): what holding each instrument earns or costs, in units of its volatility, against its own history.
//!
//! CARRY, per asset class covered (a % per year, + = holding the instrument long earns it):
//!   Forex   3-month rate of the base currency − 3-month rate of the quote currency. The OECD's 3-month interbank rate
//!           (monthly average) when its series is current (its last month at most `staleMonths` old), else the central
//!           bank's policy rate (BIS, monthly history and the latest daily reading): one source per currency for the
//!           whole history. CNH reads China's onshore rates. A currency with neither (SGD) has no carry.
//!   Bonds   the US curve's slope, 10-year − 2-year (US Treasury daily par yields), for the four US yields: what a long
//!           bond position earns over funding. + = favours holding the bond, that is against a rise of the yield shown.
//!   Commodities  (F1 − F2) / F2 × 12 / months between them, F1 the nearer of the first two contracts (Databento daily
//!           bars, databento.rs; the rule ranking them is `futuresRoll`: c by expiry, v by volume, n by open interest).
//!           + = backwardation. A UTC day's bars count from the next day (they close after the exchange's session). Needs
//!           the user's Databento key; Yahoo Finance serves the live contracts but not the expired ones.
//!
//! READ, for each past session t (the session under way is never used):
//!   VOL_t     realised volatility, annualised: standard deviation of the last `volWindow` daily changes × √252 (log
//!             returns in % for a pair or a commodity's continuous future; changes of the yield in points for a bond)
//!   RATIO_t   CARRY_t / VOL_t, CARRY_t being the rate known at t: a monthly average is known from the first day of
//!             the next month + `lagDays` (its publication), a daily reading from its day
//!   Z_t       (RATIO_t − mean) / standard deviation of RATIO over the `zYears` × 252 sessions up to t (at least
//!             `zMinDays`; without them, no Z)
//!   SCORE     round(100 × (wz × clamp(Z / zBound, ±1) + wl × clamp(RATIO / levelBound, ±1)) / (wz + wl)), −100 … +100,
//!             wz = `zWeight` (0 without a Z), wl = `levelWeight`; BULLISH ≥ 15, BEARISH ≤ −15 (the other biases' scale)
//! Z alone compares the carry with its own past (a high but steady carry reads near 0); the level keeps what it is now.
//!
//! Parameters (settings key `bias.carry.params`, defaults below): {"volWindow": 63, "zYears": 3, "zMinDays": 252,
//! "zBound": 2, "levelBound": 0.5, "zWeight": 0.5, "levelWeight": 0.5, "lagDays": 15, "staleMonths": 3, "futuresRoll": "c"}.
use crate::databento;
use crate::registry::economy_for_currency;
use crate::store::{self, Ind, Point};
use crate::util::{col, csv};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use dw_core::{net, settings};
use dw_market::candles;
use dw_market::instruments::{self, Category, Instrument};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::OnceLock;

pub const SETTINGS_KEY: &str = "bias.carry.params";
const FRESH_SECS: i64 = 30 * 60;
const YEAR: f64 = 252.0;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Params {
    pub vol_window: usize,
    pub z_years: f64,
    pub z_min_days: usize,
    pub z_bound: f64,
    pub level_bound: f64,
    pub z_weight: f64,
    pub level_weight: f64,
    pub lag_days: i64,
    pub stale_months: u32,
    /// How Databento ranks the first two contracts: "c" by expiry, "v" by volume, "n" by open interest.
    pub futures_roll: String,
}
impl Default for Params {
    fn default() -> Self {
        Params { vol_window: 63, z_years: 3.0, z_min_days: 252, z_bound: 2.0, level_bound: 0.5, z_weight: 0.5, level_weight: 0.5, lag_days: 15, stale_months: 3, futures_roll: "c".into() }
    }
}
impl Params {
    /// From the settings' JSON: each field checked, the default where it is missing or out of range.
    pub fn from_json(v: &Value) -> Params {
        let d = Params::default();
        let num = |k: &str, lo: f64, hi: f64| v[k].as_f64().filter(|x| x.is_finite() && *x >= lo && *x <= hi);
        let mut p = Params {
            vol_window: num("volWindow", 10.0, 260.0).map(|x| x as usize).unwrap_or(d.vol_window),
            z_years: num("zYears", 0.5, 8.0).unwrap_or(d.z_years),
            z_min_days: num("zMinDays", 20.0, 2000.0).map(|x| x as usize).unwrap_or(d.z_min_days),
            z_bound: num("zBound", 0.1, 10.0).filter(|x| *x > 0.0).unwrap_or(d.z_bound),
            level_bound: num("levelBound", 0.01, 10.0).unwrap_or(d.level_bound),
            z_weight: num("zWeight", 0.0, 100.0).unwrap_or(d.z_weight),
            level_weight: num("levelWeight", 0.0, 100.0).unwrap_or(d.level_weight),
            lag_days: num("lagDays", 0.0, 120.0).map(|x| x as i64).unwrap_or(d.lag_days),
            stale_months: num("staleMonths", 1.0, 36.0).map(|x| x as u32).unwrap_or(d.stale_months),
            futures_roll: v["futuresRoll"].as_str().filter(|r| ["c", "v", "n"].contains(r)).map(str::to_string).unwrap_or(d.futures_roll.clone()),
        };
        if p.z_weight + p.level_weight <= 0.0 {
            (p.z_weight, p.level_weight) = (d.z_weight, d.level_weight);
        }
        p
    }
    /// Sessions in the z window.
    pub fn z_window(&self) -> usize {
        (self.z_years * YEAR).round() as usize
    }
    /// The candles' range that holds the z window and the volatility's.
    pub fn range(&self) -> &'static str {
        if self.z_window() + self.vol_window + 30 <= 4 * 252 { "5y" } else { "10y" }
    }
}
pub fn params() -> Params {
    Params::from_json(&settings::value(SETTINGS_KEY).unwrap_or(Value::Null))
}

// ------------------------------------------------------------------------------------------------ the calculation
/// How an instrument's daily change is measured.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    /// log return, in % (a price)
    Log,
    /// difference, in points (a yield)
    Diff,
}

/// A value and the first day it is known.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Known {
    pub from: NaiveDate,
    pub value: f64,
    /// The period it measures (a month's 1st, or the day).
    pub of: NaiveDate,
}

/// A monthly series (points dated the 1st of their month) as values known from the 1st of the next month + `lag` days.
pub fn monthly_known(pts: &[Point], lag: i64) -> Vec<Known> {
    let mut out: Vec<Known> = pts
        .iter()
        .filter(|p| p.value.is_finite())
        .filter_map(|p| {
            let (y, m) = if p.date.month() == 12 { (p.date.year() + 1, 1) } else { (p.date.year(), p.date.month() + 1) };
            NaiveDate::from_ymd_opt(y, m, 1).map(|n| Known { from: n + Duration::days(lag), value: p.value, of: p.date })
        })
        .collect();
    out.sort_by_key(|k| k.from);
    out
}
/// The value known at `d` (the latest whose day has come), if any.
pub fn known_at(v: &[Known], d: NaiveDate) -> Option<f64> {
    latest_at(v, d).map(|k| k.value)
}
pub fn latest_at(v: &[Known], d: NaiveDate) -> Option<Known> {
    let i = v.partition_point(|k| k.from <= d);
    if i == 0 { None } else { Some(v[i - 1]) }
}

/// Annualised realised volatility of the `window` daily changes ending at `closes[end]` (None if they don't fit).
pub fn realised_vol(closes: &[f64], end: usize, window: usize, ch: Change) -> Option<f64> {
    if window < 2 || end < window || end >= closes.len() {
        return None;
    }
    let d: Vec<f64> = (end + 1 - window..=end)
        .map(|i| match ch {
            Change::Log => (closes[i] / closes[i - 1]).ln() * 100.0,
            Change::Diff => closes[i] - closes[i - 1],
        })
        .collect();
    if d.iter().any(|x| !x.is_finite()) {
        return None;
    }
    let m = d.iter().sum::<f64>() / d.len() as f64;
    let var = d.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (d.len() - 1) as f64;
    Some(var.sqrt() * YEAR.sqrt())
}

/// z of the last of `xs` against the last `window` of them (itself included); None below `min` values or without spread.
pub fn zscore(xs: &[f64], window: usize, min: usize) -> Option<(f64, usize)> {
    let n = xs.len().min(window);
    if n < min.max(2) {
        return None;
    }
    let w = &xs[xs.len() - n..];
    let m = w.iter().sum::<f64>() / n as f64;
    let sd = (w.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (n - 1) as f64).sqrt();
    if !(sd > 1e-12) {
        return None;
    }
    Some(((xs[xs.len() - 1] - m) / sd, n))
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Read {
    /// The session read (the last past one).
    pub date: Option<NaiveDate>,
    /// % per year (a pair) or points (a bond's slope).
    pub carry: f64,
    /// Annualised, same unit as the carry.
    pub vol: f64,
    pub ratio: f64,
    pub z: Option<f64>,
    /// Sessions the z was measured over.
    pub z_days: usize,
    /// Mean and standard deviation of the ratio over them.
    pub z_mean: Option<f64>,
    /// clamp(z / zBound, ±1), clamp(ratio / levelBound, ±1)
    pub z_part: Option<f64>,
    pub level_part: f64,
    /// −100 … +100
    pub score: i32,
    /// "BULLISH" | "BEARISH" | "NEUTRAL"
    pub label: String,
    /// The score a month (21 sessions) ago, read the same way.
    pub month_ago: Option<i32>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum NoRead {
    NoCarry,
    TooShort,
    BadPrice,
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

/// The ratios CARRY/VOL of each session where both are known: (index in `closes`, carry, vol, ratio).
pub fn ratios(dates: &[NaiveDate], closes: &[f64], carry: &dyn Fn(NaiveDate) -> Option<f64>, p: &Params, ch: Change) -> Vec<(usize, f64, f64, f64)> {
    (p.vol_window..closes.len())
        .filter_map(|i| {
            let c = carry(dates[i])?;
            let v = realised_vol(closes, i, p.vol_window, ch)?;
            (v > 0.0).then(|| (i, c, v, c / v))
        })
        .collect()
}

fn score_of(z: Option<f64>, ratio: f64, p: &Params) -> (Option<f64>, f64, i32) {
    let zp = z.map(|z| (z / p.z_bound).clamp(-1.0, 1.0));
    let lp = (ratio / p.level_bound).clamp(-1.0, 1.0);
    let wz = if zp.is_some() { p.z_weight } else { 0.0 };
    let wl = p.level_weight;
    let s = if wz + wl > 0.0 { 100.0 * (wz * zp.unwrap_or(0.0) + wl * lp) / (wz + wl) } else { 0.0 };
    (zp, lp, s.round() as i32)
}

/// The read at the last of `closes` (oldest first, past sessions only; `dates` aligned): it sees nothing after it.
pub fn read(dates: &[NaiveDate], closes: &[f64], carry: &dyn Fn(NaiveDate) -> Option<f64>, p: &Params, ch: Change) -> Result<Read, NoRead> {
    if closes.len() != dates.len() || closes.len() <= p.vol_window {
        return Err(NoRead::TooShort);
    }
    if ch == Change::Log && closes.iter().any(|c| !c.is_finite() || *c <= 0.0) {
        return Err(NoRead::BadPrice);
    }
    let rs = ratios(dates, closes, carry, p, ch);
    let last = closes.len() - 1;
    let Some(&(i, c, v, r)) = rs.last().filter(|x| x.0 == last) else {
        return Err(if carry(dates[last]).is_none() { NoRead::NoCarry } else { NoRead::TooShort });
    };
    let xs: Vec<f64> = rs.iter().map(|x| x.3).collect();
    let at = |k: usize| -> (Option<(f64, usize)>, f64) { (zscore(&xs[..=k], p.z_window(), p.z_min_days), xs[k]) };
    let (z, ratio) = at(xs.len() - 1);
    let (z_part, level_part, score) = score_of(z.map(|x| x.0), ratio, p);
    let n = z.map(|x| x.1).unwrap_or(0);
    let z_mean = (n > 0).then(|| xs[xs.len() - n..].iter().sum::<f64>() / n as f64);
    // a month ago: the ratio 21 sessions back, with the z of that day
    let month_ago = rs.iter().rposition(|x| x.0 + 21 <= i).map(|k| {
        let (z, r) = at(k);
        score_of(z.map(|x| x.0), r, p).2
    });
    Ok(Read { date: Some(dates[i]), carry: c, vol: v, ratio: r, z: z.map(|x| x.0), z_days: n, z_mean, z_part, level_part, score, label: label(score).into(), month_ago })
}

// ------------------------------------------------------------------------------------------------ the carry's inputs
/// Where a leg's rate comes from.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Leg {
    pub ccy: String,
    /// "3M" (OECD 3-month interbank) | "POLICY" (central bank policy rate, BIS) | "CURVE" (US Treasury 10Y − 2Y) |
    /// "FUTURES" (first two contracts, Databento; `ccy` is the product root, `note` the two months "2027-01 / 2027-02")
    pub kind: String,
    /// The value known today and the period it measures (a month's 1st for a monthly average, else its day); a newer
    /// one may be stored but not counted as known yet (published: the 1st of the next month + lag).
    pub value: Option<f64>,
    pub period: Option<NaiveDate>,
    /// The day that value is counted from.
    pub known_from: Option<NaiveDate>,
    /// e.g. "CNH: China's onshore rates"
    pub note: String,
}

/// One currency's rate as known over time, and how it is sourced; None if the store has neither series.
pub fn currency_leg(st: &store::Store, ccy: &str, today: NaiveDate, p: &Params) -> Option<(Vec<Known>, Leg)> {
    let (code, note) = if ccy == "CNH" { ("CNY", "CNH: China's onshore rates") } else { (ccy, "") };
    let e = economy_for_currency(code)?;
    let r3 = st.raw_series(e.iso2, Ind::Rate3m);
    let stale = today - Duration::days(31 * p.stale_months as i64 + 31);
    if r3.ok() && r3.last().date >= stale {
        let k = monthly_known(&r3.pts, p.lag_days);
        let l = latest_at(&k, today);
        return Some((k, Leg { ccy: ccy.into(), kind: "3M".into(), value: l.map(|x| x.value), period: l.map(|x| x.of), known_from: l.map(|x| x.from), note: note.into() }));
    }
    let pr = st.raw_series(e.iso2, Ind::PolicyRate);
    let mut k = monthly_known(&pr.pts, p.lag_days);
    let now = st.policy_rate(e.iso2);
    if let (true, Some(d)) = (now.valid(), now.as_of) {
        k.push(Known { from: d, value: now.rate, of: d });
        k.sort_by_key(|x| x.from);
    }
    if k.is_empty() {
        return None;
    }
    let l = latest_at(&k, today);
    Some((k, Leg { ccy: ccy.into(), kind: "POLICY".into(), value: l.map(|x| x.value), period: l.map(|x| x.of), known_from: l.map(|x| x.from), note: note.into() }))
}

/// A leg as known on `at` (its value, the period it measures, the day it counts from).
pub fn leg_at(l: &Leg, k: &[Known], at: NaiveDate) -> Leg {
    let x = latest_at(k, at);
    Leg { value: x.map(|x| x.value), period: x.map(|x| x.of), known_from: x.map(|x| x.from), ..l.clone() }
}

/// The base's rate − the quote's, known at `d`.
pub fn differential(base: &[Known], quote: &[Known], d: NaiveDate) -> Option<f64> {
    Some(known_at(base, d)? - known_at(quote, d)?)
}

/// The US Treasury's daily par yields of one year's CSV (newest first): (day, 10Y − 2Y).
pub fn parse_treasury(body: &[u8]) -> Vec<Known> {
    let rows = csv(body, b',');
    let Some(h) = rows.first() else { return vec![] };
    let (Some(i2), Some(i10)) = (col(h, "2 Yr"), col(h, "10 Yr")) else { return vec![] };
    if h.first().map(|s| s.as_str()) != Some("Date") {
        return vec![];
    }
    let mut out: Vec<Known> = rows[1..]
        .iter()
        .filter_map(|r| {
            let d = NaiveDate::parse_from_str(r.first()?, "%m/%d/%Y").ok()?;
            let a: f64 = r.get(i2)?.parse().ok()?;
            let b: f64 = r.get(i10)?.parse().ok()?;
            Some(Known { from: d, value: b - a, of: d })
        })
        .collect();
    out.sort_by_key(|k| k.from);
    out
}

async fn treasury_slope(years: std::ops::RangeInclusive<i32>, this_year: i32) -> (Vec<Known>, String) {
    let futs = years.map(|y| async move {
        let url = format!("https://home.treasury.gov/resource-center/data-chart-center/interest-rates/daily-treasury-rates.csv/{y}/all?type=daily_treasury_yield_curve&field_tdr_date_value={y}&page&_format=csv");
        // a past year no longer changes
        let rep = net::fetch(net::Request::get(url).ttl(if y == this_year { 3 * 3600 } else { 7 * 86400 })).await;
        if rep.ok() { (parse_treasury(&rep.body), String::new()) } else { (vec![], rep.describe()) }
    });
    let mut all = vec![];
    let mut err = String::new();
    for (k, e) in futures::future::join_all(futs).await {
        all.extend(k);
        if !e.is_empty() {
            err = e;
        }
    }
    all.sort_by_key(|k| k.from);
    all.dedup_by_key(|k| k.from);
    (all, err)
}

// ------------------------------------------------------------------------------------------------ the scan
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CarryRow {
    pub symbol: String,
    pub name: String,
    /// "Forex" | "Bonds" | "Commodities"
    pub category: String,
    pub group: String,
    pub legs: Vec<Leg>,
    pub read: Option<Read>,
    /// English; the interface translates it (context "bias").
    pub error: String,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Carry {
    pub params: Option<Params>,
    pub rows: Vec<CarryRow>,
    pub pending: usize,
    pub updated: Option<DateTime<Utc>>,
}

#[derive(Default)]
struct Scan {
    carry: Carry,
    gen: u64,
    started: Option<DateTime<Utc>>,
}
fn scan() -> &'static Mutex<Scan> {
    static S: OnceLock<Mutex<Scan>> = OnceLock::new();
    S.get_or_init(Default::default)
}

/// The instruments read: the pairs, the bonds and the 18 commodities with a futures root.
pub fn covered() -> Vec<&'static Instrument> {
    instruments::instruments()
        .iter()
        .filter(|i| matches!(i.category, Category::Forex | Category::Bond) || (i.category == Category::Commodity && databento::root_of(i.symbol).is_some()))
        .collect()
}

/// A root's carry as known over time: a UTC day's spread counts from the next day.
pub fn futures_known(rows: &[databento::Spread]) -> Vec<Known> {
    rows.iter().filter_map(|s| Some(Known { from: s.d + Duration::days(1), value: s.carry()?, of: s.d })).collect()
}
fn row_of(ins: &Instrument) -> CarryRow {
    CarryRow { symbol: ins.symbol.into(), name: ins.name.into(), category: ins.category.name().into(), group: ins.group.into(), ..Default::default() }
}

/// One instrument's row from its candles and its carry's inputs.
/// The legs are given as known on a day: the day read, so that they add up to the carry shown.
pub fn row_from(ins: &Instrument, ser: &candles::Series, carry: &dyn Fn(NaiveDate) -> Option<f64>, legs: &dyn Fn(NaiveDate) -> Vec<Leg>, p: &Params, now: DateTime<Utc>) -> CarryRow {
    let mut row = row_of(ins);
    row.legs = legs(now.date_naive());
    if !ser.ok() {
        row.error = "Its daily closes could not be read.".into();
        return row;
    }
    let closes = candles::past_closes(&ser.bars, &ser.timezone, candles::exchange_today(&ser.timezone, now));
    let dates: Vec<NaiveDate> = closes.iter().map(|c| c.0).collect();
    let values: Vec<f64> = closes.iter().map(|c| c.1).collect();
    let ch = if ins.category == Category::Bond { Change::Diff } else { Change::Log };
    match read(&dates, &values, carry, p, ch) {
        Ok(r) => {
            if let Some(d) = r.date {
                row.legs = legs(d);
            }
            row.read = Some(r)
        }
        Err(NoRead::NoCarry) => row.error = "No carry known at the last close.".into(),
        Err(NoRead::TooShort) => row.error = if values.len() < 30 { "Too few daily closes (the source has almost none).".into() } else { "Not enough history for the volatility.".into() },
        Err(NoRead::BadPrice) => row.error = "A close is zero or negative.".into(),
    }
    row
}

fn emit(done: bool) {
    dw_core::events::emit("bias.carry", json!({ "done": done }));
}

/// The rows now; a new scan starts when the last one is older than 30 minutes, the parameters changed, or `force`.
pub fn state(force: bool) -> Carry {
    let p = params();
    let now = Utc::now();
    let start = {
        let s = scan().lock();
        let running = s.carry.pending > 0;
        let stale = s.started.map(|t| (now - t).num_seconds() > FRESH_SECS).unwrap_or(true);
        !running && (force || stale || s.carry.params.as_ref() != Some(&p))
    };
    if start {
        start_scan(p);
    }
    scan().lock().carry.clone()
}

fn start_scan(p: Params) {
    let list = covered();
    let gen = {
        let mut s = scan().lock();
        s.gen += 1;
        s.started = Some(Utc::now());
        if s.carry.rows.len() != list.len() || s.carry.params.as_ref() != Some(&p) {
            s.carry.rows = list.iter().map(|i| row_of(i)).collect();
        }
        s.carry.params = Some(p.clone());
        s.carry.pending = list.len();
        s.gen
    };
    emit(false);
    store::ensure_loaded(false);
    tokio::spawn(async move {
        let today = Utc::now().date_naive();
        let back = today - Duration::days((p.z_years * 366.0) as i64 + p.vol_window as i64 * 2 + 60);
        let curve = treasury_slope(back.year()..=today.year(), today.year());
        // the rates of the Economy store (OECD, BIS): wait for them, up to 90 s
        let wait = async {
            for _ in 0..90 {
                if !store::with(false, |s| s.loading()) {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }
        };
        let has_key = !databento::key().is_empty();
        let fut = async {
            let from = today - Duration::days((p.z_years * 366.0) as i64 + 30);
            if has_key { databento::update(&p.futures_roll, from).await } else { databento::read_ledger() }
        };
        let ((slope, slope_err), _, ledger) = futures::join!(curve, wait, fut);
        let range = p.range();
        let futs = list.iter().copied().enumerate().map(|(i, ins): (usize, &'static Instrument)| {
            let (p, slope, slope_err, ledger) = (p.clone(), slope.clone(), slope_err.clone(), ledger.clone());
            async move {
                let ser = candles::candles(ins.symbol, "1d", range, None).await;
                let row = tokio::task::spawn_blocking(move || {
                    if ins.category == Category::Commodity {
                        let (root, ds) = databento::root_of(ins.symbol).unwrap_or(("", ""));
                        let rows = if ledger.roll == p.futures_roll { ledger.rows.get(root).cloned().unwrap_or_default() } else { vec![] };
                        let k = futures_known(&rows);
                        // without a key the stored history is no longer brought up to date: not shown
                        if !has_key || k.is_empty() {
                            let mut r = row_of(ins);
                            r.error = if !has_key {
                                "Needs a Databento key (Sources).".into()
                            } else if let Some(e) = ledger.errors.get(ds) {
                                e.clone()
                            } else {
                                "No futures history from Databento yet.".into()
                            };
                            return r;
                        }
                        let leg = Leg { ccy: root.into(), kind: "FUTURES".into(), ..Default::default() };
                        // the leg names the two contracts of the day it reads
                        let legs = |at: NaiveDate| {
                            let mut l = leg_at(&leg, &k, at);
                            l.note = l.period.and_then(|d| rows.iter().find(|s| s.d == d)).map(|s| format!("{} / {}", s.m1, s.m2)).unwrap_or_default();
                            vec![l]
                        };
                        return row_from(ins, &ser, &|d| known_at(&k, d), &legs, &p, Utc::now());
                    }
                    if ins.category == Category::Bond {
                        if slope.is_empty() {
                            let mut r = row_of(ins);
                            if !slope_err.is_empty() {
                                log::warn!("[carry] US Treasury curve: {slope_err}");
                            }
                            r.error = "The US curve could not be read.".into();
                            return r;
                        }
                        let leg = Leg { ccy: "USD".into(), kind: "CURVE".into(), ..Default::default() };
                        row_from(ins, &ser, &|d| known_at(&slope, d), &|at| vec![leg_at(&leg, &slope, at)], &p, Utc::now())
                    } else {
                        let legs = store::with(false, |st| (currency_leg(st, ins.base, today, &p), currency_leg(st, ins.quote, today, &p)));
                        match legs {
                            (Some((b, lb)), Some((q, lq))) => {
                                row_from(ins, &ser, &|d| differential(&b, &q, d), &|at| vec![leg_at(&lb, &b, at), leg_at(&lq, &q, at)], &p, Utc::now())
                            }
                            (b, q) => {
                                let mut r = row_of(ins);
                                // the legs found say which one is missing
                                r.legs = [b.map(|x| x.1), q.map(|x| x.1)].into_iter().flatten().collect();
                                r.error = "No short rate for one of the two currencies.".into();
                                r
                            }
                        }
                    }
                })
                .await
                .unwrap_or_else(|_| row_of(ins));
                let mut s = scan().lock();
                if s.gen != gen {
                    return;
                }
                s.carry.rows[i] = row;
                s.carry.pending = s.carry.pending.saturating_sub(1);
                if s.carry.pending == 0 {
                    s.carry.updated = Some(Utc::now());
                }
                let done = s.carry.pending == 0;
                drop(s);
                emit(done);
            }
        });
        futures::future::join_all(futs).await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }
    fn days(n: usize) -> Vec<NaiveDate> {
        (0..n).map(|i| d(2020, 1, 1) + Duration::days(i as i64)).collect()
    }
    fn zigzag(n: usize, x: f64) -> Vec<f64> {
        let mut c = vec![100.0];
        for i in 0..n - 1 {
            let last = *c.last().unwrap();
            c.push(last * (if i % 2 == 0 { x } else { -x }).exp());
        }
        c
    }
    fn p() -> Params {
        Params { vol_window: 20, z_years: 1.0, z_min_days: 50, ..Default::default() }
    }

    #[test]
    fn monthly_values_are_known_after_publication() {
        let pts = vec![Point { date: d(2026, 10, 1), value: 4.0 }, Point { date: d(2026, 11, 1), value: 3.5 }, Point { date: d(2026, 12, 1), value: 3.0 }];
        let k = monthly_known(&pts, 15);
        assert_eq!(k[0].from, d(2026, 11, 16));
        assert_eq!(k[2].from, d(2027, 1, 16), "December's average is known in mid-January");
        assert_eq!(known_at(&k, d(2026, 11, 15)), None);
        assert_eq!(known_at(&k, d(2026, 11, 16)), Some(4.0));
        assert_eq!(known_at(&k, d(2026, 12, 20)), Some(3.5));
        assert_eq!(known_at(&k, d(2027, 1, 10)), Some(3.5), "not December's yet");
        assert_eq!(differential(&k, &monthly_known(&pts[..1], 0), d(2026, 12, 20)), Some(-0.5));
    }

    #[test]
    fn volatility_by_hand() {
        // ±1% log returns: sample sd of (+1, −1, +1, −1) = √(4/3), annualised × √252
        let c = zigzag(5, 0.01);
        let v = realised_vol(&c, 4, 4, Change::Log).unwrap();
        assert!((v - (4.0f64 / 3.0).sqrt() * 252f64.sqrt()).abs() < 1e-9, "{v}");
        // a yield: changes in points
        let y = [4.0, 4.1, 4.0, 4.1, 4.0];
        let v = realised_vol(&y, 4, 4, Change::Diff).unwrap();
        assert!((v - 0.1 * (4.0f64 / 3.0).sqrt() * 252f64.sqrt()).abs() < 1e-9);
        assert_eq!(realised_vol(&c, 3, 4, Change::Log), None);
    }

    #[test]
    fn zscore_by_hand() {
        let (z, n) = zscore(&[1.0, 2.0, 3.0, 4.0, 10.0], 4, 3).unwrap();
        // window 2, 3, 4, 10: mean 4.75, sample sd √(57/3 ... )
        let w = [2.0, 3.0, 4.0, 10.0];
        let m = 4.75;
        let sd = (w.iter().map(|x: &f64| (x - m).powi(2)).sum::<f64>() / 3.0).sqrt();
        assert_eq!(n, 4);
        assert!((z - (10.0 - m) / sd).abs() < 1e-12);
        assert_eq!(zscore(&[1.0, 2.0], 4, 3), None);
        assert_eq!(zscore(&[2.0; 10], 4, 3), None, "no spread, no z");
    }

    #[test]
    fn constant_carry_reads_its_level_only() {
        // a steady 2% carry over a steady 16% volatility: ratio 0.125 every day, no spread, no z
        let n = 400;
        let c = zigzag(n, 0.01);
        let r = read(&days(n), &c, &|_| Some(2.0), &p(), Change::Log).unwrap();
        assert!(r.z.is_none() && r.z_days == 0);
        assert!((r.ratio - 2.0 / r.vol).abs() < 1e-12);
        // level part alone (weight 0.5 / 0.5 → the level's)
        assert_eq!(r.score, (100.0 * (r.ratio / 0.5)).round() as i32);
        assert_eq!(r.label, if r.score >= 15 { "BULLISH" } else { "NEUTRAL" });
    }

    #[test]
    fn a_jump_in_carry_lifts_the_z() {
        let n = 400;
        let dates = days(n);
        let c = zigzag(n, 0.01);
        let jump = dates[n - 5];
        // 1% for most of the window, then 4%: z well above 2, the score at the top
        let carry = move |x: NaiveDate| Some(if x >= jump { 4.0 } else if x.ordinal() % 7 == 0 { 1.2 } else { 1.0 });
        let r = read(&dates, &c, &carry, &p(), Change::Log).unwrap();
        assert!(r.z.unwrap() > 2.0, "{r:?}");
        assert_eq!(r.z_part, Some(1.0));
        assert_eq!(r.z_days, 252);
        // weights: z alone, then the level alone
        let pz = Params { level_weight: 0.0, ..p() };
        assert_eq!(read(&dates, &c, &carry, &pz, Change::Log).unwrap().score, 100);
        let pl = Params { z_weight: 0.0, ..p() };
        let rl = read(&dates, &c, &carry, &pl, Change::Log).unwrap();
        assert_eq!(rl.score, (100.0 * (rl.ratio / 0.5).clamp(-1.0, 1.0)).round() as i32);
        // a negative carry reads bearish
        let neg = move |x: NaiveDate| carry(x).map(|v| -v);
        let rn = read(&dates, &c, &neg, &p(), Change::Log).unwrap();
        assert!(rn.score <= -15 && rn.label == "BEARISH");
        // a month ago, before the jump, the score was lower
        assert!(r.month_ago.unwrap() < r.score);
    }

    #[test]
    fn nothing_after_the_last_close_is_read() {
        let n = 400;
        let dates = days(n);
        let c = zigzag(n, 0.01);
        let carry = |x: NaiveDate| Some(1.0 + (x.ordinal() % 11) as f64 / 10.0);
        let at = 300;
        let before = read(&dates[..at], &c[..at], &carry, &p(), Change::Log).unwrap();
        // later closes and a later carry change nothing at the cut
        let mut c2 = c.clone();
        for x in c2.iter_mut().skip(at) {
            *x *= 2.0;
        }
        let cut = dates[at];
        let carry2 = move |x: NaiveDate| if x >= cut { Some(50.0) } else { carry(x) };
        assert_eq!(read(&dates[..at], &c2[..at], &carry2, &p(), Change::Log).unwrap(), before);
        assert_eq!(before.date, Some(dates[at - 1]));
    }

    #[test]
    fn missing_carry_or_history() {
        let n = 100;
        let c = zigzag(n, 0.01);
        assert_eq!(read(&days(n), &c, &|_| None, &p(), Change::Log), Err(NoRead::NoCarry));
        assert_eq!(read(&days(10), &c[..10], &|_| Some(1.0), &p(), Change::Log), Err(NoRead::TooShort));
        // the carry known only from the 50th day: the read starts there, the z waits for 50 ratios
        let dates = days(n);
        let from = dates[50];
        let r = read(&dates, &c, &|x| (x >= from).then_some(1.0 + x.ordinal() as f64 / 100.0), &p(), Change::Log).unwrap();
        assert!(r.z.is_some() && r.z_days == 50);
    }

    #[test]
    fn treasury_csv() {
        let body = b"Date,\"1 Mo\",\"2 Yr\",\"10 Yr\"\n12/08/2026,4.29,4.83,5.01\n12/07/2026,4.28,4.79,5.01\n";
        let k = parse_treasury(body);
        assert_eq!(k.len(), 2);
        assert_eq!(k[0].from, d(2026, 12, 7));
        assert!((k[1].value - 0.18).abs() < 1e-9);
        assert!(parse_treasury(b"<html>").is_empty());
    }

    #[test]
    fn a_futures_day_counts_from_the_next() {
        let sp = |dd, f1: f64, f2: f64, m2: &str| databento::Spread { d: d(2026, 12, dd), f1, m1: "2027-01".into(), f2, m2: m2.into() };
        let k = futures_known(&[sp(7, 70.0, 69.0, "2027-02"), sp(8, 69.0, 70.0, "2027-03"), sp(9, 1.0, 1.0, "2027-01")]);
        assert_eq!(k.len(), 2, "a spread without months apart is left out");
        assert_eq!((k[0].from, k[0].of), (d(2026, 12, 8), d(2026, 12, 7)));
        assert!((k[0].value - 1.0 / 69.0 * 1200.0).abs() < 1e-9, "backwardation, a month apart");
        assert!((k[1].value - (-1.0 / 70.0 * 600.0)).abs() < 1e-9, "contango, two months apart");
        assert_eq!(known_at(&k, d(2026, 12, 8)), Some(k[0].value), "the 8th's spread is not known on the 8th");
        assert_eq!(Params::from_json(&json!({ "futuresRoll": "n" })).futures_roll, "n");
        assert_eq!(Params::from_json(&json!({ "futuresRoll": "x" })).futures_roll, "c");
    }

    #[test]
    fn parameters_from_the_settings() {
        assert_eq!(Params::from_json(&Value::Null), Params::default());
        let q = Params::from_json(&json!({ "volWindow": 21, "zYears": 5, "zWeight": 1, "levelWeight": 0, "lagDays": 0, "zBound": -3 }));
        assert_eq!((q.vol_window, q.z_years, q.z_weight, q.level_weight, q.lag_days, q.z_bound), (21, 5.0, 1.0, 0.0, 0, 2.0));
        assert_eq!(q.range(), "10y");
        let q = Params::from_json(&json!({ "zWeight": 0, "levelWeight": 0 }));
        assert_eq!((q.z_weight, q.level_weight), (0.5, 0.5));
        assert_eq!(Params::default().z_window(), 756);
        assert_eq!(Params::default().range(), "5y");
    }
}
