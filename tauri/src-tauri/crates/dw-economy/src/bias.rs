//! Economic biases (the widgets of the Bias category): the monetary bias of the eight majors' central banks with the
//! pairs' rate differential, and the economic surprise index of the eight currencies. Deterministic rules; every input
//! is in the answer so the widgets can show why.
//!
//! MONETARY (bias.monetary), per bank, from banks.rs (market-implied path and its 31-day history; where that history
//! doesn't reach back, from this module's own daily ledger of the paths, data/macro/bias-paths.json):
//!   path    implied change of the policy rate by the horizon (the last priced meeting within 6 months), bp
//!   week    how much that path was repriced in 7 days (implied rate at the horizon now minus then), bp
//!   month   the same over 30 days
//!   LEVEL = clamp(path / 100, ±1)        MOMENTUM = clamp(mean(week, month) / 25, ±1)
//!   SCORE = 100 × (0.6 LEVEL + 0.4 MOMENTUM) (LEVEL alone without a history); HAWKISH ≥ 15, DOVISH ≤ −15.
//!   A pair BASE/QUOTE: (SCORE base − SCORE quote) / 2; carry = policy rate base − quote. BULLISH ≥ 15, BEARISH ≤ −15.
//!
//! SURPRISE (bias.surprise), per currency, from the recorded calendar (dw-news; weeks are recorded as the app runs):
//!   releases with an actual and a forecast; speeches, rate decisions, auctions, energy inventories, money aggregates
//!   and CFTC positions left out. z = oriented surprise / scale, clamped to ±3: oriented so that + is good for the currency
//!   (unemployment and claims inverted, inflation as published: hotter = +, as the calendar reads it); scale = a quarter
//!   of the economists' range, else the robust spread of the indicator's own past surprises (4 or more), else a typical
//!   step of its kind. INDEX(t) = 100 × tanh(Σ w·d·z / (Σ w·d + 2)) over the 90 days before t, w = 1 high / 0.5
//!   medium / 0.25 low (the source rates many a market mover low), d = ½^(age / 30 days): recent surprises weigh more, and a handful of releases moves it less than many.
use crate::banks::{self, Bank};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use dw_news::calendar::{self, Event, Impact};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const MAJORS: [&str; 8] = ["USD", "EUR", "GBP", "JPY", "CHF", "CAD", "AUD", "NZD"];
/// Market order of the pairs: the base is the currency higher in this list (EUR/USD, GBP/JPY, AUD/NZD…).
const PRIORITY: [&str; 8] = ["EUR", "GBP", "AUD", "NZD", "USD", "CAD", "CHF", "JPY"];

fn fin(v: f64) -> Option<f64> {
    v.is_finite().then_some(v)
}
fn label(score: i32, up: &'static str, down: &'static str) -> &'static str {
    if score >= 15 {
        up
    } else if score <= -15 {
        down
    } else {
        "NEUTRAL"
    }
}

/// The 28 pairs (base, quote) in market order.
pub fn pairs() -> Vec<(&'static str, &'static str)> {
    let mut out = vec![];
    for (i, a) in PRIORITY.iter().enumerate() {
        for b in &PRIORITY[i + 1..] {
            out.push((*a, *b));
        }
    }
    out
}

// ------------------------------------------------------------------------------------------------ monetary
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonetaryRow {
    pub ccy: String,
    /// "FED", "ECB"…
    pub bank: String,
    pub code: String,
    pub rate: Option<f64>,
    pub rate_text: String,
    pub priced: bool,
    /// The last priced meeting within 6 months (the path's horizon).
    pub horizon: Option<NaiveDate>,
    pub meetings: usize,
    pub next_meeting: Option<NaiveDate>,
    /// Implied change at the next meeting, bp.
    pub next_bp: Option<f64>,
    /// Implied change by the horizon, bp.
    pub path_bp: Option<f64>,
    /// Repricing of the path at the horizon over 7 / 30 days, bp (+ = more hikes or fewer cuts).
    pub week_bp: Option<f64>,
    pub month_bp: Option<f64>,
    pub level: Option<f64>,
    pub momentum: Option<f64>,
    /// −100 (very dovish) … +100 (very hawkish).
    pub score: Option<i32>,
    /// "HAWKISH" | "DOVISH" | "NEUTRAL" | "" (not priced)
    pub label: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairRow {
    pub pair: String,
    pub base: String,
    pub quote: String,
    /// −100 (the quote's bank the more hawkish) … +100.
    pub score: Option<i32>,
    /// Policy rate base − quote, %.
    pub carry: Option<f64>,
    /// Path base − path quote, bp.
    pub path_diff: Option<f64>,
    /// "BULLISH" | "BEARISH" | "NEUTRAL" | ""
    pub label: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Monetary {
    pub rows: Vec<MonetaryRow>,
    pub pairs: Vec<PairRow>,
    pub priced: usize,
}

/// The bias's own ledger: each priced bank's implied path once a day (paths::data("macro")/bias-paths.json, 45 days),
/// keyed by meeting date. The sources' histories don't all reach a month back (the BoE's and the ECB's curves cover
/// the current month, the BoJ's and the BoC's are the snapshots this app took): the repricing falls back on it.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Snap {
    pub day: NaiveDate,
    /// currency → (meeting's decision day, implied policy rate after it, %)
    pub paths: HashMap<String, Vec<(NaiveDate, f64)>>,
}
const LEDGER_DAYS: i64 = 45;

/// Today's entry written (replaced) from the priced banks; entries older than LEDGER_DAYS dropped. True if it changed.
pub fn record(ledger: &mut Vec<Snap>, list: &[Bank], today: NaiveDate) -> bool {
    let paths: HashMap<String, Vec<(NaiveDate, f64)>> = list
        .iter()
        .filter(|b| MAJORS.contains(&b.currency.as_str()) && b.priced && !b.path.is_empty())
        .map(|b| (b.currency.clone(), b.path.iter().filter(|p| p.rate.is_finite()).map(|p| (p.meeting.decision, p.rate)).collect()))
        .collect();
    let before = ledger.clone();
    ledger.retain(|s| (today - s.day).num_days() <= LEDGER_DAYS && s.day != today);
    if !paths.is_empty() {
        ledger.push(Snap { day: today, paths });
    } else if let Some(old) = before.iter().find(|s| s.day == today) {
        ledger.push(old.clone());
    }
    ledger.sort_by_key(|s| s.day);
    *ledger != before
}

/// The ledger's rate for the meeting decided on `decision`, on the entry nearest `day` (within `tol` days, not today).
fn ledger_at(ledger: &[Snap], ccy: &str, decision: NaiveDate, day: NaiveDate, today: NaiveDate, tol: i64) -> Option<f64> {
    ledger
        .iter()
        .filter(|s| s.day < today && (s.day - day).num_days().abs() <= tol)
        .filter_map(|s| s.paths.get(ccy)?.iter().find(|(d, _)| *d == decision).map(|(_, v)| ((s.day - day).num_days().abs(), *v)))
        .min_by_key(|(d, _)| *d)
        .map(|(_, v)| v)
}

fn ledger_file() -> std::path::PathBuf { dw_core::paths::data("macro").join("bias-paths.json") }
fn load_ledger() -> Vec<Snap> {
    std::fs::read(ledger_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// The sample of the history nearest to t (within `tol`), with a finite level at meeting k.
fn level_at(b: &Bank, k: usize, t: DateTime<Utc>, tol: Duration) -> Option<f64> {
    b.history
        .iter()
        .filter(|s| (s.t - t).abs() <= tol)
        .filter_map(|s| s.levels.get(k).copied().filter(|v| v.is_finite()).map(|v| ((s.t - t).num_seconds().abs(), v)))
        .min_by_key(|(d, _)| *d)
        .map(|(_, v)| v)
}

pub fn monetary_row(b: &Bank, today: NaiveDate, now: DateTime<Utc>, ledger: &[Snap]) -> MonetaryRow {
    let mut row = MonetaryRow {
        ccy: b.currency.clone(), bank: b.id.clone(), code: b.code.clone(), rate: fin(b.rate), rate_text: b.rate_text.clone(), priced: b.priced,
        horizon: None, meetings: 0, next_meeting: b.next_meeting().map(|m| m.decision), next_bp: None, path_bp: None, week_bp: None, month_bp: None,
        level: None, momentum: None, score: None, label: String::new(),
    };
    if !b.priced || b.path.is_empty() || !b.rate.is_finite() {
        return row;
    }
    let limit = today + Duration::days(183);
    let k = b.path.iter().rposition(|p| p.meeting.decision <= limit).unwrap_or(0);
    row.horizon = Some(b.path[k].meeting.decision);
    row.meetings = k + 1;
    row.next_bp = fin(b.path[0].bp);
    row.path_bp = fin((b.path[k].rate - b.rate) * 100.0);
    // repricing: the history's latest sample against the one a week / a month before it (one method at both ends)
    if let Some(last) = b.history.iter().filter(|s| s.levels.get(k).map(|v| v.is_finite()).unwrap_or(false)).map(|s| s.t).max() {
        let lv = level_at(b, k, last, Duration::hours(1));
        let at = |days: i64, tol: i64| level_at(b, k, last - Duration::days(days), Duration::days(tol));
        if let Some(lv) = lv {
            row.week_bp = at(7, 2).map(|v| (lv - v) * 100.0);
            // the history spans 31 days: a month back is its first days
            row.month_bp = at(30, 4).map(|v| (lv - v) * 100.0);
        }
    }
    // what the source's history doesn't reach, from the ledger (the same meeting's implied rate then and now)
    let from_ledger = |days: i64, tol: i64| {
        let p = &b.path[k];
        ledger_at(ledger, &b.currency, p.meeting.decision, today - Duration::days(days), today, tol).map(|v| (p.rate - v) * 100.0).filter(|v| v.is_finite())
    };
    if row.week_bp.is_none() {
        row.week_bp = from_ledger(7, 2);
    }
    if row.month_bp.is_none() {
        row.month_bp = from_ledger(30, 4);
    }
    let _ = now;
    let level = row.path_bp.map(|p| (p / 100.0).clamp(-1.0, 1.0));
    let mom = match (row.week_bp, row.month_bp) {
        (Some(w), Some(m)) => Some((w + m) / 2.0),
        (Some(w), None) => Some(w),
        (None, Some(m)) => Some(m),
        _ => None,
    }
    .map(|v| (v / 25.0).clamp(-1.0, 1.0));
    row.level = level;
    row.momentum = mom;
    row.score = level.map(|l| (100.0 * match mom { Some(m) => 0.6 * l + 0.4 * m, None => l }).round() as i32);
    row.label = row.score.map(|s| label(s, "HAWKISH", "DOVISH")).unwrap_or("").into();
    row
}

pub fn monetary_of(list: &[Bank], today: NaiveDate, now: DateTime<Utc>, ledger: &[Snap]) -> Monetary {
    let rows: Vec<MonetaryRow> = MAJORS
        .iter()
        .filter_map(|c| list.iter().find(|b| b.currency == *c))
        .map(|b| monetary_row(b, today, now, ledger))
        .collect();
    let by: HashMap<&str, &MonetaryRow> = rows.iter().map(|r| (r.ccy.as_str(), r)).collect();
    let pairs = pairs()
        .into_iter()
        .map(|(a, q)| {
            let (ra, rq) = (by.get(a), by.get(q));
            let score = match (ra.and_then(|r| r.score), rq.and_then(|r| r.score)) {
                (Some(x), Some(y)) => Some(((x - y) as f64 / 2.0).round() as i32),
                _ => None,
            };
            PairRow {
                pair: format!("{a}/{q}"), base: a.into(), quote: q.into(), score,
                carry: match (ra.and_then(|r| r.rate), rq.and_then(|r| r.rate)) { (Some(x), Some(y)) => Some(x - y), _ => None },
                path_diff: match (ra.and_then(|r| r.path_bp), rq.and_then(|r| r.path_bp)) { (Some(x), Some(y)) => Some(x - y), _ => None },
                label: score.map(|s| label(s, "BULLISH", "BEARISH")).unwrap_or("").into(),
            }
        })
        .collect();
    let priced = rows.iter().filter(|r| r.score.is_some()).count();
    Monetary { rows, pairs, priced }
}

pub fn monetary() -> Monetary {
    banks::ensure_loaded();
    let list = banks::banks();
    let today = chrono::Local::now().date_naive();
    let mut ledger = load_ledger();
    if record(&mut ledger, &list, today) {
        let _ = dw_core::paths::write_atomic(&ledger_file(), &serde_json::to_vec(&ledger).unwrap_or_default());
    }
    monetary_of(&list, today, Utc::now(), &ledger)
}

// ------------------------------------------------------------------------------------------------ surprise
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    pub time: DateTime<Utc>,
    pub title: String,
    /// "High" | "Medium" | "Low"
    pub impact: String,
    pub actual: String,
    pub forecast: String,
    pub surprise: String,
    /// Oriented, scaled surprise, ±3.
    pub z: f64,
    /// "range" | "history" | "typical": what the surprise was divided by.
    pub scale: String,
    /// This release's share of the index's weight now, 0–1.
    pub weight: f64,
    /// Lower is better for the currency (unemployment, claims): the sign of z is the opposite of the surprise's.
    pub inverted: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SurpriseRow {
    pub ccy: String,
    /// −100 … +100; None without any release in the window.
    pub value: Option<f64>,
    pub week_ago: Option<f64>,
    pub month_ago: Option<f64>,
    /// Releases in the 90-day window, and how many beat / missed.
    pub count: usize,
    pub beats: usize,
    pub misses: usize,
    /// The latest releases, newest first (12 at most).
    pub releases: Vec<Release>,
    /// One value a day, aligned with Surprise::dates.
    pub history: Vec<Option<f64>>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Surprise {
    pub dates: Vec<NaiveDate>,
    pub rows: Vec<SurpriseRow>,
    /// The first recorded calendar week, and how many are recorded: the index only knows what the app recorded.
    pub since: Option<NaiveDate>,
    pub weeks: usize,
}

const WINDOW_DAYS: i64 = 90;
const HALF_LIFE_DAYS: f64 = 30.0;
const HISTORY_DAYS: i64 = 90;

/// Left out: talks, rate decisions (the monetary bias has them), auctions, energy inventories.
const DAMPING: f64 = 2.0;

fn excluded(e: &Event) -> bool {
    if e.is_speech() {
        return true;
    }
    let t = e.title.to_lowercase();
    // money aggregates and positions are not the economy surprising (the low-impact releases bring them in)
    const OUT: [&str; 20] = [
        "auction", "inventories", "storage", "funds rate", "refinancing rate", "bank rate", "cash rate", "overnight rate", "policy rate",
        "deposit facility", "rate statement", "monetary policy", "rate decision", "votes",
        "money stock", "money supply", "monetary base", "bank lending", "private loans", "cftc",
    ];
    OUT.iter().any(|w| t.contains(w))
}
/// Lower is better for the currency.
fn inverted(e: &Event) -> bool {
    let t = e.title.to_lowercase();
    ["unemployment rate", "unemployment claims", "jobless claims", "claimant count", "continuing claims", "initial claims"].iter().any(|w| t.contains(w))
}
fn weight(i: Impact) -> f64 {
    match i {
        Impact::High => 1.0,
        Impact::Medium => 0.5,
        // the calendar's source rates many a market mover low (ZEW, final CPI, euro-area industry): they count, lightly
        Impact::Low => 0.25,
        _ => 0.0,
    }
}
fn tick(e: &Event) -> f64 {
    10f64.powi(-e.actual.decimals.max(e.forecast.decimals).max(0))
}
/// A typical step of the indicator's kind (no range, too little history): its unit of the surprise.
fn typical(e: &Event) -> f64 {
    let f = e.forecast.v.abs().max(if e.previous.num() { e.previous.v.abs() } else { 0.0 });
    let s = match e.actual.suffix.as_str() {
        "%" => if f < 2.0 { 0.1 } else { 0.2 },
        "K" | "M" | "B" | "T" => (f * 0.15).max(tick(e)),
        _ if (30.0..=70.0).contains(&e.forecast.v) => 1.0, // diffusion indexes (PMI…)
        _ => (f * 0.05).max(tick(e)),
    };
    s.max(tick(e) * 0.5)
}
fn robust_spread(xs: &[f64]) -> f64 {
    let mut a: Vec<f64> = xs.iter().map(|x| x.abs()).collect();
    a.sort_by(|x, y| x.partial_cmp(y).unwrap());
    let m = a[a.len() / 2];
    m * 1.4826
}

struct Scored {
    ccy: String,
    t: DateTime<Utc>,
    w: f64,
    z: f64,
    release: Release,
}

fn score_events(mut evs: Vec<Event>) -> Vec<Scored> {
    evs.sort_by_key(|e| e.time);
    let mut past: HashMap<String, Vec<f64>> = HashMap::new();
    let mut out = vec![];
    for e in evs {
        if !MAJORS.contains(&e.currency.as_str()) || excluded(&e) {
            continue;
        }
        let s = e.surprise();
        if !s.is_finite() {
            continue;
        }
        let w = weight(e.impact);
        let hist = past.entry(e.series_key.clone()).or_default();
        let (scale, from) = if e.has_range() && e.low.suffix == e.actual.suffix && e.high.v > e.low.v {
            (((e.high.v - e.low.v) / 4.0).max(tick(&e) * 0.5), "range")
        } else if hist.len() >= 4 && robust_spread(hist) > 0.0 {
            (robust_spread(hist).max(tick(&e) * 0.5), "history")
        } else {
            (typical(&e), "typical")
        };
        hist.push(s);
        if w == 0.0 {
            continue;
        }
        let inv = inverted(&e);
        let z = ((if inv { -s } else { s }) / scale).clamp(-3.0, 3.0);
        out.push(Scored {
            ccy: e.currency.clone(),
            t: e.time,
            w,
            z,
            release: Release {
                time: e.time, title: e.title.clone(), impact: match e.impact { Impact::High => "High", Impact::Medium => "Medium", _ => "Low" }.into(),
                actual: e.actual.text.clone(), forecast: e.forecast.text.clone(), surprise: e.surprise_text(), z, scale: from.into(), weight: 0.0,
                inverted: inv,
            },
        });
    }
    out
}

fn decay(age_days: f64) -> f64 {
    0.5f64.powf(age_days / HALF_LIFE_DAYS)
}
/// The index at t from the scored releases of one currency (oldest first).
fn index_at(rel: &[&Scored], t: DateTime<Utc>) -> Option<f64> {
    let (mut num, mut den, mut n) = (0.0, 0.0, 0);
    for r in rel {
        if r.t > t {
            break;
        }
        let age = (t - r.t).num_seconds() as f64 / 86400.0;
        if age > WINDOW_DAYS as f64 {
            continue;
        }
        let wd = r.w * decay(age);
        num += wd * r.z;
        den += wd;
        n += 1;
    }
    // + DAMPING: as many neutral releases (high, fresh) in the sum, so that a couple of releases move it little
    (n > 0).then(|| 100.0 * (num / (den + DAMPING)).tanh())
}

pub fn surprise_of(evs: Vec<Event>, now: DateTime<Utc>, since: Option<NaiveDate>, weeks: usize) -> Surprise {
    let scored = score_events(evs);
    let today = now.date_naive();
    let dates: Vec<NaiveDate> = (0..HISTORY_DAYS).rev().map(|k| today - Duration::days(k)).collect();
    let end_of = |d: NaiveDate| -> DateTime<Utc> {
        if d == today { now } else { d.and_hms_opt(23, 59, 59).unwrap().and_utc() }
    };
    let rows = MAJORS
        .iter()
        .map(|c| {
            let rel: Vec<&Scored> = scored.iter().filter(|s| s.ccy == *c).collect();
            let history: Vec<Option<f64>> = dates.iter().map(|d| index_at(&rel, end_of(*d))).collect();
            let inwin: Vec<&&Scored> = rel.iter().filter(|s| s.t <= now && (now - s.t).num_days() <= WINDOW_DAYS).collect();
            let total: f64 = inwin.iter().map(|s| s.w * decay((now - s.t).num_seconds() as f64 / 86400.0)).sum::<f64>() + 1.0;
            let releases = inwin
                .iter()
                .rev()
                .take(12)
                .map(|s| {
                    let mut r = s.release.clone();
                    r.weight = s.w * decay((now - s.t).num_seconds() as f64 / 86400.0) / total;
                    r
                })
                .collect();
            let back = |days: i64| history.get(history.len().saturating_sub(1 + days as usize)).copied().flatten();
            SurpriseRow {
                ccy: c.to_string(),
                value: history.last().copied().flatten(),
                week_ago: back(7),
                month_ago: back(30),
                count: inwin.len(),
                beats: inwin.iter().filter(|s| s.z > 0.0).count(),
                misses: inwin.iter().filter(|s| s.z < 0.0).count(),
                releases,
                history,
            }
        })
        .collect();
    Surprise { dates, rows, since, weeks }
}

pub fn surprise() -> Surprise {
    let now = Utc::now();
    let evs = calendar::events_between(now - Duration::days(WINDOW_DAYS + HISTORY_DAYS + 7), now + Duration::minutes(1));
    let weeks = calendar::recorded_weeks();
    surprise_of(evs, now, weeks.first().copied(), weeks.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use dw_news::value::Value;

    fn ev(ccy: &str, title: &str, t: DateTime<Utc>, actual: f64, forecast: f64, suffix: &str, impact: Impact) -> Event {
        Event {
            key: format!("{ccy}|{title}|{t}"), series_key: format!("{ccy}|{title}"), time: t, currency: ccy.into(), title: title.into(), impact,
            actual: Value::with(actual, suffix, 1), forecast: Value::with(forecast, suffix, 1), ..Default::default()
        }
    }

    fn bank(id: &str, ccy: &str, rate: f64, steps: &[f64], then: &[(i64, f64)]) -> Bank {
        use crate::banks::{MeetingDate, OddsSample, PathPoint};
        use crate::solver::Odds;
        let today = chrono::Local::now().date_naive();
        let mut b = Bank::new(id, id, id, "", ccy, "", "", "");
        b.rate = rate;
        b.overnight = rate;
        b.priced = true;
        let mut r = rate;
        for (i, s) in steps.iter().enumerate() {
            r += s / 100.0;
            let d = today + Duration::days(45 * (i as i64 + 1));
            b.path.push(PathPoint { meeting: MeetingDate { decision: d, first: d, verified: true }, rate: r, bp: *s, odds: Odds::default() });
        }
        let now = Utc::now();
        // the history: the path's levels shifted by `bp` at `days` ago (+ = the market priced more hikes since)
        for (days, bp) in then.iter().chain(&[(0, 0.0)]) {
            let levels = b.path.iter().map(|p| p.rate - bp / 100.0).collect();
            b.history.push(OddsSample { t: now - Duration::days(*days), meetings: vec![], levels });
        }
        b
    }

    #[test]
    fn monetary_scores_and_pairs() {
        let today = chrono::Local::now().date_naive();
        let now = Utc::now();
        // Fed: 3 cuts of 25 within 6 months (4 meetings at 45-day steps), repriced 20 bp dovish over the month
        // ECB: on hold, nothing repriced; BoJ: one hike, repriced 10 bp hawkish this week
        let list = vec![
            bank("FED", "USD", 4.0, &[-25.0, -25.0, -25.0, 0.0, -25.0], &[(30, -20.0), (7, -5.0)]),
            bank("ECB", "EUR", 2.0, &[0.0, 0.0, 0.0], &[(30, 0.0), (7, 0.0)]),
            bank("BOJ", "JPY", 0.5, &[25.0, 0.0], &[(7, 10.0)]),
        ];
        let m = monetary_of(&list, today, now, &[]);
        let fed = m.rows.iter().find(|r| r.ccy == "USD").unwrap();
        assert_eq!(fed.meetings, 4, "the 5th meeting (225 days) is past the 6-month horizon");
        assert_eq!(fed.path_bp.map(|v| v.round()), Some(-75.0));
        assert_eq!(fed.week_bp.map(|v| v.round()), Some(-5.0));
        assert_eq!(fed.month_bp.map(|v| v.round()), Some(-20.0));
        // 100 × (0.6 × -0.75 + 0.4 × (-12.5 / 25)) = -65
        assert_eq!(fed.score, Some(-65));
        assert_eq!(fed.label, "DOVISH");
        let boj = m.rows.iter().find(|r| r.ccy == "JPY").unwrap();
        assert_eq!(boj.month_bp, None);
        assert_eq!(boj.score, Some(31)); // 100 × (0.6 × 0.25 + 0.4 × 0.4)
        let ecb = m.rows.iter().find(|r| r.ccy == "EUR").unwrap();
        assert_eq!((ecb.score, ecb.label.as_str()), (Some(0), "NEUTRAL"));
        let eurusd = m.pairs.iter().find(|p| p.pair == "EUR/USD").unwrap();
        assert_eq!((eurusd.score, eurusd.label.as_str()), (Some(33), "BULLISH")); // (0 - -65) / 2
        assert_eq!(eurusd.carry.map(|v| (v * 100.0).round()), Some(-200.0));
        let usdjpy = m.pairs.iter().find(|p| p.pair == "USD/JPY").unwrap();
        assert_eq!((usdjpy.score, usdjpy.label.as_str()), (Some(-48), "BEARISH"));
        assert_eq!(m.priced, 3);
        // the banks that are missing (not in the list) give no row; their pairs no score
        assert!(m.pairs.iter().find(|p| p.pair == "GBP/USD").unwrap().score.is_none());
    }

    #[test]
    fn pairs_in_market_order() {
        let p = pairs();
        assert_eq!(p.len(), 28);
        assert_eq!(p[0], ("EUR", "GBP"));
        assert!(p.contains(&("EUR", "USD")) && p.contains(&("USD", "JPY")) && p.contains(&("AUD", "NZD")) && p.contains(&("GBP", "JPY")));
        assert!(!p.contains(&("USD", "EUR")));
    }

    #[test]
    fn surprises_are_oriented_and_decay() {
        let now = Utc::now();
        let d = |days: i64| now - Duration::days(days);
        let evs = vec![
            // US: a hot CPI (+) and a low unemployment rate (+, inverted)
            ev("USD", "CPI m/m", d(2), 0.5, 0.3, "%", Impact::High),
            ev("USD", "Unemployment Rate", d(5), 3.9, 4.1, "%", Impact::High),
            // a speech and a rate decision are left out
            ev("USD", "Fed Chair Powell Speaks", d(1), 1.0, 0.0, "", Impact::High),
            ev("USD", "Federal Funds Rate", d(3), 4.5, 4.0, "%", Impact::High),
            // EUR: a big miss long ago weighs less than a fresh beat of the same size
            ev("EUR", "German ZEW Economic Sentiment", d(80), 40.0, 50.0, "", Impact::Medium),
            ev("EUR", "Flash Manufacturing PMI", d(1), 52.0, 50.0, "", Impact::High),
        ];
        let s = surprise_of(evs, now, None, 0);
        let usd = s.rows.iter().find(|r| r.ccy == "USD").unwrap();
        assert_eq!(usd.count, 2);
        assert_eq!(usd.beats, 2);
        assert!(usd.value.unwrap() > 0.0);
        assert!(usd.releases.iter().any(|r| r.inverted && r.z > 0.0));
        let eur = s.rows.iter().find(|r| r.ccy == "EUR").unwrap();
        assert!(eur.value.unwrap() > 0.0, "the fresh beat outweighs the old miss: {:?}", eur.value);
        // nothing for JPY: no value
        assert!(s.rows.iter().find(|r| r.ccy == "JPY").unwrap().value.is_none());
        assert_eq!(s.dates.len(), HISTORY_DAYS as usize);
        assert_eq!(usd.history.len(), s.dates.len());
        // a week ago neither release was out: no index then; 3 days ago only the unemployment rate, a lower index
        assert!(usd.week_ago.is_none());
        let three = usd.history[usd.history.len() - 4].unwrap();
        assert!(three > 0.0 && three < usd.value.unwrap());
    }

    #[test]
    fn range_and_history_scales() {
        let now = Utc::now();
        let mut e = ev("GBP", "CPI y/y", now - Duration::days(1), 3.2, 3.0, "%", Impact::High);
        e.low = Value::with(2.8, "%", 1);
        e.high = Value::with(3.2, "%", 1);
        let s = score_events(vec![e]);
        assert_eq!(s[0].release.scale, "range");
        assert!((s[0].z - 2.0).abs() < 1e-9, "0.2 over a quarter of a 0.4 range: {}", s[0].z);
        // five earlier releases of a series: the sixth is scaled by their spread
        let evs: Vec<Event> = (0..6).map(|i| ev("CAD", "Retail Sales m/m", now - Duration::days(180 - i * 30), 0.5 + if i % 2 == 0 { 0.2 } else { -0.2 }, 0.5, "%", Impact::High)).collect();
        let s = score_events(evs);
        assert_eq!(s.last().unwrap().release.scale, "history");
        assert_eq!(s[0].release.scale, "typical");
    }

    #[test]
    fn ledger_fills_the_repricing() {
        let today = chrono::Local::now().date_naive();
        let now = Utc::now();
        // a bank whose own history is today only (BoC-like): no repricing from it
        let mut b = bank("BOC", "CAD", 2.5, &[-25.0, -25.0], &[]);
        assert_eq!(monetary_of(&[b.clone()], today, now, &[]).rows[0].week_bp, None);
        // the ledger: the second meeting was priced 10 bp lower 7 days ago, 30 bp lower 31 days ago
        let snap = |days: i64, bp: f64| Snap { day: today - Duration::days(days),
            paths: [("CAD".to_string(), b.path.iter().map(|p| (p.meeting.decision, p.rate - bp / 100.0)).collect())].into() };
        let mut ledger = vec![snap(50, 99.0), snap(31, 30.0), snap(7, 10.0)];
        let row = &monetary_of(&[b.clone()], today, now, &ledger).rows[0];
        assert_eq!(row.week_bp.map(|v| v.round()), Some(10.0));
        assert_eq!(row.month_bp.map(|v| v.round()), Some(30.0));
        // recording: today's entry added, the 50-day-old one dropped, a second call the same day changes nothing new
        assert!(record(&mut ledger, &[b.clone()], today));
        assert_eq!(ledger.iter().map(|s| (today - s.day).num_days()).collect::<Vec<_>>(), vec![31, 7, 0]);
        assert!(!record(&mut ledger, &[b.clone()], today));
        // a bank not priced right now keeps today's entry as it was
        b.priced = false;
        assert!(!record(&mut ledger, &[b], today));
        assert_eq!(ledger.len(), 3);
    }
}
