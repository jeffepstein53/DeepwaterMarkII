// Number and time formats used across pages (English grouping in both languages, plain '-' for negatives).
import { locale } from './i18n'

const ok = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v)
export const dash = () => '—'

const nf = new Map<string, Intl.NumberFormat>()
function f(d: number, group: boolean) {
  const k = `${d}|${group}`
  let x = nf.get(k)
  if (!x) nf.set(k, (x = new Intl.NumberFormat('en-US', { minimumFractionDigits: d, maximumFractionDigits: d, useGrouping: group })))
  return x
}
/** 52,215.20 */
export function num(v: number | null | undefined, decimals: number, group = true): string {
  if (!ok(v)) return dash()
  // rounded as Qt rounds (the double's exact binary value: 2.55 → "2.5"); Intl alone rounds its shortest decimal form
  // ("2.55" → "2.6"), so the same value showed differently in the two apps
  const r = Math.abs(v) < 1e21 && decimals >= 0 && decimals <= 100 ? Number(v.toFixed(decimals)) : v
  const s = f(decimals, group).format(r)
  return s === '-0' || /^-0\.0*$/.test(s) ? s.slice(1) : s
}
/** +0.41 / -0.47 */
export function signedNum(v: number | null | undefined, decimals: number): string {
  if (!ok(v)) return dash()
  const s = num(Math.abs(v), decimals)
  return s === num(0, decimals) ? s : (v > 0 ? '+' : '-') + s
}
/** +0.41% */
export function pct(v: number | null | undefined, decimals = 2, sign = true): string {
  if (!ok(v)) return dash()
  return (sign ? signedNum(v, decimals) : num(v, decimals)) + '%'
}
/** 30.3K, 1.2M, 4.5B */
export function compact(v: number | null | undefined, decimals = 1): string {
  if (!ok(v)) return dash()
  const a = Math.abs(v)
  if (a >= 1e12) return num(v / 1e12, decimals) + 'T'
  if (a >= 1e9) return num(v / 1e9, decimals) + 'B'
  if (a >= 1e6) return num(v / 1e6, decimals) + 'M'
  if (a >= 1e3) return num(v / 1e3, decimals) + 'K'
  return num(v, decimals)
}
export function priceDecimals(v: number, symbol = ''): number {
  const s = symbol.toUpperCase()
  if (s.includes('JPY') || s.includes('HUF')) return 3
  if (s.length === 6 && !s.includes('XAU') && !s.includes('XAG') && !s.includes('BTC') && !s.includes('ETH')) return 5
  const a = Math.abs(v)
  if (a >= 10) return 2
  if (a >= 1) return 4
  return 5
}
/** Decimals picked from the magnitude / pair. */
export function price(v: number | null | undefined, symbol = ''): string { return ok(v) ? num(v, priceDecimals(v, symbol)) : dash() }
const two = (n: number) => String(n).padStart(2, '0')
/** 16:37:43 local */
export function hms(t: Date | number): string { const d = new Date(t); return `${two(d.getHours())}:${two(d.getMinutes())}:${two(d.getSeconds())}` }
/** 16:37 local */
export function hm(t: Date | number): string { const d = new Date(t); return `${two(d.getHours())}:${two(d.getMinutes())}` }
/** 12s ago, 3m ago, 1h ago, 2d ago */
export function ago(t: Date | number, now: Date | number = Date.now()): string {
  const s = Math.floor((+new Date(now) - +new Date(t)) / 1000)
  if (s < 60) return `${Math.max(0, s)}s ago`
  if (s < 3600) return `${Math.floor(s / 60)}m ago`
  if (s < 86400) return `${Math.floor(s / 3600)}h ago`
  return `${Math.floor(s / 86400)}d ago`
}
/** Rounded to a whole number for display, "—" when not finite. */
export function whole(v: number | null | undefined): string { return ok(v) ? String(Math.round(v)) : dash() }
/** Date in the interface language (Intl options). */
export function date(t: Date | number, opts: Intl.DateTimeFormatOptions): string { return new Intl.DateTimeFormat(locale(), opts).format(new Date(t)) }
