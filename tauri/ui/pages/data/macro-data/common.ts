// Shared texts, colours and formats of Data › Macro data (the Qt app's pages/data/MacroDataPage.cpp helpers).
import { t, locale } from '../../../core/i18n'
import { isDark } from '../../../core/theme'
import type { Chain } from '../../../api/macrodata'

export const tr = (s: string, ...a: unknown[]) => t('data', s, ...a)
/** a Qt plural text ("%n revision(s)") */
export const trn = (s: string, n: number) => t('data', s).split('(s)').join(n === 1 ? '' : 's').split('%n').join(String(n))

const FAMILY: Record<string, [string, string]> = {
  rates: ['#e8b923', '#a16207'], macro: ['#fb923c', '#c2410c'], calendar: ['#22d3ee', '#0e7490'],
  prices: ['#4ade80', '#15803d'], forecasts: ['#a78bfa', '#6d28d9'], positioning: ['#f87171', '#be123c'],
}
export function familyColour(f: string): string {
  const p = FAMILY[f] ?? ['#94a3b8', '#475569']
  return isDark() ? p[0] : p[1]
}
export function kindLabel(k: string): string {
  switch (k) {
    case 'actual': return tr('ACTUAL')
    case 'forecast': return tr('FORECAST')
    case 'consensus': return tr('CONSENSUS')
    case 'implied': return tr('MARKET-IMPLIED')
    case 'price': return tr('PRICE')
    default: return k.toUpperCase()
  }
}
export const isForecast = (k: string) => k === 'forecast' || k === 'consensus' || k === 'implied'
/** "Inflation (CPI y/y) · OECD": a chain holds one source, so two chains of one indicator differ by it */
export function withSource(c: Chain): string {
  const src = c.source.replace(/\s*\(.*\)$/, '')
  return src ? `${c.indicator}  ·  ${src}` : c.indicator
}
const en = new Intl.NumberFormat('en-US', { maximumFractionDigits: 0 })
export const grouped = (n: number) => en.format(n)
const fixed = (v: number, d: number) => v.toFixed(d)
export function fmtValue(v: number | null | undefined, unit: string): string {
  if (v == null || !Number.isFinite(v)) return '—'
  if (unit === '%') return fixed(v, 2) + '%' // rates and growth: always 2 decimals
  const a = Math.abs(v)
  return a >= 1e9 ? fixed(v / 1e9, 2) + 'B' : a >= 1e6 ? fixed(v / 1e6, 2) + 'M' : a >= 10000 ? en.format(v) : a >= 100 ? fixed(v, 1) : a >= 1 ? fixed(v, 2) : fixed(v, 4)
}
export function periodLength(freq: string): number {
  const d = 86400000
  return freq === 'D' ? d : freq === 'W' ? 7 * d : freq === 'M' ? 30 * d : freq === 'Q' ? 91 * d : freq === 'A' ? 365 * d : 0
}
const MON = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec']
const p2 = (n: number) => String(n).padStart(2, '0')
/** QDateTime::toString (C locale: English month names) */
export function dateText(ms: number, freq: string): string {
  const d = new Date(ms)
  if (!Number.isFinite(ms)) return '—'
  const y = d.getUTCFullYear(), m = d.getUTCMonth()
  if (freq === 'A') return String(y)
  if (freq === 'Q') return `Q${Math.floor(m / 3) + 1} ${y}`
  if (freq === 'M') return `${MON[m]} ${y}`
  const ymd = `${y}-${p2(m + 1)}-${p2(d.getUTCDate())}`
  if (d.getUTCHours() === 0 && d.getUTCMinutes() === 0) return ymd
  return `${ymd} ${p2(d.getUTCHours())}:${p2(d.getUTCMinutes())} UTC`
}
export const ddMMM = (d: Date) => `${p2(d.getUTCDate())} ${MON[d.getUTCMonth()]}`
/** QLocale().monthName(m, ShortFormat) / toString(d, "MMM yyyy") / "MMMM yyyy" in the interface language */
export const localMonth = (m0: number) => new Intl.DateTimeFormat(locale(), { month: 'short', timeZone: 'UTC' }).format(new Date(Date.UTC(2000, m0, 15)))
export const localMonthYear = (d: Date, long = false) => {
  const s = new Intl.DateTimeFormat(locale(), { month: long ? 'long' : 'short', year: 'numeric', timeZone: 'UTC' }).format(d)
  return s
}
/** text elided at the right to fit w px with the canvas's current font */
export function elide(g: CanvasRenderingContext2D, s: string, w: number): string {
  if (g.measureText(s).width <= w) return s
  let lo = 0, hi = s.length
  while (lo < hi) { const mid = (lo + hi + 1) >> 1; if (g.measureText(s.slice(0, mid) + '…').width <= w) lo = mid; else hi = mid - 1 }
  return s.slice(0, lo) + '…'
}
/** the value of a month cell as the 3D views say it */
export function cellValue(v: number | null, unit: string): string {
  if (v == null || !Number.isFinite(v)) return '—'
  if (unit === '%') return v.toFixed(2) + '%'
  return new Intl.NumberFormat('en-US', { maximumSignificantDigits: 6 }).format(v)
}
export function periodOfMonth(m: number, freqOrSpan: string | number): string {
  const y = Math.floor(m / 12), mo = m % 12
  if (freqOrSpan === 'A' || freqOrSpan === 12) return String(y)
  if (freqOrSpan === 'Q' || freqOrSpan === 3) return `Q${Math.floor(mo / 3) + 1} ${y}`
  return localMonthYear(new Date(Date.UTC(y, mo, 1)))
}
