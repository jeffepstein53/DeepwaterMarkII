//! Port of tests/charts/core/strategy_tests.cpp: series / backtest / quant / seasonals against reference outputs of
//! the JS libraries (tests/charts/core/fixtures/strategy-btc-1d.json, written by tests/charts/tools/dump-strategy.mjs).
//! Numbers must match to 1e-9 (relative above 1), texts and CSV byte for byte, result objects key for key.
mod common;
use common::*;
use dw_charts::core::backtest as bt;
use dw_charts::core::quant;
use dw_charts::core::seasonals;
use dw_charts::core::series::{self, Transformed};
use dw_charts::core::{jnum, Bar, Bars, Params};
use serde_json::{json, Value};
use std::sync::OnceLock;

fn fx() -> &'static Value {
    static F: OnceLock<Value> = OnceLock::new();
    F.get_or_init(|| read_json(&core_fixture("strategy-btc-1d.json")))
}
fn bars_of_nan_vol(a: &Value) -> Bars {
    a.as_array()
        .unwrap()
        .iter()
        .map(|o| Bar {
            time: o["time"].as_f64().unwrap() as i64,
            open: o["open"].as_f64().unwrap(),
            high: o["high"].as_f64().unwrap(),
            low: o["low"].as_f64().unwrap(),
            close: o["close"].as_f64().unwrap(),
            volume: o.get("volume").and_then(|v| v.as_f64()).unwrap_or(f64::NAN),
        })
        .collect()
}
fn btcb() -> Bars {
    bars_of_nan_vol(&read_json(&qt_fixture("btc-1d.json")))
}
/// Same synthetic magnifier bars as the dump script: three per day on the OHLC path, none for the last 100 days.
fn sub_bars() -> Bars {
    let bars = btcb();
    let mut out = vec![];
    for b in &bars[..bars.len() - 100] {
        let p = [b.open, if b.close >= b.open { b.low } else { b.high }, if b.close >= b.open { b.high } else { b.low }, b.close];
        for k in 0..3 {
            out.push(Bar { time: b.time + k as i64 * 28800, open: p[k], high: p[k].max(p[k + 1]), low: p[k].min(p[k + 1]), close: p[k + 1], volume: 1.0 });
        }
    }
    out
}
fn num(v: &Value) -> f64 {
    match v {
        Value::String(s) if s == "NaN" => f64::NAN,
        Value::String(s) if s == "Infinity" => f64::INFINITY,
        Value::String(s) if s == "-Infinity" => f64::NEG_INFINITY,
        Value::Number(n) => n.as_f64().unwrap(),
        _ => f64::NAN,
    }
}
fn near(a: f64, e: f64) -> bool {
    if a.is_nan() || e.is_nan() {
        return a.is_nan() && e.is_nan();
    }
    if a.is_infinite() || e.is_infinite() {
        return a == e;
    }
    (a - e).abs() <= 1e-9 * e.abs().max(1.0)
}
fn kind(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "bool",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}
/// Deep comparison of a to_json() (non-finite numbers already null) with the JS output.
fn cmp(a: &Value, e: &Value, path: &str, fails: &mut Vec<String>) {
    let mut bad = |why: String| {
        if fails.len() < 12 {
            fails.push(format!("{path}: {why}"));
        }
    };
    if let Value::String(s) = e {
        if s == "NaN" || s.ends_with("Infinity") {
            if !a.is_null() {
                bad(format!("expected non-finite, got {a}"));
            }
            return;
        }
    }
    if kind(a) != kind(e) {
        bad(format!("type {} vs {} ({a} vs {e})", kind(a), kind(e)));
        return;
    }
    match e {
        Value::Number(n) => {
            if !near(a.as_f64().unwrap(), n.as_f64().unwrap()) {
                bad(format!("{a} vs {e}"));
            }
        }
        Value::String(_) | Value::Bool(_) => {
            if a != e {
                bad(format!("{a} vs {e}"));
            }
        }
        Value::Array(ea) => {
            let aa = a.as_array().unwrap();
            if aa.len() != ea.len() {
                bad(format!("length {} vs {}", aa.len(), ea.len()));
                return;
            }
            for (i, (x, y)) in aa.iter().zip(ea).enumerate() {
                cmp(x, y, &format!("{path}[{i}]"), fails);
            }
        }
        Value::Object(eo) => {
            let ao = a.as_object().unwrap();
            let ak: Vec<&String> = ao.keys().collect();
            let ek: Vec<&String> = eo.keys().collect();
            if ak != ek {
                bad(format!("keys {ak:?} vs {ek:?}"));
                return;
            }
            for (k, y) in eo {
                cmp(&ao[k], y, &format!("{path}.{k}"), fails);
            }
        }
        Value::Null => {}
    }
}
fn same(a: &Value, e: &Value, path: &str) {
    let mut f = vec![];
    cmp(a, e, path, &mut f);
    assert!(f.is_empty(), "{f:#?}");
}
fn bar_json(b: &Bar, with_volume: bool) -> serde_json::Map<String, Value> {
    let mut o = json!({ "time": b.time, "open": jnum(b.open), "high": jnum(b.high), "low": jnum(b.low), "close": jnum(b.close) }).as_object().cloned().unwrap();
    if with_volume {
        o.insert("volume".into(), jnum(b.volume));
    }
    o
}
fn bars_json(bars: &[Bar], with_volume: bool) -> Value {
    Value::Array(bars.iter().map(|b| Value::Object(bar_json(b, with_volume))).collect())
}
fn transformed_json(t: &Transformed, kind: &str) -> Value {
    Value::Array(
        t.bars
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let mut o = bar_json(b, kind == "range");
                match kind {
                    "renko" => {
                        o.insert("box".into(), jnum(t.box_size));
                    }
                    "range" => {
                        o.insert("range".into(), jnum(t.range));
                    }
                    "kagi" => {
                        o.insert("color".into(), json!(t.colors[i]));
                        o.insert("reversal".into(), jnum(t.reversal));
                    }
                    _ => {
                        o.insert("boxes".into(), json!(t.boxes[i]));
                        o.insert("box".into(), jnum(t.box_size));
                        o.insert("dir".into(), json!(t.dirs[i]));
                    }
                }
                Value::Object(o)
            })
            .collect(),
    )
}

#[test]
fn parse_tf_is_intraday_bucket_start_native_base() {
    let s = &fx()["series"];
    for c in s["parseTf"].as_array().unwrap() {
        let tf = c["tf"].as_str().unwrap();
        if let Some(e) = c.get("error") {
            assert_eq!(series::parse_tf(tf).err().unwrap().to_string(), e.as_str().unwrap());
            continue;
        }
        let p = series::parse_tf(tf).unwrap();
        same(&json!({ "n": p.n, "unit": p.unit, "seconds": p.seconds }), &c["out"], &format!("parseTf {tf}"));
    }
    for v in s["isIntraday"].as_array().unwrap() {
        assert_eq!(series::is_intraday(v[0].as_str().unwrap()).unwrap(), v[1].as_bool().unwrap());
    }
    for c in s["bucketStart"].as_array().unwrap() {
        let got = series::bucket_start(c["t"].as_f64().unwrap() as i64, c["tf"].as_str().unwrap()).unwrap();
        assert_eq!(got, c["out"].as_f64().unwrap() as i64, "bucketStart({}, {})", c["t"], c["tf"]);
    }
    for c in s["nativeBase"].as_array().unwrap() {
        let natives: Vec<&str> = c["natives"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
        let got = series::native_base(c["tf"].as_str().unwrap(), &natives).unwrap();
        assert_eq!(got.as_deref(), c["out"].as_str());
    }
}

#[test]
fn number_formatting_to_fixed_iso_dates() {
    let s = &fx()["series"];
    for v in s["numStr"].as_array().unwrap() {
        assert_eq!(series::num_str(v[0].as_f64().unwrap()), v[1].as_str().unwrap());
    }
    for v in s["toFixed"].as_array().unwrap() {
        assert_eq!(series::to_fixed(num(&v[0]), v[1].as_u64().unwrap() as usize), v[2].as_str().unwrap(), "toFixed({}, {})", v[0], v[1]);
    }
    for v in s["iso"].as_array().unwrap() {
        assert_eq!(series::iso_string(v[0].as_f64().unwrap() as i64).unwrap(), v[1].as_str().unwrap());
    }
    assert_eq!(series::iso_string(8640000000001).err().unwrap().to_string(), "Invalid time value");
}

#[test]
fn resample_and_heikin_ashi() {
    let s = &fx()["series"];
    let b = btcb();
    for (tf, want) in s["resample"].as_object().unwrap() {
        same(&bars_json(&series::resample(&b, tf).unwrap(), true), want, &format!("resample {tf}"));
    }
    same(&bars_json(&series::heikin_ashi(&b), true), &s["heikinAshi"], "heikinAshi");
    assert!(series::resample(&[], "banana").unwrap().is_empty());
}

#[test]
fn renko_line_break_range_kagi_pnf() {
    let b = btcb();
    let s = &fx()["series"];
    same(&transformed_json(&series::renko(&b, 0.0), "renko"), &s["renko"]["auto"], "renko auto");
    same(&transformed_json(&series::renko(&b, 1000.0), "renko"), &s["renko"]["box1000"], "renko 1000");
    same(&transformed_json(&series::renko(&b[..1], 0.0), "renko"), &s["renko"]["short"], "renko short");
    same(&transformed_json(&series::renko(&b[..2], 0.0), "renko"), &s["renko"]["two"], "renko two");
    same(&bars_json(&series::line_break(&b, 3), false), &s["lineBreak"]["l3"], "lineBreak 3");
    same(&bars_json(&series::line_break(&b, 2), false), &s["lineBreak"]["l2"], "lineBreak 2");
    same(&bars_json(&series::line_break(&b, 1), false), &s["lineBreak"]["l1"], "lineBreak 1");
    same(&bars_json(&series::line_break(&b, 0), false), &s["lineBreak"]["l0"], "lineBreak 0");
    same(&transformed_json(&series::range_bars(&b, 0.0), "range"), &s["rangeBars"]["auto"], "rangeBars auto");
    same(&transformed_json(&series::range_bars(&b, 2000.0), "range"), &s["rangeBars"]["r2000"], "rangeBars 2000");
    same(&transformed_json(&series::range_bars(&b[..1], 0.0), "range"), &s["rangeBars"]["one"], "rangeBars one");
    same(&transformed_json(&series::kagi(&b, 0.0), "kagi"), &s["kagi"]["auto"], "kagi auto");
    same(&transformed_json(&series::kagi(&b, 3000.0), "kagi"), &s["kagi"]["r3000"], "kagi 3000");
    same(&transformed_json(&series::point_figure(&b, 0.0, 3.0), "pnf"), &s["pointFigure"]["auto"], "pnf auto");
    same(&transformed_json(&series::point_figure(&b, 1000.0, 3.0), "pnf"), &s["pointFigure"]["b1000r3"], "pnf 1000/3");
    same(&transformed_json(&series::point_figure(&b, 500.0, 2.0), "pnf"), &s["pointFigure"]["b500r2"], "pnf 500/2");
}

#[test]
fn csv_export_byte_for_byte() {
    let c = &fx()["series"]["csv"];
    let mut cols: series::CsvColumns = vec![];
    for k in ["rsi", "ema_value"] {
        cols.push((k.into(), c["extra"][k].as_array().unwrap().iter().map(|x| if x.is_null() { f64::NAN } else { num(x) }).collect()));
    }
    assert_eq!(series::to_csv(&bars_of_nan_vol(&c["bars"]), &cols).unwrap(), c["text"].as_str().unwrap());
    assert_eq!(series::to_csv(&series::renko(&btcb()[..60], 500.0).bars, &vec![]).unwrap(), c["renkoText"].as_str().unwrap());
}

#[test]
fn every_backtest_case_trade_for_trade() {
    let b = btcb();
    let sub = sub_bars();
    let mut n = 0;
    for c in fx()["backtest"].as_array().unwrap() {
        let strategy: Params = c["strategy"].as_object().cloned().unwrap();
        let r = bt::backtest(&b, &strategy, if c["sub"].as_bool().unwrap_or(false) { &sub } else { &[] }).unwrap();
        same(&r.to_json(), &c["result"], c["name"].as_str().unwrap());
        assert_eq!(bt::trades_csv(&r.trades).unwrap(), c["csv"].as_str().unwrap(), "{}", c["name"]);
        n += 1;
    }
    assert_eq!(n, 26);
    let mut k = 0;
    for v in fx()["backtest"].as_array().unwrap() {
        let name = v["name"].as_str().unwrap();
        if let Some((_, s)) = bt::example_strategies().iter().find(|(n, _)| n == name) {
            same(&Value::Object(s.clone()), &v["strategy"], name);
            k += 1;
        }
    }
    assert_eq!(k, 5);
}

#[test]
fn conditions_errors_magnifier() {
    let b = btcb();
    let ind: Params = json!({"macd": {"id": "macd", "params": {}}, "rsi": {"id": "rsi", "params": {"length": 7}}}).as_object().cloned().unwrap();
    let mut res = bt::Resolver::new(&b, ind);
    for v in fx()["conditions"].as_array().unwrap() {
        let f = res.condition(&v["rule"]).unwrap();
        let idx: Vec<Value> = (0..b.len()).filter(|&i| f.test(i as i64).unwrap()).map(|i| json!(i)).collect();
        same(&Value::Array(idx), &v["true"], &v["rule"].to_string());
    }
    for c in fx()["errors"].as_array().unwrap() {
        let got = if c["rule"].is_string() {
            let mut r = bt::Resolver::new(&b, c["indicators"].as_object().cloned().unwrap_or_default());
            r.condition(&json!({"left": "x", "op": ">", "right": 1})).err().map(|e| e.to_string()).unwrap_or_default()
        } else {
            let macd = json!({"macd": {"id": "macd", "params": {}}}).as_object().cloned().unwrap();
            let mut r = bt::Resolver::new(&b, macd);
            let mut count = -1i64;
            let e = (|| -> anyhow::Result<()> {
                let f = r.condition(&c["rule"])?;
                count = 0;
                for i in 0..b.len() {
                    count += f.test(i as i64)? as i64;
                }
                Ok(())
            })();
            if let Some(o) = c.get("out") {
                assert_eq!(count, o.as_i64().unwrap());
            }
            e.err().map(|e| e.to_string()).unwrap_or_default()
        };
        assert_eq!(got, c["error"].as_str().unwrap());
    }
    for v in fx()["magnifier"].as_array().unwrap() {
        let m = bt::magnifier_tf(v["tf"].as_f64().unwrap(), v["span"].as_f64().unwrap(), 20000.0);
        same(&m.map(|(tf, s)| json!({"tf": tf, "seconds": s})).unwrap_or(Value::Null), &v["out"], "magnifierTf");
    }
}

fn vecf(a: &Value) -> Vec<f64> {
    a.as_array().unwrap().iter().map(num).collect()
}
fn arr(v: &[f64]) -> Value {
    Value::Array(v.iter().map(|&x| jnum(x)).collect())
}

#[test]
fn normal_helpers_moments_sharpe_psr() {
    let q = &fx()["quant"];
    for v in q["normCdf"].as_array().unwrap() {
        assert!((quant::norm_cdf(v[0].as_f64().unwrap()) - num(&v[1])).abs() <= 1e-15);
    }
    for v in q["normInv"].as_array().unwrap() {
        assert!(near(quant::norm_inv(v[0].as_f64().unwrap()), num(&v[1])));
    }
    let steady = vecf(&q["series"]["steady"]);
    let noise = vecf(&q["series"]["noise"]);
    for v in q["moments"].as_array().unwrap() {
        let m = quant::moments(&vecf(&v["r"]));
        same(&json!({"mean": jnum(m.mean), "sd": jnum(m.sd), "skew": jnum(m.skew), "kurt": jnum(m.kurt)}), &v["out"], "moments");
    }
    let sh = [quant::sharpe(&steady), quant::sharpe(&noise), quant::sharpe(&[1.0]), quant::sharpe(&[2.0, 2.0, 2.0])];
    let ps = [quant::psr(&steady, 0.0), quant::psr(&noise, 0.0), quant::psr(&noise, 0.01), quant::psr(&steady[..9], 0.0), quant::psr(&[1.0; 20], 0.0)];
    same(&arr(&sh), &q["sharpe"], "sharpe");
    same(&arr(&ps), &q["psr"], "psr");
    for v in q["expectedMaxSharpe"].as_array().unwrap() {
        assert!(near(quant::expected_max_sharpe(v[0].as_f64().unwrap(), v[1].as_f64().unwrap()), num(&v[2])));
    }
}

#[test]
fn pbo_rng_monte_carlo() {
    let q = &fx()["quant"];
    for v in q["pbo"].as_array().unwrap() {
        let m: Vec<Vec<f64>> = v["matrix"].as_array().unwrap().iter().map(vecf).collect();
        let p = quant::pbo(&m, v["blocks"].as_u64().unwrap() as usize);
        same(&p.map(|p| json!({"pbo": p.pbo, "splits": p.splits})).unwrap_or(Value::Null), &v["out"], "pbo");
    }
    for v in q["rng"].as_array().unwrap() {
        let mut r = quant::rng(v["seed"].as_f64().unwrap());
        for x in v["seq"].as_array().unwrap() {
            assert_eq!(r.next(), x.as_f64().unwrap());
        }
    }
    for v in q["monteCarlo"].as_array().unwrap() {
        let mc = quant::monte_carlo(&vecf(&v["trades"]), v["runs"].as_u64().unwrap() as usize, v["seed"].as_f64().unwrap());
        same(&mc.map(|m| m.to_json()).unwrap_or(Value::Null), &v["out"], "monteCarlo");
    }
}

#[test]
fn quant_checks_on_every_case() {
    let sub = sub_bars();
    let b = btcb();
    for c in fx()["quant"]["quantChecks"].as_array().unwrap() {
        let mut o = quant::Options::new();
        o.mc_runs = c.get("mcRuns").and_then(|v| v.as_u64()).unwrap_or(2000) as usize;
        if c["sub"].as_bool().unwrap_or(false) {
            o.sub_bars = sub.clone();
        }
        if let Some(t) = c.get("text").and_then(|t| t.as_str()) {
            o.indicator_order = quant::indicator_order(t.as_bytes());
        }
        let r = quant::quant_checks(&b, c["strategy"].as_object().unwrap(), &o, None).unwrap();
        same(&r.to_json(), &c["out"], c["name"].as_str().unwrap());
    }
}

#[test]
fn seasonals_btc_and_synth() {
    let s = &fx()["seasonals"];
    let year = s["thisYear"].as_i64().unwrap();
    same(&seasonals::seasonals(&btcb(), year).to_json(), &s["btc"], "seasonals btc");
    same(&seasonals::seasonals(&bars_of_nan_vol(&s["synthBars"]), year).to_json(), &s["synth"], "seasonals synth");
}
