// The Rail Freight widget's arithmetic (no React): points as [ms, value], the change on a year earlier, the index of
// COMPARE, the periods' names, the numbers' text (English digits in both languages: core/format).
import { t } from '../../../core/i18n'
import { compact, num } from '../../../core/format'
import { date } from '../../../core/format'
import type { RailCountry, RailFreq, RailPoint } from '../../../api/rail'

export type Pt = [number, number]
export const te = (s: string, ...a: unknown[]) => t('economy', s, ...a)
export const fin = (v: number | null | undefined): v is number => v != null && Number.isFinite(v)

/** "YYYY-MM-DD" → ms (noon UTC, so no time zone moves it to the day before). */
export const ms = (iso: string) => Date.parse(iso.slice(0, 10) + 'T12:00:00Z')
export const toPts = (p: RailPoint[]): Pt[] => p.map(([d, v]) => [ms(d), v])

/** The same period a year earlier (a month, a quarter or a year: 12 months back; a week: 52 weeks back). */
export function yearBefore(tms: number, freq: RailFreq): number {
  if (freq === 'W') return tms - 364 * 86400_000
  const d = new Date(tms)
  d.setUTCFullYear(d.getUTCFullYear() - 1)
  return d.getTime()
}
const DAY = 86400_000
/** A lookup by period: the point of that period (within a few days: months differ in length). */
export function byTime(pts: Pt[]): (tms: number) => number | null {
  const m = new Map(pts.map(([x, v]) => [Math.round(x / DAY), v]))
  return (tms) => {
    const k = Math.round(tms / DAY)
    for (const d of [0, -1, 1, -2, 2, -3, 3]) { const v = m.get(k + d); if (v != null) return v }
    return null
  }
}
/** The change of each point on the same period a year earlier (0.05 = +5%). */
export function yoyOf(pts: Pt[], freq: RailFreq): Pt[] {
  const at = byTime(pts)
  const out: Pt[] = []
  for (const [x, v] of pts) { const p = at(yearBefore(x, freq)); if (fin(p) && p > 0) out.push([x, v / p - 1]) }
  return out
}

/** The sum of several lines on the periods they all have (US carloads + intermodal units, Canada's two). */
export function sumLines(lines: Pt[][]): Pt[] {
  if (lines.length === 1) return lines[0]
  const ats = lines.slice(1).map(byTime)
  const out: Pt[] = []
  for (const [x, v] of lines[0]) {
    let s = v, ok = true
    for (const at of ats) { const y = at(x); if (!fin(y)) { ok = false; break } s += y }
    if (ok) out.push([x, s])
  }
  return out
}
/** Periods in a year at a frequency. */
export const perYear = (f: RailFreq) => (f === 'M' ? 12 : f === 'Q' ? 4 : f === 'W' ? 52 : 1)
/** The trailing mean of `n` consecutive periods (a gap restarts it), at the last period of each window. */
export function trailing(pts: Pt[], n: number, freq: RailFreq): Pt[] {
  if (n <= 1) return pts
  const gap = freq === 'M' ? 40 * DAY : freq === 'Q' ? 100 * DAY : freq === 'W' ? 9 * DAY : 380 * DAY
  const out: Pt[] = []
  let run: number[] = []
  pts.forEach(([x, v], i) => {
    if (i > 0 && x - pts[i - 1][0] > gap) run = []
    run.push(v)
    if (run.length > n) run.shift()
    if (run.length === n) out.push([x, run.reduce((a, b) => a + b, 0) / n])
  })
  return out
}
/** Indexed so that the mean of `year` is 100 (null when that year has no point). */
export function indexed(pts: Pt[], year: number): Pt[] | null {
  const base = pts.filter(([x]) => new Date(x).getUTCFullYear() === year).map((p) => p[1])
  if (!base.length) return null
  const m = base.reduce((a, b) => a + b, 0) / base.length
  return m > 0 ? pts.map(([x, v]) => [x, (v / m) * 100]) : null
}

/** A country's series for COMPARE: its first measure (lines summed), at its own frequency. */
export function primary(c: RailCountry): { pts: Pt[]; freq: RailFreq } {
  const m = c.measures[0]
  return { pts: sumLines(m.lines.map((l) => toPts(l.points))), freq: m.freq }
}
/** COMPARE's lines: the trailing year's mean (seasons cancel out: most series are not adjusted) indexed to 2019 = 100,
 *  or the change of the trailing 3 months (a quarter, a year) on a year earlier, in %. */
export function compareSeries(c: RailCountry, mode: 'index' | 'yoy'): Pt[] {
  const { pts, freq } = primary(c)
  if (mode === 'index') return indexed(trailing(pts, perYear(freq), freq), 2019) ?? []
  const n = freq === 'M' ? 3 : 1
  return yoyOf(trailing(pts, n, freq), freq).map(([x, v]) => [x, v * 100])
}

/** The point of the period that holds `tms` (the last at or before it, no older than one period). */
export function valueAt(pts: Pt[], tms: number, freq: RailFreq): Pt | null {
  let lo = 0, hi = pts.length - 1, k = -1
  while (lo <= hi) { const m = (lo + hi) >> 1; if (pts[m][0] <= tms + DAY) { k = m; lo = m + 1 } else hi = m - 1 }
  if (k < 0) return null
  const span = freq === 'A' ? 366 * DAY : freq === 'Q' ? 92 * DAY : freq === 'W' ? 7 * DAY : 31 * DAY
  return tms - pts[k][0] <= span ? pts[k] : null
}

// ------------------------------------------------------------------------------------------------ text
export const FREQ_NAME: Record<RailFreq, string> = { W: 'weekly', M: 'monthly', Q: 'quarterly', A: 'annual' }
/** "Sep 2026", "Q3 2026", "2025", "9 Dec 2026". */
export function period(tms: number, freq: RailFreq): string {
  const d = new Date(tms)
  if (freq === 'A') return String(d.getUTCFullYear())
  if (freq === 'Q') return te('Q%1 %2', Math.floor(d.getUTCMonth() / 3) + 1, d.getUTCFullYear())
  if (freq === 'W') return date(tms, { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' })
  return date(tms, { month: 'short', year: 'numeric', timeZone: 'UTC' })
}
export const periodIso = (iso: string | null | undefined, freq: RailFreq) => (iso ? period(ms(iso), freq) : '—')
/** A window of periods: "13 weeks to 9 Dec 2026", "Jul – Sep 2026", "2025". */
export function windowText(from: string, to: string, periods: number, freq: RailFreq): string {
  if (freq === 'W') return te('%1 weeks to %2', periods, period(ms(to), 'W'))
  if (freq === 'M' && from !== to) return `${date(ms(from), { month: 'short', timeZone: 'UTC' })} – ${period(ms(to), 'M')}`
  return period(ms(to), freq)
}

/** The unit after a number: carloads and units need none (the line's name says it). */
export const unitShort = (u: string) => (u === 't' ? ' t' : u === 'tkm' ? ' t-km' : '')
export const unitLong = (u: string) => (u === 't' ? te('tonnes') : u === 'tkm' ? te('tonne-km') : u === 'carloads' ? te('carloads') : te('carloads and intermodal units'))
/** 1.23M t, 30.9B t-km, 990.3K */
export const amount = (v: number | null | undefined, u: string, d = 2) => (fin(v) ? compact(v, d) + unitShort(u) : '—')
/** +3.4% / −1.2% (a typographic minus, as the other widgets) */
export function change(v: number | null | undefined, d = 1): string {
  if (!fin(v)) return '—'
  const r = Number((v * 100).toFixed(d))
  return `${r > 0 ? '+' : r < 0 ? '−' : ''}${num(Math.abs(r), d)}%`
}
export const changeCls = (v: number | null | undefined) => (!fin(v) || Math.abs(v) < 0.0005 ? 'rf-flat' : v > 0 ? 'rf-up' : 'rf-down')
