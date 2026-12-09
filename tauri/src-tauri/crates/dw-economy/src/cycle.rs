//! Economic cycle bias (a widget of the Bias category, beside the economic surprises: those measure the gap to the
//! consensus, this one the state and direction of the cycle): where each economy stands — recovery, overheating,
//! stagflation or slowdown — and what that favours for each instrument.
//!
//! ZONES: us, ez (euro area), gb, jp, ca, au, nz, ch, cn (the Economy store's monthly series, `raw_series`).
//!   GROWTH     the OECD's business confidence (Ind::BusinessConf, amplitude adjusted, centred on 100). No free PMI
//!              history exists; for the US and China the OECD builds this series from the PMI. Read against 100.
//!   INFLATION  core inflation y/y (Ind::CoreInflation); a zone without it (China) reads headline inflation
//!              (Ind::Inflation), and its zone says so ("headline").
//! KNOWN FROM (no lookahead): a store point is dated the 1st of the month it is FOR. A monthly value of month M counts
//!   from the 1st of M+1 + `bciLagDays` (business confidence) or + `inflLagDays` (inflation). A quarterly point (dated the
//!   1st of its quarter's first month, e.g. New Zealand's core inflation) is FOR the quarter's last month. A read at day t
//!   uses only the values known by t.
//! AXES, each in −1 … +1, at day t, from L = the latest value known and R = the latest value known whose month is at
//!   least 3 months before L's (Δ3m = L − R; for a quarterly series, the previous quarter's):
//!   G = (gLevelWeight × clamp((L − 100) / gLevelScale, ±1) + gMomWeight × clamp(Δ3m / gMomScale, ±1)) / (the weights)
//!   I = (iLevelWeight × clamp((L − target) / iLevelScale, ±1) + iMomWeight × clamp(Δ3m / iMomScale, ±1)) / (the weights)
//!   target = the zone's inflation target (`targets`). Without a Δ3m, the level part alone.
//! QUADRANT: G ≥ 0 & I < 0 RECOVERY; G ≥ 0 & I ≥ 0 OVERHEATING; G < 0 & I ≥ 0 STAGFLATION; G < 0 & I < 0 SLOWDOWN.
//!   STRENGTH k = min(1, min(|G|, |I|) / `edge`): near a border of the map, a weak bias.
//!   A zone whose latest known growth or inflation is for a month more than `staleMonths` before t's is still classified,
//!   flagged STALE.
//! GLOBAL CYCLE (commodities, gold, crypto): G and I = the average of the zones' weighted by `globalWeights` (us 0.4,
//!   ez 0.3, cn 0.3), renormalised over the zones read; then the same quadrant and strength.
//! SCORE of an instrument = round(table[class][quadrant] × k), −100 … +100; BULLISH ≥ 15, BEARISH ≤ −15.
//!   A pair BASE/QUOTE = round((s_base − s_quote) / 2), s_ccy = table.fx[quadrant of the currency's zone] × k_zone: both
//!   currencies need a zone (EUR ez, USD us, GBP gb, JPY jp, CAD ca, AUD au, NZD nz, CHF ch, CNH cn), else "Not available".
//!   DXY = s_USD. Indices: SPX NDX NASDAQ DOW RUT → us; DAX CAC STOXX50 IBEX FTSEMIB AEX → ez; FTSE gb; SMI ch; NIKKEI jp;
//!   TSX ca; ASX200 au; HSI SSEC cn (equity); VIX "Not applicable"; BOVESPA KOSPI SENSEX "Not available". The US stocks:
//!   us equity. The US yields: us bonds, in the long-bond sense (+ = favours holding the bond, against a rise of the
//!   yield shown). Gold: gold, global. The other commodities (silver included): commodities, global. Crypto: global.
//! TABLE (defaults; classes fx equity bonds commodities gold crypto; recovery / overheating / stagflation / slowdown):
//!   fx +50 +30 −30 −50 · equity +70 +20 −60 −20 · bonds 0 −60 −30 +70 · commodities +30 +70 +20 −60 ·
//!   gold −20 +20 +60 +30 · crypto +40 +20 −50 −20.
//!
//! Parameters (settings key `bias.cycle.params`, defaults below): {"bciLagDays": 20, "inflLagDays": 20, "staleMonths": 4,
//! "gLevelWeight": 0.5, "gMomWeight": 0.5, "gLevelScale": 1, "gMomScale": 0.5, "iLevelWeight": 0.5, "iMomWeight": 0.5,
//! "iLevelScale": 1, "iMomScale": 0.3, "edge": 0.25, "targets": {"us": 2, "ez": 2, "gb": 2, "jp": 2, "ca": 2, "au": 2.5,
//! "nz": 2, "ch": 1, "cn": 2}, "globalWeights": {"us": 0.4, "ez": 0.3, "cn": 0.3}, "table": {"fx": {"recovery": 50,
//! "overheating": 30, "stagflation": -30, "slowdown": -50}, …}}. A missing or invalid field (or cell) takes its default.
use crate::carry::{monthly_known, Known};
use crate::store::{self, Ind, Point};
use crate::util::add_months;
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use dw_core::settings;
use dw_market::instruments::{self, Category, Instrument};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::OnceLock;

pub const SETTINGS_KEY: &str = "bias.cycle.params";
/// A complete read is made again after 6 hours; one made while data were missing, after 5 minutes.
const FRESH_SECS: i64 = 6 * 3600;
const RETRY_SECS: i64 = 5 * 60;

/// The zones: store iso2, English name, currency.
pub const ZONES: [(&str, &str, &str); 9] = [
    ("us", "United States", "USD"),
    ("ez", "Euro area", "EUR"),
    ("gb", "United Kingdom", "GBP"),
    ("jp", "Japan", "JPY"),
    ("ca", "Canada", "CAD"),
    ("au", "Australia", "AUD"),
    ("nz", "New Zealand", "NZD"),
    ("ch", "Switzerland", "CHF"),
    ("cn", "China", "CNY"),
];
pub const CLASSES: [&str; 6] = ["fx", "equity", "bonds", "commodities", "gold", "crypto"];

// ------------------------------------------------------------------------------------------------ parameters
/// One row of the mapping table: the score of a class in each quadrant, −100 … +100.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Cells {
    pub recovery: i32,
    pub overheating: i32,
    pub stagflation: i32,
    pub slowdown: i32,
}
impl Cells {
    pub fn get(&self, q: Quadrant) -> i32 {
        match q {
            Quadrant::Recovery => self.recovery,
            Quadrant::Overheating => self.overheating,
            Quadrant::Stagflation => self.stagflation,
            Quadrant::Slowdown => self.slowdown,
        }
    }
}
const fn c(recovery: i32, overheating: i32, stagflation: i32, slowdown: i32) -> Cells {
    Cells { recovery, overheating, stagflation, slowdown }
}
fn default_cells(class: &str) -> Cells {
    match class {
        "fx" => c(50, 30, -30, -50),
        "equity" => c(70, 20, -60, -20),
        "bonds" => c(0, -60, -30, 70),
        "commodities" => c(30, 70, 20, -60),
        "gold" => c(-20, 20, 60, 30),
        "crypto" => c(40, 20, -50, -20),
        _ => c(0, 0, 0, 0),
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Params {
    pub bci_lag_days: i64,
    pub infl_lag_days: i64,
    pub stale_months: u32,
    pub g_level_weight: f64,
    pub g_mom_weight: f64,
    pub g_level_scale: f64,
    pub g_mom_scale: f64,
    pub i_level_weight: f64,
    pub i_mom_weight: f64,
    pub i_level_scale: f64,
    pub i_mom_scale: f64,
    pub edge: f64,
    /// Inflation target per zone (iso2), %.
    pub targets: BTreeMap<String, f64>,
    /// Weight of each zone in the global cycle (iso2; the zones not named weigh 0).
    pub global_weights: BTreeMap<String, f64>,
    /// Class → its four cells.
    pub table: BTreeMap<String, Cells>,
}
fn default_target(iso2: &str) -> f64 {
    match iso2 {
        "au" => 2.5,
        "ch" => 1.0,
        _ => 2.0,
    }
}
impl Default for Params {
    fn default() -> Self {
        Params {
            bci_lag_days: 20,
            infl_lag_days: 20,
            stale_months: 4,
            g_level_weight: 0.5,
            g_mom_weight: 0.5,
            g_level_scale: 1.0,
            g_mom_scale: 0.5,
            i_level_weight: 0.5,
            i_mom_weight: 0.5,
            i_level_scale: 1.0,
            i_mom_scale: 0.3,
            edge: 0.25,
            targets: ZONES.iter().map(|z| (z.0.to_string(), default_target(z.0))).collect(),
            global_weights: [("us", 0.4), ("ez", 0.3), ("cn", 0.3)].iter().map(|(k, w)| (k.to_string(), *w)).collect(),
            table: CLASSES.iter().map(|k| (k.to_string(), default_cells(k))).collect(),
        }
    }
}
impl Params {
    /// From the settings' JSON: each field checked, the default where it is missing or out of range.
    pub fn from_json(v: &Value) -> Params {
        let d = Params::default();
        let num = |x: &Value, lo: f64, hi: f64| x.as_f64().filter(|x| x.is_finite() && *x >= lo && *x <= hi);
        let pos = |k: &str, hi: f64, def: f64| num(&v[k], 1e-6, hi).unwrap_or(def);
        let mut p = Params {
            bci_lag_days: num(&v["bciLagDays"], 0.0, 120.0).map(|x| x as i64).unwrap_or(d.bci_lag_days),
            infl_lag_days: num(&v["inflLagDays"], 0.0, 120.0).map(|x| x as i64).unwrap_or(d.infl_lag_days),
            stale_months: num(&v["staleMonths"], 1.0, 36.0).map(|x| x as u32).unwrap_or(d.stale_months),
            g_level_weight: num(&v["gLevelWeight"], 0.0, 100.0).unwrap_or(d.g_level_weight),
            g_mom_weight: num(&v["gMomWeight"], 0.0, 100.0).unwrap_or(d.g_mom_weight),
            g_level_scale: pos("gLevelScale", 50.0, d.g_level_scale),
            g_mom_scale: pos("gMomScale", 50.0, d.g_mom_scale),
            i_level_weight: num(&v["iLevelWeight"], 0.0, 100.0).unwrap_or(d.i_level_weight),
            i_mom_weight: num(&v["iMomWeight"], 0.0, 100.0).unwrap_or(d.i_mom_weight),
            i_level_scale: pos("iLevelScale", 50.0, d.i_level_scale),
            i_mom_scale: pos("iMomScale", 50.0, d.i_mom_scale),
            edge: pos("edge", 2.0, d.edge),
            targets: ZONES.iter().map(|z| (z.0.to_string(), num(&v["targets"][z.0], -5.0, 20.0).unwrap_or(d.targets[z.0]))).collect(),
            global_weights: d.global_weights.clone(),
            table: CLASSES
                .iter()
                .map(|k| {
                    let dc = d.table[*k];
                    let cell = |q: &str, def: i32| num(&v["table"][*k][q], -100.0, 100.0).map(|x| x.round() as i32).unwrap_or(def);
                    (k.to_string(), Cells { recovery: cell("recovery", dc.recovery), overheating: cell("overheating", dc.overheating), stagflation: cell("stagflation", dc.stagflation), slowdown: cell("slowdown", dc.slowdown) })
                })
                .collect(),
        };
        if p.g_level_weight + p.g_mom_weight <= 0.0 {
            (p.g_level_weight, p.g_mom_weight) = (d.g_level_weight, d.g_mom_weight);
        }
        if p.i_level_weight + p.i_mom_weight <= 0.0 {
            (p.i_level_weight, p.i_mom_weight) = (d.i_level_weight, d.i_mom_weight);
        }
        // the global weights: the zones named with a valid weight, when they add up to more than 0
        if let Some(o) = v["globalWeights"].as_object() {
            let w: BTreeMap<String, f64> = ZONES.iter().filter_map(|z| num(o.get(z.0)?, 0.0, 100.0).map(|x| (z.0.to_string(), x))).collect();
            if w.values().sum::<f64>() > 0.0 {
                p.global_weights = w;
            }
        }
        p
    }
    fn cells(&self, class: &str) -> Cells {
        self.table.get(class).copied().unwrap_or_else(|| default_cells(class))
    }
}
pub fn params() -> Params {
    Params::from_json(&settings::value(SETTINGS_KEY).unwrap_or(Value::Null))
}

// ------------------------------------------------------------------------------------------------ the calculation
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Quadrant {
    Recovery,
    Overheating,
    Stagflation,
    Slowdown,
}

/// A store series as values known over time: a quarterly point is for its quarter's last month; each counts from the
/// 1st of the month after the one it is for + `lag` days.
pub fn known(pts: &[Point], freq: char, lag: i64) -> Vec<Known> {
    if freq == 'Q' {
        let shifted: Vec<Point> = pts.iter().map(|p| Point { date: add_months(p.date, 2), value: p.value }).collect();
        monthly_known(&shifted, lag)
    } else {
        monthly_known(pts, lag)
    }
}

/// Months from `a`'s month to `b`'s (b later → positive).
pub fn months_between(a: NaiveDate, b: NaiveDate) -> i32 {
    (b.year() * 12 + b.month0() as i32) - (a.year() * 12 + a.month0() as i32)
}

/// One axis of a zone at a day.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Axis {
    /// The latest value known (business confidence, or inflation y/y %).
    pub level: f64,
    /// The month it is for (the quarter's last month for a quarterly series) and the day it counts from.
    pub as_of: NaiveDate,
    pub known_from: NaiveDate,
    pub quarterly: bool,
    /// Δ3m = level − the value of `ref_of` (the latest known at least 3 months before `as_of`).
    pub change3m: Option<f64>,
    pub ref_of: Option<NaiveDate>,
    /// The level against which the level part is read (100, or the inflation target).
    pub center: f64,
    /// clamp((level − center) / level scale, ±1), clamp(Δ3m / momentum scale, ±1)
    pub level_part: f64,
    pub mom_part: Option<f64>,
    /// The axis, −1 … +1.
    pub value: f64,
    /// Its month is more than `staleMonths` before the day read.
    pub stale: bool,
}

/// An axis at `at` from the values known then; None when none is.
#[allow(clippy::too_many_arguments)]
pub fn axis_at(k: &[Known], quarterly: bool, at: NaiveDate, center: f64, level_scale: f64, mom_scale: f64, wl: f64, wm: f64, stale_months: u32) -> Option<Axis> {
    let seen: Vec<&Known> = k.iter().filter(|x| x.from <= at).collect();
    let last = *seen.iter().max_by_key(|x| (x.of, x.from))?;
    let cut = add_months(last.of, -3);
    let reference = seen.iter().filter(|x| x.of <= cut).max_by_key(|x| (x.of, x.from)).copied();
    let change = reference.map(|r| last.value - r.value);
    let level_part = ((last.value - center) / level_scale).clamp(-1.0, 1.0);
    let mom_part = change.map(|d| (d / mom_scale).clamp(-1.0, 1.0));
    let (wl, wm) = (wl, if mom_part.is_some() { wm } else { 0.0 });
    let value = if wl + wm > 0.0 { (wl * level_part + wm * mom_part.unwrap_or(0.0)) / (wl + wm) } else { 0.0 };
    Some(Axis {
        level: last.value,
        as_of: last.of,
        known_from: last.from,
        quarterly,
        change3m: change,
        ref_of: reference.map(|r| r.of),
        center,
        level_part,
        mom_part,
        value,
        stale: months_between(last.of, at) > stale_months as i32,
    })
}

/// The quadrant of (G, I) and the strength k.
pub fn classify(g: f64, i: f64, edge: f64) -> (Quadrant, f64) {
    let q = match (g >= 0.0, i >= 0.0) {
        (true, false) => Quadrant::Recovery,
        (true, true) => Quadrant::Overheating,
        (false, true) => Quadrant::Stagflation,
        (false, false) => Quadrant::Slowdown,
    };
    (q, (g.abs().min(i.abs()) / edge).min(1.0))
}

/// A zone's series, as the store holds them.
#[derive(Clone, Debug, Default)]
pub struct ZoneInput {
    pub iso2: String,
    pub bci: Vec<Known>,
    pub bci_quarterly: bool,
    pub infl: Vec<Known>,
    pub infl_quarterly: bool,
    /// "core" | "headline" | "" (none)
    pub infl_series: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Zone {
    pub iso2: String,
    pub name: String,
    pub ccy: String,
    /// Its inflation target, %.
    pub target: f64,
    pub growth: Option<Axis>,
    pub inflation: Option<Axis>,
    /// "core" | "headline" (no core series: China)
    pub inflation_series: String,
    pub g: Option<f64>,
    pub i: Option<f64>,
    pub quadrant: Option<Quadrant>,
    pub k: Option<f64>,
    /// One of its two axes is stale.
    pub stale: bool,
    /// English; the interface translates it (context "bias").
    pub error: String,
}

/// A zone read at `at`: nothing known after `at` is used.
pub fn zone_at(z: &ZoneInput, p: &Params, at: NaiveDate) -> Zone {
    let (name, ccy) = ZONES.iter().find(|x| x.0 == z.iso2).map(|x| (x.1, x.2)).unwrap_or(("", ""));
    let target = p.targets.get(&z.iso2).copied().unwrap_or_else(|| default_target(&z.iso2));
    let growth = axis_at(&z.bci, z.bci_quarterly, at, 100.0, p.g_level_scale, p.g_mom_scale, p.g_level_weight, p.g_mom_weight, p.stale_months);
    let inflation = axis_at(&z.infl, z.infl_quarterly, at, target, p.i_level_scale, p.i_mom_scale, p.i_level_weight, p.i_mom_weight, p.stale_months);
    let mut out = Zone { iso2: z.iso2.clone(), name: name.into(), ccy: ccy.into(), target, inflation_series: z.infl_series.clone(), ..Default::default() };
    match (&growth, &inflation) {
        (Some(gx), Some(ix)) => {
            let (q, k) = classify(gx.value, ix.value, p.edge);
            out.g = Some(gx.value);
            out.i = Some(ix.value);
            out.quadrant = Some(q);
            out.k = Some(k);
            out.stale = gx.stale || ix.stale;
        }
        (None, Some(_)) => out.error = "No business confidence known.".into(),
        (Some(_), None) => out.error = "No inflation known.".into(),
        (None, None) => out.error = "No business confidence or inflation known.".into(),
    }
    out.growth = growth;
    out.inflation = inflation;
    out
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobalPart {
    pub iso2: String,
    /// Renormalised over the zones read.
    pub weight: f64,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Global {
    pub g: Option<f64>,
    pub i: Option<f64>,
    pub quadrant: Option<Quadrant>,
    pub k: Option<f64>,
    pub parts: Vec<GlobalPart>,
    /// One of the zones counted is stale.
    pub stale: bool,
    pub error: String,
}

/// The global cycle from the zones read.
pub fn global_of(zones: &[Zone], p: &Params) -> Global {
    let read: Vec<(&Zone, f64)> = zones.iter().filter(|z| z.quadrant.is_some()).filter_map(|z| p.global_weights.get(&z.iso2).filter(|w| **w > 0.0).map(|w| (z, *w))).collect();
    let total: f64 = read.iter().map(|x| x.1).sum();
    if read.is_empty() || total <= 0.0 {
        return Global { error: "No global cycle read.".into(), ..Default::default() };
    }
    let g = read.iter().map(|(z, w)| z.g.unwrap_or(0.0) * w).sum::<f64>() / total;
    let i = read.iter().map(|(z, w)| z.i.unwrap_or(0.0) * w).sum::<f64>() / total;
    let (q, k) = classify(g, i, p.edge);
    Global {
        g: Some(g),
        i: Some(i),
        quadrant: Some(q),
        k: Some(k),
        parts: read.iter().map(|(z, w)| GlobalPart { iso2: z.iso2.clone(), weight: w / total }).collect(),
        stale: read.iter().any(|(z, _)| z.stale),
        error: String::new(),
    }
}

// ------------------------------------------------------------------------------------------------ the instruments
/// What an instrument reads.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// A class read on one zone ("global" for the global cycle); `ccy` names the currency for the fx class (DXY).
    One { class: &'static str, zone: &'static str, ccy: &'static str },
    /// A pair: the two currencies' zones.
    Pair { base: (&'static str, &'static str), quote: (&'static str, &'static str) },
    /// A fixed error.
    Not(&'static str),
}

pub fn zone_of_ccy(ccy: &str) -> Option<&'static str> {
    Some(match ccy {
        "USD" => "us",
        "EUR" => "ez",
        "GBP" => "gb",
        "JPY" => "jp",
        "CAD" => "ca",
        "AUD" => "au",
        "NZD" => "nz",
        "CHF" => "ch",
        "CNH" | "CNY" => "cn",
        _ => return None,
    })
}

pub fn target_of(ins: &Instrument) -> Target {
    let one = |class, zone| Target::One { class, zone, ccy: "" };
    match ins.category {
        Category::Forex => match (zone_of_ccy(ins.base), zone_of_ccy(ins.quote)) {
            (Some(b), Some(q)) => Target::Pair { base: (ins.base, b), quote: (ins.quote, q) },
            _ => Target::Not("Not available"),
        },
        Category::Index => match ins.symbol {
            "SPX" | "NDX" | "NASDAQ" | "DOW" | "RUT" => one("equity", "us"),
            "DAX" | "CAC" | "STOXX50" | "IBEX" | "FTSEMIB" | "AEX" => one("equity", "ez"),
            "FTSE" => one("equity", "gb"),
            "SMI" => one("equity", "ch"),
            "NIKKEI" => one("equity", "jp"),
            "TSX" => one("equity", "ca"),
            "ASX200" => one("equity", "au"),
            "HSI" | "SSEC" => one("equity", "cn"),
            "DXY" => Target::One { class: "fx", zone: "us", ccy: "USD" },
            "VIX" => Target::Not("Not applicable"),
            _ => Target::Not("Not available"),
        },
        Category::Stock => one("equity", "us"),
        Category::Bond => one("bonds", "us"),
        Category::Commodity => one(if ins.symbol == "XAUUSD" { "gold" } else { "commodities" }, "global"),
        Category::Crypto => one("crypto", "global"),
    }
}

/// One leg of a read: a zone's (or the global) quadrant and the table's cell for the class.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Leg {
    /// The currency for a pair's leg or DXY, else "".
    pub ccy: String,
    /// iso2 or "global"
    pub zone: String,
    pub quadrant: Option<Quadrant>,
    /// table[class][quadrant]
    pub cell: i32,
    pub k: f64,
    /// cell × k
    pub value: f64,
    pub stale: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Read {
    /// "fx" | "equity" | "bonds" | "commodities" | "gold" | "crypto"
    pub class: String,
    /// One leg, or a pair's base and quote: score = round(leg) or round((base − quote) / 2).
    pub legs: Vec<Leg>,
    pub score: i32,
    /// "BULLISH" | "BEARISH" | "NEUTRAL"
    pub label: String,
    pub stale: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub symbol: String,
    pub name: String,
    pub category: String,
    pub read: Option<Read>,
    /// English; the interface translates it (context "bias").
    pub error: String,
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

fn leg(class: &str, zone: &str, ccy: &str, zones: &[Zone], global: &Global, p: &Params) -> Option<Leg> {
    let (q, k, stale) = if zone == "global" {
        (global.quadrant?, global.k?, global.stale)
    } else {
        let z = zones.iter().find(|z| z.iso2 == zone)?;
        (z.quadrant?, z.k?, z.stale)
    };
    let cell = p.cells(class).get(q);
    Some(Leg { ccy: ccy.into(), zone: zone.into(), quadrant: Some(q), cell, k, value: cell as f64 * k, stale })
}

/// An instrument's row from the zones and the global cycle.
pub fn row_for(ins: &Instrument, zones: &[Zone], global: &Global, p: &Params) -> Row {
    let mut row = Row { symbol: ins.symbol.into(), name: ins.name.into(), category: ins.category.name().into(), ..Default::default() };
    let (class, legs, score) = match target_of(ins) {
        Target::Not(e) => {
            row.error = e.into();
            return row;
        }
        Target::One { class, zone, ccy } => match leg(class, zone, ccy, zones, global, p) {
            Some(l) => {
                let s = l.value.round() as i32;
                (class, vec![l], s)
            }
            None => {
                row.error = if zone == "global" { "No global cycle read.".into() } else { "No cycle read for its economy.".into() };
                return row;
            }
        },
        Target::Pair { base, quote } => match (leg("fx", base.1, base.0, zones, global, p), leg("fx", quote.1, quote.0, zones, global, p)) {
            (Some(b), Some(q)) => {
                let s = ((b.value - q.value) / 2.0).round() as i32;
                ("fx", vec![b, q], s)
            }
            _ => {
                row.error = "No cycle read for one of the two currencies.".into();
                return row;
            }
        },
    };
    let score = score.clamp(-100, 100);
    let stale = legs.iter().any(|l| l.stale);
    row.read = Some(Read { class: class.into(), legs, score, label: label(score).into(), stale });
    row
}

/// Everything at `at`: the zones, the global cycle and the rows of `list`.
pub fn compute(inputs: &[ZoneInput], list: &[Instrument], p: &Params, at: NaiveDate) -> (Vec<Zone>, Global, Vec<Row>) {
    let zones: Vec<Zone> = ZONES
        .iter()
        .map(|z| match inputs.iter().find(|x| x.iso2 == z.0) {
            Some(i) => zone_at(i, p, at),
            None => zone_at(&ZoneInput { iso2: z.0.into(), ..Default::default() }, p, at),
        })
        .collect();
    let global = global_of(&zones, p);
    let rows = list.iter().map(|ins| row_for(ins, &zones, &global, p)).collect();
    (zones, global, rows)
}

/// A zone's series from the Economy store (business confidence; core inflation, else headline).
pub fn zone_input(st: &store::Store, iso2: &str, p: &Params) -> ZoneInput {
    let usable = |s: &store::Series| s.ok() && matches!(s.freq, 'M' | 'Q');
    let bci = st.raw_series(iso2, Ind::BusinessConf);
    let core = st.raw_series(iso2, Ind::CoreInflation);
    let (infl, series) = if usable(&core) {
        (core, "core")
    } else {
        let h = st.raw_series(iso2, Ind::Inflation);
        if usable(&h) { (h, "headline") } else { (store::Series::default(), "") }
    };
    ZoneInput {
        iso2: iso2.into(),
        bci: if usable(&bci) { known(&bci.pts, bci.freq, p.bci_lag_days) } else { vec![] },
        bci_quarterly: bci.freq == 'Q',
        infl: if infl.ok() { known(&infl.pts, infl.freq, p.infl_lag_days) } else { vec![] },
        infl_quarterly: infl.freq == 'Q',
        infl_series: series.into(),
    }
}

// ------------------------------------------------------------------------------------------------ the scan
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cycle {
    pub params: Option<Params>,
    pub zones: Vec<Zone>,
    pub global: Option<Global>,
    pub rows: Vec<Row>,
    pub pending: usize,
    pub updated: Option<DateTime<Utc>>,
    /// The day read.
    pub as_of: Option<NaiveDate>,
}

#[derive(Default)]
struct Scan {
    cycle: Cycle,
    gen: u64,
    started: Option<DateTime<Utc>>,
    /// The last read had every zone.
    complete: bool,
}
fn scan() -> &'static Mutex<Scan> {
    static S: OnceLock<Mutex<Scan>> = OnceLock::new();
    S.get_or_init(Default::default)
}

fn emit(done: bool) {
    dw_core::events::emit("bias.cycle", json!({ "done": done }));
}

fn blank_row(ins: &Instrument) -> Row {
    Row { symbol: ins.symbol.into(), name: ins.name.into(), category: ins.category.name().into(), ..Default::default() }
}

/// The zones and rows now; a new read starts when the last one is older than 6 hours (5 minutes when data were
/// missing), the parameters changed, or `force`.
pub fn state(force: bool) -> Cycle {
    let p = params();
    let now = Utc::now();
    let start = {
        let s = scan().lock();
        let running = s.cycle.pending > 0;
        let fresh = if s.complete { FRESH_SECS } else { RETRY_SECS };
        let stale = s.started.map(|t| (now - t).num_seconds() > fresh).unwrap_or(true);
        !running && (force || stale || s.cycle.params.as_ref() != Some(&p))
    };
    if start {
        start_scan(p);
    }
    scan().lock().cycle.clone()
}

fn start_scan(p: Params) {
    let list = instruments::instruments();
    let gen = {
        let mut s = scan().lock();
        s.gen += 1;
        s.started = Some(Utc::now());
        // the last rows stay shown until the new read arrives
        if s.cycle.rows.len() != list.len() || s.cycle.params.as_ref() != Some(&p) {
            s.cycle.rows = list.iter().map(blank_row).collect();
            s.cycle.zones.clear();
            s.cycle.global = None;
        }
        s.cycle.params = Some(p.clone());
        s.cycle.pending = list.len();
        s.gen
    };
    emit(false);
    store::ensure_loaded(false);
    tokio::spawn(async move {
        // the Economy store's series (OECD, statistics offices): wait for them, up to 90 s
        let mut loading = true;
        for _ in 0..90 {
            loading = store::with(false, |s| s.loading());
            if !loading {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
        let pc = p.clone();
        let out = tokio::task::spawn_blocking(move || {
            let inputs: Vec<ZoneInput> = store::with(false, |st| ZONES.iter().map(|z| zone_input(st, z.0, &pc)).collect());
            let at = Utc::now().date_naive();
            let (mut zones, global, rows) = compute(&inputs, list, &pc, at);
            for z in zones.iter_mut().filter(|z| !z.error.is_empty()) {
                log::warn!("[cycle] {}: {}{}", z.iso2, z.error, if loading { " (the store is still loading)" } else { "" });
                if loading {
                    z.error = "The economic data are still loading.".into();
                }
            }
            (zones, global, rows, at)
        })
        .await;
        let mut s = scan().lock();
        if s.gen != gen {
            return;
        }
        match out {
            Ok((zones, global, rows, at)) => {
                s.complete = !loading && zones.iter().all(|z| z.error.is_empty());
                s.cycle.zones = zones;
                s.cycle.global = Some(global);
                s.cycle.rows = rows;
                s.cycle.as_of = Some(at);
                s.cycle.updated = Some(Utc::now());
            }
            Err(e) => {
                log::warn!("[cycle] the read failed: {e}");
                s.complete = false;
            }
        }
        s.cycle.pending = 0;
        drop(s);
        emit(true);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }
    /// Monthly points from (y, m) on.
    fn monthly(y: i32, m: u32, vals: &[f64]) -> Vec<Point> {
        vals.iter().enumerate().map(|(i, v)| Point { date: add_months(d(y, m, 1), i as i32), value: *v }).collect()
    }
    fn input(iso2: &str, bci: &[f64], infl: &[f64], p: &Params) -> ZoneInput {
        ZoneInput { iso2: iso2.into(), bci: known(&monthly(2026, 1, bci), 'M', p.bci_lag_days), infl: known(&monthly(2026, 1, infl), 'M', p.infl_lag_days), infl_series: "core".into(), ..Default::default() }
    }
    fn ins(sym: &str) -> &'static Instrument {
        instruments::find(sym).unwrap()
    }

    #[test]
    fn values_are_known_after_publication() {
        let k = known(&monthly(2026, 10, &[100.1, 100.2]), 'M', 20);
        assert_eq!((k[0].of, k[0].from), (d(2026, 10, 1), d(2026, 11, 21)));
        assert_eq!(k[1].from, d(2026, 12, 21), "November's value counts from 21 December");
        // a quarterly point (dated its quarter's first month) is for the quarter's last month
        let q = known(&[Point { date: d(2026, 7, 1), value: 3.0 }], 'Q', 20);
        assert_eq!((q[0].of, q[0].from), (d(2026, 9, 1), d(2026, 10, 21)));
        assert_eq!(months_between(d(2026, 7, 1), d(2026, 12, 9)), 5);
    }

    #[test]
    fn an_axis_by_hand() {
        // business confidence 100.2, 100.4, 100.6, 100.9 for Jan…Apr: at 1 June, April's (known from 21 May) is the last
        let k = known(&monthly(2026, 1, &[100.2, 100.4, 100.6, 100.9]), 'M', 20);
        let a = axis_at(&k, false, d(2026, 6, 1), 100.0, 1.0, 0.5, 0.5, 0.5, 4).unwrap();
        assert_eq!((a.as_of, a.ref_of), (d(2026, 4, 1), Some(d(2026, 1, 1))));
        assert!((a.change3m.unwrap() - 0.7).abs() < 1e-9);
        assert!((a.level_part - 0.9).abs() < 1e-9);
        assert_eq!(a.mom_part, Some(1.0), "0.7 / 0.5 capped at 1");
        assert!((a.value - 0.95).abs() < 1e-9);
        assert!(!a.stale);
        // on 20 May April's is not known yet: March's, and without a value 3 months before it, the level alone
        let a = axis_at(&k, false, d(2026, 5, 20), 100.0, 1.0, 0.5, 0.5, 0.5, 4).unwrap();
        assert_eq!((a.as_of, a.change3m, a.mom_part), (d(2026, 3, 1), None, None));
        assert!((a.value - 0.6).abs() < 1e-9);
        // nothing known yet
        assert_eq!(axis_at(&k, false, d(2026, 2, 1), 100.0, 1.0, 0.5, 0.5, 0.5, 4), None);
        // inflation 3.5 against a target of 2, down 0.15 in 3 months: level +1 (capped), momentum −0.5
        let k = known(&monthly(2026, 1, &[3.65, 3.6, 3.55, 3.5]), 'M', 20);
        let a = axis_at(&k, false, d(2026, 6, 1), 2.0, 1.0, 0.3, 0.5, 0.5, 4).unwrap();
        assert!((a.value - 0.25).abs() < 1e-9, "{a:?}");
        // weights 1 / 0: the level alone
        let a = axis_at(&k, false, d(2026, 6, 1), 2.0, 1.0, 0.3, 1.0, 0.0, 4).unwrap();
        assert!((a.value - 1.0).abs() < 1e-9);
        // a series ending in April read in October: more than 4 months, stale
        assert!(axis_at(&k, false, d(2026, 10, 1), 2.0, 1.0, 0.3, 0.5, 0.5, 4).unwrap().stale);
        assert!(!axis_at(&k, false, d(2026, 8, 1), 2.0, 1.0, 0.3, 0.5, 0.5, 4).unwrap().stale);
    }

    #[test]
    fn a_quarterly_series_reads_the_previous_quarter() {
        let pts = vec![Point { date: d(2026, 1, 1), value: 3.0 }, Point { date: d(2026, 4, 1), value: 2.8 }, Point { date: d(2026, 7, 1), value: 2.5 }];
        let k = known(&pts, 'Q', 20);
        let a = axis_at(&k, true, d(2026, 11, 1), 2.0, 1.0, 0.3, 0.5, 0.5, 4).unwrap();
        assert_eq!((a.as_of, a.ref_of, a.quarterly), (d(2026, 9, 1), Some(d(2026, 6, 1)), true));
        assert!((a.change3m.unwrap() + 0.3).abs() < 1e-9);
        assert!(!a.stale, "September read in November is current");
        // before 21 October, Q3 is not known: Q2's
        assert_eq!(axis_at(&k, true, d(2026, 10, 20), 2.0, 1.0, 0.3, 0.5, 0.5, 4).unwrap().as_of, d(2026, 6, 1));
    }

    #[test]
    fn the_four_quadrants_and_the_strength() {
        assert_eq!(classify(0.5, -0.5, 0.25), (Quadrant::Recovery, 1.0));
        assert_eq!(classify(0.5, 0.5, 0.25), (Quadrant::Overheating, 1.0));
        assert_eq!(classify(-0.5, 0.5, 0.25), (Quadrant::Stagflation, 1.0));
        assert_eq!(classify(-0.5, -0.5, 0.25), (Quadrant::Slowdown, 1.0));
        // on the borders: growth 0 counts as rising, inflation 0 as rising; k 0 there
        assert_eq!(classify(0.0, -0.3, 0.25), (Quadrant::Recovery, 0.0));
        assert_eq!(classify(0.3, 0.0, 0.25), (Quadrant::Overheating, 0.0));
        // near a border, a weak bias: min(|G|, |I|) / edge
        let (_, k) = classify(0.8, -0.1, 0.25);
        assert!((k - 0.4).abs() < 1e-9);
    }

    #[test]
    fn a_zone_and_its_stale_flag() {
        let p = Params::default();
        // growth: 99.5 → 99.75 (level part −0.25, Δ +0.25 → +0.5) G = 0.125, below 100 but rising; inflation 3 rising: I > 0
        let z = zone_at(&input("us", &[99.5, 99.5, 99.5, 99.75], &[2.8, 2.9, 3.0, 3.0], &p), &p, d(2026, 6, 1));
        assert!((z.g.unwrap() - 0.125).abs() < 1e-9);
        assert!((z.k.unwrap() - 0.5).abs() < 1e-9);
        assert_eq!(z.quadrant, Some(Quadrant::Overheating));
        assert_eq!((z.name.as_str(), z.ccy.as_str(), z.target), ("United States", "USD", 2.0));
        assert!(z.error.is_empty() && !z.stale);
        // Canada-like: confidence ends in April, read in December → classified but stale
        let mut i = input("ca", &[99.0, 99.2, 99.3, 99.4], &[2.0; 10], &p);
        i.infl = known(&monthly(2026, 1, &[2.0, 2.0, 2.0, 2.0, 2.0, 2.0, 2.0, 2.0, 2.0, 2.1]), 'M', 20);
        let z = zone_at(&i, &p, d(2026, 12, 9));
        assert!(z.quadrant.is_some() && z.stale && z.growth.as_ref().unwrap().stale && !z.inflation.as_ref().unwrap().stale);
        // no inflation at all
        let mut i = input("cn", &[99.0, 99.2], &[], &p);
        i.infl = vec![];
        let z = zone_at(&i, &p, d(2026, 6, 1));
        assert_eq!((z.quadrant, z.error.as_str()), (None, "No inflation known."));
        // targets come from the parameters
        assert_eq!(zone_at(&input("ch", &[100.0], &[1.0], &p), &p, d(2026, 6, 1)).target, 1.0);
    }

    #[test]
    fn nothing_published_after_the_day_is_read() {
        let p = Params::default();
        let at = d(2026, 6, 25);
        let inputs = vec![input("us", &[100.2, 100.4, 100.6, 100.9, 101.0], &[3.0, 2.9, 2.8, 2.7, 2.6], &p), input("ez", &[99.0, 98.8, 98.7, 98.5, 98.3], &[2.4, 2.5, 2.6, 2.7, 2.8], &p)];
        let list = instruments::instruments();
        let before = compute(&inputs, list, &p, at);
        // May's values count from 21 June: known at the 25th. June's (from 21 July) and later are not: alter and add them
        let mut later = inputs.clone();
        for z in later.iter_mut() {
            for k in z.bci.iter_mut().chain(z.infl.iter_mut()) {
                if k.from > at {
                    k.value = -50.0;
                }
            }
            z.bci.push(Known { from: at + Duration::days(1), value: 150.0, of: d(2026, 6, 1) });
            z.infl.push(Known { from: d(2026, 7, 21), value: 25.0, of: d(2026, 6, 1) });
        }
        let after = compute(&later, list, &p, at);
        assert_eq!(before, after);
        // and they would change it once known
        assert_ne!(compute(&later, list, &p, d(2026, 7, 21)).0, before.0);
        assert_eq!(before.0[0].growth.as_ref().unwrap().as_of, d(2026, 5, 1));
    }

    #[test]
    fn the_global_cycle_renormalises() {
        let p = Params::default();
        let at = d(2026, 6, 1);
        // us recovery, ez slowdown, cn missing: weights 0.4 / 0.3 → 4/7, 3/7
        let us = input("us", &[100.5, 100.6, 100.8, 101.0], &[1.8, 1.7, 1.6, 1.5], &p);
        let ez = input("ez", &[99.5, 99.4, 99.2, 99.0], &[1.8, 1.7, 1.6, 1.5], &p);
        let (zones, g, _) = compute(&[us, ez], &[], &p, at);
        assert_eq!(g.parts.len(), 2);
        assert!((g.parts[0].weight - 4.0 / 7.0).abs() < 1e-9);
        let want = (zones[0].g.unwrap() * 0.4 + zones[1].g.unwrap() * 0.3) / 0.7;
        assert!((g.g.unwrap() - want).abs() < 1e-9);
        assert_eq!(g.quadrant, Some(classify(g.g.unwrap(), g.i.unwrap(), p.edge).0));
        // none of the three: no global read, and gold says so
        let gb = input("gb", &[100.5], &[2.0], &p);
        let (_, g, rows) = compute(&[gb], &[ins("XAUUSD").clone()], &p, at);
        assert_eq!(g.error, "No global cycle read.");
        assert_eq!(rows[0].error, "No global cycle read.");
    }

    #[test]
    fn instruments_read_the_table() {
        let p = Params::default();
        let at = d(2026, 6, 1);
        // us: strong recovery (k 1); jp: strong slowdown; ez: weak overheating
        let us = input("us", &[100.5, 100.6, 100.8, 101.5], &[1.8, 1.7, 1.6, 1.0], &p);
        let jp = input("jp", &[99.5, 99.4, 99.2, 98.5], &[1.8, 1.7, 1.6, 1.0], &p);
        let ez = input("ez", &[100.0, 100.0, 100.0, 100.05], &[2.0, 2.0, 2.0, 2.05], &p);
        let (zones, global, _) = compute(&[us, jp, ez], &[], &p, at);
        assert_eq!((zones[0].quadrant, zones[0].k), (Some(Quadrant::Recovery), Some(1.0)));
        assert_eq!((zones[3].quadrant, zones[3].k), (Some(Quadrant::Slowdown), Some(1.0)));
        assert_eq!(zones[1].quadrant, Some(Quadrant::Overheating));
        let kez = zones[1].k.unwrap();
        assert!(kez > 0.0 && kez < 1.0, "{kez}");
        let r = |s: &str| row_for(ins(s), &zones, &global, &p);
        // USD/JPY = (50 − (−50)) / 2
        let x = r("USDJPY").read.unwrap();
        assert_eq!((x.score, x.label.as_str(), x.class.as_str(), x.legs.len()), (50, "BULLISH", "fx", 2));
        assert_eq!((x.legs[0].ccy.as_str(), x.legs[1].zone.as_str(), x.legs[1].cell), ("USD", "jp", -50));
        // EUR/USD = (30 × k_ez − 50) / 2
        assert_eq!(r("EURUSD").read.unwrap().score, ((30.0 * kez - 50.0) / 2.0).round() as i32);
        assert_eq!(r("DXY").read.unwrap().score, 50, "the dollar alone");
        assert_eq!(r("SPX").read.unwrap().score, 70);
        assert_eq!(r("AAPL").read.unwrap().score, 70);
        assert_eq!(r("NIKKEI").read.unwrap().score, -20);
        assert_eq!(r("DAX").read.unwrap().score, (20.0 * kez).round() as i32);
        assert_eq!(r("US10Y").read.unwrap().score, 0, "bonds in recovery: 0");
        assert_eq!(r("VIX").error, "Not applicable");
        assert_eq!(r("KOSPI").error, "Not available");
        assert_eq!(r("USDMXN").error, "Not available");
        assert_eq!(r("GBPUSD").error, "No cycle read for one of the two currencies.");
        assert_eq!(r("FTSE").error, "No cycle read for its economy.");
        // the global cycle (us 0.4, ez 0.3 renormalised): gold reads gold, silver the commodities, bitcoin crypto
        let gq = global.quadrant.unwrap();
        let gk = global.k.unwrap();
        assert_eq!(r("XAUUSD").read.unwrap().legs[0].cell, p.cells("gold").get(gq));
        assert_eq!(r("XAGUSD").read.unwrap().class, "commodities");
        assert_eq!(r("BTCUSD").read.unwrap().score, (p.cells("crypto").get(gq) as f64 * gk).round() as i32);
        assert_eq!(r("WTI").read.unwrap().legs[0].zone, "global");
        // a table cell changed in the settings
        let p2 = Params::from_json(&json!({ "table": { "equity": { "recovery": 90 } } }));
        assert_eq!(row_for(ins("SPX"), &zones, &global, &p2).read.unwrap().score, 90);
        // every instrument of the terminal has a row with a read or an error
        let (_, _, rows) = compute(&[], instruments::instruments(), &p, at);
        assert_eq!(rows.len(), instruments::instruments().len());
        assert!(rows.iter().all(|r| r.read.is_none() && !r.error.is_empty()));
    }

    #[test]
    fn parameters_from_the_settings() {
        assert_eq!(Params::from_json(&Value::Null), Params::default());
        let q = Params::from_json(&json!({ "bciLagDays": 5, "staleMonths": 0, "edge": -1, "gMomScale": 0.2, "targets": { "jp": 1.5, "us": 99 },
            "globalWeights": { "us": 1, "cn": -2 }, "table": { "fx": { "slowdown": -200, "recovery": 60 } }, "iLevelWeight": 0, "iMomWeight": 0 }));
        assert_eq!((q.bci_lag_days, q.stale_months, q.edge, q.g_mom_scale), (5, 4, 0.25, 0.2));
        assert_eq!((q.targets["jp"], q.targets["us"], q.targets["au"]), (1.5, 2.0, 2.5));
        assert_eq!(q.global_weights.len(), 1);
        assert_eq!(q.global_weights["us"], 1.0);
        assert_eq!(q.table["fx"], Cells { recovery: 60, overheating: 30, stagflation: -30, slowdown: -50 });
        assert_eq!((q.i_level_weight, q.i_mom_weight), (0.5, 0.5));
        assert_eq!(Params::from_json(&json!({ "globalWeights": { "us": 0 } })).global_weights, Params::default().global_weights);
        let v = serde_json::to_value(Params::default()).unwrap();
        assert_eq!(v["table"]["bonds"]["slowdown"], 70);
        assert_eq!(v["globalWeights"]["cn"], 0.3);
        assert_eq!(serde_json::to_value(Quadrant::Stagflation).unwrap(), "STAGFLATION");
    }
}
