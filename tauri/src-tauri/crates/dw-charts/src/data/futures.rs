//! Order flow, chantier E: one futures symbol's statistics for the liquidation heatmap (the Qt app's
//! src/charts/data/FuturesStats, open interest and long / short ratio parts), and the heatmap's picture.
//!   open interest, 5 min   /futures/data/openInterestHist             Binance keeps 30 days: fetched from the last stored
//!   long/short accounts    /futures/data/globalLongShortAccountRatio  point (or 29.5 days back), windows of 500 periods,
//!                                                                     then again every 5 minutes.
//! Files: <data>/charts/futures/<SYMBOL>/{oi5m,ratio5m}.dat (the Qt app's record files: "DWFS" header, version 1, record
//! size, kind; records { i64 timeMs, f64, f64 }), so the history grows past Binance's 30 days while Deepwater runs.
//! Requests go one at a time through dw_core::net; an error waits (1 s … 5 min; 429: a minute, 418: ten minutes).
use super::fetch;
use crate::core::flow::heatmap::{colour_at, contrast_of, encode_qty, palette, ramp, HATCH, NO_DATA};
use crate::core::flow::liquidation::{binance_brackets, run_liq, LiqParams};
use crate::core::types::Bar;
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

const FIVE_MIN: i64 = 300_000;
const PAGE: i64 = 500;
const KEPT_BY_BINANCE: i64 = (29.5 * 86400.0 * 1000.0) as i64;

#[derive(Default)]
struct Stats {
    oi: Vec<(i64, f64, f64)>,
    ratio: Vec<(i64, f64, f64)>,
    caught_up: bool,
    error: String,
    started: bool,
    used: i64,
}
fn all() -> &'static Mutex<HashMap<String, Arc<Mutex<Stats>>>> {
    static S: OnceLock<Mutex<HashMap<String, Arc<Mutex<Stats>>>>> = OnceLock::new();
    S.get_or_init(Default::default)
}
fn now_ms() -> i64 { chrono::Utc::now().timestamp_millis() }
fn dir(symbol: &str) -> PathBuf { dw_core::paths::data("charts/futures").join(symbol) }

fn header(kind: u32) -> [u8; 16] {
    let mut h = [0u8; 16];
    h[0..4].copy_from_slice(b"DWFS");
    h[4..8].copy_from_slice(&1u32.to_le_bytes());
    h[8..12].copy_from_slice(&24u32.to_le_bytes());
    h[12..16].copy_from_slice(&kind.to_le_bytes());
    h
}
fn load(path: &PathBuf, kind: u32) -> Vec<(i64, f64, f64)> {
    let mut b = vec![];
    if std::fs::File::open(path).and_then(|mut f| f.read_to_end(&mut b)).is_err() || b.len() < 16 || b[0..16] != header(kind) {
        return vec![];
    }
    b[16..].chunks_exact(24).map(|c| (i64::from_le_bytes(c[0..8].try_into().unwrap()), f64::from_le_bytes(c[8..16].try_into().unwrap()), f64::from_le_bytes(c[16..24].try_into().unwrap()))).collect()
}
fn append(path: &PathBuf, kind: u32, recs: &[(i64, f64, f64)]) {
    let _ = std::fs::create_dir_all(path.parent().unwrap());
    let mut h = [0u8; 16];
    let fresh = std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut h)).is_err() || h != header(kind);
    let f = if fresh { std::fs::File::create(path) } else { std::fs::OpenOptions::new().append(true).open(path) };
    let Ok(mut f) = f else { return };
    if fresh && f.write_all(&header(kind)).is_err() {
        return;
    }
    let mut buf = Vec::with_capacity(recs.len() * 24);
    for r in recs {
        buf.extend_from_slice(&r.0.to_le_bytes());
        buf.extend_from_slice(&r.1.to_le_bytes());
        buf.extend_from_slice(&r.2.to_le_bytes());
    }
    let _ = f.write_all(&buf);
}

/// The statistics of a symbol (started on first use; kept for the session).
fn acquire(symbol: &str) -> Arc<Mutex<Stats>> {
    let s = all().lock().entry(symbol.to_string()).or_default().clone();
    {
        let mut st = s.lock();
        st.used = now_ms();
        if !st.started {
            st.started = true;
            st.oi = load(&dir(symbol).join("oi5m.dat"), 1);
            st.ratio = load(&dir(symbol).join("ratio5m.dat"), 2);
            tokio::spawn(collect(symbol.to_string(), s.clone()));
        }
    }
    s
}

async fn collect(symbol: String, s: Arc<Mutex<Stats>>) {
    let mut fails = 0u32;
    loop {
        let mut all_caught_up = true;
        for kind in [1u32, 2] {
            let last = { let st = s.lock(); (if kind == 1 { &st.oi } else { &st.ratio }).last().map(|p| p.0) };
            let start = last.map(|t| t + 1).unwrap_or(0).max(now_ms() - KEPT_BY_BINANCE);
            if now_ms() - start < FIVE_MIN {
                continue;
            }
            all_caught_up = false;
            let path = if kind == 1 { "/futures/data/openInterestHist" } else { "/futures/data/globalLongShortAccountRatio" };
            let url = format!("https://fapi.binance.com{path}?symbol={symbol}&period=5m&limit={PAGE}&startTime={start}&endTime={}", start + PAGE * FIVE_MIN - 1);
            let host = fetch::host_of(&url);
            let rep = fetch::send(dw_core::net::Request::get(&url).no_store().stale_on_error(false).timeout_ms(fetch::timeout_ms())).await;
            fetch::note_host_result(&host, &rep);
            if !(200..300).contains(&rep.status) {
                let wait = match rep.status { 429 => 60_000, 418 => 600_000, _ => 300_000u64.min(1000u64 << fails.min(8)) };
                s.lock().error = if rep.status > 0 { format!("{host} returned HTTP {}", rep.status) } else { format!("{host} couldn't be reached ({})", rep.error) };
                fails += 1;
                tokio::time::sleep(Duration::from_millis(wait)).await;
                continue;
            }
            fails = 0;
            let v: Value = serde_json::from_slice(&rep.body).unwrap_or(Value::Null);
            let num = |x: &Value| x.as_str().and_then(|s| s.parse::<f64>().ok()).or_else(|| x.as_f64()).unwrap_or(f64::NAN);
            let mut pts: Vec<(i64, f64, f64)> = v.as_array().map(|a| a.iter().filter_map(|o| {
                let t = o["timestamp"].as_i64()?;
                let (a1, b1) = if kind == 1 { (num(&o["sumOpenInterest"]), num(&o["sumOpenInterestValue"])) } else { (num(&o["longShortRatio"]), num(&o["longAccount"])) };
                (t > 0 && a1.is_finite()).then_some((t, a1, b1))
            }).collect()).unwrap_or_default();
            pts.sort_by_key(|p| p.0);
            let added: Vec<(i64, f64, f64)> = {
                let mut st = s.lock();
                st.error.clear();
                let series = if kind == 1 { &mut st.oi } else { &mut st.ratio };
                let after = series.last().map(|p| p.0).unwrap_or(i64::MIN);
                let new: Vec<_> = pts.into_iter().filter(|p| p.0 > after).collect();
                series.extend(new.iter().copied());
                new
            };
            if !added.is_empty() {
                append(&dir(&symbol).join(if kind == 1 { "oi5m.dat" } else { "ratio5m.dat" }), kind, &added);
            } else if start + PAGE * FIVE_MIN < now_ms() {
                // an empty window in the past (Binance's gap): go on after it
                let mut st = s.lock();
                let series = if kind == 1 { &mut st.oi } else { &mut st.ratio };
                if series.is_empty() || series.last().unwrap().0 < start {
                    series.push((start + PAGE * FIVE_MIN - 1, f64::NAN, f64::NAN));
                }
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        if all_caught_up {
            s.lock().caught_up = true;
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
        // nobody asked for an hour: stop (the next use starts it again)
        if now_ms() - s.lock().used > 3_600_000 {
            s.lock().started = false;
            return;
        }
    }
}

/// The liquidation heatmap of the visible bars and prices: { symbol, tf seconds, bars, inputs, from / to (bar indexes
/// on screen), priceLo, priceHi, rowsOut } → one byte per cell (0 transparent, 1…253 the ramp) over cols = visible bars
/// × rows = rowsOut price rows (top first), the 256 colours, and the legend's status.
pub fn frame(a: &Value) -> Result<Value, String> {
    let chart = a["symbol"].as_str().unwrap_or("");
    let symbol = chart.strip_prefix("BINANCE:").unwrap_or(chart).trim_end_matches(".P").to_string();
    if symbol.is_empty() || !chart.starts_with("BINANCE:") {
        return Err("The liquidation heatmap needs a Binance crypto chart (it reads Binance USD-M statistics)".into());
    }
    let bars: Vec<Bar> = serde_json::from_value(a["bars"].clone()).unwrap_or_default();
    let tf_sec = a["tfSeconds"].as_f64().unwrap_or(60.0).max(1.0);
    let inp = &a["inputs"];
    let s = acquire(&symbol);
    let (oi, ratio, err) = {
        let st = s.lock();
        (st.oi.iter().filter(|p| p.1.is_finite()).map(|p| (p.0, p.1)).collect::<Vec<_>>(), st.ratio.iter().filter(|p| p.1.is_finite()).map(|p| (p.0, p.1)).collect::<Vec<_>>(), st.error.clone())
    };
    if oi.is_empty() {
        return Ok(json!({ "ready": false, "status": if err.is_empty() { "loading open interest…".to_string() } else { err } }));
    }
    let mix = inp["leverage"].as_str().unwrap_or("Standard (5–100×)");
    let mut p = LiqParams::default();
    if mix.starts_with("High") {
        p.leverages = vec![(25.0, 0.25), (50.0, 0.35), (75.0, 0.20), (100.0, 0.12), (125.0, 0.08)];
    } else if mix.starts_with("Low") {
        p.leverages = vec![(2.0, 0.30), (3.0, 0.25), (5.0, 0.25), (10.0, 0.15), (20.0, 0.05)];
    }
    p.position_notional = inp["notional"].as_f64().unwrap_or(10000.0).max(10.0);
    p.brackets = binance_brackets(&symbol);
    p.candle_bias = inp["bias"].as_f64().unwrap_or(0.0).clamp(-1.0, 1.0);
    let bar_ms = (tf_sec * 1000.0) as i64;
    let hours = inp["halfLife"].as_f64().unwrap_or(0.0).max(0.0);
    p.decay_half_life_bars = if hours > 0.0 { hours * 3_600_000.0 / bar_ms as f64 } else { 0.0 };
    p.consume = inp["consume"].as_f64().unwrap_or(100.0).clamp(0.0, 100.0) / 100.0;
    let rows = inp["rows"].as_f64().unwrap_or(800.0).clamp(100.0, 2000.0) as i32;
    let use_ratio = inp["ratio"].as_str() != Some("50/50");
    let (m, open_ms, known) = run_liq(&bars, bar_ms, now_ms(), &oi, &ratio, &p, 3000, rows, use_ratio);
    if m.bars == 0 {
        return Ok(json!({ "ready": false, "status": "computing…" }));
    }
    if known == 0 {
        return Ok(json!({ "ready": false, "status": "no open interest for these bars (Binance keeps 30 days)" }));
    }
    let mut status = "estimate".to_string();
    if (known as i32) < m.bars {
        status += &format!(" · open interest on {} of {} bars", known, m.bars);
    }
    // the cells on screen: bars [from, to] of the chart (by time), prices [lo, hi] in rowsOut rows
    let side = inp["side"].as_str().unwrap_or("Both");
    let (want_l, want_s) = (side != "Shorts", side != "Longs");
    let (plo, phi) = (a["priceLo"].as_f64().unwrap_or(0.0), a["priceHi"].as_f64().unwrap_or(0.0));
    let rows_out = a["rowsOut"].as_u64().unwrap_or(400).clamp(10, 1500) as usize;
    let t0 = a["fromTime"].as_i64().unwrap_or(0) * 1000;
    let t1 = a["toTime"].as_i64().unwrap_or(i64::MAX / 2000) * 1000;
    let c0 = open_ms.partition_point(|&t| t < t0);
    let c1 = open_ms.partition_point(|&t| t <= t1);
    if c1 <= c0 || !(phi > plo) {
        return Ok(json!({ "ready": false, "status": status }));
    }
    let cols = c1 - c0;
    let g = m.grid;
    let r = g.rows as usize;
    let mut codes = vec![NO_DATA; cols * rows_out];
    for (ci, c) in (c0..c1).enumerate() {
        let (lc, sc) = (&m.long_cols[c * r..(c + 1) * r], &m.short_cols[c * r..(c + 1) * r]);
        for y in 0..rows_out {
            let top = phi - (phi - plo) * y as f64 / rows_out as f64;
            let bot = phi - (phi - plo) * (y + 1) as f64 / rows_out as f64;
            let r0 = ((bot - g.price_low) / g.row_height).floor() as i64;
            let r1 = ((top - g.price_low) / g.row_height).floor() as i64;
            if r1 < 0 || r0 >= r as i64 {
                continue;
            }
            let mut best = 0f32;
            for k in r0.max(0)..=r1.min(r as i64 - 1) {
                let v = (if want_l { lc[k as usize] } else { 0.0 }) + (if want_s { sc[k as usize] } else { 0.0 });
                best = best.max(v);
            }
            codes[y * cols + ci] = if best > 0.0 { encode_qty(best as f64).min(HATCH - 1) } else { NO_DATA };
        }
    }
    let mut hist = vec![0u32; 65536];
    for &c in &codes {
        if c != NO_DATA {
            hist[c as usize] += 1;
        }
    }
    let low_pct = inp["low"].as_f64().unwrap_or(60.0).clamp(0.0, 99.0);
    let high_pct = inp["high"].as_f64().unwrap_or(99.5).clamp(low_pct + 0.1, 100.0);
    let (lo, hi) = contrast_of(&hist, low_pct, high_pct);
    let pal = palette(match inp["palette"].as_str().unwrap_or("Thermal") { "Deep" => "Deep", "Mono" => "Mono", _ => "Thermal" });
    let idx: Vec<u8> = codes.iter().map(|&c| ramp(c, lo, hi, false, 1.0).map(|t| 1 + (t * 252.0).round() as u8).unwrap_or(0)).collect();
    let colours: Vec<u32> = (0..256u32).map(|k| if k == 0 || k >= 254 { 0 } else { colour_at(&pal, (k - 1) as f64 / 252.0, 1.0) }).collect();
    use base64::Engine as _;
    Ok(json!({
        "ready": true, "status": status, "t0": open_ms[c0] / 1000, "t1": open_ms[c1 - 1] / 1000, "priceLo": plo, "priceHi": phi, "cols": cols, "rows": rows_out,
        "idx": base64::engine::general_purpose::STANDARD.encode(&idx), "colours": colours,
    }))
}
