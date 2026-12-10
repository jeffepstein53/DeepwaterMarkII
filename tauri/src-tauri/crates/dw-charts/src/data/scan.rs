//! Port of server.js mapLimit and the /api/scan route body (src/charts/data/Scan.{h,cpp}): rules checked on the latest
//! bar of many symbols at once. UI-free, so the local HTTP API and the screener panel use it.
use super::providers;
use crate::core::backtest::{self as bt, js_string};
use crate::core::types::*;
use futures::stream::{self, StreamExt};
use serde_json::{json, Value};

/// /api/scan: the first 150 symbols, 4 at a time, 400 bars of `tf` each; for each symbol
/// {symbol, pass, passes: [bool per rule], close} or {symbol, error}. `symbol` is echoed as sent.
pub async fn scan(symbols: &[Value], tf: &str, indicators: &Params, rules: &[Value]) -> Vec<Value> {
    let symbols: Vec<Value> = symbols.iter().take(150).cloned().collect();
    // buffered keeps the item order (results in item order, as mapLimit)
    stream::iter(symbols.into_iter().map(|symbol| {
        let (tf, inds, rules) = (tf.to_string(), indicators.clone(), rules.to_vec());
        async move {
            let r = providers::get_candles(&js_string(Some(&symbol)), &tf, 400).await;
            let c = match r {
                Ok(c) => c,
                Err(e) => return json!({ "symbol": symbol, "error": e.message }),
            };
            let candles = c.candles;
            // the rules' indicators (built-in, or Pine / custom JS that wait on their own threads) off the async workers
            let sym = symbol.clone();
            let res = tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
                let symbol = sym;
                // computed for this symbol as on its chart (its exchange's trading day for VWAP / pivots, Pine's syminfo)
                let _scope = crate::core::pine_ind::SymbolScope::new(&js_string(Some(&symbol)));
                let mut resolver = bt::Resolver::new(&candles, inds);
                let i = candles.len() as i64 - 1;
                if i < 0 {
                    anyhow::bail!("Cannot read properties of undefined (reading 'close')");
                }
                let mut passes = vec![];
                let mut all = true;
                for rule in &rules {
                    let p = resolver.condition(&Value::Object(rule.as_object().cloned().unwrap_or_default()))?.test(i)?;
                    passes.push(Value::Bool(p));
                    all = all && p;
                }
                Ok(json!({ "symbol": symbol, "pass": all, "passes": passes, "close": jnum(candles[i as usize].close) }))
            })
            .await
            .unwrap_or_else(|e| Err(anyhow::anyhow!("{e}")));
            res.unwrap_or_else(|e| json!({ "symbol": symbol, "error": e.to_string() }))
        }
    }))
    .buffered(4)
    .collect()
    .await
}
