//! Alerts on the data (the Qt app's src/app/Alerts, Options › Alerts): the result of a high-impact release as it
//! arrives, and what the watchdog finds wrong. A system notification (tauri-plugin-notification, shown by the app shell
//! from the `app.notify` event) and a sound. Never on prices. Several at once are one notification; a problem already told
//! is not told again for a week, even after a restart (`<data>/sources/alerts-told.json`, the Qt app's file).
//!
//! Releases: the news domain emits `calendar.actual` with {key, currency, title, impact: "high"|…, actual, forecast,
//! previous, revised, time (UTC ms)} when an actual arrives; this service listens to it.
use crate::watchdog::Issue;
use chrono::{DateTime, Utc};
use dw_core::i18n::{tr, trf};
use parking_lot::Mutex;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::OnceLock;

const OLD_RESULT_SEC: i64 = 2 * 3600; // a figure filled in later than that is history, not news
const TELL_AGAIN_DAYS: i64 = 7;

#[derive(Clone, Copy)]
pub enum Kind {
    Results,
    Problems,
    Sound,
}
fn key(k: Kind) -> &'static str {
    match k {
        Kind::Results => "alerts.results",
        Kind::Problems => "alerts.problems",
        Kind::Sound => "alerts.sound",
    }
}
pub fn on(k: Kind) -> bool {
    dw_core::settings::bool(key(k), true)
}

struct Note {
    title: String,
    text: String,
}
struct State {
    started: bool,
    figures: HashMap<String, String>,
    results: Vec<Note>,
    problems: Vec<Issue>,
    told: HashMap<String, DateTime<Utc>>,
    result_gen: u64,
    problem_gen: u64,
}
fn state() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(State { started: false, figures: HashMap::new(), results: vec![], problems: vec![], told: HashMap::new(), result_gen: 0, problem_gen: 0 }))
}
fn told_file() -> std::path::PathBuf {
    dw_core::paths::data("sources").join("alerts-told.json")
}

/// Once, after the first page.
pub fn start() {
    {
        let mut s = state().lock();
        if s.started {
            return;
        }
        s.started = true;
        load_told(&mut s);
    }
    tokio::spawn(async {
        let mut ev = dw_core::events::subscribe();
        while let Ok(e) = ev.recv().await {
            if e.topic == "calendar.actual" {
                result(&e.payload);
            }
        }
    });
}

/// The sentence of a result: ("USD · Core PCE Price Index m/m: 0.3%", "Forecast 0.3% · previous 0.2%").
pub fn result_text(e: &Value) -> (String, String) {
    let s = |k: &str| e.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let mut t = vec![];
    if !s("forecast").is_empty() {
        t.push(trf("alerts", "Forecast %1", &[&s("forecast")]));
    }
    let prev = if s("revised").is_empty() { s("previous") } else { s("revised") };
    if !prev.is_empty() {
        t.push(trf("alerts", "previous %1", &[&prev]));
    }
    (format!("{} · {}: {}", s("currency"), s("title"), s("actual")), t.join(" · "))
}

fn result(e: &Value) {
    let s = |k: &str| e.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    if !on(Kind::Results) || s("impact").to_lowercase() != "high" || s("actual").is_empty() {
        return;
    }
    let time = e.get("time").and_then(|v| v.as_i64()).unwrap_or(0);
    let age = (Utc::now().timestamp_millis() - time) / 1000;
    if !(-120..=OLD_RESULT_SEC).contains(&age) {
        return;
    }
    let gen = {
        let mut st = state().lock();
        if st.figures.contains_key(&s("key")) {
            return; // the same release, from a second source
        }
        st.figures.insert(s("key"), s("actual"));
        let (title, text) = result_text(e);
        st.results.push(Note { title, text });
        st.result_gen += 1;
        st.result_gen
    };
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(4)).await; // a release is several figures within seconds
        if state().lock().result_gen == gen {
            flush_results();
        }
    });
}

pub fn problem(i: &Issue) {
    if !on(Kind::Problems) {
        return; // told when it is switched on again and still there at the next start
    }
    let now = Utc::now();
    let gen = {
        let mut st = state().lock();
        if !st.started {
            return;
        }
        if let Some(t) = st.told.get(&i.key) {
            if (now - *t).num_days() < TELL_AGAIN_DAYS {
                return;
            }
        }
        st.told.insert(i.key.clone(), now);
        st.problems.push(i.clone());
        st.problem_gen += 1;
        st.problem_gen
    };
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(15)).await;
        if state().lock().problem_gen == gen {
            flush_problems();
        }
    });
}

fn flush_results() {
    let notes: Vec<Note> = std::mem::take(&mut state().lock().results);
    match notes.len() {
        0 => {}
        1 => send(&notes[0].title, &notes[0].text, "news/calendar", false),
        n => {
            let l: Vec<&str> = notes.iter().map(|x| x.title.as_str()).collect();
            send(&trf("alerts", "%1 figures published", &[&n.to_string()]), &l.join("\n"), "news/calendar", false)
        }
    }
}

fn flush_problems() {
    let list: Vec<Issue> = std::mem::take(&mut state().lock().problems);
    match list.len() {
        0 => return,
        1 => send(&list[0].title, &list[0].detail, "sources/sources", true),
        n => {
            let l: Vec<&str> = list.iter().map(|x| x.title.as_str()).collect();
            send(&trf("alerts", "Data check: %1 points to see", &[&n.to_string()]), &l.join("\n"), "sources/sources", true)
        }
    }
    save_told();
}

/// A notification (the app shell shows it with the system's notifications). A test profile never notifies: it logs.
pub fn send(title: &str, text: &str, page: &str, warning: bool) {
    if dw_core::settings::is_test_profile() && std::env::var("DW_ALERT_SHOW").ok().as_deref() != Some("1") {
        log::info!("[alert] {} | {} | {}", title, text.replace('\n', " / "), page);
        return;
    }
    // Windows: Deepwater's icon in the notification area shows it and its own two notes sound (the Qt app's WinNotify);
    // the toast below only when the icon could not be made
    #[cfg(windows)]
    {
        let shown = crate::winnotify::show(title, text, page);
        if on(Kind::Sound) {
            crate::winnotify::chime(warning);
        }
        if shown {
            return;
        }
        dw_core::events::emit("app.notify", json!({
            "title": title, "body": if text.is_empty() { " " } else { text }, "page": page, "warning": warning, "sound": false,
        }));
        return;
    }
    #[cfg(not(windows))]
    dw_core::events::emit("app.notify", json!({
        "title": title, "body": if text.is_empty() { " " } else { text }, "page": page, "warning": warning, "sound": on(Kind::Sound),
    }));
}

pub fn try_one() {
    send(&tr("alerts", "Deepwater's notifications work"), &tr("alerts", "This is how a figure is announced when it is published."), "news/calendar", false);
}

fn load_told(st: &mut State) {
    let Ok(b) = std::fs::read(told_file()) else { return };
    let Ok(Value::Object(o)) = serde_json::from_slice::<Value>(&b) else { return };
    let now = Utc::now();
    for (k, v) in o {
        if let Some(t) = v.as_str().and_then(|s| DateTime::parse_from_rfc3339(s).ok()) {
            let t = t.with_timezone(&Utc);
            if (now - t).num_days() < TELL_AGAIN_DAYS {
                st.told.insert(k, t);
            }
        }
    }
}

fn save_told() {
    let o: Map<String, Value> = state().lock().told.iter().map(|(k, t)| (k.clone(), json!(t.format("%Y-%m-%dT%H:%M:%SZ").to_string()))).collect();
    let _ = dw_core::paths::write_atomic(&told_file(), &serde_json::to_vec(&Value::Object(o)).unwrap_or_default());
}
