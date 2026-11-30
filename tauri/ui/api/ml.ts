// dw-ml: AI › ML (the Qt app's src/ml) — the trainer's Python environment, Deepwater's data sets, trainings in the
// trainer's sandbox, and comparisons of finished trainings (ml_compare's report). Folders as the Qt app's:
// <data>/ml/{venv, datasets, runs, train.py}.
//   on('ml', (e: MlEvent) => …)
//     kind 'list'            the runs list changed (a run started, ended, was deleted)
//     kind 'run'             a run's state / stage / progress / error changed: { runId, state, stage, pct, error }
//     kind 'point'           the trainer's live curve got a point: { runId, curve, point: { x, values: { line: number|null } } }
//     kind 'result'          a run finished: { runId, state, error } (then 'list')
//     kind 'env'             the environment's check or install state changed (call mlEnvironment())
//     kind 'installLine'     a line of pip / venv: { line }
//     kind 'installFinished' { ok, error }
//     kind 'referencesDone'  older runs' references added at launch: { added, refused }
// For the AI half (AI › Agents' activity panel): mlRuns / mlRun (with its curve points) / mlStatus / mlStop, the 'ml'
// event, and MlMiniChart from ui/pages/ai/ml/charts.tsx.
import { call } from '../core/ipc'

export type RunState = 'running' | 'done' | 'failed' | 'stopped'

export interface EnvStatus {
  probed: boolean
  /** the Python the environment is made from (empty: none found) */
  basePython: string
  baseVersion: string
  venv: boolean
  /** import name → version */
  packages: Record<string, string>
  /** import name → why it does not import */
  unavailable: Record<string, string>
}
export interface EnvView extends EnvStatus {
  ready: boolean
  installing: boolean
  installStep: number
  installSteps: number
  lastLine: string
  /** the last install's outcome [ok, error] */
  lastResult: [boolean, string] | null
  torchVersion: string
  /** the trainer's sandbox exists here (macOS) */
  supported: boolean
  ios: boolean
  venvDir: string
}

export interface Param {
  key: string; label: string
  /** 'i' integer, 'd' decimal, 's' text, 'c' choice */
  type: 'i' | 'd' | 's' | 'c'
  min: number; max: number; def: number; step: number
  text: string; options: string[]
}
export interface Algo {
  id: string; name: string; desc: string; params: Param[]
  /** Python module that must import ("lightgbm", "xgboost", "torch"), empty if none */
  needs: string
  /** 0 supervised, 1 unsupervised, 2 semi-supervised, 3 self-supervised, 4 reinforcement */
  family: number
}
export interface Family { index: number; id: string; algos: Algo[] }

export interface Dataset {
  id: string; path: string; title: string; source: string; error: string
  columns: string[]; numeric: string[]; dateColumn: string
  rows: number; first: string; last: string
  /** build only: titles of the old data sets deleted to stay under 5 GB */
  pruned: string[]
  /** evaluation moment it was cut at (Unix s; 0 = a present data set) */
  asOf: number
  /** mlBuild / mlDataset: the numeric columns that are price or volume levels (left out of the features by default) */
  levels: string[]
}
export type SourceId = 'prices' | 'macro' | 'cot' | 'csv' | 'technical-data'
export interface BuildArgs { source: SourceId; key: string; interval?: string; rows?: number; keepWarm?: boolean; orderFlow?: boolean }
export interface Key { key: string; label: string }
export interface Sources { prices: Key[]; macro: Key[]; cot: Key[]; technical: Key[]; timeframes: string[]; levelColumns: string[] }

export interface CurvePoint { x: number; values: Record<string, number | null> }
export interface Run {
  id: string; dir: string; name: string
  /** title shown ("EUR/USD · 1d") */
  dataset: string
  work: string
  /** "" (the user) or "environment 2 · Claude Code" (an AI's ML skill) */
  by: string
  dataPath: string
  /** local time "yyyy-MM-ddTHH:mm:ss" */
  created: string
  job: Record<string, any>
  result: Record<string, any>
  state: RunState; stage: string; error: string; pct: number
  /** the trainer's live curve ("cv_mae", "loss", "return") and its points (mlRun reads older runs' from log.txt) */
  curve: string; points: CurvePoint[]
}
export interface Status { running: boolean; runId: string; name: string; stage: string; pct: number; by: string; envReady: boolean; datasets: number; runs: number }

export interface Assign { dates: string[]; label: number[]; score: number[]; x: number[]; y: number[] }
export interface PredLines { dates: string[]; a: number[]; p: number[]; s1: number[]; s2: number[]; lo: number; hi: number }
export interface Equity { d: string[]; pos: number[]; a: number[]; b: number[] }
/** what a finished run's charts draw, thinned to `most` points */
export interface Chart { assign: Assign | null; pred: PredLines | null; equity: Equity | null; rows: number }

// ------------------------------------------------------------------------------------------------ comparison
export type Kind = 'predict' | 'trade' | 'groups' | 'probe'
export type Verdict = 'none' | 'beatsBoth' | 'beatsNoSkillOnly' | 'beatsNoSkill' | 'worse' | 'notBetter' | 'luck' | 'unknown'
type N = number | null
export interface Row {
  id: string; name: string; market: string; algorithm: string; params: string; copies: number; tries: number
  value: N; reference: N; edge: N; p: N; adjP: N; persScore: N; persEdge: N; persP: N; persAdjP: N
  tradeNet: N; tradeSharpe: N; tradeBuyHold: N; tradeP: N; tradeCostBp: N
  harP: N; harPWorse: N; ewmaP: N; ewmaPWorse: N
  beaten: N; sharpe: N; maxDrawdown: N
  groups: number; silhouette: N; daviesBouldin: N; bic: N; longest: N
}
export interface Group {
  mode: 'sameMarket' | 'oneSetupOnly' | 'severalMarkets'; kind: Kind
  /** scores are errors (MAE): lower is better */
  values: boolean
  market: string; question: string; testPeriod: string; dataHash: string; algorithm: string; params: string; scoreKey: string
  setups: number; tries: number; rows: Row[]
  topA: string; topB: string; topRows: number; topDiff: N; topP: N
  verdict: Verdict; persBetter: boolean; beatsPersistence: boolean; verdictAdjP: N
  pbo: N; pboRows: number; pboSplits: number
  noiseLo: N; noiseHi: N
  beat: number; sig: number; known: number; meanEdge: N
  onlyRun: string; copiesOnly: number
}
export interface Excluded { id: string; market: string; algorithm: string; question: string; why: 'alone' | 'otherPeriod' | 'otherData' }
export interface Report { compared: number; leftOut: string[]; groups: Group[]; notCompared: Excluded[]; withoutRefs: [string, string][]; nothing: boolean }
export interface CompareResult { finished: number; report: Report | null }

export type MlEvent =
  | { kind: 'list' }
  | { kind: 'run'; runId: string; state: RunState; stage: string; pct: number; error: string }
  | { kind: 'point'; runId: string; curve: string; point: CurvePoint }
  | { kind: 'result'; runId: string; state: RunState; error: string }
  | { kind: 'env' }
  | { kind: 'installLine'; line: string }
  | { kind: 'installFinished'; ok: boolean; error: string }
  | { kind: 'referencesDone'; added: number; refused: number }

// ------------------------------------------------------------------------------------------------ methods
export const mlEnvironment = () => call<EnvView>('ml.environment')
/** probes Python and the environment again (the answer comes as an 'env' event) */
export const mlRefreshEnvironment = () => call<EnvView>('ml.refreshEnvironment')
/** creates <data>/ml/venv if needed and installs the pinned packages (torch: PyTorch too) */
export const mlInstall = (torch = false) => call<EnvView>('ml.install', { torch })
export const mlCancelInstall = () => call<boolean>('ml.cancelInstall')
export const mlStatus = () => call<Status>('ml.status')
/** the catalogue, every family */
export const mlAlgos = () => call<Algo[]>('ml.algos')
/** the families with their algorithms (one family when given) */
export const mlMethods = (family?: number) => call<Family[]>('ml.methods', family == null ? {} : { family })
export const mlSources = () => call<Sources>('ml.sources')
export const mlDatasets = () => call<Dataset[]>('ml.datasets')
export const mlDataset = (id: string) => call<Dataset>('ml.dataset', { id })
export const mlReadDataset = (id: string, columns: string[] = [], lastRows = 20) =>
  call<{ id: string; rows: number; header: string[]; last: string[][] }>('ml.readDataset', { id, columns, lastRows })
/** builds (fetches, writes, describes) a data set: the page's LOAD */
export const mlBuild = (a: BuildArgs) => call<Dataset>('ml.build', a)
/** newest first */
export const mlRuns = () => call<Run[]>('ml.runs')
/** one run, with its live curve (older runs: read back from log.txt) */
export const mlRun = (id: string) => call<Run | null>('ml.run', { id })
/** the agents' ml_run text of a run */
export const mlRunReport = (id: string) => call<string | null>('ml.runReport', { id })
/** the latest rows a finished training wrote (predictions / assignments / equity, embeddings left out) */
export const mlRunRows = (id: string, lastRows = 20) => call<{ file: string; header: string[]; rows: string[][] }>('ml.runRows', { id, lastRows })
export const mlChart = (id: string, most = 0) => call<Chart | null>('ml.chart', { id, most })
/** starts a training on a data set of <data>/ml/datasets; by: "" for the user */
export const mlStart = (job: Record<string, unknown>, datasetId: string, name: string, by = '') => call<{ id: string }>('ml.start', { job, datasetId, name, by })
/** stops the training running now (id: that run, or '' for whichever) */
export const mlStop = (id = '') => call<boolean>('ml.stop', { id })
export const mlRemove = (id: string) => call<boolean>('ml.remove', { id })
/** the run itself first, then the runs like it (same question on the same market, same setup on other markets) */
export const mlSimilar = (id: string) => call<string[]>('ml.similar', { id })
/** the comparison of these runs; or of an agent's ml_compare arguments (args, env) */
export const mlCompare = (runIds: string[], args?: Record<string, unknown>, env?: number) => call<CompareResult>('ml.compare', args ? { args, env } : { runIds })
