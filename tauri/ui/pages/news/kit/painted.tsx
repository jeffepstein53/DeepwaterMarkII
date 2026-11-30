// Painted widgets of the News pages (the Qt app's QWidget::paintEvent + mouse events): a plain class holds the state,
// lays itself out and paints on a canvas in CSS pixels; <Canvas> hosts it (size, device pixel ratio, theme repaints,
// mouse, wheel, cursor and the Qt-style immediate tooltip).
//   class Rows extends Painted { paint(g, w, h) { … } mouseMove(x, y) { … this.update() } }
//   const rows = useWidget(() => new Rows())      <Canvas widget={rows} style={{ position: 'absolute', inset: 0 }} />
import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties } from 'react'
import { createPortal } from 'react-dom'
import { useThemeRevision } from '../../../core/theme'
import { usePageActive } from '../../../core/page'
import { TipBox } from '../../../kit/Tip'
import { useFinger, type MouseOpts, type Scroller } from '../../../core/touch'

/** The bundled faces the canvases use, loaded before the first paint that needs them (a canvas does not wait for a font
 *  the way the DOM does: text measured or drawn before the face arrived fell back to another font). */
const FONT_LOADS = ['400 12px "JetBrains Mono"', '700 12px "JetBrains Mono"', '400 12px Inter', '600 12px Inter', '500 12px Rajdhani', '600 12px Rajdhani',
  '700 12px Rajdhani', '600 12px "Chakra Petch"', '700 12px "Chakra Petch"']
export const fontsReady: Promise<void> = typeof document === 'undefined' ? Promise.resolve()
  : Promise.all(FONT_LOADS.map((f) => document.fonts.load(f).catch(() => []))).then(() => {})

export interface Tip { text: string; x: number; y: number }
interface Host { repaint(): void; setCursor(c: string): void; setTip(t: Tip | null): void }

export abstract class Painted {
  w = 0
  h = 0
  /** the last mouse position in client coordinates (tooltips) */
  cx = 0
  cy = 0
  host: Host | null = null
  private raf = 0
  private _cursor = 'default'
  /** Repaint on the next animation frame. */
  update() {
    if (this.raf || !this.host) return
    this.raf = requestAnimationFrame(() => { this.raf = 0; this.host?.repaint() })
  }
  /** Repaint now (an animation step already inside a frame: update() would wake the webview for one more frame). */
  repaintNow() {
    if (this.raf) { cancelAnimationFrame(this.raf); this.raf = 0 }
    this.host?.repaint()
  }
  setCursor(c: string) { if (c !== this._cursor) { this._cursor = c; this.host?.setCursor(c) } }
  showTip(text: string) { this.host?.setTip(text ? { text, x: this.cx, y: this.cy } : null) }
  hideTip() { this.host?.setTip(null) }
  abstract paint(g: CanvasRenderingContext2D, w: number, h: number): void
  resized() {}
  mouseMove(_x: number, _y: number, _e: MouseEvent) {}
  mousePress(_x: number, _y: number, _e: MouseEvent) {}
  mouseRelease(_x: number, _y: number, _e: MouseEvent) {}
  dblClick(_x: number, _y: number, _e: MouseEvent) {}
  leave() {}
  /** true when handled (the page then does not scroll) */
  wheel(_dy: number, _x: number, _y: number, _e: WheelEvent): boolean { return false }
  /** finger input (core/touch): a list scrolled by finger (Qt: every scroll area has a QScroller on a touch screen),
   *  by default the widget's `scroll` (a Smooth) when it has one; without a list the finger is a mouse (`touch`) */
  fingerScroller(): Scroller | null {
    const s = (this as { scroll?: unknown }).scroll
    return s instanceof Smooth ? { get: () => s.pos, set: (v) => s.set(v), max: () => s.max } : null
  }
  touch: MouseOpts = {}
}

/** Keeps one widget instance for the component's life. */
export function useWidget<T extends Painted>(make: () => T): T {
  const r = useRef<T | null>(null)
  if (!r.current) r.current = make()
  return r.current
}

export function Canvas({ widget, style, className, onSize }: { widget: Painted; style?: CSSProperties; className?: string; onSize?: (w: number, h: number) => void }) {
  const ref = useRef<HTMLCanvasElement | null>(null)
  const [tip, setTip] = useState<Tip | null>(null)
  const rev = useThemeRevision()
  const active = usePageActive()
  useFinger(ref, widget.fingerScroller(), widget.touch)
  const draw = () => {
    const c = ref.current
    if (!c) return
    const w = c.clientWidth, h = c.clientHeight
    if (!w || !h) return
    const dpr = window.devicePixelRatio || 1
    const W = Math.round(w * dpr), H = Math.round(h * dpr)
    if (c.width !== W || c.height !== H) { c.width = W; c.height = H }
    const g = c.getContext('2d')!
    g.setTransform(dpr, 0, 0, dpr, 0, 0)
    g.clearRect(0, 0, w, h)
    g.save()
    widget.paint(g, w, h)
    g.restore()
  }
  widget.host = {
    repaint: draw,
    setCursor: (cur) => { if (ref.current) ref.current.style.cursor = cur },
    setTip,
  }
  useLayoutEffect(() => {
    const c = ref.current
    if (!c) return
    const ro = new ResizeObserver(() => {
      const w = c.clientWidth, h = c.clientHeight
      if (w !== widget.w || h !== widget.h) { widget.w = w; widget.h = h; widget.resized(); onSize?.(w, h) }
      draw()
    })
    ro.observe(c)
    widget.w = c.clientWidth; widget.h = c.clientHeight; widget.resized()
    const pos = (e: MouseEvent) => { const r = c.getBoundingClientRect(); widget.cx = e.clientX; widget.cy = e.clientY; return [e.clientX - r.left, e.clientY - r.top] as const }
    const mv = (e: MouseEvent) => { const [x, y] = pos(e); widget.mouseMove(x, y, e) }
    const dn = (e: MouseEvent) => { if (e.button !== 0) return; const [x, y] = pos(e); widget.mousePress(x, y, e) }
    const up = (e: MouseEvent) => { if (e.button !== 0) return; const [x, y] = pos(e); widget.mouseRelease(x, y, e) }
    const dbl = (e: MouseEvent) => { const [x, y] = pos(e); widget.dblClick(x, y, e) }
    const lv = () => { setTip(null); widget.leave() }
    const wh = (e: WheelEvent) => {
      const [x, y] = pos(e)
      const dy = e.deltaMode === 1 ? e.deltaY * 40 : e.deltaMode === 2 ? e.deltaY * 400 : e.deltaY
      if (widget.wheel(dy, x, y, e)) e.preventDefault()
    }
    c.addEventListener('mousemove', mv); c.addEventListener('mousedown', dn); window.addEventListener('mouseup', up)
    c.addEventListener('dblclick', dbl); c.addEventListener('mouseleave', lv); c.addEventListener('wheel', wh, { passive: false })
    return () => {
      ro.disconnect()
      c.removeEventListener('mousemove', mv); c.removeEventListener('mousedown', dn); window.removeEventListener('mouseup', up)
      c.removeEventListener('dblclick', dbl); c.removeEventListener('mouseleave', lv); c.removeEventListener('wheel', wh)
      widget.host = null
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [widget])
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useEffect(() => { let live = true; fontsReady.then(() => { if (live) { widget.resized(); draw() } }); return () => { live = false } }, [widget])
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useEffect(draw, [rev, active])
  useEffect(() => { if (!active) setTip(null) }, [active])
  return (
    <>
      <canvas ref={ref} className={className} style={{ display: 'block', ...style }} />
      {tip ? createPortal(<TipBox x={tip.x} y={tip.y}>{tip.text}</TipBox>, document.body) : null}
    </>
  )
}

/** Element size (ResizeObserver). */
export function useSize<T extends HTMLElement>(): [React.RefObject<T | null>, number, number] {
  const ref = useRef<T | null>(null)
  const [s, setS] = useState<[number, number]>([0, 0])
  useLayoutEffect(() => {
    const el = ref.current
    if (!el) return
    const f = () => setS((o) => (o[0] === el.clientWidth && o[1] === el.clientHeight ? o : [el.clientWidth, el.clientHeight]))
    const ro = new ResizeObserver(f)
    ro.observe(el)
    f()
    return () => ro.disconnect()
  }, [])
  return [ref, s[0], s[1]]
}

/** Smooth scrolling of a painted list (the Qt app's 16 ms ease or 160 ms OutCubic animations). */
export class Smooth {
  pos = 0
  target = 0
  max = 0
  private raf = 0
  constructor(private onStep: () => void, private kind: 'ease' | 'cubic' = 'ease', private ms = 160) {}
  private t0 = 0
  private from = 0
  clamp() { this.pos = Math.max(0, Math.min(this.pos, this.max)); this.target = Math.max(0, Math.min(this.target, this.max)) }
  set(v: number) { cancelAnimationFrame(this.raf); this.raf = 0; this.pos = this.target = Math.max(0, Math.min(v, this.max)); this.onStep() }
  to(v: number) {
    this.target = Math.max(0, Math.min(v, this.max))
    this.from = this.pos; this.t0 = performance.now()
    if (!this.raf) this.raf = requestAnimationFrame(this.step)
  }
  by(dy: number) { this.to((this.raf ? this.target : this.pos) + dy) }
  get running() { return this.raf !== 0 }
  private step = (now: number) => {
    if (this.kind === 'ease') {
      const d = this.target - this.pos
      if (Math.abs(d) < 0.6) this.pos = this.target
      else this.pos += d * 0.3
    } else {
      const t = Math.min(1, (now - this.t0) / this.ms)
      const e = 1 - Math.pow(1 - t, 3)
      this.pos = this.from + (this.target - this.from) * e
      if (t >= 1) this.pos = this.target
    }
    this.onStep()
    this.raf = this.pos === this.target ? 0 : requestAnimationFrame(this.step)
  }
}

/** The Qt app's ui::compact: a page narrower than 760 px lays itself out for a phone held upright. */
export const compact = (w: number) => w > 0 && w < 760
