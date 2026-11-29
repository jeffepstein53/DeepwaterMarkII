//! Liquidity pools, sweeps and session extremes, computed by Deepwater from OHLC bars (port of the Qt app's
//! src/analytics/Liquidity). Pure functions.
//!
//! RULES (shown in the pages' method footnotes; keep both in sync):
//!  1. Swings: 3-bar fractals (order 1).
//!  2. Pools: swing highs sorted by price and grouped greedily from the lowest: a group takes the next swing while it
//!     stays within `tol_pct` percent of the group's first price. A group of at least 2 swings is a buy-side pool (BSL,
//!     "equal highs"); level = the group's highest price, size = number of swings. Swing lows give sell-side pools (SSL),
//!     level = lowest price.
//!  3. State: from the bar after the pool's most recent swing, the first bar that trades beyond the level decides: it
//!     closes back on the other side → SWEPT; it closes beyond → BROKEN. No such bar → UNTESTED.
//!  4. Touches: bars of the loaded history whose low..high range contains the level.
//!  5. Reversal of a sweep: move back from the level over the next `reversal_bars` bars, in ATR(14) of the sweep bar:
//!     ≥ 1.5 Strong, ≥ 0.75 Moderate, otherwise Weak; Pending while fewer bars exist and the move is still < 1.5.
//!  6. Stop-run likelihood: distance from the last price to the nearer UNTESTED pool, in ATR(14): ≤ 2 High, ≤ 6 Medium,
//!     otherwise Low. A disclosed rule, never a backtested probability.
//!  7. Sessions (bar open time in [open, close)), local business hours with daylight saving: Sydney 07–16, Tokyo 09–18,
//!     London 08–17, New York 08–17; Tokyo, London and New York: the session of the UTC day of the latest bar; Sydney:
//!     the session that opened most recently by the latest bar. Previous day = the last earlier UTC day with bars;
//!     previous week = the ISO week (Mon–Sun, UTC) before the latest bar's.
use crate::indicators::{atr, swings, Bar, Swing};
use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveTime, TimeZone, Utc};
use dw_core::i18n::{fill, tr};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PoolSide {
    /// BSL: equal highs (stops above)
    BuySide,
    /// SSL: equal lows (stops below)
    SellSide,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum PoolState {
    Untested,
    Swept,
    Broken,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Reversal {
    None,
    Pending,
    Weak,
    Moderate,
    Strong,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pool {
    pub side: PoolSide,
    pub level: f64,
    pub members: usize,
    pub first_member: usize,
    pub last_member: usize,
    pub touches: usize,
    pub state: PoolState,
    /// Bar that swept or broke the pool.
    pub event_index: Option<usize>,
    pub reversal: Reversal,
    pub reversal_atr: Option<f64>,
    /// "Strong", "Moderate"… in the interface language ("" for None).
    pub reversal_text: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PoolParams {
    /// Clustering tolerance in percent of price.
    pub tol_pct: f64,
    /// 1 = 3-bar fractal.
    pub fractal_order: usize,
    pub min_members: usize,
    pub reversal_bars: usize,
    pub atr_period: usize,
}
impl Default for PoolParams {
    fn default() -> Self {
        PoolParams { tol_pct: 0.06, fractal_order: 1, min_members: 2, reversal_bars: 6, atr_period: 14 }
    }
}

fn cluster(mut sw: Vec<Swing>, side: PoolSide, p: &PoolParams, out: &mut Vec<Pool>) {
    sw.sort_by(|a, c| a.price.partial_cmp(&c.price).unwrap_or(std::cmp::Ordering::Equal).then(a.index.cmp(&c.index)));
    let mut i = 0;
    while i < sw.len() {
        let p0 = sw[i].price;
        let mut j = i + 1;
        while j < sw.len() && (sw[j].price - p0) / p0 * 100.0 <= p.tol_pct + 1e-12 {
            j += 1;
        }
        if j - i >= p.min_members {
            let level = if side == PoolSide::BuySide { sw[j - 1].price } else { sw[i].price };
            out.push(Pool {
                side,
                level,
                members: j - i,
                first_member: sw[i..j].iter().map(|s| s.index).min().unwrap(),
                last_member: sw[i..j].iter().map(|s| s.index).max().unwrap(),
                touches: 0,
                state: PoolState::Untested,
                event_index: None,
                reversal: Reversal::None,
                reversal_atr: None,
                reversal_text: String::new(),
            });
        }
        i = j;
    }
}

pub fn reversal_name(r: Reversal) -> String {
    match r {
        Reversal::Strong => tr("technical", "Strong"),
        Reversal::Moderate => tr("technical", "Moderate"),
        Reversal::Weak => tr("technical", "Weak"),
        Reversal::Pending => tr("technical", "Pending"),
        Reversal::None => String::new(),
    }
}

pub fn find_pools(b: &[Bar], p: &PoolParams) -> Vec<Pool> {
    let mut pools = vec![];
    if b.len() < 3 {
        return pools;
    }
    let sw = swings(b, p.fractal_order);
    let (hi, lo): (Vec<Swing>, Vec<Swing>) = sw.into_iter().partition(|s| s.high);
    cluster(hi, PoolSide::BuySide, p, &mut pools);
    cluster(lo, PoolSide::SellSide, p, &mut pools);
    let a = atr(b, p.atr_period);
    for pl in pools.iter_mut() {
        let bsl = pl.side == PoolSide::BuySide;
        pl.touches = b.iter().filter(|x| x.l <= pl.level && x.h >= pl.level).count();
        for k in pl.last_member + 1..b.len() {
            let beyond = if bsl { b[k].h > pl.level } else { b[k].l < pl.level };
            if !beyond {
                continue;
            }
            let back = if bsl { b[k].c < pl.level } else { b[k].c > pl.level };
            pl.state = if back { PoolState::Swept } else { PoolState::Broken };
            pl.event_index = Some(k);
            break;
        }
        if pl.state != PoolState::Swept {
            continue;
        }
        let k = pl.event_index.unwrap();
        let mut atr_k = a[k];
        if !atr_k.is_finite() {
            // early in the series: plain mean range of what exists
            let lo = k.saturating_sub(p.atr_period);
            let n = k - lo + 1;
            atr_k = b[lo..=k].iter().map(|x| x.h - x.l).sum::<f64>() / n as f64;
        }
        let mut best = if bsl { b[k].l } else { b[k].h };
        let end = (b.len() - 1).min(k + p.reversal_bars);
        for x in &b[k + 1..=end] {
            best = if bsl { best.min(x.l) } else { best.max(x.h) };
        }
        let mv = if bsl { pl.level - best } else { best - pl.level };
        let ra = if atr_k > 0.0 { mv / atr_k } else { f64::NAN };
        pl.reversal_atr = ra.is_finite().then_some(ra);
        let complete = end - k >= p.reversal_bars;
        pl.reversal = if !ra.is_finite() {
            Reversal::Pending
        } else if ra >= 1.5 {
            Reversal::Strong
        } else if !complete {
            Reversal::Pending
        } else if ra >= 0.75 {
            Reversal::Moderate
        } else {
            Reversal::Weak
        };
        pl.reversal_text = reversal_name(pl.reversal);
    }
    pools.sort_by(|x, y| y.level.partial_cmp(&x.level).unwrap_or(std::cmp::Ordering::Equal));
    pools
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum StopRunLevel {
    None,
    Low,
    Medium,
    High,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StopRun {
    pub level: StopRunLevel,
    pub closer: PoolSide,
    /// Signed (level - last) / last * 100 of the nearer untested pool.
    pub dist_pct: Option<f64>,
    pub dist_atr: Option<f64>,
    pub pool_index: Option<usize>,
    /// "High", "Medium", "Low", "—" in the interface language.
    pub text: String,
}
pub fn stop_run_name(l: StopRunLevel) -> String {
    match l {
        StopRunLevel::High => tr("technical", "High"),
        StopRunLevel::Medium => tr("technical", "Medium"),
        StopRunLevel::Low => tr("technical", "Low"),
        StopRunLevel::None => "—".into(),
    }
}
pub fn stop_run(pools: &[Pool], last: f64, atr_abs: f64) -> StopRun {
    let mut s = StopRun { level: StopRunLevel::None, closer: PoolSide::SellSide, dist_pct: None, dist_atr: None, pool_index: None, text: "—".into() };
    if !last.is_finite() || last <= 0.0 {
        return s;
    }
    let mut best = f64::INFINITY;
    for (i, p) in pools.iter().enumerate() {
        if p.state != PoolState::Untested {
            continue;
        }
        let d = (p.level - last).abs();
        if d < best {
            best = d;
            s.pool_index = Some(i);
        }
    }
    let Some(pi) = s.pool_index else { return s };
    let p = &pools[pi];
    s.closer = p.side;
    s.dist_pct = Some((p.level - last) / last * 100.0);
    let da = if atr_abs > 0.0 { best / atr_abs } else { f64::NAN };
    s.dist_atr = da.is_finite().then_some(da);
    s.level = if !da.is_finite() {
        StopRunLevel::None
    } else if da <= 2.0 {
        StopRunLevel::High
    } else if da <= 6.0 {
        StopRunLevel::Medium
    } else {
        StopRunLevel::Low
    };
    s.text = stop_run_name(s.level);
    s
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionRow {
    pub name: String,
    pub sub: String,
    pub high: Option<f64>,
    pub low: Option<f64>,
    /// Previous day / previous week rows (gold names).
    pub summary: bool,
}
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionTable {
    /// Sydney, Tokyo, London, New York, previous day, previous week.
    pub rows: Vec<SessionRow>,
    /// UTC day of the latest bar.
    pub day: Option<NaiveDate>,
    pub pdh: Option<f64>,
    pub pdl: Option<f64>,
    pub prev_day: Option<NaiveDate>,
}

fn utc_day(t: i64) -> NaiveDate {
    DateTime::from_timestamp(t, 0).map(|d| d.date_naive()).unwrap_or_default()
}
fn local_ts(tz: chrono_tz::Tz, d: NaiveDate, h: u32) -> i64 {
    let n = d.and_time(NaiveTime::from_hms_opt(h, 0, 0).unwrap());
    tz.from_local_datetime(&n).earliest().map(|x| x.timestamp()).unwrap_or_else(|| n.and_utc().timestamp())
}
fn extend(r: &mut SessionRow, x: &Bar) {
    r.high = Some(r.high.map_or(x.h, |h| h.max(x.h)));
    r.low = Some(r.low.map_or(x.l, |l| l.min(x.l)));
}

pub fn session_extremes(b: &[Bar], today_utc: NaiveDate) -> SessionTable {
    let mut t = SessionTable::default();
    let Some(lastb) = b.last() else { return t };
    let day = utc_day(lastb.t);
    t.day = Some(day);
    let sub = if day == today_utc { tr("technical", "today · UTC") } else { fill(&tr("technical", "%1 · UTC"), &[&day.format("%Y-%m-%d").to_string()]) };
    let wins: [(&str, &str, u32, u32); 4] = [
        ("Sydney", "Australia/Sydney", 7, 16),
        ("Asian (Tokyo)", "Asia/Tokyo", 9, 18),
        ("London", "Europe/London", 8, 17),
        ("New York", "America/New_York", 8, 17),
    ];
    for (name, tzs, open, close) in wins {
        let tz: chrono_tz::Tz = tzs.parse().unwrap();
        let mut r = SessionRow { name: tr("technical", name), sub: sub.clone(), ..Default::default() };
        let mut local = day;
        if tzs == "Australia/Sydney" {
            let mut d = day + Duration::days(1);
            while d >= day - Duration::days(1) {
                if local_ts(tz, d, open) <= lastb.t {
                    local = d;
                    break;
                }
                d -= Duration::days(1);
            }
        }
        let (a, e) = (local_ts(tz, local, open), local_ts(tz, local, close));
        for x in b.iter().filter(|x| x.t >= a && x.t < e) {
            extend(&mut r, x);
        }
        t.rows.push(r);
    }
    // previous day: last UTC day before `day` with bars
    let prev = b.iter().rev().map(|x| utc_day(x.t)).find(|d| *d < day);
    let mut pd = SessionRow { name: tr("technical", "Previous day"), summary: true, ..Default::default() };
    if let Some(prev) = prev {
        pd.sub = prev.format("%Y-%m-%d").to_string();
        for x in b.iter().filter(|x| utc_day(x.t) == prev) {
            extend(&mut pd, x);
        }
    } else {
        pd.sub = "—".into();
    }
    t.prev_day = prev;
    t.pdh = pd.high;
    t.pdl = pd.low;
    t.rows.push(pd);
    let mut pw = SessionRow { name: tr("technical", "Previous week"), sub: tr("technical", "high / low"), summary: true, ..Default::default() };
    let monday = day - Duration::days(day.weekday().num_days_from_monday() as i64);
    let w1 = monday.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
    let w0 = w1 - 7 * 86400;
    for x in b.iter().filter(|x| x.t >= w0 && x.t < w1) {
        extend(&mut pw, x);
    }
    t.rows.push(pw);
    let _ = Utc::now;
    t
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum LiqRead {
    None,
    PoolAbove,
    PoolBelow,
    NearPool,
    RecentlySwept,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiquidityRead {
    pub state: LiqRead,
    /// Signed distance from the last close to the level.
    pub dist_pct: Option<f64>,
    /// 0..100 (radar)
    pub closeness: f64,
    pub untested: usize,
    pub total: usize,
}

/// The heatmap's liquidity read on daily bars: pools with tol = max(0.06, 0.25 × ATR14%); a pool swept within the last
/// `recent_bars` bars → RECENTLY SWEPT; else the nearest UNTESTED pool: |distance| ≤ 1 × ATR14% → NEAR POOL, otherwise
/// POOL ABOVE / POOL BELOW; no untested pool → None.
pub fn liquidity_read(d: &[Bar], recent_bars: usize) -> LiquidityRead {
    let mut r = LiquidityRead { state: LiqRead::None, dist_pct: None, closeness: 0.0, untested: 0, total: 0 };
    if d.len() < 30 {
        return r;
    }
    let a = atr(d, 14);
    let last = d.last().unwrap().c;
    let la = *a.last().unwrap();
    let atr_pct = if la.is_finite() && last > 0.0 { la / last * 100.0 } else { f64::NAN };
    if !atr_pct.is_finite() {
        return r;
    }
    let p = PoolParams { tol_pct: 0.06f64.max(0.25 * atr_pct), reversal_bars: 3, ..Default::default() };
    let pools = find_pools(d, &p);
    r.total = pools.len();
    let mut recent: Option<usize> = None;
    for (i, pl) in pools.iter().enumerate() {
        if pl.state == PoolState::Untested {
            r.untested += 1;
        }
        if let Some(ev) = pl.event_index {
            if pl.state == PoolState::Swept && ev + recent_bars >= d.len() && recent.map(|ri| ev > pools[ri].event_index.unwrap()).unwrap_or(true) {
                recent = Some(i);
            }
        }
    }
    let closeness = |dist: f64| 100.0 * (-dist.abs() / (2.0 * atr_pct)).exp();
    if let Some(ri) = recent {
        r.state = LiqRead::RecentlySwept;
        let dp = (pools[ri].level - last) / last * 100.0;
        r.dist_pct = Some(dp);
        r.closeness = closeness(dp);
        return r;
    }
    let mut best: Option<usize> = None;
    for (i, pl) in pools.iter().enumerate() {
        if pl.state == PoolState::Untested && best.map(|b| (pl.level - last).abs() < (pools[b].level - last).abs()).unwrap_or(true) {
            best = Some(i);
        }
    }
    let Some(bi) = best else { return r };
    let dp = (pools[bi].level - last) / last * 100.0;
    r.dist_pct = Some(dp);
    r.closeness = closeness(dp);
    r.state = if dp.abs() <= atr_pct { LiqRead::NearPool } else if dp > 0.0 { LiqRead::PoolAbove } else { LiqRead::PoolBelow };
    r
}
