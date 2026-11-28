# Cross vs Qt audit: Market (5 pages) and Sources (2 pages)

Read-only audit, 2026-11-22. Qt = `<deepwater>` on `main` (paths below start at `src/`). Cross = branch `Cross`, worktree `scratchpad/cross-wt/cross` (paths start at `src/` for React and `src-tauri/src/` for Rust). Nothing was built or launched: every verdict comes from reading both implementations.

**Overall:** all seven pages are close, line-by-line ports. Layout constants, computations, settings keys, phone layouts, tooltips and French strings match (fr.json is generated from the Qt .ts files, and I checked the strings by script for Watch and Sources). The source registry matches 68 for 68. The real differences fall into a few groups:
- **Shared by several pages:**
  - Colours drawn on canvases and in inline styles ignore the 10 non-Deepwater themes.
  - Cross unmounts a page when you leave it, so its session state is lost.
  - There is no background preload.
  - Some `DW_*` test hooks were not ported.
- **Sources only:** one real bug in how Cross loads source health, which affects both Sources pages.

Legend: ✅ same · ⚠️ different (how) · ❌ missing.

---

## Market › Markets Watch (with the instrument sheet)

Qt `src/pages/market/watch/`, Cross `src/pages/market/markets-watch/` (mw/) + `src-tauri/src/services/watch.rs`, `watch/*.rs`. The 127-instrument catalogue and the curated panel orders were diffed: identical.

| Item | Qt | Cross | Status |
|---|---|---|---|
| Hero ("MARKET WATCH", "N LIVE MARKETS · QUOTES REFRESH EVERY 20S", one line on short windows) | WatchPage.cpp:90,250,302; WatchList.cpp:30-41 | mw/WatchPage.tsx:287; Board.tsx:38-48 | ✅ |
| Search box + matching (label, name, symbol without "/", Yahoo ticker) | WatchPage.cpp:91-92, 218-225 | WatchPage.tsx:224-231, 288; Board.tsx:69-75 | ✅ |
| Keys: "/" focuses search (any layout), Esc clears, Enter opens first market | WatchPage.cpp:392-416 | WatchPage.tsx:201-213, 272-279 | ✅ |
| Category pills with counts, wrap on phone | WatchPage.cpp:249,294; WatchList.cpp:89-131 | WatchPage.tsx:289; Board.tsx:108 | ✅ |
| 4 stat cards (breadth, avg move, leader, laggard) + tooltips | WatchPage.cpp:256-277; WatchList.cpp:184-234 | WatchPage.tsx:244-256; Board.tsx:154-191 | ✅ |
| CHANGE OVER 1D/1W/1M, ORDER default/performance/A-Z | WatchPage.cpp:95-96, 242-244 | WatchPage.tsx:236-237, 261-264, 293-294 | ✅ |
| Settings `market.markets-watch.category/period/order` | WatchPage.cpp:121-131 | WatchPage.tsx:158-166, 215-220 | ✅ same keys |
| 6 panels (curated order, count + avg, columns, zebra, hover, icons, company names, "No match") | WatchPage.cpp:99-116; WatchList.cpp:280-358 | watch/labels.rs:115-120; Board.tsx:203-276; Icons.tsx | ✅ |
| Row click opens sheet; name / reference-close tooltips | WatchList.cpp:369-386; WatchPage.cpp:212 | Board.tsx:262-275; WatchPage.tsx:268-270 | ✅ (HTML `title`) |
| Masonry 3-8 columns, spans, single-category view | WatchPage.cpp:283-364 | WatchPage.tsx:21-130 | ✅ same algorithm |
| Phone layout (< 760) | WatchPage.cpp:369-390 | WatchPage.tsx:40-63 | ✅ |
| Live quotes: Yahoo spark, chunks of 20, 20 s poll while shown, stale-on-error | market/QuoteHub.cpp:23-149 | services/quotes.rs:33-40, 103, 238-291; watch.rs:169-176 | ✅ |
| 1W/1M history: 3 months of daily closes, 30 min TTL, retry 1/10 min | WatchHistory.cpp:15-79 | watch/history.rs; watch.rs:105-117 | ✅ |
| Board paused while the sheet is open | WatchPage.cpp:184-199 | WatchPage.tsx:188-197, 285 | ✅ |
| Eased wheel scroll (380 ms), hidden scroll bar | WatchPage.cpp:86-88, 401-408 | Watch.css | ⚠️ native scrolling, no easing |
| Warm glow dropped on light themes | WatchPage.cpp:40-47 | Watch.css `.mw-board` | ⚠️ always drawn |
| **Themes** (theme::map everywhere, light variants) | everywhere | watch.ts:90-98 hard-coded `C`, paint.ts, chartModel.ts, inline colours | ❌ canvases and inline colours never call `themeColor()` and do not repaint on `dw-theme-changed`; only .css colours follow the theme |
| Preload 4 s after launch | app/MainWindow.cpp:124; WatchPage.cpp:178-182 | — | ❌ app-wide |
| State kept across navigation (search, open sheet, chart drawings / timeframe / indicators) | widget persists | app/App.tsx:38-44 unmounts | ⚠️ lost on every tab change (only category/period/order survive, via settings) |
| Test hooks DW_WATCH_STATE / SHEET | WatchPage.cpp:149-160 | WatchPage.tsx:167-179 (`?watch-state`, `?watch-sheet`) | ✅ |
| Test hooks DW_WATCH_SCROLL / HOVER / LOADING | WatchPage.cpp:161-164; InstrumentSheet.cpp:115-120 | — | ❌ |
| Translation (context "watch", disambiguations) | — | watch.ts:63, 137-140; chartModel.ts:26-32 | ✅ checked by script |
| Platforms | macOS, Windows, iOS | lib.rs:126-135, no cfg | ✅ + Linux, Android |
| Sheet: header, ×, Esc closes | InstrumentSheet.cpp:511-535 | InstrumentSheet.tsx:59-63, 138-143 | ⚠️ Esc with a chart menu open closes the whole sheet (QMenu consumed it) |
| Sheet layouts (< 1180 stacked, > 1700 wide, phone) | InstrumentSheet.cpp:418-496 | InstrumentSheet.tsx:66-128 | ✅ |
| Card states (loading / computing / connecting / not connected / message / ready) | SheetCards.cpp:100-198 | SheetCards.tsx:26-80, 371-377 | ✅ |
| Retail card (Myfxbook), COT card, Data Compare, Meeting Compare | InstrumentSheet.cpp:243-362 | watch/sheet.rs; SheetCards.tsx:205-321 | ✅ (Cross also falls back to annual unemployment) |
| Technical tiles (6, 3×2 on phone) | InstrumentSheet.cpp:133-213 | watch.rs:268-280; SheetCards.tsx:330-359 | ✅ |
| Index performance, seasonality by month, year path (hover readouts) | InstrumentSheet.cpp:216-240, 364-416 | watch/calc.rs:143-203; watch.rs:307-335; SheetCards.tsx:369-550 | ✅ |
| Cards refresh on Retail / Macro / Banks changes | InstrumentSheet.cpp:72-74 | InstrumentSheet.tsx:54-55 | ✅ |
| Chart: timeframes 1m…1M (4h from 1h), live point folded | CandleChart.cpp:43-58, 162-228 | watch/chart.rs:17-30; CandleChart.tsx:64-114 | ✅ |
| Ranges, %/log/auto, UTC clock, chart types, compare menu, indicators | CandleChart.cpp:59-71, 515-540, 1004-1035 | chartModel.ts:20-34, 430+; CandleChart.tsx:115-148 | ✅ (in-page menus) |
| Drawing tools (trend, fib, XABCD, position, brush, text, emoji, measure, zoom, magnet) | CandleChart.cpp:478-513, 906-966 | chartModel.ts:395-430; CandleChart.tsx:196-263 | ✅ |
| Pan, axis drag, double-click reset, wheel zoom, swipe, nav buttons | CandleChart.cpp:885-891, 968-984, 1050-1057 | CandleChart.tsx:158-165, 234-280 | ✅ |
| Right-click menu | CandleChart.cpp:1136-1153 | CandleChart.tsx:287-304 | ✅ ("Remove all" hidden instead of disabled) |
| Snapshot to clipboard + toast | CandleChart.cpp:1155-1161 | CandleChart.tsx:169-186 | ⚠️ `navigator.clipboard.write(ClipboardItem)`: if the webview refuses (WebKitGTK / Android possible), it fails silently and the toast still says "copied" |
| Chart settings kept between sheet openings | sheet created once (WatchPage.cpp:185) | sheet unmounted on close (WatchPage.tsx:305) | ⚠️ back to 4h / candles each time |

Sources for this page: 14 in both apps (yahoo, myfxbook, cftc, bis, oecd, worldbank, eurostat, estat, nyfed, federalreserve, ecb, boe, boc, snb, boj) with the same ids and pages.

---

## Market › Seasonality

Qt `src/pages/market/seasonality/` + `src/seasonality/`; Cross `src/pages/market/seasonality/` + `src-tauri/src/services/seasonality.rs`, `seasonality/stats.rs`.

| Item | Qt | Cross | Status |
|---|---|---|---|
| Title strip "Seasonality Lab", subtitle cut short on phone | SeasonalityPage.cpp:221-237 | SeasonalityPage.tsx:106-121 | ✅ |
| SUMMARY / ADVANCED rules; size classes < 1200 / < 2200 / ≥ 2200 | SeasonalityPage.cpp:37-71, 106-123 | SeasonalityPage.tsx:30-64, 93-104 | ✅ |
| Phone (compact or height < 420): toolbar wraps and scrolls, one column | SeasonalityPage.cpp:75-103, 239-255 | SeasonalityPage.tsx:68-86, 252-256 | ✅ |
| Settings `market.seasonality.asset/.years/.outliers` | SeasonalityPage.cpp:149-153, 193-205 | SeasonalityPage.tsx:162-177, 263, 326, 343 | ✅ |
| Compare / actual / index / period kept for the session | session | lost on every page switch | ⚠️ |
| Asset menu: FX majors then 127 instruments, tags, search on name + ticker; keyboard Up/Down/Enter/Esc | SeasonalityPage.cpp:126-144, 429-439; SeasonWidgets.cpp:366-396 | seasonality.rs:169-182; SeasonalityPage.tsx:88-91, 293-311; Toolbar.tsx:225-272 | ✅ |
| Years 10/15/20, outlier filter (> 1.5σ) with note, compare menu + "None" | SeasonalityPage.cpp:295-309, 339-342, 440-454 | SeasonalityPage.tsx:195-241, 319-345 | ✅ |
| Prev/Next, Actual, Index, Refresh | SeasonalityPage.cpp:402-418, 465-472 | SeasonalityPage.tsx:268-281 | ⚠️ Cross Refresh skips its 30 min memory cache (the HTTP cache still applies) |
| Period segments Full/H1/H2/Q1-Q4 | SeasonalityPage.cpp:391-399 | SeasonalityPage.tsx:258, 279 | ✅ |
| Trend chart: drag a period, × Clear, crosshair + tooltip, TODAY, "DRAG TO SELECT", legend, footnote | SeasonWidgets.cpp:466-588, 646-669 | Cards.tsx:102-307 | ✅ (pointer events: touch works too) |
| Toolbar tooltips | SeasonWidgets.cpp:154-172 | Toolbar.tsx:90, 196 | ⚠️ native `title` instead of styled tooltips |
| Win-rate pie, returns, best/worst month, volatility ratio; weekday / month / per-year bars; risk card | SeasonWidgets.cpp:680-994 | Cards.tsx:380-622 | ✅ |
| Data: Yahoo v8 daily over 20 years + previous December, TTL 1800 s, same cache key | seasonality/Seasonality.cpp:295-306; market/Candles.cpp:95-103 | seasonality.rs:102-147 | ✅ |
| Stats engine | seasonality/Seasonality.h:13-39 | seasonality/stats.rs | ✅ ported (formulas spot-read, not proven equal) |
| Loading / error texts | SeasonalityPage.cpp:269-327 | SeasonalityPage.tsx:213-231 | ✅ |
| Eased wheel scrolling (SmoothScroll) | SmoothScroll.h | native | ⚠️ |
| Test hooks DW_SEASON_ASSET / COMPARE / TOGGLES / PERIOD / MENU / SCROLL / HOVER | SeasonalityPage.cpp:475-508 | — | ❌ all 7 |
| Translation ("seasonal"), platforms | — | fr.json; no cfg | ✅ |

Sources: only `yahoo`, in both apps.

---

## Market › Fundamental Heatmap

Qt `src/pages/market/fundamental/` + `src/fundamental/`; Cross `src/pages/market/fundamental-heatmap/` + `src-tauri/src/services/fundamental.rs`, `fundamental/score.rs`.

| Item | Qt | Cross | Status |
|---|---|---|---|
| Sticky strip (glyph, pulse, title + cursor, badge, ⓘ rules tooltip; phone variant) | FundamentalPage.cpp:326-400 | FundamentalPage.tsx:220-244; Fundamental.css:16-37 | ⚠️ the ⓘ tooltip opens only over the badge or ⓘ (Qt: anywhere in the right 360 px), mouse only |
| Layout breakpoints (< 1240, 1240-1728, wider to 640, cap 2560, phone < 760) | FundamentalPage.cpp:50-62, 110-152 | FundamentalPage.tsx:33-71 | ✅ |
| 8 score cards, click selects, fresh gold border 1.5 s, 2 rows on phone | FundWidgets.cpp:100-159; FundamentalPage.cpp:268-274 | CardStrip.tsx:37-151; FundamentalPage.tsx:168-172 | ✅ |
| Macro file title, flag, currency, gold rule | FundamentalPage.cpp:166-181 | FundamentalPage.tsx:253-261 | ✅ |
| Policy card + 5Y/10Y/20Y/MAX (10Y default, not saved) | FundWidgets.cpp:370-545 | PolicyCard.tsx:13-260 | ✅ (the range resets on page switch) |
| History charts: 0.6 s draw-in, crosshair | FundWidgets.cpp:163-360 | HistoryChart.tsx:40-240 | ✅ |
| Automated read (headline, paragraph, 3 bullets) | fundamental/Fundamental.cpp:~280-390 | fundamental/score.rs | ✅ |
| Pair comparator (7 tabs, default rules, tooltips, verdict) | FundWidgets.cpp:622-740 | Comparator.tsx:20-104 | ✅ (+ tap tooltip) |
| Heatmap 8×6, cell / score tooltips, phone rows | FundWidgets.cpp:880-912 | Heatmap.tsx:59-130 | ✅ |
| "%1 RELEASE DETAIL" toggle | FundamentalPage.cpp:85-108, 155-243 | FundamentalPage.tsx:75-100, 284-352 | ✅ |
| Footer + method text | FundamentalPage.cpp:24-32, 244-250 | FundamentalPage.tsx:288-291 | ✅ |
| Default = strongest currency; `market.fundamental.ccy` | FundamentalPage.cpp:283-323 | FundamentalPage.tsx:122-149; fundamental.rs | ✅ |
| Inputs: BIS / OECD / World Bank fallback "(yr)" / bank rates mapping | fundamental/MacroSource.cpp:17-130 | fundamental.rs rebuild() | ✅ |
| Rebuild debounced 300 ms on data change; status texts | MacroSource.cpp:53-72 | FundamentalPage.tsx:161-163; fundamental.rs status() | ✅ |
| Background preload (kPreloadPages) | app/MainWindow.cpp:118-150; FundamentalPage.cpp:409 | — | ❌ first visit waits for ~39 BIS/OECD/World Bank requests (unless another page started the macro store) |
| Hooks DW_FUND_INPUT / CCY / OTHER / DETAIL / SCROLL / FRESH | Fundamental.cpp:447-457; FundamentalPage.cpp:411-419 | fundamental.rs (env); FundamentalPage.tsx:150-160 (`?fund-*`) | ✅ |
| Hooks DW_FUND_HOVER, DW_FUND_REVEAL | FundamentalPage.cpp:299-301, 420-435; FundWidgets.cpp:182-184 | — | ❌ |
| Eased scrolling | SmoothScroll | native | ⚠️ |
| Translation, platforms | — | fr.json; no cfg | ✅ |

Sources: none of its own. It reads the macro store (bis, oecd, worldbank, eurostat, estat) and the central banks (nyfed, federalreserve, ecb, boe, boc, snb, boj), all declared the same way in Cross.

---

## Market › Technical Heatmap

Qt `src/pages/market/technical/` + `src/analytics/`; Cross `src/pages/market/technical-heatmap/` + `src-tauri/src/services/technical.rs`, `technical/read.rs`.

| Item | Qt | Cross | Status |
|---|---|---|---|
| Title strip, pulse, badge LOADING n/m + bar, COMPUTED, tooltip listing instruments with no history | TechnicalHeatmapPage.cpp:67-70, 215-234 | TechnicalHeatmapPage.tsx:166-181, 202, 344 | ✅ |
| 6 KPI cards, accents, tooltips, compact under 175 px; market lean bar | :72-105, 236-251, 310-316 | :28-37, 151-161, 274-313 | ✅ |
| Category / trend chips with counts; search (moves into the strip when tight) | :107-115, 183-184, 323-331 | :106, 183-195, 230-238, 345-352 | ✅ |
| Filter / sort (stable, default TREND desc, header toggles); selection rules | :133-136, 172-201; HeatTable.h:65 | :50-51, 99-148 | ✅ |
| Heat cells: words, fills, tooltips, sort keys | HeatCells.cpp:22-141 | cells.ts | ✅ (spot-checked) |
| Responsive columns (drop STRUCTURE, then VOLUME) | HeatTable.cpp:121-187 | HeatTable.tsx:21-88 | ✅ |
| Cell / instrument tooltips | HeatTable.cpp:295-308 | HeatTable.tsx:179-210 | ⚠️ native `title` (browser delay) |
| Hover, fade-in rows, legend, empty / loading text, pinned header | HeatTable.cpp:254-261, 282-358, 448 | css:121-138; HeatTable.tsx:90-103, 177, 253-271 | ✅ |
| Signal file (cursor, price, trend pill, radar 600 ms, 6 reads, footnote) | SignalFile.cpp:16-182 | SignalFile.tsx:10-144 | ⚠️ no short "Hover the panel for the full rules." fallback |
| Live prices (QuoteHub, else last close) | :146-147, 165-170, 253-262 | :71-95; technical.rs:291-294, 368-372 | ✅ |
| Phone (< 760) / short (< 420) layouts, signal file as a sheet | :270-464 | :197-265, 354-382; HeatTable.tsx:190-231 | ✅ |
| Scanner (proxies first, generations), read rules, ETF volume proxies | analytics/Scanner.cpp:13-90; Technical.cpp:19-117 | technical.rs:121-251; technical/read.rs:254-296 | ✅ |
| Rescan when ≥ 30 min old, refresh every 30 min while visible | :63, 142-143, 478-493 | technical.rs:43-62, 296-307 | ✅ |
| Preload at launch | :489; app/MainWindow.cpp:123 | — | ❌ first visit waits for ~150 Yahoo series |
| State across tab switches | persists | unmounted | ⚠️ filters, sort, selection, scroll reset |
| Themes | theme::map, mkit::readable | literal inline / SVG colours | ⚠️ only .css colours follow the theme |
| Translation | "technical" | `t("technical", …)` | ⚠️ Rust error strings ("not enough history", "no data") stay English |
| Test hooks DW_TH_CATEGORY / TREND / SEARCH / CATEGORY_AT / HOVER / HOVER_AT / FILE | :149-162 | TechnicalHeatmapPage.tsx:14 says "Not ported" | ❌ |
| Platforms | macOS / Windows / iOS | no cfg | ✅ |

Sources: only `yahoo`, in both apps.

---

## Market › Liquidity

Qt `src/pages/market/liquidity/` + `src/analytics/Liquidity.cpp`; Cross `src/pages/market/liquidity/` + `src-tauri/src/services/liquidity.rs`, `liquidity/analytics.rs`.

| Item | Qt | Cross | Status |
|---|---|---|---|
| Title strip (glyph, title, instrument button, last price; phone hides the title) | LiquidityPage.cpp:61-65, 277-283 | LiquidityPage.tsx:237-281 | ✅ |
| Instrument picker (majors first, tags, search, "No match", scroll to current, closes on pick / Esc / outside / second click; phone 260×380) | InstrumentPicker.cpp:19-187 | liquidity.rs:82-114; InstrumentPicker.tsx:9-104; LiquidityPage.tsx:240-247 | ✅ |
| `market.liquidity.symbol`, DW_LIQ_SYMBOL, EURUSD fallback | :106, 116-119 | liquidity.rs:57-63; LiquidityPage.tsx:156-161 | ✅ |
| Data: Yahoo 1h over 2 years, stale cache on error, computed off-thread | :124-174 | liquidity.rs:182-237 | ✅ |
| Error "Hourly candles unavailable: %1"; switching blanks price and cards | :127-149 | :117-136, 169-174 | ✅ ("no data" untranslated) |
| 3 KPIs (stop-run level + closer side, untested pools, sweeps "Nd ago") | :80-89, 185-213 | :165-205 | ✅ |
| Live price drives the last tag, LAST row, stop-run | :110-112, 176-183 | :144-154; liquidity.rs:245-251 | ✅ |
| Refresh every 5 min while visible; reload on show keeps the view | :113-114, 305-314 | :138; a revisit remounts (resetView=true) | ⚠️ zoom / pan, grip height and panel tab reset on every visit |
| Chart: candles, time marks, levels (4 untested per side, 3 swept), PDH/PDL, autoscale, tags + leaders, legend, crosshair | CandleChart.cpp:78-366 | chart.ts:39-445 | ✅ / ⚠️ no `readable()` contrast fix for tags (themes) |
| Wheel zoom, drag pan, grip 260-1400 | CandleChart.cpp:370-418 | chart.ts:473-515 | ✅ (Cross adds pinch zoom and tap-to-pin) |
| Panel tabs (animated focus box), pool list, sweep cards, sessions table (local hours, DST, prev day/week) | LiquidityPanel.cpp:17-265; analytics/Liquidity.cpp:118-161 | LiquidityPanel.tsx:9-199; liquidity/analytics.rs:321-419 | ✅ |
| Footnote, footer "Terminal Data · HH:MM:SS" + DELAYED, phone KPIs | :49-58, 218-227, 285-303 | :25-32, 211-215, 305-312 | ✅ |
| Test hooks DW_LIQ_SYMBOL / TAB / ZOOM / SCROLL / DROPDOWN / HOVER | :116-121, 250-268 | liquidity.rs:57-78; LiquidityPage.tsx:250-264 | ⚠️ HOVER only reaches the chart (Qt also covered tabs, button, panel) |
| Themes | theme::map | literal canvas / inline colours | ⚠️ |
| Platforms | macOS / Windows / iOS | no cfg | ✅ |

Sources: only `yahoo`, in both apps.

---

## Sources › Data Sources

Qt: `src/pages/sources/SourcesPage.cpp` (614 lines) + `src/net/Sources.cpp` + `src/positioning/Retail.cpp`.
Cross: `cross/src/pages/sources/sources/SourcesPage.tsx` (434) + `src-tauri/src/services/sources_page.rs` + `src-tauri/src/net/sources.rs` + `services/retail.rs`.
The port is line-for-line; every English string is the same and present in `fr.json` (checked by script).

| Item | Qt | Cross | Verdict |
|---|---|---|---|
| Title "DATA SOURCES" + summary "%1 sources · %2 active · %3 failing · %4 disabled" | SourcesPage.cpp:464-466, 577 | SourcesPage.tsx:385, 399-408 | ✅ |
| Search field (publisher, id, hosts, data, page names; case-insensitive) | :467-471, 583-592 | :374-383, 386-394 | ✅ |
| 6 filter pills ALL / ACTIVE / FAILING / DISABLED / NOT CONTACTED / KEY OR ACCOUNT with counts | :474-479, 575, 586-588 | :364-378 | ✅ |
| Header note on what the statuses mean | :485-490 | :415-417 | ✅ |
| Rows sorted by publisher, case-insensitive | :502-505 | sources_page.rs:120 | ✅ |
| Status pill (dot + text, 4 colours) | :115-135 | :112-121 + CSS | ✅ |
| Myfxbook status from the account, not the host (effectiveStatus) | :79-90 | sources_page.rs:103-115 | ✅ |
| Meta line: id · hosts · "1 request / pace" (selectable, wraps) | :173-177, 292-297 | :82-87, 246, 252 | ✅ |
| Access label FREE / API KEY / ACCOUNT / BUNDLED / LINK ONLY | :52-61, 182-185 | :61-69, 254 | ✅ |
| On/off switch + tooltip, writes `sources.disabled` (sorted list, removed when empty) | :138-158, 187-190; Sources.cpp:164-170 | :123-137, 348-352; sources_page.rs:156-179 | ✅ (Cross updates the row first, then the command; same result) |
| Data, "Used by: …" (nav labels translated), "Terms: …" | :192-205, 70-76 | :88-93, 258-260 | ✅ |
| Health line: last answer, last failure (error cut to 140 chars, full one in a tooltip), counts, "not contacted yet" | :254-269 | :97-109, 261-266 | ✅ |
| "Shares its host with …" when disabled | :263-265; Sources.cpp:171-179 | :105-106; sources_page.rs:126-130 | ✅ |
| "No key saved: the data it provides stays empty" for key sources | :266-267 | :107 | ✅ |
| Disabled row on the background colour | :274-276 | CSS `srcp-row-off` | ✅ |
| Key field: password input, SAVE KEY, REMOVE (only when one is saved), Enter saves, "● KEY SAVED / ○ NO KEY", note naming `keys.<name>` | :299-334 | :139-177 | ✅ Cross writes through `settings.set`; the key value never reaches the web view (settings.rs:66-71 refuses to read `keys.*`) |
| Keyed sources with a field: `e-stat` (Statistics Bureau of Japan), `huggingface` | MacroStore.cpp:39, ModelHub.cpp:26-32 | macro.rs:788-795, ai/hub.rs:43 | ✅ same two fields |
| Myfxbook login: email (prefilled, locked when connected), password (sent once, cleared), CONNECT / LOG OUT, Enter connects, state line (connected / connecting / expired / error message / not connected), note | :336-386; Retail.cpp:130-170 | :179-234; sources_page.rs:197-206; retail.rs:262-300 | ✅ same GET login to Myfxbook, same settings keys `positioning.myfxbookEmail` / `myfxbookSession` |
| Live refresh: Qt repaints on every `sources::Notifier` change (coalesced 400 ms) + a 30 s tick for "3 min ago" | :509-514, 524, 529; Sources.cpp:72-73 | :322-334 (polls `sources_page` every 2 s while the window is visible, plus `sources-changed` / `retail-changed` events) | ⚠️ polling instead of events; same look, more IPC calls |
| Health kept across launches in `<data>/sources/health.json` | Sources.cpp:76-104 (loaded on the first read *or* write) | net/sources.rs:184-219 | ⚠️ **bug**: Cross loads the file only inside `record_result()`. `health()` (sources.rs:222) reads the empty store until the first network answer of the session, so right after launch (or offline, or with everything switched off) every source shows NOT CONTACTED and loses its history |
| Old error texts redacted on load | Sources.cpp:87-88 | — | ⚠️ not needed (Cross files are written redacted from the start) |
| Phone layout (< 920 px): header scrolls with the list, 2-column filter grid, stacked cards, finger-sized switch and fields; header also scrolls when the window is < 420 px tall | :216-247, 403-448, 527, 534-563 | :46-47, 287-298, 345-346, 395-431 + CSS | ✅ |
| Test hook `DW_SOURCES_FILTER=<0..5>` | :515-519 | sources_page.rs:152; tsx:314-317 | ✅ (still an env variable, while AGENTS.md:44 says page hooks should be URL parameters — harmless) |
| Translation (context "sources") | `QCoreApplication::translate` | `t("sources", …)`; every string found in fr.json | ✅ |
| Platforms | macOS, Windows, iOS | the same code on all 5 platforms; nothing is `#[cfg(desktop)]` | ✅ |

## Sources › Sources graph

Qt: `src/pages/sources/DataMapPage.cpp` (648 lines). Cross: `cross/src/pages/sources/sources-graph/{SourcesGraphPage.tsx, graph.ts, paint.ts, graph.test.ts}` + the `net::sources_list` command (`src-tauri/src/net/mod.rs:17`).

**Disc view and "AI underground"**: the current Qt app on `main` has neither. `grep` finds no `underground`, `SourceFlow`, `AccessDefs` or `--sources-disc` in `src/`; those belonged to the deleted first version (Mark I). The Qt page today is just the two-column diagram, and Cross has the same, so nothing is missing here. If the user wants the disc view back, both apps need it.

| Item | Qt | Cross | Verdict |
|---|---|---|---|
| Header: title, subtitle cut short with a tooltip, match count, search (clear button), totals "%1 sources · %2 sub-tabs · %3 links" | DataMapPage.cpp:523-540 | tsx:286-313 | ✅ |
| Legend: 5 status dots (ACTIVE, FAILING, WAITING hollow, DISABLED, LOCAL) + hover hint whose tooltip explains the numbers | :543-557 | tsx:300-324 | ✅ |
| Left column: registry sources (Forbidden ones left out) + 3 local inputs (broker files, local models, clock), dashed | :43-56, 217-233 | graph.ts:50-58, 157-177 | ✅ |
| Merging one institution's feeds into one node (fed / ecb / boe / boc / yahoo), keeping the main declaration's texts | :59-66, 219-231 | graph.ts:61-67, 159-175 | ✅ |
| Grouping by the tab of the first declared page; "MAINLY FOR <TAB> · n" / "LOCAL, NOT FROM THE NETWORK"; order by group, then first sub-tab, then name; name shortened before " (" | :234-256, 369-383 | graph.ts:179-199; paint.ts:99-112 | ✅ |
| Right column: tabs and sub-tabs in navigation order (Sources tab left out); the same 26 sub-pages in the same order (checked by script) | :207-214 | graph.ts:148-152 | ✅ |
| Layout (column widths, phone widths, row step, sub-tab indent) | :267-292 | graph.ts:211-238 | ✅ |
| Curves coloured per tab (7 fixed hues, light and dark), alpha 70 / 220 / 14, dashed for local inputs | :97-105, 349-366 | graph.ts:71-80; paint.ts:79-96 | ✅ |
| Node status dot; a merged node: failing if one feed fails, active if one answers, disabled when all are off; Myfxbook decided by the account | :107-125, 295-305 | graph.ts:107-133 | ✅ |
| Counts on boxes (sub-tabs fed / sources read; 0 drawn in warn) | :395-398, 417-427 | paint.ts:122-124, 142-150 | ✅ |
| Hover lights a source / sub-tab / tab and its links, dims the rest, pointer cursor | :323-340, 438-443 | graph.ts:266-292; tsx:198-219 | ✅ |
| Tooltip (publisher, data, access, status, the feeds with their own status, terms, "Used by"; sub-tab: "%n source(s): …") | :459-499 | tsx:233-283 | ✅ (HTML div, 700 ms delay like QToolTip, kept inside the window) |
| Search: case- and accent-insensitive, every word must match, French words → English forms (60-word table), "%n source(s)" / "no source" in warn, scrolls the match to a third of the view, Enter = next match | :71-95, 188-202, 307-320, 572-586, 627-632 | graph.ts:83-103, 242-263; tsx:170-185 | ✅ |
| "Declared pages not in the navigation: …" warning | :566-571 | tsx:328 | ✅ |
| Phone (< 760 px): two columns fitted, tap to light up + tooltip (a drag is not a tap), header stacks, hint hidden, no scroll bar | :14-16, 263-265, 444-456, 596-625 | tsx:139-140, 195-231, 314-324 + CSS | ✅ (Qt: tap mode also when the `ui::touch` setting is on; Cross: when the pointer is a finger. Same behaviour in practice) |
| Live status: repaint when a shown status changes (Notifier) | :169-175 | tsx:95-112 (polls `sources_list` every 4 s, repaints only when the signature changes) | ⚠️ polling; same health-file bug as the Data Sources page |
| Theme colours | theme::pal() read at every paint | readColours() reads the CSS variables at each paint (tsx:53-67), so the graph matches the theme when the page opens | ⚠️ no `onThemeChange` subscription: if the theme changes while the graph is on screen, the canvas keeps the old colours until something else repaints it. (The Data Sources page uses CSS variables only, so it is fine.) |
| Test hooks `DW_DATAMAP_HOVER` (hover forced), `DW_DATAMAP_DUMP=<file>` (links as text), `DW_DATAMAP_SEARCH` | :12-13, 167, 439, 443, 587-592 | — | ❌ missing (no URL parameter either; graph.test.ts covers the model in unit tests instead) |
| Translation | `translate("sources", …)` | every string found in fr.json, the local inputs included | ✅ |

---

## Source registry: Qt against Cross

How it was checked: a script (`scratchpad/audit/tools/reg.py`, `reg2.py`, output `reg.json`) read every `sources::Registrar` in the Qt `src/`. It also read every `sources::declare(Source {…})` and `d("id", …)` helper call in Cross `src-tauri/src/`, merged the declarations by id as both `declare()` functions do, and compared ids, hosts, paces, pages and access. The handful of differences the script reported were false alarms (number literals like `20_000`, page constants, a Qt host list held in a variable). I checked those by hand.

- **Ids:** Qt declares **68** sources statically, plus the user's webhook hosts at runtime (Alerts.cpp:436-444, SidePanel.cpp:704-712). Cross declares **all 68 under the same ids**: same publisher, hosts, pace and access, and the same runtime webhook join (charts/api/alerts.rs:77, :698). It has no extra real source; the only extra ids belong to unit tests (`srcp-test-*`, `t-merge`). Ids like `investing`, `cnbc` or `centralbanks` in Cross `news.rs:163-225` are news-feed entries (`FeedSource`), not sources.
- **Pages a source is listed under:** same. Both navigations have the same 26 sub-pages in the same order, so "Used by" and the graph's right column match.
- **All declared at launch on every platform:** `services/mod.rs:54-88` calls every `init()` with no `#[cfg]`, so the Sources tab lists the same 68 on desktop and mobile. Qt does the same with static registrars.
- **Keys and logins the Sources page manages:**

| Field | Qt | Cross |
|---|---|---|
| e-Stat application id (`keys.e-stat`) | MacroStore.cpp:39 | macro.rs:788-795 ✅ |
| Hugging Face token (`keys.huggingface`, optional) | ai/ModelHub.cpp:26-32 | ai/hub.rs:43 ✅ |
| Myfxbook email + password → session | positioning/Retail.cpp:21, 130-170 | retail.rs:120-135, 262-300 ✅ |

  Key sources with no field on the page are the same in both apps: `alpaca`, `polygon`, `oanda` (keys in `<data>/charts/feeds.json`) and the Account-type `discord-webhook`, `slack-webhook`, `telegram-bot`, `webhook` (set in Charts). Both show "No key saved…" for the three key sources. So **no key or login is missing in Cross**.
- **Key storage:** Qt keeps keys in QSettings (plist / registry). Cross keeps them in its JSON settings under the same names `keys.<name>` and refuses to hand `keys.*` / session / token values to the web view (core/settings.rs:66-71). I found no import of the Qt settings in `core/settings.rs`, so keys and the Myfxbook session typed in the Qt app probably have to be entered again in Cross. That is a migration question, not checked further.

---

## Gaps, most important first

| # | Gap | Pages | Size |
|---|---|---|---|
| 1 | **Themes are not followed by canvases and inline colours.** In Cross, colours painted on canvases, in SVG or in inline styles are written as literal values. They never go through `themeColor()`, there is no `readable()` contrast fix, and they don't repaint on `dw-theme-changed`. Only the .css colours change. On any of the 10 non-Deepwater themes these pages show a mix of themed CSS and Deepwater-coloured canvases. Qt maps every colour (theme::map, light-theme variants). | Watch (board, cards, sheet, chart, icons), Technical Heatmap, Liquidity; probably Seasonality and Fundamental too (the forks found no `themeColor()` anywhere under `src/pages/market`). Sources graph only on a live theme change. | medium (mechanical, but touches every canvas) |
| 2 | **Page state lost when you leave a page.** `App.tsx:38-44` mounts only the current page (`<Page key={id}>`). Qt keeps every page widget for the whole session. Lost on each tab change:<br>• Watch: search, open sheet, chart drawings / timeframe / indicators. The chart even resets each time the sheet reopens.<br>• Seasonality: compare, actual / index, dragged period.<br>• Fundamental: range, release detail, comparator.<br>• Technical Heatmap: filters, sort, selection, scroll.<br>• Liquidity: zoom / pan, grip height, panel tab.<br>Settings-backed choices do survive. | all Market pages | medium per page (state outside the component) or large once in the shell (keep-alive) |
| 3 | **No background preload.** Qt builds the slow pages hidden after launch and loads them in a background HTTP lane (MainWindow.cpp:118-150). Cross starts everything on the first visit:<br>• Watch: first quotes plus 1W/1M history.<br>• Fundamental: ~39 macro requests.<br>• Technical Heatmap: ~150 Yahoo series.<br>The first opening of each page is cold. | Watch, Fundamental, Technical (app-wide) | medium (shared mechanism) |
| 4 | **Bug: Cross reads source health from disk only after the first network answer.** `net/sources.rs:184-193` loads `health.json` inside `record_result()` only, and `health()` (`:222`) reads the store as it is. Until the first answer of the session, both Sources pages show every source as NOT CONTACTED with no history. This holds right after launch, offline, or with sources switched off. Qt loads the file on the first read (Sources.cpp:104). | Data Sources, Sources graph | small (load in `health()` too) |
| 5 | **Test hooks not ported:**<br>• DW_SEASON_* (7)<br>• DW_TH_* (7)<br>• DW_WATCH_SCROLL / HOVER / LOADING<br>• DW_FUND_HOVER / REVEAL<br>• DW_DATAMAP_HOVER / DUMP / SEARCH<br>DW_LIQ_HOVER is partial. Without them these pages can't be driven for the user's screenshot checks. | Seasonality, Technical, Watch, Fundamental, Sources graph, Liquidity | small each |
| 6 | **Snapshot to clipboard may fail silently.** It uses `navigator.clipboard.write(ClipboardItem)`. If the webview refuses (possible on WebKitGTK or Android), the toast still says "copied". | Watch sheet chart | small (native clipboard command) |
| 7 | **Rust error texts stay English in French:** "no data", "not enough history", "unknown instrument". | Technical, Liquidity | small |
| 8 | **Smaller behaviour differences:**<br>• Esc with a chart menu open closes the whole sheet.<br>• Tooltips are native `title` attributes with a browser delay (Watch, Seasonality toolbar, Technical cells), not instant styled tooltips.<br>• The Fundamental ⓘ tooltip area is smaller.<br>• The Technical footnote has no short fallback.<br>• Seasonality Refresh skips its memory cache.<br>• Watch's warm glow is drawn on light themes too.<br>• Wheel scrolling has no easing. | various | small / trivial |
| 9 | **Statuses are polled instead of pushed** (2 s on Data Sources, 4 s on the graph), because the Rust registry emits no event when a source answers. Same look, more IPC calls. | Sources | small (emit a coalesced `sources-changed` from `record_result`) |

**Not gaps:**
- The source registry is complete (68/68, same ids, hosts, paces, pages, access).
- Every key field and the Myfxbook login are present.
- All seven pages run with the same code on all five platforms; no `#[cfg(desktop)]` touches them.
- On these pages Cross even adds touch support Qt lacks: pinch zoom on Liquidity, touch tooltips on Fundamental.

## What I could not establish

- **Runtime behaviour:** nothing was launched, so I compared no pixels, timings or real values. That includes iOS and Android touch, pinch and the speed of the 150-series scan.
- **Ported engines:** they were read for their contracts and spot-checked, not proven equal formula by formula:
  - Seasonality: `stats.rs` against `Seasonality.cpp`
  - Fundamental: `score.rs` against `Fundamental.cpp`
  - Technical Heatmap: `cells.ts` / `read.rs` against `HeatCells.cpp` / `Technical.cpp`
  - Watch sheet internals: retail, COT, macro, banks
- **Whether `ClipboardItem` image writes work** in WKWebView, WebView2, WebKitGTK and the Android WebView.
- **Whether another service starts the macro store at launch** in Cross. If one does, gap 3 is smaller for Fundamental.
- **Migration of keys:** I found no import of the Qt QSettings into the Cross JSON settings, so keys and the Myfxbook session probably have to be typed again. Not verified.
- **Disc view / "AI underground" of the Sources graph:** neither exists in the current Qt `main`; they belonged to the deleted first version. There is nothing to port unless the user wants them back.
- **Registry comparison by script:** the script compared ids, hosts, paces, pages and access. It did not compare the `data` / `terms` texts word for word.
