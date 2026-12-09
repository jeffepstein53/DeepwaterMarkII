// Terms of trade bias widget (category "bias", registered in ./index.ts): for the currencies only, each one's commodity
// export prices against its import prices (coverage-weighted baskets of continuous futures), their change over 3 and 6
// months against the same change over the last 5 years, and the pairs' difference. Rules in
// crates/dw-market-tab/src/tot.rs (RPC bias.tot, event "bias.tot", settings bias.tot.params). Texts: context "bias".
import { useEffect, useMemo, useRef, useState } from 'react'
import { call } from '../../core/ipc'
import { usePageActive, useInterval, useShownEvent } from '../../core/page'
import { useThemeRevision } from '../../core/theme'
import { Panel, PillBar, Tip, Flag } from '../../kit'
import type { WidgetProps } from '../registry'
import { useWidgetSetting } from '../common/util'
import { useLinkedRow } from '../links'
import { tb, fin, signed, day, signCls, errText, ScoreBar, Chip, TRow } from './BiasWidgets'
import './bias.css'

// ------------------------------------------------------------------------------------------------ types (tot.rs)
export type TotWeight = { ticker: string; weight: number }
export type TotBasket = { cx: number; cm: number; exports: TotWeight[]; imports: TotWeight[] }
export type TotParams = { horizons: number[]; zYears: number; zMinYears: number; zBound: number; carryDays: number; baskets: Record<string, TotBasket> }
export type TotHorizon = { days: number; changePct: number; exportPct: number | null; importPct: number | null; z: number; mean: number; sd: number; n: number }
export type TotComponent = { ticker: string; name: string; side: 'EXPORT' | 'IMPORT'; weight: number; changePct: number[]; contribution: number[] }
export type TotCcyRead = {
  ccy: string; asOf: string | null; first: string | null; sessions: number; cx: number; cm: number
  horizons: TotHorizon[]; z: number; score: number; label: string; components: TotComponent[]
}
export type TotPairRead = {
  asOf: string | null; sides: 'BOTH' | 'BASE' | 'QUOTE'; base: TotCcyRead | null; quote: TotCcyRead | null
  horizons: { days: number; z: number }[]; z: number; score: number; label: string
}
export type TotRow = {
  symbol: string; name: string; category: string; group: string; base: string; quote: string
  baseBasket: boolean; quoteBasket: boolean; read: TotPairRead | null; error: string
}
export type TotCcy = { ccy: string; read: TotCcyRead | null; error: string }
export type Tot = { params: TotParams | null; rows: TotRow[]; currencies: TotCcy[]; pending: number; total: number; failed: string[]; updated: string | null }

export const biasTot = (force = false) => call<Tot>('bias.tot', { force })

// ------------------------------------------------------------------------------------------------ texts
const TOT_INFO = 'Terms of trade of each currency with a commodity basket (AUD, CAD, NOK, NZD, JPY, EUR, BRL, ZAR), from past daily closes of continuous futures only (Yahoo Finance; the session under way is never used). Currencies only: the other instruments are not applicable.\n'
  + 'INDEX: ln ToT = cX × Σ wx ln(export price) − cM × Σ wm ln(import price). w = each commodity’s share of the basket (sums to 1); cX, cM = the share of the country’s total exports and imports the basket covers, so a basket covering little weighs little. JPY and EUR have only an import basket.\n'
  + 'The legs are aligned on the union of their days, each last close carried forward 5 days at most.\n'
  + 'CHANGE over 3 and 6 months (63 and 126 sessions) = the index’s log change. Z = that change against the same change over the last 5 years (3 at least). A currency’s Z = the mean of its two Z. Improving terms of trade = positive for the currency.\n'
  + 'A PAIR: Z = Z of the base − Z of the quote; a currency without a basket counts as 0 (its code is dimmed). SCORE = 100 × Z / 2, capped at ±100. BULLISH ≥ 15, BEARISH ≤ −15.\n'
  + 'Caveats: continuous futures jump at each contract roll; coal (about 20 % of Australia’s commodity exports) is left out, its series (MTF=F) having stopped in December 2025; US Class III milk (DC=F) is a weak proxy for New Zealand’s dairy; Dutch gas (TTF=F) starts in October 2017.\n'
  + 'Horizons, z window, cap, carry-forward days and the baskets (weights and coverage) are in the settings (bias.tot.params).'
const NOT_APPLICABLE = 'Not applicable'
const NO_BASKET = 'No terms-of-trade basket for either currency.'
const CATS: { label: string; groups: string[] }[] = [
  { label: 'ALL', groups: [] }, { label: 'MAJORS', groups: ['Majors'] }, { label: 'CROSSES', groups: ['Crosses'] }, { label: 'EXOTICS', groups: ['Exotics'] },
]
/** 63 sessions → "3M", other counts → "40D". */
const hLabel = (h: number) => (h % 21 === 0 ? tb('%1M', h / 21) : tb('%1D', h))
const pct0 = (v: number) => `${Math.round(v * 100)}%`

function ccyLines(r: TotCcyRead): string[] {
  const cover = [r.cx > 0 ? tb('exports: %1 of the total', pct0(r.cx)) : tb('no export basket'), r.cm > 0 ? tb('imports: %1 of the total', pct0(r.cm)) : tb('no import basket')].join(' · ')
  const lines = [tb('%1 · %2 · index of %3 sessions, %4 → %5', r.ccy, cover, r.sessions, day(r.first), day(r.asOf))]
  for (const h of r.horizons) {
    const legs = [fin(h.exportPct) ? tb('exports %1%', signed(h.exportPct, 1)) : '', fin(h.importPct) ? tb('imports %1%', signed(h.importPct, 1)) : ''].filter(Boolean).join(', ')
    lines.push(tb('%1: index %2% (%3) · z = (%4 − %5) / %6 = %7 over %8 sessions', hLabel(h.days), signed(h.changePct, 2), legs,
      signed(Math.log1p(h.changePct / 100) * 100, 2), signed(h.mean, 2), h.sd.toFixed(2), signed(h.z, 2), h.n))
  }
  // what moved: the three largest contributions over the longest horizon
  const k = r.horizons.length - 1
  const top = [...r.components].sort((a, b) => Math.abs(b.contribution[k] ?? 0) - Math.abs(a.contribution[k] ?? 0)).slice(0, 3)
  if (top.length && k >= 0) {
    lines.push(tb('Moved it most over %1:', hLabel(r.horizons[k].days)))
    for (const c of top) lines.push(tb('%1 (%2, %3 of the %4 basket): %5% → %6 pts', tb(c.name), c.ticker, pct0(c.weight),
      tb(c.side === 'EXPORT' ? 'export' : 'import'), signed(c.changePct[k], 1), signed(c.contribution[k], 2)))
  }
  lines.push(tb('%1 z = mean of the horizons = %2 (alone: score %3)', r.ccy, signed(r.z, 2), signed(r.score)))
  return lines
}

function rowTip(r: TotRow, ccys: Map<string, TotCcy>, p: TotParams | null): string {
  if (r.error === NOT_APPLICABLE) return tb('%1: terms of trade apply to currencies only', r.symbol)
  if (r.error === NO_BASKET) return tb('%1: neither %2 nor %3 has a commodity basket', r.symbol, r.base, r.quote)
  const head = tb('%1 · %2', r.symbol, r.name)
  if (!r.read) {
    if (!r.error) return [head, tb('reading the futures…')].join('\n')
    // which side failed
    const bad = [r.base, r.quote].map((c) => ccys.get(c)).filter((c): c is TotCcy => !!c && !!c.error).map((c) => tb('%1: %2', c.ccy, tb(c.error)))
    return [head, ...(bad.length ? bad : [tb(r.error)])].join('\n')
  }
  const x = r.read, bound = p?.zBound ?? 2
  const lines = [head]
  for (const [c, rd] of [[r.base, x.base], [r.quote, x.quote]] as const) {
    lines.push(...(rd ? ccyLines(rd) : [tb('%1 · no commodity basket: counts as 0', c)]))
  }
  const zb = x.base ? signed(x.base.z, 2) : '0', zq = x.quote ? signed(x.quote.z, 2) : '0'
  lines.push(tb('Pair z = %1 − %2 = %3 (%4)', zb, zq, signed(x.z, 2), x.horizons.map((h) => `${hLabel(h.days)} ${signed(h.z, 2)}`).join(', ')))
  lines.push(tb('Score %1 = 100 × %2 / %3, capped at ±100: %4', signed(x.score), signed(x.z, 2), bound, tb(x.label)))
  return lines.join('\n')
}

function stripTip(c: TotCcy): string {
  if (!c.read) return c.error ? tb('%1: %2', c.ccy, tb(c.error)) : tb('%1: reading the futures…', c.ccy)
  return ccyLines(c.read).join('\n')
}

/** The currencies with a basket: z and its direction. */
function Strip({ ccys, p }: { ccys: TotCcy[]; p: TotParams | null }) {
  const bound = p?.zBound ?? 2
  return (
    <div style={{ display: 'flex', flexWrap: 'wrap', gap: '4px 12px', flex: 'none', font: '11px var(--mono)' }}>
      {ccys.map((c) => {
        const z = c.read?.z
        const cls = fin(z) ? (z >= 0.15 * bound ? 'bz-up' : z <= -0.15 * bound ? 'bz-down' : 'bz-dim') : 'bz-dim'
        return (
          <Tip key={c.ccy} text={<span style={{ whiteSpace: 'pre-line' }}>{stripTip(c)}</span>}>
            <span style={{ display: 'inline-flex', alignItems: 'center', gap: 5, cursor: 'default' }}>
              <Flag code={c.ccy} w={14} h={10} />
              <b style={{ color: 'var(--text)' }}>{c.ccy}</b>
              <span className={cls}>{fin(z) ? `${signed(z, 1)} ${z > 0.05 ? '▲' : z < -0.05 ? '▼' : '•'}` : c.error ? '·' : '…'}</span>
            </span>
          </Tip>
        )
      })}
    </div>
  )
}

export function TotWidget({ w }: WidgetProps) {
  useThemeRevision()
  const active = usePageActive()
  const [data, setData] = useState<Tot | null>(null)
  const [err, setErr] = useState('')
  const [cat, setCat] = useWidgetSetting<number>('category', 0)
  const [sel, send] = useLinkedRow('instrument')
  const timer = useRef(0)
  const load = (force = false) => biasTot(force).then((d) => { setData(d); setErr('') }).catch((e) => setErr(errText(e)))
  useEffect(() => { if (active) load() }, [active])
  // the futures arrive one by one: read again at most every half second
  useShownEvent('bias.tot', () => { if (!timer.current) timer.current = window.setTimeout(() => { timer.current = 0; load() }, 500) })
  useEffect(() => () => clearTimeout(timer.current), [])
  useInterval(() => load(), 30 * 60 * 1000)
  const c = CATS[cat] ?? CATS[0]
  // the pairs read first (by score), then those without a basket, the other instruments last (under ALL only)
  const rank = (r: TotRow) => (r.error === NOT_APPLICABLE ? 3 : r.error === NO_BASKET ? 2 : r.read ? 0 : 1)
  const rows = useMemo(() => (data?.rows ?? []).filter((r) => (c.groups.length ? r.category === 'Forex' && c.groups.includes(r.group) : true))
    .sort((a, b) => rank(a) - rank(b) || (b.read?.score ?? -999) - (a.read?.score ?? -999)), [data, cat])
  const ccys = useMemo(() => new Map((data?.currencies ?? []).map((x) => [x.ccy, x])), [data])
  const p = data?.params ?? null
  const hz = p?.horizons ?? []
  const showH = w >= 400, showChip = w >= 520, showStrip = w >= 300
  const pairs = (data?.rows ?? []).filter((r) => r.category === 'Forex' && r.error !== NO_BASKET)
  const read = pairs.filter((r) => r.read).length
  const lastDay = useMemo(() => (data?.currencies ?? []).map((x) => x.read?.asOf ?? '').reduce((a, b) => (b > a ? b : a), ''), [data])
  const pills = <PillBar variant="boxed" items={CATS.map((x) => tb(x.label))} current={cat} onChange={setCat} />
  const wide = w >= 560
  const ccyCell = (r: TotRow) => r.category !== 'Forex' ? <span className="bz-sym bz-dim">{r.symbol}</span> : (
    <span className="bz-sym">
      <span className={r.baseBasket ? '' : 'bz-dim'}>{r.base}</span><span className="bz-dim">/</span><span className={r.quoteBasket ? '' : 'bz-dim'}>{r.quote}</span>
    </span>
  )
  return (
    <Panel className="bz" title={tb('Terms of trade')} info={tb(TOT_INFO)} right={wide ? pills : undefined}>
      {wide ? null : <div className="bz-pills">{pills}</div>}
      {!data ? <div className="bz-err">{err || tb('Reading the futures…')}</div> : (<>
        {showStrip && data.currencies.length ? <Strip ccys={data.currencies} p={p} /> : null}
        <div className="bz-scroll">
          <table className="bz-table">
            <thead><tr>
              <th>{tb('PAIR')}</th>
              {showH ? hz.map((h) => <th key={h}>{tb('%1 Z', hLabel(h))}</th>) : null}
              <th style={{ textAlign: 'center' }}>{tb('TOT BIAS')}</th>
              {showChip ? <th /> : null}
            </tr></thead>
            <tbody>{rows.map((r) => {
              const x = r.read, na = r.error === NOT_APPLICABLE, nb = r.error === NO_BASKET
              return (
                <TRow key={r.symbol} tip={rowTip(r, ccys, p)} className={(send ? 'click' : '') + (sel === r.symbol ? ' sel' : '')}
                  onClick={send ? () => send(r.symbol) : undefined}>
                  <td>{ccyCell(r)}</td>
                  {showH ? hz.map((h, i) => {
                    const v = x?.horizons[i]?.z
                    return <td key={h} className={fin(v) ? signCls(v * 50) : 'bz-dim'}>{fin(v) ? signed(v, 2) : na || nb ? '' : r.error ? '·' : '…'}</td>
                  }) : null}
                  <td className="bar">{x ? <ScoreBar v={x.score} />
                    : <span className="bz-dim">{na ? tb('not applicable') : nb ? tb('no basket') : r.error ? tb('no data') : '…'}</span>}</td>
                  {showChip ? <td>{x ? <Chip label={x.label} /> : null}</td> : null}
                </TRow>
              )
            })}</tbody>
          </table>
        </div>
        <div className={`bz-note${data.failed.length && data.pending === 0 ? ' warn' : ''}`}>{data.pending > 0
          ? tb('Reading the futures: %1 of %2…', data.total - data.pending, Math.max(0, data.total - 1))
          : [tb('%1 of %2 pairs with a basket read · closes up to %3 · %4 over %5 years · cap ±%6', read, pairs.length, day(lastDay || null),
              hz.map(hLabel).join(' / '), p?.zYears ?? 5, p?.zBound ?? 2),
            ...(data.failed.length ? [tb('not read: %1', data.failed.join(', '))] : [])].join(' · ')}</div>
      </>)}
    </Panel>
  )
}
