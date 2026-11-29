//! The trial registry's figures (port of src/trials/Stats.{h,cpp}): what a backtest writes there, and what is read back
//! from every try on the same data (the deflated Sharpe of the best, who tried what). Pure computing on core::quant.
use super::registry::{latest_per_config, Registry, Trial};
use crate::core::backtest::{js_string, EquityPoint};
use crate::core::quant::{self, Checks, Gate, Pbo};
use crate::core::series::to_fixed;
use crate::core::Params;
use serde_json::Value;
use sha1::{Digest, Sha1};

/// "bt|BINANCE:BTCUSDT|3600"
pub fn backtest_family(market: &str, tf_seconds: i64) -> String {
    format!("bt|{market}|{tf_seconds}")
}
/// 12 hex digits of SHA-1
pub fn fingerprint(what: &[u8]) -> String {
    hex::encode(Sha1::digest(what))[..12].to_string()
}
/// A rule strategy's setup (its name left out); compact JSON with sorted keys, as the Qt app wrote it.
pub fn strategy_config(strategy: &Params) -> String {
    let mut s = strategy.clone();
    s.remove("name");
    fingerprint(crate::data::store::stringify(&Value::Object(s), 0).as_bytes())
}
pub fn pine_config(source: &str) -> String {
    fingerprint(source.as_bytes())
}
/// "rules: entryLong: … | stopLossPct 2" (English)
pub fn rule_label(strategy: &Params) -> String {
    let mut r = vec![];
    for k in ["entryLong", "exitLong", "entryShort", "exitShort"] {
        for x in strategy.get(k).and_then(|v| v.as_array()).cloned().unwrap_or_default() {
            r.push(format!("{k}: {} {} {}", js_string(x.get("left")), js_string(x.get("op")), js_string(x.get("right"))));
        }
    }
    let mut risk = vec![];
    for k in ["stopLossPct", "takeProfitPct", "trailingStopPct", "maxBarsInTrade", "positionPct", "feePct", "slippagePct", "spreadPct", "exitMatch"] {
        if strategy.contains_key(k) {
            risk.push(format!("{k} {}", js_string(strategy.get(k))));
        }
    }
    let rules: String = String::from_utf16_lossy(&r.join("; ").encode_utf16().take(220).collect::<Vec<u16>>());
    format!("rules: {rules}{}", if risk.is_empty() { String::new() } else { format!(" | {}", risk.join(", ")) })
}

/// sr, skew, kurt, n, sharpe (annualised from the bars' spacing), from / to and the daily returns, from an equity curve.
pub fn set_returns(t: &mut Trial, e: &[EquityPoint]) {
    let r: Vec<f64> = (1..e.len()).map(|i| if e[i - 1].value > 0.0 { e[i].value / e[i - 1].value - 1.0 } else { 0.0 }).collect();
    let m = quant::moments(&r);
    let sr = quant::sharpe(&r);
    t.n = r.len() as i64;
    t.sr = if sr.is_finite() { sr } else { 0.0 };
    t.skew = if m.skew.is_finite() { m.skew } else { 0.0 };
    t.kurt = if m.kurt.is_finite() { m.kurt } else { 3.0 };
    if e.is_empty() {
        return;
    }
    t.from = e[0].time;
    t.to = e.last().unwrap().time;
    let ppy = if e.len() > 1 && t.to > t.from { (365.0 * 86400.0 * (e.len() - 1) as f64) / (t.to - t.from) as f64 } else { 252.0 };
    t.sharpe = t.sr * ppy.sqrt();
    // compounded per UTC day: each day's last equity against the day before's (the first day against the first point)
    let day_of = |s: i64| s.div_euclid(86400);
    t.day0 = day_of(t.from);
    let days = day_of(t.to) - t.day0 + 1;
    if days <= 0 || days > 200000 {
        return;
    }
    let mut last = vec![f64::NAN; days as usize];
    for p in e {
        last[(day_of(p.time) - t.day0) as usize] = p.value;
    }
    t.daily = vec![0.0; days as usize];
    let mut prev = e[0].value;
    for d in 0..days as usize {
        if last[d].is_nan() {
            t.daily[d] = 0.0;
            continue;
        }
        t.daily[d] = if prev > 0.0 { (last[d] / prev - 1.0) as f32 } else { 0.0 };
        prev = last[d];
    }
}

pub fn psr_of(sr: f64, n: f64, skew: f64, kurt: f64, benchmark: f64) -> f64 {
    if !sr.is_finite() || n < 10.0 {
        return f64::NAN;
    }
    let denom = (1e-12f64).max(1.0 - skew * sr + ((kurt - 1.0) / 4.0) * sr * sr).sqrt();
    quant::norm_cdf(((sr - benchmark) * (n - 1.0).sqrt()) / denom)
}

/// The best of these tries (latest row of each setup) and its deflated Sharpe (Bailey & López de Prado).
#[derive(Clone, Debug, Default)]
pub struct Deflated {
    pub ok: bool,
    pub tries: i64,
    pub best: Trial,
    /// the best Sharpe noise would show (per period)
    pub sr0: f64,
    /// NaN when the best has too few returns
    pub dsr: f64,
}
pub fn deflate(latest: &[Trial]) -> Deflated {
    let mut d = Deflated { dsr: f64::NAN, ..Default::default() };
    if latest.is_empty() {
        return d;
    }
    let mut srs = vec![];
    let mut best: Option<usize> = None;
    for (i, t) in latest.iter().enumerate() {
        if !t.sr.is_finite() {
            continue;
        }
        srs.push(t.sr);
        if best.map(|b| t.sr > latest[b].sr).unwrap_or(true) {
            best = Some(i);
        }
    }
    d.ok = true;
    d.tries = latest.len() as i64;
    let Some(b) = best else {
        d.best = latest[0].clone();
        return d;
    };
    d.best = latest[b].clone();
    let var = if srs.len() > 1 {
        let m = quant::moments(&srs);
        m.sd * m.sd * (srs.len() as f64 / (srs.len() - 1) as f64)
    } else {
        0.0
    };
    d.sr0 = quant::expected_max_sharpe((d.tries as f64).max(1.0), var);
    d.dsr = psr_of(d.best.sr, d.best.n as f64, d.best.skew, d.best.kurt, d.sr0);
    d
}

/// Distinct setups tried by the user, by agent `me` (a who prefix) and by other agents.
#[derive(Clone, Copy, Debug, Default, serde::Serialize)]
pub struct Tried {
    pub all: i64,
    pub user: i64,
    pub me: i64,
    pub others: i64,
}
pub fn tried(rows: &[Trial], me: &str) -> Tried {
    use std::collections::HashSet;
    let (mut all, mut user, mut mine, mut others) = (HashSet::new(), HashSet::new(), HashSet::new(), HashSet::new());
    for t in rows {
        all.insert(t.config.clone());
        if t.origin == "user" {
            user.insert(t.config.clone());
        } else if !me.is_empty() && t.who.starts_with(me) {
            mine.insert(t.config.clone());
        } else {
            others.insert(t.config.clone());
        }
    }
    Tried { all: all.len() as i64, user: user.len() as i64, me: mine.len() as i64, others: others.len() as i64 }
}

/// PBO across tries: `self` (this run's daily returns from day0) and the others' rows → the PBO and how many strategies
/// it compared; None when there are too few strategies (3) or days (40).
#[derive(Clone, Copy, Debug)]
pub struct TriesPbo {
    pub pbo: Pbo,
    pub strategies: i64,
    pub days: i64,
}
pub fn pbo_across(day0: i64, self_: &[f32], others: &[(i64, Vec<f32>)]) -> Option<TriesPbo> {
    let t = self_.len() as i64;
    if t < 40 {
        return None;
    }
    let mut matrix: Vec<Vec<f64>> = vec![self_.iter().map(|&x| x as f64).collect()];
    for (d0, d) in others {
        let mut row = vec![0.0; t as usize];
        let mut covered = 0;
        for i in 0..t {
            let k = day0 + i - d0;
            if k < 0 || k >= d.len() as i64 {
                continue;
            }
            row[i as usize] = d[k as usize] as f64;
            covered += 1;
        }
        if covered as f64 >= 0.75 * t as f64 {
            matrix.push(row); // days it was not run: no position
        }
    }
    if matrix.len() < 3 {
        return None;
    }
    let p = quant::pbo(&matrix, 8)?;
    Some(TriesPbo { pbo: p, strategies: matrix.len() as i64, days: t })
}

/// "bt|…|3600" → 3600; 0 for other families
pub fn family_seconds(family: &str) -> i64 {
    if family.starts_with("bt|") {
        family.rsplit('|').next().and_then(|s| s.parse().ok()).unwrap_or(0)
    } else {
        0
    }
}
/// Evaluation mode: the tries an agent may see at moment asOf, those whose tested period had ended by then. Tries
/// without a period are left out. asOf 0: all.
pub fn visible_at(rows: &[Trial], as_of: i64) -> Vec<Trial> {
    if as_of <= 0 {
        return rows.to_vec();
    }
    rows.iter().filter(|t| t.to > 0 && t.to + family_seconds(&t.family) <= as_of).cloned().collect()
}

/// The quant checks of one strategy with every other strategy tried on the same data: the deflated Sharpe counts the
/// other strategies' tries besides the strategy's own nearby settings, and a gate "Overfitting across tries (PBO)".
/// `config` is this strategy's setup (left out of the others).
pub fn with_registry_checks(c: &mut Checks, base_equity: &[EquityPoint], family: &str, config: &str, reg: &Registry, as_of: i64) {
    if c.cancelled || family.is_empty() {
        return;
    }
    let mut others: Vec<Trial> = latest_per_config(&visible_at(&reg.family(family), as_of)).into_iter().filter(|t| t.config != config).collect();
    if others.len() > 200 {
        others = others[others.len() - 200..].to_vec(); // the 200 strategies tried last
    }
    if others.is_empty() {
        return;
    }
    let mut me = Trial::default();
    set_returns(&mut me, base_equity);
    let base_r: Vec<f64> = (1..base_equity.len()).map(|i| if base_equity[i - 1].value > 0.0 { base_equity[i].value / base_equity[i - 1].value - 1.0 } else { 0.0 }).collect();
    // the deflated Sharpe: the nearby settings and the other strategies, all tries on this data
    let own = c.trial_sharpes.len();
    let mut srs = c.trial_sharpes.clone();
    let mut counted = 0;
    for t in &others {
        if t.sr.is_finite() {
            srs.push(t.sr);
            counted += 1;
        }
    }
    let var = if srs.len() > 1 { quant::moments(&srs).sd.powi(2) * (srs.len() as f64 / (srs.len() - 1) as f64) } else { 0.0 };
    let sr0 = quant::expected_max_sharpe((srs.len() as f64).max(1.0), var);
    let deflated = quant::psr(&base_r, sr0);
    let raw = quant::sharpe(&base_r);
    let ann = if raw.is_finite() && raw != 0.0 && c.base_sharpe.is_finite() && c.base_sharpe != 0.0 {
        c.base_sharpe / raw
    } else if me.sharpe.is_finite() && me.sr != 0.0 {
        me.sharpe / me.sr
    } else {
        1.0
    };
    for g in c.gates.iter_mut() {
        if g.key != "dsr" || deflated.is_nan() {
            continue;
        }
        g.value = format!(
            "{} probability the edge is real after {} tries on this data: {} nearby settings and {} other strategies (needs above 0.95)",
            to_fixed(deflated, 3),
            srs.len(),
            own,
            counted
        );
        g.pass = deflated > 0.95;
        c.dsr = deflated;
        c.sr0 = sr0 * ann;
        c.trials = srs.len() as i64;
    }
    // overfitting across the strategies tried on this data
    let dailies: Vec<(i64, Vec<f32>)> = others
        .iter()
        .filter_map(|t| {
            let (d, d0) = reg.daily(t.id);
            (!d.is_empty()).then_some((d0, d))
        })
        .collect();
    if let Some(p) = pbo_across(me.day0, &me.daily, &dailies) {
        c.gates.push(Gate {
            key: "pbo_tries".into(),
            label: "Overfitting across tries (PBO)".into(),
            value: format!("{}% chance the best of the {} strategies tried on this data is below average on unseen data (needs under 50%)", to_fixed(p.pbo.pbo * 100.0, 1), p.strategies),
            pass: p.pbo.pbo < 0.5,
        });
    }
    c.passed = c.gates.iter().filter(|g| g.pass).count() as i64;
}
