// Global › Session Recap (the Qt app's wire::recap::RecapPage): a post-mortem of each Tokyo / London / New York session.
// Left: registry of sessions (or weeks) with their top mover. Centre: the session file (automated read, window
// timeline, moves of the window). Right: releases and wire headlines inside the window.
// Phones: one scrolling column upright; registry | scrolling file turned (shorter than 600 px).
// Page hooks (tests): DW_RECAP_SCROLL=<px>  DW_RECAP_HOVER=<x in the centre view>  DW_RECAP_TRACE=<asset 0..11>
//                     DW_RECAP_LANG=FR  DW_RECAP_TAB=1 (weeks)  DW_RECAP_PICK=<row n of the registry>  DW_RECAP_HOOK_MS
import { useEffect, useId, useMemo, useRef, useState } from 'react'
import '../global.css'
import { t, lang as uiLang } from '../../../core/i18n'
import { call, openWebLink } from '../../../core/ipc'
import { map, useThemeRevision } from '../../../core/theme'
import { hook, Ticker, useEvent, useInterval, usePage, usePageActive } from '../../../core/page'
import { sessionsBetween, wireBetween, wireSetActive, wireStatus, type Session as WireSession, type WireItem } from '../../../api/wire'
import { calendarEvents, calendarCached, calendarWeek } from '../../../api/calendar'
import { Painted, useSize, useFontRev } from '../Painted'
import { PageScroll } from '../PageScroll'
import { rect, compact, inR, measureCtx, type R } from '../look'
import type { Scroller } from '../../../core/touch'
import { fmtAt, fmtDay, offsetLabel, hm, addDays, isoDay, weekNumber, zoned } from '../time'
import { Model, sessionWindows, weekWindows, winKey, assetName, type Window, type Release } from './model'
import { CentreView } from './centre'
import { Smooth, paintStrip, stripTip, paintHead, paintList, listYs, rowAt, paintReleases, releasesTip, releasesPreferred, wireLayout, wireRowAt, paintWireBox, ROW_H, DAY_H, type ListRow } from './widgets'

const M = map
const DAY = 86400_000

interface Boxes { head: R | null; list: R | null; centre: R; rel: R; wire: R }

export default function RecapPage() {
  const { id } = usePage()
  const active = usePageActive()
  const rev = useThemeRevision()
  const fontRev = useFontRev()
  const owner = `${id}#recap#${useId()}`   // one per instance (the page, its widgets on custom tabs)
  const pageRef = useRef<HTMLDivElement>(null)
  const size = useSize(pageRef)
  const W = size.w, H = size.h

  const [tab, setTab] = useState(() => (hook('DW_RECAP_TAB') ? Number(hook('DW_RECAP_TAB')) || 0 : 0))
  const centre = useRef(new CentreView())
  const [lang, setLang] = useState(() => hook('DW_RECAP_LANG') ?? (uiLang() === 'fr' ? 'FR' : 'EN'))
  centre.current.lang = lang
  const model = useRef(new Model())
  const [modelRev, setModelRev] = useState(0)
  const [sessions, setSessions] = useState<WireSession[]>([])
  const [sel, setSel] = useState<Window | null>(null)
  const [rel, setRel] = useState<Release[]>([])
  const [heads, setHeads] = useState<WireItem[]>([])
  const [connected, setConnected] = useState(false)
  const [archiveNote, setArchiveNote] = useState(false)
  // the blinking cursors: only the painted bands that show one render again (Ticker), not the page twice a second
  const t0 = useRef(performance.now())
  const blinkNow = () => Math.floor((performance.now() - t0.current) / 530) % 2 === 0
  const [winRev, setWinRev] = useState(0)
  const lastLoad = useRef(0)
  const loaded = useRef(false)

  // ---- windows
  const loadSessions = () => sessionsBetween(new Date(Date.now() - 70 * DAY).toISOString(), new Date(Date.now() + 7 * DAY).toISOString()).then(setSessions).catch(() => {})
  const windows = useMemo((): Window[] => {
    if (tab === 1) return weekWindows(9, sessions)
    const now = Date.now()
    return sessionWindows(sessions.filter((s) => Date.parse(s.start) >= now - 62 * DAY && Date.parse(s.start) <= now))
  }, [sessions, tab])
  const load = (live: boolean) => { lastLoad.current = Date.now(); model.current.load(live, () => setModelRev((x) => x + 1)) }
  // sessions that weren't over at the last load (live, or begun since): fetch the bars again (until 20 min after a
  // close: Yahoo's last bars of a session land late)
  const reloadIfStale = () => {
    if (!loaded.current) return
    if (windows.some((w) => !lastLoad.current || w.end + 20 * 60_000 > lastLoad.current)) load(true)
  }
  useEffect(() => {
    wireSetActive(owner, active).catch(() => {})
    // preload (hidden first mount): the sessions' bars, ahead of a first visit
    if (!active) { if (!loaded.current) { loaded.current = true; load(false); loadSessions() } return }
    loadSessions()
    if (!loaded.current) { loaded.current = true; load(false) } else reloadIfStale()
    wireStatus().then((s) => setConnected(s.releasesConnected)).catch(() => {})
  }, [active])
  useEffect(() => () => { wireSetActive(owner, false).catch(() => {}) }, [owner])
  useInterval(() => { loadSessions(); reloadIfStale() }, 120_000)

  // ---- list
  const rows: ListRow[] = useMemo(() => {
    const out: ListRow[] = []
    let day = '', monthKey = ''
    for (const w of windows) {
      if (tab === 0 && w.session!.date !== day) {
        day = w.session!.date
        out.push({ header: true, label: fmtDay(day, t('wire', 'ddd dd MMM')).toUpperCase(), w: null, line2: '', chg: NaN })
      } else if (tab === 1 && fmtDay(w.monday, 'MMMM yyyy') !== monthKey) {
        monthKey = fmtDay(w.monday, 'MMMM yyyy')
        out.push({ header: true, label: monthKey.toUpperCase(), w: null, line2: '', chg: NaN })
      }
      const st = model.current.stats(w)
      const top = model.current.topMover(st)
      let label: string, line2: string
      if (tab === 0) { label = w.session!.name; line2 = hm(w.start) + '-' + hm(w.end) + ' ' + offsetLabel(w.start) }
      else { label = t('wire', 'WEEK %1', weekNumber(w.monday)); line2 = fmtDay(w.monday, t('wire', 'd MMM')) + ' – ' + fmtDay(addDays(w.monday, 4), t('wire', 'd MMM')) }
      let chg = NaN
      if (top >= 0) { line2 += ' · ' + assetName(top); chg = st[top].chg }
      else if (!model.current.loaded()) line2 += ' · …'
      out.push({ header: false, label, w, line2, chg })
    }
    return out
  }, [windows, modelRev, tab, fontRev])
  const ys = useMemo(() => listYs(rows), [rows])
  // the first window is selected when none is (or the tab changed)
  useEffect(() => { if ((!sel || sel.week !== (tab === 1)) && windows.length) setSel(windows[0]) }, [windows, tab])

  // ---- the selected window: releases, headlines
  useEffect(() => {
    if (!sel) return
    let live = true
    // ask the calendar for this range's weeks (Sunday-to-Saturday in New York) when it has no data for them
    const weeks = new Set<string>()
    for (let d = sel.start; d <= sel.end + DAY; d += DAY) {
      const ny = zoned(Math.min(d, sel.end), 'America/New_York')
      weeks.add(addDays(isoDay(Math.min(d, sel.end), 'America/New_York'), -(ny.dow % 7)))
    }
    Promise.all([...weeks].map((w) => calendarCached(w).then((c) => (c.hasData ? null : calendarWeek(w))).catch(() => null)))
      .then(() => calendarEvents(new Date(sel.start).toISOString(), new Date(sel.end).toISOString()))
      .then((ev) => {
        if (!live) return
        const out: Release[] = ev.filter((e) => e.impact === 'Medium' || e.impact === 'High').map((e) => ({
          time: Date.parse(e.time), currency: e.currency, title: e.title, impact: e.impact === 'High' ? 3 : 2,
          actual: e.actual.text, forecast: e.forecast.text, previous: e.previous.text,
        }))
        out.sort((a, b) => a.time - b.time)
        setRel(out)
      }).catch(() => { if (live) setRel([]) })
    wireBetween(new Date(sel.start).toISOString(), new Date(sel.end).toISOString()).then((l) => {
      if (!live) return
      const hs = l.filter((x) => x.kind === 'Headline')
      setHeads(hs)
      if (!hs.length) {
        // the archive does not reach back to this window: its first day file (dw-news, proposed method)
        call<string | null>('wire.archiveStart').then((first) => { if (live) setArchiveNote(!first || first > new Date(sel.start).toISOString().slice(0, 10)) })
          .catch(() => { if (live) setArchiveNote(false) })
      } else setArchiveNote(false)
    }).catch(() => { if (live) setHeads([]) })
    return () => { live = false }
  }, [sel ? winKey(sel) : '', winRev])
  useEvent('wire', () => { if (active && sel && Date.now() < sel.end) setWinRev((x) => x + 1) })
  useEvent('calendar', () => { if (active) setWinRev((x) => x + 1) })
  useEvent('calendar.actual', () => { if (active) setWinRev((x) => x + 1) })

  // ---- layout
  const mode = compact(W) ? 2 : W < 1024 && H < 600 ? 1 : 0
  const leftW = W < 1366 ? 300 : Math.max(317, Math.min(317 + Math.trunc((W - 1600) / 12), 380))
  const rightW = W < 1366 ? 0 : Math.max(373, Math.min(373 + Math.trunc((W - 1600) / 8), 460))
  const wholeReleases = (h: number) => 33 + Math.max(1, Math.floor((h - 37) / 52)) * 52 + 4
  const wl = useMemo(() => wireLayout(heads), [heads])
  const emptyWire = t('wire', 'No headline archived for this window.') + (archiveNote ? '\n' + t('wire', 'The wire archive starts when Deepwater first ran with the wire open; it keeps 70 days.') : '')
  const cv = centre.current
  const centreW = mode === 2 ? W : mode === 1 ? W - leftW - 1 : W - leftW - rightW - (rightW ? 2 : 1)
  // feed the session file (relayout for its width)
  if (sel) {
    const st = model.current.stats(sel)
    const key = `${winKey(sel)}|${modelRev}|${rel.length}|${rel.map((r) => r.actual).join()}|${heads.length}|${connected}|${centreW}|${lang}|${fontRev}`
    if ((cv as any)._key !== key) { (cv as any)._key = key; cv.setWindow(sel, st, rel, heads, connected, !model.current.loaded(), centreW) }
  }
  const boxes = (): Boxes => {
    if (mode === 0) {
      const head = rect(0, 37, leftW, 71)
      let list: R
      let relB: R, wireB: R
      if (rightW === 0) {
        const avail = H - 108
        const listH = DAY_H + Math.max(2, Math.floor((Math.floor(avail * 0.4) - DAY_H) / ROW_H)) * ROW_H
        list = rect(0, 108, leftW, listH)
        const top = 108 + listH - 1 + 4
        const relH = Math.min(releasesPreferred(rel.length), wholeReleases(Math.floor((H - top) * 0.55)))
        relB = rect(0, top, leftW, relH)
        wireB = rect(0, top + relH + 2, leftW, H - top - relH - 2)
      } else {
        list = rect(0, 108, leftW, H - 108)
        const x = W - rightW
        const relH = Math.min(releasesPreferred(rel.length), wholeReleases(Math.floor((H - 37) * 0.45)))
        relB = rect(x, 40, rightW, relH)
        wireB = rect(x, 40 + relH + 4, rightW, H - 40 - relH - 4)
      }
      return { head, list, centre: rect(leftW + 1, 37, centreW, H - 37), rel: relB, wire: wireB }
    }
    // phone: the boxes are shown whole in the page's scroll
    let y = 0
    let head: R | null = null, list: R | null = null
    if (mode === 2) {
      head = rect(0, 0, W, 71)
      const listH = 22 + 4 * 51 + 26
      list = rect(0, 71, W, listH)
      y = 71 + listH + 1
    } else { head = null; list = null }
    const c = rect(0, y, centreW, cv.geo.height); y += cv.geo.height + 4
    const r = rect(0, y, centreW, releasesPreferred(rel.length)); y += r.h + 2
    const w = rect(0, y, centreW, Math.max(130, wl.height))
    return { head, list, centre: c, rel: r, wire: w }
  }
  const B = W > 0 ? boxes() : null

  // ---- scrolls and hovers
  const listRef = useRef<(() => void) | null>(null), centreRef = useRef<(() => void) | null>(null), relRef = useRef<(() => void) | null>(null), wireRef = useRef<(() => void) | null>(null)
  const listS = useRef(new Smooth(() => listRef.current?.())), centreS = useRef(new Smooth(() => { cv.scroll = centreS.current.value; centreRef.current?.() }))
  const relS = useRef(new Smooth(() => relRef.current?.())), wireS = useRef(new Smooth(() => wireRef.current?.()))
  const pass = mode !== 0
  if (B) {
    listS.current.setMax(B.list ? ys[ys.length - 1] - B.list.h : 0)
    centreS.current.setMax(pass ? 0 : cv.geo.height - B.centre.h); cv.scroll = centreS.current.value; cv.viewH = B.centre.h
    relS.current.setMax(pass ? 0 : 33 + Math.max(1, rel.length) * 52 - B.rel.h)
    wireS.current.setMax(pass ? 0 : wl.height - B.wire.h)
  }
  // finger scrolling (Qt: every SmoothScroll is a scroll area, given a QScroller on touch screens): kinetic, no overshoot,
  // a tap still picks; a box shown whole in the phone's page scroll leaves the finger to the page
  const finger = (s: Smooth, on = true): Scroller | null => (on ? { get: () => s.value, set: (v) => s.set(v), max: () => s.max } : null)
  // the timeline (plot and the hours under it): a finger there slides the cursor instead of scrolling (in the phone's page
  // scroll: a sideways drag slides it, a vertical swipe scrolls the page)
  const onTimeline = (x: number, y: number) => { const p = cv.geo.plot; return inR(rect(p.x - 4, p.y - 4, p.w + 8, p.h + 68), x, y + cv.scroll) }
  const [headHover, setHeadHover] = useState(-1)
  const [listHover, setListHover] = useState(-1)
  const [wireHover, setWireHover] = useState(-1)
  const [, setCentreTick] = useState(0)
  useEffect(() => { listS.current.set(0) }, [tab])
  useEffect(() => { relS.current.set(0); wireS.current.set(0); setWireHover(-1) }, [sel ? winKey(sel) : ''])

  // ---- test hooks (5 s after the first show)
  useEffect(() => {
    if (!active) return
    const ms = Number(hook('DW_RECAP_HOOK_MS') ?? 5000)
    const h = setTimeout(() => {
      const pick = hook('DW_RECAP_PICK')
      if (pick != null && windows[Number(pick)]) setSel(windows[Number(pick)])
      const tr = hook('DW_RECAP_TRACE')
      if (tr != null) { cv.setTraced(Number(tr)); centreRef.current?.() }
      const sc = hook('DW_RECAP_SCROLL')
      if (sc != null) centreS.current.scrollBy(Number(sc))
      const hv = hook('DW_RECAP_HOVER')
      if (hv != null) setTimeout(() => { cv.hoverX = Number(hv); centreRef.current?.() }, 400)
    }, ms)
    return () => clearTimeout(h)
  }, [active, windows.length > 0])

  const select = (w: Window) => setSel(w)
  const utcLabel = offsetLabel(Date.now())
  const repaintAll = () => { listRef.current?.(); centreRef.current?.(); relRef.current?.() }

  const els = (b: Boxes) => <>
    {b.head ? <Ticker ms={530}>{() => { const blink = blinkNow(); return <Painted box={b.head!} deps={[tab, headHover, blink, rev, fontRev]} paint={(g, w, h) => paintHead(g, w, h, tab, headHover, blink)}
      onMove={(x, y) => setHeadHover(y >= 37 ? (x < b.head!.w / 2 ? 0 : 1) : -1)} onLeave={() => setHeadHover(-1)}
      cursor={(_x, y) => (y >= 37 ? 'pointer' : 'default')}
      onDown={(x, y) => { if (y < 37) return; const tb = x < b.head!.w / 2 ? 0 : 1; if (tb !== tab) setTab(tb) }} /> }}</Ticker> : null}
    {b.list ? <Painted box={b.list} handle={listRef} deps={[rows, sel ? winKey(sel) : '', listHover, rev, fontRev]}
      paint={(g, w, h) => paintList(g, w, h, rows, ys, sel ? winKey(sel) : '', listHover, listS.current.value, repaintAll)}
      onMove={(_x, y) => { const r = rowAt(ys, rows, y + listS.current.value); const hv = r >= 0 && !rows[r].header ? r : -1; if (hv !== listHover) setListHover(hv) }}
      onLeave={() => setListHover(-1)}
      cursor={(_x, y) => { const r = rowAt(ys, rows, y + listS.current.value); return r >= 0 && !rows[r].header ? 'pointer' : 'default' }}
      onDown={(_x, y) => { const r = rowAt(ys, rows, y + listS.current.value); if (r >= 0 && !rows[r].header) select(rows[r].w!) }}
      onWheel={(_x, _y, dy) => listS.current.wheel(dy, false)} finger={finger(listS.current)}
      tip={(_x, y) => {
        const r = rowAt(ys, rows, y + listS.current.value)
        if (r < 0 || rows[r].header) return ''
        const tx = rows[r].w!.week ? 10 : 37
        const g = measureCtx()
        g.font = `400 10px "JetBrains Mono"`
        return g.measureText(rows[r].line2).width > b.list!.w - tx - 80 ? rows[r].line2 : ''
      }} /> : null}
    <Painted box={b.centre} handle={centreRef} deps={[(cv as any)._key, rev, fontRev, b.centre.w, b.centre.h]}
      paint={(g, w, h) => cv.paint(g, w, h, () => centreRef.current?.())}
      onMove={(x, y) => {
        const py = y + cv.scroll
        const p = cv.geo.plot
        const hx = inR(rect(p.x - 4, p.y - 4, p.w + 8, p.h + 68), x, py) ? Math.floor(x) : -1
        if (hx !== cv.hoverX) { cv.hoverX = hx; centreRef.current?.() }
      }}
      onLeave={() => { if (cv.hoverX >= 0) { cv.hoverX = -1; centreRef.current?.() } }}
      cursor={(x, y) => {
        const py = y + cv.scroll, gg = cv.geo
        return inR(gg.en, x, py) || inR(gg.fr, x, py) || gg.chips.some((r) => inR(r, x, py)) || gg.cards.some((r) => inR(r, x, py)) ? 'pointer' : 'default'
      }}
      onDown={(x, y) => {
        const py = y + cv.scroll, gg = cv.geo
        if (inR(gg.en, x, py) && lang !== 'EN') { setLang('EN'); return }   // session only
        if (inR(gg.fr, x, py) && lang !== 'FR') { setLang('FR'); return }
        const ch = cv.chipAssets()
        const k = gg.chips.findIndex((r) => inR(r, x, py))
        if (k >= 0) { cv.setTraced(ch[k]); setCentreTick((n) => n + 1); centreRef.current?.(); return }
        const c = gg.cards.findIndex((r) => inR(r, x, py))
        if (c >= 0 && Number.isFinite(cv.st[c]?.chg)) { cv.setTraced(c); centreRef.current?.() }
      }}
      onWheel={(_x, _y, dy) => centreS.current.wheel(dy, pass)}
      finger={finger(centreS.current, !pass) && { ...finger(centreS.current)!, mouseAt: onTimeline }} touch={{ pan: 'y' }} />
    <Painted box={b.rel} handle={relRef} deps={[rel, connected, rev, fontRev, utcLabel]}
      paint={(g, w, h) => paintReleases(g, w, h, rel, connected, relS.current.value, utcLabel, () => relRef.current?.())}
      onWheel={(_x, _y, dy) => relS.current.wheel(dy, pass)} finger={finger(relS.current, !pass)}
      tip={(_x, y) => releasesTip(rel, y, relS.current.value)} />
    <Painted box={b.wire} handle={wireRef} deps={[heads, wl, emptyWire, wireHover, rev, fontRev]}
      paint={(g, w, h) => paintWireBox(g, w, h, heads, wl, emptyWire, wireHover, wireS.current.value)}
      onMove={(_x, y) => { const r = y < 36 ? -1 : wireRowAt(wl.ys, heads.length, y + wireS.current.value); if (r !== wireHover) setWireHover(r) }}
      onLeave={() => setWireHover(-1)}
      cursor={(_x, y) => { const r = y < 36 ? -1 : wireRowAt(wl.ys, heads.length, y + wireS.current.value); return r >= 0 && heads[r].url ? 'pointer' : 'default' }}
      onDown={(_x, y) => { const r = y < 36 ? -1 : wireRowAt(wl.ys, heads.length, y + wireS.current.value); if (r >= 0 && heads[r].url) openWebLink(heads[r].url) }}
      onWheel={(_x, _y, dy) => wireS.current.wheel(dy, pass)} finger={finger(wireS.current, !pass)}
      tip={(_x, y) => { const r = y < 36 ? -1 : wireRowAt(wl.ys, heads.length, y + wireS.current.value); return r >= 0 ? `${heads[r].source} · ${fmtAt(heads[r].t, 'ddd d MMM HH:mm:ss')}\n${heads[r].text}` : '' }} />
  </>

  const sepLines = B && mode !== 2 ? <>
    <div style={{ position: 'absolute', left: leftW, top: 37, width: 1, bottom: 0, background: M('#110f0b') }} />
    {mode === 0 && rightW ? <div style={{ position: 'absolute', left: W - rightW - 1, top: 37, width: 1, bottom: 0, background: M('#181714') }} /> : null}
    {mode === 0 && !rightW ? <div style={{ position: 'absolute', left: 0, top: B.rel.y - 2, width: leftW, height: 1, background: M('#3a3214') }} /> : null}
  </> : null

  return (
    <div ref={pageRef} className="gl-page" style={{ background: M('#050402') }}>
      {B && mode === 0 ? <>{sepLines}{els(B)}</> : null}
      {B && mode === 1 ? <>
        {sepLines}
        <Ticker ms={530}>{() => { const blink = blinkNow(); return <Painted box={rect(0, 37, leftW, 71)} deps={[tab, headHover, blink, rev, fontRev]} paint={(g, w, h) => paintHead(g, w, h, tab, headHover, blink)}
          onMove={(x, y) => setHeadHover(y >= 37 ? (x < leftW / 2 ? 0 : 1) : -1)} onLeave={() => setHeadHover(-1)}
          onDown={(x, y) => { if (y < 37) return; const tb = x < leftW / 2 ? 0 : 1; if (tb !== tab) setTab(tb) }} /> }}</Ticker>
        <Painted box={rect(0, 108, leftW, H - 108)} handle={listRef} deps={[rows, sel ? winKey(sel) : '', listHover, rev, fontRev]}
          paint={(g, w, h) => paintList(g, w, h, rows, ys, sel ? winKey(sel) : '', listHover, listS.current.value, repaintAll)}
          onMove={(_x, y) => { const r = rowAt(ys, rows, y + listS.current.value); const hv = r >= 0 && !rows[r].header ? r : -1; if (hv !== listHover) setListHover(hv) }}
          onLeave={() => setListHover(-1)}
          onDown={(_x, y) => { const r = rowAt(ys, rows, y + listS.current.value); if (r >= 0 && !rows[r].header) select(rows[r].w!) }}
          onWheel={(_x, _y, dy) => { listS.current.setMax(ys[ys.length - 1] - (H - 108)); return listS.current.wheel(dy, false) }}
          finger={finger(listS.current)} />
        <PageScroll top={37} left={leftW + 1} width={W - leftW - 1} contentHeight={() => B.wire.y + B.wire.h}
          contentStyle={{ background: M('#050402') }}>{() => <>
            <div style={{ position: 'absolute', left: 0, right: 0, top: B.rel.y - 3, height: 1, background: M('#3a3214') }} />
            {els({ ...B, head: null, list: null })}</>}</PageScroll>
      </> : null}
      {B && mode === 2 ? <PageScroll top={37} contentHeight={() => B.wire.y + B.wire.h} contentStyle={{ background: M('#050402') }}>{() => <>
        <div style={{ position: 'absolute', left: 0, right: 0, top: B.list!.y + B.list!.h, height: 1, background: M('#3a3214') }} />
        <div style={{ position: 'absolute', left: 0, right: 0, top: B.rel.y - 3, height: 1, background: M('#3a3214') }} />
        {els(B)}</>}</PageScroll> : null}
      <Ticker ms={530}>{() => { const blink = blinkNow(); return <Painted box={rect(0, 0, W, 37)} deps={[blink, rev, fontRev, utcLabel, W]} paint={(g, w) => paintStrip(g, w, blink, utcLabel, compact(w))}
        tip={() => stripTip(measureCtx(), W, utcLabel)} /> }}</Ticker>
    </div>
  )
}
