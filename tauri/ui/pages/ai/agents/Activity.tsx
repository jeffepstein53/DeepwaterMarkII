// AI › Agents, beside an environment's conversation (the Qt app's pages/ai/AgentActivity): what its agent is doing, in
// small. From the top: what it does at this moment (the tool it calls and for how long, or that it writes / waits), its ML
// trainings as a stack of tiles (name, data, progress and stage, the trainer's live curve while it runs, then the ML page's
// result chart, small — MlMiniChart, exported by the ML half from pages/ai/ml/charts.tsx —, its result or why it failed,
// STOP while it runs; ‹ › or ← → go back and forth), and its last tool calls. Reads the ML half's "ml.runs" / "ml.run" /
// "ml.stop" and its event "ml" (guarded: without them, the trainings say so).
import { useEffect, useMemo, useRef, useState, type ComponentType } from 'react'
import { call } from '../../../core/ipc'
import { useEvent, useInterval } from '../../../core/page'
import { useCanvas } from '../../../core/canvas'
import { alpha, font, pal } from '../../../core/theme'
import { locale } from '../../../core/i18n'
import type { ChatView } from '../../../api/ai'
import { tr } from '../common'

// the ML half's result chart, when its module is there (a glob: nothing to import before the two halves merge)
const mlCharts = import.meta.glob('../ml/charts.tsx')
let MiniChart: ComponentType<{ run: any; compact?: boolean }> | null = null
let miniLoad: Promise<void> | null = null
function useMiniChart(): ComponentType<{ run: any; compact?: boolean }> | null {
  const [c, setC] = useState(() => MiniChart)
  useEffect(() => {
    if (MiniChart) return
    const l = mlCharts['../ml/charts.tsx']
    if (!l) return
    miniLoad ??= l().then((m: any) => { MiniChart = m.MlMiniChart ?? null })
    miniLoad.then(() => setC(() => MiniChart)).catch(() => {})
  }, [])
  return c
}

/** What a tool call does, in a few words (the tool's own name for the ones not listed). */
const LABELS: Record<string, string> = {
  ml_status: 'checks the ML environment', ml_methods: 'reads the ML methods', ml_datasets: 'lists the data sets', ml_load_dataset: 'builds a data set',
  ml_read_dataset: 'reads a data set', ml_train: 'starts a training', ml_runs: 'lists the trainings', ml_run: "reads a training's result",
  ml_run_rows: "reads a training's predictions", ml_compare: 'compares trainings', bt_indicators: 'reads the indicators', bt_run: 'backtests a strategy',
  bt_quant_checks: 'runs the quant checks', bt_trials: 'reads its past backtests', get_quotes: 'reads live prices', get_price_history: 'reads past prices',
  get_economic_calendar: 'reads the calendar', get_news: 'reads the news', get_squawk: 'reads the squawk', get_macro_data: 'reads macro data',
  get_central_banks: 'reads the central banks', get_cot: 'reads the COT positions', get_retail_sentiment: 'reads retail sentiment',
  get_risk_sentiment: 'reads risk sentiment', get_bank_forecasts: 'reads bank forecasts', get_bank_research: 'reads bank research',
  get_market_hours: 'reads market hours', get_technical_read: 'reads the technical picture', get_liquidity_pools: 'reads liquidity pools',
  get_seasonality: 'reads seasonality', get_fundamental_scores: 'reads fundamental scores', get_macro_chains: 'reads macro chains',
  get_macro_facts: 'reads macro facts', get_technical_coverage: 'reads what technical data exists', get_technical_data: 'reads technical data',
  get_footprint: 'reads the footprint', get_order_book: 'reads the order book', get_open_interest: 'reads the open interest', get_track_record: 'reads the track record',
}
export const toolLabel = (name: string) => (LABELS[name] ? tr(LABELS[name]) : name)

export interface MlRun {
  id: string; name: string; state: string; by: string; job: any; dataset: string; pct: number; stage: string; curve: string
  points: { x: number; values: Record<string, number | null> }[]; result: any; error: string; created: number
}
const stateOf = (s: unknown) => String(s ?? '').toLowerCase()
function normRun(r: any): MlRun {
  const created = typeof r.created === 'number' ? (r.created > 1e12 ? r.created : r.created * 1000) : Date.parse(r.created ?? '') || 0
  return { id: r.id ?? '', name: r.name ?? r.id ?? '', state: stateOf(r.state), by: r.by ?? '', job: r.job ?? {}, dataset: r.dataset ?? '', pct: Number(r.pct ?? r.progress ?? 0),
    stage: r.stage ?? '', curve: r.curve ?? '', points: r.points ?? [], result: r.result ?? {}, error: r.error ?? '', created }
}
/** The trainings this environment's agent started, newest first. */
export function useAgentRuns(env: number): [MlRun[], boolean] {
  const [runs, setRuns] = useState<MlRun[]>([])
  const [ok, setOk] = useState(true)
  const load = () => call<any>('ml.runs', {}).then((v) => {
    const list: any[] = Array.isArray(v) ? v : v?.runs ?? []
    const mine = `environment ${env + 1} · `
    setRuns(list.map(normRun).filter((r) => r.by.startsWith(mine)).sort((a, b) => b.created - a.created))
    setOk(true)
  }).catch(() => setOk(false))
  useEffect(() => { load() }, [env])
  useEvent('ml', () => load())
  return [runs, ok]
}

const stageLabel = (s: string) => {
  let m = /^cv (\d+)\/(\d+)$/.exec(s); if (m) return tr('cross-validation %1/%2', m[1], m[2])
  m = /^epoch (\d+)\/(\d+) · loss (\S+)$/.exec(s); if (m) return tr('epoch %1/%2 · loss %3', m[1], m[2], m[3])
  m = /^episode (\d+)\/(\d+) · train (\S+)$/.exec(s); if (m) return tr('episode %1/%2 · train %3', m[1], m[2], m[3])
  const w: Record<string, string> = { load: 'loading the data', prepare: 'preparing', fit: 'fitting', evaluate: 'evaluating', save: 'saving', done: 'done', embed: 'embedding', probe: 'probing', measure: 'measuring', compare: 'comparing' }
  return w[s] ? tr(w[s]) : s
}
const familyLabel = (f: string) => ({ unsupervised: tr('unsupervised'), semi_supervised: tr('semi-supervised'), self_supervised: tr('self-supervised'), reinforcement: tr('reinforcement') } as Record<string, string>)[f] ?? tr('supervised')
const pctL = (v: unknown) => (typeof v === 'number' && Number.isFinite(v) ? (v * 100).toLocaleString(locale(), { minimumFractionDigits: 1, maximumFractionDigits: 1 }) + ' %' : '—')
const decL = (v: unknown, d = 4) => (typeof v === 'number' && Number.isFinite(v) ? (Math.abs(v) < 0.5 * Math.pow(10, -d) ? 0 : v).toLocaleString(locale(), { minimumFractionDigits: d, maximumFractionDigits: d }) : '—')
function resultText(r: MlRun): string {
  const res = r.result ?? {}
  const fam = res.family ?? r.job?.family
  if (fam === 'reinforcement') return tr('Test: return %1 · buy & hold %2', pctL(res.test?.total_return), pctL(res.benchmarks?.buy_hold?.total_return))
  if (fam === 'unsupervised') {
    if (res.kind === 'clustering') return tr('%1 groups · silhouette %2', (res.groups ?? []).length, decL(res.quality?.silhouette, 2))
    if (res.kind === 'anomaly') return tr('%1 of the rows unusual', pctL(res.anomaly_share))
    return tr('Reduced to %1 axes', (res.components ?? []).length)
  }
  if (fam === 'self_supervised') {
    const h = res.history ?? []
    return h.length ? tr('Loss %1 → %2', decL(h[0]?.train, 3), decL(h[h.length - 1]?.train, 3)) : tr('Done')
  }
  if (res.task === 'classification') return tr('Test: balanced accuracy %1 · no skill %2', pctL(res.test?.balanced_accuracy), pctL(res.baseline?.balanced_accuracy))
  return tr('Test: error (MAE) %1 · no skill %2', decL(res.test?.mae), decL(res.baseline?.mae))
}
const clockText = (secs: number) => (secs >= 3600 ? `${Math.floor(secs / 3600)}:${String(Math.floor(secs / 60) % 60).padStart(2, '0')}:${String(secs % 60).padStart(2, '0')}` : `${Math.floor(secs / 60)}:${String(secs % 60).padStart(2, '0')}`)
const stateName = (s: string) => ({ running: tr('RUNNING'), done: tr('DONE'), failed: tr('FAILED'), stopped: tr('STOPPED') } as Record<string, string>)[s] ?? s.toUpperCase()

function Curve({ run }: { run: MlRun }) {
  const ref = useCanvas((g, w, h) => {
    const p = pal()
    const info: Record<string, [string, string, boolean]> = {
      cv_mae: [tr('Error of each validation fold (MAE)'), tr('CV fold'), false], cv_balanced_accuracy: [tr('Balanced accuracy of each validation fold'), tr('CV fold'), true],
      loss: [tr('Loss of each epoch'), tr('epoch'), false], return: [tr('Return of each episode'), tr('episode'), true],
    }
    const [title, axis, percent] = info[run.curve] ?? [run.curve, '', false]
    const order = ['train', 'valid', 'test', 'fold']
    const keys: string[] = []
    let x0 = Infinity, x1 = -Infinity, y0 = Infinity, y1 = -Infinity
    for (const pt of run.points) {
      x0 = Math.min(x0, pt.x); x1 = Math.max(x1, pt.x)
      for (const [k, v] of Object.entries(pt.values ?? {})) { if (!keys.includes(k)) keys.push(k); if (typeof v === 'number') { y0 = Math.min(y0, v); y1 = Math.max(y1, v) } }
    }
    keys.sort((a, b) => (order.indexOf(a) < 0 ? 99 : order.indexOf(a)) - (order.indexOf(b) < 0 ? 99 : order.indexOf(b)))
    g.font = font.sans(11); g.fillStyle = p.textDim; g.textBaseline = 'middle'; g.fillText(title, 0, 8)
    const pr = { x: 0, y: 22, w, h: h - 38 }
    g.strokeStyle = p.border; g.fillStyle = p.panelAlt; g.fillRect(pr.x, pr.y, pr.w, pr.h); g.strokeRect(pr.x + 0.5, pr.y + 0.5, pr.w - 1, pr.h - 1)
    if (!Number.isFinite(y0)) return
    if (y1 - y0 < 1e-12) { y0 -= 0.5 * Math.max(Math.abs(y0), 1e-6); y1 += 0.5 * Math.max(Math.abs(y1), 1e-6) }
    const pad = (y1 - y0) * 0.08; y0 -= pad; y1 += pad
    const ix = pr.x + 6, iy = pr.y + 6, iw = pr.w - 12, ih = pr.h - 12
    const X = (x: number) => (x1 > x0 ? ix + ((x - x0) / (x1 - x0)) * iw : ix + iw / 2)
    const Y = (y: number) => iy + ih - ((y - y0) / (y1 - y0)) * ih
    if (percent && y0 < 0 && y1 > 0) { g.strokeStyle = p.grid; g.setLineDash([4, 4]); g.beginPath(); g.moveTo(ix, Y(0)); g.lineTo(ix + iw, Y(0)); g.stroke(); g.setLineDash([]) }
    const colors = [p.up, p.accentText, p.warn, p.down]
    keys.forEach((k, ki) => {
      g.strokeStyle = colors[ki % 4]; g.lineWidth = 1.6; g.beginPath()
      let open = false, last: [number, number] | null = null
      for (const pt of run.points) {
        const v = pt.values?.[k]
        if (typeof v !== 'number') { open = false; continue }
        const q: [number, number] = [X(pt.x), Y(v)]
        if (open) g.lineTo(q[0], q[1]); else { g.moveTo(q[0], q[1]); open = true }
        last = q
      }
      g.stroke()
      if (last) { g.fillStyle = colors[ki % 4]; g.beginPath(); g.arc(last[0], last[1], 2.5, 0, Math.PI * 2); g.fill() }
    })
    const fmt = (v: number) => (percent ? pctL(v) : decL(v, Math.abs(y1 - y0) < 0.1 ? 4 : 2))
    g.font = font.mono(9); g.fillStyle = p.textMute; g.textBaseline = 'top'
    g.fillText(fmt(y1), pr.x + 4, pr.y + 2); g.textBaseline = 'bottom'; g.fillText(fmt(y0), pr.x + 4, pr.y + pr.h - 1)
    g.textBaseline = 'middle'; g.fillText(`${axis} ${x1}`, 0, h - 8)
    if (keys.length > 1) {
      let lx = w
      for (let k = keys.length - 1; k >= 0; k--) {
        const label = ({ train: tr('train'), valid: tr('validation'), test: tr('test'), fold: tr('CV fold') } as Record<string, string>)[keys[k]] ?? keys[k]
        const tw = g.measureText(label).width
        g.fillStyle = p.textDim; g.textAlign = 'right'; g.fillText(label, lx, h - 8); g.textAlign = 'left'
        g.fillStyle = colors[k % 4]; g.fillRect(lx - tw - 12, h - 9, 8, 2)
        lx -= tw + 20
      }
    }
  }, [run])
  return <canvas ref={ref} style={{ width: '100%', height: 132, display: 'block' }} />
}

function Tile({ run, Mini }: { run: MlRun; Mini: ComponentType<{ run: any; compact?: boolean }> | null }) {
  const [full, setFull] = useState<MlRun>(run)
  useEffect(() => { setFull(run); call<any>('ml.run', { id: run.id }).then((r) => r && setFull(normRun({ ...run, ...(r.run ?? r) }))).catch(() => {}) }, [run.id, run.state, run.pct, run.stage])
  const r = full
  const p = pal()
  const running = r.state === 'running', done = r.state === 'done'
  const sub = `${familyLabel(r.job?.family)} · ${r.job?.algorithm ?? ''} · ${r.dataset}`
  const out = done ? resultText(r) : !running ? (r.error ?? '').split('\n').slice(0, 2).join('\n') : ''
  const created = new Date(r.created)
  const when = running ? tr('running for %1', clockText(Math.max(0, Math.floor((Date.now() - r.created) / 1000))))
    : tr('started at %1', created.toDateString() === new Date().toDateString() ? created.toTimeString().slice(0, 5) : created.toLocaleString(locale(), { day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit' }))
  return (
    <div style={{ padding: 10, display: 'flex', flexDirection: 'column', gap: 4 }}>
      <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
        <span style={{ font: `600 12px var(--sans)`, color: p.text, flex: 1, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{r.name}</span>
        <span style={{ font: '700 9px var(--mono)', letterSpacing: 1.2, color: running ? p.up : done ? p.textDim : r.state === 'failed' ? p.down : p.warn }}>{stateName(r.state)}</span>
      </div>
      <span style={{ font: '9px var(--mono)', color: p.textDim, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap', marginBottom: 6 }}>{sub}</span>
      {running || done ? <>
        <div style={{ height: 6, borderRadius: 3, background: p.panelAlt }}><div style={{ height: 6, borderRadius: 3, background: p.up, width: `${Math.max(done ? 100 : 0, Math.min(100, r.pct))}%`, minWidth: r.pct > 0 ? 6 : 0 }} /></div>
        <div style={{ display: 'flex', font: '10px var(--mono)', marginTop: 4, marginBottom: 6 }}>
          <span style={{ color: p.textDim, flex: 1, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{done ? tr('done') : stageLabel(r.stage)}</span>
          <span style={{ color: p.text }}>{Math.round(done ? 100 : r.pct)} %</span>
        </div>
      </> : null}
      {done && Mini ? <div style={{ minHeight: 130 }}><Mini run={r} compact /></div> : r.points.length ? <Curve run={r} /> : null}
      {out ? <div style={{ font: '12px var(--sans)', color: done ? p.text : r.state === 'failed' ? p.down : p.warn, whiteSpace: 'pre-wrap', margin: '4px 0' }}>{out}</div> : null}
      <div style={{ display: 'flex', alignItems: 'center', height: 22 }}>
        <span style={{ font: '9px var(--mono)', color: p.textMute, flex: 1 }}>{when}</span>
        {running ? <button className="ai-btn danger" style={{ color: 'var(--down)', borderColor: 'color-mix(in srgb, var(--down) 59%, transparent)', fontSize: 9, padding: '2px 8px' }}
          title={tr('Stop this training')} onClick={() => call('ml.stop', { id: r.id }).catch(() => {})}>{tr('STOP')}</button> : null}
      </div>
    </div>
  )
}

/** The trainings stack (the constellation's TRAINING node uses it alone). */
export function Trainings({ env, hasMl, only }: { env: number; hasMl: boolean; only?: boolean }) {
  const [runs, ok] = useAgentRuns(env)
  const [pos, setPos] = useState(0)
  const newest = useRef('')
  const [slide, setSlide] = useState<'in' | 'back' | ''>('')
  const Mini = useMiniChart()
  useEffect(() => {
    const id = runs[0]?.id ?? ''
    if (id && id !== newest.current) { const first = !newest.current; newest.current = id; setPos(0); if (!first) setSlide('in') }
  }, [runs])
  const n = runs.length
  const p = Math.min(pos, Math.max(0, n - 1))
  const go = (step: number) => { const to = Math.max(0, Math.min(n - 1, p + step)); if (to !== p) { setPos(to); setSlide(step < 0 ? 'in' : 'back') } }
  const r = runs[p]
  const training = runs[0]?.state === 'running'
  const under = Math.min(2, n - 1 - p)
  return (
    <div tabIndex={0} onKeyDown={(e) => { if (e.key === 'ArrowLeft') go(1); if (e.key === 'ArrowRight') go(-1) }} style={{ outline: 'none' }}>
      <div className="act-sec">
        <span>{only ? (training ? tr('TRAINING NOW') : tr('ITS TRAININGS')) : tr('ML TRAININGS')}</span>
        {n > 0 ? <span className="act-nav">
          <b className={p + 1 < n ? 'on' : ''} onClick={() => go(1)}>‹</b><i>{`${n - p} / ${n}`}</i><b className={p > 0 ? 'on' : ''} onClick={() => go(-1)}>›</b>
        </span> : null}
      </div>
      {!r ? <div className="act-empty">{hasMl ? tr('No training started by this agent yet. Its trainings show here as they run.') : tr('Tick “Machine learning” to let this agent train models: its trainings show here as they run.')}</div>
        : <div className="act-stack" style={{ paddingBottom: 4 * under }}>
          {Array.from({ length: under }, (_, k) => <div key={k} className="act-edge" style={{ left: 6 * (under - k), right: 6 * (under - k), transform: `translateY(${4 * (under - k)}px)`, opacity: (200 - 50 * (under - k)) / 255 }} />)}
          <div key={r.id} className={'act-tile' + (slide ? ' s-' + slide : '')} onAnimationEnd={() => setSlide('')}><Tile run={r} Mini={Mini} /></div>
        </div>}
    </div>
  )
}

export default function Activity({ env, view, hasMl, width }: { env: number; view: ChatView | null; hasMl: boolean; width: number }) {
  const [, setTick] = useState(0)
  const busy = !!view && (!!view.activeTool || view.state === 'Busy' || view.state === 'Starting')
  useInterval(() => setTick((x) => x + 1), busy ? 500 : null)
  const p = pal()
  let now = '', chip = '', chipColor = p.textMute, nowColor = p.text
  const tool = view?.activeTool
  const waited = tool && view?.activeSince ? Math.floor((Date.now() - view.activeSince) / 1000) : 0
  if (tool) { now = toolLabel(tool.name); chip = tr('TOOL'); chipColor = p.accentText; nowColor = p.accentText }
  else if (view?.state === 'Busy') {
    const t = view.messages.length ? view.messages[view.messages.length - 1].text : ''
    const thinking = t.lastIndexOf('<think>') > t.lastIndexOf('</think>')
    now = thinking ? tr('thinking…') : tr('writing its answer…'); chip = thinking ? tr('THINKING') : tr('WRITING'); chipColor = p.up
  } else if (view?.state === 'Starting') { now = tr('loading its model…'); chip = tr('STARTING'); chipColor = p.warn }
  else if (view?.state === 'Failed') { now = tr('stopped on an error'); chip = tr('ERROR'); chipColor = p.down; nowColor = p.down }
  else { now = tr('waiting for your question'); chip = tr('IDLE'); nowColor = p.textDim }
  const actions = useMemo(() => (view?.messages ?? []).filter((m) => m.role === 'tool' && m.call?.name !== '—').reverse(), [view])
  return (
    <div className="act" style={{ width }}>
      <div className="act-head">
        <span className="act-title">{tr('ACTIVITY')}</span>
        <span className="act-chip" style={{ color: chipColor, borderColor: alpha(chipColor, 130), background: alpha(chipColor, 28) }}>{'● ' + chip}</span>
      </div>
      <div className="act-sec"><span>{tr('NOW')}</span></div>
      <div className="act-now"><span style={{ color: nowColor }}>{now}</span>{tool ? <i>{clockText(waited)}</i> : null}</div>
      <Trainings env={env} hasMl={hasMl} />
      <div className="act-sec"><span>{tr('LAST ACTIONS')}</span></div>
      <div className="act-list">
        {actions.length ? actions.map((m) => (
          <div key={m.index} className="act-line">
            <b style={{ color: m.ok ? p.up : p.down }}>{m.ok ? '✓' : '✕'}</b>
            <span style={{ color: m.ok ? p.textDim : p.down }}>{toolLabel(m.call?.name ?? '')}</span>
            <i>{new Date(m.atMs).toTimeString().slice(0, 8)}</i>
          </div>
        )) : <div className="act-empty" style={{ margin: 0 }}>{tr('None yet.')}</div>}
      </div>
    </div>
  )
}
