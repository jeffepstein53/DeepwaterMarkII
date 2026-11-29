// dw-economy › key figures (the Qt app's macro/KeyFigures + CrossCheck): each of the eight currencies' policy rate,
// inflation, core inflation, unemployment, GDP, next-meeting odds and date, against the other publishers already read.
// Nothing is downloaded for it. Used by Economy › Rates, the Sources tab, the instrument sheet, the Fundamental Heatmap.
import { call } from '../core/ipc'
export type { Bank, Odds, PathPoint, OddsSample, Decision, OtherOdds, MeetingDate } from './centralbanks'
export { banksList, bank, banksSetActive, refreshOdds, polymarketStatus, decisionText } from './centralbanks'
export { yieldCurve } from './macro'
export type { Curve, CurvePoint } from './macro'

export type Verdict = 'Agree' | 'Differ' | 'Alone' | 'Late' | 'Missing'
export interface CheckReading { source: string; value: number | null; ours: number | null; period: string | null; judged: boolean; note: string; tol: number | null; gap: number | null }
export interface CheckItem {
  ccy: string; /** "Policy rate" | "CPI y/y" | "Core CPI y/y" | "Unemployment" | "GDP q/q" | "Odds" | "Meeting" */ figure: string
  value: number | null; source: string; period: string | null; freq: string; unit: string; decimals: number; tolerance: number
  others: CheckReading[]; due: string | null; each: boolean; verdict: Verdict; on: string | null; earlier: boolean; against: string
  // interface language
  valueText: string; sourceText: string; figureName: string; /** CONFIRMED / DIFFERS / ONE SOURCE / LATE / MISSING */ verdictName: string
  periodText: string; othersText: string; /** "Two sources differ: …" */ line: string; /** tooltip of the figure */ tip: string
}
export interface CheckSummary { figures: number; agree: number; differ: number; alone: number; late: number; missing: number }
export interface Checks { items: CheckItem[]; summary: CheckSummary; checkedAt: string }

export const checksList = () => call<Checks>('checks.list')
export const checkItem = (ccy: string, figure: string) => call<CheckItem | null>('checks.item', { ccy, figure })
