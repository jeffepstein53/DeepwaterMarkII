// The navigator (Qt port addition, 2026-11-18, user's spec; src/pages/charts/pane/Navigator.cpp, core/RangeWindow): a
// 36 px range slider under every chart pane. Mini curve of the shown closes over the whole loaded history (it never
// zooms), the chart's visible range as a window: drag inside = pan, press outside = centre there and keep dragging,
// handles = horizontal zoom (min 5 bars), never outside the data. The chart's visible logical range is the one source
// of truth: the navigator reads it on each range change and writes it with setVisibleLogicalRange.
import type { IChartApi, LogicalRange } from 'lightweight-charts'
import { v, withAlpha, revision } from './style'

type Part = 'none' | 'left' | 'right' | 'inside' | 'outside'
const MIN_PX = 30, GRIP = 8, MIN_BARS = 5

export class Navigator {
  canvas: HTMLCanvasElement
  private hover: Part = 'none'
  private drag: { part: Part; x0: number; from: number; to: number } | null = null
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
  schedule() { if (!this.raf) this.raf = requestAnimationFrame(() => { this.raf = 0; this.paint() }) }

  private domain() { const n = this.closes().length; return { a: -0.5, b: Math.max(0.5, n - 0.5 + this.rightPad) } }
  private view(): LogicalRange | null { return this.chart.timeScale().getVisibleLogicalRange() }
  private toPx(u: number, W: number) { const d = this.domain(); return ((u - d.a) / (d.b - d.a)) * W }
  private toUnits(x: number, W: number) { const d = this.domain(); return d.a + (x / W) * (d.b - d.a) }
  /** The window in pixels (at least MIN_PX wide, centred on the view when the view is narrower). */
  private win(W: number) {
    const r = this.view()
    if (!r) return null
    let xa = this.toPx(r.from, W), xb = this.toPx(r.to, W)
    if (xb - xa < MIN_PX) { const c = (xa + xb) / 2; xa = c - MIN_PX / 2; xb = c + MIN_PX / 2 }
    if (xa < 0) { xb -= xa; xa = 0 }
    if (xb > W) { xa -= xb - W; xb = W }
    return { xa: Math.max(0, xa), xb: Math.min(W, xb) }
  }
  private hit(x: number): Part {
    const w = this.win(this.canvas.clientWidth)
    if (!w) return 'none'
    const g = Math.min(GRIP, (w.xb - w.xa) / 3)
    if (Math.abs(x - w.xa) <= g) return 'left'
    if (Math.abs(x - w.xb) <= g) return 'right'
    if (x > w.xa && x < w.xb) return 'inside'
    return 'outside'
  }
  private apply(from: number, to: number) {
    const d = this.domain()
    const width = to - from
    if (from < d.a) { from = d.a; to = from + width }
    if (to > d.b) { to = d.b; from = Math.max(d.a, to - width) }
    this.chart.timeScale().setVisibleLogicalRange({ from, to } as LogicalRange)
    this.schedule()
  }
  private press(e: PointerEvent) {
    if (e.button !== 0) return
    const r = this.view()
    if (!r) return
    const x = e.offsetX, W = this.canvas.clientWidth
    const part = this.hit(x)
    if (part === 'none') return
    this.canvas.setPointerCapture(e.pointerId)
    let from: number = r.from, to: number = r.to
    if (part === 'outside') {
      const c = this.toUnits(x, W), half = (to - from) / 2
      from = c - half; to = c + half
      this.apply(from, to)
      const nr = this.view()
      if (nr) { from = nr.from; to = nr.to }
    }
    this.drag = { part, x0: x, from, to }
    this.cursor()
    e.preventDefault()
  }
  private move(e: PointerEvent) {
    const x = e.offsetX, W = this.canvas.clientWidth
    if (!this.drag) { this.setHover(this.hit(x)); return }
    const d = this.drag, du = this.toUnits(x, W) - this.toUnits(d.x0, W)
    if (d.part === 'inside' || d.part === 'outside') this.apply(d.from + du, d.to + du)
    else if (d.part === 'left') this.apply(Math.min(d.from + du, d.to - MIN_BARS), d.to)
    else if (d.part === 'right') { const dom = this.domain(); this.chart.timeScale().setVisibleLogicalRange({ from: d.from, to: Math.min(dom.b, Math.max(d.from + MIN_BARS, d.to + du)) } as LogicalRange); this.schedule() }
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
    const cs = this.closes(), n = cs.length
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
        for (let k = 0; k < n; k++) {
          const c = cs[k]
          if (!Number.isFinite(c)) continue
          const x = Math.max(0, Math.min(PW - 1, Math.floor(this.toPx(k, PW))))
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
