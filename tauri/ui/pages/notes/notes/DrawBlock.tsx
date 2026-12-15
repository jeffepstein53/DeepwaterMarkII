// A drawing block of a note: a canvas drawn on with the mouse, a pen or a finger. Strokes are kept in thousandths of the
// block's width (api/notes.ts), so a drawing keeps its shape on a phone and on a wide window; its height follows the
// width (the handle under it changes the ratio). The pen (colour, width) is shared by every drawing (setting
// `notes.pen`); the eraser takes away the strokes it touches; ↶ (or ⌘Z on the drawing) takes back the last change.
// A finger draws only once ✎ is on (touch devices), so that a finger on a drawing still scrolls the note.
//
// As in Apple Notes:
//   - Shapes (draw/shapes.ts): hold still for half a second at the end of a stroke and a rough line, arrow, rectangle,
//     triangle, circle or ellipse becomes a clean one (a line then still follows the pen until it is lifted); with
//     SHAPES on (setting `notes.autoShapes`), every stroke that looks like one does when lifted. A clean shape is an
//     ordinary stroke: the format does not change.
//   - RULER: a straightedge over the drawing, moved by dragging it, turned by its knob or with two fingers (15° steps
//     catch); a stroke that starts at its edge is a straight line along it.
//   - LASSO: strokes encircled (or tapped) are selected; dragged, they move; a colour or a width changes theirs;
//     ⧉ duplicates them (⌘D), ⌫ removes them; ⌘A selects them all, Esc none.
import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { t } from '../../../core/i18n'
import { useSetting } from '../../../core/settings'
import { pal, useThemeRevision } from '../../../core/theme'
import type { DrawBlock as Draw, Ink, Stroke } from '../../../api/notes'
import { recognize, type ShapeKind } from './draw/shapes'
import { RULER_PX, lassoPick, onRuler, round1, rulerDeg, rulerEdge, shifted, snap15, strokesBox, type Ruler } from './draw/tools'
import './draw.css'

const nt = (s: string, ...a: unknown[]) => t('notes', s, ...a)
const INKS: Ink[] = ['ink', 'accent', 'red', 'green', 'blue']
const WIDTHS = [2, 4, 9]   // thousandths of the width
const MIN_H = 120, MAX_H = 3000
const STILL_MS = 500, STILL_PX = 4   // a pen held this still this long: the stroke becomes a clean shape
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

type Mode = 'pen' | 'erase' | 'lasso'
/** The gesture under way: a stroke being drawn (`ruled`: along the ruler's edge at that offset; `snapped`: already
 *  made a clean shape; ax, ay: where the pen last stood still), the strokes the eraser has taken so far, a lasso being
 *  drawn, the selection being moved. */
type Gesture =
  | { kind: 'pen'; id: number; stroke: Stroke; ruled?: number; snapped?: ShapeKind; ax: number; ay: number; timer: number }
  | { kind: 'erase'; id: number; gone: Set<Stroke> }
  | { kind: 'lasso'; id: number; path: number[] }
  | { kind: 'move'; id: number; x0: number; y0: number; dx: number; dy: number }

export function DrawBlock({ block, onChange, onRemove }: { block: Draw; onChange: (b: Draw) => void; onRemove: () => void }) {
  useThemeRevision()
  const [pen, setPen] = useSetting<{ c: Ink; w: number }>('notes.pen', { c: 'ink', w: WIDTHS[1] })
  const [autoShapes, setAutoShapes] = useSetting<boolean>('notes.autoShapes', false)
  const [mode, setModeState] = useState<Mode>('pen')
  const [ruler, setRuler] = useState<Ruler | null>(null)
  const [picked, setPicked] = useState<ReadonlySet<Stroke>>(new Set())
  const [armed, setArmed] = useState(false)   // touch devices: ✎ on, the finger draws
  const box = useRef<HTMLDivElement>(null)
  const cv = useRef<HTMLCanvasElement>(null)
  const [w, setW] = useState(0)
  const blockRef = useRef(block)
  blockRef.current = block
  const history = useRef<Stroke[][]>([])
  const live = useRef<Gesture | null>(null)
  const [dragH, setDragH] = useState<number | null>(null)
  const h = dragH ?? block.h
  const k = w / 1000
  // the lasso's strokes still in the drawing (an undo may have taken them away)
  const sel = block.strokes.filter((s) => picked.has(s))
  const pickedRef = useRef(picked)
  pickedRef.current = picked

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
    const ge = live.current, all = blockRef.current.strokes, mine = pickedRef.current
    const shown = ge?.kind === 'erase' ? all.filter((s) => !ge.gone.has(s))
      : ge?.kind === 'move' ? all.map((s) => (mine.has(s) ? shifted(s, ge.dx, ge.dy) : s)) : all
    paint(g, shown, k)
    if (ge?.kind === 'pen') paintStroke(g, ge.stroke, k)
    // the lasso being drawn, the box around what it took
    g.save()
    g.strokeStyle = pal().accent
    g.lineWidth = 1
    g.setLineDash([5, 4])
    if (ge?.kind === 'lasso' && ge.path.length >= 4) {
      g.beginPath()
      g.moveTo(ge.path[0] * k, ge.path[1] * k)
      for (let i = 2; i < ge.path.length; i += 2) g.lineTo(ge.path[i] * k, ge.path[i + 1] * k)
      g.stroke()
    }
    const b = strokesBox(all.filter((s) => mine.has(s)))
    if (b) {
      const dx = ge?.kind === 'move' ? ge.dx : 0, dy = ge?.kind === 'move' ? ge.dy : 0
      g.strokeRect((b.x0 + dx) * k - 5, (b.y0 + dy) * k - 5, (b.x1 - b.x0) * k + 10, (b.y1 - b.y0) * k + 10)
    }
    g.restore()
  }
  useLayoutEffect(redraw)
  const redrawRef = useRef(redraw)
  redrawRef.current = redraw

  const commit = (strokes: Stroke[]) => {
    history.current.push(blockRef.current.strokes)
    if (history.current.length > 100) history.current.shift()
    onChange({ ...blockRef.current, strokes })
  }
  const undo = () => {
    const prev = history.current.pop()
    if (prev) onChange({ ...blockRef.current, strokes: prev })
  }
  const setMode = (m: Mode) => {
    setModeState(m)
    if (m !== 'lasso') setPicked(new Set())
  }

  // ---- the selection ----
  /** The selected strokes changed by f (a colour, a width), still selected. */
  const changeSel = (f: (s: Stroke) => Stroke) => {
    const out = new Set<Stroke>()
    commit(blockRef.current.strokes.map((s) => { if (!picked.has(s)) return s; const n = f(s); out.add(n); return n }))
    setPicked(out)
  }
  const removeSel = () => { commit(blockRef.current.strokes.filter((s) => !picked.has(s))); setPicked(new Set()) }
  const duplicateSel = () => {
    const copies = sel.map((s) => shifted(s, 20, 20))
    commit([...blockRef.current.strokes, ...copies])
    setPicked(new Set(copies))
  }

  const at = (e: { clientX: number; clientY: number }) => {
    const r = cv.current!.getBoundingClientRect()
    return [round1((e.clientX - r.left) / k), round1((e.clientY - r.top) / k)]
  }
  const canDraw = (e: React.PointerEvent) => (e.pointerType === 'mouse' ? e.button === 0 : !coarse() || armed)
  /** The pen held still: the stroke made a clean shape, when it looks like one. */
  const still = (g: Gesture) => {
    if (live.current !== g || g.kind !== 'pen' || g.snapped || g.ruled !== undefined) return
    const r = recognize(g.stroke.p)
    if (!r) return
    g.stroke.p = r.p
    g.snapped = r.kind
    redrawRef.current()
  }
  const down = (e: React.PointerEvent<HTMLCanvasElement>) => {
    if (!k || live.current || !canDraw(e)) return
    e.preventDefault()
    try { e.currentTarget.setPointerCapture(e.pointerId) } catch { /* a pointer already gone */ }
    box.current?.focus({ preventScroll: true })
    const [x, y] = at(e)
    if (mode === 'erase') {
      const gone = new Set(blockRef.current.strokes.filter((s) => touches(s, x, y, 10)))
      live.current = { kind: 'erase', id: e.pointerId, gone }
    } else if (mode === 'lasso') {
      // in the box of the selection: it moves; elsewhere, a new lasso
      const b = strokesBox(sel), pad = 8 / k
      if (b && x >= b.x0 - pad && x <= b.x1 + pad && y >= b.y0 - pad && y <= b.y1 + pad) live.current = { kind: 'move', id: e.pointerId, x0: x, y0: y, dx: 0, dy: 0 }
      else {
        live.current = { kind: 'lasso', id: e.pointerId, path: [x, y] }
        if (picked.size) setPicked(new Set())
      }
    } else {
      const off = ruler ? rulerEdge(ruler, x, y, k, pen.w) : null
      const g: Gesture = { kind: 'pen', id: e.pointerId, stroke: { c: pen.c, w: pen.w, p: off === null ? [x, y] : onRuler(ruler!, off, x, y) }, ax: x, ay: y, timer: 0 }
      if (off !== null) g.ruled = off
      else g.timer = window.setTimeout(() => still(g), STILL_MS)
      live.current = g
    }
    redraw()
  }
  const move = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const g = live.current
    if (!g || g.id !== e.pointerId) return
    const evs = (e.nativeEvent.getCoalescedEvents?.() ?? []).length ? e.nativeEvent.getCoalescedEvents() : [e.nativeEvent]
    for (const ev of evs) {
      const [x, y] = at(ev)
      if (g.kind === 'erase') { for (const s of blockRef.current.strokes) if (!g.gone.has(s) && touches(s, x, y, 10)) g.gone.add(s) }
      else if (g.kind === 'lasso') {
        const p = g.path
        if (Math.hypot(x - p[p.length - 2], y - p[p.length - 1]) >= 2) p.push(x, y)
      } else if (g.kind === 'move') { g.dx = round1(x - g.x0); g.dy = round1(y - g.y0) }
      else {
        const p = g.stroke.p
        if (g.ruled !== undefined) g.stroke.p = [p[0], p[1], ...onRuler(ruler!, g.ruled, x, y)]
        else if (g.snapped) { if (g.snapped === 'line') g.stroke.p = [p[0], p[1], x, y] }
        else {
          const lx = p[p.length - 2], ly = p[p.length - 1]
          if (Math.hypot(x - lx, y - ly) >= 1.2) p.push(x, y)   // under ~1 px at a usual width: not kept
          // moved away from where it stood: the half second starts again
          if (Math.hypot(x - g.ax, y - g.ay) * k > STILL_PX) {
            g.ax = x
            g.ay = y
            clearTimeout(g.timer)
            g.timer = window.setTimeout(() => still(g), STILL_MS)
          }
        }
      }
    }
    redraw()
  }
  const up = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const g = live.current
    if (!g || g.id !== e.pointerId) return
    live.current = null
    const all = blockRef.current.strokes
    if (g.kind === 'erase') { if (g.gone.size) commit(all.filter((s) => !g.gone.has(s))); else redraw() }
    else if (g.kind === 'pen') {
      clearTimeout(g.timer)
      if (autoShapes && !g.snapped && g.ruled === undefined) { const r = recognize(g.stroke.p); if (r) g.stroke.p = r.p }
      commit([...all, g.stroke])
    } else if (e.type === 'pointercancel') redraw()
    else if (g.kind === 'lasso') {
      const p = g.path
      let got = lassoPick(all, p)
      // a tap: the stroke under it
      if (p.length <= 6) { const s = [...all].reverse().find((x) => touches(x, p[0], p[1], 6 / k)); got = s ? [s] : [] }
      setPicked(new Set(got))
      redraw()
    } else if (g.kind === 'move') {
      if (!g.dx && !g.dy) { redraw(); return }
      const out = new Set<Stroke>()
      commit(all.map((s) => { if (!picked.has(s)) return s; const n = shifted(s, g.dx, g.dy); out.add(n); return n }))
      setPicked(out)
    }
  }

  // ---- the ruler: dragged to move it, its knob or two fingers turn it ----
  const rulerRef = useRef(ruler)
  rulerRef.current = ruler
  // kept at once in the ref: two moves may come before the next render
  const putRuler = (r: Ruler) => { rulerRef.current = r; setRuler(r) }
  const fingers = useRef(new Map<number, { x: number; y: number }>())
  const turn = useRef({ raw: 0, off: 0 })   // the angle before the 15° catch, and where the knob was taken
  const rulerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.pointerType === 'mouse' && e.button !== 0) return
    e.preventDefault()
    e.stopPropagation()
    try { e.currentTarget.setPointerCapture(e.pointerId) } catch { /* gone */ }
    fingers.current.set(e.pointerId, { x: e.clientX, y: e.clientY })
    turn.current.raw = rulerRef.current?.a ?? 0
  }
  const rulerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    const m = fingers.current, prev = m.get(e.pointerId), r = rulerRef.current
    if (!prev || !r || !k) return
    m.set(e.pointerId, { x: e.clientX, y: e.clientY })
    const dx = (e.clientX - prev.x) / k, dy = (e.clientY - prev.y) / k
    if (m.size === 1) { putRuler({ ...r, x: r.x + dx, y: r.y + dy }); return }
    // two fingers: turned by the change of the line between them, moved by half the finger's move (their middle)
    const o = [...m.entries()].find(([id]) => id !== e.pointerId)![1]
    let da = Math.atan2(e.clientY - o.y, e.clientX - o.x) - Math.atan2(prev.y - o.y, prev.x - o.x)
    if (da > Math.PI) da -= 2 * Math.PI
    if (da < -Math.PI) da += 2 * Math.PI
    turn.current.raw += da
    putRuler({ x: r.x + dx / 2, y: r.y + dy / 2, a: snap15(turn.current.raw) })
  }
  const rulerUp = (e: React.PointerEvent<HTMLDivElement>) => { fingers.current.delete(e.pointerId); turn.current.raw = rulerRef.current?.a ?? 0 }
  /** The angle from the ruler's middle to the pointer. */
  const angleTo = (e: { clientX: number; clientY: number }) => {
    const r = rulerRef.current!, c = cv.current!.getBoundingClientRect()
    return Math.atan2(e.clientY - (c.top + r.y * k), e.clientX - (c.left + r.x * k))
  }
  const knobDown = (e: React.PointerEvent<HTMLSpanElement>) => {
    if (e.pointerType === 'mouse' && e.button !== 0) return
    e.preventDefault()
    e.stopPropagation()
    try { e.currentTarget.setPointerCapture(e.pointerId) } catch { /* gone */ }
    turn.current.off = angleTo(e) - (rulerRef.current?.a ?? 0)
    fingers.current.set(-1 - e.pointerId, { x: e.clientX, y: e.clientY })
  }
  const knobMove = (e: React.PointerEvent<HTMLSpanElement>) => {
    const r = rulerRef.current
    if (!r || !fingers.current.has(-1 - e.pointerId)) return
    e.stopPropagation()
    putRuler({ ...r, a: snap15(angleTo(e) - turn.current.off) })
  }
  const knobUp = (e: React.PointerEvent<HTMLSpanElement>) => { e.stopPropagation(); fingers.current.delete(-1 - e.pointerId) }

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

  // another tool, ✎ off: the gesture under way is dropped
  useEffect(() => {
    const g = live.current
    if (g?.kind === 'pen') clearTimeout(g.timer)
    live.current = null
  }, [mode, armed])
  useEffect(() => () => { const g = live.current; if (g?.kind === 'pen') clearTimeout(g.timer) }, [])

  const keys = (e: React.KeyboardEvent<HTMLDivElement>) => {
    const mod = isMac ? e.metaKey : e.ctrlKey, key = e.key.toLowerCase()
    const done = () => { e.preventDefault(); e.stopPropagation() }
    if (mod && !e.shiftKey && key === 'z') { done(); undo() }
    else if (mod && !e.shiftKey && key === 'a') { done(); setModeState('lasso'); setPicked(new Set(blockRef.current.strokes)) }
    else if (mod && !e.shiftKey && key === 'd' && sel.length) { done(); duplicateSel() }
    else if ((e.key === 'Backspace' || e.key === 'Delete') && sel.length) { done(); removeSel() }
    else if (e.key === 'Escape' && sel.length) { done(); setPicked(new Set()) }
  }

  const touchDev = coarse()
  const erase = mode === 'erase'
  const allHave = (f: (s: Stroke) => boolean) => sel.length > 0 && sel.every(f)
  const L = Math.ceil(2 * Math.hypot(w, h * k)) + 200   // the ruler's length: across the drawing at any angle
  return (
    <div className="nt-draw">
      <div className="nt-draw-tools">
        {touchDev ? (
          <button className={`nt-tool arm${armed ? ' on' : ''}`} onClick={() => setArmed(!armed)} title={nt('Draw with the finger')}>
            {armed ? nt('DONE') : nt('✎ DRAW')}
          </button>
        ) : null}
        {INKS.map((c) => (
          <button key={c} className={`nt-ink${(sel.length ? allHave((s) => s.c === c) : mode === 'pen' && pen.c === c) ? ' on' : ''}`}
            title={sel.length ? nt('Colour of the selected strokes') : nt('Colour')}
            onClick={() => { if (sel.length) changeSel((s) => ({ ...s, c })); else { setPen({ ...pen, c }); setMode('pen') } }}>
            <i style={{ background: inkColor(c) }} />
          </button>
        ))}
        <span className="nt-sep" />
        {WIDTHS.map((wd) => (
          <button key={wd} className={`nt-width${(sel.length ? allHave((s) => s.w === wd) : mode === 'pen' && pen.w === wd) ? ' on' : ''}`}
            title={sel.length ? nt('Width of the selected strokes') : nt('Width')}
            onClick={() => { if (sel.length) changeSel((s) => ({ ...s, w: wd })); else { setPen({ ...pen, w: wd }); setMode('pen') } }}>
            <i style={{ width: 4 + wd * 1.4, height: 4 + wd * 1.4 }} />
          </button>
        ))}
        <span className="nt-sep" />
        <button className={`nt-tool${erase ? ' on' : ''}`} onClick={() => setMode(erase ? 'pen' : 'erase')} title={nt('Eraser: takes away the strokes it touches')}>{nt('ERASER')}</button>
        <button className={`nt-tool${mode === 'lasso' ? ' on' : ''}`} onClick={() => setMode(mode === 'lasso' ? 'pen' : 'lasso')}
          title={nt('Lasso: circle strokes (or tap one) to select them, then drag them, change their colour or width, duplicate or remove them')}>{nt('LASSO')}</button>
        <button className={`nt-tool${ruler ? ' on' : ''}`} onClick={() => setRuler(ruler ? null : { x: 500, y: round1(h / 2), a: 0 })}
          title={nt('Ruler: drag it to move it, turn it by its knob or with two fingers; a stroke started at its edge is straight')}>{nt('RULER')}</button>
        <button className={`nt-tool${autoShapes ? ' on' : ''}`} onClick={() => setAutoShapes(!autoShapes)}
          title={nt('Shapes: every stroke that looks like a line, an arrow, a rectangle, a triangle, a circle or an ellipse becomes a clean one. Off: hold still for half a second at the end of a stroke')}>{nt('SHAPES')}</button>
        <span className="nt-sep" />
        <button className="nt-tool" onClick={undo} disabled={!history.current.length} title={nt('Undo (%1)', isMac ? '⌘Z' : 'Ctrl+Z')}>↶</button>
        <button className="nt-tool" disabled={!block.strokes.length} onClick={() => commit([])} title={nt('Clear the drawing (↶ brings it back)')}>{nt('CLEAR')}</button>
        {sel.length ? (
          <>
            <span className="nt-sep" />
            <button className="nt-tool nt-sel-dup" onClick={duplicateSel} title={nt('Duplicate the selected strokes (%1)', isMac ? '⌘D' : 'Ctrl+D')}>⧉</button>
            <button className="nt-tool nt-sel-del" onClick={removeSel} title={nt('Delete the selected strokes (⌫)')}>⌫</button>
          </>
        ) : null}
        <span className="nt-sep" />
        <button className="nt-tool nt-remove" onClick={onRemove} title={nt('Delete this drawing block')}>✕ {nt('DELETE')}</button>
      </div>
      <div ref={box} className={`nt-canvas${erase ? ' erase' : ''}${mode === 'lasso' ? ' lasso' : ''}${touchDev && !armed ? ' idle' : ''}`} tabIndex={-1} onKeyDown={keys}>
        <canvas ref={cv} style={{ height: h * k, touchAction: touchDev && !armed ? 'pan-y' : 'none' }}
          onPointerDown={down} onPointerMove={move} onPointerUp={up} onPointerCancel={up} />
        {!block.strokes.length && !live.current ? <div className="nt-draw-hint">{touchDev && !armed ? nt('Tap ✎ DRAW, then draw with your finger') : nt('Draw here')}</div> : null}
        {ruler && k ? (
          <div className="nt-ruler" style={{ left: ruler.x * k - L / 2, top: ruler.y * k - RULER_PX / 2, width: L, height: RULER_PX, transform: `rotate(${ruler.a}rad)` }}
            onPointerDown={rulerDown} onPointerMove={rulerMove} onPointerUp={rulerUp} onPointerCancel={rulerUp}>
            <span className="nt-ruler-deg">{rulerDeg(ruler.a)}°</span>
            <span className="nt-ruler-knob" style={{ left: L / 2 + 110 }} title={nt('Turn the ruler')}
              onPointerDown={knobDown} onPointerMove={knobMove} onPointerUp={knobUp} onPointerCancel={knobUp} />
          </div>
        ) : null}
      </div>
      <div className="nt-draw-resize" onPointerDown={resize} title={nt('Drag to change the height')}><i /></div>
    </div>
  )
}
