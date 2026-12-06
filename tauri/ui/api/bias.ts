// dw-economy › bias: the economic biases of the Bias widgets (crates/dw-economy/src/bias.rs has the rules).
//   bias.monetary   the eight banks' monetary bias (implied path to 6 months and its repricing) and the 28 pairs'
//   bias.surprise   the eight currencies' economic surprise index (recorded calendar releases vs their forecasts)
// Refetch on('centralbanks') for the first, on('calendar.actual') / on('calendar') for the second.
import { call } from '../core/ipc'

export interface MonetaryRow {
  ccy: string; bank: string; code: string; rate: number | null; rateText: string; priced: boolean
  /** the last priced meeting within 6 months */ horizon: string | null; meetings: number; nextMeeting: string | null
  /** implied change at the next meeting, bp */ nextBp: number | null; /** implied change by the horizon, bp */ pathBp: number | null
  /** repricing of the path over 7 / 30 days, bp (+ = more hikes or fewer cuts) */ weekBp: number | null; monthBp: number | null
  level: number | null; momentum: number | null; /** −100 dovish … +100 hawkish */ score: number | null
  /** "HAWKISH" | "DOVISH" | "NEUTRAL" | "" */ label: string
}
export interface PairRow {
  pair: string; base: string; quote: string; /** −100 … +100 */ score: number | null; /** policy rate base − quote, % */ carry: number | null
  /** path base − quote, bp */ pathDiff: number | null; /** "BULLISH" | "BEARISH" | "NEUTRAL" | "" */ label: string
}
export interface Monetary { rows: MonetaryRow[]; pairs: PairRow[]; priced: number }

export interface Release {
  time: string; title: string; impact: 'High' | 'Medium' | 'Low'; actual: string; forecast: string; surprise: string
  /** oriented, scaled surprise ±3 */ z: number; /** what the surprise was divided by */ scale: 'range' | 'history' | 'typical'
  /** share of the index's weight now, 0–1 */ weight: number; /** lower is better (unemployment, claims) */ inverted: boolean
}
export interface SurpriseRow {
  ccy: string; /** −100 … +100 */ value: number | null; weekAgo: number | null; monthAgo: number | null
  count: number; beats: number; misses: number; /** newest first */ releases: Release[]; /** aligned with Surprise.dates */ history: (number | null)[]
}
export interface Surprise { dates: string[]; rows: SurpriseRow[]; /** first recorded calendar week */ since: string | null; weeks: number }

export const biasMonetary = () => call<Monetary>('bias.monetary')
export const biasSurprise = () => call<Surprise>('bias.surprise')
