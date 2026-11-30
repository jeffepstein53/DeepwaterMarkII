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

/// A Qt plural text ("%n day(s)") as the Qt app shows it: in English "(s)" from the count (its core/I18n.cpp
/// translator), in French the .ts numerus form (singular for 0 and 1). i18n/fr.json keeps only the plural form, so the
/// singulars of this crate's texts are here (translations/data_fr.ts).
pub fn tn(context: &str, text: &str, n: i64) -> String {
    let fr = dw_core::i18n::tr(context, text);
    let s = if fr != text {
        match (n.abs() < 2).then(|| FR_SINGULAR.iter().find(|x| x.0 == text)).flatten() {
            Some(x) => x.1.to_string(),
            None => fr,
        }
    } else {
        text.replace("(s)", if n == 1 { "" } else { "s" })
    };
    s.replace("%n", &n.to_string())
}
const FR_SINGULAR: &[(&str, &str)] = &[
    ("footprint %1: its %n day(s)", "footprint %1 : son %n jour"),
    ("footprint %1: %n day(s) before %2", "footprint %1 : %n jour avant le %2"),
    ("the book depth: its %n day(s)", "la profondeur du carnet : son %n jour"),
    ("the open interest: its %n day(s)", "l’open interest : son %n jour"),
];

pub fn ser_f64<S: serde::Serializer>(v: &f64, s: S) -> Result<S::Ok, S::Error> {
    if v.is_finite() {
        s.serialize_f64(*v)
    } else {
        s.serialize_none()
    }
}
