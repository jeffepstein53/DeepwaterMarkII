// A custom tab's sub-tab (shell/customtabs.ts; each sub-tab is a page of its own): the user's widgets (ui/widgets/registry) on a grid of GRID_COLS columns
// and GRID_ROW px rows. In the header's edit mode (the pencil) a tab hangs from the page's top edge right under the
// pencil: it opens the widget panel, a window floating over the grid (moved by its title row; the grid keeps its
// width). In that mode a widget moves by dragging it, resizes by its corner and leaves by its ✕; every change snaps to
// the grid. Dropped on another widget, a widget docks to its nearest edge: left or right, beside it (in the free
// columns there, else one more column in its row); top or bottom, a new row above or under it; elsewhere the empty
// spaces adjust by themselves (layout.ts, which decides on the layout as it was when the drag began). The layout it
// would leave is shown live while dragging, and is what the drop saves. The panel lists the widgets by category (a sidebar: all, or one
// category; a row of chips on a phone), with a search:
// drag one onto the grid (the panel fades meanwhile), click one for a small preview beside the panel (dragged from
// there too, or added by its button). Phones (width < 700): one column, the widgets one under another; the panel
// fills the page and a click adds the widget. The keymap's "widgets" action (⌘W) opens or closes the panel of the
// focused custom page, in the edit mode.
// Constructors (ui/widgets/ctor): a widget dropped on a Deck goes into it (the Deck lights up meanwhile and the grid does
// not move: a Deck never docks a widget beside it — drop that one on the empty grid or another widget); a Market selector placed links itself to the widgets that show a market, and a widget placed links
// itself to the tab's only Market selector. A Deck takes part in its widgets' links (board.ts linksOf); its edit frame
// leaves its menu free (renamed, reordered, emptied there).
import { Suspense, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { t } from '../core/i18n'
import { InView, usePage } from '../core/page'
import { useSetting } from '../core/settings'
import { TABS, tabLabel } from '../shell/nav'
import { CUSTOM_KEY, DECK, customBoard, setWidgets, setLinks, newUid, type Placed } from '../shell/customtabs'
import { GROUP_COLORS, LINK_KINDS, linkChannel, linkGroups, linkPost, linkPull, type Link, type LinkKind } from './links'
import { clampTo, drop, freeSpot, place, remove as removeAt, resize } from './layout'
import { useEditing } from '../shell/editmode'
import { handle } from '../shell/keymap'
import { GRID_COLS, GRID_ROW, WidgetContext, widgetComponent, widgetDef, widgetDefs, widgetCategories, type WidgetDef } from './registry'
import { BoardContext, Boundary, deckRail, intoDeck, linksOf, sendSym } from './board'
import './widgets.css'

const PAD = 8, GAP = 6, PANEL_W = 470, SIDE_W = 158, PANEL_H = 680, PHONE = 700, HANDLE_W = 52, HANDLE_H = 16, PEEK_W = 380, PEEK_H = 300
// where the panel was last left (its top-left in the page), for the next time it opens
let panelAt: { x: number; y: number } | null = null
// the category the panel shows ('' all), for the next time it opens
let panelCat = ''

/** The strip over a linked widget (outside the edit mode): its groups' colours. */
function linkBar(g: Partial<Record<LinkKind, { color: number }>>): string {
  const cols = Object.values(g).map((x) => GROUP_COLORS[x!.color])
  if (cols.length === 1) return cols[0]
  return `linear-gradient(90deg, ${cols.map((c, i) => `${c} ${(i * 100) / cols.length}%, ${c} ${((i + 1) * 100) / cols.length}%`).join(', ')})`
}

/** The Market selector constructor's type (ui/widgets/ctor). */
const SELECTOR = 'ctor/market'

export default function CustomPage() {
  const { id: pageId, active, focused } = usePage()
  const [tabId, subId] = pageId.split('/')
  const [raw] = useSetting<unknown>(CUSTOM_KEY, null)
  const tab = useMemo(() => customBoard(tabId, subId), [raw, tabId, subId])
  const items = tab?.widgets ?? []
  // linked widgets (links.ts): each widget's groups, and their bus channels on this page
  const links = tab?.links ?? []
  const groups = useMemo(() => linkGroups(links), [tab])
  const channels = (uid: string): Partial<Record<LinkKind, string>> | undefined => {
    const g = groups.get(uid)
    if (!g) return undefined
    const out: Partial<Record<LinkKind, string>> = {}
    for (const k of Object.keys(g) as LinkKind[]) out[k] = linkChannel(pageId, g[k]!.key)
    return out
  }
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
  // the Deck a widget is being dragged into
  const [deckTarget, setDeckTarget] = useState<string | null>(null)
  /** The Deck under the pointer that can take a widget of `type` (not a constructor); `skip`: the widget being moved. */
  const deckAt = (cx: number, cy: number, type: string, skip?: string): string | null => {
    if (type.startsWith('ctor/')) return null
    for (const el of document.elementsFromPoint(cx, cy)) {
      const wg = (el as HTMLElement).closest<HTMLElement>('.dw-wg[data-uid]')
      if (!wg || wg.dataset.uid === skip) continue
      return items.find((p) => p.uid === wg.dataset.uid)?.type === DECK ? wg.dataset.uid! : null
    }
    return null
  }
  /** Links a widget just placed: a Market selector to the widgets that show what it sends (those in no group of that
   *  kind yet); another widget (or a Deck just filled) to the tab's only Market selector. */
  const autoLink = (layout: Placed[], uid: string) => {
    const added = layout.find((p) => p.uid === uid)
    if (!added) return
    const cur = customBoard(tabId, subId)?.links ?? []
    const g = linkGroups(cur)
    const extra: Link[] = []
    const kinds = (p: Placed) => linksOf(p) ?? {}
    const sels = layout.filter((p) => p.type === SELECTOR)
    if (added.type === SELECTOR) {
      for (const q of layout) {
        if (q.uid === uid || q.type === SELECTOR) continue
        for (const k of Object.keys(kinds(added)) as LinkKind[]) if (kinds(q)[k] === 'both' && !g.get(q.uid)?.[k]) extra.push({ kind: k, a: uid, b: q.uid })
      }
    } else if (sels.length === 1) {
      for (const k of Object.keys(kinds(added)) as LinkKind[]) if (kinds(added)[k] === 'both' && kinds(sels[0])[k] && !g.get(added.uid)?.[k]) extra.push({ kind: k, a: sels[0].uid, b: uid })
    }
    if (extra.length) setLinks(tabId, subId, [...cur, ...extra])
  }
  const saveNew = (next: Placed[], uid: string) => { save(next); autoLink(next, uid) }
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
    let last: Placed[] | null = null, key = '', into: string | null = null
    const move = (ev: PointerEvent) => {
      const dx = Math.round((ev.clientX - x0) / col), dy = Math.round((ev.clientY - y0) / GRID_ROW)
      if (!last && !dx && !dy) return
      // over a Deck: it goes in (the grid stays as it is meanwhile, the widget faded)
      into = mode === 'move' ? deckAt(ev.clientX, ev.clientY, p.type, p.uid) : null
      setDeckTarget(into)
      if (into) { key = ''; last = null; setPreview(null); return }
      // moved: docked to the widget under the pointer, else in the free space under the pointer, its top-left cell
      // following the pointer (off the grid: where the preview last showed it); resized: its corner
      const at = cellsAt(ev.clientX, ev.clientY)
      if (mode === 'move' && !at) return
      const next = mode === 'move'
        ? drop(items, p, at!.px, at!.py, { x: p.x + dx, y: p.y + dy }).layout
        : resize(items, p, clampTo({ ...p, w: p.w + dx, h: p.h + dy }))
      const k = JSON.stringify(next)
      if (k !== key) { key = k; last = next; setPreview(next) }
    }
    const up = () => {
      window.removeEventListener('pointermove', move); window.removeEventListener('pointerup', up)
      setPreview(null); setMoving(null); setDeckTarget(null)
      if (into) { const next = intoDeck(items, into, { uid: p.uid, type: p.type }); saveNew(next, into) }
      else if (last) save(last)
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
    saveNew(next, uid)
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
    let moved = false, last: Placed[] | null = null, key = '', into: string | null = null
    const move = (ev: PointerEvent) => {
      if (!moved && Math.hypot(ev.clientX - x0, ev.clientY - y0) < 5) return
      moved = true
      setCarried({ d, x: ev.clientX, y: ev.clientY })
      into = deckAt(ev.clientX, ev.clientY, d.id)
      setDeckTarget(into)
      if (into) { key = ''; last = null; setPreview(null); return }
      // docked to the widget under the pointer, else its top-left cell at the pointer
      const at = cellsAt(ev.clientX, ev.clientY)
      const g = { uid: '__ghost', type: d.id, x: 0, y: 0, w: d.size.w, h: d.size.h }
      const next = at ? drop(items, g, at.px, at.py, { x: Math.floor(at.px), y: Math.floor(at.py) }).layout : null
      const k = JSON.stringify(next)
      if (k !== key) { key = k; last = next; setPreview(next) }
    }
    const up = () => {
      window.removeEventListener('pointermove', move); window.removeEventListener('pointerup', up)
      setCarried(null); setPreview(null); setDeckTarget(null)
      if (!moved) click()
      else if (into) saveNew(intoDeck(items, into, { type: d.id }), into)
      else if (last) { const uid = newUid(); saveNew(last.map((p) => (p.uid === '__ghost' ? { ...p, uid } : p)), uid) }
    }
    window.addEventListener('pointermove', move); window.addEventListener('pointerup', up)
  }

  // ---- links, in the edit mode: a widget's node dragged onto another widget links them for that kind
  const inner = useRef<HTMLDivElement>(null)   // the grid's content (the wires' coordinates)
  const [ports, setPorts] = useState<Map<string, { x: number; y: number }>>(new Map())
  const [wire, setWire] = useState<{ uid: string; kind: LinkKind; x: number; y: number; target: string | null } | null>(null)
  const pull = useRef<{ uid: string; kind: LinkKind } | null>(null)
  // the nodes' centres in the grid's content, measured once they are drawn
  useLayoutEffect(() => {
    const el = inner.current
    if (!el || !editing || phone) { if (ports.size) setPorts(new Map()); return }
    const b = el.getBoundingClientRect()
    const m = new Map<string, { x: number; y: number }>()
    el.querySelectorAll<HTMLElement>('[data-port]').forEach((n) => { const r = n.getBoundingClientRect(); m.set(n.dataset.port!, { x: r.left + 7 - b.left, y: r.top + r.height / 2 - b.top }) })
    const same = m.size === ports.size && [...m].every(([k, v]) => { const o = ports.get(k); return o && Math.abs(o.x - v.x) < 0.5 && Math.abs(o.y - v.y) < 0.5 })
    if (!same) setPorts(m)
  })
  // a link just made: the widget dragged from gives its value to its new group (once the widgets listen to it)
  useEffect(() => {
    const p = pull.current
    pull.current = null
    const ch = p && channels(p.uid)?.[p.kind]
    if (p && ch) linkPull(ch, p.uid)
  }, [tab])
  const mode = (it: Placed | undefined, kind: LinkKind) => linksOf(it)?.[kind]
  /** Whether a node of `from` dragged onto `to` makes a link: both take part in the kind, one at least shows it, and they are not in one group already. */
  const canLink = (from: string, kind: LinkKind, to: string) => {
    const a = mode(items.find((x) => x.uid === from), kind), b = mode(items.find((x) => x.uid === to), kind)
    if (from === to || !a || !b || (a === 'send' && b === 'send')) return false
    const ga = groups.get(from)?.[kind]?.key
    return !ga || ga !== groups.get(to)?.[kind]?.key
  }
  const startWire = (e: React.PointerEvent, uid: string, kind: LinkKind) => {
    if (e.button !== 0) return
    e.preventDefault(); e.stopPropagation()
    const at = (ev: PointerEvent) => {
      const b = inner.current!.getBoundingClientRect()
      const el = (document.elementFromPoint(ev.clientX, ev.clientY) as HTMLElement | null)?.closest<HTMLElement>('.dw-wg[data-uid]')
      const to = el?.dataset.uid ?? null
      return { uid, kind, x: ev.clientX - b.left, y: ev.clientY - b.top, target: to && canLink(uid, kind, to) ? to : null }
    }
    let last = at(e.nativeEvent)
    setWire(last)
    const move = (ev: PointerEvent) => { last = at(ev); setWire(last) }
    const up = () => {
      window.removeEventListener('pointermove', move); window.removeEventListener('pointerup', up)
      setWire(null)
      if (!last.target || !tab) return
      // the widget dragged from gives its value to the group, unless a Market selector is in it: the selector drives
      const sel = [uid, last.target].some((u) => items.find((x) => x.uid === u)?.type === SELECTOR)
      if (!sel && mode(items.find((x) => x.uid === uid), kind) === 'both') pull.current = { uid, kind }
      setLinks(tabId, subId, [...links, { kind, a: uid, b: last.target }])
    }
    window.addEventListener('pointermove', move); window.addEventListener('pointerup', up)
  }
  const unlink = (l: Link) => setLinks(tabId, subId, links.filter((x) => x !== l))
  /** A wire's curve (bowed a little), and its middle (the unlink button). */
  const curve = (a: { x: number; y: number }, b: { x: number; y: number }) => {
    const dx = b.x - a.x, dy = b.y - a.y, len = Math.hypot(dx, dy) || 1, bow = Math.min(70, len * 0.18)
    const cx = (a.x + b.x) / 2 - (dy / len) * bow, cy = (a.y + b.y) / 2 + (dx / len) * bow
    return { d: `M${a.x} ${a.y}Q${cx} ${cy} ${b.x} ${b.y}`, mx: 0.25 * a.x + 0.5 * cx + 0.25 * b.x, my: 0.25 * a.y + 0.5 * cy + 0.25 * b.y }
  }
  const kindLabel = (k: LinkKind) => t('widgets', LINK_KINDS.find((x) => x.id === k)!.label)
  const kindTip = (k: LinkKind) => t('widgets', LINK_KINDS.find((x) => x.id === k)!.tip)
  if (!tab) return <div className="dw-placeholder">{t('widgets', 'This tab no longer exists.')}</div>
  const board = { tabId, subId, editing, items, links, save: (next: Placed[], added?: string) => (added ? saveNew(next, added) : save(next)), channels, deckTarget }
  return (
    <BoardContext.Provider value={board}>
    <div ref={outer} className="dw-board">
      {/* in the edit mode the grid starts under the panel's tab: it covers no widget */}
      <div ref={box} className={`dw-board-grid${editing ? ' editing' : ''}`} style={{ right: 0, top: handleOn ? HANDLE_H : 0 }}>
        <div ref={inner} style={{ position: 'relative', height: Math.max(height, 1) }}>
          {editing && !phone ? <div className="dw-board-cells" style={{ backgroundSize: `${col}px ${GRID_ROW}px`, left: PAD, top: PAD, right: PAD - GAP, height: Math.max(height, box.current?.clientHeight ?? 0) }} /> : null}
          {ghostAt && !phone ? <div className="dw-wg-ghost" style={px(ghostAt)} /> : null}
          {shown.filter((p) => p.uid !== '__ghost').map((p) => {
            const d = widgetDef(p.type)
            const C = widgetComponent(p.type)
            const r = rectOf(p)
            const w = Math.max(0, Math.floor(r.width)), h = Math.max(0, Math.floor(r.height))
            const ch = channels(p.uid)
            const g = groups.get(p.uid)
            const lk = linksOf(p)
            const sender = !editing && d?.links?.stock === 'send' && ch?.stock
            const linkCls = wire ? (wire.uid === p.uid ? ' link-from' : wire.target === p.uid ? ' link-to' : canLink(wire.uid, wire.kind, p.uid) ? ' link-ok' : ' link-off') : ''
            return (
              <div key={p.uid} data-uid={p.uid} data-zone={`wg.${p.uid}`} data-zone-label={d ? t('widgets', d.title) : p.type} className={`dw-wg${moving === p.uid ? (deckTarget ? ' moving into-deck' : ' moving') : ''}${sender ? ' link-send' : ''}${linkCls}`} style={r}
                onClickCapture={sender ? (e) => sendSym(e, p.uid, ch?.stock) : undefined}>
                <WidgetContext.Provider value={{ uid: p.uid, links: ch }}>
                  <Boundary>
                    <InView><Suspense fallback={null}>{C && w > 0 && h > 0 ? <C w={w} h={h} /> : !C ? <div className="dw-wg-error">{t('widgets', 'Unknown widget: %1', p.type)}</div> : null}</Suspense></InView>
                  </Boundary>
                </WidgetContext.Provider>
                {!editing && g ? <span className="dw-wg-linkbar" style={{ background: linkBar(g) }} /> : null}
                {editing ? (
                  <div className="dw-wg-edit" onPointerDown={(e) => grab(e, p, 'move')} style={p.type === DECK ? { left: deckRail(w) } : undefined}>
                    <span className="dw-wg-name">{d ? t('widgets', d.title) : p.type}</span>
                    {!phone && lk ? (
                      <div className="dw-wg-ports">
                        {(Object.keys(lk) as LinkKind[]).map((k) => {
                          const gk = g?.[k]
                          const send = lk[k] === 'send'
                          return (
                            <button key={k} data-port={`${p.uid}|${k}`} className={`dw-wg-port${gk ? ' on' : ''}`} style={gk ? { ['--c' as string]: GROUP_COLORS[gk.color] } : undefined}
                              title={`${kindTip(k)}\n${send ? t('widgets', 'This widget sends the stock clicked in its list.') + '\n' : ''}${t('widgets', 'Drag this node onto another widget to link them.')}`}
                              onPointerDown={(e) => startWire(e, p.uid, k)}>
                              <i />{kindLabel(k)}{send ? ' →' : ''}
                            </button>
                          )
                        })}
                      </div>
                    ) : null}
                    <button className="dw-wg-x" title={t('widgets', 'Remove this widget')} onPointerDown={(e) => e.stopPropagation()} onClick={() => remove(p.uid)}>
                      <svg width="10" height="10" viewBox="-5 -5 10 10" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round"><path d="M-3.2 -3.2L3.2 3.2M3.2 -3.2L-3.2 3.2" /></svg>
                    </button>
                    {!phone ? <span className="dw-wg-size" title={t('widgets', 'Drag to resize')} onPointerDown={(e) => grab(e, p, 'size')} /> : null}
                  </div>
                ) : null}
              </div>
            )
          })}
          {editing && !phone && (links.length || wire) ? (
            <svg className="dw-links" width="100%" height={Math.max(height, 1)}>
              {links.map((l, i) => {
                const a = ports.get(`${l.a}|${l.kind}`), b = ports.get(`${l.b}|${l.kind}`)
                if (!a || !b) return null
                const col = GROUP_COLORS[groups.get(l.a)?.[l.kind]?.color ?? 0]
                return <path key={i} d={curve(a, b).d} stroke={col} />
              })}
              {wire && ports.get(`${wire.uid}|${wire.kind}`) ? <path className="drag" d={curve(ports.get(`${wire.uid}|${wire.kind}`)!, wire).d} /> : null}
            </svg>
          ) : null}
          {editing && !phone && !wire ? links.map((l, i) => {
            const a = ports.get(`${l.a}|${l.kind}`), b = ports.get(`${l.b}|${l.kind}`)
            if (!a || !b) return null
            const c = curve(a, b)
            return (
              <button key={i} className="dw-link-x" style={{ left: c.mx, top: c.my, ['--c' as string]: GROUP_COLORS[groups.get(l.a)?.[l.kind]?.color ?? 0] }}
                title={t('widgets', 'Unlink these two widgets (%1)', kindLabel(l.kind))} onPointerDown={(e) => e.stopPropagation()} onClick={() => unlink(l)}>
                <svg width="8" height="8" viewBox="-4 -4 8 8" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round"><path d="M-2.4 -2.4L2.4 2.4M2.4 -2.4L-2.4 2.4" /></svg>
              </button>
            )
          }) : null}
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
      {carried ? <div className="dw-wg-carried" style={{ left: carried.x + 12, top: carried.y + 8 }}>{deckTarget ? t('widgets', 'Into the Deck: %1', t('widgets', carried.d.title)) : t('widgets', carried.d.title)}</div> : null}
    </div>
    </BoardContext.Provider>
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
