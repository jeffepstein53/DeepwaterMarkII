// Valuation bias widget (category "bias", registered in ./index.ts): how cheap or dear each currency (BIS real effective
// exchange rate against its 10-year average), the S&P 500 (100 / CAPE − the real 10-year yield) and the US yields (real
// yields) are against their own last 10 years, read against the price. A slow, long-horizon bias from monthly data.
// Rules in crates/dw-economy/src/valuation.rs (RPC bias.valuation, event bias.valuation, settings key
// bias.valuation.params); the ⓘ and the tooltips say them. Texts: context "bias".
import { useEffect, useMemo, useRef, useState } from 'react'
import { call } from '../../core/ipc'
import { usePageActive, useInterval, useShownEvent } from '../../core/page'
import { useThemeRevision } from '../../core/theme'
import { date } from '../../core/format'
import { Panel, PillBar, Tip } from '../../kit'
import type { WidgetProps } from '../registry'
import { useWidgetSetting } from '../common/util'
import { useLinkedRow } from '../links'
import { tb, fin, signed, day, signCls, errText, ScoreBar, TRow } from './BiasWidgets'
import './bias.css'

// ------------------------------------------------------------------------------------------------ types (valuation.rs)
export interface ValuationParams {
  zMonths: number; zMinMonths: number; zBound: number; meanMonths: number
  reerLagDays: number; shillerLagMonths: number; treasuryLagDays: number
}
interface ValDetail {
  baseGap: number | null; baseReer: number | null; quoteGap: number | null; quoteReer: number | null
  cape: number | null; earningsYield: number | null; realYield: number | null
}
export interface ValRead {
  month: string; knownFrom: string; measure: number; z: number; zMonths: number; zFirst: string; zMean: number; zSd: number
  score: number; label: string; monthAgo: number | null; detail: ValDetail
}
type Kind = 'PAIR' | 'CCY' | 'ERP' | 'REAL' | ''
export interface ValRow {
  symbol: string; name: string; category: string; group: string; kind: Kind; legs: string[]; read: ValRead | null; error: string
}
export interface Valuation { params: ValuationParams | null; rows: ValRow[]; pending: number; updated: string | null }

export const biasValuation = (force = false) => call<Valuation>('bias.valuation', { force })

// ------------------------------------------------------------------------------------------------ texts
const VAL_INFO = 'A SLOW, LONG-HORIZON bias: how cheap or dear each instrument is against its own last 10 years, from monthly data. It speaks for several quarters to several years, changes little from one month to the next, and says nothing about the coming days.\n'
  + 'CURRENCIES: GAP = the real effective exchange rate (BIS, broad basket, monthly) against its average over the last 120 months, in %. A pair reads the base\'s gap minus the quote\'s; CNH reads China\'s; DXY reads the dollar\'s. A high gap = dear.\n'
  + 'S&P 500: ERP = 100 / CAPE (Shiller\'s cyclically adjusted P/E) − the real 10-year yield (US Treasury, TIPS, the month\'s average), in points. A high ERP = equities cheap against bonds.\n'
  + 'US YIELDS: the real yield of the same maturity (US Treasury, the month\'s average). A high real yield = bonds cheap. The bias is in the long-bond sense: + favours holding the bond, that is a fall of the yield shown. The 13-week yield is not applicable.\n'
  + 'Z = the measure against its own last 120 months (at least 60). SCORE = 100 × Z / bound (2), capped at ±100, against the price: a dear currency gives a negative bias, a cheap one a positive bias; a high ERP or real yield a positive one. BULLISH ≥ 15, BEARISH ≤ −15.\n'
  + 'No month is used before it was public: a REER from the 25th of the next month, Shiller\'s month from the 1st of the month after next, a Treasury month the day after it ends. The sources are read as they stand today (revisions included).\n'
  + 'Windows, bound and publication delays are in the settings (bias.valuation.params).'
const TAG_TIP = 'Long horizon: several quarters to several years. Monthly data: the bias changes slowly.'
const VAL_CATS: { label: string; cats: string[] }[] = [{ label: 'ALL', cats: [] }, { label: 'FX', cats: ['Forex'] }, { label: 'EQUITIES', cats: ['Indices'] }, { label: 'BONDS', cats: ['Bonds'] }]
const SHOWN = ['Forex', 'Indices', 'Bonds']
const NOT_AVAILABLE = 'Not available', NOT_APPLICABLE = 'Not applicable'

const month = (iso: string | null | undefined) => (iso ? date(Date.parse(iso + 'T12:00:00Z'), { month: 'short', year: 'numeric' }) : '—')
const tenor = (symbol: string) => symbol.replace(/^US/, '').replace(/Y$/, '')

/** The measure with its unit: GAP %, ERP points, real yield %. */
function measure(r: ValRow): string {
  const x = r.read
  if (!x) return ''
  if (r.kind === 'ERP') return tb('%1 pts', signed(x.measure, 2))
  if (r.kind === 'REAL') return `${x.measure.toFixed(2)}%`
  return `${signed(x.measure, 1)}%`
}
function kindLine(r: ValRow): string {
  if (r.kind === 'PAIR') return tb('REER gap of %1 − gap of %2', r.legs[0] ?? '', r.legs[1] ?? '')
  if (r.kind === 'CCY') return tb('REER gap of %1', r.legs[0] ?? 'USD')
  if (r.kind === 'ERP') return tb('100 / CAPE − real 10-year yield')
  return tb('real %1-year yield', tenor(r.symbol))
}
function valTip(r: ValRow, p: ValuationParams | null | undefined): string {
  if (!r.read) return r.error ? tb('%1: %2', r.symbol, tb(r.error)) : tb('%1: reading its sources…', r.symbol)
  const x = r.read, d = x.detail, mean = p?.meanMonths ?? 120, bound = p?.zBound ?? 2
  const gap = (ccy: string, g: number | null, reer: number | null) =>
    tb('%1: REER %2, %3% from its %4-month average', ccy, fin(reer) ? reer.toFixed(1) : '—', signed(g, 1), mean)
  const lines = [tb('%1 · %2 · %3', r.symbol, r.name, kindLine(r)), tb('Month of %1, public from %2', month(x.month), day(x.knownFrom))]
  if (r.kind === 'PAIR') {
    lines.push(gap(r.legs[0] ?? '', d.baseGap, d.baseReer), gap(r.legs[1] ?? '', d.quoteGap, d.quoteReer),
      tb('Gap %1 − %2 = %3 points', signed(d.baseGap, 1), signed(d.quoteGap, 1), signed(x.measure, 1)))
  } else if (r.kind === 'CCY') {
    lines.push(gap(r.legs[0] ?? 'USD', d.baseGap, d.baseReer))
  } else if (r.kind === 'ERP') {
    lines.push(tb('CAPE %1 → earnings yield 100 / CAPE = %2%', fin(d.cape) ? d.cape.toFixed(1) : '—', fin(d.earningsYield) ? d.earningsYield.toFixed(2) : '—'),
      tb('Real 10-year yield (US Treasury, month average): %1%', fin(d.realYield) ? d.realYield.toFixed(2) : '—'),
      tb('ERP = %1 − %2 = %3 points', fin(d.earningsYield) ? d.earningsYield.toFixed(2) : '—', fin(d.realYield) ? d.realYield.toFixed(2) : '—', signed(x.measure, 2)))
  } else {
    lines.push(tb('Real %1-year yield (US Treasury, month average): %2%', tenor(r.symbol), x.measure.toFixed(2)))
  }
  lines.push(tb('Z %1 over %2 months from %3 (mean %4, standard deviation %5)', signed(x.z, 2), x.zMonths, month(x.zFirst), signed(x.zMean, 2), x.zSd.toFixed(2)))
  const sense = r.kind === 'PAIR' || r.kind === 'CCY' ? tb('dear → negative, cheap → positive')
    : r.kind === 'ERP' ? tb('a high ERP is cheap → positive') : tb('a high real yield is cheap → positive, for holding the bond (a fall of the yield)')
  lines.push(tb('Score %1 (Z / %2, capped): %3 · a month ago %4', signed(x.score), bound, sense, x.monthAgo != null ? signed(x.monthAgo) : '—'))
  return lines.join('\n')
}

// ------------------------------------------------------------------------------------------------ the widget
export function ValuationWidget({ w }: WidgetProps) {
  useThemeRevision()
  const active = usePageActive()
  const [data, setData] = useState<Valuation | null>(null)
  const [err, setErr] = useState('')
  const [cat, setCat] = useWidgetSetting<number>('category', 0)
  const [sel, send] = useLinkedRow('instrument')
  const timer = useRef(0)
  const load = (force = false) => biasValuation(force).then((d) => { setData(d); setErr('') }).catch((e) => setErr(errText(e)))
  useEffect(() => { if (active) load() }, [active])
  // the sources arrive one by one: read again at most every half second
  useShownEvent('bias.valuation', () => { if (!timer.current) timer.current = window.setTimeout(() => { timer.current = 0; load() }, 500) })
  useEffect(() => () => clearTimeout(timer.current), [])
  useInterval(() => load(), 30 * 60 * 1000)
  const c = VAL_CATS[cat] ?? VAL_CATS[0]
  const out = (r: ValRow) => r.error === NOT_AVAILABLE || r.error === NOT_APPLICABLE
  // the instruments read first (by score), those out of scope after; commodities, crypto and stocks not listed
  const rows = useMemo(() => (data?.rows ?? []).filter((r) => SHOWN.includes(r.category) && (!c.cats.length || c.cats.includes(r.category)))
    .sort((a, b) => Number(out(a)) - Number(out(b)) || (b.read?.score ?? -999) - (a.read?.score ?? -999)), [data, cat])
  const p = data?.params
  const showMeasure = w >= 400, showZ = w >= 330, showAsOf = w >= 480
  const covered = (data?.rows ?? []).filter((r) => r.kind !== '')
  const read = covered.filter((r) => r.read).length
  const latest = covered.map((r) => r.read?.month ?? '').reduce((a, b) => (b > a ? b : a), '')
  const tag = <Tip text={tb(TAG_TIP)}><span className="bz-chip flat" style={{ whiteSpace: 'nowrap' }}>{tb('LONG HORIZON · MONTHLY')}</span></Tip>
  const pills = <PillBar variant="boxed" items={VAL_CATS.map((x) => tb(x.label))} current={cat} onChange={setCat} />
  const wide = w >= 560
  return (
    <Panel className="bz" title={tb('Valuation')} info={tb(VAL_INFO)}
      right={wide ? <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>{tag}{pills}</span> : tag}>
      {wide ? null : <div className="bz-pills">{pills}</div>}
      {!data ? <div className="bz-err">{err || tb('Reading the BIS, the US Treasury and Shiller…')}</div> : (<>
        <div className="bz-scroll">
          <table className="bz-table">
            <thead><tr>
              <th>{tb('INSTRUMENT')}</th>
              {showMeasure ? <th>{tb('MEASURE')}</th> : null}
              {showZ ? <th>{tb('Z')}</th> : null}
              <th style={{ textAlign: 'center' }}>{tb('VALUATION BIAS')}</th>
              {showAsOf ? <th>{tb('AS OF')}</th> : null}
            </tr></thead>
            <tbody>{rows.map((r) => {
              const x = r.read, na = out(r)
              return (
                <TRow key={r.symbol} tip={valTip(r, p)} className={(send ? 'click' : '') + (sel === r.symbol ? ' sel' : '')}
                  onClick={send ? () => send(r.symbol) : undefined}>
                  <td><span className={`bz-sym${na ? ' bz-dim' : ''}`}>{r.symbol}</span></td>
                  {showMeasure ? <td className={x && r.kind !== 'REAL' ? signCls(x.measure * 10) : 'bz-dim'}>{x ? measure(r) : na ? '' : r.error ? '·' : '…'}</td> : null}
                  {showZ ? <td className={x ? signCls(x.z * 50) : 'bz-dim'}>{x ? signed(x.z, 2) : ''}</td> : null}
                  <td className="bar">{x ? <ScoreBar v={x.score} />
                    : <span className="bz-dim">{r.error === NOT_AVAILABLE ? tb('not available') : r.error === NOT_APPLICABLE ? tb('not applicable') : r.error ? tb('no data') : '…'}</span>}</td>
                  {showAsOf ? <td className="bz-dim">{x ? month(x.month) : ''}</td> : null}
                </TRow>
              )
            })}</tbody>
          </table>
        </div>
        <div className="bz-note">{data.pending > 0
          ? tb('Reading the sources: %1 of %2…', 3 - data.pending, 3)
          : tb('%1 of %2 instruments read · latest month %3 · Z over %4 months (at least %5) · REER average %6 months · bound ±%7',
            read, covered.length, month(latest || null), p?.zMonths ?? '—', p?.zMinMonths ?? '—', p?.meanMonths ?? '—', p?.zBound ?? '—')}</div>
      </>)}
    </Panel>
  )
}
