// Typed wrappers of the positioning domain's RPC methods (Rust: crates/dw-positioning). Retail sentiment (Myfxbook),
// CFTC Commitments of Traders, composite risk appetite.
//   const st = await retail.state()          // re-read on the 'retail' event
//   const h = await cot.history('EUR')       // weeks oldest first
//   const r = await risk.index()             // re-read on the 'risk' event (or poll)
import { call } from '../core/ipc'
import type { Bar } from './analytics'

// ------------------------------------------------------------------------------------------------ retail (Myfxbook)
export interface RetailSymbol {
  name: string; display: string; group: 'FX' | 'Commodities' | 'Crypto' | 'Indices' | 'Other'
  longPct: number | null; shortPct: number | null; longVolume: number | null; shortVolume: number | null
  longPositions: number | null; shortPositions: number | null; totalPositions: number | null
  avgLong: number | null; avgShort: number | null
}
export type RetailConn = 'notConnected' | 'loggingIn' | 'connected' | 'expired' | 'error'
export interface RetailState {
  state: RetailConn; message: string; fixture: boolean; email: string
  lastRequest: string | null; nextAllowed: string
  /** time of the latest snapshot (null: no data) */
  time: string | null; symbols: RetailSymbol[]
  recordings: number; firstRecording: string | null
  /** per symbol: the recording closest to 24 h before the latest snapshot (± 3 h) */
  dayAgo: Record<string, { longPct: number | null; time: string }>
}
export interface RetailPoint { time: string; symbol: Omit<RetailSymbol, 'display' | 'group'> }
export const retail = {
  state: () => call<RetailState>('retail.state'),
  /** One symbol in every recording of the last 60 days (oldest first). */
  history: (symbol: string) => call<RetailPoint[]>('retail.history', { symbol }),
  /** The password is used for this call only: never stored. */
  login: (email: string, password: string) => call<void>('retail.login', { email, password }),
  logout: () => call<void>('retail.logout'),
  refresh: () => call<void>('retail.refresh'),
  /** Poll (at most every 30 min) only while some owner shows the data. */
  setActive: (owner: string, active: boolean) => call<void>('retail.setActive', { owner, active }),
}
/** Retail / COT long-short status from the long %: ≥65 crowded, >50 leaning, =50 balanced (rounded). */
export type Status = 'CrowdedLong' | 'LeaningLong' | 'Balanced' | 'LeaningShort' | 'CrowdedShort'
export function statusOf(longPct: number | null | undefined): Status {
  if (longPct == null || !Number.isFinite(longPct)) return 'Balanced'
  const v = Math.round(longPct)
  return v >= 65 ? 'CrowdedLong' : v > 50 ? 'LeaningLong' : v === 50 ? 'Balanced' : v > 35 ? 'LeaningShort' : 'CrowdedShort'
}

// ------------------------------------------------------------------------------------------------ COT (CFTC)
export interface CotSide { pos: number | null; chg: number | null; pctOi: number | null; traders: number | null }
export interface CotCategory { name: string; lng: CotSide; sht: CotSide; spread: number | null }
export interface CotWeek {
  date: string; oi: number | null; oiChg: number | null; traders: number | null; released: string | null
  /** Commercials, Large Speculators, Total Reportable, Small Traders */
  legacy: CotCategory[]
  /** TFF or Disaggregated (6 rows; index 5 = Nonreportable), empty when missing that week */
  second: CotCategory[]
}
export interface CotMarket {
  id: string; label: string; assetClass: 'fx' | 'commodities' | 'indices'; code: string; contract: string
  shortName: string; futures: string; flagCode: string; second: 'tff' | 'disaggregated'
}
export interface CotHistory {
  market: CotMarket; weeks: CotWeek[]; error: string; warning: string; stale: boolean; fetched: string | null
  secondName: 'TFF' | 'DISAGGREGATED'; secondNames: string[]
}
export interface CotPrice { bars: Bar[]; decimals: number; note: string; timezone: string; error: string }
export const cot = {
  markets: (assetClass?: string) => call<CotMarket[]>('cot.markets', { assetClass }),
  /** 5 years of weekly reports (deep: everything since 1986); paced to the CFTC's Friday publication. */
  history: (id: string, deep = false) => call<CotHistory>('cot.history', { id, deep }),
  cached: (id: string) => call<CotHistory | null>('cot.cached', { id }),
  /** True when history(id) would go to the CFTC now. */
  due: (id: string) => call<boolean>('cot.due', { id }),
  marketForSymbol: (symbol: string) => call<CotMarket | null>('cot.marketForSymbol', { symbol }),
  /** Price panel: the future (1 y daily), or for FX the unweighted currency index (`index`). */
  price: (id: string, index: boolean) => call<CotPrice>('cot.price', { id, index }),
}
export const catNet = (c: CotCategory | undefined) => (c && c.lng.pos != null && c.sht.pos != null ? c.lng.pos - c.sht.pos : null)
export function catLongPct(c: CotCategory | undefined): number | null {
  if (!c || c.lng.pos == null || c.sht.pos == null) return null
  const t = c.lng.pos + c.sht.pos
  return t > 0 ? (c.lng.pos / t) * 100 : null
}
/** (long − short) / (long + short) in %. */
export function catNetPct(c: CotCategory | undefined): number | null {
  if (!c || c.lng.pos == null || c.sht.pos == null) return null
  const t = c.lng.pos + c.sht.pos
  return t > 0 ? ((c.lng.pos - c.sht.pos) / t) * 100 : null
}
export function netSeries(h: CotHistory, second: boolean, idx: number, n = 0): (number | null)[] {
  const ws = n > 0 ? h.weeks.slice(Math.max(0, h.weeks.length - n)) : h.weeks
  return ws.map((w) => catNet((second ? w.second : w.legacy)[idx]))
}
/** Position of the latest net within the min..max of the last n weekly nets, 0..100 (null if flat / missing). */
export function rangePosition(h: CotHistory, second: boolean, idx: number, n = 52): number | null {
  const s = netSeries(h, second, idx, n)
  const last = s[s.length - 1]
  if (last == null) return null
  let lo = Infinity, hi = -Infinity
  for (const v of s) if (v != null) { lo = Math.min(lo, v); hi = Math.max(hi, v) }
  return hi > lo ? ((last - lo) / (hi - lo)) * 100 : null
}

// ------------------------------------------------------------------------------------------------ risk index
export interface RiskComponent { id: string; name: string; description: string; raw: number | null; rawText: string; percentile: number | null }
export interface RiskData {
  components: RiskComponent[]; dates: string[]; composite: (number | null)[]; value: number | null
  weekAgo: number | null; monthAgo: number | null; available: number
  spxDates: string[]; spx: number[]; vixDates: string[]; vix: number[]
  updated: string | null; error: string; zone: number; zoneLabel: string
}
export const risk = {
  /** Fetches what is older than ttl seconds (default 1800) and recomputes; emits 'risk'. */
  index: (ttl?: number) => call<RiskData>('risk.index', { ttl }),
  current: () => call<RiskData | null>('risk.current'),
  inputs: () => call<string[]>('risk.inputs'),
}
/** The risk regime bias (crates/dw-positioning/src/regime.rs): which majors the regime favours, from each one's
 *  measured sensitivity to the composite (a year of 5-day changes). */
export interface RegimeRow { ccy: string; /** −1…+1 */ correlation: number | null; /** strength move for +10 pts, % */ beta: number | null
  /** −100 hurt … +100 favoured */ score: number | null; /** "FAVOURED" | "HURT" | "NEUTRAL" | "" */ label: string }
export interface Regime {
  value: number | null; weekAgo: number | null; monthAgo: number | null; zone: number; zoneLabel: string
  /** "RISING" | "FALLING" | "STEADY" | "" */ trend: string; level: number | null; trendScore: number | null; /** −1…+1 */ signal: number | null
  rows: RegimeRow[]; samples: number; dates: string[]; composite: (number | null)[]; updated: string | null; error: string
}
export const riskRegime = (ttl?: number) => call<Regime>('risk.regime', { ttl })

/** 0 EXTREME OFF (<20), 1 RISK-OFF (<40), 2 NEUTRAL, 3 RISK-ON (60–79), 4 EXTREME ON. */
export function riskZone(v: number | null | undefined): number {
  if (v == null || !Number.isFinite(v)) return 2
  return v < 20 ? 0 : v < 40 ? 1 : v < 60 ? 2 : v < 80 ? 3 : 4
}
export const RISK_ZONE_LABELS = ['EXTREME OFF', 'RISK-OFF', 'NEUTRAL', 'RISK-ON', 'EXTREME ON']   // context "positioning"
