// The Bias widgets (category "bias", registered in ./index.ts): economic biases that exist only as widgets.
//   MonetaryWidget   the banks' monetary bias (implied path to 6 months, its repricing) and the pairs' rate differential
//   SurpriseWidget   the currencies' economic surprise index (recorded releases vs forecasts, decayed over 30 days)
//   RegimeWidget     the risk regime and which majors it favours (each one's measured sensitivity)
//   TrendWidget      each instrument's trend: volatility-scaled returns over three horizons, and whether they agree
//   CarryWidget      the pairs' and the US yields' carry over their volatility, against its own 3 years and as a level
//   PositioningWidget  the speculators' CFTC net position against its 3 years, contrarian beyond ±1.5 z
//   SeasonBiasWidget the current month's and its turn's seasonality over 20 years, when significant, capped at ±50
// The rules are in crates/dw-economy/src/bias.rs, crates/dw-positioning/src/regime.rs,
// crates/dw-market-tab/src/trend.rs, crates/dw-economy/src/carry.rs, crates/dw-positioning/src/cotbias.rs and
// crates/dw-market-tab/src/seasonbias.rs; the ⓘ of each widget and
// the rows' tooltips say them. Texts: context "bias".
import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { t } from '../../core/i18n'
import { get, set } from '../../core/settings'
import { usePageActive, useInterval, useShownEvent } from '../../core/page'
import { currencyColor, useThemeRevision } from '../../core/theme'
import { date, num } from '../../core/format'
import { Panel, PillBar, TipBox, Flag } from '../../kit'
import { biasMonetary, biasSurprise, biasTrend, biasCarry, biasPositioning, biasSeasonality, type Positioning, type PositioningRow, type PositioningParams, type Seasonal, type SeasonRow, type SeasonStat, type Carry, type CarryRow, type CarryLeg, type Trend, type TrendRow, type Monetary, type MonetaryRow, type PairRow, type Surprise, type SurpriseRow, type Release } from '../../api/bias'
import { banksSetActive } from '../../api/centralbanks'
import { riskRegime, type Regime, type RegimeRow } from '../../api/positioning'
import { useWidgetOwner, type WidgetProps } from '../registry'
import { useWidgetSetting } from '../common/util'
import { useLinkedRow } from '../links'
import { shellHooks } from '../../shell/hooks'
import './bias.css'

export const tb = (s: string, ...a: unknown[]) => t('bias', s, ...a)
export const fin = (v: number | null | undefined): v is number => v != null && Number.isFinite(v)
export const signed = (v: number | null | undefined, d = 0) => {
  if (!fin(v)) return '—'
  const r = Number(v.toFixed(d))   // −0.3 shown as 0, not −0
  return `${r > 0 ? '+' : r < 0 ? '−' : ''}${Math.abs(r).toFixed(d)}`
}
export const day = (iso: string | null | undefined) => (iso ? date(Date.parse(iso.length === 10 ? iso + 'T12:00:00Z' : iso), { day: '2-digit', month: 'short' }) : '—')
export const signCls = (v: number | null | undefined) => (!fin(v) || Math.abs(v) < 0.5 ? 'bz-dim' : v > 0 ? 'bz-up' : 'bz-down')
export const errText = (e: any) => String(e?.message ?? e)

/** A score −100 … +100 as a bar from the middle, with its number. */
export function ScoreBar({ v }: { v: number | null | undefined }) {
  const x = fin(v) ? Math.max(-100, Math.min(100, v)) : 0
  const half = 'calc((100% - 38px) / 2)'
  return (
    <div className="bz-bar">
      <div className="track" />
      {fin(v) ? <div className="fill" style={{
        left: x >= 0 ? half : `calc(${half} * ${(100 + x) / 100})`, width: `calc(${half} * ${Math.abs(x) / 100})`,
        background: x >= 0 ? 'var(--up)' : 'var(--down)',
      }} /> : null}
      <div className="mid" />
      <span className={`num ${signCls(v)}`}>{fin(v) ? signed(v) : '—'}</span>
    </div>
  )
}
const UP = new Set(['HAWKISH', 'BULLISH', 'FAVOURED']), DOWN = new Set(['DOVISH', 'BEARISH', 'HURT'])
export function Chip({ label }: { label: string }) {
  if (!label) return <span className="bz-dim">—</span>
  return <span className={`bz-chip ${UP.has(label) ? 'up' : DOWN.has(label) ? 'down' : 'flat'}`}>{tb(label)}</span>
}
/** A table row with the app's tooltip (the kit's Tip wraps in a span, which a tbody can't hold). */
export function TRow({ tip, className, onClick, children }: { tip: string; className?: string; onClick?: () => void; children: ReactNode }) {
  const [pos, setPos] = useState<{ x: number; y: number } | null>(null)
  const timer = useRef(0)
  useEffect(() => () => clearTimeout(timer.current), [])
  return (
    <tr className={className} onClick={onClick}
      onMouseEnter={(e) => { const x = e.clientX, y = e.clientY; clearTimeout(timer.current); timer.current = window.setTimeout(() => setPos({ x, y }), 400) }}
      onMouseMove={(e) => { if (pos) setPos({ x: e.clientX, y: e.clientY }) }}
      onMouseLeave={() => { clearTimeout(timer.current); setPos(null) }}>
      {children}
      {pos && tip ? createPortal(<TipBox x={pos.x} y={pos.y}><span style={{ whiteSpace: 'pre-line' }}>{tip}</span></TipBox>, document.body) : null}
    </tr>
  )
}
export function Ccy({ ccy, extra }: { ccy: string; extra?: string }) {
  return <span className="bz-ccy"><Flag code={ccy} w={16} h={11} />{ccy}{extra ? <em>{extra}</em> : null}</span>
}

// ================================================================================================ monetary
const MONETARY_INFO = 'Monetary bias of each central bank, from the market-implied path of its policy rate (futures, OIS or published tables, as in Economy › Rates).\n'
  + 'PATH: implied change by the last meeting within 6 months. 1W / 1M: how much that path was repriced in a week / a month (+ = more hikes or fewer cuts).\n'
  + 'SCORE = 100 × (0.6 × path / 100 bp + 0.4 × repricing / 25 bp), each part capped at ±1; the path alone until a week of repricing is recorded. HAWKISH ≥ 15, DOVISH ≤ −15.\n'
  + 'PAIRS: half the difference of the two banks\' scores (+ = the base\'s bank the more hawkish), the carry (policy rate difference) and the paths\' difference.'

function bankTip(r: MonetaryRow): string {
  if (!r.priced || r.score == null) return tb('%1: not priced right now (no market-implied path).', r.code)
  const lines = [
    tb('%1 · policy rate %2', r.code, r.rateText || `${r.rate}%`),
    tb('Next meeting %1: %2 bp implied', day(r.nextMeeting), signed(r.nextBp)),
    tb('By %1 (%2 meetings): %3 bp implied', day(r.horizon), r.meetings, signed(r.pathBp)),
    fin(r.weekBp) || fin(r.monthBp) ? tb('Repriced %1 bp in a week, %2 bp in a month', signed(r.weekBp), signed(r.monthBp)) : tb('No repricing yet: Deepwater records each bank\'s path once a day, it shows after a week.'),
    tb('Score %1 = 100 × (0.6 × %2 + 0.4 × %3)', signed(r.score), signed(r.level, 2), fin(r.momentum) ? signed(r.momentum, 2) : '—'),
  ]
  return lines.join('\n')
}
function pairTip(p: PairRow): string {
  if (p.score == null) return tb('%1: one of the two banks is not priced.', p.pair)
  return [
    tb('%1: %2', p.pair, tb(p.label)),
    tb('Rate differential %1 (carry %2%)', signed(p.score), signed(p.carry, 2)),
    tb('Paths to 6 months: %1 bp apart', signed(p.pathDiff)),
  ].join('\n')
}

export function MonetaryWidget({ w }: WidgetProps) {
  useThemeRevision()
  const active = usePageActive()
  const owner = useWidgetOwner('bias-monetary')
  const [data, setData] = useState<Monetary | null>(null)
  const [err, setErr] = useState('')
  const [view, setView] = useState<number>(() => (get<number>('bias.monetary.view', 0) === 1 ? 1 : 0))
  const load = () => biasMonetary().then((d) => { setData(d); setErr('') }).catch((e) => setErr(errText(e)))
  // the odds the Fed and ECB rows read are asked again every 5 min while a page showing them is open
  useEffect(() => { banksSetActive(owner, active).catch(() => {}) }, [owner, active])
  useEffect(() => () => { banksSetActive(owner, false).catch(() => {}) }, [owner])
  useEffect(() => { if (active) load() }, [active])
  useShownEvent('centralbanks', () => load())
  useInterval(load, 5 * 60 * 1000)
  const narrow = w < 560, tiny = w < 430
  const pairs = useMemo(() => [...(data?.pairs ?? [])].sort((a, b) => (b.score == null ? -1 : a.score == null ? 1 : Math.abs(b.score) - Math.abs(a.score))), [data])
  return (
    <Panel className="bz" title={tb('Monetary bias')} info={tb(MONETARY_INFO)}
      right={<PillBar variant="boxed" items={[tb('BANKS'), tb('PAIRS')]} current={view} onChange={(i) => { setView(i); set('bias.monetary.view', i) }} />}>
      {!data ? <div className="bz-err">{err || tb('Loading the central banks…')}</div> : (
        <div className="bz-scroll">
          {view === 0 ? (
            <table className="bz-table">
              <thead><tr>
                <th>{tb('BANK')}</th><th>{tb('RATE')}</th>{tiny ? null : <th>{tb('NEXT')}</th>}<th>{tb('6M PATH')}</th>
                {narrow ? null : <><th>{tb('1W')}</th><th>{tb('1M')}</th></>}<th style={{ textAlign: 'center' }}>{tb('BIAS')}</th>{tiny ? null : <th />}
              </tr></thead>
              <tbody>{data.rows.map((r) => (
                <TRow key={r.ccy} tip={bankTip(r)}>
                    <td><Ccy ccy={r.ccy} extra={r.code} /></td>
                    <td>{fin(r.rate) ? `${r.rate.toFixed(2)}%` : '—'}</td>
                    {tiny ? null : <td className="bz-dim">{r.priced ? `${day(r.nextMeeting)} ` : ''}<span className={signCls(r.nextBp)}>{r.priced ? signed(r.nextBp) : '—'}</span></td>}
                    <td className={signCls(r.pathBp)}>{signed(r.pathBp)}</td>
                    {narrow ? null : <><td className={signCls(r.weekBp)}>{signed(r.weekBp)}</td><td className={signCls(r.monthBp)}>{signed(r.monthBp)}</td></>}
                    <td className="bar"><ScoreBar v={r.score} /></td>
                    {tiny ? null : <td><Chip label={r.label} /></td>}
                  </TRow>
              ))}</tbody>
            </table>
          ) : (
            <table className="bz-table">
              <thead><tr><th>{tb('PAIR')}</th><th style={{ textAlign: 'center' }}>{tb('RATE DIFFERENTIAL')}</th><th>{tb('CARRY')}</th>{narrow ? null : <th>{tb('PATH Δ')}</th>}{tiny ? null : <th />}</tr></thead>
              <tbody>{pairs.map((p) => (
                <TRow key={p.pair} tip={pairTip(p)}>
                    <td><span className="bz-ccy">{p.pair}</span></td>
                    <td className="bar"><ScoreBar v={p.score} /></td>
                    <td className={signCls(p.carry)}>{fin(p.carry) ? `${signed(p.carry, 2)}%` : '—'}</td>
                    {narrow ? null : <td className={signCls(p.pathDiff)}>{signed(p.pathDiff)}</td>}
                    {tiny ? null : <td><Chip label={p.label} /></td>}
                  </TRow>
              ))}</tbody>
            </table>
          )}
        </div>
      )}
      {data ? <div className="bz-note">{tb('%1 of 8 banks priced · bp = basis points (0.01%) · hover a row for its reading', data.priced)}</div> : null}
    </Panel>
  )
}

// ================================================================================================ surprise
const SURPRISE_INFO = 'Economic surprise index of each currency, −100 to +100: are its releases coming out better or worse than forecast?\n'
  + 'Each release with an actual and a forecast counts (talks, rate decisions, auctions, energy inventories, money aggregates and CFTC positions do not): its surprise is divided by a quarter of the economists\' range, else by the usual size of that indicator\'s surprises, else by a typical step of its kind, and capped at ±3. '
  + 'Unemployment and claims count inverted (lower is better); inflation counts as published (hotter = +).\n'
  + 'INDEX = 100 × tanh(Σ weight × surprise / (Σ weight + 2)) over 90 days; weight: high 1, medium 0.5, low 0.25, halved every 30 days. Few releases move it less than many.\n'
  + 'It reads the calendar Deepwater recorded: the weeks the app ran.'

function releaseTip(r: Release): string {
  const scale = r.scale === 'range' ? tb('scaled by the economists\' range') : r.scale === 'history' ? tb('scaled by this indicator\'s usual surprise') : tb('scaled by a typical step (no range, too little history)')
  return [
    `${r.title} · ${tb(r.impact === 'High' ? 'high impact' : r.impact === 'Medium' ? 'medium impact' : 'low impact')}`,
    tb('Actual %1 vs forecast %2 (%3)', r.actual, r.forecast, r.surprise),
    `${tb('Surprise %1', signed(r.z, 2))} · ${scale}${r.inverted ? ' · ' + tb('lower is better') : ''}`,
    tb('%1% of the index\'s weight now', Math.round(r.weight * 100)),
  ].join('\n')
}

function SurpriseChart({ s: all, sel, width, height, onPick }: { s: Surprise; sel: string; width: number; height: number; onPick: (c: string) => void }) {
  // from the first recorded value (a few days before), at least three weeks: not 90 days of nothing while the
  // recorded calendar is young
  const s = useMemo(() => {
    const first = Math.min(...all.rows.map((r) => r.history.findIndex(fin)).filter((i) => i >= 0), all.dates.length)
    const from = Math.max(0, Math.min(first - 3, all.dates.length - 21))
    return from ? { ...all, dates: all.dates.slice(from), rows: all.rows.map((r) => ({ ...r, history: r.history.slice(from) })) } : all
  }, [all])
  const n = s.dates.length
  const L = 30, R = 6, T = 6, B = 16
  const pw = Math.max(10, width - L - R), ph = Math.max(10, height - T - B)
  const x = (i: number) => L + (n > 1 ? (i / (n - 1)) * pw : 0)
  const y = (v: number) => T + ((100 - v) / 200) * ph
  const path = (row: SurpriseRow) => {
    let d = '', pen = false
    row.history.forEach((v, i) => {
      if (!fin(v)) { pen = false; return }
      d += `${pen ? 'L' : 'M'}${x(i).toFixed(1)},${y(v).toFixed(1)}`
      pen = true
    })
    return d
  }
  const ticks = [0, Math.floor(n / 3), Math.floor((2 * n) / 3), n - 1].filter((i, k, a) => i >= 0 && a.indexOf(i) === k)
  const ordered = [...s.rows].sort((a, b) => (a.ccy === sel ? 1 : b.ccy === sel ? -1 : 0))
  return (
    <svg className="bz-chart" width={width} height={height}>
      {[-100, -50, 0, 50, 100].map((v) => <g key={v}>
        <line x1={L} x2={L + pw} y1={y(v)} y2={y(v)} stroke={v === 0 ? 'var(--text-faint)' : 'var(--grid)'} strokeWidth={1} strokeDasharray={v === 0 ? undefined : '2 3'} />
        <text x={L - 5} y={y(v) + 3} textAnchor="end">{v > 0 ? `+${v}` : v}</text>
      </g>)}
      {ticks.map((i) => <text key={i} x={x(i)} y={height - 3} textAnchor={i === 0 ? 'start' : i === n - 1 ? 'end' : 'middle'}>{day(s.dates[i])}</text>)}
      {ordered.map((r) => <path key={r.ccy} d={path(r)} fill="none" stroke={currencyColor(r.ccy)} strokeWidth={r.ccy === sel ? 2.2 : 1} opacity={r.ccy === sel ? 1 : 0.35}
        style={{ cursor: 'pointer' }} onClick={() => onPick(r.ccy)} />)}
    </svg>
  )
}

export function SurpriseWidget({ w, h }: WidgetProps) {
  useThemeRevision()
  const active = usePageActive()
  const [data, setData] = useState<Surprise | null>(null)
  const [err, setErr] = useState('')
  const [sel, setSel] = useState<string>(() => String(get('bias.surprise.ccy', 'USD')))
  const load = () => biasSurprise().then((d) => { setData(d); setErr('') }).catch((e) => setErr(errText(e)))
  useEffect(() => { if (active) load() }, [active])
  useShownEvent('calendar.actual', () => load())
  useShownEvent('calendar', () => load())
  useInterval(load, 10 * 60 * 1000)
  const pick = (c: string) => { setSel(c); set('bias.surprise.ccy', c) }
  const wide = w >= 640
  const row = data?.rows.find((r) => r.ccy === sel) ?? data?.rows[0]
  const sideW = wide ? 250 : w - 26
  const mainW = wide ? w - 26 - sideW - 12 : w - 26
  const chartH = Math.max(90, Math.min(220, Math.round((h - 120) * (wide ? 0.45 : 0.3))))
  const short = data && data.weeks < 8
  const list = data ? (
    <table className="bz-table">
      <thead><tr><th>{tb('CCY')}</th><th style={{ textAlign: 'center' }}>{tb('SURPRISE')}</th><th>{tb('N')}</th></tr></thead>
      <tbody>{data.rows.map((r) => (
        <TRow key={r.ccy} tip={r.count ? tb('%1: %2 releases in 90 days, %3 beat, %4 missed · a week ago %5, a month ago %6', r.ccy, r.count, r.beats, r.misses, signed(r.weekAgo), signed(r.monthAgo)) : tb('%1: no release recorded with an actual and a forecast in 90 days.', r.ccy)}
          className={`click${row?.ccy === r.ccy ? ' sel' : ''}`} onClick={() => pick(r.ccy)}>
            <td><span className="bz-ccy"><i style={{ width: 3, height: 12, background: currencyColor(r.ccy), display: 'inline-block' }} /><Flag code={r.ccy} w={16} h={11} />{r.ccy}</span></td>
            <td className="bar"><ScoreBar v={r.value} /></td>
            <td className="bz-dim">{r.count}</td>
          </TRow>
      ))}</tbody>
    </table>
  ) : null
  return (
    <Panel className="bz" title={tb('Economic surprises')} info={tb(SURPRISE_INFO)}
      right={data?.since ? <span className="bz-note">{tb('since %1', day(data.since))}</span> : null}>
      {!data ? <div className="bz-err">{err || tb('Reading the recorded calendar…')}</div> : (
        <div className={`bz-split${wide ? '' : ' col'}`} style={wide ? undefined : { overflowY: 'auto' }}>
          <div className="bz-side" style={{ width: sideW }}>
            {list}
            {short ? <div className="bz-note warn" style={{ marginTop: 8 }}>{tb('The calendar has been recorded for %1 weeks only: the index fills in as the app records more releases.', data.weeks)}</div> : null}
          </div>
          <div className="bz-main">
            <SurpriseChart s={data} sel={row?.ccy ?? ''} width={mainW} height={chartH} onPick={pick} />
            <div className="bz-sub">{row ? tb('%1 · latest releases', row.ccy) : ''}</div>
            <div className={wide ? 'bz-scroll' : undefined}>
              {row && row.releases.length ? (
                <table className="bz-table">
                  <thead><tr><th>{tb('RELEASE')}</th>{mainW > 420 ? <th>{tb('ACTUAL')}</th> : null}{mainW > 420 ? <th>{tb('FORECAST')}</th> : null}<th style={{ textAlign: 'center' }}>{tb('SURPRISE')}</th></tr></thead>
                  <tbody>{row.releases.map((r) => (
                    <TRow key={r.time + r.title} tip={releaseTip(r)}>
                        <td style={{ maxWidth: Math.max(120, mainW - 330), overflow: 'hidden', textOverflow: 'ellipsis' }}>
                          <span className="bz-dim">{day(r.time)} </span><span style={{ color: r.impact === 'High' ? 'var(--down)' : r.impact === 'Medium' ? 'var(--warn)' : 'var(--text-faint)' }}>● </span>{r.title}
                        </td>
                        {mainW > 420 ? <td>{r.actual}</td> : null}
                        {mainW > 420 ? <td className="bz-dim">{r.forecast}</td> : null}
                        <td className="bar" style={{ width: 130, minWidth: 110 }}><ScoreBar v={Math.round((r.z / 3) * 100)} /></td>
                      </TRow>
                  ))}</tbody>
                </table>
              ) : <div className="bz-note">{tb('No release recorded for this currency in the last 90 days.')}</div>}
            </div>
          </div>
        </div>
      )}
    </Panel>
  )
}

// ================================================================================================ regime
const REGIME_INFO = 'Which majors the current risk regime favours.\n'
  + 'The regime is the composite risk appetite of Positioning › Risk Sentiment (0–100). SIGNAL = average of its level ((value − 50) / 50) and its trend (change over a week and a month, / 20 points), −1 to +1.\n'
  + 'Each currency\'s sensitivity is measured, not assumed: the correlation of its strength (against the seven others, from the USD pairs\' daily closes) with the composite, on 5-day changes over the last year.\n'
  + 'SCORE = 100 × signal × sensitivity / the largest sensitivity. FAVOURED ≥ 15, HURT ≤ −15.'

function RegimeChart({ g, width, height }: { g: Regime; width: number; height: number }) {
  const n = g.composite.length
  const L = 24, R = 4, T = 4, B = 14
  const pw = Math.max(10, width - L - R), ph = Math.max(10, height - T - B)
  const x = (i: number) => L + (n > 1 ? (i / (n - 1)) * pw : 0)
  const y = (v: number) => T + ((100 - v) / 100) * ph
  let d = '', pen = false
  g.composite.forEach((v, i) => { if (!fin(v)) { pen = false; return } d += `${pen ? 'L' : 'M'}${x(i).toFixed(1)},${y(v).toFixed(1)}`; pen = true })
  return (
    <svg className="bz-chart" width={width} height={height}>
      <rect x={L} y={y(100)} width={pw} height={y(60) - y(100)} fill="var(--up)" opacity={0.07} />
      <rect x={L} y={y(40)} width={pw} height={y(0) - y(40)} fill="var(--down)" opacity={0.07} />
      {[0, 40, 60, 100].map((v) => <g key={v}><line x1={L} x2={L + pw} y1={y(v)} y2={y(v)} stroke="var(--grid)" strokeDasharray="2 3" /><text x={L - 4} y={y(v) + 3} textAnchor="end">{v}</text></g>)}
      {n ? <><text x={L} y={height - 2}>{day(g.dates[0])}</text><text x={L + pw} y={height - 2} textAnchor="end">{day(g.dates[n - 1])}</text></> : null}
      <path d={d} fill="none" stroke="var(--accent)" strokeWidth={1.6} />
    </svg>
  )
}
function regimeTip(r: RegimeRow): string {
  if (r.correlation == null) return tb('%1: no sensitivity measured yet.', r.ccy)
  return [
    tb('%1 · correlation with risk appetite %2', r.ccy, signed(r.correlation, 2)),
    fin(r.beta) ? tb('%1% of strength for +10 points of appetite (a year of 5-day changes)', signed(r.beta, 2)) : '',
    r.score != null ? tb('Score %1: %2', signed(r.score), tb(r.label)) : '',
  ].filter(Boolean).join('\n')
}

export function RegimeWidget({ w, h }: WidgetProps) {
  useThemeRevision()
  const active = usePageActive()
  const [g, setG] = useState<Regime | null>(null)
  const [err, setErr] = useState('')
  const load = (ttl?: number) => riskRegime(ttl).then((d) => { setG(d); setErr('') }).catch((e) => setErr(errText(e)))
  useEffect(() => { if (active) load() }, [active])
  useShownEvent('risk', () => load(24 * 3600))
  useInterval(() => load(), 30 * 60 * 1000)
  const rows = useMemo(() => [...(g?.rows ?? [])].sort((a, b) => (b.score ?? -999) - (a.score ?? -999)), [g])
  const zoneColor = g ? (g.zone <= 1 ? 'var(--down)' : g.zone >= 3 ? 'var(--up)' : 'var(--text-dim)') : 'var(--text-dim)'
  const arrow = g?.trend === 'RISING' ? '▲' : g?.trend === 'FALLING' ? '▼' : '▬'
  const chartH = Math.max(60, Math.min(140, Math.round((h - 300) * 0.5)))
  return (
    <Panel className="bz" title={tb('Risk regime')} info={tb(REGIME_INFO)}>
      {!g ? <div className="bz-err">{err || tb('Measuring the regime…')}</div> : (<>
        <div className="bz-regime">
          <span className="big">{fin(g.value) ? Math.round(g.value) : '—'}</span>
          <div className="meta">
            <span className="zone" style={{ color: zoneColor }}>{t('positioning', g.zoneLabel)} <span style={{ fontSize: 11 }}>{arrow} {g.trend ? tb(g.trend) : ''}</span></span>
            <span>{tb('1W %1 · 1M %2 · signal %3', fin(g.weekAgo) ? Math.round(g.weekAgo) : '—', fin(g.monthAgo) ? Math.round(g.monthAgo) : '—', signed(g.signal, 2))}</span>
          </div>
        </div>
        {h > 300 ? <RegimeChart g={g} width={w - 26} height={chartH} /> : null}
        {g.error ? <div className="bz-note warn">{t('positioning', g.error)}</div> : null}
        <div className="bz-scroll">
          <table className="bz-table">
            <thead><tr><th>{tb('CCY')}</th>{w >= 420 ? <th>{tb('SENSITIVITY')}</th> : null}<th style={{ textAlign: 'center' }}>{tb('REGIME BIAS')}</th>{w >= 360 ? <th /> : null}</tr></thead>
            <tbody>{rows.map((r) => (
              <TRow key={r.ccy} tip={regimeTip(r)}>
                  <td><Ccy ccy={r.ccy} /></td>
                  {w >= 420 ? <td className={signCls(r.correlation == null ? null : r.correlation * 100)}>{signed(r.correlation, 2)}</td> : null}
                  <td className="bar"><ScoreBar v={r.score} /></td>
                  {w >= 360 ? <td><Chip label={r.label} /></td> : null}
                </TRow>
            ))}</tbody>
          </table>
        </div>
        <div className="bz-note">{tb('Sensitivities from %1 five-day changes · hover a row for its reading', g.samples)}</div>
      </>)}
    </Panel>
  )
}

// ================================================================================================ trend
const TREND_INFO = 'How strongly each instrument trends, in units of its own volatility, from past daily closes only (the session under way is never used).\n'
  + 'For each horizon h (in trading days): RATIO = log return over h / (daily volatility × √h), capped at ±bound. The daily volatility is an EWMA of the daily returns (span set with the horizons).\n'
  + 'SCORE = 100 × the average of the capped ratios / bound, −100 to +100. BULLISH ≥ 15, BEARISH ≤ −15.\n'
  + 'ALIGNED when every horizon points the same way, MIXED when they diverge. For the bond yields, bullish means the yield rises.\n'
  + 'The horizons, the volatility span and the bound are in the settings (bias.trend.params).'
export const TREND_CATS: { label: string; cats: string[] }[] = [
  { label: 'ALL', cats: [] }, { label: 'FX', cats: ['Forex'] }, { label: 'INDICES', cats: ['Indices'] }, { label: 'COMMOD.', cats: ['Commodities'] },
  { label: 'STOCKS', cats: ['Stocks'] }, { label: 'CRYPTO', cats: ['Crypto'] }, { label: 'BONDS', cats: ['Bonds'] },
]

function trendTip(r: TrendRow, bound: number, vol: number): string {
  if (!r.read) return r.error ? tb('%1: %2', r.symbol, tb(r.error)) : tb('%1: reading its closes…', r.symbol)
  const x = r.read
  const lines = [
    tb('%1 · %2 · last close %3 (%4)', r.symbol, r.name, r.close != null ? r.close.toFixed(r.decimals) : '—', day(r.asOf)),
    tb('Daily volatility (EWMA %1): %2%', vol, x.dailyVolPct.toFixed(2)),
    ...x.horizons.map((hz) => tb('%1 days: %2% against ±%3% expected → %4%5', hz.days, signed(hz.changePct, 1), hz.volPct.toFixed(1), signed(hz.raw, 2),
      Math.abs(hz.raw) > bound ? tb(', capped at %1', signed(hz.ratio, 1)) : '')),
    tb('Score %1 = 100 × %2 / %3: %4, %5', signed(x.score), signed(x.mean, 2), bound, tb(x.label), tb(x.alignment === 'MIXED' ? 'horizons diverge' : 'horizons aligned')),
  ]
  return lines.join('\n')
}
function Align({ a }: { a: string }) {
  if (!a) return <span className="bz-dim">—</span>
  return a === 'MIXED' ? <span className="bz-chip flat">{tb('MIXED')}</span>
    : <span className={`bz-chip ${a === 'UP' ? 'up' : 'down'}`}>{tb('ALIGNED')} {a === 'UP' ? '▲' : '▼'}</span>
}

export function TrendWidget({ w }: WidgetProps) {
  useThemeRevision()
  const active = usePageActive()
  const [data, setData] = useState<Trend | null>(null)
  const [err, setErr] = useState('')
  const [cat, setCat] = useWidgetSetting<number>('category', 0)
  const [sel, send] = useLinkedRow('instrument')
  const timer = useRef(0)
  const load = (force = false) => biasTrend(force).then((d) => { setData(d); setErr('') }).catch((e) => setErr(errText(e)))
  useEffect(() => { if (active) load() }, [active])
  // the rows arrive one by one: read again at most every half second
  useShownEvent('bias.trend', () => { if (!timer.current) timer.current = window.setTimeout(() => { timer.current = 0; load() }, 500) })
  useEffect(() => () => clearTimeout(timer.current), [])
  useInterval(() => load(), 10 * 60 * 1000)
  const c = TREND_CATS[cat] ?? TREND_CATS[0]
  const rows = useMemo(() => (data?.rows ?? []).filter((r) => !c.cats.length || c.cats.includes(r.category))
    .sort((a, b) => (b.read?.score ?? -999) - (a.read?.score ?? -999)), [data, cat])
  const p = data?.params
  const bound = p?.bound ?? 2, vol = p?.volWindow ?? 60
  const hz = p?.horizons ?? []
  const showH = w >= 430, showAlign = w >= 340
  const lastDay = useMemo(() => (data?.rows ?? []).map((r) => r.asOf ?? '').reduce((a, b) => (b > a ? b : a), ''), [data])
  const total = data?.rows.length ?? 0, read = (data?.rows ?? []).filter((r) => r.read).length
  // the seven categories beside the title from 600 px, on their own line below it when narrower
  const pills = <PillBar variant="boxed" items={TREND_CATS.map((x) => tb(x.label))} current={cat} onChange={setCat} />
  const wide = w >= 600
  return (
    <Panel className="bz" title={tb('Trend')} info={tb(TREND_INFO)} right={wide ? pills : undefined}>
      {wide ? null : <div className="bz-pills">{pills}</div>}
      {!data ? <div className="bz-err">{err || tb('Reading the closes…')}</div> : (<>
        <div className="bz-scroll">
          <table className="bz-table">
            <thead><tr>
              <th>{tb('INSTRUMENT')}</th>
              {showH ? hz.map((h) => <th key={h}>{tb('%1D', h)}</th>) : null}
              <th style={{ textAlign: 'center' }}>{tb('TREND BIAS')}</th>
              {showAlign ? <th /> : null}
            </tr></thead>
            <tbody>{rows.map((r) => (
              <TRow key={r.symbol} tip={trendTip(r, bound, vol)} className={(send ? 'click' : '') + (sel === r.symbol ? ' sel' : '')}
                onClick={send ? () => send(r.symbol) : undefined}>
                <td><span className="bz-sym">{r.symbol}</span></td>
                {showH ? hz.map((h, i) => {
                  const x = r.read?.horizons[i]
                  return <td key={h} className={x ? signCls(x.ratio * 50) : 'bz-dim'}>{x ? signed(x.ratio, 2) : r.error ? '·' : '…'}</td>
                }) : null}
                <td className="bar">{r.read ? <ScoreBar v={r.read.score} /> : <span className="bz-dim">{r.error ? tb('no data') : '…'}</span>}</td>
                {showAlign ? <td>{r.read ? <Align a={r.read.alignment} /> : null}</td> : null}
              </TRow>
            ))}</tbody>
          </table>
        </div>
        <div className="bz-note">{data.pending > 0
          ? tb('Reading the closes: %1 of %2 instruments…', total - data.pending, total)
          : tb('%1 of %2 instruments read · closes up to %3 · horizons %4 days · EWMA %5 · cap ±%6', read, total, day(lastDay || null), hz.join(' / '), vol, bound)}</div>
      </>)}
    </Panel>
  )
}

// ================================================================================================ carry
const CARRY_INFO = 'What holding each instrument long earns or costs, in units of its volatility, from past data only.\n'
  + 'CARRY: for a pair, the 3-month rate of the base currency minus the quote\'s (OECD 3-month interbank, monthly; the central bank\'s policy rate from the BIS where the OECD series is missing or stale; CNH reads China\'s onshore rates). For the US yields, the curve\'s slope, 10-year minus 2-year (US Treasury): + favours holding the bond, that is against a rise of the yield shown.\n'
  + 'COMMODITIES: (first contract − second) / second, annualised by the months between them: + = backwardation (Databento daily bars of the two nearest contracts, with your own Databento key in Sources). The vol is the continuous future\'s.\n'
  + 'A monthly average counts from the first day of the next month plus a publication delay; a futures day from the next day.\n'
  + 'RATIO = carry / annualised realised volatility. Z = the ratio against its own last 3 years. SCORE = 100 × (weight × Z / bound + weight × RATIO / bound), each part capped at ±1, −100 to +100. BULLISH ≥ 15, BEARISH ≤ −15.\n'
  + 'Z alone compares the carry with its past (a high but steady carry reads near 0); the level keeps what it is now. Windows, bounds, weights and delays are in the settings (bias.carry.params).'
const CARRY_CATS: { label: string; cats: string[] }[] = [{ label: 'ALL', cats: [] }, { label: 'FX', cats: ['Forex'] }, { label: 'COMMOD.', cats: ['Commodities'] }, { label: 'BONDS', cats: ['Bonds'] }]
const NEEDS_KEY = 'Needs a Databento key (Sources).'

const legKind = (k: string) => (k === '3M' ? tb('3-month rate (OECD)') : k === 'POLICY' ? tb('policy rate (BIS)') : k === 'FUTURES' ? tb('first two contracts (Databento)') : tb('US curve 10Y − 2Y (Treasury)'))
const month = (iso: string | null) => (iso ? date(Date.parse(iso + 'T12:00:00Z'), { month: 'short', year: 'numeric' }) : '—')
function legLine(l: CarryLeg): string {
  const v = l.value != null ? `${l.value.toFixed(2)}%` : '—'
  if (l.kind === 'FUTURES') return tb('%1: %2 %3, annualised %4 (%5)', l.ccy, legKind(l.kind), l.note, v, day(l.period))
  return tb('%1: %2, %3 (%4)', l.ccy, legKind(l.kind), v, l.kind === '3M' ? month(l.period) : day(l.period)) + (l.note ? ` · ${tb(l.note)}` : '')
}
function carryTip(r: CarryRow, unit: string): string {
  if (!r.read) return [r.error ? tb('%1: %2', r.symbol, tb(r.error)) : tb('%1: reading its closes…', r.symbol), ...r.legs.map(legLine)].join('\n')
  const x = r.read
  return [
    tb('%1 · %2 · read at the close of %3', r.symbol, r.name, day(x.date)),
    ...r.legs.map(legLine),
    tb('Carry %1%2 a year · volatility %3%4 → ratio %5', signed(x.carry, 2), unit, x.vol.toFixed(2), unit, signed(x.ratio, 2)),
    x.z != null ? tb('Z %1 over %2 sessions (mean ratio %3)', signed(x.z, 2), x.zDays, signed(x.zMean, 2)) : tb('No Z yet: too little history'),
    tb('Score %1: Z part %2, level part %3 · a month ago %4', signed(x.score), x.zPart != null ? signed(x.zPart, 2) : '—', signed(x.levelPart, 2), signed(x.monthAgo)),
  ].join('\n')
}

export function CarryWidget({ w }: WidgetProps) {
  useThemeRevision()
  const active = usePageActive()
  const [data, setData] = useState<Carry | null>(null)
  const [err, setErr] = useState('')
  const [cat, setCat] = useWidgetSetting<number>('category', 0)
  const [sel, send] = useLinkedRow('instrument')
  const timer = useRef(0)
  const load = (force = false) => biasCarry(force).then((d) => { setData(d); setErr('') }).catch((e) => setErr(errText(e)))
  useEffect(() => { if (active) load() }, [active])
  useShownEvent('bias.carry', () => { if (!timer.current) timer.current = window.setTimeout(() => { timer.current = 0; load() }, 500) })
  // a key entered in Sources: read again at once (the commodities need Databento's)
  useShownEvent('sources', () => load(true))
  useEffect(() => () => clearTimeout(timer.current), [])
  useInterval(() => load(), 10 * 60 * 1000)
  const c = CARRY_CATS[cat] ?? CARRY_CATS[0]
  const rows = useMemo(() => (data?.rows ?? []).filter((r) => !c.cats.length || c.cats.includes(r.category))
    .sort((a, b) => (b.read?.score ?? -999) - (a.read?.score ?? -999)), [data, cat])
  const showNums = w >= 470, showZ = w >= 380
  const total = data?.rows.length ?? 0, read = (data?.rows ?? []).filter((r) => r.read).length
  const p = data?.params
  const noKey = (data?.rows ?? []).some((r) => r.error === NEEDS_KEY) && (cat === 0 || c.cats.includes('Commodities'))
  // the categories beside the title from 520 px, on their own line below it when narrower
  const pills = <PillBar variant="boxed" items={CARRY_CATS.map((x) => tb(x.label))} current={cat} onChange={setCat} />
  return (
    <Panel className="bz" title={tb('Carry')} info={tb(CARRY_INFO)} right={w >= 520 ? pills : undefined}>
      {w >= 520 ? null : <div className="bz-pills">{pills}</div>}
      {!data ? <div className="bz-err">{err || tb('Reading the rates and closes…')}</div> : (<>
        <div className="bz-scroll">
          <table className="bz-table">
            <thead><tr>
              <th>{tb('INSTRUMENT')}</th>
              {showNums ? <><th>{tb('CARRY')}</th><th>{tb('VOL')}</th><th>{tb('RATIO')}</th></> : null}
              {showZ ? <th>{tb('Z')}</th> : null}
              <th style={{ textAlign: 'center' }}>{tb('CARRY BIAS')}</th>
            </tr></thead>
            <tbody>{rows.map((r) => {
              const unit = r.category === 'Bonds' ? tb(' pt') : '%'
              const x = r.read
              return (
                <TRow key={r.symbol} tip={carryTip(r, unit)} className={(send ? 'click' : '') + (sel === r.symbol ? ' sel' : '')}
                  onClick={send ? () => send(r.symbol) : undefined}>
                  <td><span className="bz-sym">{r.symbol}</span></td>
                  {showNums ? <>
                    <td className={x ? signCls(x.carry * 10) : 'bz-dim'}>{x ? signed(x.carry, 2) : '·'}</td>
                    <td className="bz-dim">{x ? x.vol.toFixed(1) : '·'}</td>
                    <td className={x ? signCls(x.ratio * 50) : 'bz-dim'}>{x ? signed(x.ratio, 2) : '·'}</td>
                  </> : null}
                  {showZ ? <td className={x?.z != null ? signCls(x.z * 50) : 'bz-dim'}>{x?.z != null ? signed(x.z, 2) : '—'}</td> : null}
                  <td className="bar">{x ? <ScoreBar v={x.score} /> : <span className="bz-dim">{r.error ? tb('no data') : '…'}</span>}</td>
                </TRow>
              )
            })}</tbody>
          </table>
        </div>
        {noKey ? <div className="bz-note warn">{tb('The commodities need your own Databento key (databento.com, free credits on sign-up).')}{' '}
          <button className="bz-link" onClick={() => shellHooks.navigate('sources/sources')}>{tb('Open Sources')}</button></div> : null}
        <div className="bz-note">{data.pending > 0
          ? tb('Reading the rates and closes: %1 of %2 instruments…', total - data.pending, total)
          : tb('%1 of %2 instruments read · volatility %3 sessions · Z over %4 years · weights Z %5 / level %6',
            read, total, p?.volWindow ?? '—', p?.zYears ?? '—', p?.zWeight ?? '—', p?.levelWeight ?? '—')}</div>
      </>)}
    </Panel>
  )
}

// ================================================================================================ positioning
const POS_INFO = 'How crowded the speculators are in each instrument’s futures, from the CFTC’s weekly Commitments of Traders, read as a contrarian signal at the extremes only.\n'
  + 'SPECULATORS: Leveraged Funds (Traders in Financial Futures report) for the currencies, indices, bitcoin and VIX; Large Speculators (non-commercials, Legacy report) for the commodities.\n'
  + 'NET % = (long − short) / open interest. A USD/XXX pair reads the XXX contract reversed (long yen futures = short USD/JPY).\n'
  + 'Z = NET % against its last weeks (156 by default). SCORE = 0 while |Z| ≤ the threshold (1.5); beyond it, against the crowd: a saturated long gives a negative bias, a saturated short a positive one, growing with the excess to ±100 at |Z| = 3. BULLISH ≥ 15, BEARISH ≤ −15.\n'
  + '4W = change of NET % over 4 published weeks, points.\n'
  + 'A week holds Tuesday’s positions and is used only from its publication (Friday 15:30 New York, later after a holiday). Instruments without a CFTC contract of their own (crosses, stocks…) read “not available”.\n'
  + 'Window and thresholds are in the settings (bias.positioning.params).'
const POS_CATS: { label: string; cats: string[] }[] = [
  { label: 'ALL', cats: [] }, { label: 'FX', cats: ['Forex'] }, { label: 'INDICES', cats: ['Indices'] }, { label: 'COMMOD.', cats: ['Commodities'] }, { label: 'CRYPTO', cats: ['Crypto'] },
]
const NOT_AVAILABLE = 'Not available'
const kfmt = (v: number) => (Math.abs(v) >= 1000 ? `${signed(v / 1000, 1)}k` : signed(v))

function posTip(r: PositioningRow, p: PositioningParams | null | undefined): string {
  if (r.error === NOT_AVAILABLE) return tb('%1: no CFTC contract of its own, not available', r.symbol)
  const head = tb('%1 · %2 · %3 (%4)', r.symbol, r.name, r.contract, r.code)
  if (!r.read) return [head, r.error ? tb(r.error) : tb('reading the report…')].join('\n')
  const x = r.read
  return [
    head,
    tb('%1, positions of %2, published %3', tb(r.group), day(x.date), day(x.published)),
    tb('Net %1 contracts of %2 open → %3% of open interest', kfmt(x.net), num(x.oi, 0), signed(x.netPct * (r.reversed ? -1 : 1), 1)),
    ...(r.reversed ? [tb('Read reversed for %1: %2%', r.symbol, signed(x.netPct, 1))] : []),
    tb('Z over %1 weeks: %2 (threshold ±%3) · 4 weeks: %4 pts', x.weeks, signed(x.z, 2), p?.threshold ?? 1.5, signed(x.change4w, 1)),
    tb('Score %1: %2', signed(x.score), x.extreme ? tb('%1, against the crowd', tb(x.extreme)) : tb('inside the band, neutral')),
  ].join('\n')
}

export function PositioningWidget({ w }: WidgetProps) {
  useThemeRevision()
  const active = usePageActive()
  const [data, setData] = useState<Positioning | null>(null)
  const [err, setErr] = useState('')
  const [cat, setCat] = useWidgetSetting<number>('category', 0)
  const [sel, send] = useLinkedRow('instrument')
  const timer = useRef(0)
  const load = (force = false) => biasPositioning(force).then((d) => { setData(d); setErr('') }).catch((e) => setErr(errText(e)))
  useEffect(() => { if (active) load() }, [active])
  useShownEvent('bias.positioning', () => { if (!timer.current) timer.current = window.setTimeout(() => { timer.current = 0; load() }, 500) })
  useEffect(() => () => clearTimeout(timer.current), [])
  useInterval(() => load(), 10 * 60 * 1000)
  const c = POS_CATS[cat] ?? POS_CATS[0]
  // the instruments with a contract first (by score, then by how far out the z is), the others after
  const rows = useMemo(() => (data?.rows ?? []).filter((r) => !c.cats.length || c.cats.includes(r.category))
    .sort((a, b) => Number(a.error === NOT_AVAILABLE) - Number(b.error === NOT_AVAILABLE)
      || (b.read?.score ?? -999) - (a.read?.score ?? -999) || Math.abs(b.read?.z ?? 0) - Math.abs(a.read?.z ?? 0)), [data, cat])
  const p = data?.params
  const showNet = w >= 420, showChg = w >= 500, showZ = w >= 330
  const mapped = (data?.rows ?? []).filter((r) => r.error !== NOT_AVAILABLE)
  const read = mapped.filter((r) => r.read).length
  const lastWeek = mapped.map((r) => r.read?.date ?? '').reduce((a, b) => (b > a ? b : a), '')
  const pills = <PillBar variant="boxed" items={POS_CATS.map((x) => tb(x.label))} current={cat} onChange={setCat} />
  const wide = w >= 560
  return (
    <Panel className="bz" title={tb('Positioning')} info={tb(POS_INFO)} right={wide ? pills : undefined}>
      {wide ? null : <div className="bz-pills">{pills}</div>}
      {!data ? <div className="bz-err">{err || tb('Reading the CFTC reports…')}</div> : (<>
        <div className="bz-scroll">
          <table className="bz-table">
            <thead><tr>
              <th>{tb('INSTRUMENT')}</th>
              {showNet ? <th>{tb('NET %')}</th> : null}
              {showChg ? <th>{tb('4W')}</th> : null}
              {showZ ? <th>{tb('Z')}</th> : null}
              <th style={{ textAlign: 'center' }}>{tb('POSITIONING BIAS')}</th>
            </tr></thead>
            <tbody>{rows.map((r) => {
              const na = r.error === NOT_AVAILABLE, x = r.read
              const hot = x && Math.abs(x.z) > (p?.threshold ?? 1.5)
              return (
                <TRow key={r.symbol} tip={posTip(r, p)} className={(send ? 'click' : '') + (sel === r.symbol ? ' sel' : '')}
                  onClick={send ? () => send(r.symbol) : undefined}>
                  <td><span className={`bz-sym${na ? ' bz-dim' : ''}`}>{r.symbol}</span></td>
                  {showNet ? <td className={x ? signCls(x.netPct) : 'bz-dim'}>{x ? `${signed(x.netPct, 1)}%` : na ? '' : r.error ? '·' : '…'}</td> : null}
                  {showChg ? <td className={x ? signCls(x.change4w) : 'bz-dim'}>{x ? signed(x.change4w, 1) : ''}</td> : null}
                  {showZ ? <td className={hot ? (x!.z > 0 ? 'bz-up' : 'bz-down') : 'bz-dim'} style={hot ? { fontWeight: 700 } : undefined}>{x ? signed(x.z, 2) : ''}</td> : null}
                  <td className="bar">{x ? <ScoreBar v={x.score} />
                    : <span className="bz-dim">{na ? tb('not available') : r.error ? tb('no data') : '…'}</span>}</td>
                </TRow>
              )
            })}</tbody>
          </table>
        </div>
        <div className="bz-note">{data.pending > 0
          ? tb('Reading the CFTC reports: %1 contracts left…', data.pending)
          : tb('%1 of %2 instruments with a contract read · positions of %3 · z over %4 weeks · neutral inside ±%5', read, mapped.length, day(lastWeek || null), p?.window ?? 156, p?.threshold ?? 1.5)}</div>
      </>)}
    </Panel>
  )
}

// ================================================================================================ seasonality
const SEASON_INFO = 'A secondary bias of small weight: has the current calendar month, and the turn of the month that ends it, moved each instrument the same way in past years?\n'
  + 'MONTH: the month’s return in each of the last years (20, at least 10), the current year never included. TURN: from the close before the month’s last 3 sessions to the close of the next month’s 3rd session, only windows already over.\n'
  + 'For each: mean, median, share of positive years, t = mean / (standard deviation / √years).\n'
  + 'Significant only when |t| > 2 and at least 65% of the years went the same way; then its signal grows with t, full at t = 4. Otherwise neutral.\n'
  + 'SCORE = half the month’s signal + half the turn’s, capped at ±50: half the scale, the effect being weak. BULLISH ≥ 15, BEARISH ≤ −15.\n'
  + 'Commodities are left out: their history is a continuous future that jumps at each roll to the next contract, always in the same months, which would read as a seasonal effect.\n'
  + 'Depth, thresholds, cap, window and weights are in the settings (bias.seasonality.params).'
const MONTHS = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December']

function statLine(name: string, s: SeasonStat | null): string {
  if (!s) return tb('%1: too few years', name)
  return tb('%1 (%2 years, %3–%4): mean %5%, median %6%, %7% positive, t %8 → %9', name, s.n, s.first, s.last, signed(s.mean, 2), signed(s.median, 2),
    Math.round(s.positive * 100), signed(s.t, 2), s.significant ? tb('significant') : tb('not significant'))
}
const SEASON_NA = 'Not applicable: futures roll jumps'
function seasonTip(r: SeasonRow): string {
  if (r.error === SEASON_NA) return tb('%1: left out, its continuous futures jump at each roll to the next contract, always in the same months, which would read as a seasonal effect (settings: bias.seasonality.params, commodities)', r.symbol)
  if (!r.read) return r.error ? tb('%1: %2', r.symbol, tb(r.error)) : tb('%1: reading its closes…', r.symbol)
  const x = r.read, mo = tb(MONTHS[x.month - 1])
  return [
    tb('%1 · %2 · history from %3', r.symbol, r.name, r.since ? date(Date.parse(r.since + 'T12:00:00Z'), { month: 'short', year: 'numeric' }) : '—'),
    statLine(mo, x.monthStat),
    statLine(tb('Turn of %1', mo), x.turnStat),
    tb('Score %1 (cap ±%2): %3', signed(x.score), 50, tb(x.label)),
  ].join('\n')
}
function StatCell({ s }: { s: SeasonStat | null | undefined }) {
  if (!s) return <td className="bz-dim">·</td>
  return <td className={s.significant ? signCls(s.mean * 10) : 'bz-dim'} style={s.significant ? { fontWeight: 700 } : undefined}>
    {signed(s.mean, 2)}% <span className="bz-dim">{Math.round(s.positive * 100)}% t{signed(s.t, 1)}</span></td>
}

export function SeasonBiasWidget({ w }: WidgetProps) {
  useThemeRevision()
  const active = usePageActive()
  const [data, setData] = useState<Seasonal | null>(null)
  const [err, setErr] = useState('')
  const [cat, setCat] = useWidgetSetting<number>('category', 0)
  const [sel, send] = useLinkedRow('instrument')
  const timer = useRef(0)
  const load = (force = false) => biasSeasonality(force).then((d) => { setData(d); setErr('') }).catch((e) => setErr(errText(e)))
  useEffect(() => { if (active) load() }, [active])
  useShownEvent('bias.seasonality', () => { if (!timer.current) timer.current = window.setTimeout(() => { timer.current = 0; load() }, 500) })
  useEffect(() => () => clearTimeout(timer.current), [])
  useInterval(() => load(), 30 * 60 * 1000)
  const c = TREND_CATS[cat] ?? TREND_CATS[0]
  // significant first: by score, then by the month's |t|
  const rows = useMemo(() => (data?.rows ?? []).filter((r) => !c.cats.length || c.cats.includes(r.category))
    .sort((a, b) => Number(a.error === SEASON_NA) - Number(b.error === SEASON_NA) || Math.abs(b.read?.score ?? -1) - Math.abs(a.read?.score ?? -1) || (b.read?.score ?? -999) - (a.read?.score ?? -999)
      || Math.abs(b.read?.monthStat?.t ?? 0) - Math.abs(a.read?.monthStat?.t ?? 0)), [data, cat])
  const p = data?.params
  const month = data?.rows.find((r) => r.read)?.read?.month
  const showStats = w >= 470, showYears = w >= 560
  const total = (data?.rows ?? []).filter((r) => r.error !== SEASON_NA).length, read = (data?.rows ?? []).filter((r) => r.read).length
  const signif = (data?.rows ?? []).filter((r) => r.read && r.read.score !== 0).length
  const pills = <PillBar variant="boxed" items={TREND_CATS.map((x) => tb(x.label))} current={cat} onChange={setCat} />
  const wide = w >= 600
  return (
    <Panel className="bz" title={tb('Seasonality')} info={tb(SEASON_INFO)} right={wide ? pills : undefined}>
      {wide ? null : <div className="bz-pills">{pills}</div>}
      {!data ? <div className="bz-err">{err || tb('Reading the closes…')}</div> : (<>
        <div className="bz-scroll">
          <table className="bz-table">
            <thead><tr>
              <th>{tb('INSTRUMENT')}</th>
              {showStats ? <th>{month ? tb(MONTHS[month - 1]).toUpperCase() : tb('MONTH')}</th> : null}
              {showStats ? <th>{tb('TURN')}</th> : null}
              {showYears ? <th>{tb('YEARS')}</th> : null}
              <th style={{ textAlign: 'center' }}>{tb('SEASONAL BIAS')}</th>
            </tr></thead>
            <tbody>{rows.map((r) => (
              <TRow key={r.symbol} tip={seasonTip(r)} className={(send ? 'click' : '') + (sel === r.symbol ? ' sel' : '')}
                onClick={send ? () => send(r.symbol) : undefined}>
                <td><span className="bz-sym">{r.symbol}</span></td>
                {showStats ? <StatCell s={r.read?.monthStat} /> : null}
                {showStats ? <StatCell s={r.read?.turnStat} /> : null}
                {showYears ? <td className="bz-dim">{r.read?.monthStat?.n ?? '·'}</td> : null}
                <td className="bar">{r.read ? <ScoreBar v={r.read.score} /> : <span className="bz-dim">{r.error === SEASON_NA ? tb('not applicable') : r.error ? tb('no data') : '…'}</span>}</td>
              </TRow>
            ))}</tbody>
          </table>
        </div>
        <div className="bz-note">{data.pending > 0
          ? tb('Reading the closes: %1 of %2 instruments…', total - data.pending, total)
          : tb('%1 of %2 instruments read · %3 significant · %4 years, at least %5 · |t| > %6 and %7% of years · cap ±%8', read, total, signif, p?.years ?? 20, p?.minYears ?? 10, p?.tMin ?? 2, Math.round((p?.agree ?? 0.65) * 100), p?.cap ?? 50)}</div>
      </>)}
    </Panel>
  )
}
