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
