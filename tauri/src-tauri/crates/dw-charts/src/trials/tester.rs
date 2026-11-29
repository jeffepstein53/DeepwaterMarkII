//! The Charts › Tester side of the registry (port of src/pages/charts/panels/bottom/Tester.cpp recordTrial and
//! QuantChecks.cpp's Job): every test the user runs is a try in the trial registry shared with the agents and the ML
//! trainings, and the gold box's quant checks count every strategy tried on the same data. A newer quant-checks run
//! supersedes the one still running (its computation stops at its next backtest), as the Qt app's cancelPrevious.
use super::{backtest_family, deflate, latest_per_config, pine_config, rule_label, set_returns, strategy_config, tried, with_registry_checks, Registry, Trial};
use crate::core::backtest::{BtResult, EquityPoint};
use crate::core::quant::Checks;
use crate::core::series;
use crate::core::Params;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Where a tester run comes from: sent by the UI with charts.backtest / charts.pine.strategy as `record`.
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct RecordArg {
    /// the bars' market as shown ("BINANCE:BTCUSDT")
    pub symbol: String,
    pub tf: String,
    /// Data › Technical data's pair for the symbol (technicaldata.storedMarket), else empty: the symbol is used
    pub market: String,
    /// the run was on the chart in bar replay
    pub replay: bool,
    /// "Data › Technical data: …" when the bars are the stored history
    pub data_note: String,
    /// a Pine strategy: its file name (label "Pine: <file>")
    pub pine_file: String,
}

/// What the result shows under its title: the registry line.
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Recorded {
    pub family: String,
    pub config: String,
    /// distinct setups tried on this market and timeframe, by the user, by the agents
    pub tried: i64,
    pub tried_user: i64,
    pub tried_agents: i64,
    /// the best one's deflated Sharpe (None: too few returns)
    pub best_dsr: Option<f64>,
    pub best_is_this: bool,
}

/// The market a run counts on: Technical data's pair, else the symbol upper-cased without '/' (Qt: storedMarket, else
/// symbol.trimmed().toUpper().remove('/')).
fn market_of(r: &RecordArg) -> String {
    if !r.market.trim().is_empty() {
        return r.market.trim().to_string();
    }
    r.symbol.trim().to_uppercase().replace('/', "")
}

/// The run's row (not written): None when there is nothing to record (no market, a bad timeframe, under 2 equity points).
pub fn trial_of(r: &RecordArg, strategy: &Params, pine_source: Option<&str>, result: &BtResult, now: i64) -> Option<Trial> {
    let market = market_of(r);
    let sec = series::parse_tf(&r.tf).map(|t| t.seconds as i64).unwrap_or(0);
    if market.is_empty() || sec <= 0 || result.equity.len() < 2 {
        return None;
    }
    let pine = pine_source.is_some();
    let mut detail: Map<String, Value> = if pine { strategy.clone() } else { json!({ "strategy": strategy }).as_object().cloned().unwrap_or_default() };
    let bars = result.equity.len();
    detail.insert("bars".into(), json!(bars));
    if !r.data_note.is_empty() {
        detail.insert("source".into(), json!(r.data_note));
    }
    let mut t = Trial {
        at: now,
        kind: "backtest".into(),
        origin: "user".into(),
        place: if r.replay { "Charts › Tester (bar replay)".into() } else { "Charts › Tester".into() },
        family: backtest_family(&market, sec),
        config: pine_source.map(pine_config).unwrap_or_else(|| strategy_config(strategy)),
        label: if pine { format!("Pine: {}", file_name(&r.pine_file)) } else { rule_label(strategy) },
        market,
        timeframe: r.tf.clone(),
        detail,
        ..Default::default()
    };
    set_returns(&mut t, &result.equity);
    t.net_pct = if result.stats.net_profit_pct.is_finite() { result.stats.net_profit_pct } else { 0.0 };
    Some(t)
}
fn file_name(f: &str) -> &str {
    f.rsplit(['/', '\\']).next().unwrap_or(f)
}

/// Writes the run to `reg` and reads back the line under the result. None when nothing was written.
pub fn record_in(reg: &Registry, t: &Trial) -> Option<Recorded> {
    if reg.add(t) <= 0 {
        return None;
    }
    let rows = reg.family(&t.family);
    let w = tried(&rows, "");
    let d = deflate(&latest_per_config(&rows));
    Some(Recorded {
        family: t.family.clone(),
        config: t.config.clone(),
        tried: w.all,
        tried_user: w.user,
        tried_agents: w.others,
        best_dsr: d.dsr.is_finite().then_some(d.dsr),
        best_is_this: d.best.config == t.config,
    })
}

/// A tester run recorded in the registry, its equity kept for the quant checks of that result (a few, newest last).
pub fn record(r: &RecordArg, strategy: &Params, pine_source: Option<&str>, result: &BtResult) -> Option<Recorded> {
    let t = trial_of(r, strategy, pine_source, result, chrono::Utc::now().timestamp())?;
    let rec = record_in(Registry::instance(), &t)?;
    keep_equity(&rec.family, &rec.config, &result.equity);
    Some(rec)
}

type Kept = (String, String, Arc<Vec<EquityPoint>>);
fn kept() -> &'static Mutex<VecDeque<Kept>> {
    static K: std::sync::OnceLock<Mutex<VecDeque<Kept>>> = std::sync::OnceLock::new();
    K.get_or_init(|| Mutex::new(VecDeque::new()))
}
fn keep_equity(family: &str, config: &str, e: &[EquityPoint]) {
    let mut k = kept().lock();
    k.retain(|(f, c, _)| !(f == family && c == config));
    k.push_back((family.into(), config.into(), Arc::new(e.to_vec())));
    while k.len() > 8 {
        k.pop_front();
    }
}
/// The equity of the recorded run `family`/`config` (the tester's last results).
pub fn kept_equity(family: &str, config: &str) -> Option<Arc<Vec<EquityPoint>>> {
    kept().lock().iter().rev().find(|(f, c, _)| f == family && c == config).map(|(_, _, e)| e.clone())
}

/// Every other strategy tried on this data, into the checks (Qt trials::withRegistry). No family: nothing.
pub fn with_registry(c: &mut Checks, base_equity: &[EquityPoint], family: &str, config: &str) {
    if family.is_empty() || config.is_empty() || base_equity.len() < 2 {
        return;
    }
    with_registry_checks(c, base_equity, family, config, Registry::instance(), 0);
}

/// A new quant-checks run: the one still running is told to stop. The flag of this one.
pub fn supersede() -> Arc<AtomicBool> {
    let mut cur = current().lock();
    if let Some(prev) = cur.take() {
        prev.store(true, Ordering::Relaxed);
    }
    let f = Arc::new(AtomicBool::new(false));
    *cur = Some(f.clone());
    f
}
/// Stops the running quant checks (the tester closed).
pub fn cancel_running() {
    if let Some(prev) = current().lock().take() {
        prev.store(true, Ordering::Relaxed);
    }
}
fn current() -> &'static Mutex<Option<Arc<AtomicBool>>> {
    static C: std::sync::OnceLock<Mutex<Option<Arc<AtomicBool>>>> = std::sync::OnceLock::new();
    C.get_or_init(|| Mutex::new(None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::backtest::Stats;

    fn result(n: usize, step: f64) -> BtResult {
        let mut r = BtResult::default();
        let mut v = 10000.0;
        for i in 0..n {
            v *= 1.0 + step * if i % 3 == 0 { -0.5 } else { 1.0 };
            r.equity.push(EquityPoint { time: 1_700_000_000 + i as i64 * 86400, value: v });
        }
        r.stats = Stats { net_profit_pct: (v / 10000.0 - 1.0) * 100.0, ..Default::default() };
        r
    }

    #[test]
    fn records_user_runs_and_counts_them() {
        let dir = std::env::temp_dir().join(format!("dw-tester-trials-{}", std::process::id()));
        let reg = Registry::new(&dir.join("trials.sqlite"));
        assert!(reg.ok());
        let arg = RecordArg { symbol: "BINANCE:BTCUSDT".into(), tf: "1D".into(), ..Default::default() };
        let s1: Params = serde_json::from_value(json!({ "entryLong": [{ "left": "close", "op": ">", "right": 1 }] })).unwrap();
        let s2: Params = serde_json::from_value(json!({ "entryLong": [{ "left": "close", "op": "<", "right": 1 }] })).unwrap();
        let t1 = trial_of(&arg, &s1, None, &result(120, 0.004), 1000).unwrap();
        assert_eq!(t1.family, "bt|BINANCE:BTCUSDT|86400");
        assert_eq!(t1.origin, "user");
        assert_eq!(t1.place, "Charts › Tester");
        assert_eq!(t1.detail["bars"], json!(120));
        let r1 = record_in(&reg, &t1).unwrap();
        assert_eq!((r1.tried, r1.tried_user, r1.tried_agents), (1, 1, 0));
        assert!(r1.best_is_this);
        // an agent's try on the same data, then a second user strategy
        let mut ta = trial_of(&arg, &s2, None, &result(120, 0.001), 1001).unwrap();
        ta.origin = "agent".into();
        ta.config = "agentcfg".into();
        assert!(reg.add(&ta) > 0);
        let t2 = trial_of(&RecordArg { replay: true, ..arg.clone() }, &s2, None, &result(120, 0.002), 1002).unwrap();
        assert_eq!(t2.place, "Charts › Tester (bar replay)");
        let r2 = record_in(&reg, &t2).unwrap();
        assert_eq!((r2.tried, r2.tried_user, r2.tried_agents), (3, 2, 1));
        assert!(!r2.best_is_this, "the first run's equity grows faster");
        // the same setup again is the same try
        let r3 = record_in(&reg, &trial_of(&arg, &s1, None, &result(120, 0.004), 1003).unwrap()).unwrap();
        assert_eq!(r3.tried, 3);
        // Pine: its source's fingerprint, its file's name
        let tp = trial_of(&RecordArg { pine_file: "dir/My strat.pine".into(), ..arg.clone() }, &Params::new(), Some("//@version=5\nstrategy('x')"), &result(50, 0.003), 1004).unwrap();
        assert_eq!(tp.label, "Pine: My strat.pine");
        assert_eq!(tp.config, pine_config("//@version=5\nstrategy('x')"));
        // nothing to record
        assert!(trial_of(&arg, &s1, None, &result(1, 0.0), 1).is_none());
        assert!(trial_of(&RecordArg { tf: "bad".into(), ..arg.clone() }, &s1, None, &result(10, 0.01), 1).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_run_supersedes_the_previous() {
        let a = supersede();
        let b = supersede();
        assert!(a.load(Ordering::Relaxed));
        assert!(!b.load(Ordering::Relaxed));
        cancel_running();
        assert!(b.load(Ordering::Relaxed));
    }

    #[test]
    fn keeps_the_last_equities() {
        for i in 0..10 {
            keep_equity("f", &format!("c{i}"), &[EquityPoint { time: i, value: 1.0 }]);
        }
        assert!(kept_equity("f", "c0").is_none());
        assert_eq!(kept_equity("f", "c9").unwrap()[0].time, 9);
    }
}
