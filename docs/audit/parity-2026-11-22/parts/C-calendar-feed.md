# News › Calendar and News › News Feed: Qt vs Cross

Qt paths are relative to <deepwater>. Cross paths are relative to `cross-wt/cross/`. Line numbers come from the files as they are now. Everything was read in code; nothing was run.

## News › Calendar

| Item | Cross | Qt | Cross file |
|---|---|---|---|
| Sources `forexfactory` (300 s pace, terms, 4 pages) and `myfxbook-calendar` (2 s pace) | ✅ same ids, hosts, paces, texts, pages | src/news/Calendar.cpp:24-31 | src-tauri/src/services/calendar.rs:48-75 |
| History sources `oecd` 3.5 s, `boc-valet` 1 s, `bls` 2 s | ✅ same | src/news/History.cpp:20-27 | services/calendar/history.rs:19-53 |
| FF export URLs `ff_calendar_{thisweek,nextweek}.json`, TTL 15 min, errors become a week note, "empty answer" | ✅ same | Calendar.cpp:254-303 | calendar.rs:505-581 |
| Myfxbook RSS, TTL 4 min, best match per event, period-tag guard, score ≥ 0.34 | ✅ same | Calendar.cpp:360-470 | calendar.rs:613-865 |
| Background for the whole session: Myfxbook every 5 min, FF every 30 min, official series hourly, wire data headlines become actuals, archived headlines rescanned per week | ✅ same (one 30 s tick loop instead of QTimers) | Calendar.cpp:155-162, 684-700; news/WireBridge.cpp | calendar.rs:1232-1271, 451-477, 960-992 |
| Week files `news/calendar/week-YYYY-MM-DD.json`: same JSON, merge keeps actuals, range and banks; the 2026-11-16 wrong-period actuals cleanup on read | ✅ same format (reads the Qt app's files) | Calendar.cpp:111-231, 305-326 | calendar.rs:220-400, 583-611 |
| Week notes ("No recording…", "Not published yet…", "unavailable (%1)") stored in English, translated at display | ✅ same (Txt::Tr ctx "news") | Calendar.cpp:182-187, 239-244 | calendar.rs:479-503, 1194-1211 |
| Release index of the recorded weeks built once on a worker | ⚠️ different: no index; every expand rereads all week files (in spawn_blocking). Results are the same, it is slower once there are many weeks | Calendar.cpp:472-517 | calendar.rs:1032-1050 |
| Release history: official series from 2000-01 (OECD startPeriod, Valet start_date, `year() >= 2000`), BLS 2 × 10 years, OECD retried once after 5 s, 12 h memory cache, "recorded calendar releases" fallback | ✅ same. **The known gap "macro history from 2000 only" is Qt behaviour, not a Cross gap**: Qt cuts at 2000 too | History.cpp:160-232 | history.rs:270-380 |
| Series definitions (18 OECD / Valet / BLS sources) | ✅ same set (string diff: nothing missing) | History.cpp | history.rs:107-210 |
| Official actuals (3 h TTL, "previous" check) | ✅ same | History.cpp:290-341, Calendar.cpp:662-682 | history.rs:395-470, calendar.rs:994-1028 |
| Filters: search (title, currency, country), week ◀ ▶, 8 country chips, More… menu for other currencies (ALL = global), IMPACT All/High/Medium/Low with counts | ✅ same (More… is an HTML popup, not a QMenu) | CalendarFilters.cpp:31-252 | src/pages/news/calendar/CalendarFilters.tsx:44-173 |
| Settings `news.calendar.countriesOff`, `news.calendar.impact` | ✅ same keys and values | CalendarFilters.cpp:43-44, 228, 245 | CalendarPage.tsx:54-63 |
| Filters 143 px, 109 px below 760 px tall; phone wrap rows; NewsFooter "Terminal Data · HH:MM:SS" + LIVE | ✅ same | CalendarFilters.cpp:56-100, 255-274 | CalendarFilters.tsx:145-205 |
| Table: column widths and scale (0.65–1.6), MIN/MAX then SURPRISE dropped when narrow, 2-line phone rows below 520 px, all-day under its NY date, sticky day header and pinned expanded row | ✅ same geometry | CalendarTable.cpp:111-150, 255-447 | CalendarTable.tsx:25-57, 150-276, 357-440 |
| Cell tooltips: no range (Econoday), actual source and time, consensus source, full title, values of hidden columns | ⚠️ native `title=` tooltips. Same texts, but nothing shows on touch screens (Qt on iOS also has no hover, so the result is about the same) | CalendarTable.cpp:554-575 | CalendarTable.tsx:129-148, 186, 211 |
| Smooth wheel scrolling (113 px per step, animated) | ⚠️ native browser scrolling | CalendarTable.cpp:630-636 | CalendarTable.tsx:457-468 |
| Click on the event name opens the description + HistoryCard; click on a value opens the range panel; clicking the same cell again closes it | ✅ same | CalendarTable.cpp:604-616, CalendarPage.cpp:43-46 | CalendarTable.tsx:179-213, CalendarPage.tsx:121-130 |
| HistoryCard: BARS/LINE, 5Y/10Y/20Y/MAX, avg/low/high, hover readout, drag to zoom, double-click to reset, phone layout, tap shows a point | ✅ same | HistoryCard.cpp | HistoryCard.tsx:47-448 |
| Range panel: 28 % width (380–452, 560 from 2400 px), slides in 280 ms, reflows the table at ≥ 1300 px and slides over it below; ✕, Esc closes; sources with links; scrolls with wheel or finger | ✅ same (CSS transition) | CalendarPage.cpp:95-138, 189-191; RangePanel.cpp | CalendarPage.tsx:131-194, Calendar.css:6-13, RangePanel.tsx |
| "Actual · … recorded %3" date in the panel's SOURCES | ⚠️ Qt formats it in English locale (`en.toString`); Cross uses qtDate (interface locale) | RangePanel.cpp:213-215 | RangePanel.tsx:189 |
| Phone / short-window scroll mode (width < 760 or height < 420), panel full width on a phone | ✅ same thresholds | CalendarPage.cpp:111-181 | CalendarPage.tsx:137-186 |
| Translations: every Qt "news" string of the page, service and History | ✅ all present (string diff: none missing) | — | — |
| Test hooks DW_CAL_WEEK / PANEL / EXPAND / SCROLL / CHART / PANEL_CLOSE / HOVER | ❌ not ported (the file says so). AGENTS.md asks for URL parameters | CalendarPage.h:19-21, CalendarPage.cpp:194-227 | CalendarPage.tsx:13 |
| State while the app runs (browsed week, expanded row, open panel, scroll) | ⚠️ Cross unmounts the page on navigation (app/App.tsx:43 `<Page key={id}>`), so coming back shows the current week from the top. Qt keeps the widget | — | src/app/App.tsx:38-44 |
| Platforms | ✅ no `#[cfg]`: the same service and page on all 5 platforms. Qt has no platform-specific code here either | — | — |

## News › News Feed

| Item | Cross | Qt | Cross file |
|---|---|---|---|
| 11 source declarations (investing-rss … boe-rss, news-images with 7 CDN hosts): ids, hosts, paces, terms, pages | ✅ same | src/news/Feed.cpp:25-51 | src-tauri/src/services/news.rs:46-150 |
| 8 feed groups, URLs and poll intervals (120/300/600/900 s) | ✅ same | Feed.cpp:264-283 | news.rs:160-235 |
| Default sources off: financialjuice, nasdaq, investing; switched-off sources never downloaded | ✅ same | Feed.cpp:336-349 | news.rs:237-245, 549-575 |
| 30 s poll tick, only while the page shows; TTL = poll − 5 s, `priority` ahead of image requests; per-URL errors, "served from cache after a failure" | ✅ same | Feed.cpp:311-312, 323-376 | news.rs:577-655 |
| Archive `news/feed/stories.json`, 4 days, at most 900 stories, dedup per publisher by title, future times clamped, central banks raised to score 2 | ✅ same (Qt file format) | Feed.cpp:290-411 | news.rs:394-500 |
| Topic / impact / lifestyle classification; lifestyle stories kept out of the lists | ✅ same (filtered in the snapshot, not in the page) | Feed.cpp classify, FeedWidgets.cpp:197-201 | news/classify.rs, news.rs:521 |
| Images: through net:: with TTL 7 days on the declared hosts; generated initials tile while loading or when missing | ⚠️ same source and cache. Qt decodes to ≤ 1400 px and keeps 128 MB; Cross sends the full bytes and the webview decodes them (blob URLs, 240 kept, failures retried after 5 min) | Feed.cpp:414-451, FeedWidgets.cpp:140-171 | news.rs:715-750, news-feed/StoryImage.tsx |
| Settings `news.feed.lang` (default: interface language), `news.feed.sourcesOff`, `news.feed.queue` (pruned of ids the feed no longer knows) | ✅ same keys and rules | FeedWidgets.cpp:174-194 | news-feed/FeedPage.tsx:36, 49-98 |
| WireHeader: MARKET WIRE, source chips (tooltip = site + last error + "Click to show / hide"), +N fold and menu, LIVE/STALE (< 20 min), clock, caption, story count, 2-row phone header | ✅ same. Switching a source on now polls at once (Qt waited for the next 30 s tick) | FeedWidgets.cpp:202-400 | FeedWidgets.tsx:47-196, FeedPage.tsx:118-122 |
| **FR auto-translation of headlines and article text** (Translate service: Apple Translation through the Swift helper dw-translate, 6000-entry disk cache, EN/FR/FR… chip, AUTO-TRANSLATED caption) | ❌ missing on every platform. The chip only toggles the setting; the text stays English; the caption says FR UNAVAILABLE; the tooltip gives the Qt NoHelper text. In Qt this works on **macOS only** (CMake builds the helper `if(APPLE AND NOT IOS)`); Qt Windows and iOS show the same "helper missing" state. This is the same gap as the known Squawk one, and here it also hits News Feed | src/news/Translate.h:12-21, Translate.cpp; CMakeLists.txt:153-167; FeedWidgets.cpp:343-363; FeedPage.cpp:176-184; Reader.cpp:91, 195, 279-286 | FeedWidgets.tsx:51-52, 134-146; Reader.tsx:8-9, 95; feed.ts:64 |
| Search also matches the French title | ❌ follows from the item above (Qt `tx(s.title)`) | FeedWidgets.cpp:206-207 | feed.ts:148 |
| Ticker: 24 stories, ≈ 40 px/s, pauses under the mouse, click opens | ✅ same (Web Animations) | FeedWidgets.cpp:403-500 | FeedWidgets.tsx:199-275 |
| Lead story choice (6/24/96 h windows, score, macro, image bonus), TOP IMPACT ranking over 48 h, 120 cards, two card columns from 1800 px | ✅ same | FeedPage.cpp:146-170, FeedWidgets.cpp:203-219 | feed.ts:142-196, FeedPage.tsx:104-105 |
| Filter bar: search + topic chips (wrap, tight mode); on a phone a chip keeps the filters in view | ✅ same | FeedWidgets.cpp FilterBar, FeedPage.cpp:52-58 | FeedWidgets.tsx:360-430, FeedPage.tsx:124-131 |
| Cards: hover "+" adds to the queue (tooltip), no "+" on phones, opening a story queues it | ✅ same (`.nf-card:hover .nf-plus`) | FeedWidgets.cpp:700-806 | FeedWidgets.tsx:444-500, NewsFeed.css:151-156 |
| LATEST HEADLINES: impact ≠ none, 36 h, high first, 60 rows; 5 rows inside the column on a phone | ✅ same | FeedWidgets.cpp:823-835, FeedPage.cpp:97-119 | feed.ts:198-205, FeedPage.tsx:153-196 |
| Desktop layout (headlines column 280–440 px, 0.204 W), phone layout below 760 px | ✅ same | FeedPage.cpp:69-119 | FeedPage.tsx:133-197 |
| Reader: BACK TO FEED, queue chips (✕ to remove, +N menu), meta, title, image, feed body (sanitised tags) or summary, READ ON <host> ↗, links relative to the story page, no scraping | ✅ same (opener plugin, http(s) only) | Reader.cpp:540-637, 60-256 | Reader.tsx:20-110, 430-560 |
| AUTOMATED READ: key points, mentioned, live quotes (quote hub while shown), tone, read time, orb, "Find in this article..." with highlight | ✅ same; quotes go through `news_reader_quotes` → services::quotes | Reader.cpp:258-460, 502-530 | Reader.tsx:160-420, news.rs:752-776, news/autoread.rs |
| Smooth wheel scrolling of the article (≈ 160 px per step) | ⚠️ native scrolling | Reader.h:95 | Reader.tsx |
| Translations of the page's strings | ✅ all Qt "news" strings present except "AUTO-TRANSLATED" (unused because there is no translator) | — | — |
| Test hooks DW_FEED_TOPIC / LANG / HOVER / OPEN / READER_SCROLL / FIND | ❌ not ported (no URL parameters) | FeedPage.h:22-24, FeedPage.cpp:202-229 | — |
| State while the app runs (open reader, topic, search, scroll) | ⚠️ the page is unmounted on navigation (app/App.tsx:43), so coming back shows the feed from the top with no topic. Qt keeps the widget (topic and search are not saved in either app) | — | src/app/App.tsx:38-44 |
| Platforms | ✅ no `#[cfg]` in news.rs: polling, images and the reader are the same on desktop, iOS and Android. Only difference: FR translation is missing everywhere, where Qt has it on macOS | — | — |

## Gaps ranked by importance

1. **FR translation of the News Feed (headlines, ticker, cards, reader article, key points, search on French titles): missing on every platform. Size: large.** Qt has it on macOS only. A French-speaking user on a Mac loses it. Because `news.feed.lang` defaults to the interface language, a French UI opens the feed showing "FR UNAVAILABLE". This is the same missing Translate service as Squawk's known gap, so one shared Rust service would serve both pages. Options:
   - Apple platforms: a Tauri plugin calling Apple's Translation framework in-process. That would also work on iOS, which Qt could not do.
   - Windows, Linux, Android: no on-device equivalent. They would need a local model or an external service, and the user would have to choose that.
2. **Page state lost on navigation. Size: medium, and it is app-wide.** Calendar loses the browsed week, the expanded row and the open panel. News Feed loses the open reader, topic, search and scroll. Qt keeps them. `App.tsx` renders only the current page with `key={id}`. The other page audits should see the same thing.
3. **Test hooks not ported (DW_CAL_*, DW_FEED_*). Size: small to medium.** AGENTS.md asks for them as URL parameters, so screenshot and regression checks of expanded rows, the range panel, chart modes and the reader cannot be scripted.
4. **Calendar: no release index. Size: small.** Every row expansion rereads all recorded week files. The data is the same, but it gets slower as weeks pile up.
5. **Smooth wheel scrolling (calendar table, article) is native scrolling instead. Size: small.** Looks different, works the same.
6. **Tooltips are `title=` attributes. Size: small.** There is nothing on touch, but Qt on iOS has no hover either.
7. **The range panel's "recorded" date uses the interface locale instead of English. Size: small.**
8. **News images are decoded at full size in the webview instead of capped at 1400 px. Size: small.** It is a memory question, not a functional one.

The known gap "macro history from 2000 only" is **not a Cross gap**. The Qt History service cuts at 2000 the same way (OECD `startPeriod=2000-01`, Valet `start_date=2000-01-01`, `dt.year() >= 2000`).

## What I could not establish without running the app

- Whether the canvas and HTML rendering match the Qt pixels: fonts (Rajdhani as the condensed face), the measured widths behind the column layout and chip folding, and the pinned day header and pinned expanded row while scrolling.
- Whether the live sources answer the Rust client the way they answer Qt. In particular whether Investing.com and the CDN image hosts accept the reqwest user agent, and whether FinancialJuice's 1/min pace holds. There are ignored live tests in both modules, but I did not run them.
- Webview behaviour on iOS and Android: blob-URL image memory, the Web Animations ticker on mobile, and finger scrolling of the range panel and of the HistoryCard (tap vs drag).
- Whether `parse.rs`, `classify.rs`, `autoread.rs` and `headline.rs` give exactly the C++ results on real feeds. I checked their structure and constants, not their output.
