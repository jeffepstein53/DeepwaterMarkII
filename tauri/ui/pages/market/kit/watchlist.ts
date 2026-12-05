// The watchlist ("SUIVI" in French): the markets the user follows, shared by Markets Watch and the Technical Heatmap
// (setting `market.watchlist`: symbols, in the order they were added). Each page shows a ☆ on its rows to add or remove a
// market, and a WATCHLIST filter that keeps the followed ones only.
import { get, set, useSetting } from '../../../core/settings'
import type { G } from './qp'

const KEY = 'market.watchlist'
const clean = (v: unknown): string[] => (Array.isArray(v) ? v.filter((s): s is string => typeof s === 'string').map((s) => s.toUpperCase()) : [])
export const watchlistNow = (): string[] => clean(get(KEY, []))
/** The followed symbols (upper case), as React state. */
export function useWatchlist(): Set<string> {
  const [v] = useSetting<string[]>(KEY, [])
  const key = clean(v).join(',')
  return new Set(key ? key.split(',') : [])
}
/** Adds the market, or removes it when it is followed already. */
export function toggleWatch(symbol: string) {
  const s = symbol.toUpperCase(), l = watchlistNow()
  const next = l.includes(s) ? l.filter((x) => x !== s) : [...l, s]
  set(KEY, next.length ? next : null)
}

/** A five-point star centred at (cx, cy), outer radius r: filled (followed) or outlined. */
export function drawStar(g: G, cx: number, cy: number, r: number, filled: boolean, color: string) {
  g.beginPath()
  for (let i = 0; i < 10; i++) {
    const a = -Math.PI / 2 + (i * Math.PI) / 5, rr = i % 2 ? r * 0.45 : r
    const x = cx + Math.cos(a) * rr, y = cy + Math.sin(a) * rr
    if (i) g.lineTo(x, y); else g.moveTo(x, y)
  }
  g.closePath()
  if (filled) { g.fillStyle = color; g.fill() } else { g.strokeStyle = color; g.lineWidth = 1.1; g.lineJoin = 'round'; g.stroke() }
}
