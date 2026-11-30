// Rotating dot-matrix globe of Bank Research (Qt GlobeView): land as a dot grid (Natural Earth mask, the macro page's
// public/macro/land.pbm, the same file as the Qt app's resources/banks/land.pbm), graticule, beacons at the banks' head
// offices, arcs between financial centres, radar sweep, orbit rings and a starfield. 15 fps while visible.
// DW_GLOBE_LON=<deg> freezes the rotation at that central longitude (screenshots).
import { t } from '../../../core/i18n'
import { isDefault, isDark, roles, mix, alpha } from '../../../core/theme'
import { landDots, unit, DIST, HORIZON } from '../../economy/macro/dotglobe'
import type { Bank } from '../../../api/banks'
import { Painted } from '../kit/painted'
import { M, rgba, mono, W, textIn, tw, measureCtx } from '../kit/qt'
import { look } from './look'

type V3 = [number, number, number]
const dotp = (a: V3, b: V3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
const len = (a: V3) => Math.hypot(a[0], a[1], a[2])
function slerp(a: V3, b: V3, t0: number): V3 {
  const d = Math.max(-1, Math.min(1, dotp(a, b))), th = Math.acos(d)
  if (th < 1e-4) return a
  const s = Math.sin(th), ka = Math.sin((1 - t0) * th) / s, kb = Math.sin(t0 * th) / s
  return [a[0] * ka + b[0] * kb, a[1] * ka + b[1] * kb, a[2] * ka + b[2] * kb]
}
const norm = (a: V3): V3 => { const l = len(a) || 1; return [a[0] / l, a[1] / l, a[2] / l] }
// mulberry32: a fixed starfield (the Qt app seeds its generator with 20261114)
function rng(seed: number) { let s = seed >>> 0; return () => { s = (s + 0x6d2b79f5) >>> 0; let x = Math.imul(s ^ (s >>> 15), 1 | s); x = (x + Math.imul(x ^ (x >>> 7), 61 | x)) ^ x; return ((x ^ (x >>> 14)) >>> 0) / 4294967296 } }

interface Beacon { bankId: string; label: string; p: V3 }
export class Globe extends Painted {
  dots: V3[] = []
  beacons: Beacon[] = []
  labelW: number[] = []
  arcs: [number, number][] = []
  spin = -48
  sweep = 221
  tilt = 36
  frozen = false
  paused = false
  hint = t('banks', 'SELECT A BEACON OR A BANK TO OPEN ITS FILE')
  selected = ''
  hover = -1
  hits: [{ x: number; y: number; w: number; h: number }, number][] = []
  banks: Bank[] = []
  private bg: HTMLCanvasElement | null = null
  private bgKey = ''
  private cs = 1; private ss = 0; private ct = 1; private st = 0; private pk = 0; private ox = 0; private oy = 0
  onBank: (id: string) => void = () => {}
  constructor(lon: number | null) {
    super()
    if (lon != null && Number.isFinite(lon)) { this.frozen = true; this.spin = lon }
    landDots().then((d) => { this.dots = d; this.update() })
  }
  setBanks(list: Bank[]) {
    this.banks = list
    const first = ['jpm', 'td', 'gs', 'bac', 'wfc', 'nwg', 'ing', 'lyg', 'ubs', 'san']
    const order = list.map((b, i) => ({ b, i })).sort((a, b) => {
      const ia = first.indexOf(a.b.id), ib = first.indexOf(b.b.id)
      return (ia < 0 ? 99 : ia) - (ib < 0 ? 99 : ib) || a.i - b.i
    }).map((x) => x.b)
    this.beacons = order.map((b) => ({ bankId: b.id, label: b.ticker, p: unit(b.lat, b.lon) as V3 }))
    const g = measureCtx()
    this.labelW = this.beacons.map((b) => tw(g, b.label, mono(10, W.Bold, 0.5)))
    const idx = (id: string) => this.beacons.findIndex((b) => b.bankId === id)
    this.arcs = []
    for (const [a, b] of [['jpm', 'hsbc'], ['wfc', 'mufg'], ['db', 'mufg'], ['ing', 'nmr'], ['bac', 'san']]) { const i = idx(a), j = idx(b); if (i >= 0 && j >= 0) this.arcs.push([i, j]) }
    this.update()
  }
  tick(dtMs: number) {
    if (this.frozen || this.paused) return
    const dt = Math.min(0.25, dtMs / 1000)
    this.spin -= 14 * dt; if (this.spin < -180) this.spin += 360
    this.sweep -= 23 * dt; if (this.sweep < 0) this.sweep += 360
    this.repaintNow()
  }
  centre() { return { x: this.w / 2, y: this.h / 2 - 5 } }
  radius() { return Math.min(330, 0.3 * Math.min(this.w, this.h)) }
  private setup() {
    const c = (this.spin * Math.PI) / 180, tt = (this.tilt * Math.PI) / 180
    this.cs = Math.cos(c); this.ss = Math.sin(c); this.ct = Math.cos(tt); this.st = Math.sin(tt)
    const ce = this.centre(); this.ox = ce.x; this.oy = ce.y
    this.pk = this.radius() * Math.sqrt(DIST * DIST - 1)
  }
  private view(v: V3): V3 {
    const x = v[0] * this.cs - v[2] * this.ss, z = v[2] * this.cs + v[0] * this.ss, y = v[1]
    return [x, y * this.ct - z * this.st, y * this.st + z * this.ct]
  }
  private project(v: V3): [number, number] { const w = DIST - v[2]; return [this.ox + (this.pk * v[0]) / w, this.oy - (this.pk * v[1]) / w] }
  private buildBackground(Wd: number, H: number) {
    const dpr = window.devicePixelRatio || 1
    const c = document.createElement('canvas')
    c.width = Math.round(Wd * dpr); c.height = Math.round(H * dpr)
    const g = c.getContext('2d')!
    g.scale(dpr, dpr)
    g.fillStyle = look.page(); g.fillRect(0, 0, Wd, H)
    const ce = this.centre(), R = this.radius()
    const hf = mono(11, W.Normal, 2.7)
    let hint = this.hint
    while (hint && tw(g, hint, hf) > Wd - 20) hint = hint.slice(0, -2) + '…'
    const hw = tw(g, hint, hf)
    const box = { x: Wd / 2 - hw / 2 - 14, y: H - 40, w: hw + 28, h: 34 }
    const inBox = (x: number, y: number) => x >= box.x && x < box.x + box.w && y >= box.y && y < box.y + box.h
    const r = rng(20261114)
    const stars = Math.floor((Wd * H) / 7000)
    for (let i = 0; i < stars; i++) {
      const sx = r() * Wd, sy = r() * H
      const sz = 1.6 + r() * 1.4, a = 120 + Math.floor(r() * 110)
      if (Math.hypot(sx - ce.x, sy - ce.y) < R * 1.05 || inBox(sx, sy)) continue
      g.fillStyle = rgba(43, 41, 39, a); g.fillRect(sx, sy, sz, sz)
    }
    const r2 = R * 1.59, nd = Math.floor((2 * Math.PI * r2) / 15)
    g.fillStyle = rgba(39, 38, 35)
    for (let i = 0; i < nd; i++) {
      const a = (2 * Math.PI * i) / nd, dx = ce.x + Math.cos(a) * r2, dy = ce.y + Math.sin(a) * r2
      if (inBox(dx, dy)) continue
      g.beginPath(); g.arc(dx, dy, 1.3, 0, 7); g.fill()
    }
    // orbit ring: thin gold circle fading round the circumference (conic gradient from 30°, Qt's counter-clockwise)
    const r1 = R * 1.48
    const stops: [number, string][] = [[0, rgba(141, 132, 82, 230)], [0.25, rgba(109, 106, 81, 120)], [0.5, rgba(109, 106, 81, 40)], [0.7, rgba(109, 106, 81, 15)], [0.9, rgba(109, 106, 81, 120)], [1, rgba(141, 132, 82, 230)]]
    const col = (f: number) => { for (let k = 1; k < stops.length; k++) if (f <= stops[k][0]) return mix(stops[k - 1][1], stops[k][1], (f - stops[k - 1][0]) / (stops[k][0] - stops[k - 1][0])); return stops[0][1] }
    g.lineWidth = 1.2
    for (let i = 0; i < 180; i++) {
      const f = i / 180, a0 = -((30 + f * 360) * Math.PI) / 180, a1 = -((30 + (f + 1 / 180) * 360) * Math.PI) / 180
      g.strokeStyle = col(f); g.beginPath(); g.arc(ce.x, ce.y, r1, a1, a0); g.stroke()
    }
    if (!isDefault()) {
      const hg = g.createRadialGradient(ce.x, ce.y, 0, ce.x, ce.y, R * 1.25)
      const h = roles().halo
      hg.addColorStop(0, h); hg.addColorStop(0.78, h); hg.addColorStop(1, alpha(h, 0))
      g.fillStyle = hg; g.beginPath(); g.arc(ce.x, ce.y, R * 1.25, 0, 7); g.fill()
    }
    textIn(g, hint, 0, H - 34, Wd, 22, hf, M('#52514f'), 'center')
    this.bg = c
  }
  private body(g: CanvasRenderingContext2D) {
    const ce = this.centre(), R = this.radius()
    const lx = ce.x - R * 0.35, ly = ce.y - R * 0.4
    const rg = g.createRadialGradient(lx, ly, 0, lx, ly, R * 1.45)
    if (isDefault()) { rg.addColorStop(0, 'rgb(34,38,48)'); rg.addColorStop(0.45, 'rgb(20,23,31)'); rg.addColorStop(0.85, 'rgb(12,14,19)'); rg.addColorStop(1, 'rgb(8,9,12)') }
    else {
      const r = roles()
      rg.addColorStop(0, mix(r.oceanInner, '#ffffff', isDark() ? 0.06 : 0)); rg.addColorStop(0.5, r.oceanInner); rg.addColorStop(0.9, r.oceanOuter); rg.addColorStop(1, r.oceanOuter)
    }
    g.fillStyle = rg; g.beginPath(); g.arc(ce.x, ce.y, R, 0, 7); g.fill()
    g.strokeStyle = isDefault() ? 'rgba(60,62,68,0.47)' : roles().landBorder; g.lineWidth = 1
    g.beginPath(); g.arc(ce.x, ce.y, R, 0, 7); g.stroke()
  }
  paint(g: CanvasRenderingContext2D, Wd: number, H: number) {
    const key = `${Wd}x${H}@${window.devicePixelRatio}|${roles().background}|${this.hint}`
    if (!this.bg || key !== this.bgKey) { this.buildBackground(Wd, H); this.bgKey = key }
    g.drawImage(this.bg!, 0, 0, Wd, H)
    this.setup()
    const ce = this.centre(), R = this.radius()
    // radar sweep: 16 flat slices fading from the trailing edge (at m_sweep, brightest) to the leading one
    const rr = R * 1.48
    for (let i = 0; i < 16; i++) {
      const tt = (i + 0.5) / 16
      const a = Math.round(70 * Math.pow(1 - tt, 1.25))
      if (a <= 0) continue
      const s0 = this.sweep - (i + 1) * 3.75, s1 = s0 + 3.75
      g.fillStyle = rgba(150, 122, 24, a)
      g.beginPath(); g.moveTo(ce.x, ce.y); g.arc(ce.x, ce.y, rr, (-s1 * Math.PI) / 180, (-s0 * Math.PI) / 180); g.closePath(); g.fill()
    }
    this.body(g)
    // graticule
    g.strokeStyle = isDefault() ? 'rgb(58,62,72)' : roles().graticule; g.lineWidth = 1
    const trace = (at: (i: number) => V3, n: number) => {
      let open = false
      g.beginPath()
      for (let i = 0; i <= n; i++) {
        const v = this.view(at(i))
        if (v[2] <= HORIZON) { open = false; continue }
        const [px, py] = this.project(v)
        if (!open) { g.moveTo(px, py); open = true } else g.lineTo(px, py)
      }
      g.stroke()
    }
    for (let lat = -75; lat <= 75; lat += 15) trace((i) => unit(lat, -180 + i * 6) as V3, 60)
    for (let lon = -180; lon < 180; lon += 15) trace((i) => unit(-90 + i * 5, lon) as V3, 36)
    // land dots by colour level
    const L = norm([-0.5, 0.3, 0.81])
    const grey = isDefault() ? 'rgb(70,72,78)' : roles().landBorder
    const gold = isDefault() ? 'rgb(214,190,92)' : roles().accent
    const hot = isDefault() ? 'rgb(238,214,110)' : mix(roles().accent, roles().text, 0.2)
    const buckets: number[][] = Array.from({ length: 10 }, () => [])
    for (const d of this.dots) {
      const v = this.view(d)
      if (v[2] <= HORIZON + 0.01) continue
      const lit = dotp(v, L)
      const f = Math.max(0, Math.min(1, (lit - 0.74) / 0.14))
      const limb = Math.min(1, (v[2] - HORIZON) * 3.4)
      const lvl = Math.max(0, Math.min(9, Math.round(f * 4) * 2 + (limb > 0.6 ? 1 : 0)))
      const sz = 1.5 + 1.25 * limb
      const [px, py] = this.project(v)
      buckets[lvl].push(px - sz / 2, py - sz / 2, sz)
    }
    buckets.forEach((b, i) => {
      if (!b.length) return
      const f = Math.floor(i / 2) / 4
      g.fillStyle = alpha(mix(grey, f > 0.85 ? hot : gold, f), i % 2 ? 255 : 150)
      for (let k = 0; k < b.length; k += 3) g.fillRect(b[k], b[k + 1], b[k + 2], b[k + 2])
    })
    // arcs (raised great circles)
    g.strokeStyle = rgba(120, 112, 66); g.lineWidth = 1
    for (const [i, j] of this.arcs) {
      const A = this.beacons[i].p, B = this.beacons[j].p
      const ang = Math.acos(Math.max(-1, Math.min(1, dotp(A, B))))
      const h = 0.03 + 0.035 * ang
      let open = false
      g.beginPath()
      for (let k = 0; k <= 40; k++) {
        const tt = k / 40
        const n = norm(slerp(A, B, tt)), m = 1 + h * Math.sin(Math.PI * tt)
        const v = this.view([n[0] * m, n[1] * m, n[2] * m])
        const s = this.project(v)
        if (!(v[2] > HORIZON * len(v) || Math.hypot(s[0] - ce.x, s[1] - ce.y) > R * 1.01)) { open = false; continue }
        if (!open) { g.moveTo(s[0], s[1]); open = true } else g.lineTo(s[0], s[1])
      }
      g.stroke()
    }
    // beacons: bar + ticker chip; labels overlapping a bigger bank's label are skipped
    this.hits = []
    const f = mono(10, W.Bold, 0.5)
    const placed: { x: number; y: number; w: number; h: number }[] = []
    this.beacons.forEach((b, i) => {
      const v = this.view(b.p)
      if (v[2] < HORIZON + 0.06) return
      const [sx, sy] = this.project(v)
      const hotB = i === this.hover || b.bankId === this.selected
      g.fillStyle = rgba(238, 227, 148, hotB ? 255 : 230); g.fillRect(sx - 1, sy - 16, 2, 16)
      const chip = { x: sx + 3, y: sy - 16, w: (this.labelW[i] ?? 0) + 8, h: 15 }
      const clash = placed.some((r) => r.x < chip.x + chip.w + 1 && chip.x - 1 < r.x + r.w && r.y < chip.y + chip.h + 1 && chip.y - 1 < r.y + r.h)
      if (clash && !hotB) return
      placed.push(chip)
      const x0 = Math.min(chip.x, sx - 4), y0 = Math.min(chip.y, sy - 18)
      this.hits.push([{ x: x0, y: y0, w: Math.max(chip.x + chip.w, sx + 4) - x0, h: Math.max(chip.y + chip.h, sy + 2) - y0 }, i])
      g.fillStyle = hotB ? rgba(72, 62, 1, 240) : rgba(10, 9, 4, 215); g.fillRect(chip.x, chip.y, chip.w, chip.h)
      textIn(g, b.label, chip.x + 4, chip.y, chip.w, chip.h, f, hotB ? rgba(255, 242, 184) : rgba(209, 197, 135))
    })
  }
  mouseMove(x: number, y: number) {
    let h = -1
    for (const [r, i] of this.hits) if (x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h) { h = i; break }
    if (h !== this.hover) {
      this.hover = h
      this.setCursor(h >= 0 ? 'pointer' : 'default')
      if (h >= 0) { const b = this.banks.find((x0) => x0.id === this.beacons[h].bankId); if (b) this.showTip(`${b.legalName} · ${b.cityText}`) } else this.hideTip()
      this.update()
    }
  }
  mousePress(x: number, y: number) { for (const [r, i] of this.hits) if (x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h) { this.onBank(this.beacons[i].bankId); return } }
  leave() { if (this.hover >= 0) { this.hover = -1; this.update() } }
}
