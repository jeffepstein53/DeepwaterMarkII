// TRADE LOG view (the Qt app's TrTradeLog): six KPI cards and the CLOSED TRADES table (outcome pills, search, sortable
// columns, eye / trash actions). The table paints only the rows in view.
import { useMemo, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { t } from '../../../core/i18n'
import { num } from '../../../core/format'
import { onAccent } from '../../../core/theme'
import { useCanvas } from '../../../core/canvas'
import { TipBox } from '../../../kit'
import { PaintPanel, fakeCursor } from '../PaintPanel'
import { c, M, mono, setFont, textW, text, textIn, elide, rect, A, money, signedMoney, trimNum, tradeDate, longDate, held, roundRect, compact, signedNum, type R } from '../kit'
import type { Trade } from '../../../api/account'
import { box, type Box, type TrData } from './data'

enum Col { Opened, Closed, Instrument, Side, Size, Entry, Exit, Stop, Target, Held, R, Strategy, Session, Pnl }
interface ColDef { name: string; right: boolean; x: number }
const HIDDEN = -10000

function colsFor(width: number, phone: boolean): ColDef[] {
  const out: ColDef[] = [
    { name: t('account', 'OPENED'), right: false, x: HIDDEN }, { name: t('account', 'CLOSED'), right: false, x: 0 },
    { name: t('account', 'INSTRUMENT'), right: false, x: 0 }, { name: t('account', 'SIDE'), right: false, x: 0 },
    { name: t('account', 'SIZE'), right: true, x: 0 }, { name: t('account', 'ENTRY'), right: true, x: 0 }, { name: t('account', 'EXIT'), right: true, x: 0 },
    { name: t('account', 'STOP'), right: true, x: 0 }, { name: t('account', 'TARGET'), right: true, x: 0 }, { name: t('account', 'HELD'), right: true, x: 0 },
    { name: t('account', 'R'), right: true, x: 0 }, { name: t('account', 'STRATEGY'), right: false, x: 0 }, { name: t('account', 'SESSION'), right: false, x: HIDDEN },
    { name: t('account', 'P&L'), right: true, x: width - 103 },
  ]
  if (phone) {
    for (const d of out) { d.x = HIDDEN; d.right = false }
    const g = g0(); setFont(g, mono(10, true, 1.0))
    let x = 12
    for (const col of [Col.Closed, Col.Instrument, Col.R, Col.Pnl]) { out[col].x = x; x += textW(g, out[col].name + ' ↓') + 22 }
    return out
  }
  if (width >= 1440) {
    const s = width / 1580
    const xs = [22, 162, 303, 433, 579, 682, 784, 886, 988, 1067, 1141, 1159, 1255]
    for (let i = 0; i < 13; i++) out[i].x = (xs[i] - 10) * s
    return out
  }
  let sl: { col: Col; w: number }[] = [{ col: Col.Closed, w: 120 }, { col: Col.Instrument, w: 100 }, { col: Col.Side, w: 50 }, { col: Col.Size, w: 48 },
    { col: Col.Entry, w: 74 }, { col: Col.Exit, w: 74 }, { col: Col.Stop, w: 74 }, { col: Col.Target, w: 74 }, { col: Col.Held, w: 50 }, { col: Col.R, w: 62 },
    { col: Col.Strategy, w: 92 }]
  if (width < 990) { sl = sl.filter((x) => x.col !== Col.Stop && x.col !== Col.Target); out[Col.Stop].x = out[Col.Target].x = HIDDEN }
  if (width >= 1200) sl.push({ col: Col.Session, w: 92 })
  const total = sl.reduce((a, x) => a + x.w, 0)
  const avail = width - 103 - 92 - 12
  const extra = Math.max(0, avail - total) / sl.length
  let x = 12
  for (const s0 of sl) { const w = s0.w + extra; out[s0.col].x = out[s0.col].right ? x + w - 12 : x; x += w }
  return out
}
let mctx: CanvasRenderingContext2D | null = null
const g0 = () => (mctx ??= document.createElement('canvas').getContext('2d')!)

function sortKey(tr: Trade, col: Col): number | string | null {
  switch (col) {
    case Col.Opened: return tr.open; case Col.Closed: return tr.close; case Col.Instrument: return tr.display
    case Col.Side: return tr.side === 'long' ? 0 : 1; case Col.Size: return tr.lots; case Col.Entry: return tr.entry; case Col.Exit: return tr.exit
    case Col.Stop: return tr.sl; case Col.Target: return tr.tp; case Col.Held: return tr.held; case Col.R: return tr.r
    case Col.Strategy: return tr.strategy; case Col.Session: return tr.session; default: return tr.net
  }
}

function drawEye(g: CanvasRenderingContext2D, cx: number, cy: number, col: string) {
  g.save(); g.strokeStyle = col; g.lineWidth = 1.2
  g.beginPath(); g.moveTo(cx - 6.5, cy); g.quadraticCurveTo(cx, cy - 6.5, cx + 6.5, cy); g.quadraticCurveTo(cx, cy + 6.5, cx - 6.5, cy); g.stroke()
  g.beginPath(); g.arc(cx, cy, 2, 0, Math.PI * 2); g.stroke(); g.restore()
}
function drawTrash(g: CanvasRenderingContext2D, cx: number, cy: number, col: string) {
  g.save(); g.strokeStyle = col; g.lineWidth = 1.2
  const l = (a: number, b: number, cc: number, d: number) => { g.beginPath(); g.moveTo(cx + a, cy + b); g.lineTo(cx + cc, cy + d); g.stroke() }
  l(-5.5, -4, 5.5, -4); l(-2, -4, -2, -5.5); l(-2, -5.5, 2, -5.5); l(2, -5.5, 2, -4)
  g.strokeRect(cx - 4, cy - 4, 8, 9.5); l(-1.3, -1.5, -1.3, 3.5); l(1.3, -1.5, 1.3, 3.5); g.restore()
}
function sideBadge(g: CanvasRenderingContext2D, x: number, cy: number, side: 'long' | 'short') {
  const lng = side === 'long', b = rect(x, cy - 9, 42, 18)
  roundRect(g, rect(b.x + 0.5, b.y + 0.5, b.w - 1, b.h - 1), 3)
  g.fillStyle = lng ? M('#052423') : M('#2f0a0a'); g.fill(); g.strokeStyle = lng ? M('#1d7f88') : M('#862d26'); g.lineWidth = 1; g.stroke()
  setFont(g, mono(10, true, 1)); g.fillStyle = lng ? M('#25a2ae') : M('#e0605a'); textIn(g, b, A.C, lng ? 'LONG' : 'SHORT')
}

function TradeTable({ rows, ccy, width, phone, viewport, onEdit, onDelete }: {
  rows: Trade[]; ccy: string; width: number; phone: boolean; viewport: { top: number; bottom: number }; onEdit: (id: string) => void; onDelete: (id: string) => void
}) {
  const [sort, setSort] = useState<{ col: Col; desc: boolean }>({ col: Col.Closed, desc: true })
  const [hover, setHover] = useState<{ row: number; act: number; col: number }>({ row: -1, act: 0, col: -1 })
  const [tip, setTip] = useState<{ x: number; y: number; text: string } | null>(null)
  const timer = useRef<number | null>(null)
  const top = phone ? 34 : 31, pitch = phone ? 60 : 36.4
  const eyeX = width - (phone ? 52 : 45), trashX = width - (phone ? 19 : 22), hitR = phone ? 16 : 9
  const cl = colsFor(width, phone)
  const narrowHead = width < 1440
  const sorted = useMemo(() => {
    const out = rows.slice()
    // empty values go last in both directions (A14)
    out.sort((a, b) => {
      const ka = sortKey(a, sort.col), kb = sortKey(b, sort.col)
      const ma = ka == null || (typeof ka === 'number' && !Number.isFinite(ka)), mb = kb == null || (typeof kb === 'number' && !Number.isFinite(kb))
      if (ma || mb) return ma === mb ? 0 : ma ? 1 : -1
      const cmp = typeof ka === 'string' ? (ka as string).localeCompare(kb as string) : (ka as number) - (kb as number)
      return sort.desc ? -cmp : cmp
    })
    return out
  }, [rows, sort])
  const h = top + Math.ceil(sorted.length * pitch) + 6
  const rowTop = (i: number) => Math.round(top + i * pitch)
  const rowAt = (y: number) => { if (y < top) return -1; const i = Math.floor((y - top) / pitch); return i < sorted.length ? i : -1 }
  const actionAt = (x: number) => (Math.abs(x - eyeX) < hitR ? 1 : Math.abs(x - trashX) < hitR ? 2 : 0)
  const colAt = (x: number) => {
    const g = g0(); setFont(g, mono(10, true, narrowHead ? 1.0 : 2.4))
    for (let i = 0; i < cl.length; i++) {
      if (cl[i].x < -1000) continue
      const w = textW(g, cl[i].name) + 16
      const r = cl[i].right ? rect(cl[i].x - w, 0, w, top) : rect(cl[i].x - 4, 0, w, top)
      if (x >= r.x && x < r.x + r.w) return i
    }
    return -1
  }
  // only the rows in view are painted: the canvas covers the visible part of the table
  const vTop = Math.max(0, Math.floor(viewport.top)), vBot = Math.min(h, Math.ceil(viewport.bottom))
  const ch = Math.max(1, vBot - vTop)
  const fk = fakeCursor()
  const ref = useCanvas((g, w) => {
    g.translate(0, -vTop)
    const k = c()
    let hv = hover
    if (fk && ref.current) {
      const page = ref.current.closest('.dw-page')!.getBoundingClientRect(), b = ref.current.getBoundingClientRect()
      const lx = fk.x - (b.left - page.left), ly = fk.y - (b.top - page.top) + vTop
      if (lx >= 0 && lx < w && ly >= vTop && ly < vBot) { const row = rowAt(ly); hv = { row, act: row >= 0 ? actionAt(lx) : 0, col: ly < top ? colAt(lx) : -1 } }
    }
    // header
    setFont(g, mono(10, true, narrowHead ? 1.0 : 2.4))
    cl.forEach((d, i) => {
      if (d.x < -1000) return
      const on = i === sort.col
      g.fillStyle = on ? k.white : i === hv.col ? M('#f0d070') : M('#d9b54a')
      const s = d.name + (on ? (sort.desc ? ' ↓' : ' ↑') : '')
      textIn(g, d.right ? rect(d.x - 150, 0, 150, top) : rect(d.x, 0, 150, top), (d.right ? A.R : A.L) | A.V, s)
    })
    g.fillStyle = M('#2a2f25'); g.fillRect(0, top - 1, w, 1)
    const first = Math.max(0, Math.floor((vTop - top) / pitch) - 1), last = Math.min(sorted.length - 1, Math.floor((vBot - top) / pitch) + 1)
    const fDate = mono(width >= 1440 ? 13 : width >= 1346 ? 12 : 11), fInst = mono(14, true), fPnl = mono(15, true), fSmall = mono(11)
    for (let i = first; i <= last; i++) {
      const tr = sorted[i]
      const rt = rowTop(i), rb = rowTop(i + 1), cy = (rt + rb) / 2
      const v = tr.net
      const dec = Math.min(5, Math.max(tr.decimals, 2))
      g.fillStyle = v > 0 ? M('#43d9ed') : v < 0 ? M('#f88c83') : k.dim; g.fillRect(1, rt, 3, rb - rt - 1)
      g.fillStyle = M('#32372d'); g.fillRect(0, rb - 1, w, 1)
      const r = tr.r
      const rCol = r == null ? k.dim : r < 0 ? k.redText : M('#3fb8e8')
      const rs = r != null ? signedNum(r, 2) + 'R' : '—'
      if (phone) {
        const y1 = rt + 20, y2 = rt + 42, pnlRight = w - 76
        const tx = (x: number, yy: number, s: string, col: string, f: typeof fDate, right = false, maxW = 0) => {
          setFont(g, f); g.fillStyle = col
          const shown = maxW > 0 ? elide(g, s, maxW) : s
          textIn(g, right ? rect(x - 200, yy - 11, 200, 22) : rect(x, yy - 11, 300, 22), (right ? A.R : A.L) | A.V, shown)
        }
        tx(12, y1, tr.display, k.white, fInst, false, 116)
        sideBadge(g, 134, y1, tr.side)
        tx(184, y1, trimNum(tr.lots, 2), k.grey, fSmall)
        tx(pnlRight, y1, signedMoney(v, ccy), v < 0 ? k.redText : M('#3fc6ee'), fPnl, true)
        tx(12, y2, tradeDate(tr.close), k.dim, fSmall)
        setFont(g, fSmall); const rw = textW(g, rs)
        tx(134, y2, trimNum(tr.entry, dec) + ' → ' + trimNum(tr.exit, dec), k.grey, fSmall, false, pnlRight - rw - 10 - 134)
        tx(pnlRight, y2, rs, rCol, fSmall, true)
      } else {
        const tx = (col: Col, s: string, colr: string, f: typeof fDate, maxW = 0) => {
          if (cl[col].x < -1000) return
          setFont(g, f); g.fillStyle = colr
          const shown = maxW > 0 ? elide(g, s, maxW) : s
          textIn(g, cl[col].right ? rect(cl[col].x - 200, rt, 200, rb - rt - 1) : rect(cl[col].x, rt, 300, rb - rt - 1), (cl[col].right ? A.R : A.L) | A.V, shown)
        }
        if (width >= 1440) tx(Col.Opened, tradeDate(tr.open), k.dim, fDate)
        tx(Col.Closed, tradeDate(tr.close), k.white, fDate)
        tx(Col.Instrument, tr.display, k.white, fInst, cl[Col.Side].x - cl[Col.Instrument].x - 8)
        sideBadge(g, cl[Col.Side].x, cy, tr.side)
        tx(Col.Size, trimNum(tr.lots, 2), k.white, fDate)
        tx(Col.Entry, trimNum(tr.entry, dec), k.white, fDate)
        tx(Col.Exit, trimNum(tr.exit, dec), k.white, fDate)
        tx(Col.Stop, trimNum(tr.sl, dec), M('#d0706a'), fDate)
        tx(Col.Target, trimNum(tr.tp, dec), M('#5fb877'), fDate)
        tx(Col.Held, held(tr.held), k.grey, fDate)
        tx(Col.R, rs, rCol, fDate)
        tx(Col.Strategy, tr.strategy || '—', k.grey, mono(12), (cl[Col.Session].x > -1000 ? cl[Col.Session].x : width - 103 - 92) - cl[Col.Strategy].x - 6)
        tx(Col.Session, tr.session, k.faint, mono(12))
        tx(Col.Pnl, signedMoney(v, ccy), v < 0 ? k.redText : M('#3fc6ee'), fPnl)
      }
      const hv2 = i === hv.row
      drawEye(g, eyeX, cy, hv2 && hv.act === 1 ? k.white : k.faint)
      drawTrash(g, trashX, cy, hv2 && hv.act === 2 ? k.redText : k.faint)
    }
  }, [sorted, width, phone, vTop, vBot, hover, sort, ccy])
  const pos = (e: React.MouseEvent) => { const b = (e.currentTarget as HTMLElement).getBoundingClientRect(); return { x: e.clientX - b.left, y: e.clientY - b.top + vTop } }
  return (
    <div style={{ position: 'relative', width, height: h }}>
      <canvas ref={ref} style={{ position: 'absolute', left: 0, top: vTop, width, height: ch }}
        onMouseMove={(e) => {
          const p = pos(e), row = rowAt(p.y), act = row >= 0 ? actionAt(p.x) : 0, col = p.y < top ? colAt(p.x) : -1
          if (row !== hover.row || act !== hover.act || col !== hover.col) setHover({ row, act, col })
          e.currentTarget.style.cursor = act || col >= 0 ? 'pointer' : 'default'
          let tx = ''
          if (row >= 0) {
            const tr = sorted[row]
            if (act === 1) tx = t('account', 'View / edit this trade')
            else if (act === 2) tx = t('account', 'Delete this trade')
            else if (!phone && p.x > cl[Col.Pnl].x - 120 && p.x < cl[Col.Pnl].x) tx = t('account', 'Profit %1 · commission %2 · swap %3', money(tr.pnl, ccy), money(tr.commission, ccy), money(tr.swap, ccy))
            else tx = t('account', 'Opened %1 · closed %2 · %3 session%4', longDate(tr.open), longDate(tr.close), tr.session, tr.comment ? '\n' + tr.comment : '')
          }
          if (timer.current) clearTimeout(timer.current)
          if (!tx) setTip(null)
          else { const cx = e.clientX, cy = e.clientY; if (tip) setTip({ x: cx, y: cy, text: tx }); else timer.current = window.setTimeout(() => setTip({ x: cx, y: cy, text: tx }), 600) }
        }}
        onMouseLeave={() => { setHover({ row: -1, act: 0, col: -1 }); if (timer.current) clearTimeout(timer.current); setTip(null) }}
        onMouseDown={(e) => {
          const p = pos(e)
          if (p.y < top) {
            const col = colAt(p.x)
            if (col < 0) return
            setSort((s) => (col === s.col ? { col, desc: !s.desc } : { col, desc: col === Col.Closed || col === Col.Opened || col === Col.Pnl || col === Col.R }))
            return
          }
          const row = rowAt(p.y)
          if (row < 0) return
          const act = actionAt(p.x)
          if (act === 1) onEdit(sorted[row].id)
          else if (act === 2) onDelete(sorted[row].id)
        }} />
      {tip ? createPortal(<TipBox x={tip.x} y={tip.y}>{tip.text}</TipBox>, document.body) : null}
    </div>
  )
}

export function filterRows(d: TrData, outcome: number, q: string): Trade[] {
  const s = q.trim().toLowerCase()
  return d.trades.filter((tr) => {
    const v = tr.net
    if (outcome === 1 && v <= 0) return false
    if (outcome === 2 && v >= 0) return false
    if (outcome === 3 && v !== 0) return false
    if (s && !tr.display.toLowerCase().includes(s) && !tr.symbol.toLowerCase().includes(s) && !tr.strategy.toLowerCase().includes(s) && !tr.comment.toLowerCase().includes(s)) return false
    return true
  })
}

export interface LogLayout { kpi: Box[]; panel: Box; search: Box; pills: Box; table: Box; height: number; phone: boolean }
export function tradeLogLayout(W: number, rowCount: number): LogLayout {
  const phone = compact(W)
  const tableH = (phone ? 34 : 31) + Math.ceil(rowCount * (phone ? 60 : 36.4)) + 6
  if (phone) {
    const cw0 = W - 20, cw = (cw0 - 8.6) / 2
    const kpi = Array.from({ length: 6 }, (_, i) => box(10 + (i % 2) * (cw + 8.6), 10 + Math.floor(i / 2) * (57 + 8.6), cw, 57))
    const top = 10 + 3 * 57 + 2 * 9 + 12
    const ph = 127 + tableH + 8
    return { kpi, panel: box(10, top, cw0, ph), search: box(12, 43, cw0 - 24, 34), pills: box(12, 85, cw0 - 24, 34), table: box(0, 127, cw0, tableH), height: top + ph + 10, phone }
  }
  const cw0 = Math.min(W - 20, 2200), x0 = Math.floor((W - cw0) / 2)
  const cw = (cw0 - 5 * 8.6) / 6
  const kpi = Array.from({ length: 6 }, (_, i) => box(x0 + i * (cw + 8.6), 10, cw, 57))
  const ph = 43 + tableH + 8
  const sw = cw0 < 1100 ? 200 : 248
  const g = g0(); setFont(g, mono(10, true, 1.6))
  let pillW = 8
  for (const n of pillNames()) pillW += textW(g, n) + 18
  const pw2 = Math.max(245, Math.ceil(pillW))
  return { kpi, panel: box(x0, 79, cw0, ph), search: box(cw0 - 12 - sw, 9, sw, 24), pills: box(cw0 - 12 - sw - 8 - pw2, 9, pw2, 23), table: box(0, 43, cw0, tableH), height: 79 + ph + 10, phone }
}
const pillNames = () => [t('account', 'ALL'), t('account', 'WINS'), t('account', 'LOSSES'), t('account', 'BREAKEVEN')]

export function TradeLogView({ d, L, rows, outcome, setOutcome, query, setQuery, viewport, onEdit, onDelete }: {
  d: TrData; L: LogLayout; rows: Trade[]; outcome: number; setOutcome: (i: number) => void; query: string; setQuery: (s: string) => void
  viewport: { top: number; bottom: number }; onEdit: (id: string) => void; onDelete: (id: string) => void
}) {
  const s = d.stats, k = c()
  const labels = [t('account', 'CLOSED TRADES'), t('account', 'WINS / LOSSES'), t('account', 'WIN RATE'), t('account', 'NET P&L'), t('account', 'OPEN POSITIONS'), t('account', 'UNREALIZED')]
  const names = pillNames()
  const pillRects = (r: R) => {
    setFont(g0(), mono(10, true, 1.6))
    let ws = names.map((n) => textW(g0(), n) + 18)
    let total = ws.reduce((a, b) => a + b, 0)
    if (L.phone && total > 0) { const kk = (r.w - 8) / total; ws = ws.map((w) => w * kk); total = r.w - 8 }
    let x = r.x + r.w - total - 4
    return ws.map((w) => { const q = rect(x, 2, w, r.h - 4); x += w; return q })
  }
  const panelTop = L.panel.y
  const tableViewport = { top: viewport.top - panelTop - L.table.y, bottom: viewport.bottom - panelTop - L.table.y }
  return (
    <>
      {L.kpi.map((b, i) => (
        <PaintPanel key={i} box={b} deps={[d]} tip={i >= 4 ? t('account', 'The journal holds closed trades only: open positions and their unrealized P&L are not tracked.') : undefined}
          paint={(g, r) => {
            setFont(g, mono(9, false, r.w < 150 ? 1.4 : 2.2)); g.fillStyle = k.dim; text(g, 12, 18, labels[i])
            let v = '—', col = M('#fbf9e5')
            if (i === 0) v = String(s.n)
            else if (i === 1) v = `${s.wins} / ${s.losses}`
            else if (i === 2) v = s.winRate != null ? num(s.winRate * 100, 1) + '%' : '—'
            else if (i === 3) { v = signedMoney(s.net, d.currency); col = s.net < 0 ? k.redBig : M('#2ed8e5') }
            else if (i === 4) { v = d.demo ? '0' : '—'; col = M('#f9f1b1') }
            else col = M('#6fcad7')
            setFont(g, mono(20, true)); g.fillStyle = col; text(g, 13, 44, v)
          }} />
      ))}
      <div style={{ position: 'absolute', left: L.panel.x, top: L.panel.y, width: L.panel.w, height: L.panel.h }}>
        <PaintPanel box={box(0, 0, L.panel.w, L.panel.h)} deps={[d, rows.length]} paint={(g) => {
          setFont(g, mono(16, true, 1.5)); g.fillStyle = k.white; text(g, 12, 27, t('account', 'CLOSED TRADES'))
          const w = textW(g, t('account', 'CLOSED TRADES'))
          setFont(g, mono(10, false, 2)); g.fillStyle = M('#4a463c'); text(g, 12 + w + 10, 26, `${rows.length} / ${d.trades.length}`)
        }} />
        <PaintPanel box={L.pills} frame={false} hoverable deps={[outcome]} cursor={() => 'pointer'}
          onClick={(p) => { const rs = pillRects(rect(0, 0, L.pills.w, L.pills.h)); rs.forEach((q, i) => { if (p.x >= q.x && p.x < q.x + q.w && i !== outcome) setOutcome(i) }) }}
          paint={(g, r, mouse) => {
            const rs = pillRects(r)
            roundRect(g, rect(rs[0].x - 2, 0.5, rs[3].x + rs[3].w - rs[0].x + 4, r.h - 1), 3); g.strokeStyle = M('#2a2618'); g.lineWidth = 1; g.stroke()
            setFont(g, mono(10, true, 1.6))
            rs.forEach((q, i) => {
              const on = i === outcome, hov = !!mouse && mouse.x >= q.x && mouse.x < q.x + q.w && mouse.y >= q.y && mouse.y < q.y + q.h
              if (on) { roundRect(g, q, 3); g.fillStyle = M('#ffda44'); g.fill() }
              g.fillStyle = on ? onAccent() : hov ? k.white : M('#73725d')
              textIn(g, rect(q.x + 1, q.y, q.w, q.h), A.C, names[i])
            })
          }} />
        <input className="acct-search" placeholder={t('account', 'Search instrument, strategy')} value={query} onChange={(e) => setQuery(e.target.value)}
          style={{ left: L.search.x, top: L.search.y, width: L.search.w, height: L.search.h }} />
        <svg className="acct-mag" width="14" height="14" style={{ left: L.search.x + 6, top: L.search.y + (L.phone ? 10 : 5) }}>
          <circle cx="5.5" cy="6.5" r="3.6" fill="none" stroke={k.faint} strokeWidth="1.2" /><line x1="8.2" y1="9.2" x2="10.8" y2="11.8" stroke={k.faint} strokeWidth="1.2" />
        </svg>
        <div style={{ position: 'absolute', left: L.table.x, top: L.table.y }}>
          <TradeTable rows={rows} ccy={d.currency} width={L.table.w} phone={L.phone} viewport={tableViewport} onEdit={onEdit} onDelete={onDelete} />
        </div>
      </div>
    </>
  )
}
