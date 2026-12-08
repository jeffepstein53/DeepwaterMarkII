//! Registry of every outside data source. Each domain crate declares the hosts it uses, next to its code:
//! ```ignore
//! r.source(Source { id: "cftc".into(), publisher: "CFTC Socrata".into(), hosts: vec!["publicreporting.cftc.gov".into()],
//!     access: Access::Keyless, pace_ms: 1000, data: "COT reports".into(), terms: "Public domain (US gov)".into(),
//!     pages: vec!["positioning/cot".into()], ..Default::default() });
//! ```
//! [`crate::net`] paces requests per host from it, refuses Forbidden and disabled hosts and warns about undeclared ones.
//! Health is recorded per host by `net` and kept in `<data>/sources/health.json` (the Qt app's file and format).
use chrono::{DateTime, Utc};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Access {
    #[default]
    Keyless,
    Key,
    Account,
    Bundled,
    Forbidden,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub id: String,
    pub publisher: String,
    pub hosts: Vec<String>,
    pub access: Access,
    /// Minimum interval between two requests to one host.
    pub pace_ms: u64,
    /// What we take from it.
    pub data: String,
    /// Terms of use summary: why we may use it.
    pub terms: String,
    /// Pages using it, "tab/sub".
    pub pages: Vec<String>,
    /// Settings key `keys.<key_name>` when access == Key.
    pub key_name: String,
    /// Requests on the wire at once to one host, pace_ms apart.
    pub parallel: usize,
    /// Off until switched on in the Sources tab (settings key `sources.enabled`).
    pub opt_in: bool,
}

impl Default for Source {
    fn default() -> Self {
        Source {
            id: String::new(),
            publisher: String::new(),
            hosts: vec![],
            access: Access::Keyless,
            pace_ms: 1000,
            data: String::new(),
            terms: String::new(),
            pages: vec![],
            key_name: String::new(),
            parallel: 1,
            opt_in: false,
        }
    }
}

static REGISTRY: parking_lot::RwLock<&'static [Source]> = parking_lot::RwLock::new(&[]);

pub(crate) fn install(list: Vec<Source>) {
    let mut all: Vec<Source> = self::all().to_vec();
    all.extend(list);
    // one leak per install (the start, and the Android app completing what its background run installed)
    *REGISTRY.write() = Box::leak(merge(all).into_boxed_slice());
}

fn merge(list: Vec<Source>) -> Vec<Source> {
    // duplicate ids merge hosts and pages (several services of one publisher)
    let mut merged: Vec<Source> = vec![];
    for s in list {
        if let Some(m) = merged.iter_mut().find(|m| m.id == s.id) {
            for h in s.hosts {
                if !m.hosts.iter().any(|x| x.eq_ignore_ascii_case(&h)) {
                    m.hosts.push(h);
                }
            }
            for p in s.pages {
                if !m.pages.contains(&p) {
                    m.pages.push(p);
                }
            }
            m.pace_ms = m.pace_ms.max(s.pace_ms);
        } else {
            merged.push(s);
        }
    }
    merged
}

pub fn all() -> &'static [Source] {
    *REGISTRY.read()
}
pub fn by_id(id: &str) -> Option<&'static Source> {
    all().iter().find(|s| s.id == id)
}
pub fn for_host(host: &str) -> Option<&'static Source> {
    all().iter().find(|s| s.hosts.iter().any(|h| h.eq_ignore_ascii_case(host)))
}
/// The largest pace among the declarations naming the host; None if undeclared.
pub fn pace_for_host(host: &str) -> Option<u64> {
    all().iter().filter(|s| s.hosts.iter().any(|h| h.eq_ignore_ascii_case(host))).map(|s| s.pace_ms).max()
}
/// The smallest `parallel` among the declarations naming it; 1 if none.
pub fn parallel_for_host(host: &str) -> usize {
    all().iter().filter(|s| s.hosts.iter().any(|h| h.eq_ignore_ascii_case(host))).map(|s| s.parallel.max(1)).min().unwrap_or(1)
}

// ------------------------------------------------------------------------------------------------- health
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Health {
    pub last_ok: Option<DateTime<Utc>>,
    pub last_fail: Option<DateTime<Utc>>,
    pub last_error: String,
    pub ok_count: u64,
    pub fail_count: u64,
    pub fail_streak: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Waiting,
    Active,
    Failing,
    Disabled,
}

struct HealthStore {
    by_host: HashMap<String, Health>,
    dirty: bool,
}

fn health_file() -> std::path::PathBuf {
    crate::paths::data("sources").join("health.json")
}

fn store() -> &'static Mutex<HealthStore> {
    static S: OnceLock<Mutex<HealthStore>> = OnceLock::new();
    S.get_or_init(|| {
        let mut by_host = HashMap::new();
        if let Ok(b) = std::fs::read(health_file()) {
            if let Ok(Value::Object(o)) = serde_json::from_slice::<Value>(&b) {
                for (host, h) in o {
                    let d = |k: &str| {
                        h.get(k).and_then(|v| v.as_str()).and_then(|s| DateTime::parse_from_rfc3339(s).ok()).map(|d| d.with_timezone(&Utc))
                    };
                    let n = |k: &str| h.get(k).and_then(|v| v.as_u64()).unwrap_or(0);
                    by_host.insert(
                        host,
                        Health {
                            last_ok: d("ok"),
                            last_fail: d("fail"),
                            last_error: redact_urls(h.get("err").and_then(|v| v.as_str()).unwrap_or("")),
                            ok_count: n("okN"),
                            fail_count: n("failN"),
                            fail_streak: n("streak"),
                        },
                    );
                }
            }
        }
        Mutex::new(HealthStore { by_host, dirty: false })
    })
}

fn write_health() {
    let mut st = store().lock();
    if !st.dirty {
        return;
    }
    st.dirty = false;
    let mut o = serde_json::Map::new();
    let iso = |d: &Option<DateTime<Utc>>| d.map(|d| d.format("%Y-%m-%dT%H:%M:%SZ").to_string()).unwrap_or_default();
    for (host, h) in &st.by_host {
        o.insert(
            host.clone(),
            json!({"ok": iso(&h.last_ok), "fail": iso(&h.last_fail), "err": h.last_error, "okN": h.ok_count,
                   "failN": h.fail_count, "streak": h.fail_streak}),
        );
    }
    drop(st);
    let _ = crate::paths::write_atomic(&health_file(), &serde_json::to_vec(&Value::Object(o)).unwrap_or_default());
}

/// net only: one answer from `host`.
pub fn record_result(host: &str, ok: bool, error: &str) {
    let error = redact_urls(error);
    let first = {
        let mut st = store().lock();
        let h = st.by_host.entry(host.to_lowercase()).or_default();
        let now = Utc::now();
        if ok {
            h.last_ok = Some(now);
            h.ok_count += 1;
            h.fail_streak = 0;
        } else {
            h.last_fail = Some(now);
            h.fail_count += 1;
            h.fail_streak += 1;
            h.last_error = error;
        }
        let first = !st.dirty;
        st.dirty = true;
        first
    };
    if first {
        // coalesced: one write and one notification per 5 s / 400 ms
        if let Ok(rt) = tokio::runtime::Handle::try_current() {
            rt.spawn(async {
                tokio::time::sleep(std::time::Duration::from_millis(400)).await;
                crate::events::emit("sources", json!({}));
                tokio::time::sleep(std::time::Duration::from_millis(4600)).await;
                write_health();
            });
        } else {
            write_health();
        }
    }
}

/// A source's health: the aggregate of its hosts.
pub fn health(id: &str) -> Health {
    let mut out = Health::default();
    let Some(s) = by_id(id) else { return out };
    let st = store().lock();
    for host in &s.hosts {
        let Some(h) = st.by_host.get(&host.to_lowercase()) else { continue };
        if h.last_ok > out.last_ok {
            out.last_ok = h.last_ok;
        }
        if h.last_fail > out.last_fail {
            out.last_fail = h.last_fail;
            out.last_error = h.last_error.clone();
        }
        out.ok_count += h.ok_count;
        out.fail_count += h.fail_count;
        out.fail_streak = out.fail_streak.max(h.fail_streak);
    }
    out
}

pub fn status(id: &str) -> Status {
    if is_disabled(id) {
        return Status::Disabled;
    }
    let h = health(id);
    if h.fail_streak >= 2 || (h.last_ok.is_none() && h.fail_count > 0) {
        return Status::Failing;
    }
    if h.last_ok.is_some() {
        Status::Active
    } else {
        Status::Waiting
    }
}

/// Sources that used to answer and have stopped (see the Qt app's sources::silent).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Silent {
    pub id: String,
    pub publisher: String,
    pub error: String,
    pub last_ok: Option<DateTime<Utc>>,
    pub failures: u64,
}
/// The Qt app's sources::isSilent (src/net/Silent.cpp): one of its hosts is failing (its last failure after its last
/// answer, 2 or more in a row, within 3 h) and none answers (an answer within 3 h, after its last failure); a host left
/// idle for hours blocks nothing. The source must have answered once, 10 min to 14 days ago.
pub fn is_silent(hosts: &[Health], now: DateTime<Utc>) -> bool {
    const RECENT: i64 = 3 * 3600;
    let mut asked = false;
    let mut last_ok: Option<DateTime<Utc>> = None;
    for h in hosts {
        last_ok = last_ok.max(h.last_ok);
        let failing = h.last_fail.is_some() && h.last_fail > h.last_ok && h.fail_streak >= 2 && h.last_fail.map(|f| (now - f).num_seconds() < RECENT).unwrap_or(false);
        let answering = h.last_ok.is_some() && h.last_ok >= h.last_fail && h.last_ok.map(|o| (now - o).num_seconds() < RECENT).unwrap_or(false);
        if answering {
            return false;
        }
        asked |= failing;
    }
    let Some(ok) = last_ok else { return false };
    asked && (now - ok).num_seconds() >= 600 && (now.date_naive() - ok.date_naive()).num_days() <= 14
}

#[cfg(test)]
mod silent_tests {
    use super::*;
    fn h(ok_ago_min: Option<i64>, fail_ago_min: Option<i64>, streak: u64) -> Health {
        let now = Utc::now();
        Health {
            last_ok: ok_ago_min.map(|m| now - chrono::Duration::minutes(m)),
            last_fail: fail_ago_min.map(|m| now - chrono::Duration::minutes(m)),
            fail_streak: streak,
            ..Default::default()
        }
    }
    #[test]
    fn silent_as_the_qt_app() {
        let now = Utc::now();
        // one host idle for 5 h, one failing: silent (the idle one blocks nothing)
        assert!(is_silent(&[h(Some(300), None, 0), h(Some(400), Some(5), 3)], now));
        // one host still answering: not silent
        assert!(!is_silent(&[h(Some(30), None, 0), h(Some(400), Some(5), 3)], now));
        // a single failure is not a failing host
        assert!(!is_silent(&[h(Some(400), Some(5), 1)], now));
        // never answered: not "stopped answering"
        assert!(!is_silent(&[h(None, Some(5), 4)], now));
        // answered 5 min ago, failing since: too soon
        assert!(!is_silent(&[h(Some(5), Some(1), 2)], now));
        // last answer 20 days ago: given up
        assert!(!is_silent(&[h(Some(20 * 1440), Some(5), 9)], now));
        // the failures are old (4 h): not failing any more
        assert!(!is_silent(&[h(Some(600), Some(240), 3)], now));
        assert!(!is_silent(&[], now));
    }
}
pub fn silent(now: DateTime<Utc>) -> Vec<Silent> {
    let mut out = vec![];
    for s in all() {
        if s.access == Access::Forbidden || is_disabled(&s.id) {
            continue;
        }
        let hosts: Vec<Health> = {
            let st = store().lock();
            s.hosts
                .iter()
                .filter_map(|h| st.by_host.get(&h.to_lowercase()))
                .filter(|h| h.ok_count > 0 || h.fail_count > 0)
                .cloned()
                .collect()
        };
        if !is_silent(&hosts, now) {
            continue;
        }
        let h = health(&s.id);
        out.push(Silent { id: s.id.clone(), publisher: s.publisher.clone(), error: h.last_error, last_ok: h.last_ok, failures: h.fail_streak });
    }
    out
}

/// Keeps only scheme://host of every URL in the text (URLs carry keys and tokens).
pub fn redact_urls(text: &str) -> String {
    static RX: OnceLock<regex::Regex> = OnceLock::new();
    let rx = RX.get_or_init(|| regex::Regex::new(r"\b([A-Za-z][A-Za-z0-9+.-]*)://(?:[^@/\s?#]*@)?([^/\s?#@]+)[^\s]*").unwrap());
    rx.replace_all(text, "$1://$2").into_owned()
}

// ------------------------------------------------------------------------------------------------- switches
/// Ids that were merged into another (the same feed declared twice, until 4.0.1): a switch saved under the old id
/// keeps applying to the source it became.
const RENAMED: [(&str, &str); 3] = [("fed-rss", "fed-press"), ("ecb-rss", "ecb-press"), ("boe-rss", "boe-news")];
fn id_set(key: &str) -> BTreeSet<String> {
    crate::settings::string_list(key)
        .into_iter()
        .map(|id| RENAMED.iter().find(|(old, _)| *old == id).map(|(_, new)| new.to_string()).unwrap_or(id))
        .collect()
}
pub fn is_disabled(id: &str) -> bool {
    if id_set("sources.disabled").contains(id) {
        return true;
    }
    by_id(id).map(|s| s.opt_in && !id_set("sources.enabled").contains(id)).unwrap_or(false)
}
pub fn is_host_disabled(host: &str) -> bool {
    let off = id_set("sources.disabled");
    let on = id_set("sources.enabled");
    all().iter().any(|s| {
        (off.contains(&s.id) || (s.opt_in && !on.contains(&s.id))) && s.hosts.iter().any(|h| h.eq_ignore_ascii_case(host))
    })
}
pub fn set_disabled(id: &str, disabled: bool) {
    let save = |key: &str, set: BTreeSet<String>| {
        if set.is_empty() {
            crate::settings::remove(key)
        } else {
            crate::settings::set_value(key, json!(set.into_iter().collect::<Vec<_>>()))
        }
    };
    if by_id(id).map(|s| s.opt_in).unwrap_or(false) {
        let mut on = id_set("sources.enabled");
        if disabled {
            on.remove(id);
        } else {
            on.insert(id.to_string());
        }
        save("sources.enabled", on);
    }
    let mut off = id_set("sources.disabled");
    if disabled {
        off.insert(id.to_string());
    } else {
        off.remove(id);
    }
    save("sources.disabled", off);
    crate::events::emit("sources", json!({}));
}
/// Other sources declaring one of its hosts.
pub fn sharing_hosts(id: &str) -> Vec<String> {
    let Some(s) = by_id(id) else { return vec![] };
    all()
        .iter()
        .filter(|o| o.id != id && o.hosts.iter().any(|h| s.hosts.iter().any(|x| x.eq_ignore_ascii_case(h))))
        .map(|o| o.id.clone())
        .collect()
}
