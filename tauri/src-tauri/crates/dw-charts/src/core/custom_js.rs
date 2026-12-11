//! Port of quant-terminal's custom indicator loading (server.js loadCustom, public/js/app.js importCustom; MIT,
//! Copyright (c) 2026 Lewis Jackson) through the Qt port src/charts/core/CustomJs.{h,cpp}. A custom indicator is one
//! JavaScript file in the custom folder (data folder `charts/custom`), in the format of docs/charts/custom-indicators.md:
//!     export default { name, overlay, inputs, outputs, levels, calc(bars, p, ta) { ... } }
//! The file runs in QuickJS-ng as an ES module (`export default` read from the module namespace), one runtime +
//! context per loaded file, so a reload always reads the file again. Imports of other files of the same folder by
//! path ("./x.js") work; packages do not. calc gets bars as plain JS objects { time, open, high, low, close, volume },
//! p = the params, and `ta` with the same members as the JS `ta` object, backed by the Rust primitives (core::ind).
//! console.* goes to the log.
//!
//! LIMITS: a file's top-level code, or one calc call, running longer than 5 s is stopped ("Custom indicator <file>
//! took too long (stopped after 5 s)"); each runtime may use 256 MB; the JS stack is 8 MB.
//!
//! THREADING: every runtime lives on the "custom-js" thread (core::js). Loading and calc from any thread are sent
//! there and wait, so `ind::compute("custom:...")` works from any thread (the Qt app refused other threads than the
//! GUI's). Built-in indicators never touch that thread.
use crate::core::ind::validate::{self, JsVal, Trial};
use crate::core::ind::{self, Def, IndResult, Input, Marker, Output};
use crate::core::js::{self, Js};
use crate::core::types::*;
use regex::Regex;
use rquickjs_sys as q;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::{c_char, c_void, CStr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// Limits of one file's runtime.
const TIMEOUT_SECONDS: u64 = 5;
const MEMORY_LIMIT: usize = 256 << 20;
/// The Rust copies of JS arrays live outside MEMORY_LIMIT, so their length is capped: at most ITEMS_PER_BAR items per
/// bar of the run (MIN_ITEMS at least). Only runaway arrays (`new Array(5e6)`) are refused, with an error.
const MIN_ITEMS: i64 = 100_000;
const ITEMS_PER_BAR: i64 = 4;
fn item_cap(bars: usize) -> i64 {
    MIN_ITEMS.max(ITEMS_PER_BAR * bars as i64)
}
/// Nested lists are capped in total too: a calc result at RESULT_TOTAL caps, a value tree at TREE_TOTAL caps.
const RESULT_TOTAL: i64 = 64;
const TREE_TOTAL: i64 = 8;
/// The long loops over JS values look at the clock every this many items.
const CLOCK_EVERY: i64 = 4096;

fn too_long(file: &str) -> String {
    format!("Custom indicator {file} took too long (stopped after {TIMEOUT_SECONDS} s)")
}

/// Helpers exposed to custom indicator scripts as `ta` (same members, same order, same defaults as the JS).
const TA_JS: &str = r##"(function (n) {
  return {
    sma: (src, len) => n.sma(src, len),
    ema: (src, len) => n.ema(src, len),
    rma: (src, len) => n.rma(src, len),
    wma: (src, len) => n.wma(src, len),
    vwma: (src, vol, len) => n.vwma(src, vol, len),
    hma: (src, len) => n.hma(src, len),
    dema: (src, len) => n.dema(src, len),
    tema: (src, len) => n.tema(src, len),
    alma: (src, len, offset = 0.85, sigma = 6) => n.alma(src, len, offset, sigma),
    linreg: (src, len, offset = 0) => n.linreg(src, len, offset),
    stdev: (src, len) => n.stdev(src, len),
    dev: (src, len) => n.dev(src, len),
    highest: (src, len) => n.highest(src, len),
    lowest: (src, len) => n.lowest(src, len),
    change: (src, len = 1) => n.change(src, len),
    sum: (src, len) => n.sum(src, len),
    rsi: (src, len = 14) => n.rsi(src, len),
    atr: (bars, len = 14) => n.atr(bars, len),
    tr: (bars) => n.tr(bars),
    crossover: (a, b) => n.crossover(a, b),
    crossunder: (a, b) => n.crossunder(a, b),
    compute: (id, bars, params = {}) => n.compute(id, bars, params),
    source: (bars, name = "close") => n.source(bars, name),
    macd: (s, fast = 12, slow = 26, signal = 9) => n.macd(s, fast, slow, signal),
    supertrend: (bars, factor = 3, len = 10) => n.supertrend(bars, factor, len),
    psar: (bars, start = 0.02, inc = 0.02, max = 0.2) => n.psar(bars, start, inc, max),
    dmi: (bars, diLen = 14, adxLen = 14) => n.dmi(bars, diLen, adxLen),
  };
})"##;

/// registerIndicator({ ...mod.default, id }) fills the defaults before validating (same code as the JS).
const FULL_JS: &str = r##"(function (m, id) {
  const def = { ...m, id };
  return { group: "Custom", overlay: true, inputs: [],
    outputs: [{ key: "value", label: def.name || def.id, kind: "line", color: "#ff9800" }], ...def };
})"##;

/// console.log / info / debug / warn / error go to the log, one line per call.
const CONSOLE_JS: &str = r##"(function (g, log) {
  const text = (a) => {
    try {
      if (typeof a === "string") return a;
      if (a !== null && typeof a === "object") return JSON.stringify(a) ?? String(a);
      return String(a);
    } catch { return Object.prototype.toString.call(a); }
  };
  const out = (level) => (...args) => log(level, args.map(text).join(" "));
  g.console = { log: out(0), info: out(0), debug: out(0), warn: out(1), error: out(2) };
})"##;

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
enum NativeFn {
    Sma,
    Ema,
    Rma,
    Wma,
    Hma,
    Dema,
    Tema,
    Stdev,
    Dev,
    Highest,
    Lowest,
    Change,
    Sum,
    Rsi,
    Vwma,
    Alma,
    Linreg,
    Atr,
    Tr,
    Crossover,
    Crossunder,
    Compute,
    Source,
    Macd,
    Supertrend,
    Psar,
    Dmi,
    Log,
}
const NATIVES: [(&str, i32, NativeFn); 27] = [
    ("sma", 2, NativeFn::Sma),
    ("ema", 2, NativeFn::Ema),
    ("rma", 2, NativeFn::Rma),
    ("wma", 2, NativeFn::Wma),
    ("vwma", 3, NativeFn::Vwma),
    ("hma", 2, NativeFn::Hma),
    ("dema", 2, NativeFn::Dema),
    ("tema", 2, NativeFn::Tema),
    ("alma", 4, NativeFn::Alma),
    ("linreg", 3, NativeFn::Linreg),
    ("stdev", 2, NativeFn::Stdev),
    ("dev", 2, NativeFn::Dev),
    ("highest", 2, NativeFn::Highest),
    ("lowest", 2, NativeFn::Lowest),
    ("change", 2, NativeFn::Change),
    ("sum", 2, NativeFn::Sum),
    ("rsi", 2, NativeFn::Rsi),
    ("atr", 2, NativeFn::Atr),
    ("tr", 1, NativeFn::Tr),
    ("crossover", 2, NativeFn::Crossover),
    ("crossunder", 2, NativeFn::Crossunder),
    ("compute", 3, NativeFn::Compute),
    ("source", 2, NativeFn::Source),
    ("macd", 4, NativeFn::Macd),
    ("supertrend", 3, NativeFn::Supertrend),
    ("psar", 4, NativeFn::Psar),
    ("dmi", 3, NativeFn::Dmi),
];
fn native_of(m: i32) -> NativeFn {
    if m == NativeFn::Log as i32 {
        return NativeFn::Log;
    }
    NATIVES.iter().find(|n| n.2 as i32 == m).map(|n| n.2).unwrap_or(NativeFn::Log)
}

/// One runtime + context per loaded file (on the custom-js thread).
struct Engine {
    rt: *mut q::JSRuntime,
    ctx: *mut q::JSContext,
    ta: Cell<q::JSValue>,
    full_fn: Cell<q::JSValue>,
    full: Cell<q::JSValue>,
    calc: Cell<q::JSValue>,
    atoms: [q::JSAtom; 6], // time open high low close volume
    file: String,
    /// canonical folder of the indicator file: the only place its imports may come from
    root: String,
    watching: Cell<bool>,
    timed_out: Cell<bool>,
    deadline: Cell<Instant>,
    /// the bars arrays handed to calc, so ta.source(bars) etc. skip converting them back
    bars_stack: RefCell<Vec<(q::JSValue, *const Bars)>>,
    /// set when a conversion met an array (or object) over the item cap: what to report
    too_big: RefCell<String>,
    left: Cell<i64>,
    converting: Cell<i32>,
}

/// The total item budget of one outermost conversion (nested ones share it).
struct Budget<'a>(&'a Engine);
impl<'a> Budget<'a> {
    fn new(e: &'a Engine, total: i64) -> Self {
        if e.converting.get() == 0 {
            e.left.set(total);
        }
        e.converting.set(e.converting.get() + 1);
        Budget(e)
    }
}
impl Drop for Budget<'_> {
    fn drop(&mut self) {
        self.0.converting.set(self.0.converting.get() - 1);
    }
}

/// The interrupt handler's clock around user code. Nested runs keep the outer deadline.
struct Watch<'a> {
    e: &'a Engine,
    mine: bool,
}
impl<'a> Watch<'a> {
    fn new(e: &'a Engine) -> Self {
        let mine = !e.watching.get();
        if mine {
            e.watching.set(true);
            e.timed_out.set(false);
            e.too_big.borrow_mut().clear();
            e.deadline.set(Instant::now() + Duration::from_secs(TIMEOUT_SECONDS));
        }
        Watch { e, mine }
    }
}
impl Drop for Watch<'_> {
    fn drop(&mut self) {
        if self.mine {
            self.e.watching.set(false);
        }
    }
}

unsafe extern "C" fn on_interrupt(_rt: *mut q::JSRuntime, opaque: *mut c_void) -> i32 {
    let e = &*(opaque as *const Engine);
    if e.watching.get() && Instant::now() > e.deadline.get() {
        e.timed_out.set(true);
        return 1;
    }
    0
}

fn inside_root(e: &Engine, path: &str) -> bool {
    if e.root.is_empty() {
        return false;
    }
    let p = Path::new(path);
    let real = if p.exists() { p.canonicalize().ok() } else { Some(clean_path(p)) };
    // compared part by part, not as text: on Windows canonicalize gives `\\?\C:\…`, where neither "root/" as a path
    // part nor as text ever matched, and every import of a custom indicator was refused
    let root = Path::new(&e.root);
    real.map(|r| r.starts_with(root) && r != root).unwrap_or(false)
}
fn clean_path(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Imports: paths relative to the importing file ("./x.js", "../x.js") or absolute, read from disk, and only inside
/// the indicator's own folder (audit 2026-11-18). Bare names (packages) do not exist here.
unsafe extern "C" fn normalize_import(ctx: *mut q::JSContext, base: *const c_char, name: *const c_char, opaque: *mut c_void) -> *mut c_char {
    let e = &*(opaque as *const Engine);
    let n = CStr::from_ptr(name).to_string_lossy().into_owned();
    let path = if n.starts_with('/') {
        clean_path(Path::new(&n))
    } else if n.starts_with("./") || n.starts_with("../") {
        let b = CStr::from_ptr(base).to_string_lossy().into_owned();
        let dir = Path::new(&b).parent().map(|p| p.to_path_buf()).unwrap_or_default();
        clean_path(&dir.join(&n))
    } else {
        js::throw_reference(ctx, &format!("Cannot find package '{n}' (custom indicators can only import files)"));
        return std::ptr::null_mut();
    };
    let ps = path.to_string_lossy().into_owned();
    if !inside_root(e, &ps) {
        js::throw_reference(ctx, &format!("Cannot import '{n}': only files of the custom indicators folder can be imported"));
        return std::ptr::null_mut();
    }
    let c = js::cstr(&ps);
    q::js_strdup(ctx, c.as_ptr())
}
unsafe extern "C" fn load_import(ctx: *mut q::JSContext, name: *const c_char, opaque: *mut c_void) -> *mut q::JSModuleDef {
    let e = &*(opaque as *const Engine);
    let n = CStr::from_ptr(name).to_string_lossy().into_owned();
    if !inside_root(e, &n) {
        js::throw_reference(ctx, &format!("Cannot import '{n}': only files of the custom indicators folder can be imported"));
        return std::ptr::null_mut();
    }
    let Ok(src) = std::fs::read(&n) else {
        js::throw_reference(ctx, &format!("Cannot find module '{n}'"));
        return std::ptr::null_mut();
    };
    let f = js::eval_bytes(ctx, &src, &n, q::JS_EVAL_TYPE_MODULE | q::JS_EVAL_FLAG_COMPILE_ONLY);
    if q::JS_IsException(f) {
        return std::ptr::null_mut();
    }
    let m = q::JS_VALUE_GET_PTR(f) as *mut q::JSModuleDef;
    q::JS_FreeValue(ctx, f);
    m
}

unsafe extern "C" fn call_native(ctx: *mut q::JSContext, _this: q::JSValue, argc: i32, argv: *mut q::JSValue, magic: i32) -> q::JSValue {
    let e = &*(q::JS_GetContextOpaque(ctx) as *const Engine);
    // the clock is checked around every native call too (QuickJS polls it only every 10,000 checkpoints)
    let late = || e.watching.get() && Instant::now() > e.deadline.get();
    if late() {
        e.timed_out.set(true);
        return js::throw_internal(ctx, "interrupted");
    }
    let args: &[q::JSValue] = if argc > 0 && !argv.is_null() { std::slice::from_raw_parts(argv, argc as usize) } else { &[] };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| e.native(native_of(magic), args)));
    match r {
        Ok(Ok(v)) => {
            if late() && !q::JS_IsException(v) {
                q::JS_FreeValue(ctx, v);
                e.timed_out.set(true);
                return js::throw_internal(ctx, "interrupted");
            }
            v
        }
        Ok(Err(msg)) => js::throw_plain(ctx, &msg),
        Err(_) => js::throw_plain(ctx, "unknown error"),
    }
}

impl Engine {
    unsafe fn new(file: &str, root: String) -> Box<Engine> {
        let mut e = Box::new(Engine {
            rt: std::ptr::null_mut(),
            ctx: std::ptr::null_mut(),
            ta: Cell::new(js::UNDEFINED),
            full_fn: Cell::new(js::UNDEFINED),
            full: Cell::new(js::UNDEFINED),
            calc: Cell::new(js::UNDEFINED),
            atoms: [0; 6],
            file: file.to_string(),
            root,
            watching: Cell::new(false),
            timed_out: Cell::new(false),
            deadline: Cell::new(Instant::now()),
            bars_stack: RefCell::new(vec![]),
            too_big: RefCell::new(String::new()),
            left: Cell::new(0),
            converting: Cell::new(0),
        });
        let rt = q::JS_NewRuntime();
        if rt.is_null() {
            return e;
        }
        e.rt = rt;
        let opaque = &*e as *const Engine as *mut c_void;
        q::JS_SetMemoryLimit(rt, MEMORY_LIMIT as _);
        q::JS_SetMaxStackSize(rt, js::JS_STACK_LIMIT as _);
        q::JS_SetInterruptHandler(rt, Some(on_interrupt), opaque);
        q::JS_SetModuleLoaderFunc(rt, Some(normalize_import), Some(load_import), opaque);
        let ctx = q::JS_NewContext(rt);
        if ctx.is_null() {
            return e;
        }
        e.ctx = ctx;
        q::JS_SetContextOpaque(ctx, opaque);
        for (k, name) in ["time", "open", "high", "low", "close", "volume"].iter().enumerate() {
            let c = js::cstr(name);
            e.atoms[k] = q::JS_NewAtom(ctx, c.as_ptr());
        }
        let n = Js::new(ctx, q::JS_NewObject(ctx));
        for (name, len, f) in NATIVES {
            js::define_prop(ctx, n.get(), name, js::new_fn_magic(ctx, call_native, name, len, f as i32));
        }
        e.ta.set(e.call_script(TA_JS, &[n.get()]).release());
        e.full_fn.set(e.script(FULL_JS).release());
        let global = Js::new(ctx, q::JS_GetGlobalObject(ctx));
        let log = Js::new(ctx, js::new_fn_magic(ctx, call_native, "log", 2, NativeFn::Log as i32));
        drop(e.call_script(CONSOLE_JS, &[global.get(), log.get()]));
        e
    }
    fn ok(&self) -> bool {
        unsafe { !self.ctx.is_null() && q::JS_IsObject(self.ta.get()) && q::JS_IsFunction(self.ctx, self.full_fn.get()) }
    }
    fn own(&self, v: q::JSValue) -> Js {
        Js::new(self.ctx, v)
    }
    unsafe fn script(&self, src: &str) -> Js {
        self.own(js::eval_global(self.ctx, src, "<deepwater>"))
    }
    unsafe fn call_script(&self, src: &str, args: &[q::JSValue]) -> Js {
        let f = self.script(src);
        let mut a = args.to_vec();
        self.own(q::JS_Call(self.ctx, f.get(), js::UNDEFINED, a.len() as i32, a.as_mut_ptr()))
    }
    /// Runs the queued promise jobs (a calc may queue some), under the same clock.
    unsafe fn run_jobs(&self) {
        while q::JS_IsJobPending(self.rt) {
            let mut c: *mut q::JSContext = std::ptr::null_mut();
            if q::JS_ExecutePendingJob(self.rt, &mut c) < 0 {
                if !c.is_null() {
                    q::JS_FreeValue(c, q::JS_GetException(c));
                }
                if self.timed_out.get() {
                    break;
                }
            }
        }
    }
    /// The run's time is up (checked in the loops over JS values, which the interrupt handler doesn't reach).
    fn expired(&self, i: i64) -> bool {
        if self.timed_out.get() {
            return true;
        }
        if i % CLOCK_EVERY != 0 || !self.watching.get() || Instant::now() <= self.deadline.get() {
            return false;
        }
        self.timed_out.set(true);
        true
    }
    /// The item cap of a ta call: per bar of the calc running (the innermost), MIN_ITEMS outside calc.
    fn ta_cap(&self) -> i64 {
        item_cap(self.bars_stack.borrow().last().map(|b| unsafe { (*b.1).len() }).unwrap_or(0))
    }

    // ---- JS → Rust. Err(()) leaves a pending JS exception.
    unsafe fn str(&self, v: q::JSValue) -> String {
        js::to_string(self.ctx, v)
    }
    unsafe fn number(&self, v: q::JSValue) -> Result<f64, ()> {
        let mut d = 0.0;
        if q::JS_ToFloat64(self.ctx, &mut d, v) == 0 {
            Ok(d)
        } else {
            Err(())
        }
    }
    /// A length as the JS primitives use Number(len): NaN ("abc", undefined) gives K_NAN_LENGTH.
    unsafe fn length(&self, v: q::JSValue) -> Result<i64, ()> {
        Ok(ind::length_of(self.number(v)?))
    }
    unsafe fn array_length(&self, a: q::JSValue) -> Result<i64, ()> {
        let mut n: i64 = 0;
        if q::JS_GetLength(self.ctx, a, &mut n) < 0 {
            return Err(());
        }
        let cap = self.ta_cap();
        if n > cap {
            js::throw_range(self.ctx, &format!("array too long for ta ({n} elements, at most {cap}: {ITEMS_PER_BAR} per bar)"));
            return Err(());
        }
        Ok(n.max(0))
    }
    unsafe fn stop_loop<T>(&self) -> Result<T, ()> {
        js::throw_internal(self.ctx, "interrupted");
        Err(())
    }
    unsafe fn to_series(&self, a: q::JSValue) -> Result<Series, ()> {
        if !q::JS_IsObject(a) {
            js::throw_type(self.ctx, "expected an array of numbers");
            return Err(());
        }
        let n = self.array_length(a)?;
        let mut out = Vec::with_capacity(n as usize);
        for i in 0..n {
            if self.expired(i) {
                return self.stop_loop();
            }
            let v = self.own(q::JS_GetPropertyInt64(self.ctx, a, i));
            if v.exception() {
                return Err(());
            }
            let mut d = NAN;
            if q::JS_IsNumber(v.get()) {
                q::JS_ToFloat64(self.ctx, &mut d, v.get());
            }
            out.push(d);
        }
        Ok(out)
    }
    unsafe fn field(&self, b: q::JSValue, a: q::JSAtom) -> Result<f64, ()> {
        let v = self.own(q::JS_GetProperty(self.ctx, b, a));
        if v.exception() {
            return Err(());
        }
        self.number(v.get())
    }
    unsafe fn to_bars(&self, a: q::JSValue) -> Result<Bars, ()> {
        if q::JS_IsObject(a) {
            for (jsv, bars) in self.bars_stack.borrow().iter().rev() {
                if q::JS_VALUE_GET_PTR(*jsv) == q::JS_VALUE_GET_PTR(a) {
                    return Ok((**bars).clone());
                }
            }
        }
        if !q::JS_IsObject(a) {
            js::throw_type(self.ctx, "expected an array of bars");
            return Err(());
        }
        let n = self.array_length(a)?;
        let mut out = Vec::with_capacity(n as usize);
        for i in 0..n {
            if self.expired(i) {
                return self.stop_loop();
            }
            let b = self.own(q::JS_GetPropertyInt64(self.ctx, a, i));
            if b.exception() {
                return Err(());
            }
            if !q::JS_IsObject(b.get()) {
                // a hole or a non-object reads as a bar of undefined fields
                out.push(Bar { time: 0, open: NAN, high: NAN, low: NAN, close: NAN, volume: 0.0 });
                continue;
            }
            let t = self.field(b.get(), self.atoms[0])?;
            let open = self.field(b.get(), self.atoms[1])?;
            let high = self.field(b.get(), self.atoms[2])?;
            let low = self.field(b.get(), self.atoms[3])?;
            let close = self.field(b.get(), self.atoms[4])?;
            let vol = self.own(q::JS_GetProperty(self.ctx, b.get(), self.atoms[5]));
            if vol.exception() {
                return Err(());
            }
            // b.volume ?? 0
            let volume = if q::JS_IsUndefined(vol.get()) || q::JS_IsNull(vol.get()) { 0.0 } else { self.number(vol.get())? };
            out.push(Bar { time: if t.is_finite() { clamp_to_int64(t, 0) } else { 0 }, open, high, low, close, volume });
        }
        Ok(out)
    }

    // ---- Rust → JS (an exception value when out of memory)
    unsafe fn from_series(&self, s: &[f64]) -> q::JSValue {
        js::new_array_from(self.ctx, s.iter().map(|&d| js::num_val(d)).collect())
    }
    unsafe fn from_bools(&self, s: &[bool]) -> q::JSValue {
        js::new_array_from(self.ctx, s.iter().map(|&b| js::bool_val(b)).collect())
    }
    unsafe fn from_strings(&self, s: &[String]) -> q::JSValue {
        js::new_array_from(self.ctx, s.iter().map(|x| js::new_string(self.ctx, x)).collect())
    }
    unsafe fn from_bars(&self, bars: &[Bar]) -> q::JSValue {
        let mut v = Vec::with_capacity(bars.len());
        for b in bars {
            let o = q::JS_NewObject(self.ctx);
            if q::JS_IsException(o) {
                for x in v {
                    q::JS_FreeValue(self.ctx, x);
                }
                return js::EXCEPTION;
            }
            let f = q::JS_PROP_C_W_E as i32;
            q::JS_DefinePropertyValue(self.ctx, o, self.atoms[0], js::num_val(b.time as f64), f);
            q::JS_DefinePropertyValue(self.ctx, o, self.atoms[1], js::num_val(b.open), f);
            q::JS_DefinePropertyValue(self.ctx, o, self.atoms[2], js::num_val(b.high), f);
            q::JS_DefinePropertyValue(self.ctx, o, self.atoms[3], js::num_val(b.low), f);
            q::JS_DefinePropertyValue(self.ctx, o, self.atoms[4], js::num_val(b.close), f);
            q::JS_DefinePropertyValue(self.ctx, o, self.atoms[5], js::num_val(b.volume), f);
            v.push(o);
        }
        js::new_array_from(self.ctx, v)
    }
    /// An object of named JS values (takes them).
    unsafe fn object(&self, props: Vec<(&str, q::JSValue)>) -> q::JSValue {
        let mut o = q::JS_NewObject(self.ctx);
        for (k, v) in props {
            if q::JS_IsException(o) {
                q::JS_FreeValue(self.ctx, v);
            } else if q::JS_IsException(v) || js::define_prop(self.ctx, o, k, v) < 0 {
                q::JS_FreeValue(self.ctx, o);
                o = js::EXCEPTION;
            }
        }
        o
    }
    unsafe fn from_value(&self, v: &JsVal) -> q::JSValue {
        match v {
            JsVal::Null => js::NULL,
            JsVal::Bool(b) => js::bool_val(*b),
            JsVal::Number(n) => js::num_val(*n),
            JsVal::Str(s) => js::new_string(self.ctx, s),
            JsVal::Array(a) => js::new_array_from(self.ctx, a.iter().map(|x| self.from_value(x)).collect()),
            JsVal::Object(p) => {
                let o = q::JS_NewObject(self.ctx);
                if q::JS_IsException(o) {
                    return o;
                }
                for (k, x) in p {
                    js::define_prop(self.ctx, o, k, self.from_value(x));
                }
                o
            }
            _ => js::UNDEFINED,
        }
    }
    unsafe fn from_json(&self, v: &Value) -> q::JSValue {
        self.from_value(&validate::from_json(v))
    }

    /// what: the list or object over the cap, or empty when the lists together are over the total.
    fn set_too_big(&self, what: &str, cap: i64) {
        let mut tb = self.too_big.borrow_mut();
        if !tb.is_empty() {
            return;
        }
        *tb = if what.is_empty() {
            "the lists returned hold too many values together (one value per bar is expected)".into()
        } else {
            format!("{what} is too long for Deepwater: at most {cap} ({ITEMS_PER_BAR} per bar, one value per bar is expected)")
        };
    }
    /// Own enumerable string-keyed properties in JS order, like Object.keys. A getter that throws reads as undefined.
    unsafe fn for_each_prop(&self, obj: q::JSValue, cap: i64, f: &mut dyn FnMut(String, q::JSValue)) {
        let mut tab: *mut q::JSPropertyEnum = std::ptr::null_mut();
        let mut len: u32 = 0;
        if q::JS_GetOwnPropertyNames(self.ctx, &mut tab, &mut len, obj, (q::JS_GPN_STRING_MASK | q::JS_GPN_ENUM_ONLY) as i32) < 0 {
            q::JS_FreeValue(self.ctx, q::JS_GetException(self.ctx));
            return;
        }
        self.left.set(self.left.get() - len as i64);
        if len as i64 > cap || self.left.get() < 0 {
            self.set_too_big(&if len as i64 > cap { format!("an object with {len} keys") } else { String::new() }, cap);
            q::JS_FreePropertyEnum(self.ctx, tab, len);
            return;
        }
        let items = std::slice::from_raw_parts(tab, len as usize);
        for (i, p) in items.iter().enumerate() {
            if self.expired(i as i64) {
                break;
            }
            let mut v = self.own(q::JS_GetProperty(self.ctx, obj, p.atom));
            if v.exception() {
                q::JS_FreeValue(self.ctx, q::JS_GetException(self.ctx));
                v = Js::new(std::ptr::null_mut(), js::UNDEFINED);
            }
            f(js::atom_name(self.ctx, p.atom), v.get());
        }
        q::JS_FreePropertyEnum(self.ctx, tab, len);
    }
    unsafe fn for_each_item(&self, arr: q::JSValue, cap: i64, f: &mut dyn FnMut(q::JSValue)) {
        let mut n: i64 = 0;
        if q::JS_GetLength(self.ctx, arr, &mut n) < 0 {
            q::JS_FreeValue(self.ctx, q::JS_GetException(self.ctx));
            return;
        }
        self.left.set(self.left.get() - n.max(0));
        if n > cap || self.left.get() < 0 {
            self.set_too_big(&if n > cap { format!("a list of {n} values") } else { String::new() }, cap);
            return;
        }
        for i in 0..n {
            if self.expired(i) {
                break;
            }
            let mut v = self.own(q::JS_GetPropertyInt64(self.ctx, arr, i));
            if v.exception() {
                q::JS_FreeValue(self.ctx, q::JS_GetException(self.ctx));
                v = Js::new(std::ptr::null_mut(), js::UNDEFINED);
            }
            f(v.get());
        }
    }

    /// A JS value as a value tree (for the format check). Depth-limited. Arrays and objects over `cap` items are left
    /// empty and set too_big.
    unsafe fn to_value(&self, v: q::JSValue, cap: i64, depth: i32) -> JsVal {
        let _b = Budget::new(self, TREE_TOTAL * cap);
        if q::JS_IsUndefined(v) {
            return JsVal::Undefined;
        }
        if q::JS_IsNull(v) {
            return JsVal::Null;
        }
        if q::JS_IsBool(v) {
            return JsVal::Bool(q::JS_ToBool(self.ctx, v) > 0);
        }
        if q::JS_IsNumber(v) {
            let mut d = NAN;
            q::JS_ToFloat64(self.ctx, &mut d, v);
            return JsVal::Number(d);
        }
        if q::JS_IsString(v) || !q::JS_IsObject(v) {
            return JsVal::Str(self.str(v)); // BigInt, Symbol: not numbers, not objects
        }
        if q::JS_IsFunction(self.ctx, v) {
            return JsVal::Function(vec![]);
        }
        if q::JS_IsArray(v) {
            let mut items = vec![];
            if depth <= 8 {
                self.for_each_item(v, cap, &mut |x| items.push(self.to_value(x, cap, depth + 1)));
            }
            return JsVal::Array(items);
        }
        let mut props = vec![];
        if depth <= 8 {
            self.for_each_prop(v, cap, &mut |k, x| props.push((k, self.to_value(x, cap, depth + 1))));
        }
        JsVal::Object(props)
    }
    unsafe fn to_json(&self, v: q::JSValue, cap: i64) -> Option<Value> {
        validate::to_json_opt(&self.to_value(v, cap, 0))
    }

    /// What calc returned, as an IndResult (keys kept in their JS order). cap: item_cap of the bars it ran on.
    unsafe fn to_result(&self, res: q::JSValue, cap: i64) -> IndResult {
        let _b = Budget::new(self, RESULT_TOTAL * cap);
        let mut r = IndResult::default();
        if !q::JS_IsObject(res) {
            return r;
        }
        self.for_each_prop(res, cap, &mut |k, v| {
            let array = q::JS_IsArray(v);
            if k == "markers" && array {
                let mut ms = vec![];
                self.for_each_item(v, cap, &mut |m| {
                    if !q::JS_IsObject(m) {
                        return;
                    }
                    let mut mk = Marker::default();
                    self.for_each_prop(m, cap, &mut |fk, f| match fk.as_str() {
                        "time" => {
                            let t = match self.number(f) {
                                Ok(t) => t,
                                Err(_) => {
                                    q::JS_FreeValue(self.ctx, q::JS_GetException(self.ctx));
                                    NAN
                                }
                            };
                            mk.time = if t.is_finite() { clamp_to_int64(t, 0) } else { 0 };
                        }
                        "position" => mk.position = self.str(f),
                        "shape" => mk.shape = self.str(f),
                        "color" => mk.color = if q::JS_IsString(f) { self.str(f) } else { String::new() },
                        "text" => mk.text = if q::JS_IsUndefined(f) || q::JS_IsNull(f) { String::new() } else { self.str(f) },
                        _ => {
                            if let Some(j) = self.to_json(f, cap) {
                                mk.extra.insert(fk, j);
                            }
                        }
                    });
                    ms.push(mk);
                });
                r.put_markers(ms);
            } else if (k == "barColors" || k == "colors") && array {
                let mut c = vec![];
                self.for_each_item(v, cap, &mut |x| c.push(if q::JS_IsString(x) { self.str(x) } else { String::new() }));
                if k == "colors" {
                    r.put_colors(c);
                } else {
                    r.put_bar_colors(c);
                }
            } else if k == "breaks" && array {
                let mut b = vec![];
                self.for_each_item(v, cap, &mut |x| b.push(q::JS_ToBool(self.ctx, x) > 0));
                r.put_breaks(b);
            } else if array {
                let mut s = vec![];
                self.for_each_item(v, cap, &mut |x| {
                    let mut d = NAN;
                    if q::JS_IsNumber(x) {
                        q::JS_ToFloat64(self.ctx, &mut d, x);
                    }
                    s.push(d);
                });
                r.put(&k, s);
            } else if k == "volumeProfile" || k == "sessionProfile" {
                r.note(&k);
                let o = self.to_json(v, cap).and_then(|j| j.as_object().cloned()).unwrap_or_default();
                if k == "volumeProfile" {
                    r.volume_profile = o;
                } else {
                    r.session_profile = o;
                }
            } else if k == "error" {
                r.note(&k);
                r.error = self.str(v);
            } else if k == "pending" {
                r.note(&k);
                r.pending = q::JS_ToBool(self.ctx, v) > 0;
            } else if let Some(j) = self.to_json(v, cap) {
                r.put_extra(&k, j);
            }
        });
        r
    }

    /// The message of a thrown value: e.message (undefined for a thrown non-object, as `${e.message}`).
    unsafe fn thrown_message(&self, e: q::JSValue) -> String {
        if self.timed_out.get() {
            return too_long(&self.file);
        }
        if !q::JS_IsObject(e) {
            return "undefined".into();
        }
        let m = self.own(js::get_prop(self.ctx, e, "message"));
        if m.exception() {
            q::JS_FreeValue(self.ctx, q::JS_GetException(self.ctx));
            return "undefined".into();
        }
        if q::JS_IsUndefined(m.get()) {
            "undefined".into()
        } else {
            self.str(m.get())
        }
    }
    unsafe fn take_error(&self) -> String {
        let e = self.own(q::JS_GetException(self.ctx));
        self.thrown_message(e.get())
    }
    /// The error of a file that did not load: its message (a syntax error also says where), or String(e).
    unsafe fn load_error(&self, e: q::JSValue) -> String {
        if self.timed_out.get() {
            return too_long(&self.file);
        }
        let mut msg = String::new();
        if q::JS_IsObject(e) {
            let m = self.own(js::get_prop(self.ctx, e, "message"));
            if !m.exception() && !q::JS_IsUndefined(m.get()) {
                msg = self.str(m.get());
            }
            let name = self.own(js::get_prop(self.ctx, e, "name"));
            if !msg.is_empty() && !name.exception() && self.str(name.get()) == "SyntaxError" {
                // QuickJS puts the place in the stack: "    at /path/file.js:3:14"
                static AT: OnceLock<Regex> = OnceLock::new();
                let re = AT.get_or_init(|| Regex::new(r"at [^\n]*:(\d+):(\d+)").unwrap());
                let stack = self.own(js::get_prop(self.ctx, e, "stack"));
                if !stack.exception() {
                    if let Some(c) = re.captures(&self.str(stack.get())) {
                        msg += &format!(" (line {}, column {})", &c[1], &c[2]);
                    }
                }
            }
            if q::JS_HasException(self.ctx) {
                q::JS_FreeValue(self.ctx, q::JS_GetException(self.ctx));
            }
        }
        if msg.is_empty() {
            msg = self.str(e);
        }
        msg
    }
    unsafe fn take_load_error(&self) -> String {
        let e = self.own(q::JS_GetException(self.ctx));
        self.load_error(e.get())
    }

    /// The native half of `ta`: each helper converts its arguments, runs the Rust primitive and converts back. Err =
    /// a message thrown as a JS Error; Ok(EXCEPTION) = a JS exception already pending.
    unsafe fn native(&self, f: NativeFn, args: &[q::JSValue]) -> Result<q::JSValue, String> {
        let arg = |i: usize| args.get(i).copied().unwrap_or(js::UNDEFINED);
        use NativeFn::*;
        macro_rules! t {
            ($e:expr) => {
                match $e {
                    Ok(v) => v,
                    Err(()) => return Ok(js::EXCEPTION),
                }
            };
        }
        Ok(match f {
            Sma | Ema | Rma | Wma | Hma | Dema | Tema | Stdev | Dev | Highest | Lowest | Change | Sum | Rsi => {
                let s = t!(self.to_series(arg(0)));
                let n = t!(self.length(arg(1)));
                self.from_series(&match f {
                    Sma => ind::sma(&s, n),
                    Ema => ind::ema(&s, n),
                    Rma => ind::rma(&s, n),
                    Wma => ind::wma(&s, n),
                    Hma => ind::hma(&s, n),
                    Dema => ind::dema(&s, n),
                    Tema => ind::tema(&s, n),
                    Stdev => ind::stdev(&s, n),
                    Dev => ind::dev(&s, n),
                    Highest => ind::highest(&s, n),
                    Lowest => ind::lowest(&s, n),
                    Change => ind::change(&s, n),
                    Sum => ind::sum(&s, n),
                    _ => ind::rsi(&s, n),
                })
            }
            Vwma => {
                let s = t!(self.to_series(arg(0)));
                let v = t!(self.to_series(arg(1)));
                let n = t!(self.length(arg(2)));
                self.from_series(&ind::vwma(&s, &v, n))
            }
            Alma => {
                let s = t!(self.to_series(arg(0)));
                let n = t!(self.length(arg(1)));
                let offset = t!(self.number(arg(2)));
                let sigma = t!(self.number(arg(3)));
                self.from_series(&ind::alma(&s, n, offset, sigma))
            }
            Linreg => {
                let s = t!(self.to_series(arg(0)));
                let n = t!(self.length(arg(1)));
                let offset = t!(self.number(arg(2)));
                self.from_series(&ind::linreg(&s, n, offset))
            }
            Atr => {
                let b = t!(self.to_bars(arg(0)));
                let n = t!(self.length(arg(1)));
                self.from_series(&ind::atr(&b, n))
            }
            Tr => {
                let b = t!(self.to_bars(arg(0)));
                self.from_series(&ind::tr(&b))
            }
            Crossover | Crossunder => {
                // b is an array or a number (val(b, i) in the JS)
                let s = t!(self.to_series(arg(0)));
                if q::JS_IsArray(arg(1)) {
                    let y = t!(self.to_series(arg(1)));
                    self.from_bools(&if f == Crossover { ind::crossover(&s, &y) } else { ind::crossunder(&s, &y) })
                } else {
                    let y = t!(self.number(arg(1)));
                    self.from_bools(&if f == Crossover { ind::crossover_value(&s, y) } else { ind::crossunder_value(&s, y) })
                }
            }
            Compute => {
                let id = self.str(arg(0));
                let b = t!(self.to_bars(arg(1)));
                let params = self.to_json(arg(2), MIN_ITEMS).and_then(|j| j.as_object().cloned()).unwrap_or_default();
                let tb = std::mem::take(&mut *self.too_big.borrow_mut());
                if !tb.is_empty() {
                    // a runaway params object: refused like a runaway ta input
                    return Ok(js::throw_range(self.ctx, &tb));
                }
                let r = ind::compute(&id, &b, &params).map_err(|e| format!("{e:#}"))?;
                self.from_value(&validate::from_result(&r))
            }
            Source => {
                let b = t!(self.to_bars(arg(0)));
                let name = if q::JS_IsString(arg(1)) { self.str(arg(1)) } else { "close".into() };
                self.from_series(&ind::source(&b, &name))
            }
            Macd => {
                let s = t!(self.to_series(arg(0)));
                let n = t!(self.length(arg(1)));
                let slow = t!(self.length(arg(2)));
                let signal = t!(self.length(arg(3)));
                let m = ind::macd_from(&s, n, slow, signal);
                self.object(vec![("macd", self.from_series(&m.macd)), ("signal", self.from_series(&m.signal)), ("hist", self.from_series(&m.hist)), ("colors", self.from_strings(&m.colors))])
            }
            Supertrend => {
                let b = t!(self.to_bars(arg(0)));
                let factor = t!(self.number(arg(1)));
                let n = t!(self.length(arg(2)));
                let st = ind::supertrend_of(&b, factor, n);
                self.object(vec![("st", self.from_series(&st.st)), ("dir", self.from_series(&st.dir))])
            }
            Psar => {
                let b = t!(self.to_bars(arg(0)));
                let start = t!(self.number(arg(1)));
                let inc = t!(self.number(arg(2)));
                let max = t!(self.number(arg(3)));
                self.from_series(&ind::psar_of(&b, start, inc, max))
            }
            Dmi => {
                let b = t!(self.to_bars(arg(0)));
                let n = t!(self.length(arg(1)));
                let adx = t!(self.length(arg(2)));
                let d = ind::dmi_of(&b, n, adx);
                self.object(vec![("plus", self.from_series(&d.plus)), ("minus", self.from_series(&d.minus)), ("adx", self.from_series(&d.adx))])
            }
            Log => {
                let level = self.number(arg(0)).unwrap_or(0.0);
                let line = format!("{}: {}", self.file, self.str(arg(1)));
                if level >= 2.0 {
                    log::error!("{line}");
                } else if level >= 1.0 {
                    log::warn!("{line}");
                } else {
                    log::debug!("{line}");
                }
                js::UNDEFINED
            }
        })
    }

    /// calc(bars, p, ta) with this = the definition. Takes p. On success the caller owns the value.
    unsafe fn call_calc(&self, bars: &Bars, p: q::JSValue) -> Result<Js, String> {
        let _w = Watch::new(self);
        let param = self.own(p);
        let jb = self.own(self.from_bars(bars));
        if jb.exception() || param.exception() {
            return Err(self.take_error());
        }
        self.bars_stack.borrow_mut().push((jb.get(), bars as *const Bars));
        let mut args = [jb.get(), param.get(), self.ta.get()];
        let r = self.own(q::JS_Call(self.ctx, self.calc.get(), self.full.get(), 3, args.as_mut_ptr()));
        self.bars_stack.borrow_mut().pop();
        if r.exception() {
            return Err(self.take_error());
        }
        self.run_jobs();
        Ok(r)
    }

    /// Runs the file as an ES module and gives its default export (undefined when it has none).
    unsafe fn load_module(&self, path: &Path) -> Result<Js, String> {
        let abs = path.canonicalize().unwrap_or_else(|_| path.to_path_buf()).to_string_lossy().into_owned();
        let Ok(src) = std::fs::read(path) else {
            return Err(format!("Cannot find module '{abs}'"));
        };
        let _w = Watch::new(self);
        let f = js::eval_bytes(self.ctx, &src, &abs, q::JS_EVAL_TYPE_MODULE | q::JS_EVAL_FLAG_COMPILE_ONLY);
        if q::JS_IsException(f) {
            return Err(self.take_load_error());
        }
        let m = q::JS_VALUE_GET_PTR(f) as *mut q::JSModuleDef;
        let done = self.own(q::JS_EvalFunction(self.ctx, f)); // a promise (top-level await)
        if done.exception() {
            return Err(self.take_load_error());
        }
        self.run_jobs();
        match q::JS_PromiseState(self.ctx, done.get()) {
            q::JSPromiseStateEnum_JS_PROMISE_REJECTED => {
                let reason = self.own(q::JS_PromiseResult(self.ctx, done.get()));
                return Err(self.load_error(reason.get()));
            }
            q::JSPromiseStateEnum_JS_PROMISE_PENDING => {
                return Err(if self.timed_out.get() { too_long(&self.file) } else { "the file's top-level code did not finish (an await that never ends)".into() });
            }
            _ => {}
        }
        let ns = self.own(q::JS_GetModuleNamespace(self.ctx, m));
        if ns.exception() {
            return Err(self.take_load_error());
        }
        let def = self.own(js::get_prop(self.ctx, ns.get(), "default"));
        if def.exception() {
            return Err(self.take_load_error());
        }
        Ok(def)
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        unsafe {
            if self.rt.is_null() {
                return;
            }
            if !self.ctx.is_null() {
                for v in [self.ta.get(), self.full_fn.get(), self.full.get(), self.calc.get()] {
                    q::JS_FreeValue(self.ctx, v);
                }
                for a in self.atoms {
                    if a != 0 {
                        q::JS_FreeAtom(self.ctx, a);
                    }
                }
                q::JS_RunGC(self.rt);
                q::JS_FreeContext(self.ctx);
            }
            q::JS_FreeRuntime(self.rt);
        }
    }
}

// ------------------------------------------------------------------------------------------------ engines registry
thread_local! {
    static ENGINES: RefCell<HashMap<u64, Box<Engine>>> = RefCell::new(HashMap::new());
}
static NEXT_ENGINE: AtomicU64 = AtomicU64::new(1);

/// A loaded file's runtime, kept alive by the Defs holding it; freed on the JS thread when the last one goes.
struct EngineHandle {
    id: u64,
}
impl Drop for EngineHandle {
    fn drop(&mut self) {
        let id = self.id;
        js::post_js_thread(move || {
            ENGINES.with(|m| m.borrow_mut().remove(&id));
        });
    }
}
/// The engine of a handle (JS thread only). A raw pointer: nested calls (ta.compute of another custom indicator)
/// reach other engines while this one runs, as in the Qt code.
fn engine(id: u64) -> Option<*const Engine> {
    ENGINES.with(|m| m.borrow().get(&id).map(|b| &**b as *const Engine))
}

// ------------------------------------------------------------------------------------------------ loading

/// What quant-terminal reports for one file.
#[derive(Clone, Debug, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Loaded {
    /// file name in the folder, e.g. "ema-ribbon-squeeze.js"
    pub file: String,
    /// "custom:ema-ribbon-squeeze"
    pub id: String,
    /// format problems (docs/custom-indicators.md); empty when it follows the format
    pub problems: Vec<String>,
    /// The format message "This indicator doesn't follow the format (docs/custom-indicators.md):\n- ...", or the JS
    /// error's message. Empty = registered.
    pub error: String,
}
impl Loaded {
    pub fn ok(&self) -> bool {
        self.error.is_empty()
    }
}

/// `custom:${file.replace(/\.js$/, "")}`
pub fn id_for(file_name: &str) -> String {
    format!("custom:{}", file_name.strip_suffix(".js").unwrap_or(file_name))
}

/// The Def a validated definition object stands for.
fn to_def(full: &JsVal, file: &str, handle: Arc<EngineHandle>) -> Def {
    let mut d = Def {
        id: full.get("id").as_str().unwrap_or("").into(),
        name: full.get("name").as_str().unwrap_or("").into(),
        group: full.get("group").as_str().unwrap_or("").into(),
        overlay: full.get("overlay").truthy(),
        ..Default::default()
    };
    for x in full.get("inputs").items() {
        let mut def = validate::to_json_opt(x.get("default")).unwrap_or(Value::Null);
        if def.is_null() && !matches!(x.get("default"), JsVal::Null) {
            def = Value::Null;
        }
        let n = |k: &str| if let JsVal::Number(v) = x.get(k) { *v } else { NAN };
        d.inputs.push(Input {
            key: x.get("key").as_str().unwrap_or("").into(),
            label: x.get("label").as_str().unwrap_or("").into(),
            kind: x.get("type").as_str().unwrap_or("").into(),
            def,
            min: n("min"),
            max: n("max"),
            step: n("step"),
            options: x.get("options").items().iter().map(|o| o.as_str().unwrap_or("").to_string()).collect(),
        });
    }
    for x in full.get("outputs").items() {
        let mut o = Output::default();
        if let JsVal::Object(props) = x {
            for (k, v) in props {
                match k.as_str() {
                    "key" => o.key = v.as_str().unwrap_or("").into(),
                    "label" => o.label = v.as_str().unwrap_or("").into(),
                    "kind" => o.kind = v.as_str().unwrap_or("line").into(),
                    "color" => o.color = v.as_str().unwrap_or("").into(),
                    "lineWidth" => o.line_width = if let JsVal::Number(n) = v { *n as i32 } else { 0 },
                    _ => {
                        if let Some(j) = validate::to_json_opt(v) {
                            o.extra.insert(k.clone(), j);
                        }
                    }
                }
            }
        }
        d.outputs.push(o);
    }
    d.levels = full.get("levels").items().iter().map(|l| l.num()).collect();
    if let JsVal::Object(props) = full {
        for (k, v) in props {
            if ["id", "name", "group", "overlay", "inputs", "outputs", "levels", "calc"].contains(&k.as_str()) {
                continue;
            }
            if let Some(j) = validate::to_json_opt(v) {
                d.extra.insert(k.clone(), j);
            }
        }
    }
    d.custom = true;
    d.file = file.into();
    let h = handle;
    d.calc = Some(Arc::new(move |bars: &[Bar], p: &Params| -> anyhow::Result<IndResult> {
        let id = h.id;
        let bars = bars.to_vec();
        let p = p.clone();
        let _keep = h.clone();
        js::on_js_thread(move || -> Result<IndResult, String> {
            let _k = _keep;
            let Some(e) = engine(id) else { return Err("this custom indicator was unloaded".into()) };
            unsafe {
                let e = &*e;
                let _w = Watch::new(e);
                let c = e.call_calc(&bars, e.from_json(&Value::Object(p)))?;
                let r = e.to_result(c.get(), item_cap(bars.len()));
                if e.timed_out.get() {
                    return Err(too_long(&e.file)); // a getter in the result looped
                }
                let tb = e.too_big.borrow().clone();
                if !tb.is_empty() {
                    return Err(tb);
                }
                Ok(r)
            }
        })?
        .map_err(|e| anyhow::anyhow!(e))
    }));
    d
}

/// Loads a file into a Def without registering it (JS thread). None on failure (info says why).
fn build_here(path: &Path) -> (Option<Def>, Loaded) {
    let mut l = Loaded { file: path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default(), ..Default::default() };
    l.id = id_for(&l.file);
    let root = path.parent().and_then(|p| p.canonicalize().ok()).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let eid = NEXT_ENGINE.fetch_add(1, Ordering::Relaxed);
    unsafe {
        let e = Engine::new(&l.file, root);
        if !e.ok() {
            l.error = "the JavaScript engine could not start".into();
            return (None, l);
        }
        ENGINES.with(|m| m.borrow_mut().insert(eid, e));
        let handle = Arc::new(EngineHandle { id: eid });
        let e = &*engine(eid).unwrap();
        let def = match e.load_module(path) {
            Ok(d) => d,
            Err(err) => {
                l.error = err;
                return (None, l);
            }
        };
        let full;
        {
            let _w = Watch::new(e);
            let id = e.own(js::new_string(e.ctx, &l.id));
            let mut args = [def.get(), id.get()];
            let f = e.own(q::JS_Call(e.ctx, e.full_fn.get(), js::UNDEFINED, 2, args.as_mut_ptr()));
            if f.exception() {
                l.error = e.take_load_error();
                return (None, l);
            }
            let calc = e.own(js::get_prop(e.ctx, f.get(), "calc"));
            if calc.exception() {
                l.error = e.take_load_error();
                return (None, l);
            }
            e.full.set(f.release());
            e.calc.set(calc.release());
            full = e.to_value(e.full.get(), MIN_ITEMS, 0);
            if e.timed_out.get() {
                l.error = too_long(&l.file);
                return (None, l);
            }
        }
        let mut trial = |bars: &[Bar], p: &JsVal| -> Trial {
            let _w = Watch::new(e);
            let bars = bars.to_vec();
            let mut t = Trial::default();
            match e.call_calc(&bars, e.from_value(p)) {
                Ok(v) => t.result = e.to_value(v.get(), item_cap(bars.len()), 0),
                Err(m) => {
                    t.threw = true;
                    t.error = m;
                }
            }
            let tb = e.too_big.borrow().clone();
            if !tb.is_empty() && !e.timed_out.get() {
                // refused before the copy: an error of the trial run
                t.threw = true;
                t.error = tb;
                t.result = JsVal::Undefined;
            }
            t
        };
        l.problems = validate::indicator_problems(&full, &mut trial, true);
        if e.timed_out.get() {
            // not a format problem: say so plainly
            l.problems.clear();
            l.error = too_long(&l.file);
            return (None, l);
        }
        if !l.problems.is_empty() {
            l.error = ind::format_problems(&l.problems);
            return (None, l);
        }
        (Some(to_def(&full, &l.file, handle)), l)
    }
}

/// Loads a file into a Def without registering it (same checks as load_file). Any thread.
pub fn build(path: &Path) -> (Option<Def>, Loaded) {
    let p = path.to_path_buf();
    js::on_js_thread(move || build_here(&p)).unwrap_or_else(|e| (None, Loaded { error: e.to_string(), ..Default::default() }))
}

/// Loads one file and registers it under id_for(file name), replacing an earlier version. A refused file leaves the
/// earlier version (if any) registered, as in the JS. Any thread.
pub fn load_file(path: &Path) -> Loaded {
    let (d, mut l) = build(path);
    let Some(d) = d else { return l };
    // build() ran the format check with its trial calc on the JS definition: don't run calc a second time here.
    let pr = ind::register_indicator(&d, false);
    if !pr.is_empty() {
        l.error = if pr.len() == 1 && pr[0] == "A custom indicator needs an id" { pr[0].clone() } else { ind::format_problems(&pr) };
        l.problems = pr;
    }
    l
}

/// Every *.js file in dir, in name order.
pub fn load_folder(dir: &Path) -> Vec<Loaded> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_file() && p.extension().map(|x| x == "js").unwrap_or(false)).collect())
        .unwrap_or_default();
    files.sort();
    files.iter().map(|p| load_file(p)).collect()
}

/// The problems of a source text without registering anything: the format problems, or one entry with the JS error
/// when the code does not even load. Empty = it would load.
pub fn check(source: &str, file_name: &str) -> Vec<String> {
    let dir = std::env::temp_dir().join(format!("dw-check-{}-{}", std::process::id(), NEXT_ENGINE.fetch_add(1, Ordering::Relaxed)));
    if std::fs::create_dir_all(&dir).is_err() {
        return vec!["could not write a temporary file".into()];
    }
    let name = Path::new(file_name).file_name().map(|f| f.to_string_lossy().into_owned()).filter(|f| !f.is_empty()).unwrap_or_else(|| "check.js".into());
    let path = dir.join(name);
    if std::fs::write(&path, source).is_err() {
        let _ = std::fs::remove_dir_all(&dir);
        return vec!["could not write a temporary file".into()];
    }
    let (_, l) = build(&path);
    let _ = std::fs::remove_dir_all(&dir);
    if !l.problems.is_empty() {
        return l.problems;
    }
    if !l.error.is_empty() {
        return vec![l.error];
    }
    vec![]
}
