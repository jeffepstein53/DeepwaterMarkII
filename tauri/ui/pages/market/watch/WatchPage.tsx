// Market › Markets Watch (port of the Qt app's src/pages/market/watch): every market of the catalogue in category columns,
// live (QuoteHub, 20 s), with search, category filter, "today" summary cards, change period 1D / 1W / 1M and ordering.
// A row click opens the instrument sheet over the list.
// Settings: market.markets-watch.category (0 all, 1…6 a category, 7 the watchlist) / .period / .order; market.watchlist
// (kit/watchlist: the ☆ of each row, shared with the Technical Heatmap).
// Hooks: DW_WATCH_SHEET=<symbol> opens the sheet, DW_WATCH_SCROLL=<px> scrolls it, DW_WATCH_HOVER=x,y puts the chart
// crosshair (chart-relative), DW_WATCH_STATE="cat,period,order,search", DW_WATCH_LOADING=1 freezes the sheet loading.
import { useEffect, useMemo, useRef, useState } from 'react'
import { PageContext, hook, usePage } from '../../../core/page'
import { useQuotes } from '../../../core/quotes'
import { useSetting } from '../../../core/settings'
import { useThemeRevision, isDark } from '../../../core/theme'
import { locale } from '../../../core/i18n'
import { pct, num } from '../../../core/format'
import { useSize, compact as isCompact } from '../kit/Painted'
import { M, tc } from '../kit/qp'
import { useCatalogue, find, marketLabel, categoryLabel, wt } from './common'
import { ensure as ensureHistory, closeOnOrBefore, onHistory } from './history'
import { HeroHeader, heroHeight, SearchBox, CategoryPills, pillRects, Segmented, segWidth, StatCard, MarketPanel, panelHeight, type Row, type StatData } from './list'
import { InstrumentSheet } from './InstrumentSheet'
import { useWatchlist, toggleWatch } from '../kit/watchlist'
import '../market.css'

const HEADS: [string, string[]][] = [
  ['Forex', ['EURUSD', 'GBPUSD', 'USDJPY', 'USDCHF', 'USDCAD', 'AUDUSD', 'NZDUSD', 'EURGBP', 'EURJPY', 'EURCHF', 'EURAUD', 'EURCAD', 'EURNZD', 'GBPJPY', 'GBPCHF',
    'GBPAUD', 'AUDJPY', 'GBPCAD', 'GBPNZD', 'AUDNZD', 'AUDCAD', 'AUDCHF', 'NZDJPY', 'NZDCAD', 'NZDCHF', 'CADJPY', 'CADCHF', 'CHFJPY']],
  ['Index', ['SPX', 'NDX', 'DOW', 'DAX', 'FTSE', 'VIX', 'NIKKEI', 'HSI', 'CAC', 'RUT', 'DXY', 'STOXX50', 'NASDAQ', 'ASX200', 'SSEC', 'KOSPI', 'SENSEX']],
  ['Commodity', ['XAUUSD', 'XAGUSD', 'WTI', 'BRENT', 'NATGAS', 'COPPER', 'XPTUSD', 'XPDUSD', 'CORN', 'WHEAT', 'SOYBEAN', 'SUGAR', 'COFFEE', 'COCOA', 'HEATOIL', 'GASOLINE']],
  ['Stock', ['AAPL', 'MSFT', 'GOOGL', 'AMZN', 'NVDA', 'META', 'TSLA', 'BRK.B', 'JPM', 'V', 'MA']],
  ['Crypto', ['BTCUSD', 'ETHUSD', 'SOLUSD', 'XRPUSD', 'BNBUSD', 'ADAUSD', 'DOGEUSD', 'DOTUSD', 'LINKUSD', 'AVAXUSD', 'LTCUSD']],
  ['Bond', []],
]
const PERIOD_WORDS = ['TODAY', '1 WEEK', '1 MONTH'], PERIOD_COLS = ['1D', '1W', '1M']
const columnsFor = (W: number) => (W < 1180 ? 3 : W < 1500 ? 4 : W < 1800 ? 5 : W < 2300 ? 6 : W < 3000 ? 7 : 8)
const clampI = (v: unknown, a: number, b: number) => Math.max(a, Math.min(b, Number(v) || 0))

function isoDay(d: Date) { return d.toISOString().slice(0, 10) }
function minusDays(day: string, n: number) { const d = new Date(day + 'T00:00:00Z'); d.setUTCDate(d.getUTCDate() - n); return isoDay(d) }
function minusMonth(day: string) {   // QDate::addMonths(-1): the day clamped to the month's length
  const [y, m, dd] = day.split('-').map(Number)
  const ny = m === 1 ? y - 1 : y, nm = m === 1 ? 12 : m - 1
  const last = new Date(Date.UTC(ny, nm, 0)).getUTCDate()
  return isoDay(new Date(Date.UTC(ny, nm - 1, Math.min(dd, last))))
}
/** "Sun 22 Nov 2026" / "dim. 22 nov. 2026" (Qt "ddd dd MMM yyyy") */
export function longDay(day: string) {
  const d = new Date(day + 'T12:00:00Z')
  const p = (o: Intl.DateTimeFormatOptions) => new Intl.DateTimeFormat(locale(), { ...o, timeZone: 'UTC' }).format(d)
  return `${p({ weekday: 'short' })} ${String(d.getUTCDate()).padStart(2, '0')} ${p({ month: 'short' })} ${d.getUTCFullYear()}`
}

export default function WatchPage() {
  useThemeRevision()
  const cat = useCatalogue()
  const page = usePage()
  const [sheet, setSheet] = useState<string | null>(null)
  const hooked = useRef(false)
  useEffect(() => {
    if (hooked.current || !cat.length) return
    hooked.current = true
    const s = hook('DW_WATCH_SHEET')
    if (s) setSheet(s.toUpperCase())
  }, [cat])
  return (
    <div className="mk-page" style={{ background: M('#040302') }}>
      {/* the board's quotes are polled only while the list is on screen (the sheet open = inactive, as the Qt page) */}
      <PageContext.Provider value={{ id: page.id, active: page.active && !sheet, focused: page.focused && !sheet }}>
        <Board hidden={!!sheet} onOpen={setSheet} />
      </PageContext.Provider>
      {sheet ? <InstrumentSheet symbol={sheet} onClose={() => setSheet(null)} /> : null}
    </div>
  )
}

function Board({ hidden, onOpen }: { hidden: boolean; onOpen: (s: string) => void }) {
  const cat = useCatalogue()
  const page = usePage()
  const sheet = hidden
  const [catI, setCat] = useSetting<number>('market.markets-watch.category', 0)
  const [perI, setPer] = useSetting<number>('market.markets-watch.period', 0)
  const [ordI, setOrd] = useSetting<number>('market.markets-watch.order', 0)
  // 0 all, 1…6 a category, 7 the watchlist (kit/watchlist: the markets starred here or in the Technical Heatmap)
  const c = clampI(catI, 0, 7), per = clampI(perI, 0, 2), ord = clampI(ordI, 0, 2)
  const watched = useWatchlist()
  const WL = 7
  const many = c === 0 || c === WL   // several panels, laid out together
  const [search, setSearch] = useState('')
  const inputRef = useRef<HTMLInputElement>(null)
  const scrollRef = useRef<HTMLDivElement>(null)
  const [rootRef, VW, VH] = useSize<HTMLDivElement>()
  const [, bump] = useState(0)

  const lists = useMemo(() => HEADS.map(([category, head]) => {
    const out = head.filter((s) => find(s)?.category === category)
    for (const i of cat) if (i.category === category && !out.includes(i.symbol)) out.push(i.symbol)
    return out
  }), [cat])
  const all = useMemo(() => lists.flat(), [lists])
  const quotes = useQuotes(all)

  useEffect(() => onHistory(() => bump((n) => n + 1)), [])
  useEffect(() => { if (per > 0 && all.length && page.active && !sheet) ensureHistory(all) }, [per, all, page.active, sheet, quotes])

  // test hooks
  const hooked = useRef(false)
  useEffect(() => {
    if (hooked.current || !cat.length) return
    hooked.current = true
    const st = hook('DW_WATCH_STATE')
    if (st) {
      const f = st.split(',')
      if (f.length > 0) setCat(Number(f[0]))
      if (f.length > 1) setPer(Number(f[1]))
      if (f.length > 2) setOrd(Number(f[2]))
      if (f.length > 3) setSearch(f[3])
    }
  }, [cat])

  // "/" focuses the search while the list is shown
  useEffect(() => {
    if (!page.focused || sheet) return
    const f = (e: KeyboardEvent) => {
      const a = document.activeElement
      if (e.key === '/' && !(a instanceof HTMLInputElement || a instanceof HTMLTextAreaElement)) { e.preventDefault(); inputRef.current?.focus(); inputRef.current?.select() }
    }
    window.addEventListener('keydown', f)
    return () => window.removeEventListener('keydown', f)
  }, [page.focused, sheet])

  // ------------------------------------------------------------------ rows, counts, cards
  const changeOf = (s: string): [number | null, string] => {
    const q = quotes.get(s.toUpperCase())
    const valid = q && q.price != null && Number.isFinite(q.price)
    if (per === 0) return [valid ? q!.changePct : null, '']
    if (!valid) return [null, '']
    const anchor = q!.time > 0 ? isoDay(new Date(q!.time * 1000)) : isoDay(new Date())
    const target = per === 1 ? minusDays(anchor, 7) : minusMonth(anchor)
    const ref = closeOnOrBefore(s, target)
    if (!ref || !Number.isFinite(ref.close) || ref.close === 0) return [null, '']
    const dec = find(s)?.decimals ?? 2
    return [(q!.price! / ref.close - 1) * 100, wt('%1 change: last %2 vs close of %3 (%4)', wt(PERIOD_COLS[per]), num(q!.price, dec), longDay(ref.date), num(ref.close, dec))]
  }
  const q = search.trim().toLowerCase(), qn = q.replace(/\//g, '').replace(/ /g, '')
  const counts = [0, 0, 0, 0, 0, 0, 0, 0]
  const shownAll: Row[] = []
  const rows: Row[][] = lists.map((l, k) => {
    let rs: Row[] = [], found = 0
    for (const s of l) {
      const i = find(s)
      if (!i) continue
      const lab = marketLabel(s).toLowerCase()
      if (q && !(lab.includes(q) || i.name.toLowerCase().includes(q) || i.symbol.toLowerCase().includes(qn) || lab.replace(/\//g, '').includes(qn) || i.yahoo.toLowerCase().includes(q))) continue
      // the pills count every market the search keeps; the watchlist pill, the followed ones
      found++
      const followed = watched.has(s.toUpperCase())
      if (followed) counts[WL]++
      if (c === WL && !followed) continue
      const qt = quotes.get(s.toUpperCase())
      const [chg, tip] = changeOf(s)
      rs.push({ symbol: s, label: marketLabel(s), sub: i.category === 'Stock' ? i.name : '', decimals: i.decimals, last: qt?.price ?? null, chg, chgTip: tip })
    }
    if (ord === 1) rs = stableSort(rs, (a, b) => (!Number.isFinite(a.chg ?? NaN) ? (Number.isFinite(b.chg ?? NaN) ? 1 : 0) : !Number.isFinite(b.chg ?? NaN) ? -1 : b.chg! - a.chg!))
    else if (ord === 2) rs = stableSort(rs, (a, b) => a.label.toLowerCase().localeCompare(b.label.toLowerCase(), 'en'))
    counts[k + 1] = found; counts[0] += found
    if (many || c === k + 1) shownAll.push(...rs)
    return rs
  })
  let up = 0, dn = 0, flat = 0, n = 0, sum = 0
  let best: Row | null = null, worst: Row | null = null
  for (const r of shownAll) {
    if (r.chg == null || !Number.isFinite(r.chg)) continue
    const tx = pct(r.chg)
    if (tx === '0.00%') flat++; else if (r.chg > 0) up++; else dn++
    sum += r.chg; n++
    if (!best || r.chg > best.chg!) best = r
    if (!worst || r.chg < worst.chg!) worst = r
  }
  const nameOf = (r: Row) => { const i = find(r.symbol); if (!i) return r.label; return i.name.toLowerCase() === r.label.toLowerCase() ? categoryLabel(i.category) : i.name }
  const cards: StatData[] = n ? [{ has: true, up, down: dn, flat }, { has: true, pct: sum / n, n }, { has: true, sym: best!.label, name: nameOf(best!), pct: best!.chg! },
    { has: true, sym: worst!.label, name: nameOf(worst!), pct: worst!.chg! }] : [0, 1, 2, 3].map(() => ({ has: false }))

  // ------------------------------------------------------------------ layout
  const phone = isCompact(VW)
  const pillLabels = [wt('ALL'), wt('FOREX'), wt('INDICES'), wt('COMMODITIES'), wt('STOCKS'), wt('CRYPTO'), wt('BONDS'), wt('WATCHLIST')]
  const titles = [wt('FOREX'), wt('INDICES'), tc('watch', 'COMMODITIES', 'panel title'), wt('STOCKS'), wt('CRYPTO'), wt('BONDS')]
  const periodItems = PERIOD_COLS.map((p) => wt(p)), orderItems = [wt('DEFAULT'), wt('PERFORMANCE'), wt('A-Z')]
  const tall = phone
  const segPW = segWidth(wt('CHANGE OVER'), periodItems, tall), segOW = segWidth(wt('ORDER'), orderItems, tall)
  type Box = [number, number, number, number]
  const lay = useMemo(() => {
    const out: { hero: Box; heroCompact: boolean; search: Box; pills: Box; cards: Box[]; period: Box; order: Box; panels: (Box & { cols?: number } | null)[]; colsOf: number[]; height: number; note: Box | null } =
      { hero: [0, 0, 0, 0], heroCompact: false, search: [0, 0, 0, 0], pills: [0, 0, 0, 0], cards: [], period: [0, 0, 0, 0], order: [0, 0, 0, 0], panels: [], colsOf: [1, 1, 1, 1, 1, 1], height: 0, note: null }
    if (!VW) return out
    const P = 6
    // the panels shown: every one (ALL), one category, or the categories holding followed markets (WATCHLIST)
    const shown = (k: number) => c === 0 || c === k + 1 || (c === WL && rows[k].length > 0)
    if (phone) {
      const W = VW, m = 12, gap = 10
      out.heroCompact = true
      out.hero = [0, 0, W, heroHeight(true)]
      let y = heroHeight(true) + 8
      out.search = [m, y, W - 2 * m, 44]; y += 44 + gap
      const pr = pillRects(pillLabels, counts, W - 24), ph = pr.length ? Math.floor(pr[pr.length - 1].y + pr[pr.length - 1].h) + 1 : 34
      out.pills = [m, y, W - 2 * m, ph]; y += ph + gap + 2
      const cw = Math.floor((W - 2 * m - 8) / 2)
      for (let i = 0; i < 4; i++) out.cards.push([m + (i % 2) * (cw + 8), y + Math.floor(i / 2) * (81 + 8), i % 2 ? W - 2 * m - cw - 8 : cw, 81])
      y += 2 * 81 + 8 + gap + 2
      out.period = [m, y, Math.min(W - 2 * m, segPW), 36]; y += 36 + 8
      out.order = [m, y, Math.min(W - 2 * m, segOW), 36]; y += 36 + gap + 2
      for (let k = 0; k < P; k++) {
        if (!shown(k)) { out.panels.push(null); continue }
        const h = panelHeight(rows[k].length, k === 3, 1)
        out.panels.push([m, y, W - 2 * m, h]); out.colsOf[k] = 1; y += h + gap
      }
      if (c === WL && !rows.some((l) => l.length)) { out.note = [m, y, W - 2 * m, 110]; y += 110 + gap }
      out.height = y + 14
      return out
    }
    const W = Math.max(600, VW)
    const cpt = VH < 700
    const hh = heroHeight(cpt), sh = cpt ? 38 : 46, dy = cpt ? 126 - hh + 4 + 46 - sh : 0
    out.heroCompact = cpt
    out.hero = [0, 0, W, hh]
    out.search = [21, 137 - (cpt ? 126 - hh + 4 : 0), W - 43, sh]
    const pr = pillRects(pillLabels, counts, 0), pw = pr.length ? Math.floor(pr[pr.length - 1].x + pr[pr.length - 1].w) + 1 : 0
    out.pills = [21, 196 - dy, Math.min(W - 42, pw), 28]
    const cw = (W - 40 - 3 * 7) / 4
    for (let i = 0; i < 4; i++) out.cards.push([Math.floor(20 + i * (cw + 7)), 236 - dy, Math.floor(cw), 81])
    out.period = [20, 330 - dy, segPW, 24]
    out.order = [20 + segPW + 16, 330 - dy, segOW, 24]
    const top = 364 - dy, gap = 8
    let bottom = top
    if (many) {
      const C = columnsFor(W), pw2 = (W - 40 - (C - 1) * gap) / C
      const colX = (k: number) => Math.round(20 + k * (pw2 + gap))
      const place = (span: number[], start?: number[], ys?: number[]) => {
        const h = new Array(C).fill(top)
        for (let k = 0; k < P; k++) {
          if (!shown(k)) continue
          const ph = panelHeight(rows[k].length, k === 3, span[k])
          let best = -1, bestY = Infinity
          for (let cc = 0; cc + span[k] <= C; cc++) { let y = 0; for (let j = cc; j < cc + span[k]; j++) y = Math.max(y, h[j]); if (y < bestY) { bestY = y; best = cc } }
          for (let j = best; j < best + span[k]; j++) h[j] = bestY + ph + gap
          if (start) start[k] = best
          if (ys) ys[k] = bestY
        }
        return Math.max(...h)
      }
      let bestSpan = new Array(P).fill(1)
      if (C >= 6 && c === 0) {
        let bestH = place(bestSpan)
        for (let mask = 1; mask < 8; mask++) {
          const sp = new Array(P).fill(1)
          if (mask & 1) sp[0] = 2
          if (mask & 2) sp[3] = 2
          if (mask & 4) sp[1] = 2
          const h = place(sp)
          if (h < bestH - 20) { bestH = h; bestSpan = sp }
        }
      }
      const start: number[] = [], ys: number[] = []
      place(bestSpan, start, ys)
      for (let k = 0; k < P; k++) {
        if (!shown(k)) { out.panels.push(null); continue }
        const x = colX(start[k]), x2 = colX(start[k] + bestSpan[k]) - gap
        const h = panelHeight(rows[k].length, k === 3, bestSpan[k])
        out.panels.push([x, ys[k], x2 - x, h]); out.colsOf[k] = bestSpan[k]
        bottom = Math.max(bottom, ys[k] + h)
      }
    } else {
      const k = c - 1, perCol = k === 3 ? 340 : 300
      const cols = Math.max(1, Math.min(8, Math.floor((W - 40) / perCol)))
      for (let j = 0; j < P; j++) out.panels.push(null)
      const h = panelHeight(rows[k].length, k === 3, cols)
      out.panels[k] = [20, top, W - 40, h]; out.colsOf[k] = cols
      bottom = top + h
    }
    if (c === WL && !rows.some((l) => l.length)) { out.note = [20, top, W - 40, 90]; bottom = top + 90 }
    out.height = bottom + 24
    return out
  }, [VW, VH, phone, c, rows.map((r) => r.length).join(), counts.join(), segPW, segOW])

  const openSheet = onOpen
  const abs = (b: number[]) => ({ position: 'absolute' as const, left: b[0], top: b[1], width: b[2], height: b[3] })
  const glow = isDark()
  return (
    <>
      <div ref={rootRef} style={{ position: 'absolute', inset: 0, pointerEvents: 'none' }} />
      <div ref={scrollRef} className="mk-scroll" style={{ position: 'absolute', inset: 0, display: sheet ? 'none' : 'block', overflowX: 'hidden' }}>
        <div style={{ position: 'relative', height: lay.height, width: '100%', minWidth: phone ? undefined : 600,
          background: glow ? `radial-gradient(520px 520px at ${0.8125 * 100}% 20px, ${M('#171302')} 0%, ${M('rgba(13,10,2,0.47)')} 50%, ${M('rgba(4,3,2,0)')} 100%) no-repeat` : undefined,
          backgroundSize: glow ? '100% 540px' : undefined }}>
          <div style={abs(lay.hero)}><HeroHeader count={shownAll.length} compact={lay.heroCompact} /></div>
          <div style={abs(lay.search)}>
            <SearchBox value={search} onChange={setSearch} count={cat.length} inputRef={inputRef} onKey={(e) => {
              if (e.key === 'Escape') { setSearch(''); inputRef.current?.blur() }
              else if (e.key === 'Enter' && search.trim()) {
                for (let k = 0; k < 6; k++) if ((many || c === k + 1) && rows[k].length) { openSheet(rows[k][0].symbol); return }
              }
            }} />
          </div>
          <div style={abs(lay.pills)}><CategoryPills labels={pillLabels} counts={counts} current={c} wrapW={phone ? VW - 24 : 0} onChange={(i) => setCat(i)} /></div>
          {lay.cards.map((b, i) => (
            <div key={i} style={abs(b)}><StatCard kind={i as 0} period={wt(PERIOD_WORDS[per])} d={cards[i]} phone={phone} /></div>
          ))}
          <div style={abs(lay.period)}><Segmented label={wt('CHANGE OVER')} items={periodItems} current={per} tall={tall} onChange={(i) => { setPer(i); if (i > 0) ensureHistory(all) }} /></div>
          <div style={abs(lay.order)}><Segmented label={wt('ORDER')} items={orderItems} current={ord} tall={tall} onChange={(i) => setOrd(i)} /></div>
          {lay.panels.map((b, k) => b ? (
            <div key={k} style={abs(b)}>
              <MarketPanel title={titles[k]} tall={k === 3} rows={rows[k]} period={wt(PERIOD_COLS[per])} total={c === WL ? rows[k].length : lists[k].length} cols={lay.colsOf[k]} onOpen={openSheet}
                starred={watched} onStar={toggleWatch} />
            </div>
          ) : null)}
          {lay.note ? (
            <div style={{ ...abs(lay.note), border: `1px solid ${M('#433d22')}`, background: M('#0c0601'), display: 'flex', alignItems: 'center', justifyContent: 'center',
              padding: '0 20px', textAlign: 'center', font: '400 13px var(--mono)', letterSpacing: 0.6, color: M('#87847e') }}>
              {q ? wt('No followed market matches the search.') : wt('Your watchlist is empty: click the ☆ left of a market, here or in the Technical Heatmap, to follow it.')}
            </div>
          ) : null}
        </div>
      </div>
    </>
  )
}

function stableSort<T>(a: T[], cmp: (x: T, y: T) => number): T[] {
  return a.map((v, i) => [v, i] as [T, number]).sort((x, y) => cmp(x[0], y[0]) || x[1] - y[1]).map((x) => x[0])
}

