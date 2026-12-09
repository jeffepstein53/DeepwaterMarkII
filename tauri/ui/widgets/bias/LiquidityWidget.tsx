// Liquidity bias widget (category "bias"): global liquidity from financial conditions, the high-yield spread and the
// Fed, ECB and BoJ balance sheets, then what it favours per instrument. Rules in crates/dw-positioning/src/liquidity.rs;
// the ⓘ and the tooltips say them. Texts: context "bias".
import { useEffect, useMemo, useRef, useState } from 'react'
import { call } from '../../core/ipc'
import { usePageActive, useInterval, useShownEvent } from '../../core/page'
import { useThemeRevision } from '../../core/theme'
import { Panel, PillBar } from '../../kit'
import type { WidgetProps } from '../registry'
import { useWidgetSetting } from '../common/util'
import { useLinkedRow } from '../links'
import { shellHooks } from '../../shell/hooks'
import { tb, fin, signed, day, signCls, errText, ScoreBar, Chip, TRow, TREND_CATS } from './BiasWidgets'
import './bias.css'

// ------------------------------------------------------------------------------------------------ types
export interface LiquidityParams {
  windowWeeks: number; minWeeks: number; zBound: number; changeWeeks: number
  /** 'usd' | 'constant' */
  balanceFx: string
  sensitivity: { categories: Record<string, number>; symbols: Record<string, number>; currencies: Record<string, number> }
}
export interface LiquidityBank {
  /** 'Fed' | 'ECB' | 'BoJ' */
  bank: string; included: boolean; error: string
  native: number | null; usdBn: number | null; asOf: string | null; publicFrom: string | null
}
export interface LiquidityComponent {
  /** 'nfci' | 'hy' | 'balance' | 'basis' */
  id: string; orientation: number
  value: number | null; asOf: string | null; publicFrom: string | null
  z: number | null; oriented: number | null; oriented4w: number | null
  weeks: number; mean: number | null; sd: number | null
  /** 'OK' | 'PARTIAL' | 'UNAVAILABLE' */
  status: string; error: string
  changeUsd: number | null; changeConstant: number | null; sumUsdBn: number | null
  banks: LiquidityBank[]; eurusd: number | null; usdjpy: number | null; fxAsOf: string | null
}
export interface LiquidityGlobal {
  at: string | null; l: number | null; score: number | null
  /** 'ABUNDANT' | 'TIGHT' | 'NEUTRAL' */
  label: string; score4w: number | null; used: string[]; missing: string[]
}
export interface LiquiditySens {
  value: number
  /** 'symbol' | 'dxy' | 'pair' | 'category' */
  rule: string; base: number | null; quote: number | null
}
export interface LiquidityRow {
  symbol: string; name: string; category: string
  sensitivity: LiquiditySens | null
  read: { score: number; label: string; score4w: number | null } | null
  error: string
}
export interface Liquidity {
  params: LiquidityParams | null; components: LiquidityComponent[]; global: LiquidityGlobal | null
  rows: LiquidityRow[]; pending: number; sources: number; updated: string | null; error: string
}
export const biasLiquidity = (force = false) => call<Liquidity>('bias.liquidity', { force })

// ------------------------------------------------------------------------------------------------ texts
const LIQ_INFO = 'How abundant global liquidity is, and what that favours, from data public at each date only.\n'
  + 'FINANCIAL CONDITIONS: mean of the Chicago Fed NFCI\'s credit and leverage sub-indexes (FRED), weekly, counted from the Wednesday 13:30 UTC after its week; higher = tighter. Its risk sub-index is left out (it overlaps the risk regime\'s VIX). FRED revises the whole history every week: the revised history is used as it is.\n'
  + 'HIGH-YIELD SPREAD: ICE BofA US high-yield option-adjusted spread (FRED), a day counted from the next day 17:00 UTC; higher = tighter. FRED serves about 3 years of it: Deepwater keeps what it reads so the history grows. It partly overlaps the risk regime\'s credit component.\n'
  + 'BALANCE SHEETS: change over 13 weeks of Fed + ECB + BoJ total assets in dollars (Fed from FRED, counted from the Friday; ECB weekly, from the Wednesday after its Friday; BoJ monthly, 5 days after the month\'s end; ECB reference rates, from the next day). Also shown at constant exchange rates: most of the dollar change is the exchange rates\'. Higher = more abundant. A bank that cannot be read is left out of the sum (PARTIAL).\n'
  + 'CROSS-CURRENCY BASIS: no free source, not available.\n'
  + 'Each component: Z against its weekly values (the read\'s time and every 7 days before it) over the last 3 years (156 weeks, at least 78), shown oriented (+ = abundant liquidity). L = mean of the available ones; a missing one is left out and named; no read with fewer than 2 (minComponents). SCORE = 100 × L / 1.5, capped at ±100: ABUNDANT ≥ 15, TIGHT ≤ −15.\n'
  + 'Per instrument: score = global score × sensitivity, capped at ±100 (BULLISH ≥ 15, BEARISH ≤ −15): indices, stocks and crypto +1, VIX −1, commodities +0.5 (gold +0.3, silver +0.5), a pair = its base currency\'s − its quote\'s (USD −1, JPY and CHF −0.5, EUR 0, GBP +0.25, AUD, NZD, MXN, ZAR, BRL +0.75, CAD, NOK, SEK +0.5), DXY the USD\'s; US yields not applicable.\n'
  + 'Windows, bound, change, exchange rates and sensitivities are in the settings (bias.liquidity.params).'
const NEEDS_KEY = 'Needs a FRED key (Sources).'
const NOT_APPLICABLE = 'Not applicable'
const COMP_NAME: Record<string, string> = {
  nfci: 'Financial conditions', hy: 'High-yield spread', balance: 'Central bank balance sheets', basis: 'Cross-currency basis',
}
const compName = (id: string) => tb(COMP_NAME[id] ?? id)

function compValue(c: LiquidityComponent): string {
  if (!fin(c.value)) return '—'
  if (c.id === 'hy') return `${c.value.toFixed(2)}%`
  if (c.id === 'balance') return `${signed(c.value, 1)}%`
  return signed(c.value, 2)
}
const pct = (v: number | null) => (fin(v) ? `${signed(v, 1)}%` : '—')
const bn = (v: number | null) => (fin(v) ? `$${Math.round(v).toLocaleString('en-US')} bn` : '—')

function compTip(c: LiquidityComponent, p: LiquidityParams | null | undefined): string {
  const lines: string[] = []
  if (c.id === 'nfci') lines.push(tb('Chicago Fed NFCI, mean of its credit and leverage sub-indexes (FRED NFCICREDIT, NFCILEVERAGE). Higher = tighter.'))
  if (c.id === 'hy') lines.push(tb('ICE BofA US high-yield option-adjusted spread (FRED BAMLH0A0HYM2), %. Higher = tighter.'))
  if (c.id === 'balance') lines.push(tb('Fed + ECB + BoJ total assets in dollars, change over %1 weeks. Higher = more abundant.', p?.changeWeeks ?? 13))
  if (c.id === 'basis') return [compName(c.id), tb('EUR/USD and USD/JPY 3-month cross-currency basis: no free source, left out.')].join('\n')
  if (c.id === 'balance') {
    for (const b of c.banks) {
      lines.push(b.included && fin(b.usdBn)
        ? tb('%1: %2 (%3, public from %4)', b.bank, bn(b.usdBn), day(b.asOf), day(b.publicFrom))
        : tb('%1: left out, %2', b.bank, tb(b.error || 'No recent value.')))
    }
    if (fin(c.eurusd)) lines.push(tb('EUR/USD %1 · USD/JPY %2 (%3)', c.eurusd.toFixed(4), fin(c.usdjpy) ? c.usdjpy.toFixed(2) : '—', day(c.fxAsOf)))
    lines.push(tb('In dollars %1 · at constant rates %2 · the score uses %3', pct(c.changeUsd), pct(c.changeConstant), p?.balanceFx === 'constant' ? tb('constant rates') : tb('dollars')))
    if (fin(c.sumUsdBn)) lines.push(tb('Sum now %1', bn(c.sumUsdBn)))
  } else if (c.asOf) {
    lines.push(tb('Value %1 of %2, public from %3', compValue(c), day(c.asOf), day(c.publicFrom)))
  }
  if (c.z != null) {
    lines.push(tb('Z %1 over %2 weeks (mean %3, sd %4) → oriented %5 · 4 weeks ago %6', signed(c.z, 2), c.weeks,
      fin(c.mean) ? c.mean.toFixed(2) : '—', fin(c.sd) ? c.sd.toFixed(2) : '—', signed(c.oriented, 2), signed(c.oriented4w, 2)))
  }
  if (c.error) lines.push(tb(c.error))
  return [compName(c.id), ...lines].join('\n')
}

function sensLine(r: LiquidityRow): string {
  const s = r.sensitivity
  if (!s) return ''
  if (s.rule === 'symbol') return tb('Sensitivity %1 (its own entry)', signed(s.value, 2))
  if (s.rule === 'dxy') return tb('Sensitivity %1 (the USD\'s)', signed(s.value, 2))
  if (s.rule === 'pair') {
    const [b, q] = r.name.split('/')
    return tb('Sensitivity %1 = %2 %3 − %4 %5', signed(s.value, 2), b, signed(s.base, 2), q, signed(s.quote, 2))
  }
  return tb('Sensitivity %1 (%2)', signed(s.value, 2), tb(r.category))
}
function rowTip(r: LiquidityRow, g: LiquidityGlobal | null): string {
  if (r.error === NOT_APPLICABLE) return tb('%1: not applicable, its category\'s sensitivity is 0 (bias.liquidity.params)', r.symbol)
  if (!r.read) return r.error ? tb('%1: %2', r.symbol, tb(r.error)) : tb('%1: reading the sources…', r.symbol)
  return [
    tb('%1 · %2', r.symbol, r.name),
    sensLine(r),
    tb('Score %1 = global %2 × %3, capped at ±100: %4', signed(r.read.score), signed(g?.score), signed(r.sensitivity?.value, 2), tb(r.read.label)),
    tb('4 weeks ago %1', signed(r.read.score4w)),
  ].join('\n')
}
function GlobalChip({ label }: { label: string }) {
  if (!label) return <span className="bz-dim">—</span>
  return <span className={`bz-chip ${label === 'ABUNDANT' ? 'up' : label === 'TIGHT' ? 'down' : 'flat'}`}>{tb(label)}</span>
}
function StatusChip({ s }: { s: string }) {
  return <span className={`bz-chip ${s === 'OK' ? 'up' : s === 'PARTIAL' ? 'flat' : 'down'}`} style={s === 'OK' ? { opacity: 0.8 } : undefined}>{tb(s)}</span>
}

// ------------------------------------------------------------------------------------------------ the widget
export function LiquidityWidget({ w }: WidgetProps) {
  useThemeRevision()
  const active = usePageActive()
  const [data, setData] = useState<Liquidity | null>(null)
  const [err, setErr] = useState('')
  const [cat, setCat] = useWidgetSetting<number>('category', 0)
  const [sel, send] = useLinkedRow('instrument')
  const timer = useRef(0)
  const load = (force = false) => biasLiquidity(force).then((d) => { setData(d); setErr('') }).catch((e) => setErr(errText(e)))
  useEffect(() => { if (active) load() }, [active])
  useShownEvent('bias.liquidity', () => { if (!timer.current) timer.current = window.setTimeout(() => { timer.current = 0; load() }, 500) })
  // a FRED key entered in Sources: read again at once
  useShownEvent('sources', () => load(true))
  useEffect(() => () => clearTimeout(timer.current), [])
  useInterval(() => load(), 15 * 60 * 1000)
  const c = TREND_CATS[cat] ?? TREND_CATS[0]
  const rows = useMemo(() => (data?.rows ?? []).filter((r) => !c.cats.length || c.cats.includes(r.category))
    .sort((a, b) => Number(a.error === NOT_APPLICABLE) - Number(b.error === NOT_APPLICABLE) || (b.read?.score ?? -999) - (a.read?.score ?? -999)), [data, cat])
  const p = data?.params, g = data?.global ?? null
  const comps = data?.components ?? []
  const noKey = comps.some((x) => x.error === NEEDS_KEY || x.banks.some((b) => b.error === NEEDS_KEY))
  const showSens = w >= 400, show4w = w >= 480, showAsOf = w >= 440, showStatus = w >= 360
  const pills = <PillBar variant="boxed" items={TREND_CATS.map((x) => tb(x.label))} current={cat} onChange={setCat} />
  const wide = w >= 600
  const missing = (g?.missing ?? []).filter((id) => id !== 'basis')
  return (
    <Panel className="bz" title={tb('Liquidity')} info={tb(LIQ_INFO)} right={wide ? pills : undefined}>
      {wide ? null : <div className="bz-pills">{pills}</div>}
      {!data ? <div className="bz-err">{err || tb('Reading the sources…')}</div> : (<>
        <div className="bz-regime" style={{ alignItems: 'center' }}>
          <span className="big" style={{ color: !fin(g?.score) || Math.abs(g!.score) < 15 ? 'var(--text)' : g!.score > 0 ? 'var(--up)' : 'var(--down)' }}>{fin(g?.score) ? signed(g!.score) : '—'}</span>
          <div className="meta">
            <span><GlobalChip label={g?.label ?? ''} /></span>
            <span>{tb('4W %1 · L %2 · %3 of 4 components', signed(g?.score4w), signed(g?.l, 2), g?.used.length ?? 0)}</span>
          </div>
          <div style={{ flex: 1, minWidth: 120 }}><ScoreBar v={g?.score} /></div>
        </div>
        {data.error && data.pending === 0 ? <div className="bz-note warn">{tb(data.error)}</div> : null}
        {comps.length ? (
          <table className="bz-table" style={{ flex: 'none' }}>
            <thead><tr>
              <th>{tb('COMPONENT')}</th><th>{tb('VALUE')}</th><th>{tb('Z')}</th>
              {showStatus ? <th>{tb('STATUS')}</th> : null}{showAsOf ? <th>{tb('AS OF')}</th> : null}
            </tr></thead>
            <tbody>{comps.map((x) => (
              <TRow key={x.id} tip={compTip(x, p)}>
                <td className={x.status === 'UNAVAILABLE' ? 'bz-dim' : undefined}>{compName(x.id)}</td>
                <td className="bz-dim">{compValue(x)}</td>
                <td className={x.oriented != null ? signCls(x.oriented * 50) : 'bz-dim'}>{x.oriented != null ? signed(x.oriented, 2) : '—'}</td>
                {showStatus ? <td><StatusChip s={x.status} /></td> : null}
                {showAsOf ? <td className="bz-dim">{x.asOf ? day(x.asOf) : '—'}</td> : null}
              </TRow>
            ))}</tbody>
          </table>
        ) : null}
        {noKey ? <div className="bz-note warn">{tb(NEEDS_KEY)}{' '}{g?.score == null ? tb('One component alone says too little: no score until it is set.') : tb('The score is computed on the other components.')}{' '}
          <button className="bz-link" onClick={() => shellHooks.navigate('sources/sources')}>{tb('Open Sources')}</button></div>
          : missing.length && data.pending === 0 ? <div className="bz-note warn">{tb('Left out: %1', missing.map(compName).join(', '))}</div> : null}
        <div className="bz-scroll">
          <table className="bz-table">
            <thead><tr>
              <th>{tb('INSTRUMENT')}</th>
              {showSens ? <th>{tb('SENS.')}</th> : null}
              {show4w ? <th>{tb('4W')}</th> : null}
              <th style={{ textAlign: 'center' }}>{tb('LIQUIDITY BIAS')}</th>
              {w >= 340 ? <th /> : null}
            </tr></thead>
            <tbody>{rows.map((r) => {
              const na = r.error === NOT_APPLICABLE, x = r.read
              return (
                <TRow key={r.symbol} tip={rowTip(r, g)} className={(send ? 'click' : '') + (sel === r.symbol ? ' sel' : '')}
                  onClick={send ? () => send(r.symbol) : undefined}>
                  <td><span className={`bz-sym${na ? ' bz-dim' : ''}`}>{r.symbol}</span></td>
                  {showSens ? <td className={r.sensitivity ? signCls(r.sensitivity.value * 50) : 'bz-dim'}>{r.sensitivity ? signed(r.sensitivity.value, 2) : ''}</td> : null}
                  {show4w ? <td className="bz-dim">{x ? signed(x.score4w) : ''}</td> : null}
                  <td className="bar">{x ? <ScoreBar v={x.score} /> : <span className="bz-dim">{na ? tb('not applicable') : r.error ? tb('no data') : '…'}</span>}</td>
                  {w >= 340 ? <td>{x ? <Chip label={x.label} /> : null}</td> : null}
                </TRow>
              )
            })}</tbody>
          </table>
        </div>
        <div className="bz-note">{data.pending > 0
          ? tb('Reading the sources: %1 of %2…', data.sources - data.pending, data.sources)
          : tb('Z over %1 weeks (at least %2) · bound ±%3 · balance sheets over %4 weeks, in %5 · read %6', p?.windowWeeks ?? 156, p?.minWeeks ?? 78,
            p?.zBound ?? 1.5, p?.changeWeeks ?? 13, p?.balanceFx === 'constant' ? tb('constant rates') : tb('dollars'), day(data.updated))}</div>
      </>)}
    </Panel>
  )
}
