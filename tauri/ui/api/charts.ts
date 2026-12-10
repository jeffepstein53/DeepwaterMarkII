// dw-charts: the Charts tab's services (port of src/charts + src/trials). Typed wrappers of every `charts.*` RPC method,
// written for the Charts UI (next wave) — read with the Qt UI code in src/pages/charts.
//
// Conventions
//  - Bars are { time (Unix s, UTC, bar open), open, high, low, close, volume } — the quant-terminal shape, NOT the
//    dw-market { t, o, h, l, c, v } one. NaN travels as null (a missing value of an indicator).
//  - Symbols are "EXCHANGE:TICKER" (BINANCE:BTCUSDT, BINANCE:BTCUSDT.P, US:AAPL, FX:EURUSD, CME:NQ1!, YAHOO:^FTSE,
//    OANDA:XAU_USD, CSV:NAME, SPREAD:<a> / <b>); `resolve` turns what a person types into one.
//  - Timeframes: 1s…59s, 1m, 5m, 15m, 1h, 4h, 1D, 1W, 1M and custom ones (7m, 2h, 3D).
//  - Errors reject the promise with the provider's own text (shown under the chart, as in Qt).
//  - Everything heavy runs in Rust off the UI thread; Pine scripts run on their own threads, custom JS on its JS thread.
//
// Events (use `on(topic, cb)` / `useEvent` from core):
//  - 'charts.live'          { id, bars: Bar[], socket, url }   live bars for chart `id` (merge: same time = replace, later = append)
//  - 'charts.liveOpen'      { id, url }                        a Binance kline socket opened (status "ok")
//  - 'charts.alertFired'    AlertEvent                         an alert fired (toast + sound in Qt)
//  - 'charts.alertsChanged' null                               the alert list or log changed (here or on disk)
//  - 'charts.pineReady'     { id }                             a Pine script computed for a chart: compute again
//  - 'charts.customChanged' { file }                           a custom indicator file was saved / imported / deleted
//  - 'charts.stateChanged'  { state, patch }                   state.json changed through PUT /api/state
//  - 'charts.flow'          FlowEvent                          order flow: trades appended / history merged / status
//  - 'charts.flow.bigTradeAlert' { symbol, bubble: Bubble }     a live big order >= alertFactor x its threshold
import { call } from '../core/ipc'

// ------------------------------------------------------------------------------------------------ types
export interface Bar { time: number; open: number; high: number; low: number; close: number; volume: number }
export type Num = number | null

export interface Candles { symbol: string; tf: string; provider: string; candles: Bar[]; notes: string[] }
export interface Symbol { id: string; exchange: string; ticker: string }
export interface SearchHit { symbol: string; name: string; type: string; exchange: string }
export interface Quote { price?: Num; changePct?: Num; volume?: Num; status?: string; error?: string }
export interface SpreadQuote { symbol: string; bid: number; ask: number; spreadPct: number; source: string }
/** Stocks: ticker, symbol, name, price, changePct, volume, marketCap, sector, industry, country, live.
 *  Crypto: ticker, symbol, name, price, changePct, volume, high?, low?, sector. */
export interface ScreenerRow {
  ticker: string; symbol: string; name: string; price: Num; changePct: Num; volume: Num
  marketCap?: Num; sector: string; industry?: string; country?: string; live?: boolean; high?: Num; low?: Num
}
export interface CalendarEvent { title?: string; country?: string; date?: string; impact?: string; forecast?: string; previous?: string }
export interface Earning { date: string; symbol: string; ticker?: string; name?: string; when: string; marketCap: Num; epsForecast: string; quarter: string; lastYearEps: string }
export interface Dividend { date: string; symbol: string; ticker?: string; name?: string; exDate?: string; payDate?: string; recordDate?: string; amount?: string; annual?: string }
export interface NewsItem { title: string; url: string; source: string; time: Num; summary: string; ago?: string }
export interface News { items: NewsItem[]; note: string }
export interface FinTable { periods: (string | null)[]; rows: { label?: string; values: string[] }[] }
export interface Financials {
  symbol: string; frequency: string; stats: { label: string; value: string }[]; nextEarnings: string
  income: FinTable | null; balance: FinTable | null; cashflow: FinTable | null; ratios: FinTable | null; note: string
}

/** An indicator input (JS { key, label, type, default, min, max, step, options }). */
export interface IndInput { key: string; label?: string; type: 'int' | 'float' | 'select' | 'source' | 'time'; default: any; min?: number; max?: number; step?: number; options?: string[] }
/** An output: one plot. Extra fields kept verbatim (dots, themeColor…). */
export interface IndOutput { key: string; label?: string; kind?: 'line' | 'histogram'; color?: string; lineWidth?: number; [k: string]: any }
/** A definition: the 92 built-ins (88 quant-terminal ones, then heatmap, liqmap, smcliq, bigtrades), then custom:*, pine:*.
 *  extra fields: noAutoscale, volumeFormat, drawnOnly. readsAhead: outputs that read later bars (chart only, never in rules). */
export interface IndicatorDef {
  id: string; name: string; group: string; overlay: boolean; inputs: IndInput[]; outputs: IndOutput[]; levels?: number[]
  custom: boolean; file: string; readsAhead: string[]; noAutoscale?: boolean; volumeFormat?: boolean; drawnOnly?: boolean; [k: string]: any
}
export interface Marker { time: number; position: 'aboveBar' | 'belowBar' | 'inBar'; shape: 'arrowUp' | 'arrowDown' | 'circle' | 'square'; color?: string; text?: string; [k: string]: any }
/** What calc returns: one array per output key, plus markers, barColors (null = normal), colors (histogram), breaks,
 *  volumeProfile / sessionProfile (vpvr / svp parameters), extendBars, heatmap / liqmap / smcliq / bigTrades (order flow
 *  layers' parameters), seriesColors (Pine per-bar colours by output), pending (a Pine script still running: wait for
 *  'charts.pineReady'), error. */
export interface IndResult {
  [key: string]: any
  markers?: Marker[]; barColors?: (string | null)[]; colors?: (string | null)[]; breaks?: boolean[]
  volumeProfile?: { rows: number; width: number; valueArea: number }; sessionProfile?: { period: string; rows: number; width: number; valueArea: number }
  seriesColors?: Record<string, (string | null)[]>; extendBars?: number; pending?: boolean; error?: string
}

/** Bars given, or loaded by the provider chain. */
/** Bars given: `symbol` (optional) is the market they are of, for its trading days (VWAP, pivots) and Pine's syminfo. */
export type BarsSource = { bars: Bar[]; symbol?: string } | { symbol: string; tf: string; limit?: number }

// tester
export interface Rule { left: any; op: '>' | '<' | '>=' | '<=' | 'crossesAbove' | 'crossesBelow' | 'crosses'; right: any }
/** A rule strategy (the tester's "Edit as JSON"): see core/backtest.rs for every field and its default. */
export interface Strategy {
  name?: string; indicators?: Record<string, { id: string; params?: Record<string, any>; output?: string }>
  entryLong?: Rule[]; exitLong?: Rule[]; entryShort?: Rule[]; exitShort?: Rule[]; exitMatch?: 'all' | 'any'; maxBarsInTrade?: number
  stopLossPct?: number; takeProfitPct?: number; trailingStopPct?: number; initialCapital?: number; positionPct?: number
  feePct?: number; slippagePct?: number; spreadPct?: number; intrabar?: 'worst' | 'ohlc' | 'magnifier'; [k: string]: any
}
export interface Trade { side: 'long' | 'short'; entryTime: number; exitTime: number; entryPrice: number; exitPrice: number; qty: number; pnl: number; pnlPct: number; bars: number; entryReason: string; exitReason: string }
export interface Stats {
  netProfit: Num; netProfitPct: Num; buyHoldPct: Num; cagrPct: Num; totalTrades: number; winRatePct: Num; profitFactor: Num; maxDrawdownPct: Num
  avgTradePct: Num; avgWinPct: Num; avgLossPct: Num; largestWin: Num; largestLoss: Num; sharpe: Num; sortino: Num; exposurePct: Num
  feesAndSlippage: string; fills?: string; intrabarCovered?: number
}
export interface Gate { key: 'wf' | 'pbo' | 'dsr' | 'cost' | 'robust' | 'pbo_tries'; label: string; value: string; pass: boolean }
export interface QuantChecks {
  base: { sharpe: Num; netPct: Num; trades: number }
  variants: { values: number[]; isBase: boolean; sharpe: Num; netPct: Num; trades: number }[]
  tunables: { label: string; base: number; values: number[] }[]
  walkForward: null | { folds: { from: number; to: number; chosen: number[]; testSharpe: Num; testReturnPct: Num }[]; oosSharpe: Num; isSharpe: Num; efficiency: Num; positiveFolds: number }
  pbo: null | { pbo: number; splits: number }; psr: Num; dsr: Num; sr0: Num; trials: number; costStress: Num
  robustness: null | { share: number; params: { label: string; values: number[]; base: number }[] }
  monteCarlo: null | { runs: number; p5: Num; p50: Num; p95: Num; ddP50: Num; ddP95: Num; lossProb: Num }
  gates: Gate[]; passed: number
}
export interface BacktestResult {
  trades: Trade[]; equity: { time: number; value: Num }[]; stats: Stats; csv: string
  candles?: { symbol: string; tf: string; provider: string; notes: string[]; bars: number }
  quantChecks?: QuantChecks
  /** the run written to the trial registry (opts.record): the line under the result; null when nothing was written */
  trial?: TrialLine | null
}
/** Charts › Tester: where a run comes from, for the trial registry (trials.sqlite, shared with the agents and ML). */
export interface TrialRecord { symbol: string; tf: string; market?: string; replay?: boolean; dataNote?: string; pineFile?: string }
/** Distinct setups tried on this market and timeframe (by the user, by the agents) and the best one's deflated Sharpe. */
export interface TrialLine { family: string; config: string; tried: number; triedUser: number; triedAgents: number; bestDsr: number | null; bestIsThis: boolean }
export interface Seasonals {
  years: { year: number; points: { doy: number; pct: Num }[]; total: Num; complete: boolean }[]
  monthly: { year: number; months: Num[]; total: Num }[]
  average: { doy: number; pct: Num }[]
  monthAvg: ({ avg: Num; upPct: Num; n: number } | null)[]
  completeYears: number
}
export interface ScanRow { symbol: string; pass?: boolean; passes?: boolean[]; close?: Num; error?: string }

// alerts
export interface Alert {
  id: string; symbol: string; watchlist?: string; tf: string; left?: any; op?: string; right?: any; conditions?: Rule[]; match: 'all' | 'any'
  indicators: Record<string, any>; trigger: 'once' | 'oncePerBar' | 'oncePerBarClose'; webhook: string; message: string; active: boolean
  createdAt: string; lastBar: number | null; lastBars?: Record<string, number>; fired: number; lastFiredAt?: string; error?: string; loadError?: string
}
export interface AlertEvent { id: string; alertId: string; symbol: string; tf: string; text: string; price: number; barTime: number; at: string; webhook?: string }

// custom indicators, Pine, imports
export interface CustomFile { file: string; id: string; mtime: number; error: string | null }
export interface PinePlot { key: string; title: string; options: Record<string, any>; values: Num[]; colors: string[]; points: any[] }
export interface PineRun { error: string; plots: PinePlot[]; indicator: Record<string, any>; drawings: Record<string, any>; strategy: Record<string, any>; log: string[]; ms: number; stopped: boolean }
export interface PineScript { error: string; declaration: string; inputs: any[] }
export interface PineStrategy { error: string; result: { trades: Trade[]; equity: { time: number; value: Num }[]; stats: Stats }; config: Record<string, any>; totals: Record<string, any>; log: string[]; ms: number }
export interface ImportSummary { name: string; symbol: string; bars?: number; tf?: string; from?: number; to?: number; skipped?: number; error?: string }
export interface SignalImport { ok: true; name: string; id: string; file: string; rows: number; changes: number; from: number; to: number; strategy: Strategy }

// ------------------------------------------------------------------------------------------------ indicators
/** Every definition (built-ins in the JS order, then custom ones). Refresh on 'charts.customChanged'. */
export const indicators = () => call<IndicatorDef[]>('charts.indicators')
export const indicatorDefaults = (id: string) => call<Record<string, any>>('charts.indicatorDefaults', { id })
/** One indicator on bars (params over the defaults). chart: true when computing for a chart: a Pine script then answers at
 *  once ({pending: true} or its last result) and sends 'charts.pineReady' when done. chartSymbol: Pine's syminfo.tickerid. */
export const compute = (id: string, src: BarsSource, params: Record<string, any> = {}, opts: { chart?: boolean; chartSymbol?: string } = {}) =>
  call<IndResult>('charts.compute', { id, params, ...src, ...opts })
/** Several indicators on the same bars in one call: { key: result }. */
export const computeMany = (items: { key: string; id: string; params?: Record<string, any> }[], src: BarsSource, opts: { chart?: boolean; chartSymbol?: string; keep?: { key: string; base: number; ver: number; from: number } } = {}) =>
  call<Record<string, IndResult>>('charts.computeMany', { items, ...src, ...opts })
/** The format check's structural problems of a definition object (no calc run). */
export const validateIndicator = (def: Record<string, any>) => call<string[]>('charts.validateIndicator', def)

// ------------------------------------------------------------------------------------------------ market data
/** Bars through the provider chain (same chains, order, notes and cache as quant-terminal). limit 10..20000 (1500). */
export const candles = (symbol: string, tf: string, limit = 1500) => call<Candles>('charts.candles', { symbol, tf, limit })
export const resolve = (symbol: string) => call<Symbol>('charts.resolve', { symbol })
export const parseSpread = (symbol: string) => call<{ a: string; op: string; b: string } | null>('charts.parseSpread', { symbol })
/** Up to 30 matches: your files, OANDA, futures, metals, Binance (+ Coinbase, Kraken, perpetual), forex, Nasdaq, Yahoo. */
export const search = (q: string) => call<SearchHit[]>('charts.search', { q })
/** Latest price, day change and volume: { "BINANCE:BTCUSDT": Quote, … } (up to 200). */
export const quotes = (symbols: string[]) => call<Record<string, Quote>>('charts.quotes', { symbols })
/** Live bid and ask (crypto exchanges only), for the tester's spread setting. */
export const spread = (symbol: string) => call<SpreadQuote>('charts.spread', { symbol })
export const screener = (universe: 'crypto' | 'stocks' | 'etf') => call<ScreenerRow[]>('charts.screener', { universe })
export const calendar = () => call<CalendarEvent[]>('charts.calendar')
export const earnings = (days = 5) => call<Earning[]>('charts.earnings', { days })
export const dividends = (days = 5) => call<Dividend[]>('charts.dividends', { days })
export const news = (symbol: string) => call<News>('charts.news', { symbol })
export const financials = (symbol: string, frequency: 'annual' | 'quarterly' = 'annual') => call<Financials>('charts.financials', { symbol, frequency })
/** Asks every source now: { name: { ok, ms, error } }. */
export const probe = () => call<Record<string, { ok: boolean; ms?: number; error?: string }>>('charts.probe')
export const health = () => call<{ providers: Record<string, { ok: boolean; at: string; error?: string }>; feeds: string[]; yahoo: boolean; apiPort: number; futures: { root: string; name: string; yahoo: string }[]; pinets: string }>('charts.health')
/** Live bars of chart `id` pushed as 'charts.live' until liveStop(id). provider: the loaded Candles.provider (a socket
 *  only for "Binance" / "Binance futures"; else polling every 3 s / 10 s). Stop on hide or symbol change. */
export const liveStart = (id: string, symbol: string, tf: string, provider: string) => call<void>('charts.liveStart', { id, symbol, tf, provider })
export const liveStop = (id: string) => call<void>('charts.liveStop', { id })

// ------------------------------------------------------------------------------------------------ series transforms
export interface Transformed { bars: Bar[]; box?: Num; range?: Num; reversal?: Num; colors?: string[]; boxes?: number[]; dirs?: number[] }
/** Chart types: heikinAshi, renko (box 0 = ATR 14), lineBreak (lines 3), rangeBars (range 0 = ATR), kagi (reversal 0 = ATR),
 *  pointFigure (box, reversal 3), resample (tf). Bricks have volume null. */
export const transform = (kind: 'heikinAshi' | 'renko' | 'lineBreak' | 'rangeBars' | 'kagi' | 'pointFigure' | 'resample', bars: Bar[], opts: { box?: number; range?: number; reversal?: number; lines?: number; tf?: string } = {}) =>
  call<Transformed>('charts.transform', { kind, bars, ...opts })
export const parseTf = (tf: string) => call<{ n: number; unit: string; seconds: number }>('charts.parseTf', { tf })
/** The chart's CSV export (time, iso, open, high, low, close, volume, extra columns), byte for byte as quant-terminal. */
export const csv = (bars: Bar[], columns: Record<string, Num[]> = {}) => call<string>('charts.csv', { bars, columns })

// ------------------------------------------------------------------------------------------------ tester
/** A backtest (+ CSV of the trades; + the quant checks when quantChecks). strategyText: the JSON text as typed (its
 *  indicators' order picks the tunables). subBars: lower-timeframe bars for intrabar 'magnifier' (see magnifierTf). */
export const backtest = (src: BarsSource, strategy: Strategy, opts: { quantChecks?: boolean; strategyText?: string; subBars?: Bar[]; mcRuns?: number; record?: TrialRecord } = {}) =>
  call<BacktestResult>('charts.backtest', { ...src, strategy, ...opts })
/** family / config: a recorded run's (its `trial`), so every other strategy tried on the same data counts. A newer
 *  quant-checks run (rule or Pine) stops this one: it then answers { cancelled: true }. */
export const quantChecks = (src: BarsSource, strategy: Strategy, opts: { strategyText?: string; subBars?: Bar[]; mcRuns?: number; family?: string; config?: string } = {}) =>
  call<QuantChecks & { cancelled?: boolean }>('charts.quantChecks', { ...src, strategy, ...opts })
/** Stops the quant checks still running. */
export const quantChecksCancel = () => call<null>('charts.quantChecks.cancel')
/** The /api/backtest route itself ({ symbol, tf, limit, strategy, quantChecks, equity }). */
export const backtestApi = (body: Record<string, any>) => call<any>('charts.backtestApi', body)
export const exampleStrategies = () => call<{ name: string; strategy: Strategy }[]>('charts.exampleStrategies')
export const magnifierTf = (tfSeconds: number, spanSeconds: number, max = 20000) => call<{ tf: string; seconds: number } | null>('charts.magnifierTf', { tfSeconds, spanSeconds, max })
export const seasonals = (src: BarsSource) => call<Seasonals>('charts.seasonals', src)
/** Rules on the latest bar of up to 150 symbols, 4 at a time. */
export const scan = (symbols: string[], tf: string, indicators: Record<string, any>, rules: Rule[]) => call<ScanRow[]>('charts.scan', { symbols, tf, indicators, rules })
/** The bar indexes where one rule holds (rule builder preview). */
export const scanRule = (bars: Bar[], indicators: Record<string, any>, rule: Rule) => call<number[]>('charts.scanRule', { bars, indicators, rule })

// ------------------------------------------------------------------------------------------------ store (state.json)
/** state.json: layouts, watchlists, drawings, paper account… exactly as the Qt Charts tab saves them. */
export const stateGet = () => call<Record<string, any>>('charts.stateGet')
/** { ...state, ...patch } written back (atomic); a broken state.json is kept aside, never merged into. */
export const statePut = (patch: Record<string, any>) => call<{ ok: true }>('charts.statePut', { patch })
/** Another JSON file of the charts folder (name without .json: letters, digits, - and _). */
export const storeRead = (name: string) => call<{ value: any; state: 'ok' | 'missing' | 'unreadable' | 'unparsable' }>('charts.storeRead', { name })
export const storeWrite = (name: string, value: any) => call<{ ok: true }>('charts.storeWrite', { name, value })

// ------------------------------------------------------------------------------------------------ alerts
export const alertsList = () => call<Alert[]>('charts.alerts.list')
/** The last 500 times an alert fired, newest first. */
export const alertsLog = () => call<AlertEvent[]>('charts.alerts.log')
/** POST /api/alerts body (symbol or watchlist, tf, conditions ≤ 5, match, indicators, trigger, webhook, message). */
export const alertAdd = (alert: Partial<Alert>) => call<Alert>('charts.alerts.add', { alert })
export const alertUpdate = (id: string, patch: Partial<Alert>) => call<Alert>('charts.alerts.update', { id, patch })
export const alertRemove = (id: string) => call<{ ok: true }>('charts.alerts.remove', { id })
/** Checks every alert now (answers when the check is done). Alerts run every 15 s anyway, tab open or not. */
export const alertsCheck = () => call<{ ok: true }>('charts.alerts.check')
/** null when fine, else the message (as the API's 400). */
export const alertValidate = (alert: Partial<Alert>) => call<string | null>('charts.alerts.validate', { alert })
export const alertDescribe = (alert: Partial<Alert>) => call<string>('charts.alerts.describe', { alert })
export const webhookTest = (url: string) => call<{ ok?: boolean; status?: number; error?: string }>('charts.alerts.webhookTest', { url })

// ------------------------------------------------------------------------------------------------ custom indicators, Pine
export const customList = () => call<CustomFile[]>('charts.custom.list')
export const customRead = (file: string) => call<string | null>('charts.custom.read', { file })
/** POST /api/custom: { status 200, body {ok, file, id} } or { status 400, body {error, file?} }. JS (export default) or Pine. */
export const customSave = (name: string, code: string) => call<{ status: number; body: { ok?: true; file?: string; id?: string; error?: string } }>('charts.custom.save', { name, code })
export const customDelete = (file: string) => call<{ ok: true }>('charts.custom.delete', { file })
/** The problems of a JS source without saving ([] = it would load). */
export const customCheck = (code: string, name = 'check.js') => call<string[]>('charts.custom.check', { code, name })
/** Reloads one file (its error, '' = ok) or every file (the list). */
export const customReload = (file?: string) => call<string | CustomFile[]>('charts.custom.reload', { file: file ?? '' })
/** The editor's starting points: docs/charts/indicator-template.js, alert-example.js, quant-terminal's example. */
export const customTemplate = () => call<{ template: string; alertExample: string; example: string }>('charts.custom.template')
export const pineDescribe = (code: string) => call<PineScript>('charts.pine.describe', { code })
/** '' = the script would load as an indicator, else why not. */
export const pineCheck = (code: string) => call<string>('charts.pine.check', { code })
export const pineIsStrategy = (code: string) => call<boolean>('charts.pine.isStrategy', { code })
export interface PineOpts { inputs?: Record<string, any>; props?: Record<string, any>; timeframe?: string; timezone?: string; chartSymbol?: string; timeoutMs?: number }
export const pineRun = (source: string, src: BarsSource, opts: PineOpts = {}) => call<PineRun>('charts.pine.run', { source, ...src, ...opts })
export const pineStrategy = (source: string, src: BarsSource, opts: PineOpts & { record?: TrialRecord } = {}) => call<PineStrategy & { trial?: TrialLine | null }>('charts.pine.strategy', { source, ...src, ...opts })
export const pineQuantChecks = (source: string, src: BarsSource, opts: PineOpts & { mcRuns?: number; family?: string; config?: string } = {}) =>
  call<{ error: string; checks: QuantChecks | null; runs: number; seconds: number; cancelled: boolean }>('charts.pine.quantChecks', { source, ...src, ...opts })

// ------------------------------------------------------------------------------------------------ imports, local API
export const importsList = () => call<ImportSummary[]>('charts.imports.list')
/** An OHLCV CSV → imports/<NAME>.csv, charted as CSV:NAME. */
export const importBars = (name: string, text: string) => call<ImportSummary>('charts.imports.bars', { name, text })
/** A time,position CSV → custom/signal-<name>.js and the strategy that trades it. */
export const importSignal = (name: string, text: string) => call<SignalImport>('charts.imports.signal', { name, text })
/** The local HTTP API (docs/charts/api.md): its port (0 = off) and whether this instance checks the alerts. */
export const apiInfo = () => call<{ port: number; url: string; checker: boolean }>('charts.apiInfo')

// ------------------------------------------------------------------------------------------------ order flow
// Binance trades (spot BINANCE:X, perpetual BINANCE:X.P) for the footprint chart type and the Big Trades indicator.
// flowOpen(id) per chart that needs them (one stream per market however many charts), flowClose(id) on hide or symbol
// change; ask footprint / bigTrades again on 'charts.flow' (at most every 100 ms) for the bars on screen.
export interface FlowStatus {
  ready: boolean; feed: 'closed' | 'connecting' | 'open'; reconnects: number; historyDone: boolean; budget: number; liveTrades: number
  approximate: boolean; error: string; tick: number | null; trades: number; missing: number; coveredFromMs: number; lastMs: number
}
export interface FlowEvent { symbol: string; market: string; appended: boolean; history: boolean; status: FlowStatus }
/** rows: [price of the row's lowest tick, bid, ask, flags (1 buy imbalance, 2 sell imbalance, 4 POC)]. */
export interface FootprintBar {
  time: number; open: number; high: number; low: number; close: number; volume: number; delta: number; bidVolume: number; askVolume: number
  trades: number; approxTrades: number; partial: boolean; stored?: boolean; poc: number; maxRowVolume: number; maxAbsRowDelta: number
  rows: [number, number, number, number][]; stacks: { fromRow: number; toRow: number; side: 'buy' | 'sell' }[]
}
/** stored: the bar comes from Data › Technical data's stored footprint (1 bp levels); storedFrom: its first day (Unix s);
 *  storedPending: more stored days to read (ask again). */
export interface Footprint { ready: boolean; tick?: number; rowPrice?: number; candles: FootprintBar[]; status: FlowStatus | null; storedFrom?: number; storedPending?: boolean }
/** The pane's cfg.footprint: { mode, rows (0 = Auto), ratio, minVolume, stack, poc, totals, buyColor, sellColor, pocColor }. */
export interface FootprintSettings { mode?: 'bidask' | 'delta' | 'profile'; rows?: number; ratio?: number; minVolume?: number; stack?: number; [k: string]: any }
export interface Bubble { startMs: number; endMs: number; side: 'buy' | 'sell' | 'unknown'; volume: number; price: number; minPrice: number; maxPrice: number; executions: number; firstId: number; lastId: number; approximate: boolean; threshold: number }
export interface BigTrades { ready: boolean; bubbles: Bubble[]; status: FlowStatus | null; samples?: number; current?: { threshold: number | null; percentileValue: number; factor: number; warm: boolean } }
export const flowOpen = (id: string, symbol: string, budget?: number) => call<FlowStatus | null>('charts.flow.open', { id, symbol, budget })
export const flowClose = (id: string) => call<void>('charts.flow.close', { id })
export const flowStatus = (symbol: string) => call<FlowStatus | null>('charts.flow.status', { symbol })
/** Bars of `tf` with time in [from, to] (Unix s; to 0 = the latest). groupTicks: ticks per row for the zoom when rows is Auto;
 *  mid: the price in the middle of the chart (stored bars' rows are never finer than one basis-point level there). */
export const flowFootprint = (symbol: string, tf: string, from: number, to: number, settings: FootprintSettings = {}, groupTicks?: number, mid?: number) =>
  call<Footprint>('charts.flow.footprint', { symbol, tf, from, to, settings, groupTicks, mid })
/** inputs: the `bigTrades` object of compute('bigtrades') (mode, percentile, window, volatility, min, max, aggWindow, aggPrice,
 *  alert, alertFactor). Bubbles whose start is in [fromMs, toMs) (toMs 0 = no end). */
export const flowBigTrades = (symbol: string, inputs: Record<string, any>, fromMs = 0, toMs = 0) => call<BigTrades>('charts.flow.bigTrades', { symbol, inputs, fromMs, toMs })
/** The tape after trade id `after` (newest `max` kept): [id, timeMs, price, qty, side (1 buy, -1 sell, 0 unknown)]. */
export const flowTrades = (symbol: string, after = -1, max = 1000) => call<[number, number, number, number, number][]>('charts.flow.trades', { symbol, after, max })

// ------------------------------------------------------------------------------------------------ order book, liquidations, SMC
/** Chart `id` holds the market's depth stream (record: 1 s columns written to <data>/charts/depth, keepDays). */
export const heatmapOpen = (id: string, symbol: string, record = true, keepDays = 7) => call<null>('charts.heatmap.open', { id, symbol, record, keepDays })
export const heatmapClose = (id: string) => call<null>('charts.heatmap.close', { id })
/** The live order book (memory only unless record): `owner` holds the market's depth stream until depthRelease(owner).
 *  Data › Technical data's live book and the AI's order book tool use it. */
export interface DepthStatus {
  kept: boolean; ready?: boolean; synced?: boolean; feed?: 'open' | 'connecting' | 'closed'; error?: string; events?: number; snapshots?: number
  resyncs?: number; bookLevels?: number; bestBid?: number | null; bestAsk?: number | null; recording?: boolean; keepDays?: number
  bands?: number; bandsFromMs?: number | null; bandsToMs?: number | null; liveColumns?: number; liveFromMs?: number | null; holders?: string[]
}
/** depth: cumulative base-asset depth from the mid, −5 −4 −3 −2 −1 −0.2 % (bids) then +0.2 +1 … +5 % (asks); null = no book.
 *  coverBid / coverAsk: % from the mid the REST snapshot reached (bands beyond may be short; 0 = unknown). */
export interface BookBands { timeMs: number; bestBid: number; bestAsk: number; mid: number; depth: (number | null)[]; coverBid: number; coverAsk: number }
export interface BookWall { side: 'ask' | 'bid'; price: number; distancePct: number; qty: number; stoodPct: number | null }
export const depthHold = (owner: string, symbol: string, record = false, keepDays = 7) => call<DepthStatus>('charts.depth.hold', { owner, symbol, record, keepDays })
export const depthRelease = (owner: string) => call<null>('charts.depth.release', { owner })
export const depthStatus = (symbol: string) => call<DepthStatus>('charts.depth.status', { symbol })
/** The bands from sinceMs on, one every stepS seconds (the newest always), the newest `max` (0 = all; 24 h kept). */
export const depthBands = (symbol: string, sinceMs = 0, stepS = 1, max = 0) => call<{ kept: boolean; percents: number[]; bands: BookBands[] }>('charts.depth.bands', { symbol, sinceMs, stepS, max })
/** The 5 largest resting rows each side within ±0.5 % (asks first), and the share of the last 10 minutes each stood. */
export const depthWalls = (symbol: string) => call<{ ok: boolean; error?: string; rowPrice?: number; mid?: number; spanS?: number; walls?: BookWall[] }>('charts.depth.walls', { symbol })
/** The heatmap of the area on screen: xTimes (W + 1 ms), prices (H + 1, from the top), inputs, cutoffMs, from (0 = full;
 *  else the newest columns, with low / high given) → { ready, status, w, h, from, low, high, newest, idx (base64, a byte a
 *  pixel), colours (256 ARGB), bid, ask }. */
export const heatmapFrame = (args: Record<string, any>) => call<any>('charts.heatmap.frame', args)
/** The liquidation heatmap: { symbol, tfSeconds, bars, inputs, fromTime, toTime, priceLo, priceHi, rowsOut } →
 *  { ready, status, t0, t1, priceLo, priceHi, cols, rows, idx (base64), colours }. */
export const liqmapFrame = (args: Record<string, any>) => call<any>('charts.liqmap.frame', args)
/** Structural liquidity levels (smcliq) on these bars: { levels: [{ id, side, kind, label, price, zoneLow, zoneHigh,
 *  fromTime, members, tests, swept, sweptTime, sweptBar, score, dashed, thick }], bars, closed, htf }. */
export const smcLevels = (bars: Bar[], inputs: Record<string, any>, tfSeconds: number) => call<{ levels: any[]; bars: number; closed: number; htf: number }>('charts.smc.levels', { bars, inputs, tfSeconds })
