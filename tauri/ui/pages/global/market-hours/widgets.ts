// Painters of Global › Market Hours (port of the Qt app's src/pages/global/market-hours/MarketHoursWidgets.cpp):
// the clock panel (24 h session dial with a radar sweep, analogue hands, digital time), the 24-hour timeline and the
// session cards. Everything is computed locally from the sessions' spans and the user's clock.
import { t } from '../../../core/i18n'
import { map, mix, alpha as withA, isDark, themeRevision } from '../../../core/theme'
import { flagImage } from '../../../kit'
import { sessionColour, countdown, type Session, type SessionsState, type SessionDay } from '../../../api/global'
import * as L from '../look'
import { mono, sans, display, text, textCenter, textRight, width, panel, cursorBlock, cursorOn, glowLine, line, disc, ring, fillRound, setFont, pad2, type R } from '../look'
import { dayMinutes, fmtAt, hm, offsetLabel, zoned } from '../time'

const M = map
const polar = (cx: number, cy: number, r: number, deg: number): [number, number] => {
  const a = (deg * Math.PI) / 180
  return [cx + r * Math.sin(a), cy - r * Math.cos(a)]
}
const ms = (iso: string | null | undefined) => (iso ? Date.parse(iso) : NaN)

/** Which sessions draw bright on the dial: the open ones, or the next to open when all are closed. */
export function brightSessions(st: SessionsState | null, now: number): boolean[] {
  const b = [false, false, false, false]
  if (!st) return b
  let next = -1, best = Infinity, any = false
  st.sessions.forEach((s, i) => {
    if (s.current && now >= ms(s.current.open) && now < ms(s.current.close)) { b[i] = true; any = true; return }
    if (s.next && ms(s.next.open) > now && ms(s.next.open) < best) { best = ms(s.next.open); next = i }
  })
  if (!any && next >= 0) b[next] = true
  return b
}

// ------------------------------------------------------------------------------------------------ layer cache
interface Layer { key: string; cv: HTMLCanvasElement }
function layer(cache: { l?: Layer }, key: string, w: number, h: number, paint: (g: CanvasRenderingContext2D) => void): HTMLCanvasElement {
  const dpr = window.devicePixelRatio || 1
  const k = `${key}|${w}|${h}|${dpr}|${themeRevision()}`
  if (cache.l?.key === k) return cache.l.cv
  const cv = cache.l?.cv ?? document.createElement('canvas')
  cv.width = Math.max(1, Math.round(w * dpr)); cv.height = Math.max(1, Math.round(h * dpr))
  const g = cv.getContext('2d')!
  g.setTransform(dpr, 0, 0, dpr, 0, 0)
  g.clearRect(0, 0, w, h)
  paint(g)
  cache.l = { key: k, cv }
  return cv
}

// ================================================================================================ clock panel
export function clockGeometry(w: number, h: number): { cx: number; cy: number; s: number } {
  const avail = h - 26 - 110
  const s = Math.max(0.35, Math.min(Math.min(avail / 430, (w - 20) / 430), 1.35))
  return { cx: w / 2 + 0.5, cy: 26 + avail / 2, s }
}
const ARC_R = [183, 175, 165, 155]

function glowText(g: CanvasRenderingContext2D, x: number, base: number, s: string, f: L.Font, c: string, glowAlpha: number) {
  if (!isDark()) glowAlpha = Math.floor((glowAlpha * 3) / 10)
  setFont(g, f)
  g.textAlign = 'left'; g.textBaseline = 'alphabetic'; g.lineJoin = 'round'
  for (let i = 3; i >= 1; i--) {
    g.strokeStyle = L.withAlpha(c, Math.floor(glowAlpha / (i + 2)))
    g.lineWidth = 3 + i * 4
    g.strokeText(s, x, base)
  }
  g.fillStyle = c
  g.fillText(s, x, base)
}

export interface ClockCaches { under: { l?: Layer }; over: { l?: Layer }; top: { l?: Layer } }
export const newClockCaches = (): ClockCaches => ({ under: {}, over: {}, top: {} })

export function paintClock(g: CanvasRenderingContext2D, w: number, h: number, c: ClockCaches, now: number, zone: string, list: Session[], st: SessionsState | null, sweepMs: number) {
  const { cx, cy, s } = clockGeometry(w, h)
  const title = t('global', 'YOUR CLOCK · %1', zone.toUpperCase())
  const tf = mono(10, 400, 2.4)
  // ---- under: panel, title, face glow
  const under = layer(c.under, `u|${title}`, w, h, (p) => {
    panel(p, L.rect(0, 0, w, h), '#070503', '#413c2f')
    text(p, 14, 25, title, tf, M('#656460'))
    const gr = p.createRadialGradient(cx, cy, 0, cx, cy, 150 * s)
    const stops: [number, string][] = [[0, '#6a5a08'], [0.3, '#675707'], [0.5, '#5a4c06'], [0.55, '#504405'], [0.75, '#282306'], [0.96, '#0c0901'], [1, 'rgba(12,9,1,0)']]
    for (const [k, col] of stops) gr.addColorStop(k, M(col))
    p.fillStyle = gr
    p.beginPath(); p.arc(cx, cy, 150 * s, 0, Math.PI * 2); p.fill()
  })
  g.drawImage(under, 0, 0, w, h)

  // ---- radar sweep: 35° wedge, brightest at the leading edge, one turn per 7 s
  {
    const lead = ((sweepMs / 7000) * 360) % 360
    const r = 190 * s
    const th = ((lead - 90) * Math.PI) / 180
    const cg = (g as any).createConicGradient ? g.createConicGradient(th, cx, cy) : null
    if (cg) {
      cg.addColorStop(0, M('rgba(252,215,0,0)'))
      cg.addColorStop(1 - 35 / 360, M('rgba(252,215,0,0)'))
      cg.addColorStop(1 - 0.03, M(`rgba(252,215,0,${20 / 255})`))
      cg.addColorStop(1, M(`rgba(252,215,0,${34 / 255})`))
      g.fillStyle = cg
    } else g.fillStyle = M(`rgba(252,215,0,${12 / 255})`)
    g.beginPath(); g.moveTo(cx, cy); g.arc(cx, cy, r, th, th - (35 * Math.PI) / 180, true); g.closePath(); g.fill()
  }

  // ---- over (per minute / session change) + hands and digital time (per second)
  const local = zoned(now, zone)
  const bright = brightSessions(st, now)
  const minuteKey = `${Math.floor(now / 60000)}|${bright.join(',')}|${st ? st.sessions.map((x) => `${x.current?.open}${x.next?.open}`).join() : ''}|${list.length}`
  const over = layer(c.over, `o|${minuteKey}`, w, h, (p) => {
    // star dust (deterministic jitter)
    let seed = 1234567
    const rnd = () => { seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0; return (seed >>> 8) / 16777216 }
    for (let i = 0; i < 64; i++) {
      const ang = (i * 360) / 64 + (rnd() - 0.5) * 4
      const r = (205 + rnd() * 11) * s
      const d = 0.5 + rnd() * 0.6
      const a = 150 + Math.floor(rnd() * 105)
      const [x, y] = polar(cx, cy, r, ang)
      disc(p, x, y, d, M(`rgba(92,84,62,${a / 255})`))
    }
    // dotted outer circle
    {
      const r = 200 * s, n = Math.floor((2 * Math.PI * r) / 4)
      p.fillStyle = M('#3a3528')
      for (let i = 0; i < n; i++) { const [x, y] = polar(cx, cy, r, (i * 360) / n); p.beginPath(); p.arc(x, y, 0.55, 0, Math.PI * 2); p.fill() }
    }
    // session arcs (current or next session of each centre, in the user's time)
    if (st) list.forEach((ss, i) => {
      const x = st.sessions[i]
      const sp = x?.current ?? x?.next
      if (!sp) return
      const a0 = dayMinutes(ms(sp.open), zone) / 4
      const span = (ms(sp.close) - ms(sp.open)) / 60000 / 4
      const r = ARC_R[i] * s
      const arc = (col: string, lw: number) => {
        p.beginPath(); p.arc(cx, cy, r, ((a0 - 90) * Math.PI) / 180, ((a0 + span - 90) * Math.PI) / 180, false)
        p.strokeStyle = col; p.lineWidth = lw; p.lineCap = 'round'; p.stroke()
      }
      if (bright[i]) {
        for (let k = 4; k >= 1; k--) arc(withA(sessionColour(ss, 'bright'), 18 + 8 * (4 - k)), (5 + 4 * k) * s)
        arc(sessionColour(ss, 'bright'), 5 * s)
        arc(mix(sessionColour(ss, 'bright'), M('#ffffff'), 0.25), 1.6 * s)
      } else arc(sessionColour(ss, 'arc'), 3 * s)
    })
    // now dot on the 24 h dial
    {
      const [x, y] = polar(cx, cy, 198 * s, dayMinutes(now, zone) / 4)
      for (let k = 2; k >= 1; k--) disc(p, x, y, (5 + 3 * k) * s, M(`rgba(255,220,22,${(14 * (3 - k)) / 255})`))
      disc(p, x, y, 5 * s, M('#ffdc16'))
    }
    // dial ring and ticks
    ring(p, cx, cy, 144 * s, M('#6a5a1a'), 1)
    for (let m = 0; m < 60; m++) {
      if (m % 5 === 0) continue
      const [x0, y0] = polar(cx, cy, 135 * s, m * 6), [x1, y1] = polar(cx, cy, 139.5 * s, m * 6)
      line(p, x0, y0, x1, y1, M('#6a5c2a'), 1)
    }
    for (let hh = 0; hh < 12; hh++) {
      const q = hh % 3 === 0
      const [x0, y0] = polar(cx, cy, (q ? 123 : 127) * s, hh * 30), [x1, y1] = polar(cx, cy, 138 * s, hh * 30)
      line(p, x0, y0, x1, y1, M('#dec558'), 2.2, 'butt')
    }
    const nf = sans(Math.round(18 * s))
    setFont(p, nf)
    const cap = p.measureText('H').actualBoundingBoxAscent || 18 * s * 0.73
    ;['12', '3', '6', '9'].forEach((n, k) => {
      const [x, y] = polar(cx, cy, 103 * s, k * 90)
      text(p, x - width(p, n, nf) / 2, y + cap / 2, n, nf, M('#e7dec1'))
    })
  })
  const status = st?.status ?? ''
  const top = layer(c.top, `t|${minuteKey}|${Math.floor(now / 1000)}|${status}`, w, h, (p) => {
    p.drawImage(over, 0, 0, w, h)
    const hAng = ((local.h % 12) + local.mi / 60 + local.s / 3600) * 30
    const mAng = (local.mi + local.s / 60) * 6
    const sAng = local.s * 6
    const white = M('#fbf6eb')
    let [x, y] = polar(cx, cy, 66 * s, hAng)
    glowLine(p, cx, cy, x, y, white, 5 * s, 6 * s, 70)
    line(p, cx, cy, x, y, white, 5 * s, 'round');
    [x, y] = polar(cx, cy, 106 * s, mAng)
    glowLine(p, cx, cy, x, y, white, 3 * s, 6 * s, 60)
    line(p, cx, cy, x, y, white, 3 * s, 'round')
    const [bx, by] = polar(cx, cy, 15 * s, sAng + 180), [tx, ty] = polar(cx, cy, 125 * s, sAng)
    glowLine(p, bx, by, tx, ty, M('#e9d36c'), 1.5, 4, 50)
    line(p, bx, by, tx, ty, M('#f0d860'), 1.5 * Math.max(s, 0.8), 'round')
    disc(p, cx, cy, 6 * s, M('#050400'))
    ring(p, cx, cy, 6 * s, M('#fcd700'), 2)
    // digital time, date, status
    const mid = w / 2
    const fh = mono(48, 700, 3.2), fs = mono(26, 700, 2)
    const hmS = `${pad2(local.h)}:${pad2(local.mi)}`, ssS = `:${pad2(local.s)}`
    const w1 = width(p, hmS, fh), w2 = width(p, ssS, fs)
    const x0 = mid - (w1 + w2) / 2, base = h - 69
    glowText(p, x0, base, hmS, fh, M('#fffef9'), 26)
    glowText(p, x0 + w1, base, ssS, fs, M('#f8dd55'), 30)
    const date = fmtAt(now, t('global', 'dddd, d MMMM yyyy'), zone).toUpperCase() + ' · ' + offsetLabel(now, zone)
    textCenter(p, mid, h - 44, date, mono(12, 400, 2.6), M('#999991'))
    textCenter(p, mid, h - 20, status, mono(10, 400, 2.4), M('#64635c'))
  })
  g.drawImage(top, 0, 0, w, h)
  // title cursor
  if (cursorOn()) cursorBlock(g, 14 + width(g, title, tf) + 1, 16)
}

// ================================================================================================ timeline
export function paintTimeline(g: CanvasRenderingContext2D, w: number, h: number, now: number, zone: string, list: Session[], day: SessionDay | null, repaint: () => void) {
  panel(g, L.rect(0, 0, w, h), '#070503', '#413c2f')
  text(g, 11, 20, t('global', '24-HOUR TIMELINE · YOUR TIME (%1)', offsetLabel(now, zone)), mono(10, 400, 2.3), M('#68655d'))
  const nf = mono(12, 400, 2.5), bf = mono(10, 500, 0.4)
  let nameW = 0
  for (const s of list) nameW = Math.max(nameW, width(g, s.nameText.toUpperCase(), nf))
  let ovf = mono(9, 400, 2.5)
  const ovText = t('global', 'OVERLAPS')
  const phone = w < 520
  const x0 = phone ? 11 : Math.min(w * 0.25, Math.max(Math.min(159, w * 0.15 + 20), 39 + nameW + 14, 11 + width(g, ovText, ovf) + 12))
  const x1 = w - 12
  if (!phone && 11 + width(g, ovText, ovf) + 8 > x0) ovf = mono(9, 400, 1)
  const ppm = (x1 - x0) / 1440
  const pitch = 55.6 * Math.max(1, Math.min(h / 566, 1.3))
  const top = Math.max(36, Math.min(h * 0.327, h - (3 * pitch + 180)))
  const rowsTop = top + 9
  const rowC0 = top + 38 + (phone ? 14 : 0)
  const g1 = rowC0 + 3 * pitch + 29
  const ovC = g1 + 30
  // gridlines and hour labels
  for (let hh = 0; hh <= 24; hh++) {
    const x = Math.round(x0 + hh * 60 * ppm)
    g.fillStyle = M(hh % 3 === 0 ? '#272218' : '#1e1a0f')
    g.fillRect(x, rowsTop, 1, g1 - rowsTop)
  }
  const af = mono(10)
  for (let hh = 0; hh <= 24; hh += 3) {
    const s = `${pad2(hh)}:00`
    const lw = width(g, s, af)
    text(g, x0 + (hh / 24) * (x1 - x0 - lw), top + 3.5, s, af, M('#69665e'))
  }
  const flag = (code: string, x: number, y: number) => { const im = flagImage(code, repaint); if (im.complete && im.naturalWidth) g.drawImage(im, x, y, 20, 13) }
  // rows
  list.forEach((s, i) => {
    const cy = rowC0 + i * pitch
    if (!phone) { flag(s.flag, 11, cy - 6.5); text(g, 39, cy + 4.5, s.nameText.toUpperCase(), nf, M('#a4a199')) }
    g.fillStyle = M('#19140a'); g.fillRect(x0, cy - 10, x1 - x0, 20)
    for (const seg of day?.segments[i] ?? []) {
      const live = now >= ms(seg.span.open) && now < ms(seg.span.close)
      const r = L.rect(x0 + seg.startMin * ppm, cy - 10, (seg.endMin - seg.startMin) * ppm, 20)
      if (live) for (let k = 3; k >= 1; k--) fillRound(g, r.x - 2 * k, r.y - 2 * k, r.w + 4 * k, r.h + 4 * k, 2 + 2 * k, withA(sessionColour(s, 'bright'), 22 * (4 - k)))
      fillRound(g, r.x, r.y, r.w, r.h, 2, live ? sessionColour(s, 'bright') : sessionColour(s, 'bar'))
      const lbl = `${hm(ms(seg.span.open), zone)}-${hm(ms(seg.span.close), zone)}`
      if (width(g, lbl, bf) + 10 < r.w) {
        g.save(); g.beginPath(); g.rect(r.x, r.y, r.w, r.h); g.clip()
        text(g, r.x + 7, cy + 4, lbl, bf, live ? mix(sessionColour(s, 'bright'), M('#000000'), 0.72) : sessionColour(s, 'barText'))
        g.restore()
      }
    }
  })
  // overlaps row
  if (phone) text(g, 11, ovC - 10, ovText, ovf, M('#55524a'))
  else text(g, 11, ovC + 3.5, L.elide(g, ovText, ovf, x0 - 8 - 11), ovf, M('#55524a'))
  g.fillStyle = M('#120f08'); g.fillRect(x0, ovC - 4, x1 - x0, 8)
  const overlaps = day?.overlaps ?? []
  if (!overlaps.length) text(g, x0 + 8, ovC + 18, t('global', 'NO OVERLAP TODAY'), mono(9, 400, 2), M('#4a473f'))
  const lastRight = [-1e9, -1e9]
  const nowMin = dayMinutes(now, zone)
  const of = mono(9, 400, 1)
  for (const o of overlaps) {
    const r = L.rect(x0 + o.startMin * ppm, ovC - 4, (o.endMin - o.startMin) * ppm, 8)
    const live = nowMin >= o.startMin && nowMin < o.endMin
    const lg = g.createLinearGradient(r.x, 0, r.x + r.w, 0)
    const n = o.sessions.length
    o.sessions.forEach((k, j) => lg.addColorStop(n === 1 ? 0 : j / (n - 1), sessionColour(list[k], live ? 'bright' : 'bar')))
    L.roundRect(g, r.x, r.y, r.w, r.h, 2); g.fillStyle = lg; g.fill()
    const lbl = o.sessions.map((k) => list[k]?.shortName ?? '').join(' · ') + '  ' +
      `${pad2(Math.floor(o.startMin / 60))}:${pad2(o.startMin % 60)}-${pad2(Math.floor(o.endMin / 60))}:${pad2(o.endMin % 60)}`
    const lw = width(g, lbl, of)
    const lx = Math.max(x0, Math.min(r.x, x1 - lw))
    const ln = lx <= lastRight[0] + 8 ? 1 : 0
    text(g, lx, ovC + (ln ? 31 : 18), lbl, of, live ? M('#e9e3c8') : M('#77735f'))
    lastRight[ln] = lx + lw
  }
  // now line
  const xn = x0 + nowMin * ppm
  glowLine(g, xn, rowsTop, xn, g1, M('#f0d356'), 2, 6, 60)
  g.fillStyle = M('#f0d356'); g.fillRect(xn - 1, rowsTop, 2, g1 - rowsTop)
  if (phone) list.forEach((s, i) => {
    const ny = rowC0 + i * pitch - 22
    const n = s.nameText.toUpperCase()
    g.fillStyle = M('#070503'); g.fillRect(7, ny - 10, 32 + width(g, n, nf) + 6, 20)
    flag(s.flag, 11, ny - 6.5)
    text(g, 39, ny + 4.5, n, nf, M('#a4a199'))
  })
}

// ================================================================================================ session card
export function paintCard(g: CanvasRenderingContext2D, w: number, h: number, s: Session, x: SessionsState['sessions'][number] | undefined, now: number, repaint: () => void) {
  const cur = x?.current && now >= ms(x.current.open) && now < ms(x.current.close) ? x.current : null
  const open = !!cur
  const k = Math.max(1, h / 176)
  g.save()
  g.scale(k, k)
  const W = w / k, H = h / k
  g.fillStyle = M('#0c0601'); g.fillRect(0, 0, W, H)
  g.strokeStyle = M('#413a2d'); g.lineWidth = 1; g.strokeRect(0.5, 0.5, W - 1, H - 1)
  g.fillStyle = open ? sessionColour(s, 'bright') : sessionColour(s, 'accent'); g.fillRect(1, 0, W - 2, 4)
  if (open) {
    const lg = g.createLinearGradient(0, 4, 0, 40)
    lg.addColorStop(0, withA(sessionColour(s, 'bright'), 40)); lg.addColorStop(1, withA(sessionColour(s, 'bright'), 0))
    g.fillStyle = lg; g.fillRect(1, 4, W - 2, 36)
  }
  L.brackets(g, L.rect(0, 1, W, H - 1))
  const sc = Math.min(1, W / 385)
  const im = flagImage(s.flag, repaint)
  if (im.complete && im.naturalWidth) g.drawImage(im, 18, 25, 20, 13)
  text(g, 48, 41, s.nameText.toUpperCase(), display(Math.round(28 * Math.max(sc, 0.8)), 700, 2), M('#faf8f3'))
  // state pill
  {
    const pf = mono(11, 400, 2.2)
    const tt = open ? t('global', 'OPEN') : t('global', 'CLOSED')
    const tw = width(g, tt, pf) - 2.2
    const pr = L.rect(W - 18 - (tw + 30), 21, tw + 30, 21)
    L.boxRound(g, pr.x, pr.y, pr.w, pr.h, 3, open ? withA(sessionColour(s, 'bright'), 34) : M('#0f0d09'), open ? withA(sessionColour(s, 'bright'), 170) : M('#3a372e'))
    disc(g, pr.x + 11, pr.y + pr.h / 2, 2.5, open ? sessionColour(s, 'bright') : M('#5f5c55'))
    text(g, pr.x + 19, pr.y + pr.h / 2 + 3.5, tt, pf, open ? mix(sessionColour(s, 'bright'), M('#ffffff'), 0.35) : M('#8e8b84'))
  }
  // centre time
  const lt = zoned(now, s.tz)
  text(g, 18, 74, t('global', '%1 TIME', s.nameText.toUpperCase()), mono(9, 400, 2.5), M('#615d56'))
  const tf = mono(Math.round(42 * Math.max(sc, 0.75)), 700, 1.2), sf = mono(Math.round(20 * Math.max(sc, 0.75)))
  const adv = text(g, 16, 114, `${pad2(lt.h)}:${pad2(lt.mi)}`, tf, M('#fffefb'))
  text(g, 16 + adv, 114, `:${pad2(lt.s)}`, sf, M('#716e67'))
  // countdown
  const label = open ? t('global', 'CLOSES IN') : t('global', 'OPENS IN')
  const secs = open ? (ms(cur!.close) - now) / 1000 : x?.next ? (ms(x.next.open) - now) / 1000 : 0
  textRight(g, W - 18, 88, label, mono(9, 400, 2.5), M('#635f58'))
  textRight(g, W - 18, 113, countdown(secs), mono(Math.round(18 * Math.max(sc, 0.8)), 700, 0.9),
    open ? mix(sessionColour(s, 'bright'), M('#ffffff'), 0.55) : M('#fffefb'))
  // progress of the open session
  fillRound(g, 18, 131, W - 36, 4, 2, M('#231e14'))
  if (open) {
    const f = Math.max(0, Math.min(1, (now - ms(cur!.open)) / (ms(cur!.close) - ms(cur!.open))))
    const dw = (W - 36) * f
    fillRound(g, 17, 129, dw + 2, 8, 3, withA(sessionColour(s, 'bright'), 60))
    fillRound(g, 18, 131, dw, 4, 2, sessionColour(s, 'bright'))
  }
  const ff = mono(11)
  text(g, 18, 156, t('global', '%1 local', `${s.open}-${s.close}`), ff, M('#9b9690'))
  textRight(g, W - 18, 156, t('global', '%1 your time', x?.hours ?? '—'), ff, M('#9b9690'))
  g.restore()
}
