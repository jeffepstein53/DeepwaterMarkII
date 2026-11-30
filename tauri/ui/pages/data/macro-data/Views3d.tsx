// Data › Macro data, the two 3D views (the Qt app's pages/data/Landscape and MacroCube, OpenGL there, WebGL 2 here).
//   Landscape: X = time (one box per month), Z = the chains, grouped in plateaus by family, a forecast chain just behind
//     the chain it predicts; box height and brightness = the month's rank in its own chain (0 = lowest ever, 100 =
//     highest). Revised months carry a thin orange slab; forecasts are see-through; translucent planes mark today and
//     the slice date. Left drag: orbit · right drag / shift: move · wheel: zoom · click: details · double-click: 2D.
//   Macro cube: countries × indicators × time, each cell coloured by its rank in its own series (blue = lowest ever,
//     grey = middle, orange = highest), read by slices (a date, a country, an indicator); the rest stays a faint ghost.
import { forwardRef, useEffect, useImperativeHandle, useRef } from 'react'
import { usePageActive } from '../../../core/page'
import { useFingerMouse } from '../../../core/touch'
import { font, isDark, pal, alpha, useThemeRevision } from '../../../core/theme'
import type { Chain } from '../../../api/macrodata'
import { BoxRenderer, INSTANCE_FLOATS, OrbitCamera, rgbOf, type V3 } from './gl3d'
import { cellValue, localMonthYear, periodOfMonth, tr, trn } from './common'

export interface Cell { month: number; value: number | null; rank: number; revisions: number }
export interface LandRow { chain: Chain; cells: Cell[]; group: string; colour: string; forecast: boolean }
export interface CubeSeries { country: number; indicator: number; span: number; key: string; cells: Cell[]; unit: string }
export type Axis = 0 | 1 | 2 // date, country, indicator
const curMonth = () => { const d = new Date(); return d.getUTCFullYear() * 12 + d.getUTCMonth() }

interface Gl { canvas: HTMLCanvasElement; overlay: HTMLCanvasElement; gl: WebGL2RenderingContext | null; w: number; h: number }
interface Pointer {
  down: boolean; right: boolean; shift: boolean; moved: boolean; px: number; py: number; lx: number; ly: number
}

/** The GL canvas and its label overlay, sized to their box; draw() on every change (no animation loop). */
function useGl(draw: (g: Gl) => void, deps: unknown[]) {
  const box = useRef<HTMLDivElement>(null)
  const gref = useRef<Gl | null>(null)
  const drawRef = useRef(draw)
  drawRef.current = draw
  const rev = useThemeRevision()
  const active = usePageActive()
  const raf = useRef(0)
  const request = () => {
    if (raf.current) return
    raf.current = requestAnimationFrame(() => { raf.current = 0; if (gref.current) drawRef.current(gref.current) })
  }
  useEffect(() => {
    const b = box.current!
    const canvas = b.querySelector('canvas.gl') as HTMLCanvasElement
    const overlay = b.querySelector('canvas.ov') as HTMLCanvasElement
    const gl = canvas.getContext('webgl2', { antialias: true, depth: true }) as WebGL2RenderingContext | null
    gref.current = { canvas, overlay, gl, w: 0, h: 0 }
    const ro = new ResizeObserver(() => {
      const dpr = window.devicePixelRatio || 1, w = b.clientWidth, h = b.clientHeight
      const g = gref.current!
      g.w = w; g.h = h
      for (const c of [canvas, overlay]) { c.width = Math.round(w * dpr); c.height = Math.round(h * dpr) }
      request()
    })
    ro.observe(b)
    return () => { ro.disconnect(); cancelAnimationFrame(raf.current) }
  }, [])
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useEffect(() => { if (active) request() }, [rev, active, ...deps])
  return { box, gref, request }
}

function overlay2d(g: Gl): CanvasRenderingContext2D {
  const c = g.overlay.getContext('2d')!
  const dpr = window.devicePixelRatio || 1
  c.setTransform(dpr, 0, 0, dpr, 0, 0)
  c.clearRect(0, 0, g.w, g.h)
  return c
}
function clear(gl: WebGL2RenderingContext, w: number, h: number) {
  const [r, gg, b] = rgbOf(pal().bg)
  gl.viewport(0, 0, gl.drawingBufferWidth, gl.drawingBufferHeight)
  gl.clearColor(r, gg, b, 1)
  gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT)
  void w; void h
}
function bubble(c: CanvasRenderingContext2D, x: number, y: number, text: string, border: string) {
  const p = pal()
  c.font = font.sans(11)
  const tw = c.measureText(text).width
  const r = { x: x + 8 - 6, y: y - 12 - 11, w: tw + 12, h: 20 }
  c.beginPath(); c.roundRect(r.x, r.y, r.w, r.h, 3)
  c.fillStyle = alpha(p.panel, 230); c.fill()
  c.strokeStyle = border; c.lineWidth = 1; c.stroke()
  c.fillStyle = p.text; c.textAlign = 'center'; c.textBaseline = 'middle'
  c.fillText(text, r.x + r.w / 2, r.y + r.h / 2)
  c.textAlign = 'left'
}
function wrapText(c: CanvasRenderingContext2D, text: string, x: number, y: number, w: number, lh: number) {
  const words = text.split(' ')
  let line = ''
  const lines: string[] = []
  for (const wd of words) { const t = line ? line + ' ' + wd : wd; if (c.measureText(t).width > w && line) { lines.push(line); line = wd } else line = t }
  if (line) lines.push(line)
  const top = y - (lines.length * lh) / 2
  lines.forEach((l, i) => c.fillText(l, x, top + i * lh + lh / 2))
}

function usePointer(el: React.RefObject<HTMLDivElement | null>, h: {
  orbit: (dx: number, dy: number, pan: boolean) => void; hover: (x: number, y: number) => void
  click: (x: number, y: number) => void; dbl: (x: number, y: number) => void; wheel: (steps: number) => void
}) {
  const hr = useRef(h)
  hr.current = h
  // a finger turns the view, a tap selects, a double-tap opens the 2D chart (Qt: the touch's mouse events); two fingers
  // pinch to zoom (wheel steps)
  useFingerMouse(el, { pan: 'none', pinch: true })
  useEffect(() => {
    const b = el.current!
    const st: Pointer = { down: false, right: false, shift: false, moved: false, px: 0, py: 0, lx: 0, ly: 0 }
    const pos = (e: MouseEvent) => { const r = b.getBoundingClientRect(); return [e.clientX - r.left, e.clientY - r.top] }
    const down = (e: MouseEvent) => { const [x, y] = pos(e); Object.assign(st, { down: true, right: e.button === 2, shift: e.shiftKey, moved: false, px: x, py: y, lx: x, ly: y }) }
    const move = (e: MouseEvent) => {
      const [x, y] = pos(e)
      if (st.down) {
        if (Math.abs(x - st.px) + Math.abs(y - st.py) > 3) st.moved = true
        hr.current.orbit(x - st.lx, y - st.ly, st.right || e.shiftKey)
        st.lx = x; st.ly = y
        return
      }
      if (e.target === b || b.contains(e.target as Node)) hr.current.hover(x, y)
    }
    const up = (e: MouseEvent) => { if (!st.down) return; st.down = false; const [x, y] = pos(e); if (!st.moved && e.button === 0) hr.current.click(x, y) }
    const dbl = (e: MouseEvent) => { const [x, y] = pos(e); hr.current.dbl(x, y) }
    const wheel = (e: WheelEvent) => { e.preventDefault(); hr.current.wheel(-e.deltaY / 100) }
    const ctx = (e: Event) => e.preventDefault()
    b.addEventListener('mousedown', down)
    window.addEventListener('mousemove', move)
    window.addEventListener('mouseup', up)
    b.addEventListener('dblclick', dbl)
    b.addEventListener('wheel', wheel, { passive: false })
    b.addEventListener('contextmenu', ctx)
    return () => {
      b.removeEventListener('mousedown', down); window.removeEventListener('mousemove', move); window.removeEventListener('mouseup', up)
      b.removeEventListener('dblclick', dbl); b.removeEventListener('wheel', wheel); b.removeEventListener('contextmenu', ctx)
    }
  }, [])
}

// ------------------------------------------------------------------------------------------------ landscape
export interface LandscapeApi { resetCamera: () => void; firstMonth: () => number; lastMonth: () => number }
export const Landscape = forwardRef<LandscapeApi, {
  rows: LandRow[]; slice: number; onInfo: (t: string) => void; onOpen2D: (key: string, month: number) => void
}>(function Landscape({ rows, slice, onInfo, onOpen2D }, api) {
  const kX = 0.25
  const s = useRef({
    rows: [] as LandRow[], z: [] as number[], m0: 0, m1: 0, kRow: 0.8, kGap: 4, h: 7, cam: new OrbitCamera(),
    hover: [-1, -1] as [number, number], sel: [-1, -1] as [number, number], boxes: null as BoxRenderer | null, plane: null as BoxRenderer | null,
    dirty: true, keys: '',
  }).current
  const span = (i: number) => { const f = s.rows[i].chain.freq; return f === 'A' ? 12 : f === 'Q' ? 3 : 1 }
  const height = (c: Cell) => s.h * 0.03 + c.rank * s.h
  const resetCamera = () => {
    const w = (s.m1 - s.m0 + 1) * kX, d = s.z.length ? s.z[s.z.length - 1] : 10
    s.cam.target = [w * 0.5, 0, d * 0.5]
    s.cam.dist = Math.max(30, Math.max(w, d) * 1.6) // whole landscape in view, labels included
    s.cam.yaw = -24; s.cam.pitch = 34
  }
  // a store change reloads the same chains: the camera and the selection stay; another set of rows resets them
  const keys = rows.map((r) => r.chain.key).join('|')
  if (rows !== s.rows) {
    const same = keys === s.keys
    s.rows = rows; s.keys = keys
    s.m0 = Infinity; s.m1 = 0
    rows.forEach((r, i) => { for (const c of r.cells) { s.m0 = Math.min(s.m0, c.month); s.m1 = Math.max(s.m1, c.month + span(i) - 1) } })
    if (!Number.isFinite(s.m0)) { s.m0 = curMonth() - 120; s.m1 = s.m0 + 132 }
    const width = (s.m1 - s.m0 + 1) * kX
    let groups = 1
    for (let i = 1; i < rows.length; i++) if (rows[i].group !== rows[i - 1].group) groups++
    s.kRow = Math.min(Math.max(0.12, (width * 0.95) / Math.max(1, rows.length + groups * 4)), Math.max(0.12, width * 0.05))
    s.kGap = s.kRow * 4
    s.h = Math.max(4, width * 0.07)
    s.z = []
    let z = 0, g = ''
    rows.forEach((r, i) => {
      if (i > 0 && r.group !== g) z += s.kGap
      if (i > 0 && !r.forecast) z += s.kRow
      else if (i > 0) z += s.kRow * 0.55 // a forecast sits close behind the chain it predicts
      g = r.group
      s.z.push(z)
    })
    if (!same) { s.hover = [-1, -1]; s.sel = [-1, -1]; resetCamera() }
    s.dirty = true
  }
  const describe = (row: number, cell: number) => {
    if (row < 0) return ''
    const r = s.rows[row], c = r.cells[cell]
    let t = tr('%1 · %2 — %3: %4 — rank %5 / 100 in its chain', r.chain.subject, tr(r.chain.indicator), periodOfMonth(c.month, r.chain.freq),
      cellValue(c.value, r.chain.unit), Math.round(c.rank * 100))
    if (c.revisions) t += '  ·  ' + trn('%n revision(s)', c.revisions)
    if (r.forecast) t += '  ·  ' + tr('forecast')
    return t
  }
  const pick = (x: number, y: number, w: number, h: number): [number, number] => {
    const { o, d } = s.cam.ray(x, y, w, h)
    if (Math.abs(d[2]) < 1e-6) return [-1, -1]
    let best = 1e30
    let hit: [number, number] = [-1, -1]
    for (let i = 0; i < s.rows.length; i++) {
      const t = (s.z[i] - o[2]) / d[2]
      if (t <= 0 || t >= best) continue
      const px = o[0] + t * d[0], py = o[1] + t * d[1]
      const month = s.m0 + px / kX
      const cells = s.rows[i].cells
      let k = -1
      let lo = 0, hi = cells.length
      while (lo < hi) { const mid = (lo + hi) >> 1; if (month < cells[mid].month) hi = mid; else lo = mid + 1 }
      k = lo - 1
      if (k < 0) continue
      if (month >= cells[k].month + span(i)) continue
      if (py < -s.h * 0.02 || py > height(cells[k]) + s.h * 0.02) continue
      best = t; hit = [i, k]
    }
    return hit
  }
  const { box, gref, request } = useGl((g) => {
    if (!g.gl) return
    const gl = g.gl
    if (!s.boxes) { s.boxes = new BoxRenderer(gl); s.plane = new BoxRenderer(gl); s.dirty = true }
    clear(gl, g.w, g.h)
    const p = pal()
    if (s.dirty) {
      const out: number[] = []
      const warn = rgbOf(p.warn)
      s.rows.forEach((r, i) => {
        const sp = span(i), z = s.z[i], col = rgbOf(r.colour)
        for (const c of r.cells) {
          const x = (c.month - s.m0 + sp * 0.5) * kX, hh = height(c)
          const k = 0.3 + 0.7 * c.rank // brightness follows the rank
          out.push(x, 0, z, sp * kX * 0.86, hh, s.kRow * (r.forecast ? 0.45 : 0.72), col[0] * k, col[1] * k, col[2] * k, r.forecast ? 0.5 : 1, c.month, i, 0, sp)
          if (c.revisions > 0) out.push(x, hh, z, sp * kX * 0.86, s.h * 0.02, s.kRow * 0.72, warn[0], warn[1], warn[2], 1, c.month, i, 0, sp)
        }
      })
      out.push(...plane(curMonth(), p.accent, 0.16)) // today
      s.boxes.setInstances(new Float32Array(out))
      s.dirty = false
    }
    s.plane!.setInstances(new Float32Array(slice >= 0 ? plane(slice, p.text, 0.22) : []))
    const vp = s.cam.vp(g.w, g.h)
    s.boxes.draw(vp, slice >= 0 ? 0 : -1, slice, 1)
    s.plane!.draw(vp)
    labels(g)
  }, [rows, slice])
  function plane(month: number, col: string, a: number): number[] {
    const depth = (s.z.length ? s.z[s.z.length - 1] : 10) + s.kRow * 2
    const x = (month - s.m0 + 0.5) * kX
    const c = rgbOf(col)
    return [x, 0, depth * 0.5 - 1, 0.06, s.h * 1.15, depth, c[0], c[1], c[2], a, -1, -1, -1, 0]
  }
  function labels(g: Gl) {
    const c = overlay2d(g), p = pal(), w = g.w, h = g.h
    const inView = (pt: [number, number] | null) => pt && pt[0] >= 0 && pt[1] >= 0 && pt[0] < w && pt[1] < h
    // years along the front edge
    const years = Math.floor((s.m1 - s.m0) / 12)
    const step = years > 60 ? 10 : years > 25 ? 5 : years > 10 ? 2 : 1
    c.font = font.mono(9); c.fillStyle = p.textMute; c.textAlign = 'center'; c.textBaseline = 'middle'
    const front = (s.z.length ? s.z[s.z.length - 1] : 0) + s.kRow * 4
    for (let y = Math.floor(s.m0 / 12 / step) * step; y * 12 <= s.m1; y += step) {
      const pt = s.cam.project([(y * 12 - s.m0) * kX, 0, front], w, h)
      if (inView(pt)) c.fillText(String(y), pt![0], pt![1] + 7)
    }
    // plateau names at the left edge, a label that would overlap another skipped
    const used: { x: number; y: number; w: number; h: number }[] = []
    c.textAlign = 'right'
    let g0 = ''
    for (let i = 0; i < s.rows.length; i++) {
      if (s.rows[i].group === g0) continue
      g0 = s.rows[i].group
      let last = i
      while (last + 1 < s.rows.length && s.rows[last + 1].group === g0) last++
      const pt = s.cam.project([-(s.m1 - s.m0) * kX * 0.015, 0, (s.z[i] + s.z[last]) * 0.5], w, h)
      if (!inView(pt)) continue
      const r = { x: pt![0] - 220, y: pt![1] - 8, w: 216, h: 16 }
      if (used.some((u) => u.x < r.x + r.w && r.x < u.x + u.w && u.y - 2 < r.y + r.h && r.y < u.y + u.h + 2)) continue
      used.push(r)
      c.font = font.mono(9, 700); c.letterSpacing = '1.4px'; c.fillStyle = s.rows[i].colour
      c.fillText(g0, r.x + r.w, r.y + 8)
      c.letterSpacing = '0px'
    }
    c.textAlign = 'left'
    // the hovered / selected chain's name next to its row
    for (const hs of [s.hover, s.sel]) {
      if (hs[0] < 0 || !s.rows[hs[0]]) continue
      const r = s.rows[hs[0]], cell = r.cells[hs[1]]
      if (!cell) continue
      const pt = s.cam.project([(cell.month - s.m0 + 0.5) * kX, height(cell) + s.h * 0.05, s.z[hs[0]]], w, h)
      if (!pt) continue
      bubble(c, pt[0], pt[1], `${r.chain.subject} · ${tr(r.chain.indicator)}`, r.colour)
    }
    if (!s.rows.length) {
      c.font = font.sans(12); c.fillStyle = p.textMute; c.textAlign = 'center'
      wrapText(c, tr('Tick chains on the left (or TICK ALL) to raise the landscape.'), w / 2, h / 2, w - 48, 16)
      c.textAlign = 'left'
    }
  }
  useImperativeHandle(api, () => ({ resetCamera: () => { resetCamera(); request() }, firstMonth: () => s.m0, lastMonth: () => s.m1 }), [])
  usePointer(box, {
    orbit: (dx, dy, pan) => {
      if (pan) {
        const y = (s.cam.yaw * Math.PI) / 180, k = s.cam.dist * 0.0018
        const right: V3 = [Math.cos(y), 0, -Math.sin(y)], fwd: V3 = [-Math.sin(y), 0, -Math.cos(y)]
        for (let i = 0; i < 3; i++) s.cam.target[i] += (-dx * right[i] + dy * fwd[i]) * k
      } else {
        s.cam.yaw -= dx * 0.35
        s.cam.pitch = Math.max(5, Math.min(88, s.cam.pitch + dy * 0.3))
      }
      request()
    },
    hover: (x, y) => {
      const g = gref.current!
      const hh = pick(x, y, g.w, g.h)
      if (hh[0] !== s.hover[0] || hh[1] !== s.hover[1]) {
        s.hover = hh
        onInfo(hh[0] >= 0 ? describe(hh[0], hh[1]) : s.sel[0] >= 0 ? describe(s.sel[0], s.sel[1]) : '')
        request()
      }
    },
    click: (x, y) => { const g = gref.current!; s.sel = pick(x, y, g.w, g.h); onInfo(describe(s.sel[0], s.sel[1])); request() },
    dbl: (x, y) => { const g = gref.current!; const hh = pick(x, y, g.w, g.h); if (hh[0] >= 0) onOpen2D(s.rows[hh[0]].chain.key, s.rows[hh[0]].cells[hh[1]].month) },
    wheel: (steps) => { s.cam.dist = Math.max(3, Math.min(6000, s.cam.dist * Math.pow(0.88, steps))); request() },
  })
  return (
    <div ref={box} className="md-gl">
      <canvas className="gl" />
      <canvas className="ov" />
    </div>
  )
})

// ------------------------------------------------------------------------------------------------ macro cube
/** diverging scale: lowest of the series' history → blue, middle → grey, highest → orange */
function rankColour(r: number): [number, number, number] {
  const dark = isDark()
  const lo = rgbOf(dark ? '#3b82f6' : '#1d4ed8'), mid = rgbOf(dark ? '#64748b' : '#94a3b8'), hi = rgbOf(dark ? '#f97316' : '#c2410c')
  const a = r < 0.5 ? lo : mid, b = r < 0.5 ? mid : hi
  const t = r < 0.5 ? r * 2 : (r - 0.5) * 2
  return [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}
const css3 = (c: [number, number, number]) => `rgb(${Math.round(c[0] * 255)},${Math.round(c[1] * 255)},${Math.round(c[2] * 255)})`

export interface CubeApi { frame: () => void; firstMonth: () => number; lastMonth: () => number; sliceTitle: () => string }
export const MacroCube = forwardRef<CubeApi, {
  countries: string[]; indicators: string[]; series: CubeSeries[]; axis: Axis; value: number
  onInfo: (t: string) => void; onOpen2D: (key: string, month: number) => void
}>(function MacroCube({ countries, indicators, series, axis, value, onInfo, onOpen2D }, api) {
  const kX = 0.12, kY = 1.1, kZ = 4.0
  const s = useRef({
    countries: [] as string[], indicators: [] as string[], series: [] as CubeSeries[], index: new Map<string, number>(),
    m0: 0, m1: 0, axis: 0 as Axis, value: 0, cam: new OrbitCamera(), boxes: null as BoxRenderer | null, dirty: true, hoverS: -1, hoverC: -1,
  }).current
  const xOf = (m: number) => (m - s.m0) * kX, yOf = (c: number) => c * kY, zOf = (k: number) => k * kZ
  const frame = () => {
    const w = xOf(s.m1 + 1), h = yOf(s.countries.length), d = zOf(s.indicators.length)
    if (s.axis === 0) { s.cam.target = [xOf(s.value), h * 0.5, d * 0.5]; s.cam.yaw = 72; s.cam.pitch = 10; s.cam.dist = Math.max(h, d) * 1.35 }
    else if (s.axis === 1) { s.cam.target = [w * 0.5, yOf(s.value), d * 0.5]; s.cam.yaw = 0; s.cam.pitch = 68; s.cam.dist = Math.max(w, d) * 1.05 }
    else { s.cam.target = [w * 0.5, h * 0.5, zOf(s.value)]; s.cam.yaw = 8; s.cam.pitch = 8; s.cam.dist = Math.max(w, h) * 1.05 }
  }
  if (series !== s.series || countries.join('|') !== s.countries.join('|') || indicators.join('|') !== s.indicators.join('|')) {
    const sameAxes = countries.join('|') === s.countries.join('|') && indicators.join('|') === s.indicators.join('|')
    const o0 = s.m0, o1 = s.m1
    s.countries = countries; s.indicators = indicators; s.series = series
    s.index = new Map()
    s.hoverS = -1; s.hoverC = -1
    s.m0 = Infinity; s.m1 = 0
    series.forEach((x, i) => { s.index.set(`${x.country}|${x.indicator}`, i); for (const c of x.cells) { s.m0 = Math.min(s.m0, c.month); s.m1 = Math.max(s.m1, c.month + x.span - 1) } })
    if (!Number.isFinite(s.m0)) { s.m0 = curMonth() - 120; s.m1 = s.m0 + 120 }
    s.dirty = true
    if (!(sameAxes && s.m0 === o0 && s.m1 === o1)) { s.axis = axis; s.value = value; frame() }
  }
  if (axis !== s.axis || value !== s.value) {
    const turned = axis !== s.axis
    s.axis = axis; s.value = value; s.hoverS = -1
    if (turned) frame()
  }
  const sliceTitle = () => {
    if (s.axis === 0) { const m = s.value; return localMonthYear(new Date(Date.UTC(Math.floor(m / 12), m % 12, 1)), true) }
    return s.axis === 1 ? s.countries[s.value] ?? '' : s.indicators[s.value] ?? ''
  }
  const pick = (x: number, y: number, w: number, h: number): [number, number] => {
    const { o, d } = s.cam.ray(x, y, w, h)
    let t = 0
    if (s.axis === 0) { if (Math.abs(d[0]) < 1e-6) return [-1, -1]; t = (xOf(s.value) + kX * 0.5 - o[0]) / d[0] }
    else if (s.axis === 1) { if (Math.abs(d[1]) < 1e-6) return [-1, -1]; t = (yOf(s.value) + kY * 0.4 - o[1]) / d[1] }
    else { if (Math.abs(d[2]) < 1e-6) return [-1, -1]; t = (zOf(s.value) - o[2]) / d[2] }
    if (t <= 0) return [-1, -1]
    const p: V3 = [o[0] + t * d[0], o[1] + t * d[1], o[2] + t * d[2]]
    const month = s.axis === 0 ? s.value : s.m0 + Math.floor(p[0] / kX)
    const country = s.axis === 1 ? s.value : Math.floor(p[1] / kY + 0.05)
    const ind = s.axis === 2 ? s.value : Math.round(p[2] / kZ)
    const si = s.index.get(`${country}|${ind}`)
    if (si == null) return [-1, -1]
    const cells = s.series[si].cells
    let lo = 0, hi = cells.length
    while (lo < hi) { const mid = (lo + hi) >> 1; if (month < cells[mid].month) hi = mid; else lo = mid + 1 }
    const k = lo - 1
    if (k < 0 || month >= cells[k].month + s.series[si].span) return [-1, -1]
    return [si, k]
  }
  const describe = (si: number, ci: number) => {
    if (si < 0) return ''
    const x = s.series[si], c = x.cells[ci]
    return tr('%1 · %2 — %3: %4 — rank %5 / 100 in its chain', s.countries[x.country] ?? '', s.indicators[x.indicator] ?? '', periodOfMonth(c.month, x.span),
      cellValue(c.value, x.unit), Math.round(c.rank * 100))
  }
  const { box, gref, request } = useGl((g) => {
    if (!g.gl) return
    const gl = g.gl
    if (!s.boxes) { s.boxes = new BoxRenderer(gl); s.dirty = true }
    clear(gl, g.w, g.h)
    if (s.dirty) {
      let n = 0
      for (const x of s.series) n += x.cells.length
      const out = new Float32Array(n * INSTANCE_FLOATS)
      let o = 0
      for (const x of s.series) for (const c of x.cells) {
        const col = rankColour(c.rank)
        out.set([xOf(c.month) + x.span * kX * 0.5, yOf(x.country), zOf(x.indicator), x.span * kX * 0.92, kY * 0.82, kZ * 0.8, col[0], col[1], col[2], 1,
          c.month, x.country, x.indicator, x.span], o)
        o += INSTANCE_FLOATS
      }
      s.boxes.setInstances(out)
      s.dirty = false
    }
    // the slice faces the camera; what lies between them is hidden, what lies behind stays as a faint ghost
    s.boxes.draw(s.cam.vp(g.w, g.h), s.axis, s.value, 0.03, true)
    labels(g)
  }, [series, axis, value, countries, indicators])
  function labels(g: Gl) {
    const c = overlay2d(g), p = pal(), w = g.w, h = g.h
    const put = (items: [V3, string][], right: boolean, col: string) => {
      c.font = font.sans(10); c.fillStyle = col; c.textBaseline = 'middle'; c.textAlign = right ? 'right' : 'left'
      const used: number[][] = []
      for (const [pt3, text] of items) {
        const pt = s.cam.project(pt3, w, h)
        if (!pt || pt[0] < 0 || pt[1] < 0 || pt[0] >= w || pt[1] >= h) continue
        const r = right ? [pt[0] - 184, pt[1] - 7, 180, 14] : [pt[0] + 4, pt[1] - 7, 180, 14]
        if (used.some((u) => u[0] < r[0] + r[2] && r[0] < u[0] + u[2] && u[1] - 2 < r[1] + r[3] && r[1] < u[1] + u[3] + 2)) continue
        used.push(r)
        c.fillText(text, right ? r[0] + r[2] : r[0], pt[1])
      }
      c.textAlign = 'left'
    }
    const hh = yOf(s.countries.length), d = zOf(s.indicators.length)
    if (s.axis === 0 || s.axis === 2) {
      const x = s.axis === 0 ? xOf(s.value) : -1, z = s.axis === 0 ? -1.2 : zOf(s.value)
      put(s.countries.map((n, i) => [[x, yOf(i) + kY * 0.4, z], n]), true, p.textDim)
    }
    if (s.axis === 0 || s.axis === 1) {
      const x = s.axis === 0 ? xOf(s.value) : -1, y = s.axis === 0 ? hh + 0.8 : yOf(s.value) + kY
      put(s.indicators.map((n, k) => [[x, y, zOf(k)], n]), s.axis !== 0, p.textDim)
    }
    if (s.axis !== 0) { // years along the time axis
      const years = Math.floor((s.m1 - s.m0) / 12), step = years > 60 ? 10 : years > 25 ? 5 : 2
      const y = s.axis === 1 ? yOf(s.value) : -1.2, z = s.axis === 1 ? d + 1 : zOf(s.value)
      const items: [V3, string][] = []
      for (let yr = Math.floor(s.m0 / 12 / step) * step; yr * 12 <= s.m1; yr += step) items.push([[xOf(yr * 12), y, z], String(yr)])
      put(items, false, p.textMute)
    }
    if (s.hoverS >= 0 && s.series[s.hoverS]?.cells[s.hoverC]) {
      const x = s.series[s.hoverS], cell = x.cells[s.hoverC]
      const pt = s.cam.project([xOf(cell.month) + x.span * kX * 0.5, yOf(x.country) + kY, zOf(x.indicator)], w, h)
      if (pt) bubble(c, pt[0], pt[1], `${s.countries[x.country] ?? ''} · ${s.indicators[x.indicator] ?? ''}`, css3(rankColour(cell.rank)))
    }
    if (!s.series.length) {
      c.font = font.sans(12); c.fillStyle = p.textMute; c.textAlign = 'center'; c.textBaseline = 'middle'
      c.fillText(tr('No macro chain yet: the import fills them.'), w / 2, h / 2)
      c.textAlign = 'left'
    }
  }
  useImperativeHandle(api, () => ({ frame: () => { frame(); request() }, firstMonth: () => s.m0, lastMonth: () => s.m1, sliceTitle }), [])
  usePointer(box, {
    orbit: (dx, dy, pan) => {
      if (pan) {
        const y = (s.cam.yaw * Math.PI) / 180, k = s.cam.dist * 0.0018
        const right: V3 = [Math.cos(y), 0, -Math.sin(y)]
        for (let i = 0; i < 3; i++) s.cam.target[i] += (-dx * right[i] + dy * (i === 1 ? 1 : 0)) * k
      } else {
        s.cam.yaw -= dx * 0.35
        s.cam.pitch = Math.max(-80, Math.min(88, s.cam.pitch + dy * 0.3))
      }
      request()
    },
    hover: (x, y) => {
      const g = gref.current!
      const [si, ci] = pick(x, y, g.w, g.h)
      if (si !== s.hoverS || ci !== s.hoverC) { s.hoverS = si; s.hoverC = ci; onInfo(describe(si, ci)); request() }
    },
    click: () => {},
    dbl: (x, y) => { const g = gref.current!; const [si, ci] = pick(x, y, g.w, g.h); if (si >= 0) onOpen2D(s.series[si].key, s.series[si].cells[ci].month) },
    wheel: (steps) => { s.cam.dist = Math.max(3, Math.min(4000, s.cam.dist * Math.pow(0.88, steps))); request() },
  })
  return (
    <div ref={box} className="md-gl">
      <canvas className="gl" />
      <canvas className="ov" />
    </div>
  )
})
