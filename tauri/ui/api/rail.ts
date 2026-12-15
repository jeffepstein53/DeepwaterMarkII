// The Rail Freight widget (crates/dw-economy/src/rail): rail freight volume of the main economies at each one's own
// frequency (BTS, Statistics Canada, Eurostat, OECD ITF) and the type of goods carried (STB EP 724, Statistics Canada,
// Eurostat). Values in base units: carloads or units, tonnes, tonne-km. Event `rail` when a background refresh ends.
import { call } from '../core/ipc'

/** (first day of the period "YYYY-MM-DD", value) */
export type RailPoint = [string, number]
export interface RailLine {
  label: string; points: RailPoint[]
  /** the last period, its value, and its change on the same period a year earlier (0.05 = +5%) */
  last: string | null; value: number | null; yoy: number | null
}
export type RailUnit = 'units' | 't' | 'tkm'
export type RailFreq = 'W' | 'M' | 'Q' | 'A'
export interface RailMeasure {
  id: RailUnit; label: string; unit: RailUnit; freq: RailFreq; source: string; adjusted: boolean; lines: RailLine[]
}
export interface RailFamily {
  id: string
  /** the source's own categories in this family (English) */
  members: string[]
  value: number; prev: number | null
  /** share of the window's total (0–1), change on a year earlier (0.05 = +5%) */
  share: number; change: number | null
  spark: RailPoint[]
}
export interface RailGoods {
  source: string; unit: 'carloads' | 't'; freq: RailFreq
  /** periods in the window (13 weeks, 3 months, 1 year), its first and last, and the year earlier's */
  periods: number; from: string; to: string; prevFrom: string | null; prevTo: string | null
  total: number; prevTotal: number | null
  /** largest first */
  families: RailFamily[]
  /** what a sparkline point sums: 4 weeks, a month, a year */
  sparkStep: '4w' | 'm' | 'a'
}
export interface RailCountry {
  code: string; name: string
  /** the first is the one COMPARE uses */
  measures: RailMeasure[]
  goods: RailGoods | null
  /** its breakdown's source ('' when it publishes none) */
  goodsSource: string
}
export interface RailSource { id: string; name: string; okAt: string | null; error: string }
export interface RailFreight {
  countries: RailCountry[]
  /** [id, English name], default order */
  families: [string, string][]
  sources: RailSource[]
  refreshing: boolean
}
export const railFreight = () => call<RailFreight>('rail.freight', {})
