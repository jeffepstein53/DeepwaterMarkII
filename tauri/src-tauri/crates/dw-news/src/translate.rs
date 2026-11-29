//! On-device EN→FR translation of headlines and article text (the Qt app's news::Translate, Apple's Translation
//! framework through the `dw-translate` Swift helper). Not ported yet: the same API answers "unavailable" (pages keep
//! the English text and say so). Translations the Qt app cached (`paths::cache("news")/translate-en-fr.json`, a list
//! of [en, fr] pairs) are still served by `cached`.
use dw_core::i18n::tr;
use dw_core::paths;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslateState {
    /// "Starting" | "Ready" | "MissingPack" | "Unsupported" | "NoHelper" | "Failed"; "NoHelper" here.
    pub state: &'static str,
    /// One line for tooltips / captions, in the interface language.
    pub text: String,
    /// False: pages keep the toggle on EN.
    pub usable: bool,
    pub available: bool,
}

pub fn state() -> TranslateState {
    TranslateState {
        state: "NoHelper",
        text: tr("news", "Translation helper (dw-translate) missing from the app. Showing the original English."),
        usable: false,
        available: false,
    }
}

fn cache() -> &'static HashMap<String, String> {
    static C: OnceLock<HashMap<String, String>> = OnceLock::new();
    C.get_or_init(|| {
        let mut m = HashMap::new();
        let Ok(b) = std::fs::read(paths::cache("news").join("translate-en-fr.json")) else { return m };
        match serde_json::from_slice::<serde_json::Value>(&b).unwrap_or_default() {
            serde_json::Value::Array(a) => {
                for p in a {
                    if let (Some(en), Some(fr)) = (p.get(0).and_then(|x| x.as_str()), p.get(1).and_then(|x| x.as_str())) {
                        m.insert(en.to_string(), fr.to_string());
                    }
                }
            }
            serde_json::Value::Object(o) => {
                for (k, v) in o {
                    if let Some(fr) = v.as_str() {
                        m.insert(k, fr.to_string());
                    }
                }
            }
            _ => {}
        }
        m
    })
}

/// The cached translation of each text ("" when not translated).
pub fn cached(texts: &[String]) -> Vec<String> {
    texts.iter().map(|t| cache().get(t.trim()).cloned().unwrap_or_default()).collect()
}

/// Translate each text into `lang`: the originals while no translator runs (the Qt app's behaviour without its helper).
pub fn translate(texts: &[String], _lang: &str) -> Vec<String> {
    texts.iter().map(|t| cache().get(t.trim()).cloned().unwrap_or_else(|| t.clone())).collect()
}
