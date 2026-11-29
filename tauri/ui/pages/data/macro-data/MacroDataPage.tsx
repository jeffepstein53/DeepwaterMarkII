// Data › Macro data (the Qt app's pages/data/MacroDataPage): the economic facts Deepwater has recorded (dw-data
// macrodata), drawn as chains of blocks.
// Left: every chain, by family, with a search and a tick box to show it. Right: the shown chains stacked on one time
// axis (wheel = zoom at the cursor, drag = pan, range buttons). A block is one fact on its period, joined to the previous
// and next fact of its chain; a revised value is a thin layer on top of the block it corrects; forecasts (dashed) sit on
// the period they predict, with a dotted line to the actual value when its chain is shown. Click a block for its details.
// Two optional 3D views (landscape, macro cube). Import progress in the header; the first import starts when this page
// is first shown. Hooks: DW_MACRODATA_SHOW="key;key", DW_MACRODATA_RANGE=<years>, DW_MACRODATA_SELECT=<key>|<index>,
// DW_MACRODATA_TICKALL=<family|all>, DW_MACRODATA_VIEW=landscape|cube, DW_MACRODATA_CUBE=date:2009-03|country:<name>|
// indicator:<index>, DW_MACRODATA_SCROLL=<px>.
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import '../data.css'
import { hook, useEvent, usePageActive } from '../../../core/page'
import { useFingerMouse } from '../../../core/touch'
import { get, set } from '../../../core/settings'
import { alpha, font, pal, useThemeRevision } from '../../../core/theme'
import { Panel, TipBox } from '../../../kit'
import { macroChains, macroFacts, macroMonthly, macroStart, macroStatus, monthIndex, type Chain, type Fact, type ImportStatus, type MonthCells } from '../../../api/macrodata'
import { ddMMM, dateText, elide, familyColour, fmtValue, grouped, isForecast, kindLabel, localMonth, localMonthYear, periodLength, tr, trn, withSource } from './common'
import { Landscape, MacroCube, type Axis, type Cell, type CubeApi, type CubeSeries, type LandRow, type LandscapeApi } from './Views3d'

const FAMILIES = ['rates', 'macro', 'calendar', 'prices', 'forecasts', 'positioning']
const familyName = (f: string) => ({ rates: tr('Policy rates'), macro: tr('Macro indicators'), calendar: tr('Calendar releases'), prices: tr('Market prices'), forecasts: tr('Forecasts'), positioning: tr('Positioning') } as Record<string, string>)[f] ?? f
const shortFamily = (f: string) => ({ rates: tr('RATES'), macro: tr('MACRO'), calendar: tr('CALENDAR'), prices: tr('PRICES'), forecasts: tr('FORECASTS') } as Record<string, string>)[f] ?? tr('POSITIONING')
const DAY = 86400000
const DEFAULT_SHOWN = ['rate:xm', 'rate:us', 'implied:fed', 'macro:us:inflation', 'macro:us:core-inflation', 'cal:USD|CPI y/y:actual:myfxbook',
  'cal:USD|CPI y/y:consensus', 'px:EURUSD:close', 'fc:ing:EURUSD']

// ------------------------------------------------------------------------------------------------ lanes
interface Block { fact: number; x0: number; x1: number; revisions: number }
interface Lane { chain: Chain; facts: Fact[]; blocks: Block[]; vmin: number; vmax: number; loaded: boolean }
function slotOf(l: Lane, b: Block): string {
  const f = l.facts[b.fact]
  return isForecast(l.chain.kind) ? `0|${f.target || f.period}` : `${f.period}|${f.target}`
}
function build(l: Lane) {
  l.blocks = []
  const fc = isForecast(l.chain.kind)
  // one block per (period, target) slot: the latest value; earlier values of the same slot are its revisions
  const slot = new Map<string, number>()
  l.facts.forEach((f, i) => {
    const key = fc ? `0|${f.target || f.period}` : `${f.period}|${f.target}`
    const x = fc ? (f.target || f.period) : f.period
    const at = slot.get(key)
    if (at == null) { slot.set(key, l.blocks.length); l.blocks.push({ fact: i, x0: x, x1: x, revisions: 0 }) }
    else { const b = l.blocks[at]; if (!fc || f.period >= l.facts[b.fact].period) b.fact = i; b.revisions++ }
  })
  l.blocks.sort((a, b) => a.x0 - b.x0)
  const len = periodLength(l.chain.freq)
  l.blocks.forEach((b, i) => {
    const next = i + 1 < l.blocks.length ? l.blocks[i + 1].x0 : b.x0 + (len || 30 * DAY)
    b.x1 = len ? Math.min(b.x0 + len, next) : next
    if (fc) b.x1 = b.x0 + (len || 7 * DAY)
  })
  l.vmin = Infinity; l.vmax = -Infinity
  for (const b of l.blocks) { const v = l.facts[b.fact].value; if (v != null && Number.isFinite(v)) { l.vmin = Math.min(l.vmin, v); l.vmax = Math.max(l.vmax, v) } }
}

// ------------------------------------------------------------------------------------------------ chain list
const ROW = 40
function ChainList(props: { rows: Chain[]; shown: Set<string>; onToggle: (key: string, on: boolean) => void; phone: boolean }) {
  const { rows, shown, onToggle } = props
  const scroller = useRef<HTMLDivElement>(null)
  const canvas = useRef<HTMLCanvasElement>(null)
  const [hover, setHover] = useState(-1)
  const [scroll, setScroll] = useState(0)
  const [size, setSize] = useState({ w: 300, h: 400 })
  const rev = useThemeRevision()
  useEffect(() => {
    const el = scroller.current!
    const ro = new ResizeObserver(() => setSize({ w: el.clientWidth, h: el.clientHeight }))
    ro.observe(el)
    return () => ro.disconnect()
  }, [])
  useEffect(() => {
    const c = canvas.current
    if (!c) return
    const dpr = window.devicePixelRatio || 1, w = size.w, h = size.h
    c.width = Math.round(w * dpr); c.height = Math.round(h * dpr)
    const g = c.getContext('2d')!
    g.setTransform(dpr, 0, 0, dpr, 0, 0)
    g.clearRect(0, 0, w, h)
    const p = pal()
    g.translate(0, -scroll)
    const first = Math.max(0, Math.floor(scroll / ROW)), last = Math.min(rows.length - 1, Math.floor((scroll + h) / ROW))
    for (let i = first; i <= last; i++) {
      const ch = rows[i]
      const r = { x: 2, y: i * ROW + 2, w: w - 4, h: ROW - 4 }
      const on = shown.has(ch.key)
      g.lineWidth = 1
      g.strokeStyle = i === hover ? p.borderHi : p.border
      g.fillStyle = i === hover ? p.panelAlt : p.panel
      g.beginPath(); g.roundRect(r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1, 3); g.fill(); g.stroke()
      // tick box
      const fc = familyColour(ch.family)
      const bx = r.x + 8, by = r.y + r.h / 2 - 6.5
      g.strokeStyle = on ? fc : p.textMute; g.fillStyle = on ? alpha(fc, 60) : 'transparent'
      g.beginPath(); g.roundRect(bx + 0.5, by + 0.5, 12, 12, 2); g.fill(); g.stroke()
      if (on) {
        g.strokeStyle = fc; g.lineWidth = 1.8; g.lineCap = 'round'
        g.beginPath(); g.moveTo(bx + 3, by + 6.5); g.lineTo(bx + 5.6, by + 13 - 3.2); g.lineTo(bx + 13 - 2.8, by + 3.2); g.stroke()
        g.lineCap = 'butt'
      }
      g.textBaseline = 'middle'
      g.font = font.sans(11); g.fillStyle = p.text
      g.fillText(elide(g, ch.subject, r.w - 142), r.x + 28, r.y + 3 + 8.5)
      g.font = font.sans(10); g.fillStyle = p.textDim
      g.fillText(elide(g, withSource(ch), r.w - 92), r.x + 28, r.y + 19 + 7.5)
      g.textAlign = 'right'
      g.font = font.mono(8, 700); g.letterSpacing = '1px'; g.fillStyle = isForecast(ch.kind) ? familyColour('forecasts') : fc
      g.fillText(kindLabel(ch.kind), r.x + r.w - 6, r.y + 3 + 7.5)
      g.letterSpacing = '0px'
      g.font = font.mono(9); g.fillStyle = p.textMute
      g.fillText(grouped(ch.count) + (ch.revisions ? ` · ${ch.revisions}R` : ''), r.x + r.w - 6, r.y + 19 + 7.5)
      g.textAlign = 'left'
    }
    if (!rows.length) {
      g.font = font.sans(11); g.fillStyle = p.textMute; g.textBaseline = 'top'
      g.fillText(tr('No chain matches.'), 8, 8)
    }
  }, [rows, shown, hover, scroll, size, rev])
  const at = (e: React.MouseEvent) => {
    const r = scroller.current!.getBoundingClientRect()
    const i = Math.floor((e.clientY - r.top + scroller.current!.scrollTop) / ROW)
    return i >= 0 && i < rows.length && e.clientX - r.left < r.width - 2 ? i : -1
  }
  return (
    <div ref={scroller} className="md-list" onScroll={(e) => setScroll((e.target as HTMLDivElement).scrollTop)}
      onMouseMove={(e) => setHover(at(e))} onMouseLeave={() => setHover(-1)}
      onClick={(e) => { const i = at(e); if (i >= 0) onToggle(rows[i].key, !shown.has(rows[i].key)) }}
      style={{ cursor: hover >= 0 ? 'pointer' : 'default' }}>
      <div style={{ height: rows.length * ROW + 8, position: 'relative' }}>
        <canvas ref={canvas} style={{ position: 'sticky', top: 0, width: size.w, height: size.h, display: 'block' }} />
      </div>
    </div>
  )
}

// ------------------------------------------------------------------------------------------------ chain canvas
const AXIS = 30, LANE = 58, MAX_FACTS = 1000000
interface CanvasApi { setRange: (a: number, b: number) => void; select: (lane: number, block: number) => void; lanes: () => Lane[]; ensure: (i: number) => Promise<void>; selection: () => [number, number] }
function useChainCanvas(laneChains: Chain[], onSelect: (lane: number, block: number) => void, scrollHook: number | null) {
  const scroller = useRef<HTMLDivElement>(null)
  const canvas = useRef<HTMLCanvasElement>(null)
  const st = useRef({ lanes: [] as Lane[], t0: 0, t1: 1, sel: [-1, -1] as [number, number], hover: [-1, -1] as [number, number], loadedOrder: [] as number[],
    loading: new Map<number, Promise<void>>(), drag: null as null | { x: number; t0: number; moved: boolean }, scroll: 0, w: 600, h: 400 }).current
  const [tick, setTick] = useState(0)
  const [tip, setTip] = useState<{ x: number; y: number; node: ReactNode } | null>(null)
  const rev = useThemeRevision()
  const repaint = () => setTick((t) => t + 1)
  const lw = () => (st.w < 520 ? 128 : 190)
  const xOf = (t: number) => lw() + ((t - st.t0) / (st.t1 - st.t0)) * (st.w - lw() - 12)
  const tOf = (x: number) => st.t0 + ((x - lw()) / (st.w - lw() - 12)) * (st.t1 - st.t0)

  // lanes: the selection kept by chain key and slot, not by index
  useEffect(() => {
    let selKey = '', selSlot = ''
    const [sl, sb] = st.sel
    if (sl >= 0 && st.lanes[sl] && st.lanes[sl].blocks[sb]) { selKey = st.lanes[sl].chain.key; selSlot = slotOf(st.lanes[sl], st.lanes[sl].blocks[sb]) }
    const old = new Map(st.lanes.filter((l) => l.loaded).map((l) => [l.chain.id, l]))
    st.lanes = laneChains.map((c) => { const o = old.get(c.id); return o && o.chain.count === c.count && o.chain.revisions === c.revisions ? { ...o, chain: c } : { chain: c, facts: [], blocks: [], vmin: 0, vmax: 0, loaded: false } })
    st.loadedOrder = st.lanes.map((l, i) => (l.loaded ? i : -1)).filter((i) => i >= 0)
    st.sel = [-1, -1]
    if (selKey) {
      const i = st.lanes.findIndex((l) => l.chain.key === selKey)
      if (i >= 0) ensure(i).then(() => { const b = st.lanes[i].blocks.findIndex((x) => slotOf(st.lanes[i], x) === selSlot); if (b >= 0) { st.sel = [i, b] } onSelect(st.sel[0], st.sel[1]); repaint() })
      else onSelect(-1, -1)
    } else onSelect(-1, -1)
    repaint()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [laneChains])

  // a lane's facts, read once: a caller arriving while they are on their way waits for the same read (the paint asks
  // first, then a hook's or a double-click's selection found the lane still empty)
  function ensure(i: number): Promise<void> {
    const l = st.lanes[i]
    if (!l || l.loaded) return Promise.resolve()
    const going = st.loading.get(l.chain.id)
    if (going) return going
    const p = load(i, l)
    st.loading.set(l.chain.id, p)
    return p
  }
  async function load(i: number, l: Lane) {
    try {
      const r = await macroFacts({ chain: l.chain.id })
      const cur = st.lanes[i]
      if (cur && cur.chain.id === l.chain.id) {
        cur.facts = r.facts; build(cur); cur.loaded = true; st.loadedOrder.push(i)
        // at most 150 lanes and MAX_FACTS facts in memory; the oldest off screen go
        let total = st.loadedOrder.reduce((a, j) => a + (st.lanes[j]?.facts.length ?? 0), 0)
        const v0 = Math.floor((st.scroll - AXIS) / LANE), v1 = Math.floor((st.scroll + st.h - AXIS) / LANE)
        for (let k = 0; (st.loadedOrder.length > 150 || total > MAX_FACTS) && k < st.loadedOrder.length;) {
          const j = st.loadedOrder[k]
          if ((j >= v0 && j <= v1) || j === st.sel[0]) { k++; continue }
          total -= st.lanes[j].facts.length
          Object.assign(st.lanes[j], { facts: [], blocks: [], loaded: false })
          st.loadedOrder.splice(k, 1)
        }
      }
    } catch { /* the lane stays empty */ }
    st.loading.delete(l.chain.id)
    repaint()
  }

  // paint
  useEffect(() => {
    const c = canvas.current
    if (!c) return
    const w = st.w, h = st.h, dpr = window.devicePixelRatio || 1
    c.width = Math.round(w * dpr); c.height = Math.round(h * dpr)
    const g = c.getContext('2d')!
    g.setTransform(dpr, 0, 0, dpr, 0, 0)
    const p = pal()
    g.fillStyle = p.bg; g.fillRect(0, 0, w, h)
    const top = st.scroll
    const i0 = Math.max(0, Math.floor((top - AXIS) / LANE)), i1 = Math.min(st.lanes.length - 1, Math.floor((top + h - AXIS) / LANE))
    for (let i = i0; i <= i1; i++) if (!st.lanes[i].loaded) ensure(i)
    g.save(); g.translate(0, -top)
    drawAxis(g, top, false)
    for (let i = i0; i <= i1; i++) drawLane(g, i)
    drawLinks(g, i0, i1)
    drawAxis(g, top, true) // the date row stays at the top of the view while scrolling
    g.restore()
    if (!st.lanes.length) {
      g.font = font.sans(12); g.fillStyle = p.textMute; g.textBaseline = 'top'
      g.fillText(tr('Tick chains on the left to show them here.'), lw(), AXIS + 20)
    }
  })
  function drawAxis(g: CanvasRenderingContext2D, y0: number, band: boolean) {
    const p = pal(), w = st.w
    if (band) {
      g.fillStyle = p.bg; g.fillRect(0, y0, w, AXIS)
      g.strokeStyle = p.border; g.lineWidth = 1; g.beginPath(); g.moveTo(lw(), y0 + AXIS - 0.5); g.lineTo(w, y0 + AXIS - 0.5); g.stroke()
    }
    const pxPerDay = (w - lw() - 12) / ((st.t1 - st.t0) / DAY)
    if (!(st.t1 > st.t0) || !(pxPerDay > 0)) return
    const a = new Date(st.t0), b = new Date(st.t1)
    const ticks: { t: number; label: string }[] = []
    const need = 56
    if (pxPerDay * 365 * 0.92 < need || pxPerDay * 30 * 3 < need) { // years
      let step = 1
      for (const s of [1, 2, 5, 10, 20, 25, 50]) { step = s; if (pxPerDay * 365.25 * s >= need) break }
      for (let y = Math.floor(a.getUTCFullYear() / step) * step; y <= b.getUTCFullYear() + 1; y += step) ticks.push({ t: Date.UTC(y, 0, 1), label: String(y) })
    } else if (pxPerDay * 7 < need) { // months
      let step = 1
      for (const s of [1, 2, 3, 6]) { step = s; if (pxPerDay * 30.4 * s >= need) break }
      const lastM = b.getUTCFullYear() * 12 + b.getUTCMonth() + 1, firstM = a.getUTCFullYear() * 12 + a.getUTCMonth() - step
      for (let m = a.getUTCFullYear() * 12; m <= lastM; m += step)
        if (m >= firstM) ticks.push({ t: Date.UTC(Math.floor(m / 12), m % 12, 1), label: m % 12 === 0 ? String(Math.floor(m / 12)) : localMonth(m % 12) })
    } else { // days
      let step = 1
      for (const s of [1, 2, 7, 14]) { step = s; if (pxPerDay * s >= need) break }
      const d0 = Date.UTC(a.getUTCFullYear(), a.getUTCMonth(), a.getUTCDate())
      for (let t = d0; t <= st.t1 + DAY; t += step * DAY) ticks.push({ t, label: ddMMM(new Date(t)) })
    }
    g.font = font.mono(9); g.textBaseline = 'middle'
    for (const tk of ticks) {
      const x = xOf(tk.t)
      if (x < lw() || x > w) continue
      if (!band) { g.strokeStyle = alpha(p.grid, 120); g.lineWidth = 1; g.beginPath(); g.moveTo(x, y0 + AXIS); g.lineTo(x, y0 + st.h); g.stroke() }
      else if (x + 3 + g.measureText(tk.label).width <= w) { g.fillStyle = p.textMute; g.fillText(tk.label, x + 3, y0 + 6 + (AXIS - 10) / 2) }
    }
    const xn = xOf(Date.now())
    if (!band && xn > lw() && xn < w) { g.strokeStyle = alpha(p.accent, 160); g.setLineDash([4, 2]); g.beginPath(); g.moveTo(xn, y0 + AXIS); g.lineTo(xn, y0 + st.h); g.stroke(); g.setLineDash([]) }
  }
  function drawLane(g: CanvasRenderingContext2D, li: number) {
    const p = pal(), l = st.lanes[li], w = st.w, L = lw()
    const top0 = AXIS + li * LANE
    const fc = familyColour(isForecast(l.chain.kind) ? 'forecasts' : l.chain.family)
    g.fillStyle = p.panel; g.fillRect(0, top0, L - 6, LANE - 6)
    g.fillStyle = fc; g.fillRect(0, top0, 3, LANE - 6)
    g.textBaseline = 'middle'
    g.font = font.sans(11); g.fillStyle = p.text; g.fillText(elide(g, l.chain.subject, L - 22), 10, top0 + 3 + 8)
    g.font = font.sans(10); g.fillStyle = p.textDim; g.fillText(elide(g, withSource(l.chain), L - 22), 10, top0 + 19 + 7)
    g.font = font.mono(8, 700); g.letterSpacing = '1px'; g.fillStyle = fc
    g.fillText(`${kindLabel(l.chain.kind)}  ·  ${grouped(l.chain.count)}`, 10, top0 + 34 + 6.5)
    g.letterSpacing = '0px'
    g.strokeStyle = p.divider; g.lineWidth = 1; g.beginPath(); g.moveTo(L, top0 + LANE - 3); g.lineTo(w, top0 + LANE - 3); g.stroke()
    if (!l.blocks.length) return
    g.save()
    g.beginPath(); g.rect(L, top0, w - L, LANE); g.clip()
    const top = top0 + 12, h = LANE - 22
    const fcLane = isForecast(l.chain.kind)
    let lo = 0, hi = l.blocks.length
    while (lo < hi) { const mid = (lo + hi) >> 1; if (l.blocks[mid].x1 < st.t0) lo = mid + 1; else hi = mid }
    let i0 = lo > 0 ? lo - 1 : 0
    let prevRight: [number, number] | null = null
    const span = l.vmax - l.vmin
    for (let i = i0; i < l.blocks.length; i++) {
      const b = l.blocks[i]
      if (b.x0 > st.t1) break
      const f = l.facts[b.fact]
      let x0 = xOf(b.x0), x1 = xOf(b.x1)
      if (fcLane && x1 - x0 < 8) x1 = x0 + 8 // forecasts stay visible as blocks
      const bw = x1 - x0, tiny = bw < 4
      const gap = tiny ? 0 : Math.min(3, bw * 0.15)
      x1 = Math.max(x0 + 1.2, x1 - gap)
      const t = f.value != null && Number.isFinite(f.value) && span > 0 ? (f.value - l.vmin) / span : 0.5
      const fill = alpha(fc, Math.round(255 * (0.2 + 0.55 * t)))
      const sel = st.sel[0] === li && st.sel[1] === i, hov = st.hover[0] === li && st.hover[1] === i
      if (prevRight && !tiny && !fcLane) { g.strokeStyle = alpha(fc, 170); g.lineWidth = 1.4; g.beginPath(); g.moveTo(prevRight[0], prevRight[1]); g.lineTo(x0, top + h / 2); g.stroke() }
      if (tiny) { g.fillStyle = fill; g.fillRect(x0, top, x1 - x0, h) }
      else {
        g.strokeStyle = sel ? p.accent : hov ? p.text : alpha(fc, 220); g.lineWidth = sel ? 2 : 1
        if (fcLane) g.setLineDash([3, 2])
        g.fillStyle = fill
        g.beginPath(); g.roundRect(x0 + 0.5, top + 0.5, x1 - x0 - 1, h - 1, 2.5); g.fill(); g.stroke()
        g.setLineDash([])
        if (b.revisions > 0) { // revisions: thin layers stacked on the block
          for (let k = 0; k < Math.min(3, b.revisions); k++) {
            g.strokeStyle = p.warn; g.lineWidth = 1; g.fillStyle = alpha(p.warn, 60)
            g.beginPath(); g.roundRect(x0 + 2 + k * 2, top - 4 - k * 3, x1 - x0 - 4 - k * 4, 3, 1); g.fill(); g.stroke()
          }
        }
        if (bw > 40) {
          g.font = font.mono(9, 500); g.fillStyle = p.text; g.textAlign = 'center'
          const txt = !f.text || (f.value != null && Number.isFinite(f.value)) ? fmtValue(f.value, l.chain.unit) : f.shown
          g.fillText(elide(g, txt, x1 - x0 - 6), (x0 + x1) / 2, top + h / 2)
          g.textAlign = 'left'
        }
        if (f.origin === 'live') { g.fillStyle = p.up; g.beginPath(); g.arc(x1 - 4, top + h - 4, 2, 0, Math.PI * 2); g.fill() }
      }
      prevRight = [x1, top + h / 2]
    }
    g.restore()
  }
  // dotted line from a forecast block to the actual block of the period it predicts, when that chain is shown
  function drawLinks(g: CanvasRenderingContext2D, i0: number, i1: number) {
    for (let li = i0; li <= i1; li++) {
      const l = st.lanes[li]
      if (!l.loaded || !isForecast(l.chain.kind) || !l.chain.targetChain) continue
      let ti = -1
      for (let k = i0; k <= i1; k++) if (st.lanes[k].chain.key === l.chain.targetChain && st.lanes[k].loaded) ti = k
      if (ti < 0) continue
      const t = st.lanes[ti]
      g.strokeStyle = alpha(familyColour('forecasts'), 150); g.lineWidth = 1; g.setLineDash([1, 2])
      for (const b of l.blocks) {
        if (b.x0 < st.t0 || b.x0 > st.t1) continue
        let lo = 0, hi = t.blocks.length
        while (lo < hi) { const mid = (lo + hi) >> 1; if (b.x0 < t.blocks[mid].x0) hi = mid; else lo = mid + 1 }
        if (lo === 0) continue
        const tb = t.blocks[lo - 1]
        if (b.x0 >= tb.x1 + DAY) continue
        const y1 = AXIS + li * LANE + LANE / 2, y2 = AXIS + ti * LANE + LANE / 2
        g.beginPath(); g.moveTo(xOf(b.x0) + 2, y1 + (y2 > y1 ? 14 : -14)); g.lineTo(xOf(tb.x0) + 2, y2 + (y2 > y1 ? -14 : 14)); g.stroke()
      }
      g.setLineDash([])
    }
  }
  const hit = (x: number, yView: number): [number, number] => {
    if (x < lw() || yView < AXIS) return [-1, -1]
    const li = Math.floor((yView + st.scroll - AXIS) / LANE)
    const l = st.lanes[li]
    if (!l || !l.loaded) return [-1, -1]
    const t = tOf(x)
    let lo = 0, hi = l.blocks.length
    while (lo < hi) { const mid = (lo + hi) >> 1; if (t < l.blocks[mid].x0) hi = mid; else lo = mid + 1 }
    if (lo === 0) return [-1, -1]
    const tol = (4 / (st.w - lw() - 12)) * (st.t1 - st.t0)
    if (t > l.blocks[lo - 1].x1 + tol) return [-1, -1]
    return [li, lo - 1]
  }
  const tipOf = (li: number, bi: number): ReactNode => {
    const l = st.lanes[li], b = l.blocks[bi], f = l.facts[b.fact]
    const when = dateText(isForecast(l.chain.kind) ? (f.target || f.period) : f.period, l.chain.freq)
    const v = !f.text || (f.value != null && Number.isFinite(f.value)) ? fmtValue(f.value, l.chain.unit) : f.shown
    return <><b>{`${l.chain.subject} · ${l.chain.indicator}`}</b>{`\n${when}  ·  ${v}`}{b.revisions ? `\n${trn('%n revision(s)', b.revisions)}` : ''}</>
  }
  const api: CanvasApi = {
    setRange: (a, b) => { st.t0 = a; st.t1 = Math.max(a + 3600000, b); repaint() },
    select: (lane, block) => { st.sel = [lane, block]; repaint(); onSelect(lane, block) },
    lanes: () => st.lanes,
    ensure,
    selection: () => st.sel,
  }
  const reveal = (lane: number, block: number) => {
    const b = st.lanes[lane]?.blocks[block]
    if (!b) return
    const span = st.t1 - st.t0
    if (b.x0 < st.t0 || b.x0 > st.t1) { st.t0 = b.x0 - span / 2; st.t1 = st.t0 + span }
    repaint()
  }
  useEffect(() => {
    const el = scroller.current!
    const ro = new ResizeObserver(() => { st.w = el.clientWidth; st.h = el.clientHeight; repaint() })
    ro.observe(el)
    const wheel = (e: WheelEvent) => {
      if (e.ctrlKey || Math.abs(e.deltaY) < Math.abs(e.deltaX)) return
      // the wheel zooms (the lanes scroll with the scroll bar or the trackpad's two fingers sideways)
      e.preventDefault()
      const steps = -e.deltaY / 100
      if (!steps) return
      const r = el.getBoundingClientRect(), x = e.clientX - r.left
      const atT = x > lw() ? tOf(x) : (st.t0 + st.t1) / 2
      const k = Math.pow(0.82, steps)
      const span = Math.max(5 * DAY, Math.min((st.t1 - st.t0) * k, 200 * 365 * DAY))
      const frac = (atT - st.t0) / (st.t1 - st.t0)
      st.t0 = atT - frac * span; st.t1 = st.t0 + span
      repaint()
    }
    el.addEventListener('wheel', wheel, { passive: false })
    if (scrollHook) setTimeout(() => { el.scrollTop = scrollHook }, 1500)
    return () => { ro.disconnect(); el.removeEventListener('wheel', wheel) }
  }, [])
  void tick; void rev
  // fingers (Qt: the touch's mouse events): a sideways drag pans the time, a vertical swipe scrolls the lanes, a tap
  // selects a block, two fingers pinch to zoom (wheel steps)
  useFingerMouse(scroller, { pan: 'y', pinch: true })
  const pos = (e: React.MouseEvent) => { const r = scroller.current!.getBoundingClientRect(); return [e.clientX - r.left, e.clientY - r.top] }
  const node = (
    <div ref={scroller} className="md-lanes" onScroll={(e) => { st.scroll = (e.target as HTMLDivElement).scrollTop; repaint() }}
      onMouseDown={(e) => { if (e.button !== 0) return; const [x] = pos(e); st.drag = { x, t0: st.t0, moved: false } }}
      onMouseMove={(e) => {
        const [x, y] = pos(e)
        if (st.drag && e.buttons & 1) {
          const dx = x - st.drag.x
          if (Math.abs(dx) > 3) st.drag.moved = true
          const span = st.t1 - st.t0, shift = (dx / (st.w - lw() - 12)) * span
          st.t0 = st.drag.t0 - shift; st.t1 = st.t0 + span
          repaint(); return
        }
        const h = hit(x, y)
        if (h[0] !== st.hover[0] || h[1] !== st.hover[1]) { st.hover = h; repaint() }
        setTip(h[0] >= 0 ? { x: e.clientX, y: e.clientY, node: tipOf(h[0], h[1]) } : null)
      }}
      onMouseUp={(e) => { const d = st.drag; st.drag = null; if (d?.moved) return; const [x, y] = pos(e); const h = hit(x, y); api.select(h[0], h[1]) }}
      onMouseLeave={() => { st.hover = [-1, -1]; setTip(null); repaint() }}>
      <div style={{ height: AXIS + laneChains.length * LANE + 10, position: 'relative', minHeight: '100%' }}>
        <canvas ref={canvas} style={{ position: 'sticky', top: 0, width: '100%', height: st.h, display: 'block' }} />
      </div>
      {tip ? <TipBox x={tip.x} y={tip.y}>{tip.node}</TipBox> : null}
    </div>
  )
  return { node, api, reveal }
}

// ------------------------------------------------------------------------------------------------ page
export default function MacroDataPage() {
  const active = usePageActive()
  const [chains, setChains] = useState<Chain[]>([])
  const [totals, setTotals] = useState({ facts: 0, revisions: 0 })
  const [status, setStatus] = useState<ImportStatus | null>(null)
  const [search, setSearch] = useState('')
  const [family, setFamily] = useState(0)
  const [shown, setShownState] = useState<string[]>(() => {
    const h = hook('DW_MACRODATA_SHOW')
    if (h) return h.split(';').filter(Boolean)
    const s = get<string[]>('macrodata.shown', get<string[]>('facts.shown', []))
    return s.length ? s : DEFAULT_SHOWN
  })
  const setShown = (s: string[]) => { setShownState(s); set('macrodata.shown', s) }
  const [view, setView] = useState(0)
  const [sel, setSel] = useState<[number, number]>([-1, -1])
  const [width, setWidth] = useState(1600)
  const [vh, setVh] = useState(966)
  const root = useRef<HTMLDivElement>(null)
  const phone = width < 940
  const started = useRef(false)
  const stale = useRef(false)
  const timer = useRef(0)

  const reloadChains = useCallback(async () => {
    try {
      const r = await macroChains()
      const order = (f: string) => FAMILIES.indexOf(f)
      const list = r.chains.map((c) => ({ ...c, indicator: tr(c.indicator) })).sort((a, b) => order(a.family) - order(b.family))
      setChains(list)
      setTotals({ facts: r.facts, revisions: r.revisions })
    } catch { /* keep */ }
  }, [])
  const syncStatus = useCallback(() => { macroStatus().then(setStatus).catch(() => {}) }, [])
  useEffect(() => {
    if (!active) return
    if (!started.current) { started.current = true; macroStart().catch(() => {}) }
    syncStatus()
    reloadChains()
    stale.current = false
  }, [active])
  useEvent<{ kind: string }>('macrodata', (e) => {
    if (e.kind === 'progress') { if (active) syncStatus(); return }
    if (!active) { stale.current = true; return }
    if (e.kind === 'finished') { syncStatus(); reloadChains(); return }
    // a store change: once, 1.5 s later
    clearTimeout(timer.current)
    timer.current = window.setTimeout(() => { reloadChains(); if (view > 0) load3d() }, 1500)
  })
  useEffect(() => {
    const el = root.current!
    const ro = new ResizeObserver(() => { setWidth(el.clientWidth); setVh(el.clientHeight) })
    ro.observe(el)
    return () => ro.disconnect()
  }, [])

  // a ticked chain that no longer exists (split into one chain per source) is replaced by the chains that took its place
  useEffect(() => {
    if (!chains.length) return
    const keys = new Set(chains.map((c) => c.key))
    const out: string[] = []
    let changed = false
    for (const k of shown) {
      if (keys.has(k)) { out.push(k); continue }
      let found = false
      for (const c of chains) if (c.key.startsWith(k + ':')) { if (!out.includes(c.key)) out.push(c.key); found = true }
      changed = true
      if (!found) out.push(k) // not recorded yet: kept
    }
    if (changed && out.join('|') !== shown.join('|')) setShown(out)
  }, [chains])

  const familyIds = ['', ...FAMILIES]
  const listRows = useMemo(() => {
    const words = search.trim().toLowerCase().split(' ').filter(Boolean)
    const fam = familyIds[family]
    return chains.filter((c) => {
      if (fam && c.family !== fam) return false
      if (!words.length) return true
      const hay = `${c.subject} ${c.indicator} ${c.kind} ${c.key} ${c.source}`.toLowerCase()
      return words.every((w) => hay.includes(w))
    })
  }, [chains, search, family])
  const shownSet = useMemo(() => new Set(shown), [shown])
  const laneChains = useMemo(() => {
    const byKey = new Map<string, Chain[]>()
    for (const c of chains) { const a = byKey.get(c.key) ?? []; a.push(c); byKey.set(c.key, a) }
    return shown.flatMap((k) => byKey.get(k) ?? [])
  }, [chains, shown])
  const shownCount = chains.filter((c) => shownSet.has(c.key)).length
  const perFamily = (f: string) => chains.filter((c) => c.family === f).length

  const scrollHook = Number(hook('DW_MACRODATA_SCROLL') ?? 0) || null
  const cv = useChainCanvas(laneChains, (l, b) => setSel([l, b]), scrollHook)

  // range
  const setYears = (years: number) => {
    set('macrodata.years', years)
    const now = Date.now()
    if (years <= 0) {
      let a = now, b = now
      for (const c of chains) if (shownSet.has(c.key) && c.first) { a = Math.min(a, c.first); b = Math.max(b, c.last) }
      const pad = (b - a) / 30 + DAY
      cv.api.setRange(a - pad, Math.max(b, now) + pad)
      return
    }
    const span = years * 365.25 * DAY
    cv.api.setRange(now - span, now + Math.max(span / 4, 120 * DAY)) // room for forecasts ahead
  }
  // the range saved (or the hook's): ALL spans the chains shown, so it is set again once they are read (the Qt page read
  // them before setting it)
  const firstRange = useRef(0)
  useEffect(() => {
    if (firstRange.current === 2) return
    const h = hook('DW_MACRODATA_RANGE')
    const years = h != null ? Number(h) : get<number>('macrodata.years', get<number>('facts.years', 5))
    if (firstRange.current === 1 && (years > 0 || !chains.length)) return
    firstRange.current = years > 0 || chains.length ? 2 : 1
    setYears(years)
  }, [chains])
  // hooks: TICK ALL on a family, a block selected
  const tickAllDone = useRef(false)
  useEffect(() => {
    const h = hook('DW_MACRODATA_TICKALL')
    if (!h || tickAllDone.current || !chains.length) return
    tickAllDone.current = true
    const i = h === 'all' ? 0 : familyIds.indexOf(h)
    if (i < 0) return
    setFamily(i) // that family's button pressed, then TICK ALL
    const fam = familyIds[i]
    const add = chains.filter((c) => !fam || c.family === fam).map((c) => c.key)
    setShown([...shown, ...add.filter((k) => !shownSet.has(k))])
  }, [chains])
  const selectDone = useRef(false)
  useEffect(() => {
    const h = hook('DW_MACRODATA_SELECT')
    if (!h || selectDone.current || !laneChains.length) return
    const [key, idx] = h.split('|')
    const i = laneChains.findIndex((c) => c.key === key)
    if (i < 0) return
    selectDone.current = true
    cv.api.ensure(i).then(() => {
      const n = cv.api.lanes()[i]?.blocks.length ?? 0
      const b = idx != null ? Number(idx) : n - 1
      if (n > 0) cv.api.select(i, Math.max(0, Math.min(b < 0 ? n + b : b, n - 1)))
    })
  }, [laneChains])

  const step = (dir: number) => {
    const [l, b] = cv.api.selection()
    if (l < 0) return
    const nb = b + dir
    if (nb < 0 || nb >= cv.api.lanes()[l].blocks.length) return
    cv.api.select(l, nb)
    cv.reveal(l, nb)
  }

  // ---- 3D
  const [monthly, setMonthly] = useState<Record<string, MonthCells>>({})
  const [loading3d, setLoading3d] = useState(false)
  const loadSeq = useRef(0)
  const load3d = () => {
    const n = ++loadSeq.current
    setLoading3d(true)
    macroMonthly({}).then((m) => { if (n === loadSeq.current) { setMonthly(m); setLoading3d(false) } }).catch(() => setLoading3d(false))
  }
  useEffect(() => { if (view > 0 && active) load3d() }, [view, active])
  useEvent<{ kind: string }>('macrodata', (e) => { if (e.kind === 'monthly' && active && view > 0) load3d() })
  const cellsOf = (id: number): Cell[] => {
    const m = monthly[String(id)]
    if (!m) return []
    return m.months.map((month, i) => ({ month, value: m.values[i], rank: m.ranks[i] / 1000, revisions: m.revisions[i] }))
  }
  const landRows = useMemo<LandRow[]>(() => {
    const list = chains.filter((c) => shownSet.has(c.key))
    const order = (f: string) => FAMILIES.indexOf(f)
    list.sort((a, b) => order(a.family) - order(b.family) || (a.subject < b.subject ? -1 : a.subject > b.subject ? 1 : 0) || (a.indicator < b.indicator ? -1 : a.indicator > b.indicator ? 1 : 0))
    // a forecast goes right after the chain it predicts when that chain is shown
    const ordered: Chain[] = [], later: Chain[] = []
    for (const c of list) (isForecast(c.kind) && list.some((x) => x.key === c.targetChain) ? later : ordered).push(c)
    for (const f of later) { const at = ordered.findIndex((x) => x.key === f.targetChain); ordered.splice(at + 1, 0, f) }
    return ordered.map((c) => {
      const forecast = isForecast(c.kind)
      let fam = c.family
      if (forecast) for (const x of ordered) if (x.key === c.targetChain) fam = x.family
      return { chain: c, cells: cellsOf(c.id), forecast, colour: familyColour(forecast ? 'forecasts' : c.family), group: familyName(fam).toUpperCase() }
    }).filter((r) => r.cells.length)
  }, [chains, shownSet, monthly])
  const cube = useMemo(() => {
    const indOrder = ['inflation', 'core-inflation', 'gdp-qoq', 'gdp-yoy', 'unemployment', 'retail-sales', 'business-confidence', 'consumer-confidence', 'yield-10y',
      'rate-3m', 'real-growth', 'inflation-annual', 'unemployment-annual', 'current-account', 'gov-debt', 'gdp-usd', 'gdp-per-capita', 'fx-reserves', 'population']
    const best = new Map<string, Chain>() // "country|indicator" → the chain kept (a publisher change starts a second one)
    for (const c of chains) {
      if (c.family !== 'macro' || !c.key.startsWith('macro:')) continue
      const cell = c.key.split(':').slice(1, 3).join(':')
      const b = best.get(cell)
      if (b && b.count >= c.count) continue
      best.set(cell, c)
    }
    const macro = chains.filter((c) => c.family === 'macro' && c.key.startsWith('macro:') && best.get(c.key.split(':').slice(1, 3).join(':')) === c)
    const countries = [...new Set(macro.map((c) => c.subject))].sort()
    const indKeys = [...new Set(macro.map((c) => c.key.split(':')[2]))]
    const rank = (k: string) => { const i = indOrder.indexOf(k); return i < 0 ? 99 : i }
    indKeys.sort((a, b) => rank(a) - rank(b))
    const indName = new Map(macro.map((c) => [c.key.split(':')[2], c.indicator]))
    const indicators = indKeys.map((k) => indName.get(k) ?? k)
    const series: CubeSeries[] = macro.map((c) => ({
      country: countries.indexOf(c.subject), indicator: indKeys.indexOf(c.key.split(':')[2]), span: c.freq === 'A' ? 12 : c.freq === 'Q' ? 3 : 1,
      key: c.key, unit: c.unit, cells: cellsOf(c.id),
    })).filter((s) => s.cells.length)
    return { countries, indicators, series }
  }, [chains, monthly])
  const land = useRef<LandscapeApi>(null)
  const cubeApi = useRef<CubeApi>(null)
  const [landSlice, setLandSlice] = useState(-1)
  const [axis, setAxis] = useState<Axis>(0)
  const [axisValue, setAxisValue] = useState(() => monthIndex(new Date()) - 3)
  const idle = tr('Height and brightness: the month\'s rank in its own chain (0 = lowest ever, 100 = highest). Hover a block for its value.') + '  ·  ' + tr('Drag: turn · right drag: move · wheel: zoom · double-click: 2D')
  const cubeIdle = tr('Colour: the value\'s rank in its own series (blue = lowest ever, grey = middle, orange = highest). Hover a cell of the slice.')
  const [landInfo, setLandInfo] = useState('')
  const [cubeInfo, setCubeInfo] = useState('')
  const cubeHook = useRef(false)
  useEffect(() => {
    const h = hook('DW_MACRODATA_CUBE')
    if (!h || cubeHook.current || !cube.series.length) return
    cubeHook.current = true
    const [kind, ...rest] = h.split(':')
    const val = rest.join(':')
    if (kind === 'country') { setAxis(1); setAxisValue(cube.countries.indexOf(val)) }
    else if (kind === 'indicator') { setAxis(2); setAxisValue(Number(val)) }
    else { const [y, m] = val.split('-').map(Number); setAxis(0); setAxisValue(y * 12 + m - 1) }
  }, [cube])
  useEffect(() => { const v = hook('DW_MACRODATA_VIEW'); if (v) setTimeout(() => setView(v === 'cube' ? 2 : v === 'landscape' ? 1 : 0), 0) }, [])
  const landRange = useMemo(() => {
    let m0 = Infinity, m1 = 0
    for (const r of landRows) for (const c of r.cells) { m0 = Math.min(m0, c.month); m1 = Math.max(m1, c.month + (r.chain.freq === 'A' ? 11 : r.chain.freq === 'Q' ? 2 : 0)) }
    if (!Number.isFinite(m0)) { m0 = monthIndex(new Date()) - 120; m1 = m0 + 132 }
    return [m0, m1]
  }, [landRows])
  const cubeRange = useMemo(() => {
    let m0 = Infinity, m1 = 0
    for (const s of cube.series) for (const c of s.cells) { m0 = Math.min(m0, c.month); m1 = Math.max(m1, c.month + s.span - 1) }
    if (!Number.isFinite(m0)) { m0 = monthIndex(new Date()) - 120; m1 = m0 + 120 }
    return [m0, m1]
  }, [cube])
  const openIn2D = (key: string, month: number) => {
    if (!shown.includes(key)) setShown([...shown, key])
    setView(0)
    const t = Date.UTC(Math.floor(month / 12), month % 12, 1)
    const span = 5 * 365.25 * DAY
    cv.api.setRange(t - span / 2, t + span / 2)
    setTimeout(() => {
      const i = cv.api.lanes().findIndex((l) => l.chain.key === key)
      if (i < 0) return
      cv.api.ensure(i).then(() => {
        const bl = cv.api.lanes()[i].blocks
        let best = -1, bd = Infinity
        bl.forEach((b, k) => { const d = Math.abs(b.x0 - t); if (d < bd) { bd = d; best = k } })
        if (best >= 0) cv.api.select(i, best)
      })
    }, 50)
  }
  const sliceValue = axis === 0 ? Math.min(Math.max(axisValue, cubeRange[0]), cubeRange[1]) : axisValue
  const sliceTitle = axis === 0 ? localMonthYear(new Date(Date.UTC(Math.floor(sliceValue / 12), sliceValue % 12, 1)), true)
    : axis === 1 ? cube.countries[axisValue] ?? '' : cube.indicators[axisValue] ?? ''

  // ---- inspector
  const inspector = useMemo((): ReactNode => {
    const p = pal()
    const [lane, block] = sel
    const l = cv.api.lanes()[lane]
    if (!l || !l.blocks[block]) {
      return <span style={{ color: p.textMute }}>{tr('Each block is one fact: a value of an indicator for one period, real or forecast. A chain links the facts of one indicator of one kind, each to the one before. A revised value is a new block layered on the one it corrects (nothing is overwritten); forecasts are dashed and point at the actual value they predict.')}</span>
    }
    const b = l.blocks[block], f = l.facts[b.fact], unit = l.chain.unit, fc = isForecast(l.chain.kind)
    const valueText = !f.text || (f.value != null && Number.isFinite(f.value)) ? fmtValue(f.value, unit) : f.shown
    let main = fc ? tr('Forecast for %1: %2, made %3', dateText(f.target || f.period, l.chain.freq), valueText, dateText(f.period, 'D'))
      : tr('%1: %2', dateText(f.period, l.chain.freq), valueText)
    if (f.text && f.value != null && Number.isFinite(f.value)) main += `  (${f.text})`
    const meta = [(f.origin === 'live' ? tr('seen live, recorded %1', dateText(f.recorded, 'D')) : tr('imported from history on %1', dateText(f.recorded, 'D')))]
    if (f.at) meta.push(tr('published / observed %1', dateText(f.at, 'E')))
    if (f.note) meta.push(f.note)
    let hist: string | null = null
    if (b.revisions > 0) {
      const xs = l.facts.filter((x) => (fc ? (x.target || x.period) === (f.target || f.period) : x.period === f.period && x.target === f.target))
      hist = tr('Values of this period: ') + xs.map((x) => `${fmtValue(x.value, unit)} (${tr('recorded %1', dateText(x.recorded, 'D'))})`).join(' → ')
    }
    const near: string[] = []
    const when = (x: Fact) => dateText(fc ? (x.target || x.period) : x.period, l.chain.freq)
    if (block > 0) { const pf = l.facts[l.blocks[block - 1].fact]; near.push(tr('previous %1 (%2)', fmtValue(pf.value, unit), when(pf))) }
    if (block + 1 < l.blocks.length) { const nf = l.facts[l.blocks[block + 1].fact]; near.push(tr('next %1 (%2)', fmtValue(nf.value, unit), when(nf))) }
    if (block > 0 && f.value != null && Number.isFinite(f.value)) {
      const pv = l.facts[l.blocks[block - 1].fact].value
      if (pv != null && Number.isFinite(pv)) {
        const d = f.value - pv
        const txt = unit === '%' ? `${d >= 0 ? '+' : ''}${d.toFixed(Math.abs(d) < 1 ? 2 : 1)} pp` : (d >= 0 ? '+' : '') + fmtValue(d, unit)
        near.push(tr('change %1', txt))
      }
    }
    return <>
      <b style={{ color: familyColour(fc ? 'forecasts' : l.chain.family) }}>{`${l.chain.subject} · ${l.chain.indicator}`}</b>
      {' '}<span style={{ color: p.textMute }}>{` ${kindLabel(l.chain.kind)} · ${l.chain.source}`}</span><br />
      <span style={{ fontSize: 14 }}>{main}</span><br />
      <span style={{ color: p.textDim }}>{meta.join('  ·  ')}</span>
      {hist ? <><br /><span style={{ color: p.warn }}>{hist}</span></> : null}
      {near.length ? <><br /><span style={{ color: p.textMute }}>{near.join('  ·  ')}</span></> : null}
    </>
  }, [sel, chains])
  const canPrev = sel[0] >= 0 && sel[1] > 0
  const canNext = sel[0] >= 0 && !!cv.api.lanes()[sel[0]] && sel[1] + 1 < cv.api.lanes()[sel[0]].blocks.length

  // ---- layout
  const statusText = status ? (status.running ? '● ' + status.status : status.status) : ''
  const counts = tr('%1 chains · %2 facts · %3 revisions', grouped(chains.length), grouped(totals.facts), grouped(totals.revisions))
  const statusEl = <span className="md-status" style={{ color: status?.running ? 'var(--warn)' : 'var(--text-dim)' }}>{statusText}</span>
  const countsEl = <span className="md-counts">{counts}</span>
  const ranges: [string, number][] = [['1M', 1 / 12], ['6M', 0.5], ['1Y', 1], ['5Y', 5], ['20Y', 20], [tr('ALL'), 0]]
  const bar2d = (
    <div className="md-bar">
      <span className="md-barlabel">{tr('Range')}</span>
      {ranges.map(([l, y]) => <button key={l} className="md-btn small" onClick={() => setYears(y)}>{l}</button>)}
      <span style={{ flex: 1 }} />
      {!phone ? <span className="md-hint">{tr('Wheel: zoom · drag: move · click a block: details')}</span> : null}
    </div>
  )
  const barLand = (
    <div className="md-bar">
      <span className="md-barlabel">{tr('Slice')}</span>
      <input type="range" className="md-slider" style={{ flex: 2 }} min={landRange[0]} max={landRange[1]} value={landSlice >= 0 ? landSlice : landRange[1]}
        onChange={(e) => setLandSlice(Number(e.target.value))} />
      <span className="md-slicelabel">{landSlice >= 0 ? localMonthYear(new Date(Date.UTC(Math.floor(landSlice / 12), landSlice % 12, 1))) : tr('none')}</span>
      <button className="md-btn tiny" onClick={() => setLandSlice(-1)}>✕</button>
      <button className="md-btn tiny" title={tr('Drag: turn · right drag: move · wheel: zoom · double-click: 2D')} onClick={() => land.current?.resetCamera()}>{tr('RECENTRE')}</button>
      <span style={{ flex: 1 }} />
    </div>
  )
  const barCube = (
    <div className="md-bar">
      {!phone ? <span className="md-barlabel">{tr('Slice by')}</span> : null}
      {[tr('DATE'), tr('COUNTRY'), tr('INDICATOR')].map((l, i) => (
        <button key={i} className={`md-btn tiny${axis === i ? ' on' : ''}`} onClick={() => { setAxis(i as Axis); setAxisValue(i === 0 ? monthIndex(new Date()) - 3 : 0) }}>{l}</button>
      ))}
      <input type="range" className="md-slider" style={{ flex: 2, minWidth: 30 }}
        min={axis === 0 ? cubeRange[0] : 0} max={axis === 0 ? cubeRange[1] : Math.max(0, (axis === 1 ? cube.countries.length : cube.indicators.length) - 1)}
        value={sliceValue} onChange={(e) => setAxisValue(Number(e.target.value))} />
      <span className="md-slicelabel wide">{sliceTitle}</span>
      <button className="md-btn tiny" onClick={() => cubeApi.current?.frame()}>{tr('RECENTRE')}</button>
    </div>
  )
  const famButtons = familyIds.map((f, i) => {
    const fc = i === 0 ? pal().accent : familyColour(f)
    const on = i === family
    return (
      <button key={i} className={`md-fam${on ? ' on' : ''}`} style={on ? { color: fc, borderColor: fc, background: alpha(fc, 30) } : undefined} onClick={() => setFamily(i)}>
        {(i === 0 ? tr('ALL') : shortFamily(f)) + ' ' + (i === 0 ? chains.length : perFamily(f))}
      </button>
    )
  })
  const left = (
    <Panel title={tr('Chains')} className="md-left" style={phone ? { height: 520, flex: 'none' } : undefined}>
      <div className="md-searchbox">
        <input className={`md-search${search ? ' has' : ''}`} placeholder={tr('Search a chain (country, indicator, market…)')} value={search} onChange={(e) => setSearch(e.target.value)}
          onKeyDown={(e) => { if (e.key === 'Escape' && search) { e.stopPropagation(); setSearch('') } }} />
        {search ? <button className="md-clear" aria-label="clear" onClick={() => setSearch('')}>×</button> : null}
      </div>
      <div className="md-fams">{famButtons}</div>
      <div className="md-bulk">
        <button className="md-btn" onClick={() => { const add = listRows.map((c) => c.key).filter((k) => !shownSet.has(k)); setShown([...shown, ...add]) }}>{tr('✓ TICK ALL')}</button>
        <button className="md-btn" onClick={() => { const drop = new Set(listRows.map((c) => c.key)); setShown(shown.filter((k) => !drop.has(k))) }}>{tr('✕ UNTICK ALL')}</button>
      </div>
      <span className="md-shown">{trn('%n shown', shownCount)}</span>
      <ChainList rows={listRows} shown={shownSet} phone={phone} onToggle={(key, on) => setShown(on ? (shown.includes(key) ? shown : [...shown, key]) : shown.filter((k) => k !== key))} />
    </Panel>
  )
  const viewButtons = [tr('2D'), tr('LANDSCAPE 3D'), tr('MACRO CUBE 3D')].map((l, i) => (
    <button key={i} className={`md-view${view === i ? ' on' : ''}`} onClick={() => setView(i)}>{l}</button>
  ))
  const bars = [bar2d, barLand, barCube][view]
  const viewsH = phone ? Math.min(Math.max(vh - 110, 420), 640) : undefined
  const right = (
    <div className="md-right">
      <div className="md-top">{viewButtons}{!phone ? <><span style={{ width: 10 }} /><div className="md-bars">{bars}</div></> : null}</div>
      {phone ? <div className="md-bars">{bars}</div> : null}
      <div className="md-views" style={viewsH ? { height: viewsH, flex: 'none' } : undefined}>
        <div className="md-page2d" hidden={view !== 0}>
          {cv.node}
          <div className={`md-insp${phone ? ' phone' : ''}`}>
            <div className="md-inspbox">{inspector}</div>
            <div className="md-nav">
              <button className="md-btn" disabled={!canPrev} onClick={() => step(-1)}>{tr('◀ PREVIOUS')}</button>
              <button className="md-btn" disabled={!canNext} onClick={() => step(1)}>{tr('NEXT ▶')}</button>
            </div>
          </div>
        </div>
        {view === 1 ? (
          <div className="md-page3d">
            <Landscape ref={land} rows={landRows} slice={landSlice} onInfo={setLandInfo} onOpen2D={openIn2D} />
            <div className="md-info">{loading3d ? tr('Reading the monthly cells…') : landInfo || idle}</div>
          </div>
        ) : null}
        {view === 2 ? (
          <div className="md-page3d">
            <MacroCube ref={cubeApi} countries={cube.countries} indicators={cube.indicators} series={cube.series} axis={axis} value={sliceValue} onInfo={setCubeInfo} onOpen2D={openIn2D} />
            <div className="md-info">{loading3d ? tr('Reading the monthly cells…') : cubeInfo || cubeIdle}</div>
          </div>
        ) : null}
      </div>
    </div>
  )
  return (
    <div ref={root} className={`md-page${phone ? ' phone' : ''}${!phone && vh < 420 ? ' scroll' : ''}`}>
      <div className="md-content">
        <div className="md-head">
          <span className="md-title">{tr('MACRO DATA')}</span>
          <span className="md-sub">{tr('economic facts, linked in chains')}</span>
          <span style={{ flex: 1 }} />
          {!phone ? <>{statusEl}{countsEl}</> : null}
        </div>
        {phone ? <div className="md-head2">{statusEl}{countsEl}</div> : null}
        <div className="md-body">{left}{right}</div>
      </div>
    </div>
  )
}
