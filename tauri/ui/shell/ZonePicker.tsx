// The zone picker of the screen capture (⌘⇧A, shell/capture.ts), like the window picker of a screen share: the window
// dimmed but for the zone under the pointer, framed and named. A click takes that zone (with those added before), a
// Shift+click adds it (or takes it back), a drag draws a free rectangle (Shift: added), ↑ / ↓ or the wheel go to the
// larger or smaller zone around the pointer, Enter takes the zones added, Esc cancels. Only the page the keyboard works
// on (the framed pane in the split view) has zones; the side drawer is out of the way meanwhile.
import { useEffect, useMemo, useRef, useState } from 'react'
import './capture.css'
import { t } from '../core/i18n'
import { comboOf, actionOf, label as keyLabel, keysOf } from './keymap'
import { findZones, zonesAt, rectZone, sameZone, type Zone, type Box } from './zones'

const ct = (s: string, ...a: unknown[]) => t('capture', s, ...a)
const same = sameZone
const sizeText = (b: Box) => `${Math.round(b.w)} × ${Math.round(b.h)}`

export function ZonePicker({ page, message, onDone, onCancel }: { page: HTMLElement; message: string; onDone: (z: Zone[]) => void; onCancel: () => void }) {
  const [rev, setRev] = useState(0)                          // the zones found again (a resize)
  const zones = useMemo(() => findZones(page), [page, rev])
  const [pt, setPt] = useState<{ x: number; y: number } | null>(null)
  const [level, setLevel] = useState(0)                      // 0: the smallest zone under the pointer, 1 the one around it…
  const [picked, setPicked] = useState<Zone[]>([])
  const [drag, setDrag] = useState<Box | null>(null)
  const root = useRef<HTMLDivElement>(null)
  const pageBox = page.getBoundingClientRect()

  const under = pt ? zonesAt(zones, pt.x, pt.y) : []
  const hover = under.length ? under[Math.min(level, under.length - 1)] : null
  const live = useRef({ picked, hover, under, onDone, onCancel })
  live.current = { picked, hover, under, onDone, onCancel }

  const finish = (l: Zone[]) => { if (l.length) onDone(l) }
  const toggle = (z: Zone) => setPicked((l) => (l.some((x) => same(x, z)) ? l.filter((x) => !same(x, z)) : [...l, z]))

  useEffect(() => {
    root.current?.focus()
    const resize = () => { setRev((r) => r + 1); setPicked([]) }
    window.addEventListener('resize', resize)
    // first in line: no page key, no shortcut runs under the picker; ⌘⇧S (capture) takes the zones added
    const key = (e: KeyboardEvent) => {
      const c = comboOf(e)
      if (!c) return
      e.preventDefault(); e.stopPropagation()
      const L = live.current
      if (e.key === 'Escape') L.onCancel()
      else if (e.key === 'Enter' || actionOf(c) === 'capture') { if (L.picked.length) L.onDone(L.picked) }
      else if (e.key === 'ArrowUp') setLevel((v) => Math.min(v + 1, Math.max(0, L.under.length - 1)))
      else if (e.key === 'ArrowDown') setLevel((v) => Math.max(0, v - 1))
    }
    window.addEventListener('keydown', key, true)
    return () => { window.removeEventListener('resize', resize); window.removeEventListener('keydown', key, true) }
  }, [])

  const down = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return
    if ((e.target as HTMLElement).closest('.dw-cap-bar')) return
    e.preventDefault()
    const el = e.currentTarget
    try { el.setPointerCapture(e.pointerId) } catch { /* gone */ }
    const x0 = e.clientX, y0 = e.clientY, shift = e.shiftKey
    let box: Box | null = null
    const mv = (ev: PointerEvent) => {
      if (!box && Math.hypot(ev.clientX - x0, ev.clientY - y0) < 5) return
      box = { x: Math.min(x0, ev.clientX), y: Math.min(y0, ev.clientY), w: Math.abs(ev.clientX - x0), h: Math.abs(ev.clientY - y0) }
      setDrag(box)
    }
    const up = (ev: PointerEvent) => {
      el.removeEventListener('pointermove', mv)
      el.removeEventListener('pointerup', up)
      el.removeEventListener('pointercancel', up)
      setDrag(null)
      if (ev.type !== 'pointerup') return
      const L = live.current
      const z = box ? rectZone(page, box) : L.hover
      if (!z) return
      if (shift) { toggle(z); return }
      finish(L.picked.some((x) => same(x, z)) ? L.picked : [...L.picked, z])
    }
    el.addEventListener('pointermove', mv)
    el.addEventListener('pointerup', up)
    el.addEventListener('pointercancel', up)
  }
  const move = (e: React.PointerEvent) => {
    const p = { x: e.clientX, y: e.clientY }
    const before = pt ? zonesAt(zones, pt.x, pt.y)[0] : null
    const now = zonesAt(zones, p.x, p.y)[0]
    if (before !== now) setLevel(0)   // another zone under the pointer: its smallest first
    setPt(p)
  }
  const wheel = (e: React.WheelEvent) => {
    if (Math.abs(e.deltaY) < 4) return
    setLevel((v) => (e.deltaY < 0 ? Math.min(v + 1, Math.max(0, under.length - 1)) : Math.max(0, v - 1)))
  }

  // the veil: the window dimmed, with holes for the zones taken, the one under the pointer and the rectangle drawn
  const W = window.innerWidth, H = window.innerHeight
  const holes: Box[] = [...picked.map((z) => z.box), ...(drag ? [drag] : hover && !picked.some((x) => same(x, hover)) ? [hover.box] : [])]
  const d = `M0 0H${W}V${H}H0Z` + holes.map((b) => `M${b.x} ${b.y}V${b.y + b.h}H${b.x + b.w}V${b.y}Z`).join('')
  const capKey = keysOf('capture')[0]
  const hint = [ct('Click: this zone'), ct('Shift+click: add zones'), ct('Drag: a free rectangle'), ct('↑ ↓ or wheel: larger or smaller zone'), ct('Esc: cancel')].join('  ·  ')
  const tag = (b: Box, text: string, n?: number) => {
    const above = b.y - pageBox.top >= 26
    return (
      <div className="dw-cap-tag" style={{ left: Math.max(4, Math.min(b.x, W - 260)), top: above ? b.y - 24 : b.y + 4 }}>
        {n ? <b>{n}</b> : null}<span>{text}</span>
      </div>
    )
  }
  return (
    <div ref={root} className="dw-cap" tabIndex={-1} onPointerDown={down} onPointerMove={move} onWheel={wheel}
      onPointerLeave={() => setPt(null)} onContextMenu={(e) => e.preventDefault()}>
      <svg className="dw-cap-veil" width={W} height={H}><path d={d} fillRule="evenodd" /></svg>
      {picked.map((z, i) => <div key={'p' + i} className="dw-cap-frame on" style={{ left: z.box.x, top: z.box.y, width: z.box.w, height: z.box.h }} />)}
      {picked.map((z, i) => <span key={'t' + i}>{tag(z.box, z.label || sizeText(z.box), i + 1)}</span>)}
      {hover && !drag && !picked.some((x) => same(x, hover)) ? (
        <>
          <div className="dw-cap-frame" style={{ left: hover.box.x, top: hover.box.y, width: hover.box.w, height: hover.box.h }} />
          {tag(hover.box, (hover.label ? hover.label + '  ·  ' : '') + sizeText(hover.box) + (under.length > 1 ? `  ·  ${Math.min(level, under.length - 1) + 1}/${under.length}` : ''))}
        </>
      ) : null}
      {drag ? <div className="dw-cap-frame drag" style={{ left: drag.x, top: drag.y, width: drag.w, height: drag.h }} /> : null}
      {!zones.length && !drag ? <div className="dw-cap-none" style={{ left: pageBox.left + pageBox.width / 2, top: pageBox.top + pageBox.height / 2 }}>{ct('No zone found on this page: drag a rectangle.')}</div> : null}
      <div className="dw-cap-bar" onPointerDown={(e) => e.stopPropagation()}>
        <div className="dw-cap-title">{ct('CHOOSE THE ZONE TO CAPTURE')}</div>
        {message ? <div className="dw-cap-msg">{message}</div> : null}
        <div className="dw-cap-hint">{hint}</div>
        <div className="dw-cap-btns">
          <button className="dw-cap-btn primary" disabled={!picked.length} onClick={() => finish(picked)}
            title={capKey ? ct('Enter or %1', keyLabel(capKey)) : ct('Enter')}>{picked.length > 1 ? ct('CAPTURE %1 ZONES', picked.length) : ct('CAPTURE')}</button>
          <button className="dw-cap-btn" onClick={onCancel} title="Esc">{ct('CANCEL')}</button>
        </div>
      </div>
    </div>
  )
}
