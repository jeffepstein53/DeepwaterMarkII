//! The background daemon: data kept fresh while Deepwater is closed, so the app opens on up-to-date data at once.
//!
//! Desktop (`Deepwater --daemon`, [`run_desktop`]; started at login by the OS, service.rs): the app's own executable
//! with no window and the data domains only ([`registry`]: the calendar and its actuals, the wire, the news feed, the
//! central banks, risk sentiment, macro data; no AI, ML, charts, AIS), and the news feed prepared ahead of its page: its
//! stories' images and, when it is read in French, their translations (dw-news preload.rs). It writes the same files and HTTP disk cache the
//! app reads, so whatever it fetched is shown at once. Each service keeps its own idle pace (the calendar's actuals
//! just after each release, the wire's feeds every 10–30 min…); between them the process sleeps.
//! It works only while the app is closed: within a second of the app taking its instance lock it stops and waits, in
//! standby, for it to close (two processes never write the same files), then starts afresh ([`run_desktop`]). Settings are read-only in it.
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
    // the currency strength and the technical scan: their last results are what the app opens on (snapshots)
    dw_global::register(r);
    dw_market_tab::register(r);
    // Geo's stores (crop health, chokepoints' traffic, exports)
    dw_geo::register(r);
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
    /// its RPC calls (method, arguments), made in turn, given the time it has
    calls: fn(Duration) -> Vec<(&'static str, Value)>,
    every: u64,
    /// the longest it may take on the desktop (seconds)
    limit: u64,
    /// also in a phone's short background run (a long job would hold the shared Yahoo queue past its budget)
    phone: bool,
}
fn one(method: &'static str, args: Value) -> Vec<(&'static str, Value)> {
    vec![(method, args)]
}

/// The timeframe the Overview's currency strength shows (its setting, 1H by default), as fxStrength.load names it.
fn strength_tf() -> &'static str {
    match settings::string("global.overview.strengthTf", "1H").as_str() {
        "5m" => "M5",
        "15m" => "M15",
        "4H" => "H4",
        "D" => "D1",
        "W" => "W1",
        _ => "H1",
    }
}

/// Global › Session Recap's twelve series (ui/pages/global/session-recap/model.ts ASSETS: keep in step), asked the way
/// the page asks them (15-min bars over 60 days, cached 15 min), so it opens on them.
const RECAP: [&str; 12] = ["ES=F", "XAUUSD", "EURUSD", "BTCUSD", "NQ=F", "XAGUSD", "USDJPY", "ETHUSD", "YM=F", "WTI", "EURGBP", "NATGAS"];
fn recap(_: Duration) -> Vec<(&'static str, Value)> {
    RECAP.iter().map(|s| ("candles.get", json!({ "symbol": s, "interval": "15m", "range": "60d", "ttl": 900 }))).collect()
}

/// Positioning › COT's market (its settings; the dollar index by default): its reports and its price line.
fn cot(_: Duration) -> Vec<(&'static str, Value)> {
    let id = settings::string("positioning.cot.market", "USD");
    let fx = settings::string("positioning.cot.class", "fx") == "fx";
    vec![("cot.history", json!({ "id": id, "deep": false })), ("cot.price", json!({ "id": id, "index": fx }))]
}

/// Market › Seasonality's asset and years (its settings).
fn seasonality(_: Duration) -> Vec<(&'static str, Value)> {
    let years = settings::f64("market.seasonality.years", 20.0) as u64;
    one("seasonality.paths", json!({ "symbol": settings::string("market.seasonality.asset", "EURUSD"), "years": years }))
}

const JOBS: &[Job] = &[
    // the banks' loader follows each series' own pace inside (15–60 min while no page shows them)
    Job { name: "banks", calls: |_| one("centralbanks.ensure", Value::Null), every: 60, limit: 120, phone: true },
    // wait: computed now, not answered from the last one (its snapshot is what the app opens on)
    Job { name: "risk", calls: |_| one("risk.index", json!({ "ttl": 600, "wait": true })), every: 15 * 60, limit: 180, phone: true },
    Job { name: "strength", calls: |_| one("fxStrength.load", json!({ "timeframe": strength_tf(), "refresh": true, "wait": true })), every: 15 * 60, limit: 300, phone: true },
    // the 127 instruments of Market › Technical (and the Overview's heatmap, the trend bias), daily bars: about a minute
    Job { name: "technical", calls: |_| one("technical.run", Value::Null), every: 15 * 60, limit: 600, phone: false },
    Job { name: "calendar-week", calls: |_| one("calendar.week", json!({ "wait": true })), every: 15 * 60, limit: 120, phone: true },
    // the feed, then the images of its stories and their translations (News › News Feed opens on them at once)
    Job { name: "feed", calls: |b| one("feed.preload", json!({ "budget": b.as_secs().saturating_sub(5) })), every: 15 * 60, limit: 600, phone: true },
    // every 10 min: the page reads them from the cache up to 15 min old
    Job { name: "session-recap", calls: recap, every: 10 * 60, limit: 300, phone: false },
    // the banks' research notes, podcasts and forecasts (News › Bank Research, Positioning › Bank Positioning)
    Job { name: "research", calls: |_| vec![("research.refresh", Value::Null), ("banks.assets", Value::Null), ("forecasts.refresh", Value::Null)], every: 15 * 60, limit: 180, phone: true },
    Job { name: "cot", calls: cot, every: 30 * 60, limit: 180, phone: true },
    Job { name: "seasonality", calls: seasonality, every: 15 * 60, limit: 180, phone: false },
    // Myfxbook's retail outlook, recorded on disk (nothing when no session is connected)
    Job { name: "retail", calls: |_| one("retail.refresh", Value::Null), every: 30 * 60, limit: 120, phone: true },
    Job { name: "macro", calls: |_| one("macro.ensure", json!({ "deep": false })), every: 60 * 60, limit: 120, phone: true },
    // the monetary bias records each bank's implied path once a day (its repricing over a week and a month)
    Job { name: "bias", calls: |_| one("bias.monetary", Value::Null), every: 60 * 60, limit: 120, phone: true },
    // Geo: crop health of every site's region, the chokepoints' traffic, Russia's exports (each store refreshes itself
    // every 6–12 h: most passes ask nothing); Economy › Activity's NO2 (nothing without its key)
    Job { name: "geo", calls: |_| vec![("geo.crops", json!({ "regions": [] })), ("geo.history", json!({ "from": "" })), ("geo.exports", json!({ "from": "" }))], every: 60 * 60, limit: 900, phone: false },
    Job { name: "activity", calls: |_| one("activity.no2", json!({ "from": "" })), every: 60 * 60, limit: 600, phone: false },
    // the Rail Freight widget's sources, each asked once a day inside (most passes ask nothing; the STB's 8 MB workbook
    // once a week): the widget opens on fresh data
    Job { name: "rail", calls: |_| one("rail.freight", json!({ "wait": true })), every: 60 * 60, limit: 300, phone: false },
];

async fn run_job(j: &Job, budget: Duration) -> bool {
    let t = Instant::now();
    let budget = budget.min(Duration::from_secs(j.limit));
    // one after the other: two calls of a job often ask the same host (PortWatch refuses two queries at once)
    let calls = async {
        let mut all = true;
        for (m, a) in (j.calls)(budget) {
            if let Err(e) = rpc::call(m, a).await {
                log::info!("[daemon] {}: {m}: {e}", j.name);
                all = false;
            }
        }
        all
    };
    let ok = matches!(tokio::time::timeout(budget, calls).await, Ok(true));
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
    let jobs = futures::future::join_all(JOBS.iter().filter(|j| j.phone || !cfg!(any(target_os = "ios", target_os = "android"))).map(|j| run_job(j, budget)));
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

/// `Deepwater --daemon`: refreshes while the app is closed, waits while it is open (standby: no runtime, no data, one
/// blocked file lock), and so on until the user turns it off; the process's exit code.
///
/// It never ends on its own: an app opened, quit, force-quit or crashed, a sleep, an update all find it there.
/// - the app opens: it stops its work and starts afresh in standby (on Unix the same process re-executed: launchd keeps
///   it; elsewhere a new one), its memory given back;
/// - in standby it waits on the app's instance lock: the app gone, however it went, it starts afresh (this executable
///   again, so an update installed meanwhile runs, and the settings the app changed are read) and refreshes at once;
/// - a crash: launchd starts it again (KeepAlive on a failure; service.rs).
pub fn run_desktop() -> i32 {
    init_log();
    dw_core::lifecycle::set_daemon();
    settings::set_read_only();
    if !enabled() {
        log::info!("[daemon] turned off in Options › Data: not running");
        return 0;
    }
    // one daemon per data folder, in standby or at work
    let Ok(lock) = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dw_core::paths::data("").join("daemon.lock")) else {
        return 1;
    };
    if let Err(std::fs::TryLockError::WouldBlock) = lock.try_lock() {
        log::info!("[daemon] already running");
        return 0;
    }
    if app_running() {
        status::standby();
        log::info!("[daemon] Deepwater is open: waiting for it to close (pid {})", std::process::id());
        wait_for_app();
        log::info!("[daemon] Deepwater closed: starting afresh");
        drop(lock);
        respawn();
    }
    // two workers are plenty for a few requests now and then (blocking work has its own threads, made on demand)
    let rt = match tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("dw-daemon").enable_all().build() {
        Ok(rt) => rt,
        Err(e) => {
            log::warn!("[daemon] no runtime: {e}");
            return 1;
        }
    };
    let reason = rt.block_on(work());
    status::stopped(reason);
    log::info!("[daemon] stopped: {reason}");
    drop(lock);
    dw_core::procs::quit();
    if reason == OPENED {
        // not waiting for the services' tasks: whatever they write is written atomically, the app takes over now
        respawn();
    }
    std::process::exit(0)
}

const OPENED: &str = "Deepwater opened";

/// The refreshing, until the app opens or the system ends it: the reason.
async fn work() -> &'static str {
    rpc::install(registry());
    status::started();
    log::info!("[daemon] running (pid {})", std::process::id());
    // the wall clock, not Instant: Instant stands still while the Mac sleeps, so a job due every 15 min would wait 15
    // min more after a night's sleep; on the wall clock everything due runs within a second of the wake
    let mut last: Vec<Option<i64>> = vec![None; JOBS.len()];
    let running: &'static [std::sync::atomic::AtomicBool] = Box::leak((0..JOBS.len()).map(|_| std::sync::atomic::AtomicBool::new(false)).collect());
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut prev = chrono::Utc::now().timestamp();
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
            _ = &mut stop => return "ended by the system",
        }
        if app_running() {
            return OPENED;
        }
        let now = chrono::Utc::now().timestamp();
        if now - prev > 60 {
            log::info!("[daemon] awake after {} min: refreshing what is due", (now - prev) / 60);
        }
        prev = now;
        for (i, j) in JOBS.iter().enumerate() {
            // due: never ran, its time has come, or the clock went back
            let due = last[i].map(|t| now - t >= j.every as i64 || now < t).unwrap_or(true);
            if due && !running[i].swap(true, std::sync::atomic::Ordering::SeqCst) {
                last[i] = Some(now);
                let flag = &running[i];
                tokio::spawn(async move {
                    run_job(j, Duration::from_secs(j.limit)).await;
                    flag.store(false, std::sync::atomic::Ordering::SeqCst);
                });
            }
        }
    }
}

/// Blocks until the app lets its instance lock go (quit, crash, force quit): the kernel wakes this thread, nothing is
/// polled. The lock is let go at once (an app starting again meanwhile waits up to 1.5 s for it).
fn wait_for_app() {
    let Ok(f) = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dw_core::paths::instance_lock()) else {
        return;
    };
    match f.lock() {
        Ok(()) => {
            let _ = f.unlock();
        }
        // a file system without locks: looked at every 5 s instead
        Err(_) => {
            while app_running() {
                std::thread::sleep(Duration::from_secs(5));
            }
        }
    }
}

/// This daemon again, from scratch: this executable as it is on disk now (an update installed meanwhile), the
/// settings read again, the memory given back. Unix: the same process re-executed (launchd keeps watching it);
/// elsewhere a new process, this one ending.
fn respawn() -> ! {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        if let Some(exe) = service::program() {
            // files opened by Rust close on exec (O_CLOEXEC): the daemon lock is free for the new image
            let e = std::process::Command::new(exe).arg("--daemon").exec();
            log::warn!("[daemon] cannot start afresh: {e}");
        }
        // launchd starts it again after a failure (service.rs: KeepAlive)
        std::process::exit(1)
    }
    #[cfg(not(unix))]
    {
        service::spawn_detached();
        std::process::exit(0)
    }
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
