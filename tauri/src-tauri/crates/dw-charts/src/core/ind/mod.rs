//! Port of quant-terminal public/lib/indicators.js (MIT, Copyright (c) 2026 Lewis Jackson) through the Qt port
//! src/charts/core/Indicators.{h,cpp}, IndicatorsDefs.cpp, IndicatorsValidate.cpp.
//!
//! The registry of the 92 built-ins (88 from quant-terminal, then Deepwater's order-flow ones), `compute(id, bars,
//! params)`, custom indicator registration and the format check. Values equal the JS to 1e-9 (tests/indicators_dump).
//!
//! Porting notes (as the Qt port):
//! - A NaN length (a non-numeric "abc" from the API, or +Infinity) is ta::K_NAN_LENGTH: no window ever fills.
//! - Out-of-range reads give NaN like JS `undefined`; where the JS would throw ("Cannot read properties of
//!   undefined"), compute() returns that error.
//! - The registry is guarded by a lock: compute() is safe from any thread. A `by_id()` Arc keeps its Def alive.
pub mod defs;
pub mod ta;
pub mod validate;

use crate::core::types::*;
use parking_lot::RwLock;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

pub use ta::*;

/// One setting of an indicator (JS: { key, label, type, default, min, max, options }).
#[derive(Clone, Debug, Default)]
pub struct Input {
    pub key: String,
    pub label: String,
    /// "int" | "float" | "select" | "source" | "time"
    pub kind: String,
    /// JS `default`
    pub def: Value,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    /// for "select"
    pub options: Vec<String>,
}

pub type ReadsAhead = Arc<dyn Fn(&Params) -> bool + Send + Sync>;

/// One plot (JS: { key, label, kind, color, lineWidth, ... }).
#[derive(Clone, Default)]
pub struct Output {
    pub key: String,
    pub label: String,
    /// "line" | "histogram"
    pub kind: String,
    /// "#rrggbb" or "rgba(...)" as in the JS
    pub color: String,
    /// 0 = not set (renderer default)
    pub line_width: i32,
    /// any other field the JS sets on an output, kept verbatim
    pub extra: Params,
    /// Set when the output's value at a bar depends on later bars with these params (audit D12): chart only, a
    /// backtest or alert rule reading it would see the future.
    pub reads_ahead: Option<ReadsAhead>,
}

/// A chart marker (JS: { time, position, shape, color, text }).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marker {
    pub time: i64,
    /// "aboveBar" | "belowBar" | "inBar"
    pub position: String,
    /// "arrowUp" | "arrowDown" | "circle" | "square"
    pub shape: String,
    pub color: String,
    pub text: String,
    /// e.g. size, price — anything else the JS sets
    pub extra: Params,
}

/// What calc() returns: { <outputKey>: number[], markers?, barColors?, colors?, breaks?, volumeProfile?, ... }.
#[derive(Clone, Debug, Default)]
pub struct IndResult {
    /// one array per output key (and any other numeric array the JS returns)
    pub series: HashMap<String, Series>,
    pub markers: Vec<Marker>,
    /// per bar, "" = default colour
    pub bar_colors: Vec<String>,
    /// per bar colours of a histogram output (res.colors)
    pub colors: Vec<String>,
    /// res.breaks: true where a line must not join the previous point
    pub breaks: Vec<bool>,
    /// res.volumeProfile (vpvr)
    pub volume_profile: Params,
    /// res.sessionProfile (svp)
    pub session_profile: Params,
    /// any other non-array field, kept verbatim
    pub extra: Params,
    pub error: String,
    pub pending: bool,
    /// the keys of the JS result object in the JS order
    pub keys: Vec<String>,
    /// per bar colours of one output (a Pine plot whose colour changes bar by bar); "" = the output's own colour
    pub series_colors: HashMap<String, Vec<String>>,
}

impl IndResult {
    pub fn note(&mut self, k: &str) {
        if !self.keys.iter().any(|x| x == k) {
            self.keys.push(k.to_string());
        }
    }
    pub fn put(&mut self, k: &str, s: Series) {
        self.note(k);
        self.series.insert(k.to_string(), s);
    }
    pub fn put_markers(&mut self, m: Vec<Marker>) {
        self.note("markers");
        self.markers = m;
    }
    pub fn put_bar_colors(&mut self, c: Vec<String>) {
        self.note("barColors");
        self.bar_colors = c;
    }
    pub fn put_colors(&mut self, c: Vec<String>) {
        self.note("colors");
        self.colors = c;
    }
    pub fn put_breaks(&mut self, b: Vec<bool>) {
        self.note("breaks");
        self.breaks = b;
    }
    pub fn put_extra(&mut self, k: &str, v: Value) {
        self.note(k);
        self.extra.insert(k.to_string(), v);
    }
    pub fn has(&self, k: &str) -> bool {
        self.keys.iter().any(|x| x == k) || self.series.contains_key(k)
    }
    /// empty when missing
    pub fn value(&self, k: &str) -> Series {
        self.series.get(k).cloned().unwrap_or_default()
    }
    pub fn one(k: &str, s: Series) -> IndResult {
        let mut r = IndResult::default();
        r.put(k, s);
        r
    }

    /// The keys in the JS order (when `keys` was not filled: series keys sorted, then the rest).
    pub fn ordered_keys(&self) -> Vec<String> {
        if !self.keys.is_empty() {
            return self.keys.clone();
        }
        let mut keys: Vec<String> = self.series.keys().cloned().collect();
        keys.sort();
        if !self.markers.is_empty() {
            keys.push("markers".into());
        }
        if !self.bar_colors.is_empty() {
            keys.push("barColors".into());
        }
        if !self.colors.is_empty() {
            keys.push("colors".into());
        }
        if !self.breaks.is_empty() {
            keys.push("breaks".into());
        }
        if !self.volume_profile.is_empty() {
            keys.push("volumeProfile".into());
        }
        if !self.session_profile.is_empty() {
            keys.push("sessionProfile".into());
        }
        keys.extend(self.extra.keys().cloned());
        if !self.error.is_empty() {
            keys.push("error".into());
        }
        if self.pending {
            keys.push("pending".into());
        }
        keys
    }

    /// The JS object as JSON (NaN → null, a null colour = the default one). `seriesColors` is added when set.
    pub fn to_json(&self) -> Value {
        let mut o = Map::new();
        for k in self.ordered_keys() {
            let v = if let Some(s) = self.series.get(&k) {
                Value::Array(s.iter().map(|&x| jnum(x)).collect())
            } else {
                match k.as_str() {
                    "markers" => Value::Array(self.markers.iter().map(marker_json).collect()),
                    "barColors" => colors_json(&self.bar_colors),
                    "colors" => colors_json(&self.colors),
                    "breaks" => Value::Array(self.breaks.iter().map(|&b| Value::Bool(b)).collect()),
                    "volumeProfile" => Value::Object(self.volume_profile.clone()),
                    "sessionProfile" => Value::Object(self.session_profile.clone()),
                    "error" => Value::String(self.error.clone()),
                    "pending" => Value::Bool(self.pending),
                    _ => match self.extra.get(&k) {
                        Some(v) => v.clone(),
                        None => continue,
                    },
                }
            };
            o.insert(k, v);
        }
        if !self.series_colors.is_empty() {
            let mut sc = Map::new();
            for (k, v) in &self.series_colors {
                sc.insert(k.clone(), colors_json(v));
            }
            o.insert("seriesColors".into(), Value::Object(sc));
        }
        Value::Object(o)
    }
}

pub fn marker_json(m: &Marker) -> Value {
    let mut x = Map::new();
    x.insert("time".into(), Value::from(m.time));
    x.insert("position".into(), Value::String(m.position.clone()));
    x.insert("shape".into(), Value::String(m.shape.clone()));
    if !m.color.is_empty() {
        x.insert("color".into(), Value::String(m.color.clone()));
    }
    if !m.text.is_empty() {
        x.insert("text".into(), Value::String(m.text.clone()));
    }
    for (k, v) in &m.extra {
        x.insert(k.clone(), v.clone());
    }
    Value::Object(x)
}
fn colors_json(c: &[String]) -> Value {
    Value::Array(c.iter().map(|s| if s.is_empty() { Value::Null } else { Value::String(s.clone()) }).collect())
}

pub type CalcFn = Arc<dyn Fn(&[Bar], &Params) -> anyhow::Result<IndResult> + Send + Sync>;

/// An indicator definition (JS registry entry).
#[derive(Clone, Default)]
pub struct Def {
    pub id: String,
    pub name: String,
    pub group: String,
    pub overlay: bool,
    pub inputs: Vec<Input>,
    pub outputs: Vec<Output>,
    /// dashed lines in the indicator's own pane
    pub levels: Vec<f64>,
    /// other definition fields (noAutoscale, volumeFormat, drawnOnly, ...), kept verbatim
    pub extra: Params,
    pub calc: Option<CalcFn>,
    /// loaded from custom/*.js (or a Pine script)
    pub custom: bool,
    /// custom: file name in the custom folder
    pub file: String,
}

impl Def {
    /// The definition as the JS object the interface and `GET /api/indicators` use (without calc).
    pub fn to_json(&self) -> Value {
        validate::to_json(&validate::from_def(self))
    }
}

pub type DefPtr = Arc<Def>;

struct Reg {
    store: Vec<DefPtr>,
    by_id: HashMap<String, DefPtr>,
}

fn reg() -> &'static RwLock<Reg> {
    static R: OnceLock<RwLock<Reg>> = OnceLock::new();
    R.get_or_init(|| {
        let mut store = vec![];
        let mut by_id = HashMap::new();
        for d in defs::builtins() {
            let p = Arc::new(d);
            by_id.insert(p.id.clone(), p.clone());
            store.push(p);
        }
        RwLock::new(Reg { store, by_id })
    })
}

/// Built-ins in the JS order, then registered custom ones (a snapshot).
pub fn all() -> Vec<DefPtr> {
    reg().read().store.clone()
}
/// None if unknown.
pub fn by_id(id: &str) -> Option<DefPtr> {
    reg().read().by_id.get(id).cloned()
}
/// { key: default } of its inputs.
pub fn defaults(id: &str) -> Params {
    let mut p = Params::new();
    if let Some(d) = by_id(id) {
        for i in &d.inputs {
            p.insert(i.key.clone(), i.def.clone());
        }
    }
    p
}

/// Unknown params fall back to defaults (JS: { ...defaults(id), ...params }). An unknown id is an error
/// ("Unknown indicator: <id>") like the JS.
pub fn compute(id: &str, bars: &[Bar], params: &Params) -> anyhow::Result<IndResult> {
    let d = by_id(id).ok_or_else(|| anyhow::anyhow!("Unknown indicator: {id}"))?;
    let mut p = Params::new();
    for i in &d.inputs {
        p.insert(i.key.clone(), i.def.clone());
    }
    for (k, v) in params {
        p.insert(k.clone(), v.clone());
    }
    let calc = d.calc.clone().ok_or_else(|| anyhow::anyhow!("def.calc is not a function"))?;
    calc(bars, &p)
}

/// Whether output `key` of def reads later bars with these params (defaults filled in) (audit D12).
pub fn reads_ahead(def: &Def, key: &str, params: &Params) -> bool {
    for o in &def.outputs {
        if o.key != key {
            continue;
        }
        let Some(f) = &o.reads_ahead else { continue };
        let mut p = Params::new();
        for i in &def.inputs {
            p.insert(i.key.clone(), i.def.clone());
        }
        for (k, v) in params {
            p.insert(k.clone(), v.clone());
        }
        return f(&p);
    }
    false
}

/// JS registerIndicator fills these before validating: group "Custom" when empty, and one orange line `value`
/// labelled with the name (or id) when there are no outputs.
pub fn with_custom_defaults(mut d: Def) -> Def {
    if d.group.is_empty() {
        d.group = "Custom".into();
    }
    if d.outputs.is_empty() {
        let label = if d.name.is_empty() { d.id.clone() } else { d.name.clone() };
        d.outputs.push(defs::line("value", &label, "#ff9800", 0));
    }
    d
}

/// Validates and registers (replacing an entry with the same id, at its place). Returns the problems (empty = registered).
/// run = false skips the trial calc (a definition whose trial already passed on the JS object).
pub fn register_indicator(d: &Def, run: bool) -> Vec<String> {
    if d.id.is_empty() {
        return vec!["A custom indicator needs an id".into()];
    }
    let full = with_custom_defaults(d.clone());
    let pr = validate::problems(&full, run);
    if !pr.is_empty() {
        return pr;
    }
    let mut r = reg().write();
    let nw = Arc::new(full);
    if let Some(old) = r.by_id.get(&nw.id).cloned() {
        for x in r.store.iter_mut() {
            if Arc::ptr_eq(x, &old) {
                *x = nw.clone();
                break;
            }
        }
    } else {
        r.store.push(nw.clone());
    }
    r.by_id.insert(nw.id.clone(), nw);
    vec![]
}

pub fn unregister_indicator(id: &str) {
    let mut r = reg().write();
    if let Some(d) = r.by_id.remove(id) {
        r.store.retain(|x| !Arc::ptr_eq(x, &d));
    }
}

/// 300 made-up daily bars, the same every time, for the trial run.
pub fn trial_bars(n: usize) -> Bars {
    let mut out = Vec::with_capacity(n);
    let mut price = 100.0;
    let mut seed: i64 = 42;
    let mut rand = || {
        seed = (seed * 16807) % 2_147_483_647;
        seed as f64 / 2_147_483_647.0
    };
    for i in 0..n {
        let open = price;
        price = js_max(&[1.0, price * (1.0 + (rand() - 0.5) * 0.04)]);
        let high = js_max(&[open, price]) * (1.0 + rand() * 0.01);
        let low = js_min(&[open, price]) * (1.0 - rand() * 0.01);
        let volume = js_round(1000.0 + rand() * 9000.0);
        out.push(Bar { time: 1_577_836_800 + i as i64 * 86400, open, high, low, close: price, volume });
    }
    out
}

/// JS validateIndicator's message.
pub fn format_problems(problems: &[String]) -> String {
    format!("This indicator doesn't follow the format (docs/custom-indicators.md):\n- {}", problems.join("\n- "))
}
