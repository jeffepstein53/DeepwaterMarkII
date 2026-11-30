// The navigator (Qt port addition, 2026-11-18, user's spec; src/pages/charts/pane/Navigator.cpp, core/RangeWindow): a
// 36 px range slider under every chart pane. Mini curve of the shown closes over the whole loaded history (it never
// zooms), the chart's visible range as a window: drag inside = pan, press outside = centre there and keep dragging,
// handles = horizontal zoom (min 5 bars), never outside the data. The chart's visible logical range is the one source
// of truth: the navigator reads it on each range change and writes it with setVisibleLogicalRange.
import type { IChartApi, LogicalRange } from 'lightweight-charts'
import { v, withAlpha, revision } from './style'

type Part = 'none' | 'left' | 'right' | 'inside' | 'outside'
const MIN_PX = 30, LINEAR_PX = 120, GRIP = 8, MIN_BARS = 5

// ---- core/RangeWindow (spans are bar EDGES: bar i covers [i - 0.5, i + 0.5]) ----
interface Span { a: number; b: number }
const width = (s: Span) => s.b - s.a
interface ZoomMap { px: number; full: number; minBars: number; minPx: number; linearPx: number }
const linearBars = (m: ZoomMap) => (m.px > 0 ? (m.linearPx * m.full) / m.px : 0)
const logRegime = (m: ZoomMap) => m.px > 0 && m.full > 0 && m.linearPx > m.minPx && linearBars(m) > m.minBars && (m.minBars / m.full) * m.px < m.minPx
const clamp = (x: number, lo: number, hi: number) => Math.min(Math.max(x, lo), hi)
function windowPx(m: ZoomMap, bars: number) {
  if (!(m.px > 0) || !(m.full > 0)) return 0
  const b = clamp(bars, Math.min(m.minBars, m.full), m.full)
  const lin = linearBars(m)
  if (!logRegime(m) || b >= lin) return (b / m.full) * m.px
  const t = Math.log(b / m.minBars) / Math.log(lin / m.minBars)
  return m.minPx * Math.pow(m.linearPx / m.minPx, t)
}
function barsFor(m: ZoomMap, w: number) {
  if (!(m.px > 0) || !(m.full > 0)) return m.full
  const lo = Math.min(m.minBars, m.full)
  if (!logRegime(m) || w >= m.linearPx) return clamp((w * m.full) / m.px, lo, m.full)
  const t = Math.log(Math.max(w, m.minPx) / m.minPx) / Math.log(m.linearPx / m.minPx)
  return clamp(m.minBars * Math.pow(linearBars(m) / m.minBars, t), lo, m.full)
}
function clampPan(s: Span, dom: Span): Span {
  const w = width(s)
  if (w >= width(dom)) return dom
  if (s.a < dom.a) return { a: dom.a, b: dom.a + w }
  if (s.b > dom.b) return { a: dom.b - w, b: dom.b }
  return s
}
function windowOf(view: Span, full: Span, m: ZoomMap) {
  const vc = { a: Math.max(view.a, full.a), b: Math.min(view.b, full.b) }
  if (!(vc.b > vc.a) || !(m.px > 0) || !(width(full) > 0)) return { x: 0, w: m.px }
  const w = Math.min(m.px, windowPx(m, width(vc)))
  const free = width(full) - width(vc)
  const f = free > 1e-9 ? clamp((vc.a - full.a) / free, 0, 1) : 0
  return { x: f * (m.px - w), w }
}
function viewOf(x: number, w: number, full: Span, m: ZoomMap, bars?: number): Span {
  const n = clamp(bars ?? barsFor(m, w), Math.min(m.minBars, width(full)), width(full))
  const room = m.px - w
  const f = room > 1e-9 ? clamp(x / room, 0, 1) : 0
  const a = full.a + f * (width(full) - n)
  return { a, b: a + n }
}
function hitPart(xa: number, xb: number, x: number, grip = GRIP): Part {
  const inner = Math.min(grip, Math.max(0, xb - xa) / 3)
  const onLeft = x >= xa - grip && x <= xa + inner, onRight = x <= xb + grip && x >= xb - inner
  if (onLeft && onRight) { if (x < xa) return 'left'; if (x > xb) return 'right'; return Math.abs(x - xa) <= Math.abs(x - xb) ? 'left' : 'right' }
  if (onLeft) return 'left'
  if (onRight) return 'right'
  if (x > xa && x < xb) return 'inside'
  return 'outside'
}
class Gesture {
  part: Part; view: Span; win: { x: number; w: number }; grab = 0
  constructor(part: Part, view: Span, private full: Span, private m: ZoomMap, private x0: number) {
    this.part = part
    this.view = clampPan(view, full)
    this.win = windowOf(this.view, full, m)
    if (part === 'outside') {
      this.win.x = clamp(x0 - this.win.w / 2, 0, Math.max(0, m.px - this.win.w))
      this.view = viewOf(this.win.x, this.win.w, full, m, width(this.view))
      this.part = 'inside'
    } else if (part === 'left') this.grab = x0 - this.win.x
    else if (part === 'right') this.grab = x0 - (this.win.x + this.win.w)
  }
  move(x: number): Span {
    const m = this.m, stop = Math.min(windowPx(m, m.minBars), m.px), right = this.win.x + this.win.w
    if (this.part === 'inside') return viewOf(clamp(this.win.x + (x - this.x0), 0, Math.max(0, m.px - this.win.w)), this.win.w, this.full, m, width(this.view))
    if (this.part === 'right') { const r = clamp(x - this.grab, Math.min(m.px, this.win.x + stop), m.px); return viewOf(this.win.x, r - this.win.x, this.full, m) }
    if (this.part === 'left') { const l = clamp(x - this.grab, 0, Math.max(0, right - stop)); return viewOf(l, right - l, this.full, m) }
    return this.view
  }
}

/** The RangeWindow rules, for the unit tests (src-tauri/crates/dw-charts/tests/ui/range_window.test.mjs). */
export const rangeWindow = { windowPx, barsFor, clampPan, windowOf, viewOf, hitPart, Gesture, MIN_PX, LINEAR_PX, MIN_BARS }

export class Navigator {
  canvas: HTMLCanvasElement
  private hover: Part = 'none'
  private drag: Gesture | null = null
  private ro: ResizeObserver
  private raf = 0
  private onRange = () => this.schedule()
  constructor(private el: HTMLElement, private chart: IChartApi, private closes: () => number[], private rightPad: number) {
    this.canvas = document.createElement('canvas')
    el.appendChild(this.canvas)
    this.ro = new ResizeObserver(() => this.schedule())
    this.ro.observe(el)
    chart.timeScale().subscribeVisibleLogicalRangeChange(this.onRange)
    this.canvas.addEventListener('pointerdown', (e) => this.press(e))
    this.canvas.addEventListener('pointermove', (e) => this.move(e))
    this.canvas.addEventListener('pointerup', (e) => this.release(e))
    this.canvas.addEventListener('pointerleave', () => { if (!this.drag) this.setHover('none') })
  }
  destroy() { this.ro.disconnect(); cancelAnimationFrame(this.raf); try { this.chart.timeScale().unsubscribeVisibleLogicalRangeChange(this.onRange) } catch { /* gone */ } }
  /** The Qt step nav:log's line: visible range, domain, window (px). */
  log(): string {
    const r = this.chart.timeScale().getVisibleLogicalRange(), d = this.domain(), w = this.win(0), m = this.zoomMap()
    return r && w ? `visible ${r.from.toFixed(2)} .. ${r.to.toFixed(2)} (${(r.to - r.from + 1).toFixed(1)} bars), domain ${d.a} .. ${d.b.toFixed(1)}, window ${w.xa.toFixed(1)} .. ${w.xb.toFixed(1)} px (${(w.xb - w.xa).toFixed(1)} px of ${m.px})` : 'no view'
  }
  schedule() { if (!this.raf) this.raf = requestAnimationFrame(() => { this.raf = 0; this.paint() }) }

  /** the closes while a paint runs (one call of closes() per paint: each makes the whole array) */
  private memo: number[] | null = null
  private cl() { return this.memo ?? this.closes() }
  private domain(): Span { const n = this.cl().length; return n ? { a: -0.5, b: n - 0.5 + this.rightPad } : { a: 0, b: 0 } }
  private zoomMap(): ZoomMap { return { px: this.canvas.clientWidth, full: width(this.domain()), minBars: MIN_BARS, minPx: MIN_PX, linearPx: LINEAR_PX } }
  private view(): Span | null { const r = this.chart.timeScale().getVisibleLogicalRange(); return r && this.cl().length ? { a: r.from - 0.5, b: r.to + 0.5 } : null }
  private win(_W: number) {
    const v0 = this.view()
    if (!v0) return null
    const w = windowOf(v0, this.domain(), this.zoomMap())
    return { xa: w.x, xb: w.x + w.w }
  }
  private hit(x: number): Part { const w = this.win(0); return w ? hitPart(w.xa, w.xb, x) : 'none' }
  private apply(s: Span) {
    this.chart.timeScale().setVisibleLogicalRange({ from: s.a + 0.5, to: s.b - 0.5 } as LogicalRange)
    this.schedule()
  }
  private press(e: PointerEvent) {
    if (e.button !== 0) return
    const v0 = this.view()
    if (!v0) return
    const x = e.offsetX
    const part = this.hit(x)
    if (part === 'none') return
    this.canvas.setPointerCapture(e.pointerId)
    this.drag = new Gesture(part, v0, this.domain(), this.zoomMap(), x)
    if (part === 'outside' || this.drag.view.a !== v0.a || this.drag.view.b !== v0.b) this.apply(this.drag.view)
    this.cursor()
    e.preventDefault()
  }
  private move(e: PointerEvent) {
    if (this.drag) { this.apply(this.drag.move(e.offsetX)); return }
    this.setHover(this.hit(e.offsetX))
  }
  private release(e: PointerEvent) {
    if (!this.drag) return
    this.drag = null
    try { this.canvas.releasePointerCapture(e.pointerId) } catch { /* ok */ }
    this.setHover(this.hit(e.offsetX))
    this.schedule()
  }
  private setHover(p: Part) { if (p !== this.hover) { this.hover = p; this.cursor(); this.schedule() } }
  private cursor() {
    const p = this.drag ? this.drag.part : this.hover
    this.canvas.style.cursor = p === 'left' || p === 'right' ? 'ew-resize' : p === 'inside' ? (this.drag ? 'grabbing' : 'grab') : p === 'outside' ? 'pointer' : ''
  }

  private curveKey = ''
  private curve: HTMLCanvasElement | null = null
  paint() {
    const c = this.canvas, W = c.clientWidth, H = c.clientHeight
    if (!W || !H) return
    this.memo = this.closes()
    try { this.paintAll(c, W, H) } finally { this.memo = null }
  }
  private paintAll(c: HTMLCanvasElement, W: number, H: number) {
    const dpr = window.devicePixelRatio || 1
    if (c.width !== Math.round(W * dpr) || c.height !== Math.round(H * dpr)) { c.width = Math.round(W * dpr); c.height = Math.round(H * dpr) }
    const g = c.getContext('2d')!
    g.setTransform(dpr, 0, 0, dpr, 0, 0)
    const s = v()
    g.fillStyle = s.bg; g.fillRect(0, 0, W, H)
    g.fillStyle = s.border; g.fillRect(0, 0, W, 1)
    this.paintCurve(g, W, H, dpr)
    const w = this.win(W)
    if (!w) return
    const xa = Math.round(w.xa), xb = Math.round(w.xb)
    const shade = withAlpha('#000000', s.light ? 0.10 : 0.32)
    g.fillStyle = shade
    if (xa > 0) g.fillRect(0, 1, xa, H - 1)
    if (xb < W) g.fillRect(xb, 1, W - xb, H - 1)
    const active = !!this.drag || this.hover === 'inside'
    g.fillStyle = withAlpha(s.accent, active ? 0.12 : 0.07); g.fillRect(xa, 1, Math.max(1, xb - xa), H - 1)
    g.fillStyle = withAlpha(s.accent, active ? 0.9 : 0.6)
    g.fillRect(xa, 1, Math.max(1, xb - xa), 1); g.fillRect(xa, H - 1, Math.max(1, xb - xa), 1)
    g.fillRect(Math.min(xa, W - 1), 1, 1, H - 1); g.fillRect(Math.max(0, xb - 1), 1, 1, H - 1)
    const hw = 7, hh = Math.min(18, H - 10)
    const handle = (x: number, part: Part) => {
      const on = (this.drag && this.drag.part === part) || (!this.drag && this.hover === part)
      const cx = Math.max(hw / 2 + 1, Math.min(W - hw / 2 - 1, x))
      const top = (H - hh) / 2
      g.beginPath(); g.roundRect(cx - hw / 2 + 0.5, top + 0.5, hw - 1, hh - 1, 2)
      g.fillStyle = on ? s.accent : s.panel2; g.fill()
      g.strokeStyle = on ? s.accent : s.muted; g.lineWidth = 1; g.stroke()
      g.strokeStyle = on ? s.onAccent : s.muted
      g.beginPath()
      for (const dy of [-3, 0, 3]) { g.moveTo(cx - 1.5, top + hh / 2 + dy); g.lineTo(cx + 1.5, top + hh / 2 + dy) }
      g.stroke()
    }
    handle(xa, 'left'); handle(xb, 'right')
  }
  /** Closes reduced to one first / low / high / last per device-pixel column, accent stroke and a light fill. */
  private paintCurve(g: CanvasRenderingContext2D, W: number, H: number, dpr: number) {
    const cs = this.cl(), n = cs.length
    const key = `${n}|${cs[n - 1]}|${cs[0]}|${W}|${H}|${dpr}|${revision()}|${this.rightPad}`
    if (key !== this.curveKey || !this.curve) {
      this.curveKey = key
      const cv = this.curve ?? document.createElement('canvas')
      this.curve = cv
      const PW = Math.max(1, Math.ceil(W * dpr)), PH = Math.max(1, Math.ceil(H * dpr))
      cv.width = PW; cv.height = PH
      const p = cv.getContext('2d')!
      p.clearRect(0, 0, PW, PH)
      let lo = Infinity, hi = -Infinity
      for (const c of cs) if (Number.isFinite(c)) { lo = Math.min(lo, c); hi = Math.max(hi, c) }
      if (n && Number.isFinite(lo)) {
        if (hi - lo < 1e-12) { lo -= 1; hi += 1 }
        const top = 5 * dpr, bottom = PH - 3 * dpr
        const yOf = (c: number) => bottom - ((c - lo) / (hi - lo)) * (bottom - top)
        const cols: ({ first: number; low: number; high: number; last: number } | null)[] = new Array(PW).fill(null)
        // x of close k, the domain taken once (asked again for each close it was n² work at every live tick)
        const d = this.domain(), dw = width(d)
        const toPx = (u: number) => (dw > 0 ? ((u - d.a) / dw) * PW : 0)
        for (let k = 0; k < n; k++) {
          const c = cs[k]
          if (!Number.isFinite(c)) continue
          const x = Math.max(0, Math.min(PW - 1, Math.floor(toPx(k))))
          const col = cols[x]
          if (!col) cols[x] = { first: c, low: c, high: c, last: c }
          else { col.low = Math.min(col.low, c); col.high = Math.max(col.high, c); col.last = c }
        }
        const s = v()
        p.beginPath()
        let firstX = -1, lastX = -1
        for (let x = 0; x < PW; x++) {
          const col = cols[x]
          if (!col) continue
          const xx = x + 0.5
          if (firstX < 0) { p.moveTo(xx, yOf(col.first)); firstX = x } else p.lineTo(xx, yOf(col.first))
          if (col.low !== col.high) {
            const upFirst = col.first <= col.last
            p.lineTo(xx, yOf(upFirst ? col.low : col.high)); p.lineTo(xx, yOf(upFirst ? col.high : col.low))
          }
          p.lineTo(xx, yOf(col.last)); lastX = x
        }
        p.strokeStyle = withAlpha(s.accent, 0.85); p.lineWidth = dpr; p.stroke()
        p.lineTo(lastX + 0.5, PH); p.lineTo(firstX + 0.5, PH); p.closePath()
        p.fillStyle = withAlpha(s.accent, s.light ? 0.10 : 0.14); p.fill()
      }
    }
    g.drawImage(this.curve, 0, 0, W, H)
  }
}
