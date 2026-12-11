//! The method registry the interface calls.
//!
//! Each domain crate registers its methods in its own `register` function, no shared file to edit:
//! ```ignore
//! pub fn register(r: &mut dw_core::Registry) {
//!     r.method("cot.report", cot_report);           // async fn cot_report(a: CotArgs) -> anyhow::Result<Report>
//!     r.source(dw_core::Source { id: "cftc".into(), .. });
//!     r.on_start(|| { /* background services that run from launch */ });
//! }
//! ```
//! The interface calls `call("cot.report", {market: "EUR"})`; arguments are deserialized into the method's type (an
//! absent argument object reads as `{}`), the result is serialized back. Errors reach the interface as text.
use crate::sources::Source;
use crate::tools::ToolDef;
use serde::{de::DeserializeOwned, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, OnceLock};

pub type BoxFut = Pin<Box<dyn Future<Output = Result<Value, String>> + Send>>;
pub type Handler = Arc<dyn Fn(Value) -> BoxFut + Send + Sync>;

#[derive(Default)]
pub struct Registry {
    methods: HashMap<String, Handler>,
    sources: Vec<Source>,
    tools: Vec<ToolDef>,
    starts: Vec<Box<dyn FnOnce() + Send>>,
    quits: Vec<Box<dyn FnOnce() + Send>>,
    saves: Vec<crate::procs::SaveHook>,
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers `name` (convention: `<domain>.<verb>`, e.g. `quotes.subscribe`). A second registration of a name is
    /// a programming error and panics at startup.
    pub fn method<A, R, F, Fut>(&mut self, name: &str, f: F)
    where
        A: DeserializeOwned + Send + 'static,
        R: Serialize + 'static,
        F: Fn(A) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<R>> + Send + 'static,
    {
        let f = Arc::new(f);
        let h: Handler = Arc::new(move |v: Value| {
            let f = f.clone();
            Box::pin(async move {
                // the arguments moved, not copied (an imported file arrives as a base64 text of MB)
                let was_null = v.is_null();
                let a: A = match serde_json::from_value(v) {
                    Ok(a) => a,
                    Err(e) => {
                        if was_null {
                            serde_json::from_value(Value::Object(Default::default())).map_err(|_| format!("bad arguments: {e}"))?
                        } else {
                            return Err(format!("bad arguments: {e}"));
                        }
                    }
                };
                match f(a).await {
                    Ok(r) => serde_json::to_value(r).map_err(|e| format!("bad result: {e}")),
                    Err(e) => Err(format!("{e:#}")),
                }
            })
        });
        if self.methods.insert(name.to_string(), h).is_some() {
            panic!("rpc method {name} registered twice");
        }
    }

    /// Declares an outside source (see [`crate::sources`]). Declaring an id twice merges hosts and pages.
    pub fn source(&mut self, s: Source) {
        self.sources.push(s);
    }

    /// Declares a tool for the AI models (see [`crate::tools`]). A name registered twice panics at startup.
    pub fn tool(&mut self, t: ToolDef) {
        self.tools.push(t);
    }

    /// Runs once the registry is installed, inside the async runtime (background services, archives that record
    /// from launch). Keep it quick: spawn tasks for long work.
    pub fn on_start(&mut self, f: impl FnOnce() + Send + 'static) {
        self.starts.push(Box::new(f));
    }

    /// Runs when the app quits, before the tracked child processes are killed (see [`crate::procs`]). Synchronous
    /// and quick: mark state, write a file.
    pub fn on_quit(&mut self, f: impl FnOnce() + Send + 'static) {
        self.quits.push(Box::new(f));
    }

    /// Writes what is kept in memory to disk without stopping anything (see [`crate::procs::save_now`]): on a phone as the
    /// app goes to the background, where the system may end it without notice and no quit hook runs. Synchronous and
    /// quick; may run many times.
    pub fn on_save(&mut self, f: impl Fn() + Send + Sync + 'static) {
        self.saves.push(Arc::new(f));
    }

    pub fn has(&self, name: &str) -> bool {
        self.methods.contains_key(name)
    }
}

static INSTALLED: OnceLock<parking_lot::RwLock<HashMap<String, Handler>>> = OnceLock::new();

/// Held across "is a registry installed?" and the install or extend that follows: on Android the background job
/// (RefreshWorker, src/lib.rs) and the activity opening install from two threads of one process, and a check apart
/// from its act let both install (a panic, "installed twice" or "registered twice"). The start hooks run under it too,
/// so must not install themselves.
static INSTALL_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn install_lock() -> std::sync::MutexGuard<'static, ()> {
    // a panicking install poisons it, and that panic is the error to see: the lock itself guards no data
    INSTALL_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Installs the registry (once, at startup, inside the runtime) and runs the start hooks.
pub fn install(r: Registry) {
    let _g = install_lock();
    if INSTALLED.get().is_some() {
        panic!("rpc registry installed twice");
    }
    add(r);
}

/// Installs `build()`'s registry unless one is installed already (then nothing, `build` not called); whether it did.
pub fn install_if_absent(build: impl FnOnce() -> Registry) -> bool {
    let _g = install_lock();
    if INSTALLED.get().is_some() {
        return false;
    }
    add(build());
    true
}

/// Installs or extends with the registry `build` makes, told whether one is installed already (then it should leave
/// out what is there), in one step against the other installs of the process.
pub fn install_or_extend(build: impl FnOnce(bool) -> Registry) {
    let _g = install_lock();
    let r = build(INSTALLED.get().is_some());
    add(r);
}

/// Whether a registry is installed in this process.
pub fn installed() -> bool {
    INSTALLED.get().is_some()
}

/// Adds the domains a first install left out, and runs their start hooks (the Android app opening in a process where
/// its background run installed the data domains only: crates/dw-daemon). A method already there is a programming
/// error, as in [`Registry::method`].
pub fn extend(r: Registry) {
    let _g = install_lock();
    add(r);
}

fn add(r: Registry) {
    let Registry { methods, sources, tools, starts, quits, saves } = r;
    crate::procs::add_hooks(quits);
    crate::procs::add_save_hooks(saves);
    crate::sources::install(sources);
    crate::tools::install(tools);
    {
        let mut table = INSTALLED.get_or_init(Default::default).write();
        for (name, h) in methods {
            if table.insert(name.clone(), h).is_some() {
                panic!("rpc method {name} registered twice");
            }
        }
    }
    crate::startup::mark("methods");
    for (i, s) in starts.into_iter().enumerate() {
        let t = std::time::Instant::now();
        s();
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        if ms >= 20.0 {
            log::info!("[startup] start hook {i} took {ms:.0} ms");
        }
    }
    crate::startup::mark("starts");
}

/// Calls a method by name. A handler that panics answers an error: the panic ended the task the webview's call waited
/// on, and the page's promise would never settle (a page left "loading" for good).
pub async fn call(method: &str, args: Value) -> Result<Value, String> {
    use futures::FutureExt;
    let Some(table) = INSTALLED.get() else { return Err("registry not installed".into()) };
    let Some(h) = table.read().get(method).cloned() else { return Err(format!("unknown method {method}")) };
    match std::panic::AssertUnwindSafe(h(args)).catch_unwind().await {
        Ok(r) => r,
        Err(p) => {
            let why = p.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| p.downcast_ref::<String>().cloned()).unwrap_or_default();
            log::error!("[rpc] {method} panicked: {why}");
            Err(format!("internal error in {method}"))
        }
    }
}

/// Calls a method for a page built ahead of its first visit (the interface's background preload): every request it
/// makes waits behind the other requests to its host until the page is opened ([`crate::net::background`],
/// `net.promote`). `background` None or empty: an ordinary call.
pub async fn call_tagged(method: &str, args: Value, background: Option<String>) -> Result<Value, String> {
    match background.filter(|t| !t.is_empty()) {
        Some(tag) => crate::net::background(tag, call(method, args)).await,
        None => call(method, args).await,
    }
}

pub fn method_names() -> Vec<String> {
    let mut v: Vec<String> = INSTALLED.get().map(|t| t.read().keys().cloned().collect()).unwrap_or_default();
    v.sort();
    v
}

#[cfg(test)]
mod tests {
    // A preload's call carries its page to every request its method makes (net::background), an ordinary one none.
    #[tokio::test]
    async fn tagged_call_reaches_the_requests() {
        let mut r = super::Registry::new();
        r.method("test.tag", |_: serde_json::Value| async { Ok(crate::net::background_tag()) });
        r.method("test.spawned", |_: serde_json::Value| async { Ok(crate::net::spawn(async { crate::net::background_tag() }).await?) });
        // not install: the other test of this binary installs too, in either order
        super::install_or_extend(|_| r);
        let v = super::call_tagged("test.tag", serde_json::Value::Null, Some("market/technical-heatmap".into())).await.unwrap();
        assert_eq!(v, serde_json::json!("market/technical-heatmap"));
        assert_eq!(super::call_tagged("test.tag", serde_json::Value::Null, None).await.unwrap(), serde_json::Value::Null);
        // a loader the method spawns with net::spawn keeps it
        let v = super::call_tagged("test.spawned", serde_json::Value::Null, Some("economy/rates".into())).await.unwrap();
        assert_eq!(v, serde_json::json!("economy/rates"));
        assert_eq!(super::call_tagged("test.tag", serde_json::Value::Null, Some(String::new())).await.unwrap(), serde_json::Value::Null);
    }

    // A handler that panics answers an error (the page's call settles), and the methods keep answering after it.
    #[tokio::test]
    async fn a_panicking_handler_answers_an_error() {
        let mut r = super::Registry::new();
        r.method("test.panics", |_: serde_json::Value| async {
            let v: Vec<i32> = vec![];
            Ok(v[3])
        });
        r.method("test.after", |_: serde_json::Value| async { Ok(1) });
        super::install_or_extend(|_| r);
        let e = super::call("test.panics", serde_json::Value::Null).await.unwrap_err();
        assert_eq!(e, "internal error in test.panics");
        assert_eq!(super::call("test.after", serde_json::Value::Null).await.unwrap(), serde_json::json!(1));
    }

    // Installs racing from several threads (Android: the background job and the activity) neither panic nor lose a
    // part: the check and the install are one step, so at most one of them finds no registry.
    #[test]
    fn racing_installs_are_serialised() {
        let fresh = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|s| {
            for i in 0..8 {
                let fresh = &fresh;
                s.spawn(move || {
                    super::install_or_extend(|installed| {
                        if !installed {
                            fresh.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        }
                        let mut r = super::Registry::new();
                        r.method(&format!("test.race.{i}"), |_: serde_json::Value| async { Ok(serde_json::Value::Null) });
                        r
                    });
                    // already installed by now: built never, nothing added
                    assert!(!super::install_if_absent(|| unreachable!()));
                });
            }
        });
        assert!(fresh.into_inner() <= 1);
        let names = super::method_names();
        assert!((0..8).all(|i| names.contains(&format!("test.race.{i}"))));
    }
}
