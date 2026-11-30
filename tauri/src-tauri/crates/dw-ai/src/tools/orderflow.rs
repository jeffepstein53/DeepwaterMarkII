//! Skill "read_data", the order flow of Data › Technical data (the Qt app's src/ai/OrderFlowTools.cpp): an agent reads the
//! footprint of a bar and the book the way a trader reads them on a chart, not only as ML columns.
//!   get_footprint      per bar of 1m … 1D: volume, buyers / sellers, delta, CVD, POC, value area, diagonal imbalances and
//!                      stacks; with ladder, one bar level by level. From the stored history (Binance's daily archives) and,
//!                      for the bars after it, the live footprint kept in memory (the last 48 hours). Never a bar that is
//!                      not whole.
//!   get_order_book     with end (or in evaluation mode): the perpetual's stored book bands at a past time (depth_days).
//!                      The live book's bands need Charts' DepthStream, not ported to this version yet: said so.
//!   get_open_interest  the perpetual's open interest, long / short ratios and takers' ratio (metrics, 5-minute rows).
//! Figures come from the stored or live data only, computed here (the same definitions as the Charts footprint and the
//! ML columns); what is not covered is said, never filled in.
use super::*;
use crate::clock::{after_clock, as_of_for, as_of_stamp};
use dw_charts::core::flow::footprint::{analyze, FootprintParams, FootprintView, BUY_IMBALANCE, SELL_IMBALANCE};
use dw_charts::core::flow::trades::Side;
use dw_core::tools::{ToolCaller, ToolDef, ToolResult};
use dw_data::technicaldata::{self as td, footprint as fp, live::LiveFootprint, perp, spec};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};

fn price_dec(p: f64) -> usize {
    // decimals a price needs: two on BTC, more on a coin worth cents
    if p > 0.0 { (6 - p.log10().floor() as i32).clamp(2, 8) as usize } else { 2 }
}
fn floor_to(t: i64, step: i64) -> i64 {
    t.div_euclid(step) * step
}
fn ago(s: i64) -> String {
    if s < 90 {
        format!("{s} s")
    } else if s < 5400 {
        format!("{} min", s / 60)
    } else {
        format!("{:.1} h", s as f64 / 3600.0)
    }
}
fn hm(t: i64) -> String {
    utc_s(t, "%Y-%m-%d %H:%M")
}
fn time_arg(v: &str) -> Option<i64> {
    super::data::parse_time(v)
}

/// The pair asked for, among the recorded ones; Err(text) when not.
fn pair_arg(a: &Value) -> Result<String, String> {
    let st = td::store();
    let mut q: String = str_arg(a, "market").to_uppercase().replace(['/', '-'], "");
    if q.is_empty() {
        q = "BTCUSDT".into();
    }
    if q == "BTCUSD" || q == "BINANCE:BTCUSD" {
        q = "BTCUSDT".into();
    }
    let m = td::bars::stored_market(&q);
    let pairs = st.pairs();
    if m.is_empty() || !pairs.contains(&m) {
        return Err(format!("error: no recorded pair \"{}\". Recorded: {}", str_arg(a, "market"), if pairs.is_empty() { "none".to_string() } else { pairs.join(", ") }));
    }
    if !m.starts_with("BINANCE:") {
        return Err(format!("error: {m} is forex (Dukascopy): no order flow, only Binance pairs have it"));
    }
    Ok(m)
}
fn venue_arg(a: &Value, def: &str, both: bool) -> Result<String, String> {
    let mut v = str_arg(a, "venue").to_lowercase();
    if v.is_empty() {
        v = def.into();
    }
    if ["perpetual", "futures", "usdm", "usd-m"].contains(&v.as_str()) {
        v = "perp".into();
    }
    if v == "spot" || v == "perp" || (both && v == "both") {
        return Ok(v);
    }
    Err(format!("error: venue must be spot or perp{}", if both { " or both" } else { "" }))
}
fn venue_name(v: &str) -> &'static str {
    if v == "perp" { "USD-M perpetual" } else { "spot" }
}
const TFS: [(&str, i64); 7] = [("1m", 60), ("5m", 300), ("15m", 900), ("30m", 1800), ("1h", 3600), ("4h", 14400), ("1D", 86400)];
fn tf_arg(q: &str) -> i64 {
    if let Some(t) = TFS.iter().find(|t| t.0 == q) {
        return t.1;
    }
    TFS.iter().find(|t| t.0.eq_ignore_ascii_case(q) && q != "1M").map(|t| t.1).unwrap_or(0)
}

#[derive(Clone, Copy, PartialEq)]
enum From {
    None,
    Stored,
    Live,
}

/// The minutes of one pair's market: the stored days, then the live footprint for what they do not hold.
struct Minutes {
    pair: String,
    venue: String,
    days: BTreeSet<i64>,
    cache: HashMap<i64, Vec<fp::Minute>>,
    live: Option<LiveFootprint>,
}
impl Minutes {
    fn first_stored(&self) -> i64 {
        self.days.iter().next().copied().unwrap_or(0)
    }
    fn last_stored(&self) -> i64 {
        self.days.iter().next_back().copied().unwrap_or(0)
    }
    fn live_from(&self) -> i64 {
        self.live.as_ref().and_then(|l| l.covered.first()).map(|c| c.0).unwrap_or(0)
    }
    fn live_to(&self) -> i64 {
        self.live.as_ref().and_then(|l| l.covered.last()).map(|c| c.1).unwrap_or(0)
    }
    fn day_of(&mut self, day: i64) -> &Vec<fp::Minute> {
        if !self.cache.contains_key(&day) {
            if self.cache.len() > 3 {
                self.cache.clear();
            }
            let blob = td::store().footprint_data(&self.pair, &self.venue, day);
            self.cache.insert(day, fp::decode_day(&blob, day).unwrap_or_default());
        }
        &self.cache[&day]
    }
    /// The bar [from, to) (inside one UTC day) merged, or None when not whole.
    fn bar(&mut self, from: i64, to: i64, out: &mut fp::Minute) -> From {
        *out = fp::Minute::default();
        let day = floor_to(from, 86400);
        if self.days.contains(&day) {
            let ms = self.day_of(day).clone();
            for m in ms.iter().filter(|m| m.t >= from && m.t < to) {
                fp::merge(out, m);
            }
            return From::Stored;
        }
        if let Some(l) = &self.live {
            if l.covers(from, to) {
                for (_, m) in l.minutes.range(from..to) {
                    fp::merge(out, m);
                }
                return From::Live;
            }
        }
        From::None
    }
}

/// One bar, level by level: rows of a few basis-point levels, top (highest price) first.
fn ladder_of(bar: &fp::Minute, max_rows: i64) -> String {
    let s = fp::stats_of(bar);
    let c = fp::level_candle(bar);
    let span = c.high - c.low + 1;
    let group = ((span + max_rows - 1) / max_rows).max(1);
    let p = FootprintParams { group_ticks: group, ..Default::default() };
    let mut v = FootprintView::default();
    analyze(&c, &p, &mut v);
    let dec = price_dec(bar.close);
    let bp = (1.0001f64.powf(group as f64) - 1.0) * 1e4;
    let mut out = format!("ladder: {} rows of {group} level{} (≈{} bp, {} each), highest price first. sold = aggressive sells hitting the bid, bought = aggressive buys lifting the ask (base asset). marks: POC (most volume), VA (inside the 70 % value area), BUY IMB (bought ≥ 3 × sold one row below), SELL IMB (sold ≥ 3 × bought one row above), STACK (3+ imbalances of one side in a row), O / C (open / close row)\n",
        v.rows.len(), if group > 1 { "s" } else { "" }, num(bp, 1), num(bar.close * bp / 1e4, dec));
    out += "price from | price to | sold | bought | delta | volume | marks\n";
    let mut in_stack = vec![0i32; v.rows.len()];
    for st in &v.stacks {
        for r in st.from_row..=st.to_row {
            if let Some(x) = in_stack.get_mut(r as usize) {
                *x = if st.side == Side::Buy { 1 } else { -1 };
            }
        }
    }
    let (open_level, close_level) = (fp::level_of(bar.open) as i64, fp::level_of(bar.close) as i64);
    for r in (0..v.rows.len()).rev() {
        let row = &v.rows[r];
        let lo = fp::level_low(row.ticks as i32);
        let hi = fp::level_low((row.ticks + group) as i32);
        let mut marks = vec![];
        if r as i32 == v.poc {
            marks.push("POC");
        }
        if hi > s.va_low && lo <= s.va_high {
            marks.push("VA");
        }
        if row.flags & BUY_IMBALANCE != 0 {
            marks.push("BUY IMB");
        }
        if row.flags & SELL_IMBALANCE != 0 {
            marks.push("SELL IMB");
        }
        if in_stack[r] != 0 {
            marks.push(if in_stack[r] > 0 { "BUY STACK" } else { "SELL STACK" });
        }
        if open_level >= row.ticks && open_level < row.ticks + group {
            marks.push("O");
        }
        if close_level >= row.ticks && close_level < row.ticks + group {
            marks.push("C");
        }
        out += &format!("{} | {} | {} | {} | {} | {} | {}\n", num(lo, dec), num(hi, dec), num(row.bid, 3), num(row.ask, 3), signed(row.delta(), 3), num(row.volume(), 3), marks.join(" "));
    }
    out
}

async fn footprint_tool(a: Value, c: ToolCaller) -> ToolResult {
    let pair = match pair_arg(&a) {
        Ok(p) => p,
        Err(e) => return fail(e),
    };
    let venue = match venue_arg(&a, "spot", false) {
        Ok(v) => v,
        Err(e) => return fail(e),
    };
    let tf_name = if str_arg(&a, "timeframe").is_empty() { "15m".to_string() } else { str_arg(&a, "timeframe") };
    let tf = tf_arg(&tf_name);
    if tf == 0 {
        return fail("error: timeframe must be 1m, 5m, 15m, 30m, 1h, 4h or 1D");
    }
    let sp = spec::spec_from_json(&td::store().pair_spec(&pair));
    let as_of = as_of_for("get_footprint", &c); // evaluation mode: the bars closed by then, from the stored days
    let live = if as_of > 0 { None } else { td::live::live().footprint(&pair, &venue).await };
    let a2 = a.clone();
    tokio::task::spawn_blocking(move || footprint_text(&a2, pair, venue, tf_name, tf, sp, as_of, live)).await.unwrap_or_else(|e| fail(format!("error: {e}")))
}

#[allow(clippy::too_many_arguments)]
fn footprint_text(a: &Value, pair: String, venue: String, tf_name: String, tf: i64, sp: spec::PairSpec, as_of: i64, live: Option<LiveFootprint>) -> ToolResult {
    let mut days: BTreeSet<i64> = td::store().footprint_days(&pair, &venue).iter().map(|d| d.day).collect();
    if as_of > 0 {
        // the stored days begun by asOf only (no minute at or after it is read), no live memory (it is the present)
        days.retain(|d| *d < as_of);
    }
    let mut mins = Minutes { pair: pair.clone(), venue: venue.clone(), days, cache: HashMap::new(), live };
    let has_stored = !mins.days.is_empty();
    if !has_stored && mins.live.is_none() {
        return fail(format!("error: no footprint of {pair} {}: {}{}", venue_name(&venue),
            if sp.footprint.contains(&venue) { "its history is being collected, no day stored yet" } else { "not recorded (Data › Technical data, the pair's settings: Footprint)" },
            if sp.live_book { "" } else { "; the live footprint needs the pair's \"Live book\" setting on" }));
    }
    let want = int_arg(a, "bars", 12, 1, 48) as usize;
    let now = chrono::Utc::now().timestamp();
    // the newest bar: the one in progress when the live footprint reaches now, else the newest the sources hold; with end,
    // the one holding end (or older)
    let newest = (if has_stored { mins.last_stored() + 86400 } else { 0 }).max(mins.live_to());
    let mut last = if mins.live_to() >= floor_to(now, 60) - 120 { floor_to(now, tf) } else { floor_to(newest - 1, tf) };
    if as_of > 0 {
        last = last.min(floor_to(as_of, tf) - tf); // t + tf <= asOf: closed by then
    }
    let end_arg = str_arg(a, "end");
    if !end_arg.is_empty() {
        let Some(e) = time_arg(&end_arg) else { return fail("error: end must be a UTC date or time like 2026-11-18 or 2026-11-18 14:00") };
        if as_of > 0 && e > as_of {
            return fail(after_clock(as_of, &format!("end {end_arg}")));
        }
        last = floor_to(e, tf).min(last);
    }
    struct Row {
        t: i64,
        bar: fp::Minute,
        from: From,
        partial: bool,
        partial_to: i64,
    }
    let row_at = |mins: &mut Minutes, t: i64| -> Row {
        let mut r = Row { t, bar: fp::Minute::default(), from: From::None, partial: false, partial_to: 0 };
        r.from = mins.bar(t, t + tf, &mut r.bar);
        if r.from == From::None && t + tf > now && mins.live.is_some() {
            // the bar in progress: its whole minutes so far
            let to = floor_to(now, 60).min(mins.live_to());
            if to > t && mins.live.as_ref().map(|l| l.covers(t, to)).unwrap_or(false) {
                r.from = mins.bar(t, to, &mut r.bar);
                r.partial = true;
                r.partial_to = to;
            }
        }
        r
    };
    let mut rows: Vec<Row> = vec![];
    let mut t = last;
    while rows.len() < want && t > last - (want as i64 + 60) * tf {
        let r = row_at(&mut mins, t);
        t -= tf;
        if r.from == From::None && rows.is_empty() {
            continue; // up to the newest covered bar
        }
        rows.push(r);
    }
    rows.reverse();
    while rows.first().map(|r| r.from == From::None).unwrap_or(false) {
        rows.remove(0);
    }
    let stored_line = if has_stored {
        format!("{} to {} (Binance's daily archives, a day published the next day)", utc_s(mins.first_stored(), "%Y-%m-%d"),
            if as_of > 0 { hm((mins.last_stored() + 86399).min(as_of - 1)) } else { utc_s(mins.last_stored() + 86399, "%Y-%m-%d") })
    } else {
        "none".into()
    };
    let live_line = if as_of > 0 { "off in evaluation mode".to_string() } else if mins.live.is_some() && mins.live_to() != 0 {
        format!("{} to {}", hm(mins.live_from()), hm(mins.live_to()))
    } else if sp.live_book { "starting (trades loading)".into() } else { "off (the pair's \"Live book\" setting)".into() };
    let mut out = format!("{pair} {} footprint, {tf_name} bars (Binance aggregate trades on 1 basis-point price levels; computed by Deepwater), oldest first, times UTC (bar open), volumes in base asset.\nsources: stored history {stored_line}; live (memory) {live_line}\n", venue_name(&venue));
    if as_of > 0 {
        out = format!("EVALUATION MODE: as of {} (the bars closed by then).\n{out}", as_of_stamp(as_of));
    }
    if rows.is_empty() {
        return ok_text(out + &format!("no bar covered up to {} (outside both sources)\n", hm(last)));
    }
    out += "time | open | high | low | close | volume | buy % | delta | CVD | POC | value area | imbalances buy/sell | stacks buy/sell | source\n";
    let mut cvd = 0.0;
    let mut uncovered = 0;
    for r in &rows {
        if r.from == From::None {
            out += &format!("{} | not covered (no stored day, not in the live memory)\n", hm(r.t));
            uncovered += 1;
            continue;
        }
        let b = &r.bar;
        if b.trades == 0 {
            out += &format!("{} | no trade\n", hm(r.t));
            continue;
        }
        let s = fp::stats_of(b);
        cvd += b.delta();
        let d = price_dec(b.close);
        out += &format!("{} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {}–{} | {}/{} | {}/{} | {}{}\n", hm(r.t), num(b.open, d), num(b.high, d), num(b.low, d), num(b.close, d),
            num(b.volume(), 3), num(b.buy / b.volume() * 100.0, 1), signed(b.delta(), 3), signed(cvd, 3), num(s.poc, d), num(s.va_low, d), num(s.va_high, d),
            s.buy_imbalances, s.sell_imbalances, s.buy_stacks, s.sell_stacks, if r.from == From::Stored { "stored" } else { "live" },
            if r.partial { format!(" (in progress, minutes up to {})", utc_s(r.partial_to, "%H:%M")) } else { String::new() });
    }
    out += "CVD: cumulative delta from the first bar shown. POC and value area: levels' middle prices. Imbalances: diagonal, ratio 3, on 1 bp levels (as the Charts footprint and the ML columns).\n";
    if uncovered > 0 {
        out += &format!("{uncovered} bar(s) not covered: left out, never estimated.\n");
    }
    if rows.len() < want {
        let stored_to = if has_stored { if as_of > 0 { (mins.last_stored() + 86400).min(as_of) } else { mins.last_stored() + 86400 } } else { 0 };
        out += &format!("only {} of the {want} bars asked: older ones are not covered without a hole", rows.len());
        if mins.live_from() > stored_to && rows[0].t <= mins.live_from() + tf {
            out += &format!(" (the stored history ends {}, Binance publishes a day's archive the next day; the live memory starts {}, from the trades loaded since Deepwater started)", hm(stored_to), hm(mins.live_from()));
        }
        out += "; an older end reads the stored days.\n";
    }
    // ladder of one bar
    let lad = str_arg(a, "ladder");
    if !lad.is_empty() {
        let mut extra: Option<Row> = None;
        let pick: Option<usize>;
        if lad.eq_ignore_ascii_case("last") {
            pick = rows.iter().rposition(|r| r.from != From::None && r.bar.trades > 0);
        } else if let Some(t) = time_arg(&lad) {
            let bt = floor_to(t, tf);
            if as_of > 0 && bt + tf > as_of {
                return fail(after_clock(as_of, &format!("the ladder's bar {lad} closes")));
            }
            pick = rows.iter().position(|r| r.t == bt);
            if pick.is_none() {
                let e = row_at(&mut mins, bt);
                if e.from != From::None {
                    extra = Some(e);
                }
            }
        } else {
            return fail("error: ladder must be \"last\" or a bar's UTC open time like 2026-11-18 14:00");
        }
        let chosen = pick.map(|i| &rows[i]).or(extra.as_ref());
        match chosen {
            Some(r) if r.bar.trades > 0 => {
                out += &format!("\n{tf_name} bar {}{} {}", hm(r.t), if r.partial { " (in progress)" } else { "" }, ladder_of(&r.bar, int_arg(a, "rows", 30, 5, 60)));
            }
            _ => out += "\nladder: that bar is not covered\n",
        }
    }
    ok_text(out)
}

// ------------------------------------------------------------------------------------------------ order book
type Bands = [f32; perp::BANDS]; // −5 … −0.2, +0.2 … +5
#[derive(Clone, Copy)]
#[derive(Default)]
struct BandsAt {
    t: i64,
    depth: Bands,
    mid: f64,
    best_bid: f64,
    best_ask: f64,
    cover_bid: f32,
    cover_ask: f32,
}
impl BandsAt {
    fn live(b: &dw_charts::core::flow::bands::BookBands) -> Self {
        BandsAt { t: b.time_ms / 1000, depth: b.depth, mid: b.mid, best_bid: b.best_bid, best_ask: b.best_ask, cover_bid: b.cover_bid, cover_ask: b.cover_ask }
    }
}
fn share(b: &Bands, ask_band: usize) -> f64 {
    // bids' share out to ±p, %
    let (bid, ask) = (b[11 - ask_band] as f64, b[ask_band] as f64);
    if bid.is_finite() && ask.is_finite() && bid + ask > 0.0 { bid / (bid + ask) * 100.0 } else { f64::NAN }
}
fn bands_table(now: &BandsAt, live: bool) -> String {
    let mut out = format!("band | bids (base) | asks (base) | bids' share %{}\n", if live { " | note" } else { "" });
    let pc = perp::band_percents();
    for k in 6..12 {
        let p = pc[k];
        let note = if live && ((now.cover_bid > 0.0 && p > now.cover_bid as f64 + 1e-9) || (now.cover_ask > 0.0 && p > now.cover_ask as f64 + 1e-9)) {
            format!(" | partial: beyond what the book snapshot reached (bids ±{} %, asks ±{} %), may be short", num(now.cover_bid as f64, 2), num(now.cover_ask as f64, 2))
        } else if live {
            " | ".into()
        } else {
            String::new()
        };
        out += &format!("±{} % | {} | {} | {}{note}\n", num(p, if p < 1.0 { 1 } else { 0 }), num(now.depth[11 - k] as f64, 2), num(now.depth[k] as f64, 2), num(share(&now.depth, k), 1));
    }
    out
}
fn changes_table(now: &BandsAt, at: impl Fn(i64) -> Option<BandsAt>) -> String {
    let mut out = "since | bids −1 % change | asks +1 % change | bids' share ±1 % then → now | mid change\n".to_string();
    for s in [60i64, 300, 900, 3600] {
        let Some(then) = at(now.t - s).filter(|x| now.t - s - x.t <= 60.max(s / 5)) else {
            out += &format!("{} | not covered\n", ago(s));
            continue;
        };
        let chg = |x: f64, y: f64| if x.is_finite() && y.is_finite() && y > 0.0 { format!("{} %", signed((x / y - 1.0) * 100.0, 1)) } else { "n/a".into() };
        let mid = if then.mid > 0.0 && now.mid > 0.0 { format!("{} %", signed((now.mid / then.mid - 1.0) * 100.0, 3)) } else { "n/a".into() };
        out += &format!("{} | {} | {} | {} → {} | {mid}\n", ago(s), chg(now.depth[4] as f64, then.depth[4] as f64), chg(now.depth[7] as f64, then.depth[7] as f64),
            num(share(&then.depth, 7), 1), num(share(&now.depth, 7), 1));
    }
    out
}
/// The Qt wallsOf text, from Charts' depth::walls (the newest heatmap column and how long each row stood).
fn walls_text(symbol: &str) -> String {
    let w = dw_charts::data::depth::walls(symbol);
    if !w["ok"].as_bool().unwrap_or(false) {
        return format!("walls: {}\n", w["error"].as_str().unwrap_or("not available"));
    }
    let mid = w["mid"].as_f64().unwrap_or(0.0);
    let dec = price_dec(mid);
    let mut out = format!("largest resting orders within the heatmap's window (±0.5 % around the price), rows of {}, in base asset; stood = share of the last {} where that row held at least half of it\n",
        num(w["rowPrice"].as_f64().unwrap_or(f64::NAN), dec), ago(w["spanS"].as_i64().unwrap_or(0)));
    out += "side | price | distance % | quantity | stood %\n";
    for r in w["walls"].as_array().into_iter().flatten() {
        let f = |k: &str| r[k].as_f64().unwrap_or(f64::NAN);
        out += &format!("{} | {} | {} | {} | {}\n", r["side"].as_str().unwrap_or(""), num(f("price"), dec), signed(f("distancePct"), 3), num(f("qty"), 3), num(f("stoodPct"), 0));
    }
    out
}

async fn order_book_tool(a: Value, c: ToolCaller) -> ToolResult {
    let pair = match pair_arg(&a) {
        Ok(p) => p,
        Err(e) => return fail(e),
    };
    if let Err(e) = venue_arg(&a, "both", true) {
        return fail(e);
    }
    let sp = spec::spec_from_json(&td::store().pair_spec(&pair));
    let mut end_arg = str_arg(&a, "end");
    // evaluation mode: the stored snapshot at that moment (or an earlier end); the live book is the present
    let as_of = as_of_for("get_order_book", &c);
    if as_of > 0 && end_arg.is_empty() {
        end_arg = utc_s(as_of, "%Y-%m-%d %H:%M:%S");
    }
    if end_arg.is_empty() {
        // the Qt app's first answer when the live book is not kept (the pair's setting off, or the collection not started)
        if !sp.live_book || !td::live::live().started() {
            return fail(format!("error: the live book of {pair} is not kept: {}. A past time (end) reads the perpetual's stored snapshots.",
                if sp.live_book { "the collection has not started yet (it starts 20 s after launch)" }
                else { "turn on \"Live book (memory)\" in the pair's settings, Data › Technical data" }));
        }
        // the live book: Charts' depth stream of each kept market (Qt LiveBook::stream → DepthStream bands / live / status)
        let venue = venue_arg(&a, "both", true).unwrap_or_else(|_| "both".into());
        let now = chrono::Utc::now().timestamp();
        let mut out = format!("{pair} live order book (Binance, kept in memory by Deepwater, never stored), now {} UTC; depth cumulative from the mid price, base asset\n",
            utc_s(now, "%Y-%m-%d %H:%M:%S"));
        let venues: Vec<&str> = if venue == "both" { vec!["spot", "perp"] } else { vec![venue.as_str()] };
        for v in venues {
            out += &format!("\n== {}\n", venue_name(v));
            let Some(sym) = td::live::live().book_symbol(&pair, v) else {
                out += "not kept\n";
                continue;
            };
            let st = dw_charts::data::depth::book_status(&sym);
            let d = dw_charts::data::depth::bands_since(&sym, 0, 1, 0).unwrap_or_default();
            if !st["kept"].as_bool().unwrap_or(false) || !st["ready"].as_bool().unwrap_or(false) || !st["synced"].as_bool().unwrap_or(false) || d.is_empty() {
                let e = st["error"].as_str().unwrap_or("");
                out += &format!("not synced yet{}\n", if e.is_empty() { String::new() } else { format!(" ({e})") });
                continue;
            }
            let b = BandsAt::live(d.last().unwrap());
            let dec = price_dec(b.mid);
            out += &format!("best bid {} | best ask {} | spread {} ({} bp) | as of {} ago | memory holds {} of bands\n",
                num(b.best_bid, dec), num(b.best_ask, dec), num(b.best_ask - b.best_bid, dec), num((b.best_ask - b.best_bid) / b.mid * 1e4, 3),
                ago((now - b.t).max(0)), ago((d.last().unwrap().time_ms - d[0].time_ms) / 1000));
            out += &bands_table(&b, true);
            out += &changes_table(&b, |t| {
                let k = d.partition_point(|x| x.time_ms <= t * 1000);
                (k > 0 && d[k - 1].ok()).then(|| BandsAt::live(&d[k - 1]))
            });
            out += &walls_text(&sym);
        }
        return ok_text(out);
    }
    let Some(e) = time_arg(&end_arg) else { return fail("error: end must be a UTC date or time like 2026-11-18 14:00") };
    if as_of > 0 && e > as_of {
        return fail(after_clock(as_of, &format!("end {end_arg}")));
    }
    tokio::task::spawn_blocking(move || {
        let st = td::store();
        let stored: BTreeSet<i64> = st.archive_days(&pair, "depth").iter().map(|d| d.day).collect();
        let mut days: HashMap<i64, Vec<perp::DepthSample>> = HashMap::new();
        let mut at = |t: i64| -> Option<BandsAt> {
            for day in [floor_to(t, 86400), floor_to(t, 86400) - 86400] {
                if !stored.contains(&day) {
                    continue;
                }
                let v = days.entry(day).or_insert_with(|| perp::decode_depth(&st.depth_data(&pair, day), day).unwrap_or_default());
                let p = v.partition_point(|s| s.t <= t);
                if p > 0 {
                    return Some(BandsAt { t: v[p - 1].t, depth: v[p - 1].depth, ..Default::default() });
                }
            }
            None
        };
        let b = at(e);
        let Some(b) = b.filter(|b| e - b.t <= 300) else {
            return fail(format!("error: no stored book snapshot of the {pair} perpetual within 5 minutes before {}{}", hm(e),
                if sp.depth { " (stored days: Data › Technical data, Order flow › Depth)" } else { " (book depth is not recorded for this pair)" }));
        };
        let mut out = format!("{pair} USD-M perpetual order book at {} UTC (Binance's bookDepth archive, a snapshot about every 30 s; cumulative depth from the mid price; the spot book is never stored)\n{}",
            utc_s(b.t, "%Y-%m-%d %H:%M:%S"), bands_table(&b, false));
        if as_of > 0 {
            out = format!("EVALUATION MODE: as of {} (the live book is off; the perpetual's stored snapshots).\n{out}", as_of_stamp(as_of));
        }
        let mut ch = "since | bids −1 % change | asks +1 % change | bids' share ±1 % then → now\n".to_string();
        for s in [300, 900, 3600] {
            let then = at(b.t - s).filter(|x| b.t - s - x.t <= 300);
            let Some(then) = then else {
                ch += &format!("{} | not covered\n", ago(s));
                continue;
            };
            let chg = |x: f64, y: f64| if x.is_finite() && y.is_finite() && y > 0.0 { format!("{} %", signed((x / y - 1.0) * 100.0, 1)) } else { "n/a".into() };
            ch += &format!("{} | {} | {} | {} → {}\n", ago(s), chg(b.depth[4] as f64, then.depth[4] as f64), chg(b.depth[7] as f64, then.depth[7] as f64), num(share(&then.depth, 7), 1), num(share(&b.depth, 7), 1));
        }
        ok_text(out + &ch)
    })
    .await
    .unwrap_or_else(|e| fail(format!("error: {e}")))
}

// ------------------------------------------------------------------------------------------------ open interest
async fn open_interest_tool(a: Value, c: ToolCaller) -> ToolResult {
    let pair = match pair_arg(&a) {
        Ok(p) => p,
        Err(e) => return fail(e),
    };
    let as_of = as_of_for("get_open_interest", &c); // evaluation mode: the rows up to that moment
    tokio::task::spawn_blocking(move || {
        let st = td::store();
        let days: Vec<i64> = st.archive_days(&pair, "oi").iter().map(|d| d.day).collect();
        if days.is_empty() {
            return fail(format!("error: no open interest of {pair} stored{}", if spec::spec_from_json(&st.pair_spec(&pair)).open_interest { " yet (being collected)" } else { " (not recorded: the pair's settings, Open interest)" }));
        }
        let step_name = if str_arg(&a, "step").is_empty() { "1h".to_string() } else { str_arg(&a, "step") };
        let step = tf_arg(&step_name);
        if step == 0 {
            return fail("error: step must be 5m, 15m, 30m, 1h, 4h or 1D");
        }
        if step < 300 {
            return fail("error: open interest rows are 5 minutes apart: step 5m or more");
        }
        let want = int_arg(&a, "rows", 24, 1, 96) as usize;
        let mut end = days.last().unwrap() + 86400;
        if as_of > 0 {
            end = end.min(as_of); // rows before the moment (a row at it is the next day's archive's first)
        }
        let e = str_arg(&a, "end");
        if !e.is_empty() {
            let Some(t) = time_arg(&e) else { return fail("error: end must be a UTC date or time like 2026-11-18 14:00") };
            if as_of > 0 && t > as_of {
                return fail(after_clock(as_of, &format!("end {e}")));
            }
            end = end.min(if as_of > 0 { (t + 1).min(as_of) } else { t + 1 });
        }
        let from = end - (want as i64 + 1) * step - 600;
        let rows = st.open_interest(&pair, from, end);
        if rows.is_empty() {
            return fail(format!("error: no open interest row of {pair} before {}", hm(end)));
        }
        // one row per step: the last row at or before each step's end
        let mut pick: Vec<&perp::OiRow> = vec![];
        let mut t = floor_to(rows.last().unwrap().t, step);
        while pick.len() < want + 1 && t >= rows[0].t {
            let p = rows.partition_point(|r| r.t <= t);
            if p == 0 {
                break;
            }
            let r = &rows[p - 1];
            t -= step;
            if t + step - r.t > 600 {
                continue;
            }
            pick.push(r);
        }
        pick.reverse();
        let mut stored_to = *days.last().unwrap(); // evaluation mode: the last day begun before the moment
        if as_of > 0 {
            stored_to = days[0];
            for d in &days {
                if *d < as_of {
                    stored_to = *d;
                }
            }
        }
        let mut out = format!("{}{pair} USD-M perpetual positioning (Binance's metrics archive, 5-minute rows, a day published the next day; stored {} to {}), one row per {step_name}, oldest first, UTC\ntime | open interest (base) | value (USD) | change % | top traders long/short (positions) | top traders long/short (accounts) | all accounts long/short | takers buy/sell volume\n",
            if as_of > 0 { format!("EVALUATION MODE: as of {}.\n", as_of_stamp(as_of)) } else { String::new() }, utc_s(days[0], "%Y-%m-%d"), utc_s(stored_to, "%Y-%m-%d"));
        for i in 1..pick.len() {
            let (r, p) = (pick[i], pick[i - 1]);
            out += &format!("{} | {} | {} M | {} | {} | {} | {} | {}\n", hm(r.t), num(r.oi, 1), num(r.oi_value / 1e6, 1),
                if p.oi > 0.0 { signed((r.oi / p.oi - 1.0) * 100.0, 2) } else { "n/a".into() }, num(r.top_positions, 3), num(r.top_accounts, 3), num(r.accounts, 3), num(r.taker_ratio, 3));
        }
        out += "A ratio above 1: more longs (or more taker buys). n/a: Binance left it empty that day.\n";
        ok_text(out)
    })
    .await
    .unwrap_or_else(|e| fail(format!("error: {e}")))
}

pub fn tools() -> Vec<ToolDef> {
    let sk = "read_data";
    vec![
        ToolDef::new("get_footprint", sk, "Data › Technical data: the footprint of a Binance pair's bars (spot or USD-M perpetual), 1m to 1D: volume, aggressive buyers / sellers, delta, CVD, point of control, value area, diagonal imbalances and stacks; with ladder, one bar level by level (sold × bought per price, POC, imbalances, stacked zones), as a trader reads a footprint chart. Stored history up to yesterday, then the live trades kept in memory (the last 48 h).",
            schema(vec![("market", sstr("a recorded Binance pair, e.g. BINANCE:BTCUSDT (default), ETHUSDT")), ("venue", sstr("spot (default) or perp (the USD-M perpetual)")),
                ("timeframe", sstr("1m, 5m, 15m (default), 30m, 1h, 4h or 1D")), ("bars", sint("how many bars, default 12, max 48")),
                ("end", sstr("optional: the newest bar is the one holding this UTC time, e.g. 2026-11-18 14:00; empty = now (the bar in progress included when live)")),
                ("ladder", sstr("optional: \"last\" or a bar's UTC open time: that bar level by level")), ("rows", sint("ladder rows, default 30, max 60 (levels grouped to fit)"))], &[]),
            footprint_tool),
        ToolDef::new("get_order_book", sk, "Data › Technical data: the live order book of a Binance pair (spot and USD-M perpetual, kept in memory): best bid / ask, spread, depth out to ±0.2 … ±5 %, how bids and asks moved over 1 min … 1 h, the largest resting orders near the price and how long they stood. With end: the perpetual's stored book at a past time.",
            schema(vec![("market", sstr("a recorded Binance pair, e.g. BINANCE:BTCUSDT (default)")), ("venue", sstr("spot, perp or both (default)")),
                ("end", sstr("optional: a past UTC time, e.g. 2026-11-18 14:00 (the perpetual's stored snapshots); empty = live now"))], &[]),
            order_book_tool),
        ToolDef::new("get_open_interest", sk, "Data › Technical data: a Binance pair's USD-M perpetual open interest and its change, top traders' and all accounts' long/short ratios, takers' buy/sell ratio (Binance's 5-minute metrics, stored up to yesterday).",
            schema(vec![("market", sstr("a recorded Binance pair, e.g. BINANCE:BTCUSDT (default)")), ("step", sstr("5m, 15m, 30m, 1h (default), 4h or 1D between rows")),
                ("rows", sint("how many rows, default 24, max 96")), ("end", sstr("optional: last row at or before this UTC time; empty = the newest stored"))], &[]),
            open_interest_tool),
    ]
}

#[allow(dead_code)]
fn _unused() -> Value {
    json!({})
}
