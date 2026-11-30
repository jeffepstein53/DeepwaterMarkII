# Deepwater documentation

Deepwater is a Tauri 2 app (code in [`../tauri/`](../tauri/)). Start with the first three files.

## Current documents

| File | What it is |
|---|---|
| [`ARCHITECTURE.md`](ARCHITECTURE.md) | How the app is built: processes, crates, RPC registry, events, data folder, rules and traps |
| [`STATUS.md`](STATUS.md) | What works on which platform, what CI verifies, what is not verified yet |
| [`../tauri/DEVELOPING.md`](../tauri/DEVELOPING.md) | Developer guide: build, run, dev flags, tests, screenshots, audits, i18n, icons, iOS, Android, release |
| [`charts/api.md`](charts/api.md) | The Charts tab's local HTTP API on `127.0.0.1:3777` (Quant Terminal's routes) |
| [`charts/custom-indicators.md`](charts/custom-indicators.md) | The format of a custom JavaScript indicator |
| [`charts/indicator-template.js`](charts/indicator-template.js), [`charts/alert-example.js`](charts/alert-example.js) | Starting files for custom indicators. The app compiles both in (Charts › Indicator editor): keep their paths |
| [`charts/NOTICE.md`](charts/NOTICE.md) | Origin and licences of the Charts tab. Shipped inside the app bundle |
| [`charts/pine/`](charts/pine/) | Pine Script definitions of built-in indicators. The `dw-charts` tests read them |
| [`../plugin/README.md`](../plugin/README.md) | The Claude plug-in (Windows) |
| [`../tauri/ui/api/README.md`](../tauri/ui/api/README.md) | Where the typed RPC wrappers live |

The user documentation is inside the app (header **?**, F1). Its chapters are Markdown files in
`../tauri/public/help/<en|fr>/`.

## Page specifications

`reference/<Tab>/<sub>.md` (Global, News, Economy, Positioning, Market, Account) are the specifications written frame by
frame from the reference videos (`Reference/`, kept on the author's machine only). They still describe each page's
behaviour, layout and texts, and the Tauri pages follow them. `_shared-notes*.md` hold what several pages of a tab
share.

## Historical records (Qt era)

These files record how the Qt 6 / C++ app was built, audited and fixed before the port to Tauri. Their file paths
name C++ code (`src/…`, `tests/…`, `CMakeLists.txt`, `resources/…`) that no longer exists in the tree. That code is in
the git history, in any commit before the one that removed the Qt tree. Read them for the reasons behind a behaviour,
not as a description of the current code. They are not updated.

| File | What it records |
|---|---|
| [`AGENT_BRIEF.md`](AGENT_BRIEF.md) | Brief given to the agents that built the Qt pages |
| [`AUDIT_BRIEF.md`](AUDIT_BRIEF.md) | Brief of the audit against the reference videos, 0.5 s by 0.5 s |
| [`audit/`](audit/) | That audit, one file per page (findings, frames, fixes); `audit/parity-2026-11-22/` compares the platforms of the Qt app |
| [`AUDIT-2026-11-16.md`](AUDIT-2026-11-16.md) | Bug audit of the Qt code |
| [`AUDIT-2026-11-18-FIX-PROMPT.md`](AUDIT-2026-11-18-FIX-PROMPT.md) | The fix list of the 2026-11-18 audit, written as a prompt |
| [`PERF-AUDIT-2026-11-17.md`](PERF-AUDIT-2026-11-17.md) | Performance audit of the Qt app |
| [`I18N_BRIEF.md`](I18N_BRIEF.md) | English / French interface brief |
| [`RESPONSIVE_BRIEF.md`](RESPONSIVE_BRIEF.md) | Window sizes from 1024x600 to ultrawide |
| [`THEME_BRIEF.md`](THEME_BRIEF.md) | The ten themes of `../preview.html` |
| [`charts/PORT.md`](charts/PORT.md) | Port of Quant Terminal to C++ (the user's decisions for the Charts tab) |
| [`charts/AUDIT.md`](charts/AUDIT.md) | Bug audit of the C++ Charts tab |
| [`charts/ORDERFLOW-PLAN.md`](charts/ORDERFLOW-PLAN.md) | Plan of the order-flow additions to Charts (in French) |
| `charts/shots/` | Screenshots taken during the Charts port |

The briefs' rules that still hold (real data only, sources declared with their terms, no hidden timers, the reference
size 1600x1042) are restated for the Tauri code in [`ARCHITECTURE.md`](ARCHITECTURE.md). `charts/pine/README.md` also
dates from the Qt app: its test is now `../tauri/src-tauri/crates/dw-charts/tests/pine.rs`.
