// Economy › Rates (the Qt app's economy::RatesPage, painted as there): the 8 central banks' next-meeting odds (table), the
// implied curve, implied points, next-meeting distribution and odds evolution of the selected bank, Polymarket's status,
// and the committees with their last decisions and votes. One framed panel; the body scrolls under its title bar.
// Phones (width < 700): summary cards 2 × 2, table rows on two bands, committees stacked per bank.
// Hooks: DW_RATES_BANK (FED…), DW_RATES_SCROLL (px), DW_RATES_HOVER (x,y page coordinates), DW_RATES_HOOK_DELAY.
import { useEffect, useMemo, useRef, useState } from 'react'
import '../economy.css'
import './rates.css'
import { t } from '../../../core/i18n'
import { hook, useInterval, usePageActive, useRpc, useShownEvent } from '../../../core/page'
import { openWebLink } from '../../../core/ipc'
import { useCanvas } from '../../../core/canvas'
import { useFingerMouse } from '../../../core/touch'
import { TipBox, paintedZones } from '../../../kit'
import { banksSetActive, type Bank, type Odds } from '../../../api/centralbanks'
import type { Checks, CheckItem } from '../../../api/rates'
import { eco } from '../eco'
import {
  bottom, C, drawImage, drawIn, drawWrapped, elide, inside, micro, mono, pill, qtDate, R, rgba, right, sans, sectionHeading, strokeRect, text,
  tooltip, width, type Rect, type TipRow,
} from '../paint'

const fin = (v: number | null | undefined): v is number => v != null && Number.isFinite(v)
const shortDate = (d: string) => qtDate(d, t('economy', 'MMM dd')) + " '" + d.slice(2, 4)
const chipDate = (d: string) => shortDate(d).toUpperCase()
const bucketName = (k: number) => (k === 2 ? t('economy', 'No change') : ['-50+bps', '-25bps', '', '+25bps', '+50+bps'][Math.max(0, Math.min(4, k))])
const oddAt = (o: Odds, k: number) => [o.cut50, o.cut25, o.hold, o.hike25, o.hike50][k] ?? 0
const trData = (s: string) => t('economy', s)
/** eco::probText */
const probText = (p: number) => (!Number.isFinite(p) ? '—' : p < 0.01 ? '<1%' : (p * 100).toFixed(1) + '%')
/** eco::signedBp */
const signedBp = (bp: number | null | undefined) => {
  if (!fin(bp)) return '—'
  const v = Math.abs(bp) < 0.05 ? 0 : bp
  return (v >= 0 ? '+' : '') + v.toFixed(1)
}
const flagUrl = (iso2: string) => `/flags/${iso2 === 'ez' ? 'eu' : iso2}.svg`

// ------------------------------------------------------------------------------------------------ geometry (RatesBody)
class Geo {
  constructor(public width: number, public banks: Bank[]) {}
  get W() { return Math.min(this.width - 20, 2400) }
  get L() { return Math.floor((this.width - this.W) / 2) }
  get S() { return this.W / 1558 }
  get phone() { return this.width < 700 }
  get tableTop() { return this.phone ? 206 : 145 }
  get headH() { return this.phone ? 44 : 30 }
  get rowH() { return this.phone ? 82 : 45.4 }
  rowRect(i: number): Rect { return R(this.L, this.tableTop + this.headH + i * this.rowH, this.W, this.rowH) }
  get twoCol() { return this.W >= 1380 }
  get panelH() { return this.phone ? 330 : this.twoCol ? Math.max(384, Math.min(560, ((this.W - 11) / 2) * 0.497)) : 384 }
  get termHead() { return this.phone ? bottom(this.rowRect(7)) + 30 : 561 }
  get termTop() { return this.termHead + 24 }
  get polyHead() { return this.termTop + (this.twoCol ? 2 : 4) * (this.panelH + 12) + 1 }
  get polyTop() { return this.polyHead + 25 }
  panel(k: number): Rect {
    const ph = this.panelH
    if (this.twoCol) {
      const half = (this.W - 11) / 2
      const row = Math.floor(k / 2), col = k % 2
      const y = k < 4 ? this.termTop + row * (ph + 12) : this.polyTop
      return R(this.L + col * (half + 11), y, half, ph)
    }
    const y = k < 4 ? this.termTop + k * (ph + 12) : this.polyTop + (k - 4) * (ph + 12)
    return R(this.L, y, this.W, ph)
  }
  get commTop() { return bottom(this.panel(5)) + 33 }
  get commTableTop() { return this.commTop + (this.phone ? 70 : 40) }
  commGroupH(b: Bank) { const n = Math.min(2, b.decisions.length); return this.phone ? 50 + (n === 0 ? 30 : n * 60) : Math.max(2, n) * 38 }
  get contentHeight() { let h = Math.floor(this.commTableTop + 26); for (const b of this.banks) h += Math.floor(this.commGroupH(b)); return h + 30 }
}

export default function RatesPage() {
  const active = usePageActive()
  const owner = useRef(`rates#${Math.random().toString(36).slice(2)}`).current
  useEffect(() => { banksSetActive(owner, active).catch(() => {}) }, [active])
  useEffect(() => () => { banksSetActive(owner, false).catch(() => {}) }, [])
  const [rev, setRev] = useState(0)
  useShownEvent('centralbanks', () => setRev((r) => r + 1))
  const banks = useRpc<Bank[]>('centralbanks.list', null, [rev], 60_000)
  const checks = useRpc<Checks>('checks.list', null, [Math.floor(rev / 4)], 120_000)
  const poly = useRpc<{ reachable: boolean; status: string }>('centralbanks.polymarket', null, [rev])
  const [selected, setSelected] = useState(() => (hook('DW_RATES_BANK') ?? 'FED').toUpperCase())
  const [chip, setChip] = useState(0)
  const [keyData, setKeyData] = useState(false)
  const [collapsed, setCollapsed] = useState(false)
  const [hoverIcon, setHoverIcon] = useState(-1)
  // the title dot's blink: a ref and a clipped repaint (below), not a page render twice a second
  const phase = useRef(0)
  const [mouse, setMouse] = useState<[number, number]>([-1, -1])
  const [tip, setTip] = useState<{ x: number; y: number; text: string } | null>(null)
  const scroller = useRef<HTMLDivElement>(null)
  const root = useRef<HTMLDivElement>(null)
  const [size, setSize] = useState({ w: 0, h: 0, pw: 0 })
  useEffect(() => {
    const el = scroller.current, r = root.current
    if (!el || !r) return
    const ro = new ResizeObserver(() => setSize({ w: el.clientWidth, h: el.clientHeight, pw: r.clientWidth }))
    ro.observe(el); ro.observe(r)
    return () => ro.disconnect()
  }, [])
  const list = banks.data ?? []
  const geo = useMemo(() => new Geo(size.w, list), [size.w, list])
  const bank = list.find((b) => b.id === selected)
  const item = (ccy: string, fig: string): CheckItem | undefined => checks.data?.items.find((i) => i.ccy === ccy && i.figure === fig)
  const differs = (b: Bank, fig: string) => (item(b.currency, fig)?.verdict === 'Differ' ? '≠ ' : '')
  const checkTip = (b: Bank, fig: string) => item(b.currency, fig)?.tip ?? ''
  const checkedOdds = (b: Bank) => {
    const it = item(b.currency, 'Odds')
    if (!it || !it.others.length) return ''
    return '\n' + (it.line ? it.line + '\n' : '') + t('checks', 'Other sources: %1', it.othersText)
  }
  // areas painted differently under the mouse, tooltips and links of the last paint
  const hot = useRef<Rect[]>([])
  const infos = useRef<[Rect, string][]>([])
  const links = useRef<[Rect, string][]>([])
  const chips = useRef<Rect[]>([])
  const keyRect = useRef<Rect | null>(null)
  // the next-meeting crosshair slides to the hovered bar (Qt: 16 ms steps, 30 % of the way)
  const cross = useRef({ x: NaN, target: NaN })
  useEffect(() => {
    if (!Number.isFinite(cross.current.target)) return
    let raf = 0
    const step = () => {
      const c = cross.current
      if (!Number.isFinite(c.target)) return
      if (!Number.isFinite(c.x)) c.x = c.target
      const d = c.target - c.x
      if (Math.abs(d) > 0.5) { c.x += d * 0.3; ref.repaint(); raf = requestAnimationFrame(step) } else { c.x = c.target; ref.repaint() }
    }
    raf = requestAnimationFrame(step)
    return () => cancelAnimationFrame(raf)
  })
  // hooks: scroll / hover after the data had time to arrive
  useEffect(() => {
    const sc = Number(hook('DW_RATES_SCROLL') ?? 0), hv = hook('DW_RATES_HOVER')
    if (!sc && !hv) return
    const id = window.setTimeout(() => {
      if (sc > 0 && scroller.current) scroller.current.scrollTop = sc
      const p = hv?.split(',').map(Number)
      if (p && p.length === 2) setMouse([p[0] - 11, p[1] - 44 + (scroller.current?.scrollTop ?? 0)])
    }, Number(hook('DW_RATES_HOOK_DELAY') ?? 5000))
    return () => clearTimeout(id)
  }, [])

  // ---------------------------------------------------------------------------------------------- paint
  const ref = useCanvas((g) => {
    const G = geo
    if (!G.width) return
    const under = (r: Rect) => { hot.current.push(r); return inside(r, mouse[0], mouse[1]) }
    hot.current = []; infos.current = []; links.current = []; chips.current = []
    g.fillStyle = C('#040200'); g.fillRect(0, 0, G.width, G.contentHeight)
    paintTop(g, G)
    if (G.phone) paintTablePhone(g, G, under); else paintTable(g, G, under)
    sectionHeading(g, G.L, G.termHead, G.L + G.W, t('economy', 'TERMINAL DATA'))
    paintCurve(g, G.panel(0), G)
    paintPoints(g, G.panel(1), G)
    paintNext(g, G.panel(2), under)
    paintOdds(g, G.panel(3), G, under)
    sectionHeading(g, G.L, G.polyHead, G.L + G.W, t('economy', 'POLYMARKET'))
    paintPoly(g, G.panel(4), t('economy', 'NEXT MEETING PROBABILITY'), G)
    paintPoly(g, G.panel(5), t('economy', 'ODDS EVOLUTION (POLYMARKET)'), G)
    if (G.phone) paintCommitteesPhone(g, G, under); else paintCommittees(g, G, under)
    // the screen capture's zones (shell/zones.ts): the table and the panels painted here
    const ec = (s: string) => t('economy', s)
    paintedZones(g.canvas, [
      { name: 'rates.table', label: ec('Interest Rate Probability'), ...R(G.L, G.tableTop, G.W, G.headH + 8 * G.rowH) },
      { name: 'rates.curve', label: ec('IMPLIED INTEREST RATE CURVE'), ...G.panel(0) },
      { name: 'rates.points', label: ec('IMPLIED POINTS'), ...G.panel(1) },
      { name: 'rates.next', label: ec('NEXT MEETING PROBABILITY'), ...G.panel(2) },
      { name: 'rates.odds', label: ec('ODDS EVOLUTION (TERMINAL)'), ...G.panel(3) },
      { name: 'rates.poly-next', label: `${ec('POLYMARKET')} · ${ec('NEXT MEETING PROBABILITY')}`, ...G.panel(4) },
      { name: 'rates.poly-odds', label: ec('ODDS EVOLUTION (POLYMARKET)'), ...G.panel(5) },
      { name: 'rates.committees', label: ec('COMMITTEES & VOTES'), ...R(G.L, G.commTop - 12, G.W, G.contentHeight - 18 - G.commTop) },
    ])
  }, [geo, mouse, selected, chip, keyData, checks.data, poly.data])
  // the title's blinking dot: only its square is painted again (the page background and the dot, as paintTop draws
  // them there), not the whole page canvas
  useInterval(() => {
    const was = phase.current % 3 !== 2
    phase.current += 1
    const blinkOn = phase.current % 3 !== 2
    if (blinkOn === was) return
    const G = geo
    if (!G.width) return
    const L = G.L
    ref.repaintRect(L - 2, 17, 10, 10, (g) => {
      g.fillStyle = C('#040200'); g.fillRect(0, 0, G.width, G.contentHeight)
      g.fillStyle = blinkOn ? C('#f3ce0b') : C('#6e6d22'); g.beginPath(); g.ellipse(L + 3, 22, 3, 3, 0, 0, Math.PI * 2); g.fill()
    })
  }, 500)

  function infoIcon(g: CanvasRenderingContext2D, cx: number, cy: number, tipText: string) {
    g.strokeStyle = C('#4f4c45'); g.lineWidth = 1
    g.beginPath(); g.ellipse(cx, cy, 4.5, 4.5, 0, 0, Math.PI * 2); g.stroke()
    drawIn(g, R(cx - 4, cy - 5, 8, 10), 'i', mono(7, 700), C('#4f4c45'), 'center')
    infos.current.push([R(cx - 7, cy - 7, 14, 14), tipText])
  }

  function paintTop(g: CanvasRenderingContext2D, G: Geo) {
    const L = G.L, W = G.W
    const on = phase.current % 3 !== 2
    g.fillStyle = on ? C('#f3ce0b') : C('#6e6d22'); g.beginPath(); g.ellipse(L + 3, 22, 3, 3, 0, 0, Math.PI * 2); g.fill()
    text(g, L + 13, 27, t('economy', 'Interest Rate Probability'), sans(15, 600), C('#eceae7'))
    micro(g, L, 47, t('economy', 'NEXT-MEETING OVERVIEW · 8 CENTRAL BANKS'), C('#75746e'), 9, 2)
    let hike = 0, hold = 0, cut = 0, priced = 0, week = 0
    for (const b of list) {
      if (b.daysToNext >= 0 && b.daysToNext <= 7) ++week
      if (!b.action) continue
      ++priced
      if (b.action === 'Hike') ++hike; else if (b.action === 'Cut') ++cut; else ++hold
    }
    const ph = G.phone, dy = ph ? 61 : 0
    const cw = ph ? (W - 6) / 2 : (W - 3 * 6) / 4
    const cards: [number, number, string, string][] = [[hike, priced, eco.cyan(), t('economy', 'PRICED TO HIKE')], [hold, priced, C('#afb0b1'), t('economy', 'PRICED TO HOLD')],
      [cut, priced, eco.red(), t('economy', 'PRICED TO CUT')], [week, list.length, C('#afb0b1'), t('economy', 'MEETING THIS WEEK')]]
    cards.forEach(([n, of, c, lab], i) => {
      const r = ph ? R(L + (i % 2) * (cw + 6), 54 + Math.floor(i / 2) * 61, cw, 55) : R(L + i * (cw + 6), 54, cw, 55)
      g.beginPath(); g.roundRect(r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1, 2); g.fillStyle = C('#0c0702'); g.fill(); g.strokeStyle = C('#302c22'); g.lineWidth = 1; g.stroke()
      const big = mono(20, 500)
      const adv = text(g, r.x + 11, r.y + 25, String(n), big, c)
      text(g, r.x + 13 + adv, r.y + 25, '/ ' + of, mono(12), C('#6c6761'))
      if (i < 3) infos.current.push([r, t('economy', 'Counted over the %1 of %2 banks with market pricing; hover a row in the table for its source.', priced, list.length)])
      micro(g, r.x + 11, r.y + 43, lab, C('#555149'), 9, 0.8)
    })
    g.fillStyle = C('#4cbcc0'); g.beginPath(); g.ellipse(L + 3, 121 + dy, 2, 2, 0, 0, Math.PI * 2); g.fill()
    const note = t('economy', 'Odds computed by Deepwater: Fed CME 30-day fed funds · ECB CME 3M €STR · BoE BoE OIS forward curve · BoJ JPX 3M TONA · SNB Eurex 3M SARON · BoC MX 3M CORRA · RBA/RBNZ FinancialJuice picture (OCR, validated). Hover a row for its source. Polymarket: see below.')
    text(g, L + 11, 124 + dy, elide(g, note, sans(9), W - 14), sans(9), C('#4a4943'))
    infos.current.push([R(L, 114 + dy, W, 14), note])
  }

  const rateSub = (b: Bank) => (b.rateSince ? t('economy', 'since %1', qtDate(b.rateSince, t('economy', 'MMM d')))
    : b.rateAsOf ? t('economy', 'as of %1', qtDate(b.rateAsOf, t('economy', 'MMM d'))) : b.rateNote)
  const actionPill = (g: CanvasRenderingContext2D, r: Rect, act: string) => {
    if (act === 'Hike') pill(g, r, t('economy', 'Hike'), C('#052523'), C('#6fbac2'), true, 8)
    else if (act === 'Cut') pill(g, r, t('economy', 'Cut'), C('#2a0c0a'), C('#e0786f'), true, 8)
    else pill(g, r, t('economy', 'Hold'), C('#34311b'), C('#a4a29b'), true, 8)
  }
  const biasPill = (g: CanvasRenderingContext2D, r: Rect, bias: string, s: string) => {
    if (bias === 'HAWKISH') pill(g, r, s, C('#072a28'), C('#63b3ba'), false, 3)
    else if (bias === 'DOVISH') pill(g, r, s, C('#2a0d0b'), C('#e0786f'), false, 3)
    else pill(g, r, s, C('#171712'), C('#9e9f9e'), false, 3)
  }
  const selFill = (g: CanvasRenderingContext2D, r: Rect, sel: boolean, hov: boolean) => {
    if (sel) {
      const gr = g.createLinearGradient(r.x, 0, right(r), 0); gr.addColorStop(0, C('#352b04')); gr.addColorStop(1, C('#1d1704'))
      g.fillStyle = gr; g.fillRect(r.x + 1, r.y, r.w - 2, r.h)
      g.fillStyle = C('#f5d648'); g.fillRect(r.x + 1, r.y, 3, r.h)
    } else if (hov) { g.fillStyle = C('#201b05'); g.fillRect(r.x + 1, r.y, r.w - 2, r.h) }
  }
  const daysPill = (g: CanvasRenderingContext2D, x: number, y: number, b: Bank) => {
    const d = b.daysToNext
    const s = d <= 0 ? t('economy', 'today') : t('economy', 'in %1d', d)
    const f = mono(9, 700)
    const br = R(x, y, width(g, s, f) + 9, 12)
    g.beginPath(); g.roundRect(br.x, br.y, br.w, br.h, 2); g.fillStyle = C('#0f3324'); g.fill()
    drawIn(g, br, s, f, eco.cyan(), 'center')
  }
  const notVerifiedTip = (b: Bank) => t('economy', "Date entered by hand from a secondary source: the bank's site refuses programs. Verify on %1", b.scheduleUrl)

  function paintTablePhone(g: CanvasRenderingContext2D, G: Geo, under: (r: Rect) => boolean) {
    const L = G.L, W = G.W
    const box = R(L, G.tableTop, W, G.headH + 8 * G.rowH)
    g.fillStyle = C('#0b0a03'); g.fillRect(box.x, box.y, box.w, G.headH)
    strokeRect(g, box, C('#38311e'))
    const xR = L + W - 11, c0 = L + 110, cw = (xR - c0) / 4
    const colR = (k: number) => c0 + (k + 1) * cw
    let subW = 0
    for (const b of list) subW = Math.max(subW, width(g, rateSub(b), mono(9)), width(g, '00.00%', mono(15, 700)))
    const rateLeft = xR - subW - 8
    const hf = mono(9, 400, 1)
    const h1 = box.y, h2 = box.y + 20
    drawIn(g, R(L + 11, h1, 200, 24), t('economy', 'BANK'), hf, C('#6d6b62'))
    drawIn(g, R(xR - 200, h1, 200, 24), t('economy', 'RATE'), hf, C('#6d6b62'), 'right')
    const implH = t('economy', 'IMPL BP'), meetH = t('economy', 'NEXT MEETING')
    if (L + 11 + width(g, meetH, hf) < colR(0) - width(g, implH, hf) - 8) drawIn(g, R(L + 11, h2, 200, 24), meetH, hf, C('#6d6b62'))
    const cols: [string, string][] = [[implH, C('#6d6b62')], [t('economy', 'CUT'), C('#c0504a')], [t('economy', 'HOLD'), C('#6a6861')], [t('economy', 'HIKE'), eco.cyan()]]
    cols.forEach(([s, c], k) => drawIn(g, R(colR(k) - 200, h2, 200, 24), s, hf, c, 'right'))
    list.forEach((b, i) => {
      const r = G.rowRect(i)
      selFill(g, r, b.id === selected, under(r))
      g.fillStyle = C('#292518'); g.fillRect(r.x + 1, r.y, r.w - 2, 1)
      const cy = r.y + 24
      drawImage(g, flagUrl(b.iso2), L + 11, cy - 7, 20, 14, () => ref.repaint())
      const cf = sans(14, 700)
      text(g, L + 38, cy - 1, b.shownCode, cf, C('#e7e1cd'))
      const nm = ['SNB', 'RBA', 'RBNZ', 'ECB'].includes(b.id) ? b.shownCode : b.shownName
      text(g, L + 38, cy + 12, elide(g, nm, mono(10), rateLeft - L - 38), mono(10), C('#736b4e'))
      let px = L + 38 + width(g, b.shownCode, cf) + 8
      if (b.action) {
        const pr = R(px, cy - 16, Math.max(40, width(g, t('economy', b.action), mono(9, 700, 0.4)) + 16), 16)
        actionPill(g, pr, b.action); px = right(pr) + 6
      }
      drawIn(g, R(xR - 200, cy - 14, 200, 18), fin(b.rate) ? differs(b, 'Policy rate') + b.rate.toFixed(2) + '%' : '—', mono(15, 700), eco.cyan(), 'right')
      drawIn(g, R(xR - 200, cy + 3, 200, 12), rateSub(b), mono(9), C('#4b4633'), 'right')
      const cy2 = r.y + 60
      const nm2 = b.nextMeeting
      drawIn(g, R(L + 11, cy2 - 15, c0 - L - 11, 18), nm2 ? shortDate(nm2.decision) + (nm2.verified ? '' : '*') : '—', mono(13), C('#c9c5b5'))
      if (nm2) {
        daysPill(g, L + 12, cy2 + 4, b)
        if (!nm2.verified) infos.current.push([R(L + 11, cy2 - 15, c0 - L - 11, 18), notVerifiedTip(b)])
      }
      const o = b.nextOdds
      if (!b.priced || !o.valid) {
        for (let k = 0; k < 4; ++k) drawIn(g, R(colR(k) - 100, cy2 - 10, 100, 20), '—', mono(13), C('#5e5b54'), 'right')
        const br = R(px, cy - 16, 62, 16)
        if (right(br) < rateLeft) pill(g, br, t('economy', 'NO FEED'), C('#14130e'), C('#5e5b54'), false, 3)
        infos.current.push([R(c0, cy2 - 20, xR - c0, 40), b.pricingNote])
        return
      }
      drawIn(g, R(colR(0) - 120, cy2 - 14, 120, 18), differs(b, 'Odds') + signedBp(b.impliedBp), mono(13, 700), (b.impliedBp ?? 0) >= 0 ? eco.cyan() : eco.red(), 'right')
      const wk = fin(b.impliedBp) && fin(b.impliedBpWeekAgo) ? b.impliedBp - b.impliedBpWeekAgo : NaN
      drawIn(g, R(colR(0) - 120, cy2 + 3, 120, 12), t('economy', '%1 1w', Number.isFinite(wk) ? signedBp(wk) : '—'), mono(9), !Number.isFinite(wk) ? C('#4b4633') : wk >= 0 ? C('#3fc7b4') : eco.red(), 'right')
      drawIn(g, R(colR(1) - 120, cy2 - 10, 120, 20), ((o.cut ?? 0) * 100).toFixed(1) + '%', mono(13), eco.red(), 'right')
      drawIn(g, R(colR(2) - 120, cy2 - 10, 120, 20), ((o.hold ?? 0) * 100).toFixed(1) + '%', mono(13), C('#c9c7c0'), 'right')
      drawIn(g, R(colR(3) - 120, cy2 - 10, 120, 20), ((o.hike ?? 0) * 100).toFixed(1) + '%', mono(13, 700), eco.cyan(), 'right')
      const bt = trData(b.bias) + ' ' + b.biasPct
      const br = R(px, cy - 16, width(g, bt, mono(9, 700, 0.5)) + 14, 16)
      if (right(br) < rateLeft) biasPill(g, br, b.bias, bt)
      infos.current.push([R(c0, cy2 - 20, cw, 40), b.pricingSource + (b.pricingNote ? '. ' + b.pricingNote : '') + checkedOdds(b)])
    })
  }

  function paintTable(g: CanvasRenderingContext2D, G: Geo, under: (r: Rect) => boolean) {
    const L = G.L, W = G.W, s = G.S
    const box = R(L, G.tableTop, W, 30 + 8 * G.rowH)
    g.fillStyle = C('#0b0a03'); g.fillRect(box.x, box.y, box.w, 30)
    strokeRect(g, box, C('#38311e'))
    let pillW = 40, subW = 0, meetW = 0
    for (const a of ['Hike', 'Cut', 'Hold']) pillW = Math.max(pillW, width(g, t('economy', a), mono(9, 700, 0.4)) + 16)
    for (const b of list) {
      subW = Math.max(subW, width(g, rateSub(b), mono(9)), width(g, '00.00%', mono(15, 700)))
      if (b.nextMeeting) meetW = Math.max(meetW, width(g, shortDate(b.nextMeeting.decision) + '*', mono(14)))
    }
    let biasW = 62
    for (const b of ['HAWKISH', 'DOVISH', 'NEUTRAL']) biasW = Math.max(biasW, width(g, trData(b) + ' 100', mono(9, 700, 0.5)) + 14)
    const implW = Math.max(width(g, '+888.8', mono(14, 700)), width(g, t('economy', '%1 1w', '+88.8'), mono(9)))
    const hf = mono(9, 400, 1)
    let nameW = 0
    for (const b of list) nameW = Math.max(nameW, width(g, b.shownCode, sans(14, 700)), width(g, b.shownName, mono(10)))
    // the odds columns are never narrower than "100.0%" or their header: a narrow table (a widget) drops the action
    // pill first, then the bias, rather than drawing the columns over each other
    const colW = Math.max(width(g, '100.0%', mono(14, 700)), ...['CUT', 'HOLD', 'HIKE'].map((k) => width(g, t('economy', k), hf))) + 12
    const place = (pill: boolean, bias: boolean) => {
      const xBias = L + W - 11, xPill = L + Math.max(349 * s, 38 + nameW + 12)
      const xRate = Math.max(L + 559 * s, (pill ? xPill + pillW + 10 : L + 38 + nameW + 12) + subW)
      const xMeet = xRate + Math.max(11 * s, 14)
      const minImpl = xMeet + meetW + 18 + implW, right = bias ? xBias - biasW - 18 : xBias
      // the page's proportions, while they leave each odds column its width
      let xImpl = Math.max(L + 939 * s, minImpl)
      const wide = xImpl > L + 939 * s
      const step = wide ? (Math.min(L + 1328 * s, right) - xImpl) / 3 : 129.7 * s
      let xCut = xImpl + (wide ? step : 130 * s), xHold = wide ? xCut + step : L + 1198 * s, xHike = wide ? xHold + step : L + 1328 * s
      if (step < colW || xHike > right) {
        // narrower: the columns from the right edge, each its width
        xHike = right; xHold = right - colW; xCut = xHold - colW; xImpl = xCut - colW
      }
      return { xBias, xPill, xRate, xMeet, xImpl, xCut, xHold, xHike, pill, bias, fits: xImpl >= minImpl }
    }
    let P = place(true, true)
    if (!P.fits) P = place(false, true)
    if (!P.fits) P = place(false, false)
    const { xBias, xPill, xRate, xMeet, xImpl, xCut, xHold, xHike, pill: showPill, bias: showBias } = P
    const hdr = (x: number, s2: string, c: string, rgt: boolean) => drawIn(g, rgt ? R(x - 200, box.y, 200, 30) : R(x, box.y, 200, 30), s2, hf, c, rgt ? 'right' : 'left')
    hdr(L + 11, t('economy', 'BANK'), C('#6d6b62'), false); hdr(xRate, t('economy', 'RATE'), C('#6d6b62'), true); hdr(xMeet, elide(g, t('economy', 'NEXT MEETING'), hf, xImpl - width(g, t('economy', 'IMPL BP'), hf) - 10 - xMeet), C('#6d6b62'), false)
    hdr(xImpl, t('economy', 'IMPL BP'), C('#6d6b62'), true); hdr(xCut, t('economy', 'CUT'), C('#c0504a'), true); hdr(xHold, t('economy', 'HOLD'), C('#6a6861'), true)
    hdr(xHike, t('economy', 'HIKE'), eco.cyan(), true)
    if (showBias) hdr(xBias, t('economy', 'BIAS'), C('#6d6b62'), true)
    list.forEach((b, i) => {
      const r = G.rowRect(i)
      selFill(g, r, b.id === selected, under(r))
      if (i > 0) { g.fillStyle = C('#292518'); g.fillRect(r.x + 1, r.y, r.w - 2, 1) }
      const cy = r.y + r.h / 2
      drawImage(g, flagUrl(b.iso2), L + 11, cy - 7, 20, 14, () => ref.repaint())
      text(g, L + 38, cy - 1, b.shownCode, sans(14, 700), C('#e7e1cd'))
      text(g, L + 38, cy + 12, ['SNB', 'RBA', 'RBNZ', 'ECB'].includes(b.id) ? b.shownCode : b.shownName, mono(10), C('#736b4e'))
      if (b.action && showPill) actionPill(g, R(xPill, cy - 8, Math.max(40, width(g, t('economy', b.action), mono(9, 700, 0.4)) + 16), 16), b.action)
      drawIn(g, R(xRate - 200, cy - 14, 200, 18), fin(b.rate) ? differs(b, 'Policy rate') + b.rate.toFixed(2) + '%' : '—', mono(15, 700), eco.cyan(), 'right')
      const ct = checkTip(b, 'Policy rate')
      if (ct) infos.current.push([R(xRate - 100, cy - 18, 100, 36), ct])
      drawIn(g, R(xRate - 200, cy + 3, 200, 12), rateSub(b), mono(9), C('#4b4633'), 'right')
      const nm = b.nextMeeting
      drawIn(g, R(xMeet, cy - 15, 200, 18), nm ? differs(b, 'Meeting') + shortDate(nm.decision) + (nm.verified ? '' : '*') : '—', mono(14), C('#c9c5b5'))
      if (differs(b, 'Meeting')) infos.current.push([R(xMeet, cy - 15, 110, 18), checkTip(b, 'Meeting')])
      if (nm) {
        daysPill(g, xMeet + 1, cy + 4, b)
        if (!nm.verified) infos.current.push([R(xMeet, cy - 15, 110, 18), notVerifiedTip(b)])
      }
      const o = b.nextOdds
      if (!b.priced || !o.valid) {
        for (const x of [xImpl, xCut, xHold, xHike]) drawIn(g, R(x - 100, cy - 10, 100, 20), '—', mono(14), C('#5e5b54'), 'right')
        if (showBias) pill(g, R(xBias - 62, cy - 8, 62, 16), t('economy', 'NO FEED'), C('#14130e'), C('#5e5b54'), false, 3)
        infos.current.push([R(xImpl - 100, r.y, xBias - xImpl + 100, r.h), b.pricingNote])
        return
      }
      drawIn(g, R(xImpl - 120, cy - 14, 120, 18), differs(b, 'Odds') + signedBp(b.impliedBp), mono(14, 700), (b.impliedBp ?? 0) >= 0 ? eco.cyan() : eco.red(), 'right')
      const wk = fin(b.impliedBp) && fin(b.impliedBpWeekAgo) ? b.impliedBp - b.impliedBpWeekAgo : NaN
      drawIn(g, R(xImpl - 120, cy + 3, 120, 12), t('economy', '%1 1w', Number.isFinite(wk) ? signedBp(wk) : '—'), mono(9), !Number.isFinite(wk) ? C('#4b4633') : wk >= 0 ? C('#3fc7b4') : eco.red(), 'right')
      drawIn(g, R(xCut - 120, cy - 10, 120, 20), ((o.cut ?? 0) * 100).toFixed(1) + '%', mono(14), eco.red(), 'right')
      drawIn(g, R(xHold - 120, cy - 10, 120, 20), ((o.hold ?? 0) * 100).toFixed(1) + '%', mono(14), C('#c9c7c0'), 'right')
      drawIn(g, R(xHike - 120, cy - 10, 120, 20), ((o.hike ?? 0) * 100).toFixed(1) + '%', mono(14, 700), eco.cyan(), 'right')
      const bt = trData(b.bias) + ' ' + b.biasPct
      const bw = width(g, bt, mono(9, 700, 0.5)) + 14
      if (showBias) biasPill(g, R(xBias - bw, cy - 8, bw, 16), b.bias, bt)
      infos.current.push([R(xImpl - 100, r.y, 100, r.h), b.pricingSource + (b.pricingNote ? '. ' + b.pricingNote : '') + checkedOdds(b)])
    })
  }

  function panelFrame(g: CanvasRenderingContext2D, r: Rect, title: string, info: string) {
    g.fillStyle = C('#080603'); g.fillRect(r.x, r.y, r.w, r.h)
    strokeRect(g, r, C('#2a2a14'))
    g.fillStyle = C('#1e1c10'); g.fillRect(r.x + 1, r.y + 32, r.w - 2, 1)
    const f = mono(10, 700, 0.4)
    const adv = text(g, r.x + 11, r.y + 20, title, f, C('#a39f98'))
    infoIcon(g, r.x + 11 + adv + 10, r.y + 17, info)
  }
  const noData = (g: CanvasRenderingContext2D, r: Rect, msg: string) => {
    const box = R(r.x + 40, r.y + 40, r.w - 80, r.h - 60)
    const f = mono(11)
    const lines = Math.max(1, Math.ceil(width(g, msg, f) / Math.max(1, box.w)))
    drawWrapped(g, R(box.x, box.y + box.h / 2 - (lines * 15) / 2, box.w, box.h), msg, f, C('#6a6961'), 'center')
  }
  const pricingMsg = (b: Bank | undefined) => (!b ? '—' : b.priced ? '' : b.pricingNote || t('economy', 'Loading futures…'))
  const yGrid = (g: CanvasRenderingContext2D, pl: Rect, lo: number, hi: number, step: number, lab: (v: number) => string, labelRight: number) => {
    for (let k = 0; ; ++k) {
      const v = lo + k * step
      if (v > hi + step * 1e-6 || k > 200) break
      const y = Math.round(bottom(pl) - ((v - lo) / (hi - lo)) * pl.h)
      g.fillStyle = C('#1f2012'); g.fillRect(pl.x, y, pl.w, 1)
      drawIn(g, R(labelRight - 80, y - 7, 80, 14), lab(v), mono(10), C('#6a6961'), 'right')
    }
  }

  function paintCurve(g: CanvasRenderingContext2D, r: Rect, G: Geo) {
    panelFrame(g, r, t('economy', 'IMPLIED INTEREST RATE CURVE'), t('economy', "Policy rate implied after each upcoming meeting: today's rate plus the cumulative implied change, computed by Deepwater from futures."))
    const b = bank, msg = pricingMsg(b)
    if (msg || !b) { noData(g, r, msg); return }
    const pl = R(r.x + 98, r.y + 65, r.w - 98 - 25, r.h - 100)
    const v = [b.rate ?? NaN, ...b.path.map((p) => p.rate ?? NaN)]
    const labs = [t('economy', 'Now'), ...b.path.map((p) => shortDate(p.meeting.decision))]
    const fv = v.filter(Number.isFinite)
    const lo = Math.min(...fv), hi = Math.max(...fv), step = 0.25
    const ylo = Math.floor((lo - 0.2) / step) * step, yhi = Math.ceil((hi + 0.12) / step) * step
    const Y = (x: number) => bottom(pl) - ((x - ylo) / (yhi - ylo)) * pl.h
    yGrid(g, pl, ylo, yhi, step, (x) => x.toFixed(3) + '%', r.x + 59)
    const n = v.length
    const pitch = (pl.w - 30) / Math.max(1, n - 1)
    const pts = v.map((x, i) => [pl.x + 21 + i * pitch, Y(x)] as [number, number])
    const line = new Path2D()
    line.moveTo(pts[0][0], pts[0][1])
    for (let i = 1; i < n; ++i) { const a = pts[i - 1], c = pts[i], dx = (c[0] - a[0]) / 3; line.bezierCurveTo(a[0] + dx, a[1], c[0] - dx, c[1], c[0], c[1]) }
    const fill = new Path2D(line)
    fill.lineTo(pts[n - 1][0], bottom(pl) + 16); fill.lineTo(pts[0][0], bottom(pl) + 16); fill.closePath()
    const gr = g.createLinearGradient(0, pl.y, 0, bottom(pl)); gr.addColorStop(0, C('#0d3131')); gr.addColorStop(1, C('#080d0b'))
    g.fillStyle = gr; g.fill(fill)
    g.strokeStyle = C('#4a5042'); g.lineWidth = 1; g.setLineDash([4, 3]); g.beginPath(); g.moveTo(pl.x, Y(b.rate ?? 0)); g.lineTo(right(pl), Y(b.rate ?? 0)); g.stroke(); g.setLineDash([])
    g.strokeStyle = C('#2cb1bf'); g.lineWidth = 1.6; g.stroke(line)
    const every = G.phone ? Math.max(2, Math.ceil(76 / Math.max(1, pitch))) : 2
    pts.forEach((p, i) => {
      g.beginPath(); g.ellipse(p[0], p[1], 2.8, 2.8, 0, 0, Math.PI * 2); g.fillStyle = C('#6fd5dc'); g.fill(); g.strokeStyle = C('#16595e'); g.lineWidth = 1.2; g.stroke()
      if (!G.phone || i % every === 0 || i === n - 1) drawIn(g, R(p[0] - 30, p[1] - 22, 60, 14), v[i].toFixed(2) + '%', mono(10), C('#8f8d87'), 'center')
      if (i % every === 0) drawIn(g, R(p[0] - 40, bottom(r) - 26, 80, 14), labs[i], mono(10), C('#6a6961'), 'center')
    })
    drawIn(g, R(pts[0][0] - 25, Y(b.rate ?? 0) + 3, 60, 14), t('economy', 'Current'), sans(11), C('#686962'))
  }

  function paintPoints(g: CanvasRenderingContext2D, r: Rect, G: Geo) {
    panelFrame(g, r, t('economy', 'IMPLIED POINTS'), t('economy', 'Implied change at each meeting, in basis points (computed by Deepwater from futures).'))
    const b = bank, msg = pricingMsg(b)
    if (msg || !b) { noData(g, r, msg); return }
    const pl = R(r.x + 60, r.y + 65, r.w - 80, r.h - 100)
    let lo = 0, hi = 0
    for (const p of b.path) { lo = Math.min(lo, p.bp ?? 0); hi = Math.max(hi, p.bp ?? 0) }
    const step = hi - lo > 60 ? 20 : hi - lo > 24 ? 10 : 5
    const ylo = Math.floor((lo - 2) / step) * step, yhi = Math.ceil((hi + 2) / step) * step
    const Y = (x: number) => bottom(pl) - ((x - ylo) / (yhi - ylo)) * pl.h
    yGrid(g, pl, ylo, yhi, step, (x) => x.toFixed(0) + ' bps', r.x + 51)
    g.fillStyle = C('#31291e'); g.fillRect(pl.x, Math.round(Y(0)), pl.w, 1)
    const n = b.path.length, pitch = pl.w / Math.max(1, n)
    const every = G.phone ? Math.max(2, Math.ceil(76 / Math.max(1, pitch))) : 2
    b.path.forEach((p, i) => {
      const v = p.bp ?? 0, cx = pl.x + (i + 0.5) * pitch, y0 = Y(0), y1 = Y(v)
      g.fillStyle = v >= 0 ? C('#19daf1') : C('#f46a5d'); g.fillRect(cx - 14.5, Math.min(y0, y1), 29, Math.max(1, Math.abs(y1 - y0)))
      drawIn(g, R(cx - 30, Math.min(y0, y1) - 17, 60, 14), signedBp(v), mono(10), C('#97948c'), 'center')
      if (i % every === 0) drawIn(g, R(cx - 40, bottom(r) - 26, 80, 14), shortDate(p.meeting.decision), mono(10), C('#6a6961'), 'center')
    })
  }

  function paintNext(g: CanvasRenderingContext2D, r: Rect, under: (r: Rect) => boolean) {
    panelFrame(g, r, t('economy', 'NEXT MEETING PROBABILITY'), t('economy', "Probability of each outcome at the next meeting versus today's rate (computed by Deepwater from futures, 25 bp steps)."))
    const b = bank, msg = pricingMsg(b)
    if (msg || !b) { noData(g, r, msg); cross.current = { x: NaN, target: NaN }; return }
    const pl = R(r.x + 56, r.y + 65, r.w - 78, r.h - 104)
    yGrid(g, pl, 0, 100, 20, (x) => x.toFixed(0) + '%', r.x + 48)
    const o = b.nextOdds, pitch = pl.w / 5
    let hov = -1
    if (under(R(pl.x, pl.y - 10, pl.w, pl.h + 30))) hov = Math.max(0, Math.min(4, Math.floor((mouse[0] - pl.x) / pitch)))
    for (let k = 0; k < 5; ++k) {
      const v = oddAt(o, k), cx = pl.x + (k + 0.5) * pitch, y = bottom(pl) - v * pl.h
      g.fillStyle = eco.outcome(k)
      if (v < 0.01) g.fillRect(cx - 23.5, bottom(pl) - 2, 47, 2); else g.fillRect(cx - 23.5, y, 47, bottom(pl) - y)
      drawIn(g, R(cx - 40, Math.min(y, bottom(pl) - 2) - 19, 80, 14), probText(v), mono(11), C('#b0aea8'), 'center')
      drawIn(g, R(cx - 50, bottom(pl) + 9, 100, 14), bucketName(k), mono(11), C('#7a7770'), 'center')
    }
    g.fillStyle = C('#3a1e14'); g.fillRect(pl.x, bottom(pl), pl.w, 1)
    if (hov >= 0) {
      const target = pl.x + (hov + 0.5) * pitch
      if (cross.current.target !== target) cross.current.target = target
      if (!Number.isFinite(cross.current.x)) cross.current.x = target
      g.strokeStyle = rgba(255, 255, 255, 200); g.lineWidth = 1; g.setLineDash([4, 3])
      g.beginPath(); g.moveTo(cross.current.x, pl.y); g.lineTo(cross.current.x, bottom(pl)); g.stroke(); g.setLineDash([])
      tooltip(g, mouse[0], mouse[1], bucketName(hov), [{ swatch: eco.outcome(hov), label: '', value: probText(oddAt(o, hov)) }], r, false, [25, 20])
    } else cross.current = { x: NaN, target: NaN }
    drawIn(g, R(r.x, bottom(r) - 14, r.w - 10, 12), elide(g, `${b.nextMeeting ? shortDate(b.nextMeeting.decision) : ''} · ${b.pricingSource.toUpperCase()}`, mono(8), r.w - 20), mono(8), C('#3e3b34'), 'right')
  }

  function paintOdds(g: CanvasRenderingContext2D, r: Rect, G: Geo, under: (r: Rect) => boolean) {
    panelFrame(g, r, t('economy', 'ODDS EVOLUTION (TERMINAL)'), t('economy', 'Outcome odds for the chosen meeting over the last month, recomputed from each futures close (hourly for the Fed).'))
    const b = bank, msg = pricingMsg(b)
    if (msg || !b) { noData(g, r, msg); keyRect.current = null; return }
    let x = r.x + 11, y = r.y + 42
    {
      const s = keyData ? t('economy', 'KEY DATA ON') : t('economy', 'KEY DATA OFF')
      const f = mono(9, 700, 0.4)
      const cr = R(x, y, width(g, s, f) + 32, 24)
      g.beginPath(); g.roundRect(cr.x + 0.5, cr.y + 0.5, cr.w - 1, cr.h - 1, 2); g.strokeStyle = keyData ? C('#e0a050') : C('#2a2418'); g.lineWidth = 1; g.stroke()
      g.strokeStyle = C('#e0a050')
      for (let k = 0; k < 3; ++k) { g.beginPath(); g.moveTo(cr.x + 10 + k * 3, bottom(cr) - 7); g.lineTo(cr.x + 10 + k * 3, bottom(cr) - 10 - k * 2); g.stroke() }
      drawIn(g, R(cr.x + 18, cr.y, cr.w - 18, cr.h), s, f, C('#e0a050'), 'center')
      keyRect.current = cr
      hot.current.push(cr)
      infos.current.push([cr, t('economy', 'Marks the policy decisions of the 8 central banks inside the window.')])
      x = right(cr) + 8
    }
    b.path.forEach((p, i) => {
      const s = chipDate(p.meeting.decision)
      const f = mono(9, 700, 0.3)
      const w = width(g, s, f) + 16
      if (x + w > right(r) - 10) { x = r.x + 11; y += 28 }
      const cr = R(x, y + 2, w, 20)
      const sel = i === chip
      g.beginPath(); g.roundRect(cr.x + 0.5, cr.y + 0.5, cr.w - 1, cr.h - 1, 10)
      if (sel) { g.fillStyle = C('#3a2e00'); g.fill() }
      g.strokeStyle = sel ? C('#c9a514') : C('#2a2418'); g.lineWidth = 1; g.stroke()
      drawIn(g, cr, s, f, sel ? C('#d1bf7b') : under(cr) ? C('#a9a7a0') : C('#6b6962'), 'center')
      chips.current.push(cr)
      x += w + 6
    })
    const top = y + 34
    let legendBottom = top
    const lf = mono(10)
    if (G.phone) {
      let lx = r.x + 24, ly = top + 6
      for (let k = 0; k <= 4; ++k) {
        const tw = width(g, bucketName(k), lf)
        if (lx + tw > right(r) - 10) { lx = r.x + 24; ly += 18 }
        text(g, lx, ly, bucketName(k), lf, C('#928d85'))
        g.beginPath(); g.ellipse(lx - 10, ly - 4, 3.2, 3.2, 0, 0, Math.PI * 2); g.fillStyle = C('#ffffff'); g.fill(); g.strokeStyle = eco.outcome(k); g.lineWidth = 2; g.stroke()
        lx += tw + 32
      }
      legendBottom = ly - 6
    } else {
      let lx = right(r) - 14
      for (let k = 4; k >= 0; --k) {
        lx -= width(g, bucketName(k), lf)
        text(g, lx, top + 6, bucketName(k), lf, C('#928d85'))
        g.beginPath(); g.ellipse(lx - 10, top + 2, 3.2, 3.2, 0, 0, Math.PI * 2); g.fillStyle = C('#ffffff'); g.fill(); g.strokeStyle = eco.outcome(k); g.lineWidth = 2; g.stroke()
        lx -= 32
      }
    }
    const pl = R(r.x + 56, legendBottom + 22, r.w - 76, bottom(r) - 34 - (legendBottom + 22))
    yGrid(g, pl, 0, 100, 20, (v) => v.toFixed(0) + '%', r.x + 48)
    g.strokeStyle = C('#5a2a20'); g.lineWidth = 1; g.setLineDash([4, 3]); g.beginPath(); g.moveTo(pl.x, pl.y + pl.h / 2); g.lineTo(right(pl), pl.y + pl.h / 2); g.stroke(); g.setLineDash([])
    const h = b.history.filter((s) => chip < s.meetings.length).map((s) => [Date.parse(s.t) / 1000, s.meetings[chip]] as [number, Odds])
    if (h.length < 2) {
      drawWrapped(g, R(pl.x, pl.y + pl.h / 2 - 8, pl.w, pl.h), b.historySource.includes('recorded') ? t('economy', "History builds up from this app's own hourly snapshots (none older yet).") : t('economy', 'Not enough history yet.'), mono(10), C('#6a6961'), 'center')
      return
    }
    const t0 = h[0][0], t1 = Math.max(t0 + 1, h[h.length - 1][0])
    const X = (tt: number) => pl.x + ((tt - t0) / (t1 - t0)) * pl.w
    const Yp = (v: number) => bottom(pl) - v * pl.h
    for (const k of [2, 3]) {
      g.beginPath(); g.moveTo(X(t0), bottom(pl))
      let prevY = NaN
      for (const [tt, o] of h) { const xx = X(tt); if (Number.isFinite(prevY)) g.lineTo(xx, prevY); g.lineTo(xx, Yp(oddAt(o, k))); prevY = Yp(oddAt(o, k)) }
      g.lineTo(X(t1), bottom(pl)); g.closePath()
      g.fillStyle = k === 2 ? rgba(196, 198, 199, 22) : rgba(0, 194, 189, 20); g.fill()
    }
    for (let k = 0; k < 5; ++k) {
      g.beginPath()
      let first = true, cy = 0
      for (const [tt, o] of h) {
        const px = X(tt), py = Yp(oddAt(o, k))
        if (first) { g.moveTo(px, py); first = false } else { g.lineTo(px, cy); g.lineTo(px, py) }
        cy = py
      }
      g.strokeStyle = k === 2 ? C('#c4c6c7') : k === 3 ? C('#1ab4ac') : eco.outcome(k); g.lineWidth = k === 2 || k === 3 ? 1.5 : 1.2; g.stroke()
    }
    if (keyData) {
      for (const bb of list) for (const m of bb.meetings) {
        const tt = Date.parse(m.decision.slice(0, 10) + 'T12:00:00Z') / 1000
        if (tt < t0 || tt > t1) continue
        const xx = X(tt)
        g.strokeStyle = C('#e0a050'); g.lineWidth = 1; g.setLineDash([2, 3]); g.beginPath(); g.moveTo(xx, pl.y); g.lineTo(xx, bottom(pl)); g.stroke(); g.setLineDash([])
        drawIn(g, R(xx - 20, pl.y - 12, 40, 10), bb.shownCode, mono(8, 700), C('#e0a050'), 'center')
      }
    }
    {
      const d0 = new Date(h[0][0] * 1000), d1 = new Date(h[h.length - 1][0] * 1000)
      const day0 = new Date(d0.getFullYear(), d0.getMonth(), d0.getDate()), day1 = new Date(d1.getFullYear(), d1.getMonth(), d1.getDate())
      const days = Math.max(1, Math.round((day1.getTime() - day0.getTime()) / 86400e3))
      const every = days > 60 ? 14 : days > 20 ? 4 : days > 8 ? 2 : 1
      let lastR = -1e9
      for (let d = new Date(day0.getFullYear(), day0.getMonth(), day0.getDate() + 1); d <= day1; d = new Date(d.getFullYear(), d.getMonth(), d.getDate() + 1)) {
        const doy = Math.round((d.getTime() - new Date(d.getFullYear(), 0, 1).getTime()) / 86400e3) + 1
        const dim = new Date(d.getFullYear(), d.getMonth() + 1, 0).getDate()
        if (d.getDate() !== 1 && (doy % every !== 0 || dim - d.getDate() < 2)) continue
        const xx = X(d.getTime() / 1000)
        const lab = d.getDate() === 1 ? qtDate(d, 'MMM') : String(d.getDate())
        if (xx - 15 < lastR) continue
        drawIn(g, R(xx - 20, bottom(pl) + 9, 40, 14), lab, mono(10), C('#6a6961'), 'center')
        lastR = xx + 15
      }
    }
    if (under(pl)) {
      let best = 0, bd = 1e9
      h.forEach(([tt], i) => { const dd = Math.abs(X(tt) - mouse[0]); if (dd < bd) { bd = dd; best = i } })
      const xx = X(h[best][0])
      g.strokeStyle = rgba(255, 255, 255, 190); g.lineWidth = 1; g.setLineDash([4, 3])
      g.beginPath(); g.moveTo(xx, pl.y); g.lineTo(xx, bottom(pl)); g.moveTo(pl.x, mouse[1]); g.lineTo(right(pl), mouse[1]); g.stroke(); g.setLineDash([])
      for (let k = 0; k < 5; ++k) {
        g.beginPath(); g.ellipse(xx, Yp(oddAt(h[best][1], k)), 3, 3, 0, 0, Math.PI * 2); g.fillStyle = C('#f5f2eb'); g.fill()
        g.strokeStyle = k === 2 ? C('#c4c6c7') : eco.outcome(k); g.lineWidth = 1.5; g.stroke()
      }
      const yv = (((bottom(pl) - mouse[1]) / pl.h) * 100).toFixed(1) + '%'
      const bf = sans(13)
      const yb = R(pl.x - 4 - width(g, yv, bf) - 12, mouse[1] - 11, width(g, yv, bf) + 12, 22)
      g.beginPath(); g.roundRect(yb.x, yb.y, yb.w, yb.h, 2); g.fillStyle = C('#3d3303'); g.fill()
      drawIn(g, yb, yv, bf, C('#ede6d4'), 'center')
      const xv = qtDate(new Date(h[best][0] * 1000), 'dd MMM yyyy, HH:mm')
      const xf = sans(12), xw = width(g, xv, xf) + 16
      const xb = R(Math.max(r.x + 2, Math.min(right(r) - xw - 2, xx - xw / 2)), bottom(pl) + 5, xw, 21)
      g.beginPath(); g.roundRect(xb.x, xb.y, xb.w, xb.h, 2); g.fillStyle = C('#3d3303'); g.fill()
      drawIn(g, xb, xv, xf, C('#ede6d4'), 'center')
      const rows: TipRow[] = []
      for (let k = 0; k < 5; ++k) rows.push({ swatch: k === 2 ? C('#c4c6c7') : eco.outcome(k), label: bucketName(k), value: (oddAt(h[best][1], k) * 100).toFixed(1) + '%' })
      tooltip(g, xx, mouse[1], xv, rows, r, false, [22, 22])
    }
  }

  function paintPoly(g: CanvasRenderingContext2D, r: Rect, title: string, G: Geo) {
    panelFrame(g, r, title, t('economy', "Polymarket's own odds, the reference's second source. Shown only when its API is reachable."))
    const m = G.phone ? R(r.x + 16, r.y + 70, r.w - 32, r.h - 110) : R(r.x + 60, r.y + 70, r.w - 120, r.h - 110)
    const cx = m.x + m.w / 2, cy = G.phone ? m.y + 24 : m.y + m.h / 2 - 40
    g.strokeStyle = C('#3a3010'); g.lineWidth = 1
    g.beginPath(); g.ellipse(cx, cy, 16, 16, 0, 0, Math.PI * 2); g.moveTo(cx - 7, cy - 7); g.lineTo(cx + 7, cy + 7); g.stroke()
    drawIn(g, R(m.x, cy + 26, m.w, 18), poly.data?.reachable ? t('economy', 'POLYMARKET MARKETS NOT WIRED') : t('economy', 'POLYMARKET UNREACHABLE'), mono(11, 700, 1), C('#8a877e'), 'center')
    drawWrapped(g, R(m.x, cy + 48, m.w, 60), poly.data?.status ?? t('economy', 'Not checked yet'), mono(10), C('#6a6961'), 'center')
  }

  const decDate = (d: string | null) => (d ? qtDate(d, t('economy', 'MMM d, yyyy')) : '')
  const voteText = (b: Bank, v: string) => (v ? v : b.id === 'ECB' ? t('economy', 'Not published') : '—')

  function commonCommHead(g: CanvasRenderingContext2D, G: Geo) {
    sectionHeading(g, G.L, G.commTop, G.L + G.W, t('economy', 'COMMITTEES & VOTES'))
  }

  function paintCommitteesPhone(g: CanvasRenderingContext2D, G: Geo, under: (r: Rect) => boolean) {
    const L = G.L, W = G.W
    commonCommHead(g, G)
    micro(g, L, G.commTop + 27, t('economy', 'POLICY COMMITTEES — CHAIRS, DECISIONS & VOTES'), C('#726f6a'), 9, 0.3)
    drawWrapped(g, R(L, G.commTop + 34, W, 30), t('economy', "From each bank's own official statement where it publishes one · otherwise read from its rate series"), sans(9), C('#4a4943'))
    const top = G.commTableTop, xR = L + W - 10
    let y = top + 26
    for (const b of list) y += G.commGroupH(b)
    const box = R(L, top, W, y - top)
    g.fillStyle = C('#0b0a03'); g.fillRect(box.x, top, box.w, 26)
    strokeRect(g, box, C('#38311e'))
    const hf = mono(9, 400, 0.8)
    drawIn(g, R(L + 9, top, 300, 26), t('economy', 'BANK · COMMITTEE'), hf, C('#6d6b62'))
    drawIn(g, R(xR - 200, top, 200, 26), t('economy', 'HEAD'), hf, C('#6d6b62'), 'right')
    y = top + 26
    const leftW = W * 0.56
    for (const b of list) {
      const n = Math.min(2, b.decisions.length), gh = G.commGroupH(b)
      const gr = R(L + 1, y, W - 2, gh)
      if (b.id === selected) { g.fillStyle = C('#332901'); g.fillRect(gr.x, gr.y, gr.w, gr.h) } else if (under(gr)) { g.fillStyle = C('#161204'); g.fillRect(gr.x, gr.y, gr.w, gr.h) }
      g.fillStyle = C('#292518'); g.fillRect(gr.x, y, gr.w, 1)
      const nf = sans(12, 600)
      text(g, L + 9, y + 20, elide(g, b.shownName, nf, leftW), nf, b.id === selected ? C('#e0ca76') : C('#e5dfcd'))
      text(g, L + 9, y + 37, elide(g, b.shownCommittee, sans(9), leftW), sans(9), C('#645c3b'))
      const rw = xR - L - leftW - 16
      drawIn(g, R(L + leftW + 16, y + 6, rw, 12), elide(g, trData(b.headTitle), mono(8), rw), mono(8), C('#918a6f'), 'right')
      drawIn(g, R(L + leftW + 16, y + 20, rw, 18), elide(g, b.head, nf, rw), nf, C('#e5dfcd'), 'right')
      if (n === 0) drawIn(g, R(L + 9, y + 50, W - 18, 26), t('economy', 'No decision read yet'), sans(12), C('#6a6961'))
      for (let i = 0; i < n; ++i) {
        const d = b.decisions[i], ry = y + 50 + i * 60
        g.fillStyle = C('#292518'); g.fillRect(L + 9, ry - 4, W - 18, 1)
        const ds = decDate(d.date)
        drawIn(g, R(L + 9, ry, 140, 22), ds, sans(12), C('#c9c5b5'))
        let vx = L + 9 + Math.max(110, width(g, ds, sans(12)) + 12)
        const vl = t('economy', 'VOTE'), vf = mono(8, 400, 0.8)
        drawIn(g, R(vx, ry, 100, 22), vl, vf, C('#6d6b62'))
        vx += width(g, vl, vf) + 6
        const lk = R(xR - 70, ry, 70, 22)
        drawIn(g, R(vx, ry, lk.x - vx - 4, 22), elide(g, voteText(b, d.vote), mono(12, 700), lk.x - vx - 4), mono(12, 700), C('#f5f2eb'))
        drawIn(g, lk, t('economy', 'Official ↗'), sans(11), under(lk) ? eco.amber() : C('#6e6440'), 'right')
        links.current.push([lk, d.url || b.officialUrl])
        const tr = R(L + 9, ry + 21, W - 18, 18)
        drawIn(g, tr, elide(g, d.text || '—', sans(12), tr.w), sans(12), C('#9a968d'))
        if (d.text) infos.current.push([tr, d.text])
        const dl = t('economy', 'DISSENT'), sr = R(L + 9, ry + 38, W - 18, 18)
        drawIn(g, sr, dl, vf, C('#6d6b62'))
        const dx = width(g, dl, vf) + 6
        drawIn(g, R(sr.x + dx, sr.y, sr.w - dx, sr.h), elide(g, d.dissent || '—', sans(11), sr.w - dx), sans(11), C('#888165'))
        if (d.dissent) infos.current.push([sr, d.dissent])
      }
      y += gh
    }
  }

  function paintCommittees(g: CanvasRenderingContext2D, G: Geo, under: (r: Rect) => boolean) {
    const L = G.L, W = G.W, s = G.S
    commonCommHead(g, G)
    micro(g, L, G.commTop + 27, t('economy', 'POLICY COMMITTEES — CHAIRS, DECISIONS & VOTES'), C('#726f6a'), 9, 3)
    drawIn(g, R(L, G.commTop + 18, W, 14), t('economy', "From each bank's own official statement where it publishes one · otherwise read from its rate series"), sans(9), C('#4a4943'), 'right')
    const top = G.commTop + 40
    let xH = L + 290 * s, xM = L + 403 * s, xD = L + 490 * s, xV = L + 820 * s, xS = L + 1025 * s
    const xR = L + W - 10
    if (s < 0.95) {
      xH = L + Math.max(290 * s, 200); xM = xH + 122; xD = xM + 104
      const rest = xR - 75 - xD
      xV = xD + rest * 0.46; xS = xV + Math.max(rest * 0.17, 80)
    }
    let y = top + 26
    for (const b of list) y += Math.max(2, Math.min(2, b.decisions.length)) * 38
    const box = R(L, top, W, y - top)
    g.fillStyle = C('#0b0a03'); g.fillRect(box.x, top, box.w, 26)
    strokeRect(g, box, C('#38311e'))
    const hf = mono(9, 400, 0.8)
    for (const [x, s2] of [[L + 9, t('economy', 'BANK · COMMITTEE')], [xH, t('economy', 'HEAD')], [xM, t('economy', 'MEETING')], [xD, t('economy', 'DECISION')], [xV, t('economy', 'VOTE')], [xS, t('economy', 'DISSENT')]] as [number, string][])
      drawIn(g, R(x, top, 300, 26), s2, hf, C('#6d6b62'))
    drawIn(g, R(xR - 100, top, 100, 26), t('economy', 'SOURCE'), hf, C('#6d6b62'), 'right')
    y = top + 26
    for (const b of list) {
      const n = Math.min(2, b.decisions.length), gh = Math.max(2, n) * 38
      const gr = R(L + 1, y, W - 2, gh)
      if (b.id === selected) { g.fillStyle = C('#332901'); g.fillRect(gr.x, gr.y, gr.w, gr.h) } else if (under(gr)) { g.fillStyle = C('#161204'); g.fillRect(gr.x, gr.y, gr.w, gr.h) }
      g.fillStyle = C('#292518'); g.fillRect(gr.x, y, gr.w, 1)
      text(g, L + 9, y + 20, b.shownName, sans(12, 600), b.id === selected ? C('#e0ca76') : C('#e5dfcd'))
      text(g, L + 9, y + 37, b.shownCommittee, sans(9), C('#645c3b'))
      drawWrapped(g, R(L + 9, y + 42, xH - L - 30, gh - 44), b.shownCommitteeNote, sans(9), C('#4a4530'))
      text(g, xH, y + 16, trData(b.headTitle), mono(8), C('#918a6f'))
      text(g, xH, y + 33, b.head, sans(12, 600), C('#e5dfcd'))
      if (n === 0) {
        text(g, xM, y + 22, '—', sans(12), C('#6a6961'))
        drawIn(g, R(xD, y + 8, xV - xD - 20, 30), t('economy', 'No decision read yet'), sans(12), C('#6a6961'))
      }
      for (let i = 0; i < n; ++i) {
        const d = b.decisions[i], ry = y + i * 38
        if (i > 0) { g.fillStyle = C('#292518'); g.fillRect(xM - 6, ry, right(gr) - xM + 6, 1) }
        drawIn(g, R(xM, ry, 120, 38), decDate(d.date), sans(12), C('#c9c5b5'))
        drawIn(g, R(xD, ry, xV - xD - 16, 38), elide(g, d.text || '—', sans(12), xV - xD - 16), sans(12), C('#9a968d'))
        if (d.text) infos.current.push([R(xD, ry, xV - xD - 16, 38), d.text])
        const vote = voteText(b, d.vote)
        drawIn(g, R(xV, ry, 200, 38), vote, mono(12, 700), C('#f5f2eb'))
        if (d.unanimous && d.vote !== t('economy', 'Unanimous')) drawIn(g, R(xV + width(g, vote, mono(12, 700)) + 6, ry, 120, 38), t('economy', 'unanimous'), mono(11), C('#797255'))
        drawIn(g, R(xS, ry, xR - xS - 80, 38), elide(g, d.dissent || '—', sans(11), xR - xS - 80), sans(11), C('#888165'))
        if (d.dissent) infos.current.push([R(xS, ry, xR - xS - 80, 38), d.dissent])
        const lk = R(xR - 70, ry, 70, 38)
        drawIn(g, lk, t('economy', 'Official ↗'), sans(11), under(lk) ? eco.amber() : C('#6e6440'), 'right')
        links.current.push([lk, d.url || b.officialUrl])
      }
      y += gh
    }
  }

  // ---------------------------------------------------------------------------------------------- input
  const local = (e: React.MouseEvent) => { const b = (e.currentTarget as HTMLElement).getBoundingClientRect(); return [e.clientX - b.left, e.clientY - b.top] as [number, number] }
  const hotAt = (x: number, y: number) => hot.current.some((r) => inside(r, x, y))
  const onMove = (e: React.MouseEvent) => {
    const [x, y] = local(e)
    let hand = false
    for (let i = 0; i < 8; ++i) hand ||= inside(geo.rowRect(i), x, y)
    for (const r of chips.current) hand ||= inside(r, x, y)
    for (const [r] of links.current) hand ||= inside(r, x, y)
    hand ||= inside(keyRect.current, x, y)
    ;(e.currentTarget as HTMLElement).style.cursor = hand ? 'pointer' : 'default'
    let tipText = ''
    for (const [r, s] of infos.current) if (inside(r, x, y)) tipText = s
    setTip(tipText ? { x: e.clientX, y: e.clientY, text: tipText } : null)
    if (hotAt(mouse[0], mouse[1]) || hotAt(x, y)) setMouse([x, y])
  }
  const onDown = (e: React.MouseEvent) => {
    if (e.button !== 0) return
    const [x, y] = local(e)
    for (let i = 0; i < list.length; ++i) if (inside(geo.rowRect(i), x, y)) { setSelected(list[i].id); setChip(0); return }
    for (let i = 0; i < chips.current.length; ++i) if (inside(chips.current[i], x, y)) { setChip(i); return }
    if (inside(keyRect.current, x, y)) { setKeyData(!keyData); return }
    for (const [r, u] of links.current) if (inside(r, x, y) && u) { openWebLink(u); return }
  }

  // ---------------------------------------------------------------------------------------------- frame (RatesPage)
  const icons = [t('economy', 'Sources: NY Fed, ECB, BoE, BoC, SNB, BIS, CME via Yahoo, Montréal Exchange, JPX, Eurex, Fed/BoE statements'),
    t('economy', 'Pinning panels is not available on this page'), t('economy', 'Layout lock is not available on this page'), t('economy', 'Collapse / expand the panel'),
    t('economy', 'Floating panels are not available on this page'), t('economy', 'Closing the panel is not available on this page')]
  const PW = size.pw
  const iconRect = (i: number) => R(PW - 124 + i * 19, 18, 16, 16)
  const frameRef = useCanvas((g, w, h) => {
    g.fillStyle = C('#040200'); g.fillRect(0, 0, w, h)
    g.strokeStyle = C('#241f12'); g.lineWidth = 1; g.strokeRect(10.5, 10.5, w - 21, h - 10)
    g.fillStyle = C('#181205'); g.fillRect(11, 11, w - 22, 33)
    g.fillStyle = C('#676150'); g.fillRect(11, 43, w - 22, 1)
    g.fillStyle = C('#c5a925')
    for (let r = 0; r < 3; ++r) for (let c = 0; c < 2; ++c) { g.beginPath(); g.ellipse(21 + c * 3.5, 23 + r * 3.5, 1, 1, 0, 0, Math.PI * 2); g.fill() }
    text(g, 33, 31, t('economy', 'INTEREST RATE PROBABILITY'), mono(12, 700, 1.5), C('#e8c547'))
    for (let i = 0; i < 6; ++i) {
      const r = iconRect(i), cx = r.x + r.w / 2, cy = r.y + r.h / 2
      g.strokeStyle = i === hoverIcon ? C('#c5a925') : C('#777368'); g.lineWidth = 1.1
      const ln = (a: number, b: number, c2: number, d: number) => { g.beginPath(); g.moveTo(cx + a, cy + b); g.lineTo(cx + c2, cy + d); g.stroke() }
      switch (i) {
        case 0: g.beginPath(); g.ellipse(cx, cy, 3.2, 3.2, 0, 0, Math.PI * 2); g.stroke(); for (let k = 0; k < 8; ++k) { const a = (k * Math.PI) / 4; ln(Math.cos(a) * 3.8, Math.sin(a) * 3.8, Math.cos(a) * 5.2, Math.sin(a) * 5.2) } break
        case 1: ln(-3, -5, 3, -5); ln(-2, -5, -2, 0); ln(2, -5, 2, 0); ln(-4, 0, 4, 0); ln(0, 0, 0, 5); break
        case 2: g.strokeRect(cx - 4, cy - 1, 8, 6); g.beginPath(); g.ellipse(cx, cy - 2, 2.6, 4, 0, Math.PI, 2 * Math.PI); g.stroke(); break
        case 3: ln(-4, collapsed ? 2 : -2, 0, collapsed ? -2 : 2); ln(0, collapsed ? -2 : 2, 4, collapsed ? 2 : -2); break
        case 4: ln(-4, 4, 4, -4); ln(1, -4, 4, -4); ln(4, -4, 4, -1); ln(-4, 1, -4, 4); ln(-4, 4, -1, 4); break
        default: ln(-4, -4, 4, 4); ln(4, -4, -4, 4)
      }
    }
  }, [PW, hoverIcon, collapsed])
  // fingers (Qt: the touch's mouse events): a vertical swipe scrolls the page, a sideways drag slides the charts'
  // crosshairs, a tap picks
  useFingerMouse(ref, { pan: 'y' })
  useFingerMouse(frameRef)
  const iconAt = (x: number, y: number) => { for (let i = 0; i < 6; ++i) { const r = iconRect(i); if (inside(R(r.x - 2, r.y - 2, r.w + 4, r.h + 4), x, y)) return i } return -1 }

  return (
    <div className="eco-page rates-page" ref={root}>
      <canvas ref={frameRef} className="rates-frame-canvas"
        onMouseMove={(e) => { const [x, y] = local(e); const h = iconAt(x, y); if (h !== hoverIcon) setHoverIcon(h); setTip(h >= 0 ? { x: e.clientX, y: e.clientY, text: icons[h] } : null); (e.currentTarget as HTMLElement).style.cursor = h === 3 ? 'pointer' : 'default' }}
        onMouseLeave={() => { setHoverIcon(-1); setTip(null) }}
        onMouseDown={(e) => { const [x, y] = local(e); if (iconAt(x, y) === 3) setCollapsed(!collapsed) }} />
      <div className="rates-scroll" ref={scroller} style={{ visibility: collapsed ? 'hidden' : 'visible' }}>
        <canvas ref={ref} style={{ display: 'block', width: size.w, height: geo.contentHeight }}
          onMouseMove={onMove} onMouseDown={onDown}
          onMouseLeave={() => { if (hook('DW_RATES_HOVER')) return; setMouse([-1, -1]); setTip(null) }} />
      </div>
      {tip && <TipBox x={tip.x} y={tip.y}>{tip.text}</TipBox>}
    </div>
  )
}
