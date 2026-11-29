// RISK SENTIMENT panel of the Overview (the Qt app's overview::RiskPanel): 0–100 gauge with zone-coloured segments,
// 1W / 1M change chips, one-year history coloured by zone.
import { t, locale } from '../../../core/i18n'
import { map, mix, alpha as withA, zoneBand } from '../../../core/theme'
import { whole, dash } from '../../../core/format'
import * as L from '../look'
import { mono, sans, text, textCenter, textRight, width, rect, disc, line, poly, type R } from '../look'

const M = map
export interface RiskReading { value: number | null; weekAgo: number | null; monthAgo: number | null; history: [string, number][]; method: string; status: string }

const zoneColor = (v: number) => (v < 40 ? M('#f2706e') : v <= 60 ? M('#f7d950') : M('#35cde4'))
const zoneWord = (v: number) => (v < 40 ? t('global', 'RISK-OFF') : v <= 60 ? t('global', 'NEUTRAL') : t('global', 'RISK-ON'))
const ok = (v: number | null | undefined): v is number => v != null && Number.isFinite(v)
const roundInt = (v: number) => Math.round(v)
const dayNum = (iso: string) => Math.floor(Date.UTC(+iso.slice(0, 4), +iso.slice(5, 7) - 1, +iso.slice(8, 10)) / 86400000)

export function riskInfoRect(g: CanvasRenderingContext2D): R {
  const w = L.width(g, t('global', 'RISK SENTIMENT'), L.titleFont())
  return rect(11 + w, 9, 14, 16)
}

export function paintRisk(g: CanvasRenderingContext2D, W: number, H: number, r: RiskReading) {
  L.panel(g, rect(0, 0, W, H), '#0d0802')
  L.panelTitle(g, rect(0, 0, W, H), t('global', 'RISK SENTIMENT'))
  g.fillStyle = M('#181714'); g.fillRect(1, 33, W - 2, 1)
  const have = ok(r.value)
  const stacked = W < 520
  const gs = stacked ? 1 : Math.max(0.6, Math.min((H - 33) / 212, 1))
  const hx = stacked ? 11 : 297 * gs
  const hy = stacked ? 218 : 0
  const ly = stacked ? 22 : 0
  g.save()
  if (stacked) g.translate(W / 2 - 145, 0)
  g.translate(0, 33); g.scale(gs, gs); g.translate(0, -33)
  const hub = { x: 144, y: 132 }
  const at = (rr: number, v: number): [number, number] => {
    const a = ((-120 + v * 2.4) * Math.PI) / 180
    return [hub.x + rr * Math.sin(a), hub.y - rr * Math.cos(a)]
  }
  g.beginPath(); g.arc(hub.x, hub.y, 86, (150 * Math.PI) / 180, (390 * Math.PI) / 180); g.strokeStyle = M('#3c382f'); g.lineWidth = 1; g.stroke()
  const nf = mono(6)
  for (let v = 0; v <= 100; v += 2) {
    if (v % 10) { const [a, b] = [at(85, v), at(87.5, v)]; line(g, a[0], a[1], b[0], b[1], M('#3e3a2a'), 1); continue }
    const [a, b] = [at(83, v), at(89, v)]
    line(g, a[0], a[1], b[0], b[1], M('#c8a93a'), 1.2)
    const l = at(96, v)
    textCenter(g, l[0], l[1] + 2, String(v), nf, M('#6e6a5f'))
  }
  for (let i = 0; i < 50; i++) {
    const v = i * 2 + 1
    const lit = have && v <= r.value!
    let c: string
    if (lit) c = r.value! < 40 ? M('#e87f78') : zoneColor(r.value!)
    else c = v < 40 ? M('#3a1d1a') : v <= 60 ? M('#433e27') : mix(M('#253127'), M('#1c3a3c'), (v - 60) / 40)
    const [a, b] = [at(56, v), at(78, v)]
    if (lit) line(g, a[0], a[1], b[0], b[1], withA(c, 50), 5, 'butt')
    line(g, a[0], a[1], b[0], b[1], c, 2.4, 'butt')
  }
  const arcWord = (w: string, v: number, c: string) => {
    g.save()
    const p = at(50, v)
    g.translate(p[0], p[1]); g.rotate(((-120 + v * 2.4) * Math.PI) / 180)
    textCenter(g, 0, 2, w, mono(5, 400, 1), c)
    g.restore()
  }
  arcWord(t('global', 'RISK-OFF'), 18, M('#5a3431'))
  arcWord(t('global', 'NEUTRAL'), 50, M('#5c5740'))
  arcWord(t('global', 'RISK-ON'), 82, M('#2f4a4a'))
  for (const v of [40, 60]) {
    const [a, b] = [at(53, v), at(49, v)]
    line(g, a[0], a[1], b[0], b[1], M('#6e6a5f'), 1)
    const l = at(44, v)
    textCenter(g, l[0], l[1] + 2, String(v), mono(5), M('#6e6a5f'))
  }
  if (have) {
    const v = r.value!
    const zc = zoneColor(v)
    const nc = mix(zc, M('#ffffff'), 0.45)
    const tip = at(62, v)
    L.glowLine(g, hub.x, hub.y, tip[0], tip[1], nc, 2, 5, 70)
    line(g, hub.x, hub.y, tip[0], tip[1], nc, 2)
    disc(g, hub.x, hub.y, 4.5, M('#050302')); L.ring(g, hub.x, hub.y, 4.5, mix(zc, M('#ffffff'), 0.2), 2)
    const vf = mono(22, 700)
    const vs = whole(v)
    const vc = mix(zc, M('#ffffff'), 0.25)
    const halo = g.createRadialGradient(hub.x + 1, hub.y + 17, 0, hub.x + 1, hub.y + 17, 26)
    halo.addColorStop(0, withA(zc, 70)); halo.addColorStop(1, withA(zc, 0))
    g.fillStyle = halo; g.beginPath(); g.arc(hub.x + 1, hub.y + 17, 26, 0, Math.PI * 2); g.fill()
    text(g, hub.x + 1 - width(g, vs, vf) / 2, hub.y + 25, vs, vf, vc)
    textCenter(g, hub.x + 1, hub.y + 37, zoneWord(v), mono(7, 700, 1.5), mix(zc, M('#806060'), 0.4))
  } else {
    disc(g, hub.x, hub.y, 4.5, M('#050302')); L.ring(g, hub.x, hub.y, 4.5, M('#3c382f'), 2)
    textCenter(g, hub.x + 1, hub.y + 25, dash(), mono(22, 700), M('#4c4a44'))
    textCenter(g, hub.x + 1, hub.y + 37, r.status ? r.status.toUpperCase() : t('global', 'NO DATA'), mono(7, 400, 1.5), M('#5e5b50'))
  }
  // change chips
  const chip = (cr: R, tag: string, then: number | null) => {
    L.boxRound(g, cr.x, cr.y, cr.w, cr.h, 2, M('#0a0806'), M('#262219'))
    const f = mono(12), fw = mono(12, 400, 1.5)
    let x = cr.x + 13
    const b = cr.y + cr.h / 2 + 4.5
    x += text(g, x, b, tag, f, M('#908d86')) + 10
    if (!have || !ok(then)) { text(g, x, b, dash(), f, M('#676257')); return }
    const d = r.value! - then
    const down = roundInt(d) < 0
    const tc = down ? M('#ff908f') : M('#5fd3c8')
    const cx = x + 5, cy = cr.y + cr.h / 2
    if (down) poly(g, [[cx - 5, cy - 4], [cx + 5, cy - 4], [cx, cy + 5]], tc)
    else poly(g, [[cx - 5, cy + 4], [cx + 5, cy + 4], [cx, cy - 5]], tc)
    x += 18
    x += text(g, x, b, String(Math.abs(roundInt(d))), f, down ? M('#c68285') : M('#6fb7b0')) + 9
    text(g, x, b, t('global', '(WAS %1)', roundInt(then)), fw, M('#676257'))
  }
  chip(rect(72, 189, 146, 21), t('global', '1W'), r.weekAgo)
  chip(rect(68, 218, 153, 21), t('global', '1M'), r.monthAgo)
  g.restore()

  // ---- history · 1 year
  const pl = rect(hx + 7, 75 + hy + ly, W - 57 - hx - 7, H - 75 - hy - ly - 32)
  const lf = mono(10, 400, 2.5)
  if (stacked) { g.fillStyle = M('#181714'); g.fillRect(11, 33 + hy - 4, W - 22, 1) }
  const hist = t('global', 'HISTORY · 1 YEAR')
  const labelRight = stacked ? 0 : hx + width(g, hist, lf)
  text(g, hx, 44 + hy, hist, lf, M('#605c55'))
  {
    const legend = [{ t: t('global', 'RISK-OFF < 40'), c: M('#d48a8f') }, { t: t('global', 'NEUTRAL 40-60'), c: M('#fbde84') }, { t: t('global', 'RISK-ON > 60'), c: M('#76cad1') }]
    let ls = 2
    const total = (s: number) => legend.reduce((a, l) => a + 11 + width(g, l.t, mono(10, 400, s)) + 12, 0) - 12
    while (ls > 0.4 && W - 15 - total(ls) < labelRight + 12) ls -= 0.4
    if (W - 15 - total(ls) < labelRight + 12) { legend[0].t = t('global', 'RISK-OFF'); legend[1].t = t('global', 'NEUTRAL'); legend[2].t = t('global', 'RISK-ON') }
    let x = W - 15 - total(ls)
    for (const l of legend) {
      g.fillStyle = l.c; g.fillRect(x, 44.5 + hy + ly, 7, 7)
      x += 11
      x += text(g, x, 51.5 + hy + ly, l.t, mono(10, 400, ls), l.c) + 12
    }
  }
  for (let z = 0; z < 5; z++) {
    const y0 = pl.y + pl.h - ((z + 1) * 20 / 100) * pl.h
    g.fillStyle = zoneBand(z); g.fillRect(pl.x, y0, pl.w, pl.h / 5)
  }
  for (const v of [40, 60]) { const y = Math.round(pl.y + pl.h - (v / 100) * pl.h); g.fillStyle = M('#2a2618'); g.fillRect(pl.x, y, pl.w, 1) }
  {
    const y = Math.round(pl.y + pl.h - 0.5 * pl.h) + 0.5
    g.beginPath(); g.moveTo(pl.x, y); g.lineTo(pl.x + pl.w, y); g.strokeStyle = M('#2a2618'); g.lineWidth = 1; g.setLineDash([1, 3]); g.stroke(); g.setLineDash([])
  }
  const yf = sans(11)
  for (let v = 0; v <= 100; v += 20) textRight(g, W - 27, pl.y + pl.h - (v / 100) * pl.h + 4, String(v), yf, M('#8a8780'))
  // months: the last 12 month starts, at their date position
  const today = new Date()
  const todayIso = `${today.getFullYear()}-${String(today.getMonth() + 1).padStart(2, '0')}-${String(today.getDate()).padStart(2, '0')}`
  const end = r.history.length ? r.history[r.history.length - 1][0] : todayIso
  const start = r.history.length ? r.history[0][0] : `${+end.slice(0, 4) - 1}${end.slice(4)}`
  const s0 = dayNum(start)
  const span = Math.max(1, dayNum(end) - s0)
  const mfmt = new Intl.DateTimeFormat(locale(), { month: 'short', timeZone: 'UTC' })
  const monthName = (y: number, m: number) => mfmt.format(new Date(Date.UTC(y, m, 1))).replace(/\./g, '').toUpperCase()
  let widest = 0
  for (let k = 0; k < 12; k++) widest = Math.max(widest, width(g, monthName(2026, k), yf))
  const every = pl.w / 12 < widest + 4 ? 2 : 1
  let mi = 0
  for (let y = +start.slice(0, 4), m = +start.slice(5, 7) - 1; ; m++) {
    if (m > 11) { m = 0; y++ }
    const d = Math.floor(Date.UTC(y, m, 1) / 86400000)
    if (d > dayNum(end)) break
    if (d < s0) continue
    if (mi++ % every) continue
    const x = pl.x + ((d - s0) / span) * pl.w
    textCenter(g, x + 10, pl.y + pl.h + 19, monthName(y, m), yf, M('#938f83'))
  }
  if (r.history.length > 1) {
    const pt = (i: number): [number, number] => [pl.x + ((dayNum(r.history[i][0]) - s0) / span) * pl.w, pl.y + pl.h - (Math.max(0, Math.min(100, r.history[i][1])) / 100) * pl.h]
    for (let pass = 0; pass < 2; pass++)
      for (let i = 1; i < r.history.length; i++) {
        const c = zoneColor((r.history[i - 1][1] + r.history[i][1]) / 2)
        const a = pt(i - 1), b = pt(i)
        line(g, a[0], a[1], b[0], b[1], pass === 0 ? withA(c, 70) : c, pass === 0 ? 5 : 1.7, 'round')
      }
  } else {
    textCenter(g, pl.x + pl.w / 2, pl.y + pl.h / 2 + 4, r.status ? r.status.toUpperCase() : t('global', 'NO HISTORY'), mono(10, 400, 2.5), M('#6b675d'))
  }
}
