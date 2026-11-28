//! Port of tests/charts/core/indicators_dump_tests.cpp: every indicator against quant-terminal's own JS, value by value.
//! The JS side is dumped by tests/charts/tools/dump-indicators.mjs into tests/charts/core/fixtures/:
//!   indicators-btc-1d.json  every indicator with its defaults on quant-terminal/test/fixtures/btc-1d.json (+ the defs)
//!   indicators-edge.json    edge cases: lengths 0 / 1 / -1 / 3 / 1000 / "abc" (NaN), every select option and source, ...
//! Numbers: equal within 1e-9 x max(1, |js|); NaN, Infinity and -Infinity must match exactly; result keys must be the
//! JS keys in the JS order; markers, colours, bar colours and breaks identical; a JS throw must be an error here.
mod common;
use common::*;
use dw_charts::core::ind::{self, IndResult, Marker};
use dw_charts::core::{json_eq, Params, Series};
use serde_json::Value;
use std::collections::HashMap;

struct Ctx {
    fails: Vec<String>,
    values: usize,
    max_rel: f64,
}
impl Ctx {
    fn fail(&mut self, s: String) {
        if self.fails.len() < 60 {
            self.fails.push(s);
        }
    }
    fn series(&mut self, at: &str, got: &Series, want: &Value) -> bool {
        let want = want.as_array().cloned().unwrap_or_default();
        if got.len() != want.len() {
            self.fail(format!("{at}: {} values, JS has {}", got.len(), want.len()));
            return false;
        }
        for (i, w) in want.iter().enumerate() {
            self.values += 1;
            let w = dec(w);
            if w.is_finite() && got[i].is_finite() {
                self.max_rel = self.max_rel.max((got[i] - w).abs() / w.abs().max(1.0));
            }
            if !same_number(got[i], w) {
                self.fail(format!("{at}[{i}] = {}, JS {}", got[i], w));
                return false;
            }
        }
        true
    }
    fn markers(&mut self, at: &str, got: &[Marker], want: &Value) {
        let want = want.as_array().cloned().unwrap_or_default();
        if got.len() != want.len() {
            self.fail(format!("{at}: {} markers, JS has {}", got.len(), want.len()));
            return;
        }
        for (i, w) in want.iter().enumerate() {
            let m = &got[i];
            let s = |k: &str| w.get(k).and_then(|v| v.as_str()).filter(|v| *v != "undef").unwrap_or("").to_string();
            let ok = m.time == w["time"].as_f64().unwrap_or(0.0) as i64 && m.position == s("position") && m.shape == s("shape") && m.color == s("color") && m.text == s("text");
            if !ok {
                self.fail(format!("{at} marker {i}: {:?}, JS {w}", m));
                return;
            }
        }
    }
    fn strings(&mut self, at: &str, got: &[String], want: &Value) {
        let want = want.as_array().cloned().unwrap_or_default();
        if got.len() != want.len() {
            self.fail(format!("{at}: {} entries, JS has {}", got.len(), want.len()));
            return;
        }
        for (i, w) in want.iter().enumerate() {
            let w = w.as_str().unwrap_or("");
            if got[i] != w {
                self.fail(format!("{at}[{i}] = {}, JS {w}", got[i]));
                return;
            }
        }
    }
    fn run(&mut self, at: &str, r: anyhow::Result<IndResult>, js: &Value) {
        let r = match r {
            Ok(r) => r,
            Err(e) => {
                if js.get("error").is_none() {
                    self.fail(format!("{at}: threw {e}, JS did not"));
                }
                return;
            }
        };
        if let Some(e) = js.get("error") {
            self.fail(format!("{at}: JS threw {e}, Rust did not"));
            return;
        }
        let want_keys: Vec<String> = js["keys"].as_array().map(|a| a.iter().map(|k| k.as_str().unwrap().to_string()).collect()).unwrap_or_default();
        if want_keys != r.keys {
            self.fail(format!("{at}: keys {:?}, JS {:?}", r.keys, want_keys));
            return;
        }
        let want = js["result"].as_object().cloned().unwrap_or_default();
        for (k, v) in &want {
            let w = format!("{at}.{k}");
            match k.as_str() {
                "markers" => self.markers(&w, &r.markers, v),
                "colors" => self.strings(&w, &r.colors, v),
                "barColors" => self.strings(&w, &r.bar_colors, v),
                "breaks" => {
                    let b: Vec<bool> = v.as_array().unwrap().iter().map(|x| x.as_bool().unwrap_or(false)).collect();
                    if b != r.breaks {
                        self.fail(format!("{w} differ"));
                    }
                }
                "volumeProfile" => {
                    if !json_eq(&Value::Object(r.volume_profile.clone()), v) {
                        self.fail(format!("{w} differs"));
                    }
                }
                "sessionProfile" => {
                    if !json_eq(&Value::Object(r.session_profile.clone()), v) {
                        self.fail(format!("{w} differs"));
                    }
                }
                _ if v.is_array() => {
                    let s = r.series.get(k).cloned().unwrap_or_default();
                    self.series(&w, &s, v);
                }
                _ => {
                    let got = r.extra.get(k).and_then(|x| x.as_f64()).unwrap_or(f64::NAN);
                    if !same_number(got, dec(v)) {
                        self.fail(format!("{w} = {got}, JS {}", dec(v)));
                    }
                }
            }
        }
    }
}

fn full() -> Value {
    read_json(&core_fixture("indicators-btc-1d.json"))
}
fn edge() -> Value {
    read_json(&core_fixture("indicators-edge.json"))
}

/// Pine supersedes quant-terminal (2026-11-18): stdev is Pine's two-pass formula, exactly 0 over one bar; SMI Ergodic
/// follows Pine's ta.tsi (audit D19). Those cases are not compared with the JS.
fn pine_supersedes(id: &str, params: &Params) -> bool {
    if id == "smiergodic" {
        return true;
    }
    ["stdev", "bb", "bbpb", "bbw", "hv", "rvi"].contains(&id) && params.get("length").and_then(|v| v.as_f64()) == Some(1.0)
}

#[test]
fn registry_matches_the_js_defs() {
    let f = full();
    let defs = f["defs"].as_array().unwrap();
    assert_eq!(defs.len(), 88);
    let all = ind::all();
    assert_eq!(all.len(), 92, "88 JS built-ins + 4 order-flow additions");
    let mut fails = vec![];
    for (k, w) in defs.iter().enumerate() {
        let d = &all[k];
        let at = w["id"].as_str().unwrap();
        assert_eq!(d.id, at);
        assert_eq!(d.name, w["name"].as_str().unwrap());
        assert_eq!(d.group, w["group"].as_str().unwrap());
        assert_eq!(d.overlay, w["overlay"].as_bool().unwrap());
        let ins = w["inputs"].as_array().unwrap();
        assert_eq!(d.inputs.len(), ins.len(), "{at} inputs");
        for (x, inp) in ins.iter().zip(&d.inputs) {
            let min = x.get("min").and_then(|v| v.as_f64()).unwrap_or(f64::NAN);
            if inp.key != x["key"].as_str().unwrap()
                || inp.label != x["label"].as_str().unwrap()
                || inp.kind != x["type"].as_str().unwrap()
                || !json_eq(&inp.def, &x["default"])
                || !same_number(inp.min, min)
                || !inp.max.is_nan()
                || !inp.step.is_nan()
            {
                fails.push(format!("{at} input {} differs", x["key"]));
            }
            let opts: Vec<String> = x.get("options").and_then(|o| o.as_array()).map(|a| a.iter().map(|s| s.as_str().unwrap().to_string()).collect()).unwrap_or_default();
            assert_eq!(inp.options, opts, "{at} options");
            for k2 in x.as_object().unwrap().keys() {
                assert!(["key", "label", "type", "default", "min", "options"].contains(&k2.as_str()), "{at} input field not compared: {k2}");
            }
        }
        let outs = w["outputs"].as_array().unwrap();
        assert_eq!(d.outputs.len(), outs.len(), "{at} outputs");
        for (x, o) in outs.iter().zip(&d.outputs) {
            let mut extra = x.as_object().unwrap().clone();
            for k2 in ["key", "label", "kind", "color", "lineWidth"] {
                extra.remove(k2);
            }
            if o.key != x["key"].as_str().unwrap()
                || o.label != x["label"].as_str().unwrap()
                || o.kind != x["kind"].as_str().unwrap()
                || o.color != x["color"].as_str().unwrap()
                || o.line_width as i64 != x.get("lineWidth").and_then(|v| v.as_i64()).unwrap_or(0)
                || !json_eq(&Value::Object(o.extra.clone()), &Value::Object(extra))
            {
                fails.push(format!("{at} output {} differs", x["key"]));
            }
        }
        let levels: Vec<f64> = w.get("levels").and_then(|l| l.as_array()).map(|a| a.iter().map(|v| v.as_f64().unwrap()).collect()).unwrap_or_default();
        assert_eq!(d.levels, levels, "{at} levels");
        let mut extra = w.as_object().unwrap().clone();
        for k2 in ["id", "name", "group", "overlay", "inputs", "outputs", "levels"] {
            extra.remove(k2);
        }
        if !json_eq(&Value::Object(d.extra.clone()), &Value::Object(extra)) {
            fails.push(format!("{at} extra fields differ"));
        }
        assert!(ind::by_id(at).is_some());
        assert_eq!(ind::defaults(at).len(), ins.len());
    }
    assert!(fails.is_empty(), "{fails:#?}");
    assert!(ind::by_id("nope").is_none());
    let e = ind::compute("nope", &btc(), &Params::new()).err().unwrap();
    assert_eq!(e.to_string(), "Unknown indicator: nope");
}

#[test]
fn all_indicators_equal_the_js_with_defaults() {
    let f = full();
    let runs = f["full"].as_object().unwrap();
    assert_eq!(runs.len(), 88);
    let bars = btc();
    let mut c = Ctx { fails: vec![], values: 0, max_rel: 0.0 };
    for (id, js) in runs {
        if pine_supersedes(id, &Params::new()) {
            continue;
        }
        c.run(id, ind::compute(id, &bars, &Params::new()), js);
    }
    eprintln!("    {} values compared on btc-1d, largest relative difference {:.3e}", c.values, c.max_rel);
    assert!(c.fails.is_empty(), "{:#?}", c.fails);
}

#[test]
fn result_keys_in_the_js_order() {
    let b = btc();
    let keys = |id: &str| ind::compute(id, &b, &Params::new()).unwrap().keys;
    assert_eq!(keys("bb"), ["basis", "upper", "lower"]);
    assert_eq!(keys("macd"), ["macd", "signal", "hist", "colors"]);
    assert_eq!(keys("dmi"), ["plus", "minus", "adx"]);
    assert_eq!(keys("pivots"), ["p", "r1", "s1", "r2", "s2", "r3", "s3", "breaks"]);
    assert_eq!(keys("ichimoku"), ["conversion", "base", "lagging", "spanA", "spanB", "extendBars"]);
    assert_eq!(keys("markov"), ["signal", "pbull", "pbear", "state", "colors"]);
    assert_eq!(keys("volume"), ["value", "colors", "ma"]);
    assert_eq!(keys("supertrend"), ["up", "down", "direction"]);
    assert_eq!(keys("smiergodic"), ["smi", "signal", "osc"]);
}

#[test]
fn edge_cases_equal_the_js() {
    let e = edge();
    let sets: HashMap<String, Vec<dw_charts::core::Bar>> = e["sets"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), bars_of(v))).collect();
    let cases = e["cases"].as_array().unwrap();
    assert!(cases.len() > 1500);
    let mut threw = 0;
    let mut c = Ctx { fails: vec![], values: 0, max_rel: 0.0 };
    for o in cases {
        let id = o["id"].as_str().unwrap();
        let set = o["set"].as_str().unwrap();
        let params = o["params"].as_object().cloned().unwrap_or_default();
        if o.get("error").is_some() {
            threw += 1;
        }
        if pine_supersedes(id, &params) {
            continue;
        }
        let at = format!("{id} {set} {}", Value::Object(params.clone()));
        c.run(&at, ind::compute(id, &sets[set], &params), o);
    }
    assert_eq!(threw, 8);
    eprintln!("    {} cases, {} values compared, largest relative difference {:.3e}", cases.len(), c.values, c.max_rel);
    assert!(c.fails.is_empty(), "{:#?}", c.fails);
}

#[test]
fn ta_primitives_equal_the_js() {
    let e = edge();
    let flat = bars_of(&e["sets"]["flat"]);
    let short = bars_of(&e["sets"]["short"]);
    let btcb = btc();
    let s: Series = e["S"].as_array().unwrap().iter().map(dec).collect();
    let vol: Series = short.iter().map(|b| b.volume).collect();
    let a: Series = (0..s.len()).map(|i| s[i] + 300.0 * (i as f64 / 3.0).sin()).collect();
    let b: Series = (0..s.len()).map(|i| short[i].open).collect();
    let mut c = Ctx { fails: vec![], values: 0, max_rel: 0.0 };
    let mut n = 0;
    for t in e["ta"].as_array().unwrap() {
        let f = t["fn"].as_str().unwrap();
        let args = t["args"].as_array().cloned().unwrap_or_default();
        let len = if args.is_empty() { 0 } else { ind::length_of(dec(&args[0])) };
        let at = format!("{f}{}", Value::Array(args.clone()));
        if f == "stdev" && len == 1 {
            continue;
        }
        let want = &t["result"];
        assert!(t.get("error").is_none(), "{at}: the JS threw");
        n += 1;
        let got: Series = match f {
            "sum" => ind::sum(&s, len),
            "sma" => ind::sma(&s, len),
            "ema" => ind::ema(&s, len),
            "rma" => ind::rma(&s, len),
            "wma" => ind::wma(&s, len),
            "hma" => ind::hma(&s, len),
            "dema" => ind::dema(&s, len),
            "tema" => ind::tema(&s, len),
            "stdev" => ind::stdev(&s, len),
            "dev" => ind::dev(&s, len),
            "highest" => ind::highest(&s, len),
            "lowest" => ind::lowest(&s, len),
            "change" => ind::change(&s, len),
            "rsiOf" => ind::rsi(&s, len),
            "vwma" => ind::vwma(&s, &vol, len),
            "alma" => ind::alma(&s, len, args[1].as_f64().unwrap(), args[2].as_f64().unwrap()),
            "linreg" => ind::linreg(&s, len, dec(&args[1])),
            "atr" => ind::atr(&flat, len),
            "tr" => ind::tr(&flat),
            "source" => ind::source(&flat, args[0].as_str().unwrap()),
            "crossover" | "crossunder" => {
                let got = if args[0].is_string() {
                    if f == "crossover" { ind::crossover(&a, &b) } else { ind::crossunder(&a, &b) }
                } else if f == "crossover" {
                    ind::crossover_value(&a, args[0].as_f64().unwrap())
                } else {
                    ind::crossunder_value(&a, args[0].as_f64().unwrap())
                };
                let w: Vec<bool> = want.as_array().unwrap().iter().map(|x| x.as_bool().unwrap()).collect();
                if got != w {
                    c.fail(format!("{at} differs"));
                }
                continue;
            }
            "candlePatterns" => {
                let which = args[0].as_str().unwrap();
                let bars = match which {
                    "btc" => &btcb,
                    "flat" => &flat,
                    _ => &short,
                };
                c.markers(&at, &ind::candle_patterns(bars), want);
                continue;
            }
            "periodKey" => {
                let period = args[0].as_str().unwrap();
                let times = args[1].as_array().unwrap();
                let keys = want.as_array().unwrap();
                for (i, t) in times.iter().enumerate() {
                    let t = t.as_f64().unwrap();
                    if t != t.trunc() {
                        continue;
                    }
                    let k = ind::period_key(t as i64, period);
                    if k != keys[i].as_str().unwrap() {
                        c.fail(format!("periodKey({t}, {period}) = {k}, JS {}", keys[i]));
                    }
                }
                continue;
            }
            other => panic!("unknown ta fn in the dump: {other}"),
        };
        c.series(&at, &got, want);
    }
    assert!(n > 150);
    let x = &e["extra"];
    let m = ind::macd_from(&s, 12, 26, 9);
    let w = &x["macd"]["result"];
    c.series("macd.macd", &m.macd, &w["macd"]);
    c.series("macd.signal", &m.signal, &w["signal"]);
    c.series("macd.hist", &m.hist, &w["hist"]);
    c.strings("macd.colors", &m.colors, &w["colors"]);
    let m2 = ind::macd_from(&s, 3, 5, 2);
    let w = &x["macdShort"]["result"];
    c.series("macdShort.hist", &m2.hist, &w["hist"]);
    c.strings("macdShort.colors", &m2.colors, &w["colors"]);
    let st = ind::supertrend_of(&flat, 3.0, 10);
    let w = &x["supertrend"]["result"];
    c.series("supertrend.st", &st.st, &w["st"]);
    c.series("supertrend.dir", &st.dir, &w["dir"]);
    c.series("psar", &ind::psar_of(&flat, 0.02, 0.02, 0.2), &x["psar"]["result"]);
    let d = ind::dmi_of(&flat, 14, 14);
    let w = &x["dmi"]["result"];
    c.series("dmi.plus", &d.plus, &w["plus"]);
    c.series("dmi.minus", &d.minus, &w["minus"]);
    c.series("dmi.adx", &d.adx, &w["adx"]);
    assert!(c.fails.is_empty(), "{:#?}", c.fails);
}

#[test]
fn number_to_string_as_js() {
    use ind::number_to_string as s;
    assert_eq!(s(43198.0), "43198");
    assert_eq!(s(42200.69), "42200.69");
    assert_eq!(s(0.1 + 0.2), "0.30000000000000004");
    assert_eq!(s(1e21), "1e+21");
    assert_eq!(s(123456789012345680000.0), "123456789012345680000");
    assert_eq!(s(0.000001), "0.000001");
    assert_eq!(s(1e-7), "1e-7");
    assert_eq!(s(-2.5e-8), "-2.5e-8");
    assert_eq!(s(-0.0), "0");
    assert_eq!(s(f64::NAN), "NaN");
    assert_eq!(s(f64::NEG_INFINITY), "-Infinity");
    assert_eq!(ind::js_round(-2.5), -2.0);
    assert_eq!(ind::js_round(2.5), 3.0);
    assert_eq!(ind::js_round(0.49999999999999994), 0.0);
}
