// The side drawer (Options › General › SIDE DRAWER, setting `ui.drawer`): tools at an edge of the window, over whatever
// page is shown. A handle sticks out of the edge for each tool; a click on it slides the tool's panel in over the pages
// (not pushing them), a second click (or Esc inside it) slides it out. The handles never move: the panel slides in under
// them, its tool kept clear of their strip, so opening and closing are always at the same place. The panel's inner edge is dragged to change its
// width (`ui.drawer.width`). In the header's edit mode (the pencil) the handles are grabbed and dropped at either edge:
// the drawer snaps to the nearer one (`ui.drawer.side`, right by default).
// Tools for now: Notes (the Notes tab's page, narrow, opening on the last note). A tool is mounted on its first opening
// and kept, like a page: PageContext says it is on screen only while its panel is open.
import { lazy, Suspense, useEffect, useRef, useState, type ComponentType, type ReactNode } from 'react'
import { t } from '../core/i18n'
import { useSetting } from '../core/settings'
import { PageContext } from '../core/page'
import { useEditing } from './editmode'

const dt = (s: string, ...a: unknown[]) => t('drawer', s, ...a)
type Side = 'left' | 'right'

interface Tool { id: string; label: () => string; icon: ReactNode; Comp: ComponentType<{ drawer?: boolean }> }
const TOOLS: Tool[] = [
  {
    id: 'notes', label: () => dt('NOTES'),
    icon: <svg width="14" height="14" viewBox="0 0 14 14" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" strokeLinejoin="round">
      <path d="M3 1.5h5.5L11 4v8.5H3z" /><path d="M8.5 1.5V4H11" /><path d="M5 7h4M5 9.5h3" />
    </svg>,
    Comp: lazy(() => import('../pages/notes/notes/NotesPage')),
  },
]

/** Slides a tool in, even with the drawer turned off in Options (until it is closed): the screen capture shows the
 *  note it added a picture to (shell/capture.ts). `fresh`: the tool is built again, to open on that note. */
export function showDrawerTool(id: string, fresh = false) { showTool?.(id, fresh) }
let showTool: ((id: string, fresh: boolean) => void) | null = null

const MIN_W = 320
const maxW = () => Math.max(MIN_W, Math.min(900, window.innerWidth - 80))
/** The handles' strip at the window's edge: the panel's tool keeps clear of it (shell.css .dw-drawer-tool). */
const STRIP = 26
/** A narrow window (a phone): the panel takes the whole width, its tool all of it but the handles' strip. */
const narrowNow = () => window.innerWidth < 560

export function SideDrawer() {
  const [on] = useSetting<boolean>('ui.drawer', false)
  const [side, setSide] = useSetting<Side>('ui.drawer.side', 'right')
  const [savedW, setSavedW] = useSetting<number>('ui.drawer.width', 400)
  const [editing] = useEditing()
  const [open, setOpen] = useState('')                 // the tool shown, '' when closed
  const [made, setMade] = useState<string[]>([])       // the tools opened once (kept mounted)
  const [dragX, setDragX] = useState<number | null>(null)
  const [liveW, setLiveW] = useState<number | null>(null)
  const [narrow, setNarrow] = useState(narrowNow)
  const [forced, setForced] = useState(false)        // shown by showDrawerTool while the drawer is off
  const [gen, setGen] = useState(0)                  // showDrawerTool(…, fresh): the tools built again
  const panel = useRef<HTMLDivElement>(null)
  useEffect(() => {
    const f = (id: string, fresh: boolean) => {
      setForced(true)
      if (fresh) setGen((g) => g + 1)
      setMade((m) => (m.includes(id) ? m : [...m, id]))
      setOpen(id)
    }
    showTool = f
    return () => { if (showTool === f) showTool = null }
  }, [])
  useEffect(() => { if (!open) setForced(false) }, [open])
  useEffect(() => {
    const r = () => setNarrow(narrowNow())
    window.addEventListener('resize', r)
    return () => window.removeEventListener('resize', r)
  }, [])
  useEffect(() => { if (!on && !forced) setOpen('') }, [on])
  if (!on && !forced) return null

  // the tool's width plus the handles' strip, which the open panel slides under
  const width = narrow ? window.innerWidth : Math.max(MIN_W, Math.min(maxW(), liveW ?? savedW)) + STRIP
  const toggle = (id: string) => {
    setMade((m) => (m.includes(id) ? m : [...m, id]))
    setOpen((o) => (o === id ? '' : id))
  }

  // a handle: a click opens or closes its tool; in edit mode a drag carries the drawer to the other edge
  const handleDown = (id: string) => (e: React.PointerEvent<HTMLButtonElement>) => {
    if (e.pointerType === 'mouse' && e.button !== 0) return
    const el = e.currentTarget
    const x0 = e.clientX, y0 = e.clientY
    let moved = false
    if (editing) {
      e.preventDefault()
      try { el.setPointerCapture(e.pointerId) } catch { /* gone */ }
    }
    const mv = (ev: PointerEvent) => {
      if (!editing) return
      if (!moved && Math.hypot(ev.clientX - x0, ev.clientY - y0) < 6) return
      if (!moved) setOpen('')
      moved = true
      setDragX(ev.clientX)
    }
    const done = (ev: PointerEvent) => {
      el.removeEventListener('pointermove', mv)
      el.removeEventListener('pointerup', done)
      el.removeEventListener('pointercancel', done)
      setDragX(null)
      if (moved) { if (ev.type === 'pointerup') setSide(ev.clientX < window.innerWidth / 2 ? 'left' : 'right') }
      else if (ev.type === 'pointerup') toggle(id)
    }
    el.addEventListener('pointermove', mv)
    el.addEventListener('pointerup', done)
    el.addEventListener('pointercancel', done)
  }

  // the panel's inner edge: its width
  const resizeDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (narrow) return
    e.preventDefault()
    const el = e.currentTarget
    try { el.setPointerCapture(e.pointerId) } catch { /* gone */ }
    const x0 = e.clientX, w0 = width - STRIP
    let w = w0
    const mv = (ev: PointerEvent) => { w = Math.round(Math.max(MIN_W, Math.min(maxW(), w0 + (side === 'right' ? x0 - ev.clientX : ev.clientX - x0)))); setLiveW(w) }
    const done = () => {
      el.removeEventListener('pointermove', mv)
      el.removeEventListener('pointerup', done)
      el.removeEventListener('pointercancel', done)
      setLiveW(null)
      if (w !== w0) setSavedW(w)
    }
    el.addEventListener('pointermove', mv)
    el.addEventListener('pointerup', done)
    el.addEventListener('pointercancel', done)
  }

  const dragging = dragX !== null
  const near: Side | null = dragging ? (dragX! < window.innerWidth / 2 ? 'left' : 'right') : null
  const handles = (
    <div className={`dw-drawer-handles ${side}${editing ? ' editing' : ''}${dragging ? ' dragging' : ''}`}>
      {TOOLS.map((tl) => (
        <button key={tl.id} className={`dw-drawer-handle${open === tl.id ? ' on' : ''}`} onPointerDown={handleDown(tl.id)}
          title={editing ? dt('Drag to the left or right edge') : open === tl.id ? dt('Close %1', tl.label()) : tl.label()}>
          {editing ? <span className="grip">⋮⋮</span> : null}
          {tl.icon}
          <span className="lb">{tl.label()}</span>
        </button>
      ))}
    </div>
  )
  return (
    <>
      <div className={`dw-drawer ${side}${open ? ' open' : ''}${editing ? ' editing' : ''}${dragging ? ' dragging' : ''}`}
        style={{ width, ['--dw-drawer-w' as string]: `${width}px` }}
        onKeyDown={(e) => { if (e.key === 'Escape' && open && !e.defaultPrevented) { e.stopPropagation(); setOpen('') } }}>
        <div ref={panel} className="dw-drawer-panel" aria-hidden={!open}>
          {made.map((id) => {
            const tl = TOOLS.find((x) => x.id === id)
            if (!tl) return null
            const shown = open === id
            return (
              <div key={`${id}-${gen}`} className="dw-drawer-tool" data-tool={id} hidden={!shown}>
                <PageContext.Provider value={{ id: `drawer/${id}`, active: shown, focused: shown }}>
                  <Suspense fallback={null}><tl.Comp drawer /></Suspense>
                </PageContext.Provider>
              </div>
            )
          })}
          {narrow ? null : <div className="dw-drawer-resize" onPointerDown={resizeDown} title={dt('Drag to change the width')} />}
        </div>
      </div>
      {handles}
      {dragging ? (
        <>
          <div className={`dw-drawer-magnet left${near === 'left' ? ' near' : ''}`} />
          <div className={`dw-drawer-magnet right${near === 'right' ? ' near' : ''}`} />
          {/* the handles follow the pointer (the real ones stay in place, hidden: they hold the pointer) */}
          <div className={`dw-drawer-ghost ${near}`} style={{ left: dragX! }}>
            {TOOLS.map((tl) => <span key={tl.id} className="dw-drawer-handle"><span className="grip">⋮⋮</span>{tl.icon}<span className="lb">{tl.label()}</span></span>)}
          </div>
        </>
      ) : null}
    </>
  )
}
