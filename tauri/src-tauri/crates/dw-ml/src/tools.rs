//! Skill "ml" (port of src/ai/MlTools.cpp and src/ai/MlCompare.cpp): what AI › ML offers, for the models of the cubes
//! and Claude Code.
//!
//! Reading: ml_status, ml_methods, ml_datasets, ml_read_dataset, ml_runs, ml_run, ml_run_rows, ml_compare.
//! Acting:  ml_load_dataset (prices / technical data / macro / COT, as the page's DATA panel), ml_train (one training at a
//!          time, in the trainer's sandbox, named after the environment that asked).
//! Never: deleting or stopping a run, installing anything, reading a file that is not one of the app's data sets.
//!
//! Models invent: every argument of ml_train is checked against the catalogue (catalog.rs) and the data set itself —
//! family, algorithm, target and feature columns, parameter names and ranges — and refused with the valid choices
//! listed, never guessed. Clocks as in the Qt app's Tools::Tools(): ml_status and ml_methods Timeless, the others AsOf
//! (an environment in evaluation mode sees only the data sets cut at or before its moment, and the runs made on them).
use crate::catalog::{self, Param};
use crate::comparison;
use crate::datasets::{self as ds, Dataset, DatasetSpec, SourceKind};
use crate::environment as env;
use crate::qtfmt::{a as qa, f as qf, round_i};
use crate::runs::{self, Run, RunState};
use dw_core::tools::{Clock, ToolCaller, ToolDef, ToolResult};
use dw_core::Registry;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::sync::OnceLock;

const MAX_CHARS: usize = 6000;
fn ok_text(s: String) -> ToolResult {
    if s.chars().count() > MAX_CHARS {
        let cut: String = s.chars().take(MAX_CHARS).collect();
        return ToolResult::ok(format!("{cut}\n[cut: longer than {MAX_CHARS} characters; ask for less]"));
    }
    ToolResult::ok(s)
}
fn fail(s: impl Into<String>) -> ToolResult {
    ToolResult::err(s)
}
fn str_arg(a: &Value, k: &str) -> String {
    a[k].as_str().map(|s| s.trim().to_string()).unwrap_or_default()
}
fn int_arg(a: &Value, k: &str, def: i64, lo: i64, hi: i64) -> i64 {
    let v = &a[k];
    let n = match v {
        Value::Number(n) => {
            let x = n.as_f64().unwrap_or(0.0);
            if x.fract() == 0.0 {
                x as i64
            } else {
                0
            }
        }
        Value::String(s) => s.trim().parse::<i64>().unwrap_or(def),
        _ => def,
    };
    n.clamp(lo, hi)
}
fn num_arg(a: &Value, k: &str, def: f64) -> f64 {
    match &a[k] {
        Value::Number(n) => n.as_f64().unwrap_or(def),
        Value::String(s) => s.trim().parse::<f64>().unwrap_or(def),
        _ => def,
    }
}
fn list_arg(a: &Value, k: &str) -> Vec<String> {
    let mut out: Vec<String> = match &a[k] {
        Value::Array(v) => v.iter().map(|x| x.as_str().unwrap_or("").trim().to_string()).collect(),
        Value::String(s) => s.split([',', ';']).map(|x| x.trim().to_string()).collect(),
        _ => vec![],
    };
    out.retain(|s| !s.is_empty());
    out
}
fn num(v: f64, dec: usize) -> String {
    if v.is_finite() {
        qf(v, dec)
    } else {
        "n/a".into()
    }
}
fn pct(v: f64, dec: usize) -> String {
    if v.is_finite() {
        format!("{}%", qf(v * 100.0, dec))
    } else {
        "n/a".into()
    }
}
fn jn(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}
fn s(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}
fn ji(v: &Value) -> i64 {
    v.as_f64().map(|x| if x.fract() == 0.0 { x as i64 } else { 0 }).unwrap_or(0)
}
fn left(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}
fn is_obj(v: &Value) -> bool {
    v.as_object().map(|o| !o.is_empty()).unwrap_or(false)
}

/// "2026-11-10 14:00 UTC"
pub fn as_of_stamp(t: i64) -> String {
    chrono::DateTime::from_timestamp(t, 0).map(|d| d.format("%Y-%m-%d %H:%M UTC").to_string()).unwrap_or_default()
}
/// The caller's evaluation moment for tool `name` (0 = none). Test hook (test profiles only): DW_PLANT_LEAK=<tool> makes
/// that tool ignore the clock, so that tools/check_asof_leaks.py proves it catches a leak.
fn as_of_for(name: &str, c: &ToolCaller) -> i64 {
    if dw_core::paths::profile_dir().is_some() && std::env::var("DW_PLANT_LEAK").ok().as_deref() == Some(name) {
        return 0;
    }
    c.as_of.map(|d| d.timestamp()).unwrap_or(0)
}

/// The supervised run's test predictions traded after costs (train.py trading_eval)
fn trading_text(t: &Value) -> String {
    if !is_obj(t) {
        return String::new();
    }
    let sp = |v: f64| if v.is_finite() { format!("{}{}%", if v >= 0.0 { "+" } else { "" }, qf(v * 100.0, 2)) } else { "n/a".into() };
    let line = |o: &Value| {
        format!(
            "net {} · Sharpe {} · max drawdown {} · {} trades · in the market {}",
            sp(jn(&o["total_return"])),
            num(jn(&o["sharpe"]), 2),
            pct(-jn(&o["max_drawdown"]), 1),
            ji(&o["trades"]),
            pct(jn(&o["exposure"]), 0)
        )
    };
    let (m, vc, c) = (&t["model"], &t["vs_constant"], &t["constant"]);
    let mut out = format!("\nTRADED on the {} test rows after costs ({} bp a side; {}):", ji(&t["rows"]), num(jn(&t["cost_bp"]), 1), s(&t["rule"]));
    out += &format!(
        "\n  model: {} | before costs net {} | costs ×2 net {} | ×3 net {}",
        line(&m["x1"]),
        sp(jn(&m["x0"]["total_return"])),
        sp(jn(&m["x2"]["total_return"])),
        sp(jn(&m["x3"]["total_return"]))
    );
    out += &format!("\n  buy & hold: {}", line(&t["buy_hold"]));
    out += &format!("\n  trend ({}): {}", s(&t["trend"]["rule"]), line(&t["trend"]));
    out += &format!("\n  constant exposure ({} long all along, the model's average): {}", pct(jn(&c["level"]), 0), line(c));
    let (p, pw) = (jn(&vc["p"]), jn(&vc["p_worse"]));
    out += &format!(
        "\n  timing against that constant exposure: {} bp a row after costs, p {} ({})",
        num(jn(&vc["mean_diff_bp"]), 2),
        num(p, 3),
        if p < 0.05 {
            "the timing earns more than being in the market that much"
        } else if pw < 0.05 {
            "the timing LOSES against being in the market that much, not by chance"
        } else {
            "not distinguishable from being in the market that much"
        }
    );
    out
}

fn schema(props: Vec<(&str, Value)>, required: &[&str]) -> Value {
    let mut p = Map::new();
    for (k, v) in props {
        p.insert(k.into(), v);
    }
    let mut o = json!({ "type": "object", "properties": p });
    if !required.is_empty() {
        o["required"] = json!(required);
    }
    o
}
fn st(d: &str) -> Value {
    json!({ "type": "string", "description": d })
}
fn integer(d: &str) -> Value {
    json!({ "type": "integer", "description": d })
}
fn number(d: &str) -> Value {
    json!({ "type": "number", "description": d })
}
fn strings(d: &str) -> Value {
    json!({ "type": "array", "items": { "type": "string" }, "description": d })
}
fn boolean(d: &str) -> Value {
    json!({ "type": "boolean", "description": d })
}

const FAMILY_WHAT: [&str; 5] = [
    "learn to predict a target column from the features (a class: direction up/down, or a value)",
    "find structure without a target: groups / regimes, unusual rows, fewer dimensions; an optional outcome column shows what followed each group",
    "classes from few labels: keeps labelled_share of the training labels and learns from the unlabelled rows too",
    "learns a representation of windows of rows from the data alone (PyTorch); an optional probe target tests it",
    "an agent trades the target price column on a simulation (no order anywhere), judged on later rows vs buy & hold and random agents",
];

// ------------------------------------------------------------------------------------------------ status
async fn status(_a: Value, _c: ToolCaller) -> ToolResult {
    // the Python environment is checked when the ML page opens; a tool may come first
    let st = env::wait_probed(15000).await;
    let mut out = if st.ready() {
        let mut o = format!("ML environment: ready · Python {} · scikit-learn {}", st.base_version, st.packages.get("sklearn").cloned().unwrap_or_default());
        for k in ["lightgbm", "xgboost", "torch"] {
            o += &format!(" · {} {}", k, st.packages.get(k).cloned().unwrap_or_else(|| "NOT AVAILABLE".into()));
        }
        if !st.packages.contains_key("torch") {
            o += "\n(self-supervised methods, DQN and A2C need PyTorch: only the user can install it, in AI › ML)";
        }
        o
    } else {
        "ML environment: NOT INSTALLED. Only the user can install it (AI › ML, INSTALL button); no training is possible until then.".into()
    };
    let list = runs::list();
    let mut cur = "none".to_string();
    for r in &list {
        if r.state == RunState::Running {
            cur = format!("{} \"{}\" ({}, {}%)", r.id, r.name, r.stage, round_i(r.pct));
        }
    }
    out += &format!("\nTraining running now: {cur} (one at a time)");
    let n = tokio::task::spawn_blocking(ds::dataset_count).await.unwrap_or(0);
    out += &format!("\nData sets on disk: {} (ml_datasets) · runs: {} (ml_runs)", n, list.len());
    ok_text(out)
}

// ------------------------------------------------------------------------------------------------ methods
fn param_text(p: &Param) -> String {
    match p.kind {
        'c' => format!("{} (one of {}, default {})", p.key, p.options.join("/"), p.text),
        's' => format!("{} (text, default \"{}\"{})", p.key, p.text, if p.max > 0.0 { format!(", each number {}..{}", qa(p.min), qa(p.max)) } else { String::new() }),
        _ => format!("{} ({} {}..{}, default {})", p.key, if p.kind == 'i' { "integer" } else { "number" }, qa(p.min), qa(p.max), qa(p.def)),
    }
}
async fn methods(a: Value, _c: ToolCaller) -> ToolResult {
    let st = env::wait_probed(15000).await;
    let fam = str_arg(&a, "family");
    let f = if fam.is_empty() { -1 } else { catalog::family_of(&fam) };
    if !fam.is_empty() && f < 0 {
        return fail(format!("error: unknown family \"{fam}\"; families: supervised, unsupervised, semi_supervised, self_supervised, reinforcement"));
    }
    let mut out = String::new();
    for k in 0..5 {
        if f >= 0 && k != f {
            continue;
        }
        out += &format!("\n## {}: {}\n", catalog::family_id(k), FAMILY_WHAT[k as usize]);
        for al in catalog::algos_for(k) {
            let off = !al.needs.is_empty() && !st.packages.contains_key(&al.needs);
            out += &format!("- {}{}: {}", al.id, if off { format!(" [UNAVAILABLE: {} not installed]", al.needs) } else { String::new() }, al.desc);
            if f >= 0 {
                let ps: Vec<String> = al.params.iter().map(param_text).collect();
                if !ps.is_empty() {
                    out += &format!("\n  params: {}", ps.join("; "));
                }
            }
            out.push('\n');
        }
    }
    if f < 0 {
        out += "\nCall ml_methods with a family for the parameters of its algorithms.";
    }
    out += "\nTarget: a numeric column of the data set; target_transform: raw (its value), change, pct_change or direction \
(1 if higher, 0 if not), looking horizon rows ahead (0 = same row, raw only); for a price, how much it moves rather \
than where: realized_vol (% over the next horizon rows), range (high − low, %), abs_return (|move|, %) or big_move \
(1 when the furthest move reaches move_pct, default the training rows' 80th percentile) — those are judged against \
HAR and EWMA, the volatility references a forecast must beat (the result's AGAINST HAR / EWMA lines). Supervised and semi_supervised need a \
target (semi_supervised: classes, i.e. direction); unsupervised (outcome) and self_supervised (probe) may have one; \
reinforcement: target = the price column traded, transform and horizon unused.";
    ok_text(out.trim().to_string())
}

// ------------------------------------------------------------------------------------------------ data sets
fn describe_set(d: &Dataset, columns: bool) -> String {
    let mut o = format!("{} · {} · {} rows", ds::id_of(d), d.title, d.rows);
    if !d.first.is_empty() {
        o += &format!(" · {} → {}", left(&d.first, 10), left(&d.last, 10));
    }
    if !d.source.is_empty() {
        o += &format!(" · {}", d.source);
    }
    if columns {
        o += &format!("\n  columns: {}", d.numeric.join(", "));
    }
    o
}
fn visible_set(path_or_id: &str, as_of: i64) -> bool {
    if as_of <= 0 {
        return true;
    }
    let at = ds::dataset_as_of(path_or_id);
    at > 0 && at <= as_of
}
fn visible_run(r: &Run, as_of: i64) -> bool {
    as_of <= 0 || (!r.data_path.is_empty() && visible_set(&r.data_path, as_of))
}
fn set_refused(as_of: i64) -> String {
    format!(
        "refused: this environment is in evaluation mode at {}: this data set holds data after that moment. Build one with ml_load_dataset (source technical-data): in evaluation mode it is cut at the moment.",
        as_of_stamp(as_of)
    )
}

async fn datasets(_a: Value, c: ToolCaller) -> ToolResult {
    let as_of = as_of_for("ml_datasets", &c);
    let all = tokio::task::spawn_blocking(ds::list_datasets).await.unwrap_or_default();
    let list: Vec<Dataset> = all.into_iter().filter(|d| visible_set(&d.path, as_of)).collect();
    let mut out = if list.is_empty() { "No data set on disk yet.".to_string() } else { format!("{} data set(s), newest first:", list.len()) };
    for d in &list {
        if d.ok() {
            out += &format!("\n- {}", describe_set(d, true));
        }
    }
    out += "\nMore with ml_load_dataset(source: prices | technical-data | macro | cot, key, interval). The user's own CSV files are reachable only once the user has loaded them on the page.";
    if as_of > 0 {
        out = format!("EVALUATION MODE: as of {} (only the data sets cut at or before that moment).\n{out}", as_of_stamp(as_of));
    }
    ok_text(out)
}

async fn load_dataset(a: Value, c: ToolCaller) -> ToolResult {
    let src = str_arg(&a, "source").to_lowercase();
    let key = str_arg(&a, "key");
    let mut spec = DatasetSpec { as_of: as_of_for("ml_load_dataset", &c), ..Default::default() };
    if spec.as_of > 0 && src != "technical-data" && src != "technical_data" {
        return fail(format!("refused: this environment is in evaluation mode at {}: only source technical-data can be cut at that moment", as_of_stamp(spec.as_of)));
    }
    if src == "prices" {
        let ins = dw_market::instruments::find(&key).or_else(|| dw_market::instruments::instruments().iter().find(|i| i.name.eq_ignore_ascii_case(&key)));
        let Some(ins) = ins else {
            let some: Vec<String> = dw_market::instruments::instruments().iter().take(40).map(|i| i.symbol.to_string()).collect();
            return fail(format!("error: no market \"{key}\". Symbols include: {} …", some.join(", ")));
        };
        spec.kind = SourceKind::Prices;
        spec.key = ins.symbol.to_string();
        spec.interval = if str_arg(&a, "interval").is_empty() { "1d".into() } else { str_arg(&a, "interval") };
        if !["1d", "1wk", "1h"].contains(&spec.interval.as_str()) {
            return fail("error: interval must be 1d, 1wk or 1h");
        }
    } else if src == "macro" {
        let e = dw_economy::registry::economy(&key).or_else(|| dw_economy::registry::economies().iter().find(|x| x.name.eq_ignore_ascii_case(&key)));
        let Some(e) = e else { return fail(format!("error: no economy \"{key}\" (use an ISO code such as us, fr, de, jp, gb, ez, or the English name)")) };
        spec.kind = SourceKind::Macro;
        spec.key = e.iso2.to_string();
    } else if src == "cot" {
        use dw_positioning::cot;
        let m = cot::market(&key.to_uppercase())
            .or_else(|| cot::MARKETS.iter().find(|x| x.short_name.eq_ignore_ascii_case(&key) || x.label.eq_ignore_ascii_case(&key)));
        let Some(m) = m else {
            let ids: Vec<&str> = cot::MARKETS.iter().map(|x| x.id).collect();
            return fail(format!("error: no COT market \"{key}\". Ids: {}", ids.join(", ")));
        };
        spec.kind = SourceKind::Cot;
        spec.key = m.id.to_string();
    } else if ["technical-data", "technical_data", "charts-data", "markets"].contains(&src.as_str()) {
        use dw_data::technicaldata::{bars, spec as tspec, store, types};
        let k = if key.is_empty() { "BTCUSDT".to_string() } else { key.clone() };
        let (mk, have) = tokio::task::spawn_blocking(move || (bars::stored_market(&k), store().pairs())).await.unwrap_or_default();
        if mk.is_empty() || !have.contains(&mk) {
            return fail(format!("error: no stored market \"{key}\". Stored: {}", if have.is_empty() { "none yet".to_string() } else { have.join(", ") }));
        }
        spec.kind = SourceKind::TechnicalData;
        spec.key = mk.clone();
        spec.interval = if str_arg(&a, "interval").is_empty() { "1h".into() } else { str_arg(&a, "interval") };
        let tfs: Vec<&str> = types::timeframes().iter().map(|t| t.name).collect();
        if !tfs.contains(&spec.interval.as_str()) {
            return fail(format!("error: for technical-data, interval must be one of {}", tfs.join(", ")));
        }
        // the page's choices only: one large file per distinct number asked would fill the disk
        spec.rows = ds::snap_technical_data_rows(int_arg(&a, "rows", ds::TECHNICAL_DATA_ROWS_DEFAULT, 1000, ds::TECHNICAL_DATA_ROWS_MAX));
        spec.keep_warm = a["keep_warm"].as_bool().unwrap_or(false);
        spec.order_flow = a["order_flow"].as_bool().unwrap_or(false);
        let tf_sec = types::timeframes().iter().find(|t| t.name == spec.interval).map(|t| t.seconds).unwrap_or(0);
        let mk2 = mk.clone();
        let (sst, warm) = tokio::task::spawn_blocking(move || (store().state(&mk2, tf_sec), tspec::warmup_of(&tspec::spec_from_json(&store().pair_spec(&mk2))) as i64))
            .await
            .unwrap_or_default();
        if !spec.keep_warm && sst.count > 0 && sst.last < sst.first + warm * tf_sec as i64 {
            return fail(format!(
                "error: {} {} has only {} stored bars, all inside the indicators' warm-up (the first {} bars of a series, where long averages such as sma200 have not settled), so nothing is left once it is dropped. Use keep_warm: true to keep them (their long indicators are unsettled or empty), or a shorter interval.",
                mk, spec.interval, sst.count, warm
            ));
        }
    } else {
        return fail("error: source must be prices, technical-data, macro or cot (the user's CSV files are loaded by the user on the page)");
    }
    // built in the background: past 25 s the model is told to look again later, the data set is still written
    let task = tokio::spawn(ds::build(spec));
    match tokio::time::timeout(std::time::Duration::from_secs(25), task).await {
        Err(_) => ok_text("still loading (a macro data set can take a minute the first time); call ml_datasets again in a moment".into()),
        Ok(Err(e)) => fail(format!("error: {e}")),
        Ok(Ok(d)) => {
            if !d.ok() {
                return fail(format!("error: {}", d.error));
            }
            let mut text = format!("Loaded: {}", describe_set(&d, true));
            if !d.pruned.is_empty() {
                text += &format!("\nDeleted to keep the data sets under {} GB: {}", ds::DATASETS_MAX_BYTES >> 30, d.pruned.join(", "));
            }
            ok_text(text)
        }
    }
}

/// a cell written back as one CSV cell
fn csv_cell(v: &str) -> String {
    if v.contains(',') || v.contains('"') {
        format!("\"{}\"", v.replace('"', "\"\""))
    } else {
        v.to_string()
    }
}

async fn read_dataset(a: Value, c: ToolCaller) -> ToolResult {
    let id = str_arg(&a, "dataset_id");
    let as_of = as_of_for("ml_read_dataset", &c);
    tokio::task::spawn_blocking(move || {
        let d = ds::dataset_by_id(&id);
        if !d.ok() {
            return fail("error: unknown dataset_id; see ml_datasets");
        }
        if !visible_set(&d.path, as_of) {
            return fail(set_refused(as_of));
        }
        let want = list_arg(&a, "columns");
        for col in &want {
            if !d.columns.contains(col) {
                return fail(format!("error: no column \"{col}\" in {}. Columns: {}", ds::id_of(&d), d.columns.join(", ")));
            }
        }
        let last = int_arg(&a, "last_rows", 20, 1, 200) as usize;
        let head = std::fs::File::open(&d.path).ok().and_then(|f| {
            use std::io::BufRead;
            std::io::BufReader::new(f).lines().next().and_then(|l| l.ok())
        });
        let Some(head) = head else { return fail("error: the data set cannot be read") };
        let header = ds::csv_cells(head.trim_end_matches('\r'));
        let mut idx: Vec<usize> = vec![];
        if !d.date_column.is_empty() {
            if let Some(k) = header.iter().position(|h| *h == d.date_column) {
                idx.push(k);
            }
        }
        for col in if want.is_empty() { &d.numeric } else { &want } {
            if let Some(k) = header.iter().position(|h| h == col) {
                if !idx.contains(&k) {
                    idx.push(k);
                }
            }
        }
        let rows = ds::last_lines(&d.path, last);
        let mut out = format!("{}: last {} of {} rows\n", ds::id_of(&d), rows.len(), d.rows);
        out += &idx.iter().map(|k| header.get(*k).cloned().unwrap_or_default()).collect::<Vec<_>>().join(",");
        out.push('\n');
        for r in &rows {
            let cells = ds::csv_cells(r);
            out += &idx.iter().map(|k| csv_cell(cells.get(*k).map(|x| x.as_str()).unwrap_or(""))).collect::<Vec<_>>().join(",");
            out.push('\n');
        }
        ok_text(out)
    })
    .await
    .unwrap_or_else(|e| fail(format!("error: {e}")))
}

// ------------------------------------------------------------------------------------------------ train
async fn train(a: Value, c: ToolCaller) -> ToolResult {
    let as_of = as_of_for("ml_train", &c);
    let envs = env::wait_probed(15000).await;
    if !envs.ready() {
        return fail("refused: the ML environment is not installed; only the user can install it (AI › ML, INSTALL)");
    }
    for r in runs::list() {
        if r.state == RunState::Running {
            return fail(format!("refused: a training is already running ({}); wait for it with ml_run(run_id, wait_seconds)", r.id));
        }
    }
    let id = str_arg(&a, "dataset_id");
    let d = tokio::task::spawn_blocking(move || ds::dataset_by_id(&id)).await.unwrap_or_default();
    if !d.ok() {
        return fail("error: unknown dataset_id; see ml_datasets, or ml_load_dataset first");
    }
    if !visible_set(&d.path, as_of) {
        return fail(set_refused(as_of));
    }
    let fam = catalog::family_of(&str_arg(&a, "family"));
    if fam < 0 {
        return fail("error: family must be one of supervised, unsupervised, semi_supervised, self_supervised, reinforcement");
    }
    let al = catalog::algo_by_id(&str_arg(&a, "algorithm"));
    if al.id.is_empty() || al.family != fam {
        let ids: Vec<String> = catalog::algos_for(fam).into_iter().map(|x| x.id).collect();
        return fail(format!("error: algorithm must be one of {} for {}", ids.join(", "), catalog::family_id(fam)));
    }
    if !al.needs.is_empty() && !envs.packages.contains_key(&al.needs) {
        return fail(format!("refused: {} needs {}, which is not installed (only the user can install it, in AI › ML)", al.id, al.needs));
    }
    // target
    let target = str_arg(&a, "target");
    let needs_target = fam == 0 || fam == 2 || fam == 4;
    if needs_target && target.is_empty() {
        return fail(format!("error: {} needs a target column. Numeric columns: {}", catalog::family_id(fam), d.numeric.join(", ")));
    }
    if !target.is_empty() && !d.numeric.contains(&target) {
        return fail(format!("error: no numeric column \"{target}\". Numeric columns: {}", d.numeric.join(", ")));
    }
    let mut transform = str_arg(&a, "target_transform");
    if transform.is_empty() {
        transform = if fam == 4 || d.date_column.is_empty() {
            "raw".into()
        } else if fam == 1 || fam == 3 {
            "pct_change".into()
        } else {
            "direction".into()
        };
    }
    const TRANSFORMS: [&str; 8] = ["raw", "change", "pct_change", "direction", "realized_vol", "range", "abs_return", "big_move"];
    if !TRANSFORMS.contains(&transform.as_str()) {
        return fail(format!("error: target_transform must be one of {}", TRANSFORMS.join(", ")));
    }
    let mut horizon = int_arg(&a, "horizon", if transform == "raw" && d.date_column.is_empty() { 0 } else { 1 }, 0, 250);
    if fam == 4 {
        transform = "raw".into();
        horizon = 0;
    }
    if !target.is_empty() && transform != "raw" && horizon < 1 {
        return fail("error: a change, a direction or a volatility target needs horizon ≥ 1");
    }
    // features: given ones must exist; by default every numeric column but raw price levels (and the target at its own row)
    let mut feats = list_arg(&a, "features");
    for col in &feats {
        if !d.numeric.contains(col) {
            return fail(format!("error: no numeric column \"{col}\" for a feature. Numeric columns: {}", d.numeric.join(", ")));
        }
    }
    if feats.is_empty() {
        let numeric = d.numeric.clone();
        feats = tokio::task::spawn_blocking(move || numeric.into_iter().filter(|c| !ds::is_level_column(c)).collect()).await.unwrap_or_default();
    }
    if (fam == 0 || fam == 2) && transform == "raw" && horizon == 0 {
        feats.retain(|f| *f != target); // it would read the answer
    }
    if feats.is_empty() {
        return fail(format!("error: no feature left; give features explicitly. Numeric columns: {}", d.numeric.join(", ")));
    }
    // parameters: only the algorithm's, kept inside the page's ranges
    let mut params = Map::new();
    let given = a["params"].as_object().cloned().unwrap_or_default();
    let mut notes = vec![];
    for k in given.keys() {
        if !al.params.iter().any(|p| &p.key == k) {
            let keys: Vec<String> = al.params.iter().map(|p| p.key.clone()).collect();
            return fail(format!("error: {} has no parameter \"{}\"; its parameters: {}", al.id, k, if keys.is_empty() { "none".into() } else { keys.join(", ") }));
        }
    }
    static LAYERS: OnceLock<Regex> = OnceLock::new();
    let layers = LAYERS.get_or_init(|| Regex::new(r"^\d{1,4}(,\d{1,4}){0,5}$").unwrap());
    for p in &al.params {
        match p.kind {
            'c' => {
                let v = given.get(&p.key).map(|x| x.as_str().unwrap_or("").to_string()).unwrap_or_else(|| p.text.clone());
                if !p.options.contains(&v) {
                    return fail(format!("error: {} must be one of {}", p.key, p.options.join(", ")));
                }
                params.insert(p.key.clone(), json!(v));
            }
            's' => {
                let v = given.get(&p.key).map(|x| x.as_str().unwrap_or("").replace(' ', "")).unwrap_or_else(|| p.text.clone());
                if !layers.is_match(&v) {
                    return fail(format!("error: {} must look like \"64,32\"", p.key));
                }
                if p.max > 0.0 {
                    for x in v.split(',') {
                        let n: f64 = x.parse().unwrap_or(0.0);
                        if n < p.min || n > p.max {
                            return fail(format!("error: each number of {} must be {}..{}", p.key, qa(p.min), qa(p.max)));
                        }
                    }
                }
                params.insert(p.key.clone(), json!(v));
            }
            _ => {
                let v = if given.contains_key(&p.key) { num_arg(&Value::Object(given.clone()), &p.key, p.def) } else { p.def };
                let cl = v.clamp(p.min, p.max);
                if cl != v {
                    notes.push(format!("{} brought to {} (allowed {}..{})", p.key, qa(cl), qa(p.min), qa(p.max)));
                }
                params.insert(p.key.clone(), if p.kind == 'i' { json!(round_i(cl)) } else { json!(cl) });
            }
        }
    }
    let test_size = num_arg(&a, "test_size", 0.2).clamp(0.05, 0.5);
    let folds = int_arg(&a, "cv_folds", if fam == 0 { 3 } else { 0 }, 0, 10);
    let task = if str_arg(&a, "task").is_empty() { "auto".to_string() } else { str_arg(&a, "task") };
    if !["auto", "classification", "regression"].contains(&task.as_str()) {
        return fail("error: task must be auto, classification or regression");
    }
    let mut job = json!({ "family": catalog::family_id(fam), "target": target, "target_transform": transform, "horizon": horizon, "features": feats,
        "lags": int_arg(&a, "lags", 0, 0, 10), "algorithm": al.id, "params": params, "test_size": test_size, "cv_folds": folds, "task": task, "seed": 42 });
    if !d.date_column.is_empty() {
        job["date_column"] = json!(d.date_column);
    }
    if transform == "big_move" && a.get("move_pct").is_some() {
        job["move_pct"] = json!(num_arg(&a, "move_pct", 0.0).clamp(0.0, 100.0));
    }
    if fam == 0 || fam == 2 || fam == 3 {
        // how the test predictions are traded (train.py trading_eval); the cost defaults by market (runs.rs)
        let side = str_arg(&a, "trade_side");
        if !side.is_empty() && side != "long" && side != "long_short" {
            return fail("error: trade_side must be long or long_short");
        }
        if !side.is_empty() {
            job["trade_side"] = json!(side);
        }
        if a.get("cost_bp").is_some() {
            job["cost_bp"] = json!(num_arg(&a, "cost_bp", 15.0).clamp(0.0, 200.0));
        }
    }
    let validation = str_arg(&a, "validation");
    if !validation.is_empty() && validation != "split" && validation != "walk_forward" {
        return fail("error: validation must be split or walk_forward");
    }
    if validation == "walk_forward" {
        if fam != 0 {
            return fail("error: walk_forward is for the supervised family");
        }
        job["validation"] = json!("walk_forward");
        job["wf_folds"] = json!(int_arg(&a, "wf_folds", 5, 2, 20));
        job["cv_folds"] = json!(0);
    }
    // named after the environment that asked: the user sees on the page who trained what
    let env_tag = if c.env >= 0 { format!("Env {}", c.env + 1) } else { "AI".into() };
    let mut name: String = left(&str_arg(&a, "name"), 80);
    name.retain(|ch| ch != '\r' && ch != '\n' && ch != '\t');
    if name.is_empty() {
        name = format!(
            "{} · {}{}",
            al.name,
            d.title,
            if target.is_empty() {
                String::new()
            } else if fam == 4 {
                format!(" · trades {target}")
            } else {
                format!(" · {transform} {target}")
            }
        );
    }
    let name = format!("{env_tag} · {name}");
    let by = if c.env >= 0 { format!("environment {} · {}", c.env + 1, c.model) } else { "AI".into() };
    let id = match runs::start(&job, &d.path, &d.title, &name, &by) {
        Ok(id) => id,
        Err(e) => return fail(format!("error: {e}")),
    };
    let mut out = format!("Training started: run {id} \"{name}\"\n{} · {} · data {}", catalog::family_id(fam), al.id, ds::id_of(&d));
    if !target.is_empty() {
        out += &if fam == 4 { format!(" · trades {target}") } else { format!(" · target {transform} of {target}, {horizon} row(s) ahead") };
    }
    out += &format!(" · {} features: {}", job["features"].as_array().map(|x| x.len()).unwrap_or(0), job["features"].as_array().map(|x| x.iter().map(s).collect::<Vec<_>>().join(", ")).unwrap_or_default());
    out += &format!("\nparams: {}", dw_data::technicaldata::qtjson::compact(&job["params"]));
    if !notes.is_empty() {
        out += &format!("\nnote: {}", notes.join("; "));
    }
    out += &format!("\nIt runs in the sandbox (seconds to a minute). Read it with ml_run(run_id=\"{id}\", wait_seconds=25).");
    ok_text(out)
}

// ------------------------------------------------------------------------------------------------ runs
fn headline(r: &Run) -> String {
    let res = &r.result;
    if r.state == RunState::Running {
        return format!("running: {} {}%", r.stage, round_i(r.pct));
    }
    if r.state != RunState::Done {
        return format!("{}{}", if r.state == RunState::Failed { "failed: " } else { "stopped: " }, r.error.lines().next().unwrap_or(""));
    }
    let fam = s(&res["family"]);
    if fam == "reinforcement" {
        let b = &res["benchmarks"];
        return format!(
            "test return {} vs buy & hold {}, beats {} of random agents",
            pct(jn(&res["test"]["total_return"]), 1),
            pct(jn(&b["buy_hold"]["total_return"]), 1),
            pct(jn(&b["random"]["beaten"]), 0)
        );
    }
    if fam == "unsupervised" {
        let k = s(&res["kind"]);
        if k == "clustering" {
            return format!("{} groups, silhouette {}", res["groups"].as_array().map(|a| a.len()).unwrap_or(0), num(jn(&res["quality"]["silhouette"]), 2));
        }
        if k == "anomaly" {
            return format!("{} unusual rows", pct(jn(&res["anomaly_share"]), 1));
        }
        return format!("reduction to {} axes", res["components"].as_array().map(|a| a.len()).unwrap_or(0));
    }
    if fam == "self_supervised" {
        let h = res["history"].as_array().cloned().unwrap_or_default();
        return if h.is_empty() {
            "done".into()
        } else {
            format!("loss {} → {}", num(h[0]["train"].as_f64().unwrap_or(0.0), 3), num(h[h.len() - 1]["train"].as_f64().unwrap_or(0.0), 3))
        };
    }
    let (te, base) = (&res["test"], &res["baseline"]);
    if s(&res["task"]) == "classification" {
        return format!("test balanced accuracy {} vs no skill {}", pct(jn(&te["balanced_accuracy"]), 1), pct(jn(&base["balanced_accuracy"]), 1));
    }
    format!("test MAE {} vs no skill {}", num(jn(&te["mae"]), 4), num(jn(&base["mae"]), 4))
}

async fn runs_list(a: Value, c: ToolCaller) -> ToolResult {
    let n = int_arg(&a, "last", 10, 1, 30) as usize;
    let as_of = as_of_for("ml_runs", &c);
    let list: Vec<Run> = runs::list().into_iter().filter(|r| visible_run(r, as_of)).collect();
    if list.is_empty() {
        return ok_text("No run yet.".into());
    }
    let mut out = format!("{} run(s), newest first:", list.len());
    for r in list.iter().take(n) {
        let created = r.created_at.map(|d| d.format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default();
        out += &format!(
            "\n- {} · {} · \"{}\" · {}/{} · data {}{}\n  {}",
            r.id,
            created,
            r.name,
            r.family(),
            s(&r.job["algorithm"]),
            r.dataset,
            if r.by.is_empty() { " · by the user".to_string() } else { format!(" · by {}", r.by) },
            headline(r)
        );
    }
    ok_text(out)
}

fn metrics(o: &Value, cls: bool) -> String {
    let keys: &[&str] = if cls { &["balanced_accuracy", "accuracy", "roc_auc", "f1"] } else { &["mae", "rmse", "r2", "direction_accuracy"] };
    let mut m = vec![];
    for k in keys {
        if o.get(*k).is_some() {
            m.push(format!("{k} {}", if cls || *k == "direction_accuracy" { pct(jn(&o[*k]), 1) } else { num(jn(&o[*k]), 4) }));
        }
    }
    m.join(", ")
}
fn thinned(n: usize, keep: usize) -> Vec<usize> {
    let mut idx: Vec<usize> = vec![];
    if n == 0 {
        return idx;
    }
    let step = if n <= keep { 1.0 } else { (n - 1) as f64 / (keep - 1) as f64 };
    let mut x = 0.0f64;
    while (round_i(x) as usize) < n {
        let i = round_i(x) as usize;
        if idx.last() != Some(&i) {
            idx.push(i);
        }
        x += step;
    }
    if idx.last() != Some(&(n - 1)) {
        idx.push(n - 1);
    }
    idx
}
fn arr(v: &Value) -> Vec<Value> {
    v.as_array().cloned().unwrap_or_default()
}

pub fn run_report(r: &Run) -> String {
    let mut out = format!("run {} \"{}\" · {}/{} · data {}", r.id, r.name, r.family(), s(&r.job["algorithm"]), r.dataset);
    if r.state != RunState::Done {
        return format!("{out}\n{}", headline(r));
    }
    let (res, job) = (&r.result, &r.job);
    let fam = s(&res["family"]);
    if fam == "supervised" || fam == "semi_supervised" {
        let cls = s(&res["task"]) == "classification";
        let (trp, tep) = (arr(&res["train_period"]), arr(&res["test_period"]));
        let at = |a: &Vec<Value>, i: usize| left(&a.get(i).map(s).unwrap_or_default(), 10);
        let wf_run = res["walk_forward"].is_object();
        out += &if wf_run {
            format!(
                "\n{} · target {} of {}, {} row(s) ahead · walk-forward: retrained before each test block, the last time on {} rows ({} → {}); tested on {} rows ({} → {})",
                s(&res["task"]), s(&job["target_transform"]), s(&job["target"]), ji(&job["horizon"]), ji(&res["train_rows"]), at(&trp, 0), at(&trp, 1), ji(&res["test_rows"]), at(&tep, 0), at(&tep, 1)
            )
        } else {
            format!(
                "\n{} · target {} of {}, {} row(s) ahead · trained on {} rows ({} → {}), tested on the next {} ({} → {})",
                s(&res["task"]), s(&job["target_transform"]), s(&job["target"]), ji(&job["horizon"]), ji(&res["train_rows"]), at(&trp, 0), at(&trp, 1), ji(&res["test_rows"]), at(&tep, 0), at(&tep, 1)
            )
        };
        out += &format!("\nTEST: {}", metrics(&res["test"], cls));
        out += &format!("\nNO SKILL ({}): {}", s(&res["baseline"]["rule"]), metrics(&res["baseline"], cls));
        if res["persistence"].is_object() {
            out += &format!("\nPERSISTENCE (\"what was last seen happens again\", {} rows): {}", ji(&res["persistence"]["rows"]), metrics(&res["persistence"], cls));
        }
        if res["data"].is_object() {
            out += &format!("\ndata version: {} · {} rows", left(&s(&res["data"]["sha256"]), 12), ji(&res["data"]["rows"]));
        }
        out += &format!("\nTRAIN: {}  (far above TEST = learned the past by heart)", metrics(&res["train"], cls));
        out += &trading_text(&res["trading"]);
        let refs = &res["references"];
        if is_obj(refs) {
            for name in ["har", "ewma"] {
                let vs = &refs[format!("vs_{name}")];
                let (p, pw) = (jn(&vs["p"]), jn(&vs["p_worse"]));
                out += &format!(
                    "\nAGAINST {} ({}): {} → the model {} (paired moving-block bootstrap on the test rows, p {}, p_worse {})",
                    name.to_uppercase(),
                    s(&refs[name]["rule"]),
                    metrics(&refs[name], cls),
                    if p < 0.05 { "does BETTER" } else if pw < 0.05 { "does WORSE" } else { "is not distinguishable" },
                    num(p, 3),
                    num(pw, 3)
                );
            }
            if res.get("move_threshold_pct").is_some() {
                out += &format!("\nbig move = the furthest move reaches {} %", num(jn(&res["move_threshold_pct"]), 3));
            }
        }
        let wfr = &res["walk_forward"];
        if is_obj(wfr) {
            let key = s(&wfr["metric"]);
            let bl: Vec<String> = arr(&wfr["blocks"])
                .iter()
                .map(|b| format!("{}→{} {} (trained on {} rows)", left(&s(&b["from"]), 10), left(&s(&b["to"]), 10), if cls { pct(jn(&b[&key]), 1) } else { num(jn(&b[&key]), 4) }, ji(&b["train_rows"])))
                .collect();
            out += &format!(
                "\nwalk-forward: TEST is over {} blocks, each predicted by a model retrained on every row before it ({} row(s) left out before each block); NO SKILL is each block's own; {} by block: {}",
                ji(&wfr["folds"]),
                ji(&wfr["gap_rows"]),
                key,
                bl.join(" | ")
            );
        }
        let cv = &res["cv"];
        if is_obj(cv) {
            out += &format!(
                "\ncross-validation ({} folds in time order): {} = {} ± {}",
                ji(&cv["folds"]),
                s(&cv["metric"]),
                if cls { pct(jn(&cv["mean"]), 1) } else { num(jn(&cv["mean"]), 4) },
                if cls { pct(jn(&cv["std"]), 1) } else { num(jn(&cv["std"]), 4) }
            );
        }
        let sm = &res["semi"];
        if is_obj(sm) {
            out += &format!(
                "\nsemi: {} labels kept ({}), {} hidden · same model, kept labels only: {} · every label: {} (balanced accuracy)",
                ji(&sm["labelled"]),
                pct(jn(&sm["share"]), 1),
                ji(&sm["hidden"]),
                pct(jn(&sm["labels_only"]["balanced_accuracy"]), 1),
                pct(jn(&sm["all_labels"]["balanced_accuracy"]), 1)
            );
            if sm.get("pseudo_labelled").is_some() {
                out += &format!(" · it labelled {} rows itself in {} round(s)", ji(&sm["pseudo_labelled"]), ji(&sm["iterations"]));
            }
            if ji(&sm["blank"]) > 0 {
                out += &format!(" · {} rows without a label in the file", ji(&sm["blank"]));
            }
        }
        let imp: Vec<String> = arr(&res["importances"]["items"]).iter().take(8).map(|v| format!("{} {}", s(&v["feature"]), pct(jn(&v["share"]), 1))).collect();
        if !imp.is_empty() {
            out += &format!("\nrelies on ({}): {}", s(&res["importances"]["method"]), imp.join(", "));
        }
        let cm = &res["confusion"];
        if is_obj(cm) {
            let (labels, mx) = (arr(&cm["labels"]), arr(&cm["matrix"]));
            let rows: Vec<String> = labels
                .iter()
                .enumerate()
                .map(|(i, l)| format!("actual {}: {}", ji(l), arr(mx.get(i).unwrap_or(&Value::Null)).iter().map(|v| ji(v).to_string()).collect::<Vec<_>>().join(" / ")))
                .collect();
            let cols: Vec<String> = labels.iter().map(|l| ji(l).to_string()).collect();
            out += &format!("\nconfusion on the test rows (columns = predicted {}): {}", cols.join(" / "), rows.join("; "));
        }
        let lt = &res["latest"];
        if is_obj(lt) {
            out += &format!(
                "\nlatest row {}: prediction {}{}",
                left(&s(&lt["date"]), 16),
                num(jn(&lt["prediction"]), 4),
                if lt.get("probability").is_some() { format!(", probability of class 1 {}", pct(jn(&lt["probability"]), 1)) } else { String::new() }
            );
        }
    } else if fam == "unsupervised" {
        out += &format!("\n{} · {} rows · all used, nothing predicted", s(&res["kind"]), ji(&res["rows"]));
        let q = &res["quality"];
        if is_obj(q) {
            out += &format!("\nquality: silhouette {} (−1..1), Davies-Bouldin {} (lower is better)", num(jn(&q["silhouette"]), 2), num(jn(&q["davies_bouldin"]), 2));
        }
        if res.get("bic").is_some() {
            out += &format!("\nBIC {}, AIC {} (lower is better, to compare runs with another number of groups)", num(jn(&res["bic"]), 0), num(jn(&res["aic"]), 0));
        }
        if jn(&res["noise_share"]) > 0.0 {
            out += &format!("\n{} of the rows fit no group (noise, label -1)", pct(jn(&res["noise_share"]), 1));
        }
        if ji(&res["clipped"]) > 0 {
            let sg = num(jn(&res["clip_sigma"]), 0);
            out += &format!("\n{} extreme values (beyond ±{sg}σ) were brought back to ±{sg}σ before grouping", ji(&res["clipped"]));
        }
        let scan = arr(&res["k_scan"]);
        if !scan.is_empty() {
            let ks: Vec<String> = scan.iter().map(|v| format!("k={} {}", ji(&v["k"]), num(v["silhouette"].as_f64().unwrap_or(0.0), 3))).collect();
            out += &format!("\nk scan, silhouette per number of groups (higher = better separated): {}", ks.join(", "));
        }
        for g in arr(&res["groups"]) {
            let why: Vec<String> = arr(&g["defining"]).iter().take(3).map(|w| format!("{} {}σ", s(&w["feature"]), num(w["z"].as_f64().unwrap_or(0.0), 1))).collect();
            out += &format!(
                "\ngroup {}: {} rows ({}), lasts ≈ {} rows, sets apart: {}",
                ji(&g["label"]),
                ji(&g["size"]),
                pct(jn(&g["share"]), 0),
                num(jn(&g["avg_stretch"]), 1),
                why.join(", ")
            );
            let o = &g["outcome"];
            if is_obj(o) {
                out += &format!(" · outcome after it: mean {}{}", num(jn(&o["mean"]), 4), if o["up_share"].is_number() { format!(", up {}", pct(jn(&o["up_share"]), 0)) } else { String::new() });
            }
        }
        let an: Vec<String> = arr(&res["anomalies"]).iter().take(10).map(|v| left(&s(&v["date"]), 10)).collect();
        if !an.is_empty() {
            out += &format!("\nmost unusual rows: {}", an.join(", "));
        }
        for c in arr(&res["components"]) {
            let t: Vec<String> = arr(&c["top"]).iter().map(|x| format!("{} {}", s(&x["feature"]), num(x["loading"].as_f64().unwrap_or(0.0), 2))).collect();
            out += &format!("\naxis: explains {}, made of {}", pct(jn(&c["explained"]), 1), t.join(", "));
        }
        let lt = &res["latest"];
        if is_obj(lt) {
            out += &format!("\nlatest row {}: group/flag {}", left(&s(&lt["date"]), 10), ji(&lt["label"]));
        }
    } else if fam == "self_supervised" {
        out += &format!("\n{} · {} windows of {} rows", headline(r), ji(&res["windows"]), ji(&res["window"]));
        let p = &res["probe"];
        if is_obj(p) {
            let cls = s(&p["task"]) == "classification";
            let k = if cls { "balanced_accuracy" } else { "mae" };
            let v = |n: &str| {
                let x = jn(&p[n][k]);
                if cls {
                    pct(x, 1)
                } else {
                    num(x, 4)
                }
            };
            out += &format!(
                "\nprobe ({k} on later windows): embeddings {}, raw last row {}, raw window {}, no skill {}",
                v("embeddings"),
                v("raw_now"),
                v("raw_window"),
                v("no_skill")
            );
            if p["persistence"].is_object() {
                out += &format!(", persistence (last seen value again) {}", v("persistence"));
            }
            out += &trading_text(&p["trading"]);
        }
        let hist = arr(&res["history"]);
        if !hist.is_empty() {
            let ep: Vec<String> = thinned(hist.len(), 20)
                .iter()
                .map(|&i| {
                    let h = &hist[i];
                    format!("{}: {} / {}", ji(&h["epoch"]), num(h["train"].as_f64().unwrap_or(0.0), 3), if h["valid"].is_number() { num(jn(&h["valid"]), 3) } else { "n/a".into() })
                })
                .collect();
            out += &format!("\nloss per epoch (training windows / later windows never trained on): {}", ep.join(", "));
        }
        let un: Vec<String> = arr(&res["unusual"]).iter().take(8).map(|x| left(&s(&x["date"]), 10)).collect();
        if !un.is_empty() {
            out += &format!("\nwindows hardest to rebuild/predict: {}", un.join(", "));
        }
    } else if fam == "reinforcement" {
        let line = |n: &str, o: &Value| {
            format!(
                "\n{n}: return {}, per year {}, Sharpe {}, max drawdown {}, trades {}, in the market {} of the time",
                pct(jn(&o["total_return"]), 1),
                pct(jn(&o["annual_return"]), 1),
                num(jn(&o["sharpe"]), 2),
                pct(jn(&o["max_drawdown"]), 1),
                ji(&o["trades"]),
                pct(jn(&o["exposure"]), 0)
            )
        };
        let (b, rnd) = (&res["benchmarks"], &res["benchmarks"]["random"]);
        let tep = arr(&res["test_period"]);
        out += &format!(
            "\ntest period {} → {} (never seen while learning), costs {} bp, simulation only",
            left(&tep.first().map(s).unwrap_or_default(), 10),
            left(&tep.get(1).map(s).unwrap_or_default(), 10),
            num(jn(&res["cost_bp"]), 1)
        );
        out += &(line("agent, test", &res["test"]) + &line("buy & hold, test", &b["buy_hold"]) + &line("flat (no position), test", &b["flat"]));
        out += &format!(
            "\nrandom agents trading as often: mean {}, 5–95% {} to {}; the agent beats {} of them (below 95% = within luck)",
            pct(jn(&rnd["mean"]), 1),
            pct(jn(&rnd["p05"]), 1),
            pct(jn(&rnd["p95"]), 1),
            pct(jn(&rnd["beaten"]), 0)
        );
        out += &(line("agent, training", &res["train"]) + "  (far above test = learned by heart)");
        let hist = arr(&res["history"]);
        if !hist.is_empty() {
            let ep: Vec<String> = thinned(hist.len(), 20)
                .iter()
                .map(|&i| format!("{}: {} / {}", ji(&hist[i]["episode"]), pct(jn(&hist[i]["train_return"]), 1), pct(jn(&hist[i]["test_return"]), 1)))
                .collect();
            out += &format!("\nresult per episode (training rows / test rows): {}", ep.join(", "));
        }
        out += &format!("\nlatest row: {}", s(&res["latest"]["action"]));
    }
    out
}

async fn run_get(a: Value, c: ToolCaller) -> ToolResult {
    let id = str_arg(&a, "run_id");
    let as_of = as_of_for("ml_run", &c);
    let Some(r) = runs::find(&id).filter(|r| visible_run(r, as_of)) else { return fail(format!("error: no run \"{id}\"; see ml_runs")) };
    let wait = int_arg(&a, "wait_seconds", 0, 0, 25) as u64;
    if wait > 0 && r.state == RunState::Running {
        let start = std::time::Instant::now();
        while start.elapsed().as_secs() < wait {
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            if runs::find(&id).map(|x| x.state != RunState::Running).unwrap_or(true) {
                break;
            }
        }
    }
    match runs::find(&id) {
        Some(r) => ok_text(run_report(&r)),
        None => fail("error: the run is gone"),
    }
}

async fn run_rows(a: Value, c: ToolCaller) -> ToolResult {
    let Some(r) = runs::find(&str_arg(&a, "run_id")).filter(|r| visible_run(r, as_of_for("ml_run_rows", &c))) else { return fail("error: no such run; see ml_runs") };
    if r.state != RunState::Done {
        return fail("error: the run is not finished");
    }
    let last = int_arg(&a, "last_rows", 20, 1, 200) as usize;
    tokio::task::spawn_blocking(move || match rows_of(&r, last) {
        Some((file, header, rows)) => {
            let mut out = format!("{file} of run {}, last {} rows\n{}\n", r.id, rows.len(), header.join(","));
            for row in rows {
                out += &row.join(",");
                out.push('\n');
            }
            ok_text(out)
        }
        None => fail("error: no rows for this run"),
    })
    .await
    .unwrap_or_else(|e| fail(format!("error: {e}")))
}

/// The latest rows a finished training wrote (never through a link the trainer planted), embeddings (emb_0…) left out:
/// (file, header, rows)
pub fn rows_of(r: &Run, last: usize) -> Option<(String, Vec<String>, Vec<Vec<String>>)> {
    let file = runs::rows_file(r);
    let path = runs::run_file(r, file);
    if path.is_empty() {
        return None;
    }
    let head = {
        use std::io::BufRead;
        let f = std::fs::File::open(&path).ok()?;
        std::io::BufReader::new(f).lines().next()?.ok()?
    };
    let header = ds::csv_cells(head.trim_end_matches('\r'));
    let keep: Vec<usize> = (0..header.len()).filter(|k| !header[*k].starts_with("emb_")).collect();
    let rows = ds::last_lines(&path, last);
    let h: Vec<String> = keep.iter().map(|k| header[*k].clone()).collect();
    let out: Vec<Vec<String>> = rows
        .iter()
        .map(|row| {
            let c: Vec<&str> = row.split(',').collect();
            keep.iter().map(|k| c.get(*k).copied().unwrap_or("").to_string()).collect()
        })
        .collect();
    Some((file.to_string(), h, out))
}

// ------------------------------------------------------------------------------------------------ compare
async fn ml_compare(a: Value, c: ToolCaller) -> ToolResult {
    let (mut chosen, error) = comparison::choose(&a, c.env);
    if !error.is_empty() {
        return fail(format!("error: {error}; see ml_runs"));
    }
    // evaluation mode: only the trainings on data sets cut at or before the moment
    let as_of = as_of_for("ml_compare", &c);
    if as_of > 0 {
        let mut seen = vec![];
        for r in chosen {
            let at = ds::dataset_as_of(&r.data_path);
            if !r.data_path.is_empty() && at > 0 && at <= as_of {
                seen.push(r);
            } else if a.get("run_ids").is_some() {
                return fail(format!("error: no run \"{}\"; see ml_runs", r.id));
            }
        }
        chosen = seen;
    }
    let inp = tokio::task::spawn_blocking(move || comparison::gather(&chosen)).await.unwrap_or_default();
    if inp.items.len() < 2 {
        return fail(format!(
            "error: {} finished training(s) selected; at least two are needed (ml_runs lists them; filters: market, family, algorithm, target, only_this_environment)",
            inp.items.len()
        ));
    }
    // prediction files can hold tens of thousands of rows and the test is resampled: off the runtime
    let text = tokio::task::spawn_blocking(move || comparison::to_text(&comparison::build(&inp))).await.unwrap_or_default();
    ok_text_long(text)
}
/// ml_compare caps its own text (9000 characters)
fn ok_text_long(s: String) -> ToolResult {
    ToolResult::ok(s)
}

pub fn register(r: &mut Registry) {
    const S: &str = "ml";
    let fam = "supervised, unsupervised, semi_supervised, self_supervised or reinforcement";
    r.tool(ToolDef::new("ml_status", S, "AI › ML: whether the Python environment is ready, which libraries are available, the training running now.", schema(vec![], &[]), status).clock(Clock::Timeless));
    r.tool(
        ToolDef::new(
            "ml_methods",
            S,
            "The learning families and their algorithms; with a family, each algorithm's parameters (names, ranges, defaults).",
            schema(vec![("family", st(&format!("{fam}; empty = overview")))], &[]),
            methods,
        )
        .clock(Clock::Timeless),
    );
    r.tool(ToolDef::new("ml_datasets", S, "Data sets available for training: id, rows, period, numeric columns.", schema(vec![], &[]), datasets).clock(Clock::AsOf));
    r.tool(
        ToolDef::new(
            "ml_load_dataset",
            S,
            "Builds a data set from Deepwater's data: prices of a market (with ready-made features); technical-data: Data › Technical data's stored \
bars of a recorded pair (Binance crypto with volumes and taker-buy share, or Dukascopy forex), gaps and the pair's indicators of Charts' \
engine (and their distance to the close), the newest rows, warm-up bars left out; a country's macro table; or a COT market with its futures price.",
            schema(
                vec![
                    ("source", st("prices, technical-data, macro or cot")),
                    ("key", st("prices: symbol (EURUSD, XAUUSD, SPX…); technical-data: a recorded pair, BINANCE:BTCUSDT (default), ETHUSDT, EURUSD…; macro: country code (us, fr, ez…); cot: market id (EUR, GOLD…)")),
                    ("interval", st("prices: 1d (default), 1wk or 1h; technical-data: 1m, 5m, 15m, 1h (default), 4h, 1D or 1W")),
                    ("rows", integer("technical-data only: the newest bars to take: 50000, 200000 (default), 500000 or 1000000 (another number goes up to the next of these)")),
                    ("keep_warm", boolean("technical-data only: keep the first 600 bars of the series (long averages not settled), default false")),
                    (
                        "order_flow",
                        boolean(
                            "technical-data only (Binance pairs recording them, 1m to 1D): add the order flow columns (fp_spot_* / fp_perp_* footprint \
per bar: delta, POC, value area, imbalances, stacks, deltas at the lows and highs; depth_*: the perpetual's book \
imbalance at ±0.2/1/5 % and depth changes; oi_*: open interest change and long/short ratios) and keep only the \
bars they cover, so a run on the bar columns alone and one with them are trained on the same rows. Default false",
                        ),
                    ),
                ],
                &["source"],
            ),
            load_dataset,
        )
        .clock(Clock::AsOf),
    );
    r.tool(
        ToolDef::new(
            "ml_read_dataset",
            S,
            "The latest rows of a data set (date and chosen columns).",
            schema(
                vec![("dataset_id", st("from ml_datasets")), ("columns", strings("columns to read; empty = every numeric column")), ("last_rows", integer("rows from the end, default 20, max 200"))],
                &["dataset_id"],
            ),
            read_dataset,
        )
        .clock(Clock::AsOf),
    );
    r.tool(
        ToolDef::new(
            "ml_train",
            S,
            "Starts one training on a data set (one at a time; it runs in a sandbox). Returns its run id; read the result with ml_run.",
            schema(
                vec![
                    ("dataset_id", st("from ml_datasets")),
                    ("family", st(fam)),
                    ("algorithm", st("an algorithm id of that family (ml_methods)")),
                    ("target", st("a numeric column: target, outcome, probe or traded price depending on the family")),
                    ("target_transform", st("raw, change, pct_change, direction; or how much a price moves: realized_vol, range, abs_return, big_move")),
                    ("move_pct", number("big_move: the move (% from the price now) that counts as big; default the training rows' 80th percentile")),
                    ("horizon", integer("rows ahead for the target (default 1)")),
                    ("features", strings("numeric columns to learn from; empty = all but raw price levels")),
                    ("lags", integer("past values of each feature too, 0..10")),
                    ("params", json!({ "type": "object", "description": "the algorithm's parameters (ml_methods with its family); omitted = defaults" })),
                    ("test_size", number("share of the latest rows held out for testing, 0.05..0.5, default 0.2")),
                    ("cv_folds", integer("supervised: time-series cross-validation folds, 0..10")),
                    (
                        "validation",
                        st("supervised: split (default: one model trained once before the test part) or walk_forward (the test \
part cut into wf_folds blocks, each predicted by a model retrained on every row before it, the rows \
whose target reaches into the block left out: how a model retrained regularly would have done; same \
test rows as split, so ml_compare compares the two)"),
                    ),
                    ("wf_folds", integer("walk_forward: blocks of the test part, 2..20, default 5")),
                    (
                        "trade_side",
                        st("supervised, a price target: how the test predictions are traded after costs (the result's \
TRADED block): long (default: long when the model says up, flat otherwise) or long_short"),
                    ),
                    (
                        "cost_bp",
                        number("supervised: the cost a side for that trading, in basis points; default by market: Binance 15 \
(0.10 % fee + 0.05 % slippage, as the Strategy tester), forex 2, others 5"),
                    ),
                    ("task", st("supervised: auto, classification or regression")),
                    ("name", st("optional short name")),
                ],
                &["dataset_id", "family", "algorithm"],
            ),
            train,
        )
        .clock(Clock::AsOf),
    );
    r.tool(
        ToolDef::new(
            "ml_runs",
            S,
            "The latest trainings (the user's and the AIs'): id, family, algorithm, data, state, main result.",
            schema(vec![("last", integer("how many, default 10, max 30"))], &[]),
            runs_list,
        )
        .clock(Clock::AsOf),
    );
    r.tool(
        ToolDef::new(
            "ml_run",
            S,
            "One training's full result, read from its result file: metrics against the no-skill baseline, groups, probe, simulated trading… Can wait for it to finish.",
            schema(vec![("run_id", st("from ml_train or ml_runs")), ("wait_seconds", integer("wait up to this many seconds (max 25) while it is still running"))], &["run_id"]),
            run_get,
        )
        .clock(Clock::AsOf),
    );
    r.tool(
        ToolDef::new(
            "ml_run_rows",
            S,
            "The latest rows a finished training wrote: predictions vs actual (supervised), group per row (unsupervised), simulated equity (reinforcement).",
            schema(vec![("run_id", st("a finished run")), ("last_rows", integer("rows from the end, default 20, max 200"))], &["run_id"]),
            run_rows,
        )
        .clock(Clock::AsOf),
    );
    r.tool(
        ToolDef::new(
            "ml_compare",
            S,
            "Compares finished trainings with figures Deepwater computes from their files (quote them; do not recompute). Two modes, \
chosen from the runs: SAME MARKET (one question — what is predicted, traded or grouped — on one market and test period): \
ranked, each against no skill and against persistence (the last seen value again) with a paired test on its test rows, the top \
two against each other, and the number of tries \
on that question and market (the best of many tries looks good by chance); SEVERAL MARKETS (one setup run on several \
markets): each against its own market's no skill or buy & hold, how many markets it beats. Other runs are listed apart. \
Give run_ids, or filters (newest first).",
            schema(
                vec![
                    ("run_ids", strings("runs to compare (from ml_runs / ml_train); omitted = the filters below")),
                    ("market", st("filter: part of the data set's name, e.g. BTCUSDT, EUR/USD")),
                    ("family", st("filter: supervised, unsupervised, semi_supervised, self_supervised or reinforcement")),
                    ("algorithm", st("filter: an algorithm id")),
                    ("target", st("filter: the target column")),
                    ("only_this_environment", boolean("filter: only the runs this environment started")),
                    ("last", integer("filters: how many of the newest matching runs, default 40, max 200")),
                ],
                &[],
            ),
            ml_compare,
        )
        .timeout_ms(120_000)
        .clock(Clock::AsOf),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    fn caller(as_of: Option<i64>) -> ToolCaller {
        ToolCaller { env: 1, model: "test".into(), as_of: as_of.and_then(|t| chrono::DateTime::from_timestamp(t, 0)) }
    }
    #[tokio::test]
    async fn methods_list_the_catalogue_and_refuse_unknown_families() {
        let r = methods(json!({ "family": "reinforcement" }), caller(None)).await;
        assert!(r.ok, "{}", r.text);
        assert!(r.text.contains("## reinforcement:"));
        assert!(r.text.contains("- q_learning"));
        assert!(r.text.contains("params: episodes (integer 1..500, default 50)"));
        assert!(r.text.contains("positions (one of long_short/long_only, default long_short)"));
        let bad = methods(json!({ "family": "deep" }), caller(None)).await;
        assert!(!bad.ok);
        assert!(bad.text.starts_with("error: unknown family \"deep\""));
    }
    #[tokio::test]
    async fn arguments_are_checked_never_guessed() {
        let r = load_dataset(json!({ "source": "files" }), caller(None)).await;
        assert!(!r.ok && r.text.starts_with("error: source must be prices, technical-data, macro or cot"));
        let r = load_dataset(json!({ "source": "prices", "key": "NOPE" }), caller(None)).await;
        assert!(!r.ok && r.text.starts_with("error: no market \"NOPE\". Symbols include:"));
        let r = load_dataset(json!({ "source": "prices", "key": "EURUSD", "interval": "5m" }), caller(None)).await;
        assert!(!r.ok && r.text == "error: interval must be 1d, 1wk or 1h");
        let r = load_dataset(json!({ "source": "cot", "key": "ZZZ" }), caller(None)).await;
        assert!(!r.ok && r.text.starts_with("error: no COT market \"ZZZ\". Ids:"));
        let r = read_dataset(json!({ "dataset_id": "../../secrets" }), caller(None)).await;
        assert!(!r.ok && r.text == "error: unknown dataset_id; see ml_datasets");
    }
    #[tokio::test]
    async fn evaluation_mode_refuses_what_it_cannot_cut() {
        let r = load_dataset(json!({ "source": "prices", "key": "EURUSD" }), caller(Some(1_762_783_200))).await;
        assert!(!r.ok);
        assert_eq!(r.text, "refused: this environment is in evaluation mode at 2025-11-10 14:00 UTC: only source technical-data can be cut at that moment");
        let d = datasets(json!({}), caller(Some(1_762_783_200))).await;
        assert!(d.text.starts_with("EVALUATION MODE: as of 2025-11-10 14:00 UTC"));
        assert!(!visible_set("prices-eurusd-1d", 1_762_783_200));
        assert!(visible_set("technical-data-binance_btcusdt-1h-200000-asof-202511101300", 1_762_783_200));
        assert!(!visible_set("technical-data-binance_btcusdt-1h-200000-asof-202511101500", 1_762_783_200));
    }
    #[tokio::test]
    async fn compare_needs_two_finished_trainings() {
        let r = ml_compare(json!({ "run_ids": ["nope"] }), caller(None)).await;
        assert!(!r.ok && r.text.starts_with("error: unknown run id(s): nope"));
        let r = ml_compare(json!({}), caller(None)).await;
        assert!(!r.ok && r.text.contains("at least two are needed"));
    }
    #[test]
    fn thinned_epochs_keep_the_ends() {
        assert_eq!(thinned(100, 20).len(), 20);
        assert_eq!(*thinned(100, 20).last().unwrap(), 99);
        assert_eq!(thinned(5, 20), vec![0, 1, 2, 3, 4]);
    }
}
