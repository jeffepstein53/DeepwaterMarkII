// News › News Feed ("MARKET WIRE", port of the Qt app's src/pages/news/feed): source chips, headline ticker, lead story,
// topic filters, cards (each with its story's picture: the feed's, else its page's og:image), LATEST HEADLINES newest
// first or by impact (setting news.feed.headlinesSort); a story opens the reader (the article read from its page, the
// automated read on demand).
// Page hooks (URL ?K=V or env): DW_FEED_TOPIC=<top-impact|central-bank|inflation|employment|gdp|pmi|retail-sales|earnings>,
// DW_FEED_LANG=<en|fr>, DW_FEED_HOVER=<card index>, DW_FEED_OPEN=<card index|lead|src:<id>>, DW_FEED_READER_SCROLL=<px>,
// DW_FEED_FIND=<word>.
import { useCallback, useEffect, useId, useRef, useState } from 'react'
import { hook, useAnimationFrame, useEvent, useInterval, usePageActive } from '../../../core/page'
import { map, useThemeRevision, alpha } from '../../../core/theme'
import { feedStories, feedSetActive, translateState, type Story, type TranslateState } from '../../../api/news'
import { PopupMenu, type MenuItem } from '../../positioning/kit/kit'
import { Canvas, useWidget, useSize, compact } from '../kit/painted'
import { NewsFooter } from '../kit/footer'
import { FeedState, tn, timeOf, sourceLabel, TOPIC_BITS } from './state'
import { WireHeader, Ticker, HeadlinesPanel, Column } from './widgets'
import { ReaderView } from './Reader'
import '../news.css'

const TOPIC_HOOK: Record<string, number> = { 'top-impact': 0, 'central-bank': 1, inflation: 2, employment: 4, gdp: 8, pmi: 16, 'retail-sales': 32, earnings: 64 }

export default function FeedPage() {
  useThemeRevision()
  const active = usePageActive()
  const owner = 'news/news-feed#' + useId()
  const stRef = useRef<FeedState | null>(null)
  if (!stRef.current) { stRef.current = new FeedState(); const l = hook('DW_FEED_LANG'); if (l) stRef.current.fr = l === 'fr' }
  const st = stRef.current
  const header = useWidget(() => new WireHeader(st))
  const ticker = useWidget(() => new Ticker(st))
  const column = useWidget(() => new Column(st))
  const headlines = useWidget(() => new HeadlinesPanel(st))
  const footer = useWidget(() => new NewsFooter())
  const [root, W, H] = useSize<HTMLDivElement>()
  const [reading, setReading] = useState<Story | null>(null)
  const [search, setSearch] = useState('')
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null)
  const [, bump] = useState(0)
  const dirty = useRef(true)
  const shownOff = useRef('')
  const hooksDone = useRef(false)
  const readerHooks = useRef<{ scroll?: number; find?: string }>({})

  const refresh = useCallback(() => {
    const snap = st.snap
    if (!snap) return
    const list = st.filtered()
    header.count = list.length
    const last = snap.lastRefresh ? Date.parse(snap.lastRefresh) : 0
    header.live = !!last && Date.now() - last < 20 * 60e3
    footer.setTime(snap.lastRefresh)
    const offKey = [...st.sourcesOff].sort().join(',')
    if (dirty.current || offKey !== shownOff.current) {
      const all = st.visibleSources()
      ticker.setStories(all)
      headlines.setStories(all)
      column.headlines.setStories(all)
      dirty.current = false; shownOff.current = offKey
    }
    const tags = st.topic >= 0
    let lead = -1
    if (st.topic === 0) lead = list.length ? 0 : -1
    else {
      let best = -1
      const now = Date.now()
      for (const hours of [6, 24, 96]) {
        for (let i = 0; i < list.length; i++) {
          const s = list[i]
          const age = (now - timeOf(s)) / 1000
          if (age > hours * 3600) break
          const macro = (s.topics & (1 | 2 | 4 | 8)) !== 0
          const sc = s.score * 2 + (macro ? 3 : 0) + Math.min(s.market, 4) + (s.image ? 6 : 0) - age / 3600 / (hours / 3)
          if (s.score === 0 && s.market === 0) continue
          if (sc > best) { best = sc; lead = i }
        }
        if (lead >= 0) break
      }
    }
    if (lead < 0 && list.length) lead = 0
    const rest: Story[] = []
    for (let i = 0; i < list.length && rest.length < 120; i++) if (i !== lead) rest.push(list[i])
    column.setContent(lead >= 0 ? list[lead] : null, rest, tags)
    header.update()
    if (st.fr) {
      const want = [...list.slice(0, 40).map((s) => s.title), ...st.visibleSources().slice(0, 24).map((s) => s.title)]
      for (const s of st.visibleSources()) if (s.impact !== 0 && want.length < 140) want.push(s.title)
      st.request(want)
    }
    bump((n) => n + 1)
  }, [st, header, footer, ticker, headlines, column])

  const load = useCallback(() => { feedStories().then((s) => { st.setSnapshot(s); dirty.current = true; refresh() }).catch(() => {}) }, [st, refresh])
  const coalesce = useRef(0)
  useEvent('feed', () => { clearTimeout(coalesce.current); coalesce.current = window.setTimeout(load, 120) })
  useEffect(() => { load(); translateState().then((t) => { st.tr = t; st.emit('text'); refresh() }).catch(() => {}) }, [load, st, refresh])
  // the translator started, failed or has no French pack (Qt Translate::stateChanged), or translations arrived
  useEvent<TranslateState>('translate', (t) => {
    const was = st.usable()
    st.tr = t
    st.emit('text')
    st.pull()
    if (!was && st.usable()) refresh()
  })
  useEffect(() => { feedSetActive(owner, active).catch(() => {}); if (active) load() }, [active, owner, load])
  useEffect(() => () => { feedSetActive(owner, false).catch(() => {}) }, [owner])

  useEffect(() => {
    const a = st.on('changed', () => {
      refresh()
      if (compact(column.w)) column.scroll.set(Math.min(column.scroll.pos, column.filterY - 8)); else column.scroll.set(0)
    })
    const b = st.on('text', () => { header.update(); ticker.rebuild(); headlines.relayout(); headlines.update(); column.retext() })
    const c = st.on('queue', () => column.update())
    // LATEST / IMPACT: the headlines sorted again (the panel, and the column's on a phone)
    const d = st.on('headlines', () => { const all = st.visibleSources(); headlines.setStories(all); column.headlines.setStories(all); column.layout() })
    st.onOpen = (id) => {
      const s = st.find(id)
      if (!s) return
      st.addToQueue(id)
      setReading(s)
    }
    return () => { a(); b(); c(); d() }
  }, [st, refresh, header, ticker, headlines, column])

  header.onMore = (x, y, ids) => {
    const r = root.current?.getBoundingClientRect()
    setMenu({ x: (r?.left ?? 0) + x, y: (r?.top ?? 0) + y, items: st.sources().filter((s) => ids.includes(s.id)).map((s) => ({
      label: sourceLabel(s.name), checked: !st.sourcesOff.has(s.id),
      onPick: () => { if (st.sourcesOff.has(s.id)) st.sourcesOff.delete(s.id); else st.sourcesOff.add(s.id); st.save(); st.emit('changed'); header.update() },
    })) })
  }
  column.onScroll = () => bump((n) => n + 1)
  useInterval(() => header.update(), 1000)
  const lastT = useRef(0)
  useAnimationFrame((t) => { const dt = lastT.current ? t - lastT.current : 33; lastT.current = t; ticker.step(dt) }, 30, !reading)
  useEffect(() => { if (!active) lastT.current = 0 }, [active])

  // hooks (once the first stories are in)
  useEffect(() => {
    if (hooksDone.current || !st.snap?.stories.length) return
    hooksDone.current = true
    setTimeout(() => {
      const tp = hook('DW_FEED_TOPIC')
      if (tp && tp in TOPIC_HOOK) st.setTopic(TOPIC_HOOK[tp])
      const hv = hook('DW_FEED_HOVER')
      if (hv) setTimeout(() => column.hoverAt(500, column.cardsY - column.scroll.pos + 40 + +hv * 95), 300)
      const op = hook('DW_FEED_OPEN')
      if (op) setTimeout(() => {
        const list = st.filtered()
        if (!list.length) return
        let i = op === 'lead' ? 0 : Math.min(+op + 1, list.length - 1)
        if (op.startsWith('src:')) {
          // the source's first story with its text in the feed, else its first (read from its page)
          const of = (s: { sourceId: string }) => s.sourceId === op.slice(4)
          const k = list.findIndex((s) => of(s) && s.contentHtml)
          i = k >= 0 ? k : list.findIndex(of)
          if (i < 0) i = 0
        }
        const sc = hook('DW_FEED_READER_SCROLL'), fd = hook('DW_FEED_FIND')
        readerHooks.current = { scroll: sc ? +sc : undefined, find: fd ?? undefined }
        st.onOpen(list[Number.isFinite(i) ? i : 0].id)
      }, 400)
    }, 200)
  })

  // ------------------------------------------------------------------------------------------------ layout
  const phone = compact(W)
  const hw = Math.max(280, Math.min(440, Math.round(W * 0.204)))
  const mainW = Math.max(200, W - hw - 35)
  column.isPagePhone = phone
  column.viewH = phone ? 0 : H - 86 - 31
  const headH = phone ? 85 : 41
  const colRect = phone ? { x: 0, y: headH + 37 + 6, w: W, h: Math.max(0, H - headH - 43 - 31) } : { x: 10, y: 86, w: mainW, h: H - 86 - 31 }
  const sr = column.searchRect()
  const searchVisible = sr.y + sr.h > 0 && sr.y < colRect.h
  void TOPIC_BITS
  if (reading) return (
    <div ref={root} className="nw-page">
      <ReaderView st={st} story={reading} onBack={() => { setReading(null); refresh() }} onOpen={(id) => st.onOpen(id)} hooks={readerHooks.current} />
    </div>
  )
  return (
    <div ref={root} className="nw-page" style={{ background: map('#040302') }}>
      {W > 0 && H > 0 ? <>
        <Canvas widget={header} style={{ position: 'absolute', left: 0, top: 0, width: W, height: headH }} />
        <Canvas widget={ticker} style={{ position: 'absolute', left: 0, top: headH, width: W, height: 37 }} />
        <div style={{ position: 'absolute', left: colRect.x, top: colRect.y, width: colRect.w, height: colRect.h, overflow: 'hidden' }}>
          <Canvas widget={column} style={{ width: '100%', height: '100%' }} />
          {searchVisible ? <input className="nw-search cond" style={{ left: sr.x, top: sr.y, width: sr.w, height: sr.h, color: map('#e8e3d6'), '--ph': alpha(map('#e8e3d6'), 128), '--sel': map('#4a3f10') } as React.CSSProperties}
            placeholder={tn('Search headlines...')} value={search} spellCheck={false}
            onChange={(e) => { setSearch(e.target.value); st.search = e.target.value.trim(); st.emit('changed') }} /> : null}
        </div>
        {!phone ? <Canvas widget={headlines} style={{ position: 'absolute', left: W - hw - 7, top: 86, width: hw, height: H - 86 }} /> : null}
        <Canvas widget={footer} style={{ position: 'absolute', left: 0, top: H - 31, width: phone ? W : W - hw - 16, height: 31 }} />
      </> : null}
      {menu ? <PopupMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => setMenu(null)} /> : null}
    </div>
  )
}
