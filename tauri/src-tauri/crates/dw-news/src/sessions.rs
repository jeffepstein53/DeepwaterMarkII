//! The three trading sessions recapped by Global › Session Recap, DST-aware (the Qt app's wire/Sessions).
//! Windows in each city's own clock: Tokyo 09:00–15:00, London 08:00–16:30, New York 08:30–16:00. A session belongs to
//! its city's calendar date; weekends have no session.
use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveTime, TimeZone, Utc, Weekday};
use dw_core::i18n::tr;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Market {
    Tokyo,
    London,
    NewYork,
}

struct Def {
    tz: chrono_tz::Tz,
    open: (u32, u32),
    close: (u32, u32),
    name: &'static str,
    code: &'static str,
    flag: &'static str,
}
fn def(m: Market) -> Def {
    match m {
        Market::Tokyo => Def { tz: chrono_tz::Asia::Tokyo, open: (9, 0), close: (15, 0), name: "TOKYO", code: "TKY", flag: "jp" },
        Market::London => Def { tz: chrono_tz::Europe::London, open: (8, 0), close: (16, 30), name: "LONDON", code: "LDN", flag: "gb" },
        Market::NewYork => Def { tz: chrono_tz::America::New_York, open: (8, 30), close: (16, 0), name: "NEW YORK", code: "NYC", flag: "us" },
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub market: Market,
    /// The city's own date.
    pub date: NaiveDate,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    /// "NEW YORK" in the interface language.
    pub name: String,
    pub code: String,
    pub flag: String,
    /// "2026-10-23/NYC".
    pub key: String,
}
impl Session {
    pub fn contains(&self, t: &DateTime<Utc>) -> bool {
        *t >= self.start && *t < self.end
    }
}

pub fn markets() -> [Market; 3] {
    [Market::Tokyo, Market::London, Market::NewYork]
}

pub fn session(m: Market, d: NaiveDate) -> Option<Session> {
    if matches!(d.weekday(), Weekday::Sat | Weekday::Sun) {
        return None;
    }
    let x = def(m);
    let at = |h: u32, mi: u32| x.tz.from_local_datetime(&d.and_time(NaiveTime::from_hms_opt(h, mi, 0)?)).earliest().map(|t| t.with_timezone(&Utc));
    let start = at(x.open.0, x.open.1)?;
    let end = at(x.close.0, x.close.1)?;
    Some(Session {
        market: m,
        date: d,
        start,
        end,
        name: tr("wire", x.name),
        code: x.code.into(),
        flag: x.flag.into(),
        key: format!("{}/{}", d.format("%Y-%m-%d"), x.code),
    })
}

/// Sessions whose start lies in [from, to] (UTC), newest first.
pub fn sessions_between(from: DateTime<Utc>, to: DateTime<Utc>) -> Vec<Session> {
    let mut out = vec![];
    let mut d = from.date_naive() - Duration::days(1);
    let last = to.date_naive() + Duration::days(1);
    while d <= last {
        for m in markets() {
            if let Some(s) = session(m, d) {
                if s.start >= from && s.start <= to {
                    out.push(s);
                }
            }
        }
        d += Duration::days(1);
    }
    out.sort_by(|a, b| b.start.cmp(&a.start));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dst() {
        // New York 08:30 is 13:30 UTC in winter, 12:30 in summer
        let w = session(Market::NewYork, NaiveDate::from_ymd_opt(2026, 11, 20).unwrap()).unwrap();
        assert_eq!(w.start.format("%H:%M").to_string(), "13:30");
        let s = session(Market::NewYork, NaiveDate::from_ymd_opt(2026, 7, 20).unwrap()).unwrap();
        assert_eq!(s.start.format("%H:%M").to_string(), "12:30");
        assert!(session(Market::London, NaiveDate::from_ymd_opt(2026, 11, 21).unwrap()).is_none());
    }
}
