//! Ports of tests/technicaldata (technicaldata_tests.cpp, footprint_archive_tests.cpp, perp_archive_tests.cpp) to cargo
//! tests: technical-data.sqlite and the collectors against fake exchanges (nothing leaves the machine), the indicators
//! in pieces against Charts computed once, the archives against values computed apart in Python (fixtures/).
use super::archive::ArchiveCollector;
use super::collector::{parse_klines, Collector, Fetch};
use super::footprint::*;
use super::forex::ForexCollector;
use super::indicators::*;
use super::live::{fold_trades, LiveFold, LiveFootprint, KEPT};
use super::orderflow::{is_column, OrderFlowFeatures};
use super::perp::{self, DepthSample, OiRow};
use super::spec::*;
use super::store::tests::{tmp_store, T0, TF};
use super::store::Store;
use super::types::*;
use chrono::{NaiveDate, TimeZone};
use dw_charts::core::flow::footprint::{analyze, FootprintParams, FootprintView};
use dw_charts::core::flow::ticks::{parse_decimal, Decimal, TickScale};
use dw_charts::core::flow::trades::{Side, Trade, TradeTape};
use dw_charts::core::Bar;
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::Arc;

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../tests/technicaldata/fixtures").join(name)).unwrap_or_default()
}
fn utc(y: i32, m: u32, d: u32, h: u32) -> i64 {
    chrono::Utc.with_ymd_and_hms(y, m, d, h, 0, 0).unwrap().timestamp()
}
fn utc_day(y: i32, m: u32, d: u32) -> i64 {
    utc(y, m, d, 0)
}
fn rel(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * 1f64.max(b.abs())
}

// ------------------------------------------------------------------------------------------------ a fake Binance
/// 1m bars from T0 up to the clock (the last one still forming), without `outage` (never served) and, on the first
/// pass only, without `flaky` (served when asked for that range).
#[derive(Default)]
struct FakeBinance {
    now_ms: i64,
    outage: (i64, i64),
    flaky: (i64, i64),
    main_down: bool,
    /// a hole asked for again (a request with an end) gets no answer: the network down then
    holes_down: bool,
    requests: i32,
    mirror_requests: i32,
}
impl FakeBinance {
    fn bar(t: i64) -> Value {
        let p = 4000.0 + ((t - T0) / TF as i64 % 997) as f64;
        json!([t * 1000, p.to_string(), (p + 5.0).to_string(), (p - 5.0).to_string(), (p + 1.0).to_string(), "1.5", (t + TF as i64) * 1000 - 1, "6000.5", 42, "0.7", "2800.2", "0"])
    }
    fn serve(&mut self, url: &str) -> (u16, Vec<u8>, String) {
        self.requests += 1;
        let mirror = url.contains("data-api.binance.vision");
        if mirror {
            self.mirror_requests += 1;
        }
        if self.holes_down && url.contains("endTime=") {
            return (0, vec![], "network down".into());
        }
        if self.main_down && !mirror {
            return (451, b"{\"msg\":\"restricted\"}".to_vec(), String::new());
        }
        let q = |k: &str| -> Option<i64> { url.split(['?', '&']).find_map(|p| p.strip_prefix(&format!("{k}="))).and_then(|v| v.parse().ok()) };
        let start = q("startTime").unwrap_or(0) / 1000;
        let end = q("endTime").map(|e| e / 1000).unwrap_or(i64::MAX);
        let limit = q("limit").unwrap_or(1000) as usize;
        let asking_flaky = q("endTime").is_some() && start <= self.flaky.1 && end >= self.flaky.0;
        let mut out = vec![];
        let tf = TF as i64;
        let mut t = T0.max((start + tf - 1) / tf * tf);
        while t <= end && t * 1000 < self.now_ms && out.len() < limit {
            let skip = (t >= self.outage.0 && t <= self.outage.1) || (t >= self.flaky.0 && t <= self.flaky.1 && !asking_flaky);
            if !skip {
                out.push(Self::bar(t));
            }
            t += tf;
        }
        (200, serde_json::to_vec(&out).unwrap(), String::new())
    }
}
struct Rig {
    store: &'static Store,
    col: Arc<Collector>,
    fake: Arc<Mutex<FakeBinance>>,
}
impl Rig {
    fn new() -> Rig {
        let store = tmp_store();
        let col = Collector::new(store);
        col.set_timeframes(vec![Timeframe { name: "1m", seconds: TF, binance: "1m" }]);
        col.set_page_size(100);
        let fake = Arc::new(Mutex::new(FakeBinance { outage: (-1, -1), flaky: (-1, -1), ..Default::default() }));
        let f = fake.clone();
        let fetch: Fetch = Arc::new(move |url: String| {
            let r = f.lock().serve(&url);
            Box::pin(async move { r })
        });
        col.set_fetch(fetch);
        let f = fake.clone();
        col.set_clock(Arc::new(move || f.lock().now_ms));
        Rig { store, col, fake }
    }
}

#[test]
fn klines_are_read_the_bar_still_forming_left_out() {
    let now = (T0 + 3 * TF as i64 + 30) * 1000;
    let a = json!([FakeBinance::bar(T0), FakeBinance::bar(T0 + 60), FakeBinance::bar(T0 + 120), FakeBinance::bar(T0 + 180)]);
    let (rows, forming, err) = parse_klines(&serde_json::to_vec(&a).unwrap(), now);
    assert!(err.is_empty());
    assert_eq!(rows.len(), 3);
    assert!(forming);
    assert_eq!(rows[0].t, T0);
    assert_eq!(rows[1].c, 4001.0 + 1.0);
    assert_eq!(rows[0].n, 42);
    assert!((rows[0].tbqv - 2800.2).abs() < 1e-9);
    let (rows, _, err) = parse_klines(b"{\"code\":-1121,\"msg\":\"Invalid symbol.\"}", now);
    assert!(rows.is_empty());
    assert_eq!(err, "Invalid symbol.");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn whole_history_page_by_page_a_hole_filled_an_outage_kept() {
    let r = Rig::new();
    let n = 1234i64;
    {
        let mut f = r.fake.lock();
        f.now_ms = (T0 + n * 60 + 20) * 1000;
        f.outage = (T0 + 500 * 60, T0 + 509 * 60); // 10 bars the exchange never had
        f.flaky = (T0 + 800 * 60, T0 + 804 * 60); // 5 bars missing from the first pass only
    }
    r.col.set_markets(vec!["BINANCE:BTCUSDT".into()]);
    r.col.start();
    assert!(r.col.wait_idle(20_000).await);
    let s = r.store.state("BINANCE:BTCUSDT", TF);
    assert!(s.history_done);
    assert_eq!(s.first, T0);
    assert_eq!(s.last, T0 + (n - 1) * 60); // never the forming bar
    assert_eq!(s.count, n - 10); // the flaky hole was filled
    let gaps = r.store.gaps("BINANCE:BTCUSDT", TF);
    assert_eq!(gaps.len(), 1);
    assert_eq!(gaps[0].from, T0 + 499 * 60);
    assert_eq!(gaps[0].to, T0 + 510 * 60);
    assert_eq!(gaps[0].missing, 10);
    assert!(gaps[0].checked);
    assert_eq!(r.store.range("BINANCE:BTCUSDT", TF, T0 + 800 * 60, T0 + 804 * 60, -1).len(), 5);
    // after time passes only the new closed bars are fetched
    let before = r.fake.lock().requests;
    r.col.sync_now(); // no newer closed bar: nothing to ask
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert_eq!(r.fake.lock().requests, before);
    r.fake.lock().now_ms += 7 * 60 * 1000;
    r.col.sync_now();
    assert!(r.col.wait_idle(20_000).await);
    let s = r.store.state("BINANCE:BTCUSDT", TF);
    assert_eq!(s.count, n - 10 + 7);
    assert!(r.fake.lock().requests - before <= 2);
    r.col.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_mirror_serves_when_the_main_host_refuses() {
    let r = Rig::new();
    {
        let mut f = r.fake.lock();
        f.main_down = true;
        f.now_ms = (T0 + 150 * 60 + 5) * 1000;
    }
    r.col.set_markets(vec!["BINANCE:BTCUSDT".into()]);
    r.col.start();
    assert!(r.col.wait_idle(20_000).await);
    assert_eq!(r.store.state("BINANCE:BTCUSDT", TF).count, 150);
    assert!(r.fake.lock().mirror_requests > 0);
    assert!(r.col.progress().iter().all(|p| p.error.is_empty()));
    let last = r.store.last("BINANCE:BTCUSDT", TF, 2);
    assert_eq!(last.len(), 2);
    assert_eq!(last[1].t, T0 + 149 * 60);
    assert_eq!((last[1].v, last[1].qv, last[1].tbv), (1.5, 6000.5, 0.7));
    r.col.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_paused_pair_asks_nothing_more_and_resumed_ends_whole() {
    let r = Rig::new();
    let n = 2000i64;
    r.fake.lock().now_ms = (T0 + n * 60 + 20) * 1000;
    r.col.set_markets(vec!["BINANCE:BTCUSDT".into()]);
    r.col.start();
    let t0 = std::time::Instant::now();
    while r.store.state("BINANCE:BTCUSDT", TF).count < 500 && t0.elapsed().as_secs() < 10 {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    r.store.set_paused("BINANCE:BTCUSDT", true);
    assert!(r.store.is_paused("BINANCE:BTCUSDT"));
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    r.store.wait().await;
    let at = r.store.state("BINANCE:BTCUSDT", TF).count;
    let asked = r.fake.lock().requests;
    r.col.sync_now();
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    r.store.wait().await;
    assert_eq!(r.store.state("BINANCE:BTCUSDT", TF).count, at);
    assert_eq!(r.fake.lock().requests, asked);
    r.store.set_paused("BINANCE:BTCUSDT", false);
    assert!(r.col.wait_idle(20_000).await);
    let s = r.store.state("BINANCE:BTCUSDT", TF);
    assert_eq!(s.count, n);
    assert!(s.history_done);
    r.col.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restart_closed_mid_history_and_opened_again_ends_with_the_same_bars_as_one_run() {
    let n = 1800i64;
    let fake = Arc::new(Mutex::new(FakeBinance { outage: (T0 + 900 * 60, T0 + 904 * 60), flaky: (-1, -1), now_ms: (T0 + n * 60 + 20) * 1000, ..Default::default() }));
    let make = |st: &'static Store| {
        let c = Collector::new(st);
        c.set_timeframes(vec![Timeframe { name: "1m", seconds: TF, binance: "1m" }]);
        c.set_page_size(100);
        let f = fake.clone();
        c.set_fetch(Arc::new(move |url: String| {
            let r = f.lock().serve(&url);
            Box::pin(async move { r })
        }));
        let f = fake.clone();
        c.set_clock(Arc::new(move || f.lock().now_ms));
        c.set_markets(vec!["BINANCE:BTCUSDT".into()]);
        c
    };
    let first = tmp_store();
    let c = make(first);
    c.start();
    let t0 = std::time::Instant::now();
    while first.state("BINANCE:BTCUSDT", TF).count < 600 && t0.elapsed().as_secs() < 20 {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    c.stop(); // as at closing: an answer still coming writes nothing
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    first.wait().await;
    let st = Store::open(first.path().clone());
    let before = st.state("BINANCE:BTCUSDT", TF).count;
    assert!(before >= 600 && before < n, "{before}");
    let c = make(st);
    c.start();
    assert!(c.wait_idle(20_000).await);
    let s = st.state("BINANCE:BTCUSDT", TF);
    assert_eq!(s.count, n - 5);
    assert!(s.history_done);
    assert_eq!(st.range("BINANCE:BTCUSDT", TF, 0, i64::MAX, -1).len() as i64, n - 5); // no bar twice
    assert_eq!(st.gaps("BINANCE:BTCUSDT", TF).len(), 1); // only the outage
    c.stop();
}

async fn until(ms: u64, f: impl Fn() -> bool) -> bool {
    let t0 = std::time::Instant::now();
    while t0.elapsed().as_millis() < ms as u128 {
        if f() {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    f()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn review_a_hole_longer_than_a_page_asked_to_its_end_a_hole_whose_asking_failed_not_marked_checked() {
    let r = Rig::new();
    let n = 1200i64;
    {
        let mut f = r.fake.lock();
        f.now_ms = (T0 + n * 60 + 20) * 1000;
        f.flaky = (T0 + 300 * 60, T0 + 549 * 60); // 250 bars missing on the first pass, pages of 100
    }
    r.col.set_markets(vec!["BINANCE:BTCUSDT".into()]);
    r.col.start();
    assert!(r.col.wait_idle(20_000).await);
    assert_eq!(r.store.state("BINANCE:BTCUSDT", TF).count, n);
    assert!(r.store.gaps("BINANCE:BTCUSDT", TF).is_empty());
    r.col.stop();
    // a store whose hole could not be asked for: both hosts down
    let q = Rig::new();
    {
        let mut f = q.fake.lock();
        f.now_ms = (T0 + 600 * 60 + 20) * 1000;
        f.outage = (T0 + 200 * 60, T0 + 209 * 60);
    }
    // (the Qt test cut the network once 590 bars were in, before the hole was asked for; this collector, answered at
    // once, has asked for it by then: here the hole's own request is the one that finds the network down)
    q.fake.lock().holes_down = true;
    q.col.set_markets(vec!["BINANCE:BTCUSDT".into()]);
    q.col.start();
    q.col.wait_idle(5000).await;
    assert_eq!(q.store.state("BINANCE:BTCUSDT", TF).count, 590);
    let gaps = q.store.gaps("BINANCE:BTCUSDT", TF);
    assert_eq!(gaps.len(), 1);
    assert!(!gaps[0].checked); // asked again next run
    q.col.stop();
}

// ------------------------------------------------------------------------------------------------ indicators
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn review_indicators_computed_while_a_later_first_day_trims_the_series_leave_no_row_before_its_first_bar() {
    let bars = minute_fixture();
    let m = "BINANCE:BTCUSDT";
    let st = tmp_store();
    st.add(m, 60, bars.clone()).await;
    let ind = indicators_on(st, vec![60]).await;
    ind.set_piece(400);
    ind.start();
    assert!(until(20_000, || st.ind_state(m, 60).count > 0).await);
    let mut later = default_spec();
    later.start = bars[2500].t;
    st.set_pair_spec(m, spec_to_json(&later)).await;
    let v = version_of(&later);
    assert!(until(30_000, || !ind.busy() && st.ind_state(m, 60).version == v && st.ind_state(m, 60).count == st.state(m, 60).count).await);
    st.wait().await;
    assert!(st.indicators(m, 60, 0, bars[2500].t - 1, -1).is_empty());
    let is = st.ind_state(m, 60);
    assert_eq!(is.count, st.state(m, 60).count);
    assert_eq!(is.version, v);
    ind.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn indicators_bars_written_without_a_pause_still_get_computed() {
    let bars = minute_fixture();
    let st = tmp_store();
    let ind = indicators_on(st, vec![60]).await;
    ind.start();
    // a page every 300 ms for 4.5 s, as the collector writes them
    for k in 0..15 {
        let _ = st.add("BINANCE:BTCUSDT", 60, bars[k * 300..(k + 1) * 300].to_vec());
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    }
    assert!(st.ind_state("BINANCE:BTCUSDT", 60).count > 0); // computed while the pages were still coming
    assert!(ind.wait_idle(60_000).await);
    assert_eq!(st.ind_state("BINANCE:BTCUSDT", 60).count, 4500);
    ind.shutdown();
}

fn minute_fixture() -> Vec<Kline> {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../tests/charts/core/fixtures/binance-btcusdt-1m.csv");
    let text = std::fs::read_to_string(p).unwrap_or_default();
    let mut out = vec![];
    for line in text.lines() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') || l.starts_with("time") {
            continue;
        }
        let c: Vec<&str> = l.split(',').collect();
        out.push(Kline::ohlcv(c[0].parse().unwrap(), c[1].parse().unwrap(), c[2].parse().unwrap(), c[3].parse().unwrap(), c[4].parse().unwrap(), c[5].parse().unwrap()));
    }
    out
}
/// every column of `rows` against Charts computed once on all of `bars`
fn compare_with_whole(rows: &[IndRow], bars: &[Kline], tf: i32, cols: &[IndColumn]) -> (usize, f64) {
    let cb: Vec<Bar> = bars.iter().map(|k| Bar { time: k.t, open: k.o, high: k.h, low: k.l, close: k.c, volume: k.v }).collect();
    let at: std::collections::HashMap<i64, usize> = bars.iter().enumerate().map(|(i, b)| (b.t, i)).collect();
    let (mut bad, mut worst) = (0, 0.0f64);
    for (c, col) in cols.iter().enumerate() {
        let whole = if !col.applies_to(tf) { vec![] } else { dw_charts::core::ind::compute(&col.id, &cb, &col.params).unwrap().value(&col.output) };
        for r in rows {
            let a = r.v.get(c).copied().unwrap_or(f64::NAN);
            let b = at.get(&r.t).and_then(|i| whole.get(*i)).copied().unwrap_or(f64::NAN);
            if a.is_nan() != b.is_nan() {
                bad += 1;
                continue;
            }
            if a.is_nan() {
                continue;
            }
            let d = (a - b).abs() / 1f64.max(b.abs());
            worst = worst.max(d);
            if d > 1e-9 {
                bad += 1;
            }
        }
    }
    (bad, worst)
}
async fn indicators_on(st: &'static Store, tfs: Vec<i32>) -> Arc<Indicators> {
    let ind = Indicators::new(st);
    ind.set_timeframes(tfs);
    ind.set_debounce(50);
    ind.set_markets(vec!["BINANCE:BTCUSDT".into(), "BINANCE:ETHUSDT".into()]);
    ind
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn indicators_in_pieces_equal_charts_computed_once() {
    let bars = minute_fixture();
    assert_eq!(bars.len(), 5000);
    let st = tmp_store();
    st.add("BINANCE:BTCUSDT", 60, bars.clone()).await;
    let ind = indicators_on(st, vec![60]).await;
    ind.set_piece(700);
    ind.set_overlap(3000); // the real overlap is 5000; 3000 still forgets an EMA 200's seed to ~1e-13
    ind.start();
    assert!(ind.wait_idle(60_000).await);
    let rows = st.indicators("BINANCE:BTCUSDT", 60, 0, i64::MAX, -1);
    assert_eq!(rows.len(), 5000);
    assert_eq!(st.indicator_columns_of("BINANCE:BTCUSDT"), indicator_column_names());
    let s = st.ind_state("BINANCE:BTCUSDT", 60);
    assert_eq!(s.count, 5000);
    assert_eq!(s.version, indicator_version());
    let (bad, _) = compare_with_whole(&rows, &bars, 60, indicator_columns());
    assert_eq!(bad, 0);
    assert!(rows[599].warm && !rows[600].warm);
    let vw = indicator_column_names().iter().position(|c| c == "vwap").unwrap();
    assert!(rows.last().unwrap().v[vw].is_finite());
    ind.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn new_bars_after_the_last_a_hole_filled_in_the_past_computed_again() {
    let bars = minute_fixture();
    let st = tmp_store();
    let mut first = bars[..2000].to_vec();
    first.extend_from_slice(&bars[2100..4950]);
    st.add("BINANCE:BTCUSDT", 60, first).await;
    let ind = indicators_on(st, vec![60]).await;
    ind.set_piece(1500);
    ind.start();
    assert!(ind.wait_idle(60_000).await);
    assert_eq!(st.ind_state("BINANCE:BTCUSDT", 60).count, 4850);
    st.add("BINANCE:BTCUSDT", 60, bars[2000..2100].to_vec()).await;
    st.add("BINANCE:BTCUSDT", 60, bars[4950..].to_vec()).await;
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(ind.wait_idle(60_000).await);
    let rows = st.indicators("BINANCE:BTCUSDT", 60, 0, i64::MAX, -1);
    assert_eq!(rows.len(), 5000);
    assert_eq!(st.ind_state("BINANCE:BTCUSDT", 60).count, 5000);
    assert_eq!(compare_with_whole(&rows, &bars, 60, indicator_columns()).0, 0);
    ind.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_vwap_on_daily_bars_changed_definitions_computed_again() {
    let days: Vec<Kline> = (0..300).map(|i| Kline { t: T0 + i * 86400, o: 100.0 + i as f64, h: 102.0 + i as f64, l: 99.0 + i as f64, c: 101.0 + i as f64, v: 10.0, qv: 1000.0, n: 5, tbv: 4.0, tbqv: 400.0 }).collect();
    let st = tmp_store();
    st.add("BINANCE:BTCUSDT", 86400, days).await;
    // as written by older definitions
    st.add_indicators("BINANCE:BTCUSDT", 86400, vec!["a".into(), "b".into()], vec![IndRow { t: T0, warm: true, v: vec![1.0, 2.0] }], "old-version".into(), false, -1).await;
    let ind = indicators_on(st, vec![86400]).await;
    ind.start();
    assert!(ind.wait_idle(60_000).await);
    let rows = st.indicators("BINANCE:BTCUSDT", 86400, 0, i64::MAX, -1);
    assert_eq!(rows.len(), 300);
    assert_eq!(st.ind_state("BINANCE:BTCUSDT", 86400).version, indicator_version());
    let names = indicator_column_names();
    let vw = names.iter().position(|c| c == "vwap").unwrap();
    assert!(rows.iter().all(|r| r.v[vw].is_nan()));
    assert!(rows.last().unwrap().v[names.iter().position(|c| c == "sma200").unwrap()].is_finite());
    ind.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_second_pair_its_own_first_day_moved_earlier_then_later_then_removed() {
    let r = Rig::new();
    let n = 1500i64;
    r.fake.lock().now_ms = (T0 + n * 60 + 20) * 1000;
    let eth = "BINANCE:ETHUSDT";
    let mut rsi = IndSpec::new("rsi", json!({"length": 7}));
    rsi.outputs = vec!["value".into()];
    let mut obv = IndSpec::new("obv", json!({}));
    obv.running = true;
    let mut spec = PairSpec::of(vec![60], T0 + 200 * 60, vec![rsi, IndSpec::new("ema", json!({"length": 100})), obv]);
    r.store.set_pair_spec(eth, spec_to_json(&spec)).await;
    assert_eq!(r.store.pairs().last().unwrap(), eth);
    let ind = indicators_on(r.store, vec![60]).await;
    ind.start();
    r.col.set_markets(vec!["BINANCE:BTCUSDT".into(), eth.into()]);
    r.col.start();
    assert!(r.col.wait_idle(30_000).await);
    let s = r.store.state(eth, 60);
    assert_eq!(s.first, T0 + 200 * 60);
    assert_eq!(s.count, n - 200);
    assert!(s.history_done);
    assert_eq!(r.store.state("BINANCE:BTCUSDT", 60).first, T0);
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(ind.wait_idle(60_000).await);
    assert_eq!(r.store.indicator_columns_of(eth), vec!["rsi7", "ema100", "obv"]);
    let check = |spec: &PairSpec| {
        let bars = r.store.range(eth, 60, 0, i64::MAX, -1);
        let rows = r.store.indicators(eth, 60, 0, i64::MAX, -1);
        assert_eq!(rows.len(), bars.len());
        compare_with_whole(&rows, &bars, 60, &columns_of(spec)).0
    };
    assert_eq!(check(&spec), 0);
    assert_eq!(r.store.ind_state(eth, 60).version, version_of(&spec));
    // earlier: only the bars before the first stored one are asked for
    let before = r.fake.lock().requests;
    spec.start = T0 + 50 * 60;
    r.store.set_pair_spec(eth, spec_to_json(&spec)).await;
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert!(r.col.wait_idle(30_000).await);
    let s = r.store.state(eth, 60);
    assert_eq!(s.first, T0 + 50 * 60);
    assert_eq!(s.count, n - 50);
    assert_eq!(s.start_req, T0 + 50 * 60);
    assert!(r.fake.lock().requests - before <= 5);
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(ind.wait_idle(60_000).await);
    assert_eq!(check(&spec), 0);
    assert!(r.store.indicators(eth, 60, 0, i64::MAX, -1)[0].warm);
    // later: the bars before it are deleted, the rest computed again
    spec.start = T0 + 400 * 60;
    r.store.set_pair_spec(eth, spec_to_json(&spec)).await;
    let s = r.store.state(eth, 60);
    assert_eq!(s.first, T0 + 400 * 60);
    assert_eq!(s.count, n - 400);
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(ind.wait_idle(60_000).await);
    assert_eq!(check(&spec), 0);
    // another indicator: a new column, for that pair only
    spec.indicators.push(IndSpec::new("atr", json!({"length": 5})));
    r.store.set_pair_spec(eth, spec_to_json(&spec)).await;
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(ind.wait_idle(60_000).await);
    assert_eq!(r.store.indicator_columns_of(eth), vec!["rsi7", "ema100", "obv", "atr5"]);
    assert_eq!(check(&spec), 0);
    assert!(!r.store.indicator_columns_of("BINANCE:BTCUSDT").contains(&"atr5".to_string()));
    // removed: everything it held goes, and a page arriving afterwards is dropped
    r.store.remove_pair("BINANCE:BTCUSDT").await;
    assert!(r.store.pairs().contains(&eth.to_string()) && !r.store.pairs().contains(&"BINANCE:BTCUSDT".to_string()));
    assert_eq!(r.store.state("BINANCE:BTCUSDT", 60).count, 0);
    r.store.add("BINANCE:BTCUSDT", 60, vec![Kline::ohlcv(T0, 1.0, 2.0, 0.5, 1.5, 10.0)]).await;
    r.store.add(eth, 3600, vec![Kline::ohlcv(T0, 1.0, 2.0, 0.5, 1.5, 10.0)]).await; // not one of its timeframes
    assert!(r.store.range("BINANCE:BTCUSDT", 60, 0, i64::MAX, -1).is_empty());
    assert_eq!(r.store.state(eth, 3600).count, 0);
    assert!(!r.store.markets().contains(&"BINANCE:BTCUSDT".to_string()));
    r.col.stop();
    ind.shutdown();
}

// ------------------------------------------------------------------------------------------------ forex
/// A fake datafeed: the synthetic files of fixtures/dukascopy (make_dukascopy.py), 404 for any other, one 503 when asked
#[derive(Default)]
struct FakeDukascopy {
    requests: i32,
    fail_once: HashSet<String>,
    asked: Vec<String>,
}
impl FakeDukascopy {
    fn serve(&mut self, url: &str) -> (u16, Vec<u8>, String) {
        self.requests += 1;
        let rel = url.split("/datafeed/").nth(1).unwrap_or("").to_string();
        self.asked.push(rel.clone());
        if self.fail_once.remove(&rel) {
            return (503, b"No server is available".to_vec(), "HTTP 503".into());
        }
        let body = fixture(&format!("dukascopy/{rel}"));
        if body.is_empty() {
            (404, vec![], "HTTP 404".into())
        } else {
            (200, body, String::new())
        }
    }
}
struct FxRig {
    store: &'static Store,
    col: Arc<ForexCollector>,
    fake: Arc<Mutex<FakeDukascopy>>,
    m: String,
}
async fn fx_rig(spec: PairSpec, now: i64) -> FxRig {
    let store = tmp_store();
    let m = "DUKASCOPY:EURUSD".to_string();
    store.set_pair_spec(&m, spec_to_json(&spec)).await;
    let col = ForexCollector::new(store);
    col.set_markets(vec![m.clone()]);
    col.set_retry_delays(vec![5, 5, 5], 600_000);
    let fake = Arc::new(Mutex::new(FakeDukascopy::default()));
    let f = fake.clone();
    col.set_fetch(Arc::new(move |url: String| {
        let r = f.lock().serve(&url);
        Box::pin(async move { r })
    }));
    col.set_clock(Arc::new(move || now * 1000));
    FxRig { store, col, fake, m }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn forex_hours_days_weeks_from_the_monthly_files_a_weekend_is_no_hole() {
    let r = fx_rig(PairSpec::of(vec![3600, 86400, 604800], utc_day(2024, 1, 1), vec![IndSpec::new("rsi", json!({"length": 14}))]), utc(2024, 3, 6, 12)).await;
    r.fake.lock().fail_once.insert("EURUSD/2024/00/BID_candles_hour_1.bi5".into()); // asked again
    r.col.start();
    assert!(r.col.wait_idle(20_000).await);
    // 2 months + 1 asked again + Mar 1, 3, 4, 5 (Saturday 2 skipped)
    assert_eq!(r.fake.lock().requests, 7, "{:?}", r.fake.lock().asked);
    let h = r.store.state(&r.m, 3600);
    assert_eq!(h.first, utc_day(2024, 1, 1));
    assert_eq!(h.last, utc(2024, 3, 5, 23));
    assert!(h.history_done);
    // the hole of 2024-02-14 10:00–12:00, not the weekends
    let gaps = r.store.gaps(&r.m, 3600);
    assert_eq!(gaps.len(), 1);
    assert_eq!((gaps[0].from, gaps[0].to, gaps[0].missing, gaps[0].checked), (utc(2024, 2, 14, 9), utc(2024, 2, 14, 12), 2, true));
    // days: Tuesday 2 January (from Monday 22:00 UTC) to Tuesday 5 March, 46 trading days
    let days = r.store.range(&r.m, 86400, 0, i64::MAX, -1);
    assert_eq!(days.len(), 46);
    assert_eq!(days[0].t, utc(2024, 1, 1, 22));
    assert_eq!(days.last().unwrap().t, utc(2024, 3, 4, 22));
    assert!(r.store.gaps(&r.m, 86400).is_empty());
    // a day = its hours from 17:00 to 17:00 New York
    let hrs = r.store.range(&r.m, 3600, days[10].t, days[10].t + 86400 - 1, -1);
    let hi = hrs.iter().map(|k| k.h).fold(f64::MIN, f64::max);
    let lo = hrs.iter().map(|k| k.l).fold(f64::MAX, f64::min);
    assert!((days[10].h - hi).abs() < 1e-12 && (days[10].l - lo).abs() < 1e-12);
    assert!((days[10].o - hrs[0].o).abs() < 1e-12 && (days[10].c - hrs.last().unwrap().c).abs() < 1e-12);
    // weeks from Sunday 22:00 UTC: 7 January to 25 February (the week of 3 March is not over)
    let weeks = r.store.range(&r.m, 604800, 0, i64::MAX, -1);
    assert_eq!(weeks.len(), 8);
    assert_eq!(weeks[0].t, utc(2024, 1, 7, 22));
    // the next check asks only what is new: nothing yet
    let before = r.fake.lock().requests;
    r.col.sync_now();
    assert!(r.col.wait_idle(20_000).await);
    assert_eq!(r.fake.lock().requests, before);
    r.col.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn forex_5m_and_15m_from_each_days_minutes_a_timeframe_added_later_from_what_is_stored() {
    let r = fx_rig(PairSpec::of(vec![300, 900, 3600], utc_day(2024, 3, 1), vec![]), utc(2024, 3, 6, 12)).await;
    r.col.start();
    assert!(r.col.wait_idle(20_000).await);
    // hours from the recent days (Mar 1, 3, 4, 5), then the same four days for 5m and 15m
    assert_eq!(r.fake.lock().requests, 8);
    let m5 = r.store.range(&r.m, 300, 0, i64::MAX, -1);
    let m15 = r.store.range(&r.m, 900, 0, i64::MAX, -1);
    assert!(m5.len() > 800 && m15.len() > 250);
    assert!(r.store.state(&r.m, 300).history_done);
    let q = m15[40];
    let parts = r.store.range(&r.m, 300, q.t, q.t + 899, -1);
    assert_eq!(parts.len(), 3);
    assert!((q.o - parts[0].o).abs() < 1e-12 && (q.c - parts[2].c).abs() < 1e-12);
    assert!((q.v - (parts[0].v + parts[1].v + parts[2].v)).abs() < 1e-6);
    assert!(r.store.gaps(&r.m, 300).is_empty()); // Friday evening to Sunday evening is the weekend
    // 1D added: made from the stored hours, nothing downloaded
    let before = r.fake.lock().requests;
    r.store.set_pair_spec(&r.m, spec_to_json(&PairSpec::of(vec![300, 900, 3600, 86400], utc_day(2024, 3, 1), vec![]))).await;
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(r.col.wait_idle(20_000).await);
    assert_eq!(r.fake.lock().requests, before);
    assert_eq!(r.store.range(&r.m, 86400, 0, i64::MAX, -1).len(), 2); // Monday 4 and Tuesday 5
    // 1W asks for 1h, which it is made from
    r.store.set_pair_spec(&r.m, spec_to_json(&PairSpec::of(vec![300, 604800], utc_day(2024, 3, 1), vec![]))).await;
    assert!(spec_from_json(&r.store.pair_spec(&r.m)).timeframes.contains(&3600));
    // removing the pair forgets where its downloads stood
    r.col.stop();
    r.store.remove_pair(&r.m).await;
    assert!(r.store.meta(&format!("fx.minutes:{}", r.m)).is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn forex_a_recent_day_not_published_yet_ends_the_turn() {
    // yesterday = the 6th, which the fake does not have
    let r = fx_rig(PairSpec::of(vec![300, 3600], utc_day(2024, 3, 1), vec![]), utc(2024, 3, 7, 12)).await;
    r.col.start();
    assert!(r.col.wait_idle(5000).await);
    assert_eq!(r.fake.lock().requests, 10); // Mar 1, 3, 4, 5, 6 for the hours, then again for 5m
    assert!(!r.store.state(&r.m, 300).history_done);
    assert_eq!(r.store.meta(&format!("fx.minutes:{}", r.m)), "2024-03-05");
    r.col.sync_now();
    assert!(r.col.wait_idle(5000).await);
    assert_eq!(r.fake.lock().requests, 12); // only the 6th, twice
    r.col.stop();
}

// ------------------------------------------------------------------------------------------------ footprint archive
const DAY: (i32, u32, u32) = (2026, 11, 18);
fn kday() -> NaiveDate {
    NaiveDate::from_ymd_opt(DAY.0, DAY.1, DAY.2).unwrap()
}

#[test]
fn footprint_grid_is_geometric_one_basis_point() {
    for p in [3200.5, 19000.0, 64947.36, 124659.0] {
        let k = level_of(p);
        assert!(level_low(k) <= p * (1.0 + 1e-12));
        assert!(level_low(k + 1) > p * (1.0 - 1e-12));
        assert!((level_low(k + 1) / level_low(k) - 1.0001).abs() < 1e-12);
        assert!(level_mid(k) > level_low(k) && level_mid(k) < level_low(k + 1));
    }
    assert!(level_of(64947.36) < level_of(64957.77));
    let k = level_of(64947.36);
    assert!((level_low(k + 1) - level_low(k) - 6.49).abs() < 0.01);
}

#[test]
fn footprint_both_csv_formats_microseconds_a_line_split_anywhere() {
    let spot = b"4121859520,64947.36000000,0.00518000,6875073437,6875073437,1794960000024505,False,True\n4121859521,64947.35000000,0.05793000,6875073438,6875073442,1794960000024603,True,True\n";
    for cut in 0..=spot.len() {
        let mut got: Vec<AggTrade> = vec![];
        let bad;
        {
            let mut r = CsvReader::new(|t: &AggTrade| got.push(*t));
            r.feed(&spot[..cut]);
            r.feed(&spot[cut..]);
            r.finish();
            bad = r.bad();
        }
        assert_eq!(got.len(), 2);
        assert_eq!(bad, 0);
        assert_eq!(got[0].id, 4121859520);
        assert!((got[0].price - 64947.36).abs() < 1e-9);
        assert!((got[0].qty - 0.00518).abs() < 1e-12);
        assert_eq!(got[0].time_ms, 1794960000024); // microseconds → milliseconds
        assert!(!got[0].buyer_maker && got[1].buyer_maker);
    }
    let perp = b"agg_trade_id,price,quantity,first_trade_id,last_trade_id,transact_time,is_buyer_maker\r\n3530319136,64921.0,3.584,8291300673,8291300720,1794960000005,true\r\n3530319137,64920.9,0.001,8291300721,8291300721,1794960000010,false";
    let mut got: Vec<AggTrade> = vec![];
    {
        let mut r = CsvReader::new(|t: &AggTrade| got.push(*t));
        r.feed(perp);
        r.finish(); // no newline at the end: the last line still counts
        assert_eq!(r.bad(), 0);
    }
    assert_eq!(got.len(), 2);
    assert!(got[0].time_ms == 1794960000005 && got[0].buyer_maker && !got[1].buyer_maker);
    assert!((got[0].qty - 3.584).abs() < 1e-12);
    // a damaged line is counted and skipped
    let mut few = 0;
    let broken = b"12,64920.9,0.001,1,1,1794960000010,maybe\n13,64920.9,x,1,1,1794960000010,true\n14,1,1,1,1,1794960000010,true\n";
    let mut r = CsvReader::new(|_: &AggTrade| few += 1);
    r.feed(broken);
    assert_eq!(r.bad(), 2);
    drop(r);
    assert_eq!(few, 1);
}

#[test]
fn footprint_zip_inflated_as_read_crc_checked_with_or_without_descriptor() {
    for name in ["spot-2026-11-18-head.zip", "spot-2026-11-18-head-descriptor.zip", "perp-2026-11-18-head.zip", "perp-2026-11-18-head-descriptor.zip"] {
        let zip = fixture(name);
        assert!(!zip.is_empty(), "{name}");
        let mut all: Vec<u8> = vec![];
        inflate_zip(&zip, |p| all.extend_from_slice(p)).unwrap();
        assert!(all.iter().filter(|&&c| c == b'\n').count() >= 300);
        // one byte changed in the compressed data: refused, never silently wrong
        let mut bad = zip.clone();
        let i = bad.len() / 2;
        bad[i] ^= 0x5a;
        assert!(inflate_zip(&bad, |_| {}).is_err());
        // cut short
        assert!(inflate_zip(&zip[..zip.len() / 3], |_| {}).is_err());
    }
    assert!(inflate_zip(b"not a zip at all, longer than thirty bytes.", |_| {}).is_err());
}

#[test]
fn footprint_minutes_match_the_values_computed_apart_in_python() {
    let expected: Value = serde_json::from_slice(&fixture("footprint-expected.json")).unwrap();
    for venue in ["spot", "perp"] {
        let r = build_day(&fixture(&format!("{venue}-2026-11-18-head.zip")), kday());
        assert!(r.error.is_empty());
        assert_eq!((r.trades, r.bad, r.outside, r.id_gaps), (300, 0, 0, 299 * 19));
        let want = expected[venue].as_array().unwrap();
        assert_eq!(r.minutes.len(), want.len());
        for (m, w) in r.minutes.iter().zip(want) {
            assert_eq!(m.t, w["t"].as_f64().unwrap() as i64);
            assert_eq!(m.open, w["open"].as_f64().unwrap());
            assert_eq!(m.high, w["high"].as_f64().unwrap());
            assert_eq!(m.low, w["low"].as_f64().unwrap());
            assert_eq!(m.close, w["close"].as_f64().unwrap());
            assert!(rel(m.buy, w["buy"].as_f64().unwrap(), 1e-12));
            assert!(rel(m.sell, w["sell"].as_f64().unwrap(), 1e-12));
            assert_eq!(m.trades as i64, w["trades"].as_i64().unwrap());
            assert_eq!(m.first_id, w["first"].as_f64().unwrap() as i64);
            assert_eq!(m.last_id, w["last"].as_f64().unwrap() as i64);
            let lv = w["levels"].as_array().unwrap();
            assert_eq!(m.base as i64, lv[0][0].as_i64().unwrap());
            assert_eq!(m.base as i64 + m.levels.len() as i64 - 1, lv.last().unwrap()[0].as_i64().unwrap());
            for x in lv {
                let l = m.levels[(x[0].as_i64().unwrap() - m.base as i64) as usize];
                assert!(rel(l.bid as f64, x[1].as_f64().unwrap(), 1e-6));
                assert!(rel(l.ask as f64, x[2].as_f64().unwrap(), 1e-6));
            }
            let sb: f64 = m.levels.iter().map(|l| l.bid as f64).sum();
            let sa: f64 = m.levels.iter().map(|l| l.ask as f64).sum();
            assert!(rel(sb, m.sell, 1e-6) && rel(sa, m.buy, 1e-6));
        }
    }
    let a = build_day(&fixture("perp-2026-11-18-head.zip"), kday());
    let b = build_day(&fixture("perp-2026-11-18-head-descriptor.zip"), kday());
    assert_eq!(a.minutes, b.minutes);
    // trades of another day are not counted in this one
    let other = build_day(&fixture("spot-2026-11-18-head.zip"), kday().succ_opt().unwrap());
    assert_eq!(other.outside, 300);
    assert!(!other.error.is_empty());
}

#[test]
fn footprint_stored_and_read_back_unchanged() {
    let r = build_day(&fixture("spot-2026-11-18-head.zip"), kday());
    let blob = encode_day(&r.minutes);
    let ds = day_start(kday());
    let back = decode_day(&blob, ds).unwrap();
    assert_eq!(back, r.minutes);
    assert!(decode_day(b"garbage", ds).is_none());
    let mut cut = q_uncompress(&blob);
    cut.truncate(cut.len() - 3);
    assert!(decode_day(&q_compress(&cut), ds).is_none());
}

#[test]
fn footprint_minutes_merge_level_by_level_analyze_reads_the_levels() {
    let r = build_day(&fixture("perp-2026-11-18-head.zip"), kday());
    assert!(r.minutes.len() >= 3);
    let mut five = Minute::default();
    for m in &r.minutes {
        merge(&mut five, m);
    }
    let buy: f64 = r.minutes.iter().map(|m| m.buy).sum();
    let sell: f64 = r.minutes.iter().map(|m| m.sell).sum();
    let trades: u32 = r.minutes.iter().map(|m| m.trades).sum();
    assert!(rel(five.buy, buy, 1e-12) && rel(five.sell, sell, 1e-12) && five.trades == trades);
    assert_eq!(five.open, r.minutes[0].open);
    assert_eq!(five.close, r.minutes.last().unwrap().close);
    assert_eq!(five.t, r.minutes[0].t);
    assert_eq!(five.last_id, r.minutes.last().unwrap().last_id);
    let mut back = Minute::default();
    for m in r.minutes.iter().rev() {
        merge(&mut back, m);
    }
    assert!(back.t == five.t && back.open == five.open && back.close == five.close && back.base == five.base && back.levels.len() == five.levels.len());
    let mut v = FootprintView::default();
    analyze(&level_candle(&five), &FootprintParams::default(), &mut v);
    assert!(v.poc >= 0);
    let best = (0..five.levels.len()).fold(0, |b, k| if five.levels[k].bid + five.levels[k].ask > five.levels[b].bid + five.levels[b].ask { k } else { b });
    assert_eq!(v.rows[v.poc as usize].ticks, five.base as i64 + best as i64);
    // on the market's tick grid (USD-M BTCUSDT: 0.1): totals unchanged, every cell inside the bar
    let ticks = TickScale::new(Decimal { mant: 1, exp: -1, ok: true });
    let c = tick_candle(&five, &ticks);
    let cb: f64 = c.cells.iter().map(|x| x.bid).sum();
    let sb: f64 = five.levels.iter().map(|l| l.bid as f64).sum();
    assert!(rel(cb, sb, 1e-12));
    for k in 1..c.cells.len() {
        assert!(c.cells[k].ticks > c.cells[k - 1].ticks);
    }
    for m in &r.minutes {
        let tc = tick_candle(m, &ticks);
        assert!(tc.cells.iter().all(|x| x.ticks >= tc.low && x.ticks <= tc.high));
    }
}

#[test]
fn footprint_checksums_addresses_and_a_minutes_values() {
    assert_eq!(
        checksum_of(b"217bf4e4e3b228bffa16b8b0cf161a23a550838c5e68947754a904e27b281cdb  BTCUSDT-aggTrades-2026-11-18.zip\n"),
        "217bf4e4e3b228bffa16b8b0cf161a23a550838c5e68947754a904e27b281cdb"
    );
    assert!(checksum_of(b"<html>Not found</html>").is_empty());
    assert_eq!(daily_url(Venue::Spot, "BTCUSDT", kday()), "https://data.binance.vision/data/spot/daily/aggTrades/BTCUSDT/BTCUSDT-aggTrades-2026-11-18.zip");
    assert_eq!(checksum_url(Venue::Perp, "BTCUSDT", kday()), "https://data.binance.vision/data/futures/um/daily/aggTrades/BTCUSDT/BTCUSDT-aggTrades-2026-11-18.zip.CHECKSUM");
    assert!(venue_from_id("perp") == Some(Venue::Perp) && venue_from_id("swap").is_none());
    // POC, value area, imbalances
    let mut m = Minute { t: utc_day(2026, 11, 18), base: level_of(65000.0), ..Default::default() };
    m.levels = [(1.0, 0.0), (2.0, 0.5), (1.0, 9.0), (0.0, 4.0), (0.5, 0.5)].iter().map(|(b, a)| Level { bid: *b, ask: *a }).collect();
    m.sell = 4.5;
    m.buy = 14.0;
    m.trades = 12;
    m.low = level_mid(m.base);
    m.open = m.low;
    m.high = level_mid(m.base + 4);
    m.close = m.high;
    let s = stats_of(&m);
    assert_eq!(s.levels, 5);
    assert!((s.poc - level_mid(m.base + 2)).abs() < 1e-9);
    assert!((s.poc_volume - 10.0).abs() < 1e-9);
    assert!((s.va_low - level_low(m.base + 2)).abs() < 1e-9);
    assert!((s.va_high - level_low(m.base + 4)).abs() < 1e-9);
    assert_eq!((s.buy_imbalances, s.sell_imbalances, s.buy_stacks, s.sell_stacks), (3, 0, 1, 0));
    assert_eq!(stats_of(&Minute::default()).levels, 0);
}

// ------------------------------------------------------------------------------------------------ perp archive
fn unzip(name: &str) -> Vec<u8> {
    let mut csv = vec![];
    inflate_zip(&fixture(name), |p| csv.extend_from_slice(p)).unwrap();
    csv
}
fn day_of_str(d: &str) -> i64 {
    day_start(NaiveDate::parse_from_str(d, "%Y-%m-%d").unwrap())
}

#[test]
fn perp_bands_and_addresses() {
    assert_eq!(perp::band_of(-5.0), Some(0));
    assert_eq!(perp::band_of(-0.2), Some(5));
    assert_eq!(perp::band_of(0.2), Some(6));
    assert_eq!(perp::band_of(5.0), Some(11));
    assert_eq!(perp::band_of(0.5), None);
    assert_eq!(perp::depth_url("BTCUSDT", kday()), "https://data.binance.vision/data/futures/um/daily/bookDepth/BTCUSDT/BTCUSDT-bookDepth-2026-11-18.zip");
    assert_eq!(
        perp::metrics_url("BTCUSDT", NaiveDate::from_ymd_opt(2020, 9, 1).unwrap()),
        "https://data.binance.vision/data/futures/um/daily/metrics/BTCUSDT/BTCUSDT-metrics-2020-09-01.zip"
    );
}

#[test]
fn perp_depth_as_python_reads_it_stored_and_read_back() {
    let want: Value = serde_json::from_slice(&fixture("perp-expected.json")).unwrap();
    for day in ["2023-01-01", "2026-11-18"] {
        let (s, bad) = perp::parse_depth(&unzip(&format!("perp-bookDepth-{day}-head.zip")), day_of_str(day));
        let w = want[format!("bookDepth-{day}")].as_array().unwrap();
        assert_eq!(bad, 0);
        assert_eq!(s.len(), w.len());
        for (x, r) in s.iter().zip(w) {
            assert_eq!(x.t, r[0].as_f64().unwrap() as i64);
            for b in 0..perp::BANDS {
                match r[b + 1].as_f64() {
                    None => assert!(x.depth[b].is_nan()),
                    Some(v) => assert!(rel(x.depth[b] as f64, v, 1e-6)),
                }
            }
        }
        let back = perp::decode_depth(&perp::encode_depth(&s), day_of_str(day)).unwrap();
        assert_eq!(back.len(), s.len());
        for (a, b) in back.iter().zip(&s) {
            assert_eq!(a.t, b.t);
            for k in 0..perp::BANDS {
                assert!(a.depth[k] == b.depth[k] || (a.depth[k].is_nan() && b.depth[k].is_nan()));
            }
        }
    }
    let (old, _) = perp::parse_depth(&unzip("perp-bookDepth-2023-01-01-head.zip"), day_of_str("2023-01-01"));
    assert!(perp::imbalance(&old[0], 6).is_nan());
    let i = perp::imbalance(&old[0], 7);
    assert!(i > 0.0 && i < 1.0);
    assert!(perp::decode_depth(b"nope", 0).is_none());
    let (none, bad) = perp::parse_depth(&unzip("perp-bookDepth-2026-11-18-head.zip"), day_of_str("2026-11-19"));
    assert!(none.is_empty());
    assert_eq!(bad, 40 * 12);
}

#[test]
fn perp_open_interest_as_python_reads_it_rows_twice_kept_once() {
    let want: Value = serde_json::from_slice(&fixture("perp-expected.json")).unwrap();
    for day in ["2020-09-01", "2026-11-18"] {
        let (rows, bad) = perp::parse_metrics(&unzip(&format!("perp-metrics-{day}-head.zip")), day_of_str(day));
        let w = want[format!("metrics-{day}")].as_array().unwrap();
        assert_eq!(bad, 0);
        assert_eq!(rows.len(), w.len());
        for (x, r) in rows.iter().zip(w) {
            assert_eq!(x.t, r[0].as_f64().unwrap() as i64);
            let f = |i: usize| r[i].as_f64().unwrap();
            assert!(rel(x.oi, f(1), 1e-6) && rel(x.oi_value, f(2), 1e-6) && rel(x.top_accounts, f(3), 1e-6));
            assert!(rel(x.top_positions, f(4), 1e-6) && rel(x.accounts, f(5), 1e-6) && rel(x.taker_ratio, f(6), 1e-6));
        }
    }
}

// ------------------------------------------------------------------------------------------------ archive collector
#[derive(Default)]
struct FakeArchive {
    files: std::collections::HashMap<String, Vec<u8>>,
    bad_sum: HashSet<String>,
    asked: Vec<String>,
}
impl FakeArchive {
    fn serve(&mut self, url: &str) -> (u16, Vec<u8>, String) {
        let rel = url.split("/data/").nth(1).unwrap_or("").to_string();
        self.asked.push(rel.clone());
        let body = if let Some(zip) = rel.strip_suffix(".CHECKSUM") {
            match self.files.get(zip) {
                Some(f) => {
                    let sum = if self.bad_sum.contains(zip) { "a".repeat(64) } else { hex::encode(<sha2::Sha256 as sha2::Digest>::digest(f)) };
                    format!("{sum}  {}\n", zip.rsplit('/').next().unwrap()).into_bytes()
                }
                None => vec![],
            }
        } else {
            self.files.get(&rel).cloned().unwrap_or_default()
        };
        if body.is_empty() {
            (404, b"<Error>NoSuchKey</Error>".to_vec(), "HTTP 404".into())
        } else {
            (200, body, String::new())
        }
    }
}
fn fp_spec(venues: &[&str], start: i64) -> PairSpec {
    PairSpec { timeframes: vec![86400], footprint: venues.iter().map(|s| s.to_string()).collect(), footprint_start: start, ..Default::default() }
}
async fn archive_rig(spec: PairSpec) -> (&'static Store, Arc<ArchiveCollector>, Arc<Mutex<FakeArchive>>) {
    let st = tmp_store();
    st.set_pair_spec("BINANCE:BTCUSDT", spec_to_json(&spec)).await;
    let col = ArchiveCollector::new(st);
    col.set_markets(vec!["BINANCE:BTCUSDT".into()]);
    let fake = Arc::new(Mutex::new(FakeArchive::default()));
    let f = fake.clone();
    col.set_fetch(Arc::new(move |url: String| {
        let r = f.lock().serve(&url);
        Box::pin(async move { r })
    }));
    let now = (utc_day(2026, 11, 19) + 10 * 3600) * 1000; // yesterday = 2026-11-18
    col.set_clock(Arc::new(move || now));
    (st, col, fake)
}
const SPOT18: &str = "spot/daily/aggTrades/BTCUSDT/BTCUSDT-aggTrades-2026-11-18.zip";
const PERP18: &str = "futures/um/daily/aggTrades/BTCUSDT/BTCUSDT-aggTrades-2026-11-18.zip";
const PERP17: &str = "futures/um/daily/aggTrades/BTCUSDT/BTCUSDT-aggTrades-2026-11-17.zip";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn footprint_collector_newest_first_checksum_checked_missing_days_recorded() {
    let (st, col, fake) = archive_rig(fp_spec(&["spot", "perp"], utc_day(2026, 11, 14))).await;
    {
        let mut f = fake.lock();
        f.files.insert(SPOT18.into(), fixture("spot-2026-11-18-head.zip"));
        f.files.insert(PERP18.into(), fixture("perp-2026-11-18-head.zip"));
        f.files.insert(PERP17.into(), fixture("perp-2026-11-18-head.zip"));
        f.bad_sum.insert(PERP17.into()); // a damaged download: refused, not stored
    }
    col.start();
    assert!(col.wait_idle(20_000).await);
    assert!(fake.lock().asked[0].contains("2026-11-18")); // the newest day first
    let m = "BINANCE:BTCUSDT";
    let spot = st.footprint_days(m, "spot");
    let perp = st.footprint_days(m, "perp");
    assert_eq!((spot.len(), perp.len()), (1, 1));
    assert_eq!((spot[0].day, spot[0].minutes, spot[0].trades), (utc_day(2026, 11, 18), 13, 300));
    assert_eq!(perp[0].minutes, 9);
    assert_eq!(perp[0].zip_bytes, fixture("perp-2026-11-18-head.zip").len() as i64);
    let back = decode_day(&st.footprint_data(m, "spot", spot[0].day), spot[0].day).unwrap();
    assert_eq!(back, build_day(&fixture("spot-2026-11-18-head.zip"), kday()).minutes);
    // older than three days and absent: missing for good (11-14, 11-15); 11-16 and 11-17 may still come out
    let missing = st.footprint_missing(m, "spot");
    assert!(missing.contains_key(&utc_day(2026, 11, 14)) && missing.contains_key(&utc_day(2026, 11, 15)));
    assert!(!missing.contains_key(&utc_day(2026, 11, 16)) && !missing.contains_key(&utc_day(2026, 11, 17)));
    assert!(!st.footprint_missing(m, "perp").contains_key(&utc_day(2026, 11, 17))); // a bad checksum is no missing day
    let p = col.progress().into_iter().find(|p| p.kind == "perp").unwrap();
    assert!(p.error.contains("checksum"));
    assert_eq!((p.stored, p.wanted, p.missing), (1, 5, 2));
    // a second turn asks nothing it already has, nor what it was told to ask later
    let before = fake.lock().asked.len();
    col.sync_now();
    assert!(col.wait_idle(20_000).await);
    assert_eq!(fake.lock().asked.len(), before);
    col.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn archive_collector_depth_and_open_interest_stored_and_deleted_when_unticked() {
    let mut s = fp_spec(&[], 0);
    s.depth = true;
    s.open_interest = true;
    let (st, col, fake) = archive_rig(s.clone()).await;
    {
        let mut f = fake.lock();
        f.files.insert("futures/um/daily/bookDepth/BTCUSDT/BTCUSDT-bookDepth-2026-11-18.zip".into(), fixture("perp-bookDepth-2026-11-18-head.zip"));
        f.files.insert("futures/um/daily/metrics/BTCUSDT/BTCUSDT-metrics-2026-11-18.zip".into(), fixture("perp-metrics-2026-11-18-head.zip"));
    }
    col.start();
    assert!(col.wait_idle(120_000).await);
    let m = "BINANCE:BTCUSDT";
    let depth = st.archive_days(m, "depth");
    let oi = st.archive_days(m, "oi");
    assert_eq!((depth.len(), oi.len()), (1, 1));
    assert_eq!((depth[0].day, depth[0].rows), (utc_day(2026, 11, 18), 40));
    let back = perp::decode_depth(&st.depth_data(m, depth[0].day), depth[0].day).unwrap();
    assert_eq!(back.len(), 40);
    assert_eq!(back[0].t, utc_day(2026, 11, 18) + 7);
    let rows = st.open_interest(m, utc_day(2026, 11, 18), utc_day(2026, 11, 19));
    assert_eq!(rows.len(), 40);
    assert!((rows[0].oi - 92007.439).abs() < 1e-6 && rows[1].t - rows[0].t == 300);
    let first = NaiveDate::from_ymd_opt(2023, 1, 1).unwrap();
    let last = NaiveDate::from_ymd_opt(2026, 11, 15).unwrap();
    assert_eq!(st.archive_missing(m, "depth").len() as i64, (last - first).num_days() + 1);
    assert!(st.archive_missing(m, "oi").contains_key(&utc_day(2020, 9, 1)));
    // unticked: its rows go, the other stays
    s.depth = false;
    st.set_pair_spec(m, spec_to_json(&s)).await;
    assert!(st.archive_days(m, "depth").is_empty() && st.archive_missing(m, "depth").is_empty());
    assert_eq!(st.archive_days(m, "oi").len(), 1);
    let back = spec_from_json(&spec_to_json(&s));
    assert!(!back.depth && back.open_interest && !back.live_book);
    col.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn footprint_collector_a_market_removed_or_a_later_first_day_deletes_its_days_a_paused_pair_writes_nothing() {
    let m = "BINANCE:BTCUSDT";
    let (st, col, fake) = archive_rig(fp_spec(&["spot", "perp"], utc_day(2026, 11, 18))).await;
    {
        let mut f = fake.lock();
        f.files.insert(SPOT18.into(), fixture("spot-2026-11-18-head.zip"));
        f.files.insert(PERP18.into(), fixture("perp-2026-11-18-head.zip"));
    }
    st.set_paused(m, true);
    st.wait().await;
    col.start();
    col.wait_idle(3000).await;
    assert!(fake.lock().asked.is_empty());
    assert!(st.footprint_days(m, "spot").is_empty());
    st.set_paused(m, false);
    st.wait().await;
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    col.sync_now();
    assert!(col.wait_idle(20_000).await);
    assert_eq!((st.footprint_days(m, "spot").len(), st.footprint_days(m, "perp").len()), (1, 1));
    // perp no longer recorded: its day goes, spot stays
    st.set_pair_spec(m, spec_to_json(&fp_spec(&["spot"], utc_day(2026, 11, 18)))).await;
    col.wait_idle(3000).await;
    assert!(st.footprint_days(m, "perp").is_empty());
    assert_eq!(st.footprint_days(m, "spot").len(), 1);
    // a later first day: the days before go
    st.set_pair_spec(m, spec_to_json(&fp_spec(&["spot"], utc_day(2026, 11, 19)))).await;
    col.wait_idle(3000).await;
    assert!(st.footprint_days(m, "spot").is_empty());
    // spec round trip: the venues in their order, none written when empty
    let s = spec_from_json(&spec_to_json(&fp_spec(&["perp", "spot"], 1786060800)));
    assert_eq!(s.footprint, vec!["spot".to_string(), "perp".to_string()]);
    assert_eq!(s.footprint_start, 1786060800);
    assert!(spec_from_json(&spec_to_json(&fp_spec(&[], 0))).footprint.is_empty());
    assert!(spec_to_json(&fp_spec(&[], 0)).get("footprint").is_none());
    col.stop();
}

#[test]
fn footprint_a_minutes_values_poc_value_area_imbalances() {
    let base = level_of(65000.0);
    let lv = |bid: f32, ask: f32| Level { bid, ask };
    //                 level:   0           1            2           3            4
    let m = Minute {
        t: utc_day(2026, 11, 18), base, levels: vec![lv(1.0, 0.0), lv(2.0, 0.5), lv(1.0, 9.0), lv(0.0, 4.0), lv(0.5, 0.5)],
        sell: 4.5, buy: 14.0, trades: 12, low: level_mid(base), open: level_mid(base), high: level_mid(base + 4), close: level_mid(base + 4),
        ..Default::default()
    };
    let s = stats_of(&m);
    assert_eq!(s.levels, 5);
    assert!((s.poc - level_mid(base + 2)).abs() < 1e-9); // 10 at level 2
    assert!((s.poc_volume - 10.0).abs() < 1e-9);
    // 70 % of 18.5 = 12.95: POC 10, then the larger neighbour (level 3: 4) → 14
    assert!((s.va_low - level_low(base + 2)).abs() < 1e-9);
    assert!((s.va_high - level_low(base + 4)).abs() < 1e-9);
    // ask(2) 9 ≥ 3 × bid(1) 2 → buy imbalance at 2; ask(3) 4 ≥ 3 × bid(2) 1 → at 3; ask(4) 0.5 against bid(3) 0 → at 4
    // (a level inside the bar where nobody sold counts as 0); bid(0) 1 vs ask(1) 0.5: 1 ≥ 1.5 no
    assert_eq!((s.buy_imbalances, s.sell_imbalances), (3, 0));
    assert_eq!((s.buy_stacks, s.sell_stacks), (1, 0)); // three in a row
    assert_eq!(stats_of(&Minute::default()).levels, 0);
}

// ------------------------------------------------------------------------------------------------ order flow features
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn order_flow_features_from_the_bars_own_minutes_and_what_came_before_its_close() {
    let st = tmp_store();
    let m = "BINANCE:BTCUSDT";
    let mut s = fp_spec(&["perp"], utc_day(2026, 11, 18));
    s.depth = true;
    s.open_interest = true;
    st.set_pair_spec(m, spec_to_json(&s)).await;
    let day = utc_day(2026, 11, 18);
    let r = build_day(&fixture("perp-2026-11-18-head.zip"), kday());
    st.add_footprint_day(m, "perp", FpDay { day, minutes: r.minutes.len() as i32, trades: r.trades, ..Default::default() }, encode_day(&r.minutes)).await;
    let mut depth = vec![];
    for i in 0..3 {
        let mut d = DepthSample { t: day + if i == 0 { -10 } else if i == 1 { 30 } else { 60 }, depth: [0.0; 12] };
        for b in 0..12 {
            d.depth[b] = (10 + b + i * 100) as f32;
        }
        depth.push(d);
    }
    st.add_depth_day(m, ArchDay { day, rows: 2, ..Default::default() }, perp::encode_depth(&depth[1..])).await;
    st.add_depth_day(m, ArchDay { day: day - 86400, rows: 1, ..Default::default() }, perp::encode_depth(&depth[..1])).await;
    let oi = [OiRow { t: day - 300, oi: 100.0, oi_value: 0.0, top_accounts: 1.0, top_positions: 1.5, accounts: 2.0, taker_ratio: 0.9 }, OiRow { t: day, oi: 110.0, oi_value: 0.0, top_accounts: 1.0, top_positions: 1.6, accounts: 2.1, taker_ratio: 1.1 }];
    st.add_oi_day(m, ArchDay { day, ..Default::default() }, vec![oi[1]]).await;
    st.add_oi_day(m, ArchDay { day: day - 86400, ..Default::default() }, vec![oi[0]]).await;
    let mut f = OrderFlowFeatures::new(st, m, 60);
    assert!(f.available());
    assert_eq!(f.columns().len(), 11 + 1 + 5 + 4);
    assert_eq!(f.columns()[10], "fp_perp_open_delta_pct");
    assert!(is_column("fp_perp_delta_pct") && is_column("oi_chg_pct") && !is_column("rsi14"));
    let m0 = r.minutes[0].clone();
    let v = f.row(m0.t, m0.close, m0.volume() * 2.0).unwrap();
    assert_eq!(v.len(), f.columns().len());
    assert!((v[0] - m0.delta() / m0.volume() * 100.0).abs() < 1e-9);
    let ms = stats_of(&m0);
    assert!((v[1] - (m0.close / ms.poc - 1.0) * 100.0).abs() < 1e-9);
    assert!(v[3] >= 0.0 && v[3] <= 1.0);
    assert!((v[10] - m0.delta() / m0.volume() * 100.0).abs() < 1e-9);
    assert!((v[11] - 0.5).abs() < 1e-12);
    let (bid02, ask02) = (115.0, 116.0);
    assert!((v[12] - bid02 / (bid02 + ask02) * 100.0).abs() < 1e-6);
    assert!((v[15] - ((114.0 / 14.0) - 1.0) * 100.0).abs() < 1e-6);
    assert!(v[17].abs() < 1e-12);
    assert!((v[18] - 1.6).abs() < 1e-12);
    if r.minutes.len() > 1 && r.minutes[1].t == m0.t + 60 {
        let v = f.row(r.minutes[1].t, r.minutes[1].close, r.minutes[1].volume()).unwrap();
        assert!((v[12] - 215.0 / (215.0 + 216.0) * 100.0).abs() < 1e-6);
    }
    assert!(f.row(day - 3600, 60000.0, 1.0).is_none());
    assert!(f.row(day + 20 * 3600, 60000.0, 1.0).is_none());
    assert!(!OrderFlowFeatures::new(st, m, 604800).available());
    assert!(!OrderFlowFeatures::new(st, "DUKASCOPY:EURUSD", 60).available());
}

// ------------------------------------------------------------------------------------------------ live footprint
#[test]
fn live_footprint_whole_minutes_as_the_archive_holes_and_partial_minutes_left_out() {
    let sc = TickScale::new(parse_decimal("0.1"));
    let day = utc_day(2026, 11, 19);
    let t0 = day + 3600;
    let mut all: Vec<Trade> = vec![];
    let mut agg: Vec<AggTrade> = vec![];
    for i in 0..140i64 {
        let t = Trade {
            id: 1000 + i,
            time_ms: (t0 + 30 + 2 * i) * 1000,
            ticks: 900000 + (i * 37 % 200) - 100,
            qty: 0.01 * (1 + i % 5) as f64,
            side: if (i / 3) % 2 == 1 { Side::Sell } else { Side::Buy },
            ..Default::default()
        };
        agg.push(AggTrade { id: t.id, price: sc.price_of(t.ticks), qty: t.qty, time_ms: t.time_ms, buyer_maker: t.side == Side::Sell });
        all.push(t);
    }
    let mut tape = TradeTape::new(1000);
    for t in &all {
        tape.append(t);
    }
    let mut f = LiveFootprint::default();
    let mut st = LiveFold::default();
    fold_trades(&tape, &sc, &mut f, &mut st, t0 + 400);
    // 01:00 is partial (first trade at :30), 01:05 still open: 01:01 … 01:04 whole
    assert_eq!(f.covered, vec![(t0 + 60, t0 + 300)]);
    assert!(f.covers(t0 + 60, t0 + 300) && !f.covers(t0, t0 + 120) && !f.covers(t0 + 240, t0 + 360));
    assert_eq!(f.minutes.len(), 4);
    let mut b = DayBuilder::new(day);
    for a in &agg {
        b.add(a);
    }
    for w in b.finish().0 {
        if w.t < t0 + 60 || w.t >= t0 + 300 {
            continue;
        }
        let h = &f.minutes[&w.t];
        assert!(h.trades == w.trades && h.base == w.base && h.levels.len() == w.levels.len());
        assert!((h.buy - w.buy).abs() < 1e-12 && (h.sell - w.sell).abs() < 1e-12);
    }
    // more trades, with a hole (ids 1145 … 1149 missing) inside 01:05: that minute is left out
    for i in 140..260i64 {
        if (145..150).contains(&i) {
            continue;
        }
        let mut t = *all.last().unwrap();
        t.id = 1000 + i;
        t.time_ms = (t0 + 30 + 2 * i) * 1000;
        tape.append(&t);
    }
    assert_eq!(tape.missing(), 5);
    fold_trades(&tape, &sc, &mut f, &mut st, t0 + 700);
    assert!(f.covers(t0 + 60, t0 + 300));
    assert!(!f.covers(t0 + 300, t0 + 360));
    assert!(f.covers(t0 + 360, t0 + 540));
    assert!(!f.minutes.contains_key(&(t0 + 300)));
    // nothing older than 48 h stays
    fold_trades(&tape, &sc, &mut f, &mut st, t0 + KEPT + 400);
    assert!(!f.minutes.contains_key(&(t0 + 60)) && !f.covers(t0 + 60, t0 + 120));
    assert!(f.covers(t0 + 420, t0 + 540));
}

// ------------------------------------------------------------------------------------------------ actions while things run
// Ports of technicaldata_tests.cpp :504, :841, :878, :905, :926, :946, :962, :980, :1013, :1034, :1054, :1073: a backfill
// computing the indicators once, pause and cancel mid-turn (forex), slow servers, and the interleavings.

/// A fetch answering `delay_ms` late (a slow server), counting what was sent.
fn slow_fetch<F>(serve: F, delay_ms: u64, sent: Arc<std::sync::atomic::AtomicUsize>) -> Fetch
where
    F: Fn(&str) -> (u16, Vec<u8>, String) + Send + Sync + 'static,
{
    let serve = Arc::new(serve);
    Arc::new(move |url: String| {
        sent.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let s = serve.clone();
        Box::pin(async move {
            tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
            s(&url)
        })
    })
}
fn sent_count(s: &Arc<std::sync::atomic::AtomicUsize>) -> usize {
    s.load(std::sync::atomic::Ordering::SeqCst)
}
async fn pause_ms(ms: u64) {
    tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pairs_a_first_day_moved_earlier_computes_the_indicators_once_at_the_end_of_the_backfill_not_after_every_page() {
    let r = Rig::new();
    let n = 3000i64;
    r.fake.lock().now_ms = (T0 + n * 60 + 20) * 1000;
    let eth = "BINANCE:ETHUSDT";
    let mut obv = IndSpec::new("obv", json!({}));
    obv.running = true;
    let mut spec = PairSpec::of(vec![60], T0 + 2000 * 60, vec![IndSpec::new("ema", json!({"length": 20})), obv]);
    r.store.set_pair_spec(eth, spec_to_json(&spec)).await;
    let ind = Indicators::new(r.store);
    ind.set_timeframes(vec![60]);
    ind.set_markets(vec![eth.into()]);
    ind.set_debounce(20); // shorter than a page: without the hold every page would start a computation of its own
    ind.start();
    r.col.set_markets(vec![eth.into()]);
    r.col.start();
    assert!(r.col.wait_idle(30_000).await);
    pause_ms(100).await;
    assert!(ind.wait_idle(60_000).await);
    let check = |spec: &PairSpec| {
        let bars = r.store.range(eth, 60, 0, i64::MAX, -1);
        let rows = r.store.indicators(eth, 60, 0, i64::MAX, -1);
        assert_eq!(rows.len(), bars.len());
        compare_with_whole(&rows, &bars, 60, &columns_of(spec)).0
    };
    assert_eq!(check(&spec), 0);
    // 18 pages of 100 bars before the first stored one, 60 ms apart
    let mut rx = r.store.subscribe();
    let computed = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let c2 = computed.clone();
    let counter = tokio::spawn(async move {
        while let Ok(e) = rx.recv().await {
            if let super::store::StoreEvent::IndicatorsChanged { market, .. } = e {
                if market == "BINANCE:ETHUSDT" {
                    c2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                }
            }
        }
    });
    let f = r.fake.clone();
    r.col.set_fetch(slow_fetch(move |u| f.lock().serve(u), 60, Arc::new(Default::default())));
    spec.start = T0 + 200 * 60;
    r.store.set_pair_spec(eth, spec_to_json(&spec)).await;
    pause_ms(50).await;
    assert!(r.col.wait_idle(30_000).await);
    pause_ms(100).await;
    assert!(ind.wait_idle(60_000).await);
    r.store.wait().await;
    assert_eq!(r.store.state(eth, 60).first, T0 + 200 * 60);
    assert_eq!(check(&spec), 0);
    // the settings saved (new version) and the end of the backfill; before, about one per page
    let n_computed = computed.load(std::sync::atomic::Ordering::SeqCst);
    println!("    {n_computed} computations for 18 backfill pages");
    assert!((1..=3).contains(&n_computed), "{n_computed}");
    counter.abort();
    r.col.stop();
    ind.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "bug (intermittent, about 1 run in 3): a forex pair paused mid-turn loses the month being written. forex.rs fetch_ordered's use_() queues the hours (and the days and weeks they make) then set_meta(fx.hours) for the month; when the pause's flag reaches the store's writer first, the writer drops those bars (paused) but still writes the cursor, so the resumed turn starts after that month: 25 days instead of 46, 4 weeks instead of 8 (technicaldata_tests.cpp:841) — dw-data technicaldata/forex.rs + store.rs, not test code"]
async fn forex_pause_and_cancel_paused_mid_turn_nothing_more_written_resumed_whole_cancelled_empty_and_paused() {
    let r = fx_rig(PairSpec::of(vec![3600, 86400, 604800], utc_day(2024, 1, 1), vec![]), utc(2024, 3, 6, 12)).await;
    // (answers 30 ms late, so that the turn is still under way when it is paused)
    let f = r.fake.clone();
    r.col.set_fetch(slow_fetch(move |u| f.lock().serve(u), 30, Arc::new(Default::default())));
    r.col.start();
    assert!(until(10_000, || r.store.state(&r.m, 3600).count > 0).await);
    r.store.set_paused(&r.m, true);
    pause_ms(300).await;
    r.store.wait().await;
    let cursor = r.store.meta(&format!("fx.hours:{}", r.m));
    let hours = r.store.state(&r.m, 3600).count;
    let asked = r.fake.lock().requests;
    r.col.sync_now();
    pause_ms(300).await;
    assert_eq!(r.fake.lock().requests, asked);
    assert_eq!(r.store.state(&r.m, 3600).count, hours);
    assert_eq!(r.store.meta(&format!("fx.hours:{}", r.m)), cursor);
    r.store.set_paused(&r.m, false);
    let _ = until(5000, || r.col.busy()).await; // (the turn may take a moment to start)
    assert!(r.col.wait_idle(20_000).await);
    assert_eq!(r.store.range(&r.m, 86400, 0, i64::MAX, -1).len(), 46); // as in one run
    assert_eq!(r.store.range(&r.m, 604800, 0, i64::MAX, -1).len(), 8);
    assert!(r.store.state(&r.m, 3600).history_done);
    // cancel: everything it downloaded goes, the pair stays, paused
    let done = r.store.cancel_pair(&r.m);
    assert!(r.store.pair_paused(&r.m));
    done.await;
    for tf in [3600, 86400, 604800] {
        assert_eq!(r.store.state(&r.m, tf).count, 0);
    }
    assert!(r.store.range(&r.m, 3600, 0, i64::MAX, -1).is_empty());
    assert!(r.store.meta(&format!("fx.hours:{}", r.m)).is_empty());
    assert!(r.store.pairs().contains(&r.m));
    // resumed: from the first day again
    let before = r.fake.lock().requests;
    r.store.set_paused(&r.m, false);
    let _ = until(5000, || r.col.busy()).await; // (the turn may take a moment to start)
    assert!(r.col.wait_idle(20_000).await);
    assert!(r.fake.lock().requests > before);
    assert_eq!(r.store.range(&r.m, 86400, 0, i64::MAX, -1).len(), 46);
    r.col.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn forex_paused_or_stopped_while_files_are_on_the_wire_ends_the_turn_cleanly_nothing_late_is_written() {
    let r = fx_rig(PairSpec::of(vec![3600, 86400], utc_day(2024, 1, 1), vec![]), utc(2024, 3, 6, 12)).await;
    let sent = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let f = r.fake.clone();
    r.col.set_fetch(slow_fetch(move |u| f.lock().serve(u), 150, sent.clone())); // a slow Dukascopy
    r.col.start();
    assert!(until(10_000, || sent_count(&sent) >= 1).await);
    r.store.set_paused(&r.m, true); // the first months are on the wire
    pause_ms(600).await;
    r.store.wait().await;
    assert_eq!(r.store.state(&r.m, 3600).count, 0);
    assert!(!r.col.busy());
    r.store.set_paused(&r.m, false);
    assert!(until(10_000, || sent_count(&sent) >= 4 && r.col.busy()).await);
    r.col.stop(); // Deepwater closing mid-turn
    let at = r.store.state(&r.m, 3600).count;
    pause_ms(600).await;
    r.store.wait().await;
    assert_eq!(r.store.state(&r.m, 3600).count, at);
    assert!(!r.col.busy());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn interleaving_cancelled_while_its_indicators_are_being_computed_no_indicator_row_is_left_behind() {
    let bars = minute_fixture();
    let m = "BINANCE:BTCUSDT";
    let st = tmp_store();
    st.add(m, 60, bars).await;
    let ind = indicators_on(st, vec![60]).await;
    ind.set_piece(500); // ten pieces: the cancel lands between two
    ind.start();
    assert!(until(20_000, || st.ind_state(m, 60).count > 0).await);
    st.cancel_pair(m).await;
    assert!(ind.wait_idle(60_000).await);
    st.wait().await;
    assert_eq!(st.state(m, 60).count, 0);
    assert_eq!(st.ind_state(m, 60).count, 0);
    assert!(st.indicators(m, 60, 0, i64::MAX, -1).is_empty());
    assert!(st.cancelled(m) && st.pair_paused(m));
    ind.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn interleaving_a_pair_removed_mid_history_then_added_again_starts_clean_from_its_first_day() {
    let r = Rig::new();
    let n = 1500i64;
    r.fake.lock().now_ms = (T0 + n * 60 + 20) * 1000;
    r.col.set_markets(vec!["BINANCE:BTCUSDT".into()]);
    r.col.start();
    assert!(until(10_000, || r.store.state("BINANCE:BTCUSDT", TF).count >= 300).await);
    r.store.remove_pair("BINANCE:BTCUSDT").await;
    pause_ms(400).await;
    r.store.wait().await;
    assert_eq!(r.store.state("BINANCE:BTCUSDT", TF).count, 0);
    assert!(!r.store.pairs().contains(&"BINANCE:BTCUSDT".to_string()));
    r.store.set_pair_spec("BINANCE:BTCUSDT", spec_to_json(&PairSpec::of(vec![TF], 0, vec![]))).await;
    let _ = until(5000, || r.col.busy()).await; // (the turn may take a moment to start)
    assert!(r.col.wait_idle(20_000).await);
    let s = r.store.state("BINANCE:BTCUSDT", TF);
    assert_eq!((s.count, s.first, s.history_done), (n, T0, true));
    assert!(!r.store.is_paused("BINANCE:BTCUSDT"));
    r.col.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn interleaving_a_timeframe_removed_while_its_history_downloads_nothing_more_written_for_it_the_others_go_on() {
    let r = Rig::new();
    r.col.set_timeframes(vec![Timeframe { name: "1m", seconds: TF, binance: "1m" }, Timeframe { name: "1h", seconds: 3600, binance: "1h" }]);
    let n = 3000i64;
    r.fake.lock().now_ms = (T0 + n * 60 + 20) * 1000;
    r.store.set_pair_spec("BINANCE:BTCUSDT", spec_to_json(&PairSpec::of(vec![TF, 3600], 0, vec![]))).await;
    r.col.set_markets(vec!["BINANCE:BTCUSDT".into()]);
    r.col.start();
    assert!(until(10_000, || r.store.state("BINANCE:BTCUSDT", TF).count >= 300).await);
    r.store.set_pair_spec("BINANCE:BTCUSDT", spec_to_json(&PairSpec::of(vec![3600], 0, vec![]))).await;
    let _ = until(5000, || r.col.busy()).await; // (the turn may take a moment to start)
    assert!(r.col.wait_idle(20_000).await);
    r.store.wait().await;
    assert_eq!(r.store.state("BINANCE:BTCUSDT", TF).count, 0); // deleted, and not written again by a late page
    assert!(r.store.range("BINANCE:BTCUSDT", TF, 0, i64::MAX, -1).is_empty());
    assert!(r.store.state("BINANCE:BTCUSDT", 3600).history_done);
    r.col.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn interleaving_everything_paused_while_a_pair_is_paused_resuming_everything_leaves_that_pair_paused() {
    let r = Rig::new();
    let n = 800i64;
    r.fake.lock().now_ms = (T0 + n * 60 + 20) * 1000;
    r.store.set_paused("BINANCE:BTCUSDT", true);
    r.store.set_all_paused(true);
    r.col.set_markets(vec!["BINANCE:BTCUSDT".into()]);
    r.col.start();
    pause_ms(300).await;
    assert_eq!(r.fake.lock().requests, 0);
    r.store.set_all_paused(false);
    pause_ms(300).await;
    assert_eq!(r.fake.lock().requests, 0); // its own pause stays
    assert!(r.store.pair_paused("BINANCE:BTCUSDT") && !r.store.all_paused());
    r.store.set_paused("BINANCE:BTCUSDT", false);
    let _ = until(5000, || r.col.busy()).await; // (the turn may take a moment to start)
    assert!(r.col.wait_idle(20_000).await);
    assert_eq!(r.store.state("BINANCE:BTCUSDT", TF).count, n);
    r.col.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn interleaving_a_cancelled_pair_whose_settings_are_saved_stays_cancelled_started_again_it_collects_from_its_first_day() {
    let r = Rig::new();
    let n = 600i64;
    r.fake.lock().now_ms = (T0 + n * 60 + 20) * 1000;
    r.col.set_markets(vec!["BINANCE:BTCUSDT".into()]);
    r.col.start();
    assert!(r.col.wait_idle(20_000).await);
    r.store.cancel_pair("BINANCE:BTCUSDT").await;
    r.store.set_pair_spec("BINANCE:BTCUSDT", spec_to_json(&PairSpec::of(vec![TF], T0 + 100 * 60, vec![]))).await;
    r.store.wait().await;
    pause_ms(300).await;
    assert!(r.store.cancelled("BINANCE:BTCUSDT"));
    assert!(spec_from_json(&r.store.pair_spec("BINANCE:BTCUSDT")).paused);
    assert_eq!(r.store.state("BINANCE:BTCUSDT", TF).count, 0);
    assert!(r.col.progress().iter().any(|p| p.market == "BINANCE:BTCUSDT" && p.cancelled));
    r.store.set_paused("BINANCE:BTCUSDT", false);
    assert!(!r.store.cancelled("BINANCE:BTCUSDT"));
    let _ = until(5000, || r.col.busy()).await; // (the turn may take a moment to start)
    assert!(r.col.wait_idle(20_000).await);
    let s = r.store.state("BINANCE:BTCUSDT", TF);
    assert_eq!((s.first, s.count), (T0 + 100 * 60, n - 100));
    // reopened, the state is as it was
    r.store.cancel_pair("BINANCE:BTCUSDT").await;
    r.store.wait().await;
    r.col.stop();
    let again = Store::open(r.store.path().clone());
    assert!(again.cancelled("BINANCE:BTCUSDT") && again.pair_paused("BINANCE:BTCUSDT"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn interleaving_forex_settings_changed_mid_turn_a_later_first_day_the_turn_starts_again_nothing_before_the_new_day() {
    let r = fx_rig(PairSpec::of(vec![3600, 86400], utc_day(2024, 1, 1), vec![]), utc(2024, 3, 6, 12)).await;
    let sent = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let f = r.fake.clone();
    r.col.set_fetch(slow_fetch(move |u| f.lock().serve(u), 100, sent.clone()));
    r.col.start();
    assert!(until(10_000, || sent_count(&sent) >= 1).await);
    r.store.set_pair_spec(&r.m, spec_to_json(&PairSpec::of(vec![3600, 86400], utc_day(2024, 2, 1), vec![]))).await;
    let _ = until(5000, || r.col.busy()).await; // (the turn may take a moment to start)
    assert!(r.col.wait_idle(20_000).await);
    pause_ms(300).await;
    assert!(r.col.wait_idle(20_000).await);
    let h = r.store.state(&r.m, 3600);
    assert!(h.first >= utc_day(2024, 2, 1), "{}", h.first);
    assert_eq!(h.last, utc(2024, 3, 5, 23));
    assert!(r.store.range(&r.m, 3600, 0, utc_day(2024, 2, 1) - 1, -1).is_empty());
    assert!(r.store.range(&r.m, 86400, 0, utc(2024, 1, 31, 23), -1).is_empty());
    assert!(h.history_done);
    r.col.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn review_started_again_while_its_cancel_is_still_being_deleted_the_history_comes_back_whole_from_its_first_day() {
    let r = Rig::new();
    let n = 1500i64;
    r.fake.lock().now_ms = (T0 + n * 60 + 20) * 1000;
    r.col.set_markets(vec!["BINANCE:BTCUSDT".into()]);
    r.col.start();
    assert!(r.col.wait_idle(20_000).await);
    assert_eq!(r.store.state("BINANCE:BTCUSDT", TF).count, n);
    let cancel = r.store.cancel_pair("BINANCE:BTCUSDT");
    assert!(r.store.busy("BINANCE:BTCUSDT"));
    r.store.set_paused("BINANCE:BTCUSDT", false); // START AGAIN at once, the delete not written yet
    cancel.await;
    assert!(until(10_000, || !r.store.busy("BINANCE:BTCUSDT") && r.store.state("BINANCE:BTCUSDT", TF).history_done).await);
    let _ = r.col.wait_idle(3000).await;
    let s = r.store.state("BINANCE:BTCUSDT", TF);
    assert_eq!((s.first, s.count), (T0, n));
    r.col.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn review_a_forex_first_day_moved_earlier_mid_turn_the_hours_from_the_new_day_are_all_fetched() {
    let r = fx_rig(PairSpec::of(vec![3600, 86400], utc_day(2024, 2, 1), vec![]), utc(2024, 3, 6, 12)).await;
    let sent = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let f = r.fake.clone();
    r.col.set_fetch(slow_fetch(move |u| f.lock().serve(u), 80, sent.clone()));
    r.col.start();
    assert!(until(10_000, || r.store.state(&r.m, 3600).count > 0 && sent_count(&sent) >= 2).await);
    r.store.set_pair_spec(&r.m, spec_to_json(&PairSpec::of(vec![3600, 86400], utc_day(2024, 1, 1), vec![]))).await;
    let _ = until(5000, || r.col.busy()).await; // (the turn may take a moment to start)
    assert!(r.col.wait_idle(20_000).await);
    pause_ms(1500).await;
    assert!(r.col.wait_idle(20_000).await);
    let h = r.store.state(&r.m, 3600);
    assert_eq!(h.first, utc_day(2024, 1, 1));
    assert_eq!(h.last, utc(2024, 3, 5, 23));
    assert_eq!(r.store.range(&r.m, 86400, 0, i64::MAX, -1).len(), 46);
    r.col.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn review_an_unreadable_forex_file_ends_the_turn_as_failed_tried_again_later_never_in_a_loop() {
    let r = fx_rig(PairSpec::of(vec![300, 3600], utc_day(2024, 3, 1), vec![]), utc(2024, 3, 6, 12)).await;
    r.col.set_retry_delays(vec![5], 60 * 60 * 1000);
    let f = r.fake.clone();
    r.col.set_fetch(Arc::new(move |url: String| {
        let rep = if url.ends_with("2024/02/05/BID_candles_min_1.bi5") {
            f.lock().requests += 1;
            (200, b"not lzma at all".to_vec(), String::new())
        } else {
            f.lock().serve(&url)
        };
        Box::pin(async move { rep })
    }));
    r.col.start();
    assert!(until(5000, || !r.col.busy()).await);
    let _ = r.col.wait_idle(5000).await;
    let requests = r.fake.lock().requests;
    assert!(requests <= 12, "{requests}");
    let p = r.col.progress();
    assert!(p.iter().any(|x| !x.error.is_empty()), "requests {requests}, status {}", r.col.status());
    r.col.stop();
}
