// dw-data › technicaldata: market bars of the recorded pairs (Binance spot, Dukascopy forex majors) on chosen
// timeframes, their indicators (Charts' engine, stored), the footprint / book depth / open interest archives, in
// <data>/technical-data/technical-data.sqlite (the Qt app's database). Collection runs from launch (never in a test
// profile unless DW_TECHNICALDATA_COLLECT=1).
//   on('technicaldata', ({ kind, market, tf }) => …)   kind: 'bars' | 'progress' | 'pairs' | 'paused' | 'archive' | 'live'
// For the AI/ML wave: tdSeries (bars + indicator columns, with each column's scale), tdOrderFlow (the order flow
// features of the covered bars), tdFootprint (recorded 1-minute footprint).
import { call } from '../core/ipc'

export interface SyncState { first: number; last: number; count: number; historyDone: boolean; updated: number; startReq: number }
export interface IndState { last: number; count: number; version: string }
export interface Row {
  market: string; tf: string; seconds: number; state: SyncState; queued: boolean; running: boolean; paused: boolean; cancelled: boolean
  pagesDone: number; error: string; gaps: number; gapsOpen: number
  ind: IndState
  /** holes, missing bars, holes not asked again yet */
  holes: [number, number, number]
  rev: number
}
export interface ArchiveRow {
  market: string; kind: 'spot' | 'perp' | 'depth' | 'oi'; from: string | null; to: string | null
  wanted: number; stored: number; missing: number; unpublished: number; first: string | null; last: string | null
  bytes: number; rows: number; running: boolean; queued: boolean; paused: boolean; current: string | null; error: string
}
export interface IndSpecJson { id: string; params: Record<string, unknown>; running?: boolean; tfs?: number[]; outputs?: string[] }
export interface SpecJson {
  timeframes: number[]; start: number; indicators: IndSpecJson[]; paused?: boolean
  footprint?: { venues: string[]; start: number }; perp?: { depth?: boolean; oi?: boolean }; liveBook?: boolean
}
export interface View {
  pairs: { market: string; label: string }[]
  allPaused: boolean; market: string; spec: SpecJson; forex: boolean; columns: number; warmup: number
  pairPaused: boolean; cancelled: boolean; busy: boolean; paused: boolean; collecting: boolean
  rows: Row[]; archives: ArchiveRow[]; archiveCollecting: boolean; liveStarted: boolean
  jobs: string[]; fileBytes: number; archiveRev: number
}
/** bars: [t, o, h, l, c, v, qv, n, tbv, tbqv]; ind: [t, warm, …values in `columns` order] */
export interface Bars { tf: number; columns: string[]; bars: number[][]; ind: (number | boolean | null)[][]; warmup: number; forex: boolean; rev: number }
export interface Series extends Bars { market: string; scales: { name: string; scale: 'free' | 'price' | 'other'; overlay: boolean }[] }
export interface OrderFlow { market: string; tf: number; available: boolean; columns: string[]; rows: number[][] }

export interface IndCheck { ok: boolean; running: boolean; tfs: number[]; outputs: string[]; ahead: string[]; reason: string }
export interface SpecInfo {
  indicators: { describe: string; columns: string[]; tfs: number[] }[]
  columns: string[]; columnsPerTf: Record<string, number>; deletions: string[]; storedBars: number; storedListing: number; spec: SpecJson
}
export interface SymbolCheck { ok: boolean; already?: boolean; unknown?: boolean; error?: string; symbol?: string; pair?: string; trading?: boolean; listing?: number }
export interface Major { symbol: string; base: string; quote: string; first: string; market: string }

export interface FpStats { levels: number; poc: number; pocVolume: number; vaLow: number; vaHigh: number; buyImbalances: number; sellImbalances: number; buyStacks: number; sellStacks: number }
export interface FpMinute { t: number; open: number; high: number; low: number; close: number; buy: number; sell: number; trades: number; levels: number; stats: FpStats }
export interface FpDayView { days: number[]; day: number; bytes: number; minutes: FpMinute[] }
export interface FpLevels { t?: number; low?: number; high?: number; levels?: number; rows: { price: number; bid: number; ask: number; flags: number; inVa: boolean }[] }
/** samples: [ms, band 0 … 11] (bids −5 … −0.2 %, asks +0.2 … +5 %) */
export interface DepthDayView { days: number[]; day: number; bytes: number; samples: (number | null)[][] }
export interface OiRow { t: number; oi: number | null; oiValue: number | null; topAccounts: number | null; topPositions: number | null; accounts: number | null; takerRatio: number | null }
export interface OiDayView { days: number[]; day: number; rows: OiRow[] }

export const tdView = (market: string) => call<View>('technicaldata.view', { market })
export const tdBars = (market: string, tf: number, limit = 300) => call<Bars>('technicaldata.bars', { market, tf, limit })
export const tdSeries = (a: { market: string; tf: number; from?: number; to?: number; limit?: number }) => call<Series>('technicaldata.series', a)
export const tdOrderFlow = (a: { market: string; tf: number; from?: number; to?: number; limit?: number }) => call<OrderFlow>('technicaldata.orderFlow', a)
export const tdFootprint = (a: { market: string; venue: string; from: number; to: number }) => call<unknown[]>('technicaldata.footprint', a)
export const tdPairSpec = (market: string) => call<SpecJson>('technicaldata.pairSpec', { market })
export const tdStoredMarket = (symbol: string) => call<string>('technicaldata.storedMarket', { symbol })
export const tdSetPaused = (market: string, paused: boolean) => call<void>('technicaldata.setPaused', { market, paused })
export const tdSetAllPaused = (paused: boolean) => call<void>('technicaldata.setAllPaused', { paused })
export const tdCancelPair = (market: string) => call<void>('technicaldata.cancelPair', { market })
export const tdSetPairSpec = (market: string, spec: SpecJson) => call<void>('technicaldata.setPairSpec', { market, spec })
export const tdRemovePair = (market: string) => call<void>('technicaldata.removePair', { market })
export const tdSpecInfo = (market: string, spec: SpecJson) => call<SpecInfo>('technicaldata.specInfo', { market, spec })
export const tdDefaults = () => call<{ crypto: SpecJson; forex: SpecJson }>('technicaldata.defaults')
/** the Charts indicators that can be stored (Charts' own definitions) */
export const tdIndicators = () => call<any[]>('technicaldata.indicators')
export const tdCheck = (id: string, params: Record<string, unknown>, tfs: number[]) => call<IndCheck>('technicaldata.check', { id, params, tfs })
/** recorded: the settings of a pair already recorded (asked all the same, as the Qt dialog does) */
export const tdBinanceSymbol = (symbol: string, recorded = false) => call<SymbolCheck>('technicaldata.binanceSymbol', { symbol, recorded })
export const tdMajors = () => call<Major[]>('technicaldata.majors')
export const tdFootprintDay = (market: string, venue: string, day = 0) => call<FpDayView>('technicaldata.footprintDay', { market, venue, day })
export const tdFootprintLevels = (market: string, venue: string, day: number, t: number) => call<FpLevels>('technicaldata.footprintLevels', { market, venue, day, t })
export const tdDepthDay = (market: string, day = 0) => call<DepthDayView>('technicaldata.depthDay', { market, day })
export const tdOiDay = (market: string, day = 0) => call<OiDayView>('technicaldata.oiDay', { market, day })
/** The live book of a pair's market ("spot" | "perp"): available once Charts' depth stream keeps it; rows: one a second
 *  while synced, oldest first, [ms, band 0 … 11 (bids −5 … −0.2 %, asks +0.2 … +5 %), mid, cover bid %, cover ask %]. */
export interface LiveBook {
  available: boolean; started: boolean; kept: boolean; rows: (number | null)[][]
  synced?: boolean; feed?: string; bookLevels?: number; bestBid?: number | null; bestAsk?: number | null; seconds?: number
}
export const tdLiveBook = (market: string, venue: string) => call<LiveBook>('technicaldata.liveBook', { market, venue })

export const TIMEFRAMES = [
  { name: '1m', seconds: 60 }, { name: '5m', seconds: 300 }, { name: '15m', seconds: 900 }, { name: '1h', seconds: 3600 },
  { name: '4h', seconds: 14400 }, { name: '1D', seconds: 86400 }, { name: '1W', seconds: 604800 },
]
export const binanceSymbol = (market: string) => market.slice(market.indexOf(':') + 1)
