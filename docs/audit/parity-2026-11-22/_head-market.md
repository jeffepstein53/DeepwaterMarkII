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

