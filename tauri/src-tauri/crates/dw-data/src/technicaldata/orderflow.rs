//! Data › Technical data → machine learning (port of src/technicaldata/OrderFlowFeatures): the values of one bar of a pair
//! from what the pair records besides its bars, all scale-free, each known at the bar's close and never after it:
//!   footprint, per market recorded (fp_spot_…, fp_perp_…), from the bar's own minutes merged: delta_pct, poc_dist,
//!     va_width, va_pos, imb_buy/_sell, stack_buy/_sell, low_delta_pct, high_delta_pct, open_delta_pct;
//!     fp_perp_vol_ratio (the perpetual's volume / the pair's own spot volume)
//!   book depth (the USD-M perpetual), the last snapshot before the close (at most 5 minutes old): depth_imb_02 / _1 /
//!     _5, depth_bid1_chg / _ask1_chg
//!   open interest, the last row before the close (at most 10 minutes old): oi_chg_pct, oi_top_pos_ls, oi_accounts_ls,
//!     oi_taker_ratio
//! A bar is covered when every family the pair records has its values there. Timeframes of fixed length up to a day.
use super::footprint::{self as fp, Minute};
use super::perp::{self, DepthSample, OiRow};
use super::spec::spec_from_json;
use super::store::Store;
use std::collections::{HashMap, HashSet};

const FP_COLS: [&str; 11] = ["delta_pct", "poc_dist", "va_width", "va_pos", "imb_buy", "imb_sell", "stack_buy", "stack_sell", "low_delta_pct", "high_delta_pct", "open_delta_pct"];
fn day_of(t: i64) -> i64 {
    t - t.rem_euclid(86400)
}

pub struct OrderFlowFeatures<'a> {
    store: &'a Store,
    pair: String,
    tf: i64,
    venues: Vec<String>,
    depth: bool,
    oi: bool,
    cols: Vec<String>,
    fp_days: [HashSet<i64>; 2],
    depth_days: HashSet<i64>,
    oi_days: HashSet<i64>,
    fp_cache: HashMap<String, Vec<Minute>>,
    depth_cache: HashMap<i64, Vec<DepthSample>>,
    oi_cache: HashMap<i64, Vec<OiRow>>,
}

/// fp_…, depth_…, oi_…: the order flow's columns
pub fn is_column(name: &str) -> bool {
    name.starts_with("fp_") || name.starts_with("depth_") || name.starts_with("oi_")
}

impl<'a> OrderFlowFeatures<'a> {
    pub fn new(store: &'a Store, pair: &str, tf_seconds: i32) -> Self {
        let mut s = OrderFlowFeatures {
            store,
            pair: pair.to_string(),
            tf: tf_seconds as i64,
            venues: vec![],
            depth: false,
            oi: false,
            cols: vec![],
            fp_days: [HashSet::new(), HashSet::new()],
            depth_days: HashSet::new(),
            oi_days: HashSet::new(),
            fp_cache: HashMap::new(),
            depth_cache: HashMap::new(),
            oi_cache: HashMap::new(),
        };
        if !pair.starts_with("BINANCE:") || tf_seconds <= 0 || tf_seconds > 86400 || 86400 % tf_seconds != 0 {
            return s;
        }
        let spec = spec_from_json(&store.pair_spec(pair));
        for v in &spec.footprint {
            if v != "spot" && v != "perp" {
                continue;
            }
            s.venues.push(v.clone());
            for c in FP_COLS {
                s.cols.push(format!("fp_{v}_{c}"));
            }
            for d in store.footprint_days(pair, v) {
                s.fp_days[if v == "spot" { 0 } else { 1 }].insert(d.day);
            }
        }
        if s.venues.iter().any(|v| v == "perp") {
            s.cols.push("fp_perp_vol_ratio".into());
        }
        s.depth = spec.depth;
        if s.depth {
            s.cols.extend(["depth_imb_02", "depth_imb_1", "depth_imb_5", "depth_bid1_chg", "depth_ask1_chg"].map(String::from));
            for d in store.archive_days(pair, "depth") {
                s.depth_days.insert(d.day);
            }
        }
        s.oi = spec.open_interest;
        if s.oi {
            s.cols.extend(["oi_chg_pct", "oi_top_pos_ls", "oi_accounts_ls", "oi_taker_ratio"].map(String::from));
            for d in store.archive_days(pair, "oi") {
                s.oi_days.insert(d.day);
            }
        }
        s
    }
    /// the pair records something and the timeframe suits
    pub fn available(&self) -> bool {
        !self.cols.is_empty()
    }
    pub fn columns(&self) -> &[String] {
        &self.cols
    }
    fn fp_day(&mut self, venue: &str, day: i64) -> Option<&Vec<Minute>> {
        if !self.fp_days[if venue == "spot" { 0 } else { 1 }].contains(&day) {
            return None;
        }
        let key = format!("{venue}{day}");
        if !self.fp_cache.contains_key(&key) {
            if self.fp_cache.len() > 6 {
                self.fp_cache.clear(); // a table goes forward: a few days are enough
            }
            let ms = fp::decode_day(&self.store.footprint_data(&self.pair, venue, day), day).unwrap_or_default();
            self.fp_cache.insert(key.clone(), ms);
        }
        self.fp_cache.get(&key)
    }
    fn depth_day(&mut self, day: i64) -> Option<&Vec<DepthSample>> {
        if !self.depth_days.contains(&day) {
            return None;
        }
        if !self.depth_cache.contains_key(&day) {
            if self.depth_cache.len() > 4 {
                self.depth_cache.clear();
            }
            let s = perp::decode_depth(&self.store.depth_data(&self.pair, day), day).unwrap_or_default();
            self.depth_cache.insert(day, s);
        }
        self.depth_cache.get(&day)
    }
    fn oi_day(&mut self, day: i64) -> Option<&Vec<OiRow>> {
        if !self.oi_days.contains(&day) {
            return None;
        }
        if !self.oi_cache.contains_key(&day) {
            if self.oi_cache.len() > 4 {
                self.oi_cache.clear();
            }
            let rows = self.store.open_interest(&self.pair, day, day + 86400);
            self.oi_cache.insert(day, rows);
        }
        self.oi_cache.get(&day)
    }
    // the last snapshot with time < t (or ≤ t), looking in t's day then the day before
    fn depth_at(&mut self, t: i64, inclusive: bool) -> Option<DepthSample> {
        let d0 = day_of(if inclusive { t } else { t - 1 });
        for day in [d0, d0 - 86400] {
            let Some(v) = self.depth_day(day) else { continue };
            let i = v.partition_point(|x| if inclusive { x.t <= t } else { x.t < t });
            if i > 0 {
                return Some(v[i - 1]);
            }
        }
        None
    }
    fn oi_at(&mut self, t: i64, inclusive: bool) -> Option<OiRow> {
        let d0 = day_of(if inclusive { t } else { t - 1 });
        for day in [d0, d0 - 86400] {
            let Some(v) = self.oi_day(day) else { continue };
            let i = v.partition_point(|x| if inclusive { x.t <= t } else { x.t < t });
            if i > 0 {
                return Some(v[i - 1]);
            }
        }
        None
    }

    /// The bar opening at bar_time (Unix s); close and volume from the pair's own bar. None: not covered.
    pub fn row(&mut self, bar_time: i64, close: f64, volume: f64) -> Option<Vec<f64>> {
        if !self.available() || !(close > 0.0) {
            return None;
        }
        let mut v: Vec<f64> = Vec::with_capacity(self.cols.len());
        let end = bar_time + self.tf;
        let mut perp_volume = f64::NAN;
        for venue in self.venues.clone() {
            let day = self.fp_day(&venue, day_of(bar_time))?.clone();
            let mut bar = Minute::default();
            let mut i = day.partition_point(|m| m.t < bar_time);
            // the bar's opening minute: its delta / its volume; 0 when no trade in that minute
            let mut open_delta = 0.0;
            if i < day.len() && day[i].t == bar_time && day[i].volume() > 0.0 {
                open_delta = day[i].delta() / day[i].volume() * 100.0;
            }
            while i < day.len() && day[i].t < end {
                fp::merge(&mut bar, &day[i]);
                i += 1;
            }
            let vol = bar.volume();
            if bar.trades == 0 || !(vol > 0.0) {
                return None;
            }
            if venue == "perp" {
                perp_volume = vol;
            }
            let s = fp::stats_of(&bar);
            let width = s.va_high - s.va_low;
            // the bar's lowest and highest quarter of levels
            let n = bar.levels.len();
            let q = 1usize.max((n + 3) / 4);
            let (mut low_delta, mut high_delta) = (0.0, 0.0);
            for k in 0..n {
                let d = bar.levels[k].ask as f64 - bar.levels[k].bid as f64;
                if k < q {
                    low_delta += d;
                }
                if k + q >= n {
                    high_delta += d;
                }
            }
            v.push(bar.delta() / vol * 100.0);
            v.push((close / s.poc - 1.0) * 100.0);
            v.push(width / close * 100.0);
            v.push(if width > 0.0 { ((close - s.va_low) / width).clamp(0.0, 1.0) } else { 0.5 });
            v.push(s.buy_imbalances as f64);
            v.push(s.sell_imbalances as f64);
            v.push(s.buy_stacks as f64);
            v.push(s.sell_stacks as f64);
            v.push(low_delta / vol * 100.0);
            v.push(high_delta / vol * 100.0);
            v.push(open_delta);
        }
        if self.venues.iter().any(|x| x == "perp") {
            if !(volume > 0.0) {
                return None;
            }
            v.push(perp_volume / volume);
        }
        if self.depth {
            let now = self.depth_at(end, false)?;
            let then = self.depth_at(bar_time, true)?;
            if end - now.t > 300 || bar_time - then.t > 300 {
                return None;
            }
            for band in [6usize, 7, 11] {
                let x = perp::imbalance(&now, band);
                if !x.is_finite() {
                    return None;
                }
                v.push(x * 100.0);
            }
            let chg = |a: f32, b: f32| if a.is_finite() && b.is_finite() && b > 0.0 { (a as f64 / b as f64 - 1.0) * 100.0 } else { f64::NAN };
            let bid = chg(now.depth[4], then.depth[4]);
            let ask = chg(now.depth[7], then.depth[7]); // −1 % and +1 %
            if !bid.is_finite() || !ask.is_finite() {
                return None;
            }
            v.push(bid);
            v.push(ask);
        }
        if self.oi {
            let now = self.oi_at(end, false)?;
            let then = self.oi_at(bar_time, true)?;
            if end - now.t > 600 || bar_time - then.t > 600 || !(then.oi > 0.0) {
                return None;
            }
            v.push((now.oi / then.oi - 1.0) * 100.0);
            v.push(now.top_positions);
            v.push(now.accounts);
            v.push(now.taker_ratio);
        }
        if v.iter().any(|x| !x.is_finite()) {
            return None;
        }
        Some(v)
    }
}
