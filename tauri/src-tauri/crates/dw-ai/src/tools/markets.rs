//! The read_data tools of the data the other tools did not reach (the 2026-12 audit): currency strength, the session
//! recap, the Bias widgets (monetary bias, economic surprises, risk regime, trend, carry), Geo (sea traffic at the chokepoints, Russian
//! oil exports, crop health), Economy › Activity (NO2), the Rail Freight widget, the systemic banks' registry, and the equity widgets (a stock's
//! profile / analysts / ownership / financials, market movers, index members, the corporate calendar, 13F funds,
//! Congress trades, FRED's US economy, crypto sentiment). Each reads what its page or widget reads (the same RPC
//! methods), so the numbers are the ones the user sees; the text is English (the tools run in i18n::english).
use super::*;
use dw_core::tools::{ToolCaller, ToolDef, ToolResult};
use serde_json::{json, Value};

const SK: &str = "read_data";

/// "$1.23T", "$45.6B", "$789M", "$12.3K".
fn money(v: f64) -> String {
    if !v.is_finite() {
        return "n/a".into();
    }
    let a = v.abs();
    let (d, u) = if a >= 1e12 { (1e12, "T") } else if a >= 1e9 { (1e9, "B") } else if a >= 1e6 { (1e6, "M") } else if a >= 1e3 { (1e3, "K") } else { (1.0, "") };
    format!("{}${:.2}{u}", if v < 0.0 { "-" } else { "" }, a / d)
}
/// 1.23T / 45.6B / 789M without a currency (shares, tonnes).
fn big(v: f64) -> String {
    money(v).replacen('$', "", 1)
}
fn opt_num(v: &Value, dec: usize) -> String {
    num(f(v), dec)
}
fn opt_pct(v: &Value, dec: usize) -> String {
    pct(f(v), dec)
}
/// A JSON string without its quotes, a number as written, "" for null.
fn txt(v: &Value) -> String {
    match v {
        Value::String(x) => x.clone(),
        Value::Null => String::new(),
        x => x.to_string(),
    }
}
fn arr(v: &Value) -> &[Value] {
    v.as_array().map(|a| a.as_slice()).unwrap_or(&[])
}
async fn call(method: &str, args: Value) -> Result<Value, ToolResult> {
    rpc(method, args).await.map_err(|e| fail(format!("error: {e}")))
}
/// The key a page needs, said the way the tools say it (only the user can add it).
fn needs_key(what: &str, place: &str) -> ToolResult {
    fail(format!("not available: {what} needs the user's own key or contact, entered in {place}. Only the user can add it; nothing was read."))
}

// ------------------------------------------------------------------------------------------------ currency strength
const TF: [(&str, &str); 6] = [("5m", "M5"), ("15m", "M15"), ("1h", "H1"), ("4h", "H4"), ("1d", "D1"), ("1w", "W1")];

async fn currency_strength(a: Value, _c: ToolCaller) -> ToolResult {
    let tf_in = str_arg(&a, "timeframe").to_lowercase();
    let (tf_name, tf) = TF.iter().find(|(n, _)| *n == tf_in).copied().unwrap_or(("1h", "H1"));
    let bars = int_arg(&a, "bars", 24, 2, 500) as usize;
    let v = match call("fxStrength.load", json!({ "timeframe": tf })).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let ccys: Vec<String> = arr(&v["currencies"]).iter().map(|c| s(c).to_string()).collect();
    let times: Vec<i64> = arr(&v["times"]).iter().filter_map(|t| t.as_i64()).collect();
    if ccys.is_empty() || times.len() < 2 {
        return fail(format!("currency strength not loaded yet{}", if s(&v["error"]).is_empty() { String::new() } else { format!(": {}", s(&v["error"])) }));
    }
    let from = times.len().saturating_sub(bars + 1);
    let mut sum = vec![0.0; ccys.len()];
    let mut n = vec![0usize; ccys.len()];
    for (p, closes) in arr(&v["pairs"]).iter().zip(arr(&v["close"])) {
        let (b, q) = (p["base"].as_u64().unwrap_or(99) as usize, p["quote"].as_u64().unwrap_or(99) as usize);
        let c = arr(closes);
        // the first and last closes of the window that are numbers
        let first = c[from.min(c.len())..].iter().map(f).find(|x| x.is_finite() && *x > 0.0);
        let last = c.iter().rev().map(f).find(|x| x.is_finite() && *x > 0.0);
        let (Some(x0), Some(x1)) = (first, last) else { continue };
        let ret = (x1 / x0 - 1.0) * 100.0;
        if b < ccys.len() && q < ccys.len() {
            sum[b] += ret;
            n[b] += 1;
            sum[q] -= ret;
            n[q] += 1;
        }
    }
    let mut rows: Vec<(String, f64, usize)> = ccys.iter().enumerate().map(|(i, c)| (c.clone(), if n[i] > 0 { sum[i] / n[i] as f64 } else { f64::NAN }, n[i])).collect();
    rows.sort_by(|x, y| y.1.partial_cmp(&x.1).unwrap_or(std::cmp::Ordering::Equal));
    let mut out = format!(
        "Currency strength (Global › Currency Strength), computed by Deepwater: each major's unweighted mean % move against the seven others over the last {} {tf_name} bars, {} → {} (the eight values sum to about zero)\nrank | currency | strength % | pairs\n",
        times.len() - 1 - from,
        utc_s(times[from], "%Y-%m-%d %H:%M UTC"),
        utc_s(*times.last().unwrap(), "%Y-%m-%d %H:%M UTC")
    );
    for (i, (c, v, k)) in rows.iter().enumerate() {
        out += &format!("{} | {c} | {} | {k}\n", i + 1, pct(*v, 3));
    }
    ok_text(out)
}

// ------------------------------------------------------------------------------------------------ session recap
const RECAP_ASSETS: [(&str, &str, usize); 12] = [
    ("ES=F", "S&P 500 futures", 1),
    ("NQ=F", "Nasdaq 100 futures", 1),
    ("YM=F", "Dow futures", 1),
    ("XAUUSD", "Gold", 1),
    ("XAGUSD", "Silver", 2),
    ("EURUSD", "EUR/USD", 4),
    ("USDJPY", "USD/JPY", 2),
    ("EURGBP", "EUR/GBP", 4),
    ("WTI", "WTI crude", 2),
    ("NATGAS", "Natural gas", 3),
    ("BTCUSD", "Bitcoin", 0),
    ("ETHUSD", "Ether", 1),
];

async fn session_recap(a: Value, _c: ToolCaller) -> ToolResult {
    use chrono::{DateTime, Duration, Utc};
    let want = int_arg(&a, "sessions", 3, 1, 6) as usize;
    let headlines = int_arg(&a, "headlines", 6, 0, 20) as usize;
    let now = Utc::now();
    let v = match call("wire.sessions", json!({ "from": (now - Duration::days(4)).to_rfc3339(), "to": now.to_rfc3339() })).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let parse = |x: &Value| DateTime::parse_from_rfc3339(s(x)).ok().map(|t| t.with_timezone(&Utc));
    let mut sessions: Vec<(String, DateTime<Utc>, DateTime<Utc>)> =
        arr(&v).iter().filter_map(|x| Some((s(&x["name"]).to_string(), parse(&x["start"])?, parse(&x["end"])?))).filter(|(_, st, _)| *st <= now).collect();
    sessions.sort_by_key(|x| x.1);
    let sessions: Vec<_> = sessions.into_iter().rev().take(want).collect();
    if sessions.is_empty() {
        return fail("no trading session in the last four days");
    }
    // 15-minute bars of the twelve markets the recap tracks (Yahoo, 5 days), fetched together
    let series = futures::future::join_all(RECAP_ASSETS.iter().map(|(sym, _, _)| dw_market::candles::candles(sym, "15m", "5d", Some(300)))).await;
    let mut out = "Session recap (Global › Session Recap): each session's moves of the 12 markets it tracks (15-minute Yahoo bars, open of the session's first bar to the close of its last), its releases and headlines from the wire, newest session first\n".to_string();
    for (name, st, en) in &sessions {
        let live = now < *en;
        out += &format!("\n== {name} session {} → {} UTC{} ==\nmarket | change | high | low\n", st.format("%Y-%m-%d %H:%M"), en.format("%H:%M"), if live { " (LIVE, still open)" } else { "" });
        let (t0, t1) = (st.timestamp(), en.timestamp());
        for ((_, label, dec), ser) in RECAP_ASSETS.iter().zip(&series) {
            let bars: Vec<_> = ser.bars.iter().filter(|b| b.t >= t0 && b.t < t1).collect();
            if bars.is_empty() {
                out += &format!("{label} | no bars | | \n");
                continue;
            }
            let hi = bars.iter().map(|b| b.h).fold(f64::NEG_INFINITY, f64::max);
            let lo = bars.iter().map(|b| b.l).fold(f64::INFINITY, f64::min);
            out += &format!("{label} | {} | {} | {}\n", pct((bars.last().unwrap().c / bars[0].o - 1.0) * 100.0, 2), num(hi, *dec), num(lo, *dec));
        }
        let items = dw_news::wire::between(*st, (*en).min(now));
        let rel: Vec<_> = items.iter().filter(|i| matches!(i.kind, dw_news::wire::Kind::Release)).collect();
        let hl: Vec<_> = items.iter().filter(|i| matches!(i.kind, dw_news::wire::Kind::Headline)).collect();
        out += &format!("releases: {} | headlines: {}\n", rel.len(), hl.len());
        for r in rel.iter().take(8) {
            out += &format!("  release {} | {} | {}\n", r.time.format("%H:%M"), r.currency, r.text);
        }
        for h in hl.iter().take(headlines) {
            out += &format!("  headline {} | {} | {}\n", h.time.format("%H:%M"), h.source, h.text);
        }
    }
    ok_text(out)
}

// ------------------------------------------------------------------------------------------------ bias
async fn monetary_bias(_a: Value, _c: ToolCaller) -> ToolResult {
    // the banks' implied paths load with the central banks (as the Rates page asks for them): the same wait as
    // get_central_banks, six rates in and the Fed's odds priced (≤ 15 s)
    let _ = rpc("centralbanks.refreshOdds", json!({ "maxAgeSec": 300 })).await;
    for _ in 0..30 {
        let list = rpc("centralbanks.list", Value::Null).await.unwrap_or(Value::Null);
        let rates = arr(&list).iter().filter(|b| b["rate"].is_number()).count();
        let fed = arr(&list).iter().find(|b| s(&b["id"]) == "FED").map(|b| b["priced"].as_bool().unwrap_or(false)).unwrap_or(true);
        if rates >= 6 && fed {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    // the six banks a market prices (Fed, ECB, BoE, BoJ, SNB, BoC; the RBA and RBNZ have none Deepwater reads) come in
    // one after the other: up to 10 s more for the last ones
    let mut v = Value::Null;
    for _ in 0..20 {
        v = match call("bias.monetary", Value::Null).await {
            Ok(v) => v,
            Err(e) => return e,
        };
        if v["priced"].as_u64().unwrap_or(0) >= 6 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    let mut out = "Monetary bias (Bias › Monetary), computed by Deepwater from the market-implied path of each central bank: path = implied change of the policy rate by the last priced meeting within 6 months (bp); week / month = how much that path was repriced; SCORE = 100 × (0.6 × clamp(path/100) + 0.4 × clamp(mean(week, month)/25)); HAWKISH ≥ 15, DOVISH ≤ −15\nbank | currency | rate | next meeting | next meeting bp | path bp (meetings) | week bp | month bp | score | bias\n".to_string();
    for r in arr(&v["rows"]) {
        if r["priced"].as_bool() != Some(true) {
            out += &format!("{} | {} | {} | {} | not priced by any market Deepwater reads\n", s(&r["code"]), s(&r["ccy"]), opt_num(&r["rate"], 2), s(&r["nextMeeting"]));
            continue;
        }
        out += &format!(
            "{} | {} | {}% | {} | {} | {} ({}) | {} | {} | {} | {}\n",
            s(&r["code"]), s(&r["ccy"]), opt_num(&r["rate"], 2), s(&r["nextMeeting"]), signed(f(&r["nextBp"]), 1), signed(f(&r["pathBp"]), 1),
            r["meetings"].as_u64().unwrap_or(0), signed(f(&r["weekBp"]), 1), signed(f(&r["monthBp"]), 1), opt_num(&r["score"], 0),
            if s(&r["label"]).is_empty() { "n/a" } else { s(&r["label"]) }
        );
    }
    out += "\nPairs (score = (base score − quote score) / 2, carry = policy rate base − quote): BULLISH ≥ 15, BEARISH ≤ −15\npair | score | carry % | bias\n";
    for p in arr(&v["pairs"]) {
        if p["score"].is_null() && p["carry"].is_null() {
            continue;
        }
        out += &format!("{} | {} | {} | {}\n", s(&p["pair"]), opt_num(&p["score"], 0), opt_num(&p["carry"], 2), if s(&p["label"]).is_empty() { "n/a" } else { s(&p["label"]) });
    }
    ok_text(out)
}

async fn economic_surprises(a: Value, _c: ToolCaller) -> ToolResult {
    let releases = int_arg(&a, "releases", 4, 0, 12) as usize;
    let v = match call("bias.surprise", Value::Null).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let mut out = format!(
        "Economic surprise index (Bias › Surprises), computed by Deepwater from the recorded economic calendar (since {}): per currency, 100 × tanh(Σ w·d·z / (Σ w·d + 2)) over 90 days, z = the release's surprise oriented so + is good for the currency (unemployment inverted), scaled and capped at ±3; w = 1 high, 0.5 medium, 0.25 low impact; d halves every 30 days. Few releases move it little.\ncurrency | index | week ago | month ago | releases (beats / misses)\n",
        s(&v["since"])
    );
    for r in arr(&v["rows"]) {
        out += &format!("{} | {} | {} | {} | {} ({} / {})\n", s(&r["ccy"]), opt_num(&r["value"], 1), opt_num(&r["weekAgo"], 1), opt_num(&r["monthAgo"], 1),
            r["count"].as_u64().unwrap_or(0), r["beats"].as_u64().unwrap_or(0), r["misses"].as_u64().unwrap_or(0));
    }
    if releases > 0 {
        out += "\nLatest releases counted (z: oriented surprise in scale units)\ncurrency | time | release | actual | forecast | z | impact\n";
        for r in arr(&v["rows"]) {
            for x in arr(&r["releases"]).iter().take(releases) {
                out += &format!("{} | {} | {} | {} | {} | {} | {}\n", s(&r["ccy"]), s(&x["time"]), s(&x["title"]), txt(&x["actual"]), txt(&x["forecast"]), opt_num(&x["z"], 2), txt(&x["impact"]));
            }
        }
    }
    ok_text(out)
}

async fn risk_regime(_a: Value, _c: ToolCaller) -> ToolResult {
    let v = match call("risk.regime", json!({})).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    if !s(&v["error"]).is_empty() && arr(&v["rows"]).is_empty() {
        return fail(format!("risk regime not available: {}", s(&v["error"])));
    }
    let mut out = format!(
        "Risk regime (Bias › Regime), computed by Deepwater: the risk-on / risk-off composite (0 = extreme risk-off, 100 = extreme risk-on) now {} ({}), a week ago {}, a month ago {}; trend {} (signal {}); updated {}\nHow each major currency has moved with that composite over {} days (beta and correlation of its daily moves to the composite's), and what the current regime means for it\ncurrency | beta | correlation | score | reading\n",
        opt_num(&v["value"], 1), ["EXTREME OFF", "RISK-OFF", "NEUTRAL", "RISK-ON", "EXTREME ON"].get(v["zone"].as_u64().unwrap_or(9) as usize).copied().unwrap_or("n/a"), opt_num(&v["weekAgo"], 1), opt_num(&v["monthAgo"], 1), s(&v["trend"]), opt_num(&v["signal"], 2),
        s(&v["updated"]), v["samples"].as_u64().unwrap_or(0)
    );
    for r in arr(&v["rows"]) {
        out += &format!("{} | {} | {} | {} | {}\n", s(&r["ccy"]), opt_num(&r["beta"], 3), opt_num(&r["correlation"], 2), signed(f(&r["score"]), 0), s(&r["label"]));
    }
    ok_text(out)
}

async fn trend_bias(a: Value, _c: ToolCaller) -> ToolResult {
    let filter = str_arg(&a, "filter").to_lowercase();
    let top = int_arg(&a, "top", 0, 0, 200) as usize;
    // the scan reads the 127 instruments' closes (cached for 30 min): wait for it, up to 40 s
    let mut v = Value::Null;
    for i in 0..41 {
        v = match call("bias.trend", json!({})).await {
            Ok(v) => v,
            Err(e) => return e,
        };
        if v["pending"].as_u64().unwrap_or(0) == 0 || i == 40 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
    let p = &v["params"];
    let hz: Vec<String> = arr(&p["horizons"]).iter().map(|h| h.as_u64().unwrap_or(0).to_string()).collect();
    let mut rows: Vec<&Value> = arr(&v["rows"]).iter().filter(|r| {
        filter.is_empty() || [&r["symbol"], &r["name"], &r["category"], &r["group"]].iter().any(|x| s(x).to_lowercase().contains(&filter))
    }).collect();
    if rows.is_empty() {
        return fail(if filter.is_empty() { "trend bias not available".to_string() } else { format!("no instrument matches \"{filter}\"") });
    }
    let sc = |r: &Value| r["read"]["score"].as_i64().unwrap_or(-999);
    rows.sort_by_key(|r| std::cmp::Reverse(sc(r)));
    let mut out = format!(
        "Trend bias (Bias › Trend), computed by Deepwater from past daily closes only (Yahoo Finance; the session under way is not used): for each horizon h in trading days ({}), ratio = log return over h / (EWMA daily volatility, span {} days, × √h), capped at ±{}; score = 100 × mean of the capped ratios / {} (−100 … +100, BULLISH ≥ 15, BEARISH ≤ −15); alignment UP / DOWN when every horizon agrees, MIXED otherwise. For bond yields, bullish = yield rising.{}\nsymbol | name | category | last close (day) | daily vol % | {} | score | label | alignment\n",
        hz.join(", "), p["volWindow"].as_u64().unwrap_or(0), opt_num(&p["bound"], 1), opt_num(&p["bound"], 1),
        if v["pending"].as_u64().unwrap_or(0) > 0 { format!(" Still reading {} instruments.", v["pending"]) } else { String::new() },
        hz.iter().map(|h| format!("{h}d change % / ratio")).collect::<Vec<_>>().join(" | ")
    );
    // with `top`, the n strongest and the n weakest of those read, the others named after them
    let pick: Vec<&Value> = if top > 0 {
        let read: Vec<&Value> = rows.iter().copied().filter(|r| !r["read"].is_null()).collect();
        let n = top.min(read.len());
        let mut p: Vec<&Value> = if read.len() > 2 * n { read[..n].iter().chain(read[read.len() - n..].iter()).copied().collect() } else { read };
        p.extend(rows.iter().copied().filter(|r| r["read"].is_null()));
        p
    } else {
        rows
    };
    for r in pick {
        let x = &r["read"];
        if x.is_null() {
            out += &format!("{} | {} | {} | n/a: {}\n", s(&r["symbol"]), s(&r["name"]), s(&r["category"]), if s(&r["error"]).is_empty() { "not read yet" } else { s(&r["error"]) });
            continue;
        }
        let cols: Vec<String> = arr(&x["horizons"]).iter().map(|h| format!("{} / {}", signed(f(&h["changePct"]), 1), signed(f(&h["ratio"]), 2))).collect();
        out += &format!("{} | {} | {} | {} ({}) | {} | {} | {} | {} | {}\n", s(&r["symbol"]), s(&r["name"]), s(&r["category"]), opt_num(&r["close"], r["decimals"].as_u64().unwrap_or(2) as usize), s(&r["asOf"]),
            opt_num(&x["dailyVolPct"], 2), cols.join(" | "), signed(f(&x["score"]), 0), s(&x["label"]), s(&x["alignment"]));
    }
    ok_text(out)
}

async fn carry_bias(a: Value, _c: ToolCaller) -> ToolResult {
    let filter = str_arg(&a, "filter").to_lowercase();
    // the scan reads the rates, the futures and the 64 instruments' closes: wait for it, up to 50 s
    let mut v = Value::Null;
    for i in 0..51 {
        v = match call("bias.carry", json!({})).await {
            Ok(v) => v,
            Err(e) => return e,
        };
        if v["pending"].as_u64().unwrap_or(0) == 0 || i == 50 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
    let p = &v["params"];
    let mut rows: Vec<&Value> = arr(&v["rows"]).iter().filter(|r| {
        filter.is_empty() || [&r["symbol"], &r["name"], &r["category"]].iter().any(|x| s(x).to_lowercase().contains(&filter))
    }).collect();
    if rows.is_empty() {
        return fail(if filter.is_empty() { "carry bias not available".to_string() } else { format!("no instrument matches \"{filter}\"") });
    }
    let sc = |r: &Value| r["read"]["score"].as_i64().unwrap_or(-999);
    rows.sort_by_key(|r| std::cmp::Reverse(sc(r)));
    let mut out = format!(
        "Carry bias (Bias › Carry), computed by Deepwater from past data only. Carry (% a year, + = holding the instrument long earns it): a pair = 3-month rate of the base − the quote's (OECD 3-month interbank, monthly; the BIS policy rate where the OECD series is missing or stale; CNH = China's onshore rates; a monthly average counts from the 1st of the next month + {} days); a commodity = (first contract − second) / second annualised by the months between them, + = backwardation (Databento daily bars, a day counted from the next); a US yield = the curve's slope 10Y − 2Y (US Treasury), + favouring holding the bond (against a rise of the yield). Ratio = carry / realised volatility annualised ({} sessions). Z = the ratio against its last {} years. Score = 100 × ({} × clamp(Z / {}) + {} × clamp(ratio / {})) / weights, −100 … +100, BULLISH ≥ 15, BEARISH ≤ −15. Commodities need the user's Databento key.{}\nsymbol | category | legs (rate, source, period) | carry | vol | ratio | z (sessions) | score | label | a month ago\n",
        p["lagDays"], p["volWindow"], p["zYears"], p["zWeight"], p["zBound"], p["levelWeight"], p["levelBound"],
        if v["pending"].as_u64().unwrap_or(0) > 0 { format!(" Still reading {} instruments.", v["pending"]) } else { String::new() },
    );
    for r in rows {
        let legs: Vec<String> = arr(&r["legs"]).iter().map(|l| format!("{} {} {} {}{}", s(&l["ccy"]), opt_num(&l["value"], 2), s(&l["kind"]), s(&l["period"]), if s(&l["note"]).is_empty() { String::new() } else { format!(" ({})", s(&l["note"])) })).collect();
        let x = &r["read"];
        if x.is_null() {
            out += &format!("{} | {} | {} | n/a: {}\n", s(&r["symbol"]), s(&r["category"]), legs.join("; "), if s(&r["error"]).is_empty() { "not read yet" } else { s(&r["error"]) });
            continue;
        }
        out += &format!("{} | {} | {} | {} | {} | {} | {} ({}) | {} | {} | {}\n", s(&r["symbol"]), s(&r["category"]), legs.join("; "), signed(f(&x["carry"]), 2), opt_num(&x["vol"], 2), signed(f(&x["ratio"]), 2),
            if x["z"].is_null() { "n/a".to_string() } else { signed(f(&x["z"]), 2) }, x["zDays"], signed(f(&x["score"]), 0), s(&x["label"]), if x["monthAgo"].is_null() { "n/a".to_string() } else { signed(f(&x["monthAgo"]), 0) });
    }
    ok_text(out)
}

/// Polls a bias scan until it has read everything (or `secs` passed).
async fn scan_of(method: &str, secs: u64) -> Result<Value, ToolResult> {
    let mut v = Value::Null;
    for i in 0..=secs {
        v = call(method, json!({})).await?;
        if v["pending"].as_u64().unwrap_or(0) == 0 || i == secs {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
    Ok(v)
}
fn rows_matching<'a>(v: &'a Value, filter: &str) -> Vec<&'a Value> {
    arr(&v["rows"]).iter().filter(|r| filter.is_empty() || [&r["symbol"], &r["name"], &r["category"]].iter().any(|x| s(x).to_lowercase().contains(filter))).collect()
}

async fn positioning_bias(a: Value, _c: ToolCaller) -> ToolResult {
    let filter = str_arg(&a, "filter").to_lowercase();
    let v = match scan_of("bias.positioning", 40).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let p = &v["params"];
    let mut rows = rows_matching(&v, &filter);
    if rows.is_empty() {
        return fail(if filter.is_empty() { "positioning bias not available".to_string() } else { format!("no instrument matches \"{filter}\"") });
    }
    // instruments with a contract first, by score
    rows.sort_by_key(|r| (s(&r["error"]) == "Not available", std::cmp::Reverse(r["read"]["score"].as_i64().unwrap_or(-999))));
    let mut out = format!(
        "Positioning bias (Bias › Positioning), computed by Deepwater from the CFTC's weekly Commitments of Traders (futures only): speculators = Leveraged Funds (TFF report) for financial contracts, Large Speculators (Legacy non-commercials) for commodities; net % = (long − short) / open interest, in the instrument's sign (a USD/XXX pair reads the XXX contract reversed); z = net % against its last {} published weeks; score = 0 while |z| ≤ {}, beyond it contrarian (crowded long → negative, crowded short → positive), full ±100 at |z| = {}; BULLISH ≥ 15, BEARISH ≤ −15. A week (Tuesday's positions) is used only from its publication (Friday 15:30 New York). Instruments without a CFTC contract of their own: not available.{}\nsymbol | contract (code) | speculators | positions of (published) | net contracts | open interest | net % | 4-week change pts | z (weeks) | score | label | extreme\n",
        p["window"], opt_num(&p["threshold"], 1), opt_num(&p["full"], 1),
        if v["pending"].as_u64().unwrap_or(0) > 0 { format!(" Still reading {} contracts.", v["pending"]) } else { String::new() },
    );
    for r in rows {
        let x = &r["read"];
        if x.is_null() {
            out += &format!("{} | {} | n/a: {}\n", s(&r["symbol"]), if s(&r["contract"]).is_empty() { "none".to_string() } else { format!("{} ({})", s(&r["contract"]), s(&r["code"])) },
                if s(&r["error"]).is_empty() { "not read yet" } else { s(&r["error"]) });
            continue;
        }
        out += &format!("{} | {} ({}){} | {} | {} ({}) | {} | {} | {} | {} | {} ({}) | {} | {} | {}\n", s(&r["symbol"]), s(&r["contract"]), s(&r["code"]), if r["reversed"].as_bool().unwrap_or(false) { " read reversed" } else { "" },
            s(&r["group"]), s(&x["date"]), s(&x["published"]).get(..10).unwrap_or(""), opt_num(&x["net"], 0), opt_num(&x["oi"], 0), signed(f(&x["netPct"]), 1),
            if x["change4w"].is_null() { "n/a".to_string() } else { signed(f(&x["change4w"]), 1) }, signed(f(&x["z"]), 2), x["weeks"], signed(f(&x["score"]), 0), s(&x["label"]),
            if s(&x["extreme"]).is_empty() { "-" } else { s(&x["extreme"]) });
    }
    ok_text(out)
}

async fn cycle_bias(a: Value, _c: ToolCaller) -> ToolResult {
    let filter = str_arg(&a, "filter").to_lowercase();
    // the read waits for the Economy store (up to 90 s on a cold start), then is immediate
    let v = match scan_of("bias.cycle", 100).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let p = &v["params"];
    let zones = arr(&v["zones"]);
    let mut rows = rows_matching(&v, &filter);
    if rows.is_empty() && zones.is_empty() {
        return fail(if filter.is_empty() { "economic cycle bias not available".to_string() } else { format!("no instrument matches \"{filter}\"") });
    }
    // instruments with a read first, by score
    rows.sort_by_key(|r| (r["read"].is_null(), std::cmp::Reverse(r["read"]["score"].as_i64().unwrap_or(-999))));
    let table: Vec<String> = ["fx", "equity", "bonds", "commodities", "gold", "crypto"]
        .iter()
        .map(|c| {
            let t = &p["table"][*c];
            format!("{c} {}/{}/{}/{}", t["recovery"], t["overheating"], t["stagflation"], t["slowdown"])
        })
        .collect();
    let gw: Vec<String> = p["globalWeights"].as_object().map(|o| o.iter().map(|(k, w)| format!("{k} {}", opt_num(w, 2))).collect()).unwrap_or_default();
    let mut out = format!(
        "Economic cycle bias (Bias › Economic cycle), computed by Deepwater from the Economy store (complements the economic surprises: this is the state and direction of the cycle, not the gap to forecasts). Per zone: growth = OECD business confidence (centred on 100; used in place of a PMI, which has no free history; for the US and China the OECD builds it from the PMI), inflation = core inflation y/y (China: headline, no core series). A month's value counts from the 1st of the next month + {} days (confidence) / {} days (inflation); a quarterly value is for the quarter's last month; nothing published later is used. G = weighted mean of clamp((BCI − 100) / {}, ±1) (weight {}) and clamp(Δ3m / {}, ±1) (weight {}); I = the same with (core − target) / {} (weight {}) and Δ3m / {} (weight {}); without a Δ3m the level alone. Quadrant: G ≥ 0 & I < 0 RECOVERY, both ≥ 0 OVERHEATING, G < 0 & I ≥ 0 STAGFLATION, both < 0 SLOWDOWN; strength k = min(1, min(|G|, |I|) / {}). Global cycle (commodities, gold, crypto) = weighted G and I of {} renormalised over the zones read. Score = round(table[class][quadrant] × k) with the table (recovery/overheating/stagflation/slowdown) {}; a pair = round((s_base − s_quote) / 2), DXY = the USD's; US yields in the long-bond sense (+ favours holding the bond, against a rise of the yield). BULLISH ≥ 15, BEARISH ≤ −15. STALE = latest data more than {} months old (still classified).{}\n",
        p["bciLagDays"], p["inflLagDays"], opt_num(&p["gLevelScale"], 2), opt_num(&p["gLevelWeight"], 2), opt_num(&p["gMomScale"], 2), opt_num(&p["gMomWeight"], 2),
        opt_num(&p["iLevelScale"], 2), opt_num(&p["iLevelWeight"], 2), opt_num(&p["iMomScale"], 2), opt_num(&p["iMomWeight"], 2), opt_num(&p["edge"], 2), gw.join(", "), table.join("; "), p["staleMonths"],
        if v["pending"].as_u64().unwrap_or(0) > 0 { " Still reading the economic data.".to_string() } else { String::new() },
    );
    let axis = |x: &Value| {
        if x.is_null() {
            return "n/a".to_string();
        }
        let ch = if x["change3m"].is_null() { "n/a".to_string() } else { signed(f(&x["change3m"]), 2) };
        format!("{} for {}{} (known from {}), Δ3m {}", opt_num(&x["level"], 2), s(&x["asOf"]).get(..7).unwrap_or(""), if x["quarterly"].as_bool().unwrap_or(false) { " (quarter's last month)" } else { "" }, s(&x["knownFrom"]), ch)
    };
    let num_or = |x: &Value, d: usize| if x.is_null() { "n/a".to_string() } else { signed(f(x), d) };
    out += &format!("Zones (read on {}):\nzone | business confidence | inflation (series, target %) | G | I | quadrant | k | stale\n", s(&v["asOf"]));
    for z in zones {
        if !s(&z["error"]).is_empty() && z["quadrant"].is_null() {
            out += &format!("{} {} | n/a: {}\n", s(&z["iso2"]), s(&z["name"]), s(&z["error"]));
            continue;
        }
        out += &format!("{} {} | {} | {} ({}, target {}) | {} | {} | {} | {} | {}\n", s(&z["iso2"]), s(&z["name"]), axis(&z["growth"]), axis(&z["inflation"]), s(&z["inflationSeries"]), opt_num(&z["target"], 1),
            num_or(&z["g"], 2), num_or(&z["i"], 2), s(&z["quadrant"]), opt_num(&z["k"], 2), if z["stale"].as_bool().unwrap_or(false) { "STALE" } else { "-" });
    }
    let g = &v["global"];
    if g["quadrant"].is_null() {
        out += &format!("Global cycle: n/a ({})\n", if s(&g["error"]).is_empty() { "not read yet" } else { s(&g["error"]) });
    } else {
        let parts: Vec<String> = arr(&g["parts"]).iter().map(|x| format!("{} {:.0}%", s(&x["iso2"]), f(&x["weight"]) * 100.0)).collect();
        out += &format!("Global cycle ({}): G {} | I {} | {} | k {}{}\n", parts.join(", "), num_or(&g["g"], 2), num_or(&g["i"], 2), s(&g["quadrant"]), opt_num(&g["k"], 2), if g["stale"].as_bool().unwrap_or(false) { " | STALE" } else { "" });
    }
    out += "Instruments:\nsymbol | name | category | class | legs (ccy zone quadrant: cell × k = value) | score | label | stale\n";
    for r in rows {
        let x = &r["read"];
        if x.is_null() {
            out += &format!("{} | {} | {} | n/a: {}\n", s(&r["symbol"]), s(&r["name"]), s(&r["category"]), if s(&r["error"]).is_empty() { "not read yet" } else { s(&r["error"]) });
            continue;
        }
        let legs: Vec<String> = arr(&x["legs"]).iter().map(|l| format!("{}{} {}: {} × {} = {}", if s(&l["ccy"]).is_empty() { String::new() } else { format!("{} ", s(&l["ccy"])) }, s(&l["zone"]), s(&l["quadrant"]),
            l["cell"], opt_num(&l["k"], 2), signed(f(&l["value"]), 1))).collect();
        out += &format!("{} | {} | {} | {} | {} | {} | {} | {}\n", s(&r["symbol"]), s(&r["name"]), s(&r["category"]), s(&x["class"]), legs.join("; "), signed(f(&x["score"]), 0), s(&x["label"]),
            if x["stale"].as_bool().unwrap_or(false) { "STALE" } else { "-" });
    }
    ok_text(out)
}

// For src-tauri/crates/dw-ai/src/tools/markets.rs, beside positioning_bias / seasonality_bias (uses scan_of, rows_matching,
// s, f, signed, opt_num, arr, ok_text, fail that exist there). The RPC is bias.tot (crates/dw-market-tab/src/tot.rs).

async fn tot_bias(a: Value, _c: ToolCaller) -> ToolResult {
    let filter = str_arg(&a, "filter").to_lowercase();
    // the scan reads 24 futures' 10-year daily closes (once per 6 hours): wait for it, up to 45 s
    let v = match scan_of("bias.tot", 45).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let p = &v["params"];
    // a currency code also matches its pairs' legs (base / quote)
    let mut rows: Vec<&Value> = arr(&v["rows"]).iter().filter(|r| {
        filter.is_empty() || [&r["symbol"], &r["name"], &r["category"], &r["group"], &r["base"], &r["quote"]].iter().any(|x| s(x).to_lowercase().contains(&filter))
    }).collect();
    if rows.is_empty() {
        return fail(if filter.is_empty() { "terms of trade bias not available".to_string() } else { format!("no instrument matches \"{filter}\"") });
    }
    // pairs read first by score, then the pairs without a basket, the other instruments last
    let rank = |r: &Value| match s(&r["error"]) {
        "Not applicable" => 3,
        "No terms-of-trade basket for either currency." => 2,
        _ if r["read"].is_null() => 1,
        _ => 0,
    };
    rows.sort_by_key(|r| (rank(r), std::cmp::Reverse(r["read"]["score"].as_i64().unwrap_or(-999))));
    let hz: Vec<String> = arr(&p["horizons"]).iter().map(|h| h.as_u64().unwrap_or(0).to_string()).collect();
    let mut out = format!(
        "Terms of trade bias (Bias › Terms of trade), computed by Deepwater for currencies only, from past daily closes of continuous futures (Yahoo Finance; the session under way is not used). Index of a currency: ln ToT = cX × Σ wx ln(export price) − cM × Σ wm ln(import price), w = each commodity's share of its basket (sums to 1), cX / cM = the share of the country's TOTAL exports / imports the basket covers (JPY and EUR: imports only). Legs aligned on the union of their days, a close carried forward {} days at most. Change_h = the index's log change over h sessions ({}); z_h = change_h against the same change over the last {} years (at least {}); currency z = mean of the z_h; improving terms of trade = positive for the currency. Pair z = z(base) − z(quote), a currency without a basket counting as 0; score = 100 × clamp(z / {}, ±1), −100 … +100, BULLISH ≥ 15, BEARISH ≤ −15. Caveats: continuous futures jump at contract rolls; coal is left out of AUD (its series stopped in Dec 2025); DC=F (US Class III milk) is a weak proxy for NZ dairy; TTF=F starts in Oct 2017.{}{}\n",
        p["carryDays"], hz.join(", "), opt_num(&p["zYears"], 1), opt_num(&p["zMinYears"], 1), opt_num(&p["zBound"], 1),
        if v["pending"].as_u64().unwrap_or(0) > 0 { " Still reading the futures." } else { "" },
        if arr(&v["failed"]).is_empty() { String::new() } else { format!(" Not read: {}.", arr(&v["failed"]).iter().map(s).collect::<Vec<_>>().join(", ")) },
    );
    // the currencies first: what moved each index
    out += &format!("currency | basket coverage | as of | {} | z | alone score | largest contributions over the longest horizon (ticker side weight: price change % → log pts)\n",
        hz.iter().map(|h| format!("{h}d index % (exports %, imports %) z")).collect::<Vec<_>>().join(" | "));
    let ccy_filter = |c: &str| filter.is_empty() || rows.iter().any(|r| s(&r["base"]) == c || s(&r["quote"]) == c);
    for c in arr(&v["currencies"]).iter().filter(|c| ccy_filter(s(&c["ccy"]))) {
        let x = &c["read"];
        if x.is_null() {
            out += &format!("{} | n/a: {}\n", s(&c["ccy"]), if s(&c["error"]).is_empty() { "not read yet" } else { s(&c["error"]) });
            continue;
        }
        let hs: Vec<String> = arr(&x["horizons"]).iter().map(|h| format!("{}% ({}, {}) z {}", signed(f(&h["changePct"]), 2),
            if h["exportPct"].is_null() { "-".to_string() } else { signed(f(&h["exportPct"]), 1) },
            if h["importPct"].is_null() { "-".to_string() } else { signed(f(&h["importPct"]), 1) }, signed(f(&h["z"]), 2))).collect();
        let k = arr(&x["horizons"]).len().saturating_sub(1);
        let mut comps: Vec<&Value> = arr(&x["components"]).iter().collect();
        comps.sort_by(|a, b| f(&b["contribution"][k]).abs().total_cmp(&f(&a["contribution"][k]).abs()));
        let top: Vec<String> = comps.iter().take(4).map(|c| format!("{} {} {} {}: {}% → {}", s(&c["ticker"]), s(&c["name"]), s(&c["side"]).to_lowercase(), opt_num(&c["weight"], 2),
            signed(f(&c["changePct"][k]), 1), signed(f(&c["contribution"][k]), 2))).collect();
        out += &format!("{} | exports {} of total, imports {} of total | {} | {} | {} | {} | {}\n", s(&c["ccy"]), opt_num(&x["cx"], 2), opt_num(&x["cm"], 2), s(&x["asOf"]),
            hs.join(" | "), signed(f(&x["z"]), 2), signed(f(&x["score"]), 0), top.join("; "));
    }
    out += &format!("\npair | sides with a basket | as of | {} | z | score | label\n", hz.iter().map(|h| format!("{h}d pair z")).collect::<Vec<_>>().join(" | "));
    for r in rows {
        let x = &r["read"];
        if x.is_null() {
            out += &format!("{} | n/a: {}\n", s(&r["symbol"]), if s(&r["error"]).is_empty() { "not read yet" } else { s(&r["error"]) });
            continue;
        }
        let hs: Vec<String> = arr(&x["horizons"]).iter().map(|h| signed(f(&h["z"]), 2)).collect();
        let sides = match s(&x["sides"]) {
            "BASE" => format!("{} only ({} counts as 0)", s(&r["base"]), s(&r["quote"])),
            "QUOTE" => format!("{} only ({} counts as 0)", s(&r["quote"]), s(&r["base"])),
            _ => "both".to_string(),
        };
        out += &format!("{} | {} | {} | {} | {} | {} | {}\n", s(&r["symbol"]), sides, s(&x["asOf"]), hs.join(" | "), signed(f(&x["z"]), 2), signed(f(&x["score"]), 0), s(&x["label"]));
    }
    ok_text(out)
}

async fn valuation_bias(a: Value, _c: ToolCaller) -> ToolResult {
    let filter = str_arg(&a, "filter").to_lowercase();
    // the scan reads three sources (BIS REER, US Treasury real yields, Shiller's CAPE file): wait for them, up to 60 s
    let v = match scan_of("bias.valuation", 60).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let p = &v["params"];
    let mut rows = rows_matching(&v, &filter);
    if rows.is_empty() {
        return fail(if filter.is_empty() { "valuation bias not available".to_string() } else { format!("no instrument matches \"{filter}\"") });
    }
    // the instruments covered first, by score
    rows.sort_by_key(|r| (s(&r["kind"]).is_empty(), std::cmp::Reverse(r["read"]["score"].as_i64().unwrap_or(-999))));
    let mut out = format!(
        "Valuation bias (Bias › Valuation), computed by Deepwater: a SLOW, LONG-HORIZON bias (several quarters to several years) from monthly data, not a short-term signal. Measure per month: a currency's GAP = BIS real effective exchange rate (broad basket) / its average over the last {} months − 1, in %; a pair = GAP(base) − GAP(quote) (CNH = China, DXY = the USD's gap alone); the S&P 500's ERP = 100 / Shiller's CAPE − the US Treasury real 10-year yield (month's average), in points; US5Y / US10Y / US30Y = the Treasury real (TIPS) par yield of that maturity, month's average, in %. Z = the measure against its own last {} months (at least {}). Score = 100 × clamp(Z / {}), against the price: currencies contrarian (dear = high gap → negative, cheap → positive); a high ERP or a high real yield = cheap → positive; for the US yields the score is in the long-bond sense (+ = favours holding the bond, i.e. the yield falling). −100 … +100, BULLISH ≥ 15, BEARISH ≤ −15. Publication respected: a REER month from day {} of the next month, Shiller's month from the 1st of month +{}, a Treasury month's average {} day(s) after it ends; sources as they stand today (revisions included). Other indices and stocks: not available; commodities, crypto, VIX, US13W: not applicable.{}\nsymbol | category | measure | month (public from) | detail | z (months, mean, sd) | score | label | a month ago\n",
        p["meanMonths"], p["zMonths"], p["zMinMonths"], opt_num(&p["zBound"], 1), p["reerLagDays"], p["shillerLagMonths"], p["treasuryLagDays"],
        if v["pending"].as_u64().unwrap_or(0) > 0 { format!(" Still reading {} of 3 sources.", v["pending"]) } else { String::new() },
    );
    let mut out_of_scope: Vec<String> = vec![];
    for r in rows {
        let kind = s(&r["kind"]);
        if kind.is_empty() {
            out_of_scope.push(format!("{} ({})", s(&r["symbol"]), s(&r["error"]).to_lowercase()));
            continue;
        }
        let x = &r["read"];
        if x.is_null() {
            out += &format!("{} | {} | {} | n/a: {}\n", s(&r["symbol"]), s(&r["category"]), kind, if s(&r["error"]).is_empty() { "not read yet" } else { s(&r["error"]) });
            continue;
        }
        let d = &x["detail"];
        let legs = arr(&r["legs"]);
        let leg = |i: usize| legs.get(i).map(|l| s(l).to_string()).unwrap_or_default();
        let (measure, detail) = match kind {
            "PAIR" => (
                format!("REER gap difference {}%", signed(f(&x["measure"]), 2)),
                format!("{} REER {} gap {}%; {} REER {} gap {}%", leg(0), opt_num(&d["baseReer"], 2), signed(f(&d["baseGap"]), 2), leg(1), opt_num(&d["quoteReer"], 2), signed(f(&d["quoteGap"]), 2)),
            ),
            "CCY" => (format!("REER gap {}%", signed(f(&x["measure"]), 2)), format!("{} REER {}", leg(0), opt_num(&d["baseReer"], 2))),
            "ERP" => (
                format!("ERP {} pts", signed(f(&x["measure"]), 2)),
                format!("CAPE {} → earnings yield {}%, real 10Y {}%", opt_num(&d["cape"], 2), opt_num(&d["earningsYield"], 2), opt_num(&d["realYield"], 2)),
            ),
            _ => (format!("real yield {}%", opt_num(&x["measure"], 2)), "US Treasury real par yield, month average".to_string()),
        };
        out += &format!("{} | {} | {} | {} ({}) | {} | {} ({} from {}, mean {}, sd {}) | {} | {} | {}\n", s(&r["symbol"]), s(&r["category"]), measure, s(&x["month"]).get(..7).unwrap_or(""), s(&x["knownFrom"]),
            detail, signed(f(&x["z"]), 2), x["zMonths"], s(&x["zFirst"]).get(..7).unwrap_or(""), signed(f(&x["zMean"]), 2), opt_num(&x["zSd"], 2), signed(f(&x["score"]), 0), s(&x["label"]),
            if x["monthAgo"].is_null() { "n/a".to_string() } else { signed(f(&x["monthAgo"]), 0) });
    }
    if !out_of_scope.is_empty() {
        out += &format!("not covered: {}\n", out_of_scope.join(", "));
    }
    ok_text(out)
}

async fn liquidity_bias(a: Value, _c: ToolCaller) -> ToolResult {
    let filter = str_arg(&a, "filter").to_lowercase();
    // four sources (FRED, the ECB's balance sheet and rates, the BoJ), then the calculation: wait up to 40 s
    let v = match scan_of("bias.liquidity", 40).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let p = &v["params"];
    let g = &v["global"];
    let name = |id: &str| match id {
        "nfci" => "Financial conditions (Chicago Fed NFCI credit + leverage sub-indexes, FRED NFCICREDIT/NFCILEVERAGE; higher = tighter, orientation −1)",
        "hy" => "High-yield spread (ICE BofA US HY OAS, FRED BAMLH0A0HYM2, %; higher = tighter, orientation −1)",
        "balance" => "Central bank balance sheets (Fed + ECB + BoJ total assets in USD, % change; higher = more abundant, orientation +1)",
        "basis" => "Cross-currency basis EUR/USD, USD/JPY 3-month",
        _ => "?",
    };
    let mut out = format!(
        "Liquidity bias (Bias › Liquidity), computed by Deepwater from data public at each date only. Components: NFCI credit + leverage (weekly, counted from the Wednesday 13:30 UTC after its week; FRED revises the whole history and the revised history is used); high-yield OAS (daily, counted from the next day 17:00 UTC; partly overlaps the risk regime's credit component); the {}-week % change of Fed (FRED WALCL) + ECB (weekly) + BoJ (monthly) total assets summed in dollars at ECB reference rates (the score uses the {} change; the change at constant exchange rates is also given — the dollar change is mostly FX); cross-currency basis: no free source. Each component's z against its weekly values over {} weeks (at least {}), oriented so + = abundant liquidity; L = mean of the available oriented z; global score = 100 × clamp(L / {}), ABUNDANT ≥ 15, TIGHT ≤ −15. Instrument score = global score × sensitivity (bias.liquidity.params: indices, stocks, crypto +1, VIX −1, commodities +0.5, gold +0.3, a pair = base currency's − quote's with USD −1, JPY/CHF −0.5, GBP +0.25, AUD/NZD/MXN/ZAR/BRL +0.75, CAD/NOK/SEK +0.5, DXY = USD's; US yields not applicable), capped at ±100, BULLISH ≥ 15, BEARISH ≤ −15.{}\n",
        p["changeWeeks"], if s(&p["balanceFx"]) == "constant" { "constant-rate" } else { "dollar" }, p["windowWeeks"], p["minWeeks"], opt_num(&p["zBound"], 1),
        if v["pending"].as_u64().unwrap_or(0) > 0 { format!(" Still reading {} sources.", v["pending"]) } else { String::new() },
    );
    if g.is_null() || g["score"].is_null() {
        out += &format!("Global liquidity: n/a ({})\n", if s(&v["error"]).is_empty() { "not read yet" } else { s(&v["error"]) });
    } else {
        out += &format!("Global liquidity score {} ({}), 4 weeks ago {}, L {} from {} of 4 components; left out: {}\n",
            signed(f(&g["score"]), 0), s(&g["label"]), if g["score4w"].is_null() { "n/a".to_string() } else { signed(f(&g["score4w"]), 0) }, signed(f(&g["l"]), 2),
            arr(&g["used"]).len(), arr(&g["missing"]).iter().map(|x| s(x).to_string()).collect::<Vec<_>>().join(", "));
    }
    out += "component | status | value | as of (public from) | z | oriented z | weeks | oriented z 4 weeks ago | detail\n";
    for c in arr(&v["components"]) {
        let id = s(&c["id"]);
        let detail = if id == "balance" {
            let banks: Vec<String> = arr(&c["banks"]).iter().map(|b| if b["included"].as_bool().unwrap_or(false) {
                format!("{} ${} bn ({})", s(&b["bank"]), opt_num(&b["usdBn"], 0), s(&b["asOf"]))
            } else {
                format!("{} left out: {}", s(&b["bank"]), s(&b["error"]))
            }).collect();
            format!("change in USD {}%, at constant FX {}%, sum ${} bn; {}; EURUSD {} USDJPY {} ({})", signed(f(&c["changeUsd"]), 2), signed(f(&c["changeConstant"]), 2),
                opt_num(&c["sumUsdBn"], 0), banks.join("; "), opt_num(&c["eurusd"], 4), opt_num(&c["usdjpy"], 2), s(&c["fxAsOf"]))
        } else {
            String::new()
        };
        out += &format!("{} | {}{} | {} | {} ({}) | {} | {} | {} | {} | {}\n", name(id), s(&c["status"]), if s(&c["error"]).is_empty() { String::new() } else { format!(": {}", s(&c["error"])) },
            opt_num(&c["value"], 2), s(&c["asOf"]), s(&c["publicFrom"]).get(..16).unwrap_or(""),
            if c["z"].is_null() { "n/a".to_string() } else { signed(f(&c["z"]), 2) }, if c["oriented"].is_null() { "n/a".to_string() } else { signed(f(&c["oriented"]), 2) },
            c["weeks"], if c["oriented4w"].is_null() { "n/a".to_string() } else { signed(f(&c["oriented4w"]), 2) }, detail);
    }
    let mut rows = rows_matching(&v, &filter);
    if rows.is_empty() && !filter.is_empty() {
        return fail(format!("no instrument matches \"{filter}\""));
    }
    rows.sort_by_key(|r| (s(&r["error"]) == "Not applicable", std::cmp::Reverse(r["read"]["score"].as_i64().unwrap_or(-999))));
    out += "symbol | category | sensitivity (rule) | score | label | 4 weeks ago\n";
    for r in rows {
        let x = &r["read"];
        let sens = &r["sensitivity"];
        if x.is_null() {
            out += &format!("{} | {} | n/a: {}\n", s(&r["symbol"]), s(&r["category"]), if s(&r["error"]).is_empty() { "not read yet" } else { s(&r["error"]) });
            continue;
        }
        out += &format!("{} | {} | {} ({}) | {} | {} | {}\n", s(&r["symbol"]), s(&r["category"]), signed(f(&sens["value"]), 2), s(&sens["rule"]),
            signed(f(&x["score"]), 0), s(&x["label"]), if x["score4w"].is_null() { "n/a".to_string() } else { signed(f(&x["score4w"]), 0) });
    }
    ok_text(out)
}

async fn seasonality_bias(a: Value, _c: ToolCaller) -> ToolResult {
    let filter = str_arg(&a, "filter").to_lowercase();
    let v = match scan_of("bias.seasonality", 50).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let p = &v["params"];
    let mut rows = rows_matching(&v, &filter);
    if rows.is_empty() {
        return fail(if filter.is_empty() { "seasonality bias not available".to_string() } else { format!("no instrument matches \"{filter}\"") });
    }
    rows.sort_by_key(|r| std::cmp::Reverse(r["read"]["score"].as_i64().map(|x| x.abs()).unwrap_or(-1)));
    let st = |x: &Value| if x.is_null() { "too few years".to_string() } else {
        format!("{} yrs {}–{}: mean {}%, median {}%, {}% positive, t {}{}", x["n"], x["first"], x["last"], signed(f(&x["mean"]), 2), signed(f(&x["median"]), 2),
            (f(&x["positive"]) * 100.0).round(), signed(f(&x["t"]), 2), if x["significant"].as_bool().unwrap_or(false) { ", significant" } else { "" })
    };
    let mut out = format!(
        "Seasonality bias (Bias › Seasonality), a secondary bias of small weight, computed by Deepwater from daily closes (Yahoo Finance) of the last {} years (at least {}), the current year never included: MONTH = the current calendar month's return each past year; TURN = close before the month's last {} sessions to the close of session {} of the next month. t = mean / (sd / √years). Significant only when |t| > {} and at least {}% of the years agree; signal = sign × min(1, |t| / {}). Score = {} × weighted mean of the two signals (capped at ±{}), BULLISH ≥ 15, BEARISH ≤ −15.{}\nsymbol | category | month | turn of the month | score | label\n",
        p["years"], p["minYears"], p["turnBefore"], p["turnAfter"], opt_num(&p["tMin"], 1), (f(&p["agree"]) * 100.0).round(), opt_num(&p["tFull"], 1), opt_num(&p["cap"], 0), opt_num(&p["cap"], 0),
        if v["pending"].as_u64().unwrap_or(0) > 0 { format!(" Still reading {} instruments.", v["pending"]) } else { String::new() },
    );
    for r in rows {
        let x = &r["read"];
        if x.is_null() {
            out += &format!("{} | {} | n/a: {}\n", s(&r["symbol"]), s(&r["category"]), if s(&r["error"]).is_empty() { "not read yet" } else { s(&r["error"]) });
            continue;
        }
        out += &format!("{} | {} | month {}: {} | {} | {} | {}\n", s(&r["symbol"]), s(&r["category"]), x["month"], st(&x["monthStat"]), st(&x["turnStat"]), signed(f(&x["score"]), 0), s(&x["label"]));
    }
    ok_text(out)
}

// ------------------------------------------------------------------------------------------------ geo
async fn chokepoint_traffic(a: Value, _c: ToolCaller) -> ToolResult {
    use chrono::{Duration, Utc};
    let days = int_arg(&a, "days", 7, 1, 90);
    let filter = str_arg(&a, "chokepoint").to_lowercase();
    let from = (Utc::now() - Duration::days(days * 2 + 400)).format("%Y-%m-%d").to_string();
    let v = match call("geo.history", json!({ "from": from })).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let dates: Vec<&str> = arr(&v["days"]).iter().map(s).collect();
    let types: Vec<&str> = arr(&v["types"]).iter().map(s).collect();
    if dates.is_empty() {
        return fail(format!("sea traffic not available{}", if s(&v["error"]).is_empty() { String::new() } else { format!(": {}", s(&v["error"])) }));
    }
    let n = dates.len();
    let d = days as usize;
    // a daily mean over a window of the series [i0, i1)
    let mean = |rows: &[Value], i0: usize, i1: usize, col: Option<usize>| -> f64 {
        let (mut t, mut k) = (0.0, 0);
        for r in rows.iter().take(i1).skip(i0) {
            let v: f64 = match col {
                Some(c) => f(&arr(r).get(c).cloned().unwrap_or(Value::Null)),
                None => arr(r).iter().map(f).filter(|x| x.is_finite()).sum(),
            };
            if v.is_finite() {
                t += v;
                k += 1;
            }
        }
        if k > 0 { t / k as f64 } else { f64::NAN }
    };
    let cur = (n.saturating_sub(d), n);
    let prev = (n.saturating_sub(2 * d), n.saturating_sub(d));
    let yago = (n.saturating_sub(d + 365), n.saturating_sub(365));
    let chg = |a: f64, b: f64| if a.is_finite() && b.is_finite() && b > 0.0 { pct((a / b - 1.0) * 100.0, 1) } else { "n/a".into() };
    let mut out = format!(
        "Sea traffic (Geo › History), IMF PortWatch (satellite AIS): daily mean of ship transits over the last {days} days to {} (PortWatch publishes with a few days' delay), against the {days} days before and the same days a year earlier. Vessel types: {}\nchokepoint | transits/day | vs previous | vs year ago | by type ({})\n",
        dates[n - 1], types.join(", "), types.join(" / ")
    );
    let mut rows: Vec<(f64, String)> = vec![];
    for c in arr(&v["chokepoints"]) {
        let name = s(&c["name"]);
        if !filter.is_empty() && !name.to_lowercase().contains(&filter) {
            continue;
        }
        let t = arr(&c["transits"]);
        let now = mean(t, cur.0, cur.1, None);
        let by: Vec<String> = (0..types.len()).map(|k| num(mean(t, cur.0, cur.1, Some(k)), 1)).collect();
        rows.push((now, format!("{name} | {} | {} | {} | {}\n", num(now, 1), chg(now, mean(t, prev.0, prev.1, None)), chg(now, mean(t, yago.0, yago.1, None)), by.join(" / "))));
    }
    if rows.is_empty() {
        return fail(format!("no chokepoint named like \"{filter}\""));
    }
    rows.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    for (_, r) in rows {
        out += &r;
    }
    let calls = arr(&v["calls"]);
    out += &format!("\nPort calls worldwide (the ports PortWatch covers), daily mean: {} ({} vs previous, {} vs year ago)\n",
        num(mean(calls, cur.0, cur.1, None), 0), chg(mean(calls, cur.0, cur.1, None), mean(calls, prev.0, prev.1, None)), chg(mean(calls, cur.0, cur.1, None), mean(calls, yago.0, yago.1, None)));
    ok_text(out)
}

async fn russia_oil_exports(_a: Value, _c: ToolCaller) -> ToolResult {
    use chrono::{Duration, Utc};
    let from = (Utc::now() - Duration::days(120)).format("%Y-%m-%d").to_string();
    let v = match call("geo.exports", json!({ "from": from })).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let dates = arr(&v["days"]);
    if dates.is_empty() {
        return fail(format!("Russian exports not available{}", if s(&v["error"]).is_empty() { String::new() } else { format!(": {}", s(&v["error"])) }));
    }
    let seas: Vec<&str> = arr(&v["seas"]).iter().map(s).collect();
    let tonnes = arr(&v["tonnes"]);
    let n = tonnes.len();
    let sum = |i0: usize, i1: usize, k: usize| -> f64 { tonnes.iter().take(i1).skip(i0).map(|r| f(&arr(r).get(k).cloned().unwrap_or(Value::Null))).filter(|x| x.is_finite()).sum() };
    let mut out = format!(
        "Russian seaborne exports by tanker (Geo › History), IMF PortWatch: tonnes loaded by tankers in Russia's ports (crude and products together; PortWatch does not tell them apart), to {}\nLast 28 days by port, against the same 28 days a year earlier\nport | sea | last 28 days (t) | year before | change\n",
        s(dates.last().unwrap())
    );
    let mut ports: Vec<&Value> = arr(&v["ports"]).iter().collect();
    ports.sort_by(|a, b| f(&b["last28"]).partial_cmp(&f(&a["last28"])).unwrap_or(std::cmp::Ordering::Equal));
    let (mut t, mut y) = (0.0, 0.0);
    for p in ports {
        let (l, yb) = (f(&p["last28"]), f(&p["yearBefore"]));
        t += if l.is_finite() { l } else { 0.0 };
        y += if yb.is_finite() { yb } else { 0.0 };
        out += &format!("{} | {} | {} | {} | {}\n", s(&p["name"]), s(&p["sea"]), big(l), big(yb), if yb > 0.0 { pct((l / yb - 1.0) * 100.0, 0) } else { "new".into() });
    }
    out += &format!("all ports | | {} | {} | {}\n", big(t), big(y), if y > 0.0 { pct((t / y - 1.0) * 100.0, 0) } else { "n/a".into() });
    out += "\nBy sea, tonnes over the last 28 days and the 28 before\nsea | last 28 days | previous 28\n";
    for (k, sea) in seas.iter().enumerate() {
        out += &format!("{sea} | {} | {}\n", big(sum(n.saturating_sub(28), n, k)), big(sum(n.saturating_sub(56), n.saturating_sub(28), k)));
    }
    ok_text(out)
}

/// The growing regions of Geo's map (public/geo/sites.json, those naming a NOAA VHP region).
fn crop_regions() -> Vec<(String, String, String, String)> {
    static SITES: &str = include_str!("../../../../../public/geo/sites.json");
    let v: Value = serde_json::from_str(SITES).unwrap_or(Value::Null);
    arr(&v)
        .iter()
        .filter(|x| !s(&x["vhp"]).is_empty())
        .map(|x| (s(&x["vhp"]).to_string(), s(&x["name"]).to_string(), s(&x["commodity"]).to_string(), s(&x["country"]).to_string()))
        .collect()
}

async fn crop_health(a: Value, _c: ToolCaller) -> ToolResult {
    let want = str_arg(&a, "commodity").to_lowercase();
    let regions: Vec<_> = crop_regions().into_iter().filter(|r| want.is_empty() || r.2.contains(&want) || r.1.to_lowercase().contains(&want) || r.3.to_lowercase() == want).collect();
    if regions.is_empty() {
        let mut c: Vec<String> = crop_regions().into_iter().map(|r| r.2).collect();
        c.sort();
        c.dedup();
        return fail(format!("no growing region for \"{want}\"; commodities: {}", c.join(", ")));
    }
    let keys: Vec<String> = regions.iter().map(|r| r.0.clone()).collect();
    let v = match call("geo.crops", json!({ "regions": keys })).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let mut out = "Crop health (Geo › Geo), NOAA STAR Vegetation Health from satellites, weekly since 1982, over each region's land under its crop. VHI 0–100: below 40 the vegetation is stressed (drought), below 20 severely, above 60 healthy; VCI = greenness, TCI = heat (low = hot). normal = mean VHI of this week of the year over the earlier years; rank = share of earlier years that were worse\nregion | commodity | country | week | VHI | VCI | TCI | 4 weeks ago | year ago | normal | rank\n".to_string();
    for h in arr(&v["regions"]) {
        let key = s(&h["key"]);
        let Some(r) = regions.iter().find(|r| r.0 == key) else { continue };
        if h["year"].as_u64().unwrap_or(0) == 0 {
            out += &format!("{} | {} | {} | no week measured yet\n", r.1, r.2, r.3);
            continue;
        }
        out += &format!(
            "{} | {} | {} | {} → {} | {} | {} | {} | {} | {} | {} | {}\n",
            r.1, r.2, r.3, s(&h["from"]), s(&h["to"]), opt_num(&h["vhi"], 0), opt_num(&h["vci"], 0), opt_num(&h["tci"], 0), opt_num(&h["vhi4"], 0),
            opt_num(&h["lastYear"], 0), opt_num(&h["normal"], 0), if h["rank"].is_null() { "n/a".into() } else { format!("{}%", num(f(&h["rank"]) * 100.0, 0)) }
        );
    }
    if !s(&v["error"]).is_empty() {
        out += &format!("(refresh failed for some regions, their stored weeks shown: {})\n", s(&v["error"]));
    }
    ok_text(out)
}

async fn industrial_activity(_a: Value, _c: ToolCaller) -> ToolResult {
    use chrono::{Duration, Utc};
    let from = (Utc::now() - Duration::days(400)).format("%Y-%m-%d").to_string();
    let v = match call("activity.no2", json!({ "from": from })).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    match s(&v["status"]) {
        "nokey" => return needs_key("Economy › Activity (Copernicus Sentinel-5P NO2)", "Sources › Copernicus (a free Copernicus Data Space account)"),
        "disabled" => return fail("not available: the Copernicus source is switched off in Sources"),
        _ => {}
    }
    let regions = arr(&v["regions"]);
    if regions.is_empty() {
        return fail(format!("industrial activity not loaded yet{}", if s(&v["error"]).is_empty() { String::new() } else { format!(": {}", s(&v["error"])) }));
    }
    let mut out = "Industrial activity seen from space (Economy › Activity): nitrogen dioxide (NO2, µmol/m²) from factories, power plants and trucks over 22 industrial regions, Copernicus Sentinel-5P. Mean of the last 28 days against the same 28 days a year earlier and against those days' mean over every earlier year (weather and season move it too; it leads the official industrial figures by weeks)\nregion | group | country | last day | 28-day mean (days read) | year earlier | vs year | normal | vs normal\n".to_string();
    for r in regions {
        out += &format!("{} | {} | {} | {} | {} ({}) | {} | {} | {} | {}\n", s(&r["name"]), s(&r["group"]), s(&r["country"]), s(&r["last"]), opt_num(&r["now"], 1),
            r["days"].as_u64().unwrap_or(0), opt_num(&r["yearAgo"], 1), pct(f(&r["yoy"]) * 100.0, 1), opt_num(&r["normal"], 1), pct(f(&r["vsNormal"]) * 100.0, 1));
    }
    if !s(&v["error"]).is_empty() {
        out += &format!("(some days not read: {})\n", s(&v["error"]));
    }
    ok_text(out)
}

// ------------------------------------------------------------------------------------------------ rail freight
async fn rail_freight(a: Value, _c: ToolCaller) -> ToolResult {
    let want = str_arg(&a, "country").to_uppercase();
    let v = match call("rail.freight", json!({})).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let countries: Vec<&Value> = arr(&v["countries"]).iter().filter(|c| want.is_empty() || s(&c["code"]) == want).collect();
    if countries.is_empty() {
        let have: Vec<&str> = arr(&v["countries"]).iter().map(|c| s(&c["code"])).collect();
        return fail(if have.is_empty() { "rail freight not loaded yet".to_string() } else { format!("no rail freight for \"{want}\"; countries: {}", have.join(", ")) });
    }
    let unit = |u: &str| match u { "units" => "carloads / intermodal units", "t" => "tonnes", "tkm" => "tonne-km", "carloads" => "carloads", x => x }.to_string();
    let mut out = "Rail freight (Economy › Rail Freight widget): volume carried by rail as each country publishes it (it lags by months: see each last period); YoY = the last period against the same period a year earlier. By goods: share of the latest window and its change on the same window a year earlier\n".to_string();
    for c in countries {
        out += &format!("\n{} ({})\n", s(&c["name"]), s(&c["code"]));
        for m in arr(&c["measures"]) {
            out += &format!("  {} [{}, {}{}] source: {}\n", s(&m["label"]), unit(s(&m["unit"])), s(&m["freq"]), if m["adjusted"].as_bool() == Some(true) { ", seasonally adjusted" } else { "" }, s(&m["source"]));
            for l in arr(&m["lines"]) {
                out += &format!("    {}last {} = {} (YoY {})\n", if s(&l["label"]).is_empty() { String::new() } else { format!("{}: ", s(&l["label"])) }, s(&l["last"]), big(f(&l["value"])), pct(f(&l["yoy"]) * 100.0, 1));
                if !want.is_empty() {
                    let pts = arr(&l["points"]);
                    let tail: Vec<String> = pts[pts.len().saturating_sub(12)..].iter().map(|p| format!("{} {}", s(&p[0]), big(f(&p[1])))).collect();
                    out += &format!("      recent: {}\n", tail.join(", "));
                }
            }
        }
        let g = &c["goods"];
        if g.is_null() {
            out += &if s(&c["goodsSource"]).is_empty() { "  by goods: no breakdown published\n".to_string() } else { format!("  by goods: not loaded ({})\n", s(&c["goodsSource"])) };
            continue;
        }
        out += &format!("  by goods ({}), {} {} from {} to {} vs {} to {}, total {} {}:\n", s(&g["source"]), g["periods"].as_u64().unwrap_or(0), s(&g["freq"]), s(&g["from"]), s(&g["to"]),
            s(&g["prevFrom"]), s(&g["prevTo"]), big(f(&g["total"])), unit(s(&g["unit"])));
        let name = |id: &str| arr(&v["families"]).iter().find(|x| s(&x[0]) == id).map(|x| s(&x[1]).to_string()).unwrap_or_else(|| id.to_string());
        if want.is_empty() {
            // every country: one line, so the answer stays short
            let fams: Vec<String> = arr(&g["families"]).iter().map(|fam| format!("{} {} ({})", name(s(&fam["id"])), pct(f(&fam["share"]) * 100.0, 1).trim_start_matches('+'), pct(f(&fam["change"]) * 100.0, 1))).collect();
            out += &format!("    share (change): {}\n", fams.join(", "));
        } else {
            for fam in arr(&g["families"]) {
                out += &format!("    {} | share {} | {} | change {} | includes {}\n", name(s(&fam["id"])), pct(f(&fam["share"]) * 100.0, 1).trim_start_matches('+'), big(f(&fam["value"])),
                    pct(f(&fam["change"]) * 100.0, 1), arr(&fam["members"]).iter().map(|m| s(m)).collect::<Vec<_>>().join(", "));
            }
        }
    }
    let errs: Vec<String> = arr(&v["sources"]).iter().filter(|x| !s(&x["error"]).is_empty()).map(|x| format!("{}: {}", s(&x["name"]), s(&x["error"]))).collect();
    if !errs.is_empty() {
        out += &format!("(not refreshed, last data kept: {})\n", errs.join("; "));
    }
    ok_text(out)
}

// ------------------------------------------------------------------------------------------------ banks
async fn bank_registry(a: Value, _c: ToolCaller) -> ToolResult {
    let want = str_arg(&a, "bank").to_lowercase();
    let list = match call("banks.list", json!({})).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    // total assets come from SEC EDGAR in the background (asked by this call): a few seconds to arrive
    let mut assets = Value::Null;
    for _ in 0..16 {
        assets = rpc("banks.assets", Value::Null).await.unwrap_or(Value::Null);
        if assets["assets"].as_object().map(|o| !o.is_empty()).unwrap_or(false) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    let mut out = "Systemic banks' registry (Global › Bank registry): the banks Deepwater follows, with the FSB's G-SIB list, their research access and their total assets (SEC EDGAR filings where they file)\nbank | legal name | country | ticker | systemic | FSB | total assets | research\n".to_string();
    let mut n = 0;
    for b in arr(&list) {
        let id = s(&b["id"]);
        if !want.is_empty() && !id.contains(&want) && !s(&b["name"]).to_lowercase().contains(&want) && !s(&b["legalName"]).to_lowercase().contains(&want) {
            continue;
        }
        n += 1;
        let asset = &assets["assets"][id];
        let at = if asset.is_null() || asset["value"].is_null() { "n/a".to_string() } else { format!("{} {} ({} {})", big(f(&asset["value"])), s(&asset["currency"]), s(&asset["form"]), s(&asset["asOf"])) };
        out += &format!("{} | {} | {} | {} | {} | {} | {} | {}\n", s(&b["name"]), s(&b["legalName"]), s(&b["country"]).to_uppercase(), s(&b["ticker"]),
            if b["systemic"].as_bool() == Some(true) { "yes" } else { "no" }, s(&b["fsb"]), at, s(&b["research"]));
    }
    if n == 0 {
        return fail(format!("no bank named like \"{want}\""));
    }
    ok_text(out)
}

// ------------------------------------------------------------------------------------------------ equities
async fn stock(a: Value, _c: ToolCaller) -> ToolResult {
    let sym = str_arg(&a, "symbol").to_uppercase();
    if sym.is_empty() {
        return fail("error: give a US stock symbol, e.g. AAPL");
    }
    let mut parts = list_arg(&a, "sections").into_iter().map(|x| x.to_lowercase()).collect::<Vec<_>>();
    if parts.is_empty() {
        parts = vec!["profile".into(), "analysts".into(), "ownership".into(), "financials".into()];
    }
    let has = |k: &str| parts.iter().any(|p| p == k);
    let args = json!({ "symbol": sym });
    let mut out = String::new();
    if has("profile") {
        match rpc("equities.profile", args.clone()).await {
            Ok(p) => {
                out += &format!(
                    "== Profile (Nasdaq) ==\n{} ({}) | {} | sector {} | industry {} | {}\nprevious close {} | 52-week range {} – {} | market cap {} | 1-year target {} | dividend {} (yield {}%, ex-date {}, paid {})\n{}\n",
                    s(&p["name"]), s(&p["symbol"]), s(&p["exchange"]), s(&p["sector"]), s(&p["industry"]), s(&p["region"]), opt_num(&p["prevClose"], 2), opt_num(&p["low52w"], 2),
                    opt_num(&p["high52w"], 2), money(f(&p["marketCap"])), opt_num(&p["target1y"], 2), opt_num(&p["dividend"], 2), opt_num(&p["yieldPct"], 2), s(&p["exDividend"]),
                    s(&p["payDate"]), s(&p["description"]).chars().take(600).collect::<String>()
                )
            }
            Err(e) => out += &format!("== Profile ==\nerror: {e}\n"),
        }
    }
    if has("analysts") {
        match rpc("equities.analysts", args.clone()).await {
            Ok(v) => {
                out += &format!(
                    "\n== Analysts (Nasdaq / Zacks) ==\nconsensus {} | buy {} hold {} sell {} | price target mean {} (low {}, high {})\n",
                    s(&v["meanRating"]), opt_num(&v["buy"], 0), opt_num(&v["hold"], 0), opt_num(&v["sell"], 0), opt_num(&v["targetMean"], 2), opt_num(&v["targetLow"], 2), opt_num(&v["targetHigh"], 2)
                );
                for x in arr(&v["surprises"]) {
                    out += &format!("earnings {} reported {}: EPS {} vs forecast {} ({})\n", s(&x["quarter"]), s(&x["reported"]), opt_num(&x["eps"], 2), opt_num(&x["forecast"], 2), opt_pct(&x["surprisePct"], 1));
                }
            }
            Err(e) => out += &format!("\n== Analysts ==\nerror: {e}\n"),
        }
    }
    if has("ownership") {
        match rpc("equities.ownership", args.clone()).await {
            Ok(v) => {
                out += &format!("\n== Ownership (Nasdaq, from 13F filings) ==\ninstitutions hold {}% ({} holders, {} of {}M shares outstanding)\nlargest holders: holder | shares | change | value | as of\n",
                    opt_num(&v["institutionalPct"], 1), opt_num(&v["holdersCount"], 0), money(f(&v["institutionalValueM"]) * 1e6), opt_num(&v["sharesOutstandingM"], 0));
                for h in arr(&v["holders"]).iter().take(8) {
                    out += &format!("{} | {} | {} | {} | {}\n", s(&h["name"]), big(f(&h["shares"])), opt_pct(&h["changePct"], 2), money(f(&h["value"])), s(&h["date"]));
                }
                let trades: Vec<&Value> = arr(&v["insiderTrades"]).iter().take(6).collect();
                if !trades.is_empty() {
                    out += "latest insider trades: date | insider | relation | kind | shares | price\n";
                    for t in trades {
                        out += &format!("{} | {} | {} | {} | {} | {}\n", s(&t["date"]), s(&t["insider"]), s(&t["relation"]), s(&t["kind"]), big(f(&t["shares"])), opt_num(&t["price"], 2));
                    }
                }
            }
            Err(e) => out += &format!("\n== Ownership ==\nerror: {e}\n"),
        }
    }
    if has("financials") {
        match rpc("equities.fundamentals", args.clone()).await {
            Ok(v) => {
                let per = arr(&v["annual"]["periods"]);
                let m = &v["annual"]["metrics"];
                let k = per.len();
                out += "\n== Annual financials (SEC EDGAR XBRL, last 5 fiscal years) ==\nyear | revenue | gross profit | operating income | net income | EPS diluted | operating cash flow | capex | cash | debt\n";
                for i in k.saturating_sub(5)..k {
                    let g = |key: &str| f(&arr(&m[key]).get(i).cloned().unwrap_or(Value::Null));
                    out += &format!("{} | {} | {} | {} | {} | {} | {} | {} | {} | {}\n", s(&per[i]["label"]), money(g("revenue")), money(g("grossProfit")), money(g("operatingIncome")),
                        money(g("netIncome")), num(g("epsDiluted"), 2), money(g("operatingCashFlow")), money(g("capex")), money(g("cash")), money(g("debt")));
                }
            }
            Err(e) => out += &format!("\n== Financials ==\nerror: {e}\n"),
        }
    }
    if out.is_empty() {
        return fail("error: sections are profile, analysts, ownership, financials");
    }
    ok_text(out)
}

async fn stock_movers(a: Value, _c: ToolCaller) -> ToolResult {
    let max = int_arg(&a, "max", 10, 1, 10) as usize;
    let v = match call("equities.movers", Value::Null).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let mut out = format!("US stock market movers (Nasdaq, all US exchanges), as of {}\n", s(&v["asOf"]));
    for (k, title) in [("gainers", "Biggest gainers"), ("losers", "Biggest losers"), ("active", "Most traded (shares)"), ("activeDollars", "Most traded (dollars)")] {
        out += &format!("\n{title}: symbol | name | price | change %\n");
        for x in arr(&v[k]).iter().take(max) {
            out += &format!("{} | {} | {} | {}\n", s(&x["symbol"]), s(&x["name"]), opt_num(&x["price"], 2), opt_pct(&x["changePct"], 2));
        }
    }
    ok_text(out)
}

async fn index_members(a: Value, _c: ToolCaller) -> ToolResult {
    let idx = match str_arg(&a, "index").to_lowercase().replace([' ', '-', '&'], "").as_str() {
        "ndx" | "nasdaq100" | "nasdaq" => "ndx",
        "djia" | "dow" | "dowjones" | "dji" => "djia",
        _ => "sp500",
    };
    let sector = str_arg(&a, "sector").to_lowercase();
    let v = match call("equities.index", json!({ "index": idx })).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let members: Vec<&Value> = arr(&v["members"]).iter().filter(|m| sector.is_empty() || s(&m["sector"]).to_lowercase().contains(&sector)).collect();
    let mut by: std::collections::BTreeMap<String, usize> = Default::default();
    for m in arr(&v["members"]) {
        *by.entry(s(&m["sector"]).to_string()).or_default() += 1;
    }
    let mut out = format!("Members of the {} ({} stocks; by sector: {})\nsymbol | name | sector | industry\n",
        match idx { "ndx" => "Nasdaq 100", "djia" => "Dow Jones Industrial Average", _ => "S&P 500" }, arr(&v["members"]).len(),
        by.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", "));
    for m in members {
        out += &format!("{} | {} | {} | {}\n", s(&m["symbol"]), s(&m["name"]), s(&m["sector"]), s(&m["industry"]));
    }
    ok_tail(out, "Prices: get_quotes / get_price_history take any of these symbols.\n")
}

async fn corporate_calendar(a: Value, _c: ToolCaller) -> ToolResult {
    let kind = str_arg(&a, "kind").to_lowercase();
    let max = int_arg(&a, "max", 30, 1, 150) as usize;
    let sym = str_arg(&a, "symbol").to_uppercase();
    let v = match call("equities.corporate", Value::Null).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let keep = |x: &&Value| sym.is_empty() || s(&x["symbol"]) == sym;
    let mut out = "US corporate calendar (Nasdaq): earnings to come and just reported, IPOs, splits\n".to_string();
    let all = kind.is_empty();
    if all || kind.starts_with("upcoming") || kind.starts_with("earn") {
        out += "\nEarnings to come: date | symbol | name | quarter | EPS forecast | estimates | last year EPS | market cap | time\n";
        for x in arr(&v["upcoming"]).iter().filter(keep).take(max) {
            out += &format!("{} | {} | {} | {} | {} | {} | {} | {} | {}\n", s(&x["date"]), s(&x["symbol"]), s(&x["name"]), s(&x["quarter"]), opt_num(&x["forecast"], 2),
                opt_num(&x["estimates"], 0), opt_num(&x["lastYearEps"], 2), money(f(&x["marketCap"])), s(&x["time"]));
        }
    }
    if all || kind.starts_with("report") {
        out += "\nJust reported: date | symbol | name | quarter | EPS | forecast | surprise\n";
        for x in arr(&v["reported"]).iter().filter(keep).take(max) {
            out += &format!("{} | {} | {} | {} | {} | {} | {}\n", s(&x["date"]), s(&x["symbol"]), s(&x["name"]), s(&x["quarter"]), opt_num(&x["eps"], 2), opt_num(&x["forecast"], 2), opt_pct(&x["surprisePct"], 1));
        }
    }
    if all || kind.starts_with("ipo") {
        out += "\nIPOs: date | symbol | name | exchange | price | shares | value | status\n";
        for x in arr(&v["ipos"]).iter().filter(keep).take(max) {
            out += &format!("{} | {} | {} | {} | {} | {} | {} | {}\n", s(&x["date"]), s(&x["symbol"]), s(&x["name"]), s(&x["exchange"]), s(&x["price"]), big(f(&x["shares"])), money(f(&x["value"])), s(&x["status"]));
        }
    }
    if all || kind.starts_with("split") {
        out += "\nSplits: date | symbol | name | ratio\n";
        for x in arr(&v["splits"]).iter().filter(keep).take(max) {
            out += &format!("{} | {} | {} | {}\n", s(&x["date"]), s(&x["symbol"]), s(&x["name"]), s(&x["ratio"]));
        }
    }
    ok_text(out)
}

async fn fund_holdings(a: Value, _c: ToolCaller) -> ToolResult {
    let who = str_arg(&a, "manager").to_lowercase();
    let max = int_arg(&a, "max", 15, 1, 50) as usize;
    let v = match call("funds.overview", Value::Null).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    match s(&v["status"]) {
        "nokey" => return needs_key("Investors › 13F funds (SEC EDGAR asks every program for a contact: the user's name and e-mail)", "Sources › U.S. Securities and Exchange Commission"),
        "disabled" => return fail("not available: the SEC source is switched off in Sources"),
        _ => {}
    }
    if arr(&v["managers"]).is_empty() {
        return fail(format!("13F filings still loading ({} of {} read): ask again in a minute", v["done"].as_u64().unwrap_or(0), v["total"].as_u64().unwrap_or(0)));
    }
    if !who.is_empty() {
        let Some(m) = arr(&v["managers"]).iter().find(|m| s(&m["id"]) == who || s(&m["person"]).to_lowercase().contains(&who) || s(&m["firm"]).to_lowercase().contains(&who)) else {
            return fail(format!("no manager named like \"{who}\"; managers: {}", arr(&v["managers"]).iter().map(|m| s(&m["person"]).to_string()).collect::<Vec<_>>().join(", ")));
        };
        let p = match call("funds.portfolio", json!({ "id": s(&m["id"]) })).await {
            Ok(p) => p,
            Err(e) => return e,
        };
        let mut out = format!("13F portfolio of {} ({}), quarter {} (filed {}; previous quarter {}), {} in US equities\nticker | issuer | class | weight % | value | shares | change % | activity\n",
            s(&p["person"]), s(&p["firm"]), s(&p["quarter"]), s(&p["filed"]), s(&p["previousQuarter"]), money(f(&p["value"])));
        for h in arr(&p["holdings"]).iter().take(max) {
            out += &format!("{} | {} | {}{} | {} | {} | {} | {} | {}\n", s(&h["ticker"]), s(&h["issuer"]), s(&h["class"]), if s(&h["putCall"]).is_empty() { String::new() } else { format!(" {}", s(&h["putCall"])) },
                num(f(&h["weight"]), 2), money(f(&h["value"])), big(f(&h["shares"])), opt_pct(&h["changePct"], 1), s(&h["activity"]));
        }
        return ok_tail(out, "13F filings come 45 days after each quarter's end: positions as of that quarter, long US equities and options only.\n");
    }
    let mut out = format!("13F filings of {} investors and institutions (SEC EDGAR), latest quarter each\nmanager | firm | kind | quarter | filed | value | positions\n", arr(&v["managers"]).len());
    for m in arr(&v["managers"]) {
        out += &format!("{} | {} | {} | {} | {} | {} | {}\n", s(&m["person"]), s(&m["firm"]), s(&m["kind"]), s(&m["quarter"]), s(&m["filed"]), money(f(&m["value"])), m["positions"].as_u64().unwrap_or(0));
    }
    for (k, title, unit) in [("mostBought", "Most bought (managers)", ""), ("mostSold", "Most sold (managers)", ""), ("mostOwned", "Most owned (managers)", ""), ("biggest", "Biggest positions ($)", "$")] {
        out += &format!("\n{title}: ");
        out += &arr(&v[k]).iter().take(10).map(|t| format!("{} {}", s(&t["ticker"]), if unit == "$" { money(f(&t["n"])) } else { num(f(&t["n"]), 0) })).collect::<Vec<_>>().join(", ");
    }
    ok_tail(out, "\nOne manager's whole portfolio: this tool with manager.\n")
}

async fn congress_trades(a: Value, _c: ToolCaller) -> ToolResult {
    let member = str_arg(&a, "member").to_lowercase();
    let ticker = str_arg(&a, "ticker").to_uppercase();
    let max = int_arg(&a, "max", 25, 1, 100) as usize;
    let v = match call("congress.overview", Value::Null).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let trades: Vec<&Value> = arr(&v["trades"])
        .iter()
        .filter(|t| (member.is_empty() || s(&t["member"]).to_lowercase().contains(&member)) && (ticker.is_empty() || s(&t["ticker"]) == ticker))
        .collect();
    if arr(&v["trades"]).is_empty() {
        return fail(format!("Congress reports still being read{}: ask again in a minute", if s(&v["error"]).is_empty() { String::new() } else { format!(" ({})", s(&v["error"])) }));
    }
    let kind = |k: &str| match k { "P" => "purchase", "S" => "sale", "S (partial)" => "partial sale", "E" => "exchange", x => x }.to_string();
    let mut out = format!(
        "US House members' stock trades (periodic transaction reports, House Clerk; {} trades from {} reports, newest first). Amounts are the ranges the law asks for, not exact; a trade is reported up to 45 days after it happens\ntrade date | filed | member | state | asset | ticker | kind | amount\n",
        arr(&v["trades"]).len(), v["reports"].as_u64().unwrap_or(0)
    );
    for t in trades.iter().take(max) {
        out += &format!("{} | {} | {} | {} | {} | {} | {} | {}–{}\n", s(&t["date"]), s(&t["filed"]), s(&t["member"]), s(&t["state"]), s(&t["asset"]), s(&t["ticker"]), kind(s(&t["kind"])),
            money(f(&t["low"])), money(f(&t["high"])));
    }
    if trades.is_empty() {
        out += "(no trade matches)\n";
    }
    ok_text(out)
}

async fn us_economy(a: Value, _c: ToolCaller) -> ToolResult {
    let want = str_arg(&a, "section").to_lowercase();
    let ids = list_arg(&a, "series");
    let points = int_arg(&a, "points", 6, 1, 60) as usize;
    let cat = match call("fred.catalog", Value::Null).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    if s(&cat["status"]) == "nokey" {
        return needs_key("US economy (FRED, the St. Louis Fed's database)", "Sources › Federal Reserve Bank of St. Louis (a free FRED API key)");
    }
    let series: Vec<&Value> = arr(&cat["series"])
        .iter()
        .filter(|x| if !ids.is_empty() { ids.iter().any(|i| i.eq_ignore_ascii_case(s(&x["id"]))) } else { want.is_empty() || s(&x["section"]) == want })
        .collect();
    if series.is_empty() {
        return fail(format!("no series; sections: {}", arr(&cat["sections"]).iter().map(s).collect::<Vec<_>>().join(", ")));
    }
    let list: Vec<String> = series.iter().map(|x| s(&x["id"]).to_string()).collect();
    let obs = match call("fred.series", json!({ "ids": list })).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let mut out = format!("US economy (Federal Reserve Bank of St. Louis, FRED), last {points} observations of each series\n");
    for x in &series {
        let id = s(&x["id"]);
        let o = arr(&obs).iter().find(|o| s(&o["id"]) == id);
        out += &format!("\n{id} · {} ({}, {}): ", s(&x["title"]), s(&x["section"]), s(&x["unit"]));
        match o {
            Some(o) if !arr(&o["points"]).is_empty() => {
                let p = arr(&o["points"]);
                let scale = f(&x["scale"]);
                let scale = if scale.is_finite() && scale != 0.0 { scale } else { 1.0 };
                out += &p[p.len().saturating_sub(points)..].iter().map(|q| format!("{} {}", s(&q[0]), num(f(&q[1]) * scale, 2))).collect::<Vec<_>>().join(" | ");
            }
            Some(o) if !s(&o["error"]).is_empty() => out += &format!("error: {}", s(&o["error"])),
            _ => out += "no data",
        }
    }
    ok_tail(out + "\n", &format!("Sections: {}; series ids with series.\n", arr(&cat["sections"]).iter().map(s).collect::<Vec<_>>().join(", ")))
}

async fn crypto_sentiment(_a: Value, _c: ToolCaller) -> ToolResult {
    let v = match call("cryptosentiment.get", Value::Null).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let fng = arr(&v["fng"]);
    let at = |back: usize| fng.len().checked_sub(back + 1).and_then(|i| fng.get(i)).map(|p| f(&arr(p).get(1).cloned().unwrap_or(Value::Null))).unwrap_or(f64::NAN);
    let g = &v["global"];
    let mut out = format!(
        "Crypto sentiment (US economy › Crypto sentiment): Crypto Fear & Greed index (Alternative.me, 0 = extreme fear, 100 = extreme greed) {} ({}), yesterday {}, a week ago {}, a month ago {}\nwhole market (CoinGecko): capitalisation {} ({} in 24 h), 24 h volume {}, Bitcoin dominance {}%, Ether dominance {}%\nLargest coins: ",
        num(at(0), 0), s(&v["fngClass"]), num(at(1), 0), num(at(7), 0), num(at(30), 0), money(f(&g["totalCap"])), opt_pct(&g["change24hPct"], 2), money(f(&g["totalVolume"])),
        opt_num(&g["btcDominance"], 1), opt_num(&g["ethDominance"], 1)
    );
    out += &arr(&v["coins"]).iter().take(15).map(|c| format!("{} {}", s(&c["symbol"]), money(f(&c["cap"])))).collect::<Vec<_>>().join(", ");
    out += "\n";
    let errs: Vec<&str> = arr(&v["errors"]).iter().map(s).collect();
    if !errs.is_empty() {
        out += &format!("(not loaded: {})\n", errs.join("; "));
    }
    ok_text(out)
}

pub fn tools() -> Vec<ToolDef> {
    let tf = sstr("5m, 15m, 1h (default), 4h, 1d or 1w");
    vec![
        ToolDef::new("get_currency_strength", SK, "Global › Currency Strength: the eight majors ranked by their unweighted mean % move against the seven others over the last bars of a timeframe (what has been bought and sold, not why).",
            schema(vec![("timeframe", tf), ("bars", sint("bars back to measure from, default 24"))], &[]), currency_strength),
        ToolDef::new("get_session_recap", SK, "Global › Session Recap: the last trading sessions (Sydney, Tokyo, London, New York): how 12 markets (index futures, gold, silver, FX, oil, gas, bitcoin, ether) moved during each, with its economic releases and wire headlines.",
            schema(vec![("sessions", sint("how many sessions back, default 3, max 6")), ("headlines", sint("headlines per session, default 6"))], &[]), session_recap).timeout_ms(45_000),
        ToolDef::new("get_monetary_bias", SK, "Bias › Monetary: each major central bank's hawkish / dovish score from its market-implied rate path and how that path was repriced over a week and a month, and the 28 pairs' policy divergence and carry.",
            schema(vec![], &[]), monetary_bias).timeout_ms(45_000),
        ToolDef::new("get_economic_surprises", SK, "Bias › Surprises: an economic surprise index per major currency (data beating or missing the consensus over 90 days, recent and high-impact releases weighing more), with the releases behind it.",
            schema(vec![("releases", sint("latest releases listed per currency, default 4, 0 = none"))], &[]), economic_surprises),
        ToolDef::new("get_risk_regime", SK, "Bias › Regime: the risk-on / risk-off regime now and its trend, and how each major currency has traded with risk appetite (beta and correlation): which ones the current regime favours.",
            schema(vec![], &[]), risk_regime),
        ToolDef::new("get_trend_bias", SK, "Bias › Trend: how strongly each of the 127 instruments (FX, indices, commodities, stocks, crypto, US yields) trends in units of its own volatility over 21, 63 and 252 trading days, its −100…+100 score and whether the horizons agree.",
            schema(vec![("filter", sstr("optional: a symbol, name or category (Forex, Indices, Commodities, Stocks, Crypto, Bonds), e.g. EURUSD, gold, Crypto")), ("top", sint("optional: only the n strongest and n weakest"))], &[]), trend_bias).timeout_ms(60_000),
        ToolDef::new("get_carry_bias", SK, "Bias › Carry: what holding each FX pair (3-month rate differential), commodity (first two contracts' spread) or US yield (curve slope 10Y − 2Y) earns over its volatility, against its own last 3 years: −100…+100 score with the rates and sources behind it.",
            schema(vec![("filter", sstr("optional: a symbol, name or category (Forex, Commodities, Bonds), e.g. USDJPY, JPY, gold, Bonds"))], &[]), carry_bias).timeout_ms(70_000),
        ToolDef::new("get_positioning_bias", SK, "Bias › Positioning: the speculators' net futures position (CFTC Commitments of Traders: Leveraged Funds or non-commercials) as % of open interest for each instrument with a CFTC contract, its z over 156 weeks and 4-week change, read as a contrarian −100…+100 score beyond ±1.5 z.",
            schema(vec![("filter", sstr("optional: a symbol, name or category (Forex, Indices, Commodities, Crypto), e.g. EURUSD, gold"))], &[]), positioning_bias).timeout_ms(60_000),
        ToolDef::new("get_seasonality_bias", SK, "Bias › Seasonality: a weak, secondary bias — for the current calendar month and its turn of the month, each instrument's mean and median return, share of positive years and t-statistic over the last 20 years, scored (capped ±50) only when significant.",
            schema(vec![("filter", sstr("optional: a symbol, name or category (Forex, Indices, Commodities, Stocks, Crypto, Bonds)"))], &[]), seasonality_bias).timeout_ms(70_000),
        ToolDef::new("get_cycle_bias", SK, "Bias › Economic cycle: where the US, euro area, UK, Japan, Canada, Australia, New Zealand, Switzerland and China (and a global cycle) stand — recovery, overheating, stagflation or slowdown — from OECD business confidence and core inflation (level and 3-month change, publication delays respected), and the −100…+100 bias that gives each instrument through the user's mapping table.",
            schema(vec![("filter", sstr("optional: a symbol, name or category (Forex, Indices, Commodities, Stocks, Crypto, Bonds), e.g. EURUSD, SPX, gold; the zones are always listed"))], &[]), cycle_bias).timeout_ms(110_000),
        ToolDef::new("get_tot_bias", SK, "Bias › Terms of trade: for currencies only, each commodity currency's terms-of-trade index (coverage-weighted export minus import commodity futures baskets: AUD, CAD, NOK, NZD, JPY, EUR, BRL, ZAR) — its change over 3 and 6 months, z against its last 5 years, what moved it — and each FX pair's −100…+100 score from z(base) − z(quote).",
            schema(vec![("filter", sstr("optional: a pair, a currency code or a group (Majors, Crosses, Exotics), e.g. AUDJPY, NOK, Exotics"))], &[]), tot_bias).timeout_ms(70_000),
        ToolDef::new("get_valuation_bias", SK, "Bias › Valuation: a slow, long-horizon bias (quarters to years, monthly data) of how cheap or dear each FX pair (BIS real effective exchange rate gap to its 10-year average, base − quote), the S&P 500 (100 / CAPE − real 10-year Treasury yield) and the US 5/10/30-year yields (real TIPS yields) are against their own last 10 years: z and a −100…+100 score read against the price (dear → negative).",
            schema(vec![("filter", sstr("optional: a symbol, name or category (Forex, Indices, Bonds), e.g. EURUSD, JPY, SPX, Bonds"))], &[]), valuation_bias).timeout_ms(80_000),
        ToolDef::new("get_liquidity_bias", SK, "Bias › Liquidity: global liquidity from the Chicago Fed NFCI (credit + leverage), the US high-yield spread and the 13-week change of the Fed + ECB + BoJ balance sheets in dollars, each as an oriented z over 3 years, averaged into a −100…+100 score (ABUNDANT / TIGHT), and what it means per instrument (risk assets favoured when liquidity is abundant, the dollar when it is tight).",
            schema(vec![("filter", sstr("optional: a symbol, name or category (Forex, Indices, Commodities, Stocks, Crypto, Bonds), e.g. SPX, USDJPY, gold"))], &[]), liquidity_bias).timeout_ms(60_000),
        ToolDef::new("get_chokepoint_traffic", SK, "Geo › History: ship transits through the 28 strategic chokepoints (Suez, Hormuz, Panama, Malacca, Bab el-Mandeb…) by vessel type, against the previous period and a year earlier, and worldwide port calls (IMF PortWatch).",
            schema(vec![("days", sint("window in days, default 7")), ("chokepoint", sstr("optional: one chokepoint, e.g. Suez, Hormuz"))], &[]), chokepoint_traffic).timeout_ms(45_000),
        ToolDef::new("get_russia_oil_exports", SK, "Geo › History: Russia's seaborne exports by tanker, tonnes loaded per port and per sea over the last 28 days against a year earlier (IMF PortWatch).",
            schema(vec![], &[]), russia_oil_exports),
        ToolDef::new("get_crop_health", SK, "Geo › Geo: the vegetation health of the main growing regions from satellites (NOAA VHI, weekly): drought stress or good condition for corn, wheat, soybeans, coffee, cocoa, sugar, cotton, rice, against their normal.",
            schema(vec![("commodity", sstr("optional: corn, wheat, soybeans, coffee, cocoa, sugar, cotton, rice; or a region or country code"))], &[]), crop_health).timeout_ms(45_000),
        ToolDef::new("get_industrial_activity", SK, "Economy › Activity: industrial activity seen from space, NO2 over 22 industrial regions (Copernicus Sentinel-5P), last 30 days against a year earlier; it leads the official industrial figures.",
            schema(vec![], &[]), industrial_activity),
        ToolDef::new("get_rail_freight", SK, "Economy › Rail Freight: rail freight volume of the main economies (US carloads and intermodal monthly, Canada and EU countries in tonnes, others in tonne-km from the OECD ITF), the latest period and its change on a year earlier, and for the US, Canada and EU countries the type of goods carried (coal, grain, chemicals, intermodal…) with their share and change.",
            schema(vec![("country", sstr("optional: US, CN, DE, FR, IT, PL, ES, GB, CA, JP, MX, KR or AU (then its last 12 periods too)"))], &[]), rail_freight).timeout_ms(90_000),
        ToolDef::new("get_bank_registry", SK, "Global › Bank registry: the systemic banks Deepwater follows (FSB G-SIB list, country, ticker, total assets from their filings, research access).",
            schema(vec![("bank", sstr("optional: one bank, e.g. jpm, HSBC"))], &[]), bank_registry),
        ToolDef::new("get_stock", SK, "Equities widgets: one US stock's company profile, analysts' ratings and price targets with earnings surprises, institutional and insider ownership, and five years of annual financials (Nasdaq, SEC EDGAR).",
            schema(vec![("symbol", sstr("US stock symbol, e.g. AAPL, MSFT, BRK.B")),
                ("sections", json!({ "type": "array", "items": { "type": "string" }, "description": "any of profile, analysts, ownership, financials; empty = all" }))], &["symbol"]), stock).timeout_ms(60_000),
        ToolDef::new("get_stock_movers", SK, "Equities › Movers: today's biggest gainers and losers and most traded stocks on US exchanges (Nasdaq).",
            schema(vec![("max", sint("stocks per list, default 10"))], &[]), stock_movers),
        ToolDef::new("get_index_members", SK, "Equities: the members of the S&P 500, Nasdaq 100 or Dow Jones with their sector and industry.",
            schema(vec![("index", sstr("sp500 (default), ndx or djia")), ("sector", sstr("optional filter, e.g. Technology"))], &[]), index_members),
        ToolDef::new("get_corporate_calendar", SK, "Equities › Corporate calendar: US earnings to come (EPS forecast) and just reported (surprise), IPOs and stock splits (Nasdaq).",
            schema(vec![("kind", sstr("optional: earnings, reported, ipos or splits; empty = all")), ("symbol", sstr("optional: one stock")), ("max", sint("rows per list, default 30"))], &[]), corporate_calendar),
        ToolDef::new("get_fund_holdings", SK, "Investors › 13F funds: the quarterly 13F holdings of 54 well-known investors and institutions (SEC EDGAR): what they bought, sold and own most, or one manager's whole portfolio.",
            schema(vec![("manager", sstr("optional: a manager or firm, e.g. Buffett, Bridgewater")), ("max", sint("holdings listed, default 15"))], &[]), fund_holdings).timeout_ms(60_000),
        ToolDef::new("get_congress_trades", SK, "Investors › Congress: stock trades reported by US House members (House Clerk periodic transaction reports), newest first.",
            schema(vec![("member", sstr("optional: a member's name")), ("ticker", sstr("optional: a stock")), ("max", sint("trades, default 25"))], &[]), congress_trades),
        ToolDef::new("get_us_economy", SK, "US economy (FRED): about 60 US series by section: sentiment, growth, inflation, employment, rates, housing, consumer, liquidity, global (St. Louis Fed).",
            schema(vec![("section", sstr("optional: sentiment, growth, inflation, employment, rates, housing, consumer, liquidity or global")),
                ("series", json!({ "type": "array", "items": { "type": "string" }, "description": "optional FRED ids, e.g. [\"CPIAUCSL\", \"UNRATE\"]" })), ("points", sint("observations per series, default 6"))], &[]), us_economy),
        ToolDef::new("get_crypto_sentiment", SK, "US economy › Crypto sentiment: the Crypto Fear & Greed index and its recent history, the crypto market's capitalisation, volume and Bitcoin / Ether dominance, the largest coins.",
            schema(vec![], &[]), crypto_sentiment),
    ]
}
