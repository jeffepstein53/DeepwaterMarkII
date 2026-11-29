//! RPC methods `technicaldata.*` (typed wrappers: ui/api/technicaldata.ts).
use super::footprint::{self as fp, level_candle, level_low, level_of, stats_of};
use super::spec::*;
use super::types::*;
use super::{archive, bars, dukascopy, perp, services, store};
use anyhow::Result;
use dw_charts::core::flow::footprint::{analyze, FootprintParams, FootprintView};
use dw_core::Registry;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct MarketArg {
    market: String,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct BarsArg {
    market: String,
    tf: i32,
    limit: i64,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct SeriesArg {
    market: String,
    tf: i32,
    from: i64,
    to: i64,
    limit: i64,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct PausedArg {
    market: String,
    paused: bool,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct SpecArg {
    market: String,
    spec: Value,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct CheckArg {
    id: String,
    params: serde_json::Map<String, Value>,
    tfs: Vec<i32>,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct SymbolArg {
    symbol: String,
    /// the settings of a pair already recorded: Binance is asked all the same (its pair, trading, first bar)
    recorded: bool,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct DayArg {
    market: String,
    venue: String,
    /// Unix s, midnight; 0 = the newest stored
    day: i64,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct MinuteArg {
    market: String,
    venue: String,
    day: i64,
    t: i64,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RangeArg {
    market: String,
    venue: String,
    from: i64,
    to: i64,
}

fn blocking<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> impl std::future::Future<Output = Result<R>> {
    async move { tokio::task::spawn_blocking(f).await.map_err(|e| anyhow::anyhow!("{e}")) }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    #[serde(flatten)]
    p: super::collector::Progress,
    ind: IndState,
    /// holes, missing bars, holes not asked again yet
    holes: [i64; 3],
    rev: u64,
}

fn view(market: &str) -> Value {
    let st = store();
    let s = services();
    let pairs: Vec<Value> = st
        .pairs()
        .into_iter()
        .map(|p| {
            let mark = if st.cancelled(&p) { " ✕" } else if st.pair_paused(&p) { " ⏸" } else { "" };
            json!({ "market": p, "label": format!("{}{}", binance_symbol(&p), mark) })
        })
        .collect();
    let spec = spec_from_json(&st.pair_spec(market));
    let fx = dukascopy::is_forex(market);
    let collecting = if fx { s.forex.started() } else { s.collector.started() };
    let progress = if fx { s.forex.progress() } else { s.collector.progress() };
    let rows: Vec<Row> = progress
        .into_iter()
        .filter(|r| r.market == market)
        .map(|p| {
            let mut h = [0i64; 3];
            for g in st.gaps(market, p.seconds) {
                h[0] += 1;
                h[1] += g.missing;
                h[2] += (!g.checked) as i64;
            }
            Row { ind: st.ind_state(market, p.seconds), holes: h, rev: st.rev(&format!("{market}|{}", p.seconds)), p }
        })
        .collect();
    let archives: Vec<archive::Progress> = s.archive.progress().into_iter().filter(|r| r.market == market).collect();
    let mut jobs: Vec<String> = vec![];
    if !s.collector.status().is_empty() {
        jobs.push(dw_core::i18n::trf("data", "Download: %1", &[&s.collector.status()]));
    }
    if !s.forex.status().is_empty() {
        jobs.push(dw_core::i18n::trf("data", "Download: %1", &[&s.forex.status()]));
    }
    if !s.indicators.status().is_empty() {
        jobs.push(s.indicators.status());
    }
    json!({
        "pairs": pairs,
        "allPaused": st.all_paused(),
        "market": market,
        "spec": spec_to_json(&spec),
        "forex": fx,
        "columns": columns_of(&spec).len(),
        "warmup": warmup_of(&spec),
        "pairPaused": st.pair_paused(market),
        "cancelled": st.cancelled(market),
        "busy": st.busy(market),
        "paused": st.is_paused(market),
        "collecting": collecting,
        "rows": rows,
        "archives": archives,
        "archiveCollecting": s.archive.started(),
        "liveStarted": super::live::live().started(),
        "jobs": jobs,
        "fileBytes": st.file_bytes(),
        "archiveRev": st.rev(&format!("{market}|archive")),
    })
}

fn bars_of(market: &str, tf: i32, limit: i64) -> Value {
    let st = store();
    let bars = st.last(market, tf, if limit > 0 { limit } else { 300 });
    let ind = if bars.is_empty() { vec![] } else { st.indicators(market, tf, bars[0].t, bars.last().unwrap().t, -1) };
    let spec = spec_from_json(&st.pair_spec(market));
    json!({
        "tf": tf,
        "columns": st.indicator_columns_of(market),
        "bars": bars.iter().map(|k| json!([k.t, k.o, k.h, k.l, k.c, k.v, k.qv, k.n, k.tbv, k.tbqv])).collect::<Vec<_>>(),
        "ind": ind.iter().map(|r| {
            let mut a = vec![json!(r.t), json!(r.warm)];
            a.extend(r.v.iter().map(|x| if x.is_finite() { json!(x) } else { Value::Null }));
            Value::Array(a)
        }).collect::<Vec<_>>(),
        "warmup": warmup_of(&spec),
        "forex": dukascopy::is_forex(market),
        "rev": st.rev(&format!("{market}|{tf}")),
    })
}

/// what saving would delete, asked first (the dialog's question)
fn deletions(market: &str, now: &PairSpec) -> Vec<String> {
    use dw_core::i18n::{tr, trf};
    let mut out = vec![];
    if market.is_empty() {
        return out;
    }
    let st = store();
    let was = spec_from_json(&st.pair_spec(market));
    let bars_text = |n: i64| -> String {
        if n >= 1_000_000 {
            trf("data", "%1 M bars", &[&format!("{:.1}", n as f64 / 1e6)])
        } else if n >= 10_000 {
            trf("data", "%1 k bars", &[&format!("{:.0}", n as f64 / 1e3)])
        } else {
            trf("data", "%1 bars", &[&crate::fmt_int(n)])
        }
    };
    let day = |t: i64| chrono::DateTime::from_timestamp(t, 0).unwrap_or_default().format("%Y-%m-%d").to_string();
    for tf in &was.timeframes {
        if now.timeframes.contains(tf) {
            continue;
        }
        let s = st.state(market, *tf);
        if s.count > 0 {
            out.push(trf("data", "%1: all its %2", &[&tf_name(*tf), &bars_text(s.count)]));
        }
    }
    if now.start > was.start {
        let mut n = 0;
        for tf in &now.timeframes {
            let s = st.state(market, *tf);
            if s.count > 0 && now.start > s.first {
                n += s.count.min((now.start.min(s.last) - s.first) / *tf as i64);
            }
        }
        if n > 0 {
            out.push(trf("data", "the bars before %1 (≈ %2)", &[&day(now.start), &bars_text(n)]));
        }
    }
    for id in &was.footprint {
        let days = st.footprint_days(market, id);
        let cut = if now.footprint.contains(id) { now.footprint_start } else { i64::MAX };
        let n = days.iter().filter(|d| d.day < cut).count();
        let venue = if id == "spot" { tr("data", "spot") } else { tr("data", "perpetual") };
        if n > 0 && !now.footprint.contains(id) {
            out.push(crate::tn("data", "footprint %1: its %n day(s)", n as i64).replace("%1", &venue));
        } else if n > 0 {
            out.push(crate::tn("data", "footprint %1: %n day(s) before %2", n as i64).replace("%1", &venue).replace("%2", &day(cut)));
        }
    }
    if was.depth && !now.depth {
        let n = st.archive_days(market, "depth").len();
        if n > 0 {
            out.push(crate::tn("data", "the book depth: its %n day(s)", n as i64));
        }
    }
    if was.open_interest && !now.open_interest {
        let n = st.archive_days(market, "oi").len();
        if n > 0 {
            out.push(crate::tn("data", "the open interest: its %n day(s)", n as i64));
        }
    }
    if dukascopy::is_forex(market) && now.start < was.start {
        let n: i64 = [60, 300, 900].iter().filter(|tf| now.timeframes.contains(tf)).map(|tf| st.state(market, *tf).count).sum();
        if n > 0 {
            out.push(trf("data", "the 1m, 5m and 15m bars (≈ %1), downloaded again from the new first day", &[&bars_text(n)]));
        }
    }
    out
}

/// The dialog's view of a spec: each indicator described with its columns, the columns per timeframe (estimates),
/// what saving would delete, the stored bars of the pair (for removing it).
fn spec_info(market: &str, spec: &Value) -> Value {
    let s = spec_from_json(spec);
    let cols = columns_of(&s);
    let per_tf: serde_json::Map<String, Value> = all_tfs().iter().map(|tf| (tf.to_string(), json!(cols.iter().filter(|c| c.applies_to(*tf)).count()))).collect();
    let st = store();
    let stored: i64 = if market.is_empty() { 0 } else { spec_from_json(&st.pair_spec(market)).timeframes.iter().map(|tf| st.state(market, *tf).count).sum() };
    // the stored first bar, until Binance answers (edit)
    let mut listing = 0i64;
    if !market.is_empty() {
        for t in timeframes() {
            let x = st.state(market, t.seconds);
            if x.count > 0 && x.start_req == 0 && (listing == 0 || x.first < listing) {
                listing = x.first;
            }
        }
    }
    json!({
        "indicators": s.indicators.iter().map(|i| json!({
            "describe": describe(i),
            "columns": columns_of_ind(i).iter().map(|c| c.name.clone()).collect::<Vec<_>>(),
            "tfs": i.tfs,
        })).collect::<Vec<_>>(),
        "columns": cols.iter().map(|c| c.name.clone()).collect::<Vec<_>>(),
        "columnsPerTf": per_tf,
        "deletions": deletions(market, &s),
        "storedBars": stored,
        "storedListing": listing,
        "spec": spec_to_json(&s),
    })
}

async fn binance_symbol_check(sym: String, recorded: bool) -> Value {
    let sym = sym.trim().to_uppercase();
    if sym.is_empty() {
        return json!({ "ok": false });
    }
    if !recorded && store().pairs().contains(&format!("BINANCE:{sym}")) {
        return json!({ "ok": false, "already": true });
    }
    let r = dw_core::net::fetch(dw_core::net::Request::get(format!("https://api.binance.com/api/v3/exchangeInfo?symbol={sym}")).ttl(3600)).await;
    let o: Value = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
    let s = o.get("symbols").and_then(|a| a.as_array()).and_then(|a| a.first()).cloned().unwrap_or(Value::Null);
    if !s.is_object() {
        let unknown = o.get("code").and_then(|c| c.as_i64()) == Some(-1121) || r.status == 400;
        return json!({ "ok": false, "unknown": unknown, "error": if r.error.is_empty() { format!("HTTP {}", r.status) } else { r.error.clone() } });
    }
    let pair = format!("{} / {}", s.get("baseAsset").and_then(|v| v.as_str()).unwrap_or(""), s.get("quoteAsset").and_then(|v| v.as_str()).unwrap_or(""));
    let trading = s.get("status").and_then(|v| v.as_str()) == Some("TRADING");
    // its first day (the first daily bar)
    let k = dw_core::net::fetch(dw_core::net::Request::get(format!("https://api.binance.com/api/v3/klines?symbol={sym}&interval=1d&startTime=0&limit=1")).ttl(86400)).await;
    let a: Value = serde_json::from_slice(&k.body).unwrap_or(Value::Null);
    let listing = a.as_array().and_then(|a| a.first()).and_then(|b| b.as_array()).and_then(|b| b.first()).and_then(|t| t.as_f64()).map(|t| t as i64 / 1000).unwrap_or(0);
    json!({ "ok": true, "symbol": sym, "pair": pair, "trading": trading, "listing": listing })
}

fn footprint_day(a: DayArg) -> Value {
    let st = store();
    let days = st.footprint_days(&a.market, &a.venue);
    let bytes: i64 = days.iter().map(|d| d.bytes).sum();
    let list: Vec<i64> = days.iter().map(|d| d.day).collect();
    let day = if a.day != 0 && list.contains(&a.day) { a.day } else { list.last().copied().unwrap_or(0) };
    let minutes = if day != 0 { fp::decode_day(&st.footprint_data(&a.market, &a.venue, day), day).unwrap_or_default() } else { vec![] };
    json!({
        "days": list,
        "day": day,
        "bytes": bytes,
        "minutes": minutes.iter().map(|m| {
            let s = stats_of(m);
            json!({ "t": m.t, "open": m.open, "high": m.high, "low": m.low, "close": m.close, "buy": m.buy, "sell": m.sell,
                    "trades": m.trades, "levels": m.levels.len(), "stats": s })
        }).collect::<Vec<_>>(),
    })
}
fn footprint_levels(a: MinuteArg) -> Value {
    let st = store();
    let minutes = fp::decode_day(&st.footprint_data(&a.market, &a.venue, a.day), a.day).unwrap_or_default();
    let Some(m) = minutes.iter().find(|m| m.t == a.t) else { return json!({ "rows": [] }) };
    let mut v = FootprintView::default();
    analyze(&level_candle(m), &FootprintParams::default(), &mut v);
    let s = stats_of(m);
    let va_lo = level_of(s.va_low * (1.0 + 1e-9)) as i64;
    let va_hi = level_of(s.va_high * (1.0 - 1e-9)) as i64;
    json!({
        "t": m.t, "low": m.low, "high": m.high, "levels": m.levels.len(),
        // highest price on top
        "rows": v.rows.iter().rev().map(|r| json!({
            "price": level_low(r.ticks as i32), "bid": r.bid, "ask": r.ask, "flags": r.flags,
            "inVa": r.ticks >= va_lo && r.ticks <= va_hi,
        })).collect::<Vec<_>>(),
    })
}
fn depth_day(a: DayArg) -> Value {
    let st = store();
    let days = st.archive_days(&a.market, "depth");
    let bytes: i64 = days.iter().map(|d| d.bytes).sum();
    let list: Vec<i64> = days.iter().map(|d| d.day).collect();
    let day = if a.day != 0 && list.contains(&a.day) { a.day } else { list.last().copied().unwrap_or(0) };
    let s = if day != 0 { perp::decode_depth(&st.depth_data(&a.market, day), day).unwrap_or_default() } else { vec![] };
    json!({
        "days": list, "day": day, "bytes": bytes,
        "samples": s.iter().map(|x| {
            let mut r = vec![json!(x.t * 1000)];
            r.extend(x.depth.iter().map(|d| if d.is_finite() { json!(d) } else { Value::Null }));
            Value::Array(r)
        }).collect::<Vec<_>>(),
    })
}
fn oi_day(a: DayArg) -> Value {
    let st = store();
    let list: Vec<i64> = st.archive_days(&a.market, "oi").iter().map(|d| d.day).collect();
    let day = if a.day != 0 && list.contains(&a.day) { a.day } else { list.last().copied().unwrap_or(0) };
    // the row before the day too, so its first change is known
    let rows = if day != 0 { st.open_interest(&a.market, day - 300, day + 86400) } else { vec![] };
    json!({ "days": list, "day": day, "rows": rows })
}

fn series(a: SeriesArg) -> Value {
    let st = store();
    let to = if a.to > 0 { a.to } else { i64::MAX };
    let bars = st.range(&a.market, a.tf, a.from, to, a.limit);
    let ind = if bars.is_empty() { vec![] } else { st.indicators(&a.market, a.tf, bars[0].t, bars.last().unwrap().t, -1) };
    let cols = st.indicator_columns_of(&a.market);
    let spec = spec_from_json(&st.pair_spec(&a.market));
    let scales: Vec<Value> = columns_of(&spec).iter().map(|c| json!({ "name": c.name, "scale": scale_of(c), "overlay": is_overlay(&c.id) })).collect();
    json!({
        "market": a.market, "tf": a.tf, "columns": cols, "scales": scales, "warmup": warmup_of(&spec),
        "bars": bars.iter().map(|k| json!([k.t, k.o, k.h, k.l, k.c, k.v, k.qv, k.n, k.tbv, k.tbqv])).collect::<Vec<_>>(),
        "ind": ind.iter().map(|r| {
            let mut a = vec![json!(r.t), json!(r.warm)];
            a.extend(r.v.iter().map(|x| if x.is_finite() { json!(x) } else { Value::Null }));
            Value::Array(a)
        }).collect::<Vec<_>>(),
    })
}
fn order_flow(a: SeriesArg) -> Value {
    let st = store();
    let to = if a.to > 0 { a.to } else { i64::MAX };
    let bars = st.range(&a.market, a.tf, a.from, to, a.limit);
    let mut f = super::orderflow::OrderFlowFeatures::new(st, &a.market, a.tf);
    let cols = f.columns().to_vec();
    let mut rows = vec![];
    if f.available() {
        for k in &bars {
            if let Some(v) = f.row(k.t, k.c, k.v) {
                let mut r = vec![json!(k.t)];
                r.extend(v.into_iter().map(|x| json!(x)));
                rows.push(Value::Array(r));
            }
        }
    }
    json!({ "market": a.market, "tf": a.tf, "available": f.available(), "columns": cols, "rows": rows })
}

/// The page's test steps (DW_TECHNICALDATA_STEPS) may write files and end the app: only in a test profile, or when the
/// app was started with the hook.
fn steps_allowed() -> anyhow::Result<()> {
    if dw_core::settings::is_test_profile() || std::env::var_os("DW_TECHNICALDATA_STEPS").is_some() {
        Ok(())
    } else {
        Err(anyhow::anyhow!("DW_TECHNICALDATA_STEPS only"))
    }
}

/// "shot:<file>" in the app: the window saved as a PNG (the Qt app's window()->grab()). macOS: the window of this
/// process found in the window list, then `screencapture -l` (needs the screen recording permission).
fn window_shot(file: &str) -> anyhow::Result<()> {
    #[cfg(target_os = "macos")]
    {
        let js = format!(
            "ObjC.import('CoreGraphics'); var a = ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo(1, 0))) || []; \
             a.filter(function(w){{ return w.kCGWindowOwnerPID == {} && w.kCGWindowLayer == 0; }}).map(function(w){{ return w.kCGWindowNumber; }})[0] || ''",
            std::process::id()
        );
        let out = std::process::Command::new("osascript").args(["-l", "JavaScript", "-e", &js]).output()?;
        let id = String::from_utf8_lossy(&out.stdout).trim().to_string();
        anyhow::ensure!(!id.is_empty() && id.chars().all(|c| c.is_ascii_digit()), "no window of this process on screen");
        let st = std::process::Command::new("screencapture").args(["-o", "-x", &format!("-l{id}"), file]).status()?;
        anyhow::ensure!(st.success(), "screencapture failed");
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = file;
        Err(anyhow::anyhow!("shot: macOS only in the app (tools/shot.mjs takes it in the browser)"))
    }
}

pub fn register(r: &mut Registry) {
    // DW_TECHNICALDATA_STEPS: dump:<file> appends the page's state, shot:<file> saves the window, quit ends the app
    r.method("technicaldata.stepsDump", |a: Value| async move {
        steps_allowed()?;
        let file = a["file"].as_str().unwrap_or_default().to_string();
        anyhow::ensure!(!file.is_empty(), "no file");
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&file)?;
        f.write_all(a["text"].as_str().unwrap_or_default().as_bytes())?;
        Ok(())
    });
    r.method("technicaldata.stepsShot", |a: Value| async move {
        steps_allowed()?;
        let file = a["file"].as_str().unwrap_or_default().to_string();
        tokio::task::spawn_blocking(move || window_shot(&file)).await??;
        Ok(())
    });
    r.method("technicaldata.stepsQuit", |_: Value| async move {
        steps_allowed()?;
        tokio::spawn(async {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            dw_core::procs::quit();
            std::process::exit(0);
        });
        Ok(())
    });
    r.method("technicaldata.view", |a: MarketArg| blocking(move || view(&a.market)));
    r.method("technicaldata.bars", |a: BarsArg| blocking(move || bars_of(&a.market, a.tf, a.limit)));
    r.method("technicaldata.series", |a: SeriesArg| blocking(move || series(a)));
    r.method("technicaldata.orderFlow", |a: SeriesArg| blocking(move || order_flow(a)));
    r.method("technicaldata.pairs", |_: Value| blocking(|| store().pairs()));
    r.method("technicaldata.pairSpec", |a: MarketArg| blocking(move || store().pair_spec(&a.market)));
    r.method("technicaldata.storedMarket", |a: SymbolArg| blocking(move || bars::stored_market(&a.symbol)));
    // Charts › Strategy tester (the Qt TesterTab's stored bars): the stored history of a chart's market and timeframe,
    // its newest bars, and the lower-timeframe bars of the bar magnifier
    r.method("technicaldata.storedSource", |a: Value| {
        blocking(move || {
            let tf = bars::stored_timeframe(a["tfSeconds"].as_i64().unwrap_or(0) as i32);
            let mk = if tf != 0 { bars::stored_market(a["symbol"].as_str().unwrap_or("")) } else { String::new() };
            if mk.is_empty() {
                return json!({ "market": "" });
            }
            let st = store().state(&mk, tf);
            json!({ "market": mk, "tf": tf, "count": st.count, "first": st.first, "last": st.last })
        })
    });
    r.method("technicaldata.newestBars", |a: Value| {
        blocking(move || bars::newest_bars(a["market"].as_str().unwrap_or(""), a["tf"].as_i64().unwrap_or(0) as i32, a["max"].as_i64().unwrap_or(0)))
    });
    r.method("technicaldata.magnifierBars", |a: Value| {
        blocking(move || {
            // the test's first and last bar times are all magnifier_bars reads of them
            let (from, to) = (a["from"].as_i64().unwrap_or(0), a["to"].as_i64().unwrap_or(0));
            let span = [dw_charts::core::Bar { time: from, ..Default::default() }, dw_charts::core::Bar { time: to, ..Default::default() }];
            let (sub, tf) = bars::magnifier_bars(a["market"].as_str().unwrap_or(""), a["tf"].as_i64().unwrap_or(0) as i32, &span, a["maxBars"].as_i64().unwrap_or(1_000_000));
            json!({ "bars": sub, "tf": tf })
        })
    });
    r.method("technicaldata.setPaused", |a: PausedArg| async move {
        store().set_paused(&a.market, a.paused);
        Ok(())
    });
    r.method("technicaldata.setAllPaused", |a: PausedArg| async move {
        store().set_all_paused(a.paused);
        Ok(())
    });
    r.method("technicaldata.cancelPair", |a: MarketArg| async move {
        store().cancel_pair(&a.market).await;
        Ok(())
    });
    r.method("technicaldata.setPairSpec", |a: SpecArg| async move {
        if a.market.is_empty() || !a.spec.is_object() {
            anyhow::bail!("a market and a spec");
        }
        store().set_pair_spec(&a.market, a.spec).await;
        Ok(())
    });
    r.method("technicaldata.removePair", |a: MarketArg| async move {
        store().remove_pair(&a.market).await;
        Ok(())
    });
    r.method("technicaldata.specInfo", |a: SpecArg| blocking(move || spec_info(&a.market, &a.spec)));
    r.method("technicaldata.defaults", |_: Value| async {
        Ok(json!({ "crypto": spec_to_json(&default_spec()), "forex": spec_to_json(&default_forex_spec()) }))
    });
    r.method("technicaldata.indicators", |_: Value| async {
        // the Charts indicators that can be stored, as Charts defines them
        Ok(Value::Array(dw_charts::core::ind::all().iter().filter(|d| storable(&d.id)).map(|d| dw_charts::def_json(d)).collect()))
    });
    r.method("technicaldata.check", |a: CheckArg| blocking(move || check_indicator(&a.id, &a.params, if a.tfs.is_empty() { &[] } else { &a.tfs })));
    r.method("technicaldata.binanceSymbol", |a: SymbolArg| async move { Ok(binance_symbol_check(a.symbol, a.recorded).await) });
    r.method("technicaldata.majors", |_: Value| async {
        Ok(dukascopy::majors()
            .iter()
            .map(|i| json!({ "symbol": i.symbol, "base": i.base, "quote": i.quote, "first": i.first_day(), "market": format!("{}{}", dukascopy::PREFIX, i.symbol) }))
            .collect::<Vec<_>>())
    });
    r.method("technicaldata.footprintDay", |a: DayArg| blocking(move || footprint_day(a)));
    r.method("technicaldata.footprintLevels", |a: MinuteArg| blocking(move || footprint_levels(a)));
    r.method("technicaldata.footprint", |a: RangeArg| blocking(move || {
        bars::recorded_footprint(&a.market, &a.venue, a.from, a.to)
            .iter()
            .map(|m| json!({ "t": m.t, "open": m.open, "high": m.high, "low": m.low, "close": m.close, "buy": m.buy, "sell": m.sell,
                             "trades": m.trades, "firstId": m.first_id, "lastId": m.last_id, "base": m.base,
                             "bid": m.levels.iter().map(|l| l.bid).collect::<Vec<_>>(), "ask": m.levels.iter().map(|l| l.ask).collect::<Vec<_>>() }))
            .collect::<Vec<_>>()
    }));
    r.method("technicaldata.depthDay", |a: DayArg| blocking(move || depth_day(a)));
    r.method("technicaldata.oiDay", |a: DayArg| blocking(move || oi_day(a)));
    r.method("technicaldata.liveBook", |a: DayArg| async move {
        // the live order book: Charts' depth stream of the kept market (Qt LiveBook::stream → DepthStream::bands/status);
        // rows [ms, band 0 … 11, mid, cover bid %, cover ask %], the last 10 minutes (24 h stay in memory)
        let live = super::live::live();
        let started = live.started();
        let Some(sym) = live.book_symbol(&a.market, if a.venue.is_empty() { "perp" } else { &a.venue }) else {
            return Ok(json!({ "available": false, "started": started, "kept": false, "rows": [] }));
        };
        let st = dw_charts::data::depth::book_status(&sym);
        if !st["kept"].as_bool().unwrap_or(false) {
            return Ok(json!({ "available": false, "started": started, "kept": false, "rows": [] }));
        }
        let rows: Vec<Value> = dw_charts::data::depth::bands_since(&sym, 0, 1, 600)
            .unwrap_or_default()
            .iter()
            .map(|b| {
                let mut r = vec![json!(b.time_ms)];
                r.extend(b.depth.iter().map(|d| if d.is_finite() { json!(d) } else { Value::Null }));
                r.extend([json!(b.mid), json!(b.cover_bid), json!(b.cover_ask)]);
                Value::Array(r)
            })
            .collect();
        Ok(json!({ "available": true, "started": started, "kept": true, "rows": rows,
                   "synced": st["synced"], "feed": st["feed"], "bookLevels": st["bookLevels"],
                   "bestBid": st["bestBid"], "bestAsk": st["bestAsk"], "seconds": st["bands"] }))
    });
}
