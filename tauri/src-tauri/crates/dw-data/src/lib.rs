//! Services of the "data" domain (ported from the Qt app's src/macrodata and src/technicaldata):
//! - [`macrodata`]: every economic fact Deepwater records, real or forecast, linked in chains per indicator
//!   (<data>/macro-data/macro-data.sqlite), filled from the other domains (dw-economy, dw-news, dw-positioning, Yahoo).
//! - [`technicaldata`]: market bars of the recorded pairs on chosen timeframes, their indicators for machine learning
//!   (Charts' engine), the footprint / book depth / open interest archives (<data>/technical-data/technical-data.sqlite).
//! RPC methods `macrodata.*` and `technicaldata.*` (typed wrappers: ui/api/macrodata.ts, ui/api/technicaldata.ts);
//! events `macrodata` { kind: changed | monthly | progress | finished } and `technicaldata` { kind, market, tf }.
pub mod macrodata;
pub mod technicaldata;

use dw_core::Registry;

pub fn register(r: &mut Registry) {
    macrodata::register(r);
    technicaldata::register(r);
}

/// 1234567 → "1,234,567" (numbers keep the English format in both languages)
pub fn fmt_int(n: i64) -> String {
    let s = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 {
        format!("-{out}")
    } else {
        out
    }
}

/// A Qt plural text ("%n day(s)"): its translation with %n filled (English keeps the "(s)" as the Qt app shows it).
pub fn tn(context: &str, text: &str, n: i64) -> String {
    dw_core::i18n::tr(context, text).replace("%n", &n.to_string())
}

pub fn ser_f64<S: serde::Serializer>(v: &f64, s: S) -> Result<S::Ok, S::Error> {
    if v.is_finite() {
        s.serialize_f64(*v)
    } else {
        s.serialize_none()
    }
}
