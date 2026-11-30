// Painting helpers of the Global pages (port of the Qt app's src/global/Look): the reference's panel frame, corner
// brackets, terminal titles with the blinking block cursor, the ⓘ icon, text drawn at a baseline with Qt's letter
// spacing, word wrap, glows. Colours are the Deepwater values measured on the reference frames, mapped onto the current
// theme with map() (docs/reference/Global/_shared-notes.md).
import { map, isDark, FONT } from '../../core/theme'

export const M = map

// ------------------------------------------------------------------------------------------------ fonts
/** A canvas font with Qt's absolute letter spacing (px after every glyph). */
export interface Font { css: string; sp: number; px: number }
const mk = (family: string, px: number, weight: number, sp = 0): Font => ({ css: `${weight} ${px}px ${family}`, sp, px })
/** theme::mono(px, weight, letterSpacing) — weights as Qt's (400 Normal, 500 Medium, 600 DemiBold, 700 Bold). */
export const mono = (px: number, weight = 400, sp = 0) => mk(FONT.mono, px, weight, sp)
export const sans = (px: number, weight = 400) => mk(FONT.sans, px, weight)
export const display = (px: number, weight = 700, sp = 0) => mk(FONT.display, px, weight, sp)
export const condensed = (px: number, weight = 600, sp = 0) => mk(FONT.condensed, px, weight, sp)
/** Panel titles: JetBrains Mono Bold 13, spacing 1.7 (measured). */
export const titleFont = () => mono(13, 700, 1.7)

// the fonts a canvas needs are loaded on first use only: ask for them now (Painted repaints when they land)
if (typeof document !== 'undefined' && document.fonts) {
  for (const f of [`400 12px ${FONT.mono}`, `700 12px ${FONT.mono}`, `500 12px ${FONT.mono}`, `600 12px ${FONT.mono}`, `400 12px ${FONT.sans}`,
    `700 12px ${FONT.display}`, `600 12px ${FONT.display}`, `500 12px ${FONT.condensed}`, `600 12px ${FONT.condensed}`, `700 12px ${FONT.condensed}`])
    document.fonts.load(f).catch(() => {})
}

/** Bumped when a web font finishes loading: text measured before it (caches) must be measured again. */
let fontRev = 0
export const fontSubs = new Set<() => void>()
if (typeof document !== 'undefined' && document.fonts) document.fonts.addEventListener('loadingdone', () => { fontRev++; fontSubs.forEach((f) => f()) })
export const fontsRevision = () => fontRev

const native = typeof CanvasRenderingContext2D !== 'undefined' && 'letterSpacing' in CanvasRenderingContext2D.prototype
const spacing = new WeakMap<CanvasRenderingContext2D, number>()
export function setFont(g: CanvasRenderingContext2D, f: Font) {
  g.font = f.css
  spacing.set(g, f.sp)
  if (native) (g as any).letterSpacing = `${f.sp}px`
}
/** Qt's horizontalAdvance (letter spacing after every glyph included). */
export function width(g: CanvasRenderingContext2D, s: string, f?: Font): number {
  if (f) setFont(g, f)
  const sp = spacing.get(g) ?? 0
  if (native || !sp) return g.measureText(s).width
  return g.measureText(s).width + sp * [...s].length
}
function draw(g: CanvasRenderingContext2D, x: number, y: number, s: string) {
  const sp = spacing.get(g) ?? 0
  g.textAlign = 'left'
  g.textBaseline = 'alphabetic'
  if (native || !sp) { g.fillText(s, x, y); return }
  for (const ch of s) { g.fillText(ch, x, y); x += g.measureText(ch).width + sp }
}
/** Text with its left at x and its baseline at y; returns the advance. */
export function text(g: CanvasRenderingContext2D, x: number, baseline: number, s: string, f: Font, c: string): number {
  setFont(g, f)
  g.fillStyle = c
  draw(g, x, baseline, s)
  return width(g, s)
}
/** Ink ending at `right` (the trailing letter spacing is compensated, as look::textRight). */
export function textRight(g: CanvasRenderingContext2D, right: number, baseline: number, s: string, f: Font, c: string): number {
  const w = width(g, s, f)
  text(g, right - w + f.sp, baseline, s, f, c)
  return w
}
export function textCenter(g: CanvasRenderingContext2D, cx: number, baseline: number, s: string, f: Font, c: string): number {
  const w = width(g, s, f)
  text(g, cx - (w - f.sp) / 2, baseline, s, f, c)
  return w
}
export function ascent(g: CanvasRenderingContext2D, f: Font): number {
  setFont(g, f)
  const m = g.measureText('Mg')
  return m.fontBoundingBoxAscent ?? f.px * 0.93
}
export function descent(g: CanvasRenderingContext2D, f: Font): number {
  setFont(g, f)
  const m = g.measureText('Mg')
  return m.fontBoundingBoxDescent ?? f.px * 0.25
}
export type Align = 'left' | 'right' | 'center'
/** Qt's drawText(rect, Align… | AlignVCenter): baseline centred on the font's height. */
export function textIn(g: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, s: string, f: Font, c: string, align: Align = 'left') {
  const a = ascent(g, f), d = descent(g, f)
  const base = y + (h - (a + d)) / 2 + a
  if (align === 'left') text(g, x, base, s, f, c)
  else if (align === 'right') textRight(g, x + w, base, s, f, c)
  else textCenter(g, x + w / 2, base, s, f, c)
}
/** Elided text (Qt::ElideRight). */
export function elide(g: CanvasRenderingContext2D, s: string, f: Font, w: number): string {
  if (width(g, s, f) <= w) return s
  const chars = [...s]
  let lo = 0, hi = chars.length
  while (lo < hi) { const m = (lo + hi + 1) >> 1; if (width(g, chars.slice(0, m).join('') + '…', f) <= w) lo = m; else hi = m - 1 }
  return chars.slice(0, lo).join('') + '…'
}
/** Greedy word wrap (one line at least per word). */
export function wrap(g: CanvasRenderingContext2D, s: string, f: Font, w: number): string[] {
  setFont(g, f)
  const lines: string[] = []
  let cur = ''
  for (const word of s.split(' ')) {
    if (!word) continue
    const tr = cur ? cur + ' ' + word : word
    if (width(g, tr) <= w || !cur) cur = tr
    else { lines.push(cur); cur = word }
  }
  if (cur) lines.push(cur)
  return lines
}
/** QTextLayout-like paragraph (word wrap, words longer than the line broken anywhere): the lines. */
export function layoutLines(g: CanvasRenderingContext2D, s: string, f: Font, w: number): string[] {
  const out: string[] = []
  for (const para of s.split('\n')) {
    const ws = wrap(g, para, f, w)
    for (const l of ws) {
      if (width(g, l, f) <= w) { out.push(l); continue }
      let cur = ''
      for (const ch of l) { if (cur && width(g, cur + ch, f) > w) { out.push(cur); cur = ch } else cur += ch }
      if (cur) out.push(cur)
    }
    if (!ws.length) out.push('')
  }
  return out
}
/** Draws a wrapped paragraph, first baseline at y; returns the number of lines. */
export function paragraph(g: CanvasRenderingContext2D | null, s: string, f: Font, x: number, y: number, w: number, lineH: number, c = '#fff'): number {
  const ctx = g ?? measureCtx()
  const lines = layoutLines(ctx, s, f, w)
  if (g) lines.forEach((l, i) => text(g, x, y + i * lineH, l, f, c))
  return lines.length
}
let mctx: CanvasRenderingContext2D | null = null
/** A canvas context for measuring outside a paint. */
export function measureCtx(): CanvasRenderingContext2D {
  return (mctx ??= document.createElement('canvas').getContext('2d')!)
}

// ------------------------------------------------------------------------------------------------ shapes
export interface R { x: number; y: number; w: number; h: number }
export const rect = (x: number, y: number, w: number, h: number): R => ({ x, y, w, h })
export const inR = (r: R | null | undefined, x: number, y: number) => !!r && x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
export const unite = (a: R, b: R): R => {
  const x = Math.min(a.x, b.x), y = Math.min(a.y, b.y)
  return rect(x, y, Math.max(a.x + a.w, b.x + b.w) - x, Math.max(a.y + a.h, b.y + b.h) - y)
}
export function roundRect(g: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number) {
  g.beginPath()
  if ((g as any).roundRect) (g as any).roundRect(x, y, w, h, Math.min(r, w / 2, h / 2))
  else g.rect(x, y, w, h)
}
export function fillRound(g: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number, fill: string) {
  roundRect(g, x, y, w, h, r); g.fillStyle = fill; g.fill()
}
/** QPainter drawRoundedRect(r.adjusted(.5,.5,-.5,-.5)) with a 1 px pen and a brush. */
export function boxRound(g: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number, fill: string | null, stroke: string | null) {
  roundRect(g, x + 0.5, y + 0.5, w - 1, h - 1, r)
  if (fill) { g.fillStyle = fill; g.fill() }
  if (stroke) { g.strokeStyle = stroke; g.lineWidth = 1; g.stroke() }
}
export function disc(g: CanvasRenderingContext2D, cx: number, cy: number, r: number, fill: string) {
  g.beginPath(); g.arc(cx, cy, r, 0, Math.PI * 2); g.fillStyle = fill; g.fill()
}
export function ring(g: CanvasRenderingContext2D, cx: number, cy: number, r: number, stroke: string, w = 1) {
  g.beginPath(); g.arc(cx, cy, r, 0, Math.PI * 2); g.strokeStyle = stroke; g.lineWidth = w; g.stroke()
}
export function line(g: CanvasRenderingContext2D, x0: number, y0: number, x1: number, y1: number, c: string, w = 1, cap: CanvasLineCap = 'butt', dash: number[] = []) {
  g.beginPath(); g.moveTo(x0, y0); g.lineTo(x1, y1); g.strokeStyle = c; g.lineWidth = w; g.lineCap = cap; g.setLineDash(dash.map((d) => d * w)); g.stroke(); g.setLineDash([])
}
export function poly(g: CanvasRenderingContext2D, pts: [number, number][], fill: string) {
  g.beginPath(); pts.forEach(([x, y], i) => (i ? g.lineTo(x, y) : g.moveTo(x, y))); g.closePath(); g.fillStyle = fill; g.fill()
}

/** Page background: warm near-black with a faint 40 px grid (CSS for a DOM box). */
export function pageBackgroundCss(): React.CSSProperties {
  const grid = map('#0d0904')
  return {
    backgroundColor: map('#040201'),
    backgroundImage: `linear-gradient(to right, ${grid} 1px, transparent 1px), linear-gradient(to bottom, ${grid} 1px, transparent 1px), linear-gradient(${map('#090502')}, ${map('#040201')})`,
    backgroundSize: '40px 40px, 40px 40px, 100% 100%',
    backgroundPosition: '20px 0, 0 20px, 0 0',
  }
}
/** Page background on a canvas rect (gradient + grid). */
export function pageBackground(g: CanvasRenderingContext2D, x: number, y: number, w: number, h: number) {
  const lg = g.createLinearGradient(0, y, 0, y + h)
  lg.addColorStop(0, map('#090502')); lg.addColorStop(1, map('#040201'))
  g.fillStyle = lg; g.fillRect(x, y, w, h)
  g.fillStyle = map('#0d0904')
  for (let xx = x + 20; xx < x + w; xx += 40) g.fillRect(Math.round(xx), y, 1, h)
  for (let yy = y + 20; yy < y + h; yy += 40) g.fillRect(x, Math.round(yy), w, 1)
}

export function brackets(g: CanvasRenderingContext2D, r: R, inset = 5, arm = 10) {
  const L = r.x + inset, T = r.y + inset, Rr = r.x + r.w - inset, B = r.y + r.h - inset
  g.fillStyle = map('#807752')
  g.fillRect(L, T, arm, 2); g.fillRect(L, T, 2, arm)
  g.fillStyle = map('#8c7f4a')
  g.fillRect(Rr - arm, B - 2, arm, 2); g.fillRect(Rr - 2, B - arm, 2, arm)
}
/** Panel: 1 px border, dark warm body, top-left and bottom-right corner brackets. */
export function panel(g: CanvasRenderingContext2D, r: R, body = '#080502', border = '#433d2c') {
  g.fillStyle = map(body); g.fillRect(r.x, r.y, r.w, r.h)
  g.strokeStyle = map(border); g.lineWidth = 1; g.strokeRect(r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1)
  brackets(g, r)
}
/** ⓘ: 10 px circle with a small i, centred at (cx, cy). */
export function infoIcon(g: CanvasRenderingContext2D, cx: number, cy: number, col = '#5f5a50') {
  const c = map(col)
  ring(g, cx, cy, 5, c, 1)
  g.fillStyle = c
  g.fillRect(cx - 0.5, cy - 1, 1, 3.5)
  disc(g, cx, cy - 2.6, 0.7, c)
}
/** Yellow panel title at panel x+11, baseline y+21; returns the x after the text (and the ⓘ). */
export function panelTitle(g: CanvasRenderingContext2D, r: R, s: string, info = true): number {
  const w = text(g, r.x + 11, r.y + 21, s, titleFont(), map('#ebd88a'))
  let x = r.x + 11 + w
  if (info) { infoIcon(g, x + 8, r.y + 16.5); x += 14 }
  return x
}
/** Shared blink phase: every cursor on screen blinks in sync (period 1 s). */
export const cursorOn = () => Math.floor(Date.now() / 500) % 2 === 0
export function cursorBlock(g: CanvasRenderingContext2D, x: number, y: number, w = 6, h = 11) { g.fillStyle = map('#fcd700'); g.fillRect(x, y, w, h) }

/** Soft glow behind a stroke: the line drawn several times with growing width and fading alpha. */
export function glowLine(g: CanvasRenderingContext2D, ax: number, ay: number, bx: number, by: number, c: string, w: number, spread: number, alpha: number) {
  if (!isDark()) alpha = Math.floor((alpha * 3) / 10)
  for (let i = 4; i >= 1; i--) line(g, ax, ay, bx, by, withAlpha(c, (alpha * (5 - i)) / 10), w + (spread * i) / 2, 'round')
}
/** The colour with alpha a (0..255). */
export function withAlpha(c: string, a: number): string {
  const m = /^#([0-9a-f]{6})/i.exec(c)
  if (m) { const n = parseInt(m[1], 16); return `rgba(${(n >> 16) & 255},${(n >> 8) & 255},${n & 255},${Math.max(0, Math.min(255, a)) / 255})` }
  const r = /rgba?\(([^)]+)\)/.exec(c)
  if (r) { const p = r[1].split(',').map(Number); return `rgba(${p[0]},${p[1]},${p[2]},${Math.max(0, Math.min(255, a)) / 255})` }
  return c
}
/** theme::map(QColor(r, g, b, a)). */
export const mapRgba = (r: number, gg: number, b: number, a = 255) => map(`rgba(${r},${gg},${b},${a / 255})`)
export const lightness = (c: string): number => {
  const m = /^#([0-9a-f]{6})/i.exec(c)
  let r = 0, g = 0, b = 0
  if (m) { const n = parseInt(m[1], 16); r = ((n >> 16) & 255) / 255; g = ((n >> 8) & 255) / 255; b = (n & 255) / 255 }
  else { const x = /rgba?\(([^)]+)\)/.exec(c); if (x) { const p = x[1].split(',').map(Number); r = p[0] / 255; g = p[1] / 255; b = p[2] / 255 } }
  return (Math.max(r, g, b) + Math.min(r, g, b)) / 2
}
/** Qt's QString("%1").arg(n, 2, 10, '0'). */
export const pad2 = (n: number) => String(n).padStart(2, '0')
/** ui::compact: a phone upright. */
export const compact = (w: number) => w < 700
