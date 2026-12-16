// Market › Technical Heatmap (port of the Qt app's src/pages/market/technical): six technical reads per instrument from
// daily candles (all computed by Deepwater: technical.start / technical.state / 'technical' events), KPI strip, category /
// trend / text filters (WATCHLIST: the markets starred with the ☆ of each name, shared with Markets Watch: kit/watchlist),
// sortable table and the selected instrument's signal file.
// Hooks: DW_TH_CATEGORY=<chip>, DW_TH_TREND=<chip>, DW_TH_SEARCH=<text>, DW_TH_CATEGORY_AT=<ms>:<chip>, DW_TH_HOVER=x,y (page
// coordinates over the table, at DW_TH_HOVER_AT ms, default 5000), DW_TH_FILE=<ms> (phones: open the signal file sheet).
import { useEffect, useMemo, useRef, useState } from 'react'
import { hook, useEvent, usePage } from '../../../core/page'
import { useQuotes, type Instrument } from '../../../core/quotes'
import { useThemeRevision } from '../../../core/theme'
import { useSetting } from '../../../core/settings'
import { num } from '../../../core/format'
import { technical, type ScanItem, type ScanState } from '../../../api/analytics'
import { Painted, useSize, compact as isCompact } from '../kit/Painted'
import { M, mono, adv, text, fill, rrect, R } from '../kit/qp'
import { tt, sem, paintBackdrop, TitleStrip, titleRight, Badge, badgeWidth, KpiCard, ChipGroup, chipsWidth, chipsHeight, SearchBox, type Chip } from '../kit/mkit'
import { useCatalogue } from '../watch/common'
import { cell, sortKey } from './cells'
import { HeatTable, tableFullHeight, type HeatRow } from './HeatTable'
import { SignalFile, filePreferredHeight } from './SignalFile'
import { useWatchlist, toggleWatch } from '../kit/watchlist'
import '../market.css'
import { useLinked } from '../../../widgets/links'

const CATS: Instrument['category'][] = ['Forex', 'Commodity', 'Index', 'Stock', 'Crypto', 'Bond']
const WL = 7   // the category chip of the watchlist
const TTL = 30 * 60 * 1000
let lastScan = 0
const displayName = (i: Instrument) => (i.category === 'Forex' ? `${i.base}/${i.quote}` : i.category === 'Crypto' && i.symbol.endsWith('USD') ? i.symbol.slice(0, -3) + '/USD' : i.name)
const shortId = (i: Instrument) => (i.category === 'Crypto' && i.symbol.endsWith('USD') ? i.symbol.slice(0, -3) : i.symbol)

export default function TechnicalHeatmapPage() {
  useThemeRevision()
  const page = usePage()
  const cat = useCatalogue()
  const [scan, setScan] = useState<ScanState | null>(null)
  // 0 all, 1…6 a category, 7 the watchlist (kit/watchlist: the markets starred here or in Markets Watch)
  // both filters are remembered (and carried by Options › Presets); DW_TH_CATEGORY / DW_TH_TREND override them
  const [catSaved, setCatI] = useSetting<number>('market.technical.category', 0)
  const [trendSaved, setTrend] = useSetting<number>('market.technical.trend', 0)
  const catHook = hook('DW_TH_CATEGORY'), trendHook = hook('DW_TH_TREND')
  const [hooked, setHooked] = useState(catHook != null || trendHook != null)
  const catI = Math.max(0, Math.min(7, Number(hooked && catHook != null ? catHook : catSaved) || 0))
  const trend = Math.max(0, Math.min(2, Number(hooked && trendHook != null ? trendHook : trendSaved) || 0))
  const watched = useWatchlist(), watchKey = [...watched].join(',')
  const [search, setSearch] = useState(hook('DW_TH_SEARCH') ?? '')
  const [sortCol, setSortCol] = useState(1)
  const [desc, setDesc] = useState(true)
  const [selected, setSelected] = useState('')
  // a second market (Shift+click a row): its radar is laid over the selected one's in the signal file
  const [second, setSecond] = useState('')
  const [userPick, setUserPick] = useState(false)
  const [fadeKey, setFadeKey] = useState(0)
  const [sheet, setSheet] = useState(false)
  const [rootRef, W, H] = useSize<HTMLDivElement>()
  const scrollRef = useRef<HTMLDivElement>(null)
  const [pageScroll, setPageScroll] = useState(0)
  const [hoverHook, setHoverHook] = useState<{ x: number; y: number } | null>(null)

  // ------------------------------------------------------------------ scan
  const pending = useRef<ScanState | null>(null)
  const flush = useRef<number | null>(null)
  const refresh = () => technical.state().then(setScan).catch(console.error)
  useEffect(() => { refresh() }, [])
  useEvent<any>('technical', (e) => {
    if (e && typeof e.index === 'number') {
      const base = pending.current ?? scan
      if (!base) return
      const items = base.items.slice(); items[e.index] = e.item
      pending.current = { ...base, items }
    } else if (e && typeof e.total === 'number') {
      const base = pending.current ?? scan
      if (base) pending.current = { ...base, pending: e.total - e.done, requested: e.total, running: e.running }
    }
    if (flush.current == null) flush.current = window.setTimeout(() => { flush.current = null; if (pending.current) { setScan(pending.current); pending.current = null } }, 120)
  })
  useEffect(() => {
    if (!page.active) return
    const age = Date.now() - lastScan
    const start = () => { lastScan = Date.now(); technical.start().then(refresh).catch(console.error) }
    if (age >= TTL) start()
    let t2 = 0
    const t1 = window.setTimeout(() => { start(); t2 = window.setInterval(start, TTL) }, age >= TTL ? TTL : TTL - age)
    return () => { clearTimeout(t1); clearInterval(t2) }
  }, [page.active])
  const items: ScanItem[] = scan?.items ?? []
  const quotes = useQuotes(cat.map((i) => i.symbol))
  const priceOf = (it: ScanItem) => { const q = quotes.get(it.ins.symbol.toUpperCase()); return num(q?.price ?? it.read?.last ?? null, it.ins.decimals) }

  // ------------------------------------------------------------------ hooks
  useEffect(() => {
    const at = hook('DW_TH_CATEGORY_AT')?.split(':')
    const tms: number[] = []
    if (at && at.length === 2) tms.push(window.setTimeout(() => { setHooked(false); setCatI(Number(at[1])); setFadeKey((n) => n + 1) }, Number(at[0])))
    const hv = hook('DW_TH_HOVER')?.split(',')
    if (hv && hv.length === 2) tms.push(window.setTimeout(() => setHoverHook({ x: Number(hv[0]), y: Number(hv[1]) }), Number(hook('DW_TH_HOVER_AT') ?? 0) || 5000))
    const f = Number(hook('DW_TH_FILE') ?? 0)
    if (f > 0) tms.push(window.setTimeout(() => setSheet(true), f))
    return () => tms.forEach(clearTimeout)
  }, [])

  // ------------------------------------------------------------------ rows
  const rows: HeatRow[] = useMemo(() => {
    const q = search.trim().toLowerCase()
    let idx = items.map((it, i) => [it, i] as const).filter(([it]) => {
      if (!it.loaded || !it.read) return false
      if (catI === WL) { if (!watched.has(it.ins.symbol.toUpperCase())) return false }
      else if (catI > 0 && it.ins.category !== CATS[catI - 1]) return false
      if (trend === 1 && it.read.trend !== 'Bull') return false
      if (trend === 2 && it.read.trend !== 'Bear') return false
      if (q && !displayName(it.ins).toLowerCase().includes(q) && !it.ins.symbol.toLowerCase().includes(q) && !it.ins.name.toLowerCase().includes(q)) return false
      return true
    })
    idx = idx.map((x, k) => [x, k] as const).sort((A, B) => {
      const a = A[0][0], b = B[0][0]
      let c: number
      if (sortCol === 0) { c = displayName(a.ins).toLowerCase().localeCompare(displayName(b.ins).toLowerCase(), 'en'); c = desc ? -c : c }
      else { const ka = sortKey(a.read!, sortCol - 1), kb = sortKey(b.read!, sortCol - 1); c = desc ? kb - ka : ka - kb }
      return c || A[1] - B[1]
    }).map((x) => x[0])
    return idx.map(([it]) => ({ symbol: it.ins.symbol, name: displayName(it.ins), price: priceOf(it), read: it.read!, cells: [0, 1, 2, 3, 4, 5].map((c) => cell(it.read!, c)) }))
  }, [items, catI, trend, search, sortCol, desc, quotes, watchKey])
  useEffect(() => { setUserPick(false); setFadeKey((n) => n + 1) }, [catI, trend, search])
  useEffect(() => {
    if (!rows.length) { if (selected) setSelected(''); return }
    const present = rows.some((r) => r.symbol === selected)
    if (!present || (!userPick && rows[0].symbol !== selected)) setSelected(rows[0].symbol)
    if (second && !rows.some((r) => r.symbol === second)) setSecond('')
  }, [rows])
  // on a custom tab, shared with the widgets linked to it by instrument (widgets/links.ts): one of the table's rows (any
  // while the scan loads: the first row stands in if it is not there); after the effects above, which clear userPick
  const [, pickLinked] = useLinked('instrument', [selected, (s: string) => { setUserPick(true); setSelected(s) }],
    (v) => (!rows.length ? v : rows.find((r) => r.symbol.toUpperCase() === v.toUpperCase())?.symbol ?? null))
  const selItem = items.find((i) => i.ins.symbol === selected)
  const secItem = second && second !== selected ? items.find((i) => i.ins.symbol === second && i.read) : undefined

  // ------------------------------------------------------------------ KPIs / badge
  let bull = 0, bear = 0, ob = 0, os = 0, near = 0, ok = 0
  for (const it of items) {
    if (!it.loaded || !it.read) continue
    ok++
    bull += +(it.read.trend === 'Bull'); bear += +(it.read.trend === 'Bear')
    ob += +(it.read.momentum === 'Overbought'); os += +(it.read.momentum === 'Oversold')
    near += +(it.read.liq?.state === 'NearPool')
  }
  const lean = bull + bear > 0 ? bull / (bull + bear) : 0.5
  const n = cat.length || items.length
  const running = !!scan?.running, total = scan?.requested ?? 0, done = total - (scan?.pending ?? 0)
  const badgeText = !scan ? tt('%1 INSTRUMENTS · DAILY CANDLES · LOADING', n) : running ? tt('%1 / %2 · DAILY CANDLES · LOADING', done, total) : tt('%1 INSTRUMENTS · DAILY CANDLES · COMPUTED', ok)
  const missing = items.filter((i) => !i.loaded).map((i) => i.ins.name)
  const badgeTip = running || !scan ? '' : ok < n ? tt('%1 of the %2 catalogue instruments have no usable daily history from the source: %3', n - ok, n, missing.join(', '))
    : tt('All %1 catalogue instruments; reads computed by Deepwater from daily candles', n)
  const loadingText = running ? tt('LOADING DAILY CANDLES… %1 / %2', done, total)
    : catI === WL && !watched.size ? tt('THE WATCHLIST IS EMPTY: THE ☆ OF AN INSTRUMENT, IN ALL OR IN MARKETS WATCH, FOLLOWS IT.') : ''

  const chips: Chip[] = [{ label: tt('ALL'), count: n }, ...['FX', 'COMMODITIES', 'INDICES', 'STOCKS', 'CRYPTO', 'YIELDS'].map((l, i) => ({ label: tt(l), count: cat.filter((x) => x.category === CATS[i]).length })),
    { label: tt('WATCHLIST'), count: cat.filter((x) => watched.has(x.symbol.toUpperCase())).length }]
  const trendChips: Chip[] = [{ label: tt('ANY TREND'), count: -1 }, { label: tt('BULLISH'), count: -1, color: M('#8cc3cc') }, { label: tt('BEARISH'), count: -1, color: M('#e59a97') }]
  const kpiDefs = [
    { label: tt('BULLISH TREND'), accent: M('#5fc2cc'), value: String(bull), color: M('#22d3ee'), tip: tt('Instruments whose EMA20 is at least 0.10 % above their EMA50 (daily)') },
    { label: tt('BEARISH TREND'), accent: M('#d48c87'), value: String(bear), color: M('#f87171'), tip: tt('Instruments whose EMA20 is at least 0.10 % below their EMA50 (daily)') },
    { label: tt('OVERBOUGHT'), accent: M('#d48c87'), value: String(ob), color: M('#f87171'), tip: tt('RSI(14) ≥ 70 on daily closes') },
    { label: tt('OVERSOLD'), accent: M('#5fc2cc'), value: String(os), color: M('#22d3ee'), tip: tt('RSI(14) ≤ 30 on daily closes') },
    { label: tt('NEAR LIQUIDITY'), accent: M('#ada1cc'), value: String(near), color: M('#a78bfa'), tip: tt('Nearest untested daily liquidity pool within 1 × ATR(14)') },
  ]
  const hasData = !!scan && ok > 0
  const leanCustom = (g: CanvasRenderingContext2D, r: { x: number; y: number; w: number; h: number }) => {
    const y = r.y + 8, bx = r.x + 1, bw = r.w - 1
    g.save(); rrect(g, bx, y, bw, 6, 3); g.clip()
    fill(g, R(bx, y, bw * lean, 6), M('#04dcf5')); fill(g, R(bx + bw * lean, y, bw * (1 - lean), 6), M('#fe817a')); g.restore()
    const f = mono(10, 400, 1), b = Math.round(lean * 100)
    const narrow = adv(f, tt('%1% BULL', b)) + adv(f, tt('%1% BEAR', 100 - b)) + 16 > r.w
    text(g, f, M('#22d3ee'), r.x + 1, y + 23, narrow ? `${b}%` : tt('%1% BULL', b))
    const s2 = narrow ? `${100 - b}%` : tt('%1% BEAR', 100 - b)
    text(g, f, M('#f87171'), r.x + r.w - adv(f, s2) + 1, y + 23, s2)
  }

  // ------------------------------------------------------------------ layout
  const phone = isCompact(W), scrollMode = phone || (H > 0 && H < 420)
  const sw = W < 1280 ? 290 : W < 1920 ? 346 : W < 2400 ? 400 : 440
  const leftW = W - sw - 49
  type B = [number, number, number, number]
  const lay = (() => {
    const out = { kpi: [] as B[], kpiCompact: false, cat: [0, 0, 0, 0] as B, catWrap: 0, catRowH: 27, trend: [0, 0, 0, 0] as B, trendWrap: 0, search: null as B | null,
      searchInTitle: null as B | null, table: [0, 0, 0, 0] as B, contentH: 0, badge: null as B | null, titleRoom: -1 }
    if (!W) return out
    if (phone) {
      const inner = W - 20
      out.titleRoom = Math.max(0, W - 50 - 14 - 13)
      out.badge = [10, 9, Math.min(inner, badgeWidth(badgeText)), 18]
      let y = 37
      for (let i = 0; i < 6; i++) {
        const c = i % 3, r = Math.floor(i / 3), x0 = 10 + Math.floor((c * (inner + 7)) / 3), x1 = c === 2 ? 10 + inner : 10 + Math.floor(((c + 1) * (inner + 7)) / 3) - 7
        out.kpi.push([x0, y + r * 77, x1 - x0, 70])
      }
      out.kpiCompact = true
      y += 2 * 77 + 8
      out.catWrap = inner; out.catRowH = 36
      const ch = chipsHeight(chips, inner, 36); out.cat = [10, y, inner, ch]; y += ch + 8
      out.trendWrap = inner
      const th = chipsHeight(trendChips, inner, 36); out.trend = [10, y, inner, th]; y += th + 8
      out.search = [10, y, inner, 34]; y += 34 + 14
      const tH = Math.max(tableFullHeight(inner, rows.length), H - 37 - y)
      out.table = [10, y, inner, tH]; out.contentH = y + tH + 10
      return out
    }
    const dy = scrollMode ? -37 : 0
    const cardW = (leftW - 35) / 6
    out.kpiCompact = cardW < 175
    for (let i = 0; i < 6; i++) {
      const x0 = 10 + Math.floor((i * (leftW + 7)) / 6), x1 = i === 5 ? 10 + leftW : 10 + Math.floor(((i + 1) * (leftW + 7)) / 6) - 7
      out.kpi.push([x0, 48 + dy, x1 - x0, 70])
    }
    const cw = chipsWidth(chips), tw = chipsWidth(trendChips)
    if (scrollMode && cw > leftW) { out.catWrap = leftW; out.catRowH = 34 }
    const catH = chipsHeight(chips, out.catWrap, out.catRowH)
    out.cat = [10, 135 + dy, out.catWrap ? leftW : cw, catH]
    let rowY = 135 + catH - 27
    if (10 + cw + 7 + tw <= 10 + leftW && !out.catWrap) out.trend = [10 + cw + 7, rowY + dy, tw, 27]
    else { rowY += 33; out.trend = [10, rowY + dy, tw, 27] }
    const room = 10 + leftW - (out.trend[0] + out.trend[2] + 12)
    if (room >= 150) { const w = Math.min(203, room); out.search = [10 + leftW - w, rowY + 1 + dy, w, 25] }
    else { const tr = titleRight(tt('TECHNICAL SURVEILLANCE — MULTI-SIGNAL SCAN')) + 16; out.searchInTitle = [tr, 6, Math.max(120, Math.min(220, W - badgeWidth(badgeText) - 40 - tr)), 25] }
    const tableY = rowY + 40 + dy
    if (scrollMode) { const th = Math.max(tableFullHeight(leftW, rows.length), H - 37 - tableY); out.table = [10, tableY, leftW, th]; out.contentH = tableY + th + 10 }
    else out.table = [10, tableY, leftW, H - tableY]
    return out
  })()
  const abs = (b: B) => ({ position: 'absolute' as const, left: b[0], top: b[1], width: b[2], height: b[3] })
  const searchEl = (b: B) => <div style={abs(b)}><SearchBox placeholder={tt('SEARCH INSTRUMENT…')} upper value={search} onChange={setSearch} /></div>
  const fileH = Math.max(H - 37, filePreferredHeight(phone ? W - 28 : sw))
  const file = selItem ? <SignalFile id={shortId(selItem.ins)} name={displayName(selItem.ins)} price={priceOf(selItem)} read={selItem.read}
    other={secItem ? { id: shortId(secItem.ins), name: displayName(secItem.ins), read: secItem.read! } : null} hint={!phone} /> : null
  // Shift+click: that row becomes the second market (again: no second market); a plain click picks the market, and the
  // second one stays laid over it unless it is the one picked
  const onRow = (s: string, shift = false) => {
    if (shift && !phone) { if (s !== selected) setSecond((v) => (v === s ? '' : s)); return }
    if (s === second) setSecond('')
    pickLinked(s); if (phone) setSheet(true)
  }
  const onHeader = (c: number) => { setDesc(c === sortCol ? !desc : c !== 0); setSortCol(c) }
  const fullBand = scrollMode ? { scroll: Math.max(0, pageScroll - lay.table[1]), height: Math.min(lay.table[3], H - 37) } : null
  const left = (
    <>
      {lay.kpi.map((b, i) => (
        <div key={i} style={abs(b)}>
          {i < 5 ? <KpiCard label={kpiDefs[i].label} value={hasData ? kpiDefs[i].value : '—'} valueColor={hasData ? kpiDefs[i].color : sem().grey} accent={kpiDefs[i].accent}
            valuePx={lay.kpiCompact ? 26 : 30} labelPx={lay.kpiCompact ? 9 : 10} labelSpacing={lay.kpiCompact ? 1.2 : 2.6} tip={kpiDefs[i].tip} />
            : <KpiCard label={tt('MARKET LEAN')} custom={leanCustom} deps={[lean]} labelPx={lay.kpiCompact ? 9 : 10} labelSpacing={lay.kpiCompact ? 1.2 : 2.6}
              tip={tt('Bullish trends / (bullish + bearish trends), over every loaded instrument')} />}
        </div>
      ))}
      <div style={abs(lay.cat)}><ChipGroup chips={chips} current={catI} onChange={(i) => { setHooked(false); setCatI(i) }} wrapW={lay.catWrap} rowH={lay.catRowH} /></div>
      <div style={abs(lay.trend)}><ChipGroup chips={trendChips} current={trend} onChange={(i) => { setHooked(false); setTrend(i) }} wrapW={lay.trendWrap} rowH={36} /></div>
      {lay.search ? searchEl(lay.search) : null}
      {lay.badge ? <div style={abs(lay.badge)}><Badge text={badgeText} progress={running ? done / Math.max(1, total) : -1} tip={badgeTip} maxW={lay.badge[2]} /></div> : null}
      <div style={{ ...abs(lay.table) }}>
        <div style={scrollMode ? { position: 'sticky', top: 0, height: fullBand!.height } : { position: 'absolute', inset: 0 }}>
          <HeatTable rows={rows} selected={selected} second={secItem ? second : ''} sortCol={sortCol} desc={desc} loading={loadingText} fadeKey={fadeKey} onRow={onRow} onHeader={onHeader} full={fullBand}
            starred={watched} onStar={toggleWatch}
            hoverHook={hoverHook ? { x: hoverHook.x - lay.table[0], y: hoverHook.y - lay.table[1] } : null} />
        </div>
      </div>
    </>
  )
  return (
    <div ref={rootRef} className="mk-page">
      <div style={{ position: 'absolute', inset: 0 }}>
        <Painted deps={[W, H]} paint={(g, w, h) => { paintBackdrop(g, w, h, 37); if (!phone) fill(g, R(W - sw - 28, 37, 1, h - 37), M('#181714')) }} />
      </div>
      <div style={{ position: 'absolute', left: 0, right: 0, top: 0, height: 37, zIndex: 2 }}>
        <TitleStrip title={tt('TECHNICAL SURVEILLANCE — MULTI-SIGNAL SCAN')} glyph="pulse" height={37} room={lay.titleRoom}
          right={phone ? null : <Badge text={badgeText} progress={running ? done / Math.max(1, total) : -1} tip={badgeTip} />} />
        {lay.searchInTitle ? searchEl(lay.searchInTitle) : null}
      </div>
      {scrollMode ? (
        <div ref={scrollRef} className="mk-scroll" onScroll={(e) => setPageScroll((e.target as HTMLDivElement).scrollTop)}
          style={{ position: 'absolute', left: 0, top: 37, bottom: 0, width: phone ? W : W - sw - 28 }}>
          <div style={{ position: 'relative', height: lay.contentH }}>{left}</div>
        </div>
      ) : left}
      {!phone ? (
        <div className="mk-scroll" style={{ position: 'absolute', left: W - sw - 14, top: 37, width: sw + 6, bottom: 0 }}>
          <div style={{ width: sw, height: fileH, position: 'relative' }}>{file}</div>
        </div>
      ) : sheet && file ? (
        <div style={{ position: 'absolute', left: 0, right: 0, top: 37, bottom: 0, zIndex: 3 }}>
          <Painted paint={(g, w, h) => paintBackdrop(g, w, h, 0)} />
          <div className="mk-scroll" style={{ position: 'absolute', left: 14, top: 0, right: 6, bottom: 0 }}>
            <div style={{ width: W - 28, height: Math.max(H - 37, filePreferredHeight(W - 28)), position: 'relative' }}>{file}</div>
          </div>
          <div onClick={() => setSheet(false)} style={{ position: 'absolute', right: 8, top: 4, width: 44, height: 44, cursor: 'pointer' }}>
            <Painted paint={(g, w, h) => {
              rrect(g, 4.5, 4.5, w - 9, h - 9, 3); g.fillStyle = sem().panel; g.fill(); g.strokeStyle = sem().panelBorder; g.lineWidth = 1; g.stroke()
              g.strokeStyle = sem().goldText; g.lineWidth = 1.6; g.lineCap = 'round'; g.beginPath()
              g.moveTo(w / 2 - 6, h / 2 - 6); g.lineTo(w / 2 + 6, h / 2 + 6); g.moveTo(w / 2 - 6, h / 2 + 6); g.lineTo(w / 2 + 6, h / 2 - 6); g.stroke()
            }} />
          </div>
        </div>
      ) : null}
    </div>
  )
}
