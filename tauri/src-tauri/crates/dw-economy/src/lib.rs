//! Services of the "economy" domain, ported from the Qt app's src/macro and src/fundamental: the 82-economy registry,
//! the macro store (BIS, OECD, World Bank, ECB, Eurostat, BoC, SNB, e-Stat and the statistics offices), the eight central
//! banks with their market-implied odds, the yield curves, the key-figure cross-checks and the fundamental scoring.
//! Also Economy › Activity's industrial activity from space ([`activity`]: NO2 from Sentinel-5P, Copernicus) and the Rail
//! Freight widget's rail freight by country and by goods ([`rail`]).
//! Typed wrappers: ui/api/{macro,rates,centralbanks,fundamental,activity,rail}.ts.
pub mod activity;
pub mod banks;
pub mod bias;
pub mod carry;
pub mod curves;
pub mod cycle;
pub mod databento;
pub mod fundamental;
pub mod keyfigures;
pub mod national;
pub mod ocr;
pub mod rail;
pub mod ratetables;
pub mod registry;
pub mod solver;
pub mod store;
pub mod util;
pub mod valuation;
pub mod xlsx;

use dw_core::Registry;
use serde::{Deserialize, Serialize};
use serde_json::Value as J;
use store::Ind;

#[derive(Deserialize, Default)]
struct GroupArg {
    group: Option<registry::Group>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SeriesArg {
    iso2: String,
    ind: Ind,
    #[serde(default)]
    raw: bool,
    #[serde(default)]
    deep: bool,
}
#[derive(Deserialize)]
struct Iso {
    iso2: String,
}
#[derive(Deserialize)]
struct Ccy {
    ccy: String,
}
#[derive(Deserialize, Default)]
struct Deep {
    #[serde(default)]
    deep: bool,
}
#[derive(Deserialize)]
struct IndArg {
    ind: Ind,
}
#[derive(Deserialize)]
struct FormatArg {
    ind: Ind,
    value: Option<f64>,
}
#[derive(Deserialize)]
struct KeyArg {
    key: String,
}
#[derive(Deserialize)]
struct OwnerActive {
    owner: String,
    active: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MaxAge {
    max_age_sec: Option<i64>,
}
#[derive(Deserialize)]
struct En {
    en: String,
}
#[derive(Deserialize)]
struct Pair {
    a: String,
    b: String,
}
#[derive(Deserialize)]
struct CheckArg {
    ccy: String,
    figure: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GroupView {
    group: registry::Group,
    label: String,
    count: usize,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SnapshotRow {
    iso2: String,
    latest: store::Latest,
    value_text: String,
    period_text: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Checks {
    items: Vec<keyfigures::ItemView>,
    summary: keyfigures::Summary,
    checked_at: chrono::DateTime<chrono::Utc>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FundamentalView {
    inputs: Vec<fundamental::Inputs>,
    scores: Vec<fundamental::Score>,
    ready: bool,
    status: String,
    metas: &'static [fundamental::CurrencyMeta],
    columns: Vec<String>,
}

pub fn register(r: &mut Registry) {
    activity::register(r);
    rail::register(r);
    store::register_sources(r);
    banks::register_sources(r);
    curves::register_sources(r);
    databento::register(r);
    valuation::register(r);

    // ---------------------------------------------------------------------------------------- registry
    r.method("macro.economies", |a: GroupArg| async move {
        Ok(match a.group {
            Some(g) => registry::registry(g).into_iter().map(registry::view).collect::<Vec<_>>(),
            None => registry::economies().iter().map(registry::view).collect(),
        })
    });
    r.method("macro.groups", |_: J| async {
        Ok(registry::GROUPS.iter().map(|g| GroupView { group: *g, label: registry::group_label(*g), count: registry::registry(*g).len() }).collect::<Vec<_>>())
    });
    r.method("macro.economy", |a: Iso| async move { Ok(registry::economy(&a.iso2).map(registry::view)) });
    r.method("macro.watchlist", |_: J| async { Ok(registry::watchlist()) });
    r.method("macro.toggleWatch", |a: Iso| async move { Ok(registry::toggle_watch(&a.iso2)) });

    // ---------------------------------------------------------------------------------------- macro store
    r.method("macro.ensure", |a: Deep| async move {
        store::ensure_loaded(a.deep);
        Ok(store::status(a.deep))
    });
    r.method("macro.status", |a: Deep| async move { Ok(store::status(a.deep)) });
    r.method("macro.series", |a: SeriesArg| async move {
        store::ensure_loaded(a.deep);
        Ok(store::with(a.deep, |s| if a.raw { s.raw_series(&a.iso2, a.ind) } else { s.series(&a.iso2, a.ind) }))
    });
    r.method("macro.latest", |a: SeriesArg| async move {
        store::ensure_loaded(false);
        Ok(store::with(false, |s| s.latest(&a.iso2, a.ind)))
    });
    r.method("macro.otherReadings", |a: SeriesArg| async move { Ok(store::with(false, |s| s.other_readings(&a.iso2, a.ind))) });
    r.method("macro.policyRate", |a: Iso| async move {
        store::ensure_loaded(false);
        Ok(store::with(false, |s| s.policy_rate(&a.iso2)))
    });
    r.method("macro.forCurrency", |a: Ccy| async move {
        store::ensure_loaded(false);
        Ok(store::with(false, |s| s.for_currency(&a.ccy)))
    });
    r.method("macro.sheet", |a: Iso| async move {
        store::ensure_loaded(false);
        Ok(store::sheet(&a.iso2))
    });
    r.method("macro.snapshot", |a: IndArg| async move {
        store::ensure_loaded(false);
        Ok(store::with(false, |s| {
            registry::economies()
                .iter()
                .map(|e| {
                    let latest = s.latest(e.iso2, a.ind);
                    SnapshotRow { iso2: e.iso2.into(), value_text: store::format_value(a.ind, latest.value), period_text: store::format_period(latest.period, latest.freq), latest }
                })
                .collect::<Vec<_>>()
        }))
    });
    r.method("macro.info", |a: IndArg| async move { Ok(store::info(a.ind)) });
    r.method("macro.infos", |_: J| async { Ok(store::ALL_IND.iter().map(|i| store::info(*i)).collect::<Vec<_>>()) });
    r.method("macro.formatValue", |a: FormatArg| async move { Ok(store::format_value(a.ind, a.value.unwrap_or(f64::NAN))) });
    r.method("macro.yieldCurve", |a: Iso| async move { Ok(curves::curve(&a.iso2).await) });

    // ---------------------------------------------------------------------------------------- central banks
    r.method("centralbanks.list", |_: J| async {
        banks::ensure_loaded();
        Ok(banks::shown())
    });
    // the loaders started or kept to their paces, with no answer (the app's background keeps the odds fresh with it)
    r.method("centralbanks.ensure", |_: J| async {
        banks::ensure_loaded();
        Ok(())
    });
    r.method("centralbanks.get", |a: KeyArg| async move {
        banks::ensure_loaded();
        Ok(banks::shown_one(&a.key))
    });
    r.method("centralbanks.setActive", |a: OwnerActive| async move {
        banks::set_active(&a.owner, a.active);
        Ok(())
    });
    r.method("centralbanks.refreshOdds", |a: MaxAge| async move {
        banks::refresh_odds(a.max_age_sec.unwrap_or(300));
        Ok(())
    });
    r.method("centralbanks.polymarket", |_: J| async {
        let (ok, status) = banks::polymarket();
        Ok(serde_json::json!({ "reachable": ok, "status": status }))
    });
    r.method("centralbanks.decisionText", |a: En| async move { Ok(banks::decision_text_shown(&a.en)) });

    // ---------------------------------------------------------------------------------------- key figures
    r.method("checks.list", |_: J| async {
        let items = tokio::task::spawn_blocking(keyfigures::compute).await?;
        Ok(Checks { summary: keyfigures::summary(&items), items: items.iter().map(keyfigures::view).collect(), checked_at: chrono::Utc::now() })
    });
    // the names the app shell's watchdog and Sources › Data check read (dw-app)
    r.method("checks.items", |_: J| async {
        let items = tokio::task::spawn_blocking(keyfigures::compute).await?;
        Ok(items.iter().map(keyfigures::view).collect::<Vec<_>>())
    });
    r.method("checks.summary", |_: J| async {
        let items = tokio::task::spawn_blocking(keyfigures::compute).await?;
        Ok(keyfigures::summary(&items))
    });
    r.method("checks.loading", |_: J| async { Ok(store::store().lock().loading()) });
    r.method("checks.item", |a: CheckArg| async move {
        let items = tokio::task::spawn_blocking(keyfigures::compute).await?;
        Ok(items.iter().find(|i| i.ccy == a.ccy && i.figure == a.figure).map(keyfigures::view))
    });

    // ---------------------------------------------------------------------------------------- biases (widgets)
    r.method("bias.monetary", |_: J| async { Ok(tokio::task::spawn_blocking(bias::monetary).await?) });
    r.method("bias.surprise", |_: J| async { Ok(tokio::task::spawn_blocking(bias::surprise).await?) });
    r.method("bias.valuation", |a: J| async move { Ok(valuation::state(a["force"].as_bool().unwrap_or(false))) });
    r.method("bias.cycle", |a: J| async move { Ok(cycle::state(a["force"].as_bool().unwrap_or(false))) });
    r.method("bias.carry", |a: J| async move { Ok(carry::state(a["force"].as_bool().unwrap_or(false))) });

    // ---------------------------------------------------------------------------------------- fundamental
    r.method("fundamental.scores", |_: J| async {
        banks::ensure_loaded();
        let (inputs, ready, status) = fundamental::inputs();
        Ok(FundamentalView {
            scores: fundamental::score_all(&inputs),
            inputs,
            ready,
            status,
            metas: fundamental::CURRENCIES,
            columns: fundamental::COLUMNS.iter().map(|c| dw_core::i18n::tr("seasonal", c)).collect(),
        })
    });
    r.method("fundamental.compare", |a: Pair| async move {
        let (inputs, _, _) = fundamental::inputs();
        let (x, y) = (inputs.iter().find(|i| i.ccy == a.a), inputs.iter().find(|i| i.ccy == a.b));
        Ok(match (x, y) {
            (Some(x), Some(y)) => Some(fundamental::compare(x, y)),
            _ => None,
        })
    });
    r.method("fundamental.read", |a: Ccy| async move {
        let (inputs, _, _) = fundamental::inputs();
        let scores = fundamental::score_all(&inputs);
        Ok(match (inputs.iter().find(|i| i.ccy == a.ccy), scores.iter().find(|s| s.ccy == a.ccy)) {
            (Some(i), Some(s)) => Some(fundamental::automated_read(i, s)),
            _ => None,
        })
    });
}
