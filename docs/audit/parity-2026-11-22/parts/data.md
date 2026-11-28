# Data tab — Qt (main) vs Cross (branch Cross, worktree cross-wt/cross)

Paths: Qt = <deepwater>/…; Cross = cross-wt/cross/… (C = `cross-wt/cross/`).
How it was checked: I read the Qt pages and the Cross pages side by side. I compared every `translate("data", …)` string in
src/pages/data, src/macrodata and src/technicaldata against the Cross TS/RS sources with a script, and all of them are
present in Cross. I also compared the CREATE TABLE statements, the DW_* hooks against the URL parameters, the settings
keys and the startup paths.

Scope note: the rebuilt Qt app on `main` has **no `src/fusion` (golden records), no `src/markov`, no `src/llm` and no
Quant tab**. Those existed in the old app (Mark I). The only trace left is the name `golden_series` in
src/pages/ai/Constellation.cpp:29, which Cross copies (C/src/pages/ai/agents/Constellation.tsx). So golden records and
fusion are **not a Cross gap**, because the native app does not have them either. "Markov Regime" survives only as a Charts
indicator (src/charts/core/IndicatorsDefs.cpp:1057), which belongs to the Charts audit.

## Data › Macro data

| Item | Qt | Cross | Status |
|---|---|---|---|
| Header: title, subtitle, import status (elided), counts "%1 chains · %2 facts · %3 revisions" | src/pages/data/MacroDataPage.cpp:553-562 | C/src/pages/data/macro-data/MacroDataPage.tsx:596-601,651-658 | ✅ |
| Chains panel: search (multi-word, translated indicator searched) | MacroDataPage.cpp:578-584,1171 | MacroDataPage.tsx:287-298,661 | ✅ |
| Family filter buttons (ALL + 6 families, with counts) | MacroDataPage.cpp:586-589,1158 | MacroDataPage.tsx:663-675 | ✅ (one wrapping row instead of a 2-row grid) |
| ✓ TICK ALL / ✕ UNTICK ALL on the filtered list, "%n shown" | MacroDataPage.cpp:591-625,1179 | MacroDataPage.tsx:310-319,676-680 | ⚠️ Cross counts the shown chains that exist. Qt does the same (syncShownLabel), so this is equivalent |
| Chain list (tick box, subject, kind, source, count · revisions R) | MacroDataPage.cpp:118-198 (painted) | MacroDataPage.tsx:43-86 (virtualised buttons) | ✅ |
| Default shown chains, migration of old keys ("…:actual" → per-source chains) | MacroDataPage.cpp:716, reloadChains | MacroDataPage.tsx:32,166-178 | ✅ |
| View switch 2D / LANDSCAPE 3D / MACRO CUBE 3D | MacroDataPage.cpp:648-651,957 | MacroDataPage.tsx:685-687,479 | ✅ |
| 2D chain canvas: lanes, axis, blocks, revisions layered, dashed forecasts + links to target, wheel zoom, drag pan, hover tip, click select, lazy lane load | MacroDataPage.cpp:200-530 | C/src/pages/data/macro-data/chainCanvas.ts:61+ | ✅ (Cross adds pointer/touch handling) |
| Range bar 1M 6M 1Y 5Y 20Y ALL (+ room ahead for forecasts) | MacroDataPage.cpp:656-670,1224 | MacroDataPage.tsx:181-196,602-611 | ✅ |
| Inspector (value, live/import origin, published at, note, revisions history, previous/next/change) + ◀ PREVIOUS / NEXT ▶ | MacroDataPage.cpp:688-709,1237-1300 | MacroDataPage.tsx:525-588,703-709 | ✅ |
| Landscape 3D (rank height, slice slider, ✕, RECENTRE, hover, double-click → 2D) | src/pages/data/Landscape.cpp, MacroDataPage.cpp:874-893,982 | C/…/macro-data/landscape.ts:23, MacroDataPage.tsx:342-380,612-628 | ⚠️ WebGL2 instead of QOpenGLWidget. Cross adds pinch and touch (gl3d.ts:267-410). Never checked on screen here |
| Macro cube 3D (DATE/COUNTRY/INDICATOR slice, slider, title, RECENTRE, hover, double-click → 2D) | src/pages/data/MacroCube.cpp, MacroDataPage.cpp:895-918,1025-1110 | C/…/macro-data/macroCube.ts:26, MacroDataPage.tsx:382-440,629-645 | ⚠️ same as the landscape (WebGL2) |
| 3D created lazily on first open | MacroDataPage.cpp:945-956 | MacroDataPage.tsx:464-487 | ✅ |
| Monthly cells read in the background (pending reload kept) | MacroDataStore.cpp:654-681 (all chains) | MacroDataPage.tsx:443-462 + services/macrodata.rs:386-408 (shown ids + family "macro", Float32 buffer) | ✅ (narrower query, same result for both views) |
| Store-change reload (1.5 s coalesced), importer progress / finished | MacroDataPage.cpp:727-738 | MacroDataPage.tsx:228-244 | ⚠️ Qt skips SQL while the tab is hidden (m_stale) and keeps the page alive. Cross **unmounts the page on every tab switch** (C/src/app/App.tsx:38-44), so the selection, zoom, search, family and 2D/3D view are lost when you come back. Only `macrodata.shown` and `macrodata.years` persist |
| Importer start on first show; at launch +20 s once `deep.rates` exists; 6 h passes per family (`last.<family>`) | MacroDataPage.cpp:756-757; src/macrodata/Importer.cpp:535-541 | services/macrodata.rs:269-318,339-340 | ✅ |
| Family **rates** (BIS whole history, 8 banks' rate, decisions, implied path) | Importer.cpp:204-282 (MacroStore::deep, rawSeries) | services/macrodata/importer.rs:136-265 | ⚠️ **History starts in 2000**: Cross's services::macro has no deep store, while Qt's BIS goes back to the 1940s. `bis_months` only approximates `rawSeries` (importer.rs:152-163) |
| Family **macro** (every indicator of every economy) | Importer.cpp:284-314 (MacroStore::deep) | importer.rs:266-300 | ⚠️ **from 2000 only** (Qt: World Bank since 1960, BIS since the 1940s). Documented at importer.rs:10-13 |
| Family **calendar** (actuals per source, FF consensus, revisions from "previous") + actual recorded the moment it arrives | Importer.cpp:113-121 (actualArrived), 316-363 | importer.rs:302-350 (`watch_calendar` on "calendar-changed" {week}), 351+ | ⚠️ Cross re-reads the whole week on each calendar change (repeats record nothing); there is no per-event signal. Same facts |
| Family **prices** (Yahoo daily OHLC by date range, flat futures days close-only) | Importer.cpp:365-432 | importer.rs:433-552 (own `daily_bars`, same URL / cache) | ✅ |
| Family **forecasts** (ING by quarter) | Importer.cpp:434-459 | importer.rs:553-586 | ✅ |
| Family **positioning** (Myfxbook recordings, risk composite, COT since 1986) | Importer.cpp:461-531 | importer.rs:587-700 | ✅ |
| DB macro-data.sqlite: chains, facts, facts_slot, meta, chain_stats, facts_monthly | MacroDataStore.cpp:27-42 | services/macrodata/store.rs:164-176 | ✅ identical schema |
| One-time repairs (repair.sources, repair.bisfeed), facts/facts.sqlite → macro-data move | MacroDataStore.cpp:511, repairBisChains | store.rs:200-205 (marked done on a new DB) | ⚠️ not needed: Cross starts a new DB in its own folder (identifier com.deepwater-terminal.cross). **Qt data is not imported**, so a user moving to Cross records everything again |
| Settings macrodata.shown / macrodata.years (facts.* fallback) | MacroDataPage.cpp:714,742 | MacroDataPage.tsx:154,182,205-219 | ✅ |
| Phone layout (< 940 px one column, head on 2 rows, chains box, bars under views, finger sizes, scroll < 420 px tall) | MacroDataPage.cpp:770-842 | MacroDataPage.tsx:30,127-128,590-595, MacroData.css | ✅ (never checked on screen) |
| Test hooks SHOW, RANGE, SELECT, TICKALL, VIEW, CUBE, SCROLL | MacroDataPage.cpp:9-10,613,683,715,741,748,1066,1207 | URL params, MacroDataPage.tsx:11-13,202,215,259,271,322,430,489 | ✅ all 7 |
| Translations (context "data"; fr) | Qt .ts | C/src/i18n/fr.json "data" (345 entries) | ✅ |
| Writer stop flag at quit (the monthly backfill is rolled back between chains) | MacroDataStore.cpp:50-53 | services/macrodata.rs writer, no quit hook (lib.rs:324-329 stops only Pine) | ⚠️ minor: a quit in the middle of a backfill depends on SQLite transactions only |

## Data › Technical data

| Item | Qt | Cross | Status |
|---|---|---|---|
| Header: title, subtitle, "technical-data.sqlite · N MB", ⏸ PAUSE ALL / ▶ RESUME ALL | src/pages/data/TechnicalDataPage.cpp:248-261,700,608 | C/src/pages/data/technical-data/TechnicalDataPage.tsx:283-288,335,346-358 | ✅ |
| Collection panel + info text; buttons ⏸ PAUSE/▶ RESUME/▶ START AGAIN, CANCEL (ask "Stop and delete"/"Keep"), SETTINGS, + PAIR, with tooltips and busy states | TechnicalDataPage.cpp:276-305,605-644 | TechnicalDataPage.tsx:261-310,363-365 | ✅ |
| Pair pills (✕ cancelled, ⏸ paused), settings key technicaldata.pair | TechnicalDataPage.cpp:314-320,541-555 | TechnicalDataPage.tsx:252-255,280,368-370 | ✅ |
| Summary line (source, from, %n timeframe(s), %n indicator column(s)) | TechnicalDataPage.cpp:688-693 | TechnicalDataPage.tsx:317-321 | ✅ |
| Collection table TF/BARS/FROM→TO/INDICATORS/HOLES/STATE + progress bar, all states | TechnicalDataPage.cpp:84-170 | TechnicalDataPage.tsx:24-86 | ✅ |
| Archives table (Footprint spot/perp, Depth perp, OI: days, range, missing, size, KB/day, state) | src/pages/data/FootprintPanel.h:24 FootprintCollectionView | TechnicalDataPage.tsx:88-155 | ✅ |
| Jobs (download status of each collector, indicators, deleting/saving) + notes (paused / cancelled / not collecting / Dukascopy slow / closed bars only) | TechnicalDataPage.cpp:694-714 | TechnicalDataPage.tsx:312-334 | ✅ |
| Last bars panel: TF pills of the pair, 300 newest bars, fixed columns + every indicator column, warm-up greyed with tooltip, forex 5 decimals, no trades/taker for forex | TechnicalDataPage.cpp:172-228,338-362,716-728 | TechnicalDataPage.tsx:157-206,379-386 | ✅ |
| Refresh at most every 1.5 s | TechnicalDataPage.cpp:382-383 (only while visible) | services/technicaldata.rs:201-222 (event every 1.5 s) + page reload | ✅ (page unmounted when hidden) |
| **Order-flow panel** tabs Footprint (venue, day nav, minute pick → levels, imbalance 3) / Book depth / Open interest | src/pages/data/FootprintPanel.cpp:307-660 | C/…/technical-data/OrderFlowPanel.tsx:206-300; services/technicaldata.rs:809,909 | ✅ |
| Order-flow panel tab **Live book** (live bands every second, mid, drift) | FootprintPanel.cpp:551-577,651 | OrderFlowPanel.tsx:284-285 shows "not kept in this version yet" | ❌ |
| **LiveBook / LiveFootprint** (spot + perp order book and today's trades in memory, 48 h, started at launch) | src/technicaldata/LiveBook.h:30, LiveBook.cpp, LiveFootprint.cpp; CollectorStartup.cpp:37,48 | not ported (services/technicaldata.rs:37-39). Charts' DepthStream/TradeStream now **do exist** in Cross (services/charts/flow/depthstream.rs, tradestream.rs), so the original blocker is gone | ❌ (also makes the agent tools' live order book / live footprint answer "not kept", see ai_data_tools/orderflow.rs:8-13,496-499) |
| PairDialog: kind CRYPTO·BINANCE / FOREX·DUKASCOPY, symbol checked with Binance (debounced, stale answer ignored), forex majors pick | src/pages/data/PairDialog.cpp:178-235,586-672 | C/…/technical-data/PairDialog.tsx:336-358; technicaldata.rs:472 (technicaldata_pair) | ✅ |
| PairDialog: History (first day / from date), Timeframes, Footprint (spot/perp, from), Order book and positions (Book depth, Open interest, Live book (memory)) | PairDialog.cpp:236-365 | PairDialog.tsx:360-401 | ⚠️ the Live book toggle is saved, but nothing in Cross acts on it |
| PairDialog: Indicators (any Charts built-in with its settings, checked by check_indicator: look-ahead outputs, overlap, failing settings), list, remove | PairDialog.cpp:367-430,673-886; src/technicaldata/TechnicalDataSpec.cpp:300-380 | PairDialog.tsx:407-460; services/technicaldata/spec.rs:537-600; ind.rs (adapter over charts::ind, whole catalogue) | ✅ |
| PairDialog: Size estimate; save asks "Delete stored bars?" for deletions; Remove pair | PairDialog.cpp:434-470,1003-1030 | PairDialog.tsx:270-295,463+; technicaldata.rs:438-503 | ✅ |
| Phone dialog (full width, one column, finger sizes) | PairDialog.cpp:149-157 (phoneQss) | PairDialog.tsx:336 (tdp-dlg-phone) | ✅ (not checked on screen) |
| DB technical-data.sqlite: meta, markets, bars, sync, ind_sync, gaps, pairs, fp_days, fp_missing, depth_days, oi, oi_days, arch_missing, ind (dynamic columns) | src/technicaldata/TechnicalDataStore.cpp:33-57,453 | services/technicaldata/store.rs:171-193,660 | ✅ same schema; Cross's own folder, Qt data not imported |
| Seeding BTCUSDT + 7 forex majors once (pairs_seeded / fx_seeded) | TechnicalDataStore.cpp:98-116 | store.rs:274-300 (SEED_DEFAULT_PAIRS = true) | ✅ (the header comment at technicaldata.rs:31-32 is stale) |
| Binance kline collector (api.binance.com + data-api.binance.vision mirror, holes asked once more) | src/technicaldata/Collector.cpp | services/technicaldata/collector.rs | ✅ |
| Dukascopy forex collector (bi5 LZMA, 17:00 NY cut, hour then minute files, 2 at once, refusals retried in 10 min) | src/technicaldata/ForexCollector.cpp, Dukascopy.cpp | services/technicaldata/forex.rs, dukascopy.rs | ✅ |
| ArchiveCollector (spot/perp aggTrades → footprint, bookDepth, metrics; sha256 checks; 4 in flight, 1 footprint; missing days) | src/technicaldata/ArchiveCollector.h:1-30, .cpp | services/technicaldata/archive.rs:1-60 | ✅ |
| FootprintArchive / PerpArchive blobs, OrderFlowFeatures, TechnicalDataBars | src/technicaldata/FootprintArchive.*, PerpArchive.*, OrderFlowFeatures.*, TechnicalDataBars.* | footprint.rs, perp.rs, features.rs:40, bars.rs | ✅ |
| Indicators worker (every new bar, whole history, Charts' engine) | src/technicaldata/TechnicalDataIndicators.cpp | services/technicaldata/indicators.rs | ✅ |
| Startup: +20 s, never in a test profile unless DW_TECHNICALDATA_COLLECT=1, DW_TECHNICALDATA_ONLY, Sources switches binance / dukascopy / binance-archive | src/technicaldata/CollectorStartup.cpp:30-50 | services/technicaldata.rs:223-252 | ✅ except that LiveBook is not started |
| Clean stop at quit (collectors stopped, indicators finish their piece, store writes waited for) | CollectorStartup.cpp:21-29 | stop()/shutdown() exist (collector.rs:215, forex.rs:185, archive.rs:309, indicators.rs:165) but are **never called**: lib.rs:324-329 handles Exit for Pine only | ⚠️ small (writes are transactions, so at most the last batch is lost) |
| Source declarations binance, binance-vision, dukascopy, binance-archive | net/Sources.cpp | technicaldata.rs:154-200 | ✅ |
| Phone / one-column layout (< 960 one column, < 760 phone tools row, TF pills over the table, scroll < 420 tall) | TechnicalDataPage.cpp:419-520 | TechnicalDataPage.tsx:7-9,237-239,343-391 | ✅ (not checked on screen) |
| Test hooks PAIR, TF, DIALOG | TechnicalDataPage.cpp:387-405 | URL ?td-pair, ?td-tf, ?td-dialog (TechnicalDataPage.tsx:215-223) | ✅ |
| Test hook **DW_TECHNICALDATA_STEPS** (pick / waitfor / pause / resume / cancel / pauseall / tf / fptab / shot / dump / quit) + dump of the page state, FootprintPanel::dumpText | TechnicalDataPage.cpp:393-400,556-604 | — | ❌ (test harness only) |
| Test hooks **DW_TECHNICALDATA_PAIR_KIND / _SYMBOL / _PICK / _TFS / _START / _ADD / _SAVE / _SCROLL** (dialog driven unattended) | PairDialog.cpp:152,486-511 | — | ❌ (test harness only) |
| Translations | Qt .ts | fr.json "data" | ✅ ("Live book…" strings and the Cross-only "not kept in this version yet" are translated) |

## Per platform

| Feature | Qt macOS | Qt Windows | Qt iOS | Cross macOS | Cross Windows | Cross Linux | Cross iOS | Cross Android |
|---|---|---|---|---|---|---|---|---|
| Macro data page, importer, 2D | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Macro data 3D views | ✅ OpenGL | ✅ OpenGL | ✅ OpenGL ES | ✅ WebGL2 (WKWebView) | ✅ WebGL2 (WebView2) | ⚠️ WebGL2 in WebKitGTK, depends on the driver; not verified | ⚠️ WebGL2 WKWebView, not verified | ⚠️ Android WebView WebGL2, not verified |
| Macro history depth (macro, rates) | from 1940s / 1960 | same | same | **from 2000** | from 2000 | from 2000 | from 2000 | from 2000 |
| Technical data collectors (Binance, Dukascopy, archives, indicators) | ✅ | ✅ | ✅ while the app runs | ✅ | ✅ | ✅ | ✅ while the app runs (stops when suspended, catches up) | same as iOS |
| Live book / live footprint | ✅ | ✅ | ✅ | ❌ | ❌ | ❌ | ❌ | ❌ |
| Clean stop at quit | ✅ | ✅ | ✅ | ⚠️ | ⚠️ | ⚠️ | ⚠️ (also killed by the OS) | ⚠️ |

No `cfg(desktop)` / `cfg(mobile)` / `Q_OS_IOS` branch exists in either app's Data code, so both pages are meant to be identical on every platform.

## Gaps ranked

1. **LiveBook / LiveFootprint not ported.** This empties the page's "Live book" tab and the agents' live order book and today's footprint (ai_data_tools/orderflow.rs answers "not kept"). The dialog's toggle is saved but nothing uses it. Its prerequisite (Charts' DepthStream/TradeStream) now exists in Cross. Size: **medium** (port LiveBook.cpp 94 lines + LiveFootprint.cpp 81 lines + panel tab + tool wiring + startup).
2. **Macro history begins in 2000** (macro and rates families). Qt reads `MacroStore::deep()` (BIS since the 1940s, World Bank since 1960) and `rawSeries`; Cross's services::macro has only the pages' store. The facts DB, the chains, the 3D views and the agents' facts tools all lose 40 to 60 years. Size: **medium–large** (a deep store in services::macro: the same datasets without start dates, plus rawSeries).
3. **Page state lost on tab switch** (Cross unmounts pages, App.tsx:38-44). Lost: macro 2D zoom, selection, search, family, 2D/3D view (3D rebuilt each time), and the technical data TF and scroll. Qt keeps the widgets alive. This is app-wide, not specific to Data. Size: **small–medium** (keep-alive of visited pages, or persist the view state).
4. **No import of the Qt app's databases.** macro-data.sqlite and technical-data.sqlite have the same schema, but Cross uses its own folder (com.deepwater-terminal.cross). A user who switches re-downloads everything: BTCUSDT's full history is ~6 000 Binance pages, and the forex history from 2003 takes days on Dukascopy. Size: **small** (offer a copy from the Qt folder on first run).
5. **No clean stop at quit** for the collectors, the indicators and the writers. Size: **small**.
6. **Test harness hooks missing**: DW_TECHNICALDATA_STEPS with its dump, and the 8 DW_TECHNICALDATA_PAIR_* dialog hooks. These are only needed for automated verification. Size: **small–medium**.
7. Calendar actuals recorded per week change rather than per arriving actual (same facts, a little more work). BIS feed month removal is approximated. Size: **small**, low priority.

## Could not establish

- Whether the WebGL2 views (landscape, cube) and the phone layouts render and perform as in Qt on any platform: nothing was launched (audit is read-only, and the AI/Data pages were never checked on screen per the porter notes). WebGL2 on Linux WebKitGTK and the Android WebView is the main risk.
- Whether every importer family gives the same facts and chain keys as Qt on real data. I compared the code paths, not their output.
- Whether check_indicator in Cross accepts and rejects exactly the same indicators and settings as the C++ (same algorithm by reading; not run).
- Whether the Cross technical data indicator values are bit-identical to the Qt ones (Qt builds src/technicaldata with -ffp-contract=off; the Rust engine's float contraction was not checked).
