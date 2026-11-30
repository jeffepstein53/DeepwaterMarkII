// dw-economy › fundamental scoring of the eight majors (Market › Fundamental Heatmap), the Qt app's src/fundamental.
// Six oriented signals per currency in [-1, +1] (RATES INFLATION GROWTH LABOUR ACTIVITY SENTIMENT); LEVEL = 100 × mean
// (≥ 3 signals); SCORE = LEVEL − mean LEVEL of the scored currencies; BIAS ±8. Rules printed in the Qt header.
// Refetch on('macro') / on('centralbanks'). Test hook: DW_FUND_INPUT=<file.json> (bridge env).
import { call } from '../core/ipc'

export interface FPoint { date: string; value: number | null }
export interface Release { value: number | null; previous: number | null; period: string | null; released: string | null; source: string; history: FPoint[]; annual: boolean; note: string }
export interface Inputs {
  ccy: string; policyRate: number | null; priorRate: number | null; lastDecision: string | null; nextMeeting: string | null
  policyHistory: FPoint[]; policySource: string; rateSource: string; rateText: string; policyNote: string
  cpi: Release; coreCpi: Release; cpiHistory: FPoint[]; cpiSource: string; gdp: Release; unemployment: Release
  activity: Release; /** "BCI" (OECD business confidence) */ activityName: string; activityNeutral: number; confidence: Release; retail: Release
}
export type Shade = 'Missing' | 'StrongPos' | 'WeakPos' | 'Neutral' | 'WeakNeg' | 'StrongNeg'
export interface Signal { /** English key */ word: string; wordShown: string; sub: string; value: number | null; shade: Shade; why: string }
export interface Score { ccy: string; /** 6 signals, column order */ sig: Signal[]; available: number; level: number | null; score: number | null; bias: string; biasShown: string; rank: number }
export interface CurrencyMeta { ccy: string; country: string; bankShort: string; bankTitle: string; target: number; targetLo: number; targetHi: number; targetLabel: string }
export interface Fundamentals { inputs: Inputs[]; /** ranked, best first */ scores: Score[]; ready: boolean; /** shown while not ready */ status: string; metas: CurrencyMeta[]; columns: string[] }
export interface CompareRow { label: string; a: number | null; b: number | null; better: number; unit: string; decimals: number; note: string }
/** rows: 7 counted rows, then the 2 real-rate rows (shown, never counted). */
export interface Comparison { rows: CompareRow[]; carry: string; leadsA: number; leadsB: number; counted: number; verdict: string; winner: number }
export interface Reading { headline: string; paragraph: string; bullets: string[]; asOf: string | null }

export const fundamentalScores = () => call<Fundamentals>('fundamental.scores')
export const fundamentalCompare = (a: string, b: string) => call<Comparison | null>('fundamental.compare', { a, b })
export const fundamentalRead = (ccy: string) => call<Reading | null>('fundamental.read', { ccy })
