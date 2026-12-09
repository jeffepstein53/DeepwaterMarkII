// Economic cycle bias widget (category "bias", registered in ./index.ts): where each economy stands in the cycle —
// recovery, overheating, stagflation or slowdown — from the OECD's business confidence and core inflation, and the bias
// that gives each instrument through a mapping table. Rules in crates/dw-economy/src/cycle.rs (RPC bias.cycle, event
// bias.cycle, settings key bias.cycle.params); the ⓘ and the tooltips say them. Texts: context "bias".
import { useEffect, useMemo, useRef, useState } from 'react'
import { call } from '../../core/ipc'
import { usePageActive, useInterval, useShownEvent } from '../../core/page'
import { useThemeRevision } from '../../core/theme'
import { date } from '../../core/format'
import { Panel, PillBar, Tip, Flag } from '../../kit'
import type { WidgetProps } from '../registry'
import { useWidgetSetting } from '../common/util'
import { useLinkedRow } from '../links'
import { tb, fin, signed, day, errText, ScoreBar, Chip, TRow, TREND_CATS } from './BiasWidgets'
import './bias.css'

// ------------------------------------------------------------------------------------------------ types (cycle.rs)
type Quadrant = 'RECOVERY' | 'OVERHEATING' | 'STAGFLATION' | 'SLOWDOWN'
interface Cells { recovery: number; overheating: number; stagflation: number; slowdown: number }
export interface CycleParams {
  bciLagDays: number; inflLagDays: number; staleMonths: number
  gLevelWeight: number; gMomWeight: number; gLevelScale: number; gMomScale: number
  iLevelWeight: number; iMomWeight: number; iLevelScale: number; iMomScale: number
  edge: number; targets: Record<string, number>; globalWeights: Record<string, number>; table: Record<string, Cells>
}
interface Axis {
  level: number; asOf: string; knownFrom: string; quarterly: boolean; change3m: number | null; refOf: string | null
  center: number; levelPart: number; momPart: number | null; value: number; stale: boolean
}
export interface CycleZone {
  iso2: string; name: string; ccy: string; target: number; growth: Axis | null; inflation: Axis | null
  inflationSeries: string; g: number | null; i: number | null; quadrant: Quadrant | null; k: number | null; stale: boolean; error: string
}
interface GlobalCycle {
  g: number | null; i: number | null; quadrant: Quadrant | null; k: number | null
  parts: { iso2: string; weight: number }[]; stale: boolean; error: string
}
interface CycleLeg { ccy: string; zone: string; quadrant: Quadrant | null; cell: number; k: number; value: number; stale: boolean }
export interface CycleRow {
  symbol: string; name: string; category: string; error: string
  read: { class: string; legs: CycleLeg[]; score: number; label: string; stale: boolean } | null
}
export interface Cycle {
  params: CycleParams | null; zones: CycleZone[]; global: GlobalCycle | null; rows: CycleRow[]
  pending: number; updated: string | null; asOf: string | null
}
export const biasCycle = (force = false) => call<Cycle>('bias.cycle', { force })

// ------------------------------------------------------------------------------------------------ texts
const CYCLE_INFO = 'Where each economy stands in the cycle, from the direction of growth and inflation, and what that favours. Complements the economic surprises (the gap to forecasts): this is the state and direction of the cycle.\n'
  + 'GROWTH: the OECD\'s business confidence (centred on 100), in place of a manufacturing PMI, which has no free history; for the US and China the OECD builds it from the PMI. Read against 100.\n'
  + 'INFLATION: core inflation over a year, against the zone\'s inflation target; China, which has no core series, reads headline inflation.\n'
  + 'A month\'s value counts only from the 1st of the next month plus a publication delay (20 days by default); a quarterly value is for the quarter\'s last month. Nothing published later is used.\n'
  + 'G = average of clamp((confidence − 100) / scale) and clamp(3-month change / scale); I = the same with inflation − target. Each part is capped at ±1, so G and I lie between −1 and +1; without a 3-month change, the level alone.\n'
  + 'QUADRANT: growth up and inflation down RECOVERY, both up OVERHEATING, growth down and inflation up STAGFLATION, both down SLOWDOWN. STRENGTH k = min(1, min(|G|, |I|) / edge): near a border, a weak bias.\n'
  + 'GLOBAL cycle (commodities, gold, crypto): US 40%, euro area 30%, China 30%, renormalised over the zones read.\n'
  + 'SCORE = the table\'s cell for the instrument\'s class and quadrant × k, −100 to +100; a pair = (base − quote) / 2; DXY = the dollar. US yields read in the long-bond sense (+ favours holding the bond). BULLISH ≥ 15, BEARISH ≤ −15.\n'
  + 'STALE: the latest data known are more than 4 months old (still classified). Delays, scales, weights, targets, global weights and the mapping table are in the settings (bias.cycle.params).'

const QCOLOR: Record<Quadrant, string> = { RECOVERY: 'var(--up)', OVERHEATING: 'var(--warn)', STAGFLATION: 'var(--down)', SLOWDOWN: 'var(--info)' }
const qcolor = (q: Quadrant | null) => (q ? QCOLOR[q] : 'var(--text-mute)')
const CLASS: Record<string, string> = { fx: 'currency', equity: 'equities', bonds: 'bonds', commodities: 'commodities', gold: 'gold', crypto: 'crypto' }
const NOT_APPLICABLE = 'Not applicable', NOT_AVAILABLE = 'Not available'

const monthOf = (iso: string | null | undefined, quarterly = false) => {
  if (!iso) return '—'
  if (quarterly) return tb('Q%1 %2', Math.floor((Number(iso.slice(5, 7)) - 1) / 3) + 1, iso.slice(0, 4))
  return date(Date.parse(iso + 'T12:00:00Z'), { month: 'short', year: 'numeric' })
}
const zoneCode = (iso2: string) => (iso2 === 'global' ? tb('GLOBAL') : iso2.toUpperCase())
const zoneName = (zones: CycleZone[], iso2: string) => (iso2 === 'global' ? tb('Global cycle') : tb(zones.find((z) => z.iso2 === iso2)?.name ?? iso2))
const qname = (q: Quadrant | null) => (q ? tb(q) : '—')

function zoneTip(z: CycleZone, p: CycleParams | null | undefined): string {
  const lines = [tb('%1 · %2', tb(z.name), z.ccy)]
  if (z.error) lines.push(tb(z.error))
  const gx = z.growth, ix = z.inflation
  if (gx) {
    lines.push(tb('Business confidence %1 (%2, known from %3) · 3-month change %4', gx.level.toFixed(2), monthOf(gx.asOf, gx.quarterly), day(gx.knownFrom),
      fin(gx.change3m) ? signed(gx.change3m, 2) : '—'))
    lines.push(tb('G %1: level part %2 (against 100), momentum part %3', signed(gx.value, 2), signed(gx.levelPart, 2), fin(gx.momPart) ? signed(gx.momPart, 2) : '—'))
  }
  if (ix) {
    lines.push(tb('%1 %2% (%3, known from %4) · 3-month change %5 · target %6%', z.inflationSeries === 'headline' ? tb('Headline inflation (no core series)') : tb('Core inflation'),
      ix.level.toFixed(2), monthOf(ix.asOf, ix.quarterly), day(ix.knownFrom), fin(ix.change3m) ? signed(ix.change3m, 2) : '—', z.target))
    lines.push(tb('I %1: level part %2 (against the target), momentum part %3', signed(ix.value, 2), signed(ix.levelPart, 2), fin(ix.momPart) ? signed(ix.momPart, 2) : '—'))
  }
  if (z.quadrant) lines.push(tb('%1 · strength k %2', qname(z.quadrant), fin(z.k) ? z.k.toFixed(2) : '—'))
  if (z.stale) lines.push(tb('STALE: its latest data are more than %1 months old', p?.staleMonths ?? 4))
  return lines.join('\n')
}
function globalTip(g: GlobalCycle | null, zones: CycleZone[]): string {
  if (!g || !g.quadrant) return tb(g?.error || 'No global cycle read.')
  return [
    tb('Global cycle: %1', g.parts.map((x) => `${zoneCode(x.iso2)} ${Math.round(x.weight * 100)}%`).join(' · ')),
    ...g.parts.map((x) => tb('%1: G %2 · I %3', zoneName(zones, x.iso2), signed(zones.find((z) => z.iso2 === x.iso2)?.g, 2), signed(zones.find((z) => z.iso2 === x.iso2)?.i, 2))),
    tb('G %1 · I %2 → %3 · strength k %4', signed(g.g, 2), signed(g.i, 2), qname(g.quadrant), fin(g.k) ? g.k.toFixed(2) : '—'),
    ...(g.stale ? [tb('One of its zones is stale.')] : []),
  ].join('\n')
}
function rowTip(r: CycleRow, zones: CycleZone[], g: GlobalCycle | null): string {
  if (r.error === NOT_APPLICABLE) return tb('%1: the cycle has no reading for it, not applicable', r.symbol)
  if (r.error === NOT_AVAILABLE) return tb('%1: no zone of the cycle covers it, not available', r.symbol)
  if (!r.read) return r.error ? tb('%1: %2', r.symbol, tb(r.error)) : tb('%1: reading the economic data…', r.symbol)
  const x = r.read
  const lines = [tb('%1 · %2 · read as %3', r.symbol, r.name, tb(CLASS[x.class] ?? x.class))]
  for (const l of x.legs) {
    const z = zones.find((y) => y.iso2 === l.zone)
    const gi = l.zone === 'global' ? g : z
    lines.push(tb('%1%2: G %3 · I %4 → %5, strength k %6', l.ccy ? `${l.ccy} · ` : '', zoneName(zones, l.zone), signed(gi?.g, 2), signed(gi?.i, 2), qname(l.quadrant), l.k.toFixed(2)))
    lines.push(tb('  table %1 × %2: %3 × %4 = %5', tb(CLASS[x.class] ?? x.class), qname(l.quadrant), signed(l.cell), l.k.toFixed(2), signed(l.value, 1)))
  }
  lines.push(x.legs.length === 2
    ? tb('Score %1 = (%2 − %3) / 2', signed(x.score), signed(x.legs[0].value, 1), signed(x.legs[1].value, 1))
    : tb('Score %1', signed(x.score)))
  if (r.category === 'Bonds') lines.push(tb('Long-bond sense: + favours holding the bond, against a rise of the yield shown.'))
  if (x.stale) lines.push(tb('STALE: part of the data read is old.'))
  return lines.join('\n')
}

// ------------------------------------------------------------------------------------------------ the map
/** The 2×2 map: growth across, inflation up; a dot per zone, a ring for the global cycle. */
function QuadMap({ zones, g, size }: { zones: CycleZone[]; g: GlobalCycle | null; size: number }) {
  const S = size, pad = 4, inner = S - 2 * pad
  const X = (v: number) => pad + ((Math.max(-1, Math.min(1, v)) + 1) / 2) * inner
  const Y = (v: number) => pad + (1 - (Math.max(-1, Math.min(1, v)) + 1) / 2) * inner
  const half = inner / 2
  const cells: [Quadrant, number, number][] = [['STAGFLATION', pad, pad], ['OVERHEATING', pad + half, pad], ['SLOWDOWN', pad, pad + half], ['RECOVERY', pad + half, pad + half]]
  return (
    <svg width={S} height={S} style={{ flex: 'none', display: 'block' }}>
      {cells.map(([q, x, y]) => <rect key={q} x={x} y={y} width={half} height={half} fill={QCOLOR[q]} opacity={0.09} />)}
      <line x1={pad + half} y1={pad} x2={pad + half} y2={pad + inner} stroke="var(--text-faint)" strokeWidth={1} />
      <line x1={pad} y1={pad + half} x2={pad + inner} y2={pad + half} stroke="var(--text-faint)" strokeWidth={1} />
      {S >= 120 ? cells.map(([q, x, y]) => (
        <text key={q} x={x + half / 2} y={y < pad + half ? y + 10 : y + half - 4} textAnchor="middle" style={{ font: '700 7.5px var(--mono)', letterSpacing: 0.6 }} fill={QCOLOR[q]} opacity={0.75}>{tb(q)}</text>
      )) : null}
      <text x={pad + inner - 2} y={pad + half - 3} textAnchor="end" style={{ font: '8px var(--mono)' }} fill="var(--text-mute)">{tb('G →')}</text>
      <text x={pad + half + 3} y={pad + 20} style={{ font: '8px var(--mono)' }} fill="var(--text-mute)">{tb('I ↑')}</text>
      {zones.filter((z) => fin(z.g) && fin(z.i)).map((z) => (
        <g key={z.iso2} opacity={z.stale ? 0.55 : 1}>
          <circle cx={X(z.g!)} cy={Y(z.i!)} r={3} fill={qcolor(z.quadrant)} stroke="var(--panel)" strokeWidth={0.8} />
          <text x={X(z.g!) + 4.5} y={Y(z.i!) + 3} style={{ font: '8px var(--mono)' }} fill="var(--text-dim)">{z.iso2.toUpperCase()}</text>
        </g>
      ))}
      {g && fin(g.g) && fin(g.i) ? <circle cx={X(g.g)} cy={Y(g.i)} r={5} fill="none" stroke="var(--text)" strokeWidth={1.4} /> : null}
    </svg>
  )
}

function ZoneChip({ code, flag, q, k, stale, tip, dim }: { code: string; flag?: string; q: Quadrant | null; k: number | null; stale: boolean; tip: string; dim?: boolean }) {
  return (
    <Tip text={<span style={{ whiteSpace: 'pre-line' }}>{tip}</span>}>
      <div style={{ display: 'flex', flexDirection: 'column', gap: 2, padding: '3px 6px', borderLeft: `3px solid ${qcolor(q)}`, background: 'var(--row-hover)', borderRadius: 2,
        minWidth: 0, opacity: dim ? 0.6 : 1 }}>
        <span style={{ display: 'flex', alignItems: 'center', gap: 5, font: '700 11px var(--mono)', color: 'var(--text)', whiteSpace: 'nowrap' }}>
          {flag ? <Flag code={flag} w={14} h={10} /> : null}{code}
          <span style={{ marginLeft: 'auto', font: '9.5px var(--mono)', color: 'var(--text-mute)' }}>{fin(k) ? `k ${k.toFixed(2)}` : ''}</span>
        </span>
        <span style={{ font: '700 9px var(--mono)', letterSpacing: 1, color: qcolor(q), whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>
          {q ? tb(q) : tb('no read')}
          {stale ? <span style={{ marginLeft: 6, font: '700 8px var(--mono)', color: 'var(--warn)', letterSpacing: 0.8 }}>{tb('STALE')}</span> : null}
        </span>
      </div>
    </Tip>
  )
}

// ------------------------------------------------------------------------------------------------ the widget
export function CycleWidget({ w, h }: WidgetProps) {
  useThemeRevision()
  const active = usePageActive()
  const [data, setData] = useState<Cycle | null>(null)
  const [err, setErr] = useState('')
  const [cat, setCat] = useWidgetSetting<number>('category', 0)
  const [sel, send] = useLinkedRow('instrument')
  const timer = useRef(0)
  const load = (force = false) => biasCycle(force).then((d) => { setData(d); setErr('') }).catch((e) => setErr(errText(e)))
  useEffect(() => { if (active) load() }, [active])
  useShownEvent('bias.cycle', () => { if (!timer.current) timer.current = window.setTimeout(() => { timer.current = 0; load() }, 500) })
  useEffect(() => () => clearTimeout(timer.current), [])
  useInterval(() => load(), 10 * 60 * 1000)
  const c = TREND_CATS[cat] ?? TREND_CATS[0]
  const rows = useMemo(() => (data?.rows ?? []).filter((r) => !c.cats.length || c.cats.includes(r.category))
    .sort((a, b) => (b.read?.score ?? -999) - (a.read?.score ?? -999)), [data, cat])
  const zones = data?.zones ?? []
  const g = data?.global ?? null
  const p = data?.params
  const showMap = w >= 430 && h >= 330 && zones.length > 0
  const mapSize = Math.max(104, Math.min(150, Math.round(h * 0.28)))
  const showZone = w >= 400, showQuad = w >= 520, showLabel = w >= 360
  const total = data?.rows.length ?? 0, read = (data?.rows ?? []).filter((r) => r.read).length
  const zonesRead = zones.filter((z) => z.quadrant).length
  const pills = <PillBar variant="boxed" items={TREND_CATS.map((x) => tb(x.label))} current={cat} onChange={setCat} />
  const wide = w >= 600
  return (
    <Panel className="bz" title={tb('Economic cycle')} info={tb(CYCLE_INFO)} right={wide ? pills : undefined}>
      {wide ? null : <div className="bz-pills">{pills}</div>}
      {!data || (!zones.length && data.pending > 0) ? <div className="bz-err">{err || tb('Reading the economic data…')}</div> : (<>
        <div style={{ display: 'flex', gap: 10, flex: 'none', alignItems: 'flex-start' }}>
          {showMap ? <QuadMap zones={zones} g={g} size={mapSize} /> : null}
          <div style={{ flex: 1, minWidth: 0, display: 'grid', gridTemplateColumns: `repeat(auto-fill, minmax(${w < 360 ? 92 : 104}px, 1fr))`, gap: 4 }}>
            <ZoneChip code={tb('GLOBAL')} q={g?.quadrant ?? null} k={g?.k ?? null} stale={!!g?.stale} tip={globalTip(g, zones)} />
            {zones.map((z) => <ZoneChip key={z.iso2} code={z.iso2 === 'ez' ? 'EZ' : z.ccy} flag={z.ccy} q={z.quadrant} k={z.k} stale={z.stale} tip={zoneTip(z, p)} dim={!z.quadrant} />)}
          </div>
        </div>
        <div className="bz-scroll">
          <table className="bz-table">
            <thead><tr>
              <th>{tb('INSTRUMENT')}</th>
              {showZone ? <th>{tb('ZONE')}</th> : null}
              {showQuad ? <th>{tb('QUADRANT')}</th> : null}
              <th style={{ textAlign: 'center' }}>{tb('CYCLE BIAS')}</th>
              {showLabel ? <th /> : null}
            </tr></thead>
            <tbody>{rows.map((r) => {
              const x = r.read
              return (
                <TRow key={r.symbol} tip={rowTip(r, zones, g)} className={(send ? 'click' : '') + (sel === r.symbol ? ' sel' : '')}
                  onClick={send ? () => send(r.symbol) : undefined}>
                  <td><span className="bz-sym">{r.symbol}</span>{x?.stale ? <span style={{ marginLeft: 5, font: '700 8px var(--mono)', color: 'var(--warn)' }}>{tb('STALE')}</span> : null}</td>
                  {showZone ? <td className="bz-dim">{x ? x.legs.map((l) => (l.ccy && l.zone !== 'global' && x.legs.length === 2 ? l.ccy : zoneCode(l.zone))).join(' / ') : '·'}</td> : null}
                  {showQuad ? <td>{x ? x.legs.map((l, i) => (
                    <span key={i} style={{ color: qcolor(l.quadrant), font: '700 9.5px var(--mono)', letterSpacing: 0.8 }}>{i ? ' ' : ''}{x.legs.length === 2 ? '●' : qname(l.quadrant)}</span>
                  )) : <span className="bz-dim">·</span>}</td> : null}
                  <td className="bar">{x ? <ScoreBar v={x.score} /> : <span className="bz-dim">{r.error === NOT_APPLICABLE ? tb('n/a') : r.error ? tb('no data') : '…'}</span>}</td>
                  {showLabel ? <td>{x ? <Chip label={x.label} /> : null}</td> : null}
                </TRow>
              )
            })}</tbody>
          </table>
        </div>
        <div className="bz-note">{data.pending > 0
          ? tb('Reading the economic data…')
          : tb('%1 of %2 zones read · %3 of %4 instruments with a bias · read %5 · delays %6 / %7 days · edge %8',
            zonesRead, zones.length, read, total, day(data.asOf), p?.bciLagDays ?? '—', p?.inflLagDays ?? '—', p?.edge ?? '—')}</div>
      </>)}
    </Panel>
  )
}
