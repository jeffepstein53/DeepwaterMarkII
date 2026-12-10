// News › Calendar (port of the Qt app's src/pages/news/calendar): the week table with filters, the inline release
// history and the economists' range panel sliding in from the right.
// Page hooks (URL ?K=V or env): DW_CAL_WEEK=yyyy-MM-dd, DW_CAL_PANEL=<title part>, DW_CAL_EXPAND=<title part>,
// DW_CAL_SCROLL=<px>, DW_CAL_CHART=<bars|line>,<5y|10y|20y|max>[,<hover 0..1>], DW_CAL_PANEL_CLOSE=1, DW_CAL_HOVER=x,y.
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { t } from '../../../core/i18n'
import { hook, usePageActive, usePageFocused, useShownEvent } from '../../../core/page'
import { map, useThemeRevision, alpha } from '../../../core/theme'
import { calendarCached, calendarWeek, type CalEvent, type CalWeek } from '../../../api/calendar'
import { PopupMenu, type MenuItem } from '../../positioning/kit/kit'
import { Canvas, useWidget, useSize, compact } from '../kit/painted'
import { NewsFooter } from '../kit/footer'
import { Filters, MAJORS } from './Filters'
import { Table, Col } from './Table'
import { RangePanel } from './RangePanel'
import '../news.css'

const tn = (s: string, ...a: unknown[]) => t('news', s, ...a)
const outCubic = (x: number) => 1 - Math.pow(1 - x, 3)

export default function CalendarPage() {
  useThemeRevision()
  const active = usePageActive()
  const focused = usePageFocused()   // Escape: the split view's other pane keeps its own
  const [root, W, H] = useSize<HTMLDivElement>()
  const filters = useWidget(() => new Filters())
  const table = useWidget(() => new Table())
  const footer = useWidget(() => new NewsFooter())
  const panel = useWidget(() => new RangePanel())
  const [, setWeek] = useState('')
  const weekRef = useRef('')
  const all = useRef<CalEvent[]>([])
  const data = useRef<CalWeek | null>(null)
  const [search, setSearch] = useState('')
  const searchRef = useRef('')
  const [progress, setProgress] = useState(0)
  const prog = useRef(0)
  const panelKey = useRef(''); const panelCol = useRef(-1)
  const anim = useRef(0)
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null)
  const filtersBox = useRef<HTMLDivElement>(null)
  const scrollBox = useRef<HTMLDivElement>(null)
  const hooksDone = useRef(false)
  const [, bump] = useState(0)

  const slide = useCallback((to: number) => {
    cancelAnimationFrame(anim.current)
    const from = prog.current, t0 = performance.now()
    const step = (now: number) => {
      const k = Math.min(1, (now - t0) / 280)
      prog.current = from + (to - from) * outCubic(k)
      setProgress(prog.current)
      if (k < 1) anim.current = requestAnimationFrame(step)
    }
    anim.current = requestAnimationFrame(step)
  }, [])
  const openPanel = useCallback((e: CalEvent, col: number) => {
    panelKey.current = e.key; panelCol.current = col
    panel.setEvent(e)
    table.setFocusCell(e.key, col)
    if (prog.current < 1) slide(1)
  }, [panel, table, slide])
  const closePanel = useCallback(() => {
    if (prog.current <= 0) return
    panelKey.current = ''
    slide(0)
  }, [slide])

  const refill = useCallback(() => {
    const q = searchRef.current.trim().toLowerCase()
    const shown: CalEvent[] = [], others: string[] = []
    const counts = [0, 0, 0, 0]
    for (const e of all.current) {
      if (!MAJORS.includes(e.currency) && !others.includes(e.currency)) others.push(e.currency)
      if (!filters.accepts(e.currency)) continue
      if (q && !e.title.toLowerCase().includes(q) && !e.currency.toLowerCase().includes(q) && !e.country.toLowerCase().includes(q)) continue
      const k = e.impact === 'High' ? 1 : e.impact === 'Medium' ? 2 : 3
      counts[0]++; counts[k]++
      if (filters.shows(k)) shown.push(e)
    }
    filters.others = others
    filters.counts = counts
    filters.update()
    let note = data.current?.note ?? ''
    if (!note && all.current.length && !shown.length) note = tn('No event matches the filters.')
    table.setNote(note)
    table.setEvents(shown)
    footer.setTime(data.current?.lastRefresh ?? null)
    if (panelKey.current) { const e = all.current.find((x) => x.key === panelKey.current); if (e) panel.setEvent(e) }
    bump((n) => n + 1)
  }, [filters, table, footer, panel])

  const taken = useRef('')
  const take = useCallback((w: CalWeek) => {
    if (weekRef.current && w.week !== weekRef.current) return
    // the calendar's polls reload the week every few seconds: the same week again changes nothing on screen (no new
    // filters, table and footer repaint)
    const json = JSON.stringify(w)
    if (data.current && json === taken.current) return
    taken.current = json
    data.current = w
    all.current = w.events
    if (!weekRef.current) { weekRef.current = w.week; setWeek(w.week); filters.week = w.week }
    refill()
  }, [refill, filters])
  const loadWeek = useCallback((w: string, current: boolean) => {
    weekRef.current = w; setWeek(w)
    filters.week = w; filters.update()
    all.current = []; data.current = null
    table.setNote('')
    if (current) table.openToday = true
    refill()
    calendarCached(w).then(take).catch(() => {})
    calendarWeek(w).then(take).catch((e) => { if (weekRef.current === w) table.setNote(String(e?.message ?? e)) })
  }, [filters, table, refill, take])

  // first load: the hooked week, else this week. take adopts its week only if none was picked yet: a user who stepped
  // to another week before this answered stays there
  useEffect(() => {
    const hw = hook('DW_CAL_WEEK')
    if (hw && /^\d{4}-\d{2}-\d{2}/.test(hw)) {
      calendarWeek(hw).then(take).catch(() => {})
    } else {
      table.openToday = true
      calendarWeek().then(take).catch((e) => { if (!weekRef.current) table.setNote(String(e?.message ?? e)) })
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])
  const reloadCached = useCallback(() => { if (weekRef.current) calendarCached(weekRef.current).then(take).catch(() => {}) }, [take])
  const coalesce = useRef(0)
  const soon = useCallback(() => { clearTimeout(coalesce.current); coalesce.current = window.setTimeout(reloadCached, 200) }, [reloadCached])
  useShownEvent<{ week: string }>('calendar', (p) => { if (p?.week === weekRef.current) soon() })
  useShownEvent('calendar.actual', soon)
  useShownEvent('calendar.polled', soon)
  useEffect(() => { if (active && weekRef.current && !all.current.length) reloadCached() }, [active, reloadCached])

  filters.onChanged = refill
  filters.onWeekStep = (d) => {
    closePanel()
    const base = new Date(weekRef.current + 'T12:00:00Z'); base.setUTCDate(base.getUTCDate() + 7 * d)
    const w = base.toISOString().slice(0, 10)
    loadWeek(w, w === data.current?.currentWeek)
  }
  filters.onMore = (x, y) => { const r = filtersBox.current?.getBoundingClientRect(); setMenu({ x: (r?.left ?? 0) + x, y: (r?.top ?? 0) + y }) }
  table.onValueClicked = (e, col) => {
    if (prog.current > 0.5 && panelKey.current === e.key && panelCol.current === col) closePanel()
    else openPanel(e, col)
  }
  panel.onClose = closePanel

  useEffect(() => {
    if (!focused) return
    const k = (e: KeyboardEvent) => { if (e.key === 'Escape') closePanel() }
    window.addEventListener('keydown', k)
    return () => window.removeEventListener('keydown', k)
  }, [focused, closePanel])

  // ------------------------------------------------------------------------------------------------ layout
  const scrollMode = compact(W) || (H > 0 && H < 420)
  const phone = compact(W)
  filters.phone = scrollMode && phone
  filters.compact = scrollMode ? true : H < 760
  if (filters.w !== W) { filters.w = W }
  const fh = filters.height()
  let pw: number, lw: number
  const shift = (x: number) => Math.round(x * progress)
  if (scrollMode) { pw = phone ? W : Math.max(380, Math.min(452, Math.round(W * 0.2825))); lw = W }
  else { pw = Math.max(380, Math.min(W >= 2400 ? 560 : 452, Math.round(W * 0.2825))); lw = W < 1300 ? W : W - shift(pw) }
  table.setFull(scrollMode)
  const [scrollTop, setScrollTop] = useState(0)
  const th = scrollMode ? Math.max(table.fullHeight(), H - fh - 31) : 0
  const canvasH = scrollMode ? Math.max(1, Math.min(H, th)) : 0
  if (scrollMode) {
    table.tableH = th
    table.off = Math.max(0, Math.min(th - canvasH, scrollTop - fh))
    table.setBand(scrollTop - fh, H)
  }
  table.onContentChanged = () => bump((n) => n + 1)
  table.onOpenAt = (y) => { requestAnimationFrame(() => { if (scrollBox.current) scrollBox.current.scrollTop = fh + y }) }
  useLayoutEffect(() => { filters.update(); table.update() })

  // ------------------------------------------------------------------------------------------------ hooks
  useEffect(() => {
    if (hooksDone.current || !all.current.length) return
    hooksDone.current = true
    const id = window.setTimeout(() => {
      const find = (want: string) => {
        const w = want.toLowerCase()
        return all.current.find((e) => (e.currency + ' ' + e.title).toLowerCase().includes(w) && (e.forecast.text || e.actual.text))
          ?? all.current.find((e) => (e.currency + ' ' + e.title).toLowerCase().includes(w))
      }
      const ex = hook('DW_CAL_EXPAND')
      if (ex) { const e = find(ex); if (e) { table.toggleExpand(e.key); table.scrollToKey(e.key) } }
      const sc = hook('DW_CAL_SCROLL')
      if (sc) setTimeout(() => table.scrollBy(+sc), 10)
      const ch = hook('DW_CAL_CHART')
      if (ch) {
        const p = ch.split(',')
        table.setChartMode(p[0] === 'line' ? 1 : 0, p[1] === '5y' ? 0 : p[1] === '10y' ? 1 : p[1] === 'max' ? 3 : 2)
        if (p.length > 2) setTimeout(() => table.hoverChart(+p[2]), 2500)
      }
      const pn = hook('DW_CAL_PANEL')
      if (pn) { const e = find(pn); if (e) openPanel(e, Col.Min) }
      if (hook('DW_CAL_PANEL_CLOSE')) setTimeout(closePanel, 900)
      const hv = (hook('DW_CAL_HOVER') ?? '').split(',')
      if (hv.length === 2) setTimeout(() => {
        const x = +hv[0], y = +hv[1]
        const pl = W - Math.round(pw * prog.current)
        if (prog.current > 0 && x >= pl) panel.hoverAt(x - pl, y)
        else table.hoverAt(x, y - fh)
      }, 1500)
    }, 50)
    return () => clearTimeout(id)
  })

  const inputStyle = {
    left: 36, top: 9, width: Math.max(0, lw - 56), height: 25, color: map('#d3d2cb'),
    '--ph': alpha(map('#d3d2cb'), 128), '--sel': map('#4a3f10'),
  } as React.CSSProperties
  const filtersEl = (
    <div ref={filtersBox} style={{ position: 'relative', height: fh, flex: 'none' }}>
      <Canvas widget={filters} style={{ width: '100%', height: fh }} />
      <input className="nw-search" style={inputStyle} placeholder={tn('Search event, country, or currency...')} value={search} spellCheck={false}
        onChange={(e) => { setSearch(e.target.value); searchRef.current = e.target.value; refill() }} />
    </div>
  )
  const menuEl = menu ? (
    <PopupMenu x={menu.x} y={menu.y} onClose={() => setMenu(null)} items={filters.others.length
      ? filters.others.map((o): MenuItem => ({ label: o === 'ALL' ? tn('ALL — global events') : o, checked: !filters.off.has('OTHER:' + o), onPick: () => filters.toggleOther(o, filters.off.has('OTHER:' + o)) }))
      : [{ label: tn('No other currency this week'), disabled: true }]} />
  ) : null
  const panelEl = progress > 0.001 ? (
    <div style={{ position: 'absolute', left: W - shift(pw), top: 0, width: pw, height: H, zIndex: 5 }}>
      <Canvas widget={panel} style={{ width: '100%', height: '100%' }} />
    </div>
  ) : null

  return (
    <div ref={root} className="nw-page" style={{ background: map('#0f0a02') }} tabIndex={-1}>
      {W > 0 && H > 0 ? (scrollMode ? (
        <div ref={scrollBox} className="nw-scroll" style={{ position: 'absolute', inset: 0 }} onScroll={(e) => setScrollTop((e.target as HTMLDivElement).scrollTop)}>
          {filtersEl}
          <div style={{ position: 'relative', height: th }}>
            <Canvas widget={table} style={{ position: 'sticky', top: 0, width: '100%', height: canvasH }} />
          </div>
          <Canvas widget={footer} style={{ width: '100%', height: 31 }} />
        </div>
      ) : (
        <div style={{ position: 'absolute', left: 0, top: 0, width: lw, height: H, display: 'flex', flexDirection: 'column' }}>
          {filtersEl}
          <Canvas widget={table} style={{ width: '100%', flex: 1, minHeight: 0 }} />
          <Canvas widget={footer} style={{ width: '100%', height: 31, flex: 'none' }} />
        </div>
      )) : null}
      {panelEl}
      {menuEl}
    </div>
  )
}
