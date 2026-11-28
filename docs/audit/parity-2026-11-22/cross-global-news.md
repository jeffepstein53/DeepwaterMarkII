# Cross vs Qt — Global (Overview, Session Recap, Market Hours) and News (Calendar, News Feed, Bank Research, Squawk)

Read-only code audit, 2026-11-22. Qt = <deepwater> (main); Cross = branch Cross (cross-wt/cross). Nothing was built or launched; every verdict comes from reading the implementations. Legend: ✅ same · ⚠️ different (how) · ❌ missing. Per-page tables follow the summary; Qt and Cross file:line references are in each table.

## Verdict per page
- **Overview**: near line-for-line port; all 14 central-bank sources, risk index, FX strength, tape, registry/watchlist match. Missing: RBA/RBNZ odds, Squawk EN/FR toggle, theme colours on canvases, preload.
- **Session Recap**: close to complete; misses preload/state keeping, calendar `ensure()` for the picked week, `calendar-changed` listener, some test hooks.
- **Market Hours**: faithful (same layout formulas, dial, timeline, cards, `?tz=`/`?now=` hooks); only themes don't reach its canvases.
- **Calendar**: same as Qt in nearly everything (sources, paces, TTLs, week files, settings, filters, history card, range panel). "Macro history from 2000 only" is NOT a Cross gap: Qt also starts in 2000.
- **News Feed**: sources (11), parsing, ranking, archive, reader, automated read and settings match; the French auto-translation is missing.
- **Bank Research**: data side faithful (5 sources, feeds, EDGAR, notes archive); PDF pages now render via pdf.js on every platform (Qt had none on Windows) but save/print differ; theme colours not applied.
- **Squawk**: layout and wire faithful; no translation, empty calendar-pane details, next week never fetched, ticker not live, YouTube embed unverified.

## Gaps across the seven pages, ranked
1. **No translation service at all in Cross (large)** — affects News Feed (headlines, ticker, cards, reader, key points, search on FR titles), Squawk (EN/FR toggle dimmed), Overview Squawk panel (button and `global.overview.squawkFr` setting gone). Qt had it on macOS only (Swift `dw-translate`); Qt Windows/iOS show "helper missing". Worse in Cross: `news.feed.lang` defaults to the UI language, so a French UI opens the feed on "FR UNAVAILABLE". One shared Rust (or bundled-model) translator fixes all three pages.
2. **RBA / RBNZ market-implied odds missing on every platform (large)** — Cross has no wire scan, image fetch or OCR (banks/pricing.rs:766-825); it cannot reuse Qt's saved tables (different data folder `com.deepwater-terminal.cross`). Qt had them on macOS and iOS via Apple Vision, not on Windows. Fallback note untranslated.
3. **Page state lost on navigation + no preload (medium, app-wide)** — App.tsx mounts only the current page (`<Page key={id}>`), so week browsed, open reader/note, filters, tabs, scroll, Strength zoom reset on every visit; Qt keeps pages alive and preloads Overview/Recap/Bank Research etc. after launch.
4. **Theme colours don't reach canvases/SVG/inline colours (medium)** — no `themeColor()`/`onThemeChange` in src/pages/global or bank-research: Risk, Strength, Globe canvases, Banks SVG, Squawk icons, all of Market Hours, Bank Research globe/icons/PDF toolbar stay Deepwater-coloured in the other 10 themes.
5. **Squawk calendar pane details always empty (small–medium)** — Rust release type lacks frequency, economists' range, description, all-day flag (squawk_page.rs:82-87): no chips, generic expanded row, "All Day" events get a time and countdown.
6. **Bank Research save / print (medium)** — "Save a copy" writes straight into Downloads without a dialog (unreachable or failing on iOS/Android); print = 144 dpi raster + `window.print()` instead of PDFKit vector print (unverified in WKWebView, likely no-op on mobile). 20 MP render cap exceeds WebKit's 16.7 MP canvas limit (blank pages at high zoom on iOS).
7. **Squawk TERMINAL TV unverified (medium risk)** — Cross embeds YouTube on all five platforms (Qt: macOS player only, "Open on YouTube" elsewhere); Qt loaded the player under an https origin, Cross from `tauri://localhost` with none, so YouTube may refuse it (errors 152/153).
8. **Squawk/Recap never fetch the next week (small)** — week buttons / weekend roll-over show "No event loaded" unless News › Calendar was opened first; Recap has no `ensure()` and no `calendar-changed` listener.
9. **Squawk price ticker not live (small–medium)** — rebuilt from past move alerts: stale prices, faded moves stay.
10. **Test hooks mostly not ported (small–medium)** — DW_OVERVIEW_CLICK/HOVER, DW_STRENGTH_HOVER/ZOOM, DW_CAL_*, DW_FEED_*, Squawk hooks, Recap trace/scroll/hover, DW_BANKRES_HOVER/SCROLL, DW_GLOBE_LON; Overview tape/globe ignore `?tz=`/`?now=`.
11. **Minor (small)** — native instead of animated wheel scrolling; `title=` tooltips (nothing by finger); calendar row expansion rereads every week file; range panel date follows UI language; feed images decoded at full size (Qt caps 1400 px); HTML entity decoding partial in Bank Research; tape at display rate instead of 30 Hz; session table copied three times; Squawk footer shows LIVE before any feed answered; YouTube source appears in Sources only after Squawk opened; Bank Research `open_path` on mobile untested.

## Platform notes (Qt Apple-only pieces → Cross)
- Translation helper (Swift, macOS): Cross has nothing on any platform.
- Vision OCR (RBA/RBNZ, macOS+iOS): Cross has nothing on any platform.
- PDFKit (Bank Research, macOS/iOS; stubs on Windows): Cross uses pdf.js everywhere — ahead of Qt on Windows/Linux/Android for viewing, behind on print/save.
- YouTube player (macOS native): Cross iframe on all platforms, untested in production builds.
- No `#[cfg(desktop)]` or mobile stubs in any of these services: they behave the same on desktop, iOS and Android.

## Not established (needs the running app or a device)
Pixel match of HTML panels vs Qt painting; real CPU/fps of animations, globe and PDF canvases; YouTube embed per platform; pdf.js rendering and `window.print()` per webview; where saved copies land and whether `open_path` works on iOS/Android; whether live sources (Investing.com, image hosts) accept the Rust client; tz data completeness in Android/Windows webviews; background polling on mobile; whether the Rust feed parsing/classification/automated read gives exactly the C++ results on real feeds.

---
## Global › Overview and Global › Market Hours — Cross vs Qt

Qt paths are relative to <deepwater>/src. Cross paths are relative to cross-wt/cross/ (`src/…` = React, `src-tauri/src/…` = Rust).
Legend: ✅ same · ⚠️ different (how) · ❌ missing.

### Global › Overview

#### Page frame, layout, lifecycle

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

#### Market tape (top bar)

| Item | Qt | Cross | Verdict |
|---|---|---|---|
| 8 items EURUSD GBPUSD USDJPY XAUUSD WTI S&P 500 NASDAQ DOW, decimals | pages/global/overview/MarketTape.cpp:18-23 | src-tauri/src/services/quotes.rs:860-870 | ✅ |
| Quote source: QuoteHub, Yahoo spark, 20 s poll while shown, urgent first load, stale-cache rules | market/QuoteHub.cpp:24-143; MarketTape.cpp:32-66 | quotes.rs:31-41, 155-259, 888-919; src/pages/global/overview/TapeStrip.tsx:55-68 | ✅ |
| Change colours (green #5fbf7f, red, grey at 0.00) | MarketTape.cpp:91 | TapeStrip.tsx:26 (`--pos-tape`, theme.css:30) | ✅ |
| Scroll 37 px/s, seamless loop, faded ends, pixel snapping | MarketTape.cpp:24, 39-47, 155-177 | TapeStrip.tsx:91-105; TapeStrip.css:30-31 | ⚠️ same speed, but driven by requestAnimationFrame at the display rate (60/120 Hz) instead of Qt's shared 30 Hz FrameClock: more CPU/GPU than the Qt tape (not measured) |
| LIVE pill | MarketTape.cpp:180-186 | TapeStrip.tsx:130-133 | ✅ |
| Session clocks NY/London/Tokyo/Sydney, Open/Closed, hidden under 600 px | MarketTape.cpp:74-77, 188-204 | TapeStrip.tsx:107-151 | ✅ |
| Sessions follow DW_NOW / DW_TZ | global::nowUtc() (Sessions.cpp:31) | src/pages/global/overview/sessions.ts:36 uses `new Date()`; the ?tz/?now hooks exist only in market-hours/hours.ts | ⚠️ the Overview's tape and globe ignore the clock test hooks; the session table is copied three times in Cross (overview/sessions.ts, GlobePanel.tsx:48-58, market-hours/hours.ts:28-37) |

#### SQUAWK panel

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

#### RISK SENTIMENT panel

| Item | Qt | Cross | Verdict |
|---|---|---|---|
| Index: 7 components (VIX, trend, credit, AUD/JPY, copper/gold, stocks vs gold, BTC), 252-day percentiles, Yahoo 1d/5y cached 30 min | positioning/RiskIndex.cpp:12-20, 91 | src-tauri/src/services/risk.rs:1-16, 55, 129-182, 403 | ✅ |
| Reload every 30 min while shown, load on show | OverviewData.cpp:121-124, 138 | src/pages/global/overview/RiskPanel.tsx:431-449 (on mount + every 30 min unless the window is hidden) | ✅ |
| Gauge 0–100, ticks, zone segments, needle, value with halo, zone word, 1W / 1M chips, stacked layout < 520 | FeedPanels.cpp:481-590 | RiskPanel.tsx:193-331 (canvas in Qt coordinates) | ✅ |
| History · 1 year by zone, zone bands, legend shrinking, months (every other when narrow) | FeedPanels.cpp:591-659 | RiskPanel.tsx:336-417 | ✅ |
| ⓘ tooltip: method, components with raw → percentile, "Inputs fetched" | OverviewData.cpp:252-259; FeedPanels.cpp:469-479 | RiskPanel.tsx:77-88, 484-489 (Panel info) | ✅ |
| Status: NO DATA only with an error once loading is over, else CONNECTING… | OverviewData.cpp:261 | RiskPanel.tsx:91 (NO DATA for any answer without a value) | ⚠️ trivial wording difference |

#### CURRENCY STRENGTH panel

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

#### CENTRAL BANKS panel

| Item | Qt | Cross | Verdict |
|---|---|---|---|
| 8 rows Fed ECB BoE BoJ RBA RBNZ BoC SNB, names before data, CONNECTING… | FeedPanels.cpp:663-670; OverviewData.cpp:272 | src/pages/global/overview/BanksPanel.tsx:30-39; src-tauri/src/services/banks.rs:505-553 | ✅ |
| Columns: flag, bank (currency), rate %, next meeting dd MMM yyyy, cut/hold/hike %, dominant bold (ties to hold), narrow < 700 and phone < 520 columns | FeedPanels.cpp:691-743 | BanksPanel.tsx:87-99, 166-201 | ✅ + Cross-only "tight" (< 410 px: currency hidden, columns moved, BanksPanel.tsx:92-96) |
| Tooltips: rate source (name: range, publisher, note) and odds source / why none | FeedPanels.cpp:673-689; OverviewData.cpp:282-295 | BanksPanel.tsx:101-128, 217-231 (hover with a mouse, tap with a finger) | ✅ |
| Loaders and periods (rates 30 min, Fed schedule 24 h, Fed odds 15 min, ECB/BoC 60, BoE/BoJ/SNB 120, FJ 30, Polymarket 6 h) | macro/CentralBanks.cpp:324-343 | banks.rs:404-449 | ✅ (decisions are loaded by rates.rs for Economy › Rates, not needed here) |
| Sources declared (nyfed, federalreserve, ecb, boe, boc, snb, boj, montreal-exchange, polymarket, jpx, boj-stat, eurex, bis, yahoo): same ids, hosts, paces, terms, pages | CentralBanks.cpp:24-50; CentralBanksMore.cpp:26-36 | banks.rs:562-615 | ✅ |
| URLs and cache times (BIS WS_CBPOL, NY Fed EFFR, ECB DFR + €STR, BoE IADB, BoC Valet, SNB cube, Fed calendar, CME via Yahoo, m-x.ca CRA, BoE OIS zip, BoJ TONA + JPX CSV, Eurex FSR3) | CentralBanks.cpp:349-919; CentralBanksMore.cpp:122-317 | banks.rs:697-963; banks/pricing.rs:50-754 | ✅ (URLs and TTLs match one for one) |
| RBA / RBNZ odds: FinancialJuice "<bank> Interest Rate Probabilities" items from the wire → article og:image → OCR → parseFj validation → fj-tables.json | CentralBanksMore.cpp:348-487; macro/Ocr.h:7-11 (Apple Vision, macOS + iOS); platform/NonApple.cpp:15-17 (Windows: empty) | banks/pricing.rs:766-825: no wire scan, no image fetch, no OCR; only applies an existing fj-tables.json in Cross's own data folder (identifier com.deepwater-terminal.cross, tauri.conf.json:5, so the Qt file is never there) | ❌ RBA and RBNZ show "—" on every platform; Qt had them on macOS and iOS (Windows Qt also lacked them). The Cross note "…which this build does not have yet…" is a Cross-only string missing from fr.json/fr-cross.json: English in French |

#### GLOBAL MAP panel

| Item | Qt | Cross | Verdict |
|---|---|---|---|
| Dot globe (1.1° land grid, graticule 15°, tilt 18°, one turn / 2 min tied to the wall clock, 15 fps, radius ≤ 190), haze + atmosphere, session centres ringed by state | GlobePanel.cpp:17-129; ui/DotGlobe | src/pages/global/overview/GlobePanel.tsx:1-331; src-tauri/src/services/registry.rs:410-472 (globe_land_dots) | ✅ (also stops when scrolled away: Cross extra) |
| Atmosphere follows the theme's halo role on other themes | GlobePanel.cpp:69-73 | canvas colours fixed | ⚠️ (see Themes) |

#### ASSET REGISTRY panel

| Item | Qt | Cross | Verdict |
|---|---|---|---|
| Tabs ★ G20, AMERICA, EUROPE, AFRICA, ASIA, OCEANIA, ☆ WATCH; padding shrinks; setting `global.overview.registryRegion` | FeedPanels.cpp:746-783, 899 | src/pages/global/overview/RegistryPanel.tsx:15-18, 47-52, 75-87, 109-121 | ✅ |
| Rows: number, flag, translated upper-case name, badge (bank / BIS / WB), highlighted primary rows, row count, blinking cursor | FeedPanels.cpp:798-878; OverviewData.cpp:19-110, 303-322; macro/Registry.cpp:111-181 | RegistryPanel.tsx:20-26, 99-153; registry.rs:444-447 (+ test registry_table) | ✅ |
| ☆ watchlist toggle (shared `macro.watchlist`, user order), tooltips add/remove, empty WATCH text | FeedPanels.cpp:866-873, 891-895, 903-911, 831-834; macro/Watchlist.cpp | RegistryPanel.tsx:88-96, 139-146; registry.rs:459-468 (event watchlist-changed) | ✅ |
| Row tooltip = bank name | FeedPanels.cpp:910 (English bankName) | RegistryPanel.tsx:128-135 (translated in context "economy") | ⚠️ Cross translates where Qt showed English |
| Star shown on hover only, always on touch | FeedPanels.cpp:866-873 | RegistryPanel.css:56-65 | ✅ |

### Global › Market Hours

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

### Gaps ranked by importance

1. **RBA / RBNZ next-meeting odds missing on every platform** (Overview › Central Banks; the same `banks` service feeds Economy › Rates). Qt read FinancialJuice probability pictures with Apple Vision on macOS and iOS. Cross does not scan the wire, fetch the picture or run OCR at all, and it cannot reuse the Qt app's saved fj-tables.json because its data folder is different. Two ways to close it: a pure-Rust OCR (e.g. ocrs/rten, which needs model files), or per-platform plugins (Vision on macOS/iOS, Windows.Media.Ocr, ML Kit on Android), plus porting parseFj (CentralBanksMore.cpp:348-420) and the wire scan. **Large.** The fallback note is not translated into French: **small**.
2. **Squawk EN/FR machine translation missing** (Overview's Squawk panel). The button, the `global.overview.squawkFr` setting, the AUTO-TRANSLATED label and the translator-state tooltip are all gone. Qt translated on macOS only (Swift helper over Apple Translation) and showed the button everywhere. This needs a cross-platform translator: an Apple plugin on macOS/iOS and something else, or nothing, on Windows/Linux/Android. The same translator would serve News Feed and Session Recap. **Medium to large.**
3. **Themes do not reach the canvases, SVG or inline colours of either page.** Gauges, the strength chart, the globe, the banks table, the squawk icons and wire, and the whole Market Hours page (including the per-theme session colours) keep Deepwater colours on the 10 other themes. The fix is themeColor() at paint time plus a repaint on onThemeChange, which the appearance module already provides. **Medium.**
4. **No preload.** Qt builds the Overview hidden after launch and loads its ~67 requests ahead of time; Cross starts everything on the first visit. This is an app-wide mechanism, not just this page. **Medium.**
5. **Page state is lost on navigation.** Cross unmounts the page, so the Squawk scroll, the Strength zoom and the Registry scroll reset each time you come back; Qt kept the widgets hidden. **Small.**
6. **Test hooks missing:** DW_OVERVIEW_CLICK / HOVER and DW_STRENGTH_HOVER / ZOOM. The Overview's tape and globe also ignore ?tz / ?now. **Small.**
7. **Tape animation runs at display rate** (rAF at 60/120 Hz) instead of a 30 Hz clock, and the session table is copied three times. This is likely a CPU cost and a maintenance risk, not a visible gap. **Small.**
8. **Minor wording and translation differences:** the Risk panel says NO DATA where Qt still said CONNECTING; the Banks panel shows NO DATA when the call fails; the Registry tooltip is translated where Qt showed English. **Small.**

### Could not establish (needs the running app)

- Pixel faithfulness of the HTML/CSS panels (Squawk header wrap at 151 px, tab widths, registry row pitch 31.7) against the Qt captures.
- Real CPU/fps of the tape (rAF), the wire animation (Web Animations) and the globe, compared with the Qt baseline in docs/PERF-AUDIT-2026-11-17.md.
- Whether the Panel ⓘ tooltip (Risk, Strength) can be opened with a finger on iOS/Android. I did not read ui/Panel.tsx's touch handling in detail.
- Live answers of each central-bank source from inside the Tauri build on mobile (TLS, pacing, the 30 s Eurex pace). The code matches the Qt URLs, but I did not run it.
- Whether Intl time-zone data is complete in the Android System WebView and the Windows WebView2. Market Hours and the tape rely on it entirely, with no fallback.

---

## Cross vs Qt: Global › Session Recap and News › Squawk (fork B)

Paths: Qt = `<deepwater>/src/…`; Cross = `cross-wt/cross/…` (worktree of branch Cross).
Method: Qt read panel by panel (page, widgets, model, wire, ReleaseSource, WireBridge, TvPane/NativeTv, CalendarPane),
then the matching Cross code (React page + Rust services `recap.rs`, `recap/*`, `wire.rs`, `wire/*`, `squawk_page.rs`,
`calendar.rs` CalendarReleases). Nothing was run.

### Global › Session Recap

| Item | Qt | Cross | Verdict |
|---|---|---|---|
| 12 tracked markets (symbols, names, sections, decimals, hints), grid order | session-recap/RecapModel.cpp:11-30 | src-tauri/src/services/recap.rs:52-66 | ✅ same |
| 15-min bars, Yahoo, 60 d; cache 900 s first load / 90 s live reload; failed answer keeps earlier bars; generation per load | RecapModel.cpp:69-87 | recap.rs:199-241 (via quotes::candles + instruments::yahoo_of) | ✅ same |
| Stats per window (open = first bar open, hi/lo of closes, chg needs ≥2 bars), top mover | RecapModel.cpp:95-118 | recap.rs:160-196 | ✅ same |
| Session windows TKY 09:00–15:00, LDN 08:00–16:30, NY 08:30–16:00 local, DST-aware, weekends skipped, 62 days | wire/Sessions.cpp:9-46, RecapModel.cpp:41-49 | recap/sessions.rs:30-101,160-162 | ✅ same |
| Week windows (Tokyo Monday → NY Friday close, "today" in Tokyo), 9 weeks | RecapModel.cpp:50-64 | recap/sessions.rs:165-180 | ✅ same |
| Stale reload: every 120 s while shown, until 20 min after a window's close | RecapPage.cpp:114-117,250-256 | recap.rs:250-263,498-510 | ✅ same |
| Preload ahead of first visit (app::Preloadable, background lane) | RecapPage.cpp:85-86 | none; pages unmount on leave (src/app/App.tsx:44 `<Page key={id}>`) | ❌ missing (bars load on first visit; the Rust model survives later visits) |
| Selection kept across visits (page widget lives for the session) | RecapPage.cpp (widget kept) | App.tsx:44 remounts; SessionRecapPage.tsx:76-80 resets tab/selection (only the EN/FR choice is module-level, :30) | ⚠️ different: each visit reselects the newest window and SESSIONS tab |
| Strip: ✣, blinking dot + cursor (530 ms), title elided before the badge with tooltip, badge "TOKYO · LONDON · NEW YORK · UTC±h", phone hides title | RecapPage.cpp:31-68 | RecapWidgets.tsx:28-55, recap.ts:236-256 | ✅ same |
| RECAP REGISTRY header, SESSIONS / WEEKS tabs, hover colour | RecapWidgets.cpp:66-102 | RecapWidgets.tsx:58-78, SessionRecap.css:46 | ✅ same |
| Registry list: day bands / month bands, flag, name, LIVE pill, line 2 (times + UTC label, or week dates) + top mover, coloured change, "…" while loading, tooltip only when elided, "Loading 15-minute bars…" | RecapPage.cpp:258-289, RecapWidgets.cpp:105-180 | SessionRecapPage.tsx:39-70, RecapWidgets.tsx:91-124 | ✅ same (hover background is not gated on `(hover: hover)` here, so it can stick after a tap on phones, SessionRecap.css:58) |
| Session file title "SESSION FILE · NYC", big title, week dates, meta line (date · times, Breadth n↑ n↓, n releases / "— releases", n headlines), LIVE/CLOSED pill | CentreView.cpp:241-280 | CentreView.tsx:488-560 | ✅ same |
| AUTOMATED READ card: headline, lead, five sections, EN/FR toggle (session only, default = interface language), "UPDATED LIVE / COMPUTED BY DEEPWATER" label | CentreView.cpp:300-355, RecapModel.cpp:279-417 | CentreView.tsx:529-620, recap/read.rs (whole compose port, EN and FR texts) | ✅ same (Rust unit test checks one headline/lead) |
| WINDOW TIMELINE: up to 6 chips (biggest movers, click to trace), legend, hour / day gridlines + labels (phone skips touching labels), traced series with gradient, dashed OPEN line + label, min/max axis, hover crosshair with time / value / % box | CentreView.cpp:356-481 | CentreView.tsx:131-290,445-462 | ✅ same; touch: Cross sets the crosshair on pointer-down too (:625-627), Qt only on mouse move |
| Releases lane (diamonds by time, count when > 1, gold = high) and "calendar connecting…"; wire lane (bars per 15-min / 2-h bucket, counts ≥ 2, phone de-overlap), "no headline archived" | CentreView.cpp:482-529 | CentreView.tsx:290-333 | ✅ same |
| MOVES OF THE WINDOW: 4×3 cards (name, %, sparkline vs open, O / C values), "loading…" / "no bars", click to trace, subtitle on one or two lines | CentreView.cpp:532-580,594-601 | CentreView.tsx:348-406,633-660 | ✅ same |
| Traced market kept across refreshes of the same window once clicked, reset on another window | CentreView.cpp:63-71 | CentreView.tsx:417-436 | ✅ same |
| RELEASES IN THE WINDOW: time, flag, hollow diamond, title, A / F / P, tooltip with full name, date, values; empty texts connected / not connected | RecapWidgets.cpp:183-242 | RecapWidgets.tsx:142-196 | ✅ same |
| WIRE IN THE WINDOW: time, headline, asset tag chip, count in header, tooltip (source · date · text), click opens link (http only), archive note when the archive starts after the window | RecapWidgets.cpp:245-314, RecapPage.cpp:302-312 | RecapWidgets.tsx:198-225, recap.rs:340-353,487 | ✅ same |
| Releases source: the calendar (impact ≥ 2) when connected | RecapModel.cpp:120-127 | recap.rs:298-338 (calendar; falls back to the wire's archived release items when none) | ✅ same (Cross fallback is extra) |
| Selecting a window asks the calendar to load that range (`ReleaseSource::ensure`) | RecapPage.cpp:290-295, news/WireBridge.cpp:49-53 | wire.rs:219-229 trait has no `ensure`; CalendarReleases::releases reads recorded week files only (calendar.rs:1054-1079) | ⚠️ different: recorded weeks are read from disk (enough for past weeks: ForexFactory has only this / next week); no fetch is triggered |
| Refresh triggers: wire changed while the selected window is live; release source changed | RecapPage.cpp:108-110,241-247 | SessionRecapPage.tsx:126-145 (`wire-changed`, live windows and the last 3 days, coalesced 1.5 s; `recap-changed`) | ⚠️ different: no `calendar-changed` listener, so a moved time or new forecast without an actual shows on the next wire event only |
| Smooth wheel (≈150 px per notch, 150 ms OutCubic), pass-wheel in phone mode | RecapWidgets.cpp:24-50 | native `overflow-y: auto` | ⚠️ different (native scrolling) |
| Layout: 317 / centre / 373 at 1600, widen to 380 / 460, < 1366 two columns with whole-row list height, mode 1 (< 1024 × < 600), mode 2 (phone < 760) one scrolling column with 4½-row list | RecapPage.cpp:121-240 | SessionRecapPage.tsx:149-237 | ✅ same |
| Translations: context "wire", same English strings (QT_TRANSLATE_NOOP names, "%1 SESSION", "ddd dd MMM" formats…) | throughout | t("wire", …) throughout | ✅ same |
| Test hooks DW_RECAP_TAB, DW_RECAP_LANG, DW_RECAP_PICK | RecapPage.cpp:8-9,101-105,316-320 | `recapTab`, `recapLang`, `recapPick` URL params (SessionRecapPage.tsx:18,27-30,81) | ✅ same |
| Test hooks DW_RECAP_TRACE, DW_RECAP_SCROLL, DW_RECAP_HOVER, DW_RECAP_HOOK_MS | RecapPage.cpp:215,321-326 | none | ❌ missing |
| Sources: Yahoo (quotes), FinancialJuice / investingLive / Fed / ECB / BoE with page "global/session-recap" | wire/Wire.cpp:25-46 | wire.rs:43-100 (same ids, hosts, paces, terms, pages); Yahoo by services::quotes | ✅ same |
| Platforms | same on macOS / Windows / iOS | nothing platform-specific (no `cfg(desktop)`); iOS / Android get the same page | ✅ same |

### News › Squawk

| Item | Qt | Cross | Verdict |
|---|---|---|---|
| Wire feeds: FJ 60 s / 600 s idle, investingLive 120 / 900, Fed / ECB / BoE 600 / 1800; TTL active-5 s, no stale cache | wire/Wire.cpp:183-190,253-289 | wire.rs:351-359,705-783 | ✅ same |
| Source declarations (5 feeds) | Wire.cpp:25-46 | wire.rs:43-100 | ✅ same |
| youtube-embed source declaration | TvPane.cpp:16-21 (static, at launch) | squawk_page.rs:16-36: declared on the first `squawk_calendar` call | ⚠️ different: the Sources tab does not list it until Squawk has been opened once |
| RSS / Atom parsing (RFC 822 + zones, ISO, entities ×2, FJ prefix, ids guid → url → hash) | Wire.cpp:62-139 | wire/feed.rs | ✅ same, except the id of an item with neither guid nor link uses FNV, not qHash (feed.rs:108): such ids differ from the Qt archive's (dedup across a shared archive only) |
| Archive wire/YYYY-MM-DD.jsonl, same JSON keys, 3 live days, 70-day retention, `between()` day cache trimming | Wire.cpp:141-165,316-412 | wire.rs:142-198,386-496 | ✅ same |
| Movers: universe (indices but VIX, stocks, commodities, crypto, FX majors), thresholds 1/2/2/3/0.5 %, levels per symbol, stale-quote stamp | Wire.cpp:167-208,419-454 | wire/movers.rs, wire.rs:797-838 | ✅ same |
| Releases into the wire once an actual is out (last 3 days, impact > 0), attribution as source | Wire.cpp:474-492 | wire.rs:253-282, calendar.rs:1261 (connected at init) | ✅ same |
| Header: broadcast icon, SQUAWK, LIVE tag, subtitle hidden under 40 px room (tooltip), "%1 ITEMS" | SquawkWidgets.cpp:76-126 | WireColumn.tsx:35-59 | ✅ same |
| EN/FR headline translation toggle (macOS: Apple Translation through dw-translate; cache on disk; tooltip "Translate headlines (EN ⇄ FR)"; "Original: …" in row tooltips) | SquawkPage.cpp:66-72,203-229; news/Translate.*; news/translate/dw-translate.swift; WireBridge.cpp:60-75; SquawkWidgets.cpp:137-139,464 | WireColumn.tsx:6-8,51-55: always EN, dimmed, tooltip "Headline translation is not connected yet"; no translation service anywhere in src-tauri | ❌ missing on every platform. Qt has it on macOS only (Windows / iOS Qt builds show the same dimmed EN as Cross) |
| Phone tap area of the toggle and tabs (whole band height under the phone width) | SquawkWidgets.cpp:128-130,287-295 | buttons sized by CSS (SquawkPage.css) | ⚠️ different (not checked at 390 px) |
| Ticker: live moves of the instruments beyond their threshold NOW (Wire::movers(): live quote, since = level time), 48 px/s marquee, runs only while visible | Wire.cpp:456-472, SquawkWidgets.cpp:143-220, SquawkPage.cpp:65,114-115 | WireColumn.tsx:71-161: built from the newest mover ITEM per instrument within 24 h of the newest move (change and price as at that move), Web Animations marquee | ⚠️ different: shows stale prices, keeps instruments that came back under their threshold, drops none until a newer move; the Rust wire exposes no `movers()` |
| Tabs ALL / DATA / ⚡ MOVERS / RELEASES with counts (RELEASES count hidden when no calendar), setting `news.squawk.filter` (default DATA), list scrolls to top on change | SquawkPage.cpp:56-62,176-183 | SquawkPage.tsx:19,90-110, WireColumn.tsx:172-186,358-366 | ✅ same |
| Wire list: time, age (refreshed each minute), coin per kind, wrapped headline, mover row coloured %, release rebuilt in the interface language, hover, keeps reading position when items arrive, click opens http link, tooltip (source · date, mover note, "Click to open the source") | SquawkWidgets.cpp:300-476 | WireColumn.tsx:188-330 | ✅ same (wheel is native instead of the 160 ms animated scroll) |
| Empty texts (connecting / unreachable with errors / movers explanation / releases connected or not) | SquawkPage.cpp:184-198 | WireColumn.tsx:369-379 | ✅ same |
| Footer "Terminal Data · HH:MM:SS" + LIVE pill: lastFetch, else lastReceived (newest item received THIS run); LIVE when < 5 feeds fail and a stamp exists | SquawkPage.cpp:199-200, Wire.h:79-80 | WireColumn.tsx:381-390, wire.rs:654-668 | ⚠️ different: Cross falls back to the newest archived item, so at launch (or offline) it shows an old time with LIVE lit before any feed answered |
| TERMINAL TV: Bloomberg / Yahoo Finance / CNBC, buttons shorten when narrow, `news.squawk.tvChannel`, "Open on YouTube" (icon only < 620 px) with tooltip, caption with tooltip, muted autoplay embed, error → "no live" for the session and the pane shrinks to a message band, unloaded while hidden | TvPane.cpp:25-221 | TvPane.tsx:16-238, SquawkPage.tsx:31-67 | ✅ same behaviour |
| TV player host per platform | macOS: WKWebView added to the window (NativeTv.mm) with base URL https://deepwater-terminal.com/tv/ and `origin=` that host (TvPane.cpp:178,187); Windows and iOS: no player, message "The live player needs the system web view (macOS for now). Use Open on YouTube." (NativeTvStub.cpp, TvPane.cpp:125) | an `<iframe>` in the app's own web view on every platform (WKWebView macOS / iOS, WebView2 Windows, WebKitGTK Linux, Android WebView); `origin` set only when the page origin is http(s) (TvPane.tsx:37-42); `csp: null` (tauri.conf.json:24) | ⚠️ different, and wider than Qt (Windows, iOS, Android, Linux get a player). Whether YouTube accepts the embed from a `tauri://localhost` page (macOS, iOS, Linux production) or `http(s)://tauri.localhost` (Windows, Android) is untested; YouTube's referrer check (player error 152/153) is the likely failure, the Qt base URL existed for that reason |
| Player hidden while partly scrolled out (phones) | TvPane.cpp:138-150 | not needed (the iframe scrolls with the page) | ✅ |
| Compact calendar: search, week ‹ ›, 8 major chips + More… menu (All currencies / The 8 majors only / others), impact segments with counts, `news.squawk.calCountries` / `news.squawk.calImpact`, day headers with TODAY, next event in bold amber, countdowns every second, expand on click, tooltip, rows 59 / 46 px, phone two-line rows, weekend roll-over, footer stamp = calendar's last refresh | squawk/CalendarPane.cpp | squawk/CalendarPane.tsx (all present), squawk_page.rs:118-124 | ✅ same layout and interactions |
| Calendar event extras: frequency chip (+ "inferred"), economists' range chip, detail paragraph of the expander (Calendar::describe), all-day flag (no time, no countdown) | WireBridge.cpp:41-44, CalendarPane.cpp:237-377 | squawk_page.rs:82-87: always empty / false (wire::Release has no such fields, wire.rs:203-216) | ❌ missing data: no chips, the expander shows only the generic "title · impact · local" line, an "All Day" / "Tentative" event with impact > 0 shows a clock time and a countdown |
| Calendar asks the source to load this week and the next (`ensure`) on connect, on ‹ › and after a roll-over | CalendarPane.cpp:428-433,466-472,655 | CalendarPane.tsx:288-293 only reads; calendar.rs has `load(w)` (fetches "nextweek", :479-495) but nothing calls it from the pane | ❌ missing: the next week is fetched only if News › Calendar asked for it, so ‹ next › and the Saturday→Sunday roll-over can show "No event loaded for this week yet." |
| Calendar refresh triggers: ReleaseSource::changed (coalesced 200 ms) | CalendarPane.cpp:430 | CalendarPane.tsx:296-298: `wire-changed` + a 60 s timer (no `calendar-changed` listener) | ⚠️ different: a time or forecast change appears within a minute, not at once |
| Layout: 933 / 665 at 1600, left 520–1180 and ≥ 460 right, TV up to 42 % of height, calendar keeps filters + 2 rows, calendar ≤ 1200 centred; scroll mode for phones (< 760) and pages < 420 high | SquawkPage.cpp:81-174 | SquawkPage.tsx:24-67 | ✅ same (Cross comment says "down to 100 px of video", Qt header says 120 but both compute 100) |
| Page state across visits (list scroll, expanded rows, week shown) | widget kept for the session | App.tsx:44 remounts the page; TvPane keeps channel / no-live sets at module level (TvPane.tsx:25-27) | ⚠️ different: scroll, expanded rows and navigated week reset on each visit |
| Wire polling fast while shown, slow otherwise | SquawkPage.cpp:111-128 | SquawkPage.tsx:96-104 (also follows document visibility) | ✅ same |
| Translations: context "wire", same English strings (incl. comments "A"/"F"/"P" via tc) | throughout | t("wire", …) throughout | ✅ same |
| Test hooks DW_SQUAWK_TAB, DW_SQUAWK_SCROLL, DW_SQUAWK_HOVER, DW_SQUAWK_NO_TV, DW_SQUAWK_HOOK_MS | SquawkPage.cpp:5-6,56-57,116-120,234-250; TvPane.cpp:42,127 | none | ❌ missing |
| Platforms | Apple-only pieces: TV player (macOS only), translation helper (macOS only) | no `cfg(desktop)` / mobile stub in these services; same code on all five platforms | see rows above |

### Gaps, most important first

1. **Squawk headline translation (EN ⇄ FR) not ported** (large). Qt macOS translates headlines on device (Apple Translation via the `dw-translate` Swift helper, disk cache, "Original:" tooltips); Cross has no translation service at all, so the toggle is a dimmed EN on every platform. A cross-platform replacement needs a pure-Rust or web-view engine, or an online service (a source to declare and terms to check). The same missing service also hits News Feed (other fork).
2. **Release extras missing from the Rust `wire::Release`** (small to medium): frequency, inferred flag, economists' range, detail (Calendar::describe), all-day. Squawk's calendar pane has the UI but always receives empty values (squawk_page.rs:82-87). Fix: add the fields to `wire::Release`, fill them in `CalendarReleases::releases` (calendar.rs:1066-1075) as WireBridge.cpp:41-44 does.
3. **No `ensure()` on the release source** (small): the Squawk calendar pane never triggers the next-week ForexFactory fetch (‹ ›, weekend roll-over), and Session Recap never asks for a window's week. Add `ensure(from, to)` to the trait, implemented with `calendar::load(w)` for weeks without data, and call it where Qt does (CalendarPane.cpp:432,471,655; RecapPage.cpp:293).
4. **TERMINAL TV in production builds unverified** (medium, needs a run on each platform). Cross embeds YouTube in an iframe of the app's own page; on `tauri://localhost` (macOS, iOS, Linux) no `origin` is passed and the referrer is not http(s). Qt loaded the player under https://deepwater-terminal.com for that reason. Possible fixes: a remote host page, or a separate webview window / child webview with an https base. Android WebView autoplay rules are also untested.
5. **Squawk ticker is not the live movers snapshot** (small to medium): it is rebuilt from past mover items, so prices are stale and moves that came back under their threshold stay. Fix: a `pub fn movers()` in wire.rs (live quotes from the hub, levels' `since`), sent in the snapshot.
6. **Pages unmount on navigation; no preload** (medium, app-wide shell decision, App.tsx:44): Session Recap loses its selection and tab, and its bars are not preloaded as the Qt Preloadable did. Squawk loses its scroll, expanded rows and week.
7. **Footer LIVE / stamp before the first fetch** (small): Cross shows the newest archived time and a lit LIVE pill until a feed answers. Expose `last_received` (this run) as Qt does.
8. **Test hooks missing** (small): DW_RECAP_TRACE / SCROLL / HOVER / HOOK_MS; every DW_SQUAWK_* (TAB, SCROLL, HOVER, NO_TV, HOOK_MS).
9. **Calendar change events not listened to** (small): Squawk pane and Recap refresh on `wire-changed` (+ 60 s for the pane), not on `calendar-changed`.
10. Minor: youtube-embed source declared lazily (squawk_page.rs:33-36); recap row hover not gated by `(hover: hover)`; smooth animated wheel scrolling replaced by native scrolling; hash-based ids for feed items without guid/link differ from Qt's.

### Not established (needs the running app)

- Whether the YouTube embed plays in production builds on macOS, Windows, Linux, iOS and Android (player error 152/153, autoplay with `mute=1` and `playsinline`, Android `mediaPlaybackRequiresUserGesture`), and whether its postMessage state / error events reach the page under each origin.
- Visual faithfulness (fonts, letter spacing, baseline placement of HTML vs painted text, canvas sharpness on high-DPI phones), and the 390 px phone layouts of both pages. Also finger-sized tap targets on the Squawk tabs and toggle.
- Live behaviour: wire polling cadence when the window is hidden on mobile (background task suspension on iOS / Android stops the 10-min idle polling that keeps the archive complete; Qt iOS has the same OS limit), the ticker's Web Animation cost, Recap reload timing around closes.
- Whether fr.json really covers every "wire" string used (assumed from AGENTS.md; strings match the C++ ones I compared).

---

## News › Calendar and News › News Feed: Qt vs Cross

Qt paths are relative to <deepwater>. Cross paths are relative to `cross-wt/cross/`. Line numbers come from the files as they are now. Everything was read in code; nothing was run.

### News › Calendar

| Item | Cross | Qt | Cross file |
|---|---|---|---|
| Sources `forexfactory` (300 s pace, terms, 4 pages) and `myfxbook-calendar` (2 s pace) | ✅ same ids, hosts, paces, texts, pages | src/news/Calendar.cpp:24-31 | src-tauri/src/services/calendar.rs:48-75 |
| History sources `oecd` 3.5 s, `boc-valet` 1 s, `bls` 2 s | ✅ same | src/news/History.cpp:20-27 | services/calendar/history.rs:19-53 |
| FF export URLs `ff_calendar_{thisweek,nextweek}.json`, TTL 15 min, errors become a week note, "empty answer" | ✅ same | Calendar.cpp:254-303 | calendar.rs:505-581 |
| Myfxbook RSS, TTL 4 min, best match per event, period-tag guard, score ≥ 0.34 | ✅ same | Calendar.cpp:360-470 | calendar.rs:613-865 |
| Background for the whole session: Myfxbook every 5 min, FF every 30 min, official series hourly, wire data headlines become actuals, archived headlines rescanned per week | ✅ same (one 30 s tick loop instead of QTimers) | Calendar.cpp:155-162, 684-700; news/WireBridge.cpp | calendar.rs:1232-1271, 451-477, 960-992 |
| Week files `news/calendar/week-YYYY-MM-DD.json`: same JSON, merge keeps actuals, range and banks; the 2026-11-16 wrong-period actuals cleanup on read | ✅ same format (reads the Qt app's files) | Calendar.cpp:111-231, 305-326 | calendar.rs:220-400, 583-611 |
| Week notes ("No recording…", "Not published yet…", "unavailable (%1)") stored in English, translated at display | ✅ same (Txt::Tr ctx "news") | Calendar.cpp:182-187, 239-244 | calendar.rs:479-503, 1194-1211 |
| Release index of the recorded weeks built once on a worker | ⚠️ different: no index; every expand rereads all week files (in spawn_blocking). Results are the same, it is slower once there are many weeks | Calendar.cpp:472-517 | calendar.rs:1032-1050 |
| Release history: official series from 2000-01 (OECD startPeriod, Valet start_date, `year() >= 2000`), BLS 2 × 10 years, OECD retried once after 5 s, 12 h memory cache, "recorded calendar releases" fallback | ✅ same. **The known gap "macro history from 2000 only" is Qt behaviour, not a Cross gap**: Qt cuts at 2000 too | History.cpp:160-232 | history.rs:270-380 |
| Series definitions (18 OECD / Valet / BLS sources) | ✅ same set (string diff: nothing missing) | History.cpp | history.rs:107-210 |
| Official actuals (3 h TTL, "previous" check) | ✅ same | History.cpp:290-341, Calendar.cpp:662-682 | history.rs:395-470, calendar.rs:994-1028 |
| Filters: search (title, currency, country), week ◀ ▶, 8 country chips, More… menu for other currencies (ALL = global), IMPACT All/High/Medium/Low with counts | ✅ same (More… is an HTML popup, not a QMenu) | CalendarFilters.cpp:31-252 | src/pages/news/calendar/CalendarFilters.tsx:44-173 |
| Settings `news.calendar.countriesOff`, `news.calendar.impact` | ✅ same keys and values | CalendarFilters.cpp:43-44, 228, 245 | CalendarPage.tsx:54-63 |
| Filters 143 px, 109 px below 760 px tall; phone wrap rows; NewsFooter "Terminal Data · HH:MM:SS" + LIVE | ✅ same | CalendarFilters.cpp:56-100, 255-274 | CalendarFilters.tsx:145-205 |
| Table: column widths and scale (0.65–1.6), MIN/MAX then SURPRISE dropped when narrow, 2-line phone rows below 520 px, all-day under its NY date, sticky day header and pinned expanded row | ✅ same geometry | CalendarTable.cpp:111-150, 255-447 | CalendarTable.tsx:25-57, 150-276, 357-440 |
| Cell tooltips: no range (Econoday), actual source and time, consensus source, full title, values of hidden columns | ⚠️ native `title=` tooltips. Same texts, but nothing shows on touch screens (Qt on iOS also has no hover, so the result is about the same) | CalendarTable.cpp:554-575 | CalendarTable.tsx:129-148, 186, 211 |
| Smooth wheel scrolling (113 px per step, animated) | ⚠️ native browser scrolling | CalendarTable.cpp:630-636 | CalendarTable.tsx:457-468 |
| Click on the event name opens the description + HistoryCard; click on a value opens the range panel; clicking the same cell again closes it | ✅ same | CalendarTable.cpp:604-616, CalendarPage.cpp:43-46 | CalendarTable.tsx:179-213, CalendarPage.tsx:121-130 |
| HistoryCard: BARS/LINE, 5Y/10Y/20Y/MAX, avg/low/high, hover readout, drag to zoom, double-click to reset, phone layout, tap shows a point | ✅ same | HistoryCard.cpp | HistoryCard.tsx:47-448 |
| Range panel: 28 % width (380–452, 560 from 2400 px), slides in 280 ms, reflows the table at ≥ 1300 px and slides over it below; ✕, Esc closes; sources with links; scrolls with wheel or finger | ✅ same (CSS transition) | CalendarPage.cpp:95-138, 189-191; RangePanel.cpp | CalendarPage.tsx:131-194, Calendar.css:6-13, RangePanel.tsx |
| "Actual · … recorded %3" date in the panel's SOURCES | ⚠️ Qt formats it in English locale (`en.toString`); Cross uses qtDate (interface locale) | RangePanel.cpp:213-215 | RangePanel.tsx:189 |
| Phone / short-window scroll mode (width < 760 or height < 420), panel full width on a phone | ✅ same thresholds | CalendarPage.cpp:111-181 | CalendarPage.tsx:137-186 |
| Translations: every Qt "news" string of the page, service and History | ✅ all present (string diff: none missing) | — | — |
| Test hooks DW_CAL_WEEK / PANEL / EXPAND / SCROLL / CHART / PANEL_CLOSE / HOVER | ❌ not ported (the file says so). AGENTS.md asks for URL parameters | CalendarPage.h:19-21, CalendarPage.cpp:194-227 | CalendarPage.tsx:13 |
| State while the app runs (browsed week, expanded row, open panel, scroll) | ⚠️ Cross unmounts the page on navigation (app/App.tsx:43 `<Page key={id}>`), so coming back shows the current week from the top. Qt keeps the widget | — | src/app/App.tsx:38-44 |
| Platforms | ✅ no `#[cfg]`: the same service and page on all 5 platforms. Qt has no platform-specific code here either | — | — |

### News › News Feed

| Item | Cross | Qt | Cross file |
|---|---|---|---|
| 11 source declarations (investing-rss … boe-rss, news-images with 7 CDN hosts): ids, hosts, paces, terms, pages | ✅ same | src/news/Feed.cpp:25-51 | src-tauri/src/services/news.rs:46-150 |
| 8 feed groups, URLs and poll intervals (120/300/600/900 s) | ✅ same | Feed.cpp:264-283 | news.rs:160-235 |
| Default sources off: financialjuice, nasdaq, investing; switched-off sources never downloaded | ✅ same | Feed.cpp:336-349 | news.rs:237-245, 549-575 |
| 30 s poll tick, only while the page shows; TTL = poll − 5 s, `priority` ahead of image requests; per-URL errors, "served from cache after a failure" | ✅ same | Feed.cpp:311-312, 323-376 | news.rs:577-655 |
| Archive `news/feed/stories.json`, 4 days, at most 900 stories, dedup per publisher by title, future times clamped, central banks raised to score 2 | ✅ same (Qt file format) | Feed.cpp:290-411 | news.rs:394-500 |
| Topic / impact / lifestyle classification; lifestyle stories kept out of the lists | ✅ same (filtered in the snapshot, not in the page) | Feed.cpp classify, FeedWidgets.cpp:197-201 | news/classify.rs, news.rs:521 |
| Images: through net:: with TTL 7 days on the declared hosts; generated initials tile while loading or when missing | ⚠️ same source and cache. Qt decodes to ≤ 1400 px and keeps 128 MB; Cross sends the full bytes and the webview decodes them (blob URLs, 240 kept, failures retried after 5 min) | Feed.cpp:414-451, FeedWidgets.cpp:140-171 | news.rs:715-750, news-feed/StoryImage.tsx |
| Settings `news.feed.lang` (default: interface language), `news.feed.sourcesOff`, `news.feed.queue` (pruned of ids the feed no longer knows) | ✅ same keys and rules | FeedWidgets.cpp:174-194 | news-feed/FeedPage.tsx:36, 49-98 |
| WireHeader: MARKET WIRE, source chips (tooltip = site + last error + "Click to show / hide"), +N fold and menu, LIVE/STALE (< 20 min), clock, caption, story count, 2-row phone header | ✅ same. Switching a source on now polls at once (Qt waited for the next 30 s tick) | FeedWidgets.cpp:202-400 | FeedWidgets.tsx:47-196, FeedPage.tsx:118-122 |
| **FR auto-translation of headlines and article text** (Translate service: Apple Translation through the Swift helper dw-translate, 6000-entry disk cache, EN/FR/FR… chip, AUTO-TRANSLATED caption) | ❌ missing on every platform. The chip only toggles the setting; the text stays English; the caption says FR UNAVAILABLE; the tooltip gives the Qt NoHelper text. In Qt this works on **macOS only** (CMake builds the helper `if(APPLE AND NOT IOS)`); Qt Windows and iOS show the same "helper missing" state. This is the same gap as the known Squawk one, and here it also hits News Feed | src/news/Translate.h:12-21, Translate.cpp; CMakeLists.txt:153-167; FeedWidgets.cpp:343-363; FeedPage.cpp:176-184; Reader.cpp:91, 195, 279-286 | FeedWidgets.tsx:51-52, 134-146; Reader.tsx:8-9, 95; feed.ts:64 |
| Search also matches the French title | ❌ follows from the item above (Qt `tx(s.title)`) | FeedWidgets.cpp:206-207 | feed.ts:148 |
| Ticker: 24 stories, ≈ 40 px/s, pauses under the mouse, click opens | ✅ same (Web Animations) | FeedWidgets.cpp:403-500 | FeedWidgets.tsx:199-275 |
| Lead story choice (6/24/96 h windows, score, macro, image bonus), TOP IMPACT ranking over 48 h, 120 cards, two card columns from 1800 px | ✅ same | FeedPage.cpp:146-170, FeedWidgets.cpp:203-219 | feed.ts:142-196, FeedPage.tsx:104-105 |
| Filter bar: search + topic chips (wrap, tight mode); on a phone a chip keeps the filters in view | ✅ same | FeedWidgets.cpp FilterBar, FeedPage.cpp:52-58 | FeedWidgets.tsx:360-430, FeedPage.tsx:124-131 |
| Cards: hover "+" adds to the queue (tooltip), no "+" on phones, opening a story queues it | ✅ same (`.nf-card:hover .nf-plus`) | FeedWidgets.cpp:700-806 | FeedWidgets.tsx:444-500, NewsFeed.css:151-156 |
| LATEST HEADLINES: impact ≠ none, 36 h, high first, 60 rows; 5 rows inside the column on a phone | ✅ same | FeedWidgets.cpp:823-835, FeedPage.cpp:97-119 | feed.ts:198-205, FeedPage.tsx:153-196 |
| Desktop layout (headlines column 280–440 px, 0.204 W), phone layout below 760 px | ✅ same | FeedPage.cpp:69-119 | FeedPage.tsx:133-197 |
| Reader: BACK TO FEED, queue chips (✕ to remove, +N menu), meta, title, image, feed body (sanitised tags) or summary, READ ON <host> ↗, links relative to the story page, no scraping | ✅ same (opener plugin, http(s) only) | Reader.cpp:540-637, 60-256 | Reader.tsx:20-110, 430-560 |
| AUTOMATED READ: key points, mentioned, live quotes (quote hub while shown), tone, read time, orb, "Find in this article..." with highlight | ✅ same; quotes go through `news_reader_quotes` → services::quotes | Reader.cpp:258-460, 502-530 | Reader.tsx:160-420, news.rs:752-776, news/autoread.rs |
| Smooth wheel scrolling of the article (≈ 160 px per step) | ⚠️ native scrolling | Reader.h:95 | Reader.tsx |
| Translations of the page's strings | ✅ all Qt "news" strings present except "AUTO-TRANSLATED" (unused because there is no translator) | — | — |
| Test hooks DW_FEED_TOPIC / LANG / HOVER / OPEN / READER_SCROLL / FIND | ❌ not ported (no URL parameters) | FeedPage.h:22-24, FeedPage.cpp:202-229 | — |
| State while the app runs (open reader, topic, search, scroll) | ⚠️ the page is unmounted on navigation (app/App.tsx:43), so coming back shows the feed from the top with no topic. Qt keeps the widget (topic and search are not saved in either app) | — | src/app/App.tsx:38-44 |
| Platforms | ✅ no `#[cfg]` in news.rs: polling, images and the reader are the same on desktop, iOS and Android. Only difference: FR translation is missing everywhere, where Qt has it on macOS | — | — |

### Gaps ranked by importance

1. **FR translation of the News Feed (headlines, ticker, cards, reader article, key points, search on French titles): missing on every platform. Size: large.** Qt has it on macOS only. A French-speaking user on a Mac loses it. Because `news.feed.lang` defaults to the interface language, a French UI opens the feed showing "FR UNAVAILABLE". This is the same missing Translate service as Squawk's known gap, so one shared Rust service would serve both pages. Options:
   - Apple platforms: a Tauri plugin calling Apple's Translation framework in-process. That would also work on iOS, which Qt could not do.
   - Windows, Linux, Android: no on-device equivalent. They would need a local model or an external service, and the user would have to choose that.
2. **Page state lost on navigation. Size: medium, and it is app-wide.** Calendar loses the browsed week, the expanded row and the open panel. News Feed loses the open reader, topic, search and scroll. Qt keeps them. `App.tsx` renders only the current page with `key={id}`. The other page audits should see the same thing.
3. **Test hooks not ported (DW_CAL_*, DW_FEED_*). Size: small to medium.** AGENTS.md asks for them as URL parameters, so screenshot and regression checks of expanded rows, the range panel, chart modes and the reader cannot be scripted.
4. **Calendar: no release index. Size: small.** Every row expansion rereads all recorded week files. The data is the same, but it gets slower as weeks pile up.
5. **Smooth wheel scrolling (calendar table, article) is native scrolling instead. Size: small.** Looks different, works the same.
6. **Tooltips are `title=` attributes. Size: small.** There is nothing on touch, but Qt on iOS has no hover either.
7. **The range panel's "recorded" date uses the interface locale instead of English. Size: small.**
8. **News images are decoded at full size in the webview instead of capped at 1400 px. Size: small.** It is a memory question, not a functional one.

The known gap "macro history from 2000 only" is **not a Cross gap**. The Qt History service cuts at 2000 the same way (OECD `startPeriod=2000-01`, Valet `start_date=2000-01-01`, `dt.year() >= 2000`).

### What I could not establish without running the app

- Whether the canvas and HTML rendering match the Qt pixels: fonts (Rajdhani as the condensed face), the measured widths behind the column layout and chip folding, and the pinned day header and pinned expanded row while scrolling.
- Whether the live sources answer the Rust client the way they answer Qt. In particular whether Investing.com and the CDN image hosts accept the reqwest user agent, and whether FinancialJuice's 1/min pace holds. There are ignored live tests in both modules, but I did not run them.
- Webview behaviour on iOS and Android: blob-URL image memory, the Web Animations ticker on mobile, and finger scrolling of the range panel and of the HistoryCard (tap vs drag).
- Whether `parse.rs`, `classify.rs`, `autoread.rs` and `headline.rs` give exactly the C++ results on real feeds. I checked their structure and constants, not their output.

---

## News › Bank Research: Qt vs Cross

Qt reference: `src/pages/news/bank-research/{BankResearchPage,Columns,GlobeView,PdfPanel,Look}`, `src/banks/{Research,Registry,Pdf.h,Pdf.mm}`, `src/platform/NonApple.cpp`.
Cross: `cross/src/pages/news/bank-research/*` (paths below are relative to `cross/`), `src-tauri/src/services/research.rs` + `research/{notes,registry}.rs`, `services/registry.rs` (`globe_land_dots`).
`src/banks/Forecasts.h` is included by Columns.cpp but nothing in the page uses it, so it is out of scope here (it belongs to Positioning).

Legend: ✅ same · ⚠️ different (how) · ❌ missing

### Page frame, strip, layout

| Item | Qt | Cross | Verdict |
|---|---|---|---|
| Strip: icon, blinking dot, title "GLOBAL BANKING NETWORK — LIVE SURVEILLANCE", block cursor; the badge "%1 INSTITUTIONS · %2 REGIONS · SEC EDGAR" (21 / 3) | Columns.cpp:84-117, BankResearchPage.cpp:38-39 | BankResearchPage.tsx:40-61, 136-137 | ✅ |
| Narrow strip: the badge goes first, then the title tightens to 10 px and is elided | Columns.cpp:99-103 | BankResearchPage.tsx:47-49 | ✅ |
| Desktop columns: left 22.6 % (300…480), right 21.1 % (270…420), globe/PDF in the centre; PDF ≤ 1600 px, centred, with 15 px margins | BankResearchPage.cpp:127-140 | BankResearchPage.tsx:165-182 | ✅ |
| Phone (< 760, same `kCompactWidth`): strip, then one scrolling column (notes at max(480, vh-90), globe clamp(W·0.85, 300, 420), whole registry); an opened note covers everything under the strip | BankResearchPage.cpp:88-116 | BankResearchPage.tsx:140, 150-163 | ✅ |
| Cursors and dots blink on a 1 s period, in step with the globe frames | BankResearchPage.cpp:51-70 | BankResearch.css:9-13, 21, 138 (CSS animation) | ⚠️ not tied to the globe frames; looks the same |
| Esc closes the PDF | BankResearchPage.cpp:159-162 | BankResearchPage.tsx:121-126 | ✅ |
| A podcast or video opens in the browser, not in the reader | BankResearchPage.cpp:169 | BankResearchPage.tsx:112 | ✅ |
| Picking a bank (registry row or globe beacon) selects it in the registry and on the globe, filters the notes and goes back to the RESEARCH tab | BankResearchPage.cpp:184-188, Columns.cpp:436-441 | BankResearchPage.tsx:116-120 | ✅ |
| Preload (page built hidden and loaded after launch) | BankResearchPage.cpp:154-157 (app::Preloadable) | none (no preload mechanism in Cross) | ❌ the first visit waits for the feeds |
| State kept when you leave the page and come back (tab, bank/type filter, open note, scroll) | widgets persist for the whole session | App.tsx:44 `<Page key={id}>` unmounts the page | ⚠️ everything resets on each visit (affects every page) |
| Themes: every colour goes through `theme::map`, the HTML through `mapHex`, and the globe uses the theme roles | Columns.cpp passim, GlobeView.cpp:241-255, 341-344 | CSS literals are remapped by appearance.ts; inline `style` colours, SVG `fill`/`stroke`, and the globe canvas are not; the page never calls `themeColor` or `onThemeChange` | ⚠️ in themes other than Deepwater, the globe (canvas background #050402, navy sphere, gold land), the icons, the DATA/FILINGS colours and the toolbar glyphs keep the Deepwater colours |
| Test hooks: `DW_BANKRES_TAB`, `DW_BANKRES_OPEN` | BankResearchPage.h:21-22, .cpp:72-74, 197-203 | `?bankres-tab`, `?bankres-open` (BankResearchPage.tsx:71, 128-134) | ⚠️ `bankres-open` counts rows in the whole library, not in the filtered list on screen |
| Test hooks: `DW_BANKRES_HOVER`, `DW_BANKRES_SCROLL`, `DW_GLOBE_LON` (freezes the globe) | BankResearchPage.cpp:195-202, GlobeView.cpp:40-41 | none | ❌ |
| Settings read or written | none | none | ✅ |
| Translation (context "banks") | every string | `t("banks", …)` with the exact C++ texts; all literal and dynamic strings checked present in `src/i18n/fr.json` | ✅ |

### Left column (RESEARCH / NEWS / DATA / FILINGS)

| Item | Qt | Cross | Verdict |
|---|---|---|---|
| Four tabs with icons; width scaled from the 362 px reference, laid out from measured widths when a French label does not fit; 11 px below 340 px; +7 px tall on a phone | Columns.cpp:380-399, 545-562 | LeftColumn.tsx:261-272, 336-348 | ✅ |
| Header band per tab, block cursor, the "%1 today · N" counters (RESEARCH and NEWS), header tightened or elided when narrow | Columns.cpp:563-587 | LeftColumn.tsx:324-330, 349-354 | ✅ (elided by CSS max-width) |
| ALL BANKS dropdown: banks with Use::Full or with notes, then link-only banks "(LINK)", then the selected bank if missing | Columns.cpp:443-453 | LeftColumn.tsx:275-286 | ✅ |
| ALL PUBLICATIONS dropdown: the types present, as plural labels | Columns.cpp:454-457 | LeftColumn.tsx:285-288, data.ts:28-40 | ✅ |
| Dropdown look: the label tightens (spacing, then 11 px) before eliding; tooltip with the full label; ✓ on the current entry | Columns.cpp:128-166 | LeftColumn.tsx:64-107 | ✅ (HTML menu instead of a QMenu) |
| NEWS tab = SNAP and OPINION only | Columns.cpp:468 | LeftColumn.tsx:292 | ✅ |
| Notes grouped by day (TODAY / YESTERDAY / "ddd d MMM" / "d MMM yyyy"); labels follow midnight | Columns.cpp:177-182, 233 | data.ts:52-59, LeftColumn.tsx:139-141 (re-render each minute) | ✅ |
| Note row: logo, short bank name, topic chip (or the type for FORECASTS), age (m/h/d), title on 2 lines max, footer "PDF · OPEN IN TERMINAL" / "WEB · …" / "PODCAST · LISTEN…" / "VIDEO · WATCH…" | Columns.cpp:255-302 | LeftColumn.tsx:112-131 | ✅ |
| Hover wash, selected wash, 3 px shift on hover, press or selection | Columns.cpp:265-275 | BankResearch.css:86-90 | ✅ (hover only on hover-capable devices) |
| A row opens on release over the same row | Columns.cpp:309-317 | `onClick` (LeftColumn.tsx:118) | ✅ |
| Empty states: "NO NOTES FROM %1" with the reason and an "OPEN %1 ↗" link for linked or excluded banks; "LOADING THE BANKS' NOTES"; "NO NOTE MATCHES THE FILTERS" | Columns.cpp:476-487 | LeftColumn.tsx:295-312, 142-151 | ✅ |
| Changing the filter scrolls to the top; a refresh keeps the place | Columns.cpp:471-488 | LeftColumn.tsx:138 (viewKey) | ✅ |
| Smooth animated wheel scrolling (150 ms) | Columns.cpp:351-376 | native scrolling | ⚠️ cosmetic |
| DATA tab: RESEARCH SOURCES (READ / LINK / NONE with reasons and links), PODCASTS AND VIDEOS, REGISTRY paragraph with the SEC link; links go through the checked web opener | Columns.cpp:492-518, 343-345 | LeftColumn.tsx:166-208 | ✅ (colours are inline: not themed, see above) |
| FILINGS tab: up to 120 filings, newest first (date, form, bank as a link, description ≤ 80); asks EDGAR on its first visit | Columns.cpp:520-538, 430 | LeftColumn.tsx:210-234, BankResearchPage.tsx:101-103 | ⚠️ Cross shows "Download failed" once every filer has answered with nothing; Qt stays on "Loading…" forever |
| Sources footer: the research names, the terms, "%1 BANKS LINKED ONLY AND %2 EXCLUDED…"; below 760 px tall, 3 lines with the last elided and the full text as a tooltip | Columns.cpp:360-363, 400-410, 589-600 | LeftColumn.tsx:315-322, 368, BankResearch.css:133 | ✅ |

### Centre: globe

| Item | Qt | Cross | Verdict |
|---|---|---|---|
| Dot-matrix land (Natural Earth PBM, 1.1° grid), graticule, perspective camera 3 radii away, 36° tilt, radius 0.30·min side capped at 330 | GlobeView.cpp:63-105 | BankGlobe.tsx:15-18, 290-294; services/registry.rs:413-438 (same grid in Rust) | ✅ |
| Beacons with ticker chips, label priority (jpm, td, gs…), skipped when they overlap; arcs jpm-hsbc, wfc-mufg, db-mufg, ing-nmr, bac-san; radar sweep; rings; starfield with fixed seed 20261114; hint "SELECT A BEACON OR A BANK TO OPEN ITS FILE" | GlobeView.cpp:45-57, 173-…, 380-404 | BankGlobe.tsx:28-30, 96-160, 228-262 | ✅ |
| 15 fps (66 ms), spin 14°/s, sweep 23°/s; stops while hidden or while the PDF is open | GlobeView.cpp:58, 149-170 | BankGlobe.tsx:16, 270-305 (also stops when scrolled out of view or the window is hidden) | ✅ |
| Hover: pointer cursor, highlighted chip, tooltip "legal name · city"; a click selects the bank | GlobeView.cpp:208-224 | BankGlobe.tsx:309-324 (tooltip with a mouse only) | ✅ |
| Theme roles (ocean, land border, accent) | GlobeView.cpp:236-255, 341-344 | hard-coded Deepwater RGB (BankGlobe.tsx:18-25, 113) | ❌ the globe ignores the theme |
| Device pixel ratio | `devicePixelRatioF()` | `min(2, devicePixelRatio)` (BankGlobe.tsx:289) | ⚠️ capped at 2× |

### Centre: PDF reader (the known gap "Bank Research PDF pages")

What Qt does on each platform: CoreGraphics renders the pages and PDFKit prints (Pdf.mm). This works on **macOS** and **iOS** (on iOS, printing returns false: Pdf.mm:88-92). On **Windows**, `NonApple.cpp:8-13` returns empty results: `info()` reports 0 pages, so the reader shows "THIS FILE IS NOT A READABLE PDF" for every note (PdfPanel.cpp:74), and printing does nothing.
What Cross does: pdf.js in the webview (pdf.ts) on all five platforms. The bytes come from Rust (`research_pdf`, binary IPC) and pdf.js never touches the network. The fonts and wasm decoders are bundled. **On Windows Cross is therefore better than Qt.** On Linux and Android Qt has no build.

| Item | Qt | Cross | Verdict |
|---|---|---|---|
| Header: "TYPE · dd MMM yyyy, HH:mm" with a blinking cursor, logo + bank + elided title; ⤓ PDF / ⧉ SOURCE / × buttons with tooltips | PdfPanel.cpp:337-359, 525-556 | PdfPanel.tsx:289-301, BankResearch.css:183-201 | ✅ |
| Download: "DOWNLOADING THE PDF FROM HOST", "THIS NOTE HAS NO PDF · USE SOURCE…", "PDF UNAVAILABLE · ERR", "THIS FILE IS NOT A READABLE PDF", "LOADING" | PdfPanel.cpp:470-490, 74, 225 | PdfPanel.tsx:125-156, 330 | ✅ |
| PDF fetched once and cached under cache/banks/pdf/<sha1[16]>.pdf; no stale copy, priority, 60 s timeout; checks the `%PDF` magic; same error texts | Research.cpp:296-310 | notes.rs:681-706 | ✅ |
| Document title from the PDF's Title metadata (< 40 chars), otherwise "Monthly Forecasts" or the type | PdfPanel.cpp:473, 485-488 | PdfPanel.tsx:145-146, 280-282 | ✅ |
| Continuous pages, 10 px gap, fit width ≤ 1150 px, zoom 25-400 % in 10 % steps, Ctrl+wheel zoom, render deferred 150 ms during resize or zoom bursts, only visible pages ± half a screen, pages far away dropped, at most 20 MP per page | PdfPanel.cpp:52-242 | PdfPanel.tsx:14-18, 177-262 | ✅ (pdf.js canvases, not CG images) |
| Animated wheel scrolling; arrow / PageUp / PageDown keys on the focused view | PdfPanel.cpp:143-158, 55 | native scrolling, the view is not given focus | ⚠️ minor |
| Page field (Enter = go to page) and "/ N"; zoom percentage | PdfPanel.cpp:379-390, 452, 492-498 | PdfPanel.tsx:307-315 | ✅ |
| Fit width, rotate +90° | PdfPanel.cpp:140-141 | PdfPanel.tsx:317-318, 160-167 | ✅ |
| ≡ thumbnail strip (≤ 60 pages, 120 px wide, current page outlined, click to jump) | PdfPanel.cpp:245-291 | PdfPanel.tsx:67-93 | ✅ |
| Below 660 px: fit, rotate, save and print are hidden; below 520 px: the title too | PdfPanel.cpp:461-468 | PdfPanel.tsx:279, 305, 316-322 | ✅ |
| ⋮ menu: Save a copy…, Print…, Open in the default PDF viewer, Copy the PDF link, Open the note on the bank's website, "Document: %1 pages · %2 KB" | PdfPanel.cpp:431-451 | PdfPanel.tsx:342-356 | ✅ |
| **Save a copy** | save dialog (QFileDialog) starting in Downloads, written to a `.part` file then swapped, warning box on failure | `research_save_pdf` (research.rs:177-211): no dialog (the build has no dialog plugin); writes straight to Downloads as "name.pdf" / "name (2).pdf"; a 5 s toast shows the path or the error | ⚠️ no choice of name or folder. On iOS and Android the Downloads path is the app's sandbox or an app-specific folder (desktop.rs / android.rs `download_dir`), so the copy is likely unreachable, or fails if the folder does not exist (unverified) |
| **Print** | macOS: PDFKit print panel with the vector pages, scaled to fit; iOS: nothing; Windows: nothing | every page rasterised to PNG at 144 dpi, then `window.print()` (PdfPanel.tsx:44-64, BankResearch.css:239-245) | ⚠️ raster output, not vector. Whether `window.print()` works in WKWebView (macOS, iOS) and Android WebView is unverified; it is likely a no-op on iOS and Android |
| **Open in the default PDF viewer** | QDesktopServices on the cached file | `research_open_pdf`, opener `open_path` (research.rs:213-220); on mobile the plugin calls "open" with a raw cache path | ✅ desktop / ⚠️ mobile unverified (Android may need a content:// URI) |
| Copy the PDF link | QClipboard | `navigator.clipboard.writeText` | ✅ |
| Theme of the toolbar | `look::pdfToolbar` (Deepwater), `theme::roles().hover` (other themes) | CSS literal #4a4a49 remapped by appearance.ts | ⚠️ a different grey in other themes |
| Big pages on iOS | CG has no canvas limit | `MAX_PAGE_PX = 20e6` exceeds WebKit's 16.7 MP limit per canvas | ⚠️ risk: blank pages at high zoom on iOS (unverified) |

### Right column: registry

| Item | Qt | Cross | Verdict |
|---|---|---|---|
| Header "BANK REGISTRY — SYSTEMIC / INSTITUTIONS", blinking dot and cursor | Columns.cpp:642-651 | RegistryColumn.tsx:36-42 | ✅ |
| 21 rows: index, logo, name (elided), total assets ("$5.09T"), "• TICKER" chip or "—"; selected bar; hover | Columns.cpp:653-688 | RegistryColumn.tsx:44-59 | ✅ |
| Row height 35, ≥ 28 when short (then it scrolls), ≤ 46 above 1100 px; fixed 35 and no inner scroll on a phone | Columns.cpp:610-631 | RegistryColumn.tsx:22 | ✅ (native scroll, not the animated wheel) |
| Tooltip: legal name · city, "Total assets %1 %2 bn · balance sheet %3 / %4 filed %5 · SEC EDGAR XBRL" (English numbers, dates in the interface language) or "loading…", FSB note · NYSE ticker | Columns.cpp:699-716 | RegistryColumn.tsx:23-33, 61-64 (no tooltip on a phone) | ✅ |
| Click = select the bank | Columns.cpp:694-697 | RegistryColumn.tsx:50 | ✅ |

### Services and sources

| Item | Qt | Cross | Verdict |
|---|---|---|---|
| Source `ing-think`: think.ing.com, 2000 ms, same terms, pages news/bank-research + positioning/bank-positioning | Research.cpp:22-28 | research.rs:62-74 | ✅ |
| Source `bank-podcasts`: podbean / megaphone / art19, 2000 ms | Research.cpp:34-39 | research.rs:79-90 | ✅ |
| Source `bank-videos`: www.youtube.com, 1000 ms | Research.cpp:40-43 | research.rs:91-101 | ✅ |
| Source `sec-edgar`: data.sec.gov, 250 ms | Registry.cpp:16-21 | research.rs:37-48 | ✅ |
| Source `bank-research-links` (no hosts) | Registry.cpp:24-29 | research.rs:50-61 | ✅ |
| Polling at most every 15 min: ING RSS (30 min TTL), /articles/ and /snaps/ listings (1 h), 10 podcast/YouTube feeds (6 h / 3 h / 12 h for Morgan Stanley), /forecasts/ book (6 h); 25 items per feed; Shorts skipped; Morgan Stanley transcript cut; 320-character teaser | Research.cpp:50-69, 247-273 | notes.rs:565-644, 271-286, 478, 521 | ✅ |
| Parsing: ING URL → type and PDF URL; RSS dc:subject last tag; listing cards (data-date-raw); forecasts PDF named Month_YYYY | Research.cpp:138-245, 260-272 | notes.rs:289-298, 401-555 | ✅ (unit tests ported) |
| HTML → text | `QTextDocumentFragment` (every HTML entity) | `plain()`: tags stripped, numeric entities and ~30 named ones (notes.rs:211-269) | ⚠️ rarer named entities (`&aacute;`, `&oacute;`…) stay raw |
| Archive notes.json (same keys) in data/banks; merge keeps the earliest date and fills topic and summary | Research.cpp:151-190 | notes.rs:50-200 | ✅ |
| EDGAR total assets: companyconcept Assets, us-gaap or ifrs-full, forms 10-K/10-Q/20-F/40-F/6-K, preferring the filing currency; 24 h TTL; once per session | Registry.cpp:208-240 | research/registry.rs:285-382 | ✅ |
| EDGAR filings: submissions, forms 10-K/10-Q/20-F/40-F/6-K/8-K, ≤ 40 per bank, URL built from the accession number; 24 h TTL | Registry.cpp:244-275 | research/registry.rs:398-… | ✅ |
| Bank table: 21 systemic + 15 research-only banks, Use Full/LinkOnly/Excluded with the reasons, monogram logos | Registry.cpp:41-143, 159-191 | research/registry.rs:137-215, BankLogo.tsx | ✅ (counts 21/1/19/9 asserted by a test, research.rs:227-236) |
| Platform availability of the services | everywhere | no `#[cfg(desktop)]` in research*: the same on desktop and mobile | ✅ |

### Gaps, most important first

1. **Theme colours not applied** to the globe canvas, the inline SVG icons, the DATA/FILINGS inline colours and the PDF glyphs (no `themeColor` or `onThemeChange` in the page). In any theme other than Deepwater the centre stays a Deepwater-coloured square. Medium.
2. **Save a copy**: no save dialog (no dialog plugin), so the copy goes straight to Downloads. On iOS and Android the target is likely not user-reachable, or the save fails. Medium: add tauri-plugin-dialog on desktop and a share sheet or document picker on mobile.
3. **Print**: rasterised at 144 dpi through `window.print()`, which is unverified on macOS WKWebView and likely a no-op on iOS and Android (Qt printed vector pages through PDFKit on macOS). Medium.
4. **No preload, and the page state resets on every visit** (filters, tab, open note, scroll). This is app-wide in Cross, not specific to this page. Medium (app-wide).
5. **iOS canvas limit**: the 20 MP per-page cap is above WebKit's 16.7 MP, so pages can render blank at high zoom on iPhone or iPad. Small: cap at about 16 MP on mobile.
6. **Missing test hooks**: `DW_BANKRES_HOVER`, `DW_BANKRES_SCROLL`, `DW_GLOBE_LON`; `bankres-open` counts rows differently. Small.
7. **Open in the default PDF viewer on mobile**: a raw cache path is passed to the opener plugin (Android may need a FileProvider URI). Small (needs a check).
8. **HTML entity decoding** is a short list (rare accented entities stay raw in titles and teasers). Small.
9. Cosmetic: no animated wheel scrolling (notes, registry, PDF); no keyboard paging in the PDF view; globe DPR capped at 2; a different toolbar grey in other themes. Small.
10. Cross is better than Qt in two places: the PDF reader works on Windows (Qt shows "THIS FILE IS NOT A READABLE PDF" there) and on Linux and Android; and FILINGS reports a failure instead of loading forever.

The porters' known gap "Bank Research PDF pages" is **closed in the code**: pdf.js renders, zooms, rotates and shows thumbnails on every platform. What remains are save, print and open-externally on mobile, and the iOS canvas limit.

### What I could not establish (needs the running app or a device)

- Whether pdf.js really renders the ING PDFs correctly in WKWebView (macOS, iOS), WebView2 and Android WebView: bundled fonts, wasm decoders, the worker loading from the app's asset protocol.
- Whether `window.print()` opens a print dialog in Tauri on macOS, and whether it does anything on iOS and Android.
- Where `research_save_pdf` writes on iOS and Android (`download_dir` in the sandbox), and whether the folder exists.
- Whether `open_path` on a cache file works on Android and iOS.
- The real CPU cost of the canvas globe at 15 fps compared with Qt, and the memory of pdf.js canvases on phones.
- Visual parity (fonts, spacing, the 3 px row shift, the blinking phase); only the code was compared.

---

