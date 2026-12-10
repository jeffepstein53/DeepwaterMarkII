// Market › Seasonality ("Seasonality Lab", port of the Qt app's src/pages/market/seasonality): average calendar-year
// path of one instrument over 10–20 years with win rate, best/worst month, volatility ratio, weekday / month / per-year
// bars and risk metrics, all recomputed for the chosen period (Full, H1, H2, Q1–Q4 or a range dragged on the chart).
// Settings: market.seasonality.asset, .years, .outliers.
// Hooks: DW_SEASON_PERIOD=H1|…|<a>-<b>, DW_SEASON_MENU=asset|years|filter|compare, DW_SEASON_HOVER=x,y, DW_SEASON_SCROLL=px,
// DW_SEASON_ASSET=<symbol>, DW_SEASON_COMPARE=<symbol>, DW_SEASON_TOGGLES=actual,index.
import { useEffect, useMemo, useRef, useState } from 'react'
import { hook } from '../../../core/page'
import { useSetting } from '../../../core/settings'
import { instruments, type Instrument } from '../../../core/quotes'
import { useThemeRevision } from '../../../core/theme'
import { seasonality, PRESETS, isFull, monthAxis, weekdayAxis, periodPill, dateLabel, type Paths, type Period, type Stats } from '../../../api/seasonality'
import { useSize } from '../kit/Painted'
import '../market.css'
import { ToolBar, Menu, TrendCard, WinCard, BarCard, RiskCard, IT, col, ts, signedPct, toolPlace, riskHeight, type MenuRow } from './widgets'
import { useLinked } from '../../../widgets/links'

const MAJORS = ['EURUSD', 'GBPUSD', 'USDJPY', 'USDCHF', 'USDCAD', 'AUDUSD', 'NZDUSD', 'EURGBP', 'EURJPY']
const display = (i: Instrument | undefined, s: string) => (i ? (i.category === 'Forex' ? `${i.base}/${i.quote}` : i.symbol) : s)
const tag = (c: Instrument['category']) => ({ Forex: 'FX', Index: ts('INDEX'), Commodity: ts('CMDTY'), Stock: ts('STOCK'), Crypto: 'CRYPTO', Bond: ts('BOND') }[c])
const KINDS = ['Full', 'H1', 'H2', 'Q1', 'Q2', 'Q3', 'Q4'] as const

export default function SeasonalityPage() {
  useThemeRevision()
  const [symbol, setOwn] = useSetting<string>('market.seasonality.asset', 'EURUSD')
  // on a custom tab, shared with the widgets linked to it by instrument (widgets/links.ts): one of its list (any while the list loads: it falls back to EURUSD if unknown)
  const [, setSymbol] = useLinked('instrument', [symbol, setOwn], (v) => (!list.length || list.some((i) => i.symbol === v) ? v : null))
  const [nYearsRaw, setNYears] = useSetting<number>('market.seasonality.years', 20)
  const nYears = [10, 15, 20].includes(Number(nYearsRaw)) ? Number(nYearsRaw) : 20
  const [outliers, setOutliers] = useSetting<boolean>('market.seasonality.outliers', false)
  const [list, setList] = useState<Instrument[]>([])
  useEffect(() => { instruments().then((l) => setList([...MAJORS.map((s) => l.find((i) => i.symbol === s)!).filter(Boolean), ...l.filter((i) => !MAJORS.includes(i.symbol))])).catch(console.error) }, [])
  const ins = list.find((i) => i.symbol === symbol)
  useEffect(() => { if (list.length && !ins) setOwn('EURUSD') }, [list])
  const disp = display(ins, symbol)
  const [compareSym, setCompareSym] = useState('')
  const cmpIns = list.find((i) => i.symbol === compareSym)
  const [actualOn, setActualOn] = useState(false)
  const [indexOn, setIndexOn] = useState(false)
  const [period, setPeriodState] = useState<Period>(PRESETS.Full)
  const [segClicked, setSegClicked] = useState(false)
  const [paths, setPaths] = useState<Paths | null>(null)
  const [cmpPaths, setCmpPaths] = useState<Paths | null>(null)
  const [status, setStatus] = useState('')
  const [failed, setFailed] = useState(false)
  const [stats, setStats] = useState<Stats | null>(null)
  const [reload, setReload] = useState(0)
  const seq = useRef(0)
  useEffect(() => {
    const n = ++seq.current
    setPaths(null); setStats(null); setFailed(false)
    setStatus(ts('Loading daily history of %1…', disp))
    seasonality.paths(symbol, nYears).then((p) => {
      if (n !== seq.current) return
      if (p.error || p.closes < 30) { setFailed(true); setStatus(ts('No daily history for %1 (Yahoo Finance: %2)', disp, p.error || ts('too short'))); return }
      if (!p.dataset.years.length || !p.average.some((v) => v != null)) { setFailed(true); setStatus(ts('Not enough daily history for a seasonal average')); return }
      setStatus(''); setPaths(p)
    }).catch((e) => { if (n === seq.current) { setFailed(true); setStatus(String(e)) } })
  }, [symbol, nYears, reload])
  const cseq = useRef(0)
  useEffect(() => {
    const n = ++cseq.current
    setCmpPaths(null)
    if (!compareSym) return
    seasonality.paths(compareSym, nYears).then((p) => { if (n === cseq.current) setCmpPaths(p) }).catch(() => {})
  }, [compareSym, nYears, reload])
  // bumped before the paths check too: paths cleared by a new symbol drop the old symbol's stats still in flight
  const sseq = useRef(0)
  useEffect(() => {
    const n = ++sseq.current
    if (!paths) return
    seasonality.stats(symbol, nYears, period, outliers).then((s) => { if (n === sseq.current) setStats(s) })
      .catch((e) => { if (n === sseq.current) console.error(e) })
  }, [paths, period, outliers])
  const setPeriod = (p: Period, clicked: boolean) => {
    setPeriodState(p)
    const seg = KINDS.findIndex((k) => PRESETS[k].a === p.a && PRESETS[k].b === p.b)
    setSegClicked(clicked && seg !== 0)
  }
  const segIndex = KINDS.findIndex((k) => PRESETS[k].a === period.a && PRESETS[k].b === period.b)

  // derived for the cards
  const now = new Date()
  const year = now.getFullYear()
  const ds = paths?.dataset
  const todaySlot = ds?.last && Number(ds.last.slice(0, 4)) === year ? Math.round((Date.UTC(2000, now.getMonth(), now.getDate()) - Date.UTC(2000, 0, 1)) / 86400000) : -1
  const compareOk = !!cmpPaths && !cmpPaths.error && cmpPaths.closes >= 30 && cmpPaths.dataset.years.length > 0
  const compareErr = compareSym && cmpPaths && !compareOk ? ts('%1: no daily history (%2)', display(cmpIns, compareSym), cmpPaths.error || ts('too short')) : ''
  const actualPath = actualOn && paths ? paths.years.find(([y]) => y === year)?.[1] ?? [] : []
  const nUsed = ds?.years.length ?? nYears
  const title = ts('SEASONAL TREND OF %1 OVER %2 YEARS', disp.toUpperCase(), paths ? nUsed : nYears)
  const sub = ds?.first && ds.last ? `(${dateLabel(ds.first)} - ${dateLabel(ds.last)})${compareErr ? '  ·  ' + compareErr : ''}` : ''
  const pill = isFull(period) ? '' : periodPill(period)
  const cardStatus = failed ? '—' : stats ? '' : ts('Loading…')
  const weekdayNames = [1, 2, 3, 4, 5].map(weekdayAxis)

  // ------------------------------------------------------------------------ layout
  const [rootRef, W, H] = useSize<HTMLDivElement>()
  const phone = (W > 0 && W < 760) || (H > 0 && H < 420)
  const texts = { asset: disp, years: ts('%1 years', nYears), compare: compareSym ? display(cmpIns, compareSym) : '', actual: ts('%1 actual', year) }
  const toolH = phone ? toolPlace(W, true, texts).height : 39
  const top = phone ? 31 : 70
  const viewH = H - top
  const lay = useMemo(() => {
    const m = 10, gap = 11, advH = 315
    const out: Record<string, [number, number, number, number]> = {}
    let sumY = 34, advY = 0, height = 0
    if (phone) {
      sumY = toolH + 26
      let y = sumY + 17
      const trendH = Math.min(W < 760 ? 440 : 493, Math.max(300, viewH - 24))
      out.trend = [m, y, W - 2 * m, trendH]; y += trendH + gap
      const winH = W < 760 ? 493 : 320
      out.win = [m, y, W - 2 * m, winH]; y += winH
      advY = y + 24
      const t2 = advY + 18
      if (W < 760) {
        let yy = t2
        for (const k of ['weekday', 'month', 'years']) { out[k] = [m, yy, W - 2 * m, advH]; yy += advH + 10 }
        const rh = riskHeight(stats, W - 2 * m)
        out.risk = [m, yy, W - 2 * m, rh]; height = yy + rh + 12
      } else {
        const half = Math.floor((W - 2 * m - gap) / 2)
        out.weekday = [m, t2, half + 1, advH]; out.month = [m + half + 1 + gap, t2, W - 2 * m - half - 1 - gap, advH]
        out.years = [m, t2 + advH + 10, half + 1, advH]; out.risk = [m + half + 1 + gap, t2 + advH + 10, W - 2 * m - half - 1 - gap, advH]
        height = t2 + 2 * advH + 19
      }
      return { out, sumY, advY, height }
    }
    let y = 51, sumBottom
    if (W < 1200) {
      out.trend = [m, y, W - 2 * m, 493]; out.win = [m, y + 493 + gap, W - 2 * m, 320]; sumBottom = y + 493 + gap + 320
    } else {
      let h = 493
      if (W >= 2200) h = Math.max(493, viewH - 51 - 24 - 18 - advH - 20)
      out.trend = [m, y, W - 2 * m - gap - 430, h]; out.win = [W - m - 430, y, 430, h]; sumBottom = y + h
    }
    advY = sumBottom + 24
    const t2 = advY + 18
    if (W >= 2200) {
      const cw = Math.floor((W - 2 * m - 3 * gap) / 4)
      ;['weekday', 'month', 'years', 'risk'].forEach((k, i) => { out[k] = [m + i * (cw + gap), t2, i === 3 ? W - 2 * m - 3 * (cw + gap) : cw, advH] })
      height = t2 + advH + 9
    } else {
      const half = Math.floor((W - 2 * m - gap) / 2)
      out.weekday = [m, t2, half + 1, advH]; out.month = [m + half + 1 + gap, t2, W - 2 * m - half - 1 - gap, advH]
      out.years = [m, t2 + advH + 10, half + 1, advH]; out.risk = [m + half + 1 + gap, t2 + advH + 10, W - 2 * m - half - 1 - gap, advH]
      height = t2 + 2 * advH + 19
    }
    return { out, sumY, advY, height }
  }, [W, H, phone, toolH, stats, viewH])

  // ------------------------------------------------------------------------ menus
  const [menu, setMenu] = useState<{ item: number; x: number; y: number } | null>(null)
  const pageRef = useRef<HTMLDivElement>(null)
  const scrollRef = useRef<HTMLDivElement>(null)
  const openMenu = (item: number, rect: [number, number, number, number]) => {
    const pr = pageRef.current!.getBoundingClientRect()
    let x = rect[0] - pr.left, y = 70
    if (phone) { y = rect[1] - pr.top + rect[3] + 3; x = Math.max(4, Math.min(x, Math.max(4, W - 206))) }
    setMenu({ item, x: item === IT.Years || item === IT.Filter ? x + 1 : x, y })
  }
  const step = (d: number) => {
    if (!list.length) return
    const i = Math.max(0, list.findIndex((x) => x.symbol === symbol))
    setSymbol(list[(i + d + list.length) % list.length].symbol)
  }
  const toolClick = (item: number, rect: [number, number, number, number]) => {
    if (item === IT.Asset || item === IT.Years || item === IT.Filter || item === IT.Compare) { if (menu?.item === item) setMenu(null); else openMenu(item, rect); return }
    if (item === IT.Prev) step(-1)
    else if (item === IT.Next) step(1)
    else if (item === IT.Actual) setActualOn((v) => !v)
    else if (item === IT.Index) setIndexOn((v) => !v)
    else if (item === IT.Refresh) setReload((n) => n + 1)
    else if (item >= IT.Seg && item < IT.Seg + 7) setPeriod(PRESETS[KINDS[item - IT.Seg]], true)
  }
  const assetRows: MenuRow[] = list.map((i) => ({ text: display(i, i.symbol), tag: tag(i.category), key: i.symbol, hint: i.name + ' ' + i.yahoo }))
  let menuEl = null
  if (menu) {
    const close = () => setMenu(null)
    if (menu.item === IT.Asset) menuEl = <Menu x={menu.x} y={menu.y} width={202} rows={assetRows} selected={assetRows.findIndex((r) => r.key === symbol)} search onClose={close}
      onPick={(k) => { close(); if (k && k !== symbol) setSymbol(k) }} />
    else if (menu.item === IT.Compare) {
      const rows = [{ text: ts('None'), tag: '', key: 'none', hint: '' }, ...assetRows]
      menuEl = <Menu x={menu.x} y={menu.y} width={202} rows={rows} selected={compareSym ? rows.findIndex((r) => r.key === compareSym) : 0} search onClose={close}
        onPick={(k) => { close(); if (k) setCompareSym(k === 'none' ? '' : k) }} />
    } else if (menu.item === IT.Years) {
      const rows = [10, 15, 20].map((y) => ({ text: ts('%1 years', y), tag: '', key: String(y), hint: '' }))
      menuEl = <Menu x={menu.x} y={menu.y} width={202} rows={rows} selected={[10, 15, 20].indexOf(nYears)} search={false} rowFont={'400 13px "JetBrains Mono"'} strong onClose={close}
        onPick={(k) => { close(); if (k && Number(k) !== nYears) setNYears(Number(k)) }} />
    } else if (menu.item === IT.Filter) {
      const c = document.createElement('canvas').getContext('2d')!; c.font = '500 12px Rajdhani'
      const w = Math.max(202, c.measureText(ts('Exclude outlier years (>1.5σ)')).width + 64)
      const fx = phone ? Math.max(4, Math.min(menu.x, W - w - 4)) : menu.x
      menuEl = <Menu x={fx} y={menu.y} width={Math.min(w, W - fx - (phone ? 4 : 12))} search={false} rowFont={'500 12px Rajdhani'}
        rows={[{ text: ts('All years'), tag: '', key: 'all', hint: '' }, { text: ts('Exclude outlier years (>1.5σ)'), tag: '', key: 'outliers', hint: '' }]}
        selected={outliers ? 1 : 0} note={ts('Affects “Average return by month” only – recomputed from real per-year returns.')} onClose={close}
        onPick={(k) => { close(); if (k) setOutliers(k === 'outliers') }} />
    }
  }
  useEffect(() => { if (phone && menu) { const el = scrollRef.current; const f = () => setMenu(null); el?.addEventListener('scroll', f); return () => el?.removeEventListener('scroll', f) } }, [phone, menu])

  // ------------------------------------------------------------------------ hooks
  const hooked = useRef(false)
  const [trendHover, setTrendHover] = useState<{ x: number; y: number } | null>(null)
  const [toolHover, setToolHover] = useState<{ x: number; y: number } | null>(null)
  useEffect(() => {
    if (hooked.current || !list.length || !W) return
    hooked.current = true
    const a = hook('DW_SEASON_ASSET')?.toUpperCase()
    if (a && list.find((i) => i.symbol === a)) setSymbol(a)
    const cmp = hook('DW_SEASON_COMPARE')?.toUpperCase()
    if (cmp && list.find((i) => i.symbol === cmp)) setCompareSym(cmp)
    const tg = hook('DW_SEASON_TOGGLES') ?? ''
    if (tg.includes('actual')) setActualOn(true)
    if (tg.includes('index')) setIndexOn(true)
    const per = hook('DW_SEASON_PERIOD')
    if (per) {
      const k = KINDS.findIndex((x) => x.toUpperCase() === per.toUpperCase())
      if (k >= 0) setPeriod(PRESETS[KINDS[k]], true)
      else if (per.includes('-')) { const [x, y] = per.split('-').map(Number); setPeriod({ a: Math.min(x, y), b: Math.max(x, y) }, true) }
    }
    const mn = hook('DW_SEASON_MENU')
    const item = mn === 'asset' ? IT.Asset : mn === 'years' ? IT.Years : mn === 'filter' ? IT.Filter : mn === 'compare' ? IT.Compare : -1
    if (item >= 0) setTimeout(() => { const r = toolPlace(W, phone, texts).rects[item], pr = pageRef.current!.getBoundingClientRect(); openMenu(item, [r[0] + pr.left, r[1] + pr.top + 31, r[2], r[3]]) }, 100)
    const sc = hook('DW_SEASON_SCROLL')
    if (sc) setTimeout(() => { if (scrollRef.current) scrollRef.current.scrollTop = Number(sc) }, 300)
    const hv = hook('DW_SEASON_HOVER')
    if (hv) {
      const [x, y] = hv.split(',').map(Number)
      setTimeout(() => {
        if (!phone && y >= 31 && y < 70) setToolHover({ x, y: y - 31 })
        else { const r = lay.out.trend; setTrendHover({ x: x - r[0], y: y - top + (scrollRef.current?.scrollTop ?? 0) - r[1] }) }
      }, 400)
    }
  }, [list, W])

  const c = col()
  const abs = (r: [number, number, number, number] | undefined) => (r ? { position: 'absolute' as const, left: r[0], top: r[1], width: r[2], height: r[3] } : { display: 'none' })
  const section = (y: number, text: string) => (
    <div style={{ position: 'absolute', left: 20.8, right: 20, top: y - 8, height: 16, display: 'flex', alignItems: 'center' }}>
      <i style={{ width: 4.4, height: 4.4, borderRadius: '50%', background: c.gold }} />
      <span style={{ marginLeft: 6.8, font: '700 11px var(--mono)', letterSpacing: 2, color: c.gold }}>{text}</span>
      <b style={{ flex: 1, height: 1, marginLeft: 8, marginTop: 1, background: c.sectionRule, alignSelf: 'center', transform: 'translateY(0.5px)' }} />
    </div>
  )
  const tool = (
    <div style={{ height: toolH }}>
      <ToolBar wrap={phone} texts={texts} open={menu?.item ?? -1} seg={segIndex} segClicked={segClicked} actual={actualOn} index={indexOn} onClick={toolClick} hoverHook={toolHover} />
    </div>
  )
  return (
    <div ref={pageRef} style={{ position: 'absolute', inset: 0, background: c.page, overflow: 'hidden' }}>
      <div ref={rootRef} style={{ position: 'absolute', inset: 0, pointerEvents: 'none' }} />
      <div style={{ position: 'absolute', left: 0, right: 0, top: 0, height: 31, background: c.strip, borderBottom: `1px solid ${c.stripRule}`, display: 'flex', alignItems: 'center', gap: 7, padding: '0 10px', whiteSpace: 'nowrap', overflow: 'hidden', boxSizing: 'content-box' }}>
        <span style={{ font: '700 14px var(--condensed)', color: c.title }}>{ts('Seasonality Lab')}</span>
        <span style={{ font: '500 10px var(--condensed)', letterSpacing: 0.5, color: c.dim, marginTop: 1, overflow: 'hidden', textOverflow: 'ellipsis' }}>{ts('DAILY HISTORY · MULTI-YEAR SEASONAL STATISTICS')}</span>
      </div>
      {!phone ? <div style={{ position: 'absolute', left: 0, right: 0, top: 31, height: 39 }}>{tool}</div> : null}
      <div ref={scrollRef} className="mk-scroll" style={{ position: 'absolute', left: 0, right: 0, top, bottom: 0 }}>
        <div style={{ position: 'relative', height: lay.height }}>
          {phone ? <div style={{ position: 'absolute', left: 0, right: 0, top: 0 }}>{tool}</div> : null}
          {section(lay.sumY, ts('SUMMARY'))}
          {section(lay.advY, ts('ADVANCED'))}
          <div style={abs(lay.out.trend)}>
            <TrendCard title={title} sub={sub} status={status} smooth={paths?.smooth ?? []} raw={paths?.average ?? []} today={todaySlot}
              compare={compareOk ? cmpPaths!.smooth : []} compareName={display(cmpIns, compareSym)} actual={actualPath} actualName={ts('%1 actual', year)} index={indexOn}
              period={period} onDrag={(p) => setPeriod(p, true)} onClear={() => setPeriod(PRESETS.Full, false)} hoverHook={trendHover} />
          </div>
          <div style={abs(lay.out.win)}><WinCard s={stats} status={cardStatus} /></div>
          <div style={abs(lay.out.weekday)}>
            <BarCard title={ts('AVERAGE RETURN BY WEEKDAY (%)')} labels={weekdayNames} values={stats?.weekday ?? []} pill={pill} status={stats ? '' : cardStatus}
              tips={stats ? weekdayNames.map((n, i) => ts('%1  %2  (%3 days)', n, signedPct(stats.weekday[i], 3), stats.weekdayN[i])) : []} />
          </div>
          <div style={abs(lay.out.month)}>
            <BarCard title={ts('AVERAGE RETURN BY MONTH (%)')} labels={stats?.months.map((m) => monthAxis(m.month)) ?? []} values={stats?.months.map((m) => m.mean) ?? []} pill={pill}
              status={stats ? '' : cardStatus} note={outliers ? ts('OUTLIER YEARS EXCLUDED (>1.5σ)') : ''}
              tips={stats?.months.map((m) => ts('%1  %2  (%3 years)', monthAxis(m.month), signedPct(m.mean, 2), m.n)) ?? []} />
          </div>
          <div style={abs(lay.out.years)}>
            <BarCard title={ts('INDIVIDUAL PERIOD RETURNS (%)')} labels={stats?.perYear.map((y) => String(y.year % 100).padStart(2, '0')) ?? []} values={stats?.perYear.map((y) => y.ret) ?? []}
              dim={stats?.perYear.map((y) => !y.counted) ?? []} pill={pill} status={stats ? '' : cardStatus} gap={10}
              tips={stats?.perYear.map((y) => `${y.year}  ${signedPct(y.ret, 2)}${y.counted ? '' : ts('  (to date, not counted)')}`) ?? []} />
          </div>
          <div style={abs(lay.out.risk)}><RiskCard s={stats} status={cardStatus} /></div>
        </div>
      </div>
      {menuEl}
    </div>
  )
}
