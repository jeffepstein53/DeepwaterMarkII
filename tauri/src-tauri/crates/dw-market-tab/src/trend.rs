//! Trend bias (a widget of the Bias category, beside the monetary bias, the economic surprises and the risk regime):
//! how strongly each instrument of the catalogue trends, in units of its own volatility, over three horizons.
//!
//! For each instrument, from its past daily closes only (Yahoo Finance, the same "1d" / "2y" series as the Technical
//! Heatmap, so the two share the cache; the bar of the session still under way is never used):
//!   r_t       daily log return ln(C_t / C_t−1)
//!   σ_t       EWMA daily volatility over N days (span N: α = 2 / (N + 1)), zero mean, seeded with the mean of the first N
//!             squared returns: σ²_t = (1 − α) σ²_t−1 + α r_t²
//!   R_h       log return over h bars: ln(C_t / C_t−h)
//!   RATIO_h   R_h / (σ_t × √h), clamped to ±B
//!   MEAN      the average of the clamped ratios (every horizon needed)
//!   SCORE     round(100 × MEAN / B), −100 … +100; BULLISH ≥ 15, BEARISH ≤ −15 (the other biases' scale and thresholds)
//!   ALIGNMENT UP when every ratio is positive, DOWN when every one is negative, MIXED otherwise.
//! Horizons are counted in bars (trading days; a crypto trades every day, so its 252 bars are about 8 months). A bond
//! "price" here is its yield: positive means the yield rises.
//!
//! Parameters (settings key `bias.trend.params`, defaults below): {"horizons": [21, 63, 252], "volWindow": 60,
//! "bound": 2}. A missing or invalid field takes its default.
use chrono::{DateTime, NaiveDate, Utc};
use dw_core::settings;
use dw_market::candles;
use dw_market::instruments::{self, Instrument};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::OnceLock;

pub const SETTINGS_KEY: &str = "bias.trend.params";
pub const DEFAULT_HORIZONS: [usize; 3] = [21, 63, 252];
pub const DEFAULT_VOL_WINDOW: usize = 60;
pub const DEFAULT_BOUND: f64 = 2.0;
/// A scan older than this is made again when the widget asks.
const FRESH_SECS: i64 = 30 * 60;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Params {
    /// In bars, increasing, at least one.
    pub horizons: Vec<usize>,
    /// EWMA span of the daily volatility, in bars.
    pub vol_window: usize,
    /// Each ratio is clamped to ±bound.
    pub bound: f64,
}
impl Default for Params {
    fn default() -> Self {
        Params { horizons: DEFAULT_HORIZONS.to_vec(), vol_window: DEFAULT_VOL_WINDOW, bound: DEFAULT_BOUND }
    }
}
impl Params {
    /// From the settings' JSON: each field checked, the default where it is missing or wrong.
    pub fn from_json(v: &Value) -> Params {
        let d = Params::default();
        let mut horizons: Vec<usize> = v["horizons"].as_array().map(|a| a.iter().filter_map(|x| x.as_u64()).filter(|h| (1..=1260).contains(h)).map(|h| h as usize).collect()).unwrap_or_default();
        horizons.sort_unstable();
        horizons.dedup();
        if horizons.is_empty() || horizons.len() > 6 {
            horizons = d.horizons.clone();
        }
        let vol_window = v["volWindow"].as_u64().filter(|w| (2..=500).contains(w)).map(|w| w as usize).unwrap_or(d.vol_window);
        let bound = v["bound"].as_f64().filter(|b| b.is_finite() && *b > 0.0 && *b <= 10.0).unwrap_or(d.bound);
        Params { horizons, vol_window, bound }
    }
    /// Past closes needed: the longest horizon's, and enough returns to seed the volatility.
    pub fn closes_needed(&self) -> usize {
        self.horizons.last().copied().unwrap_or(1).max(self.vol_window) + 1
    }
    /// The candles' range that holds them (calendar days, every market): "2y" as the Technical Heatmap, longer if needed.
    pub fn range(&self) -> &'static str {
        match self.closes_needed() {
            0..=450 => "2y",
            451..=1150 => "5y",
            _ => "10y",
        }
    }
}
pub fn params() -> Params {
    Params::from_json(&settings::value(SETTINGS_KEY).unwrap_or(Value::Null))
}

// ------------------------------------------------------------------------------------------------ the calculation
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HorizonRead {
    pub days: usize,
    /// Change over the horizon, % (simple: C_t / C_t−h − 1).
    pub change_pct: f64,
    /// Expected move over the horizon, % (σ_t × √h, in log terms × 100).
    pub vol_pct: f64,
    /// R_h / (σ_t × √h) before the clamp.
    pub raw: f64,
    /// Clamped to ±bound.
    pub ratio: f64,
    /// This horizon alone on the score scale, −100 … +100.
    pub score: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Read {
    pub horizons: Vec<HorizonRead>,
    /// σ_t, daily, %.
    pub daily_vol_pct: f64,
    pub mean: f64,
    /// −100 … +100.
    pub score: i32,
    /// "BULLISH" | "BEARISH" | "NEUTRAL"
    pub label: String,
    /// "UP" | "DOWN" | "MIXED"
    pub alignment: String,
}

/// Why a series cannot be read, in English (the interface translates it, context "bias").
#[derive(Clone, Debug, PartialEq)]
pub enum NoRead {
    TooShort { have: usize, need: usize },
    BadPrice,
    Flat,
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

/// EWMA daily volatility at the last return (span `window`), from these returns only; None with fewer than `window`.
pub fn ewma_vol(returns: &[f64], window: usize) -> Option<f64> {
    if window == 0 || returns.len() < window {
        return None;
    }
    let a = 2.0 / (window as f64 + 1.0);
    let mut v = returns[..window].iter().map(|r| r * r).sum::<f64>() / window as f64;
    for r in &returns[window..] {
        v = (1.0 - a) * v + a * r * r;
    }
    Some(v.sqrt())
}

/// The trend read at the last close of `closes` (oldest first, past sessions only): it sees nothing after that close.
pub fn read(closes: &[f64], p: &Params) -> Result<Read, NoRead> {
    let need = p.closes_needed();
    if closes.len() < need {
        return Err(NoRead::TooShort { have: closes.len(), need });
    }
    if closes.iter().any(|c| !c.is_finite() || *c <= 0.0) {
        return Err(NoRead::BadPrice);
    }
    let rets: Vec<f64> = closes.windows(2).map(|w| (w[1] / w[0]).ln()).collect();
    let sigma = ewma_vol(&rets, p.vol_window).ok_or(NoRead::TooShort { have: closes.len(), need })?;
    if sigma <= 0.0 || !sigma.is_finite() {
        return Err(NoRead::Flat);
    }
    let n = closes.len();
    let last = closes[n - 1];
    let horizons: Vec<HorizonRead> = p.horizons.iter().map(|&h| {
        let then = closes[n - 1 - h];
        let r = (last / then).ln();
        let scale = sigma * (h as f64).sqrt();
        let raw = r / scale;
        let ratio = raw.clamp(-p.bound, p.bound);
        HorizonRead { days: h, change_pct: (last / then - 1.0) * 100.0, vol_pct: scale * 100.0, raw, ratio, score: (100.0 * ratio / p.bound).round() as i32 }
    }).collect();
    let mean = horizons.iter().map(|x| x.ratio).sum::<f64>() / horizons.len() as f64;
    let score = (100.0 * mean / p.bound).round() as i32;
    let alignment = if horizons.iter().all(|x| x.ratio > 0.0) {
        "UP"
    } else if horizons.iter().all(|x| x.ratio < 0.0) {
        "DOWN"
    } else {
        "MIXED"
    };
    Ok(Read { horizons, daily_vol_pct: sigma * 100.0, mean, score, label: label(score).into(), alignment: alignment.into() })
}

pub use candles::{exchange_today, past_closes};

// ------------------------------------------------------------------------------------------------ the scan
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrendRow {
    pub symbol: String,
    pub name: String,
    /// "Forex", "Indices", "Commodities", "Stocks", "Crypto", "Bonds"
    pub category: String,
    pub group: String,
    pub decimals: u8,
    /// The last close used (a past session) and its day.
    pub close: Option<f64>,
    pub as_of: Option<NaiveDate>,
    pub read: Option<Read>,
    /// English; the interface translates it (context "bias").
    pub error: String,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Trend {
    pub params: Option<Params>,
    /// In catalogue order; rows not read yet have neither read nor error.
    pub rows: Vec<TrendRow>,
    pub pending: usize,
    pub updated: Option<DateTime<Utc>>,
}

#[derive(Default)]
struct Scan {
    trend: Trend,
    gen: u64,
    started: Option<DateTime<Utc>>,
}
fn scan() -> &'static Mutex<Scan> {
    static S: OnceLock<Mutex<Scan>> = OnceLock::new();
    S.get_or_init(Default::default)
}

fn row_of(ins: &Instrument) -> TrendRow {
    TrendRow { symbol: ins.symbol.into(), name: ins.name.into(), category: ins.category.name().into(), group: ins.group.into(), decimals: ins.decimals, ..Default::default() }
}

/// One instrument's row from its candles.
pub fn row_from(ins: &Instrument, ser: &candles::Series, p: &Params, now: DateTime<Utc>) -> TrendRow {
    let mut row = row_of(ins);
    if !ser.ok() {
        row.error = if ser.error.is_empty() { "No daily closes.".into() } else { "Its daily closes could not be read.".into() };
        return row;
    }
    let closes = past_closes(&ser.bars, &ser.timezone, exchange_today(&ser.timezone, now));
    if let Some((d, c)) = closes.last() {
        row.as_of = Some(*d);
        row.close = Some(*c);
    }
    let values: Vec<f64> = closes.iter().map(|(_, c)| *c).collect();
    match read(&values, p) {
        Ok(r) => row.read = Some(r),
        Err(NoRead::TooShort { .. }) => row.error = "Not enough history for the longest horizon.".into(),
        Err(NoRead::BadPrice) => row.error = "A close is zero or negative.".into(),
        Err(NoRead::Flat) => row.error = "The price did not move: no volatility to scale by.".into(),
    }
    row
}

fn emit(done: bool) {
    dw_core::events::emit("bias.trend", json!({ "done": done }));
}

/// The rows now; a new scan starts when the last one is older than 30 minutes, the parameters changed, or `force`.
pub fn state(force: bool) -> Trend {
    let p = params();
    let now = Utc::now();
    let start = {
        let s = scan().lock();
        let running = s.trend.pending > 0;
        let stale = s.started.map(|t| (now - t).num_seconds() > FRESH_SECS).unwrap_or(true);
        let changed = s.trend.params.as_ref() != Some(&p);
        !running && (force || stale || changed)
    };
    if start {
        start_scan(p);
    }
    scan().lock().trend.clone()
}

fn start_scan(p: Params) {
    let list = instruments::instruments();
    let gen = {
        let mut s = scan().lock();
        s.gen += 1;
        s.started = Some(Utc::now());
        // the last rows stay shown until their new read arrives
        if s.trend.rows.len() != list.len() || s.trend.params.as_ref() != Some(&p) {
            s.trend.rows = list.iter().map(row_of).collect();
        }
        s.trend.params = Some(p.clone());
        s.trend.pending = list.len();
        s.gen
    };
    emit(false);
    let range = p.range();
    tokio::spawn(async move {
        let futs = list.iter().enumerate().map(|(i, ins)| {
            let p = p.clone();
            async move {
                // the Technical Heatmap's request (same symbol, interval and range): one cached series for both
                let ser = candles::candles(ins.symbol, "1d", range, None).await;
                let row = tokio::task::spawn_blocking(move || row_from(ins, &ser, &p, Utc::now())).await.unwrap_or_else(|_| row_of(ins));
                let mut s = scan().lock();
                if s.gen != gen {
                    return;
                }
                s.trend.rows[i] = row;
                s.trend.pending = s.trend.pending.saturating_sub(1);
                if s.trend.pending == 0 {
                    s.trend.updated = Some(Utc::now());
                }
                let done = s.trend.pending == 0;
                drop(s);
                emit(done);
            }
        });
        futures::future::join_all(futs).await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use dw_market::candles::Bar;

    fn p(h: &[usize], w: usize, b: f64) -> Params {
        Params { horizons: h.to_vec(), vol_window: w, bound: b }
    }
    /// Closes from log returns, starting at 100.
    fn path(rets: &[f64]) -> Vec<f64> {
        let mut c = vec![100.0];
        for r in rets {
            let last = *c.last().unwrap();
            c.push(last * r.exp());
        }
        c
    }
    /// A zig-zag around a drift: returns d ± x.
    fn zigzag(n: usize, d: f64, x: f64) -> Vec<f64> {
        (0..n).map(|i| d + if i % 2 == 0 { x } else { -x }).collect()
    }

    #[test]
    fn hand_computed_case() {
        // two horizons (1 and 2 bars), a 2-bar EWMA, bound 2, five closes
        let closes = [100.0, 101.0, 100.0, 102.0, 103.0];
        let r: Vec<f64> = closes.windows(2).map(|w: &[f64]| (w[1] / w[0]).ln()).collect();
        let a = 2.0 / 3.0;
        let mut v = (r[0] * r[0] + r[1] * r[1]) / 2.0;
        v = (1.0 - a) * v + a * r[2] * r[2];
        v = (1.0 - a) * v + a * r[3] * r[3];
        let s = v.sqrt();
        let raw1 = r[3] / s;
        let raw2 = (r[2] + r[3]) / (s * 2f64.sqrt());
        let got = read(&closes, &p(&[1, 2], 2, 2.0)).unwrap();
        assert!((got.daily_vol_pct - s * 100.0).abs() < 1e-12);
        assert!((got.horizons[0].raw - raw1).abs() < 1e-12);
        assert!((got.horizons[1].raw - raw2).abs() < 1e-12);
        let (c1, c2) = (raw1.clamp(-2.0, 2.0), raw2.clamp(-2.0, 2.0));
        assert!((got.mean - (c1 + c2) / 2.0).abs() < 1e-12);
        assert_eq!(got.score, (100.0 * (c1 + c2) / 2.0 / 2.0).round() as i32);
        assert!((got.horizons[0].change_pct - (103.0 / 102.0 - 1.0) * 100.0).abs() < 1e-12);
        assert!((got.horizons[1].change_pct - 3.0).abs() < 1e-12);
    }

    #[test]
    fn steady_trends_reach_the_bounds() {
        let pr = Params::default();
        // a strong steady rise: every ratio clamped at +2, the score at +100, aligned
        let up = read(&path(&zigzag(400, 0.004, 0.002)), &pr).unwrap();
        assert!(up.horizons.iter().all(|h| h.ratio == 2.0 && h.raw > 2.0));
        assert_eq!((up.score, up.label.as_str(), up.alignment.as_str()), (100, "BULLISH", "UP"));
        let down = read(&path(&zigzag(400, -0.004, 0.002)), &pr).unwrap();
        assert_eq!((down.score, down.label.as_str(), down.alignment.as_str()), (-100, "BEARISH", "DOWN"));
        // no drift: at most one zig-zag step over σ√h (σ = the step), neutral
        let flat = read(&path(&zigzag(400, 0.0, 0.01)), &pr).unwrap();
        assert!(flat.horizons.iter().all(|h| h.raw.abs() <= 1.0 / (h.days as f64).sqrt() + 1e-9), "{:?}", flat.horizons);
        assert_eq!(flat.label, "NEUTRAL");
    }

    #[test]
    fn divergent_horizons_are_mixed() {
        // a year of rise, then two months of fall
        let mut rets = zigzag(300, 0.003, 0.004);
        rets.extend(zigzag(40, -0.004, 0.004));
        let r = read(&path(&rets), &Params::default()).unwrap();
        assert!(r.horizons[0].ratio < 0.0, "21 bars down");
        assert!(r.horizons[2].ratio > 0.0, "252 bars up");
        assert_eq!(r.alignment, "MIXED");
        // the score is the average of the clamped ratios on the scale
        let mean = r.horizons.iter().map(|h| h.ratio).sum::<f64>() / 3.0;
        assert_eq!(r.score, (50.0 * mean).round() as i32);
    }

    #[test]
    fn bound_and_scale_follow_the_parameters() {
        // one jump in calm water (it also lifts σ_t, the jump being the last return): the 21-bar ratio passes a bound of 1
        let mut rets = zigzag(300, 0.0, 0.001);
        rets.push(0.05);
        let c = path(&rets);
        let r = read(&c, &p(&[21], 60, 1.0)).unwrap();
        assert!(r.horizons[0].raw > 1.0, "{:?}", r.horizons);
        assert_eq!(r.horizons[0].ratio, 1.0);
        assert_eq!(r.score, 100);
        assert_eq!(r.horizons[0].score, 100);
        let r = read(&c, &p(&[21], 60, 10.0)).unwrap();
        assert!(r.horizons[0].ratio < 10.0 && r.score < 100);
    }

    #[test]
    fn nothing_after_the_last_close_is_read() {
        let pr = Params::default();
        let rets = zigzag(500, 0.001, 0.01);
        let full = path(&rets);
        let at = 400;
        let before = read(&full[..at], &pr).unwrap();
        // what follows the cut, however wild, changes nothing at the cut
        let mut other = full.clone();
        for c in other.iter_mut().skip(at) {
            *c *= 3.0;
        }
        assert_eq!(read(&other[..at], &pr).unwrap(), before);
        // and the EWMA at the cut uses the returns up to it only
        let r: Vec<f64> = full.windows(2).map(|w| (w[1] / w[0]).ln()).collect();
        assert!((ewma_vol(&r[..at - 1], 60).unwrap() * 100.0 - before.daily_vol_pct).abs() < 1e-12);
    }

    #[test]
    fn todays_bar_is_left_out() {
        let tz = "America/New_York";
        let ny = |y, m, d, h| chrono_tz::America::New_York.with_ymd_and_hms(y, m, d, h, 0, 0).unwrap().with_timezone(&Utc).timestamp();
        let bar = |t, c| Bar { t, o: c, h: c, l: c, c, v: 0.0 };
        let bars = vec![bar(ny(2026, 12, 7, 9), 10.0), bar(ny(2026, 12, 8, 9), 11.0), bar(ny(2026, 12, 9, 9), 12.0)];
        // 9 Dec, 15:00 in New York: the session under way is the 9th
        let now = chrono_tz::America::New_York.with_ymd_and_hms(2026, 12, 9, 15, 0, 0).unwrap().with_timezone(&Utc);
        let today = exchange_today(tz, now);
        assert_eq!(today, NaiveDate::from_ymd_opt(2026, 12, 9).unwrap());
        let c = past_closes(&bars, tz, today);
        assert_eq!(c.iter().map(|x| x.1).collect::<Vec<_>>(), vec![10.0, 11.0]);
        // a later bar of the same day replaces the earlier one; zero closes are dropped
        let bars = vec![bar(ny(2026, 12, 7, 9), 10.0), bar(ny(2026, 12, 7, 16), 10.5), bar(ny(2026, 12, 8, 9), 0.0)];
        assert_eq!(past_closes(&bars, tz, today), vec![(NaiveDate::from_ymd_opt(2026, 12, 7).unwrap(), 10.5)]);
    }

    #[test]
    fn short_or_bad_series_are_refused() {
        let pr = Params::default();
        let c = path(&zigzag(200, 0.001, 0.01));
        assert_eq!(read(&c, &pr), Err(NoRead::TooShort { have: 201, need: 253 }));
        let mut c = path(&zigzag(300, 0.001, 0.01));
        c[10] = 0.0;
        assert_eq!(read(&c, &pr), Err(NoRead::BadPrice));
        assert_eq!(read(&vec![5.0; 300], &pr), Err(NoRead::Flat));
    }

    #[test]
    fn parameters_from_the_settings() {
        assert_eq!(Params::from_json(&Value::Null), Params::default());
        let q = Params::from_json(&json!({ "horizons": [63, 10, 63, 0, -5, "x"], "volWindow": 30, "bound": 3 }));
        assert_eq!(q, p(&[10, 63], 30, 3.0));
        let q = Params::from_json(&json!({ "horizons": [], "volWindow": 1, "bound": -1 }));
        assert_eq!(q, Params::default());
        assert_eq!(Params::default().closes_needed(), 253);
        assert_eq!(Params::default().range(), "2y");
        assert_eq!(p(&[504], 60, 2.0).range(), "5y");
    }
}
