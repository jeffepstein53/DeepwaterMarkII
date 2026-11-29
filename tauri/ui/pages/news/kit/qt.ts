// QPainter-like helpers for the News pages' canvases: fonts as the Qt app's theme::mono / sans / condensed / display
// (px, weight, letter spacing in px), text in a rect with Qt's alignments, baseline text, eliding and word wrapping
// (QTextLayout-like), Qt date formats in the interface language, values in the theme (map).
import { FONT, map } from '../../../core/theme'
import { locale } from '../../../core/i18n'

export const W = { Normal: 400, Medium: 500, DemiBold: 600, Bold: 700, ExtraBold: 800 }
export interface Font { css: string; ls: number; px: number }
const mk = (family: string) => (px: number, weight = 400, ls = 0): Font => ({ css: `${weight} ${px}px ${family}`, ls, px })
export const mono = mk(FONT.mono)
export const sans = mk(FONT.sans)
export const cond = mk(FONT.condensed)
export const disp = mk(FONT.display)
/** theme::map of a Deepwater colour */
export const M = map
/** theme::map(r, g, b, a) with a 0..255 */
export const rgba = (r: number, g: number, b: number, a = 255) => {
  const hex = '#' + [r, g, b].map((v) => v.toString(16).padStart(2, '0')).join('')
  const m = map(hex)
  if (a >= 255) return m
  return withAlpha(m, a)
}
export function withAlpha(c: string, a: number): string {
  if (c.startsWith('#')) {
    const h = c.slice(1, 7)
    return `rgba(${parseInt(h.slice(0, 2), 16)},${parseInt(h.slice(2, 4), 16)},${parseInt(h.slice(4, 6), 16)},${+(a / 255).toFixed(3)})`
  }
  const m = /rgba?\(([^)]+)\)/.exec(c)
  if (!m) return c
  const p = m[1].split(',').map((v) => parseFloat(v))
  return `rgba(${p[0]},${p[1]},${p[2]},${+(a / 255).toFixed(3)})`
}

function setFont(g: CanvasRenderingContext2D, f: Font) { g.font = f.css; (g as any).letterSpacing = `${f.ls}px` }
export function tw(g: CanvasRenderingContext2D, s: string, f: Font): number {
  setFont(g, f)
  const w = g.measureText(s).width
  ;(g as any).letterSpacing = '0px'
  return w
}
export type HAlign = 'left' | 'right' | 'center'
/** drawText(QRectF(x, y, w, h), Align… | AlignVCenter, s) */
export function textIn(g: CanvasRenderingContext2D, s: string, x: number, y: number, w: number, h: number, f: Font, color: string, align: HAlign = 'left') {
  setFont(g, f)
  g.fillStyle = color
  g.textBaseline = 'middle'
  g.textAlign = 'left'
  const width = g.measureText(s).width
  const tx = align === 'left' ? x : align === 'right' ? x + w - width : x + (w - width) / 2
  // Qt centres the font's ascent + descent box; for these fonts that sits ~0.5 px below the em-box middle
  g.fillText(s, tx + (align === 'right' ? f.ls : 0), y + h / 2 + f.px * 0.04)
  ;(g as any).letterSpacing = '0px'
}
/** drawText(QPointF(x, baseline), s) */
export function textAt(g: CanvasRenderingContext2D, s: string, x: number, baseline: number, f: Font, color: string) {
  setFont(g, f)
  g.fillStyle = color
  g.textBaseline = 'alphabetic'
  g.textAlign = 'left'
  g.fillText(s, x, baseline)
  ;(g as any).letterSpacing = '0px'
}
/** QFontMetrics::elidedText(ElideRight) with "…" or a custom tail */
export function elide(g: CanvasRenderingContext2D, s: string, f: Font, w: number, tail = '…'): string {
  if (tw(g, s, f) <= w) return s
  let lo = 0, hi = s.length
  while (lo < hi) { const m = (lo + hi + 1) >> 1; if (tw(g, s.slice(0, m) + tail, f) <= w) lo = m; else hi = m - 1 }
  return lo > 0 ? s.slice(0, lo) + tail : ''
}
/** QTextLayout line breaking: at spaces and after a hyphen inside a word ("third-|quarter"); a word longer than the
 *  line is broken; lines trimmed */
export function wrapLines(g: CanvasRenderingContext2D, text: string, f: Font, width: number): string[] {
  const out: string[] = []
  const L = 'A-Za-z\u00C0-\u024F'
  const hy = new RegExp(`(?<=[${L}]-)(?=[${L}])`)
  for (const para of text.split('\n')) {
    const toks: { t: string; sp: boolean }[] = []
    for (const word of para.split(/\s+/).filter(Boolean)) word.split(hy).forEach((t, i) => toks.push({ t, sp: i === 0 }))
    let line = ''
    for (const { t, sp } of toks) {
      const cand = line ? line + (sp ? ' ' : '') + t : t
      if (tw(g, cand, f) <= width) { line = cand; continue }
      if (line) { out.push(line); line = '' }
      let rest = t
      while (tw(g, rest, f) > width && rest.length > 1) {   // longer than the line: broken
        let n = rest.length
        while (n > 1 && tw(g, rest.slice(0, n), f) > width) n--
        out.push(rest.slice(0, n)); rest = rest.slice(n)
      }
      line = rest
    }
    out.push(line)
  }
  while (out.length > 1 && out[out.length - 1] === '') out.pop()
  return out
}
/** The feed's wrap(): lines, the last one cut with "..." past maxLines */
export function wrapMax(g: CanvasRenderingContext2D, text: string, f: Font, width: number, maxLines: number, tail = '...'): string[] {
  const out = wrapLines(g, text, f, width)
  if (maxLines > 0 && out.length > maxLines) {
    let last = out[maxLines - 1]
    while (last && tw(g, last + tail, f) > width) last = last.slice(0, -1)
    const r = out.slice(0, maxLines)
    r[maxLines - 1] = last.trim() + tail
    return r
  }
  return out
}
/** a measuring context for layouts made outside paint */
let mctx: CanvasRenderingContext2D | null = null
export function measureCtx(): CanvasRenderingContext2D {
  if (!mctx) mctx = document.createElement('canvas').getContext('2d')!
  return mctx
}

export function line(g: CanvasRenderingContext2D, x1: number, y1: number, x2: number, y2: number) { g.beginPath(); g.moveTo(x1, y1); g.lineTo(x2, y2); g.stroke() }
export function fill(g: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, c: string) { g.fillStyle = c; g.fillRect(x, y, w, h) }
/** drawRect of a 1 px pen on (x, y, w, h) adjusted by 0.5 like the Qt code's r.adjusted(0.5, 0.5, -0.5, -0.5) */
export function frame(g: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, c: string, lw = 1) {
  g.strokeStyle = c; g.lineWidth = lw; g.strokeRect(x + 0.5, y + 0.5, w - 1, h - 1)
}
export function rrect(g: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number) {
  g.beginPath()
  if ((g as any).roundRect) (g as any).roundRect(x, y, w, h, r)
  else g.rect(x, y, w, h)
}
export function dot(g: CanvasRenderingContext2D, x: number, y: number, r: number, c: string) { g.fillStyle = c; g.beginPath(); g.arc(x, y, r, 0, Math.PI * 2); g.fill() }
export function hit(r: Rect, x: number, y: number) { return x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h }
export interface Rect { x: number; y: number; w: number; h: number }

// ------------------------------------------------------------------------------------------------ dates (Qt formats)
interface Parts { y: number; M: number; d: number; H: number; m: number; s: number; wd: number }
const pfCache = new Map<string, Intl.DateTimeFormat>()
export function parts(t: Date | number | string, tz?: string): Parts {
  const d = new Date(t)
  if (!tz) return { y: d.getFullYear(), M: d.getMonth() + 1, d: d.getDate(), H: d.getHours(), m: d.getMinutes(), s: d.getSeconds(), wd: d.getDay() }
  let f = pfCache.get(tz)
  if (!f) pfCache.set(tz, (f = new Intl.DateTimeFormat('en-US', { timeZone: tz, year: 'numeric', month: 'numeric', day: 'numeric', hour: 'numeric', minute: 'numeric', second: 'numeric', hourCycle: 'h23', weekday: 'short' })))
  const o: Record<string, string> = {}
  for (const p of f.formatToParts(d)) o[p.type] = p.value
  const wd = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'].indexOf(o.weekday)
  return { y: +o.year, M: +o.month, d: +o.day, H: +o.hour % 24, m: +o.minute, s: +o.second, wd }
}
const nameCache = new Map<string, string[]>()
function names(kind: 'monthShort' | 'monthLong' | 'dayShort' | 'dayLong'): string[] {
  const loc = locale()
  const k = loc + kind
  let n = nameCache.get(k)
  if (n) return n
  if (kind.startsWith('month')) {
    const f = new Intl.DateTimeFormat(loc, { month: kind === 'monthShort' ? 'short' : 'long', timeZone: 'UTC' })
    n = Array.from({ length: 12 }, (_, i) => f.format(new Date(Date.UTC(2026, i, 15))))
  } else {
    const f = new Intl.DateTimeFormat(loc, { weekday: kind === 'dayShort' ? 'short' : 'long', timeZone: 'UTC' })
    n = Array.from({ length: 7 }, (_, i) => f.format(new Date(Date.UTC(2026, 10, 1 + i))))   // 1 Nov 2026 is a Sunday
  }
  nameCache.set(k, n)
  return n
}
const two = (n: number) => String(n).padStart(2, '0')
/** QLocale::toString(date, "ddd d MMM yyyy, HH:mm") in the interface language; tz: an IANA zone, local when omitted */
export function qdate(t: Date | number | string, pattern: string, tz?: string): string {
  const p = parts(t, tz)
  return pattern.replace(/dddd|ddd|dd|d|MMMM|MMM|MM|M|yyyy|yy|HH|H|mm|ss/g, (k) => {
    switch (k) {
      case 'dddd': return names('dayLong')[p.wd]
      case 'ddd': return names('dayShort')[p.wd]
      case 'dd': return two(p.d)
      case 'd': return String(p.d)
      case 'MMMM': return names('monthLong')[p.M - 1]
      case 'MMM': return names('monthShort')[p.M - 1]
      case 'MM': return two(p.M)
      case 'M': return String(p.M)
      case 'yyyy': return String(p.y)
      case 'yy': return two(p.y % 100)
      case 'HH': return two(p.H)
      case 'H': return String(p.H)
      case 'mm': return two(p.m)
      case 'ss': return two(p.s)
    }
    return k
  })
}
/** a calendar date "YYYY-MM-DD" (UTC noon, so formats never shift a day) */
export const isoDay = (s: string) => new Date(s.slice(0, 10) + 'T12:00:00Z')
export function dayKey(t: Date | number | string, tz?: string): string { const p = parts(t, tz); return `${p.y}-${two(p.M)}-${two(p.d)}` }
export function addDays(iso: string, n: number): string { const d = isoDay(iso); d.setUTCDate(d.getUTCDate() + n); return d.toISOString().slice(0, 10) }
/** qdate of a "YYYY-MM-DD" day */
export const qday = (iso: string, pattern: string) => qdate(isoDay(iso), pattern, 'UTC')
/** today, local */
export const todayKey = () => dayKey(Date.now())

/** English number with fixed decimals ("-0.0" → "0.0") */
export function numF(v: number, d: number): string {
  const s = v.toLocaleString('en-US', { minimumFractionDigits: d, maximumFractionDigits: d, useGrouping: true })
  return /^-0(\.0*)?$/.test(s) ? s.slice(1) : s
}
