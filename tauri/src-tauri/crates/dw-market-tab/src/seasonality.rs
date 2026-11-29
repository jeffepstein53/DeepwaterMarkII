//! Seasonality statistics engine (port of the Qt app's src/seasonality/Seasonality). Used by Market › Seasonality and
//! meant for the Markets Watch sheet (monthly averages, year path).
//!
//! Model
//!  - Input: daily closes of one instrument with exchange-local dates, ascending.
//!  - Calendar slots: a date maps to a slot 0..365 of a leap-year template (Jan 1 = 0, Feb 29 = 59, Dec 31 = 365), so a
//!    given month/day sits at the same x in every year. Days without a close carry the last close.
//!  - Years: the N calendar years ending with the year of `today`. A year is used when a close exists in the 10 days
//!    before its Jan 1 (its base) or its first close falls in its first 10 days; years without enough history are
//!    dropped.
//!  - Year path: cumulative return in % at each slot = close(slot) / base − 1. The current year stops at its last close.
//!  - Average path: mean of the finished years' paths at each slot (the unfinished current year is its own overlay).
//!    smooth_path() is the 3-day Gaussian-weighted moving average shown on screen (σ = 1 day, ±1 day, renormalised).
//!  - Period [a, b] (inclusive slots): per-year return = close(b) / close(a − 1) − 1 (close(−1) = base). A year counts
//!    when its data covers the whole period. Win rate, mean / median / std, best / worst year use counted years.
//!  - Month return = period return of the month. Month averages use counted years; with exclude_outliers, years more
//!    than 1.5 σ from that month's mean are left out (month averages only).
//!  - Daily returns: close / previous close − 1 between consecutive trading days (gap > 7 days: none), dated by the
//!    later day. Weekday averages and σ(period) use those in the period; σ(global) all of them; ratio = σp / σg.
//!  - path_return = compounded change of the raw average path over the period; max_drawdown = largest drop of the raw
//!    average path inside the period (as wealth 1 + p); compounded = Π(1 + r_y) − 1; return_risk = mean / std.
//! All returns are in percent.
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

pub const SLOTS: usize = 366;

fn leap(m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2000, m, d).unwrap()
}
pub fn slot_of_md(month: u32, day: u32) -> usize {
    leap(month, day).ordinal0() as usize
}
pub fn slot_of(d: NaiveDate) -> usize {
    slot_of_md(d.month(), d.day())
}
/// Feb 29 of a common year gives Feb 28.
pub fn date_of_slot(slot: usize, year: i32) -> NaiveDate {
    let t = leap(1, 1) + chrono::Duration::days(slot.min(SLOTS - 1) as i64);
    NaiveDate::from_ymd_opt(year, t.month(), t.day()).unwrap_or_else(|| NaiveDate::from_ymd_opt(year, 2, 28).unwrap())
}
pub fn month_first_slot(m: u32) -> usize {
    slot_of_md(m, 1)
}
pub fn month_last_slot(m: u32) -> usize {
    let next = if m == 12 { leap(12, 31) } else { leap(m + 1, 1).pred_opt().unwrap() };
    next.ordinal0() as usize
}
pub fn month_of_slot(slot: usize) -> u32 {
    (leap(1, 1) + chrono::Duration::days(slot.min(SLOTS - 1) as i64)).month()
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Period {
    pub a: usize,
    pub b: usize,
}
impl Period {
    pub fn full() -> Period {
        Period { a: 0, b: SLOTS - 1 }
    }
    pub fn custom(a: usize, b: usize) -> Period {
        Period { a: a.min(b).min(SLOTS - 1), b: a.max(b).min(SLOTS - 1) }
    }
    /// Months overlapping the period, in order.
    pub fn months(&self) -> Vec<u32> {
        (month_of_slot(self.a)..=month_of_slot(self.b)).collect()
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyClose {
    pub date: NaiveDate,
    pub close: f64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YearData {
    pub year: i32,
    pub base: f64,
    /// SLOTS closes, carried forward; base before the first close.
    #[serde(skip)]
    pub close: Vec<f64>,
    /// Last slot covered (current year: slot of its last close).
    pub reach: usize,
    pub finished: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct DayReturn {
    pub date: NaiveDate,
    pub slot: usize,
    pub year: i32,
    pub r: f64,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dataset {
    pub symbol: String,
    pub years_requested: usize,
    pub today: Option<NaiveDate>,
    /// Base date of the oldest year.
    pub first: Option<NaiveDate>,
    /// Last close.
    pub last: Option<NaiveDate>,
    pub years: Vec<YearData>,
    #[serde(skip)]
    pub daily: Vec<DayReturn>,
}
impl Dataset {
    pub fn ok(&self) -> bool {
        !self.years.is_empty()
    }
    pub fn index(&self, year: i32) -> Option<usize> {
        self.years.iter().position(|y| y.year == year)
    }
}

pub fn build(input: &[DailyClose], n_years: usize, today: NaiveDate, symbol: &str) -> Dataset {
    let mut ds = Dataset { symbol: symbol.into(), years_requested: n_years, today: Some(today), ..Default::default() };
    let mut c: Vec<DailyClose> = input.iter().filter(|x| x.close.is_finite() && x.close > 0.0).cloned().collect();
    c.sort_by_key(|x| x.date);
    let mut u: Vec<DailyClose> = vec![];
    for x in c {
        match u.last_mut() {
            Some(l) if l.date == x.date => *l = x,
            _ => u.push(x),
        }
    }
    if u.is_empty() || n_years == 0 {
        return ds;
    }
    let last = u.last().unwrap().date;
    ds.last = Some(last);
    let last_year = today.year().min(last.year());
    for y in last_year - n_years as i32 + 1..=last_year {
        let jan1 = NaiveDate::from_ymd_opt(y, 1, 1).unwrap();
        let dec31 = NaiveDate::from_ymd_opt(y, 12, 31).unwrap();
        let it = u.partition_point(|x| x.date < jan1);
        let (base, base_date) = if it > 0 && (jan1 - u[it - 1].date).num_days() <= 10 {
            (u[it - 1].close, u[it - 1].date)
        } else if it < u.len() && u[it].date.year() == y && (u[it].date - jan1).num_days() <= 10 {
            (u[it].close, u[it].date)
        } else {
            continue;
        };
        let mut real = vec![f64::NAN; SLOTS];
        let mut last_slot: Option<usize> = None;
        for x in u[it..].iter().take_while(|x| x.date <= dec31) {
            let s = slot_of(x.date);
            real[s] = x.close;
            last_slot = Some(s);
        }
        let Some(ls) = last_slot else { continue };
        let mut cur = base;
        let close: Vec<f64> = real
            .iter()
            .map(|r| {
                if r.is_finite() {
                    cur = *r;
                }
                cur
            })
            .collect();
        let finished = last > dec31 || (last.year() == y && last.month() == 12 && last.day() >= 24 && today > dec31);
        if ds.first.is_none() {
            ds.first = Some(base_date);
        }
        ds.years.push(YearData { year: y, base, close, reach: if finished { SLOTS - 1 } else { ls }, finished });
    }
    if let Some(y0) = ds.years.first().map(|y| y.year) {
        let used: std::collections::HashSet<i32> = ds.years.iter().map(|y| y.year).collect();
        for i in 1..u.len() {
            let d = u[i].date;
            if d.year() < y0 || !used.contains(&d.year()) {
                continue;
            }
            if (d - u[i - 1].date).num_days() > 7 {
                continue; // gap in the data: no daily return
            }
            ds.daily.push(DayReturn { date: d, slot: slot_of(d), year: d.year(), r: (u[i].close / u[i - 1].close - 1.0) * 100.0 });
        }
    }
    ds
}

fn nan_to_none(v: &[f64]) -> Vec<Option<f64>> {
    v.iter().map(|x| x.is_finite().then_some(*x)).collect()
}

/// NaN after the year's reach.
pub fn year_path(ds: &Dataset, year: i32) -> Vec<f64> {
    let mut p = vec![f64::NAN; SLOTS];
    if let Some(i) = ds.index(year) {
        let y = &ds.years[i];
        for s in 0..=y.reach {
            p[s] = (y.close[s] / y.base - 1.0) * 100.0;
        }
    }
    p
}

/// Finished years only, NaN where none.
pub fn average_path(ds: &Dataset) -> Vec<f64> {
    let mut sum = vec![0.0; SLOTS];
    let mut n = vec![0usize; SLOTS];
    for y in ds.years.iter().filter(|y| y.finished) {
        for s in 0..=y.reach {
            sum[s] += (y.close[s] / y.base - 1.0) * 100.0;
            n[s] += 1;
        }
    }
    (0..SLOTS).map(|s| if n[s] > 0 { sum[s] / n[s] as f64 } else { f64::NAN }).collect()
}

pub fn smooth_path(path: &[f64], sigma: f64, hw: i64) -> Vec<f64> {
    let mut out = vec![f64::NAN; path.len()];
    for s in 0..path.len() {
        if !path[s].is_finite() {
            continue;
        }
        let (mut w, mut acc) = (0.0, 0.0);
        for k in -hw..=hw {
            let j = s as i64 + k;
            if j < 0 || j >= path.len() as i64 || !path[j as usize].is_finite() {
                continue;
            }
            let g = (-0.5 * (k * k) as f64 / (sigma * sigma)).exp();
            w += g;
            acc += g * path[j as usize];
        }
        out[s] = acc / w;
    }
    out
}

/// Compounded % change over [a, b].
pub fn path_change(p: &[f64], a: usize, b: usize) -> f64 {
    if b >= p.len() || !p[b].is_finite() {
        return f64::NAN;
    }
    let start = if a == 0 { 0.0 } else { p[a - 1] };
    if !start.is_finite() {
        return f64::NAN;
    }
    ((1.0 + p[b] / 100.0) / (1.0 + start / 100.0) - 1.0) * 100.0
}

/// Return of one year over [a, b] in %, NaN when not covered; counted = covers the whole period.
pub fn period_return(y: &YearData, a: usize, b: usize) -> (f64, bool) {
    if a > y.reach {
        return (f64::NAN, false);
    }
    let e = b.min(y.reach);
    let c0 = if a == 0 { y.base } else { y.close[a - 1] };
    ((y.close[e] / c0 - 1.0) * 100.0, b <= y.reach)
}

fn mean(v: &[f64]) -> f64 {
    if v.is_empty() { f64::NAN } else { v.iter().sum::<f64>() / v.len() as f64 }
}
fn stdev(v: &[f64]) -> f64 {
    if v.len() < 2 {
        return f64::NAN;
    }
    let m = mean(v);
    (v.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / (v.len() - 1) as f64).sqrt()
}
fn median(v: &[f64]) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = s.len();
    if n % 2 == 1 { s[n / 2] } else { 0.5 * (s[n / 2 - 1] + s[n / 2]) }
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct MonthStat {
    pub month: u32,
    pub mean: Option<f64>,
    pub n: usize,
}
fn month_stat(ds: &Dataset, m: u32, exclude: bool) -> MonthStat {
    let mut r: Vec<f64> = vec![];
    for y in &ds.years {
        let (x, counted) = period_return(y, month_first_slot(m), month_last_slot(m));
        if counted && x.is_finite() {
            r.push(x);
        }
    }
    if exclude && r.len() >= 4 {
        let (mu, sd) = (mean(&r), stdev(&r));
        if sd.is_finite() && sd > 0.0 {
            r.retain(|x| (x - mu).abs() <= 1.5 * sd);
        }
    }
    let mu = mean(&r);
    MonthStat { month: m, mean: mu.is_finite().then_some(mu), n: r.len() }
}
pub fn monthly_averages(ds: &Dataset, exclude: bool) -> Vec<MonthStat> {
    (1..=12).map(|m| month_stat(ds, m, exclude)).collect()
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct YearReturn {
    pub year: i32,
    pub ret: Option<f64>,
    pub counted: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub period: Period,
    pub years_counted: usize,
    pub positive: usize,
    pub negative: usize,
    /// Share of counted years with a positive return (0..1).
    pub win_rate: Option<f64>,
    pub path_return: Option<f64>,
    pub mean_return: Option<f64>,
    pub median_return: Option<f64>,
    pub std_return: Option<f64>,
    pub compounded: Option<f64>,
    pub return_risk: Option<f64>,
    /// Best / worst average month inside the period (outlier filter ignored).
    pub best: MonthStat,
    pub worst: MonthStat,
    /// Months of the period (outlier filter applied).
    pub months: Vec<MonthStat>,
    /// Mon..Fri mean daily return %.
    pub weekday: [Option<f64>; 5],
    pub weekday_n: [usize; 5],
    pub per_year: Vec<YearReturn>,
    pub sigma_period: Option<f64>,
    pub sigma_global: Option<f64>,
    pub vol_ratio: Option<f64>,
    /// -1 calmer than normal (< 0.95), 0 normal, +1 more volatile (> 1.05).
    pub vol_state: i32,
    pub max_drawdown: Option<f64>,
    pub best_year: YearReturn,
    pub worst_year: YearReturn,
}

pub fn vol_state(r: Option<f64>) -> i32 {
    match r {
        Some(r) if r < 0.95 => -1,
        Some(r) if r > 1.05 => 1,
        _ => 0,
    }
}

fn o(x: f64) -> Option<f64> {
    x.is_finite().then_some(x)
}

pub fn compute(ds: &Dataset, raw: &[f64], p: Period, exclude: bool) -> Stats {
    let mut st = Stats {
        period: p,
        years_counted: 0,
        positive: 0,
        negative: 0,
        win_rate: None,
        path_return: None,
        mean_return: None,
        median_return: None,
        std_return: None,
        compounded: None,
        return_risk: None,
        best: MonthStat::default(),
        worst: MonthStat::default(),
        months: vec![],
        weekday: [None; 5],
        weekday_n: [0; 5],
        per_year: vec![],
        sigma_period: None,
        sigma_global: None,
        vol_ratio: None,
        vol_state: 0,
        max_drawdown: None,
        best_year: YearReturn::default(),
        worst_year: YearReturn::default(),
    };
    if !ds.ok() {
        return st;
    }
    let mut rets = vec![];
    for y in &ds.years {
        let (r, counted) = period_return(y, p.a, p.b);
        let yr = YearReturn { year: y.year, ret: o(r), counted };
        st.per_year.push(yr);
        if counted && r.is_finite() {
            rets.push(r);
            if r > 0.0 {
                st.positive += 1;
            } else {
                st.negative += 1;
            }
            if st.best_year.ret.map(|b| r > b).unwrap_or(true) {
                st.best_year = yr;
            }
            if st.worst_year.ret.map(|w| r < w).unwrap_or(true) {
                st.worst_year = yr;
            }
        }
    }
    st.years_counted = rets.len();
    if !rets.is_empty() {
        st.win_rate = Some(st.positive as f64 / rets.len() as f64);
        st.compounded = Some((rets.iter().fold(1.0, |w, r| w * (1.0 + r / 100.0)) - 1.0) * 100.0);
    }
    let (m, md, sd) = (mean(&rets), median(&rets), stdev(&rets));
    st.mean_return = o(m);
    st.median_return = o(md);
    st.std_return = o(sd);
    if sd.is_finite() && sd > 0.0 {
        st.return_risk = Some(m / sd);
    }
    st.path_return = o(path_change(raw, p.a, p.b));
    for mo in p.months() {
        let ms = month_stat(ds, mo, exclude);
        st.months.push(ms);
        let plain = if exclude { month_stat(ds, mo, false) } else { ms };
        let Some(pm) = plain.mean else { continue };
        if st.best.mean.map(|b| pm > b).unwrap_or(true) {
            st.best = plain;
        }
        if st.worst.mean.map(|w| pm < w).unwrap_or(true) {
            st.worst = plain;
        }
    }
    let (mut all, mut inp) = (vec![], vec![]);
    let mut wd: [Vec<f64>; 5] = Default::default();
    for d in &ds.daily {
        all.push(d.r);
        if d.slot < p.a || d.slot > p.b {
            continue;
        }
        inp.push(d.r);
        let w = d.date.weekday().number_from_monday() as usize;
        if (1..=5).contains(&w) {
            wd[w - 1].push(d.r);
        }
    }
    for i in 0..5 {
        st.weekday[i] = o(mean(&wd[i]));
        st.weekday_n[i] = wd[i].len();
    }
    let (sg, sp) = (stdev(&all), stdev(&inp));
    st.sigma_global = o(sg);
    st.sigma_period = o(sp);
    if sg.is_finite() && sg > 0.0 {
        st.vol_ratio = o(sp / sg);
    }
    st.vol_state = vol_state(st.vol_ratio);
    // max drawdown on the raw average path inside the period (wealth 1 + p, starting at the close before it)
    let w0 = if p.a == 0 { 1.0 } else { raw.get(p.a - 1).filter(|x| x.is_finite()).map(|x| 1.0 + x / 100.0).unwrap_or(f64::NAN) };
    if w0.is_finite() {
        let (mut peak, mut dd, mut any) = (w0, 0.0f64, false);
        for s in p.a..=p.b.min(raw.len().saturating_sub(1)) {
            if !raw[s].is_finite() {
                continue;
            }
            let w = 1.0 + raw[s] / 100.0;
            peak = peak.max(w);
            dd = dd.min((w / peak - 1.0) * 100.0);
            any = true;
        }
        if any {
            st.max_drawdown = Some(dd); // no average path in the period (no finished year): unknown, not 0
        }
    }
    st
}

// ------------------------------------------------------------------------------------------------ service
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Paths {
    pub dataset: Dataset,
    /// Raw average path (finished years), SLOTS values (null where none).
    pub average: Vec<Option<f64>>,
    /// The on-screen 3-day smoothing of it.
    pub smooth: Vec<Option<f64>>,
    /// Year → its path (null after its reach).
    pub years: Vec<(i32, Vec<Option<f64>>)>,
    pub monthly: Vec<MonthStat>,
    pub monthly_filtered: Vec<MonthStat>,
    pub error: String,
    pub stale: bool,
    /// Number of daily closes loaded (20 years asked).
    pub closes: usize,
}

/// Daily closes of `symbol` for the last `years` calendar years plus the month before (base of the first year), from
/// Yahoo daily bars (explicit period1/period2: range=max would thin to monthly bars), dated by exchange-local session.
pub async fn load_history(symbol: &str, years: usize) -> (Vec<DailyClose>, String, bool) {
    let today = chrono::Local::now().date_naive();
    let from = NaiveDate::from_ymd_opt(today.year() - years as i32, 12, 1).unwrap();
    let t0 = from.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
    let t1 = chrono::Utc::now().timestamp() + 86400;
    let s = dw_market::candles::candles_between(symbol, "1d", t0, t1).await;
    let out = s.bars.iter().map(|b| DailyClose { date: dw_market::candles::session_day(&s.timezone, b.t), close: b.c }).collect();
    let err = if s.ok() { String::new() } else if s.error.is_empty() { dw_core::i18n::tr("seasonal", "no data") } else { s.error.clone() };
    (out, err, s.stale)
}

/// symbol, years, today, number of closes, last close (bits): the same answer gives the same dataset.
type Key = (String, usize, NaiveDate, usize, u64);
fn cache() -> &'static parking_lot::Mutex<Option<(Key, std::sync::Arc<Dataset>, std::sync::Arc<Vec<f64>>)>> {
    static C: std::sync::OnceLock<parking_lot::Mutex<Option<(Key, std::sync::Arc<Dataset>, std::sync::Arc<Vec<f64>>)>>> = std::sync::OnceLock::new();
    C.get_or_init(Default::default)
}

async fn dataset(symbol: &str, years: usize) -> (std::sync::Arc<Dataset>, std::sync::Arc<Vec<f64>>, String, bool, usize) {
    let today = chrono::Local::now().date_naive();
    // 20 years are always loaded (one cached answer for 10, 15 and 20), the dataset keeps `years`
    let (closes, err, stale) = load_history(symbol, 20).await;
    let n = closes.len();
    let key = (symbol.to_string(), years, today, closes.len(), closes.last().map(|c| c.close.to_bits()).unwrap_or(0));
    if let Some((k, d, p)) = cache().lock().as_ref() {
        if *k == key {
            return (d.clone(), p.clone(), err, stale, n);
        }
    }
    let sym = symbol.to_string();
    let (d, p) = tokio::task::spawn_blocking(move || {
        let d = build(&closes, years, today, &sym);
        let p = average_path(&d);
        (d, p)
    })
    .await
    .unwrap_or_default();
    let (d, p) = (std::sync::Arc::new(d), std::sync::Arc::new(p));
    *cache().lock() = Some((key, d.clone(), p.clone()));
    (d, p, err, stale, n)
}

/// The dataset, paths and monthly averages of a symbol over `years` years.
pub async fn paths(symbol: &str, years: usize) -> Paths {
    let (d, avg, error, stale, closes) = dataset(symbol, years).await;
    let smooth = smooth_path(&avg, 1.0, 1);
    Paths {
        years: d.years.iter().map(|y| (y.year, nan_to_none(&year_path(&d, y.year)))).collect(),
        monthly: monthly_averages(&d, false),
        monthly_filtered: monthly_averages(&d, true),
        average: nan_to_none(&avg),
        smooth: nan_to_none(&smooth),
        dataset: (*d).clone(),
        error,
        stale,
        closes,
    }
}

/// Statistics of a period for a symbol over `years` years.
pub async fn stats(symbol: &str, years: usize, p: Period, exclude: bool) -> Stats {
    let (d, avg, _, _, _) = dataset(symbol, years).await;
    tokio::task::spawn_blocking(move || compute(&d, &avg, p, exclude)).await.unwrap()
}
