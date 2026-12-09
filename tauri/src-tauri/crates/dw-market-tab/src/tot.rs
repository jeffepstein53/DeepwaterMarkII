//! Terms of trade bias (a widget of the Bias category, beside the monetary bias, the economic surprises, the risk regime,
//! the trend, the carry and the positioning): for the currencies only, is each one's commodity terms of trade improving or
//! worsening, against its own last years?
//!
//! INDEX of a currency with a basket, from past daily closes of continuous futures only (Yahoo Finance, "1d" / "10y"; the
//! session under way is never used):
//!   ln TOT(t) = cX × Σ wx_i ln PX_i(t) − cM × Σ wm_j ln PM_j(t)
//!   wx, wm    each commodity's share of the currency's commodity exports (imports) the basket holds, renormalised to 1
//!   cX, cM    the share of the country's TOTAL exports (imports) the basket covers. The coverage-weighted form: dividing two
//!             baskets each normalised to 100 would weigh a basket covering 8 % of the imports as much as one covering
//!             43 % of the exports. A currency with no export basket (JPY, EUR) has only the import side.
//! Calendar: the union of every leg's session days; each leg's last close is carried forward at most `carryDays` calendar
//! days; a day where a leg has no close within them is skipped. A leg's close dated after the day read is never used.
//!
//! READ at the last aligned day t (at or before the day asked):
//!   CHANGE_h  ln TOT(t) − ln TOT(t − h sessions), h in `horizons` (63 and 126: 3 and 6 months)
//!   Z_h       (CHANGE_h − mean) / sample standard deviation of the same change over the last `zYears` × 252 sessions up to
//!             t (t included); at least `zMinYears` × 252 of them, else no read
//!   Z         the mean of the Z_h (every horizon needed). Improving terms of trade = positive for the currency.
//! A pair BASE/QUOTE: Z = Z_base − Z_quote (per horizon too), a currency WITHOUT a basket counting as 0 (the row says which
//! side was read); neither with a basket: no read. A currency with a basket whose read fails fails its pairs.
//!   SCORE     round(100 × clamp(Z / zBound, ±1)), −100 … +100; BULLISH ≥ 15, BEARISH ≤ −15 (the other biases' scale)
//! Instruments other than currency pairs: "Not applicable".
//!
//! Caveats: continuous futures jump at each contract roll (seen in the changes as a move that did not happen); the
//! coal series (MTF=F) stopped in December 2025, so coal (about 20 % of Australia's commodity exports) is left out; DC=F
//! (US Class III milk) is a weak proxy for New Zealand's dairy; TTF=F starts in October 2017.
//!
//! Parameters (settings key `bias.tot.params`, defaults below): {"horizons": [63, 126], "zYears": 5, "zMinYears": 3,
//! "zBound": 2, "carryDays": 5, "baskets": {"AUD": {"cx": 0.43, "cm": 0.08, "exports": {"TIO=F": 41, …},
//! "imports": {"HO=F": 56, …}}, …}}. A missing or invalid field takes its default. "baskets" is merged into the defaults
//! currency by currency: a currency given replaces its default basket (a missing "cx" / "cm" / side keeps the default's),
//! a currency set to null is removed, an invalid one is ignored. Weights are renormalised to 1 per basket; an entry that is
//! not a ticker with a positive weight is ignored; a side with weights needs its coverage (0 < c ≤ 1).
use chrono::{DateTime, NaiveDate, Utc};
use dw_core::settings;
use dw_market::candles;
use dw_market::instruments::{self, Category, Instrument};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::OnceLock;

pub const SETTINGS_KEY: &str = "bias.tot.params";
/// A scan older than this is made again when the widget asks.
const FRESH_SECS: i64 = 6 * 3600;
const YEAR: f64 = 252.0;
/// The prices' range: ten years hold the longest z window (8 years) and the longest horizon (252 sessions).
const RANGE: &str = "10y";
/// A currency's last aligned day further than this behind its freshest leg (or the day read): a leg stopped.
const STALE_DAYS: i64 = 14;

pub const NOT_APPLICABLE: &str = "Not applicable";

// Default baskets: the main commodity exports / imports, weights in % of the commodity basket, coverage = the basket's share
// of TOTAL goods exports / imports (lead's research, 2026-12; sources: RBA / DFAT (Australia), CER (Canada), SSB (Norway),
// Stats NZ, Japan Customs, Eurostat (euro area extra-EU trade), Secex (Brazil), SARS / Stats SA via the lead's notes for
// South Africa). Coal (MTF=F) is left out: its Yahoo series stopped in Dec 2025.
type Side = &'static [(&'static str, f64)];
const DEFAULT_BASKETS: &[(&str, f64, f64, Side, Side)] = &[
    ("AUD", 0.43, 0.08,
        &[("TIO=F", 41.0), ("JKM=F", 22.0), ("GC=F", 13.0), ("ALI=F", 5.0), ("LE=F", 5.0), ("HG=F", 4.0), ("ZW=F", 4.0), ("BZ=F", 4.0), ("CT=F", 1.0), ("SB=F", 1.0)],
        &[("HO=F", 56.0), ("RB=F", 30.0), ("BZ=F", 14.0)]),
    ("CAD", 0.30, 0.05,
        &[("CL=F", 61.0), ("GC=F", 12.0), ("HO=F", 8.0), ("ALI=F", 5.0), ("KE=F", 4.0), ("NG=F", 4.0), ("HG=F", 3.0), ("LE=F", 2.0), ("HE=F", 1.0)],
        &[("BZ=F", 45.0), ("RB=F", 25.0), ("HO=F", 20.0), ("NG=F", 10.0)]),
    ("NOK", 0.63, 0.05, &[("TTF=F", 49.0), ("BZ=F", 46.0), ("ALI=F", 5.0)], &[("ZS=F", 50.0), ("ZW=F", 30.0), ("KC=F", 20.0)]),
    ("NZD", 0.37, 0.11, &[("DC=F", 80.0), ("LE=F", 15.0), ("ALI=F", 5.0)], &[("HO=F", 68.0), ("RB=F", 32.0)]),
    ("JPY", 0.0, 0.25, &[],
        &[("BZ=F", 52.0), ("JKM=F", 22.0), ("HG=F", 10.0), ("TIO=F", 6.0), ("ZC=F", 3.0), ("ZW=F", 2.0), ("LE=F", 2.0), ("HE=F", 2.0), ("ZS=F", 1.0)]),
    ("EUR", 0.0, 0.17, &[], &[("BZ=F", 61.0), ("TTF=F", 22.0), ("ALI=F", 4.0), ("HG=F", 4.0), ("ZS=F", 4.0), ("KC=F", 3.0), ("CC=F", 2.0)]),
    ("BRL", 0.50, 0.05, &[("BZ=F", 27.0), ("ZS=F", 26.0), ("TIO=F", 18.0), ("SB=F", 11.0), ("LE=F", 7.0), ("KC=F", 7.0), ("ZC=F", 4.0)], &[("HO=F", 70.0), ("BZ=F", 30.0)]),
    ("ZAR", 0.25, 0.06, &[("PL=F", 36.0), ("GC=F", 30.0), ("TIO=F", 23.0), ("PA=F", 11.0)], &[("HO=F", 60.0), ("BZ=F", 20.0), ("RB=F", 20.0)]),
];

/// The commodity a futures ticker stands for, in English (the interface translates it, context "bias").
pub fn commodity_name(ticker: &str) -> &str {
    match ticker {
        "TIO=F" => "Iron ore",
        "JKM=F" => "LNG (JKM)",
        "GC=F" => "Gold",
        "ALI=F" => "Aluminium",
        "LE=F" => "Live cattle",
        "HG=F" => "Copper",
        "ZW=F" => "Wheat",
        "KE=F" => "KC wheat",
        "BZ=F" => "Brent crude",
        "CL=F" => "WTI crude",
        "CT=F" => "Cotton",
        "SB=F" => "Sugar",
        "HO=F" => "Heating oil",
        "RB=F" => "Gasoline",
        "NG=F" => "Natural gas",
        "HE=F" => "Lean hogs",
        "TTF=F" => "Dutch gas (TTF)",
        "ZS=F" => "Soybeans",
        "KC=F" => "Coffee",
        "DC=F" => "Milk (Class III)",
        "ZC=F" => "Corn",
        "CC=F" => "Cocoa",
        "PL=F" => "Platinum",
        "PA=F" => "Palladium",
        t => t,
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Weight {
    pub ticker: String,
    /// Share of its basket, 0–1 (the basket's weights sum to 1).
    pub weight: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Basket {
    /// Share of total exports / imports the basket covers, 0–1 (0 when the side is empty).
    pub cx: f64,
    pub cm: f64,
    /// Heaviest first.
    pub exports: Vec<Weight>,
    pub imports: Vec<Weight>,
}

fn normalise(mut w: Vec<(String, f64)>) -> Vec<Weight> {
    // one entry per ticker (a ticker given twice: the weights add up)
    w.sort_by(|a, b| a.0.cmp(&b.0));
    let mut merged: Vec<(String, f64)> = vec![];
    for (t, x) in w {
        match merged.last_mut() {
            Some(last) if last.0 == t => last.1 += x,
            _ => merged.push((t, x)),
        }
    }
    let sum: f64 = merged.iter().map(|x| x.1).sum();
    if sum.is_nan() || sum <= 0.0 {
        return vec![];
    }
    let mut out: Vec<Weight> = merged.into_iter().map(|(ticker, x)| Weight { ticker, weight: x / sum }).collect();
    out.sort_by(|a, b| b.weight.total_cmp(&a.weight).then_with(|| a.ticker.cmp(&b.ticker)));
    out
}

fn valid_ticker(t: &str) -> Option<String> {
    let t = t.trim().to_uppercase();
    let ok = (1..=20).contains(&t.len()) && t.chars().all(|c| c.is_ascii_alphanumeric() || "=.^_-".contains(c));
    ok.then_some(t)
}

impl Basket {
    fn of(cx: f64, cm: f64, x: Side, m: Side) -> Basket {
        let side = |s: Side| normalise(s.iter().map(|(t, w)| (t.to_string(), *w)).collect());
        let (exports, imports) = (side(x), side(m));
        Basket { cx: if exports.is_empty() { 0.0 } else { cx }, cm: if imports.is_empty() { 0.0 } else { cm }, exports, imports }
    }
    /// One currency's basket from the settings, over its default (if any); None if invalid.
    pub fn from_json(v: &Value, def: Option<&Basket>) -> Option<Basket> {
        v.as_object()?;
        let side = |k: &str| -> Option<Vec<Weight>> {
            let o = v[k].as_object()?;
            Some(normalise(o.iter().filter_map(|(t, w)| Some((valid_ticker(t)?, w.as_f64().filter(|w| w.is_finite() && *w > 0.0)?))).collect()))
        };
        let cover = |k: &str| v[k].as_f64().filter(|c| c.is_finite() && *c > 0.0 && *c <= 1.0);
        let exports = side("exports").or_else(|| def.map(|d| d.exports.clone())).unwrap_or_default();
        let imports = side("imports").or_else(|| def.map(|d| d.imports.clone())).unwrap_or_default();
        let cx = cover("cx").or_else(|| def.map(|d| d.cx).filter(|c| *c > 0.0));
        let cm = cover("cm").or_else(|| def.map(|d| d.cm).filter(|c| *c > 0.0));
        if exports.is_empty() && imports.is_empty() {
            return None;
        }
        let cx = if exports.is_empty() { 0.0 } else { cx? };
        let cm = if imports.is_empty() { 0.0 } else { cm? };
        Some(Basket { cx, cm, exports, imports })
    }
    /// Every ticker the basket reads, once.
    pub fn tickers(&self) -> Vec<String> {
        let s: BTreeSet<String> = self.exports.iter().chain(self.imports.iter()).map(|w| w.ticker.clone()).collect();
        s.into_iter().collect()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Params {
    /// In sessions, increasing, one to four of them.
    pub horizons: Vec<usize>,
    pub z_years: f64,
    pub z_min_years: f64,
    pub z_bound: f64,
    /// Calendar days a leg's last close is carried forward.
    pub carry_days: i64,
    /// By currency code.
    pub baskets: BTreeMap<String, Basket>,
}
impl Default for Params {
    fn default() -> Self {
        let baskets = DEFAULT_BASKETS.iter().map(|(c, cx, cm, x, m)| (c.to_string(), Basket::of(*cx, *cm, x, m))).collect();
        Params { horizons: vec![63, 126], z_years: 5.0, z_min_years: 3.0, z_bound: 2.0, carry_days: 5, baskets }
    }
}
impl Params {
    /// From the settings' JSON: each field checked, the default where it is missing or wrong.
    pub fn from_json(v: &Value) -> Params {
        let d = Params::default();
        let num = |k: &str, lo: f64, hi: f64| v[k].as_f64().filter(|x| x.is_finite() && *x >= lo && *x <= hi);
        let mut horizons: Vec<usize> = v["horizons"].as_array().map(|a| a.iter().filter_map(|x| x.as_u64()).filter(|h| (1..=252).contains(h)).map(|h| h as usize).collect()).unwrap_or_default();
        horizons.sort_unstable();
        horizons.dedup();
        if horizons.is_empty() || horizons.len() > 4 {
            horizons = d.horizons.clone();
        }
        let z_years = num("zYears", 1.0, 8.0).unwrap_or(d.z_years);
        let z_min_years = num("zMinYears", 0.5, z_years).unwrap_or(d.z_min_years.min(z_years));
        let z_bound = num("zBound", 0.1, 10.0).unwrap_or(d.z_bound);
        let carry_days = num("carryDays", 0.0, 30.0).map(|x| x as i64).unwrap_or(d.carry_days);
        let mut baskets = d.baskets.clone();
        if let Some(o) = v["baskets"].as_object() {
            for (k, x) in o {
                let ccy = k.trim().to_uppercase();
                if ccy.len() != 3 || !ccy.chars().all(|c| c.is_ascii_alphabetic()) {
                    continue;
                }
                if x.is_null() {
                    baskets.remove(&ccy);
                } else if let Some(b) = Basket::from_json(x, d.baskets.get(&ccy)) {
                    baskets.insert(ccy, b);
                }
            }
        }
        Params { horizons, z_years, z_min_years, z_bound, carry_days, baskets }
    }
    pub fn z_window(&self) -> usize {
        (self.z_years * YEAR).round() as usize
    }
    pub fn z_min(&self) -> usize {
        ((self.z_min_years * YEAR).round() as usize).max(2)
    }
    /// Every ticker of every basket, once.
    pub fn tickers(&self) -> Vec<String> {
        let s: BTreeSet<String> = self.baskets.values().flat_map(|b| b.tickers()).collect();
        s.into_iter().collect()
    }
}
pub fn params() -> Params {
    Params::from_json(&settings::value(SETTINGS_KEY).unwrap_or(Value::Null))
}

// ------------------------------------------------------------------------------------------------ the calculation
/// One ticker's past closes, oldest first, one per session day.
pub type Closes = Vec<(NaiveDate, f64)>;

/// The legs on a common calendar: the union of their days up to `at`, each leg's last close carried forward at most
/// `carry_days` calendar days; a day where a leg has none within them is skipped. Only closes dated ≤ `at` are read.
pub fn align(legs: &[&[(NaiveDate, f64)]], carry_days: i64, at: NaiveDate) -> Vec<(NaiveDate, Vec<f64>)> {
    let days: BTreeSet<NaiveDate> = legs.iter().flat_map(|l| l.iter().map(|x| x.0)).filter(|d| *d <= at).collect();
    days.into_iter()
        .filter_map(|d| {
            let px: Option<Vec<f64>> = legs.iter().map(|l| {
                let i = l.partition_point(|x| x.0 <= d);
                let (ld, c) = *l.get(i.checked_sub(1)?)?;
                ((d - ld).num_days() <= carry_days && c.is_finite() && c > 0.0).then_some(c)
            }).collect();
            Some((d, px?))
        })
        .collect()
}

/// z of the last of `xs` against the last `window` of them (itself included): (z, mean, sd, n); None below `min` values
/// or without spread.
pub fn zscore(xs: &[f64], window: usize, min: usize) -> Option<(f64, f64, f64, usize)> {
    let n = xs.len().min(window);
    if n < min.max(2) {
        return None;
    }
    let w = &xs[xs.len() - n..];
    let m = w.iter().sum::<f64>() / n as f64;
    let sd = (w.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (n - 1) as f64).sqrt();
    if sd.is_nan() || sd <= 1e-12 {
        return None;
    }
    Some(((xs[xs.len() - 1] - m) / sd, m, sd, n))
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HorizonRead {
    pub days: usize,
    /// The index's change, % (exp(CHANGE_h) − 1).
    pub change_pct: f64,
    /// The export / import basket's own price change, % (its weighted log change, before the coverage); None without the side.
    pub export_pct: Option<f64>,
    pub import_pct: Option<f64>,
    pub z: f64,
    /// Mean and sample standard deviation of CHANGE_h over the z window, in log points × 100.
    pub mean: f64,
    pub sd: f64,
    /// Changes in the z window.
    pub n: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Component {
    pub ticker: String,
    /// English (translated by the interface): the commodity.
    pub name: String,
    /// "EXPORT" | "IMPORT"
    pub side: String,
    /// Within its basket, 0–1.
    pub weight: f64,
    /// The ticker's price change over each horizon, %.
    pub change_pct: Vec<f64>,
    /// What it added to CHANGE_h over each horizon, log points × 100: ± coverage × weight × its log change × 100 (the
    /// contributions add up to the index's log change × 100).
    pub contribution: Vec<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CcyRead {
    pub ccy: String,
    /// The last aligned day read and the first one of the index.
    pub as_of: Option<NaiveDate>,
    pub first: Option<NaiveDate>,
    pub sessions: usize,
    pub cx: f64,
    pub cm: f64,
    pub horizons: Vec<HorizonRead>,
    /// Mean of the horizons' z.
    pub z: f64,
    /// The currency alone on the score scale.
    pub score: i32,
    pub label: String,
    pub components: Vec<Component>,
}

/// Why a currency or a pair cannot be read.
#[derive(Clone, Debug, PartialEq)]
pub enum NoRead {
    NoBasket,
    Missing,
    TooShort,
    Stale,
    Flat,
}
impl NoRead {
    /// English, fixed (the interface translates it, context "bias").
    pub fn text(&self) -> &'static str {
        match self {
            NoRead::NoBasket => "No terms-of-trade basket for either currency.",
            NoRead::Missing => "A basket price could not be read.",
            NoRead::TooShort => "Not enough history for the z-score.",
            NoRead::Stale => "The basket's prices are not current.",
            NoRead::Flat => "The index did not move: no z-score.",
        }
    }
}

fn label(score: i32) -> &'static str {
    if score >= 15 {
        "BULLISH"
    } else if score <= -15 {
        "BEARISH"
    } else {
        "NEUTRAL"
    }
}
fn score_of(z: f64, bound: f64) -> i32 {
    (100.0 * (z / bound).clamp(-1.0, 1.0)).round() as i32
}

/// The aligned index: (day, ln TOT, Σ wx ln PX, Σ wm ln PM) and the legs' log prices by aligned day.
struct Index {
    days: Vec<NaiveDate>,
    tot: Vec<f64>,
    x: Vec<f64>,
    m: Vec<f64>,
    tickers: Vec<String>,
    logs: Vec<Vec<f64>>,
}

fn index_of(b: &Basket, prices: &HashMap<String, Closes>, carry_days: i64, at: NaiveDate) -> Result<Index, NoRead> {
    let tickers = b.tickers();
    let legs: Vec<&[(NaiveDate, f64)]> = tickers.iter().map(|t| prices.get(t).map(|c| c.as_slice()).filter(|c| !c.is_empty()).ok_or(NoRead::Missing)).collect::<Result<_, _>>()?;
    // a leg's last close known at `at`: the freshest one bounds how current the index must be
    let freshest = legs.iter().filter_map(|l| l.iter().rev().find(|x| x.0 <= at).map(|x| x.0)).max().ok_or(NoRead::TooShort)?;
    let al = align(&legs, carry_days, at);
    let pos = |t: &str| tickers.iter().position(|x| x == t).unwrap_or(0);
    let xi: Vec<(usize, f64)> = b.exports.iter().map(|w| (pos(&w.ticker), w.weight)).collect();
    let mi: Vec<(usize, f64)> = b.imports.iter().map(|w| (pos(&w.ticker), w.weight)).collect();
    let mut ix = Index { days: vec![], tot: vec![], x: vec![], m: vec![], tickers, logs: vec![] };
    for (d, px) in al {
        let lg: Vec<f64> = px.iter().map(|p| p.ln()).collect();
        let x: f64 = xi.iter().map(|(i, w)| w * lg[*i]).sum();
        let m: f64 = mi.iter().map(|(i, w)| w * lg[*i]).sum();
        ix.days.push(d);
        ix.tot.push(b.cx * x - b.cm * m);
        ix.x.push(x);
        ix.m.push(m);
        ix.logs.push(lg);
    }
    let last = *ix.days.last().ok_or(NoRead::TooShort)?;
    if (freshest - last).num_days() > STALE_DAYS || (at - last).num_days() > STALE_DAYS {
        return Err(NoRead::Stale);
    }
    Ok(ix)
}

/// One currency's terms-of-trade read at `at` (inclusive): it uses only closes dated at or before `at`.
pub fn read_currency(ccy: &str, b: &Basket, prices: &HashMap<String, Closes>, p: &Params, at: NaiveDate) -> Result<CcyRead, NoRead> {
    let ix = index_of(b, prices, p.carry_days, at)?;
    let n = ix.tot.len();
    let longest = *p.horizons.last().unwrap_or(&1);
    if n <= longest {
        return Err(NoRead::TooShort);
    }
    let pct = |l: f64| (l.exp() - 1.0) * 100.0;
    let mut horizons = vec![];
    for &h in &p.horizons {
        let changes: Vec<f64> = (h..n).map(|i| ix.tot[i] - ix.tot[i - h]).collect();
        let Some((z, mean, sd, k)) = zscore(&changes, p.z_window(), p.z_min()) else {
            return Err(if changes.len() < p.z_min() { NoRead::TooShort } else { NoRead::Flat });
        };
        let last = n - 1;
        horizons.push(HorizonRead {
            days: h,
            change_pct: pct(ix.tot[last] - ix.tot[last - h]),
            export_pct: (!b.exports.is_empty()).then(|| pct(ix.x[last] - ix.x[last - h])),
            import_pct: (!b.imports.is_empty()).then(|| pct(ix.m[last] - ix.m[last - h])),
            z,
            mean: mean * 100.0,
            sd: sd * 100.0,
            n: k,
        });
    }
    let z = horizons.iter().map(|x| x.z).sum::<f64>() / horizons.len() as f64;
    let score = score_of(z, p.z_bound);
    let last = n - 1;
    let comp = |w: &Weight, side: &str, c: f64, sign: f64| {
        let i = ix.tickers.iter().position(|t| *t == w.ticker).unwrap_or(0);
        let d: Vec<f64> = p.horizons.iter().map(|&h| ix.logs[last][i] - ix.logs[last - h][i]).collect();
        Component {
            ticker: w.ticker.clone(),
            name: commodity_name(&w.ticker).to_string(),
            side: side.into(),
            weight: w.weight,
            change_pct: d.iter().map(|x| pct(*x)).collect(),
            contribution: d.iter().map(|x| sign * c * w.weight * x * 100.0).collect(),
        }
    };
    let components = b.exports.iter().map(|w| comp(w, "EXPORT", b.cx, 1.0)).chain(b.imports.iter().map(|w| comp(w, "IMPORT", b.cm, -1.0))).collect();
    Ok(CcyRead {
        ccy: ccy.into(),
        as_of: ix.days.last().copied(),
        first: ix.days.first().copied(),
        sessions: n,
        cx: b.cx,
        cm: b.cm,
        horizons,
        z,
        score,
        label: label(score).into(),
        components,
    })
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairHorizon {
    pub days: usize,
    /// Z_h of the base − Z_h of the quote (0 for a currency without a basket).
    pub z: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairRead {
    /// The older of the two sides' last day.
    pub as_of: Option<NaiveDate>,
    /// "BOTH" | "BASE" | "QUOTE": the side(s) with a basket.
    pub sides: String,
    pub base: Option<CcyRead>,
    pub quote: Option<CcyRead>,
    pub horizons: Vec<PairHorizon>,
    pub z: f64,
    pub score: i32,
    pub label: String,
}

/// A pair from its two currencies' reads: None = the currency has no basket (it counts as 0).
pub fn read_pair(base: Option<&Result<CcyRead, NoRead>>, quote: Option<&Result<CcyRead, NoRead>>, p: &Params) -> Result<PairRead, NoRead> {
    let side = |x: Option<&Result<CcyRead, NoRead>>| -> Result<Option<CcyRead>, NoRead> {
        match x {
            None => Ok(None),
            Some(Ok(r)) => Ok(Some(r.clone())),
            Some(Err(e)) => Err(e.clone()),
        }
    };
    let (b, q) = (side(base)?, side(quote)?);
    let sides = match (&b, &q) {
        (Some(_), Some(_)) => "BOTH",
        (Some(_), None) => "BASE",
        (None, Some(_)) => "QUOTE",
        (None, None) => return Err(NoRead::NoBasket),
    };
    let zh = |r: &Option<CcyRead>, i: usize| r.as_ref().and_then(|r| r.horizons.get(i)).map(|h| h.z).unwrap_or(0.0);
    let horizons: Vec<PairHorizon> = p.horizons.iter().enumerate().map(|(i, &days)| PairHorizon { days, z: zh(&b, i) - zh(&q, i) }).collect();
    let z = b.as_ref().map(|r| r.z).unwrap_or(0.0) - q.as_ref().map(|r| r.z).unwrap_or(0.0);
    let score = score_of(z, p.z_bound);
    let as_of = [&b, &q].iter().filter_map(|r| r.as_ref().and_then(|r| r.as_of)).min();
    Ok(PairRead { as_of, sides: sides.into(), base: b, quote: q, horizons, z, score, label: label(score).into() })
}

// ------------------------------------------------------------------------------------------------ the scan
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TotRow {
    pub symbol: String,
    pub name: String,
    /// "Forex", "Indices", "Commodities", "Stocks", "Crypto", "Bonds"
    pub category: String,
    pub group: String,
    /// A pair's currencies ("" otherwise) and whether each has a basket.
    pub base: String,
    pub quote: String,
    pub base_basket: bool,
    pub quote_basket: bool,
    pub read: Option<PairRead>,
    /// English, fixed; the interface translates it (context "bias").
    pub error: String,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CcyEntry {
    pub ccy: String,
    pub read: Option<CcyRead>,
    pub error: String,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tot {
    pub params: Option<Params>,
    /// In catalogue order; pairs not read yet have neither read nor error.
    pub rows: Vec<TotRow>,
    /// The currencies with a basket, by code.
    pub currencies: Vec<CcyEntry>,
    /// Steps left (a step per futures ticker, and the final reading) and in all.
    pub pending: usize,
    pub total: usize,
    /// The tickers whose closes could not be read.
    pub failed: Vec<String>,
    pub updated: Option<DateTime<Utc>>,
}

#[derive(Default)]
struct Scan {
    tot: Tot,
    gen: u64,
    started: Option<DateTime<Utc>>,
}
fn scan() -> &'static Mutex<Scan> {
    static S: OnceLock<Mutex<Scan>> = OnceLock::new();
    S.get_or_init(Default::default)
}

fn row_of(ins: &Instrument, p: &Params) -> TotRow {
    let fx = ins.category == Category::Forex;
    TotRow {
        symbol: ins.symbol.into(),
        name: ins.name.into(),
        category: ins.category.name().into(),
        group: ins.group.into(),
        base: ins.base.into(),
        quote: ins.quote.into(),
        base_basket: fx && p.baskets.contains_key(ins.base),
        quote_basket: fx && p.baskets.contains_key(ins.quote),
        read: None,
        error: if fx { String::new() } else { NOT_APPLICABLE.into() },
    }
}

/// Every currency's read and every instrument's row from the tickers' closes, at `at` (inclusive).
pub fn compute(list: &[Instrument], prices: &HashMap<String, Closes>, p: &Params, at: NaiveDate) -> (Vec<CcyEntry>, Vec<TotRow>) {
    let reads: BTreeMap<&String, Result<CcyRead, NoRead>> = p.baskets.iter().map(|(c, b)| (c, read_currency(c, b, prices, p, at))).collect();
    let currencies = reads.iter().map(|(c, r)| CcyEntry { ccy: c.to_string(), read: r.as_ref().ok().cloned(), error: r.as_ref().err().map(|e| e.text().into()).unwrap_or_default() }).collect();
    let rows = list.iter().map(|ins| {
        let mut row = row_of(ins, p);
        if ins.category == Category::Forex {
            match read_pair(reads.get(&ins.base.to_string()), reads.get(&ins.quote.to_string()), p) {
                Ok(r) => row.read = Some(r),
                Err(e) => row.error = e.text().into(),
            }
        }
        row
    }).collect();
    (currencies, rows)
}

fn emit(done: bool) {
    dw_core::events::emit("bias.tot", json!({ "done": done }));
}

/// The rows now; a new scan starts when the last one is older than 6 hours, the parameters changed, or `force`.
pub fn state(force: bool) -> Tot {
    let p = params();
    let now = Utc::now();
    let start = {
        let s = scan().lock();
        let running = s.tot.pending > 0;
        let stale = s.started.map(|t| (now - t).num_seconds() > FRESH_SECS).unwrap_or(true);
        let changed = s.tot.params.as_ref() != Some(&p);
        !running && (force || stale || changed)
    };
    if start {
        start_scan(p);
    }
    scan().lock().tot.clone()
}

fn start_scan(p: Params) {
    let list = instruments::instruments();
    let tickers = p.tickers();
    let gen = {
        let mut s = scan().lock();
        s.gen += 1;
        s.started = Some(Utc::now());
        // the last rows stay shown until the new read arrives
        if s.tot.rows.len() != list.len() || s.tot.params.as_ref() != Some(&p) {
            s.tot.rows = list.iter().map(|i| row_of(i, &p)).collect();
            s.tot.currencies = p.baskets.keys().map(|c| CcyEntry { ccy: c.clone(), ..Default::default() }).collect();
        }
        s.tot.params = Some(p.clone());
        s.tot.total = tickers.len() + 1;
        s.tot.pending = tickers.len() + 1;
        s.gen
    };
    emit(false);
    tokio::spawn(async move {
        // each ticker once, however many currencies read it
        let futs = tickers.iter().map(|t| async move {
            let ser = candles::candles(t, "1d", RANGE, None).await;
            let closes = if ser.ok() { candles::past_closes(&ser.bars, &ser.timezone, candles::exchange_today(&ser.timezone, Utc::now())) } else { vec![] };
            if closes.is_empty() {
                log::warn!("bias.tot: no daily closes for {t}: {}", ser.error);
            }
            let mut s = scan().lock();
            if s.gen == gen {
                s.tot.pending = s.tot.pending.saturating_sub(1).max(1);
                drop(s);
                emit(false);
            }
            (t.clone(), closes)
        });
        let prices: HashMap<String, Closes> = futures::future::join_all(futs).await.into_iter().filter(|(_, c)| !c.is_empty()).collect();
        let failed: Vec<String> = tickers.iter().filter(|t| !prices.contains_key(*t)).cloned().collect();
        let pp = p.clone();
        let res = tokio::task::spawn_blocking(move || compute(list, &prices, &pp, Utc::now().date_naive())).await;
        let mut s = scan().lock();
        if s.gen != gen {
            return;
        }
        match res {
            Ok((currencies, rows)) => {
                s.tot.currencies = currencies;
                s.tot.rows = rows;
            }
            Err(e) => log::warn!("bias.tot: the reading failed: {e}"),
        }
        s.tot.failed = failed;
        s.tot.pending = 0;
        s.tot.updated = Some(Utc::now());
        drop(s);
        emit(true);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    fn d(i: i64) -> NaiveDate {
        NaiveDate::from_ymd_opt(2015, 1, 1).unwrap() + Duration::days(i)
    }
    /// Weekday closes from day 0 to day `days`, price f(i) on calendar day i.
    fn weekdays(days: i64, f: impl Fn(i64) -> f64) -> Closes {
        (0..=days).filter(|i| !matches!(chrono::Datelike::weekday(&d(*i)), chrono::Weekday::Sat | chrono::Weekday::Sun)).map(|i| (d(i), f(i))).collect()
    }
    fn small(horizons: &[usize], z_sessions: f64, min: f64) -> Params {
        Params { horizons: horizons.to_vec(), z_years: z_sessions / YEAR, z_min_years: min / YEAR, z_bound: 2.0, carry_days: 5, baskets: BTreeMap::new() }
    }
    fn basket(cx: f64, cm: f64, x: Side, m: Side) -> Basket {
        Basket::of(cx, cm, x, m)
    }
    /// A wavy path so every change has a spread.
    fn wave(a: f64, f: f64, ph: f64) -> impl Fn(i64) -> f64 {
        move |i| 100.0 * (a * (i as f64 * f + ph).sin() + 0.0004 * i as f64).exp()
    }

    #[test]
    fn hand_computed_index_change_and_z() {
        // two exports A 0.75 / B 0.25 covering 50 %, one import C covering 20 %, consecutive days, h = 2, z over 5 changes
        let a = [100.0, 102.0, 101.0, 105.0, 104.0, 108.0, 110.0, 107.0];
        let b = [50.0, 49.0, 51.0, 50.0, 52.0, 53.0, 51.0, 54.0];
        let c = [80.0, 81.0, 79.0, 82.0, 80.0, 78.0, 83.0, 84.0];
        let ser = |v: &[f64]| -> Closes { v.iter().enumerate().map(|(i, x)| (d(i as i64), *x)).collect() };
        let prices: HashMap<String, Closes> = [("A", ser(&a)), ("B", ser(&b)), ("C", ser(&c))].into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        let bk = basket(0.5, 0.2, &[("A", 3.0), ("B", 1.0)], &[("C", 1.0)]);
        assert_eq!(bk.exports[0], Weight { ticker: "A".into(), weight: 0.75 });
        let p = small(&[2], 5.0, 3.0);
        let r = read_currency("XXX", &bk, &prices, &p, d(7)).unwrap();
        let l: Vec<f64> = (0..8).map(|i| 0.5 * (0.75 * a[i].ln() + 0.25 * b[i].ln()) - 0.2 * c[i].ln()).collect();
        let ch: Vec<f64> = (2..8).map(|i| l[i] - l[i - 2]).collect();
        let w = &ch[1..];
        let m = w.iter().sum::<f64>() / 5.0;
        let sd = (w.iter().map(|x| (x - m).powi(2)).sum::<f64>() / 4.0).sqrt();
        let h = &r.horizons[0];
        assert!((h.change_pct - (ch[5].exp() - 1.0) * 100.0).abs() < 1e-10);
        assert!((h.z - (ch[5] - m) / sd).abs() < 1e-10);
        assert!((h.mean - m * 100.0).abs() < 1e-10 && (h.sd - sd * 100.0).abs() < 1e-10 && h.n == 5);
        let xch = 0.75 * (a[7] / a[5]).ln() + 0.25 * (b[7] / b[5]).ln();
        assert!((h.export_pct.unwrap() - (xch.exp() - 1.0) * 100.0).abs() < 1e-10);
        assert!((h.import_pct.unwrap() - (c[7] / c[5] - 1.0) * 100.0).abs() < 1e-10);
        // the contributions add up to the index's log change
        let sum: f64 = r.components.iter().map(|c| c.contribution[0]).sum();
        assert!((sum - ch[5] * 100.0).abs() < 1e-10);
        let cc = r.components.iter().find(|x| x.ticker == "C").unwrap();
        assert_eq!(cc.side, "IMPORT");
        assert!((cc.contribution[0] + 0.2 * (c[7] / c[5]).ln() * 100.0).abs() < 1e-10);
        assert_eq!((r.z, r.score), (h.z, score_of(h.z, 2.0)));
        assert_eq!((r.as_of, r.first, r.sessions), (Some(d(7)), Some(d(0)), 8));
    }

    #[test]
    fn coverage_weighs_each_side() {
        // exports up 10 %, imports up 10 %: with cX 0.4 and cM 0.1 the index rises by 0.3 × ln 1.1
        let x = |i: i64| if i < 10 { 100.0 } else { 110.0 };
        let prices: HashMap<String, Closes> = [("X".to_string(), (0..20).map(|i| (d(i), x(i))).collect()), ("M".to_string(), (0..20).map(|i| (d(i), x(i))).collect())].into_iter().collect();
        let ix = index_of(&basket(0.4, 0.1, &[("X", 1.0)], &[("M", 1.0)]), &prices, 5, d(19)).unwrap();
        assert!((ix.tot[19] - ix.tot[0] - 0.3 * 1.1f64.ln()).abs() < 1e-12);
        // an import-only basket (JPY, EUR): a rise of the imports lowers it
        let ix = index_of(&basket(0.0, 0.25, &[], &[("M", 1.0)]), &prices, 5, d(19)).unwrap();
        assert!((ix.tot[19] - ix.tot[0] + 0.25 * 1.1f64.ln()).abs() < 1e-12);
    }

    #[test]
    fn calendar_carries_forward_five_days_at_most() {
        let a: Closes = (0..20).map(|i| (d(i), 10.0 + i as f64)).collect();
        // b misses days 3–6 (4 days: carried) and 10–16 (day 9's close is 6 days old on day 15)
        let b: Closes = (0..20).filter(|i| !(3..=6).contains(i) && !(10..=16).contains(i)).map(|i| (d(i), 100.0 + i as f64)).collect();
        let al = align(&[&a, &b], 5, d(19));
        let days: Vec<i64> = al.iter().map(|x| (x.0 - d(0)).num_days()).collect();
        assert_eq!(days, vec![0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 17, 18, 19]);
        assert_eq!(al[4].1, vec![14.0, 102.0], "day 4 reads b's close of day 2");
        assert_eq!(al[14].1, vec![24.0, 109.0], "day 14: day 9's close, 5 days old");
        // a day only one leg traded still counts (the union), nothing after `at` is read
        let al = align(&[&a, &b], 5, d(8));
        assert_eq!(al.last().unwrap().0, d(8));
        assert_eq!(align(&[&a, &b], 0, d(19)).len(), 20 - 4 - 7);
    }

    #[test]
    fn nothing_after_the_day_read_is_used() {
        let p = Params { horizons: vec![63, 126], baskets: BTreeMap::new(), ..Params::default() };
        let bk = basket(0.43, 0.08, &[("A", 60.0), ("B", 40.0)], &[("C", 1.0)]);
        let mk = |n| -> HashMap<String, Closes> {
            [("A", weekdays(n, wave(0.2, 0.011, 0.0))), ("B", weekdays(n, wave(0.15, 0.023, 1.0))), ("C", weekdays(n, wave(0.25, 0.007, 2.0)))]
                .into_iter().map(|(k, v)| (k.to_string(), v)).collect()
        };
        let full = mk(3000);
        let at = d(2600);
        let before = read_currency("AUD", &bk, &full, &p, at).unwrap();
        assert_eq!(before.as_of, Some(at - Duration::days(if chrono::Datelike::weekday(&at) == chrono::Weekday::Sun { 2 } else if chrono::Datelike::weekday(&at) == chrono::Weekday::Sat { 1 } else { 0 })));
        // the data after `at` altered wildly (and extra closes on new days, one on a weekend): the read at `at` is the same
        let mut other = full.clone();
        for (t, c) in other.iter_mut() {
            for x in c.iter_mut().filter(|x| x.0 > at) {
                x.1 *= if t == "A" { 3.0 } else { 0.2 };
            }
        }
        other.get_mut("B").unwrap().push((d(3001), 1e6));
        assert_eq!(read_currency("AUD", &bk, &other, &p, at).unwrap(), before);
        // the same read as from the series cut at `at`
        let cut: HashMap<String, Closes> = full.iter().map(|(k, v)| (k.clone(), v.iter().copied().filter(|x| x.0 <= at).collect())).collect();
        assert_eq!(read_currency("AUD", &bk, &cut, &p, at).unwrap(), before);
        // and a later read differs
        assert_ne!(read_currency("AUD", &bk, &full, &p, d(2900)).unwrap(), before);
        // a pair at `at` likewise
        let rb = Ok(before.clone());
        let ro = Ok(read_currency("AUD", &bk, &other, &p, at).unwrap());
        assert_eq!(read_pair(Some(&rb), None, &p), read_pair(Some(&ro), None, &p));
    }

    #[test]
    fn z_needs_enough_history_and_a_spread() {
        let p = Params { horizons: vec![63, 126], baskets: BTreeMap::new(), ..Params::default() };
        let bk = basket(0.5, 0.0, &[("A", 1.0)], &[]);
        // 3 years of weekdays minus a little: fewer than 756 six-month changes
        let short: HashMap<String, Closes> = [("A".to_string(), weekdays(1150, wave(0.2, 0.01, 0.0)))].into_iter().collect();
        assert_eq!(read_currency("X", &bk, &short, &p, d(1150)), Err(NoRead::TooShort));
        let long: HashMap<String, Closes> = [("A".to_string(), weekdays(2400, wave(0.2, 0.01, 0.0)))].into_iter().collect();
        let r = read_currency("X", &bk, &long, &p, d(2400)).unwrap();
        assert!(r.horizons.iter().all(|h| h.n == 1260));
        assert!(r.horizons[1].import_pct.is_none() && r.horizons[1].export_pct.is_some());
        let flat: HashMap<String, Closes> = [("A".to_string(), weekdays(2400, |_| 50.0))].into_iter().collect();
        assert_eq!(read_currency("X", &bk, &flat, &p, d(2400)), Err(NoRead::Flat));
        assert_eq!(read_currency("X", &bk, &HashMap::new(), &p, d(2400)), Err(NoRead::Missing));
    }

    #[test]
    fn a_stopped_leg_makes_the_index_stale() {
        let p = small(&[2], 5.0, 3.0);
        let a: Closes = (0..60).map(|i| (d(i), 100.0 + (i % 7) as f64)).collect();
        let b: Closes = (0..40).map(|i| (d(i), 50.0 + (i % 5) as f64)).collect();
        let prices: HashMap<String, Closes> = [("A".to_string(), a), ("B".to_string(), b)].into_iter().collect();
        let bk = basket(0.5, 0.1, &[("A", 1.0)], &[("B", 1.0)]);
        assert_eq!(read_currency("X", &bk, &prices, &p, d(59)), Err(NoRead::Stale));
        // read before it stopped: fine; read long after the last close of both: stale too
        assert!(read_currency("X", &bk, &prices, &p, d(45)).is_ok());
        assert_eq!(read_currency("X", &bk, &prices, &p, d(90)), Err(NoRead::Stale));
    }

    fn cread(z: &[f64]) -> CcyRead {
        let zm = z.iter().sum::<f64>() / z.len() as f64;
        CcyRead { horizons: z.iter().map(|z| HorizonRead { z: *z, ..Default::default() }).collect(), z: zm, as_of: Some(d(z.len() as i64)), ..Default::default() }
    }

    #[test]
    fn pairs_are_base_minus_quote() {
        let p = small(&[63, 126], 1260.0, 756.0);
        let aud = Ok(cread(&[1.0, 0.6]));
        let jpy = Ok(cread(&[-0.5, -0.9]));
        let r = read_pair(Some(&aud), Some(&jpy), &p).unwrap();
        assert_eq!(r.sides, "BOTH");
        assert!((r.z - (0.8 + 0.7)).abs() < 1e-12);
        assert!((r.horizons[0].z - 1.5).abs() < 1e-12 && (r.horizons[1].z - 1.5).abs() < 1e-12);
        assert_eq!((r.score, r.label.as_str()), (75, "BULLISH"));
        // a currency without a basket counts as 0
        let r = read_pair(None, Some(&jpy), &p).unwrap();
        assert_eq!((r.sides.as_str(), r.score, r.label.as_str()), ("QUOTE", 35, "BULLISH"));
        let r = read_pair(Some(&jpy), None, &p).unwrap();
        assert_eq!((r.sides.as_str(), r.score, r.label.as_str()), ("BASE", -35, "BEARISH"));
        // the score is capped at ±100, small z is neutral
        let big = Ok(cread(&[3.0, 2.0]));
        assert_eq!(read_pair(Some(&big), Some(&jpy), &p).unwrap().score, 100);
        let tiny = Ok(cread(&[0.2, 0.1]));
        assert_eq!(read_pair(Some(&tiny), None, &p).unwrap().label, "NEUTRAL");
        // neither has a basket; a side with a basket that failed fails the pair
        assert_eq!(read_pair(None, None, &p), Err(NoRead::NoBasket));
        assert_eq!(read_pair(Some(&aud), Some(&Err(NoRead::Stale)), &p), Err(NoRead::Stale));
    }

    #[test]
    fn rows_cover_the_catalogue() {
        let p = Params { horizons: vec![2], z_years: 5.0 / YEAR, z_min_years: 3.0 / YEAR, ..Params::default() };
        // every ticker on a wave for 60 days
        let prices: HashMap<String, Closes> = p.tickers().iter().enumerate().map(|(k, t)| (t.clone(), (0..60).map(|i| (d(i), wave(0.1, 0.3, k as f64)(i))).collect())).collect();
        let (ccys, rows) = compute(instruments::instruments(), &prices, &p, d(59));
        assert_eq!(ccys.len(), 8);
        assert!(ccys.iter().all(|c| c.read.is_some()), "{ccys:?}");
        let get = |s: &str| rows.iter().find(|r| r.symbol == s).unwrap();
        assert_eq!(get("AUDJPY").read.as_ref().unwrap().sides, "BOTH");
        assert_eq!(get("USDJPY").read.as_ref().unwrap().sides, "QUOTE");
        assert_eq!(get("EURUSD").read.as_ref().unwrap().sides, "BASE");
        assert_eq!(get("USDCHF").error, "No terms-of-trade basket for either currency.");
        assert!(rows.iter().filter(|r| r.category != "Forex").all(|r| r.error == NOT_APPLICABLE && r.read.is_none()));
        let aud = ccys.iter().find(|c| c.ccy == "AUD").unwrap().read.clone().unwrap();
        let jpy = ccys.iter().find(|c| c.ccy == "JPY").unwrap().read.clone().unwrap();
        assert!((get("AUDJPY").read.as_ref().unwrap().z - (aud.z - jpy.z)).abs() < 1e-12);
        // a missing ticker fails the currencies that read it, and their pairs
        let mut less = prices.clone();
        less.remove("DC=F");
        let (ccys, rows) = compute(instruments::instruments(), &less, &p, d(59));
        assert_eq!(ccys.iter().find(|c| c.ccy == "NZD").unwrap().error, "A basket price could not be read.");
        assert_eq!(rows.iter().find(|r| r.symbol == "NZDUSD").unwrap().error, "A basket price could not be read.");
        assert!(rows.iter().find(|r| r.symbol == "AUDUSD").unwrap().read.is_some());
    }

    #[test]
    fn default_baskets() {
        let p = Params::default();
        assert_eq!(p.baskets.len(), 8);
        for (c, b) in &p.baskets {
            for s in [&b.exports, &b.imports] {
                if !s.is_empty() {
                    assert!((s.iter().map(|w| w.weight).sum::<f64>() - 1.0).abs() < 1e-12, "{c}");
                }
            }
        }
        let aud = &p.baskets["AUD"];
        assert_eq!((aud.cx, aud.cm, aud.exports[0].ticker.as_str()), (0.43, 0.08, "TIO=F"));
        assert!((aud.exports[0].weight - 0.41).abs() < 1e-12);
        assert_eq!((p.baskets["JPY"].cx, p.baskets["JPY"].exports.len()), (0.0, 0));
        assert_eq!(p.tickers().len(), 24);
        assert!(!p.tickers().contains(&"MTF=F".to_string()));
        assert_eq!((p.z_window(), p.z_min()), (1260, 756));
    }

    #[test]
    fn parameters_from_the_settings() {
        assert_eq!(Params::from_json(&Value::Null), Params::default());
        let q = Params::from_json(&json!({ "horizons": [126, 21, 126, 0, 999, "x"], "zYears": 3, "zMinYears": 4, "zBound": 1.5, "carryDays": 3 }));
        assert_eq!((q.horizons.clone(), q.z_years, q.z_min_years, q.z_bound, q.carry_days), (vec![21, 126], 3.0, 3.0, 1.5, 3));
        let q = Params::from_json(&json!({ "horizons": [], "zYears": 20, "zBound": 0, "carryDays": -1 }));
        assert_eq!(q, Params::default());
        // baskets: merged by currency
        let q = Params::from_json(&json!({ "baskets": {
            "nzd": { "exports": { "dc=f": 3, "LE=F": 1, "bad ticker": 5, "GC=F": -2 } },
            "CHF": { "cx": 0.1, "exports": { "GC=F": 1 } },
            "EUR": null,
            "SEK": { "exports": { "ZW=F": 1 } },
            "CAD": { "cx": 2, "exports": { "CL=F": 1 } },
            "TOOLONG": { "cx": 0.5, "exports": { "GC=F": 1 } },
        } }));
        let nzd = &q.baskets["NZD"];
        assert_eq!(nzd.exports, vec![Weight { ticker: "DC=F".into(), weight: 0.75 }, Weight { ticker: "LE=F".into(), weight: 0.25 }]);
        assert_eq!((nzd.cx, nzd.cm), (0.37, 0.11), "coverage and imports kept from the default");
        assert_eq!(nzd.imports, Params::default().baskets["NZD"].imports);
        assert_eq!(q.baskets["CHF"], Basket { cx: 0.1, cm: 0.0, exports: vec![Weight { ticker: "GC=F".into(), weight: 1.0 }], imports: vec![] });
        assert!(!q.baskets.contains_key("EUR"));
        assert!(!q.baskets.contains_key("SEK"), "a new currency's side needs its coverage");
        // an invalid coverage on a known currency: the default's coverage is kept with the new weights
        assert_eq!(q.baskets["CAD"].cx, 0.30);
        assert_eq!(q.baskets["CAD"].exports.len(), 1);
        assert_eq!(q.baskets.len(), 8);
    }
}
