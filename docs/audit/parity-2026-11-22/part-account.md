# Account pages — Qt vs Cross (read-only audit, 2026-11-22)

Paths: Qt = <deepwater>/src/…; Cross = cross-wt/cross/… (C = cross-wt/cross). Qt services: src/account/{Journal,Importers,BridgeSync,Stats,Contracts}.cpp. Cross services: C/src-tauri/src/services/account.rs + account/{journal,importers,bridge,stats,contracts}.rs, riskcalc.rs (+ riskcalc/contracts.rs = re-export of account::contracts, not a duplicate table).
No network source is declared by either page (journal = local file, statements = user files, prices via the quotes hub). Track Record does not use src/broker (MetaCopier); the live bridge is a watched folder.

Mechanical check: of the 277 `translate("account", …)` strings in the Qt Track Record files + src/account, 268 exist verbatim in Cross; the 9 missing are 4 native file/folder dialog captions (no native dialog in Cross) and the 5 per-axis score explanations of Stats.cpp:97-102 (also unused by the Qt page itself; the score tooltip that is shown is ported verbatim, Dashboard.tsx:331). Risk Calculator: 49/49 strings present.

## Track Record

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

## Risk Calculator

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

## Gaps ranked

1. **Other themes not applied to canvases** (both pages; every painted panel keeps Deepwater colours, light themes show dark panels) — medium (route every canvas colour through themeColor(), repaint on dw-theme-changed; also the ÷3 glow on light themes). Note: no file under src/pages/{account,positioning,economy} calls themeColor(), so this likely hits the other auditors' pages too.
2. **Page state lost on navigation** (Track Record filters/year/sort/search/%/scroll; Risk Calculator typed levels) because App.tsx mounts one page at a time — medium (keep-alive of visited pages or persist the state in a store); cross-cutting.
3. **No native file / folder dialogs**: bridge folder must be typed or picked among candidates; bridge sources always saved to Documents/Deepwater bridge; statement picker forgets the last folder — small/medium (tauri-plugin-dialog would restore Qt behaviour; plugin choice is a project decision).
4. **Trade form widgets**: instrument datalist instead of a contains-match combo (iOS datalist support is weak), native datetime-local instead of the Qt date edit — small.
5. **Test hooks**: DW_CLICK / DW_HOVER / DW_GRAB_MODAL missing; DW_RC_* read from env instead of URL params — small.
6. Cosmetic: toolbar delayed focus ring, smooth wheel scroll — small.

## Could not establish
- Whether `<input type=file>` opens a chooser on Android (Tauri's WebChromeClient) and whether the HTML statement / CSV picker works in the iOS build; not run.
- Visual pixel equality (fonts, sizes, animations) — code reads alike, nothing launched.
- The quotes hub port (prices and conversion pairs the Risk Calculator and the trade-form estimate rely on): same calls, but its sources/pacing belong to the quotes audit.
- Whether the bridge status line in the open import dialog refreshes when a sync happens (Cross reloads on `account-changed`, which `notify_changed()` emits after a read; folder errors only after a command).
