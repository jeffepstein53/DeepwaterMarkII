// Account › Risk Calculator (the Qt app's RiskCalculatorPage): a position-sizing desk. Instrument, balance, risk per
// trade (% or money), entry, stop, take profit → lot size, units, stop distance, risk, reward, the trade map and the
// risk / reward ratio. Levels are prefilled from the live price (dw-market quotes) and stay the user's to change.
// Test hooks: DW_RC_OPEN=1 (the list open), DW_RC_UNIT=cash|pct, DW_RC_LEVELS=entry,stop,tp, DW_RC_SCROLL=<px>.
import { useEffect, useMemo, useRef, useState } from 'react'
import { t } from '../../../core/i18n'
import { num } from '../../../core/format'
import { get as getSetting, set as setSetting } from '../../../core/settings'
import { hook, useEvent, useInterval } from '../../../core/page'
import { useQuotes, instruments, type Instrument } from '../../../core/quotes'
import { alpha, mix, isDark, onAccent, useThemeRevision } from '../../../core/theme'
import { useCanvas } from '../../../core/canvas'
import { useFingerScroll } from '../../../core/touch'
import * as api from '../../../api/account'
import { PaintPanel } from '../PaintPanel'
import { acctVars, useSize } from '../ui'
import { parseNumber, fxRate, fxSymbolsFor, findInstrument } from '../fx'
import {
  c, M, mono, chart, cond, condW, setFont, textW, text, textIn, elide, rect, A, ccySymbol, trimNum, unitLabel, tagLabel, roundRect,
  wrapHeight, compact, drawLine, type Font, type R,
} from '../kit'
import { useLinked } from '../../../widgets/links'

const TITLE_H = 37
let mctx: CanvasRenderingContext2D | null = null
const g0 = () => (mctx ??= document.createElement('canvas').getContext('2d')!)
const fmtNum = (v: number, d: number) => (Number.isFinite(v) ? num(v, d) : '—')
const fixed = (v: number, d: number) => v.toFixed(Math.max(0, d))

interface Calc {
  ok: boolean; longSide: boolean; hasTp: boolean; tpWrong: boolean; belowMinLot: boolean; error: string
  balance: number; riskAmt: number; riskPct: number; targetPct: number; stopDist: number; units: number; lots: number; reward: number; rr: number
  rate: number; entry: number; stop: number; tp: number
}

/** Soft glow behind big numbers (the Qt app's glowText: a blurred copy of the text). */
function glowText(g: CanvasRenderingContext2D, x: number, y: number, s: string, f: Font, col: string, radius: number, a: number) {
  if (!isDark()) a = a / 3
  g.save()
  setFont(g, f)
  g.shadowColor = alpha(col, a)
  g.shadowBlur = radius * 1.4
  g.fillStyle = alpha(col, a)
  text(g, x, y, s)
  g.restore()
}

function Picker({ items, symbol, open, setOpen, onPick, box, compactMode }: {
  items: api.PickerItem[]; symbol: string; open: boolean; setOpen: (b: boolean) => void; onPick: (s: string) => void; box: R; compactMode: boolean
}) {
  const comboH = compactMode ? 38 : 31, searchH = compactMode ? 34 : 25, pitch = compactMode ? 36 : 25.5
  const [q, setQ] = useState('')
  const [scroll, setScroll] = useState(0)
  const [hover, setHover] = useState(-1)
  const search = useRef<HTMLInputElement>(null)
  const list = useMemo(() => {
    const s = q.trim().toLowerCase()
    return s ? items.filter((it) => it.display.toLowerCase().includes(s) || it.symbol.toLowerCase().includes(s) || it.tag.toLowerCase().includes(s)) : items
  }, [items, q])
  const display = items.find((i) => i.symbol === symbol)?.display ?? symbol
  const listTop = comboH + 2 + 7 + searchH + 3
  const listH = Math.max(0, box.h - listTop - 6)
  const maxScroll = Math.max(0, list.length * pitch - listH)
  useEffect(() => {
    if (!open) return
    setQ('')
    const idx = Math.max(0, items.findIndex((i) => i.symbol === symbol))
    setScroll(idx < 7 ? 0 : Math.max(0, idx * pitch - pitch * 3))
    setTimeout(() => search.current?.focus(), 0)
  }, [open])
  const combo = useCanvas((g, w, h) => {
    const k = c()
    roundRect(g, rect(0.5, 0.5, w - 1, comboH - 1), 2); g.fillStyle = M('#060502'); g.fill(); g.strokeStyle = M('#1b170d'); g.lineWidth = 1; g.stroke()
    setFont(g, condW(14, 500)); g.fillStyle = M('#ece8de'); textIn(g, rect(9, 0, w - 39, comboH), A.V | A.L, display)
    g.strokeStyle = M('#ece8de'); g.lineWidth = 1.2; g.lineCap = 'round'
    const cx = w - 15, cy = comboH / 2, d = open ? -1 : 1
    g.beginPath(); g.moveTo(cx - 3, cy - 1.5 * d); g.lineTo(cx, cy + 1.5 * d); g.lineTo(cx + 3, cy - 1.5 * d); g.stroke()
    if (open) {
      g.strokeStyle = M('#4a4224'); g.fillStyle = M('#060502')
      g.fillRect(0.5, comboH + 2.5, w - 1, h - comboH - 3); g.strokeRect(0.5, comboH + 2.5, w - 1, h - comboH - 3)
      g.strokeStyle = M('#857f67'); g.lineWidth = 2; g.lineCap = 'butt'
      drawLine(g, w - 7, h - 7, w - 15, h - 7); drawLine(g, w - 7, h - 6, w - 7, h - 15)
      g.fillStyle = M('#857f67'); g.fillRect(6, comboH + 9, 9, 2); g.fillRect(6, comboH + 9, 2, 9)
    }
    void k
  }, [display, open, box.w, box.h, comboH])
  // a finger drags the list (QScroller: kinetic, a tap still picks the row); the mouse keeps the wheel
  const scrollNow = useRef(0)
  scrollNow.current = scroll
  const maxNow = useRef(0)
  maxNow.current = maxScroll
  const listRef = useCanvas((g, w, h) => {
    g.save(); g.beginPath(); g.rect(0, 0, w, h); g.clip()
    const first = Math.max(0, Math.floor(scroll / pitch))
    for (let i = first; i < list.length; i++) {
      const top = i * pitch - scroll
      if (top > h) break
      const row = rect(0, top, w, pitch - 1.5)
      const cur = list[i].symbol === symbol, hov = i === hover
      if (hov) { roundRect(g, row, 3); g.fillStyle = M('#433603'); g.fill() } else if (cur) { roundRect(g, row, 3); g.fillStyle = M('#29251d'); g.fill() }
      setFont(g, condW(13, 500)); g.fillStyle = hov ? M('#f0d040') : cur ? M('#e6c200') : M('#d6d0c0')
      textIn(g, rect(7, row.y, row.w - 7, row.h), A.V | A.L, list[i].display)
      setFont(g, mono(8)); g.fillStyle = M('#3a3630'); textIn(g, rect(0, row.y, row.w - 6, row.h), A.V | A.R, tagLabel(list[i].tag))
    }
    g.restore()
  }, [list, scroll, hover, symbol, pitch])
  useFingerScroll(listRef, { get: () => scrollNow.current, max: () => maxNow.current, set: (v) => { scrollNow.current = v; setScroll(v) } }, [open])
  return (
    <div style={{ position: 'absolute', left: box.x, top: box.y, width: box.w, height: box.h }}>
      <canvas ref={combo} style={{ position: 'absolute', left: 0, top: 0, width: box.w, height: box.h, cursor: 'pointer' }}
        onMouseDown={(e) => { const b = e.currentTarget.getBoundingClientRect(); if (e.clientY - b.top < comboH + 1) setOpen(!open) }} />
      {open ? <>
        <input ref={search} className="rc-search" placeholder={t('account', 'Search…')} value={q}
          onChange={(e) => { setQ(e.target.value); setScroll(0) }}
          onKeyDown={(e) => {
            if (e.key === 'Escape') { e.stopPropagation(); setOpen(false) }
            if (e.key === 'Enter' && list.length) { onPick(list[0].symbol); setOpen(false) }
          }}
          style={{ left: 6, top: comboH + 2 + 7, width: box.w - 12, height: searchH }} />
        {/* the list's top-left bracket sits over the search field's corner */}
        <div style={{ position: 'absolute', left: 6, top: comboH + 9, width: 9, height: 2, background: M('#857f67'), pointerEvents: 'none' }} />
        <div style={{ position: 'absolute', left: 6, top: comboH + 9, width: 2, height: 9, background: M('#857f67'), pointerEvents: 'none' }} />
        <svg style={{ position: 'absolute', left: 11, top: comboH + 2 + 7 + 6, pointerEvents: 'none' }} width="14" height="14">
          <circle cx="5.5" cy="6" r="3.3" fill="none" stroke={c().faint} strokeWidth="1.1" /><line x1="8" y1="8.6" x2="10.2" y2="10.8" stroke={c().faint} strokeWidth="1.1" />
        </svg>
        <canvas ref={listRef} style={{ position: 'absolute', left: 6, top: listTop, width: box.w - 12, height: listH, cursor: 'pointer' }}
          onWheel={(e) => setScroll((s) => Math.max(0, Math.min(maxScroll, s + (e.deltaMode === 1 ? e.deltaY * pitch : e.deltaY))))}
          onMouseMove={(e) => { const b = e.currentTarget.getBoundingClientRect(); const i = Math.floor((e.clientY - b.top + scroll) / pitch); setHover(i < list.length ? i : -1) }}
          onMouseLeave={() => setHover(-1)}
          onMouseDown={(e) => { const b = e.currentTarget.getBoundingClientRect(); const i = Math.floor((e.clientY - b.top + scroll) / pitch); if (i >= 0 && i < list.length) { onPick(list[i].symbol); setOpen(false) } }} />
      </> : null}
    </div>
  )
}

export default function RiskCalculatorPage() {
  useThemeRevision()
  const root = useRef<HTMLDivElement>(null)
  const scroller = useRef<HTMLDivElement>(null)
  const { w: W, h: H } = useSize(root)
  const [cat, setCat] = useState<{ list: Instrument[]; specs: Record<string, api.Spec>; items: api.PickerItem[] } | null>(null)
  useEffect(() => {
    Promise.all([instruments(), api.pickerItems()]).then(async ([list, items]) => setCat({ list, items, specs: await api.specs(list.map((i) => i.symbol)) })).catch(console.error)
  }, [])
  const [ccy, setCcy] = useState('USD')
  const loadCcy = () => api.list().then((l) => { const a = l.find((x) => x.current); setCcy(a && a.currency ? a.currency : 'USD') }).catch(() => {})
  useEffect(() => { loadCcy() }, [])
  useEvent('account', loadCcy)   // the account currency follows the Track Record's selected account (A13)
  const [symbol, setSymbol] = useState(() => getSetting<string>('account.risk.instrument', 'EURUSD'))
  const [cash, setCash] = useState(() => (hook('DW_RC_UNIT') ? hook('DW_RC_UNIT') === 'cash' : getSetting<string>('account.risk.unit', '') === 'cash'))
  const [balance, setBalance] = useState(() => getSetting<string>('account.risk.balance', ''))
  const [risk, setRisk] = useState(() => getSetting<string>('account.risk.risk', '1'))
  const levelsHook = hook('DW_RC_LEVELS')?.split(',')
  const [entry, setEntry] = useState(levelsHook?.length === 3 ? levelsHook[0] : '')
  const [stop, setStop] = useState(levelsHook?.length === 3 ? levelsHook[1] : '')
  const [tp, setTp] = useState(levelsHook?.length === 3 ? levelsHook[2] : '')
  const touched = useRef(levelsHook?.length === 3)
  const prefilled = useRef(levelsHook?.length === 3)
  const [open, setOpen] = useState(hook('DW_RC_OPEN') === '1')
  const [toggleFocus, setToggleFocus] = useState(false)
  useEffect(() => {   // the toggle's focus glow goes with a click elsewhere (its own click sets it again)
    const f = () => setToggleFocus(false)
    window.addEventListener('mousedown', f, true)
    return () => window.removeEventListener('mousedown', f, true)
  }, [])
  // title dot pulse and block cursor blink: the title canvas alone is painted again (the page is not rendered again)
  const tick = useRef(0)
  useInterval(() => { tick.current++; titleRef.repaint() }, 100)
  // the balance defaults to the selected account's when nothing was typed yet
  useEffect(() => {
    if (balance) return
    api.list().then((l) => { const a = l.find((x) => x.current); setBalance(a && a.balance > 0 ? a.balance.toFixed(0) : '10000') }).catch(() => setBalance('10000'))
  }, [])
  useEffect(() => { const sc = hook('DW_RC_SCROLL'); if (sc) setTimeout(() => { if (scroller.current) scroller.current.scrollTop = Number(sc) }, 900) }, [])
  const sym = cat && findInstrument(cat.list, symbol) ? findInstrument(cat.list, symbol)!.symbol : 'EURUSD'
  const sp: api.Spec = cat?.specs[sym] ?? { app: sym, display: sym, tag: 'FX', contract: 100000, unit: 'units', priceUnit: 1, pip: 0.0001, decimals: 5, quoteCcy: 'USD' }
  const need = useMemo(() => (cat ? [sym, ...fxSymbolsFor(cat.list, sp.quoteCcy, ccy)] : [sym]), [cat, sym, sp.quoteCcy, ccy])
  const quotes = useQuotes(need)
  const q = quotes.get(sym)
  // levels prefilled from the live price: FX 50 pips, others 0.5% rounded to a readable step; target at twice the stop
  useEffect(() => {
    // not before the instruments are read: until then `sym` stands in as EURUSD (its price would fill the levels)
    if (prefilled.current || touched.current || !cat || !q || q.price == null) return
    const dec = sp.decimals
    let dist: number
    if (sp.tag === 'FX') dist = sp.pip * 50
    else { const raw = q.price * 0.005; const mag = Math.pow(10, Math.floor(Math.log10(raw))); dist = Math.round(raw / mag * 2) / 2 * mag }
    setEntry(fixed(q.price, dec)); setStop(fixed(q.price - dist, dec)); setTp(fixed(q.price + 2 * dist, dec))
    prefilled.current = true
  }, [q?.price, sym, !!cat])
  const pick = (s: string) => {
    setSymbol(s); setSetting('account.risk.instrument', s)
    touched.current = false; prefilled.current = false
    setEntry(''); setStop(''); setTp('')
  }
  // on a custom tab, shared with the widgets linked to it by instrument (widgets/links.ts): one of its list (any while the list loads: it falls back to EURUSD if unknown)
  const [, pickLinked] = useLinked('instrument', [symbol, pick], (v) => (!cat ? v : findInstrument(cat.list, v)?.symbol ?? null))
  const rate = cat ? fxRate(cat.list, quotes, sp.quoteCcy, ccy) : NaN
  const m = useMemo<Calc>(() => {
    const numOf = (s: string) => (s.trim() ? parseNumber(s, true) : NaN)
    const c0: Calc = { ok: false, longSide: true, hasTp: false, tpWrong: false, belowMinLot: false, error: '', balance: NaN, riskAmt: NaN, riskPct: NaN, targetPct: NaN,
      stopDist: NaN, units: NaN, lots: NaN, reward: NaN, rr: NaN, rate: NaN, entry: NaN, stop: NaN, tp: NaN }
    c0.balance = numOf(balance)
    const rk = numOf(risk)
    c0.entry = numOf(entry); c0.stop = numOf(stop); c0.tp = numOf(tp)
    c0.hasTp = Number.isFinite(c0.tp)
    const err: string[] = []
    if (!Number.isFinite(c0.balance) || c0.balance <= 0) err.push(t('account', 'Account balance must be a positive number.'))
    if (!Number.isFinite(rk) || rk <= 0) err.push(t('account', 'Risk per trade must be a positive number.'))
    if (Number.isFinite(c0.balance) && Number.isFinite(rk)) {
      c0.riskAmt = cash ? rk : c0.balance * rk / 100
      c0.riskPct = c0.balance > 0 ? c0.riskAmt / c0.balance * 100 : NaN
    }
    if (Number.isFinite(c0.entry) && Number.isFinite(c0.stop)) {
      c0.stopDist = Math.abs(c0.entry - c0.stop)
      c0.longSide = c0.stop < c0.entry
      if (c0.stopDist === 0) err.push(t('account', 'The stop loss must differ from the entry price.'))
      if (c0.hasTp) c0.tpWrong = c0.longSide ? c0.tp <= c0.entry : c0.tp >= c0.entry
    } else if (entry || stop) err.push(t('account', 'Enter an entry price and a stop loss.'))
    c0.rate = rate
    if (!Number.isFinite(c0.rate)) err.push(t('account', 'Waiting for the live %1→%2 rate.', sp.quoteCcy, ccy))
    if (!err.length && Number.isFinite(c0.riskAmt) && c0.stopDist > 0) {
      // the size is rounded DOWN to the 0.01 lot step (A3); below the 0.01 minimum lot the page shows it and its real risk in red
      const step = 0.01, minLot = 0.01
      const perLot = c0.stopDist * c0.rate * sp.contract * sp.priceUnit
      const raw = c0.riskAmt / perLot
      c0.targetPct = c0.riskPct
      c0.lots = Math.floor(raw / step + 1e-9) * step
      c0.belowMinLot = c0.lots < minLot - 1e-12
      if (c0.belowMinLot) c0.lots = minLot
      c0.units = c0.lots * sp.contract
      c0.riskAmt = c0.lots * perLot
      c0.riskPct = c0.balance > 0 ? c0.riskAmt / c0.balance * 100 : NaN
      if (c0.hasTp && !c0.tpWrong) { c0.rr = Math.abs(c0.tp - c0.entry) / c0.stopDist; c0.reward = c0.units * Math.abs(c0.tp - c0.entry) * c0.rate * sp.priceUnit }
      c0.ok = true
    }
    if (c0.hasTp && c0.tpWrong) err.push(t('account', 'The take profit is on the stop\'s side of the entry.'))
    c0.error = err.join('\n')
    return c0
  }, [balance, risk, entry, stop, tp, cash, rate, sp, ccy])

  const footText = () => {
    const conv = sp.quoteCcy === ccy ? t('account', 'converted from %1 into %2 at the live rate (no conversion needed)', sp.quoteCcy, ccy)
      : t('account', 'converted from %1 into %2 at the live rate (%3)', sp.quoteCcy, ccy, Number.isFinite(m.rate) ? `1 ${sp.quoteCcy} = ${num(m.rate, 5)} ${ccy}` : t('account', 'waiting for it'))
    return t('account', 'Account in %1 · position size = risk ÷ stop distance in %2, %3 · 1 lot = %4 %5 · levels prefilled from the live price, yours to change.',
      ccy, sp.display, conv, num(sp.contract, 0), unitLabel(sp.unit))
  }

  // ---------------------------------------------------------------- layout
  const phone = compact(W)
  const VH = Math.max(0, H - TITLE_H)
  const L = useMemo(() => {
    const pickerH = (listH: number) => (open ? (phone ? 38 : 31) + 2 + listH : phone ? 38 : 31)
    if (phone) {
      const x = 14, w = W - 28, fx = 13, fw = w - 26
      const ph = pickerH(36 * 8 + 18)
      let y = 56 + ph + 31
      const yBalance = y; y += 69
      const yRisk = y; y += 69
      const yEntry = y; y += 69
      const yStop = y; y += 68
      const yTp = y
      const errH = m.error ? Math.min(60, Math.ceil(wrapHeight(g0(), cond(13, false), m.error, w - 26))) + 14 : 0
      const leftH = yTp + 39 + errH + 15
      let ry = 14 + leftH + 14
      const pos = rect(x, ry, w, 206); ry += 220
      const riskC = rect(x, ry, w, 108); ry += 122
      const rewardC = rect(x, ry, w, 108); ry += 122
      const map = rect(x, ry, w, 140); ry += 154
      const rr = rect(x, ry, w, 290); ry += 304
      const footH = Math.ceil(wrapHeight(g0(), cond(10, false), footText(), w)) + 2
      const foot = rect(x, ry, w, footH); ry += footH + 14
      return { left: rect(x, 14, w, leftH), picker: rect(fx, 56, fw, ph), balance: rect(fx, yBalance, fw, 38), risk: rect(fx, yRisk, fw - 82, 38),
        toggle: rect(fx + fw - 77, yRisk + 1, 77, 37), entry: rect(fx, yEntry, fw, 38), stop: rect(fx, yStop, fw, 38), tp: rect(fx, yTp, fw, 39),
        pos, riskC, rewardC, map, rr, foot, contentH: ry, ox: 0 }
    }
    const cw = Math.min(W, 2400), ox = Math.floor((W - cw) / 2)
    const leftW = Math.max(407, Math.min(520, Math.floor(cw * 0.2545)))
    const fx = 13, fw = leftW - 26
    const ph = pickerH(232)
    let y = 56 + ph + 31
    const yBalance = y; y += 69
    const yRisk = y; y += 69
    const yEntry = y; y += 69
    const yStop = y; y += 68
    const yTp = y
    const leftNeed = 14 + yTp + 39 + 80 + 15
    const rx = ox + 14 + leftW + 11, rw = ox + cw - 14 - rx
    const footH = Math.ceil(wrapHeight(g0(), cond(10, false), footText(), rw)) + 2
    const gap = VH < 744 ? 14 : 22
    const rightFixed = 14 + 141 + 108 + 140 + 3 * gap
    const contentH = Math.max(VH, leftNeed, rightFixed + 300 + gap + footH + 10)
    let ry = 14
    const pos = rect(rx, ry, rw, 141); ry += 141 + gap
    const half = Math.floor((rw - 12) / 2)
    const riskC = rect(rx, ry, half, 108), rewardC = rect(rx + half + 12, ry, rw - half - 12, 108); ry += 108 + gap
    const map = rect(rx, ry, rw, 140); ry += 140 + gap
    const rrH = Math.max(300, contentH - Math.max(footH + 12, 46) - ry)
    const rr = rect(rx, ry, rw, rrH)
    const foot = rect(rx, ry + rrH + 18, rw, footH)
    return { left: rect(ox + 14, 14, leftW, contentH - 29), picker: rect(fx, 56, fw, ph), balance: rect(fx, yBalance, fw, 38), risk: rect(fx, yRisk, fw - 53, 38),
      toggle: rect(fx + fw - 49, yRisk + 1, 47, 37), entry: rect(fx, yEntry, fw, 38), stop: rect(fx, yStop, fw, 38), tp: rect(fx, yTp, fw, 39),
      pos, riskC, rewardC, map, rr, foot, contentH, ox }
  }, [W, VH, open, phone, m.error, sp, ccy, m.rate])

  const k = c()
  const titleRef = useCanvas((g, w) => {
    const gr = g.createLinearGradient(0, 0, 0, TITLE_H); gr.addColorStop(0, M('#0f0a02')); gr.addColorStop(1, M('#0a0702'))
    g.fillStyle = gr; g.fillRect(0, 0, w, TITLE_H - 1)
    g.fillStyle = M('#463d17'); g.fillRect(0, TITLE_H - 1, w, 1)
    // calculator glyph
    roundRect(g, rect(15.5, 11.5, 9, 12), 1); g.strokeStyle = M('#4d4201'); g.lineWidth = 1; g.stroke()
    g.fillStyle = M('#4d4201'); g.fillRect(17, 13, 6, 3)
    for (let i = 0; i < 2; i++) for (let j = 0; j < 3; j++) g.fillRect(17 + i * 4, 17.5 + j * 2, 2, 1.2)
    const ph = (tick.current * 0.1) % 1, a = 0.5 + 0.5 * Math.cos(ph * 2 * Math.PI)
    g.fillStyle = mix(M('#7a7819'), M('#efd632'), a); g.beginPath(); g.arc(38, 17, 3, 0, Math.PI * 2); g.fill()
    const tf = mono(10, false, 2.3)
    setFont(g, tf); g.fillStyle = k.faint
    let title = t('account', 'RISK CALCULATOR — POSITION SIZING DESK')
    if (phone) title = elide(g, title, w - 50 - 24)
    text(g, 50, 21, title)
    const tw = textW(g, title)
    if (Math.floor(tick.current * 100 / 530) % 2 === 0) { g.fillStyle = M('#fbd911'); g.fillRect(50 + tw + 3, 11, 7, 12) }
    if (phone) return
    const badge = t('account', '• %1 · DETERMINISTIC MATH', sp.display)
    setFont(g, mono(9, true, 1.0))
    const bw = textW(g, badge) + 16
    const br = rect(w - 15 - bw, 9.5, bw, 18)
    roundRect(g, br, 2); g.fillStyle = M('#1a1503'); g.fill(); g.strokeStyle = M('#544b03'); g.stroke()
    g.fillStyle = M('#e8d27a'); textIn(g, br, A.C, badge)
  }, [phone, sp.display, W])

  const cardPaint = (reward: boolean) => (g: CanvasRenderingContext2D) => {
    const v = reward ? m.reward : m.riskAmt
    setFont(g, mono(28, true)); g.fillStyle = reward ? M('#41cee9') : M('#f07070')
    text(g, 14, 64, (reward ? m.ok && m.hasTp && !m.tpWrong : Number.isFinite(v)) ? fmtNum(v, 2) : '—')
    setFont(g, cond(11, false)); g.fillStyle = k.faint
    let sub: string
    if (reward) sub = !m.hasTp ? t('account', 'no take profit set') : m.tpWrong ? t('account', 'take profit on the stop side') : t('account', 'at take profit')
    else if (!Number.isFinite(m.riskPct)) sub = t('account', 'of balance')
    else if (m.ok && m.belowMinLot) { sub = t('account', '%1% of balance · over your %2%', num(m.riskPct, 2), num(m.targetPct, 2)); g.fillStyle = k.redText }
    else if (m.ok && Number.isFinite(m.targetPct) && m.targetPct - m.riskPct >= 0.005) sub = t('account', '%1% of balance · target %2%, size rounded down', num(m.riskPct, 2), num(m.targetPct, 2))
    else sub = t('account', '%1% of balance', num(m.riskPct, 2))
    text(g, 14, 88, sub)
  }
  const curSym = ccySymbol(ccy).trim()
  const inputs: [R, string, (s: string) => void, string, boolean][] = [
    [L.balance, balance, (s) => { setBalance(s); setSetting('account.risk.balance', s.trim()) }, '10000', false],
    [L.risk, risk, (s) => { setRisk(s); setSetting('account.risk.risk', s.trim()) }, '1', false],
    [L.entry, entry, (s) => { touched.current = true; setEntry(s) }, t('account', 'live price…'), true],
    [L.stop, stop, (s) => { touched.current = true; setStop(s) }, '', true],
    [L.tp, tp, (s) => { touched.current = true; setTp(s) }, t('account', 'optional'), true],
  ]
  return (
    <div ref={root} className="acct-page" style={{ ...acctVars(), background: k.page }}>
      <canvas ref={titleRef} style={{ position: 'absolute', left: 0, top: 0, width: W, height: TITLE_H }} />
      <div ref={scroller} className="acct-scroll" style={{ top: TITLE_H, bottom: 0 }}>
        {W ? <div style={{ position: 'relative', width: W, height: L.contentH }}>
          <div style={{ position: 'absolute', left: L.left.x, top: L.left.y, width: L.left.w, height: L.left.h }}>
            <PaintPanel box={rect(0, 0, L.left.w, L.left.h)} title={t('account', 'TRADE PARAMETERS')} titleColor={M('#6b665a')} titlePx={9} titleSp={2.8}
              deps={[m.error, L]} paint={(g) => {
                setFont(g, mono(9, false, 2.8)); g.fillStyle = k.faint
                const lbl = (r: R, s: string) => text(g, 13, r.y - 8, s)
                lbl(L.picker, t('account', 'INSTRUMENT')); lbl(L.balance, t('account', 'ACCOUNT BALANCE')); lbl(L.risk, t('account', 'RISK PER TRADE'))
                lbl(L.entry, t('account', 'ENTRY PRICE')); lbl(L.stop, t('account', 'STOP LOSS')); lbl(L.tp, t('account', 'TAKE PROFIT (OPTIONAL)'))
                if (m.error) { setFont(g, cond(13, false)); g.fillStyle = k.redText; textIn(g, rect(13, L.tp.y + L.tp.h + 14, L.left.w - 26, 60), A.L | A.T | A.WRAP, m.error) }
              }} />
            {inputs.map(([r, val, setVal, ph], i) => (
              <input key={i} className="rc-input" value={val} placeholder={ph} onChange={(e) => setVal(e.target.value)} style={{ left: r.x, top: r.y, width: r.w, height: r.h }} />
            ))}
            <PaintPanel box={L.toggle} frame={false} hoverable deps={[cash, toggleFocus, ccy]} cursor={() => 'pointer'}
              onClick={(p) => {
                setToggleFocus(true)
                const want = p.x >= 3 + Math.floor((L.toggle.w - 5) / 2)
                if (want === cash) return
                setCash(want); setSetting('account.risk.unit', want ? 'cash' : 'pct')
              }}
              paint={(g, r, mouse) => {
                g.strokeStyle = M('#2a2618'); g.lineWidth = 1; g.strokeRect(0.5, 0.5, r.w - 1, r.h - 1)
                const hw = Math.floor((r.w - 5) / 2)
                const a = rect(3, 2.5, hw, r.h - 5), b = rect(3 + hw, 2.5, hw, r.h - 5)
                const on = cash ? b : a, off = cash ? a : b
                if (toggleFocus) for (let kk = 4; kk >= 1; kk--) {   // after a click the active button glows (focus)
                  roundRect(g, rect(on.x - kk * 0.8, on.y - kk * 0.8, on.w + kk * 1.6, on.h + kk * 1.6), 3 + kk)
                  g.fillStyle = M(`rgba(254,215,28,${((isDark() ? 18 + 10 * (4 - kk) : 10 + 5 * (4 - kk)) / 255).toFixed(3)})`); g.fill()
                }
                roundRect(g, on, 3); g.fillStyle = M('#fed71c'); g.fill()
                const hovOff = !!mouse && mouse.x >= off.x - 1 && mouse.x < off.x + off.w + 1 && mouse.y >= off.y - 2 && mouse.y < off.y + off.h + 2
                setFont(g, chart(11, true))
                g.fillStyle = onAccent(); textIn(g, on, A.C, cash ? curSym : '%')
                g.fillStyle = hovOff ? M('#f0d040') : M('#55514b'); textIn(g, off, A.C, cash ? '%' : curSym)
              }} />
            {cat ? <Picker items={cat.items} symbol={sym} open={open} setOpen={setOpen} onPick={pickLinked} box={L.picker} compactMode={phone} /> : null}
          </div>
          <PaintPanel box={L.pos} title={t('account', 'POSITION')} titleColor={M('#6b665a')} titlePx={9} titleSp={2.8} deps={[m, sp, phone]} paint={(g, r) => {
            const step = r.w * 0.328
            const labels = [t('account', 'LOT SIZE'), t('account', 'POSITION SIZE'), t('account', 'STOP DISTANCE')]
            const lots = m.ok ? num(m.lots, 2) : '—'
            const units = m.ok ? num(m.units, m.units < 100 ? 2 : 0) : '—'
            const stopTxt = Number.isFinite(m.stopDist) ? num(m.stopDist, sp.decimals, false) : '—'
            // three columns when the figures fit (the page); a narrow panel (a widget) stacks them when it is tall
            // enough, else draws them smaller: never over each other
            setFont(g, mono(44, true)); const need0 = textW(g, lots) + 12 + (setFont(g, cond(19, false)), textW(g, 'lots')) + 16
            setFont(g, mono(24, true)); const uw0 = textW(g, units), sw0 = textW(g, stopTxt)
            setFont(g, cond(15, false)); const need1 = uw0 + 8 + textW(g, unitLabel(sp.unit)) + 16
            setFont(g, mono(9, false, 2.8)); const needL = Math.max(...labels.map((l) => textW(g, l))) + 16
            const fit = Math.min(1, step / Math.max(need0, need1, needL, sw0 + 16))
            const stack = phone || (fit < 0.8 && r.h >= 200)
            const z = stack ? 1 : Math.max(0.5, fit)
            const colX = [14, stack ? 14 : 14 + step, stack ? 14 + r.w / 2 : 14 + 2 * step]
            const labelY = [52, stack ? 152 : 52, stack ? 152 : 52], valueY = stack ? 184 : 86
            setFont(g, mono(9, false, z < 1 ? 1 : 2.8)); g.fillStyle = k.faint
            labels.forEach((l, i) => text(g, colX[i], labelY[i], z < 1 ? elide(g, l, step - 8) : l))
            const fl = mono(Math.round(44 * z), true)
            const lotCol = m.ok && m.belowMinLot ? k.redText : M('#f5cf1a')   // the minimum lot is over the risk
            glowText(g, 14, 98, lots, fl, lotCol, 10, 90)
            setFont(g, fl); g.fillStyle = lotCol; text(g, 14, 98, lots)
            const lw = textW(g, lots)
            setFont(g, cond(Math.round(19 * z), false)); g.fillStyle = k.dim; text(g, 14 + lw + 12 * z, 97, 'lots')
            setFont(g, cond(11, false))
            const foot = t('account', '1 lot = %1 %2', num(sp.contract, 0), unitLabel(sp.unit))
            g.fillStyle = k.faint; text(g, 14, 123, foot)
            if (m.ok && m.belowMinLot) { const fw = textW(g, foot); g.fillStyle = k.redText; text(g, 14 + fw, 123, t('account', ' · the 0.01 minimum lot is over your risk')) }
            const fv = mono(Math.round(24 * z), true)
            setFont(g, fv); g.fillStyle = k.white
            text(g, colX[1], valueY, units)
            const uw = textW(g, units)
            setFont(g, cond(Math.round(15 * z), false)); g.fillStyle = k.dim; text(g, colX[1] + uw + 8 * z, valueY, unitLabel(sp.unit))
            setFont(g, fv); g.fillStyle = k.white
            text(g, colX[2], valueY, stopTxt)
            if (Number.isFinite(m.stopDist) && m.stopDist > 0) {
              const b = rect(r.w - 15 - 50, 16, 50, 18)
              roundRect(g, b, 3); g.fillStyle = m.longSide ? M('#052931') : M('#2f0a0a'); g.fill()
              setFont(g, mono(9, true, 0.5)); g.fillStyle = m.longSide ? M('#3fd0e8') : k.redText
              textIn(g, b, A.C, m.longSide ? '↗ LONG' : '↘ SHORT')
            }
          }} />
          <PaintPanel box={L.riskC} title={t('account', 'RISK')} titleColor={M('#6b665a')} titlePx={9} titleSp={2.8} deps={[m]} paint={cardPaint(false)} />
          <PaintPanel box={L.rewardC} title={t('account', 'REWARD')} titleColor={M('#6b665a')} titlePx={9} titleSp={2.8} deps={[m]} paint={cardPaint(true)} />
          <PaintPanel box={L.map} title={t('account', 'TRADE MAP')} titleColor={M('#6b665a')} titlePx={9} titleSp={2.8} deps={[m, sp]} paint={(g, r) => {
            if (!Number.isFinite(m.entry) || !Number.isFinite(m.stop) || m.stop === m.entry) return
            const lv = [m.stop, m.entry]
            if (m.hasTp && !m.tpWrong) lv.push(m.tp)
            const lo = Math.min(...lv), hi = Math.max(...lv)
            const x0 = 38, x1 = r.w - 39
            const X = (v: number) => x0 + (v - lo) / (hi - lo) * (x1 - x0)
            const xs = X(m.stop), xe = X(m.entry)
            g.fillStyle = M('#9e5452'); g.fillRect(Math.min(xs, xe), 75, Math.abs(xe - xs), 11)
            if (lv.length === 3) { const xt = X(m.tp); g.fillStyle = M('#258690'); g.fillRect(Math.min(xe, xt), 75, Math.abs(xt - xe), 11) }
            const marker = (v: number, name: string, lc: string, ln: string) => {
              const x = Math.round(X(v))
              g.fillStyle = ln; g.fillRect(x - 1, 52, 2, 56)
              setFont(g, mono(9, true, 2)); g.fillStyle = lc; textIn(g, rect(x - 60, 30, 120, 16), A.C, name)
              setFont(g, mono(12, true)); g.fillStyle = k.white; textIn(g, rect(x - 70, 113, 140, 18), A.C, num(v, sp.decimals, false))
            }
            marker(m.stop, 'STOP', k.redText, M('#f79590'))
            marker(m.entry, t('account', 'ENTRY'), k.white, M('#e4fbfd'))
            if (lv.length === 3) marker(m.tp, t('account', 'TARGET'), M('#3fc6d8'), M('#60d2d9'))
          }} />
          <PaintPanel box={L.rr} deps={[m, phone]} paint={(g, r) => {
            const cx = r.w / 2
            const kk = Math.max(0.62, Math.min(1.6, (r.h - 24) / 390))
            const cy = r.h / 2
            const rg = g.createRadialGradient(cx, cy - 25 * kk, 0, cx, cy - 25 * kk, Math.max(r.w, r.h) * 0.42)
            rg.addColorStop(0, M('rgba(28,20,4,0.353)')); rg.addColorStop(0.6, M('rgba(14,10,2,0.118)')); rg.addColorStop(1, 'rgba(0,0,0,0)')
            g.fillStyle = rg; g.fillRect(1, 1, r.w - 2, r.h - 2)
            setFont(g, mono(10, false, 3)); g.fillStyle = k.faint
            textIn(g, rect(0, cy - 77 * kk - 25, r.w, 16), A.C, t('account', 'RISK / REWARD RATIO'))
            const has = m.ok && m.hasTp && !m.tpWrong && Number.isFinite(m.rr)
            const ratio = has ? '1 : ' + num(m.rr, 2) : '1 : —'
            const fr = mono(Math.floor(72 * kk), true)
            const tw = textW(g, ratio, fr)
            const bx = cx - tw / 2, by = cy - 23 * kk
            glowText(g, bx, by, ratio, fr, M('#ffd709'), Math.floor(14 * kk), 110)
            setFont(g, fr); g.fillStyle = has ? M('#ffd709') : k.dim; text(g, bx, by, ratio)
            let verdict = t('account', 'SET A TAKE PROFIT'), vc = k.dim
            if (has) {
              if (m.rr < 1) { verdict = t('account', 'POOR'); vc = k.redText }
              else if (m.rr < 1.5) { verdict = t('account', 'MARGINAL'); vc = M('#f0a040') }
              else if (m.rr < 3) { verdict = t('account', 'ACCEPTABLE'); vc = M('#e6c200') }
              else { verdict = t('account', 'EXCELLENT'); vc = M('#3fd0de') }
            }
            setFont(g, cond(12, true)); g.fillStyle = vc; textIn(g, rect(0, cy - 8 * kk - 2, r.w, 18), A.C, verdict)
            const barW = phone ? r.w - 60 : 474 * Math.max(1, kk)
            const bar = rect(cx - barW / 2, cy + 26 * kk, barW, 6)
            roundRect(g, bar, 3); g.fillStyle = M('#151006'); g.fill()
            if (has) { roundRect(g, rect(bar.x, bar.y, bar.w * Math.min(m.rr, 4) / 4, 6), 3); g.fillStyle = M('#f8d61a'); g.fill() }
            g.fillStyle = M('#151006'); g.fillRect(bar.x + bar.w / 4 - 0.5, bar.y, 1.5, 6)
            setFont(g, cond(9, false)); g.fillStyle = M('#3a3630')
            for (let i = 0; i <= 4; i++) textIn(g, rect(bar.x + bar.w * i / 4 - 20, bar.y + bar.h + 4, 40, 12), A.C, `1:${i}`)
            const Ls = [t('account', 'BREAKEVEN WIN RATE'), t('account', 'RISK'), t('account', 'REWARD')]
            const be = has ? 100 / (1 + m.rr) : NaN
            const Vs = [Number.isFinite(be) ? num(be, 0) + '%' : '—', Number.isFinite(m.riskAmt) ? trimNum(m.riskAmt, 2) : '—', has ? trimNum(m.reward, 2) : '—']
            const Cs = [k.white, M('#f07070'), M('#41cee9')]
            for (let i = 0; i < 3; i++) {
              setFont(g, mono(9, false, 2.8)); g.fillStyle = k.faint
              if (phone) {
                const cw = (r.w - 12) / 3, x = 6 + i * cw
                setFont(g, mono(9, false, 1.2))
                textIn(g, rect(x + 2, cy + 70 * kk - 2, cw - 4, 28), A.H | A.T | A.WRAP, Ls[i])
                setFont(g, mono(15)); g.fillStyle = Cs[i]; textIn(g, rect(x, cy + 70 * kk + 28, cw, 22), A.C, Vs[i])
                continue
              }
              const x = cx + (i - 1) * 161 * Math.max(1, kk)
              textIn(g, rect(x - 120, cy + 70 * kk, 240, 14), A.C, Ls[i])
              setFont(g, mono(15)); g.fillStyle = Cs[i]; textIn(g, rect(x - 120, cy + 85 * kk, 240, 22), A.C, Vs[i])
            }
          }} />
          <PaintPanel box={L.foot} frame={false} deps={[sp, ccy, m.rate]} paint={(g, r) => {
            setFont(g, cond(10, false)); g.fillStyle = k.ghost; textIn(g, r, A.L | A.T | A.WRAP, footText())
          }} />
        </div> : null}
      </div>
    </div>
  )
}
