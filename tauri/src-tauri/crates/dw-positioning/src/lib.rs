//! Services of the "positioning" domain (ported from the Qt app's src/positioning and src/banks):
//! - [`retail`]: Myfxbook community outlook with the user's own account (password sent once, never stored), recorded.
//! - [`cot`]: CFTC Commitments of Traders (Socrata), legacy + TFF / disaggregated, publication-aware pacing.
//! - [`risk`]: composite risk appetite (7 components, percentiles vs 1 year) from Yahoo daily closes.
//! - [`banks`]: bank registry (SEC EDGAR), research library (ING THINK, podcast / video feeds), forecasts and calls.
//!
//! RPC methods: see `register` (typed wrappers in ui/api/positioning.ts and ui/api/banks.ts).
pub mod banks;
pub mod cot;
pub mod cotbias;
pub mod liquidity;
pub mod retail;
pub mod regime;
pub mod risk;
pub mod text;

/// Tests run in a test profile (never the user's settings, whose language would change the texts).
#[cfg(test)]
pub(crate) fn test_env() {
    static O: std::sync::Once = std::sync::Once::new();
    O.call_once(|| std::env::set_var("DW_PROFILE", std::env::temp_dir().join(format!("dw-positioning-tests-{}", std::process::id()))));
}

use banks::{forecasts, registry, research};
use dw_core::i18n::tr;
use dw_core::{Access, Registry, Source};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

fn sources(r: &mut Registry) {
    r.source(Source {
        id: "myfxbook".into(),
        publisher: "Myfxbook community outlook".into(),
        hosts: s(&["www.myfxbook.com"]),
        access: Access::Account,
        pace_ms: 2000,
        data: "Community outlook: retail long/short %, volume, positions and average entry prices per symbol".into(),
        terms: "Myfxbook API with the user's own account (login → session); at most one outlook request per 30 minutes; data shown to the \
                account holder only, password never stored"
            .into(),
        pages: s(&["positioning/retail-sentiment", "market/markets-watch"]),
        ..Default::default()
    });
    r.source(Source {
        id: "cftc".into(),
        publisher: "U.S. Commodity Futures Trading Commission (CFTC)".into(),
        hosts: s(&["publicreporting.cftc.gov"]),
        access: Access::Keyless,
        pace_ms: 1000,
        data: "Commitments of Traders, futures only: Legacy (6dca-aqww), Traders in Financial Futures (gpe5-46if), Disaggregated (72hh-3qpy) \
               — weekly positions, changes, % of OI, traders"
            .into(),
        terms: "U.S. government work, public domain; Socrata Open Data API without app token (paced 1 req/s)".into(),
        pages: s(&["positioning/cot", "positioning/retail-sentiment", "market/markets-watch"]),
        ..Default::default()
    });
    r.source(Source {
        id: "sec-edgar".into(),
        publisher: "U.S. Securities and Exchange Commission (EDGAR XBRL API)".into(),
        hosts: s(&["data.sec.gov"]),
        access: Access::Keyless,
        pace_ms: 250,
        data: "Total assets of the systemic banks (companyconcept us-gaap/ifrs-full Assets, latest 10-K/10-Q/20-F/6-K fact)".into(),
        terms: "Public domain (US government data). SEC fair-access policy: ≤ 10 requests/s and a descriptive User-Agent; the app sends its \
                own UA (no e-mail). www.sec.gov answered 403 to that UA, data.sec.gov answers 200."
            .into(),
        pages: s(&["news/bank-research"]),
        ..Default::default()
    });
    r.source(Source {
        id: "bank-research-links".into(),
        publisher: "Banks' research home pages (links only)".into(),
        hosts: vec![],
        access: Access::Keyless,
        pace_ms: 0,
        data: "Nothing downloaded: the pages show a link that opens the bank's site in the browser".into(),
        terms: "Terms of 19 banks forbid reproduction or redistribution → links only; 9 more forbid automated access, deep links or citing → \
                not linked (see banks::all(), checked 2026-11-14)"
            .into(),
        pages: s(&["news/bank-research", "positioning/bank-positioning"]),
        ..Default::default()
    });
    r.source(Source {
        id: "ing-think".into(),
        publisher: "ING Bank N.V. (ING THINK economic research)".into(),
        hosts: s(&["think.ing.com"]),
        access: Access::Keyless,
        pace_ms: 2000,
        data: "Research notes (RSS + article listings, PDF downloads) and the monthly forecast tables (FX, rates, bonds, commodities)".into(),
        terms: "think.ing.com/about/terms-of-use: \"ING grants you the license to use, distribute, reproduce, modify, adapt, publicly perform \
                and publicly display such Content by mentioning ING Bank N.V. as copyright owner\". robots.txt allows / (only /sign-up \
                disallowed). Query-string links in its pages are crawler traps and are never followed."
            .into(),
        pages: s(&["news/bank-research", "positioning/bank-positioning"]),
        ..Default::default()
    });
    r.source(Source {
        id: "bank-podcasts".into(),
        publisher: "Podcast hosts of J.P. Morgan, Bank of America, Goldman Sachs and Morgan Stanley".into(),
        hosts: s(&["feed.podbean.com", "feeds.megaphone.fm", "rss.art19.com"]),
        access: Access::Keyless,
        pace_ms: 2000,
        data: "Episode titles, dates, short summaries and links of the banks' market podcasts (At Any Rate, Global Data Pod, Global Research \
               Unlocked, Exchanges, The Markets, Thoughts on the Market)"
            .into(),
        terms: "Public RSS feeds published for podcast apps; only what a podcast app lists is shown, the audio plays on the host".into(),
        pages: s(&["news/bank-research"]),
        ..Default::default()
    });
    r.source(Source {
        id: "bank-videos".into(),
        publisher: "YouTube channels of J.P. Morgan AM, Merrill (BofA), Goldman Sachs, Morgan Stanley".into(),
        hosts: s(&["www.youtube.com"]),
        access: Access::Keyless,
        pace_ms: 1000,
        data: "Video titles, dates and links (the channels' public Atom feeds, 15 newest; Shorts left out)".into(),
        terms: "YouTube's public channel feeds; the videos play on YouTube".into(),
        pages: s(&["news/bank-research"]),
        ..Default::default()
    });
}

// ------------------------------------------------------------------------------------------------ arguments
#[derive(Deserialize)]
struct Symbol {
    symbol: String,
}
#[derive(Deserialize)]
struct Login {
    email: String,
    password: String,
}
#[derive(Deserialize)]
struct OwnerActive {
    owner: String,
    active: bool,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct ClassArg {
    asset_class: Option<String>,
}
#[derive(Deserialize)]
struct CotArgs {
    id: String,
    #[serde(default)]
    deep: bool,
}
#[derive(Deserialize)]
struct CotPrice {
    id: String,
    /// FX markets: the unweighted currency index (true) or the future (false).
    #[serde(default)]
    index: bool,
}
#[derive(Deserialize)]
struct Id {
    id: String,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct Ttl {
    ttl: Option<u64>,
    /// wait for a fresh index rather than answer with the last one (the background daemon)
    #[serde(default)]
    wait: bool,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct BankFilter {
    systemic: Option<bool>,
    research: Option<registry::Use>,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct BankId {
    bank_id: String,
}
#[derive(Deserialize)]
struct SavePdf {
    id: String,
    dest: String,
}
#[derive(Deserialize)]
struct TypeLabel {
    r#type: String,
    #[serde(default)]
    plural: bool,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct MarketArg {
    market_id: String,
    cls: Option<forecasts::AssetClass>,
}
#[derive(Deserialize)]
struct CallsArgs {
    cls: forecasts::AssetClass,
    #[serde(default)]
    spots: HashMap<String, f64>,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct Upcoming {
    n: Option<usize>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MarketView {
    #[serde(flatten)]
    m: forecasts::Market,
    name: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct QuarterView {
    year: i32,
    q: u32,
    label: String,
    end: Option<chrono::NaiveDate>,
}

pub fn register(r: &mut Registry) {
    sources(r);
    r.on_start(retail::start);

    // ---------------------------------------------------------------- retail (Myfxbook)
    r.method("retail.state", |_: Value| async {
        let v = retail::view();
        let mut j = serde_json::to_value(v)?;
        j["email"] = json!(retail::email());
        Ok(j)
    });
    r.method("retail.history", |a: Symbol| async move { Ok(retail::history(&a.symbol)) });
    r.method("retail.login", |a: Login| async move {
        // the password lives only for this call: never stored, never logged
        retail::login(&a.email, &a.password).await;
        Ok(())
    });
    r.method("retail.logout", |_: Value| async {
        retail::logout().await;
        Ok(())
    });
    r.method("retail.refresh", |_: Value| async {
        retail::refresh().await;
        Ok(())
    });
    r.method("retail.setActive", |a: OwnerActive| async move {
        retail::set_active(&a.owner, a.active);
        Ok(())
    });

    // ---------------------------------------------------------------- COT (CFTC)
    r.method("cot.markets", |a: ClassArg| async move {
        Ok(match a.asset_class {
            Some(c) => cot::markets_of(&c).into_iter().cloned().collect::<Vec<_>>(),
            None => cot::MARKETS.to_vec(),
        })
    });
    r.method("cot.history", |a: CotArgs| async move { Ok(cot::history(&a.id, a.deep).await) });
    r.method("cot.price", |a: CotPrice| async move { Ok(cot::price(&a.id, a.index).await) });
    r.method("cot.cached",|a: Id| async move { Ok(cot::cached_history(&a.id)) });
    r.method("cot.due", |a: Id| async move { Ok(cot::due(&a.id)) });
    r.method("cot.marketForSymbol", |a: Symbol| async move { Ok(cot::market_for_symbol(&a.symbol).cloned()) });

    // ---------------------------------------------------------------- risk index
    r.method("risk.index", |a: Ttl| async move { Ok(risk::index(a.ttl.unwrap_or(1800), a.wait).await) });
    r.method("risk.current", |_: Value| async { Ok(risk::current().map(|d| serde_json::to_value(d).unwrap_or_default()).or_else(|| risk::snapshot())) });
    // the regime bias (a widget): the composite's regime and each major's measured sensitivity to it
    r.method("bias.liquidity", |a: Value| async move { Ok(liquidity::state(a["force"].as_bool().unwrap_or(false))) });
    r.method("bias.positioning", |a: Value| async move { Ok(cotbias::state(a["force"].as_bool().unwrap_or(false))) });
    r.method("risk.regime", |a: Ttl| async move { Ok(regime::load(a.ttl.unwrap_or(1800)).await) });
    r.method("risk.inputs", |_: Value| async { Ok(risk::INPUTS.to_vec()) });

    // ---------------------------------------------------------------- banks registry (SEC EDGAR)
    r.method("banks.list", |a: BankFilter| async move {
        Ok(registry::all()
            .iter()
            .filter(|b| a.systemic.map(|s| b.systemic == s).unwrap_or(true) && a.research.map(|u| b.research == u).unwrap_or(true))
            .map(registry::view)
            .collect::<Vec<_>>())
    });
    r.method("banks.bank", |a: Id| async move { Ok(registry::bank(&a.id).map(registry::view)) });
    r.method("banks.assets", |_: Value| async {
        registry::refresh_assets();
        Ok(json!({ "source": registry::ASSETS_SOURCE, "assets": registry::assets() }))
    });
    r.method("banks.filings", |_: Value| async {
        registry::refresh_filings();
        Ok(registry::filings())
    });

    // ---------------------------------------------------------------- research library
    r.method("research.refresh", |_: Value| async {
        research::refresh();
        Ok(())
    });
    r.method("research.notes", |a: BankId| async move { Ok(research::notes(&a.bank_id)) });
    r.method("research.note", |a: Id| async move { Ok(research::note(&a.id)) });
    r.method("research.info", |_: Value| async { Ok(research::info()) });
    r.method("research.fetchPdf", |a: Id| async move {
        let (file, error) = research::fetch_pdf(&a.id).await;
        Ok(json!({ "file": file, "error": error }))
    });
    r.method("research.pdfData", |a: Id| async move { research::pdf_data(&a.id).await });
    // iOS (the Qt app's banks::pdf::print under TARGET_OS_IPHONE, QDesktopServices::openUrl of the file): the system
    // print sheet and viewer, where the webview's window.print() and opening a path do nothing. False elsewhere.
    r.method("research.print", |a: Id| async move {
        let (file, _) = research::fetch_pdf(&a.id).await;
        Ok(!file.is_empty() && dw_ios_platform::print(std::path::Path::new(&file)))
    });
    r.method("research.preview", |a: Id| async move {
        let (file, _) = research::fetch_pdf(&a.id).await;
        Ok(!file.is_empty() && dw_ios_platform::preview(std::path::Path::new(&file)))
    });
    r.method("research.savePdf", |a: SavePdf| async move { research::save_pdf(&a.id, &a.dest).await });
    r.method("research.typeLabel", |a: TypeLabel| async move { Ok(research::type_label(&a.r#type, a.plural)) });

    // ---------------------------------------------------------------- forecasts and calls
    r.method("forecasts.refresh", |_: Value| async {
        forecasts::refresh().await;
        Ok(json!({ "loaded": forecasts::loaded(), "error": forecasts::error() }))
    });
    r.method("forecasts.state", |_: Value| async {
        Ok(json!({ "loaded": forecasts::loaded(), "error": forecasts::error(), "banksIncluded": forecasts::banks_included() }))
    });
    r.method("forecasts.classes", |_: Value| async {
        Ok(forecasts::CLASSES
            .iter()
            .map(|c| {
                json!({ "cls": c, "name": forecasts::class_name(*c), "subtitle": forecasts::class_subtitle(*c), "threshold": forecasts::class_threshold(*c),
                        "universe": forecasts::markets_of(*c).len() })
            })
            .collect::<Vec<_>>())
    });
    r.method("forecasts.markets", |a: MarketArg| async move {
        Ok(forecasts::markets()
            .iter()
            .filter(|m| a.cls.map(|c| m.cls == c).unwrap_or(true))
            .map(|m| MarketView { name: tr("banks", &m.display), m: m.clone() })
            .collect::<Vec<_>>())
    });
    r.method("forecasts.get", |a: MarketArg| async move { Ok(forecasts::forecasts(&a.market_id)) });
    r.method("forecasts.banksFor", |a: MarketArg| async move { Ok(forecasts::banks_for(&a.market_id)) });
    r.method("forecasts.calls", |a: CallsArgs| async move { Ok(forecasts::calls(a.cls, &a.spots)) });
    r.method("forecasts.summary", |a: CallsArgs| async move { Ok(forecasts::summary_of(a.cls, &forecasts::calls(a.cls, &a.spots))) });
    r.method("forecasts.spotSymbols", |_: Value| async { Ok(forecasts::spot_symbols()) });
    r.method("forecasts.fxPairs", |_: Value| async { Ok(forecasts::fx_pairs()) });
    r.method("forecasts.upcoming", |a: Upcoming| async move {
        Ok(forecasts::Quarter::upcoming(a.n.unwrap_or(6), chrono::Local::now().date_naive())
            .into_iter()
            .map(|q| QuarterView { year: q.year, q: q.q, label: q.label(), end: q.end() })
            .collect::<Vec<_>>())
    });
}
