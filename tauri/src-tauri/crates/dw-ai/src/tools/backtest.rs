//! Skill "backtest" (the Qt app's src/ai/BacktestTools.cpp): the cubes' models backtest strategies with Deepwater's own
//! Strategy tester and its quant checks, and see how many strategies they have tried on the same data.
//!   bt_indicators     the indicators a rule strategy may use (ids, inputs, outputs)
//!   bt_run            a rule strategy (the tester's JSON) or a Pine strategy() the model writes, on a market and
//!                     timeframe: Data › Technical data's stored bars when it holds them, Charts' sources otherwise
//!   bt_quant_checks   the gold box: walk-forward, overfitting (PBO), deflated Sharpe, cost stress, nearby settings,
//!                     Monte Carlo of the trades
//!   bt_trials         the strategies backtested on each market and timeframe, by the user and every environment (the
//!                     shared trial registry), and the best one's Sharpe deflated by how many were tried
//! Every figure comes from the engines (dw-charts), never from the model. One backtest at a time. Nothing is written on the
//! user's side: no strategy saved, no order; only the try, in the trial registry (<data>/trials/trials.sqlite; the
//! environments' own ledgers before 2026-11-20 are imported there once). A Pine script runs in PineTS's sandbox.
use super::*;
use crate::clock::{as_of_for, as_of_stamp};
use dw_charts::core::{backtest as bt, ind, pine, pine_strategy, quant, series, Bar, Params};
use dw_charts::trials::{self as tr, self as ts, latest_per_config, Registry, Trial};
use dw_core::tools::{ToolCaller, ToolDef, ToolResult};
use dw_data::technicaldata as td;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};

const RULES_BARS: i64 = 200_000;
const PINE_BARS: i64 = 50_000;
const RULES_QUANT_BARS: i64 = 100_000;
const PINE_QUANT_BARS: i64 = 20_000;
const PROVIDER_BARS: i64 = 20_000;
static BUSY: AtomicBool = AtomicBool::new(false);

fn bt_ok(s: String) -> ToolResult {
    let s = if s.chars().count() > MAX_CHARS { s.chars().take(MAX_CHARS).collect::<String>() + &format!("\n[cut: longer than {MAX_CHARS} characters]") } else { s };
    ToolResult::ok(s)
}
fn int_arg_bt(a: &Value, k: &str, def: i64, lo: i64, hi: i64) -> i64 {
    let n = match a.get(k) {
        Some(Value::Number(n)) => n.as_f64().map(|x| x as i64).unwrap_or(def),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(def),
        _ => def,
    };
    n.clamp(lo, hi)
}
fn price(v: f64) -> String {
    // enough digits for a currency pair as for bitcoin
    if !v.is_finite() {
        return "n/a".into();
    }
    let a = v.abs();
    num(v, if a >= 1000.0 { 2 } else if a >= 10.0 { 3 } else { 5 })
}
fn day(t: i64) -> String {
    utc_s(t, "%Y-%m-%d %H:%M")
}

const FORMAT: &str = "strategy (rules, the Strategy tester's JSON): {\"indicators\": {\"<key>\": {\"id\": \"ema\", \"params\": {\"length\": 9}}, …}, \"entryLong\": [rule…], \"exitLong\": [rule…], \"entryShort\": [rule…], \"exitShort\": [rule…]} with rule = {\"left\": operand, \"op\": \">\" | \"<\" | \">=\" | \"<=\" | \"crossesAbove\" | \"crossesBelow\" | \"crosses\", \"right\": operand}; operand = an indicator key (its first output) or \"key.output\" (e.g. \"m.signal\", \"b.upper\"), a price field (open high low close volume hl2 hlc3 ohlc4 hlcc4) or a number. Entry rules must all be true; exit rules all too, or one with \"exitMatch\": \"any\". Optional: stopLossPct, takeProfitPct, trailingStopPct, maxBarsInTrade, positionPct (100), feePct (0.1 a side), slippagePct (0.05 a side), spreadPct, initialCapital (10000), intrabar (how a stop or target fills inside a bar: \"worst\" = the stop first when a bar touches both, \"ohlc\" = open, nearer extreme, far extreme, close, \"magnifier\" = through the stored lower-timeframe bars; default: magnifier on Data › Technical data when a stop, target or trailing stop is set, else worst). Signals on a bar's close fill at the next bar's open. Indicator ids, inputs and outputs: bt_indicators.";

#[derive(Clone, Default)]
struct Spec {
    pine: bool,
    source: String,
    strategy: Params,
    market: String,
    tf: String,
    bars: i64,
    as_of: i64,
}
impl Spec {
    fn hash(&self) -> String {
        if self.pine { ts::pine_config(&self.source) } else { ts::strategy_config(&self.strategy) } // the same strategy tried twice counts once
    }
    fn label(&self) -> String {
        if self.pine {
            let re = regex::Regex::new(r#"strategy\s*\(\s*["']([^"']*)["']"#).unwrap();
            return format!("Pine: {}", re.captures(&self.source).map(|c| c[1].to_string()).unwrap_or_else(|| "untitled".into()));
        }
        ts::rule_label(&self.strategy)
    }
}

fn spec_of(a: &Value, quant: bool) -> Result<Spec, String> {
    let pine_src = a.get("pine").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let st = a.get("strategy").filter(|v| v.is_object());
    let example = str_arg(a, "example");
    let given = (!pine_src.trim().is_empty()) as i32 + st.is_some() as i32 + (!example.is_empty()) as i32;
    if given != 1 {
        return Err(format!("error: give exactly one of strategy (rules), pine (a strategy() script) or example. {FORMAT}"));
    }
    let mut s = Spec::default();
    if !example.is_empty() {
        s.strategy = bt::example_strategy(&example);
        if s.strategy.is_empty() {
            let names: Vec<&str> = bt::example_strategies().iter().map(|(n, _)| n.as_str()).collect();
            return Err(format!("error: no example \"{example}\". Examples: {}", names.join(", ")));
        }
    } else if let Some(st) = st {
        s.strategy = st.as_object().cloned().unwrap_or_default();
    } else {
        s.pine = true;
        s.source = pine_src.clone();
        if !pine_strategy::is_strategy_source(&pine_src) {
            return Err("error: the Pine script must declare strategy(...) and place orders with strategy.entry / strategy.close".into());
        }
    }
    let empty = |k: &str| s.strategy.get(k).and_then(|v| v.as_array()).map(|a| a.is_empty()).unwrap_or(true);
    if !s.pine && empty("entryLong") && empty("entryShort") {
        return Err(format!("error: a rule strategy needs at least one entry rule (entryLong or entryShort). {FORMAT}"));
    }
    let m = str_arg(a, "market");
    s.market = if m.is_empty() { "BTCUSDT".into() } else { m };
    s.tf = if str_arg(a, "timeframe").is_empty() { "1D".into() } else { str_arg(a, "timeframe") };
    let cap = if s.pine { if quant { PINE_QUANT_BARS } else { PINE_BARS } } else if quant { RULES_QUANT_BARS } else { RULES_BARS };
    s.bars = int_arg_bt(a, "bars", 3000, 100, cap);
    Ok(s)
}

#[derive(Clone, Default)]
struct Data {
    bars: Vec<Bar>,
    market: String,
    tf: String,
    source: String,
    tf_sec: i32,
    stored: bool,
}

/// Data › Technical data when it holds that market and timeframe (deep history), Charts' sources otherwise.
async fn load_bars(s: &Spec) -> Result<Data, String> {
    let stored = td::bars::stored_market(&s.market);
    let st = td::store();
    let tf_sec = td::types::timeframes().iter().find(|t| t.name == s.tf).map(|t| t.seconds).unwrap_or(0);
    let has = tf_sec != 0 && !stored.is_empty() && st.pairs().contains(&stored) && st.state(&stored, tf_sec).count > 0;
    if s.as_of > 0 && !has {
        // Charts' sources give the present
        return Err(format!("refused: this environment is in evaluation mode at {}: a backtest reads only Data › Technical data's stored bars, and {} {} is not stored there", as_of_stamp(s.as_of), s.market, s.tf));
    }
    if has {
        let s2 = s.clone();
        return tokio::task::spawn_blocking(move || {
            let st = td::store();
            let state = st.state(&stored, tf_sec);
            let last_open = if s2.as_of > 0 { state.last.min(s2.as_of - tf_sec as i64) } else { state.last }; // closed by the evaluation moment
            let bars = st.before(&stored, tf_sec, last_open + 1, s2.bars).iter().map(|k| Bar { time: k.t, open: k.o, high: k.h, low: k.l, close: k.c, volume: k.v }).collect();
            Data {
                bars,
                market: stored.clone(),
                tf: s2.tf.clone(),
                source: format!("Data › Technical data ({}, closed bars{})", td::bars::source_of(&stored),
                    if s2.as_of > 0 { format!(", as of {} (evaluation mode)", as_of_stamp(s2.as_of)) } else { String::new() }),
                tf_sec,
                stored: true,
            }
        })
        .await
        .map_err(|e| format!("error: {e}"));
    }
    let limit = s.bars.min(PROVIDER_BARS) as usize;
    match dw_charts::data::providers::get_candles(&s.market, &s.tf, limit).await {
        Ok(r) => Ok(Data {
            market: r.symbol.clone(),
            tf: s.tf.clone(),
            bars: r.candles.clone(),
            source: format!("{}{}", r.provider, if s.bars > limit as i64 { format!(" (at most {limit} bars from this source)") } else { String::new() }),
            tf_sec: 0,
            stored: false,
        }),
        Err(e) => Err(format!("error: no bars for {} {}: {}", s.market, s.tf, e.message)),
    }
}

fn family_of(d: &Data) -> String {
    let sec = if d.tf_sec != 0 { d.tf_sec as i64 } else { series::parse_tf(&d.tf).map(|t| t.seconds as i64).unwrap_or(0) };
    ts::backtest_family(&d.market, sec)
}
fn who_prefix(env: i32) -> String {
    if env >= 0 { format!("environment {} · ", env + 1) } else { String::new() }
}

/// The ledgers each environment kept before the registry (<env>/backtest-trials.jsonl): their tries go into the registry
/// once, so they keep counting. The files are left where they are.
pub fn import_ledgers() {
    let reg = Registry::instance();
    for env in 0..crate::slots::COUNT {
        let path = dw_core::paths::data("").join(format!("ai/env-{}/backtest-trials.jsonl", env + 1));
        let mark = format!("imported:env-{}/backtest-trials.jsonl", env + 1);
        let is_link = std::fs::symlink_metadata(&path).map(|m| m.file_type().is_symlink()).unwrap_or(false);
        if !path.exists() || is_link || !reg.meta(&mark).is_empty() {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let mut added = 0;
        for line in text.lines() {
            let o: Value = serde_json::from_str(line).unwrap_or(Value::Null);
            let key = s(&o["key"]).to_string();
            if key.is_empty() || s(&o["hash"]).is_empty() {
                continue;
            }
            let (market, timeframe) = key.split_once('|').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or((key.clone(), String::new()));
            let sec = series::parse_tf(&timeframe).map(|t| t.seconds as i64).unwrap_or(0);
            let t = Trial {
                at: o["at"].as_f64().unwrap_or(0.0) as i64,
                kind: "backtest".into(),
                origin: "agent".into(),
                who: format!("{}(before the registry)", who_prefix(env as i32)),
                place: "bt_run / bt_quant_checks (ledger before the registry)".into(),
                family: ts::backtest_family(&market, sec),
                config: s(&o["hash"]).into(),
                label: s(&o["label"]).into(),
                market,
                timeframe,
                n: o["n"].as_f64().unwrap_or(0.0) as i64,
                sr: o["sr"].as_f64().unwrap_or(f64::NAN),
                skew: o["skew"].as_f64().unwrap_or(0.0),
                kurt: o["kurt"].as_f64().unwrap_or(3.0),
                sharpe: o["sharpe"].as_f64().unwrap_or(f64::NAN),
                net_pct: o["net"].as_f64().unwrap_or(f64::NAN),
                ..Default::default()
            };
            if reg.add(&t) != 0 {
                added += 1;
            }
        }
        reg.set_meta(&mark, &added.to_string());
    }
}

/// Records one tried strategy; returns the rows of its family (every try on that data, as of the caller's clock).
fn record(who: &ToolCaller, place: &str, s: &Spec, d: &Data, r: &bt::BtResult) -> Vec<Trial> {
    let reg = Registry::instance();
    let family = family_of(d);
    let as_of = who.as_of.map(|t| t.timestamp()).unwrap_or(0);
    // the tool tests (env < 0) check the tools, they are not tries
    if who.env >= 0 {
        let mut t = Trial {
            at: chrono::Utc::now().timestamp(),
            kind: "backtest".into(),
            origin: "agent".into(),
            who: format!("{}{}", who_prefix(who.env), who.model),
            place: place.into(),
            family: family.clone(),
            config: s.hash(),
            label: s.label(),
            market: d.market.clone(),
            timeframe: d.tf.clone(),
            ..Default::default()
        };
        let mut detail = serde_json::Map::new();
        if s.pine {
            detail.insert("pine".into(), json!(s.source.chars().take(20000).collect::<String>()));
        } else {
            detail.insert("strategy".into(), Value::Object(s.strategy.clone()));
        }
        detail.insert("source".into(), json!(d.source));
        detail.insert("bars".into(), json!(d.bars.len()));
        if as_of > 0 {
            detail.insert("as_of".into(), json!(as_of as f64)); // tried in evaluation mode
        }
        t.detail = detail;
        ts::set_returns(&mut t, &r.equity);
        t.net_pct = if r.stats.net_profit_pct.is_finite() { r.stats.net_profit_pct } else { 0.0 };
        reg.add(&t);
    }
    ts::visible_at(&reg.family(&family), as_of) // evaluation mode: only the tries over data ended by then
}

/// The best of the tries on that data and its deflated Sharpe, with who tried them.
fn deflated_text(rows: &[Trial], env: i32) -> String {
    let latest = latest_per_config(rows);
    let d = ts::deflate(&latest);
    if !d.ok {
        return "no strategy tried yet on this data".into();
    }
    let w = ts::tried(rows, &who_prefix(env));
    let mut by = vec![];
    if w.user > 0 {
        by.push(format!("{} by the user in Charts › Tester", w.user));
    }
    if env >= 0 && w.me > 0 {
        by.push(format!("{} by this environment", w.me));
    }
    if w.others > 0 {
        by.push(format!("{} by {}", w.others, if env >= 0 { "other environments" } else { "the environments" }));
    }
    format!("{} distinct strategies tried on this data ({}). Best: {} (Sharpe {}, net {}%). Its deflated Sharpe after {} tries: {} (the probability its edge is real; needs above 0.95)",
        d.tries, by.join(", "), d.best.label, num2(d.best.sharpe), num2(d.best.net_pct), d.tries, num(d.dsr, 3))
}

fn stats_text(s: &bt::Stats) -> String {
    format!("net {}% | buy & hold {}% | max drawdown {}% | trades {} | win rate {}% | profit factor {} | Sharpe {} | Sortino {} | avg trade {}% | time in market {}%\ncosts: {} | fills: {}",
        num2(s.net_profit_pct), num2(s.buy_hold_pct), num2(s.max_drawdown_pct), s.total_trades, num2(s.win_rate_pct), num2(s.profit_factor), num2(s.sharpe), num2(s.sortino),
        num2(s.avg_trade_pct), num2(s.exposure_pct), s.fees_and_slippage, s.fills)
}
fn years_text(r: &bt::BtResult) -> String {
    use chrono::Datelike;
    let mut y: std::collections::BTreeMap<i32, (f64, f64)> = std::collections::BTreeMap::new();
    let mut prev = r.equity.first().map(|e| e.value).unwrap_or(f64::NAN);
    for e in &r.equity {
        let yr = chrono::DateTime::from_timestamp(e.time, 0).map(|t| t.year()).unwrap_or(0);
        y.entry(yr).or_insert((prev, e.value)).1 = e.value;
        prev = e.value;
    }
    let parts: Vec<String> = y.iter().map(|(k, (a, b))| format!("{k} {}%", num((b / a - 1.0) * 100.0, 1))).collect();
    format!("by year: {}", parts.join(" | "))
}
fn trades_text(t: &[bt::Trade], last: usize) -> String {
    let mut out = format!("last {} of {} trades: side | entry | exit | entry price | exit price | P&L % | bars | exit reason\n", last.min(t.len()), t.len());
    for x in &t[t.len().saturating_sub(last)..] {
        out += &format!("{} | {} | {} | {} | {} | {} | {} | {}\n", x.side, day(x.entry_time), day(x.exit_time), price(x.entry_price), price(x.exit_price), num2(x.pnl_pct), x.bars, x.exit_reason);
    }
    out
}
/// The rule strategy as it runs: a stop, target or trailing stop on Data › Technical data walks through the stored
/// lower-timeframe bars (the magnifier) unless the model chose another intrabar mode.
fn with_magnifier(strategy: &Params, d: &Data) -> (Params, Vec<Bar>, String) {
    let mut st = strategy.clone();
    let exits = bt::js_truthy(st.get("stopLossPct")) || bt::js_truthy(st.get("takeProfitPct")) || bt::js_truthy(st.get("trailingStopPct"));
    if !st.contains_key("intrabar") && exits && d.stored {
        st.insert("intrabar".into(), json!("magnifier"));
    }
    if st.get("intrabar").and_then(|v| v.as_str()) != Some("magnifier") {
        return (st, vec![], String::new());
    }
    if !d.stored {
        return (st, vec![], "intrabar: magnifier asked, but this market is not stored in Data › Technical data: the OHLC path is used\n".into());
    }
    let (sub, tf) = td::bars::magnifier_bars(&d.market, d.tf_sec, &d.bars, 1_000_000);
    let note = if sub.is_empty() { "intrabar: no finer stored timeframe fits this test: the OHLC path is used\n".to_string() } else {
        format!("intrabar: stops and targets walked through {} stored {tf} bars (Data › Technical data)\n", sub.len())
    };
    (st, sub, note)
}
fn head_text(s: &Spec, d: &Data) -> String {
    format!("{} {} · {} bars {} → {} · data: {}\nstrategy: {}\n", d.market, d.tf, d.bars.len(), day(d.bars[0].time), day(d.bars.last().unwrap().time), d.source, s.label())
}

struct Busy;
impl Drop for Busy {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::SeqCst);
    }
}
fn take_busy() -> Option<Busy> {
    if BUSY.swap(true, Ordering::SeqCst) { None } else { Some(Busy) }
}

/// Runs `work` on a thread of its own with a big stack (Pine runs need it).
async fn on_worker<F: FnOnce() -> ToolResult + Send + 'static>(work: F) -> ToolResult {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let spawned = std::thread::Builder::new().name("ai-backtest".into()).stack_size(16 << 20).spawn(move || {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or_else(|_| fail("error: the backtest stopped unexpectedly"));
        let _ = tx.send(r);
    });
    if spawned.is_err() {
        return fail("error: no thread for the backtest");
    }
    rx.await.unwrap_or_else(|_| fail("error: the backtest stopped unexpectedly"))
}

async fn indicators(a: Value, _c: ToolCaller) -> ToolResult {
    let q = str_arg(&a, "query").to_lowercase();
    let mut lines = vec![];
    for d in ind::all() {
        let hay = format!("{} {} {}", d.id, d.name, d.group).to_lowercase();
        if !q.is_empty() && !hay.contains(&q) {
            continue;
        }
        let inp: Vec<String> = d.inputs.iter().map(|i| format!("{}={}", i.key, match &i.def { Value::String(s) => s.clone(), v => num_g(v.as_f64().unwrap_or(0.0)) })).collect();
        let out: Vec<&str> = d.outputs.iter().map(|o| o.key.as_str()).collect();
        lines.push(format!("{} | {} | inputs: {} | outputs: {}", d.id, d.name, if inp.is_empty() { "none".to_string() } else { inp.join(", ") }, out.join(", ")));
    }
    if lines.is_empty() {
        return fail(format!("error: no indicator matches \"{q}\"; call with an empty query for all"));
    }
    let mut out = format!("{} indicator(s) (Charts' engine). id | name | inputs with defaults | outputs (the first is used when an operand names only the key)\n", lines.len());
    out += &lines.join("\n");
    if out.chars().count() > MAX_CHARS && q.is_empty() {
        out = out.chars().take(MAX_CHARS - 120).collect::<String>() + "\n[cut: ask with a query, e.g. \"moving\", \"volatility\", \"rsi\"]";
    }
    bt_ok(out)
}
/// QString::number(double): the shortest form ("9", "2.5").
fn num_g(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 { format!("{}", v as i64) } else { format!("{v}") }
}

async fn run(a: Value, c: ToolCaller) -> ToolResult {
    let mut s = match spec_of(&a, false) {
        Ok(s) => s,
        Err(e) => return fail(e),
    };
    s.as_of = as_of_for("bt_run", &c);
    let Some(guard) = take_busy() else { return fail("refused: a backtest is already running; ask again when it has answered") };
    let d = match load_bars(&s).await {
        Ok(d) => d,
        Err(e) => return fail(e),
    };
    if d.bars.len() < 50 {
        return fail(format!("error: too few bars ({})", d.bars.len()));
    }
    on_worker(move || {
        let _g = guard;
        let (r, note) = if s.pine {
            let o = pine::Options { symbol: d.market.clone(), timeframe: pine::timeframe_from_charts(&d.tf), ..Default::default() };
            let pr = pine_strategy::run_strategy(&s.source, &d.bars, &o);
            if !pr.ok() {
                return fail(format!("error in the Pine script: {}", pr.error));
            }
            (pr.result, String::new())
        } else {
            let (st, sub, note) = with_magnifier(&s.strategy, &d);
            match bt::backtest(&d.bars, &st, &sub) {
                Ok(r) => (r, note),
                Err(e) => return fail(e.to_string()), // an unknown operand or operator: the message is the answer
            }
        };
        let tried = latest_per_config(&record(&c, "bt_run", &s, &d, &r)).len();
        let mut out = head_text(&s, &d) + &note + &stats_text(&r.stats) + "\n" + &years_text(&r) + "\n" + &trades_text(&r.trades, 8);
        out += &format!("{tried} distinct strategies have now been tried on {} {} (by the user and every environment, in the shared trial registry): bt_trials deflates the best by the number of tries; bt_quant_checks tests this one for overfitting.", d.market, d.tf);
        bt_ok(out)
    })
    .await
}

async fn quant_checks(a: Value, c: ToolCaller) -> ToolResult {
    let mut s = match spec_of(&a, true) {
        Ok(s) => s,
        Err(e) => return fail(e),
    };
    s.as_of = as_of_for("bt_quant_checks", &c);
    let Some(guard) = take_busy() else { return fail("refused: a backtest is already running; ask again when it has answered") };
    let d = match load_bars(&s).await {
        Ok(d) => d,
        Err(e) => return fail(e),
    };
    if d.bars.len() < 200 {
        return fail("error: the checks need at least 200 bars");
    }
    on_worker(move || {
        let _g = guard;
        let clock = std::time::Instant::now();
        let (mut ch, base, note) = if s.pine {
            let o = pine::Options { symbol: d.market.clone(), timeframe: pine::timeframe_from_charts(&d.tf), ..Default::default() };
            let pq = pine_strategy::quant_checks(&s.source, &d.bars, &o, 2000, None);
            let Some(ch) = pq.checks.filter(|_| pq.error.is_empty()) else { return fail(format!("error in the Pine script: {}", pq.error)) };
            let pr = pine_strategy::run_strategy(&s.source, &d.bars, &o);
            (ch, if pr.ok() { pr.result } else { bt::BtResult::default() }, String::new())
        } else {
            let (st, sub, note) = with_magnifier(&s.strategy, &d);
            let mut qo = quant::Options::new();
            qo.sub_bars = sub.clone();
            qo.indicator_order = quant::indicator_order(serde_json::to_string(a.get("strategy").unwrap_or(&Value::Null)).unwrap_or_default().as_bytes());
            let ch = match quant::quant_checks(&d.bars, &st, &qo, None) {
                Ok(c) => c,
                Err(e) => return fail(e.to_string()),
            };
            let base = match bt::backtest(&d.bars, &st, &sub) {
                Ok(b) => b,
                Err(e) => return fail(e.to_string()),
            };
            (ch, base, note)
        };
        let rows = record(&c, "bt_quant_checks", &s, &d, &base);
        // the other strategies tried on this data count too
        ts::with_registry_checks(&mut ch, &base.equity, &family_of(&d), &s.hash(), Registry::instance(), c.as_of.map(|t| t.timestamp()).unwrap_or(0));
        let mut out = head_text(&s, &d) + &note;
        out += &format!("Quant checks: passed {} of {} ({} s). Base: Sharpe {}, net {}%, {} trades.\n", ch.passed, ch.gates.len(), num(clock.elapsed().as_secs_f64(), 1),
            num2(ch.base_sharpe), num2(ch.base_net_pct), ch.base_trades);
        for g in &ch.gates {
            out += &format!("{} | {} | {}\n", if g.pass { "PASS" } else { "FAIL" }, g.label, g.value); // English for the model
        }
        if !ch.tunables.is_empty() {
            let t: Vec<String> = ch.tunables.iter().map(|x| format!("{} ({}): {}", x.label, num(x.base, 0), x.values.iter().map(|y| num(*y, 0)).collect::<Vec<_>>().join(" "))).collect();
            out += &format!("settings varied: {} = {} versions\n", t.join(" × "), ch.variants.len());
        } else {
            out += "no whole-number setting to vary: walk-forward, overfitting and nearby settings need versions to compare\n";
        }
        if let Some(wf) = &ch.walk_forward {
            let f: Vec<String> = wf.folds.iter().map(|x| format!("{}→{} picked {} return {}%", utc_s(x.from, "%Y-%m"), utc_s(x.to, "%Y-%m"),
                x.chosen.iter().map(|y| num(*y, 0)).collect::<Vec<_>>().join("/"), num(x.test_return_pct, 1))).collect();
            out += &format!("walk-forward: out-of-sample Sharpe {}, in-sample {}, {} of {} stretches made money; stretches: {}\n", num2(wf.oos_sharpe), num2(wf.is_sharpe), wf.positive_folds, wf.folds.len(), f.join("; "));
        }
        if let Some(m) = &ch.monte_carlo {
            out += &format!("Monte Carlo ({} reshuffles of the trades): final 5th {}% / median {}% / 95th {}%, max drawdown median {}% / 95th {}%, chance of a loss {}%\n", m.runs,
                num(m.p5, 1), num(m.p50, 1), num(m.p95, 1), num(m.dd_p50, 1), num(m.dd_p95, 1), num(m.loss_prob, 1));
        }
        out += &format!("Across every try on this data (the shared trial registry): {}\n", deflated_text(&rows, c.env));
        bt_ok(out)
    })
    .await
}

async fn trials(a: Value, c: ToolCaller) -> ToolResult {
    let env = c.env;
    let as_of = as_of_for("bt_trials", &c); // evaluation mode: the tries over data ended by then
    let m = str_arg(&a, "market").to_uppercase().replace('/', "");
    let tf = str_arg(&a, "timeframe");
    tokio::task::spawn_blocking(move || {
        let reg = Registry::instance();
        let mut out = "Strategies backtested by the user (Charts › Tester) and by every environment (bt_run, bt_quant_checks), by market and timeframe, from the shared trial registry (append-only: a try is never forgotten):\n".to_string();
        let mut shown = 0;
        for f in reg.families("backtest") {
            if !m.is_empty() && !f.market.to_uppercase().contains(&m) {
                continue;
            }
            if !tf.is_empty() && f.timeframe != tf {
                continue;
            }
            let rows = ts::visible_at(&reg.family(&f.family), as_of);
            if rows.is_empty() {
                continue;
            }
            shown += 1;
            if shown > 40 {
                out += "(more: filter by market or timeframe)\n";
                break;
            }
            out += &format!("- {} {}: {}\n", f.market, f.timeframe, deflated_text(&rows, env));
        }
        if as_of > 0 {
            out = format!("EVALUATION MODE: as of {} (only the tries over data that had ended by then).\n{out}", as_of_stamp(as_of));
        }
        if shown == 0 {
            out += "(none yet)\n";
        }
        out += "Trying many strategies on the same data and keeping the best is how a lucky backtest looks real: the deflated Sharpe accounts for every try.";
        bt_ok(out)
    })
    .await
    .unwrap_or_else(|e| fail(format!("error: {e}")))
}

fn strategy_args(quant: bool) -> Value {
    json!({ "type": "object", "properties": {
        "strategy": { "type": "object", "description": FORMAT },
        "pine": sstr("or: a Pine Script v5/v6 source declaring strategy(...) and placing orders with strategy.entry / strategy.close (its own sizing, commission and slippage apply; input.int settings are what the quant checks vary)"),
        "example": sstr("or: the name of one of the tester's example strategies, e.g. \"EMA cross (9/21)\""),
        "market": sstr("BTCUSDT (default; Data › Technical data' stored history, every timeframe) or a Charts symbol: EURUSD, XAUUSD, SPY, ETHUSDT…"),
        "timeframe": sstr("1m, 5m, 15m, 1h, 4h, 1D (default), 1W"),
        "bars": sint(if quant { "newest bars to test on, default 3000 (rules up to 100000, Pine up to 20000; other sources 20000)" } else { "newest bars to test on, default 3000 (rules up to 200000, Pine up to 50000; other sources 20000)" }),
    } })
}

pub fn tools() -> Vec<ToolDef> {
    let sk = "backtest";
    // a Pine run on 50000 bars or the quant checks take far more than a data read's 30 s
    const TIMEOUT: u64 = 10 * 60 * 1000;
    vec![
        ToolDef::new("bt_indicators", sk, "Indicators a rule strategy can use (Charts' engine): id, inputs with defaults, outputs.",
            schema(vec![("query", sstr("optional filter: a word of the id, name or group (e.g. moving, rsi, volatility)"))], &[]), indicators),
        ToolDef::new("bt_run", sk, "Backtests a strategy with Deepwater's Strategy tester (rules) or PineTS (a Pine strategy you write) on a market and timeframe: net, buy & hold, drawdown, trades, win rate, profit factor, Sharpe, Sortino, returns by year, last trades. Every figure comes from the engine. One backtest at a time.",
            strategy_args(false), run).timeout_ms(TIMEOUT),
        ToolDef::new("bt_quant_checks", sk, "The Strategy tester's quant checks on a strategy: walk-forward, overfitting (PBO), deflated Sharpe, cost stress, nearby settings (its first two whole-number settings varied), Monte Carlo of the trades; and the deflated Sharpe across all strategies tried on the same data, by the user and every environment.",
            strategy_args(true), quant_checks).timeout_ms(TIMEOUT),
        ToolDef::new("bt_trials", sk, "The strategies backtested on each market and timeframe by the user and every environment (the shared trial registry), with the best one's Sharpe deflated by the number of tries.",
            schema(vec![("market", sstr("optional filter, e.g. BTCUSDT")), ("timeframe", sstr("optional filter, e.g. 1h"))], &[]), trials),
    ]
}

#[allow(dead_code)]
fn _uses() {
    let _ = tr::backtest_trial;
}
