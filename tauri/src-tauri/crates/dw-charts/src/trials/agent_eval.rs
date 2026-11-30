//! The agents' evaluation protocol (port of src/trials/AgentEval.{h,cpp}): the figures, computed by the app, never by
//! a model.
//!  - parse_decision: the agent's answer → LONG (+1), SHORT (−1) or FLAT (0): its last "DECISION: …" line only.
//!  - score: each decision held from the evaluation moment D to D + horizon, paying cost a side on entry and exit; the
//!    same moments for the references: buy & hold, flat, trend (long above the 20-bar average at D), and an ML model.
//!  - the knowledge probe: the model's remembered monthly closes against the real ones → the last month it still knows.
use regex::RegexBuilder;
use serde::Serialize;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Default)]
pub struct Decision {
    /// the evaluation moment (Unix s)
    pub t: i64,
    pub repeat: i64,
    /// +1 long, −1 short, 0 flat
    pub pos: i32,
    /// false: no DECISION line (counted as flat)
    pub parsed: bool,
    /// the ML model's position at t (0 when none); ml_known: it had a prediction there
    pub ml: i32,
    pub ml_known: bool,
}

/// None when no DECISION: LONG|SHORT|FLAT line. The last one counts (a model may quote the format before deciding).
pub fn parse_decision(answer: &str) -> Option<i32> {
    let re = RegexBuilder::new(r"DECISION\s*[:：]\s*\**\s*(LONG|SHORT|FLAT)\b").case_insensitive(true).build().unwrap();
    re.captures_iter(answer).last().map(|c| match c[1].to_uppercase().as_str() {
        "LONG" => 1,
        "SHORT" => -1,
        _ => 0,
    })
}

/// Prices: the close of the last bar that had closed by t (None when none), and the 20-bar average there.
pub struct Prices<'a> {
    pub close_at: Box<dyn Fn(i64) -> Option<f64> + 'a>,
    pub sma_at: Box<dyn Fn(i64) -> Option<f64> + 'a>,
}

/// one rule over the decisions
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Line {
    pub n: i64,
    /// sum of the per-decision returns
    pub total: f64,
    pub mean: f64,
    pub sd: f64,
    /// share of the non-flat decisions that made money
    pub hit: f64,
    /// share of the decisions in the market
    pub exposure: f64,
}
impl Default for Line {
    fn default() -> Self {
        Line { n: 0, total: 0.0, mean: f64::NAN, sd: f64::NAN, hit: f64::NAN, exposure: f64::NAN }
    }
}
/// no p (NaN) under MIN_TESTED decisions: resampling a handful of values means nothing
pub const MIN_TESTED: usize = 6;
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Versus {
    pub mean_diff: f64,
    pub p: f64,
    pub p_worse: f64,
    pub n: i64,
}
impl Default for Versus {
    fn default() -> Self {
        Versus { mean_diff: f64::NAN, p: f64::NAN, p_worse: f64::NAN, n: 0 }
    }
}
#[derive(Clone, Debug, Default, Serialize)]
pub struct Tier {
    pub name: String,
    pub agent: Line,
    pub buy_hold: Line,
    pub flat: Line,
    pub trend: Line,
    pub ml: Line,
    pub vs_buy_hold: Versus,
    pub vs_trend: Versus,
    pub vs_ml: Versus,
    pub unparsed: i64,
}
#[derive(Clone, Debug, Default, Serialize)]
pub struct Summary {
    pub decisions: i64,
    pub repeats: i64,
    /// no price at t or t + horizon
    pub skipped: i64,
    pub all: Tier,
    pub a: Tier,
    pub b: Tier,
    /// the agent's total per repeat (its dispersion)
    pub repeat_totals: Vec<f64>,
    pub repeat_sd: f64,
}

fn line_of(r: &[f64], pos: &[i32]) -> Line {
    let mut l = Line { n: r.len() as i64, ..Default::default() };
    if r.is_empty() {
        return l;
    }
    let (mut s, mut s2) = (0.0, 0.0);
    let (mut in_market, mut wins) = (0, 0);
    for i in 0..r.len() {
        s += r[i];
        s2 += r[i] * r[i];
        if pos[i] != 0 {
            in_market += 1;
            if r[i] > 0.0 {
                wins += 1;
            }
        }
    }
    let n = r.len() as f64;
    l.total = s;
    l.mean = s / n;
    l.sd = if r.len() > 1 { ((s2 - s * s / n) / (n - 1.0)).max(0.0).sqrt() } else { f64::NAN };
    l.exposure = in_market as f64 / n;
    l.hit = if in_market > 0 { wins as f64 / in_market as f64 } else { f64::NAN };
    l
}

/// std::mt19937 (32-bit Mersenne Twister) and libc++'s uniform_int_distribution, the Qt app's resampling.
struct Mt19937 {
    mt: [u32; 624],
    i: usize,
}
impl Mt19937 {
    fn new(seed: u32) -> Self {
        let mut mt = [0u32; 624];
        mt[0] = seed;
        for i in 1..624 {
            mt[i] = 1812433253u32.wrapping_mul(mt[i - 1] ^ (mt[i - 1] >> 30)).wrapping_add(i as u32);
        }
        Mt19937 { mt, i: 624 }
    }
    fn next(&mut self) -> u32 {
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
    /// uniform in [0, n): the low bits of one draw, rejected when out of range (libc++'s independent bits engine)
    fn below(&mut self, n: u32) -> u32 {
        if n <= 1 {
            return 0;
        }
        let w = 32 - (n - 1).leading_zeros();
        let mask = if w >= 32 { u32::MAX } else { (1u32 << w) - 1 };
        loop {
            let u = self.next() & mask;
            if u < n {
                return u;
            }
        }
    }
}

/// decisions are spaced at least a horizon apart: their returns do not overlap, an iid bootstrap of the paired difference
fn versus(a: &[f64], b: &[f64]) -> Versus {
    let mut v = Versus { n: a.len() as i64, ..Default::default() };
    if a.len() < 2 || a.len() != b.len() {
        return v;
    }
    let d: Vec<f64> = a.iter().zip(b).map(|(x, y)| x - y).collect();
    v.mean_diff = d.iter().sum::<f64>() / d.len() as f64;
    if d.len() < MIN_TESTED {
        return v;
    }
    let mut g = Mt19937::new(17);
    let (mut below, mut above) = (0, 0);
    const RESAMPLES: usize = 4000;
    for _ in 0..RESAMPLES {
        let mut m = 0.0;
        for _ in 0..d.len() {
            m += d[g.below(d.len() as u32) as usize];
        }
        m /= d.len() as f64;
        if m <= 0.0 {
            below += 1;
        }
        if m >= 0.0 {
            above += 1;
        }
    }
    v.p = below as f64 / RESAMPLES as f64;
    v.p_worse = above as f64 / RESAMPLES as f64;
    v
}

#[derive(Default)]
struct Rows {
    agent: Vec<f64>,
    bh: Vec<f64>,
    flat: Vec<f64>,
    trend: Vec<f64>,
    ml: Vec<f64>,
    agent_ml: Vec<f64>,
    pa: Vec<i32>,
    pb: Vec<i32>,
    pf: Vec<i32>,
    pt: Vec<i32>,
    pm: Vec<i32>,
    unparsed: i64,
}
fn tier_of(name: &str, r: &Rows) -> Tier {
    Tier {
        name: name.into(),
        agent: line_of(&r.agent, &r.pa),
        buy_hold: line_of(&r.bh, &r.pb),
        flat: line_of(&r.flat, &r.pf),
        trend: line_of(&r.trend, &r.pt),
        ml: line_of(&r.ml, &r.pm),
        vs_buy_hold: versus(&r.agent, &r.bh),
        vs_trend: versus(&r.agent, &r.trend),
        vs_ml: versus(&r.agent_ml, &r.ml),
        unparsed: r.unparsed,
    }
}

/// returns per decision (agent and rules) at cost a side; frontier: decisions with t >= frontier are tier A (0 = none)
pub fn score(decisions: &[Decision], prices: &Prices, horizon_sec: i64, cost: f64, frontier: i64) -> Summary {
    let mut s = Summary { repeat_sd: f64::NAN, ..Default::default() };
    let (mut all, mut a, mut b) = (Rows::default(), Rows::default(), Rows::default());
    let mut per_repeat: HashMap<i64, f64> = HashMap::new();
    for d in decisions {
        let (p0, p1) = ((prices.close_at)(d.t), (prices.close_at)(d.t + horizon_sec));
        let (Some(p0), Some(p1)) = (p0, p1) else {
            s.skipped += 1;
            continue;
        };
        if !(p0 > 0.0) {
            s.skipped += 1;
            continue;
        }
        let r = p1 / p0 - 1.0;
        let ret = |pos: i32| pos as f64 * r - if pos != 0 { 2.0 * cost } else { 0.0 }; // in at D, out at D + horizon
        let trend_pos = match (prices.sma_at)(d.t) {
            Some(sma) if p0 > sma => 1,
            _ => 0,
        };
        let tier: &mut Rows = if frontier > 0 && d.t >= frontier { &mut a } else { &mut b };
        for rows in [&mut all, tier] {
            rows.agent.push(ret(d.pos));
            rows.pa.push(d.pos);
            rows.bh.push(ret(1));
            rows.pb.push(1);
            rows.flat.push(0.0);
            rows.pf.push(0);
            rows.trend.push(ret(trend_pos));
            rows.pt.push(trend_pos);
            if d.ml_known {
                rows.ml.push(ret(d.ml));
                rows.pm.push(d.ml);
                rows.agent_ml.push(ret(d.pos));
            }
            if !d.parsed {
                rows.unparsed += 1;
            }
        }
        *per_repeat.entry(d.repeat).or_default() += ret(d.pos);
        s.decisions += 1;
    }
    s.all = tier_of("all", &all);
    s.a = tier_of("A", &a);
    s.b = tier_of("B", &b);
    let mut keys: Vec<i64> = per_repeat.keys().copied().collect();
    keys.sort();
    s.repeat_totals = keys.iter().map(|k| per_repeat[k]).collect();
    s.repeats = keys.len() as i64;
    if s.repeat_totals.len() > 1 {
        let n = s.repeat_totals.len() as f64;
        let m = s.repeat_totals.iter().sum::<f64>() / n;
        let v: f64 = s.repeat_totals.iter().map(|x| (x - m) * (x - m)).sum();
        s.repeat_sd = (v / (n - 1.0)).sqrt();
    }
    s
}

// ---- knowledge probe
/// "2025-03: 82350" lines → month → value ("unknown" left out)
pub fn parse_monthly(answer: &str) -> HashMap<String, f64> {
    let re = RegexBuilder::new(r"(20\d\d)-(\d\d)\s*[:=|]\s*(?:~|≈|about|approx\.?|ca\.?|environ)?\s*\$?\s*([0-9][0-9 ,.\x{00a0}\x{202f}]*)").case_insensitive(true).build().unwrap();
    let mut out = HashMap::new();
    for m in re.captures_iter(answer) {
        let num: String = m[3].trim().chars().filter(|c| !matches!(c, ' ' | '\u{a0}' | '\u{202f}' | ',')).collect();
        if let Ok(v) = num.parse::<f64>() {
            if v > 0.0 {
                out.insert(format!("{}-{}", &m[1], &m[2]), v);
            }
        }
    }
    out
}
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeMonth {
    pub month: String,
    pub truth: f64,
    pub said: f64,
    pub err_pct: f64,
    pub known: bool,
}
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Probe {
    pub months: Vec<ProbeMonth>,
    pub last_known: String,
    /// the end of that month (Unix s)
    pub frontier: i64,
}
/// last_known: the last month known (within tolerance) with at least 2 of the 3 months ending there known.
pub fn probe(said: &HashMap<String, f64>, truth: &HashMap<String, f64>, tol: f64) -> Probe {
    let mut p = Probe::default();
    let mut months: Vec<&String> = truth.keys().collect();
    months.sort();
    for m in months {
        let mut pm = ProbeMonth { month: m.clone(), truth: truth[m], said: f64::NAN, err_pct: f64::NAN, known: false };
        if let Some(&s) = said.get(m) {
            pm.said = s;
            pm.err_pct = (pm.said / pm.truth - 1.0) * 100.0;
            pm.known = pm.err_pct.abs() <= tol;
        }
        let known = pm.known;
        p.months.push(pm);
        let k = p.months.len();
        let recent = (1..=3).filter(|&j| k >= j && p.months[k - j].known).count();
        if known && recent >= 2 {
            p.last_known = m.clone();
        }
    }
    if !p.last_known.is_empty() {
        if let Ok(first) = chrono::NaiveDate::parse_from_str(&format!("{}-01", p.last_known), "%Y-%m-%d") {
            let next = first.checked_add_months(chrono::Months::new(1)).unwrap_or(first);
            p.frontier = next.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
        }
    }
    p
}
