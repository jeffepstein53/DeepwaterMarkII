// A painted widget of the Global pages (the Qt app's QWidget::paintEvent + mouse events): a canvas placed absolutely at
// `box`, repainted when deps, its size or the theme change, or when `handle.current()` is called (animation frames).
// Tooltips (QEvent::ToolTip) come from tip(x, y); the wheel goes on to the page scroller unless onWheel takes it.
import { useEffect, useRef, useState, type CSSProperties, type MutableRefObject } from 'react'
import { createPortal } from 'react-dom'
import { useCanvas } from '../../core/canvas'
import { useFinger, type MouseOpts, type Scroller } from '../../core/touch'
import { TipBox } from '../../kit'
import { fontSubs, fontsRevision, type R } from './look'

export interface PaintedProps {
  box: R
  paint: (g: CanvasRenderingContext2D, w: number, h: number) => void
  deps?: unknown[]
  /** set to a repaint function: of the whole canvas, or only of a rect (CSS px; the paint is clipped to it) */
  handle?: MutableRefObject<((r?: R) => void) | null>
  onMove?: (x: number, y: number) => void
  onLeave?: () => void
  onDown?: (x: number, y: number, e: React.MouseEvent) => void
  onDouble?: (x: number, y: number) => void
  /** dy in px (positive = content moves up, as a wheel turned toward the user); true when consumed. */
  onWheel?: (x: number, y: number, dy: number, steps: number) => boolean
  tip?: (x: number, y: number) => string
  cursor?: (x: number, y: number) => string
  style?: CSSProperties
  className?: string
  /** a painted list scrolled by finger (the Qt QScroller TouchGesture); without it the finger is a mouse (core/touch) */
  finger?: Scroller | null
  /** the finger-as-mouse options (pan 'auto' by default: the finger scrolls a scrolled page, else it drags) */
  touch?: MouseOpts
}


export function Painted(p: PaintedProps) {
  const [fr, setFr] = useState(fontsRevision())
  useEffect(() => { const f = () => setFr(fontsRevision()); fontSubs.add(f); return () => { fontSubs.delete(f) } }, [])
  const ref = useCanvas(p.paint, [...(p.deps ?? []), p.box.w, p.box.h, fr])
  if (p.handle) p.handle.current = (r) => (r ? ref.repaintRect(r.x, r.y, r.w, r.h) : ref.repaint())
  useEffect(() => () => { if (p.handle) p.handle.current = null }, [])
  useFinger(ref, p.finger, p.touch)
  const [tip, setTip] = useState<{ x: number; y: number; text: string } | null>(null)
  const timer = useRef<number | null>(null)
  const props = useRef(p)
  props.current = p
  // wheel: a native listener (passive: false) so a consumed wheel does not scroll the page
  useEffect(() => {
    const c = ref.current
    if (!c) return
    const h = (e: WheelEvent) => {
      const f = props.current.onWheel
      if (!f) return
      const b = c.getBoundingClientRect()
      const k = e.deltaMode === 1 ? 33 : e.deltaMode === 2 ? b.height : 1
      const dy = e.deltaY * k
      if (f(e.clientX - b.left, e.clientY - b.top, dy, -dy / 100)) { e.preventDefault(); e.stopPropagation() }
    }
    c.addEventListener('wheel', h, { passive: false })
    return () => c.removeEventListener('wheel', h)
  }, [])
  const local = (e: React.MouseEvent) => { const b = (e.currentTarget as HTMLElement).getBoundingClientRect(); return { x: e.clientX - b.left, y: e.clientY - b.top } }
  return (
    <>
      <canvas ref={ref} className={p.className}
        style={{ position: 'absolute', left: p.box.x, top: p.box.y, width: p.box.w, height: p.box.h, display: p.box.w > 0 && p.box.h > 0 ? 'block' : 'none', ...p.style }}
        onMouseMove={(e) => {
          const { x, y } = local(e)
          p.onMove?.(x, y)
          e.currentTarget.style.cursor = p.cursor ? p.cursor(x, y) : 'default'
          if (!p.tip) return
          const text = p.tip(x, y)
          if (timer.current) clearTimeout(timer.current)
          const cx = e.clientX, cy = e.clientY
          if (!text) { setTip(null); return }
          if (tip) setTip({ x: cx, y: cy, text })
          else timer.current = window.setTimeout(() => setTip({ x: cx, y: cy, text }), 600)
        }}
        onMouseLeave={() => { if (timer.current) clearTimeout(timer.current); setTip(null); p.onLeave?.() }}
        onMouseDown={(e) => { if (e.button === 0 && p.onDown) { const { x, y } = local(e); p.onDown(x, y, e) } }}
        onDoubleClick={(e) => { if (p.onDouble) { const { x, y } = local(e); p.onDouble(x, y) } }}
      />
      {tip ? createPortal(<TipBox x={tip.x} y={tip.y}>{tip.text}</TipBox>, document.body) : null}
    </>
  )
}

/** Size of a DOM box (ResizeObserver). */
export function useSize(ref: React.RefObject<HTMLElement | null>): { w: number; h: number } {
  const [s, setS] = useState({ w: 0, h: 0 })
  useEffect(() => {
    const el = ref.current
    if (!el) return
    const ro = new ResizeObserver(() => setS({ w: el.clientWidth, h: el.clientHeight }))
    ro.observe(el)
    setS({ w: el.clientWidth, h: el.clientHeight })
    return () => ro.disconnect()
  }, [])
  return s
}

/** Re-renders when a web font finishes loading (caches of measured text). */
export function useFontRev(): number {
  const [fr, setFr] = useState(fontsRevision())
  useEffect(() => { const f = () => setFr(fontsRevision()); fontSubs.add(f); return () => { fontSubs.delete(f) } }, [])
  return fr
}
