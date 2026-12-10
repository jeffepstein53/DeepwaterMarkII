//! The tools of the skills the AI half owns (the Qt app's DataTools, OrderFlowTools, BacktestTools, Tools.cpp), declared
//! in dw_core::tools with their clock class and their external flag in one place (`all`), as the Qt app's Tools::Tools().
//! Every tool not named AsOf or Timeless is Live: refused in evaluation mode (closed by default).
//! The "ml" skill's tools are the ML half's (dw-ml).
pub mod backtest;
pub mod data;
pub mod markets;
pub mod orderflow;

use dw_core::tools::{Clock, ToolDef, ToolResult};
use serde_json::{json, Value};

pub const MAX_CHARS: usize = 6000;

/// Every tool of this crate, its clock and external flag set (the Qt app's setClock / external lists).
pub fn all() -> Vec<ToolDef> {
    let mut v = data::tools();
    v.extend(orderflow::tools());
    v.extend(markets::tools());
    v.extend(backtest::tools());
    const AS_OF: [&str; 9] = ["get_technical_coverage", "get_technical_data", "get_footprint", "get_order_book", "get_open_interest", "get_macro_facts", "bt_run", "bt_quant_checks", "bt_trials"];
    const TIMELESS: [&str; 1] = ["bt_indicators"];
    // tools whose results hold third parties' text (headlines, summaries, research notes)
    const EXTERNAL: [&str; 5] = ["get_news", "get_squawk", "get_bank_research", "get_session_recap", "get_stock"];
    for n in AS_OF.iter().chain(TIMELESS.iter()).chain(EXTERNAL.iter()) {
        assert!(v.iter().any(|t| t.name == *n), "no tool named {n}");
    }
    v.into_iter()
        .map(|t| {
            let n = t.name.clone();
            let t = if AS_OF.contains(&n.as_str()) { t.clock(Clock::AsOf) } else if TIMELESS.contains(&n.as_str()) { t.clock(Clock::Timeless) } else { t };
            if EXTERNAL.contains(&n.as_str()) { t.external() } else { t }
        })
        .collect()
}

/// The read_data skill's tools (the stdio bridge lists them without the app's registry).
pub fn read_data() -> Vec<ToolDef> {
    all().into_iter().filter(|t| t.skill == "read_data").collect()
}

// ------------------------------------------------------------------------------------------------ helpers
pub fn num(v: f64, dec: usize) -> String {
    if v.is_finite() { format!("{v:.dec$}") } else { "n/a".into() }
}
pub fn num2(v: f64) -> String {
    num(v, 2)
}
pub fn pct(v: f64, dec: usize) -> String {
    if v.is_finite() { format!("{}{v:.dec$}%", if v > 0.0 { "+" } else { "" }) } else { "n/a".into() }
}
pub fn signed(v: f64, dec: usize) -> String {
    if v.is_finite() { format!("{}{v:.dec$}", if v > 0.0 { "+" } else { "" }) } else { "n/a".into() }
}
/// "12 s ago", "7 min ago", "2.5 h ago": how old a datum is, so a tool never hands over an old figure as a fresh one.
pub fn age_text_ms(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    if s < 90 {
        format!("{s} s ago")
    } else if s < 5400 {
        format!("{} min ago", (s + 30) / 60)
    } else {
        format!("{:.1} h ago", s as f64 / 3600.0)
    }
}
pub fn age_text(t: Option<chrono::DateTime<chrono::Utc>>) -> String {
    match t {
        Some(t) => age_text_ms((chrono::Utc::now() - t).num_milliseconds()),
        None => "unknown age".into(),
    }
}
pub fn utc(t: Option<chrono::DateTime<chrono::Utc>>) -> String {
    t.map(|t| t.format("%Y-%m-%d %H:%M").to_string() + " UTC").unwrap_or_else(|| "n/a".into())
}
pub fn utc_s(secs: i64, fmt: &str) -> String {
    chrono::DateTime::from_timestamp(secs, 0).map(|t| t.format(fmt).to_string()).unwrap_or_default()
}
/// `tail`: what must be said even when the list before it is cut (how old the data is, what is not available).
pub fn cap(mut s: String, tail: &str) -> String {
    let room = MAX_CHARS.saturating_sub(tail.chars().count());
    if s.chars().count() > room {
        s = s.chars().take(room).collect::<String>() + &format!("\n[cut: result longer than {MAX_CHARS} characters; ask for less]") + if tail.is_empty() { "" } else { "\n" };
    }
    s + tail
}
pub fn ok_text(s: String) -> ToolResult {
    ToolResult::ok(cap(s, ""))
}
pub fn ok_tail(s: String, tail: &str) -> ToolResult {
    ToolResult::ok(cap(s, tail))
}
pub fn fail(s: impl Into<String>) -> ToolResult {
    ToolResult::err(s)
}
pub fn str_arg(a: &Value, k: &str) -> String {
    a.get(k).and_then(|v| v.as_str()).map(|s| s.trim().to_string()).unwrap_or_default()
}
/// An integer argument (a number or a numeric string), `def` when absent, bounded.
pub fn int_arg(a: &Value, k: &str, def: i64, lo: i64, hi: i64) -> i64 {
    let v = a.get(k);
    let n = match v {
        Some(Value::Number(n)) => n.as_f64().map(|x| x as i64).unwrap_or(def),
        // "20.0" counts as 20; what is not a number ("twenty") is the default, not 0
        Some(Value::String(s)) if !s.trim().is_empty() => {
            let t = s.trim();
            t.parse::<i64>().ok().or_else(|| t.parse::<f64>().ok().filter(|x| x.is_finite()).map(|x| x as i64)).unwrap_or(def)
        }
        _ => def,
    };
    n.clamp(lo, hi)
}
pub fn list_arg(a: &Value, k: &str) -> Vec<String> {
    let mut out: Vec<String> = match a.get(k) {
        Some(Value::Array(x)) => x.iter().map(|v| v.as_str().map(String::from).unwrap_or_else(|| v.to_string())).collect(),
        Some(Value::String(s)) => s.split([',', ';']).map(String::from).collect(),
        _ => vec![],
    };
    for s in out.iter_mut() {
        *s = s.trim().to_string();
    }
    out.retain(|s| !s.is_empty());
    out
}
pub fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}
pub fn s(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

pub fn schema(props: Vec<(&str, Value)>, required: &[&str]) -> Value {
    let mut p = serde_json::Map::new();
    for (k, v) in props {
        p.insert(k.into(), v);
    }
    let mut o = json!({ "type": "object", "properties": p });
    if !required.is_empty() {
        o["required"] = json!(required);
    }
    o
}
pub fn sstr(d: &str) -> Value {
    json!({ "type": "string", "description": d })
}
pub fn sint(d: &str) -> Value {
    json!({ "type": "integer", "description": d })
}

/// Calls another domain's RPC method (registered in the same app); the error text otherwise.
pub async fn rpc(method: &str, args: Value) -> Result<Value, String> {
    dw_core::rpc::call(method, args).await
}
