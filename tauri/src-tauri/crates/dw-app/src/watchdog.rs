//! What is wrong with the data right now, in one list (the Qt app's src/app/Watchdog): a key figure that another source
//! gives differently (or that is late), a source that has stopped answering, a result the calendar still misses. Shown by
//! the header's ⚠, at the top of Sources › Data Sources, and told by the alerts.
//!
//! Sources come from dw_core::sources::silent. Key figures and calendar results belong to other domains: they are read
//! through their RPC methods when those are registered (no compile-time link):
//!   `checks.items`            → [{ccy, figure, figureName, verdict: "agree"|"differ"|"late"|"missing"|"alone", line, …}]
//!                                (+ `checks.loading` → bool, the macro store still loading)
//!   `calendar.missingResults` → [{key, currency, title, time (UTC ms)}]
use chrono::{DateTime, Local, TimeZone, Utc};
use dw_core::i18n::{is_french, tr, trf};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::OnceLock;

const WARM_UP_SEC: i64 = 180; // the first figures of a session arrive over a few minutes
const ALL_SILENT: usize = 6; // that many sources silent together: the connection, not the sources

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Network,
    Source,
    Figure,
    Odds,
    Result,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    pub kind: Kind,
    /// The same issue from one look to the next.
    pub key: String,
    pub title: String,
    pub detail: String,
    /// UTC ms, when Deepwater saw it first.
    pub since: i64,
    /// Where to look ("economy/rates").
    pub page: String,
}

struct State {
    issues: Vec<Issue>,
    since: HashMap<String, i64>,
    from: Option<DateTime<Utc>>,
}
fn state() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(State { issues: vec![], since: HashMap::new(), from: None }))
}

pub fn issues() -> Vec<Issue> {
    state().lock().issues.clone()
}

/// "HH:mm" today, "d MMM HH:mm" before (local time, the interface language's month names).
pub fn hm(t: DateTime<Utc>) -> String {
    let l = t.with_timezone(&Local);
    if l.date_naive() == Local::now().date_naive() {
        l.format("%H:%M").to_string()
    } else {
        const EN: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
        const FR: [&str; 12] = ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."];
        use chrono::Datelike;
        let m = (l.month0()) as usize;
        format!("{} {} {}", l.day(), if is_french() { FR[m] } else { EN[m] }, l.format("%H:%M"))
    }
}

fn publisher(p: &str) -> String {
    tr("sourcecat", p)
}

async fn optional(method: &str, args: Value) -> Option<Value> {
    if !dw_core::rpc::method_names().iter().any(|m| m == method) {
        return None;
    }
    dw_core::rpc::call(method, args).await.ok()
}

/// Once, shortly after launch: a look now, then every minute (and 5 s after a source's health changes).
pub fn start() {
    {
        let mut s = state().lock();
        if s.from.is_some() {
            return;
        }
        s.from = Some(Utc::now());
    }
    tokio::spawn(async {
        let mut ev = dw_core::events::subscribe();
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(60));
        let mut soon: Option<tokio::time::Instant> = None;
        loop {
            let wait = soon.map(|t| tokio::time::sleep_until(t));
            tokio::select! {
                _ = tick.tick() => { look().await; soon = None; }
                _ = async { if let Some(w) = wait { w.await } else { std::future::pending::<()>().await } } => { look().await; soon = None; }
                e = ev.recv() => {
                    if let Ok(e) = e {
                        if (e.topic == "sources" || e.topic == "checks.figures" || e.topic == "settings") && soon.is_none() {
                            soon = Some(tokio::time::Instant::now() + std::time::Duration::from_secs(5));
                        }
                    }
                }
            }
        }
    });
}

pub async fn look() {
    let now = Utc::now();
    let from = state().lock().from.unwrap_or(now);
    if crate::keep_fresh() {
        // the figures compared stay current while no page shows them, each at its own pace; behind the shown page's
        // requests (the Qt app's BackgroundScope "economy/macro": opening that page promotes them)
        dw_core::net::background("economy/macro", optional("macro.ensure", json!({ "deep": false }))).await;
    }
    let mut out: Vec<Issue> = vec![];
    let blank = |kind: Kind, key: String, page: &str, title: String, detail: String| Issue { kind, key, title, detail, since: 0, page: page.into() };
    // ---- sources that have stopped answering
    let silent = dw_core::sources::silent(now);
    if silent.len() >= ALL_SILENT {
        let last = silent.iter().filter_map(|s| s.last_ok).max().unwrap_or(now);
        let names: Vec<String> = silent.iter().map(|s| publisher(&s.publisher)).collect();
        out.push(blank(Kind::Network, "network".into(), "sources/sources", tr("checks", "Internet connection"),
            trf("checks", "%1 sources have stopped answering, the last answer at %2: %3", &[&silent.len().to_string(), &hm(last), &names.join(", ")])));
    } else {
        for s in &silent {
            out.push(blank(Kind::Source, format!("source:{}", s.id), "sources/sources", publisher(&s.publisher),
                trf("checks", "No answer since %1 (%2 failures in a row: %3)",
                    &[&s.last_ok.map(hm).unwrap_or_else(|| "—".into()), &s.failures.to_string(), &s.error])));
        }
    }
    let age = (now - from).num_seconds();
    if age >= WARM_UP_SEC {
        // ---- key figures
        let loading = optional("checks.loading", Value::Null).await.and_then(|v| v.as_bool()).unwrap_or(false);
        if let Some(Value::Array(items)) = optional("checks.items", Value::Null).await {
            for it in items {
                let s = |k: &str| it.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
                let (verdict, figure, ccy) = (s("verdict").to_lowercase(), s("figure"), s("ccy"));
                if verdict != "differ" && verdict != "late" && (verdict != "missing" || loading) {
                    continue;
                }
                if figure == "Odds" && age < 4 * WARM_UP_SEC {
                    continue;
                }
                if verdict == "missing" && (figure == "Meeting" || age < 4 * WARM_UP_SEC) {
                    continue; // the paced series come last
                }
                let odds = figure == "Odds" || figure == "Meeting";
                let page = if odds || figure == "Policy rate" { "economy/rates" } else { "market/fundamental-heatmap" };
                let name = if s("figureName").is_empty() { figure.clone() } else { s("figureName") };
                // the Qt app's key (its Verdict as a number): a problem it told this week is not told again
                let n = match verdict.as_str() { "differ" => 1, "late" => 3, _ => 4 };
                out.push(blank(if odds { Kind::Odds } else { Kind::Figure }, format!("figure:{ccy}:{figure}:{n}"), page,
                    format!("{ccy} · {name}"), s("line")));
            }
        }
        // ---- results the calendar still misses
        if let Some(Value::Array(events)) = optional("calendar.missingResults", Value::Null).await {
            for e in events {
                let s = |k: &str| e.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
                let t = e.get("time").and_then(|v| v.as_i64().and_then(|m| Utc.timestamp_millis_opt(m).single())
                    .or_else(|| v.as_str().and_then(|x| chrono::DateTime::parse_from_rfc3339(x).ok()).map(|d| d.with_timezone(&Utc)))).unwrap_or(now);
                out.push(blank(Kind::Result, format!("result:{}", s("key")), "news/calendar", format!("{} · {}", s("currency"), s("title")),
                    trf("checks", "Published at %1, no figure yet", &[&hm(t)])));
            }
        }
    }
    let mut fresh = vec![];
    let changed = {
        let mut st = state().lock();
        let mut since = HashMap::new();
        for i in &mut out {
            match st.since.get(&i.key) {
                Some(&t) => i.since = t,
                None => {
                    i.since = now.timestamp_millis();
                    fresh.push(i.clone());
                }
            }
            since.insert(i.key.clone(), i.since);
        }
        let same = out.len() == st.issues.len()
            && out.iter().zip(st.issues.iter()).all(|(a, b)| a.key == b.key && a.detail == b.detail && a.title == b.title);
        st.issues = out;
        st.since = since;
        !same
    };
    if changed {
        dw_core::events::emit("checks", json!({}));
    }
    for i in fresh {
        crate::alerts::problem(&i);
    }
}
