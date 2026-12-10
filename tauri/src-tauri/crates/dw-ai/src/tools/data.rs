//! Skill "read_data": the tools that let a model read what Deepwater's pages show (the Qt app's src/ai/DataTools.cpp).
//!
//! The tools read the same services the pages use (no page needs to be open): quotes and candles (dw-market), calendar,
//! news feed and squawk (dw-news), macro series, central banks and the data check (dw-economy), COT, retail and risk
//! sentiment (dw-positioning), bank forecasts and research notes, sessions (dw-global), technical, liquidity and
//! seasonality reads (dw-market-tab), the fundamental scores, the user's track record (dw-account, without broker or
//! login), Data › Macro data and Data › Technical data (dw-data). Never the Sources and AI pages, keys, passwords or
//! settings. Results are short plain-text tables, with the source and the time of the data, capped at 6000 characters;
//! a tool says plainly when data is missing instead of leaving a gap the model could fill with an invented figure.
use super::*;
use crate::clock::{after_clock, as_of_for, as_of_stamp};
use chrono::{DateTime, Datelike, Duration, NaiveDate, TimeZone, Utc};
use dw_core::tools::{ToolCaller, ToolDef, ToolResult};
use dw_market::instruments::{self, Category, Instrument};
use serde_json::{json, Value};

// ------------------------------------------------------------------------------------------------ instruments
/// "EURUSD", "EUR/USD", "eur usd", "gold", "S&P 500", "BTC" → the app's instrument.
pub fn resolve(q0: &str) -> Option<&'static Instrument> {
    let q = q0.trim();
    if q.is_empty() {
        return None;
    }
    if let Some(i) = instruments::find(q) {
        return Some(i);
    }
    let compact = |s: &str| s.to_uppercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>();
    let c = compact(q);
    let all = instruments::instruments();
    if let Some(i) = all.iter().find(|i| compact(i.symbol) == c) {
        return Some(i);
    }
    if let Some(i) = all.iter().find(|i| i.name.eq_ignore_ascii_case(q)) {
        return Some(i);
    }
    let ql = q.to_lowercase();
    if let Some(i) = all.iter().find(|i| i.name.to_lowercase().contains(&ql)) {
        return Some(i);
    }
    if c.len() == 3 {
        // a currency or crypto code alone
        if let Some(i) = all.iter().find(|i| i.base == c || i.symbol.starts_with(&c)) {
            return Some(i);
        }
    }
    None
}
fn unknown_instrument(q: &str) -> String {
    let some: Vec<&str> = instruments::instruments().iter().take(40).map(|i| i.symbol).collect();
    format!("error: no instrument matches \"{q}\". Known symbols include: {} …", some.join(", "))
}

// ------------------------------------------------------------------------------------------------ quotes
async fn quotes(a: Value, _c: ToolCaller) -> ToolResult {
    let asked = list_arg(&a, "symbols");
    let mut ins: Vec<&Instrument> = vec![];
    let mut unknown: Vec<String> = vec![];
    for s in &asked {
        match resolve(s) {
            Some(i) => ins.push(i),
            None => unknown.push(s.clone()),
        }
    }
    if asked.is_empty() {
        // no symbol: the majors of each class
        for s in ["EURUSD", "GBPUSD", "USDJPY", "AUDUSD", "USDCAD", "USDCHF", "XAUUSD", "CL", "SPX", "NDX", "BTCUSD", "US10Y"] {
            if let Some(i) = resolve(s) {
                ins.push(i);
            }
        }
    }
    if ins.is_empty() {
        return fail(unknown_instrument(&unknown.join(", ")));
    }
    ins.truncate(20);
    let syms: Vec<String> = ins.iter().map(|i| i.symbol.to_string()).collect();
    // A quote nothing has refreshed for more than 15 s is asked again before answering: pages poll only while shown, so
    // the memory can hold a quote of half an hour ago.
    let _ = tokio::time::timeout(std::time::Duration::from_secs(8), dw_market::quotes::refresh_stale(&syms, 15000)).await;
    let _ = dw_market::quotes::quotes_now(&syms).await;
    let mut out = "Live quotes (Yahoo Finance, delayed for some exchanges)\nsymbol | name | price | change | change % | day low | day high | time\n".to_string();
    let now = Utc::now();
    for i in &ins {
        let q = dw_market::quotes::quote(i.symbol).filter(|q| q.price.is_some());
        let Some(q) = q else {
            out += &format!("{} | {} | not available now\n", i.symbol, i.name);
            continue;
        };
        let d = i.decimals as usize;
        let t = Utc.timestamp_opt(q.time, 0).single();
        let old = t.map(|t| (now - t).num_seconds() > 3600).unwrap_or(false);
        out += &format!("{} | {} | {} | {} | {} | {} | {} | {}{}\n", i.symbol, i.name, num(q.price.unwrap_or(f64::NAN), d), num(q.change.unwrap_or(f64::NAN), d),
            pct(q.change_pct.unwrap_or(f64::NAN), 2), num(q.day_low.unwrap_or(f64::NAN), d), num(q.day_high.unwrap_or(f64::NAN), d), utc(t),
            if old { " (last trade, not now: market closed or no recent trade)" } else { "" });
    }
    if !unknown.is_empty() {
        out += &format!("Unknown symbols (not read): {}\n", unknown.join(", "));
    }
    // how fresh the answer is: the "time" column is the last trade (old for a closed market), this is when Deepwater asked
    let mut oldest: i64 = -1;
    let mut unknown_age = false;
    for i in &ins {
        if dw_market::quotes::quote(i.symbol).and_then(|q| q.price).is_none() {
            continue;
        }
        match dw_market::quotes::age_ms(i.symbol) {
            Some(a) => oldest = oldest.max(a),
            None => unknown_age = true,
        }
    }
    if unknown_age || oldest > 60000 {
        out += &format!("WARNING: the refresh did not complete (Yahoo did not answer in time): {}.\n",
            if unknown_age { "some quotes are cached copies of unknown age".to_string() } else { format!("the oldest quote was fetched {}", age_text_ms(oldest)) });
    } else if oldest >= 0 {
        out += &format!("Fetched from Yahoo at {} UTC ({}).\n", (now - Duration::milliseconds(oldest)).format("%H:%M:%S"), age_text_ms(oldest));
    }
    ok_text(out)
}

// ------------------------------------------------------------------------------------------------ history
async fn history(a: Value, _c: ToolCaller) -> ToolResult {
    let q = str_arg(&a, "symbol");
    let Some(i) = resolve(&q) else { return fail(unknown_instrument(&q)) };
    let mut interval = str_arg(&a, "interval").to_lowercase();
    if !["1h", "1d", "1wk", "1mo"].contains(&interval.as_str()) {
        interval = "1d".into();
    }
    let bars = int_arg(&a, "bars", 30, 5, 120) as usize;
    let range = match interval.as_str() { "1h" => "1mo", "1d" => "1y", "1wk" => "5y", _ => "10y" };
    // cache 60 s (the pages keep 30 min for a day bar, 5 min for an hour): the last bar must be this minute's
    let s = dw_market::candles::candles(i.symbol, &interval, range, Some(60)).await;
    if !s.ok() {
        return fail(format!("error: no price history for {}{}", i.symbol, if s.error.is_empty() { String::new() } else { format!(" ({})", s.error) }));
    }
    let from = s.bars.len().saturating_sub(bars);
    let d = i.decimals as usize;
    let (mut hi, mut lo) = (f64::NEG_INFINITY, f64::INFINITY);
    for b in &s.bars[from..] {
        hi = hi.max(b.h);
        lo = lo.min(b.l);
    }
    let first = s.bars[from].o;
    let last = s.bars.last().unwrap().c;
    let mut out = format!("{} ({}) {} bars, Yahoo Finance{}\nperiod: {} → {} | change {} | high {} | low {}\ntime (UTC) | open | high | low | close\n",
        i.name, i.symbol, interval, if s.stale { " (cached copy, network failed)" } else { "" }, utc_s(s.bars[from].t, "%Y-%m-%d %H:%M"),
        utc_s(s.bars.last().unwrap().t, "%Y-%m-%d %H:%M"), pct((last / first - 1.0) * 100.0, 2), num(hi, d), num(lo, d));
    for b in &s.bars[from..] {
        out += &format!("{} | {} | {} | {} | {}\n", utc_s(b.t, if interval == "1h" { "%Y-%m-%d %H:%M" } else { "%Y-%m-%d" }), num(b.o, d), num(b.h, d), num(b.l, d), num(b.c, d));
    }
    ok_text(out)
}

// ------------------------------------------------------------------------------------------------ calendar
fn impact_text(i: dw_news::calendar::Impact) -> &'static str {
    use dw_news::calendar::Impact::*;
    match i { High => "high", Medium => "medium", Low => "low", Holiday => "holiday" }
}

async fn calendar(a: Value, _c: ToolCaller) -> ToolResult {
    use dw_news::calendar as cal;
    let ahead = int_arg(&a, "days_ahead", 7, 0, 13);
    let back = int_arg(&a, "days_back", 0, 0, 13);
    let ccys: Vec<String> = list_arg(&a, "currency").into_iter().map(|c| c.to_uppercase()).collect();
    let min_imp = str_arg(&a, "min_impact").to_lowercase();
    let min_i = match min_imp.as_str() { "high" => 3, "medium" => 2, _ => 1 };
    let now = Utc::now();
    let from = now - Duration::days(back) - if back == 0 { Duration::hours(6) } else { Duration::zero() };
    let to = now + Duration::days(ahead);
    let mut weeks = vec![];
    let mut w = dw_news::util::week_start(from.date_naive());
    while w <= to.date_naive() {
        weeks.push(w);
        w += Duration::days(7);
    }
    // the actuals (figures just released) come from a feed polled only while a page is shown: ask it once more now (a
    // copy younger than 5 min is served without a request: the source's own limit)
    let _ = tokio::time::timeout(std::time::Duration::from_secs(6), cal::fetch_myfxbook()).await;
    let missing: Vec<NaiveDate> = weeks.iter().copied().filter(|w| !cal::has_data(*w)).collect();
    if !missing.is_empty() {
        let _ = tokio::time::timeout(std::time::Duration::from_secs(6), futures::future::join_all(missing.iter().map(|w| cal::load(*w)))).await;
    }
    let mut out = format!("Economic calendar (ForexFactory schedule and forecasts; actuals from Myfxbook / headlines / official series)\nfrom {} to {}{}\nGrouped by day (UTC). Each line: time | currency | impact | event | actual | forecast | previous\n",
        utc(Some(from)), utc(Some(to)), if ccys.is_empty() { String::new() } else { format!(", currency {}", ccys.join(",")) });
    let mut n = 0;
    let mut day: Option<NaiveDate> = None;
    let mut notes = vec![];
    for w in &weeks {
        if !cal::has_data(*w) {
            let note = cal::week_note(*w);
            notes.push(format!("week of {}: {}", w.format("%Y-%m-%d"), if note.is_empty() { "no data".to_string() } else { note }));
            continue;
        }
        for e in cal::events_of(*w) {
            if e.time < from || e.time > to || (!ccys.is_empty() && !ccys.contains(&e.currency)) || (e.impact as i32) < min_i {
                continue;
            }
            let d = e.time.date_naive();
            if day != Some(d) {
                day = Some(d);
                out += &format!("\n== {} ==\n", d.format("%A %-d %B %Y"));
            }
            out += &format!("{} | {} | {} | {} | {} | {} | {}\n",
                if e.all_day { "all day".to_string() } else { e.time.format("%H:%M").to_string() + " UTC" }, e.currency, impact_text(e.impact), e.title,
                if e.actual.has() { e.actual.text.clone() } else if e.time > now { "not released yet".into() } else { "not read (released, no source gave the figure)".into() },
                if e.forecast.has() { e.forecast.text.clone() } else { "none".into() }, if e.previous.has() { e.previous.text.clone() } else { "none".into() });
            if !e.other.is_empty() {
                out += &format!("    sources disagree on the actual: {} {}, {}\n", e.actual_source, e.actual.text, e.other);
            }
            if e.revised.has() {
                out += &format!("    previous revised to {} ({})\n", e.revised.text, e.revised_source);
            }
            for d in &e.details {
                out += &format!("    same release: {} {}{}{}{} ({})\n", d.name, d.actual, if d.forecast.is_empty() { String::new() } else { format!(", forecast {}", d.forecast) },
                    if d.previous.is_empty() { String::new() } else { format!(", previous {}", d.previous) }, if d.revised.is_empty() { String::new() } else { format!(", revised {}", d.revised) }, d.source);
            }
            n += 1;
        }
    }
    if n == 0 {
        out += "(no event matches)\n";
    }
    let tail = format!("{}Actuals feed last downloaded {} (asked at most every 5 min: the source's own limit).\n",
        if notes.is_empty() { String::new() } else { format!("Not available: {}\n", notes.join("; ")) }, age_text(cal::last_actuals()));
    ok_tail(out, &tail)
}

// ------------------------------------------------------------------------------------------------ news
async fn news_feed(a: Value, _c: ToolCaller) -> ToolResult {
    use dw_news::feed;
    let q = str_arg(&a, "query");
    let max = int_arg(&a, "max", 10, 1, 25) as usize;
    // every source whose own pause has passed is asked again, and the answer waits for all of them (≤ 12 s)
    let _ = tokio::time::timeout(std::time::Duration::from_secs(12), feed::poll(false)).await;
    let snap = feed::snapshot(None);
    let ql = q.to_lowercase();
    let mut out = format!("News feed (public RSS feeds, newest first){}\n", if q.is_empty() { String::new() } else { format!(", matching \"{q}\"") });
    let mut n = 0;
    for s in &snap.stories {
        if s.lifestyle {
            continue;
        }
        if !q.is_empty() && !s.title.to_lowercase().contains(&ql) && !s.summary.to_lowercase().contains(&ql) {
            continue;
        }
        out += &format!("- {} | {} | {}{}\n", utc(s.time), s.source, s.title, if s.summary.is_empty() { String::new() } else { format!("\n  {}", s.summary.chars().take(280).collect::<String>()) });
        n += 1;
        if n >= max {
            break;
        }
    }
    if n == 0 {
        out += "(no story matches)\n";
    }
    ok_tail(out, &format!("Newest feed download {} (each source is asked at its own pace, 2 to 10 min).\n", age_text(snap.last_refresh)))
}

async fn squawk(a: Value, _c: ToolCaller) -> ToolResult {
    use dw_news::wire;
    let max = int_arg(&a, "max", 20, 1, 50);
    // feeds follow their idle pace (10 to 30 min) while no page is shown: poll the ones past their active pace now
    wire::refresh_now();
    for _ in 0..40 {
        if !wire::busy() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    let items = wire::items(wire::Filter::All, max);
    let mut out = "Squawk / live wire (FinancialJuice, investingLive, central banks; movers detected by Deepwater), newest first\n".to_string();
    for i in &items {
        let k = match i.kind { wire::Kind::Mover => "MOVER", wire::Kind::Release => "RELEASE", _ => "HEADLINE" };
        out += &format!("{} | {k} | {} | {}\n", utc(Some(i.time)), i.source, i.text);
    }
    if items.is_empty() {
        out += "(the wire has no item yet)\n";
    }
    let st = wire::status();
    let tail = format!("Feeds last polled {} (each feed at the pace its publisher asks: 1 to 10 min).{}\n", age_text(st.last_fetch),
        if st.feed_errors.is_empty() { String::new() } else { format!(" Feed errors: {}.", st.feed_errors.join("; ")) });
    ok_tail(out, &tail)
}

// ------------------------------------------------------------------------------------------------ macro
use dw_economy::store::{self as mstore, Ind};
/// The indicators' English names (the model reads English whatever the interface language).
fn ind_names(i: Ind) -> (&'static str, &'static str) {
    match i {
        Ind::PolicyRate => ("Interest Rate", "POLICY RATE"),
        Ind::GdpQoq => ("GDP (Quarter q/q)", "GDP Q/Q"),
        Ind::GdpYoy => ("GDP (Annual y/y)", "GDP Y/Y"),
        Ind::Inflation => ("Inflation Rate (Annual)", "INFLATION"),
        Ind::Unemployment => ("Unemployment Rate", "UNEMPLOYMENT"),
        Ind::BusinessConf => ("Business Confidence (OECD)", "BUSINESS CONF."),
        Ind::ConsumerConf => ("Consumer Confidence (OECD)", "CONSUMER CONF."),
        Ind::Yield10y => ("10Y Government Yield", "10Y GOV. YIELD"),
        Ind::Rate3m => ("3M Interbank Rate", "3M RATE"),
        Ind::GdpUsd => ("GDP", "GDP"),
        Ind::GdpPerCapita => ("GDP per Capita", "GDP PER CAPITA"),
        Ind::Population => ("Population", "POPULATION"),
        Ind::RealGrowth => ("Real GDP Growth", "REAL GDP GROWTH"),
        Ind::InflationAnnual => ("Inflation (Annual Average)", "INFLATION"),
        Ind::UnemploymentAnnual => ("Unemployment (ILO, Annual)", "UNEMPLOYMENT"),
        Ind::CurrentAccount => ("Current Account (% of GDP)", "CURRENT ACCOUNT"),
        Ind::GovDebt => ("Gov. Debt / GDP", "GOV. DEBT / GDP"),
        Ind::FxReserves => ("FX Reserves", "FX RESERVES"),
        Ind::CoreInflation => ("Core Inflation Rate (Annual)", "CORE INFLATION"),
        Ind::RetailSalesYoy => ("Retail Sales (Annual y/y)", "RETAIL SALES"),
    }
}

/// Country argument: ISO2 ("US"), currency ("USD") or English name ("Japan").
fn iso2_of(q0: &str) -> String {
    let q = q0.trim();
    if q.len() == 2 {
        return q.to_uppercase();
    }
    if q.len() == 3 {
        let up = q.to_uppercase();
        if up == "EUR" {
            return "EZ".into();
        }
        let cm = mstore::with(false, |s| s.for_currency(&up));
        if !cm.iso2.is_empty() {
            return cm.iso2.to_uppercase();
        }
    }
    if q.eq_ignore_ascii_case("euro area") || q.eq_ignore_ascii_case("eurozone") {
        return "EZ".into();
    }
    for e in dw_economy::registry::economies() {
        if e.name.eq_ignore_ascii_case(q) || e.long_name.eq_ignore_ascii_case(q) {
            return e.iso2.to_uppercase();
        }
    }
    q.to_uppercase()
}

async fn macro_data(a: Value, _c: ToolCaller) -> ToolResult {
    let country = str_arg(&a, "country");
    if country.is_empty() {
        return fail("error: give a country (ISO code like US, GB, JP, EZ, a currency like USD, or a name)");
    }
    mstore::ensure_loaded(false);
    let iso = iso2_of(&country);
    let ind_arg = str_arg(&a, "indicator").to_lowercase();
    // waits until loaded, or this country's national series and its inflation / unemployment are in (≤ 20 s)
    for _ in 0..80 {
        let ready = mstore::with(false, |s| !s.loading() || (!s.national_loading(&iso) && s.series(&iso, Ind::Inflation).ok() && s.series(&iso, Ind::Unemployment).ok()));
        if ready {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    let mut out = format!("Macro data for {iso} (official series: national statistics offices, BIS, OECD, World Bank, central banks; each with the period it measures)\n");
    let mut found = 0;
    for ind in mstore::ALL_IND {
        let (name, short) = ind_names(ind);
        if !ind_arg.is_empty() && !name.to_lowercase().contains(&ind_arg) && !short.to_lowercase().contains(&ind_arg) {
            continue;
        }
        let s = mstore::with(false, |st| st.series(&iso, ind));
        if !s.ok() {
            continue;
        }
        found += 1;
        if ind_arg.is_empty() {
            // overview: latest value of each indicator
            let (l, p) = (s.last(), s.prior());
            out += &format!("{name}: {} ({}, previous {}, source {})\n", mstore::format_value(ind, l.value), mstore::format_period(Some(l.date), s.freq),
                mstore::format_value(ind, p.value), s.source);
        } else {
            // one indicator: its recent history
            out += &format!("{name} — source {} {}\nperiod | value\n", s.source, s.dataset);
            for p in &s.pts[s.pts.len().saturating_sub(24)..] {
                out += &format!("{} | {}\n", mstore::format_period(Some(p.date), s.freq), mstore::format_value(ind, p.value));
            }
        }
    }
    let pr = mstore::with(false, |s| s.policy_rate(&iso));
    if pr.valid() && (ind_arg.is_empty() || ind_arg.contains("policy") || ind_arg.contains("rate")) {
        out += &format!("Policy rate (latest): {}% as of {} ({})\n", num(pr.rate, 2), pr.as_of.map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default(), pr.source_name);
    }
    if found == 0 {
        out += if mstore::with(false, |s| s.loading()) { "(data still loading: ask again in a moment)\n" } else { "(no series for this country / indicator)\n" };
    }
    ok_text(out)
}

// The other sources' figures beside one of ours, in English: "confirmed …; others: …".
fn check_text(it: &dw_economy::keyfigures::Item) -> String {
    use dw_economy::keyfigures::{figure_text, Verdict};
    let mut o: Vec<String> = vec![];
    for r in &it.others {
        let mut t = format!("{} {}", r.source, figure_text(it, r.value));
        if r.period != it.period && it.freq != 'D' {
            t += &format!(" for {}", mstore::format_period(r.period, it.freq));
        }
        if !r.note.is_empty() {
            t += &format!(" ({})", r.note);
        }
        if !r.judged {
            t += " [shown, not compared]";
        }
        if !o.contains(&t) {
            o.push(t);
        }
    }
    let v = match it.verdict {
        Verdict::Agree => "confirmed by a second source",
        Verdict::Differ => "TWO SOURCES DIFFER",
        Verdict::Late => "LATE: a newer figure has been published",
        Verdict::Missing => "no figure",
        Verdict::Alone => "single source",
    };
    format!("{v}{}", if o.is_empty() { String::new() } else { format!("; others: {}", o.join(", ")) })
}

async fn data_checks(a: Value, _c: ToolCaller) -> ToolResult {
    use dw_economy::keyfigures as kf;
    let ccy = str_arg(&a, "currency").to_uppercase();
    mstore::ensure_loaded(false);
    for _ in 0..60 {
        if !mstore::with(false, |s| s.loading()) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    let items = tokio::task::spawn_blocking(kf::compute).await.unwrap_or_default();
    let s = kf::summary(&items);
    let mut out = format!("Deepwater data check: {} key figures, {} confirmed by a second source, {} different, {} late, {} missing, {} with a single source\n",
        s.figures, s.agree, s.differ, s.late, s.missing, s.alone);
    let issues = rpc("checks.issues", Value::Null).await.ok();
    let list: Vec<Value> = issues.as_ref().and_then(|v| v.as_array().cloned()).unwrap_or_default();
    out += if list.is_empty() { "No issue now.\n" } else { "Issues now:\n" };
    for i in &list {
        let since = i["since"].as_i64().and_then(|ms| Utc.timestamp_millis_opt(ms).single());
        out += &format!("- {}: {} (seen since {})\n", s_(i, "title"), s_(i, "detail"), utc(since));
    }
    for it in &items {
        if !ccy.is_empty() && it.ccy != ccy {
            continue;
        }
        out += &format!("{} | {} | {}{}{} | {}\n", it.ccy, it.figure, kf::figure_text(it, it.value),
            if it.freq != 'D' { format!(" {}", mstore::format_period(it.period, it.freq)) } else { String::new() },
            if it.source.is_empty() { String::new() } else { format!(" ({})", it.source) }, check_text(it));
    }
    if issues.is_none() {
        out += "(just launched: the check starts 20 s after launch)\n";
    }
    ok_text(out)
}
fn s_<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

async fn central_banks(a: Value, _c: ToolCaller) -> ToolResult {
    let key = str_arg(&a, "bank");
    // the Fed's and the ECB's odds past 5 min: asked now, the answer waits for the Fed's (≤ 15 s)
    let _ = rpc("centralbanks.refreshOdds", json!({ "maxAgeSec": 300 })).await;
    let asked = Utc::now();
    let mut banks = Value::Null;
    for _ in 0..30 {
        banks = rpc("centralbanks.list", Value::Null).await.unwrap_or(Value::Null);
        let list = banks.as_array().cloned().unwrap_or_default();
        let rates = list.iter().filter(|b| b["rate"].is_number()).count();
        let fed = list.iter().find(|b| s_(b, "id") == "FED");
        let odds_in = fed.map(|f| f["priced"].as_bool().unwrap_or(false)
            && f["pricedAt"].as_str().and_then(dw_news::util::parse_iso).map(|t| (asked - t).num_seconds() < 300).unwrap_or(false)).unwrap_or(true);
        if rates >= 6 && odds_in {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    let list = banks.as_array().cloned().unwrap_or_default();
    let mut out = "Central banks (rates from official feeds; odds computed by Deepwater from futures where priced)\n".to_string();
    let date = |v: &Value| v.as_str().map(|s| s.chars().take(10).collect::<String>()).unwrap_or_default();
    let line = |b: &Value, full: bool, out: &mut String| {
        let next = &b["nextMeeting"];
        let o = &b["nextOdds"];
        let rate = if !s_(b, "rateText").is_empty() { s_(b, "rateText").to_string() } else if b["rate"].is_number() { format!("{}%", num(f(&b["rate"]), 2)) } else { "not loaded".into() };
        *out += &format!("{} ({}, {}): rate {rate}{} | next meeting {}", s_(b, "name"), s_(b, "code"), s_(b, "currency"),
            if b["rateAsOf"].is_string() { format!(" as of {}", date(&b["rateAsOf"])) } else { String::new() },
            if next["decision"].is_string() { date(&next["decision"]) } else { "n/a".into() });
        if o["valid"].as_bool().unwrap_or(false) {
            let priced_at = b["pricedAt"].as_str().and_then(dw_news::util::parse_iso);
            let id = s_(b, "id");
            *out += &format!(" | odds cut {}% hold {}% hike {}% | implied {} bp | bias {}{}{}", num(f(&o["cut"]) * 100.0, 0), num(f(&o["hold"]) * 100.0, 0), num(f(&o["hike"]) * 100.0, 0),
                num(f(&b["impliedBp"]), 1), s_(b, "bias"),
                priced_at.map(|t| format!("{}{}", if id == "RBA" || id == "RBNZ" { " | odds published " } else { " | odds computed " }, age_text(Some(t)))).unwrap_or_default(),
                if b["pricedDay"].is_string() { format!(" from the market data of {} (published once a day)", date(&b["pricedDay"])) } else { String::new() });
        } else {
            *out += &format!(" | no market pricing{}", if s_(b, "pricingNote").is_empty() { String::new() } else { format!(" ({})", s_(b, "pricingNote")) });
        }
        let others: Vec<String> = b["otherOdds"].as_array().into_iter().flatten()
            .map(|x| format!("{} {} bp ({})", s_(x, "source"), num(f(&x["bp"]), 1), utc(x["at"].as_str().and_then(dw_news::util::parse_iso)))).collect();
        if !others.is_empty() {
            *out += &format!(" | other sources for the next meeting: {}", others.join(", "));
        }
        *out += "\n";
        if !full {
            return;
        }
        let path: Vec<String> = b["path"].as_array().into_iter().flatten().map(|p| format!("{} {}%", date(&p["meeting"]["decision"]), num(f(&p["rate"]), 2))).collect();
        if !path.is_empty() {
            *out += &format!("  implied path: {} ({})\n", path.join(", "), if s_(b, "pricingSourceEn").is_empty() { s_(b, "pricingSource") } else { s_(b, "pricingSourceEn") });
        }
        for d in b["decisions"].as_array().into_iter().flatten().take(4) {
            let text = if s_(d, "textEn").is_empty() { s_(d, "text") } else { s_(d, "textEn") };
            *out += &format!("  decision {}: {text}{}\n", date(&d["date"]), if s_(d, "vote").is_empty() { String::new() } else { format!(" (vote {})", s_(d, "vote")) });
        }
    };
    if !key.is_empty() {
        let b = rpc("centralbanks.get", json!({ "key": key })).await.unwrap_or(Value::Null);
        if b.is_null() {
            return fail(format!("error: unknown central bank \"{key}\" (FED ECB BOE BOJ SNB RBA RBNZ BOC, or their currency)"));
        }
        line(&b, true, &mut out);
    } else {
        for b in &list {
            line(b, false, &mut out);
        }
    }
    if list.is_empty() {
        out += "(still loading: ask again in a moment)\n";
    }
    ok_text(out)
}

// ------------------------------------------------------------------------------------------------ positioning
async fn cot(a: Value, _c: ToolCaller) -> ToolResult {
    let q = str_arg(&a, "market");
    let markets = rpc("cot.markets", json!({})).await.unwrap_or(Value::Null);
    let list = markets.as_array().cloned().unwrap_or_default();
    let mut m = list.iter().find(|x| s_(x, "id") == q.to_uppercase()).cloned();
    if m.is_none() {
        m = rpc("cot.marketForSymbol", json!({ "symbol": q })).await.ok().filter(|v| !v.is_null());
    }
    let Some(m) = m else {
        let ids: Vec<&str> = list.iter().map(|x| s_(x, "id")).collect();
        return fail(format!("error: unknown COT market \"{q}\". Markets: {}", ids.join(", ")));
    };
    let weeks = int_arg(&a, "weeks", 6, 1, 26) as usize;
    let h = match rpc("cot.history", json!({ "id": s_(&m, "id") })).await {
        Ok(h) => h,
        Err(e) => return fail(format!("error: COT data not available ({e})")),
    };
    let ws = h["weeks"].as_array().cloned().unwrap_or_default();
    if ws.is_empty() || !s_(&h, "error").is_empty() {
        return fail(format!("error: COT data not available ({})", s_(&h, "error")));
    }
    let mut out = format!("CFTC Commitments of Traders — {} (positions as of each report's Tuesday){}\n", s_(&h["market"], "contract"),
        if h["stale"].as_bool().unwrap_or(false) { " [cached copy, network failed]" } else { "" });
    let last = ws.last().unwrap();
    let mut head = vec!["date".to_string(), "open interest".into()];
    for c in last["legacy"].as_array().into_iter().flatten().chain(last["second"].as_array().into_iter().flatten()) {
        head.push(format!("{} net", s_(c, "name")));
    }
    out += &(head.join(" | ") + "\n");
    let net = |c: &Value| f(&c["lng"]["pos"]) - f(&c["sht"]["pos"]);
    for w in &ws[ws.len().saturating_sub(weeks)..] {
        let mut row = vec![s_(w, "date").chars().take(10).collect::<String>(), num(f(&w["oi"]), 0)];
        for c in w["legacy"].as_array().into_iter().flatten().chain(w["second"].as_array().into_iter().flatten()) {
            row.push(num(net(c), 0));
        }
        out += &(row.join(" | ") + "\n");
    }
    ok_text(out)
}

async fn retail(a: Value, _c: ToolCaller) -> ToolResult {
    let st = rpc("retail.state", Value::Null).await.unwrap_or(Value::Null);
    let syms = st["symbols"].as_array().cloned().unwrap_or_default();
    if syms.is_empty() || st["time"].is_null() {
        return fail(if s_(&st, "state") == "connected" { "retail sentiment: no answer received yet" } else {
            "retail sentiment needs the user's Myfxbook login (Positioning › Retail Sentiment); not connected, nothing read" });
    }
    let q = str_arg(&a, "symbol").to_uppercase().replace('/', "");
    let mut out = format!("Retail trader positioning (Myfxbook community outlook, received {})\nsymbol | long % | short % | positions | avg long price | avg short price\n",
        utc(st["time"].as_str().and_then(dw_news::util::parse_iso)));
    let mut n = 0;
    for s in &syms {
        if !q.is_empty() && s_(s, "name") != q {
            continue;
        }
        out += &format!("{} | {} | {} | {} | {} | {}\n", s_(s, "display"), num(f(&s["longPct"]), 0), num(f(&s["shortPct"]), 0), num(f(&s["totalPositions"]), 0),
            num(f(&s["avgLong"]), 5), num(f(&s["avgShort"]), 5));
        n += 1;
        if n >= 40 {
            break;
        }
    }
    if n == 0 {
        out += &format!("(no symbol {q} in the outlook)\n");
    }
    ok_text(out)
}

async fn risk(_a: Value, _c: ToolCaller) -> ToolResult {
    // inputs older than 5 min are fetched again (the page reloads every 30 min and only while it is shown)
    let d = match tokio::time::timeout(std::time::Duration::from_secs(15), rpc("risk.index", json!({ "ttl": 300 }))).await {
        Ok(Ok(d)) => d,
        _ => rpc("risk.current", Value::Null).await.unwrap_or(Value::Null),
    };
    if d.is_null() || !d["value"].is_number() {
        let e = s_(&d, "error");
        return fail(format!("risk sentiment not available{}", if e.is_empty() { String::new() } else { format!(": {e}") }));
    }
    let updated = d["updated"].as_str().and_then(dw_news::util::parse_iso);
    let mut out = format!("Risk sentiment index (computed by Deepwater, 0 = extreme risk-off, 100 = extreme risk-on), inputs fetched {} UTC ({})\n",
        updated.map(|t| t.format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default(), age_text(updated));
    let v = f(&d["value"]);
    let zone = ["EXTREME OFF", "RISK-OFF", "NEUTRAL", "RISK-ON", "EXTREME ON"][if v < 20.0 { 0 } else if v < 40.0 { 1 } else if v < 60.0 { 2 } else if v < 80.0 { 3 } else { 4 }];
    out += &format!("composite {} ({zone}), week ago {}, month ago {}, components available {}/7\ncomponent | reading | percentile\n", num(v, 0), num(f(&d["weekAgo"]), 0),
        num(f(&d["monthAgo"]), 0), d["available"].as_i64().unwrap_or(0));
    for c in d["components"].as_array().into_iter().flatten() {
        out += &format!("{} | {} | {}\n", s_(c, "name"), if s_(c, "rawText").is_empty() { "n/a" } else { s_(c, "rawText") }, num(f(&c["percentile"]), 0));
    }
    ok_text(out)
}

// ------------------------------------------------------------------------------------------------ banks
async fn bank_forecasts(a: Value, _c: ToolCaller) -> ToolResult {
    let q = str_arg(&a, "market").to_uppercase().replace('/', "");
    let st = rpc("forecasts.state", Value::Null).await.unwrap_or(Value::Null);
    if !st["loaded"].as_bool().unwrap_or(false) {
        let _ = tokio::time::timeout(std::time::Duration::from_secs(10), rpc("forecasts.refresh", Value::Null)).await;
    }
    let all = rpc("forecasts.get", json!({ "marketId": q })).await.unwrap_or(Value::Null);
    let all = all.as_array().cloned().unwrap_or_default();
    let markets = rpc("forecasts.markets", json!({})).await.unwrap_or(Value::Null);
    let markets = markets.as_array().cloned().unwrap_or_default();
    if all.is_empty() {
        let err = s_(&rpc("forecasts.state", Value::Null).await.unwrap_or(Value::Null), "error").to_string();
        let ids: Vec<&str> = markets.iter().map(|m| s_(m, "id")).collect();
        return fail(if err.is_empty() { format!("no bank forecast for \"{q}\". Markets: {}", ids.join(", ")) } else { format!("bank forecasts not available: {err}") });
    }
    let banks = rpc("banks.list", json!({})).await.unwrap_or(Value::Null);
    let banks = banks.as_array().cloned().unwrap_or_default();
    let mut out = "Bank forecasts (published tables; only ING publishes free machine-readable ones)\nbank | market | quarter | forecast | revised\n".to_string();
    for x in &all {
        let m = markets.iter().find(|m| s_(m, "id") == s_(x, "marketId"));
        let b = banks.iter().find(|b| s_(b, "id") == s_(x, "bankId"));
        let dec = m.and_then(|m| m["decimals"].as_u64()).unwrap_or(4) as usize;
        let unit = m.map(|m| s_(m, "unit")).unwrap_or("");
        out += &format!("{} | {} | Q{} {} | {}{} | {}\n", b.map(|b| s_(b, "shortName")).unwrap_or(s_(x, "bankId")), m.map(|m| s_(m, "display")).unwrap_or(s_(x, "marketId")),
            x["quarter"]["q"].as_i64().unwrap_or(0), x["quarter"]["year"].as_i64().unwrap_or(0), num(f(&x["value"]), dec),
            if unit.is_empty() { String::new() } else { format!(" {unit}") }, s_(x, "revised").chars().take(10).collect::<String>());
    }
    ok_text(out)
}

async fn bank_research(a: Value, _c: ToolCaller) -> ToolResult {
    let bank = str_arg(&a, "bank").to_lowercase();
    let max = int_arg(&a, "max", 10, 1, 25) as usize;
    let mut notes = rpc("research.notes", json!({ "bankId": "" })).await.ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
    if notes.is_empty() {
        let _ = tokio::time::timeout(std::time::Duration::from_secs(10), rpc("research.refresh", Value::Null)).await;
        for _ in 0..20 {
            notes = rpc("research.notes", json!({ "bankId": "" })).await.ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
            if !notes.is_empty() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
    }
    let banks = rpc("banks.list", json!({})).await.ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
    let mut out = "Bank research notes (public research feeds), newest first\n".to_string();
    let mut n = 0;
    for note in &notes {
        let b = banks.iter().find(|b| s_(b, "id") == s_(note, "bankId"));
        let short = b.map(|b| s_(b, "shortName")).unwrap_or(s_(note, "bankId"));
        if !bank.is_empty() && s_(note, "bankId") != bank && short.to_lowercase() != bank {
            continue;
        }
        out += &format!("- {} | {short} | {} | {}{}\n", utc(note["published"].as_str().and_then(dw_news::util::parse_iso)), s_(note, "type"), s_(note, "title"),
            if s_(note, "summary").is_empty() { String::new() } else { format!("\n  {}", s_(note, "summary").chars().take(280).collect::<String>()) });
        n += 1;
        if n >= max {
            break;
        }
    }
    if n == 0 {
        out += "(no note)\n";
    }
    ok_text(out)
}

// ------------------------------------------------------------------------------------------------ sessions
async fn market_hours(_a: Value, _c: ToolCaller) -> ToolResult {
    let st = rpc("sessions.state", json!({})).await.unwrap_or(Value::Null);
    let now = st["utc"].as_str().and_then(dw_news::util::parse_iso).unwrap_or_else(Utc::now);
    let list = rpc("sessions.list", Value::Null).await.ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
    let mut out = format!("Forex sessions now ({})\nsession | state | opens / closes (UTC)\n", utc(Some(now)));
    for s in st["sessions"].as_array().into_iter().flatten() {
        let name = list.iter().find(|x| s_(x, "id") == s_(s, "id")).map(|x| s_(x, "name").to_string()).unwrap_or_else(|| s_(s, "name").to_string());
        if s["open"].as_bool().unwrap_or(false) {
            out += &format!("{name} | OPEN | closes {}\n", utc(s["current"]["close"].as_str().and_then(dw_news::util::parse_iso)));
        } else {
            out += &format!("{name} | closed | opens {}\n", utc(s["next"]["open"].as_str().and_then(dw_news::util::parse_iso)));
        }
    }
    ok_text(out)
}

// ------------------------------------------------------------------------------------------------ analytics
async fn technical(a: Value, _c: ToolCaller) -> ToolResult {
    let q = str_arg(&a, "symbol");
    let Some(i) = resolve(&q) else { return fail(unknown_instrument(&q)) };
    let r = rpc("technical.read", json!({ "symbol": i.symbol })).await.unwrap_or(Value::Null);
    if r.is_null() {
        return fail(format!("error: no daily history for {}", i.symbol));
    }
    if !r["ok"].as_bool().unwrap_or(false) {
        return fail(format!("technical read not available: {}", s_(&r, "error")));
    }
    let d = i.decimals as usize;
    let lean = |v: &Value| match v.as_str() { Some("Bull") => "bullish", Some("Bear") => "bearish", _ => "neutral" };
    let mut out = format!("Technical read of {} ({}), computed by Deepwater from daily Yahoo closes, last close {}\n", i.name, i.symbol, utc_s(r["lastTime"].as_i64().unwrap_or(0), "%Y-%m-%d"));
    out += &format!("last {} | EMA20 {} | EMA50 {} | trend {} ({})\n", num(f(&r["last"]), d), num(f(&r["ema20"]), d), num(f(&r["ema50"]), d), lean(&r["trend"]), pct(f(&r["trendPct"]), 2));
    out += &format!("RSI(14) {} | ROC(10) {} | momentum {}\n", num(f(&r["rsi"]), 1), pct(f(&r["roc10"]), 2),
        match s_(&r, "momentum") { "Overbought" => "overbought", "Oversold" => "oversold", _ => "neutral" });
    out += &format!("ATR {}% of price (percentile {}) | annualised volatility {}% | structure {}\n", num(f(&r["atrPct"]), 2), num(f(&r["atrPctile"]), 0), num(f(&r["volAnn"]), 1), lean(&r["structure"]));
    let _ = i.category == Category::Crypto;
    ok_text(out)
}

async fn liquidity(a: Value, _c: ToolCaller) -> ToolResult {
    let q = str_arg(&a, "symbol");
    let Some(i) = resolve(&q) else { return fail(unknown_instrument(&q)) };
    let r = rpc("liquidity.analyze", json!({ "symbol": i.symbol, "interval": "1h", "range": "2y" })).await.unwrap_or(Value::Null);
    let last = f(&r["last"]);
    if r.is_null() || !last.is_finite() || r["series"]["bars"].as_array().map(|b| b.is_empty()).unwrap_or(true) {
        return fail(format!("error: no hourly history for {}", i.symbol));
    }
    let d = i.decimals as usize;
    let mut open: Vec<Value> = r["pools"].as_array().into_iter().flatten().filter(|p| s_(p, "state") == "Untested").cloned().collect();
    open.sort_by(|x, y| (f(&x["level"]) - last).abs().partial_cmp(&(f(&y["level"]) - last).abs()).unwrap_or(std::cmp::Ordering::Equal));
    let mut out = format!("Liquidity pools of {} ({}), equal highs / lows found by Deepwater on 1h Yahoo bars; last {}\nside | level | distance | touches\n", i.name, i.symbol, num(last, d));
    for p in open.iter().take(10) {
        out += &format!("{} | {} | {} | {}\n", if s_(p, "side") == "BuySide" { "buy-side (stops above equal highs)" } else { "sell-side (stops below equal lows)" },
            num(f(&p["level"]), d), pct((f(&p["level"]) / last - 1.0) * 100.0, 2), p["touches"].as_i64().unwrap_or(0));
    }
    if open.is_empty() {
        out += "(no untested pool)\n";
    }
    ok_text(out)
}

async fn seasonal(a: Value, _c: ToolCaller) -> ToolResult {
    let q = str_arg(&a, "symbol");
    let Some(i) = resolve(&q) else { return fail(unknown_instrument(&q)) };
    let years = int_arg(&a, "years", 10, 5, 20);
    let p = rpc("seasonality.paths", json!({ "symbol": i.symbol, "years": years })).await.unwrap_or(Value::Null);
    if p.is_null() || p["closes"].as_i64().unwrap_or(0) == 0 {
        let e = s_(&p, "error");
        return fail(format!("error: no history for {}{}", i.symbol, if e.is_empty() { String::new() } else { format!(" ({e})") }));
    }
    let ys = p["dataset"]["years"].as_array().map(|y| y.len()).unwrap_or(0);
    let monthly = p["monthly"].as_array().cloned().unwrap_or_default();
    if ys == 0 || monthly.is_empty() {
        return fail(format!("seasonality not available for {}", i.symbol));
    }
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let mut out = format!("Seasonality of {} ({}), {ys} years of daily Yahoo closes, average return per calendar month (computed by Deepwater)\nmonth | average % | years\n", i.name, i.symbol);
    for m in &monthly {
        let k = m["month"].as_i64().unwrap_or(1).clamp(1, 12) as usize;
        out += &format!("{} | {} | {}\n", MONTHS[k - 1], pct(f(&m["mean"]), 2), m["n"].as_i64().unwrap_or(0));
    }
    ok_text(out)
}

async fn fundamentals(_a: Value, _c: ToolCaller) -> ToolResult {
    let mut v = Value::Null;
    for _ in 0..50 {
        v = rpc("fundamental.scores", Value::Null).await.unwrap_or(Value::Null);
        if v["ready"].as_bool().unwrap_or(false) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    if !v["ready"].as_bool().unwrap_or(false) {
        let st = s_(&v, "status");
        return fail(format!("fundamental scores still loading{}", if st.is_empty() { String::new() } else { format!(": {st}") }));
    }
    let mut out = "Fundamental heatmap (scores computed by Deepwater from central-bank and macro series; rank 1 = strongest)\nrank | currency | score | bias | rates | inflation | growth | labour | activity | sentiment\n".to_string();
    for s in v["scores"].as_array().into_iter().flatten() {
        let mut row = vec![s["rank"].as_i64().unwrap_or(0).to_string(), s_(s, "ccy").to_string(), num(f(&s["score"]), 0), s_(s, "bias").to_string()];
        for c in s["sig"].as_array().into_iter().flatten() {
            row.push(format!("{}{}", s_(c, "word"), if s_(c, "sub").is_empty() { String::new() } else { format!(" ({})", s_(c, "sub")) }));
        }
        out += &(row.join(" | ") + "\n");
    }
    out += "Real policy rate (policy rate less CPI y/y; the difference between two currencies is the carry after inflation)\ncurrency | policy rate | CPI y/y | real rate | core CPI y/y | real rate on core\n";
    for i in v["inputs"].as_array().into_iter().flatten() {
        let pr = f(&i["policyRate"]);
        let cpi = f(&i["cpi"]["value"]);
        let core = f(&i["coreCpi"]["value"]);
        let real = |x: f64| if pr.is_finite() && x.is_finite() { pr - x } else { f64::NAN };
        let per = |r: &Value| s_(r, "period").chars().take(7).collect::<String>();
        out += &format!("{} | {}% | {}% ({}) | {}% | {}% ({}) | {}%\n", s_(i, "ccy"), num(pr, 2), num(cpi, 1), per(&i["cpi"]), num(real(cpi), 2), num(core, 1), per(&i["coreCpi"]), num(real(core), 2));
    }
    ok_text(out)
}

// ------------------------------------------------------------------------------------------------ account
async fn track_record(a: Value, _c: ToolCaller) -> ToolResult {
    let v = rpc("account.view", json!({ "year": 0, "instrument": "", "side": 0, "strategy": "" })).await.unwrap_or(Value::Null);
    let acc = &v["account"];
    if !v["hasAccount"].as_bool().unwrap_or(false) || acc.is_null() {
        return fail("no trading account in Account › Track Record");
    }
    let max = int_arg(&a, "trades", 15, 0, 50) as usize;
    let st = &v["stats"];
    let ccy = s_(acc, "currency");
    let mut out = format!("Track record of the user's account \"{}\" ({}, {ccy}){}\n", s_(acc, "name"), s_(acc, "platform"),
        if acc["demo"].as_bool().unwrap_or(false) { " — SAMPLE DATA, not real trades" } else { "" });
    out += &format!("closed trades {} | net {} {ccy} | win rate {}% | profit factor {} | average win {} | average loss {} | max drawdown {} ({}%)\n",
        st["n"].as_i64().unwrap_or(0), num2(f(&st["net"])), num(f(&st["winRate"]) * 100.0, 1), num2(f(&st["profitFactor"])), num2(f(&st["avgWin"])), num2(f(&st["avgLoss"])),
        num2(f(&st["maxDd"])), num(f(&st["maxDdPct"]) * 100.0, 1));
    if max > 0 {
        let mut trades = v["trades"].as_array().cloned().unwrap_or_default();
        trades.sort_by_key(|t| t["close"].as_i64().unwrap_or(0));
        out += "last trades: close time | symbol | side | lots | entry | exit | net\n";
        for t in trades.iter().rev().take(max) {
            let close = t["close"].as_i64().and_then(|ms| Utc.timestamp_millis_opt(ms).single());
            out += &format!("{} | {} | {} | {} | {} | {} | {}\n", utc(close), s_(t, "symbol"), if s_(t, "side") == "long" { "long" } else { "short" }, num2(f(&t["lots"])),
                num(f(&t["entry"]), 5), num(f(&t["exit"]), 5), num2(f(&t["net"])));
        }
    }
    ok_text(out)
}

// ------------------------------------------------------------------------------------------------ Data › Technical data
use dw_data::technicaldata::{self as td, spec, types::timeframes};

pub fn market_of(q: &str) -> String {
    let mut m: String = q.trim().to_uppercase().replace(['/', '-'], "");
    if m.is_empty() {
        m = "BTCUSDT".into();
    }
    if m == "BTCUSD" || m == "BINANCE:BTCUSD" {
        m = "BTCUSDT".into();
    }
    td::bars::stored_market(&m)
}
fn tf_of(q: &str) -> i32 {
    if let Some(t) = timeframes().iter().find(|t| t.name == q) {
        return t.seconds;
    }
    timeframes().iter().find(|t| t.name.eq_ignore_ascii_case(q) && q != "1M").map(|t| t.seconds).unwrap_or(0)
}
fn tf_names() -> String {
    timeframes().iter().map(|t| t.name).collect::<Vec<_>>().join(", ")
}
/// A day or a week at midnight UTC (crypto): the date; a forex one starts the evening before at 21:00 or 22:00: the time too.
pub fn when(t: i64, tf: i32) -> String {
    if t <= 0 {
        return "none".into();
    }
    utc_s(t, if tf >= 86400 && t % 86400 == 0 { "%Y-%m-%d" } else { "%Y-%m-%d %H:%M" })
}

pub fn market_coverage_text(as_of: i64) -> Result<String, String> {
    let st = td::store();
    let markets = st.pairs();
    if markets.is_empty() {
        return Err("Data › Technical data records no pair (pairs are added in Data › Technical data)".into());
    }
    let mut out = "Data › Technical data (technical-data.sqlite): bars stored by Deepwater for the pairs the user chose, closed bars only, each pair's timeframes from its first day; indicators computed by Deepwater's Charts engine on each series' whole history, each pair its own. Crypto (BINANCE:…): Binance spot, kept up to date every minute while Deepwater runs. Forex (DUKASCOPY:…): Dukascopy's bid prices, up to the last whole UTC day (Dukascopy publishes a day once it is over); a trading day runs from 17:00 to 17:00 New York, so a daily bar starts at 21:00 or 22:00 UTC the evening before, and 4h bars start from that 17:00; no forex bar on weekends (not counted as holes); volume is Dukascopy's own, with no trade count or taker buys. Times are bar open times, UTC.\n".to_string();
    for m in &markets {
        let sp = spec::spec_from_json(&st.pair_spec(m));
        out += &format!("\nmarket {m} ({}; history asked from {})\ntimeframe | bars | first | last | whole history | indicators up to | holes (bars missing: the exchange's own outages)\n",
            td::bars::source_of(m), if sp.start != 0 { when(sp.start, 86400) } else { "the source's first bar".into() });
        for t in timeframes() {
            if !sp.timeframes.contains(&t.seconds) {
                continue;
            }
            let mut s = st.state(m, t.seconds);
            let mut i = st.ind_state(m, t.seconds);
            let mut cut = 0; // evaluation mode: the newest bar closed by then
            if as_of > 0 && s.count > 0 {
                cut = as_of - t.seconds as i64;
                if s.last > cut {
                    s.count = if s.first <= cut { st.count(m, t.seconds, s.first, cut) } else { 0 };
                    let lb = st.before(m, t.seconds, cut + 1, 1);
                    s.last = lb.last().map(|k| k.t).unwrap_or(0);
                    s.history_done = s.history_done && s.count > 0;
                }
                i.last = i.last.min(s.last);
            }
            if s.count == 0 {
                out += &format!("{} | 0 | none yet\n", t.name);
                continue;
            }
            let (mut holes, mut missing) = (0i64, 0i64);
            for g in st.gaps(m, t.seconds) {
                if cut != 0 && g.to > cut {
                    continue; // a hole known only once the bar after it came
                }
                holes += 1;
                missing += g.missing;
            }
            out += &format!("{} | {} | {} | {} | {} | {} | {}\n", t.name, s.count, when(s.first, t.seconds), when(s.last, t.seconds), if s.history_done { "yes" } else { "not yet" },
                when(i.last, t.seconds), if holes > 0 { format!("{holes} ({missing} bars)") } else { "none".into() });
        }
        let mut d = vec![];
        for c in spec::columns_of(&sp) {
            let on_tf = if c.intraday_only {
                " [intraday only]".to_string()
            } else if !c.tfs.is_empty() {
                let n: Vec<&str> = timeframes().iter().filter(|t| c.tfs.contains(&t.seconds)).map(|t| t.name).collect();
                format!(" [only {}]", n.join(", "))
            } else {
                String::new()
            };
            d.push(format!("{} = {}({}).{}{on_tf}", c.name, c.id, td::qtjson::compact(&Value::Object(spec::full_params(&c.id, &c.params))), c.output));
        }
        out += &format!("indicator columns (Charts indicator, settings, output): {}. Warm-up: the first {} bars of each series (long averages not settled yet).\n",
            if d.is_empty() { "none".to_string() } else { d.join("; ") }, spec::warmup_of(&sp));
        if m.starts_with("BINANCE:") {
            // the order flow it records (get_footprint, get_order_book, get_open_interest)
            let mut of = vec![];
            let span = |a: i64, b: i64, n: usize| format!("{n} days, {} to {}", when(a, 86400), when(b, 86400));
            for v in &sp.footprint {
                let mut days: Vec<i64> = st.footprint_days(m, v).iter().map(|d| d.day).collect();
                if as_of > 0 {
                    days.retain(|d| d + 86400 <= as_of); // the whole days over by then
                }
                of.push(format!("footprint {v}: {}", if days.is_empty() { "collecting, none stored yet".to_string() } else { span(days[0], *days.last().unwrap(), days.len()) }));
            }
            for (on, kind, name) in [(sp.depth, "depth", "perpetual book depth"), (sp.open_interest, "oi", "open interest")] {
                if !on {
                    continue;
                }
                let mut days: Vec<i64> = st.archive_days(m, kind).iter().map(|d| d.day).collect();
                if as_of > 0 {
                    days.retain(|d| d + 86400 <= as_of);
                }
                of.push(format!("{name}: {}", if days.is_empty() { "collecting, none stored yet".to_string() } else { span(days[0], *days.last().unwrap(), days.len()) }));
            }
            if sp.live_book {
                of.push(if as_of > 0 { "live book and trades: off in evaluation mode".into() } else { "live book and trades (memory, spot and perpetual): on".into() });
            }
            out += &format!("order flow: {}\n", if of.is_empty() { "none recorded".to_string() } else { of.join("; ") });
        }
    }
    out += "\nRead bars with get_technical_data; the order flow with get_footprint, get_order_book and get_open_interest.\n";
    if as_of > 0 {
        out = format!("EVALUATION MODE: as of {} (what was stored and over by then).\n{out}", as_of_stamp(as_of));
    }
    Ok(out)
}

async fn market_coverage(_a: Value, c: ToolCaller) -> ToolResult {
    let as_of = as_of_for("get_technical_coverage", &c); // evaluation mode: what was stored and closed by then
    match tokio::task::spawn_blocking(move || market_coverage_text(as_of)).await {
        Ok(Ok(t)) => ok_text(t),
        Ok(Err(e)) => fail(e),
        Err(e) => fail(format!("error: {e}")),
    }
}

/// "2024-03-01", "2024-03-01 14:00", "2024-03-01T14:00:05" → Unix s (UTC).
pub fn parse_time(v: &str) -> Option<i64> {
    let v = v.trim();
    for (f, n) in [("%Y-%m-%d %H:%M:%S", 19), ("%Y-%m-%dT%H:%M:%S", 19), ("%Y-%m-%d %H:%M", 16), ("%Y-%m-%dT%H:%M", 16)] {
        if let Some(p) = v.get(..n) {
            if let Ok(t) = chrono::NaiveDateTime::parse_from_str(p, f) {
                return Some(t.and_utc().timestamp());
            }
        }
    }
    NaiveDate::parse_from_str(v.get(..10).unwrap_or(v), "%Y-%m-%d").ok().map(|d| d.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp())
}

pub fn market_bars_text(a: &Value, as_of: i64) -> Result<String, String> {
    let st = td::store();
    let m = market_of(&str_arg(a, "market"));
    let pairs = st.pairs();
    if m.is_empty() || !pairs.contains(&m) {
        return Err(format!("error: no stored market \"{}\". Stored: {}", str_arg(a, "market"), if pairs.is_empty() { "none yet".to_string() } else { pairs.join(", ") }));
    }
    let sp = spec::spec_from_json(&st.pair_spec(&m));
    let tf_name = if str_arg(a, "timeframe").is_empty() { "1h".to_string() } else { str_arg(a, "timeframe") };
    let tf = tf_of(&tf_name);
    if tf == 0 {
        return Err(format!("error: timeframe must be one of {}", tf_names()));
    }
    let s = st.state(&m, tf);
    if !sp.timeframes.contains(&tf) {
        let n: Vec<&str> = timeframes().iter().filter(|t| sp.timeframes.contains(&t.seconds)).map(|t| t.name).collect();
        return Err(format!("error: {m} is not recorded on {tf_name} (its timeframes: {})", n.join(", ")));
    }
    if s.count == 0 {
        return Err(format!("error: no {tf_name} bar of {m} stored yet"));
    }
    let want = int_arg(a, "bars", 20, 1, 200) as usize;
    let tfl = tf as i64;
    let mut end = if as_of > 0 { s.last.min(as_of - tfl) } else { s.last };
    let end_arg = str_arg(a, "end");
    if !end_arg.is_empty() {
        let Some(e) = parse_time(&end_arg) else { return Err("error: end must be a UTC date or time like 2024-03-01 or 2024-03-01 14:00".into()) };
        end = e;
        if as_of > 0 && end > as_of {
            return Err(after_clock(as_of, &format!("end {end_arg}")));
        }
        if as_of > 0 {
            end = end.min(as_of - tfl); // the bar holding that time had not closed yet
        }
        if end < s.first {
            return Err(format!("error: the stored {tf_name} bars of {m} start at {}", when(s.first, tf)));
        }
    }
    if as_of > 0 && end < s.first {
        return Err(format!("error: no {tf_name} bar of {m} had closed by {}", as_of_stamp(as_of)));
    }
    // columns: the indicators asked for (or a key set), always after the bar itself
    let all = st.indicator_columns_of(&m);
    let mut cols: Vec<String> = list_arg(a, "columns").into_iter().map(|c| c.to_lowercase()).collect();
    for c in &cols {
        if !all.contains(c) {
            return Err(format!("error: no indicator column \"{c}\". Columns: {}", all.join(", ")));
        }
    }
    if cols.is_empty() {
        // a key set when the pair has it, else its first ten
        for c in ["rsi14", "macd_hist", "bb_pb", "bb_width", "atr14", "adx14", "ema20", "ema50", "ema200", "vwap"] {
            if all.iter().any(|x| x == c) && (tf < 86400 || c != "vwap") {
                cols.push(c.into());
            }
        }
        if cols.is_empty() {
            cols = all.iter().take(10).cloned().collect();
        }
    }
    let idx: Vec<usize> = cols.iter().map(|c| all.iter().position(|x| x == c).unwrap_or(usize::MAX)).collect();
    let bars = st.before(&m, tf, end + 1, want as i64 + 1); // one more: the hole before the first
    if bars.is_empty() {
        return Err(format!("error: no bar at or before {end_arg}"));
    }
    let mut ind = std::collections::HashMap::new();
    for r in st.indicators(&m, tf, bars[0].t, bars.last().unwrap().t, 0) {
        ind.insert(r.t, r);
    }
    let dec = |c: &str| if c == "bb_pb" { 4 } else if c == "obv" { 1 } else { 2 };
    let fx = td::dukascopy::is_forex(&m);
    // forex: a price level (an average, a band) needs five decimals; an oscillator keeps two
    let dec_of = |c: &str, v: f64| if fx && v.is_finite() && v.abs() < 50.0 && c != "bb_pb" && !c.starts_with("rsi") && !c.starts_with("stoch") && !c.starts_with("adx") && !c.starts_with("di_") { 5 } else { dec(c) };
    let mut head = format!("{m} {tf_name} bars ({}, closed bars; indicators by Deepwater's Charts engine), oldest first, times UTC (bar open){}\n", td::bars::source_of(&m),
        if fx { "; forex volume is Dukascopy's own, no taker buys" } else { "" });
    if as_of > 0 {
        head = format!("EVALUATION MODE: as of {} (the bars closed by then).\n{head}", as_of_stamp(as_of));
    }
    let cols_line = format!("time | open | high | low | close | volume | taker buy % | {}\n", cols.join(" | "));
    let mut rows: Vec<String> = vec![];
    let (mut holes, mut warm) = (0, 0);
    let mut budget = MAX_CHARS as i64 - (head.chars().count() + cols_line.chars().count()) as i64 - 300;
    let pd = if fx { 5 } else { 2 };
    let mut i = bars.len() as i64 - 1;
    while i >= 1 && rows.len() < want {
        let k = &bars[i as usize];
        let prev = &bars[i as usize - 1];
        let gap = if fx {
            let ne = td::dukascopy::next_expected(prev.t, tf);
            if k.t > ne { ((k.t - ne) / tfl).max(1) } else { 0 }
        } else {
            (k.t - prev.t) / tfl - 1 // forex: the weekend is no hole
        };
        let r = ind.get(&k.t);
        let mut cells = vec![
            format!("{}{}", when(k.t, tf), if gap > 0 { format!(" [{gap} bars missing before]") } else { String::new() }),
            num(k.o, pd), num(k.h, pd), num(k.l, pd), num(k.c, pd), num(k.v, 3),
            if fx { "n/a".into() } else { num(if k.v > 0.0 { k.tbv / k.v * 100.0 } else { f64::NAN }, 1) },
        ];
        for (j, ix) in idx.iter().enumerate() {
            cells.push(match r {
                None => "not computed yet".into(),
                Some(r) => {
                    let v = r.v.get(*ix).copied().unwrap_or(f64::NAN);
                    num(v, dec_of(&cols[j], v))
                }
            });
        }
        let mut line = cells.join(" | ");
        if r.map(|r| r.warm).unwrap_or(false) {
            line += " (warm-up)";
            warm += 1;
        }
        if budget - line.chars().count() as i64 - 1 < 0 {
            break;
        }
        budget -= line.chars().count() as i64 + 1;
        if gap > 0 {
            holes += 1;
        }
        rows.insert(0, line);
        i -= 1;
    }
    if bars.len() == 1 {
        let b = &bars[0];
        rows.push(format!("{} | {} | {} | {} | {}", when(b.t, tf), num2(b.o), num2(b.h), num2(b.l), num2(b.c)));
    }
    let mut out = format!("{head}{cols_line}{}\n", rows.join("\n"));
    if rows.len() < want && rows.len() < bars.len().saturating_sub(1) {
        out += &format!("[{} of the {want} bars asked fit in one answer: ask for fewer columns or bars]\n", rows.len());
    }
    if holes > 0 {
        out += "Holes: bars the exchange never published (its outages), not filled in.\n";
    }
    if warm > 0 {
        out += &format!("warm-up: among the first {} bars of the series, long averages not settled.\n", spec::warmup_of(&sp));
    }
    Ok(out)
}

async fn market_bars(a: Value, c: ToolCaller) -> ToolResult {
    let as_of = as_of_for("get_technical_data", &c); // evaluation mode: only the bars closed by then
    match tokio::task::spawn_blocking(move || market_bars_text(&a, as_of)).await {
        Ok(Ok(t)) => ok_text(t),
        Ok(Err(e)) => fail(e),
        Err(e) => fail(format!("error: {e}")),
    }
}

// ------------------------------------------------------------------------------------------------ Data › Macro data
fn fact_num(v: f64) -> String {
    if !v.is_finite() {
        return "n/a".into();
    }
    let mut t = format!("{:.*}", if v.abs() >= 1000.0 { 2 } else { 4 }, v);
    if t.contains('.') {
        while t.ends_with('0') {
            t.pop();
        }
        if t.ends_with('.') {
            t.pop();
        }
    }
    t
}
fn period_text(ms: i64, freq: &str) -> String {
    let t = Utc.timestamp_millis_opt(ms).single().unwrap_or_default();
    match freq {
        // "2024 (year)", not a bare "2024": blind trials shift the years of the marked forms only (blind.rs year_re), and
        // date_arg still reads it back (its first 4 characters)
        "A" => format!("{} (year)", t.format("%Y")),
        "Q" => format!("{}-Q{}", t.format("%Y"), (t.month() - 1) / 3 + 1),
        "M" => t.format("%Y-%m").to_string(),
        _ if t.format("%H:%M:%S").to_string() != "00:00:00" => t.format("%Y-%m-%d %H:%M").to_string(),
        _ => t.format("%Y-%m-%d").to_string(),
    }
}
fn stamp(ms: i64) -> String {
    if ms > 0 { Utc.timestamp_millis_opt(ms).single().map(|t| t.format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default() } else { "—".into() }
}
/// ms, 0 = none, -1 = unreadable.
fn date_arg(v: &str, end_of_day: bool) -> i64 {
    if v.is_empty() {
        return 0;
    }
    let v = v.trim();
    if let Some(t) = parse_time(v).filter(|_| v.len() > 10) {
        return t * 1000;
    }
    let ok = |d: Option<NaiveDate>| d.map(|d| d.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp_millis());
    // `get`, not `[..n]`: the model's text can be "2024年3月1日" or carry an en dash, and a byte cut inside a character panics
    if let Some(head) = v.get(..10) {
        if let Some(ms) = ok(NaiveDate::parse_from_str(head, "%Y-%m-%d").ok()) {
            return if end_of_day { ms + 86_400_000 - 1 } else { ms };
        }
    }
    if let Some(head) = v.get(..7) {
        if let Ok(d) = NaiveDate::parse_from_str(&format!("{head}-01"), "%Y-%m-%d") {
            let ms = ok(Some(d)).unwrap();
            if !end_of_day {
                return ms;
            }
            let next = if d.month() == 12 { NaiveDate::from_ymd_opt(d.year() + 1, 1, 1) } else { NaiveDate::from_ymd_opt(d.year(), d.month() + 1, 1) };
            return ok(next).unwrap() - 1;
        }
    }
    if let Some(head) = v.get(..4) {
        if let Ok(y) = head.parse::<i32>() {
            let ms = ok(NaiveDate::from_ymd_opt(y, 1, 1)).unwrap();
            return if end_of_day { ok(NaiveDate::from_ymd_opt(y + 1, 1, 1)).unwrap() - 1 } else { ms };
        }
    }
    -1
}

/// When a fact was known: its publication time, else (seen live) when Deepwater recorded it, else (imported history, no
/// publication time) an estimate: the end of its period plus a typical release lag. `estimated` tells which.
fn known_at(f: &Value, freq: &str, month_starts: bool) -> (i64, bool) {
    let at = f["at"].as_i64().unwrap_or(0);
    if at > 0 {
        return (at, false);
    }
    if s_(f, "origin") != "import" {
        return (f["recorded"].as_i64().unwrap_or(0), false);
    }
    let p = Utc.timestamp_millis_opt(f["period"].as_i64().unwrap_or(0)).single().unwrap_or_default();
    let add_months = |t: DateTime<Utc>, n: u32| t.checked_add_months(chrono::Months::new(n)).unwrap_or(t);
    let ms = match freq {
        "M" => (add_months(p, 1) + Duration::days(15)).timestamp_millis(),
        "Q" => (add_months(p, 3) + Duration::days(45)).timestamp_millis(),
        "A" => (add_months(p, 12) + Duration::days(120)).timestamp_millis(),
        _ if month_starts => add_months(p, 1).timestamp_millis(),
        _ => (p + Duration::days(1)).timestamp_millis(), // D, W, E: rates and prices are known the same day
    };
    (ms, true)
}

async fn macro_chains(a: Value, _c: ToolCaller) -> ToolResult {
    let list = rpc("macrodata.chains", Value::Null).await.unwrap_or(Value::Null);
    let all = list["chains"].as_array().cloned().unwrap_or_default();
    if all.is_empty() {
        return fail("Data › Macro data holds no chain yet (it fills from Deepwater's sources once the Macro data page has been opened)");
    }
    let words: Vec<String> = str_arg(&a, "query").to_lowercase().split_whitespace().map(String::from).collect();
    let family = str_arg(&a, "family").to_lowercase();
    let kind = str_arg(&a, "kind").to_lowercase();
    let max = int_arg(&a, "max", 30, 1, 100) as usize;
    let mut families = std::collections::BTreeMap::<String, usize>::new();
    let mut hits = vec![];
    for c in &all {
        *families.entry(s_(c, "family").to_string()).or_default() += 1;
        if !family.is_empty() && s_(c, "family") != family {
            continue;
        }
        if !kind.is_empty() && s_(c, "kind") != kind {
            continue;
        }
        let hay = format!("{} {} {} {}", s_(c, "key"), s_(c, "subject"), s_(c, "indicator"), s_(c, "source")).to_lowercase();
        if words.iter().all(|w| hay.contains(w)) {
            hits.push(c.clone());
        }
    }
    let fam: Vec<String> = families.iter().map(|(k, v)| format!("{k} {v}")).collect();
    let mut out = format!("Data › Macro data (macro-data.sqlite): every economic fact Deepwater has recorded, real or forecast, in chains: one indicator of one subject, one kind (actual, forecast, consensus, implied, price), one source. {} chains; by family: {}.\n", all.len(), fam.join(", "));
    if words.is_empty() && family.is_empty() && kind.is_empty() {
        out += "Give a query (e.g. \"united states inflation\", \"fed\", \"EURUSD\"), a family or a kind to list chains.\n";
        return ok_text(out);
    }
    hits.sort_by(|x, y| (s_(x, "subject"), s_(x, "indicator")).cmp(&(s_(y, "subject"), s_(y, "indicator"))));
    out += &format!("{} chain(s) match{}.\nkey | subject | indicator | kind | source | unit | freq | facts | revisions | first → last period\n", hits.len(),
        if hits.len() > max { format!(", the first {max} shown") } else { String::new() });
    for c in hits.iter().take(max) {
        let freq = s_(c, "freq");
        out += &format!("{} | {} | {} | {} | {} | {} | {freq} | {} | {} | {} → {}\n", s_(c, "key"), s_(c, "subject"), s_(c, "indicator"), s_(c, "kind"), s_(c, "source"),
            if s_(c, "unit").is_empty() { "—" } else { s_(c, "unit") }, c["count"].as_i64().unwrap_or(0), c["revisions"].as_i64().unwrap_or(0),
            period_text(c["first"].as_i64().unwrap_or(0), freq), period_text(c["last"].as_i64().unwrap_or(0), freq));
    }
    out += "Read a chain's facts with get_macro_facts(chain: <key>).\n";
    ok_text(out)
}

async fn macro_facts(a: Value, c: ToolCaller) -> ToolResult {
    let key = str_arg(&a, "chain");
    if key.is_empty() {
        return fail("error: give a chain key (find it with get_macro_chains)");
    }
    let cf = rpc("macrodata.facts", json!({ "key": key })).await.unwrap_or(Value::Null);
    let ch = &cf["chain"];
    if ch.is_null() || ch["id"].as_i64().unwrap_or(0) == 0 {
        return fail(format!("error: no chain \"{key}\" in Data › Macro data; find keys with get_macro_chains"));
    }
    let from = date_arg(&str_arg(&a, "from"), false);
    let to = date_arg(&str_arg(&a, "to"), true);
    let mut as_of = date_arg(&str_arg(&a, "as_of"), true);
    if from < 0 || to < 0 || as_of < 0 {
        return fail("error: dates look like 2024-03-01, 2024-03 or 2024");
    }
    // evaluation mode: as_of is the environment's moment (an earlier one may be asked, never a later one)
    let clock = as_of_for("get_macro_facts", &c);
    if clock > 0 {
        if as_of > clock * 1000 {
            return fail(after_clock(clock, &format!("as_of {}", str_arg(&a, "as_of"))));
        }
        if as_of <= 0 {
            as_of = clock * 1000;
        }
    }
    let with_rev = a.get("revisions").map(|v| v.as_bool().unwrap_or(true)).unwrap_or(true);
    let last = int_arg(&a, "last", 24, 1, 200) as usize;
    let freq = s_(ch, "freq").to_string();
    let kind = s_(ch, "kind");
    let forecast = kind == "forecast" || kind == "consensus" || kind == "implied";
    let facts = cf["facts"].as_array().cloned().unwrap_or_default();
    let by_id: std::collections::HashMap<i64, &Value> = facts.iter().map(|f| (f["id"].as_i64().unwrap_or(0), f)).collect();
    let slot = |f: &Value| format!("{}|{}", f["period"].as_i64().unwrap_or(0), f["target"].as_i64().unwrap_or(0));
    // as_of: what was known then — a fact counts from its publication time, else when Deepwater saw it, else an estimate
    let mut estimated = 0;
    let month_starts = facts.len() > 2 && facts.iter().all(|f| {
        let p = Utc.timestamp_millis_opt(f["period"].as_i64().unwrap_or(0)).single().unwrap_or_default();
        p.day() == 1 && p.format("%H:%M:%S").to_string() == "00:00:00"
    });
    let mut kept: Vec<&Value> = vec![];
    if as_of > 0 {
        let mut latest: std::collections::HashMap<String, (&Value, i64)> = std::collections::HashMap::new();
        for f in &facts {
            let (known, est) = known_at(f, &freq, month_starts);
            if known > as_of {
                continue;
            }
            if est {
                estimated += 1;
            }
            let k = slot(f);
            if latest.get(&k).map(|(_, kn)| *kn <= known).unwrap_or(true) {
                latest.insert(k, (f, known));
            }
        }
        for f in &facts {
            if latest.get(&slot(f)).map(|(x, _)| std::ptr::eq(*x, f)).unwrap_or(false) {
                kept.push(f);
            }
        }
    } else {
        kept = facts.iter().filter(|f| with_rev || f["revises"].as_i64().unwrap_or(0) == 0).collect();
        if !with_rev {
            // without revisions: the latest value of each period only
            let mut newest = std::collections::HashMap::new();
            for f in &kept {
                newest.insert(slot(f), *f);
            }
            kept.retain(|f| newest.get(&slot(f)).map(|x| std::ptr::eq(*x, *f)).unwrap_or(false));
        }
    }
    let mut shown: Vec<&Value> = kept.iter().copied().filter(|f| {
        let p = f["period"].as_i64().unwrap_or(0);
        !(from > 0 && p < from) && !(to > 0 && p > to)
    }).collect();
    let total = shown.len();
    if shown.len() > last {
        shown = shown[shown.len() - last..].to_vec();
    }
    let mut out = format!("Data › Macro data chain {}: {} · {} · {kind} · source {}{} · frequency {freq} · {}\n", s_(ch, "key"), s_(ch, "subject"), s_(ch, "indicator"), s_(ch, "source"),
        if s_(ch, "unit").is_empty() { String::new() } else { format!(" · unit {}", s_(ch, "unit")) },
        if clock > 0 { format!("{} periods known by then", kept.len()) } else { format!("{} facts, {} revisions", ch["count"].as_i64().unwrap_or(0), ch["revisions"].as_i64().unwrap_or(0)) });
    if clock > 0 {
        out = format!("EVALUATION MODE: as of {}.\n{out}", as_of_stamp(clock));
    }
    if !s_(ch, "targetChain").is_empty() {
        out += &format!("predicts the chain {}\n", s_(ch, "targetChain"));
    }
    if as_of > 0 {
        out += &format!("as of {} UTC: the latest value of each period known by then\n", stamp(as_of));
    }
    out += &format!("{} of {total} fact(s), oldest first.\nperiod | {}value | published | recorded by Deepwater | origin{}\n", shown.len(), if forecast { "target | " } else { "" },
        if with_rev && as_of <= 0 { " | revision of" } else { "" });
    for f in &shown {
        let mut line = format!("{} | ", period_text(f["period"].as_i64().unwrap_or(0), &freq));
        if forecast {
            let t = f["target"].as_i64().unwrap_or(0);
            line += &format!("{} | ", if t != 0 { period_text(t, if freq == "E" { "D" } else { &freq }) } else { "—".into() });
        }
        let v = super::f(&f["value"]);
        let text = s_(f, "text");
        let recorded = f["recorded"].as_i64().unwrap_or(0);
        line += &format!("{} | {} | {} | {}", if text.is_empty() { fact_num(v) } else { format!("{}{text}", if v.is_finite() { format!("{} ", fact_num(v)) } else { String::new() }) },
            stamp(f["at"].as_i64().unwrap_or(0)), if clock > 0 && recorded > clock * 1000 { "—".to_string() } else { stamp(recorded) }, s_(f, "origin"));
        let rev = f["revises"].as_i64().unwrap_or(0);
        if with_rev && as_of <= 0 && rev != 0 {
            line += &format!(" | revises {}", by_id.get(&rev).map(|o| fact_num(super::f(&o["value"]))).unwrap_or_else(|| "an earlier value".into()));
        }
        if !s_(f, "note").is_empty() {
            line += &format!(" ({})", s_(f, "note").chars().take(80).collect::<String>());
        }
        out += &(line + "\n");
    }
    out += "origin import = taken from the source's history when Deepwater first imported it (its value then, revisions included, recorded at the import); live = seen as it was published.";
    if estimated > 0 {
        out += &format!(" as_of: {estimated} imported fact(s) have no publication time, so they count from an estimate (end of the period plus a typical lag: same day for daily rates and prices, the month's end for monthly values dated on the 1st, 15 days for monthly, 45 for quarterly, 120 for annual figures), and their values are the source's latest (later revisions included).");
    }
    ok_text(out + "\n")
}

// ------------------------------------------------------------------------------------------------ the list
pub fn tools() -> Vec<ToolDef> {
    let sk = "read_data";
    vec![
        ToolDef::new("get_quotes", sk, "Live prices of instruments (forex, indices, commodities, stocks, crypto, bonds): price, change, day range. The tool for a current price; past candles are get_price_history.",
            schema(vec![("symbols", json!({ "type": "array", "items": { "type": "string" }, "description": "e.g. [\"EURUSD\", \"XAUUSD\", \"SPX\", \"BTCUSD\"]; empty = main markets" }))], &[]), quotes),
        ToolDef::new("get_price_history", sk, "Past prices (candles) of one instrument, any market. The tool for an instrument's price history; get_technical_data only covers the pairs Deepwater records, with indicators.",
            schema(vec![("symbol", sstr("e.g. EURUSD, XAUUSD, SPX")), ("interval", sstr("1h, 1d (default), 1wk or 1mo")), ("bars", sint("number of bars, default 30, max 120"))], &["symbol"]), history),
        ToolDef::new("get_economic_calendar", sk, "Economic calendar: scheduled releases and speeches with actual, forecast and previous values.",
            schema(vec![("days_ahead", sint("days after now, default 7")), ("days_back", sint("days before now, default 0")), ("currency", sstr("filter: one currency (USD) or several (EUR,USD)")), ("min_impact", sstr("low, medium or high"))], &[]), calendar),
        ToolDef::new("get_news", sk, "Latest market news stories (title, source, time, summary).",
            schema(vec![("query", sstr("optional word to filter, e.g. Fed, oil")), ("max", sint("default 10"))], &[]), news_feed),
        ToolDef::new("get_squawk", sk, "Live wire: breaking headlines, data releases and big market moves, newest first.", schema(vec![("max", sint("default 20"))], &[]), squawk),
        ToolDef::new("get_macro_data", sk, "Economy tab: the official macro series of a country as the Economy tab shows them now (policy rate, GDP, inflation, core inflation, unemployment, confidence, yields, retail sales, debt…). Without indicator: latest value of each; with one: its recent history. For a central bank's rate and meeting odds use get_central_banks. Not Data › Macro data's fact chains (revisions, forecasts, consensus): those are get_macro_chains and get_macro_facts.",
            schema(vec![("country", sstr("ISO code (US, GB, JP, EZ, DE…), currency (USD) or name")), ("indicator", sstr("optional: inflation, gdp, unemployment, policy rate, core, retail, confidence, yield…"))], &["country"]), macro_data),
        ToolDef::new("get_central_banks", sk, "Central banks: policy rate, next meeting, market odds of cut/hold/hike, implied path, recent decisions. The reference for a central bank's rate and odds (get_macro_data, get_data_checks and get_fundamental_scores also show the rate, for other purposes).",
            schema(vec![("bank", sstr("optional: FED, ECB, BOE, BOJ, SNB, RBA, RBNZ, BOC (or currency); empty = all"))], &[]), central_banks),
        ToolDef::new("get_data_checks", sk, "Data check: every key figure (policy rate, CPI, core CPI, unemployment, GDP, next-meeting odds and date of the 8 currencies) against the other sources that give it, with both values when they differ, and the sources that have stopped answering. Use it to check a figure from get_central_banks or get_macro_data, not to read one.",
            schema(vec![("currency", sstr("optional: one currency (USD); empty = all"))], &[]), data_checks),
        ToolDef::new("get_cot", sk, "CFTC Commitments of Traders: weekly net positions of each trader category in a futures market.",
            schema(vec![("market", sstr("e.g. EUR, USD, JPY, GOLD, OIL, ES, or an instrument like EURUSD")), ("weeks", sint("default 6"))], &["market"]), cot),
        ToolDef::new("get_retail_sentiment", sk, "Retail traders' long/short percentages per symbol (Myfxbook).", schema(vec![("symbol", sstr("optional, e.g. EURUSD"))], &[]), retail),
        ToolDef::new("get_risk_sentiment", sk, "Risk-on / risk-off index (0-100) and its seven components.", schema(vec![], &[]), risk),
        ToolDef::new("get_bank_forecasts", sk, "Banks' published forecasts by quarter for FX, commodities, rates.", schema(vec![("market", sstr("optional, e.g. EURUSD, XAUUSD, US10Y"))], &[]), bank_forecasts),
        ToolDef::new("get_bank_research", sk, "Latest research notes published by banks (title, type, summary).",
            schema(vec![("bank", sstr("optional bank id, e.g. ing")), ("max", sint("default 10"))], &[]), bank_research),
        ToolDef::new("get_market_hours", sk, "Which forex sessions (Sydney, Tokyo, London, New York) are open now and when they open or close.", schema(vec![], &[]), market_hours),
        ToolDef::new("get_technical_read", sk, "Technical read of an instrument: trend (EMA20/50), RSI, momentum, ATR volatility, structure.", schema(vec![("symbol", sstr("e.g. EURUSD"))], &["symbol"]), technical),
        ToolDef::new("get_liquidity_pools", sk, "Liquidity pools (equal highs / lows where stops sit) nearest to the price of an instrument.", schema(vec![("symbol", sstr("e.g. EURUSD"))], &["symbol"]), liquidity),
        ToolDef::new("get_seasonality", sk, "Average return per calendar month of an instrument over past years.",
            schema(vec![("symbol", sstr("e.g. XAUUSD")), ("years", sint("5 to 20, default 10"))], &["symbol"]), seasonal),
        ToolDef::new("get_fundamental_scores", sk, "Fundamental strength ranking of the major currencies (rates, inflation, growth, labour, activity, sentiment): scores to compare currencies; the figures themselves are get_macro_data and get_central_banks.", schema(vec![], &[]), fundamentals),
        ToolDef::new("get_macro_chains", sk, "Data › Macro data: find chains of economic facts (one indicator of one subject, one kind — actual, forecast, consensus, implied, price — one source) by words, family or kind; their size, revisions and period. For a price use get_quotes or get_price_history.",
            schema(vec![("query", sstr("words that must all match the key, subject, indicator or source, e.g. \"united states inflation\", \"fed\", \"EURUSD\"")),
                ("family", sstr("optional: rates, macro, calendar, prices, forecasts or positioning")), ("kind", sstr("optional: actual, forecast, consensus, implied or price")),
                ("max", sint("chains to list, default 30, max 100"))], &[]), macro_chains),
        ToolDef::new("get_macro_facts", sk, "Data › Macro data: the facts of one chain, oldest first, with when each was published and recorded, its origin, and the revisions (a revised value is a new fact, nothing overwritten). as_of gives what was known at a past date, for tests without hindsight.",
            schema(vec![("chain", sstr("chain key from get_macro_chains, e.g. rate:us or macro:us:inflation")), ("last", sint("newest facts to show, default 24, max 200")),
                ("from", sstr("optional: periods from this date, e.g. 2020-01")), ("to", sstr("optional: periods up to this date")),
                ("as_of", sstr("optional: only what was known at this UTC date (latest value of each period published, or recorded, by then)")),
                ("revisions", json!({ "type": "boolean", "description": "show each revision as its own row (default true); false = the latest value of each period" }))], &["chain"]), macro_facts),
        ToolDef::new("get_technical_coverage", sk, "Data › Technical data: which pairs Deepwater records (Binance spot crypto, Dukascopy forex majors; each pair with its own timeframes among 1m to 1W, from its first day), their period, holes, and each pair's indicator columns and how they are defined.", schema(vec![], &[]), market_coverage),
        ToolDef::new("get_technical_data", sk, "Data › Technical data: stored bars of one pair (crypto or forex) and timeframe (1m 5m 15m 1h 4h 1D 1W), with volume, taker-buy share and the indicators computed by Deepwater's Charts engine; the newest, or up to a past date. Other instruments' prices: get_price_history.",
            schema(vec![("market", sstr("a recorded pair, e.g. BINANCE:BTCUSDT (default), ETHUSDT, EURUSD (see get_technical_coverage)")), ("timeframe", sstr("1m, 5m, 15m, 1h (default), 4h, 1D or 1W, among the pair's")),
                ("bars", sint("how many bars, default 20, max 200 (fewer when many columns: the answer is capped)")),
                ("end", sstr("optional: last bar at or before this UTC date or time, e.g. 2024-03-01 or 2024-03-01 14:00; empty = the newest")),
                ("columns", json!({ "type": "array", "items": { "type": "string" }, "description": "indicator columns of that pair to show (see get_technical_coverage); empty = rsi14, macd_hist, bb_pb, bb_width, atr14, adx14, ema20, ema50, ema200, vwap when the pair has them, else its first ten" }))], &[]), market_bars),
        ToolDef::new("get_track_record", sk, "The user's own trading journal: statistics and last closed trades.", schema(vec![("trades", sint("number of last trades, default 15"))], &[]), track_record),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_times_and_dates() {
        assert_eq!(parse_time("2024-03-01 14:00"), Some(1709301600));
        assert_eq!(parse_time("2024-03-01"), Some(1709251200));
        assert_eq!(parse_time("2024-03-01T14:00:05"), Some(1709301605));
        assert_eq!(date_arg("2024", false), 1704067200000);
        assert_eq!(date_arg("2024-03", true), 1711929600000 - 1);
        assert_eq!(fact_num(4.2500), "4.25");
        assert_eq!(fact_num(1234.5), "1234.5");
        assert_eq!(period_text(1709251200000, "Q"), "2024-Q1");
        assert_eq!(period_text(1709251200000, "A"), "2024 (year)");
        assert_eq!(date_arg("2024 (year)", false), 1704067200000);
    }
    #[test]
    fn multibyte_dates_do_not_panic() {
        // a byte cut inside 年 or an en dash used to panic the tool
        assert_eq!(date_arg("2024年3月1日", false), 1704067200000);
        assert_eq!(date_arg("2024–03", false), 1704067200000);
        assert_eq!(date_arg("年年年年", false), -1);
        assert_eq!(date_arg("é", false), -1);
    }
    #[test]
    fn resolves_instruments() {
        assert_eq!(resolve("eur/usd").map(|i| i.symbol), Some("EURUSD"));
        assert_eq!(resolve("EUR USD").map(|i| i.symbol), Some("EURUSD"));
        assert!(resolve("nonsense-xyz").is_none());
    }
}
