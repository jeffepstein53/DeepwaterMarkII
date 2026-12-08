// A custom tab's sub-tab (shell/customtabs.ts; each sub-tab is a page of its own): the user's widgets (ui/widgets/registry) on a grid of GRID_COLS columns
// and GRID_ROW px rows. In the header's edit mode (the pencil) a tab hangs from the page's top edge right under the
// pencil: it opens the widget panel, a window floating over the grid (moved by its title row; the grid keeps its
// width). In that mode a widget moves by dragging it, resizes by its corner and leaves by its ✕; every change snaps to
// the grid. Dropped on another widget, a widget docks to its nearest edge: left or right, one more column in its row;
// top or bottom, a new row above or under it; elsewhere the empty spaces adjust by themselves (layout.ts). The
// layout it would leave is shown live while dragging. The panel lists the widgets by category (a sidebar: all, or one
// category; a row of chips on a phone), with a search:
// drag one onto the grid (the panel fades meanwhile), click one for a small preview beside the panel (dragged from
// there too, or added by its button). Phones (width < 700): one column, the widgets one under another; the panel
// fills the page and a click adds the widget. The keymap's "widgets" action (⌘W) opens or closes the panel of the
// focused custom page, in the edit mode.
import { Component, Suspense, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { t } from '../core/i18n'
import { usePage } from '../core/page'
import { useSetting } from '../core/settings'
import { TABS, tabLabel } from '../shell/nav'
import { CUSTOM_KEY, customBoard, setWidgets, newUid, type Placed } from '../shell/customtabs'
import { clampTo, drop, freeSpot, place, remove as removeAt, resize } from './layout'
import { useEditing } from '../shell/editmode'
import { handle } from '../shell/keymap'
import { GRID_COLS, GRID_ROW, WidgetContext, widgetComponent, widgetDef, widgetDefs, widgetCategories, type WidgetDef } from './registry'
import './widgets.css'

const PAD = 8, GAP = 6, PANEL_W = 470, SIDE_W = 158, PANEL_H = 680, PHONE = 700, HANDLE_W = 52, HANDLE_H = 16, PEEK_W = 380, PEEK_H = 300
// where the panel was last left (its top-left in the page), for the next time it opens
let panelAt: { x: number; y: number } | null = null
// the category the panel shows ('' all), for the next time it opens
let panelCat = ''

class Boundary extends Component<{ children: ReactNode }, { error: string | null }> {
  state = { error: null as string | null }
  static getDerivedStateFromError(e: unknown) { return { error: String((e as Error)?.message ?? e) } }
  render() { return this.state.error ? <div className="dw-wg-error">{this.state.error}</div> : this.props.children }
}

export default function CustomPage() {
  const { id: pageId, active, focused } = usePage()
  const [tabId, subId] = pageId.split('/')
  const [raw] = useSetting<unknown>(CUSTOM_KEY, null)
  const tab = useMemo(() => customBoard(tabId, subId), [raw, tabId, subId])
  const items = tab?.widgets ?? []
  const [editing, setEditing] = useEditing()
  const [panel, setPanel] = useState(false)
  useEffect(() => { if (!editing) setPanel(false) }, [editing])
  // an empty tab or sub-tab just made: the panel opens with the edit mode
  useEffect(() => { if (active && tab && !tab.widgets.length) { setEditing(true); setPanel(true) } }, [active, tabId, subId])
  // ⌘W (keymap): the panel of the focused custom page, opened with the edit mode, or closed
  useEffect(() => {
    if (!focused || !tab) return
    return handle('widgets', () => {
      if (editing && panel) setPanel(false)
      else { setEditing(true); setPanel(true) }
    })
  }, [focused, !!tab, editing, panel])
  const box = useRef<HTMLDivElement>(null)     // the grid's scroller
  const outer = useRef<HTMLDivElement>(null)   // the page (its width: W)
  const [size, setSize] = useState({ w: 0, h: 0 })
  useEffect(() => {
    const el = outer.current
    if (!el) return
    const ro = new ResizeObserver(() => setSize({ w: el.clientWidth, h: el.clientHeight }))
    ro.observe(el)
    setSize({ w: el.clientWidth, h: el.clientHeight })
    return () => ro.disconnect()
  }, [])
  const W = size.w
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
  const gridW = W
  const col = (gridW - 2 * PAD + GAP) / GRID_COLS
  // while a widget is moved or resized, or dragged in from the panel ('__ghost'): the layout it would leave, shown live
  const [preview, setPreview] = useState<Placed[] | null>(null)
  const [moving, setMoving] = useState<string | null>(null)
  const save = (next: Placed[]) => { if (tab) setWidgets(tabId, subId, next) }
  const shown = preview ?? items
  const ghostAt = shown.find((p) => p.uid === '__ghost') ?? null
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
    const x0 = e.clientX, y0 = e.clientY
    let last: Placed[] | null = null, key = ''
    const move = (ev: PointerEvent) => {
      const dx = Math.round((ev.clientX - x0) / col), dy = Math.round((ev.clientY - y0) / GRID_ROW)
      if (!last && !dx && !dy) return
      // moved: docked to the widget under the pointer, else its top-left cell follows the pointer; resized: its corner
      const at = cellsAt(ev.clientX, ev.clientY)
      const next = mode === 'move'
        ? drop(items, p, at?.px ?? -1, at?.py ?? -1, { x: p.x + dx, y: p.y + dy }).layout
        : resize(items, p, clampTo({ ...p, w: p.w + dx, h: p.h + dy }))
      const k = JSON.stringify(next)
      if (k !== key) { key = k; last = next; setPreview(next) }
    }
    const up = () => {
      window.removeEventListener('pointermove', move); window.removeEventListener('pointerup', up)
      setPreview(null); setMoving(null)
      if (last) save(last)
    }
    window.addEventListener('pointermove', move); window.addEventListener('pointerup', up)
    setMoving(p.uid)
  }
  const remove = (uid: string) => save(removeAt(items, uid))
  /** The panel's button (or a click on a phone): the widget in the first free place. */
  const add = (type: string) => {
    const d = widgetDef(type)
    if (!d) return
    const spot = freeSpot(items, Math.min(GRID_COLS, d.size.w), d.size.h)
    const uid = newUid()
    const next = place(items, { uid, type, x: spot.x, y: spot.y, w: d.size.w, h: d.size.h })
    save(next)
    const p = next.find((it) => it.uid === uid)
    if (p) requestAnimationFrame(() => box.current?.scrollTo({ top: Math.max(0, PAD + p.y * GRID_ROW - 40), behavior: 'smooth' }))
  }
  // the pointer on the grid, in cells (fractional); null outside it
  const cellsAt = (cx: number, cy: number): { px: number; py: number } | null => {
    const el = box.current
    if (!el || phone) return null
    const b = el.getBoundingClientRect()
    if (cx < b.left || cx > b.right || cy < b.top || cy > b.bottom) return null
    return { px: (cx - b.left - PAD) / col, py: (cy - b.top + el.scrollTop - PAD) / GRID_ROW }
  }
  const [carried, setCarried] = useState<{ d: WidgetDef; x: number; y: number } | null>(null)
  // the widget previewed beside the panel, and where (its item's top, in the panel)
  const [peek, setPeek] = useState<{ id: string; top: number } | null>(null)
  useEffect(() => { if (!panel) setPeek(null) }, [panel])
  /** A press on a widget of the panel (or its preview): a drag carries it to the grid, a click calls `click`. */
  const carry = (e: React.PointerEvent, d: WidgetDef, click: () => void) => {
    if (e.button !== 0) return
    const x0 = e.clientX, y0 = e.clientY
    let moved = false, last: Placed[] | null = null, key = ''
    const move = (ev: PointerEvent) => {
      if (!moved && Math.hypot(ev.clientX - x0, ev.clientY - y0) < 5) return
      moved = true
      setCarried({ d, x: ev.clientX, y: ev.clientY })
      // docked to the widget under the pointer, else its top-left cell at the pointer
      const at = cellsAt(ev.clientX, ev.clientY)
      const g = { uid: '__ghost', type: d.id, x: 0, y: 0, w: d.size.w, h: d.size.h }
      const next = at ? drop(items, g, at.px, at.py, { x: Math.floor(at.px), y: Math.floor(at.py) }).layout : null
      const k = JSON.stringify(next)
      if (k !== key) { key = k; last = next; setPreview(next) }
    }
    const up = () => {
      window.removeEventListener('pointermove', move); window.removeEventListener('pointerup', up)
      setCarried(null); setPreview(null)
      if (!moved) click()
      else if (last) { const uid = newUid(); save(last.map((p) => (p.uid === '__ghost' ? { ...p, uid } : p))) }
    }
    window.addEventListener('pointermove', move); window.addEventListener('pointerup', up)
  }

  if (!tab) return <div className="dw-placeholder">{t('widgets', 'This tab no longer exists.')}</div>
  return (
    <div ref={outer} className="dw-board">
      {/* in the edit mode the grid starts under the panel's tab: it covers no widget */}
      <div ref={box} className={`dw-board-grid${editing ? ' editing' : ''}`} style={{ right: 0, top: handleOn ? HANDLE_H : 0 }}>
        <div style={{ position: 'relative', height: Math.max(height, 1) }}>
          {editing && !phone ? <div className="dw-board-cells" style={{ backgroundSize: `${col}px ${GRID_ROW}px`, left: PAD, top: PAD, right: PAD - GAP, height: Math.max(height, box.current?.clientHeight ?? 0) }} /> : null}
          {ghostAt && !phone ? <div className="dw-wg-ghost" style={px(ghostAt)} /> : null}
          {shown.filter((p) => p.uid !== '__ghost').map((p) => {
            const d = widgetDef(p.type)
            const C = widgetComponent(p.type)
            const r = rectOf(p)
            const w = Math.max(0, Math.floor(r.width)), h = Math.max(0, Math.floor(r.height))
            return (
              <div key={p.uid} className={`dw-wg${moving === p.uid ? ' moving' : ''}`} style={r}>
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
        {!items.length && !ghostAt ? (
          <div className="dw-board-empty">
            <div>{t('widgets', 'This tab is empty.')}</div>
            <div className="sub">{t('widgets', 'Open the widget panel and drag widgets onto the grid; click one to preview it.')}</div>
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
        <WidgetPanel phone={phone} page={size} col={col} faded={!!carried || !!moving} peek={peek} setPeek={setPeek}
          onClose={() => setPanel(false)} onPress={carry} onAdd={(id) => add(id)} />
      ) : null}
      {carried ? <div className="dw-wg-carried" style={{ left: carried.x + 12, top: carried.y + 8 }}>{t('widgets', carried.d.title)}</div> : null}
    </div>
  )
}

/** The widget panel: every widget by category (a sidebar: all of them or one category), a search over names and
 *  descriptions. A window over
 *  the grid, moved by its title row; on a phone it fills the page. */
function WidgetPanel({ phone, page, col, faded, peek, setPeek, onClose, onPress, onAdd }: {
  phone: boolean; page: { w: number; h: number }; col: number; faded: boolean
  peek: { id: string; top: number } | null; setPeek: (p: { id: string; top: number } | null) => void
  onClose: () => void; onPress: (e: React.PointerEvent, d: WidgetDef, click: () => void) => void; onAdd: (id: string) => void
}) {
  const [q, setQ] = useState('')
  const all = widgetDefs()
  const needle = q.trim().toLowerCase()
  const match = (d: WidgetDef) => !needle || [t('widgets', d.title), t('widgets', d.description), d.title].some((s) => s.toLowerCase().includes(needle))
  // the widgets' own categories (Bias…) first, then the header's tabs in their order; those with widgets, each with the
  // ones the search keeps
  const cats = [
    ...widgetCategories().map((c) => ({ id: c.id, label: t('widgets', c.label) })),
    ...TABS.filter((tb) => !tb.custom).map((tb) => ({ id: tb.id, label: tabLabel(tb) })),
  ].map((c) => ({ ...c, all: all.filter((d) => d.category === c.id) })).filter((c) => c.all.length)
    .map((c) => ({ ...c, list: c.all.filter(match) }))
  const [cat, setCatState] = useState(() => (cats.some((c) => c.id === panelCat) ? panelCat : ''))
  const listRef = useRef<HTMLDivElement>(null)
  const setCat = (id: string) => { panelCat = id; setCatState(id); setPeek(null); listRef.current?.scrollTo({ top: 0 }) }
  const sections = cats.filter((c) => (!cat || c.id === cat) && c.list.length)
  const total = cats.reduce((n, c) => n + c.list.length, 0)
  // its place: where it was left, else the page's top right corner; always within the page
  const [at, setAt] = useState(() => panelAt ?? { x: page.w - PANEL_W - 12, y: 12 })
  const x = Math.max(0, Math.min(page.w - PANEL_W, at.x)), y = Math.max(0, Math.min(page.h - 120, at.y))
  const h = Math.min(PANEL_H, page.h - y - 12)
  const drag = (e: React.PointerEvent) => {
    if (phone || e.button !== 0 || (e.target as HTMLElement).closest('button')) return
    e.preventDefault()
    const x0 = e.clientX - x, y0 = e.clientY - y
    const move = (ev: PointerEvent) => { const p = { x: ev.clientX - x0, y: ev.clientY - y0 }; panelAt = p; setAt(p) }
    const up = () => { window.removeEventListener('pointermove', move); window.removeEventListener('pointerup', up) }
    window.addEventListener('pointermove', move); window.addEventListener('pointerup', up)
  }
  const self = useRef<HTMLDivElement>(null)
  const peekDef = peek ? widgetDef(peek.id) : undefined
  const toggle = (d: WidgetDef, el: HTMLElement) => {
    if (phone) { onAdd(d.id); return }
    const top = el.getBoundingClientRect().top - (self.current?.getBoundingClientRect().top ?? 0)
    setPeek(peek?.id === d.id ? null : { id: d.id, top })
  }
  return (
    <div ref={self} className={`dw-board-panel${phone ? ' phone' : ''}${faded ? ' faded' : ''}`}
      style={phone ? undefined : { left: x, top: y, width: PANEL_W, height: h }}>
      <i className="br tl" /><i className="br tr" /><i className="br bl" /><i className="br br2" />
      <div className="head" onPointerDown={drag} style={phone ? undefined : { cursor: 'move' }}>
        <span className="dw-micro">{t('widgets', 'WIDGETS')}</span>
        <button className="close" title={t('widgets', 'Close the panel')} onClick={onClose}><XMark /></button>
      </div>
      <div className="body">
      <nav className="side" style={phone ? undefined : { width: SIDE_W }}>
        {[{ id: '', label: t('widgets', 'All'), n: total }, ...cats.map((c) => ({ id: c.id, label: c.label, n: c.list.length }))].map((c) => (
          <button key={c.id || '*'} className={`${cat === c.id ? 'on' : ''}${c.n ? '' : ' none'}`} onClick={() => setCat(c.id)} title={c.label}>
            <span className="l">{c.label}</span><span className="n">{c.n}</span>
          </button>
        ))}
      </nav>
      <div className="main">
      <input className="search" placeholder={t('widgets', 'Search widgets')} value={q} onChange={(e) => setQ(e.target.value)}
        onKeyDown={(e) => { if (e.key === 'Escape') { e.stopPropagation(); if (peek) setPeek(null); else if (q) setQ(''); else onClose() } }} />
      <div ref={listRef} className="list" onScroll={() => { if (peek) setPeek(null) }}>
        {sections.map(({ id, label, list }) => (
          <div key={id} className="section">
            {cat ? null : <div className="cat">{label.toUpperCase()}</div>}
            {list.map((d) => (
              <div key={d.id} className={`item${peek?.id === d.id ? ' on' : ''}`} title={phone ? undefined : t('widgets', 'Drag onto the grid, or click to preview')}
                onPointerDown={(e) => { const el = e.currentTarget; onPress(e, d, () => toggle(d, el)) }}>
                <div className="name">{t('widgets', d.title)}</div>
                <div className="desc">{t('widgets', d.description)}</div>
              </div>
            ))}
          </div>
        ))}
        {!sections.length ? <div className="none">{t('widgets', 'No widget matches.')}</div> : null}
      </div>
      </div>
      </div>
      {peekDef && !phone ? (
        <Peek d={peekDef} col={col} top={peek!.top} panelY={y} pageH={page.h} left={x > PEEK_W + 24}
          onClose={() => setPeek(null)} onPress={onPress} onAdd={() => { onAdd(peekDef.id); setPeek(null) }} />
      ) : null}
    </div>
  )
}

const XMark = () => <svg width="10" height="10" viewBox="-5 -5 10 10" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round"><path d="M-3.2 -3.2L3.2 3.2M3.2 -3.2L-3.2 3.2" /></svg>

/** A widget's preview beside the panel (on its left, else its right): the widget itself, live, at its size on this
 *  grid and scaled down to fit. Dragged onto the grid like the panel's items, or added by its button. */
function Peek({ d, col, top, panelY, pageH, left, onClose, onPress, onAdd }: {
  d: WidgetDef; col: number; top: number; panelY: number; pageH: number; left: boolean
  onClose: () => void; onPress: (e: React.PointerEvent, d: WidgetDef, click: () => void) => void; onAdd: () => void
}) {
  const C = widgetComponent(d.id)
  const w0 = Math.max(200, Math.round(d.size.w * Math.max(col, 20) - GAP)), h0 = Math.max(120, d.size.h * GRID_ROW - GAP)
  const s = Math.min(1, PEEK_W / w0, PEEK_H / h0)
  const vw = Math.round(w0 * s), vh = Math.round(h0 * s)
  const H = vh + 84   // its title row and its foot
  // level with its item, within the page
  const y = Math.max(12 - panelY, Math.min(pageH - panelY - H - 12, top - 8))
  return (
    <div className="dw-wg-peek" style={{ top: y, width: Math.max(vw, 240) + 20, ...(left ? { right: 'calc(100% + 10px)' } : { left: 'calc(100% + 10px)' }) }}>
      <div className="head">
        <span className="name">{t('widgets', d.title)}</span>
        <button className="close" title={t('widgets', 'Close the preview')} onClick={onClose}><XMark /></button>
      </div>
      <div className="view" style={{ width: vw, height: vh }} title={t('widgets', 'Drag onto the grid')} onPointerDown={(e) => onPress(e, d, () => {})}>
        <div style={{ position: 'relative', width: w0, height: h0, transform: `scale(${s})`, transformOrigin: '0 0', pointerEvents: 'none' }}>
          <div className="dw-wg" style={{ left: 0, top: 0, width: w0, height: h0 }}>
            <WidgetContext.Provider value={{ uid: '__peek' }}>
              <Boundary>
                <Suspense fallback={null}>{C ? <C w={w0} h={h0} /> : null}</Suspense>
              </Boundary>
            </WidgetContext.Provider>
          </div>
        </div>
      </div>
      <div className="foot">
        <span className="hint">{t('widgets', 'Drag it onto the grid')}</span>
        <button className="dw-btn" onClick={onAdd}>{t('widgets', 'ADD')}</button>
      </div>
    </div>
  )
}
