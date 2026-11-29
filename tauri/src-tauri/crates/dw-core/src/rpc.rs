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
                let a: A = match serde_json::from_value(v.clone()) {
                    Ok(a) => a,
                    Err(e) => {
                        if v.is_null() {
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

    pub fn has(&self, name: &str) -> bool {
        self.methods.contains_key(name)
    }
}

struct Installed {
    methods: HashMap<String, Handler>,
}
static INSTALLED: OnceLock<Installed> = OnceLock::new();

/// Installs the registry (once, at startup, inside the runtime) and runs the start hooks.
pub fn install(r: Registry) {
    let Registry { methods, sources, tools, starts, quits } = r;
    crate::procs::add_hooks(quits);
    crate::sources::install(sources);
    crate::tools::install(tools);
    if INSTALLED.set(Installed { methods }).is_err() {
        panic!("rpc registry installed twice");
    }
    for s in starts {
        s();
    }
}

/// Calls a method by name.
pub async fn call(method: &str, args: Value) -> Result<Value, String> {
    let Some(inst) = INSTALLED.get() else { return Err("registry not installed".into()) };
    let Some(h) = inst.methods.get(method) else { return Err(format!("unknown method {method}")) };
    h(args).await
}

pub fn method_names() -> Vec<String> {
    let mut v: Vec<String> = INSTALLED.get().map(|i| i.methods.keys().cloned().collect()).unwrap_or_default();
    v.sort();
    v
}
