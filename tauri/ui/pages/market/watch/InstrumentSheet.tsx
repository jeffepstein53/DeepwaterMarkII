// Full-page instrument sheet opened from a Markets Watch row (the Qt app's InstrumentSheet): fixed header (symbol, ×)
// over a scrolling grid of cards. Each card loads on its own: chart (candles), technical tiles (technical.read), index
// performance (computed here), seasonality (seasonality.paths), retail (retail.state), COT (cot.history), data compare
// (macro.forCurrency + checks.list), meeting compare (centralbanks.get).
import { useEffect, useId, useRef, useState } from 'react'
import { t, locale } from '../../../core/i18n'
import { hook, useEvent, usePage } from '../../../core/page'
import { useThemeRevision } from '../../../core/theme'
import { pct, num, signedNum } from '../../../core/format'
import { technical, type TechRead } from '../../../api/analytics'
import { candlesBetween, type Bar } from '../../../api/market'
import { seasonality } from '../../../api/seasonality'
import { retail, cot, catLongPct, type RetailState } from '../../../api/positioning'
import { forCurrency, indicatorInfos, macroStatus, type CurrencyMacro, type IndicatorInfo, type Ind, type Latest } from '../../../api/macro'
import { bank as cbBank } from '../../../api/centralbanks'
import { checksList, type CheckItem } from '../../../api/rates'
import { useSize, compact as isCompact } from '../kit/Painted'
import { M, sans, mono } from '../kit/qp'
import { find, marketLabel, currencyOf, wt, col, display, MAJORS } from './common'
import { CandleChart, type ChartApi } from './CandleChart'
import { RetailCard, CotCard, DataCompareCard, MeetingCard, TechTilesCard, IndexPerfCard, SeasonMonthCard, YearPathCard, fmtDay,
  type CardState, type RetailData, type CotSide, type CompareRow, type MeetingHalf, type Tile, type SeasonData } from './cards'
import { currencyIndex, rebased, alignPair, indexPairs, type PerfLine } from './calc'

const kHeader = 38, kM = 8, kRight = 384, kChartH = 644
export function legsOf(s: string): string[] { const i = find(s); return i?.category === 'Forex' ? [i.base, i.quote] : [currencyOf(s)] }
const BANKS: Record<string, string> = {
  USD: 'Federal Reserve', EUR: 'ECB', GBP: 'Bank of England', JPY: 'Bank of Japan', CHF: 'Swiss National Bank', CAD: 'Bank of Canada', AUD: 'Reserve Bank of Australia',
  NZD: 'Reserve Bank of New Zealand', CNH: "People's Bank of China", CNY: "People's Bank of China", MXN: 'Banxico', ZAR: 'South African Reserve Bank', TRY: 'CBRT',
  SEK: 'Riksbank', NOK: 'Norges Bank', SGD: 'MAS', HKD: 'HKMA', PLN: 'NBP', INR: 'RBI', BRL: 'BCB', KRW: 'Bank of Korea',
}
export const bankOf = (c: string) => (BANKS[c] ? wt(BANKS[c]) : c)
const COT_IDS: Record<string, string> = { SPX: 'ES', NDX: 'NQ', DOW: 'YM', RUT: 'RTY', NIKKEI: 'NIKKEI', VIX: 'VIX', COPPER: 'COPPER', NATGAS: 'NATGAS', CORN: 'CORN',
  WHEAT: 'WHEAT', SOYBEAN: 'SOY', DXY: 'USD', WTI: 'WTI' }

// ------------------------------------------------------------------ formats (macro::formatValue / formatPeriod)
let infos: IndicatorInfo[] = []
function formatValue(ind: Ind, v: number | null): string {
  if (v == null || !Number.isFinite(v)) return '—'
  const inf = infos.find((i) => i.ind === ind), d = inf?.decimals ?? 1
  const x = Math.abs(v) * Math.pow(10, d) < 0.5 ? 0 : v
  return x.toFixed(d) + (inf?.unit === '%' ? '%' : '')
}
const mon = (d: Date) => new Intl.DateTimeFormat(locale(), { month: 'short', timeZone: 'UTC' }).format(d)
function formatPeriod(iso: string | null, freq: string): string {
  if (!iso) return '—'
  const d = new Date(iso.slice(0, 10) + 'T12:00:00Z')
  if (freq === 'A') return String(d.getUTCFullYear())
  if (freq === 'Q') return t('economy', 'Q%1 %2', Math.floor(d.getUTCMonth() / 3) + 1, d.getUTCFullYear())
  if (freq === 'D') return `${d.getUTCDate()} ${mon(d)} ${d.getUTCFullYear()}`
  return `${mon(d)} ${d.getUTCFullYear()}`
}
function shortPeriod(iso: string | null, freq: string): string {
  if (!iso) return ''
  const d = new Date(iso.slice(0, 10) + 'T12:00:00Z'), yy = String(d.getUTCFullYear() % 100).padStart(2, '0')
  if (freq === 'A') return String(d.getUTCFullYear())
  if (freq === 'Q') return t('economy', 'Q%1 %2', Math.floor(d.getUTCMonth() / 3) + 1, yy)
  return freq === 'D' ? `${d.getUTCDate()} ${mon(d)}` : `${mon(d)} ${yy}`
}

function tileOf(key: string, r: TechRead, dp: number): Tile {
  const tl: Tile = { key, value: wt('Neutral'), bias: 0, tip: '' }
  if (key === 'TREND') {
    tl.value = r.trend === 'Bull' ? wt('Bullish') : r.trend === 'Bear' ? wt('Bearish') : wt('Neutral')
    tl.bias = r.trend === 'Bull' ? 1 : r.trend === 'Bear' ? -1 : 0
    tl.tip = wt('EMA20 %1 vs EMA50 %2: gap %3 (bullish ≥ +0.10 %, bearish ≤ −0.10 %).', num(r.ema20, dp), num(r.ema50, dp), pct(r.trendPct, 2))
  } else if (key === 'MOMENTUM') {
    tl.value = r.momentum === 'Overbought' ? wt('Overbought') : r.momentum === 'Oversold' ? wt('Oversold') : wt('Neutral')
    tl.tip = wt('RSI(14) %1 (overbought ≥ 70, oversold ≤ 30), ROC(10) %2.', num(r.rsi, 1), pct(r.roc10, 2))
  } else if (key === 'VOLATILITY') {
    tl.value = r.vol === 'High' ? wt('High') : r.vol === 'Low' ? wt('Low') : wt('Normal')
    tl.tip = wt('ATR14 %1 of price, percentile %2 of the last 252 days; 20-day realised volatility %3 annualised.', pct(r.atrPct, 2, false), num(r.atrPctile, 0), pct(r.volAnn, 1, false))
  } else if (key === 'VOLUME') {
    tl.value = r.volume === 'Above' ? wt('Above avg') : r.volume === 'Below' ? wt('Below avg') : r.volume === 'Average' ? wt('Average') : wt('N/A')
    tl.tip = r.volume === 'NA' ? wt('No usable traded volume for this market.') : wt("Last complete day's volume = %1× the 20-day mean (%2).", num(r.volRatio, 2), r.volTicker)
  } else if (key === 'STRUCTURE') {
    tl.value = r.structure === 'Bull' ? wt('Bullish') : r.structure === 'Bear' ? wt('Bearish') : wt('Ranging')
    tl.bias = r.structure === 'Bull' ? 1 : r.structure === 'Bear' ? -1 : 0
    tl.tip = wt('Last two 5-bar fractal swing highs and lows on daily bars: both higher bullish, both lower bearish.')
  } else {
    const s = r.liq?.state ?? 'None'
    tl.value = s === 'PoolAbove' ? wt('Pool above') : s === 'PoolBelow' ? wt('Pool below') : s === 'NearPool' ? wt('Near pool') : s === 'RecentlySwept' ? wt('Recently swept') : wt('No pool')
    tl.tip = wt('Liquidity pool engine on daily bars: %1 untested of %2 pools; nearest at %3 from the last close.', r.liq?.untested ?? 0, r.liq?.total ?? 0, pct(r.liq?.distPct, 2))
  }
  tl.tip += '\n' + wt('Same reads as Market › Technical Heatmap.')
  return tl
}

interface Card<T> { state: CardState; msg?: string; data: T }
export function InstrumentSheet({ symbol, onClose }: { symbol: string; onClose: () => void }) {
  useThemeRevision()
  const page = usePage()
  const [scrollRef, VW, VH] = useSize<HTMLDivElement>()
  const [chartReady, setChartReady] = useState(false)
  const [tech, setTech] = useState<Card<Tile[]>>({ state: 'loading', data: [] })
  const [perf, setPerf] = useState<Card<[PerfLine, PerfLine] | null>>({ state: 'computing', data: null })
  const [season, setSeason] = useState<Card<SeasonData | null>>({ state: 'loading', data: null })
  const [ret, setRet] = useState<Card<RetailData | null>>({ state: 'connecting', data: null })
  const [cotC, setCot] = useState<Card<CotSide[]>>({ state: 'connecting', data: [] })
  const [dataC, setData] = useState<Card<CompareRow[]>>({ state: 'loading', data: [] })
  const [halves, setHalves] = useState<MeetingHalf[]>([])
  const [closeHover, setCloseHover] = useState(false)
  const chartApi = useRef<ChartApi | null>(null)
  const gen = useRef(0)
  const frozen = !!hook('DW_WATCH_LOADING')
  const legs = legsOf(symbol), ins = find(symbol)

  // ------------------------------------------------------------------ loads
  useEffect(() => {
    const g = ++gen.current
    const live = () => g === gen.current
    setChartReady(false)
    scrollRef.current?.scrollTo({ top: 0 })
    setTech({ state: 'loading', data: [] }); setPerf({ state: 'computing', msg: wt('Computing relative performance...'), data: null })
    setSeason({ state: 'loading', data: null }); setRet({ state: 'connecting', data: null })
    setCot({ state: 'connecting', data: (legs.length === 2 ? legs : [marketLabel(symbol).toUpperCase()]).map((l) => ({ label: l, longPct: null, shortPct: null, reportDate: null, tip: '' })) })
    setData({ state: 'loading', data: [] })
    setHalves(legs.map((l) => ({ name: bankOf(l), state: 'connecting', msg: '', meeting: null, buckets: [], source: '' })))
    if (frozen) { setRet({ state: 'notConnected', data: null }); return }
    // technical tiles
    technical.read(symbol).then((r) => {
      if (!live()) return
      if (!r.ok) {
        // Qt: a failed download says "Daily history unavailable (…)"; a failed read shows its own error ("not enough history")
        const own = r.error === t('technical', 'not enough history')
        setTech({ state: 'message', msg: !r.error ? wt('Not enough daily history') : own ? r.error : wt('Daily history unavailable (%1)', r.error), data: [] }); return
      }
      const dp = find(symbol)?.decimals ?? 2
      const tiles = ['TREND', 'MOMENTUM', 'VOLATILITY', 'VOLUME', 'STRUCTURE', 'LIQUIDITY'].map((k) => tileOf(k, r, dp))
      setTech({ state: tiles.length ? 'ready' : 'message', msg: wt('Not enough daily history'), data: tiles })
    }).catch((e) => live() && setTech({ state: 'message', msg: wt('Daily history unavailable (%1)', String(e?.message ?? e)), data: [] }))
    // seasonality
    seasonality.paths(symbol, 16).then((p) => {
      if (!live()) return
      const ds = p.dataset
      if (p.error || !ds.years.length) {
        const m = !p.error ? wt('Not enough daily history') : wt('Daily history unavailable')
        setSeason({ state: 'message', msg: m, data: null }); return
      }
      const fin = ds.years.filter((y) => y.finished)
      const cur = ds.today ? Number(ds.today.slice(0, 4)) : new Date().getFullYear()
      const month = new Array(12).fill(null) as (number | null)[], monthN = new Array(12).fill(0)
      for (const m of p.monthly) if (m.month >= 1 && m.month <= 12) { month[m.month - 1] = m.mean; monthN[m.month - 1] = m.n }
      const sd: SeasonData = { firstYear: ds.years[0].year, lastYear: ds.years[ds.years.length - 1].year, pathFirstYear: fin[0]?.year ?? 0, pathLastYear: fin[fin.length - 1]?.year ?? 0,
        currentYear: cur, month, monthN, avgPath: p.smooth, curPath: p.years.find(([y]) => y === cur)?.[1] ?? [] }
      setSeason({ state: 'ready', data: sd })
    }).catch(() => live() && setSeason({ state: 'message', msg: wt('Daily history unavailable'), data: null }))
    // index performance
    const from = Date.UTC(2017, 0, 1) / 1000, to = Math.floor(Date.now() / 1000)
    const fxIndex = ins?.category === 'Forex' && MAJORS.includes(ins.base) && MAJORS.includes(ins.quote)
    let need: string[] = [], bench = ''
    if (fxIndex) { for (const s of [...indexPairs(ins!.base), ...indexPairs(ins!.quote)]) if (!need.includes(s)) need.push(s) }
    else {
      const c = ins?.category
      bench = !ins ? 'SPX' : c === 'Stock' ? 'SPX' : c === 'Index' ? (ins.symbol === 'SPX' ? 'NDX' : 'SPX') : c === 'Crypto' ? (ins.symbol === 'BTCUSD' ? 'NDX' : 'BTCUSD')
        : c === 'Commodity' ? (ins.symbol === 'XAUUSD' ? 'DXY' : 'XAUUSD') : c === 'Forex' ? 'DXY' : 'SPX'
      need = [symbol, bench]
    }
    const bars = new Map<string, Bar[]>()
    Promise.all(need.map((sym) => candlesBetween(sym, '1d', from, to).then((s) => { if (!s.error && s.bars.length) bars.set(sym, s.bars) }).catch(() => {}))).then(() => {
      if (!live()) return
      let a: PerfLine, b: PerfLine
      if (fxIndex) {
        const qa = new Map<string, Bar[]>(), ba = new Map<string, Bar[]>()
        for (const p of indexPairs(ins!.quote)) if (bars.has(p)) qa.set(p, bars.get(p)!)
        for (const p of indexPairs(ins!.base)) if (bars.has(p)) ba.set(p, bars.get(p)!)
        a = currencyIndex(ins!.quote, qa, from); b = currencyIndex(ins!.base, ba, from)
      } else {
        a = rebased(bench === 'SPX' || bench === 'NDX' || bench === 'DXY' ? (find(bench)?.name ?? bench) : display(bench), bars.get(bench) ?? [], from)
        b = rebased(ins && ins.category !== 'Forex' && ins.category !== 'Crypto' ? ins.name : display(symbol), bars.get(symbol) ?? [], from)
      }
      alignPair(a, b)
      if (a.pct.length < 20 || b.pct.length < 20) setPerf({ state: 'message', msg: wt('Not enough daily history to compare'), data: null })
      else setPerf({ state: 'ready', data: [a, b] })
    })
    // COT
    ;(async () => {
      const ids: string[] = [], labels: string[] = []
      if (ins?.category === 'Forex') {
        const mk = await cot.markets().catch(() => [])
        for (const l of legs) { ids.push(mk.some((m) => m.id === l) ? l : ''); labels.push(l) }
      } else {
        let id = COT_IDS[symbol] ?? ''
        if (!id) id = (await cot.marketForSymbol(symbol).catch(() => null))?.id ?? ''
        ids.push(id); labels.push(marketLabel(symbol).toUpperCase())
      }
      if (!live()) return
      if (!ids.some((i) => i)) { setCot({ state: 'message', msg: wt('No CFTC futures contract for %1', marketLabel(symbol)), data: [] }); return }
      const sides: CotSide[] = labels.map((l) => ({ label: l, longPct: null, shortPct: null, reportDate: null, tip: '' }))
      await Promise.all(ids.map(async (id, i) => {
        if (!id) { sides[i].tip = wt('No standalone CFTC contract'); return }
        try {
          const h = await cot.history(id)
          const w = h.weeks[h.weeks.length - 1]
          if (!h.error && w && w.legacy.length > 1) {
            const nc = w.legacy[1], lp = catLongPct(nc)
            sides[i].longPct = lp; sides[i].shortPct = lp == null ? null : 100 - lp; sides[i].reportDate = w.date
            sides[i].tip = wt('%1 · non-commercial long %2 / short %3 contracts (week %4 / %5)\nCFTC legacy report', h.market.contract, num(nc.lng.pos, 0), num(nc.sht.pos, 0), signedNum(nc.lng.chg, 0), signedNum(nc.sht.chg, 0))
          } else sides[i].tip = h.error
        } catch (e) { sides[i].tip = String((e as Error)?.message ?? e) }
      }))
      if (!live()) return
      if (sides.some((x) => x.longPct != null)) setCot({ state: 'ready', data: sides })
      else setCot({ state: 'message', msg: wt('CFTC report unavailable'), data: [] })
    })()
    feedRetail(); feedMacro(); feedMeetings()
  }, [symbol])

  const feedRetail = () => {
    const g = gen.current
    retail.state().then((r: RetailState) => {
      if (g !== gen.current) return
      const connected = r.state === 'connected' || r.fixture
      if (!connected) {
        if (r.state === 'loggingIn') { setRet({ state: 'connecting', data: null }); return }
        setRet({ state: 'notConnected', msg: wt('Connect in Positioning › Retail Sentiment'), data: null }); return
      }
      if (!r.symbols.length) { setRet({ state: 'connecting', data: null }); return }
      const s = r.symbols.find((x) => x.name.toUpperCase() === (ins?.symbol ?? symbol).toUpperCase())
      if (!s || s.longPct == null) { setRet({ state: 'message', msg: wt('Myfxbook publishes no outlook for %1', marketLabel(symbol)), data: null }); return }
      setRet({ state: 'ready', data: { longPct: s.longPct, shortPct: s.shortPct ?? 100 - s.longPct, source: wt('Myfxbook community outlook'), updated: r.time } })
    }).catch(() => {})
  }
  const feedMacro = async () => {
    const g = gen.current
    try {
      if (!infos.length) infos = await indicatorInfos()
      const [cm, checks, st] = await Promise.all([Promise.all(legs.map((l) => forCurrency(l))), checksList().then((c) => c.items).catch(() => [] as CheckItem[]), macroStatus().catch(() => null)])
      if (g !== gen.current) return
      const item = (ccy: string, fig: string) => checks.find((c) => c.ccy === ccy && c.figure === fig)
      const checkTip = (ccy: string, fig: string) => item(ccy, fig)?.tip ?? ''
      const differs = (ccy: string, fig: string) => item(ccy, fig)?.verdict === 'Differ'
      const rows: CompareRow[] = [wt('Interest Rate'), wt('GDP (Quarter q/q)'), wt('Inflation Rate (Annual)'), wt('Unemployment Rate'), wt('Business Confidence (OECD)')]
        .map((label) => ({ label, values: [], tips: [], dates: [], differs: [] }))
      let any = false
      const figures = ['GDP q/q', 'CPI y/y', 'Unemployment']
      for (const c of cm as CurrencyMacro[]) {
        const checked = (tx: string, fig: string) => { const k = tx ? checkTip(c.currency, fig) : ''; return k ? tx + '\n' + k : tx }
        const pValid = c.policy.rate != null && Number.isFinite(c.policy.rate)
        rows[0].dates.push(pValid ? shortPeriod(c.policy.asOf, 'D') : '')
        rows[0].differs.push(differs(c.currency, 'Policy rate'))
        if (pValid) { rows[0].values.push(num(c.policy.rate, 2) + '%'); rows[0].tips.push(checked(`${fmtDay(c.policy.asOf, 'dd MMM yyyy')} · ${c.policy.sourceName}`, 'Policy rate')); any = true }
        else { rows[0].values.push('—'); rows[0].tips.push('') }
        const cells: [Ind, Latest][] = [['GdpQoq', c.gdpQoq], ['Inflation', c.inflation], ['Unemployment', c.unemployment], ['BusinessConf', c.businessConfidence]]
        cells.forEach(([ind, l], k) => {
          const valid = l.value != null && Number.isFinite(l.value)
          let tip = valid ? `${formatPeriod(l.period, l.freq)} · ${l.source}` : ''
          rows[k + 1].values.push(valid ? formatValue(ind, l.value) : '—')
          if (k === 3) tip += (tip ? '\n' : '') + wt('100 = long-run average. ') + c.pmiNote
          else tip = checked(tip, figures[k])
          rows[k + 1].differs.push(k < 3 && differs(c.currency, figures[k]))
          rows[k + 1].tips.push(tip)
          rows[k + 1].dates.push(valid ? shortPeriod(l.period, l.freq) : '')
          any ||= valid
        })
      }
      if (!any) {
        if (st?.loading) setData({ state: 'connecting', data: [] })
        else setData({ state: 'message', msg: wt('No macro data for %1', legs.join(' / ')), data: [] })
        return
      }
      setData({ state: 'ready', data: rows })
    } catch { /* the next macro event retries */ }
  }
  const feedMeetings = async () => {
    const g = gen.current
    const labels = ['-50+bps', '-25bps', wt('No change'), '+25bps', '+50+bps']
    const out: MeetingHalf[] = await Promise.all(legs.map(async (l) => {
      const name = bankOf(l)
      const b = await cbBank(l).catch(() => null)
      if (!b) return { name, state: 'message' as CardState, msg: wt('No central-bank data for %1', l), meeting: null, buckets: [], source: '' }
      const o = b.nextOdds
      if (b.priced && o?.valid) {
        const v = [o.cut50, o.cut25, o.hold, o.hike25, o.hike50]
        return { name, state: 'ready' as CardState, msg: '', meeting: b.nextMeeting?.decision ?? null, source: b.pricingSource, buckets: labels.map((label, k) => ({ label, prob: v[k] == null ? null : v[k]! * 100 })) }
      }
      const reading = b.pricingNote === t('economy', 'Reading what the market prices…')
      return { name, state: (reading ? 'message' : 'notConnected') as CardState, msg: b.pricingNote || wt('No market pricing for this bank yet.'), meeting: null, buckets: [], source: '' }
    }))
    if (g === gen.current) setHalves(out)
  }
  useEvent('retail', () => feedRetail())
  useEvent('macro', () => feedMacro())
  useEvent('centralbanks', () => feedMeetings())
  const owner = 'market/markets-watch#sheet#' + useId()   // one per sheet (the page's, a Markets Watch widget's)
  useEffect(() => {
    if (!page.active) return
    retail.setActive(owner, true).catch(() => {})
    return () => { retail.setActive(owner, false).catch(() => {}) }
  }, [page.active])
  useEffect(() => {
    if (!page.focused) return
    const f = (e: KeyboardEvent) => { if (e.key === 'Escape' && !(document.activeElement instanceof HTMLInputElement)) onClose() }
    window.addEventListener('keydown', f)
    return () => window.removeEventListener('keydown', f)
  }, [page.focused, onClose])
  // hooks
  useEffect(() => {
    const y = Number(hook('DW_WATCH_SCROLL') ?? 0)
    const tm: number[] = []
    if (y > 0) tm.push(window.setTimeout(() => scrollRef.current?.scrollTo({ top: y }), 4000))
    const h = hook('DW_WATCH_HOVER')
    if (h) { const [x, yy] = h.split(',').map(Number); tm.push(window.setTimeout(() => chartApi.current?.hoverAt(x, yy), 4500)) }
    return () => tm.forEach(clearTimeout)
  }, [])

  // ------------------------------------------------------------------ layout
  const W = VW || 1600, vh = VH || 928
  const stacked = W < 1180, wide = W > 1700, phone = isCompact(W)
  const right = wide ? Math.max(kRight, Math.min(560, Math.floor(W * 0.24))) : kRight
  let topH = stacked ? Math.max(300, Math.min(kChartH, vh - 2 * kM)) : Math.max(590, Math.min(kChartH, vh - 2 * kM))
  if (vh > 1000) topH = Math.min(Math.floor(vh * 0.69), 900)
  if (phone) topH = Math.max(300, Math.min(640, Math.floor(vh * 0.75)))
  const sc = topH / kChartH
  const chartH = chartReady ? topH : Math.floor((topH * 586) / kChartH)
  const full = chartReady
  type B = [number, number, number, number]
  const box: Record<string, B> = {}
  let y = kM
  if (!stacked) {
    const chartW = W - 2 * kM - kM - right
    box.chart = [kM, y, chartW, chartH]
    const rx = kM + chartW + kM
    const ch = full || cotC.state === 'ready' ? Math.max(160, Math.round(179 * sc)) : 160
    const dh = full || dataC.state === 'ready' ? Math.max(178, Math.round(178 * sc)) : 68
    const rh = full || ret.state === 'ready' ? topH - ch - dh - 2 * kM : 93
    let ry = y
    box.retail = [rx, ry, right, rh]; ry += rh + kM
    box.cot = [rx, ry, right, ch]; ry += ch + kM
    box.data = [rx, ry, right, dh]; ry += dh
    y += Math.max(chartH, ry - y) + 10
  } else if (phone) {
    box.chart = [kM, y, W - 2 * kM, chartH]; y += chartH + kM
    const rh = full ? 270 : 160, ch = full ? 210 : 160, dh = full || dataC.state === 'ready' ? 200 : 100
    box.retail = [kM, y, W - 2 * kM, rh]; y += rh + kM
    box.cot = [kM, y, W - 2 * kM, ch]; y += ch + kM
    box.data = [kM, y, W - 2 * kM, dh]; y += dh + 10
  } else {
    box.chart = [kM, y, W - 2 * kM, chartH]; y += chartH + kM
    const cw = Math.floor((W - 4 * kM) / 3), cw3 = W - 2 * kM - 2 * (cw + kM), h = full ? 270 : 160
    box.retail = [kM, y, cw, h]; box.cot = [kM + cw + kM, y, cw, h]; box.data = [kM + 2 * (cw + kM), y, cw3, h]
    y += h + 10
  }
  const th = tech.state === 'ready' ? (phone ? 93 + 53 : 93) : 67
  box.tech = [kM, y, W - 2 * kM, th]; y += th + kM
  const pair = (a: string, b: string, h: number) => {
    if (stacked) { box[a] = [kM, y, W - 2 * kM, h]; y += h + kM; box[b] = [kM, y, W - 2 * kM, h]; y += h + kM; return }
    const half = Math.floor((W - 3 * kM) / 2), half2 = W - 3 * kM - half
    box[a] = [kM, y, half, h]; box[b] = [kM + half + kM, y, half2, h]; y += h + kM
  }
  pair('perf', 'meeting', 277); pair('month', 'path', 293)
  const abs = (b: B) => ({ position: 'absolute' as const, left: b[0], top: b[1], width: b[2], height: b[3] })
  const head = marketLabel(symbol) + (ins?.category === 'Stock' ? '  ·  ' + ins.name : '')
  return (
    <div style={{ position: 'absolute', inset: 0, background: M('#040300') }}>
      <div style={{ position: 'absolute', left: 0, right: 0, top: 0, height: kHeader - 1, background: col.sheetStrip() }}>
        <div style={{ position: 'absolute', left: 10, top: 0, height: kHeader - 1, display: 'flex', alignItems: 'center', font: sans(13, 700).css, color: M('#ebe4da'), whiteSpace: 'pre' }}>{head}</div>
        <div onMouseEnter={() => setCloseHover(true)} onMouseLeave={() => setCloseHover(false)} onClick={onClose}
          style={{ position: 'absolute', right: 6, top: 4, width: 30, height: 30, cursor: 'pointer' }}>
          <svg width="30" height="30"><g stroke={closeHover ? M('#e8e4dc') : M('#6e6b64')} strokeWidth="1.3"><line x1="10.5" y1="9.5" x2="19.5" y2="18.5" /><line x1="10.5" y1="18.5" x2="19.5" y2="9.5" /></g></svg>
        </div>
      </div>
      <div style={{ position: 'absolute', left: 0, right: 0, top: kHeader - 2, height: 2, background: M('#242114') }} />
      <div ref={scrollRef} className="mk-scroll" style={{ position: 'absolute', left: 0, right: 0, top: kHeader, bottom: 0 }}>
        <div style={{ position: 'relative', height: y }}>
          <div style={abs(box.chart)}><CandleChart symbol={symbol} frozen={frozen} onLoaded={(ok2) => setChartReady(ok2)} apiRef={(a) => { chartApi.current = a }} /></div>
          <div style={abs(box.retail)}><RetailCard state={ret.state} message={ret.msg} source={wt('Myfxbook community outlook')} d={ret.data} /></div>
          <div style={abs(box.cot)}><CotCard state={cotC.state} message={cotC.msg} source={wt('CFTC Commitments of Traders')} sides={cotC.data} /></div>
          <div style={abs(box.data)}><DataCompareCard state={dataC.state} message={dataC.msg} source={wt('Macro releases')} cols={legs} rows={dataC.data} /></div>
          <div style={abs(box.tech)}><TechTilesCard state={tech.state} message={tech.msg} tiles={tech.data} cols={phone ? 3 : 0} /></div>
          <div style={abs(box.perf)}><IndexPerfCard state={perf.state} message={perf.msg} a={perf.data?.[0] ?? null} b={perf.data?.[1] ?? null} /></div>
          <div style={abs(box.meeting)}><MeetingCard halves={halves} source={wt('Rate futures')} /></div>
          <div style={abs(box.month)}><SeasonMonthCard state={season.state} message={season.msg} s={season.data} /></div>
          <div style={abs(box.path)}><YearPathCard state={season.data && !season.data.pathLastYear ? 'message' : season.state} message={season.data && !season.data.pathLastYear ? wt('Not enough daily history') : season.msg} s={season.data} /></div>
        </div>
      </div>
    </div>
  )
}
export { mono }
