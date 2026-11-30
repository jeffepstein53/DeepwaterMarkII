// The rotating Earth of Economy › Macro (the Qt app's economy::GlobeWidget): auto-rotates west→east at 4.5°/s, 10 fps,
// stops while hidden or a country is shown; flyTo turns it to a country; drag rotates; hover / click report countries.
import { forwardRef, useEffect, useImperativeHandle, useRef, useState } from 'react'
import { useAnimationFrame } from '../../../core/page'
import { useFingerMouse } from '../../../core/touch'
import { map, useThemeRevision, font, alpha } from '../../../core/theme'
import { t } from '../../../core/i18n'
import { countries, countryAt, DotGlobe, landDots, paintBackdrop, type Country } from './dotglobe'
import { eco } from '../eco'

const SPEED = 4.5
const wrap180 = (a: number) => { while (a > 180) a -= 360; while (a < -180) a += 360; return a }

export interface GlobeHandle { flyTo(lat: number, lon: number): void; resetView(): void }
interface Props {
  highlight: string[]; tint: Record<string, number>; nameOf: (iso: string) => string | null
  onHover: (iso: string) => void; onClick: (iso: string) => void; onContext: (iso: string, x: number, y: number) => void
  radiusFrac?: number
}

export const Globe = forwardRef<GlobeHandle, Props>(function Globe(props, ref) {
  const canvas = useRef<HTMLCanvasElement | null>(null)
  useFingerMouse(canvas, { pan: 'none' })   // a finger turns the globe (Qt: the touch's mouse events)
  const st = useRef({ rot: -40, tilt: 22, target: NaN, dragging: false, dragFrom: 0, dragRot: 0, idleAt: performance.now(), last: performance.now(),
    hover: '', mouse: [-1, -1] as [number, number], dirty: true })
  const globe = useRef(new DotGlobe())
  const [dots, setDots] = useState<[number, number, number][]>([])
  const [list, setList] = useState<Country[]>([])
  const rev = useThemeRevision()
  const propsRef = useRef(props)
  propsRef.current = props
  useEffect(() => { landDots().then(setDots); countries().then(setList) }, [])
  useEffect(() => { st.current.dirty = true }, [rev, dots, list, props.highlight.join(','), JSON.stringify(props.tint)])

  useImperativeHandle(ref, () => ({
    flyTo: (_lat, lon) => { st.current.target = lon; st.current.idleAt = performance.now(); st.current.dirty = true },
    resetView: () => { const s = st.current; s.target = NaN; s.rot = -40; s.idleAt = performance.now(); s.dirty = true },
  }), [])

  const disk = (w: number, h: number) => {
    const fracBase = props.radiusFrac ?? 0.34
    const frac = w > h * 1.8 ? Math.min(0.4, fracBase * 1.18) : fracBase
    const R = Math.floor(Math.min(w, h) * frac)
    const r = Math.min(R, Math.min(w, h) * 0.5 - 70)
    return { cx: w * 0.504, cy: h * 0.5, r }
  }
  const sync = (w: number, h: number) => {
    const d = disk(w, h)
    globe.current.setCamera({ cx: d.cx, cy: d.cy, R: d.r, lon: st.current.rot, tilt: st.current.tilt })
    return d
  }

  const paint = () => {
    const c = canvas.current
    if (!c) return
    const w = c.clientWidth, h = c.clientHeight
    if (!w || !h) return
    const dpr = window.devicePixelRatio || 1
    if (c.width !== Math.round(w * dpr) || c.height !== Math.round(h * dpr)) { c.width = Math.round(w * dpr); c.height = Math.round(h * dpr) }
    const g = c.getContext('2d')!
    g.setTransform(dpr, 0, 0, dpr, 0, 0)
    const d = sync(w, h)
    paintBackdrop(g, w, h, d.cx, d.cy, d.r)
    g.fillStyle = map('#4a4530'); g.beginPath(); g.arc(10, 14, 2.2, 0, Math.PI * 2); g.fill()
    g.font = font.mono(11); g.letterSpacing = '3.2px'; g.fillStyle = map('#565550')
    g.fillText(t('economy', 'GLOBAL ASSET NETWORK'), 18, 18); g.letterSpacing = '0px'
    globe.current.paintBody(g)
    globe.current.paintGraticule(g)
    globe.current.paintLand(g, dots)
    const P = propsRef.current
    const drawCountry = (ct: Country, fill: string | null, stroke: string | null, lw: number) => {
      for (const ring of ct.rings) {
        g.beginPath()
        let open = false, vis = 0
        for (const [lon, lat] of ring) {
          const [x, y, v] = globe.current.project(lat, lon)
          if (v) { vis++; if (!open) { g.moveTo(x, y); open = true } else g.lineTo(x, y) } else open = false
        }
        if (vis < 2) continue
        if (vis === ring.length && fill) { g.fillStyle = fill; g.fill() }
        if (stroke) { g.strokeStyle = stroke; g.lineWidth = lw; g.stroke() }
      }
    }
    const s = st.current
    for (const ct of list) {
      const a = P.tint[ct.iso] ?? 0
      if (a > 0 && !P.highlight.includes(ct.iso) && ct.iso !== s.hover) drawCountry(ct, map(alphaHex('#f5c518', a)), null, 0)
      if (P.highlight.includes(ct.iso)) drawCountry(ct, null, map(alphaHex('#ffdc5a', 210)), 1.2)
      else if (ct.iso === s.hover) drawCountry(ct, map(alphaHex('#f5c518', 40)), map(alphaHex('#f5c518', 200)), 1.1)
    }
    if (s.hover) {
      const name = (P.nameOf(s.hover) ?? list.find((x) => x.iso === s.hover)?.name ?? '').toUpperCase()
      if (name) {
        g.font = font.condensed(15, 700)
        const rw = g.measureText(name).width + 16
        const rx = s.mouse[0] + 16, ry = s.mouse[1] + 14
        g.fillStyle = map(alphaHex('#080502', 235)); g.strokeStyle = alpha(eco.amber(), 120); g.lineWidth = 1
        g.beginPath(); g.roundRect(rx + 0.5, ry + 0.5, rw, 22, 3); g.fill(); g.stroke()
        g.fillStyle = eco.txt(); g.textAlign = 'center'; g.textBaseline = 'middle'
        g.fillText(name, rx + rw / 2, ry + 12); g.textAlign = 'left'; g.textBaseline = 'alphabetic'
      }
    }
    s.dirty = false
  }

  useAnimationFrame((now) => {
    const s = st.current
    const dt = Math.min(0.2, (now - s.last) / 1000)
    s.last = now
    if (!s.dragging) {
      if (Number.isFinite(s.target)) {
        const diff = wrap180(s.target - s.rot)
        const step = Math.max(-150 * dt, Math.min(150 * dt, diff * Math.min(1, dt * 4)))
        if (Math.abs(diff) < 0.05) { s.rot = s.target; s.target = NaN; s.idleAt = now } else s.rot = wrap180(s.rot + step)
        s.dirty = true
      } else if (!(propsRef.current.highlight.length || s.hover || now - s.idleAt < 2500)) {
        s.rot = wrap180(s.rot + SPEED * dt)
        s.dirty = true
      }
    }
    if (s.dirty) paint()
  }, 10)

  // one observer for the canvas's life (it was made again at every render of the page, and a new observer reports the
  // size at once: one more full paint at each of the page's half-second blinks)
  const paintRef = useRef(paint)
  paintRef.current = paint
  useEffect(() => {
    const c = canvas.current
    if (!c) return
    const ro = new ResizeObserver(() => { st.current.dirty = true; paintRef.current() })
    ro.observe(c)
    return () => ro.disconnect()
  }, [])

  const pos = (e: React.MouseEvent) => { const r = canvas.current!.getBoundingClientRect(); return [e.clientX - r.left, e.clientY - r.top] as [number, number] }
  const isoAt = (x: number, y: number) => {
    const c = canvas.current!
    sync(c.clientWidth, c.clientHeight)
    const ll = globe.current.unproject(x, y)
    return ll ? countryAt(list, ll[0], ll[1]) : ''
  }
  return (
    <canvas ref={canvas} className="eco-globe"
      onMouseDown={(e) => {
        if (e.button !== 0) return
        const [x, y] = pos(e)
        const c = canvas.current!
        sync(c.clientWidth, c.clientHeight)
        if (globe.current.unproject(x, y)) { const s = st.current; s.dragging = true; s.dragFrom = x; s.dragRot = s.rot; s.target = NaN; (s as any).downAt = [x, y] }
      }}
      onMouseMove={(e) => {
        const [x, y] = pos(e)
        const s = st.current
        s.mouse = [x, y]
        if (s.dragging) {
          const c = canvas.current!
          const R = disk(c.clientWidth, c.clientHeight).r
          s.rot = wrap180(s.dragRot - ((x - s.dragFrom) / R) * 60); s.idleAt = performance.now(); s.dirty = true
          return
        }
        const iso = isoAt(x, y)
        if (iso !== s.hover) { s.hover = iso; props.onHover(iso); if (!iso) s.idleAt = performance.now() }
        canvas.current!.style.cursor = iso ? 'pointer' : 'default'
        if (iso || s.dirty) s.dirty = true
      }}
      onMouseUp={(e) => {
        const s = st.current
        const [x, y] = pos(e)
        const down = (s as any).downAt as [number, number] | undefined
        const wasDrag = s.dragging && down && Math.abs(x - down[0]) + Math.abs(y - down[1]) > 4
        s.dragging = false; s.idleAt = performance.now()
        if (wasDrag || e.button !== 0) return
        const iso = isoAt(x, y)
        if (iso) props.onClick(iso)
      }}
      onContextMenu={(e) => { e.preventDefault(); const [x, y] = pos(e); const iso = isoAt(x, y); if (iso) props.onContext(iso, e.clientX, e.clientY) }}
      onMouseLeave={() => { const s = st.current; s.dragging = false; if (s.hover) { s.hover = ''; props.onHover('') } s.idleAt = performance.now(); s.dirty = true }}
    />
  )
})

function alphaHex(hex: string, a: number): string {
  return hex + Math.max(0, Math.min(255, Math.round(a))).toString(16).padStart(2, '0')
}
