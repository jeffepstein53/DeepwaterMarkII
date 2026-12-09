// Market › Liquidity (port of the Qt app's src/pages/market/liquidity): stop pools (equal highs / lows) and sweeps of one
// instrument from real hourly OHLC (Yahoo, 2 years), computed by Deepwater (liquidity.analyze, dw-market-tab). Fixed title
// strip and footer, content scrolls between them. Setting: market.liquidity.symbol.
// Hooks: DW_LIQ_SYMBOL=<symbol>, DW_LIQ_TAB=<0..2>, DW_LIQ_HOVER=x,y (page coordinates, after the scroll hook: chart →
// crosshair, tabs → hover), DW_LIQ_ZOOM=<wheel steps at the chart centre>, DW_LIQ_DROPDOWN=1, DW_LIQ_SCROLL=<px>.
import { useEffect, useMemo, useRef, useState } from 'react'
import { hook, useInterval, usePage } from '../../../core/page'
import { useQuotes } from '../../../core/quotes'
import { useSetting } from '../../../core/settings'
import { useThemeRevision } from '../../../core/theme'
import { num, pct, hms } from '../../../core/format'
import { liquidity, type LiquidityAnalysis, type Pool, type StopRun } from '../../../api/analytics'
import { Painted, useSize, compact as isCompact } from '../kit/Painted'
import { M, mono, sans, adv, text, textIn, fill, rrect, ellipse, wrapLines, lineH, fixed, AL, R, ok, dash } from '../kit/qp'
import { tt, paintBackdrop, TitleStrip, titleRight, KpiCard, ago } from '../kit/mkit'
import { useCatalogue, find } from '../watch/common'
import { LiqChart, type LiqChartApi } from './Chart'
import { LiquidityPanel, panelData, panelHeight } from './Panel'
import { InstrumentButton, InstrumentDropdown, instrumentLabel } from './Picker'
import '../market.css'
import { useLinked } from '../../../widgets/links'

const kTitleH = 46, kFooterH = 26
const footnote = () => tt('Real 3-bar fractal swings clustered within 0.06% into equal-high/low pools, from real hourly OHLC (2 years). ' +
  'A pool is "swept" the first real candle that pierces it and closes back on the other side (a close beyond is ' +
  '"broken"); untested = neither yet. Dots = candles that traded through the level (+ beyond 5); ×N = swings ' +
  'in the pool. The list holds untested pools and those taken in the last 30 days. Reversal confirmation = move back within 6 candles, in ATR(14): ≥ 1.5 strong, ≥ 0.75 moderate. ' +
  'Stop-run likelihood is a disclosed rule (distance to the nearer untested pool in hourly ATR(14): ≤ 2 high, ' +
  '≤ 6 medium, else low) — never a backtested statistical probability. Sessions in local hours, daylight saving ' +
  'followed: Sydney 07–16, Tokyo 09–18, London 08–17, New York 08–17.')
/** liquidity::stop_run with the live price. */
function stopRun(pools: Pool[], last: number, atr: number | null): StopRun {
  const s: StopRun = { level: 'None', closer: 'SellSide', distPct: null, distAtr: null, poolIndex: null, text: '—' }
  if (!Number.isFinite(last) || last <= 0) return s
  let best = Infinity
  pools.forEach((p, i) => { if (p.state !== 'Untested') return; const d = Math.abs(p.level - last); if (d < best) { best = d; s.poolIndex = i } })
  if (s.poolIndex == null) return s
  const p = pools[s.poolIndex]
  s.closer = p.side; s.distPct = ((p.level - last) / last) * 100
  const da = atr && atr > 0 ? best / atr : NaN
  s.distAtr = Number.isFinite(da) ? da : null
  s.level = !Number.isFinite(da) ? 'None' : da <= 2 ? 'High' : da <= 6 ? 'Medium' : 'Low'
  s.text = s.level === 'High' ? tt('High') : s.level === 'Medium' ? tt('Medium') : s.level === 'Low' ? tt('Low') : '—'
  return s
}

export default function LiquidityPage() {
  useThemeRevision()
  const page = usePage()
  const list = useCatalogue()
  const [saved, setSaved] = useSetting<string>('market.liquidity.symbol', 'EURUSD')
  const [symbol, setSymbol] = useState(() => (hook('DW_LIQ_SYMBOL') ?? saved ?? 'EURUSD').toUpperCase())
  useEffect(() => { if (list.length && !find(symbol)) setSymbol('EURUSD') }, [list])
  // on a custom tab, shared with the widgets linked to it by instrument (widgets/links.ts): one of its list (any while the list loads: it falls back to EURUSD if unknown)
  const [, pick] = useLinked('instrument', [symbol, (s: string) => { setSaved(s); setSymbol(s) }], (v) => (!list.length || find(v) ? v : null))
  const ins = find(symbol), dec = ins?.decimals ?? 5
  const [an, setAn] = useState<LiquidityAnalysis | null>(null)
  const [status, setStatus] = useState('')
  const [dataTime, setDataTime] = useState<number | null>(null)
  const [resetKey, setResetKey] = useState(0)
  const [tab, setTab] = useState(Number(hook('DW_LIQ_TAB') ?? 0) || 0)
  const [drop, setDrop] = useState(false)
  const [userH, setUserH] = useState<number | null>(null)
  const [hoverHook, setHoverHook] = useState<{ x: number; y: number } | null>(null)
  const seq = useRef(0)
  const chartApi = useRef<LiqChartApi | null>(null)
  const scrollRef = useRef<HTMLDivElement>(null)
  const [rootRef, PW, PH] = useSize<HTMLDivElement>()
  const [viewRef, VW, VH] = useSize<HTMLDivElement>()

  const load = (reset: boolean) => {
    const id = ++seq.current
    liquidity.analyze(symbol, '1h', '2y').then((a) => {
      if (id !== seq.current) return
      if (a.series.error || !a.series.bars.length) { setStatus(tt('Hourly candles unavailable: %1', a.series.error || tt('no data'))); return }
      setStatus(''); setAn(a); setDataTime(Date.now())
      if (reset) setResetKey((k) => k + 1)
    }).catch((e) => { if (id === seq.current) setStatus(tt('Hourly candles unavailable: %1', String(e?.message ?? e))) })
  }
  const started = useRef(false)
  useEffect(() => {
    if (!page.active) return
    if (!started.current) { started.current = true; load(true) } else load(false)
  }, [page.active])
  useEffect(() => { if (started.current) { setAn(null); setStatus(''); setDataTime(null); load(true) } }, [symbol])
  useInterval(() => load(false), 5 * 60 * 1000)
  const q = useQuotes([symbol]).get(symbol.toUpperCase())
  const bars = an?.series.bars ?? []
  const last = q?.price != null && Number.isFinite(q.price) ? q.price : bars.length ? bars[bars.length - 1].c : null
  const pools = an?.pools ?? []
  const pd = useMemo(() => panelData(pools, bars, an?.sessions ?? null), [an])

  // KPIs
  const sr = bars.length && last != null ? stopRun(pools, last, an?.atr ?? null) : null
  let untested = 0, swept = 0, lastSweep = -1
  for (const p of pools) { if (p.state === 'Untested') untested++; if (p.state === 'Swept') { swept++; lastSweep = Math.max(lastSweep, p.eventIndex ?? -1) } }
  const red = M('#f29896'), gold = M('#f5d565'), grey = M('#a3a09a')
  const srPool = sr?.poolIndex != null ? pools[sr.poolIndex] : null
  const kpis = [
    { label: tt('STOP-RUN LIKELIHOOD'), value: sr ? sr.text : '—', color: sr ? (sr.level === 'High' ? red : sr.level === 'Medium' ? gold : grey) : grey,
      sub: status && !bars.length ? tt('Hourly candles unavailable: %1', status) : !sr ? ' ' : srPool ? (sr.closer === 'SellSide' ? tt('Sell-side closer') : tt('Buy-side closer')) : tt('No untested pool'),
      accent: sr ? (sr.level === 'High' ? M('#e39e98') : sr.level === 'Medium' ? M('#f6e092') : M('#6b6a5e')) : null,
      tip: !sr ? '' : srPool ? tt('Nearest untested pool: %1 %2 (×%3), %4 from the last price = %5 × hourly ATR(14)\n≤ 2 ATR high, ≤ 6 medium, otherwise low — a disclosed rule, not a probability',
        srPool.side === 'BuySide' ? 'BSL' : 'SSL', num(srPool.level, dec), srPool.members, pct(sr.distPct, 2), fixed(sr.distAtr ?? NaN, 1)) : tt('Every detected pool has already been traded through') },
    { label: tt('UNTESTED POOLS'), value: bars.length ? String(untested) : '—', color: bars.length ? M('#fffffa') : grey, sub: bars.length ? tt('of %1 detected', pools.length) : ' ', accent: M('#f6e092'),
      tip: tt('Pools whose level no candle has traded through since their last swing') },
    { label: tt('SWEEPS (VISIBLE HISTORY)'), value: bars.length ? String(swept) : '—', color: bars.length ? M('#fffffa') : grey,
      sub: bars.length ? (lastSweep >= 0 ? ago(bars[lastSweep].t) : tt('none in the loaded history')) : ' ', accent: M('#f7e396'),
      tip: tt('Pools pierced by a candle that closed back on the other side, over the loaded history') },
  ]

  // layout (viewport of the scroller)
  const phone = isCompact(PW)
  const W = VW || 1600, inner = W - 28, vh = VH || 893
  type B = [number, number, number, number]
  const kb: B[] = []
  let top = 109
  if (phone) {
    kb.push([14, 14, inner, 85]); const half = Math.floor((inner - 7) / 2)
    kb.push([14, 106, half, 85], [14 + half + 7, 106, inner - half - 7, 85]); top = 201
  } else for (let i = 0; i < 3; i++) { const x0 = 14 + Math.floor((i * (inner + 7)) / 3), x1 = i === 2 ? 14 + inner : 14 + Math.floor(((i + 1) * (inner + 7)) / 3) - 7; kb.push([x0, 14, x1 - x0, 85]) }
  const ch = userH ?? Math.max(280, Math.min(Math.max(521, Math.floor(vh * 0.6)), vh - 372))
  const py = top + ch + 11
  const ph = panelHeight(pd, tab, inner)
  const footY = py + ph + 8, noteW = Math.min(inner, 1572)
  const noteLines = wrapLines(sans(9), footnote(), noteW)
  const contentH = Math.floor(footY + noteLines.length * lineH(sans(9)) + 16)

  // hooks (once the first data is in)
  const hooked = useRef(false)
  useEffect(() => {
    if (hooked.current || !bars.length || !VW) return
    hooked.current = true
    const z = hook('DW_LIQ_ZOOM'); if (z) setTimeout(() => chartApi.current?.zoomAt(inner / 2, Number(z)), 50)
    const sc = hook('DW_LIQ_SCROLL'); if (sc && scrollRef.current) scrollRef.current.scrollTop = Number(sc)
    if (hook('DW_LIQ_DROPDOWN') === '1') setDrop(true)
    const hv = hook('DW_LIQ_HOVER')?.split(',')
    if (hv?.length === 2) setTimeout(() => {
      const x = Number(hv[0]), y = Number(hv[1]) - kTitleH - 1 + (scrollRef.current?.scrollTop ?? 0)
      if (x >= 14 && x < 14 + inner && y >= top && y < top + ch) chartApi.current?.setHover(x - 14, y - top)
      else setHoverHook({ x: x - 14, y: y - py })
    }, 100)
  }, [bars.length, VW])

  const label = instrumentLabel(ins, symbol)
  const titleRoomV = phone ? 0 : -1
  const abs = (b: B) => ({ position: 'absolute' as const, left: b[0], top: b[1], width: b[2], height: b[3] })
  return (
    <div ref={rootRef} className="mk-page">
      <div style={{ position: 'absolute', inset: 0 }}>
        <Painted deps={[dataTime, PW, PH]} paint={(g, w, h) => {
          paintBackdrop(g, w, h, kTitleH)
          const fy = h - kFooterH
          fill(g, R(0, fy, w, kFooterH), M('#060402')); fill(g, R(0, fy, w, 1), M('#15120a'))
          text(g, sans(9), M('#6d6d65'), 7, fy + 17, tt('Terminal Data · ') + (dataTime ? hms(dataTime) : dash))
          const bf = mono(9, 700, 1), t = tt('DELAYED'), bw = adv(bf, t) + 20, b = R(w - 8 - bw, fy + 2, bw, 20)
          rrect(g, b.x + 0.5, b.y + 0.5, b.w - 1, b.h - 1, 2); g.fillStyle = M('#0e0b03'); g.fill(); g.strokeStyle = M('#5e5222'); g.lineWidth = 1; g.stroke()
          ellipse(g, b.x + 7, b.y + b.h / 2, 2.3, 2.3, M('#ffd23a'))
          text(g, bf, M('#ffe278'), b.x + 12, b.y + b.h / 2 + 3.5, t)
        }} />
      </div>
      <div style={{ position: 'absolute', left: 0, right: 0, top: 0, height: kTitleH, zIndex: 3 }}>
        <TitleStrip title={tt('LIQUIDITY MAPPING — STOP POOLS & SWEEPS')} glyph="menu" height={kTitleH} room={titleRoomV}
          after={<InstrumentButton text={label} open={drop} onClick={() => setDrop((d) => !d)} />}
          right={<span style={{ font: '700 18px var(--mono)', color: M('#fffffc'), whiteSpace: 'nowrap' }}>{ok(last) ? num(last, dec) : dash}</span>} />
      </div>
      <div ref={scrollRef} className="mk-scroll-bar" style={{ position: 'absolute', left: 0, right: 0, top: kTitleH + 1, bottom: kFooterH }}>
        <div ref={viewRef} style={{ position: 'absolute', inset: 0, pointerEvents: 'none' }} />
        <div style={{ position: 'relative', height: contentH }}>
          <div style={{ position: 'absolute', left: 14, top: footY, width: noteW }}>
            <Painted deps={[noteLines.join('\n')]} style={{ height: noteLines.length * lineH(sans(9)) }} paint={(g) => noteLines.forEach((l, i) =>
              textIn(g, sans(9), M('#555349'), R(0, i * lineH(sans(9)), noteW, lineH(sans(9))), AL.L | AL.VC, l))} />
          </div>
          {kb.map((b, i) => (
            <div key={i} style={abs(b)}>
              <KpiCard label={kpis[i].label} value={kpis[i].value} valueColor={kpis[i].color} sub={kpis[i].sub} accent={kpis[i].accent} valuePx={22} valueWeight={700} labelPx={10} labelSpacing={2.5} tip={kpis[i].tip} />
            </div>
          ))}
          <div style={abs([14, top, inner, ch])}>
            <LiqChart bars={bars} pools={pools} pdh={an?.sessions?.pdh ?? null} pdl={an?.sessions?.pdl ?? null} last={last} dec={dec} resetKey={resetKey} status={status}
              onHeight={(h) => setUserH(h)} apiRef={(a) => { chartApi.current = a }} />
          </div>
          <div style={abs([14, py, inner, ph])}><LiquidityPanel d={pd} tab={tab} onTab={setTab} last={last} dec={dec} hoverHook={hoverHook} /></div>
        </div>
      </div>
      {drop ? (() => {
        const x = titleRight(tt('LIQUIDITY MAPPING — STOP POOLS & SWEEPS'), titleRoomV) + 18
        const w = phone ? Math.min(260, PW - 16) : 190, h = phone ? Math.min(380, PH - kTitleH - 8) : 258
        return <InstrumentDropdown x={phone ? Math.max(8, Math.min(x, PW - w - 8)) : x} y={kTitleH - 1} w={w} h={h} list={list} current={symbol}
          onPick={(s) => { setDrop(false); pick(s) }} onClose={() => setDrop(false)} />
      })() : null}
    </div>
  )
}
