//! When to ask the calendar's actuals feed (Myfxbook) again (the Qt app's news/ActualsPace.h). Pure arithmetic.
//!
//! The source asks for one request per 5 minutes at most; within that limit the request is placed just after a release
//! instead of on a fixed timer. No request is added, one is moved; none is moved while a release already out has not
//! been asked for.
use chrono::{DateTime, Duration, Utc};

pub const EVERY_SEC: i64 = 300;
pub const LAG_SEC: i64 = 75;
pub const TTL_SEC: i64 = EVERY_SEC - 5;

/// A release out (its lag included) that no request has come after yet.
pub fn pending(last: DateTime<Utc>, at: DateTime<Utc>, releases: &[DateTime<Utc>]) -> bool {
    releases.iter().any(|r| {
        let t = *r + Duration::seconds(LAG_SEC);
        t > last && t < at
    })
}

/// Next request. `last`: the last one (None: none yet).
pub fn next_poll(last: Option<DateTime<Utc>>, now: DateTime<Utc>, releases: &[DateTime<Utc>]) -> DateTime<Utc> {
    let base = match last {
        Some(l) => now.max(l + Duration::seconds(EVERY_SEC)),
        None => now,
    };
    if let Some(l) = last {
        if pending(l, base, releases) {
            return base;
        }
    }
    let mut best: Option<DateTime<Utc>> = None;
    for r in releases {
        let target = *r + Duration::seconds(LAG_SEC);
        if target < base || target >= base + Duration::seconds(EVERY_SEC) {
            continue;
        }
        if best.map(|b| target < b).unwrap_or(true) {
            best = Some(target);
        }
    }
    best.unwrap_or(base)
}

/// Age under which the copy in hand is good enough for a request made now.
pub fn ttl_sec(last: Option<DateTime<Utc>>, now: DateTime<Utc>, releases: &[DateTime<Utc>]) -> i64 {
    let Some(last) = last else { return TTL_SEC };
    if pending(last, now, releases) {
        return TTL_SEC;
    }
    for r in releases {
        let wait = (*r + Duration::seconds(LAG_SEC) - now).num_seconds();
        if wait > 2 && wait < EVERY_SEC && (now - last).num_seconds() < 2 * EVERY_SEC {
            return 2 * EVERY_SEC;
        }
    }
    TTL_SEC
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    fn t(h: u32, m: u32, s: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 20, h, m, s).unwrap()
    }
    // tests/freshness of the Qt app (ActualsPace)
    #[test]
    fn plain_timer_without_releases() {
        assert_eq!(next_poll(Some(t(12, 0, 0)), t(12, 1, 0), &[]), t(12, 5, 0));
        assert_eq!(next_poll(None, t(12, 1, 0), &[]), t(12, 1, 0));
    }
    #[test]
    fn moved_just_after_a_release() {
        // release 13:30: the poll due at 13:28 would leave 13:31:15 waiting until 13:33; it is held until 13:31:15
        let r = [t(13, 30, 0)];
        assert_eq!(next_poll(Some(t(13, 23, 0)), t(13, 24, 0), &r), t(13, 31, 15));
        // a release out that no request has followed: asked at once (base)
        assert_eq!(next_poll(Some(t(13, 29, 0)), t(13, 40, 0), &r), t(13, 40, 0));
    }
    #[test]
    fn ttl_waits_for_the_planned_poll() {
        let r = [t(13, 30, 0)];
        assert_eq!(ttl_sec(Some(t(13, 27, 0)), t(13, 28, 0), &r), 2 * EVERY_SEC);
        assert_eq!(ttl_sec(Some(t(13, 27, 0)), t(13, 20, 0), &[]), TTL_SEC);
        assert_eq!(ttl_sec(None, t(13, 28, 0), &r), TTL_SEC);
    }
}
