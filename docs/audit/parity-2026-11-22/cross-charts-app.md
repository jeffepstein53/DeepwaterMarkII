# Cross vs Qt: Charts tab (A) and app-level (B)

Read-only audit, 2026-11-22. Qt = `<deepwater>` (main, 0.3.0). Cross = worktree `cross-wt/cross` at
3a4208f (branch Cross, version 0.1.0). Paths below: Qt relative to the repo root, Cross relative to `cross/`.
Legend: ✅ same · ⚠️ different (how) · ❌ missing in Cross · ➕ Cross has more.

## Summary

The Charts tab is a near-complete port. The core (92 of 92 indicators, 16 of 16 chart types, 14 of 14 drawing tools,
every local API route, every provider and keyed feed, order flow, Pine, custom JS, the tester, the 7 bottom tabs and 4
side tabs, the settings modal and the keys) matches the Qt app. What differs is how things reach the user:
- alerts reach the system on fewer platforms than before;
- downloads (PNG/CSV) rely on a blob link that the webviews may ignore;
- the TradingView attribution is nowhere in the app;
- alert toasts and sounds need the Charts page to be on screen.

The app shell is where most of the gaps are:
- only the current page is mounted, so there is no page preload and no keep-alive;
- Cmd+1..0 and Cmd+[ / ] are missing;
- there are no macOS menu entries;
- the dev command-line flags are missing (`--screenshot`, `--layout-audit`, `--perf-audit`, `--lang`, `--theme`,
  `--updates`, `--goto`, `--quit-after`);
- the user's Qt data folder and settings are not read at all: a different identifier and folder, settings.json instead
  of QSettings, and no migration;
- canvases ignore light themes on about 19 pages;
- iOS is missing from the release workflow, and both bundles are named Deepwater.app.

---

## (A) Charts

### Catalogue and chart

| Item | Qt | Cross | Status |
|---|---|---|---|
| Indicators | 92 defs (82 `def` + 10 `maDef`), src/charts/core/IndicatorsDefs.cpp:168 `builtins()` | 92 ids, src-tauri/src/services/charts/ind/defs.rs:250 (`builtins`, `builtins2` :877, `builtins3` :1256; `def_r` for fractals :1677). The id sets diff empty | ✅ |
| Pine built-ins / Pine strategies / Pine quant | src/charts/core/Pine*.cpp | js/pine.rs, pine_ind.rs, pine_strategy.rs, pine_quant.rs (rquickjs, tests ported) | ✅ (not run) |
| Custom JS indicators + custom/ files | core/CustomJs.cpp, data/CustomFiles.cpp | js/custom.rs, js/files.rs | ✅ |
| Chart types | 16, src/pages/charts/ChartPane.cpp:206-211 | 16 in the same order, src/pages/charts/charts/pane/ChartPane.ts:71-76 | ✅ |
| Drawing tools | 14 (cursor, trend, ray, extended, hline, hray, vline, channel, rect, fib, measure, long, short, text), src/pages/charts/Drawings.cpp:19-34 | same 14 + same SVGs, drawings/tools.ts:12-31 | ✅ |
| Drag a selected drawing (handle or body) | none (click-only: Drawings.cpp has no drag) | drawings/drawings.ts:7-9 "Beyond the C++" | ➕ (porter note confirmed) |
| Drawbar extras (alert on line, delete, clear all) | ChartsApp.cpp:645-659 | shell/Drawbar.tsx; `alertOnSelectedDrawing` ChartsAppImpl.ts:496, `clearDrawings` :506 | ✅ |
| Layouts 1/2v/2h/3/4/6/8/16 | ChartsApp.h:55 | ChartsAppImpl.ts:23 `LAYOUTS` | ✅ |
| Compare, log scale, sync symbol / crosshair | ChartsApp.cpp:1724 | ChartsAppImpl.ts:378, 463 | ✅ |
| Bar replay (+ replay paper account) | pane/ReplayBar.cpp, ChartsApp.h:84-87 | ChartsAppImpl.ts:514-544, ChartPane.ts (113 replay refs) | ✅ (visual not checked) |
| Volume profile (vpvr/svp), navigator, countdown | VolumeProfile.cpp, pane/Navigator.cpp, ChartPane.cpp:1550 | drawings/volumeProfile.ts, drawings/navigator.ts, pane/countdown.ts | ✅ |
| Chart style (Settings › Chart style) and the whole settings modal | ChartsApp.cpp:1481 `openSettings` | shell/modals.tsx:400, same 22 labels | ✅ |
| Footprint + its settings, Big Trades (+ visual/sound alert), depth heatmap, liquidation heatmap + calibrator, SMC levels | pages/charts/flow/*, charts/core/* | flow/*.ts + services/charts/flow/*.rs (liqcalibration.rs, liquiditylevels.rs, sessionlevels.rs) | ✅ |
| Depth-recording prune at launch | ApiServer.cpp:1188 | flow/session.rs:1247 | ✅ |
| Screenshot PNG / CSV export | save dialog, Format.cpp:83 `download` (QFileDialog in Downloads) | blob `<a download>`, format/format.ts:50 | ⚠️ no save dialog; may do nothing in WKWebView / iOS / Android webviews (no dialog or fs plugin in Cargo.toml). **Not verified: test on each platform** |
| Light/dark button of the tab, Deepwater theme | Style.cpp | style/style.ts:15-229 | ✅ (Charts follows the theme, unlike most pages, see B) |
| TradingView attribution | the Qt engine is its own renderer, nothing needed | lightweight-charts 5.2.1 with `attributionLogo: false` (pane/ChartPane.ts:326, SeasonalsTab.tsx:86). NOTICE.md:37-41 says the app must show the attribution and link on a page; it is nowhere in src/ or resources/help | ❌ licence obligation (porter note confirmed) |
| Phone layout of Charts | never in Qt (phone layout paused, Charts excluded) | ChartsPage.tsx:8-9, Topbar.tsx:7, BottomPanel.css:12 | ➕ (porter note confirmed) |

### Panels

| Item | Qt | Cross | Status |
|---|---|---|---|
| Side tabs Watchlist / Alerts / Calendar / News | panels/SidePanel.cpp:198-201 | side/SidePanel.tsx:192 | ✅ |
| Bottom tabs Strategy tester / Screener / Heatmap / Seasonals / Financials / Paper trading / Indicator editor | panels/BottomPanel.cpp:34-40 | bottom/tabs.ts (7 modules) | ✅ |
| Quant checks, rule builder | panels/bottom/QuantChecks.cpp, panels/RuleBuilder.cpp | bottom/tester/QuantChecks.tsx, ruleBuilder.tsx | ✅ |
| Paper orders filled while the page is hidden | MainWindow.cpp:166 `keepPaperOrdersWatched` builds Charts at launch when orders exist | bottom/paper/paperEngine.ts:12-17, 370-398: a module-level 5 s loop through /api/state while no Charts page is mounted (fills show as a system notification) | ⚠️ equivalent, but its notification goes through the same Web Notification path (see alerts) |

### Keys

| Item | Qt | Cross | Status |
|---|---|---|---|
| Esc (modal, then tool, then selection), Delete/Backspace on a selection, a letter or digit opens symbol search | ChartsApp.cpp:1760-1780 | ChartsAppImpl.ts:685-705, document listener ChartsPage.tsx:66 | ✅ (Cross also skips keys while typing in a field) |
| Up/Down in lists, Tab in the editor | ChartsApp.cpp:1161, Editor.cpp:85 | modals.tsx, EditorTab.tsx:180 | ✅ |

### Local API (127.0.0.1:3777)

| Item | Qt | Cross | Status |
|---|---|---|---|
| Routes: health, probe, resolve, search, spread, candles, quotes, calendar, earnings, dividends, news, financials, screener, scan, backtest, imports, import/bars, import/signal, indicators, state, events (SSE), alerts, alerts/log, alerts/check, alerts/:id, webhook-test, custom, custom/:file, shutdown (403), "/" JSON, /custom/ files | ApiServer.cpp:848-1167 | same set, services/charts.rs + charts/*/ `handle`; server in api/server.rs (body limits, Host/Origin gate, x-qt, SSE :716) | ✅ |
| Port 3777, then the next free one, env PORT | ApiServer.cpp:613 | api/server.rs:127-232 | ✅ |
| Mobile | Qt iOS serves it too (no Q_OS_IOS guard in ApiServer.cpp) | `#[cfg(desktop)]` only, api/mod.rs:42, 136 | ⚠️ none on iOS/Android (by design, AGENTS.md) |
| Running both apps at once | — | separate data folders, so both run an alert checker and the second takes port 3778: scripts on 3777 reach whichever started first | ⚠️ coexistence trap |

### Data providers and feeds

| Item | Qt | Cross | Status |
|---|---|---|---|
| Public sources: binance, binance-futures, binance-us, binance-vision, bybit, coinbase, kraken, yahoo, forexfactory, nasdaq-api | Providers.cpp (Registrar) | data/providers.rs:45-71 `d(...)`, same hosts | ✅ |
| Keyed feeds Alpaca, Polygon/Massive, OANDA via feeds.json | data/Feeds.cpp | data/feeds.rs:1-40, same file and shape | ✅. Neither app has a UI for the keys (hand-edited feeds.json), so they are out of reach on iOS/Android in practice |
| Live bars and WebSockets | LiveFeed.cpp, BinanceFeed.cpp, TradeStream/DepthStream | data/live.rs, flow/feed.rs, net/ws.rs | ✅ |
| News RSS (cointelegraph, decrypt, nasdaq-rss) | in Qt's side panel news | declared in Cross charts | ✅ |

### Alerts

| Item | Qt | Cross | Status |
|---|---|---|---|
| Checker in the core, every 15 s, alerts.json / alert-log.json / alerts.lock / alerts-checker.lock | Alerts.cpp, ApiServer.cpp:1172 | api/alerts.rs:1-21, 1046 (fs4 OS lock instead of QLockFile; same file names) | ✅ |
| Webhooks Discord / Slack / Telegram / generic | Alerts.cpp:27-41, 418-458 | api/alerts.rs (same sources) | ✅ |
| Toast + beep | ChartsApp.cpp:1905-1913 (QApplication::beep) | ChartsAppImpl.ts:612-635 (WebAudio 880 Hz) | ⚠️ different sound; the WebAudio context may stay suspended without a user gesture (WKWebView autoplay). Not verified |
| System notification | macOS only, osascript `display notification`, ChartsApp.cpp:1915-1920; nothing on Windows or iOS | Web Notification API, ChartsAppImpl.ts:637-650: none in WKWebView (macOS, iOS) or Android; works maybe in WebView2 and WebKitGTK. No tauri-plugin-notification (Cargo.toml, capabilities/default.json) | ❌ regression on macOS (porter note confirmed); not built for iOS/Android |
| Alerts while on another page | ChartsApp kept alive once built: toast, beep and macOS notification from any page | listener `charts-api-alert` only while the Charts page is mounted (ChartsAppImpl.ts:124; App.tsx mounts only the current page) | ❌ off the Charts page an alert fires silently (webhook and log only) |

---

## (B) App-level

### Window and shell

| Item | Qt | Cross | Status |
|---|---|---|---|
| Tabs / pages list | src/app/Pages.cpp | src/app/nav.ts (same 10 tabs, 30 pages) | ✅ |
| Header: logo, tabs, Fit list, clock (+UTC), update arrow, ?, gear, compact ☰ | src/app/Header.cpp | src/app/Header.tsx | ✅ |
| Nav drawer | src/app/NavDrawer.cpp | src/app/Drawer.tsx | ✅ (simpler: no drag-vs-tap logic) |
| Page lifetime | QStackedWidget keeps every visited page alive (MainWindow.cpp:155) | `<Page key={id}>` mounts only the current page (src/app/App.tsx:43-46): every visit rebuilds it, reloads its data and resets its view | ⚠️ large behavioural difference |
| Page preload (8 slow pages built hidden, background HTTP lane) | MainWindow.cpp:118-153, DW_NO_PRELOAD | `Request::background` exists (net/http.rs:40, 82) but nothing uses it, and there is no preloader | ❌ |
| Rebuild on language/theme change | MainWindow.cpp:58-59, 227 | language is React state, theme is CSS variables plus sheet rewrite (appearance.ts) | ⚠️ see themes |
| Minimum size 640×480, first size 1600×1042 | MainWindow.cpp:40, main.cpp:108 | tauri.conf.json minWidth/minHeight, width/height | ✅ (Qt clamps to the screen; Cross doesn't) |
| Window geometry saved | no (only ui.page) | no (only ui.page) | ✅ |
| Single instance | no | no | ✅ |
| Crash / logging | stderr only, no handler | stderr + `ui_log` for webview errors (main.tsx:9-18, services/mod.rs `ui_log`) | ✅ (Cross has more) |

### Keys and menus

| Item | Qt | Cross | Status |
|---|---|---|---|
| Cmd+, Options | MainWindow.cpp:61-65 | appearance.ts:271-290 | ✅ |
| Cmd+= / Cmd+- / Cmd+0 zoom (applies at restart) | MainWindow.cpp:69-83, Zoom.cpp | appearance.ts:60-80, 271-290, services/appearance.rs | ✅ desktop. Android uses CSS zoom; iOS has no keys, as in Qt |
| F1 / Cmd+? help | MainWindow.cpp:86-90 | app/help/HelpHost.tsx:25 | ✅ |
| Cmd+1..9, Cmd+0 main tabs; Cmd+[ / Cmd+] sub-tabs | MainWindow.cpp:93-103 | nothing (no match in src/) | ❌ |
| macOS menu bar: Deepwater › Settings…, View › Zoom in/out/Actual size, Help › documentation | MainWindow.cpp:67, 71, 91 | no `.menu(...)` in lib.rs: only Tauri's default macOS menu (app/Edit/Window) | ❌ (porter note confirmed) |

### Options, themes, help, updates

| Item | Qt | Cross | Status |
|---|---|---|---|
| Options dialog: language, zoom + RESTART NOW, 10 themes | src/app/OptionsDialog.cpp | src/app/Options.tsx, themes.ts (same 10 ids, same strings) | ✅ |
| Themes reach every page | pages rebuilt and painted through theme::map | CSS literals rewritten; canvases and inline colours are not (appearance.ts:4-13). About 19 canvas pages never call themeColor or listen to the theme: risk-calculator, track-record, macro, rates, market-hours, session-recap, fundamental-heatmap, liquidity, markets-watch, seasonality, technical-heatmap, bank-research, calendar, news-feed, squawk, bank-positioning, cot, retail-sentiment, risk-sentiment (e.g. market-hours/ClockPanel.ts:118, 205, 297 hard-code "#fcd700", "#3a3528", "#050400") | ❌ in light themes (Glacier, Dune, Sakura) these canvases stay dark-Deepwater (porter note confirmed; per-page check by grep, not visual) |
| Help window (chapters en/fr, search, panes) | src/app/HelpWindow.cpp | services/help.rs (Qt's resources/help embedded), app/help/* | ✅ |
| Updater + dialog + ntfy WebSocket | src/app/Updater.cpp, UpdateDialog.cpp, tags v*, Qt topic | services/updater.rs, app/update/*: own channel (cross-v* tags, DeepwaterCross-* assets, own topic); installs on macOS, Windows and AppImage; release page on iOS/Android | ⚠️ separate channel, deliberate |
| Release builds | release.yml: macOS, Windows, iOS .ipa | cross-release.yml: macOS, Windows, Linux, Android. iOS not built (lines 17-19: signing secrets needed) | ❌ iOS (porter note confirmed) |
| Bundle name | Deepwater.app, com.deepwater-terminal.Deepwater (CMakeLists.txt:128-129) | productName "Deepwater" gives Deepwater.app, id com.deepwater-terminal.cross (tauri.conf.json:3-5) | ⚠️ both cannot sit in /Applications; the Cross updater refuses to overwrite the Qt app (updater.rs:16-18). Windows installer folder clash not checked |
| Version | 0.3.0 | 0.1.0 (tauri.conf.json, Cargo.toml) | ⚠️ |

### Command line and hooks

| Item | Qt | Cross | Status |
|---|---|---|---|
| `--page` | main.cpp:99 | `?page=` URL parameter (App.tsx:22), only through DW_QUERY in debug builds (lib.rs) | ⚠️ |
| `--size WxH` | main.cpp:100 | env DW_WINDOW_SIZE (lib.rs:21-31) | ⚠️ |
| `--screenshot` / `--delay`, `--quit-after`, `--goto` / `--goto-at` | main.cpp:133-168 | none | ❌ (dev) |
| `--lang`, `--theme` (saved) | main.cpp:94-95 | `?opt-theme=` preview only (not saved); no `--lang` | ❌ / ⚠️ |
| `--options`, `--help-page`, `--help-search`, `--updates` | main.cpp:112-132 | `?opt-open=1`, `?hlp-open` / `hlp-search` / `hlp-pane`; nothing for updates | ⚠️ / ❌ |
| `--layout-audit`, `--perf-audit` (app/LayoutAudit.cpp, PerfAudit.cpp) | main.cpp:156-167 | none | ❌ (dev tools the user relies on for screenshots and fps) |
| `--complete-ml-references` | main.cpp:83 | no flag; Cross does the same pass automatically (services/ml.rs:118) | ⚠️ |
| `--mcp-stdio` (Claude Code / Desktop) | main.cpp:64, ai/McpBridge | main.rs:5-10, integrations/bridge.rs; MCP server integrations/mcp.rs started at launch when ai.mcp.external is on (integrations.rs:27-31) | ✅ desktop |
| DW_* hooks | about 190 env vars | the rules turn page hooks into URL parameters (AGENTS.md); env vars kept: DW_PROFILE, DW_CACHE_DIR, DW_NET_LOG, DW_CHARTS_API, DW_UPDATE_*, DW_QUERY, DW_WINDOW_SIZE and some page ones. Missing at app level: DW_NO_PRELOAD (no preload), DW_TOUCH_SIM, DW_NOW, DW_TZ | ⚠️ |

### Startup services

| Item | Qt | Cross | Status |
|---|---|---|---|
| Account bridge sync at launch | main.cpp:97 | services/account.rs:54 `bridge::init` (desktop) | ✅ |
| Agents' forward tests resume | main.cpp:98 | ai_ml_tools/evaluation.rs:1420-1423 | ✅ |
| Charts alerts checker + API server 1.5 s after launch | ApiServer.cpp:1184 | charts/api/mod.rs:125-147 | ✅ |
| src/fresh RefreshScheduler / ReleaseWatcher | not in the current Qt tree (`src/fresh` absent, no symbol: it belonged to the deleted Mark I app) | none | n/a |

### Data, settings and state compatibility

| Item | Qt | Cross | Status |
|---|---|---|---|
| Data folder | QStandardPaths AppDataLocation with org "deepwater-terminal", app "Deepwater" (main.cpp:60-62, core/Paths.cpp:16): on macOS ~/Library/Application Support/deepwater-terminal/Deepwater | Tauri app_data_dir for com.deepwater-terminal.cross (lib.rs:20, core/paths.rs): ~/Library/Application Support/com.deepwater-terminal.cross | ❌ different folders, no import or migration anywhere (no match for migrat/QSettings/the Qt path in src-tauri) |
| Settings | QSettings native: plist com.deepwater-terminal.Deepwater on macOS, registry on Windows (core/Settings.cpp:7) | <data>/settings.json with dotted keys (core/settings.rs) | ❌ the user's settings and API keys are not carried over |
| File formats (charts/state.json, alerts.json, feeds.json, custom/, journals) | — | same names and JSON shapes, by rule (AGENTS.md "Durable files") | ✅ shapes; ⚠️ only after copying the files by hand into the new folder (not tested) |
| Lock protocols if both apps ever share a folder | QLockFile (pid file) | fs4 flock on the same file names | ⚠️ mutually blind; harmless only because the folders differ |

### Translations

French: 2,440 literal `t / tn / tc` calls in Cross src/ checked against fr.json + fr-cross.json, 10 missing. Most of
those are the word "OK" or plural forms; the others:
- `global: "%1 today"`;
- `ai: "%n call(s) since launch"`;
- two strings of bank-positioning;
- one of technical-heatmap (SignalFile.tsx).

Texts made in Rust are translated when shown through templates (charts format/format.ts:63-80): coverage there was not
measured. ✅ almost complete.

---

## Per platform

**Cross desktop (macOS, Windows, Linux).**
- Charts and its core are at parity.
- Missing or different:
  - system alert notifications on macOS (Qt had them; Cross has none in WKWebView);
  - PNG/CSV downloads not proven;
  - no macOS menu;
  - no Cmd+number tab keys;
  - no preload or keep-alive;
  - Qt data not imported;
  - dev flags missing.
- Windows and Linux may gain alert notifications through WebView2 / WebKitGTK (untested).
- Linux is new compared with Qt.

**Cross iOS.**
- Charts has a phone layout (new compared with Qt).
- Missing:
  - no local API (Qt iOS had one);
  - no notifications;
  - downloads probably dead in WKWebView;
  - feeds.json can't be edited, so no keyed feeds;
  - no release build in CI (Qt ships an .ipa);
  - the data folder sits in the app's sandbox, so it can't be copied from Qt iOS.

**Cross Android.**
- New platform: APK release and updater.
- Same as iOS: no local API, no notifications (Android WebView has no Notification API), downloads uncertain, CSS zoom.

---

## Gaps ranked (importance · size)

1. **No way to bring a Qt user's data and settings into Cross.**
   - Different data folder.
   - settings.json instead of QSettings, so API keys and watchlists are lost.
   - No migration or import.
   - Large for parity: the user loses journals, alerts, charts state, ML runs and keys.
   - Medium to build a one-time importer: copy <Qt data> and translate QSettings keys to settings.json (plist/registry
     reader on desktop).
2. **Only the current page is mounted.** This means no page preload (MainWindow.cpp:118-153) and every visit rebuilds
   the page and refetches. Off-page Charts alerts give no toast, sound or notification. Large (a keep-alive page host
   plus the preload list; memory cost as in Qt, about 100 MB).
3. **Alert and paper-fill system notifications.**
   - The Web Notification API is absent on macOS, iOS and Android.
   - Qt notified on macOS.
   - Fix: tauri-plugin-notification called from the Rust alerts checker, so it also works off-page.
   - Medium.
4. **Canvas pages ignore Options themes (about 19 pages).** Light themes show dark canvases. Medium to large: themeColor
   at every paint, plus a repaint on `dw-theme-changed`.
5. **TradingView attribution missing** (licence, NOTICE.md:37-41). Small: a line and link in Help › Charts or an About
   page, or `attributionLogo: true`.
6. **PNG/CSV export** through a blob link, with no save dialog. Small to medium: tauri-plugin-dialog + fs, or a Rust
   save command. Verify on each webview first.
7. **iOS missing from cross-release.yml** (signing secrets). Medium.
8. **macOS menu** (Settings…, View zoom, Help) and **Cmd+1..9/0, Cmd+[ / ]** tab keys. Small.
9. **Dev and test flags.**
   - Missing: `--screenshot`, `--layout-audit`, `--perf-audit`, `--lang`, `--theme`, `--updates`, `--goto`,
     `--quit-after`.
   - `--page` / `--size` only through DW_QUERY / DW_WINDOW_SIZE.
   - Medium; they matter for the user's screenshot and fps checks.
10. **Coexistence with the Qt app.**
    - Same "Deepwater.app" name.
    - API port 3777 race.
    - Two alert checkers on two folders.
    - Small (rename the bundle, e.g. "Deepwater Cross"); decide which app owns 3777.
11. Small items:
    - beep through WebAudio may be muted before a user gesture;
    - feeds.json keys have no UI (out of reach on mobile; same as Qt);
    - version 0.1.0 vs 0.3.0;
    - DW_TOUCH_SIM / DW_NOW / DW_TZ hooks missing;
    - 10 French strings.

## What I could not establish (read-only, nothing launched)

- Whether blob downloads work in Tauri 2's WKWebView, WebView2, WebKitGTK and Android (depends on wry's download
  handler defaults).
- Whether WebView2 / WebKitGTK actually show Web Notifications from a tauri:// origin.
- Whether WebAudio plays without a user gesture.
- Visual and pixel parity of Charts panes, legends, replay bar, footprint, heatmaps; performance and fps.
- Numerical parity beyond the ported unit tests (indicators are said to equal the JS to 1e-9; tests were not run).
- Whether the Windows NSIS install folder or uninstaller clash with the Qt installer.
- Whether a Qt data folder copied by hand into the Cross folder loads cleanly (SQLite schemas, state.json versions).
- Whether rebuilding the Charts page on each visit restores the visible range and scroll the way Qt keeps them.
- Translation of texts made in Rust at runtime (only the TS literals were counted).
