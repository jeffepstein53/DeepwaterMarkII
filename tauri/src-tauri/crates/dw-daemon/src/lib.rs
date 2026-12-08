//! The background daemon: data kept fresh while Deepwater is closed, so the app opens on up-to-date data at once.
//!
//! Desktop (`Deepwater --daemon`, [`run_desktop`]; started at login by the OS, service.rs): the app's own executable
//! with no window and the data domains only ([`registry`]: the calendar and its actuals, the wire, the news feed, the
//! central banks, risk sentiment, macro data; no AI, ML, charts, AIS), and the news feed prepared ahead of its page: its
//! stories' images and, when it is read in French, their translations (dw-news preload.rs). It writes the same files and HTTP disk cache the
//! app reads, so whatever it fetched is shown at once. Each service keeps its own idle pace (the calendar's actuals
//! just after each release, the wire's feeds every 10–30 min…); between them the process sleeps.
//! It runs only while the app is closed: it ends within a second of the app taking its instance lock, and the app
//! starts it again as it quits (two processes never write the same files). Settings are read-only in it.
//!
//! Phones: no process may stay. iOS grants the app short background runs (BGAppRefreshTask), Android runs a
//! WorkManager job in a process of its own (`:refresh`); each run is one [`refresh_pass`] within the time granted.
//!
//! Setting `data.daemon` (on by default, Options › Data). Files: `<data>/daemon.lock` (one daemon per data folder),
//! `<data>/daemon-status.json` (its last runs, for Options › Data), `<cache>/daemon/daemon.log` (its log, < 512 KB).
pub mod service;
pub mod status;

use dw_core::{rpc, settings, Registry};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

pub const SETTING: &str = "data.daemon";

/// Whether the user wants it (Options › Data; on by default).
pub fn enabled() -> bool {
    settings::bool(SETTING, true)
}

/// The data domains: what the daemon runs (their start hooks start their own background services). The app's registry
/// is these plus the others (crates/dw-registry).
pub fn add_data(r: &mut Registry) {
    dw_core::register(r);
    dw_market::register(r);
    dw_news::register(r);
    dw_economy::register(r);
    dw_positioning::register(r);
}
pub fn registry() -> Registry {
    let mut r = Registry::new();
    add_data(&mut r);
    r
}

/// Whether the app is open on this data folder (it holds the instance lock). Never keeps the lock: taken, it is
/// released at once (an app starting meanwhile waits up to 1.5 s for it).
pub fn app_running() -> bool {
    let Ok(f) = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dw_core::paths::instance_lock()) else {
        return false;
    };
    match f.try_lock() {
        Ok(()) => {
            let _ = f.unlock();
            false
        }
        Err(std::fs::TryLockError::WouldBlock) => true,
        Err(_) => false, // a file system without locks: nothing to tell
    }
}

// ------------------------------------------------------------------------------------------------ the jobs
/// What the daemon asks for on top of the domains' own services, and how often (seconds). Each is an RPC method of
/// the data domains, so the app and the daemon fetch the same way (same caches, same paces, same sources' switches).
struct Job {
    name: &'static str,
    method: &'static str,
    /// its arguments, given the time it has
    args: fn(Duration) -> Value,
    every: u64,
    /// the longest it may take on the desktop (seconds)
    limit: u64,
}
const JOBS: &[Job] = &[
    // the banks' loader follows each series' own pace inside (15–60 min while no page shows them)
    Job { name: "banks", method: "centralbanks.ensure", args: |_| Value::Null, every: 60, limit: 120 },
    Job { name: "risk", method: "risk.index", args: |_| json!({ "ttl": 1800 }), every: 30 * 60, limit: 120 },
    // the feed, then the images of its stories and their translations (News › News Feed opens on them at once)
    Job { name: "feed", method: "feed.preload", args: |b| json!({ "budget": b.as_secs().saturating_sub(5) }), every: 15 * 60, limit: 600 },
    Job { name: "macro", method: "macro.ensure", args: |_| json!({ "deep": false }), every: 60 * 60, limit: 120 },
    // the monetary bias records each bank's implied path once a day (its repricing over a week and a month)
    Job { name: "bias", method: "bias.monetary", args: |_| Value::Null, every: 60 * 60, limit: 120 },
];

async fn run_job(j: &Job, budget: Duration) -> bool {
    let t = Instant::now();
    let budget = budget.min(Duration::from_secs(j.limit));
    let ok = matches!(tokio::time::timeout(budget, rpc::call(j.method, (j.args)(budget))).await, Ok(Ok(_)));
    status::job(j.name, ok, t.elapsed());
    if !ok {
        log::info!("[daemon] {} did not complete ({} ms)", j.name, t.elapsed().as_millis());
    }
    ok
}

/// One pass over everything, within `budget` (a phone's background run): the calendar's week and actuals, the wire's
/// feeds, then the jobs, all at once. The registry must be installed (the app's or [`registry`]'s).
pub async fn refresh_pass(budget: Duration) -> bool {
    let t = Instant::now();
    let deadline = t + budget;
    let cal = async {
        let ok = tokio::time::timeout(budget, rpc::call("calendar.refresh", Value::Null)).await.map(|r| r.is_ok()).unwrap_or(false);
        status::job("calendar", ok, t.elapsed());
        ok
    };
    let wire = async {
        dw_news::wire::refresh_now();
        // the feeds' requests were spawned: wait for them, within the budget
        while dw_news::wire::busy() && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        let ok = !dw_news::wire::busy();
        status::job("wire", ok, t.elapsed());
        ok
    };
    let jobs = futures::future::join_all(JOBS.iter().map(|j| run_job(j, budget)));
    let (a, b, c) = tokio::join!(cal, wire, jobs);
    let ok = a && b && c.iter().all(|x| *x);
    status::pass(ok, t.elapsed());
    log::info!("[daemon] pass {} in {} ms", if ok { "complete" } else { "partial" }, t.elapsed().as_millis());
    ok
}

/// A phone's background run (iOS: inside the app's own process, launched or woken for it): waits for the app's
/// registry (its launch may still be installing it), then one [`refresh_pass`]; nothing when turned off.
pub async fn mobile_pass(budget: Duration) -> bool {
    let t = Instant::now();
    while !rpc::installed() {
        if t.elapsed() > Duration::from_secs(10) {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    if !enabled() {
        return true;
    }
    refresh_pass(budget.saturating_sub(t.elapsed())).await
}

// ------------------------------------------------------------------------------------------------ desktop
fn init_log() {
    let dir = dw_core::paths::cache("daemon");
    let file = dir.join("daemon.log");
    // kept small: the previous log set aside once over 512 KB
    if std::fs::metadata(&file).map(|m| m.len() > 512 * 1024).unwrap_or(false) {
        let _ = std::fs::rename(&file, dir.join("daemon.log.1"));
    }
    let target = std::fs::OpenOptions::new().create(true).append(true).open(&file).ok();
    let mut b = env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info,reqwest=warn,hyper=warn,hyper_util=warn"));
    b.format_timestamp_secs();
    if let Some(f) = target {
        b.target(env_logger::Target::Pipe(Box::new(f)));
    }
    let _ = b.try_init();
}

/// `Deepwater --daemon`: runs until the app opens (or the user turned it off); the process's exit code.
pub fn run_desktop() -> i32 {
    init_log();
    dw_core::lifecycle::set_daemon();
    settings::set_read_only();
    if !enabled() {
        log::info!("[daemon] turned off in Options › Data: not running");
        return 0;
    }
    if app_running() {
        // launched at login with the app, or by the OS while it is open: the app does the work
        log::info!("[daemon] Deepwater is open: not running");
        return 0;
    }
    // one daemon per data folder
    let Ok(lock) = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dw_core::paths::data("").join("daemon.lock")) else {
        return 1;
    };
    if let Err(std::fs::TryLockError::WouldBlock) = lock.try_lock() {
        log::info!("[daemon] already running");
        return 0;
    }
    // two workers are plenty for a few requests now and then (blocking work has its own threads, made on demand)
    let rt = match tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("dw-daemon").enable_all().build() {
        Ok(rt) => rt,
        Err(e) => {
            log::warn!("[daemon] no runtime: {e}");
            return 1;
        }
    };
    let reason = rt.block_on(async {
        rpc::install(registry());
        status::started();
        log::info!("[daemon] running (pid {})", std::process::id());
        let mut last: Vec<Option<Instant>> = vec![None; JOBS.len()];
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        // the system ending it (logout, shutdown, launchctl): stopped cleanly, its status written
        let stop = async {
            #[cfg(unix)]
            if let Ok(mut term) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
                tokio::select! {
                    _ = term.recv() => {}
                    _ = tokio::signal::ctrl_c() => {}
                }
                return;
            }
            let _ = tokio::signal::ctrl_c().await;
        };
        tokio::pin!(stop);
        loop {
            tokio::select! {
                _ = tick.tick() => {}
                _ = &mut stop => break "ended by the system",
            }
            if app_running() {
                break "Deepwater opened";
            }
            for (i, j) in JOBS.iter().enumerate() {
                if last[i].map(|t| t.elapsed() >= Duration::from_secs(j.every)).unwrap_or(true) {
                    last[i] = Some(Instant::now());
                    tokio::spawn(async move {
                        run_job(j, Duration::from_secs(j.limit)).await;
                    });
                }
            }
        }
    });
    status::stopped(reason);
    log::info!("[daemon] stopped: {reason}");
    drop(lock);
    dw_core::procs::quit();
    // not waiting for the services' tasks: whatever they write is written atomically, the app takes over now
    std::process::exit(0)
}

// ------------------------------------------------------------------------------------------------ the app's side
/// The app's methods (Options › Data): `daemon.status`, `daemon.setEnabled`.
pub fn register(r: &mut Registry) {
    r.method("daemon.status", |_: Value| async { Ok(state()) });
    r.method("daemon.setEnabled", |a: Value| async move {
        let on = a.get("on").and_then(|v| v.as_bool()).unwrap_or(true);
        settings::set_value(SETTING, Value::Bool(on));
        settings::flush();
        let r = tokio::task::spawn_blocking(move || service::sync(on)).await?;
        if let Err(e) = &r {
            log::warn!("[daemon] {e}");
        }
        Ok(state())
    });
}

/// For Options › Data: the setting, how the OS runs it here, the last run's report.
pub fn state() -> Value {
    json!({
        "enabled": enabled(),
        "mode": service::mode(),
        "installed": service::installed(),
        "status": status::read(),
    })
}
