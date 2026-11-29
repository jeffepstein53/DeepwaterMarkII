//! The four FX sessions (Sydney, Tokyo, London, New York): conventional business hours of each centre, Monday to Friday
//! in the centre's own calendar, daylight-saving aware through the tz database (port of the Qt app's
//! src/global/Sessions). Everything here is computed locally from the clock; no network.
//!
//! The user's clock is the system clock and zone, with the Qt app's test hooks (read once):
//!   DW_TZ=America/Bogota            use this IANA zone as the user's zone
//!   DW_NOW=2026-10-23T16:18:33      start the clock at this local time (in the user's zone); it then runs normally
use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveTime, Offset, TimeZone, Utc};
use chrono_tz::Tz;
use dw_core::i18n::{fill, tr};
use serde::Serialize;
use std::sync::OnceLock;

struct Clock {
    zone: Tz,
    zone_id: String,
    offset_ms: i64,
}
fn clock() -> &'static Clock {
    static C: OnceLock<Clock> = OnceLock::new();
    C.get_or_init(|| {
        let sys = iana_time_zone::get_timezone().ok();
        let want = std::env::var("DW_TZ").ok().filter(|t| t.parse::<Tz>().is_ok()).or(sys);
        let zone: Tz = want.as_deref().and_then(|t| t.parse().ok()).unwrap_or(chrono_tz::UTC);
        let mut offset_ms = 0;
        if let Ok(n) = std::env::var("DW_NOW") {
            let n = n.trim();
            let parsed = ["%Y-%m-%dT%H:%M:%S", "%Y-%m-%dT%H:%M", "%Y-%m-%d %H:%M:%S"].iter().find_map(|f| chrono::NaiveDateTime::parse_from_str(n, f).ok());
            if let Some(t) = parsed.and_then(|t| zone.from_local_datetime(&t).earliest()) {
                offset_ms = (t.with_timezone(&Utc) - Utc::now()).num_milliseconds();
            }
        }
        Clock { zone, zone_id: zone.name().to_string(), offset_ms }
    })
}

pub fn now_utc() -> DateTime<Utc> {
    Utc::now() + Duration::milliseconds(clock().offset_ms)
}
pub fn user_zone() -> Tz {
    clock().zone
}
pub fn user_zone_id() -> String {
    clock().zone_id.clone()
}
/// Milliseconds the clock is ahead of the system clock (DW_NOW), 0 normally.
pub fn offset_ms() -> i64 {
    clock().offset_ms
}
/// "UTC-5", "UTC+5:30", "UTC"
pub fn utc_offset_label(t: DateTime<Tz>) -> String {
    let off = t.offset().fix().local_minus_utc();
    if off == 0 {
        return "UTC".into();
    }
    let a = off.abs();
    let (h, m) = (a / 3600, (a % 3600) / 60);
    format!("UTC{}{}{}", if off < 0 { "-" } else { "+" }, h, if m > 0 { format!(":{m:02}") } else { String::new() })
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: &'static str,
    /// English (marked for translation, context "global").
    pub name: &'static str,
    pub tz: &'static str,
    /// Local business hours "HH:MM".
    pub open: &'static str,
    pub close: &'static str,
    pub flag: &'static str,
    /// Deepwater colours: open state, timeline bar (closed), bar label, dial arc (dim), card accent (closed).
    pub bright: &'static str,
    pub bar: &'static str,
    pub bar_text: &'static str,
    pub arc: &'static str,
    pub accent: &'static str,
    pub lat: f64,
    pub lon: f64,
    pub short_name: &'static str,
}
pub static SESSIONS: [Session; 4] = [
    Session { id: "sydney", name: "Sydney", tz: "Australia/Sydney", open: "07:00", close: "16:00", flag: "au", bright: "#a78bfa", bar: "#5f4f8c",
        bar_text: "#2a2242", arc: "#4b3f72", accent: "#594f66", lat: -33.87, lon: 151.21, short_name: "SYD" },
    Session { id: "tokyo", name: "Tokyo", tz: "Asia/Tokyo", open: "09:00", close: "18:00", flag: "jp", bright: "#e0645a", bar: "#884b43",
        bar_text: "#4a201c", arc: "#6e3434", accent: "#714031", lat: 35.68, lon: 139.69, short_name: "TKY" },
    Session { id: "london", name: "London", tz: "Europe/London", open: "08:00", close: "17:00", flag: "gb", bright: "#3fb6c4", bar: "#22707c",
        bar_text: "#0f3a40", arc: "#326860", accent: "#385c66", lat: 51.51, lon: -0.13, short_name: "LDN" },
    Session { id: "newyork", name: "New York", tz: "America/New_York", open: "08:00", close: "17:00", flag: "us", bright: "#e3c23a", bar: "#86710f",
        bar_text: "#3e3300", arc: "#70661f", accent: "#766006", lat: 40.71, lon: -74.01, short_name: "NY" },
];
pub fn sessions() -> &'static [Session] {
    &SESSIONS
}
/// Translated city name ("Londres" in French).
pub fn session_name(s: &Session) -> String {
    tr("global", s.name)
}

fn tz_of(s: &Session) -> Tz {
    s.tz.parse().unwrap_or(chrono_tz::UTC)
}
fn hm(s: &str) -> NaiveTime {
    NaiveTime::parse_from_str(s, "%H:%M").unwrap_or(NaiveTime::MIN)
}
fn weekday(d: NaiveDate) -> bool {
    d.weekday().number_from_monday() <= 5
}
/// Local wall time → UTC (a time skipped by a DST jump moves forward an hour, as Qt does).
fn at_local(tz: Tz, d: NaiveDate, t: NaiveTime) -> DateTime<Utc> {
    let n = d.and_time(t);
    match tz.from_local_datetime(&n) {
        chrono::LocalResult::Single(x) => x.with_timezone(&Utc),
        chrono::LocalResult::Ambiguous(a, _) => a.with_timezone(&Utc),
        chrono::LocalResult::None => tz.from_local_datetime(&(n + Duration::hours(1))).earliest().map(|x| x.with_timezone(&Utc)).unwrap_or_else(|| n.and_utc()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Span {
    pub open: DateTime<Utc>,
    pub close: DateTime<Utc>,
}
impl Span {
    pub fn contains(&self, t: DateTime<Utc>) -> bool {
        self.open <= t && t < self.close
    }
}
fn span_on(s: &Session, day: NaiveDate) -> Span {
    let tz = tz_of(s);
    Span { open: at_local(tz, day, hm(s.open)), close: at_local(tz, day, hm(s.close)) }
}

pub fn current_span(s: &Session, utc: DateTime<Utc>) -> Option<Span> {
    let d = utc.with_timezone(&tz_of(s)).date_naive();
    if !weekday(d) {
        return None;
    }
    let sp = span_on(s, d);
    sp.contains(utc).then_some(sp)
}
pub fn is_open(s: &Session, utc: DateTime<Utc>) -> bool {
    current_span(s, utc).is_some()
}
/// Next session that opens after utc.
pub fn next_span(s: &Session, utc: DateTime<Utc>) -> Option<Span> {
    let mut d = utc.with_timezone(&tz_of(s)).date_naive();
    for _ in 0..10 {
        if weekday(d) {
            let sp = span_on(s, d);
            if sp.open > utc {
                return Some(sp);
            }
        }
        d = d.succ_opt()?;
    }
    None
}
pub fn current_or_next(s: &Session, utc: DateTime<Utc>) -> Option<Span> {
    current_span(s, utc).or_else(|| next_span(s, utc))
}
pub fn live_count(utc: DateTime<Utc>) -> usize {
    sessions().iter().filter(|s| is_open(s, utc)).count()
}

fn day_bounds(day: NaiveDate, zone: Tz) -> (DateTime<Utc>, DateTime<Utc>) {
    (at_local(zone, day, NaiveTime::MIN), at_local(zone, day.succ_opt().unwrap_or(day), NaiveTime::MIN))
}

/// Position of t on its own day's 24 h axis, minutes 0..1440 (scaled on 23 h / 25 h DST days).
pub fn day_minutes(t: DateTime<Utc>, zone: Tz) -> f64 {
    let (d0, d1) = day_bounds(t.with_timezone(&zone).date_naive(), zone);
    let len = (d1 - d0).num_seconds() as f64;
    if len > 0.0 { (t - d0).num_seconds() as f64 / len * 1440.0 } else { 0.0 }
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DaySegment {
    /// Minutes from the user's midnight, 0..1440.
    pub start_min: i64,
    pub end_min: i64,
    /// The whole session.
    pub span: Span,
}
/// Parts of a session that fall on the user's calendar day `day` (weekend sessions skipped).
pub fn segments_on_day(s: &Session, day: NaiveDate, zone: Tz) -> Vec<DaySegment> {
    let (d0, d1) = day_bounds(day, zone);
    let day_len = (d1 - d0).num_seconds() / 60;
    let mut out = vec![];
    for k in -2..=2 {
        let ld = day + Duration::days(k);
        if !weekday(ld) {
            continue;
        }
        let sp = span_on(s, ld);
        if sp.close <= d0 || sp.open >= d1 {
            continue;
        }
        let mut a = ((sp.open - d0).num_seconds() / 60).max(0);
        let mut b = ((sp.close - d0).num_seconds() / 60).min(day_len);
        // scale to a 24 h axis on DST days so 24:00 stays at the right edge
        if day_len != 1440 && day_len > 0 {
            a = a * 1440 / day_len;
            b = b * 1440 / day_len;
        }
        if b > a {
            out.push(DaySegment { start_min: a, end_min: b, span: sp });
        }
    }
    out.sort_by_key(|x| x.start_min);
    out
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overlap {
    pub start_min: i64,
    pub end_min: i64,
    /// Indexes in sessions().
    pub sessions: Vec<usize>,
}
/// Windows of the user's day where two or more sessions are open together.
pub fn overlaps_on_day(day: NaiveDate, zone: Tz) -> Vec<Overlap> {
    let mut ev: Vec<(i64, usize, bool)> = vec![];
    for (i, s) in sessions().iter().enumerate() {
        for seg in segments_on_day(s, day, zone) {
            ev.push((seg.start_min, i, true));
            ev.push((seg.end_min, i, false));
        }
    }
    // closes before opens at the same minute
    ev.sort_by(|a, b| a.0.cmp(&b.0).then((a.2 as u8).cmp(&(b.2 as u8))));
    let mut out: Vec<Overlap> = vec![];
    let mut open: Vec<usize> = vec![];
    let mut last = 0;
    for (m, idx, op) in ev {
        if open.len() >= 2 && m > last {
            let mut sorted = open.clone();
            sorted.sort();
            match out.last_mut() {
                Some(o) if o.end_min == last && o.sessions == sorted => o.end_min = m,
                _ => out.push(Overlap { start_min: last, end_min: m, sessions: sorted }),
            }
        }
        if op {
            open.push(idx);
        } else if let Some(p) = open.iter().position(|&x| x == idx) {
            open.remove(p);
        }
        last = m;
    }
    out
}

/// "1d 22h 41m" (floor); under one hour "41m 12s".
pub fn countdown(secs: i64) -> String {
    let secs = secs.max(0);
    let (d, h, m, s) = (secs / 86400, (secs % 86400) / 3600, (secs % 3600) / 60, secs % 60);
    if d > 0 {
        return fill(&tr("global", "%1d %2h %3m"), &[&d.to_string(), &h.to_string(), &m.to_string()]);
    }
    if h > 0 {
        return fill(&tr("global", "%1h %2m"), &[&h.to_string(), &m.to_string()]);
    }
    fill(&tr("global", "%1m %2s"), &[&m.to_string(), &format!("{s:02}")])
}

/// Hours of a span in a zone: "15:00-00:00".
pub fn span_hours(sp: Option<Span>, zone: Tz) -> String {
    match sp {
        None => "—".into(),
        Some(sp) => format!("{}-{}", sp.open.with_timezone(&zone).format("%H:%M"), sp.close.with_timezone(&zone).format("%H:%M")),
    }
}

/// "FX BETWEEN SESSIONS", "LONDON SESSION LIVE", "LONDON · NEW YORK OVERLAP", "WEEKEND · FX MARKETS CLOSED"
pub fn status_line(utc: DateTime<Utc>) -> String {
    let open: Vec<String> = sessions().iter().filter(|s| is_open(s, utc)).map(|s| session_name(s).to_uppercase()).collect();
    if open.is_empty() {
        // the FX week closes at 17:00 New York on Friday and reopens with Sydney on Monday morning (Sunday in New York)
        let ny = utc.with_timezone(&chrono_tz::America::New_York);
        let dow = ny.weekday().number_from_monday();
        if (dow == 5 && ny.time() >= NaiveTime::from_hms_opt(17, 0, 0).unwrap()) || dow >= 6 {
            return tr("global", "WEEKEND · FX MARKETS CLOSED");
        }
        return tr("global", "FX BETWEEN SESSIONS");
    }
    if open.len() == 1 {
        return fill(&tr("global", "%1 SESSION LIVE"), &[&open[0]]);
    }
    fill(&tr("global", "%1 OVERLAP"), &[&open.join(" · ")])
}

// ------------------------------------------------------------------------------------------------ RPC views
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionState {
    pub id: &'static str,
    pub name: String,
    pub open: bool,
    pub current: Option<Span>,
    pub next: Option<Span>,
    /// Current or next span in the user's zone: "15:00-00:00".
    pub hours: String,
    /// Seconds until it closes (open) or opens (closed).
    pub seconds: Option<i64>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub utc: DateTime<Utc>,
    pub zone: String,
    pub offset_label: String,
    pub sessions: Vec<SessionState>,
    pub live: usize,
    pub status: String,
}
pub fn state(utc: DateTime<Utc>) -> State {
    let zone = user_zone();
    State {
        utc,
        zone: user_zone_id(),
        offset_label: utc_offset_label(utc.with_timezone(&zone)),
        sessions: sessions()
            .iter()
            .map(|s| {
                let (c, n) = (current_span(s, utc), next_span(s, utc));
                SessionState {
                    id: s.id,
                    name: session_name(s),
                    open: c.is_some(),
                    current: c,
                    next: n,
                    hours: span_hours(c.or(n), zone),
                    seconds: c.map(|c| (c.close - utc).num_seconds()).or(n.map(|n| (n.open - utc).num_seconds())),
                }
            })
            .collect(),
        live: live_count(utc),
        status: status_line(utc),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Day {
    pub day: NaiveDate,
    pub zone: String,
    /// Per session (sessions() order).
    pub segments: Vec<Vec<DaySegment>>,
    pub overlaps: Vec<Overlap>,
    /// Now on the day's 24 h axis (minutes), when the day is today.
    pub now_min: Option<f64>,
}
pub fn day(day: NaiveDate, zone: Tz) -> Day {
    let now = now_utc();
    Day {
        day,
        zone: zone.name().to_string(),
        segments: sessions().iter().map(|s| segments_on_day(s, day, zone)).collect(),
        overlaps: overlaps_on_day(day, zone),
        now_min: (now.with_timezone(&zone).date_naive() == day).then(|| day_minutes(now, zone)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn utc(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }
    #[test]
    fn spans_and_status() {
        crate::test_env();
        let ldn = &SESSIONS[2];
        // Friday 2026-10-23 12:00 UTC = 13:00 London (BST): open
        let t = utc("2026-10-23T12:00:00Z");
        assert!(is_open(ldn, t));
        assert_eq!(current_span(ldn, t).unwrap().open, utc("2026-10-23T07:00:00Z"));
        // next London after Friday's close: Monday 26 (GMT after the 25 Oct switch) 08:00 = 08:00 UTC
        assert_eq!(next_span(ldn, utc("2026-10-23T17:00:00Z")).unwrap().open, utc("2026-10-26T08:00:00Z"));
        assert_eq!(status_line(utc("2026-10-24T12:00:00Z")), "WEEKEND · FX MARKETS CLOSED");
        assert_eq!(status_line(utc("2026-10-23T10:00:00Z")), "LONDON SESSION LIVE");
        assert_eq!(status_line(utc("2026-10-23T13:00:00Z")), "LONDON · NEW YORK OVERLAP");
        assert_eq!(countdown(86400 + 3600 * 22 + 41 * 60 + 5), "1d 22h 41m");
        assert_eq!(countdown(41 * 60 + 2), "41m 02s");
    }
    #[test]
    fn day_axis_and_overlaps() {
        crate::test_env();
        let z: Tz = "Europe/Paris".parse().unwrap();
        let d = NaiveDate::from_ymd_opt(2026, 10, 21).unwrap();
        let segs = segments_on_day(&SESSIONS[2], d, z);
        assert_eq!(segs.len(), 1);
        assert_eq!((segs[0].start_min, segs[0].end_min), (9 * 60, 18 * 60));
        let ov = overlaps_on_day(d, z);
        // Tokyo/Sydney overnight, Tokyo/London morning, London/New York afternoon
        assert!(ov.iter().any(|o| o.sessions == vec![2, 3] && o.start_min == 14 * 60 && o.end_min == 18 * 60));
        // DST day (25 h): 24:00 still at 1440
        let long = NaiveDate::from_ymd_opt(2026, 10, 25).unwrap();
        assert!((day_minutes(utc("2026-10-25T22:59:59Z"), z) - 1440.0).abs() < 0.1);
        let _ = long;
        let tz: Tz = "Asia/Kolkata".parse().unwrap();
        assert_eq!(utc_offset_label(utc("2026-10-25T00:00:00Z").with_timezone(&tz)), "UTC+5:30");
    }
}
