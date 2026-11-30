//! Shared helpers of the dw-charts tests (tests/fixtures: the former Qt tests' fixtures; quant-terminal/test/fixtures).
#![allow(dead_code)]
use dw_charts::core::{Bar, Bars};
use serde_json::Value;
use std::path::PathBuf;

pub fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../..").canonicalize().unwrap()
}
pub fn core_fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/core").join(name)
}
pub fn data_fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/data").join(name)
}
pub fn qt_fixture(name: &str) -> PathBuf {
    root().join("quant-terminal/test/fixtures").join(name)
}
/// The Pine definitions of the built-ins (docs/charts/pine/<id>.pine).
pub fn pine_definitions() -> PathBuf {
    root().join("docs/charts/pine")
}
/// Seeded random numbers for the tests' made-up data (the Qt tests' std::mt19937 role; only invariants are checked
/// on such data, so the generator itself does not matter).
pub struct TestRng(pub u64);
impl TestRng {
    pub fn next_u32(&mut self) -> u32 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        ((z ^ (z >> 31)) >> 32) as u32
    }
    /// [0, 1)
    pub fn uniform(&mut self) -> f64 {
        self.next_u32() as f64 / 4294967296.0
    }
    pub fn normal(&mut self, sd: f64) -> f64 {
        let (u, v) = (self.uniform().max(1e-12), self.uniform());
        sd * (-2.0 * u.ln()).sqrt() * (2.0 * std::f64::consts::PI * v).cos()
    }
}
/// A folder of its own for one test, emptied first.
pub fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("dw-charts-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
pub fn read_json(p: &PathBuf) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("cannot open {}: {e}", p.display()))).unwrap()
}
/// A dumped number: "Inf", "-Inf", "NaN", "undef", null.
pub fn dec(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap(),
        Value::String(s) if s == "Inf" => f64::INFINITY,
        Value::String(s) if s == "-Inf" => f64::NEG_INFINITY,
        _ => f64::NAN,
    }
}
pub fn bars_of(a: &Value) -> Bars {
    a.as_array()
        .map(|a| {
            a.iter()
                .map(|o| Bar {
                    time: o["time"].as_f64().unwrap_or(0.0) as i64,
                    open: dec(&o["open"]),
                    high: dec(&o["high"]),
                    low: dec(&o["low"]),
                    close: dec(&o["close"]),
                    volume: if o.get("volume").is_some() { dec(&o["volume"]) } else { 0.0 },
                })
                .collect()
        })
        .unwrap_or_default()
}
pub fn btc() -> Bars {
    bars_of(&read_json(&qt_fixture("btc-1d.json")))
}
/// Bars of a fixture CSV `time,open,high,low,close,volume` with # comments.
pub fn csv_bars(name: &str) -> Bars {
    let text = std::fs::read_to_string(core_fixture(name)).unwrap();
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.starts_with("time") && !l.trim().is_empty())
        .map(|l| {
            let f: Vec<f64> = l.split(',').map(|x| x.trim().parse::<f64>().unwrap()).collect();
            Bar { time: f[0] as i64, open: f[1], high: f[2], low: f[3], close: f[4], volume: f[5] }
        })
        .collect()
}
pub fn same_number(got: f64, want: f64) -> bool {
    if want.is_nan() {
        return got.is_nan();
    }
    if want.is_infinite() {
        return got == want;
    }
    got.is_finite() && (got - want).abs() <= 1e-9 * want.abs().max(1.0)
}
pub fn close(a: f64, b: f64, eps: f64) -> bool {
    (a.is_nan() && b.is_nan()) || (a - b).abs() <= eps
}
