// dw-market: instruments, quotes, candles. (Live quotes in components: useQuotes from core/quotes.)
import { call } from '../core/ipc'
export type { Quote, Instrument } from '../core/quotes'
export { instruments } from '../core/quotes'

export interface Bar { t: number; o: number; h: number; l: number; c: number; v: number }
export interface Series { symbol: string; interval: string; range: string; bars: Bar[]; error: string; stale: boolean; timezone: string }

/** interval: 1m 2m 5m 15m 30m 60m 1h 90m 1d 5d 1wk 1mo 3mo; range: 1d 5d 1mo 3mo 6mo 1y 2y 5y 10y ytd max. */
export const candles = (symbol: string, interval: string, range: string, ttl?: number) => call<Series>('candles.get', { symbol, interval, range, ttl })
export const candlesBetween = (symbol: string, interval: string, from: number, to: number) => call<Series>('candles.between', { symbol, interval, from, to })
export const quotesNow = (symbols: string[]) => call<import('../core/quotes').Quote[]>('quotes.get', { symbols })
