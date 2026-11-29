//! Pine Script® in Deepwater (port of src/charts/core/Pine.{h,cpp}): runs a Pine Script v5/v6 source on Deepwater's
//! bars with PineTS (tauri/third_party/pinets, AGPL-3.0, see its SOURCES.md) inside QuickJS-ng, as TradingView runs it: bar
//! by bar, with the series history ([1]), na, var/varip, input.*, plot*, hline, bgcolor, the ta.* / math.* / str.* /
//! array.* / matrix.* / map.* libraries and the drawings (label, line, box, table, polyline).
//!
//! The user's rule (2026-11-18): Pine is the definition, the Rust engine executes. The built-in indicators stay
//! computed by core::ind; tests compare them with their Pine definitions run here.
//!
//! SANDBOX: every run gets a fresh QuickJS runtime on its own thread (16 MB stack), so nothing is shared between
//! scripts or runs. A script reaches no network, no files and no other process: QuickJS's core has no such API and
//! none is added. Limits per run: Options::timeout_ms (the interrupt handler stops the JS), Options::memory_mb.
//!
//! WHAT QUICKJS LACKS, SUPPLIED HERE: Intl.DateTimeFormat (PineTS's only Intl use: a time zone's wall clock and whether
//! summer time applies) backed by chrono-tz; setTimeout (queued, run when the promise jobs are done); console.*.
use crate::core::js::{self, Js};
use crate::core::types::*;
use chrono::{Datelike, Offset, TimeZone, Timelike};
use regex::Regex;
use rquickjs_sys as q;
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

const MAX_LOG: usize = 1000;

/// The embedded PineTS build (tauri/third_party/pinets/pinets.js, as the Qt resource :/pinets/pinets.js).
static BUNDLE: &str = include_str!("../../../../../third_party/pinets/pinets.js");

/// The app's quit stops every run (the interrupt handler reads it).
pub static QUITTING: AtomicBool = AtomicBool::new(false);

#[derive(Clone)]
pub struct Options {
    /// syminfo.tickerid, e.g. "BINANCE:BTCUSDT"
    pub symbol: String,
    /// Pine timeframe ("1", "5", "60", "240", "D", "W", "M", "1S"…); empty = read from the bars' spacing
    pub timeframe: String,
    /// the chart's time zone (IANA id) for time functions and sessions
    pub timezone: String,
    /// input title → value, over the script's defaults
    pub inputs: Map<String, Value>,
    /// strategy() / indicator() arguments replaced, e.g. commission_value
    pub props: Map<String, Value>,
    pub timeout_ms: u64,
    pub memory_mb: usize,
    /// Set to true to stop the run (a superseded request stops instead of running to its end).
    pub cancel: Option<Arc<AtomicBool>>,
}
impl Default for Options {
    fn default() -> Self {
        Options {
            symbol: "DEEPWATER:SYMBOL".into(),
            timeframe: String::new(),
            timezone: "UTC".into(),
            inputs: Map::new(),
            props: Map::new(),
            timeout_ms: 60000,
            memory_mb: 1024,
            cancel: None,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plot {
    /// PineTS's plot key: the title, or "bgcolor#0", "plotshape#1"… for untitled calls
    pub key: String,
    pub title: String,
    /// the call's options: style ("line", "histogram", "shape", "hline", "background", …), color, linewidth…
    pub options: Map<String, Value>,
    /// one per bar, aligned with the bars given; NaN = na; true/false = 1/0
    #[serde(serialize_with = "ser_series")]
    pub values: Series,
    /// per bar colour when the script changes it bar by bar ("" = the plot's colour); else empty
    pub colors: Vec<String>,
    /// plotshape / plotchar / plotarrow: [{ i, value, shape, location, color, text, char }]
    pub points: Vec<Value>,
}
fn ser_series<S: serde::Serializer>(s: &Series, ser: S) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeSeq;
    let mut q = ser.serialize_seq(Some(s.len()))?;
    for &v in s {
        q.serialize_element(&if v.is_finite() { Some(v) } else { None })?;
    }
    q.end()
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PineResult {
    /// empty = the script ran; else the PineTS / JS error
    pub error: String,
    pub plots: Vec<Plot>,
    /// indicator() / strategy() arguments: title, shorttitle, overlay, precision, format…
    pub indicator: Map<String, Value>,
    /// __labels__, __lines__, __boxes__, __linefills__, __polylines__, __tables__ → their items
    pub drawings: Map<String, Value>,
    /// strategy() scripts: PineTS's broker emulator (see the Qt Pine.h); empty for an indicator()
    pub strategy: Map<String, Value>,
    /// console.* and log.* lines, at most 1000
    pub log: Vec<String>,
    /// time of the run itself (without loading PineTS)
    pub ms: f64,
    /// a limit (time, memory) or the cancel flag stopped it
    pub stopped: bool,
}
impl PineResult {
    pub fn ok(&self) -> bool {
        self.error.is_empty()
    }
    pub fn plot(&self, key: &str) -> Option<&Plot> {
        self.plots.iter().find(|p| p.key == key)
    }
}

/// What a source declares, read without running it (PineTS's static scan).
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Script {
    pub error: String,
    /// "indicator", "strategy" or "library"
    pub declaration: String,
    /// [{ id, name, title, type, defval, minval, maxval, step, options, tooltip, group, inline, display }]
    pub inputs: Vec<Value>,
}
impl Script {
    pub fn ok(&self) -> bool {
        self.error.is_empty()
    }
}

pub fn pinets_version() -> &'static str {
    "0.13.1"
}

/// The wall clock of a time zone at a UTC instant, what the Intl shim gives PineTS. weekday 0 = Sunday. dst: the offset
/// is above the lower of the year's January and July offsets. None for an unknown zone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct WallClock {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub weekday: u32,
    pub dst: bool,
}

fn zone(id: &str) -> Option<chrono_tz::Tz> {
    if id == "UTC" || id == "Etc/UTC" {
        return Some(chrono_tz::UTC);
    }
    id.parse::<chrono_tz::Tz>().ok()
}
fn wall_in(z: chrono_tz::Tz, ms: i64) -> Option<(WallClock, i32)> {
    let dt = z.timestamp_millis_opt(ms).single()?;
    let off = dt.offset().fix().local_minus_utc();
    let at = |month: u32| {
        chrono::NaiveDate::from_ymd_opt(dt.year(), month, 1)
            .and_then(|d| d.and_hms_opt(12, 0, 0))
            .map(|n| z.offset_from_utc_datetime(&n).fix().local_minus_utc())
            .unwrap_or(off)
    };
    let w = WallClock {
        year: dt.year(),
        month: dt.month(),
        day: dt.day(),
        hour: dt.hour(),
        minute: dt.minute(),
        second: dt.second(),
        weekday: dt.weekday().num_days_from_sunday(),
        dst: off > at(1).min(at(7)),
    };
    Some((w, off))
}
pub fn wall_clock(timezone: &str, ms_utc: i64) -> Option<WallClock> {
    wall_in(zone(timezone)?, ms_utc).map(|x| x.0)
}

/// What QuickJS lacks (see above): console, setTimeout, Intl.DateTimeFormat. Called with the natives N:
/// N.log(level, text), N.tz(zone, ms) → [year, month, day, hour, minute, second, weekday, dst, offsetSeconds] | null.
const PRELUDE: &str = r##"(function (N) {
"use strict";
const show = (x) => {
  if (typeof x === "string") return x;
  try { const s = JSON.stringify(x); return s === undefined ? String(x) : s; } catch (e) { return String(x); }
};
const line = (level) => (...a) => N.log(level, a.map(show).join(" "));
globalThis.console = { log: line(0), info: line(0), debug: line(0), trace: line(0), warn: line(1), error: line(2) };
const timers = [];
let nextId = 1;
globalThis.setTimeout = (f, ms, ...args) => {
  const id = nextId++;
  if (typeof f === "function") timers.push({ id, run: () => f(...args) });
  return id;
};
globalThis.clearTimeout = (id) => { const i = timers.findIndex((t) => t.id === id); if (i >= 0) timers.splice(i, 1); };
globalThis.__dwNextTimer = () => { const t = timers.shift(); if (!t) return false; t.run(); return true; };
const WD = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const WD_LONG = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MON = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const MON_LONG = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const pad = (n) => String(n).padStart(2, "0");
const FIELDS = ["weekday", "year", "month", "day", "hour", "minute", "second"];
function DateTimeFormat(locale, options) {
  if (!(this instanceof DateTimeFormat)) return new DateTimeFormat(locale, options);
  const o = Object.assign({}, options || {});
  const loc = Array.isArray(locale) ? locale[0] : locale;
  this._locale = loc ? String(loc) : "en-US";
  this._tz = o.timeZone === undefined ? "UTC" : String(o.timeZone);
  if (!N.tz(this._tz, 0)) throw new RangeError("Invalid time zone specified: " + this._tz);
  if (!FIELDS.some((f) => o[f] !== undefined)) { o.year = "numeric"; o.month = "numeric"; o.day = "numeric"; }
  o.h12 = o.hour12 !== undefined ? !!o.hour12 : o.hourCycle !== undefined ? o.hourCycle === "h11" || o.hourCycle === "h12" : !this._locale.startsWith("en-CA");
  this._o = o;
}
DateTimeFormat.prototype.formatToParts = function (when) {
  const ms = when === undefined ? Date.now() : +when;
  if (!Number.isFinite(ms)) throw new RangeError("Invalid time value");
  const w = N.tz(this._tz, ms);
  const o = this._o, out = [];
  const lit = (v) => out.push({ type: "literal", value: v });
  const put = (type, value) => out.push({ type, value: String(value) });
  if (o.weekday) { put("weekday", o.weekday === "long" ? WD_LONG[w[6]] : WD[w[6]]); if (o.year || o.month || o.day || o.hour) lit(", "); }
  const year = o.year === "2-digit" ? pad(w[0] % 100) : String(w[0]);
  const month = o.month === "2-digit" ? pad(w[1]) : o.month === "short" ? MON[w[1] - 1] : o.month === "long" ? MON_LONG[w[1] - 1] : String(w[1]);
  const day = o.day === "2-digit" ? pad(w[2]) : String(w[2]);
  const date = [];
  if (this._locale.startsWith("en-CA")) {
    if (o.year) date.push(["year", year]);
    if (o.month) date.push(["month", month]);
    if (o.day) date.push(["day", day]);
    date.forEach(([t, v], i) => { if (i) lit("-"); put(t, v); });
  } else {
    if (o.month) date.push(["month", month]);
    if (o.day) date.push(["day", day]);
    if (o.year) date.push(["year", year]);
    date.forEach(([t, v], i) => { if (i) lit("/"); put(t, v); });
  }
  if (o.hour || o.minute || o.second) {
    if (date.length) lit(", ");
    const time = [];
    if (o.hour) time.push(["hour", o.h12 ? String(w[3] % 12 || 12) : pad(w[3])]);
    if (o.minute) time.push(["minute", o.hour || o.minute === "2-digit" ? pad(w[4]) : String(w[4])]);
    if (o.second) time.push(["second", o.hour || o.minute || o.second === "2-digit" ? pad(w[5]) : String(w[5])]);
    time.forEach(([t, v], i) => { if (i) lit(":"); put(t, v); });
    if (o.hour && o.h12) { lit(" "); put("dayPeriod", w[3] < 12 ? "AM" : "PM"); }
  }
  if (o.timeZoneName) {
    if (out.length) lit(" ");
    const off = w[8], utc = this._tz === "UTC" || this._tz === "Etc/UTC";
    if (o.timeZoneName === "long") put("timeZoneName", utc ? "Coordinated Universal Time" : w[7] ? "Daylight Time" : "Standard Time");
    else {
      const a = Math.abs(off), h = Math.floor(a / 3600), m = Math.floor((a % 3600) / 60);
      put("timeZoneName", off === 0 ? (utc ? "UTC" : "GMT") : "GMT" + (off < 0 ? "-" : "+") + h + (m ? ":" + pad(m) : ""));
    }
  }
  return out;
};
DateTimeFormat.prototype.format = function (when) { return this.formatToParts(when).map((p) => p.value).join(""); };
DateTimeFormat.prototype.resolvedOptions = function () {
  const r = Object.assign({}, this._o, { locale: this._locale, timeZone: this._tz, calendar: "gregory", numberingSystem: "latn" });
  delete r.h12;
  return r;
};
DateTimeFormat.supportedLocalesOf = (l) => (l === undefined ? [] : [].concat(l));
globalThis.Intl = { DateTimeFormat };
})"##;

/// One run: hands Deepwater's bars to PineTS, packs the plots into Float64Arrays (meta as JSON).
const RUNNER: &str = r##"(function () {
"use strict";
const safe = (x) => {
  try {
    const s = JSON.stringify(x, (k, v) => (typeof v === "bigint" ? String(v) : typeof v === "function" ? undefined : v));
    return s === undefined ? null : JSON.parse(s);
  } catch (e) { return null; }
};
globalThis.__dwRun = async function (source, buf, meta) {
  const a = new Float64Array(buf), n = a.length / 6, step = meta.stepMs;
  const candles = new Array(n);
  for (let i = 0; i < n; i++) {
    const t = a[i * 6] * 1000, next = i + 1 < n ? a[(i + 1) * 6] * 1000 : t + step;
    candles[i] = { openTime: t, open: a[i * 6 + 1], high: a[i * 6 + 2], low: a[i * 6 + 3], close: a[i * 6 + 4],
                   volume: a[i * 6 + 5], closeTime: Math.min(next, t + step) - 1 };
  }
  const pine = new PineTSLib.PineTS(candles, meta.symbol, meta.timeframe);
  if (meta.timezone) pine.setTimezone(meta.timezone);
  const ind = new PineTSLib.Indicator(source, meta.inputs || {});
  for (const [k, v] of Object.entries(meta.props || {})) ind.prop[k] = v;
  const ctx = await pine.run(ind);
  const index = new Map();
  for (let i = 0; i < n; i++) index.set(candles[i].openTime, i);
  const plots = [], arrays = [], colors = [], drawings = {};
  for (const [key, p] of Object.entries(ctx.plots || {})) {
    const data = (p && p.data) || [];
    if (key.startsWith("__") && key.endsWith("__")) {
      drawings[key] = data.length ? safe(data[data.length - 1].value) : [];
      continue;
    }
    const v = new Float64Array(n).fill(NaN);
    const options = safe(p.options || {}) || {};
    const col = new Array(n).fill("");
    let first, varies = false;
    for (let j = 0; j < data.length; j++) {
      const d = data[j];
      const i = index.has(d.time) ? index.get(d.time) : data.length === n ? j : -1;
      if (i < 0) continue;
      const x = d.value;
      v[i] = typeof x === "number" ? x : x === true ? 1 : x === false ? 0 : NaN;
      const c = d.options ? d.options.color : undefined;
      if (c === undefined) continue;
      col[i] = c == null ? "na" : String(c);
      if (first === undefined) first = col[i]; else if (col[i] !== first) varies = true;
    }
    if (!varies && first !== undefined && first !== "na" && options.color == null) options.color = first;
    const style = String(options.style || "").replace(/^style_/, "");
    let points = null;
    if (style === "shape" || style === "char" || style === "arrow") {
      points = [];
      for (let j = 0; j < data.length; j++) {
        const d = data[j];
        const i = index.has(d.time) ? index.get(d.time) : data.length === n ? j : -1;
        const x = d.value;
        if (i < 0 || x == null || x === false || x === 0 || (typeof x === "number" && !Number.isFinite(x))) continue;
        points.push(Object.assign({ i, value: typeof x === "number" ? x : 1 }, safe(d.options || {}) || {}));
      }
    }
    plots.push({ key, title: p.title == null ? key : String(p.title), options, points });
    arrays.push(v);
    colors.push(varies ? col : null);
  }
  for (const w of ctx.warnings || []) console.warn("warning: " + (typeof w === "string" ? w : (w && w.message) || JSON.stringify(w)));
  let strategy = null;
  const st = ctx.strategy;
  if (st && (st.closedtrades || st.opentrades)) {
    const trade = (t) => ({ entry_id: t.entry_id, entry_comment: t.entry_comment, entry_price: t.entry_price,
                            entry_bar_index: t.entry_bar_index, entry_time: t.entry_time, size: t.size,
                            commission: t.commission, entry_commission: t._entry_commission, exit_price: t.exit_price,
                            exit_bar_index: t.exit_bar_index, exit_time: t.exit_time, exit_id: t.exit_id,
                            exit_comment: t.exit_comment, profit: t.profit, status: t.status });
    strategy = safe({ config: st.config || {}, closedtrades: (st.closedtrades || []).map(trade),
                      opentrades: (st.opentrades || []).map(trade), initial_capital: st.initial_capital,
                      equity: st.equity, netprofit: st.netprofit, openprofit: st.openprofit,
                      grossprofit: st.grossprofit, grossloss: st.grossloss, max_drawdown: st.max_drawdown,
                      wintrades: st.wintrades, losstrades: st.losstrades, eventrades: st.eventrades,
                      position_size: st.position_size, account_currency: st.account_currency });
  }
  return { meta: JSON.stringify({ plots, indicator: safe(ctx.indicator || {}) || {}, drawings, strategy }), arrays, colors };
};
globalThis.__dwDescribe = function (source) {
  const ind = new PineTSLib.Indicator(source);
  return JSON.stringify({ declaration: ind.getDeclarationType() || "", inputs: safe(ind.getInputsMeta() || []) || [] });
};
})"##;

/// The state of one run, reachable from the natives through the context's opaque pointer.
struct Run {
    rt: *mut q::JSRuntime,
    ctx: *mut q::JSContext,
    deadline: Instant,
    timed_out: bool,
    cancelled: bool,
    cancel: Option<Arc<AtomicBool>>,
    log: Vec<String>,
    dropped: usize,
}

unsafe extern "C" fn interrupt(_rt: *mut q::JSRuntime, opaque: *mut c_void) -> i32 {
    let r = &mut *(opaque as *mut Run);
    if Instant::now() > r.deadline {
        r.timed_out = true;
        return 1;
    }
    if QUITTING.load(Ordering::Relaxed) || r.cancel.as_ref().map(|c| c.load(Ordering::Relaxed)).unwrap_or(false) {
        r.cancelled = true;
        return 1;
    }
    0
}
unsafe extern "C" fn n_log(c: *mut q::JSContext, _this: q::JSValue, argc: i32, argv: *mut q::JSValue) -> q::JSValue {
    let r = &mut *(q::JS_GetContextOpaque(c) as *mut Run);
    if argc < 2 {
        return js::UNDEFINED;
    }
    let args = std::slice::from_raw_parts(argv, argc as usize);
    let mut level: i32 = 0;
    q::JS_ToInt32(c, &mut level, args[0]);
    if r.log.len() >= MAX_LOG {
        r.dropped += 1;
        return js::UNDEFINED;
    }
    let text = js::to_string(c, args[1]);
    r.log.push(if level >= 2 { format!("error: {text}") } else { text });
    js::UNDEFINED
}
unsafe extern "C" fn n_tz(c: *mut q::JSContext, _this: q::JSValue, argc: i32, argv: *mut q::JSValue) -> q::JSValue {
    if argc < 2 {
        return js::NULL;
    }
    let args = std::slice::from_raw_parts(argv, argc as usize);
    let mut ms = 0.0;
    if q::JS_ToFloat64(c, &mut ms, args[1]) < 0 {
        return js::EXCEPTION;
    }
    if !ms.is_finite() || ms.abs() > 8.64e15 {
        return js::NULL;
    }
    let id = js::to_string(c, args[0]);
    let Some(z) = zone(&id) else { return js::NULL };
    let Some((w, off)) = wall_in(z, ms.floor() as i64) else { return js::NULL };
    let v = [w.year, w.month as i32, w.day as i32, w.hour as i32, w.minute as i32, w.second as i32, w.weekday as i32, w.dst as i32, off];
    let a = q::JS_NewArray(c);
    for (i, x) in v.iter().enumerate() {
        q::JS_SetPropertyUint32(c, a, i as u32, js::int_val(*x));
    }
    a
}

impl Run {
    unsafe fn new(o: &Options) -> Box<Run> {
        let mut r = Box::new(Run {
            rt: std::ptr::null_mut(),
            ctx: std::ptr::null_mut(),
            deadline: Instant::now() + Duration::from_secs(30),
            timed_out: false,
            cancelled: false,
            cancel: o.cancel.clone(),
            log: vec![],
            dropped: 0,
        });
        let rt = q::JS_NewRuntime();
        if rt.is_null() {
            return r;
        }
        r.rt = rt;
        let opaque = &mut *r as *mut Run as *mut c_void;
        q::JS_SetMemoryLimit(rt, (o.memory_mb.max(16) << 20) as _);
        q::JS_SetMaxStackSize(rt, js::JS_STACK_LIMIT as _);
        q::JS_SetInterruptHandler(rt, Some(interrupt), opaque);
        let ctx = q::JS_NewContext(rt);
        if !ctx.is_null() {
            q::JS_SetContextOpaque(ctx, opaque);
        }
        r.ctx = ctx;
        r
    }
    unsafe fn str(&self, v: q::JSValue) -> String {
        js::to_string(self.ctx, v)
    }
    /// The text of a thrown value: its message (Error) or String(value)
    unsafe fn error_text(&self, e: q::JSValue) -> String {
        if q::JS_IsError(e) {
            let m = Js::new(self.ctx, js::get_prop(self.ctx, e, "message"));
            let s = self.str(m.get());
            if !s.is_empty() {
                return s;
            }
        }
        self.str(e)
    }
    unsafe fn exception(&self) -> String {
        let e = Js::new(self.ctx, q::JS_GetException(self.ctx));
        self.error_text(e.get())
    }
    unsafe fn eval(&self, code: &str, name: &str) -> Result<Js, String> {
        let r = js::eval_bytes(self.ctx, code.as_bytes(), name, q::JS_EVAL_TYPE_GLOBAL);
        if q::JS_IsException(r) {
            return Err(self.exception());
        }
        Ok(Js::new(self.ctx, r))
    }
    /// Runs the promise jobs, then one queued timer at a time, until p settles or nothing is left to run
    unsafe fn settle(&self, p: q::JSValue) -> Result<(), String> {
        loop {
            loop {
                let mut jc: *mut q::JSContext = std::ptr::null_mut();
                let k = q::JS_ExecutePendingJob(self.rt, &mut jc);
                if k == 0 {
                    break;
                }
                if k < 0 {
                    return Err(self.exception());
                }
            }
            if q::JS_PromiseState(self.ctx, p) != q::JSPromiseStateEnum_JS_PROMISE_PENDING {
                return Ok(());
            }
            let g = Js::new(self.ctx, q::JS_GetGlobalObject(self.ctx));
            let f = Js::new(self.ctx, js::get_prop(self.ctx, g.get(), "__dwNextTimer"));
            let ran = Js::new(self.ctx, q::JS_Call(self.ctx, f.get(), js::UNDEFINED, 0, std::ptr::null_mut()));
            if ran.exception() {
                return Err(self.exception());
            }
            if q::JS_ToBool(self.ctx, ran.get()) != 1 {
                return Err("The script never finished (it waits for something that never comes).".into());
            }
        }
    }
    /// The prelude, PineTS and the runner loaded.
    unsafe fn boot(&self) -> Result<(), String> {
        let prelude = self.eval(PRELUDE, "<deepwater-prelude>")?;
        let natives = Js::new(self.ctx, q::JS_NewObject(self.ctx));
        js::set_prop(self.ctx, natives.get(), "log", js::new_fn(self.ctx, n_log, "log", 2));
        js::set_prop(self.ctx, natives.get(), "tz", js::new_fn(self.ctx, n_tz, "tz", 2));
        let mut a = [natives.get()];
        let v = Js::new(self.ctx, q::JS_Call(self.ctx, prelude.get(), js::UNDEFINED, 1, a.as_mut_ptr()));
        if v.exception() {
            return Err(self.exception());
        }
        drop(self.eval(BUNDLE, "pinets.js")?);
        let runner = self.eval(RUNNER, "<deepwater-runner>")?;
        let v = Js::new(self.ctx, q::JS_Call(self.ctx, runner.get(), js::UNDEFINED, 0, std::ptr::null_mut()));
        if v.exception() {
            return Err(self.exception());
        }
        Ok(())
    }
}
impl Drop for Run {
    fn drop(&mut self) {
        unsafe {
            if !self.ctx.is_null() {
                q::JS_FreeContext(self.ctx);
            }
            if !self.rt.is_null() {
                q::JS_FreeRuntime(self.rt);
            }
        }
    }
}

fn step_seconds(tf: &str) -> f64 {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"^(\d*)([SDWM]?)$").unwrap());
    let Some(m) = re.captures(tf) else { return 60.0 };
    let n = if m[1].is_empty() { 1.0 } else { m[1].parse::<f64>().unwrap_or(1.0) };
    match &m[2] {
        "S" => n,
        "D" => n * 86400.0,
        "W" => n * 7.0 * 86400.0,
        "M" => n * 31.0 * 86400.0,
        _ => n * 60.0,
    }
}

unsafe fn typed(ctx: *mut q::JSContext, v: q::JSValue, n: usize) -> Series {
    let mut out = vec![NAN; n];
    let (mut off, mut len, mut bpe): (usize, usize, usize) = (0, 0, 0);
    let ab = q::JS_GetTypedArrayBuffer(ctx, v, &mut off as *mut usize as *mut _, &mut len as *mut usize as *mut _, &mut bpe as *mut usize as *mut _);
    if q::JS_IsException(ab) {
        q::JS_FreeValue(ctx, q::JS_GetException(ctx));
        return out;
    }
    let mut size: usize = 0;
    let p = q::JS_GetArrayBuffer(ctx, &mut size as *mut usize as *mut _, ab);
    if !p.is_null() && bpe == 8 && off + len <= size {
        let count = (len / 8).min(n);
        std::ptr::copy_nonoverlapping(p.add(off) as *const f64, out.as_mut_ptr(), count);
    }
    q::JS_FreeValue(ctx, ab);
    out
}

/// The Pine timeframe of bars from their spacing (the smallest gap): "1S"…, "1"…"720", "D", "W", "M" ("" for < 2 bars).
pub fn timeframe_of(bars: &[Bar]) -> String {
    let mut g: i64 = 0;
    for i in 1..bars.len() {
        let d = bars[i].time - bars[i - 1].time;
        if d > 0 && (g == 0 || d < g) {
            g = d;
        }
    }
    if g <= 0 {
        return String::new();
    }
    if g < 60 {
        return format!("{g}S");
    }
    if g < 86400 {
        return (g / 60).to_string();
    }
    if g < 7 * 86400 {
        return if g / 86400 == 1 { "D".into() } else { format!("{}D", g / 86400) };
    }
    if g < 28 * 86400 {
        return if g / (7 * 86400) == 1 { "W".into() } else { format!("{}W", g / (7 * 86400)) };
    }
    let m = 1.max((g + 15 * 86400) / (30 * 86400));
    if m == 1 {
        "M".into()
    } else {
        format!("{m}M")
    }
}

/// A Charts timeframe ("1m", "4h", "1D", "1W", "1M"…) to the Pine one ("" if unknown).
pub fn timeframe_from_charts(tf: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"^(\d+)(s|m|h|D|W|M)$").unwrap());
    let Some(m) = re.captures(tf) else { return String::new() };
    let n: i64 = m[1].parse().unwrap_or(0);
    if n <= 0 || n > 1_000_000 {
        return String::new();
    }
    match &m[2] {
        "s" => format!("{n}S"),
        "m" => n.to_string(),
        "h" => (n * 60).to_string(),
        u => {
            if n == 1 {
                u.to_string()
            } else {
                format!("{n}{u}")
            }
        }
    }
}

fn describe_here(source: &str) -> Script {
    let mut out = Script::default();
    unsafe {
        let r = Run::new(&Options::default());
        if r.ctx.is_null() {
            out.error = "Couldn't start the Pine Script engine.".into();
            return out;
        }
        if let Err(e) = r.boot() {
            out.error = format!("Couldn't load PineTS: {e}");
            return out;
        }
        let arg = Js::new(r.ctx, js::new_string(r.ctx, source));
        let g = Js::new(r.ctx, q::JS_GetGlobalObject(r.ctx));
        let f = Js::new(r.ctx, js::get_prop(r.ctx, g.get(), "__dwDescribe"));
        let mut a = [arg.get()];
        let v = Js::new(r.ctx, q::JS_Call(r.ctx, f.get(), js::UNDEFINED, 1, a.as_mut_ptr()));
        if v.exception() {
            out.error = r.exception();
        } else {
            let m: Value = serde_json::from_str(&r.str(v.get())).unwrap_or(Value::Null);
            out.declaration = m["declaration"].as_str().unwrap_or("").into();
            out.inputs = m["inputs"].as_array().cloned().unwrap_or_default();
        }
    }
    out
}

/// What a source declares, read without running it. Any thread (runs on its own big-stack thread).
pub fn describe(source: &str) -> Script {
    let s = source.to_string();
    js::with_big_stack(move || describe_here(&s))
}

fn run_here(source: &str, bars: &[Bar], options: &Options) -> PineResult {
    let mut res = PineResult::default();
    if bars.is_empty() {
        res.error = "No bars to run the script on.".into();
        return res;
    }
    unsafe {
        let mut r = Run::new(options);
        if r.ctx.is_null() {
            res.error = "Couldn't start the Pine Script engine.".into();
            return res;
        }
        let timeout = options.timeout_ms.max(100);
        // Loading PineTS gets its own clock (a fixed cost), the script the configured one
        r.deadline = Instant::now() + Duration::from_secs(30);
        if let Err(e) = r.boot() {
            res.stopped = r.cancelled;
            res.error = if r.cancelled { "The script was stopped.".into() } else { format!("Couldn't load PineTS: {e}") };
            return res;
        }
        // the bars, 6 doubles each, and the run's settings
        let mut buf: Vec<f64> = Vec::with_capacity(bars.len() * 6);
        for b in bars {
            buf.extend_from_slice(&[b.time as f64, b.open, b.high, b.low, b.close, b.volume]);
        }
        let tf = if options.timeframe.is_empty() { timeframe_of(bars) } else { options.timeframe.clone() };
        let tf = if tf.is_empty() { "D".to_string() } else { tf };
        let meta = json!({ "symbol": options.symbol, "timeframe": tf,
            "timezone": if options.timezone.is_empty() { "UTC" } else { &options.timezone },
            "inputs": options.inputs, "props": options.props, "stepMs": step_seconds(&tf) * 1000.0 });
        let meta_json = meta.to_string();
        let mut args = [
            js::new_string(r.ctx, source),
            q::JS_NewArrayBufferCopy(r.ctx, buf.as_ptr() as *const u8, (buf.len() * 8) as _),
            {
                let c = js::cstr(&meta_json);
                let n = js::cstr("<meta>");
                q::JS_ParseJSON(r.ctx, c.as_ptr(), meta_json.len() as _, n.as_ptr())
            },
        ];
        let g = Js::new(r.ctx, q::JS_GetGlobalObject(r.ctx));
        let f = Js::new(r.ctx, js::get_prop(r.ctx, g.get(), "__dwRun"));
        let t0 = Instant::now();
        r.deadline = t0 + Duration::from_millis(timeout);
        let promise = Js::new(r.ctx, q::JS_Call(r.ctx, f.get(), js::UNDEFINED, 3, args.as_mut_ptr()));
        for a in args {
            q::JS_FreeValue(r.ctx, a);
        }
        let fail = |res: &mut PineResult, r: &Run, why: String| {
            let oom = why.contains("out of memory");
            res.stopped = r.timed_out || r.cancelled || oom;
            res.error = if r.cancelled {
                "The script was stopped.".into()
            } else if r.timed_out {
                format!("The script took too long (stopped after {} s).", crate::core::types::qt_number(timeout as f64 / 1000.0))
            } else if oom {
                format!("The script used more than {} MB of memory.", options.memory_mb)
            } else {
                why
            };
        };
        if promise.exception() {
            let e = r.exception();
            fail(&mut res, &r, e);
        } else if let Err(e) = r.settle(promise.get()) {
            fail(&mut res, &r, e);
        } else if q::JS_PromiseState(r.ctx, promise.get()) == q::JSPromiseStateEnum_JS_PROMISE_REJECTED {
            let why = Js::new(r.ctx, q::JS_PromiseResult(r.ctx, promise.get()));
            let e = r.error_text(why.get());
            fail(&mut res, &r, e);
        } else {
            let out = Js::new(r.ctx, q::JS_PromiseResult(r.ctx, promise.get()));
            let meta_v = Js::new(r.ctx, js::get_prop(r.ctx, out.get(), "meta"));
            let m: Value = serde_json::from_str(&r.str(meta_v.get())).unwrap_or(Value::Null);
            let arrays = Js::new(r.ctx, js::get_prop(r.ctx, out.get(), "arrays"));
            let colors = Js::new(r.ctx, js::get_prop(r.ctx, out.get(), "colors"));
            for (i, p) in m["plots"].as_array().cloned().unwrap_or_default().iter().enumerate() {
                let mut plot = Plot {
                    key: p["key"].as_str().unwrap_or("").into(),
                    title: p["title"].as_str().unwrap_or("").into(),
                    options: p["options"].as_object().cloned().unwrap_or_default(),
                    points: p["points"].as_array().cloned().unwrap_or_default(),
                    ..Default::default()
                };
                let a = Js::new(r.ctx, q::JS_GetPropertyUint32(r.ctx, arrays.get(), i as u32));
                plot.values = typed(r.ctx, a.get(), bars.len());
                let c = Js::new(r.ctx, q::JS_GetPropertyUint32(r.ctx, colors.get(), i as u32));
                if q::JS_IsObject(c.get()) {
                    plot.colors.reserve(bars.len());
                    for k in 0..bars.len() {
                        let s = Js::new(r.ctx, q::JS_GetPropertyUint32(r.ctx, c.get(), k as u32));
                        plot.colors.push(r.str(s.get()));
                    }
                }
                res.plots.push(plot);
            }
            res.indicator = m["indicator"].as_object().cloned().unwrap_or_default();
            res.strategy = m["strategy"].as_object().cloned().unwrap_or_default();
            res.drawings = m["drawings"].as_object().cloned().unwrap_or_default();
        }
        drop(promise);
        drop(f);
        drop(g);
        res.ms = t0.elapsed().as_secs_f64() * 1000.0;
        res.log = std::mem::take(&mut r.log);
        if r.dropped > 0 {
            res.log.push(format!("({} more lines not kept)", r.dropped));
        }
    }
    res
}

/// Runs a source on bars (oldest first, Unix seconds). Any thread: the run gets its own 16 MB-stack thread.
pub fn run(source: &str, bars: &[Bar], options: &Options) -> PineResult {
    let (s, b, o) = (source.to_string(), bars.to_vec(), options.clone());
    js::with_big_stack(move || run_here(&s, &b, &o))
}

/// Stops every run (at the app's quit).
pub fn stop_runs_for_quit() {
    QUITTING.store(true, Ordering::Relaxed);
}
