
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
