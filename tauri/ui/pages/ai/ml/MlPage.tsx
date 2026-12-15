// AI › ML (the Qt app's src/pages/ai/MlPage.cpp): build and train machine-learning models on Deepwater's data or a CSV
// file of the user's. Top: the Python environment (install / state) and the five families of learning. Then DATA (source,
// target, features) | MODEL (algorithm, parameters, validation, TRAIN) | RUNS (list with tick boxes, COMPARE, results).
// Phones (width < 1210) and short windows (height < 420): one column at a time, picked in a DATA | MODEL | RUNS bar.
// Test hooks: DW_ML_INSTALL=1 | torch (installs without asking), DW_ML_FAMILY=<0..4>, DW_ML_LOAD="prices:EURUSD:1d" |
// "macro:us" | "cot:EUR" | "csv:/path.csv" | "technical-data:BINANCE:BTCUSDT:1h[:rows[:of]]" (loads at once),
// DW_ML_TRAIN="<algorithm>:<target or ->:<transform>:<horizon>" (after DW_ML_LOAD: trains once loaded), DW_ML_RUN=<row>
// (selects a run), DW_ML_COMPARE=similar | <rows> (after DW_ML_RUN), DW_ML_COMPARE_SCROLL=<px>, DW_ML_COMPARE_OPEN=1,
// DW_ML_SECTION=<0..2> (phones: the column shown), DW_ML_PICK="<symbol>" | "<prices|macro|cot|csv|technical-data>:<key>[:<1d|1wk|1h>]"
// (3 s after opening: that market picked as a click would, TRAIN tried at once (it must be refused: the data is not there
// yet), then trained once loaded with DW_ML_TRAIN's algorithm; "ml-pick: …" lines on stderr), DW_ML_UNTICK=<column> (with
// DW_ML_PICK: that feature unticked before the switch; it must stay unticked after it).
import { useEffect, useMemo, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import './ml.css'
import { call, inTauri, openPath, stagePickedCsv } from '../../../core/ipc'
import { mobileOs } from '../../../core/touch'
import { lang } from '../../../core/i18n'
import { hook, useEvent, usePageActive } from '../../../core/page'
import { get, set } from '../../../core/settings'
import { pal } from '../../../core/theme'
import { Panel, PillBar } from '../../../kit'
import {
  mlAlgos, mlBuild, mlCancelInstall, mlCompare, mlEnvironment, mlInstall, mlRefreshEnvironment, mlRemove, mlRun, mlRuns, mlSimilar, mlSources, mlStart, mlStop,
  type Algo, type Dataset, type EnvView, type MlEvent, type Report, type Run, type Sources, type SourceId,
} from '../../../api/ml'
import { Btn, comboWidth, FAMILIES, Micro, Select, Spin, T, transforms } from './common'
import { RunList } from './RunList'
import { RunView } from './RunView'
import { CompareView } from './CompareView'

const SOURCES: SourceId[] = ['prices', 'macro', 'cot', 'csv', 'technical-data']
const INTERVALS = ['1d', '1wk', '1h']
const ROW_CHOICES = [50000, 200000, 500000, 1000000]
type Mode = 'desktop' | 'phone' | 'short'
interface Sel { source: number; key: string; interval: number; tf: number; rows: number; orderFlow: boolean }
const selectionKey = (s: Sel) => `${s.source}|${s.key}` + (s.source === 0 ? `|${INTERVALS[s.interval]}` : '') + (s.source === 4 ? `|${s.tf}|${s.rows}${s.orderFlow ? '|of' : ''}` : '')
const keySetting = ['ml.prices', 'ml.macro', 'ml.cot', '', 'ml.market']
const keyDefault = ['EURUSD', 'us', 'EUR', '', 'BINANCE:BTCUSDT']
const FAMILY_DESC = [
  'Learn to predict a column from the others, from labelled history: a class (up / down) or a value.',
  'Find structure without a target: groups of similar periods, market regimes, unusual days, fewer dimensions.',
  'Learn from a few labelled rows and many unlabelled ones.',
  'Learn from the data itself (predict hidden or future parts), then reuse what was learned.',
  'An agent learns to buy, sell or stay flat on a market\'s history, rewarded by its simulated profit and loss.',
]

/** a modal Yes / No question (the Qt page's ui::askPlain) */
function Ask({ title, text, onYes, onNo }: { title: string; text: string; onYes: () => void; onNo: () => void }) {
  const fr = lang() === 'fr'
  return createPortal(
    <div className="ml-modal" onClick={onNo}>
      <div className="ml-ask" onClick={(e) => e.stopPropagation()}>
        <b>{title}</b>
        <div>{text}</div>
        <div style={{ display: 'flex', gap: 8, justifyContent: 'flex-end' }}>
          <button className="ml-btn" onClick={onNo}>{fr ? 'Non' : 'No'}</button>
          <button className="ml-btn primary" onClick={onYes}>{fr ? 'Oui' : 'Yes'}</button>
        </div>
      </div>
    </div>, document.body)
}

type View = { kind: 'run' } | { kind: 'message'; text: string } | { kind: 'comparing'; n: number } | { kind: 'report' }

export default function MlPage() {
  const active = usePageActive()
  const p = pal()
  const root = useRef<HTMLDivElement>(null)
  const [size, setSize] = useState({ w: 1600, h: 966 })
  useEffect(() => {
    const el = root.current
    if (!el) return
    const ro = new ResizeObserver(() => setSize({ w: el.clientWidth, h: el.clientHeight }))
    ro.observe(el)
    return () => ro.disconnect()
  }, [])
  // the three columns need 1198 px (the Qt layout audit); an iPhone turned is under 420 px high
  const mode: Mode = size.w < 1210 ? 'phone' : size.h > 0 && size.h < 420 ? 'short' : 'desktop'
  const narrow = mode !== 'desktop'
  const [section, setSection] = useState(() => {
    const h = hook('DW_ML_SECTION')
    return Math.max(0, Math.min(2, h != null ? Number(h) : get<number>('ml.section', 0)))
  })

  // ---------------------------------------------------------------- environment
  const [env, setEnv] = useState<EnvView | null>(null)
  const [installLine, setInstallLine] = useState<{ text: string; color: string } | null>(null)
  const [ask, setAsk] = useState<null | { title: string; text: string; then: () => void }>(null)
  const lastProbe = useRef(0)
  useEffect(() => { mlEnvironment().then(setEnv).catch(() => {}) }, [])
  // Python is probed once per session; while there is no environment yet, a show looks again at most once a minute
  useEffect(() => {
    if (!active || !env || env.installing) return
    if (env.probed && env.venv) return
    if (lastProbe.current && Date.now() - lastProbe.current < 60000) return
    lastProbe.current = Date.now()
    mlRefreshEnvironment().then(setEnv).catch(() => {})
  }, [active, env?.probed])
  const installHook = useRef(hook('DW_ML_INSTALL'))
  useEffect(() => {
    if (installHook.current && env && env.probed && !env.installing) {
      const torch = installHook.current === 'torch'
      installHook.current = null
      mlInstall(torch).then(setEnv).catch(() => {})
    }
  }, [env?.probed])

  // ---------------------------------------------------------------- catalogue, family, algorithm
  const [algos, setAlgos] = useState<Algo[]>([])
  useEffect(() => { mlAlgos().then(setAlgos).catch(() => {}) }, [])
  const algo = (id: string) => algos.find((a) => a.id === id)
  const [family, setFamilyState] = useState(() => Math.max(0, Math.min(4, Number(hook('DW_ML_FAMILY') ?? get<number>('ml.family', 0)))))
  const famAlgos = useMemo(() => algos.filter((a) => a.family === family), [algos, family])
  const [algoId, setAlgoId] = useState('')
  useEffect(() => { if (famAlgos.length && !famAlgos.some((a) => a.id === algoId)) setAlgoId(famAlgos[family === 0 ? 2 : 0]?.id ?? famAlgos[0].id) }, [famAlgos])
  const cur = algo(algoId)
  const [params, setParams] = useState<Record<string, number | string>>({})
  useEffect(() => {
    const o: Record<string, number | string> = {}
    for (const q of cur?.params ?? []) o[q.key] = q.type === 'c' || q.type === 's' ? q.text : q.def
    setParams(o)
  }, [algoId, algos])
  const setFamily = (f: number) => { set('ml.family', f); setFamilyState(f) }
  const targetOptional = family === 1 || family === 3

  // ---------------------------------------------------------------- data
  const [sources, setSources] = useState<Sources | null>(null)
  useEffect(() => { mlSources().then(setSources).catch(() => {}) }, [])
  const tfNames = sources?.timeframes ?? ['1m', '5m', '15m', '1h', '4h', '1D', '1W']
  const [sel, setSel] = useState<Sel>(() => {
    const s = Math.max(0, Math.min(4, get<number>('ml.source', 0)))
    return { source: s, key: s === 3 ? '' : get<string>(keySetting[s], keyDefault[s]), interval: 0, tf: Math.max(0, Math.min(6, get<number>('ml.marketTf', 3))),
      rows: get<number>('ml.marketRows', 200000), orderFlow: get<boolean>('ml.orderFlow', false) }
  })
  const [csv, setCsv] = useState('')
  const [data, setData] = useState<Dataset | null>(null)
  const [loading, setLoading] = useState(false)
  const [loadedKey, setLoadedKey] = useState('')
  const [dataInfo, setDataInfo] = useState<{ text: string; color: string; tip?: string }>({ text: T('Pick a source and LOAD it.'), color: p.textMute })
  const ticket = useRef(0)
  const keysOf = (s: number) => !sources ? [] : s === 0 ? sources.prices : s === 1 ? sources.macro : s === 2 ? sources.cot : s === 4 ? sources.technical : csv ? [{ key: csv, label: csv.split(/[\\/]/).pop() ?? csv }] : []
  // the key a source shows: the saved one, else its first
  const keyFor = (s: number, want: string) => { const ks = keysOf(s); return ks.some((k) => k.key === want) ? want : ks[0]?.key ?? '' }

  // target, features
  const [target, setTarget] = useState('')
  const [transform, setTransform] = useState('direction')
  const [horizon, setHorizon] = useState(1)
  const [feats, setFeats] = useState<{ col: string; on: boolean }[]>([])
  const featureChoice = useRef(new Map<string, boolean>())
  const [lags, setLags] = useState(0)

  const fillTargets = (numeric: string[], optional: boolean, keep: string, isCsv: boolean) => {
    const list = (optional ? [''] : []).concat(numeric)
    let k = list.indexOf(keep)
    if (k < 0 || (keep === '' && !optional)) {
      const ci = list.indexOf('close'), fi = list.indexOf('futures_close')
      // a file of the user's: the last column, the usual place of what a table is about (a class, a result)
      k = ci >= 0 ? ci : fi >= 0 ? fi : isCsv ? list.length - 1 : 0
    }
    return list[Math.max(0, k)] ?? ''
  }
  const applyDataset = (d: Dataset | null, stillLoading: boolean, source: number) => {
    setData(d)
    if (!d) {
      if (!stillLoading) setLoadedKey('')
      setTarget(''); setFeats([])
      if (!stillLoading) setDataInfo({ text: source === 3 ? T('Choose a CSV file.') : '', color: p.textMute })
      return
    }
    if (!(d.error === '' && d.rows > 0)) {
      setDataInfo({ text: d.error, color: p.down }); setTarget(''); setFeats([])
      return
    }
    let text = d.first ? T('%1  ·  %2 rows  ·  %3 → %4  ·  %5', d.title, d.rows, d.first.slice(0, 10), d.last.slice(0, 10), d.source) : T('%1  ·  %2 rows  ·  %3', d.title, d.rows, d.source)
    let color = p.textDim
    if (d.pruned.length) { text += '\n' + T('Over %1 GB of data sets: the oldest were deleted (%2).', 5, d.pruned.join(', ')); color = p.warn }
    setDataInfo({ text, color, tip: T('Data sets are kept under %1 GB in total: past that, the oldest ones are deleted when a new one is written.', 5) })
    setTarget((tg) => fillTargets(d.numeric, targetOptional, tg, source === 3))
    // a column the user has already seen keeps the box as they left it; otherwise raw price levels are left out
    setFeats(d.numeric.map((col) => ({ col, on: featureChoice.current.has(col) ? featureChoice.current.get(col)! : !(d.levels ?? []).includes(col) })))
    if (!d.dateColumn) { setTransform('raw'); setHorizon(0) }
    else if (transformRef.current === 'raw' && horizonRef.current === 0) { setTransform('direction'); setHorizon(1) }
  }
  const horizonRef = useRef(horizon)
  horizonRef.current = horizon
  const transformRef = useRef(transform)
  transformRef.current = transform

  const load = (s: Sel, csvPath = csv) => {
    const key = s.source === 3 ? csvPath : s.key
    if (!key) return
    const want = selectionKey({ ...s, key })
    const t = ++ticket.current
    applyDataset(null, true, s.source)
    setLoading(true)
    if (s.source !== 3) set(keySetting[s.source], key)
    setDataInfo({ text: s.source === 1 ? T('Loading… (macro data sets can take up to a minute the first time)') : T('Loading…'), color: p.textMute })
    mlBuild({ source: SOURCES[s.source], key, interval: s.source === 4 ? tfNames[s.tf] : INTERVALS[s.interval], rows: s.source === 4 ? s.rows : 0, orderFlow: s.source === 4 && s.orderFlow })
      .then((d) => {
        if (t !== ticket.current) return // a newer selection superseded it
        setLoading(false)
        setLoadedKey(d.error === '' && d.rows > 0 ? want : '')
        applyDataset(d, false, s.source)
        afterLoad.current?.(d)
      })
      .catch((e) => {
        if (t !== ticket.current) return
        setLoading(false); setLoadedKey('')
        applyDataset({ error: String(e?.message ?? e) } as Dataset, false, s.source)
      })
  }
  const choose = (s: Sel, reload = true) => { setSel(s); if (reload) load(s) }
  const afterLoad = useRef<((d: Dataset) => void) | null>(null)

  // first load: the saved selection (or DW_ML_LOAD)
  const started = useRef(false)
  useEffect(() => {
    if (!sources || started.current) return
    started.current = true
    const lh = hook('DW_ML_LOAD')
    if (lh) {
      const q = lh.split(':')
      const src = SOURCES.indexOf((q[0] === 'markets' || q[0] === 'charts-data' ? 'technical-data' : q[0]) as SourceId)
      if (src < 0) return
      let s: Sel = { ...sel, source: src }
      if (src === 3) { const path = q.slice(1).join(':'); setCsv(path); s = { ...s, key: path }; setSel(s); load(s, path) }
      else if (src === 4) {
        const rows = Number(q[4] ?? 0)
        s = { ...s, key: `${q[1]}:${q[2]}`, tf: Math.max(0, tfNames.indexOf(q[3] ?? '1h')), rows: rows > 0 ? rows : s.rows, orderFlow: q[5] === 'of' }
        setSel(s); load(s)
      } else {
        s = { ...s, key: q[1] ?? keyDefault[src], interval: src === 0 ? Math.max(0, INTERVALS.indexOf(q[2] ?? '1d')) : 0 }
        setSel(s); load(s)
      }
      const th = hook('DW_ML_TRAIN')
      if (th) trainHook.current = th
      return
    }
    const s = { ...sel, key: sel.source === 3 ? '' : keyFor(sel.source, sel.key) }
    setSel(s)
    if (s.source !== 3) load(s)
    else applyDataset(null, false, 3)
  }, [sources])
  const trainHook = useRef<string | null>(null)

  // the target's own column cannot be a feature when the model predicts its value at the same row
  const answerCol = (family === 0 || family === 2) && transform === 'raw' && horizon === 0 ? target : ''
  const prevAnswer = useRef('')
  useEffect(() => {
    const was = prevAnswer.current
    prevAnswer.current = answerCol
    if (was && was !== answerCol) setFeats((fs) => fs.map((f) => (f.col === was ? { ...f, on: featureChoice.current.get(was) ?? true } : f)))
  }, [answerCol])
  const checked = feats.filter((f) => f.on && f.col !== answerCol).map((f) => f.col)
  const toggle = (col: string) => setFeats((fs) => fs.map((f) => { if (f.col !== col) return f; featureChoice.current.set(col, !f.on); return { ...f, on: !f.on } }))
  const setAll = (on: boolean) => setFeats((fs) => fs.map((f) => { if (f.col === answerCol) return f; featureChoice.current.set(f.col, on); return { ...f, on } }))
  // the family's targets: "— none —" first where the target is optional
  useEffect(() => { if (data && data.error === '' && data.rows > 0) setTarget((tg) => fillTargets(data.numeric, targetOptional, tg, sel.source === 3)) }, [family])

  // ---------------------------------------------------------------- model
  const [test, setTest] = useState(20)
  const [folds, setFolds] = useState(3)
  const [task, setTask] = useState('auto')
  const [validation, setValidation] = useState(0)
  const [name, setName] = useState('')
  const [trainErr, setTrainErr] = useState('')

  // ---------------------------------------------------------------- runs
  const [runs, setRuns] = useState<Run[]>([])
  const [selected, setSelected] = useState('')
  const [ticked, setTicked] = useState<Set<string>>(new Set())
  const [view, setView] = useState<View>({ kind: 'run' })
  const [report, setReport] = useState<Report | null>(null)
  const [reportRun, setReportRun] = useState('')
  const compareSeq = useRef(0)
  const resultRef = useRef<HTMLDivElement>(null)
  const runScroll = useRef<HTMLDivElement>(null)
  const firstRuns = useRef(true)
  const reloadRuns = () => mlRuns().then((l) => {
    setRuns((old) => l.map((r) => {
      const o = old.find((x) => x.id === r.id)
      return o && o.points.length > r.points.length ? { ...r, curve: o.curve, points: o.points } : r
    }))
    setTicked((t) => { const n = new Set([...t].filter((id) => l.some((r) => r.id === id))); return n.size === t.size ? t : n })
    if (firstRuns.current) {
      firstRuns.current = false
      let id = l[0]?.id ?? ''
      const rh = hook('DW_ML_RUN')
      if (rh != null && l[Number(rh)]) id = l[Number(rh)].id
      setSelected(id)
      const ch = hook('DW_ML_COMPARE')
      if (ch && !hook('DW_ML_LOAD')) {
        if (ch !== 'similar') setTicked(new Set(ch.split(',').map((k) => l[Number(k)]?.id).filter(Boolean) as string[]))
        compareHook.current = true
      }
    }
  }).catch(() => {})
  const compareHook = useRef(false)
  useEffect(() => { reloadRuns() }, [])
  useEvent<MlEvent>('ml', (e) => {
    if (e.kind === 'env') mlEnvironment().then(setEnv).catch(() => {})
    else if (e.kind === 'installLine') setInstallLine({ text: e.line.slice(0, 220), color: pal().textMute })
    else if (e.kind === 'installFinished') setInstallLine({ text: e.ok ? T('Environment ready.') : e.error, color: e.ok ? pal().up : pal().down })
    else if (e.kind === 'list' || e.kind === 'result') reloadRuns()
    else if (e.kind === 'run') setRuns((l) => l.map((r) => (r.id === e.runId ? { ...r, state: e.state, stage: e.stage, pct: e.pct, error: e.error } : r)))
    else if (e.kind === 'point') setRuns((l) => l.map((r) => (r.id === e.runId ? { ...r, curve: e.curve, points: [...r.points, e.point] } : r)))
  })
  const running = runs.find((r) => r.state === 'running')
  const selRun = runs.find((r) => r.id === selected)

  // ---------------------------------------------------------------- TRAIN's checks
  let why = ''
  if (!running) {
    if (!env?.ready) why = T('Install the Python environment first (INSTALL, top right).')
    else if (loading) why = T('Loading the data set…')
    else if (!data || !(data.error === '' && data.rows > 0)) why = T('Load a data set first.')
    else if (loadedKey !== selectionKey({ ...sel, key: sel.source === 3 ? csv : sel.key })) why = T('The data loaded is not the one selected: LOAD it.')
    else if (!targetOptional && !target) why = T('Pick a target.')
    else if (!checked.length) why = T('Tick at least one feature.')
    else if (target && transform !== 'raw' && horizon === 0) why = T('A change or a direction needs at least 1 row ahead.')
    else if (cur?.needs === 'torch' && !env.packages.torch) why = T('Install PyTorch first (INSTALL PYTORCH, top right).')
    else if (cur && algoOff(cur) && cur.needs !== 'torch') why = T('This algorithm is unavailable.')
  }
  function algoOff(a: Algo) { return !!a.needs && !!env?.probed && !!env?.venv && !env.packages[a.needs] }
  const canTrain = !!running || why === ''

  const train = () => {
    if (!cur || !data || loading || !canTrain || running) return
    const job: Record<string, unknown> = {
      family: FAMILIES[family], target, target_transform: transform, horizon, features: checked, lags, algorithm: cur.id, params,
      test_size: test / 100, cv_folds: folds, task, seed: 42,
    }
    if (data.dateColumn) job.date_column = data.dateColumn
    if (family === 0 && validation > 0) { job.validation = 'walk_forward'; job.wf_folds = validation; job.cv_folds = 0 }
    let nm = name.trim()
    if (!nm) nm = cur.name + ' · ' + data.title + (!target ? '' : family === 4 ? ' · ' + T('trades %1', target) : ' · ' + (transforms().find((x) => x.id === transform)?.label ?? transform) + ' ' + target)
    setTrainErr('')
    mlStart(job, data.id, nm).then(({ id }) => {
      showRun(id)
      if (narrow) setSection(2)
      reloadRuns()
    }).catch((e) => setTrainErr(String(e?.message ?? e)))
  }
  // DW_ML_TRAIN: once the hook's data set is loaded and the environment checked, train once
  useEffect(() => {
    const th = trainHook.current
    if (!th || !data || loading || !env?.probed || !algos.length) return
    const q = th.split(':')
    if (algoId !== q[0] && algos.some((a) => a.id === q[0])) { setAlgoId(q[0]); return }
    if (q.length > 1 && target !== (q[1] === '-' ? '' : q[1])) { setTarget(q[1] === '-' ? '' : q[1]); return }
    if (q.length > 2 && transform !== q[2]) { setTransform(q[2]); return }
    if (q.length > 3 && horizon !== Number(q[3])) { setHorizon(Number(q[3])); return }
    trainHook.current = null
    if (canTrain) setTimeout(train, 0)
  })

  // DW_ML_PICK (and DW_ML_UNTICK): the Qt app's market-switch replay, its "ml-pick: …" lines on stderr (ml.hookLog)
  const pickLogs = useRef<Promise<unknown>>(Promise.resolve())   // one after the other: stderr keeps their order
  const pickLog = (line: string) => { pickLogs.current = pickLogs.current.then(() => call('ml.hookLog', { line }).catch(() => {})) }
  const pickHook = useRef(hook('DW_ML_PICK'))
  const pickState = useRef<{ stage: 'picked' | 'waiting'; algo: string } | null>(null)
  const doPick = useRef<() => void>(() => {})
  doPick.current = () => {
    const pk = (pickHook.current ?? '').split(':')
    pickHook.current = null
    if (pk.length === 1) pk.unshift('prices')
    const src = SOURCES.indexOf((pk[0] === 'markets' || pk[0] === 'charts-data' ? 'technical-data' : pk[0]) as SourceId)
    if (src < 0) return
    pickLog(`ml-pick: before: loaded=${data?.title ?? ''}`)
    const un = hook('DW_ML_UNTICK')
    if (un) setFeats((fs) => fs.map((f) => { if (f.col !== un) return f; featureChoice.current.set(un, false); return { ...f, on: false } }))
    let s: Sel = { ...sel, source: src }
    if (src === 3) {   // what CHOOSE FILE… does with the file picked
      const path = pk.slice(1).join(':')
      setCsv(path); s = { ...s, key: path }; setSel(s); load(s, path)
    } else {
      const key = src === 4 ? pk.slice(1).join(':') : pk[1] ?? ''
      if (!keysOf(src).some((k) => k.key === key)) { pickLog(`ml-pick: unknown key ${key}`); return }
      s = { ...s, key }
      if (src === 0 && pk.length > 2) s = { ...s, interval: Math.max(0, INTERVALS.indexOf(pk[2])) }
      choose(s)
    }
    pickState.current = { stage: 'picked', algo: (hook('DW_ML_TRAIN') ?? '').split(':')[0] }
  }
  useEffect(() => {
    if (!sources || !pickHook.current) return
    const id = setTimeout(() => doPick.current(), 3000)
    return () => clearTimeout(id)
  }, [sources])
  useEffect(() => {
    const ps = pickState.current
    if (!ps) return
    if (ps.stage === 'picked') {   // the render right after the pick: a click on TRAIN at that moment
      ps.stage = 'waiting'
      pickLog(`ml-pick: right after the pick: TRAIN enabled=${canTrain ? 1 : 0}, loaded=${data?.title ?? ''}`)
      train()
      pickLog(`ml-pick: runs after an early TRAIN: ${runs.length}`)
      return
    }
    if (loading || !data || !(data.error === '' && data.rows > 0)) return
    if (ps.algo && algoId !== ps.algo && algos.some((a) => a.id === ps.algo)) { setAlgoId(ps.algo); return }
    pickState.current = null
    pickLog(`ml-pick: loaded=${data.title}, TRAIN enabled=${canTrain ? 1 : 0} (${why})`)
    pickLog(`ml-pick: features ticked after the switch: ${checked.join(',')}`)
    pickLog(`ml-pick: feature list: ${feats.map((f) => f.col).join(',')}`)
    pickLog(`ml-pick: target list: ${(targetOptional ? [''] : []).concat(data.numeric).join(',')} | chosen: ${target}`)
    train()
  })

  // ---------------------------------------------------------------- results and COMPARE
  function showRun(id: string, fromReport = false) {
    ++compareSeq.current
    setSelected(id)
    setView({ kind: 'run' })
    if (fromReport) setReportRun(id)
    else if (id !== reportRun) setReportRun('')
    resultRef.current?.scrollTo(0, 0)
  }
  const tickedList = runs.filter((r) => ticked.has(r.id)).map((r) => r.id)
  const compare = async () => {
    let ids = tickedList
    if (!ids.length) ids = selected ? await mlSimilar(selected).catch(() => []) : []
    const seq = ++compareSeq.current
    if (ids.length < 2) {
      const r = runs.find((x) => x.id === selected)
      setView({ kind: 'message', text: !r ? T('Select a training, or tick the ones to compare.') : r.state !== 'done' ? T('This training has no result to compare.')
        : T('No other training like this one: the same question on the same market, or the same setup on another market. Tick trainings to compare them anyway.') })
      return
    }
    const done = runs.filter((r) => ids.includes(r.id) && r.state === 'done' && Object.keys(r.result ?? {}).length).length
    if (done < 2) { setView({ kind: 'message', text: T('%1 finished training(s) among these: at least two are needed.', done) }); return }
    setView({ kind: 'comparing', n: done })
    const res = await mlCompare(ids).catch(() => null)
    if (seq !== compareSeq.current) return // another run or comparison shown since
    if (!res?.report) { setView({ kind: 'message', text: T('%1 finished training(s) among these: at least two are needed.', res?.finished ?? 0) }); return }
    setReport(res.report)
    showReport(res.report)
  }
  const showReport = (rep = report) => {
    if (!rep) return
    ++compareSeq.current
    setReportRun('')
    setView({ kind: 'report' })
    setTimeout(() => {
      resultRef.current?.scrollTo(0, Number(hook('DW_ML_COMPARE_SCROLL') ?? 0))
    }, 300)
    if (hook('DW_ML_COMPARE_OPEN') && !openedOnce.current && rep.groups[0]?.rows[0]) {
      openedOnce.current = true
      const id = rep.groups[0].rows[0].id
      setTimeout(() => openFromReport(id), 500)
    }
  }
  const openedOnce = useRef(false)
  const openFromReport = (id: string) => {
    const i = runs.findIndex((r) => r.id === id)
    if (i >= 0) runScroll.current?.scrollTo({ top: Math.max(0, i * 50 + 25 - (runScroll.current.clientHeight / 2)) })
    showRun(id, true)
  }
  useEffect(() => { if (compareHook.current && runs.length) { compareHook.current = false; compare() } }, [runs])

  // ---------------------------------------------------------------- environment line
  const mac = env?.supported ?? true
  let envText = '', envColor = p.textDim
  if (env && !env.supported) {
    // trainings run in macOS's sandbox only, and iOS cannot start Python at all
    envText = env.ios ? T('trainings run on the Mac: iOS does not let Deepwater start Python') : T('trainings run on the Mac for now: their sandbox exists only on macOS')
    envColor = p.warn
  } else if (env?.installing) { envText = T('installing (%1/%2)…', env.installStep + 1, env.installSteps); envColor = p.warn }
  else if (!env?.probed) envText = T('checking Python…')
  else if (env.ready) {
    const parts = ['Python ' + env.baseVersion, 'scikit-learn ' + env.packages.sklearn]
    if (env.packages.torch) parts.push('PyTorch ' + env.packages.torch)
    if (env.packages.lightgbm) parts.push('LightGBM ' + env.packages.lightgbm)
    if (env.packages.xgboost) parts.push('XGBoost ' + env.packages.xgboost)
    envText = parts.join('  ·  '); envColor = p.up
  } else if (!env.basePython) { envText = T('no Python 3.11+ on this computer: install it from python.org'); envColor = p.down }
  else { envText = T('Python %1 found · environment not installed', env.baseVersion); envColor = p.warn }
  const envTip = Object.entries(env?.unavailable ?? {}).map(([k, v]) => `${k}: ${v}`).join('\n')
  const needTorch = !!env?.ready && !env.packages.torch && (family === 3 || (family === 4 && cur?.needs === 'torch'))
  const showInstall = mac && !!env && (env.installing || (env.probed && !env.ready && !!env.basePython) || needTorch)
  const install = () => {
    if (!env) return
    if (env.installing) { mlCancelInstall(); return }
    if (env.ready) {
      setAsk({ title: T('Install PyTorch'), text: T('Deepwater will add PyTorch %1 to its Python environment, from the Python Package Index, as a ready-built package (about 700 MB on disk). It runs on the processor, inside the same sandbox as the other trainings.\n\nGo on?', env.torchVersion),
        then: () => mlInstall(true).then(setEnv).catch(() => {}) })
      return
    }
    setAsk({ title: T('Install the Python environment'), text: T('Deepwater will create its own Python environment in its data folder and download scikit-learn, pandas, NumPy, SciPy, LightGBM and XGBoost from the Python Package Index (about 300 MB), as ready-built packages only.\n\nGo on?'),
      then: () => mlInstall(false).then(setEnv).catch(() => {}) })
  }

  // ---------------------------------------------------------------- target hint
  const trLabel = transforms().find((x) => x.id === transform)?.label ?? transform
  let hint = ''
  if (family === 1) {
    hint = !target ? T('The groups are formed from the features only.') : transform !== 'raw' && horizon === 0 ? T('A change or a direction needs at least 1 row ahead.')
      : T('Not used to form the groups: the %1 of %2 over the next %3 row(s) is shown for each group, to see what followed it.', trLabel, target, horizon)
  } else if (family === 4) {
    hint = !target ? '' : T('At each row the agent picks a position held until the next row and earns the change of %1, minus the costs. It learns on the older rows and is judged on the latest %2% it never saw. A simulation only: no order is sent.', target, test)
  } else if (family === 3) {
    hint = !target ? T('It learns from the features alone; without a probe it shows the map and the unusual windows.') : transform !== 'raw' && horizon === 0 ? T('A change or a direction needs at least 1 row ahead.')
      : T('Not used to learn: after training, a simple linear model predicts the %1 of %2 over the next %3 row(s) from what it learned, compared with the raw features.', trLabel, target, horizon)
  } else if (target) {
    const h = horizon, col = target
    hint = transform === 'raw' && h === 0 ? T('Predicts %1 of the same row from the other columns (no look ahead: for tables that are not time series).', col)
      : transform === 'raw' ? T('Predicts the value of %1, %2 row(s) later.', col, h)
        : transform === 'direction' ? T('Predicts whether %1 is higher %2 row(s) later (1) or not (0): a classification.', col, h)
          : transform === 'realized_vol' ? T('Predicts how much %1 will move over the next %2 row(s) (realized volatility, %), whatever the direction. Judged against HAR and EWMA, the two simple volatility models it must beat.', col, h)
            : transform === 'range' ? T('Predicts the range (highest high − lowest low) of the next %2 row(s), in % of %1. Judged against HAR and EWMA.', col, h)
              : transform === 'abs_return' ? T('Predicts the size of the move of %1 over the next %2 row(s), up or down (%). Judged against HAR and EWMA.', col, h)
                : transform === 'big_move' ? T("Predicts whether %1 moves far within the next %2 row(s) (1) or not (0): beyond the 80th percentile of the training rows' moves. Judged against HAR and EWMA.", col, h)
                  : T('Predicts how much %1 moves over the next %2 row(s).', col, h)
    if (transform !== 'raw' && h === 0) hint = T('A change or a direction needs at least 1 row ahead.')
    if (family === 2 && transform !== 'direction') hint += ' ' + T('Semi-supervised learning works on classes: pick the direction, or a column of classes.')
  }

  // ---------------------------------------------------------------- render
  const famNames = [T('SUPERVISED'), T('UNSUPERVISED'), T('SEMI-SUPERVISED'), T('SELF-SUPERVISED'), T('REINFORCEMENT')]
  const s = sel.source
  const keys = keysOf(s)
  const chooseCsv = async () => {
    // the account's picker: on iOS it turns the picker's file:// URL into the path the services read (the URL itself was
    // refused, "Choose the file with the CSV button")
    const { pickFile, isUri } = await import('../../account/ui')
    let f = await pickFile(T('A CSV file with a header row'), 'CSV', ['csv', 'txt'])
    if (!f) return
    // Android's picker gives a content:// URI, which no path names: the app copies the file into the data sets folder
    if (isUri(f)) {
      try { f = await stagePickedCsv(f) } catch (e) { console.error('[ml] csv', e); return }
    }
    setCsv(f)
    const ns = { ...sel, key: f }
    setSel(ns)
    load(ns, f)
  }
  const runsH = mode === 'short' ? undefined : Math.max(52, Math.min(runs.length * 50 + 4, (mode === 'phone' ? 3 : 4) * 50 + 4))
  const vg = (label: string, el: React.ReactNode, k: string) => [<div key={k + 'l'} className="ml-t sans11 wrap" style={{ color: p.textDim, alignSelf: 'center' }}>{label}</div>, <div key={k + 'w'} style={{ display: 'flex' }}>{el}</div>]

  const dataPanel = (
    <Panel title={narrow ? undefined : T('Data')} className="ml-col-data" style={narrow && section !== 0 ? { display: 'none' } : undefined}
      padding={narrow ? '12px 12px 10px 12px' : undefined}>
      <div className="ml-scroll">
        <PillBar items={[T('PRICES'), 'MACRO', 'COT', 'CSV', T('TECHNICAL DATA')]} current={s} variant="underline" onChange={(i) => {
          set('ml.source', i)
          const ns = { ...sel, source: i, key: i === 3 ? csv : keyFor(i, get<string>(keySetting[i], keyDefault[i])) }
          setSel(ns)
          if (i !== 3) load(ns)
          else { ++ticket.current; setLoading(false); applyDataset(null, false, 3); if (csv) load(ns, csv) }
        }} />
        <div className="ml-row">
          {s !== 3 || csv ? <Select value={s === 3 ? csv : sel.key} options={keys.map((k) => ({ value: k.key, label: k.label }))} onChange={(v) => { if (s === 3) return; choose({ ...sel, key: v }) }} style={{ flex: 1, minWidth: 100 }} className="touch" /> : <div style={{ flex: 1 }} />}
          {s === 0 ? <PillBar items={['1D', '1W', '1H']} current={sel.interval} variant="boxed" onChange={(i) => choose({ ...sel, interval: i })} /> : null}
          {s === 3 ? <Btn text={T('CHOOSE FILE…')} onClick={chooseCsv} /> : <Btn text={T('LOAD')} disabled={loading} onClick={() => load(sel)} />}
        </div>
        {s === 4 ? (
          <div className="ml-row" style={mode === 'phone' ? { flexDirection: 'column', alignItems: 'stretch' } : { flexWrap: 'nowrap' }}>
            <PillBar items={tfNames} current={sel.tf} variant="boxed" onChange={(i) => { set('ml.marketTf', i); choose({ ...sel, tf: i }) }} />
            <Select value={sel.rows} options={ROW_CHOICES.map((n) => ({ value: n, label: T('last %1 bars', n.toLocaleString('en-US')) }))} onChange={(v) => { set('ml.marketRows', v); choose({ ...sel, rows: v }) }} style={{ minWidth: 165 }} />
            <label className="ml-check" title={T('Adds the columns of what the pair records besides its bars (footprint per bar, the perpetual\'s book depth and open interest) and keeps only the bars they cover, so a model on the bar columns alone and one with these are trained on the same rows.')}>
              <input type="checkbox" checked={sel.orderFlow} onChange={(e) => { set('ml.orderFlow', e.target.checked); choose({ ...sel, orderFlow: e.target.checked }) }} />{T('order flow')}
            </label>
          </div>
        ) : <div style={{ height: 0 }} />}
        <div className="ml-t mono10" style={{ color: dataInfo.color }} title={dataInfo.tip}>{dataInfo.text}</div>
        <div style={{ height: 0 }} />{/* Qt: addSpacing(6) beside the layout's own 6 px */}
        <Micro>{family === 0 ? T('TARGET: WHAT TO PREDICT') : family === 1 ? T('OUTCOME (OPTIONAL): WHAT FOLLOWED EACH GROUP') : family === 2 ? T('TARGET: THE CLASSES TO LEARN, FROM FEW LABELS')
          : family === 4 ? T('PRICE: WHAT THE AGENT TRADES') : T('PROBE (OPTIONAL): A TARGET TO TEST WHAT IT LEARNED')}</Micro>
        <div className="ml-row">
          {family !== 4 ? <Select value={transform} options={transforms().map((x) => ({ value: x.id, label: x.label }))} onChange={setTransform} disabled={!target} style={{ flex: `0 1 ${comboWidth(transforms().map((x) => x.label))}px`, minWidth: 110 }} className="touch" /> : null}
          {family !== 4 ? <span className="ml-t mono11" style={{ color: p.textDim }}>{T('of')}</span> : null}
          <Select value={target} options={(targetOptional ? [{ value: '', label: T('— none —') }] : []).concat((data?.numeric ?? []).map((c) => ({ value: c, label: c })))} onChange={setTarget} style={{ flex: 1, minWidth: 80 }} className="touch" />
        </div>
        {family !== 4 ? <Spin value={horizon} min={0} max={250} suffix={' ' + T('row(s) ahead')} onChange={setHorizon} disabled={!target} /> : null}
        {hint ? <div className="ml-t sans11" style={{ color: p.textMute }}>{hint}</div> : null}
        <div style={{ height: 0 }} />
        <div className="ml-row" style={{ gap: 6 }}>
          <Micro style={{ flex: 1 }}>{T('FEATURES: WHAT IT LEARNS FROM')}</Micro>
          <Btn text={T('ALL')} onClick={() => setAll(true)} />
          <Btn text={T('NONE')} onClick={() => setAll(false)} />
        </div>
        <div className="ml-list ml-feat" style={{ flex: '1 0 96px', minHeight: 96 }}>
          {feats.map((f) => {
            const answer = f.col === answerCol
            const on = f.on && !answer
            return (
              <div key={f.col} className={'ml-item' + (answer ? ' off' : '')} title={answer ? T('The target itself: left out, the model would read the answer.') : undefined}
                onClick={() => { if (!answer) toggle(f.col) }}>
                <span className={'ml-box' + (on ? ' on' : '')} />{f.col}
              </div>
            )
          })}
        </div>
        <div className="ml-row">
          <span className="ml-t sans11" style={{ color: p.textDim, minWidth: 0 }}>{T('Past values of each feature too:')}</span>
          <Spin value={lags} min={0} max={10} suffix={' ' + T('lag(s)')} onChange={setLags} />
        </div>
      </div>
    </Panel>
  )

  const progress = running ? running.pct : 0
  const modelPanel = (
    <Panel title={narrow ? undefined : T('Model')} className="ml-col-model" style={narrow && section !== 1 ? { display: 'none' } : undefined} padding={narrow ? '12px 12px 10px 12px' : undefined}>
      <div className="ml-scroll">
        <Micro>{T('ALGORITHM')}</Micro>
        <div className="ml-list ml-algo" style={{ height: narrow ? famAlgos.length * 34 + 6 : Math.max(8, 8) * 23 + 6, overflow: 'hidden' }}>
          {famAlgos.map((a) => {
            const off = algoOff(a)
            const torch = a.needs === 'torch'
            const disabled = off && !torch
            return (
              <div key={a.id} className={'ml-item' + (a.id === algoId ? ' sel' : '') + (disabled ? ' off' : '')} style={narrow ? { height: 34 } : undefined}
                title={off ? env?.unavailable[a.needs] ?? T('not installed') : a.desc} onClick={() => { if (!disabled) setAlgoId(a.id) }}>
                {a.name + (off ? '  —  ' + (torch ? T('needs PyTorch') : T('unavailable')) : '')}
              </div>
            )
          })}
        </div>
        <div className="ml-t sans11" style={{ color: p.textDim }}>{cur?.desc ?? ''}</div>
        <div style={{ height: 4 }} />
        <Micro>{T('PARAMETERS')}</Micro>
        <div className="ml-grid" style={{ gridTemplateColumns: 'minmax(0, 1fr) minmax(110px, auto)', columnGap: 10, rowGap: 6, alignItems: 'center' }}>
          {(cur?.params ?? []).map((q) => {
            const v = params[q.key]
            const w = q.type === 'i' ? <Spin value={Number(v ?? q.def)} min={q.min} max={q.max} step={q.step} onChange={(x) => setParams({ ...params, [q.key]: x })} style={{ width: '100%' }} />
              : q.type === 'd' ? <Spin value={Number(v ?? q.def)} min={q.min} max={q.max} step={q.step} decimals={3} onChange={(x) => setParams({ ...params, [q.key]: x })} style={{ width: '100%' }} />
                : q.type === 'c' ? <Select value={String(v ?? q.text)} options={q.options.map((o) => ({ value: o, label: o }))} onChange={(x) => setParams({ ...params, [q.key]: x })} style={{ width: '100%' }} />
                  : <input className="ml-edit" value={String(v ?? q.text)} onChange={(e) => setParams({ ...params, [q.key]: e.target.value })} style={{ width: '100%' }} />
            return [<div key={q.key + 'l'} className="ml-t sans11 wrap" style={{ color: p.textDim }}>{q.label}</div>, <div key={q.key + 'w'} style={{ display: 'flex' }}>{w}</div>]
          })}
        </div>
        <div style={{ height: 4 }} />
        {family !== 1 ? <Micro>{T('VALIDATION')}</Micro> : null}
        <div className="ml-grid" style={{ gridTemplateColumns: mode === 'phone' ? '1fr' : 'minmax(0, 36%) minmax(0, 1fr)', columnGap: 10, rowGap: 6, alignItems: 'center' }}>
          {family !== 1 ? vg(T('Test part (latest rows)'), <Spin value={test} min={5} max={50} suffix=" %" onChange={setTest} style={{ width: '100%' }} />, 'test') : null}
          {family === 0 ? vg(T('Time-series CV folds (0 = none)'), <Spin value={folds} min={0} max={10} onChange={setFolds} disabled={validation > 0} style={{ width: '100%' }} />, 'folds') : null}
          {family === 0 ? vg(T('Task'), <Select value={task} options={[{ value: 'auto', label: T('automatic') }, { value: 'classification', label: T('classification') }, { value: 'regression', label: T('regression') }]} onChange={setTask} style={{ width: '100%' }} />, 'task') : null}
          {family === 0 ? vg(T('Test part predicted by'), <span title={T('Walk-forward cuts the test part into blocks and predicts each one with a model trained afresh on everything before it, leaving out the rows whose target reaches into the block. It is how a model retrained regularly would have done; the test rows are the same as with one cut.')} style={{ display: 'flex', width: '100%' }}>
            <Select value={validation} options={[{ value: 0, label: T('one cut: trained once') }, { value: 5, label: T('walk-forward: retrained 5 times') }, { value: 10, label: T('walk-forward: retrained 10 times') }]} onChange={setValidation} style={{ width: '100%' }} /></span>, 'val') : null}
        </div>
        <div style={{ height: 4 }} />
        <Micro>{T('NAME')}</Micro>
        <input className="ml-edit" value={name} placeholder={T('named after the algorithm and the data if empty')} onChange={(e) => setName(e.target.value)} />
      </div>
      {running ? <div className="ml-progress"><i style={{ width: `${Math.round(progress)}%` }} /></div> : null}
      <div className="ml-t mono10" style={{ color: running ? p.warn : trainErr ? p.down : p.textMute, flex: 'none' }}>
        {running ? T('Training "%1": %2', running.name, running.stage) : trainErr || why || T('Runs in a sandbox: no network, no access to your files or keys.')}
      </div>
      <div style={{ display: 'flex', justifyContent: 'flex-end', flex: 'none' }}>
        <Btn primary text={running ? T('STOP') : T('TRAIN')} disabled={!canTrain} onClick={() => { if (running) mlStop(); else train() }} />
      </div>
    </Panel>
  )

  const n = tickedList.length
  const runButtons = (<>
    <Btn text={n ? T('COMPARE (%1)', n) : T('COMPARE')} disabled={n === 1} onClick={compare}
      tip={n >= 2 ? T('Compare the ticked trainings') : n === 1 ? T('Tick at least one more training') : T('Compare the selected training with the ones like it: the same question on the same market, the same setup on other markets. Tick trainings to choose them yourself.')} />
    {mobileOs() ? null : <Btn text={T('FOLDER')} onClick={() => openPath(selRun ? selRun.dir : (env?.venvDir ?? '').replace(/venv$/, 'runs'))} />}
    <Btn text={T('DELETE')} disabled={!selRun || selRun.state === 'running'} onClick={() => {
      if (!selRun || selRun.state === 'running') return
      setAsk({ title: T('Delete the run'), text: T('Delete "%1" and its model?', selRun.name), then: () => mlRemove(selRun.id).then(() => mlRuns().then((l) => { setRuns(l); showRun(l[0]?.id ?? '') })) })
    }} />
  </>)
  const [selDetail, setSelDetail] = useState<Run | null>(null)
  // the selected run with its curve (older runs' points read back from log.txt)
  useEffect(() => { if (!selected) { setSelDetail(null); return } mlRun(selected).then(setSelDetail).catch(() => {}) }, [selected, selRun?.state])
  const shown = selRun ? { ...selRun, points: selDetail?.id === selRun.id && selDetail.points.length > selRun.points.length ? selDetail.points : selRun.points } : null
  const runsPanel = (
    <Panel title={mode === 'phone' ? undefined : T('Runs')} right={mode === 'phone' ? undefined : runButtons} className="ml-col-runs" style={narrow && section !== 2 ? { display: 'none' } : undefined}
      padding={mode === 'phone' ? '12px 12px 10px 12px' : undefined}>
      {mode === 'phone' ? <div className="ml-row" style={{ gap: 6, flex: 'none' }}>{runButtons}</div> : null}
      <div className="ml-runsbody">
        <div className="ml-runscroll" ref={runScroll} style={runsH ? { height: runsH } : undefined}>
          <RunList runs={runs} selected={selected} ticked={ticked} touchBox={narrow} onPick={(id) => showRun(id)}
            onTick={(id) => setTicked((t) => { const nt = new Set(t); if (!nt.delete(id)) nt.add(id); return nt })} />
        </div>
        <div className="ml-result" ref={resultRef} data-zone="ml.result">
          {view.kind === 'run' && shown ? (<>
            {report && reportRun === shown.id ? <div className="ml-row"><Btn text={T('‹ BACK TO THE COMPARISON')} onClick={() => showReport()} /></div> : null}
            <RunView r={shown} algo={algo} />
          </>) : null}
          {view.kind === 'message' ? <div className="ml-t sans12" style={{ color: p.textDim }}>{view.text}</div> : null}
          {view.kind === 'comparing' ? <div className="ml-t mono11" style={{ color: p.textDim }}>{T('Comparing %1 trainings…', view.n)}</div> : null}
          {view.kind === 'report' && report ? <CompareView rep={report} runs={runs} algoName={(id) => algo(id)?.name ?? id} open={openFromReport} compact={narrow} /> : null}
        </div>
      </div>
    </Panel>
  )

  const sectionBar = narrow ? <PillBar items={[T('Data').toUpperCase(), T('Model').toUpperCase(), T('Runs').toUpperCase()]} current={section} variant="underline" px={12}
    onChange={(i) => { set('ml.section', i); setSection(i) }} /> : null
  const famBar = <PillBar items={famNames} current={family} variant="boxed" onChange={setFamily} />
  return (
    <div ref={root} className={'ml-page' + (narrow ? ' narrow ' + mode : '')}>
      <div className="ml-head">
        {mode !== 'phone' ? <span className="ml-title">ML</span> : null}
        {mode !== 'phone' ? <span className="ml-desc">{T("machine learning on Deepwater's data or your own files")}</span> : null}
        {mode !== 'phone' ? <span style={{ flex: 1 }} /> : null}
        <span className="ml-env" style={{ color: envColor }} title={envTip}>{envText}</span>
        {showInstall ? <Btn primary text={env?.installing ? T('CANCEL') : needTorch ? T('INSTALL PYTORCH') : T('INSTALL')} onClick={install} /> : null}
      </div>
      {installLine && (env?.installing || installLine.text) ? <div className="ml-installline" style={{ color: env?.installing ? p.textMute : installLine.color }}>{installLine.text}</div> : null}
      {mode === 'phone' ? (<>
        <div className="ml-famscroll">{famBar}</div>
        <div className="ml-famdesc">{T(FAMILY_DESC[family])}</div>
        {sectionBar}
      </>) : mode === 'short' ? (
        <div className="ml-fams">{famBar}<span style={{ flex: 1 }} />{sectionBar}</div>
      ) : (
        <div className="ml-fams">{famBar}<div className="ml-famdesc" style={{ flex: 1 }}>{T(FAMILY_DESC[family])}</div></div>
      )}
      <div className="ml-body">
        {dataPanel}
        {modelPanel}
        {runsPanel}
      </div>
      {ask ? <Ask title={ask.title} text={ask.text} onNo={() => setAsk(null)} onYes={() => { const f = ask.then; setAsk(null); f() }} /> : null}
    </div>
  )
}
