// Port of tests/trials (trials_tests.cpp, agenteval_tests.cpp): the append-only registry and its figures.
use dw_charts::core::backtest::EquityPoint;
use dw_charts::core::quant;
use dw_charts::trials::agent_eval::{parse_decision, parse_monthly, probe, score, Decision, Prices};
use dw_charts::trials::*;
use serde_json::json;
use std::collections::HashMap;
use std::path::PathBuf;

fn temp_db(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dw-charts-trials-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("trials.sqlite")
}
fn bt(config: &str, sr: f64, origin: &str, who: &str) -> Trial {
    Trial {
        at: 1763600000,
        kind: "backtest".into(),
        origin: origin.into(),
        who: who.into(),
        family: backtest_family("BINANCE:BTCUSDT", 3600),
        config: config.into(),
        label: format!("rules: {config}"),
        market: "BINANCE:BTCUSDT".into(),
        timeframe: "1h".into(),
        n: 500,
        sr,
        ..Default::default()
    }
}
fn user(config: &str, sr: f64) -> Trial {
    bt(config, sr, "user", "")
}

#[test]
fn registry_written_read_back_never_changed() {
    let path = temp_db("rw");
    let reg = Registry::new(&path);
    assert!(reg.ok());
    let mut t = user("aaa", 0.05);
    t.daily = vec![0.01, -0.02, 0.0, 0.125];
    t.day0 = 20400;
    let id = reg.add(&t);
    assert!(id > 0);
    let rows = reg.family(&t.family);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].config, "aaa");
    assert!((rows[0].sr - 0.05).abs() < 1e-12);
    assert!(rows[0].daily.is_empty());
    let (d, day0) = reg.daily(id);
    assert_eq!(day0, 20400);
    assert_eq!(d, t.daily);
    {
        let db = rusqlite::Connection::open(&path).unwrap();
        assert!(db.execute("UPDATE trials SET sr = 9 WHERE id = 1", []).is_err());
        assert!(db.execute("DELETE FROM trials", []).is_err());
        let (n, max): (i64, f64) = db.query_row("SELECT COUNT(*), MAX(sr) FROM trials", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(n, 1);
        assert!((max - 0.05).abs() < 1e-12);
    }
    assert_eq!(Registry::new(&path).count(), 1);
}

#[test]
fn registry_ml_run_is_one_try() {
    let reg = Registry::new(&temp_db("ml"));
    let t = Trial {
        kind: "ml".into(),
        origin: "user".into(),
        family: "ml|BTC/USDT · 1h\x1fsupervised · classification of direction close, 1 row(s) ahead".into(),
        config: "cfg1".into(),
        r#ref: "20261120-101010".into(),
        ..Default::default()
    };
    let (a, b) = (reg.add(&t), reg.add(&t));
    assert!(a > 0);
    assert_eq!(a, b);
    assert_eq!(reg.count(), 1);
    assert!(reg.has_ref("20261120-101010"));
    assert_eq!(reg.refs("ml"), vec!["20261120-101010".to_string()]);
    assert_eq!(reg.configs_by_family("ml").get(&t.family).map(|s| s.len()), Some(1));
}

#[test]
fn registry_latest_row_per_setup_first_tried_order() {
    let reg = Registry::new(&temp_db("latest"));
    reg.add(&user("A", 0.01));
    reg.add(&bt("B", 0.02, "agent", "environment 1 · Claude Code"));
    reg.add(&user("A", 0.03));
    let rows = reg.family(&backtest_family("BINANCE:BTCUSDT", 3600));
    assert_eq!(rows.len(), 3);
    let latest = latest_per_config(&rows);
    assert_eq!(latest.len(), 2);
    assert_eq!(latest[0].config, "A");
    assert!((latest[0].sr - 0.03).abs() < 1e-12);
    assert_eq!(latest[1].config, "B");
    let f = reg.families("backtest");
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].configs, 2);
    assert_eq!(f[0].timeframe, "1h");
}

#[test]
fn registry_many_threads_all_kept() {
    let reg = std::sync::Arc::new(Registry::new(&temp_db("threads")));
    let hs: Vec<_> = (0..4)
        .map(|k| {
            let reg = reg.clone();
            std::thread::spawn(move || {
                for i in 0..25 {
                    reg.add(&user(&format!("t{k}-{i}"), 0.01 * i as f64));
                }
            })
        })
        .collect();
    for h in hs {
        h.join().unwrap();
    }
    assert_eq!(reg.count(), 100);
    assert_eq!(latest_per_config(&reg.family(&backtest_family("BINANCE:BTCUSDT", 3600))).len(), 100);
}

#[test]
fn stats_sharpe_and_daily_returns() {
    let t0 = 1763503200i64;
    let mut v = 10000.0;
    let mut rets = vec![];
    let mut e = vec![];
    for i in 0..27 {
        if i > 0 {
            let r = 0.001 * ((i % 5) - 2) as f64;
            rets.push(r);
            v *= 1.0 + r;
        }
        e.push(EquityPoint { time: t0 + i * 3600, value: v });
    }
    let mut t = Trial::default();
    set_returns(&mut t, &e);
    assert_eq!(t.n, 26);
    assert!((t.sr - quant::sharpe(&rets)).abs() < 1e-12);
    assert!((t.sharpe - t.sr * (365.0f64 * 24.0).sqrt()).abs() < 1e-9);
    assert_eq!((t.from, t.to, t.day0), (t0, t0 + 26 * 3600, t0 / 86400));
    assert_eq!(t.daily.len(), 3);
    assert!((t.daily[0] as f64 - (e[1].value / e[0].value - 1.0)).abs() < 1e-6);
    assert!((t.daily[1] as f64 - (e[25].value / e[1].value - 1.0)).abs() < 1e-6);
    assert!((t.daily[2] as f64 - (e[26].value / e[25].value - 1.0)).abs() < 1e-6);
}

#[test]
fn stats_deflated_sharpe_stricter_with_tries() {
    let one = vec![user("A", 0.08)];
    let d1 = deflate(&one);
    assert!(d1.ok);
    assert_eq!(d1.tries, 1);
    assert!(d1.sr0.abs() < 1e-12);
    assert!((d1.dsr - psr_of(0.08, 500.0, 0.0, 3.0, 0.0)).abs() < 1e-12);
    let mut many = one.clone();
    for i in 0..19 {
        many.push(user(&format!("N{i}"), 0.004 * (i as f64 - 9.0)));
    }
    let d20 = deflate(&many);
    assert_eq!(d20.tries, 20);
    assert_eq!(d20.best.config, "A");
    assert!(d20.sr0 > 0.0);
    let srs: Vec<f64> = many.iter().map(|t| t.sr).collect();
    let m = quant::moments(&srs);
    let var = m.sd * m.sd * 20.0 / 19.0;
    assert!((d20.sr0 - quant::expected_max_sharpe(20.0, var)).abs() < 1e-12);
    assert!((d20.dsr - psr_of(0.08, 500.0, 0.0, 3.0, d20.sr0)).abs() < 1e-12);
    assert!(d20.dsr < d1.dsr);
    assert!(!deflate(&[]).ok);
}

#[test]
fn stats_who_tried_what() {
    let rows = vec![
        user("A", 0.1),
        bt("B", 0.1, "agent", "environment 2 · Claude Code"),
        bt("B", 0.1, "agent", "environment 2 · opencode"),
        bt("C", 0.1, "agent", "environment 3 · Claude Code"),
        bt("A", 0.1, "agent", "environment 3 · Claude Code"),
    ];
    let w = tried(&rows, "environment 2 · ");
    assert_eq!((w.all, w.user, w.me, w.others), (3, 1, 1, 2));
    assert_eq!(tried(&rows, "").others, 3);
}

#[test]
fn stats_fingerprint_ignores_name() {
    let a = json!({"entryLong": [{"left": "close", "op": ">", "right": "e"}], "name": "mine"});
    let mut b = a.clone();
    b["name"] = json!("other");
    let (pa, pb) = (a.as_object().unwrap().clone(), b.as_object().unwrap().clone());
    assert_eq!(strategy_config(&pa), strategy_config(&pb));
    b["stopLossPct"] = json!(2);
    assert_ne!(strategy_config(&pa), strategy_config(b.as_object().unwrap()));
    assert_eq!(strategy_config(&pa).len(), 12);
}

fn daily_series(days: usize, edge: f64, seed: u32) -> Vec<f32> {
    let mut x = seed;
    (0..days)
        .map(|_| {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            (edge + ((x >> 8) as f64 / (1u32 << 24) as f64 - 0.5) * 0.02) as f32
        })
        .collect()
}

#[test]
fn pbo_across_tries() {
    let d0 = 20000;
    let me = daily_series(80, 0.0, 1);
    assert!(pbo_across(d0, &me, &[]).is_none());
    assert!(pbo_across(d0, &daily_series(30, 0.0, 1), &[(d0, daily_series(30, 0.0, 2)), (d0, daily_series(30, 0.0, 3))]).is_none());
    assert!(pbo_across(d0, &me, &[(d0, daily_series(80, 0.0, 2)), (d0 + 40, daily_series(80, 0.0, 3))]).is_none());
    let p = pbo_across(d0, &me, &[(d0, daily_series(80, 0.0, 2)), (d0 - 5, daily_series(90, 0.0, 3)), (d0, daily_series(80, 0.0, 4))]).unwrap();
    assert_eq!((p.strategies, p.days, p.pbo.splits), (4, 80, 70));
    let good = pbo_across(d0, &daily_series(160, 0.004, 1), &[(d0, daily_series(160, 0.0, 2)), (d0, daily_series(160, 0.0, 3)), (d0, daily_series(160, 0.0, 4))]).unwrap();
    assert!(good.pbo.pbo < 0.1);
}

fn equity_of(day0: i64, d: &[f32]) -> Vec<EquityPoint> {
    let mut e = vec![EquityPoint { time: day0 * 86400, value: 10000.0 }];
    let mut v = 10000.0f64;
    for (i, x) in d.iter().enumerate() {
        v *= 1.0 + *x as f64;
        e.push(EquityPoint { time: (day0 + i as i64) * 86400 + 86399, value: v });
    }
    e
}

#[test]
fn quant_checks_with_the_registry_count_the_other_strategies_and_gate_pbo_across_them() {
    let reg = Registry::new(&temp_db("withreg"));
    let d0 = 20000;
    let fam = backtest_family("BINANCE:BTCUSDT", 86400);
    for k in 0..4u32 {
        let mut t = user(&format!("other{k}"), 0.0);
        t.family = fam.clone();
        set_returns(&mut t, &equity_of(d0, &daily_series(120, 0.0005 * k as f64, 10 + k)));
        reg.add(&t);
    }
    let mut me = user("me", 0.0);
    me.family = fam.clone();
    let eq = equity_of(d0, &daily_series(120, 0.001, 99));
    set_returns(&mut me, &eq);
    reg.add(&me); // its own row is left out of the others
    let gate = || quant::Gate { key: "dsr".into(), label: "Deflated Sharpe".into(), value: "old".into(), pass: false };
    let mut c = quant::Checks { trial_sharpes: vec![0.05, 0.02, -0.01], base_sharpe: me.sharpe, gates: vec![gate()], ..Default::default() };
    with_registry_checks(&mut c, &eq, &fam, "me", &reg, 0);
    assert_eq!(c.trials, 7);
    assert!(c.gates[0].value.contains("after 7 tries on this data: 3 nearby settings and 4 other strategies"), "{}", c.gates[0].value);
    assert_eq!(c.gates.len(), 2);
    assert_eq!(c.gates[1].key, "pbo_tries");
    assert!(c.gates[1].value.contains("of the 5 strategies"), "{}", c.gates[1].value);
    assert_eq!(c.passed, c.gates.iter().filter(|g| g.pass).count() as i64);
    // alone on its data: nothing changes
    let mut alone = quant::Checks { gates: vec![gate()], ..Default::default() };
    with_registry_checks(&mut alone, &eq, &backtest_family("BINANCE:ETHUSDT", 86400), "me", &reg, 0);
    assert_eq!(alone.gates.len(), 1);
    assert_eq!(alone.gates[0].value, "old");
}

// ------------------------------------------------------------------------------------------------ agent eval

#[test]
fn agent_eval_last_decision_line() {
    assert_eq!(parse_decision("I think it goes up.\nDECISION: LONG"), Some(1));
    assert_eq!(parse_decision("End with DECISION: LONG, SHORT or FLAT … weak signal.\n**DECISION: FLAT**"), Some(0));
    assert_eq!(parse_decision("decision : short"), Some(-1));
    assert_eq!(parse_decision("I would buy here."), None);
    assert_eq!(parse_decision("DECISION: MAYBE"), None);
}

#[test]
fn agent_eval_scored_against_references() {
    let price = |t: i64| 100.0 * 1.01f64.powi((t / 3600) as i32);
    let pr = Prices { close_at: Box::new(move |t| if t < 0 { None } else { Some(price(t)) }), sma_at: Box::new(move |t| Some(price(t) * 0.9)) };
    let h = 4 * 3600;
    let r = 1.01f64.powi(4) - 1.0;
    let cost = 0.001;
    let dec = |t: i64, repeat: i64, pos: i32, parsed: bool, ml: i32, ml_known: bool| Decision { t, repeat, pos, parsed, ml, ml_known };
    let d = vec![dec(10 * 3600, 0, 1, true, 0, false), dec(20 * 3600, 0, -1, true, 1, true), dec(30 * 3600, 0, 0, false, 0, false), dec(40 * 3600, 1, 1, true, 1, true)];
    let s = score(&d, &pr, h, cost, 25 * 3600);
    let near = |a: f64, b: f64| (a - b).abs() < 1e-12;
    assert_eq!(s.decisions, 4);
    assert_eq!(s.all.agent.n, 4);
    assert!(near(s.all.agent.total, (r - 2.0 * cost) + (-r - 2.0 * cost) + (r - 2.0 * cost)));
    assert!(near(s.all.buy_hold.total, 4.0 * (r - 2.0 * cost)));
    assert!(near(s.all.trend.total, 4.0 * (r - 2.0 * cost)));
    assert!(near(s.all.flat.total, 0.0));
    assert_eq!(s.all.ml.n, 2);
    assert!(near(s.all.ml.total, 2.0 * (r - 2.0 * cost)));
    assert_eq!(s.all.unparsed, 1);
    assert!(near(s.all.agent.exposure, 0.75));
    assert!(near(s.all.agent.hit, 2.0 / 3.0));
    assert_eq!((s.a.agent.n, s.b.agent.n, s.repeats), (2, 2, 2));
    assert!(near(s.repeat_totals[1], r - 2.0 * cost));
    assert!(s.all.vs_buy_hold.mean_diff < 0.0);
    assert!(s.all.vs_buy_hold.p.is_nan());
    assert_eq!(score(&[dec(-3600, 0, 1, true, 0, false)], &pr, h, cost, 0).skipped, 1);
}

#[test]
fn agent_eval_knowledge_probe() {
    let claude = parse_monthly("2024-01: ~42 580\n2025-10: ~109\u{202f}600 (souvenir peu sûr)\n2025-11: ≈ $90,400\n2025-12: unknown");
    assert_eq!(claude.len(), 3);
    assert_eq!(claude["2024-01"], 42580.0);
    assert_eq!(claude["2025-10"], 109600.0);
    assert_eq!(claude["2025-11"], 90400.0);
    let said = parse_monthly("2025-11: 91,250\n2025-12: $87 500\n2026-01: 95000\n2026-02: unknown\n2026-03: 60000");
    assert_eq!(said.len(), 4);
    assert_eq!(said["2025-12"], 87500.0);
    let truth: HashMap<String, f64> = [("2025-11", 90000.0), ("2025-12", 88000.0), ("2026-01", 94000.0), ("2026-02", 80000.0), ("2026-03", 85000.0)]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
    let p = probe(&said, &truth, 10.0);
    assert_eq!(p.months.len(), 5);
    assert_eq!(p.last_known, "2026-01");
    assert!(!p.months[3].known);
    assert!(!p.months[4].known);
    assert_eq!(p.frontier, 1769904000);
    let guess: HashMap<String, f64> = [("2025-11", 50000.0), ("2025-12", 87000.0), ("2026-01", 50000.0)].into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    assert!(probe(&guess, &truth, 10.0).last_known.is_empty());
}
