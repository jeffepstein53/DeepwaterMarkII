//! Interface language (settings key `ui.language`: "en" | "fr"). The French texts are in `tauri/i18n/fr.json` (the source;
//! new ones go in `tauri/i18n/fr-tauri.json`, merged by `tauri/scripts/i18n.mjs`); the interface and Rust share it.
//! `tr("news", "Calendar")` → "Calendrier" in French, the English text otherwise. `%1`, `%2` … are filled by `trf`.
use serde_json::Value;
use std::collections::HashMap;
use std::sync::OnceLock;

static FR_JSON: &str = include_str!("../../../../i18n/fr.json");

fn fr() -> &'static HashMap<String, HashMap<String, String>> {
    static M: OnceLock<HashMap<String, HashMap<String, String>>> = OnceLock::new();
    M.get_or_init(|| serde_json::from_str(FR_JSON).unwrap_or_default())
}

pub fn code() -> String {
    let c = crate::settings::string("ui.language", "en");
    if c == "fr" { c } else { "en".into() }
}
pub fn is_french() -> bool {
    !ENGLISH.try_with(|_| ()).is_ok() && code() == "fr"
}

tokio::task_local! {
    /// Set while an AI tool runs: what a model reads is English whatever the interface language (dates, periods,
    /// labels the services build with `tr`), so a French interface does not leak French into the tools' answers.
    static ENGLISH: ();
}

/// Runs `f` with every `tr` / `is_french` of its task answering in English (tasks it spawns are not covered).
pub async fn english<F: std::future::Future>(f: F) -> F::Output {
    ENGLISH.scope((), f).await
}

/// The text in the interface language (context = the Qt translation context, e.g. "news", "nav", "global").
pub fn tr(context: &str, text: &str) -> String {
    if !is_french() {
        return text.to_string();
    }
    fr().get(context).and_then(|m| m.get(text)).filter(|t| !t.is_empty()).cloned().unwrap_or_else(|| text.to_string())
}

/// `tr` then `%1`, `%2` … replaced by `args` (Qt's QString::arg order).
pub fn trf(context: &str, text: &str, args: &[&str]) -> String {
    fill(&tr(context, text), args)
}

/// A Qt plural text ("%n source(s)", translate(…, n)) with %n the count: English resolves "(s)" from it ("1 source",
/// "3 sources", the Qt app's EnglishPlurals), French takes the singular form for 0 and 1 (the .ts numerus forms).
pub fn trn(context: &str, text: &str, n: i64) -> String {
    let fr_text = is_french()
        .then(|| {
            let m = fr().get(context)?;
            let one = if n.abs() <= 1 { m.get(&format!("{text}\u{5}one")).filter(|t| !t.is_empty()) } else { None };
            one.or_else(|| m.get(text).filter(|t| !t.is_empty())).cloned()
        })
        .flatten();
    let s = fr_text.unwrap_or_else(|| text.replace("(s)", if n == 1 { "" } else { "s" }));
    s.replace("%n", &n.to_string())
}

pub fn fill(t: &str, args: &[&str]) -> String {
    let mut s = t.to_string();
    for (i, a) in args.iter().enumerate().rev() {
        s = s.replace(&format!("%{}", i + 1), a);
    }
    s
}

pub fn all_json() -> Value {
    serde_json::from_str(FR_JSON).unwrap_or(Value::Null)
}

#[cfg(test)]
mod tests {
    #[test]
    fn plurals_in_both_languages() {
        crate::settings::set_value("ui.language", serde_json::json!("en"));
        assert_eq!(super::trn("sources", "%n source(s)", 1), "1 source");
        assert_eq!(super::trn("sources", "%n source(s)", 3), "3 sources");
        assert_eq!(super::trn("sources", "%n source(s)", 0), "0 sources");
        crate::settings::set_value("ui.language", serde_json::json!("fr"));
        assert_eq!(super::trn("sources", "%n source(s)", 1), "1 source");
        assert_eq!(super::trn("sources", "%n source(s)", 0), "0 source");
        assert_eq!(super::trn("sources", "%n source(s)", 4), "4 sources");
        crate::settings::set_value("ui.language", serde_json::json!("en"));
    }
}
