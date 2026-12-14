//! Services of the "global" domain (ported from the Qt app's src/global):
//! - [`sessions`]: the user's clock (DW_TZ / DW_NOW hooks), the four FX sessions, day segments, overlaps, status line.
//! - [`fxstrength`]: currency strength of the eight majors from the 28 major pairs.
//! The Qt folder's painting helpers (Look, FrameClock, PageScroll) are interface code: the Global pages draw them.
//!
//! RPC methods: see `register` (typed wrappers in ui/api/global.ts).
pub mod fxstrength;
pub mod sessions;

/// Tests run in a test profile (never the user's settings, whose language would change the texts).
#[cfg(test)]
pub(crate) fn test_env() {
    static O: std::sync::Once = std::sync::Once::new();
    O.call_once(|| std::env::set_var("DW_PROFILE", std::env::temp_dir().join(format!("dw-global-tests-{}", std::process::id()))));
}

use chrono::{DateTime, NaiveDate, Utc};
use dw_core::Registry;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Deserialize, Default)]
#[serde(default)]
struct AtUtc {
    utc: Option<DateTime<Utc>>,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct DayArgs {
    /// "YYYY-MM-DD", default: today in the zone
    day: Option<NaiveDate>,
    /// IANA zone, default: the user's
    zone: Option<String>,
}
#[derive(Deserialize)]
struct Secs {
    secs: i64,
}
#[derive(Deserialize)]
struct FxArgs {
    timeframe: fxstrength::Timeframe,
    #[serde(default)]
    refresh: bool,
    /// wait for fresh data rather than answer with the last (the background daemon)
    #[serde(default)]
    wait: bool,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SessionView {
    #[serde(flatten)]
    s: sessions::Session,
    name_text: String,
}

pub fn register(r: &mut Registry) {
    r.method("clock.info", |_: Value| async {
        let now = sessions::now_utc();
        Ok(json!({
            "zone": sessions::user_zone_id(),
            "offsetMs": sessions::offset_ms(),
            "nowUtc": now,
            "offsetLabel": sessions::utc_offset_label(now.with_timezone(&sessions::user_zone())),
        }))
    });
    r.method("sessions.list", |_: Value| async {
        Ok(sessions::sessions().iter().map(|s| SessionView { s: s.clone(), name_text: sessions::session_name(s) }).collect::<Vec<_>>())
    });
    r.method("sessions.state", |a: AtUtc| async move { Ok(sessions::state(a.utc.unwrap_or_else(sessions::now_utc))) });
    r.method("sessions.day", |a: DayArgs| async move {
        let zone: chrono_tz::Tz = a.zone.as_deref().and_then(|z| z.parse().ok()).unwrap_or_else(sessions::user_zone);
        let day = a.day.unwrap_or_else(|| sessions::now_utc().with_timezone(&zone).date_naive());
        Ok(sessions::day(day, zone))
    });
    r.method("sessions.countdown", |a: Secs| async move { Ok(sessions::countdown(a.secs)) });
    r.method("fxStrength.load", |a: FxArgs| async move { Ok(fxstrength::serve(a.timeframe, a.refresh, a.wait).await) });
    r.method("fxStrength.info", |_: Value| async {
        Ok(json!({ "currencies": fxstrength::CURRENCIES, "timeframes": fxstrength::TIMEFRAME_LABELS, "pairs": fxstrength::pairs() }))
    });
}
