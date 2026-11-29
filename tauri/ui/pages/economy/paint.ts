// Canvas painters shared by Economy › Macro and Economy › Rates: the Qt app's pages/economy/EcoKit (sectionHeading, micro,
// tooltip, button, pill, bracket) on top of the Global pages' text helpers (Qt's letter spacing, AlignVCenter baselines).
import { alpha, map, mix, onAccent, pal } from '../../core/theme'
import { locale } from '../../core/i18n'
import { ascent, condensed, descent, display, elide, mono, sans, setFont, text, textIn, width, type Align, type Font } from '../global/look'
import { eco } from './eco'

export { condensed, condensed as cond, display, elide, mono, sans, setFont, text, textIn, width, type Align, type Font }
export const C = (h: string) => map(h)
/** theme::map(r, g, b, a) */
export const rgba = (r: number, g: number, b: number, a = 255) => map(`rgba(${r},${g},${b},${a / 255})`)

export interface Rect { x: number; y: number; w: number; h: number }
export const R = (x: number, y: number, w: number, h: number): Rect => ({ x, y, w, h })
export const inside = (r: Rect | null | undefined, x: number, y: number) => !!r && x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h
export const right = (r: Rect) => r.x + r.w
export const bottom = (r: Rect) => r.y + r.h
export const adjust = (r: Rect, l: number, t: number, rr: number, b: number): Rect => ({ x: r.x + l, y: r.y + t, w: r.w - l + rr, h: r.h - t + b })

/** Qt drawText(QRectF, flags) with AlignVCenter (or AlignTop when top). */
export function drawIn(g: CanvasRenderingContext2D, r: Rect, s: string, f: Font, c: string, align: Align = 'left', top = false) {
  if (!top) { textIn(g, r.x, r.y, r.w, r.h, s, f, c, align); return }
  const base = r.y + ascent(g, f)
  const w = width(g, s, f)
  text(g, align === 'left' ? r.x : align === 'right' ? r.x + r.w - w : r.x + (r.w - w) / 2, base, s, f, c)
}
/** Qt's capHeight (≈ 0.73 em for the bundled faces). */
export const capHeight = (f: Font) => f.px * 0.73
export const lineHeight = (g: CanvasRenderingContext2D, f: Font) => ascent(g, f) + descent(g, f)

/** Word-wrapped lines (Qt::TextWordWrap). */
export function wrapLines(g: CanvasRenderingContext2D, s: string, f: Font, w: number): string[] {
  setFont(g, f)
  const out: string[] = []
  for (const para of s.split('\n')) {
    let cur = ''
    for (const word of para.split(' ')) {
      if (!word) continue
      const t = cur ? cur + ' ' + word : word
      if (!cur || width(g, t) <= w) cur = t
      else { out.push(cur); cur = word }
    }
    out.push(cur)
  }
  return out
}
/** Height of a wrapped text (Qt boundingRect(…, TextWordWrap)). */
export function wrappedHeight(g: CanvasRenderingContext2D, s: string, f: Font, w: number): number {
  return wrapLines(g, s, f, w).length * Math.ceil(lineHeight(g, f))
}
/** Draws a wrapped text from the top of r. */
export function drawWrapped(g: CanvasRenderingContext2D, r: Rect, s: string, f: Font, c: string, align: Align = 'left') {
  const lh = Math.ceil(lineHeight(g, f)), a = ascent(g, f)
  wrapLines(g, s, f, r.w).forEach((l, i) => {
    const w = align === 'left' ? 0 : width(g, l, f)
    text(g, align === 'left' ? r.x : align === 'right' ? r.x + r.w - w : r.x + (r.w - w) / 2, r.y + a + i * lh, l, f, c)
  })
}

export function fillRect(g: CanvasRenderingContext2D, r: Rect, c: string | CanvasGradient) { g.fillStyle = c; g.fillRect(r.x, r.y, r.w, r.h) }
export function strokeRect(g: CanvasRenderingContext2D, r: Rect, c: string, lw = 1) {
  g.strokeStyle = c; g.lineWidth = lw; g.strokeRect(r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1)
}
export function roundRect(g: CanvasRenderingContext2D, r: Rect, rad: number, fill: string | null, stroke: string | null, lw = 1) {
  g.beginPath()
  if (stroke) g.roundRect(r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1, rad); else g.roundRect(r.x, r.y, r.w, r.h, rad)
  if (fill) { g.fillStyle = fill; g.fill() }
  if (stroke) { g.strokeStyle = stroke; g.lineWidth = lw; g.stroke() }
}
export function dot(g: CanvasRenderingContext2D, x: number, y: number, r: number, c: string) {
  g.fillStyle = c; g.beginPath(); g.ellipse(x, y, r, r, 0, 0, Math.PI * 2); g.fill()
}
export function seg(g: CanvasRenderingContext2D, x0: number, y0: number, x1: number, y1: number, c: string, lw = 1, dash: number[] = []) {
  g.strokeStyle = c; g.lineWidth = lw; g.setLineDash(dash); g.beginPath(); g.moveTo(x0, y0); g.lineTo(x1, y1); g.stroke(); g.setLineDash([])
}

/** "• SUMMARY ─────": amber dot, amber bold letter-spaced text, 1 px hairline to `right`. */
export function sectionHeading(g: CanvasRenderingContext2D, x: number, yMid: number, rightX: number, s: string, px = 11) {
  dot(g, x + 2.5, yMid, 2.6, eco.amber())
  const f = mono(px, 700, 2)
  text(g, x + 11, yMid + capHeight(f) / 2, s, f, eco.amberText())
  const tx = x + 11 + width(g, s, f) + 10
  const gr = g.createLinearGradient(tx, 0, rightX, 0)
  gr.addColorStop(0, mix(pal().bg, pal().accent, 0.25)); gr.addColorStop(1, mix(pal().bg, pal().border, 0.35))
  g.fillStyle = gr; g.fillRect(tx, Math.floor(yMid), rightX - tx, 1)
}
/** Letter-spaced micro label; returns its advance. */
export function micro(g: CanvasRenderingContext2D, x: number, yBase: number, s: string, c: string, px = 9, ls = 2.5): number {
  return text(g, x, yBase, s, mono(px, 400, ls), c)
}

export interface TipRow { swatch: string; label: string; value: string }
/** eco::tooltip: rows of (swatch, label, value) under a muted title, at the cursor + offset, kept inside bounds. */
export function tooltip(g: CanvasRenderingContext2D, cx: number, cy: number, title: string, rows: TipRow[], bounds: Rect, square = false, off: [number, number] = [25, 20]): Rect {
  const ft = mono(11), fv = mono(11, 700), fl = mono(11, 700)
  let wLab = 0, wVal = 0
  for (const r of rows) { wLab = Math.max(wLab, width(g, r.label, fl)); wVal = Math.max(wVal, width(g, r.value, fv)) }
  const sw = 8, gap = 10, lh = 20
  const w = Math.max(width(g, title, ft), sw + 6 + wLab + (wLab > 0 ? gap : 0) + wVal) + 22
  const h = 10 + (title ? lh : 0) + rows.length * lh + 8
  const box = R(cx + off[0], cy + off[1], w, h)
  if (right(box) > right(bounds) - 4) box.x = cx - off[0] - w
  if (bottom(box) > bottom(bounds) - 4) box.y = cy - 6 - h
  if (box.y < bounds.y + 2) box.y = bounds.y + 2
  if (box.x < bounds.x + 2) box.x = bounds.x + 2
  roundRect(g, box, 3, rgba(8, 5, 2, 245), alpha(mix(pal().accent, pal().bg, 0.45), 200))
  let y = box.y + 10
  if (title) { text(g, box.x + 11, y + ascent(g, ft), title, ft, C('#9b9b98')); y += lh }
  for (const r of rows) {
    const yc = y + lh / 2 - 2
    if (square) { g.fillStyle = r.swatch; g.fillRect(box.x + 11, yc - 4, 8, 8) } else dot(g, box.x + 15, yc, 4, r.swatch)
    let x = box.x + 11 + sw + 6
    if (r.label) { text(g, x, yc + capHeight(fl) / 2, r.label, fl, C('#e1dfd9')); x = box.x + 11 + sw + 6 + wLab + gap }
    text(g, x, yc + capHeight(fv) / 2, r.value, fv, C('#f5f2eb'))
    y += lh
  }
  return box
}
/** Filled-amber (selected) or plain segmented button. */
export function button(g: CanvasRenderingContext2D, r: Rect, s: string, sel: boolean, hover = false, px = 11, enabled = true) {
  if (sel) roundRect(g, r, 2, eco.amberFill(), null)
  drawIn(g, r, s, mono(px, 700, 0.6), sel ? onAccent() : !enabled ? eco.txtFaint() : hover ? eco.amber() : C('#8a8781'), 'center')
}
/** Small pill "• Hold". */
export function pill(g: CanvasRenderingContext2D, r: Rect, s: string, fill: string, fg: string, withDot: boolean, radius: number) {
  roundRect(g, r, radius, fill, null)
  const f = mono(9, 700, 0.4)
  if (withDot) {
    const tw = width(g, s, f)
    const x0 = r.x + r.w / 2 - (tw + 7) / 2
    dot(g, x0 + 2, r.y + r.h / 2, 2, fg)
    drawIn(g, R(x0 + 7, r.y, tw + 2, r.h), s, f, fg)
  } else drawIn(g, r, s, f, fg, 'center')
}
/** Corner bracket at the top-left of a box. */
export function bracket(g: CanvasRenderingContext2D, r: Rect, c: string) {
  const x = r.x + 5, y = r.y + 5
  seg(g, x, y, x + 8, y, c, 1.2); seg(g, x, y, x, y + 8, c, 1.2)
}
/** i18n::locale().toString(date, pattern) for the patterns the economy pages use: yyyy yy MMMM MMM MM M dd d HH mm.
 *  `d` is a "YYYY-MM-DD" day (read in UTC) or a Date (local time). */
export function qtDate(d: string | Date, pattern: string): string {
  const dt = typeof d === 'string' ? new Date(d.slice(0, 10) + 'T12:00:00Z') : d
  const utc = typeof d === 'string'
  const tz = utc ? { timeZone: 'UTC' } : {}
  const loc = locale()
  const Y = utc ? dt.getUTCFullYear() : dt.getFullYear(), Mo = (utc ? dt.getUTCMonth() : dt.getMonth()) + 1, D = utc ? dt.getUTCDate() : dt.getDate()
  const two = (n: number) => String(n).padStart(2, '0')
  return pattern.replace(/yyyy|yy|MMMM|MMM|MM|M|dd|d|HH|mm/g, (k) => {
    switch (k) {
      case 'yyyy': return String(Y)
      case 'yy': return two(Y % 100)
      case 'MMMM': return new Intl.DateTimeFormat(loc, { month: 'long', ...tz }).format(dt)
      case 'MMM': return new Intl.DateTimeFormat(loc, { month: 'short', ...tz }).format(dt)
      case 'MM': return two(Mo)
      case 'M': return String(Mo)
      case 'dd': return two(D)
      case 'd': return String(D)
      case 'HH': return two(dt.getHours())
      default: return two(dt.getMinutes())
    }
  })
}

/** A picture by URL for canvases (flags), cached; onLoad repaints once it arrives. */
const imgs = new Map<string, HTMLImageElement>()
export function image(url: string, onLoad?: () => void): HTMLImageElement {
  let i = imgs.get(url)
  if (!i) { i = new Image(); i.src = url; imgs.set(url, i) }
  if (!i.complete && onLoad) i.addEventListener('load', onLoad, { once: true })
  return i
}
export function drawImage(g: CanvasRenderingContext2D, url: string, x: number, y: number, w: number, h: number, onLoad?: () => void) {
  const i = image(url, onLoad)
  if (i.complete && i.naturalWidth) g.drawImage(i, x, y, w, h)
}

/** chart::range: min / max of the finite values with a margin. */
export function range(v: number[], margin: number): [number, number] {
  let lo = Infinity, hi = -Infinity
  for (const x of v) if (Number.isFinite(x)) { lo = Math.min(lo, x); hi = Math.max(hi, x) }
  if (!Number.isFinite(lo)) return [0, 1]
  if (hi === lo) { const d = Math.abs(lo) * 0.01 + 1e-9; lo -= d; hi += d }
  const m = (hi - lo) * margin
  return [lo - m, hi + m]
}
/** chart::sparkline: a line through the values (4 % margin). */
export function sparkline(g: CanvasRenderingContext2D, r: Rect, v: number[], c: string, lw = 1.3) {
  if (v.length < 2) return
  const [lo, hi] = range(v, 0.04)
  const dx = r.w / (v.length - 1)
  g.beginPath()
  let started = false
  v.forEach((x, i) => {
    if (!Number.isFinite(x)) return
    const px = r.x + i * dx, py = r.y + r.h - ((x - lo) / (hi - lo)) * r.h
    if (started) g.lineTo(px, py); else { g.moveTo(px, py); started = true }
  })
  if (!started) return
  g.strokeStyle = c; g.lineWidth = lw; g.lineJoin = 'miter'; g.stroke()
}
