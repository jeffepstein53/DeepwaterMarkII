// Painting kit of the Account pages (the Qt app's src/pages/account/AccountKit + TrCharts). Colours are the values
// measured on the Account reference frames (docs/reference/Account/_shared-notes.md), this tab's chart palette, mapped
// onto the current theme with map(). Canvas helpers mirror the QPainter calls of the Qt code so the ports read alike.
import { map, alpha, mix, FONT, themeRevision } from '../../core/theme'
import { num } from '../../core/format'
import { lang, t } from '../../core/i18n'

const D = {
  page: '#040302', toolbar: '#0f0a02', toolbar2: '#140f03', panel: '#0c0601', panel2: '#0d0802', input: '#050401',
  border: '#3a351b', borderSide: '#2c2512', divider: '#2d2a15', bracketTL: '#615942', bracketBR: '#776f59',
  bracketHi: '#efd860', accent: '#fdd51f', accentHi: '#ffda44', tabText: '#fde695', selector: '#f0d878',
  label: '#e6c200', big: '#ffd709',
  cyanBar: '#1ddbf0', cyanBig: '#3adae5', cyanDot: '#2bc3d3', cyanLine: '#3fd0de', cyanText: '#3fc6ee',
  redBar: '#ff817d', redBig: '#f78a8b', redDot: '#ef786e', redText: '#e0605a',
  neutralBar: '#9c9788',
  white: '#ece8de', white2: '#f4f1ea', grey: '#a29c8c', dim: '#8a8478', faint: '#5d584c', ghost: '#3d3a32',
  grid: '#1b170b', zero: '#4c4937', axis: '#9a958a', category: '#e3e0db', axisLine: '#47433b',
  hoverBand: '#312c28', tipBg: '#0f0602', tipBorder: '#544f2d',
}
export type Colors = typeof D
let cache: Colors | null = null, cacheRev = -1
/** The Account palette mapped onto the current theme. */
export function c(): Colors {
  const rev = themeRevision()
  if (!cache || rev !== cacheRev) {
    cache = Object.fromEntries(Object.entries(D).map(([k, v]) => [k, map(v)])) as Colors
    cacheRev = rev
  }
  return cache
}
export const M = map

// ------------------------------------------------------------------------------------------------- fonts
export interface Font { css: string; sp: number; px: number }
export const font = (family: string, px: number, weight: number, sp = 0): Font => ({ css: `${weight} ${px}px ${family}`, sp, px })
/** JetBrains Mono (numbers, titles). */
export const mono = (px: number, bold = false, sp = 0) => font(FONT.mono, px, bold ? 700 : 400, sp)
export const monoW = (px: number, weight: number, sp = 0) => font(FONT.mono, px, weight, sp)
/** Chart sans (axis and category labels): Inter. */
export const chart = (px: number, bold = false) => font(FONT.sans, px, bold ? 600 : 400)
export const sans = (px: number, weight = 400) => font(FONT.sans, px, weight)
/** Condensed (account names, footnotes, radar labels): Rajdhani. */
export const cond = (px: number, bold = false) => font(FONT.condensed, px, bold ? 700 : 600)
export const condW = (px: number, weight: number) => font(FONT.condensed, px, weight)

const native = typeof CanvasRenderingContext2D !== 'undefined' && 'letterSpacing' in CanvasRenderingContext2D.prototype
const spacing = new WeakMap<CanvasRenderingContext2D, number>()
export function setFont(g: CanvasRenderingContext2D, f: Font) {
  g.font = f.css
  spacing.set(g, f.sp)
  if (native) (g as any).letterSpacing = `${f.sp}px`
}
/** Advance width with the letter spacing (Qt's horizontalAdvance). */
export function textW(g: CanvasRenderingContext2D, s: string, f?: Font): number {
  if (f) setFont(g, f)
  const sp = spacing.get(g) ?? 0
  if (native) return g.measureText(s).width
  return g.measureText(s).width + sp * [...s].length
}
export function ascent(g: CanvasRenderingContext2D): number {
  const m = g.measureText('Mg')
  return m.fontBoundingBoxAscent ?? m.actualBoundingBoxAscent ?? 10
}
function descent(g: CanvasRenderingContext2D): number {
  const m = g.measureText('Mg')
  return m.fontBoundingBoxDescent ?? m.actualBoundingBoxDescent ?? 3
}
/** Text at a baseline point, in the current fill style. */
export function text(g: CanvasRenderingContext2D, x: number, y: number, s: string) {
  const sp = spacing.get(g) ?? 0
  g.textAlign = 'left'
  g.textBaseline = 'alphabetic'
  if (native || !sp) { g.fillText(s, x, y); return }
  for (const ch of s) { g.fillText(ch, x, y); x += g.measureText(ch).width + sp }
}
export interface R { x: number; y: number; w: number; h: number }
export const rect = (x: number, y: number, w: number, h: number): R => ({ x, y, w, h })
export const inR = (r: R, x: number, y: number) => x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
export const adj = (r: R, a: number, b: number, cc: number, d: number): R => ({ x: r.x + a, y: r.y + b, w: r.w - a + cc, h: r.h - b + d })
export const A = { L: 1, R: 2, H: 4, T: 0x20, B: 0x40, V: 0x80, C: 0x84, WRAP: 0x1000 }
export function elide(g: CanvasRenderingContext2D, s: string, w: number): string {
  if (textW(g, s) <= w) return s
  const chars = [...s]
  while (chars.length && textW(g, chars.join('') + '…') > w) chars.pop()
  return chars.join('') + '…'
}
export function wrap(g: CanvasRenderingContext2D, s: string, w: number): string[] {
  const out: string[] = []
  for (const para of s.split('\n')) {
    let line = ''
    for (const word of para.split(/(\s+)/)) {
      if (!word) continue
      const tryLine = line + word
      if (line && textW(g, tryLine.trimEnd()) > w && word.trim()) { out.push(line.trimEnd()); line = word.trimStart() }
      else line = tryLine
    }
    out.push(line.trimEnd())
  }
  return out
}
export function lineH(g: CanvasRenderingContext2D) { return ascent(g) + descent(g) }
/** QPainter::drawText(rect, flags, text). Returns the bounding height used (wrapped text). */
export function textIn(g: CanvasRenderingContext2D, r: R, flags: number, s: string): number {
  const lines = flags & A.WRAP ? wrap(g, s, r.w) : s.split('\n')
  const asc = ascent(g), lh = lineH(g)
  const total = lines.length * lh
  let y = flags & A.V ? r.y + (r.h - total) / 2 : flags & A.B ? r.y + r.h - total : r.y
  for (const l of lines) {
    const w = textW(g, l)
    const x = flags & A.H ? r.x + (r.w - w) / 2 : flags & A.R ? r.x + r.w - w : r.x
    text(g, x, y + asc, l)
    y += lh
  }
  return total
}
export function wrapHeight(g: CanvasRenderingContext2D, f: Font, s: string, w: number) { setFont(g, f); return wrap(g, s, w).length * lineH(g) }

// ------------------------------------------------------------------------------------------------- formats
export function ccySymbol(ccy: string): string {
  const k = (ccy || '').toUpperCase()
  if (k === 'USD' || !k) return '$'
  if (k === 'EUR') return '€'
  if (k === 'GBP') return '£'
  if (k === 'JPY') return '¥'
  if (k === 'AUD') return 'A$'
  if (k === 'CAD') return 'C$'
  if (k === 'NZD') return 'NZ$'
  return k + ' '
}
const fin = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v)
export const dash = '—'
/** "$1,805.00", "-$100.00". */
export function money(v: number | null | undefined, ccy: string, d = 2): string {
  if (!fin(v)) return dash
  const n = num(Math.abs(v), d)
  const zero = n === num(0, d)
  return (v < 0 && !zero ? '-' : '') + ccySymbol(ccy) + n
}
/** "+$55.50". */
export function signedMoney(v: number | null | undefined, ccy: string, d = 2): string {
  if (!fin(v)) return dash
  const n = num(Math.abs(v), d)
  if (n === num(0, d)) return ccySymbol(ccy) + n
  return (v < 0 ? '-' : '+') + ccySymbol(ccy) + n
}
/** "$1.5K", "−$200". */
export function axisMoney(v: number, ccy: string): string {
  const a = Math.abs(v)
  let n: string
  if (a >= 1e6) n = num(a / 1e6, 1) + 'M'
  else if (a >= 1000) n = num(a / 1000, 1) + 'K'
  else n = num(a, a === Math.floor(a) ? 0 : 2)
  return (v < -1e-9 ? '−' : '') + ccySymbol(ccy) + n
}
/** 4,155.5 / 0.70001 / 0.5 (trailing zeros trimmed). */
export function trimNum(v: number | null | undefined, maxDec: number): string {
  if (!fin(v)) return dash
  let s = num(v, maxDec)
  if (s.includes('.')) { s = s.replace(/0+$/, ''); if (s.endsWith('.')) s = s.slice(0, -1) }
  return s
}
export function signedNum(v: number, d: number): string {
  const s = num(Math.abs(v), d)
  return s === num(0, d) ? s : (v > 0 ? '+' : '-') + s
}
function monthShort(m: number): string {
  // English as in the reference ("Sept"); French: 3–4 letters without the locale's dot, so dates keep their width
  if (lang() === 'fr') return ['janv', 'févr', 'mars', 'avr', 'mai', 'juin', 'juil', 'août', 'sept', 'oct', 'nov', 'déc'][m - 1]
  return ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sept', 'Oct', 'Nov', 'Dec'][m - 1]
}
const p2 = (n: number) => String(n).padStart(2, '0')
/** "18 Oct 26, 22:37" local. */
export function tradeDate(ms: number | null | undefined): string {
  if (!fin(ms)) return dash
  const d = new Date(ms)
  return `${p2(d.getDate())} ${monthShort(d.getMonth() + 1)} ${p2(d.getFullYear() % 100)}, ${p2(d.getHours())}:${p2(d.getMinutes())}`
}
/** "16 Aug 2026, 20:34". */
export function longDate(ms: number | null | undefined): string {
  if (!fin(ms)) return dash
  const d = new Date(ms)
  return `${d.getDate()} ${monthShort(d.getMonth() + 1)} ${d.getFullYear()}, ${p2(d.getHours())}:${p2(d.getMinutes())}`
}
/** Qt's QLocale short month name of the interface ("Apr" / "avr."). */
export function localeMonth(m: number): string {
  return lang() === 'fr' ? ['janv.', 'févr.', 'mars', 'avr.', 'mai', 'juin', 'juil.', 'août', 'sept.', 'oct.', 'nov.', 'déc.'][m - 1]
    : ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'][m - 1]
}
export function held(h: number | null | undefined): string {
  if (!fin(h)) return dash
  if (h < 1) return `${Math.round(h * 60)}m`
  if (h >= 100) return t('account', '%1d', num(h / 24, 1))
  return num(h, 1) + 'h'
}
const UNITS = ['units', 'barrels', 'coins', 'shares', 'contracts', 'gallons', 'bushels', 'tonnes']
export function unitLabel(u: string) { return UNITS.includes(u) ? t('account', u) : u }
const TAGS = ['METAL', 'INDEX', 'ENERGY', 'AGRI', 'STOCK', 'BOND']
export function tagLabel(tag: string) { return TAGS.includes(tag) ? t('account', tag) : tag }
export const sideName = (s: 'long' | 'short') => (s === 'long' ? 'LONG' : 'SHORT')

// ------------------------------------------------------------------------------------------------- painting
function line(g: CanvasRenderingContext2D, x1: number, y1: number, x2: number, y2: number) { g.beginPath(); g.moveTo(x1, y1); g.lineTo(x2, y2); g.stroke() }
export { line as drawLine }
export function roundRect(g: CanvasRenderingContext2D, r: R, rad: number) {
  g.beginPath()
  if ((g as any).roundRect) (g as any).roundRect(r.x, r.y, r.w, r.h, rad)
  else g.rect(r.x, r.y, r.w, r.h)
}
export function fillRect(g: CanvasRenderingContext2D, r: R, col: string) { g.fillStyle = col; g.fillRect(r.x, r.y, r.w, r.h) }

/** Panel frame: bg, 1 px border, corner brackets (highlight: four bright yellow brackets with 12 px arms). */
export function panelFrame(g: CanvasRenderingContext2D, r: R, hi = false) {
  const k = c()
  g.save()
  fillRect(g, r, k.panel)
  if (hi) {
    const gr = g.createLinearGradient(r.x, 0, r.x + r.w, 0)
    const edge = map('rgba(80,60,5,0.086)')
    gr.addColorStop(0, edge); gr.addColorStop(0.04, 'rgba(0,0,0,0)'); gr.addColorStop(0.96, 'rgba(0,0,0,0)'); gr.addColorStop(1, edge)
    g.fillStyle = gr; g.fillRect(r.x, r.y, r.w, r.h)
    g.strokeStyle = map('#201805'); g.lineWidth = 1
    g.strokeRect(r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1)
    g.strokeStyle = k.bracketHi; g.lineWidth = 2; g.lineCap = 'butt'
    const L = 12, x0 = r.x + 1, y0 = r.y + 1, x1 = r.x + r.w - 1, y1 = r.y + r.h - 1
    const corner = (ox: number, oy: number, dx: number, dy: number) => { line(g, ox, oy, ox + dx * L, oy); line(g, ox, oy, ox, oy + dy * L) }
    corner(x0, y0, 1, 1); corner(x1, y0, -1, 1); corner(x0, y1, 1, -1); corner(x1, y1, -1, -1)
  } else {
    g.strokeStyle = k.borderSide; g.lineWidth = 1
    g.strokeRect(r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1)
    g.strokeStyle = k.border; line(g, r.x, r.y + 0.5, r.x + r.w - 1, r.y + 0.5)
    g.lineWidth = 2; g.lineCap = 'butt'
    g.strokeStyle = k.bracketTL
    const tx = r.x + 7, ty = r.y + 7
    line(g, tx, ty, tx + 9, ty); line(g, tx, ty - 1, tx, ty + 9)
    g.strokeStyle = k.bracketBR
    const bx = r.x + r.w - 7, by = r.y + r.h - 7
    line(g, bx, by, bx - 9, by); line(g, bx, by + 1, bx, by - 9)
  }
  g.restore()
}

export function infoIcon(g: CanvasRenderingContext2D, r: R) {
  g.save()
  g.strokeStyle = map('#6b665a'); g.lineWidth = 1
  const cx = r.x + r.w / 2, cy = r.y + r.h / 2
  g.beginPath(); g.arc(cx, cy, 4.5, 0, Math.PI * 2); g.stroke()
  line(g, cx, cy - 0.5, cx, cy + 2.5)
  g.fillStyle = map('#6b665a'); g.fillRect(cx - 0.5, cy - 2.7, 1, 1)
  g.restore()
}

/** Title at (x+13, y+19) with an optional ⓘ; returns the ⓘ rect (null if none). */
export function panelTitle(g: CanvasRenderingContext2D, panel: R, title: string, info: boolean, col?: string, px = 10, sp = 3): R | null {
  g.save()
  const f = mono(px, false, sp)
  setFont(g, f)
  g.fillStyle = col || c().grey
  const x = panel.x + 13, y = panel.y + 19 + ascent(g) / 2 - 1
  text(g, x, y, title)
  let ir: R | null = null
  if (info) {
    ir = rect(x + textW(g, title) + 3, panel.y + 19 - 5.5, 11, 11)
    infoIcon(g, ir)
  }
  g.restore()
  return ir
}

export interface TipLine { text: string; color?: string; bold?: boolean; value?: string; valueColor?: string; valueBold?: boolean }
/** Tooltip: lines placed 22 px right/below the pointer, flipped inside bounds. */
export function tooltip(g: CanvasRenderingContext2D, at: { x: number; y: number }, lines: TipLine[], bounds: R) {
  if (!lines.length) return
  g.save()
  const f = mono(12, false, 0.3), fb = mono(12, true, 0.3)
  const lh = 19, pad = 12
  let w = 0
  for (const l of lines) {
    const a = textW(g, l.text, l.bold ? fb : f)
    const b = l.value ? textW(g, l.value, l.valueBold ? fb : f) : 0
    w = Math.max(w, a + b)
  }
  const box = rect(at.x + 22, at.y + 22, w + 2 * pad, lines.length * lh + 2 * pad - 4)
  if (box.x + box.w > bounds.x + bounds.w - 10) box.x = at.x - 26 - box.w
  if (box.y + box.h > bounds.y + bounds.h - 2) box.y = at.y - 12 - box.h
  if (box.x < bounds.x + 2) box.x = bounds.x + 2
  if (box.y < bounds.y + 2) box.y = bounds.y + 2
  const k = c()
  roundRect(g, adj(box, 0.5, 0.5, -0.5, -0.5), 3)
  g.fillStyle = k.tipBg; g.fill(); g.strokeStyle = k.tipBorder; g.lineWidth = 1; g.stroke()
  setFont(g, f)
  const asc = ascent(g)
  lines.forEach((l, i) => {
    const y = box.y + pad - 2 + asc + i * lh
    setFont(g, l.bold ? fb : f); g.fillStyle = l.color || k.white
    text(g, box.x + pad, y, l.text)
    if (l.value) {
      const x = box.x + pad + textW(g, l.text)
      setFont(g, l.valueBold ? fb : f); g.fillStyle = l.valueColor || k.white
      text(g, x, y, l.value)
    }
  })
  g.restore()
}

/** "Nice" ticks including zero over [lo, hi], extended to whole steps. */
export function ticks(lo: number, hi: number, n: number): { ticks: number[]; lo: number; hi: number } {
  lo = Math.min(lo, 0); hi = Math.max(hi, 0)
  if (hi - lo < 1e-9) hi = lo + 1
  const raw = (hi - lo) / Math.max(1, n)
  const mag = Math.pow(10, Math.floor(Math.log10(raw)))
  const f = raw / mag
  const step = (f <= 1 ? 1 : f <= 2 ? 2 : f <= 2.5 ? 2.5 : f <= 3 ? 3 : f <= 5 ? 5 : 10) * mag
  const a = Math.floor(lo / step + 1e-9) * step, b = Math.ceil(hi / step - 1e-9) * step
  const out: number[] = []
  for (let v = a; v <= b + step * 1e-6; v += step) out.push(Math.abs(v) < step * 1e-9 ? 0 : v)
  return { ticks: out, lo: a, hi: b }
}

const lighter = (col: string) => mix(col, map('#ffffff'), 0.28)
const NaNpt = (m: { x: number; y: number } | null) => !m || !Number.isFinite(m.x)

export interface VBars { plot: R; labels: string[]; values: number[]; colors?: string[]; yfmt?: (v: number) => string; labelEvery?: number; barWidth?: number; nticks?: number }
/** Vertical bars; returns the hovered category (-1 if none). */
export function drawVBars(g: CanvasRenderingContext2D, b: VBars, anim: number, mouse: { x: number; y: number } | null): number {
  const n = b.values.length
  if (!n) return -1
  let lo = 0, hi = 0
  for (const v of b.values) { lo = Math.min(lo, v); hi = Math.max(hi, v) }
  const tk = ticks(lo, hi, b.nticks ?? 7)
  const r = b.plot, k = c()
  const Y = (v: number) => r.y + r.h - (v - tk.lo) / (tk.hi - tk.lo) * r.h
  g.save()
  setFont(g, chart(11))
  g.lineWidth = 1
  for (const tv of tk.ticks) {
    const y = Math.round(Y(tv)) + 0.5
    g.strokeStyle = tv === 0 ? k.zero : k.grid
    line(g, r.x, y, r.x + r.w, y)
    g.fillStyle = k.axis
    textIn(g, rect(r.x - 80, y - 8, 72, 16), A.R | A.V, b.yfmt ? b.yfmt(tv) : String(tv))
  }
  const slot = r.w / n
  let hov = -1
  if (!NaNpt(mouse) && inR(adj(r, 0, -6, 0, 6), mouse!.x, mouse!.y)) hov = Math.max(0, Math.min(n - 1, Math.floor((mouse!.x - r.x) / slot)))
  if (hov >= 0) fillRect(g, rect(r.x + hov * slot, r.y, slot, r.h), alpha(k.hoverBand, 150))
  const bwIn = b.barWidth ?? 30
  const bw = bwIn < 1 ? Math.max(2, slot * bwIn) : Math.min(bwIn, slot * 0.8)
  const y0 = Y(0)
  for (let i = 0; i < n; i++) {
    const cx = r.x + (i + 0.5) * slot
    const y1 = Y(b.values[i] * anim)
    let col = b.colors?.[i] ?? (b.values[i] >= 0 ? k.cyanBar : k.redBar)
    if (i === hov) col = lighter(col)
    const top = Math.min(y0, y1) + (b.values[i] >= 0 ? 0 : 1)
    fillRect(g, rect(cx - bw / 2, top, bw, Math.abs(y1 - y0) - (b.values[i] >= 0 ? 0 : 1)), col)
    if (i % Math.max(1, b.labelEvery ?? 1) === 0 && i < b.labels.length) {
      g.fillStyle = k.axis
      textIn(g, rect(cx - 50, r.y + r.h + 8, 100, 16), A.C, b.labels[i])
    }
  }
  g.restore()
  return hov
}

export interface HBars { plot: R; labels: string[]; sub?: string[]; values: number[]; colors?: string[]; xfmt?: (v: number) => string; nticks?: number; anchorRight?: boolean; countAxis?: boolean }
export function drawHBars(g: CanvasRenderingContext2D, b: HBars, anim: number, mouse: { x: number; y: number } | null): number {
  const n = b.values.length
  if (!n) return -1
  let lo = 0, hi = 0
  for (const v of b.values) { lo = Math.min(lo, v); hi = Math.max(hi, v) }
  let a0: number, a1: number, tk: number[]
  if (b.countAxis) {
    const step = Math.max(1, Math.ceil(hi / 5))
    a0 = 0; a1 = step * 5
    while (a1 - step >= hi && a1 > step) a1 -= step
    tk = []
    for (let v = 0; v <= a1 + 1e-9; v += step) tk.push(v)
  } else { const x = ticks(lo, hi, b.nticks ?? 6); tk = x.ticks; a0 = x.lo; a1 = x.hi }
  const r = b.plot, k = c()
  const X = (v: number) => r.x + (v - a0) / (a1 - a0) * r.w
  g.save()
  setFont(g, chart(11))
  g.lineWidth = 1
  for (const tv of tk) {
    const x = Math.round(X(tv)) + 0.5
    g.strokeStyle = k.grid; line(g, x, r.y, x, r.y + r.h)
    g.fillStyle = k.axis
    textIn(g, rect(x - 40, r.y + r.h + 7, 80, 16), A.C, b.xfmt ? b.xfmt(tv) : String(tv))
  }
  const pitch = r.h / n
  let hov = -1
  if (!NaNpt(mouse) && inR(rect(r.x - 110, r.y, r.w + 110, r.h), mouse!.x, mouse!.y)) hov = Math.max(0, Math.min(n - 1, Math.floor((mouse!.y - r.y) / pitch)))
  const x0 = X(0)
  if (hov >= 0) fillRect(g, rect(r.x, r.y + hov * pitch, r.w, pitch), k.hoverBand)
  for (let i = 0; i < n; i++) {
    const cy = r.y + (i + 0.5) * pitch
    const x1 = X(b.values[i] * anim)
    let col = b.colors?.[i] ?? (b.values[i] >= 0 ? k.cyanBar : k.redBar)
    if (i === hov) col = lighter(col)
    fillRect(g, rect(Math.min(x0, x1), cy - 10, Math.abs(x1 - x0), 20), col)
    g.fillStyle = k.category
    const lr = rect(r.x - 160, cy - 14, 151, 28)
    if (b.sub && b.sub[i]) {
      textIn(g, rect(lr.x, cy - 14, lr.w, 14), A.R | A.V, b.labels[i] ?? '')
      textIn(g, rect(lr.x, cy, lr.w, 14), A.R | A.V, b.sub[i])
    } else textIn(g, lr, A.R | A.V, b.labels[i] ?? '')
  }
  g.strokeStyle = k.axisLine
  const ax = Math.round(b.anchorRight ? r.x + r.w : x0) + 0.5
  line(g, ax, r.y, ax, r.y + r.h)
  g.restore()
  return hov
}

/** Monotone cubic (Fritsch–Carlson) through the points, softened (the Qt app's smoothPath). */
export function smoothPath(g: CanvasRenderingContext2D, p: { x: number; y: number }[]) {
  const n = p.length
  g.beginPath()
  if (!n) return
  g.moveTo(p[0].x, p[0].y)
  if (n < 3) { for (let i = 1; i < n; i++) g.lineTo(p[i].x, p[i].y); return }
  const d: number[] = [], m: number[] = new Array(n).fill(0)
  for (let i = 0; i < n - 1; i++) d.push((p[i + 1].y - p[i].y) / Math.max(1e-9, p[i + 1].x - p[i].x))
  m[0] = d[0]; m[n - 1] = d[n - 2]
  for (let i = 1; i < n - 1; i++) m[i] = d[i - 1] * d[i] <= 0 ? 0 : (d[i - 1] + d[i]) / 2
  for (let i = 0; i < n - 1; i++) {
    if (d[i] === 0) { m[i] = m[i + 1] = 0; continue }
    const a = m[i] / d[i], b = m[i + 1] / d[i], h = a * a + b * b
    if (h > 9) { const tt = 3 / Math.sqrt(h); m[i] = tt * a * d[i]; m[i + 1] = tt * b * d[i] }
  }
  for (let i = 0; i < n; i++) m[i] *= 0.55
  for (let i = 0; i < n - 1; i++) {
    const dx = (p[i + 1].x - p[i].x) / 3
    g.bezierCurveTo(p[i].x + dx, p[i].y + m[i] * dx, p[i + 1].x - dx, p[i + 1].y - m[i + 1] * dx, p[i + 1].x, p[i + 1].y)
  }
}

export function chevron(g: CanvasRenderingContext2D, cx: number, cy: number, s: number, col: string, w = 1.6, up = false) {
  g.save(); g.strokeStyle = col; g.lineWidth = w; g.lineCap = 'round'; g.lineJoin = 'round'
  const d = up ? -1 : 1
  g.beginPath(); g.moveTo(cx - s, cy - s / 2 * d); g.lineTo(cx, cy + s / 2 * d); g.lineTo(cx + s, cy - s / 2 * d); g.stroke()
  g.restore()
}

/** Phone layout of a page (the Qt app's ui::compact: width < 760, or below the page's own desktop minimum). */
export const compact = (w: number, desktopMin = 0) => w > 0 && w < Math.max(760, desktopMin)
