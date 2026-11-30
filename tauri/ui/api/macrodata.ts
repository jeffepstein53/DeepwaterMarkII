// dw-data › macrodata: every economic fact Deepwater records, real or forecast, linked in chains per indicator
// (<data>/macro-data/macro-data.sqlite, the Qt app's database). Filled by the importer from the other domains: policy
// rates (BIS + the eight banks' feeds, decisions, market-implied paths), macro indicators, calendar releases, daily
// prices, banks' forecasts, positioning (COT, retail, risk index).
//   on('macrodata', ({ kind }) => …)   kind: 'changed' (keys), 'monthly' (3D cells rebuilt), 'progress', 'finished'
// For the AI/ML wave: macroChains() then macroFacts({ key }) give a chain's whole history with its revisions (what was
// known at each `recorded` time), macroMonthly() its monthly values and ranks.
import { call } from '../core/ipc'

export type Family = 'rates' | 'macro' | 'calendar' | 'prices' | 'forecasts' | 'positioning'
export type Kind = 'actual' | 'forecast' | 'consensus' | 'implied' | 'price'

export interface Chain {
  id: number
  /** "rate:us", "macro:fr:inflation", "px:EURUSD:close", "fc:ing:EURUSD", "cal:USD|CPI y/y:consensus" */
  key: string
  family: Family; subject: string
  /** English (the page translates it, context "data") */
  indicator: string
  kind: Kind; source: string; unit: string
  /** D W M Q A E */
  freq: string
  /** levels | changes */
  mode: string
  /** forecasts: the chain of the actual values they predict */
  targetChain: string
  count: number; revisions: number
  /** period range, ms UTC (0 = none) */
  first: number; last: number
}
export interface ChainList { chains: Chain[]; facts: number; revisions: number; families: Family[] }

export interface Fact {
  id: number; chain: number; prev: number
  /** the fact it corrects (0 = none) */
  revises: number
  /** ms UTC: the period described (forecasts: when made); target: the period a forecast predicts (0 = none) */
  period: number; target: number
  /** published / observed (0 = unknown); recorded: when Deepwater wrote it */
  at: number; recorded: number
  value: number | null
  /** stored text (decisions: English) and as shown in the interface language */
  text: string; shown: string
  /** import | live */
  origin: string; note: string
}
export interface ChainFacts { chain: Chain | null; facts: Fact[] }

/** Monthly cells of a chain (columnar): rank 0 … 1000 = lowest … highest month of the chain. */
export interface MonthCells { months: number[]; values: (number | null)[]; ranks: number[]; revisions: number[]; counts: number[] }

export interface ImportStatus { running: boolean; status: string; step: number; steps: number; busy: boolean }

export const macroChains = () => call<ChainList>('macrodata.chains')
export const macroFacts = (a: { chain?: number; key?: string }) => call<ChainFacts>('macrodata.facts', a)
/** chains: ids, or family: every chain of a family; neither: every chain. Keyed by chain id. */
export const macroMonthly = (a: { chains?: number[]; family?: Family }) => call<Record<string, MonthCells>>('macrodata.monthly', a)
export const macroStatus = () => call<ImportStatus>('macrodata.status')
/** The import (no-op while running; only the families due). The page starts it when first shown. */
export const macroStart = () => call<void>('macrodata.start')

/** year * 12 + (month - 1) */
export const monthIndex = (d: Date) => d.getUTCFullYear() * 12 + d.getUTCMonth()
export const monthDate = (m: number) => new Date(Date.UTC(Math.floor(m / 12), m % 12, 1))
