//! Comparing finished trainings (port of src/ml/Comparison): the same report for the agents (ml_compare, as English
//! text) and for the user (AI › ML, COMPARE: tables in the interface language). Every figure comes from the runs' own
//! files (result.json, predictions.csv / probe_predictions.csv) and compare.rs.
//!
//! Two questions, never mixed:
//!   SAME MARKET     — several setups of one question on one market, one test period and one version of the data set:
//!                     ranked by edge over no skill, each against no skill and persistence (paired block bootstrap), the
//!                     top two against each other, the setups tried on that market and question (Bonferroni).
//!   SEVERAL MARKETS — one setup on several markets: each against its own market's no skill / persistence / buy & hold.
//! Anything else is listed apart, with the reason.
use crate::compare as cmp;
use crate::qtfmt::f as qf;
use crate::runs::{self, run_file, Run, RunState};
use dw_charts::trials;
use dw_data::technicaldata::qtjson;
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

const NAN: f64 = f64::NAN;
fn jn(v: &Value) -> f64 {
    v.as_f64().unwrap_or(NAN)
}
fn s(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}
fn int_or(v: &Value, def: i64) -> i64 {
    match v.as_f64() {
        Some(x) if x.fract() == 0.0 => x as i64,
        _ => def,
    }
}
fn family_group(f: &str) -> String {
    if f == "semi_supervised" {
        "supervised".into()
    } else {
        f.into()
    }
}
fn left(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// What a run brings to a comparison.
#[derive(Clone, Debug, Default)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub market: String,
    pub family: String,
    pub algorithm: String,
    pub task: String,
    pub target: String,
    pub transform: String,
    pub kind: String,
    pub params: String,
    pub features: String,
    pub by: String,
    pub predictions: String,
    pub horizon: i64,
    pub lags: i64,
    pub test_size: f64,
    pub test_period: String,
    pub created: String,
    pub result: Value,
    pub job: Value,
    pub data_hash: String,
    pub refs_why: String,
    pub question: String,
    pub setup: String,
}

pub fn item_of(r: &Run) -> Item {
    let mut it = Item {
        id: r.id.clone(),
        name: r.name.clone(),
        market: r.dataset.clone(),
        created: r.created.clone(),
        result: r.result.clone(),
        job: r.job.clone(),
        by: r.by.clone(),
        ..Default::default()
    };
    let job = &r.job;
    let res = &r.result;
    it.family = job["family"].as_str().unwrap_or("supervised").to_string();
    it.algorithm = s(&job["algorithm"]);
    it.task = res["task"].as_str().map(|x| x.to_string()).unwrap_or_else(|| s(&job["task"]));
    it.target = s(&job["target"]);
    it.transform = job["target_transform"].as_str().unwrap_or("raw").to_string();
    it.horizon = int_or(&job["horizon"], 1);
    it.lags = int_or(&job["lags"], 0);
    it.test_size = job["test_size"].as_f64().unwrap_or(0.2);
    it.kind = s(&res["kind"]);
    it.params = qtjson::compact(&Value::Object(job["params"].as_object().cloned().unwrap_or_default()));
    let mut feats: Vec<String> = res["features"].as_array().map(|a| a.iter().map(s).collect()).unwrap_or_default();
    if feats.is_empty() {
        feats = job["features"].as_array().map(|a| a.iter().map(s).collect()).unwrap_or_default();
    }
    feats.sort();
    it.features = feats.join(",");
    if let Some(tp) = res["test_period"].as_array().filter(|a| a.len() == 2) {
        it.test_period = format!("{} → {}", left(&s(&tp[0]), 10), left(&s(&tp[1]), 10));
    }
    let fg = family_group(&it.family);
    if fg == "supervised" {
        it.predictions = run_file(r, "predictions.csv");
    }
    if it.family == "self_supervised" {
        it.predictions = run_file(r, "probe_predictions.csv");
        it.task = s(&res["probe"]["task"]);
        it.horizon = int_or(&res["probe"]["horizon"], 1);
    }
    it.data_hash = left(&s(&res["data"]["sha256"]), 12);
    let rj = run_file(r, "refs.json");
    if !rj.is_empty() {
        if let Ok(b) = std::fs::read(&rj) {
            let b = &b[..b.len().min(4096)];
            if let Ok(o) = serde_json::from_slice::<Value>(b) {
                if !o["ok"].as_bool().unwrap_or(true) {
                    it.refs_why = left(&s(&o["why"]), 160);
                }
            }
        }
    }
    it.question = if fg == "supervised" {
        format!("{} of {} {}, {} row(s) ahead", it.task, it.transform, it.target, it.horizon)
    } else if fg == "reinforcement" {
        let price = res["price"].as_str().map(|x| x.to_string()).unwrap_or_else(|| it.target.clone());
        format!("trading {} ({}, cost {} bp)", price, s(&res["positions"]), qf(jn(&res["cost_bp"]), 1))
    } else if fg == "unsupervised" {
        format!("{} on features {}", if it.kind.is_empty() { "unsupervised" } else { &it.kind }, left(&it.features, 120))
    } else {
        let pr = &res["probe"];
        format!("embeddings, probe: {} of {} {}, {} row(s) ahead", s(&pr["task"]), s(&pr["transform"]), s(&pr["target"]), int_or(&pr["horizon"], 0))
    };
    it.question = format!("{fg} · {}", it.question);
    it.setup = [fg.clone(), it.algorithm.clone(), it.params.clone(), it.features.clone(), it.lags.to_string(), qf(it.test_size, 3), it.question.clone()].join("|");
    // walk-forward is another setup (the same with one cut is not)
    if job["validation"].as_str() == Some("walk_forward") {
        let n = int_or(&job["wf_folds"], 5);
        it.setup += &format!("|wf{n}");
        it.algorithm += &format!(" · walk-forward {n}");
    }
    it
}

/// the family of a training in the trial registry: its market and question
fn trial_family(it: &Item) -> String {
    format!("ml|{}\x1f{}", it.market, it.question)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Predict,
    Trade,
    Groups,
    Probe,
}
fn kind_of(it: &Item) -> Kind {
    match family_group(&it.family).as_str() {
        "reinforcement" => Kind::Trade,
        "unsupervised" => Kind::Groups,
        "self_supervised" => Kind::Probe,
        _ => Kind::Predict,
    }
}

struct Score {
    value: f64,
    reference: f64,
    edge: f64,
    key: String,
    values: bool,
}
fn score_of(it: &Item) -> Score {
    let mut sc = Score { value: NAN, reference: NAN, edge: NAN, key: String::new(), values: false };
    let res = &it.result;
    match kind_of(it) {
        Kind::Predict => {
            let (te, base) = (&res["test"], &res["baseline"]);
            if it.task == "classification" {
                sc.key = "balanced_accuracy".into();
                sc.value = jn(&te["balanced_accuracy"]);
                sc.reference = jn(&base["balanced_accuracy"]);
                sc.edge = sc.value - sc.reference;
            } else {
                sc.key = "mae".into();
                sc.values = true;
                sc.value = jn(&te["mae"]);
                sc.reference = jn(&base["mae"]);
                sc.edge = if sc.reference > 0.0 { (sc.reference - sc.value) / sc.reference } else { NAN };
            }
        }
        Kind::Trade => {
            sc.key = "test_return".into();
            sc.value = jn(&res["test"]["total_return"]);
            sc.reference = jn(&res["benchmarks"]["buy_hold"]["total_return"]);
            sc.edge = sc.value - sc.reference;
        }
        Kind::Groups => {
            sc.key = "silhouette".into();
            sc.value = jn(&res["quality"]["silhouette"]);
            sc.edge = sc.value;
        }
        Kind::Probe => {
            let pr = &res["probe"];
            if pr["task"].as_str() == Some("classification") {
                sc.key = "probe_balanced_accuracy".into();
                sc.value = jn(&pr["embeddings"]["balanced_accuracy"]);
                sc.reference = jn(&pr["no_skill"]["balanced_accuracy"]);
                sc.edge = sc.value - sc.reference;
            } else {
                sc.key = "probe_mae".into();
                sc.values = true;
                sc.value = jn(&pr["embeddings"]["mae"]);
                sc.reference = jn(&pr["no_skill"]["mae"]);
                sc.edge = if sc.reference > 0.0 { (sc.reference - sc.value) / sc.reference } else { NAN };
            }
        }
    }
    sc
}

#[derive(Default)]
struct Cache {
    preds: HashMap<String, cmp::Preds>,
    /// Each run's bootstraps (against its no skill, against persistence), done once: a run can sit in two groups.
    stats: HashMap<String, (f64, VsPersistence)>,
}
impl Cache {
    fn of(&mut self, it: &Item) -> &cmp::Preds {
        self.preds.entry(it.id.clone()).or_insert_with(|| cmp::read_predictions(&it.predictions))
    }
    /// Reads the predictions of the runs that will be scored and does their bootstraps, the runs spread over the cores
    /// (each is independent and seeded: the results are those of one run after another).
    fn warm(&mut self, items: &[Item]) {
        let mut seen = HashSet::new();
        let todo: Vec<&Item> = items
            .iter()
            .filter(|it| matches!(kind_of(it), Kind::Predict | Kind::Probe) && !self.stats.contains_key(&it.id) && seen.insert(it.id.clone()))
            .collect();
        if todo.is_empty() {
            return;
        }
        type Done = (String, cmp::Preds, f64, VsPersistence);
        let out: Vec<parking_lot::Mutex<Option<Done>>> = todo.iter().map(|_| parking_lot::Mutex::new(None)).collect();
        let next = std::sync::atomic::AtomicUsize::new(0);
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).min(todo.len());
        let cached = &self.preds;
        std::thread::scope(|sc| {
            for _ in 0..threads {
                sc.spawn(|| loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(it) = todo.get(i) else { break };
                    let p = cached.get(&it.id).cloned().unwrap_or_else(|| cmp::read_predictions(&it.predictions));
                    let (np, vp) = (p_vs_no_skill_of(it, &p), vs_persistence_of(it, &p));
                    *out[i].lock() = Some((it.id.clone(), p, np, vp));
                });
            }
        });
        for (id, p, np, vp) in out.into_iter().filter_map(|m| m.into_inner()) {
            self.stats.insert(id.clone(), (np, vp));
            self.preds.insert(id, p);
        }
    }
}
fn resamples(rows: usize) -> usize {
    if rows > 5000 {
        400
    } else {
        1000
    }
}
const SEED: u32 = 12345;

/// A run against its no skill, on its own test rows: the no_skill column when the file has it, else the constant from
/// result.json; NaN when neither is known.
fn p_vs_no_skill(it: &Item, cache: &mut Cache) -> f64 {
    if let Some((np, _)) = cache.stats.get(&it.id) {
        return *np;
    }
    p_vs_no_skill_of(it, cache.of(it))
}
fn p_vs_no_skill_of(it: &Item, p: &cmp::Preds) -> f64 {
    if !p.ok() {
        return NAN;
    }
    let cls = it.task == "classification";
    let reference: Vec<f64> = if p.no_skill.len() == p.actual.len() && p.no_skill.iter().all(|v| v.is_finite()) {
        p.no_skill.clone()
    } else {
        let base = if it.family == "self_supervised" { &it.result["probe"]["no_skill"] } else { &it.result["baseline"] };
        let constant = if cls { jn(&base["class"]) } else { jn(&base["value"]) };
        if !constant.is_finite() {
            return NAN;
        }
        vec![constant; p.actual.len()]
    };
    cmp::paired_bootstrap(&p.actual, &p.predicted, &reference, cls, it.horizon.max(5) as usize, resamples(p.actual.len()), SEED).p
}

#[derive(Clone, Copy)]
struct VsPersistence {
    score: f64,
    edge: f64,
    p: f64,
}
fn vs_persistence(it: &Item, cache: &mut Cache) -> VsPersistence {
    if let Some((_, vp)) = cache.stats.get(&it.id) {
        return *vp;
    }
    vs_persistence_of(it, cache.of(it))
}
fn vs_persistence_of(it: &Item, p: &cmp::Preds) -> VsPersistence {
    let mut v = VsPersistence { score: NAN, edge: NAN, p: NAN };
    if !p.ok() || p.persistence.len() != p.actual.len() {
        return v;
    }
    let (mut a, mut m, mut r) = (vec![], vec![], vec![]);
    for i in 0..p.actual.len() {
        if p.persistence[i].is_finite() {
            a.push(p.actual[i]);
            m.push(p.predicted[i]);
            r.push(p.persistence[i]);
        }
    }
    if a.len() < 10 {
        return v;
    }
    let cls = it.task == "classification";
    let t = cmp::paired_bootstrap(&a, &m, &r, cls, it.horizon.max(5) as usize, resamples(a.len()), SEED);
    v.p = t.p;
    if cls {
        v.score = t.score_b;
        v.edge = t.score_a - t.score_b;
    } else {
        v.score = -t.score_b;
        v.edge = if -t.score_b > 0.0 { (-t.score_b - -t.score_a) / -t.score_b } else { NAN };
    }
    v
}
fn adj(p: f64, n: i64) -> f64 {
    if p.is_finite() {
        cmp::adjusted(p, n)
    } else {
        NAN
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub id: String,
    pub name: String,
    pub market: String,
    pub algorithm: String,
    pub params: String,
    pub copies: i64,
    pub tries: i64,
    pub value: f64,
    pub reference: f64,
    pub edge: f64,
    pub p: f64,
    pub adj_p: f64,
    pub pers_score: f64,
    pub pers_edge: f64,
    pub pers_p: f64,
    pub pers_adj_p: f64,
    pub trade_net: f64,
    pub trade_sharpe: f64,
    pub trade_buy_hold: f64,
    pub trade_p: f64,
    pub trade_cost_bp: f64,
    pub har_p: f64,
    pub har_p_worse: f64,
    pub ewma_p: f64,
    pub ewma_p_worse: f64,
    pub beaten: f64,
    pub sharpe: f64,
    pub max_drawdown: f64,
    pub groups: i64,
    pub silhouette: f64,
    pub davies_bouldin: f64,
    pub bic: f64,
    pub longest: f64,
}
impl Row {
    fn of(it: &Item) -> Row {
        Row {
            id: it.id.clone(),
            name: it.name.clone(),
            market: it.market.clone(),
            algorithm: it.algorithm.clone(),
            params: it.params.clone(),
            copies: 1,
            tries: 0,
            value: NAN,
            reference: NAN,
            edge: NAN,
            p: NAN,
            adj_p: NAN,
            pers_score: NAN,
            pers_edge: NAN,
            pers_p: NAN,
            pers_adj_p: NAN,
            trade_net: NAN,
            trade_sharpe: NAN,
            trade_buy_hold: NAN,
            trade_p: NAN,
            trade_cost_bp: NAN,
            har_p: NAN,
            har_p_worse: NAN,
            ewma_p: NAN,
            ewma_p_worse: NAN,
            beaten: NAN,
            sharpe: NAN,
            max_drawdown: NAN,
            groups: 0,
            silhouette: NAN,
            davies_bouldin: NAN,
            bic: NAN,
            longest: NAN,
        }
    }
}

fn predict_row(row: &mut Row, it: &Item, n: i64, cache: &mut Cache) {
    let sc = score_of(it);
    row.value = sc.value;
    row.reference = sc.reference;
    row.edge = sc.edge;
    row.p = p_vs_no_skill(it, cache);
    row.adj_p = adj(row.p, n);
    let vp = vs_persistence(it, cache);
    row.pers_score = vp.score;
    row.pers_edge = vp.edge;
    row.pers_p = vp.p;
    row.pers_adj_p = adj(vp.p, n);
    let refs = &it.result["references"];
    if refs.as_object().map(|o| !o.is_empty()).unwrap_or(false) {
        row.har_p = jn(&refs["vs_har"]["p"]);
        row.har_p_worse = jn(&refs["vs_har"]["p_worse"]);
        row.ewma_p = jn(&refs["vs_ewma"]["p"]);
        row.ewma_p_worse = jn(&refs["vs_ewma"]["p_worse"]);
    }
    let mut tr = &it.result["trading"];
    if !tr.as_object().map(|o| !o.is_empty()).unwrap_or(false) {
        tr = &it.result["probe"]["trading"]; // a self-supervised probe
    }
    if tr.as_object().map(|o| !o.is_empty()).unwrap_or(false) {
        let x1 = &tr["model"]["x1"];
        row.trade_net = jn(&x1["total_return"]);
        row.trade_sharpe = jn(&x1["sharpe"]);
        row.trade_buy_hold = jn(&tr["buy_hold"]["total_return"]);
        row.trade_p = jn(&tr["vs_constant"]["p"]);
        row.trade_cost_bp = jn(&tr["cost_bp"]);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Verdict {
    None,
    BeatsBoth,
    BeatsNoSkillOnly,
    BeatsNoSkill,
    Worse,
    NotBetter,
    Luck,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    SameMarket,
    OneSetupOnly,
    SeveralMarkets,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub mode: Mode,
    pub kind: Kind,
    /// scores are errors (MAE): lower is better
    pub values: bool,
    pub market: String,
    pub question: String,
    pub test_period: String,
    pub data_hash: String,
    pub algorithm: String,
    pub params: String,
    pub score_key: String,
    pub setups: i64,
    pub tries: i64,
    pub rows: Vec<Row>,
    pub top_a: String,
    pub top_b: String,
    pub top_rows: i64,
    pub top_diff: f64,
    pub top_p: f64,
    pub verdict: Verdict,
    pub pers_better: bool,
    pub beats_persistence: bool,
    pub verdict_adj_p: f64,
    pub pbo: f64,
    pub pbo_rows: i64,
    pub pbo_splits: i64,
    pub noise_lo: f64,
    pub noise_hi: f64,
    pub beat: i64,
    pub sig: i64,
    pub known: i64,
    pub mean_edge: f64,
    pub only_run: String,
    pub copies_only: i64,
}
impl Group {
    fn new(mode: Mode, kind: Kind) -> Group {
        Group {
            mode,
            kind,
            values: false,
            market: String::new(),
            question: String::new(),
            test_period: String::new(),
            data_hash: String::new(),
            algorithm: String::new(),
            params: String::new(),
            score_key: String::new(),
            setups: 0,
            tries: 0,
            rows: vec![],
            top_a: String::new(),
            top_b: String::new(),
            top_rows: 0,
            top_diff: NAN,
            top_p: NAN,
            verdict: Verdict::None,
            pers_better: false,
            beats_persistence: false,
            verdict_adj_p: NAN,
            pbo: NAN,
            pbo_rows: 0,
            pbo_splits: 0,
            noise_lo: NAN,
            noise_hi: NAN,
            beat: 0,
            sig: 0,
            known: 0,
            mean_edge: NAN,
            only_run: String::new(),
            copies_only: 0,
        }
    }
}

/// The best run against both references, after the tries.
fn verdict_of(g: &mut Group) {
    let b = &g.rows[0];
    // 1 beats, 0 not distinguishable, -1 worse (significantly), 2 unknown, 3 / -2 edge known, no test
    let state = |edge: f64, a: f64| -> i32 {
        if !edge.is_finite() {
            return 2;
        }
        if !a.is_finite() {
            return if edge > 0.0 { 3 } else { -2 };
        }
        if a < 0.05 {
            return if edge > 0.0 { 1 } else { -1 };
        }
        0
    };
    let s_n = state(b.edge, b.adj_p);
    let s_p = state(b.pers_edge, b.pers_adj_p);
    g.verdict_adj_p = b.adj_p;
    g.beats_persistence = s_p == 1;
    g.verdict = if s_n == 1 && s_p == 1 {
        Verdict::BeatsBoth
    } else if s_n == 1 && (s_p == 0 || s_p == -1) {
        g.pers_better = s_p == -1;
        Verdict::BeatsNoSkillOnly
    } else if s_n == 1 {
        Verdict::BeatsNoSkill
    } else if s_n == -1 {
        Verdict::Worse
    } else if s_n == -2 || (b.edge.is_finite() && b.edge <= 0.0) {
        Verdict::NotBetter
    } else if s_n == 0 {
        Verdict::Luck
    } else {
        Verdict::Unknown
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Why {
    Alone,
    OtherPeriod,
    OtherData,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Excluded {
    pub id: String,
    pub market: String,
    pub algorithm: String,
    pub question: String,
    pub why: Why,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub compared: i64,
    pub left_out: Vec<String>,
    pub groups: Vec<Group>,
    pub not_compared: Vec<Excluded>,
    /// run id, why (the trainer's words)
    pub without_refs: Vec<(String, String)>,
    /// no group at all
    pub nothing: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Input {
    pub items: Vec<Item>,
    /// market + "\x1f" + question → different setups tried, over every finished run
    pub tries: HashMap<String, i64>,
    /// "id running" / "id failed"…: chosen but not finished
    pub left_out: Vec<String>,
}

/// ml_compare's arguments → the runs: run_ids, or the filters (market, family, algorithm, target, last,
/// only_this_environment: the runs environment `env` started; -1 = none). Err for unknown run ids (with those found).
/// `as_of` > 0 (evaluation mode): only the trainings on data sets cut at or before the moment, filtered before `last`
/// is counted (filtered after, the newest 40 trainings on present data would hide every one the moment may see).
pub fn choose(a: &Value, env: i32, as_of: i64) -> (Vec<Run>, String) {
    choose_from(runs::list(), a, env, as_of)
}
fn choose_from(all: Vec<Run>, a: &Value, env: i32, as_of: i64) -> (Vec<Run>, String) {
    let seen = |r: &Run| {
        if as_of <= 0 {
            return true;
        }
        let at = crate::datasets::dataset_as_of(&r.data_path);
        !r.data_path.is_empty() && at > 0 && at <= as_of
    };
    let ids: Vec<String> = a["run_ids"].as_array().map(|v| v.iter().map(|x| s(x).trim().to_string()).filter(|x| !x.is_empty()).collect()).unwrap_or_default();
    if !ids.is_empty() {
        let mut chosen = vec![];
        let mut unknown = vec![];
        for id in &ids {
            // one the moment may not see is unknown, as in ml_runs
            match all.iter().find(|r| &r.id == id && seen(r)) {
                Some(r) => chosen.push(r.clone()),
                None => unknown.push(id.clone()),
            }
        }
        let err = if unknown.is_empty() { String::new() } else { format!("unknown run id(s): {}", unknown.join(", ")) };
        return (chosen, err);
    }
    let get = |k: &str| s(&a[k]).trim().to_string();
    let (market, family, algorithm, target) = (get("market").to_lowercase(), get("family"), get("algorithm"), get("target"));
    let last = match &a["last"] {
        Value::Number(n) => n.as_f64().unwrap_or(40.0) as i64,
        _ => 40,
    }
    .clamp(2, 200) as usize;
    let mine = a["only_this_environment"].as_bool().unwrap_or(false);
    let my_tag = if env >= 0 { format!("environment {} · ", env + 1) } else { String::new() };
    let mut chosen = vec![];
    for r in all {
        if chosen.len() >= last {
            break;
        }
        if !market.is_empty() && !r.dataset.to_lowercase().contains(&market) {
            continue;
        }
        if !family.is_empty() && s(&r.job["family"]) != family {
            continue;
        }
        if !algorithm.is_empty() && s(&r.job["algorithm"]) != algorithm {
            continue;
        }
        if !target.is_empty() && s(&r.job["target"]) != target {
            continue;
        }
        if mine && (my_tag.is_empty() || !r.by.starts_with(&my_tag)) {
            continue;
        }
        if !seen(&r) {
            continue;
        }
        chosen.push(r);
    }
    (chosen, String::new())
}

/// The chosen runs (unfinished ones listed apart) and the tries over every run (the trial registry, deleted runs
/// included, and every finished run here in case one was not written; re-runs of one setup are one try).
pub fn gather(chosen: &[Run]) -> Input {
    let mut inp = Input::default();
    for r in chosen {
        if r.state != RunState::Done || !r.has_result() {
            let what = match r.state {
                RunState::Running => " running",
                RunState::Failed => " failed",
                RunState::Stopped => " stopped",
                _ => " no result",
            };
            inp.left_out.push(format!("{}{what}", r.id));
            continue;
        }
        inp.items.push(item_of(r));
    }
    let mut setups: HashMap<String, HashSet<String>> = trials::Registry::instance().configs_by_family("ml");
    for r in runs::list() {
        if r.state != RunState::Done || !r.has_result() {
            continue;
        }
        let it = item_of(&r);
        setups.entry(trial_family(&it)).or_default().insert(trials::fingerprint(it.setup.as_bytes()));
    }
    for (k, v) in setups {
        if let Some(rest) = k.strip_prefix("ml|") {
            inp.tries.insert(rest.to_string(), v.len() as i64);
        }
    }
    inp
}

fn secs_of(s: &str) -> i64 {
    if let Ok(d) = chrono::DateTime::parse_from_rfc3339(s) {
        return d.timestamp();
    }
    if let Ok(d) = chrono::NaiveDateTime::parse_from_str(&left(s, 19), "%Y-%m-%dT%H:%M:%S") {
        use chrono::TimeZone;
        return chrono::Local.from_local_datetime(&d).earliest().map(|x| x.timestamp()).unwrap_or(0);
    }
    if let Ok(d) = chrono::NaiveDate::parse_from_str(&left(s, 10), "%Y-%m-%d") {
        return d.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
    }
    0
}

/// A finished training is one try of its setup on its market and question, written once (by run id).
pub fn record_trial(r: &Run) {
    if r.state != RunState::Done || !r.has_result() {
        return;
    }
    let reg = trials::Registry::instance();
    let it = item_of(r);
    let sc = score_of(&it);
    let mut t = trials::Trial {
        at: r.created_secs().unwrap_or_else(|| chrono::Utc::now().timestamp()),
        kind: "ml".into(),
        origin: if r.by.is_empty() { "user".into() } else { "agent".into() },
        who: r.by.clone(),
        place: if r.by.is_empty() { "AI › ML".into() } else { "ml_train".into() },
        family: trial_family(&it),
        config: trials::fingerprint(it.setup.as_bytes()),
        label: format!("{} · {}", it.algorithm, it.question),
        market: it.market.clone(),
        r#ref: r.id.clone(),
        ..Default::default()
    };
    if let Some(tp) = r.result["test_period"].as_array().filter(|a| a.len() == 2) {
        t.from = secs_of(&s(&tp[0]));
        t.to = secs_of(&s(&tp[1]));
    }
    t.n = int_or(&r.result["test_rows"], 0);
    t.score_key = sc.key.clone();
    t.score = sc.value;
    t.reference = sc.reference;
    t.edge = sc.edge;
    if kind_of(&it) == Kind::Trade {
        let te = &r.result["test"];
        t.sharpe = jn(&te["sharpe"]);
        t.net_pct = jn(&te["total_return"]) * 100.0;
    } else {
        let trd = if r.result.get("trading").is_some() { &r.result["trading"] } else { &r.result["probe"]["trading"] };
        let x1 = &trd["model"]["x1"];
        if x1.as_object().map(|o| !o.is_empty()).unwrap_or(false) {
            t.sharpe = jn(&x1["sharpe"]);
            t.net_pct = jn(&x1["total_return"]) * 100.0;
        }
    }
    let mut d = Map::new();
    d.insert("job".into(), r.job.clone());
    d.insert("name".into(), json!(r.name));
    d.insert("data".into(), json!(it.data_hash));
    d.insert("test_period".into(), json!(it.test_period));
    t.detail = d;
    reg.add(&t);
}

/// Every finished run not written yet (runs made before the registry).
pub fn record_trials() {
    let done: HashSet<String> = trials::Registry::instance().refs("ml").into_iter().collect();
    for r in runs::list() {
        if !done.contains(&r.id) {
            record_trial(&r);
        }
    }
}

/// The runs a comparison of `run_id` takes: the same question on the same market (any setup), and the same setup on
/// other markets; the run itself first.
pub fn similar_to(run_id: &str) -> Vec<String> {
    let all = runs::list();
    let Some(me) = all.iter().find(|r| r.id == run_id) else { return vec![] };
    if me.state != RunState::Done || !me.has_result() {
        return vec![];
    }
    let mine = item_of(me);
    let mut out = vec![run_id.to_string()];
    for r in &all {
        if r.id == run_id || r.state != RunState::Done || !r.has_result() {
            continue;
        }
        let it = item_of(r);
        if (it.market == mine.market && it.question == mine.question) || it.setup == mine.setup {
            out.push(r.id.clone());
        }
    }
    out
}

pub fn build(inp: &Input) -> Report {
    let mut cache = Cache::default();
    cache.warm(&inp.items);
    let mut rep = Report { compared: inp.items.len() as i64, left_out: inp.left_out.clone(), ..Default::default() };
    let mut placed: HashSet<String> = HashSet::new();
    let items = &inp.items;

    // ---- SAME MARKET: one question, one market, one test period, one data version
    let mut by_market: BTreeMap<String, Vec<Item>> = BTreeMap::new();
    for it in items {
        by_market.entry(format!("{}\x1f{}\x1f{}\x1f{}", it.market, it.question, it.test_period, it.data_hash)).or_default().push(it.clone());
    }
    let mut copies: HashMap<String, i64> = HashMap::new();
    for g in by_market.values_mut() {
        let mut newest: BTreeMap<String, Item> = BTreeMap::new();
        let mut count: HashMap<String, i64> = HashMap::new();
        for it in g.iter() {
            *count.entry(it.setup.clone()).or_default() += 1;
            let replace = newest.get(&it.setup).map(|n| n.created < it.created).unwrap_or(true);
            if replace {
                newest.insert(it.setup.clone(), it.clone());
            }
        }
        for it in g.iter() {
            placed.insert(it.id.clone());
        }
        let mut kept = vec![];
        for it in newest.into_values() {
            copies.insert(it.id.clone(), count[&it.setup]);
            kept.push(it);
        }
        *g = kept;
    }
    for grp in by_market.values() {
        let mut grp = grp.clone();
        if grp.is_empty() {
            continue;
        }
        if grp.len() < 2 {
            let one = &grp[0];
            if copies.get(&one.id).copied().unwrap_or(0) < 2 {
                placed.remove(&one.id);
                continue;
            }
            let mut og = Group::new(Mode::OneSetupOnly, kind_of(one));
            og.market = one.market.clone();
            og.question = one.question.clone();
            og.only_run = one.id.clone();
            og.copies_only = copies[&one.id];
            rep.groups.push(og);
            continue;
        }
        let key = |x: &Item| {
            let e = score_of(x).edge;
            if e.is_finite() {
                e
            } else {
                -1e9
            }
        };
        grp.sort_by(|a, b| key(b).partial_cmp(&key(a)).unwrap_or(std::cmp::Ordering::Equal));
        let f0 = grp[0].clone();
        let mut g = Group::new(Mode::SameMarket, kind_of(&f0));
        let s0 = score_of(&f0);
        g.values = s0.values;
        g.score_key = s0.key;
        g.market = f0.market.clone();
        g.question = f0.question.clone();
        g.test_period = f0.test_period.clone();
        g.data_hash = f0.data_hash.clone();
        g.setups = grp.len() as i64;
        g.tries = inp.tries.get(&format!("{}\x1f{}", f0.market, f0.question)).copied().unwrap_or(grp.len() as i64);
        for it in &grp {
            let mut row = Row::of(it);
            row.copies = copies.get(&it.id).copied().unwrap_or(1);
            match g.kind {
                Kind::Predict | Kind::Probe => predict_row(&mut row, it, g.tries, &mut cache),
                Kind::Trade => {
                    let sc = score_of(it);
                    let te = &it.result["test"];
                    row.value = sc.value;
                    row.reference = sc.reference;
                    row.edge = sc.edge;
                    row.beaten = jn(&it.result["benchmarks"]["random"]["beaten"]);
                    row.sharpe = jn(&te["sharpe"]);
                    row.max_drawdown = jn(&te["max_drawdown"]);
                }
                Kind::Groups => {
                    let q = &it.result["quality"];
                    row.groups = it.result["groups"].as_array().map(|a| a.len()).unwrap_or(0) as i64;
                    row.silhouette = jn(&q["silhouette"]);
                    row.davies_bouldin = jn(&q["davies_bouldin"]);
                    row.bic = jn(&it.result["bic"]);
                }
            }
            g.rows.push(row);
        }
        if g.kind == Kind::Predict || g.kind == Kind::Probe {
            let pa = cache.of(&grp[0]).clone();
            let pb = cache.of(&grp[1]).clone();
            if pa.ok() && pb.ok() {
                let c = cmp::common_rows(&pa.dates, &pb.dates);
                let (mut act, mut a, mut b) = (vec![], vec![], vec![]);
                for i in 0..c.ia.len() {
                    act.push(pa.actual[c.ia[i]]);
                    a.push(pa.predicted[c.ia[i]]);
                    b.push(pb.predicted[c.ib[i]]);
                }
                let r = cmp::paired_bootstrap(&act, &a, &b, f0.task == "classification", f0.horizon.max(5) as usize, resamples(act.len()), SEED);
                g.top_a = grp[0].id.clone();
                g.top_b = grp[1].id.clone();
                g.top_rows = r.rows as i64;
                g.top_diff = r.diff;
                g.top_p = r.p;
            }
            // overfitting across the setups: each one's score row by row on the test rows they all share
            if grp.len() >= 3 {
                let ps: Vec<cmp::Preds> = grp.iter().map(|it| cache.of(it).clone()).filter(|p| p.ok()).collect();
                if ps.len() >= 3 {
                    let mut common: HashSet<String> = ps[0].dates.iter().cloned().collect();
                    for p in &ps[1..] {
                        let d: HashSet<String> = p.dates.iter().cloned().collect();
                        common.retain(|x| d.contains(x));
                    }
                    let mut m = vec![];
                    for p in &ps {
                        let (mut act, mut pred) = (vec![], vec![]);
                        for i in 0..p.dates.len() {
                            if common.contains(&p.dates[i]) {
                                act.push(p.actual[i]);
                                pred.push(p.predicted[i]);
                            }
                        }
                        m.push(cmp::row_scores(&act, &pred, f0.task == "classification"));
                    }
                    let pb = cmp::pbo(&m, 8);
                    if pb.splits > 0 {
                        g.pbo = pb.pbo;
                        g.pbo_rows = pb.rows as i64;
                        g.pbo_splits = pb.splits as i64;
                    }
                }
            }
            verdict_of(&mut g);
        } else if g.kind == Kind::Trade {
            let rnd = &f0.result["benchmarks"]["random"];
            g.noise_lo = jn(&rnd["p05"]);
            g.noise_hi = jn(&rnd["p95"]);
        }
        rep.groups.push(g);
    }

    // ---- SEVERAL MARKETS: one setup, its newest run on each market
    let mut by_setup: BTreeMap<String, BTreeMap<String, Item>> = BTreeMap::new();
    for it in items {
        let m = by_setup.entry(it.setup.clone()).or_default();
        let replace = m.get(&it.market).map(|x| x.created < it.created).unwrap_or(true);
        if replace {
            m.insert(it.market.clone(), it.clone());
        }
    }
    for g_items in by_setup.values() {
        if g_items.len() < 2 {
            continue;
        }
        let grp: Vec<&Item> = g_items.values().collect();
        let f0 = grp[0];
        let mut g = Group::new(Mode::SeveralMarkets, kind_of(f0));
        let s0 = score_of(f0);
        g.values = s0.values;
        g.score_key = s0.key;
        g.algorithm = f0.algorithm.clone();
        g.params = f0.params.clone();
        g.question = f0.question.clone();
        let mut sum_edge = 0.0;
        for it in grp {
            placed.insert(it.id.clone());
            let mut row = Row::of(it);
            let sc = score_of(it);
            match g.kind {
                Kind::Trade => {
                    row.value = sc.value;
                    row.reference = sc.reference;
                    row.edge = sc.edge;
                    row.beaten = jn(&it.result["benchmarks"]["random"]["beaten"]);
                    if sc.edge.is_finite() {
                        g.known += 1;
                        sum_edge += sc.edge;
                        if sc.edge > 0.0 {
                            g.beat += 1;
                        }
                        if row.beaten >= 0.95 {
                            g.sig += 1;
                        }
                    }
                }
                Kind::Groups => {
                    row.groups = it.result["groups"].as_array().map(|a| a.len()).unwrap_or(0) as i64;
                    row.silhouette = sc.value;
                    for gv in it.result["groups"].as_array().cloned().unwrap_or_default() {
                        let st = jn(&gv["avg_stretch"]);
                        row.longest = if row.longest.is_finite() { row.longest.max(st) } else { st };
                    }
                }
                _ => {
                    row.tries = inp.tries.get(&format!("{}\x1f{}", it.market, it.question)).copied().unwrap_or(1);
                    let n = row.tries;
                    predict_row(&mut row, it, n, &mut cache);
                    if sc.edge.is_finite() {
                        g.known += 1;
                        sum_edge += sc.edge;
                        if sc.edge > 0.0 {
                            g.beat += 1;
                        }
                        if row.adj_p.is_finite() && row.adj_p < 0.05 && sc.edge > 0.0 {
                            g.sig += 1;
                        }
                    }
                }
            }
            g.rows.push(row);
        }
        g.mean_edge = if g.known > 0 { sum_edge / g.known as f64 } else { NAN };
        rep.groups.push(g);
    }

    // ---- the rest
    for it in items {
        if placed.contains(&it.id) {
            continue;
        }
        let mut e = Excluded { id: it.id.clone(), market: it.market.clone(), algorithm: it.algorithm.clone(), question: it.question.clone(), why: Why::Alone };
        for o in items {
            if o.id == it.id || o.market != it.market || o.question != it.question {
                continue;
            }
            e.why = if o.test_period != it.test_period { Why::OtherPeriod } else { Why::OtherData };
            break;
        }
        rep.not_compared.push(e);
    }
    for it in items {
        if !it.refs_why.is_empty() {
            rep.without_refs.push((it.id.clone(), it.refs_why.clone()));
        }
    }
    rep.nothing = placed.is_empty();
    rep
}

// ------------------------------------------------------------------------------------------------ the agents' text
const MAX_CHARS: usize = 9000;
const MAX_ROWS: usize = 12;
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
fn signed_pct(v: f64, dec: usize) -> String {
    if v.is_finite() {
        format!("{}{}%", if v >= 0.0 { "+" } else { "" }, qf(v * 100.0, dec))
    } else {
        "n/a".into()
    }
}
fn pval(p: f64) -> String {
    if !p.is_finite() {
        "n/a".into()
    } else if p <= 0.0 {
        "< 0.001".into()
    } else {
        qf(p, 3)
    }
}
fn short_params(p: &str) -> String {
    if p == "{}" {
        "defaults".into()
    } else if p.chars().count() > 40 {
        format!("{}…", left(p, 37))
    } else {
        p.into()
    }
}
fn score_name(k: &str) -> String {
    match k {
        "balanced_accuracy" => "balanced accuracy".into(),
        "mae" => "MAE".into(),
        "probe_balanced_accuracy" => "probe balanced accuracy".into(),
        "probe_mae" => "probe MAE".into(),
        "test_return" => "test return".into(),
        _ => k.into(),
    }
}
fn ref_name(k: &str) -> &'static str {
    if k.ends_with("mae") {
        "no-skill MAE"
    } else if k == "test_return" {
        "buy & hold"
    } else {
        "no skill"
    }
}
fn verdict_text(g: &Group) -> String {
    let tries = format!("counting the {} setup(s) tried", g.tries);
    match g.verdict {
        Verdict::BeatsBoth => format!("verdict: the best beats both no skill and persistence, {tries}."),
        Verdict::BeatsNoSkillOnly => format!(
            "verdict: the best beats no skill ({tries}) but not persistence: a naive \"what was last seen happens again\" rule does {}. Nothing a simple rule does not already give.",
            if g.pers_better { "better" } else { "as well" }
        ),
        Verdict::BeatsNoSkill => format!("verdict: the best beats no skill, {tries} (no persistence on record for this run: made by an earlier version)."),
        Verdict::Worse | Verdict::NotBetter => format!(
            "{}{}: none of these setups shows skill.",
            if g.verdict == Verdict::Worse { "verdict: even the best does worse than no skill, and not by chance" } else { "verdict: even the best does no better than no skill" },
            if g.beats_persistence { ", though it beats persistence here (on these series the training mean is the harder reference)" } else { "" }
        ),
        Verdict::Luck => format!(
            "verdict: after {} setup(s) tried, the best is not distinguishable from no skill (adj. p {}): its edge can be luck{}.",
            g.tries,
            pval(g.verdict_adj_p),
            if g.beats_persistence { ", even though it beats persistence" } else { "" }
        ),
        Verdict::Unknown => "verdict: no p against no skill for these runs (their no-skill prediction was not recorded: made by an earlier version).".into(),
        Verdict::None => String::new(),
    }
}

pub fn to_text(r: &Report) -> String {
    let mut out = format!("ml_compare: {} finished training(s) compared", r.compared);
    if !r.left_out.is_empty() {
        out += &format!(", {} left out ({})", r.left_out.len(), r.left_out.iter().take(6).cloned().collect::<Vec<_>>().join("; "));
    }
    out += ". Every figure below is computed by Deepwater from the runs' result and prediction files: quote them, do not \
recompute them. p = paired block bootstrap on the same test rows, two-sided (a small p says the scores differ; the edge's \
sign says which side); adj. p = p × the different setups tried on that market and question (Bonferroni; re-runs of one \
setup count once). Below 0.05: unlikely to be chance.\n";
    for g in &r.groups {
        if g.mode == Mode::OneSetupOnly {
            out += &format!("\n== SAME MARKET · {} · {} · {} runs of one setup only ({}): the same result each time; nothing to rank ==\n", g.market, g.question, g.copies_only, g.only_run);
            continue;
        }
        if g.mode == Mode::SameMarket {
            out += &format!(
                "\n== SAME MARKET · {} · {}{} · data {} · {} setup(s) here; {} different setup(s) tried on this market and question in all ==\n",
                g.market,
                g.question,
                if g.test_period.is_empty() { String::new() } else { format!(" · test {}", g.test_period) },
                if g.data_hash.is_empty() { "version not recorded (older runs)".to_string() } else { g.data_hash.clone() },
                g.setups,
                g.tries
            );
            let run_cell = |row: &Row| if row.copies > 1 { format!("{} (×{} same setup)", row.id, row.copies) } else { row.id.clone() };
            if g.kind == Kind::Predict || g.kind == Kind::Probe {
                out += &format!(
                    "rank | run | algorithm | params | {} | {} | edge{} | p vs no skill | adj. p | persistence | edge vs persistence | p vs persistence | adj. p\n",
                    score_name(&g.score_key),
                    ref_name(&g.score_key),
                    if g.values { " (error removed)" } else { "" }
                );
                for (k, row) in g.rows.iter().enumerate() {
                    if k + 1 > MAX_ROWS {
                        out += &format!("… {} more\n", g.rows.len() - MAX_ROWS);
                        break;
                    }
                    out += &format!(
                        "{} | {} | {} | {} | {} | {} | {} | {} | {}",
                        k + 1,
                        run_cell(row),
                        row.algorithm,
                        short_params(&row.params),
                        if g.values { num(row.value, 4) } else { pct(row.value, 1) },
                        if g.values { num(row.reference, 4) } else { pct(row.reference, 1) },
                        if g.values { pct(row.edge, 1) } else { signed_pct(row.edge, 1) },
                        pval(row.p),
                        pval(row.adj_p)
                    );
                    out += &format!(
                        " | {} | {} | {} | {}\n",
                        if g.values { num(row.pers_score, 4) } else { pct(row.pers_score, 1) },
                        if g.values { pct(row.pers_edge, 1) } else { signed_pct(row.pers_edge, 1) },
                        pval(row.pers_p),
                        pval(row.pers_adj_p)
                    );
                }
                let word = |p: f64, pw: f64| {
                    if !p.is_finite() {
                        "n/a"
                    } else if p < 0.05 {
                        "better"
                    } else if pw < 0.05 {
                        "WORSE"
                    } else {
                        "not distinguishable"
                    }
                };
                let vs: Vec<String> = g
                    .rows
                    .iter()
                    .filter(|row| row.har_p.is_finite())
                    .map(|row| format!("{} {}: vs HAR {}, vs EWMA {}", row.id, row.algorithm, word(row.har_p, row.har_p_worse), word(row.ewma_p, row.ewma_p_worse)))
                    .collect();
                if !vs.is_empty() {
                    out += &format!("against the volatility references (HAR, EWMA; p < 0.05 one way or the other): {}\n", vs.join("; "));
                }
                let mut money = vec![];
                let (mut bh, mut bp) = (NAN, NAN);
                for row in &g.rows {
                    if !row.trade_net.is_finite() {
                        continue;
                    }
                    if money.len() >= MAX_ROWS {
                        break;
                    }
                    money.push(format!(
                        "{} {} net {}, Sharpe {}, timing vs its own average exposure p {}",
                        row.id,
                        row.algorithm,
                        signed_pct(row.trade_net, 1),
                        num(row.trade_sharpe, 2),
                        pval(row.trade_p)
                    ));
                    bh = row.trade_buy_hold;
                    bp = row.trade_cost_bp;
                }
                if !money.is_empty() {
                    out += &format!(
                        "traded after costs ({} bp a side, long when up, flat otherwise; buy & hold {} on the same rows): {}\n",
                        num(bp, 1),
                        signed_pct(bh, 1),
                        money.join("; ")
                    );
                }
                if !g.top_a.is_empty() {
                    out += &format!(
                        "best vs second ({} vs {}) on their {} shared test rows: {} {}, p {} → {}\n",
                        g.top_a,
                        g.top_b,
                        g.top_rows,
                        if g.values { "MAE difference" } else { "balanced accuracy difference" },
                        if g.values { num(-g.top_diff, 4) } else { signed_pct(g.top_diff, 1) },
                        pval(g.top_p),
                        if g.top_p < 0.05 { "the best is really better on these rows" } else { "not significantly different: choose on other grounds (simpler model, steadier folds)" }
                    );
                }
                out += &verdict_text(g);
                out.push('\n');
                if g.pbo.is_finite() {
                    out += &format!(
                        "overfitting across these {} setups (PBO, {} shared test rows in 8 blocks, {} splits): {}% chance that the setup best on half the rows is at or below the median on the other half{}\n",
                        g.setups,
                        g.pbo_rows,
                        g.pbo_splits,
                        qf(g.pbo * 100.0, 0),
                        if g.pbo > 0.5 { ": picking the best here is mostly picking luck" } else { "" }
                    );
                }
            } else if g.kind == Kind::Trade {
                out += "rank | run | algorithm | params | test return | buy & hold | excess | random agents beaten | Sharpe | max drawdown\n";
                for (k, row) in g.rows.iter().enumerate() {
                    if k + 1 > MAX_ROWS {
                        out += &format!("… {} more\n", g.rows.len() - MAX_ROWS);
                        break;
                    }
                    out += &format!(
                        "{} | {} | {} | {} | {} | {} | {} | {} | {} | {}\n",
                        k + 1,
                        run_cell(row),
                        row.algorithm,
                        short_params(&row.params),
                        signed_pct(row.value, 1),
                        signed_pct(row.reference, 1),
                        signed_pct(row.edge, 1),
                        pct(row.beaten, 0),
                        num(row.sharpe, 2),
                        signed_pct(row.max_drawdown, 1)
                    );
                }
                out += &format!(
                    "noise: random agents trading as often returned {} to {} (5th–95th percentile); differences inside that band are chance. No paired test for simulated trading.\n",
                    signed_pct(g.noise_lo, 1),
                    signed_pct(g.noise_hi, 1)
                );
            } else {
                out += "rank | run | algorithm | params | groups | silhouette | Davies-Bouldin | BIC\n";
                for (k, row) in g.rows.iter().enumerate() {
                    if k + 1 > MAX_ROWS {
                        out += &format!("… {} more\n", g.rows.len() - MAX_ROWS);
                        break;
                    }
                    out += &format!(
                        "{} | {} | {} | {} | {} | {} | {} | {}\n",
                        k + 1,
                        run_cell(row),
                        row.algorithm,
                        short_params(&row.params),
                        row.groups,
                        num(row.silhouette, 3),
                        num(row.davies_bouldin, 3),
                        num(row.bic, 0)
                    );
                }
                out += "silhouette: higher = groups further apart (above 0.5 well apart, near 0 overlapping); Davies-Bouldin: lower is better; \
BIC: lower is better, between Gaussian-mixture runs only. No test of significance for groupings.\n";
            }
            continue;
        }
        // SEVERAL MARKETS
        out += &format!(
            "\n== SEVERAL MARKETS · {} {} · {} · {} markets ==\nEach market against its own reference (raw scores do not compare across markets).\n",
            g.algorithm,
            short_params(&g.params),
            g.question,
            g.rows.len()
        );
        if g.kind == Kind::Trade {
            out += "market | run | test return | buy & hold | excess | random agents beaten\n";
            for row in &g.rows {
                out += &format!(
                    "{} | {} | {} | {} | {} | {}\n",
                    row.market,
                    row.id,
                    signed_pct(row.value, 1),
                    signed_pct(row.reference, 1),
                    signed_pct(row.edge, 1),
                    pct(row.beaten, 0)
                );
            }
            out += &format!(
                "summary: above buy & hold on {} of {} markets, beats 95% of random agents on {}; mean excess {}.\n",
                g.beat,
                g.known,
                g.sig,
                signed_pct(g.mean_edge, 1)
            );
        } else if g.kind == Kind::Groups {
            out += "market | run | groups | silhouette | longest-lasting group (rows)\n";
            for row in &g.rows {
                out += &format!("{} | {} | {} | {} | {}\n", row.market, row.id, row.groups, num(row.silhouette, 3), num(row.longest, 1));
            }
            out += "summary: descriptive only (groupings on different markets have no common score); compare how many groups and how long they last.\n";
        } else {
            out += &format!(
                "market | run | {} | {} | edge | p vs no skill | adj. p (tries on that market) | edge vs persistence | p vs persistence\n",
                score_name(&g.score_key),
                ref_name(&g.score_key)
            );
            for row in &g.rows {
                out += &format!(
                    "{} | {} | {} | {} | {} | {} | {} ({})",
                    row.market,
                    row.id,
                    if g.values { num(row.value, 4) } else { pct(row.value, 1) },
                    if g.values { num(row.reference, 4) } else { pct(row.reference, 1) },
                    if g.values { pct(row.edge, 1) } else { signed_pct(row.edge, 1) },
                    pval(row.p),
                    pval(row.adj_p),
                    row.tries
                );
                out += &format!(" | {} | {}\n", if g.values { pct(row.pers_edge, 1) } else { signed_pct(row.pers_edge, 1) }, pval(row.pers_p));
            }
            out += &format!(
                "summary: beats its own no skill on {} of {} markets, significantly (after tries) on {}; mean edge {}.{}\n",
                g.beat,
                g.known,
                g.sig,
                if g.values { pct(g.mean_edge, 1) } else { signed_pct(g.mean_edge, 1) },
                if g.sig == 1 && g.known > 1 {
                    " Significant on one market only: a setup that works on one market only is likely fitted to it."
                } else if g.beat == 0 {
                    " It shows skill on none of them."
                } else {
                    ""
                }
            );
        }
    }
    if !r.not_compared.is_empty() {
        let alone: Vec<String> = r
            .not_compared
            .iter()
            .take(15)
            .map(|e| {
                format!(
                    "{} ({} · {} · {}): {}",
                    e.id,
                    e.market,
                    e.algorithm,
                    e.question,
                    match e.why {
                        Why::OtherPeriod => "same market and question as another run but a different test period: not on the same rows",
                        Why::OtherData => "same market, question and test period as another run but another version of the data set (rebuilt since, or not recorded for older runs): not the same rows",
                        Why::Alone => "no other run of this question on this market, and its setup was not run on another market",
                    }
                )
            })
            .collect();
        out += &format!(
            "\n== NOT COMPARED ==\n{}{}\n",
            alone.join("\n"),
            if r.not_compared.len() > 15 { format!("\n… {} more", r.not_compared.len() - 15) } else { String::new() }
        );
    }
    if !r.without_refs.is_empty() {
        let l: Vec<String> = r.without_refs.iter().take(10).map(|(a, b)| format!("{a}: {b}")).collect();
        out += &format!(
            "\n== WITHOUT REFERENCES ==\nThese older runs could not get their no-skill and persistence columns afterwards (their n/a above): {}. Re-running the same setup on today's data set gives a run with them.\n",
            l.join("; ")
        );
    }
    if r.nothing {
        out += "\nNothing to compare: give runs of the same question on one market, or one setup run on several markets.\n";
    }
    if out.chars().count() > MAX_CHARS {
        out = left(&out, MAX_CHARS) + "\n[cut: ask for fewer runs]";
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluation_moment_filters_before_the_last_cap() {
        // newest first, as runs::list: 3 trainings on present data, then 2 on data sets cut before the moment
        let run = |id: &str, data: &str| Run { id: id.into(), data_path: data.into(), ..Run::empty() };
        let all = vec![
            run("p1", "/d/prices-btc-1h.csv"),
            run("p2", "/d/prices-btc-1h.csv"),
            run("p3", ""),
            run("e1", "/d/prices-btc-1h-asof-202511010000.csv"),
            run("e2", "/d/prices-btc-1h-asof-202510010000.csv"),
            run("late", "/d/prices-btc-1h-asof-202601010000.csv"),
        ];
        let at = chrono::NaiveDate::from_ymd_opt(2025, 12, 1).unwrap().and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
        let (c, e) = choose_from(all.clone(), &json!({ "last": 2 }), -1, at);
        assert!(e.is_empty());
        assert_eq!(c.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["e1", "e2"]);
        let (c, _) = choose_from(all.clone(), &json!({ "last": 2 }), -1, 0);
        assert_eq!(c.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["p1", "p2"]);
        let (c, e) = choose_from(all, &json!({ "run_ids": ["e1", "late", "p1"] }), -1, at);
        assert_eq!(c.len(), 1);
        assert_eq!(e, "unknown run id(s): late, p1");
    }
}
