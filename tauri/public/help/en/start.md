# Deepwater

Deepwater is a market terminal built entirely on public sources. It brings together macro data, news, positioning, live markets, charts with order flow, a trading journal and AI tools. This first chapter covers what every page has in common; each of the following chapters is devoted to one tab of the header.

## Interface

### The header

The first row holds the Deepwater logo, the main tabs, the pencil that edits the tabs, a clock, the update icon, the **?** that opens this documentation, and the gear that opens the options. The second row lists the sub-tabs of the tab you are in, with a one-line description of the current page on the right.

The clock shows your local day, date and time, and adds UTC when there is room. When the window gets narrow, the header gives up the UTC time first, then the date, then the Deepwater name, and tightens the tabs, so that every tab remains visible.

### Hiding tabs

The pencil puts the header in edit mode: every tab and sub-tab gets a small **✕** in its corner, and a click on it hides that tab or sub-tab. A **+** appears to the left of the pencil; it lists what you have hidden, and a click on a line brings it back (**SHOW ALL** brings back everything). Click the pencil again, or press Esc, to leave the edit mode. Your choice is kept from one launch to the next.

A hidden tab no longer appears in the header or the phone menu, ⌘1 … ⌘9 and ⌘[ ⌘] skip it, and Deepwater no longer builds its page in the background. One tab, and one sub-tab in each tab, always stay shown, so their ✕ is missing. If you hide the page you are on, Deepwater moves to the next shown one. A link from another page (Sources, an alert) still opens a hidden page: its tab then shows in italics, faded, while you are on it.

### Your own tabs

A tab of your own holds widgets taken from every tab, placed as you like on a grid. In the pencil's edit mode, the tab under the pencil opens the widget list, and the **+** after the sub-tabs adds a sub-tab. The widget list has a sidebar of categories: **All**, or one section at a time, each with its number of widgets; the search works within the category chosen, and the numbers follow it. ⌘W opens or closes the list. A click previews a widget, and you drag it onto the grid. A widget's corner resizes it, and its **ⓘ** explains what it shows and where the data comes from. A widget that asks for a ticker or a period keeps its own choice.

Where a widget lands depends on the pointer, and the grid shows it while you drag. Over another widget, it goes against that widget's nearest edge: dropped near its left or right edge, the two sit side by side, in the free columns on that side if they are wide enough, otherwise sharing the row's width (each keeps its minimum width; a row with no room left takes it underneath instead); near its top or bottom edge, it makes a new row above or under it. Over an empty space, it fills the free space of that row, beside its neighbours. Dropped back over its own place, it stays put. Dragging a widget's corner moves the shared edge with its neighbour, until the neighbour reaches its minimum width.

Some widgets can be linked, so that what one shows the others show too. In the edit mode, a widget that can be linked has a node under its name: **Stock**, **Index** or **Instrument**. Drag the node onto another widget: the widgets that can take the link are framed, the others dimmed. A wire then joins the two widgets, and the **✕** in its middle unlinks them. Linked widgets form a group, marked outside the edit mode by a line of the group's colour along their top.

- **Stock**: Company profile, Financial statements, Ownership & insiders, Analyst ratings, Ticker news and Beta & risk show the same stock. The lists (Market movers, Stock heatmap, Industry explorer, Corporate calendar, Signal scanner, Performance compare, Pairs trading, Fundamentals compared, 13F funds, Congress trades) have a node marked **→**: a click on one of their tickers shows that stock in the group.
- **Index**: Sector performance and Stock heatmap show the same index.
- **Instrument**: Seasonality, Liquidity and Risk calculator show the same pair or commodity.

The widget the node is dragged from gives its choice to the other.

A tab's **✕** deletes it, with its widgets, at the second click. The last five deleted tabs are kept: the backup icon at the bottom right of the **+** list shows them, and a click brings one back as it was, sub-tabs and widgets included.

Besides the panels of the other tabs, four sections hold widgets of their own:

- **Equities**: US indices, sector performance and weights, market movers, a stock heatmap, an industry explorer, the corporate calendar (earnings, dividends, splits, IPOs), world exchange hours, and for one stock its profile, financial statements, ownership and insiders, analyst ratings, news, and several companies' fundamentals compared. Prices come from Nasdaq, delayed; financial statements from the SEC's EDGAR filings.
- **Quant**: performance compare, pairs trading (cointegration, half-life, z-score), beta and risk against a benchmark, and a signal scanner over an index's members (RSI, streaks, gaps, 52-week highs and lows).
- **Investors**: the 13F portfolios of about fifty well-known investors and institutions, their moves and the stocks they buy and sell; and the stock trades reported by members of the US House. The 13F widget needs your name and e-mail for the SEC, entered in [Sources](help:sources).
- **US economy**: about sixty FRED series by theme, which need a free FRED key entered in [Sources](help:sources); and crypto sentiment: the Fear & Greed index, the total market value, bitcoin dominance and the altcoin season index.

### Moving around

Clicking a main tab takes you back to the sub-tab you last used there, so you can switch between, say, a chart and the calendar without losing your place. At the next launch Deepwater reopens the page you left.

### How pages behave

A page is built the first time you visit it and is then kept as it is: coming back is instant, and your selection, scroll position and filters are still there. While a page is hidden it pauses its timers and animations, and picks them up again when you return.

Some pages need dozens of requests before they are full. To spare you the wait, Deepwater builds them in the background, one after another, starting about four seconds after launch: **Overview**, **Technical Heatmap**, **Rates**, **Macro**, **Fundamental Heatmap**, **Session Recap**, **Markets Watch** and **Bank Research**. If you open one of them before its turn, its requests jump the queue.

Changing the language or the theme rebuilds every page, then reopens the one you were on.

### Small screens

On a computer the window can shrink to 1,024 × 600, and the pages rearrange their panels to fit. On a phone the header is reduced to a single row: **☰** opens a menu listing every tab and sub-tab, followed by the name of the current page, the time, **?** and the gear. **EDIT**, at the top of that menu, is the same edit mode: a **✕** on each line hides it, and **+ HIDDEN TABS** lists what is hidden to bring it back.

## Keyboard shortcuts

A few shortcuts work everywhere in the application; the pages that have their own, such as [Charts](help:charts), list them in their chapter. On Windows, use Ctrl wherever this documentation says ⌘. The keys below are the defaults: [Options › Keymap](help:start#keymap) changes them.

| Keys | What it does |
|---|---|
| ⌘1 … ⌘9 | Opens the 1st to 9th main tab shown, on its first shown sub-tab (⌘0 is the zoom's actual size; on an iPad it opens the tenth tab) |
| ⌘] and ⌘[ | Next and previous shown sub-tab of the current tab |
| ⌘B | Splits the window in two: a second page opens on the right half (see below) |
| ⌘Q | While the window is split, closes the framed half; otherwise quits Deepwater |
| ⌘W | On a tab of your own, opens the widget panel (in the edit mode) or closes it |
| ⌘M | Opens the Claude window, to talk with Claude about the markets and the page shown (see [Claude](help:claude)); closes it when it has the focus |
| ⌘⇧S | Captures the zones chosen for the page shown into the last note you opened (the first time on a page, the zone picker opens first; see [Notes › Screen captures](help:notes#screen%20captures)). Computers only |
| ⌘⇧A | Opens the zone picker: chooses what ⌘⇧S captures on this page |
| ⌘, | Options |
| F1 or ⌘? | This documentation, open at the chapter of the current tab |

### Split view

⌘B (**View › Split view** in the macOS menu bar) shows two pages side by side: the one you are on stays on the left, and the right half opens on the page you left last, or else the next one in the header. A thin line frames the half you are working in: the header, the tabs, ⌘1 … ⌘9, ⌘[ ⌘] and the links from a page change that half only, and a click in the other half moves the frame there. Choosing the page already shown in the other half swaps the two. ⌘Q closes the framed half and the other one takes the whole window; with a single page, ⌘Q quits as usual. A window under 1,280 points wide shows the framed half alone until it is widened again, and the split is not kept from one launch to the next.

## Options

The gear opens the options; so do ⌘, and, on macOS, **Deepwater › Settings…** in the menu bar. Every change applies at once and is saved, and Esc closes the window.

### Language

The interface, this documentation included, is available in English and French. Whatever the language, numbers keep the 1,234.56 format traders are used to; only dates and the names of days and months follow your choice.

### Theme

Ten themes recolour the whole application. Each card shows a preview of its colours, and hovering it gives a short description.

| Theme | Kind | Look |
|---|---|---|
| Deepwater | Default | Warm black, amber accents, cyan up and coral down |
| Ember | Dark | Warm charcoal with gold accents |
| Abyss | Dark | Deep-sea blue with aqua accents |
| Jade | Dark | Dark green with jade accents |
| Oxide | Dark | Rust browns with a red-orange accent |
| Nova | Dark | Night violet with lavender accents |
| Bloomberg | Dark | Pure black, amber text and white accents |
| Glacier | Light | Ice white with blue accents |
| Dune | Light | Sand with burnt-orange accents |
| Sakura | Light | Blush pink with rose accents |

### Menu

**CLASSIC** is the usual header: the tabs along the top, folded into the **☰** menu when the window gets too narrow or on a phone (see [Small screens](help:start#small%20screens)). **ACCORDION** keeps that compact header and its **☰** menu at every window size: one row with the current page's name, and every tab and sub-tab in the menu that opens from the left. Esc or a click beside the menu closes it. Hiding tabs is then done from **EDIT** at the top of the menu. A phone always has the **☰** menu, so the choice is not offered there.

### Keymap

Every shortcut of the table above can take other keys. Click a key, then press the new combination: it replaces the old one at once. **+** adds one more key to an action (up to three), **✕** removes one, **↺** brings back the action's own keys, and **RESET ALL** every default. Esc cancels a key being recorded. A key that another action had moves to the new one, and the line says which action lost it. A shortcut needs ⌘, ⌃ or ⌥ (Ctrl or Alt on Windows), unless it is a function key, so that typing in a field never runs one; the system's own keys, such as copy, paste, undo or hide, cannot be taken. On macOS the menu bar shows the new keys beside its items. The shortcuts of a page itself, such as the letters that open the symbol search in Charts, are not part of the keymap. On a phone, which has no keyboard, the section is not shown.

### Presets

A preset keeps, under a name of your choice, the tabs and sub-tabs shown and hidden, the pages' filters (the calendar's countries and impacts, the Squawk and News Feed filters, the categories, change period and order of Markets Watch, the Technical Heatmap's chips, COT, Retail Sentiment, Seasonality, the Geo layers, the Macro data series…) and the watchlist. Type a name and press **SAVE** or Enter; when a preset already has that name, the button reads **REPLACE**. **LOAD** puts a preset back at once: the header and the pages are rebuilt with its settings, and if it hides the page you are on, Deepwater moves to the next shown one. **DELETE** asks for a second click, **CONFIRM**, before it removes the preset. The theme, the zoom, the language, the menu and the keymap are not part of a preset.

## Updates

**Updates are switched off for now:** Deepwater has no repository to look at, so it asks no one for a new version and announces none. The rest of this section describes how they work once a repository is set.

Deepwater looks for a new version on its own: once at launch, then by staying connected to a notification service that announces each new release, so a version published while the app is open shows up within seconds. It never checks on a timer. The versions come from the project's releases on GitHub, built for every platform at once.

When one is available, the update icon in the header (an arrow into a tray, left of the **?**) turns amber with a dot. A click opens the update window: the version you have, the new one, and what changed in it. **Check now** asks again at any time.

On a Mac, **Install and restart** downloads the new version, checks it, puts it in place of the one you are running and starts it again; if Deepwater runs from a build folder, the new version goes into Applications instead. On Windows, the same button downloads the installer, which runs once Deepwater has closed: Windows asks for your permission, then Deepwater starts again. If Claude Desktop uses Deepwater, its link is closed for the installation: quit Claude Desktop completely and open it again afterwards to get Deepwater's tools back. A download goes on if you close the window, and the icon shows its progress.

An iPhone or iPad app cannot install a new version of itself. There, the window tells you a version is available and **Open the release page** leads to it, to install it again with Sideloadly or AltStore; through TestFlight, updates arrive by themselves.

The update check uses two sources listed in the [Sources](help:sources) tab, GitHub and ntfy.sh; switching them off there stops it.

## Reading the screens

In the default theme, cyan means up, long, positive or risk-on, and coral red means down, short, negative or risk-off. Amber marks titles, the active tab and live data.

A **● LIVE** badge means the data is streaming or fresh. When it turns grey and reads **STALE** or **OFFLINE**, the source has not answered for a while and the page is showing the last data it received.

Times follow your computer's clock unless a page says otherwise, for instance when it shows UTC or the local time of an exchange. An **ⓘ** after a panel title explains the panel when you hover it.

## Data and keys

Deepwater reads public sources: central banks, statistics offices, exchanges and news feeds. Most of them need nothing from you. A few ask for a free key or an account, which you enter in the [Sources](help:sources) tab; that tab also shows the state of every source and lets you turn any of them off.

Everything Deepwater records, from your journal and market archives to economic facts, models and settings, stays on this computer.

A closed market simply shows its last price. Weekends, holidays and night sessions are not errors.

## Using this documentation

The chapters are listed on the left, the text sits in the middle, and the right-hand column shows the sections of the chapter, highlighting the one you are reading; click a section to jump to it. Links in the text take you to other chapters.

To search, type in the field at the top left or press ⌘F. Case and accents are ignored, and the chapter list shows how many matches each chapter holds. Enter or ↓ moves to the next match, carrying on into the next chapter when this one is exhausted; Shift+Enter or ↑ goes back.

The window follows the main window when you move or resize it, and you can drag it by its title row. Esc or × closes it.

## The chapters

[Global](help:global) gives the overall picture: a market overview, session recaps and market hours. [News](help:news) covers the economic calendar, the news feed, bank research and the Squawk wire. [Economy](help:economy) holds the macro globe and central bank rates, and [Positioning](help:positioning) shows how retail traders, the COT report and the banks are placed, along with risk sentiment.

[Market](help:market) follows live prices and reads them: markets watch, seasonality, fundamental and technical heatmaps, liquidity. [Charts](help:charts) is the charting terminal, with indicators, order flow, the strategy tester and paper trading. [Account](help:account) holds your track record and the risk calculator.

Finally, [Data](help:data) shows the economic facts and market bars that Deepwater records, [AI](help:ai) brings together language models, agents and machine learning, and [Sources](help:sources) lists every data source with its state and keys.
