//! The RPC methods of the Charts domain (typed wrappers in tauri/ui/api/charts.ts). Every heavy computation runs on a
//! blocking thread; custom JS indicators go to their own JS thread (core::js), Pine runs on big-stack threads.
use crate::core::{backtest as bt, custom_js, ind, pine, pine_ind, pine_strategy, quant, seasonals, series};
use crate::core::{jnum, Bar, Bars, Params};
use crate::data::{alerts, api, custom_files, fetch::DataError, flow, imports, live_feed, market_info, providers, scan, store};
use dw_core::Registry;
use serde::Deserialize;
use serde_json::{json, Map, Value};

fn err(e: DataError) -> anyhow::Error {
    anyhow::anyhow!(e.message)
}
async fn blocking<R: Send + 'static>(f: impl FnOnce() -> anyhow::Result<R> + Send + 'static) -> anyhow::Result<R> {
    tokio::task::spawn_blocking(f).await.map_err(|e| anyhow::anyhow!("{e}"))?
}

/// Bars given inline, or loaded: { bars } | { symbol, tf, limit }.
#[derive(Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase", default)]
struct BarsArg {
    bars: Option<Vec<Bar>>,
    symbol: Option<String>,
    tf: Option<String>,
    limit: Option<usize>,
}
impl BarsArg {
    async fn load(&self) -> anyhow::Result<(Bars, Option<providers::CandlesResult>)> {
        if let Some(b) = &self.bars {
            return Ok((b.clone(), None));
        }
        let symbol = self.symbol.clone().ok_or_else(|| anyhow::anyhow!("Send bars, or a symbol and tf"))?;
        let c = providers::get_candles(&symbol, self.tf.as_deref().unwrap_or("1D"), self.limit.unwrap_or(1500)).await.map_err(err)?;
        Ok((c.candles.clone(), Some(c)))
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct ComputeArgs {
    id: String,
    params: Params,
    #[serde(flatten)]
    src: BarsArg,
    /// computing for a chart: a Pine script answers at once (pending, or its last result) and runs in the background
    chart: bool,
    /// syminfo.tickerid for Pine scripts ("BINANCE:BTCUSDT"); defaults to `symbol`
    chart_symbol: Option<String>,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct ComputeManyArgs {
    items: Vec<ComputeItem>,
    #[serde(flatten)]
    src: BarsArg,
    chart: bool,
    chart_symbol: Option<String>,
    /// a chart's bars kept here between calls: `bars` then holds only those from `from` on (see [`kept_bars`])
    keep: Option<Keep>,
}
#[derive(Deserialize, Default, Clone)]
#[serde(default)]
struct Keep {
    key: String,
    /// the version this call builds on (0: none, `from` is then 0) and the one it leaves
    base: u64,
    ver: u64,
    from: usize,
}

/// A live chart's bars, kept between its indicator computations (key: the pane): a tick sends the last bars only,
/// not the whole history again every 1.5 s. None when the kept copy is not the one the call builds on (another call
/// went first, the app restarted): the page then sends them all.
fn kept_bars(k: &Keep, tail: Bars) -> Option<Bars> {
    type Kept = std::collections::HashMap<String, (u64, std::sync::Arc<Bars>, std::time::Instant)>;
    static KEPT: std::sync::OnceLock<parking_lot::Mutex<Kept>> = std::sync::OnceLock::new();
    let mut m = KEPT.get_or_init(Default::default).lock();
    let mut bars = if k.from == 0 {
        Vec::with_capacity(tail.len())
    } else {
        let (v, b, _) = m.get(&k.key)?;
        if *v != k.base || b.len() < k.from {
            return None;
        }
        b[..k.from].to_vec()
    };
    bars.extend(tail);
    if m.len() >= 64 && !m.contains_key(&k.key) {
        // the charts closed long ago go first
        if let Some(old) = m.iter().min_by_key(|e| e.1 .2).map(|e| e.0.clone()) {
            m.remove(&old);
        }
    }
    m.insert(k.key.clone(), (k.ver, std::sync::Arc::new(bars.clone()), std::time::Instant::now()));
    Some(bars)
}
#[derive(Deserialize, Default, Clone)]
#[serde(default)]
struct ComputeItem {
    key: String,
    id: String,
    params: Params,
}

fn compute_on(bars: &[Bar], id: &str, params: &Params, chart: bool, symbol: &str) -> Value {
    let _scope = chart.then(|| pine_ind::ChartScope::new(symbol));
    let _plain = (!chart && !symbol.is_empty()).then(|| pine_ind::SymbolScope::new(symbol));
    match ind::compute(id, bars, params) {
        Ok(r) => r.to_json(),
        Err(e) => json!({ "error": format!("{e:#}") }),
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct TransformArgs {
    kind: String,
    bars: Vec<Bar>,
    #[serde(rename = "box")]
    box_size: f64,
    range: f64,
    reversal: f64,
    lines: i64,
    tf: String,
}
fn transformed_json(t: &series::Transformed) -> Value {
    json!({ "bars": crate::data::fetch::candles_json(&t.bars), "box": jnum(t.box_size), "range": jnum(t.range), "reversal": jnum(t.reversal),
        "colors": t.colors, "boxes": t.boxes, "dirs": t.dirs })
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct BacktestArgs {
    #[serde(flatten)]
    src: BarsArg,
    strategy: Params,
    sub_bars: Vec<Bar>,
    quant_checks: bool,
    /// the strategy's JSON text, for the order of its indicators (the quant checks' tunables)
    strategy_text: Option<String>,
    mc_runs: Option<usize>,
    /// Charts › Tester: the run is written to the trial registry (its line comes back as `trial`)
    record: Option<crate::trials::tester::RecordArg>,
    /// the quant checks of a recorded run: every other strategy tried on the same data counts (its `trial` family / config)
    family: String,
    config: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct PineArgs {
    source: String,
    #[serde(flatten)]
    src: BarsArg,
    inputs: Map<String, Value>,
    props: Map<String, Value>,
    timeframe: String,
    timezone: String,
    chart_symbol: Option<String>,
    timeout_ms: Option<u64>,
    mc_runs: Option<usize>,
    record: Option<crate::trials::tester::RecordArg>,
    family: String,
    config: String,
}
impl PineArgs {
    fn options(&self) -> pine::Options {
        let mut o = pine::Options::default();
        if let Some(s) = self.chart_symbol.clone().or_else(|| self.src.symbol.clone()) {
            o.symbol = s;
        }
        o.timeframe = if !self.timeframe.is_empty() { self.timeframe.clone() } else { self.src.tf.as_deref().map(pine::timeframe_from_charts).unwrap_or_default() };
        if !self.timezone.is_empty() {
            o.timezone = self.timezone.clone();
        }
        o.inputs = self.inputs.clone();
        o.props = self.props.clone();
        if let Some(t) = self.timeout_ms {
            o.timeout_ms = t;
        }
        o
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct S {
    symbol: String,
    q: String,
    tf: String,
    days: i64,
    universe: String,
    frequency: String,
    name: String,
    id: String,
    file: String,
    code: String,
    text: String,
    url: String,
    provider: String,
    symbols: Vec<String>,
    value: Value,
    patch: Map<String, Value>,
    alert: Value,
}

pub fn register(r: &mut Registry) {
    // ------------------------------------------------------------------ indicators
    r.method("charts.indicators", |_: Value| async { Ok(Value::Array(ind::all().iter().map(|d| def_json(d)).collect())) });
    r.method("charts.indicatorDefaults", |a: S| async move { Ok(Value::Object(ind::defaults(&a.id))) });
    r.method("charts.compute", |a: ComputeArgs| async move {
        let (bars, c) = a.src.load().await?;
        let sym = a.chart_symbol.clone().or_else(|| c.as_ref().map(|c| c.symbol.clone())).or(a.src.symbol.clone()).unwrap_or_default();
        blocking(move || Ok(compute_on(&bars, &a.id, &a.params, a.chart, &sym))).await
    });
    r.method("charts.computeMany", |mut a: ComputeManyArgs| async move {
        let (bars, c) = match a.keep.take() {
            Some(k) => match kept_bars(&k, a.src.bars.take().unwrap_or_default()) {
                Some(b) => (b, None),
                None => return Ok(json!({ "__resend": true })),
            },
            None => a.src.load().await?,
        };
        let sym = a.chart_symbol.clone().or_else(|| c.as_ref().map(|c| c.symbol.clone())).or(a.src.symbol.clone()).unwrap_or_default();
        blocking(move || {
            let mut out = Map::new();
            for it in &a.items {
                out.insert(it.key.clone(), compute_on(&bars, &it.id, &it.params, a.chart, &sym));
            }
            Ok(Value::Object(out))
        })
        .await
    });
    r.method("charts.validateIndicator", |a: Value| async move {
        // a definition object as JSON (no calc): its structural problems
        let def = crate::core::ind::validate::from_json(&a);
        let mut none = |_: &[Bar], _: &crate::core::ind::validate::JsVal| Default::default();
        Ok(json!(crate::core::ind::validate::indicator_problems(&def, &mut none, false)))
    });

    // ------------------------------------------------------------------ market data
    r.method("charts.candles", |a: BarsArg| async move {
        let c = providers::get_candles(a.symbol.as_deref().unwrap_or(""), a.tf.as_deref().unwrap_or("1D"), a.limit.unwrap_or(1500)).await.map_err(err)?;
        Ok(c.to_json())
    });
    r.method("charts.resolve", |a: S| async move { Ok(json!(providers::resolve(&a.symbol).await.map_err(err)?)) });
    r.method("charts.parseSpread", |a: S| async move { Ok(providers::parse_spread(&a.symbol).map(|p| json!({ "a": p.a, "op": p.op, "b": p.b })).unwrap_or(Value::Null)) });
    r.method("charts.search", |a: S| async move { Ok(json!(providers::search(&a.q).await)) });
    r.method("charts.quotes", |a: S| async move { Ok(providers::quotes_to_json(&providers::get_quotes(&a.symbols).await)) });
    r.method("charts.spread", |a: S| async move { Ok(json!(providers::get_spread(&a.symbol).await.map_err(err)?)) });
    r.method("charts.screener", |a: S| async move {
        let u = if a.universe.is_empty() { "crypto".to_string() } else { a.universe };
        let rows = if u == "crypto" { providers::crypto_screener().await } else { providers::nasdaq_screener(if u == "etf" { "etf" } else { "stocks" }).await };
        Ok(providers::rows_to_json(&rows.map_err(err)?))
    });
    r.method("charts.calendar", |_: Value| async { Ok(Value::Array(providers::economic_calendar().await.map_err(err)?)) });
    r.method("charts.earnings", |a: S| async move { Ok(Value::Array(market_info::earnings(if a.days == 0 { 5 } else { a.days }).await)) });
    r.method("charts.dividends", |a: S| async move { Ok(Value::Array(market_info::dividends(if a.days == 0 { 5 } else { a.days }).await)) });
    r.method("charts.news", |a: S| async move { market_info::news(&a.symbol).await.map_err(err) });
    r.method("charts.financials", |a: S| async move { market_info::financials(&a.symbol, if a.frequency.is_empty() { "annual" } else { &a.frequency }).await.map_err(err) });
    r.method("charts.probe", |_: Value| async { Ok(providers::probe_all().await) });
    r.method("charts.health", |_: Value| async {
        Ok(json!({ "providers": providers::health_json(), "feeds": crate::data::feeds::configured(), "yahoo": providers::yahoo_available(), "apiPort": api::port(),
            "futures": providers::FUTURES, "pinets": pine::pinets_version() }))
    });
    r.method("charts.liveStart", |a: S| async move {
        live_feed::start(&a.id, &a.symbol, &a.tf, &a.provider);
        Ok(())
    });
    r.method("charts.liveStop", |a: S| async move {
        live_feed::stop(&a.id);
        Ok(())
    });

    // ------------------------------------------------------------------ order flow (Binance trades)
    // chart `id` holds the trade stream of `symbol` (BINANCE:X or BINANCE:X.P) until flow.close(id); 'charts.flow'
    // events tell when to ask again
    r.method("charts.flow.open", |a: Value| async move {
        let id = a["id"].as_str().unwrap_or("").to_string();
        let symbol = a["symbol"].as_str().unwrap_or("").to_string();
        let budget = a["budget"].as_u64().map(|b| b as usize).unwrap_or(flow::DEFAULT_BUDGET);
        flow::open(&id, &symbol, budget).map_err(|e| anyhow::anyhow!(e))?;
        Ok(flow::status(&symbol))
    });
    r.method("charts.flow.close", |a: Value| async move {
        flow::close(a["id"].as_str().unwrap_or(""));
        Ok(())
    });
    r.method("charts.flow.status", |a: Value| async move { Ok(flow::status(a["symbol"].as_str().unwrap_or(""))) });
    // the bars the trades in memory do not cover: Data › Technical data's stored footprint (fixed timeframes), when kept
    r.method("charts.flow.footprint", |a: Value| async move {
        let p = flow::footprint_params(&a["settings"], a["groupTicks"].as_i64());
        flow::footprint_with_history(
            a["symbol"].as_str().unwrap_or("").to_string(),
            a["tf"].as_str().unwrap_or("1m").to_string(),
            a["from"].as_i64().unwrap_or(0),
            a["to"].as_i64().unwrap_or(0),
            p,
            a["mid"].as_f64(),
        )
        .await
        .map_err(|e| anyhow::anyhow!(e))
    });
    r.method("charts.flow.bigTrades", |a: Value| async move {
        blocking(move || {
            let cfg = flow::big_config(&a["inputs"]);
            flow::big_trades(a["symbol"].as_str().unwrap_or(""), cfg, a["fromMs"].as_i64().unwrap_or(0), a["toMs"].as_i64().unwrap_or(0)).map_err(|e| anyhow::anyhow!(e))
        })
        .await
    });
    r.method("charts.flow.trades", |a: Value| async move {
        Ok(flow::trades_after(a["symbol"].as_str().unwrap_or(""), a["after"].as_i64().unwrap_or(-1), a["max"].as_u64().unwrap_or(1000) as usize))
    });

    // ------------------------------------------------------------------ series transforms
    r.method("charts.transform", |a: TransformArgs| async move {
        blocking(move || {
            Ok(match a.kind.as_str() {
                "heikinAshi" => json!({ "bars": crate::data::fetch::candles_json(&series::heikin_ashi(&a.bars)) }),
                "renko" => transformed_json(&series::renko(&a.bars, a.box_size)),
                "lineBreak" => json!({ "bars": crate::data::fetch::candles_json(&series::line_break(&a.bars, if a.lines == 0 { 3 } else { a.lines })) }),
                "rangeBars" => transformed_json(&series::range_bars(&a.bars, a.range)),
                "kagi" => transformed_json(&series::kagi(&a.bars, a.reversal)),
                "pointFigure" => transformed_json(&series::point_figure(&a.bars, a.box_size, if a.reversal == 0.0 { 3.0 } else { a.reversal })),
                "resample" => json!({ "bars": crate::data::fetch::candles_json(&series::resample(&a.bars, &a.tf)?) }),
                k => anyhow::bail!("unknown transform {k}"),
            })
        })
        .await
    });
    r.method("charts.parseTf", |a: S| async move { Ok(json!(series::parse_tf(&a.tf)?)) });
    r.method("charts.csv", |a: Value| async move {
        let bars: Vec<Bar> = serde_json::from_value(a["bars"].clone()).unwrap_or_default();
        let cols: Vec<(String, Vec<f64>)> = a["columns"]
            .as_object()
            .map(|o| o.iter().map(|(k, v)| (k.clone(), v.as_array().map(|x| x.iter().map(|n| n.as_f64().unwrap_or(f64::NAN)).collect()).unwrap_or_default())).collect())
            .unwrap_or_default();
        Ok(json!(series::to_csv(&bars, &cols)?))
    });

    // ------------------------------------------------------------------ tester
    r.method("charts.backtest", |a: BacktestArgs| async move {
        let (bars, c) = a.src.load().await?;
        let symbol = a.src.symbol.clone().or_else(|| c.as_ref().map(|c| c.symbol.clone())).unwrap_or_default();
        blocking(move || {
            // the market's trading days (VWAP resets, pivots) and Pine's syminfo, as on its chart
            let _sym = pine_ind::SymbolScope::new(&symbol);
            let r = bt::backtest(&bars, &a.strategy, &a.sub_bars)?;
            let mut out = r.to_json();
            out["csv"] = json!(bt::trades_csv(&r.trades)?);
            if let Some(rec) = &a.record {
                out["trial"] = json!(crate::trials::tester::record(rec, &a.strategy, None, &r));
            }
            if let Some(c) = &c {
                out["candles"] = json!({ "symbol": c.symbol, "tf": c.tf, "provider": c.provider, "notes": c.notes, "bars": bars.len() });
            }
            if a.quant_checks {
                let o = quant::Options {
                    mc_runs: a.mc_runs.unwrap_or(2000),
                    sub_bars: a.sub_bars.clone(),
                    indicator_order: a.strategy_text.as_deref().map(|t| quant::indicator_order(t.as_bytes())).unwrap_or_default(),
                };
                let ch = quant::quant_checks(&bars, &a.strategy, &o, None)?;
                out["quantChecks"] = ch.to_json();
            }
            Ok(out)
        })
        .await
    });
    r.method("charts.backtestApi", |a: Value| async move {
        // the /api/backtest body, answered as the local API answers it
        let raw = a.to_string().into_bytes();
        api::run_backtest(a.as_object().unwrap_or(&Map::new()), &raw).await.map_err(err)
    });
    // a newer run stops the one still running (Qt QuantChecks cancelPrevious); its answer is { cancelled: true }
    r.method("charts.quantChecks", |a: BacktestArgs| async move {
        let (bars, c) = a.src.load().await?;
        let symbol = a.src.symbol.clone().or_else(|| c.as_ref().map(|c| c.symbol.clone())).unwrap_or_default();
        let cancel = crate::trials::tester::supersede();
        blocking(move || {
            let _sym = pine_ind::SymbolScope::new(&symbol);
            let o = quant::Options {
                mc_runs: a.mc_runs.unwrap_or(2000),
                sub_bars: a.sub_bars.clone(),
                indicator_order: a.strategy_text.as_deref().map(|t| quant::indicator_order(t.as_bytes())).unwrap_or_default(),
            };
            let mut ch = quant::quant_checks(&bars, &a.strategy, &o, Some(&cancel))?;
            if ch.cancelled {
                return Ok(json!({ "cancelled": true }));
            }
            if !a.family.is_empty() {
                // every other strategy tried on this data (the run's equity, kept when it was recorded, else again)
                let eq = match crate::trials::tester::kept_equity(&a.family, &a.config) {
                    Some(e) => e,
                    None => std::sync::Arc::new(bt::backtest(&bars, &a.strategy, &a.sub_bars)?.equity),
                };
                crate::trials::tester::with_registry(&mut ch, &eq, &a.family, &a.config);
            }
            Ok(ch.to_json())
        })
        .await
    });
    r.method("charts.quantChecks.cancel", |_: Value| async {
        crate::trials::tester::cancel_running();
        Ok(Value::Null)
    });
    r.method("charts.exampleStrategies", |_: Value| async { Ok(Value::Array(bt::example_strategies().iter().map(|(n, s)| json!({ "name": n, "strategy": s })).collect())) });
    r.method("charts.magnifierTf", |a: Value| async move {
        Ok(bt::magnifier_tf(a["tfSeconds"].as_f64().unwrap_or(0.0), a["spanSeconds"].as_f64().unwrap_or(0.0), a["max"].as_f64().unwrap_or(20000.0))
            .map(|(tf, s)| json!({ "tf": tf, "seconds": s }))
            .unwrap_or(Value::Null))
    });
    r.method("charts.seasonals", |a: BarsArg| async move {
        let (bars, _) = a.load().await?;
        blocking(move || Ok(seasonals::seasonals(&bars, 0).to_json())).await
    });
    r.method("charts.scan", |a: Value| async move {
        let symbols = a["symbols"].as_array().cloned().unwrap_or_default();
        let tf = a["tf"].as_str().unwrap_or("1D").to_string();
        let inds = a["indicators"].as_object().cloned().unwrap_or_default();
        let rules = a["rules"].as_array().cloned().unwrap_or_default();
        Ok(Value::Array(scan::scan(&symbols, &tf, &inds, &rules).await))
    });

    // ------------------------------------------------------------------ store (state.json: layouts, watchlists, drawings, paper account)
    r.method("charts.stateGet", |_: Value| async { Ok(store::read("state", json!({})).0) });
    // the keys of an object of state.json in the file's order (JS Object.keys; serde_json sorts them): the watchlists'
    // order is read once a session (Qt SidePanel listOrder)
    r.method("charts.stateKeyOrder", |a: Value| async move {
        let path: Vec<String> = a["path"].as_array().map(|x| x.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
        blocking(move || {
            let raw = std::fs::read(store::data_dir().join("state.json")).unwrap_or_default();
            let p: Vec<&str> = path.iter().map(|s| s.as_str()).collect();
            Ok(json!(market_info::json_keys_in_order(&raw, &p)))
        })
        .await
    });
    r.method("charts.statePut", |a: S| async move {
        let (next, e) = store::merge_state(&a.patch);
        if let Some(e) = e {
            anyhow::bail!(e);
        }
        dw_core::events::emit("charts.stateChanged", json!({ "state": next, "patch": a.patch }));
        Ok(json!({ "ok": true }))
    });
    r.method("charts.storeRead", |a: S| async move {
        anyhow::ensure!(is_store_name(&a.name), "bad file name");
        let (v, st) = store::read(&a.name, Value::Null);
        Ok(json!({ "value": v, "state": format!("{st:?}").to_lowercase() }))
    });
    r.method("charts.storeWrite", |a: S| async move {
        anyhow::ensure!(is_store_name(&a.name), "bad file name");
        store::write(&a.name, &a.value).map_err(|e| anyhow::anyhow!(e))?;
        Ok(json!({ "ok": true }))
    });

    // ------------------------------------------------------------------ alerts
    r.method("charts.alerts.list", |_: Value| async { Ok(Value::Array(alerts::list())) });
    r.method("charts.alerts.log", |_: Value| async { Ok(Value::Array(alerts::history())) });
    r.method("charts.alerts.add", |a: S| async move { alerts::add(&a.alert).map_err(err) });
    r.method("charts.alerts.update", |a: S| async move { alerts::update(&a.id, &a.patch).map_err(err) });
    r.method("charts.alerts.remove", |a: S| async move {
        alerts::remove(&a.id);
        Ok(json!({ "ok": true }))
    });
    r.method("charts.alerts.check", |_: Value| async {
        alerts::evaluate().await;
        Ok(json!({ "ok": true }))
    });
    r.method("charts.alerts.validate", |a: S| async move {
        Ok(match a.alert.as_object().and_then(alerts::validate) {
            Some(e) => json!(e.message),
            None => Value::Null,
        })
    });
    r.method("charts.alerts.describe", |a: S| async move { Ok(json!(alerts::describe(a.alert.as_object().unwrap_or(&Map::new()), None))) });
    r.method("charts.alerts.webhookTest", |a: S| async move {
        let (status, error) = alerts::post_json(&a.url, &json!({ "text": "Deepwater test alert", "content": "Deepwater test alert" })).await;
        Ok(if status == 0 { json!({ "error": error }) } else { json!({ "ok": (200..300).contains(&status), "status": status }) })
    });

    // ------------------------------------------------------------------ custom indicators, Pine
    r.method("charts.custom.list", |_: Value| async { Ok(Value::Array(custom_files::list_custom())) });
    r.method("charts.custom.read", |a: S| async move { Ok(custom_files::read_custom(&a.file).map(Value::String).unwrap_or(Value::Null)) });
    r.method("charts.custom.save", |a: S| async move {
        let r = blocking(move || Ok(custom_files::save_custom(&a.name, &a.code))).await?;
        if r.status == 200 {
            dw_core::events::emit("charts.customChanged", json!({ "file": r.file }));
        }
        Ok(json!({ "status": r.status, "body": r.to_json() }))
    });
    r.method("charts.custom.delete", |a: S| async move {
        custom_files::delete_custom(&a.file);
        dw_core::events::emit("charts.customChanged", json!({ "file": a.file }));
        Ok(json!({ "ok": true }))
    });
    r.method("charts.custom.check", |a: S| async move {
        let name = if a.name.is_empty() { "check.js".to_string() } else { a.name };
        blocking(move || Ok(json!(custom_js::check(&a.code, &name)))).await
    });
    r.method("charts.custom.reload", |a: S| async move {
        blocking(move || {
            if a.file.is_empty() {
                custom_files::load_all_custom();
                Ok(Value::Array(custom_files::list_custom()))
            } else {
                Ok(json!(custom_files::load_custom(&a.file)))
            }
        })
        .await
    });
    r.method("charts.custom.template", |_: Value| async {
        Ok(json!({ "template": include_str!("../../../../../docs/charts/indicator-template.js"), "alertExample": include_str!("../../../../../docs/charts/alert-example.js"),
            "example": custom_files::EXAMPLE }))
    });
    r.method("charts.pine.describe", |a: S| async move { blocking(move || Ok(json!(pine::describe(&a.code)))).await });
    r.method("charts.pine.check", |a: S| async move { blocking(move || Ok(json!(pine_ind::check(&a.code)))).await });
    r.method("charts.pine.run", |a: PineArgs| async move {
        let (bars, _) = a.src.load().await?;
        let o = a.options();
        blocking(move || Ok(json!(pine::run(&a.source, &bars, &o)))).await
    });
    r.method("charts.pine.strategy", |a: PineArgs| async move {
        let (bars, _) = a.src.load().await?;
        let o = a.options();
        blocking(move || {
            let sr = pine_strategy::run_strategy(&a.source, &bars, &o);
            let mut out = sr.to_json();
            if let (true, Some(rec)) = (sr.ok(), &a.record) {
                let cap = sr.config.get("initial_capital").and_then(|v| v.as_f64()).unwrap_or(1_000_000.0);
                let strat: Params = json!({ "pine": rec.pine_file, "initialCapital": cap }).as_object().cloned().unwrap_or_default();
                out["trial"] = json!(crate::trials::tester::record(rec, &strat, Some(&a.source), &sr.result));
            }
            Ok(out)
        })
        .await
    });
    r.method("charts.pine.quantChecks", |a: PineArgs| async move {
        let (bars, _) = a.src.load().await?;
        let o = a.options();
        let mc = a.mc_runs.unwrap_or(2000);
        let cancel = crate::trials::tester::supersede();
        blocking(move || {
            let mut q = pine_strategy::quant_checks(&a.source, &bars, &o, mc, Some(cancel));
            if let (Some(ch), false, false) = (q.checks.as_mut(), a.family.is_empty(), q.cancelled) {
                let eq = match crate::trials::tester::kept_equity(&a.family, &a.config) {
                    Some(e) => e,
                    None => std::sync::Arc::new(pine_strategy::run_strategy(&a.source, &bars, &o).result.equity),
                };
                crate::trials::tester::with_registry(ch, &eq, &a.family, &a.config);
            }
            Ok(json!({ "error": q.error, "checks": q.checks.map(|c| c.to_json()), "runs": q.runs, "seconds": q.seconds, "cancelled": q.cancelled }))
        })
        .await
    });
    r.method("charts.pine.isStrategy", |a: S| async move { Ok(json!(pine_strategy::is_strategy_source(&a.code))) });

    // ------------------------------------------------------------------ imports
    r.method("charts.imports.list", |_: Value| async { blocking(|| Ok(imports::list_imports_json())).await });
    r.method("charts.imports.bars", |a: S| async move {
        blocking(move || imports::import_bars(&a.name, &a.text).map(|s| s.to_json()).map_err(|e| anyhow::anyhow!(e.message))).await
    });
    r.method("charts.imports.signal", |a: S| async move {
        let v = blocking(move || custom_files::import_signal(&a.name, &a.text).map_err(|e| anyhow::anyhow!(e.message))).await?;
        dw_core::events::emit("charts.customChanged", json!({ "file": v["file"] }));
        Ok(v)
    });
    r.method("charts.apiInfo", |_: Value| async {
        Ok(json!({ "port": api::port(), "url": if api::port() > 0 { format!("http://localhost:{}", api::port()) } else { String::new() }, "checker": api::is_checker(),
            "tokenFile": api::token_file().display().to_string() }))
    });
    r.method("charts.scanRule", |a: Value| async move {
        // one rule on the last bar of given bars: { bars, indicators, rule }
        // off the async workers: a Pine or custom JS indicator waits on its own thread
        tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
            // { symbol } when given: the market's trading days, as on its chart
            let _sym = pine_ind::SymbolScope::new(a["symbol"].as_str().unwrap_or(""));
            let bars: Vec<Bar> = serde_json::from_value(a["bars"].clone()).unwrap_or_default();
            let inds = a["indicators"].as_object().cloned().unwrap_or_default();
            let mut res = bt::Resolver::new(&bars, inds);
            let c = res.condition(&a["rule"])?;
            Ok(json!((0..bars.len()).filter(|&i| c.test(i as i64).unwrap_or(false)).collect::<Vec<_>>()))
        })
        .await?
    });
    // liquidity heatmap: chart `id` holds the market's depth stream; the picture of the area on screen
    r.method("charts.heatmap.open", |a: Value| async move {
        crate::data::depth::open(a["id"].as_str().unwrap_or(""), a["symbol"].as_str().unwrap_or(""), a["record"].as_bool().unwrap_or(true), a["keepDays"].as_i64().unwrap_or(7))
            .map_err(|e| anyhow::anyhow!(e))?;
        Ok(Value::Null)
    });
    r.method("charts.heatmap.close", |a: Value| async move {
        crate::data::depth::close(a["id"].as_str().unwrap_or(""));
        Ok(Value::Null)
    });
    r.method("charts.heatmap.frame", |a: Value| async move { blocking(move || crate::data::depth::frame(&a).map_err(|e| anyhow::anyhow!(e))).await });
    // the live order book (Data › Technical data's live book, the AI's order book tool): `owner` holds the market's
    // depth stream (memory only unless record), its state, its bookDepth bands (one a second, 24 h) and its largest walls
    r.method("charts.depth.hold", |a: Value| async move {
        let sym = a["symbol"].as_str().unwrap_or("").to_string();
        crate::data::depth::hold(a["owner"].as_str().unwrap_or(""), &sym, a["record"].as_bool().unwrap_or(false), a["keepDays"].as_i64().unwrap_or(7))
            .map_err(|e| anyhow::anyhow!(e))?;
        Ok(crate::data::depth::book_status(&sym))
    });
    r.method("charts.depth.release", |a: Value| async move {
        crate::data::depth::release(a["owner"].as_str().unwrap_or(""));
        Ok(Value::Null)
    });
    r.method("charts.depth.status", |a: Value| async move {
        let sym = a["symbol"].as_str().unwrap_or("").to_string();
        let mut v = crate::data::depth::book_status(&sym);
        v["holders"] = json!(crate::data::depth::holders_of(&sym));
        Ok(v)
    });
    r.method("charts.depth.bands", |a: Value| async move {
        let sym = a["symbol"].as_str().unwrap_or("").to_string();
        let since = a["sinceMs"].as_i64().unwrap_or(0);
        let step = a["stepS"].as_i64().unwrap_or(1);
        let max = a["max"].as_u64().unwrap_or(0) as usize;
        Ok(match crate::data::depth::bands_since(&sym, since, step, max) {
            Some(v) => json!({ "kept": true, "percents": crate::core::flow::bands::PERCENTS, "bands": v }),
            None => json!({ "kept": false, "percents": crate::core::flow::bands::PERCENTS, "bands": [] }),
        })
    });
    r.method("charts.depth.walls", |a: Value| async move { Ok(crate::data::depth::walls(a["symbol"].as_str().unwrap_or(""))) });
    // liquidation heatmap: Binance USD-M open interest and long / short ratio of the symbol, the model over the chart's bars
    r.method("charts.liqmap.frame", |a: Value| async move { blocking(move || crate::data::futures::frame(&a).map_err(|e| anyhow::anyhow!(e))).await });
    // the futures statistics kept for a symbol ("BTCUSDT"), and its funding rates ([timeMs, rate, markPrice] since sinceMs)
    r.method("charts.futures.stats", |a: Value| async move { Ok(crate::data::futures::stats(a["symbol"].as_str().unwrap_or("BTCUSDT"))) });
    r.method("charts.futures.funding", |a: Value| async move {
        let sym = a["symbol"].as_str().unwrap_or("BTCUSDT").to_string();
        let since = a["sinceMs"].as_i64().unwrap_or(0);
        Ok(json!(crate::data::futures::funding(&sym, since).iter().map(|p| json!([p.0, p.1, p.2])).collect::<Vec<_>>()))
    });
    // structural liquidity (SMC / ICT) of the smcliq indicator: the levels to draw on these bars
    r.method("charts.smc.levels", |a: Value| async move {
        let bars: Vec<Bar> = serde_json::from_value(a["bars"].clone()).unwrap_or_default();
        let inputs = a["inputs"].as_object().cloned().unwrap_or_default();
        let tf_seconds = a["tfSeconds"].as_f64().unwrap_or(60.0).max(1.0) as i64;
        let now = a["now"].as_i64().unwrap_or_else(|| chrono::Utc::now().timestamp());
        blocking(move || {
            let (ep, dtf) = crate::core::smc::params_from_inputs(&inputs, &bars, tf_seconds);
            Ok(crate::core::smc::publish(&bars, &ep, dtf.as_deref(), tf_seconds, now))
        })
        .await
    });
    let _ = scan::scan;
}

fn is_store_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 60 && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// A definition as the UI needs it (the JS object, plus custom / file).
pub fn def_json(d: &ind::Def) -> Value {
    let mut v = d.to_json();
    v["custom"] = json!(d.custom);
    v["file"] = json!(d.file);
    // reads-ahead outputs with the defaults (the UI keeps them out of rules)
    let defaults: Params = d.inputs.iter().map(|i| (i.key.clone(), i.def.clone())).collect();
    v["readsAhead"] = json!(d.outputs.iter().filter(|o| ind::reads_ahead(d, &o.key, &defaults)).map(|o| o.key.clone()).collect::<Vec<_>>());
    v
}

#[cfg(test)]
mod kept_tests {
    use super::*;
    fn bar(t: i64, c: f64) -> Bar {
        Bar { time: t, open: c, high: c, low: c, close: c, volume: 1.0 }
    }
    fn keep(base: u64, ver: u64, from: usize) -> Keep {
        Keep { key: "test-pane".into(), base, ver, from }
    }

    #[test]
    fn a_tail_on_the_kept_bars_gives_the_whole_series() {
        let all: Bars = (0..100).map(|i| bar(i, i as f64)).collect();
        assert_eq!(kept_bars(&keep(0, 1, 0), all.clone()).unwrap(), all);
        // a tick: the last bar changed, one more came
        let mut next = all.clone();
        next[99] = bar(99, 1000.0);
        next.push(bar(100, 1001.0));
        assert_eq!(kept_bars(&keep(1, 2, 99), next[99..].to_vec()).unwrap(), next);
        // nothing new: an empty tail keeps them all
        assert_eq!(kept_bars(&keep(2, 3, 101), vec![]).unwrap(), next);
        // a call built on a version that is not the kept one is refused (the page sends them all)
        assert!(kept_bars(&keep(1, 4, 99), next[99..].to_vec()).is_none());
        // so is one that starts past the kept bars
        assert!(kept_bars(&keep(3, 5, 500), vec![]).is_none());
        assert!(kept_bars(&Keep { key: "never-seen".into(), base: 7, ver: 8, from: 3 }, vec![]).is_none());
    }
}
