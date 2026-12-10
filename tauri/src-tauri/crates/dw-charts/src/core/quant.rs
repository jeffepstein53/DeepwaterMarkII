//! Port of quant-terminal public/lib/quant.js (MIT, Copyright (c) 2026 Lewis Jackson) through the Qt port
//! src/charts/core/Quant.{h,cpp}. Quant checks for a strategy tester result: is the backtest real, or luck and
//! overfitting? The methods are the published ones quant desks use:
//!   - walk-forward: pick the best settings on the past only, then score them on the next stretch
//!   - probability of backtest overfitting (PBO) by combinatorially symmetric cross-validation
//!   - probabilistic and deflated Sharpe ratio (Bailey & Lopez de Prado)
//!   - cost stress: double the fees, triple the slippage (at least 0.05% a side), double the spread
//!   - Monte Carlo: reshuffle the trades thousands of times to see the spread of outcomes
//!   - parameter robustness: do nearby settings hold up, or is it one lucky number?
//! Each variant's returns come from one full backtest: signals only use past bars, so slicing them is look-ahead free.
//! Numbers that are null in the JS are NaN here (sharpe, psr, efficiency...); to_json() writes them as null.
use crate::core::backtest::{self as bt, jn, js_num, js_string, js_truthy, BtResult};
use crate::core::ind;
use crate::core::series::{js_max2 as js_max, num_str, to_fixed};
use crate::core::types::*;
use regex::Regex;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

const INF: f64 = f64::INFINITY;

fn js_round(x: f64) -> f64 {
    crate::core::ind::js_round(x)
}
fn jarr(v: &[f64]) -> Value {
    Value::Array(v.iter().map(|&x| jn(x)).collect())
}
/// arr.indexOf(Math.max(...arr)): first index of the largest, -1 if a NaN is in the array.
fn arg_max(v: &[f64]) -> i64 {
    let m = v.iter().fold(-INF, |m, &x| js_max(m, x));
    v.iter().position(|&x| x == m).map(|i| i as i64).unwrap_or(-1)
}
fn slice(r: &[f64], from: i64, to: i64) -> Vec<f64> {
    let from = from.clamp(0, r.len() as i64) as usize;
    let to = to.clamp(0, r.len() as i64) as usize;
    if to > from {
        r[from..to].to_vec()
    } else {
        vec![]
    }
}
/// sharpe(x) ?? fallback
fn sharpe_or(r: &[f64], fallback: f64) -> f64 {
    let s = sharpe(r);
    if s.is_nan() {
        fallback
    } else {
        s
    }
}

// ---------- maths ----------
/// Abramowitz & Stegun 7.1.26 on erf, accurate to about 1e-7
pub fn norm_cdf(x: f64) -> f64 {
    let t = 1.0 / (1.0 + (0.3275911 * x.abs()) / std::f64::consts::SQRT_2);
    let y = 1.0 - ((((1.061405429 * t - 1.453152027) * t + 1.421413741) * t - 0.284496736) * t + 0.254829592) * t * (-(x * x) / 2.0).exp();
    if x >= 0.0 {
        (1.0 + y) / 2.0
    } else {
        (1.0 - y) / 2.0
    }
}

/// Acklam's rational approximation, accurate to about 1e-9
pub fn norm_inv(p: f64) -> f64 {
    if p <= 0.0 {
        return -INF;
    }
    if p >= 1.0 {
        return INF;
    }
    const A: [f64; 6] = [-39.69683028665376, 220.9460984245205, -275.9285104469687, 138.357751867269, -30.66479806614716, 2.506628277459239];
    const B: [f64; 5] = [-54.47609879822406, 161.5858368580409, -155.6989798598866, 66.80131188771972, -13.28068155288572];
    const C: [f64; 6] = [-0.007784894002430293, -0.3223964580411365, -2.400758277161838, -2.549732539343734, 4.374664141464968, 2.938163982698783];
    const D: [f64; 4] = [0.007784695709041462, 0.3224671290700398, 2.445134137142996, 3.754408661907416];
    let lo = 0.02425;
    let hi = 1.0 - lo;
    if p < lo {
        let q = (-2.0 * p.ln()).sqrt();
        return (((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5]) / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0);
    }
    if p > hi {
        let q = (-2.0 * (1.0 - p).ln()).sqrt();
        return -(((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5]) / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0);
    }
    let q = p - 0.5;
    let r = q * q;
    (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5]) * q / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0)
}

#[derive(Clone, Copy, Debug)]
pub struct Moments {
    pub mean: f64,
    pub sd: f64,
    pub skew: f64,
    pub kurt: f64,
}
pub fn moments(r: &[f64]) -> Moments {
    let n = r.len() as f64;
    let mean = r.iter().sum::<f64>() / n;
    let (mut m2, mut m3, mut m4) = (0.0, 0.0, 0.0);
    for &x in r {
        let d = x - mean;
        m2 += d * d;
        m3 += d * d * d;
        m4 += d * d * d * d;
    }
    m2 /= n;
    m3 /= n;
    m4 /= n;
    let sd = m2.sqrt();
    Moments { mean, sd, skew: if sd > 0.0 { m3 / sd.powi(3) } else { 0.0 }, kurt: if sd > 0.0 { m4 / sd.powi(4) } else { 3.0 } }
}
/// per period; NaN = null (< 2 values or no spread)
pub fn sharpe(r: &[f64]) -> f64 {
    if r.len() < 2 {
        return NAN;
    }
    let m = moments(r);
    if m.sd > 0.0 {
        m.mean / m.sd
    } else {
        NAN
    }
}
/// Probability the true (per-period) Sharpe beats `benchmark`, given the sample's skew and kurtosis. NaN = null.
pub fn psr(r: &[f64], benchmark: f64) -> f64 {
    if r.len() < 10 {
        return NAN;
    }
    let m = moments(r);
    if !(m.sd > 0.0) {
        return NAN;
    }
    let sr = m.mean / m.sd;
    let denom = js_max(1e-12, 1.0 - m.skew * sr + ((m.kurt - 1.0) / 4.0) * sr * sr).sqrt();
    norm_cdf(((sr - benchmark) * ((r.len() - 1) as f64).sqrt()) / denom)
}
/// The best Sharpe you'd expect from n tries of pure noise with this spread of Sharpes.
pub fn expected_max_sharpe(n: f64, variance: f64) -> f64 {
    if n < 2.0 || !(variance > 0.0) {
        return 0.0;
    }
    let g = std::f64::consts::EULER_GAMMA;
    variance.sqrt() * ((1.0 - g) * norm_inv(1.0 - 1.0 / n) + g * norm_inv(1.0 - 1.0 / (n * std::f64::consts::E)))
}

#[derive(Clone, Copy, Debug)]
pub struct Pbo {
    pub pbo: f64,
    pub splits: i64,
}
/// Probability of backtest overfitting: split the history into `blocks`, try every half/half split, pick the best
/// variant on one half and see where it ranks on the other.
pub fn pbo(matrix: &[Vec<f64>], blocks: usize) -> Option<Pbo> {
    let v = matrix.len();
    let t = matrix.first().map(|r| r.len()).unwrap_or(0);
    if v < 2 || t < blocks * 5 {
        return None;
    }
    let size = (t / blocks) as i64;
    let slice_ids = |r: &[f64], ids: &[usize]| -> Vec<f64> {
        let mut out = vec![];
        for &b in ids {
            out.extend(slice(r, b as i64 * size, (b as i64 + 1) * size));
        }
        out
    };
    let mut combos: Vec<Vec<usize>> = vec![];
    fn pick(start: usize, blocks: usize, chosen: &mut Vec<usize>, combos: &mut Vec<Vec<usize>>) {
        if chosen.len() as f64 == blocks as f64 / 2.0 {
            combos.push(chosen.clone());
            return;
        }
        for b in start..blocks {
            chosen.push(b);
            pick(b + 1, blocks, chosen, combos);
            chosen.pop();
        }
    }
    pick(0, blocks, &mut vec![], &mut combos);
    let (mut below, mut counted) = (0, 0);
    for is in &combos {
        let oos: Vec<usize> = (0..blocks).filter(|b| !is.contains(b)).collect();
        let is_s: Vec<f64> = matrix.iter().map(|r| sharpe_or(&slice_ids(r, is), -INF)).collect();
        let best = arg_max(&is_s);
        let oos_s: Vec<f64> = matrix.iter().map(|r| sharpe_or(&slice_ids(r, &oos), -INF)).collect();
        let rf = if best >= 0 { oos_s[best as usize] } else { NAN };
        let rank = 1 + oos_s.iter().filter(|&&s| s < rf).count(); // 1 = worst
        let w = rank as f64 / (v + 1) as f64;
        counted += 1;
        if (w / (1.0 - w)).ln() <= 0.0 {
            below += 1;
        }
    }
    Some(Pbo { pbo: below as f64 / counted as f64, splits: counted })
}

/// Seeded random numbers (mulberry32), so the same strategy always shows the same Monte Carlo. Bit-for-bit the JS.
pub struct Rng {
    pub a: u32,
}
impl Rng {
    pub fn next(&mut self) -> f64 {
        self.a = self.a.wrapping_add(0x6d2b79f5);
        let mut t = self.a;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        (t ^ (t >> 14)) as f64 / 4294967296.0
    }
}
pub fn rng(seed: f64) -> Rng {
    // seed >>> 0 (ToUint32)
    let mut t = if seed.is_finite() { seed.trunc() } else { 0.0 };
    t %= 4294967296.0;
    if t < 0.0 {
        t += 4294967296.0;
    }
    Rng { a: t as u32 }
}

#[derive(Clone, Copy, Debug)]
pub struct MonteCarlo {
    pub runs: i64,
    pub p5: f64,
    pub p50: f64,
    pub p95: f64,
    pub dd_p50: f64,
    pub dd_p95: f64,
    pub loss_prob: f64,
}
impl MonteCarlo {
    pub fn to_json(&self) -> Value {
        json!({ "runs": self.runs, "p5": jn(self.p5), "p50": jn(self.p50), "p95": jn(self.p95), "ddP50": jn(self.dd_p50), "ddP95": jn(self.dd_p95), "lossProb": jn(self.loss_prob) })
    }
}
pub fn monte_carlo(trade_pcts: &[f64], runs: usize, seed: f64) -> Option<MonteCarlo> {
    if trade_pcts.len() < 5 {
        return None;
    }
    let mut rand = rng(seed);
    let n = trade_pcts.len();
    let mut finals = Vec::with_capacity(runs);
    let mut dds = Vec::with_capacity(runs);
    for _ in 0..runs {
        let (mut eq, mut peak, mut dd) = (1.0f64, 1.0f64, 0.0f64);
        for _ in 0..n {
            eq *= 1.0 + trade_pcts[(rand.next() * n as f64).floor() as usize] / 100.0;
            peak = js_max(peak, eq);
            dd = js_max(dd, (peak - eq) / peak);
        }
        finals.push((eq - 1.0) * 100.0);
        dds.push(dd * 100.0);
    }
    let q = |s: &[f64], p: f64| {
        let mut s = s.to_vec();
        // stable sort with (x, y) => x - y < 0 (NaN compare as equal)
        s.sort_by(|x, y| if x - y < 0.0 { std::cmp::Ordering::Less } else if y - x < 0.0 { std::cmp::Ordering::Greater } else { std::cmp::Ordering::Equal });
        let i = (s.len() as i64 - 1).min((p * s.len() as f64).floor() as i64);
        if i >= 0 && (i as usize) < s.len() {
            s[i as usize]
        } else {
            NAN
        }
    };
    let losses = finals.iter().filter(|&&x| x < 0.0).count();
    Some(MonteCarlo {
        runs: runs as i64,
        p5: q(&finals, 0.05),
        p50: q(&finals, 0.5),
        p95: q(&finals, 0.95),
        dd_p50: q(&dds, 0.5),
        dd_p95: q(&dds, 0.95),
        loss_prob: (losses as f64 / runs as f64) * 100.0,
    })
}

// ---------- the checks ----------
#[derive(Clone, Debug, Default)]
pub struct Variant {
    /// the tunables' settings
    pub values: Vec<f64>,
    pub is_base: bool,
    /// annualised; NaN = null
    pub sharpe: f64,
    /// stats.netProfitPct
    pub net_pct: f64,
    pub trades: i64,
}
#[derive(Clone, Debug, Default)]
pub struct Tunable {
    pub label: String,
    pub base: f64,
    pub values: Vec<f64>,
}
#[derive(Clone, Debug, Default)]
pub struct Fold {
    pub from: i64,
    pub to: i64,
    pub chosen: Vec<f64>,
    pub test_sharpe: f64,
    pub test_return_pct: f64,
}
#[derive(Clone, Debug, Default)]
pub struct WalkForward {
    pub folds: Vec<Fold>,
    pub oos_sharpe: f64,
    pub is_sharpe: f64,
    /// NaN = null
    pub efficiency: f64,
    pub positive_folds: i64,
}
#[derive(Clone, Debug, Default)]
pub struct Robustness {
    pub share: f64,
    pub params: Vec<Tunable>,
}
/// key: wf | pbo | dsr | cost | robust
#[derive(Clone, Debug, Default)]
pub struct Gate {
    pub key: String,
    pub label: String,
    pub value: String,
    pub pass: bool,
}

#[derive(Clone, Debug)]
pub struct Checks {
    pub base_sharpe: f64,
    pub base_net_pct: f64,
    pub base_trades: i64,
    pub variants: Vec<Variant>,
    pub tunables: Vec<Tunable>,
    pub walk_forward: Option<WalkForward>,
    pub pbo: Option<Pbo>,
    pub psr: f64,
    pub dsr: f64,
    pub sr0: f64,
    pub trials: i64,
    /// Deepwater (not in the JS): the per-period Sharpes the deflated Sharpe counted (one per version tried), so the
    /// trial registry can add the other strategies tried on the same data (trials::with_registry). Not in to_json().
    pub trial_sharpes: Vec<f64>,
    pub cost_stress: f64,
    pub robustness: Option<Robustness>,
    pub monte_carlo: Option<MonteCarlo>,
    pub gates: Vec<Gate>,
    pub passed: i64,
    /// stopped by the cancel flag: the rest is empty
    pub cancelled: bool,
}
impl Default for Checks {
    fn default() -> Self {
        Checks {
            base_sharpe: 0.0,
            base_net_pct: NAN,
            base_trades: 0,
            variants: vec![],
            tunables: vec![],
            walk_forward: None,
            pbo: None,
            psr: NAN,
            dsr: NAN,
            sr0: 0.0,
            trials: 0,
            trial_sharpes: vec![],
            cost_stress: NAN,
            robustness: None,
            monte_carlo: None,
            gates: vec![],
            passed: 0,
            cancelled: false,
        }
    }
}

impl Checks {
    /// the JS result object (what the HTTP API returns)
    pub fn to_json(&self) -> Value {
        let tun = |t: &Tunable| json!({ "label": t.label, "base": jn(t.base), "values": jarr(&t.values) });
        let wf = match &self.walk_forward {
            Some(w) => json!({
                "folds": w.folds.iter().map(|f| json!({ "from": f.from, "to": f.to, "chosen": jarr(&f.chosen), "testSharpe": jn(f.test_sharpe), "testReturnPct": jn(f.test_return_pct) })).collect::<Vec<_>>(),
                "oosSharpe": jn(w.oos_sharpe), "isSharpe": jn(w.is_sharpe), "efficiency": jn(w.efficiency), "positiveFolds": w.positive_folds,
            }),
            None => Value::Null,
        };
        let pb = self.pbo.map(|p| json!({ "pbo": jn(p.pbo), "splits": p.splits })).unwrap_or(Value::Null);
        let rb = match &self.robustness {
            Some(r) => json!({ "share": jn(r.share), "params": r.params.iter().map(|t| json!({ "label": t.label, "values": jarr(&t.values), "base": jn(t.base) })).collect::<Vec<_>>() }),
            None => Value::Null,
        };
        json!({
            "base": { "sharpe": jn(self.base_sharpe), "netPct": jn(self.base_net_pct), "trades": self.base_trades },
            "variants": self.variants.iter().map(|v| json!({ "values": jarr(&v.values), "isBase": v.is_base, "sharpe": jn(v.sharpe), "netPct": jn(v.net_pct), "trades": v.trades })).collect::<Vec<_>>(),
            "tunables": self.tunables.iter().map(tun).collect::<Vec<_>>(),
            "walkForward": wf, "pbo": pb, "psr": jn(self.psr), "dsr": jn(self.dsr), "sr0": jn(self.sr0), "trials": self.trials,
            "costStress": jn(self.cost_stress), "robustness": rb, "monteCarlo": self.monte_carlo.map(|m| m.to_json()).unwrap_or(Value::Null),
            "gates": self.gates.iter().map(|g| json!({ "key": g.key, "label": g.label, "value": g.value, "pass": g.pass })).collect::<Vec<_>>(),
            "passed": self.passed,
        })
    }
}

#[derive(Clone, Default)]
pub struct Options {
    pub mc_runs: usize,
    /// for intrabar 'magnifier'
    pub sub_bars: Bars,
    /// Keys of strategy.indicators in the JS order (serde_json sorts keys; the JS iterates them in insertion order,
    /// which picks the tunables). Empty = sorted order. indicator_order() reads it from the strategy's JSON text.
    pub indicator_order: Vec<String>,
}
impl Options {
    pub fn new() -> Self {
        Options { mc_runs: 2000, ..Default::default() }
    }
}

fn per_bar(equity: &[bt::EquityPoint]) -> Vec<f64> {
    (1..equity.len()).map(|i| equity[i].value / equity[i - 1].value - 1.0).collect()
}
fn periods_per_year(bars: &[Bar]) -> f64 {
    if bars.len() > 1 {
        (365.0 * 86400.0 * (bars.len() - 1) as f64) / (bars.last().unwrap().time - bars[0].time) as f64
    } else {
        252.0
    }
}

#[derive(Clone)]
struct Tun {
    key: String,
    param: String,
    base: f64,
    label: String,
}

/// Up to two whole-number settings to vary (indicator lengths and the like).
fn tunables(strategy: &Params, order: &[String]) -> Vec<Tun> {
    static PAREN: OnceLock<Regex> = OnceLock::new();
    let paren = PAREN.get_or_init(|| Regex::new(r" \(.*\)\z").unwrap());
    let mut out = vec![];
    let inds = strategy.get("indicators").and_then(|v| v.as_object()).cloned().unwrap_or_default();
    let mut keys: Vec<String> = vec![];
    for k in order {
        if inds.contains_key(k) && !keys.contains(k) {
            keys.push(k.clone());
        }
    }
    for k in inds.keys() {
        if !keys.contains(k) {
            keys.push(k.clone());
        }
    }
    for key in keys {
        let spec = inds.get(&key).and_then(|v| v.as_object()).cloned().unwrap_or_default();
        let id = js_string(spec.get("id"));
        let Some(def) = ind::by_id(&id) else { continue };
        let mut p = ind::defaults(&id);
        if let Some(params) = spec.get("params").and_then(|v| v.as_object()) {
            for (k, v) in params {
                p.insert(k.clone(), v.clone());
            }
        }
        for inp in &def.inputs {
            let v = js_num(p.get(&inp.key));
            if inp.kind != "int" || !(v >= 2.0) {
                continue;
            }
            let name = paren.replace(&def.name, "").to_string();
            out.push(Tun { key: key.clone(), param: inp.key.clone(), base: v, label: format!("{name} {}", inp.label.to_lowercase()) });
            if out.len() == 2 {
                return out;
            }
        }
    }
    out
}

fn with_params(strategy: &Params, settings: &[(Tun, f64)]) -> Params {
    let mut s = strategy.clone();
    let mut inds = s.get("indicators").and_then(|v| v.as_object()).cloned().unwrap_or_default();
    for (t, value) in settings {
        let mut spec = inds.get(&t.key).and_then(|v| v.as_object()).cloned().unwrap_or_default();
        let mut params = spec.get("params").and_then(|v| v.as_object()).cloned().unwrap_or_default();
        params.insert(t.param.clone(), jnum(*value));
        spec.insert("params".into(), Value::Object(params));
        inds.insert(t.key.clone(), Value::Object(spec));
    }
    s.insert("indicators".into(), Value::Object(inds));
    s
}

/// `x ?? def` on a strategy field, then as a number.
fn or_default(s: &Params, k: &str, def: f64) -> f64 {
    match s.get(k) {
        None | Some(Value::Null) => def,
        v => js_num(v),
    }
}

/// The same checks from runs made elsewhere (a Pine strategy): the strategy at its settings, at each nearby setting
/// (the tunables' grid, base included, in grid order), and with costs raised.
pub struct RunSet {
    pub base: BtResult,
    /// up to two settings varied, with the values tried
    pub tunables: Vec<Tunable>,
    pub variants: Vec<RunOne>,
    pub stressed: BtResult,
    /// the cost gate's text from the stressed net profit
    pub cost_text: Box<dyn Fn(f64) -> String + Send + Sync>,
    /// share of the account in each trade (Monte Carlo of the trades' %)
    pub size_pct: f64,
}
pub struct RunOne {
    pub values: Vec<f64>,
    pub is_base: bool,
    /// unused for the base
    pub result: BtResult,
}

pub fn checks_from(bars: &[Bar], runs: &RunSet, mc_runs: usize) -> anyhow::Result<Checks> {
    let ppy = periods_per_year(bars);
    let ann = ppy.sqrt();
    let base = &runs.base;
    let base_r = per_bar(&base.equity);
    struct V {
        v: Variant,
        returns: Vec<f64>,
        raw_sharpe: f64,
    }
    let variants: Vec<V> = runs
        .variants
        .iter()
        .map(|one| {
            let r = if one.is_base { base } else { &one.result };
            let returns = per_bar(&r.equity);
            let raw_sharpe = sharpe(&returns);
            V { v: Variant { values: one.values.clone(), is_base: one.is_base, sharpe: NAN, net_pct: r.stats.net_profit_pct, trades: r.stats.total_trades }, returns, raw_sharpe }
        })
        .collect();
    let matrix: Vec<Vec<f64>> = variants.iter().map(|x| x.returns.clone()).collect();
    let mut out = Checks::default();
    // walk-forward: anchored, 5 test windows after the first 30% of history
    if variants.len() > 1 && base_r.len() > 100 {
        let t = base_r.len() as i64;
        let start = (t as f64 * 0.3).floor() as i64;
        let folds = 5i64;
        let size = ((t - start) as f64 / folds as f64).floor() as i64;
        let mut oos: Vec<f64> = vec![];
        let mut is_chosen: Vec<f64> = vec![];
        let mut wf = WalkForward::default();
        for k in 0..folds {
            let s = start + k * size;
            let e = if k == folds - 1 { t } else { s + size };
            let train_s: Vec<f64> = matrix.iter().map(|r| sharpe_or(&slice(r, 0, s), -INF)).collect();
            let best = arg_max(&train_s);
            if best < 0 {
                anyhow::bail!("Cannot read properties of undefined (reading 'slice')");
            }
            let best = best as usize;
            let test = slice(&matrix[best], s, e);
            oos.extend(&test);
            is_chosen.push(train_s[best]);
            let ts = sharpe(&test);
            let acc = test.iter().fold(1.0, |a, x| a * (1.0 + x));
            wf.folds.push(Fold {
                from: if ((s + 1) as usize) < bars.len() { bars[(s + 1) as usize].time } else { 0 },
                to: if (e as usize) < bars.len() { bars[e as usize].time } else { 0 },
                chosen: variants[best].v.values.clone(),
                test_sharpe: (if ts.is_nan() { 0.0 } else { ts }) * ann,
                test_return_pct: (acc - 1.0) * 100.0,
            });
        }
        let so = sharpe(&oos);
        let oos_s = (if so.is_nan() { 0.0 } else { so }) * ann;
        let is_s = (is_chosen.iter().sum::<f64>() / folds as f64) * ann;
        wf.oos_sharpe = oos_s;
        wf.is_sharpe = is_s;
        wf.efficiency = if is_s > 0.0 { oos_s / is_s } else { NAN };
        wf.positive_folds = wf.folds.iter().filter(|f| f.test_return_pct > 0.0).count() as i64;
        out.walk_forward = Some(wf);
        out.gates.push(Gate {
            key: "wf".into(),
            label: "Walk-forward".into(),
            value: format!("{} Sharpe on data the settings were never picked on (needs above 0)", to_fixed(oos_s, 2)),
            pass: oos_s > 0.0,
        });
    }

    // overfitting
    if variants.len() > 2 {
        out.pbo = pbo(&matrix, 8);
    }
    if let Some(p) = out.pbo {
        out.gates.push(Gate {
            key: "pbo".into(),
            label: "Overfitting (PBO)".into(),
            value: format!("{}% chance the best-looking settings are below average on unseen data (needs under 50%)", to_fixed(p.pbo * 100.0, 1)),
            pass: p.pbo < 0.5,
        });
    }

    // Sharpe significance
    let srs: Vec<f64> = variants.iter().filter(|x| !x.raw_sharpe.is_nan()).map(|x| x.raw_sharpe).collect();
    let var_sr = if srs.len() > 1 { moments(&srs).sd.powi(2) * (srs.len() as f64 / (srs.len() - 1) as f64) } else { 0.0 };
    let sr0 = expected_max_sharpe((srs.len() as f64).max(1.0), var_sr);
    let prob_sharpe = psr(&base_r, 0.0);
    let deflated = psr(&base_r, sr0);
    if !deflated.is_nan() {
        out.gates.push(Gate {
            key: "dsr".into(),
            label: "Deflated Sharpe".into(),
            value: format!(
                "{} probability the edge is real after {} version{} tried (needs above 0.95)",
                to_fixed(deflated, 3),
                srs.len(),
                if srs.len() == 1 { "" } else { "s" }
            ),
            pass: deflated > 0.95,
        });
    }

    // costs: the strategy run again with costs raised (how, the caller says)
    let np = runs.stressed.stats.net_profit_pct;
    out.gates.push(Gate { key: "cost".into(), label: "Cost stress".into(), value: (runs.cost_text)(np), pass: np > 0.0 });

    // robustness: share of neighbouring settings that keep at least half the base Sharpe
    if variants.len() > 1 {
        let b = variants.iter().find(|x| x.v.is_base).map(|x| if x.raw_sharpe.is_nan() { 0.0 } else { x.raw_sharpe }).unwrap_or(0.0);
        let others = variants.iter().filter(|x| !x.v.is_base).count();
        let ok = variants.iter().filter(|x| !x.v.is_base && !x.raw_sharpe.is_nan() && b > 0.0 && x.raw_sharpe >= b * 0.5).count();
        let share = (ok as f64 / others as f64) * 100.0;
        out.robustness = Some(Robustness { share, params: runs.tunables.clone() });
        out.gates.push(Gate {
            key: "robust".into(),
            label: "Nearby settings".into(),
            value: format!("{}% of nearby settings keep at least half the Sharpe (needs 60%+)", to_fixed(share, 0)),
            pass: share >= 60.0,
        });
    }

    // a trade's % is on the money in it; the account only moves by the share sizePct put in
    let pcts: Vec<f64> = base.trades.iter().map(|t| (t.pnl_pct * runs.size_pct) / 100.0).collect();
    out.monte_carlo = monte_carlo(&pcts, mc_runs, 7.0);

    let bs = sharpe(&base_r);
    out.base_sharpe = (if bs.is_nan() { 0.0 } else { bs }) * ann;
    out.base_net_pct = base.stats.net_profit_pct;
    out.base_trades = base.stats.total_trades;
    out.variants = variants
        .iter()
        .map(|x| {
            let mut v = x.v.clone();
            v.sharpe = if x.raw_sharpe.is_nan() { NAN } else { x.raw_sharpe * ann };
            v
        })
        .collect();
    out.tunables = runs.tunables.clone();
    out.psr = prob_sharpe;
    out.dsr = deflated;
    out.sr0 = sr0 * ann;
    out.trials = srs.len() as i64;
    out.trial_sharpes = srs;
    out.cost_stress = np;
    out.passed = out.gates.iter().filter(|g| g.pass).count() as i64;
    Ok(out)
}

/// cancel (optional, read between the backtests): set by the caller when this run is superseded; the checks then
/// stop before the next backtest and return Checks with cancelled = true (nothing else filled).
pub fn quant_checks(bars: &[Bar], strategy: &Params, opt: &Options, cancel: Option<&AtomicBool>) -> anyhow::Result<Checks> {
    let stopped = || cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false);
    let cancelled = || Checks { cancelled: true, ..Default::default() };
    if stopped() {
        return Ok(cancelled());
    }
    let base = bt::backtest(bars, strategy, &opt.sub_bars)?;
    let tun = tunables(strategy, &opt.indicator_order);
    const MULT: [f64; 5] = [0.6, 0.8, 1.0, 1.2, 1.4];
    let axes: Vec<Vec<f64>> = tun
        .iter()
        .map(|t| {
            let mut ax: Vec<f64> = vec![];
            for m in MULT {
                let v = js_max(2.0, js_round(t.base * m));
                if !ax.contains(&v) {
                    ax.push(v);
                }
            }
            ax
        })
        .collect();
    let tunables_out: Vec<Tunable> = tun.iter().zip(&axes).map(|(t, ax)| Tunable { label: t.label.clone(), base: t.base, values: ax.clone() }).collect();
    let grid: Vec<Vec<f64>> = match tun.len() {
        0 => vec![vec![]],
        1 => axes[0].iter().map(|&v| vec![v]).collect(),
        _ => axes[0].iter().flat_map(|&a| axes[1].iter().map(move |&b| vec![a, b])).collect(),
    };
    // up to 25 independent backtests: spread over the cores (as pine_strategy's grid), each worker taking the next one;
    // a superseded run skips those not started yet. Results keep the grid's order, and the first error in that order is
    // the one returned, as when they ran one after another.
    let jobs: Vec<(Vec<f64>, bool)> = grid.into_iter().map(|vals| {
        let is_base = tun.iter().zip(&vals).all(|(t, v)| *v == t.base);
        (vals, is_base)
    }).collect();
    let results: Vec<parking_lot::Mutex<Option<anyhow::Result<BtResult>>>> = jobs.iter().map(|_| parking_lot::Mutex::new(None)).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).max(1).min(jobs.len().max(1));
    // the caller's symbol (thread-local) goes with the work to each thread: the same trading days as the base run
    let symbol = crate::core::pine_ind::current_symbol();
    std::thread::scope(|sc| {
        for _ in 0..threads {
            let work = || {
                let _sym = crate::core::pine_ind::SymbolScope::new(&symbol);
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= jobs.len() {
                        break;
                    }
                    if stopped() {
                        continue;
                    }
                    let (vals, is_base) = &jobs[i];
                    let r = if *is_base {
                        Ok(BtResult::default())
                    } else {
                        let settings: Vec<(Tun, f64)> = tun.iter().cloned().zip(vals.iter().copied()).collect();
                        bt::backtest(bars, &with_params(strategy, &settings), &opt.sub_bars)
                    };
                    *results[i].lock() = Some(r);
                }
            };
            // the callers run the checks on large stacks (the AI's backtest thread: 16 MB); the workers get 8 MB
            if std::thread::Builder::new().name("quant-grid".into()).stack_size(8 << 20).spawn_scoped(sc, work).is_err() {
                work(); // no thread to be had: this one does the rest
            }
        }
    });
    if stopped() {
        return Ok(cancelled());
    }
    let mut variants = vec![];
    for ((vals, is_base), r) in jobs.into_iter().zip(results) {
        let Some(r) = r.into_inner() else { return Ok(cancelled()) };
        variants.push(RunOne { values: vals, is_base, result: r? });
    }
    // costs: double the fees, triple the slippage (at least 0.05% a side), double the spread
    let stress_slip = js_max(or_default(strategy, "slippagePct", 0.05) * 3.0, 0.05);
    let mut stressed_strategy = strategy.clone();
    stressed_strategy.insert("feePct".into(), jnum(or_default(strategy, "feePct", 0.1) * 2.0));
    stressed_strategy.insert("slippagePct".into(), jnum(stress_slip));
    stressed_strategy.insert("spreadPct".into(), jnum(or_default(strategy, "spreadPct", 0.0) * 2.0));
    if stopped() {
        return Ok(cancelled());
    }
    let stressed = bt::backtest(bars, &stressed_strategy, &opt.sub_bars)?;
    let spread = js_truthy(strategy.get("spreadPct"));
    let cost_text = Box::new(move |np: f64| {
        // `${np >= 0 ? "+" : ""}${np}`: a null netProfitPct reads "+null" in the JS
        let np_text = if np.is_nan() { "+null".to_string() } else { format!("{}{}", if np >= 0.0 { "+" } else { "" }, num_str(np)) };
        format!(
            "{np_text}% with double fees and {}% slippage a side{} (needs above 0)",
            num_str(to_fixed(stress_slip, 3).parse::<f64>().unwrap_or(NAN)),
            if spread { " and double the spread" } else { "" }
        )
    });
    let runs = RunSet { base, tunables: tunables_out, variants, stressed, cost_text, size_pct: or_default(strategy, "positionPct", 100.0) };
    if stopped() {
        return Ok(cancelled());
    }
    checks_from(bars, &runs, opt.mc_runs)
}

// ---------- key order of strategy.indicators in the JSON text ----------
struct Scanner<'a> {
    s: &'a [u8],
    i: usize,
}
impl<'a> Scanner<'a> {
    fn ws(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }
    fn str(&mut self, out: Option<&mut String>) -> bool {
        self.ws();
        if self.i >= self.s.len() || self.s[self.i] != b'"' {
            return false;
        }
        let from = self.i;
        self.i += 1;
        while self.i < self.s.len() && self.s[self.i] != b'"' {
            self.i += if self.s[self.i] == b'\\' { 2 } else { 1 };
        }
        if self.i >= self.s.len() {
            return false;
        }
        self.i += 1;
        if let Some(o) = out {
            *o = serde_json::from_slice::<String>(&self.s[from..self.i]).unwrap_or_default();
        }
        true
    }
    fn skip(&mut self) -> bool {
        self.ws();
        if self.i >= self.s.len() {
            return false;
        }
        let c = self.s[self.i];
        if c == b'"' {
            return self.str(None);
        }
        if c == b'{' || c == b'[' {
            let close = if c == b'{' { b'}' } else { b']' };
            self.i += 1;
            self.ws();
            if self.i < self.s.len() && self.s[self.i] == close {
                self.i += 1;
                return true;
            }
            loop {
                if c == b'{' {
                    if !self.str(None) {
                        return false;
                    }
                    self.ws();
                    if self.i >= self.s.len() || self.s[self.i] != b':' {
                        return false;
                    }
                    self.i += 1;
                }
                if !self.skip() {
                    return false;
                }
                self.ws();
                if self.i < self.s.len() && self.s[self.i] == b',' {
                    self.i += 1;
                    continue;
                }
                if self.i < self.s.len() && self.s[self.i] == close {
                    self.i += 1;
                    return true;
                }
                return false;
            }
        }
        while self.i < self.s.len() && !b",}] \t\r\n".contains(&self.s[self.i]) {
            self.i += 1;
        }
        true
    }
    /// Keys of the object at i, in text order (duplicates once, at their first place).
    fn keys(&mut self, out: &mut Vec<String>, on_value: &mut dyn FnMut(&mut Scanner, &str) -> bool) -> bool {
        self.ws();
        if self.i >= self.s.len() || self.s[self.i] != b'{' {
            return false;
        }
        self.i += 1;
        self.ws();
        if self.i < self.s.len() && self.s[self.i] == b'}' {
            self.i += 1;
            return true;
        }
        loop {
            let mut k = String::new();
            if !self.str(Some(&mut k)) {
                return false;
            }
            self.ws();
            if self.i >= self.s.len() || self.s[self.i] != b':' {
                return false;
            }
            self.i += 1;
            if !out.contains(&k) {
                out.push(k.clone());
            }
            if !on_value(self, &k) {
                return false;
            }
            self.ws();
            if self.i < self.s.len() && self.s[self.i] == b',' {
                self.i += 1;
                continue;
            }
            if self.i < self.s.len() && self.s[self.i] == b'}' {
                self.i += 1;
                return true;
            }
            return false;
        }
    }
}

fn is_array_index(k: &str) -> bool {
    if k.is_empty() || k.len() > 10 || (k.len() > 1 && k.starts_with('0')) || !k.bytes().all(|c| c.is_ascii_digit()) {
        return false;
    }
    k.parse::<u64>().map(|v| v < 4294967295).unwrap_or(false)
}

/// The keys of the top-level "indicators" object in a strategy's JSON text, in JS property order (integer keys
/// ascending first, then the others as written). Empty if the text has none.
pub fn indicator_order(strategy_json: &[u8]) -> Vec<String> {
    let mut sc = Scanner { s: strategy_json, i: 0 };
    let mut top = vec![];
    let mut found: Vec<String> = vec![];
    let mut have = false;
    sc.keys(&mut top, &mut |sc: &mut Scanner, k: &str| {
        if k != "indicators" {
            return sc.skip();
        }
        // a later duplicate "indicators" replaces the value (JSON.parse keeps the last one)
        let mut ks = vec![];
        let mut inner = Scanner { s: sc.s, i: sc.i };
        if inner.keys(&mut ks, &mut |s2: &mut Scanner, _| s2.skip()) {
            found = ks;
            have = true;
        } else {
            found.clear();
            have = false;
        }
        sc.skip()
    });
    if !have {
        return vec![];
    }
    let (mut ints, rest): (Vec<String>, Vec<String>) = found.into_iter().partition(|k| is_array_index(k));
    ints.sort_by_key(|k| k.parse::<u64>().unwrap_or(0));
    ints.into_iter().chain(rest).collect()
}
