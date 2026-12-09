// dw-economy › bias: the economic biases of the Bias widgets (crates/dw-economy/src/bias.rs has the rules).
//   bias.monetary   the eight banks' monetary bias (implied path to 6 months and its repricing) and the 28 pairs'
//   bias.surprise   the eight currencies' economic surprise index (recorded calendar releases vs their forecasts)
// Refetch on('centralbanks') for the first, on('calendar.actual') / on('calendar') for the second.
// dw-market-tab › trend (crates/dw-market-tab/src/trend.rs has the rules):
//   bias.trend      each catalogue instrument's trend: volatility-scaled returns over three horizons (past closes only);
//                   the rows fill in as the closes arrive, event on('bias.trend', {done})
// dw-economy › carry (crates/dw-economy/src/carry.rs has the rules):
//   bias.carry      the pairs', commodities' and US yields' carry over their volatility, against its last 3 years (z) and as a
//                   level; the rows fill in as the closes arrive, event on('bias.carry', {done})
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

export interface TrendParams { /** in bars */ horizons: number[]; /** EWMA span of the daily volatility, bars */ volWindow: number; /** each ratio clamped to ±bound */ bound: number }
export interface TrendHorizon {
  days: number; /** C_t / C_t−h − 1, % */ changePct: number; /** σ × √h, % */ volPct: number
  /** log return / (σ √h) before the clamp */ raw: number; /** clamped to ±bound */ ratio: number; /** −100 … +100 */ score: number
}
export interface TrendRead {
  horizons: TrendHorizon[]; /** EWMA daily volatility, % */ dailyVolPct: number; /** average of the clamped ratios */ mean: number
  /** −100 … +100 */ score: number; /** "BULLISH" | "BEARISH" | "NEUTRAL" */ label: string; /** "UP" | "DOWN" | "MIXED" */ alignment: string
}
export interface TrendRow {
  symbol: string; name: string; /** "Forex", "Indices", "Commodities", "Stocks", "Crypto", "Bonds" */ category: string; group: string; decimals: number
  /** the last close used (a past session) and its day */ close: number | null; asOf: string | null
  read: TrendRead | null; /** English, context "bias" */ error: string
}
export interface Trend { params: TrendParams | null; rows: TrendRow[]; pending: number; updated: string | null }
/** The rows now; starts a new read when the last one is 30 min old, the parameters changed (settings key
 *  `bias.trend.params`), or `force`. */
export const biasTrend = (force = false) => call<Trend>('bias.trend', { force })

export interface CarryParams {
  volWindow: number; zYears: number; zMinDays: number; zBound: number; levelBound: number
  zWeight: number; levelWeight: number; lagDays: number; staleMonths: number
}
export interface CarryLeg {
  ccy: string; /** "3M" OECD 3-month interbank | "POLICY" policy rate (BIS) | "CURVE" US Treasury 10Y − 2Y | "FUTURES" first two contracts (Databento; ccy = root, note = "2027-01 / 2027-02") */ kind: string
  /** the value known today and the period it measures */ value: number | null; period: string | null; knownFrom: string | null; note: string
}
export interface CarryRead {
  date: string | null; /** % a year (pair) or points (bond slope) */ carry: number; /** annualised, same unit */ vol: number; ratio: number
  z: number | null; zDays: number; zMean: number | null; zPart: number | null; levelPart: number
  /** −100 … +100 */ score: number; /** "BULLISH" | "BEARISH" | "NEUTRAL" */ label: string; monthAgo: number | null
}
export interface CarryRow { symbol: string; name: string; /** "Forex" | "Bonds" | "Commodities" */ category: string; group: string; legs: CarryLeg[]; read: CarryRead | null; error: string }
export interface Carry { params: CarryParams | null; rows: CarryRow[]; pending: number; updated: string | null }
/** The rows now; starts a new read when the last one is 30 min old, the parameters changed (settings key
 *  `bias.carry.params`), or `force`. */
export const biasCarry = (force = false) => call<Carry>('bias.carry', { force })

export interface PositioningParams { /** weeks of the z */ window: number; minWeeks: number; /** |z| beyond which the bias acts */ threshold: number; /** |z| at which it is full */ full: number }
export interface PositioningRead {
  /** the Tuesday of the positions, and when the CFTC published them */
  date: string | null; published: string | null
  /** net speculative position, % of open interest, in the instrument's sign; contracts and open interest of the contract */
  netPct: number; net: number; oi: number
  z: number; weeks: number
  /** NET % now less 4 published weeks earlier, points */
  change4w: number | null
  score: number; label: string
  /** "CROWDED LONG" | "CROWDED SHORT" | "" */
  extreme: string
}
export interface PositioningRow {
  symbol: string; name: string; category: string
  /** CFTC contract and market code, empty when none */
  contract: string; code: string
  /** "Leveraged Funds" | "Large Speculators" */
  group: string
  /** the instrument moves against the contract (USD/XXX) */
  reversed: boolean
  read: PositioningRead | null
  /** English, context "bias"; "Not available" when the instrument has no contract */
  error: string
}
export interface Positioning { params: PositioningParams | null; rows: PositioningRow[]; pending: number; updated: string | null }
/** Speculative positioning (CFTC COT) as a contrarian bias at the extremes. */
export const biasPositioning = (force = false) => call<Positioning>('bias.positioning', { force })

export interface SeasonParams {
  years: number; minYears: number; tMin: number; agree: number; tFull: number; cap: number
  turnBefore: number; turnAfter: number; monthWeight: number; turnWeight: number
}
export interface SeasonStat {
  /** years used, first and last */
  n: number; first: number; last: number
  /** % */
  mean: number; median: number
  /** share of positive years, 0–1 */
  positive: number
  t: number; significant: boolean
  /** −1 … +1, 0 when not significant */
  signal: number
}
export interface SeasonRead { month: number; monthStat: SeasonStat | null; turnStat: SeasonStat | null; score: number; label: string }
export interface SeasonRow { symbol: string; name: string; category: string; read: SeasonRead | null; since: string | null; error: string }
export interface Seasonal { params: SeasonParams | null; rows: SeasonRow[]; pending: number; updated: string | null }
/** The current calendar month's and turn of the month's seasonality, when significant. */
export const biasSeasonality = (force = false) => call<Seasonal>('bias.seasonality', { force })
