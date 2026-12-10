// The Investors widgets (category "investors", registered in ./index.ts). Texts: context "widgets".
//   FundsWidget     13F portfolios of 38 investors followed for their picks and 16 large institutions (SEC EDGAR):
//                   their list, the quarter's notable moves, the stocks most bought / sold / owned, one portfolio in
//                   detail with its value over the years. Needs the user's name and e-mail in Sources (SEC's rule).
//   CongressWidget  stock trades of members of the House of Representatives (their periodic transaction reports):
//                   the latest, the most bought and sold by quarter, the most active members
// Both read in the background in Rust (crates/dw-equities/src/funds.rs, congress.rs) and show the progress.
import { useEffect, useMemo, useState } from 'react'
import { useRpc, useInterval } from '../../core/page'
import { pal } from '../../core/theme'
import { openWebLink } from '../../core/ipc'
import { Panel, PillBar } from '../../kit'
import { fundsPortfolio, type FundsOverview, type Portfolio, type CongressOverview, type CongressTrade, type Tally } from '../../api/equities'
import type { WidgetProps } from '../registry'
import { BarChart, Donut } from '../common/charts'
import { tw, fin, errText, money, compactNum, signedPct, fixed, useWidgetSetting, Msg, KeyNotice, useSorted } from '../common/util'

function Progress({ done, total, running, what }: { done: number; total: number; running: boolean; what: string }) {
  if (!running || !total) return null
  return (
    <div>
      <div className="wq-progress"><div style={{ width: `${(done / total) * 100}%` }} /></div>
      <div className="wq-note">{tw('Reading %1: %2 of %3…', what, done, total)}</div>
    </div>
  )
}
const ACT: Record<string, string> = { new: 'NEW', add: 'ADDED', reduce: 'REDUCED', sold: 'SOLD', hold: 'HELD' }
function Activity({ a, pct }: { a: string; pct?: number | null }) {
  if (!a) return <span className="wq-dim">—</span>
  const cls = a === 'new' || a === 'add' ? 'up' : a === 'sold' || a === 'reduce' ? 'down' : 'flat'
  return <span className={`wq-chip ${cls}`}>{tw(ACT[a] ?? a)}{fin(pct) && (a === 'add' || a === 'reduce') ? ` ${signedPct(pct, 0)}` : ''}</span>
}

// ================================================================================================ 13F
const FUNDS_INFO = 'What investors and institutions held at the end of each quarter, from the Form 13F-HR they file with the SEC within 45 days (US-listed stocks, ETFs and options only: no shorts, bonds, cash or foreign shares).\n'
  + 'MOVES: the last quarter\'s new positions, sales and changes of 10% or more, in positions weighing 1% of a portfolio or more (investors only). MOST BOUGHT / SOLD: how many investors added to / cut a stock. MOST OWNED: in how many investors\' portfolios. BIGGEST: their combined value.\n'
  + 'Tickers: OpenFIGI\'s for each security\'s CUSIP (the 40 largest lines of each portfolio). Value: as filed, at the quarter\'s end prices.'
export function FundsWidget({ w, h }: WidgetProps) {
  const [view, setView] = useWidgetSetting('view', 0)
  const [sel, setSel] = useWidgetSetting<string>('manager', '')
  const o = useRpc<FundsOverview>('funds.overview', {}, [])
  useInterval(() => { if (o.data?.running) o.reload() }, 4000)
  const d = o.data
  if (d && d.status !== 'ok') return (
    <Panel className="wq" title={tw('13F funds')} info={tw(FUNDS_INFO)}>
      {d.status === 'disabled' ? <Msg>{tw('SEC EDGAR filings are switched off in Sources.')}</Msg> : (
        <KeyNotice title={tw('Your contact for SEC EDGAR')} link="https://www.sec.gov/os/accessing-edgar-data" linkLabel={tw('SEC fair-access policy')}
          lines={[tw('The SEC asks every program that reads its filings to say who runs it: your name and e-mail, sent to the SEC only, in the requests\' User-Agent.'),
            tw('In Sources › U.S. Securities and Exchange Commission (EDGAR filings), enter them as: Firstname Lastname name@example.com'),
            tw('The first reading takes a few minutes (about 200 filings); the portfolios are then refreshed twice a day.')]} />
      )}
    </Panel>
  )
  if (sel) return <PortfolioView id={sel} back={() => setSel('')} w={w} h={h} />
  const investors = d?.managers.filter((m) => m.kind === 'investor') ?? []
  const institutions = d?.managers.filter((m) => m.kind === 'institution') ?? []
  const tallies: [string, Tally[], (n: number) => string][] = [
    ['MOST BOUGHT', d?.mostBought ?? [], (n) => tw('%1 investors', n)], ['MOST SOLD', d?.mostSold ?? [], (n) => tw('%1 investors', n)],
    ['MOST OWNED', d?.mostOwned ?? [], (n) => tw('%1 investors', n)], ['BIGGEST', d?.biggest ?? [], (n) => money(n)],
  ]
  return (
    <Panel className="wq" title={tw('13F funds')} info={tw(FUNDS_INFO)}>
      <PillBar variant="underline" px={10} items={[tw('INVESTORS'), tw('INSTITUTIONS'), tw('MOVES'), tw('STOCKS')]} current={view} onChange={setView} />
      {d ? <Progress done={d.done} total={d.total} running={d.running} what={tw('13F filings')} /> : null}
      {!d ? <Msg>{o.error || tw('Loading…')}</Msg> : !d.managers.length ? <Msg>{d.error || tw('Reading the filings…')}</Msg> : (
        <div className="wq-scroll">
          {view <= 1 ? (
            <table className="wq-table">
              <thead><tr><th className="l">{view === 0 ? tw('Investor') : tw('Institution')}</th>{w > 520 ? <th className="l">{tw('Firm')}</th> : null}<th>{tw('Value')}</th><th>{tw('Positions')}</th><th>{tw('Top 10')}</th><th>{tw('Quarter')}</th></tr></thead>
              <tbody>{(view === 0 ? investors : institutions).map((m) => (
                <tr key={m.id} className="click" onClick={() => setSel(m.id)} title={m.error}>
                  <td className="l"><b>{m.person}</b>{m.error ? <span className="wq-down"> ⚠</span> : null}</td>{w > 520 ? <td className="l name">{m.firm}</td> : null}
                  <td>{money(m.value)}</td><td>{m.positions || '—'}</td><td>{m.positions ? `${fixed(m.top10Pct, 0)}%` : '—'}</td><td className="wq-dim">{m.quarter}</td>
                </tr>
              ))}</tbody>
            </table>
          ) : view === 2 ? (
            <table className="wq-table">
              <thead><tr><th className="l">{tw('Investor')}</th><th className="l">{tw('Stock')}</th><th className="l">{tw('Move')}</th><th>{tw('Weight')}</th>{w > 480 ? <th>{tw('Value')}</th> : null}<th>{tw('Quarter')}</th></tr></thead>
              <tbody>{d.moves.map((m, i) => (
                <tr key={i} className="click" onClick={() => setSel(m.manager)}><td className="l">{m.person}</td>
                  <td className="l"><b className="wq-sym">{m.ticker}</b> {w > 560 ? <span className="wq-dim">{m.issuer}</span> : null}</td>
                  <td className="l"><Activity a={m.activity} pct={m.changePct} /></td><td>{fixed(m.weight, 1)}%</td>{w > 480 ? <td>{money(m.value)}</td> : null}<td className="wq-dim">{m.quarter}</td></tr>
              ))}</tbody>
            </table>
          ) : (
            <div className="wq-cols" style={{ gridTemplateColumns: `repeat(${w > 900 ? 4 : w > 460 ? 2 : 1}, 1fr)` }}>
              {tallies.map(([title, rows, f]) => (
                <div key={title}>
                  <div className="wq-sub">{tw(title)}</div>
                  <table className="wq-table"><tbody>{rows.map((r) => (
                    <tr key={r.ticker}><td className="l wq-sym">{r.ticker}</td><td className="l name" style={{ maxWidth: 110 }}>{r.issuer}</td><td>{f(r.n)}</td></tr>
                  ))}</tbody></table>
                </div>
              ))}
            </div>
          )}
        </div>
      )}
      {d?.error && !d.running ? <div className="wq-note warn">{d.error}</div> : null}
    </Panel>
  )
}

function PortfolioView({ id, back, w, h }: { id: string; back: () => void; w: number; h: number }) {
  const [p, setP] = useState<Portfolio | null>(null)
  const [err, setErr] = useState('')
  const [q, setQ] = useState('')
  useEffect(() => {
    // another portfolio picked before this one arrived: its answer (or error) dropped
    let live = true
    setP(null); setErr('')
    fundsPortfolio(id).then((v) => { if (live) setP(v) }).catch((e) => { if (live) setErr(errText(e)) })
    return () => { live = false }
  }, [id])
  const held = useMemo(() => (p?.holdings ?? []).filter((x) => x.activity !== 'sold'), [p])
  const top = held.slice(0, 10)
  const rest = held.slice(10).reduce((s, x) => s + x.value, 0)
  const pc = pal()
  const { sorted, th } = useSorted((p?.holdings ?? []).filter((x) => !q || (x.ticker + x.issuer).toUpperCase().includes(q.toUpperCase())), { key: 'value', desc: true })
  return (
    <Panel className="wq" title={p ? `${p.person} · ${p.firm}` : tw('Portfolio')}
      right={<div className="wq-row"><input className="wq-input" style={{ width: 80 }} placeholder={tw('Filter')} value={q} onChange={(e) => setQ(e.target.value)} /><button className="wq-btn" onClick={back}>‹ {tw('BACK')}</button></div>}>
      {!p ? <Msg>{err || tw('Loading…')}</Msg> : (
        <div className="wq-scroll">
          <div className="wq-row" style={{ alignItems: 'flex-start', gap: 18 }}>
            <Donut size={Math.min(150, Math.max(100, h / 4))} center={<>{money(p.value, 1)}<span className="wq-dim">{p.quarter}</span></>}
              parts={[...top.map((x) => ({ label: `${x.ticker || x.issuer.slice(0, 14)}${x.putCall ? ' ' + x.putCall.toUpperCase() : ''}`, value: x.value })), ...(rest > 0 ? [{ label: tw('Others'), value: rest, color: pc.textFaint }] : [])]} />
            {p.history.length > 1 && w > 560 ? (
              <div className="wq-grow"><div className="wq-sub">{tw('Reported value by quarter')}</div>
                <BarChart labels={p.history.map((x) => x[0])} groups={[{ label: tw('Value'), values: p.history.map((x) => x[1]) }]} height={Math.min(160, Math.max(100, h / 4))} fmt={(v) => money(v, 0)} /></div>
            ) : null}
          </div>
          <div className="wq-note">{tw('Filed %1 · compared with %2', p.filed, p.previousQuarter || '—')}</div>
          <table className="wq-table">
            <thead><tr>{th('ticker', tw('Stock'), true)}{w > 520 ? th('issuer', tw('Issuer'), true) : null}{th('weight', tw('Weight'))}{th('value', tw('Value'))}{th('shares', tw('Shares'))}{th('activity', tw('Move'), true)}</tr></thead>
            <tbody>{sorted.map((x) => (
              <tr key={x.cusip + x.putCall}><td className="l"><b className="wq-sym">{x.ticker || '—'}</b>{x.putCall ? <span className="wq-dim"> {x.putCall.toUpperCase()}</span> : null}</td>
                {w > 520 ? <td className="l name">{x.issuer}</td> : null}<td>{x.activity === 'sold' ? '—' : `${fixed(x.weight, 2)}%`}</td><td>{x.activity === 'sold' ? '—' : money(x.value)}</td>
                <td>{compactNum(x.activity === 'sold' ? x.prevShares : x.shares)}</td><td className="l"><Activity a={x.activity} pct={x.changePct} /></td></tr>
            ))}</tbody>
          </table>
          {p.error ? <div className="wq-note warn">{p.error}</div> : null}
        </div>
      )}
    </Panel>
  )
}

// ================================================================================================ Congress
const CONGRESS_INFO = 'Stock trades that members of the House of Representatives (and their spouses or children) reported under the STOCK Act, read from the Clerk of the House\'s periodic transaction reports of the last 13 months. Amounts are reported as ranges ($1,001–$15,000…): totals use each range\'s middle.\n'
  + 'Reports filed on paper are scanned images Deepwater cannot read: they are listed with a link. The Senate\'s reports sit behind a consent page programs cannot pass: not included.\n'
  + 'By law (5 U.S.C. § 13107) these reports may not be used for any commercial purpose.'
const mid = (t: CongressTrade) => (t.high > t.low ? (t.low + t.high) / 2 : t.low)
const quarterOf = (d: string) => (d.length >= 7 ? `${d.slice(0, 4)} Q${Math.floor((+d.slice(5, 7) - 1) / 3) + 1}` : '')
const OWNER: Record<string, string> = { SP: 'Spouse', JT: 'Joint', DC: 'Child' }
export function CongressWidget({ w }: WidgetProps) {
  const [view, setView] = useWidgetSetting('view', 0)
  const [q, setQ] = useState('')
  const o = useRpc<CongressOverview>('congress.overview', {}, [])
  useInterval(() => { if (o.data?.running) o.reload() }, 5000)
  const d = o.data
  const stocks = useMemo(() => (d?.trades ?? []).filter((t) => t.ticker && (t.assetType === 'ST' || t.assetType === 'OP' || t.assetType === '')), [d])
  const quarters = useMemo(() => [...new Set(stocks.map((t) => quarterOf(t.date)).filter(Boolean))].sort().reverse(), [stocks])
  const [qi, setQi] = useState(0)
  const quarter = quarters[Math.min(qi, quarters.length - 1)] ?? ''
  const tally = (buy: boolean) => {
    const m = new Map<string, { ticker: string; asset: string; n: number; members: Set<string>; amount: number }>()
    for (const t of stocks) {
      if (quarterOf(t.date) !== quarter) continue
      if (buy ? t.kind !== 'P' : !t.kind.startsWith('S')) continue
      const x = m.get(t.ticker) ?? { ticker: t.ticker, asset: t.asset, n: 0, members: new Set<string>(), amount: 0 }
      x.n++; x.members.add(t.member); x.amount += mid(t); m.set(t.ticker, x)
    }
    return [...m.values()].sort((a, b) => b.amount - a.amount).slice(0, 20)
  }
  const members = useMemo(() => {
    const m = new Map<string, { member: string; state: string; n: number; buys: number; sells: number; amount: number; last: string }>()
    for (const t of d?.trades ?? []) {
      const x = m.get(t.member) ?? { member: t.member, state: t.state, n: 0, buys: 0, sells: 0, amount: 0, last: '' }
      x.n++; if (t.kind === 'P') x.buys++; if (t.kind.startsWith('S')) x.sells++; x.amount += mid(t); if (t.date > x.last) x.last = t.date
      m.set(t.member, x)
    }
    return [...m.values()].sort((a, b) => b.amount - a.amount)
  }, [d])
  const f = (t: CongressTrade) => !q || `${t.ticker} ${t.member} ${t.asset}`.toUpperCase().includes(q.toUpperCase())
  return (
    <Panel className="wq" title={tw('Congress trades')} info={tw(CONGRESS_INFO)}
      right={<input className="wq-input" style={{ width: 90 }} placeholder={tw('Filter')} value={q} onChange={(e) => setQ(e.target.value)} />}>
      <PillBar variant="underline" px={10} items={[tw('RECENT'), tw('TOP BOUGHT'), tw('TOP SOLD'), tw('MEMBERS'), tw('PAPER')]} current={view} onChange={setView} />
      {d ? <Progress done={d.done} total={d.total} running={d.running} what={tw('House reports')} /> : null}
      {!d ? <Msg>{o.error || tw('Loading…')}</Msg> : d.status === 'disabled' ? <Msg>{tw('The House Clerk\'s reports are switched off in Sources.')}</Msg> : !d.trades.length ? <Msg>{d.error || tw('Reading the reports…')}</Msg> : (
        <div className="wq-scroll">
          {view === 0 ? (
            <table className="wq-table">
              <thead><tr><th className="l">{tw('Traded')}</th><th className="l">{tw('Member')}</th><th className="l">{tw('Asset')}</th><th className="l">{tw('Type')}</th><th>{tw('Amount')}</th>{w > 900 ? <th>{tw('Filed')}</th> : null}</tr></thead>
              <tbody>{d.trades.filter(f).slice(0, 400).map((t, i) => (
                <tr key={i} className="click" onClick={() => openWebLink(t.url)}>
                  <td className="l wq-dim">{t.date}</td>
                  <td className="l name" style={{ maxWidth: 150, color: 'var(--text)' }}>{t.member} <span className="wq-dim">{t.state}{t.owner ? ` · ${tw(OWNER[t.owner] ?? t.owner)}` : ''}</span></td>
                  <td className="l name" style={{ maxWidth: Math.max(120, w - 560) }}>{t.ticker ? <b className="wq-sym">{t.ticker} </b> : null}{t.asset.replace(/\s*\([A-Z0-9.\-]+\)\s*$/, '')}</td>
                  <td className={`l ${t.kind === 'P' ? 'wq-up' : t.kind.startsWith('S') ? 'wq-down' : 'wq-dim'}`}>{t.kind === 'P' ? tw('Purchase') : t.kind === 'S' ? tw('Sale') : t.kind === 'S (partial)' ? tw('Partial sale') : tw('Exchange')}</td>
                  <td>{t.high > t.low ? `${money(t.low, 0)}–${money(t.high, 0)}` : money(t.low, 0)}</td>{w > 900 ? <td className="wq-dim">{t.filed}</td> : null}
                </tr>
              ))}</tbody>
            </table>
          ) : view <= 2 ? (
            <>
              <PillBar variant="boxed" px={10} items={quarters.slice(0, 5)} current={Math.min(qi, 4)} onChange={setQi} />
              <table className="wq-table" style={{ marginTop: 6 }}>
                <thead><tr><th className="l">{tw('Stock')}</th>{w > 480 ? <th className="l">{tw('Asset')}</th> : null}<th>{tw('Trades')}</th><th>{tw('Members')}</th><th>{tw('Amount (mid)')}</th></tr></thead>
                <tbody>{tally(view === 1).filter((x) => !q || (x.ticker + x.asset).toUpperCase().includes(q.toUpperCase())).map((x) => (
                  <tr key={x.ticker} title={[...x.members].join(', ')}><td className="l wq-sym">{x.ticker}</td>{w > 480 ? <td className="l name">{x.asset}</td> : null}<td>{x.n}</td><td>{x.members.size}</td><td className={view === 1 ? 'wq-up' : 'wq-down'}>{money(x.amount, 1)}</td></tr>
                ))}</tbody>
              </table>
            </>
          ) : view === 3 ? (
            <table className="wq-table">
              <thead><tr><th className="l">{tw('Member')}</th><th>{tw('Trades')}</th><th>{tw('Purchases')}</th><th>{tw('Sales')}</th><th>{tw('Amount (mid)')}</th><th>{tw('Last')}</th></tr></thead>
              <tbody>{members.filter((m) => !q || m.member.toUpperCase().includes(q.toUpperCase())).map((m) => (
                <tr key={m.member} className="click" onClick={() => { setQ(m.member); setView(0) }}><td className="l"><b>{m.member}</b> <span className="wq-dim">{m.state}</span></td><td>{m.n}</td>
                  <td className="wq-up">{m.buys}</td><td className="wq-down">{m.sells}</td><td>{money(m.amount, 1)}</td><td className="wq-dim">{m.last}</td></tr>
              ))}</tbody>
            </table>
          ) : (
            <table className="wq-table">
              <thead><tr><th className="l">{tw('Filed')}</th><th className="l">{tw('Member')}</th><th className="l">{tw('Report')}</th></tr></thead>
              <tbody>{d.paper.filter((x) => !q || x[0].toUpperCase().includes(q.toUpperCase())).map((x, i) => (
                <tr key={i} className="click" onClick={() => openWebLink(x[3])}><td className="l wq-dim">{x[2]}</td><td className="l"><b>{x[0]}</b> <span className="wq-dim">{x[1]}</span></td><td className="l wq-link">PDF ↗</td></tr>
              ))}</tbody>
            </table>
          )}
        </div>
      )}
      {d ? <div className="wq-note">{tw('%1 trades from %2 reports (%3 on paper)', d.trades.length, d.reports, d.paper.length)}{d.error ? ` · ${d.error}` : ''}</div> : null}
    </Panel>
  )
}
