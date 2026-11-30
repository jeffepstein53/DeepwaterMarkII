// A painted panel whose body is drawn by a closure (the Qt app's acct::PaintPanel): frame, title with ⓘ, entry
// animation (0 → 1, 500 ms, ease-out), the pointer position for hover states. Placed absolutely by the page's layout.
// Test hook DW_HOVER=x,y (page coordinates): a fixed pointer for hover states in screenshots.
import { useEffect, useRef, useState, type CSSProperties } from 'react'
import { useCanvas } from '../../core/canvas'
import { useFingerMouse } from '../../core/touch'
import { hook } from '../../core/page'
import { TipBox } from '../../kit'
import { createPortal } from 'react-dom'
import { panelFrame, panelTitle, rect, inR, type R } from './kit'

export type Pt = { x: number; y: number } | null
export type PaintFn = (g: CanvasRenderingContext2D, r: R, mouse: Pt, anim: number) => void

let fake: { x: number; y: number } | null | undefined
export function fakeCursor(): { x: number; y: number } | null {
  if (fake === undefined) {
    const h = hook('DW_HOVER')
    const p = h?.split(',').map(Number)
    fake = p && p.length === 2 && p.every(Number.isFinite) ? { x: p[0], y: p[1] } : null
  }
  return fake
}

/** The panel's offset in its page (for DW_HOVER). */
function pageOffset(el: HTMLElement): { x: number; y: number } {
  const page = el.closest('.dw-page') as HTMLElement | null
  const a = el.getBoundingClientRect(), b = page?.getBoundingClientRect() ?? { left: 0, top: 0 }
  return { x: a.left - b.left, y: a.top - b.top }
}

export interface PaintPanelProps {
  box: R
  paint: PaintFn
  deps?: unknown[]
  title?: string
  info?: string
  titleColor?: string
  titlePx?: number
  titleSp?: number
  highlight?: boolean
  frame?: boolean
  hoverable?: boolean
  /** Changing it replays the entry animation. */
  play?: number
  onClick?: (p: { x: number; y: number }) => void
  /** A plain tooltip for the whole panel, or one computed from the pointer. */
  tip?: string | ((p: { x: number; y: number }) => string)
  cursor?: (p: { x: number; y: number }) => string
  style?: CSSProperties
  /** repaint every frame while true (pulsing dots) */
  ticking?: number
}

export function PaintPanel(p: PaintPanelProps) {
  const mouse = useRef<Pt>(null)
  const anim = useRef(1)
  const infoRect = useRef<R | null>(null)
  const [tipAt, setTipAt] = useState<{ x: number; y: number; text: string } | null>(null)
  const timer = useRef<number | null>(null)
  const ref = useCanvas((g, w, h) => {
    const r = rect(0, 0, w, h)
    if (p.frame !== false) panelFrame(g, r, !!p.highlight)
    infoRect.current = p.title ? panelTitle(g, r, p.title, !!p.info, p.titleColor ?? '#807d6c', p.titlePx ?? 10, p.titleSp ?? 2.2) : null
    let m = mouse.current
    const f = fakeCursor()
    if (f && ref.current) { const o = pageOffset(ref.current); const lx = f.x - o.x + 0.5, ly = f.y - o.y + 0.5; m = inR(r, lx, ly) ? { x: lx, y: ly } : null }
    p.paint(g, r, p.hoverable ? m : null, anim.current)
  }, [...(p.deps ?? []), p.title, p.highlight, p.box.w, p.box.h, p.ticking])
  useFingerMouse(ref)   // the finger is a mouse (Qt: the touch's mouse events): drags, taps (core/touch)
  // entry animation
  useEffect(() => {
    if (!p.play) return
    let raf = 0
    const t0 = performance.now()
    const step = (t: number) => {
      const x = Math.min(1, (t - t0) / 500)
      anim.current = 1 - Math.pow(1 - x, 3)
      ref.repaint()
      if (x < 1) raf = requestAnimationFrame(step)
    }
    anim.current = 0
    raf = requestAnimationFrame(step)
    return () => cancelAnimationFrame(raf)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [p.play])
  // a fake pointer is placed once the layout settled
  useEffect(() => { if (fakeCursor()) { const h = setTimeout(() => ref.repaint(), 300); return () => clearTimeout(h) } }, [p.box.x, p.box.y])
  const local = (e: React.MouseEvent) => { const b = (e.currentTarget as HTMLElement).getBoundingClientRect(); return { x: e.clientX - b.left, y: e.clientY - b.top } }
  const tipFor = (pt: { x: number; y: number }) => {
    const ir = infoRect.current
    if (p.info && ir && inR(rect(ir.x - 4, ir.y - 4, ir.w + 8, ir.h + 8), pt.x, pt.y)) return p.info
    return typeof p.tip === 'function' ? p.tip(pt) : p.tip ?? ''
  }
  return (
    <>
      <canvas ref={ref}
        style={{ position: 'absolute', left: p.box.x, top: p.box.y, width: p.box.w, height: p.box.h, display: 'block', ...p.style }}
        onMouseMove={(e) => {
          const pt = local(e)
          mouse.current = pt
          if (p.hoverable) ref.repaint()
          const el = e.currentTarget
          el.style.cursor = p.cursor ? p.cursor(pt) : p.onClick ? 'pointer' : 'default'
          const tx = tipFor(pt)
          if (timer.current) clearTimeout(timer.current)
          if (!tx) { setTipAt(null); return }
          const cx = e.clientX, cy = e.clientY
          if (tipAt) setTipAt({ x: cx, y: cy, text: tx })
          else timer.current = window.setTimeout(() => setTipAt({ x: cx, y: cy, text: tx }), 500)
        }}
        onMouseLeave={() => { mouse.current = null; if (timer.current) clearTimeout(timer.current); setTipAt(null); if (p.hoverable) ref.repaint() }}
        onMouseDown={(e) => { if (e.button === 0 && p.onClick) p.onClick(local(e)) }}
      />
      {tipAt ? createPortal(<TipBox x={tipAt.x} y={tipAt.y}>{tipAt.text}</TipBox>, document.body) : null}
    </>
  )
}
