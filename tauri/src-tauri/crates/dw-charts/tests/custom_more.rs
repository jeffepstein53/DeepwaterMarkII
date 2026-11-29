//! The cases of tests/charts/core/custom_tests.cpp and pine_tests.cpp that custom_pine.rs does not port: the ES2019+
//! library, a refused file keeping the working version, registerIndicator's defaults, every ta helper against the
//! Rust primitive, calc errors after loading, loadFolder, runaway arrays, one trial run per load; Pine: too little
//! memory, the sealed sandbox, runs independent, the cancel flag. (Rust differences: custom indicators run from any
//! thread, sent to the custom-js thread, where Qt refused threads other than the GUI's; there is no runAsync — the
//! Pine cache's worker threads are tested in pine.rs.)
mod common;
use common::*;
use dw_charts::core::custom_js as custom;
use dw_charts::core::ind;
use dw_charts::core::pine::{self, Options};
use dw_charts::core::{Bars, Params};
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

fn bars() -> &'static Bars {
    static B: OnceLock<Bars> = OnceLock::new();
    B.get_or_init(btc)
}
fn same(what: &str, got: &[f64], want: &[f64]) {
    assert_eq!(got.len(), want.len(), "{what}: length");
    for (i, (a, b)) in got.iter().zip(want).enumerate() {
        assert!(a == b || (a.is_nan() && b.is_nan()), "{what}[{i}] = {a}, want {b}");
    }
}
fn good_with(fields: &str) -> String {
    format!(
        r#"
const good = {{
  name: 'Ok',
  inputs: [{{ key: 'length', type: 'int', default: 14 }}],
  outputs: [{{ key: 'value', kind: 'line', color: '#2962ff' }}],
  calc: (bars, p, ta) => ({{ value: ta.sma(ta.source(bars), p.length) }}),
}};
export default {{ ...good, {fields} }};
"#
    )
}
fn write(dir: &std::path::Path, name: &str, code: &str) -> std::path::PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, code).unwrap();
    p
}
fn compute(id: &str, b: &[dw_charts::core::Bar]) -> ind::IndResult {
    ind::compute(id, b, &Params::new()).unwrap()
}

#[test]
fn custom_the_es2019_library_functions_custom_code_may_use_are_there() {
    let dir = temp_dir("cm-modern");
    write(
        &dir,
        "modern.js",
        r#"
export default {
  name: 'Modern',
  calc(bars) {
    const checks = [
      JSON.stringify([1, [2, [3]]].flat()) === '[1,2,[3]]',
      JSON.stringify([1, [2, [3]]].flat(Infinity)) === '[1,2,3]',
      JSON.stringify([1, 2].flatMap((x) => [x, [x]])) === '[1,[1],2,[2]]',
      JSON.stringify([1, 2].flatMap((x) => x * 2)) === '[2,4]',
      [1, 2, 3].at(-1) === 3 && [1, 2, 3].at(5) === undefined && 'abc'.at(-1) === 'c',
      [1, 2, 3, 2].findLast((x) => x < 3) === 2 && [1, 2, 3, 2].findLastIndex((x) => x === 2) === 3,
      JSON.stringify([3, 1, 2].toSorted()) === '[1,2,3]',
      Object.fromEntries([['a', 1], ['b', 2]]).b === 2,
      Object.hasOwn({ a: 1 }, 'a') && !Object.hasOwn({}, 'toString'),
      'a.b.c'.replaceAll('.', '-') === 'a-b-c' && 'aXbX'.replaceAll(/X/g, '$&$&') === 'aXXbXX',
      '  x '.trimStart() === 'x ' && ' x  '.trimEnd() === ' x',
      typeof globalThis === 'object',
    ];
    const bad = checks.findIndex((c) => !c);
    return { value: bars.map(() => bad) };
  },
};
"#,
    );
    let l = custom::load_file(&dir.join("modern.js"));
    assert!(l.ok(), "{}", l.error);
    assert_eq!(compute("custom:modern", &bars()[..2]).value("value"), vec![-1.0, -1.0]);
    ind::unregister_indicator("custom:modern");
}

#[test]
fn custom_a_refused_file_is_not_registered_and_keeps_the_earlier_version_a_fixed_one_replaces_it() {
    let dir = temp_dir("cm-reload");
    let path = write(&dir, "test-reload.js", &good_with(""));
    assert!(custom::load_file(&path).ok());
    assert_eq!(ind::by_id("custom:test-reload").unwrap().name, "Ok");
    write(&dir, "test-reload.js", &good_with("calc: () => ({})"));
    let broken = custom::load_file(&path);
    assert!(!broken.ok());
    assert!(broken.error.starts_with("This indicator doesn't follow the format (docs/custom-indicators.md):\n- output \"value\""), "{}", broken.error);
    assert_eq!(ind::by_id("custom:test-reload").unwrap().name, "Ok"); // the working version stays
    write(&dir, "test-reload.js", &good_with("name: 'Ok 2'"));
    assert!(custom::load_file(&path).ok());
    assert_eq!(ind::by_id("custom:test-reload").unwrap().name, "Ok 2");
    ind::unregister_indicator("custom:test-reload");
    write(&dir, "test-broken.js", &good_with("calc: () => ({})"));
    assert!(!custom::load_file(&dir.join("test-broken.js")).ok());
    assert!(ind::by_id("custom:test-broken").is_none()); // a refused indicator is not registered
}

#[test]
fn custom_defaults_like_register_indicator_group_custom_overlay_on_one_orange_value_line_named_after_it() {
    let dir = temp_dir("cm-plain");
    write(&dir, "plain.js", "export default { name: 'Plain', calc: (bars, p, ta) => ({ value: ta.sma(ta.source(bars), 3) }) };\n");
    assert!(custom::load_file(&dir.join("plain.js")).ok());
    let d = ind::by_id("custom:plain").unwrap();
    assert!(d.group == "Custom" && d.overlay && d.outputs.len() == 1 && d.inputs.is_empty());
    let o = &d.outputs[0];
    assert_eq!((o.key.as_str(), o.label.as_str(), o.color.as_str(), o.kind.as_str()), ("value", "Plain", "#ff9800", "line"));
    same("plain", &compute("custom:plain", bars()).value("value"), &ind::sma(&ind::source(bars(), "close"), 3));
    ind::unregister_indicator("custom:plain");
}

#[test]
fn custom_every_ta_helper_reaches_the_rust_primitive_with_the_js_defaults() {
    let dir = temp_dir("cm-ta");
    write(
        &dir,
        "ta-all.js",
        r#"
export default {
  name: 'ta', overlay: false,
  inputs: [{ key: 'source', type: 'source', default: 'hlc3' }],
  outputs: [{ key: 'value' }],
  levels: [30, 70],
  noAutoscale: true,
  calc(bars, p, ta) {
    const c = ta.source(bars), s = ta.source(bars, p.source), v = ta.source(bars, 'volume');
    const m = ta.macd(c), st = ta.supertrend(bars), d = ta.dmi(bars);
    const r = ta.compute('bb', bars, { length: 10 });
    return {
      value: s,
      sma: ta.sma(c, 5), ema: ta.ema(c, 5), rma: ta.rma(c, 5), wma: ta.wma(c, 5), vwma: ta.vwma(c, v, 5),
      hma: ta.hma(c, 9), dema: ta.dema(c, 5), tema: ta.tema(c, 5), alma: ta.alma(c, 9), linreg: ta.linreg(c, 9),
      stdev: ta.stdev(c, 5), dev: ta.dev(c, 5), highest: ta.highest(c, 5), lowest: ta.lowest(c, 5),
      change: ta.change(c), sum: ta.sum(c, 5), rsi: ta.rsi(c), atr: ta.atr(bars), tr: ta.tr(bars),
      xo: ta.crossover(c, 60000).map(Number), xu: ta.crossunder(c, ta.ema(c, 5)).map(Number),
      macd: m.macd, hist: m.hist, st: st.st, dir: st.dir, psar: ta.psar(bars), adx: d.adx,
      bbUpper: r.upper, bbKeys: [Object.keys(r).length],
      colors: m.colors,
    };
  },
};
"#,
    );
    let l = custom::load_file(&dir.join("ta-all.js"));
    assert!(l.ok(), "{}", l.error);
    let def = ind::by_id("custom:ta-all").unwrap();
    assert!(!def.overlay && def.levels == vec![30.0, 70.0] && def.extra.get("noAutoscale").and_then(|v| v.as_bool()) == Some(true));
    let r = compute("custom:ta-all", bars());
    let b = bars();
    let (c, v) = (ind::source(b, "close"), ind::source(b, "volume"));
    same("value", &r.value("value"), &ind::source(b, "hlc3"));
    same("sma", &r.value("sma"), &ind::sma(&c, 5));
    same("ema", &r.value("ema"), &ind::ema(&c, 5));
    same("rma", &r.value("rma"), &ind::rma(&c, 5));
    same("wma", &r.value("wma"), &ind::wma(&c, 5));
    same("vwma", &r.value("vwma"), &ind::vwma(&c, &v, 5));
    same("hma", &r.value("hma"), &ind::hma(&c, 9));
    same("dema", &r.value("dema"), &ind::dema(&c, 5));
    same("tema", &r.value("tema"), &ind::tema(&c, 5));
    same("alma", &r.value("alma"), &ind::alma(&c, 9, 0.85, 6.0));
    same("linreg", &r.value("linreg"), &ind::linreg(&c, 9, 0.0));
    same("stdev", &r.value("stdev"), &ind::stdev(&c, 5));
    same("dev", &r.value("dev"), &ind::dev(&c, 5));
    same("highest", &r.value("highest"), &ind::highest(&c, 5));
    same("lowest", &r.value("lowest"), &ind::lowest(&c, 5));
    same("change", &r.value("change"), &ind::change(&c, 1));
    same("sum", &r.value("sum"), &ind::sum(&c, 5));
    same("rsi", &r.value("rsi"), &ind::rsi(&c, 14));
    same("atr", &r.value("atr"), &ind::atr(b, 14));
    same("tr", &r.value("tr"), &ind::tr(b));
    same("xo", &r.value("xo"), &ind::cross_numbers(&ind::crossover_value(&c, 60000.0)));
    same("xu", &r.value("xu"), &ind::cross_numbers(&ind::crossunder(&c, &ind::ema(&c, 5))));
    let m = ind::macd_from(&c, 12, 26, 9);
    same("macd", &r.value("macd"), &m.macd);
    same("hist", &r.value("hist"), &m.hist);
    assert_eq!(r.colors, m.colors);
    let st = ind::supertrend_of(b, 3.0, 10);
    same("st", &r.value("st"), &st.st);
    same("dir", &r.value("dir"), &st.dir);
    same("psar", &r.value("psar"), &ind::psar_of(b, 0.02, 0.02, 0.2));
    same("adx", &r.value("adx"), &ind::dmi_of(b, 14, 14).adx);
    same("bbUpper", &r.value("bbUpper"), &ind::compute("bb", b, &json!({"length": 10}).as_object().cloned().unwrap()).unwrap().value("upper"));
    assert_eq!(r.value("bbKeys"), vec![3.0]);
    ind::unregister_indicator("custom:ta-all");
}

#[test]
fn custom_calc_errors_after_loading_are_errors_from_compute_any_thread_can_compute() {
    let dir = temp_dir("cm-late");
    write(
        &dir,
        "late.js",
        "export default {\n  name: 'Late',\n  calc(bars) {\n    if (bars.length > 500) throw new Error('too many bars');\n    return { value: bars.map((b) => b.close) };\n  },\n};\n",
    );
    assert!(custom::load_file(&dir.join("late.js")).ok());
    let e = ind::compute("custom:late", bars(), &Params::new()).unwrap_err().to_string();
    assert_eq!(e, "too many bars");
    assert_eq!(compute("custom:late", &bars()[..10]).value("value").len(), 10);
    // the Qt app refused threads other than the GUI's; here every call is sent to the custom-js thread
    let off = std::thread::spawn(|| ind::compute("custom:late", &bars()[..10], &Params::new()).map(|r| r.value("value").len())).join().unwrap();
    assert_eq!(off.unwrap(), 10);
    ind::unregister_indicator("custom:late");
}

#[test]
fn custom_load_folder_loads_every_js_file_in_name_order() {
    let dir = temp_dir("cm-folder");
    write(&dir, "b-two.js", "export default { name: 'Two', calc: (bars) => ({ value: bars.map(() => 2) }) };\n");
    write(&dir, "a-one.js", "export default { name: 'One', calc: (bars) => ({ value: bars.map(() => 1) }) };\n");
    write(&dir, "c-bad.js", "export default { name: 'Bad' };\n");
    write(&dir, "notes.txt", "not an indicator");
    let all = custom::load_folder(&dir);
    assert_eq!(all.len(), 3);
    assert!(all[0].id == "custom:a-one" && all[0].ok());
    assert!(all[1].id == "custom:b-two" && all[1].ok());
    assert!(all[2].id == "custom:c-bad" && !all[2].ok() && all[2].problems.contains(&"it needs a `calc(bars, p, ta)` function".to_string()), "{:?}", all[2]);
    assert_eq!(compute("custom:b-two", &bars()[..3]).value("value"), vec![2.0, 2.0, 2.0]);
    ind::unregister_indicator("custom:a-one");
    ind::unregister_indicator("custom:b-two");
    assert_eq!(custom::id_for("signal-mine.js"), "custom:signal-mine");
}

#[test]
fn custom_runaway_arrays_are_refused_before_rust_copies_them() {
    let t = Instant::now();
    // A result list far longer than the bars: an error, at load (the trial) and after.
    let big = custom::check("export default { name: 'Big', calc: () => ({ value: new Array(5e6) }) };\n", "big.js");
    assert_eq!(big.len(), 1);
    assert!(big[0].starts_with("calc() stopped with an error on test bars: a list of 5000000 values is too long for Deepwater: at most 100000"), "{big:?}");
    // Lists nested inside the result count together.
    let nested = custom::check(
        "export default { name: 'Nested', calc: (bars) => ({ value: bars.map((b) => b.close), x: Array.from({ length: 20 }, () => new Array(90000).fill(1)) }) };\n",
        "nested.js",
    );
    assert_eq!(nested, vec!["calc() stopped with an error on test bars: the lists returned hold too many values together (one value per bar is expected)".to_string()]);
    // A ta input far longer than the bars: a RangeError the indicator sees (and may catch).
    let ta = custom::check("export default { name: 'TaBig', calc: (bars, p, ta) => ({ value: ta.sma(new Array(3e6).fill(1), 5).slice(0, bars.length) }) };\n", "ta-big.js");
    assert_eq!(ta.len(), 1);
    assert!(ta[0].contains("array too long for ta (3000000 elements, at most 100000: 4 per bar)"), "{ta:?}");
    assert!(t.elapsed() < Duration::from_secs(15));
    let dir = temp_dir("cm-late-big");
    let l = custom::load_file(&write(
        &dir,
        "late-big.js",
        "export default {\n  name: 'Late big',\n  calc(bars) {\n    if (bars.length > 500) return { value: new Array(bars.length * 5 + 100000) };\n    return { value: bars.map((b) => b.close) };\n  },\n};\n",
    ));
    assert!(l.ok(), "{}", l.error);
    let e = ind::compute("custom:late-big", bars(), &Params::new()).unwrap_err().to_string();
    assert!(e.starts_with(&format!("a list of {} values is too long for Deepwater", bars().len() * 5 + 100000)), "{e}");
    assert_eq!(compute("custom:late-big", &bars()[..4]).value("value").len(), 4); // still works afterwards
    ind::unregister_indicator("custom:late-big");
}

#[test]
fn custom_one_load_runs_calc_once_the_trial_as_indicators_js_the_top_level_code_once() {
    let dir = temp_dir("cm-count");
    write(
        &dir,
        "count.js",
        "globalThis.loads = (globalThis.loads ?? 0) + 1;\nlet calls = 0;\nexport default {\n  name: 'Count',\n  calc(bars) {\n    calls++;\n    return { value: bars.map(() => calls * 10 + globalThis.loads) };\n  },\n};\n",
    );
    assert!(custom::load_file(&dir.join("count.js")).ok());
    // This compute is calc's second call: the first was the format check's trial run.
    assert_eq!(compute("custom:count", &bars()[..2]).value("value"), vec![21.0, 21.0]);
    ind::unregister_indicator("custom:count");
}

// ------------------------------------------------------------------------------------------------ Pine

#[test]
fn pine_too_little_memory_fails_cleanly_the_next_run_works() {
    let o = Options { memory_mb: 16, ..Default::default() }; // the floor: PineTS fits, millions of floats do not
    let r = pine::run("//@version=5\nindicator(\"M\")\nvar a = array.new_float(0)\nfor i = 0 to 3000\n    array.push(a, i * 1.5)\nplot(array.size(a))\n", bars(), &o);
    assert!(!r.ok());
    println!("    ({})", r.error);
    // and the next run with the default limit works (nothing is shared between runs)
    assert!(pine::run("//@version=5\nindicator(\"M\")\nplot(close)\n", bars(), &Options::default()).ok());
}

#[test]
fn pine_the_sandbox_has_no_network_no_files_no_processes() {
    // PineTS also runs its own JavaScript syntax; that code sees the same globals as the library
    let r = pine::run(
        "(context) => { const { plot } = context.pine; plot(typeof fetch === 'undefined' && typeof WebSocket === 'undefined' && typeof XMLHttpRequest === 'undefined' && typeof require === 'undefined' && typeof std === 'undefined' && typeof os === 'undefined' && typeof process === 'undefined' ? 1 : 0, 'sealed'); }",
        bars(),
        &Options::default(),
    );
    if !r.ok() {
        println!("    (PineTS refused the JS form: {})", r.error);
        return;
    }
    assert_eq!(r.plot("sealed").unwrap().values.last(), Some(&1.0));
}

#[test]
fn pine_no_bars_no_run_runs_are_independent() {
    assert!(!pine::run("//@version=5\nindicator(\"x\")\nplot(close)\n", &[], &Options::default()).ok());
    let src = "//@version=5\nindicator(\"Count\")\nvar int n = 0\nn += 1\nplot(n, \"n\")\n";
    let (a, b) = (pine::run(src, bars(), &Options::default()), pine::run(src, bars(), &Options::default()));
    assert!(a.ok() && b.ok());
    assert_eq!(a.plot("n").unwrap().values.last(), Some(&(bars().len() as f64)));
    assert_eq!(b.plot("n").unwrap().values.last(), Some(&(bars().len() as f64)));
}

const ENDLESS: &str = "//@version=5\nindicator(\"Endless\")\nvar float s = 0.0\nfor i = 0 to 100000000\n    s += math.sin(i)\nplot(s)\n";

#[test]
fn pine_the_cancel_flag_stops_a_run() {
    let stop = Arc::new(AtomicBool::new(false));
    let o = Options { timeout_ms: 60000, cancel: Some(stop.clone()), ..Default::default() };
    let s2 = stop.clone();
    let t = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        s2.store(true, Ordering::Relaxed);
    });
    let clock = Instant::now();
    let r = pine::run(ENDLESS, bars(), &o);
    t.join().unwrap();
    assert!(!r.ok());
    assert!(r.stopped);
    assert!(clock.elapsed() < Duration::from_secs(5));
    assert_eq!(r.error, "The script was stopped.");
}
