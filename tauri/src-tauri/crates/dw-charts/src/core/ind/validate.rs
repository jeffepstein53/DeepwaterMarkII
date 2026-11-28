//! Port of quant-terminal public/lib/indicators.js (MIT, Copyright (c) 2026 Lewis Jackson) through the Qt port
//! src/charts/core/IndicatorsValidate.{h,cpp}: the custom indicator format check (indicatorProblems,
//! validateIndicator). The JS check looks at the JS types of a definition object (typeof, Array.isArray,
//! Number.isInteger ...), so it runs on a small JS value tree: a Rust Def is turned into the object it stands for
//! (from_def), a custom file's object is read from QuickJS (custom_js) as it is. Both get the same messages.
use super::*;
use regex::Regex;

#[derive(Clone, Debug, Default)]
pub enum JsVal {
    #[default]
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    Str(String),
    Array(Vec<JsVal>),
    /// own enumerable properties, in order
    Object(Vec<(String, JsVal)>),
    Function(Vec<(String, JsVal)>),
}

static UNDEF: JsVal = JsVal::Undefined;

impl JsVal {
    pub fn object() -> JsVal {
        JsVal::Object(vec![])
    }
    /// obj[k]; undefined when absent or not an object
    pub fn get(&self, k: &str) -> &JsVal {
        match self {
            JsVal::Object(p) | JsVal::Function(p) => p.iter().find(|(x, _)| x == k).map(|(_, v)| v).unwrap_or(&UNDEF),
            _ => &UNDEF,
        }
    }
    pub fn set(&mut self, k: &str, v: JsVal) {
        if let JsVal::Object(p) | JsVal::Function(p) = self {
            if let Some(e) = p.iter_mut().find(|(x, _)| x == k) {
                e.1 = v;
            } else {
                p.push((k.to_string(), v));
            }
        }
    }
    pub fn is_undefined(&self) -> bool {
        matches!(self, JsVal::Undefined)
    }
    /// JS ToBoolean
    pub fn truthy(&self) -> bool {
        match self {
            JsVal::Undefined | JsVal::Null => false,
            JsVal::Bool(b) => *b,
            JsVal::Number(n) => *n != 0.0 && !n.is_nan(),
            JsVal::Str(s) => !s.is_empty(),
            _ => true,
        }
    }
    pub fn is_finite_number(&self) -> bool {
        matches!(self, JsVal::Number(n) if n.is_finite())
    }
    pub fn is_integer(&self) -> bool {
        matches!(self, JsVal::Number(n) if n.is_finite() && n.trunc() == *n)
    }
    /// typeof x === "object"
    pub fn typeof_object(&self) -> bool {
        matches!(self, JsVal::Null | JsVal::Array(_) | JsVal::Object(_))
    }
    pub fn as_str(&self) -> Option<&str> {
        if let JsVal::Str(s) = self {
            Some(s)
        } else {
            None
        }
    }
    pub fn items(&self) -> &[JsVal] {
        if let JsVal::Array(a) = self {
            a
        } else {
            &[]
        }
    }
    pub fn num(&self) -> f64 {
        if let JsVal::Number(n) = self {
            *n
        } else {
            NAN
        }
    }
}

pub fn from_json(v: &Value) -> JsVal {
    match v {
        Value::Null => JsVal::Null,
        Value::Bool(b) => JsVal::Bool(*b),
        Value::Number(n) => JsVal::Number(n.as_f64().unwrap_or(NAN)),
        Value::String(s) => JsVal::Str(s.clone()),
        Value::Array(a) => JsVal::Array(a.iter().map(from_json).collect()),
        Value::Object(o) => JsVal::Object(o.iter().map(|(k, v)| (k.clone(), from_json(v))).collect()),
    }
}

/// Functions and undefined → None (left out of objects, null in arrays as JSON.stringify writes them).
pub fn to_json_opt(v: &JsVal) -> Option<Value> {
    Some(match v {
        JsVal::Undefined | JsVal::Function(_) => return None,
        JsVal::Null => Value::Null,
        JsVal::Bool(b) => Value::Bool(*b),
        JsVal::Number(n) => jnum(*n),
        JsVal::Str(s) => Value::String(s.clone()),
        JsVal::Array(a) => Value::Array(a.iter().map(|x| to_json_opt(x).unwrap_or(Value::Null)).collect()),
        JsVal::Object(p) => {
            let mut o = Map::new();
            for (k, x) in p {
                if let Some(j) = to_json_opt(x) {
                    o.insert(k.clone(), j);
                }
            }
            Value::Object(o)
        }
    })
}
pub fn to_json(v: &JsVal) -> Value {
    to_json_opt(v).unwrap_or(Value::Null)
}

/// The JS object a Rust Def stands for (calc becomes a Function).
pub fn from_def(d: &Def) -> JsVal {
    let mut o = JsVal::object();
    if !d.id.is_empty() {
        o.set("id", JsVal::Str(d.id.clone()));
    }
    o.set("name", JsVal::Str(d.name.clone()));
    if !d.group.is_empty() {
        o.set("group", JsVal::Str(d.group.clone()));
    }
    o.set("overlay", JsVal::Bool(d.overlay));
    let mut inputs = vec![];
    for i in &d.inputs {
        let mut x = JsVal::object();
        x.set("key", JsVal::Str(i.key.clone()));
        if !i.label.is_empty() {
            x.set("label", JsVal::Str(i.label.clone()));
        }
        x.set("type", JsVal::Str(i.kind.clone()));
        x.set("default", from_json(&i.def));
        if !i.min.is_nan() {
            x.set("min", JsVal::Number(i.min));
        }
        if !i.max.is_nan() {
            x.set("max", JsVal::Number(i.max));
        }
        if !i.step.is_nan() {
            x.set("step", JsVal::Number(i.step));
        }
        if i.kind == "select" || !i.options.is_empty() {
            x.set("options", JsVal::Array(i.options.iter().map(|s| JsVal::Str(s.clone())).collect()));
        }
        inputs.push(x);
    }
    o.set("inputs", JsVal::Array(inputs));
    let mut outputs = vec![];
    for out in &d.outputs {
        let mut x = JsVal::object();
        x.set("key", JsVal::Str(out.key.clone()));
        if !out.label.is_empty() {
            x.set("label", JsVal::Str(out.label.clone()));
        }
        if !out.kind.is_empty() {
            x.set("kind", JsVal::Str(out.kind.clone()));
        }
        if !out.color.is_empty() {
            x.set("color", JsVal::Str(out.color.clone()));
        }
        if out.line_width != 0 {
            x.set("lineWidth", JsVal::Number(out.line_width as f64));
        }
        for (k, v) in &out.extra {
            x.set(k, from_json(v));
        }
        outputs.push(x);
    }
    o.set("outputs", JsVal::Array(outputs));
    if !d.levels.is_empty() {
        o.set("levels", JsVal::Array(d.levels.iter().map(|&l| JsVal::Number(l)).collect()));
    }
    for (k, v) in &d.extra {
        o.set(k, from_json(v));
    }
    if d.calc.is_some() {
        o.set("calc", JsVal::Function(vec![]));
    }
    o
}

/// The JS object a calc returning r would have returned.
pub fn from_result(r: &IndResult) -> JsVal {
    let mut o = JsVal::object();
    for k in r.ordered_keys() {
        if let Some(s) = r.series.get(&k) {
            o.set(&k, JsVal::Array(s.iter().map(|&v| JsVal::Number(v)).collect()));
            continue;
        }
        match k.as_str() {
            "markers" => {
                let a = r
                    .markers
                    .iter()
                    .map(|m| {
                        let mut x = JsVal::object();
                        x.set("time", JsVal::Number(m.time as f64));
                        x.set("position", JsVal::Str(m.position.clone()));
                        x.set("shape", JsVal::Str(m.shape.clone()));
                        if !m.color.is_empty() {
                            x.set("color", JsVal::Str(m.color.clone()));
                        }
                        if !m.text.is_empty() {
                            x.set("text", JsVal::Str(m.text.clone()));
                        }
                        for (k, v) in &m.extra {
                            x.set(k, from_json(v));
                        }
                        x
                    })
                    .collect();
                o.set(&k, JsVal::Array(a));
            }
            "barColors" | "colors" => {
                let src = if k == "colors" { &r.colors } else { &r.bar_colors };
                o.set(&k, JsVal::Array(src.iter().map(|c| if c.is_empty() { JsVal::Null } else { JsVal::Str(c.clone()) }).collect()));
            }
            "breaks" => o.set(&k, JsVal::Array(r.breaks.iter().map(|&b| JsVal::Bool(b)).collect())),
            "volumeProfile" => o.set(&k, from_json(&Value::Object(r.volume_profile.clone()))),
            "sessionProfile" => o.set(&k, from_json(&Value::Object(r.session_profile.clone()))),
            "error" => o.set(&k, JsVal::Str(r.error.clone())),
            "pending" => o.set(&k, JsVal::Bool(r.pending)),
            _ => {
                if let Some(v) = r.extra.get(&k) {
                    o.set(&k, from_json(v));
                }
            }
        }
    }
    o
}

/// The trial run: call calc(bars, p, ta); what it returned, or that it threw and the error's message.
#[derive(Default)]
pub struct Trial {
    pub result: JsVal,
    pub threw: bool,
    pub error: String,
}

const INPUT_TYPES: [&str; 5] = ["int", "float", "select", "source", "time"];
const PRICE_FIELDS: [&str; 9] = ["close", "open", "high", "low", "hl2", "hlc3", "ohlc4", "hlcc4", "volume"];
const MARKER_POSITIONS: [&str; 3] = ["aboveBar", "belowBar", "inBar"];
const MARKER_SHAPES: [&str; 4] = ["arrowUp", "arrowDown", "circle", "square"];

fn key_ok(k: &JsVal) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new("^[A-Za-z][A-Za-z0-9_]*$").unwrap());
    k.as_str().map(|s| re.is_match(s)).unwrap_or(false)
}
fn in_list(v: &JsVal, list: &[&str]) -> bool {
    v.as_str().map(|s| list.contains(&s)).unwrap_or(false)
}
/// `${at}` for an input or output: its key in quotes when it has a text key, else its 1-based position.
fn at_of(what: &str, x: &JsVal, k: usize) -> String {
    match x.get("key") {
        JsVal::Str(s) => format!("{what} \"{s}\""),
        _ => format!("{what} {}", k + 1),
    }
}

/// JS indicatorProblems(def, { run }).
pub fn indicator_problems(def: &JsVal, trial: &mut dyn FnMut(&[Bar], &JsVal) -> Trial, run: bool) -> Vec<String> {
    let mut problems: Vec<String> = vec![];
    if !matches!(def, JsVal::Object(_)) {
        return vec!["the file must `export default { name, calc(bars, p, ta) { ... } }`".into()];
    }
    match def.get("name") {
        JsVal::Str(s) if !s.trim().is_empty() => {
            if s.encode_utf16().count() > 80 {
                problems.push("its `name` is longer than 80 characters".into());
            }
        }
        _ => problems.push("it needs a `name` (text)".into()),
    }
    if !matches!(def.get("calc"), JsVal::Function(_)) {
        problems.push("it needs a `calc(bars, p, ta)` function".into());
    }
    let overlay = def.get("overlay");
    if !overlay.is_undefined() && !matches!(overlay, JsVal::Bool(_)) {
        problems.push("`overlay` must be true or false".into());
    }

    let mut inputs = def.get("inputs").clone(); // def.inputs ?? []
    if matches!(inputs, JsVal::Undefined | JsVal::Null) {
        inputs = JsVal::Array(vec![]);
    }
    let mut seen: Vec<String> = vec![];
    if !matches!(inputs, JsVal::Array(_)) {
        problems.push("`inputs` must be a list".into());
    } else {
        for (k, inp) in inputs.items().iter().enumerate() {
            let at = at_of("input", inp, k);
            if !inp.truthy() || !inp.typeof_object() {
                problems.push(format!("{at}: must be an object like {{ key, type, default }}"));
                continue;
            }
            let key = inp.get("key");
            if !key_ok(key) {
                problems.push(format!("{at}: `key` must be letters, digits or _ and start with a letter"));
            } else if seen.iter().any(|s| Some(s.as_str()) == key.as_str()) {
                problems.push(format!("{at}: the key is used twice"));
            }
            if let Some(s) = key.as_str() {
                seen.push(s.to_string());
            }
            let ty = inp.get("type");
            if !in_list(ty, &INPUT_TYPES) {
                problems.push(format!("{at}: `type` must be one of {}", INPUT_TYPES.join(", ")));
                continue;
            }
            let ty = ty.as_str().unwrap();
            let d = inp.get("default");
            if ty == "int" && !d.is_integer() {
                problems.push(format!("{at}: an int input needs a whole-number default"));
            }
            if ty == "float" && !d.is_finite_number() {
                problems.push(format!("{at}: a float input needs a number default"));
            }
            if ty == "time" && !(d.is_finite_number() && d.num() >= 0.0) {
                problems.push(format!("{at}: a time input's default is a bar time in seconds, or 0"));
            }
            if ty == "select" {
                let options = inp.get("options");
                let is_arr = matches!(options, JsVal::Array(_));
                let all_text = is_arr && options.items().iter().all(|o| matches!(o, JsVal::Str(_)));
                let opts: Vec<&str> = options.items().iter().map(|o| o.as_str().unwrap_or("")).collect();
                if !is_arr || options.items().is_empty() || !all_text {
                    problems.push(format!("{at}: a select input needs `options`, a list of text choices"));
                } else if !in_list(d, &opts) {
                    problems.push(format!("{at}: its default must be one of its options"));
                }
            }
            if ty == "source" {
                if key.as_str() != Some("source") {
                    problems.push(format!("{at}: a source input's key must be \"source\""));
                }
                if !in_list(d, &PRICE_FIELDS) {
                    problems.push(format!("{at}: a source input's default must be one of {}", PRICE_FIELDS.join(", ")));
                }
            }
            for m in ["min", "max"] {
                let v = inp.get(m);
                if !v.is_undefined() && !v.is_finite_number() {
                    problems.push(format!("{at}: `{m}` must be a number"));
                }
            }
        }
    }

    let outputs = def.get("outputs");
    let mut out_keys: Vec<String> = vec![];
    if !matches!(outputs, JsVal::Array(a) if !a.is_empty()) {
        problems.push("`outputs` must be a list with at least one output".into());
    } else {
        for (k, o) in outputs.items().iter().enumerate() {
            let at = at_of("output", o, k);
            if !o.truthy() || !o.typeof_object() {
                problems.push(format!("{at}: must be an object like {{ key, kind, color }}"));
                continue;
            }
            let key = o.get("key");
            if !key_ok(key) {
                problems.push(format!("{at}: `key` must be letters, digits or _ and start with a letter"));
            } else if out_keys.iter().any(|s| Some(s.as_str()) == key.as_str()) {
                problems.push(format!("{at}: the key is used twice"));
            }
            if let Some(s) = key.as_str() {
                out_keys.push(s.to_string());
            }
            let kind = o.get("kind");
            if !kind.is_undefined() && !in_list(kind, &["line", "histogram"]) {
                problems.push(format!("{at}: `kind` must be \"line\" or \"histogram\""));
            }
            let color = o.get("color");
            if !color.is_undefined() && color.as_str().map(|s| s.trim().is_empty()).unwrap_or(true) {
                problems.push(format!("{at}: `color` must be a colour like #2962ff"));
            }
            let lw = o.get("lineWidth");
            if !lw.is_undefined() && !(lw.is_integer() && lw.num() >= 1.0 && lw.num() <= 4.0) {
                problems.push(format!("{at}: `lineWidth` must be 1, 2, 3 or 4"));
            }
        }
    }
    let levels = def.get("levels");
    if !levels.is_undefined() {
        let ok = matches!(levels, JsVal::Array(_)) && levels.items().iter().all(|l| l.is_finite_number());
        if !ok {
            problems.push("`levels` must be a list of numbers".into());
        }
    }

    // A trial run on test bars: calc must return one value per bar for every output.
    if run && problems.is_empty() {
        let bars = trial_bars(300);
        let mut p = JsVal::object();
        for i in inputs.items() {
            let key = i.get("key").as_str().unwrap_or("").to_string();
            p.set(&key, i.get("default").clone());
        }
        let t = trial(&bars, &p);
        let res = &t.result;
        if t.threw {
            problems.push(format!("calc() stopped with an error on test bars: {}", t.error));
        }
        if problems.is_empty() {
            if !res.truthy() || !res.typeof_object() {
                problems.push("calc() must return an object, like { value: [...] }".into());
            } else {
                for o in outputs.items() {
                    let key = o.get("key").as_str().unwrap_or("");
                    let v = res.get(key);
                    if !matches!(v, JsVal::Array(_)) {
                        problems.push(format!("output \"{key}\": calc() returned no list for it. Return {{ {key}: [...] }}"));
                    } else if v.items().len() != bars.len() {
                        problems.push(format!(
                            "output \"{key}\": calc() returned {} values, but there are {} bars. Return one value per bar (NaN where there isn't one)",
                            v.items().len(),
                            bars.len()
                        ));
                    } else if v.items().iter().any(|x| !matches!(x, JsVal::Null | JsVal::Undefined | JsVal::Number(_))) {
                        problems.push(format!("output \"{key}\": every value must be a number (or NaN/null)"));
                    }
                }
                let bc = res.get("barColors");
                if !bc.is_undefined() {
                    let ok = matches!(bc, JsVal::Array(a) if a.len() == bars.len())
                        && bc.items().iter().all(|c| matches!(c, JsVal::Null | JsVal::Undefined | JsVal::Str(_)));
                    if !ok {
                        problems.push(format!(
                            "barColors: return one colour per bar ({}), like \"#26a69a\", or null to keep a bar's normal colour",
                            bars.len()
                        ));
                    }
                }
                let markers = res.get("markers");
                if !markers.is_undefined() {
                    let ok = matches!(markers, JsVal::Array(_))
                        && markers.items().iter().all(|m| {
                            m.truthy() && m.get("time").is_finite_number() && in_list(m.get("position"), &MARKER_POSITIONS) && in_list(m.get("shape"), &MARKER_SHAPES)
                        });
                    if !ok {
                        problems.push(format!(
                            "markers: each needs a time in seconds, a position ({}) and a shape ({})",
                            MARKER_POSITIONS.join(", "),
                            MARKER_SHAPES.join(", ")
                        ));
                    }
                }
            }
        }
    }
    problems
}

/// Every problem of a definition against the custom format (docs/custom-indicators.md); empty = valid.
/// run = true also runs calc on the 300 deterministic trial bars and checks what it returns.
pub fn problems(def: &Def, run: bool) -> Vec<String> {
    let v = from_def(def);
    let mut trial = |bars: &[Bar], _p: &JsVal| -> Trial {
        let mut p = Params::new();
        for i in &def.inputs {
            p.insert(i.key.clone(), i.def.clone());
        }
        match def.calc.as_ref().map(|c| c(bars, &p)) {
            Some(Ok(r)) => Trial { result: from_result(&r), ..Default::default() },
            Some(Err(e)) => Trial { threw: true, error: format!("{e:#}"), ..Default::default() },
            None => Trial { threw: true, error: "undefined".into(), ..Default::default() },
        }
    };
    indicator_problems(&v, &mut trial, run)
}

/// Errors with format_problems(...) when the definition breaks the format.
pub fn validate_indicator(def: &Def, run: bool) -> anyhow::Result<()> {
    let pr = problems(def, run);
    if pr.is_empty() {
        Ok(())
    } else {
        anyhow::bail!(format_problems(&pr))
    }
}
