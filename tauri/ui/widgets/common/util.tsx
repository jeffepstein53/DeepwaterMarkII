// Shared pieces of the Equities, Quant, Investors and US economy widgets:
//   formatting (money, signed %, compact), a setting kept per widget instance, the ticker box, the stock's bars,
//   a key / contact notice with the way to Sources, and statistics (returns, regression, ADF).
import { useContext, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { t } from '../../core/i18n'
import { get, set } from '../../core/settings'
import { usePageActive } from '../../core/page'
import { search, candles, type Bar } from '../../api/charts'
import { shellHooks } from '../../shell/hooks'
import { openWebLink } from '../../core/ipc'
import { WidgetContext } from '../registry'
import './common.css'

export const tw = (s: string, ...a: unknown[]) => t('widgets', s, ...a)
export const fin = (v: number | null | undefined): v is number => v != null && Number.isFinite(v)
export const errText = (e: unknown) => String((e as { message?: string })?.message ?? e)

/** 1234567 → "1.23M"; with `$` in front for money. */
export function compactNum(v: number | null | undefined, d = 2): string {
  if (!fin(v)) return '—'
  const a = Math.abs(v), s = v < 0 ? '−' : ''
  if (a >= 1e12) return `${s}${(a / 1e12).toFixed(d)}T`
  if (a >= 1e9) return `${s}${(a / 1e9).toFixed(d)}B`
  if (a >= 1e6) return `${s}${(a / 1e6).toFixed(d)}M`
  if (a >= 1e3) return `${s}${(a / 1e3).toFixed(d === 0 ? 0 : 1)}K`
  return `${s}${a.toFixed(a >= 100 ? 0 : d)}`
}
export const money = (v: number | null | undefined, d = 2) => (fin(v) ? (v < 0 ? '−$' + compactNum(-v, d) : '$' + compactNum(v, d)) : '—')
export function signedPct(v: number | null | undefined, d = 2): string {
  if (!fin(v)) return '—'
  const r = Number(v.toFixed(d))
  return `${r > 0 ? '+' : r < 0 ? '−' : ''}${Math.abs(r).toFixed(d)}%`
}
export function fixed(v: number | null | undefined, d = 2): string {
  if (!fin(v)) return '—'
  const r = Number(v.toFixed(d))
  return `${r < 0 ? '−' : ''}${Math.abs(r).toLocaleString(undefined, { minimumFractionDigits: d, maximumFractionDigits: d })}`
}
export const signCls = (v: number | null | undefined, eps = 0) => (!fin(v) || Math.abs(v) <= eps ? 'wq-dim' : v > 0 ? 'wq-up' : 'wq-down')
export const isoDay = (s: string) => Date.parse(s.length === 10 ? s + 'T12:00:00Z' : s)

/** A setting of this widget instance (two copies of a widget on a tab keep their own ticker). */
export function useWidgetSetting<T>(name: string, def: T): [T, (v: T) => void] {
  const { uid } = useContext(WidgetContext)
  const key = `widgets.${uid || 'page'}.${name}`
  const [v, setV] = useState<T>(() => get<T>(key, def))
  return [v, (x: T) => { setV(x); set(key, x) }]
}

/** "US:AAPL" → "AAPL" */
export const bare = (s: string) => s.replace(/^US:/i, '').toUpperCase()

/** A ticker box: type, pick a US stock from the suggestions or press Enter. */
export function TickerBox({ value, onChange, width = 92 }: { value: string; onChange: (sym: string) => void; width?: number }) {
  const [text, setText] = useState(value)
  const [hits, setHits] = useState<{ symbol: string; name: string }[]>([])
  const [open, setOpen] = useState(false)
  const seq = useRef(0)
  // the value now (a blur puts it back 160 ms later: by then a linked widget may have changed it)
  const cur = useRef(value); cur.current = value
  useEffect(() => setText(value), [value])
  useEffect(() => {
    const q = text.trim()
    if (!open || q.length < 1 || q.toUpperCase() === value) { setHits([]); return }
    const n = ++seq.current
    const id = window.setTimeout(() => {
      search(q).then((r) => { if (n === seq.current) setHits(r.filter((h) => h.symbol.startsWith('US:')).slice(0, 8).map((h) => ({ symbol: bare(h.symbol), name: h.name }))) }).catch(() => {})
    }, 220)
    return () => clearTimeout(id)
  }, [text, open])
  const pick = (s: string) => { const v = bare(s.trim()); setOpen(false); setHits([]); if (v && /^[A-Z][A-Z0-9.\-]{0,9}$/.test(v)) onChange(v); else setText(value) }
  return (
    <div className="wq-ticker" style={{ width }}>
      <input value={text} spellCheck={false} onFocus={(e) => { setOpen(true); e.currentTarget.select() }}
        onChange={(e) => setText(e.target.value.toUpperCase())}
        onKeyDown={(e) => { if (e.key === 'Enter') pick(text); if (e.key === 'Escape') { setText(value); setOpen(false) } }}
        onBlur={() => window.setTimeout(() => { setOpen(false); setText(cur.current) }, 160)} />
      {open && hits.length ? (
        <div className="wq-ticker-menu">
          {hits.map((h) => <button key={h.symbol} onMouseDown={(e) => { e.preventDefault(); pick(h.symbol) }}><b>{h.symbol}</b><span>{h.name}</span></button>)}
        </div>
      ) : null}
    </div>
  )
}

/** Daily bars of US symbols, loaded while the page is shown (cached by charts.candles in Rust). */
export function useDaily(symbols: string[], limit = 1300): { bars: Record<string, Bar[]>; error: string; loading: boolean } {
  const active = usePageActive()
  const [bars, setBars] = useState<Record<string, Bar[]>>({})
  const [error, setError] = useState('')
  const [loading, setLoading] = useState(false)
  const key = symbols.join(',')
  useEffect(() => {
    if (!active || !symbols.length) return
    let live = true
    setLoading(true)
    // each symbol shown as it arrives (a scan of a hundred waits on the source's pace), at most every 300 ms
    const out: Record<string, Bar[]> = {}
    const errs: string[] = []
    let timer = 0
    const flush = () => { timer = 0; if (live) { setBars({ ...out }); setError(errs.join(' · ')) } }
    const later = () => { if (!timer) timer = window.setTimeout(flush, 300) }
    Promise.allSettled(symbols.map((s) => candles(s.includes(':') ? s : `US:${s}`, '1D', limit)
      .then((r) => { out[s] = r.candles; later() }, (e) => { errs.push(`${s}: ${errText(e)}`); later() }))).then(() => {
      if (!live) return
      clearTimeout(timer); flush(); setLoading(false)
    })
    return () => { live = false; clearTimeout(timer) }
  }, [key, active, limit])
  return { bars, error, loading }
}

/** A notice for a source that needs the user's key or contact: what it is, the link to get one, the way to Sources. */
export function KeyNotice({ title, lines, link, linkLabel }: { title: string; lines: string[]; link?: string; linkLabel?: string }) {
  return (
    <div className="wq-setup">
      <div className="h">{title}</div>
      {lines.map((l, i) => <p key={i}>{l}</p>)}
      <div className="row">
        {link ? <button className="wq-link" onClick={() => openWebLink(link)}>{linkLabel ?? link} ↗</button> : null}
        <button className="wq-link" onClick={() => shellHooks.navigate('sources/sources')}>{tw('Open Sources')}</button>
      </div>
    </div>
  )
}

/** A loading / error line in the widget's body. */
export function Msg({ children }: { children: ReactNode }) { return <div className="wq-msg">{children}</div> }

/** Period choices of the performance widgets: trading days back (0 = today, against the previous close; -1 = YTD). */
export const PERIODS: [string, number][] = [['1D', 1], ['1W', 5], ['1M', 21], ['3M', 63], ['6M', 126], ['YTD', -1], ['1Y', 252], ['3Y', 756], ['5Y', 1260]]
/** Index of the first bar of a period (YTD: the last close of the previous year). */
export function periodStart(b: Bar[], days: number): number {
  if (!b.length) return 0
  if (days === -1) {
    const y = new Date(b[b.length - 1].time * 1000).getUTCFullYear()
    let i = b.length - 1
    while (i > 0 && new Date(b[i - 1].time * 1000).getUTCFullYear() === y) i--
    return Math.max(0, i - 1)
  }
  return Math.max(0, b.length - 1 - days)
}
export function periodReturn(b: Bar[] | undefined, days: number): number | null {
  if (!b || b.length < 2) return null
  const i = periodStart(b, days), a = b[i].close, z = b[b.length - 1].close
  return a > 0 ? (z / a - 1) * 100 : null
}

// ------------------------------------------------------------------------------------------------ statistics
export const mean = (x: number[]) => (x.length ? x.reduce((a, b) => a + b, 0) / x.length : NaN)
export function std(x: number[]) { const m = mean(x); return Math.sqrt(x.reduce((a, b) => a + (b - m) ** 2, 0) / Math.max(1, x.length - 1)) }
/** Daily simple returns aligned by date: rows where every series has a close on that day. */
export function aligned(series: Bar[][]): { t: number[]; close: number[][] } {
  if (!series.length || series.some((s) => !s.length)) return { t: [], close: series.map(() => []) }
  const day = (x: number) => Math.floor(x / 86400)
  const maps = series.map((s) => new Map(s.map((b) => [day(b.time), b.close])))
  const t = series[0].map((b) => day(b.time)).filter((d) => maps.every((m) => m.has(d)))
  return { t: t.map((d) => d * 86400_000), close: maps.map((m) => t.map((d) => m.get(d)!)) }
}
export const returns = (c: number[]) => c.slice(1).map((v, i) => v / c[i] - 1)
export function corr(a: number[], b: number[]) {
  const n = Math.min(a.length, b.length)
  if (n < 3) return NaN
  const x = a.slice(-n), y = b.slice(-n), ma = mean(x), mb = mean(y)
  let sab = 0, saa = 0, sbb = 0
  for (let i = 0; i < n; i++) { const p = x[i] - ma, q = y[i] - mb; sab += p * q; saa += p * p; sbb += q * q }
  return sab / Math.sqrt(saa * sbb)
}
/** Least squares y = a + b·x with its R², the residuals and the slope's standard error. */
export function ols(x: number[], y: number[]) {
  const n = Math.min(x.length, y.length), mx = mean(x.slice(0, n)), my = mean(y.slice(0, n))
  let sxy = 0, sxx = 0, syy = 0
  for (let i = 0; i < n; i++) { sxy += (x[i] - mx) * (y[i] - my); sxx += (x[i] - mx) ** 2; syy += (y[i] - my) ** 2 }
  const b = sxy / sxx, a = my - b * mx
  const resid = Array.from({ length: n }, (_, i) => y[i] - a - b * x[i])
  const sse = resid.reduce((s, r) => s + r * r, 0)
  const se = Math.sqrt(sse / Math.max(1, n - 2) / sxx)
  return { a, b, r2: syy ? 1 - sse / syy : NaN, resid, se, n }
}
/** Augmented Dickey-Fuller statistic (constant, `lags` lagged differences) of a series; below the 5% critical value
 *  (−2.86 with a constant, MacKinnon) the series is stationary: the pair is cointegrated. */
export function adf(s: number[], lags = 1): number {
  const dy = s.slice(1).map((v, i) => v - s[i])
  const rows: number[][] = [], ys: number[] = []
  for (let t = lags; t < dy.length; t++) {
    rows.push([1, s[t], ...Array.from({ length: lags }, (_, k) => dy[t - 1 - k])])
    ys.push(dy[t])
  }
  const k = rows[0]?.length ?? 0
  if (rows.length < k + 5) return NaN
  // normal equations (X'X) β = X'y, solved by Gauss-Jordan; the statistic is β₁ / se(β₁)
  const xtx = Array.from({ length: k }, (_, i) => Array.from({ length: k }, (_, j) => rows.reduce((a, r) => a + r[i] * r[j], 0)))
  const xty = Array.from({ length: k }, (_, i) => rows.reduce((a, r, n) => a + r[i] * ys[n], 0))
  const inv = invert(xtx)
  if (!inv) return NaN
  const beta = inv.map((r) => r.reduce((a, v, j) => a + v * xty[j], 0))
  const sse = rows.reduce((a, r, n) => a + (ys[n] - r.reduce((q, v, j) => q + v * beta[j], 0)) ** 2, 0)
  const s2 = sse / (rows.length - k)
  return beta[1] / Math.sqrt(s2 * inv[1][1])
}
function invert(m: number[][]): number[][] | null {
  const n = m.length, a = m.map((r, i) => [...r, ...Array.from({ length: n }, (_, j) => (i === j ? 1 : 0))])
  for (let c = 0; c < n; c++) {
    let p = c
    for (let r = c + 1; r < n; r++) if (Math.abs(a[r][c]) > Math.abs(a[p][c])) p = r
    if (Math.abs(a[p][c]) < 1e-12) return null
    ;[a[c], a[p]] = [a[p], a[c]]
    const d = a[c][c]
    for (let j = 0; j < 2 * n; j++) a[c][j] /= d
    for (let r = 0; r < n; r++) if (r !== c) { const f = a[r][c]; for (let j = 0; j < 2 * n; j++) a[r][j] -= f * a[c][j] }
  }
  return a.map((r) => r.slice(n))
}
/** Half-life (days) of a mean-reverting spread: −ln 2 / λ of Δs = α + λ s₋₁. */
export function halfLife(s: number[]): number {
  const { b } = ols(s.slice(0, -1), s.slice(1).map((v, i) => v - s[i]))
  return b < 0 ? -Math.LN2 / b : Infinity
}
export function rsi(c: number[], n = 14): number[] {
  const out: number[] = new Array(c.length).fill(NaN)
  let up = 0, dn = 0
  for (let i = 1; i < c.length; i++) {
    const d = c[i] - c[i - 1], u = Math.max(0, d), v = Math.max(0, -d)
    if (i <= n) { up += u / n; dn += v / n; if (i === n) out[i] = dn ? 100 - 100 / (1 + up / dn) : 100 }
    else { up = (up * (n - 1) + u) / n; dn = (dn * (n - 1) + v) / n; out[i] = dn ? 100 - 100 / (1 + up / dn) : 100 }
  }
  return out
}
export function sma(c: number[], n: number): number { return c.length >= n ? mean(c.slice(-n)) : NaN }
export function atr(b: Bar[], n = 14): number {
  if (b.length < n + 1) return NaN
  const tr = b.slice(1).map((x, i) => Math.max(x.high - x.low, Math.abs(x.high - b[i].close), Math.abs(x.low - b[i].close)))
  return mean(tr.slice(-n))
}

/** A memo of rows sorted by a column the header toggles. */
export function useSorted<T>(rows: T[], init: { key: keyof T | ''; desc: boolean }) {
  const [sort, setSort] = useState(init)
  const sorted = useMemo(() => {
    if (!sort.key) return rows
    const k = sort.key
    return [...rows].sort((a, b) => {
      const x = a[k] as unknown, y = b[k] as unknown
      const nx = typeof x === 'number' && Number.isFinite(x), ny = typeof y === 'number' && Number.isFinite(y)
      if (nx && ny) return sort.desc ? (y as number) - (x as number) : (x as number) - (y as number)
      if (nx !== ny) return nx ? -1 : 1
      return sort.desc ? String(y).localeCompare(String(x)) : String(x).localeCompare(String(y))
    })
  }, [rows, sort])
  const th = (key: keyof T, label: string, left = false) => (
    <th className={`${left ? 'l ' : ''}sort${sort.key === key ? ' on' : ''}`} onClick={() => setSort({ key, desc: sort.key === key ? !sort.desc : true })}>
      {label}{sort.key === key ? (sort.desc ? ' ▾' : ' ▴') : ''}
    </th>
  )
  return { sorted, th }
}
