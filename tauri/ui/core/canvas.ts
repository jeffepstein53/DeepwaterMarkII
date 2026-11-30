// Painted widgets (the Qt app's QPainter paintEvent): a <canvas> sized to its box at the device pixel ratio, repainted
// when its size, the theme or deps change.
//   const ref = useCanvas((g, w, h) => { g.fillStyle = pal().panel; g.fillRect(0, 0, w, h) }, [data])
//   <canvas ref={ref} style={{ width: '100%', height: 240 }} />
// g is already scaled: draw in CSS pixels. Call the returned ref's .repaint() for animation frames, or .repaintRect()
// when only a small part changes (a blinking dot or cursor): the rest of the canvas is not painted again.
import { useEffect, useRef } from 'react'
import { useThemeRevision } from './theme'

export type Paint = (g: CanvasRenderingContext2D, w: number, h: number) => void
/** repaint(): the whole canvas. repaintRect(x, y, w, h, part?): only that rect (CSS px, widened to whole device pixels),
 *  the rest keeps its pixels; `part` (default: the paint function) must draw everything a full paint draws there. */
export type CanvasRef = React.RefObject<HTMLCanvasElement | null> & {
  repaint: () => void
  repaintRect: (x: number, y: number, w: number, h: number, part?: Paint) => void
}

export function useCanvas(paint: Paint, deps: unknown[] = []): CanvasRef {
  const ref = useRef<HTMLCanvasElement | null>(null) as CanvasRef
  const paintRef = useRef(paint)
  paintRef.current = paint
  const rev = useThemeRevision()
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
    paintRef.current(g, w, h)
  }
  ref.repaint = draw
  ref.repaintRect = (x, y, rw, rh, part) => {
    const c = ref.current
    if (!c) return
    const w = c.clientWidth, h = c.clientHeight
    const dpr = window.devicePixelRatio || 1
    // a canvas that was resized (or never painted) has no old pixels to keep: paint it all
    if (!w || !h || c.width !== Math.round(w * dpr) || c.height !== Math.round(h * dpr)) { draw(); return }
    const x0 = Math.max(0, Math.floor(x * dpr)), y0 = Math.max(0, Math.floor(y * dpr))
    const x1 = Math.min(c.width, Math.ceil((x + rw) * dpr)), y1 = Math.min(c.height, Math.ceil((y + rh) * dpr))
    if (x1 <= x0 || y1 <= y0) return
    const g = c.getContext('2d')!
    g.save()
    g.setTransform(1, 0, 0, 1, 0, 0)
    g.beginPath(); g.rect(x0, y0, x1 - x0, y1 - y0); g.clip()
    g.clearRect(x0, y0, x1 - x0, y1 - y0)
    g.setTransform(dpr, 0, 0, dpr, 0, 0)
    ;(part ?? paintRef.current)(g, w, h)
    g.restore()
  }
  useEffect(() => {
    const c = ref.current
    if (!c) return
    const ro = new ResizeObserver(() => draw())
    ro.observe(c)
    // a canvas painted before a web font arrived keeps the fallback face: paint again when fonts finish loading
    const fonts = (document as Document & { fonts?: FontFaceSet }).fonts
    const loaded = () => draw()
    fonts?.addEventListener?.('loadingdone', loaded)
    return () => { ro.disconnect(); fonts?.removeEventListener?.('loadingdone', loaded) }
  }, [])
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useEffect(draw, [rev, ...deps])
  return ref
}

/** Corner brackets of the reference's panels on any canvas rect. */
export function drawBrackets(g: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, color: string, len = 9,
  corners: { tl?: boolean; br?: boolean; tr?: boolean; bl?: boolean } = { tl: true, br: true }) {
  g.save(); g.strokeStyle = color; g.lineWidth = 2; g.lineCap = 'square'
  const L = x + 1, T = y + 1, R = x + w - 1, B = y + h - 1
  g.beginPath()
  if (corners.tl) { g.moveTo(L + len, T); g.lineTo(L, T); g.lineTo(L, T + len) }
  if (corners.tr) { g.moveTo(R - len, T); g.lineTo(R, T); g.lineTo(R, T + len) }
  if (corners.bl) { g.moveTo(L + len, B); g.lineTo(L, B); g.lineTo(L, B - len) }
  if (corners.br) { g.moveTo(R - len, B); g.lineTo(R, B); g.lineTo(R, B - len) }
  g.stroke(); g.restore()
}
