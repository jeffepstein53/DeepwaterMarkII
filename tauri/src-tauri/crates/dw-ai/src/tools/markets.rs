//! The read_data tools of the data the other tools did not reach (the 2026-12 audit): currency strength, the session
//! recap, the Bias widgets (monetary bias, economic surprises, risk regime), Geo (sea traffic at the chokepoints, Russian
//! oil exports, crop health), Economy › Activity (NO2), the systemic banks' registry, and the equity widgets (a stock's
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
        ToolDef::new("get_chokepoint_traffic", SK, "Geo › History: ship transits through the 28 strategic chokepoints (Suez, Hormuz, Panama, Malacca, Bab el-Mandeb…) by vessel type, against the previous period and a year earlier, and worldwide port calls (IMF PortWatch).",
            schema(vec![("days", sint("window in days, default 7")), ("chokepoint", sstr("optional: one chokepoint, e.g. Suez, Hormuz"))], &[]), chokepoint_traffic).timeout_ms(45_000),
        ToolDef::new("get_russia_oil_exports", SK, "Geo › History: Russia's seaborne exports by tanker, tonnes loaded per port and per sea over the last 28 days against a year earlier (IMF PortWatch).",
            schema(vec![], &[]), russia_oil_exports),
        ToolDef::new("get_crop_health", SK, "Geo › Geo: the vegetation health of the main growing regions from satellites (NOAA VHI, weekly): drought stress or good condition for corn, wheat, soybeans, coffee, cocoa, sugar, cotton, rice, against their normal.",
            schema(vec![("commodity", sstr("optional: corn, wheat, soybeans, coffee, cocoa, sugar, cotton, rice; or a region or country code"))], &[]), crop_health).timeout_ms(45_000),
        ToolDef::new("get_industrial_activity", SK, "Economy › Activity: industrial activity seen from space, NO2 over 22 industrial regions (Copernicus Sentinel-5P), last 30 days against a year earlier; it leads the official industrial figures.",
            schema(vec![], &[]), industrial_activity),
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
