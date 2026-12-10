//! Pine Script files (.pine in the custom folder) as Charts indicators (port of src/charts/core/PineIndicators.{h,cpp}).
//! A file is checked when it loads: PineTS reads its input.* calls without running it (pine::describe), then runs it
//! once on 400 sample bars to learn its plots. It is then registered as a Def "pine:<name>" like any other indicator:
//!   inputs   input.int / float / price → int / float; bool → select true|false; string with options → select;
//!            source → source (the first one under the key "source"); time → time. Colour, timeframe, symbol, session
//!            and free text inputs keep the script's default.
//!   outputs  plot() lines, histograms and columns as histograms, with the script's colours, per bar when it changes
//!   levels   hline()
//!   markers  plotshape / plotchar / plotarrow
//!   bar colours  barcolor()
//!
//! COMPUTING: the Def's calc goes through the cache. Inside a ChartScope (the chart drawing, `charts.compute` with
//! `chart: true`) calc never waits: it returns the finished result for those bars and params if there is one; else it
//! starts the run on a worker thread and returns the last finished result of the same script, params and series
//! (padded to the new bars), or a pending result; when the run ends the event `charts.pineReady` { id } is sent and
//! the chart asks again. Anywhere else (the tester, alerts, the screener) calc runs the script and waits.
use crate::core::ind::{self, Def, IndResult, Input, Marker, Output};
use crate::core::pine::{self, Options, PineResult, Plot};
use crate::core::types::*;
use parking_lot::Mutex;
use regex::Regex;
use serde_json::{Map, Value};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::{Arc, OnceLock};

const MAX_RUNS: usize = 2;
const MAX_DONE: usize = 48;

thread_local! {
    static TL_SYMBOL: RefCell<String> = const { RefCell::new(String::new()) };
    static TL_CHART: RefCell<i32> = const { RefCell::new(0) };
}

/// The chart the indicators are being computed for: Pine's syminfo.tickerid, and the right to answer "pending".
pub struct ChartScope {
    previous: String,
}
impl ChartScope {
    pub fn new(symbol: &str) -> ChartScope {
        let previous = TL_SYMBOL.with(|s| std::mem::replace(&mut *s.borrow_mut(), symbol.to_string()));
        TL_CHART.with(|c| *c.borrow_mut() += 1);
        ChartScope { previous }
    }
}
impl Drop for ChartScope {
    fn drop(&mut self) {
        let p = std::mem::take(&mut self.previous);
        TL_SYMBOL.with(|s| *s.borrow_mut() = p);
        TL_CHART.with(|c| *c.borrow_mut() -= 1);
    }
}
/// Pine's syminfo.tickerid only (the tester, alerts: the script runs and waits).
pub struct SymbolScope {
    previous: String,
}
impl SymbolScope {
    pub fn new(symbol: &str) -> SymbolScope {
        SymbolScope { previous: TL_SYMBOL.with(|s| std::mem::replace(&mut *s.borrow_mut(), symbol.to_string())) }
    }
}
impl Drop for SymbolScope {
    fn drop(&mut self) {
        let p = std::mem::take(&mut self.previous);
        TL_SYMBOL.with(|s| *s.borrow_mut() = p);
    }
}
pub fn current_symbol() -> String {
    TL_SYMBOL.with(|s| s.borrow().clone())
}
fn in_chart() -> bool {
    TL_CHART.with(|c| *c.borrow() > 0)
}

/// "pine:<file name without .pine>"
pub fn id_for(file_name: &str) -> String {
    let f = Path::new(file_name).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    format!("pine:{}", f.strip_suffix(".pine").unwrap_or(&f))
}

#[derive(Clone, Debug, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Loaded {
    pub file: String,
    pub id: String,
    /// empty = registered
    pub error: String,
}

#[derive(Clone, Debug)]
pub struct InputMeta {
    pub key: String,
    pub title: String,
    pub kind: String,
}
/// What a loaded script needs to run and to turn PineTS's plots into an indicator result.
#[derive(Clone, Debug, Default)]
pub struct Info {
    pub id: String,
    pub file: String,
    pub source: String,
    /// a hash of source, part of the cache key (a reloaded script never gets the old results)
    pub source_key: String,
    pub inputs: Vec<InputMeta>,
    /// plot keys drawn as outputs
    pub lines: HashSet<String>,
    /// plot key → output key (Charts keys are identifiers: "Fast EMA" → "Fast_EMA")
    pub out_key: HashMap<String, String>,
    /// plotshape / plotchar / plotarrow keys
    pub markers: HashSet<String>,
    /// the barcolor() key, if any
    pub barcolor: String,
}

/// 400 daily bars of a random walk (fixed seed): enough for long lookbacks to show values, quick to run
fn sample_bars() -> &'static Bars {
    static B: OnceLock<Bars> = OnceLock::new();
    B.get_or_init(|| {
        let mut s: u32 = 12345;
        let mut rnd = || {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            s as f64 / 4294967296.0
        };
        let mut price = 100.0f64;
        let mut out = vec![];
        for i in 0..400 {
            let open = price;
            let close = (open * (1.0 + (rnd() - 0.5) * 0.04)).max(1.0);
            let high = open.max(close) * (1.0 + rnd() * 0.01);
            let low = open.min(close) * (1.0 - rnd() * 0.01);
            out.push(Bar { time: 1704067200 + i as i64 * 86400, open, high, low, close, volume: 1000.0 + rnd() * 9000.0 });
            price = close;
        }
        out
    })
}

fn style_of(p: &Plot) -> String {
    let s = p.options.get("style").and_then(|v| v.as_str()).unwrap_or("");
    s.strip_prefix("style_").unwrap_or(s).to_string()
}

/// A Charts key (letters, digits, _, starting with a letter) from a Pine title or plot key, unique in `taken`
fn safe_key(text: &str, taken: &mut HashSet<String>) -> String {
    let mut k: String = text.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    while k.contains("__") {
        k = k.replace("__", "_");
    }
    let k = k.trim_matches('_').to_string();
    let k = if k.is_empty() || !k.chars().next().unwrap().is_ascii_alphabetic() { format!("p{k}") } else { k };
    let mut out = k.clone();
    let mut n = 2;
    while taken.contains(&out) {
        out = format!("{k}_{n}");
        n += 1;
    }
    taken.insert(out.clone());
    out
}

fn clean_color(c: &str) -> String {
    if c == "na" {
        "rgba(0,0,0,0)".into()
    } else {
        c.into()
    }
}

fn bars_key(bars: &[Bar]) -> u64 {
    if bars.is_empty() {
        return 0;
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for b in bars {
        b.time.hash(&mut h);
        for v in [b.open, b.high, b.low, b.close, b.volume] {
            v.to_bits().hash(&mut h);
        }
    }
    h.finish() ^ ((bars.len() as u64) << 40)
}

fn input_type(m: &Value) -> &'static str {
    match m["type"].as_str().unwrap_or("") {
        "int" => "int",
        "float" | "price" => "float",
        "bool" => "select",
        "string" if m["options"].as_array().map(|a| !a.is_empty()).unwrap_or(false) => "select",
        "source" => "source",
        "time" => "time",
        _ => "", // colour, timeframe, symbol, session, free text: the script's default
    }
}
fn variant_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => crate::core::types::qt_number(n.as_f64().unwrap_or(0.0)),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

struct Built {
    def: Option<Def>,
    error: String,
}

fn build_from(source: &str, file: &str) -> Built {
    let fail = |e: String| Built { def: None, error: e };
    let sc = pine::describe(source);
    if !sc.ok() {
        return fail(sc.error);
    }
    static LIB: OnceLock<Regex> = OnceLock::new();
    let lib = LIB.get_or_init(|| Regex::new(r"(?m)^\s*library\s*\(").unwrap());
    if sc.declaration == "library" || (sc.declaration.is_empty() && lib.is_match(source)) {
        return fail("This is a Pine library: it gives functions to other scripts and draws nothing. Add a script that uses it.".into());
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    source.hash(&mut hasher);
    let mut info = Info { id: id_for(file), file: file.into(), source: source.into(), source_key: format!("{:x}", hasher.finish()), ..Default::default() };
    let mut d = Def { id: info.id.clone(), custom: true, file: file.into(), group: "Pine Script".into(), ..Default::default() };
    // inputs
    let mut source_taken = false;
    let mut keys: HashSet<String> = HashSet::new();
    for m in &sc.inputs {
        let ty = input_type(m);
        if ty.is_empty() {
            continue;
        }
        let title = m["title"].as_str().filter(|t| !t.is_empty()).or_else(|| m["name"].as_str()).unwrap_or("").to_string();
        if title.is_empty() {
            continue;
        }
        // Charts keys are identifiers, and only one input may be the "source" one: later source inputs become a select
        let (key, t) = if ty == "source" && !source_taken {
            source_taken = true;
            keys.insert("source".into());
            ("source".to_string(), "source")
        } else {
            (safe_key(&title, &mut keys), if ty == "source" { "select" } else { ty })
        };
        let pine_type = m["type"].as_str().unwrap_or("").to_string();
        let mut inp = Input { key: key.clone(), label: title.clone(), kind: t.into(), min: NAN, max: NAN, step: NAN, ..Default::default() };
        if pine_type == "source" && t == "select" {
            inp.options = ["open", "high", "low", "close", "hl2", "hlc3", "ohlc4", "hlcc4"].iter().map(|s| s.to_string()).collect();
            inp.def = Value::String(m["defval"].as_str().unwrap_or("").into());
        } else if pine_type == "bool" {
            inp.options = vec!["true".into(), "false".into()];
            inp.def = Value::String(if m["defval"].as_bool().unwrap_or(false) { "true" } else { "false" }.into());
        } else if t == "select" {
            inp.options = m["options"].as_array().map(|a| a.iter().map(variant_string).collect()).unwrap_or_default();
            inp.def = Value::String(variant_string(&m["defval"]));
        } else {
            inp.def = m.get("defval").cloned().unwrap_or(Value::Null);
        }
        if let Some(x) = m["minval"].as_f64() {
            inp.min = x;
        }
        if let Some(x) = m["maxval"].as_f64() {
            inp.max = x;
        }
        if let Some(x) = m["step"].as_f64() {
            inp.step = x;
        }
        d.inputs.push(inp);
        info.inputs.push(InputMeta { key, title, kind: pine_type });
    }
    // a run on sample bars: the plots, the title, overlay, the levels
    let r = pine::run(source, sample_bars(), &Options { timeout_ms: 20000, ..Default::default() });
    if !r.ok() {
        return fail(r.error);
    }
    // indicator() arguments, or a strategy()'s (title, shorttitle, overlay are in its config)
    let decl = if !r.indicator.is_empty() { r.indicator.clone() } else { r.strategy.get("config").and_then(|c| c.as_object().cloned()).unwrap_or_default() };
    let title = decl.get("title").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let short = decl.get("shorttitle").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let base = Path::new(file).file_stem().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    // the legend shows what is in brackets at the end of a name: there, the script's shorttitle
    d.name = if !title.is_empty() {
        title
    } else if !short.is_empty() {
        short.clone()
    } else {
        base
    };
    if !short.is_empty() && short != d.name {
        d.name = format!("{} ({short})", d.name);
    }
    // the registry takes names of at most 80 characters: cut, with an ellipsis (audit D19)
    if d.name.encode_utf16().count() > 80 {
        d.name = d.name.chars().take(79).collect::<String>() + "\u{2026}";
    }
    d.overlay = decl.get("overlay").and_then(|v| v.as_bool()).unwrap_or(false);
    let mut out_keys = HashSet::new();
    for p in &r.plots {
        let style = style_of(p);
        if style == "hline" {
            if let Some(v) = p.values.iter().rev().find(|v| v.is_finite()) {
                d.levels.push(*v);
            }
            continue;
        }
        if style == "shape" || style == "char" || style == "arrow" {
            info.markers.insert(p.key.clone());
            continue;
        }
        if style == "barcolor" {
            info.barcolor = p.key.clone();
            continue;
        }
        if style == "fill" || style == "background" || style == "bgcolor" {
            continue;
        }
        let key = safe_key(&p.key, &mut out_keys);
        info.out_key.insert(p.key.clone(), key.clone());
        let c = p.options.get("color").and_then(|v| v.as_str()).unwrap_or("");
        let lw = p.options.get("linewidth").and_then(|v| v.as_f64()).unwrap_or(0.0) as i32;
        let mut o = Output {
            key,
            label: if p.title.is_empty() { p.key.clone() } else { p.title.clone() },
            kind: if style == "histogram" || style == "columns" { "histogram" } else { "line" }.into(),
            color: if c.is_empty() || c == "NaN" { "#2962ff".into() } else { c.into() },
            // Charts draws 1 to 4 px; Pine allows any width: kept within the range, not refused
            line_width: if lw > 0 { lw.min(4) } else { 0 },
            ..Default::default()
        };
        if style == "circles" || style == "cross" {
            o.extra.insert("dots".into(), Value::Bool(true));
        }
        d.outputs.push(o);
        info.lines.insert(p.key.clone());
    }
    if d.outputs.is_empty() && info.markers.is_empty() && info.barcolor.is_empty() {
        return fail(
            "This script draws nothing Deepwater can show yet: it needs a plot, plotshape, plotchar, plotarrow or barcolor (bgcolor, fill, labels, lines, boxes and tables come later)."
                .into(),
        );
    }
    let shared = Arc::new(info);
    d.calc = Some(Arc::new(move |bars: &[Bar], params: &Params| Ok(cache_get(&shared, bars, params))));
    Built { def: Some(d), error: String::new() }
}

/// Reads, checks and registers a .pine file (replacing an earlier version of it). It runs the script (up to 20 s).
pub fn load_file(path: &Path) -> Loaded {
    let file = path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    let mut l = Loaded { id: id_for(&file), file: file.clone(), error: String::new() };
    let Ok(source) = std::fs::read_to_string(path) else {
        l.error = format!("Couldn't read {file}");
        return l;
    };
    let b = build_from(&source, &file);
    if !b.error.is_empty() {
        l.error = b.error;
        return l;
    }
    let pr = ind::register_indicator(&b.def.unwrap(), false);
    if !pr.is_empty() {
        l.error = ind::format_problems(&pr);
        return l;
    }
    forget(&l.id);
    l
}

/// The same verdict as load_file without registering ("" = it would load).
pub fn check(source: &str) -> String {
    let b = build_from(source, "check.pine");
    if !b.error.is_empty() {
        return b.error;
    }
    let pr = ind::validate::problems(&ind::with_custom_defaults(b.def.unwrap()), false);
    if pr.is_empty() {
        String::new()
    } else {
        ind::format_problems(&pr)
    }
}

/// Params of the Charts settings → the script's inputs by title
pub fn inputs_of(info: &Info, params: &Params) -> Map<String, Value> {
    let mut o = Map::new();
    for m in &info.inputs {
        let Some(v) = params.get(&m.key) else { continue };
        let x = match m.kind.as_str() {
            "int" => jnum(num(params, &m.key, NAN).trunc()),
            "float" | "price" | "time" => jnum(num(params, &m.key, NAN)),
            "bool" => Value::Bool(if let Value::Bool(b) = v { *b } else { v.as_str() == Some("true") }),
            "source" => {
                let s = str_of(params, &m.key, "");
                Value::String(if s.starts_with("ind:") { "close".into() } else { s }) // another output: given as the bars' close
            }
            _ => Value::String(variant_string(v)),
        };
        o.insert(m.title.clone(), x);
    }
    o
}

/// PineTS's result on these bars → an indicator result (outputs, per bar colours, markers, bar colours, error).
pub fn to_indicator(info: &Info, run: &PineResult, bars: &[Bar]) -> IndResult {
    let mut r = IndResult::default();
    if !run.ok() {
        r.error = run.error.clone();
        return r;
    }
    let n = bars.len();
    let mut marks: Vec<Marker> = vec![];
    for p in &run.plots {
        if info.lines.contains(&p.key) {
            let key = info.out_key.get(&p.key).cloned().unwrap_or_else(|| p.key.clone());
            let mut v = p.values.clone();
            v.resize(n, NAN);
            r.put(&key, v);
            if !p.colors.is_empty() {
                r.series_colors.insert(key, (0..n).map(|i| clean_color(p.colors.get(i).map(|s| s.as_str()).unwrap_or(""))).collect());
            }
        } else if info.markers.contains(&p.key) {
            let style = style_of(p);
            for pt in &p.points {
                let i = pt.get("i").and_then(|v| v.as_i64()).unwrap_or(-1);
                if i < 0 || i as usize >= n {
                    continue;
                }
                let opt = |k: &str| -> Value {
                    match pt.get(k) {
                        None | Some(Value::Null) => p.options.get(k).cloned().unwrap_or(Value::Null),
                        Some(x) => x.clone(),
                    }
                };
                let s = |v: Value| v.as_str().map(|x| x.to_string()).unwrap_or_default();
                let mut m = Marker { time: bars[i as usize].time, ..Default::default() };
                let mut shape = s(opt("shape"));
                if style == "arrow" && shape.is_empty() {
                    shape = if pt.get("value").and_then(|v| v.as_f64()).unwrap_or(0.0) >= 0.0 { "shape_arrow_up" } else { "shape_arrow_down" }.into();
                }
                m.shape = if shape.contains("up") {
                    "arrowUp"
                } else if shape.contains("down") {
                    "arrowDown"
                } else if shape.contains("square") || shape.contains("diamond") || shape.contains("flag") {
                    "square"
                } else {
                    "circle"
                }
                .into();
                let mut loc = s(opt("location")).to_lowercase();
                if loc.is_empty() {
                    loc = if m.shape == "arrowUp" { "belowbar" } else { "abovebar" }.into();
                }
                m.position = if loc.contains("below") || loc == "bottom" {
                    "belowBar"
                } else if loc == "absolute" {
                    "inBar"
                } else {
                    "aboveBar"
                }
                .into();
                let c = s(opt("color"));
                m.color = if c.is_empty() || c == "NaN" { "#2962ff".into() } else { c };
                let ch = if style == "char" { s(opt("char")) } else { String::new() };
                let text = s(opt("text"));
                m.text = if ch.is_empty() {
                    text
                } else if text.is_empty() {
                    ch
                } else {
                    format!("{ch} {text}")
                };
                marks.push(m);
            }
        } else if p.key == info.barcolor {
            let all = p.options.get("color").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let bc = (0..n)
                .map(|i| {
                    let c = if p.colors.is_empty() { all.clone() } else { p.colors.get(i).cloned().unwrap_or_default() };
                    if c == "na" || c == "NaN" {
                        String::new()
                    } else {
                        c
                    }
                })
                .collect();
            r.put_bar_colors(bc);
        }
    }
    if !marks.is_empty() {
        marks.sort_by_key(|m| m.time);
        r.put_markers(marks);
    }
    r
}

// ------------------------------------------------------------------------------------------------ cache
struct Done {
    bars_key: u64,
    first_time: i64,
    n: usize,
    result: IndResult,
    used: u64,
}
#[derive(Default)]
struct CacheState {
    done: HashMap<String, Done>,
    running: HashMap<String, u64>,
    waiting: HashMap<String, (Arc<Info>, Bars, Params, String, u64)>,
    queue: Vec<String>,
    active: usize,
    clock: u64,
}
fn cache() -> &'static Mutex<CacheState> {
    static C: OnceLock<Mutex<CacheState>> = OnceLock::new();
    C.get_or_init(Default::default)
}

/// A script changed or was deleted: its results go.
pub fn forget(id: &str) {
    let prefix = format!("{id}|");
    let mut c = cache().lock();
    c.done.retain(|k, _| !k.starts_with(&prefix));
    c.waiting.retain(|k, _| !k.starts_with(&prefix));
    c.queue.retain(|k| !k.starts_with(&prefix));
}

fn keep(c: &mut CacheState, key: String, d: Done) {
    c.done.insert(key, d);
    while c.done.len() > MAX_DONE {
        let oldest = c.done.iter().min_by_key(|(_, d)| d.used).map(|(k, _)| k.clone()).unwrap();
        c.done.remove(&oldest);
    }
}

fn options_for(info: &Info, params: &Params, symbol: &str) -> Options {
    let mut o = Options::default();
    if !symbol.is_empty() {
        o.symbol = symbol.into();
    }
    o.inputs = inputs_of(info, params);
    o
}

fn cache_get(info: &Arc<Info>, bars: &[Bar], params: &Params) -> IndResult {
    let symbol = current_symbol();
    // the script's source is in the key: after a reload, a result of the old script is never served for the new one
    let key = format!("{}|{}|{}|{}", info.id, info.source_key, symbol, Value::Object(params.clone()));
    let bk = bars_key(bars);
    {
        let mut c = cache().lock();
        c.clock += 1;
        let clock = c.clock;
        if let Some(hit) = c.done.get_mut(&key) {
            if hit.bars_key == bk {
                hit.used = clock;
                return hit.result.clone();
            }
        }
    }
    if !in_chart() {
        // the strategy tester / alerts / screener need the values now: run here and wait, and keep the result
        let ran = pine::run(&info.source, bars, &options_for(info, params, &symbol));
        let r = to_indicator(info, &ran, bars);
        let mut c = cache().lock();
        c.clock += 1;
        let used = c.clock;
        keep(&mut c, key, Done { bars_key: bk, first_time: bars.first().map(|b| b.time).unwrap_or(0), n: bars.len(), result: r.clone(), used });
        return r;
    }
    let mut c = cache().lock();
    let w = (info.clone(), bars.to_vec(), params.clone(), symbol, bk);
    if c.running.contains_key(&key) || c.queue.contains(&key) {
        if c.running.get(&key) != Some(&bk) || c.queue.contains(&key) {
            c.waiting.insert(key.clone(), w);
        }
    } else {
        start(&mut c, key.clone(), w);
    }
    // meanwhile: the last result of the same series (same first bar, no more bars than now), padded to these bars
    c.clock += 1;
    let clock = c.clock;
    if let Some(d) = c.done.get_mut(&key) {
        if !bars.is_empty() && d.first_time == bars[0].time && d.n <= bars.len() {
            d.used = clock;
            let mut r = d.result.clone();
            for s in r.series.values_mut() {
                s.resize(bars.len(), NAN);
            }
            for s in r.series_colors.values_mut() {
                s.resize(bars.len(), String::new());
            }
            if !r.bar_colors.is_empty() {
                r.bar_colors.resize(bars.len(), String::new());
            }
            return r;
        }
    }
    IndResult { pending: true, keys: vec!["pending".into()], ..Default::default() }
}

fn start(c: &mut CacheState, key: String, w: (Arc<Info>, Bars, Params, String, u64)) {
    if c.active >= MAX_RUNS {
        c.waiting.insert(key.clone(), w);
        if !c.queue.contains(&key) {
            c.queue.push(key);
        }
        return;
    }
    c.active += 1;
    c.running.insert(key.clone(), w.4);
    let k = key.clone();
    let spawned = std::thread::Builder::new()
        .name("pine-run".into())
        .spawn(move || {
            let (info, bars, params, symbol, bk) = w;
            // first: whatever happens below, the slot is given back
            let mut slot = Slot { key, bars_key: bk, freed: false };
            // a script that panics PineTS ends with an error, not "pending" for good (and isn't run again at every frame)
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let ran = pine::run(&info.source, &bars, &options_for(&info, &params, &symbol));
                to_indicator(&info, &ran, &bars)
            }))
            .unwrap_or_else(|_| IndResult { error: "The script stopped the Pine runner (an internal error)".into(), ..Default::default() });
            {
                let mut c = cache().lock();
                c.clock += 1;
                let used = c.clock;
                keep(&mut c, slot.key.clone(), Done { bars_key: bk, first_time: bars.first().map(|b| b.time).unwrap_or(0), n: bars.len(), result, used });
                slot.free(&mut c);
            }
            dw_core::events::emit("charts.pineReady", serde_json::json!({ "id": info.id }));
        });
    if spawned.is_err() {
        // no thread: the slot back at once (the next ask of the chart starts the run again)
        c.active = c.active.saturating_sub(1);
        c.running.remove(&k);
    }
}

/// A run's slot (`active` and its key in `running`), given back by the run's thread when it ends, panic or not: kept
/// taken, MAX_RUNS such runs left every chart Pine indicator pending until a restart.
struct Slot {
    key: String,
    bars_key: u64,
    freed: bool,
}
impl Slot {
    fn free(&mut self, c: &mut CacheState) {
        if std::mem::replace(&mut self.freed, true) {
            return;
        }
        let key = &self.key;
        c.active = c.active.saturating_sub(1);
        c.running.remove(key);
        // a newer request for the same key waited for this run
        if !c.queue.contains(key) {
            if let Some(next) = c.waiting.remove(key) {
                if next.4 != self.bars_key {
                    start(c, key.clone(), next);
                }
            }
        }
        // queued keys while a slot is free
        while c.active < MAX_RUNS && !c.queue.is_empty() {
            let k = c.queue.remove(0);
            let Some(w) = c.waiting.remove(&k) else { continue };
            if c.running.contains_key(&k) {
                c.waiting.insert(k, w);
                continue;
            }
            start(c, k, w);
        }
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        // unwinding: the cache lock of the thread is already released (declared after the slot)
        if !self.freed {
            self.free(&mut cache().lock());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_that_panics_gives_its_slot_back() {
        let key = "test:slot|panics".to_string();
        {
            let mut c = cache().lock();
            c.active += 1;
            c.running.insert(key.clone(), 7);
        }
        let before = cache().lock().active;
        let k = key.clone();
        let h = std::thread::spawn(move || {
            let _slot = Slot { key: k, bars_key: 7, freed: false };
            panic!("pine::run crashed");
        });
        assert!(h.join().is_err());
        let c = cache().lock();
        assert_eq!(c.active, before - 1);
        assert!(!c.running.contains_key(&key));
    }
}
