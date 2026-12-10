// The globe of Geo › Geo and Geo › History: an orthographic Earth (d3-geo) on a canvas, Natural Earth land, a 15°
// graticule, and the layers the page turns on: shipping lanes, chokepoints, production sites, History's circles (`points`) and heat layer (`heat`: a Web Mercator picture laid on the sphere). Drag to spin, the
// wheel (or + / −) to zoom, a click picks the nearest mark. ▶ spins it (and moves the lanes' dashes) at 20 fps while the
// page is on screen; otherwise it paints only when something changes.
// Hooks: DW_GEO_VIEW ("lon,lat[,zoom]": the centre of the view), DW_GEO_PLAY=1 (spinning at start).
import { forwardRef, useEffect, useImperativeHandle, useMemo, useRef, useState } from 'react'
import { geoDistance, geoGraticule10, geoOrthographic, geoPath, type GeoPermissibleObjects } from 'd3-geo'
import { useCanvas } from '../../../core/canvas'
import { hook, useAnimationFrame } from '../../../core/page'
import { useFingerMouse } from '../../../core/touch'
import { alpha, font, isDefault, map, pal, roles } from '../../../core/theme'
import { t } from '../../../core/i18n'
import { commodityByKey, groupColour, laneColour, type Chokepoint, type Country, type Lane, type Site } from './data'

/** A circle of Geo › History (a chokepoint and its traffic of the day). */
export interface Point { id: string; name: string; lon: number; lat: number; r: number; colour: string }
/** A Web Mercator picture of the world (latitudes ±85.05°), laid on the sphere; `key` changes with its content. */
export interface HeatLayer { key: string; image: ImageData }
export type Sel = { type: 'site'; site: Site } | { type: 'choke'; choke: Chokepoint } | { type: 'point'; point: Point }
export const selKey = (s: Sel | null) => !s ? '' : s.type === 'site' ? `site:${s.site.id}` : s.type === 'choke' ? `choke:${s.choke.id}`
  : `point:${s.point.id}`
export interface GlobeHandle { flyTo(lon: number, lat: number): void }

interface Props {
  countries: Country[]; lanes: Lane[]; chokes: Chokepoint[]; sites: Site[]
  points?: Point[]; heat?: HeatLayer | null
  /** Sites ringed in a colour of their own (Geo's crop health): site id → colour. */
  rings?: Map<string, string>
  selected: Sel | null; onSelect: (s: Sel | null) => void
  /** A hint other than Geo's. */
  hint?: string
}

const HOME: [number, number] = [20, -25]   // d3 rotation: the view centred on 20° W, 25° N (the Atlantic, as the reference)
const ZOOM_MIN = 0.8, ZOOM_MAX = 14
const SPIN = 4   // °/s
const graticule = geoGraticule10()
const clamp = (v: number, a: number, b: number) => Math.max(a, Math.min(b, v))
const name = (s: Sel) => s.type === 'site' ? s.site.name : s.type === 'choke' ? s.choke.name : s.point.name
const RAD = Math.PI / 180
const MERC_MAX = 85.0511287798

/** The heat picture as seen from the view: each pixel of the globe's disc (at most `max` px across) is traced back to
 *  its longitude and latitude (inverse orthographic), then read from the Mercator picture. */
function reproject(heat: ImageData, rot: [number, number], R: number, max: number): HTMLCanvasElement | null {
  const k = Math.min(1, max / (2 * R))
  const N = Math.max(8, Math.ceil(2 * R * k))
  const c = document.createElement('canvas')
  c.width = N; c.height = N
  const g = c.getContext('2d')
  if (!g) return null
  const out = g.createImageData(N, N), o = out.data, src = heat.data, W = heat.width, H = heat.height
  const lam0 = -rot[0] * RAD, phi0 = -rot[1] * RAD, sp = Math.sin(phi0), cp = Math.cos(phi0)
  const yMax = Math.log(Math.tan(Math.PI / 4 + (MERC_MAX * RAD) / 2))
  for (let j = 0; j < N; j++) {
    const Y = 1 - ((j + 0.5) / N) * 2   // up
    for (let i = 0; i < N; i++) {
      const X = ((i + 0.5) / N) * 2 - 1
      const rr = X * X + Y * Y
      if (rr >= 1) continue
      const cosc = Math.sqrt(1 - rr)
      const lat = Math.asin(Math.max(-1, Math.min(1, cosc * sp + Y * cp)))
      if (Math.abs(lat) > MERC_MAX * RAD) continue
      const lon = lam0 + Math.atan2(X, cosc * cp - Y * sp)
      let u = (lon / (2 * Math.PI) + 0.5) % 1; if (u < 0) u += 1
      const v = (1 - Math.log(Math.tan(Math.PI / 4 + lat / 2)) / yMax) / 2
      const sx = Math.min(W - 1, (u * W) | 0), sy = Math.min(H - 1, Math.max(0, (v * H) | 0))
      const a = (sy * W + sx) * 4
      if (!src[a + 3]) continue
      const b = (j * N + i) * 4
      o[b] = src[a]; o[b + 1] = src[a + 1]; o[b + 2] = src[a + 2]; o[b + 3] = src[a + 3]
    }
  }
  g.putImageData(out, 0, 0)
  return c
}

function startView(): { rot: [number, number]; zoom: number } {
  const v = (hook('DW_GEO_VIEW') ?? '').split(',').map(Number)
  if (v.length >= 2 && v.every(Number.isFinite)) return { rot: [-v[0], clamp(-v[1], -90, 90)], zoom: clamp(v[2] || 1, ZOOM_MIN, ZOOM_MAX) }
  return { rot: [...HOME], zoom: 1 }
}

export const GeoGlobe = forwardRef<GlobeHandle, Props>(function GeoGlobe(props, ref) {
  const st = useRef({ ...startView(), drag: null as null | { x: number; y: number; rot: [number, number]; moved: boolean },
    fly: null as null | { from: [number, number]; to: [number, number]; t0: number }, flow: 0, last: 0,
    heat: null as null | { key: string; canvas: HTMLCanvasElement | null } })
  const [playing, setPlaying] = useState(hook('DW_GEO_PLAY') === '1')
  const [flying, setFlying] = useState(false)
  const [hover, setHover] = useState<{ sel: Sel } | null>(null)
  const hits = useRef<{ x: number; y: number; r: number; sel: Sel }[]>([])
  const land = useMemo<GeoPermissibleObjects>(() => ({ type: 'MultiPolygon', coordinates: props.countries.flatMap((c) => c.rings.map((r) => [r])) }), [props.countries])
  const selected = selKey(props.selected)

  const canvas = useCanvas((g, w, h) => paint(g, w, h), [land, props.lanes, props.chokes, props.sites, props.rings, props.points, props.heat?.key, selected, hover?.sel && selKey(hover.sel)])
  const moving = playing || flying
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useEffect(() => { if (!moving) canvas.repaint() }, [moving])
  useFingerMouse(canvas, { pan: 'none' })

  useImperativeHandle(ref, () => ({
    flyTo(lon, lat) {
      const s = st.current
      const to: [number, number] = [-lon, clamp(-lat, -90, 90)]
      // the shorter way round
      while (to[0] - s.rot[0] > 180) to[0] -= 360
      while (to[0] - s.rot[0] < -180) to[0] += 360
      s.fly = { from: [...s.rot], to, t0: performance.now() }
      s.last = 0
      setFlying(true)
    },
  }), [])

  useAnimationFrame((now) => {
    const s = st.current
    const dt = s.last ? Math.min(0.2, (now - s.last) / 1000) : 0
    s.last = now
    if (s.fly) {
      const k = clamp((now - s.fly.t0) / 700, 0, 1), e = k < 0.5 ? 2 * k * k : 1 - (-2 * k + 2) ** 2 / 2
      s.rot = [s.fly.from[0] + (s.fly.to[0] - s.fly.from[0]) * e, s.fly.from[1] + (s.fly.to[1] - s.fly.from[1]) * e]
      if (k >= 1) { s.fly = null; setFlying(false) }
    } else if (playing && !s.drag) s.rot = [s.rot[0] + SPIN * dt, s.rot[1]]
    if (playing) s.flow = (s.flow + dt * 14) % 1000
    canvas.repaint()
  }, 20, playing || flying)

  function projection(w: number, h: number) {
    const s = st.current
    const R = (Math.min(w, h) / 2) * 0.92 * s.zoom
    return { R, cx: w / 2, cy: h / 2, proj: geoOrthographic().scale(R).translate([w / 2, h / 2]).rotate([s.rot[0], s.rot[1], 0]).clipAngle(90).precision(0.7) }
  }

  /** The globe's colours: the reference's warm tones in Deepwater, the theme's globe roles in the others. */
  function look() {
    if (isDefault()) return { back: '#15120e', grid: '#221d17', seaIn: '#221a14', seaOut: '#110d0a', grat: '#2a231b', land: '#2f2822', border: '#463c31', limb: '#6e5c45', halo: '#c48a1a' }
    const r = roles()
    return { back: r.background, grid: r.gridLine, seaIn: r.oceanInner, seaOut: r.oceanOuter, grat: r.graticule, land: r.land, border: r.landBorder, limb: r.panelLine, halo: r.halo }
  }

  function paint(g: CanvasRenderingContext2D, w: number, h: number) {
    const p = pal(), s = st.current, c = look()
    const { R, cx, cy, proj } = projection(w, h)
    const path = geoPath(proj, g)
    const centre: [number, number] = [-s.rot[0], -s.rot[1]]
    const visible = (lon: number, lat: number) => geoDistance([lon, lat], centre) < Math.PI / 2 - 0.01
    // backdrop: the page colour and a square grid
    g.fillStyle = c.back; g.fillRect(0, 0, w, h)
    g.strokeStyle = c.grid; g.lineWidth = 1; g.beginPath()
    for (let x = (cx % 48) + 0.5; x < w; x += 48) { g.moveTo(x, 0); g.lineTo(x, h) }
    for (let y = (cy % 48) + 0.5; y < h; y += 48) { g.moveTo(0, y); g.lineTo(w, y) }
    g.stroke()
    // halo
    const halo = g.createRadialGradient(cx, cy, R * 0.98, cx, cy, R * 1.09)
    halo.addColorStop(0, alpha(c.halo, 30)); halo.addColorStop(1, alpha(c.halo, 0))
    g.fillStyle = halo; g.beginPath(); g.arc(cx, cy, R * 1.09, 0, Math.PI * 2); g.fill()
    // ocean
    const sea = g.createRadialGradient(cx - R * 0.15, cy - R * 0.2, R * 0.05, cx, cy, R)
    sea.addColorStop(0, c.seaIn); sea.addColorStop(1, c.seaOut)
    g.fillStyle = sea; g.beginPath(); path({ type: 'Sphere' }); g.fill()
    g.strokeStyle = c.grat; g.lineWidth = 0.6; g.beginPath(); path(graticule); g.stroke()
    // the heat layer (traced again only when the view or the picture changed; coarser while the globe moves)
    if (props.heat) {
      const max = s.drag?.moved || moving ? 260 : 560
      const key = `${props.heat.key}|${s.rot[0].toFixed(2)},${s.rot[1].toFixed(2)}|${R.toFixed(1)}|${max}`
      if (s.heat?.key !== key) s.heat = { key, canvas: reproject(props.heat.image, s.rot, R, max) }
      if (s.heat.canvas) {
        g.save(); g.imageSmoothingEnabled = true; g.globalAlpha = 0.9
        g.drawImage(s.heat.canvas, cx - R, cy - R, 2 * R, 2 * R); g.restore()
      }
    }
    // land and borders
    g.beginPath(); path(land); g.fillStyle = c.land; g.fill()
    g.strokeStyle = c.border; g.lineWidth = 0.6; g.stroke()
    // limb
    g.strokeStyle = c.limb; g.lineWidth = 1.2; g.beginPath(); path({ type: 'Sphere' }); g.stroke()

    const out: typeof hits.current = []
    const sz = Math.pow(s.zoom, 0.35)
    // shipping lanes (dashes flow while the globe spins)
    g.save()
    g.lineCap = 'round'
    for (const l of props.lanes) {
      g.strokeStyle = alpha(laneColour(l.kind), 150); g.lineWidth = 1.5 * sz
      g.setLineDash([7 * sz, 6 * sz]); g.lineDashOffset = -s.flow * sz
      g.beginPath(); path({ type: 'LineString', coordinates: l.points }); g.stroke()
    }
    g.restore()
    // History's circles: area for the day's traffic
    for (const pt of props.points ?? []) {
      if (!visible(pt.lon, pt.lat)) continue
      const q = proj([pt.lon, pt.lat]); if (!q) continue
      const r = Math.max(2, pt.r * sz)
      g.fillStyle = alpha(pt.colour, 70); g.strokeStyle = pt.colour; g.lineWidth = 1.4
      g.beginPath(); g.arc(q[0], q[1], r, 0, Math.PI * 2); g.fill(); g.stroke()
      g.fillStyle = pt.colour; g.beginPath(); g.arc(q[0], q[1], 1.8, 0, Math.PI * 2); g.fill()
      out.push({ x: q[0], y: q[1], r: Math.max(6, r), sel: { type: 'point', point: pt } })
    }
    // production sites
    for (const site of props.sites) {
      if (!visible(site.lon, site.lat)) continue
      const q = proj([site.lon, site.lat]); if (!q) continue
      const c = groupColour(commodityByKey.get(site.commodity)!.group)
      const r = 3.6 * sz
      g.fillStyle = alpha(c, 60); g.beginPath(); g.arc(q[0], q[1], r * 2.1, 0, Math.PI * 2); g.fill()
      const ring = props.rings?.get(site.id)
      if (ring) { g.strokeStyle = ring; g.lineWidth = 2; g.beginPath(); g.arc(q[0], q[1], r * 2.1, 0, Math.PI * 2); g.stroke() }
      g.fillStyle = c; g.strokeStyle = map('#0a0806'); g.lineWidth = 1
      g.beginPath(); g.arc(q[0], q[1], r, 0, Math.PI * 2); g.fill(); g.stroke()
      out.push({ x: q[0], y: q[1], r: r + 4, sel: { type: 'site', site } })
    }
    // chokepoints: diamonds with their names
    g.font = font.mono(9, 600); g.textBaseline = 'middle'
    for (const ch of props.chokes) {
      if (!visible(ch.lon, ch.lat)) continue
      const q = proj([ch.lon, ch.lat]); if (!q) continue
      const d = 5 * sz
      g.fillStyle = c.back; g.strokeStyle = p.accent; g.lineWidth = 1.4
      g.beginPath(); g.moveTo(q[0], q[1] - d); g.lineTo(q[0] + d, q[1]); g.lineTo(q[0], q[1] + d); g.lineTo(q[0] - d, q[1]); g.closePath(); g.fill(); g.stroke()
      // names beside the diamonds on a globe big enough for them (a small one names the hovered or chosen one only)
      if (R >= 260) { g.fillStyle = alpha(p.accent, 200); g.fillText(ch.name.toUpperCase(), q[0] + d + 4, q[1]) }
      out.push({ x: q[0], y: q[1], r: d + 5, sel: { type: 'choke', choke: ch } })
    }
    hits.current = out
    // the selection and the hovered item
    const mark = (sel: Sel | null, strong: boolean) => {
      if (!sel) return
      const k = selKey(sel)
      const hit = out.find((o) => selKey(o.sel) === k)
      if (!hit) return
      g.strokeStyle = strong ? p.accent : alpha(p.text, 160); g.lineWidth = strong ? 1.6 : 1
      g.beginPath(); g.arc(hit.x, hit.y, hit.r + 3, 0, Math.PI * 2); g.stroke()
      if (sel.type !== 'choke' || R < 260) label(g, name(sel), hit.x, hit.y - hit.r - 8, w)   // a chokepoint has its name beside it
    }
    mark(hover?.sel ?? null, false)
    mark(props.selected, true)
  }

  function label(g: CanvasRenderingContext2D, text: string, x: number, y: number, w: number) {
    const p = pal()
    g.font = font.mono(11, 600); g.textBaseline = 'middle'
    const tw = g.measureText(text).width + 12
    const lx = clamp(x - tw / 2, 4, w - tw - 4), ly = Math.max(12, y)
    g.fillStyle = alpha(map('#15110a'), 235); g.fillRect(lx, ly - 10, tw, 20)
    g.strokeStyle = p.borderHi; g.lineWidth = 1; g.strokeRect(lx + 0.5, ly - 9.5, tw - 1, 19)
    g.fillStyle = p.text; g.fillText(text, lx + 6, ly)
  }

  function pick(x: number, y: number): Sel | null {
    let best: Sel | null = null, bd = Infinity
    // last drawn is on top: chokepoints and History's circles, then sites
    for (const hgt of hits.current) {
      const d = Math.hypot(hgt.x - x, hgt.y - y)
      const rank = hgt.sel.type === 'site' ? 1 : 0
      if (d <= hgt.r && d + rank * 3 < bd) { bd = d + rank * 3; best = hgt.sel }
    }
    return best
  }

  // -------------------------------------------------------------------------------------------------------- input
  useEffect(() => {
    const c = canvas.current
    if (!c) return
    const local = (e: MouseEvent) => { const r = c.getBoundingClientRect(); return [e.clientX - r.left, e.clientY - r.top] as const }
    const down = (e: MouseEvent) => {
      if (e.button !== 0) return
      const [x, y] = local(e)
      st.current.drag = { x, y, rot: [...st.current.rot], moved: false }
      if (st.current.fly) { st.current.fly = null; setFlying(false) }
      // a drag goes on outside the canvas: the window's moves while it lasts (only then: a hidden page must not
      // hit-test every move of the mouse in the app)
      window.addEventListener('mousemove', move)
      window.addEventListener('mouseup', up)
    }
    const move = (e: MouseEvent) => {
      const s = st.current
      const [x, y] = local(e)
      if (s.drag) {
        const dx = x - s.drag.x, dy = y - s.drag.y
        if (Math.hypot(dx, dy) > 3) s.drag.moved = true
        if (s.drag.moved) {
          const { R } = projection(c.clientWidth, c.clientHeight)
          const k = 180 / Math.PI / R
          s.rot = [s.drag.rot[0] + dx * k, clamp(s.drag.rot[1] - dy * k, -90, 90)]
          setHover(null)
          canvas.repaint()
          return
        }
      }
      const sel = pick(x, y)
      c.style.cursor = sel ? 'pointer' : s.drag ? 'grabbing' : 'grab'
      setHover((h) => (selKey(h?.sel ?? null) === selKey(sel) ? h : sel ? { sel } : null))
    }
    // the hover: the canvas's own moves (a drag's are the window's)
    const hover = (e: MouseEvent) => { if (!st.current.drag) move(e) }
    const up = (e: MouseEvent) => {
      window.removeEventListener('mousemove', move)
      window.removeEventListener('mouseup', up)
      const s = st.current
      if (!s.drag) return
      const moved = s.drag.moved
      s.drag = null
      if (!moved) { const [x, y] = local(e); propsRef.current.onSelect(pick(x, y)) }
      else canvas.repaint()   // the heat layer at its full resolution again
    }
    const leave = () => setHover(null)
    const wheel = (e: WheelEvent) => {
      e.preventDefault()
      const s = st.current
      s.zoom = clamp(s.zoom * Math.exp(-e.deltaY * 0.0015), ZOOM_MIN, ZOOM_MAX)
      canvas.repaint()
    }
    c.addEventListener('mousedown', down)
    c.addEventListener('mousemove', hover)
    c.addEventListener('mouseleave', leave)
    c.addEventListener('wheel', wheel, { passive: false })
    return () => {
      c.removeEventListener('mousedown', down); c.removeEventListener('mousemove', hover)
      window.removeEventListener('mousemove', move); window.removeEventListener('mouseup', up)
      c.removeEventListener('mouseleave', leave); c.removeEventListener('wheel', wheel)
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])
  const propsRef = useRef(props)
  propsRef.current = props

  const zoomBy = (f: number) => { const s = st.current; s.zoom = clamp(s.zoom * f, ZOOM_MIN, ZOOM_MAX); canvas.repaint() }
  const reset = () => { const s = st.current; s.fly = { from: [...s.rot], to: [...HOME], t0: performance.now() }; s.last = 0; s.zoom = 1; setFlying(true); canvas.repaint() }

  return (
    <div className="geo-globe">
      <canvas ref={canvas} />
      <div className="geo-hint">{props.hint ?? t('geo', 'Drag to spin · scroll to zoom · click a dot')}</div>
      <div className="geo-ctl">
        <button className={playing ? 'on' : ''} onClick={() => { st.current.last = 0; setPlaying((v) => !v) }}
          title={playing ? t('geo', 'Stop the rotation') : t('geo', 'Spin the globe')}>{playing ? '❚❚' : '▶'}</button>
        <button onClick={() => zoomBy(1.5)} title={t('geo', 'Zoom in')}>+</button>
        <button onClick={() => zoomBy(1 / 1.5)} title={t('geo', 'Zoom out')}>−</button>
        <button onClick={reset} title={t('geo', 'Back to the starting view')}>⟲</button>
      </div>
    </div>
  )
})
