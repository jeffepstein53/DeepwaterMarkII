//! Port of quant-terminal public/lib/indicators.js (MIT, Copyright (c) 2026 Lewis Jackson) through the Qt port
//! src/charts/core/IndicatorsDefs.cpp: the registry (INDICATORS). Same order, ids, names, groups, inputs, outputs and
//! result keys as the JS, then Deepwater's order-flow additions (heatmap, liqmap, smcliq, bigtrades).
//! Names and labels are the English source strings (translation context "charts").
use super::*;
use serde_json::json;

// ---------- param readers ----------
fn d(p: &Params, k: &str) -> f64 {
    num(p, k, NAN)
}
/// A length as the JS formulas use p[k]: null and "" count as 0, text that isn't a number ("abc") as NaN, which gives
/// K_NAN_LENGTH (the JS windows never fill: NaN results).
fn i(p: &Params, k: &str) -> i64 {
    match p.get(k) {
        Some(Value::Null) => 0,
        Some(Value::String(s)) if s.trim().is_empty() => 0,
        _ => length_of(num(p, k, NAN)),
    }
}
fn s(p: &Params, k: &str) -> String {
    str_of(p, k, "")
}

// ---------- builders ----------
fn inp(key: &str, label: &str, kind: &str, def: Value, min: f64, options: &[&str]) -> Input {
    Input {
        key: key.into(),
        label: label.into(),
        kind: kind.into(),
        def,
        min,
        max: NAN,
        step: NAN,
        options: options.iter().map(|s| s.to_string()).collect(),
    }
}
fn sel(key: &str, label: &str, def: &str, options: &[&str]) -> Input {
    inp(key, label, "select", json!(def), NAN, options)
}
fn src() -> Input {
    inp("source", "Source", "source", json!("close"), NAN, &[])
}
fn src_default(d: &str) -> Input {
    let mut i = src();
    i.def = json!(d);
    i
}
fn len(d: i64) -> Input {
    inp("length", "Length", "int", json!(d), 1.0, &[])
}
fn len_l(d: i64, label: &str) -> Input {
    inp("length", label, "int", json!(d), 1.0, &[])
}
fn int_in(key: &str, label: &str, d: i64) -> Input {
    inp(key, label, "int", json!(d), NAN, &[])
}
fn float_in(key: &str, label: &str, d: f64) -> Input {
    inp(key, label, "float", jnum(d), NAN, &[])
}
pub fn line(key: &str, label: &str, color: &str, line_width: i32) -> Output {
    Output { key: key.into(), label: label.into(), kind: "line".into(), color: color.into(), line_width, ..Default::default() }
}
fn line_x(key: &str, label: &str, color: &str, line_width: i32, extra: Value) -> Output {
    let mut o = line(key, label, color, line_width);
    o.extra = extra.as_object().cloned().unwrap_or_default();
    o
}
fn hist(key: &str, label: &str, color: &str) -> Output {
    let mut o = line(key, label, color, 0);
    o.kind = "histogram".into();
    o
}
/// An output that reads later bars (with the params for which `when` is true): drawn, never used by a rule (audit D12).
fn draw_only(mut o: Output, when: impl Fn(&Params) -> bool + Send + Sync + 'static) -> Output {
    o.reads_ahead = Some(Arc::new(when));
    o
}
fn themed(key: &str, label: &str, theme_color: &str) -> Output {
    Output { key: key.into(), label: label.into(), kind: "line".into(), extra: json!({ "themeColor": theme_color }).as_object().cloned().unwrap(), ..Default::default() }
}
fn calc<F>(f: F) -> Option<CalcFn>
where
    F: Fn(&[Bar], &Params) -> anyhow::Result<IndResult> + Send + Sync + 'static,
{
    Some(Arc::new(f))
}
#[allow(clippy::too_many_arguments)]
fn def(id: &str, name: &str, group: &str, overlay: bool, inputs: Vec<Input>, outputs: Vec<Output>, c: Option<CalcFn>, levels: &[f64], extra: Value) -> Def {
    Def {
        id: id.into(),
        name: name.into(),
        group: group.into(),
        overlay,
        inputs,
        outputs,
        levels: levels.to_vec(),
        extra: extra.as_object().cloned().unwrap_or_default(),
        calc: c,
        custom: false,
        file: String::new(),
    }
}
fn one(k: &str, s: Series) -> anyhow::Result<IndResult> {
    Ok(IndResult::one(k, s))
}

const MA_COLORS: &str = "#2962ff";
const MA: &str = "Moving averages";
const VOLA: &str = "Volatility";
const MOM: &str = "Momentum";
const TREND: &str = "Trend";
const VOL: &str = "Volume";
const FLOW: &str = "Order flow";

/// Guppy: six fast EMAs in shades of cyan, six slow ones in shades of red.
const GUPPY: [(i64, &str); 12] = [
    (3, "#80deea"),
    (5, "#4dd0e1"),
    (8, "#26c6da"),
    (10, "#00bcd4"),
    (12, "#00acc1"),
    (15, "#0097a7"),
    (30, "#ef9a9a"),
    (35, "#e57373"),
    (40, "#ef5350"),
    (45, "#e53935"),
    (50, "#d32f2f"),
    (60, "#b71c1c"),
];

type MaFn = fn(&[f64], i64, &Params, &[Bar]) -> Series;
fn ma_def(id: &str, name: &str, f: MaFn, extra_inputs: Vec<Input>) -> Def {
    let mut inputs = vec![len(if id == "ema" { 9 } else { 20 }), src()];
    inputs.extend(extra_inputs);
    def(
        id,
        name,
        MA,
        true,
        inputs,
        vec![line("value", name, MA_COLORS, 0)],
        calc(move |bars, p| one("value", f(&source(bars, &s(p, "source")), i(p, "length"), p, bars))),
        &[],
        Value::Null,
    )
}

fn band_colors(value: &[f64], up: &str, down: &str) -> Vec<String> {
    value.iter().map(|&v| if v >= 0.0 { up } else { down }.to_string()).collect()
}

/// Each bar shows the high and low of the whole period before the one it's in.
fn pdhl_calc(bars: &[Bar], p: &Params) -> anyhow::Result<IndResult> {
    let n = bars.len();
    let (mut high, mut low) = (nans(n), nans(n));
    let mut breaks = vec![false; n];
    let mut key: Option<String> = None;
    let mut cur: Option<(f64, f64)> = None;
    let mut prev: Option<(f64, f64)> = None;
    let period = s(p, "period");
    let session = current_session();
    for idx in 0..n {
        let b = &bars[idx];
        let k = period_key_in(b.time, &period, session.as_ref());
        if key.as_deref() != Some(k.as_str()) {
            prev = cur;
            cur = Some((b.high, b.low));
            key = Some(k);
            breaks[idx] = true;
        } else if let Some(c) = cur.as_mut() {
            c.0 = js_max(&[c.0, b.high]);
            c.1 = js_min(&[c.1, b.low]);
        }
        if let Some((h, l)) = prev {
            high[idx] = h;
            low[idx] = l;
        }
    }
    let mut r = IndResult::default();
    r.put("high", high);
    r.put("low", low);
    r.put_breaks(breaks);
    Ok(r)
}

/// Rate of change (%) over r bars.
fn roc_of(c: &[f64], r: i64) -> Series {
    mapi(c.len(), |k| if k as i64 >= r { (100.0 * (c[k] - at(c, k as i64 - r))) / at(c, k as i64 - r) } else { NAN })
}

/// A session-anchored running average (vwap / twap): resets on each new periodKey.
fn session_breaks(bars: &[Bar], anchor: &str) -> (Vec<bool>, Vec<bool>) {
    // (new session at i, break flag at i)
    let mut fresh = vec![false; bars.len()];
    let mut breaks = vec![false; bars.len()];
    let mut key: Option<String> = None;
    let mut start = 0usize;
    let session = current_session();
    for idx in 0..bars.len() {
        let k = period_key_in(bars[idx].time, anchor, session.as_ref());
        if key.as_deref() != Some(k.as_str()) {
            breaks[idx] = key.is_some() && idx - start > 1; // new session: don't join it to yesterday's line
            key = Some(k);
            start = idx;
            fresh[idx] = true;
        }
    }
    (fresh, breaks)
}

pub fn builtins() -> Vec<Def> {
    let mut l: Vec<Def> = vec![];
    l.push(ma_def("sma", "Moving Average (SMA)", |s, n, _, _| sma(s, n), vec![]));
    l.push(ma_def("ema", "Exponential Moving Average (EMA)", |s, n, _, _| ema(s, n), vec![]));
    l.push(ma_def("wma", "Weighted Moving Average (WMA)", |s, n, _, _| wma(s, n), vec![]));
    l.push(ma_def("vwma", "Volume Weighted Moving Average (VWMA)", |s, n, _, bars| vwma(s, &source(bars, "volume"), n), vec![]));
    l.push(ma_def("hma", "Hull Moving Average (HMA)", |s, n, _, _| hma(s, n), vec![]));
    l.push(ma_def("dema", "Double EMA (DEMA)", |s, n, _, _| dema(s, n), vec![]));
    l.push(ma_def("tema", "Triple EMA (TEMA)", |s, n, _, _| tema(s, n), vec![]));
    l.push(ma_def("smma", "Smoothed Moving Average (SMMA / RMA)", |s, n, _, _| rma(s, n), vec![]));
    l.push(ma_def(
        "alma",
        "Arnaud Legoux Moving Average (ALMA)",
        |s, n, p, _| alma(s, n, d(p, "offset"), d(p, "sigma")),
        vec![float_in("offset", "Offset", 0.85), float_in("sigma", "Sigma", 6.0)],
    ));
    l.push(ma_def("lsma", "Least Squares Moving Average (LSMA)", |s, n, _, _| linreg(s, n, 0.0), vec![]));
    l.push(def(
        "mcginley",
        "McGinley Dynamic",
        MA,
        true,
        vec![len(14), src()],
        vec![line("value", "McGinley Dynamic", MA_COLORS, 0)],
        calc(|bars, p| {
            // Starts on the first EMA, then chases price faster when price runs away from it.
            let n = i(p, "length");
            let sv = source(bars, &s(p, "source"));
            let e = ema(&sv, n);
            let mut prev = NAN;
            one(
                "value",
                mapi(sv.len(), |k| {
                    let v = sv[k];
                    prev = if is_n(prev) { prev + (v - prev) / (n as f64 * (v / prev).powi(4)) } else { e[k] };
                    prev
                }),
            )
        }),
        &[],
        Value::Null,
    ));
    l.push(def(
        "macross",
        "MA Cross",
        MA,
        true,
        vec![
            inp("fast", "Fast length", "int", json!(9), 1.0, &[]),
            inp("slow", "Slow length", "int", json!(21), 1.0, &[]),
            sel("type", "Type", "EMA", &["EMA", "SMA"]),
            src(),
        ],
        vec![line("fast", "Fast", "#2962ff", 0), line("slow", "Slow", "#ff6d00", 0)],
        calc(|bars, p| {
            let sv = source(bars, &s(p, "source"));
            let use_sma = s(p, "type") == "SMA";
            let fast = if use_sma { sma(&sv, i(p, "fast")) } else { ema(&sv, i(p, "fast")) };
            let slow = if use_sma { sma(&sv, i(p, "slow")) } else { ema(&sv, i(p, "slow")) };
            let up = crossover(&fast, &slow);
            let dn = crossunder(&fast, &slow);
            let mut markers = vec![];
            for k in 0..bars.len() {
                if up.get(k).copied().unwrap_or(false) {
                    markers.push(Marker { time: bars[k].time, position: "belowBar".into(), shape: "arrowUp".into(), color: "#26a69a".into(), text: "Cross up".into(), extra: Default::default() });
                }
                if dn.get(k).copied().unwrap_or(false) {
                    markers.push(Marker { time: bars[k].time, position: "aboveBar".into(), shape: "arrowDown".into(), color: "#ef5350".into(), text: "Cross down".into(), extra: Default::default() });
                }
            }
            let mut r = IndResult::default();
            r.put("fast", fast);
            r.put("slow", slow);
            r.put_markers(markers);
            Ok(r)
        }),
        &[],
        Value::Null,
    ));
    l.push(def(
        "ribbon",
        "Moving Average Ribbon",
        MA,
        true,
        vec![src()],
        vec![line("m20", "MA 20", "#f6c309", 0), line("m50", "MA 50", "#fb9800", 0), line("m100", "MA 100", "#fb6500", 0), line("m200", "MA 200", "#f60c0c", 0)],
        calc(|bars, p| {
            let sv = source(bars, &s(p, "source"));
            let mut r = IndResult::default();
            r.put("m20", ema(&sv, 20));
            r.put("m50", ema(&sv, 50));
            r.put("m100", ema(&sv, 100));
            r.put("m200", ema(&sv, 200));
            Ok(r)
        }),
        &[],
        Value::Null,
    ));
    l.push(def(
        "guppy",
        "Guppy Multiple Moving Average",
        MA,
        true,
        vec![],
        GUPPY.iter().map(|(n, c)| line(&format!("ema{n}"), &format!("EMA {n}"), c, 1)).collect(),
        calc(|bars, _| {
            let c = source(bars, "close");
            let mut r = IndResult::default();
            for (n, _) in GUPPY {
                r.put(&format!("ema{n}"), ema(&c, n));
            }
            Ok(r)
        }),
        &[],
        Value::Null,
    ));
    l.push(def(
        "vwap",
        "Volume Weighted Average Price (VWAP)",
        VOL,
        true,
        vec![src_default("hlc3"), sel("anchor", "Anchor", "day", &["day", "week", "month", "year"])],
        vec![line("value", "VWAP", "#2962ff", 2)],
        calc(|bars, p| {
            let sv = source(bars, &s(p, "source"));
            let mut anchor = s(p, "anchor");
            if anchor.is_empty() {
                anchor = "day".into();
            }
            let (fresh, breaks) = session_breaks(bars, &anchor);
            let (mut pv, mut v) = (0.0, 0.0);
            let mut value = nans(bars.len());
            for k in 0..bars.len() {
                if fresh[k] {
                    pv = 0.0;
                    v = 0.0;
                }
                let vol = js_or(bars[k].volume, 0.0);
                pv += sv[k] * vol;
                v += vol;
                value[k] = if js_truthy(v) { pv / v } else { sv[k] };
            }
            let mut r = IndResult::default();
            r.put("value", value);
            r.put_breaks(breaks);
            Ok(r)
        }),
        &[],
        Value::Null,
    ));
    // VWAP from a bar you pick instead of each session's start. Adding it from the picker asks for a click on the
    // chart; the settings take a date and time. Bands are volume-weighted standard deviations around it.
    l.push(def(
        "avwap",
        "Anchored VWAP",
        VOL,
        true,
        vec![
            inp("anchor", "Anchor", "time", json!(0), NAN, &[]),
            src_default("hlc3"),
            float_in("band1", "Band 1 (StdDev, 0 = off)", 1.0),
            float_in("band2", "Band 2 (StdDev, 0 = off)", 2.0),
        ],
        vec![
            line("value", "Anchored VWAP", "#ff9800", 2),
            line("upper1", "Upper band 1", "#26a69a", 0),
            line("lower1", "Lower band 1", "#26a69a", 0),
            line("upper2", "Upper band 2", "#7e57c2", 0),
            line("lower2", "Lower band 2", "#7e57c2", 0),
        ],
        calc(|bars, p| {
            let sv = source(bars, &s(p, "source"));
            let n = bars.len();
            let (anchor, band1, band2) = (d(p, "anchor"), d(p, "band1"), d(p, "band2"));
            // No anchor yet: start 150 bars back so the line shows straight away. An anchor before the loaded history
            // starts at the first bar; one after the last bar draws nothing.
            let a = if !js_truthy(anchor) {
                n.saturating_sub(150)
            } else if n > 0 && anchor <= bars[0].time as f64 {
                0
            } else {
                (0..n).find(|&k| bars[k].time as f64 >= anchor).unwrap_or(n)
            };
            let (mut value, mut upper1, mut lower1, mut upper2, mut lower2) = (nans(n), nans(n), nans(n), nans(n), nans(n));
            let (mut pv, mut pv2, mut v) = (0.0, 0.0, 0.0);
            for k in a..n {
                let vol = js_or(bars[k].volume, 0.0);
                pv += sv[k] * vol;
                pv2 += sv[k] * sv[k] * vol;
                v += vol;
                let vw = if js_truthy(v) { pv / v } else { sv[k] };
                let sd = if js_truthy(v) { js_max(&[0.0, pv2 / v - vw * vw]).sqrt() } else { 0.0 };
                value[k] = vw;
                upper1[k] = if js_truthy(band1) { vw + band1 * sd } else { NAN };
                lower1[k] = if js_truthy(band1) { vw - band1 * sd } else { NAN };
                upper2[k] = if js_truthy(band2) { vw + band2 * sd } else { NAN };
                lower2[k] = if js_truthy(band2) { vw - band2 * sd } else { NAN };
            }
            let mut r = IndResult::default();
            r.put("value", value);
            r.put("upper1", upper1);
            r.put("lower1", lower1);
            r.put("upper2", upper2);
            r.put("lower2", lower2);
            Ok(r)
        }),
        &[],
        Value::Null,
    ));
    l.push(def(
        "twap",
        "Time Weighted Average Price (TWAP)",
        VOL,
        true,
        vec![sel("anchor", "Anchor", "day", &["day", "week", "month"])],
        vec![line("value", "TWAP", "#ff6d00", 2)],
        calc(|bars, p| {
            // Plain average of ohlc4 since the period began, volume ignored. Starts over at each new period.
            let sv = source(bars, "ohlc4");
            let (fresh, breaks) = session_breaks(bars, &s(p, "anchor"));
            let (mut total, mut count) = (0.0, 0.0);
            let mut value = nans(bars.len());
            for k in 0..bars.len() {
                if fresh[k] {
                    total = 0.0;
                    count = 0.0;
                }
                total += sv[k];
                count += 1.0;
                value[k] = total / count;
            }
            let mut r = IndResult::default();
            r.put("value", value);
            r.put_breaks(breaks);
            Ok(r)
        }),
        &[],
        Value::Null,
    ));
    let bb_inputs = || vec![len(20), src(), float_in("mult", "StdDev", 2.0)];
    l.push(def(
        "bb",
        "Bollinger Bands",
        VOLA,
        true,
        bb_inputs(),
        vec![line("upper", "Upper", "#f23645", 0), line("basis", "Basis", "#2962ff", 0), line("lower", "Lower", "#089981", 0)],
        calc(|bars, p| {
            let sv = source(bars, &s(p, "source"));
            let basis = sma(&sv, i(p, "length"));
            let sd = stdev(&sv, i(p, "length"));
            let mult = d(p, "mult");
            let mut r = IndResult::default();
            let upper = mapi(basis.len(), |k| basis[k] + mult * sd[k]);
            let lower = mapi(basis.len(), |k| basis[k] - mult * sd[k]);
            r.put("basis", basis);
            r.put("upper", upper);
            r.put("lower", lower);
            Ok(r)
        }),
        &[],
        Value::Null,
    ));
    l.push(def(
        "bbpb",
        "Bollinger Bands %B",
        VOLA,
        false,
        bb_inputs(),
        vec![line("value", "%B", "#22ab94", 0)],
        calc(|bars, p| {
            let sv = source(bars, &s(p, "source"));
            let basis = sma(&sv, i(p, "length"));
            let sd = stdev(&sv, i(p, "length"));
            let mult = d(p, "mult");
            one("value", mapi(sv.len(), |k| (sv[k] - (basis[k] - mult * sd[k])) / (2.0 * mult * sd[k])))
        }),
        &[0.0, 0.5, 1.0],
        Value::Null,
    ));
    l.push(def(
        "bbw",
        "Bollinger BandWidth",
        VOLA,
        false,
        bb_inputs(),
        vec![line("value", "BBW", "#2962ff", 0)],
        calc(|bars, p| {
            let sv = source(bars, &s(p, "source"));
            let basis = sma(&sv, i(p, "length"));
            let sd = stdev(&sv, i(p, "length"));
            let mult = d(p, "mult");
            one("value", mapi(basis.len(), |k| ((2.0 * mult * sd[k]) / basis[k]) * 100.0))
        }),
        &[],
        Value::Null,
    ));
    l.push(def(
        "bbtrend",
        "BBTrend",
        VOLA,
        false,
        vec![int_in("short", "Short length", 20), int_in("long", "Long length", 50), float_in("mult", "StdDev", 2.0)],
        vec![hist("value", "BBTrend", "#26a69a")],
        calc(|bars, p| {
            let c = source(bars, "close");
            let mult = d(p, "mult");
            let bands = |n: i64| {
                let mid = sma(&c, n);
                let sd = stdev(&c, n);
                let upper = mapi(mid.len(), |k| mid[k] + mult * sd[k]);
                let lower = mapi(mid.len(), |k| mid[k] - mult * sd[k]);
                (mid, upper, lower)
            };
            let (smid, supper, slower) = bands(i(p, "short"));
            let (_, lupper, llower) = bands(i(p, "long"));
            let value = mapi(smid.len(), |k| (((slower[k] - llower[k]).abs() - (supper[k] - lupper[k]).abs()) / smid[k]) * 100.0);
            let mut r = IndResult::default();
            let colors = band_colors(&value, "#26a69a", "#ef5350");
            r.put("value", value);
            r.put_colors(colors);
            Ok(r)
        }),
        &[0.0],
        Value::Null,
    ));
    l.push(def(
        "kc",
        "Keltner Channels",
        VOLA,
        true,
        vec![len(20), float_in("mult", "Multiplier", 2.0), int_in("atrLength", "ATR length", 10), src()],
        vec![line("upper", "Upper", "#2962ff", 0), line("basis", "Basis", "#2962ff", 0), line("lower", "Lower", "#2962ff", 0)],
        calc(|bars, p| {
            let basis = ema(&source(bars, &s(p, "source")), i(p, "length"));
            let a = atr(bars, i(p, "atrLength"));
            let mult = d(p, "mult");
            let upper = mapi(basis.len(), |k| basis[k] + mult * at(&a, k as i64));
            let lower = mapi(basis.len(), |k| basis[k] - mult * at(&a, k as i64));
            let mut r = IndResult::default();
            r.put("basis", basis);
            r.put("upper", upper);
            r.put("lower", lower);
            Ok(r)
        }),
        &[],
        Value::Null,
    ));
    l.push(def(
        "donchian",
        "Donchian Channels",
        VOLA,
        true,
        vec![len(20)],
        vec![line("upper", "Upper", "#2962ff", 0), line("basis", "Basis", "#ff6d00", 0), line("lower", "Lower", "#2962ff", 0)],
        calc(|bars, p| {
            let upper = highest(&source(bars, "high"), i(p, "length"));
            let lower = lowest(&source(bars, "low"), i(p, "length"));
            let basis = mapi(upper.len(), |k| (upper[k] + lower[k]) / 2.0);
            let mut r = IndResult::default();
            r.put("upper", upper);
            r.put("lower", lower);
            r.put("basis", basis);
            Ok(r)
        }),
        &[],
        Value::Null,
    ));
    l.push(def(
        "envelope",
        "Envelope",
        VOLA,
        true,
        vec![len(20), float_in("percent", "Percent", 10.0), src()],
        vec![line("upper", "Upper", "#2962ff", 0), line("basis", "Basis", "#ff6d00", 0), line("lower", "Lower", "#2962ff", 0)],
        calc(|bars, p| {
            let basis = sma(&source(bars, &s(p, "source")), i(p, "length"));
            let k = d(p, "percent") / 100.0;
            let upper = mapi(basis.len(), |x| basis[x] * (1.0 + k));
            let lower = mapi(basis.len(), |x| basis[x] * (1.0 - k));
            let mut r = IndResult::default();
            r.put("basis", basis);
            r.put("upper", upper);
            r.put("lower", lower);
            Ok(r)
        }),
        &[],
        Value::Null,
    ));
    l.push(def("atr", "Average True Range (ATR)", VOLA, false, vec![len(14)], vec![line("value", "ATR", "#b71c1c", 0)], calc(|bars, p| one("value", atr(bars, i(p, "length")))), &[], Value::Null));
    l.push(def(
        "stdev",
        "Standard Deviation",
        VOLA,
        false,
        vec![len(20), src()],
        vec![line("value", "StdDev", "#2962ff", 0)],
        calc(|bars, p| one("value", stdev(&source(bars, &s(p, "source")), i(p, "length")))),
        &[],
        Value::Null,
    ));
    l.push(def(
        "hv",
        "Historical Volatility",
        VOLA,
        false,
        vec![len(10), int_in("annual", "Periods per year", 365)],
        vec![line("value", "HV", "#2962ff", 0)],
        calc(|bars, p| {
            let lr = mapi(bars.len(), |k| if k > 0 { (bars[k].close / bars[k - 1].close).ln() } else { NAN });
            let annual = d(p, "annual");
            let v = stdev(&lr, i(p, "length")).into_iter().map(|x| 100.0 * x * annual.sqrt()).collect();
            one("value", v)
        }),
        &[],
        Value::Null,
    ));
    l.push(def(
        "rvi",
        "Relative Volatility Index",
        VOLA,
        false,
        vec![len_l(10, "StdDev length"), int_in("smoothing", "Smoothing length", 14)],
        vec![line("value", "RVI", "#7e57c2", 0)],
        calc(|bars, p| {
            // Like RSI, but the up and down halves are the bar-by-bar standard deviation instead of the price change.
            let c = source(bars, "close");
            let ch = change(&c, 1);
            let sd = stdev(&c, i(p, "length"));
            let up = ema(&mapi(ch.len(), |k| if ch[k] <= 0.0 { 0.0 } else { sd[k] }), i(p, "smoothing"));
            let down = ema(&mapi(ch.len(), |k| if ch[k] > 0.0 { 0.0 } else { sd[k] }), i(p, "smoothing"));
            one("value", mapi(up.len(), |k| (100.0 * up[k]) / (up[k] + down[k])))
        }),
        &[],
        Value::Null,
    ));
    l.push(def(
        "rsi",
        "Relative Strength Index (RSI)",
        MOM,
        false,
        vec![len(14), src(), inp("maLength", "Smoothing (SMA, 0 = off)", "int", json!(14), 0.0, &[])],
        vec![line("value", "RSI", "#7e57c2", 0), line("ma", "RSI-based MA", "#f7c600", 1)],
        calc(|bars, p| {
            let value = rsi(&source(bars, &s(p, "source")), i(p, "length"));
            let ma = if d(p, "maLength") > 0.0 { sma(&value, i(p, "maLength")) } else { nans(value.len()) };
            let mut r = IndResult::default();
            r.put("value", value);
            r.put("ma", ma);
            Ok(r)
        }),
        &[30.0, 50.0, 70.0],
        Value::Null,
    ));
    // Pine's barcolor(): each candle takes the colour of the RSI zone it closed in.
    l.push(def(
        "rsibars",
        "RSI Candle Colours",
        MOM,
        true,
        vec![
            len(14),
            src(),
            float_in("z1", "Zone 1 below", 20.0),
            float_in("z2", "Zone 2 below", 30.0),
            float_in("z3", "Zone 3 below", 50.0),
            float_in("z4", "Zone 4 below", 70.0),
            float_in("z5", "Zone 5 below (zone 6 above)", 80.0),
        ],
        vec![],
        calc(|bars, p| {
            const ZONES: [&str; 6] = ["#1565c0", "#26c6da", "#ef9a9a", "#a5d6a7", "#ff9800", "#d500f9"];
            let cuts = [d(p, "z1"), d(p, "z2"), d(p, "z3"), d(p, "z4"), d(p, "z5")];
            let colors = rsi(&source(bars, &s(p, "source")), i(p, "length"))
                .into_iter()
                .map(|v| {
                    if !v.is_finite() {
                        return String::new(); // null: keep the bar's normal colour
                    }
                    ZONES[cuts.iter().filter(|&&c| v >= c).count()].to_string()
                })
                .collect();
            let mut r = IndResult::default();
            r.put_bar_colors(colors);
            Ok(r)
        }),
        &[],
        Value::Null,
    ));
    l.push(def(
        "crsi",
        "Connors RSI",
        MOM,
        false,
        vec![int_in("rsiLength", "RSI length", 3), int_in("streakLength", "Up/Down length", 2), int_in("rankLength", "ROC percent rank", 100)],
        vec![line("value", "CRSI", "#2962ff", 0)],
        calc(|bars, p| {
            // The average of three readings: RSI of price, RSI of the up/down streak, and where today's 1-bar ROC ranks.
            let c = source(bars, "close");
            let price = rsi(&c, i(p, "rsiLength"));
            let streak = rsi(&updown_streak(&c), i(p, "streakLength"));
            let rank = percent_rank(&mapi(c.len(), |k| if k > 0 { (100.0 * (c[k] - c[k - 1])) / c[k - 1] } else { NAN }), i(p, "rankLength"));
            one("value", mapi(price.len(), |k| (price[k] + streak[k] + rank[k]) / 3.0))
        }),
        &[30.0, 70.0],
        Value::Null,
    ));
    l.push(def(
        "stoch",
        "Stochastic",
        MOM,
        false,
        vec![int_in("k", "%K length", 14), int_in("smoothK", "%K smoothing", 1), int_in("d", "%D smoothing", 3)],
        vec![line("k", "%K", "#2962ff", 0), line("d", "%D", "#ff6d00", 0)],
        calc(|bars, p| {
            let k = sma(&stoch_of(&source(bars, "close"), &source(bars, "high"), &source(bars, "low"), i(p, "k")), i(p, "smoothK"));
            let dd = sma(&k, i(p, "d"));
            let mut r = IndResult::default();
            r.put("k", k);
            r.put("d", dd);
            Ok(r)
        }),
        &[20.0, 50.0, 80.0],
        Value::Null,
    ));
    l.push(def(
        "stochrsi",
        "Stochastic RSI",
        MOM,
        false,
        vec![int_in("smoothK", "K", 3), int_in("smoothD", "D", 3), int_in("rsiLength", "RSI length", 14), int_in("stochLength", "Stochastic length", 14), src()],
        vec![line("k", "K", "#2962ff", 0), line("d", "D", "#ff6d00", 0)],
        calc(|bars, p| {
            let r0 = rsi(&source(bars, &s(p, "source")), i(p, "rsiLength"));
            let k = sma(&stoch_of(&r0, &r0, &r0, i(p, "stochLength")), i(p, "smoothK"));
            let dd = sma(&k, i(p, "smoothD"));
            let mut r = IndResult::default();
            r.put("k", k);
            r.put("d", dd);
            Ok(r)
        }),
        &[20.0, 50.0, 80.0],
        Value::Null,
    ));
    l.push(def(
        "macd",
        "MACD",
        MOM,
        false,
        vec![int_in("fast", "Fast length", 12), int_in("slow", "Slow length", 26), int_in("signal", "Signal smoothing", 9), src()],
        vec![hist("hist", "Histogram", "#26a69a"), line("macd", "MACD", "#2962ff", 0), line("signal", "Signal", "#ff6d00", 0)],
        calc(|bars, p| {
            let m = macd_from(&source(bars, &s(p, "source")), i(p, "fast"), i(p, "slow"), i(p, "signal"));
            let mut r = IndResult::default();
            r.put("macd", m.macd);
            r.put("signal", m.signal);
            r.put("hist", m.hist);
            r.put_colors(m.colors);
            Ok(r)
        }),
        &[],
        Value::Null,
    ));
    l.push(def(
        "cci",
        "Commodity Channel Index (CCI)",
        MOM,
        false,
        vec![len(20), src_default("hlc3")],
        vec![line("value", "CCI", "#2962ff", 0)],
        calc(|bars, p| {
            let sv = source(bars, &s(p, "source"));
            let m = sma(&sv, i(p, "length"));
            let dv = dev(&sv, i(p, "length"));
            one("value", mapi(sv.len(), |k| (sv[k] - m[k]) / (0.015 * dv[k])))
        }),
        &[-100.0, 0.0, 100.0],
        Value::Null,
    ));
    l.push(def(
        "willr",
        "Williams %R",
        MOM,
        false,
        vec![len(14)],
        vec![line("value", "%R", "#7e57c2", 0)],
        calc(|bars, p| {
            let hh = highest(&source(bars, "high"), i(p, "length"));
            let ll = lowest(&source(bars, "low"), i(p, "length"));
            one("value", mapi(bars.len(), |k| (100.0 * (bars[k].close - hh[k])) / (hh[k] - ll[k])))
        }),
        &[-80.0, -50.0, -20.0],
        Value::Null,
    ));
    l.push(def(
        "fisher",
        "Fisher Transform",
        MOM,
        false,
        vec![len(9)],
        vec![line("fisher", "Fisher", "#2962ff", 0), line("trigger", "Trigger", "#ff6d00", 0)],
        calc(|bars, p| {
            let n = i(p, "length");
            let h2 = source(bars, "hl2");
            let hi = highest(&h2, n);
            let lo = lowest(&h2, n);
            let mut fisher = nans(bars.len());
            let (mut value, mut fish) = (0.0f64, 0.0f64);
            // The JS loop starts at length - 1 even when that is negative: those steps read undefined for both hi and
            // lo (equal, so ratio 0) and still move value and fish. They converge within a few hundred steps, so a start
            // before -100000 changes nothing but would loop up to 1e9 times for length -1e9.
            let mut k = (n - 1).max(-100_000);
            while k < bars.len() as i64 {
                // A flat window counts as 0 on the 0..1 scale.
                let ratio = if k < 0 || hi[k as usize] == lo[k as usize] { 0.0 } else { (h2[k as usize] - lo[k as usize]) / (hi[k as usize] - lo[k as usize]) };
                // TradingView snaps anything past 0.99 to 0.999 rather than clamping it.
                let v = 0.66 * (ratio - 0.5) + 0.67 * value;
                value = if v > 0.99 {
                    0.999
                } else if v < -0.99 {
                    -0.999
                } else {
                    v
                };
                fish = 0.5 * ((1.0 + value) / (1.0 - value)).ln() + 0.5 * fish;
                if k >= 0 {
                    fisher[k as usize] = fish;
                }
                k += 1;
            }
            let trigger = mapi(fisher.len(), |k| if k > 0 { fisher[k - 1] } else { NAN });
            let mut r = IndResult::default();
            r.put("fisher", fisher);
            r.put("trigger", trigger);
            Ok(r)
        }),
        &[-1.5, -0.75, 0.0, 0.75, 1.5],
        Value::Null,
    ));
    l.push(def(
        "roc",
        "Rate Of Change (ROC)",
        MOM,
        false,
        vec![len(9), src()],
        vec![line("value", "ROC", "#2962ff", 0)],
        calc(|bars, p| one("value", roc_of(&source(bars, &s(p, "source")), i(p, "length")))),
        &[0.0],
        Value::Null,
    ));
    l.push(def(
        "mom",
        "Momentum",
        MOM,
        false,
        vec![len(10), src()],
        vec![line("value", "Momentum", "#2962ff", 0)],
        calc(|bars, p| one("value", change(&source(bars, &s(p, "source")), i(p, "length")))),
        &[0.0],
        Value::Null,
    ));
    l.push(def(
        "mfi",
        "Money Flow Index (MFI)",
        VOL,
        false,
        vec![len(14)],
        vec![line("value", "MFI", "#7e57c2", 0)],
        calc(|bars, p| {
            let tp = source(bars, "hlc3");
            let ch = change(&tp, 1);
            let up = sum(&mapi(bars.len(), |k| if is_n(ch[k]) { if ch[k] <= 0.0 { 0.0 } else { js_or(bars[k].volume, 0.0) * tp[k] } } else { NAN }), i(p, "length"));
            let dn = sum(&mapi(bars.len(), |k| if is_n(ch[k]) { if ch[k] >= 0.0 { 0.0 } else { js_or(bars[k].volume, 0.0) * tp[k] } } else { NAN }), i(p, "length"));
            one("value", mapi(up.len(), |k| if dn[k] == 0.0 { 100.0 } else { 100.0 - 100.0 / (1.0 + up[k] / dn[k]) }))
        }),
        &[20.0, 50.0, 80.0],
        Value::Null,
    ));
    l.push(def(
        "cmo",
        "Chande Momentum Oscillator",
        MOM,
        false,
        vec![len(9), src()],
        vec![line("value", "CMO", "#2962ff", 0)],
        calc(|bars, p| {
            let ch = change(&source(bars, &s(p, "source")), 1);
            let su = sum(&mapi(ch.len(), |k| if is_n(ch[k]) { js_max(&[ch[k], 0.0]) } else { NAN }), i(p, "length"));
            let sd = sum(&mapi(ch.len(), |k| if is_n(ch[k]) { js_max(&[-ch[k], 0.0]) } else { NAN }), i(p, "length"));
            one("value", mapi(su.len(), |k| (100.0 * (su[k] - sd[k])) / (su[k] + sd[k])))
        }),
        &[-50.0, 0.0, 50.0],
        Value::Null,
    ));
    l.push(def(
        "rci",
        "Rank Correlation Index",
        MOM,
        false,
        vec![len(9)],
        vec![line("value", "RCI", "#2962ff", 0)],
        calc(|bars, p| {
            // Spearman correlation of time order against price order over the window, x100. Ties share an average rank.
            // A window longer than the bars never fills (all NaN, as in the JS): capped there; and at most 1000 bars.
            let want = i(p, "length");
            let n: i64 = if want > bars.len() as i64 { bars.len() as i64 + 1 } else { want.min(1000) };
            let c = source(bars, "close");
            let time: Series = (0..n.max(0)).map(|k| (k + 1) as f64).collect();
            one(
                "value",
                mapi(c.len(), |k| {
                    if (k as i64) < n - 1 {
                        return NAN;
                    }
                    let w: &[f64] = if n > 0 { &c[k + 1 - n as usize..=k] } else { &[] };
                    if w.iter().all(|&x| is_n(x)) {
                        100.0 * pearson(&time, &avg_ranks(w))
                    } else {
                        NAN
                    }
                }),
            )
        }),
        &[0.0],
        Value::Null,
    ));
    l.push(def(
        "trix",
        "TRIX",
        MOM,
        false,
        vec![len(18)],
        vec![line("value", "TRIX", "#f23645", 0)],
        calc(|bars, p| {
            let n = i(p, "length");
            let lg = mapi(bars.len(), |k| bars[k].close.ln());
            let v = change(&ema(&ema(&ema(&lg, n), n), n), 1).into_iter().map(|x| 10000.0 * x).collect();
            one("value", v)
        }),
        &[0.0],
        Value::Null,
    ));
    l.push(def(
        "ao",
        "Awesome Oscillator",
        MOM,
        false,
        vec![],
        vec![hist("value", "AO", "#26a69a")],
        calc(|bars, _| {
            let hl2 = source(bars, "hl2");
            let slow = sma(&hl2, 34);
            let fast = sma(&hl2, 5);
            let v = mapi(fast.len(), |k| fast[k] - slow[k]);
            let colors = (0..v.len()).map(|k| if k > 0 && v[k] >= v[k - 1] { "#26a69a" } else { "#ef5350" }.to_string()).collect();
            let mut r = IndResult::default();
            r.put("value", v);
            r.put_colors(colors);
            Ok(r)
        }),
        &[],
        Value::Null,
    ));
    l.push(def(
        "uo",
        "Ultimate Oscillator",
        MOM,
        false,
        vec![int_in("fast", "Fast", 7), int_in("middle", "Middle", 14), int_in("slow", "Slow", 28)],
        vec![line("value", "UO", "#f23645", 0)],
        calc(|bars, p| {
            let bp = mapi(bars.len(), |k| if k > 0 { bars[k].close - js_min(&[bars[k].low, bars[k - 1].close]) } else { NAN });
            let trr = mapi(bars.len(), |k| if k > 0 { js_max(&[bars[k].high, bars[k - 1].close]) - js_min(&[bars[k].low, bars[k - 1].close]) } else { NAN });
            let avg = |n: i64| {
                let t = sum(&trr, n);
                let b = sum(&bp, n);
                mapi(b.len(), |k| b[k] / t[k])
            };
            let (a, b, c) = (avg(i(p, "fast")), avg(i(p, "middle")), avg(i(p, "slow")));
            one("value", mapi(a.len(), |k| (100.0 * (4.0 * a[k] + 2.0 * b[k] + c[k])) / 7.0))
        }),
        &[30.0, 50.0, 70.0],
        Value::Null,
    ));
    l.push(def(
        "tsi",
        "True Strength Index",
        MOM,
        false,
        vec![int_in("long", "Long length", 25), int_in("short", "Short length", 13), int_in("signal", "Signal length", 13)],
        vec![line("value", "TSI", "#2962ff", 0), line("signal", "Signal", "#f23645", 0)],
        calc(|bars, p| {
            let pc = change(&source(bars, "close"), 1);
            let abs_pc: Series = pc.iter().map(|x| x.abs()).collect();
            let nm = ema(&ema(&pc, i(p, "long")), i(p, "short"));
            let den = ema(&ema(&abs_pc, i(p, "long")), i(p, "short"));
            let value = mapi(nm.len(), |k| (100.0 * nm[k]) / den[k]);
            let signal = ema(&value, i(p, "signal"));
            let mut r = IndResult::default();
            r.put("value", value);
            r.put("signal", signal);
            Ok(r)
        }),
        &[0.0],
        Value::Null,
    ));
    l.push(def(
        "smiergodic",
        "SMI Ergodic Indicator/Oscillator",
        MOM,
        false,
        vec![int_in("long", "Long length", 20), int_in("short", "Short length", 5), int_in("signal", "Signal length", 5)],
        vec![hist("osc", "Oscillator", "#26a69a"), line("smi", "SMI", "#2962ff", 0), line("signal", "Signal", "#ff6d00", 0)],
        calc(|bars, p| {
            // The true strength index on a -1..1 scale (not x100), as Pine's ta.tsi(close, short, long): the long EMA
            // first, then the short one (checked against PineTS's ta.tsi, audit D19).
            let pc = change(&source(bars, "close"), 1);
            let abs_pc: Series = pc.iter().map(|x| x.abs()).collect();
            let nm = ema(&ema(&pc, i(p, "long")), i(p, "short"));
            let den = ema(&ema(&abs_pc, i(p, "long")), i(p, "short"));
            let smi = mapi(nm.len(), |k| nm[k] / den[k]);
            let signal = ema(&smi, i(p, "signal"));
            let osc = mapi(smi.len(), |k| smi[k] - signal[k]);
            let mut r = IndResult::default();
            r.put("smi", smi);
            r.put("signal", signal);
            r.put("osc", osc);
            Ok(r)
        }),
        &[0.0],
        Value::Null,
    ));
    l.push(def(
        "ppo",
        "Price Oscillator (PPO)",
        MOM,
        false,
        vec![int_in("fast", "Fast", 12), int_in("slow", "Slow", 26), int_in("signal", "Signal", 9), src()],
        vec![line("value", "PPO", "#2962ff", 0), line("signal", "Signal", "#ff6d00", 0)],
        calc(|bars, p| {
            let sv = source(bars, &s(p, "source"));
            let f = ema(&sv, i(p, "fast"));
            let sl = ema(&sv, i(p, "slow"));
            let value = mapi(f.len(), |k| ((f[k] - sl[k]) / sl[k]) * 100.0);
            let signal = ema(&value, i(p, "signal"));
            let mut r = IndResult::default();
            r.put("value", value);
            r.put("signal", signal);
            Ok(r)
        }),
        &[0.0],
        Value::Null,
    ));
    l.push(def(
        "coppock",
        "Coppock Curve",
        MOM,
        false,
        vec![int_in("wma", "WMA length", 10), int_in("long", "Long ROC", 14), int_in("short", "Short ROC", 11)],
        vec![line("value", "Coppock", "#2962ff", 0)],
        calc(|bars, p| {
            let c = source(bars, "close");
            let lr = roc_of(&c, i(p, "long"));
            let sr = roc_of(&c, i(p, "short"));
            one("value", wma(&mapi(lr.len(), |k| lr[k] + sr[k]), i(p, "wma")))
        }),
        &[0.0],
        Value::Null,
    ));
    l.push(def(
        "kst",
        "Know Sure Thing",
        MOM,
        false,
        vec![
            int_in("roc1", "ROC 1", 10),
            int_in("roc2", "ROC 2", 15),
            int_in("roc3", "ROC 3", 20),
            int_in("roc4", "ROC 4", 30),
            int_in("sma1", "SMA 1", 10),
            int_in("sma2", "SMA 2", 10),
            int_in("sma3", "SMA 3", 10),
            int_in("sma4", "SMA 4", 15),
            int_in("signal", "Signal length", 9),
        ],
        vec![line("kst", "KST", "#089981", 0), line("signal", "Signal", "#f23645", 0)],
        calc(|bars, p| {
            let c = source(bars, "close");
            let sma_roc = |r: i64, s: i64| sma(&roc_of(&c, r), s);
            let a = sma_roc(i(p, "roc1"), i(p, "sma1"));
            let b = sma_roc(i(p, "roc2"), i(p, "sma2"));
            let dd = sma_roc(i(p, "roc3"), i(p, "sma3"));
            let e = sma_roc(i(p, "roc4"), i(p, "sma4"));
            let kst = mapi(a.len(), |k| a[k] + 2.0 * b[k] + 3.0 * dd[k] + 4.0 * e[k]);
            let signal = sma(&kst, i(p, "signal"));
            let mut r = IndResult::default();
            r.put("kst", kst);
            r.put("signal", signal);
            Ok(r)
        }),
        &[0.0],
        Value::Null,
    ));
    l.push(def(
        "dpo",
        "Detrended Price Oscillator",
        MOM,
        false,
        vec![len_l(21, "Period"), sel("centered", "Centered", "Off", &["Off", "On"])],
        vec![draw_only(line("value", "DPO", "#43a047", 0), |p| s(p, "centered") == "On")],
        calc(|bars, p| {
            let n = i(p, "length");
            let c = source(bars, "close");
            let ma = sma(&c, n);
            let back = (n as f64 / 2.0).floor() as i64 + 1;
            // Off: today's close against the average from `back` bars ago. On: each close against the average centred
            // on it, which means looking `back` bars ahead, so the whole line is drawn `back` bars earlier.
            if s(p, "centered") == "On" {
                return one("value", shift_forward(&mapi(ma.len(), |k| at(&c, k as i64 - back) - ma[k]), -back)?);
            }
            one("value", mapi(c.len(), |k| c[k] - at(&ma, k as i64 - back)))
        }),
        &[0.0],
        Value::Null,
    ));
    l.push(def(
        "elder",
        "Elder Ray (Bull/Bear Power)",
        MOM,
        false,
        vec![len(13)],
        vec![hist("bull", "Bull power", "#26a69a"), hist("bear", "Bear power", "#ef5350")],
        calc(|bars, p| {
            let e = ema(&source(bars, "close"), i(p, "length"));
            let mut r = IndResult::default();
            r.put("bull", mapi(bars.len(), |k| bars[k].high - e[k]));
            r.put("bear", mapi(bars.len(), |k| bars[k].low - e[k]));
            Ok(r)
        }),
        &[0.0],
        Value::Null,
    ));
    l.push(def(
        "bop",
        "Balance of Power",
        MOM,
        false,
        vec![],
        vec![line("value", "BOP", "#f23645", 0)],
        calc(|bars, _| {
            one(
                "value",
                mapi(bars.len(), |k| {
                    let b = &bars[k];
                    if b.high == b.low {
                        0.0
                    } else {
                        (b.close - b.open) / (b.high - b.low)
                    }
                }),
            )
        }),
        &[0.0],
        Value::Null,
    ));
    l.push(def(
        "rvgi",
        "Relative Vigor Index",
        MOM,
        false,
        vec![len(10)],
        vec![line("value", "RVGI", "#089981", 0), line("signal", "Signal", "#f23645", 0)],
        calc(|bars, p| {
            let nm = swma(&mapi(bars.len(), |k| bars[k].close - bars[k].open));
            let den = swma(&mapi(bars.len(), |k| bars[k].high - bars[k].low));
            let sn = sum(&nm, i(p, "length"));
            let sd = sum(&den, i(p, "length"));
            let value = mapi(sn.len(), |k| sn[k] / sd[k]);
            let signal = swma(&value);
            let mut r = IndResult::default();
            r.put("value", value);
            r.put("signal", signal);
            Ok(r)
        }),
        &[0.0],
        Value::Null,
    ));
    l.push(def(
        "dmi",
        "Directional Movement (DMI / ADX)",
        TREND,
        false,
        vec![int_in("diLength", "DI length", 14), int_in("adxSmoothing", "ADX smoothing", 14)],
        vec![line("adx", "ADX", "#f23645", 0), line("plus", "+DI", "#2962ff", 0), line("minus", "-DI", "#ff6d00", 0)],
        calc(|bars, p| {
            let dm = dmi_of(bars, i(p, "diLength"), i(p, "adxSmoothing"));
            let mut r = IndResult::default();
            r.put("plus", dm.plus);
            r.put("minus", dm.minus);
            r.put("adx", dm.adx);
            Ok(r)
        }),
        &[],
        Value::Null,
    ));
    l.push(def(
        "adx",
        "Average Directional Index (ADX)",
        TREND,
        false,
        vec![int_in("diLength", "DI length", 14), int_in("adxSmoothing", "ADX smoothing", 14)],
        vec![line("adx", "ADX", "#f23645", 0)],
        calc(|bars, p| one("adx", dmi_of(bars, i(p, "diLength"), i(p, "adxSmoothing")).adx)),
        &[20.0, 25.0],
        Value::Null,
    ));
    l.push(def(
        "aroon",
        "Aroon",
        TREND,
        false,
        vec![len(14)],
        vec![line("up", "Aroon up", "#ff6d00", 0), line("down", "Aroon down", "#2962ff", 0)],
        calc(|bars, p| {
            let n = i(p, "length");
            let hb = extreme_bars(&source(bars, "high"), n + 1, true);
            let lb = extreme_bars(&source(bars, "low"), n + 1, false);
            let mut r = IndResult::default();
            r.put("up", mapi(hb.len(), |k| (100.0 * (hb[k] + n as f64)) / n as f64));
            r.put("down", mapi(lb.len(), |k| (100.0 * (lb[k] + n as f64)) / n as f64));
            Ok(r)
        }),
        &[],
        Value::Null,
    ));
    l.push(def(
        "vortex",
        "Vortex Indicator",
        TREND,
        false,
        vec![len(14)],
        vec![line("plus", "VI +", "#2962ff", 0), line("minus", "VI -", "#e91e63", 0)],
        calc(|bars, p| {
            let n = i(p, "length");
            let vmp = sum(&mapi(bars.len(), |k| if k > 0 { (bars[k].high - bars[k - 1].low).abs() } else { NAN }), n);
            let vmm = sum(&mapi(bars.len(), |k| if k > 0 { (bars[k].low - bars[k - 1].high).abs() } else { NAN }), n);
            let t = tr(bars);
            let strr = sum(&mapi(t.len(), |k| if k > 0 { t[k] } else { NAN }), n);
            let mut r = IndResult::default();
            r.put("plus", mapi(vmp.len(), |k| vmp[k] / strr[k]));
            r.put("minus", mapi(vmm.len(), |k| vmm[k] / strr[k]));
            Ok(r)
        }),
        &[],
        Value::Null,
    ));
    l.push(def(
        "chop",
        "Choppiness Index",
        TREND,
        false,
        vec![len(14)],
        vec![line("value", "CHOP", "#2962ff", 0)],
        calc(|bars, p| {
            let n = i(p, "length");
            let sm = sum(&tr(bars), n);
            let hh = highest(&source(bars, "high"), n);
            let ll = lowest(&source(bars, "low"), n);
            one("value", mapi(sm.len(), |k| (100.0 * (sm[k] / (hh[k] - ll[k])).log10()) / (n as f64).log10()))
        }),
        &[38.2, 61.8],
        Value::Null,
    ));
    l.push(def(
        "chopzone",
        "Chop Zone",
        TREND,
        false,
        vec![],
        vec![hist("value", "Chop Zone", "#fdd835")],
        calc(|bars, _| {
            // Colours the bar by the angle of the 34 EMA: cyan and green for a rising trend, orange and red for a
            // falling one, yellow when it is going nowhere.
            let e = ema(&source(bars, "close"), 34);
            let avg = source(bars, "hlc3");
            let hh = highest(&source(bars, "high"), 30);
            let ll = lowest(&source(bars, "low"), 30);
            let mut colors: Vec<String> = vec!["#FDD835".to_string(); bars.len()];
            let value = mapi(bars.len(), |k| {
                if k == 0 || !is_n(e[k - 1]) || !is_n(e[k]) {
                    return NAN;
                }
                let span = (25.0 / (hh[k] - ll[k])) * ll[k];
                let y2 = ((e[k - 1] - e[k]) / avg[k]) * span;
                let a1 = js_round((180.0 * (1.0 / (1.0 + y2 * y2).sqrt()).acos()) / std::f64::consts::PI);
                let a = if y2 > 0.0 { -a1 } else { a1 };
                colors[k] = if a >= 5.0 {
                    "#26C6DA"
                } else if a >= 3.57 {
                    "#43A047"
                } else if a >= 2.14 {
                    "#A5D6A7"
                } else if a >= 0.71 {
                    "#009688"
                } else if a <= -5.0 {
                    "#D50000"
                } else if a <= -3.57 {
                    "#E91E63"
                } else if a <= -2.14 {
                    "#FF6D00"
                } else if a <= -0.71 {
                    "#FFB74D"
                } else {
                    "#FDD835"
                }
                .to_string();
                1.0
            });
            let mut r = IndResult::default();
            r.put("value", value);
            r.put_colors(colors);
            Ok(r)
        }),
        &[],
        Value::Null,
    ));
    l.push(def(
        "trendstrength",
        "Trend Strength Index",
        TREND,
        false,
        vec![len(14)],
        vec![line("value", "Trend strength", "#2962ff", 0)],
        calc(|bars, p| {
            // Correlation of price with the bar count: +1 a straight climb, -1 a straight fall, 0 no trend.
            let n = i(p, "length").min(bars.len() as i64 + 1);
            let c = source(bars, "close");
            let idx: Series = (0..n.max(0)).map(|k| k as f64).collect();
            one(
                "value",
                mapi(c.len(), |k| {
                    if (k as i64) < n - 1 {
                        return NAN;
                    }
                    let w: &[f64] = if n > 0 { &c[k + 1 - n as usize..=k] } else { &[] };
                    if w.iter().all(|&x| is_n(x)) {
                        pearson(&idx, w)
                    } else {
                        NAN
                    }
                }),
            )
        }),
        &[0.0],
        Value::Null,
    ));
    l.push(def(
        "mass",
        "Mass Index",
        TREND,
        false,
        vec![len(10)],
        vec![line("value", "Mass", "#2962ff", 0)],
        calc(|bars, p| {
            let span = mapi(bars.len(), |k| bars[k].high - bars[k].low);
            let e1 = ema(&span, 9);
            let e2 = ema(&e1, 9);
            one("value", sum(&mapi(e1.len(), |k| e1[k] / e2[k]), i(p, "length")))
        }),
        &[],
        Value::Null,
    ));
    l.push(def(
        "psar",
        "Parabolic SAR",
        TREND,
        true,
        vec![float_in("start", "Start", 0.02), float_in("inc", "Increment", 0.02), float_in("max", "Max value", 0.2)],
        vec![line_x("value", "SAR", "#2962ff", 0, json!({ "dots": true }))],
        calc(|bars, p| one("value", psar_of(bars, d(p, "start"), d(p, "inc"), d(p, "max")))),
        &[],
        Value::Null,
    ));
    l.push(def(
        "supertrend",
        "Supertrend",
        TREND,
        true,
        vec![int_in("atrLength", "ATR length", 10), float_in("factor", "Factor", 3.0)],
        vec![line("up", "Up trend", "#26a69a", 2), line("down", "Down trend", "#ef5350", 2)],
        calc(|bars, p| {
            let st = supertrend_of(bars, d(p, "factor"), i(p, "atrLength"));
            let mut r = IndResult::default();
            r.put("up", mapi(st.st.len(), |k| if st.dir[k] < 0.0 { st.st[k] } else { NAN }));
            r.put("down", mapi(st.st.len(), |k| if st.dir[k] > 0.0 { st.st[k] } else { NAN }));
            r.put("direction", st.dir);
            Ok(r)
        }),
        &[],
        Value::Null,
    ));
    l.push(def(
        "vstop",
        "Volatility Stop",
        TREND,
        true,
        vec![len_l(20, "ATR length"), float_in("factor", "Factor", 2.0)],
        vec![line("up", "Up trend", "#26a69a", 2), line("down", "Down trend", "#ef5350", 2)],
        calc(|bars, p| Ok(vstop_of(bars, i(p, "length"), d(p, "factor")))),
        &[],
        Value::Null,
    ));
    l.push(def(
        "cks",
        "Chande Kroll Stop",
        TREND,
        true,
        vec![int_in("p", "ATR length (p)", 10), float_in("x", "ATR multiplier (x)", 1.0), int_in("q", "Stop length (q)", 9)],
        vec![line("stopLong", "Stop long", "#26a69a", 0), line("stopShort", "Stop short", "#ef5350", 0)],
        calc(|bars, prm| {
            let (p, q) = (i(prm, "p"), i(prm, "q"));
            let x = d(prm, "x");
            let a = atr(bars, p);
            let hh = highest(&source(bars, "high"), p);
            let ll = lowest(&source(bars, "low"), p);
            let first_high = mapi(hh.len(), |k| hh[k] - x * a[k]);
            let first_low = mapi(ll.len(), |k| ll[k] + x * a[k]);
            let mut r = IndResult::default();
            r.put("stopShort", whole(&highest(&first_high, q), &first_high, q));
            r.put("stopLong", whole(&lowest(&first_low, q), &first_low, q));
            Ok(r)
        }),
        &[],
        Value::Null,
    ));
    l.push(def(
        "ichimoku",
        "Ichimoku Cloud",
        TREND,
        true,
        vec![int_in("conversion", "Conversion line", 9), int_in("base", "Base line", 26), int_in("spanB", "Leading span B", 52), int_in("displacement", "Lagging span", 26)],
        vec![
            line("conversion", "Conversion", "#2962ff", 0),
            line("base", "Base", "#b71c1c", 0),
            draw_only(line("lagging", "Lagging span", "#43a047", 0), |p| i(p, "displacement") > 1),
            line("spanA", "Leading span A", "#a5d6a7", 0),
            line("spanB", "Leading span B", "#ef9a9a", 0),
        ],
        calc(|bars, p| {
            let hi = source(bars, "high");
            let lo = source(bars, "low");
            let mid = |n: i64| {
                let ll = lowest(&lo, n);
                let hh = highest(&hi, n);
                mapi(hh.len(), |k| (hh[k] + ll[k]) / 2.0)
            };
            let conversion = mid(i(p, "conversion"));
            let base = mid(i(p, "base"));
            let a = mapi(conversion.len(), |k| (conversion[k] + base[k]) / 2.0);
            let b = mid(i(p, "spanB"));
            if i(p, "displacement") == K_NAN_LENGTH {
                anyhow::bail!("Invalid array length"); // new Array(NaN)
            }
            let off = i(p, "displacement") - 1;
            let mut r = IndResult::default();
            r.put("conversion", conversion);
            r.put("base", base);
            r.put("lagging", shift_forward(&source(bars, "close"), -off)?);
            r.put("spanA", shift_forward(&a, off)?);
            r.put("spanB", shift_forward(&b, off)?);
            r.put_extra("extendBars", jnum(off as f64));
            Ok(r)
        }),
        &[],
        Value::Null,
    ));
    l.push(def(
        "alligator",
        "Williams Alligator",
        TREND,
        true,
        vec![
            int_in("jawLength", "Jaw length", 13),
            int_in("jawOffset", "Jaw offset", 8),
            int_in("teethLength", "Teeth length", 8),
            int_in("teethOffset", "Teeth offset", 5),
            int_in("lipsLength", "Lips length", 5),
            int_in("lipsOffset", "Lips offset", 3),
        ],
        vec![line("jaw", "Jaw", "#2962ff", 0), line("teeth", "Teeth", "#e91e63", 0), line("lips", "Lips", "#66bb6a", 0)],
        calc(|bars, p| {
            // Three smoothed averages of the bar midpoint, each drawn a few bars ahead of the bar it was computed on.
            let h2 = source(bars, "hl2");
            let mut r = IndResult::default();
            r.put("jaw", shift_forward(&rma(&h2, i(p, "jawLength")), i(p, "jawOffset"))?);
            r.put("teeth", shift_forward(&rma(&h2, i(p, "teethLength")), i(p, "teethOffset"))?);
            r.put("lips", shift_forward(&rma(&h2, i(p, "lipsLength")), i(p, "lipsOffset"))?);
            r.put_extra("extendBars", jnum(js_max(&[d(p, "jawOffset"), d(p, "teethOffset"), d(p, "lipsOffset")])));
            Ok(r)
        }),
        &[],
        Value::Null,
    ));
    l.push(def(
        "pivots",
        "Pivot Points Standard",
        TREND,
        true,
        vec![sel("period", "Pivot period", "auto", &["auto", "day", "week", "month", "year"])],
        vec![
            line("r3", "R3", "#ef5350", 1),
            line("r2", "R2", "#ef5350", 1),
            line("r1", "R1", "#ef5350", 1),
            line("p", "P", "#ff9800", 1),
            line("s1", "S1", "#26a69a", 1),
            line("s2", "S2", "#26a69a", 1),
            line("s3", "S3", "#26a69a", 1),
        ],
        calc(|bars, p| Ok(pivots_of(bars, &s(p, "period")))),
        &[],
        json!({ "noAutoscale": true }),
    ));
    l.push(def(
        "pdhl",
        "Previous Day High/Low",
        TREND,
        true,
        vec![sel("period", "Previous", "day", &["day", "week", "month"])],
        vec![line("high", "Prev high", "#ef5350", 1), line("low", "Prev low", "#26a69a", 1)],
        calc(pdhl_calc),
        &[],
        json!({ "noAutoscale": true }),
    ));
    l.push(def(
        "pivotshl",
        "Pivot Points High Low",
        TREND,
        true,
        vec![int_in("left", "Bars to the left", 10), int_in("right", "Bars to the right", 10)],
        vec![],
        calc(|bars, p| {
            let mut r = IndResult::default();
            r.put_markers(pivot_markers(bars, i(p, "left"), i(p, "right"))?);
            Ok(r)
        }),
        &[],
        Value::Null,
    ));
    l.push(def(
        "zigzag",
        "Zig Zag",
        TREND,
        true,
        vec![float_in("deviation", "Deviation (%)", 5.0), int_in("depth", "Depth", 10)],
        vec![draw_only(line("value", "Zig Zag", "#2962ff", 2), |_| true)],
        calc(|bars, p| one("value", zigzag_of(bars, d(p, "deviation"), d(p, "depth")))),
        &[],
        Value::Null,
    ));
    l.push(def(
        "volume",
        "Volume",
        VOL,
        false,
        vec![inp("maLength", "MA length (0 = off)", "int", json!(20), 0.0, &[])],
        vec![hist("value", "Volume", "#26a69a"), line("ma", "Volume MA", "#2962ff", 1)],
        calc(|bars, p| {
            let v = source(bars, "volume");
            let colors = bars.iter().map(|b| if b.close >= b.open { "rgba(38,166,154,0.6)" } else { "rgba(239,83,80,0.6)" }.to_string()).collect();
            let ma = if d(p, "maLength") > 0.0 { sma(&v, i(p, "maLength")) } else { nans(v.len()) };
            let mut r = IndResult::default();
            r.put("value", v);
            r.put_colors(colors);
            r.put("ma", ma);
            Ok(r)
        }),
        &[],
        json!({ "volumeFormat": true }),
    ));
    l.push(def(
        "obv",
        "On Balance Volume (OBV)",
        VOL,
        false,
        vec![],
        vec![line("value", "OBV", "#2962ff", 0)],
        calc(|bars, _| one("value", cum(&mapi(bars.len(), |k| if k > 0 { js_sign(bars[k].close - bars[k - 1].close) * js_or(bars[k].volume, 0.0) } else { 0.0 })))),
        &[],
        json!({ "volumeFormat": true }),
    ));
    let ad_of = |bars: &[Bar]| {
        mapi(bars.len(), |k| {
            let b = &bars[k];
            if b.high == b.low {
                0.0
            } else {
                ((2.0 * b.close - b.low - b.high) / (b.high - b.low)) * js_or(b.volume, 0.0)
            }
        })
    };
    l.push(def(
        "cmf",
        "Chaikin Money Flow",
        VOL,
        false,
        vec![len(20)],
        vec![line("value", "CMF", "#43a047", 0)],
        calc(move |bars, p| {
            let ad = ad_of(bars);
            let sv = sum(&source(bars, "volume"), i(p, "length"));
            let sa = sum(&ad, i(p, "length"));
            one("value", mapi(sa.len(), |k| if js_truthy(sv[k]) { sa[k] / sv[k] } else { 0.0 }))
        }),
        &[0.0],
        Value::Null,
    ));
    l.push(def("ad", "Accumulation/Distribution", VOL, false, vec![], vec![line("value", "A/D", "#999915", 0)], calc(move |bars, _| one("value", cum(&ad_of(bars)))), &[], json!({ "volumeFormat": true })));
    l.push(def(
        "chaikinosc",
        "Chaikin Oscillator",
        VOL,
        false,
        vec![int_in("fast", "Fast length", 3), int_in("slow", "Slow length", 10)],
        vec![line("value", "Chaikin Osc", "#2962ff", 0)],
        calc(|bars, p| {
            let ad = compute("ad", bars, &Params::new())?.value("value");
            let fast = ema(&ad, i(p, "fast"));
            let slow = ema(&ad, i(p, "slow"));
            one("value", mapi(fast.len(), |k| fast[k] - slow[k]))
        }),
        &[0.0],
        json!({ "volumeFormat": true }),
    ));
    l.push(def(
        "pvt",
        "Price Volume Trend",
        VOL,
        false,
        vec![],
        vec![line("value", "PVT", "#2962ff", 0)],
        calc(|bars, _| one("value", cum(&mapi(bars.len(), |k| if k > 0 { ((bars[k].close - bars[k - 1].close) / bars[k - 1].close) * js_or(bars[k].volume, 0.0) } else { 0.0 })))),
        &[],
        json!({ "volumeFormat": true }),
    ));
    l.push(def(
        "eom",
        "Ease of Movement",
        VOL,
        false,
        vec![len(14), int_in("divisor", "Divisor", 10000)],
        vec![line("value", "EOM", "#43a047", 0)],
        calc(|bars, p| {
            let ch = change(&source(bars, "hl2"), 1);
            let divisor = d(p, "divisor");
            one(
                "value",
                sma(
                    &mapi(bars.len(), |k| {
                        let b = &bars[k];
                        if js_truthy(b.volume) {
                            (divisor * ch[k] * (b.high - b.low)) / b.volume
                        } else {
                            0.0
                        }
                    }),
                    i(p, "length"),
                ),
            )
        }),
        &[0.0],
        Value::Null,
    ));
    l.push(def(
        "efi",
        "Elder Force Index",
        VOL,
        false,
        vec![len(13)],
        vec![line("value", "EFI", "#26a69a", 0)],
        calc(|bars, p| {
            let ch = change(&source(bars, "close"), 1);
            let vol = source(bars, "volume");
            one("value", ema(&mapi(ch.len(), |k| ch[k] * vol[k]), i(p, "length")))
        }),
        &[0.0],
        json!({ "volumeFormat": true }),
    ));
    l.push(def(
        "kvo",
        "Klinger Oscillator",
        VOL,
        false,
        vec![int_in("fast", "Fast length", 34), int_in("slow", "Slow length", 55), int_in("signal", "Signal length", 13)],
        vec![line("kvo", "KVO", "#2962ff", 0), line("signal", "Signal", "#43a047", 0)],
        calc(|bars, p| {
            // Volume counts for the bar when the typical price rose or held, against it when the price fell.
            let ch = change(&source(bars, "hlc3"), 1);
            let vol = source(bars, "volume");
            let sv = mapi(ch.len(), |k| if ch[k] >= 0.0 { vol[k] } else { -vol[k] });
            let f = ema(&sv, i(p, "fast"));
            let sl = ema(&sv, i(p, "slow"));
            let kvo = mapi(f.len(), |k| f[k] - sl[k]);
            let signal = ema(&kvo, i(p, "signal"));
            let mut r = IndResult::default();
            r.put("kvo", kvo);
            r.put("signal", signal);
            Ok(r)
        }),
        &[0.0],
        json!({ "volumeFormat": true }),
    ));
    l.push(def(
        "volosc",
        "Volume Oscillator",
        VOL,
        false,
        vec![int_in("short", "Short length", 5), int_in("long", "Long length", 10)],
        vec![line("value", "Volume Osc", "#43a047", 0)],
        calc(|bars, p| {
            let vol = source(bars, "volume");
            let sh = ema(&vol, i(p, "short"));
            let lg = ema(&vol, i(p, "long"));
            one("value", mapi(sh.len(), |k| (100.0 * (sh[k] - lg[k])) / lg[k]))
        }),
        &[0.0],
        Value::Null,
    ));
    l.push(def(
        "netvol",
        "Net Volume",
        VOL,
        false,
        vec![],
        vec![hist("value", "Net volume", "#26a69a")],
        calc(|bars, _| {
            let ch = change(&source(bars, "close"), 1);
            let vol = source(bars, "volume");
            let value = mapi(ch.len(), |k| {
                if ch[k] > 0.0 {
                    vol[k]
                } else if ch[k] < 0.0 {
                    -vol[k]
                } else {
                    0.0
                }
            });
            let colors = band_colors(&value, "rgba(38,166,154,0.6)", "rgba(239,83,80,0.6)");
            let mut r = IndResult::default();
            r.put("value", value);
            r.put_colors(colors);
            Ok(r)
        }),
        &[],
        json!({ "volumeFormat": true }),
    ));
    // Lewis's hedge fund method: label each bar bull, bear or sideways by its trailing return, count how often each
    // state follows each other one, and read tomorrow's odds from today's row. Walk-forward: each bar only uses
    // transitions that had already happened.
    l.push(def(
        "markov",
        "Markov Regime (bull, bear, sideways)",
        "Quant (bonus)",
        false,
        vec![
            inp("lookback", "Trailing return (bars)", "int", json!(20), 2.0, &[]),
            float_in("threshold", "Bull/bear threshold %", 5.0),
            inp("minHistory", "Transitions before odds show", "int", json!(50), 5.0, &[]),
        ],
        vec![hist("signal", "Bull minus bear odds", "#9598a1"), line("pbull", "Odds of bull next", "#26a69a", 0), line("pbear", "Odds of bear next", "#ef5350", 0)],
        calc(|bars, p| {
            let n = bars.len();
            let lookback = i(p, "lookback");
            let th = d(p, "threshold") / 100.0;
            let min_history = d(p, "minHistory");
            let (mut state, mut signal, mut pbull, mut pbear) = (nans(n), nans(n), nans(n), nans(n));
            let mut colors: Vec<String> = vec!["#9598a1".to_string(); n];
            let mut counts = [[0i64; 3]; 3]; // rows: from bear, sideways, bull
            let mut seen = 0i64;
            let mut k = lookback;
            while k < n as i64 {
                let r = bar_at(bars, k, "close")?.close / bar_at(bars, k - lookback, "close")?.close - 1.0;
                let ku = k as usize; // a negative k has thrown above
                state[ku] = if r >= th {
                    1.0
                } else if r <= -th {
                    -1.0
                } else {
                    0.0
                };
                if at(&state, k - 1).is_finite() {
                    counts[(state[ku - 1] as i64 + 1) as usize][(state[ku] as i64 + 1) as usize] += 1;
                    seen += 1;
                }
                let row = counts[(state[ku] as i64 + 1) as usize];
                let total = row[0] + row[1] + row[2];
                colors[ku] = if state[ku] == 1.0 {
                    "#26a69a"
                } else if state[ku] == -1.0 {
                    "#ef5350"
                } else {
                    "#9598a1"
                }
                .into();
                if seen as f64 >= min_history && total > 0 {
                    pbull[ku] = row[2] as f64 / total as f64;
                    pbear[ku] = row[0] as f64 / total as f64;
                    signal[ku] = pbull[ku] - pbear[ku];
                }
                k += 1;
            }
            let mut r = IndResult::default();
            r.put("signal", signal);
            r.put("pbull", pbull);
            r.put("pbear", pbear);
            r.put("state", state);
            r.put_colors(colors);
            Ok(r)
        }),
        &[0.0],
        Value::Null,
    ));
    let pv = |p: &Params, k: &str| p.get(k).cloned().unwrap_or(Value::Null);
    l.push(def(
        "vpvr",
        "Volume Profile, visible range (VPVR)",
        VOL,
        true,
        vec![
            inp("rows", "Rows", "int", json!(24), 4.0, &[]),
            inp("width", "Width (% of chart)", "int", json!(30), 5.0, &[]),
            inp("valueArea", "Value area %", "int", json!(70), 10.0, &[]),
        ],
        vec![],
        calc(move |_, p| {
            let mut r = IndResult::default();
            r.note("volumeProfile");
            for k in ["rows", "width", "valueArea"] {
                r.volume_profile.insert(k.into(), pv(p, k));
            }
            Ok(r)
        }),
        &[],
        Value::Null,
    ));
    l.push(def(
        "svp",
        "Session Volume Profile (SVP)",
        VOL,
        true,
        vec![
            sel("period", "Session", "Auto", &["Auto", "Day", "Week", "Month"]),
            inp("rows", "Rows", "int", json!(24), 4.0, &[]),
            inp("width", "Width (% of session)", "int", json!(70), 5.0, &[]),
            inp("valueArea", "Value area %", "int", json!(70), 10.0, &[]),
        ],
        vec![],
        calc(move |_, p| {
            let mut r = IndResult::default();
            r.note("sessionProfile");
            for k in ["period", "rows", "width", "valueArea"] {
                r.session_profile.insert(k.into(), pv(p, k));
            }
            Ok(r)
        }),
        &[],
        Value::Null,
    ));
    l.push(def(
        "patterns",
        "Candlestick Patterns",
        "Patterns",
        true,
        vec![],
        vec![],
        calc(|bars, _| {
            let mut r = IndResult::default();
            r.put_markers(candle_patterns(bars));
            Ok(r)
        }),
        &[],
        Value::Null,
    ));
    l.push(def(
        "fractals",
        "Williams Fractals",
        "Patterns",
        true,
        vec![int_in("periods", "Periods", 2)],
        vec![],
        calc(|bars, p| {
            let mut r = IndResult::default();
            r.put_markers(fractal_markers(bars, i(p, "periods"))?);
            Ok(r)
        }),
        &[],
        Value::Null,
    ));

    // ---- Deepwater additions (not in quant-terminal), after the JS built-ins ----
    // Liquidity heatmap (order flow): resting quantity per price over time, from the market's order book (Binance spot
    // and USD-M), drawn under the candles by the chart from the depth stream (data::depth_stream).
    l.push(def(
        "heatmap",
        "Liquidity heatmap",
        FLOW,
        true,
        vec![
            sel("book", "Order book", "Chart", &["Chart", "Spot", "USD-M perpetual"]),
            float_in("step", "Price step of a cell (0 = auto)", 0.0),
            sel("combine", "Prices in one cell", "Largest", &["Largest", "Sum"]),
            sel("palette", "Palette", "Deep", &["Deep", "Thermal", "Mono"]),
            sel("scale", "Colour scale", "Log", &["Log", "Linear"]),
            float_in("low", "Auto contrast: dark up to percentile", 50.0),
            float_in("high", "Auto contrast: brightest from percentile", 99.5),
            float_in("minQty", "Hide below quantity (0 = auto)", 0.0),
            float_in("maxQty", "Brightest from quantity (0 = auto)", 0.0),
            float_in("gamma", "Contrast curve (1 = straight)", 1.4),
            int_in("opacity", "Opacity (%)", 100),
            sel("lines", "Best bid / ask lines", "On", &["On", "Off"]),
            sel("record", "Record to disk (1 s)", "On", &["On", "Off"]),
            int_in("keepDays", "Days kept on disk", 7),
        ],
        vec![],
        calc(|_, p| {
            let mut r = IndResult::default();
            r.put_extra(
                "heatmap",
                json!({
                    "book": str_of(p, "book", "Chart"), "step": jnum(num(p, "step", 0.0)), "combine": str_of(p, "combine", "Largest"),
                    "palette": str_of(p, "palette", "Deep"), "scale": str_of(p, "scale", "Log"),
                    "low": jnum(num(p, "low", 50.0)), "high": jnum(num(p, "high", 99.5)), "minQty": jnum(num(p, "minQty", 0.0)),
                    "maxQty": jnum(num(p, "maxQty", 0.0)), "gamma": jnum(num(p, "gamma", 1.4)), "opacity": jnum(num(p, "opacity", 100.0)),
                    "lines": str_of(p, "lines", "On"), "record": str_of(p, "record", "On"), "keepDays": jnum(num(p, "keepDays", 7.0)),
                }),
            );
            Ok(r)
        }),
        &[],
        json!({ "drawnOnly": true }),
    ));
    // Liquidation heatmap (order flow, an estimate): where leveraged positions opened on the chart's bars would be
    // liquidated, from Binance USD-M open interest and accounts ratio (core::liquidation).
    l.push(def(
        "liqmap",
        "Liquidation heatmap",
        FLOW,
        true,
        vec![
            sel("side", "Positions", "Both", &["Both", "Longs", "Shorts"]),
            sel("leverage", "Leverage mix", "Standard (5–100×)", &["Standard (5–100×)", "High (25–125×)", "Low (2–20×)", "Calibrated on real liquidations"]),
            float_in("notional", "Typical position (USDT)", 10000.0),
            sel("ratio", "Longs vs shorts", "Accounts ratio", &["Accounts ratio", "50/50"]),
            float_in("bias", "Candle tilt (0 = off)", 0.0),
            float_in("halfLife", "Fade half-life, hours (0 = never)", 0.0),
            int_in("consume", "Removed when the price reaches it (%)", 100),
            int_in("rows", "Price rows", 800),
            sel("palette", "Palette", "Thermal", &["Deep", "Thermal", "Mono"]),
            float_in("low", "Auto contrast: dark up to percentile", 60.0),
            float_in("high", "Auto contrast: brightest from percentile", 99.5),
            int_in("opacity", "Opacity (%)", 85),
            sel("real", "Real liquidations (dots)", "On", &["On", "Off"]),
        ],
        vec![],
        calc(|_, p| {
            let mut r = IndResult::default();
            r.put_extra(
                "liqmap",
                json!({
                    "side": str_of(p, "side", "Both"), "leverage": str_of(p, "leverage", "Standard (5–100×)"),
                    "notional": jnum(num(p, "notional", 10000.0)), "ratio": str_of(p, "ratio", "Accounts ratio"),
                    "bias": jnum(num(p, "bias", 0.0)), "halfLife": jnum(num(p, "halfLife", 0.0)), "consume": jnum(num(p, "consume", 100.0)),
                    "rows": jnum(num(p, "rows", 800.0)), "palette": str_of(p, "palette", "Thermal"), "low": jnum(num(p, "low", 60.0)),
                    "high": jnum(num(p, "high", 99.5)), "opacity": jnum(num(p, "opacity", 85.0)), "real": str_of(p, "real", "On"),
                }),
            );
            Ok(r)
        }),
        &[],
        json!({ "drawnOnly": true }),
    ));
    // Structural liquidity (SMC / ICT): buy-side above swing highs, sell-side below swing lows, equal highs / lows,
    // previous day / week and session highs and lows, swept when the price goes through (core::liquidity_levels,
    // core::session_levels).
    l.push(def(
        "smcliq",
        "Liquidity levels (SMC)",
        FLOW,
        true,
        vec![
            sel("method", "Pivots", "Window", &["Window", "Percent", "ATR"]),
            int_in("length", "Window: bars on each side", 5),
            float_in("percent", "Percent: reversal (%)", 0.5),
            float_in("atrMult", "ATR: reversal (ATRs)", 1.5),
            sel("tolUnit", "Equal highs / lows tolerance in", "ATR", &["ATR", "Percent"]),
            float_in("tolerance", "Equal highs / lows tolerance", 0.1),
            sel("thickUnit", "Zone thickness in", "ATR", &["ATR", "Percent", "Ticks"]),
            float_in("thickness", "Zone thickness", 0.1),
            sel("sweep", "Swept by", "Wick", &["Wick", "Close"]),
            sel("detectTf", "Detection timeframe", "Chart", &["Chart", "15m", "1h", "4h", "1D", "1W"]),
            sel("periods", "Day and week levels", "On", &["On", "Off"]),
            sel("dayStart", "Day starts", "00:00 UTC", &["00:00 UTC", "17:00 New York"]),
            sel("asia", "Asia session", "Tokyo 09:00–15:00", &["Off", "Tokyo 09:00–15:00", "New York 20:00–00:00 (ICT)"]),
            sel("london", "London session", "London 08:00–16:30", &["Off", "London 08:00–16:30", "New York 02:00–05:00 (ICT)"]),
            sel("newYork", "New York session", "New York 09:30–16:00", &["Off", "New York 09:30–16:00", "New York 07:00–10:00 (ICT)"]),
            int_in("keep", "Bars shown after a sweep (greyed)", 20),
            float_in("minScore", "Minimum score shown", 1.0),
            sel("style", "Drawn as", "Zones", &["Zones", "Lines"]),
            sel("labels", "Labels", "On", &["On", "Off"]),
        ],
        vec![themed("buy", "Buy-side liquidity", "down"), themed("sell", "Sell-side liquidity", "up")],
        calc(move |_, p| {
            let mut o = Map::new();
            for k in [
                "method", "tolUnit", "thickUnit", "sweep", "detectTf", "periods", "dayStart", "asia", "london", "newYork", "style", "labels", "length", "percent", "atrMult",
                "tolerance", "thickness", "keep", "minScore",
            ] {
                o.insert(k.into(), pv(p, k));
            }
            let mut r = IndResult::default();
            r.put_extra("smcliq", Value::Object(o));
            Ok(r)
        }),
        &[],
        json!({ "drawnOnly": true }),
    ));
    // Big Trades (order flow): bubbles of large aggressive orders found in the market's trades (Binance spot and USD-M
    // perpetuals). The trades are not in the bars: calc only hands the inputs to the chart, which draws the bubbles
    // from the shared trade stream (data::trade_stream).
    l.push(def(
        "bigtrades",
        "Big Trades",
        FLOW,
        true,
        vec![
            sel("mode", "Threshold", "Auto", &["Auto", "Manual"]),
            float_in("percentile", "Auto: percentile of recent orders", 99.0),
            int_in("window", "Auto: window (minutes)", 30),
            sel("volatility", "Auto: adjust to volatility", "On", &["On", "Off"]),
            float_in("min", "Minimum volume (manual; auto while warming up)", 0.0),
            float_in("max", "Maximum volume (0 = none)", 0.0),
            int_in("aggWindow", "Grouping, ms (0 = same timestamp)", 50),
            sel("aggPrice", "Prices in one order", "Same price", &["Same price", "Sweep (several levels)"]),
            sel("shape", "Marker", "Circle", &["Circle", "Square", "Diamond", "Text"]),
            int_in("minSize", "Smallest size (px)", 8),
            int_in("maxSize", "Largest size (px)", 40),
            int_in("minOpacity", "Smallest opacity (%)", 35),
            sel("showVolume", "Volume inside large markers", "Off", &["Off", "On"]),
            sel("alert", "Alert", "Off", &["Off", "Visual", "Sound", "Sound and visual"]),
            float_in("alertFactor", "Alert: at least × the display threshold", 3.0),
        ],
        // colours only (drawnOnly: no values, so rules, alerts and "indicator on indicator" never list them)
        vec![themed("buy", "Aggressive buys", "up"), themed("sell", "Aggressive sells", "down")],
        calc(|_, p| {
            let mut r = IndResult::default();
            r.put_extra(
                "bigTrades",
                json!({
                    "mode": str_of(p, "mode", "Auto"), "percentile": jnum(num(p, "percentile", 99.0)),
                    "window": jnum(num(p, "window", 30.0)), "volatility": str_of(p, "volatility", "On"),
                    "min": jnum(num(p, "min", 0.0)), "max": jnum(num(p, "max", 0.0)), "aggWindow": jnum(num(p, "aggWindow", 50.0)),
                    "aggPrice": str_of(p, "aggPrice", "Same price"), "shape": str_of(p, "shape", "Circle"),
                    "minSize": jnum(num(p, "minSize", 8.0)), "maxSize": jnum(num(p, "maxSize", 40.0)),
                    "minOpacity": jnum(num(p, "minOpacity", 35.0)), "showVolume": str_of(p, "showVolume", "Off"),
                    "alert": str_of(p, "alert", "Off"), "alertFactor": jnum(num(p, "alertFactor", 3.0)),
                }),
            );
            Ok(r)
        }),
        &[],
        json!({ "drawnOnly": true }),
    ));
    l
}
