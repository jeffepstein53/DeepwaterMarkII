//! Economic calendar service (the Qt app's news::Calendar): News › Calendar, Squawk, Session Recap, Overview, the
//! Fundamental Heatmap and the macro data read it.
//!
//! Sources: ForexFactory weekly export (nfs.faireconomy.media: time, currency, impact, forecast, previous; only the
//! current week exists there) and Myfxbook's economic calendar RSS (actuals of recent releases), plus the wire's data
//! headlines and the statistics offices' own series (history.rs). Weeks are recorded under
//! `paths::data("news/calendar")/week-YYYY-MM-DD.json` (the Qt app's files and format), so past weeks stay available.
//!
//! Events pushed to the interface: `calendar` = `{ week: "YYYY-MM-DD" }` (a week loaded or changed),
//! `calendar.actual` = an `EventView` (an actual arrived).
use crate::actualspace;
use crate::headline::DataHeadline;
use crate::history;
use crate::util::{iso, iso_opt, parse_date, parse_iso, week_start};
use crate::value::{convert_like, format_like, mult, parse_value, same_decimals, same_figure, Value};
use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, TimeZone, Utc};
use dw_core::i18n::{tr, trf};
use dw_core::{events, net, paths, Access, Registry, Source};
use fancy_regex::Regex as FRegex;
use parking_lot::Mutex;
use regex::Regex;
use serde::Serialize;
use serde_json::{json, Map, Value as J};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::OnceLock;
use tokio::sync::Notify;

pub fn register_sources(r: &mut Registry) {
    let pages: Vec<String> = ["news/calendar", "news/squawk", "global/session-recap", "global/overview"].iter().map(|s| s.to_string()).collect();
    r.source(Source { id: "forexfactory".into(), publisher: "Forex Factory (Fair Economy)".into(), hosts: vec!["nfs.faireconomy.media".into()],
        access: Access::Keyless, pace_ms: 300_000, data: "Weekly economic calendar: time, currency, impact, forecast, previous".into(),
        terms: "Public weekly calendar export offered by Forex Factory for third-party use; asks for low request rates (one download per 5 minutes at most; cached 15 min)".into(),
        pages: pages.clone(), ..Default::default() });
    r.source(Source { id: "myfxbook-calendar".into(), publisher: "Myfxbook (economic calendar RSS)".into(), hosts: vec!["www.myfxbook.com".into()],
        access: Access::Keyless, pace_ms: 2000, data: "Economic calendar RSS: actual values of recent releases".into(),
        terms: "Public RSS feed published for readers; polled every 5 minutes at most. The calendar pages themselves are behind a Cloudflare challenge and are not used".into(),
        pages, ..Default::default() });
}

// ------------------------------------------------------------------------------------------------ model
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum Impact {
    Holiday = 0,
    Low = 1,
    Medium = 2,
    High = 3,
}
impl Impact {
    fn from_i(i: i64) -> Impact {
        match i {
            0 => Impact::Holiday,
            2 => Impact::Medium,
            3 => Impact::High,
            _ => Impact::Low,
        }
    }
}
pub fn impact_name(i: Impact) -> String {
    tr("news", match i {
        Impact::High => "High",
        Impact::Medium => "Medium",
        Impact::Holiday => "Holiday",
        Impact::Low => "Low",
    })
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BankForecast {
    pub bank: String,
    pub value: Value,
    pub source: String,
    pub url: String,
    pub published: Option<NaiveDate>,
}

/// Another figure of the same release ("PCE Price Index YoY" beside Core PCE m/m).
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Detail {
    pub name: String,
    pub actual: String,
    pub forecast: String,
    pub previous: String,
    pub revised: String,
    pub source: String,
    pub at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    /// "<ccy>|<title>|<utc time>".
    pub key: String,
    /// Same indicator across weeks: "<ccy>|<title>".
    pub series_key: String,
    pub time: DateTime<Utc>,
    pub all_day: bool,
    pub currency: String,
    pub title: String,
    /// Without the period suffix ("CPI").
    pub name: String,
    /// "ANNUAL" / "MONTHLY" / "QUARTERLY" / "3-MONTH" / "".
    pub period: String,
    pub period_raw: String,
    pub impact: Impact,
    pub actual: Value,
    pub forecast: Value,
    pub previous: Value,
    pub low: Value,
    pub high: Value,
    pub banks: Vec<BankForecast>,
    pub forecast_source: String,
    pub actual_source: String,
    pub actual_detail: String,
    pub actual_at: Option<DateTime<Utc>>,
    pub actual_pub: Option<DateTime<Utc>>,
    /// How many of the calendar's own figures the source of the actual repeats (0..2); 9: official series; -1: old.
    pub quality: i32,
    pub other: String,
    pub also: Vec<String>,
    pub revised: Value,
    pub revised_source: String,
    pub details: Vec<Detail>,
}
impl Default for Event {
    fn default() -> Self {
        Event {
            key: String::new(), series_key: String::new(), time: Utc.timestamp_opt(0, 0).unwrap(), all_day: false, currency: String::new(),
            title: String::new(), name: String::new(), period: String::new(), period_raw: String::new(), impact: Impact::Low,
            actual: Value::default(), forecast: Value::default(), previous: Value::default(), low: Value::default(), high: Value::default(),
            banks: vec![], forecast_source: "ForexFactory".into(), actual_source: String::new(), actual_detail: String::new(),
            actual_at: None, actual_pub: None, quality: -1, other: String::new(), also: vec![], revised: Value::default(),
            revised_source: String::new(), details: vec![],
        }
    }
}

impl Event {
    /// actual − forecast in the actual's unit; NaN when one is missing.
    pub fn surprise(&self) -> f64 {
        if !self.actual.num() || !self.forecast.num() {
            return f64::NAN;
        }
        if self.actual.suffix == self.forecast.suffix {
            return self.actual.v - self.forecast.v;
        }
        if self.actual.suffix == "%" || self.forecast.suffix == "%" {
            return f64::NAN;
        }
        (self.actual.scaled() - self.forecast.scaled()) / mult(&self.actual.suffix)
    }
    pub fn surprise_text(&self) -> String {
        let s = self.surprise();
        if !s.is_finite() {
            return String::new();
        }
        let mut like = self.actual.clone();
        like.decimals = self.actual.decimals.max(self.forecast.decimals);
        format_like(s, &like, true)
    }
    /// +1 actual > previous (revised when it was), -1 below, 0 equal / unknown.
    pub fn direction(&self) -> i32 {
        if !self.actual.num() || !self.previous.num() {
            return 0;
        }
        let a = self.actual.scaled();
        let p = if self.revised.num() { self.revised.scaled() } else { self.previous.scaled() };
        if a > p { 1 } else if a < p { -1 } else { 0 }
    }
    pub fn released(&self) -> bool {
        self.actual.has()
    }
    pub fn is_speech(&self) -> bool {
        let t = self.title.to_lowercase();
        t.contains("speaks") || t.contains("speech") || t.contains("testifies") || t.contains("press conference")
    }
    pub fn has_range(&self) -> bool {
        self.low.num() && self.high.num()
    }
}

fn split_period(e: &mut Event) {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"(?i)\s+(y/y|m/m|q/q|3m/3m|q/q annualized)$").unwrap());
    e.name = e.title.clone();
    e.period.clear();
    e.period_raw.clear();
    let Some(m) = re.captures(&e.title) else { return };
    e.period_raw = m[1].to_lowercase();
    e.name = e.title[..m.get(0).unwrap().start()].trim().to_string();
    e.period = if e.period_raw == "y/y" {
        "ANNUAL".into()
    } else if e.period_raw == "m/m" {
        "MONTHLY".into()
    } else if e.period_raw.starts_with("q/q") {
        "QUARTERLY".into()
    } else {
        "3-MONTH".into()
    };
}
fn finish(e: &mut Event) {
    split_period(e);
    e.series_key = format!("{}|{}", e.currency, e.title);
    e.key = format!("{}|{}", e.series_key, iso(&e.time));
}

// ------------------------------------------------------------------------------------------------ json (Qt format)
fn value_json(v: &Value) -> J {
    if v.has() { json!({"t": v.text}) } else { json!({}) }
}
fn value_from(j: &J) -> Value {
    parse_value(j.get("t").and_then(|x| x.as_str()).unwrap_or(""))
}
fn to_json(e: &Event) -> J {
    let mut o = Map::new();
    o.insert("time".into(), json!(iso(&e.time)));
    o.insert("allDay".into(), json!(e.all_day));
    o.insert("ccy".into(), json!(e.currency));
    o.insert("title".into(), json!(e.title));
    o.insert("impact".into(), json!(e.impact as i32));
    o.insert("actual".into(), value_json(&e.actual));
    o.insert("forecast".into(), value_json(&e.forecast));
    o.insert("previous".into(), value_json(&e.previous));
    o.insert("low".into(), value_json(&e.low));
    o.insert("high".into(), value_json(&e.high));
    o.insert("fsrc".into(), json!(e.forecast_source));
    if !e.actual_source.is_empty() {
        o.insert("asrc".into(), json!(e.actual_source));
        o.insert("aat".into(), json!(iso_opt(&e.actual_at)));
    }
    if !e.actual_detail.is_empty() {
        o.insert("adet".into(), json!(e.actual_detail));
    }
    if let Some(p) = &e.actual_pub {
        o.insert("apub".into(), json!(iso(p)));
    }
    if e.quality >= 0 {
        o.insert("aq".into(), json!(e.quality));
    }
    if !e.other.is_empty() {
        o.insert("oth".into(), json!(e.other));
    }
    if !e.also.is_empty() {
        o.insert("also".into(), json!(e.also));
    }
    if e.revised.has() {
        o.insert("rev".into(), value_json(&e.revised));
        o.insert("rsrc".into(), json!(e.revised_source));
    }
    if !e.details.is_empty() {
        o.insert(
            "det".into(),
            J::Array(e.details.iter().map(|d| json!({"n": d.name, "a": d.actual, "f": d.forecast, "p": d.previous, "r": d.revised, "s": d.source, "t": iso_opt(&d.at)})).collect()),
        );
    }
    if !e.banks.is_empty() {
        o.insert(
            "banks".into(),
            J::Array(e.banks.iter().map(|b| json!({"bank": b.bank, "v": value_json(&b.value), "src": b.source, "url": b.url,
                "date": b.published.map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default()})).collect()),
        );
    }
    J::Object(o)
}
fn s(o: &J, k: &str) -> String {
    o.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string()
}
fn from_json(o: &J) -> Option<Event> {
    let mut e = Event { time: parse_iso(&s(o, "time"))?, ..Default::default() };
    e.all_day = o["allDay"].as_bool().unwrap_or(false);
    e.currency = s(o, "ccy");
    e.title = s(o, "title");
    e.impact = Impact::from_i(o["impact"].as_i64().unwrap_or(1));
    e.actual = value_from(&o["actual"]);
    e.forecast = value_from(&o["forecast"]);
    e.previous = value_from(&o["previous"]);
    e.low = value_from(&o["low"]);
    e.high = value_from(&o["high"]);
    e.forecast_source = o.get("fsrc").and_then(|v| v.as_str()).unwrap_or("ForexFactory").to_string();
    e.actual_source = s(o, "asrc");
    e.actual_detail = s(o, "adet");
    e.actual_at = parse_iso(&s(o, "aat"));
    e.actual_pub = parse_iso(&s(o, "apub"));
    e.quality = o["aq"].as_i64().map(|q| q as i32).unwrap_or(-1);
    e.other = s(o, "oth");
    e.also = o["also"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
    e.revised = value_from(&o["rev"]);
    e.revised_source = s(o, "rsrc");
    let like = if e.forecast.num() { e.forecast.clone() } else { e.previous.clone() };
    e.actual = same_decimals(&e.actual, &like);
    e.revised = same_decimals(&e.revised, &e.previous);
    for d in o["det"].as_array().into_iter().flatten() {
        e.details.push(Detail { name: s(d, "n"), actual: s(d, "a"), forecast: s(d, "f"), previous: s(d, "p"), revised: s(d, "r"), source: s(d, "s"), at: parse_iso(&s(d, "t")) });
    }
    for b in o["banks"].as_array().into_iter().flatten() {
        e.banks.push(BankForecast { bank: s(b, "bank"), value: value_from(&b["v"]), source: s(b, "src"), url: s(b, "url"), published: parse_date(&s(b, "date")) });
    }
    finish(&mut e);
    Some(e)
}

fn week_file(w: NaiveDate) -> std::path::PathBuf {
    paths::data("news/calendar").join(format!("week-{}.json", w.format("%Y-%m-%d")))
}
fn read_week_file(w: NaiveDate) -> Vec<Event> {
    let Ok(b) = std::fs::read(week_file(w)) else { return vec![] };
    let a: J = serde_json::from_slice(&b).unwrap_or(J::Null);
    a.as_array().into_iter().flatten().filter_map(from_json).collect()
}

// ------------------------------------------------------------------------------------------------ state
#[derive(Default)]
struct State {
    weeks: HashMap<NaiveDate, Vec<Event>>,
    read: HashSet<NaiveDate>,
    notes: HashMap<NaiveDate, (&'static str, String)>,
    last_refresh: Option<DateTime<Utc>>,
    last_actuals: Option<DateTime<Utc>>,
    last_actuals_try: Option<DateTime<Utc>>,
    next_week_missed_at: Option<DateTime<Utc>>,
    touched: HashSet<NaiveDate>,
    index: Option<HashMap<NaiveDate, HashMap<String, Vec<(DateTime<Utc>, Value)>>>>,
    official_done: HashSet<NaiveDate>,
    confirmed: HashSet<String>,
    scanned: HashSet<NaiveDate>,
}
fn st() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(Default::default)
}
fn poll_notify() -> &'static Notify {
    static N: OnceLock<Notify> = OnceLock::new();
    N.get_or_init(Notify::new)
}
fn official_notify() -> &'static Notify {
    static N: OnceLock<Notify> = OnceLock::new();
    N.get_or_init(Notify::new)
}

pub fn current_week() -> NaiveDate {
    crate::util::current_week()
}

impl State {
    fn read_week(&mut self, w: NaiveDate) {
        if !self.read.insert(w) {
            return;
        }
        let mut list = read_week_file(w);
        // actuals recorded before 2026-11-16 from a Myfxbook item of another period: dropped
        let mut fixed = false;
        for e in list.iter_mut() {
            if e.actual_source != "Myfxbook" {
                continue;
            }
            let want = period_tag(&e.title);
            let got = period_tag(e.actual_detail.split_once(": ").map(|x| x.1).unwrap_or(""));
            if want.is_empty() || got.is_empty() || want == got {
                continue;
            }
            e.actual = Value::default();
            e.actual_source.clear();
            e.actual_detail.clear();
            e.actual_at = None;
            fixed = true;
        }
        if !list.is_empty() {
            self.weeks.insert(w, list);
        }
        if fixed {
            self.save_week(w);
        }
    }
    fn save_week(&self, w: NaiveDate) {
        let a = J::Array(self.weeks.get(&w).map(|l| l.iter().map(to_json).collect()).unwrap_or_default());
        let _ = paths::write_atomic(&week_file(w), &serde_json::to_vec(&a).unwrap_or_default());
    }
    fn has_data(&self, w: NaiveDate) -> bool {
        self.weeks.get(&w).map(|l| !l.is_empty()).unwrap_or(false)
    }
    fn awaited_releases(&self) -> Vec<DateTime<Utc>> {
        let from = Utc::now() - Duration::seconds(2 * actualspace::EVERY_SEC + actualspace::LAG_SEC);
        self.weeks
            .get(&current_week())
            .into_iter()
            .flatten()
            .filter(|e| !(e.all_day || e.impact < Impact::Medium || e.actual.has() || e.is_speech()))
            .filter(|e| e.forecast.has() || e.previous.has())
            .filter(|e| e.time >= from)
            .map(|e| e.time)
            .collect()
    }
    fn merge_week(&mut self, w: NaiveDate, fresh: Vec<Event>) {
        let cur = self.weeks.entry(w).or_default();
        let mut by_key: HashMap<String, usize> = HashMap::new();
        let mut by_series_day: HashMap<String, usize> = HashMap::new();
        for (i, e) in cur.iter().enumerate() {
            by_key.insert(e.key.clone(), i);
            by_series_day.insert(format!("{}|{}", e.series_key, e.time.date_naive()), i);
        }
        let mut out = vec![];
        for mut e in fresh {
            let i = by_key.get(&e.key).or_else(|| by_series_day.get(&format!("{}|{}", e.series_key, e.time.date_naive()))).copied();
            if let Some(i) = i {
                let old = &cur[i];
                e.actual = old.actual.clone();
                e.actual_source = old.actual_source.clone();
                e.actual_at = old.actual_at;
                e.actual_detail = old.actual_detail.clone();
                e.actual_pub = old.actual_pub;
                e.quality = old.quality;
                e.other = old.other.clone();
                e.also = old.also.clone();
                e.details = old.details.clone();
                e.revised = old.revised.clone();
                e.revised_source = old.revised_source.clone();
                if e.revised.num() && e.previous.num() && e.revised.suffix == e.previous.suffix && (e.revised.v - e.previous.v).abs() < 1e-9 {
                    e.revised = Value::default();
                    e.revised_source.clear();
                }
                e.low = old.low.clone();
                e.high = old.high.clone();
                e.banks = old.banks.clone();
            }
            out.push(e);
        }
        out.sort_by(|a, b| a.time.cmp(&b.time));
        *cur = out;
        self.save_week(w);
    }
    fn find_mut(&mut self, w: NaiveDate, key: &str) -> Option<&mut Event> {
        self.weeks.get_mut(&w)?.iter_mut().find(|e| e.key == key)
    }
}

// ------------------------------------------------------------------------------------------------ notifications
fn emit_week_loaded(w: NaiveDate) {
    events::emit("calendar", json!({ "week": w.format("%Y-%m-%d").to_string() }));
    on_week_loaded(w);
    crate::wire::calendar_changed();
}
fn emit_actual(e: &Event) {
    events::emit("calendar.actual", EventView::of(e));
    crate::wire::calendar_changed();
}
/// Saves and announces a week shortly: many small changes at once.
fn touch(w: NaiveDate) {
    let first = {
        let mut s = st().lock();
        let first = s.touched.is_empty();
        s.touched.insert(w);
        first
    };
    if first {
        if let Ok(rt) = tokio::runtime::Handle::try_current() {
            rt.spawn(async {
                tokio::time::sleep(std::time::Duration::from_millis(150)).await;
                let weeks: Vec<NaiveDate> = {
                    let mut s = st().lock();
                    let ws: Vec<NaiveDate> = s.touched.drain().collect();
                    for w in &ws {
                        s.save_week(*w);
                    }
                    ws
                };
                for w in weeks {
                    emit_week_loaded(w);
                }
            });
        }
    }
}

fn on_week_loaded(w: NaiveDate) {
    let cur = current_week();
    if w == cur {
        poll_notify().notify_one();
        official_notify().notify_one();
    }
    let (fill, scan) = {
        let mut s = st().lock();
        let has = s.has_data(w);
        let fill = w >= cur - Duration::days(7) && w <= cur && has && s.official_done.insert(w);
        let scan = has && s.scanned.insert(w);
        (fill, scan)
    };
    if fill {
        fill_official(w);
    }
    if scan {
        // headlines archived earlier this week, once the week is known
        let from = crate::util::ny().from_local_datetime(&w.and_hms_opt(0, 0, 0).unwrap()).earliest().map(|t| t.with_timezone(&Utc));
        if let Some(from) = from {
            let to = (from + Duration::days(7)).min(Utc::now());
            if let Ok(rt) = tokio::runtime::Handle::try_current() {
                rt.spawn(async move {
                    let items = tokio::task::spawn_blocking(move || crate::wire::between(from, to)).await.unwrap_or_default();
                    read_headlines(&items);
                });
            }
        }
    }
}

/// Data headlines of the wire fill calendar actuals.
pub fn read_headlines(items: &[crate::wire::Item]) {
    for i in items {
        if i.kind != crate::wire::Kind::Headline {
            continue;
        }
        if let Some(h) = crate::headline::parse_data_headline(&i.text) {
            apply_headline(&h, i.time, &i.source, &i.text);
        }
    }
}

// ------------------------------------------------------------------------------------------------ loading
/// Loads a week (any day of it is fine): the recorded file, then ForexFactory for this week and next week.
pub async fn load(w: NaiveDate) {
    let w = week_start(w);
    let cur = current_week();
    let (next_recently_missing, fetch) = {
        let mut s = st().lock();
        s.read_week(w);
        let missing = s.next_week_missed_at.map(|t| (Utc::now() - t).num_seconds() < 3600).unwrap_or(false);
        (missing, w == cur || (w == cur + Duration::days(7)))
    };
    tokio::spawn(fetch_myfxbook());
    if w == cur {
        fetch_forexfactory("thisweek").await;
    } else if w == cur + Duration::days(7) && !next_recently_missing {
        fetch_forexfactory("nextweek").await;
    } else {
        let _ = fetch;
        {
            let mut s = st().lock();
            if !s.has_data(w) {
                let note = if w < cur {
                    "No recording for this week. ForexFactory's free calendar file covers only the current week; Deepwater keeps every week it has seen from now on."
                } else {
                    "Not published yet: ForexFactory's free calendar file covers only the current week. This week shows here once it begins (on Sunday, New York time)."
                };
                s.notes.insert(w, (note, String::new()));
            }
        }
        emit_week_loaded(w);
    }
}

/// A week for a page: at once from its file when it has one (the last run's or the background daemon's), its refresh
/// running on (event `calendar` {week} when it lands, the pages then read it again); loaded now when the week has
/// nothing yet.
pub async fn load_shown(w: NaiveDate) {
    let w = week_start(w);
    let has = {
        let mut s = st().lock();
        s.read_week(w);
        s.has_data(w)
    };
    if has {
        dw_core::snapshot::refresh_once(&format!("calendar-{w}"), load(w));
    } else {
        load(w).await;
    }
}

pub async fn refresh() {
    tokio::join!(fetch_forexfactory("thisweek"), fetch_myfxbook());
}

async fn fetch_forexfactory(which: &str) {
    let cur = current_week();
    let target = if which == "nextweek" { cur + Duration::days(7) } else { cur };
    let rep = net::fetch(net::Request::get(format!("https://nfs.faireconomy.media/ff_calendar_{which}.json")).ttl(15 * 60)).await;
    let failed = |error: String, not_published: bool| {
        {
            let mut s = st().lock();
            s.read_week(target);
            if !s.has_data(target) {
                let note = if which == "nextweek" && not_published {
                    ("Not published yet: ForexFactory's free calendar file covers only the current week. This week shows here once it begins (on Sunday, New York time).", String::new())
                } else {
                    ("ForexFactory calendar unavailable (%1).", error)
                };
                s.notes.insert(target, note);
            }
        }
        emit_week_loaded(target);
    };
    if !rep.ok() {
        if which == "nextweek" && rep.status == 404 {
            st().lock().next_week_missed_at = Some(Utc::now());
        }
        failed(rep.describe(), rep.status == 404 || rep.body.is_empty());
        return;
    }
    let body = rep.body.clone();
    let parsed = tokio::task::spawn_blocking(move || {
        let doc: J = serde_json::from_slice(&body).unwrap_or(J::Null);
        let mut fresh = vec![];
        let mut week_of: Option<NaiveDate> = None;
        for o in doc.as_array().into_iter().flatten() {
            let d = s(o, "date");
            let Ok(local) = DateTime::parse_from_rfc3339(&d) else { continue };
            let mut e = Event { title: s(o, "title").trim().to_string(), currency: s(o, "country").to_uppercase(), time: local.with_timezone(&Utc), ..Default::default() };
            let imp = s(o, "impact");
            e.impact = match imp.as_str() {
                "High" => Impact::High,
                "Medium" => Impact::Medium,
                "Holiday" => Impact::Holiday,
                _ => Impact::Low,
            };
            e.all_day = e.impact == Impact::Holiday;
            e.forecast = parse_value(&s(o, "forecast"));
            e.previous = parse_value(&s(o, "previous"));
            finish(&mut e);
            fresh.push(e);
            let ws = week_start(local.date_naive());
            if week_of.map(|w| ws < w).unwrap_or(true) {
                week_of = Some(ws);
            }
        }
        (fresh, week_of)
    })
    .await
    .unwrap_or_default();
    let (fresh, week_of) = parsed;
    let Some(week_of) = week_of.filter(|_| !fresh.is_empty()) else {
        failed("empty answer".into(), true);
        return;
    };
    {
        let mut s = st().lock();
        if !rep.from_cache || s.last_refresh.is_none() {
            s.last_refresh = rep.fetched;
        }
        s.read_week(week_of);
        s.merge_week(week_of, fresh);
        s.notes.remove(&week_of);
    }
    emit_week_loaded(week_of);
    if week_of != target {
        emit_week_loaded(target);
    }
}

// ------------------------------------------------------------------------------------------------ Myfxbook actuals
fn ccy_of_country(c: &str) -> &'static str {
    match c.to_lowercase().as_str() {
        "united states" => "USD",
        "euro area" | "european union" | "germany" | "france" | "italy" | "spain" => "EUR",
        "united kingdom" => "GBP",
        "japan" => "JPY",
        "switzerland" => "CHF",
        "canada" => "CAD",
        "australia" => "AUD",
        "new zealand" => "NZD",
        "china" => "CNY",
        _ => "",
    }
}
const COUNTRIES: &[&str] = &["United States", "Euro Area", "European Union", "Germany", "France", "Italy", "Spain", "United Kingdom", "Japan", "Switzerland", "Canada", "Australia", "New Zealand", "China"];
fn iso_of_country(c: &str) -> &'static str {
    match c.to_lowercase().as_str() {
        "united states" => "US",
        "euro area" | "european union" => "EZ",
        "germany" => "DE",
        "france" => "FR",
        "italy" => "IT",
        "spain" => "ES",
        "united kingdom" => "GB",
        "japan" => "JP",
        "switzerland" => "CH",
        "canada" => "CA",
        "australia" => "AU",
        "new zealand" => "NZ",
        "china" => "CN",
        _ => "",
    }
}

/// "m/m", "y/y", "q/q" from an event title or a Myfxbook item name; empty when none.
fn period_tag(s: &str) -> String {
    static RE: OnceLock<FRegex> = OnceLock::new();
    let re = RE.get_or_init(|| FRegex::new(r"(?i)(?<![A-Za-z])(m/m|y/y|q/q|MoM|YoY|QoQ)(?![A-Za-z])").unwrap());
    let p = re.captures(s).ok().flatten().and_then(|c| c.get(1).map(|m| m.as_str().to_lowercase())).unwrap_or_default();
    match p.as_str() {
        "mom" => "m/m".into(),
        "yoy" => "y/y".into(),
        "qoq" => "q/q".into(),
        _ => p,
    }
}

/// Words of an event name after aliasing the two vocabularies (Myfxbook ↔ ForexFactory).
fn name_tokens(s: &str) -> BTreeSet<String> {
    let mut s = s.to_lowercase();
    const ALIAS: &[(&str, &str)] = &[
        ("inflation rate", "cpi"), ("consumer price index", "cpi"), ("yoy", "y/y"), ("mom", "m/m"), ("qoq", "q/q"),
        ("non farm payrolls", "non-farm employment change"), ("nonfarm payrolls", "non-farm employment change"),
        ("gdp growth rate", "gdp"), ("interest rate decision", "rate"), ("cash rate", "rate"),
        ("producer price index", "ppi"), ("ppi input", "ppi input"), ("unemployment change", "unemployment"),
        ("initial jobless claims", "unemployment claims"), ("harmonised", "hicp"), ("speech", "speaks"),
        ("core inflation rate", "core cpi"), ("balance of trade", "trade balance"), ("psnb", "public sector net borrowing"),
        ("caseshiller", "cs composite hpi"),
    ];
    for (a, b) in ALIAS {
        s = s.replace(a, b);
    }
    static SPLIT: OnceLock<Regex> = OnceLock::new();
    let split = SPLIT.get_or_init(|| Regex::new(r"[^a-z0-9/]+").unwrap());
    let word = |t: &str| -> Option<&'static str> {
        Some(match t {
            "service" => "services",
            "mfg" => "manufacturing",
            "comp" => "composite",
            "wkly" => "weekly",
            "prices" => "price",
            "sppi" => "services ppi",
            "ippi" => "ppi",
            "hpi" => "house price index",
            "preliminary" => "prelim",
            "nationwide" => "national",
            _ => return None,
        })
    };
    const STOP: &[&str] = &["german", "french", "italian", "spanish", "the", "of", "and", "s", "&"];
    let mut out = BTreeSet::new();
    for t in split.split(&s).filter(|t| !t.is_empty()) {
        if STOP.contains(&t) {
            continue;
        }
        match word(t) {
            None => {
                out.insert(t.to_string());
            }
            Some(w) => {
                for x in w.split(' ') {
                    out.insert(x.to_string());
                }
            }
        }
    }
    out
}
fn inter(a: &BTreeSet<String>, b: &BTreeSet<String>) -> usize {
    a.intersection(b).count()
}
fn union(a: &BTreeSet<String>, b: &BTreeSet<String>) -> usize {
    a.union(b).count()
}
/// Share of the indicator words (period tags left out) common to two names.
fn name_overlap(a: &BTreeSet<String>, b: &BTreeSet<String>) -> f64 {
    let p = ["y/y", "m/m", "q/q"];
    let x: BTreeSet<String> = a.iter().filter(|t| !p.contains(&t.as_str())).cloned().collect();
    let y: BTreeSet<String> = b.iter().filter(|t| !p.contains(&t.as_str())).cloned().collect();
    inter(&x, &y) as f64 / union(&x, &y).max(1) as f64
}

/// "German Flash Services PMI" → DE; a euro-area title → EZ; other currencies have one country.
fn event_country(e: &Event) -> String {
    if e.currency != "EUR" {
        return e.currency.chars().take(2).collect();
    }
    for (word, iso) in [("german", "DE"), ("french", "FR"), ("italian", "IT"), ("spanish", "ES"), ("belgian", "BE")] {
        if e.title.to_lowercase().starts_with(word) {
            return iso.into();
        }
    }
    "EZ".into()
}

fn unescape(s: &str) -> String {
    static NUM: OnceLock<Regex> = OnceLock::new();
    let num = NUM.get_or_init(|| Regex::new(r"&#(\d+);").unwrap());
    let out = num.replace_all(s, |c: &regex::Captures| c[1].parse::<u32>().ok().and_then(char::from_u32).map(|c| c.to_string()).unwrap_or_default());
    out.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"")
}

struct Match {
    week: NaiveDate,
    key: String,
    score: f64,
}

impl State {
    fn match_actual(&mut self, ccy: &str, country: &str, t: DateTime<Utc>, name: &str, previous: &Value, consensus: &Value) -> Option<Match> {
        if ccy.is_empty() {
            return None;
        }
        let w = week_start(crate::util::ny_date(&t));
        self.read_week(w);
        let list = self.weeks.get(&w)?;
        let want = name_tokens(name);
        let item_period = period_tag(name);
        let mut best: Option<usize> = None;
        let mut best_score = 0.0;
        for (i, e) in list.iter().enumerate() {
            if e.currency != ccy || (e.time - t).num_seconds().abs() > 5 * 60 {
                continue;
            }
            if !country.is_empty() && event_country(e) != country {
                continue;
            }
            let ep = period_tag(&e.title);
            if !item_period.is_empty() && !ep.is_empty() && item_period != ep {
                continue;
            }
            let have = name_tokens(&e.title);
            if name_overlap(&want, &have) <= 0.0 {
                continue;
            }
            let mut score = inter(&want, &have) as f64 / union(&want, &have).max(1) as f64;
            if previous.num() && e.previous.num() && (previous.scaled() - e.previous.scaled()).abs() < 1e-9 {
                score += 0.5;
            }
            if consensus.num() && e.forecast.num() && (consensus.scaled() - e.forecast.scaled()).abs() < 1e-9 {
                score += 0.25;
            }
            if score > best_score {
                best_score = score;
                best = Some(i);
            }
        }
        let b = best.filter(|_| best_score >= 0.34)?;
        Some(Match { week: w, key: list[b].key.clone(), score: best_score })
    }
}

fn has_stage(e: &Event) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\b(prelim|final|revised|advance|second estimate)\b").unwrap()).is_match(&e.title)
}
fn source_label(e: &Event) -> String {
    if let Some(x) = e.actual_source.strip_suffix(" headline") {
        return x.into();
    }
    if let Some(x) = e.actual_source.strip_suffix(" official series") {
        return x.into();
    }
    e.actual_source.clone()
}
/// A previous figure close enough to the calendar's to be its revision, not another series'.
fn plausible_revision(v: &Value, previous: &Value) -> bool {
    if !v.num() || !previous.num() || (v.suffix == "%") != (previous.suffix == "%") {
        return false;
    }
    let d = (v.scaled() - previous.scaled()).abs();
    if previous.suffix == "%" {
        return d <= 0.5 + 1e-9;
    }
    d <= 0.10 * previous.scaled().abs() + 1e-9
}
fn set_revised(e: &mut Event, v: &Value, source: &str) -> bool {
    let v = same_decimals(&convert_like(v, &e.previous), &e.previous);
    if !v.num() || same_figure(&v, &e.previous) || (e.revised.has() && e.revised.text == v.text) {
        return false;
    }
    e.revised = v;
    e.revised_source = source.into();
    true
}
fn add_also(e: &mut Event, source: &str) -> bool {
    if source.is_empty() || source == source_label(e) || e.also.iter().any(|a| a == source) {
        return false;
    }
    e.also.push(source.into());
    true
}

/// A feed's figure brought to the calendar's unit, sign and precision. False: not the same scale.
pub fn adapt_to_event(actual: &mut Value, previous: &mut Value, e: &Event) -> bool {
    let like = if e.previous.num() { e.previous.clone() } else { e.forecast.clone() };
    if !actual.num() || !like.num() {
        return true;
    }
    if previous.num() && e.previous.num() && previous.suffix != e.previous.suffix && previous.suffix == actual.suffix && previous.suffix != "%"
        && e.previous.suffix != "%" && (previous.v - e.previous.v).abs() <= 0.5 * 10f64.powi(-e.previous.decimals)
    {
        let relabel = |v: &mut Value| {
            let mut u = v.clone();
            u.suffix = e.previous.suffix.clone();
            *v = parse_value(&format_like(v.v, &u, false));
        };
        relabel(actual);
        relabel(previous);
    }
    if previous.num() && e.previous.num() && previous.v != 0.0 && previous.suffix == e.previous.suffix
        && same_figure(&Value::with(-previous.v, &previous.suffix, previous.decimals), &e.previous) && !same_figure(previous, &e.previous)
    {
        *actual = parse_value(&format_like(-actual.v, actual, false));
        *previous = parse_value(&format_like(-previous.v, previous, false));
    }
    if actual.suffix != like.suffix && actual.suffix != "%" && like.suffix != "%" && actual.v != 0.0 && like.v != 0.0 {
        let ratio = (actual.scaled() / like.scaled()).abs();
        if !(0.01..=100.0).contains(&ratio) {
            return false;
        }
    }
    *actual = same_decimals(actual, if e.forecast.num() { &e.forecast } else { &e.previous });
    if actual.decimals > like.decimals && actual.suffix == like.suffix {
        let f = 10f64.powi(like.decimals);
        if (actual.v * f - (actual.v * f).round()).abs() < 1e-9 {
            let mut u = actual.clone();
            u.decimals = like.decimals;
            *actual = parse_value(&format_like(actual.v, &u, false));
        }
    }
    true
}

enum Effect {
    None,
    Touch(NaiveDate),
    Arrived(NaiveDate, Event),
}
fn run(eff: Effect) -> bool {
    match eff {
        Effect::None => false,
        Effect::Touch(w) => {
            touch(w);
            false
        }
        Effect::Arrived(w, e) => {
            emit_actual(&e);
            emit_week_loaded(w);
            true
        }
    }
}

const MFB_DETAIL: &str = "Myfxbook economic calendar RSS: ";

impl State {
    fn apply_actual(&mut self, name: &str, m: &Match, mut actual: Value, mut previous: Value, consensus: &Value) -> Effect {
        let week = m.week;
        let Some(e) = self.find_mut(week, &m.key) else { return Effect::None };
        if !adapt_to_event(&mut actual, &mut previous, e) {
            return Effect::None;
        }
        let quality = same_figure(&previous, &e.previous) as i32 + same_figure(consensus, &e.forecast) as i32;
        let mut changed = false;
        if (quality > 0 || e.actual_source == "Myfxbook") && !has_stage(e) && plausible_revision(&previous, &e.previous) && !e.revised.has() {
            changed |= set_revised(e, &previous, "Myfxbook");
        }
        let keep = |e: &mut Event, other: String, mut changed: bool| -> Effect {
            if e.other != other {
                e.other = other;
                changed = true;
            }
            if changed { Effect::Touch(week) } else { Effect::None }
        };
        if e.actual.text == actual.text {
            if e.actual_source == "Myfxbook" && e.quality != quality {
                e.quality = quality;
                changed = true;
            }
            if e.actual_source != "Myfxbook" {
                changed |= add_also(e, "Myfxbook");
            }
            let o = e.other.clone();
            return keep(e, o, changed);
        }
        if e.actual.has() && e.actual_source != "Myfxbook" {
            if same_figure(&actual, &e.actual) {
                changed |= add_also(e, "Myfxbook");
                let o = if e.other.starts_with("Myfxbook ") { String::new() } else { e.other.clone() };
                return keep(e, o, changed);
            }
            if e.quality == 9 || (quality == 0 && e.quality > 0) {
                return keep(e, format!("Myfxbook {}", actual.text), changed);
            }
            e.other = format!("{} {}", source_label(e), e.actual.text);
        }
        if e.actual_source == "Myfxbook" && e.actual_detail.starts_with(MFB_DETAIL) {
            let have = name_tokens(&e.title);
            if name_overlap(&name_tokens(&e.actual_detail[MFB_DETAIL.len()..]), &have) > name_overlap(&name_tokens(name), &have) {
                let o = e.other.clone();
                return keep(e, o, changed);
            }
        }
        e.actual = actual;
        e.actual_source = "Myfxbook".into();
        e.actual_at = Some(Utc::now());
        e.also.clear();
        e.actual_pub = None;
        e.quality = quality;
        e.actual_detail = format!("{MFB_DETAIL}{name}");
        let ev = e.clone();
        self.save_week(week);
        Effect::Arrived(week, ev)
    }
}

/// One poll of the actuals feed (a copy younger than its TTL is served without a request).
pub async fn fetch_myfxbook() {
    let asked = Utc::now();
    let ttl = {
        let s = st().lock();
        actualspace::ttl_sec(s.last_actuals, asked, &s.awaited_releases())
    };
    let rep = net::fetch(net::Request::get("https://www.myfxbook.com/rss/forex-economic-calendar-events").ttl(ttl.max(1) as u64)).await;
    {
        let mut s = st().lock();
        if !rep.from_cache || rep.stale {
            s.last_actuals_try = Some(asked);
        }
        if rep.fetched.is_some() && !rep.body.is_empty() {
            s.last_actuals = rep.fetched;
        }
    }
    poll_notify().notify_one();
    if rep.body.is_empty() {
        events::emit("calendar.polled", json!({}));
        return;
    }
    let xml = rep.text();
    struct Item {
        name: String,
        country: String,
        when: DateTime<Utc>,
        actual: Value,
        previous: Value,
        consensus: Value,
    }
    let items: Vec<Item> = tokio::task::spawn_blocking(move || {
        static ITEM: OnceLock<Regex> = OnceLock::new();
        static TITLE: OnceLock<Regex> = OnceLock::new();
        static DATE: OnceLock<Regex> = OnceLock::new();
        static DESC: OnceLock<Regex> = OnceLock::new();
        static TD: OnceLock<Regex> = OnceLock::new();
        static TAGS: OnceLock<Regex> = OnceLock::new();
        static SIGN: OnceLock<Regex> = OnceLock::new();
        let item = ITEM.get_or_init(|| Regex::new(r"(?s)<item>(.*?)</item>").unwrap());
        let title = TITLE.get_or_init(|| Regex::new(r"(?s)<title>(.*?)</title>").unwrap());
        let date = DATE.get_or_init(|| Regex::new(r"<pubDate>(.*?)</pubDate>").unwrap());
        let desc = DESC.get_or_init(|| Regex::new(r"(?s)<description>(.*?)</description>").unwrap());
        let td = TD.get_or_init(|| Regex::new(r"(?s)<td>(.*?)</td>").unwrap());
        let tags = TAGS.get_or_init(|| Regex::new(r"<[^>]*>").unwrap());
        let sign = SIGN.get_or_init(|| Regex::new("[\u{00A3}\u{20AC}\u{00A5}$]").unwrap());
        let figure = |s: &str| parse_value(&sign.replace_all(s, ""));
        let mut out = vec![];
        for c in item.captures_iter(&xml) {
            let body = &c[1];
            let t = unescape(title.captures(body).map(|m| m[1].to_string()).unwrap_or_default().as_str()).trim().to_string();
            let ds = date.captures(body).map(|m| m[1].trim().to_string()).unwrap_or_default();
            let Ok(when) = NaiveDateTime::parse_from_str(&ds, "%a, %d %b %Y %H:%M GMT") else { continue };
            let d = unescape(desc.captures(body).map(|m| m[1].to_string()).unwrap_or_default().as_str());
            let cells: Vec<String> = td.captures_iter(&d).map(|x| tags.replace_all(&x[1], "").trim().to_string()).collect();
            if cells.len() < 5 {
                continue;
            }
            let Some(country) = COUNTRIES.iter().find(|c| t.starts_with(&format!("{c} "))) else { continue };
            let actual = figure(&cells[4]);
            if !actual.has() {
                continue;
            }
            out.push(Item { name: t[country.len() + 1..].to_string(), country: country.to_string(), when: Utc.from_utc_datetime(&when), actual, previous: figure(&cells[2]), consensus: figure(&cells[3]) });
        }
        out
    })
    .await
    .unwrap_or_default();
    let mut effects = vec![];
    {
        let mut s = st().lock();
        // one item per event and per poll, the best match
        let mut best: HashMap<String, (usize, Match)> = HashMap::new();
        for (i, it) in items.iter().enumerate() {
            let Some(m) = s.match_actual(ccy_of_country(&it.country), iso_of_country(&it.country), it.when, &it.name, &it.previous, &it.consensus) else { continue };
            if best.get(&m.key).map(|b| b.1.score >= m.score).unwrap_or(false) {
                continue;
            }
            best.insert(m.key.clone(), (i, m));
        }
        for (_, (i, m)) in best {
            let it = &items[i];
            effects.push(s.apply_actual(&it.name, &m, it.actual.clone(), it.previous.clone(), &it.consensus));
        }
    }
    for e in effects {
        run(e);
    }
    events::emit("calendar.polled", json!({}));
}

// ------------------------------------------------------------------------------------------------ actuals: headlines
const STAGE_WORDS: &[&str] = &["flash", "prelim", "preliminary", "final", "revised", "advance", "second", "2nd", "3rd", "estimate"];
const GENERIC_WORDS: &[&str] = &["index", "price", "sales", "change", "rate", "nsa", "sa", "yr", "total", "new", "net", "y/y", "m/m", "q/q", "3m/3m", "weekly", "ex", "fed", "us", "overall", "business", "consumer", "flash", "prelim", "preliminary", "final", "revised", "advance", "second", "2nd", "3rd", "estimate", "core"];

/// Actual from a data headline (wire). True when it matched one event and was recorded (see the Qt app's
/// Calendar::applyHeadline for the rules: same currency and country, release time window, indicator words, unit, and a
/// stated forecast or prior equal to the calendar's; ambiguous matches dropped; unmatched figures kept as details).
pub fn apply_headline(h: &DataHeadline, t: DateTime<Utc>, source: &str, text: &str) -> bool {
    let eff = {
        let mut s = st().lock();
        s.apply_headline(h, t, source, text)
    };
    run(eff)
}

impl State {
    fn apply_headline(&mut self, h: &DataHeadline, t: DateTime<Utc>, source: &str, text: &str) -> Effect {
        if h.currency.is_empty() || !h.actual.num() {
            return Effect::None;
        }
        let w = week_start(crate::util::ny_date(&t));
        self.read_week(w);
        let Some(list) = self.weeks.get(&w) else { return Effect::None };
        const PERIODS: &[&str] = &["y/y", "m/m", "q/q", "3m/3m"];
        const QUALIFIERS: &[&str] = &["core", "trimmed", "median", "common", "services", "manufacturing", "composite", "construction", "import", "export", "flash", "final"];
        const BENIGN: &[&str] = &["index", "global", "hcob", "p", "sa", "fed"];
        let mut want = name_tokens(&h.indicator);
        for p in PERIODS {
            want.remove(*p);
        }
        let minus = |a: &BTreeSet<String>, b: &[&str]| -> BTreeSet<String> { a.iter().filter(|x| !b.contains(&x.as_str())).cloned().collect() };
        let (mut best, mut best_agree, mut best_score, mut tie) = (None::<usize>, 0, 0.0f64, false);
        let (mut loose, mut several_loose) = (None::<usize>, false);
        let (mut related, mut related_score) = (None::<usize>, 0.0f64);
        for (i, e) in list.iter().enumerate() {
            if e.currency != h.currency || (!h.country.is_empty() && event_country(e) != h.country) {
                continue;
            }
            let dt = (t - e.time).num_seconds();
            if !(-5 * 60..=20 * 60).contains(&dt) {
                continue;
            }
            let mut have = name_tokens(&e.title);
            for p in PERIODS {
                have.remove(*p);
            }
            let score = inter(&want, &have) as f64 / union(&want, &have).max(1) as f64;
            if inter(&minus(&want, GENERIC_WORDS), &minus(&have, GENERIC_WORDS)) > 0 && !e.is_speech() {
                let sc = score + e.impact as i32 as f64 * 0.001;
                if sc > related_score {
                    related_score = sc;
                    related = Some(i);
                }
            }
            if !h.period.is_empty() && PERIODS.contains(&h.period.as_str()) && !e.period_raw.is_empty() && h.period != e.period_raw {
                continue;
            }
            let qual_ok = QUALIFIERS.iter().all(|q| want.contains(*q) == have.contains(*q) || *q == "flash" || *q == "final");
            if !qual_ok || score < 0.2 {
                continue;
            }
            let like = if e.forecast.num() { &e.forecast } else { &e.previous };
            if !like.num() {
                continue;
            }
            let pct = like.suffix == "%";
            if pct != (h.actual.suffix == "%") {
                continue;
            }
            if !pct && like.suffix.is_empty() != h.actual.suffix.is_empty() {
                continue;
            }
            let same = |a: &Value, b: &Value| -> bool {
                if !a.num() || !b.num() {
                    return false;
                }
                let av = if pct { a.v } else { a.scaled() / mult(&b.suffix) };
                let f = 10f64.powi(b.decimals.min(a.decimals.max(0) + if pct { 0 } else { 3 }));
                ((av * f).round() / f - b.v).abs() <= 0.5 / f + 1e-9
            };
            let agree = same(&h.forecast, &e.forecast) as i32 + same(&h.previous, &e.previous) as i32;
            let alone = !list.iter().enumerate().any(|(j, o)| j != i && o.currency == e.currency && event_country(o) == event_country(e) && (o.time - e.time).num_seconds().abs() < 60);
            let named = score >= 0.5 || agree == 2 || (alone && same(&h.previous, &e.previous) && h.previous.v != 0.0);
            if agree > 0 && named {
                let sc = score + 0.1 * (agree - 1) as f64;
                if (sc - best_score).abs() < 1e-9 && best.is_some() {
                    tie = true;
                }
                if sc > best_score + 1e-9 {
                    best_score = sc;
                    best = Some(i);
                    best_agree = agree;
                    tie = false;
                }
                continue;
            }
            let a = minus(&minus(&have, STAGE_WORDS), BENIGN);
            let b = minus(&minus(&want, STAGE_WORDS), BENIGN);
            let scale = e.previous.v.abs().max(1e-9);
            let near = h.previous.num() && e.previous.num() && h.previous.suffix == e.previous.suffix
                && (h.previous.v - e.previous.v).abs() <= if pct { 1.0 } else { 0.10 * scale };
            let same_period = e.period_raw.is_empty() || h.period == e.period_raw;
            if h.structured && agree == 0 && !a.is_empty() && a == b && near && same_period {
                if loose.is_some() {
                    several_loose = true;
                }
                loose = Some(i);
            }
        }
        let ambiguous = if best.is_some() { tie } else { several_loose };
        let idx = best.or(loose);
        if ambiguous {
            return Effect::None;
        }
        let Some(idx) = idx else {
            static AUCTION: OnceLock<Regex> = OnceLock::new();
            let auction = AUCTION.get_or_init(|| Regex::new(r"(?i)\b(yield|bid-to-cover|awarded|auction)\b").unwrap());
            let Some(rel) = related.filter(|_| h.structured && !auction.is_match(&h.name)) else { return Effect::None };
            let e = &mut self.weeks.get_mut(&w).unwrap()[rel];
            let d = Detail { name: h.name.clone(), actual: h.actual.text.clone(), forecast: h.forecast.text.clone(), previous: h.previous.text.clone(),
                revised: h.revised.text.clone(), source: source.into(), at: Some(t) };
            if let Some(o) = e.details.iter_mut().find(|o| o.name == d.name) {
                let secs = o.at.map(|a| (t - a).num_seconds()).unwrap_or(1);
                if secs < 0 || (secs == 0 && o.actual == d.actual) {
                    return Effect::None;
                }
                *o = d;
                return Effect::Touch(w);
            }
            if e.details.len() >= 12 {
                return Effect::None;
            }
            e.details.push(d);
            return Effect::Touch(w);
        };
        let e = &mut self.weeks.get_mut(&w).unwrap()[idx];
        let like = if e.forecast.num() { e.forecast.clone() } else { e.previous.clone() };
        let a = same_decimals(&convert_like(&h.actual, &like), &like);
        let (mut changed, mut arrived) = (false, false);
        let label = format!("{source} headline");
        let quality = if best.is_some() { best_agree } else { 0 };
        let take = |e: &mut Event, changed: &mut bool, arrived: &mut bool| {
            e.actual = a.clone();
            e.actual_source = label.clone();
            e.actual_detail = text.into();
            e.actual_pub = Some(t);
            e.also.clear();
            e.quality = quality;
            e.actual_at = Some(Utc::now());
            *changed = true;
            *arrived = true;
        };
        if !e.actual.has() {
            take(e, &mut changed, &mut arrived);
        } else if !e.actual.num()
            || (like.num() && e.actual.num() && e.actual.v != 0.0 && like.v != 0.0 && (e.actual.scaled() / like.scaled()).abs() > 100.0 && (a.scaled() / like.scaled()).abs() <= 100.0)
        {
            take(e, &mut changed, &mut arrived);
        } else if e.actual_source == label {
            if e.actual_pub.map(|p| t > p).unwrap_or(false) && a.text != e.actual.text && best.is_some() {
                take(e, &mut changed, &mut arrived);
            }
        } else if same_figure(&a, &e.actual) {
            if !e.other.is_empty() && e.other.starts_with(&format!("{source} ")) {
                e.other.clear();
                changed = true;
            }
            changed |= add_also(e, source);
        } else if best.is_some() {
            let other = format!("{source} {}", a.text);
            if e.quality == 0 && best_agree > 0 && e.actual_source == "Myfxbook" {
                e.other = format!("Myfxbook {}", e.actual.text);
                take(e, &mut changed, &mut arrived);
            } else if e.other != other {
                e.other = other;
                changed = true;
            }
        }
        if h.revised.num() {
            changed |= set_revised(e, &h.revised, source);
        } else if h.structured && h.previous.num() && !has_stage(e) && e.actual.has() && same_figure(&a, &e.actual) && plausible_revision(&h.previous, &e.previous) {
            changed |= set_revised(e, &h.previous, source);
        }
        if !changed {
            return Effect::None;
        }
        if !arrived {
            return Effect::Touch(w);
        }
        let ev = e.clone();
        self.save_week(w);
        Effect::Arrived(w, ev)
    }
}

// ------------------------------------------------------------------------------------------------ actuals: official
/// Actuals from official series for the past events of a week that still have none (async), the office's series as a
/// second source of a figure a wire gave, and the full-/part-time split of employment changes.
pub fn fill_official(w: NaiveDate) {
    let list = {
        let mut s = st().lock();
        s.read_week(w);
        s.weeks.get(&w).cloned().unwrap_or_default()
    };
    let now = Utc::now();
    for ev in list {
        if ev.time > now || ev.time < now - Duration::days(21) {
            continue;
        }
        let key = ev.key.clone();
        if !ev.actual.has() && history::can_official(&ev) {
            let (ev2, key2) = (ev.clone(), key.clone());
            tokio::spawn(async move {
                let o = history::official_actual(&ev2).await;
                if !o.value.has() {
                    return;
                }
                let eff = {
                    let mut s = st().lock();
                    let Some(e) = s.find_mut(w, &key2) else { return };
                    if e.actual.has() {
                        return;
                    }
                    e.actual = o.value.clone();
                    let (first, rest) = o.note.split_once('\n').unwrap_or((o.note.as_str(), ""));
                    e.actual_source = first.into();
                    e.actual_detail = rest.into();
                    e.actual_at = Some(Utc::now());
                    e.quality = 9;
                    e.also.clear();
                    if o.revised.has() {
                        let lbl = source_label(e);
                        set_revised(e, &o.revised, &lbl);
                    }
                    let ev = e.clone();
                    s.save_week(w);
                    Effect::Arrived(w, ev)
                };
                run(eff);
            });
        }
        let confirm = ev.actual.num() && ev.quality != 9 && ev.impact >= Impact::Medium && ev.time > now - Duration::days(8) && history::can_official(&ev) && !st().lock().confirmed.contains(&key);
        if confirm {
            let mut bare = ev.clone();
            bare.actual = Value::default();
            let key2 = key.clone();
            tokio::spawn(async move {
                let o = history::official_actual(&bare).await;
                if !o.value.has() {
                    return;
                }
                let eff = {
                    let mut s = st().lock();
                    s.confirmed.insert(key2.clone());
                    let Some(e) = s.find_mut(w, &key2) else { return };
                    if !e.actual.num() || e.quality == 9 {
                        return;
                    }
                    let office = o.note.split('\n').next().unwrap_or("").replace(" official series", "");
                    let mut changed = false;
                    if same_figure(&o.value, &e.actual) {
                        changed = add_also(e, &office);
                        if e.other.starts_with(&format!("{office} ")) {
                            e.other.clear();
                            changed = true;
                        }
                    } else {
                        let other = format!("{office} {}", o.value.text);
                        if e.other != other {
                            e.other = other;
                            changed = true;
                        }
                    }
                    if changed { Effect::Touch(w) } else { Effect::None }
                };
                run(eff);
            });
        }
        if history::has_official_details(&ev) {
            let src = history::official_details_source(&ev);
            if !ev.details.iter().any(|d| d.source == src) {
                let (ev2, key2) = (ev.clone(), key.clone());
                tokio::spawn(async move {
                    let list = history::official_details(&ev2).await;
                    if list.is_empty() {
                        return;
                    }
                    {
                        let mut s = st().lock();
                        let Some(e) = s.find_mut(w, &key2) else { return };
                        for d in list {
                            if !e.details.iter().any(|o| o.name == d.name) {
                                e.details.push(d);
                            }
                        }
                    }
                    touch(w);
                });
            }
        }
    }
}

/// Medium and high impact results published more than `late_sec` ago (and in the last day) that still have no figure.
pub fn missing_results(late_sec: i64, now: Option<DateTime<Utc>>) -> Vec<Event> {
    let now = now.unwrap_or_else(Utc::now);
    let s = st().lock();
    let mut out = vec![];
    for week in s.weeks.values() {
        for e in week {
            if e.actual.has() || e.all_day || e.impact == Impact::Holiday || e.impact < Impact::Medium || e.is_speech() {
                continue;
            }
            if !e.forecast.num() && !e.previous.num() {
                continue;
            }
            let age = (now - e.time).num_seconds();
            if age >= late_sec && age <= 24 * 3600 {
                out.push(e.clone());
            }
        }
    }
    out.sort_by(|a, b| a.time.cmp(&b.time));
    out
}

/// The statistics offices answer within minutes of a release: asked 2, 5, 10, 20 and 40 minutes after each one that no
/// headline and no feed has filled by then.
fn next_official() -> Option<DateTime<Utc>> {
    let now = Utc::now();
    let s = st().lock();
    let mut next: Option<DateTime<Utc>> = None;
    for e in s.weeks.get(&current_week()).into_iter().flatten() {
        if e.actual.has() || e.all_day || !history::can_official(e) {
            continue;
        }
        for sec in [120, 300, 600, 1200, 2400] {
            let at = e.time + Duration::seconds(sec);
            if at > now + Duration::seconds(1) {
                if next.map(|n| at < n).unwrap_or(true) {
                    next = Some(at);
                }
                break;
            }
        }
    }
    next
}

// ------------------------------------------------------------------------------------------------ background
/// Runs for the whole app session (the Qt app starts it at launch): records the week, polls actuals (Myfxbook every 5
/// min at most, just after a release), ForexFactory every 30 min, the official series after each release and hourly.
pub fn start_background() {
    tokio::spawn(async {
        let idx = tokio::task::spawn_blocking(build_release_index).await.unwrap_or_default();
        st().lock().index = Some(idx);
    });
    tokio::spawn(async {
        let cur = current_week();
        load(cur).await;
        load(cur - Duration::days(7)).await;
    });
    // Myfxbook
    tokio::spawn(async {
        loop {
            let wait = {
                let s = st().lock();
                let now = Utc::now();
                let mut last = s.last_actuals;
                if s.last_actuals_try.is_some() && (last.is_none() || s.last_actuals_try > last) {
                    last = s.last_actuals_try;
                }
                let last = last.or(Some(now));
                let at = actualspace::next_poll(last, now, &s.awaited_releases());
                (at - now).num_milliseconds().clamp(1000, 2 * actualspace::EVERY_SEC * 1000)
            };
            tokio::select! {
                _ = tokio::time::sleep(std::time::Duration::from_millis(wait as u64)) => { fetch_myfxbook().await; }
                _ = poll_notify().notified() => {}
            }
        }
    });
    // ForexFactory itself every 30 minutes (forecast revisions, time changes)
    tokio::spawn(async {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(30 * 60));
        tick.tick().await;
        loop {
            tick.tick().await;
            fetch_forexfactory("thisweek").await;
        }
    });
    // official series: planned after releases, and hourly
    tokio::spawn(async {
        let mut hourly = tokio::time::Instant::now() + std::time::Duration::from_secs(3600);
        loop {
            let planned = next_official().map(|t| (t - Utc::now()).num_milliseconds().clamp(0, 24 * 3600 * 1000) as u64);
            let until_hour = hourly.saturating_duration_since(tokio::time::Instant::now()).as_millis() as u64;
            let wait = planned.unwrap_or(u64::MAX).min(until_hour);
            tokio::select! {
                _ = tokio::time::sleep(std::time::Duration::from_millis(wait)) => {
                    if tokio::time::Instant::now() >= hourly { hourly = tokio::time::Instant::now() + std::time::Duration::from_secs(3600); }
                    fill_official(current_week());
                }
                _ = official_notify().notified() => {}
            }
        }
    });
}

// ------------------------------------------------------------------------------------------------ reads
pub fn events_of(w: NaiveDate) -> Vec<Event> {
    let mut s = st().lock();
    s.read_week(w);
    s.weeks.get(&w).cloned().unwrap_or_default()
}
/// Every known event with from <= time < to (weeks read from their files; nothing downloaded).
pub fn events_between(from: DateTime<Utc>, to: DateTime<Utc>) -> Vec<Event> {
    let mut out = vec![];
    let mut w = week_start(crate::util::ny_date(&from));
    let last = week_start(crate::util::ny_date(&to));
    while w <= last {
        out.extend(events_of(w).into_iter().filter(|e| e.time >= from && e.time < to));
        w += Duration::days(7);
    }
    out
}
pub fn has_data(w: NaiveDate) -> bool {
    st().lock().has_data(w)
}
pub fn week_note(w: NaiveDate) -> String {
    let s = st().lock();
    match s.notes.get(&w) {
        Some((t, a)) if a.is_empty() => tr("news", t),
        Some((t, a)) => trf("news", t, &[a]),
        None => String::new(),
    }
}
/// The Monday of a "week-YYYY-MM-DD.json" file name (None for any other name: a stray "week-1.json" or a non-ASCII
/// name must not panic the slicing).
fn week_of_file(n: &str) -> Option<NaiveDate> {
    if n.starts_with("week-") && n.ends_with(".json") { n.get(5..15).and_then(parse_date) } else { None }
}
pub fn recorded_weeks() -> Vec<NaiveDate> {
    let mut out: Vec<NaiveDate> = std::fs::read_dir(paths::data("news/calendar"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| week_of_file(&e.file_name().to_string_lossy()))
        .collect();
    out.sort();
    out
}
pub fn last_refresh() -> Option<DateTime<Utc>> {
    st().lock().last_refresh
}
pub fn last_actuals() -> Option<DateTime<Utc>> {
    st().lock().last_actuals
}

fn build_release_index() -> HashMap<NaiveDate, HashMap<String, Vec<(DateTime<Utc>, Value)>>> {
    let mut idx = HashMap::new();
    for wk in recorded_weeks() {
        let r: &mut HashMap<String, Vec<(DateTime<Utc>, Value)>> = idx.entry(wk).or_default();
        for e in read_week_file(wk) {
            if e.actual.num() {
                r.entry(e.series_key.clone()).or_default().push((e.time, e.actual.clone()));
            }
        }
    }
    idx
}

/// Every recorded release of one indicator (seriesKey), oldest first.
pub fn recorded_releases(series_key: &str) -> Vec<(DateTime<Utc>, Value)> {
    let mut out = vec![];
    for w in recorded_weeks() {
        let (loaded, indexed) = {
            let s = st().lock();
            (s.weeks.get(&w).cloned(), s.index.as_ref().map(|i| i.get(&w).and_then(|m| m.get(series_key).cloned())))
        };
        match (loaded, indexed) {
            (Some(list), _) if !list.is_empty() => {
                out.extend(list.into_iter().filter(|e| e.series_key == series_key && e.actual.num()).map(|e| (e.time, e.actual)))
            }
            (_, Some(ix)) => out.extend(ix.unwrap_or_default()),
            _ => out.extend(read_week_file(w).into_iter().filter(|e| e.series_key == series_key && e.actual.num()).map(|e| (e.time, e.actual))),
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

pub fn find_event(key: &str) -> Option<Event> {
    let t = key.rsplit('|').next().and_then(parse_iso)?;
    let w = week_start(crate::util::ny_date(&t));
    events_of(w).into_iter().find(|e| e.key == key)
}

// ------------------------------------------------------------------------------------------------ descriptions
/// Country name for a currency ("CAD" → "Canada", "EUR" → "Euro area"), in the interface language.
pub fn country_of(ccy: &str) -> String {
    let n = match ccy.to_uppercase().as_str() {
        "USD" => "United States",
        "EUR" => "Euro area",
        "GBP" => "United Kingdom",
        "JPY" => "Japan",
        "CHF" => "Switzerland",
        "CAD" => "Canada",
        "AUD" => "Australia",
        "NZD" => "New Zealand",
        "CNY" => "China",
        "ALL" => "Global",
        _ => return ccy.to_string(),
    };
    tr("news", n)
}

/// Description of an indicator, written by Deepwater from the indicator type (two paragraphs).
pub fn describe(e: &Event) -> Vec<String> {
    let t = e.title.to_lowercase();
    let c = e.currency.as_str();
    let has = |k: &str| t.contains(k);
    let (mut inverse, mut neutral) = (false, false);
    let what: String;
    if e.impact == Impact::Holiday || has("bank holiday") {
        return vec![trf("news", "Market holiday in %1: banks and most exchanges are closed, liquidity is thin.", &[&country_of(c)])];
    } else if e.is_speech() {
        what = tr("news", "A public appearance by a policymaker. Markets listen for hints about the path of interest rates, the inflation outlook and the balance sheet.");
        neutral = true;
    } else if has("auction") {
        what = tr("news", "Government debt auction. The yield is the average rate the Treasury pays; strong demand (lower yield, higher bid-to-cover) points to appetite for the country's debt.");
        neutral = true;
    } else if has("core") && (has("cpi") || has("pce") || has("hicp")) {
        what = tr("news", "Core consumer prices: the change in the price of goods and services bought by households, excluding the most volatile items (food and energy). Central banks watch it to judge underlying inflation.");
    } else if has("cpi") || has("hicp") || has("inflation") {
        what = tr("news", "The Consumer Price Index tracks the change in the price of a basket of goods and services bought by households. It is the main gauge of inflation and drives central bank decisions.");
    } else if has("ppi") || has("producer") {
        what = tr("news", "Producer prices: the change in the price of goods sold by manufacturers. Higher costs upstream tend to reach consumer prices later.");
    } else if has("pce") {
        what = tr("news", "Personal consumption expenditure prices, the inflation measure the Federal Reserve targets.");
    } else if has("gdp") {
        what = tr("news", "Gross Domestic Product: the value of all goods and services produced, the broadest measure of economic activity and of the economy's health.");
    } else if has("unemployment claims") || has("claimant") {
        what = tr("news", "The number of people filing for unemployment benefits for the first time; a timely signal of the labour market.");
        inverse = true;
    } else if has("unemployment") {
        what = tr("news", "The share of the labour force without a job and actively looking for one.");
        inverse = true;
    } else if has("employment") || has("payrolls") || has("jobs") {
        what = tr("news", "The change in the number of people employed. Job creation feeds consumer spending, the largest part of economic activity.");
    } else if has("earnings") || has("wage") || has("labor cost") || has("labour cost") {
        what = tr("news", "The change in what employers pay their workers. Faster wage growth supports spending and can push inflation up.");
    } else if has("retail sales") {
        what = tr("news", "The change in the value of sales at the retail level, the main gauge of consumer spending.");
    } else if has("pmi") || has("ism") {
        what = tr("news", "A survey of purchasing managers. Above 50 means activity is expanding, below 50 contracting; it is one of the earliest reads on the economy.");
    } else if has("rate")
        && (has("statement") || has("decision") || has("cash rate") || has("main refinancing") || has("bank rate") || has("policy rate") || has("funds rate") || has("overnight rate") || has("official"))
    {
        what = tr("news", "The central bank's policy rate decision. Rates are the main driver of a currency's value: investors seek the higher yield.");
    } else if has("trade balance") || has("current account") {
        what = tr("news", "The difference between the value of exports and imports. A larger surplus means more foreign demand for the currency.");
    } else if has("housing") || has("home") || has("building") || has("nahb") || has("construction") {
        what = tr("news", "A gauge of the housing market, which reacts early to interest rates and drives construction and spending.");
    } else if has("confidence") || has("sentiment") || has("zew") || has("ifo") || has("tankan") {
        what = tr("news", "A survey of how households or businesses see current conditions and the months ahead; confidence tends to lead spending and investment.");
    } else if has("industrial production") || has("manufacturing production") || has("factory") || has("orders") {
        what = tr("news", "Output or orders of factories, mines and utilities: a measure of the industrial cycle.");
    } else if has("crude") || has("natural gas") || has("oil") {
        what = tr("news", "The weekly change in commercial inventories; a surprise moves energy prices and commodity currencies.");
        neutral = true;
    } else {
        what = trf("news", "Economic release for %1.", &[&country_of(c)]);
    }
    if neutral || c == "ALL" {
        return vec![what];
    }
    let pos = tr("news", "positive (bullish)");
    let neg = tr("news", "negative (bearish)");
    let (up, down) = if inverse { (&neg, &pos) } else { (&pos, &neg) };
    vec![what, trf("news", "A reading above the forecast is usually taken as %1 for the %2, a reading below it as %3.", &[up, c, down])]
}

// ------------------------------------------------------------------------------------------------ provenance texts
pub fn actual_source_text(e: &Event) -> String {
    let s = &e.actual_source;
    if let Some(x) = s.strip_suffix(" official series") {
        return trf("news", "%1 official series", &[x]);
    }
    if let Some(x) = s.strip_suffix(" headline") {
        return trf("news", "%1 headline", &[x]);
    }
    s.clone()
}
pub fn revised_text(e: &Event) -> String {
    if !e.revised.has() {
        return String::new();
    }
    trf("news", "Previous revised to %1, first published %2 (%3).", &[&e.revised.text, &e.previous.text, &e.revised_source])
}
pub fn source_of(e: &Event) -> String {
    source_label(e)
}
pub fn also_text(e: &Event) -> String {
    if e.also.is_empty() || !e.actual.has() {
        return String::new();
    }
    trf("news", "Same figure from a second source: %1.", &[&e.also.join(", ")])
}
pub fn other_text(e: &Event) -> String {
    if e.other.is_empty() {
        return String::new();
    }
    trf("news", "Sources disagree: %1 gives %2 here, against %3.", &[&source_label(e), &e.actual.text, &e.other])
}
pub fn details_text(e: &Event) -> String {
    let parts: Vec<String> = e
        .details
        .iter()
        .map(|d| {
            let mut inn = vec![];
            if !d.forecast.is_empty() {
                inn.push(trf("news", "forecast %1", &[&d.forecast]));
            }
            if !d.previous.is_empty() {
                inn.push(trf("news", "previous %1", &[&d.previous]));
            }
            if !d.revised.is_empty() {
                inn.push(trf("news", "revised %1", &[&d.revised]));
            }
            format!("{} {}{}", tr("news", &d.name), d.actual, if inn.is_empty() { String::new() } else { format!(" ({})", inn.join(", ")) })
        })
        .collect();
    if parts.is_empty() {
        return String::new();
    }
    trf("news", "Published with it: %1.", &[&parts.join(" · ")])
}
pub fn actual_detail_text(e: &Event) -> String {
    let d = e.actual_detail.clone();
    if d.is_empty() {
        return d;
    }
    if let Some(x) = d.strip_prefix(MFB_DETAIL) {
        return trf("news", "Myfxbook economic calendar RSS: %1", &[x]);
    }
    const CHECKED: &str = " (previous checked against the calendar)";
    let Some(d) = d.strip_suffix(CHECKED) else { return d };
    let (Some(eq), Some(_)) = (d.rfind(" = "), d.rfind(", ")) else { return d.to_string() };
    let Some(comma) = d[..eq].rfind(", ") else { return d.to_string() };
    let (series, period, value) = (&d[..comma], &d[comma + 2..eq], &d[eq + 3..]);
    let mut per = period.to_string();
    let parts: Vec<&str> = period.split(' ').collect();
    if parts.len() == 2 && crate::util::month_index(parts[0]).is_some() && parts[0].len() == 3 {
        let m = crate::util::month_index(parts[0]).unwrap();
        per = month_year(m, parts[1]);
    } else if period.starts_with('Q') && period.len() >= 7 {
        // checked slices: the period comes from a publisher's file (a non-ASCII one must not panic)
        if let (Some(q), Some(y)) = (period.get(1..2), period.get(3..)) {
            per = trf("news", "Q%1 %2", &[q, y]);
        }
    }
    trf("news", "%1, %2 = %3 (previous checked against the calendar)", &[&tr("news", series), &per, value])
}
fn month_year(m: u32, y: &str) -> String {
    const FR: [&str; 12] = ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."];
    if dw_core::i18n::is_french() {
        format!("{} {y}", FR[(m - 1) as usize])
    } else {
        format!("{} {y}", crate::util::MONTHS[(m - 1) as usize])
    }
}

/// An event with every text a page shows, in the interface language (the RPC result).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EventView {
    #[serde(flatten)]
    pub event: Event,
    #[serde(serialize_with = "crate::util::ser_f64")]
    pub surprise: f64,
    pub surprise_text: String,
    pub direction: i32,
    pub released: bool,
    pub is_speech: bool,
    pub has_range: bool,
    pub impact_name: String,
    pub country: String,
    pub describe: Vec<String>,
    pub actual_source_text: String,
    pub actual_detail_text: String,
    pub revised_text: String,
    pub other_text: String,
    pub also_text: String,
    pub source_of: String,
    pub details_text: String,
    /// An official series is mapped to this indicator (calendar.history reads it).
    pub has_official: bool,
}
impl EventView {
    pub fn of(e: &Event) -> EventView {
        EventView {
            surprise: e.surprise(),
            surprise_text: e.surprise_text(),
            direction: e.direction(),
            released: e.released(),
            is_speech: e.is_speech(),
            has_range: e.has_range(),
            impact_name: impact_name(e.impact),
            country: country_of(&e.currency),
            describe: describe(e),
            actual_source_text: actual_source_text(e),
            actual_detail_text: actual_detail_text(e),
            revised_text: revised_text(e),
            other_text: other_text(e),
            also_text: also_text(e),
            source_of: source_of(e),
            details_text: details_text(e),
            has_official: history::has_official(e),
            event: e.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ev(ccy: &str, title: &str, f: &str, p: &str) -> Event {
        let mut e = Event { currency: ccy.into(), title: title.into(), forecast: parse_value(f), previous: parse_value(p), time: Utc::now(), ..Default::default() };
        finish(&mut e);
        e
    }
    #[test]
    fn week_files_of_any_name() {
        assert_eq!(week_of_file("week-2026-12-07.json"), NaiveDate::from_ymd_opt(2026, 12, 7));
        assert_eq!(week_of_file("week-1.json"), None);
        assert_eq!(week_of_file("week-2026-1é-07.json"), None);
        assert_eq!(week_of_file("week-.json"), None);
        assert_eq!(week_of_file("notes.json"), None);
    }
    #[test]
    fn a_detail_with_a_non_ascii_quarter_does_not_panic() {
        let e = Event { actual_detail: "GDP, Qé 2026 = 1.2 (previous checked against the calendar)".into(), ..Default::default() };
        assert!(actual_detail_text(&e).contains("Qé 2026"));
    }
    // tests/calendar of the Qt app: adaptToEvent
    #[test]
    fn adapt() {
        let e = ev("USD", "New Home Sales", "650K", "676K");
        let (mut a, mut p) = (parse_value("0.700M"), parse_value("0.676M"));
        assert!(adapt_to_event(&mut a, &mut p, &e));
        let e = ev("GBP", "Public Sector Net Borrowing", "17.0B", "-20.2B");
        let (mut a, mut p) = (parse_value("17.4B"), parse_value("20.2B"));
        assert!(adapt_to_event(&mut a, &mut p, &e));
        assert_eq!(a.text, "-17.4B");
        let e = ev("USD", "Non-Farm Employment Change", "50K", "22K");
        let (mut a, mut p) = (parse_value("203.0K"), parse_value("22K"));
        assert!(adapt_to_event(&mut a, &mut p, &e));
        assert_eq!(a.text, "203K");
        let (mut a, mut p) = (parse_value("203M"), Value::default());
        assert!(!adapt_to_event(&mut a, &mut p, &e));
    }
    #[test]
    fn tokens_and_periods() {
        assert_eq!(period_tag("Industrial Production MoM"), "m/m");
        assert_eq!(period_tag("CPI y/y"), "y/y");
        assert_eq!(period_tag("Momentum"), "");
        let a = name_tokens("Inflation Rate YoY");
        assert!(a.contains("cpi") && a.contains("y/y"));
        assert!(name_overlap(&name_tokens("Non Farm Payrolls"), &name_tokens("Non-Farm Employment Change")) > 0.9);
    }
    #[test]
    fn json_roundtrip() {
        let mut e = ev("USD", "CPI m/m", "0.2%", "0.4%");
        e.actual = parse_value("0.3%");
        e.actual_source = "Myfxbook".into();
        e.actual_at = Some(e.time);
        let back = from_json(&to_json(&e)).unwrap();
        assert_eq!(back.key, e.key);
        assert_eq!(back.actual.text, "0.3%");
        assert_eq!(back.period, "MONTHLY");
        assert_eq!(e.surprise_text(), "+0.1%");
    }
}
