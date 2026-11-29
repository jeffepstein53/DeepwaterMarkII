// Typed wrappers of the seasonality engine (Rust: crates/dw-market-tab/src/seasonality) + the calendar-slot helpers
// (a leap-year template: Jan 1 = 0, Feb 29 = 59, Dec 31 = 365) and labels in the interface language.
import { call } from '../core/ipc'
import { lang, locale, t } from '../core/i18n'

export const SLOTS = 366
export interface DailyClose { date: string; close: number }
export interface YearData { year: number; base: number; reach: number; finished: boolean }
export interface Dataset { symbol: string; yearsRequested: number; today: string | null; first: string | null; last: string | null; years: YearData[] }
export interface MonthStat { month: number; mean: number | null; n: number }
export interface YearReturn { year: number; ret: number | null; counted: boolean }
export interface Paths {
  dataset: Dataset
  /** raw average path of the finished years (null where none), SLOTS values */
  average: (number | null)[]
  /** its 3-day Gaussian smoothing (what the chart shows) */
  smooth: (number | null)[]
  years: [number, (number | null)[]][]
  monthly: MonthStat[]; monthlyFiltered: MonthStat[]; error: string; stale: boolean
  /** daily closes loaded (20 years are always asked) */
  closes: number
}
export interface Period { a: number; b: number }
export interface Stats {
  period: Period; yearsCounted: number; positive: number; negative: number; winRate: number | null; pathReturn: number | null
  meanReturn: number | null; medianReturn: number | null; stdReturn: number | null; compounded: number | null; returnRisk: number | null
  best: MonthStat; worst: MonthStat; months: MonthStat[]; weekday: (number | null)[]; weekdayN: number[]; perYear: YearReturn[]
  sigmaPeriod: number | null; sigmaGlobal: number | null; volRatio: number | null; volState: -1 | 0 | 1; maxDrawdown: number | null
  bestYear: YearReturn; worstYear: YearReturn
}
export const seasonality = {
  history: (symbol: string, years: number) => call<{ closes: DailyClose[]; error: string; stale: boolean }>('seasonality.history', { symbol, years }),
  paths: (symbol: string, years: number) => call<Paths>('seasonality.paths', { symbol, years }),
  stats: (symbol: string, years: number, p: Period, excludeOutliers: boolean) =>
    call<Stats>('seasonality.stats', { symbol, years, a: p.a, b: p.b, excludeOutliers }),
}

// ------------------------------------------------------------------------------------------------ calendar
const leap = (m: number, d: number) => Date.UTC(2000, m - 1, d)
export const slotOf = (m: number, d: number) => Math.round((leap(m, d) - leap(1, 1)) / 86400000)
export const monthFirstSlot = (m: number) => slotOf(m, 1)
export const monthLastSlot = (m: number) => (m === 12 ? 365 : monthFirstSlot(m + 1) - 1)
export function slotDate(slot: number): { m: number; d: number } {
  const x = new Date(leap(1, 1) + Math.max(0, Math.min(SLOTS - 1, slot)) * 86400000)
  return { m: x.getUTCMonth() + 1, d: x.getUTCDate() }
}
export const monthOfSlot = (slot: number) => slotDate(slot).m
const fmtCache = new Map<string, Intl.DateTimeFormat>()
function fmt(o: Intl.DateTimeFormatOptions) {
  const k = locale() + JSON.stringify(o)
  let f = fmtCache.get(k)
  if (!f) fmtCache.set(k, (f = new Intl.DateTimeFormat(locale(), { ...o, timeZone: 'UTC' })))
  return f
}
/** "Jan" / "janv." */
export const monthShort = (m: number) => fmt({ month: 'short' }).format(new Date(leap(m, 15)))
/** "January" / "janvier" */
export const monthLong = (m: number) => fmt({ month: 'long' }).format(new Date(leap(m, 15)))
/** "JAN" / "JANV" (upper case, no dot) */
export const monthAxis = (m: number) => monthShort(m).toUpperCase().replace(/\.$/, '')
/** 1 = Monday: "MON" / "LUN" */
export const weekdayAxis = (d: number) => fmt({ weekday: 'short' }).format(new Date(Date.UTC(2024, 0, d))).toUpperCase().replace(/\.$/, '')
/** "Sep 13" / "13 sept." */
export function slotLabel(slot: number): string {
  const { m, d } = slotDate(slot)
  return lang() === 'fr' ? `${d} ${monthShort(m)}` : `${monthShort(m)} ${d}`
}
/** "Oct 23 2006" / "23 oct. 2006" */
export function dateLabel(iso: string): string {
  const [y, m, d] = iso.split('-').map(Number)
  return lang() === 'fr' ? `${d} ${monthShort(m)} ${y}` : `${monthShort(m)} ${d} ${y}`
}
export const isFull = (p: Period) => p.a === 0 && p.b === SLOTS - 1
export function periodMonths(p: Period): number[] { const o: number[] = []; for (let m = monthOfSlot(p.a); m <= monthOfSlot(p.b); m++) o.push(m); return o }
/** "Full year", "Jan-Jun", "Mar 5-Jun 20" */
export function periodPill(p: Period): string {
  if (isFull(p)) return t('seasonal', 'Full year')
  const m0 = monthOfSlot(p.a), m1 = monthOfSlot(p.b)
  if (p.a === monthFirstSlot(m0) && p.b === monthLastSlot(m1)) return m0 === m1 ? monthShort(m0) : `${monthShort(m0)}-${monthShort(m1)}`
  return `${slotLabel(p.a)}-${slotLabel(p.b)}`
}
/** "Jan 1 ⟶ Jun 30" */
export const periodRange = (p: Period) => `${slotLabel(p.a)} ⟶ ${slotLabel(p.b)}`
export const PRESETS: Record<'Full' | 'H1' | 'H2' | 'Q1' | 'Q2' | 'Q3' | 'Q4', Period> = {
  Full: { a: 0, b: 365 }, H1: { a: 0, b: monthLastSlot(6) }, H2: { a: monthFirstSlot(7), b: 365 },
  Q1: { a: 0, b: monthLastSlot(3) }, Q2: { a: monthFirstSlot(4), b: monthLastSlot(6) },
  Q3: { a: monthFirstSlot(7), b: monthLastSlot(9) }, Q4: { a: monthFirstSlot(10), b: 365 },
}
