// A drawing block of a note: a canvas drawn on with the mouse, a pen or a finger. Strokes are kept in thousandths of the
// block's width (api/notes.ts), so a drawing keeps its shape on a phone and on a wide window; its height follows the
// width (the handle under it changes the ratio). The pen (colour, width) is shared by every drawing (setting
// `notes.pen`); the eraser takes away the strokes it touches; ↶ (or ⌘Z on the drawing) takes back the last change.
// A finger draws only once ✎ is on (touch devices), so that a finger on a drawing still scrolls the note.
import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { t } from '../../../core/i18n'
import { useSetting } from '../../../core/settings'
import { pal, useThemeRevision } from '../../../core/theme'
import type { DrawBlock as Draw, Ink, Stroke } from '../../../api/notes'

const nt = (s: string, ...a: unknown[]) => t('notes', s, ...a)
const INKS: Ink[] = ['ink', 'accent', 'red', 'green', 'blue']
const WIDTHS = [2, 4, 9]   // thousandths of the width
const MIN_H = 120, MAX_H = 3000
const isMac = /Mac|iPhone|iPad/.test(navigator.platform)
/** A device driven by fingers (a phone, a tablet): the finger scrolls until ✎ is on. */
export const coarse = () => matchMedia('(pointer: coarse)').matches

export function inkColor(c: Ink): string {
  const p = pal()
  return c === 'ink' ? p.text : c === 'accent' ? p.accent : c === 'red' ? '#f0524f' : c === 'green' ? '#38c172' : '#4b8dff'
}

/** The strokes painted on a context whose unit is a thousandth of the width (`k` px each). */
function paint(g: CanvasRenderingContext2D, strokes: Stroke[], k: number) {
  g.lineCap = 'round'
  g.lineJoin = 'round'
  for (const s of strokes) paintStroke(g, s, k)
}
function paintStroke(g: CanvasRenderingContext2D, s: Stroke, k: number) {
  const p = s.p, n = p.length / 2
  if (!n) return
  g.strokeStyle = g.fillStyle = inkColor(s.c)
  g.lineWidth = Math.max(1, s.w * k)
  if (n === 1) {
    g.beginPath()
    g.arc(p[0] * k, p[1] * k, Math.max(0.5, (s.w * k) / 2), 0, Math.PI * 2)
    g.fill()
    return
  }
  g.beginPath()
  g.moveTo(p[0] * k, p[1] * k)
  // through the midpoints: a smooth line from the points the pointer gave
  for (let i = 1; i < n - 1; i++) {
    const x = p[2 * i] * k, y = p[2 * i + 1] * k
    g.quadraticCurveTo(x, y, ((p[2 * i] + p[2 * i + 2]) / 2) * k, ((p[2 * i + 1] + p[2 * i + 3]) / 2) * k)
  }
  g.lineTo(p[2 * n - 2] * k, p[2 * n - 1] * k)
  g.stroke()
}

/** Whether the eraser at (x, y) with radius r touches the stroke. */
function touches(s: Stroke, x: number, y: number, r: number): boolean {
  const p = s.p, rr = r + s.w / 2
  for (let i = 0; i < p.length; i += 2) {
    const ax = p[i], ay = p[i + 1]
    const bx = i + 2 < p.length ? p[i + 2] : ax, by = i + 2 < p.length ? p[i + 3] : ay
    const dx = bx - ax, dy = by - ay, l = dx * dx + dy * dy
    const u = l ? Math.max(0, Math.min(1, ((x - ax) * dx + (y - ay) * dy) / l)) : 0
    const ex = ax + u * dx - x, ey = ay + u * dy - y
    if (ex * ex + ey * ey <= rr * rr) return true
  }
  return false
}

const round1 = (v: number) => Math.round(v * 10) / 10

export function DrawBlock({ block, onChange }: { block: Draw; onChange: (b: Draw) => void }) {
  useThemeRevision()
  const [pen, setPen] = useSetting<{ c: Ink; w: number }>('notes.pen', { c: 'ink', w: WIDTHS[1] })
  const [erase, setErase] = useState(false)
  const [armed, setArmed] = useState(false)   // touch devices: ✎ on, the finger draws
  const box = useRef<HTMLDivElement>(null)
  const cv = useRef<HTMLCanvasElement>(null)
  const [w, setW] = useState(0)
  const blockRef = useRef(block)
  blockRef.current = block
  const history = useRef<Stroke[][]>([])
  // the gesture under way: the stroke being drawn, or the strokes the eraser has taken so far
  const live = useRef<{ id: number; stroke?: Stroke; gone?: Set<Stroke> } | null>(null)
  const [dragH, setDragH] = useState<number | null>(null)
  const h = dragH ?? block.h
  const k = w / 1000

  useLayoutEffect(() => {
    const el = box.current
    if (!el) return
    const ro = new ResizeObserver(() => setW(el.clientWidth))
    ro.observe(el)
    setW(el.clientWidth)
    return () => ro.disconnect()
  }, [])

  const redraw = () => {
    const c = cv.current
    if (!c || !w) return
    const dpr = window.devicePixelRatio || 1
    const pw = Math.round(w * dpr), ph = Math.round(h * k * dpr)
    if (c.width !== pw || c.height !== ph) { c.width = pw; c.height = ph }
    const g = c.getContext('2d')!
    g.setTransform(dpr, 0, 0, dpr, 0, 0)
    g.clearRect(0, 0, w, h * k)
    const gone = live.current?.gone
    paint(g, gone ? blockRef.current.strokes.filter((s) => !gone.has(s)) : blockRef.current.strokes, k)
    if (live.current?.stroke) paintStroke(g, live.current.stroke, k)
  }
  useLayoutEffect(redraw)

  const commit = (strokes: Stroke[]) => {
    history.current.push(blockRef.current.strokes)
    if (history.current.length > 100) history.current.shift()
    onChange({ ...blockRef.current, strokes })
  }
  const undo = () => {
    const prev = history.current.pop()
    if (prev) onChange({ ...blockRef.current, strokes: prev })
  }

  const at = (e: { clientX: number; clientY: number }) => {
    const r = cv.current!.getBoundingClientRect()
    return [round1((e.clientX - r.left) / k), round1((e.clientY - r.top) / k)]
  }
  const canDraw = (e: React.PointerEvent) => (e.pointerType === 'mouse' ? e.button === 0 : !coarse() || armed)
  const down = (e: React.PointerEvent<HTMLCanvasElement>) => {
    if (!k || live.current || !canDraw(e)) return
    e.preventDefault()
    try { e.currentTarget.setPointerCapture(e.pointerId) } catch { /* a pointer already gone */ }
    box.current?.focus({ preventScroll: true })
    const [x, y] = at(e)
    if (erase) {
      const gone = new Set(blockRef.current.strokes.filter((s) => touches(s, x, y, 10)))
      live.current = { id: e.pointerId, gone }
    } else live.current = { id: e.pointerId, stroke: { c: pen.c, w: pen.w, p: [x, y] } }
    redraw()
  }
  const move = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const g = live.current
    if (!g || g.id !== e.pointerId) return
    const evs = (e.nativeEvent.getCoalescedEvents?.() ?? []).length ? e.nativeEvent.getCoalescedEvents() : [e.nativeEvent]
    for (const ev of evs) {
      const [x, y] = at(ev)
      if (g.gone) { for (const s of blockRef.current.strokes) if (!g.gone.has(s) && touches(s, x, y, 10)) g.gone.add(s) }
      else if (g.stroke) {
        const p = g.stroke.p, lx = p[p.length - 2], ly = p[p.length - 1]
        if (Math.hypot(x - lx, y - ly) >= 1.2) p.push(x, y)   // under ~1 px at a usual width: not kept
      }
    }
    redraw()
  }
  const up = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const g = live.current
    if (!g || g.id !== e.pointerId) return
    live.current = null
    if (g.gone) { if (g.gone.size) commit(blockRef.current.strokes.filter((s) => !g.gone!.has(s))); else redraw() }
    else if (g.stroke) commit([...blockRef.current.strokes, g.stroke])
  }

  // the handle under the drawing: its height
  const resize = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!k) return
    e.preventDefault()
    const el = e.currentTarget
    el.setPointerCapture(e.pointerId)
    const y0 = e.clientY, h0 = block.h
    let cur = h0
    const mv = (ev: PointerEvent) => { cur = Math.round(Math.max(MIN_H, Math.min(MAX_H, h0 + (ev.clientY - y0) / k))); setDragH(cur) }
    const done = () => {
      el.removeEventListener('pointermove', mv)
      el.removeEventListener('pointerup', done)
      el.removeEventListener('pointercancel', done)
      setDragH(null)
      if (cur !== h0) onChange({ ...blockRef.current, h: cur })
    }
    el.addEventListener('pointermove', mv)
    el.addEventListener('pointerup', done)
    el.addEventListener('pointercancel', done)
  }

  useEffect(() => { if (!erase && !armed) live.current = null }, [erase, armed])
  const touchDev = coarse()
  return (
    <div className="nt-draw">
      <div className="nt-draw-tools">
        {touchDev ? (
          <button className={`nt-tool arm${armed ? ' on' : ''}`} onClick={() => setArmed(!armed)} title={nt('Draw with the finger')}>
            {armed ? nt('DONE') : nt('✎ DRAW')}
          </button>
        ) : null}
        {INKS.map((c) => (
          <button key={c} className={`nt-ink${!erase && pen.c === c ? ' on' : ''}`} title={nt('Colour')}
            onClick={() => { setPen({ ...pen, c }); setErase(false) }}>
            <i style={{ background: inkColor(c) }} />
          </button>
        ))}
        <span className="nt-sep" />
        {WIDTHS.map((wd) => (
          <button key={wd} className={`nt-width${!erase && pen.w === wd ? ' on' : ''}`} title={nt('Width')}
            onClick={() => { setPen({ ...pen, w: wd }); setErase(false) }}>
            <i style={{ width: 4 + wd * 1.4, height: 4 + wd * 1.4 }} />
          </button>
        ))}
        <span className="nt-sep" />
        <button className={`nt-tool${erase ? ' on' : ''}`} onClick={() => setErase(!erase)} title={nt('Eraser: takes away the strokes it touches')}>{nt('ERASER')}</button>
        <button className="nt-tool" onClick={undo} disabled={!history.current.length} title={nt('Undo (%1)', isMac ? '⌘Z' : 'Ctrl+Z')}>↶</button>
        <button className="nt-tool" disabled={!block.strokes.length} onClick={() => commit([])} title={nt('Clear the drawing (↶ brings it back)')}>{nt('CLEAR')}</button>
      </div>
      <div ref={box} className={`nt-canvas${erase ? ' erase' : ''}${touchDev && !armed ? ' idle' : ''}`} tabIndex={-1}
        onKeyDown={(e) => { if ((isMac ? e.metaKey : e.ctrlKey) && !e.shiftKey && e.key.toLowerCase() === 'z') { e.preventDefault(); undo() } }}>
        <canvas ref={cv} style={{ height: h * k, touchAction: touchDev && !armed ? 'pan-y' : 'none' }}
          onPointerDown={down} onPointerMove={move} onPointerUp={up} onPointerCancel={up} />
        {!block.strokes.length && !live.current ? <div className="nt-draw-hint">{touchDev && !armed ? nt('Tap ✎ DRAW, then draw with your finger') : nt('Draw here')}</div> : null}
      </div>
      <div className="nt-draw-resize" onPointerDown={resize} title={nt('Drag to change the height')}><i /></div>
    </div>
  )
}
