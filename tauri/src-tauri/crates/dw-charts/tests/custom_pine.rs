//! Ports of tests/charts/core/custom_tests.cpp, pine_tests.cpp, pine_strategy_tests.cpp (the main cases): custom JS
//! indicators in QuickJS-ng give exactly the native values, the format check names each problem with the JS wording,
//! time limits and syntax errors; Pine Script through PineTS equals PineTS in Node bit for bit (pine-node.json).
mod common;
use common::*;
use dw_charts::core::ind;
use dw_charts::core::pine::{self, Options};
use dw_charts::core::{custom_js as custom, pine_ind, pine_strategy, Params};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::Instant;

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("dw-charts-test-{tag}-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&d);
    d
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
fn problem_matches(fields: &str, text: &str) {
    let all = custom::check(&good_with(fields), "check.js").join("\n");
    assert!(all.contains(text), "expected \"{text}\" for {{ {fields} }}, got: {all}");
}

#[test]
fn custom_bundled_example_equals_native_emas() {
    let l = custom::load_file(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/custom/ema-ribbon-squeeze.js"));
    assert!(l.ok(), "{}", l.error);
    assert_eq!(l.id, "custom:ema-ribbon-squeeze");
    let d = ind::by_id("custom:ema-ribbon-squeeze").unwrap();
    assert_eq!(d.name, "EMA ribbon squeeze");
    assert_eq!(d.group, "Custom");
    assert!(d.overlay && d.custom);
    assert_eq!(d.inputs.len(), 2);
    assert_eq!(d.inputs[0].key, "fast");
    assert_eq!(d.inputs[0].label, "Fast EMA");
    assert_eq!(d.inputs[0].def.as_f64(), Some(8.0));
    assert_eq!(d.outputs[1].color, "#ef5350");
    let bars = btc();
    let r = ind::compute("custom:ema-ribbon-squeeze", &bars, &Params::new()).unwrap();
    let close = ind::source(&bars, "close");
    let (fast, slow) = (ind::ema(&close, 8), ind::ema(&close, 34));
    assert_eq!(r.keys, ["fast", "slow", "markers"]);
    same("fast", &r.value("fast"), &fast);
    same("slow", &r.value("slow"), &slow);
    let up = ind::crossover(&fast, &slow);
    let want: Vec<i64> = (0..bars.len()).filter(|&i| up[i]).map(|i| bars[i].time).collect();
    assert!(!want.is_empty());
    assert_eq!(r.markers.len(), want.len());
    for (m, t) in r.markers.iter().zip(&want) {
        assert!(m.time == *t && m.position == "belowBar" && m.shape == "arrowUp" && m.color == "#26a69a" && m.text == "Cross");
    }
    let p: Params = json!({"fast": 3, "slow": 50}).as_object().cloned().unwrap();
    let r2 = ind::compute("custom:ema-ribbon-squeeze", &bars, &p).unwrap();
    same("fast 3", &r2.value("fast"), &ind::ema(&close, 3));
    // from another thread too (the calc goes to the JS thread)
    let b2 = bars.clone();
    let r3 = std::thread::spawn(move || ind::compute("custom:ema-ribbon-squeeze", &b2, &Params::new()).unwrap()).join().unwrap();
    same("fast other thread", &r3.value("fast"), &fast);
    ind::unregister_indicator("custom:ema-ribbon-squeeze");
}

#[test]
fn custom_alert_example_and_template_follow_the_format() {
    for f in ["docs/charts/alert-example.js", "docs/charts/indicator-template.js"] {
        let src = std::fs::read_to_string(root().join(f)).unwrap();
        assert_eq!(custom::check(&src, "x.js"), Vec::<String>::new(), "{f}");
    }
}

#[test]
fn custom_malformed_indicators_are_refused_with_each_problem() {
    assert_eq!(custom::check(&good_with(""), "check.js"), Vec::<String>::new());
    problem_matches("calc: undefined", "needs a `calc(bars, p, ta)` function");
    problem_matches("name: ''", "needs a `name`");
    problem_matches("inputs: [{ key: 'length', type: 'int', default: 2.5 }]", "input \"length\": an int input needs a whole-number default");
    problem_matches("inputs: [{ key: 'ma', type: 'select', options: ['SMA'], default: 'EMA' }]", "input \"ma\": its default must be one of its options");
    problem_matches("inputs: [{ key: 'src', type: 'source', default: 'close' }]", "a source input's key must be \"source\"");
    problem_matches("inputs: [{ key: 'on', type: 'bool', default: true }]", "`type` must be one of int, float, select, source, time");
    problem_matches("outputs: [{ key: 'value', kind: 'area' }]", "`kind` must be \"line\" or \"histogram\"");
    problem_matches("outputs: [{ key: 'a' }, { key: 'a' }], calc: (b) => ({ a: b.map(() => 1) })", "output \"a\": the key is used twice");
    problem_matches("calc: (bars) => ({ value: bars.slice(1).map((b) => b.close) })", "output \"value\": calc() returned 299 values, but there are 300 bars");
    problem_matches("calc: () => ({})", "output \"value\": calc() returned no list for it");
    problem_matches("calc: () => { throw new Error('boom'); }", "calc() stopped with an error on test bars: boom");
    problem_matches(
        "calc: (bars) => ({ value: bars.map((b) => b.close), markers: [{ time: bars[0].time, position: 'top', shape: 'arrowUp' }] })",
        "markers: each needs",
    );
    problem_matches("levels: ['70']", "`levels` must be a list of numbers");
    problem_matches("name: 'x'.repeat(81)", "its `name` is longer than 80 characters");
    problem_matches("overlay: 'yes'", "`overlay` must be true or false");
    problem_matches("inputs: [5]", "input 1: must be an object like { key, type, default }");
    problem_matches("outputs: [null]", "output 1: must be an object like { key, kind, color }");
    problem_matches("calc: () => 5", "calc() must return an object, like { value: [...] }");
    problem_matches("calc: (bars) => ({ value: bars.map(() => 'x') })", "output \"value\": every value must be a number (or NaN/null)");
    problem_matches("calc: () => { throw 'boom'; }", "calc() stopped with an error on test bars: undefined");
    let none = custom::check("const x = 1;\n", "check.js");
    assert!(none.contains(&"it needs a `name` (text)".to_string()));
    assert!(none.contains(&"it needs a `calc(bars, p, ta)` function".to_string()));
}

#[test]
fn custom_syntax_errors_say_what_and_where() {
    let bad = custom::check("const a = 1;\nconst b = ;\nexport default { name: 'x' };\n", "check.js");
    assert_eq!(bad.len(), 1);
    assert!(bad[0].starts_with("unexpected token") && bad[0].ends_with("(line 2, column 11)"), "{bad:?}");
    assert_eq!(custom::check("throw new TypeError('top');\nexport default {};\n", "check.js"), ["top"]);
    assert_eq!(custom::check("import x from 'lodash';\nexport default {};\n", "check.js"), ["Cannot find package 'lodash' (custom indicators can only import files)"]);
}

#[test]
fn custom_modern_syntax_runs() {
    let src = r#"
class Acc { #n = 0; static k = 2; add(x) { this.#n += x; return this.#n; } }
export default {
  name: 'Modern', inputs: [], outputs: [{ key: 'value' }],
  calc(bars, p, ta) {
    const { close, ...rest } = { close: ta.source(bars), a: 1 };
    let o = null; o ??= 3;
    const a = new Acc();
    return { value: close.map((c, i) => (i % 2 ? c : a.add(Acc.k) * 0 + c + o - 3)) };
  },
};"#;
    assert_eq!(custom::check(src, "modern.js"), Vec::<String>::new());
}

#[test]
fn custom_endless_loop_stops_after_5_s() {
    let t = Instant::now();
    assert_eq!(
        custom::check("export default { name: 'Loop', calc() { for (;;) { try { while (true) {} } catch (e) {} } } };\n", "loop.js"),
        ["Custom indicator loop.js took too long (stopped after 5 s)"]
    );
    let el = t.elapsed().as_millis();
    assert!((4000..15000).contains(&el), "{el} ms");
}

#[test]
fn custom_deep_recursion_is_a_range_error() {
    let src = "export default { name: 'Deep', calc() { const f = (n) => 1 + f(n + 1); f(0); } };\n";
    assert_eq!(custom::check(src, "deep.js"), ["calc() stopped with an error on test bars: Maximum call stack size exceeded"]);
}

#[test]
fn custom_nan_lengths_give_nan() {
    let dir = tmpdir("nanlen");
    std::fs::write(
        dir.join("nan-len.js"),
        r#"
export default {
  name: 'NaN lengths',
  calc(bars, p, ta) {
    const c = ta.source(bars);
    return {
      value: ta.highest(c, 'abc'), lowest: ta.lowest(c, 'abc'), sum: ta.sum(c, 'abc'), change: ta.change(c, 'abc'),
      sma: ta.sma(c, 'abc'), ema: ta.ema(c), wma: ta.wma(c, NaN), hma: ta.hma(c, {}), alma: ta.alma(c, 'abc'),
      stdev: ta.stdev(c, 'x'), rsi: ta.rsi(c, 'x'), atr: ta.atr(bars, 'x'), linreg: ta.linreg(c, 9, 'x'),
      inf: ta.highest(c, Infinity), nullLen: ta.change(c, null),
    };
  },
};"#,
    )
    .unwrap();
    let l = custom::load_file(&dir.join("nan-len.js"));
    assert!(l.ok(), "{}", l.error);
    let bars = btc();
    let r = ind::compute("custom:nan-len", &bars, &Params::new()).unwrap();
    let nans = vec![f64::NAN; bars.len()];
    for k in ["value", "lowest", "sum", "change", "sma", "ema", "wma", "hma", "alma", "stdev", "rsi", "atr", "linreg", "inf"] {
        same(k, &r.value(k), &nans);
    }
    same("nullLen", &r.value("nullLen"), &vec![0.0; bars.len()]);
    ind::unregister_indicator("custom:nan-len");
}

// ---------------------------------------------------------------- Pine
fn node() -> Value {
    read_json(&core_fixture("pine-node.json"))
}
fn compare_case(name: &str) {
    let n = node();
    let c = n["cases"].as_array().unwrap().iter().find(|c| c["name"] == name).unwrap_or_else(|| panic!("no case {name}")).clone();
    let bars = if c["bars"].is_string() { btc() } else { bars_of(&c["bars"]) };
    let o = &c["options"];
    let opt = Options {
        symbol: o["symbol"].as_str().unwrap_or("").into(),
        timeframe: o["timeframe"].as_str().unwrap_or("").into(),
        timezone: o["timezone"].as_str().unwrap_or("").into(),
        inputs: o["inputs"].as_object().cloned().unwrap_or_default(),
        ..Default::default()
    };
    let r = pine::run(c["source"].as_str().unwrap(), &bars, &opt);
    assert!(r.ok(), "{name}: {}", r.error);
    let want: Vec<String> = c["keys"].as_array().unwrap().iter().map(|k| k.as_str().unwrap().to_string()).collect();
    let got: Vec<String> = r.plots.iter().map(|p| p.key.clone()).collect();
    assert_eq!(got, want, "{name} keys");
    for k in &want {
        let p = r.plot(k).unwrap();
        let e = &c["plots"][k];
        assert_eq!(p.title, e["title"].as_str().unwrap_or(""), "{name}/{k} title");
        assert_eq!(p.options.get("style").and_then(|s| s.as_str()).unwrap_or(""), e["style"].as_str().unwrap_or(""), "{name}/{k} style");
        let ev = e["values"].as_array().unwrap();
        assert_eq!(p.values.len(), ev.len());
        let bad = p.values.iter().zip(ev).filter(|(a, w)| {
            let w = w.as_f64().unwrap_or(f64::NAN);
            !((a.is_nan() && w.is_nan()) || a.to_bits() == w.to_bits() || **a == w)
        });
        assert_eq!(bad.count(), 0, "{name}/{k}: values differ");
        if e["colors"].is_null() {
            assert!(p.colors.is_empty(), "{name}/{k}: colours");
            if let Some(col) = e["color"].as_str().filter(|s| !s.is_empty()) {
                assert_eq!(p.options.get("color").and_then(|s| s.as_str()).unwrap_or(""), col);
            }
        } else {
            let ec: Vec<&str> = e["colors"].as_array().unwrap().iter().map(|x| x.as_str().unwrap_or("")).collect();
            assert_eq!(p.colors, ec, "{name}/{k}: colours");
        }
    }
}

#[test]
fn pine_fixture_release_and_cases() {
    assert_eq!(node()["pinets"].as_str(), Some(pine::pinets_version()));
    compare_case("key-1d");
}
#[test]
fn pine_zones_spring() {
    compare_case("zones-spring");
}
#[test]
fn pine_zones_autumn() {
    compare_case("zones-autumn");
}
#[test]
fn pine_inputs_by_title() {
    compare_case("inputs");
}
#[test]
fn pine_styles() {
    compare_case("styles");
}

#[test]
fn pine_indicator_args_drawings_log_errors() {
    let b = btc();
    let r = pine::run("//@version=5\nindicator(\"My title\", shorttitle=\"MT\", overlay=true)\nif barstate.islast\n    label.new(bar_index, high, \"last\")\nplot(close)\n", &b, &Options::default());
    assert!(r.ok(), "{}", r.error);
    assert_eq!(r.indicator["title"], "My title");
    assert_eq!(r.indicator["shorttitle"], "MT");
    assert_eq!(r.indicator["overlay"], true);
    assert!(r.drawings.contains_key("__labels__"));
    assert_eq!(r.plots.len(), 1);
    let r = pine::run("//@version=5\nindicator(\"Log\")\nlog.info(\"bar {0}\", bar_index)\nlog.warning(\"again {0}\", bar_index)\nplot(close)\n", &b, &Options::default());
    assert!(r.ok());
    assert_eq!(r.log.len(), 1001);
    assert!(r.log[0].contains("bar 0"));
    assert!(r.log.last().unwrap().contains("not kept"));
    let r = pine::run("//@version=5\nindicator(\"Bad\")\nplot(close +)\n", &b, &Options::default());
    assert!(!r.ok() && r.plots.is_empty());
    assert!(!pine::run("//@version=5\nindicator(\"Bad\")\nplot(ta.nosuchthing(close, 3))\n", &b, &Options::default()).ok());
    assert!(!pine::run("//@version=5\nindicator(\"x\")\nplot(close)\n", &[], &Options::default()).ok());
    let t = Instant::now();
    let r = pine::run("//@version=5\nindicator(\"Slow\")\nvar float s = 0.0\nfor i = 0 to 400000\n    s += math.sin(i)\nplot(s)\n", &b, &Options { timeout_ms: 1500, ..Default::default() });
    assert!(!r.ok() && r.stopped, "{}", r.error);
    assert!(t.elapsed().as_millis() < 8000);
    let src = "//@version=5\nindicator(\"Count\")\nvar int n = 0\nn += 1\nplot(n, \"n\")\n";
    let (a, c) = (pine::run(src, &b, &Options::default()), pine::run(src, &b, &Options::default()));
    assert_eq!(*a.plot("n").unwrap().values.last().unwrap(), b.len() as f64);
    assert_eq!(*c.plot("n").unwrap().values.last().unwrap(), b.len() as f64);
}

#[test]
fn pine_wall_clock_and_timeframes() {
    let at = |y, mo, d, h, mi| chrono::NaiveDate::from_ymd_opt(y, mo, d).unwrap().and_hms_opt(h, mi, 0).unwrap().and_utc().timestamp_millis();
    let w = pine::wall_clock("America/New_York", at(2026, 3, 8, 6, 59)).unwrap();
    assert!(w.hour == 1 && w.minute == 59 && !w.dst);
    let w = pine::wall_clock("America/New_York", at(2026, 3, 8, 7, 0)).unwrap();
    assert!(w.hour == 3 && w.dst && w.weekday == 0);
    let w = pine::wall_clock("Europe/Dublin", at(2026, 7, 1, 12, 0)).unwrap();
    assert!(w.hour == 13 && w.dst);
    let w = pine::wall_clock("Australia/Sydney", at(2026, 1, 15, 0, 0)).unwrap();
    assert!(w.hour == 11 && w.dst);
    let w = pine::wall_clock("Asia/Kolkata", at(2026, 1, 15, 0, 0)).unwrap();
    assert!(w.hour == 5 && w.minute == 30 && !w.dst);
    assert!(pine::wall_clock("Not/AZone", 0).is_none());
    assert_eq!(pine::timeframe_of(&btc()), "D");
    assert_eq!(pine::timeframe_from_charts("4h"), "240");
    assert_eq!(pine::timeframe_from_charts("1D"), "D");
    assert_eq!(pine::timeframe_from_charts("3D"), "3D");
    assert_eq!(pine::timeframe_from_charts("15s"), "15S");
    assert_eq!(pine::timeframe_from_charts("bogus"), "");
}

#[test]
fn pine_file_loads_as_indicator_and_strategy_converts() {
    let dir = tmpdir("pine");
    let path = dir.join("my-ema.pine");
    std::fs::write(&path, "//@version=5\nindicator(\"My EMA\", overlay=true)\nlen = input.int(9, \"Length\", minval=1)\nplot(ta.ema(close, len), \"EMA\", color=color.orange)\nhline(50)\n").unwrap();
    let l = pine_ind::load_file(&path);
    assert!(l.error.is_empty(), "{}", l.error);
    assert_eq!(l.id, "pine:my-ema");
    let d = ind::by_id("pine:my-ema").unwrap();
    assert!(d.overlay);
    assert_eq!(d.inputs[0].key, "Length");
    assert_eq!(d.outputs[0].key, "EMA");
    let bars = btc();
    let p: Params = json!({"Length": 21}).as_object().cloned().unwrap();
    let r = ind::compute("pine:my-ema", &bars, &p).unwrap();
    let want = ind::ema(&ind::source(&bars, "close"), 21);
    let got = r.value("EMA");
    assert_eq!(got.len(), want.len());
    for i in 30..got.len() {
        assert!((got[i] - want[i]).abs() <= 1e-9 * want[i].abs().max(1.0), "bar {i}: {} vs {}", got[i], want[i]);
    }
    ind::unregister_indicator("pine:my-ema");
    // a strategy
    let src = "//@version=5\nstrategy(\"X\", overlay=true)\nf = ta.ema(close, 9)\ns = ta.ema(close, 21)\nif ta.crossover(f, s)\n    strategy.entry(\"L\", strategy.long)\nif ta.crossunder(f, s)\n    strategy.close(\"L\")\n";
    assert!(pine_strategy::is_strategy_source(src));
    let sr = pine_strategy::run_strategy(src, &bars, &Options::default());
    assert!(sr.ok(), "{}", sr.error);
    assert!(!sr.result.trades.is_empty());
    assert_eq!(sr.result.equity.len(), bars.len());
}
