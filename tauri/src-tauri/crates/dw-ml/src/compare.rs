//! The figures of ml_compare, computed by the app from the trainings' own files, never by a model (port of src/ml/Compare):
//! a test period's predictions, their score, and whether two sets of predictions on the same rows really differ.
//! The bootstrap draws with std::mt19937 and libc++'s uniform_int_distribution, as the Qt app (macOS) did: the same seed
//! gives the same p-values as the Qt version.
use std::collections::{BTreeMap, HashMap};

/// predictions.csv of a supervised or semi-supervised run (probe_predictions.csv of a self-supervised one): date, actual,
/// predicted (a class, or a value), and since 2026-11-19 the two references next to each row: no_skill and persistence
/// (NaN where unknown). Older files: those two are empty.
#[derive(Clone, Debug, Default)]
pub struct Preds {
    pub dates: Vec<String>,
    pub actual: Vec<f64>,
    pub predicted: Vec<f64>,
    /// empty, or one per row
    pub no_skill: Vec<f64>,
    pub persistence: Vec<f64>,
}
impl Preds {
    pub fn ok(&self) -> bool {
        !self.actual.is_empty() && self.actual.len() == self.predicted.len() && self.actual.len() == self.dates.len()
    }
}

/// QString::toDouble: the whole cell must be a number
fn to_double(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    t.parse::<f64>().ok()
}

pub fn read_predictions(path: &str) -> Preds {
    let mut p = Preds::default();
    if path.is_empty() {
        return p;
    }
    let Ok(text) = std::fs::read_to_string(path) else { return p };
    let mut lines = text.lines();
    let Some(head) = lines.next() else { return p };
    let header: Vec<&str> = head.trim_end_matches('\r').split(',').collect();
    let col = |n: &str| header.iter().position(|h| *h == n);
    let (Some(cd), Some(ca), Some(cp)) = (col("date"), col("actual"), col("predicted")) else { return p };
    let (cn, cr) = (col("no_skill"), col("persistence"));
    let need = cd.max(ca).max(cp);
    for line in lines {
        let c: Vec<&str> = line.trim_end_matches('\r').split(',').collect();
        if c.len() <= need {
            continue;
        }
        let (Some(a), Some(v)) = (to_double(c[ca]), to_double(c[cp])) else { continue };
        if !a.is_finite() || !v.is_finite() {
            continue;
        }
        p.dates.push(c[cd].chars().take(19).collect());
        p.actual.push(a);
        p.predicted.push(v);
        let opt = |k: Option<usize>| k.and_then(|k| c.get(k)).and_then(|x| to_double(x)).filter(|x| x.is_finite()).unwrap_or(f64::NAN);
        if cn.is_some() {
            p.no_skill.push(opt(cn));
        }
        if cr.is_some() {
            p.persistence.push(opt(cr));
        }
    }
    p
}

fn lround(v: f64) -> i64 {
    v.round() as i64
}

/// balanced accuracy of the rows idx (all rows when None)
fn ba(a: &[f64], p: &[f64], idx: Option<&[usize]>) -> f64 {
    let mut per: BTreeMap<i64, (i64, i64)> = BTreeMap::new();
    let n = idx.map(|x| x.len()).unwrap_or(a.len());
    for k in 0..n {
        let i = idx.map(|x| x[k]).unwrap_or(k);
        let cls = lround(a[i]);
        let rc = per.entry(cls).or_insert((0, 0));
        rc.1 += 1;
        if lround(p[i]) == cls {
            rc.0 += 1;
        }
    }
    if per.is_empty() {
        return f64::NAN;
    }
    per.values().map(|(r, c)| *r as f64 / *c as f64).sum::<f64>() / per.len() as f64
}
fn mae(a: &[f64], p: &[f64], idx: Option<&[usize]>) -> f64 {
    let n = idx.map(|x| x.len()).unwrap_or(a.len());
    if n == 0 {
        return f64::NAN;
    }
    let mut s = 0.0;
    for k in 0..n {
        let i = idx.map(|x| x[k]).unwrap_or(k);
        s += (a[i] - p[i]).abs();
    }
    s / n as f64
}

/// The mean, over the classes the actual values hold, of the share of each class predicted right (rounded values are
/// the classes).
pub fn balanced_accuracy(actual: &[f64], predicted: &[f64]) -> f64 {
    if actual.len() != predicted.len() {
        return f64::NAN;
    }
    ba(actual, predicted, None)
}
pub fn mean_abs_error(actual: &[f64], predicted: &[f64]) -> f64 {
    if actual.len() != predicted.len() {
        return f64::NAN;
    }
    mae(actual, predicted, None)
}

/// The rows two runs were both tested on, by date: for each common date its index in a and in b (a's order).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Common {
    pub ia: Vec<usize>,
    pub ib: Vec<usize>,
}
pub fn common_rows(a: &[String], b: &[String]) -> Common {
    let mut c = Common::default();
    let mut where_: HashMap<&str, usize> = HashMap::new();
    for (j, d) in b.iter().enumerate() {
        where_.insert(d.as_str(), j); // the last one wins (QHash::insert)
    }
    for (i, d) in a.iter().enumerate() {
        if let Some(j) = where_.get(d.as_str()) {
            c.ia.push(i);
            c.ib.push(*j);
        }
    }
    c
}

// ------------------------------------------------------------------------------------------------ std::mt19937
pub struct Mt19937 {
    mt: [u32; 624],
    i: usize,
}
impl Mt19937 {
    pub fn new(seed: u32) -> Self {
        let mut mt = [0u32; 624];
        mt[0] = seed;
        for k in 1..624 {
            mt[k] = 1812433253u32.wrapping_mul(mt[k - 1] ^ (mt[k - 1] >> 30)).wrapping_add(k as u32);
        }
        Mt19937 { mt, i: 624 }
    }
    pub fn next_u32(&mut self) -> u32 {
        if self.i >= 624 {
            for k in 0..624 {
                let y = (self.mt[k] & 0x8000_0000) | (self.mt[(k + 1) % 624] & 0x7fff_ffff);
                let mut v = self.mt[(k + 397) % 624] ^ (y >> 1);
                if y & 1 != 0 {
                    v ^= 0x9908_b0df;
                }
                self.mt[k] = v;
            }
            self.i = 0;
        }
        let mut y = self.mt[self.i];
        self.i += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^= y >> 18;
        y
    }
    /// libc++'s std::uniform_int_distribution<int>(a, b) on this engine
    pub fn uniform(&mut self, a: i32, b: i32) -> i32 {
        let rp = (b as i64 - a as i64 + 1) as u64;
        if rp == 1 {
            return a;
        }
        if rp == 1u64 << 32 {
            return (self.next_u32() as i64 + a as i64) as i32;
        }
        let rp = rp as u32;
        // rp ≥ 2: w = floor(log2 rp) ≥ 1, one more bit unless rp is a power of two
        let mut w = 32 - rp.leading_zeros() - 1;
        if rp & (u32::MAX >> (32 - w)) != 0 {
            w += 1;
        }
        let mask = if w >= 32 { u32::MAX } else { u32::MAX >> (32 - w) };
        loop {
            let u = self.next_u32() & mask;
            if u < rp {
                return (u as i64 + a as i64) as i32;
            }
        }
    }
}

/// Do predictions A and B score differently on the same rows? Paired moving-block bootstrap (blocks of `block` rows keep
/// the dependence of overlapping targets and of markets' regimes). diff = score(A) − score(B), "higher is better"
/// (balanced accuracy, or −MAE for values); p = two-sided share of resamples on the other side of zero.
#[derive(Clone, Copy, Debug)]
pub struct Paired {
    pub score_a: f64,
    pub score_b: f64,
    pub diff: f64,
    pub p: f64,
    pub rows: usize,
}
impl Default for Paired {
    fn default() -> Self {
        Paired { score_a: 0.0, score_b: 0.0, diff: 0.0, p: 1.0, rows: 0 }
    }
}

pub fn paired_bootstrap(actual: &[f64], pred_a: &[f64], pred_b: &[f64], classification: bool, block: usize, resamples: usize, seed: u32) -> Paired {
    let mut out = Paired::default();
    let n = actual.len();
    if n < 2 || pred_a.len() != n || pred_b.len() != n {
        return out;
    }
    let score = |pred: &[f64], idx: Option<&[usize]>| if classification { ba(actual, pred, idx) } else { -mae(actual, pred, idx) };
    out.rows = n;
    out.score_a = score(pred_a, None);
    out.score_b = score(pred_b, None);
    out.diff = out.score_a - out.score_b;
    let block = block.clamp(1, n);
    let mut rng = Mt19937::new(seed);
    let hi = (n - block) as i32;
    let mut idx = vec![0usize; n];
    let (mut below, mut above, mut used) = (0usize, 0usize, 0usize);
    // what every resample reads, worked out once: each row's class (as an index into the sorted classes, so the per-class
    // shares add up in ba's order) and whether each model got it right; or each row's absolute errors. A resample is then
    // one pass with no map: the same numbers as ba / mae on the drawn rows, summed in the same order.
    let fast = if classification {
        let keys: Vec<i64> = actual.iter().map(|&v| lround(v)).collect();
        let mut classes = keys.clone();
        classes.sort_unstable();
        classes.dedup();
        let class: Vec<usize> = keys.iter().map(|k| classes.binary_search(k).unwrap_or(0)).collect();
        let hit_a: Vec<bool> = (0..n).map(|i| lround(pred_a[i]) == keys[i]).collect();
        let hit_b: Vec<bool> = (0..n).map(|i| lround(pred_b[i]) == keys[i]).collect();
        Fast::Classes { k: classes.len(), class, hit_a, hit_b }
    } else {
        let ea: Vec<f64> = (0..n).map(|i| (actual[i] - pred_a[i]).abs()).collect();
        let eb: Vec<f64> = (0..n).map(|i| (actual[i] - pred_b[i]).abs()).collect();
        Fast::Errors { ea, eb }
    };
    let (mut cnt, mut ra, mut rb) = (vec![0i64; 0], vec![0i64; 0], vec![0i64; 0]);
    if let Fast::Classes { k, .. } = &fast {
        (cnt, ra, rb) = (vec![0; *k], vec![0; *k], vec![0; *k]);
    }
    for _ in 0..resamples {
        let mut k = 0;
        while k < n {
            let s = rng.uniform(0, hi) as usize;
            let mut j = 0;
            while j < block && k < n {
                idx[k] = s + j;
                k += 1;
                j += 1;
            }
        }
        let d = match &fast {
            Fast::Classes { class, hit_a, hit_b, .. } => {
                cnt.iter_mut().for_each(|x| *x = 0);
                ra.iter_mut().for_each(|x| *x = 0);
                rb.iter_mut().for_each(|x| *x = 0);
                for &i in &idx {
                    let c = class[i];
                    cnt[c] += 1;
                    ra[c] += hit_a[i] as i64;
                    rb[c] += hit_b[i] as i64;
                }
                let share = |r: &[i64]| {
                    let (mut sum, mut m) = (0.0, 0usize);
                    for c in 0..cnt.len() {
                        if cnt[c] > 0 {
                            sum += r[c] as f64 / cnt[c] as f64;
                            m += 1;
                        }
                    }
                    if m == 0 { f64::NAN } else { sum / m as f64 }
                };
                share(&ra) - share(&rb)
            }
            Fast::Errors { ea, eb } => {
                let (mut sa, mut sb) = (0.0, 0.0);
                for &i in &idx {
                    sa += ea[i];
                    sb += eb[i];
                }
                -(sa / n as f64) - -(sb / n as f64)
            }
        };
        if !d.is_finite() {
            continue;
        }
        used += 1;
        if d <= 0.0 {
            below += 1;
        }
        if d >= 0.0 {
            above += 1;
        }
    }
    if used == 0 {
        return out;
    }
    let far = if out.diff > 0.0 {
        below as f64 / used as f64
    } else if out.diff < 0.0 {
        above as f64 / used as f64
    } else {
        1.0
    };
    out.p = (2.0 * far).min(1.0);
    out
}

enum Fast {
    Classes { k: usize, class: Vec<usize>, hit_a: Vec<bool>, hit_b: Vec<bool> },
    Errors { ea: Vec<f64>, eb: Vec<f64> },
}

/// Bonferroni: a p-value among `tries` (the trainings that tried the same question on the same market).
pub fn adjusted(p: f64, tries: i64) -> f64 {
    (p * tries.max(1) as f64).min(1.0)
}

/// Probability of backtest overfitting across setups (CSCV): `per_row` = one series per setup of the same rows in time
/// order, each row's score (higher is better). splits = 0: not enough to compute (3 setups, 10 rows a block).
#[derive(Clone, Copy, Debug)]
pub struct Pbo {
    pub pbo: f64,
    pub splits: usize,
    pub rows: usize,
    pub setups: usize,
}
pub fn pbo(m: &[Vec<f64>], blocks: usize) -> Pbo {
    let mut out = Pbo { pbo: f64::NAN, splits: 0, rows: 0, setups: m.len() };
    out.rows = m.first().map(|r| r.len()).unwrap_or(0);
    if out.setups < 3 || blocks < 2 || blocks % 2 != 0 || out.rows < blocks * 10 {
        return out;
    }
    if m.iter().any(|r| r.len() != out.rows) {
        return out;
    }
    let size = out.rows / blocks;
    let mean_on = |r: &[f64], ids: &[usize]| {
        let mut s = 0.0;
        for &b in ids {
            for v in &r[b * size..(b + 1) * size] {
                s += v;
            }
        }
        s / (ids.len() as f64 * size as f64)
    };
    let (mut below, mut splits) = (0usize, 0usize);
    let mut chosen: Vec<usize> = vec![];
    fn pick(start: usize, blocks: usize, chosen: &mut Vec<usize>, f: &mut dyn FnMut(&[usize])) {
        if chosen.len() == blocks / 2 {
            f(chosen);
            return;
        }
        for b in start..blocks {
            chosen.push(b);
            pick(b + 1, blocks, chosen, f);
            chosen.pop();
        }
    }
    let mut visit = |ch: &[usize]| {
        let rest: Vec<usize> = (0..blocks).filter(|b| !ch.contains(b)).collect();
        let (mut best, mut best_is) = (0usize, f64::NEG_INFINITY);
        for (v, r) in m.iter().enumerate() {
            let x = mean_on(r, ch);
            if x > best_is {
                best_is = x;
                best = v;
            }
        }
        let r = mean_on(&m[best], &rest);
        let mut rank = 1;
        for row in m {
            if mean_on(row, &rest) < r {
                rank += 1;
            }
        }
        let w = rank as f64 / (m.len() + 1) as f64;
        if (w / (1.0 - w)).ln() <= 0.0 {
            below += 1;
        }
        splits += 1;
    };
    pick(0, blocks, &mut chosen, &mut visit);
    out.splits = splits;
    out.pbo = if splits > 0 { below as f64 / splits as f64 } else { f64::NAN };
    out
}

/// Each row's score for pbo(): classification, right = 1 / (classes × share of the row's class) so that the mean is the
/// balanced accuracy; values, minus the absolute error.
pub fn row_scores(actual: &[f64], predicted: &[f64], classification: bool) -> Vec<f64> {
    let mut out = vec![0.0; actual.len()];
    if !classification {
        for i in 0..actual.len() {
            out[i] = -(predicted[i] - actual[i]).abs();
        }
        return out;
    }
    let mut count: HashMap<i64, usize> = HashMap::new();
    for a in actual {
        *count.entry(lround(*a)).or_default() += 1;
    }
    let n = actual.len() as f64;
    let k = count.len() as f64;
    for i in 0..actual.len() {
        let a = lround(actual[i]);
        if lround(predicted[i]) == a {
            out[i] = n / (k * count[&a] as f64);
        }
    }
    out
}

#[cfg(test)]
mod fast_bootstrap_tests {
    use super::*;

    /// The resampling loop as it was (ba / mae on every drawn row set): the single-pass one must give the same p.
    fn reference(actual: &[f64], a: &[f64], b: &[f64], cls: bool, block: usize, resamples: usize, seed: u32) -> f64 {
        let n = actual.len();
        let score = |p: &[f64], idx: Option<&[usize]>| if cls { ba(actual, p, idx) } else { -mae(actual, p, idx) };
        let diff = score(a, None) - score(b, None);
        let block = block.clamp(1, n);
        let mut rng = Mt19937::new(seed);
        let hi = (n - block) as i32;
        let mut idx = vec![0usize; n];
        let (mut below, mut above, mut used) = (0usize, 0usize, 0usize);
        for _ in 0..resamples {
            let mut k = 0;
            while k < n {
                let s = rng.uniform(0, hi) as usize;
                let mut j = 0;
                while j < block && k < n {
                    idx[k] = s + j;
                    k += 1;
                    j += 1;
                }
            }
            let d = score(a, Some(&idx)) - score(b, Some(&idx));
            if !d.is_finite() {
                continue;
            }
            used += 1;
            below += (d <= 0.0) as usize;
            above += (d >= 0.0) as usize;
        }
        let far = if diff > 0.0 { below as f64 / used as f64 } else if diff < 0.0 { above as f64 / used as f64 } else { 1.0 };
        (2.0 * far).min(1.0)
    }

    #[test]
    fn single_pass_matches_the_reference() {
        let mut x: u64 = 7;
        let mut rnd = move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x % 10_000) as f64 / 10_000.0
        };
        for &(n, classes) in &[(300usize, 3i64), (2000, 2), (777, 5)] {
            let actual: Vec<f64> = (0..n).map(|_| (rnd() * classes as f64).floor()).collect();
            let a: Vec<f64> = actual.iter().map(|&v| if rnd() < 0.6 { v } else { (rnd() * classes as f64).floor() }).collect();
            let b: Vec<f64> = actual.iter().map(|&v| if rnd() < 0.5 { v } else { (rnd() * classes as f64).floor() }).collect();
            let got = paired_bootstrap(&actual, &a, &b, true, 5, 300, 12345);
            assert_eq!(got.p.to_bits(), reference(&actual, &a, &b, true, 5, 300, 12345).to_bits(), "classes n={n}");
            let ya: Vec<f64> = actual.iter().map(|v| v + rnd() - 0.5).collect();
            let yb: Vec<f64> = actual.iter().map(|v| v + 1.2 * (rnd() - 0.5)).collect();
            let got = paired_bootstrap(&actual, &ya, &yb, false, 7, 300, 12345);
            assert_eq!(got.p.to_bits(), reference(&actual, &ya, &yb, false, 7, 300, 12345).to_bits(), "errors n={n}");
        }
    }
}
