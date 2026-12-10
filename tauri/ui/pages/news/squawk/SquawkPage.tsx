// News › Squawk — the real-time wire (port of the Qt app's src/pages/news/squawk). Left: price-move ticker, ALL / DATA /
// MOVERS / RELEASES tabs, the wire list. Right: TERMINAL TV (the channels' YouTube live streams) above a compact economic
// calendar with countdowns. Page hooks (URL ?K=V or env): DW_SQUAWK_SCROLL=<list px>[,<calendar px>],
// DW_SQUAWK_HOVER=<x>,<y> (page coordinates), DW_SQUAWK_TAB=<0..3>, DW_SQUAWK_NO_TV=1, DW_SQUAWK_HOOK_MS=<ms>.
import { useCallback, useEffect, useId, useRef, useState } from 'react'
import { lang } from '../../../core/i18n'
import { get, set } from '../../../core/settings'
import { hook, useAnimationFrame, useEvent, useInterval, usePageActive } from '../../../core/page'
import { instruments } from '../../../core/quotes'
import { map, useThemeRevision, alpha } from '../../../core/theme'
import { wireItems, wireMovers, wireStatus, wireSetActive, type WireFilter, type WireStatus } from '../../../api/wire'
import { calendarEvents, calendarWeek } from '../../../api/calendar'
import { translateState, translateTexts, type TranslateState } from '../../../api/news'
import { PopupMenu, type MenuItem } from '../../positioning/kit/kit'
import { Canvas, useWidget, useSize, compact } from '../kit/painted'
import { addDays, dayKey, todayKey } from '../kit/qt'
import { Header, MoveTicker, FilterTabs, WireList, SquawkFooter, L, tw_ } from './widgets'
import { CalendarRows, CalendarFilters, releaseOf, listedDay, currencyRegion, MAJORS, ROWS_TOP, SEARCH_TOP, type Release } from './calendar'
import { TvPane, tvIdle, tvIdleHeight, tvMinimumHeight, tvPreferredHeight } from './TvPane'
import '../news.css'

const FILTERS: WireFilter[] = ['All', 'Data', 'Movers', 'Releases']
const localMidnightIso = (day: string) => new Date(+day.slice(0, 4), +day.slice(5, 7) - 1, +day.slice(8, 10)).toISOString()
function sundayOf(day: string) { const d = new Date(day + 'T12:00:00Z'); return addDays(day, -d.getUTCDay()) }

// ================================================================================================ compact calendar
function CalendarPane({ w, h, rowsRef }: { w: number; h: number; rowsRef: React.MutableRefObject<CalendarRows | null> }) {
  const active = usePageActive()
  const filters = useWidget(() => new CalendarFilters())
  const rows = useWidget(() => new CalendarRows())
  const footer = useWidget(() => new SquawkFooter())
  const [search, setSearch] = useState('')
  const searchRef = useRef('')
  const week = useRef(sundayOf(todayKey()))
  const userWeek = useRef(false)
  const scrolled = useRef(false)
  const all = useRef<Release[]>([])
  const nextWeek = useRef<Release[]>([])
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null)
  const box = useRef<HTMLDivElement>(null)
  const [, bump] = useState(0)
  filters.week = week.current

  const rebuild = useCallback(() => {
    const now = Date.now()
    if (!userWeek.current) {
      const pending = all.current.some((r) => r.time > now)
      if (!pending && todayKey() >= addDays(week.current, 5) && nextWeek.current.length) {
        week.current = addDays(week.current, 7); filters.week = week.current; scrolled.current = false
        all.current = nextWeek.current; nextWeek.current = []
        ensure(); load()
      }
    }
    const q = searchRef.current.trim().toLowerCase()
    const extra: string[] = []
    const counts = [0, 0, 0, 0]
    const shown: Release[] = []
    for (const e of all.current) {
      if (!MAJORS.includes(e.currency) && !extra.includes(e.currency)) extra.push(e.currency)
      if (!filters.countries.has(e.currency)) continue
      if (q && !(e.title + ' ' + e.currency + ' ' + currencyRegion(e.currency)).toLowerCase().includes(q)) continue
      counts[0]++
      const cls = e.impact >= 3 ? 1 : e.impact === 2 ? 2 : 3
      counts[cls]++
      if (filters.impact === 0 || filters.impact === cls) shown.push(e)
    }
    extra.sort()
    filters.extra = extra; filters.counts = counts
    const sorted = shown.map((e, i) => ({ e, i, d: listedDay(e) })).sort((a, b) => (a.d < b.d ? -1 : a.d > b.d ? 1 : a.i - b.i))
    const out: { day: boolean; date: string; ev: Release | null }[] = []
    let day = ''
    for (const { e, d } of sorted) {
      if (d !== day) { out.push({ day: true, date: d, ev: null }); day = d }
      out.push({ day: false, date: d, ev: e })
    }
    rows.setRows(out, all.current.length ? tw_('No event matches these filters.') : tw_('No event loaded for this week yet.'))
    if (!scrolled.current && out.length) { rows.scrollToFirstUpcoming(); scrolled.current = true }
    filters.update()
    bump((n) => n + 1)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [filters, rows])
  const load = useCallback(() => {
    const w = week.current
    const sort = (l: Release[]) => l.sort((a, b) => (a.time !== b.time ? a.time - b.time : a.currency < b.currency ? -1 : 1))
    calendarEvents(localMidnightIso(w), localMidnightIso(addDays(w, 7))).then((ev) => {
      if (w !== week.current) return
      all.current = sort(ev.map(releaseOf)); rebuild()
    }).catch(() => {})
    calendarEvents(localMidnightIso(addDays(w, 7)), localMidnightIso(addDays(w, 14))).then((ev) => { nextWeek.current = sort(ev.map(releaseOf)) }).catch(() => {})
    wireStatus().then((s) => footer.setStamp(s.calendarRefresh, true)).catch(() => {})
  }, [rebuild, footer])
  // this week and the next (weekend roll-over): the calendar downloads / reads the New York weeks they span
  const ensure = useCallback(() => {
    const from = localMidnightIso(week.current), to = localMidnightIso(addDays(week.current, 14))
    const days = new Set([dayKey(from, 'America/New_York'), dayKey(Date.parse(from) + 7 * 864e5, 'America/New_York'), dayKey(to, 'America/New_York')])
    Promise.all([...days].map((d) => calendarWeek(d).catch(() => null))).then(load)
  }, [load])
  useEffect(() => { ensure(); load() }, [ensure, load])
  const coalesce = useRef(0)
  const soon = () => { clearTimeout(coalesce.current); coalesce.current = window.setTimeout(load, 200) }
  useEvent('calendar', soon)
  useEvent('calendar.actual', soon)
  useEffect(() => { if (active) { load() } }, [active, load])
  useInterval(() => rows.tick(), 1000)

  filters.onWeek = (d) => {
    week.current = addDays(week.current, 7 * d); filters.week = week.current
    scrolled.current = false; userWeek.current = true
    all.current = []
    rebuild(); ensure(); load()
  }
  filters.onChanged = rebuild
  filters.onMore = (x, y) => { const r = box.current?.getBoundingClientRect(); setMenu({ x: (r?.left ?? 0) + x, y: (r?.top ?? 0) + y }) }
  const menuItems = (): MenuItem[] => {
    const save = () => { filters.save(); rebuild() }
    const items: MenuItem[] = [
      { label: tw_('All currencies'), onPick: () => { MAJORS.forEach((c) => filters.countries.add(c)); filters.extra.forEach((c) => filters.countries.add(c)); save() } },
      { label: tw_('The 8 majors only'), onPick: () => { filters.countries = new Set(MAJORS); save() } },
      { label: '', separator: true },
    ]
    for (const c of filters.extra) items.push({ label: c, checked: filters.countries.has(c), onPick: () => { if (filters.countries.has(c)) filters.countries.delete(c); else filters.countries.add(c); save() } })
    if (!filters.extra.length) items.push({ label: tw_('No other currency this week'), disabled: true })
    return items
  }
  rowsRef.current = rows
  return (
    <div ref={box} style={{ position: 'relative', width: w, height: h, background: map('#0f0a04') }}>
      <Canvas widget={filters} style={{ position: 'absolute', left: 0, top: 0, width: w, height: ROWS_TOP }} />
      <input className="nw-calsearch" value={search} placeholder={tw_('Search event, country, or currency...')} spellCheck={false}
        onChange={(e) => { setSearch(e.target.value); searchRef.current = e.target.value; scrolled.current = true; rebuild() }}
        style={{ left: 10, top: SEARCH_TOP, width: w - 20, height: 30, background: map('#120d06'), borderColor: map('#2c2218'), color: map('#d8d4c8'), '--ph': alpha(map('#d8d4c8'), 128), '--focus': map('#5a4a1c') } as React.CSSProperties} />
      {search ? <button className="nw-clear" style={{ left: w - 36, top: SEARCH_TOP + 7, color: map('#6a6355') }} onClick={() => { setSearch(''); searchRef.current = ''; rebuild() }}>×</button> : null}
      <Canvas widget={rows} style={{ position: 'absolute', left: 0, top: ROWS_TOP, width: w, height: Math.max(0, h - ROWS_TOP - 28) }} />
      <Canvas widget={footer} style={{ position: 'absolute', left: 0, top: h - 28, width: w, height: 28 }} />
      {menu ? <PopupMenu x={menu.x} y={menu.y} items={menuItems()} onClose={() => setMenu(null)} /> : null}
    </div>
  )
}

// ================================================================================================ the wire
/** The wire (the page's left column, a widget too): price-move ticker, ALL / DATA / MOVERS / RELEASES, the list. */
export function WirePane({ w, h }: { w: number; h: number }) {
  useThemeRevision()
  const active = usePageActive()
  const owner = 'news/squawk#' + useId()
  const header = useWidget(() => new Header())
  const ticker = useWidget(() => new MoveTicker())
  const tabs = useWidget(() => new FilterTabs())
  const list = useWidget(() => new WireList())
  const footer = useWidget(() => new SquawkFooter())
  const [, bump] = useState(0)
  const langState = useRef({ want: lang() === 'fr' ? 'FR' : 'EN', lang: 'EN', avail: false })
  const fr = useRef(new Map<string, string>())
  const pending = useRef(new Set<string>())
  const hooksDone = useRef(false)

  useEffect(() => {
    const t0 = hook('DW_SQUAWK_TAB')
    tabs.cur = Math.max(0, Math.min(3, t0 != null ? +t0 : get<number>('news.squawk.filter', 1)))
  }, [tabs])
  const translateVisible = useCallback(() => {
    if (!langState.current.avail) return
    wireItems('Data', 300).then((items) => {
      const want = items.filter((i) => !fr.current.has(i.id) && !pending.current.has(i.id))
      for (let k = 0; k < want.length; k += 50) {
        const part = want.slice(k, k + 50)
        part.forEach((i) => pending.current.add(i.id))
        translateTexts(part.map((i) => i.text), 'fr').then((out) => {
          part.forEach((i, j) => { pending.current.delete(i.id); if (out[j] && out[j] !== i.text) fr.current.set(i.id, out[j]) })
          if (langState.current.lang === 'FR') list.setTranslations(fr.current)
        }).catch(() => part.forEach((i) => pending.current.delete(i.id)))
      }
    }).catch(() => {})
  }, [list])
  const refresh = useCallback(() => {
    const f = FILTERS[tabs.cur]
    Promise.all([wireItems(f), wireStatus()]).then(([items, st]: [any, WireStatus]) => {
      if (FILTERS[tabs.cur] !== f) return // another tab picked since: its own refresh fills the list
      const n = st.counts
      tabs.counts = [n[0], n[1], n[2], st.releasesConnected ? n[3] : -1]; tabs.update()
      header.count = n[0]; header.update()
      list.setItems(items)
      let empty: string
      if (f === 'Releases') empty = st.releasesConnected ? tw_('No release with a published actual in the last 24 hours.') : tw_('Calendar connecting…\nReleases appear here once the News calendar feeds the wire.')
      else if (f === 'Movers') empty = tw_('No price move beyond its threshold yet.\nIndices 1% · stocks and commodities 2% · crypto 3% · FX majors 0.5% (change vs previous close, from live quotes while a wire page is open).')
      else empty = st.feedErrors.length ? tw_('Wire unreachable: %1', st.feedErrors.join(' · ')) : tw_('Connecting to the wire…')
      list.empty = empty; list.update()
      const stamp = st.lastFetch ?? st.lastReceived
      footer.setStamp(stamp, st.feedErrors.length < 5 && !!stamp)
      if (langState.current.lang === 'FR') translateVisible()
    }).catch(() => {})
  }, [tabs, header, list, footer, translateVisible])
  const updateLanguage = useCallback(() => {
    const s = langState.current
    s.lang = s.avail ? s.want : 'EN'
    header.lang = s.lang; header.available = s.avail; header.update()
    if (s.lang === 'FR') translateVisible()
    list.setTranslations(s.lang === 'FR' ? fr.current : null)
  }, [header, list, translateVisible])
  useEffect(() => { refresh(); translateState().then((t) => { langState.current.avail = t.usable && t.available; updateLanguage() }).catch(() => updateLanguage()) }, [refresh, updateLanguage])
  // Qt wire::Hooks::translatorChanged: the helper became ready, failed or has no French pack
  useEvent<TranslateState>('translate', (t) => {
    const avail = t.usable && t.available
    if (avail !== langState.current.avail) { langState.current.avail = avail; updateLanguage() }
  })
  useEffect(() => { instruments().then((l) => { list.inst = new Map(l.map((i) => [i.symbol.toUpperCase(), i])); list.update() }).catch(() => {}) }, [list])
  useEvent('wire', () => { if (active) refresh() })
  useEvent('wire.movers', () => { if (active) wireMovers().then((m) => ticker.setMoves(m)).catch(() => {}) })
  useEffect(() => {
    wireSetActive(owner, active).catch(() => {})
    if (active) { refresh(); wireMovers().then((m) => ticker.setMoves(m)).catch(() => {}) }
  }, [active, owner, refresh, ticker])
  useEffect(() => () => { wireSetActive(owner, false).catch(() => {}) }, [owner])
  useInterval(() => list.update(), 30_000)
  const lastT = useRef(0)
  useAnimationFrame((t) => { const dt = lastT.current ? t - lastT.current : 33; lastT.current = t; ticker.step(dt) }, 30)
  useEffect(() => { if (!active) lastT.current = 0 }, [active])
  tabs.onChange = (i) => { set('news.squawk.filter', i); list.scrollToTop(); refresh() }
  header.onToggle = () => { const s = langState.current; if (!s.avail) return; s.want = s.lang === 'EN' ? 'FR' : 'EN'; updateLanguage() }
  void bump

  // hooks (wire coordinates: the wire is at the page's top left)
  useEffect(() => {
    if (hooksDone.current || !active || !w) return
    hooksDone.current = true
    const ms = +(hook('DW_SQUAWK_HOOK_MS') ?? '') || 5000
    setTimeout(() => {
      const sc = (hook('DW_SQUAWK_SCROLL') ?? '').split(',').filter(Boolean)
      if (sc.length >= 1) list.scrollBy(+sc[0])
      const hv = (hook('DW_SQUAWK_HOVER') ?? '').split(',').filter(Boolean)
      if (hv.length === 2) setTimeout(() => {
        const x = +hv[0], y = +hv[1], listH = Math.max(0, h - 45 - 34 - 42 - 28)
        if (x < w && y >= 45 + 34 && y < 45 + 34 + 42) tabs.setHoverAt(x, y - 79)
        if (x < w && y >= 121 && y < 121 + listH) list.setHoverAt(x, y - 121)
      }, 400)
    }, ms)
  })

  return (
    <div style={{ position: 'relative', width: w, height: h, display: 'flex', flexDirection: 'column', background: L.page() }}>
      <Canvas widget={header} style={{ width: '100%', height: 45, flex: 'none' }} />
      <Canvas widget={ticker} style={{ width: '100%', height: 34, flex: 'none' }} />
      <Canvas widget={tabs} style={{ width: '100%', height: 42, flex: 'none' }} />
      <Canvas widget={list} style={{ width: '100%', flex: 1, minHeight: 0 }} />
      <Canvas widget={footer} style={{ width: '100%', height: 28, flex: 'none' }} />
    </div>
  )
}

// ================================================================================================ widgets
/** Widgets (ui/widgets): the wire, Terminal TV and the compact calendar, each alone in its box. */
export function WireWidget({ w, h }: { w: number; h: number }) { return <WirePane w={w} h={h} /> }
export function TvWidget({ w, h }: { w: number; h: number }) { return <TvPane w={w} h={h} onIdleChanged={() => {}} /> }
export function CalendarWidget({ w, h }: { w: number; h: number }) {
  const rows = useRef<CalendarRows | null>(null)
  return <CalendarPane w={w} h={h} rowsRef={rows} />
}

// ================================================================================================ the page
export default function SquawkPage() {
  useThemeRevision()
  const active = usePageActive()
  const [root, W, H] = useSize<HTMLDivElement>()
  const [, bump] = useState(0)
  const hooksDone = useRef(false)
  const calRows = useRef<CalendarRows | null>(null)
  const onIdle = useCallback(() => bump((n) => n + 1), [])

  // ------------------------------------------------------------------------------------------------ layout
  const scrollMode = compact(W) || (H > 0 && H < 420)
  const phone = compact(W)
  const idle = tvIdle()
  let lw: number, leftH: number, tv: { x: number; y: number; w: number; h: number }, cal: { x: number; y: number; w: number; h: number }, total = H
  if (scrollMode && phone) {
    leftH = Math.max(460, Math.min(760, H - 56)); lw = W
    const tvh = idle ? tvIdleHeight() : tvMinimumHeight() - 100 + Math.round((W * 9) / 16)
    tv = { x: 0, y: leftH + 2, w: W, h: tvh }
    const calH = Math.max(520, Math.min(760, H - 30))
    cal = { x: 0, y: tv.y + tvh + 2, w: W, h: calH }
    total = cal.y + calH
  } else {
    const HH = scrollMode ? Math.max(H, 760) : H
    lw = Math.min(Math.max(520, Math.min(1180, Math.round((W * 933) / 1600))), W - 462); leftH = HH
    const rx = lw + 2, rw = W - rx
    const calMin = scrollMode ? 470 : 178 + 28 + 37 + 2 * 46 + 2
    const tvh = idle ? tvIdleHeight() : Math.max(tvMinimumHeight(), Math.min(tvPreferredHeight(rw, HH), HH - 2 - calMin))
    tv = { x: rx, y: 0, w: rw, h: tvh }
    const cw = scrollMode ? rw : Math.min(rw, 1200)
    cal = { x: rx + (rw - cw) / 2, y: tvh + 2, w: cw, h: HH - tvh - 2 }
    total = HH
  }

  // hooks (the calendar's; the wire plays its own)
  useEffect(() => {
    if (hooksDone.current || !active || !W) return
    hooksDone.current = true
    const ms = +(hook('DW_SQUAWK_HOOK_MS') ?? '') || 5000
    setTimeout(() => {
      const sc = (hook('DW_SQUAWK_SCROLL') ?? '').split(',').filter(Boolean)
      if (sc.length >= 2) calRows.current?.scrollBy(+sc[1])
      const hv = (hook('DW_SQUAWK_HOVER') ?? '').split(',').filter(Boolean)
      if (hv.length === 2) setTimeout(() => {
        const x = +hv[0], y = +hv[1]
        const cr = calRows.current
        if (cr && x >= cal.x && y >= cal.y + ROWS_TOP) cr.setHoverAt(x - cal.x, y - cal.y - ROWS_TOP)
      }, 400)
    }, ms)
  })

  const body = (
    <div style={{ position: 'relative', width: W, height: total, background: scrollMode ? L.divider() : undefined }}>
      <div style={{ position: 'absolute', left: 0, top: 0 }}><WirePane w={lw} h={leftH} /></div>
      {!scrollMode ? <>
        <div style={{ position: 'absolute', left: lw, top: 0, width: 2, height: H, background: L.divider() }} />
        <div style={{ position: 'absolute', left: tv.x, top: tv.h, width: tv.w, height: 2, background: map('#100c06') }} />
      </> : null}
      <div style={{ position: 'absolute', left: tv.x, top: tv.y }}><TvPane w={tv.w} h={tv.h} onIdleChanged={onIdle} /></div>
      <div style={{ position: 'absolute', left: cal.x, top: cal.y }}><CalendarPane w={cal.w} h={cal.h} rowsRef={calRows} /></div>
    </div>
  )
  return (
    <div ref={root} className="nw-page" style={{ background: L.page() }}>
      {W > 0 && H > 0 ? (scrollMode ? <div className="nw-scroll" style={{ position: 'absolute', inset: 0 }}>{body}</div> : body) : null}
    </div>
  )
}
