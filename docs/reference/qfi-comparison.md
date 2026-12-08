# QFI Terminal demo — feature inventory and comparison with Deepwater

Source: the demo video the user put at the repo root on 2026-12-08 ("A Free Bloomberg Terminal? Inside the QFI Terminal",
4 min 28 s, 1080p). It was read at one frame every 0.2 s (1,339 frames). Near-identical frames were dropped, which left
400 visually distinct frames, all read. The narration was transcribed locally (faster-whisper). The user asked for an
inventory, a comparison with Deepwater, and every missing feature added to Deepwater as widgets.

Legend: **have**: Deepwater already does it; **widget**: added as a widget (2026-12-08); **no**: not added, with the
reason.

## Chrome

| QFI | Deepwater |
|---|---|
| Tabs with hotkeys, a command box | have (keymap, Options › Keymap) |
| Market open/closed + countdown, live GMT clock | have (header clock; Global › Market Hours for FX sessions) |
| Ticker tape of indices, crypto, FX, commodities | have (Global › Market tape) |
| Wallet / token gate, "About" | no: business model, not a feature |

## Overview

| QFI | Deepwater |
|---|---|
| Index performance SPY/QQQ/DIA/IWM (% lines, TODAY…5Y), stats Ret/High/Low/Vol, pairwise correlations | widget **US indices** |
| Sectors, 11 sectors by % change, TODAY/1W/1M/3M/YTD | widget **Sector performance** |
| US indices, global indices, crypto, FX, commodities lists | have (Markets Watch, tape) |
| US bonds 3M…30Y | have (Economy › Macro yield curve, Treasury) |
| Largest companies by market cap | widget **Market movers** (Largest tab) |
| Gainers / Losers / Most active | widget **Market movers** |
| Top index gainers / losers (SP500 / NDX / DJIA) | widget **Market movers** (index filter) |

## Calendar

| QFI | Deepwater |
|---|---|
| Economic calendar: periods, date, country, impact | have (News › Calendar) |
| Earnings upcoming / recent with surprise, dividends, splits, IPOs | widget **Corporate calendar** (Charts had earnings and dividends only) |
| Market hours of 21 stock exchanges and 5 futures exchanges | widget **World exchanges** (Deepwater had the FX sessions only) |

## Research (one stock)

| QFI | Deepwater |
|---|---|
| Company card, key metrics (valuation, margins, per share, growth…) | widget **Company profile** |
| Income statement, balance sheet, cash flow, annual / quarterly | widget **Financial statements** (the Charts tab had them in its bottom panel) |
| Financial charts: revenue, profits, margins, EPS by year | widget **Financial statements** (charts) |
| Ownership breakdown, top holders, insider volume and transactions | widget **Ownership & insiders** |
| Analyst consensus, counts, price targets, recommendation history | widget **Analyst ratings** |
| Factor grades, "Quant rating", "Quantum score", fair value | no: QFI's own scores, no public method |
| Compare with peers (market cap, P/E…), compare charts of a metric over time | widget **Fundamentals compared** |
| Sector weights of S&P 500 / NASDAQ-100 / DJIA | widget **Sector performance** (index weights) |
| Industry classification: sector › industry tree, members | widget **Industry explorer** |
| Supply chain (suppliers, customers, revenue impact) | no: no free source (QFI's own says "may not be 100% accurate") |

## Charts

| QFI | Deepwater |
|---|---|
| Interactive candles + MAs, Classic line, Classic II bars + SMAs | have (Charts: 88 indicators, drawings…) |
| Technical summary: performance 1W…5Y, 52-week range, SMA distance, RSI, ATR, volatility | widget **Company profile** (technical block) |

## Quant

| QFI | Deepwater |
|---|---|
| Compare performance of several tickers + ratio table | widget **Performance compare** |
| Pairs: cointegration (ADF), half-life, hedge ratio, z-score signal, spread, regression | widget **Pairs trading** |
| Risk & beta: regression stats, histograms, performance vs index | widget **Beta & risk** |
| COT of index futures, BTC, gold, silver | have (Positioning › COT) |
| Signals: RSI, streak, gap scanner by timeframe | widget **Signal scanner** |

## Investors and Congress

| QFI | Deepwater |
|---|---|
| Top 100 institutional funds (13F), their top positions | widget **13F funds** |
| Superinvestors: recent moves, most bought, most owned, portfolio detail, value history | widget **13F funds** (superinvestors) |
| Congress trades: top purchases / sales by quarter, recent transactions | widget **Congress trades** (House only: the Senate's site sits behind a consent form) |

## News and heat map

| QFI | Deepwater |
|---|---|
| News wire by category | have (News › News Feed, Squawk) |
| News filtered by ticker | widget **Ticker news** (Charts had it in its side panel) |
| Heat map of ~500 US stocks by sector › industry | widget **Stock heatmap** |

## Economy

| QFI | Deepwater |
|---|---|
| Sentiment: Fear & Greed, VIX, UMich, financial stress, financial conditions, HY spread, policy uncertainty | widget **US economy** (Sentiment); CNN's Fear & Greed: no (CNN blocks programs) |
| Crypto: Fear & Greed, altcoin season, total market cap, BTC dominance | widget **Crypto sentiment** |
| Growth, inflation, employment, rates, housing, consumer, liquidity, global | widget **US economy** (FRED; Deepwater's Macro had the headline series of 82 economies) |
| FedWatch: next FOMC countdown, odds, odds history | have (Economy › Rates) |

## Implementation (2026-12-08)

21 widgets in four sections of the custom tabs' widget panel. UI in `tauri/ui/widgets/{equities,quant,investors,useconomy}/`
(shared chart kit `widgets/common/charts.tsx`, helpers `widgets/common/util.tsx`), back end in the crate
`tauri/src-tauri/crates/dw-equities`.

| Section | Widget ids | Data |
|---|---|---|
| Equities | `equities/indices`, `sectors`, `movers`, `heatmap`, `industries`, `corporate`, `exchanges`, `profile`, `financials`, `ownership`, `ratings`, `compare`, `news` | Nasdaq (`charts.*` providers, `equities.*` methods), Wikipedia index members, SEC EDGAR XBRL frames (`equities.fundamentals`) |
| Quant | `quant/performance`, `pairs`, `beta`, `signals` | daily bars from `charts.candles`, statistics computed in the UI |
| Investors | `investors/funds`, `investors/congress` | SEC 13F-HR filings + OpenFIGI (`funds.*`); House Clerk PTR PDFs (`congress.overview`) |
| US economy | `useconomy/dashboard`, `useconomy/crypto` | FRED (`fred.*`, key `keys.fred`); Alternative.me, CoinGecko, Binance (`cryptosentiment.get`) |

What the user provides: a free FRED key (Sources › FRED) and, for 13F, their own name and e-mail (Sources › SEC, key
`keys.sec`, sent only to sec.gov in the User-Agent). Neither was available while building: the 13F and FRED widgets were
checked only up to their setup notices.

House reports: most electronic PDFs are RC4-encrypted with an empty owner password and a /U entry that fails the
standard check; `congress.rs` decrypts them itself (owner → user password, PDF 1.7 algorithms 1, 2 and 7). Reports
filed on paper are scanned images and are only listed. A trade date typed more than six months after its notification
date is moved a year back (a December trade notified in January). By 5 U.S.C. § 13107 the reports may not be used
commercially.
