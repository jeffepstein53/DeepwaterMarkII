// The globe of Geo › Geo: an orthographic Earth (d3-geo) on a canvas, Natural Earth land, a 15° graticule, and the
// layers the sidebar turns on: shipping lanes, chokepoints, production sites, live AIS ships. Drag to spin, the wheel
// (or + / −) to zoom, a click picks the nearest dot. ▶ spins it (and moves the lanes' dashes) at 20 fps while the page
// is on screen; otherwise it paints only when something changes.
// Hooks: DW_GEO_VIEW ("lon,lat[,zoom]": the centre of the view), DW_GEO_PLAY=1 (spinning at start).
import { forwardRef, useEffect, useImperativeHandle, useMemo, useRef, useState } from 'react'
import { geoDistance, geoGraticule10, geoOrthographic, geoPath, type GeoPermissibleObjects } from 'd3-geo'
import { useCanvas } from '../../../core/canvas'
import { hook, useAnimationFrame } from '../../../core/page'
import { useFingerMouse } from '../../../core/touch'
import { alpha, font, isDefault, map, pal, roles } from '../../../core/theme'
import { t } from '../../../core/i18n'
import type { Ship } from '../../../api/geo'
import { commodityByKey, groupColour, laneColour, shipColour, type Chokepoint, type Country, type Lane, type Site } from './data'

export type Sel = { type: 'site'; site: Site } | { type: 'choke'; choke: Chokepoint } | { type: 'ship'; ship: Ship }
export const selKey = (s: Sel | null) => !s ? '' : s.type === 'site' ? `site:${s.site.id}` : s.type === 'choke' ? `choke:${s.choke.id}` : `ship:${s.ship.mmsi}`
export interface GlobeHandle { flyTo(lon: number, lat: number): void }

interface Props {
  countries: Country[]; lanes: Lane[]; chokes: Chokepoint[]; sites: Site[]; ships: Ship[]
  selected: Sel | null; onSelect: (s: Sel | null) => void
}

const HOME: [number, number] = [20, -25]   // d3 rotation: the view centred on 20° W, 25° N (the Atlantic, as the reference)
const ZOOM_MIN = 0.8, ZOOM_MAX = 14
const SPIN = 4   // °/s
const graticule = geoGraticule10()
const clamp = (v: number, a: number, b: number) => Math.max(a, Math.min(b, v))
const name = (s: Sel) => s.type === 'site' ? s.site.name : s.type === 'choke' ? s.choke.name : (s.ship.name || `MMSI ${s.ship.mmsi}`)

function startView(): { rot: [number, number]; zoom: number } {
  const v = (hook('DW_GEO_VIEW') ?? '').split(',').map(Number)
  if (v.length >= 2 && v.every(Number.isFinite)) return { rot: [-v[0], clamp(-v[1], -90, 90)], zoom: clamp(v[2] || 1, ZOOM_MIN, ZOOM_MAX) }
  return { rot: [...HOME], zoom: 1 }
}

export const GeoGlobe = forwardRef<GlobeHandle, Props>(function GeoGlobe(props, ref) {
  const st = useRef({ ...startView(), drag: null as null | { x: number; y: number; rot: [number, number]; moved: boolean },
    fly: null as null | { from: [number, number]; to: [number, number]; t0: number }, flow: 0, last: 0 })
  const [playing, setPlaying] = useState(hook('DW_GEO_PLAY') === '1')
  const [flying, setFlying] = useState(false)
  const [hover, setHover] = useState<{ sel: Sel } | null>(null)
  const hits = useRef<{ x: number; y: number; r: number; sel: Sel }[]>([])
  const land = useMemo<GeoPermissibleObjects>(() => ({ type: 'MultiPolygon', coordinates: props.countries.flatMap((c) => c.rings.map((r) => [r])) }), [props.countries])
  const selected = selKey(props.selected)

  const canvas = useCanvas((g, w, h) => paint(g, w, h), [land, props.lanes, props.chokes, props.sites, props.ships, selected, hover?.sel && selKey(hover.sel)])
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
    // live ships
    for (const sh of props.ships) {
      if (!visible(sh.lon, sh.lat)) continue
      const q = proj([sh.lon, sh.lat]); if (!q) continue
      const c = shipColour(sh.kind)
      g.fillStyle = alpha(c, sh.ageS > 1800 ? 110 : 220)
      const r = (sh.length && sh.length >= 300 ? 1.9 : 1.4) * sz
      g.beginPath(); g.arc(q[0], q[1], r, 0, Math.PI * 2); g.fill()
      if (s.zoom >= 3 && sh.cog != null && (sh.sog ?? 0) > 0.5) {
        const a = (sh.cog - 90) * Math.PI / 180
        g.strokeStyle = alpha(c, 170); g.lineWidth = 1; g.beginPath(); g.moveTo(q[0], q[1]); g.lineTo(q[0] + Math.cos(a) * 7, q[1] + Math.sin(a) * 7); g.stroke()
      }
      out.push({ x: q[0], y: q[1], r: Math.max(4, r + 2), sel: { type: 'ship', ship: sh } })
    }
    // production sites
    for (const site of props.sites) {
      if (!visible(site.lon, site.lat)) continue
      const q = proj([site.lon, site.lat]); if (!q) continue
      const c = groupColour(commodityByKey.get(site.commodity)!.group)
      const r = 3.6 * sz
      g.fillStyle = alpha(c, 60); g.beginPath(); g.arc(q[0], q[1], r * 2.1, 0, Math.PI * 2); g.fill()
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
    // last drawn is on top: chokepoints, then sites, then ships
    for (const hgt of hits.current) {
      const d = Math.hypot(hgt.x - x, hgt.y - y)
      const rank = hgt.sel.type === 'choke' ? 0 : hgt.sel.type === 'site' ? 1 : 2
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
    const up = (e: MouseEvent) => {
      const s = st.current
      if (!s.drag) return
      const moved = s.drag.moved
      s.drag = null
      if (!moved) { const [x, y] = local(e); propsRef.current.onSelect(pick(x, y)) }
    }
    const leave = () => setHover(null)
    const wheel = (e: WheelEvent) => {
      e.preventDefault()
      const s = st.current
      s.zoom = clamp(s.zoom * Math.exp(-e.deltaY * 0.0015), ZOOM_MIN, ZOOM_MAX)
      canvas.repaint()
    }
    c.addEventListener('mousedown', down)
    window.addEventListener('mousemove', move)
    window.addEventListener('mouseup', up)
    c.addEventListener('mouseleave', leave)
    c.addEventListener('wheel', wheel, { passive: false })
    return () => {
      c.removeEventListener('mousedown', down); window.removeEventListener('mousemove', move); window.removeEventListener('mouseup', up)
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
      <div className="geo-hint">{t('geo', 'Drag to spin · scroll to zoom · click a dot')}</div>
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
