//! Data › Technical data as backtest bars and recorded footprint (port of src/technicaldata/TechnicalDataBars, plus what
//! the Charts back end needs to read the footprint archive of older days). Reads only; any thread.
use super::footprint::{self as fp, Minute};
use super::store::store;
use super::types::*;
use dw_charts::core::flow::footprint::FootprintCandle;
use dw_charts::core::flow::ticks::TickScale;
use dw_charts::core::Bar;

fn to_bars(k: &[Kline]) -> Vec<Bar> {
    k.iter().map(|x| Bar { time: x.t, open: x.o, high: x.h, low: x.l, close: x.c, volume: x.v }).collect()
}

/// The pair Technical data records for a symbol, else empty: "BTCUSDT", "binance:btcusdt", "BTC/USDT" →
/// BINANCE:BTCUSDT; "EURUSD", "EUR/USD", "FX:EURUSD", "OANDA:EURUSD" → DUKASCOPY:EURUSD. Another exchange's crypto is
/// not Binance's market: empty.
pub fn stored_market(symbol: &str) -> String {
    let s: String = symbol.trim().to_uppercase().chars().filter(|c| *c != '/' && *c != '-' && *c != '_').collect();
    let pairs = store().pairs();
    if let Some((ex, t)) = s.split_once(':') {
        if ex == "BINANCE" {
            return if pairs.contains(&s) { s } else { String::new() };
        }
        if ["DUKASCOPY", "FX", "FOREX", "OANDA", "FXCM", "FX_IDC"].contains(&ex) {
            let k = format!("DUKASCOPY:{t}");
            return if pairs.contains(&k) { k } else { String::new() };
        }
        return String::new();
    }
    for prefix in ["BINANCE:", "DUKASCOPY:"] {
        let k = format!("{prefix}{s}");
        if pairs.contains(&k) {
            return k;
        }
    }
    String::new()
}
/// where a pair's bars come from, for a sentence
pub fn source_of(market: &str) -> &'static str {
    if market.starts_with("DUKASCOPY:") {
        "Dukascopy bid prices"
    } else {
        "Binance spot"
    }
}
/// The bar length in seconds when it is one of Technical data's timeframes, else 0.
pub fn stored_timeframe(seconds: i32) -> i32 {
    if timeframes().iter().any(|t| t.seconds == seconds) {
        seconds
    } else {
        0
    }
}
pub fn stored_count(market: &str, tf: i32) -> i64 {
    if market.is_empty() || tf == 0 {
        0
    } else {
        store().state(market, tf).count
    }
}
/// the newest `max` closed bars, oldest first
pub fn newest_bars(market: &str, tf: i32, max: i64) -> Vec<Bar> {
    let s = store().state(market, tf);
    if s.count == 0 || max <= 0 {
        return vec![];
    }
    to_bars(&store().before(market, tf, s.last + 1, max))
}
/// Lower-timeframe bars for the bar magnifier over the test bars: the finest stored timeframe below tf that covers
/// [bars.first, bars.last + tf) in at most max_bars bars. Empty when none fits. Also the name of the one used.
pub fn magnifier_bars(market: &str, tf: i32, bars: &[Bar], max_bars: i64) -> (Vec<Bar>, String) {
    if bars.is_empty() {
        return (vec![], String::new());
    }
    let from = bars[0].time;
    let to = bars.last().unwrap().time + tf as i64 - 1;
    let st = store();
    // finest first; a timeframe whose stored history covers the whole test wins over a finer one still being collected
    let mut partial = 0;
    for whole in [true, false] {
        for t in timeframes() {
            if t.seconds >= tf {
                break;
            }
            if !whole && t.seconds != partial {
                continue;
            }
            let s = st.state(market, t.seconds);
            if s.count == 0 || (to - from) as f64 / t.seconds as f64 > max_bars as f64 {
                continue;
            }
            let covers = s.first < from + tf as i64 && s.last + t.seconds as i64 > bars.last().unwrap().time;
            if whole && !covers {
                if partial == 0 {
                    partial = t.seconds;
                }
                continue;
            }
            return (to_bars(&st.range(market, t.seconds, from, to, -1)), t.name.to_string());
        }
    }
    (vec![], String::new())
}

/// The recorded 1-minute footprint of a pair's market ("spot" / "perp") with open times in [from, to) (Unix s), from the
/// days the archive collector stored (fp_days). For Charts' footprint of older days (its live stream covers only the
/// recent trades) and the agents.
pub fn recorded_footprint(market: &str, venue: &str, from: i64, to: i64) -> Vec<Minute> {
    let st = store();
    let days: Vec<i64> = st.footprint_days(market, venue).into_iter().map(|d| d.day).filter(|d| *d + 86400 > from && *d < to).collect();
    let mut out = vec![];
    for d in days {
        if let Some(ms) = fp::decode_day(&st.footprint_data(market, venue, d), d) {
            out.extend(ms.into_iter().filter(|m| m.t >= from && m.t < to));
        }
    }
    out
}
/// The same as footprint candles of tf seconds (a whole number of minutes, at most a day) on a market's own tick grid
/// (tick_candle): what Charts draws. Bars are aligned on multiples of tf from midnight UTC.
pub fn recorded_footprint_candles(market: &str, venue: &str, tf: i32, from: i64, to: i64, ticks: &TickScale) -> Vec<FootprintCandle> {
    let tf = (tf.max(60) / 60 * 60) as i64;
    let mut out: Vec<FootprintCandle> = vec![];
    let mut cur: Option<(i64, Minute)> = None;
    for m in recorded_footprint(market, venue, from, to) {
        let b = m.t - m.t.rem_euclid(tf);
        match &mut cur {
            Some((t, acc)) if *t == b => fp::merge(acc, &m),
            _ => {
                if let Some((_, acc)) = cur.take() {
                    out.push(fp::tick_candle(&acc, ticks));
                }
                cur = Some((b, m));
            }
        }
    }
    if let Some((t, acc)) = cur {
        let mut c = fp::tick_candle(&acc, ticks);
        c.start_ms = t * 1000;
        out.push(c);
    }
    for c in out.iter_mut() {
        c.start_ms -= c.start_ms.rem_euclid(tf * 1000);
    }
    out
}
