// Positioning › COT ("COT Advanced", port of the Qt app's src/pages/positioning/CotPage): CFTC Commitments of Traders for
// one market — price panel (unweighted currency index or the contract's future), weekly long:short split, net positions
// by category, Legacy and TFF / Disaggregated tables, sector donuts, stats and the automated read.
// Settings: positioning.cot.class, .market, .range, .category. Hooks: DW_COT_MARKET=EUR, DW_COT_SCROLL=px,
// DW_COT_HOVER=x,y (page coordinates), DW_COT_LANG=fr.
import { useEffect, useMemo, useRef, useState } from 'react'
import { useInterval, usePageActive, hook } from '../../../core/page'
import { useSetting } from '../../../core/settings'
import { map, useThemeRevision } from '../../../core/theme'
import { t, lang as uiLang } from '../../../core/i18n'
import { Flag } from '../../../kit/Flag'
import { cot, type CotHistory, type CotMarket, type CotPrice } from '../../../api/positioning'
import { PkPage, Footer, Segmented, SectionHeading, useWidth } from '../kit/kit'
import { useLinked } from '../../../widgets/links'
import { PricePanel, SplitPanel, DonutPanel, NetChart, ReportTable, SectorPanel, StatsPanel, ReadPanel, readHeight, PHONE_PITCH } from './panels'

const tp = (s: string, ...a: unknown[]) => t('positioning', s, ...a)
const CLASSES = ['fx', 'commodities', 'indices']
const RANGE_WEEKS = [26, 52, 104, 156]
type R = [number, number, number, number]
/** The CFTC markets and their instrument of the instruments list (widgets/links.ts), with their class: a pair is its
 *  currency's contract only against USD (as cot.marketForSymbol), the dollar's is the Dollar index. */
const LINKED: [string, string, string][] = [
  ['USD', 'DXY', 'fx'], ['EUR', 'EURUSD', 'fx'], ['GBP', 'GBPUSD', 'fx'], ['JPY', 'USDJPY', 'fx'], ['CHF', 'USDCHF', 'fx'], ['CAD', 'USDCAD', 'fx'],
  ['AUD', 'AUDUSD', 'fx'], ['NZD', 'NZDUSD', 'fx'],
  ['GOLD', 'XAUUSD', 'commodities'], ['SILVER', 'XAGUSD', 'commodities'], ['COPPER', 'COPPER', 'commodities'], ['WTI', 'WTI', 'commodities'],
  ['NATGAS', 'NATGAS', 'commodities'], ['CORN', 'CORN', 'commodities'], ['WHEAT', 'WHEAT', 'commodities'], ['SOY', 'SOYBEAN', 'commodities'],
  ['ES', 'SPX', 'indices'], ['NQ', 'NDX', 'indices'], ['YM', 'DOW', 'indices'], ['RTY', 'RUT', 'indices'], ['NIKKEI', 'NIKKEI', 'indices'],
  ['VIX', 'VIX', 'indices'], ['BTC', 'BTCUSD', 'indices'],
]
const symOfCot = (id: string) => LINKED.find((x) => x[0] === id)?.[1] ?? ''
const cotOfSym = (s: string) => LINKED.find((x) => x[1] === s)

export default function CotPage() {
  useThemeRevision()
  const active = usePageActive()
  const [cls, setCls] = useSetting<string>('positioning.cot.class', 'fx')
  const [marketId, setMarketId] = useSetting<string>('positioning.cot.market', 'USD')
  const [range, setRange] = useSetting<number>('positioning.cot.range', 1)
  const [cat, setCat] = useSetting<number>('positioning.cot.category', 2)
  const [readLang, setReadLang] = useState(hook('DW_COT_LANG') ? (hook('DW_COT_LANG') === 'fr' ? 1 : 0) : uiLang() === 'fr' ? 1 : 0)
  const [all, setAll] = useState<CotMarket[]>([])
  const [hist, setHist] = useState<CotHistory | undefined>()
  const [message, setMessage] = useState('')
  const [price, setPrice] = useState<CotPrice | undefined>()
  const [priceLoading, setPriceLoading] = useState(true)
  const [fxMode, setFxMode] = useState(0)
  const [hoverMk, setHoverMk] = useState(-1)
  const checkedAt = useRef(0)
  useEffect(() => {
    cot.markets().then((m) => {
      setAll(m)
      const hk = hook('DW_COT_MARKET')
      const mk = m.find((x) => x.id === hk)
      if (mk) { setMarketId(mk.id); setCls(mk.assetClass) }
      else if (!m.find((x) => x.id === marketId)) { setMarketId('USD'); setCls('fx') }
    }).catch(console.error)
  }, [])
  const market = all.find((m) => m.id === marketId)
  const markets = all.filter((m) => m.assetClass === cls)
  const fx = market?.assetClass === 'fx'
  const mode = fx ? fxMode : 1
  // the market shown: an answer for another one (asked before a switch, slower than the new one's) is dropped
  const shown = useRef<string | undefined>(undefined)
  // the market's history (and again when the page comes back and it failed, was partial or is due)
  const load = (id: string) => {
    cot.history(id).then((h) => {
      if (h.market.id !== id || shown.current !== id) return
      setHist(h)
      setMessage(!h.error && h.weeks.length ? (h.warning ? tp('CFTC: one report could not be loaded (%1) — some panels are empty', h.warning) : h.stale ? tp('CFTC unreachable — showing the cached report') : '') : tp('CFTC: %1', h.error))
    }).catch((e) => { if (shown.current === id) setMessage(tp('CFTC: %1', String(e))) })
  }
  useEffect(() => {
    shown.current = market?.id
    // the previous market's panels do not stay up under the new one's name while it loads
    setHist(undefined); setMessage('')
    if (market) load(market.id)
  }, [market?.id])
  useEffect(() => {
    if (!active || !market || !hist) return
    if (!hist.weeks.length || hist.warning) { load(market.id); return }
    cot.due(market.id).then((d) => { if (d) load(market.id) }).catch(() => {})
  }, [active])
  // every minute while shown: a report published since is asked (an answer that does not come: not more than every 5 min)
  useInterval(() => {
    if (!market || !hist?.weeks.length) return
    cot.due(market.id).then((d) => {
      if (!d || Date.now() - checkedAt.current < 300_000) return
      checkedAt.current = Date.now()
      cot.history(market.id).then((h) => {
        if (h.market.id !== market.id || shown.current !== market.id || h.error || h.stale || h.warning || !h.weeks.length) return
        if (hist.weeks[hist.weeks.length - 1].date === h.weeks[h.weeks.length - 1].date && !hist.warning && !hist.stale) return
        setHist(h); setMessage('')
      }).catch(() => {})
    }).catch(() => {})
  }, 60_000)
  const priceReq = useRef(0)
  useEffect(() => {
    if (!market) return
    const n = ++priceReq.current
    setPriceLoading(true); setPrice(undefined)
    cot.price(market.id, fx && mode === 0).then((p) => { if (n === priceReq.current) { setPrice(p); setPriceLoading(false) } })
      .catch(() => { if (n === priceReq.current) setPriceLoading(false) })
  }, [market?.id, mode])
  // on a custom tab, shared with the widgets linked to it by instrument (widgets/links.ts): an instrument with a CFTC
  // contract here (EURUSD: EUR, XAUUSD: GOLD, SPX: ES…); a cross, or a market without one, is turned down
  const [, pickLinked] = useLinked('instrument', [symOfCot(marketId), (s: string) => {
    const x = cotOfSym(s)
    if (!x) return
    setMarketId(x[0]); setCls(all.find((m) => m.id === x[0])?.assetClass ?? x[2])
  }], (s) => { const x = cotOfSym(s); return x && (!all.length || all.some((m) => m.id === x[0])) ? s : null })
  const pickMarket = (id: string) => { const s = symOfCot(id); if (s) pickLinked(s); else setMarketId(id) }
  const pickClass = (i: number) => {
    const c = CLASSES[i]
    setCls(c)
    const ms = all.filter((m) => m.assetClass === c)
    if (ms.length && !ms.find((m) => m.id === marketId)) pickMarket(ms[0].id)
  }

  // ------------------------------------------------------------------------ layout
  const [rootRef, PW, PH] = useWidth<HTMLDivElement>()
  const phone = (PW > 0 && PW < 760) || (PH > 0 && PH < 420)
  const W = PW
  const weeks = RANGE_WEEKS[Math.max(0, Math.min(3, range))]
  const rangeSeg = <Segmented items={[tp('6M'), tp('1Y'), tp('2Y'), tp('3Y')]} current={range} onChange={setRange} kind="grey" font="400 11px var(--mono)" spacing={0}
    pad={phone ? 12 : 7} itemH={phone ? 28 : 19} inactive="#79776f" />
  const marketButtons = (
    <div style={{ flex: 1, display: 'flex', flexWrap: phone ? 'wrap' : 'nowrap', gap: 6, rowGap: 6, alignItems: 'center', padding: phone ? '6px 10px' : '0 10px', minHeight: 38 }}>
      {markets.map((m, i) => {   // Qt widths: text + 33 with a flag (text at 27 px), text + 16 without; phone + 8
        const on = m.id === marketId, hov = i === hoverMk
        return (
          <button key={m.id} onClick={() => pickMarket(m.id)} onMouseEnter={() => setHoverMk(i)} onMouseLeave={() => setHoverMk(-1)}
            style={{ height: phone ? 32 : 25, display: 'inline-flex', alignItems: 'center', gap: 4, padding: m.flagCode ? `0 ${phone ? 13 : 5}px 0 6px` : `0 ${phone ? 16 : 8}px 0 6px`, boxSizing: 'border-box', borderRadius: 2, cursor: 'pointer',
              border: `1px solid ${on ? map('#43381e') : hov ? map('#3d3a26') : map('#2b2a1a')}`, background: on ? map('#302404') : 'transparent',
              font: '11px var(--mono)', color: on ? map('#d5c788') : map('#a09d94'), whiteSpace: 'nowrap' }}>
            {m.flagCode ? <Flag code={m.flagCode} w={16} h={11} /> : null}{tp(m.label)}
          </button>
        )
      })}
      <div style={{ marginLeft: 'auto' }}>{rangeSeg}</div>
    </div>
  )
  const header = (
    <div style={{ height: phone && W < 520 ? 77 : 37, flex: 'none', position: 'relative', background: `linear-gradient(90deg, ${map('#0d0903')}, ${map('#141005')})`, borderBottom: `1px solid ${map('#27230f')}` }}>
      <span style={{ position: 'absolute', left: 10, top: 0, height: 37, display: 'flex', alignItems: 'center', gap: 8, whiteSpace: 'nowrap', overflow: 'hidden', right: phone ? 10 : 300 }}>
        <span style={{ font: '700 15px var(--condensed)', color: map('#f8f5ec') }}>{tp('COT Advanced')}</span>
        <span style={{ font: '9px var(--mono)', letterSpacing: 0.8, color: map('#454138'), overflow: 'hidden', textOverflow: 'ellipsis' }}>{tp('CFTC · FREE, WEEKLY, OFFICIAL')}</span>
      </span>
      <div style={{ position: 'absolute', ...(phone && W < 520 ? { left: 10, top: 37 } : { right: 11, top: 6 }) }}>
        <Segmented items={[tp('CURRENCIES'), tp('COMMODITIES'), tp('INDICES')]} current={Math.max(0, CLASSES.indexOf(cls))} onChange={pickClass} kind="yellow" font="500 10px var(--mono)"
          spacing={0.8} pad={phone && W < 520 ? 12 : 7} itemH={phone && W < 520 ? 28 : 18} inactive="#807d74" />
      </div>
    </div>
  )
  const bar = <div style={{ flex: 'none', background: map('#050402'), borderBottom: `1px solid ${map('#28281a')}`, display: 'flex', alignItems: 'center' }}>{marketButtons}</div>

  const [readH, setReadH] = useState(277)
  const geo = useMemo(() => {
    if (!W) return null
    const m = 7, g = 8, right = W - 8
    const f = Math.max(1, Math.min(1.35, W / 1600))
    const sumH = Math.floor(495 * f), netA = Math.floor(392 * f), netB = Math.floor(382 * f)
    const out: Record<string, R> = {}
    let adv = 0, height = 0
    if (W < 520) {
      const fw = right - m
      let y = 49
      const put = (k: string, h: number, after = 6) => { out[k] = [m, y, fw, h]; y += h + after }
      put('price', 440, g); put('split', 380, g); put('donut', 360, 0)
      adv = y + 23; y += 50
      put('legacyNet', 340, 5); put('legacyTable', 66 + 4 * PHONE_PITCH + 4); put('legacySector', 331); put('legacyStats', 150)
      put('secondNet', 360, 5); put('secondTable', 66 + 6 * PHONE_PITCH + 4); put('secondSector', 472); put('secondStats', 205)
      put('nonrepNet', 320); put('read', Math.max(277, readH), 0)
      height = y + 10
    } else if (W < 1320) {
      let y = 49
      out.price = [m, y, right - m, sumH]; y += sumH + g
      const sw = Math.floor((right - m - g) * 0.6)
      out.split = [m, y, sw, 420]; out.donut = [m + sw + g, y, right - m - sw - g, 420]; y += 420
      adv = y + 23; y += 50
      const fw = right - m, hw = Math.floor((fw - g) / 2) + 1
      out.legacyNet = [m, y, fw, netA]; y += netA + 5
      out.legacyTable = [m, y, fw, 172]; y += 178
      out.legacySector = [m, y, hw, 331]; out.legacyStats = [m + hw + g, y, fw - hw - g, 331]; y += 337
      out.secondNet = [m, y, fw, netB]; y += netB + 5
      out.secondTable = [m, y, fw, 223]; y += 229
      out.secondSector = [m, y, hw, 472]; out.secondStats = [m + hw + g, y, fw - hw - g, 472]; y += 478
      out.nonrepNet = [m, y, fw, netA]; y += netA + 6
      out.read = [m, y, fw, Math.max(277, readH)]; y += Math.max(277, readH)
      height = y + 10
    } else {
      const avail = W - m - 3 * g - 8 + g
      const pw = Math.round((avail * 789) / 1569), sw = Math.round((avail * 486) / 1569)
      out.price = [m, 49, pw, sumH]; out.split = [m + pw + g, 49, sw, sumH]
      out.donut = [m + pw + g + sw + g, 49, right - (m + pw + g + sw + g), sumH]
      const top = 49 + sumH + 50
      adv = 49 + sumH + 23
      const lw = pw, rx = m + lw + g, rw = right - rx, hw = Math.floor((rw - g) / 2) + 1
      out.legacyNet = [m, top, lw, netA]; out.secondNet = [m, top + netA + 5, lw, netB]
      out.legacyTable = [rx, top, rw, 172]
      out.legacySector = [rx, top + 178, hw, 331]; out.legacyStats = [rx + hw + g, top + 178, rw - hw - g, 331]
      out.secondTable = [rx, top + 515, rw, 223]
      out.secondSector = [rx, top + 744, hw, 472]; out.secondStats = [rx + hw + g, top + 744, rw - hw - g, 472]
      const readY = top + 1227, nonY = top + netA + 5 + netB + 6
      const bottom = Math.max(readY + Math.max(277, readH), nonY + 300)
      out.nonrepNet = [m, nonY, lw, bottom - nonY]; out.read = [rx, readY, rw, bottom - readY]
      height = bottom + 10
    }
    return { out, adv, height }
  }, [W, readH])
  useEffect(() => { if (geo) setReadH(readHeight(hist, readLang, geo.out.read[2], W < 520)) }, [hist, readLang, geo?.out.read[2], W])
  // test hooks
  const scrollRef = useRef<HTMLDivElement>(null)
  const [hookHover, setHookHover] = useState<{ k: string; x: number; y: number } | null>(null)
  const hooked = useRef(false)
  useEffect(() => {
    if (hooked.current || !geo || !hist) return
    const hv = hook('DW_COT_HOVER'), sc = hook('DW_COT_SCROLL')
    if (!hv && !sc) return
    hooked.current = true
    setTimeout(() => {
      if (sc && scrollRef.current) scrollRef.current.scrollTop = Number(sc)
      const xy = (hv || '').split(',').map(Number)
      if (xy.length !== 2) return
      const top = phone ? 0 : 37 + 38
      const x = xy[0], y = xy[1] - top + (scrollRef.current?.scrollTop ?? 0)
      for (const k of ['price', 'split']) {
        const r = geo.out[k]
        if (x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]) setHookHover({ k, x: x - r[0] - (k === 'price' ? 1 : 0), y: y - r[1] - (k === 'price' ? 52 : 0) })
      }
    }, 4000)
  }, [geo, hist])
  const last = hist?.weeks[hist.weeks.length - 1]
  const released = last ? (last.released ? new Date(last.released) : null) : null
  const et = released ?? (last ? fridayEt(last.date) : null)
  const two = (n: number) => String(n).padStart(2, '0')
  const footTime = et ? `${two(et.getHours())}:${two(et.getMinutes())}:${two(et.getSeconds())}` : '—'
  const footTip = last && et ? tp('CFTC Commitments of Traders, futures only — report of %1, released %2 local time', last.date,
    new Intl.DateTimeFormat(uiLang() === 'fr' ? 'fr-FR' : 'en-US', { weekday: 'short', day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit', hour12: false }).format(et))
    : tp('CFTC Commitments of Traders, futures only — official weekly report')
  const abs = (r: R) => ({ position: 'absolute' as const, left: r[0], top: r[1], width: r[2], height: r[3] })
  const pphone = W < 520
  const second = hist?.market.second ?? market?.second
  const content = geo ? (
    <div style={{ position: 'relative', height: geo.height, background: map('#050402') }}>
      <SectionHeading text={tp('SUMMARY')} style={{ position: 'absolute', left: 16, right: 16, top: 23 }} />
      {message ? <div style={{ position: 'absolute', left: pphone ? 130 : 140, right: pphone ? 16 : 160, top: 17, height: 14, textAlign: 'right', font: '11px var(--mono)', color: map('#e06260'), whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis', background: map('#050402') }}>{message}</div> : null}
      <SectionHeading text={tp('ADVANCED')} style={{ position: 'absolute', left: 16, right: 16, top: geo.adv }} />
      <div style={abs(geo.out.price)}><PricePanel h={hist} price={price} loading={priceLoading} fx={!!fx} mode={mode} onMode={setFxMode} phone={pphone} hover={hookHover?.k === 'price' ? hookHover : null} /></div>
      <div style={abs(geo.out.split)}><SplitPanel h={hist} weeks={weeks} cat={cat} onCat={setCat} phone={pphone} width={geo.out.split[2]} hover={hookHover?.k === 'split' ? hookHover : null} /></div>
      <div style={abs(geo.out.donut)}><DonutPanel h={hist} cat={cat} /></div>
      <div style={abs(geo.out.legacyNet)}><NetChart title={tp('LEGACY NET')} h={hist} weeks={weeks} which={0} phone={pphone} /></div>
      <div style={abs(geo.out.secondNet)}><NetChart title={second === 'disaggregated' ? tp('DISAGGREGATED NET') : tp('TRADERS IN FINANCIAL FUTURES NET')} h={hist} weeks={weeks} which={1} phone={pphone} /></div>
      <div style={abs(geo.out.nonrepNet)}><NetChart title={tp('NONREPORTABLE (SMALL TRADERS) NET')} h={hist} weeks={weeks} which={2} phone={pphone} /></div>
      <div style={abs(geo.out.legacyTable)}><ReportTable h={hist} second={false} phone={pphone} /></div>
      <div style={abs(geo.out.secondTable)}><ReportTable h={hist} second phone={pphone} /></div>
      <div style={abs(geo.out.legacySector)}><SectorPanel h={hist} second={false} /></div>
      <div style={abs(geo.out.secondSector)}><SectorPanel h={hist} second /></div>
      <div style={abs(geo.out.legacyStats)}><StatsPanel h={hist} second={false} /></div>
      <div style={abs(geo.out.secondStats)}><StatsPanel h={hist} second /></div>
      <div style={abs(geo.out.read)}><ReadPanel h={hist} lang={readLang} onLang={setReadLang} phone={pphone} /></div>
    </div>
  ) : null
  return (
    <PkPage>
      <div ref={rootRef} style={{ position: 'absolute', inset: 0, display: 'flex', flexDirection: 'column' }}>
        {phone ? null : header}
        {phone ? null : bar}
        <div ref={scrollRef} className="pk-scroll">
          {phone ? header : null}
          {phone ? bar : null}
          {content}
        </div>
        <Footer time={footTime} badge={tp('OFFICIAL')} kind="official" tip={footTip} height={28} />
      </div>
    </PkPage>
  )
}

/** The usual release (Friday 15:30 New York) after a Tuesday report date. */
function fridayEt(date: string): Date {
  const d = new Date(date + 'T15:30:00Z')
  d.setUTCDate(d.getUTCDate() + 3)
  // New York offset that day: -4 (EDT) or -5 (EST)
  const ny = new Intl.DateTimeFormat('en-US', { timeZone: 'America/New_York', timeZoneName: 'short' }).format(d)
  return new Date(d.getTime() + (ny.includes('EDT') ? 4 : 5) * 3600_000)
}
