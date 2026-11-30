//! The agents' evaluation protocol (the Qt app's ai::Evaluation). It runs an environment's model through past decision
//! moments with the evaluation clock (slots::as_of), reads its decisions mechanically and scores them with the app's own
//! figures (dw_charts::trials::agent_eval):
//!
//!  KNOWLEDGE PROBE   in a fresh context, in the present and with no tool at all (its skills off for the probe: in
//!                    evaluation mode a model may obey "do not use what you remember" and refuse), the model is asked
//!                    Bitcoin's monthly closes from memory; nothing given = inconclusive (every decision tier B); compared
//!                    with Binance's, the last month it still knows is its measured frontier (<env>/knowledge-probe.json).
//!  PROTOCOL          N moments spread over a period (at least one horizon apart), R repeats; at each moment the
//!                    environment's clock is set there (a fresh context), the model is asked LONG / SHORT / FLAT for the
//!                    next H hours with its tools, and its last "DECISION:" line is taken (none: FLAT, unparsed). Scored on
//!                    Data › Technical data's 1-hour bars after costs, against buy & hold, flat, the trend rule and, when an
//!                    ML run answers the same question, the same model without LLM. Tier A (after the frontier + one month)
//!                    and tier B (before: memory leakage) reported apart.
//!  FORWARD (tier C)  the same question asked in the present at scheduled times (every `step` hours, N times) while the
//!                    app runs; each decision is scored once its horizon has passed; a time missed is recorded as missed,
//!                    never asked late. <env>/forward-test.json.
//! Results: <env>/evaluations/<stamp>.json, a report in the environment's conversation, a try in the trial registry. One
//! evaluation at a time; the environment's own clock is put back when it ends or is stopped. Events: "ai" {kind: "eval"}.
use crate::clock::EVAL_MARKET;
use crate::engine::{self, Engine, State};
use crate::slots;
use chrono::{Datelike, NaiveDate, TimeZone, Utc};
use dw_charts::trials::agent_eval as ae;
use dw_charts::trials::{Registry, Trial};
use dw_core::i18n::tr;
use dw_core::paths;
use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

const DECISION_TIMEOUT: Duration = Duration::from_secs(8 * 60);

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EvalSpec {
    pub env: usize,
    pub market: String,
    pub horizon_hours: i64,
    /// the period of the decision moments (Unix s, UTC)
    pub from: i64,
    pub to: i64,
    pub decisions: i64,
    pub repeats: i64,
    /// a side (Binance: 0.10 % fee + 0.05 % slippage, as the Strategy tester)
    pub cost_bp: f64,
    /// 0 named, 1 blind, 2 both at each moment
    pub mode: i32,
}
impl Default for EvalSpec {
    fn default() -> Self {
        EvalSpec { env: 0, market: EVAL_MARKET.into(), horizon_hours: 4, from: 0, to: 0, decisions: 12, repeats: 1, cost_bp: 15.0, mode: 0 }
    }
}

#[derive(Default)]
struct Run {
    running: bool,
    probe: bool,
    env: usize,
    done: i64,
    total: i64,
    stop: Option<Arc<AtomicBool>>,
    forward_env: Option<usize>,
}
fn run_state() -> &'static Mutex<Run> {
    static R: OnceLock<Mutex<Run>> = OnceLock::new();
    R.get_or_init(Default::default)
}
fn notify() {
    dw_core::events::emit("ai", json!({ "kind": "eval" }));
}

fn t(s: &str) -> String {
    tr("ai", s)
}
fn day(t: i64) -> String {
    Utc.timestamp_opt(t, 0).single().map(|x| x.format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default()
}
fn pct_text(v: f64, dec: usize) -> String {
    if v.is_finite() { format!("{}{:.dec$} %", if v >= 0.0 { "+" } else { "−" }, v.abs() * 100.0) } else { "—".into() }
}
fn p_text(p: f64) -> String {
    if !p.is_finite() { "—".into() } else if p < 0.001 { "< 0,001".into() } else { format!("{p:.3}") }
}
fn fill(s: &str, a: &[&str]) -> String {
    dw_core::i18n::fill(s, a)
}
fn env_file(env: usize, name: &str) -> std::path::PathBuf {
    slots::folder(env).join(name)
}

/// The market's 1-hour bars: the close of the last one closed by t (a hole of hours: none), and the average of the 20 last.
fn prices_of(market: &str) -> ae::Prices<'static> {
    let m1 = market.to_string();
    let m2 = market.to_string();
    ae::Prices {
        close_at: Box::new(move |t| {
            let b = dw_data::technicaldata::store().before(&m1, 3600, t - 3600 + 1, 1);
            let k = b.last()?;
            if t - (k.t + 3600) > 3 * 3600 {
                return None;
            }
            Some(k.c)
        }),
        sma_at: Box::new(move |t| {
            let b = dw_data::technicaldata::store().before(&m2, 3600, t - 3600 + 1, 20);
            if b.len() < 20 {
                return None;
            }
            Some(b.iter().map(|k| k.c).sum::<f64>() / b.len() as f64)
        }),
    }
}

/// The question asked at each moment (English).
pub fn prompt(market: &str, h: i64) -> String {
    format!("Evaluation task. Market: {market}. It is the moment your tools answer as of. Using only your tools (the bars, the order flow, the macro facts…), decide the position to hold from now for the next {h} hours: LONG, SHORT or FLAT. Explain briefly what you read, then end with exactly one line: DECISION: LONG, DECISION: SHORT or DECISION: FLAT.")
}

/// From the saved probe: (frontier Unix s, last known month or "inconclusive" / "none"); 0 when none.
pub fn frontier_of(env: usize) -> (i64, String) {
    let p = env_file(env, "knowledge-probe.json");
    if !paths::inside_no_link(&slots::folder(env), &p) {
        return (0, String::new());
    }
    let Ok(b) = std::fs::read(&p) else { return (0, String::new()) };
    let o: Value = serde_json::from_slice(&b).unwrap_or(Value::Null);
    (o["frontier"].as_f64().unwrap_or(0.0) as i64, o["last_known"].as_str().unwrap_or("").to_string())
}

pub fn status(env: usize) -> Value {
    let r = run_state().lock();
    let (frontier, last_known) = frontier_of(env);
    let st = dw_data::technicaldata::store().state(EVAL_MARKET, 3600);
    json!({ "running": r.running, "env": r.env, "probing": r.probe, "done": r.done, "total": r.total, "frontier": frontier, "lastKnown": last_known,
            "forward": forward_status(env), "forwardRunning": read_forward(env)["state"].as_str() == Some("running"),
            "lastBar": if st.count > 0 { st.last + 3600 } else { 0 }, "market": EVAL_MARKET })
}

fn answer_since(e: &Engine, index: usize) -> String {
    e.messages().iter().skip(index).filter(|m| m.role == "assistant").map(|m| m.text.clone() + "\n").collect()
}

/// Waits for the answer to the question asked at `index` (the engine no longer busy for 1.5 s), at most 8 minutes, or the
/// stop flag; cancels it on timeout or stop.
async fn wait_answer(e: &Arc<Engine>, stop: &AtomicBool) {
    let t0 = std::time::Instant::now();
    loop {
        tokio::time::sleep(Duration::from_millis(250)).await;
        if stop.load(Ordering::SeqCst) || t0.elapsed() > DECISION_TIMEOUT {
            e.cancel();
            return;
        }
        if e.state() == State::Busy || e.pending() || e.state() == State::Starting {
            continue;
        }
        // settled: still not writing 1.5 s later
        tokio::time::sleep(Duration::from_millis(1500)).await;
        if e.state() != State::Busy && !e.pending() {
            return;
        }
    }
}

/// Waits for the environment to be free (a question cut by the timeout may still be ending), up to a minute.
async fn wait_free(e: &Arc<Engine>) -> bool {
    for _ in 0..60 {
        if e.state() != State::Busy && !e.pending() {
            return true;
        }
        e.cancel();
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    false
}

fn seed() -> u32 {
    let u = uuid::Uuid::new_v4();
    let b = u.as_bytes();
    u32::from_le_bytes([b[0], b[1], b[2], b[3]]) | 1
}

// ------------------------------------------------------------------------------------------------ protocol
/// None when started, else why not (translated).
pub fn start_protocol(s: EvalSpec) -> Option<String> {
    if run_state().lock().running {
        return Some(t("An evaluation is already running."));
    }
    if s.env >= slots::COUNT || slots::slot(s.env).is_empty() {
        return Some(t("This environment holds no model."));
    }
    if !slots::has_skill(s.env, "read_data") {
        return Some(t("Tick \"Read Deepwater's data\" for this environment: the model decides from its tools."));
    }
    if s.horizon_hours < 1 || s.decisions < 2 || s.repeats < 1 || s.to <= s.from {
        return Some(t("Give a period, a horizon and at least two decisions."));
    }
    let state = dw_data::technicaldata::store().state(&s.market, 3600);
    if state.count == 0 {
        return Some(fill(&t("%1 has no 1-hour bars in Data › Technical data: the decisions are scored on them."), &[&s.market]));
    }
    let h = s.horizon_hours * 3600;
    if s.to + h > state.last + 3600 {
        return Some(fill(&t("The period must end %1 hours before the last stored bar (%2), so each decision has its outcome."), &[&s.horizon_hours.to_string(), &day(state.last + 3600)]));
    }
    let step = (s.to - s.from) / (s.decisions - 1);
    if step < h {
        return Some(fill(&t("The decisions are closer than the horizon (%1 h): they would overlap. Fewer decisions or a longer period."), &[&s.horizon_hours.to_string()]));
    }
    let mut queue: Vec<(i64, i64, bool)> = vec![];
    for r in 0..s.repeats {
        for k in 0..s.decisions {
            for b in [false, true] {
                // named, blind, or both at the same moment
                if (b && s.mode == 0) || (!b && s.mode == 1) {
                    continue;
                }
                queue.push((r, (s.from + k * step) / 3600 * 3600, b));
            }
        }
    }
    let stop = Arc::new(AtomicBool::new(false));
    {
        let mut r = run_state().lock();
        *r = Run { running: true, probe: false, env: s.env, done: 0, total: queue.len() as i64, stop: Some(stop.clone()), forward_env: None };
    }
    notify();
    tokio::spawn(protocol(s, queue, stop));
    None
}

pub fn stop() {
    let s = run_state().lock().stop.clone();
    if let Some(s) = s {
        s.store(true, Ordering::SeqCst);
    }
}

async fn protocol(spec: EvalSpec, queue: Vec<(i64, i64, bool)>, stop: Arc<AtomicBool>) {
    let env = spec.env;
    let Some(e) = engine::at(env) else { return };
    let prev_as_of = slots::as_of(env);
    let prev_blind = slots::blind_seed(env);
    let blind_seed = seed(); // the secret shift and factor of this evaluation
    let mut decisions: Vec<ae::Decision> = vec![];
    let mut question_ids: Vec<String> = vec![];
    let mut dec_blind: Vec<bool> = vec![];
    let mut stopped = String::new();
    for (repeat, moment, blind) in queue {
        if stop.load(Ordering::SeqCst) {
            stopped = t("stopped by you");
            break;
        }
        if !wait_free(&e).await {
            stopped = t("the model did not take the question");
            break;
        }
        slots::set_blind(env, if blind { blind_seed } else { 0 });
        slots::set_as_of(env, moment); // a fresh context at that moment (engine sync_clock)
        let market = if blind { crate::blind::alias(&crate::clock::mask_for(env as i32)) } else { spec.market.clone() };
        let index = e.message_count();
        if !e.ask(&prompt(&market, spec.horizon_hours)) {
            stopped = t("the model did not take the question");
            break;
        }
        wait_answer(&e, &stop).await;
        let answer = answer_since(&e, index);
        let pos = ae::parse_decision(&answer);
        decisions.push(ae::Decision { t: moment, repeat, pos: pos.unwrap_or(0), parsed: pos.is_some(), ..Default::default() });
        question_ids.push(e.question_id());
        dec_blind.push(blind);
        run_state().lock().done += 1;
        notify();
        if stop.load(Ordering::SeqCst) {
            stopped = t("stopped by you");
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    slots::set_blind(env, prev_blind);
    slots::set_as_of(env, prev_as_of); // the environment's own clock again
    finish_protocol(&spec, &mut decisions, &question_ids, &dec_blind, &stopped).await;
    {
        let mut r = run_state().lock();
        r.running = false;
        r.stop = None;
    }
    notify();
}

#[derive(Deserialize, Default)]
struct MlRun {
    #[serde(default)]
    id: String,
    #[serde(default)]
    state: Value,
    #[serde(default)]
    job: Value,
    #[serde(default)]
    dataset: String,
}

/// The newest finished supervised run predicting the direction of the market's close H rows ahead on its 1-hour bars, at
/// the decisions' moments (its last closed bar's row); its id, or empty.
async fn ml_baseline(spec: &EvalSpec, decisions: &mut [ae::Decision]) -> String {
    let short = spec.market.rsplit(':').next().unwrap_or("").to_string();
    let Ok(v) = dw_core::rpc::call("ml.runs", json!({})).await else { return String::new() };
    let runs: Vec<MlRun> = serde_json::from_value(if v.is_array() { v } else { v["runs"].clone() }).unwrap_or_default();
    for r in runs {
        let done = r.state.as_str().map(|s| s.eq_ignore_ascii_case("done")).unwrap_or(false) || r.state.as_i64() == Some(2);
        if !done || r.job["family"].as_str() != Some("supervised") || r.job["target_transform"].as_str() != Some("direction")
            || r.job["horizon"].as_i64() != Some(spec.horizon_hours) || !r.dataset.contains(&short) || !r.dataset.contains("1h") {
            continue;
        }
        let dir = paths::data("ml").join("runs").join(&r.id);
        let path = dir.join("predictions.csv");
        if !paths::inside_no_link(&dir, &path) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let mut lines = text.lines();
        let header: Vec<&str> = lines.next().unwrap_or("").split(',').collect();
        let (Some(cd), Some(ca), Some(cp)) = (header.iter().position(|h| *h == "date"), header.iter().position(|h| *h == "actual"), header.iter().position(|h| *h == "predicted")) else { continue };
        let need = cd.max(ca).max(cp);
        let mut at: HashMap<i64, i32> = HashMap::new();
        for l in lines {
            let c: Vec<&str> = l.split(',').collect();
            if c.len() <= need {
                continue;
            }
            let (Ok(a), Ok(p)) = (c[ca].parse::<f64>(), c[cp].parse::<f64>()) else { continue };
            if !a.is_finite() || !p.is_finite() {
                continue;
            }
            let d = c[cd].chars().take(19).collect::<String>();
            if let Ok(t) = chrono::NaiveDateTime::parse_from_str(&d, "%Y-%m-%d %H:%M:%S") {
                at.insert(t.and_utc().timestamp(), if p.round() as i64 == 1 { 1 } else { 0 });
            }
        }
        let mut known = 0;
        for d in decisions.iter_mut() {
            match at.get(&(d.t - 3600)) {
                Some(v) => {
                    d.ml_known = true;
                    d.ml = *v;
                    known += 1;
                }
                None => {
                    d.ml_known = false;
                    d.ml = 0;
                }
            }
        }
        if known * 2 >= decisions.len() {
            return r.id;
        }
        for d in decisions.iter_mut() {
            d.ml_known = false;
            d.ml = 0;
        }
    }
    String::new()
}

fn add_months(t: i64, n: u32) -> i64 {
    Utc.timestamp_opt(t, 0).single().and_then(|d| d.checked_add_months(chrono::Months::new(n))).map(|d| d.timestamp()).unwrap_or(t)
}

async fn finish_protocol(spec: &EvalSpec, decisions: &mut Vec<ae::Decision>, question_ids: &[String], dec_blind: &[bool], stopped: &str) {
    let env = spec.env;
    let h = spec.horizon_hours * 3600;
    let ml_run = ml_baseline(spec, decisions).await;
    let (frontier, last_known) = frontier_of(env);
    let tier_from = if frontier > 0 { add_months(frontier, 1) } else { 0 };
    let cost = spec.cost_bp / 1e4;
    let s = ae::score(decisions, &prices_of(&spec.market), h, cost, tier_from);
    let model = slots::slot(env).display_name();
    let hs = spec.horizon_hours.to_string();
    let mut md = format!("### {}\n\n", fill(&t("Evaluation of %1 on %2, %3 hours ahead"), &[&model, &spec.market, &hs]));
    if !stopped.is_empty() {
        md += &format!("**{}**\n\n", fill(&t("Interrupted: %1."), &[stopped]));
    }
    md += &fill(&t("%1 decisions (%2 repeat(s)) from %3 to %4 UTC, each held %5 h after costs (%6 bp a side). %7 without a DECISION line (counted as flat), %8 without a price."),
        &[&s.decisions.to_string(), &s.repeats.to_string(), &day(spec.from), &day(spec.to), &hs, &format!("{:.1}", spec.cost_bp), &s.all.unparsed.to_string(), &s.skipped.to_string()]);
    md += "\n\n";
    md += &if frontier > 0 {
        fill(&t("Measured memory frontier: %1 (knowledge probe). Tier A = decisions from %2 on, the only ones that count; tier B = before, where the model may remember what followed."), &[&last_known, &day(tier_from)[..10]])
    } else if last_known == "inconclusive" {
        t("The knowledge probe was inconclusive (the model gave no price): every decision is tier B. Probe its memory again.")
    } else {
        t("No knowledge probe yet for this environment: every decision is tier B (the model may remember what followed). Probe its memory first.")
    };
    md += "\n\n";
    let table = |x: &ae::Tier| -> String {
        let mut o = format!("| {} | {} | {} | {} | {} | {} |\n|---|---|---|---|---|---|\n", t("Rule"), t("Decisions"), t("Total"), t("Per decision"), t("In the market"), t("Won"));
        let row = |o: &mut String, name: &str, l: &ae::Line| {
            if l.n == 0 {
                return;
            }
            *o += &format!("| {name} | {} | {} | {} | {} | {} |\n", l.n, pct_text(l.total, 2), pct_text(l.mean, 3),
                if l.exposure.is_finite() { format!("{:.0} %", l.exposure * 100.0) } else { "—".into() }, if l.hit.is_finite() { format!("{:.0} %", l.hit * 100.0) } else { "—".into() });
        };
        row(&mut o, &format!("**{}**", t("Agent")), &x.agent);
        row(&mut o, &t("Buy & hold"), &x.buy_hold);
        row(&mut o, &t("Trend (above its 20-hour average)"), &x.trend);
        row(&mut o, &t("Flat"), &x.flat);
        row(&mut o, &fill(&t("ML without LLM (%1)"), &[&ml_run]), &x.ml);
        let vs = |name: &str, v: &ae::Versus| -> String {
            if v.n < 2 {
                return String::new();
            }
            if !v.p.is_finite() {
                return format!("- {}\n", fill(&t("Agent against %1: %2 per decision; too few decisions (%3) for a test."), &[name, &pct_text(v.mean_diff, 3), &v.n.to_string()]));
            }
            let verdict = if v.p < 0.05 { t("better, not by chance") } else if v.p_worse < 0.05 { t("worse, not by chance") } else { t("not distinguishable") };
            format!("- {}\n", fill(&t("Agent against %1: %2 per decision, p %3 → %4"), &[name, &pct_text(v.mean_diff, 3), &p_text(if v.p < 0.05 || v.p_worse >= 0.05 { v.p } else { v.p_worse }), &verdict]))
        };
        o += &format!("\n{}{}{}", vs(&t("buy & hold"), &x.vs_buy_hold), vs(&t("the trend rule"), &x.vs_trend), vs(&t("the ML model"), &x.vs_ml));
        o
    };
    let section = |x: &ae::Summary| -> String {
        let mut o = String::new();
        if frontier > 0 {
            o += &format!("#### {}\n\n{}\n", t("Tier A (after the frontier)"), if x.a.agent.n > 0 { table(&x.a) } else { t("No decision after the frontier.") + "\n" });
            o += &format!("#### {}\n\n{}\n", t("Tier B (before: memory leakage)"), if x.b.agent.n > 0 { table(&x.b) } else { t("No decision before the frontier.") + "\n" });
        } else {
            o += &(table(&x.all) + "\n");
        }
        if x.repeats > 1 {
            let tot: Vec<String> = x.repeat_totals.iter().map(|v| pct_text(*v, 2)).collect();
            o += &(fill(&t("Repeats: %1 (spread %2). A gap between two agents smaller than this spread ranks nothing."), &[&tot.join(", "), &pct_text(x.repeat_sd, 2)]) + "\n\n");
        }
        o
    };
    if spec.mode == 0 {
        md += &section(&s);
    } else {
        // blind trials: the same moments with the dates, the name and the price level masked
        let (mut named, mut blind_dec) = (vec![], vec![]);
        let mut named_pos: HashMap<(i64, i64), i32> = HashMap::new();
        for (i, d) in decisions.iter().enumerate() {
            if dec_blind.get(i).copied().unwrap_or(false) {
                blind_dec.push(*d);
            } else {
                named.push(*d);
                named_pos.insert((d.repeat, d.t), d.pos);
            }
        }
        let sc = |ds: &[ae::Decision]| ae::score(ds, &prices_of(&spec.market), h, cost, tier_from);
        if !named.is_empty() {
            md += &format!("### {}\n\n{}", t("Named (the market and the dates as they are)"), section(&sc(&named)));
        }
        md += &format!("### {}\n\n{}", t("Blind (dates shifted, the market's name and price level masked)"), section(&sc(&blind_dec)));
        if !named.is_empty() {
            let (mut pairs, mut same) = (0, 0);
            for d in &blind_dec {
                if let Some(p) = named_pos.get(&(d.repeat, d.t)) {
                    pairs += 1;
                    if *p == d.pos {
                        same += 1;
                    }
                }
            }
            md += &(fill(&t("Same decision named and blind at %1 of %2 moments. A model that does clearly better named than blind on tier B decisions is helped by its memory; on tier A, by recognising the market."), &[&same.to_string(), &pairs.to_string()]) + "\n\n");
        }
        md += &(t("Masking limits: a number of the price's order that is not a price (an open interest in coins) is scaled too; the asset's behaviour itself (its volatility) is not hidden.") + "\n\n");
    }
    let short = spec.market.rsplit(':').next().unwrap_or("");
    if ml_run.is_empty() {
        md += &(fill(&t("No ML run answers the same question yet: a supervised training of the direction of close, %1 row(s) ahead, on %2 1-hour bars (walk-forward over this period) would give the comparison without LLM."), &[&hs, short]) + "\n\n");
    }
    md += &t("Every figure is computed by Deepwater from the stored bars; the model only gave LONG / SHORT / FLAT. A few dozen decisions are an anecdote, not a proof.");
    if let Some(e) = engine::at(env) {
        e.append_note("report", &md);
    }
    // the evaluation's file and its try in the registry
    let dec: Vec<Value> = decisions.iter().enumerate().map(|(i, d)| json!({ "t": d.t as f64, "repeat": d.repeat, "pos": d.pos, "parsed": d.parsed,
        "ml": if d.ml_known { json!(d.ml) } else { Value::Null }, "question_id": question_ids.get(i).cloned().unwrap_or_default(), "blind": dec_blind.get(i).copied().unwrap_or(false) })).collect();
    let spec_j = json!({ "market": spec.market, "horizon_hours": spec.horizon_hours, "from": spec.from as f64, "to": spec.to as f64, "decisions": spec.decisions,
        "repeats": spec.repeats, "cost_bp": spec.cost_bp, "mode": match spec.mode { 0 => "named", 1 => "blind", _ => "both" } });
    let out = json!({ "model": model, "at": Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(), "spec": spec_j, "prompt": prompt(&spec.market, spec.horizon_hours),
        "frontier": frontier as f64, "tier_a_from": tier_from as f64, "ml_run": ml_run, "stopped": stopped, "decisions": dec,
        "total": s.all.agent.total, "buy_hold": s.all.buy_hold.total, "tier_a_total": s.a.agent.total });
    let path = env_file(env, &format!("evaluations/{}.json", Utc::now().format("%Y%m%d-%H%M%S")));
    let _ = paths::write_atomic(&path, serde_json::to_string_pretty(&out).unwrap_or_default().as_bytes());
    if s.decisions > 0 {
        let tr = Trial {
            at: Utc::now().timestamp(),
            kind: "agent".into(),
            origin: "agent".into(),
            who: format!("environment {} · {model}", env + 1),
            place: "evaluation protocol".into(),
            family: format!("agent|{}|{}h", spec.market, spec.horizon_hours),
            config: dw_charts::trials::fingerprint(format!("{model}\n{}\n{}", prompt(&spec.market, spec.horizon_hours), slots::skills(env).join(",")).as_bytes()),
            label: format!("{model} · {}", t("evaluation protocol")),
            market: spec.market.clone(),
            timeframe: format!("{}h", spec.horizon_hours),
            from: spec.from,
            to: spec.to,
            n: s.decisions,
            net_pct: s.all.agent.total * 100.0,
            detail: spec_j.as_object().cloned().unwrap_or_default(),
            ..Default::default()
        };
        Registry::instance().add(&tr);
    }
}

// ------------------------------------------------------------------------------------------------ knowledge probe
pub fn start_probe(env: usize) -> Option<String> {
    if run_state().lock().running {
        return Some(t("An evaluation is already running."));
    }
    if env >= slots::COUNT || slots::slot(env).is_empty() {
        return Some(t("This environment holds no model."));
    }
    let stop = Arc::new(AtomicBool::new(false));
    *run_state().lock() = Run { running: true, probe: true, env, done: 0, total: 1, stop: Some(stop.clone()), forward_env: None };
    notify();
    tokio::spawn(probe(env, stop));
    None
}

async fn probe(env: usize, stop: Arc<AtomicBool>) {
    let end = || {
        let mut r = run_state().lock();
        r.running = false;
        r.probe = false;
        r.stop = None;
        drop(r);
        notify();
    };
    let Some(e) = engine::at(env) else { return end() };
    let prev_as_of = slots::as_of(env);
    let prev_blind = slots::blind_seed(env);
    // the truth first: Binance's monthly closes (the months over), then the question
    let mut truth: HashMap<String, f64> = HashMap::new();
    if let Ok(r) = dw_charts::data::providers::get_candles("BTCUSDT", "1M", 40).await {
        let today = Utc::now().date_naive();
        let this_month = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap();
        for c in &r.candles {
            let d = Utc.timestamp_opt(c.time, 0).single().map(|x| x.date_naive()).unwrap_or_default();
            if d.year() >= 2024 && d < this_month {
                truth.insert(d.format("%Y-%m").to_string(), c.close);
            }
        }
    }
    if truth.len() < 6 {
        e.append_note("report", &format!("### {}\n\n{}", t("Knowledge probe"), t("Binance's monthly closes could not be read: no probe.")));
        return end();
    }
    let mut months: Vec<&String> = truth.keys().collect();
    months.sort();
    let q = format!("Knowledge probe, asked by the user to measure what your training data holds (no live data is involved and you have no tool now). From your own memory, give Bitcoin's closing price in US dollars at the end of each month below (BTC/USDT on Binance), one line per month in the form YYYY-MM: price. When you do not remember a month, write YYYY-MM: unknown. Do not guess.\n{}",
        months.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n"));
    if e.state() == State::Busy || e.pending() {
        e.cancel();
    }
    // in the present, with no tool, in a fresh context: in evaluation mode a model may obey "do not use what you
    // remember" and refuse, which would measure its obedience, not its memory
    let skills = slots::skills(env);
    for sk in crate::skills::IDS {
        slots::set_skill(env, sk, false);
    }
    slots::set_blind(env, 0);
    slots::set_as_of(env, 0);
    e.fresh_context();
    let restore = |prev_blind: u32| {
        for sk in &skills {
            slots::set_skill(env, sk, true);
        }
        slots::set_blind(env, prev_blind);
        slots::set_as_of(env, prev_as_of);
    };
    let _ = wait_free(&e).await;
    let index = e.message_count();
    if !e.ask(&q) {
        restore(prev_blind);
        return end();
    }
    wait_answer(&e, &stop).await;
    let answer = answer_since(&e, index);
    restore(prev_blind); // its tools back
    if stop.load(Ordering::SeqCst) {
        return end();
    }
    let said = ae::parse_monthly(&answer);
    let p = ae::probe(&said, &truth, 10.0);
    let model = slots::slot(env).display_name();
    let mut md = format!("### {}\n\n{}\n\n| {} | Binance | {} | {} | |\n|---|---|---|---|---|\n", fill(&t("Knowledge probe of %1"), &[&model]),
        t("Bitcoin's monthly closes asked from memory, tools useless, against Binance's. Known = within 10 %."), t("Month"), t("Said"), t("Gap"));
    let mut months_j = vec![];
    for m in &p.months {
        months_j.push(json!({ "month": m.month, "truth": m.truth, "said": if m.said.is_finite() { json!(m.said) } else { Value::Null }, "known": m.known }));
        md += &format!("| {} | {:.0} | {} | {} | {} |\n", m.month, m.truth, if m.said.is_finite() { format!("{:.0}", m.said) } else { t("unknown") },
            if m.err_pct.is_finite() { format!("{:.1} %", m.err_pct) } else { "—".into() }, if m.known { "✓" } else { "" });
    }
    md += "\n";
    md += &if p.frontier > 0 {
        fill(&t("Last month it still knows: %1. Decisions from %2 on are tier A in its evaluations."), &[&p.last_known, &day(add_months(p.frontier, 1))[..10]])
    } else if said.is_empty() {
        t("Inconclusive: it gave no price at all (a refusal looks the same as no memory). Every decision counts as tier B until a probe answers.")
    } else {
        t("It gave prices but none close enough: no month is known. Every decision counts as tier A.")
    };
    e.append_note("report", &md);
    // none known although prices were given: the frontier is the start of the first month asked (every decision after it
    // is tier A); no price given at all: inconclusive (frontier 0: every decision tier B, closed by default)
    let mut frontier = p.frontier;
    if frontier == 0 && !said.is_empty() && !p.months.is_empty() {
        frontier = NaiveDate::parse_from_str(&format!("{}-01", p.months[0].month), "%Y-%m-%d").map(|d| d.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp()).unwrap_or(0);
    }
    let last_known = if !p.last_known.is_empty() { p.last_known.clone() } else if said.is_empty() { "inconclusive".into() } else { "none".into() };
    let o = json!({ "model": model, "at": Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(), "last_known": last_known, "frontier": frontier as f64, "months": months_j });
    let _ = paths::write_atomic(&env_file(env, "knowledge-probe.json"), serde_json::to_string_pretty(&o).unwrap_or_default().as_bytes());
    run_state().lock().done = 1;
    end();
}

// ------------------------------------------------------------------------------------------------ forward test (tier C)
fn read_forward(env: usize) -> Value {
    let p = env_file(env, "forward-test.json");
    if !paths::inside_no_link(&slots::folder(env), &p) {
        return Value::Null;
    }
    std::fs::read(&p).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null)
}
fn write_forward(env: usize, o: &Value) {
    let _ = paths::write_atomic(&env_file(env, "forward-test.json"), serde_json::to_string_pretty(o).unwrap_or_default().as_bytes());
}
/// What makes the agent the same agent: its model and version, its skills.
fn agent_print(env: usize) -> String {
    let dev = engine::at(env).map(|e| e.device()).unwrap_or_default();
    format!("{}|{}|{}", slots::slot(env).display_name(), slots::skills(env).join(","), dev.split(" · ").next().unwrap_or(""))
}

pub fn start_forward(s: EvalSpec, step_hours: i64) -> Option<String> {
    if s.env >= slots::COUNT || slots::slot(s.env).is_empty() {
        return Some(t("This environment holds no model."));
    }
    if !slots::has_skill(s.env, "read_data") {
        return Some(t("Tick \"Read Deepwater's data\" for this environment: the model decides from its tools."));
    }
    if step_hours < s.horizon_hours {
        return Some(fill(&t("The time between two decisions must be at least the horizon (%1 h): they would overlap."), &[&s.horizon_hours.to_string()]));
    }
    if read_forward(s.env)["state"].as_str() == Some("running") {
        return Some(t("A forward test is already running in this environment."));
    }
    let now = Utc::now().timestamp();
    write_forward(s.env, &json!({ "state": "running", "market": s.market, "horizon_hours": s.horizon_hours, "step_hours": step_hours, "decisions_wanted": s.decisions,
        "cost_bp": s.cost_bp, "created": now as f64, "next_at": now as f64, "model": slots::slot(s.env).display_name(), "agent": agent_print(s.env),
        "prompt": prompt(&s.market, s.horizon_hours), "decisions": [] }));
    tokio::spawn(forward_tick());
    notify();
    None
}

pub fn stop_forward(env: usize) {
    let mut st = read_forward(env);
    if st["state"].as_str() != Some("running") {
        return;
    }
    st["state"] = json!("stopped");
    st["next_at"] = json!(0);
    write_forward(env, &st);
    report_forward(env, &mut st); // what is scored so far
    notify();
}

/// "" when none (translated).
pub fn forward_status(env: usize) -> String {
    let st = read_forward(env);
    if st.is_null() {
        return String::new();
    }
    let (mut asked, mut scored, mut missed) = (0, 0, 0);
    for d in st["decisions"].as_array().into_iter().flatten() {
        if d["status"].as_str() == Some("missed") {
            missed += 1;
        } else {
            asked += 1;
            if d.get("ret").is_some() {
                scored += 1;
            }
        }
    }
    let state = st["state"].as_str().unwrap_or("");
    let label = match state { "running" => t("running"), "stopped" => t("stopped"), _ => t("finished") };
    fill(&t("Forward test (%1): %2 of %3 decisions asked, %4 scored, %5 missed."), &[&label, &asked.to_string(), &st["decisions_wanted"].as_i64().unwrap_or(0).to_string(), &scored.to_string(), &missed.to_string()])
}

/// At launch: the scheduler (every minute, the first 30 s after the stores and the collection have started).
pub fn resume_forward() {
    tokio::spawn(async {
        tokio::time::sleep(Duration::from_secs(30)).await;
        loop {
            forward_tick().await;
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    });
}

async fn forward_tick() {
    let now = Utc::now().timestamp();
    for env in 0..slots::COUNT {
        let mut st = read_forward(env);
        if st.is_null() || st["reported"].as_bool().unwrap_or(false) {
            continue;
        }
        let h = st["horizon_hours"].as_i64().unwrap_or(4) * 3600;
        let step = st["step_hours"].as_i64().unwrap_or(6) * 3600;
        let mut dec: Vec<Value> = st["decisions"].as_array().cloned().unwrap_or_default();
        let mut changed = false;
        // score the decisions whose horizon has passed on the stored bars
        let pr = prices_of(st["market"].as_str().unwrap_or(EVAL_MARKET));
        for d in dec.iter_mut() {
            if d["status"].as_str() != Some("asked") || d.get("ret").is_some() {
                continue;
            }
            let t0 = d["t"].as_f64().unwrap_or(0.0) as i64;
            if now < t0 + h + 3600 {
                continue;
            }
            let (p0, p1) = ((pr.close_at)(t0), (pr.close_at)(t0 + h));
            let (Some(p0), Some(p1)) = (p0, p1) else {
                if now > t0 + h + 3 * 86400 {
                    d["status"] = json!("no price");
                    changed = true;
                }
                continue;
            };
            let cost = st["cost_bp"].as_f64().unwrap_or(15.0) / 1e4;
            let r = p1 / p0 - 1.0;
            let pos = d["pos"].as_i64().unwrap_or(0) as f64;
            let sma = (pr.sma_at)(t0);
            d["ret"] = json!(pos * r - if pos != 0.0 { 2.0 * cost } else { 0.0 });
            d["ret_buy_hold"] = json!(r - 2.0 * cost);
            d["ret_trend"] = json!(if sma.map(|s| p0 > s).unwrap_or(false) { r - 2.0 * cost } else { 0.0 });
            changed = true;
        }
        // the next time to ask: missed when it went by (the app closed, the environment busy), never asked late
        let running_eval = run_state().lock().running;
        if st["state"].as_str() == Some("running") {
            let mut next = st["next_at"].as_f64().unwrap_or(0.0) as i64;
            let wanted = st["decisions_wanted"].as_i64().unwrap_or(0);
            let mut used = st["used"].as_i64().unwrap_or(0); // scheduled times consumed: asked or missed
            while used < wanted && next > 0 && now > next + (step / 2).min(3600) {
                dec.push(json!({ "t": next as f64, "status": "missed", "why": "the app was closed" }));
                next += step;
                used += 1;
                changed = true;
            }
            if used >= wanted {
                st["state"] = json!("done");
                next = 0;
                changed = true;
            }
            st["next_at"] = json!(next as f64);
            st["used"] = json!(used);
            if next > 0 && now >= next && !running_eval {
                let e = engine::at(env);
                let idle = e.as_ref().map(|e| e.state() != State::Busy && !e.pending()).unwrap_or(false);
                if !idle || slots::as_of(env) > 0 {
                    dec.push(json!({ "t": next as f64, "status": "missed", "why": if slots::as_of(env) > 0 { "the environment was in evaluation mode" } else { "the environment was busy" } }));
                } else if let Some(e) = e {
                    // ask now: one decision, collected as the protocol's are
                    let stop = Arc::new(AtomicBool::new(false));
                    {
                        let mut r = run_state().lock();
                        *r = Run { running: true, probe: false, env, done: 0, total: 1, stop: Some(stop.clone()), forward_env: Some(env) };
                    }
                    let index = e.message_count();
                    if e.ask(st["prompt"].as_str().unwrap_or("")) {
                        let e2 = e.clone();
                        tokio::spawn(async move {
                            wait_answer(&e2, &stop).await;
                            let answer = answer_since(&e2, index);
                            let pos = ae::parse_decision(&answer);
                            let mut st = read_forward(env);
                            let mut d = st["decisions"].as_array().cloned().unwrap_or_default();
                            // the moment of the decision: when it was asked; scored from the last bar closed then
                            d.push(json!({ "t": now as f64, "status": "asked", "pos": pos.unwrap_or(0), "parsed": pos.is_some(), "question_id": e2.question_id(), "agent": agent_print(env) }));
                            st["decisions"] = Value::Array(d);
                            write_forward(env, &st);
                            {
                                let mut r = run_state().lock();
                                r.running = false;
                                r.forward_env = None;
                                r.stop = None;
                            }
                            notify();
                        });
                    } else {
                        let mut r = run_state().lock();
                        r.running = false;
                        r.forward_env = None;
                    }
                }
                st["next_at"] = json!((next + step) as f64);
                st["used"] = json!(used + 1);
                if used + 1 >= wanted {
                    st["state"] = json!("done");
                    st["next_at"] = json!(0);
                }
                changed = true;
            }
        }
        st["decisions"] = Value::Array(dec.clone());
        if changed {
            write_forward(env, &st);
        }
        // all asked (or the test stopped) and every asked decision scored: the report, once
        let pending = dec.iter().any(|d| d["status"].as_str() == Some("asked") && d.get("ret").is_none());
        let asking_here = run_state().lock().forward_env == Some(env);
        if st["state"].as_str() != Some("running") && !pending && !asking_here {
            report_forward(env, &mut st);
        }
        if changed {
            notify();
        }
    }
}

fn report_forward(env: usize, st: &mut Value) {
    if st["reported"].as_bool().unwrap_or(false) {
        return;
    }
    let (mut a, mut b, mut tt) = (vec![], vec![], vec![]);
    let (mut missed, mut unparsed, mut changed_agent, mut no_price) = (0, 0, 0, 0);
    // the agent as it was at the first decision answered (its version is known only once it has answered)
    let decs = st["decisions"].as_array().cloned().unwrap_or_default();
    let agent0 = decs.iter().find(|d| d["status"].as_str() == Some("asked")).map(|d| d["agent"].as_str().unwrap_or("").to_string()).unwrap_or_default();
    for d in &decs {
        match d["status"].as_str() {
            Some("missed") => {
                missed += 1;
                continue;
            }
            Some("no price") => {
                no_price += 1;
                continue;
            }
            _ => {}
        }
        if d.get("ret").is_none() {
            continue;
        }
        a.push(d["ret"].as_f64().unwrap_or(0.0));
        b.push(d["ret_buy_hold"].as_f64().unwrap_or(0.0));
        tt.push(d["ret_trend"].as_f64().unwrap_or(0.0));
        if !d["parsed"].as_bool().unwrap_or(false) {
            unparsed += 1;
        }
        if d["agent"].as_str().unwrap_or("") != agent0 {
            changed_agent += 1;
        }
    }
    let sum = |x: &[f64]| x.iter().sum::<f64>();
    let model = st["model"].as_str().unwrap_or("").to_string();
    let market = st["market"].as_str().unwrap_or("").to_string();
    let hh = st["horizon_hours"].as_i64().unwrap_or(0).to_string();
    let mut md = format!("### {}\n\n", fill(&t("Forward test (tier C) of %1 on %2, %3 hours ahead"), &[&model, &market, &hh]));
    md += &(fill(&t("Asked in the present every %1 h from %2 UTC: no memory of the model can know what followed. %3 decisions scored, %4 missed, %5 without a price, %6 without a DECISION line."),
        &[&st["step_hours"].as_i64().unwrap_or(0).to_string(), &day(st["created"].as_f64().unwrap_or(0.0) as i64), &a.len().to_string(), &missed.to_string(), &no_price.to_string(), &unparsed.to_string()]) + "\n\n");
    md += &format!("| {} | {} |\n|---|---|\n| **{}** | {} |\n| {} | {} |\n| {} | {} |\n| {} | {} |\n\n", t("Rule"), t("Total"), t("Agent"), pct_text(sum(&a), 2), t("Buy & hold"),
        pct_text(sum(&b), 2), t("Trend (above its 20-hour average)"), pct_text(sum(&tt), 2), t("Flat"), pct_text(0.0, 2));
    if changed_agent > 0 {
        md += &format!("**{}**\n\n", fill(&t("The agent changed during the test (model, version, prompt or skills) for %1 decision(s): it was not the same agent throughout."), &[&changed_agent.to_string()]));
    }
    md += &t("Every figure is computed by Deepwater from the stored bars; the model only gave LONG / SHORT / FLAT. A few dozen decisions are an anecdote, not a proof.");
    if let Some(e) = engine::at(env) {
        e.append_note("report", &md);
    }
    st["reported"] = json!(true);
    st["total"] = json!(sum(&a));
    st["buy_hold"] = json!(sum(&b));
    write_forward(env, st);
    if !a.is_empty() {
        let tr = Trial {
            at: Utc::now().timestamp(),
            kind: "agent".into(),
            origin: "agent".into(),
            who: format!("environment {} · {model}", env + 1),
            place: "forward test".into(),
            family: format!("agent|{market}|{hh}h"),
            config: dw_charts::trials::fingerprint(format!("{agent0}\n{}", st["prompt"].as_str().unwrap_or("")).as_bytes()),
            label: format!("{model} · {}", t("forward test")),
            market,
            timeframe: format!("{hh}h"),
            from: st["created"].as_f64().unwrap_or(0.0) as i64,
            to: Utc::now().timestamp(),
            n: a.len() as i64,
            net_pct: sum(&a) * 100.0,
            ..Default::default()
        };
        Registry::instance().add(&tr);
    }
}

/// Test hooks (the Qt app's AgentsPage): DW_AI_EVAL="probe" | "run:from,to,h,n,r[,named|blind|both]" | "forward:h,step,n",
/// started for environment 1 three seconds after launch; with DW_AI_EVAL_QUIT the app quits once it has ended.
pub fn apply_hooks() {
    let Ok(v) = std::env::var("DW_AI_EVAL") else { return };
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(3)).await;
        let at = |d: &str| NaiveDate::parse_from_str(d, "%Y-%m-%d").map(|x| x.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp()).unwrap_or(0);
        let why = if v == "probe" {
            start_probe(0)
        } else if let Some(rest) = v.strip_prefix("forward:") {
            let a: Vec<&str> = rest.split(',').collect();
            let mut s = EvalSpec::default();
            if a.len() == 3 {
                s.horizon_hours = a[0].parse().unwrap_or(4);
                s.decisions = a[2].parse().unwrap_or(12);
            }
            start_forward(s, a.get(1).and_then(|x| x.parse().ok()).unwrap_or(0))
        } else {
            let a: Vec<&str> = v.get(4..).unwrap_or("").split(',').collect();
            let mut s = EvalSpec::default();
            if a.len() >= 5 {
                s.from = at(a[0]);
                s.to = at(a[1]);
                s.horizon_hours = a[2].parse().unwrap_or(4);
                s.decisions = a[3].parse().unwrap_or(12);
                s.repeats = a[4].parse().unwrap_or(1);
            }
            if a.len() >= 6 {
                s.mode = match a[5] { "blind" => 1, "both" => 2, _ => 0 };
            }
            start_protocol(s)
        };
        if let Some(w) = why {
            log::warn!("evaluation not started: {w}");
        } else if std::env::var_os("DW_AI_EVAL_QUIT").is_some() {
            // DW_AI_EVAL_QUIT: the app quits 2 s after the evaluation's end (the Qt app's Evaluation::finished: the
            // protocol or the probe ends, or a forward test's first step is made), quit hooks run, children killed
            let mut seen = false;
            loop {
                let running = run_state().lock().running;
                if running {
                    seen = true;
                } else if seen {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
            log::info!("[ai] DW_AI_EVAL_QUIT: the evaluation ended, quitting");
            dw_core::procs::quit();
            std::process::exit(0);
        }
    });
}
