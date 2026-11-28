# Positioning: Qt vs Cross (Retail Sentiment, COT, Bank Positioning, Risk Sentiment)

Paths: Qt = <deepwater>/src/…; Cross = cross-wt/cross/… (src/pages/positioning/…, src-tauri/src/services/…).
Method: Qt pages and their services read in full (Retail.cpp, Cot.cpp, RiskIndex.cpp, Forecasts.cpp, CotPage.cpp, RetailSentimentPage.cpp, BankPositioningPage.cpp, plus the relevant parts of RetailModal, CotPanels, ForecastOverlay, RiskSentimentPage, PosKit). Their Cross counterparts were read the same way. Pixel-level painting was not compared line by line.

## Cross-cutting (all four pages)

| Item | Qt | Cross | Status |
|---|---|---|---|
| Page lifetime | MainWindow.cpp:143-160: a visited page stays alive in the QStackedWidget (scroll, filter text, open modal/overlay, toggles kept across tab switches) | src/app/App.tsx:38-44: `<Page key={id}>`, only the current page is mounted | ⚠️ leaving a tab loses scroll position, the Retail filter text, an open Retail modal or FX overlay, the COT EN/FR and Unweighted/Futures choices, and Bank Positioning's DESK / ALL CALLS view. Data still comes back from the services' memory caches |
| Themes (11) | every colour goes through theme::map (PosKit.h:21-43, all paints) | src/app/appearance.ts:5-13: only *stylesheet* literals are rewritten; inline styles, SVG fill and canvases need themeColor(). No positioning file calls it (grep themeColor in pages/positioning → 0; 41 literal canvas fillStyle/strokeStyle) | ❌ with a non-Deepwater theme: COT (almost all canvas), Risk Sentiment (all canvas), the Retail modal canvases, KPI value colours (inline) and the Bank Positioning SVG icons and texture stay in Deepwater colours |
| Translation | QCoreApplication::translate("positioning"/"banks", …) | t("positioning"/"banks", …) with the same English strings; spot-checked against src/i18n/fr.json: every positioning string found, including the long Bank notes | ✅ |
| Page registration / service init | DW_PAGE ×4 | registry.tsx:56-63; services/mod.rs:56,66-68; lib.rs:104-124 | ✅ |
| Platform split | no Q_OS_ / mobile #ifdef in src/pages/positioning, src/positioning, banks/Forecasts | no cfg gating in retail/cot/forecasts/risk | ✅ same on every platform (nothing is desktop-only here) |
| Test hooks | DW_* env | Rust env (Retail) or URL params (Bank, Risk) | ⚠️ see each page; COT has none |

## Retail Sentiment

| Item | Qt | Cross | Status |
|---|---|---|---|
| Source declaration myfxbook (Account, 2000 ms, terms, pages) | positioning/Retail.cpp:21-26 | services/retail.rs:121-132 | ✅ identical |
| Login (GET email+password, percent-encoded, no cache, priority), error messages | Retail.cpp:130-154 | retail.rs:262-294 | ✅ |
| Logout (session cleared, logout.json fire-and-forget) | Retail.cpp:156-166 | retail.rs:296-309 | ✅ |
| Outlook request: at most once per 30 min, myfxbookLastRequest (ISO or epoch s/ms), 60 s check timer only while active | Retail.cpp:97-128,168-196 | retail.rs:142-149,207-245,311-349 | ✅ |
| Session expiry: a "session" message clears the session → Expired | Retail.cpp:188,202-206 | retail.rs:329-332 (model::parse) | ✅ |
| Recordings outlook-YYYY-MM.jsonl, 60 days in memory, read off the main thread, merged with answers that came in meanwhile | Retail.cpp:226-275 | retail.rs:152-175,351-369 | ✅ |
| 24H Δ (nearest recording within ±3 h, rounded long %) + tooltip text | RetailSentimentPage.cpp:719-725, Retail.cpp:303-317 | retail.rs:436-451 (computed in Rust); RetailSentimentPage.tsx:406-409 | ✅ |
| Fixture hook DW_MYFXBOOK_FIXTURE / DW_MYFXBOOK_STATE (test profile only) | Retail.cpp:89-90,277-301 | retail.rs:133-136,177-199 | ✅ |
| Title bar (users icon, pulsing dot, block cursor) + connection badge (4 states, click = log out / show login) | RetailSentimentPage.cpp:47-68,409-412,448-452,623-632 | PosKit.tsx:22-34; RetailSentimentPage.tsx:215-222,383-386,440-449 | ✅ (pulse and cursor are CSS animations, not the 15 fps ticker) |
| 6 KPI cards (crowded long/short ≥65 %, most crowded, tracked positions, crowd lean bar), 6/3/2 columns, tooltips | RetailSentimentPage.cpp:71-152,688-704 | RetailSentimentPage.tsx:49-127 | ✅ |
| Filter box, categories All/FX/Commodities/Crypto, sort Majors/Extreme/Active/A-Z (NaN last), Custom list menu + "custom only" | :414-447,663-686,706-748 | :396-436,235-259,487-497,582-597 | ✅ |
| Settings positioning.retail.category / sort / custom / customOnly | :440-444,665-683 | :351-354,464-465,589-593 | ✅ (the JSON settings file; see "could not establish" on migration) |
| Table: groups FX/Commodities/Crypto/Indices/Other with counts; columns SYMBOL, bar, LONG, SHORT, 24H Δ, POSITIONS, STATUS; responsive column rules | :178-331 | :28-46,130-212 | ✅ |
| Row hover + click opens the modal | :255-263 | :194; RetailSentiment.css:137 | ✅ |
| Login card: normal 500×300 / flat compact / phone; password cleared after use; Enter submits; focus only when the card appears; CLOSE only when data exist | :334-403,453-458,484-528,613-621 | :262-312,469-485 | ✅ |
| Footer: time, NO DATA / DELAYED / TEST FIXTURE badges with tooltips; "%n snapshot(s)…" note while the history is shorter than 20 h | :641-659 | :450-462 | ✅ |
| 30 s clock refresh while shown; active owner on show/hide | :461-463,610-611 | :345-365 | ✅ |
| Phone mode (<760 px or <420 px tall): one scrolling page, badge moved into the page, finger-sized controls | :530-608 | :500-561 | ✅ |
| Modal: header (symbol, full name, status badge, ×), Esc / click outside closes | RetailModal.cpp:459-519 | RetailModal.tsx:402-408,525-533 | ✅ |
| Modal chart: 6 ranges 5D…1Y (Yahoo 1h/1d), FX daily open = previous close, visible count, 0.5 s skeleton, late answers dropped, crosshair + OHLC legend, local clock UTC±h | RetailModal.cpp:101-144,466-472,558-596; CandleChart.cpp | retail.rs:498-545; RetailModal.tsx:263-314,416-440; CandleChart.tsx | ✅ |
| Modal live quote (quote hub, this symbol only, stops when hidden) | RetailModal.cpp:474-478,510-529 | retail.rs:575-588; RetailModal.tsx:380-386 | ✅ |
| Modal panels: chips (avg entries, last), 3D pie, 13 statistics with "computed by Deepwater" tooltip, history / volume / position / CFTC open interest (26 weeks), narrative, footnote | RetailModal.cpp:200-455,531-542 | RetailModal.tsx:40-200,320-346,482-561; retail.rs:595-621 | ✅ |
| Test hooks DW_RETAIL_OPEN, DW_RETAIL_LOGIN | RetailSentimentPage.cpp:465-470 | retail.rs:623-634; RetailSentimentPage.tsx:355-360 | ✅ |
| Test hooks DW_RETAIL_HOVER (list or modal chart), DW_RETAIL_SCROLL (modal) | RetailSentimentPage.cpp:467-481; RetailModal.cpp:598-603 | none | ❌ (screenshot hooks only) |

## COT

| Item | Qt | Cross | Status |
|---|---|---|---|
| Source cftc (Keyless, 1000 ms, terms, pages) | positioning/Cot.cpp:14-19 | services/cot.rs:26-39 | ✅ |
| Datasets 6dca-aqww + gpe5-46if / 72hh-3qpy, field lists, $select incl. :created_at, window starts on the 1st of the month 62 months back, $limit 2000 | Cot.cpp:26-121 | cot/model.rs:431-499; test cot.rs:170-178 | ✅ |
| Cache: HTTP TTL 6 h, 45 s timeout; memory 6 h, only complete histories kept; merged waiters; partial → warning | Cot.cpp:211-290 | cot.rs:71-131 | ✅ |
| Deep history (since 1986, 24 h, 120 s, limit 5000) for Data imports | Cot.cpp:99-109,209 | cot.rs:62-64 | ✅ |
| Catalogue: 23 markets (codes, futures tickers, flags, report type) | Cot.cpp:151-179 | cot/model.rs:163-187 | ✅ |
| marketForSymbol (XAU/XAG/BTC/WTI, USD pairs only) | Cot.cpp:189-201 | model.rs:209; test cot.rs:209-214 | ✅ |
| Header "COT Advanced" + subtitle + CURRENCIES/COMMODITIES/INDICES | CotPage.cpp:30-70 | CotPage.tsx:107-140 | ✅ |
| Market buttons with flags; range 6M/1Y/2Y/3Y (26/52/104/156 weeks) | CotPage.cpp:73-143,266-268,349 | CotPage.tsx:143-196,25 | ✅ |
| Settings positioning.cot.class/market/range/category; fallback USD/fx | CotPage.cpp:276-286,290-292,364,378 | CotPage.tsx:222-242,271-281,311,330 | ✅ |
| Layout: 3 summary panels + 2 advanced columns ≥1320 px; one column below; phone <520 px; ×1.35 growth above 1600 px | CotPage.cpp:175-243 | CotPage.tsx:41-104 | ✅ |
| Price panel: unweighted index (geometric mean of 7 USD legs, FX open = previous close, session day, 100 = first day) or continuous future; Unweighted/Futures toggle (not saved); decimals rule; note | CotPage.cpp:419-493; CotPanels.cpp:78 | services/cot/price.rs; CotPage.tsx:255-269; CotPanels.tsx:205-253 | ✅ |
| Split panel (category selector, hover tooltip box), donut, 3 net charts, 2 report tables (phone two-line rows), 2 sector panels, 2 stats panels | CotPanels.cpp (whole) | CotPanels.tsx:308-640 | ✅ (the read was not checked pixel by pixel) |
| Automated read EN/FR (rule-based), starts in the interface language, toggle not saved, grows with its text | CotPanels.cpp:631; CotPage.cpp:281 | cot.ts:185-275; CotPanels.tsx:640; CotPage.tsx:217,341 | ✅ |
| Panel header tooltips (full title + subtitle) | CotPanels.cpp:49-52 | CotPanels.tsx:65,244,364,405 | ✅ |
| Error / partial / stale message beside SUMMARY | CotPage.cpp:387-389,249-255 | CotPage.tsx:292-294,323-327 | ✅ |
| Footer: release time from :created_at, else Friday 15:30 ET; OFFICIAL badge with tooltip | CotPage.cpp:407-416 | CotPage.tsx:298-302,345-348 | ✅ |
| Reload on show when the history failed, is partial or older than 6 h | CotPage.cpp:351-357 | CotPage.tsx:248-253 (fetched on mount; the service cache answers) | ✅ in effect, since a page is remounted on every visit |
| Phone mode: header and markets inside the scroll, wrapped buttons | CotPage.cpp:319-347 | CotPage.tsx:284-320 | ✅ |
| Test hooks DW_COT_MARKET, DW_COT_SCROLL, DW_COT_HOVER, DW_COT_LANG | CotPage.cpp:282-310 | none | ❌ |

## Bank Positioning

| Item | Qt | Cross | Status |
|---|---|---|---|
| Source ing-think (declared once, shared with Bank Research) | banks/Research.cpp | services/forecasts.rs:48-60 | ✅ |
| ING tables: think.ing.com/forecasts/, 6 h TTL, h2 + "Last updated", FX / Commodities / Bonds, name→id maps, error "no table recognised" | banks/Forecasts.cpp:131-282 | forecasts.rs:139-166; forecasts/ing.rs | ✅ |
| Universe (52 markets, spot symbols, copper $/lb→$/t), class thresholds, quarters (current + next 4 + Q4 two years ahead) | Forecasts.cpp:14-125 | forecasts/model.rs | ✅ (not compared row by row) |
| Calls / summaries vs spot from the quote hub, 300 ms throttle, quotes only while shown | BankPositioningPage.cpp:82-86,198-227 | forecasts.rs:208-310; BankPositioningPage.tsx:116-135 | ✅ |
| Header: icon, short/long title (<1200 px), title tooltip when short, blinking cursor, FX BANK FORECASTS, DESK / ALL CALLS (hover states) | :103-133,257-308 | :166-250 | ✅ |
| Badge "• N NOTES ARCHIVED · FORECAST TABLES REVISED …", short form, moves below 1024 px | :310-331 | :187-198,251 | ✅ |
| 6 cards (3/2/6/1 columns), hover lift, tooltip, click → ALL CALLS scrolled to the class | :61-68,160-170; Widgets.cpp:68-78 | :201-265; MarketCard.tsx:52-82; BankPositioning.css:60-62 | ✅ |
| HOW TO READ / BANKS notes (other-banks count, error appended) | :338-379 | :24-38,267-272 | ✅ |
| ALL CALLS list; list under the desk ≥1900 px | :180-185,201-206 | :273-284; CallsTable.tsx | ✅ |
| Smooth wheel scrolling (150 ms OutCubic) | :136-146 | browser default scrolling | ⚠️ cosmetic |
| FX overlay: pair pills + "more" menu, bank × quarter table, quarter toggles, click a row for that bank's lines, daily candles (1 y), Esc / ×, phone layout | ForecastOverlay.cpp:155-217,499-508 | ForecastOverlay.tsx:39-99,190-191,245-290; forecasts.rs:405-485 | ✅ |
| Hooks DW_BANKPOS_HOVER/OVERLAY/VIEW/BTNHOVER/PROGRESS/SCROLL | BankPositioningPage.h:20-23 | ?bankpos-* URL params, BankPositioningPage.tsx:10-11,99-105,154-161 | ✅ |

## Risk Sentiment

| Item | Qt | Cross | Status |
|---|---|---|---|
| 8 Yahoo inputs, 1d/5y, 30 min cache, priority; exchange-local session day, last bar of the day wins | positioning/RiskIndex.cpp:55,72-93 | services/risk.rs:54,117-185 | ✅ (risk.rs fetches and parses Yahoo itself instead of using quotes::candles: a second copy of the parsing that could drift) |
| 7 components, 252-day percentile (ties half, ≥126 valid), stale >10 days = unavailable, raw-value formats | RiskIndex.cpp:10-155 | risk.rs:57-330 | ✅ |
| Composite on S&P days, today = latest readings, 1W/1M, 1-year S&P/VIX series, error text | RiskIndex.cpp:157-188 | risk.rs:330-400 | ✅ |
| Zones and labels (<20/<40/<60/<80) | RiskIndex.cpp:57-70 | risk_page.rs:13-35 | ✅ |
| Title bar (gauge icon, pulse, cursor, badge "%1 MARKETS · DAILY CLOSES…", none on a phone) | RiskSentimentPage.cpp:610,655-656 | RiskSentimentPage.tsx:220,290-296 | ✅ |
| Gauge (zones, 1W/1M markers, WAS pills, LOADING / NO DATA) | :102-250 | panels.ts:133 | ✅ |
| History 1 year + hover; components panel (row hover, elided-title tooltip, phone two-line rows); S&P / VIX line charts with 30/20 levels | :253-530 | panels.ts:270-427; RiskSentimentPage.tsx:300-330 | ✅ |
| Reload every 30 min while shown | :624-625,660 | RiskSentimentPage.tsx:167-183 | ✅ (timer skips while document.hidden) |
| Footer text with UPDATED time, wraps | :592-600 | :34-46,329-331 | ✅ |
| Phone layout (one column) | :555-580 | :55-… | ✅ |
| Hooks DW_RISK_HOVER, DW_RISK_SCROLL | :627-650 | ?risk-hover / ?risk-scroll, :251-256 | ✅ |

## Gaps ranked

1. **Themes do not reach the canvases, inline colours or SVG** of all four pages (COT and Risk Sentiment are almost entirely canvas). Qt recolours everything through theme::map. To fix: themeColor() in every paint plus a repaint on dw-theme-changed. Medium (about 40 literal canvas colours plus inline and SVG colours, spread over about 10 files).
2. **Page state lost on tab switch** (app-wide architecture: one mounted page). Lost: scroll, filter text, open Retail modal or FX overlay, COT EN/FR and Unweighted/Futures, Bank DESK/ALL CALLS. Small to medium if fixed per page (keep it in a module-level store); medium if done app-wide (keep visited pages mounted but hidden, as Qt does).
3. **Missing test hooks**: COT has none of its four (DW_COT_MARKET/SCROLL/HOVER/LANG); Retail lacks DW_RETAIL_HOVER and DW_RETAIL_SCROLL. These only matter for screenshot checks. Small.
4. **Risk index has its own Yahoo fetch and parse** (risk.rs:117-185) instead of the shared quotes::candles. It behaves the same today but can drift. Small.
5. **Bank Positioning smooth wheel scroll** (150 ms easing) not reproduced. Cosmetic, small.

No missing panel, column, button, filter, data source, cache rule or setting was found on these four pages. The services declare the same sources (myfxbook, cftc, ing-think, yahoo) with the same pace, terms, URLs, TTLs and fallbacks.

## Could not establish

- Whether Cross reads the Qt app's existing data: the Myfxbook recordings (Qt AppDataLocation/positioning/myfxbook vs Tauri's app-data folder) and the QSettings values (positioning.retail.*, positioning.cot.*, the Myfxbook session and email). No migration code was seen in these services. If there is none, a user moving over starts with an empty 24 h Δ and history, and must log in again.
- Pixel faithfulness of the painted panels (COT read, sector and stats panels, Risk gauge, 3D pie): only the structure and texts were compared, not the drawing code line by line or in the running app.
- The ING parser and the 52-market universe were spot-checked (regexes, name maps, thresholds), not compared row by row; same for the Rust COT field tables (one unit test covers them).
- Downstream users outside these pages were only seen to exist in Cross (ai_data_tools/positioning.rs, watch/sheet.rs, macrodata/importer.rs, ml/datasets.rs), not checked against Qt DataTools.cpp:384-471, InstrumentSheet.cpp or MlTools.cpp:249.
- Behaviour on iOS/Android (finger use of the canvases' hover-only tooltips such as the COT split box or Risk history): pointerdown is wired as hover, which looks right, but nothing was run.
