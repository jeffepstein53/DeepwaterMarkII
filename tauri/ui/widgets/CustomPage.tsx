// A custom tab's sub-tab (shell/customtabs.ts; each sub-tab is a page of its own): the user's widgets (ui/widgets/registry) on a grid of GRID_COLS columns
// and GRID_ROW px rows. In the header's edit mode (the pencil) a tab hangs from the page's top edge right under the
// pencil: it opens the widget panel on the right. In that mode a widget moves by dragging it, resizes by its corner and leaves by its ✕; every move snaps to the grid, and the
// widgets it lands on are pushed down. The panel lists the widgets by tab, with a search: drag one onto the grid, or
// click it to put it in the first free place. Phones (width < 700): one column, the widgets one under another.
import { Component, Suspense, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { t } from '../core/i18n'
import { usePage } from '../core/page'
import { useSetting } from '../core/settings'
import { TABS, tabLabel } from '../shell/nav'
import { CUSTOM_KEY, customBoard, setWidgets, newUid, type Placed } from '../shell/customtabs'
import { useEditing } from '../shell/editmode'
import { GRID_COLS, GRID_ROW, WidgetContext, widgetComponent, widgetDef, widgetDefs, widgetCategories, type WidgetDef } from './registry'
import './widgets.css'

const PAD = 8, GAP = 6, PANEL_W = 300, PHONE = 700, HANDLE_W = 52, HANDLE_H = 16

class Boundary extends Component<{ children: ReactNode }, { error: string | null }> {
  state = { error: null as string | null }
  static getDerivedStateFromError(e: unknown) { return { error: String((e as Error)?.message ?? e) } }
  render() { return this.state.error ? <div className="dw-wg-error">{this.state.error}</div> : this.props.children }
}

const overlap = (a: Placed, b: Placed) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
/** The layout after `moved` took its place: the widgets it lands on go down, under what is above them. */
function settle(items: Placed[], moved?: string): Placed[] {
  const order = [...items].sort((a, b) => (a.uid === moved ? -1 : b.uid === moved ? 1 : a.y - b.y || a.x - b.x))
  const out: Placed[] = []
  for (const it of order) {
    let p = it, hit: Placed | undefined
    while ((hit = out.find((o) => overlap(p, o)))) p = { ...p, y: hit.y + hit.h }
    out.push(p)
  }
  return out
}
/** The first place (top to bottom, left to right) where a w × h widget fits. */
function freeSpot(items: Placed[], w: number, h: number): { x: number; y: number } {
  const bottom = items.reduce((m, it) => Math.max(m, it.y + it.h), 0)
  for (let y = 0; y <= bottom; y++) for (let x = 0; x + w <= GRID_COLS; x++) {
    const p = { uid: '', type: '', x, y, w, h }
    if (!items.some((o) => overlap(p, o))) return { x, y }
  }
  return { x: 0, y: bottom }
}
function clampTo(d: WidgetDef | undefined, p: Placed): Placed {
  const minW = d?.min.w ?? 2, minH = d?.min.h ?? 2
  const w = Math.max(minW, Math.min(GRID_COLS, p.w)), h = Math.max(minH, Math.min(200, p.h))
  return { ...p, w, h, x: Math.max(0, Math.min(GRID_COLS - w, p.x)), y: Math.max(0, p.y) }
}

export default function CustomPage() {
  const { id: pageId, active } = usePage()
  const [tabId, subId] = pageId.split('/')
  const [raw] = useSetting<unknown>(CUSTOM_KEY, null)
  const tab = useMemo(() => customBoard(tabId, subId), [raw, tabId, subId])
  const items = tab?.widgets ?? []
  const [editing, setEditing] = useEditing()
  const [panel, setPanel] = useState(false)
  useEffect(() => { if (!editing) setPanel(false) }, [editing])
  // an empty tab or sub-tab just made: the panel opens with the edit mode
  useEffect(() => { if (active && tab && !tab.widgets.length) { setEditing(true); setPanel(true) } }, [active, tabId, subId])
  const box = useRef<HTMLDivElement>(null)     // the grid's scroller
  const outer = useRef<HTMLDivElement>(null)   // the page (its width: W)
  const [W, setW] = useState(0)
  useEffect(() => {
    const el = outer.current
    if (!el) return
    const ro = new ResizeObserver(() => setW(el.clientWidth))
    ro.observe(el)
    setW(el.clientWidth)
    return () => ro.disconnect()
  }, [])
  const phone = W > 0 && W < PHONE
  // the panel's tab, under the header's pencil (its centre, in the page); at the right edge when the pencil is not over
  // this page (the other half of a split view; the ☰ menu, where the edit mode lives)
  const [handleX, setHandleX] = useState<number | null>(null)
  useEffect(() => {
    if (!editing) return
    const place = () => {
      const pen = document.querySelector('.dw-edit')?.getBoundingClientRect()
      const page = outer.current?.getBoundingClientRect()
      const x = pen && page && pen.width ? pen.left + pen.width / 2 - page.left : null
      setHandleX(x != null && page && x >= HANDLE_W / 2 && x <= page.width - HANDLE_W / 2 ? x : null)
    }
    place()
    window.addEventListener('resize', place)
    return () => window.removeEventListener('resize', place)
  }, [editing, W])
  const handleOn = editing && !panel
  const gridW = Math.max(0, W - (editing && panel && !phone ? PANEL_W : 0))
  const col = (gridW - 2 * PAD + GAP) / GRID_COLS
  // a widget being moved or resized (its place follows the pointer, snapped) and one dragged in from the panel
  const [live, setLive] = useState<Placed | null>(null)
  const [ghost, setGhost] = useState<Placed | null>(null)
  const save = (next: Placed[]) => { if (tab) setWidgets(tabId, subId, next) }
  const shown = live ? settle(items.map((it) => (it.uid === live.uid ? live : it)), live.uid) : ghost ? settle([...items, ghost], ghost.uid) : items
  const px = (p: Placed) => ({ left: PAD + p.x * col, top: PAD + p.y * GRID_ROW, width: p.w * col - GAP, height: p.h * GRID_ROW - GAP })
  // phones: one column in the grid's order
  const stacked = useMemo(() => {
    let y = PAD
    return [...shown].sort((a, b) => a.y - b.y || a.x - b.x).map((p) => {
      const r = { left: PAD, top: y, width: Math.max(0, gridW - 2 * PAD), height: p.h * GRID_ROW - GAP }
      y += p.h * GRID_ROW
      return [p.uid, r] as const
    })
  }, [shown, gridW])
  const rectOf = (p: Placed) => (phone ? stacked.find((s) => s[0] === p.uid)?.[1] ?? px(p) : px(p))
  const height = phone ? (stacked.length ? stacked[stacked.length - 1][1].top + stacked[stacked.length - 1][1].height + PAD : 0)
    : PAD + shown.reduce((m, p) => Math.max(m, p.y + p.h), 0) * GRID_ROW + PAD + (editing ? 6 * GRID_ROW : 0)

  const grab = (e: React.PointerEvent, p: Placed, mode: 'move' | 'size') => {
    if (phone || e.button !== 0) return
    e.preventDefault(); e.stopPropagation()
    const x0 = e.clientX, y0 = e.clientY, d = widgetDef(p.type)
    let cur = p
    const move = (ev: PointerEvent) => {
      const dx = Math.round((ev.clientX - x0) / col), dy = Math.round((ev.clientY - y0) / GRID_ROW)
      const next = clampTo(d, mode === 'move' ? { ...p, x: p.x + dx, y: p.y + dy } : { ...p, w: p.w + dx, h: p.h + dy })
      if (next.x !== cur.x || next.y !== cur.y || next.w !== cur.w || next.h !== cur.h) { cur = next; setLive(next) }
    }
    const up = () => {
      window.removeEventListener('pointermove', move); window.removeEventListener('pointerup', up)
      setLive(null)
      if (cur !== p) save(settle(items.map((it) => (it.uid === p.uid ? cur : it)), p.uid))
    }
    window.addEventListener('pointermove', move); window.addEventListener('pointerup', up)
    setLive(p)
  }
  const remove = (uid: string) => save(items.filter((it) => it.uid !== uid))
  const add = (type: string, at?: { x: number; y: number }) => {
    const d = widgetDef(type)
    if (!d) return
    const spot = at ?? freeSpot(items, Math.min(GRID_COLS, d.size.w), d.size.h)
    const p = clampTo(d, { uid: newUid(), type, x: spot.x, y: spot.y, w: d.size.w, h: d.size.h })
    save(settle([...items, p], p.uid))
    if (!at) requestAnimationFrame(() => box.current?.scrollTo({ top: Math.max(0, PAD + p.y * GRID_ROW - 40), behavior: 'smooth' }))
  }
  // a widget dragged in from the panel (pointer events: the webview's own drag and drop is the system's file drop):
  // its place under the pointer, snapped (its top-left cell at the pointer); null outside the grid
  const cellAt = (cx: number, cy: number, d: WidgetDef): Placed | null => {
    const el = box.current
    if (!el || phone) return null
    const b = el.getBoundingClientRect()
    if (cx < b.left || cx > b.right || cy < b.top || cy > b.bottom) return null
    const x = Math.floor((cx - b.left - PAD) / col), y = Math.floor((cy - b.top + el.scrollTop - PAD) / GRID_ROW)
    return clampTo(d, { uid: '__ghost', type: d.id, x, y, w: d.size.w, h: d.size.h })
  }
  const [carried, setCarried] = useState<{ d: WidgetDef; x: number; y: number } | null>(null)
  const carry = (e: React.PointerEvent, d: WidgetDef) => {
    if (e.button !== 0) return
    const x0 = e.clientX, y0 = e.clientY
    let moved = false, g: Placed | null = null
    const move = (ev: PointerEvent) => {
      if (!moved && Math.hypot(ev.clientX - x0, ev.clientY - y0) < 5) return
      moved = true
      setCarried({ d, x: ev.clientX, y: ev.clientY })
      const next = cellAt(ev.clientX, ev.clientY, d)
      if (next?.x !== g?.x || next?.y !== g?.y) { g = next; setGhost(next) }
    }
    const up = () => {
      window.removeEventListener('pointermove', move); window.removeEventListener('pointerup', up)
      setCarried(null); setGhost(null)
      if (!moved) add(d.id)
      else if (g) add(d.id, { x: g.x, y: g.y })
    }
    window.addEventListener('pointermove', move); window.addEventListener('pointerup', up)
  }

  if (!tab) return <div className="dw-placeholder">{t('widgets', 'This tab no longer exists.')}</div>
  return (
    <div ref={outer} className="dw-board">
      {/* in the edit mode the grid starts under the panel's tab: it covers no widget */}
      <div ref={box} className={`dw-board-grid${editing ? ' editing' : ''}`} style={{ right: editing && panel && !phone ? PANEL_W : 0, top: handleOn ? HANDLE_H : 0 }}>
        <div style={{ position: 'relative', height: Math.max(height, 1) }}>
          {editing && !phone ? <div className="dw-board-cells" style={{ backgroundSize: `${col}px ${GRID_ROW}px`, left: PAD, top: PAD, right: PAD - GAP, height: Math.max(height, box.current?.clientHeight ?? 0) }} /> : null}
          {ghost && !phone ? <div className="dw-wg-ghost" style={px(ghost)} /> : null}
          {shown.filter((p) => p.uid !== '__ghost').map((p) => {
            const d = widgetDef(p.type)
            const C = widgetComponent(p.type)
            const r = rectOf(p)
            const w = Math.max(0, Math.floor(r.width)), h = Math.max(0, Math.floor(r.height))
            return (
              <div key={p.uid} className={`dw-wg${live?.uid === p.uid ? ' moving' : ''}`} style={r}>
                <WidgetContext.Provider value={{ uid: p.uid }}>
                  <Boundary>
                    <Suspense fallback={null}>{C && w > 0 && h > 0 ? <C w={w} h={h} /> : !C ? <div className="dw-wg-error">{t('widgets', 'Unknown widget: %1', p.type)}</div> : null}</Suspense>
                  </Boundary>
                </WidgetContext.Provider>
                {editing ? (
                  <div className="dw-wg-edit" onPointerDown={(e) => grab(e, p, 'move')}>
                    <span className="dw-wg-name">{d ? t('widgets', d.title) : p.type}</span>
                    <button className="dw-wg-x" title={t('widgets', 'Remove this widget')} onPointerDown={(e) => e.stopPropagation()} onClick={() => remove(p.uid)}>
                      <svg width="10" height="10" viewBox="-5 -5 10 10" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round"><path d="M-3.2 -3.2L3.2 3.2M3.2 -3.2L-3.2 3.2" /></svg>
                    </button>
                    {!phone ? <span className="dw-wg-size" title={t('widgets', 'Drag to resize')} onPointerDown={(e) => grab(e, p, 'size')} /> : null}
                  </div>
                ) : null}
              </div>
            )
          })}
        </div>
        {!items.length && !ghost ? (
          <div className="dw-board-empty">
            <div>{t('widgets', 'This tab is empty.')}</div>
            <div className="sub">{t('widgets', 'Open the widget panel and drag widgets onto the grid, or click one to add it.')}</div>
            <button className="dw-btn" onClick={() => { setEditing(true); setPanel(true) }}>{t('widgets', 'ADD WIDGETS')}</button>
          </div>
        ) : null}
      </div>
      {handleOn ? (
        <button className="dw-board-handle" title={t('widgets', 'Widgets')} onClick={() => setPanel(true)}
          style={handleX != null ? { left: handleX - HANDLE_W / 2 } : { right: 12 }}>
          <svg width="14" height="10" viewBox="-7 -5 14 10" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round"><path d="M-5 -2.5L0 2.5L5 -2.5" /></svg>
        </button>
      ) : editing && panel ? (
        <WidgetPanel phone={phone} onClose={() => setPanel(false)} onPress={carry} />
      ) : null}
      {carried ? <div className="dw-wg-carried" style={{ left: carried.x + 12, top: carried.y + 8 }}>{t('widgets', carried.d.title)}</div> : null}
    </div>
  )
}

/** The widget panel: every widget by tab (the header's order), a search over names and descriptions. */
function WidgetPanel({ phone, onClose, onPress }: { phone: boolean; onClose: () => void; onPress: (e: React.PointerEvent, d: WidgetDef) => void }) {
  const [q, setQ] = useState('')
  const all = widgetDefs()
  const needle = q.trim().toLowerCase()
  const match = (d: WidgetDef) => !needle || [t('widgets', d.title), t('widgets', d.description), d.title].some((s) => s.toLowerCase().includes(needle))
  // the widgets' own categories (Bias) first, then the header's tabs in their order
  const sections = [
    ...widgetCategories().map((c) => ({ id: c.id, label: t('widgets', c.label) })),
    ...TABS.filter((tb) => !tb.custom).map((tb) => ({ id: tb.id, label: tabLabel(tb) })),
  ].map((c) => ({ ...c, list: all.filter((d) => d.category === c.id && match(d)) })).filter((s) => s.list.length)
  return (
    <div className={`dw-board-panel${phone ? ' phone' : ''}`} style={phone ? undefined : { width: PANEL_W }}>
      <div className="head">
        <span className="dw-micro">{t('widgets', 'WIDGETS')}</span>
        <button className="close" title={t('widgets', 'Close the panel')} onClick={onClose}>
          <svg width="10" height="14" viewBox="-5 -7 10 14" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round"><path d="M-2.5 -5L2.5 0L-2.5 5" /></svg>
        </button>
      </div>
      <input className="search" placeholder={t('widgets', 'Search widgets')} value={q} onChange={(e) => setQ(e.target.value)}
        onKeyDown={(e) => { if (e.key === 'Escape') { e.stopPropagation(); if (q) setQ(''); else onClose() } }} />
      <div className="list">
        {sections.map(({ id, label, list }) => (
          <div key={id} className="section">
            <div className="cat">{label.toUpperCase()}</div>
            {list.map((d) => (
              <div key={d.id} className="item" onPointerDown={(e) => onPress(e, d)} title={phone ? undefined : t('widgets', 'Drag onto the grid, or click to add')}>
                <div className="name">{t('widgets', d.title)}</div>
                <div className="desc">{t('widgets', d.description)}</div>
              </div>
            ))}
          </div>
        ))}
        {!sections.length ? <div className="none">{t('widgets', 'No widget matches.')}</div> : null}
      </div>
    </div>
  )
}
