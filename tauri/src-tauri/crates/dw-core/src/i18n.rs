//! Interface language (settings key `ui.language`: "en" | "fr"). The French translations are the Qt Linguist files
//! (`translations/*_fr.ts`) converted to `tauri/i18n/fr.json` by `tauri/scripts/i18n.mjs`; the interface and Rust share it.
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
    code() == "fr"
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
