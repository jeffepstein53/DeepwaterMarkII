//! Seasonality bias (a widget of the Bias category, a secondary bias of small weight): whether the current calendar
//! month, and the turn of the month that ends it, have moved each instrument in a consistent direction in past years.
//!
//! From the daily closes of the last `years` years (Yahoo Finance, as the Seasonality page; at least `minYears`):
//!   MONTH    the return of the current calendar month in each past year: last close of the month / last close before
//!            it − 1. Years before the current one only.
//!   TURN     the window around the end of the current month: from the close before its last `turnBefore` sessions to
//!            the close of the `turnAfter`-th session of the next month. Only windows ended before the current month.
//!   Each: mean, median, share of positive years, t = mean / (standard deviation / √n), n the years used.
//!   SIGNIFICANT when |t| > `tMin` (2) and at least `agree` (65 %) of the years went the mean's way; then
//!   SIGNAL = sign(mean) × min(1, |t| / `tFull`), else 0.
//!   SCORE    round(`cap` × (wm × MONTH SIGNAL + wt × TURN SIGNAL) / (wm + wt)), capped at ±`cap` (50: half the scale,
//!            the effect being weak); BULLISH ≥ 15, BEARISH ≤ −15.
//! Commodities are left out unless `commodities` is on: their Yahoo history is a continuous future that jumps at each
//! roll to the next contract, always in the same months (live cattle +5–7 % every 1 November), which reads as a
//! seasonal effect that is not one. They read "Not applicable".
//!
//! Parameters (settings key `bias.seasonality.params`): {"years": 20, "minYears": 10, "tMin": 2, "agree": 0.65,
//! "tFull": 4, "cap": 50, "turnBefore": 3, "turnAfter": 3, "monthWeight": 0.5, "turnWeight": 0.5,
//! "commodities": false}.
use crate::seasonality::{self, DailyClose};
use chrono::{DateTime, Datelike, Local, NaiveDate, Utc};
use dw_core::settings;
use dw_market::instruments::{self, Instrument};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::OnceLock;

pub const SETTINGS_KEY: &str = "bias.seasonality.params";
const FRESH_SECS: i64 = 6 * 3600;
/// The row of an instrument left out (the commodities, unless asked).
pub const NOT_APPLICABLE: &str = "Not applicable: futures roll jumps";

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Params {
    pub years: usize,
    pub min_years: usize,
    pub t_min: f64,
    pub agree: f64,
    pub t_full: f64,
    pub cap: f64,
    pub turn_before: usize,
    pub turn_after: usize,
    pub month_weight: f64,
    pub turn_weight: f64,
    /// Read the commodities too (their continuous futures carry roll jumps).
    pub commodities: bool,
}
impl Default for Params {
    fn default() -> Self {
        Params { years: 20, min_years: 10, t_min: 2.0, agree: 0.65, t_full: 4.0, cap: 50.0, turn_before: 3, turn_after: 3, month_weight: 0.5, turn_weight: 0.5, commodities: false }
    }
}
impl Params {
    pub fn from_json(v: &Value) -> Params {
        let d = Params::default();
        let num = |k: &str, lo: f64, hi: f64| v[k].as_f64().filter(|x| x.is_finite() && *x >= lo && *x <= hi);
        let years = num("years", 5.0, 40.0).map(|x| x as usize).unwrap_or(d.years);
        let mut p = Params {
            years,
            min_years: num("minYears", 3.0, 40.0).map(|x| x as usize).unwrap_or(d.min_years).min(years),
            t_min: num("tMin", 0.0, 10.0).unwrap_or(d.t_min),
            agree: num("agree", 0.5, 1.0).unwrap_or(d.agree),
            t_full: num("tFull", 0.1, 20.0).unwrap_or(d.t_full),
            cap: num("cap", 0.0, 100.0).unwrap_or(d.cap),
            turn_before: num("turnBefore", 1.0, 10.0).map(|x| x as usize).unwrap_or(d.turn_before),
            turn_after: num("turnAfter", 1.0, 10.0).map(|x| x as usize).unwrap_or(d.turn_after),
            month_weight: num("monthWeight", 0.0, 100.0).unwrap_or(d.month_weight),
            turn_weight: num("turnWeight", 0.0, 100.0).unwrap_or(d.turn_weight),
            commodities: v["commodities"].as_bool().unwrap_or(d.commodities),
        };
        if p.month_weight + p.turn_weight <= 0.0 {
            (p.month_weight, p.turn_weight) = (d.month_weight, d.turn_weight);
        }
        p
    }
}
pub fn params() -> Params {
    Params::from_json(&settings::value(SETTINGS_KEY).unwrap_or(Value::Null))
}

// ------------------------------------------------------------------------------------------------ the calculation
fn first_of(y: i32, m: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, 1).unwrap()
}
fn next_month(y: i32, m: u32) -> (i32, u32) {
    if m == 12 { (y + 1, 1) } else { (y, m + 1) }
}

/// Each past year's return of calendar month `month`, % (years < `before_year`, the latest `depth`): (year, %).
pub fn month_returns(c: &[DailyClose], month: u32, before_year: i32, depth: usize) -> Vec<(i32, f64)> {
    let mut out = vec![];
    for y in (before_year - depth as i32..before_year).rev() {
        let start = first_of(y, month);
        let (ny, nm) = next_month(y, month);
        let end = first_of(ny, nm);
        let i0 = c.partition_point(|x| x.date < start);
        let i1 = c.partition_point(|x| x.date < end);
        // a base close within 10 days before the month, a close inside it
        if i0 == 0 || i1 <= i0 || (start - c[i0 - 1].date).num_days() > 10 {
            continue;
        }
        let (b, e) = (c[i0 - 1].close, c[i1 - 1].close);
        if b > 0.0 && e > 0.0 {
            out.push((y, (e / b - 1.0) * 100.0));
        }
    }
    out.sort_by_key(|x| x.0);
    out
}

/// Each past year's return over the turn of the month that ends calendar month `month` (the last `before` sessions of
/// it and the first `after` of the next), %, the windows ended before `cutoff`, the latest `depth`: (year of the
/// month, %).
pub fn turn_returns(c: &[DailyClose], month: u32, cutoff: NaiveDate, depth: usize, before: usize, after: usize) -> Vec<(i32, f64)> {
    let mut out = vec![];
    let last_year = cutoff.year();
    for y in (last_year - depth as i32 - 1..=last_year).rev() {
        if out.len() >= depth {
            break;
        }
        let (ny, nm) = next_month(y, month);
        let (ny2, nm2) = next_month(ny, nm);
        let (m0, m1, m2) = (first_of(y, month), first_of(ny, nm), first_of(ny2, nm2));
        let i_m0 = c.partition_point(|x| x.date < m0);
        let i_m1 = c.partition_point(|x| x.date < m1);
        let i_m2 = c.partition_point(|x| x.date < m2);
        // sessions in the month, in the next one: enough of each
        if i_m1 - i_m0 < before + 1 || i_m2 - i_m1 < after {
            continue;
        }
        let (ib, ie) = (i_m1 - before - 1, i_m1 + after - 1);
        if c[ie].date >= cutoff {
            continue;
        }
        let (b, e) = (c[ib].close, c[ie].close);
        if b > 0.0 && e > 0.0 {
            out.push((y, (e / b - 1.0) * 100.0));
        }
    }
    out.sort_by_key(|x| x.0);
    out
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stat {
    /// Years used and the first and last of them.
    pub n: usize,
    pub first: i32,
    pub last: i32,
    /// %
    pub mean: f64,
    pub median: f64,
    /// 0–1
    pub positive: f64,
    pub t: f64,
    pub significant: bool,
    /// −1 … +1 (0 when not significant)
    pub signal: f64,
}

pub fn stat(r: &[(i32, f64)], p: &Params) -> Option<Stat> {
    let n = r.len();
    if n < p.min_years.max(2) {
        return None;
    }
    let v: Vec<f64> = r.iter().map(|x| x.1).collect();
    let mean = v.iter().sum::<f64>() / n as f64;
    let mut s = v.clone();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let median = if n % 2 == 1 { s[n / 2] } else { (s[n / 2 - 1] + s[n / 2]) / 2.0 };
    let positive = v.iter().filter(|x| **x > 0.0).count() as f64 / n as f64;
    let sd = (v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1) as f64).sqrt();
    let t = if sd > 0.0 { mean / (sd / (n as f64).sqrt()) } else { 0.0 };
    let agreeing = if mean > 0.0 { positive } else { v.iter().filter(|x| **x < 0.0).count() as f64 / n as f64 };
    let significant = t.abs() > p.t_min && agreeing >= p.agree;
    let signal = if significant { mean.signum() * (t.abs() / p.t_full).min(1.0) } else { 0.0 };
    Some(Stat { n, first: r[0].0, last: r[n - 1].0, mean, median, positive, t, significant, signal })
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Read {
    /// The calendar month read (1–12).
    pub month: u32,
    pub month_stat: Option<Stat>,
    pub turn_stat: Option<Stat>,
    /// −cap … +cap
    pub score: i32,
    pub label: String,
}

/// The read on `today` (exchange-local day): only years before the current one for the month, only windows ended
/// before the current month for its turn.
pub fn read(c: &[DailyClose], today: NaiveDate, p: &Params) -> Option<Read> {
    let month = today.month();
    let ms = stat(&month_returns(c, month, today.year(), p.years), p);
    let ts = stat(&turn_returns(c, month, first_of(today.year(), month), p.years, p.turn_before, p.turn_after), p);
    if ms.is_none() && ts.is_none() {
        return None;
    }
    let (wm, wt) = (p.month_weight, p.turn_weight);
    let sm = ms.as_ref().map(|s| s.signal).unwrap_or(0.0);
    let st = ts.as_ref().map(|s| s.signal).unwrap_or(0.0);
    let score = (p.cap * (wm * sm + wt * st) / (wm + wt)).round() as i32;
    let label = if score >= 15 { "BULLISH" } else if score <= -15 { "BEARISH" } else { "NEUTRAL" };
    Some(Read { month, month_stat: ms, turn_stat: ts, score, label: label.into() })
}

// ------------------------------------------------------------------------------------------------ the scan
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeasonRow {
    pub symbol: String,
    pub name: String,
    pub category: String,
    pub read: Option<Read>,
    /// The first close read (how deep the history goes).
    pub since: Option<NaiveDate>,
    pub error: String,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Seasonal {
    pub params: Option<Params>,
    pub rows: Vec<SeasonRow>,
    pub pending: usize,
    pub updated: Option<DateTime<Utc>>,
}

#[derive(Default)]
struct Scan {
    out: Seasonal,
    gen: u64,
    started: Option<DateTime<Utc>>,
    day: Option<NaiveDate>,
}
fn scan() -> &'static Mutex<Scan> {
    static S: OnceLock<Mutex<Scan>> = OnceLock::new();
    S.get_or_init(Default::default)
}
fn row_of(ins: &Instrument) -> SeasonRow {
    SeasonRow { symbol: ins.symbol.into(), name: ins.name.into(), category: ins.category.name().into(), ..Default::default() }
}

pub fn row_from(ins: &Instrument, closes: &[DailyClose], err: &str, today: NaiveDate, p: &Params) -> SeasonRow {
    let mut r = row_of(ins);
    if closes.is_empty() {
        r.error = if err.is_empty() { "No daily closes.".into() } else { "Its daily closes could not be read.".into() };
        return r;
    }
    r.since = closes.first().map(|c| c.date);
    match read(closes, today, p) {
        Some(x) => r.read = Some(x),
        None => r.error = "Fewer years of history than the minimum.".into(),
    }
    r
}

fn emit(done: bool) {
    dw_core::events::emit("bias.seasonality", json!({ "done": done }));
}

/// The rows now; read again every 6 hours, on a new day, when the parameters change, or `force`.
pub fn state(force: bool) -> Seasonal {
    let p = params();
    let now = Utc::now();
    let today = Local::now().date_naive();
    let start = {
        let s = scan().lock();
        let running = s.out.pending > 0;
        let stale = s.started.map(|t| (now - t).num_seconds() > FRESH_SECS).unwrap_or(true) || s.day != Some(today);
        !running && (force || stale || s.out.params.as_ref() != Some(&p))
    };
    if start {
        start_scan(p, today);
    }
    scan().lock().out.clone()
}

fn start_scan(p: Params, today: NaiveDate) {
    let list = instruments::instruments();
    let gen = {
        let mut s = scan().lock();
        s.gen += 1;
        s.started = Some(Utc::now());
        s.day = Some(today);
        if s.out.rows.len() != list.len() || s.out.params.as_ref() != Some(&p) {
            s.out.rows = list.iter().map(row_of).collect();
        }
        s.out.params = Some(p.clone());
        s.out.pending = list.len();
        s.gen
    };
    emit(false);
    tokio::spawn(async move {
        let futs = list.iter().enumerate().map(|(i, ins)| {
            let p = p.clone();
            async move {
                if ins.category == instruments::Category::Commodity && !p.commodities {
                    let mut r = row_of(ins);
                    r.error = NOT_APPLICABLE.into();
                    let mut s = scan().lock();
                    if s.gen != gen {
                        return;
                    }
                    s.out.rows[i] = r;
                    s.out.pending = s.out.pending.saturating_sub(1);
                    if s.out.pending == 0 {
                        s.out.updated = Some(Utc::now());
                    }
                    let done = s.out.pending == 0;
                    drop(s);
                    emit(done);
                    return;
                }
                // the Seasonality page's history (its cache): `years` + 1 calendar years
                let (closes, err, _) = seasonality::load_history(ins.symbol, p.years + 1).await;
                let row = tokio::task::spawn_blocking(move || row_from(ins, &closes, &err, today, &p)).await.unwrap_or_else(|_| row_of(ins));
                let mut s = scan().lock();
                if s.gen != gen {
                    return;
                }
                s.out.rows[i] = row;
                s.out.pending = s.out.pending.saturating_sub(1);
                if s.out.pending == 0 {
                    s.out.updated = Some(Utc::now());
                }
                let done = s.out.pending == 0;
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
    /// Weekday closes from 2000, multiplied by `f(date)` each day.
    fn series(to: NaiveDate, f: impl Fn(NaiveDate) -> f64) -> Vec<DailyClose> {
        let mut out = vec![];
        let mut c = 100.0;
        let mut dt = d(2000, 1, 3);
        while dt < to {
            if dt.weekday().num_days_from_monday() < 5 {
                c *= f(dt);
                out.push(DailyClose { date: dt, close: c });
            }
            dt += chrono::Duration::days(1);
        }
        out
    }

    #[test]
    fn statistics_by_hand() {
        let p = Params { min_years: 3, ..Default::default() };
        let r = [(2001, 1.0), (2002, 2.0), (2003, 3.0), (2004, -1.0)];
        let s = stat(&r, &p).unwrap();
        assert_eq!((s.n, s.first, s.last), (4, 2001, 2004));
        assert!((s.mean - 1.25).abs() < 1e-12 && (s.median - 1.5).abs() < 1e-12 && (s.positive - 0.75).abs() < 1e-12);
        let sd = ((0.0625 + 0.5625 + 3.0625 + 5.0625) / 3.0f64).sqrt();
        assert!((s.t - 1.25 / (sd / 2.0)).abs() < 1e-12);
        assert!(!s.significant && s.signal == 0.0, "t ≈ 1.3: not significant");
        assert!(stat(&r[..2], &p).is_none(), "fewer than the minimum");
    }

    #[test]
    fn a_strong_month_is_found_and_capped() {
        // every March up 0.2 % a day, every other month a zig-zag: March's mean is about +4 %, every year positive
        let c = series(d(2026, 3, 15), |dt| if dt.month() == 3 { 1.002 } else if dt.day() % 2 == 0 { 1.004 } else { 0.996 });
        let p = Params::default();
        let r = read(&c, d(2026, 3, 15), &p).unwrap();
        let m = r.month_stat.as_ref().unwrap();
        assert_eq!((m.n, m.first, m.last), (20, 2006, 2025), "years before the current one only");
        assert!(m.significant && m.positive == 1.0 && m.signal == 1.0, "{m:?}");
        // the score: the month's full signal, half weight, capped at half the scale
        let t = r.turn_stat.as_ref().map(|s| s.signal).unwrap_or(0.0);
        assert_eq!(r.score, (50.0 * (1.0 + t) / 2.0).round() as i32);
        assert!(r.score <= 50 && r.score >= 25);
        // April: nothing special, neutral
        let april = read(&c, d(2026, 4, 15), &p);
        assert!(april.map(|r| r.month_stat.map(|m| !m.significant).unwrap_or(true)).unwrap_or(true));
    }

    #[test]
    fn the_current_year_is_never_read() {
        let p = Params::default();
        let base = series(d(2026, 3, 20), |dt| if dt.month() == 3 { 1.002 } else { 1.0 });
        let r = read(&base, d(2026, 3, 20), &p).unwrap();
        // a wild March 2026 so far changes nothing
        let mut wild = base.clone();
        for x in wild.iter_mut().filter(|x| x.date >= d(2026, 3, 1)) {
            x.close *= 0.5;
        }
        assert_eq!(read(&wild, d(2026, 3, 20), &p).unwrap(), r);
    }

    #[test]
    fn turn_of_the_month_window() {
        // up 1 % a day on the last 3 sessions of a month and the first 3 of the next, flat otherwise
        let mut c = series(d(2026, 6, 10), |_| 1.0);
        let n = c.len();
        let month_of = |i: usize| (c[i].date.year(), c[i].date.month());
        let turn: Vec<bool> = (0..n)
            .map(|i| {
                let last3 = (1..=3).any(|k| i + k >= n || month_of(i + k) != month_of(i));
                let first3 = (1..=3).any(|k| i < k || month_of(i - k) != month_of(i));
                last3 || first3
            })
            .collect();
        let mut mult = 1.0;
        for i in 0..n {
            if turn[i] {
                mult *= 1.01;
            }
            c[i].close *= mult;
        }
        let p = Params::default();
        let t = turn_returns(&c, 5, d(2026, 6, 1), 20, 3, 3);
        assert_eq!(t.last().map(|x| x.0), Some(2025), "May 2026's turn ends in June 2026: not before June's start");
        let s = stat(&t, &p).unwrap();
        assert!(s.significant && s.mean > 5.0, "{s:?}");
        // the window: base = close before the last 3 sessions of May, end = 3rd session of June
        let y = 2024;
        let may_end = c.partition_point(|x| x.date < d(y, 6, 1));
        let (b, e) = (c[may_end - 4].close, c[may_end + 2].close);
        let got = t.iter().find(|x| x.0 == y).unwrap().1;
        assert!((got - (e / b - 1.0) * 100.0).abs() < 1e-9);
    }

    #[test]
    fn parameters_from_the_settings() {
        assert_eq!(Params::from_json(&Value::Null), Params::default());
        let q = Params::from_json(&json!({ "years": 15, "minYears": 30, "cap": 30, "agree": 0.4, "commodities": true }));
        assert_eq!((q.years, q.min_years, q.cap, q.agree, q.commodities), (15, 15, 30.0, 0.65, true));
        assert!(!Params::default().commodities, "commodities left out by default");
    }
}
