# Cross parity audit: Data and AI tabs (Qt `main` vs branch `Cross`)

Read-only audit, 2026-11-22. Nothing was built, launched or edited. Qt = <deepwater> (main, 2e4b460); Cross = the worktree cross-wt/cross (src-tauri/src/services, src/pages/{data,ai}). The per-page tables (item, Qt file:line, Cross file:line, ✅ / ⚠️ / ❌) are in the sections after this summary.

## Verdict per page

- **Data › Macro data**: ✅ a faithful port. It has the chains list, search, families, tick all / untick all, the 2D canvas, range, inspector, the landscape and cube 3D views (WebGL2), all importer families, the 6-hour passes, the same macro-data.sqlite schema and the same hooks. The one real gap is history depth: from 2000 only in Cross, against the 1940s (BIS) and 1960 (World Bank) in Qt.
- **Data › Technical data**: ✅ except the live book. It has the collection and archive tables, pause / cancel / settings, the pair dialog (any Charts indicator, check_indicator, size, delete), the Binance, Dukascopy and archive (footprint / depth / OI) collectors, the indicators worker and the same technical-data.sqlite schema. ❌ LiveBook / LiveFootprint (the live book and the last 48 h of live footprint, in RAM) is not ported.
- **AI › LLM (Local models | Integration)**: ✅ complete. Hub search, details, resumable SHA-256-checked downloads, token, Claude Code (model / effort / load into cubes), and "Deepwater in Claude" (the MCP server for outside clients and the `--mcp-stdio` bridge) are all there, with every string and hook.
- **AI › ML**: ✅ complete, and more than Qt on Windows and Linux. The same train.py and lock files are embedded unchanged, the catalogue has the same 25 algorithms, and the five families, walk-forward, after-cost evaluation, RL, COMPARE and the trial registry are all there. Qt trains on macOS only (src/ml/Runs.cpp:209 refuses elsewhere). Cross trains on Windows (AppContainer) and Linux (Landlock), but that code has only been compiled, never run.
- **AI › Agents**: ✅ almost complete. It has the cubes, drag (plus press-and-hold for fingers), skills, chat, WEB / TOILE, the activity panel, the evaluation dialog and protocol (probe / tiers A-B / forward C), blind trials, the journal and MCP. The same 39 tools have the same names, schemas, clock classes and external marks. The one functional gap: ❌ get_order_book (live) and the live part of get_footprint answer "not collected in this version of Deepwater yet".
- **Markov engine (HMM / MS-GARCH / execution MDP), Quant tab, golden records / fusion**: not a Cross gap. They are not in the native app either. The rebuilt Qt app on `main` has no src/markov, src/fusion, src/llm or Quant tab, and git history on this repo never had them: they were in Mark I, the old app. The leftovers are a "Markov Regime" indicator in Charts (src/charts/core/IndicatorsDefs.cpp:1057, ported in Cross services/charts/ind/defs.rs; Charts audit) and the dead name `golden_series` in Constellation's node list (Qt src/pages/ai/Constellation.cpp:29, copied by Cross). If the user wants parity with Mark I, these are missing from both apps.

## Availability per platform

| Feature | Qt macOS | Qt Windows | Qt iOS | Cross macOS | Cross Windows | Cross Linux | Cross iOS | Cross Android |
|---|---|---|---|---|---|---|---|---|
| Macro data (facts, chains, 2D / 3D) | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ (WebKitGTK WebGL2 unverified) | ✅ | ✅ (WebView WebGL2 unverified) |
| Technical data collection + archives | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Live book / live footprint | ✅ | ✅ | ✅ | ❌ | ❌ | ❌ | ❌ | ❌ |
| Local model download (Hub) | ✅ | ✅ | ✅ (cannot run) | ✅ | ✅ | ✅ | ✅ | ✅ |
| Local model run (llama.cpp) | ✅ Metal, sandbox-exec | ✅ CPU, no sandbox | ❌ no process | ✅ Metal, sandbox-exec | ✅ CPU, no sandbox | ✅ CPU, no sandbox | ⚠️ in-process, Metal (more than Qt; no isolation) | ⚠️ in-process, CPU (no isolation) |
| Claude Code in a cube | ✅ | ✅ | ❌ | ✅ | ✅ | ✅ | ❌ | ❌ |
| MCP for outside Claude (`--mcp-stdio`) | ✅ | ✅ | ❌ | ✅ | ✅ | ⚠️ (no Claude Desktop on Linux: Claude Code only) | ❌ | ❌ |
| ML install + training | ✅ sandbox-exec | ❌ refused | ❌ (misleading "install Python" text) | ✅ sandbox-exec | ⚠️ AppContainer, never run | ⚠️ Landlock, never run; UDP not blocked, TCP only from kernel 6.7 | view only | view only |
| ML results view | ✅ | ✅ | ✅ (no runs to show) | ✅ | ✅ | ✅ | ✅ (no runs: nothing syncs them from a computer) | ✅ (same) |
| Agents evaluation / backtest tools | ✅ | ✅ (with a model) | ❌ no model | ✅ | ✅ | ✅ | ✅ with an in-process model | ✅ with an in-process model |

## Gaps ranked (all pages)

1. **Live book and live footprint not ported (medium).** Technical data's Live book tab says "not kept in this version yet". The pair dialog's toggle is saved but nothing uses it. The agents' get_order_book (live) and get_footprint (last 48 h) refuse. The original blocker is gone: Charts' DepthStream and TradeStream now exist in Cross (services/charts/flow/). Qt: src/technicaldata/LiveBook.cpp, LiveFootprint.cpp, src/ai/OrderFlowTools.cpp:4-11. Cross: services/ai_data_tools/orderflow.rs:7-13,29,496-499, technical.rs:183.
2. **Macro history only from 2000 (medium to large).** The macro and rates families lose 40 to 60 years, so the 3D views and get_macro_facts / get_macro_chains do too. Cross's macro service has no deep store.
3. **ML training on Windows and Linux never executed (medium).** The AppContainer, ACL and job-object path and the Landlock path need a real session on each OS. Linux network isolation is partial while the page says "no network". This is a Cross addition (Qt has no ML there), so it is a risk rather than a parity gap.
4. **Page state lost on tab switch (small to medium, app-wide).** Cross unmounts pages (App.tsx:38-44). Macro data's zoom, selection, family and 2D / 3D view, Technical data's timeframe, and probably chat scroll and ML selection are lost. The 3D views are rebuilt each time.
5. **On-device local models have no isolation (small to medium, design).** On iOS and Android, llama.cpp runs on an app thread, so a crash or out-of-memory error in a multi-GB model kills the whole app. The AgentsPage.tsx:13-14 comment still says local models cannot run on iOS, which is stale.
6. **No import of the Qt app's data (small).** Cross uses its own data folder (com.deepwater-terminal.cross). A user who switches downloads everything again: about 6 000 Binance pages for BTCUSDT, days of Dukascopy history, the models (several GB) and the ML environment.
7. **No clean stop at quit (small).** The collectors' stop() and the indicators' shutdown() exist but are never called; the Exit handler in lib.rs only stops Pine.
8. **Test tooling is different (small to medium).** tools/check_asof_leaks.py and tools/replay_journal.py drive the Qt binary only. Cross has unit tests instead: a planted-leak check for ML tools only (ai_ml_tools/mltools/tests.rs:289), and "nothing after the moment" for data tools (ai_data_tools/tests.rs:404). There is no planted-leak check for the data, order-flow and backtest tools.
9. **Missing in-app test hooks (small).** DW_AI_TOOLTEST / MLTEST / EVAL / UNTICK_ON_CALL were moved to cargo tests, and UNTICK_ON_CALL has no equivalent. Also missing: 7 of 11 ML hooks (INSTALL, LOAD, TRAIN, PICK, UNTICK, COMPARE_SCROLL, COMPARE_OPEN), DW_TECHNICALDATA_STEPS and the 8 DW_TECHNICALDATA_PAIR_* dialog hooks.
10. **Small ML differences.** CSV import goes through the webview as a UTF-8 string (datasets.rs:1098, ml.rs:450), so non-UTF-8 files are mangled and big files are heavy; Qt reads the bytes. Landlock / AppContainer errors are untranslated English (sandbox.rs:192-347). The "Pick a source and LOAD it." hint and the `--complete-ml-references` developer flag are missing.
11. **Minor data differences.** Calendar actuals are re-read per week change, not recorded per arriving actual (same facts). The removal of the central-bank feed's month from the BIS rate chains is approximated.

## What could not be established

- Anything on screen. The AI pages were never captured; the WebGL2 3D views on WebKitGTK (Linux) and the Android WebView are the main rendering risk, and neither are the phone layouts.
- Whether llama.cpp in-process actually loads and answers on a real iPhone or Android device, and with which memory limits.
- Whether the Tauri NSIS installer and the Linux deb / AppImage carry deepwater-llm. CI checks the macOS .app and the Windows .zip only.
- Whether Windows and Linux ML training work at all, and whether the ignored macOS end-to-end ML test was ever run.
- Whether the importer gives the same facts and chain keys as Qt on real data, whether check_indicator accepts and refuses exactly the same indicators, and whether indicator values are bit-identical (Qt builds that code with -ffp-contract=off).
- Whether each read_data tool's text matches the C++ character for character on live data. The tests check names, schemas, marks and fixtures, not live outputs side by side.

---

## Data tab — Qt (main) vs Cross (branch Cross, worktree cross-wt/cross)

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

### Data › Macro data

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

### Data › Technical data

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

### Per platform

| Feature | Qt macOS | Qt Windows | Qt iOS | Cross macOS | Cross Windows | Cross Linux | Cross iOS | Cross Android |
|---|---|---|---|---|---|---|---|---|
| Macro data page, importer, 2D | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Macro data 3D views | ✅ OpenGL | ✅ OpenGL | ✅ OpenGL ES | ✅ WebGL2 (WKWebView) | ✅ WebGL2 (WebView2) | ⚠️ WebGL2 in WebKitGTK, depends on the driver; not verified | ⚠️ WebGL2 WKWebView, not verified | ⚠️ Android WebView WebGL2, not verified |
| Macro history depth (macro, rates) | from 1940s / 1960 | same | same | **from 2000** | from 2000 | from 2000 | from 2000 | from 2000 |
| Technical data collectors (Binance, Dukascopy, archives, indicators) | ✅ | ✅ | ✅ while the app runs | ✅ | ✅ | ✅ | ✅ while the app runs (stops when suspended, catches up) | same as iOS |
| Live book / live footprint | ✅ | ✅ | ✅ | ❌ | ❌ | ❌ | ❌ | ❌ |
| Clean stop at quit | ✅ | ✅ | ✅ | ⚠️ | ⚠️ | ⚠️ | ⚠️ (also killed by the OS) | ⚠️ |

No `cfg(desktop)` / `cfg(mobile)` / `Q_OS_IOS` branch exists in either app's Data code, so both pages are meant to be identical on every platform.

### Gaps ranked

1. **LiveBook / LiveFootprint not ported.** This empties the page's "Live book" tab and the agents' live order book and today's footprint (ai_data_tools/orderflow.rs answers "not kept"). The dialog's toggle is saved but nothing uses it. Its prerequisite (Charts' DepthStream/TradeStream) now exists in Cross. Size: **medium** (port LiveBook.cpp 94 lines + LiveFootprint.cpp 81 lines + panel tab + tool wiring + startup).
2. **Macro history begins in 2000** (macro and rates families). Qt reads `MacroStore::deep()` (BIS since the 1940s, World Bank since 1960) and `rawSeries`; Cross's services::macro has only the pages' store. The facts DB, the chains, the 3D views and the agents' facts tools all lose 40 to 60 years. Size: **medium–large** (a deep store in services::macro: the same datasets without start dates, plus rawSeries).
3. **Page state lost on tab switch** (Cross unmounts pages, App.tsx:38-44). Lost: macro 2D zoom, selection, search, family, 2D/3D view (3D rebuilt each time), and the technical data TF and scroll. Qt keeps the widgets alive. This is app-wide, not specific to Data. Size: **small–medium** (keep-alive of visited pages, or persist the view state).
4. **No import of the Qt app's databases.** macro-data.sqlite and technical-data.sqlite have the same schema, but Cross uses its own folder (com.deepwater-terminal.cross). A user who switches re-downloads everything: BTCUSDT's full history is ~6 000 Binance pages, and the forex history from 2003 takes days on Dukascopy. Size: **small** (offer a copy from the Qt folder on first run).
5. **No clean stop at quit** for the collectors, the indicators and the writers. Size: **small**.
6. **Test harness hooks missing**: DW_TECHNICALDATA_STEPS with its dump, and the 8 DW_TECHNICALDATA_PAIR_* dialog hooks. These are only needed for automated verification. Size: **small–medium**.
7. Calendar actuals recorded per week change rather than per arriving actual (same facts, a little more work). BIS feed month removal is approximated. Size: **small**, low priority.

### Could not establish

- Whether the WebGL2 views (landscape, cube) and the phone layouts render and perform as in Qt on any platform: nothing was launched (audit is read-only, and the AI/Data pages were never checked on screen per the porter notes). WebGL2 on Linux WebKitGTK and the Android WebView is the main risk.
- Whether every importer family gives the same facts and chain keys as Qt on real data. I compared the code paths, not their output.
- Whether check_indicator in Cross accepts and rejects exactly the same indicators and settings as the C++ (same algorithm by reading; not run).
- Whether the Cross technical data indicator values are bit-identical to the Qt ones (Qt builds src/technicaldata with -ffp-contract=off; the Rust engine's float contraction was not checked).


## AI › ML — Qt (main) vs Cross (branch Cross)

Qt: `src/pages/ai/MlPage.cpp` (2901 l.), `src/pages/ai/MlCompareView.cpp`, `src/ml/{Catalog,Datasets,Environment,Runs,Compare,Comparison}.cpp`, `src/trials/Registry`, `resources/ml/{train.py,requirements-*.lock}`.
Cross: `cross/src/pages/ai/ml/{MlPage,Results,Compare,charts}.tsx, ml.ts`, `cross/src-tauri/src/services/ml.rs` + `ml/{catalog,datasets,env,runs,sandbox,compare,comparison,trials}.rs`.

Overall verdict: **the most faithful port among the AI pages.** The trainer is the Qt file itself (`runs.rs:27` `include_str!("../../../../../resources/ml/train.py")`, lock files likewise `env.rs:30-31`), so every algorithm, metric, reference (no-skill, persistence, HAR/EWMA), walk-forward, after-cost trading evaluation and RL simulation is the same Python code. The catalogue is copied entry for entry (25 algorithms, same ranges and defaults). A script check of every `translate("ai", …)` string: 322 in MlPage.cpp, only 3 missing in Cross; 81 `T("…")` in MlCompareView.cpp, none missing; 24 in Datasets.cpp, 5 in Environment.cpp, 19 in Runs.cpp, none missing except the Qt "macOS only" refusal. Cross goes **further** than Qt on Windows and Linux (Qt does not train there at all). The gaps are small: test hooks, CSV import passed as text, Windows/Linux paths never run, a few untranslated Cross-only errors.

### 1. Page inventory

| Item | Qt file:line | Cross file:line | Status |
|---|---|---|---|
| Header: title ML, subtitle, environment line (Python / scikit-learn / PyTorch / LightGBM / XGBoost versions, colours, tooltip of unavailable libs) | MlPage.cpp:936-971, 1302-1338 | MlPage.tsx:352-366, 680-698 | ✅ same texts and logic. Cross adds a first case: phones show `unsupported` text (ml.rs:153-178) |
| INSTALL / INSTALL PYTORCH / CANCEL with confirm dialogs (300 MB, 700 MB texts) | MlPage.cpp:946-967 | MlPage.tsx:368-379, 686 | ✅ |
| Install log line (pip's last line, green/red outcome) | MlPage.cpp:969-1005 | MlPage.tsx (installMsg, events ml-install-line / ml-install-done, ml.rs:18-20) | ✅ |
| Five family pills + description, `ml.family` setting | MlPage.cpp:974-996 | MlPage.tsx:163, 682-698 | ✅ |
| DATA: sources PRICES / MACRO / COT / CSV / TECHNICAL DATA | MlPage.cpp:1076 | MlPage.tsx:499 | ✅ (Underline pills in both) |
| Prices interval 1D/1W/1H; Technical data timeframes, rows 50k/200k/500k/1M, "order flow" box | MlPage.cpp:1083-1103 | MlPage.tsx:26-27, 505-525 | ✅ settings ml.marketTf / ml.marketRows / ml.orderFlow kept |
| Key list per source (instruments, economies, COT markets, Technical-data pairs) | MlPage.cpp:1406-1440 | ml.rs:221-245 `ml_sources` | ✅ |
| Data follows the selection (auto-load), LOAD button | MlPage.cpp:1236-1259 | MlPage.tsx:280-287, 514 | ✅ |
| CHOOSE FILE… (CSV) | MlPage.cpp:1249-1259 (QFileDialog → path, file copied by Datasets) | MlPage.tsx:510, 293-296; ml.rs:450 `ml_dataset_import(name, text)`; datasets.rs:1098 | ⚠️ the webview reads the file as a UTF-8 **string** and sends it whole over IPC: a non-UTF-8 file (Latin-1 CSV) gets replacement characters; a large file (hundreds of MB) goes through JS memory and JSON. Qt reads the bytes from disk. Picker title "A CSV file with a header row" not used (HTML input) |
| "Pick a source and LOAD it." placeholder | MlPage.cpp:1112 | — | ⚠️ missing hint text (cosmetic) |
| Target, transform (8 transforms incl. realized vol / range / size of move / big move), horizon 0-250, hint texts per family | MlPage.cpp:1116-1135, 1590-1636 | MlPage.tsx:298-347; catalog.rs TRANSFORMS | ✅ texts identical |
| Features list, ALL / NONE, levels unticked by default, choice kept across loads, target column excluded at same row | MlPage.cpp:1136-1150, 1478-1542 | MlPage.tsx:240-252, 310-323 | ✅ |
| Lags 0-10 | MlPage.cpp:1152 | MlPage.tsx:559 | ✅ |
| MODEL: algorithm list per family, disabled when lib missing, "needs PyTorch" | MlPage.cpp:1162, 1360-1370, 1325-1335 | MlPage.tsx:570-576 | ✅ |
| Parameters from the catalogue (int / decimal / choice / text) | MlPage.cpp:1637-1668 | MlPage.tsx (Spin / Select, params) | ✅ |
| VALIDATION: test % 5-50, CV folds 0-10, task auto/classification/regression, one cut / walk-forward 5 / 10 (folds disabled with WF) | MlPage.cpp:1176-1199 | MlPage.tsx:594-612 | ✅ |
| NAME (default name) | MlPage.cpp:1202-1205, 1727-1729 | MlPage.tsx:410-411, 614; ml.rs:466 | ✅ |
| TRAIN / STOP, blocking reasons in order, progress bar, "Training "%1": %2", sandbox note | MlPage.cpp:1676-1739 | MlPage.tsx:383-418, 618-620 | ✅ same checks, same order; Cross adds the phone reason first |
| Job JSON sent to train.py (family, target, target_transform, horizon, features, lags, algorithm, params, test_size, cv_folds, task, seed 42, date_column, validation/wf_folds) | MlPage.cpp:1715-1725 | MlPage.tsx:399-405 | ✅ identical |
| Default cost_bp by market (15 Binance, 2 forex, 5 other) | Runs.cpp:200-207 | runs.rs:405 `default_cost_bp` | ✅ |
| RUNS: list (state, name, data set, by), tick boxes, ⌘/Ctrl-click tick | MlPage.cpp:204-345 | MlPage.tsx:638-670 | ✅ |
| DELETE (confirm), FOLDER (open in Finder) | MlPage.cpp:1221-1222 | MlPage.tsx:633-634; ml.rs:481 `ml_folder` (tauri opener, desktop only) | ✅ FOLDER disabled on phones |
| COMPARE / COMPARE (n): ticked, or similar runs; messages (none / not done / fewer than 2) | MlPage.cpp:1757-1812 | MlPage.tsx:437-461, 629; ml.rs:496-510 | ✅ (Cross counts "finished" by run state, Qt by `gather()` items: same in practice) |
| Comparison report (SAME MARKET / SEVERAL MARKETS tables, verdicts, Bonferroni, bootstrap p, PBO, excluded runs and why), open a run, ‹ BACK TO THE COMPARISON | MlCompareView.cpp (all), MlPage.cpp:1813-1842, 1854 | Compare.tsx (all), Results.tsx:481 | ✅ all 81 strings present |
| Supervised result: metrics table TEST/TRAINING/NO SKILL, persistence, references, walk-forward line, CV, importances bars, confusion matrix, latest prediction, prediction chart, trading after costs vs constant | MlPage.cpp:1843-2031, 1543-1589 | Results.tsx:37-73, 99-222; charts.tsx PredChart:80, ImportanceBars:322 | ✅ |
| Unsupervised result: groups table, regime strip, scatter map (groups / anomaly / time), score line, k-scan, PCA components | MlPage.cpp:2032-2189, 521-925 | Results.tsx:234-359; charts.tsx:109-200, 294 | ✅ |
| Reinforcement result: equity chart, RL curve per episode | MlPage.cpp:2190-2277, 756-885 | Results.tsx:360-423; charts.tsx:229, 262 | ✅ |
| Semi-supervised block | MlPage.cpp:2278-2306 | Results.tsx:74-98 | ✅ |
| Self-supervised result: loss chart, probe vs raw features, unusual windows | MlPage.cpp:2307-2391 | Results.tsx:424-474; charts.tsx:203 | ✅ |
| Live curve of a running training (event "point": cv_mae, loss, return), read back from log.txt for older runs | Runs.h `points`, `withPoints` | runs.rs:257-290; charts.tsx:348 `LiveCurve`; event ml-run | ✅ |
| Layout modes Desktop / Phone (< 1210 px) / Short (< 420 px high), DATA/MODEL/RUNS bar, `ml.section`, finger-size targets, families strip scrolled to the chosen one | MlPage.cpp:2385-2600 | MlPage.tsx:25, 106, 492, Ml.css | ✅ same thresholds (never checked on screen in Cross) |
| Test hooks | MlPage.cpp:5-9, 2616-2720: DW_ML_INSTALL, FAMILY, LOAD, TRAIN, RUN, COMPARE, COMPARE_SCROLL, COMPARE_OPEN, PICK, UNTICK, SECTION | MlPage.tsx:10-11, 163-165, 465-477: ?ml-family, ?ml-section, ?ml-run, ?ml-compare | ⚠️ 7 of 11 missing: INSTALL, LOAD, TRAIN, PICK, UNTICK, COMPARE_SCROLL, COMPARE_OPEN, so the Qt end-to-end screenshot recipes (load → train, pick-while-loading race) cannot be replayed in Cross |
| CLI `--complete-ml-references` (no window) | main.cpp:81-89 | — | ❌ missing (developer tool only) |
| Translations | context "ai" | `t("ai", …)` from fr.json; Cross-only texts in fr-cross.json | ⚠️ the phone refusal is translated; **sandbox errors are plain English Strings** (sandbox.rs:192 "Landlock: …", 207 "This Linux kernel has no Landlock…", 286-325 AppContainer / ACL errors) |

### 2. Services

| Item | Qt file:line | Cross file:line | Status |
|---|---|---|---|
| Catalogue: 25 algorithms (8 supervised, 8 unsupervised, 3 semi, 3 self/PyTorch, 3 RL), params, `needs` | Catalog.cpp:5-79 | catalog.rs:66-150 (test at 168 counts them) | ✅ identical, entry by entry |
| Trainer script | resources/ml/train.py | embedded unchanged, runs.rs:27, 309-315 | ✅ same file |
| Lock files, pip `--only-binary=:all: --require-hashes` | Environment.cpp:127-133 | env.rs:30-31, 330-450 | ✅; Linux adds `--no-deps` (env.rs:13-15, 380) because the lock lists the macOS / Windows dependency sets only |
| Find Python 3.11+ | Environment.cpp:34-46: macOS paths only (python.org framework, Homebrew) | env.rs:173-200: macOS same; Windows %LOCALAPPDATA%\Programs\Python and Program Files; Linux /usr/bin, /usr/local/bin | ✅ macOS same; Cross extends to Windows / Linux |
| Venv layout | `<data>/ml/venv/bin/python` | env.rs:117-118 (`Scripts\python.exe` on Windows) | ✅ |
| libomp detection for LightGBM / XGBoost | Runs.cpp:174 | runs.rs:327-378 `sandbox_reads` | ✅ |
| Run folder: run.json, log.txt, stderr.txt, work/{job.json, result.json, predictions.csv, model.joblib…}; older runs work == dir; run_file refuses symbolic links | Runs.h:1-15, Runs.cpp | runs.rs:1-27, 155-240 | ✅ same files; run.json adds `error_tr` (Qt ignores extra keys) |
| Data set read in place, read-only (not copied) | Runs.cpp | runs.rs:452-471 | ✅ |
| One training at a time; AI-started run stopped after 30 min | Runs.h:89, Runs.cpp | runs.rs:28, 584-590 | ✅ |
| OMP_NUM_THREADS 4 (training) / 2 (references), LANG | Runs.cpp:248, 375 | runs.rs:380-386 | ✅ |
| References completed later (train.py --refs), 20 s after launch | Runs.cpp:86, 339-399 | ml.rs:104-121, runs.rs:713 | ✅ |
| Data sets: Prices (Yahoo, by dates since range=max gives monthly bars), Macro, COT (+ futures close), CSV, Technical data (rows, warm-up, order-flow columns, as-of cut for evaluation) | Datasets.h:1-30, Datasets.cpp | datasets.rs:1-20, 758-1095 | ✅ |
| 5 GB cap, oldest data sets pruned, never the one training; .meta.json | Datasets.h:46 | datasets.rs:33, 388-418 | ✅ |
| Statistics: balanced accuracy, MAE, common rows, paired moving-block bootstrap (same mt19937 so the same p-values), Bonferroni, PBO (CSCV), row scores | Compare.h / Compare.cpp | compare.rs:16-330 (Mt19937 at 165) | ✅ |
| Comparison: choose / gather / similar_to / build / to_text (agents' text) | Comparison.h | comparison.rs:626-1118 | ✅ |
| Trial registry `<data>/trials/trials.sqlite` (record_trial, record_trials at launch) | src/trials/Registry.h, Comparison.cpp | trials.rs, comparison.rs:973-1033, ml.rs:108 | ✅ |

### 3. Per platform

| Platform | Qt (native) | Cross |
|---|---|---|
| macOS | Full: install, train in `sandbox-exec`, view, compare | Full: same `sandbox-exec` profile (sandbox.rs:45-60, unit test `macos_profile_is_the_qt_one` sandbox.rs:564). End-to-end test exists (`ml::tests::install_and_train_end_to_end`, `#[ignore]`) |
| Windows | **No ML**: `findPython` looks only at macOS paths, so the page says "no Python 3.11+"; `Runs::start` refuses: "Trainings run in a sandbox that exists only on macOS for now." (Runs.cpp:209-213) | **More than Qt, never run**: python.org Python found, venv, pip with hashes, training in an AppContainer with no capabilities + job object + ACL grants revoked after (sandbox.rs:238-560). Compile-only per the porter notes: never run on a real Windows machine |
| Linux | — (no Qt Linux build) | Install with `--no-deps`; training under Landlock (refused on kernels without it; TCP blocked only on ABI 4 / Linux 6.7+, **UDP not covered**, sandbox.rs:6-9). PyTorch's Linux wheel may fail to import (CUDA libs), which the probe reports. Never run |
| iOS | View only in theory: dw::Process always fails, so no Python and no training; page shows "no Python 3.11+ on this computer: install it from python.org" (misleading) | View only: `sandbox::unsupported()` (sandbox.rs:62-65) → "Trainings run on a computer: open Deepwater on macOS, Windows or Linux…"; INSTALL hidden, TRAIN and FOLDER disabled |
| Android | — | Same as iOS |

On phones, "view the runs" means the runs on that phone's own disk: neither app syncs runs from a computer, so in practice the list is empty on both.

### 4. Gaps, most important first

1. **Windows / Linux training never run** (⚠️, medium to verify). Cross adds what Qt lacks (Qt cannot train on Windows), but the AppContainer + ACL + job-object path and the Landlock path have only been compiled. The first real run needs: python.org install found, venv `Scripts\python.exe` started inside the AppContainer (the launcher starts the base interpreter, which needs the one-time ACL grant), pip `--no-deps` on Linux giving an importable set, PyTorch on Linux. Size: medium (a session on each OS + fixes).
2. **CSV import as text over IPC** (⚠️, small). Encoding loss on non-UTF-8 files and memory cost on big files. Fix: Tauri dialog plugin path → Rust reads the bytes (the desktop has a path; mobile can keep the text). Size: small.
3. **Test hooks missing** (⚠️, small): DW_ML_LOAD / TRAIN / PICK / UNTICK / INSTALL / COMPARE_SCROLL / COMPARE_OPEN have no `?ml-…` equivalent, so the Qt screenshot and regression recipes (the AUD/CHF "trained on the wrong data" race) cannot be replayed. Size: small.
4. **Sandbox errors untranslated** (⚠️, small): Landlock / AppContainer / ACL errors are raw English `String`s (sandbox.rs:192-347), shown as is in French. Size: small.
5. **Linux network isolation partial** (⚠️, small to document / medium to fix): UDP is not blocked, and neither is TCP before Linux 6.7, while the page still says "no network". Size: small to word the note per kernel; medium to add seccomp.
6. **Cosmetic**: the "Pick a source and LOAD it." hint is missing; the "no Python… python.org" advice on Linux (distribution package more apt). Size: small.
7. **`--complete-ml-references` CLI** missing (❌, developer tool only). Size: small.

No Qt ML feature is missing in Cross: all five families, the 25 algorithms, walk-forward, PBO, after-cost trading evaluation, HAR/EWMA volatility references, COMPARE (both modes), trial registry, live curves and references completion are there.

### 5. What I could not establish

- Whether any of it renders right: the Cross AI pages were never checked on screen (porter notes). Includes canvas charts at devicePixelRatio, phone and short layouts, the comparison tables in compact mode.
- Whether Windows / Linux install and training work (only read, never run; the CI builds those targets but runs no ML).
- Whether the `#[ignore]` macOS end-to-end test (`ml::tests::install_and_train_end_to_end`) was ever run, and what it gave.
- Behaviour with very large CSV imports through the webview (the IPC size limit was not measured).


### AI › LLM (Local models | Integration)

Paths: Qt = `<deepwater>/…`, Cross = `cross-wt/cross/…`.

| Item | Qt | Cross | Status |
|---|---|---|---|
| Two parts Local models / Integration, choice saved (`ai.llm.part`), hook DW_AI_LLM_PART | src/pages/ai/LlmPage.cpp:2,32 | src/pages/ai/models/LlmPage.tsx:2,24 (`?ai-llm-part=`) | ✅ |
| Hub search (GGUF only / all formats, sort most downloaded / liked / updated, first 50) | src/pages/ai/AiModelsPage.cpp:191-205,347 | src/pages/ai/models/LocalModelsPart.tsx:268-281,193 | ✅ |
| Model details: licence, gated note, downloads, updated, OPEN ON HUGGING FACE | AiModelsPage.cpp:381-396 | LocalModelsPart.tsx:317-331 | ✅ |
| File list with quant + size, "No GGUF file…" | AiModelsPage.cpp:419-443 | LocalModelsPart.tsx:346 | ✅ |
| Download queue: one at a time, resumable (.part + Range), SHA-256 check, PAUSE / RESUME / CANCEL, speed / min left, free-space check | AiModelsPage.cpp:428-531; src/ai/ModelHub.cpp | LocalModelsPart.tsx:60-68,238,375-380; src-tauri/src/services/ai/hub.rs:1-12 | ✅ |
| Installed list: SHA-256 verified / no checksum, SHOW, DELETE (confirm), disk line, OPEN FOLDER | AiModelsPage.cpp:326-327,547-567,164 | LocalModelsPart.tsx:391-415 | ✅ (SHOW / OPEN FOLDER on phones: not checked what they do in a mobile sandbox) |
| HF token: write-only, sent to huggingface.co only (redirect followed by hand) | AiModelsPage.cpp:175,332-335 | hub.rs:3-6; LocalModelsPart.tsx:5,262,449 | ✅ |
| Test hooks DW_AI_SEARCH / DW_AI_OPEN / DW_AI_DOWNLOAD | AiModelsPage.cpp:3-4 | LocalModelsPart.tsx:7-8 (`?ai-search=` etc.) | ✅ |
| Phone layout (one column, fixed heights, combo for sort) | AiModelsPage.cpp + PhoneScroll.h | LocalModelsPart.tsx:9-13 | ✅ (never seen on screen) |
| Integration: Claude Code program / version / account, RECHECK, install + `claude auth login` hints | src/pages/ai/IntegrationPage.cpp:80-86,269-287 | src/pages/ai/models/integration/IntegrationPart.tsx:170-251 | ✅ |
| Model + effort choices (DEFAULT…MAX), `ai.claude.model` / `ai.claude.effort` | IntegrationPage.cpp:97-116 | IntegrationPart.tsx:178,269; services/integrations/claude_code.rs:174-185 | ✅ |
| Load into an environment ENV 1-4, LOAD / REPLACE / EJECT | IntegrationPage.cpp:122-139,294-297 | IntegrationPart.tsx:274-301 | ✅ |
| "Deepwater in Claude": MCP for outside clients, SWITCH ON/OFF (`ai.mcp.external`), call count, ADD/REMOVE for Claude Code and Claude Desktop, restart note | IntegrationPage.cpp:158-198,308-328; src/ai/McpBridge.h | IntegrationPart.tsx:202-214,333-338; services/integrations/bridge.rs, mcp.rs:13-19 | ✅ |
| iOS (Qt) / iOS + Android (Cross): no program | Qt shows "not found" (IntegrationPage.cpp:7) | "Not available on this device." (IntegrationPart.tsx:8; integrations.rs:11) | ⚠️ different text (clearer), same function |
| opencode | not in the rebuilt Qt app | not ported (integrations.rs:13-14) | ✅ (nothing to port) |

### AI › Agents

| Item | Qt | Cross | Status |
|---|---|---|---|
| Model list (local models + Claude Code), memory line | src/pages/ai/AgentsPage.cpp:125 (ModelList) | src/pages/ai/agents/AgentsPage.tsx | ✅ |
| Four cubes (voxel drawing, light from the core), 2×2 / row / column modes | AgentsPage.cpp:195 (CubeCard), src/pages/ai/VoxelCube.cpp | AgentsPage.tsx:194; agents/VoxelCube.tsx:100-258 | ✅ (canvas re-draw; never compared on screen) |
| Drag a model onto a cube, drag cube→cube to move, EJECT; persisted `ai.slots` | AgentsPage.cpp:2-3; src/ai/Slots.h | AgentsPage.tsx:3-9; services/ai/slots.rs:6,150 | ⚠️ better: Cross adds press-and-hold drag for fingers (Qt phones could not drag) |
| Skills per cube (read_data / ml / backtest), `ai.skills`, rechecked at every call | src/ai/Tools.cpp:11-30; Slots.h | services/ai/tools.rs:36-60; slots.rs:191-208 | ✅ same ids and English texts |
| Evaluation mode (`ai.asof`) and blind trials (`ai.blind`, Blind mask) | Slots.h:41-49; src/ai/Blind.cpp | slots.rs:215-237; services/ai/blind.rs | ✅ |
| EVALUATION dialog: market line, From/To/Horizon/Decisions/Repeats/Trials (named/blind/both), memory probe line, Probe / Run / Stop | AgentsPage.cpp:540-600 | agents/EvalDialog.tsx:30-172; services/ai_ml_tools.rs:96-147 (ai_eval_*) | ✅ |
| Evaluation protocol: knowledge probe, protocol tiers A/B, FORWARD (tier C) scheduler, reports, trial registry | src/ai/Evaluation.h:1-100, Evaluation.cpp | services/ai_ml_tools/evaluation.rs:148-956 (+ agenteval.rs, agent_trials.rs) | ✅ (forward: ai_eval_forward_start/stop) |
| Chat (ChatView): streaming, markdown, think blocks, STOP, CLEAR (also Claude Code transcripts), stats, tick boxes, mini cube | src/pages/ai/ChatView.cpp; src/ai/ClaudeTranscripts.cpp | agents/ChatView.tsx, markdown.tsx, boxes.tsx; services/agents_page.rs:1-40 (agents_messages tail); integrations/transcripts.rs | ✅ every Qt "ai" string of ChatView found in Cross |
| WEB / TOILE view (Constellation: Collecte / Entraînement / Comparaison nodes), `ai.constellation`, DW_AI_CONSTELLATION(_FLIP) | ChatView.cpp:388-393; Constellation.cpp | ChatView.tsx:353-385; Constellation.tsx:36-111; agents_page.rs (agents_compare) | ✅ |
| Activity panel (now / ML training live curve / last actions) | src/pages/ai/AgentActivity.cpp | agents/AgentActivity.tsx:459 | ✅ (Qt's optional 3D box `ai.activity3d`, off by default via kOffer3D, not ported — invisible) |
| Engine: one `deepwater-llm` per lit cube, JSON-lines protocol, Hermes/Qwen `<tool_call>`, ≤6 rounds, conversation.json, `ai.ctx`, `ai.temperature` | src/ai/Engine.h:9-27, Engine.cpp:200-237; helpers/llm | services/ai/engine.rs:1-40,474-490; ai/runner.rs:1-30 (llama-cpp-sys-2 port of helpers/llm/main.cpp); src-tauri/src/bin/deepwater-llm.rs | ✅ |
| macOS sandbox (sandbox-exec profile) | Engine.cpp:133,234 | engine.rs:423-432,1407 | ✅ (Cross also allows Metal's shader cache) |
| Windows / Linux: no sandbox, clean environment | Engine.cpp:236 | engine.rs:1413-1435 | ✅ same (both unsandboxed) |
| iOS / Android: model in-process on a thread | Qt iOS: impossible (no process) | engine.rs:1498-1512 (cfg(mobile)) | ⚠️ Cross does MORE than Qt; but no process isolation (a llama crash or OOM kills the app); AgentsPage.tsx:13-14 comment still says "on iOS neither a local model … can run" (stale) |
| Claude Code in a cube (`claude -p`, tools off, own MCP only, --resume, ≤20 calls/question, old-version fallback) | Engine.h:21-24, src/ai/ClaudeCode.cpp | integrations/claude_code.rs:342 (MAX_CALLS 20); integrations.rs:4-6 | ✅ desktop; ❌ mobile on both |
| MCP server (/mcp/n per env + /mcp/ext, token in mcp.json 0600, Origin/Host checks, 30 ext calls/min, mcp/journal.jsonl) | src/ai/McpServer.h:11-26 | integrations/mcp.rs:1-61 | ✅ |
| `--mcp-stdio` bridge | src/ai/McpBridge.h; main.cpp | src-tauri/src/main.rs:5-10; integrations/bridge.rs | ✅ desktop |
| Replayable tool journal (question / tool / answer lines, fingerprints) | Engine.h:94-103 | engine.rs:1141-1190 | ✅ format ported; ⚠️ the Python replayer tools/replay_journal.py drives the Qt binary only |
| Agent tools: 39 tools, same names (get_* ×26 incl. get_footprint / get_order_book / get_open_interest, ml_* ×10, bt_* ×4) | src/ai/DataTools.cpp:1014-1083, OrderFlowTools.cpp:565-584, MlTools.cpp:718-764, BacktestTools.cpp:520-530 | services/ai_data_tools.rs:52-64 (C++ order, tested ai_data_tools/tests.rs:61), ai_ml_tools/mltools.rs, ai_ml_tools/backtest.rs | ✅ names, schemas (tests.rs:87 "schemas_as_the_cpp"), clock classes and external marks (ai/tools.rs:97-105 = Tools.cpp:33-38) |
| get_order_book live book + get_footprint live footprint (LiveBook, last 48 h in RAM) | OrderFlowTools.cpp:4-11 | ai_data_tools/orderflow.rs:7-13,29,327,375,496-499; technical.rs:183 | ❌ live part missing: answers "not collected in this version of Deepwater yet"; stored history only |
| Backtest tools on Charts engines (rules + Pine via PineTS, quant checks, trial registry) | src/ai/BacktestTools.cpp | ai_ml_tools/backtest.rs:1-30 (charts::bt, charts::js::pine_strategy/pine_quant, trials.sqlite) | ✅ (no longer refused: Charts is ported) |
| Clock leak test (random future + planted leak, DW_PLANT_LEAK) | tools/check_asof_leaks.py (drives the Qt app over MCP, all AsOf tools) | ai/tools.rs:217-220 (DW_PLANT_LEAK); ai_ml_tools/mltools/tests.rs:289 (ML tools only); ai_data_tools/tests.rs:404 (data tools: nothing after the moment) | ⚠️ unit tests instead of the end-to-end harness; no planted-leak check for data / order-flow / backtest tools |
| Test hooks DW_AI_SLOTS/SKILLS/ASOF/BLIND/HOVER/LIGHT/CHAT/ASK/EVALDLG | AgentsPage.cpp:5-9,1021-1050 | AgentsPage.tsx:16-20,349-423 (URL params) | ✅ |
| DW_AI_TOOLTEST / DW_AI_MLTEST(_CALLS,_SKIP) / DW_AI_EVAL(_QUIT) / DW_AI_UNTICK_ON_CALL | AgentsPage.cpp:764-800,955-1000 | replaced by cargo tests (AgentsPage.tsx:20-21; ai_data_tools/tests.rs:547 live run of every tool) | ⚠️ no in-app hook; DW_AI_UNTICK_ON_CALL has no equivalent found |
| Footer text, translations (context "ai") | AgentsPage.cpp:750-754 | every Qt "ai" string of AgentsPage/ChatView/Constellation/AgentActivity found in Cross (the probe line moved to evaluation.rs:416) | ✅ |

