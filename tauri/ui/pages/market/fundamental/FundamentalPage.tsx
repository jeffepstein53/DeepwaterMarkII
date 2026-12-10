// Market › Fundamental Heatmap (port of the Qt app's src/pages/market/fundamental): the eight major currencies scored on
// six fundamentals (rates, inflation, growth, labour, activity, sentiment), a macro file per currency (policy rate, last
// move, next meeting, inflation vs target, 5Y–MAX history charts), a rule-based AUTOMATED READ, a pair comparator and the
// 8×6 heatmap. Scores: fundamental.scores (dw-economy). Setting: market.fundamental.ccy.
// Hooks: DW_FUND_CCY=<ccy>, DW_FUND_SCROLL=<px>, DW_FUND_HOVER=x,y (page coordinates: a history chart or a heatmap cell),
// DW_FUND_DETAIL=1, DW_FUND_OTHER=<ccy>, DW_FUND_FRESH=1 (keep the gold "just selected" border), DW_FUND_REVEAL=<0..1>.
import { useEffect, useMemo, useRef, useState } from 'react'
import { hook, Ticker, useInterval, usePage, useShownEvent } from '../../../core/page'
import { useSetting } from '../../../core/settings'
import { useThemeRevision } from '../../../core/theme'
import { locale } from '../../../core/i18n'
import { fundamentalScores, fundamentalCompare, fundamentalRead, type Fundamentals, type Comparison, type Reading, type Release } from '../../../api/fundamental'
import { macroEnsure } from '../../../api/macro'
import { checksList } from '../../../api/rates'
import { instruments } from '../../../core/quotes'
import { useLinked, useLinkSend } from '../../../widgets/links'
import { Painted, useSize, compact as isCompact } from '../kit/Painted'
import type { CanvasRef } from '../../../core/canvas'
import { drawFlag, useImages } from '../kit/images'
import { M, adv, text, textIn, fill, elide, ellipse, poly, wrapLines, lineH, alpha, mix, fixed, AL, R, inR, ok, dash, type G } from '../kit/qp'
import { col, tw, mono, sans, prose, bankShortName } from './style'
import { CardStrip, stripHeight, HistoryChart, PolicyFrame, policyPhoneHeight, PHONE_CHART_H, PHONE_TOP, ReadCard, readHeight, ComparatorCard, CMP_HEIGHT,
  HeatmapCard, heatHeight, heatPhoneHeight } from './widgets'
import '../market.css'

const RULES = 'Level = 100 × mean of six oriented signals (−1…+1, positive = supports the currency). Score = level − mean level of the eight currencies (FX is relative); BULLISH ≥ +8, BEARISH ≤ −8.\n' +
  'RATES 0.7 × last move (hike +1, hold 0, cut −1) + 0.3 × tanh(real rate / 2).\n' +
  'INFLATION 0.7 × tanh(CPI − target) + 0.3 × trend; above target supports (hawkish bank).\n' +
  'GROWTH 0.7 × tanh(GDP q/q / 0.4) + 0.3 × trend.  LABOUR −0.7 × tanh(Δ unemployment / 0.15) − 0.3 × tanh(z vs 5 y).\n' +
  'ACTIVITY 0.7 × tanh((PMI − 50) / 3) + 0.3 × trend.  SENTIMENT 0.6 × tanh(Δ confidence / 2 × median Δ) + 0.4 × tanh(z vs 5 y).\n' +
  'Cell shade: ≥ 0.5 bright teal, ≥ 0.15 dim teal, ±0.15 grey, ≤ −0.15 dim red, ≤ −0.5 red. Computed by Deepwater.'
const FOOTER = 'LATEST PUBLISHED RELEASES (OFFICIAL AGENCIES, CENTRAL BANKS, BIS) · ▲▼ COLOUR = WHETHER THE FIGURE SUPPORTS THE CURRENCY (LOWER UNEMPLOYMENT SUPPORTS IT) · SCORE = MEAN OF SIX ORIENTED SIGNALS'
const YEARS = [5, 10, 20, 0]
const ok2 = (r: Release | undefined) => !!r && ok(r.value)
const CCYS = ['USD', 'EUR', 'GBP', 'JPY', 'CHF', 'CAD', 'AUD', 'NZD']

export default function FundamentalPage() {
  useThemeRevision()
  useImages()
  const page = usePage()
  const [data, setData] = useState<Fundamentals | null>(null)
  const [savedSel, setSavedSel] = useSetting<string>('market.fundamental.ccy', '')
  const [sel, setSel] = useState<string>(savedSel)
  const [auto, setAuto] = useState(false)
  const [fresh, setFresh] = useState(true)
  const [other, setOther] = useState('USD')
  const [cmp, setCmp] = useState<Comparison | null>(null)
  const [reading, setReading] = useState<Reading | null>(null)
  const [checks, setChecks] = useState(new Map<string, { differs: boolean; tip: string }>())
  const [range, setRange] = useState(1)
  const [detail, setDetail] = useState(false)
  const [replay, setReplay] = useState(0)
  const [hoverHook, setHoverHook] = useState<{ x: number; y: number } | null>(null)
  const scrollRef = useRef<HTMLDivElement>(null)
  const [rootRef, PW] = useSize<HTMLDivElement>()

  const load = () => {
    fundamentalScores().then(setData).catch(console.error)
    checksList().then((c) => setChecks(new Map(c.items.map((i) => [i.ccy + '|' + i.figure, { differs: i.verdict === 'Differ', tip: i.tip }])))).catch(() => {})
  }
  useEffect(() => { if (page.active) { macroEnsure().catch(() => {}); load() } }, [page.active])
  useShownEvent('macro', load)
  useShownEvent('centralbanks', load)

  const ready = !!data?.ready
  const scores = useMemo(() => {
    if (data && ready && data.scores.length) return data.scores
    const metas = data?.metas ?? []
    return (metas.length ? metas.map((m) => m.ccy) : ['USD', 'EUR', 'GBP', 'JPY', 'CHF', 'CAD', 'AUD', 'NZD']).map((ccy) => ({
      ccy, sig: new Array(6).fill(0).map(() => ({ word: '—', wordShown: '—', sub: '', value: null, shade: 'Missing' as const, why: '' })), available: 0, level: null, score: null, bias: '—', biasShown: '—', rank: 0 }))
  }, [data, ready])
  // strongest currency by default (kept re-picking until a real strongest exists)
  useEffect(() => {
    if (!data) return
    const isMeta = (c: string) => data.metas.some((m) => m.ccy === c)
    if (!sel || !isMeta(sel) || auto) {
      const scored = ready && data.scores.length > 0 && ok(data.scores[0].score)
      setSel(scored ? data.scores[0].ccy : 'USD'); setAuto(!scored)
    }
  }, [data])
  // on a custom tab, linked by instrument (widgets/links.ts): the pair of two of the eight (EURUSD) shows its base
  // currency's file compared with its quote currency; the currency picked (or the one compared with) is sent as the pair
  // of the instruments list made of the two (EUR + USD: EURUSD, JPY + USD: USDJPY)
  const [fxPairs, setFxPairs] = useState<string[]>([])
  useEffect(() => { instruments().then((l) => setFxPairs(l.filter((i) => i.category === 'Forex').map((i) => i.symbol))).catch(() => {}) }, [])
  const pairOf = (a: string, b: string) => fxPairs.find((s) => s === a + b) ?? fxPairs.find((s) => s === b + a) ?? ''
  const majors = data?.metas.length ? data.metas.map((m) => m.ccy) : CCYS
  useLinked('instrument', [pairOf(sel, other), (v: string) => {
    const b = v.slice(0, 3), q = v.slice(3)
    setAuto(false)
    if (b !== sel) setReplay((n) => n + 1)
    setSel(b); setOther(q); setFresh(true)
  }], (v) => (v.length === 6 && v.slice(0, 3) !== v.slice(3) && majors.includes(v.slice(0, 3)) && majors.includes(v.slice(3)) ? v : null))
  const send = useLinkSend('instrument')
  const sendPair = (a: string, b: string) => { const s = pairOf(a, b); if (send && s) send(s) }
  const pick = (c: string) => {
    setAuto(false); select(c)
    sendPair(c, c !== sel ? (c === 'USD' ? 'EUR' : 'USD') : other)
  }
  const pickOther = (o: string) => { setOther(o); sendPair(sel, o) }
  const select = (c: string) => {
    if (c !== sel) { setReplay((n) => n + 1); if (c !== sel) setOther(c === 'USD' ? 'EUR' : 'USD') }
    setSel(c); setFresh(true)
  }
  useEffect(() => { if (sel && !auto) setSavedSel(sel) }, [sel, auto])
  useEffect(() => { if (!hook('DW_FUND_FRESH')) { const t = setTimeout(() => setFresh(false), 1500); return () => clearTimeout(t) } }, [sel, fresh])
  useEffect(() => { if (sel) setOther((o) => (o === sel ? (sel === 'USD' ? 'EUR' : 'USD') : o)) }, [sel])
  // an answer for a currency (or pair) no longer selected is dropped
  useEffect(() => {
    if (!sel) return
    let live = true
    fundamentalRead(sel).then((r) => { if (live) setReading(r) }).catch(() => { if (live) setReading(null) })
    return () => { live = false }
  }, [sel, data])
  useEffect(() => {
    if (!sel || !ready) { setCmp(null); return }
    let live = true
    fundamentalCompare(sel, other).then((c) => { if (live) setCmp(c) }).catch(() => { if (live) setCmp(null) })
    return () => { live = false }
  }, [sel, other, data, ready])

  // hooks
  const hooked = useRef(false)
  useEffect(() => {
    if (hooked.current || !data) return
    hooked.current = true
    const c = hook('DW_FUND_CCY')?.toUpperCase()
    if (c && data.metas.some((m) => m.ccy === c)) { setAuto(false); setSel(c); if (hook('DW_FUND_REVEAL')) setReplay((n) => n + 1) }
    const o = hook('DW_FUND_OTHER')?.toUpperCase()
    if (o) setTimeout(() => setOther(o), 50)
    if (hook('DW_FUND_DETAIL') === '1') setDetail(true)
    const sc = hook('DW_FUND_SCROLL')
    if (sc) for (const ms of [200, 3000]) setTimeout(() => { if (scrollRef.current) scrollRef.current.scrollTop = Number(sc) }, ms)
    const hv = hook('DW_FUND_HOVER')
    if (hv) { const [x, y] = hv.split(',').map(Number); setTimeout(() => setHoverHook({ x, y }), 900) }
  }, [data])

  const inputs = data?.inputs.find((i) => i.ccy === sel) ?? null
  const meta = data?.metas.find((m) => m.ccy === sel)
  const status = ready ? tw('No releases for %1', sel) : data?.status ?? ''
  const t0 = useRef(performance.now())
  // the blinking cursors and the pulsing dot: only the strip (Ticker) and the label's block are painted again, the
  // page is not rendered again 4 times a second
  const elapsed = () => performance.now() - t0.current

  // ------------------------------------------------------------------ layout (Content::place)
  const width = PW || 1600
  const phone = isCompact(width)
  const cw = Math.min(width, 2560), x0 = Math.floor((width - cw) / 2), stacked = cw < 1240
  const rightW = stacked ? 0 : cw <= 1728 ? 429 : Math.min(640, 429 + Math.floor((cw - 1728) / 4))
  const leftW = stacked ? cw - 28 : cw - 14 - rightW - 12 - 14
  const dy = phone ? stripHeight(cw) - 93 : 0
  type B = [number, number, number, number]
  const box: Record<string, B> = {}
  let chartsIn: [B, B]
  let y: number
  if (phone) {
    const w = width, lw = w - 28
    box.strip = [0, 16, w, stripHeight(w)]
    box.policy = [14, 200 + dy, lw, policyPhoneHeight()]
    chartsIn = [[11, PHONE_TOP, lw - 22, PHONE_CHART_H], [11, PHONE_TOP + PHONE_CHART_H + 10, lw - 22, PHONE_CHART_H]]
    y = 200 + dy + policyPhoneHeight() + 15
    const rh = readHeight(reading, lw)
    box.read = [14, y, lw, rh]; y += rh + 12
    box.cmp = [14, y, lw, CMP_HEIGHT]; y += CMP_HEIGHT + 15
    box.heat = [14, y, lw, heatPhoneHeight(8)]
  } else {
    box.strip = [x0, 16, cw, 93]
    const chartW = Math.floor((leftW - 34) / 2), chartH = chartW <= 700 ? 281 : Math.min(440, 281 + Math.floor((chartW - 700) * 0.35))
    const ph = 186 + chartH + 9
    box.policy = [x0 + 14, 200, leftW, ph]
    const w2 = Math.floor((leftW - 22 - 12) / 2)
    chartsIn = [[11, 186, w2, ph - 186 - 9], [11 + w2 + 12, 186, leftW - 22 - 12 - w2, ph - 186 - 9]]
    y = 200 + ph + 15
    if (stacked) {
      const half = Math.floor((leftW - 12) / 2), rh = readHeight(reading, half)
      box.read = [x0 + 14, y, half, rh]; box.cmp = [x0 + 14 + half + 12, y, leftW - half - 12, CMP_HEIGHT]
      y += Math.max(rh, CMP_HEIGHT) + 15
    } else {
      const rx = x0 + cw - 14 - rightW, rh = readHeight(reading, rightW)
      box.read = [rx, 121, rightW, rh]; box.cmp = [rx, 121 + rh + 11, rightW, CMP_HEIGHT]
    }
    box.heat = [x0 + 14, y, leftW, heatHeight(8)]
  }
  // detail rows
  const detailRows = (() => {
    const rows: { name: string; latest: string; previous: string; period: string; released: string; source: string }[] = []
    const i = inputs
    if (!i) return rows
    const mon = (iso: string) => { const d = new Date(iso.slice(0, 10) + 'T12:00:00Z'); return `${new Intl.DateTimeFormat(locale(), { month: 'short', timeZone: 'UTC' }).format(d)} ${d.getUTCFullYear()}` }
    const add = (n: string, r: Release, unit: string, dec: number) => {
      const v = (x: number | null) => (ok(x) ? fixed(x, dec) + unit : dash)
      rows.push({ name: n, latest: v(r.value), previous: v(r.previous), period: r.period ? mon(r.period) : dash, released: r.released ? r.released.slice(0, 10) : dash,
        source: !ok2(r) && r.note ? r.note : r.source || dash })
    }
    if (ok(i.policyRate)) rows.push({ name: tw('Policy rate'), latest: fixed(i.policyRate, 2) + '%', previous: ok(i.priorRate) ? fixed(i.priorRate, 2) + '%' : dash, period: dash,
      released: i.lastDecision ? i.lastDecision.slice(0, 10) : dash, source: i.rateSource || i.policySource })
    add(tw('Headline CPI y/y'), i.cpi, '%', 1); add(tw('Core CPI y/y'), i.coreCpi, '%', 1); add(tw('GDP q/q'), i.gdp, '%', 1); add(tw('Unemployment rate'), i.unemployment, '%', 1)
    add(i.activityName === 'PMI' ? tw('PMI manufacturing') : i.activityName === 'BCI' ? tw('Business confidence (OECD, 100 = avg)') : i.activityName, i.activity, '', 1)
    add(tw('Consumer confidence (OECD, 100 = avg)'), i.confidence, '', 1)
    add(tw('Retail sales y/y'), i.retail, '%', 2)
    return rows
  })()
  const detailLabel = (detail ? '▾ ' : '▸ ') + tw('%1 RELEASE DETAIL', sel)
  const btn = R(x0 + 14, box.heat[1] + box.heat[3] + 16, adv(mono(10, 400, 3), '▸ ' + tw('%1 RELEASE DETAIL', sel)) + 24, phone ? 34 : 22)
  const rowH = phone ? 40 : 24
  const detailH = detail ? 34 + detailRows.length * rowH + 8 : 0
  const footF = mono(9, 400, 1.5), methodF = prose(12)
  const footH = wrapLines(footF, tw(FOOTER), cw - 28).length * lineH(footF)
  const methodText = tw(RULES).replace(/\n/g, '  ')
  const methodH = wrapLines(methodF, methodText, cw - 28).length * lineH(methodF)
  const height = Math.floor(btn.y + btn.h) + 8 + detailH + 6 + footH + 6 + methodH + 24

  const ccyTitle = meta ? (['RBA', 'RBNZ', 'ECB', 'SNB', 'BOC'].includes(meta.bankShort) ? bankShortName(meta.bankShort).toUpperCase() : tw(meta.bankTitle)) : sel
  const target = meta ? meta.target : 2, tl = meta ? meta.targetLabel : '2%'
  const pageHover = (b: B, inner: B) => hoverHook ? { x: hoverHook.x - b[0] - inner[0], y: hoverHook.y - 37 - b[1] - inner[1] + (scrollRef.current?.scrollTop ?? 0) } : null
  const abs = (b: B) => ({ position: 'absolute' as const, left: b[0], top: b[1], width: b[2], height: b[3] })
  const c = col()
  // the label's blinking cursor: only its block is painted again (by the page canvas's own paint, clipped), not the
  // whole page canvas twice a second
  const fileCanvas = useRef<CanvasRef | null>(null)
  const cursor2 = useRef(true)
  useInterval(() => {
    const on = Math.floor((elapsed() + 350) / 500) % 2 === 0
    if (on === cursor2.current) return
    cursor2.current = on
    const lab = tw('MACRO FILE · %1', meta ? tw(meta.country) : sel)
    fileCanvas.current?.repaintRect(x0 + 14 + Math.floor(adv(mono(10, 400, 3), lab)) + 2, 120 + dy, 7, 12)
  }, 250)
  return (
    <div className="mk-page" style={{ background: c.page }}>
      <div ref={rootRef} style={{ position: 'absolute', inset: 0, pointerEvents: 'none' }} />
      <div style={{ position: 'absolute', left: 0, right: 0, top: 0, height: 37 }}>
        <Ticker ms={250}>{() => { const el = elapsed(), cursorOn = Math.floor(el / 500) % 2 === 0, pulse = (el / 1000) * Math.PI; return (
        <Painted deps={[cursorOn, Math.round(pulse * 4), width]} tip={(x, y2) => (y2 < 36 && x > width - 360 ? tw(RULES) : '')} paint={(g, W) => {
          const gr = g.createLinearGradient(0, 0, 0, 36); gr.addColorStop(0, M('#110c03')); gr.addColorStop(1, M('#161004'))
          fill(g, R(0, 0, W, 36), gr); fill(g, R(0, 36, W, 1), c.stripRule)
          g.strokeStyle = M('#d4b020'); g.lineWidth = 1
          poly(g, [[13.5, 14], [19.5, 10.5], [25.5, 14]]); g.stroke()
          g.beginPath(); for (const x of [15.5, 19.5, 23.5]) { g.moveTo(x, 15); g.lineTo(x, 20) } g.moveTo(13, 21.5); g.lineTo(26, 21.5); g.stroke()
          const a = 0.55 + 0.45 * Math.sin(pulse)
          ellipse(g, 38, 17, 5, 5, alpha(c.goldDot, 70 * a)); ellipse(g, 38, 17, 2.6, 2.6, mix(c.goldDot, M('#6a6418'), 1 - a))
          let title = tw('FUNDAMENTALS — MACRO FILE BY CURRENCY'), tf = mono(10, 400, 3)
          if (phone) { if (adv(tf, title) > W - 70) tf = mono(10, 400, 1); title = elide(tf, title, W - 70) }
          textIn(g, tf, c.stripText, R(50, 0, 700, 34), AL.L | AL.VC, title)
          const cx = 50 + Math.floor(adv(tf, title)) + 2
          if (cursorOn) fill(g, R(cx, 10, 7, 12), c.gold)
          if (phone) return
          const badge = tw('• 8 ECONOMIES · LATEST PUBLISHED RELEASES'), bf = mono(9, 700, 1.5), bw = adv(bf, badge) + 18
          const br = R(W - 15 - bw, 9, bw, 18)
          fill(g, br, c.badgeBg); g.strokeStyle = c.badgeBorder; g.strokeRect(br.x + 0.5, br.y + 0.5, br.w - 1, br.h - 1)
          textIn(g, bf, c.badgeText, br, AL.C, badge)
          const ir = R(br.x - 22, 11, 14, 14)
          ellipse(g, ir.x + 7, ir.y + 7, 6.5, 6.5, null, M('#6a6458'), 1)
          textIn(g, mono(9, 700), M('#6a6458'), R(ir.x, ir.y, ir.w, ir.h - 0.5), AL.C, 'i')
        }} />) }}</Ticker>
      </div>
      <div ref={scrollRef} className="mk-scroll" style={{ position: 'absolute', left: 0, right: 0, top: 37, bottom: 0 }}>
        <div style={{ position: 'relative', height }}>
          <div style={{ position: 'absolute', inset: 0 }}>
            <Painted deps={[sel, meta, detail, inputs, status, width, height, x0, leftW]} cursor="default" canvasRef={(r) => { fileCanvas.current = r }}
              onDown={(m) => { if (inR(btn, m.x, m.y)) setDetail((d) => !d) }}
              paint={(g, W) => {
                fill(g, R(0, 0, W, height), c.page)
                g.save(); g.translate(x0, 0)
                const lab = tw('MACRO FILE · %1', meta ? tw(meta.country) : sel), lf = mono(10, 400, 3)
                textIn(g, lf, c.label, R(14, 118 + dy, 600, 16), AL.L | AL.VC, lab)
                const cx = 14 + Math.floor(adv(lf, lab)) + 2
                if (cursor2.current) fill(g, R(cx, 120 + dy, 7, 12), c.gold)
                drawFlag(g, sel, 14, 150 + dy, 20, 14)
                textIn(g, sans(32, 800, 3), M('#f3f2ef'), R(44, 136 + dy, 300, 42), AL.L | AL.VC, sel)
                const gr = g.createLinearGradient(14, 0, 14 + leftW, 0)
                gr.addColorStop(0, M('#aca48f')); gr.addColorStop(0.6, alpha(M('#aca48f'), 120)); gr.addColorStop(1, alpha(M('#aca48f'), 0))
                fill(g, R(14, 186 + dy, leftW, 1), gr)
                const b = R(btn.x - x0, btn.y, btn.w, btn.h)
                g.strokeStyle = M('#2a2518'); g.lineWidth = 1; g.strokeRect(b.x + 0.5, b.y + 0.5, b.w - 1, b.h - 1)
                textIn(g, mono(10, 400, 3), c.sub, R(b.x + 10, b.y, b.w - 10, b.h), AL.L | AL.VC, detailLabel)
                let y2 = b.y + b.h + 8
                if (detail) {
                  const lw = leftW
                  const xs = phone ? [] : [14, 14 + lw * 0.3, 14 + lw * 0.43, 14 + lw * 0.56, 14 + lw * 0.7, 14 + lw * 0.84]
                  const hf = mono(9, 400, 2)
                  if (phone) {
                    const xl = 14 + lw * 0.56, xp = 14 + lw * 0.78
                    textIn(g, hf, c.dim, R(24, y2, xl - 30, 20), AL.L | AL.VC, tw('INDICATOR'))
                    textIn(g, hf, c.dim, R(xl, y2, xp - xl - 4, 20), AL.L | AL.VC, tw('LATEST'))
                    textIn(g, hf, c.dim, R(xp, y2, 14 + lw - xp, 20), AL.L | AL.VC, tw('PREVIOUS'))
                    y2 += 26
                    if (!detailRows.length) { textIn(g, mono(11), c.sub, R(24, y2, lw, 20), AL.L | AL.VC, status); y2 += 24 }
                    for (const r of detailRows) {
                      fill(g, R(14, y2 - 2, lw, 1), M('#1d180d'))
                      textIn(g, prose(14), M('#c9c6c1'), R(24, y2, xl - 30, 20), AL.L | AL.VC, elide(prose(14), r.name, xl - 30))
                      textIn(g, mono(12), c.text, R(xl, y2, xp - xl - 4, 20), AL.L | AL.VC, r.latest)
                      textIn(g, mono(12), c.sub, R(xp, y2, 14 + lw - xp, 20), AL.L | AL.VC, r.previous)
                      textIn(g, mono(10), c.dim, R(24, y2 + 19, lw - 20, 16), AL.L | AL.VC, elide(mono(10), `${r.period} · ${r.released} · ${r.source}`, lw - 20))
                      y2 += rowH
                    }
                  } else {
                    const heads = [tw('INDICATOR'), tw('LATEST'), tw('PREVIOUS'), tw('PERIOD'), tw('RELEASED'), tw('SOURCE')]
                    heads.forEach((h, i) => textIn(g, hf, c.dim, R(xs[i] + 10, y2, 200, 20), AL.L | AL.VC, h))
                    y2 += 26
                    if (!detailRows.length) { textIn(g, mono(11), c.sub, R(24, y2, lw, 20), AL.L | AL.VC, status); y2 += 24 }
                    for (const r of detailRows) {
                      fill(g, R(14, y2 - 2, lw, 1), M('#1d180d'))
                      textIn(g, prose(14), M('#c9c6c1'), R(xs[0] + 10, y2, 300, 22), AL.L | AL.VC, r.name)
                      textIn(g, mono(12), c.text, R(xs[1] + 10, y2, 120, 22), AL.L | AL.VC, r.latest)
                      ;[r.previous, r.period, r.released].forEach((v, k) => textIn(g, mono(12), c.sub, R(xs[2 + k] + 10, y2, 120, 22), AL.L | AL.VC, v))
                      textIn(g, mono(12), c.sub, R(xs[5] + 10, y2, cw - xs[5] - 24, 22), AL.L | AL.VC, elide(mono(12), r.source, cw - xs[5] - 24))
                      y2 += 24
                    }
                  }
                  y2 += 8
                }
                wrapLines(footF, tw(FOOTER), cw - 28).forEach((l, i) => textIn(g, footF, c.dim, R(14, y2 + 6 + i * lineH(footF), cw - 28, lineH(footF)), AL.L | AL.VC, l))
                wrapLines(methodF, methodText, cw - 28).forEach((l, i) => textIn(g, methodF, M('#57534a'), R(14, y2 + 12 + footH + i * lineH(methodF), cw - 28, lineH(methodF)), AL.L | AL.VC, l))
                g.restore()
              }} />
          </div>
          <div style={abs(box.strip)}><CardStrip scores={scores} ready={ready} sel={sel} fresh={fresh} onPick={pick} /></div>
          <div style={abs(box.policy)}>
            <PolicyFrame inp={inputs} ccy={sel} meta={meta} range={range} onRange={setRange} />
            <div style={abs(chartsIn[0])}>
              <HistoryChart kind="policy" series={inputs?.policyHistory ?? []} title={tw('POLICY RATE · %1', ccyTitle)}
                sub={inputs ? tw('%1 · last point = latest decision', inputs.policySource) : ''} target={target} targetLabel={tl}
                status={inputs ? tw('No policy-rate history') : ready ? tw('No data') : tw('Waiting for macro data…')} years={YEARS[range]} replay={replay}
                revealHook={hook('DW_FUND_REVEAL') ? Number(hook('DW_FUND_REVEAL')) : null} hoverHook={pageHover(box.policy, chartsIn[0])} />
            </div>
            <div style={abs(chartsIn[1])}>
              <HistoryChart kind="inflation" series={inputs?.cpiHistory ?? []} title={tw('INFLATION VS THE %1 TARGET', tl)}
                sub={inputs ? tw('CPI y/y · %1 · last point = latest release', inputs.cpiSource) : ''} target={target} targetLabel={tl}
                status={inputs ? tw('No CPI history') : ready ? tw('No data') : tw('Waiting for macro data…')} years={YEARS[range]} replay={replay}
                revealHook={hook('DW_FUND_REVEAL') ? Number(hook('DW_FUND_REVEAL')) : null} hoverHook={pageHover(box.policy, chartsIn[1])} />
            </div>
          </div>
          <div style={abs(box.read)}><ReadCard r={inputs ? reading : null} loading={tw('Reading the latest releases…')} /></div>
          <div style={abs(box.cmp)}><ComparatorCard base={sel} other={other} cmp={cmp} ready={ready} scores={scores} checks={checks} onOther={pickOther} /></div>
          <div style={abs(box.heat)}>
            <HeatmapCard scores={scores} ready={ready} sel={sel} columns={data?.columns ?? ['RATES', 'INFLATION', 'GROWTH', 'LABOUR', 'ACTIVITY', 'SENTIMENT'].map((x) => tw(x))}
              onPick={pick} hoverHook={hoverHook ? { x: hoverHook.x - box.heat[0], y: hoverHook.y - 37 - box.heat[1] + (scrollRef.current?.scrollTop ?? 0) } : null} />
          </div>
        </div>
      </div>
    </div>
  )
}
export { text, fill, mono, M, ok, dash }
export type { G }
