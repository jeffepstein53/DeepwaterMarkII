// Canvas painters shared by the Positioning pages (port of the Qt app's src/pages/positioning/PosKit.cpp): the 3D pie /
// donut, status badges, block cursor, pulse dot, nice axis ticks. Colours are the measured Deepwater ones through map().
import { map, alpha, mix, isDark, isDefault, onAccent, FONT } from '../../../core/theme'
import { t } from '../../../core/i18n'
import type { Status } from '../../../api/positioning'

export const col = {
  long: () => map('#22d3ee'), short: () => map('#ef5f5f'), neutral: () => map('#facc15'), purple: () => map('#a78bfa'),
  green: () => map('#4ade80'), page: () => map('#050402'), panel: () => map('#0c0601'), panelCot: () => map('#080603'),
  input: () => map('#140f05'), border: () => map('#3a371f'), borderSubtle: () => map('#2b2a1d'), separator: () => map('#201c10'),
  text: () => map('#fdfcf7'), textSec: () => map('#9e9990'), textMuted: () => map('#7e7e76'), textDim: () => map('#5f5c55'),
  textFaint: () => map('#45423b'), gold: () => map('#eadb9f'), yellow: () => map('#ffd706'), goldDark: () => map('#332a04'),
  rowHover: () => map('#1b1503'),
}
/** Text on the solid yellow pill: the measured dark ink in Deepwater, the theme's on-accent elsewhere. */
export const onYellow = () => (isDefault() ? '#0c0601' : onAccent())

/** Canvas font: mono(12, 700) etc. (px, weight); letter spacing set separately with ls(). */
export const F = {
  mono: (px: number, w = 400) => `${w} ${px}px ${FONT.mono}`,
  sans: (px: number, w = 400) => `${w} ${px}px ${FONT.sans}`,
  cond: (px: number, w = 500) => `${w} ${px}px ${FONT.condensed}`,
  disp: (px: number, w = 700) => `${w} ${px}px ${FONT.display}`,
}
export function ls(g: CanvasRenderingContext2D, px: number) { (g as any).letterSpacing = `${px}px` }

/** Shared clock: every pulsing dot and blinking cursor is in phase. */
const t0 = performance.now()
export const pulse = () => 0.5 - 0.5 * Math.cos(((((performance.now() - t0) / 2000) % 1) * 2 * Math.PI))
export const cursorOn = () => (((performance.now() - t0) / 3000) % 1) < 0.55

export type TextAlign = 'left' | 'right' | 'center'
/** Draws text vertically centred on cy (cap-height centring as Qt's drawText with AlignVCenter, approximately). */
export function text(g: CanvasRenderingContext2D, s: string, x: number, cy: number, font: string, color: string, align: TextAlign = 'left', spacing = 0) {
  g.font = font; ls(g, spacing); g.fillStyle = color; g.textAlign = align; g.textBaseline = 'middle'
  g.fillText(s, align === 'right' ? x + spacing : x, cy)
  ls(g, 0)
}
export function measure(g: CanvasRenderingContext2D, s: string, font: string, spacing = 0): number {
  g.font = font; ls(g, spacing); const w = g.measureText(s).width; ls(g, 0); return w
}
export function elide(g: CanvasRenderingContext2D, s: string, font: string, w: number): string {
  if (measure(g, s, font) <= w) return s
  let lo = 0, hi = s.length
  while (lo < hi) { const m = (lo + hi + 1) >> 1; if (measure(g, s.slice(0, m) + '…', font) <= w) lo = m; else hi = m - 1 }
  return lo > 0 ? s.slice(0, lo) + '…' : ''
}
/** Word-wrapped lines of a text for a width. */
export function wrap(g: CanvasRenderingContext2D, s: string, font: string, w: number, spacing = 0): string[] {
  g.font = font; ls(g, spacing)
  const out: string[] = []
  for (const para of s.split('\n')) {
    let line = ''
    for (const word of para.split(/\s+/)) {
      if (!word) continue
      const tryL = line ? line + ' ' + word : word
      if (g.measureText(tryL).width > w && line) { out.push(line); line = word } else line = tryL
    }
    out.push(line)
  }
  ls(g, 0)
  return out
}

/** Qt's chart::niceTicks. */
export function niceTicks(lo: number, hi: number, n: number): number[] {
  const out: number[] = []
  if (!Number.isFinite(lo) || !Number.isFinite(hi) || hi <= lo || n < 1) return out
  const raw = (hi - lo) / n
  const mag = Math.pow(10, Math.floor(Math.log10(raw)))
  const f = raw / mag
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

export function blockCursor(g: CanvasRenderingContext2D, x: number, y: number, w: number, h: number) {
  if (cursorOn()) { g.fillStyle = map('#fde78f'); g.fillRect(x, y, w, h) }
}
export function pulseDot(g: CanvasRenderingContext2D, x: number, y: number, r: number, animate: boolean) {
  const dim = map('#7e763c'), bright = map('#f2dd64')
  const k = animate ? pulse() : 0
  if (k > 0.05) { g.fillStyle = alpha(bright, 70 * k); g.beginPath(); g.arc(x, y, r + 2.5 * k, 0, 7); g.fill() }
  g.fillStyle = mix(dim, bright, k); g.beginPath(); g.arc(x, y, r, 0, 7); g.fill()
}

export function statusText(s: Status): string {
  return t('positioning', { CrowdedLong: 'CROWDED LONG', LeaningLong: 'LEANING LONG', Balanced: 'BALANCED', LeaningShort: 'LEANING SHORT', CrowdedShort: 'CROWDED SHORT' }[s])
}
/** Status badge right-aligned at rightX, centred on cy; returns its width. */
export function statusBadge(g: CanvasRenderingContext2D, rightX: number, cy: number, s: Status, h = 16): number {
  const lng = s === 'CrowdedLong' || s === 'LeaningLong', sht = s === 'CrowdedShort' || s === 'LeaningShort'
  const fg = lng ? map('#6fbcc8') : sht ? map('#c66a62') : map('#7a766f')
  const bg = lng ? map('#071f22') : sht ? map('#3f200d') : 'rgba(0,0,0,0)'
  const bd = lng ? map('#1f5a63') : sht ? map('#5a2a17') : map('#2a281c')
  const font = F.cond(Math.round(h * 0.63), 700)
  const label = statusText(s)
  const w = 5 + 8 + 3 + measure(g, label, font, 0.2) + 5
  const x0 = rightX - w
  g.save()
  g.fillStyle = bg; g.strokeStyle = bd; g.lineWidth = 1
  roundRect(g, x0 + 0.5, cy - h / 2 + 0.5, w - 1, h - 1, 2); g.fill(); g.stroke()
  g.strokeStyle = fg; g.lineWidth = 1.1; g.lineCap = 'round'; g.lineJoin = 'round'
  const ix = x0 + 5, iy = cy
  g.beginPath()
  if (lng) { g.moveTo(ix, iy + 2.5); g.lineTo(ix + 3, iy); g.lineTo(ix + 5, iy + 1.5); g.lineTo(ix + 8.5, iy - 2.5); g.moveTo(ix + 6, iy - 2.5); g.lineTo(ix + 8.5, iy - 2.5); g.lineTo(ix + 8.5, iy) }
  else if (sht) { g.moveTo(ix, iy - 2.5); g.lineTo(ix + 3, iy); g.lineTo(ix + 5, iy - 1.5); g.lineTo(ix + 8.5, iy + 2.5); g.moveTo(ix + 6, iy + 2.5); g.lineTo(ix + 8.5, iy + 2.5); g.lineTo(ix + 8.5, iy) }
  else { g.moveTo(ix + 1, iy); g.lineTo(ix + 7.5, iy) }
  g.stroke()
  text(g, label, ix + 11, cy + 0.5, font, fg, 'left', 0.2)
  g.restore()
  return w
}

export function roundRect(g: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number) {
  g.beginPath()
  if ((g as any).roundRect) (g as any).roundRect(x, y, w, h, r)
  else g.rect(x, y, w, h)
}

// ------------------------------------------------------------------------------------------------ 3D pie / donut
const rad = (d: number) => (d * Math.PI) / 180
const onEllipse = (cx: number, cy: number, rx: number, ry: number, deg: number): [number, number] => [cx + rx * Math.cos(rad(deg)), cy - ry * Math.sin(rad(deg))]
function sectorTop(g: CanvasRenderingContext2D, cx: number, cy: number, rx: number, ry: number, a0: number, a1: number) {
  g.beginPath(); g.moveTo(cx, cy)
  const n = Math.max(2, Math.ceil((a1 - a0) / 2))
  for (let i = 0; i <= n; i++) { const p = onEllipse(cx, cy, rx, ry, a0 + ((a1 - a0) * i) / n); g.lineTo(p[0], p[1]) }
  g.closePath()
}
function wallBand(g: CanvasRenderingContext2D, cx: number, cy: number, rx: number, ry: number, depth: number, a0: number, a1: number) {
  const n = Math.max(2, Math.ceil((a1 - a0) / 2))
  g.beginPath()
  for (let i = 0; i <= n; i++) { const p = onEllipse(cx, cy, rx, ry, a0 + ((a1 - a0) * i) / n); if (i === 0) g.moveTo(p[0], p[1]); else g.lineTo(p[0], p[1]) }
  for (let i = n; i >= 0; i--) { const p = onEllipse(cx, cy, rx, ry, a0 + ((a1 - a0) * i) / n); g.lineTo(p[0], p[1] + depth) }
  g.closePath()
}
function parts(a0: number, a1: number, front: boolean): [number, number][] {
  const out: [number, number][] = []
  for (let k = -2; k <= 2; k++) {
    const f0 = (front ? 180 : 0) + 360 * k, f1 = (front ? 360 : 180) + 360 * k
    const s = Math.max(a0, f0), e = Math.min(a1, f1)
    if (e > s + 0.01) out.push([s, e])
  }
  return out
}
export function pieLabelPoint(cx: number, cy: number, rx: number, ry: number, longPct: number, longSlice: boolean, frac: number): [number, number] {
  const L = Math.max(0, Math.min(1, longPct / 100))
  const mid = longSlice ? 90 - 180 * L : 90 + 180 * (1 - L)
  return onEllipse(cx, cy, rx * frac, ry * frac, mid)
}
/** Fake-3D pie (hole 0) or donut: long clockwise from 12 o'clock, short counter-clockwise. */
export function pie3D(g: CanvasRenderingContext2D, cx: number, cy: number, rx: number, ry: number, depth: number, longPct: number | null, hole: number, shadowA = 1) {
  if (longPct == null || !Number.isFinite(longPct)) return
  const L = Math.max(0, Math.min(1, longPct / 100))
  const slices = [
    { a0: 90 - 360 * L, a1: 90, topA: map('#2cf2fb'), topB: map('#14bfd2'), wallA: map('#0d838e'), wallB: map('#074f57') },
    { a0: 90, a1: 450 - 360 * L, topA: map('#f87472'), topB: map('#e25658'), wallA: map('#a83d3e'), wallB: map('#6a2224') },
  ]
  g.save()
  if (shadowA > 0) {
    const sy = cy + depth + ry * 0.12
    g.save(); g.translate(cx, sy); g.scale(1, ry / rx)
    const gr = g.createRadialGradient(0, 0, 0, 0, 0, rx * 1.1)
    gr.addColorStop(0, `rgba(0,0,0,${(170 * shadowA) / 255})`); gr.addColorStop(0.7, `rgba(0,0,0,${(70 * shadowA) / 255})`); gr.addColorStop(1, 'rgba(0,0,0,0)')
    g.fillStyle = gr; g.beginPath(); g.arc(0, 0, rx * 1.1, 0, 7); g.fill(); g.restore()
  }
  for (const s of slices) {
    if (s.a1 - s.a0 < 0.05) continue
    for (const [a0, a1] of parts(s.a0, s.a1, true)) {
      const gr = g.createLinearGradient(cx - rx, 0, cx + rx, 0)
      gr.addColorStop(0, s.wallB); gr.addColorStop(0.45, s.wallA); gr.addColorStop(1, s.wallB)
      g.fillStyle = gr; wallBand(g, cx, cy, rx, ry, depth, a0, a1); g.fill()
    }
  }
  g.strokeStyle = 'rgba(0,0,0,0.35)'; g.lineWidth = 1
  for (const a of [90 - 360 * L, 90]) {
    const n = ((a + 720) % 360)
    if (n > 180 && n < 360 && L > 0.001 && L < 0.999) { const q = onEllipse(cx, cy, rx, ry, a); g.beginPath(); g.moveTo(q[0], q[1]); g.lineTo(q[0], q[1] + depth); g.stroke() }
  }
  for (const s of slices) {
    if (s.a1 - s.a0 < 0.05) continue
    const gr = g.createRadialGradient(cx - rx * 0.25, cy - ry * 0.45, 0, cx - rx * 0.25, cy - ry * 0.45, rx * 1.25)
    gr.addColorStop(0, s.topA); gr.addColorStop(1, s.topB)
    g.fillStyle = gr; sectorTop(g, cx, cy, rx, ry, s.a0, s.a1); g.fill()
  }
  g.strokeStyle = 'rgba(255,255,255,0.11)'; g.beginPath(); g.ellipse(cx, cy, rx - 0.5, ry - 0.5, 0, 0, 7); g.stroke()
  if (hole > 0) {
    const hx = rx * hole, hy = ry * hole
    g.fillStyle = map('#070706'); g.beginPath(); g.ellipse(cx, cy, hx, hy, 0, 0, 7); g.fill()
    // the inner wall seen through the hole: the hole's top minus the floor (shifted down by depth), back half only
    g.save()
    g.beginPath(); g.ellipse(cx, cy, hx, hy, 0, 0, 7); g.clip()
    g.beginPath(); g.rect(cx - rx * 3, cy - ry * 3, rx * 6, ry * 6); g.ellipse(cx, cy + depth, hx, hy, 0, 0, 7, true); g.clip('evenodd' as any)
    for (const s of slices) {
      if (s.a1 - s.a0 < 0.05) continue
      for (const [a0, a1] of parts(s.a0, s.a1, false)) {
        const gr = g.createLinearGradient(cx - hx, 0, cx + hx, 0)
        gr.addColorStop(0, s.wallB); gr.addColorStop(0.5, mix(s.wallA, '#000000', 0.13)); gr.addColorStop(1, s.wallB)
        g.fillStyle = gr; sectorTop(g, cx, cy, rx * 2, ry * 2, a0, a1); g.fill()
      }
    }
    g.restore()
    g.strokeStyle = 'rgba(0,0,0,0.47)'; g.beginPath(); g.ellipse(cx, cy, hx, hy, 0, 0, 7); g.stroke()
  }
  if (L > 0.001 && L < 0.999) {
    g.strokeStyle = 'rgba(0,0,0,0.43)'; g.lineWidth = 1.2
    for (const a of [90 - 360 * L, 90]) {
      const p0 = onEllipse(cx, cy, rx * hole, ry * hole, a), p1 = onEllipse(cx, cy, rx, ry, a)
      g.beginPath(); g.moveTo(p0[0], p0[1]); g.lineTo(p1[0], p1[1]); g.stroke()
    }
  }
  g.restore()
}

/** White pie labels: white in every theme (they sit on the saturated slices). */
export const pieInk = () => (isDark() ? map('#ffffff') : '#ffffff')
