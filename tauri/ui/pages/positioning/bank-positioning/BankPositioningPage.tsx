// Positioning › Bank Positioning (port of the Qt app's src/pages/positioning/bank-positioning): DESK view (six asset-class
// cards counting LONG / SHORT / RANGE calls derived by Deepwater from the banks' published forecasts vs spot), ALL
// CALLS list, FX BANK FORECASTS overlay.
// Hooks: DW_BANKPOS_HOVER=<card 0..5>, DW_BANKPOS_OVERLAY=<pair or 1>, DW_BANKPOS_VIEW=1, DW_BANKPOS_BTNHOVER=1,
// DW_BANKPOS_PROGRESS=<0..1>, DW_BANKPOS_SCROLL=<px>.
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useCanvas } from '../../../core/canvas'
import { usePageActive, useEvent, hook, useShownEvent } from '../../../core/page'
import { useQuotes } from '../../../core/quotes'
import { map, mix, alpha, isDefault, onAccent, useThemeRevision } from '../../../core/theme'
import { t } from '../../../core/i18n'
import { Tip } from '../../../kit/Tip'
import { banks as banksApi, forecasts, research, type AssetClass, type Bank, type Call, type ClassInfo, type ClassSummary, type Forecast,
  ASSET_CLASSES, quarterLabel } from '../../../api/banks'
import { PkPage, useWidth } from '../kit/kit'
import { F, text, measure, wrap, roundRect } from '../kit/draw'
import { seriesColour, drawClassIcon, revLabel } from './look'
import { ForecastOverlay } from './ForecastOverlay'

const tb = (s: string, ...a: unknown[]) => t('banks', s, ...a)
const KLIFT = 3
const fmtN = (v: number, d: number) => new Intl.NumberFormat('en-US', { minimumFractionDigits: d, maximumFractionDigits: d, useGrouping: true }).format(v)

// ------------------------------------------------------------------------------------------------ market card
function MarketCard({ info, s, forced, onClick, style }: { info: ClassInfo; s: ClassSummary | undefined; forced: boolean; onClick: () => void; style: React.CSSProperties }) {
  const [hov, setHov] = useState(false)
  const lift = hov || forced ? 1 : 0
  const ref = useCanvas((g, W, H) => {
    const h = H - KLIFT
    const gr = g.createLinearGradient(0, 0, W, h); gr.addColorStop(0, map('#110c02')); gr.addColorStop(1, map('#070502'))
    g.fillStyle = gr; g.fillRect(0, 0, W, h)
    g.strokeStyle = map('#312e0d'); g.lineWidth = 1; g.strokeRect(0.5, 0.5, W - 1, h - 1)
    g.fillStyle = mix(map('#433c2b'), map('#6a6136'), lift); g.fillRect(0, 0, W - 1, 1)
    g.lineWidth = 2; g.lineCap = 'square'
    g.strokeStyle = map('#5f5a3a'); g.beginPath(); g.moveTo(5 + 8, 5); g.lineTo(5, 5); g.lineTo(5, 5 + 8); g.stroke()
    g.strokeStyle = map('#4a4324'); g.beginPath(); g.moveTo(W - 5 - 8, h - 5); g.lineTo(W - 5, h - 5); g.lineTo(W - 5, h - 5 - 8); g.stroke()
    g.fillStyle = map('#2a2302'); roundRect(g, 20, 24, 26, 26, 3); g.fill()
    drawClassIcon(g, info.cls, 33, 37, map('#e2d28e'))
    g.textBaseline = 'alphabetic'; g.textAlign = 'left'
    g.font = F.disp(22, 700); (g as any).letterSpacing = '1px'; g.fillStyle = map('#fffef4'); g.fillText(info.name, 57, 37)
    g.font = F.mono(10); (g as any).letterSpacing = '2.2px'; g.fillStyle = map('#57544a'); g.fillText(info.subtitle, 57, 57); (g as any).letterSpacing = '0px'
    {
      const ac = mix(map('#686761'), map('#ecdda5'), lift)
      g.strokeStyle = ac; g.lineWidth = 1.3; g.lineCap = 'round'
      const ax = W - 26, ay = 39
      g.beginPath(); g.moveTo(ax - 4, ay + 4); g.lineTo(ax + 4, ay - 4); g.moveTo(ax - 1.5, ay - 4); g.lineTo(ax + 4, ay - 4); g.lineTo(ax + 4, ay + 1.5); g.stroke()
    }
    const sx = (W - 36) / 483
    const counts = [s?.longs ?? 0, s?.shorts ?? 0, s?.ranges ?? 0]
    const cols = [map('#62d2dd'), map('#ee8c88'), seriesColour('#f6db5e', true)]
    const labels = ['LONG', 'SHORT', 'RANGE']
    for (let i = 0; i < 3; i++) {
      const x = 18 + [0, 164, 327][i] * sx
      g.font = F.mono(28, 700); g.fillStyle = cols[i]; g.fillText(String(counts[i]), x, 100)
      g.font = F.mono(9); (g as any).letterSpacing = '2.2px'; g.fillStyle = map('#59554d'); g.fillText(labels[i], x, 118); (g as any).letterSpacing = '0px'
    }
    const total = counts[0] + counts[1] + counts[2]
    g.save(); roundRect(g, 18, 135, W - 36, 5, 2.5); g.clip()
    if (!total) { g.fillStyle = map('#1d1a10'); g.fillRect(18, 135, W - 36, 5) }
    else {
      let x = 18
      const seg = [counts[0], counts[2], counts[1]], sc = [map('#36dffa'), seriesColour('#ffdf2e'), map('#ff8e87')]
      for (let i = 0; i < 3; i++) { const w = ((W - 36) * seg[i]) / total; g.fillStyle = sc[i]; g.fillRect(x, 135, w + 0.5, 5); x += w }
    }
    g.restore()
    let x = 18
    const part = (str: string, bold: boolean) => {
      g.font = bold ? F.mono(12, 700) : F.mono(12); g.fillStyle = bold ? map('#fefdf9') : map('#87847e'); g.fillText(str, x, 168); x += g.measureText(str).width
    }
    part(String(total), true); part(tb(' positions') + ' · ', false); part(String(s?.banks ?? 0), true); part(tb(' banks') + ' · ', false)
    part(`${s?.covered ?? 0}/${s?.universe ?? info.universe}`, false); part(tb(' markets covered'), false)
  }, [info, s, lift])
  const th = info.threshold
  const tip = info.cls === 'Rates'
    ? tb('Calls computed by Deepwater: each bank\'s forecast yield for the next quarter end vs today\'s yield.\nLONG (bonds) = forecast %1 pt or more below, SHORT = %1 pt or more above, RANGE = within.', th.toFixed(2))
    : tb('Calls computed by Deepwater: each bank\'s forecast for the next quarter end vs the spot price.\nLONG = forecast %1% or more above spot, SHORT = %1% or more below, RANGE = within.', th.toFixed(1))
  return (
    <Tip text={tip}>
      <div className={`pk-card${forced ? ' hov' : ''}`} style={style} onMouseEnter={() => setHov(true)} onMouseLeave={() => setHov(false)} onClick={onClick}>
        <canvas ref={ref} style={{ top: KLIFT, height: `calc(100% - ${KLIFT}px)`, width: '100%' }} />
      </div>
    </Tip>
  )
}

// ------------------------------------------------------------------------------------------------ calls table
const HEAD_W = 30, GROUP = 30, ROW_W = 30, HEAD_P = 42, ROW_P = 46
export function callsHeight(groups: [AssetClass, Call[]][], phone: boolean) {
  let h = phone ? HEAD_P : HEAD_W
  for (const [, c] of groups) h += GROUP + Math.max(1, c.length) * (phone ? ROW_P : ROW_W)
  return h + 20
}
export function groupTop(groups: [AssetClass, Call[]][], cls: AssetClass, phone: boolean) {
  let y = phone ? HEAD_P : HEAD_W
  for (const [c, calls] of groups) { if (c === cls) return y; y += GROUP + Math.max(1, calls.length) * (phone ? ROW_P : ROW_W) }
  return 0
}
function CallsTable({ groups, infos, banks, decimals, names }: { groups: [AssetClass, Call[]][]; infos: ClassInfo[]; banks: Map<string, Bank>; decimals: Map<string, number>; names: Map<string, string> }) {
  const ref = useCanvas((g, W) => {
    const phone = W < 520
    const className = (c: AssetClass) => infos.find((i) => i.cls === c)?.name ?? c
    const biasColors = (b: string) => [
      b === 'LONG' ? map('#7ec5d0') : b === 'SHORT' ? map('#e08a85') : seriesColour('#e9d27a', true),
      b === 'LONG' ? map('#062c2f') : b === 'SHORT' ? map('#3e1a10') : isDefault() ? '#2e2804' : alpha(seriesColour('#e9d27a'), 40)]
    const chip = (x: number, cy: number, bias: string) => {
      const [bc, bb] = biasColors(bias)
      g.fillStyle = bb; g.strokeStyle = alpha(bc, 110); g.lineWidth = 1; roundRect(g, x, cy - 8, 58, 16, 2); g.fill(); g.stroke()
      text(g, bias, x + 29, cy, F.mono(9, 700), bc, 'center', 1)
    }
    const mv = (cls: AssetClass, ch: number) => `${ch >= 0 ? '+' : ''}${ch.toFixed(2)}${cls === 'Rates' ? ' pt' : '%'}`
    const sign = (v: number) => (v > 0 ? map('#4fd1da') : v < 0 ? map('#e0666b') : map('#a9a7a0'))
    const hf = F.mono(9, 700)
    if (!phone) {
      const cM = 14, cB = W * 0.2, cC = W * 0.38, cH = W * 0.48, rF = W * 0.64, rS = W * 0.76, rM = W * 0.86, rR = W - 14
      const head = (x: number, s: string, right: boolean) => text(g, s, x, HEAD_W / 2, hf, map('#eadb9f'), right ? 'right' : 'left', 1.6)
      head(cM, tb('MARKET'), false); head(cB, tb('BANK'), false); head(cC, tb('CALL'), false); head(cH, tb('HORIZON'), false)
      head(rF, tb('FORECAST'), true); head(rS, tb('SPOT'), true); head(rM, tb('TO TARGET'), true); head(rR, tb('TABLE REVISED'), true)
      g.fillStyle = map('#2b261a'); g.fillRect(0, HEAD_W - 1, W, 1)
      let y = HEAD_W
      for (const [cls, calls] of groups) {
        g.fillStyle = map('#140f03'); g.fillRect(0, y, W, GROUP)
        text(g, `${className(cls)} · ${calls.length}`, cM, y + GROUP / 2, F.mono(10, 700), map('#e2d59c'), 'left', 1.6)
        y += GROUP
        if (!calls.length) { text(g, tb('— No forecast from the banks Deepwater may read for these markets'), cM, y + ROW_W / 2, F.mono(10), map('#5e5b53'), 'left', 1); y += ROW_W; continue }
        for (const c of calls) {
          const cy = y + ROW_W / 2, dec = decimals.get(c.marketId) ?? 4
          g.fillStyle = map('#1e1a0f'); g.fillRect(0, y + ROW_W - 1, W, 1)
          text(g, names.get(c.marketId) ?? c.marketId, cM, cy, F.mono(12, 700), map('#fffefb'))
          text(g, banks.get(c.bankId)?.researchName ?? c.bankId, cB, cy, F.sans(12), map('#e0ddd8'))
          chip(cC, y + 15, c.bias)
          text(g, quarterLabel(c.horizon), cH, cy, F.mono(12), map('#8c8881'))
          text(g, fmtN(c.forecast, dec), rF, cy, F.mono(12), map('#fffdfa'), 'right')
          text(g, fmtN(c.spot, dec), rS, cy, F.mono(12), map('#a09d94'), 'right')
          text(g, mv(cls, c.change), rM, cy, F.mono(12), sign(c.change), 'right')
          text(g, revLabel(c.revised, 'MMM dd'), rR, cy, F.mono(12), map('#8c8881'), 'right')
          y += ROW_W
        }
      }
      return
    }
    const cM = 14, cC = W * 0.36, rF = W * 0.74, rE = W - 14
    const head = (x: number, y: number, s: string, right: boolean, c: string) => text(g, s, x, y + 9, hf, c, right ? 'right' : 'left', 1.6)
    head(cM, 3, tb('MARKET'), false, map('#eadb9f')); head(cC, 3, tb('CALL'), false, map('#eadb9f')); head(rE, 3, tb('TO TARGET'), true, map('#eadb9f'))
    head(cM, 21, tb('BANK'), false, map('#8a7e4a')); head(cC, 21, tb('HORIZON'), false, map('#8a7e4a')); head(rF, 21, tb('FORECAST'), true, map('#8a7e4a')); head(rE, 21, tb('SPOT'), true, map('#8a7e4a'))
    g.fillStyle = map('#2b261a'); g.fillRect(0, HEAD_P - 1, W, 1)
    let y = HEAD_P
    for (const [cls, calls] of groups) {
      g.fillStyle = map('#140f03'); g.fillRect(0, y, W, GROUP)
      text(g, `${className(cls)} · ${calls.length}`, cM, y + GROUP / 2, F.mono(10, 700), map('#e2d59c'), 'left', 1.6)
      y += GROUP
      if (!calls.length) {
        wrap(g, tb('— No forecast from the banks Deepwater may read for these markets'), F.mono(10), W - 28).slice(0, 2).forEach((l, k) => text(g, l, cM, y + 15 + k * 14, F.mono(10), map('#5e5b53'), 'left', 1))
        y += ROW_P; continue
      }
      for (const c of calls) {
        const dec = decimals.get(c.marketId) ?? 4
        g.fillStyle = map('#1e1a0f'); g.fillRect(0, y + ROW_P - 1, W, 1)
        text(g, names.get(c.marketId) ?? c.marketId, cM, y + 14, F.mono(12, 700), map('#fffefb'))
        text(g, banks.get(c.bankId)?.researchName ?? c.bankId, cM, y + 33, F.sans(11), map('#a09d94'))
        chip(cC, y + 14, c.bias)
        text(g, quarterLabel(c.horizon), cC, y + 33, F.mono(11), map('#8c8881'))
        text(g, mv(cls, c.change), rE, y + 14, F.mono(12, 700), sign(c.change), 'right')
        text(g, fmtN(c.forecast, dec), rF, y + 33, F.mono(11), map('#fffdfa'), 'right')
        text(g, fmtN(c.spot, dec), rE, y + 33, F.mono(11), map('#a09d94'), 'right')
        y += ROW_P
      }
    }
  }, [groups, infos, banks, decimals, names])
  return <canvas ref={ref} className="pk-canvas" />
}

// ------------------------------------------------------------------------------------------------ page
export default function BankPositioningPage() {
  useThemeRevision()
  const active = usePageActive()
  const [rootRef, W, H] = useWidth<HTMLDivElement>()
  const phone = W > 0 && W < 760
  const [view, setView] = useState(hook('DW_BANKPOS_VIEW') === '1' ? 1 : 0)
  const [infos, setInfos] = useState<ClassInfo[]>([])
  const [summaries, setSummaries] = useState<Partial<Record<AssetClass, ClassSummary>>>({})
  const [groups, setGroups] = useState<[AssetClass, Call[]][]>([])
  const [spots, setSpots] = useState<string[]>([])
  const [allF, setAllF] = useState<Forecast[]>([])
  const [included, setIncluded] = useState<string[]>([])
  const [ferror, setFerror] = useState('')
  const [library, setLibrary] = useState(0)
  const [bankMap, setBankMap] = useState(new Map<string, Bank>())
  const [mkts, setMkts] = useState<{ dec: Map<string, number>; name: Map<string, string> }>({ dec: new Map(), name: new Map() })
  const [overlay, setOverlay] = useState<string | null>(null)
  const [hoverBtn, setHoverBtn] = useState(hook('DW_BANKPOS_BTNHOVER') === '1' ? 0 : -1)
  const [linkOnly, setLinkOnly] = useState(23)
  useEffect(() => {
    forecasts.classes().then(setInfos).catch(console.error)
    forecasts.spotSymbols().then(setSpots).catch(console.error)
    banksApi.list().then((l) => {
      setBankMap(new Map(l.map((b) => [b.id, b])))
      setLinkOnly(l.filter((b) => b.research === 'linkOnly' || b.research === 'excluded').length - 5)
    }).catch(console.error)
    forecasts.markets().then((m) => setMkts({ dec: new Map(m.map((x) => [x.id, x.decimals])), name: new Map(m.map((x) => [x.id, x.name])) })).catch(console.error)
  }, [])
  const quotes = useQuotes(spots)
  // a recompute runs after every burst of quotes; what came back unchanged keeps its old object, so the page, the
  // cards and the calls table are not rendered and painted again for the same values
  const keep = <T,>(prev: T, next: T): T => (JSON.stringify(prev) === JSON.stringify(next) ? prev : next)
  const recompute = useCallback(async () => {
    try {
      // 14 independent reads asked together, not one after another
      const [st, f, per] = await Promise.all([
        forecasts.state(),
        forecasts.get(),
        Promise.all(ASSET_CLASSES.map((c) => Promise.all([forecasts.calls(c), forecasts.summary(c)]))),
      ])
      setIncluded((p) => keep(p, st.banksIncluded)); setFerror(st.error)
      setAllF((p) => keep(p, f))
      const out: Partial<Record<AssetClass, ClassSummary>> = {}
      const gs: [AssetClass, Call[]][] = []
      ASSET_CLASSES.forEach((c, i) => { gs.push([c, per[i][0]]); out[c] = per[i][1] })
      setSummaries((p) => {
        const o: Partial<Record<AssetClass, ClassSummary>> = {}
        let changed = Object.keys(p).length !== Object.keys(out).length
        for (const c of ASSET_CLASSES) if (c in out) { o[c] = keep(p[c], out[c]); changed ||= o[c] !== p[c] }
        return changed ? o : p
      })
      setGroups((p) => keep(p, gs))
    } catch (e) { console.error('[bank-positioning]', e) }
  }, [])
  const timer = useRef<number | null>(null)
  // quotes arrive in bursts: recompute at most every 300 ms
  useEffect(() => {
    if (!active) return
    if (timer.current) return
    timer.current = window.setTimeout(() => { timer.current = null; recompute() }, 300)
  }, [quotes, active, recompute])
  useEffect(() => {
    if (!active) return
    forecasts.refresh().then(recompute).catch(console.error)
    research.refresh().catch(() => {})
    research.info().then((i) => setLibrary(i.librarySize)).catch(() => {})
  }, [active, recompute])
  useShownEvent('banks', (e: { kind: string }) => { if (e.kind === 'forecasts') recompute() })
  useEvent('research', () => research.info().then((i) => setLibrary(i.librarySize)).catch(() => {}))
  useEffect(() => {
    const ov = hook('DW_BANKPOS_OVERLAY')
    if (ov && active) setTimeout(() => setOverlay(ov === '1' ? '' : ov), 1500)
  }, [active])

  // ------------------------------------------------------------------------ header geometry
  const titleText = W < 1200 ? tb('BANK POSITIONING') : tb('BANK POSITIONING — RESEARCH DESK CALLS & FORECASTS')
  const headerH = phone ? 128 : 44
  const geo = useMemo(() => {
    const c = document.createElement('canvas').getContext('2d')!
    const m = (s: string, f: string, ls = 0) => measure(c, s, f, ls)
    if (phone) {
      const fb = [10, 44, W - 20, 34], db = [10, 86, Math.floor((W - 20) / 2), 34]
      return { fb, db, cb: [db[0] + db[2], 86, W - 10 - (db[0] + db[2]), 34] }
    }
    const x = 50 + m(titleText, F.mono(11), 1.7) + 38
    const fw = Math.max(175, Math.ceil(m(tb('FX BANK FORECASTS'), F.mono(12, 700), 1.1) + 35))
    const fb = [Math.round(x), 10, fw, 24]
    const dw = Math.max(68, Math.ceil(m(tb('DESK'), F.mono(12, 700), 1.1) + 32))
    const db = [fb[0] + fw + 21, 10, dw, 24]
    const cw = Math.max(110, Math.ceil(m(tb('ALL CALLS'), F.mono(12, 700), 1.1) + 34))
    return { fb, db, cb: [db[0] + dw, 10, cw, 24] }
  }, [W, phone, titleText])
  const inR = (r: number[], x: number, y: number) => x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]
  let rev: string | null = null
  for (const f of allF) if (f.revised && (!rev || f.revised > rev)) rev = f.revised
  const header = useCanvas((g, w, h) => {
    const hg = g.createLinearGradient(0, 0, 0, h); hg.addColorStop(0, map('#181004')); hg.addColorStop(1, map('#100800'))
    g.fillStyle = hg; g.fillRect(0, 0, w, h); g.fillStyle = map('#4b482c'); g.fillRect(0, h - 1, w, 1)
    g.strokeStyle = map('#dfd28a'); g.lineWidth = 1.2; g.lineJoin = 'round'
    g.beginPath(); g.moveTo(13, 19); g.lineTo(19, 15); g.lineTo(25, 19); g.closePath()
    for (let i = 0; i < 3; i++) { g.moveTo(15 + i * 4, 21); g.lineTo(15 + i * 4, 26) }
    g.moveTo(13, 27); g.lineTo(25, 27); g.stroke()
    g.fillStyle = map('#827e3b'); g.beginPath(); g.arc(38, 21, 2.5, 0, 7); g.fill()
    g.textBaseline = 'alphabetic'; g.textAlign = 'left'
    g.font = F.mono(11); (g as any).letterSpacing = '1.7px'; g.fillStyle = map('#615d54'); g.fillText(titleText, 50, 25); (g as any).letterSpacing = '0px'
    const fb = geo.fb
    g.strokeStyle = hoverBtn === 0 ? map('#8a7a30') : map('#4a3f0c'); g.fillStyle = map('#383004'); g.lineWidth = 1
    roundRect(g, fb[0] + 0.5, fb[1] + 0.5, fb[2] - 1, fb[3] - 1, 2); g.fill(); g.stroke()
    { const ox = fb[0] + 9, oy = fb[1] + fb[3] / 2 + 5
      g.strokeStyle = map('#f6df97'); g.lineWidth = 1.2; g.beginPath(); g.moveTo(ox, oy - 10); g.lineTo(ox, oy); g.lineTo(ox + 10, oy)
      g.moveTo(ox + 2, oy - 3); g.lineTo(ox + 5, oy - 6); g.lineTo(ox + 7, oy - 4); g.lineTo(ox + 10, oy - 8); g.stroke() }
    text(g, tb('FX BANK FORECASTS'), fb[0] + 25, fb[1] + fb[3] / 2, F.mono(12, 700), map('#f6df97'), 'left', 1.1)
    const db = geo.db, cb = geo.cb
    g.strokeStyle = map('#2b2a1d'); g.fillStyle = map('#140f05'); roundRect(g, db[0] + 0.5, db[1] + 0.5, db[2] + cb[2] - 1, db[3] - 1, 2); g.fill(); g.stroke()
    const on = view === 0 ? db : cb
    g.fillStyle = map('#fcd808'); roundRect(g, on[0], on[1], on[2], on[3], 2); g.fill()
    for (let i = 0; i < 2; i++) {
      const r = i === 0 ? db : cb, act = i === view
      const c = act ? (isDefault() ? '#0c0601' : onAccent()) : hoverBtn === i + 1 ? map('#d8d2c4') : map('#979289')
      g.strokeStyle = c; g.lineWidth = 1.1
      const ix = r[0] + 13, iy = r[1] + r[3] / 2
      if (i === 0) for (let k = 0; k < 4; k++) g.strokeRect(ix - 5 + (k % 2) * 5.5, iy - 5 + Math.floor(k / 2) * 5.5, 4, 4)
      else { g.strokeRect(ix - 5, iy - 5, 10, 10); g.beginPath(); g.moveTo(ix - 5, iy - 1.5); g.lineTo(ix + 5, iy - 1.5); g.moveTo(ix - 1.5, iy - 1.5); g.lineTo(ix - 1.5, iy + 5); g.stroke() }
      text(g, i === 0 ? tb('DESK') : tb('ALL CALLS'), r[0] + 24, iy, F.mono(12, act ? 700 : 500), c, 'left', 1.1)
    }
    const revT = rev ? tb('FORECAST TABLES REVISED %1', revLabel(rev, 'd MMM')) : tb('UPDATED WITH EVERY NEW BANK TABLE')
    let bt = tb('• %1 NOTES ARCHIVED · %2', library, revT)
    const bf = F.mono(10, 700)
    const low = w < 1024
    const leftLimit = low ? 10 + measure(g, tb('All calls'), F.mono(12, 500), 2) : cb[0] + cb[2]
    if (w - 14 - measure(g, bt, bf, 0.8) - 16 < leftLimit + 16) bt = tb('• %1 NOTES · %2', library, rev ? tb('REVISED %1', revLabel(rev, 'd MMM')) : '')
    if (!low) {
      const bw = measure(g, bt, bf, 0.8) + 16, bx = w - 14 - bw
      g.strokeStyle = map('#7a6a1a'); g.fillStyle = map('#3f3500'); roundRect(g, bx + 0.5, 13.5, bw - 1, 19, 2); g.fill(); g.stroke()
      text(g, bt, bx + bw / 2, 23, bf, map('#fae8a1'), 'center', 0.8)
    }
  }, [W, view, hoverBtn, geo, library, rev, titleText])
  const low = W < 1024
  const revT2 = rev ? tb('FORECAST TABLES REVISED %1', revLabel(rev, 'd MMM')) : tb('UPDATED WITH EVERY NEW BANK TABLE')
  const badgeLow = useMemo(() => {
    let bt = tb('• %1 NOTES ARCHIVED · %2', library, revT2)
    const c = document.createElement('canvas').getContext('2d')!
    if (W - 14 - measure(c, bt, F.mono(10, 700), 0.8) - 16 < 10 + measure(c, tb('All calls'), F.mono(12, 500), 2) + 16)
      bt = tb('• %1 NOTES · %2', library, rev ? tb('REVISED %1', revLabel(rev, 'd MMM')) : '')
    return bt
  }, [W, library, revT2, rev])

  // ------------------------------------------------------------------------ desk layout
  const bodyTop = phone ? 166 : 83
  const cols = W >= 2400 ? 6 : W >= 1280 ? 3 : phone ? 1 : 2
  const rows = Math.ceil(6 / cols)
  const cw = (W - 20 - 11 * (cols - 1)) / cols
  const notesTop = 3 + rows * 203 - 13 + 25
  const notesW = Math.min(W - 24, 1000)
  const howText = tb("A call is computed by Deepwater, not taken from a bank: each bank's published forecast for the next quarter end is compared with today's price. LONG = forecast above spot by more than the class threshold (G10 FX 1%, Asia & EM FX 1.5%, commodities and indices 3%, crypto 5%), SHORT = below, RANGE = within. Rates: forecast yield 0.15 pt below today's = LONG bonds.")
  const incNames = included.map((id) => bankMap.get(id)?.researchName).filter(Boolean)
  const banksText = tb('Read: %1 (forecast tables: FX, commodities, US Treasuries; reuse allowed with attribution, © ING Bank N.V.). Not read: TD Economics, MUFG Research, KBC Economics (terms forbid automated access, quoting or deep links), Scotiabank, Commerzbank (forecast tables public but no reproduction allowed). %2 other banks checked: their terms allow links only — see News › Bank Research › DATA.%3',
    incNames.length ? incNames.join(', ') : 'ING THINK', linkOnly, ferror ? '  ⚠ ' + ferror : '')
  const wide = W >= 1900
  const forced = Number(hook('DW_BANKPOS_HOVER') ?? -1)
  const deskRef = useRef<HTMLDivElement>(null)
  const callsRef = useRef<HTMLDivElement>(null)
  useEffect(() => {
    const sc = Number(hook('DW_BANKPOS_SCROLL') || 0)
    if (sc > 0) setTimeout(() => { const el = view === 0 ? deskRef.current : callsRef.current; if (el) el.scrollTop = sc }, 2500)
  }, [])
  const noteStyle: React.CSSProperties = { font: '10px var(--mono)', letterSpacing: 0.4, color: map('#6b675e'), lineHeight: '14px', whiteSpace: 'pre-wrap' }
  const noteHead: React.CSSProperties = { font: '700 9px var(--mono)', letterSpacing: 2, color: map('#8a7e4a') }
  const callsH = callsHeight(groups, W - 20 < 520)
  const pickClass = (cls: AssetClass) => {
    setView(1)
    setTimeout(() => { if (callsRef.current) callsRef.current.scrollTop = groupTop(groups, cls, W - 20 < 520) }, 0)
  }
  return (
    <PkPage>
      <div ref={rootRef} style={{ position: 'absolute', inset: 0, background: map('#050402') }}>
        <svg style={{ position: 'absolute', inset: 0, width: '100%', height: '100%' }}>
          <defs>
            <pattern id="bp-hex" width={58.89} height={102} patternUnits="userSpaceOnUse">
              <path d="M29.44 -17 L58.89 0 L58.89 34 L29.44 51 L0 34 L0 0 Z M29.44 51 L29.44 85 M0 102 L0 85 L29.44 68 L58.89 85 L58.89 102" fill="none" stroke={alpha(map('#ffdc8c'), 4)} />
            </pattern>
            <radialGradient id="bp-vig" cx="50%" cy="20%" r="80%"><stop offset="0" stopColor={alpha(map('#1e1604'), 40)} /><stop offset="1" stopColor="rgba(0,0,0,0)" /></radialGradient>
          </defs>
          <rect width="100%" height="100%" fill="url(#bp-hex)" /><rect width="100%" height="100%" fill="url(#bp-vig)" />
        </svg>
        <canvas ref={header} style={{ position: 'absolute', left: 0, top: 0, width: '100%', height: headerH, cursor: hoverBtn >= 0 ? 'pointer' : 'default' }}
          onMouseMove={(e) => { const r = e.currentTarget.getBoundingClientRect(), x = e.clientX - r.left, y = e.clientY - r.top
            setHoverBtn(inR(geo.fb, x, y) ? 0 : inR(geo.db, x, y) ? 1 : inR(geo.cb, x, y) ? 2 : -1) }}
          onMouseLeave={() => setHoverBtn(hook('DW_BANKPOS_BTNHOVER') === '1' ? 0 : -1)}
          onClick={(e) => { const r = e.currentTarget.getBoundingClientRect(), x = e.clientX - r.left, y = e.clientY - r.top
            if (inR(geo.fb, x, y)) setOverlay(''); else if (inR(geo.db, x, y)) setView(0); else if (inR(geo.cb, x, y)) setView(1) }} />
        {!phone ? <i className="pk-cursor fast" style={{ position: 'absolute', top: 14, height: 13, width: 7, left: 50 + (W ? measureTitle(titleText) : 0) + 3, background: map('#f5e692') }} /> : null}
        {W < 1200 && !phone ? <Tip text={tb('Bank positioning — research desk calls & forecasts')}><div style={{ position: 'absolute', left: 0, top: 0, width: geo.fb[0], height: 44 }} /></Tip> : null}
        {low ? <span className="pk-badge" style={{ position: 'absolute', right: 14, top: phone ? 138 : 55, height: 20, font: '700 10px var(--mono)', letterSpacing: 0.8, color: map('#fae8a1'), background: map('#3f3500'), borderColor: map('#7a6a1a') }}>{badgeLow}</span> : null}
        <div style={{ position: 'absolute', left: 10, top: (phone ? 154 : 70) - 12, font: '500 12px var(--mono)', letterSpacing: 2, color: map('#e2d59c') }}>{view === 0 ? tb('Markets') : tb('All calls')}</div>
        {view === 0 ? (
          <div ref={deskRef} className="pk-scroll" style={{ position: 'absolute', left: 0, right: 0, top: bodyTop, bottom: 0 }}>
            <div style={{ position: 'relative', height: notesTop + 160 + (wide ? 24 + callsH : 0) + 16 }}>
              {infos.map((info, i) => {
                const r = Math.floor(i / cols), c = i % cols
                const x = Math.floor(10 + c * (cw + 11)), y = 3 + r * 203, h = r === 0 ? 190 : 192
                return <MarketCard key={info.cls} info={info} s={summaries[info.cls]} forced={forced === i} onClick={() => pickClass(info.cls)}
                  style={{ left: x, top: y - KLIFT, width: Math.floor(cw), height: h + KLIFT }} />
              })}
              <div style={{ position: 'absolute', left: 12, top: notesTop - 9, width: notesW }}>
                <div style={noteHead}>{tb('HOW TO READ')}</div>
                <div style={{ ...noteStyle, marginTop: 4 }}>{howText}</div>
                <div style={{ ...noteHead, marginTop: 12 }}>{tb('BANKS')}</div>
                <div style={{ ...noteStyle, marginTop: 4 }}>{banksText}</div>
              </div>
              {wide ? (
                <>
                  <div style={{ position: 'absolute', left: 10, top: notesTop + 160 + 4, font: '500 12px var(--mono)', letterSpacing: 2, color: map('#e2d59c') }}>{tb('All calls')}</div>
                  <div style={{ position: 'absolute', left: 10, right: 10, top: notesTop + 160 + 24, height: callsH }}>
                    <CallsTable groups={groups} infos={infos} banks={bankMap} decimals={mkts.dec} names={mkts.name} />
                  </div>
                </>
              ) : null}
            </div>
          </div>
        ) : (
          <div ref={callsRef} className="pk-scroll" style={{ position: 'absolute', left: 10, right: 10, top: bodyTop + 3, bottom: 10 }}>
            <div style={{ height: callsH }}><CallsTable groups={groups} infos={infos} banks={bankMap} decimals={mkts.dec} names={mkts.name} /></div>
          </div>
        )}
        {overlay != null ? <ForecastOverlay W={W} H={H} initialPair={overlay} banks={bankMap} onClose={() => setOverlay(null)} /> : null}
      </div>
    </PkPage>
  )
}
function measureTitle(s: string) { const c = document.createElement('canvas').getContext('2d')!; return measure(c, s, F.mono(11), 1.7) }
