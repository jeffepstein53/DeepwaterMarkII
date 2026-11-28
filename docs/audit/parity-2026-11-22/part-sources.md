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
