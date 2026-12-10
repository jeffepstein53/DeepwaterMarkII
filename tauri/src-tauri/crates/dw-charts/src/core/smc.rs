//! Structural liquidity in the Smart Money Concepts / ICT sense, from OHLC bars alone (the Qt app's
//! src/charts/core/LiquidityLevels, SessionLevels and Resampler, chantier F). Where stops probably gather: above notable
//! highs (buy-side liquidity) and below notable lows (sell-side), stronger where several highs or lows sit at the same
//! price (equal highs / lows); previous day / week and session highs and lows as levels of their own kind. A level is
//! swept when the price goes through it.
//!
//! Pivots: Window (strictly above the `left` bars before, at least as high as the `right` bars after, confirmed `right`
//! bars later) or a zigzag (Percent of the extreme, or atrMult x ATR). Levels (one bar at a time): 0. periods that ended
//! join; 1. the bar sweeps / tests the active levels it reaches; 2. confirmed pivots join a level within the tolerance
//! (Equal) or start one. Score: 1 per member, +0.5 per test, +up to 0.5 with age, +0.25 per doubling of the detection
//! timeframe over 1 minute — only a ranking for the drawing.
//!
//! [`publish`] is the drawing layer's view (SmcLayer::publish): the levels with their times on the chart, the forming
//! bars checked for sweeps, a larger detection timeframe made from the chart's closed bars.
use super::series;
use super::types::Bar;
use chrono::{Datelike, Duration, LocalResult, NaiveDate, NaiveTime, TimeZone};
use chrono_tz::Tz;
use serde_json::{json, Map, Value};

// ------------------------------------------------------------------------------------------------ resampler
fn merged(a: &Bar, b: &Bar) -> Bar {
    let mut c = *a;
    c.high = a.high.max(b.high);
    c.low = a.low.min(b.low);
    c.close = b.close;
    c.volume = (if a.volume.is_nan() { 0.0 } else { a.volume }) + (if b.volume.is_nan() { 0.0 } else { b.volume });
    c
}

/// Local date-time of a zone to UTC seconds (a gap: the first valid time after; an overlap: the earlier instant).
fn local_to_utc(tz: Tz, d: NaiveDate, t: NaiveTime) -> i64 {
    let ndt = d.and_time(t);
    match tz.from_local_datetime(&ndt) {
        LocalResult::Single(x) => x.timestamp(),
        LocalResult::Ambiguous(a, _) => a.timestamp(),
        LocalResult::None => {
            let mut k = ndt;
            for _ in 0..240 {
                k += Duration::minutes(1);
                if let LocalResult::Single(x) | LocalResult::Ambiguous(x, _) = tz.from_local_datetime(&k) {
                    return x.timestamp();
                }
            }
            ndt.and_utc().timestamp()
        }
    }
}
fn local_date(tz: Tz, t: i64) -> (NaiveDate, NaiveTime) {
    let dt = tz.timestamp_opt(t, 0).single().unwrap_or_else(|| tz.timestamp_opt(0, 0).unwrap());
    (dt.date_naive(), dt.time())
}

/// Bars to a larger timeframe, one bar at a time. Below one day: multiples since the epoch (UTC); days, weeks (Monday)
/// and months: by the calendar of a time zone, the day starting `day_start_minutes` after local midnight. A day that
/// starts at or after noon is the NEXT date's trading day (FX / CME: Sunday 17:00 New York opens Monday), so a week
/// runs Sunday 17:00 → Sunday 17:00 and a month from the evening before its 1st.
#[derive(Clone)]
pub struct Resampler {
    unit: String,
    n: i64,
    seconds: i64,
    tz: Tz,
    day_start: i64,
    have: bool,
    bucket: i64,
    base: Bar,
    have_base: bool,
    last: Bar,
    pub ignored: i32,
}
impl Resampler {
    pub fn new(tf: &str, tz: Tz, day_start_minutes: i64) -> anyhow::Result<Self> {
        let p = series::parse_tf(tf)?;
        Ok(Resampler { unit: p.unit.clone(), n: p.n as i64, seconds: p.seconds as i64, tz, day_start: day_start_minutes, have: false, bucket: 0,
            base: Bar::default(), have_base: false, last: Bar::default(), ignored: 0 })
    }
    fn calendar(&self) -> bool { matches!(self.unit.as_str(), "D" | "W" | "M") }
    fn at(&self) -> NaiveTime { NaiveTime::from_num_seconds_from_midnight_opt(((self.day_start * 60) % 86400) as u32, 0).unwrap() }
    /// the day starts the evening before its date (at or after noon): the trading date is the calendar date + 1
    fn evening(&self) -> bool { self.at() >= NaiveTime::from_hms_opt(12, 0, 0).unwrap() }
    pub fn bucket_start(&self, t: i64) -> i64 {
        if !self.calendar() {
            return t.div_euclid(self.seconds) * self.seconds;
        }
        let start = self.at();
        let (mut d, _) = local_date(self.tz, t);
        if local_to_utc(self.tz, d, start) > t {
            d = d.pred_opt().unwrap();
        }
        // d: the date the trading day starts on; the weekday, month and day count are the trading date's
        if self.evening() {
            d = d.succ_opt().unwrap();
        }
        let first = match self.unit.as_str() {
            "D" => {
                let k = (d - NaiveDate::from_ymd_opt(1970, 1, 1).unwrap()).num_days();
                d - Duration::days(k.rem_euclid(self.n))
            }
            "W" => {
                let mut f = d - Duration::days(d.weekday().num_days_from_monday() as i64);
                if self.n > 1 {
                    let w = (f - NaiveDate::from_ymd_opt(1970, 1, 5).unwrap()).num_days() / 7;
                    f -= Duration::days(7 * w.rem_euclid(self.n));
                }
                f
            }
            _ => {
                let months = d.year() as i64 * 12 + d.month0() as i64;
                let m0 = months - months.rem_euclid(self.n);
                NaiveDate::from_ymd_opt((m0 / 12) as i32, (m0 % 12) as u32 + 1, 1).unwrap()
            }
        };
        let first = if self.evening() { first.pred_opt().unwrap() } else { first };
        local_to_utc(self.tz, first, start)
    }
    pub fn bucket_end(&self, start: i64) -> i64 {
        if !self.calendar() {
            return start + self.seconds;
        }
        let at = self.at();
        let (mut d, time) = local_date(self.tz, start);
        if time < at && at != NaiveTime::MIN {
            d = d.pred_opt().unwrap();
        }
        // counted on trading dates (as bucket_start): the next month starts the evening before its 1st
        if self.evening() {
            d = d.succ_opt().unwrap();
        }
        let next = match self.unit.as_str() {
            "D" => d + Duration::days(self.n),
            "W" => d + Duration::days(7 * self.n),
            _ => {
                let m = d.year() as i64 * 12 + d.month0() as i64 + self.n;
                NaiveDate::from_ymd_opt((m / 12) as i32, (m % 12) as u32 + 1, d.day().min(28)).unwrap()
            }
        };
        let next = if self.evening() { next.pred_opt().unwrap() } else { next };
        local_to_utc(self.tz, next, at)
    }
    /// A source bar; the bucket it closes (when it starts a new one).
    pub fn push(&mut self, b: &Bar) -> Option<Bar> {
        if self.have && b.time < self.last.time {
            self.ignored += 1;
            return None;
        }
        let start = self.bucket_start(b.time);
        let mut closed = None;
        if self.have && start != self.bucket {
            let mut c = self.forming().unwrap();
            c.time = self.bucket;
            closed = Some(c);
            self.have_base = false;
        } else if self.have && b.time != self.last.time {
            self.base = if self.have_base { merged(&self.base, &self.last) } else { self.last };
            self.have_base = true;
        }
        self.last = *b;
        if self.last.volume.is_nan() {
            self.last.volume = 0.0;
        }
        self.bucket = start;
        self.have = true;
        closed
    }
    pub fn forming(&self) -> Option<Bar> {
        if !self.have {
            return None;
        }
        let mut c = if self.have_base { merged(&self.base, &self.last) } else { self.last };
        c.open = if self.have_base { self.base.open } else { self.last.open };
        c.time = self.bucket;
        Some(c)
    }
}
pub fn resample_bars(bars: &[Bar], tf: &str, tz: Tz, day_start_minutes: i64) -> anyhow::Result<Vec<Bar>> {
    let mut r = Resampler::new(tf, tz, day_start_minutes)?;
    let mut out = vec![];
    for b in bars {
        if let Some(c) = r.push(b) {
            out.push(c);
        }
    }
    if let Some(f) = r.forming() {
        out.push(f);
    }
    Ok(out)
}

// ------------------------------------------------------------------------------------------------ types
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PivotMethod { Window, Percent, Atr }
#[derive(Clone, Copy, Debug)]
pub struct SwingParams { pub method: PivotMethod, pub left: i32, pub right: i32, pub percent: f64, pub atr_mult: f64, pub atr_length: i32 }
impl Default for SwingParams {
    fn default() -> Self { SwingParams { method: PivotMethod::Window, left: 5, right: 5, percent: 0.5, atr_mult: 1.5, atr_length: 14 } }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pivot { pub index: i32, pub time: i64, pub price: f64, pub high: bool, pub confirmed_at: i32 }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LevelSide { BuySide, SellSide }
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum LevelKind { Swing, Equal, PrevDay, PrevWeek, Asia, London, NewYork }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SizeUnit { Ticks, Percent, Atr }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SweepRule { Wick, Close }

#[derive(Clone, Debug)]
pub struct SessionDef { pub kind: LevelKind, pub tz: Tz, pub start: NaiveTime, pub end: NaiveTime }
#[derive(Clone, Debug)]
pub struct PeriodParams { pub day: bool, pub week: bool, pub tz: Tz, pub day_start_minutes: i64, pub sessions: Vec<SessionDef> }
impl Default for PeriodParams {
    fn default() -> Self { PeriodParams { day: true, week: true, tz: chrono_tz::UTC, day_start_minutes: 0, sessions: vec![] } }
}
fn hm(h: u32, m: u32) -> NaiveTime { NaiveTime::from_hms_opt(h, m, 0).unwrap() }
/// Tokyo 09:00–15:00, London 08:00–16:30, New York 09:30–16:00 (their exchanges' cash hours).
pub fn default_sessions() -> Vec<SessionDef> {
    vec![
        SessionDef { kind: LevelKind::Asia, tz: chrono_tz::Asia::Tokyo, start: hm(9, 0), end: hm(15, 0) },
        SessionDef { kind: LevelKind::London, tz: chrono_tz::Europe::London, start: hm(8, 0), end: hm(16, 30) },
        SessionDef { kind: LevelKind::NewYork, tz: chrono_tz::America::New_York, start: hm(9, 30), end: hm(16, 0) },
    ]
}

#[derive(Clone, Debug)]
pub struct Level {
    pub id: u32, pub side: LevelSide, pub kind: LevelKind, pub price: f64, pub zone_low: f64, pub zone_high: f64,
    pub origin_index: i32, pub origin_time: i64, pub last_member_index: i32, pub members: i32, pub tests: i32, pub last_test_index: i32,
    pub tf_seconds: i64, pub swept: bool, pub swept_index: i32, pub swept_time: i64, pub depth: f64,
}
impl Default for Level {
    fn default() -> Self {
        Level { id: 0, side: LevelSide::BuySide, kind: LevelKind::Swing, price: 0.0, zone_low: 0.0, zone_high: 0.0, origin_index: -1, origin_time: 0,
            last_member_index: -1, members: 1, tests: 0, last_test_index: -1, tf_seconds: 60, swept: false, swept_index: -1, swept_time: 0, depth: 0.0 }
    }
}

#[derive(Clone, Debug)]
pub struct EngineParams {
    pub swing: SwingParams, pub tolerance_unit: SizeUnit, pub tolerance: f64, pub thickness_unit: SizeUnit, pub thickness: f64, pub tick: f64,
    pub sweep: SweepRule, pub tf_seconds: i64, pub period_levels: bool, pub periods: PeriodParams,
}
impl Default for EngineParams {
    fn default() -> Self {
        EngineParams { swing: SwingParams::default(), tolerance_unit: SizeUnit::Atr, tolerance: 0.1, thickness_unit: SizeUnit::Atr, thickness: 0.1, tick: 0.01,
            sweep: SweepRule::Wick, tf_seconds: 60, period_levels: false, periods: PeriodParams::default() }
    }
}

// ------------------------------------------------------------------------------------------------ ATR, pivots
/// Wilder's ATR, one bar at a time (NaN until `length` bars).
#[derive(Clone)]
pub struct Atr { len: i32, n: i32, atr: f64, sum: f64, prev_close: f64 }
impl Atr {
    pub fn new(length: i32) -> Self { Atr { len: length.max(1), n: 0, atr: 0.0, sum: 0.0, prev_close: 0.0 } }
    pub fn push(&mut self, b: &Bar) -> f64 {
        let tr = if self.n == 0 { b.high - b.low } else { (b.high - b.low).max((b.high - self.prev_close).abs()).max((b.low - self.prev_close).abs()) };
        self.prev_close = b.close;
        self.n += 1;
        if self.n < self.len {
            self.sum += tr;
        } else if self.n == self.len {
            self.atr = (self.sum + tr) / self.len as f64;
        } else {
            self.atr = (self.atr * (self.len - 1) as f64 + tr) / self.len as f64;
        }
        self.value()
    }
    pub fn value(&self) -> f64 { if self.n >= self.len { self.atr } else { f64::NAN } }
}

#[derive(Default, Clone, Copy)]
pub struct Confirmed { pub high: Option<Pivot>, pub low: Option<Pivot> }

/// Incremental pivot detection: push each bar, get the pivots it confirms.
#[derive(Clone)]
pub struct SwingTracker {
    p: SwingParams, n: i32, ring: Vec<Bar>,
    dir: i32, hi: f64, lo: f64, hi_idx: i32, lo_idx: i32, hi_time: i64, lo_time: i64,
}
impl SwingTracker {
    pub fn new(p: &SwingParams) -> Self {
        let mut p = *p;
        p.left = p.left.max(1);
        p.right = p.right.max(1);
        SwingTracker { p, n: 0, ring: vec![], dir: 0, hi: 0.0, lo: 0.0, hi_idx: -1, lo_idx: -1, hi_time: 0, lo_time: 0 }
    }
    pub fn bars(&self) -> i32 { self.n }
    pub fn push(&mut self, b: &Bar, atr: f64) -> Confirmed {
        let mut out = Confirmed::default();
        let i = self.n;
        self.n += 1;
        if self.p.method == PivotMethod::Window {
            let cap = (self.p.left + self.p.right + 1) as usize;
            if self.ring.len() < cap {
                self.ring.push(*b);
            } else {
                self.ring.rotate_left(1);
                *self.ring.last_mut().unwrap() = *b;
            }
            if self.ring.len() < cap {
                return out;
            }
            let c = self.p.left as usize;
            let cand = self.ring[c];
            let (mut is_high, mut is_low) = (true, true);
            for k in 0..c {
                is_high = is_high && cand.high > self.ring[k].high;
                is_low = is_low && cand.low < self.ring[k].low;
            }
            for k in c + 1..cap {
                is_high = is_high && cand.high >= self.ring[k].high;
                is_low = is_low && cand.low <= self.ring[k].low;
            }
            let idx = i - self.p.right;
            if is_high {
                out.high = Some(Pivot { index: idx, time: cand.time, price: cand.high, high: true, confirmed_at: i });
            }
            if is_low {
                out.low = Some(Pivot { index: idx, time: cand.time, price: cand.low, high: false, confirmed_at: i });
            }
            return out;
        }
        let p = self.p;
        let threshold = |r: f64| if p.method == PivotMethod::Percent { r * p.percent / 100.0 } else if atr.is_finite() { p.atr_mult * atr } else { f64::INFINITY };
        if i == 0 || self.dir == 0 {
            if i == 0 || b.high > self.hi { self.hi = b.high; self.hi_idx = i; self.hi_time = b.time; }
            if i == 0 || b.low < self.lo { self.lo = b.low; self.lo_idx = i; self.lo_time = b.time; }
            if i == 0 {
                return out;
            }
            if self.hi - b.low >= threshold(self.hi) && self.hi_idx < i {
                out.high = Some(Pivot { index: self.hi_idx, time: self.hi_time, price: self.hi, high: true, confirmed_at: i });
                self.dir = -1;
                self.lo = b.low; self.lo_idx = i; self.lo_time = b.time;
            } else if b.high - self.lo >= threshold(self.lo) && self.lo_idx < i {
                out.low = Some(Pivot { index: self.lo_idx, time: self.lo_time, price: self.lo, high: false, confirmed_at: i });
                self.dir = 1;
                self.hi = b.high; self.hi_idx = i; self.hi_time = b.time;
            }
            return out;
        }
        if self.dir > 0 {
            if b.high > self.hi {
                self.hi = b.high; self.hi_idx = i; self.hi_time = b.time;
            } else if self.hi - b.low >= threshold(self.hi) {
                out.high = Some(Pivot { index: self.hi_idx, time: self.hi_time, price: self.hi, high: true, confirmed_at: i });
                self.dir = -1;
                self.lo = b.low; self.lo_idx = i; self.lo_time = b.time;
            }
        } else if b.low < self.lo {
            self.lo = b.low; self.lo_idx = i; self.lo_time = b.time;
        } else if b.high - self.lo >= threshold(self.lo) {
            out.low = Some(Pivot { index: self.lo_idx, time: self.lo_time, price: self.lo, high: false, confirmed_at: i });
            self.dir = 1;
            self.hi = b.high; self.hi_idx = i; self.hi_time = b.time;
        }
        out
    }
    /// Pivots not confirmed yet.
    pub fn provisional(&self) -> Vec<Pivot> {
        let mut out = vec![];
        if self.p.method != PivotMethod::Window {
            if self.dir >= 0 && self.hi_idx >= 0 && self.n > 0 { out.push(Pivot { index: self.hi_idx, time: self.hi_time, price: self.hi, high: true, confirmed_at: -1 }) }
            if self.dir <= 0 && self.lo_idx >= 0 && self.n > 0 { out.push(Pivot { index: self.lo_idx, time: self.lo_time, price: self.lo, high: false, confirmed_at: -1 }) }
            return out;
        }
        let n = self.ring.len() as i32;
        for k in self.p.left.max(n - self.p.right)..n {
            let cand = self.ring[k as usize];
            let (mut is_high, mut is_low) = (true, true);
            for j in k - self.p.left..k {
                is_high = is_high && cand.high > self.ring[j as usize].high;
                is_low = is_low && cand.low < self.ring[j as usize].low;
            }
            for j in k + 1..n {
                is_high = is_high && cand.high >= self.ring[j as usize].high;
                is_low = is_low && cand.low <= self.ring[j as usize].low;
            }
            let idx = self.n - n + k;
            if is_high { out.push(Pivot { index: idx, time: cand.time, price: cand.high, high: true, confirmed_at: -1 }) }
            if is_low { out.push(Pivot { index: idx, time: cand.time, price: cand.low, high: false, confirmed_at: -1 }) }
        }
        out
    }
}
pub struct SwingResult { pub confirmed: Vec<Pivot>, pub provisional: Vec<Pivot> }
pub fn detect_swings(bars: &[Bar], p: &SwingParams) -> SwingResult {
    let mut t = SwingTracker::new(p);
    let mut atr = Atr::new(p.atr_length);
    let mut confirmed = vec![];
    for b in bars {
        let a = atr.push(b);
        let c = t.push(b, a);
        if let Some(h) = c.high { confirmed.push(h) }
        if let Some(l) = c.low { confirmed.push(l) }
    }
    confirmed.sort_by_key(|p| p.index);
    SwingResult { confirmed, provisional: t.provisional() }
}

// ------------------------------------------------------------------------------------------------ sessions
#[derive(Clone, Debug)]
pub struct PeriodLevel { pub kind: LevelKind, pub start: i64, pub end: i64, pub high: f64, pub low: f64, pub high_index: i32, pub low_index: i32, pub high_time: i64, pub low_time: i64 }
#[derive(Clone)]
struct Running { kind: LevelKind, open: bool, start: i64, end: i64, high: f64, low: f64, hi: i32, lo: i32, hi_t: i64, lo_t: i64, skip_until: i64 }
impl Running {
    fn new(kind: LevelKind) -> Self { Running { kind, open: false, start: 0, end: 0, high: 0.0, low: 0.0, hi: -1, lo: -1, hi_t: 0, lo_t: 0, skip_until: i64::MIN } }
    fn add(&mut self, b: &Bar, index: i32) {
        if self.hi < 0 || b.high > self.high { self.high = b.high; self.hi = index; self.hi_t = b.time; }
        if self.lo < 0 || b.low < self.low { self.low = b.low; self.lo = index; self.lo_t = b.time; }
    }
    fn finish(&self) -> PeriodLevel {
        PeriodLevel { kind: self.kind, start: self.start, end: self.end, high: self.high, low: self.low, high_index: self.hi, low_index: self.lo, high_time: self.hi_t, low_time: self.lo_t }
    }
}
/// The previous day / week and session highs and lows, finished as bars arrive (a period is complete when a bar at or
/// after its end arrives). A bar belongs to a session when its START is inside the session's local hours.
pub struct SessionLevelTracker { p: PeriodParams, day: Resampler, week: Resampler, day_run: Running, week_run: Running, sess_run: Vec<Running> }
impl SessionLevelTracker {
    pub fn new(p: &PeriodParams) -> Self {
        SessionLevelTracker {
            day: Resampler::new("1D", p.tz, p.day_start_minutes).unwrap(),
            week: Resampler::new("1W", p.tz, p.day_start_minutes).unwrap(),
            day_run: Running::new(LevelKind::PrevDay),
            week_run: Running::new(LevelKind::PrevWeek),
            sess_run: p.sessions.iter().map(|s| Running::new(s.kind)).collect(),
            p: p.clone(),
        }
    }
    /// The session instance holding time t: its [start, end) in UTC seconds.
    pub fn session_at(s: &SessionDef, t: i64) -> Option<(i64, i64)> {
        let (d, _) = local_date(s.tz, t);
        let overnight = s.end <= s.start;
        for day in [d, d.pred_opt().unwrap()] {
            let a = local_to_utc(s.tz, day, s.start);
            let b = local_to_utc(s.tz, if overnight { day.succ_opt().unwrap() } else { day }, s.end);
            if t >= a && t < b {
                return Some((a, b));
            }
            if !overnight {
                break;
            }
        }
        None
    }
    pub fn step(&mut self, b: &Bar, index: i32, out: &mut Vec<PeriodLevel>) {
        out.clear();
        let period = |on: bool, cal: &Resampler, run: &mut Running, out: &mut Vec<PeriodLevel>| {
            if !on {
                return;
            }
            let start = cal.bucket_start(b.time);
            if run.open && start != run.start {
                out.push(run.finish());
            }
            if !run.open || start != run.start {
                *run = Running::new(run.kind);
                run.open = true;
                run.start = start;
                run.end = cal.bucket_end(start);
            }
            run.add(b, index);
        };
        period(self.p.day, &self.day, &mut self.day_run, out);
        period(self.p.week, &self.week, &mut self.week_run, out);
        for k in 0..self.p.sessions.len() {
            let run = &mut self.sess_run[k];
            if run.open && b.time >= run.end {
                out.push(run.finish());
                run.open = false;
            }
            if run.open && b.time < run.end {
                run.add(b, index);
                continue;
            }
            if b.time < run.skip_until {
                continue;
            }
            let s = &self.p.sessions[k];
            match Self::session_at(s, b.time) {
                None => {
                    let (d, _) = local_date(s.tz, b.time);
                    let mut next = local_to_utc(s.tz, d, s.start);
                    if next <= b.time {
                        next = local_to_utc(s.tz, d.succ_opt().unwrap(), s.start);
                    }
                    run.skip_until = next;
                }
                Some((a, e)) => {
                    if !run.open || run.start != a {
                        *run = Running::new(run.kind);
                        run.open = true;
                        run.start = a;
                        run.end = e;
                    }
                    run.add(b, index);
                }
            }
        }
    }
}

// ------------------------------------------------------------------------------------------------ engine
pub struct LiquidityLevelEngine {
    p: EngineParams, atr: Atr, tracker: SwingTracker, levels: Vec<Level>, buy: Vec<u32>, sell: Vec<u32>, max_zone: [f64; 2],
    periods: Option<SessionLevelTracker>, finished: Vec<PeriodLevel>, n: i32,
}
impl LiquidityLevelEngine {
    pub fn new(p: &EngineParams) -> Self {
        LiquidityLevelEngine {
            atr: Atr::new(p.swing.atr_length), tracker: SwingTracker::new(&p.swing), levels: vec![], buy: vec![], sell: vec![], max_zone: [0.0, 0.0],
            periods: if p.period_levels { Some(SessionLevelTracker::new(&p.periods)) } else { None }, finished: vec![], n: 0, p: p.clone(),
        }
    }
    pub fn bars(&self) -> i32 { self.n }
    pub fn levels(&self) -> &[Level] { &self.levels }
    pub fn active(&self, s: LevelSide) -> &[u32] { if s == LevelSide::BuySide { &self.buy } else { &self.sell } }
    pub fn atr(&self) -> f64 { self.atr.value() }
    pub fn run(&mut self, bars: &[Bar]) { for b in bars { self.step(b) } }
    fn size_of(&self, u: SizeUnit, v: f64, price: f64) -> f64 {
        match u {
            SizeUnit::Ticks => v * self.p.tick,
            SizeUnit::Percent => price * v / 100.0,
            SizeUnit::Atr => {
                let a = self.atr.value();
                if a.is_finite() { v * a } else { price * 0.001 * v }
            }
        }
    }
    fn insert_sorted(levels: &[Level], act: &mut Vec<u32>, id: u32, price: f64) {
        let pos = act.partition_point(|&x| levels[x as usize].price < price);
        act.insert(pos, id);
    }
    fn add_period(&mut self, pl: &PeriodLevel) {
        for buy in [true, false] {
            let price = if buy { pl.high } else { pl.low };
            let thick = self.size_of(self.p.thickness_unit, self.p.thickness, price);
            let z = if buy { 0 } else { 1 };
            self.max_zone[z] = self.max_zone[z].max(thick);
            let l = Level {
                id: self.levels.len() as u32, side: if buy { LevelSide::BuySide } else { LevelSide::SellSide }, kind: pl.kind, price,
                zone_low: if buy { price } else { price - thick }, zone_high: if buy { price + thick } else { price },
                origin_index: if buy { pl.high_index } else { pl.low_index }, last_member_index: if buy { pl.high_index } else { pl.low_index },
                origin_time: if buy { pl.high_time } else { pl.low_time }, tf_seconds: self.p.tf_seconds, ..Default::default()
            };
            let id = l.id;
            self.levels.push(l);
            if buy { Self::insert_sorted(&self.levels, &mut self.buy, id, price) } else { Self::insert_sorted(&self.levels, &mut self.sell, id, price) }
        }
    }
    fn sweep_side(&mut self, b: &Bar, buy_side: bool) {
        let mut act = std::mem::take(if buy_side { &mut self.buy } else { &mut self.sell });
        if !act.is_empty() {
            let (lo, hi) = if buy_side {
                let lim = b.high + self.max_zone[0];
                (0, act.partition_point(|&id| self.levels[id as usize].price <= lim))
            } else {
                let lim = b.low - self.max_zone[1];
                (act.partition_point(|&id| self.levels[id as usize].price < lim), act.len())
            };
            let mut w = lo;
            for k in lo..hi {
                let l = &mut self.levels[act[k] as usize];
                let (swept, touched) = if buy_side {
                    (if self.p.sweep == SweepRule::Wick { b.high > l.price } else { b.close > l.price }, b.high >= l.zone_low)
                } else {
                    (if self.p.sweep == SweepRule::Wick { b.low < l.price } else { b.close < l.price }, b.low <= l.zone_high)
                };
                if swept {
                    l.swept = true;
                    l.swept_index = self.n;
                    l.swept_time = b.time;
                    l.depth = if buy_side { b.high - l.price } else { l.price - b.low };
                    continue;
                }
                if touched && l.last_test_index != self.n {
                    l.tests += 1;
                    l.last_test_index = self.n;
                }
                act[w] = act[k];
                w += 1;
            }
            if w != hi {
                act.drain(w..hi);
            }
        }
        if buy_side { self.buy = act } else { self.sell = act }
    }
    fn add_pivot(&mut self, pv: &Pivot) {
        let buy = pv.high;
        let tol = self.size_of(self.p.tolerance_unit, self.p.tolerance, pv.price);
        let mut act = std::mem::take(if buy { &mut self.buy } else { &mut self.sell });
        // a level the pivot's own bar went through by less than the tolerance: an equal high (low) forming, not a sweep
        for i in 0..self.levels.len() {
            let l = &mut self.levels[i];
            if l.swept && l.swept_index == pv.index && (l.side == LevelSide::BuySide) == buy && (l.price - pv.price).abs() <= tol {
                l.swept = false;
                l.swept_index = -1;
                l.swept_time = 0;
                l.depth = 0.0;
                let (id, price) = (l.id, l.price);
                Self::insert_sorted(&self.levels, &mut act, id, price);
            }
        }
        let it = act.partition_point(|&id| self.levels[id as usize].price < pv.price);
        let mut best: i64 = -1;
        let mut best_d = tol;
        for j in [Some(it), if it == 0 { None } else { Some(it - 1) }].into_iter().flatten() {
            if j >= act.len() {
                continue;
            }
            let d = (self.levels[act[j] as usize].price - pv.price).abs();
            if d <= best_d {
                best_d = d;
                best = act[j] as i64;
            }
        }
        let thick = self.size_of(self.p.thickness_unit, self.p.thickness, pv.price);
        let z = if buy { 0 } else { 1 };
        self.max_zone[z] = self.max_zone[z].max(thick);
        if best >= 0 {
            let bi = best as usize;
            let (old, np) = {
                let l = &mut self.levels[bi];
                l.members += 1;
                l.kind = LevelKind::Equal;
                l.last_member_index = pv.index;
                let np = if buy { l.price.max(pv.price) } else { l.price.min(pv.price) };
                (l.price, np)
            };
            if np != old {
                self.levels[bi].price = np;
                if let Some(pos) = act.iter().position(|&x| x as usize == bi) {
                    act.remove(pos);
                }
                Self::insert_sorted(&self.levels, &mut act, bi as u32, np);
            }
            let l = &mut self.levels[bi];
            if buy { l.zone_low = l.price; l.zone_high = l.price + thick } else { l.zone_high = l.price; l.zone_low = l.price - thick }
        } else {
            let l = Level {
                id: self.levels.len() as u32, side: if buy { LevelSide::BuySide } else { LevelSide::SellSide }, price: pv.price,
                zone_low: if buy { pv.price } else { pv.price - thick }, zone_high: if buy { pv.price + thick } else { pv.price },
                origin_index: pv.index, last_member_index: pv.index, origin_time: pv.time, tf_seconds: self.p.tf_seconds, ..Default::default()
            };
            let id = l.id;
            self.levels.push(l);
            Self::insert_sorted(&self.levels, &mut act, id, pv.price);
        }
        if buy { self.buy = act } else { self.sell = act }
    }
    pub fn step(&mut self, b: &Bar) {
        let a = self.atr.push(b);
        if let Some(per) = self.periods.as_mut() {
            per.step(b, self.n, &mut self.finished);
            let fin = std::mem::take(&mut self.finished);
            for pl in &fin {
                self.add_period(pl);
            }
            self.finished = fin;
        }
        self.sweep_side(b, true);
        self.sweep_side(b, false);
        let c = self.tracker.push(b, a);
        if let Some(h) = c.high { self.add_pivot(&h) }
        if let Some(l) = c.low { self.add_pivot(&l) }
        self.n += 1;
    }
    pub fn score(&self, l: &Level) -> f64 {
        let end = if l.swept { l.swept_index } else { self.n };
        let age = ((0.max(end - l.origin_index)) as f64 / 200.0).min(1.0) * 0.5;
        let tf = (1f64.max(l.tf_seconds as f64 / 60.0)).log2() * 0.25;
        l.members as f64 + 0.5 * l.tests as f64 + age + tf
    }
}

// ------------------------------------------------------------------------------------------------ the drawing's view
/// "EQH ×3", "PDL", "London H"…
pub fn label(l: &Level) -> String {
    let hi = l.side == LevelSide::BuySide;
    match l.kind {
        LevelKind::Equal => format!("{} ×{}", if hi { "EQH" } else { "EQL" }, l.members),
        LevelKind::PrevDay => (if hi { "PDH" } else { "PDL" }).into(),
        LevelKind::PrevWeek => (if hi { "PWH" } else { "PWL" }).into(),
        LevelKind::Asia => (if hi { "Asia H" } else { "Asia L" }).into(),
        LevelKind::London => (if hi { "London H" } else { "London L" }).into(),
        LevelKind::NewYork => (if hi { "NY H" } else { "NY L" }).into(),
        LevelKind::Swing => (if hi { "BSL" } else { "SSL" }).into(),
    }
}

/// The smcliq indicator's inputs (missing ones: the defaults) → engine parameters and the detection timeframe, as the
/// Qt ChartPane::syncSmc maps them. `bars`: for the tick (from the prices' decimals).
pub fn params_from_inputs(inp: &Map<String, Value>, bars: &[Bar], chart_tf_seconds: i64) -> (EngineParams, Option<String>) {
    let s = |k: &str, d: &str| inp.get(k).and_then(|v| v.as_str()).unwrap_or(d).to_string();
    let n = |k: &str, d: f64| inp.get(k).and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|x| x.parse().ok()))).filter(|x| x.is_finite()).unwrap_or(d);
    let mut e = EngineParams::default();
    let method = s("method", "Window");
    e.swing.method = if method == "Percent" { PivotMethod::Percent } else if method == "ATR" { PivotMethod::Atr } else { PivotMethod::Window };
    let len = n("length", 5.0).clamp(1.0, 100.0) as i32;
    e.swing.left = len;
    e.swing.right = len;
    e.swing.percent = n("percent", 0.5).clamp(0.01, 50.0);
    e.swing.atr_mult = n("atrMult", 1.5).clamp(0.1, 20.0);
    e.tolerance_unit = if s("tolUnit", "ATR") == "Percent" { SizeUnit::Percent } else { SizeUnit::Atr };
    e.tolerance = n("tolerance", 0.1).max(0.0);
    let tu = s("thickUnit", "ATR");
    e.thickness_unit = if tu == "Percent" { SizeUnit::Percent } else if tu == "Ticks" { SizeUnit::Ticks } else { SizeUnit::Atr };
    e.thickness = n("thickness", 0.1).max(0.0);
    let mut dec = 0;
    for b in &bars[bars.len().saturating_sub(50)..] {
        let t = format!("{:.8}", b.close);
        let mut d = 8;
        while d > 0 && t.as_bytes()[t.len() - 1 - (8 - d)] == b'0' {
            d -= 1;
        }
        dec = dec.max(d);
    }
    e.tick = 10f64.powi(-(dec as i32));
    e.sweep = if s("sweep", "Wick") == "Close" { SweepRule::Close } else { SweepRule::Wick };
    let periods = s("periods", "On") != "Off";
    let ny = chrono_tz::America::New_York;
    if s("dayStart", "00:00 UTC").starts_with("17") {
        e.periods.tz = ny;
        e.periods.day_start_minutes = 17 * 60;
    }
    e.periods.day = periods;
    e.periods.week = periods;
    let (asia, london, nys) = (s("asia", "Tokyo 09:00–15:00"), s("london", "London 08:00–16:30"), s("newYork", "New York 09:30–16:00"));
    if asia.starts_with("Tokyo") {
        e.periods.sessions.push(SessionDef { kind: LevelKind::Asia, tz: chrono_tz::Asia::Tokyo, start: hm(9, 0), end: hm(15, 0) });
    } else if asia.starts_with("New York") {
        e.periods.sessions.push(SessionDef { kind: LevelKind::Asia, tz: ny, start: hm(20, 0), end: hm(0, 0) });
    }
    if london.starts_with("London") {
        e.periods.sessions.push(SessionDef { kind: LevelKind::London, tz: chrono_tz::Europe::London, start: hm(8, 0), end: hm(16, 30) });
    } else if london.starts_with("New York") {
        e.periods.sessions.push(SessionDef { kind: LevelKind::London, tz: ny, start: hm(2, 0), end: hm(5, 0) });
    }
    if nys.starts_with("New York 09") {
        e.periods.sessions.push(SessionDef { kind: LevelKind::NewYork, tz: ny, start: hm(9, 30), end: hm(16, 0) });
    } else if nys.starts_with("New York 07") {
        e.periods.sessions.push(SessionDef { kind: LevelKind::NewYork, tz: ny, start: hm(7, 0), end: hm(10, 0) });
    }
    e.period_levels = periods || !e.periods.sessions.is_empty();
    e.tf_seconds = chart_tf_seconds;
    let dtf = s("detectTf", "Chart");
    (e, if dtf == "Chart" || dtf.is_empty() { None } else { Some(dtf) })
}

/// The levels to draw on the chart (SmcLayer::publish): the engine run on the chart's CLOSED bars (or on a larger
/// timeframe made from them, its closed bars only), then the bars not in the engine yet checked for sweeps. `now`: Unix
/// seconds (the last bar is closed once its time is over).
pub fn publish(bars: &[Bar], ep: &EngineParams, detect_tf: Option<&str>, chart_tf_seconds: i64, now: i64) -> Value {
    let mut closed = bars.len();
    if closed > 0 && bars[closed - 1].time + chart_tf_seconds > now {
        closed -= 1;
    }
    let mut htf = 0i64;
    let mut resampler = None;
    if let Some(tf) = detect_tf {
        htf = series::parse_tf(tf).map(|t| t.seconds as i64).unwrap_or(0);
        if htf <= chart_tf_seconds {
            htf = 0;
        } else {
            resampler = Resampler::new(tf, ep.periods.tz, ep.periods.day_start_minutes).ok();
            if resampler.is_none() {
                htf = 0;
            }
        }
    }
    let mut p = ep.clone();
    p.tf_seconds = if htf > 0 { htf } else { chart_tf_seconds };
    let mut eng = LiquidityLevelEngine::new(&p);
    let mut pending_from = 0usize;
    for (i, b) in bars[..closed].iter().enumerate() {
        if let Some(r) = resampler.as_mut() {
            if let Some(c) = r.push(b) {
                eng.step(&c);
                pending_from = i;
            }
        } else {
            eng.step(b);
            pending_from = i + 1;
        }
    }
    let bar_at = |t: i64| bars.partition_point(|b| b.time <= t) as i64 - 1;
    let crosses = |l: &Level, b: &Bar| {
        let buy = l.side == LevelSide::BuySide;
        if ep.sweep == SweepRule::Wick { if buy { b.high > l.price } else { b.low < l.price } } else if buy { b.close > l.price } else { b.close < l.price }
    };
    let mut out = vec![];
    for l in eng.levels() {
        let score = eng.score(l);
        let mut swept = l.swept;
        let mut swept_time = 0i64;
        let mut swept_bar = -1i64;
        if l.swept {
            swept_time = l.swept_time;
            if htf > 0 {
                let mut i = bar_at(l.swept_time).max(0) as usize;
                while i < bars.len() && bars[i].time < l.swept_time + htf {
                    if crosses(l, &bars[i]) {
                        swept_time = bars[i].time;
                        break;
                    }
                    i += 1;
                }
            }
            swept_bar = bar_at(swept_time);
        } else {
            for (i, b) in bars.iter().enumerate().skip(pending_from) {
                if crosses(l, b) {
                    swept_time = b.time;
                    swept_bar = i as i64;
                    swept = true;
                    break;
                }
            }
        }
        out.push(json!({
            "id": l.id, "side": if l.side == LevelSide::BuySide { "buy" } else { "sell" }, "kind": format!("{:?}", l.kind), "label": label(l),
            "price": l.price, "zoneLow": l.zone_low, "zoneHigh": l.zone_high, "fromTime": l.origin_time, "members": l.members, "tests": l.tests,
            "swept": swept, "sweptTime": swept_time, "sweptBar": swept_bar, "score": score, "dashed": l.kind >= LevelKind::PrevDay,
            "thick": l.kind == LevelKind::Equal || l.kind == LevelKind::PrevWeek,
        }));
    }
    json!({ "levels": out, "bars": bars.len(), "closed": closed, "htf": htf })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn bar(t: i64, o: f64, h: f64, l: f64, c: f64) -> Bar { Bar { time: t, open: o, high: h, low: l, close: c, volume: 1.0 } }
    #[test]
    fn window_pivot_confirmed_right_bars_later() {
        let p = SwingParams { left: 2, right: 2, ..Default::default() };
        let hs = [1.0, 2.0, 5.0, 3.0, 2.0, 1.0];
        let bars: Vec<Bar> = hs.iter().enumerate().map(|(i, &h)| bar(i as i64 * 60, h, h, h - 0.5, h)).collect();
        let r = detect_swings(&bars, &p);
        let high = r.confirmed.iter().find(|p| p.high).unwrap();
        assert_eq!(high.index, 2);
        assert_eq!(high.confirmed_at, 4);
        assert_eq!(high.price, 5.0);
    }
    #[test]
    fn equal_highs_join_and_sweep() {
        let mut e = EngineParams { tolerance_unit: SizeUnit::Percent, tolerance: 0.5, ..Default::default() };
        e.swing.left = 1;
        e.swing.right = 1;
        let hs = [1.0, 10.0, 5.0, 10.02, 5.0, 4.0, 11.0];
        let bars: Vec<Bar> = hs.iter().enumerate().map(|(i, &h)| bar(i as i64 * 60, h - 1.0, h, h - 2.0, h - 1.0)).collect();
        let mut eng = LiquidityLevelEngine::new(&e);
        eng.run(&bars);
        let buy: Vec<&Level> = eng.levels().iter().filter(|l| l.side == LevelSide::BuySide).collect();
        assert_eq!(buy.len(), 1);
        assert_eq!(buy[0].kind, LevelKind::Equal);
        assert_eq!(buy[0].members, 2);
        assert_eq!(buy[0].price, 10.02);
        assert!(buy[0].swept);
        assert_eq!(buy[0].swept_index, 6);
        assert_eq!(label(buy[0]), "EQH ×2");
    }
    #[test]
    fn previous_day_levels() {
        let mut e = EngineParams { period_levels: true, ..Default::default() };
        e.periods.week = false;
        let day = 86400;
        let bars = vec![bar(0, 1.0, 2.0, 0.5, 1.5), bar(3600, 1.5, 3.0, 1.0, 2.0), bar(day, 2.0, 2.5, 1.8, 2.2), bar(day + 3600, 2.2, 3.5, 2.0, 3.2)];
        let mut eng = LiquidityLevelEngine::new(&e);
        eng.run(&bars);
        let pdh = eng.levels().iter().find(|l| l.kind == LevelKind::PrevDay && l.side == LevelSide::BuySide).unwrap();
        assert_eq!(pdh.price, 3.0);
        assert!(pdh.swept, "the next day's 3.5 high went through yesterday's 3.0");
        let pdl = eng.levels().iter().find(|l| l.kind == LevelKind::PrevDay && l.side == LevelSide::SellSide).unwrap();
        assert_eq!(pdl.price, 0.5);
        assert!(!pdl.swept);
    }
    #[test]
    fn london_session_follows_its_clock() {
        // 2026-03-30 (after Europe's change to summer time, 29 March): London 08:00 local = 07:00 UTC
        let s = SessionDef { kind: LevelKind::London, tz: chrono_tz::Europe::London, start: hm(8, 0), end: hm(16, 30) };
        let t = chrono::Utc.with_ymd_and_hms(2026, 3, 30, 7, 30, 0).unwrap().timestamp();
        let (a, b) = SessionLevelTracker::session_at(&s, t).unwrap();
        assert_eq!(a, chrono::Utc.with_ymd_and_hms(2026, 3, 30, 7, 0, 0).unwrap().timestamp());
        assert_eq!(b, chrono::Utc.with_ymd_and_hms(2026, 3, 30, 15, 30, 0).unwrap().timestamp());
        let winter = chrono::Utc.with_ymd_and_hms(2026, 3, 27, 7, 30, 0).unwrap().timestamp();
        assert!(SessionLevelTracker::session_at(&s, winter).is_none(), "07:30 UTC is 07:30 in London in winter: before the open");
    }
    #[test]
    fn resampler_new_york_day() {
        let r = Resampler::new("1D", chrono_tz::America::New_York, 17 * 60).unwrap();
        // 2026-06-01 21:30 UTC = 17:30 New York (summer): the day that started at 17:00 New York = 21:00 UTC
        let t = chrono::Utc.with_ymd_and_hms(2026, 6, 1, 21, 30, 0).unwrap().timestamp();
        assert_eq!(r.bucket_start(t), chrono::Utc.with_ymd_and_hms(2026, 6, 1, 21, 0, 0).unwrap().timestamp());
        assert_eq!(r.bucket_end(r.bucket_start(t)), chrono::Utc.with_ymd_and_hms(2026, 6, 2, 21, 0, 0).unwrap().timestamp());
        // weeks and months on trading dates: Sunday 2026-06-07 18:00 New York (22:00 UTC) is Monday's session, in the
        // week that opened Sunday 17:00 EDT (21:00 UTC), not the one that opened Monday 1 June
        let utc = |y, m, d, h| chrono::Utc.with_ymd_and_hms(y, m, d, h, 0, 0).unwrap().timestamp();
        let w = Resampler::new("1W", chrono_tz::America::New_York, 17 * 60).unwrap();
        assert_eq!(w.bucket_start(utc(2026, 6, 7, 22)), utc(2026, 6, 7, 21));
        assert_eq!(w.bucket_end(utc(2026, 6, 7, 21)), utc(2026, 6, 14, 21));
        assert_eq!(w.bucket_start(utc(2026, 6, 12, 20)), utc(2026, 6, 7, 21), "Friday 16:00: same week");
        assert_eq!(w.bucket_start(utc(2026, 6, 7, 20)), utc(2026, 5, 31, 21), "Sunday 16:00: the week before");
        let m = Resampler::new("1M", chrono_tz::America::New_York, 17 * 60).unwrap();
        // Sunday 31 May 2026 18:00 New York: June's first session
        assert_eq!(m.bucket_start(utc(2026, 5, 31, 22)), utc(2026, 5, 31, 21));
        assert_eq!(m.bucket_end(utc(2026, 5, 31, 21)), utc(2026, 6, 30, 21));
        assert_eq!(m.bucket_start(utc(2026, 6, 30, 20)), utc(2026, 5, 31, 21));
        let hourly: Vec<Bar> = (0..48).map(|k| bar(1_780_000_000 + k * 3600, 1.0, 2.0 + k as f64, 0.5, 1.5)).collect();
        let d = resample_bars(&hourly, "4h", chrono_tz::UTC, 0).unwrap();
        assert!(d.len() >= 12 && d.len() <= 13);
    }
}
