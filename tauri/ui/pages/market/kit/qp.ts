// A small QPainter-like layer over canvas 2D for the Market pages (ports of the Qt app's painted widgets): fonts as
// the Qt app's theme::mono / sans / condensed (px, weight, absolute letter spacing), Qt text alignment (AlignVCenter =
// the font's ascent + descent centred, as QFontMetrics), elision, word wrap, chart::niceTicks, chart::tooltip and
// ui::drawBrackets. Colours designed for Deepwater go through map() at each paint.
import { FONT, map, pal, parse, css, mix as tmix, alpha as talpha } from '../../../core/theme'
import { t } from '../../../core/i18n'

/** QCoreApplication::translate(context, text, disambiguation): the "text\u0004comment" key of i18n/fr.json, else the
 *  plain text's translation. */
export function tc(context: string, text: string, comment: string, ...args: unknown[]): string {
  const key = text + '\u0004' + comment, r = t(context, key, ...args)
  return r.includes('\u0004') ? t(context, text, ...args) : r
}

export interface F { css: string; ls: number; px: number }
export const mono = (px: number, w = 400, ls = 0): F => ({ css: `${w} ${px}px ${FONT.mono}`, ls, px })
export const sans = (px: number, w = 400, ls = 0): F => ({ css: `${w} ${px}px ${FONT.sans}`, ls, px })
/** Rajdhani: 500 / 600 / 700 only (Qt Normal falls on Medium). */
export const cond = (px: number, w = 600, ls = 0): F => ({ css: `${Math.max(500, Math.min(700, w))} ${px}px ${FONT.condensed}`, ls, px })
/** CSS font shorthand + letter spacing for DOM elements. */
export const cssFont = (f: F): React.CSSProperties => ({ font: f.css, letterSpacing: f.ls ? `${f.ls}px` : undefined })

export type G = CanvasRenderingContext2D
const scratch = (() => { let c: G | null = null; return () => (c ??= document.createElement('canvas').getContext('2d')!) })()

// Measures taken before a web font arrives are of the fallback font: the caches are dropped when fonts finish loading,
// and the faces the Market pages paint with are asked for at once.
if (typeof document !== 'undefined' && document.fonts) {
  document.fonts.addEventListener?.('loadingdone', () => { advCache.clear(); mCache.clear() })
  for (const f of ['500 10px Rajdhani', '600 10px Rajdhani', '700 10px Rajdhani', `400 10px ${FONT.sans}`, `700 10px ${FONT.sans}`, `400 10px ${FONT.mono}`, `700 10px ${FONT.mono}`])
    document.fonts.load(f).catch(() => {})
}
export function setF(g: G, f: F) { g.font = f.css; (g as any).letterSpacing = `${f.ls}px` }
const advCache = new Map<string, number>()
/** Qt horizontalAdvance (letter spacing after every character). */
export function adv(f: F, s: string): number {
  if (!s) return 0
  const k = f.css + '|' + f.ls + '|' + s
  let v = advCache.get(k)
  if (v == null) {
    const g = scratch(); setF(g, f); v = g.measureText(s).width
    if (advCache.size > 20000) advCache.clear()
    advCache.set(k, v)
  }
  return v
}
interface M { asc: number; desc: number; cap: number }
const mCache = new Map<string, M>()
/** Ascent, descent (the font's own, as Qt's QFontMetrics) and cap height. */
export function metrics(f: F): M {
  let m = mCache.get(f.css)
  if (!m) {
    const g = scratch(); g.font = f.css; (g as any).letterSpacing = '0px'
    const t = g.measureText('Hg'), h = g.measureText('H')
    const fam = f.css.includes('JetBrains') ? [1.02, 0.3] : f.css.includes('Rajdhani') ? [0.9, 0.37] : [0.969, 0.242]
    const asc = (t as any).fontBoundingBoxAscent ?? f.px * fam[0], desc = (t as any).fontBoundingBoxDescent ?? f.px * fam[1]
    m = { asc: asc || f.px * fam[0], desc: desc || f.px * fam[1], cap: h.actualBoundingBoxAscent || f.px * 0.73 }
    mCache.set(f.css, m)
  }
  return m
}
export const lineH = (f: F) => { const m = metrics(f); return m.asc + m.desc }

export function elide(f: F, s: string, w: number): string {
  if (adv(f, s) <= w) return s
  const e = '…'
  let lo = 0, hi = s.length
  while (lo < hi) { const mid = (lo + hi + 1) >> 1; if (adv(f, s.slice(0, mid) + e) <= w) lo = mid; else hi = mid - 1 }
  return lo > 0 ? s.slice(0, lo) + e : (adv(f, e) <= w ? e : '')
}
/** Word wrap (Qt TextWordWrap): explicit newlines kept. */
export function wrapLines(f: F, s: string, w: number): string[] {
  const out: string[] = []
  for (const para of s.split('\n')) {
    let line = ''
    for (const word of para.split(/ +/)) {
      const t = line ? line + ' ' + word : word
      if (line && adv(f, t) > w) { out.push(line); line = word } else line = t
    }
    out.push(line)
  }
  return out
}
export const wrapHeight = (f: F, s: string, w: number) => wrapLines(f, s, w).length * lineH(f)

/** Text at a baseline. */
export function text(g: G, f: F, color: string, x: number, base: number, s: string) {
  setF(g, f); g.fillStyle = color; g.textAlign = 'left'; g.textBaseline = 'alphabetic'; g.fillText(s, x, base)
}
export const AL = { L: 1, R: 2, HC: 4, T: 0x20, B: 0x40, VC: 0x80, C: 0x84 }
export interface Rect { x: number; y: number; w: number; h: number }
export const R = (x: number, y: number, w: number, h: number): Rect => ({ x, y, w, h })
export const inR = (r: Rect, x: number, y: number) => x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
export const adj = (r: Rect, a: number, b: number, c: number, d: number): Rect => ({ x: r.x + a, y: r.y + b, w: r.w - a + c, h: r.h - b + d })
/** Text in a rect with Qt alignment flags (one line). */
export function textIn(g: G, f: F, color: string, r: Rect, align: number, s: string) {
  const m = metrics(f), w = adv(f, s)
  const x = align & AL.R ? r.x + r.w - w : align & AL.HC ? r.x + (r.w - w) / 2 : r.x
  const y = align & AL.B ? r.y + r.h - m.desc : align & AL.VC ? r.y + (r.h - m.asc - m.desc) / 2 + m.asc : r.y + m.asc
  text(g, f, color, x, y, s)
}
/** Wrapped text from the rect's top (Qt AlignTop | TextWordWrap, or AlignHCenter). Returns the height used. */
export function textWrap(g: G, f: F, color: string, r: Rect, s: string, center = false, lh?: number): number {
  const lines = wrapLines(f, s, r.w), m = metrics(f), h = lh ?? m.asc + m.desc
  lines.forEach((l, i) => textIn(g, f, color, R(r.x, r.y + i * h, r.w, h), (center ? AL.HC : AL.L) | AL.VC, l))
  return lines.length * h
}

export function fill(g: G, r: Rect, c: string | CanvasGradient) { g.fillStyle = c; g.fillRect(r.x, r.y, r.w, r.h) }
export function rrect(g: G, x: number, y: number, w: number, h: number, r: number) {
  g.beginPath()
  if ((g as any).roundRect) (g as any).roundRect(x, y, w, h, Math.max(0, Math.min(r, w / 2, h / 2)))
  else g.rect(x, y, w, h)
}
export function strokeRect(g: G, r: Rect, c: string, w = 1) { g.strokeStyle = c; g.lineWidth = w; g.strokeRect(r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1) }
/** A dashed QPen: Qt patterns are in pen widths (at least 1 px) and Qt's default cap is SquareCap, which lengthens every
 *  dash by one pen width (a {1, 2} "dot" line draws 2-on 1-off). Canvas caps apply to each dash the same way. Callers reset
 *  with `undash(g)`. */
export function qdash(g: G, c: string, w: number, pattern: number[], cap: CanvasLineCap = 'square') {
  const u = Math.max(1, w)
  g.strokeStyle = c; g.lineWidth = w; g.lineCap = cap; g.setLineDash(pattern.map((d) => d * u))
}
export function undash(g: G) { g.setLineDash([]); g.lineCap = 'butt' }
/** Qt::DashLine / Qt::DotLine patterns. */
export const DASH = [4, 2], DOT = [1, 2]
export function line(g: G, x0: number, y0: number, x1: number, y1: number, c: string, w = 1, dash: number[] = []) {
  if (!dash.length) { g.strokeStyle = c; g.lineWidth = w; g.beginPath(); g.moveTo(x0, y0); g.lineTo(x1, y1); g.stroke(); return }
  const cap = g.lineCap
  qdash(g, c, w, dash); g.beginPath(); g.moveTo(x0, y0); g.lineTo(x1, y1); g.stroke(); g.setLineDash([]); g.lineCap = cap
}
export function ellipse(g: G, cx: number, cy: number, rx: number, ry: number, fillC?: string | CanvasGradient | null, stroke?: string, w = 1) {
  g.beginPath(); g.ellipse(cx, cy, Math.max(0, rx), Math.max(0, ry), 0, 0, Math.PI * 2)
  if (fillC) { g.fillStyle = fillC; g.fill() }
  if (stroke) { g.strokeStyle = stroke; g.lineWidth = w; g.stroke() }
}
export function poly(g: G, pts: [number, number][], close = true) {
  g.beginPath(); pts.forEach(([x, y], i) => (i ? g.lineTo(x, y) : g.moveTo(x, y))); if (close) g.closePath()
}
/** ui::drawBrackets: 2 px L marks inside r (inset 1 px). */
export function brackets(g: G, r: Rect, c: string, len: number, tl = true, br = true, tr = false, bl = false) {
  const L = r.x + 1, T = r.y + 1, Rr = r.x + r.w - 1, B = r.y + r.h - 1
  g.save(); g.strokeStyle = c; g.lineWidth = 2; g.lineCap = 'square'; g.beginPath()
  if (tl) { g.moveTo(L + len, T); g.lineTo(L, T); g.lineTo(L, T + len) }
  if (tr) { g.moveTo(Rr - len, T); g.lineTo(Rr, T); g.lineTo(Rr, T + len) }
  if (bl) { g.moveTo(L + len, B); g.lineTo(L, B); g.lineTo(L, B - len) }
  if (br) { g.moveTo(Rr - len, B); g.lineTo(Rr, B); g.lineTo(Rr, B - len) }
  g.stroke(); g.restore()
}

// ------------------------------------------------------------------------------------------------ colours
export const M = map
export const alpha = talpha
export const mix = tmix
/** QColor::lighter / darker (HSV value scaled, as Qt). */
export function lighter(c: string, f: number): string { return scaleV(c, f / 100) }
export function darker(c: string, f: number): string { return scaleV(c, 100 / f) }
function scaleV(c: string, k: number): string {
  const x = parse(c)
  const mx = Math.max(x.r, x.g, x.b), mn = Math.min(x.r, x.g, x.b), d = mx - mn
  let h = 0
  if (d > 0) { h = mx === x.r ? ((x.g - x.b) / d) % 6 : mx === x.g ? (x.b - x.r) / d + 2 : (x.r - x.g) / d + 4; h = (h * 60 + 360) % 360 }
  let s = mx > 0 ? (d / mx) * 255 : 0, v = mx * 255 * k
  if (v > 255) { s = Math.max(0, s - (v - 255)); v = 255 }   // Qt: the excess lowers the saturation
  const V = v / 255, S = s / 255, C = V * S, X = C * (1 - Math.abs(((h / 60) % 2) - 1)), m = V - C
  const [r, g, b] = h < 60 ? [C, X, 0] : h < 120 ? [X, C, 0] : h < 180 ? [0, C, X] : h < 240 ? [0, X, C] : h < 300 ? [X, 0, C] : [C, 0, X]
  return css({ r: r + m, g: g + m, b: b + m, a: x.a })
}
/** QColor::lightness (0..255). */
export function lightness(c: string): number { const x = parse(c); return ((Math.max(x.r, x.g, x.b) + Math.min(x.r, x.g, x.b)) / 2) * 255 }

// ------------------------------------------------------------------------------------------------ charts
/** chart::niceTicks */
export function niceTicks(lo: number, hi: number, n: number): number[] {
  const out: number[] = []
  if (!Number.isFinite(lo) || !Number.isFinite(hi) || hi <= lo || n < 1) return out
  const raw = (hi - lo) / n, mag = Math.pow(10, Math.floor(Math.log10(raw))), f = raw / mag
  const step = (f < 1.5 ? 1 : f < 3 ? 2 : f < 7 ? 5 : 10) * mag
  if (!(step > 0) || !Number.isFinite(step) || lo + step === lo || hi + step === hi) return out
  const k0 = Math.ceil(lo / step)
  for (let k = 0; k < 1000; k++) {
    const v = (k0 + k) * step
    if (v > hi + step * 1e-9) break
    out.push(Math.abs(v) < step * 1e-9 ? 0 : v)
  }
  return out
}
/** chart::tooltip: lines in a rounded box beside `at`, kept inside bounds. */
export function chartTooltip(g: G, ax: number, ay: number, lines: string[], bounds: Rect, colors: (string | undefined)[] = []) {
  if (!lines.length) return
  const f = mono(11), m = metrics(f)
  let w = 0; for (const l of lines) w = Math.max(w, adv(f, l))
  const lh = m.asc + m.desc + 3, h = lines.length * lh + 14; w += 22
  let x = ax + 14, y = ay - h - 10
  if (x + w > bounds.x + bounds.w) x = ax - 14 - w
  if (y < bounds.y) y = ay + 12
  if (y + h > bounds.y + bounds.h) y = bounds.y + bounds.h - h
  if (x < bounds.x) x = bounds.x
  rrect(g, x, y, w, h, 3); g.fillStyle = map('rgba(14,11,6,0.941)'); g.fill(); g.strokeStyle = pal().borderHi; g.lineWidth = 1; g.stroke()
  lines.forEach((l, i) => text(g, f, colors[i] ?? (i === 0 ? pal().textDim : pal().text), x + 11, y + 7 + m.asc + i * lh, l))
}

/** Qt QString::number(v, 'f', d) */
export const fixed = (v: number, d: number) => (Math.abs(v) < 0.5 * Math.pow(10, -d) ? 0 : v).toFixed(d)
export const dash = '—'
export const ok = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v)
