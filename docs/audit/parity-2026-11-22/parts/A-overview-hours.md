# Global › Overview and Global › Market Hours — Cross vs Qt

Qt paths are relative to <deepwater>/src. Cross paths are relative to cross-wt/cross/ (`src/…` = React, `src-tauri/src/…` = Rust).
Legend: ✅ same · ⚠️ different (how) · ❌ missing.

## Global › Overview

### Page frame, layout, lifecycle

| Item | Qt | Cross | Verdict |
|---|---|---|---|
| Layout: three columns ≥ 1340, two columns + globe/registry row below, ultrawide (mid ≥ 1700) risk + banks side by side, height formulas | pages/global/overview/OverviewPage.cpp:117-176 | src/pages/global/overview/OverviewPage.tsx:21-72 | ✅ same formulas, line for line |
| Phone layout (ui::compact < 760): one column, fixed heights per panel, page scrolls | OverviewPage.cpp:119-130 | OverviewPage.tsx:23-30 | ✅ |
| `phone` flag handed to the panels | panels test their own width | OverviewPage.tsx:91-96: only RiskPanel gets `phone`; Squawk, Banks, Registry, Strength read their own width (Registry/Squawk `phone` props never set) | ⚠️ works through width tests; the Squawk `.sq-phone` and Registry `.phone` CSS (no hover highlight / star always shown) never apply on a phone-width window that has a mouse. On real touch devices `@media (hover:none)` covers the star |
| Page background (gradient + 40 px grid) | global/Look.cpp pageBackground; OverviewPage.cpp:23-32 | src/pages/global/overview/Overview.css:1-10 | ✅ |
| Page scroll under a fixed tape | OverviewPage.cpp:103-106, global/PageScroll | OverviewPage.tsx:86-99 | ✅ |
| Services only while the page shows (wire polling, risk timer, banks ensureLoaded on every show) | OverviewData.cpp:133-146; OverviewPage.cpp:77-93 | each panel's mount/unmount; App.tsx:38-44 mounts only the current page | ⚠️ equivalent on navigation; but every return to the page re-creates the panels: Squawk scroll, chosen Strength zoom, Registry scroll are lost (Qt keeps the hidden widgets) |
| Preload after launch (risk, central banks, 28 FX pairs, tape's first quotes, built hidden) | OverviewPage.cpp:94-101; app/MainWindow.cpp:118-125 (kPreloadPages) | — (no preload anywhere in Cross: grep finds none) | ❌ first visit waits for ~67 requests |
| Test hooks DW_OVERVIEW_CLICK / DW_OVERVIEW_HOVER | OverviewPage.cpp:56-92 | — | ❌ |
| Themes (11 themes: every colour through theme::map) | theme::map everywhere | Stylesheet colours are rewritten (src/app/appearance.ts:5-13), but inline styles, SVG fills and canvases are not, and no file under src/pages/global calls themeColor()/onThemeChange | ⚠️ on a non-Deepwater theme the Risk, Strength, Globe canvases, the Banks SVG, the Squawk icons / wire colours and the tape's inline colours stay in Deepwater colours |
| Translation context "global" (plus "economy", "positioning") | — | every t() string of the Overview and Market Hours files found in src/i18n/fr.json (checked with a script) | ✅ |

### Market tape (top bar)

| Item | Qt | Cross | Verdict |
|---|---|---|---|
| 8 items EURUSD GBPUSD USDJPY XAUUSD WTI S&P 500 NASDAQ DOW, decimals | pages/global/overview/MarketTape.cpp:18-23 | src-tauri/src/services/quotes.rs:860-870 | ✅ |
| Quote source: QuoteHub, Yahoo spark, 20 s poll while shown, urgent first load, stale-cache rules | market/QuoteHub.cpp:24-143; MarketTape.cpp:32-66 | quotes.rs:31-41, 155-259, 888-919; src/pages/global/overview/TapeStrip.tsx:55-68 | ✅ |
| Change colours (green #5fbf7f, red, grey at 0.00) | MarketTape.cpp:91 | TapeStrip.tsx:26 (`--pos-tape`, theme.css:30) | ✅ |
| Scroll 37 px/s, seamless loop, faded ends, pixel snapping | MarketTape.cpp:24, 39-47, 155-177 | TapeStrip.tsx:91-105; TapeStrip.css:30-31 | ⚠️ same speed, but driven by requestAnimationFrame at the display rate (60/120 Hz) instead of Qt's shared 30 Hz FrameClock: more CPU/GPU than the Qt tape (not measured) |
| LIVE pill | MarketTape.cpp:180-186 | TapeStrip.tsx:130-133 | ✅ |
| Session clocks NY/London/Tokyo/Sydney, Open/Closed, hidden under 600 px | MarketTape.cpp:74-77, 188-204 | TapeStrip.tsx:107-151 | ✅ |
| Sessions follow DW_NOW / DW_TZ | global::nowUtc() (Sessions.cpp:31) | src/pages/global/overview/sessions.ts:36 uses `new Date()`; the ?tz/?now hooks exist only in market-hours/hours.ts | ⚠️ the Overview's tape and globe ignore the clock test hooks; the session table is copied three times in Cross (overview/sessions.ts, GlobePanel.tsx:48-58, market-hours/hours.ts:28-37) |

### SQUAWK panel

| Item | Qt | Cross | Verdict |
|---|---|---|---|
| Header: wave, dot, SQUAWK, LIVE tag, wrapped description, item count | FeedPanels.cpp:241-286 | src/pages/global/overview/SquawkPanel.tsx:300-316 | ✅ (HTML/CSS instead of painting) |
| Short header (< 850 px): description cut to 3 lines, full text in tooltip | FeedPanels.cpp:114-136, 433-438 | SquawkPanel.tsx:279, 309; SquawkPanel.css:26 | ✅ |
| EN/FR translate toggle (文A button), setting `global.overview.squawkFr` (default = UI language), AUTO-/TRANSLATED label, tooltip with translator state | FeedPanels.cpp:57, 63, 150-152, 267-280, 413-419, 431; OverviewData.cpp:118, 149-239 | — (removed; comment SquawkPanel.tsx:9-10) | ❌ on every platform. Qt: works on macOS (dw-translate Swift helper over Apple Translation, news/Translate.h:18-21); on Windows/iOS the button is there and its tooltip says the helper is missing |
| Scrolling wire line 58 px/s, 14 000 px strip limit, mover spans coloured | FeedPanels.cpp:56, 203-239 | SquawkPanel.tsx:47-48, 115-212 (Web Animations API) | ✅ |
| Filter tabs ALL / DATA / ◇ MOVERS / RELEASES with counts, compact tabs, setting `global.overview.squawkTab` (default DATA) | FeedPanels.cpp:58, 64, 143-172, 306-324, 421-425 | SquawkPanel.tsx:46, 224-227, 280-295, 320-329 | ✅ |
| Feed list: time, live "Xm ago" (30 s), kind icon, wrapped text, hover row, wheel passes to the page at the ends | FeedPanels.cpp:26-39, 326-372, 390-411, 445-457 | SquawkPanel.tsx:67-73, 86-112, 235-236, 331-344; SquawkPanel.css:66 | ✅ (native scroll chaining) |
| Empty / status texts (CONNECTING TO THE WIRE…, WIRE UNREACHABLE, NO ITEM IN THIS FILTER) | OverviewData.cpp:182; FeedPanels.cpp:334-336 | SquawkPanel.tsx:256-260, 333 | ✅ |
| Footer "Terminal Data · HH:MM:SS" = newest headline, LIVE badge, tooltip (feeds, calendar state, last fetch, errors) | OverviewData.cpp:177-188; FeedPanels.cpp:374-387, 432 | SquawkPanel.tsx:267-275, 346-352; src-tauri/src/services/wire.rs:638-662 | ✅ |
| Mover name and decimals from the instruments table (≤ 4) | OverviewData.cpp:165-170 | wire.rs:569-620 | ✅ |
| Wire active only while shown | OverviewData.cpp:136 | SquawkPanel.tsx:230-241 (`wire_set_active`, also off when the window is hidden) | ✅ |

### RISK SENTIMENT panel

| Item | Qt | Cross | Verdict |
|---|---|---|---|
| Index: 7 components (VIX, trend, credit, AUD/JPY, copper/gold, stocks vs gold, BTC), 252-day percentiles, Yahoo 1d/5y cached 30 min | positioning/RiskIndex.cpp:12-20, 91 | src-tauri/src/services/risk.rs:1-16, 55, 129-182, 403 | ✅ |
| Reload every 30 min while shown, load on show | OverviewData.cpp:121-124, 138 | src/pages/global/overview/RiskPanel.tsx:431-449 (on mount + every 30 min unless the window is hidden) | ✅ |
| Gauge 0–100, ticks, zone segments, needle, value with halo, zone word, 1W / 1M chips, stacked layout < 520 | FeedPanels.cpp:481-590 | RiskPanel.tsx:193-331 (canvas in Qt coordinates) | ✅ |
| History · 1 year by zone, zone bands, legend shrinking, months (every other when narrow) | FeedPanels.cpp:591-659 | RiskPanel.tsx:336-417 | ✅ |
| ⓘ tooltip: method, components with raw → percentile, "Inputs fetched" | OverviewData.cpp:252-259; FeedPanels.cpp:469-479 | RiskPanel.tsx:77-88, 484-489 (Panel info) | ✅ |
| Status: NO DATA only with an error once loading is over, else CONNECTING… | OverviewData.cpp:261 | RiskPanel.tsx:91 (NO DATA for any answer without a value) | ⚠️ trivial wording difference |

### CURRENCY STRENGTH panel

| Item | Qt | Cross | Verdict |
|---|---|---|---|
| 28 Yahoo pairs, timeframes 5m 15m 1H 4H D W with Qt's interval/range/refresh, London-calendar buckets, ≥ 2/3 pairs rule, > 4 failures = error, live last bar from quotes | global/FxStrength.cpp:23-195 | src-tauri/src/services/quotes.rs:1-18, 920-962 (+ tests london_buckets) | ✅ |
| Setting `global.overview.strengthTf` (default 1H), timeframe buttons translated (D/W → J/S) | StrengthPanel.cpp:27-46, 473 | src/pages/global/overview/StrengthPanel.tsx:12-18, 468-475, 627 | ✅ |
| Title shortening, subtitle "% CHANGE SINCE THE FIRST BAR ON SCREEN", LOADING n/28 / error text | StrengthPanel.cpp:116-118, 236-244 | StrengthPanel.tsx:217-223, 644-646 | ✅ |
| FOREX universe dropdown (one entry) | StrengthPanel.cpp:480-485 | StrengthPanel.tsx:419, 615-662 | ✅ |
| Crosshair with x/y pills, wheel zoom anchored on the hovered bar, re-base, double-click reset, pulsing end points, stacked end labels | StrengthPanel.cpp:178-200, 465-497 | StrengthPanel.tsx:541-612 | ✅ plus touch: crosshair under a finger, pinch zoom, double tap (Cross only) |
| Phone layout < 520 (controls on a second row) | StrengthPanel.cpp:92-113 | StrengthPanel.tsx:426-428, 650, 678-681 | ✅ |
| ⓘ tooltip with source note | StrengthPanel.cpp:499-507 | StrengthPanel.tsx:19-22, 647, 678 | ✅ |
| Test hooks DW_STRENGTH_HOVER / DW_STRENGTH_ZOOM | StrengthPanel.h:13; StrengthPanel.cpp:58-83 | — | ❌ |

### CENTRAL BANKS panel

| Item | Qt | Cross | Verdict |
|---|---|---|---|
| 8 rows Fed ECB BoE BoJ RBA RBNZ BoC SNB, names before data, CONNECTING… | FeedPanels.cpp:663-670; OverviewData.cpp:272 | src/pages/global/overview/BanksPanel.tsx:30-39; src-tauri/src/services/banks.rs:505-553 | ✅ |
| Columns: flag, bank (currency), rate %, next meeting dd MMM yyyy, cut/hold/hike %, dominant bold (ties to hold), narrow < 700 and phone < 520 columns | FeedPanels.cpp:691-743 | BanksPanel.tsx:87-99, 166-201 | ✅ + Cross-only "tight" (< 410 px: currency hidden, columns moved, BanksPanel.tsx:92-96) |
| Tooltips: rate source (name: range, publisher, note) and odds source / why none | FeedPanels.cpp:673-689; OverviewData.cpp:282-295 | BanksPanel.tsx:101-128, 217-231 (hover with a mouse, tap with a finger) | ✅ |
| Loaders and periods (rates 30 min, Fed schedule 24 h, Fed odds 15 min, ECB/BoC 60, BoE/BoJ/SNB 120, FJ 30, Polymarket 6 h) | macro/CentralBanks.cpp:324-343 | banks.rs:404-449 | ✅ (decisions are loaded by rates.rs for Economy › Rates, not needed here) |
| Sources declared (nyfed, federalreserve, ecb, boe, boc, snb, boj, montreal-exchange, polymarket, jpx, boj-stat, eurex, bis, yahoo): same ids, hosts, paces, terms, pages | CentralBanks.cpp:24-50; CentralBanksMore.cpp:26-36 | banks.rs:562-615 | ✅ |
| URLs and cache times (BIS WS_CBPOL, NY Fed EFFR, ECB DFR + €STR, BoE IADB, BoC Valet, SNB cube, Fed calendar, CME via Yahoo, m-x.ca CRA, BoE OIS zip, BoJ TONA + JPX CSV, Eurex FSR3) | CentralBanks.cpp:349-919; CentralBanksMore.cpp:122-317 | banks.rs:697-963; banks/pricing.rs:50-754 | ✅ (URLs and TTLs match one for one) |
| RBA / RBNZ odds: FinancialJuice "<bank> Interest Rate Probabilities" items from the wire → article og:image → OCR → parseFj validation → fj-tables.json | CentralBanksMore.cpp:348-487; macro/Ocr.h:7-11 (Apple Vision, macOS + iOS); platform/NonApple.cpp:15-17 (Windows: empty) | banks/pricing.rs:766-825: no wire scan, no image fetch, no OCR; only applies an existing fj-tables.json in Cross's own data folder (identifier com.deepwater-terminal.cross, tauri.conf.json:5, so the Qt file is never there) | ❌ RBA and RBNZ show "—" on every platform; Qt had them on macOS and iOS (Windows Qt also lacked them). The Cross note "…which this build does not have yet…" is a Cross-only string missing from fr.json/fr-cross.json: English in French |

### GLOBAL MAP panel

| Item | Qt | Cross | Verdict |
|---|---|---|---|
| Dot globe (1.1° land grid, graticule 15°, tilt 18°, one turn / 2 min tied to the wall clock, 15 fps, radius ≤ 190), haze + atmosphere, session centres ringed by state | GlobePanel.cpp:17-129; ui/DotGlobe | src/pages/global/overview/GlobePanel.tsx:1-331; src-tauri/src/services/registry.rs:410-472 (globe_land_dots) | ✅ (also stops when scrolled away: Cross extra) |
| Atmosphere follows the theme's halo role on other themes | GlobePanel.cpp:69-73 | canvas colours fixed | ⚠️ (see Themes) |

### ASSET REGISTRY panel

| Item | Qt | Cross | Verdict |
|---|---|---|---|
| Tabs ★ G20, AMERICA, EUROPE, AFRICA, ASIA, OCEANIA, ☆ WATCH; padding shrinks; setting `global.overview.registryRegion` | FeedPanels.cpp:746-783, 899 | src/pages/global/overview/RegistryPanel.tsx:15-18, 47-52, 75-87, 109-121 | ✅ |
| Rows: number, flag, translated upper-case name, badge (bank / BIS / WB), highlighted primary rows, row count, blinking cursor | FeedPanels.cpp:798-878; OverviewData.cpp:19-110, 303-322; macro/Registry.cpp:111-181 | RegistryPanel.tsx:20-26, 99-153; registry.rs:444-447 (+ test registry_table) | ✅ |
| ☆ watchlist toggle (shared `macro.watchlist`, user order), tooltips add/remove, empty WATCH text | FeedPanels.cpp:866-873, 891-895, 903-911, 831-834; macro/Watchlist.cpp | RegistryPanel.tsx:88-96, 139-146; registry.rs:459-468 (event watchlist-changed) | ✅ |
| Row tooltip = bank name | FeedPanels.cpp:910 (English bankName) | RegistryPanel.tsx:128-135 (translated in context "economy") | ⚠️ Cross translates where Qt showed English |
| Star shown on hover only, always on touch | FeedPanels.cpp:866-873 | RegistryPanel.css:56-65 | ✅ |

## Global › Market Hours

| Item | Qt | Cross | Verdict |
|---|---|---|---|
| Fully local computation (no service), sessions table (hours, colours, short names, flags) | global/Sessions.cpp:46-58 | src/pages/global/market-hours/hours.ts:1-37; src-tauri/src/services/hours.rs is a 2-line stub | ✅ |
| Session colours on non-Deepwater themes (purple, theme down, theme up, gold, dim variants) | Sessions.cpp:62-84 | hours.ts:27 (Deepwater colours only); market-hours/paint.ts:3 | ❌ themes not applied to any of the page's canvases |
| Spans, weekdays, DST-aware 24 h axis, overlaps sweep, countdown, spanHours, statusLine (weekend from Friday 17:00 NY) | Sessions.cpp:86-207 | hours.ts:140-295 (+ hours.test.ts) | ✅ |
| User clock + DW_TZ / DW_NOW hooks | Sessions.cpp:11-43 | hours.ts:105-133 as ?tz= / ?now= URL parameters | ✅ |
| Page strip: clock icon, title with blinking cursor (left out / elided on a phone), badge "n/4 SESSIONS LIVE · YOUR CLOCK UTC±h" | MarketHoursPage.cpp:62-67, 140-179 | MarketHoursPage.tsx:97-147 | ✅ |
| Layout: clock | timeline, cards 1×4 ≥ 1300 else 2×2, card scale ≤ 1.25, panel heights, scrolling | MarketHoursPage.cpp:90-138 | MarketHoursPage.tsx:32-75 | ✅ same formulas |
| Phone layout: one column, dial as wide as the screen, timeline 370, cards full width, wrapped disclaimer | MarketHoursPage.cpp:35-40, 102-115 | MarketHoursPage.tsx:24-25, 44-55, 317-319 | ✅ |
| Clock panel: "YOUR CLOCK · ZONE", 24 h dial with session arcs (current or next, bright set), star dust, dotted ring, now dot, ticks, hands, glowing digital time, date "dddd, d MMMM yyyy" localised, status line, title cursor | market-hours/MarketHoursWidgets.cpp:18-366 | src/pages/global/market-hours/ClockPanel.ts:11-328; MarketHoursPage.tsx:78-93 | ✅ |
| Radar sweep 35° wedge, one turn / 7 s, 20 fps on the wall clock's 20ths, dirty-rect repaint | MarketHoursWidgets.cpp:58-125, 287-323 | ClockPanel.ts:94-160, 320-328; MarketHoursPage.tsx:224-241 | ✅ (+ conic-gradient fallback for old Safari; sweep stops when scrolled off on a phone) |
| Timeline: rows per session, gridlines + hour labels, overlaps row on two label lines, NO OVERLAP TODAY, now line, phone names above bars | MarketHoursWidgets.cpp:368-503 | src/pages/global/market-hours/TimelinePanel.ts:6-116 | ✅ |
| Session cards: accent, name, OPEN/CLOSED pill, "<CITY> TIME", CLOSES IN / OPENS IN countdown, progress bar, "local" / "your time" hours, uniform scale | MarketHoursWidgets.cpp:506-587 | src/pages/global/market-hours/SessionCard.ts:6-73 | ✅ |
| Ticks: half-second aligned, minute/live-count repaints; stopped when hidden | MarketHoursPage.cpp:45-86 | MarketHoursPage.tsx:201-253, 281 | ✅ |
| Disclaimer | MarketHoursPage.cpp:20-43 | MarketHoursPage.tsx:20-22, 330 | ✅ |
| Interactions | none in Qt (no mouse, no tooltip) | none | ✅ |
| Translation (global context, localised dates) | — | all strings in fr.json | ✅ |

## Gaps ranked by importance

1. **RBA / RBNZ next-meeting odds missing on every platform** (Overview › Central Banks; the same `banks` service feeds Economy › Rates). Qt read FinancialJuice probability pictures with Apple Vision on macOS and iOS. Cross does not scan the wire, fetch the picture or run OCR at all, and it cannot reuse the Qt app's saved fj-tables.json because its data folder is different. Two ways to close it: a pure-Rust OCR (e.g. ocrs/rten, which needs model files), or per-platform plugins (Vision on macOS/iOS, Windows.Media.Ocr, ML Kit on Android), plus porting parseFj (CentralBanksMore.cpp:348-420) and the wire scan. **Large.** The fallback note is not translated into French: **small**.
2. **Squawk EN/FR machine translation missing** (Overview's Squawk panel). The button, the `global.overview.squawkFr` setting, the AUTO-TRANSLATED label and the translator-state tooltip are all gone. Qt translated on macOS only (Swift helper over Apple Translation) and showed the button everywhere. This needs a cross-platform translator: an Apple plugin on macOS/iOS and something else, or nothing, on Windows/Linux/Android. The same translator would serve News Feed and Session Recap. **Medium to large.**
3. **Themes do not reach the canvases, SVG or inline colours of either page.** Gauges, the strength chart, the globe, the banks table, the squawk icons and wire, and the whole Market Hours page (including the per-theme session colours) keep Deepwater colours on the 10 other themes. The fix is themeColor() at paint time plus a repaint on onThemeChange, which the appearance module already provides. **Medium.**
4. **No preload.** Qt builds the Overview hidden after launch and loads its ~67 requests ahead of time; Cross starts everything on the first visit. This is an app-wide mechanism, not just this page. **Medium.**
5. **Page state is lost on navigation.** Cross unmounts the page, so the Squawk scroll, the Strength zoom and the Registry scroll reset each time you come back; Qt kept the widgets hidden. **Small.**
6. **Test hooks missing:** DW_OVERVIEW_CLICK / HOVER and DW_STRENGTH_HOVER / ZOOM. The Overview's tape and globe also ignore ?tz / ?now. **Small.**
7. **Tape animation runs at display rate** (rAF at 60/120 Hz) instead of a 30 Hz clock, and the session table is copied three times. This is likely a CPU cost and a maintenance risk, not a visible gap. **Small.**
8. **Minor wording and translation differences:** the Risk panel says NO DATA where Qt still said CONNECTING; the Banks panel shows NO DATA when the call fails; the Registry tooltip is translated where Qt showed English. **Small.**

## Could not establish (needs the running app)

- Pixel faithfulness of the HTML/CSS panels (Squawk header wrap at 151 px, tab widths, registry row pitch 31.7) against the Qt captures.
- Real CPU/fps of the tape (rAF), the wire animation (Web Animations) and the globe, compared with the Qt baseline in docs/PERF-AUDIT-2026-11-17.md.
- Whether the Panel ⓘ tooltip (Risk, Strength) can be opened with a finger on iOS/Android. I did not read ui/Panel.tsx's touch handling in detail.
- Live answers of each central-bank source from inside the Tauri build on mobile (TLS, pacing, the 30 s Eurex pace). The code matches the Qt URLs, but I did not run it.
- Whether Intl time-zone data is complete in the Android System WebView and the Windows WebView2. Market Hours and the tape rely on it entirely, with no fallback.
