// The one-stock Equities widgets (category "equities", registered in ./index.ts). Each has its own ticker box; the
// ticker is kept per widget instance. Texts: context "widgets".
//   ProfileWidget      company card, key statistics (Nasdaq), technicals from the daily bars (returns, 52 weeks, SMAs, RSI, ATR, volatility)
//   FinancialsWidget   income, balance sheet and cash flow by year or quarter, and their charts (SEC EDGAR as filed)
//   OwnershipWidget    institutional ownership, the largest holders, insiders' trades (Nasdaq, from 13F and Form 4)
//   RatingsWidget      analysts' consensus, counts by month, price targets, earnings surprises (Nasdaq)
//   CompareWidget      up to six companies' reported figures over the years, and their ratios today (SEC EDGAR + screener)
//   NewsWidget         the stock's news (Nasdaq, as in the Charts tab's side panel)
import { useEffect, useMemo, useState } from 'react'
import { useRpc } from '../../core/page'
import { pal } from '../../core/theme'
import { date, ago } from '../../core/format'
import { openWebLink } from '../../core/ipc'
import { Panel, PillBar } from '../../kit'
import type { Financials, News } from '../../api/charts'
import { fundamentals, type Ownership, type Analysts, type Profile, type Fundamentals, type FundTable, type MetricKey } from '../../api/equities'
import type { WidgetProps } from '../registry'
import { LineChart, BarChart, Donut, seriesColor } from '../common/charts'
import {
  tw, fin, errText, money, compactNum, signedPct, fixed, signCls, isoDay, useWidgetSetting, useDaily, Msg, TickerBox, PERIODS,
  periodReturn, returns, std, rsi, sma, atr,
} from '../common/util'
import { useScreener } from './MarketWidgets'
import { useLinked } from '../links'

/** The widget's ticker, shared with the widgets linked to it by stock (links.ts). */
function useTicker(def = 'AAPL') { return useLinked('stock', useWidgetSetting<string>('symbol', def)) }

// ================================================================================================ profile
const PROFILE_INFO = 'The company (Nasdaq\'s profile and quote summary, delayed), its key statistics (as the Charts tab\'s financials panel shows them) and technicals computed here from its daily closes:\n'
  + 'returns over each period; the 52-week range; the last close against its 20-, 50- and 200-day simple moving averages; RSI(14); ATR(14) as a % of the price; volatility: annualised standard deviation of 30 daily returns.'
/** Nasdaq's key statistics the card already shows (from its profile and quote). */
const DUP_STATS = /exchange|sector|industry|market cap|1 ?-?year target|ex.?dividend|annualized dividend|current yield|pay date|previous close|52 week/i
export function ProfileWidget({ w }: WidgetProps) {
  const [sym, setSym] = useTicker()
  const p = useRpc<Profile>('equities.profile', { symbol: sym }, [sym])
  const f = useRpc<Financials>('charts.financials', { symbol: `US:${sym}`, frequency: 'annual' }, [sym])
  const { bars } = useDaily([sym], 1300)
  const b = bars[sym] ?? []
  const tech = useMemo(() => {
    if (b.length < 30) return null
    const c = b.map((x) => x.close), last = c[c.length - 1]
    const y = b.slice(-252), hi = Math.max(...y.map((x) => x.high)), lo = Math.min(...y.map((x) => x.low))
    const r = returns(c.slice(-31))
    return {
      last, hi, lo, pos: hi > lo ? (last - lo) / (hi - lo) : 0.5,
      sma: [20, 50, 200].map((n) => { const s = sma(c, n); return fin(s) ? (last / s - 1) * 100 : null }),
      rsi: rsi(c).at(-1) ?? NaN, atr: (atr(b) / last) * 100, vol: std(r) * Math.sqrt(252) * 100,
    }
  }, [b])
  const d = p.data
  return (
    <Panel className="wq" title={tw('Company profile')} info={tw(PROFILE_INFO)} right={<TickerBox value={sym} onChange={setSym} />}>
      {!d ? <Msg>{p.error || tw('Loading…')}</Msg> : (
        <div className="wq-scroll">
          <div className="wq-row between" style={{ alignItems: 'flex-end', marginBottom: 6 }}>
            <div className="wq-grow">
              <div className="wq-title">{d.name || d.symbol}</div>
              <div className="wq-note">{[d.exchange, d.sector, d.industry, d.region].filter(Boolean).join(' · ')}</div>
            </div>
            {tech ? <div style={{ textAlign: 'right' }}><div className="wq-big">{fixed(tech.last)}</div>
              <div className={`wq-note ${signCls(fin(d.prevClose) ? tech.last - d.prevClose : null)}`}>{fin(d.prevClose) ? signedPct((tech.last / d.prevClose - 1) * 100) : ''}</div></div> : null}
          </div>
          <div className="wq-kv">
            <div><span>{tw('Mkt cap')}</span><b>{money(d.marketCap)}</b></div>
            <div><span>{tw('1-year target')}</span><b>{fixed(d.target1y)}</b></div>
            <div><span>{tw('Dividend')}</span><b>{fin(d.dividend) ? `${fixed(d.dividend)} (${fixed(d.yieldPct)}%)` : '—'}</b></div>
            <div><span>{tw('Ex-dividend')}</span><b>{d.exDividend || '—'}</b></div>
            {(f.data?.stats ?? []).filter((s) => !DUP_STATS.test(s.label)).slice(0, 12).map((s) => <div key={s.label}><span>{s.label}</span><b>{s.value || '—'}</b></div>)}
          </div>
          {tech ? (
            <>
              <div className="wq-sub" style={{ marginTop: 10 }}>{tw('Technicals')}</div>
              <div className="wq-kv">
                {PERIODS.filter((x) => x[1] !== 0).slice(0, w > 500 ? 9 : 6).map(([l, n]) => { const v = periodReturn(b, n); return <div key={l}><span>{l}</span><b className={signCls(v)}>{signedPct(v)}</b></div> })}
              </div>
              <div style={{ margin: '8px 0 2px' }}>
                <div className="wq-range"><i style={{ left: `${tech.pos * 100}%` }} /></div>
                <div className="wq-range-l"><span>{tw('52W low')} {fixed(tech.lo)}</span><span>{tw('52W high')} {fixed(tech.hi)}</span></div>
              </div>
              <div className="wq-kv">
                {['SMA 20', 'SMA 50', 'SMA 200'].map((l, i) => <div key={l}><span>{tw('vs %1', l)}</span><b className={signCls(tech.sma[i])}>{signedPct(tech.sma[i])}</b></div>)}
                <div><span>RSI 14</span><b className={tech.rsi > 70 ? 'wq-down' : tech.rsi < 30 ? 'wq-up' : ''}>{fixed(tech.rsi, 1)}</b></div>
                <div><span>ATR 14</span><b>{fixed(tech.atr)}%</b></div>
                <div><span>{tw('Volatility 30D')}</span><b>{fixed(tech.vol, 1)}%</b></div>
              </div>
            </>
          ) : null}
          {d.description ? <p className="wq-desc">{d.description}</p> : null}
          {d.website ? <button className="wq-link" onClick={() => openWebLink(d.website.startsWith('http') ? d.website : `https://${d.website}`)}>{d.website} ↗</button> : null}
        </div>
      )}
    </Panel>
  )
}

// ================================================================================================ financial statements
const STATEMENTS: { title: string; rows: [MetricKey | string, string, 'usd' | 'eps' | 'shares' | 'pct'][] }[] = [
  { title: 'INCOME', rows: [['revenue', 'Revenue', 'usd'], ['grossProfit', 'Gross profit', 'usd'], ['operatingIncome', 'Operating income', 'usd'], ['netIncome', 'Net income', 'usd'],
    ['rnd', 'Research & development', 'usd'], ['dna', 'Depreciation & amortisation', 'usd'], ['eps', 'EPS', 'eps'], ['epsDiluted', 'EPS diluted', 'eps'], ['shares', 'Diluted shares', 'shares'],
    ['dividendsPerShare', 'Dividend a share', 'eps'], ['gm', 'Gross margin', 'pct'], ['om', 'Operating margin', 'pct'], ['nm', 'Net margin', 'pct']] },
  { title: 'BALANCE', rows: [['assets', 'Total assets', 'usd'], ['liabilities', 'Total liabilities', 'usd'], ['equity', 'Shareholders\' equity', 'usd'], ['cash', 'Cash', 'usd'],
    ['debt', 'Long-term debt', 'usd'], ['de', 'Debt / equity', 'pct'], ['roe', 'Return on equity', 'pct']] },
  { title: 'CASH FLOW', rows: [['operatingCashFlow', 'Operating cash flow', 'usd'], ['capex', 'Capital expenditure', 'usd'], ['fcf', 'Free cash flow', 'usd'], ['fcfm', 'FCF margin', 'pct']] },
]
/** A metric's values, the derived ones (margins, FCF, ratios) computed from the filed ones. */
export function metric(t: FundTable, k: string): (number | null)[] {
  const m = t.metrics as Record<string, (number | null)[]>
  const div = (a: (number | null)[], b: (number | null)[]) => a.map((x, i) => (fin(x) && fin(b[i]) && b[i] ? (x / b[i]!) * 100 : null))
  switch (k) {
    case 'gm': return div(m.grossProfit, m.revenue)
    case 'om': return div(m.operatingIncome, m.revenue)
    case 'nm': return div(m.netIncome, m.revenue)
    case 'de': return div(m.debt, m.equity)
    case 'roe': return div(m.netIncome, m.equity)
    case 'fcf': return m.operatingCashFlow.map((x, i) => (fin(x) && fin(m.capex[i]) ? x - m.capex[i]! : null))
    case 'fcfm': return div(metric(t, 'fcf'), m.revenue)
    default: return m[k] ?? t.periods.map(() => null)
  }
}
const fmtKind = (v: number | null, kind: string) => (kind === 'usd' ? money(v) : kind === 'pct' ? (fin(v) ? `${fixed(v, 1)}%` : '—') : kind === 'shares' ? compactNum(v) : fixed(v))
const FIN_INFO = 'Figures as the company filed them with the SEC (10-K and 10-Q, XBRL), placed on calendar periods by SEC\'s frames: a fiscal year ending in September shows under the calendar year it mostly covers. Per-share figures are as filed then, not adjusted for later splits. A fourth quarter is the year less its three quarters. Margins, free cash flow (operating cash flow − capital expenditure) and ratios are computed here. US companies only (foreign filers report under IFRS).'
export function FinancialsWidget({ w, h }: WidgetProps) {
  const [sym, setSym] = useTicker()
  const [freq, setFreq] = useWidgetSetting('freq', 0)
  const [view, setView] = useWidgetSetting('view', 3)
  const r = useRpc<Fundamentals>('equities.fundamentals', { symbol: sym }, [sym])
  const t = r.data ? (freq === 0 ? r.data.annual : r.data.quarterly) : null
  const n = Math.max(3, Math.min(freq === 0 ? 12 : 16, Math.floor((w - 190) / 78)))
  const cols = t ? t.periods.slice(-n) : []
  const sl = (v: (number | null)[]) => v.slice(-n)
  const chartH = Math.max(110, (h - 150) / 2)
  return (
    <Panel className="wq" title={tw('Financial statements')} info={tw(FIN_INFO)} right={<TickerBox value={sym} onChange={setSym} />}>
      <div className="wq-row between">
        <PillBar variant="underline" px={10} items={[tw('INCOME'), tw('BALANCE'), tw('CASH FLOW'), tw('CHARTS')]} current={view} onChange={setView} />
        <PillBar variant="boxed" px={10} items={[tw('ANNUAL'), tw('QUARTERLY')]} current={freq} onChange={setFreq} />
      </div>
      {!t ? <Msg>{r.error || tw('Loading…')}</Msg> : view < 3 ? (
        <div className="wq-scroll">
          <table className="wq-table">
            <thead><tr><th className="l">{r.data!.name}</th>{cols.map((p) => <th key={p.label}>{p.label}</th>)}</tr></thead>
            <tbody>{STATEMENTS[view].rows.map(([k, label, kind]) => {
              const v = sl(metric(t, k))
              if (v.every((x) => x == null)) return null
              return <tr key={k}><td className="l">{tw(label)}</td>{v.map((x, i) => <td key={i} className={kind === 'pct' || k === 'netIncome' || k === 'fcf' ? signCls(x) : ''}>{fmtKind(x, kind)}</td>)}</tr>
            })}</tbody>
          </table>
        </div>
      ) : (
        <div className="wq-scroll">
          <div className="wq-cols" style={{ gridTemplateColumns: w > 700 ? '1fr 1fr' : '1fr' }}>
            <div><div className="wq-sub">{tw('Revenue and profits')}</div>
              <BarChart labels={cols.map((p) => p.label)} height={chartH} fmt={(v) => money(v, 1)}
                groups={[{ label: tw('Revenue'), values: sl(metric(t, 'revenue')) }, { label: tw('Operating income'), values: sl(metric(t, 'operatingIncome')) }, { label: tw('Net income'), values: sl(metric(t, 'netIncome')) }]} /></div>
            <div><div className="wq-sub">{tw('Margins')}</div>
              <LineChart height={chartH} fmt={(v) => `${fixed(v, 0)}%`} zero xFmt={(x) => cols.find((p) => isoDay(p.end) >= x - 1)?.label ?? ''}
                series={[['gm', 'Gross margin'], ['om', 'Operating margin'], ['nm', 'Net margin'], ['fcfm', 'FCF margin']].map(([k, l], i) => ({
                  label: tw(l), color: seriesColor(i), points: cols.map((p, j) => [isoDay(p.end), sl(metric(t, k))[j] ?? NaN] as [number, number]) }))} /></div>
            <div><div className="wq-sub">{tw('EPS diluted')}</div>
              <BarChart labels={cols.map((p) => p.label)} height={chartH} fmt={(v) => fixed(v)} colorBySign groups={[{ label: 'EPS', values: sl(metric(t, 'epsDiluted')) }]} /></div>
            <div><div className="wq-sub">{tw('Cash flow')}</div>
              <BarChart labels={cols.map((p) => p.label)} height={chartH} fmt={(v) => money(v, 1)}
                groups={[{ label: tw('Operating cash flow'), values: sl(metric(t, 'operatingCashFlow')) }, { label: tw('Free cash flow'), values: sl(metric(t, 'fcf')) }]} /></div>
          </div>
        </div>
      )}
    </Panel>
  )
}

// ================================================================================================ ownership
const OWN_INFO = 'Institutional ownership from the holders\' 13F filings and insiders\' trades from their Form 4 filings, as Nasdaq compiles them (holdings are as of each holder\'s last filing, up to a quarter old).\n'
  + 'POSITIONS: holders that increased, decreased, kept or opened / closed a position last quarter. INSIDERS: number of buys and sells, and shares, over 3 and 12 months.'
export function OwnershipWidget({ w }: WidgetProps) {
  const [sym, setSym] = useTicker()
  const [view, setView] = useWidgetSetting('view', 0)
  const r = useRpc<Ownership>('equities.ownership', { symbol: sym }, [sym])
  const d = r.data
  const p = pal()
  return (
    <Panel className="wq" title={tw('Ownership & insiders')} info={tw(OWN_INFO)} right={<TickerBox value={sym} onChange={setSym} />}>
      <PillBar variant="underline" px={10} items={[tw('INSTITUTIONS'), tw('INSIDERS')]} current={view} onChange={setView} />
      {!d ? <Msg>{r.error || tw('Loading…')}</Msg> : (
        <div className="wq-scroll">
          {view === 0 ? (
            <>
              <div className="wq-row" style={{ alignItems: 'flex-start', gap: 18 }}>
                <Donut size={110} parts={[{ label: tw('Institutions'), value: d.institutionalPct ?? 0, color: p.accent }, { label: tw('Others'), value: Math.max(0, 100 - (d.institutionalPct ?? 0)), color: p.textFaint }]}
                  center={<>{fixed(d.institutionalPct, 1)}%</>} />
                <div className="wq-kv wq-grow">
                  <div><span>{tw('Holders')}</span><b>{compactNum(d.holdersCount, 0)}</b></div>
                  <div><span>{tw('Held value')}</span><b>{money(fin(d.institutionalValueM) ? d.institutionalValueM * 1e6 : null)}</b></div>
                  <div><span>{tw('Shares out')}</span><b>{compactNum(fin(d.sharesOutstandingM) ? d.sharesOutstandingM * 1e6 : null)}</b></div>
                  {d.positions.map((x) => <div key={x.label}><span>{tw(x.label)}</span><b>{compactNum(x.holders, 0)} · {compactNum(x.shares)}</b></div>)}
                </div>
              </div>
              <div className="wq-sub" style={{ marginTop: 8 }}>{tw('Largest holders')}</div>
              <table className="wq-table">
                <thead><tr><th className="l">{tw('Holder')}</th><th>{tw('Shares')}</th><th>{tw('Change')}</th><th>{tw('Value')}</th>{w > 480 ? <th>{tw('As of')}</th> : null}</tr></thead>
                <tbody>{d.holders.map((x) => (
                  <tr key={x.name}><td className="l name" style={{ maxWidth: Math.max(120, w - 330) }}>{x.name}</td><td>{compactNum(x.shares)}</td>
                    <td className={signCls(x.changePct)}>{signedPct(x.changePct)}</td><td>{money(x.value)}</td>{w > 480 ? <td className="wq-dim">{x.date}</td> : null}</tr>
                ))}</tbody>
              </table>
            </>
          ) : (
            <>
              <table className="wq-table" style={{ marginBottom: 8 }}>
                <thead><tr><th className="l" /><th>{tw('3 months')}</th><th>{tw('12 months')}</th></tr></thead>
                <tbody>
                  {d.insiderCounts.map((c) => <tr key={c.label}><td className="l">{tw(c.label)}</td><td>{compactNum(c.m3, 0)}</td><td>{compactNum(c.m12, 0)}</td></tr>)}
                  {d.insiderShares.map((c) => <tr key={'s' + c.label}><td className="l">{tw(c.label)}</td><td>{compactNum(c.m3)}</td><td>{compactNum(c.m12)}</td></tr>)}
                </tbody>
              </table>
              <table className="wq-table">
                <thead><tr><th className="l">{tw('Date')}</th><th className="l">{tw('Insider')}</th>{w > 520 ? <th className="l">{tw('Relation')}</th> : null}<th className="l">{tw('Transaction')}</th><th>{tw('Shares')}</th><th>{tw('Price')}</th><th>{tw('Held after')}</th></tr></thead>
                <tbody>{d.insiderTrades.map((x, i) => (
                  <tr key={i}><td className="l wq-dim">{x.date}</td><td className="l name" style={{ maxWidth: 150 }}>{x.insider}</td>{w > 520 ? <td className="l name" style={{ maxWidth: 140 }}>{x.relation}</td> : null}
                    <td className={`l ${/buy|purchase/i.test(x.kind) ? 'wq-up' : /sell|sale/i.test(x.kind) ? 'wq-down' : 'wq-dim'}`}>{x.kind}</td>
                    <td>{compactNum(x.shares)}</td><td>{fixed(x.price)}</td><td>{compactNum(x.held)}</td></tr>
                ))}</tbody>
              </table>
            </>
          )}
        </div>
      )}
      {d?.error ? <div className="wq-note warn">{d.error}</div> : null}
    </Panel>
  )
}

// ================================================================================================ analysts
const RATINGS_INFO = 'Wall Street analysts covering the stock, as Nasdaq compiles them: the mean rating, buy / hold / sell counts by month with the price, the 12-month price targets (low, mean, high) against the last price, and the last quarters\' EPS against the consensus forecast.'
export function RatingsWidget({ w, h }: WidgetProps) {
  const [sym, setSym] = useTicker()
  const r = useRpc<Analysts>('equities.analysts', { symbol: sym }, [sym])
  const p = useRpc<Profile>('equities.profile', { symbol: sym }, [sym])
  const d = r.data, pc = pal()
  const price = p.data?.prevClose ?? d?.history.at(-1)?.price ?? null
  const tot = (d?.buy ?? 0) + (d?.hold ?? 0) + (d?.sell ?? 0)
  const lo = Math.min(d?.targetLow ?? Infinity, price ?? Infinity), hi = Math.max(d?.targetHigh ?? -Infinity, price ?? -Infinity)
  const at = (v: number | null) => (fin(v) && hi > lo ? `${((v - lo) / (hi - lo)) * 100}%` : '0')
  const chartH = Math.max(100, (h - 250) / 2)
  return (
    <Panel className="wq" title={tw('Analyst ratings')} info={tw(RATINGS_INFO)} right={<TickerBox value={sym} onChange={setSym} />}>
      {!d ? <Msg>{r.error || tw('Loading…')}</Msg> : (
        <div className="wq-scroll">
          <div className="wq-row" style={{ gap: 18, alignItems: 'flex-end' }}>
            <div><div className="wq-sub">{tw('Consensus')}</div><div className="wq-big" style={{ color: /buy/i.test(d.meanRating) ? pc.up : /sell/i.test(d.meanRating) ? pc.down : pc.text }}>{d.meanRating ? tw(d.meanRating) : '—'}</div></div>
            <div className="wq-grow">
              <div className="wq-stack">
                <div style={{ width: `${((d.buy ?? 0) / (tot || 1)) * 100}%`, background: pc.up }} />
                <div style={{ width: `${((d.hold ?? 0) / (tot || 1)) * 100}%`, background: pc.textMute }} />
                <div style={{ width: `${((d.sell ?? 0) / (tot || 1)) * 100}%`, background: pc.down }} />
              </div>
              <div className="wq-legend" style={{ marginTop: 4 }}>
                <span><i style={{ background: pc.up }} />{tw('Buy')}<b>{d.buy ?? 0}</b></span><span><i style={{ background: pc.textMute }} />{tw('Hold')}<b>{d.hold ?? 0}</b></span>
                <span><i style={{ background: pc.down }} />{tw('Sell')}<b>{d.sell ?? 0}</b></span>
              </div>
            </div>
          </div>
          {fin(d.targetMean) ? (
            <div style={{ margin: '10px 0 4px' }}>
              <div className="wq-sub">{tw('Price targets')} · {tw('mean %1 (%2)', fixed(d.targetMean), fin(price) ? signedPct((d.targetMean / price - 1) * 100, 1) : '—')}</div>
              <div className="wq-range"><em style={{ left: at(d.targetMean) }} />{fin(price) ? <i style={{ left: at(price) }} /> : null}</div>
              <div className="wq-range-l"><span>{tw('Low')} {fixed(d.targetLow)}</span><span>{tw('Price')} {fixed(price)}</span><span>{tw('High')} {fixed(d.targetHigh)}</span></div>
            </div>
          ) : null}
          {d.history.length ? (
            <>
              <div className="wq-sub" style={{ marginTop: 8 }}>{tw('Ratings by month')}</div>
              <BarChart stacked labels={d.history.map((x) => x.date.slice(0, 7))} height={chartH} fmt={(v) => fixed(v, 0)}
                groups={[{ label: tw('Buy'), color: pc.up, values: d.history.map((x) => x.buy) }, { label: tw('Hold'), color: pc.textMute, values: d.history.map((x) => x.hold) }, { label: tw('Sell'), color: pc.down, values: d.history.map((x) => x.sell) }]} />
              <LineChart height={Math.max(70, chartH * 0.6)} fmt={(v) => fixed(v)} series={[{ label: tw('Price'), points: d.history.filter((x) => fin(x.price)).map((x) => [isoDay(x.date), x.price!] as [number, number]) }]} />
            </>
          ) : null}
          {d.surprises.length ? (
            <>
              <div className="wq-sub" style={{ marginTop: 8 }}>{tw('Earnings surprises')}</div>
              <table className="wq-table">
                <thead><tr><th className="l">{tw('Quarter')}</th>{w > 420 ? <th className="l">{tw('Reported')}</th> : null}<th>{tw('EPS')}</th><th>{tw('Forecast')}</th><th>{tw('Surprise')}</th></tr></thead>
                <tbody>{d.surprises.map((s) => <tr key={s.quarter + s.reported}><td className="l">{s.quarter}</td>{w > 420 ? <td className="l wq-dim">{s.reported}</td> : null}<td>{fixed(s.eps)}</td><td>{fixed(s.forecast)}</td><td className={signCls(s.surprisePct)}>{signedPct(s.surprisePct, 1)}</td></tr>)}</tbody>
              </table>
            </>
          ) : null}
          {d.firms.length ? <div className="wq-note" style={{ marginTop: 6 }}>{tw('Firms: %1', d.firms.join(', '))}</div> : null}
        </div>
      )}
    </Panel>
  )
}

// ================================================================================================ compare
const COMPARE_METRICS: [string, string, 'usd' | 'eps' | 'pct' | 'shares'][] = [
  ['revenue', 'Revenue', 'usd'], ['netIncome', 'Net income', 'usd'], ['operatingIncome', 'Operating income', 'usd'], ['grossProfit', 'Gross profit', 'usd'],
  ['epsDiluted', 'EPS diluted', 'eps'], ['fcf', 'Free cash flow', 'usd'], ['gm', 'Gross margin', 'pct'], ['om', 'Operating margin', 'pct'], ['nm', 'Net margin', 'pct'],
  ['roe', 'Return on equity', 'pct'], ['de', 'Debt / equity', 'pct'], ['rnd', 'Research & development', 'usd'], ['assets', 'Total assets', 'usd'], ['cash', 'Cash', 'usd'], ['shares', 'Diluted shares', 'shares'],
]
const COMPARE_INFO = 'Several companies\' reported figures (SEC EDGAR, annual, by calendar year) on one chart, and a table of each one today: market value (delayed screener), the last year\'s revenue and net income, net margin, P/E and P/S (market value / last year\'s net income or revenue), return on equity and debt / equity.'
export function CompareWidget({ w, h }: WidgetProps) {
  const [list, setList] = useWidgetSetting<string[]>('symbols', ['AAPL', 'MSFT', 'GOOGL', 'AMZN'])
  const [mk, setMk] = useWidgetSetting('metric', 'revenue')
  const [add, setAdd] = useState('')
  const [data, setData] = useState<Record<string, Fundamentals | string>>({})
  const { rows } = useScreener()
  useEffect(() => {
    for (const s of list) if (!(s in data)) {
      setData((d) => ({ ...d, [s]: '' }))
      fundamentals(s).then((f) => setData((d) => ({ ...d, [s]: f }))).catch((e) => setData((d) => ({ ...d, [s]: errText(e) })))
    }
  }, [list.join(',')])
  const kind = COMPARE_METRICS.find((m) => m[0] === mk)?.[2] ?? 'usd'
  const series = list.map((s, i) => {
    const f = data[s]
    if (!f || typeof f === 'string') return null
    return { label: s, color: seriesColor(i), points: f.annual.periods.map((p, j) => [isoDay(p.end), metric(f.annual, mk)[j] ?? NaN] as [number, number]).filter((x) => Number.isFinite(x[1])).slice(-15) }
  }).filter(Boolean) as { label: string; color: string; points: [number, number][] }[]
  const cap = (s: string) => rows?.find((r) => r.ticker === s)?.marketCap ?? null
  const last = (f: Fundamentals, k: string) => { const v = metric(f.annual, k); for (let i = v.length - 1; i >= 0; i--) if (fin(v[i])) return v[i]; return null }
  return (
    <Panel className="wq" title={tw('Fundamentals compared')} info={tw(COMPARE_INFO)}
      right={<select className="wq-select" value={mk} onChange={(e) => setMk(e.target.value)}>{COMPARE_METRICS.map(([k, l]) => <option key={k} value={k}>{tw(l)}</option>)}</select>}>
      <div className="wq-row">
        {list.map((s, i) => <span key={s} className="wq-legend"><span><i style={{ background: seriesColor(i) }} /><b className="wq-sym">{s}</b><button className="wq-x" onClick={() => setList(list.filter((x) => x !== s))}>✕</button></span></span>)}
        {list.length < 6 ? <TickerBox value={add} onChange={(v) => { if (!list.includes(v)) setList([...list, v]); setAdd('') }} width={80} /> : null}
      </div>
      {!series.length ? <Msg>{Object.values(data).find((x) => typeof x === 'string' && x) as string || tw('Loading…')}</Msg> : (
        <LineChart series={series} height={Math.max(120, h - 110 - list.length * 26)} fmt={(v) => fmtKind(v, kind)} zero={kind === 'pct'} />
      )}
      <div className="wq-scroll" style={{ flex: 'none' }}>
        <table className="wq-table">
          <thead><tr><th className="l">{tw('Symbol')}</th><th>{tw('Mkt cap')}</th><th>{tw('Revenue')}</th>{w > 520 ? <th>{tw('Net income')}</th> : null}<th>{tw('Net margin')}</th><th>P/E</th><th>P/S</th>{w > 600 ? <><th>ROE</th><th>D/E</th></> : null}</tr></thead>
          <tbody>{list.map((s) => {
            const f = data[s]
            if (!f || typeof f === 'string') return <tr key={s}><td className="l wq-sym">{s}</td><td colSpan={8} className="l wq-dim">{f || tw('Loading…')}</td></tr>
            const c = cap(s), rev = last(f, 'revenue'), ni = last(f, 'netIncome')
            return <tr key={s}><td className="l wq-sym">{s}</td><td>{money(c)}</td><td>{money(rev)}</td>{w > 520 ? <td>{money(ni)}</td> : null}<td>{fmtKind(last(f, 'nm'), 'pct')}</td>
              <td>{fin(c) && fin(ni) && ni > 0 ? fixed(c / ni, 1) : '—'}</td><td>{fin(c) && fin(rev) && rev > 0 ? fixed(c / rev, 1) : '—'}</td>
              {w > 600 ? <><td>{fmtKind(last(f, 'roe'), 'pct')}</td><td>{fmtKind(last(f, 'de'), 'pct')}</td></> : null}</tr>
          })}</tbody>
        </table>
      </div>
    </Panel>
  )
}

// ================================================================================================ news
const NEWS_INFO = 'The latest articles about the stock (Nasdaq\'s news feed). Click a headline to open it in the browser.'
export function NewsWidget({ w }: WidgetProps) {
  const [sym, setSym] = useTicker()
  const r = useRpc<News>('charts.news', { symbol: `US:${sym}` }, [sym], 10 * 60_000)
  return (
    <Panel className="wq" title={tw('Ticker news')} info={tw(NEWS_INFO)} right={<TickerBox value={sym} onChange={setSym} />}>
      {!r.data ? <Msg>{r.error || tw('Loading…')}</Msg> : !r.data.items.length ? <Msg>{r.data.note || tw('No news')}</Msg> : (
        <div className="wq-scroll">
          {r.data.items.map((n, i) => (
            <div key={i} className="wq-news" onClick={() => openWebLink(n.url)}>
              <div className="t">{n.title}</div>
              <div className="m"><b>{n.source}</b> · {n.time ? (Date.now() - n.time < 86400_000 ? ago(n.time) : date(n.time, { day: '2-digit', month: 'short', year: 'numeric' })) : n.ago}</div>
              {w > 380 && n.summary ? <div className="s">{n.summary}</div> : null}
            </div>
          ))}
        </div>
      )}
    </Panel>
  )
}
