//! Port of tests/charts/core/reference_tests.cpp (quant-terminal test/reference.test.js, MIT, Copyright (c) 2026 Lewis
//! Jackson). Every built-in indicator against a second, deliberately naive implementation written straight from
//! TradingView's published Pine formulas. Nothing here uses the app's helpers: every window is recomputed from scratch,
//! bar by bar, so a shared bug can't hide. Checked on the last 400 bars of real BTC daily data.
mod common;
use chrono::{Datelike, TimeZone, Utc};
use common::*;
use dw_charts::core::ind::{self, IndResult};
use dw_charts::core::{Bar, Bars, Params, Series, NAN};
use serde_json::json;
use std::collections::HashSet;
use std::sync::OnceLock;

type Out = Vec<(String, Series)>;

fn bars() -> &'static Bars {
    static B: OnceLock<Bars> = OnceLock::new();
    B.get_or_init(btc)
}
fn field(f: impl Fn(&Bar) -> f64) -> Series {
    bars().iter().map(f).collect()
}
fn nb() -> usize {
    bars().len()
}
fn o_() -> Series {
    field(|b| b.open)
}
fn h_() -> Series {
    field(|b| b.high)
}
fn l_() -> Series {
    field(|b| b.low)
}
fn c_() -> Series {
    field(|b| b.close)
}
fn v_() -> Series {
    field(|b| b.volume)
}
fn hl2() -> Series {
    field(|b| (b.high + b.low) / 2.0)
}
fn hlc3() -> Series {
    field(|b| (b.high + b.low + b.close) / 3.0)
}
fn ok(v: f64) -> bool {
    v.is_finite()
}
fn mapi(n: usize, f: impl FnMut(usize) -> f64) -> Series {
    (0..n).map(f).collect()
}
fn out(v: Vec<(&str, Series)>) -> Out {
    v.into_iter().map(|(k, s)| (k.to_string(), s)).collect()
}
fn params(v: serde_json::Value) -> Params {
    v.as_object().cloned().unwrap()
}
fn compute(id: &str, b: &[Bar], p: serde_json::Value) -> IndResult {
    ind::compute(id, b, &params(p)).unwrap()
}

// ---- naive building blocks: each one recomputes its window from scratch ----
fn win(s: &[f64], i: usize, n: usize) -> Option<&[f64]> {
    if i + 1 < n {
        None
    } else {
        Some(&s[i + 1 - n..=i])
    }
}
fn all_ok(w: Option<&[f64]>) -> bool {
    w.map(|w| w.iter().all(|v| ok(*v))).unwrap_or(false)
}
fn total(w: &[f64]) -> f64 {
    w.iter().sum()
}
fn sma(s: &[f64], n: usize) -> Series {
    mapi(s.len(), |i| {
        let w = win(s, i, n);
        if all_ok(w) {
            total(w.unwrap()) / n as f64
        } else {
            NAN
        }
    })
}
fn sum(s: &[f64], n: usize) -> Series {
    mapi(s.len(), |i| {
        let w = win(s, i, n);
        if all_ok(w) {
            total(w.unwrap())
        } else {
            NAN
        }
    })
}
fn wma(s: &[f64], n: usize) -> Series {
    mapi(s.len(), |i| {
        let w = win(s, i, n);
        if !all_ok(w) {
            return NAN;
        }
        let w = w.unwrap();
        let (mut a, mut d) = (0.0, 0.0);
        for (k, v) in w.iter().enumerate() {
            a += v * (k + 1) as f64;
            d += (k + 1) as f64;
        }
        a / d
    })
}
fn stdev(s: &[f64], n: usize) -> Series {
    mapi(s.len(), |i| {
        let w = win(s, i, n);
        if !all_ok(w) {
            return NAN;
        }
        let w = w.unwrap();
        let m = total(w) / n as f64;
        (w.iter().map(|v| (v - m) * (v - m)).sum::<f64>() / n as f64).sqrt()
    })
}
fn dev(s: &[f64], n: usize) -> Series {
    mapi(s.len(), |i| {
        let w = win(s, i, n);
        if !all_ok(w) {
            return NAN;
        }
        let w = w.unwrap();
        let m = total(w) / n as f64;
        w.iter().map(|v| (v - m).abs()).sum::<f64>() / n as f64
    })
}
fn highest(s: &[f64], n: usize) -> Series {
    mapi(s.len(), |i| {
        let w = win(s, i, n);
        if all_ok(w) {
            w.unwrap().iter().cloned().fold(f64::NEG_INFINITY, f64::max)
        } else {
            NAN
        }
    })
}
fn lowest(s: &[f64], n: usize) -> Series {
    mapi(s.len(), |i| {
        let w = win(s, i, n);
        if all_ok(w) {
            w.unwrap().iter().cloned().fold(f64::INFINITY, f64::min)
        } else {
            NAN
        }
    })
}
// Pine's ta.ema / ta.rma: seeded with an SMA of the first full window, then recursive.
fn smooth(s: &[f64], n: usize, alpha: f64) -> Series {
    let mut o = vec![NAN; s.len()];
    let mut prev = NAN;
    for i in 0..s.len() {
        if !ok(s[i]) {
            prev = NAN;
            continue;
        }
        if !ok(prev) {
            let w = win(s, i, n);
            if all_ok(w) {
                prev = total(w.unwrap()) / n as f64;
            } else {
                continue;
            }
        } else {
            prev = alpha * s[i] + (1.0 - alpha) * prev;
        }
        o[i] = prev;
    }
    o
}
fn ema(s: &[f64], n: usize) -> Series {
    smooth(s, n, 2.0 / (n as f64 + 1.0))
}
fn rma(s: &[f64], n: usize) -> Series {
    smooth(s, n, 1.0 / n as f64)
}
fn change(s: &[f64], n: usize) -> Series {
    mapi(s.len(), |i| if i >= n { s[i] - s[i - n] } else { NAN })
}
fn tr() -> Series {
    let c = c_();
    mapi(nb(), |i| {
        let b = &bars()[i];
        if i > 0 {
            (b.high - b.low).max((b.high - c[i - 1]).abs()).max((b.low - c[i - 1]).abs())
        } else {
            b.high - b.low
        }
    })
}
fn atr(n: usize) -> Series {
    rma(&tr(), n)
}
fn rsi(s: &[f64], n: usize) -> Series {
    let ch = change(s, 1);
    let u = rma(&mapi(ch.len(), |i| if ok(ch[i]) { ch[i].max(0.0) } else { NAN }), n);
    let d = rma(&mapi(ch.len(), |i| if ok(ch[i]) { (-ch[i]).max(0.0) } else { NAN }), n);
    mapi(u.len(), |i| {
        if d[i] == 0.0 {
            100.0
        } else if u[i] == 0.0 {
            0.0
        } else {
            100.0 - 100.0 / (1.0 + u[i] / d[i])
        }
    })
}
fn add(a: &[f64], b: &[f64]) -> Series {
    mapi(a.len(), |i| a[i] + b[i])
}
fn sub(a: &[f64], b: &[f64]) -> Series {
    mapi(a.len(), |i| a[i] - b[i])
}
fn mul(a: &[f64], k: f64) -> Series {
    a.iter().map(|v| v * k).collect()
}
fn js_round_ref(v: f64) -> f64 {
    (v + 0.5).floor()
}
fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        0.0
    }
}

// Chop Zone's angle in whole degrees: the EMA slope as an angle, negative when the 34 EMA is falling.
fn chop_angle() -> Series {
    let (e, hh, ll, h3) = (ema(&c_(), 34), highest(&h_(), 30), lowest(&l_(), 30), hlc3());
    mapi(nb(), |i| {
        if i == 0 {
            return NAN;
        }
        let y = ((e[i - 1] - e[i]) / h3[i]) * ((25.0 / (hh[i] - ll[i])) * ll[i]);
        let deg = js_round_ref((180.0 * y.abs().atan()) / std::f64::consts::PI);
        if y > 0.0 {
            -deg
        } else {
            deg
        }
    })
}

fn dmi_ref() -> Out {
    let up = change(&h_(), 1);
    let dn = mul(&change(&l_(), 1), -1.0);
    let pdm = mapi(up.len(), |i| if ok(up[i]) { if up[i] > dn[i] && up[i] > 0.0 { up[i] } else { 0.0 } } else { NAN });
    let mdm = mapi(dn.len(), |i| if ok(dn[i]) { if dn[i] > up[i] && dn[i] > 0.0 { dn[i] } else { 0.0 } } else { NAN });
    let t = tr();
    let trr = rma(&mapi(t.len(), |i| if i > 0 { t[i] } else { NAN }), 14);
    let (pr, mr) = (rma(&pdm, 14), rma(&mdm, 14));
    let plus = mapi(pr.len(), |i| (100.0 * pr[i]) / trr[i]);
    let minus = mapi(mr.len(), |i| (100.0 * mr[i]) / trr[i]);
    let dx = mapi(plus.len(), |i| {
        let s = plus[i] + minus[i];
        (100.0 * (plus[i] - minus[i]).abs()) / if s == 0.0 { 1.0 } else { s }
    });
    out(vec![("adx", rma(&dx, 14)), ("plus", plus), ("minus", minus)])
}
fn bbtrend_ref() -> Out {
    let band = |n: usize| {
        let (m, sd) = (sma(&c_(), n), stdev(&c_(), n));
        let u = add(&m, &mul(&sd, 2.0));
        let l = sub(&m, &mul(&sd, 2.0));
        (m, u, l)
    };
    let (sm, su, sl) = band(20);
    let (_, lu, ll) = band(50);
    out(vec![("value", mapi(sm.len(), |i| (((sl[i] - ll[i]).abs() - (su[i] - lu[i]).abs()) / sm[i]) * 100.0))])
}

// ---- TradingView's formulas, one per indicator ----
type Ref = Option<fn() -> Out>;
fn refs() -> Vec<(&'static str, Ref)> {
    vec![
        ("sma", Some(|| out(vec![("value", sma(&c_(), 20))]))),
        ("ema", Some(|| out(vec![("value", ema(&c_(), 9))]))),
        ("wma", Some(|| out(vec![("value", wma(&c_(), 20))]))),
        (
            "vwma",
            Some(|| {
                let (c, v) = (c_(), v_());
                let pv = mapi(c.len(), |i| c[i] * v[i]);
                let (a, b) = (sma(&pv, 20), sma(&v, 20));
                out(vec![("value", mapi(a.len(), |i| a[i] / b[i]))])
            }),
        ),
        ("hma", Some(|| out(vec![("value", wma(&sub(&mul(&wma(&c_(), 10), 2.0), &wma(&c_(), 20)), 20f64.sqrt().floor() as usize))]))),
        (
            "dema",
            Some(|| {
                let e = ema(&c_(), 20);
                out(vec![("value", sub(&mul(&e, 2.0), &ema(&e, 20)))])
            }),
        ),
        (
            "tema",
            Some(|| {
                let e1 = ema(&c_(), 20);
                let e2 = ema(&e1, 20);
                let e3 = ema(&e2, 20);
                out(vec![("value", add(&mul(&sub(&e1, &e2), 3.0), &e3))])
            }),
        ),
        ("smma", Some(|| out(vec![("value", rma(&c_(), 20))]))),
        (
            "alma",
            Some(|| {
                let n = 20usize;
                let (m, s) = (0.85 * (n - 1) as f64, n as f64 / 6.0);
                let c = c_();
                out(vec![(
                    "value",
                    mapi(c.len(), |i| {
                        if i + 1 < n {
                            return NAN;
                        }
                        let (mut norm, mut sm) = (0.0, 0.0);
                        for k in 0..n {
                            let w = (-((k as f64 - m) * (k as f64 - m)) / (2.0 * s * s)).exp();
                            norm += w;
                            sm += c[i - (n - 1 - k)] * w;
                        }
                        sm / norm
                    }),
                )])
            }),
        ),
        (
            "lsma",
            Some(|| {
                let c = c_();
                out(vec![(
                    "value",
                    mapi(c.len(), |i| {
                        let Some(w) = win(&c, i, 20) else { return NAN };
                        let (mx, my) = (9.5, total(w) / 20.0);
                        let (mut num, mut den) = (0.0, 0.0);
                        for (k, y) in w.iter().enumerate() {
                            num += (k as f64 - mx) * (y - my);
                            den += (k as f64 - mx) * (k as f64 - mx);
                        }
                        my + num / den * (19.0 - mx)
                    }),
                )])
            }),
        ),
        ("macross", Some(|| out(vec![("fast", ema(&c_(), 9)), ("slow", ema(&c_(), 21))]))),
        ("ribbon", Some(|| out(vec![("m20", ema(&c_(), 20)), ("m50", ema(&c_(), 50)), ("m100", ema(&c_(), 100)), ("m200", ema(&c_(), 200))]))),
        ("vwap", Some(|| out(vec![("value", hlc3())]))), // daily bars: every bar is its own session
        (
            "bb",
            Some(|| {
                let (b, sd) = (sma(&c_(), 20), stdev(&c_(), 20));
                out(vec![("upper", add(&b, &mul(&sd, 2.0))), ("basis", b.clone()), ("lower", sub(&b, &mul(&sd, 2.0)))])
            }),
        ),
        (
            "bbpb",
            Some(|| {
                let (b, sd, c) = (sma(&c_(), 20), stdev(&c_(), 20), c_());
                out(vec![("value", mapi(c.len(), |i| (c[i] - (b[i] - 2.0 * sd[i])) / (4.0 * sd[i])))])
            }),
        ),
        (
            "bbw",
            Some(|| {
                let (b, sd) = (sma(&c_(), 20), stdev(&c_(), 20));
                out(vec![("value", mapi(b.len(), |i| ((4.0 * sd[i]) / b[i]) * 100.0))])
            }),
        ),
        (
            "kc",
            Some(|| {
                let (b, a) = (ema(&c_(), 20), atr(10));
                out(vec![("upper", add(&b, &mul(&a, 2.0))), ("basis", b.clone()), ("lower", sub(&b, &mul(&a, 2.0)))])
            }),
        ),
        (
            "donchian",
            Some(|| {
                let (u, l) = (highest(&h_(), 20), lowest(&l_(), 20));
                let basis = mapi(u.len(), |i| (u[i] + l[i]) / 2.0);
                out(vec![("upper", u), ("lower", l), ("basis", basis)])
            }),
        ),
        (
            "envelope",
            Some(|| {
                let b = sma(&c_(), 20);
                out(vec![("upper", mul(&b, 1.1)), ("basis", b.clone()), ("lower", mul(&b, 0.9))])
            }),
        ),
        ("atr", Some(|| out(vec![("value", atr(14))]))),
        ("stdev", Some(|| out(vec![("value", stdev(&c_(), 20))]))),
        (
            "hv",
            Some(|| {
                let c = c_();
                out(vec![("value", mul(&stdev(&mapi(c.len(), |i| if i > 0 { (c[i] / c[i - 1]).ln() } else { NAN }), 10), 100.0 * 365f64.sqrt()))])
            }),
        ),
        (
            "rsi",
            Some(|| {
                let r = rsi(&c_(), 14);
                out(vec![("value", r.clone()), ("ma", sma(&r, 14))])
            }),
        ),
        (
            "stoch",
            Some(|| {
                let (hh, ll, c) = (highest(&h_(), 14), lowest(&l_(), 14), c_());
                let k = mapi(c.len(), |i| (100.0 * (c[i] - ll[i])) / (hh[i] - ll[i]));
                out(vec![("k", k.clone()), ("d", sma(&k, 3))])
            }),
        ),
        (
            "stochrsi",
            Some(|| {
                let r = rsi(&c_(), 14);
                let (hh, ll) = (highest(&r, 14), lowest(&r, 14));
                let raw = mapi(r.len(), |i| (100.0 * (r[i] - ll[i])) / (hh[i] - ll[i]));
                let k = sma(&raw, 3);
                out(vec![("k", k.clone()), ("d", sma(&k, 3))])
            }),
        ),
        (
            "macd",
            Some(|| {
                let m = sub(&ema(&c_(), 12), &ema(&c_(), 26));
                let s = ema(&m, 9);
                out(vec![("macd", m.clone()), ("signal", s.clone()), ("hist", sub(&m, &s))])
            }),
        ),
        (
            "cci",
            Some(|| {
                let h = hlc3();
                let (s, d) = (sma(&h, 20), dev(&h, 20));
                out(vec![("value", mapi(h.len(), |i| (h[i] - s[i]) / (0.015 * d[i])))])
            }),
        ),
        (
            "willr",
            Some(|| {
                let (hh, ll, c) = (highest(&h_(), 14), lowest(&l_(), 14), c_());
                out(vec![("value", mapi(c.len(), |i| (100.0 * (c[i] - hh[i])) / (hh[i] - ll[i])))])
            }),
        ),
        (
            "roc",
            Some(|| {
                let c = c_();
                out(vec![("value", mapi(c.len(), |i| if i >= 9 { (100.0 * (c[i] - c[i - 9])) / c[i - 9] } else { NAN }))])
            }),
        ),
        ("mom", Some(|| out(vec![("value", change(&c_(), 10))]))),
        (
            "mfi",
            Some(|| {
                let (h, v) = (hlc3(), v_());
                let ch = change(&h, 1);
                let up = sum(&mapi(h.len(), |i| if ch[i] > 0.0 { h[i] * v[i] } else if ok(ch[i]) { 0.0 } else { NAN }), 14);
                let dn = sum(&mapi(h.len(), |i| if ch[i] < 0.0 { h[i] * v[i] } else if ok(ch[i]) { 0.0 } else { NAN }), 14);
                out(vec![("value", mapi(up.len(), |i| 100.0 - 100.0 / (1.0 + up[i] / dn[i])))])
            }),
        ),
        (
            "cmo",
            Some(|| {
                let m = change(&c_(), 1);
                let s1 = sum(&mapi(m.len(), |i| if ok(m[i]) { m[i].max(0.0) } else { NAN }), 9);
                let s2 = sum(&mapi(m.len(), |i| if ok(m[i]) { (-m[i]).max(0.0) } else { NAN }), 9);
                out(vec![("value", mapi(s1.len(), |i| (100.0 * (s1[i] - s2[i])) / (s1[i] + s2[i])))])
            }),
        ),
        (
            "trix",
            Some(|| {
                let lc: Series = c_().iter().map(|c| c.ln()).collect();
                out(vec![("value", mul(&change(&ema(&ema(&ema(&lc, 18), 18), 18), 1), 10000.0))])
            }),
        ),
        ("ao", Some(|| out(vec![("value", sub(&sma(&hl2(), 5), &sma(&hl2(), 34)))]))),
        (
            "uo",
            Some(|| {
                let (c, l, h) = (c_(), l_(), h_());
                let pc = mapi(c.len(), |i| if i > 0 { c[i - 1] } else { NAN });
                // Math.min / Math.max with NaN give NaN
                let lo = mapi(l.len(), |i| if ok(pc[i]) { l[i].min(pc[i]) } else { NAN });
                let hi = mapi(h.len(), |i| if ok(pc[i]) { h[i].max(pc[i]) } else { NAN });
                let bp = mapi(c.len(), |i| c[i] - lo[i]);
                let trr = mapi(hi.len(), |i| hi[i] - lo[i]);
                let avg = |n: usize| {
                    let (a, b) = (sum(&bp, n), sum(&trr, n));
                    mapi(a.len(), |i| a[i] / b[i])
                };
                let (a7, a14, a28) = (avg(7), avg(14), avg(28));
                out(vec![("value", mapi(a7.len(), |i| (100.0 * (4.0 * a7[i] + 2.0 * a14[i] + a28[i])) / 7.0))])
            }),
        ),
        (
            "tsi",
            Some(|| {
                let pc = change(&c_(), 1);
                let ds = |s: &[f64]| ema(&ema(s, 25), 13);
                let (a, b) = (ds(&pc), ds(&pc.iter().map(|v| v.abs()).collect::<Vec<_>>()));
                let t = mapi(a.len(), |i| (100.0 * a[i]) / b[i]);
                out(vec![("value", t.clone()), ("signal", ema(&t, 13))])
            }),
        ),
        (
            "ppo",
            Some(|| {
                let (f, s) = (ema(&c_(), 12), ema(&c_(), 26));
                let v = mapi(f.len(), |i| (100.0 * (f[i] - s[i])) / s[i]);
                out(vec![("value", v.clone()), ("signal", ema(&v, 9))])
            }),
        ),
        (
            "coppock",
            Some(|| {
                let c = c_();
                let roc = |n: usize| mapi(c.len(), |i| if i >= n { (100.0 * (c[i] - c[i - n])) / c[i - n] } else { NAN });
                out(vec![("value", wma(&add(&roc(14), &roc(11)), 10))])
            }),
        ),
        (
            "elder",
            Some(|| {
                let e = ema(&c_(), 13);
                out(vec![("bull", sub(&h_(), &e)), ("bear", sub(&l_(), &e))])
            }),
        ),
        (
            "bop",
            Some(|| {
                let (c, o, h, l) = (c_(), o_(), h_(), l_());
                out(vec![("value", mapi(c.len(), |i| (c[i] - o[i]) / (h[i] - l[i])))])
            }),
        ),
        ("dmi", Some(dmi_ref)),
        ("adx", Some(|| vec![("adx".to_string(), dmi_ref()[0].1.clone())])),
        (
            "aroon",
            Some(|| {
                let (h, l) = (h_(), l_());
                let pick = |s: &[f64], better: fn(f64, f64) -> bool| {
                    mapi(s.len(), |i| {
                        let Some(w) = win(s, i, 15) else { return NAN };
                        let mut k = 0;
                        for j in 0..w.len() {
                            if better(w[j], w[k]) {
                                k = j;
                            }
                        }
                        (100.0 * k as f64) / 14.0
                    })
                };
                out(vec![("up", pick(&h, |a, b| a >= b)), ("down", pick(&l, |a, b| a <= b))])
            }),
        ),
        (
            "vortex",
            Some(|| {
                let (h, l) = (h_(), l_());
                let vmp = sum(&mapi(h.len(), |i| if i > 0 { (h[i] - l[i - 1]).abs() } else { NAN }), 14);
                let vmm = sum(&mapi(l.len(), |i| if i > 0 { (l[i] - h[i - 1]).abs() } else { NAN }), 14);
                let st = sum(&tr(), 14);
                out(vec![("plus", mapi(vmp.len(), |i| vmp[i] / st[i])), ("minus", mapi(vmm.len(), |i| vmm[i] / st[i]))])
            }),
        ),
        (
            "chop",
            Some(|| {
                let (s, hh, ll) = (sum(&tr(), 14), highest(&h_(), 14), lowest(&l_(), 14));
                out(vec![("value", mapi(s.len(), |i| (100.0 * (s[i] / (hh[i] - ll[i])).log10()) / 14f64.log10()))])
            }),
        ),
        (
            "mass",
            Some(|| {
                let span = sub(&h_(), &l_());
                let e1 = ema(&span, 9);
                let e2 = ema(&e1, 9);
                out(vec![("value", sum(&mapi(e1.len(), |i| e1[i] / e2[i]), 10))])
            }),
        ),
        ("psar", None), // matched to technicalindicators, and a step-by-step test lives in indicators.test.js
        (
            "supertrend",
            Some(|| {
                let (a, h2, c) = (atr(10), hl2(), c_());
                let (mut up, mut down) = (vec![], vec![]);
                let (mut pu, mut pl, mut pst) = (NAN, NAN, NAN);
                for i in 0..nb() {
                    if !ok(a[i]) {
                        up.push(NAN);
                        down.push(NAN);
                        continue;
                    }
                    let (mut u, mut l) = (h2[i] + 3.0 * a[i], h2[i] - 3.0 * a[i]);
                    if ok(pl) {
                        l = if l > pl || c[i - 1] < pl { l } else { pl };
                    }
                    if ok(pu) {
                        u = if u < pu || c[i - 1] > pu { u } else { pu };
                    }
                    let dir = if !ok(pst) {
                        1
                    } else if pst == pu {
                        if c[i] > u {
                            -1
                        } else {
                            1
                        }
                    } else if c[i] < l {
                        1
                    } else {
                        -1
                    };
                    let st = if dir == -1 { l } else { u };
                    up.push(if dir == -1 { st } else { NAN });
                    down.push(if dir == 1 { st } else { NAN });
                    pu = u;
                    pl = l;
                    pst = st;
                }
                out(vec![("up", up), ("down", down)])
            }),
        ),
        (
            "ichimoku",
            Some(|| {
                let mid = |n: usize| {
                    let (hh, ll) = (highest(&h_(), n), lowest(&l_(), n));
                    mapi(hh.len(), |i| (hh[i] + ll[i]) / 2.0)
                };
                out(vec![("conversion", mid(9)), ("base", mid(26))])
            }),
        ),
        (
            "pivots",
            Some(|| {
                // Daily bars, auto period = month: levels for a month come from the previous calendar month.
                let mk = |t: i64| {
                    let d = Utc.timestamp_opt(t, 0).unwrap();
                    d.year() as i64 * 12 + d.month() as i64 - 1
                };
                let keys = ["p", "r1", "s1", "r2", "s2", "r3", "s3"];
                let mut o: Vec<Series> = vec![vec![]; 7];
                for b in bars() {
                    let prev: Vec<&Bar> = bars().iter().filter(|x| mk(x.time) == mk(b.time) - 1).collect();
                    if prev.is_empty() || mk(bars()[0].time) == mk(b.time) - 1 {
                        for s in o.iter_mut() {
                            s.push(NAN);
                        }
                        continue;
                    }
                    let h = prev.iter().map(|x| x.high).fold(f64::NEG_INFINITY, f64::max);
                    let l = prev.iter().map(|x| x.low).fold(f64::INFINITY, f64::min);
                    let c = prev.last().unwrap().close;
                    let p = (h + l + c) / 3.0;
                    for (k, v) in [p, 2.0 * p - l, 2.0 * p - h, p + h - l, p - (h - l), h + 2.0 * (p - l), l - 2.0 * (h - p)].into_iter().enumerate() {
                        o[k].push(v);
                    }
                }
                keys.iter().zip(o).map(|(k, s)| (k.to_string(), s)).collect()
            }),
        ),
        ("volume", Some(|| out(vec![("value", v_()), ("ma", sma(&v_(), 20))]))),
        (
            "obv",
            Some(|| {
                let (c, v) = (c_(), v_());
                let mut s = 0.0;
                out(vec![(
                    "value",
                    mapi(c.len(), |i| {
                        s += if i == 0 {
                            0.0
                        } else if c[i] > c[i - 1] {
                            v[i]
                        } else if c[i] < c[i - 1] {
                            -v[i]
                        } else {
                            0.0
                        };
                        s
                    }),
                )])
            }),
        ),
        (
            "cmf",
            Some(|| {
                let ad = field(|b| if b.high == b.low { 0.0 } else { ((2.0 * b.close - b.low - b.high) / (b.high - b.low)) * b.volume });
                let (a, v) = (sum(&ad, 20), sum(&v_(), 20));
                out(vec![("value", mapi(a.len(), |i| a[i] / v[i]))])
            }),
        ),
        (
            "ad",
            Some(|| {
                let mut s = 0.0;
                out(vec![(
                    "value",
                    bars()
                        .iter()
                        .map(|b| {
                            s += if b.high == b.low { 0.0 } else { ((2.0 * b.close - b.low - b.high) / (b.high - b.low)) * b.volume };
                            s
                        })
                        .collect(),
                )])
            }),
        ),
        (
            "pvt",
            Some(|| {
                let (c, v) = (c_(), v_());
                let mut s = 0.0;
                out(vec![(
                    "value",
                    mapi(c.len(), |i| {
                        if i > 0 {
                            s += ((c[i] - c[i - 1]) / c[i - 1]) * v[i];
                            s
                        } else {
                            NAN
                        }
                    }),
                )])
            }),
        ),
        (
            "eom",
            Some(|| {
                let (ch, h, l, v) = (change(&hl2(), 1), h_(), l_(), v_());
                out(vec![("value", sma(&mapi(ch.len(), |i| (10000.0 * ch[i] * (h[i] - l[i])) / v[i]), 14))])
            }),
        ),
        ("patterns", None), // markers, not a series
        ("rsibars", None),  // candle colours, checked in indicators.rs
        ("vpvr", None),     // drawn by the chart
        ("markov", None),   // checked in the Markov regime test below
        ("avwap", None),    // checked in the anchored VWAP test below
        ("svp", None),      // drawn by the chart
        ("bigtrades", None),
        ("heatmap", None),
        ("liqmap", None),
        ("smcliq", None), // drawn levels from core/smc, checked in flow_levels.rs
        (
            "pdhl",
            Some(|| {
                // Daily bars, period = day: each bar shows the bar before it.
                out(vec![("high", mapi(nb(), |i| if i > 0 { bars()[i - 1].high } else { NAN })), ("low", mapi(nb(), |i| if i > 0 { bars()[i - 1].low } else { NAN }))])
            }),
        ),
        (
            "chaikinosc",
            Some(|| {
                let mut s = 0.0;
                let adl: Series = bars()
                    .iter()
                    .map(|b| {
                        s += if b.high == b.low { 0.0 } else { ((2.0 * b.close - b.low - b.high) / (b.high - b.low)) * b.volume };
                        s
                    })
                    .collect();
                out(vec![("value", sub(&ema(&adl, 3), &ema(&adl, 10)))])
            }),
        ),
        (
            "cks",
            Some(|| {
                let (a, hh, ll) = (atr(10), highest(&h_(), 10), lowest(&l_(), 10));
                let fh = mapi(hh.len(), |i| hh[i] - a[i]);
                let fl = mapi(ll.len(), |i| ll[i] + a[i]);
                out(vec![("stopShort", highest(&fh, 9)), ("stopLong", lowest(&fl, 9))])
            }),
        ),
        (
            "chopzone",
            Some(|| {
                let a = chop_angle();
                out(vec![("value", a.iter().map(|v| if ok(*v) { 1.0 } else { NAN }).collect())]) // the colours are checked below
            }),
        ),
        (
            "crsi",
            Some(|| {
                // Streak by looking back for the run of same-direction closes, rather than carrying a counter.
                let c = c_();
                let streak = mapi(c.len(), |i| {
                    let d = if i > 0 { sign(c[i] - c[i - 1]) } else { 0.0 };
                    let mut k = 0;
                    while d != 0.0 && i >= k + 1 && sign(c[i - k] - c[i - k - 1]) == d {
                        k += 1;
                    }
                    d * k as f64
                });
                let roc1 = mapi(c.len(), |i| if i > 0 { (100.0 * (c[i] - c[i - 1])) / c[i - 1] } else { NAN });
                let rank = mapi(roc1.len(), |i| {
                    if i < 100 {
                        return NAN;
                    }
                    let w = &roc1[i - 100..i];
                    if !all_ok(Some(w)) {
                        return NAN;
                    }
                    w.iter().filter(|y| **y <= roc1[i]).count() as f64
                });
                let (a, b) = (rsi(&c, 3), rsi(&streak, 2));
                out(vec![("value", mapi(c.len(), |i| (a[i] + b[i] + rank[i]) / 3.0))])
            }),
        ),
        (
            "dpo",
            Some(|| {
                let (ma, c) = (sma(&c_(), 21), c_()); // close - the average from floor(21 / 2) + 1 = 11 bars back
                out(vec![("value", mapi(c.len(), |i| if i >= 11 { c[i] - ma[i - 11] } else { NAN }))])
            }),
        ),
        (
            "efi",
            Some(|| {
                let (ch, v) = (change(&c_(), 1), v_());
                out(vec![("value", ema(&mapi(ch.len(), |i| ch[i] * v[i]), 13))])
            }),
        ),
        (
            "fisher",
            Some(|| {
                let h2 = hl2();
                let (hi, lo) = (highest(&h2, 9), lowest(&h2, 9));
                let mut fisher = vec![NAN; nb()];
                let (mut v, mut f) = (0.0f64, 0.0f64);
                for i in 0..nb() {
                    if !ok(hi[i]) {
                        continue;
                    }
                    let r = if hi[i] == lo[i] { 0.0 } else { (h2[i] - lo[i]) / (hi[i] - lo[i]) };
                    v = 0.66 * (r - 0.5) + 0.67 * v;
                    v = if v > 0.99 {
                        0.999
                    } else if v < -0.99 {
                        -0.999
                    } else {
                        v
                    };
                    f = v.atanh() + 0.5 * f; // 0.5 * ln((1 + v) / (1 - v)) is atanh(v)
                    fisher[i] = f;
                }
                let trigger = mapi(nb(), |i| if i > 0 { fisher[i - 1] } else { NAN });
                out(vec![("fisher", fisher), ("trigger", trigger)])
            }),
        ),
        (
            "kvo",
            Some(|| {
                let (ch, v) = (change(&hlc3(), 1), v_());
                let sv = mapi(ch.len(), |i| if ch[i] >= 0.0 { v[i] } else { -v[i] });
                let k = sub(&ema(&sv, 34), &ema(&sv, 55));
                out(vec![("kvo", k.clone()), ("signal", ema(&k, 13))])
            }),
        ),
        (
            "kst",
            Some(|| {
                let c = c_();
                let sr = |r: usize, s: usize| sma(&mapi(c.len(), |i| if i >= r { (100.0 * (c[i] - c[i - r])) / c[i - r] } else { NAN }), s);
                let k = add(&add(&sr(10, 10), &mul(&sr(15, 10), 2.0)), &add(&mul(&sr(20, 10), 3.0), &mul(&sr(30, 15), 4.0)));
                out(vec![("kst", k.clone()), ("signal", sma(&k, 9))])
            }),
        ),
        (
            "mcginley",
            Some(|| {
                let (e, c) = (ema(&c_(), 14), c_());
                let mut mg = NAN;
                out(vec![(
                    "value",
                    mapi(c.len(), |i| {
                        mg = if ok(mg) { mg + (c[i] - mg) / (14.0 * (c[i] / mg).powi(4)) } else { e[i] };
                        mg
                    }),
                )])
            }),
        ),
        (
            "netvol",
            Some(|| {
                let (c, v) = (c_(), v_());
                out(vec![(
                    "value",
                    mapi(c.len(), |i| {
                        if i > 0 && c[i] > c[i - 1] {
                            v[i]
                        } else if i > 0 && c[i] < c[i - 1] {
                            -v[i]
                        } else {
                            0.0
                        }
                    }),
                )])
            }),
        ),
        ("pivotshl", None), // markers, checked in the pivot high/low test below
        (
            "rvgi",
            Some(|| {
                let sw = |s: &[f64]| mapi(s.len(), |i| if i >= 3 { (s[i - 3] + 2.0 * s[i - 2] + 2.0 * s[i - 1] + s[i]) / 6.0 } else { NAN });
                let (num, den) = (sum(&sw(&sub(&c_(), &o_())), 10), sum(&sw(&sub(&h_(), &l_())), 10));
                let v = mapi(num.len(), |i| num[i] / den[i]);
                out(vec![("value", v.clone()), ("signal", sw(&v))])
            }),
        ),
        (
            "rvi",
            Some(|| {
                let (sd, ch) = (stdev(&c_(), 10), change(&c_(), 1));
                let up = ema(&mapi(ch.len(), |i| if ch[i] <= 0.0 { 0.0 } else { sd[i] }), 14);
                let dn = ema(&mapi(ch.len(), |i| if ch[i] > 0.0 { 0.0 } else { sd[i] }), 14);
                out(vec![("value", mapi(up.len(), |i| (100.0 * up[i]) / (up[i] + dn[i])))])
            }),
        ),
        (
            "rci",
            Some(|| {
                // These closes never tie inside a 9-bar window, so Spearman's 6 * sum(d^2) form is exact here.
                let c = c_();
                out(vec![(
                    "value",
                    mapi(c.len(), |i| {
                        let Some(w) = win(&c, i, 9) else { return NAN };
                        let mut d2 = 0.0;
                        for k in 0..9 {
                            let rank = 1 + w.iter().filter(|y| **y < w[k]).count() as i64;
                            d2 += ((rank - (k as i64 + 1)) * (rank - (k as i64 + 1))) as f64;
                        }
                        100.0 * (1.0 - (6.0 * d2) / (9.0 * (81.0 - 1.0)))
                    }),
                )])
            }),
        ),
        (
            "smiergodic",
            Some(|| {
                let pc = change(&c_(), 1);
                // Pine's ta.tsi(close, 5, 20): the long EMA first, then the short (PineTS, third_party/pinets; audit D19)
                let num = ema(&ema(&pc, 20), 5);
                let den = ema(&ema(&pc.iter().map(|v| v.abs()).collect::<Vec<_>>(), 20), 5);
                let smi = mapi(num.len(), |i| num[i] / den[i]);
                let signal = ema(&smi, 5);
                out(vec![("smi", smi.clone()), ("signal", signal.clone()), ("osc", sub(&smi, &signal))])
            }),
        ),
        (
            "vstop",
            Some(|| {
                let (a, c, t) = (atr(20), c_(), tr());
                let (mut up, mut down) = (vec![NAN; nb()], vec![NAN; nb()]);
                let (mut hi_c, mut lo_c, mut stop) = (c[0], c[0], NAN);
                let mut trend_up = true;
                for i in 0..nb() {
                    let m = if ok(a[i]) { 2.0 * a[i] } else { t[i] };
                    hi_c = hi_c.max(c[i]);
                    lo_c = lo_c.min(c[i]);
                    if !ok(stop) {
                        stop = c[i];
                    } else {
                        stop = if trend_up { stop.max(hi_c - m) } else { stop.min(lo_c + m) };
                    }
                    let now_up = c[i] - stop >= 0.0;
                    if now_up != trend_up {
                        hi_c = c[i];
                        lo_c = c[i];
                        stop = if now_up { hi_c - m } else { lo_c + m };
                    }
                    trend_up = now_up;
                    if trend_up {
                        up[i] = stop;
                    } else {
                        down[i] = stop;
                    }
                }
                out(vec![("up", up), ("down", down)])
            }),
        ),
        (
            "volosc",
            Some(|| {
                let (f, s) = (ema(&v_(), 5), ema(&v_(), 10));
                out(vec![("value", mapi(f.len(), |i| (100.0 * (f[i] - s[i])) / s[i]))])
            }),
        ),
        (
            "alligator",
            Some(|| {
                // Each line is drawn that many bars ahead of the bar it was computed on.
                let ahead = |s: Series, k: usize| mapi(s.len(), |i| if i >= k { s[i - k] } else { NAN });
                out(vec![("jaw", ahead(rma(&hl2(), 13), 8)), ("teeth", ahead(rma(&hl2(), 8), 5)), ("lips", ahead(rma(&hl2(), 5), 3))])
            }),
        ),
        ("fractals", None), // markers, checked in the Williams fractals test below
        ("zigzag", None),   // checked in the Zig Zag tests below
        ("twap", Some(|| out(vec![("value", field(|b| (b.open + b.high + b.low + b.close) / 4.0))]))), // daily bars: every bar is its own day
        ("bbtrend", Some(bbtrend_ref)),
        (
            "trendstrength",
            Some(|| {
                let c = c_();
                out(vec![(
                    "value",
                    mapi(c.len(), |i| {
                        let Some(w) = win(&c, i, 14) else { return NAN };
                        let (mut sx, mut sy, mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0, 0.0, 0.0);
                        for (x, y) in w.iter().enumerate() {
                            let x = x as f64;
                            sx += x;
                            sy += y;
                            sxy += x * y;
                            sxx += x * x;
                            syy += y * y;
                        }
                        (14.0 * sxy - sx * sy) / ((14.0 * sxx - sx * sx) * (14.0 * syy - sy * sy)).sqrt()
                    }),
                )])
            }),
        ),
        ("guppy", Some(|| [3, 5, 8, 10, 12, 15, 30, 35, 40, 45, 50, 60].iter().map(|n| (format!("ema{n}"), ema(&c_(), *n))).collect())),
    ]
}

// Small hand-made bars: highs and lows only matter, the rest follows from them.
fn hand(highs: &[f64], lows: &[f64]) -> Bars {
    highs
        .iter()
        .zip(lows)
        .enumerate()
        .map(|(i, (&h, &l))| Bar { time: 1700000000 + i as i64 * 86400, open: (h + l) / 2.0, high: h, low: l, close: (h + l) / 2.0, volume: 1.0 })
        .collect()
}
fn prices_to_bars(p: &[f64]) -> Bars {
    hand(p, p)
}
fn flat_bars(closes: &[f64]) -> Bars {
    closes.iter().enumerate().map(|(i, &c)| Bar { time: 1700000000 + i as i64 * 86400, open: c, high: c, low: c, close: c, volume: 1.0 }).collect()
}
fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-7 * 1f64.max(b.abs())
}
fn index_of_time(b: &[Bar], t: i64) -> i64 {
    b.iter().position(|x| x.time == t).map(|x| x as i64).unwrap_or(-1)
}
fn break_idx(r: &IndResult) -> Vec<usize> {
    r.breaks.iter().enumerate().filter(|(_, b)| **b).map(|(i, _)| i).collect()
}

#[test]
fn reference_covers_every_built_in_indicator() {
    let ids: HashSet<&str> = refs().iter().map(|r| r.0).collect();
    let missing: Vec<String> = ind::all().iter().filter(|d| !d.id.starts_with("custom:") && !ids.contains(d.id.as_str())).map(|d| d.id.clone()).collect();
    assert!(missing.is_empty(), "{missing:?}");
}

#[test]
fn reference_every_indicator_matches_tradingviews_formula_on_the_last_400_bars() {
    let n = nb();
    let mut fails = vec![];
    for (id, r) in refs() {
        let Some(r) = r else { continue };
        let ours = ind::compute(id, bars(), &Params::new()).unwrap();
        for (key, want) in r() {
            if !ours.series.contains_key(&key) {
                fails.push(format!("{id}.{key} missing"));
                continue;
            }
            let got = ours.value(&key);
            let mut compared = 0;
            for i in n - 400..n {
                if !ok(want[i]) {
                    continue;
                }
                let g = got.get(i).copied().unwrap_or(NAN);
                if !ok(g) {
                    fails.push(format!("{id}.{key}[{i}] is {g}, expected {}", want[i]));
                    break;
                }
                if (g - want[i]).abs() > 1e-7 * 1f64.max(want[i].abs()) {
                    fails.push(format!("{id}.{key}[{i}] = {g}, expected {}", want[i]));
                    break;
                }
                compared += 1;
            }
            if compared <= 100 {
                fails.push(format!("{id}.{key} only had {compared} comparable bars"));
            }
        }
    }
    assert!(fails.is_empty(), "{}", fails.join("\n"));
}

// Markov regime: states follow the trailing-return rule, odds are probabilities, and no bar uses a transition that
// hadn't happened yet.
#[test]
fn reference_markov_regime_labels_states_by_trailing_return_and_its_odds_never_look_ahead() {
    let p = json!({"lookback": 20, "threshold": 5, "minHistory": 50});
    let r = compute("markov", bars(), p.clone());
    let (state, signal, pbull, pbear) = (r.value("state"), r.value("signal"), r.value("pbull"), r.value("pbear"));
    for i in 20..nb() {
        let ret = bars()[i].close / bars()[i - 20].close - 1.0;
        assert_eq!(state[i], if ret >= 0.05 { 1.0 } else if ret <= -0.05 { -1.0 } else { 0.0 });
        if signal[i].is_finite() {
            assert!(pbull[i] >= 0.0 && pbull[i] <= 1.0 && pbear[i] >= 0.0 && pbear[i] <= 1.0);
            assert!((signal[i] - (pbull[i] - pbear[i])).abs() < 1e-12);
        }
    }
    let cut = compute("markov", &bars()[..600], p).value("signal");
    for i in 0..600 {
        if cut[i].is_finite() {
            assert!((cut[i] - signal[i]).abs() < 1e-12);
        }
    }
}

#[test]
fn reference_anchored_vwap_starts_at_the_anchor_bar_and_is_the_volume_weighted_mean_of_hlc3_from_there() {
    let a = 200;
    let anchor = bars()[a].time;
    let r = compute("avwap", bars(), json!({"anchor": anchor as f64, "source": "hlc3", "band1": 1, "band2": 2}));
    let (value, upper1, lower2) = (r.value("value"), r.value("upper1"), r.value("lower2"));
    assert!(value[..a].iter().all(|v| v.is_nan()));
    let h = |b: &Bar| (b.high + b.low + b.close) / 3.0;
    assert!((value[a] - h(&bars()[a])).abs() < 1e-9); // the anchor bar is its own price
    let (mut pv, mut pv2, mut v) = (0.0, 0.0, 0.0);
    for i in a..a + 60 {
        let b = &bars()[i];
        pv += h(b) * b.volume;
        pv2 += h(b) * h(b) * b.volume;
        v += b.volume;
        let vw = pv / v;
        let sd = (pv2 / v - vw * vw).max(0.0).sqrt();
        assert!((value[i] - vw).abs() < 1e-6 * vw);
        assert!((upper1[i] - (vw + sd)).abs() < 1e-6 * vw && (lower2[i] - (vw - 2.0 * sd)).abs() < 1e-6 * vw);
    }
    let later = compute("avwap", bars(), json!({"anchor": (bars().last().unwrap().time + 86400) as f64, "source": "hlc3", "band1": 1, "band2": 0}));
    assert!(later.value("value").iter().all(|x| x.is_nan())); // an anchor after the last bar draws nothing
    let none = compute("avwap", bars(), json!({"anchor": 0, "source": "hlc3", "band1": 0, "band2": 0}));
    let first = none.value("value").iter().position(|x| !x.is_nan()).map(|x| x as i64).unwrap_or(-1);
    assert_eq!(first, nb() as i64 - 150); // no anchor yet: starts 150 bars back
    assert!(none.value("upper1").iter().all(|x| x.is_nan())); // band 0 is off
}

#[test]
fn reference_period_key_groups_daily_bars_into_calendar_months_with_no_gaps() {
    let keys: Vec<String> = bars().iter().map(|b| ind::period_key(b.time, "month")).collect();
    let sessions = 1 + (1..keys.len()).filter(|&i| keys[i] != keys[i - 1]).count();
    assert!(sessions > 12);
    for b in bars() {
        let d = Utc.timestamp_opt(b.time, 0).unwrap();
        assert_eq!(ind::period_key(b.time, "month"), format!("{}-{}", d.year(), d.month() - 1));
        assert_eq!(ind::period_key(b.time, "day"), format!("{}-{}-{}", d.year(), d.month() - 1, d.day()));
    }
}

#[test]
fn reference_previous_day_high_low_on_intraday_bars_uses_the_whole_previous_day() {
    let t0 = 1767571200; // Date.UTC(2026, 0, 5) / 1000
    let hl = [(10.0, 5.0), (12.0, 7.0), (11.0, 6.0), (9.0, 4.0), (20.0, 15.0), (18.0, 16.0), (17.0, 14.0), (19.0, 13.0), (30.0, 25.0)];
    let six: Bars = hl.iter().enumerate().map(|(i, &(h, l))| Bar { time: t0 + i as i64 * 6 * 3600, open: l, high: h, low: l, close: h, volume: 1.0 }).collect();
    let r = compute("pdhl", &six, json!({}));
    let (high, low) = (r.value("high"), r.value("low"));
    assert!(high[..4].iter().all(|x| x.is_nan())); // nothing before day two
    assert_eq!(high[4..8], [12.0, 12.0, 12.0, 12.0]);
    assert_eq!(low[4..8], [4.0, 4.0, 4.0, 4.0]);
    assert_eq!(high[8], 20.0);
    assert_eq!(low[8], 13.0);
    assert_eq!(break_idx(&r), vec![0, 4, 8]);
    let w = compute("pdhl", &six, json!({"period": "week"}));
    assert!(w.value("high").iter().all(|x| x.is_nan())); // one week of bars has no previous week
}

#[test]
fn reference_histogram_colours_follow_their_rules() {
    let chop = compute("chopzone", bars(), json!({}));
    let ang = chop_angle();
    let want = |a: f64| -> &'static str {
        for (t, c) in [(5.0, "#26C6DA"), (3.57, "#43A047"), (2.14, "#A5D6A7"), (0.71, "#009688")] {
            if a >= t {
                return c;
            }
        }
        for (t, c) in [(-5.0, "#D50000"), (-3.57, "#E91E63"), (-2.14, "#FF6D00"), (-0.71, "#FFB74D")] {
            if a <= t {
                return c;
            }
        }
        "#FDD835"
    };
    let mut seen = HashSet::new();
    for i in 0..nb() {
        if ok(ang[i]) {
            assert_eq!(chop.colors[i], want(ang[i]), "bar {i}");
            seen.insert(chop.colors[i].clone());
        }
    }
    assert!(seen.len() >= 5); // the fixture should visit most of the palette

    let nv = compute("netvol", bars(), json!({}));
    let (c, v) = (c_(), v_());
    for i in 1..nb() {
        if c[i] == c[i - 1] {
            continue;
        }
        let rose = c[i] > c[i - 1];
        assert_eq!(nv.value("value")[i], if rose { v[i] } else { -v[i] });
        assert_eq!(nv.colors[i], if rose { "rgba(38,166,154,0.6)" } else { "rgba(239,83,80,0.6)" });
    }

    let bt = compute("bbtrend", bars(), json!({}));
    let rf = &bbtrend_ref()[0].1;
    for i in 0..nb() {
        if ok(rf[i]) {
            assert_eq!(bt.colors[i], if rf[i] >= 0.0 { "#26a69a" } else { "#ef5350" });
        }
    }
}

#[test]
fn reference_detrended_price_oscillator_centered_each_close_against_the_average_centred_on_it() {
    let (ma, c) = (sma(&c_(), 21), c_());
    let r = compute("dpo", bars(), json!({"centered": "On"})).value("value");
    let n = nb();
    assert_eq!(r.len(), n);
    for i in n - 400..n - 11 {
        assert!(near(r[i], c[i] - ma[i + 11]));
    }
    assert!(r[n - 11..].iter().all(|x| x.is_nan())); // the newest 11 bars have no average ahead of them yet
}

#[test]
fn reference_alligator_lines_run_past_the_last_bar_by_their_offsets() {
    let r = compute("alligator", bars(), json!({}));
    let n = nb();
    assert_eq!(r.extra.get("extendBars").and_then(|v| v.as_f64()), Some(8.0));
    assert_eq!(r.value("jaw").len(), n + 8);
    assert_eq!(r.value("teeth").len(), n + 5);
    assert_eq!(r.value("lips").len(), n + 3);
    for (key, len, k) in [("jaw", 13, 8), ("teeth", 8, 5), ("lips", 5, 3)] {
        let (line, got) = (rma(&hl2(), len), r.value(key));
        for j in 0..k {
            assert!(near(got[n + j], line[n - k + j]));
        }
    }
}

#[test]
fn reference_twap_averages_ohlc4_since_the_period_began_and_starts_over_each_period() {
    let t0 = 1767571200; // a Monday
    let px = [10.0, 20.0, 30.0, 40.0, 100.0, 200.0, 300.0, 400.0, 1000.0];
    let hours = [0, 6, 12, 18, 24, 30, 36, 42, 7 * 24];
    let six: Bars = px.iter().zip(hours).map(|(&p, h)| Bar { time: t0 + h * 3600, open: p, high: p, low: p, close: p, volume: 1.0 }).collect();
    let day = compute("twap", &six, json!({}));
    assert_eq!(day.value("value"), vec![10.0, 15.0, 20.0, 25.0, 100.0, 150.0, 200.0, 250.0, 1000.0]);
    assert_eq!(break_idx(&day), vec![4, 8]);
    let week = compute("twap", &six, json!({"anchor": "week"}));
    let rounded: Vec<f64> = week.value("value")[..8].iter().map(|x| (x * 1e6).round() / 1e6).collect();
    assert_eq!(rounded, vec![10.0, 15.0, 20.0, 25.0, 40.0, 66.666667, 100.0, 137.5]);
    assert_eq!(week.value("value")[8], 1000.0);
    assert_eq!(break_idx(&week), vec![8]);
    let month = compute("twap", &six, json!({"anchor": "month"}));
    assert!(near(month.value("value")[8], 2100.0 / 9.0));
    assert!(break_idx(&month).is_empty());
}

#[test]
fn reference_vwap_on_daily_bars_draws_a_joined_line_and_an_anchor_makes_it_run_over_the_week() {
    let t0 = 1767571200; // a Monday
    let daily: Bars = (0..6)
        .map(|i| {
            let p = 10.0 * (i + 1) as f64;
            Bar { time: t0 + i * 86400, open: p, high: p, low: p, close: p, volume: 1.0 }
        })
        .collect();
    let day = compute("vwap", &daily, json!({}));
    assert_eq!(day.value("value"), vec![10.0, 20.0, 30.0, 40.0, 50.0, 60.0]);
    assert!(!day.breaks.contains(&true)); // no breaks when each session is one bar
    assert_eq!(compute("vwap", &daily, json!({"anchor": "week"})).value("value"), vec![10.0, 15.0, 20.0, 25.0, 30.0, 35.0]);
    let hourly: Bars = [0, 6, 24, 30]
        .iter()
        .enumerate()
        .map(|(i, &h)| {
            let p = (i + 1) as f64;
            Bar { time: t0 + h * 3600, open: p, high: p, low: p, close: p, volume: 1.0 }
        })
        .collect();
    assert_eq!(compute("vwap", &hourly, json!({})).breaks, vec![false, false, true, false]);
}

#[test]
fn reference_pivot_points_high_low_a_bar_is_a_pivot_once_the_bars_either_side_are_lower_ties_go_to_the_earlier_bar() {
    let b = hand(&[5.0, 6.0, 9.0, 7.0, 6.0, 6.0, 8.0, 10.0, 10.0, 7.0, 7.0], &[4.0, 5.0, 8.0, 6.0, 5.0, 5.0, 7.0, 9.0, 3.0, 6.0, 6.0]);
    let got: Vec<String> =
        compute("pivotshl", &b, json!({"left": 2, "right": 2})).markers.iter().map(|m| format!("{} {} {}", index_of_time(&b, m.time), m.position, m.text)).collect();
    // bar 5 has the same low as bar 4, but the earlier bar wins; so does bar 8 with the same high as bar 7
    assert_eq!(got, vec!["2 aboveBar 9", "4 belowBar 5", "7 aboveBar 10", "8 belowBar 3"]);
    // On real data every marker is the extreme of its own window of left + right + 1 bars.
    let m = compute("pivotshl", bars(), json!({})).markers;
    assert!(m.len() > 10);
    for k in &m {
        let c = index_of_time(bars(), k.time);
        assert!(c >= 10 && c + 10 < nb() as i64); // pivots need ten bars on each side
        let w = &bars()[(c - 10) as usize..=(c + 10) as usize];
        let hi = w.iter().map(|x| x.high).fold(f64::NEG_INFINITY, f64::max);
        let lo = w.iter().map(|x| x.low).fold(f64::INFINITY, f64::min);
        assert_eq!(if k.position == "aboveBar" { hi } else { lo }, k.text.parse::<f64>().unwrap());
    }
}

#[test]
fn reference_williams_fractals_two_lower_bars_each_side_equal_bars_tolerated_on_the_older_side_only() {
    let b = hand(
        &[15.0, 16.0, 19.0, 17.0, 16.0, 16.0, 18.0, 18.0, 17.0, 16.0, 15.0, 14.0],
        &[6.0, 5.0, 4.0, 5.0, 3.0, 4.0, 5.0, 5.0, 2.0, 2.0, 4.0, 5.0],
    );
    let got: Vec<String> = compute("fractals", &b, json!({})).markers.iter().map(|m| format!("{} {} {}", index_of_time(&b, m.time), m.position, m.shape)).collect();
    // bar 6 matches bar 7's high, bar 7 still counts; bar 8 matches bar 9's low, bar 9 still counts
    assert_eq!(got, vec!["2 aboveBar arrowDown", "4 belowBar arrowUp", "7 aboveBar arrowDown", "9 belowBar arrowUp"]);
    let real = compute("fractals", bars(), json!({})).markers;
    assert!(real.len() > 50);
    for m in &real {
        assert!(index_of_time(bars(), m.time) <= nb() as i64 - 3); // the newest two bars carry no fractal
    }
}

#[test]
fn reference_zig_zag_straight_legs_between_pivots_the_last_leg_ends_at_the_latest_extreme() {
    let z = |p: &[f64], deviation: f64, depth: f64| compute("zigzag", &prices_to_bars(p), json!({"deviation": deviation, "depth": depth})).value("value");
    let same = |got: Series, want: &[f64]| {
        assert_eq!(got.len(), want.len());
        for (i, (g, w)) in got.iter().zip(want).enumerate() {
            assert!(if w.is_nan() { g.is_nan() } else { near(*g, *w) }, "bar {i}: {g}, expected {w}");
        }
    };
    let nan = NAN;
    // Pivots: high 109 (bar 3), low 94 (7), high 117 (11), then the open leg down to 99 (15).
    same(
        z(&[100.0, 102.0, 105.0, 109.0, 107.0, 103.0, 97.0, 94.0, 99.0, 105.0, 111.0, 117.0, 114.0, 108.0, 103.0, 99.0, 100.0, 101.0], 10.0, 3.0),
        &[nan, nan, nan, 109.0, 105.25, 101.5, 97.75, 94.0, 99.75, 105.5, 111.25, 117.0, 112.5, 108.0, 103.5, 99.0, nan, nan],
    );
    // A 10% swing that is too close to the last pivot is ignored with depth 3 and kept with depth 1.
    same(z(&[100.0, 120.0, 105.0, 130.0, 100.0], 10.0, 3.0), &[100.0, 110.0, 120.0, 130.0, 100.0]);
    same(z(&[100.0, 120.0, 105.0, 130.0, 100.0], 10.0, 1.0), &[100.0, 120.0, 105.0, 130.0, 100.0]);
    // Falling through the last low before a pivot can be confirmed moves that low down.
    same(z(&[100.0, 120.0, 90.0, 95.0, 100.0, 105.0], 10.0, 3.0), &[nan, nan, 90.0, 95.0, 100.0, 105.0]);
    same(z(&[100.0, 120.0, 90.0, 95.0, 100.0, 105.0], 10.0, 1.0), &[100.0, 120.0, 90.0, 95.0, 100.0, 105.0]);
    same(z(&[100.0, 80.0, 110.0, 105.0, 100.0, 95.0], 10.0, 3.0), &[nan, nan, 110.0, 105.0, 100.0, 95.0]);
    same(z(&[100.0, 80.0, 110.0, 105.0, 100.0, 95.0], 10.0, 1.0), &[100.0, 80.0, 110.0, 105.0, 100.0, 95.0]);
    same(z(&[100.0, 101.0, 102.0, 101.0, 100.0], 10.0, 3.0), &[nan, nan, nan, nan, nan]);

    // On real data the legs alternate, each is at least 5% of the pivot it leaves, and confirmed pivots sit 10+ bars apart.
    let v = compute("zigzag", bars(), json!({})).value("value");
    let n = nb();
    let first = (0..n).find(|&i| ok(v[i])).unwrap();
    let last = (0..n).rev().find(|&i| ok(v[i])).unwrap();
    let mut turns = vec![first];
    for i in first + 1..last {
        if sign(v[i] - v[i - 1]) != sign(v[i + 1] - v[i]) {
            turns.push(i);
        }
    }
    turns.push(last);
    assert!(turns.len() > 10);
    for k in 0..turns.len() - 1 {
        let (a, b) = (v[turns[k]], v[turns[k + 1]]);
        assert!((b - a).abs() / a >= 0.05 - 1e-9);
        if k + 2 < turns.len() {
            assert!(turns[k + 1] - turns[k] >= 10);
            assert_ne!(sign(b - a), sign(v[turns[k + 2]] - b));
        }
    }
}

#[test]
fn reference_fisher_transform_clamps_its_value_so_a_straight_run_settles_instead_of_blowing_up() {
    let up: Vec<f64> = (0..80).map(|i| 100.0 + i as f64).collect();
    let down: Vec<f64> = (0..80).map(|i| 200.0 - i as f64).collect();
    let limit = 2.0 * 0.999f64.atanh(); // fish = atanh(0.999) + 0.5 * fish settles at twice that
    assert!(near(compute("fisher", &prices_to_bars(&up), json!({})).value("fisher")[79], limit));
    assert!(near(compute("fisher", &prices_to_bars(&down), json!({})).value("fisher")[79], -limit));
}

#[test]
fn reference_connors_rsi_ranks_todays_move_against_the_values_at_or_below_it_like_ta_percentrank() {
    // Alternating closes repeat the same two rates of change exactly.
    let closes = [100.0, 110.0, 100.0, 110.0, 100.0, 110.0, 100.0, 110.0];
    let streak = [0.0, 1.0, -1.0, 1.0, -1.0, 1.0, -1.0, 1.0];
    let streak_closes: Vec<f64> = streak.iter().map(|s| 100.0 + s).collect();
    let crsi = compute("crsi", &flat_bars(&closes), json!({"rankLength": 2})).value("value");
    let price = compute("rsi", &flat_bars(&closes), json!({"length": 3, "maLength": 0})).value("value");
    let run = compute("rsi", &flat_bars(&streak_closes), json!({"length": 2, "maLength": 0})).value("value");
    // At bar 5 the move is +10%; the two before it are -9.09% and +10%, both at or below it: 100.
    assert!(near(3.0 * crsi[5] - price[5] - run[5], 100.0));
    assert!(near(3.0 * crsi[6] - price[6] - run[6], 50.0)); // -9.09% against +10% and -9.09%: one at or below
}

#[test]
fn reference_rank_correlation_index_gives_tied_closes_the_average_of_their_ranks() {
    // Price ranks 1, 2.5, 2.5, 4 against time ranks 1..4: r = 4.5 / sqrt(5 * 4.5) = sqrt(0.9).
    assert!(near(compute("rci", &flat_bars(&[1.0, 2.0, 2.0, 3.0]), json!({"length": 4})).value("value")[3], 100.0 * 0.9f64.sqrt()));
    assert!(near(compute("rci", &flat_bars(&[1.0, 2.0, 3.0, 4.0]), json!({"length": 4})).value("value")[3], 100.0));
    assert!(near(compute("rci", &flat_bars(&[4.0, 3.0, 2.0, 1.0]), json!({"length": 4})).value("value")[3], -100.0));
}

#[test]
fn reference_chande_kroll_stop_starts_once_both_of_its_windows_are_full() {
    let r = compute("cks", bars(), json!({})); // ATR and the 10-bar extreme need 10 bars, the stop needs 9 of those
    let first_ok = |s: Series| s.iter().position(|v| ok(*v)).map(|x| x as i64).unwrap_or(-1);
    assert_eq!(first_ok(r.value("stopShort")), 17);
    assert_eq!(first_ok(r.value("stopLong")), 17);
}
