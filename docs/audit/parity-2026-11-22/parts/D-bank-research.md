# News › Bank Research: Qt vs Cross

Qt reference: `src/pages/news/bank-research/{BankResearchPage,Columns,GlobeView,PdfPanel,Look}`, `src/banks/{Research,Registry,Pdf.h,Pdf.mm}`, `src/platform/NonApple.cpp`.
Cross: `cross/src/pages/news/bank-research/*` (paths below are relative to `cross/`), `src-tauri/src/services/research.rs` + `research/{notes,registry}.rs`, `services/registry.rs` (`globe_land_dots`).
`src/banks/Forecasts.h` is included by Columns.cpp but nothing in the page uses it, so it is out of scope here (it belongs to Positioning).

Legend: ✅ same · ⚠️ different (how) · ❌ missing

## Page frame, strip, layout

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

## Left column (RESEARCH / NEWS / DATA / FILINGS)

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

## Centre: globe

| Item | Qt | Cross | Verdict |
|---|---|---|---|
| Dot-matrix land (Natural Earth PBM, 1.1° grid), graticule, perspective camera 3 radii away, 36° tilt, radius 0.30·min side capped at 330 | GlobeView.cpp:63-105 | BankGlobe.tsx:15-18, 290-294; services/registry.rs:413-438 (same grid in Rust) | ✅ |
| Beacons with ticker chips, label priority (jpm, td, gs…), skipped when they overlap; arcs jpm-hsbc, wfc-mufg, db-mufg, ing-nmr, bac-san; radar sweep; rings; starfield with fixed seed 20261114; hint "SELECT A BEACON OR A BANK TO OPEN ITS FILE" | GlobeView.cpp:45-57, 173-…, 380-404 | BankGlobe.tsx:28-30, 96-160, 228-262 | ✅ |
| 15 fps (66 ms), spin 14°/s, sweep 23°/s; stops while hidden or while the PDF is open | GlobeView.cpp:58, 149-170 | BankGlobe.tsx:16, 270-305 (also stops when scrolled out of view or the window is hidden) | ✅ |
| Hover: pointer cursor, highlighted chip, tooltip "legal name · city"; a click selects the bank | GlobeView.cpp:208-224 | BankGlobe.tsx:309-324 (tooltip with a mouse only) | ✅ |
| Theme roles (ocean, land border, accent) | GlobeView.cpp:236-255, 341-344 | hard-coded Deepwater RGB (BankGlobe.tsx:18-25, 113) | ❌ the globe ignores the theme |
| Device pixel ratio | `devicePixelRatioF()` | `min(2, devicePixelRatio)` (BankGlobe.tsx:289) | ⚠️ capped at 2× |

## Centre: PDF reader (the known gap "Bank Research PDF pages")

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

## Right column: registry

| Item | Qt | Cross | Verdict |
|---|---|---|---|
| Header "BANK REGISTRY — SYSTEMIC / INSTITUTIONS", blinking dot and cursor | Columns.cpp:642-651 | RegistryColumn.tsx:36-42 | ✅ |
| 21 rows: index, logo, name (elided), total assets ("$5.09T"), "• TICKER" chip or "—"; selected bar; hover | Columns.cpp:653-688 | RegistryColumn.tsx:44-59 | ✅ |
| Row height 35, ≥ 28 when short (then it scrolls), ≤ 46 above 1100 px; fixed 35 and no inner scroll on a phone | Columns.cpp:610-631 | RegistryColumn.tsx:22 | ✅ (native scroll, not the animated wheel) |
| Tooltip: legal name · city, "Total assets %1 %2 bn · balance sheet %3 / %4 filed %5 · SEC EDGAR XBRL" (English numbers, dates in the interface language) or "loading…", FSB note · NYSE ticker | Columns.cpp:699-716 | RegistryColumn.tsx:23-33, 61-64 (no tooltip on a phone) | ✅ |
| Click = select the bank | Columns.cpp:694-697 | RegistryColumn.tsx:50 | ✅ |

## Services and sources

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

## Gaps, most important first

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

## What I could not establish (needs the running app or a device)

- Whether pdf.js really renders the ING PDFs correctly in WKWebView (macOS, iOS), WebView2 and Android WebView: bundled fonts, wasm decoders, the worker loading from the app's asset protocol.
- Whether `window.print()` opens a print dialog in Tauri on macOS, and whether it does anything on iOS and Android.
- Where `research_save_pdf` writes on iOS and Android (`download_dir` in the sandbox), and whether the folder exists.
- Whether `open_path` on a cache file works on Android and iOS.
- The real CPU cost of the canvas globe at 15 fps compared with Qt, and the memory of pdf.js canvases on phones.
- Visual parity (fonts, spacing, the 3 px row shift, the blinking phase); only the code was compared.
