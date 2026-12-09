// The Quant widgets (category "quant", registered in ./index.ts): statistics computed here from daily closes
// (charts.candles, US stocks and ETFs from Nasdaq; any Charts symbol works with its exchange prefix). Texts: "widgets".
//   PerformanceWidget  several tickers over a period: % lines, return, volatility, Sharpe, drawdown, best / worst day,
//                      and the matrix of their relative performance
//   PairsWidget        two tickers' cointegration: hedge ratio (OLS of log prices), ADF statistic, half-life, the
//                      spread's z-score and the signal it gives
//   BetaWidget         a ticker against a benchmark: beta, alpha, R², correlation, tracking error, captures,
//                      rolling beta, the distribution of daily returns
//   SignalsWidget      an index's members scanned for RSI extremes, streaks, gaps and 52-week highs / lows
import { useMemo, useState } from 'react'
import { pal, alpha } from '../../core/theme'
import { Panel, PillBar } from '../../kit'
import type { Bar } from '../../api/charts'
import type { IndexId } from '../../api/equities'
import type { WidgetProps } from '../registry'
import { LineChart, Histogram, seriesColor } from '../common/charts'
import {
  tw, fin, signedPct, fixed, signCls, useWidgetSetting, useDaily, Msg, TickerBox, PERIODS, periodStart, aligned, returns, mean, std,
  corr, ols, adf, halfLife, rsi, useSorted,
} from '../common/util'
import { useLinked } from '../links'
import { useIndex, useScreener } from '../equities/MarketWidgets'

const LOOKBACKS: [string, number][] = [['3M', 63], ['6M', 126], ['1Y', 252], ['2Y', 504], ['3Y', 756], ['5Y', 1260]]
const label = (s: string) => s.replace(/^US:/, '')

/** A row of ticker chips with ✕ and a box to add one. */
function TickerList({ list, setList, max }: { list: string[]; setList: (l: string[]) => void; max: number }) {
  const [add, setAdd] = useState('')
  return (
    <div className="wq-row">
      {list.map((s, i) => <span key={s} className="wq-legend"><span><i style={{ background: seriesColor(i) }} /><b className="wq-sym">{label(s)}</b>
        {list.length > 1 ? <button className="wq-x" onClick={() => setList(list.filter((x) => x !== s))}>✕</button> : null}</span></span>)}
      {list.length < max ? <TickerBox value={add} width={80} onChange={(v) => { if (!list.includes(v)) setList([...list, v]); setAdd('') }} /> : null}
    </div>
  )
}

function maxDrawdown(c: number[]) {
  let peak = c[0], dd = 0
  for (const v of c) { peak = Math.max(peak, v); dd = Math.min(dd, v / peak - 1) }
  return dd * 100
}

// ================================================================================================ performance
const PERF_INFO = 'Each ticker\'s daily closes over the period, rebased to 0% at its start.\n'
  + 'VOL: annualised volatility of daily returns. SHARPE: annualised mean daily return / volatility (no risk-free rate). MAX DD: the largest fall from a peak. BEST / WORST: the best and worst day.\n'
  + 'RELATIVE: the row\'s return minus the column\'s, in percentage points.'
export function PerformanceWidget({ w, h }: WidgetProps) {
  const [list, setList] = useWidgetSetting<string[]>('symbols', ['SPY', 'QQQ', 'GLD', 'TLT'])
  const [period, setPeriod] = useWidgetSetting('period', 6)
  const [view, setView] = useWidgetSetting('view', 0)
  const { bars, error, loading } = useDaily(list)
  const days = PERIODS[period]?.[1] ?? 252
  const rows = useMemo(() => list.map((s, i) => {
    const b = bars[s] ?? []
    if (b.length < 3) return null
    const win = b.slice(periodStart(b, days)), c = win.map((x) => x.close), r = returns(c)
    const vol = std(r) * Math.sqrt(252)
    return { s, color: seriesColor(i), points: win.map((x) => [x.time * 1000, (x.close / c[0] - 1) * 100] as [number, number]),
      ret: (c[c.length - 1] / c[0] - 1) * 100, vol: vol * 100, sharpe: vol ? (mean(r) * 252) / vol : NaN, dd: maxDrawdown(c),
      best: Math.max(...r) * 100, worst: Math.min(...r) * 100 }
  }).filter(Boolean) as { s: string; color: string; points: [number, number][]; ret: number; vol: number; sharpe: number; dd: number; best: number; worst: number }[], [bars, days, list.join(',')])
  return (
    <Panel className="wq" title={tw('Performance compare')} info={tw(PERF_INFO)}
      right={<PillBar variant="boxed" px={10} items={[tw('STATS'), tw('RELATIVE')]} current={view} onChange={setView} />}>
      <div className="wq-row between">
        <TickerList list={list} setList={setList} max={8} />
        <PillBar variant="underline" px={10} items={PERIODS.slice(1).map((p) => p[0])} current={period - 1} onChange={(i) => setPeriod(i + 1)} />
      </div>
      {!rows.length ? <Msg>{error || (loading ? tw('Loading…') : tw('No data'))}</Msg> : (
        <>
          <LineChart series={rows.map((r) => ({ label: label(r.s), color: r.color, points: r.points }))} height={Math.max(120, h - 130 - rows.length * 24)} fmt={(v) => signedPct(v, 1)} zero legend={false} />
          <div className="wq-scroll" style={{ flex: 'none' }}>
            {view === 0 ? (
              <table className="wq-table">
                <thead><tr><th className="l">{tw('Symbol')}</th><th>{tw('Return')}</th><th>{tw('Vol')}</th><th>Sharpe</th><th>{tw('Max DD')}</th>{w > 480 ? <><th>{tw('Best day')}</th><th>{tw('Worst day')}</th></> : null}</tr></thead>
                <tbody>{rows.map((r) => <tr key={r.s}><td className="l"><span className="wq-legend"><span><i style={{ background: r.color }} /><b className="wq-sym">{label(r.s)}</b></span></span></td>
                  <td className={signCls(r.ret)}>{signedPct(r.ret)}</td><td>{fixed(r.vol, 1)}%</td><td>{fixed(r.sharpe)}</td><td className="wq-down">{signedPct(r.dd, 1)}</td>
                  {w > 480 ? <><td className="wq-up">{signedPct(r.best)}</td><td className="wq-down">{signedPct(r.worst)}</td></> : null}</tr>)}</tbody>
              </table>
            ) : (
              <table className="wq-table">
                <thead><tr><th className="l" />{rows.map((c) => <th key={c.s}>{label(c.s)}</th>)}</tr></thead>
                <tbody>{rows.map((r) => <tr key={r.s}><td className="l wq-sym">{label(r.s)}</td>{rows.map((c) => <td key={c.s} className={c.s === r.s ? 'wq-dim' : signCls(r.ret - c.ret)}>{c.s === r.s ? '—' : `${r.ret - c.ret >= 0 ? '+' : '−'}${fixed(Math.abs(r.ret - c.ret), 1)}`}</td>)}</tr>)}</tbody>
              </table>
            )}
          </div>
          {error ? <div className="wq-note warn">{error}</div> : null}
        </>
      )}
    </Panel>
  )
}

// ================================================================================================ pairs
const PAIRS_INFO = 'Engle-Granger test of two tickers over the lookback: log(A) = α + β·log(B) + spread, by least squares.\n'
  + 'HEDGE RATIO β: shares of B per share of A in value terms. ADF: augmented Dickey-Fuller statistic of the spread (1 lag); below −2.86 (5%) or −3.43 (1%) the spread is stationary and the pair cointegrated. (Strictly, Engle-Granger critical values are a little lower, about −3.34 at 5%.)\n'
  + 'HALF-LIFE: days the spread takes to close half its gap, from Δspread = a + λ·spread₋₁. Z-SCORE: the spread against its mean and standard deviation over the lookback.\n'
  + 'SIGNAL: z ≥ +2 short A / long B, z ≤ −2 long A / short B, |z| ≤ 0.5 close. A statistical reading, not advice.'
export function PairsWidget({ w, h }: WidgetProps) {
  const [a, setA] = useWidgetSetting('a', 'KO')
  const [b, setB] = useWidgetSetting('b', 'PEP')
  const [lb, setLb] = useWidgetSetting('lookback', 2)
  const { bars, error, loading } = useDaily([a, b])
  const n = LOOKBACKS[lb]?.[1] ?? 252
  const st = useMemo(() => {
    const A = bars[a], B = bars[b]
    if (!A?.length || !B?.length) return null
    const al = aligned([A, B])
    const k = Math.max(0, al.t.length - n - 1)
    const t = al.t.slice(k), pa = al.close[0].slice(k), pb = al.close[1].slice(k)
    if (t.length < 40) return null
    const la = pa.map(Math.log), lbv = pb.map(Math.log)
    const reg = ols(lbv, la)
    const spread = reg.resid, m = mean(spread), s = std(spread)
    const z = spread.map((x) => (x - m) / s)
    const stat = adf(spread, 1), hl = halfLife(spread), zl = z[z.length - 1]
    const signal = zl >= 2 ? 'SHORT A / LONG B' : zl <= -2 ? 'LONG A / SHORT B' : Math.abs(zl) <= 0.5 ? 'NO TRADE / CLOSE' : 'HOLD'
    return { t, pa, pb, reg, z, stat, hl, zl, signal, c: corr(returns(pa), returns(pb)) }
  }, [bars, a, b, n])
  const p = pal()
  const chartH = Math.max(90, (h - 190) / 2)
  return (
    <Panel className="wq" title={tw('Pairs trading')} info={tw(PAIRS_INFO)}
      right={<PillBar variant="boxed" px={10} items={LOOKBACKS.map((x) => x[0])} current={lb} onChange={setLb} />}>
      <div className="wq-row">
        <span className="wq-sub">A</span><TickerBox value={a} onChange={setA} width={80} />
        <span className="wq-sub">B</span><TickerBox value={b} onChange={setB} width={80} />
      </div>
      {!st ? <Msg>{error || (loading ? tw('Loading…') : tw('Not enough common history'))}</Msg> : (
        <div className="wq-scroll">
          <div className="wq-kv">
            <div><span>{tw('Hedge ratio β')}</span><b>{fixed(st.reg.b, 3)}</b></div>
            <div><span>ADF</span><b className={st.stat < -2.86 ? 'wq-up' : 'wq-down'}>{fixed(st.stat, 2)}</b></div>
            <div><span>{tw('Cointegrated')}</span><b className={st.stat < -2.86 ? 'wq-up' : 'wq-down'}>{st.stat < -3.43 ? tw('Yes (1%)') : st.stat < -2.86 ? tw('Yes (5%)') : tw('No')}</b></div>
            <div><span>{tw('Half-life')}</span><b>{Number.isFinite(st.hl) ? tw('%1 days', fixed(st.hl, 1)) : '∞'}</b></div>
            <div><span>{tw('Z-score')}</span><b className={Math.abs(st.zl) >= 2 ? 'wq-down' : ''}>{fixed(st.zl, 2)}</b></div>
            <div><span>R²</span><b>{fixed(st.reg.r2, 3)}</b></div>
            <div><span>{tw('Correlation')}</span><b>{fixed(st.c, 2)}</b></div>
            <div><span>{tw('Signal')}</span><b className={st.signal.startsWith('SHORT') || st.signal.startsWith('LONG') ? 'wq-up' : ''}>{tw(st.signal)}</b></div>
          </div>
          <div className="wq-sub" style={{ marginTop: 8 }}>{tw('Prices rebased to 100')}</div>
          <LineChart height={chartH} fmt={(v) => fixed(v, 0)} series={[
            { label: a, color: seriesColor(0), points: st.t.map((t, i) => [t, (st.pa[i] / st.pa[0]) * 100] as [number, number]) },
            { label: b, color: seriesColor(1), points: st.t.map((t, i) => [t, (st.pb[i] / st.pb[0]) * 100] as [number, number]) }]} />
          <div className="wq-sub" style={{ marginTop: 8 }}>{tw('Spread z-score')}</div>
          <LineChart height={chartH} fmt={(v) => fixed(v, 1)} zero
            bands={[[2, 4, alpha(p.down, 30)], [-4, -2, alpha(p.up, 30)]]} hlines={[[2, p.down], [-2, p.up]]} yMin={Math.min(-3, ...st.z)} yMax={Math.max(3, ...st.z)}
            series={[{ label: 'z', color: p.accent, points: st.t.map((t, i) => [t, st.z[i]] as [number, number]) }]} />
          {w > 0 && st.t.length < n * 0.8 ? <div className="wq-note warn">{tw('Only %1 common days of the %2 asked.', st.t.length, n)}</div> : null}
        </div>
      )}
    </Panel>
  )
}

// ================================================================================================ beta
const BETA_INFO = 'Daily returns of the ticker against the benchmark over the lookback, by least squares: return = α + β·benchmark.\n'
  + 'BETA: how much the ticker moves per 1% of the benchmark. ALPHA: α × 252, annualised. R²: share of the ticker\'s variance the benchmark explains. TRACKING ERROR: annualised volatility of the return difference.\n'
  + 'UP / DOWN CAPTURE: the ticker\'s mean return on the benchmark\'s up (down) days as a % of the benchmark\'s. ROLLING BETA: over 60 days.'
export function BetaWidget({ w, h }: WidgetProps) {
  const [sym, setSym] = useLinked('stock', useWidgetSetting('symbol', 'NVDA'))
  const [bench, setBench] = useWidgetSetting('bench', 'SPY')
  const [lb, setLb] = useWidgetSetting('lookback', 2)
  const { bars, error, loading } = useDaily([sym, bench])
  const n = LOOKBACKS[lb]?.[1] ?? 252
  const st = useMemo(() => {
    const A = bars[sym], B = bars[bench]
    if (!A?.length || !B?.length) return null
    const al = aligned([A, B])
    const k = Math.max(0, al.t.length - n - 1)
    const t = al.t.slice(k), ca = al.close[0].slice(k), cb = al.close[1].slice(k)
    if (t.length < 40) return null
    const ra = returns(ca), rb = returns(cb)
    const reg = ols(rb, ra)
    const up = rb.map((x, i) => [x, ra[i]]).filter((x) => x[0] > 0), dn = rb.map((x, i) => [x, ra[i]]).filter((x) => x[0] < 0)
    const cap = (s: number[][]) => (mean(s.map((x) => x[1])) / mean(s.map((x) => x[0]))) * 100
    const roll: [number, number][] = []
    for (let i = 60; i <= ra.length; i += 1) { const r = ols(rb.slice(i - 60, i), ra.slice(i - 60, i)); roll.push([t[i], r.b]) }
    return {
      t, ca, cb, ra, reg, c: corr(ra, rb), alpha: reg.a * 252 * 100, te: std(ra.map((x, i) => x - rb[i])) * Math.sqrt(252) * 100,
      va: std(ra) * Math.sqrt(252) * 100, vb: std(rb) * Math.sqrt(252) * 100, upc: cap(up), dnc: cap(dn), roll,
      ret: (ca[ca.length - 1] / ca[0] - 1) * 100, retb: (cb[cb.length - 1] / cb[0] - 1) * 100,
    }
  }, [bars, sym, bench, n])
  const chartH = Math.max(90, (h - 200) / 2)
  return (
    <Panel className="wq" title={tw('Beta & risk')} info={tw(BETA_INFO)}
      right={<PillBar variant="boxed" px={10} items={LOOKBACKS.map((x) => x[0])} current={lb} onChange={setLb} />}>
      <div className="wq-row">
        <TickerBox value={sym} onChange={setSym} width={80} /><span className="wq-sub">{tw('vs')}</span><TickerBox value={bench} onChange={setBench} width={80} />
      </div>
      {!st ? <Msg>{error || (loading ? tw('Loading…') : tw('Not enough common history'))}</Msg> : (
        <div className="wq-scroll">
          <div className="wq-kv">
            <div><span>{tw('Beta')}</span><b>{fixed(st.reg.b, 2)}</b></div>
            <div><span>{tw('Alpha (annual)')}</span><b className={signCls(st.alpha)}>{signedPct(st.alpha, 1)}</b></div>
            <div><span>R²</span><b>{fixed(st.reg.r2, 2)}</b></div>
            <div><span>{tw('Correlation')}</span><b>{fixed(st.c, 2)}</b></div>
            <div><span>{tw('Volatility')}</span><b>{fixed(st.va, 1)}% / {fixed(st.vb, 1)}%</b></div>
            <div><span>{tw('Tracking error')}</span><b>{fixed(st.te, 1)}%</b></div>
            <div><span>{tw('Up capture')}</span><b>{fixed(st.upc, 0)}%</b></div>
            <div><span>{tw('Down capture')}</span><b>{fixed(st.dnc, 0)}%</b></div>
            <div><span>{tw('Return')}</span><b><span className={signCls(st.ret)}>{signedPct(st.ret, 1)}</span> / <span className={signCls(st.retb)}>{signedPct(st.retb, 1)}</span></b></div>
          </div>
          <div className="wq-cols" style={{ gridTemplateColumns: w > 640 ? '1fr 1fr' : '1fr', marginTop: 8 }}>
            <div><div className="wq-sub">{tw('Performance')}</div>
              <LineChart height={chartH} fmt={(v) => signedPct(v, 0)} zero series={[
                { label: sym, points: st.t.map((t, i) => [t, (st.ca[i] / st.ca[0] - 1) * 100] as [number, number]) },
                { label: bench, color: pal().textDim, points: st.t.map((t, i) => [t, (st.cb[i] / st.cb[0] - 1) * 100] as [number, number]) }]} /></div>
            <div><div className="wq-sub">{tw('Rolling beta (60 days)')}</div>
              <LineChart height={chartH} fmt={(v) => fixed(v, 2)} hlines={[[1, pal().textFaint]]} series={[{ label: 'β', points: st.roll }]} /></div>
            <div><div className="wq-sub">{tw('Daily returns of %1', sym)}</div>
              <Histogram values={st.ra.map((x) => x * 100)} bins={40} height={chartH} fmt={(v) => `${fixed(v, 1)}%`} mark={st.ra[st.ra.length - 1] * 100} /></div>
          </div>
        </div>
      )}
    </Panel>
  )
}

// ================================================================================================ signals
const SIGNALS_INFO = 'Each member of the chosen index, from its last daily bars (Nasdaq, delayed):\n'
  + 'RSI(14): below 30 oversold, above 70 overbought. STREAK: consecutive up (+) or down (−) closes. GAP: today\'s open against the previous close. 5D: return over 5 days. FROM HIGH / LOW: the last close against the 52-week high and low.\n'
  + 'Filters keep the rows that match. The first scan reads every member\'s bars (a minute for the NASDAQ-100); they are cached after.'
const SIGNAL_UNIVERSES: [IndexId, string][] = [['djia', 'DJIA'], ['ndx', 'NASDAQ-100'], ['sp500', 'S&P 500 (100 largest)']]
type Sig = { s: string; last: number; rsi: number; streak: number; gap: number; r5: number; fromHigh: number; fromLow: number }
export function SignalsWidget({ w }: WidgetProps) {
  const [uni, setUni] = useWidgetSetting('universe', 0)
  const [filter, setFilter] = useWidgetSetting('filter', 0)
  const { index, err } = useIndex(SIGNAL_UNIVERSES[uni]?.[0] ?? 'djia')
  const { rows: scr } = useScreener()
  // the S&P 500's 100 largest by market value (the screener's); the other indexes whole
  const syms = useMemo(() => {
    if (!index) return []
    const cap = new Map((scr ?? []).map((r) => [r.ticker.replace(/[.\-/]/g, ''), r.marketCap ?? 0]))
    const all = index.members.map((m) => m.symbol)
    if (uni !== 2) return all
    if (!scr) return []
    return [...all].sort((a, b) => (cap.get(b.replace(/[.\-/]/g, '')) ?? 0) - (cap.get(a.replace(/[.\-/]/g, '')) ?? 0)).slice(0, 100)
  }, [index, uni, scr])
  const { bars, error, loading } = useDaily(syms, 260)
  const rows: Sig[] = useMemo(() => syms.map((s) => {
    const b: Bar[] = bars[s] ?? []
    if (b.length < 30) return null
    const c = b.map((x) => x.close), last = c[c.length - 1]
    let streak = 0
    for (let i = c.length - 1; i > 0; i--) { const d = Math.sign(c[i] - c[i - 1]); if (!d || (streak && Math.sign(streak) !== d)) break; streak += d }
    const y = b.slice(-252), hi = Math.max(...y.map((x) => x.high)), lo = Math.min(...y.map((x) => x.low))
    return { s, last, rsi: rsi(c).at(-1) ?? NaN, streak, gap: (b[b.length - 1].open / c[c.length - 2] - 1) * 100, r5: (last / c[Math.max(0, c.length - 6)] - 1) * 100,
      fromHigh: (last / hi - 1) * 100, fromLow: (last / lo - 1) * 100 }
  }).filter(Boolean) as Sig[], [bars, syms])
  const FILTERS: [string, (r: Sig) => boolean][] = [
    ['ALL', () => true], ['OVERSOLD', (r) => r.rsi < 30], ['OVERBOUGHT', (r) => r.rsi > 70], ['STREAK ≥ 3', (r) => Math.abs(r.streak) >= 3],
    ['GAP ≥ 2%', (r) => Math.abs(r.gap) >= 2], ['52W HIGH', (r) => r.fromHigh > -2], ['52W LOW', (r) => r.fromLow < 2],
  ]
  const shown = rows.filter(FILTERS[filter]?.[1] ?? (() => true))
  const { sorted, th } = useSorted(shown, { key: 'rsi', desc: false })
  return (
    <Panel className="wq" title={tw('Signal scanner')} info={tw(SIGNALS_INFO)}
      right={<select className="wq-select" value={uni} onChange={(e) => setUni(+e.target.value)}>{SIGNAL_UNIVERSES.map((x, i) => <option key={x[0]} value={i}>{x[1]}</option>)}</select>}>
      <PillBar variant="underline" px={10} items={FILTERS.map((f) => tw(f[0]))} current={filter} onChange={setFilter}
        counts={FILTERS.map((f) => rows.filter(f[1]).length)} />
      {!rows.length ? <Msg>{err || error || (loading && syms.length ? tw('Reading %1 members…', syms.length) : loading || !syms.length ? tw('Loading…') : tw('No data'))}</Msg> : (
        <div className="wq-scroll">
          <table className="wq-table">
            <thead><tr>{th('s', tw('Symbol'), true)}{th('last', tw('Last'))}{th('rsi', 'RSI')}{th('streak', tw('Streak'))}{th('gap', tw('Gap'))}{th('r5', '5D')}
              {w > 460 ? <>{th('fromHigh', tw('From high'))}{th('fromLow', tw('From low'))}</> : null}</tr></thead>
            <tbody>{sorted.map((r) => (
              <tr key={r.s}><td className="l wq-sym">{r.s}</td><td>{fixed(r.last)}</td>
                <td className={r.rsi < 30 ? 'wq-up' : r.rsi > 70 ? 'wq-down' : ''}>{fixed(r.rsi, 1)}</td>
                <td className={signCls(r.streak)}>{r.streak > 0 ? `+${r.streak}` : r.streak < 0 ? `−${-r.streak}` : '0'}</td>
                <td className={signCls(r.gap, 0.05)}>{signedPct(r.gap)}</td><td className={signCls(r.r5)}>{signedPct(r.r5)}</td>
                {w > 460 ? <><td>{signedPct(r.fromHigh, 1)}</td><td>{signedPct(r.fromLow, 1)}</td></> : null}</tr>
            ))}</tbody>
          </table>
        </div>
      )}
      {loading && rows.length ? <div className="wq-note">{tw('Reading %1 members…', syms.length)}</div> : null}
      {fin(rows.length) && error ? <div className="wq-note warn">{error.length > 200 ? error.slice(0, 200) + '…' : error}</div> : null}
    </Panel>
  )
}

