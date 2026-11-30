//! Port of quant-terminal public/lib/seasonals.js (MIT, Copyright (c) 2026 Lewis Jackson) through the Qt port
//! src/charts/core/Seasonals.{h,cpp}. Seasonals: how a symbol moved through each calendar year, from daily bars (UTC
//! dates). Each year's path is measured from the previous year's last close, so 1 January's move counts.
use crate::core::series::{utc_date, utc_seconds};
use crate::core::types::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// day of year (1 = 1 January), % from the base
#[derive(Clone, Copy, Debug)]
pub struct Point {
    pub doy: i64,
    pub pct: f64,
}
#[derive(Clone, Debug)]
pub struct Year {
    pub year: i64,
    pub points: Vec<Point>,
    /// last point's pct
    pub total: f64,
    /// the whole year is held: chained to the year before, ends after day 350, not this year
    pub complete: bool,
}
#[derive(Clone, Debug)]
pub struct MonthRow {
    pub year: i64,
    /// % move of each month, NaN = no bar that month (JS null)
    pub months: [f64; 12],
    pub total: f64,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct MonthAvg {
    /// false = JS null (no year has that month)
    pub valid: bool,
    pub avg: f64,
    pub up_pct: f64,
    pub n: i64,
}
#[derive(Clone, Debug, Default)]
pub struct SeasonalsResult {
    pub years: Vec<Year>,
    pub monthly: Vec<MonthRow>,
    /// 366 days (doy 1..366) when complete_years > 0, else empty
    pub average: Vec<Point>,
    pub month_avg: [MonthAvg; 12],
    pub complete_years: i64,
}

fn day_of_year(t: i64) -> i64 {
    let (y, m, d) = utc_date(t);
    (utc_seconds(y, m, d) - utc_seconds(y, 0, 1)) / 86400 + 1
}

/// this_year: the current UTC year (0 = read the clock). A year equal to it is never complete.
pub fn seasonals(bars: &[Bar], this_year: i64) -> SeasonalsResult {
    let mut by_year: BTreeMap<i64, Vec<Bar>> = BTreeMap::new();
    for b in bars {
        by_year.entry(utc_date(b.time).0).or_default().push(*b);
    }
    let this_year = if this_year == 0 { chrono::Utc::now().format("%Y").to_string().parse().unwrap_or(0) } else { this_year };
    let years_list: Vec<i64> = by_year.keys().copied().collect();
    let mut res = SeasonalsResult::default();
    for (k, &y) in years_list.iter().enumerate() {
        let rows = &by_year[&y];
        let has_prev = k > 0 && years_list[k - 1] == y - 1;
        let base = if has_prev { by_year[&(y - 1)].last().unwrap().close } else { rows[0].open };
        let points: Vec<Point> = rows.iter().map(|b| Point { doy: day_of_year(b.time), pct: (b.close / base - 1.0) * 100.0 }).collect();
        // complete = we hold the whole year (starts within the first week, and it's not the current year)
        let complete = y != this_year && has_prev && day_of_year(rows.last().unwrap().time) > 350;
        let total = points.last().map(|p| p.pct).unwrap_or(NAN);
        res.years.push(Year { year: y, points, total, complete });
        let mut months = [NAN; 12];
        let mut last = base;
        for (m, slot) in months.iter_mut().enumerate() {
            let Some(close) = rows.iter().filter(|b| utc_date(b.time).1 == m as i64).last().map(|b| b.close) else { continue };
            *slot = (close / last - 1.0) * 100.0;
            last = close;
        }
        res.monthly.push(MonthRow { year: y, months, total });
    }
    // Average path over complete years: each year sampled per day of year, carrying the last value over weekends
    // and holidays.
    let done: Vec<&Year> = res.years.iter().filter(|y| y.complete).collect();
    if !done.is_empty() {
        let sampled: Vec<[f64; 367]> = done
            .iter()
            .map(|y| {
                let mut out = [NAN; 367];
                let mut i = 0;
                let mut cur = 0.0;
                for d in 1..=366 {
                    while i < y.points.len() && y.points[i].doy <= d {
                        cur = y.points[i].pct;
                        i += 1;
                    }
                    out[d as usize] = cur;
                }
                out
            })
            .collect();
        for d in 1..=366usize {
            let s: f64 = sampled.iter().map(|x| x[d]).sum();
            res.average.push(Point { doy: d as i64, pct: s / sampled.len() as f64 });
        }
    }
    for m in 0..12 {
        let (mut sum, mut n, mut up) = (0.0, 0, 0);
        for r in &res.monthly {
            let v = r.months[m];
            if v.is_nan() {
                continue;
            }
            sum += v;
            n += 1;
            if v > 0.0 {
                up += 1;
            }
        }
        if n > 0 {
            res.month_avg[m] = MonthAvg { valid: true, avg: sum / n as f64, up_pct: up as f64 / n as f64 * 100.0, n };
        }
    }
    res.complete_years = done.len() as i64;
    res
}

impl SeasonalsResult {
    /// the JS object: { years, monthly, average, monthAvg, completeYears }
    pub fn to_json(&self) -> Value {
        let pts = |p: &[Point]| p.iter().map(|x| json!({ "doy": x.doy, "pct": jnum(x.pct) })).collect::<Vec<_>>();
        json!({
            "years": self.years.iter().map(|y| json!({ "year": y.year, "points": pts(&y.points), "total": jnum(y.total), "complete": y.complete })).collect::<Vec<_>>(),
            "monthly": self.monthly.iter().map(|r| json!({ "year": r.year, "months": r.months.iter().map(|&v| jnum(v)).collect::<Vec<_>>(), "total": jnum(r.total) })).collect::<Vec<_>>(),
            "average": pts(&self.average),
            "monthAvg": self.month_avg.iter().map(|a| if a.valid { json!({ "avg": jnum(a.avg), "upPct": jnum(a.up_pct), "n": a.n }) } else { Value::Null }).collect::<Vec<_>>(),
            "completeYears": self.complete_years,
        })
    }
}
