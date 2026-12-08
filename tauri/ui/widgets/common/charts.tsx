// Painted charts of the Equities, Quant, Investors and US economy widgets, in the theme's colours (core/canvas.ts):
//   LineChart   time series (x = ms), several lines or one area, hover crosshair with every series' value
//   BarChart    categories × groups (grouped, or stacked), negative values below the zero line
//   Donut       parts of a whole, the legend beside it
//   Gauge       a 0–100 reading on a half circle in zones (fear → greed)
//   Treemap     squarified rectangles (value = area), coloured by the caller, labels where they fit
//   Histogram   a distribution's bins
// Every chart fills its box's width; give it a height. Numbers are formatted by the caller's fmt.
import { useMemo, useRef, useState, type ReactNode } from 'react'
import { useCanvas } from '../../core/canvas'
import { pal, alpha, mix } from '../../core/theme'
import { date } from '../../core/format'

/** Distinct series colours that read on the dark and the light themes. The first is the theme's accent. */
const SERIES = ['#4fa3ff', '#3ecf8e', '#e5646e', '#b48cff', '#35c2d6', '#ff8a3d', '#9fb3c8', '#ff6fb5', '#7bd389', '#c0845a', '#d7c94a']
export const seriesColor = (i: number) => (i === 0 ? pal().accent : SERIES[(i - 1) % SERIES.length])

const FONT = '10px "JetBrains Mono", ui-monospace, monospace'

function niceStep(span: number, n: number) {
  const raw = span / Math.max(1, n)
  const p = Math.pow(10, Math.floor(Math.log10(raw || 1)))
  const m = raw / p
  return (m < 1.5 ? 1 : m < 3 ? 2 : m < 7 ? 5 : 10) * p
}
function ticks(lo: number, hi: number, n: number): number[] {
  if (!(hi > lo)) return [lo]
  const s = niceStep(hi - lo, n)
  const out: number[] = []
  for (let v = Math.ceil(lo / s) * s; v <= hi + s * 1e-9; v += s) out.push(Math.abs(v) < s * 1e-9 ? 0 : v)
  return out
}
function timeLabel(t: number, span: number) {
  const day = 86400_000
  if (span < 3 * day) return date(t, { hour: '2-digit', minute: '2-digit' })
  if (span < 300 * day) return date(t, { day: '2-digit', month: 'short' })
  if (span < 3 * 365 * day) return date(t, { month: 'short', year: '2-digit' })
  return date(t, { year: 'numeric' })
}

export interface Line { label: string; color?: string; points: [number, number][]; dashed?: boolean; width?: number }

/** Time series. `area`: the first series filled down to its baseline. `zero`: a line at 0 (returns, spreads).
 *  `bands`: horizontal shaded zones [from, to, colour]. `marks`: vertical marks [t, colour]. */
export function LineChart(props: {
  series: Line[]; height: number; fmt: (v: number) => string; area?: boolean; zero?: boolean; log?: boolean
  bands?: [number, number, string][]; hlines?: [number, string][]; xFmt?: (t: number) => string; yMin?: number; yMax?: number
  /** the series' names under the chart (default: when there are several) */ legend?: boolean
}) {
  const { series, height, fmt, area, zero, bands, hlines, xFmt, yMin, yMax } = props
  const legend = props.legend ?? (series.length > 1 && series.some((s) => s.label))
  const [hover, setHover] = useState<number | null>(null)
  const geo = useRef({ x0: 0, x1: 0, t0: 0, t1: 0 })
  const box = useMemo(() => {
    let t0 = Infinity, t1 = -Infinity, lo = Infinity, hi = -Infinity
    for (const s of series) for (const [t, v] of s.points) {
      if (!Number.isFinite(v)) continue
      t0 = Math.min(t0, t); t1 = Math.max(t1, t); lo = Math.min(lo, v); hi = Math.max(hi, v)
    }
    if (zero) { lo = Math.min(lo, 0); hi = Math.max(hi, 0) }
    for (const b of bands ?? []) { lo = Math.min(lo, b[0]); hi = Math.max(hi, b[1]) }
    if (yMin != null) lo = yMin
    if (yMax != null) hi = yMax
    if (lo === hi) { lo -= 1; hi += 1 }
    const pad = (hi - lo) * 0.06
    return { t0, t1, lo: yMin != null ? lo : lo - pad, hi: yMax != null ? hi : hi + pad }
  }, [series, zero, bands, yMin, yMax])
  const ref = useCanvas((g, w, h) => {
    const p = pal()
    if (!Number.isFinite(box.t0)) return
    g.font = FONT
    const yt = ticks(box.lo, box.hi, Math.max(2, Math.floor(h / 40)))
    const lw = Math.max(...yt.map((v) => g.measureText(fmt(v)).width)) + 8
    const x0 = 4, x1 = w - lw, y0 = 6, y1 = h - 16
    geo.current = { x0, x1, t0: box.t0, t1: box.t1 }
    const X = (t: number) => x0 + ((t - box.t0) / Math.max(1, box.t1 - box.t0)) * (x1 - x0)
    const Y = (v: number) => y1 - ((v - box.lo) / (box.hi - box.lo)) * (y1 - y0)
    for (const [a, b, c] of bands ?? []) { g.fillStyle = c; g.fillRect(x0, Y(b), x1 - x0, Y(a) - Y(b)) }
    g.strokeStyle = p.grid; g.lineWidth = 1; g.fillStyle = p.textMute; g.textAlign = 'left'; g.textBaseline = 'middle'
    for (const v of yt) {
      const y = Math.round(Y(v)) + 0.5
      g.beginPath(); g.moveTo(x0, y); g.lineTo(x1, y); g.stroke()
      g.fillText(fmt(v), x1 + 6, y)
    }
    if (zero && box.lo < 0 && box.hi > 0) { g.strokeStyle = p.textFaint; g.beginPath(); g.moveTo(x0, Math.round(Y(0)) + 0.5); g.lineTo(x1, Math.round(Y(0)) + 0.5); g.stroke() }
    for (const [v, c] of hlines ?? []) { g.strokeStyle = c; g.setLineDash([4, 3]); g.beginPath(); g.moveTo(x0, Math.round(Y(v)) + 0.5); g.lineTo(x1, Math.round(Y(v)) + 0.5); g.stroke(); g.setLineDash([]) }
    // time axis
    g.textBaseline = 'alphabetic'; g.textAlign = 'center'; g.fillStyle = p.textMute
    const span = box.t1 - box.t0, n = Math.max(2, Math.floor((x1 - x0) / 90))
    for (let i = 0; i <= n; i++) {
      const t = box.t0 + (span * i) / n
      g.textAlign = i === 0 ? 'left' : i === n ? 'right' : 'center'
      g.fillText(xFmt ? xFmt(t) : timeLabel(t, span), X(t), h - 3)
    }
    series.forEach((s, i) => {
      const c = s.color ?? seriesColor(i)
      const pts = s.points.filter((q) => Number.isFinite(q[1]))
      if (!pts.length) return
      if (area && i === 0) {
        const base = Y(Math.max(box.lo, Math.min(box.hi, zero ? 0 : box.lo)))
        const gr = g.createLinearGradient(0, y0, 0, y1)
        gr.addColorStop(0, alpha(c, 90)); gr.addColorStop(1, alpha(c, 8))
        g.fillStyle = gr; g.beginPath(); g.moveTo(X(pts[0][0]), base)
        for (const [t, v] of pts) g.lineTo(X(t), Y(v))
        g.lineTo(X(pts[pts.length - 1][0]), base); g.closePath(); g.fill()
      }
      g.strokeStyle = c; g.lineWidth = s.width ?? 1.5; g.lineJoin = 'round'
      if (s.dashed) g.setLineDash([5, 3])
      g.beginPath()
      pts.forEach(([t, v], k) => (k ? g.lineTo(X(t), Y(v)) : g.moveTo(X(t), Y(v))))
      g.stroke(); g.setLineDash([])
    })
    if (hover != null) {
      const x = X(hover)
      g.strokeStyle = p.borderHi; g.lineWidth = 1; g.beginPath(); g.moveTo(Math.round(x) + 0.5, y0); g.lineTo(Math.round(x) + 0.5, y1); g.stroke()
      series.forEach((s, i) => {
        const q = nearest(s.points, hover)
        if (!q) return
        g.fillStyle = s.color ?? seriesColor(i); g.beginPath(); g.arc(X(q[0]), Y(q[1]), 3, 0, Math.PI * 2); g.fill()
      })
    }
  }, [series, box, hover, fmt, bands, hlines, zero, area])
  const tip = hover != null ? series.map((s, i) => ({ s, i, q: nearest(s.points, hover) })).filter((x) => x.q) : []
  return (
    <div className="wq-chart" style={{ minHeight: height }}>
      <canvas ref={ref} style={{ width: '100%', height }}
        onMouseMove={(e) => {
          const r = e.currentTarget.getBoundingClientRect(), { x0, x1, t0, t1 } = geo.current
          const f = Math.max(0, Math.min(1, (e.clientX - r.left - x0) / Math.max(1, x1 - x0)))
          setHover(t0 + f * (t1 - t0))
        }}
        onMouseLeave={() => setHover(null)} />
      {hover != null && tip.length ? (
        <div className="wq-tip" style={{ [hoverSide(geo.current, hover)]: 8 }}>
          <div className="d">{date(tip[0].q![0], { day: '2-digit', month: 'short', year: 'numeric' })}</div>
          {tip.slice(0, 10).map(({ s, i, q }) => (
            <div key={i}><i style={{ background: s.color ?? seriesColor(i) }} />{s.label ? <span>{s.label}</span> : null}<b>{fmt(q![1])}</b></div>
          ))}
        </div>
      ) : null}
      {legend ? <Legend items={series.map((s, i) => [s.label, s.color ?? seriesColor(i)])} /> : null}
    </div>
  )
}
function Legend({ items }: { items: [string, string][] }) {
  return <div className="wq-legend" style={{ marginTop: 3 }}>{items.map(([l, c], i) => <span key={i}><i style={{ background: c }} />{l}</span>)}</div>
}
function hoverSide(g: { x0: number; x1: number; t0: number; t1: number }, t: number): 'left' | 'right' {
  return (t - g.t0) / Math.max(1, g.t1 - g.t0) > 0.5 ? 'left' : 'right'
}
export function nearest(points: [number, number][], t: number): [number, number] | null {
  if (!points.length) return null
  let lo = 0, hi = points.length - 1
  while (hi - lo > 1) { const m = (lo + hi) >> 1; if (points[m][0] <= t) lo = m; else hi = m }
  const q = Math.abs(points[lo][0] - t) <= Math.abs(points[hi][0] - t) ? points[lo] : points[hi]
  return Number.isFinite(q[1]) ? q : null
}

export interface BarGroup { label: string; color?: string; values: (number | null)[] }
/** Bars by category. `stacked`: groups on top of each other. `colorBySign`: one group coloured up / down. */
export function BarChart(props: {
  labels: string[]; groups: BarGroup[]; height: number; fmt: (v: number) => string; stacked?: boolean; colorBySign?: boolean
  horizontal?: boolean; showValues?: boolean; legend?: boolean
}) {
  const { labels, groups, height, fmt, stacked, colorBySign, horizontal, showValues } = props
  const legend = props.legend ?? (groups.length > 1 && groups.some((g) => g.label))
  const [hover, setHover] = useState<number | null>(null)
  const geo = useRef({ x0: 0, x1: 0, n: 1, y0: 0, y1: 0 })
  const ref = useCanvas((g, w, h) => {
    const p = pal()
    g.font = FONT
    let lo = 0, hi = 0
    labels.forEach((_, k) => {
      if (stacked) {
        let pos = 0, neg = 0
        for (const gr of groups) { const v = gr.values[k]; if (v != null && Number.isFinite(v)) { if (v >= 0) pos += v; else neg += v } }
        hi = Math.max(hi, pos); lo = Math.min(lo, neg)
      } else for (const gr of groups) { const v = gr.values[k]; if (v != null && Number.isFinite(v)) { hi = Math.max(hi, v); lo = Math.min(lo, v) } }
    })
    if (hi === lo) hi = lo + 1
    const n = labels.length
    if (horizontal) {
      const lw = Math.min(w * 0.42, Math.max(...labels.map((l) => g.measureText(l).width)) + 8)
      const vw = showValues ? Math.max(...labels.map((_, k) => g.measureText(fmt(groups[0].values[k] ?? 0)).width)) + 8 : 0
      const x0 = lw, x1 = w - vw - 4, rowH = h / Math.max(1, n)
      geo.current = { x0: 0, x1: w, n, y0: 0, y1: h }
      const X = (v: number) => x0 + ((v - lo) / (hi - lo)) * (x1 - x0)
      labels.forEach((l, k) => {
        const yc = k * rowH + rowH / 2
        if (hover === k) { g.fillStyle = p.rowHover; g.fillRect(0, k * rowH, w, rowH) }
        g.fillStyle = p.textDim; g.textAlign = 'left'; g.textBaseline = 'middle'
        g.fillText(ellipsis(g, l, lw - 8), 0, yc)
        const v = groups[0].values[k]
        if (v == null || !Number.isFinite(v)) return
        g.fillStyle = groups[0].color ?? (colorBySign ? (v >= 0 ? p.up : p.down) : seriesColor(0))
        const a = X(Math.max(lo, 0) === 0 ? 0 : lo), b = X(v)
        const bh = Math.max(3, Math.min(14, rowH * 0.62))
        g.fillRect(Math.min(a, b), yc - bh / 2, Math.max(1, Math.abs(b - a)), bh)
        if (showValues) { g.fillStyle = p.text; g.textAlign = 'right'; g.fillText(fmt(v), w, yc) }
      })
      return
    }
    const yt = ticks(lo, hi, Math.max(2, Math.floor(h / 40)))
    const lw = Math.max(...yt.map((v) => g.measureText(fmt(v)).width)) + 8
    const x0 = 2, x1 = w - lw, y0 = 6, y1 = h - 16
    geo.current = { x0, x1, n, y0, y1 }
    const Y = (v: number) => y1 - ((v - lo) / (hi - lo)) * (y1 - y0)
    g.strokeStyle = p.grid; g.fillStyle = p.textMute; g.textBaseline = 'middle'; g.textAlign = 'left'
    for (const v of yt) { const y = Math.round(Y(v)) + 0.5; g.beginPath(); g.moveTo(x0, y); g.lineTo(x1, y); g.stroke(); g.fillText(fmt(v), x1 + 6, y) }
    const slot = (x1 - x0) / Math.max(1, n)
    const every = Math.max(1, Math.ceil(n / Math.max(1, (x1 - x0) / 46)))
    labels.forEach((l, k) => {
      const sx = x0 + k * slot
      if (hover === k) { g.fillStyle = p.rowHover; g.fillRect(sx, y0, slot, y1 - y0) }
      const inner = slot * 0.74, gx = sx + (slot - inner) / 2
      let pos = 0, neg = 0
      groups.forEach((gr, j) => {
        const v = gr.values[k]
        if (v == null || !Number.isFinite(v)) return
        g.fillStyle = gr.color ?? (colorBySign ? (v >= 0 ? p.up : p.down) : seriesColor(j))
        if (stacked) {
          const base = v >= 0 ? pos : neg
          const a = Y(base), b = Y(base + v)
          g.fillRect(gx, Math.min(a, b), inner, Math.max(1, Math.abs(b - a)))
          if (v >= 0) pos += v; else neg += v
        } else {
          const bw = inner / groups.length
          const a = Y(0), b = Y(v)
          g.fillRect(gx + j * bw, Math.min(a, b), Math.max(1, bw - 1), Math.max(1, Math.abs(b - a)))
        }
      })
      if (k % every === 0) { g.fillStyle = p.textMute; g.textAlign = 'center'; g.textBaseline = 'alphabetic'; g.fillText(l, sx + slot / 2, h - 3) }
    })
  }, [labels, groups, hover, stacked, colorBySign, horizontal])
  return (
    <div className="wq-chart" style={{ minHeight: height }}>
      <canvas ref={ref} style={{ width: '100%', height }}
        onMouseMove={(e) => {
          const r = e.currentTarget.getBoundingClientRect(), gm = geo.current
          const k = horizontal ? Math.floor(((e.clientY - r.top) / Math.max(1, r.height)) * gm.n)
            : Math.floor(((e.clientX - r.left - gm.x0) / Math.max(1, gm.x1 - gm.x0)) * gm.n)
          setHover(k >= 0 && k < gm.n ? k : null)
        }}
        onMouseLeave={() => setHover(null)} />
      {hover != null && !(horizontal && showValues) ? (
        <div className="wq-tip" style={{ [hover / Math.max(1, labels.length) > 0.5 ? 'left' : 'right']: 8 }}>
          <div className="d">{labels[hover]}</div>
          {groups.map((gr, j) => (gr.values[hover] == null ? null : (
            <div key={j}><i style={{ background: gr.color ?? (colorBySign ? ((gr.values[hover] ?? 0) >= 0 ? pal().up : pal().down) : seriesColor(j)) }} />
              {gr.label ? <span>{gr.label}</span> : null}<b>{fmt(gr.values[hover]!)}</b></div>
          )))}
        </div>
      ) : null}
      {legend ? <Legend items={groups.map((g, j) => [g.label, g.color ?? seriesColor(j)])} /> : null}
    </div>
  )
}
function ellipsis(g: CanvasRenderingContext2D, s: string, w: number) {
  if (g.measureText(s).width <= w) return s
  let t = s
  while (t.length > 1 && g.measureText(t + '…').width > w) t = t.slice(0, -1)
  return t + '…'
}

/** Parts of a whole; the legend lists each part with its share. */
export function Donut(props: { parts: { label: string; value: number; color?: string }[]; size: number; center?: ReactNode; fmt?: (v: number) => string }) {
  const { parts, size, center, fmt } = props
  const total = parts.reduce((s, x) => s + Math.max(0, x.value), 0)
  const ref = useCanvas((g, w, h) => {
    const r = Math.min(w, h) / 2 - 2, cx = w / 2, cy = h / 2
    let a = -Math.PI / 2
    parts.forEach((x, i) => {
      if (!(x.value > 0) || !total) return
      const da = (x.value / total) * Math.PI * 2
      g.fillStyle = x.color ?? seriesColor(i)
      g.beginPath(); g.moveTo(cx, cy); g.arc(cx, cy, r, a, a + da); g.closePath(); g.fill()
      a += da
    })
    g.globalCompositeOperation = 'destination-out'
    g.beginPath(); g.arc(cx, cy, r * 0.62, 0, Math.PI * 2); g.fill()
    g.globalCompositeOperation = 'source-over'
  }, [parts])
  return (
    <div className="wq-donut">
      <div className="wq-donut-ring" style={{ width: size, height: size }}>
        <canvas ref={ref} style={{ width: size, height: size }} />
        {center ? <div className="c">{center}</div> : null}
      </div>
      <div className="wq-legend col">
        {parts.map((x, i) => (
          <span key={i}><i style={{ background: x.color ?? seriesColor(i) }} />{x.label}
            <b>{total ? `${((x.value / total) * 100).toFixed(1)}%` : '—'}{fmt ? ` · ${fmt(x.value)}` : ''}</b></span>
        ))}
      </div>
    </div>
  )
}

/** A 0–100 reading on a half circle: red (fear) → green (greed). */
export function Gauge({ value, size, label }: { value: number | null; size: number; label?: string }) {
  const ref = useCanvas((g, w, h) => {
    const p = pal()
    const r = Math.min(w / 2, h) - 8, cx = w / 2, cy = h - 4
    const zones = [p.down, mix(p.down, p.warn, 0.5), p.warn, mix(p.warn, p.up, 0.5), p.up]
    zones.forEach((c, i) => {
      g.strokeStyle = c; g.lineWidth = Math.max(6, r * 0.16)
      g.beginPath(); g.arc(cx, cy, r, Math.PI + (i * Math.PI) / 5 + 0.02, Math.PI + ((i + 1) * Math.PI) / 5 - 0.02); g.stroke()
    })
    if (value == null) return
    const a = Math.PI + (Math.max(0, Math.min(100, value)) / 100) * Math.PI
    g.strokeStyle = p.text; g.lineWidth = 2.5; g.lineCap = 'round'
    g.beginPath(); g.moveTo(cx, cy); g.lineTo(cx + Math.cos(a) * r * 0.8, cy + Math.sin(a) * r * 0.8); g.stroke()
    g.fillStyle = p.text; g.beginPath(); g.arc(cx, cy, 4, 0, Math.PI * 2); g.fill()
  }, [value])
  return (
    <div className="wq-gauge" style={{ width: size }}>
      <canvas ref={ref} style={{ width: size, height: size / 2 + 6 }} />
      <div className="v">{value == null ? '—' : Math.round(value)}</div>
      {label ? <div className="l">{label}</div> : null}
    </div>
  )
}

export interface TreeNode { id: string; label: string; value: number; color: string; sub?: string; group?: string }
export interface Rect { x: number; y: number; w: number; h: number }
/** Squarified treemap layout (Bruls, Huizing, van Wijk) of values in a rect, largest first. */
export function squarify(values: number[], r: Rect): Rect[] {
  const idx = values.map((v, i) => [v, i] as [number, number]).filter((x) => x[0] > 0).sort((a, b) => b[0] - a[0])
  const out: Rect[] = values.map(() => ({ x: 0, y: 0, w: 0, h: 0 }))
  const total = idx.reduce((s, x) => s + x[0], 0)
  if (!total || r.w <= 0 || r.h <= 0) return out
  const scale = (r.w * r.h) / total
  let rest = { ...r }, row: [number, number][] = [], i = 0
  const worst = (row: [number, number][], side: number) => {
    const s = row.reduce((a, x) => a + x[0] * scale, 0)
    let max = 0, min = Infinity
    for (const x of row) { max = Math.max(max, x[0] * scale); min = Math.min(min, x[0] * scale) }
    return Math.max((side * side * max) / (s * s), (s * s) / (side * side * min))
  }
  const lay = (row: [number, number][]) => {
    const s = row.reduce((a, x) => a + x[0] * scale, 0)
    if (rest.w >= rest.h) {
      const cw = s / rest.h
      let y = rest.y
      for (const x of row) { const hh = (x[0] * scale) / cw; out[x[1]] = { x: rest.x, y, w: cw, h: hh }; y += hh }
      rest = { x: rest.x + cw, y: rest.y, w: rest.w - cw, h: rest.h }
    } else {
      const ch = s / rest.w
      let x0 = rest.x
      for (const x of row) { const ww = (x[0] * scale) / ch; out[x[1]] = { x: x0, y: rest.y, w: ww, h: ch }; x0 += ww }
      rest = { x: rest.x, y: rest.y + ch, w: rest.w, h: rest.h - ch }
    }
  }
  while (i < idx.length) {
    const side = Math.min(rest.w, rest.h)
    const next = [...row, idx[i]]
    if (!row.length || worst(next, side) <= worst(row, side)) { row = next; i++ }
    else { lay(row); row = [] }
  }
  if (row.length) lay(row)
  return out
}

/** Groups (sectors) laid out first, then their members inside; the group's name across its top. */
export function Treemap(props: { nodes: TreeNode[]; height: number; onPick?: (n: TreeNode) => void; tip?: (n: TreeNode) => string }) {
  const { nodes, height, onPick, tip } = props
  const [hover, setHover] = useState<number>(-1)
  const [mouse, setMouse] = useState<{ x: number; y: number } | null>(null)
  const rects = useRef<{ r: Rect; i: number }[]>([])
  const ref = useCanvas((g, w, h) => {
    const p = pal()
    g.font = FONT
    const groups = new Map<string, number[]>()
    nodes.forEach((n, i) => { const k = n.group ?? ''; if (!groups.has(k)) groups.set(k, []); groups.get(k)!.push(i) })
    const keys = [...groups.keys()]
    const gr = squarify(keys.map((k) => groups.get(k)!.reduce((s, i) => s + nodes[i].value, 0)), { x: 0, y: 0, w, h })
    rects.current = []
    keys.forEach((k, gi) => {
      const R = gr[gi]
      if (R.w < 2 || R.h < 2) return
      const head = k && R.h > 40 && R.w > 40 ? 13 : 0
      const inner = { x: R.x + 1, y: R.y + head + 1, w: R.w - 2, h: R.h - head - 2 }
      const ids = groups.get(k)!
      const rs = squarify(ids.map((i) => nodes[i].value), inner)
      ids.forEach((i, j) => {
        const r = rs[j], n = nodes[i]
        if (r.w < 1 || r.h < 1) return
        rects.current.push({ r, i })
        g.fillStyle = n.color; g.fillRect(r.x, r.y, r.w, r.h)
        g.strokeStyle = p.bg; g.lineWidth = 1; g.strokeRect(r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1)
        if (i === hover) { g.strokeStyle = p.text; g.lineWidth = 2; g.strokeRect(r.x + 1, r.y + 1, r.w - 2, r.h - 2) }
        if (r.w > 30 && r.h > 16) {
          const big = Math.min(16, Math.max(9, Math.sqrt(r.w * r.h) / 6))
          g.fillStyle = '#ffffff'; g.textAlign = 'center'; g.textBaseline = 'middle'
          g.font = `700 ${big}px "JetBrains Mono", ui-monospace, monospace`
          const two = n.sub && r.h > big * 2.6
          g.fillText(ellipsis(g, n.label, r.w - 4), r.x + r.w / 2, r.y + r.h / 2 - (two ? big * 0.55 : 0))
          if (two) { g.font = `${Math.max(8, big * 0.72)}px "JetBrains Mono", ui-monospace, monospace`; g.fillStyle = 'rgba(255,255,255,0.85)'; g.fillText(n.sub!, r.x + r.w / 2, r.y + r.h / 2 + big * 0.6) }
        }
      })
      if (head) {
        g.fillStyle = p.panel; g.fillRect(R.x, R.y, R.w, head)
        g.font = `600 9.5px "JetBrains Mono", ui-monospace, monospace`; g.fillStyle = p.textDim; g.textAlign = 'left'; g.textBaseline = 'middle'
        g.fillText(ellipsis(g, k.toUpperCase(), R.w - 6), R.x + 3, R.y + head / 2 + 0.5)
      }
    })
  }, [nodes, hover])
  const hit = (x: number, y: number) => rects.current.find(({ r }) => x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h)?.i ?? -1
  return (
    <div className="wq-chart" style={{ height }}>
      <canvas ref={ref} style={{ width: '100%', height, cursor: onPick ? 'pointer' : 'default' }}
        onMouseMove={(e) => { const r = e.currentTarget.getBoundingClientRect(); const x = e.clientX - r.left, y = e.clientY - r.top; setHover(hit(x, y)); setMouse({ x, y }) }}
        onMouseLeave={() => { setHover(-1); setMouse(null) }}
        onClick={() => { if (hover >= 0 && onPick) onPick(nodes[hover]) }} />
      {hover >= 0 && mouse && tip ? (
        <div className="wq-tip" style={{ left: Math.min(mouse.x + 12, 9999), top: mouse.y + 12, right: 'auto' }}><div style={{ whiteSpace: 'pre-line' }}>{tip(nodes[hover])}</div></div>
      ) : null}
    </div>
  )
}

/** A distribution's bins; `mark` draws a vertical line (the latest value). */
export function Histogram({ values, bins, height, fmt, mark }: { values: number[]; bins: number; height: number; fmt: (v: number) => string; mark?: number }) {
  const ref = useCanvas((g, w, h) => {
    const p = pal()
    const v = values.filter(Number.isFinite)
    if (!v.length) return
    const lo = Math.min(...v), hi = Math.max(...v), step = (hi - lo) / bins || 1
    const counts = new Array(bins).fill(0)
    for (const x of v) counts[Math.min(bins - 1, Math.floor((x - lo) / step))]++
    const max = Math.max(...counts)
    const y1 = h - 14, bw = w / bins
    counts.forEach((c, i) => {
      const mid = lo + (i + 0.5) * step
      g.fillStyle = mid >= 0 ? alpha(p.up, 200) : alpha(p.down, 200)
      const bh = (c / max) * (y1 - 4)
      g.fillRect(i * bw + 0.5, y1 - bh, Math.max(1, bw - 1), bh)
    })
    g.font = FONT; g.fillStyle = p.textMute; g.textBaseline = 'alphabetic'
    g.textAlign = 'left'; g.fillText(fmt(lo), 0, h - 2)
    g.textAlign = 'right'; g.fillText(fmt(hi), w, h - 2)
    if (lo < 0 && hi > 0) { g.textAlign = 'center'; g.fillText('0', ((0 - lo) / (hi - lo)) * w, h - 2) }
    if (mark != null && Number.isFinite(mark)) {
      const x = ((mark - lo) / (hi - lo)) * w
      g.strokeStyle = p.accent; g.lineWidth = 2; g.beginPath(); g.moveTo(x, 2); g.lineTo(x, y1); g.stroke()
    }
  }, [values, bins, mark])
  return <canvas ref={ref} style={{ width: '100%', height, display: 'block' }} />
}

/** A colour on a red → neutral → green scale for a value in −lim … +lim (heat maps). */
export function heatColor(v: number | null | undefined, lim: number): string {
  const p = pal()
  if (v == null || !Number.isFinite(v)) return mix(p.panelAlt, p.textMute, 0.25)
  const f = Math.max(-1, Math.min(1, v / lim))
  const base = '#3a3d45'
  return f >= 0 ? mix(base, '#1f9d55', Math.pow(f, 0.7)) : mix(base, '#d0393e', Math.pow(-f, 0.7))
}
