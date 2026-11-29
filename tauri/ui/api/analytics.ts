// Typed wrappers of the analytics engine (Rust: crates/dw-market-tab): the Technical Heatmap's reads and scanner,
// liquidity pools / sweeps / stop-run / session extremes. Rules: see the Rust module docs (same as the Qt pages' footnotes).
//   technical.start(); on('technical', e => …)   // {index, item} per read, {done, total, running} for progress
import { call } from '../core/ipc'
import type { Instrument } from '../core/quotes'

export interface Bar { t: number; o: number; h: number; l: number; c: number; v: number }
export interface Series { symbol: string; interval: string; range: string; bars: Bar[]; error: string; stale: boolean; timezone: string }

export type Lean = 'Neutral' | 'Bull' | 'Bear'
export interface LiquidityRead { state: 'None' | 'PoolAbove' | 'PoolBelow' | 'NearPool' | 'RecentlySwept'; distPct: number | null; closeness: number; untested: number; total: number }
export interface TechRead {
  ok: boolean; error: string; last: number | null; lastTime: number
  ema20: number | null; ema50: number | null; trendPct: number | null; trendIntensity: number; trend: Lean
  rsi: number | null; roc10: number | null; momentum: 'Neutral' | 'Overbought' | 'Oversold'
  atrPct: number | null; atrPctile: number | null; volAnn: number | null; vol: 'Normal' | 'Low' | 'High'
  volRatio: number | null; volTicker: string; volume: 'NA' | 'Below' | 'Average' | 'Above'
  structure: Lean; liq: LiquidityRead | null
  /** trend, liquidity, structure, volume, volatility, momentum (clockwise from the top), 0..100 */
  radar: number[]
}
export interface ScanItem { ins: Instrument; read: TechRead | null; loaded: boolean; failed: boolean; error: string }
export interface ScanState { items: ScanItem[]; pending: number; requested: number; running: boolean }
export const technical = {
  /** (Re)loads every catalogue instrument's daily candles (+ ETF volume proxies) and computes the reads. */
  start: () => call<void>('technical.start'),
  state: () => call<ScanState>('technical.state'),
  read: (symbol: string) => call<TechRead>('technical.read', { symbol }),
  /** [] → own volume; ['-'] → none (N/A); else the proxy tickers. */
  volumeSources: (symbol: string) => call<string[]>('technical.volumeSources', { symbol }),
  proxies: () => call<string[]>('technical.proxies'),
}

export type PoolSide = 'BuySide' | 'SellSide'
export interface PoolParams { tolPct?: number; fractalOrder?: number; minMembers?: number; reversalBars?: number; atrPeriod?: number }
export interface Pool {
  side: PoolSide; level: number; members: number; firstMember: number; lastMember: number; touches: number
  state: 'Untested' | 'Swept' | 'Broken'; eventIndex: number | null
  reversal: 'None' | 'Pending' | 'Weak' | 'Moderate' | 'Strong'; reversalAtr: number | null; reversalText: string
}
export interface StopRun { level: 'None' | 'Low' | 'Medium' | 'High'; closer: PoolSide; distPct: number | null; distAtr: number | null; poolIndex: number | null; text: string }
export interface SessionRow { name: string; sub: string; high: number | null; low: number | null; summary: boolean }
export interface SessionTable { rows: SessionRow[]; day: string | null; pdh: number | null; pdl: number | null; prevDay: string | null }
export interface LiquidityAnalysis { series: Series; pools: Pool[]; stopRun: StopRun; atr: number | null; last: number | null; sessions: SessionTable | null }
export const liquidity = {
  /** Candles + pools + stop-run (+ session extremes for intraday intervals). */
  analyze: (symbol: string, interval = '1h', range = '1mo', params: PoolParams = {}) =>
    call<LiquidityAnalysis>('liquidity.analyze', { symbol, interval, range, params }),
  pools: (bars: Bar[], params: PoolParams = {}) => call<Pool[]>('liquidity.pools', { bars, params }),
  sessions: (bars: Bar[], today?: string) => call<SessionTable>('liquidity.sessions', { bars, today }),
  read: (bars: Bar[]) => call<LiquidityRead>('liquidity.read', { bars }),
}
