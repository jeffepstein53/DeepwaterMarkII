// Overview top bar (the Qt app's overview::MarketTape): LIVE pill, scrolling quotes (37 px/s, seamless loop, faded
// ends) and the four FX session clocks.
import { t } from '../../../core/i18n'
import { map, mix, onAccent, alpha as withA } from '../../../core/theme'
import { num, pct, dash } from '../../../core/format'
import type { Quote } from '../../../core/quotes'
import { sessionColour, type Session } from '../../../api/global'
import { mono, text, width, disc, fillRound, type Font } from '../look'

const M = map
// display label, app symbol, decimals
export const TAPE: { label: string; symbol: string; dp: number }[] = [
  { label: 'EURUSD', symbol: 'EURUSD', dp: 4 }, { label: 'GBPUSD', symbol: 'GBPUSD', dp: 4 }, { label: 'USDJPY', symbol: 'USDJPY', dp: 2 },
  { label: 'XAUUSD', symbol: 'XAUUSD', dp: 2 }, { label: 'WTI', symbol: 'WTI', dp: 2 }, { label: 'S&P 500', symbol: 'SPX', dp: 1 },
  { label: 'NASDAQ', symbol: 'NDX', dp: 1 }, { label: 'DOW', symbol: 'DOW', dp: 1 },
]
export const TAPE_SPEED = 37   // px per second (reference: 222 px/s in a 6x time-lapse)

interface Span { x: number; s: string; f: Font; c: string }
export interface Strip { w: number; spans: Span[]; seps: number[] }
/** One loop of the items, laid out (x from the loop's start). */
export function buildStrip(g: CanvasRenderingContext2D, quotes: Map<string, Quote>): Strip {
  const fs = mono(13, 600), fp = mono(13, 700), fc = mono(13)
  const sep = 14
  const spans: Span[] = [], seps: number[] = []
  let x = sep
  for (const it of TAPE) {
    const q = quotes.get(it.symbol)
    let price = dash(), chg = '', chgC = M('#8a877f')
    if (q && q.price != null) {
      price = num(q.price, it.dp)
      if (q.changePct != null && Number.isFinite(q.changePct)) {
        chg = pct(q.changePct, 2)
        chgC = num(Math.abs(q.changePct), 2) === '0.00' ? M('#a9a7a0') : q.changePct > 0 ? M('#5fbf7f') : M('#e0666b')
      }
    }
    let xx = x
    spans.push({ x: xx, s: it.label, f: fs, c: M('#a8a49c') }); xx += width(g, it.label, fs) + 7
    spans.push({ x: xx, s: price, f: fp, c: M('#f7f4f1') }); xx += width(g, price, fp)
    if (chg) { spans.push({ x: xx + 7, s: chg, f: fc, c: chgC }); xx += 7 + width(g, chg, fc) }
    x = xx + sep
    seps.push(x)
    x += 1 + sep
  }
  return { w: Math.ceil(x - sep), spans, seps }
}

function paintStrip(g: CanvasRenderingContext2D, strip: Strip, x0: number, h: number, sx: number, sw: number) {
  const base = h / 2 + 5
  for (const s of strip.spans) if (x0 + s.x < sx + sw && x0 + s.x + 200 > sx) text(g, x0 + s.x, base, s.s, s.f, s.c)
  g.fillStyle = M('#3a3530')
  for (const p of strip.seps) g.fillRect(x0 + p, h / 2 - 6, 1, 12)
}

// the strip's bitmap: made again for a new strip (quotes, theme), height or pixel ratio. One per strip (two tapes on
// screen each keep theirs, not one cache they take from each other every frame); an old strip's goes with it.
const cache = new WeakMap<Strip, { h: number; dpr: number; img: HTMLCanvasElement }>()
function stripImage(strip: Strip, h: number, dpr: number): HTMLCanvasElement | null {
  const c = cache.get(strip)
  if (c && c.h === h && c.dpr === dpr) return c.img
  const img = document.createElement('canvas')
  img.width = Math.ceil(strip.w * dpr); img.height = Math.ceil(h * dpr)
  const g = img.getContext('2d')
  if (!g) return null
  g.scale(dpr, dpr)
  paintStrip(g, strip, 0, h, 0, strip.w)
  cache.set(strip, { h, dpr, img })
  return img
}

export const showClocks = (w: number) => w >= 600
export const clocksLeft = (w: number) => (showClocks(w) ? w - 277 : w)

export function paintTape(g: CanvasRenderingContext2D, w: number, h: number, strip: Strip | null, offset: number, list: Session[], open: boolean[]) {
  const lg = g.createLinearGradient(0, 0, w, 0)
  lg.addColorStop(0, M('#201804')); lg.addColorStop(1, M('#151602'))
  g.fillStyle = M('#080502'); g.fillRect(0, 0, w, h)
  g.beginPath(); g.roundRect?.(0.5, 0.5, w - 1, h - 1, 2); g.fillStyle = lg; g.fill(); g.strokeStyle = M('#464230'); g.lineWidth = 1; g.stroke()
  // scrolling quotes with faded ends
  const sx = 64, sw = clocksLeft(w) - 64 - 8
  g.save()
  g.beginPath(); g.rect(sx, 1, sw, h - 2); g.clip()
  if (strip && strip.w > 0) {
    const dpr = window.devicePixelRatio || 1
    let x0 = sx - Math.round(offset * dpr) / dpr
    // the loop's text is drawn once into a bitmap, then copied at each frame's offset (30 fps)
    const img = stripImage(strip, h, dpr)
    while (x0 < sx + sw) {
      if (img) g.drawImage(img, x0, 0, img.width / dpr, img.height / dpr)
      else paintStrip(g, strip, x0, h, sx, sw)
      x0 += strip.w
    }
  }
  const fade = (x0: number, x1: number, left: boolean) => {
    const f = g.createLinearGradient(x0, 0, x1, 0)
    const bg = mix(M('#201804'), M('#151602'), Math.max(0, Math.min(1, x0 / w)))
    f.addColorStop(left ? 0 : 1, bg); f.addColorStop(left ? 1 : 0, withA(bg, 0))
    g.fillStyle = f; g.fillRect(x0, 1, x1 - x0, h - 2)
  }
  fade(sx, sx + 20, true)
  fade(sx + sw - 22, sx + sw, false)
  g.restore()
  // LIVE pill (static)
  fillRound(g, 7, 6, 50, 21, 3, M('#fcd700'))
  disc(g, 7 + 9.5, 6 + 10.5, 2.6, onAccent())
  text(g, 7 + 16, 6 + 10.5 + 4.5, t('global', 'LIVE'), mono(12, 700), onAccent())
  // session clocks: New York, London, Tokyo, Sydney
  if (!showClocks(w) || list.length < 4) return
  const order = [3, 2, 1, 0], xs = [0, 78, 143, 207]
  for (let k = 0; k < 4; k++) {
    const s = list[order[k]]
    const op = open[order[k]]
    const x = clocksLeft(w) + 9 + xs[k]
    if (op) disc(g, x + 3, h / 2, 4.5, withA(sessionColour(s, 'bright'), 70))
    disc(g, x + 3, h / 2, 2.4, op ? sessionColour(s, 'bright') : M('#7b7767'))
    text(g, x + 11, 14, s.nameText, mono(12, 500), M('#ebe7d8'))
    text(g, x + 11, 28, op ? t('global', 'Open') : t('global', 'Closed'), mono(12), op ? mix(sessionColour(s, 'bright'), M('#ffffff'), 0.2) : M('#5f5a49'))
  }
}
