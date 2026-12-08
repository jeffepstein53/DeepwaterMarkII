//! Where merchant ships went, month by month (Geo › History's heat layer), from Global Fishing Watch's AIS vessel
//! presence (4Wings API, dataset `public-global-presence:latest`: every vessel's AIS position once an hour, satellite and
//! terrestrial receivers, since 2012, up to 4 days ago).
//!
//!   key      the user's own free token (globalfishingwatch.org/our-apis/tokens), settings key `keys.gfw`; GFW's API terms
//!            allow non-commercial use only (CC BY-NC 4.0) and ask for "Powered by Global Fishing Watch".
//!   filter   vessel_type "cargo": GFW's class for cargo ships and tankers alike.
//!   tiles    POST /4wings/generate-png makes the colour style of one month and returns the tiles' URL template; the
//!            16 PNG tiles of zoom 2 (Web Mercator, 1024 px around the world) are then read with the same token. The
//!            page lays them on its globe. A past month is kept 30 days in the HTTP cache, the current one 1 day.
//!
//! Method `geo.heatmap` (typed wrapper in ui/api/geo.ts).
use base64::Engine;
use chrono::{Datelike, NaiveDate, Utc};
use dw_core::{net, settings, sources, Registry};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const SOURCE_ID: &str = "gfw";
pub const HOST: &str = "gateway.api.globalfishingwatch.org";
const API: &str = "https://gateway.api.globalfishingwatch.org/v3/4wings";
const DATASET: &str = "public-global-presence:latest";
const FILTER: &str = "vessel_type in (\"cargo\")";
/// The tiles' zoom: 4 × 4 tiles of 256 px.
pub const ZOOM: u32 = 2;
/// GFW publishes presence up to this many days ago.
const LAG_DAYS: i64 = 4;
/// The heat's colour (the Geo tab's container-lane blue).
const COLOUR: &str = "#4fb3d9";

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct HeatArgs {
    /// "YYYY-MM"
    pub month: String,
}

#[derive(Serialize, Debug, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum HeatStatus {
    #[default]
    Ok,
    /// No token in Sources.
    NoKey,
    /// Switched off in Sources.
    Disabled,
    /// The month is not published yet.
    Later,
    Error,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Tile {
    pub x: u32,
    pub y: u32,
    /// The PNG, base64.
    pub png: String,
}

#[derive(Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Heat {
    pub status: HeatStatus,
    pub error: String,
    pub month: String,
    /// The days the layer covers ("YYYY-MM-DD,YYYY-MM-DD", the end excluded).
    pub range: String,
    pub zoom: u32,
    pub tiles: Vec<Tile>,
    /// The colour ramp GFW baked into the tiles (its own JSON: colours and presence-hour steps per zoom).
    pub ramp: Value,
}

/// The days of `month` GFW has, as its `date-range` ("first,end" with the end excluded); None when none yet.
pub fn month_range(month: &str, today: NaiveDate) -> Option<String> {
    let first = NaiveDate::parse_from_str(&format!("{month}-01"), "%Y-%m-%d").ok()?;
    let next = if first.month() == 12 { NaiveDate::from_ymd_opt(first.year() + 1, 1, 1)? } else { NaiveDate::from_ymd_opt(first.year(), first.month() + 1, 1)? };
    let avail = today - chrono::Duration::days(LAG_DAYS);
    let end = next.min(avail);
    (end > first).then(|| format!("{},{}", first.format("%Y-%m-%d"), end.format("%Y-%m-%d")))
}

fn query(range: &str) -> String {
    let mut q = url::form_urlencoded::Serializer::new(String::new());
    q.append_pair("interval", "DAY");
    q.append_pair("datasets[0]", DATASET);
    q.append_pair("filters[0]", FILTER);
    q.append_pair("date-range", range);
    q.append_pair("color", COLOUR);
    q.finish()
}

/// What a refusal of GFW's means for the user.
fn describe(rep: &net::Reply) -> String {
    let detail = serde_json::from_slice::<Value>(&rep.body)
        .ok()
        .and_then(|v| {
            let m = v["messages"].get(0).map(|m| m["detail"].as_str().or(m["title"].as_str()).unwrap_or("").to_string());
            m.or_else(|| v["error"].as_str().map(String::from))
        })
        .filter(|s| !s.is_empty());
    match rep.status {
        401 | 403 => dw_core::i18n::tr("geo", "Global Fishing Watch refused the token: check it in Sources"),
        429 => dw_core::i18n::tr("geo", "Global Fishing Watch's request limit is reached: try again later"),
        _ => match detail {
            Some(d) => format!("{} ({d})", rep.describe()),
            None => rep.describe(),
        },
    }
}

pub async fn heatmap(a: HeatArgs) -> Heat {
    let mut out = Heat { month: a.month.clone(), zoom: ZOOM, ..Default::default() };
    let key = settings::api_key(SOURCE_ID);
    if key.is_empty() {
        out.status = HeatStatus::NoKey;
        return out;
    }
    if sources::is_disabled(SOURCE_ID) {
        out.status = HeatStatus::Disabled;
        return out;
    }
    let today = Utc::now().date_naive();
    let Some(range) = month_range(&a.month, today) else {
        out.status = HeatStatus::Later;
        return out;
    };
    out.range = range.clone();
    // a month that is over does not change: kept a month; the current one a day
    let complete = range.split(',').nth(1).and_then(|e| NaiveDate::parse_from_str(e, "%Y-%m-%d").ok()).is_some_and(|e| e.day() == 1);
    let ttl = if complete { 30 * 86400 } else { 86400 };
    let auth = format!("Bearer {key}");
    let style = net::fetch(
        net::Request::post(format!("{API}/generate-png?{}", query(&range)), Vec::new())
            .header("Authorization", &auth)
            .header("Content-Type", "application/json")
            .ttl(ttl)
            .timeout_ms(60_000),
    )
    .await;
    if !style.ok() {
        out.status = HeatStatus::Error;
        out.error = describe(&style);
        return out;
    }
    let v: Value = serde_json::from_slice(&style.body).unwrap_or_default();
    let Some(template) = v["url"].as_str().filter(|u| u.starts_with(&format!("https://{HOST}/"))) else {
        out.status = HeatStatus::Error;
        out.error = dw_core::i18n::tr("geo", "Global Fishing Watch sent no tile address");
        return out;
    };
    out.ramp = v["colorRamp"].clone();
    let n = 1u32 << ZOOM;
    let reqs = (0..n).flat_map(|y| (0..n).map(move |x| (x, y))).map(|(x, y)| {
        let url = template.replace("{z}", &ZOOM.to_string()).replace("{x}", &x.to_string()).replace("{y}", &y.to_string());
        let auth = auth.clone();
        async move { (x, y, net::fetch(net::Request::get(url).header("Authorization", &auth).ttl(ttl).timeout_ms(60_000)).await) }
    });
    for (x, y, rep) in futures::future::join_all(reqs).await {
        // 204: an empty tile (no ship there that month)
        if rep.status == 204 || (rep.ok() && rep.body.is_empty()) {
            continue;
        }
        if !rep.ok() {
            out.status = HeatStatus::Error;
            out.error = describe(&rep);
            out.tiles.clear();
            return out;
        }
        out.tiles.push(Tile { x, y, png: base64::engine::general_purpose::STANDARD.encode(rep.body.as_slice()) });
    }
    out
}

pub fn register(r: &mut Registry) {
    r.source(sources::Source {
        id: SOURCE_ID.into(),
        publisher: "Global Fishing Watch (AIS vessel presence)".into(),
        hosts: vec![HOST.into()],
        access: sources::Access::Key,
        pace_ms: 200,
        parallel: 4,
        data: "Monthly heat map of where cargo ships and tankers were (AIS vessel presence, 4Wings API), for Geo › History".into(),
        terms: "Free API token of the user's own (globalfishingwatch.org/our-apis/tokens), non-commercial use only \
                (CC BY-NC 4.0), \"Powered by Global Fishing Watch\"; settings key keys.gfw"
            .into(),
        pages: vec!["geo/history".into()],
        key_name: SOURCE_ID.into(),
        ..Default::default()
    });
    r.method("geo.heatmap", |a: HeatArgs| async move { Ok(heatmap(a).await) });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn a_month_ends_where_gfw_does() {
        assert_eq!(month_range("2026-10", d("2026-12-08")).as_deref(), Some("2026-10-01,2026-11-01"));
        assert_eq!(month_range("2025-12", d("2026-12-08")).as_deref(), Some("2025-12-01,2026-01-01"));
        assert_eq!(month_range("2026-12", d("2026-12-08")).as_deref(), Some("2026-12-01,2026-12-04"));
        assert_eq!(month_range("2026-12", d("2026-12-03")), None);
        assert_eq!(month_range("2027-01", d("2026-12-08")), None);
        assert_eq!(month_range("junk", d("2026-12-08")), None);
    }

    #[test]
    fn refusals_are_explained() {
        let rep = net::Reply { status: 401, body: std::sync::Arc::new(br#"{"error":"Unauthorized","statusCode":401}"#.to_vec()), ..Default::default() };
        assert!(describe(&rep).contains("token"));
        let rep = net::Reply { status: 422, body: std::sync::Arc::new(br#"{"messages":[{"title":"date-range","detail":"bad range"}]}"#.to_vec()), ..Default::default() };
        assert_eq!(describe(&rep), "HTTP 422 (bad range)");
    }
}
