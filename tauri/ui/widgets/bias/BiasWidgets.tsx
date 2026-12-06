// The Bias widgets (category "bias", registered in ./index.ts): economic biases that exist only as widgets.
//   MonetaryWidget   the banks' monetary bias (implied path to 6 months, its repricing) and the pairs' rate differential
//   SurpriseWidget   the currencies' economic surprise index (recorded releases vs forecasts, decayed over 30 days)
//   RegimeWidget     the risk regime and which majors it favours (each one's measured sensitivity)
// The rules are in crates/dw-economy/src/bias.rs and crates/dw-positioning/src/regime.rs; the ⓘ of each widget and
// the rows' tooltips say them. Texts: context "bias".
import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { t } from '../../core/i18n'
import { get, set } from '../../core/settings'
import { usePageActive, useInterval, useShownEvent } from '../../core/page'
import { currencyColor, useThemeRevision } from '../../core/theme'
import { date } from '../../core/format'
import { Panel, PillBar, TipBox, Flag } from '../../kit'
import { biasMonetary, biasSurprise, type Monetary, type MonetaryRow, type PairRow, type Surprise, type SurpriseRow, type Release } from '../../api/bias'
import { banksSetActive } from '../../api/centralbanks'
import { riskRegime, type Regime, type RegimeRow } from '../../api/positioning'
import { useWidgetOwner, type WidgetProps } from '../registry'
import './bias.css'

const tb = (s: string, ...a: unknown[]) => t('bias', s, ...a)
const fin = (v: number | null | undefined): v is number => v != null && Number.isFinite(v)
const signed = (v: number | null | undefined, d = 0) => {
  if (!fin(v)) return '—'
  const r = Number(v.toFixed(d))   // −0.3 shown as 0, not −0
  return `${r > 0 ? '+' : r < 0 ? '−' : ''}${Math.abs(r).toFixed(d)}`
}
const day = (iso: string | null | undefined) => (iso ? date(Date.parse(iso.length === 10 ? iso + 'T12:00:00Z' : iso), { day: '2-digit', month: 'short' }) : '—')
const signCls = (v: number | null | undefined) => (!fin(v) || Math.abs(v) < 0.5 ? 'bz-dim' : v > 0 ? 'bz-up' : 'bz-down')
const errText = (e: any) => String(e?.message ?? e)

/** A score −100 … +100 as a bar from the middle, with its number. */
function ScoreBar({ v }: { v: number | null | undefined }) {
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
function Chip({ label }: { label: string }) {
  if (!label) return <span className="bz-dim">—</span>
  return <span className={`bz-chip ${UP.has(label) ? 'up' : DOWN.has(label) ? 'down' : 'flat'}`}>{tb(label)}</span>
}
/** A table row with the app's tooltip (the kit's Tip wraps in a span, which a tbody can't hold). */
function TRow({ tip, className, onClick, children }: { tip: string; className?: string; onClick?: () => void; children: ReactNode }) {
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
function Ccy({ ccy, extra }: { ccy: string; extra?: string }) {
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
