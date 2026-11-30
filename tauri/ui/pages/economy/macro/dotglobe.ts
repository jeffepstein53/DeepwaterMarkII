// The dot-matrix globe (the Qt app's ui::DotGlobe + economy::GlobeWidget) on a 2D canvas: navy sphere lit from the
// upper left, land as a dot grid (Natural Earth mask public/macro/land.pbm, 1.1° grid) turning gold on the lit side,
// grey graticule every 15°, perspective camera 3 radii away; Natural Earth country rings (public/macro/countries.json)
// for hover / click hit-tests, highlight outlines and tints.
import { isDark, isDefault, mix, roles, map, alpha } from '../../../core/theme'

export const DIST = 3.0
export const HORIZON = 1 / DIST
const REF_R = 269
type V3 = [number, number, number]

export function unit(lat: number, lon: number): V3 {
  const la = (lat * Math.PI) / 180, lo = (lon * Math.PI) / 180
  return [Math.cos(la) * Math.sin(lo), Math.sin(la), Math.cos(la) * Math.cos(lo)]
}

let dotsP: Promise<V3[]> | null = null
/** Land dots of the mask (PBM P4: 1 = black = land). */
export function landDots(): Promise<V3[]> {
  return (dotsP ??= fetch('/macro/land.pbm').then((r) => r.arrayBuffer()).then((buf) => {
    const b = new Uint8Array(buf)
    let pos = 0
    const token = () => {
      while (pos < b.length && (b[pos] === 0x20 || b[pos] === 0x0a || b[pos] === 0x0d || b[pos] === 0x09)) pos++
      if (b[pos] === 0x23) { while (pos < b.length && b[pos] !== 0x0a) pos++; return token() }
      let s = ''
      while (pos < b.length && b[pos] > 0x20) s += String.fromCharCode(b[pos++])
      return s
    }
    token()
    const w = Number(token()), h = Number(token())
    pos++
    const row = Math.ceil(w / 8)
    const black = (x: number, y: number) => (b[pos + y * row + (x >> 3)] >> (7 - (x & 7))) & 1
    const out: V3[] = []
    const step = 1.1
    for (let lat = -84; lat <= 84; lat += step) {
      const n = Math.max(1, Math.round((360 * Math.cos((lat * Math.PI) / 180)) / step))
      for (let k = 0; k < n; k++) {
        const lon = -180 + ((k + 0.5) * 360) / n
        const px = Math.max(0, Math.min(w - 1, Math.floor(((lon + 180) / 360) * w)))
        const py = Math.max(0, Math.min(h - 1, Math.floor(((90 - lat) / 180) * h)))
        if (black(px, py)) out.push(unit(lat, lon))
      }
    }
    return out
  }).catch(() => []))
}

export interface Country { iso: string; name: string; rings: [number, number][][]; box: [number, number, number, number] }
let countriesP: Promise<Country[]> | null = null
export function countries(): Promise<Country[]> {
  return (countriesP ??= fetch('/macro/countries.json').then((r) => r.json()).then((o: Record<string, { name: string; rings: number[][] }>) => {
    const out: Country[] = []
    for (const [iso, c] of Object.entries(o)) {
      const rings: [number, number][][] = []
      let box: [number, number, number, number] = [Infinity, Infinity, -Infinity, -Infinity]
      for (const a of c.rings) {
        const ring: [number, number][] = []
        for (let i = 0; i + 1 < a.length; i += 2) ring.push([a[i], a[i + 1]])
        if (ring.length < 3) continue
        for (const [x, y] of ring) box = [Math.min(box[0], x), Math.min(box[1], y), Math.max(box[2], x), Math.max(box[3], y)]
        rings.push(ring)
      }
      out.push({ iso, name: c.name, rings, box })
    }
    return out
  }).catch(() => []))
}
function inRing(ring: [number, number][], x: number, y: number): boolean {
  let inside = false
  for (let i = 0, j = ring.length - 1; i < ring.length; j = i++) {
    const [xi, yi] = ring[i], [xj, yj] = ring[j]
    if ((yi > y) !== (yj > y) && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi) inside = !inside
  }
  return inside
}
export function countryAt(list: Country[], lat: number, lon: number): string {
  for (const c of list) {
    if (lon < c.box[0] || lon > c.box[2] || lat < c.box[1] || lat > c.box[3]) continue
    for (const r of c.rings) if (inRing(r, lon, lat)) return c.iso
  }
  return ''
}

export interface Camera { cx: number; cy: number; R: number; lon: number; tilt: number }

export class DotGlobe {
  cam: Camera = { cx: 0, cy: 0, R: 100, lon: 0, tilt: 36 }
  private cc = 1; private sc = 0; private ct = 1; private st = 0; private k = 0
  setCamera(c: Camera) {
    this.cam = c
    const s = (c.lon * Math.PI) / 180, t = (c.tilt * Math.PI) / 180
    this.cc = Math.cos(s); this.sc = Math.sin(s); this.ct = Math.cos(t); this.st = Math.sin(t)
    this.k = c.R * Math.sqrt(DIST * DIST - 1)
  }
  view(v: V3): V3 {
    const x = v[0] * this.cc - v[2] * this.sc
    const z = v[2] * this.cc + v[0] * this.sc
    const y = v[1]
    return [x, y * this.ct - z * this.st, y * this.st + z * this.ct]
  }
  projectView(v: V3): [number, number] {
    const w = DIST - v[2]
    return [this.cam.cx + (this.k * v[0]) / w, this.cam.cy - (this.k * v[1]) / w]
  }
  project(lat: number, lon: number): [number, number, boolean] {
    const v = this.view(unit(lat, lon))
    const p = this.projectView(v)
    return [p[0], p[1], v[2] > HORIZON]
  }
  unproject(sx: number, sy: number): [number, number] | null {
    const k = this.cam.R * Math.sqrt(DIST * DIST - 1)
    const u = (sx - this.cam.cx) / k, v = -(sy - this.cam.cy) / k
    const D = DIST, a = u * u + v * v + 1
    const disc = D * D - a * (D * D - 1)
    if (disc < 0) return null
    const w = (D - Math.sqrt(disc)) / a
    const x2 = u * w, y2 = v * w, z2 = D - w
    const y = y2 * this.ct + z2 * this.st
    const z1 = -y2 * this.st + z2 * this.ct
    const x = x2 * this.cc + z1 * this.sc
    const z = -x2 * this.sc + z1 * this.cc
    return [(Math.asin(Math.max(-1, Math.min(1, y))) * 180) / Math.PI, (Math.atan2(x, z) * 180) / Math.PI]
  }
  /** The static sphere (body gradient and rim). */
  paintBody(g: CanvasRenderingContext2D) {
    const { cx, cy, R } = this.cam
    const rg = g.createRadialGradient(cx - R * 0.35, cy - R * 0.4, 0, cx - R * 0.35, cy - R * 0.4, R * 1.45)
    if (isDefault()) {
      rg.addColorStop(0, 'rgb(34,38,48)'); rg.addColorStop(0.45, 'rgb(20,23,31)'); rg.addColorStop(0.85, 'rgb(12,14,19)'); rg.addColorStop(1, 'rgb(8,9,12)')
    } else {
      const r = roles()
      rg.addColorStop(0, mix(r.oceanInner, '#ffffff', isDark() ? 0.06 : 0)); rg.addColorStop(0.5, r.oceanInner); rg.addColorStop(0.9, r.oceanOuter)
      rg.addColorStop(1, mix(r.oceanOuter, r.limbShade, 0.5))
    }
    g.beginPath(); g.arc(cx, cy, R, 0, Math.PI * 2); g.fillStyle = rg; g.fill()
    g.strokeStyle = isDefault() ? 'rgba(60,62,68,0.47)' : roles().landBorder; g.lineWidth = 1; g.stroke()
  }
  paintGraticule(g: CanvasRenderingContext2D) {
    g.save()
    g.strokeStyle = isDefault() ? 'rgb(58,62,72)' : roles().graticule
    g.lineWidth = 1
    g.beginPath()
    const trace = (at: (i: number) => V3, n: number) => {
      let open = false
      for (let i = 0; i <= n; i++) {
        const v = this.view(at(i))
        if (v[2] <= HORIZON) { open = false; continue }
        const [x, y] = this.projectView(v)
        if (!open) { g.moveTo(x, y); open = true } else g.lineTo(x, y)
      }
    }
    for (let lat = -75; lat <= 75; lat += 15) trace((i) => unit(lat, -180 + i * 6), 60)
    for (let lon = -180; lon < 180; lon += 15) trace((i) => unit(-90 + i * 5, lon), 36)
    g.stroke()
    g.restore()
  }
  paintLand(g: CanvasRenderingContext2D, dots: V3[]) {
    const L: V3 = (() => { const l: V3 = [-0.5, 0.3, 0.81]; const n = Math.hypot(...l); return [l[0] / n, l[1] / n, l[2] / n] })()
    const s = Math.max(0.45, this.cam.R / REF_R)
    const LEVELS = 10
    const buckets: number[][] = Array.from({ length: LEVELS }, () => [])
    for (const d of dots) {
      const v = this.view(d)
      if (v[2] <= HORIZON + 0.01) continue
      const lit = v[0] * L[0] + v[1] * L[1] + v[2] * L[2]
      const fr = Math.max(0, Math.min(1, (lit - 0.74) / 0.14))
      const limb = Math.min(1, (v[2] - HORIZON) * 3.4)
      let lvl = Math.floor(fr * (LEVELS / 2 - 1) + 0.5) * 2 + (limb > 0.6 ? 1 : 0)
      lvl = Math.max(0, Math.min(LEVELS - 1, lvl))
      const sz = (1.5 + 1.25 * limb) * s
      const [x, y] = this.projectView(v)
      buckets[lvl].push(x - sz / 2, y - sz / 2, sz)
    }
    const r = roles()
    const grey = isDefault() ? 'rgb(70,72,78)' : isDark() ? r.landBorder : mix(r.landBorder, r.textSection, 0.55)
    const gold = isDefault() ? 'rgb(214,190,92)' : r.accent
    const hot = isDefault() ? 'rgb(238,214,110)' : mix(r.accent, r.text, 0.2)
    for (let i = 0; i < LEVELS; i++) {
      const b = buckets[i]
      if (!b.length) continue
      const fr = Math.floor(i / 2) / (LEVELS / 2 - 1)
      g.fillStyle = alpha(mix(toHex(grey), toHex(fr > 0.85 ? hot : gold), fr), i % 2 ? 255 : 150)
      for (let k = 0; k < b.length; k += 3) g.fillRect(b[k], b[k + 1], b[k + 2], b[k + 2])
    }
  }
}
function toHex(c: string): string {
  const m = /rgb\((\d+),(\d+),(\d+)\)/.exec(c.replace(/\s/g, ''))
  return m ? '#' + [m[1], m[2], m[3]].map((x) => Number(x).toString(16).padStart(2, '0')).join('') : c
}

/** Background of the globe view and the amber halo around the disc. */
export function paintBackdrop(g: CanvasRenderingContext2D, w: number, h: number, cx: number, cy: number, R: number) {
  const bg = g.createRadialGradient(w * 0.25, h * 0.85, 0, w * 0.25, h * 0.85, w * 0.9)
  bg.addColorStop(0, map('#0f0a03')); bg.addColorStop(1, map('#040301'))
  g.fillStyle = bg; g.fillRect(0, 0, w, h)
  const HR = R + 90, k = R / HR
  const hg = g.createRadialGradient(cx, cy, 0, cx, cy, HR)
  if (isDefault()) {
    hg.addColorStop(0, 'rgba(120,84,6,1)'); hg.addColorStop(k * 0.985, 'rgba(120,84,6,1)'); hg.addColorStop(k, 'rgba(112,78,8,0.9)')
    hg.addColorStop(k + (1 - k) * 0.18, 'rgba(70,48,4,0.59)'); hg.addColorStop(k + (1 - k) * 0.5, 'rgba(38,26,2,0.24)'); hg.addColorStop(1, 'rgba(20,14,0,0)')
  } else {
    const hc = roles().halo, fct = isDark() ? 1 : 0.45
    hg.addColorStop(0, alpha(hc, 255 * fct)); hg.addColorStop(k * 0.985, alpha(hc, 255 * fct)); hg.addColorStop(k, alpha(hc, 200 * fct))
    hg.addColorStop(k + (1 - k) * 0.18, alpha(hc, 120 * fct)); hg.addColorStop(k + (1 - k) * 0.5, alpha(hc, 45 * fct)); hg.addColorStop(1, alpha(hc, 0))
  }
  g.fillStyle = hg; g.beginPath(); g.arc(cx, cy, HR, 0, Math.PI * 2); g.fill()
}
