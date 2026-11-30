// "GLOBAL MAP" (the Qt app's overview::GlobePanel): the dot-matrix globe of News › Bank Research (ui::DotGlobe, ported in
// economy/macro/dotglobe.ts), sized to this panel, inside the panel's amber haze and atmosphere, with the four FX-session
// centres marked in their session colours. One turn per 2 min, tied to the wall clock (no jump when the page returns).
import { t } from '../../../core/i18n'
import { map, mix, isDefault, roles, alpha as withA, themeRevision } from '../../../core/theme'
import { sessionColour, type Session } from '../../../api/global'
import { DotGlobe, HORIZON, unit } from '../../economy/macro/dotglobe'
import * as L from '../look'
import { rect } from '../look'

const M = map
const TILT = 18        // centre latitude: the north pole leans toward the viewer
const TURN_MS = 120000 // one revolution per 2 min (reference: ≈20 s in a 6x time-lapse)
type V3 = [number, number, number]

export function globeGeometry(w: number, h: number) {
  const R = Math.max(30, Math.min(Math.min(w - 60, h - 70) / 2, 190))
  return { R, cx: w / 2, cy: 30 + (h - 30) / 2 }
}
const centreLon = () => 20 - 360 * ((Date.now() % TURN_MS) / TURN_MS)

let bgCache: { key: string; cv: HTMLCanvasElement } | null = null
function background(w: number, h: number): HTMLCanvasElement {
  const dpr = window.devicePixelRatio || 1
  const key = `${w}|${h}|${dpr}|${themeRevision()}|${t('global', 'GLOBAL MAP')}`
  if (bgCache?.key === key) return bgCache.cv
  const cv = document.createElement('canvas')
  cv.width = Math.round(w * dpr); cv.height = Math.round(h * dpr)
  const p = cv.getContext('2d')!
  p.setTransform(dpr, 0, 0, dpr, 0, 0)
  const { R, cx, cy } = globeGeometry(w, h)
  const far = Math.hypot(Math.max(cx, w - cx), Math.max(cy, h - cy))
  const haze = p.createRadialGradient(cx, cy, 0, cx, cy, far)
  haze.addColorStop(0, M('#3a2405')); haze.addColorStop(R / far, M('#2a1a04'))
  haze.addColorStop(Math.min(0.99, (R + 60) / far), M('#140d03')); haze.addColorStop(1, M('#0a0802'))
  p.fillStyle = haze; p.fillRect(0, 0, w, h)
  p.strokeStyle = M('#433d2c'); p.lineWidth = 1; p.strokeRect(0.5, 0.5, w - 1, h - 1)
  L.brackets(p, rect(0, 0, w, h))
  L.panelTitle(p, rect(0, 0, w, h), t('global', 'GLOBAL MAP'))
  // atmosphere: a soft, wide warm haze outside the limb
  const ext = 30
  const atmC = (r: number, g: number, b: number, a: number) => (isDefault() ? `rgba(${r},${g},${b},${a / 255})` : withA(roles().halo, a))
  const atm = p.createRadialGradient(cx, cy, 0, cx, cy, R + ext)
  const k = R / (R + ext)
  atm.addColorStop(0, atmC(196, 138, 26, 0)); atm.addColorStop(k - 0.03, atmC(196, 138, 26, 70)); atm.addColorStop(k, atmC(200, 140, 28, 125))
  atm.addColorStop(k + (1 - k) * 0.25, atmC(196, 138, 26, 75)); atm.addColorStop(k + (1 - k) * 0.55, atmC(196, 138, 26, 30))
  atm.addColorStop(k + (1 - k) * 0.8, atmC(196, 138, 26, 9)); atm.addColorStop(1, atmC(196, 138, 26, 0))
  p.fillStyle = atm; p.beginPath(); p.arc(cx, cy, R + ext, 0, Math.PI * 2); p.fill()
  const gl = new DotGlobe()
  gl.setCamera({ cx, cy, R, lon: 0, tilt: TILT })
  gl.paintBody(p)
  bgCache = { key, cv }
  return cv
}

export function paintGlobe(g: CanvasRenderingContext2D, w: number, h: number, globe: DotGlobe, dots: V3[], list: Session[], open: boolean[]) {
  if (w < 40 || h < 60) return
  g.drawImage(background(w, h), 0, 0, w, h)
  const { R, cx, cy } = globeGeometry(w, h)
  globe.setCamera({ cx, cy, R, lon: centreLon(), tilt: TILT })
  globe.paintGraticule(g)
  globe.paintLand(g, dots)
  list.forEach((s, i) => {
    const v = globe.view(unit(s.lat, s.lon))
    const z = v[2] - HORIZON
    if (z < 0.06) return
    const [x, y] = globe.projectView(v)
    const a = Math.floor(255 * Math.max(0, Math.min((z - 0.06) / 0.2, 1)))
    const op = !!open[i]
    L.ring(g, x, y, op ? 5 : 4, withA(sessionColour(s, 'bright'), Math.floor(a * (op ? 1 : 0.8))), 1.4)
    L.disc(g, x, y, 1.8, withA(mix(sessionColour(s, 'bright'), M('#ffffff'), 0.15), a))
  })
}
