# Cross vs Qt: Economy, Positioning, Account (read-only audit, 2026-11-22)

Qt = <deepwater> (main). Cross = branch Cross, worktree cross-wt/cross. Nothing was built or launched; the comparison comes from reading the code. Status: ✅ same, ⚠️ different (how), ❌ missing.

## Verdicts
- **Economy › Macro**: complete. Same data sets, URLs, TTLs and fallbacks; same registry, globe, Asset File tabs and detail view. Differences: themes, page state on tab switch, the `<datalist>` compare box, drag zoom mouse-only, a few screenshot hooks.
- **Economy › Rates**: complete, with one data gap. RBA and RBNZ have no market odds in Cross: there is no FinancialJuice wire reading and no OCR. Qt has these odds on macOS and iOS (on Windows it shows none either). Themes are not applied to the canvas body.
- **Positioning › Retail Sentiment / COT / Bank Positioning / Risk Sentiment**: complete in panels, columns, sources and settings. The gaps are themes (COT and Risk are almost all canvas), page state, missing COT and Retail screenshot hooks, and a second copy of the Yahoo parsing in risk.rs.
- **Account › Track Record**: nearly complete. Journal format, importers and bridge sync are line-for-line ports. Missing: native file and folder dialogs, themes, page state, a contains-match instrument combo.
- **Account › Risk Calculator**: complete (maths in Rust, with tests). Missing: themes and the light-theme glow; typed levels are lost on tab switch.

## Top gaps across the eight pages (ranked)
1. **Themes do not reach canvases, inline colours or SVG**, on all eight pages (no themeColor()/onThemeChange under src/pages/{economy,positioning,account}; app/appearance.ts:4-13 rewrites only stylesheets). Qt maps every colour through theme::map. — medium (about 15 files).
2. **RBA / RBNZ odds** (Rates, and Overview / Fundamental heatmap through banks): no wire hook, no OCR (banks/pricing.rs:767-822 vs CentralBanksMore.cpp:348-487). — medium-large (platform OCR, or a pure-Rust OCR, plus parseFj).
3. **Page state lost on tab switch** (App.tsx:38-44 mounts only the current page): open Asset File, selected bank, Retail modal, FX overlay, COT toggles, Track Record filters and sort, Risk Calculator levels, scroll. — medium, app-wide (keep visited pages mounted and hidden, as Qt's QStackedWidget does).
4. **No native file or folder dialogs** in Track Record: the bridge folder must be typed or picked from candidates, the bridge files are always saved to Documents/Deepwater bridge, and the statement picker forgets the last folder. — small-medium (a dialog plugin).
5. **`<datalist>` combos** (Macro compare, trade-form instrument): matching and popup depend on the WebView and are weak on iOS. — small.
6. **No preload** of Macro / Rates data after launch (Qt kPreloadPages, MainWindow.cpp:123). — small.
7. **Missing screenshot / test hooks**: DW_MACRO_SCROLL/HOVER/HOOK_DELAY, DW_RATES_HOVER/HOOK_DELAY, all four DW_COT_*, DW_RETAIL_HOVER/SCROLL, DW_CLICK/HOVER/GRAB_MODAL; DW_RC_* read from env rather than URL parameters. — small.
8. Small items: drag zoom mouse-only (Asset File), risk.rs has its own Yahoo fetch and parse, light-theme glow ÷3 (Risk Calculator), smooth wheel scroll and focus ring (cosmetic).

The known gaps the porters noted, checked:
- **Macro deep history (Cross from 2000 only):** real, but it affects only Data › Macro data (macrodata/importer.rs:11-15). The Economy pages read from 2000 in both apps.
- **"BIS month via removal":** also importer-side (`bis_months`), not on these pages.
- **"Daily bars fetched by the page itself":** on these pages the nearest case is risk.rs fetching and parsing Yahoo daily bars itself instead of using quotes::candles (gap 8). Retail and Bank Positioning candles go through their services.

## Economy › Macro

Note on scope: the rebuilt Qt app has no separate "Countries" or "Indicators" views under Economy (src/pages/economy holds only MacroPage, AssetFile, GlobeWidget, EcoKit, RatesPage; DW_PAGE registers only `economy/macro` and `economy/rates`). The Macro page's "sections" are the registry's 7 group tabs and the Asset File's 4 dashboard tabs + per-indicator detail view; that is what is audited. (TE-style Countries/Indicators tables were in the old Mark I app.)

Paths: Qt = <deepwater>/src/…; Cross = cross-wt/cross/… (src/pages/economy/macro/, src-tauri/src/services/).

| Item | Qt | Cross | Status |
|---|---|---|---|
| Top bar: globe icon, blinking dot, "GLOBAL ASSET NETWORK — LIVE SURVEILLANCE" + caret, coverage pill "• N ECONOMIES · N MONTHLY · N LIVE FEEDS" + tooltip; phone = pill only | pages/economy/MacroPage.cpp:39-79 | MacroRegistry.tsx:169-187, MacroPage.tsx:154-155 | ✅ (blink by CSS animation) |
| Coverage counts (monthly = Inflation/Unemployment/Policy/BusinessConf monthly; live = BIS daily or followed bank; euro members once) | macro/MacroStore.cpp:467-479 | services/macro.rs:627-647 | ✅ (Cross counts `!e.bank.is_empty()` instead of asking CentralBanks; same 8 codes) |
| Registry header "ASSET REGISTRY", caret, row count | MacroPage.cpp:158-165 | MacroRegistry.tsx:73-80 | ✅ |
| 7 tabs ★ G20 / AMERICA / EUROPE / AFRICA / ASIA / OCEANIA / ☆ WATCH, widths from labels, phone 30 px targets | MacroPage.cpp:127-139, macro/Registry.cpp groupLabel | MacroRegistry.tsx:10-57 | ✅ |
| Tab remembered in `economy.macro.registryGroup` (0–6) | MacroPage.cpp:88,119-123 | MacroPage.tsx:21,57-60,100-103 | ✅ |
| G20 order (23), regions in table order, Oceania alphabetical, WATCH = user order | Registry.cpp:107-128 | services/registry.rs:215-237 | ✅ |
| Row: index, flag, name (elided, translated), ☆/★ watchlist toggle with tooltip, rate badge (bank / BIS / WB dim), live rows tinted | MacroPage.cpp:176-213 | MacroRegistry.tsx:92-120 | ✅ (Qt shows the outline ☆ only on hover; Cross button always present — check visually) |
| Empty-watchlist message | MacroPage.cpp:214-218 | MacroRegistry.tsx:122-126 | ✅ |
| Row hover → globe highlight (euro area lights members) + fly-to; click opens Asset File | MacroPage.cpp:393-406 | MacroPage.tsx:105-120, MacroRegistry.tsx:100-101 | ✅ (hover mouse-only; tap opens) |
| Scrolling: wheel, thin thumb + bottom fade; touch = kinetic QScroller | MacroPage.cpp:89-101,219-230,261-282 | MacroRegistry.tsx:61-69,128 | ⚠️ native overflow scroll + fade; no custom 2 px thumb (OS scrollbar instead) |
| Large windows: registry drawn at scale k = sqrt(W/1600) ∈ [1, 460/338] | MacroPage.cpp:105-107,473-480 | MacroPage.tsx:144-152, MacroRegistry.tsx:72 (CSS `zoom`) | ✅ |
| Bottom controls: reset view, LIVE FEED / MONTHLY / ANNUAL toggles (phone ×1.3, 30 px) | MacroPage.cpp:294-354 | MacroRegistry.tsx:135-166 | ✅ |
| Cadence filter: live = bank or BIS series; monthly = monthly CPI; else annual | MacroPage.cpp:432-443 | MacroPage.tsx:79-88, macro.rs:651-662 | ✅ (Cross re-filters when data arrives; Qt only on toggle/group change) |
| ☆ WATCH tints listed countries on the globe (alpha 90, euro members too) | MacroPage.cpp:444-451 | MacroPage.tsx:89-98 | ✅ |
| Globe: dot-matrix Earth, halo, auto-rotate 4.5°/s at 10 fps, holds 2.5 s after interaction and while a country is shown, stops when hidden | GlobeWidget.cpp:150-167,238-239 | MacroGlobe.tsx:1-20,289-317,365-368 | ✅ |
| Globe drag rotates; hover outlines country + name label at the pointer (registry name in UI language); click opens | GlobeWidget.cpp:174-235,241-283 | MacroGlobe.tsx:375-444 | ✅ |
| Globe right-click menu: Add/Remove %1 from the watchlist, Open %1 | MacroPage.cpp:408-420 | MacroPage.tsx:124-132,213-224; MacroGlobe.tsx:387-392 | ✅ + long-press on touch (Qt iOS has no equivalent) |
| Phone layout (ui::compact < 760): globe on top (0.93 W, ≥260), controls under it, registry below | MacroPage.cpp:457-472 | MacroPage.tsx:135-143 | ✅ |
| Asset File header: ASSET FILE + caret, flag, long name, close ✕, Esc closes / leaves detail | AssetFile.cpp:331-357,1070-1073 | AssetFile.tsx:399,501-528 | ✅ |
| SUMMARY: policy rate (bank name, value, BIS/PUBLIC FEED · time, AS OF · source, "NO POLICY-RATE SERIES…" / LOADING) | AssetFile.cpp:392-420 | AssetFile.tsx:559-620 | ✅ |
| Sovereign curve panel: US Treasury / ECB YC / MoF JGB (+history file) / BoC Valet / BoE gilts; OECD 3M+10Y fallback labelled monthly; hover tooltip; "Loading curve…" / "No sovereign curve…" | macro/YieldCurves.cpp:18-226, AssetFile.cpp:421-478 | services/macro/curves.rs:134-320, AssetFile.tsx:621-667 | ✅ same URLs and TTLs (3 h, JGB history 24 h) |
| MACRO DASHBOARD tabs MAIN INDICATOR / PRICES / GROWTH / LABOUR with the same rows and fallbacks (stale > 2 y → fallback) | AssetFile.cpp:132-166 | AssetFile.tsx:24-46,335-345 | ✅ |
| Indicator table: TREND sparkline, LATEST + arrow, PRIOR, PERIOD, ANNUAL tag, "loading…" / "no free official series", footnote; phone two-line rows | AssetFile.cpp:479-614 | AssetFile.tsx:668-760 | ✅ |
| ADVANCED: long-run cards ×10 with 5Y/10Y/20Y/MAX range; 5 cols ≥1150, 4 below, 1–2 on phones | AssetFile.cpp:358-391,615-690 | AssetFile.tsx:42,94-110,529-558,761-817 | ✅ |
| Detail view: ← BACK, head line (value, arrow, Prior, Period · Next release —), ranges 3Y/5Y/10Y/MAX, STANDARD DEVIATIONS (μ ±1σ ±2σ), FORECAST disabled with tooltip, BAR/AREA | AssetFile.cpp:691-800,941-950,1019-1022 | AssetFile.tsx:420-435,818-864 | ✅ |
| Compare with… (QCompleter, case-insensitive, match *contains*), Enter picks, clearing removes, Ctrl+K focuses | AssetFile.cpp:87-115 | AssetFile.tsx:399-400,440-457 | ⚠️ HTML `<datalist>`: filtering (prefix vs contains) and the suggestion popup depend on the WebView (WKWebView / WebView2 / WebKitGTK / Android WebView); behaviour not guaranteed equal |
| Drag across the chart to zoom, double-click resets, drag hint (desktop) | AssetFile.cpp:1042-1066,776 | AssetFile.tsx:458-488 | ⚠️ drag zoom only for `pointerType === "mouse"` (Qt also zooms from a pen/touch-screen press on desktop); same on phones (finger scrolls) |
| Chart hover tooltip, compare legend, caption (wrapped on phones, full text as tooltip), source line | AssetFile.cpp:820-1000 | AssetFile.tsx:865-1024 | ✅ |
| RECORDED HISTORY table PERIOD / ACTUAL / CHANGE | AssetFile.cpp:806-830 | AssetFile.tsx:1025-1059 | ✅ |
| Live refresh while open (MacroStore::updated, YieldCurves::updated) | AssetFile.cpp:117-128 | AssetFile.tsx:323-325,358 (macro-changed, macro-curve-changed) | ✅ |
| Data sets: BIS CBPOL M/D, WS_LONG_CPI; OECD QNA/LFS/CLI/FINMARK; WB ×9; core CPI (OECD M+Q, ECB+Eurostat, BoC, SNB, e-Stat with key) + retail y/y | MacroStore.cpp:266-302,481-642 | macro.rs:259-521 | ✅ identical URLs, TTLs (BIS d 3 h, others 24 h, WB 7 d), refresh periods (3/12/24 h), 5-min retry, Accept-Language trap |
| Fed upper bound (+0.125 since 2008-12-16), euro area XM/EA20 mapping, duplicate-date drop | MacroStore.cpp:68-129 | macro/parse.rs | ✅ (read in parse.rs headers; not line-diffed) |
| Policy rate = bank feed › BIS daily › BIS monthly; series extended with the feed's month | MacroStore.cpp:394-447 | macro.rs:540-616 | ✅ |
| Sources declared: bis, oecd, worldbank, eurostat, estat (key), ustreasury, mof-japan — same ids, paces, terms, pages | MacroStore.cpp:23-41, YieldCurves.cpp:18-23 | macro.rs:763-803 | ✅ |
| OECD error page served with 200 | MacroStore.cpp:364-369 (fails, cache kept) | macro.rs:396-409 (fails and invalidates cache) | ⚠️ Cross better (retry really re-asks) |
| Deep history store (MacroStore::deep, no start dates) | MacroStore.h:117-127 | — | ❌ but used only by Data › Macro data (macrodata/importer.rs:11-15 says so); the Economy pages read from 2000 in both apps → no gap on this page |
| Preload after launch (kPreloadPages: economy/macro, economy/rates) | app/MainWindow.cpp:123, MacroPage.cpp:501 | — (data starts on first `macro_overview` call) | ⚠️ first visit slower |
| Page state across tab switches (open Asset File, detail view, compare, scroll) | widgets stay alive | src/app/App.tsx:38-44 renders only the current page (`<Page key={id}>`) | ⚠️ state lost when leaving the tab (app-wide behaviour) |
| Test hooks DW_MACRO_COUNTRY / DETAIL / TAB / GROUP | MacroPage.cpp:503-514 | MacroPage.tsx:9-10,41-46,158-210 (?macro-…) | ✅ |
| Test hooks DW_MACRO_SCROLL, DW_MACRO_HOVER, DW_MACRO_HOOK_DELAY | MacroPage.cpp:515-535 | — | ❌ (screenshot aids only) |
| Translation context "economy", same English strings | throughout | t("economy", …) throughout | ✅ |
| Themes: every painted colour goes through theme::map (C("#…")) | MacroPage.cpp:35, AssetFile.cpp, GlobeWidget.cpp:208-226 | src/app/appearance.ts:4-13 (only stylesheets are rewritten); MacroGlobe.tsx / AssetFile.tsx canvases and inline SVG strokes use literal Deepwater colours; no themeColor / onThemeChange in src/pages/economy | ⚠️ globe, curve, detail chart, sparklines and icons stay in Deepwater colours under the other 10 themes (light ones included); the CSS-drawn parts do follow |

## Economy › Rates

| Item | Qt | Cross | Status |
|---|---|---|---|
| Framed panel, drag handle, "INTEREST RATE PROBABILITY", 6 icons with tooltips; only collapse works | pages/economy/RatesPage.cpp:969-1022 | rates/RatesPage.tsx:20-28,197-267 | ✅ |
| Top: live dot, NEXT-MEETING OVERVIEW · 8 CENTRAL BANKS, 4 cards PRICED TO HIKE/HOLD/CUT, MEETING THIS WEEK + "Counted over…" tooltips; phones 2×2 | RatesPage.cpp:158-204 | rates/body.ts:126-165 | ✅ |
| Bank table BANK / RATE (since/as of) / NEXT MEETING (in %1d, today, unverified-date tooltip) / IMPL BP (+1w) / CUT / HOLD / HIKE / BIAS, NO FEED pill, row click selects; phone two bands | RatesPage.cpp:205-320,321-445 | body.ts:166-232,233-392 | ✅ |
| TERMINAL DATA: Implied curve, Implied points, Next meeting probability (animated crosshair), Odds evolution (KEY DATA toggle, meeting chips, legend, crosshair + tooltip, day ticks) | RatesPage.cpp:477-742, 44-58 | body.ts:393-672 (anim 503-511) | ✅ |
| Two columns from 1380 px, panels grow to 560 px, content capped at 2400 px | RatesPage.cpp:72-103 | body.ts:61-95 | ✅ |
| POLYMARKET panels (probe only: NOT WIRED / UNREACHABLE + status) | RatesPage.cpp:743-758, CentralBanks.cpp:917 | body.ts:673-693, services/banks.rs:962 | ✅ |
| COMMITTEES & VOTES: bank · committee, head, meeting, decision, vote (+unanimous), dissent (tooltip), Official ↗ link (web only); phone blocks | RatesPage.cpp:759-899 | body.ts:694-860; RatesPage.tsx:32-39,189 | ✅ |
| Decisions: Fed FOMC statements (press_monetary RSS), BoE MPS (news RSS), others derived from BIS daily; 6 h refresh, 3 h / 7 d TTL | CentralBanks.cpp:754-915 | services/rates.rs:1-16,173-212,373-420,499-690 | ✅ |
| Rates feeds: BIS daily 8 banks, NY Fed EFFR, ECB DFR + €STR, BoE IADB, BoC Valet, SNB; Fed schedule page; meetings.json | CentralBanks.cpp:300-520 | banks.rs:628-960 | ✅ same URLs and TTLs |
| Pricing: Fed ZQ (Yahoo, hourly), ECB €STR futures, BoC CRA (Montréal Ex.), BoE OIS zip/xlsx, BoJ JPX TONA + BoJ API, SNB Eurex SARON; refresh 15/60/60/120/120/120 min; snapshot files odds-*.json (120 d) | CentralBanks.cpp:324-342,622-752; CentralBanksMore.cpp:112-330 | banks.rs:403-450; banks/pricing.rs:36-765 | ✅ |
| RBA / RBNZ odds: FinancialJuice "Interest Rate Probabilities" pictures from the wire (7 days), og:image → on-device OCR (Apple Vision) → validated table saved in fj-tables.json | CentralBanksMore.cpp:348-487, macro/Ocr.mm; NonApple.cpp:15-17 (Windows: empty → no odds) | banks/pricing.rs:767-822 | ❌ Cross never reads the wire nor OCRs: RBA/RBNZ are unpriced unless an old fj-tables.json exists; note text is a Cross-only string ("…which this build does not have yet") — regression vs Qt macOS/iOS, equal to Qt Windows |
| Hover tooltips (infos), hand cursor; finger: tap selects, second tap shows tooltip, tap elsewhere shows tip + moves crosshair | RatesPage.cpp:921-943 | RatesPage.tsx:152-195 | ✅ (finger behaviour is Cross-specific, fine) |
| Live updates (CentralBanks::updated), 500 ms blink | RatesPage.cpp:961-963 | RatesPage.tsx:100-128 (banks-changed / rates-changed) | ✅ |
| Selected bank / chip / KEY DATA kept while the app runs | RatesBody members | body.ts (instance per mount) | ⚠️ reset to FED when the tab is left (App.tsx renders only the current page) |
| Themes (theme::map on every colour) | RatesPage.cpp:28 (C() = theme::map) throughout | body.ts / paint.ts paint literal colours on the canvas, RatesPage.tsx SVG chrome literal; no themeColor | ⚠️ the whole Rates body stays in Deepwater colours under other themes |
| Language change rebuilds bank texts (retranslate) | CentralBanks.cpp:270 | Txt values translated in the UI (lib/txt.ts) | ✅ |
| Test hooks DW_RATES_BANK, DW_RATES_SCROLL | RatesPage.cpp:1029-1031 | RatesPage.tsx:100-104 | ✅ |
| Test hooks DW_RATES_HOVER, DW_RATES_HOOK_DELAY | RatesPage.cpp:1032-1044 | — | ❌ (screenshot aids) |
| Preload after launch | MainWindow.cpp:123 | — (Overview's central_banks call starts banks; rates decisions start on first rates_view) | ⚠️ |

### Economy gaps, ranked
1. RBA / RBNZ market odds absent (no FinancialJuice wire reading, no OCR) — medium-large: needs a pure-Rust OCR (or platform OCR per target: Vision on Apple, Windows.Media.Ocr, ML Kit on Android) plus porting parseFj + the wire hook. Qt has it on macOS and iOS only.
2. Themes not applied to canvases / inline SVG (whole Rates body, globe, Asset File charts) — medium: route the painters' colours through themeColor() and repaint on dw-theme-changed.
3. Page state lost on tab switch (open Asset File / detail / compare / selected bank) — medium, app-wide (keep pages mounted or persist state).
4. No preload of Macro / Rates data after launch — small.
5. Compare-with box relies on `<datalist>` (contains-matching and popup differ per WebView, weak on iOS) — small: a small custom suggestion list.
6. Drag zoom mouse-only (pen / touch-screen laptops cannot zoom) — small.
7. Missing hooks DW_MACRO_SCROLL/HOVER/HOOK_DELAY, DW_RATES_HOVER/HOOK_DELAY — small (test tooling).
8. Registry scroll thumb: OS scrollbar instead of the 2 px painted thumb — cosmetic.


Paths: Qt = <deepwater>/src/…; Cross = cross-wt/cross/… (src/pages/positioning/…, src-tauri/src/services/…).
Method: Qt pages and their services read in full (Retail.cpp, Cot.cpp, RiskIndex.cpp, Forecasts.cpp, CotPage.cpp, RetailSentimentPage.cpp, BankPositioningPage.cpp, plus the relevant parts of RetailModal, CotPanels, ForecastOverlay, RiskSentimentPage, PosKit). Their Cross counterparts were read the same way. Pixel-level painting was not compared line by line.

## Positioning — cross-cutting (all four pages)

| Item | Qt | Cross | Status |
|---|---|---|---|
| Page lifetime | MainWindow.cpp:143-160: a visited page stays alive in the QStackedWidget (scroll, filter text, open modal/overlay, toggles kept across tab switches) | src/app/App.tsx:38-44: `<Page key={id}>`, only the current page is mounted | ⚠️ leaving a tab loses scroll position, the Retail filter text, an open Retail modal or FX overlay, the COT EN/FR and Unweighted/Futures choices, and Bank Positioning's DESK / ALL CALLS view. Data still comes back from the services' memory caches |
| Themes (11) | every colour goes through theme::map (PosKit.h:21-43, all paints) | src/app/appearance.ts:5-13: only *stylesheet* literals are rewritten; inline styles, SVG fill and canvases need themeColor(). No positioning file calls it (grep themeColor in pages/positioning → 0; 41 literal canvas fillStyle/strokeStyle) | ❌ with a non-Deepwater theme: COT (almost all canvas), Risk Sentiment (all canvas), the Retail modal canvases, KPI value colours (inline) and the Bank Positioning SVG icons and texture stay in Deepwater colours |
| Translation | QCoreApplication::translate("positioning"/"banks", …) | t("positioning"/"banks", …) with the same English strings; spot-checked against src/i18n/fr.json: every positioning string found, including the long Bank notes | ✅ |
| Page registration / service init | DW_PAGE ×4 | registry.tsx:56-63; services/mod.rs:56,66-68; lib.rs:104-124 | ✅ |
| Platform split | no Q_OS_ / mobile #ifdef in src/pages/positioning, src/positioning, banks/Forecasts | no cfg gating in retail/cot/forecasts/risk | ✅ same on every platform (nothing is desktop-only here) |
| Test hooks | DW_* env | Rust env (Retail) or URL params (Bank, Risk) | ⚠️ see each page; COT has none |

## Positioning › Retail Sentiment

| Item | Qt | Cross | Status |
|---|---|---|---|
| Source declaration myfxbook (Account, 2000 ms, terms, pages) | positioning/Retail.cpp:21-26 | services/retail.rs:121-132 | ✅ identical |
| Login (GET email+password, percent-encoded, no cache, priority), error messages | Retail.cpp:130-154 | retail.rs:262-294 | ✅ |
| Logout (session cleared, logout.json fire-and-forget) | Retail.cpp:156-166 | retail.rs:296-309 | ✅ |
| Outlook request: at most once per 30 min, myfxbookLastRequest (ISO or epoch s/ms), 60 s check timer only while active | Retail.cpp:97-128,168-196 | retail.rs:142-149,207-245,311-349 | ✅ |
| Session expiry: a "session" message clears the session → Expired | Retail.cpp:188,202-206 | retail.rs:329-332 (model::parse) | ✅ |
| Recordings outlook-YYYY-MM.jsonl, 60 days in memory, read off the main thread, merged with answers that came in meanwhile | Retail.cpp:226-275 | retail.rs:152-175,351-369 | ✅ |
| 24H Δ (nearest recording within ±3 h, rounded long %) + tooltip text | RetailSentimentPage.cpp:719-725, Retail.cpp:303-317 | retail.rs:436-451 (computed in Rust); RetailSentimentPage.tsx:406-409 | ✅ |
| Fixture hook DW_MYFXBOOK_FIXTURE / DW_MYFXBOOK_STATE (test profile only) | Retail.cpp:89-90,277-301 | retail.rs:133-136,177-199 | ✅ |
| Title bar (users icon, pulsing dot, block cursor) + connection badge (4 states, click = log out / show login) | RetailSentimentPage.cpp:47-68,409-412,448-452,623-632 | PosKit.tsx:22-34; RetailSentimentPage.tsx:215-222,383-386,440-449 | ✅ (pulse and cursor are CSS animations, not the 15 fps ticker) |
| 6 KPI cards (crowded long/short ≥65 %, most crowded, tracked positions, crowd lean bar), 6/3/2 columns, tooltips | RetailSentimentPage.cpp:71-152,688-704 | RetailSentimentPage.tsx:49-127 | ✅ |
| Filter box, categories All/FX/Commodities/Crypto, sort Majors/Extreme/Active/A-Z (NaN last), Custom list menu + "custom only" | :414-447,663-686,706-748 | :396-436,235-259,487-497,582-597 | ✅ |
| Settings positioning.retail.category / sort / custom / customOnly | :440-444,665-683 | :351-354,464-465,589-593 | ✅ (the JSON settings file; see "could not establish" on migration) |
| Table: groups FX/Commodities/Crypto/Indices/Other with counts; columns SYMBOL, bar, LONG, SHORT, 24H Δ, POSITIONS, STATUS; responsive column rules | :178-331 | :28-46,130-212 | ✅ |
| Row hover + click opens the modal | :255-263 | :194; RetailSentiment.css:137 | ✅ |
| Login card: normal 500×300 / flat compact / phone; password cleared after use; Enter submits; focus only when the card appears; CLOSE only when data exist | :334-403,453-458,484-528,613-621 | :262-312,469-485 | ✅ |
| Footer: time, NO DATA / DELAYED / TEST FIXTURE badges with tooltips; "%n snapshot(s)…" note while the history is shorter than 20 h | :641-659 | :450-462 | ✅ |
| 30 s clock refresh while shown; active owner on show/hide | :461-463,610-611 | :345-365 | ✅ |
| Phone mode (<760 px or <420 px tall): one scrolling page, badge moved into the page, finger-sized controls | :530-608 | :500-561 | ✅ |
| Modal: header (symbol, full name, status badge, ×), Esc / click outside closes | RetailModal.cpp:459-519 | RetailModal.tsx:402-408,525-533 | ✅ |
| Modal chart: 6 ranges 5D…1Y (Yahoo 1h/1d), FX daily open = previous close, visible count, 0.5 s skeleton, late answers dropped, crosshair + OHLC legend, local clock UTC±h | RetailModal.cpp:101-144,466-472,558-596; CandleChart.cpp | retail.rs:498-545; RetailModal.tsx:263-314,416-440; CandleChart.tsx | ✅ |
| Modal live quote (quote hub, this symbol only, stops when hidden) | RetailModal.cpp:474-478,510-529 | retail.rs:575-588; RetailModal.tsx:380-386 | ✅ |
| Modal panels: chips (avg entries, last), 3D pie, 13 statistics with "computed by Deepwater" tooltip, history / volume / position / CFTC open interest (26 weeks), narrative, footnote | RetailModal.cpp:200-455,531-542 | RetailModal.tsx:40-200,320-346,482-561; retail.rs:595-621 | ✅ |
| Test hooks DW_RETAIL_OPEN, DW_RETAIL_LOGIN | RetailSentimentPage.cpp:465-470 | retail.rs:623-634; RetailSentimentPage.tsx:355-360 | ✅ |
| Test hooks DW_RETAIL_HOVER (list or modal chart), DW_RETAIL_SCROLL (modal) | RetailSentimentPage.cpp:467-481; RetailModal.cpp:598-603 | none | ❌ (screenshot hooks only) |

## Positioning › COT

| Item | Qt | Cross | Status |
|---|---|---|---|
| Source cftc (Keyless, 1000 ms, terms, pages) | positioning/Cot.cpp:14-19 | services/cot.rs:26-39 | ✅ |
| Datasets 6dca-aqww + gpe5-46if / 72hh-3qpy, field lists, $select incl. :created_at, window starts on the 1st of the month 62 months back, $limit 2000 | Cot.cpp:26-121 | cot/model.rs:431-499; test cot.rs:170-178 | ✅ |
| Cache: HTTP TTL 6 h, 45 s timeout; memory 6 h, only complete histories kept; merged waiters; partial → warning | Cot.cpp:211-290 | cot.rs:71-131 | ✅ |
| Deep history (since 1986, 24 h, 120 s, limit 5000) for Data imports | Cot.cpp:99-109,209 | cot.rs:62-64 | ✅ |
| Catalogue: 23 markets (codes, futures tickers, flags, report type) | Cot.cpp:151-179 | cot/model.rs:163-187 | ✅ |
| marketForSymbol (XAU/XAG/BTC/WTI, USD pairs only) | Cot.cpp:189-201 | model.rs:209; test cot.rs:209-214 | ✅ |
| Header "COT Advanced" + subtitle + CURRENCIES/COMMODITIES/INDICES | CotPage.cpp:30-70 | CotPage.tsx:107-140 | ✅ |
| Market buttons with flags; range 6M/1Y/2Y/3Y (26/52/104/156 weeks) | CotPage.cpp:73-143,266-268,349 | CotPage.tsx:143-196,25 | ✅ |
| Settings positioning.cot.class/market/range/category; fallback USD/fx | CotPage.cpp:276-286,290-292,364,378 | CotPage.tsx:222-242,271-281,311,330 | ✅ |
| Layout: 3 summary panels + 2 advanced columns ≥1320 px; one column below; phone <520 px; ×1.35 growth above 1600 px | CotPage.cpp:175-243 | CotPage.tsx:41-104 | ✅ |
| Price panel: unweighted index (geometric mean of 7 USD legs, FX open = previous close, session day, 100 = first day) or continuous future; Unweighted/Futures toggle (not saved); decimals rule; note | CotPage.cpp:419-493; CotPanels.cpp:78 | services/cot/price.rs; CotPage.tsx:255-269; CotPanels.tsx:205-253 | ✅ |
| Split panel (category selector, hover tooltip box), donut, 3 net charts, 2 report tables (phone two-line rows), 2 sector panels, 2 stats panels | CotPanels.cpp (whole) | CotPanels.tsx:308-640 | ✅ (the read was not checked pixel by pixel) |
| Automated read EN/FR (rule-based), starts in the interface language, toggle not saved, grows with its text | CotPanels.cpp:631; CotPage.cpp:281 | cot.ts:185-275; CotPanels.tsx:640; CotPage.tsx:217,341 | ✅ |
| Panel header tooltips (full title + subtitle) | CotPanels.cpp:49-52 | CotPanels.tsx:65,244,364,405 | ✅ |
| Error / partial / stale message beside SUMMARY | CotPage.cpp:387-389,249-255 | CotPage.tsx:292-294,323-327 | ✅ |
| Footer: release time from :created_at, else Friday 15:30 ET; OFFICIAL badge with tooltip | CotPage.cpp:407-416 | CotPage.tsx:298-302,345-348 | ✅ |
| Reload on show when the history failed, is partial or older than 6 h | CotPage.cpp:351-357 | CotPage.tsx:248-253 (fetched on mount; the service cache answers) | ✅ in effect, since a page is remounted on every visit |
| Phone mode: header and markets inside the scroll, wrapped buttons | CotPage.cpp:319-347 | CotPage.tsx:284-320 | ✅ |
| Test hooks DW_COT_MARKET, DW_COT_SCROLL, DW_COT_HOVER, DW_COT_LANG | CotPage.cpp:282-310 | none | ❌ |

## Positioning › Bank Positioning

| Item | Qt | Cross | Status |
|---|---|---|---|
| Source ing-think (declared once, shared with Bank Research) | banks/Research.cpp | services/forecasts.rs:48-60 | ✅ |
| ING tables: think.ing.com/forecasts/, 6 h TTL, h2 + "Last updated", FX / Commodities / Bonds, name→id maps, error "no table recognised" | banks/Forecasts.cpp:131-282 | forecasts.rs:139-166; forecasts/ing.rs | ✅ |
| Universe (52 markets, spot symbols, copper $/lb→$/t), class thresholds, quarters (current + next 4 + Q4 two years ahead) | Forecasts.cpp:14-125 | forecasts/model.rs | ✅ (not compared row by row) |
| Calls / summaries vs spot from the quote hub, 300 ms throttle, quotes only while shown | BankPositioningPage.cpp:82-86,198-227 | forecasts.rs:208-310; BankPositioningPage.tsx:116-135 | ✅ |
| Header: icon, short/long title (<1200 px), title tooltip when short, blinking cursor, FX BANK FORECASTS, DESK / ALL CALLS (hover states) | :103-133,257-308 | :166-250 | ✅ |
| Badge "• N NOTES ARCHIVED · FORECAST TABLES REVISED …", short form, moves below 1024 px | :310-331 | :187-198,251 | ✅ |
| 6 cards (3/2/6/1 columns), hover lift, tooltip, click → ALL CALLS scrolled to the class | :61-68,160-170; Widgets.cpp:68-78 | :201-265; MarketCard.tsx:52-82; BankPositioning.css:60-62 | ✅ |
| HOW TO READ / BANKS notes (other-banks count, error appended) | :338-379 | :24-38,267-272 | ✅ |
| ALL CALLS list; list under the desk ≥1900 px | :180-185,201-206 | :273-284; CallsTable.tsx | ✅ |
| Smooth wheel scrolling (150 ms OutCubic) | :136-146 | browser default scrolling | ⚠️ cosmetic |
| FX overlay: pair pills + "more" menu, bank × quarter table, quarter toggles, click a row for that bank's lines, daily candles (1 y), Esc / ×, phone layout | ForecastOverlay.cpp:155-217,499-508 | ForecastOverlay.tsx:39-99,190-191,245-290; forecasts.rs:405-485 | ✅ |
| Hooks DW_BANKPOS_HOVER/OVERLAY/VIEW/BTNHOVER/PROGRESS/SCROLL | BankPositioningPage.h:20-23 | ?bankpos-* URL params, BankPositioningPage.tsx:10-11,99-105,154-161 | ✅ |

## Positioning › Risk Sentiment

| Item | Qt | Cross | Status |
|---|---|---|---|
| 8 Yahoo inputs, 1d/5y, 30 min cache, priority; exchange-local session day, last bar of the day wins | positioning/RiskIndex.cpp:55,72-93 | services/risk.rs:54,117-185 | ✅ (risk.rs fetches and parses Yahoo itself instead of using quotes::candles: a second copy of the parsing that could drift) |
| 7 components, 252-day percentile (ties half, ≥126 valid), stale >10 days = unavailable, raw-value formats | RiskIndex.cpp:10-155 | risk.rs:57-330 | ✅ |
| Composite on S&P days, today = latest readings, 1W/1M, 1-year S&P/VIX series, error text | RiskIndex.cpp:157-188 | risk.rs:330-400 | ✅ |
| Zones and labels (<20/<40/<60/<80) | RiskIndex.cpp:57-70 | risk_page.rs:13-35 | ✅ |
| Title bar (gauge icon, pulse, cursor, badge "%1 MARKETS · DAILY CLOSES…", none on a phone) | RiskSentimentPage.cpp:610,655-656 | RiskSentimentPage.tsx:220,290-296 | ✅ |
| Gauge (zones, 1W/1M markers, WAS pills, LOADING / NO DATA) | :102-250 | panels.ts:133 | ✅ |
| History 1 year + hover; components panel (row hover, elided-title tooltip, phone two-line rows); S&P / VIX line charts with 30/20 levels | :253-530 | panels.ts:270-427; RiskSentimentPage.tsx:300-330 | ✅ |
| Reload every 30 min while shown | :624-625,660 | RiskSentimentPage.tsx:167-183 | ✅ (timer skips while document.hidden) |
| Footer text with UPDATED time, wraps | :592-600 | :34-46,329-331 | ✅ |
| Phone layout (one column) | :555-580 | :55-… | ✅ |
| Hooks DW_RISK_HOVER, DW_RISK_SCROLL | :627-650 | ?risk-hover / ?risk-scroll, :251-256 | ✅ |

### Positioning gaps, ranked

1. **Themes do not reach the canvases, inline colours or SVG** of all four pages (COT and Risk Sentiment are almost entirely canvas). Qt recolours everything through theme::map. To fix: themeColor() in every paint plus a repaint on dw-theme-changed. Medium (about 40 literal canvas colours plus inline and SVG colours, spread over about 10 files).
2. **Page state lost on tab switch** (app-wide architecture: one mounted page). Lost: scroll, filter text, open Retail modal or FX overlay, COT EN/FR and Unweighted/Futures, Bank DESK/ALL CALLS. Small to medium if fixed per page (keep it in a module-level store); medium if done app-wide (keep visited pages mounted but hidden, as Qt does).
3. **Missing test hooks**: COT has none of its four (DW_COT_MARKET/SCROLL/HOVER/LANG); Retail lacks DW_RETAIL_HOVER and DW_RETAIL_SCROLL. These only matter for screenshot checks. Small.
4. **Risk index has its own Yahoo fetch and parse** (risk.rs:117-185) instead of the shared quotes::candles. It behaves the same today but can drift. Small.
5. **Bank Positioning smooth wheel scroll** (150 ms easing) not reproduced. Cosmetic, small.

No missing panel, column, button, filter, data source, cache rule or setting was found on these four pages. The services declare the same sources (myfxbook, cftc, ing-think, yahoo) with the same pace, terms, URLs, TTLs and fallbacks.

### Positioning: could not establish

- Whether Cross reads the Qt app's existing data: the Myfxbook recordings (Qt AppDataLocation/positioning/myfxbook vs Tauri's app-data folder) and the QSettings values (positioning.retail.*, positioning.cot.*, the Myfxbook session and email). No migration code was seen in these services. If there is none, a user moving over starts with an empty 24 h Δ and history, and must log in again.
- Pixel faithfulness of the painted panels (COT read, sector and stats panels, Risk gauge, 3D pie): only the structure and texts were compared, not the drawing code line by line or in the running app.
- The ING parser and the 52-market universe were spot-checked (regexes, name maps, thresholds), not compared row by row; same for the Rust COT field tables (one unit test covers them).
- Downstream users outside these pages were only seen to exist in Cross (ai_data_tools/positioning.rs, watch/sheet.rs, macrodata/importer.rs, ml/datasets.rs), not checked against Qt DataTools.cpp:384-471, InstrumentSheet.cpp or MlTools.cpp:249.
- Behaviour on iOS/Android (finger use of the canvases' hover-only tooltips such as the COT split box or Risk history): pointerdown is wired as hover, which looks right, but nothing was run.


Paths: Qt = <deepwater>/src/…; Cross = cross-wt/cross/… (C = cross-wt/cross). Qt services: src/account/{Journal,Importers,BridgeSync,Stats,Contracts}.cpp. Cross services: C/src-tauri/src/services/account.rs + account/{journal,importers,bridge,stats,contracts}.rs, riskcalc.rs (+ riskcalc/contracts.rs = re-export of account::contracts, not a duplicate table).
No network source is declared by either page (journal = local file, statements = user files, prices via the quotes hub). Track Record does not use src/broker (MetaCopier); the live bridge is a watched folder.

Mechanical check: of the 277 `translate("account", …)` strings in the Qt Track Record files + src/account, 268 exist verbatim in Cross; the 9 missing are 4 native file/folder dialog captions (no native dialog in Cross) and the 5 per-axis score explanations of Stats.cpp:97-102 (also unused by the Qt page itself; the score tooltip that is shown is ported verbatim, Dashboard.tsx:331). Risk Calculator: 49/49 strings present.

## Account › Track Record

| Item | Qt file:line | Cross file:line | Status |
|---|---|---|---|
| Toolbar: 3 view tabs, FILTERS, year box, account box, last import, + LOG TRADE, IMPORT TRADES; one 86 px band or 2/3 stacked 36 px rows, same fit rules, French widths | pages/account/TrackRecordPage.cpp:44-210 | src/pages/account/track-record/Toolbar.tsx:1-199 | ✅ same layout algorithm line for line |
| Toolbar tooltips (account: name / last import / starting balance; import button) | TrackRecordPage.cpp:345-356 | Toolbar.tsx:155,175,191 | ✅ (HTML `title`) |
| Toolbar focus ring 1.3 s after a click, hover colours | TrackRecordPage.cpp:34-37,329-338 | Toolbar.tsx (CSS) | ⚠️ no delayed focus ring; browser focus/hover instead (cosmetic) |
| View remembered (`account.track-record.view`) | TrackRecordPage.cpp:474,547 | TrackRecordPage.tsx:123,154 | ✅ |
| Filter bar: instrument / side / strategy chips, "%1 of %2 trades", phone 2 rows of 34 px chips | TrackRecordPage.cpp:391-406,561-583 | TrackRecordPage.tsx:285-297 | ✅ (filtering done in Rust `track_record_state(filters)`, account.rs:251) |
| Year menu (All years + years desc), stale filter reset to "all" | TrackRecordPage.cpp:612-623,490-520 | TrackRecordPage.tsx:105-112,237-241 | ✅ |
| Account menu: list (checked current), Add / Edit / Remove (live-sync note), Add or Show demo | TrackRecordPage.cpp:625-662 | TrackRecordPage.tsx:242-269 | ✅ |
| Selected account persisted (`account.track-record.account`) | account/Journal.cpp:30,171-176 | services/account/journal.rs:13,472 | ✅ |
| Empty box (NO ACCOUNT / NO TRADES / NO MATCH, IMPORT + LOG buttons, demo hint; phone stacked) | TrackRecordPage.cpp:370-453 | TrackRecordPage.tsx:28-71 | ✅ |
| Journal file `account/journal.json`, same JSON keys; unreadable → copied to `.bad-<time>` or read-only, error box once | Journal.cpp:78-128 ; TrackRecordPage.cpp:601-609 | journal.rs:293-410 ; TrackRecordPage.tsx:126-132 | ✅ (same file format: a Qt journal opens in Cross) |
| Demo account from resources/account/demo-trades.json | Journal.cpp:281-293 | journal.rs:657-680 | ✅ |
| Hidden page keeps its state (filters, year, log sort/search, Advanced % toggle, scroll) | Qt page widget lives for the session | app/App.tsx:38-44 (`<Page key={id}>`: one page mounted at a time) | ⚠️ filters, year, outcome pill, search, sort, %BALANCE and scroll are reset each time the page is left |
| Smooth wheel scroll (220 ms OutCubic) | TrackRecordPage.cpp:358-368 | TrackRecordPage.tsx:299-310 (native scroll) | ⚠️ native scrolling (cosmetic) |
| DASHBOARD: 5 KPI cards + ⓘ tips, PERFORMANCE SCORE (radar, tooltip), cumulative P&L (hover: Day / Cumulative), MONTH / QUARTER / LAST 40 TRADES bars (hover tips), AUTOMATED READ text, 1 s title-dot pulse, entry animation | pages/account/TrDashboard.cpp:59-480 | track-record/Dashboard.tsx:258-482, ui.tsx:20-91 | ✅ |
| Stats (net P&L, win %, PF, DD %, streaks, by month/quarter/weekday/symbol, score axes) | account/Stats.cpp:1-110 | services/account/stats.rs:118-397 | ✅ port (local-time dates) |
| TRADE LOG: 6 KPI cards (open positions / unrealized tooltip), ALL/WINS/LOSSES/BREAKEVEN pills, search (symbol, strategy, comment), 14 columns with width tiers (<1440 / <1200 px), sortable headers (default desc for dates/P&L/R), eye = edit, trash = delete (confirm), row / P&L tooltips, 2200 px cap | pages/account/TrTradeLog.cpp:25-452 | track-record/TradeLog.tsx:1-389 | ✅ (rows virtualised near the viewport) |
| Trade log phones: sort bar CLOSED/INSTRUMENT/R/P&L, 60 px two-line rows, 16 px hit radius | TrTradeLog.cpp:30-50 | TradeLog.tsx:2-4,32 | ✅ |
| ADVANCED: header + $ / % BALANCE switch (tooltip when no balance), 9 charts (drawdown, time / duration scatter, weekday P&L & count, top/bottom 5 trades, top 5 symbols P&L & count) with hover tips | pages/account/TrAdvanced.cpp:22-335 | track-record/Advanced.tsx:1-314 | ✅ |
| Log / edit trade dialog: 14 fields, P&L estimate at live FX rate (subscribes conversion quotes), validation list "Check: …", default strategies + journal strategies | pages/account/TrDialogs.cpp:113-243 | track-record/Dialogs.tsx:52-146 ; account.rs:349-470 | ✅ logic; ⚠️ instrument = `<datalist>` (Qt: editable combo with contains-match popup; datalist matching and support vary per webview, weak on iOS WKWebView); times = native `datetime-local` (Qt: "dd MMM yyyy HH:mm" + calendar popup) |
| Account dialog (name, currency list, starting balance, platform; balanceByUser rule A11; validation) | TrDialogs.cpp:245-292 | Dialogs.tsx:151-198 ; account.rs:308 | ✅ |
| Import: MT4 detailed statement .htm, MT5 report .html (UTF-16/8), cTrader CSV, generic CSV (header roles, day/month and decimal-comma detection, zone in titles), bridge CSV; 64 MB cap; row ids independent of offset (A7) | account/Importers.cpp:16-556 | services/account/importers.rs:1-1252 (+ fixtures and tests) | ✅ line-by-line port with tests |
| Import dialog: server offset UTC−12…+14 saved (`account.import.serverOffsetMin`), offset change shifts parsed times without re-reading, preview line, target list with currencies + "New account (from the file)", currency-mismatch question, "Imported %1 … corrected" | TrDialogs.cpp:310-436 | Dialogs.tsx:204-305 ; account.rs:592-697 | ✅ |
| Statement file picker | TrDialogs.cpp:385-391 (QFileDialog, filter *.htm *.html *.csv *.txt, last folder `account.import.lastDir`) | Dialogs.tsx:336-337 (`<input type=file>`, bytes sent to Rust) | ⚠️ no native dialog; last folder not remembered; Android file chooser behaviour unverified |
| Live bridge: folder chooser | TrDialogs.cpp:467-473 (QFileDialog::getExistingDirectory, starts at first candidate) | Dialogs.tsx:355-357 | ⚠️ path must be typed or clicked among "Found on this computer" candidates; "CHOOSE FOLDER…" only applies the typed text |
| Live bridge: SAVE BRIDGE FILES… | TrDialogs.cpp:475-481 (asks a folder, writes "<dir>/Deepwater bridge", opens it) | account.rs:717-727 | ⚠️ always writes to Documents/Deepwater bridge (no chooser), then opens it |
| Live bridge sync: Deepwater_*.csv, regular files ≤ 64 MB, account created on first sight without stealing the selection, deposits rule, verified-offset fix, ignored files of removed accounts, resume on folder choice, status texts | account/BridgeSync.cpp:1-139 | services/account/bridge.rs:1-291 ; account.rs:705-715 | ⚠️ polled every 1.5 s instead of QFileSystemWatcher + 700 ms debounce (equivalent result); status refreshed on `account-changed`/command answers, not on every status change |
| Bridge candidates (Windows %APPDATA% MetaQuotes Common/Files, macOS Wine prefixes, Documents/Deepwater) | BridgeSync.cpp:102-121 | bridge.rs:255-291 | ✅ (Linux: Documents/Deepwater only, as Qt non-Windows path minus Wine) |
| Bridge on iOS / Android | Qt iOS: same code, no file sharing in the plist (practically unusable) | bridge.rs:6-8 (`#[cfg(desktop)]`), Dialogs.tsx:353 note | ✅ explicit "needs the desktop app" |
| Theme (11 themes): canvas colours through theme::map | Qt paints every colour with theme::map / c() | track-record canvases use literal Deepwater hex (kit.ts:100-113); no themeColor() call in src/pages/account (app/appearance.ts:11-13 says canvases must ask themeColor) | ❌ canvases (all dashboard / advanced / trade-log panels, empty box) stay Deepwater colours under other themes, light themes included; CSS literals are remapped |
| Translation (context "account", fr) | Qt .ts | `tr()` = t("account", …) | ✅ 268/277 strings, the rest unused in Cross |
| Test hooks DW_ACCOUNT_DEMO / DW_TR_VIEW / DW_TR_FILTERS / DW_TR_SCROLL | TrackRecordPage.cpp:471-481 | TrackRecordPage.tsx:7-8,120-123,199-204 (`?tr-demo` `?tr-view` `?tr-filters` `?tr-scroll`) | ✅ |
| Test hooks DW_CLICK / DW_GRAB_MODAL / DW_HOVER (shared account kit) | pages/account/AccountKit.cpp:325-360 | — | ❌ (capture tooling only) |
| AI tool get_track_record reads the journal | ai/DataTools.cpp:596,1082 | services/ai_data_tools/positioning.rs | ✅ present (not audited in depth) |

## Account › Risk Calculator

| Item | Qt file:line | Cross file:line | Status |
|---|---|---|---|
| Title bar: calculator glyph, 1 s pulsing dot, blinking block cursor after the title, "• SYMBOL · DETERMINISTIC MATH" badge (hidden on phones, title elided) | pages/account/RiskCalculatorPage.cpp:740-775 | risk-calculator/RiskCalculatorPage.tsx:116-123,292,332-334 ; panels.ts:73 | ✅ |
| Instrument picker: FX majors in reference order, crosses (EUR/GBP first, alpha), metals, indices, energy, agri, crypto, stocks; bonds excluded; tags | RiskCalculatorPage.cpp:95-125 | services/riskcalc.rs:35-78 (+ test picker_order_and_account :549) | ✅ |
| Picker list: search (display/symbol/tag), opens scrolled to current, Enter picks first, Escape closes, wheel, finger drag (QScroller), phone 38/34/36 px | RiskCalculatorPage.cpp:126-300 | risk-calculator/InstrumentPicker.tsx:1-105 | ✅ (native overflow scroll) |
| Form: balance, risk with % / currency toggle (focus glow), entry ("live price…"), stop, take profit ("optional"); labels painted | RiskCalculatorPage.cpp:302-345 | RiskCalculatorPage.tsx:337-368 ; RiskCalculator.css:38-53 | ✅ |
| Settings `account.risk.instrument` / `.balance` / `.risk` / `.unit`; default balance from the journal's account | RiskCalculatorPage.cpp:515-538 | RiskCalculatorPage.tsx:193-228,303-314 | ✅ |
| Prefill from live price (FX 50 pips; else 0.5 % of price rounded; TP = 2× stop), until a level is edited; again on quote arrival | RiskCalculatorPage.cpp:579-596,526-529 | riskcalc.rs:320-346 ; RiskCalculatorPage.tsx:158-178,238-245 | ✅ |
| Compute: decimal-comma parsing (A4), lots floored to 0.01 (A3), min-lot in red with real risk, rate via quote → account currency, messages | RiskCalculatorPage.cpp:597-645 | riskcalc.rs:217-310 (+ 9 unit tests) | ✅ (maths in Rust) |
| Account currency follows the Track Record account (A13) | RiskCalculatorPage.cpp:519-523 | RiskCalculatorPage.tsx:182-190 | ✅ |
| Panels POSITION (glow lot size, 1 lot = …, direction badge), RISK / REWARD cards with sub-texts, TRADE MAP, RATIO (1 : x glow, verdict POOR…EXCELLENT, 1:0–1:4 scale, breakeven win rate / risk / reward), foot note | RiskCalculatorPage.cpp:365-505,776-787 | risk-calculator/panels.ts:100-239 | ✅ |
| Glow alpha ÷3 on light themes | RiskCalculatorPage.cpp:71 | paint.ts:141-153 | ❌ not applied (comment mentions it) |
| Layout desktop (2400 cap, left 407–520 px, gap 14/22 by height, ratio panel fills) and phone one column (form height grows with error text) | RiskCalculatorPage.cpp:647-735 | RiskCalculatorPage.tsx:61-113 | ✅ |
| Quotes active only while shown (setActive on show/hide), catch-up on show | RiskCalculatorPage.cpp:797-806 | RiskCalculatorPage.tsx:231-235 ; riskcalc.rs:141-155 | ✅ (unmount = hide) |
| Typed levels / open picker kept when leaving the page | Qt page alive for the session | App.tsx:44 remounts | ⚠️ typed entry/stop/TP are lost when leaving the page (prefilled again from the live price); balance / risk / unit / instrument persist via settings |
| Theme colours on canvases | theme::map everywhere | literal hex, no themeColor() | ❌ as Track Record |
| Test hooks DW_RC_OPEN / UNIT / LEVELS / SCROLL | RiskCalculatorPage.cpp:539-548 | riskcalc.rs:107-137 (read from env in Rust, not URL params as AGENTS.md says) | ⚠️ env only (not settable on iOS/Android); DW_CLICK / DW_HOVER / DW_GRAB_MODAL ❌ |

### Account gaps, ranked

1. **Other themes not applied to canvases** (both pages; every painted panel keeps Deepwater colours, light themes show dark panels) — medium (route every canvas colour through themeColor(), repaint on dw-theme-changed; also the ÷3 glow on light themes). Note: no file under src/pages/{account,positioning,economy} calls themeColor(), so this likely hits the other auditors' pages too.
2. **Page state lost on navigation** (Track Record filters/year/sort/search/%/scroll; Risk Calculator typed levels) because App.tsx mounts one page at a time — medium (keep-alive of visited pages or persist the state in a store); cross-cutting.
3. **No native file / folder dialogs**: bridge folder must be typed or picked among candidates; bridge sources always saved to Documents/Deepwater bridge; statement picker forgets the last folder — small/medium (tauri-plugin-dialog would restore Qt behaviour; plugin choice is a project decision).
4. **Trade form widgets**: instrument datalist instead of a contains-match combo (iOS datalist support is weak), native datetime-local instead of the Qt date edit — small.
5. **Test hooks**: DW_CLICK / DW_HOVER / DW_GRAB_MODAL missing; DW_RC_* read from env instead of URL params — small.
6. Cosmetic: toolbar delayed focus ring, smooth wheel scroll — small.

### Account: could not establish
- Whether `<input type=file>` opens a chooser on Android (Tauri's WebChromeClient) and whether the HTML statement / CSV picker works in the iOS build; not run.
- Visual pixel equality (fonts, sizes, animations) — code reads alike, nothing launched.
- The quotes hub port (prices and conversion pairs the Risk Calculator and the trade-form estimate rely on): same calls, but its sources/pacing belong to the quotes audit.
- Whether the bridge status line in the open import dialog refreshes when a sync happens (Cross reloads on `account-changed`, which `notify_changed()` emits after a read; folder errors only after a command).

## What could not be established (all pages)
- **Visual fidelity:** nothing was launched. Fonts, sizes, animations and painted charts were compared as code structure, not as pixels.
- **Migration from the Qt app:** I saw no code that imports the Qt app's QSettings (macro.watchlist, economy.macro.registryGroup, positioning.*, account.*, the Myfxbook session) or its data files (odds-*.json snapshot histories, fj-tables.json, Myfxbook recordings, account/journal.json) into Cross's own folders. If there is none, a user switching over loses months of recorded odds and positioning history, which cannot be downloaded again.
- **Mobile behaviour:** not run. Unverified on iOS and Android: `<datalist>`, `<input type=file>`, long-press and tap tooltips on the canvases.
- **Row-by-row comparisons:** some parsers and tables were spot-checked only: macro/parse.rs (BIS/OECD/WB parsing), the 52-market ING universe, the COT field tables, pricing.rs (the JPX/Eurex/BoE zip parsers).
- **Live data:** no live request was made, so I did not check that each Cross source still answers the same as Qt's today.
