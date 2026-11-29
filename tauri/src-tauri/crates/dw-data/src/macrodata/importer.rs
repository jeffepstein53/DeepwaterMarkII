//! Fills the Facts database from the services Deepwater already has, family by family (port of src/macrodata/Importer):
//!   rates       — policy rates of every economy (BIS, whole history, one fact per change) + the 8 followed banks'
//!                 current rate, decisions (text facts) and market-implied path (forecast chain → rate chain)
//!   macro       — every macro indicator series of every economy, whole history (dw-economy's deep store)
//!   calendar    — recorded calendar weeks: actuals, ForexFactory consensus, and revisions read from "previous"
//!   prices      — daily open / high / low / close of every instrument (Yahoo, whole history once, then from the last day)
//!   forecasts   — banks' published forecasts (ING) by quarter → the market's close chain
//!   positioning — CFTC COT since 1986 (open interest and net positions by category), retail sentiment recordings,
//!                 the risk index
//! The first pass of a family imports its history (facts marked "import"); later passes (every 6 h while the app runs,
//! and at once for each calendar actual) only add what is new or revised (facts marked "live"). The first pass starts
//! when the Macro data page is first opened; after that, at launch — but a family whose last pass ended less than 6 h
//! ago is left alone (meta "last.<family>"): relaunching does not download it again.
use super::store::{day_ms, store, ChainDef, Obs};
use chrono::{DateTime, Duration, NaiveDate, Timelike, Utc};
use dw_core::i18n::{tr, trf};
use parking_lot::Mutex;
use regex::Regex;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;

const PASS_MS: i64 = 6 * 3600 * 1000;

pub fn families() -> [&'static str; 6] {
    ["rates", "macro", "calendar", "prices", "forecasts", "positioning"]
}
/// translated
pub fn family_name(f: &str) -> String {
    match f {
        "rates" => tr("data", "Policy rates"),
        "macro" => tr("data", "Macro indicators"),
        "calendar" => tr("data", "Calendar releases"),
        "prices" => tr("data", "Market prices"),
        "forecasts" => tr("data", "Forecasts"),
        "positioning" => tr("data", "Positioning"),
        _ => f.to_string(),
    }
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub running: bool,
    pub status: String,
    pub step: i32,
    pub steps: i32,
}

#[derive(Default)]
struct State {
    running: bool,
    incomplete: bool,
    status: String,
    step: i32,
    steps: i32,
    timer: Option<tokio::task::JoinHandle<()>>,
}
fn st() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(Default::default)
}

pub fn status() -> Status {
    let s = st().lock();
    Status { running: s.running, status: s.status.clone(), step: s.step, steps: s.steps }
}
fn say(t: String) {
    st().lock().status = t;
    dw_core::events::emit("macrodata", serde_json::json!({ "kind": "progress" }));
}

fn deep_done(f: &str) -> bool {
    !store().meta(&format!("deep.{f}")).is_empty()
}
fn last_pass(f: &str) -> Option<DateTime<Utc>> {
    // a database from before "last." existed: its first import counts as the last pass
    let mut v = store().meta(&format!("last.{f}"));
    if v.is_empty() {
        v = store().meta(&format!("deep.{f}"));
    }
    parse_iso(&v)
}
fn parse_iso(v: &str) -> Option<DateTime<Utc>> {
    if v.is_empty() {
        return None;
    }
    DateTime::parse_from_rfc3339(v).ok().map(|d| d.with_timezone(&Utc)).or_else(|| {
        chrono::NaiveDateTime::parse_from_str(v.trim_end_matches('Z'), "%Y-%m-%dT%H:%M:%S").ok().map(|n| n.and_utc())
    })
}
fn iso_now() -> String {
    Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}
fn due() -> Vec<&'static str> {
    let now = Utc::now();
    families()
        .into_iter()
        .filter(|f| {
            let last = last_pass(f);
            !deep_done(f) || last.is_none() || (now - last.unwrap()).num_milliseconds() >= PASS_MS
        })
        .collect()
}
fn schedule_next() {
    let now = Utc::now();
    let mut wait = PASS_MS;
    for f in families() {
        let w = match last_pass(f) {
            Some(l) => 60_000.max(PASS_MS - (now - l).num_milliseconds()),
            None => 60_000,
        };
        wait = wait.min(w);
    }
    let wait = wait.min(PASS_MS);
    let min = (wait + 59_999) / 60_000;
    say(if min >= 60 {
        trf("data", "Up to date · next pass in %1 h %2", &[&(min / 60).to_string(), &format!("{:02}", min % 60)])
    } else {
        trf("data", "Up to date · next pass in %1 min", &[&min.to_string()])
    });
    let h = tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(wait as u64)).await;
        start();
    });
    if let Some(old) = st().lock().timer.replace(h) {
        old.abort();
    }
}

/// No-op while running; passes only the families due (first import, or last pass ≥ 6 h).
pub fn start() {
    {
        let mut s = st().lock();
        if s.running {
            return;
        }
        s.running = true;
    }
    tokio::spawn(async {
        let queue = tokio::task::spawn_blocking(due).await.unwrap_or_default();
        if queue.is_empty() {
            st().lock().running = false;
            schedule_next();
            dw_core::events::emit("macrodata", serde_json::json!({ "kind": "finished" }));
            return;
        }
        {
            let mut s = st().lock();
            s.steps = queue.len() as i32;
            s.step = 0;
        }
        for f in queue {
            let step = {
                let mut s = st().lock();
                s.step += 1;
                s.incomplete = false;
                (s.step, s.steps)
            };
            say(trf("data", "%1 of %2 · %3…", &[&step.0.to_string(), &step.1.to_string(), &family_name(f)]));
            match f {
                "rates" => rates().await,
                "macro" => macro_pass().await,
                "calendar" => calendar().await,
                "prices" => prices().await,
                "forecasts" => forecasts().await,
                _ => positioning().await,
            }
            // a family whose source was not ready (wait timed out) is not marked done: the next pass tries again
            if !st().lock().incomplete {
                let now = iso_now();
                if !deep_done(f) {
                    store().set_meta(&format!("deep.{f}"), &now).await;
                }
                store().set_meta(&format!("last.{f}"), &now).await;
            }
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
        st().lock().running = false;
        schedule_next();
        dw_core::events::emit("macrodata", serde_json::json!({ "kind": "finished" }));
    });
}

/// After the first import (started from the Macro data page), the facts are kept up to date from every launch; a
/// calendar actual is a fact the moment it arrives.
pub fn on_launch() {
    tokio::spawn(async {
        tokio::time::sleep(std::time::Duration::from_secs(20)).await;
        if tokio::task::spawn_blocking(|| deep_done("rates")).await.unwrap_or(false) {
            start();
        }
    });
    tokio::spawn(async {
        let mut rx = dw_core::events::subscribe();
        loop {
            match rx.recv().await {
                Ok(ev) if ev.topic == "calendar.actual" => {
                    let Some(key) = ev.payload.get("key").and_then(|k| k.as_str()) else { continue };
                    let Some(e) = dw_news::calendar::find_event(key) else { continue };
                    if !e.actual.num() {
                        continue;
                    }
                    let src = if e.actual_source.is_empty() { "unknown".to_string() } else { e.actual_source.clone() };
                    let d = cal_actual_def(&e, &src);
                    let mut o = Obs::new(&d.key);
                    o.period = Some(e.time.timestamp_millis());
                    o.at = Some(e.actual_at.unwrap_or(e.time).timestamp_millis());
                    o.value = e.actual.v;
                    o.note = e.actual_detail.chars().take(200).collect();
                    store().add_detached(vec![d], vec![o]);
                }
                Ok(_) => {}
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(_) => break,
            }
        }
    });
}

// ------------------------------------------------------------------------------------------------ helpers
fn day(d: NaiveDate) -> i64 {
    day_ms(d)
}
fn day_opt(d: Option<NaiveDate>) -> Option<i64> {
    d.map(day_ms)
}
/// One chain = one source: another source's figure goes to that source's own chain, never in as a revision.
pub fn slug(s: &str) -> String {
    static RUNS: OnceLock<Regex> = OnceLock::new();
    let o = RUNS.get_or_init(|| Regex::new("[^a-z0-9]+").unwrap()).replace_all(&s.to_lowercase(), "-").into_owned();
    let o = o.trim_matches('-').to_string();
    if o.is_empty() {
        "unknown".into()
    } else {
        o
    }
}
async fn wait_until(ready: impl Fn() -> bool, ms: u64) {
    let t0 = std::time::Instant::now();
    while !ready() && t0.elapsed().as_millis() < ms as u128 {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
}
fn mark_incomplete() {
    st().lock().incomplete = true;
}

/// Fixed English names and keys of the macro indicators (chain keys never depend on the interface language; the page
/// translates the names, context "data").
fn ind_name(i: dw_economy::store::Ind) -> (&'static str, &'static str) {
    use dw_economy::store::Ind::*;
    match i {
        PolicyRate => ("policy-rate", "Policy rate"),
        GdpQoq => ("gdp-qoq", "GDP growth q/q"),
        GdpYoy => ("gdp-yoy", "GDP growth y/y"),
        Inflation => ("inflation", "Inflation (CPI y/y)"),
        Unemployment => ("unemployment", "Unemployment rate"),
        BusinessConf => ("business-confidence", "Business confidence (OECD)"),
        ConsumerConf => ("consumer-confidence", "Consumer confidence (OECD)"),
        Yield10y => ("yield-10y", "10-year government bond yield"),
        Rate3m => ("rate-3m", "3-month interbank rate"),
        GdpUsd => ("gdp-usd", "GDP (current US$)"),
        GdpPerCapita => ("gdp-per-capita", "GDP per capita (US$)"),
        Population => ("population", "Population"),
        RealGrowth => ("real-growth", "Real GDP growth (annual)"),
        InflationAnnual => ("inflation-annual", "Inflation (annual average)"),
        UnemploymentAnnual => ("unemployment-annual", "Unemployment (ILO, annual)"),
        CurrentAccount => ("current-account", "Current account (% of GDP)"),
        GovDebt => ("gov-debt", "Government debt (% of GDP)"),
        FxReserves => ("fx-reserves", "FX reserves (US$)"),
        CoreInflation => ("core-inflation", "Core inflation (y/y)"),
        RetailSalesYoy => ("retail-sales", "Retail sales volume (y/y)"),
    }
}

fn rate_key(bis: &str) -> String {
    format!("rate:{}", bis.to_lowercase())
}
/// the economy owning a BIS area: the euro members share the ECB's
fn economy_of_bis(bis: &str) -> Option<&'static dw_economy::registry::Economy> {
    let mut best: Option<&'static dw_economy::registry::Economy> = None;
    for e in dw_economy::registry::economies() {
        if e.bis != bis {
            continue;
        }
        if best.is_none() || e.iso2 == "ez" {
            best = Some(e);
        }
    }
    best
}
fn rate_def(e: &dw_economy::registry::Economy) -> ChainDef {
    let mut d = ChainDef::new();
    d.key = rate_key(e.bis);
    d.family = "rates".into();
    d.subject = if e.bank_name.is_empty() {
        e.name.to_string()
    } else if e.bis == "XM" {
        e.bank_name.to_string()
    } else {
        format!("{} ({})", e.bank_name, e.name)
    };
    d.indicator = "Policy rate".into();
    d.kind = "actual".into();
    d.unit = "%".into();
    d.freq = "E".into();
    d.mode = "changes".into();
    d.source = "BIS WS_CBPOL".into();
    d
}
/// a calendar actual, in the chain of the source that gave it ("Myfxbook", "investingLive headline", …)
fn cal_actual_def(e: &dw_news::calendar::Event, source: &str) -> ChainDef {
    let mut d = ChainDef::new();
    d.key = format!("cal:{}:actual:{}", e.series_key, slug(source));
    d.family = "calendar".into();
    d.subject = e.currency.clone();
    d.indicator = e.title.clone();
    d.kind = "actual".into();
    d.unit = if e.actual.has() { e.actual.suffix.clone() } else { e.forecast.suffix.clone() };
    d.freq = "E".into();
    d.source = source.to_string();
    d
}

// ------------------------------------------------------------------------------------------------ rates
async fn rates() {
    dw_economy::store::ensure_loaded(true);
    dw_economy::banks::ensure_loaded();
    let ready = || {
        let s = dw_economy::store::status(true);
        s.datasets_loaded > 0 && !s.loading
    };
    wait_until(ready, 240_000).await;
    if !ready() {
        mark_incomplete(); // timed out: what is there is still stored
    }
    let repair = store().meta("repair.bisfeed") != "1";
    let (defs, obs, bis_points) = dw_economy::store::with(true, |deep| {
        let mut defs: Vec<ChainDef> = vec![];
        let mut obs: Vec<Obs> = vec![];
        let mut seen: HashSet<&str> = HashSet::new();
        let mut bis_points: HashMap<String, HashMap<i64, f64>> = HashMap::new();
        for e in dw_economy::registry::economies() {
            if e.bis.is_empty() || seen.contains(e.bis) {
                continue;
            }
            let Some(owner) = economy_of_bis(e.bis) else { continue };
            // raw BIS months: series() would add the central-bank feed's current value as this month's BIS figure
            let s = deep.raw_series(owner.iso2, dw_economy::store::Ind::PolicyRate);
            if !s.ok() {
                continue;
            }
            seen.insert(e.bis);
            let d = rate_def(owner);
            for p in &s.pts {
                let mut o = Obs::new(&d.key);
                o.period = Some(day(p.date));
                o.value = p.value;
                o.note = format!("BIS {}", s.dataset);
                obs.push(o);
                if repair {
                    bis_points.entry(d.key.clone()).or_default().insert(day(p.date), p.value);
                }
            }
            defs.push(d);
        }
        (defs, obs, bis_points)
    });
    let (mut defs, mut obs) = (defs, obs);
    let mut seen: HashSet<String> = defs.iter().map(|d| d.key.clone()).collect();
    if repair && !bis_points.is_empty() {
        store().repair_bis_chains(bis_points).await; // before this pass's add()
    }
    // the followed banks: today's official rate, decisions, market-implied path
    for b in dw_economy::banks::banks() {
        let e = dw_economy::registry::economies().iter().find(|x| x.iso2 == b.iso2.to_lowercase() || (b.id == "ECB" && x.iso2 == "ez"));
        let Some(e) = e else { continue };
        if e.bis.is_empty() {
            continue;
        }
        let Some(owner) = economy_of_bis(e.bis) else { continue };
        let rd = rate_def(owner);
        if !seen.contains(&rd.key) {
            defs.push(rd.clone());
            seen.insert(rd.key.clone());
        }
        if b.rate.is_finite() && b.rate_as_of.is_some() && !b.rate_source_en.is_empty() {
            // the feed it was read from: its own chain
            let mut cb = rd.clone();
            cb.key = format!("{}:{}", rd.key, slug(&b.rate_source_en));
            cb.source = b.rate_source_en.clone();
            let mut o = Obs::new(&cb.key);
            o.period = day_opt(b.rate_as_of);
            o.value = b.rate;
            o.text = b.rate_text.clone();
            o.at = b.rate_fetched.map(|t| t.timestamp_millis());
            o.note = b.rate_source_en.clone();
            defs.push(cb);
            obs.push(o);
        }
        // decisions: read from the bank's statements, or inferred by Deepwater from the rate series: two chains
        let mut dd = ChainDef::new();
        dd.key = format!("decision:{}", b.id.to_lowercase());
        dd.family = "rates".into();
        dd.subject = b.name.clone();
        dd.indicator = "Decisions".into();
        dd.kind = "actual".into();
        dd.freq = "E".into();
        dd.source = format!("{} statements", b.name);
        let mut di = dd.clone();
        di.key += ":inferred";
        di.source = "Deepwater, inferred from the policy-rate series".into();
        let any_statement = b.decisions.iter().any(|d| !d.inferred);
        let any_inferred = b.decisions.iter().any(|d| d.inferred);
        for dec in &b.decisions {
            let mut o = Obs::new(if dec.inferred { &di.key } else { &dd.key });
            o.period = day_opt(dec.date);
            // English whatever the interface language: a fact's text must not change with the language
            let base = if dec.text_en.is_empty() { dec.text.clone() } else { dec.text_en.clone() };
            o.text = if dec.vote.is_empty() { base } else { format!("{base} (vote {})", dec.vote) };
            o.note = dec.url.clone();
            obs.push(o);
        }
        if any_statement {
            defs.push(dd);
        }
        if any_inferred {
            defs.push(di);
        }
        if b.priced && !b.path.is_empty() && !b.pricing_source_en.is_empty() {
            let mut id = ChainDef::new();
            id.key = format!("implied:{}", b.id.to_lowercase());
            id.family = "rates".into();
            id.subject = b.name.clone();
            id.indicator = "Policy rate".into();
            id.kind = "implied".into();
            id.unit = "%".into();
            id.freq = "E".into();
            id.target_chain = rd.key.clone();
            id.source = b.pricing_source_en.clone(); // English and without a date: the same source keeps the same chain
            // another way of pricing would be another source: its own chain
            let key = id.key.clone();
            if let Some(c) = tokio::task::spawn_blocking(move || store().chain(&key)).await.ok().flatten() {
                if c.id != 0 && !c.def.source.is_empty() && c.def.source != id.source {
                    id.key = format!("{}:{}", id.key, slug(&id.source));
                }
            }
            // each pricing is an observation of its own, to the hour: the market moving during a day is not a revision
            let made = b.priced_at.unwrap_or_else(Utc::now);
            let made = made.date_naive().and_hms_opt(made.hour(), 0, 0).unwrap().and_utc().timestamp_millis();
            for pt in &b.path {
                if !pt.rate.is_finite() {
                    continue;
                }
                let mut o = Obs::new(&id.key);
                o.period = Some(made);
                o.target = Some(day(pt.meeting.decision));
                o.value = pt.rate;
                o.at = b.priced_at.map(|t| t.timestamp_millis());
                o.note = format!("implied change {:.1} bp at this meeting", pt.bp);
                obs.push(o);
            }
            defs.push(id);
        }
    }
    store().add(defs, obs).await;
}

// ------------------------------------------------------------------------------------------------ macro
async fn macro_pass() {
    dw_economy::store::ensure_loaded(true);
    let ready = || {
        let s = dw_economy::store::status(true);
        s.datasets_loaded > 0 && !s.loading
    };
    wait_until(ready, 300_000).await;
    if !ready() {
        mark_incomplete();
    }
    let source_of: HashMap<String, String> = tokio::task::spawn_blocking(|| {
        store().chains().into_iter().filter(|c| c.def.family == "macro").map(|c| (c.def.key, c.def.source)).collect()
    })
    .await
    .unwrap_or_default();
    let (defs, obs) = dw_economy::store::with(true, |st| {
        let mut defs: Vec<ChainDef> = vec![];
        let mut obs: Vec<Obs> = vec![];
        for e in dw_economy::registry::economies() {
            for ind in dw_economy::store::ALL_IND {
                if ind == dw_economy::store::Ind::PolicyRate {
                    continue; // in the rates family
                }
                let s = st.series(e.iso2, ind);
                if !s.ok() {
                    continue;
                }
                let inf = dw_economy::store::info(ind);
                let (k, name) = ind_name(ind);
                let mut d = ChainDef::new();
                d.key = format!("macro:{}:{}", e.iso2, k);
                d.family = "macro".into();
                d.subject = e.name.to_string();
                d.indicator = name.into();
                d.kind = "actual".into();
                d.unit = inf.unit.to_string();
                d.freq = s.freq.to_string();
                d.source = format!("{} {}", s.source, s.dataset);
                // the store may switch an indicator to a fresher publisher: that series starts its own chain
                if let Some(src) = source_of.get(&d.key) {
                    if *src != d.source {
                        d.key = format!("{}:{}", d.key, slug(&d.source));
                    }
                }
                for p in &s.pts {
                    let mut o = Obs::new(&d.key);
                    o.period = Some(day(p.date));
                    o.value = p.value;
                    obs.push(o);
                }
                defs.push(d);
            }
        }
        (defs, obs)
    });
    store().add(defs, obs).await;
}

// ------------------------------------------------------------------------------------------------ calendar
async fn calendar() {
    use dw_news::calendar as cal;
    let mut weeks = tokio::task::spawn_blocking(cal::recorded_weeks).await.unwrap_or_default();
    let cur = cal::current_week();
    if !weeks.contains(&cur) {
        weeks.push(cur);
    }
    for w in &weeks {
        if !cal::has_data(*w) {
            let w = *w;
            tokio::spawn(async move { cal::load(w).await });
        }
    }
    let wk = weeks.clone();
    wait_until(move || wk.iter().all(|w| cal::has_data(*w)), 8000).await;
    let (defs, obs) = tokio::task::spawn_blocking(move || {
        let mut by_series: BTreeMap<String, Vec<cal::Event>> = BTreeMap::new();
        for w in &weeks {
            for e in cal::events_of(*w) {
                if !e.is_speech() && e.impact != cal::Impact::Holiday {
                    by_series.entry(e.series_key.clone()).or_default().push(e);
                }
            }
        }
        let mut defs: Vec<ChainDef> = vec![];
        let mut obs: Vec<Obs> = vec![];
        for (series, mut list) in by_series {
            list.sort_by_key(|e| e.time);
            let f = &list[0];
            // ForexFactory: its consensus, and the actuals it states as "previous" of the next release
            let mut ff = cal_actual_def(f, "ForexFactory");
            ff.source = "ForexFactory (\"previous\" of the next release)".into();
            let mut k = ff.clone();
            k.key = format!("cal:{series}:consensus");
            k.kind = "consensus".into();
            k.source = "ForexFactory consensus".into();
            k.target_chain = ff.key.clone();
            let mut actual_chains: Vec<(String, ChainDef)> = vec![]; // one per source of actuals
            let (mut any_forecast, mut any_previous) = (false, false);
            for i in 0..list.len() {
                let e = &list[i];
                if e.forecast.num() {
                    any_forecast = true;
                }
                if e.actual.num() {
                    let src = if e.actual_source.is_empty() { "unknown".to_string() } else { e.actual_source.clone() };
                    if !actual_chains.iter().any(|(s, _)| *s == src) {
                        actual_chains.push((src.clone(), cal_actual_def(f, &src)));
                    }
                    let key = actual_chains.iter().find(|(s, _)| *s == src).unwrap().1.key.clone();
                    let mut o = Obs::new(&key);
                    o.period = Some(e.time.timestamp_millis());
                    o.at = Some(e.actual_at.unwrap_or(e.time).timestamp_millis());
                    o.value = e.actual.v;
                    o.note = e.actual_detail.chars().take(200).collect();
                    obs.push(o);
                }
                if e.forecast.num() {
                    let mut o = Obs::new(&k.key);
                    o.period = Some(e.time.timestamp_millis());
                    o.target = Some(e.time.timestamp_millis());
                    o.value = e.forecast.v;
                    o.note = e.forecast_source.clone();
                    obs.push(o);
                }
                if i > 0 && e.previous.num() {
                    let mut o = Obs::new(&ff.key);
                    o.period = Some(list[i - 1].time.timestamp_millis());
                    o.at = Some(e.time.timestamp_millis());
                    o.value = e.previous.v;
                    o.note = format!("value given as \"previous\" by the {} release", e.time.format("%Y-%m-%d"));
                    obs.push(o);
                    any_previous = true;
                }
            }
            for (_, d) in actual_chains {
                defs.push(d);
            }
            if any_previous {
                defs.push(ff);
            }
            if any_forecast {
                defs.push(k);
            }
        }
        (defs, obs)
    })
    .await
    .unwrap_or_default();
    store().add(defs, obs).await;
}

// ------------------------------------------------------------------------------------------------ prices
async fn prices() {
    let list = dw_market::instruments::instruments();
    // last day already stored per instrument (its close chain): only what follows it is fetched again
    let last_day: HashMap<String, NaiveDate> = if tokio::task::spawn_blocking(|| deep_done("prices")).await.unwrap_or(false) {
        tokio::task::spawn_blocking(|| {
            store()
                .chains()
                .into_iter()
                .filter(|c| c.def.family == "prices" && c.def.key.ends_with(":close") && c.last > 0)
                .map(|c| (c.def.key.split(':').nth(1).unwrap_or("").to_string(), super::store::from_ms(c.last).date_naive()))
                .collect()
        })
        .await
        .unwrap_or_default()
    } else {
        HashMap::new()
    };
    let (step, steps) = {
        let s = st().lock();
        (s.step, s.steps)
    };
    for (idx, ins) in list.iter().enumerate() {
        // daily bars by date range; 1928 covers the oldest indices. Later passes: from a week before the last stored
        // day (the latest days settle), at midnight UTC so the request is the same all day (the HTTP cache answers)
        let known = last_day.get(ins.symbol).copied();
        let from_day = known.map(|d| d - Duration::days(7)).unwrap_or_else(|| NaiveDate::from_ymd_opt(1928, 1, 1).unwrap());
        let from = day(from_day) / 1000;
        say(trf(
            "data",
            "%1 of %2 · %3 · %4 (%5 / %6)",
            &[&step.to_string(), &steps.to_string(), &family_name("prices"), ins.name, &(idx + 1).to_string(), &list.len().to_string()],
        ));
        let s = dw_market::candles::candles_between(ins.symbol, "1d", from, Utc::now().timestamp()).await;
        if !s.ok() {
            continue;
        }
        let fields = ["open", "high", "low", "close"];
        let names = ["Open", "High", "Low", "Close"];
        let mut defs: Vec<ChainDef> = vec![];
        for f in 0..4 {
            let mut d = ChainDef::new();
            d.key = format!("px:{}:{}", ins.symbol, fields[f]);
            d.family = "prices".into();
            d.subject = ins.name.into();
            d.indicator = names[f].into();
            d.kind = "price".into();
            d.unit = ins.quote.into();
            d.freq = "D".into();
            d.source = "Yahoo Finance daily bars".into();
            defs.push(d);
        }
        let today = Utc::now().date_naive();
        // the bar's trading day: Yahoo stamps the session open; sessions opening after 20:00 UTC (FX, futures) belong to
        // the next day. One bar per day (the last one), never today's unfinished bar.
        let mut by_day: BTreeMap<NaiveDate, dw_market::candles::Bar> = BTreeMap::new();
        let mut flat_days: HashSet<NaiveDate> = HashSet::new();
        for b in &s.bars {
            let t = DateTime::from_timestamp(b.t, 0).unwrap_or_default();
            let d = if t.hour() >= 20 { t.date_naive() + Duration::days(1) } else { t.date_naive() };
            if d >= today {
                continue;
            }
            // Yahoo turns a futures' past days into flat settlement bars: their close is the settlement, a real figure;
            // their open, high and low are only copies of it
            let flat = b.o == b.h && b.h == b.l && b.l == b.c && !(b.v > 0.0);
            by_day.insert(d, *b);
            if flat {
                flat_days.insert(d);
            } else {
                flat_days.remove(&d);
            }
        }
        let mut obs: Vec<Obs> = vec![];
        for (d, b) in &by_day {
            let v = [b.o, b.h, b.l, b.c];
            for f in 0..4 {
                if !v[f].is_finite() {
                    continue;
                }
                if flat_days.contains(d) && f != 3 {
                    continue; // close only
                }
                let mut o = Obs::new(&defs[f].key);
                o.period = Some(day(*d));
                o.value = v[f];
                if f == 0 {
                    o.at = Some(b.t * 1000);
                }
                obs.push(o);
            }
        }
        store().add(defs, obs).await;
    }
}

// ------------------------------------------------------------------------------------------------ forecasts
async fn forecasts() {
    use dw_positioning::banks::forecasts as fc;
    if !fc::loaded() {
        tokio::spawn(fc::refresh());
    }
    wait_until(fc::loaded, 30_000).await;
    if !fc::loaded() {
        mark_incomplete(); // timed out: the pass is asked again
    }
    let mut defs: Vec<ChainDef> = vec![];
    let mut obs: Vec<Obs> = vec![];
    let mut made: HashSet<String> = HashSet::new();
    for x in fc::forecasts("") {
        let Some(m) = fc::market(&x.market_id) else { continue };
        if !x.quarter.valid() || !x.value.is_finite() {
            continue;
        }
        let key = format!("fc:{}:{}", x.bank_id, x.market_id);
        if !made.contains(&key) {
            let mut d = ChainDef::new();
            d.key = key.clone();
            d.family = "forecasts".into();
            d.subject = m.display.clone();
            d.indicator = "Quarter-end forecast".into();
            d.kind = "forecast".into();
            d.unit = m.unit.clone();
            d.freq = "Q".into();
            d.source = dw_positioning::banks::registry::bank(&x.bank_id).map(|b| b.name.to_string()).unwrap_or_else(|| x.bank_id.clone());
            if let Some(ins) = dw_market::instruments::find(&m.spot) {
                d.target_chain = format!("px:{}:close", ins.symbol);
            }
            defs.push(d);
            made.insert(key.clone());
        }
        let mut o = Obs::new(&key);
        o.period = Some(day(x.revised.unwrap_or_else(|| chrono::Local::now().date_naive())));
        o.target = day_opt(x.quarter.end());
        o.value = x.value;
        o.note = if x.average { "quarterly average".into() } else { "end of quarter".into() };
        obs.push(o);
    }
    store().add(defs, obs).await;
}

// ------------------------------------------------------------------------------------------------ positioning
async fn positioning() {
    use dw_positioning::{cot, retail, risk};
    // retail sentiment recordings and the risk index first (already in memory or quick), then the COT markets one by one
    {
        let mut defs: Vec<ChainDef> = vec![];
        let mut obs: Vec<Obs> = vec![];
        let mut made: HashSet<String> = HashSet::new();
        let from = Utc::now() - Duration::days(60);
        let mut snaps = tokio::task::spawn_blocking(move || retail::read_recordings(&dw_core::paths::data("positioning/myfxbook"), from)).await.unwrap_or_default();
        let v = retail::view();
        if v.time.is_some() && !v.symbols.is_empty() {
            snaps.push(retail::Snapshot { time: v.time, symbols: v.symbols.iter().map(|x| x.s.clone()).collect() });
        }
        for s in &snaps {
            let Some(t) = s.time else { continue };
            for x in &s.symbols {
                let key = format!("retail:{}:long", x.name);
                if !made.contains(&key) {
                    let mut d = ChainDef::new();
                    d.key = key.clone();
                    d.family = "positioning".into();
                    d.subject = x.display();
                    d.indicator = "Retail traders long".into();
                    d.kind = "actual".into();
                    d.unit = "%".into();
                    d.freq = "E".into();
                    d.source = "Myfxbook community outlook".into();
                    defs.push(d);
                    made.insert(key.clone());
                }
                let mut o = Obs::new(&key);
                o.period = Some(t.timestamp_millis());
                o.at = Some(t.timestamp_millis());
                o.value = x.long_pct.unwrap_or(f64::NAN);
                obs.push(o);
            }
        }
        let rd = match risk::current() {
            Some(r) => Some(r),
            None => Some(risk::load(3600).await),
        };
        if let Some(rd) = rd.filter(|r| !r.dates.is_empty()) {
            let mut d = ChainDef::new();
            d.key = "risk:composite".into();
            d.family = "positioning".into();
            d.subject = "Risk sentiment".into();
            d.indicator = "Composite (0-100)".into();
            d.kind = "actual".into();
            d.unit = "index".into();
            d.freq = "D".into();
            d.source = "Computed by Deepwater (Yahoo inputs)".into();
            for (i, dt) in rd.dates.iter().enumerate() {
                if let Some(Some(v)) = rd.composite.get(i) {
                    if v.is_finite() {
                        let mut o = Obs::new(&d.key);
                        o.period = Some(day(*dt));
                        o.value = *v;
                        obs.push(o);
                    }
                }
            }
            defs.push(d);
        }
        if !obs.is_empty() {
            store().add(defs, obs).await;
        }
    }
    let deep = !tokio::task::spawn_blocking(|| deep_done("positioning")).await.unwrap_or(false);
    let (step, steps) = {
        let s = st().lock();
        (s.step, s.steps)
    };
    for (idx, mk) in cot::MARKETS.iter().enumerate() {
        say(trf(
            "data",
            "%1 of %2 · %3 · COT %4 (%5 / %6)",
            &[&step.to_string(), &steps.to_string(), &family_name("positioning"), mk.short_name, &(idx + 1).to_string(), &cot::MARKETS.len().to_string()],
        ));
        let h = cot::history(mk.id, deep).await;
        if !h.ok() {
            continue;
        }
        let mut defs: Vec<ChainDef> = vec![];
        let mut obs: Vec<Obs> = vec![];
        let def = |defs: &mut Vec<ChainDef>, key: String, indicator: String| -> String {
            let mut d = ChainDef::new();
            d.key = key.clone();
            d.family = "positioning".into();
            d.subject = format!("COT {}", mk.short_name);
            d.indicator = indicator;
            d.kind = "actual".into();
            d.unit = "contracts".into();
            d.freq = "W".into();
            d.source = format!("CFTC Commitments of Traders ({})", mk.contract);
            defs.push(d);
            key
        };
        let oi = def(&mut defs, format!("cot:{}:oi", mk.id.to_lowercase()), "Open interest".into());
        let mut keys: HashMap<String, String> = HashMap::new();
        let second = if h.second_name == "TFF" { "TFF" } else { "Disaggregated" };
        for w in &h.weeks {
            let mut o = Obs::new(&oi);
            o.period = Some(day(w.date));
            o.value = w.oi.unwrap_or(f64::NAN);
            obs.push(o);
            for (cats, report) in [(&w.legacy, "Legacy"), (&w.second, second)] {
                for c in cats.iter() {
                    if c.name.contains("Total") {
                        continue;
                    }
                    let id = format!("{report}:{}", c.name);
                    if !keys.contains_key(&id) {
                        let k = def(
                            &mut defs,
                            format!("cot:{}:{}:{}:net", mk.id.to_lowercase(), report.to_lowercase(), c.name.to_lowercase().replace(' ', "-")),
                            format!("{} net ({report})", c.name),
                        );
                        keys.insert(id.clone(), k);
                    }
                    let mut o = Obs::new(&keys[&id]);
                    o.period = Some(day(w.date));
                    o.value = c.net().unwrap_or(f64::NAN);
                    obs.push(o);
                }
            }
        }
        store().add(defs, obs).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slugs() {
        assert_eq!(slug("ForexFactory (\"previous\" of the next release)"), "forexfactory-previous-of-the-next-release");
        assert_eq!(slug("BLS official series"), "bls-official-series");
        assert_eq!(slug("--"), "unknown");
    }
}
