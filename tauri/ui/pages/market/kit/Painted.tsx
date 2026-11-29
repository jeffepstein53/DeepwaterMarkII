// A painted widget (the Qt app's QWidget::paintEvent + mouse events): a canvas filling its box, repainted when deps,
// the size or the theme change, with local mouse coordinates and a delayed plain-text tooltip (QToolTip).
import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties } from 'react'
import { createPortal } from 'react-dom'
import { useCanvas, type CanvasRef } from '../../../core/canvas'
import { TipBox } from '../../../kit/Tip'
import { useFinger, type MouseOpts, type Scroller } from '../../../core/touch'

export interface Mouse { x: number; y: number; cx: number; cy: number; button: number; e: React.MouseEvent | MouseEvent }
export interface PaintedProps {
  paint: (g: CanvasRenderingContext2D, w: number, h: number) => void
  deps?: unknown[]
  style?: CSSProperties
  className?: string
  cursor?: string
  onMove?: (m: Mouse) => void
  onLeave?: () => void
  onDown?: (m: Mouse) => void
  onUp?: (m: Mouse) => void
  onDouble?: (m: Mouse) => void
  onWheel?: (e: WheelEvent, x: number, y: number) => void
  onContext?: (m: Mouse) => void
  /** Tooltip text at a point (null / '' = none). */
  tip?: (x: number, y: number) => string | null | undefined
  canvasRef?: (r: CanvasRef) => void
  /** a painted list scrolled by finger (the Qt QScroller TouchGesture); without it the finger is a mouse (core/touch) */
  finger?: Scroller | null
  /** the finger-as-mouse options (pan 'auto' by default: the finger scrolls a scrolled page, else it drags) */
  touch?: MouseOpts
}

export function Painted(p: PaintedProps) {
  const ref = useCanvas(p.paint, p.deps ?? [])
  useEffect(() => { p.canvasRef?.(ref) })
  useFinger(ref, p.finger, p.touch)
  const [tip, setTip] = useState<{ text: string; x: number; y: number } | null>(null)
  const pending = useRef<{ text: string; t: number } | null>(null)
  const tipRef = useRef(p.tip); tipRef.current = p.tip
  const wheelRef = useRef(p.onWheel); wheelRef.current = p.onWheel
  useLayoutEffect(() => {
    const c = ref.current
    if (!c) return
    const f = (e: WheelEvent) => { if (!wheelRef.current) return; const r = c.getBoundingClientRect(); wheelRef.current(e, e.clientX - r.left, e.clientY - r.top) }
    c.addEventListener('wheel', f, { passive: false })
    return () => c.removeEventListener('wheel', f)
  }, [])
  const local = (e: React.MouseEvent): Mouse => {
    const r = ref.current!.getBoundingClientRect()
    return { x: e.clientX - r.left, y: e.clientY - r.top, cx: e.clientX, cy: e.clientY, button: e.button, e }
  }
  const updateTip = (m: Mouse) => {
    const t = tipRef.current?.(m.x, m.y) || ''
    if (!t) { if (pending.current) clearTimeout(pending.current.t); pending.current = null; setTip(null); return }
    if (tip && tip.text === t) { setTip({ text: t, x: m.cx, y: m.cy }); return }
    if (pending.current?.text === t) return
    if (pending.current) clearTimeout(pending.current.t)
    setTip(null)
    const x = m.cx, y = m.cy
    pending.current = { text: t, t: window.setTimeout(() => { pending.current = null; setTip({ text: t, x, y }) }, 500) }
  }
  const clearTip = () => { if (pending.current) clearTimeout(pending.current.t); pending.current = null; setTip(null) }
  useEffect(() => clearTip, [])
  return (
    <>
      <canvas ref={ref} className={p.className}
        style={{ display: 'block', width: '100%', height: '100%', cursor: p.cursor, ...p.style }}
        onMouseMove={(e) => { const m = local(e); p.onMove?.(m); if (p.tip) updateTip(m) }}
        onMouseLeave={() => { p.onLeave?.(); clearTip() }}
        onMouseDown={(e) => { clearTip(); p.onDown?.(local(e)) }}
        onMouseUp={(e) => p.onUp?.(local(e))}
        onDoubleClick={(e) => p.onDouble?.(local(e))}
        onContextMenu={(e) => { if (p.onContext) { e.preventDefault(); p.onContext(local(e)) } }} />
      {tip ? createPortal(<TipBox x={tip.x} y={tip.y}>{tip.text}</TipBox>, document.body) : null}
    </>
  )
}

/** Width and height of an element (ResizeObserver). */
export function useSize<T extends HTMLElement>(): [React.RefObject<T | null>, number, number] {
  const ref = useRef<T | null>(null)
  const [s, setS] = useState<[number, number]>([0, 0])
  useLayoutEffect(() => {
    const el = ref.current
    if (!el) return
    const ro = new ResizeObserver(() => setS((o) => (o[0] === el.clientWidth && o[1] === el.clientHeight ? o : [el.clientWidth, el.clientHeight])))
    ro.observe(el)
    setS([el.clientWidth, el.clientHeight])
    return () => ro.disconnect()
  }, [])
  return [ref, s[0], s[1]]
}

/** A tick counter while the page is visible (blinking cursors, pulsing dots): re-renders every `ms`. */
export { useInterval } from '../../../core/page'

/** ui::compact */
export const compact = (w: number) => w > 0 && w < 760
