// AI › ML: helpers shared by the page, its result views, its charts and the comparison (the Qt app's MlPage.cpp helpers).
import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from 'react'
import { t } from '../../../core/i18n'
import { compact as fmtCompact } from '../../../core/format'
import { pal } from '../../../core/theme'
import type { Run } from '../../../api/ml'

/** a text of the Qt context "ai" */
export const T = (s: string, ...a: unknown[]) => t('ai', s, ...a)

const fin = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v)
export const jnum = (v: unknown): number => (fin(v) ? v : NaN)
/** QString::number(v * 100, 'f', dec) + "%", "—" when not finite */
export const pct = (v: number | null | undefined, dec = 1) => (fin(v) ? (v * 100).toFixed(dec) + '%' : '—')
export const fixed = (v: number | null | undefined, dec = 4) => (fin(v) ? v.toFixed(dec) : '—')
/** a return; above +1,000 % as a multiple ("×98.4M") */
export function ret(v: number | null | undefined): string {
  if (!fin(v)) return '—'
  if (v >= 10) return '×' + fmtCompact(1 + v, 1)
  return (v >= 0 ? '+' : '') + (v * 100).toFixed(1) + '%'
}
/** QString::number(v, 'g', prec) */
export function g(v: number, prec = 6): string {
  if (!Number.isFinite(v)) return String(v)
  if (v === 0) return '0'
  const e = Math.floor(Math.log10(Math.abs(Number(v.toPrecision(prec)))))
  if (e < -4 || e >= prec) {
    const [m, x] = v.toExponential(prec - 1).split('e')
    const mm = m.includes('.') ? m.replace(/0+$/, '').replace(/\.$/, '') : m
    const n = Number(x)
    return `${mm}e${n < 0 ? '-' : '+'}${String(Math.abs(n)).padStart(2, '0')}`
  }
  const s = v.toFixed(Math.max(0, prec - 1 - e))
  return s.includes('.') ? s.replace(/0+$/, '').replace(/\.$/, '') : s
}
export const roundInt = (v: number) => Math.round(v)

export const FAMILIES = ['supervised', 'unsupervised', 'semi_supervised', 'self_supervised', 'reinforcement']

export interface Transform { id: string; label: string }
export function transforms(): Transform[] {
  return [
    { id: 'raw', label: T('value') }, { id: 'change', label: T('change') }, { id: 'pct_change', label: T('% change') },
    { id: 'direction', label: T('direction (up / down)') },
    // how much it moves, not where: judged against the HAR and EWMA references
    { id: 'realized_vol', label: T('realized volatility') }, { id: 'range', label: T('range (high − low)') },
    { id: 'abs_return', label: T('size of the move') }, { id: 'big_move', label: T('big move (yes / no)') },
  ]
}
export const transformLabel = (id: string) => transforms().find((x) => x.id === id)?.label ?? id

/** Group colours: a fixed set of hues (theme colours collapse on light themes); noise / normal rows grey. */
const HUES = ['#f2c94c', '#2bd1c4', '#e46a6a', '#7a8cff', '#b37bff', '#6cc96c', '#ff9f43', '#5ec8ff', '#e98ad8', '#c9b37a']
export function groupColor(label: number): string {
  if (label < 0) return pal().textMute
  return HUES[label % 10]
}
export function groupName(label: number, kind: string): string {
  if (kind === 'anomaly') return label ? T('UNUSUAL') : T('NORMAL')
  return label < 0 ? T('NOISE') : T('GROUP %1', label + 1)
}

/** What a run predicts, trades or groups, in words (COMPARE's group titles). */
export function runQuestion(r: Run): string {
  const fam = r.job.family ?? 'supervised'
  const res = r.result ?? {}
  if (fam === 'reinforcement')
    return T('trades %1 (%2, cost %3 bp)', res.price ?? r.job.target ?? '', res.positions ?? '', jnum(res.cost_bp).toFixed(1))
  if (fam === 'unsupervised') {
    const kind = res.kind ?? ''
    const n = (res.features ?? []).length
    return kind === 'clustering' ? T('groups the rows on %1 feature(s)', n) : kind === 'anomaly' ? T('looks for unusual rows on %1 feature(s)', n) : T('maps the rows on %1 feature(s)', n)
  }
  if (fam === 'self_supervised') {
    const pr = res.probe ?? {}
    return T('embeddings; probe: %1 of %2, %3 row(s) ahead', transformLabel(pr.transform ?? ''), pr.target ?? '', pr.horizon ?? 0)
  }
  const q = T('predicts the %1 of %2, %3 row(s) ahead', transformLabel(r.job.target_transform ?? 'raw'), r.job.target ?? '', r.job.horizon ?? 1)
  return fam === 'semi_supervised' ? T('semi-supervised') + ' · ' + q : q
}

export function stateName(s: string): string {
  return s === 'running' ? T('RUNNING') : s === 'done' ? T('DONE') : s === 'failed' ? T('FAILED') : T('STOPPED')
}
export const isMac = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform)

/** "dd MMM HH:mm" of a run's creation (Qt's C-locale month names) */
const MON = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec']
export function created(s: string): string {
  const m = /^(\d{4})-(\d\d)-(\d\d)T(\d\d):(\d\d)/.exec(s)
  return m ? `${m[3]} ${MON[Number(m[2]) - 1]} ${m[4]}:${m[5]}` : s
}

// ------------------------------------------------------------------------------------------------ small widgets
/** the Qt page's buttons: primary (accent, filled) or secondary (outlined) */
export function Btn({ text, primary, disabled, onClick, tip, style }: { text: string; primary?: boolean; disabled?: boolean; onClick?: () => void; tip?: string; style?: CSSProperties }) {
  return <button className={primary ? 'ml-btn primary' : 'ml-btn'} disabled={disabled} onClick={onClick} title={tip} style={style}>{text}</button>
}
export function Micro({ children, style }: { children: ReactNode; style?: CSSProperties }) {
  return <div className="ml-micro" style={style}>{children}</div>
}
export function Select<V extends string | number>({ value, options, onChange, disabled, style, className }: {
  value: V; options: { value: V; label: string; disabled?: boolean }[]; onChange: (v: V) => void; disabled?: boolean; style?: CSSProperties; className?: string
}) {
  return (
    <span className={'ml-select' + (disabled ? ' dis' : '') + (className ? ' ' + className : '')} style={style}>
      <select value={String(value)} disabled={disabled} onChange={(e) => {
        const o = options.find((x) => String(x.value) === e.target.value)
        if (o) onChange(o.value)
      }}>
        {options.map((o) => <option key={String(o.value)} value={String(o.value)} disabled={o.disabled}>{o.label}</option>)}
      </select>
    </span>
  )
}
/** The width Qt gives a QComboBox (AdjustToContentsOnFirstShow): its longest item in the field's font, plus the frame and the
 *  arrow. */
export function comboWidth(labels: string[], px = 12): number {
  const g = document.createElement('canvas').getContext('2d')
  if (!g) return 0
  const mono = getComputedStyle(document.documentElement).getPropertyValue('--mono').trim() || 'monospace'
  g.font = `${px}px ${mono}`
  return Math.ceil(Math.max(0, ...labels.map((l) => g.measureText(l).width))) + 36
}
/** QSpinBox / QDoubleSpinBox: a number kept in [min, max], with a suffix */
export function Spin({ value, min, max, step = 1, decimals = 0, suffix = '', onChange, disabled, style }: {
  value: number; min: number; max: number; step?: number; decimals?: number; suffix?: string; onChange: (v: number) => void; disabled?: boolean; style?: CSSProperties
}) {
  const [text, setText] = useState(value.toFixed(decimals))
  const focused = useRef(false)
  useEffect(() => { if (!focused.current) setText(value.toFixed(decimals)) }, [value, decimals])
  const commit = (s: string) => {
    let v = Number(s.replace(',', '.'))
    if (!Number.isFinite(v)) v = value
    v = Math.max(min, Math.min(max, v))
    v = Number(v.toFixed(decimals))
    setText(v.toFixed(decimals))
    if (v !== value) onChange(v)
  }
  const bump = (d: number) => { const v = Math.max(min, Math.min(max, Number((value + d * step).toFixed(decimals)))); if (v !== value) onChange(v) }
  return (
    <span className={'ml-spin' + (disabled ? ' dis' : '')} style={style}>
      <input value={text} disabled={disabled} inputMode="decimal" style={{ width: `${Math.max(1, text.length) + 0.2}ch` }}
        onFocus={() => { focused.current = true }}
        onBlur={(e) => { focused.current = false; commit(e.target.value) }}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === 'Enter') commit((e.target as HTMLInputElement).value)
          else if (e.key === 'ArrowUp') { e.preventDefault(); bump(1) } else if (e.key === 'ArrowDown') { e.preventDefault(); bump(-1) }
        }} />
      {suffix ? <span className="sfx">{suffix}</span> : null}
      <span className="arrows">
        <i onMouseDown={(e) => { e.preventDefault(); if (!disabled) bump(1) }}>▴</i>
        <i onMouseDown={(e) => { e.preventDefault(); if (!disabled) bump(-1) }}>▾</i>
      </span>
    </span>
  )
}
