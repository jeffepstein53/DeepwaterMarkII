// Numbers typed in forms and live conversion rates (the Qt app's account::parseNumber and Contracts::fxRate).
import type { Quote, Instrument } from '../../core/quotes'

function thousandsGroups(s: string, sep: string): boolean {
  const body = s.startsWith('-') || s.startsWith('+') ? s.slice(1) : s
  const g = body.split(sep)
  if (g.length < 2 || !g[0] || g[0].length > 3 || g[0][0] === '0') return false
  if (g.some((p) => !/^\d*$/.test(p))) return false
  return g.slice(1).every((p) => p.length === 3)
}
/** Typed numbers: a single comma is the decimal mark ("1,0852", "157,250" = 157.25), groups only when clear (A4). */
export function parseNumber(input: string, decimalComma = true): number {
  let s = input.trim()
  if (!s || s === '-' || s === '—') return NaN
  let neg = false
  if (s.startsWith('(') && s.endsWith(')')) { neg = true; s = s.slice(1, -1) }
  s = s.replace(/−/g, '-').replace(/[\s  $€£¥']/g, '').replace(/(lots?|units?|usd|eur|gbp|jpy|chf|cad|aud|nzd)$/i, '')
  const lc = s.lastIndexOf(','), ld = s.lastIndexOf('.')
  if (lc >= 0 && ld >= 0) s = lc > ld ? s.replace(/\./g, '').replace(',', '.') : s.replace(/,/g, '')
  else if (lc >= 0) {
    if ((s.match(/,/g) || []).length > 1) { if (!thousandsGroups(s, ',')) return NaN; s = s.replace(/,/g, '') }
    else if (!decimalComma && thousandsGroups(s, ',')) s = s.replace(/,/g, '')
    else s = s.replace(',', '.')
  } else if (ld >= 0 && decimalComma && (s.match(/\./g) || []).length > 1 && thousandsGroups(s, '.')) s = s.replace(/\./g, '')
  if (!/^[+-]?(\d+\.?\d*|\.\d+)(e[+-]?\d+)?$/i.test(s)) return NaN
  const v = Number(s)
  return Number.isFinite(v) ? (neg ? -v : v) : NaN
}

export function findInstrument(list: Instrument[], s: string): Instrument | undefined {
  const k = s.toUpperCase().replace('/', '')
  return list.find((i) => i.symbol.toUpperCase() === k || i.yahoo.toUpperCase() === k)
}
/** 1 unit of `from` in `to` from the live quotes (NaN while not loaded). */
export function fxRate(list: Instrument[], quotes: Map<string, Quote>, from: string, to: string): number {
  if (!from || !to || from === to) return 1
  const price = (sym: string) => { const q = quotes.get(sym); return q && q.price != null && q.price > 0 ? q.price : NaN }
  if (findInstrument(list, from + to)) { const p = price(from + to); if (Number.isFinite(p)) return p }
  if (findInstrument(list, to + from)) { const p = price(to + from); if (Number.isFinite(p)) return 1 / p }
  if (from !== 'USD' && to !== 'USD') {
    const a = fxRate(list, quotes, from, 'USD'), b = fxRate(list, quotes, 'USD', to)
    if (Number.isFinite(a) && Number.isFinite(b)) return a * b
  }
  return NaN
}
/** Quote symbols needed to convert `from` into `to`. */
export function fxSymbolsFor(list: Instrument[], from: string, to: string): string[] {
  if (!from || !to || from === to) return []
  if (findInstrument(list, from + to)) return [from + to]
  if (findInstrument(list, to + from)) return [to + from]
  const out: string[] = []
  if (from !== 'USD') out.push(...fxSymbolsFor(list, from, 'USD'))
  if (to !== 'USD') out.push(...fxSymbolsFor(list, 'USD', to))
  return out
}
