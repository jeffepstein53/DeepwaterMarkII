//! tests/ml/compare_tests.cpp ported, plus the data sets, the catalogue, the sandbox profile and the comparison report.
use crate::compare::*;
use crate::datasets as ds;

fn tmp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("dw-ml-test-{}-{name}", std::process::id()));
    let _ = std::fs::create_dir_all(&d);
    d
}

#[test]
fn balanced_accuracy_is_the_mean_of_each_classes_share() {
    // class 1: 3 of 4 right; class 0: 1 of 2 right → (0.75 + 0.5) / 2
    let a = [1.0, 1.0, 1.0, 1.0, 0.0, 0.0];
    let p = [1.0, 1.0, 1.0, 0.0, 0.0, 1.0];
    assert!((balanced_accuracy(&a, &p) - 0.625).abs() < 1e-12);
    assert!((balanced_accuracy(&a, &[1.0; 6]) - 0.5).abs() < 1e-12);
    assert!((mean_abs_error(&[1.0, 2.0, 3.0], &[1.0, 3.0, 5.0]) - 1.0).abs() < 1e-12);
}

#[test]
fn predictions_are_read_by_column_name_bad_rows_left_out() {
    let f = tmp("preds").join("predictions.csv");
    std::fs::write(&f, "date,actual,predicted,probability\n2026-01-01,1,1,0.7\n2026-01-02,0,1,0.6\nbroken\n2026-01-03,nan,1,0.5\n2026-01-04,1,0,0.4\n").unwrap();
    let p = read_predictions(&f.to_string_lossy());
    assert!(p.ok());
    assert_eq!(p.actual.len(), 3);
    assert_eq!(p.dates[2], "2026-01-04");
    assert_eq!(p.predicted[2], 0.0);
}

#[test]
fn common_rows_matched_by_date_in_the_first_runs_order() {
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    let c = common_rows(&s(&["d1", "d2", "d3", "d4"]), &s(&["d4", "d2", "d9"]));
    assert_eq!(c.ia, vec![1, 3]);
    assert_eq!(c.ib, vec![1, 0]);
}

#[test]
fn mt19937_is_the_standard_engine() {
    // the 10000th output of a default-seeded std::mt19937 is 4123659995 (C++ standard, [rand.predef])
    let mut g = Mt19937::new(5489);
    let mut v = 0;
    for _ in 0..10000 {
        v = g.next_u32();
    }
    assert_eq!(v, 4123659995);
    // uniform draws stay in range
    let mut g = Mt19937::new(1);
    for _ in 0..1000 {
        let x = g.uniform(0, 6);
        assert!((0..=6).contains(&x));
    }
}

#[test]
fn uniform_draws_are_libcxx_ones() {
    // printed by clang++ (libc++, macOS: the Qt app's build): std::mt19937 r(12345); std::uniform_int_distribution<int>(0, hi)
    let want: [(i32, [i32; 6]); 6] = [
        (395, [285, 129, 382, 357, 34, 29]),
        (1, [0, 1, 1, 1, 0, 1]),
        (7, [2, 5, 5, 1, 4, 1]),
        (1000, [482, 485, 285, 129, 420, 425]),
        (65536, [2177, 4094, 28005, 16930, 47873, 27766]),
        (99999, [86498, 77285, 2177, 85412, 4094, 86398]),
    ];
    for (hi, w) in want {
        let mut g = Mt19937::new(12345);
        let got: Vec<i32> = (0..6).map(|_| g.uniform(0, hi)).collect();
        assert_eq!(got, w.to_vec(), "hi {hi}");
    }
}

#[test]
fn paired_test_the_same_predictions_do_not_differ() {
    let mut rng = Mt19937::new(1);
    let (mut a, mut p) = (vec![], vec![]);
    for _ in 0..500 {
        a.push((rng.next_u32() % 2) as f64);
        p.push((rng.next_u32() % 2) as f64);
    }
    let r = paired_bootstrap(&a, &p, &p, true, 5, 1000, 12345);
    assert_eq!(r.diff, 0.0);
    assert_eq!(r.p, 1.0);
}

#[test]
fn paired_test_a_better_classifier_is_significant_a_coin_flip_is_not() {
    let mut rng = Mt19937::new(7);
    let n = 800;
    let (mut a, mut good, mut coin) = (vec![], vec![], vec![]);
    let majority = vec![1.0; n];
    for _ in 0..n {
        let y = (rng.next_u32() % 2) as f64;
        a.push(y);
        good.push(if rng.next_u32() % 100 < 70 { y } else { 1.0 - y });
        coin.push((rng.next_u32() % 2) as f64);
    }
    let g = paired_bootstrap(&a, &good, &majority, true, 5, 1000, 12345);
    assert!(g.diff > 0.15);
    assert!(g.p < 0.01);
    let c = paired_bootstrap(&a, &coin, &majority, true, 5, 1000, 12345);
    assert!(c.diff.abs() < 0.06);
    assert!(c.p > 0.05);
}

fn normal(g: &mut Mt19937) -> f64 {
    let u1 = (g.next_u32() as f64 + 1.0) / 4294967297.0;
    let u2 = g.next_u32() as f64 / 4294967296.0;
    (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos()
}

#[test]
fn paired_test_on_values_lower_error_is_the_better_side() {
    let mut rng = Mt19937::new(3);
    let (mut a, mut close, mut far) = (vec![], vec![], vec![]);
    for _ in 0..600 {
        let y = normal(&mut rng);
        a.push(y);
        close.push(y + 0.3 * normal(&mut rng));
        far.push(y + 1.0 * normal(&mut rng));
    }
    let r = paired_bootstrap(&a, &close, &far, false, 5, 1000, 12345);
    assert!(r.score_a > r.score_b);
    assert!(r.diff > 0.0);
    assert!(r.p < 0.01);
    let back = paired_bootstrap(&a, &far, &close, false, 5, 1000, 12345);
    assert!(back.diff < 0.0);
    assert!(back.p < 0.01);
    assert_eq!(paired_bootstrap(&a, &close, &far, false, 5, 1000, 12345).p, r.p);
}

#[test]
fn many_tries_bonferroni_capped_at_one() {
    assert!((adjusted(0.01, 14) - 0.14).abs() < 1e-12);
    assert_eq!(adjusted(0.2, 14), 1.0);
    assert!((adjusted(0.03, 0) - 0.03).abs() < 1e-12);
}

#[test]
fn predictions_with_their_references() {
    let f = tmp("refs").join("predictions.csv");
    std::fs::write(&f, "date,actual,predicted,probability,no_skill,persistence\n2026-01-01,1,1,0.7,1,\n2026-01-02,0,1,0.6,1,0.0\n").unwrap();
    let p = read_predictions(&f.to_string_lossy());
    assert!(p.ok());
    assert_eq!(p.no_skill.len(), 2);
    assert_eq!(p.persistence.len(), 2);
    assert!(p.persistence[0].is_nan());
    assert_eq!(p.persistence[1], 0.0);
    assert_eq!(p.no_skill[1], 1.0);
}

#[test]
fn row_scores_mean_is_the_balanced_accuracy() {
    let act = [1.0, 1.0, 1.0, 0.0, 1.0, 0.0, 1.0, 1.0];
    let pred = [1.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0];
    let r = row_scores(&act, &pred, true);
    let mean: f64 = r.iter().sum::<f64>() / r.len() as f64;
    assert!((mean - balanced_accuracy(&act, &pred)).abs() < 1e-12);
    let v = row_scores(&[1.0, 2.0], &[1.5, 1.0], false);
    assert!((v[0] + 0.5).abs() < 1e-12);
    assert!((v[1] + 1.0).abs() < 1e-12);
}

#[test]
fn pbo_needs_three_setups_and_is_low_when_one_is_better() {
    let noisy = |n: usize, edge: f64, seed: u32| {
        let mut g = Mt19937::new(seed);
        (0..n).map(|_| if (g.next_u32() as f64 / 4294967296.0) < 0.5 + edge { 1.0 } else { 0.0 }).collect::<Vec<f64>>()
    };
    assert_eq!(pbo(&[noisy(200, 0.0, 1), noisy(200, 0.0, 2)], 8).splits, 0);
    assert_eq!(pbo(&[noisy(60, 0.0, 1), noisy(60, 0.0, 2), noisy(60, 0.0, 3)], 8).splits, 0);
    let good = pbo(&[noisy(1600, 0.15, 1), noisy(1600, 0.0, 2), noisy(1600, 0.0, 3), noisy(1600, 0.0, 4)], 8);
    assert_eq!(good.splits, 70);
    assert_eq!(good.setups, 4);
    assert!(good.pbo < 0.05);
    let mut sum = 0.0;
    for rep in 0..30u32 {
        let luck: Vec<Vec<f64>> = (0..10u32).map(|k| noisy(400, 0.0, 1000 * rep + k)).collect();
        sum += pbo(&luck, 8).pbo;
    }
    assert!(sum / 30.0 > 0.35 && sum / 30.0 < 0.75);
}

// ------------------------------------------------------------------------------------------------ data sets
#[test]
fn dataset_ids_and_evaluation_moment() {
    let s = ds::DatasetSpec { kind: ds::SourceKind::Prices, key: "EURUSD".into(), interval: "1d".into(), ..Default::default() };
    assert_eq!(s.id(), "prices-eurusd-1d");
    let m = ds::DatasetSpec { kind: ds::SourceKind::TechnicalData, key: "BINANCE:BTCUSDT".into(), interval: "1h".into(), rows: 123, order_flow: true, as_of: 1_763_000_000, ..Default::default() };
    assert_eq!(m.id(), "technical-data-binance_btcusdt-1h-50000-of-asof-202511130213");
    assert_eq!(ds::dataset_as_of(&m.id()), 1_762_999_980);
    assert_eq!(ds::dataset_as_of("prices-eurusd-1d.csv"), 0);
    assert_eq!(ds::DatasetSpec { kind: ds::SourceKind::Cot, key: "GOLD".into(), ..Default::default() }.id(), "cot-gold");
    assert_eq!(ds::snap_technical_data_rows(0), 200_000);
    assert_eq!(ds::snap_technical_data_rows(60_000), 200_000);
    assert_eq!(ds::snap_technical_data_rows(2_000_000), 1_000_000);
    // never a path out of the folder
    assert!(!ds::dataset_by_id("../x").ok());
    assert!(!ds::dataset_by_id("a.b").ok());
}

#[test]
fn describe_finds_dates_numbers_and_quotes() {
    let f = tmp("describe").join("mine.csv");
    std::fs::write(&f, "Date,price,\"name, long\",label\n2020-01-01,1.5,\"a, b\",x\n\n2020-01-02,2,c,y\n2020-01-03,3,d,3\n").unwrap();
    let d = ds::describe(&f.to_string_lossy(), "t", "s");
    assert!(d.ok(), "{}", d.error);
    assert_eq!(d.date_column, "Date");
    assert_eq!(d.rows, 3);
    assert_eq!(d.first, "2020-01-01");
    assert_eq!(d.last, "2020-01-03");
    assert_eq!(d.numeric, vec!["price".to_string()]);
    assert_eq!(ds::csv_cells("a, \"b,c\" ,d"), vec!["a", "b,c", "d"]);
    let last = ds::last_lines(&f.to_string_lossy(), 2);
    assert_eq!(last, vec!["2020-01-02,2,c,y".to_string(), "2020-01-03,3,d,3".to_string()]);
    assert_eq!(ds::last_lines(&f.to_string_lossy(), 10).len(), 3);
}

#[test]
fn price_features_from_past_bars_only() {
    let bars: Vec<dw_market::candles::Bar> =
        (0..250).map(|i| dw_market::candles::Bar { t: 1_600_000_000 + i * 86400, o: 100.0 + i as f64, h: 102.0 + i as f64, l: 99.0 + i as f64, c: 101.0 + i as f64, v: 0.0 }).collect();
    let (cols, rows) = ds::price_table_for_test(&bars);
    assert!(!cols.contains(&"volume".to_string()));
    let ret1 = cols.iter().position(|c| c == "ret_1").unwrap();
    let rsi = cols.iter().position(|c| c == "rsi_14").unwrap();
    let ma200 = cols.iter().position(|c| c == "ma200_dist").unwrap();
    assert!(rows[0][ret1].is_nan());
    assert!(((rows[1][ret1]) - (102.0 / 101.0 - 1.0) * 100.0).abs() < 1e-9);
    assert!(rows[13][rsi].is_nan());
    assert_eq!(rows[14][rsi], 100.0); // only gains
    assert!(rows[198][ma200].is_nan());
    assert!(rows[199][ma200].is_finite());
}

#[test]
fn catalogue_and_families() {
    use crate::catalog::*;
    assert_eq!(algos().len(), 25);
    assert_eq!(algos_for(0).len(), 8);
    assert_eq!(algos_for(1).len(), 8);
    assert_eq!(family_of("semi_supervised"), 2);
    assert_eq!(family_id(4), "reinforcement");
    assert_eq!(family_of("other"), -1);
    let mlp = algo_by_id("mlp");
    assert_eq!(mlp.params[0].kind, 's');
    assert_eq!(mlp.params[0].text, "64,32");
    assert!(algo_by_id("nope").id.is_empty());
    assert_eq!(algo_by_id("dqn").needs, "torch");
}

// the seatbelt profile is the macOS sandbox (sandbox-exec); Windows has no such profile (and writes paths as \\?\…)
#[cfg(unix)]
#[test]
fn sandbox_profile_grants_only_the_work_folder_for_writing() {
    let work = tmp("sb-work");
    let script = tmp("sb").join("train.py");
    std::fs::write(&script, "#").unwrap();
    let p = crate::runs::sandbox_profile(&work, &script, "");
    assert!(p.starts_with("(version 1)\n(deny default)"));
    let writes: Vec<&str> = p.lines().filter(|l| l.contains("file-write")).collect();
    assert_eq!(writes.len(), 1);
    assert!(writes[0].contains(&*work.canonicalize().unwrap().to_string_lossy()));
    assert!(p.contains(&*script.canonicalize().unwrap().to_string_lossy()));
    assert!(!p.contains("network"));
}

/// Needs a profile with an installed environment (DW_PROFILE=… cargo test -p dw-ml sandbox_refuses -- --ignored):
/// inside the trainer's sandbox, Python may write its work folder and nothing else.
#[test]
#[ignore]
fn sandbox_refuses_network_home_and_processes() {
    if !cfg!(target_os = "macos") {
        return;
    }
    let py = crate::environment::python();
    assert!(py.exists(), "no environment in this profile");
    let work = dw_core::paths::data("ml/sandbox-test");
    let script = work.join("probe.py");
    let home = std::env::var("HOME").unwrap_or_default();
    std::fs::write(
        &script,
        format!(
            r#"import os, socket, subprocess, sys
def t(name, f):
    try: f(); print(name, "ALLOWED")
    except Exception as e: print(name, "refused")
t("write-work", lambda: open(sys.argv[1] + "/ok.txt", "w").write("x"))
t("read-prefs", lambda: os.listdir("{home}/Library/Preferences"))
t("write-home", lambda: open("{home}/dw-sandbox-test.txt", "w").write("x"))
t("network", lambda: socket.create_connection(("1.1.1.1", 443), timeout=3))
t("process", lambda: subprocess.run(["/bin/sh", "-c", "true"], check=True))
"#
        ),
    )
    .unwrap();
    // the script sits in the work folder: the profile grants it (as train.py is granted)
    let prof = crate::runs::sandbox_profile(&work, &script, "");
    let out = std::process::Command::new("/usr/bin/sandbox-exec").args(["-p", &prof, &py.to_string_lossy(), "-I", &script.to_string_lossy(), &work.to_string_lossy()]).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    println!("{text}{}", String::from_utf8_lossy(&out.stderr));
    assert!(text.contains("write-work ALLOWED"));
    for k in ["read-prefs", "write-home", "network", "process"] {
        assert!(text.contains(&format!("{k} refused")), "{k}: {text}");
    }
}

fn run_with(id: &str, dataset: &str, job: serde_json::Value, result: serde_json::Value, preds: Option<&str>) -> crate::runs::Run {
    let dir = tmp(&format!("run-{id}"));
    if let Some(p) = preds {
        std::fs::write(dir.join("predictions.csv"), p).unwrap();
    }
    let mut r = empty_run();
    r.id = id.into();
    r.dir = dir.to_string_lossy().to_string();
    r.work = r.dir.clone();
    r.dataset = dataset.into();
    r.created = format!("2026-11-20T10:00:{:02}", id.len());
    r.job = job;
    r.result = result;
    r.state = crate::runs::RunState::Done;
    r
}
fn empty_run() -> crate::runs::Run {
    crate::runs::Run {
        id: String::new(),
        dir: String::new(),
        name: String::new(),
        dataset: String::new(),
        work: String::new(),
        by: String::new(),
        data_path: String::new(),
        created: String::new(),
        created_at: None,
        job: serde_json::json!({}),
        result: serde_json::json!({}),
        state: crate::runs::RunState::Done,
        stage: String::new(),
        error: String::new(),
        pct: 100.0,
        curve: String::new(),
        points: vec![],
        points_read: true,
    }
}

#[test]
fn comparison_same_market_ranks_and_says_why() {
    use crate::comparison::*;
    use serde_json::json;
    let mut g = Mt19937::new(9);
    let (mut good, mut poor) = (String::from("date,actual,predicted,probability,no_skill,persistence\n"), String::from("date,actual,predicted,probability,no_skill,persistence\n"));
    for i in 0..400 {
        let y = (g.next_u32() % 2) as f64;
        let gp = if g.next_u32() % 100 < 75 { y } else { 1.0 - y };
        let pp = (g.next_u32() % 2) as f64;
        let pers = (g.next_u32() % 2) as f64;
        good += &format!("2025-01-{:02}T{:02},{y},{gp},0.5,1,{pers}\n", i / 24 + 1, i % 24);
        poor += &format!("2025-01-{:02}T{:02},{y},{pp},0.5,1,{pers}\n", i / 24 + 1, i % 24);
    }
    let job = |algo: &str| json!({"family": "supervised", "algorithm": algo, "target": "close", "target_transform": "direction", "horizon": 1, "params": {}, "features": ["ret_1"], "test_size": 0.2});
    let res = |ba: f64| json!({"family": "supervised", "task": "classification", "test": {"balanced_accuracy": ba}, "baseline": {"balanced_accuracy": 0.5, "class": 1}, "test_period": ["2025-01-01", "2025-01-17"], "data": {"sha256": "abcdef1234567890"}, "test_rows": 400});
    let a = run_with("r-good", "EUR/USD · 1d", job("hist_gb"), res(0.75), Some(&good));
    let b = run_with("r-poor", "EUR/USD · 1d", job("knn"), res(0.5), Some(&poor));
    let inp = Input { items: vec![item_of(&a), item_of(&b)], tries: Default::default(), left_out: vec![] };
    assert_eq!(inp.items[0].question, "supervised · classification of direction close, 1 row(s) ahead");
    assert_eq!(inp.items[0].setup, "supervised|hist_gb|{}|ret_1|0|0.200|supervised · classification of direction close, 1 row(s) ahead");
    let rep = build(&inp);
    assert_eq!(rep.groups.len(), 1);
    let gr = &rep.groups[0];
    assert_eq!(gr.mode, Mode::SameMarket);
    assert_eq!(gr.rows[0].id, "r-good");
    assert!(gr.rows[0].adj_p < 0.05);
    assert!(gr.top_p < 0.05);
    assert_eq!(gr.verdict, Verdict::BeatsBoth);
    let text = to_text(&rep);
    assert!(text.contains("== SAME MARKET · EUR/USD · 1d · supervised · classification of direction close"));
    assert!(text.contains("verdict: the best beats both no skill and persistence, counting the 2 setup(s) tried."));
    // one setup on two markets: SEVERAL MARKETS
    let c = run_with("r-gold", "XAU/USD · 1d", job("hist_gb"), res(0.6), Some(&good));
    let inp2 = Input { items: vec![item_of(&a), item_of(&c)], tries: Default::default(), left_out: vec![] };
    let rep2 = build(&inp2);
    assert!(rep2.groups.iter().any(|g| g.mode == Mode::SeveralMarkets && g.rows.len() == 2 && g.beat == 2));
    // a run alone is listed apart
    let inp3 = Input { items: vec![item_of(&a)], tries: Default::default(), left_out: vec![] };
    let rep3 = build(&inp3);
    assert!(rep3.nothing);
    assert_eq!(rep3.not_compared.len(), 1);
}

#[test]
fn qt_json_fingerprint_text_of_parameters() {
    use serde_json::json;
    let job = json!({"family": "unsupervised", "algorithm": "kmeans", "params": {"scan_max": 8, "n_clusters": 4.0}, "features": ["b", "a"], "test_size": 0.2});
    let it = crate::comparison::item_of(&run_with("r-k", "M", job, json!({"kind": "clustering"}), None));
    assert_eq!(it.params, "{\"n_clusters\":4,\"scan_max\":8}");
    assert_eq!(it.features, "a,b");
    assert_eq!(it.question, "unsupervised · clustering on features a,b");
}

#[test]
fn tool_reports_read_a_result() {
    use serde_json::json;
    let job = json!({"family": "reinforcement", "algorithm": "q_learning", "target": "close"});
    let res = json!({"family": "reinforcement", "test": {"total_return": 0.12, "sharpe": 1.234}, "benchmarks": {"buy_hold": {"total_return": 0.05}, "random": {"beaten": 0.97, "mean": 0.0, "p05": -0.1, "p95": 0.1}},
        "test_period": ["2024-01-01", "2024-06-01"], "cost_bp": 2.0, "latest": {"action": "long"}, "history": [{"episode": 1, "train_return": 0.1, "test_return": 0.0}]});
    let r = run_with("r-rl", "SPX · 1d", job, res, None);
    let text = crate::tools::run_report(&r);
    assert!(text.contains("agent, test: return 12.0%"));
    assert!(text.contains("the agent beats 97% of them"));
    assert!(text.contains("latest row: long"));
    assert_eq!(crate::tools::as_of_stamp(1_762_783_200), "2025-11-10 14:00 UTC");
}

#[test]
fn csv_source_only_reads_ordinary_csv_files() {
    let dir = tmp("csvpath");
    let body = "Date,price\n2020-01-01,1.5\n2020-01-02,2\n";
    let ok = dir.join("mine.csv");
    std::fs::write(&ok, body).unwrap();
    let txt = dir.join("mine.TXT");
    std::fs::write(&txt, body).unwrap();
    assert_eq!(ds::user_csv_path(&ok.to_string_lossy()).unwrap(), ok.canonicalize().unwrap());
    assert!(ds::user_csv_path(&txt.to_string_lossy()).is_ok());
    // another extension, a relative path, a folder, a missing file
    let sh = dir.join("x.sh");
    std::fs::write(&sh, body).unwrap();
    for bad in [sh.to_string_lossy().to_string(), "mine.csv".to_string(), "../mine.csv".to_string(), dir.to_string_lossy().to_string(), dir.join("none.csv").to_string_lossy().to_string(), String::new()] {
        assert!(ds::user_csv_path(&bad).is_err(), "{bad}");
    }
    // a hidden folder (~/.ssh, ~/.aws…), and a link with a .csv name to a file there
    let hidden = dir.join(".secret");
    std::fs::create_dir_all(&hidden).unwrap();
    std::fs::write(hidden.join("keys.csv"), body).unwrap();
    assert!(ds::user_csv_path(&hidden.join("keys.csv").to_string_lossy()).is_err());
    #[cfg(unix)]
    {
        let link = dir.join("innocent.csv");
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(hidden.join("keys.csv"), &link).unwrap();
        assert!(ds::user_csv_path(&link.to_string_lossy()).is_err(), "the link's target is what counts");
        let link2 = dir.join("hosts.csv");
        let _ = std::fs::remove_file(&link2);
        std::os::unix::fs::symlink("/etc/hosts", &link2).unwrap();
        assert!(ds::user_csv_path(&link2.to_string_lossy()).is_err(), "a link to a system file with a .csv name");
    }
    // Deepwater's own data folder: refused, its ML data sets excepted
    let own = dw_core::paths::data("account").join("journal.csv");
    std::fs::write(&own, body).unwrap();
    assert!(ds::user_csv_path(&own.to_string_lossy()).is_err());
    let set = ds::datasets_dir().join("csv-mine-1234abcd.csv");
    std::fs::write(&set, body).unwrap();
    assert!(ds::user_csv_path(&set.to_string_lossy()).is_ok());
    let _ = std::fs::remove_file(&set);
    // ml.build refuses before reading: nothing copied
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let d = rt.block_on(ds::build(ds::DatasetSpec { kind: ds::SourceKind::Csv, key: hidden.join("keys.csv").to_string_lossy().to_string(), ..Default::default() }));
    assert!(!d.ok());
    let _ = std::fs::remove_dir_all(&dir);
}
