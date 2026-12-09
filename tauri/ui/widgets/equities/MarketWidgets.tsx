// The market-wide Equities widgets (category "equities", registered in ./index.ts). Texts: context "widgets".
//   IndicesWidget     SPY / QQQ / DIA / IWM over a period: % lines, return, high, low, volatility, correlations
//   SectorsWidget     the 11 SPDR sector ETFs over a period; the sector weights of the S&P 500, NASDAQ-100 and DJIA
//   MoversWidget      gainers, losers, most active, largest: all US stocks or one index's members
//   HeatmapWidget     an index's members by market value, coloured by the day's change, grouped by sector
//   IndustriesWidget  every US stock by sector › industry: counts, value, the day's change, members
//   CorporateWidget   earnings to come and reported (with the surprise), dividends, splits, IPOs
//   ExchangesWidget   the world's stock and futures exchanges: open or closed now, local time, next open / close
// Prices come from the Charts tab's services (charts.candles daily bars, charts.screener of ~7,300 US stocks, delayed),
// the rest from crates/dw-equities (api.nasdaq.com, Wikipedia's S&P 500 list).
import { useEffect, useMemo, useState } from 'react'
import { usePageActive, useInterval, useRpc } from '../../core/page'
import { pal } from '../../core/theme'
import { date } from '../../core/format'
import { Panel, PillBar } from '../../kit'
import { screener, dividends, type ScreenerRow, type Dividend } from '../../api/charts'
import { movers, corporate, indexMembers, type Movers, type Mover, type Corporate, type IndexId, type Index } from '../../api/equities'
import type { WidgetProps } from '../registry'
import { LineChart, BarChart, Donut, Treemap, heatColor, seriesColor, type TreeNode } from '../common/charts'
import {
  tw, fin, errText, money, compactNum, signedPct, fixed, signCls, isoDay, useWidgetSetting, useDaily, Msg, PERIODS, periodStart,
  periodReturn, aligned, returns, corr, std, useSorted,
} from '../common/util'
import { useLinked, useLinkSend } from '../links'

// ------------------------------------------------------------------------------------------------ shared data
let screenerCache: { at: number; p: Promise<ScreenerRow[]> } | null = null
/** The US stock screener, shared by the widgets (asked again after 5 minutes). */
function loadScreener(): Promise<ScreenerRow[]> {
  if (!screenerCache || Date.now() - screenerCache.at > 5 * 60_000) {
    const p = screener('stocks')
    screenerCache = { at: Date.now(), p }
    p.catch(() => { screenerCache = null })
  }
  return screenerCache.p
}
function useScreener() {
  const active = usePageActive()
  const [rows, setRows] = useState<ScreenerRow[] | null>(null)
  const [err, setErr] = useState('')
  const load = () => loadScreener().then((r) => { setRows(r); setErr('') }).catch((e) => setErr(errText(e)))
  useEffect(() => { if (active) load() }, [active])
  useInterval(load, 5 * 60_000)
  return { rows, err }
}
const indexCache = new Map<IndexId, Promise<Index>>()
function useIndex(id: IndexId | '') {
  const [d, setD] = useState<Index | null>(null)
  const [err, setErr] = useState('')
  useEffect(() => {
    if (!id) { setD(null); return }
    let p = indexCache.get(id)
    if (!p) { p = indexMembers(id); indexCache.set(id, p); p.catch(() => indexCache.delete(id)) }
    let live = true
    p.then((x) => { if (live) { setD(x); setErr('') } }).catch((e) => { if (live) setErr(errText(e)) })
    return () => { live = false }
  }, [id])
  return { index: d, err }
}
const INDEXES: [IndexId, string][] = [['sp500', 'S&P 500'], ['ndx', 'NASDAQ-100'], ['djia', 'DJIA']]
/** An index id from a linked widget (links.ts), or null. */
const asIndex = (v: string): IndexId | null => INDEXES.find((x) => x[0] === v)?.[0] ?? null
const key = (s: string) => s.replace(/[.\-/]/g, '').toUpperCase()
/** The screener rows of an index's members, each with its GICS sector (Wikipedia) where known. */
function membersRows(rows: ScreenerRow[], index: Index) {
  const by = new Map(rows.map((r) => [key(r.ticker), r]))
  return index.members.map((m) => ({ m, r: by.get(key(m.symbol)) })).filter((x) => x.r) as { m: Index['members'][number]; r: ScreenerRow }[]
}

// ================================================================================================ US indices
const INDEX_ETFS: [string, string][] = [['SPY', 'S&P 500'], ['QQQ', 'NASDAQ-100'], ['DIA', 'Dow Jones'], ['IWM', 'Russell 2000']]
const INDICES_INFO = 'The four US benchmarks through the ETFs that track them (SPY, QQQ, DIA, IWM), daily closes (Nasdaq, delayed).\n'
  + 'RETURN over the period; HIGH / LOW: the highest and lowest close of the period against its first close; VOL: annualised volatility of daily returns.\n'
  + 'CORRELATIONS: of the daily returns over the period.'

export function IndicesWidget({ w, h }: WidgetProps) {
  const [period, setPeriod] = useWidgetSetting('period', 5)
  const syms = INDEX_ETFS.map((x) => x[0])
  const { bars, error, loading } = useDaily(syms)
  const days = PERIODS[period]?.[1] ?? 252
  const data = useMemo(() => syms.map((s, i) => {
    const b = bars[s] ?? []
    if (b.length < 3) return null
    const i0 = periodStart(b, days), base = b[i0].close, win = b.slice(i0)
    const rel = win.map((x) => (x.close / base - 1) * 100)
    const rets = returns(win.map((x) => x.close))
    return { s, name: INDEX_ETFS[i][1], color: seriesColor(i), points: win.map((x, k) => [x.time * 1000, rel[k]] as [number, number]),
      ret: rel[rel.length - 1], hi: Math.max(...rel), lo: Math.min(...rel), vol: std(rets) * Math.sqrt(252) * 100, rets, last: b[b.length - 1].close }
  }), [bars, days])
  const ok = data.filter(Boolean) as NonNullable<(typeof data)[number]>[]
  const al = useMemo(() => {
    const series = syms.map((s) => { const b = bars[s] ?? []; return b.slice(periodStart(b, days)) })
    const a = aligned(series)
    return a.close.map(returns)
  }, [bars, days])
  const chartH = Math.max(120, h - 230)
  return (
    <Panel className="wq" title={tw('US indices')} info={tw(INDICES_INFO)}
      right={<PillBar variant="boxed" px={10} items={PERIODS.slice(1).map((p) => p[0])} current={period - 1} onChange={(i) => setPeriod(i + 1)} />}>
      {!ok.length ? <Msg>{error || (loading ? tw('Loading…') : tw('No data'))}</Msg> : (
        <>
          <LineChart series={ok.map((d) => ({ label: d.s, color: d.color, points: d.points }))} height={chartH} fmt={(v) => signedPct(v, 1)} zero legend={false} />
          <div className="wq-scroll" style={{ flex: 'none' }}>
            <table className="wq-table">
              <thead><tr><th className="l">{tw('Index')}</th><th>{tw('Last')}</th><th>{tw('Return')}</th><th>{tw('High')}</th><th>{tw('Low')}</th><th>{tw('Vol')}</th>
                {w > 520 ? ok.map((d) => <th key={d.s} style={{ textTransform: 'none' }}>ρ {d.s}</th>) : null}</tr></thead>
              <tbody>
                {ok.map((d, i) => (
                  <tr key={d.s}>
                    <td className="l"><span className="wq-legend"><span><i style={{ background: d.color }} /><b className="wq-sym">{d.s}</b></span></span> <span className="wq-dim">{d.name}</span></td>
                    <td>{fixed(d.last)}</td><td className={signCls(d.ret)}>{signedPct(d.ret)}</td><td>{signedPct(d.hi)}</td><td>{signedPct(d.lo)}</td><td>{fixed(d.vol, 1)}%</td>
                    {w > 520 ? ok.map((e, j) => <td key={e.s} className={i === j ? 'wq-dim' : ''}>{i === j ? '1.00' : fixed(corr(al[syms.indexOf(d.s)] ?? [], al[syms.indexOf(e.s)] ?? []), 2)}</td>) : null}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          {error ? <div className="wq-note warn">{error}</div> : null}
        </>
      )}
    </Panel>
  )
}

// ================================================================================================ sectors
const SECTOR_ETFS: [string, string][] = [
  ['XLK', 'Technology'], ['XLF', 'Financials'], ['XLV', 'Health Care'], ['XLY', 'Consumer Discretionary'], ['XLP', 'Consumer Staples'],
  ['XLE', 'Energy'], ['XLI', 'Industrials'], ['XLB', 'Materials'], ['XLU', 'Utilities'], ['XLRE', 'Real Estate'], ['XLC', 'Communication Services'],
]
const SECTORS_INFO = 'PERFORMANCE: the 11 S&P 500 sectors through their SPDR ETFs (XLK, XLF…), daily closes over the period, with SPY for reference.\n'
  + 'WEIGHTS: each GICS sector\'s share of an index: the members\' market values (S&P 500 and NASDAQ-100) or prices (the Dow is price-weighted), members and sectors from Wikipedia\'s S&P 500 list and Nasdaq.'

export function SectorsWidget({ h }: WidgetProps) {
  const [view, setView] = useWidgetSetting('view', 0)
  const [period, setPeriod] = useWidgetSetting('period', 2)
  const [idx, setIdx] = useLinked('index', useWidgetSetting<IndexId>('index', 'sp500'), asIndex)
  const syms = [...SECTOR_ETFS.map((x) => x[0]), 'SPY']
  const { bars, error, loading } = useDaily(view === 0 ? syms : [], 300)
  const days = PERIODS[period]?.[1] ?? 21
  const perf = useMemo(() => SECTOR_ETFS.map(([s, n]) => ({ s, n, v: periodReturn(bars[s], days) })).sort((a, b) => (b.v ?? -1e9) - (a.v ?? -1e9)), [bars, days])
  const spy = periodReturn(bars.SPY, days)
  const { rows, err } = useScreener()
  const { index, err: ierr } = useIndex(view === 1 ? idx : '')
  const weights = useMemo(() => {
    if (!rows || !index) return []
    const m = new Map<string, number>()
    for (const { m: mem, r } of membersRows(rows, index)) {
      const v = idx === 'djia' ? r.price ?? 0 : r.marketCap ?? 0
      const sec = mem.sector || r.sector || 'Other'
      m.set(sec, (m.get(sec) ?? 0) + (v || 0))
    }
    return [...m.entries()].sort((a, b) => b[1] - a[1]).map(([label, value]) => ({ label: tw(label), value }))
  }, [rows, index, idx])
  return (
    <Panel className="wq" title={tw('Sector performance')} info={tw(SECTORS_INFO)}
      right={<PillBar variant="boxed" px={10} items={[tw('PERFORMANCE'), tw('WEIGHTS')]} current={view} onChange={setView} />}>
      {view === 0 ? (
        <>
          <div className="wq-row between">
            <PillBar variant="underline" px={10} items={PERIODS.slice(0, 7).map((p) => p[0])} current={Math.min(period, 6)} onChange={setPeriod} />
            <span className="wq-note">SPY <b className={signCls(spy)}>{signedPct(spy)}</b></span>
          </div>
          {perf.every((x) => x.v == null) ? <Msg>{error || (loading ? tw('Loading…') : tw('No data'))}</Msg> : (
            <BarChart horizontal showValues labels={perf.map((x) => `${x.s}  ${tw(x.n)}`)} groups={[{ label: '', values: perf.map((x) => x.v) }]}
              colorBySign height={Math.max(160, h - 110)} fmt={(v) => signedPct(v)} />
          )}
        </>
      ) : (
        <>
          <PillBar variant="underline" px={10} items={INDEXES.map((x) => x[1])} current={Math.max(0, INDEXES.findIndex((x) => x[0] === idx))} onChange={(i) => setIdx(INDEXES[i][0])} />
          {!weights.length ? <Msg>{err || ierr || tw('Loading…')}</Msg> : (
            <div className="wq-scroll"><Donut parts={weights} size={Math.max(120, Math.min(220, h - 120))} center={<>{INDEXES.find((x) => x[0] === idx)?.[1]}<span className="wq-dim">{index?.members.length} {tw('members')}</span></>} /></div>
          )}
        </>
      )}
    </Panel>
  )
}

// ================================================================================================ movers
const MOVERS_INFO = 'ALL US: Nasdaq\'s lists of the day across every US-listed stock (gainers and losers above $1 a share, most active by shares and by dollars).\n'
  + 'An index: its members from the delayed screener, sorted by the day\'s change, volume or market value. LARGEST: by market value.'
type MRow = { symbol: string; name: string; price: number | null; changePct: number | null; volume: number | null; cap: number | null }
export function MoversWidget({ w }: WidgetProps) {
  const [view, setView] = useWidgetSetting('view', 0)
  const [uni, setUni] = useWidgetSetting('universe', 0)
  const all = useRpc<Movers>(uni === 0 ? 'equities.movers' : null, {}, [uni], 120_000)
  const { rows, err } = useScreener()
  const { index } = useIndex(uni === 0 ? '' : INDEXES[uni - 1][0])
  const list: MRow[] = useMemo(() => {
    const conv = (m: Mover): MRow => ({ symbol: m.symbol, name: m.name, price: m.price, changePct: m.changePct, volume: m.volume, cap: null })
    if (uni === 0) {
      if (view === 3) return [...(rows ?? [])].filter((r) => fin(r.marketCap)).sort((a, b) => (b.marketCap ?? 0) - (a.marketCap ?? 0)).slice(0, 50)
        .map((r) => ({ symbol: r.ticker, name: r.name, price: r.price, changePct: r.changePct, volume: r.volume, cap: r.marketCap ?? null }))
      const d = all.data
      if (!d) return []
      return (view === 0 ? d.gainers : view === 1 ? d.losers : d.activeDollars.length ? d.activeDollars : d.active).map(conv)
    }
    if (!rows || !index) return []
    const mem = membersRows(rows, index).map(({ r }) => ({ symbol: r.ticker, name: r.name, price: r.price, changePct: r.changePct, volume: r.volume, cap: r.marketCap ?? null }))
    const by = (f: (x: MRow) => number) => [...mem].sort((a, b) => f(b) - f(a))
    const out = view === 0 ? by((x) => x.changePct ?? -1e9) : view === 1 ? by((x) => -(x.changePct ?? 1e9)) : view === 2 ? by((x) => (x.volume ?? 0) * (x.price ?? 0)) : by((x) => x.cap ?? 0)
    return out.slice(0, 50)
  }, [uni, view, all.data, rows, index])
  const showCap = view === 3 || uni > 0
  const lastCol = showCap || list.some((r) => fin(r.volume))
  return (
    <Panel className="wq" title={tw('Market movers')} info={tw(MOVERS_INFO)}
      right={<select className="wq-select" value={uni} onChange={(e) => setUni(+e.target.value)}>
        <option value={0}>{tw('All US')}</option>{INDEXES.map((x, i) => <option key={x[0]} value={i + 1}>{x[1]}</option>)}
      </select>}>
      <PillBar variant="underline" px={10} items={[tw('GAINERS'), tw('LOSERS'), tw('ACTIVE'), tw('LARGEST')]} current={view} onChange={setView} />
      {!list.length ? <Msg>{all.error || err || tw('Loading…')}</Msg> : (
        <div className="wq-scroll">
          <table className="wq-table">
            <thead><tr><th className="l">#</th><th className="l">{tw('Symbol')}</th>{w > 420 ? <th className="l">{tw('Name')}</th> : null}<th>{tw('Price')}</th><th>{tw('Change')}</th>
              {lastCol ? <th>{showCap ? tw('Mkt cap') : tw('Volume')}</th> : null}</tr></thead>
            <tbody>
              {list.map((r, i) => (
                <tr key={r.symbol + i}>
                  <td className="l wq-dim">{i + 1}</td><td className="l wq-sym">{r.symbol}</td>
                  {w > 420 ? <td className="l name" style={{ maxWidth: Math.max(80, w - 380) }}>{r.name}</td> : null}
                  <td>{fixed(r.price)}</td><td className={signCls(r.changePct)}>{signedPct(r.changePct)}</td>
                  {lastCol ? <td>{showCap ? money(r.cap) : compactNum(r.volume)}</td> : null}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      {uni === 0 && all.data?.asOf ? <div className="wq-note">{tw('Nasdaq, as of %1', all.data.asOf)}</div> : null}
    </Panel>
  )
}

// ================================================================================================ heat map
const HEATMAP_INFO = 'The members of an index as rectangles sized by market value, grouped by GICS sector, coloured by the day\'s change (green up, red down, full colour at ±3%). Prices from the delayed US screener (Nasdaq).'
export function HeatmapWidget({ h }: WidgetProps) {
  const [idx, setIdx] = useLinked('index', useWidgetSetting<IndexId>('index', 'sp500'), asIndex)
  const send = useLinkSend('stock')   // a rectangle clicked: its stock to the widgets linked
  const { rows, err } = useScreener()
  const { index, err: ierr } = useIndex(idx)
  const nodes: TreeNode[] = useMemo(() => {
    if (!rows || !index) return []
    return membersRows(rows, index).filter(({ r }) => fin(idx === 'djia' ? r.price : r.marketCap)).map(({ m, r }) => ({
      id: r.ticker, label: r.ticker, value: (idx === 'djia' ? r.price : r.marketCap) ?? 0, color: heatColor(r.changePct, 3),
      sub: signedPct(r.changePct), group: tw(m.sector || r.sector || 'Other'),
    }))
  }, [rows, index, idx])
  const byId = useMemo(() => new Map((rows ?? []).map((r) => [r.ticker, r])), [rows])
  const up = nodes.filter((n) => (byId.get(n.id)?.changePct ?? 0) > 0).length
  return (
    <Panel className="wq" title={tw('Stock heatmap')} info={tw(HEATMAP_INFO)}
      right={<PillBar variant="boxed" px={10} items={INDEXES.map((x) => x[1])} current={Math.max(0, INDEXES.findIndex((x) => x[0] === idx))} onChange={(i) => setIdx(INDEXES[i][0])} />}>
      {!nodes.length ? <Msg>{err || ierr || tw('Loading…')}</Msg> : (
        <>
          <Treemap nodes={nodes} height={Math.max(120, h - 72)} onPick={send ? (n) => send(n.id) : undefined} tip={(n) => {
            const r = byId.get(n.id)
            return `${n.id} · ${r?.name ?? ''}\n${n.group}\n${tw('Price')} ${fixed(r?.price)} · ${signedPct(r?.changePct)}\n${tw('Mkt cap')} ${money(r?.marketCap)}`
          }} />
          <div className="wq-note">{tw('%1 up, %2 down of %3', up, nodes.length - up, nodes.length)}</div>
        </>
      )}
    </Panel>
  )
}

// ================================================================================================ industries
const INDUSTRIES_INFO = 'Every US-listed stock (Nasdaq\'s screener, about 7,300) by sector and industry, in Nasdaq\'s classification: number of companies, total market value and the day\'s change weighted by market value. Click an industry for its members.'
export function IndustriesWidget({ w, h }: WidgetProps) {
  const { rows, err } = useScreener()
  const [open, setOpen] = useWidgetSetting<string>('sector', '')
  const [ind, setInd] = useWidgetSetting<string>('industry', '')
  const tree = useMemo(() => {
    const sec = new Map<string, { cap: number; wch: number; n: number; inds: Map<string, { cap: number; wch: number; n: number }> }>()
    for (const r of rows ?? []) {
      const s = r.sector || 'Other', i = r.industry || 'Other', c = r.marketCap ?? 0
      if (!sec.has(s)) sec.set(s, { cap: 0, wch: 0, n: 0, inds: new Map() })
      const S = sec.get(s)!
      if (!S.inds.has(i)) S.inds.set(i, { cap: 0, wch: 0, n: 0 })
      const I = S.inds.get(i)!
      for (const x of [S, I]) { x.n++; x.cap += c; if (fin(r.changePct) && c > 0) x.wch += r.changePct * c }
    }
    return [...sec.entries()].sort((a, b) => b[1].cap - a[1].cap)
  }, [rows])
  const members = useMemo(() => (rows ?? []).filter((r) => (r.sector || 'Other') === open && (r.industry || 'Other') === ind).sort((a, b) => (b.marketCap ?? 0) - (a.marketCap ?? 0)), [rows, open, ind])
  const ch = (x: { cap: number; wch: number }) => (x.cap > 0 ? x.wch / x.cap : null)
  const side = w > 640
  return (
    <Panel className="wq" title={tw('Industry explorer')} info={tw(INDUSTRIES_INFO)}>
      {!rows ? <Msg>{err || tw('Loading…')}</Msg> : (
        <div className={`wq-split${side ? '' : ' col'}`}>
          <div className="wq-scroll" style={side ? { flex: '0 0 55%' } : { flex: '1 1 50%' }}>
            <table className="wq-table">
              <thead><tr><th className="l">{tw('Sector › industry')}</th><th>{tw('Stocks')}</th><th>{tw('Mkt cap')}</th><th>{tw('Today')}</th></tr></thead>
              <tbody>
                {tree.map(([s, S]) => [
                  <tr key={s} className="click" onClick={() => setOpen(open === s ? '' : s)}>
                    <td className="l"><b>{open === s ? '▾' : '▸'} {tw(s)}</b></td><td>{S.n}</td><td>{money(S.cap)}</td><td className={signCls(ch(S))}>{signedPct(ch(S))}</td>
                  </tr>,
                  ...(open === s ? [...S.inds.entries()].sort((a, b) => b[1].cap - a[1].cap).map(([i, I]) => (
                    <tr key={s + i} className={`click${ind === i ? ' sel' : ''}`} onClick={() => setInd(i)}>
                      <td className="l name" style={{ paddingLeft: 18 }}>{i}</td><td>{I.n}</td><td>{money(I.cap)}</td><td className={signCls(ch(I))}>{signedPct(ch(I))}</td>
                    </tr>
                  )) : []),
                ])}
              </tbody>
            </table>
          </div>
          <div className="wq-scroll" style={{ flex: 1, maxHeight: side ? undefined : h / 2 }}>
            {!members.length ? <Msg>{tw('Pick an industry')}</Msg> : (
              <table className="wq-table">
                <thead><tr><th className="l">{tw('Symbol')}</th><th className="l">{tw('Name')}</th><th>{tw('Mkt cap')}</th><th>{tw('Today')}</th></tr></thead>
                <tbody>{members.slice(0, 200).map((r) => (
                  <tr key={r.ticker}><td className="l wq-sym">{r.ticker}</td><td className="l name" style={{ maxWidth: 170 }}>{r.name}</td><td>{money(r.marketCap)}</td><td className={signCls(r.changePct)}>{signedPct(r.changePct)}</td></tr>
                ))}</tbody>
              </table>
            )}
          </div>
        </div>
      )}
    </Panel>
  )
}

// ================================================================================================ corporate calendar
const CORPORATE_INFO = 'Earnings: the next five and the last five trading days (Nasdaq), with the consensus EPS forecast and, once reported, the EPS and its surprise. Dividends: the coming ex-dividend dates. Splits: announced splits. IPOs: this month\'s priced, upcoming and filed listings.'
const dayLabel = (s: string) => (s ? date(isoDay(s), { weekday: 'short', day: '2-digit', month: 'short' }) : '—')
export function CorporateWidget({ w }: WidgetProps) {
  const [view, setView] = useWidgetSetting('view', 0)
  const [q, setQ] = useState('')
  const c = useRpc<Corporate>('equities.corporate', {}, [], 30 * 60_000)
  const dv = useRpc<Dividend[]>(view === 2 ? 'charts.dividends' : null, { days: 10 }, [view === 2])
  const f = (s: string, n: string) => !q || s.toUpperCase().includes(q.toUpperCase()) || n.toUpperCase().includes(q.toUpperCase())
  const d = c.data
  const wide = w > 560
  const sortedUp = useMemo(() => [...(d?.upcoming ?? [])].sort((a, b) => a.date.localeCompare(b.date) || (b.marketCap ?? 0) - (a.marketCap ?? 0)), [d])
  const sortedRep = useMemo(() => [...(d?.reported ?? [])].sort((a, b) => b.date.localeCompare(a.date) || (b.marketCap ?? 0) - (a.marketCap ?? 0)), [d])
  return (
    <Panel className="wq" title={tw('Corporate calendar')} info={tw(CORPORATE_INFO)}
      right={<input className="wq-input" style={{ width: 90 }} placeholder={tw('Filter')} value={q} onChange={(e) => setQ(e.target.value)} />}>
      <PillBar variant="underline" px={10} items={[tw('UPCOMING'), tw('REPORTED'), tw('DIVIDENDS'), tw('SPLITS'), tw('IPOS')]} current={view} onChange={setView}
        counts={[d?.upcoming.length ?? null, d?.reported.length ?? null, dv.data?.length ?? null, d?.splits.length ?? null, d?.ipos.length ?? null]} />
      {!d ? <Msg>{c.error || tw('Loading…')}</Msg> : (
        <div className="wq-scroll">
          {view === 0 ? (
            <table className="wq-table"><thead><tr><th className="l">{tw('Date')}</th><th className="l">{tw('Symbol')}</th>{wide ? <th className="l">{tw('Name')}</th> : null}<th>{tw('Time')}</th><th>{tw('EPS est.')}</th><th>{tw('Last year')}</th><th>{tw('Mkt cap')}</th></tr></thead>
              <tbody>{sortedUp.filter((r) => f(r.symbol, r.name)).map((r, i) => (
                <tr key={r.symbol + r.date + i}><td className="l wq-dim">{dayLabel(r.date)}</td><td className="l wq-sym">{r.symbol}</td>{wide ? <td className="l name">{r.name}</td> : null}
                  <td className="wq-dim">{r.time === 'before open' ? tw('Before open') : r.time === 'after close' ? tw('After close') : '—'}</td>
                  <td>{fixed(r.forecast)}</td><td>{fixed(r.lastYearEps)}</td><td>{money(r.marketCap)}</td></tr>
              ))}</tbody></table>
          ) : view === 1 ? (
            <table className="wq-table"><thead><tr><th className="l">{tw('Date')}</th><th className="l">{tw('Symbol')}</th>{wide ? <th className="l">{tw('Name')}</th> : null}<th>{tw('EPS')}</th><th>{tw('Forecast')}</th><th>{tw('Surprise')}</th><th>{tw('Mkt cap')}</th></tr></thead>
              <tbody>{sortedRep.filter((r) => f(r.symbol, r.name)).map((r, i) => (
                <tr key={r.symbol + r.date + i}><td className="l wq-dim">{dayLabel(r.date)}</td><td className="l wq-sym">{r.symbol}</td>{wide ? <td className="l name">{r.name}</td> : null}
                  <td>{fixed(r.eps)}</td><td>{fixed(r.forecast)}</td><td className={signCls(r.surprisePct)}>{signedPct(r.surprisePct, 1)}</td><td>{money(r.marketCap)}</td></tr>
              ))}</tbody></table>
          ) : view === 2 ? (
            !dv.data ? <Msg>{dv.error || tw('Loading…')}</Msg> : (
              <table className="wq-table"><thead><tr><th className="l">{tw('Ex-date')}</th><th className="l">{tw('Symbol')}</th>{wide ? <th className="l">{tw('Name')}</th> : null}<th>{tw('Amount')}</th><th>{tw('Annual')}</th><th>{tw('Paid')}</th></tr></thead>
                <tbody>{dv.data.filter((r) => f(r.ticker ?? r.symbol, r.name ?? '')).map((r, i) => (
                  <tr key={r.symbol + i}><td className="l wq-dim">{r.exDate || r.date}</td><td className="l wq-sym">{r.ticker ?? r.symbol}</td>{wide ? <td className="l name">{r.name}</td> : null}
                    <td>{r.amount || '—'}</td><td>{r.annual || '—'}</td><td className="wq-dim">{r.payDate || '—'}</td></tr>
                ))}</tbody></table>
            )
          ) : view === 3 ? (
            <table className="wq-table"><thead><tr><th className="l">{tw('Date')}</th><th className="l">{tw('Symbol')}</th><th className="l">{tw('Name')}</th><th>{tw('Ratio')}</th></tr></thead>
              <tbody>{d.splits.filter((r) => f(r.symbol, r.name)).map((r, i) => (
                <tr key={r.symbol + i}><td className="l wq-dim">{dayLabel(r.date)}</td><td className="l wq-sym">{r.symbol}</td><td className="l name">{r.name}</td><td>{r.ratio}</td></tr>
              ))}</tbody></table>
          ) : (
            <table className="wq-table"><thead><tr><th className="l">{tw('Date')}</th><th className="l">{tw('Symbol')}</th>{wide ? <th className="l">{tw('Name')}</th> : null}<th className="l">{tw('Status')}</th><th>{tw('Price')}</th><th>{tw('Shares')}</th><th>{tw('Value')}</th></tr></thead>
              <tbody>{d.ipos.filter((r) => f(r.symbol, r.name)).map((r, i) => (
                <tr key={r.symbol + r.status + i}><td className="l wq-dim">{r.date ? dayLabel(r.date) : '—'}</td><td className="l wq-sym">{r.symbol || '—'}</td>{wide ? <td className="l name">{r.name}</td> : null}
                  <td className="l"><span className={`wq-chip ${r.status === 'priced' ? 'up' : r.status === 'withdrawn' ? 'down' : 'flat'}`}>{tw(r.status)}</span></td>
                  <td>{r.price || '—'}</td><td>{compactNum(r.shares)}</td><td>{money(r.value)}</td></tr>
              ))}</tbody></table>
          )}
        </div>
      )}
      {d?.errors.length ? <div className="wq-note warn">{d.errors.join(' · ')}</div> : null}
    </Panel>
  )
}

// ================================================================================================ exchanges
/** [name, short, city, IANA zone, open, close, lunch from, lunch to, kind] (regular sessions, local time). */
const EXCHANGES: [string, string, string, string, string, string, string, string, 'stocks' | 'futures'][] = [
  ['New York Stock Exchange', 'NYSE', 'New York', 'America/New_York', '09:30', '16:00', '', '', 'stocks'],
  ['Nasdaq', 'NASDAQ', 'New York', 'America/New_York', '09:30', '16:00', '', '', 'stocks'],
  ['Toronto Stock Exchange', 'TSX', 'Toronto', 'America/Toronto', '09:30', '16:00', '', '', 'stocks'],
  ['B3', 'B3', 'São Paulo', 'America/Sao_Paulo', '10:00', '17:00', '', '', 'stocks'],
  ['Bolsa Mexicana de Valores', 'BMV', 'Mexico City', 'America/Mexico_City', '08:30', '15:00', '', '', 'stocks'],
  ['London Stock Exchange', 'LSE', 'London', 'Europe/London', '08:00', '16:30', '', '', 'stocks'],
  ['Euronext Paris', 'EPA', 'Paris', 'Europe/Paris', '09:00', '17:30', '', '', 'stocks'],
  ['Deutsche Börse Xetra', 'XETRA', 'Frankfurt', 'Europe/Berlin', '09:00', '17:30', '', '', 'stocks'],
  ['SIX Swiss Exchange', 'SIX', 'Zurich', 'Europe/Zurich', '09:00', '17:30', '', '', 'stocks'],
  ['Borsa Italiana', 'MIL', 'Milan', 'Europe/Rome', '09:00', '17:30', '', '', 'stocks'],
  ['BME Spanish Exchanges', 'BME', 'Madrid', 'Europe/Madrid', '09:00', '17:30', '', '', 'stocks'],
  ['Nasdaq Stockholm', 'STO', 'Stockholm', 'Europe/Stockholm', '09:00', '17:30', '', '', 'stocks'],
  ['Johannesburg Stock Exchange', 'JSE', 'Johannesburg', 'Africa/Johannesburg', '09:00', '17:00', '', '', 'stocks'],
  ['Saudi Exchange', 'TADAWUL', 'Riyadh', 'Asia/Riyadh', '10:00', '15:00', '', '', 'stocks'],
  ['National Stock Exchange of India', 'NSE', 'Mumbai', 'Asia/Kolkata', '09:15', '15:30', '', '', 'stocks'],
  ['Singapore Exchange', 'SGX', 'Singapore', 'Asia/Singapore', '09:00', '17:00', '12:00', '13:00', 'stocks'],
  ['Hong Kong Exchanges', 'HKEX', 'Hong Kong', 'Asia/Hong_Kong', '09:30', '16:00', '12:00', '13:00', 'stocks'],
  ['Shanghai Stock Exchange', 'SSE', 'Shanghai', 'Asia/Shanghai', '09:30', '15:00', '11:30', '13:00', 'stocks'],
  ['Shenzhen Stock Exchange', 'SZSE', 'Shenzhen', 'Asia/Shanghai', '09:30', '15:00', '11:30', '13:00', 'stocks'],
  ['Korea Exchange', 'KRX', 'Seoul', 'Asia/Seoul', '09:00', '15:30', '', '', 'stocks'],
  ['Tokyo Stock Exchange', 'TSE', 'Tokyo', 'Asia/Tokyo', '09:00', '15:30', '11:30', '12:30', 'stocks'],
  ['Australian Securities Exchange', 'ASX', 'Sydney', 'Australia/Sydney', '10:00', '16:00', '', '', 'stocks'],
  ['CME Globex (equity, rates, FX)', 'CME', 'Chicago', 'America/Chicago', '17:00', '16:00', '', '', 'futures'],
  ['NYMEX / COMEX (energy, metals)', 'NYMEX', 'New York', 'America/New_York', '18:00', '17:00', '', '', 'futures'],
  ['ICE Futures Europe (Brent)', 'ICE', 'London', 'Europe/London', '01:00', '23:00', '', '', 'futures'],
  ['Eurex', 'EUREX', 'Frankfurt', 'Europe/Berlin', '01:10', '22:00', '', '', 'futures'],
  ['Osaka Exchange (Nikkei futures)', 'OSE', 'Osaka', 'Asia/Tokyo', '08:45', '06:00', '15:45', '17:00', 'futures'],
]
/** Weekday (0 Sunday) and minutes since midnight of `t` in a zone. */
function zoned(t: number, tz: string): { wd: number; min: number; text: string } {
  const f = new Intl.DateTimeFormat('en-US', { timeZone: tz, weekday: 'short', hour: '2-digit', minute: '2-digit', hour12: false })
  const parts = Object.fromEntries(f.formatToParts(new Date(t)).map((p) => [p.type, p.value]))
  const h = +parts.hour % 24, m = +parts.minute
  return { wd: ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'].indexOf(parts.weekday), min: h * 60 + m, text: `${String(h).padStart(2, '0')}:${parts.minute}` }
}
const mins = (s: string) => (s ? +s.slice(0, 2) * 60 + +s.slice(3) : -1)
/** Open now (or at lunch), and minutes to the next change, walking minute by minute is too slow: by session edges. */
function session(e: (typeof EXCHANGES)[number], now: number): { state: 'open' | 'closed' | 'lunch'; next: number; local: string } {
  const [, , , tz, o, c, l1, l2, kind] = e
  const z = zoned(now, tz)
  const open = mins(o), close = mins(c), lu1 = mins(l1), lu2 = mins(l2)
  // overnight sessions (futures): open from `open` one day to `close` the next, Sunday evening to Friday
  const isOpenAt = (wd: number, m: number): 'open' | 'closed' | 'lunch' => {
    if (kind === 'futures' && open > close) {
      const inS = m >= open ? wd >= 0 && wd <= 4 : m < close ? wd >= 1 && wd <= 5 : false
      if (!inS) return 'closed'
      if (lu1 >= 0 && m >= lu1 && m < lu2) return 'lunch'
      // the daily maintenance hour between close and open
      return 'open'
    }
    if (wd === 0 || wd === 6 || m < open || m >= close) return 'closed'
    if (lu1 >= 0 && m >= lu1 && m < lu2) return 'lunch'
    return 'open'
  }
  const state = isOpenAt(z.wd, z.min)
  let next = 0
  for (let k = 1; k <= 7 * 24 * 4; k++) {
    const m = z.min + k * 15, wd = (z.wd + Math.floor(m / 1440)) % 7
    if (isOpenAt(wd, m % 1440) !== state) { next = k * 15 - (z.min % 15); break }
  }
  return { state, next, local: z.text }
}
const dur = (m: number) => (m >= 1440 ? `${Math.floor(m / 1440)}d ${Math.floor((m % 1440) / 60)}h` : `${Math.floor(m / 60)}h ${String(m % 60).padStart(2, '0')}m`)
const EXCHANGES_INFO = 'Regular trading hours of the main stock exchanges and the futures markets, in each exchange\'s own time zone (daylight saving included). Public holidays and half days are not counted: check the exchange\'s calendar on those days. Next change: to the nearest quarter hour.'
export function ExchangesWidget({ w }: WidgetProps) {
  const [now, setNow] = useState(Date.now())
  useInterval(() => setNow(Date.now()), 30_000)
  const [kind, setKind] = useWidgetSetting('kind', 0)
  const rows = EXCHANGES.filter((e) => (kind === 0 ? e[8] === 'stocks' : e[8] === 'futures')).map((e) => ({ e, s: session(e, now) }))
  const p = pal()
  return (
    <Panel className="wq" title={tw('World exchanges')} info={tw(EXCHANGES_INFO)}
      right={<PillBar variant="boxed" px={10} items={[tw('STOCKS'), tw('FUTURES')]} current={kind} onChange={setKind} />}>
      <div className="wq-scroll">
        <table className="wq-table">
          <thead><tr><th className="l">{tw('Exchange')}</th>{w > 760 ? <th className="l">{tw('City')}</th> : null}<th>{tw('Local')}</th>{w > 560 ? <th>{tw('Hours')}</th> : null}<th className="l">{tw('Status')}</th>{w > 420 ? <th>{tw('Next')}</th> : null}</tr></thead>
          <tbody>{rows.map(({ e, s }) => (
            <tr key={e[1]}>
              <td className="l name" style={{ maxWidth: Math.max(90, w - 560), color: 'var(--text)' }} title={`${e[0]} · ${e[2]}`}><b className="wq-sym">{e[1]}</b>{w > 640 ? <span className="wq-dim"> {e[0]}</span> : null}</td>
              {w > 760 ? <td className="l wq-dim">{e[2]}</td> : null}
              <td>{s.local}</td>
              {w > 560 ? <td className="wq-dim">{e[4]}–{e[5]}{e[6] ? ` (${e[6]}–${e[7]})` : ''}</td> : null}
              <td className="l"><span className="wq-chip" style={{ color: s.state === 'open' ? p.up : s.state === 'lunch' ? p.warn : p.textMute }}>{tw(s.state === 'open' ? 'Open' : s.state === 'lunch' ? 'Lunch' : 'Closed')}</span></td>
              {w > 420 ? <td className="wq-dim">{s.next ? (s.state === 'closed' ? tw('opens in %1', dur(s.next)) : tw('closes in %1', dur(s.next))) : '—'}</td> : null}
            </tr>
          ))}</tbody>
        </table>
      </div>
    </Panel>
  )
}

export { useScreener, useIndex, membersRows, INDEXES, useSorted }
