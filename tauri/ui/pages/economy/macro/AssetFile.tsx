// Economy › Macro "Asset File" (the Qt app's economy::AssetFile): dashboard (policy rate, sovereign curve, indicator
// table by tab, long-run cards) and the per-indicator detail (history bars or area, compare, standard deviations, zoom,
// caption, recorded history).
import { useEffect, useMemo, useRef, useState } from 'react'
import { t, locale } from '../../../core/i18n'
import { hook, useRpc } from '../../../core/page'
import { useCanvas } from '../../../core/canvas'
import { map, font } from '../../../core/theme'
import { TipBox } from '../../../kit'
import { economySheet, economies, yieldCurve, type Curve, type EconomySheet, type Ind, type IndicatorSheet, type MacroPoint, type MacroSeries, type Economy } from '../../../api/macro'
import { bank as getBank, type Bank } from '../../../api/centralbanks'
import { eco, micro } from '../eco'

interface Row { ind: Ind; fallback: Ind; label: string }
const C = (h: string) => map(h)
function rows(tab: number): Row[] {
  const r = (ind: Ind, fallback: Ind, label: string): Row => ({ ind, fallback, label: t('economy', label) })
  switch (tab) {
    case 1: return [r('Inflation', 'InflationAnnual', 'Inflation Rate (Annual)'), r('CoreInflation', 'CoreInflation', 'Core Inflation Rate (Annual)'),
      r('InflationAnnual', 'InflationAnnual', 'Inflation (Annual Average)'), r('Rate3m', 'Rate3m', '3M Interbank Rate'), r('Yield10y', 'Yield10y', '10Y Government Yield')]
    case 2: return [r('GdpQoq', 'GdpQoq', 'GDP (Quarter q/q)'), r('GdpYoy', 'GdpYoy', 'GDP (Annual y/y)'), r('RealGrowth', 'RealGrowth', 'Real GDP Growth (Annual)'),
      r('RetailSalesYoy', 'RetailSalesYoy', 'Retail Sales (Annual y/y)'), r('BusinessConf', 'BusinessConf', 'Business Confidence (OECD)'), r('ConsumerConf', 'ConsumerConf', 'Consumer Confidence (OECD)')]
    case 3: return [r('Unemployment', 'UnemploymentAnnual', 'Unemployment Rate'), r('UnemploymentAnnual', 'UnemploymentAnnual', 'Unemployment (ILO, Annual)'), r('Population', 'Population', 'Population')]
    default: return [r('PolicyRate', 'PolicyRate', 'Interest Rate'), r('GdpQoq', 'RealGrowth', 'GDP (Quarter q/q)'), r('Inflation', 'InflationAnnual', 'Inflation Rate (Annual)'),
      r('Unemployment', 'UnemploymentAnnual', 'Unemployment Rate'), r('BusinessConf', 'BusinessConf', 'Business Confidence (OECD)')]
  }
}
const CARDS: Ind[] = ['GdpUsd', 'GdpPerCapita', 'Population', 'RealGrowth', 'Inflation', 'UnemploymentAnnual', 'CurrentAccount', 'GovDebt', 'FxReserves', 'Yield10y']
const tenor = (l: string) => { let s = l.replace(' Mo', t('economy', ' Mo')).replace(' Yr', t('economy', ' Yr')); if (s === 'Long') s = t('economy', 'Long'); return s }
const fin = (v: number | null | undefined): v is number => v != null && Number.isFinite(v)

/** formatValue of the Qt app (store.rs format_value), client side for charts. */
export function fmtValue(sh: IndicatorSheet | undefined, v: number | null | undefined): string {
  if (!sh || !fin(v)) return '—'
  const { unit, decimals } = sh.info, ind = sh.info.ind
  if (ind === 'GdpPerCapita') return (v < 0 ? '-$' : '$') + Math.abs(v).toLocaleString('en-US', { maximumFractionDigits: 0 })
  if (unit === 'USD') { const a = Math.abs(v), s = v < 0 ? '-$' : '$'; return a >= 1e12 ? `${s}${(a / 1e12).toFixed(2)}T` : a >= 1e9 ? `${s}${(a / 1e9).toFixed(2)}B` : a >= 1e6 ? `${s}${(a / 1e6).toFixed(2)}M` : `${s}${a.toLocaleString('en-US', { maximumFractionDigits: 0 })}` }
  if (ind === 'Population') return v >= 1e9 ? `${(v / 1e9).toFixed(2)}B` : v >= 1e6 ? `${(v / 1e6).toFixed(1)}M` : `${(v / 1e3).toFixed(1)}K`
  const x = Math.abs(v) * 10 ** decimals < 0.5 ? 0 : v
  return x.toFixed(decimals) + (unit === '%' ? '%' : '')
}
const monthYear = (d: string, long = false) => new Intl.DateTimeFormat(locale(), { month: long ? 'long' : 'short', year: 'numeric', timeZone: 'UTC' }).format(new Date(d))
function tablePeriod(s: MacroSeries): string {
  const d = s.pts[s.pts.length - 1]?.date
  if (!d) return '—'
  if (s.freq === 'A') return d.slice(0, 4)
  if (s.freq === 'Q') return `${d.slice(0, 4)}-Q${Math.floor((Number(d.slice(5, 7)) - 1) / 3) + 1}`
  if (s.freq === 'D') return d
  return d.slice(0, 7)
}
function lastYears(pts: MacroPoint[], years: number): MacroPoint[] {
  if (!pts.length || years >= 999) return pts
  const end = new Date(pts[pts.length - 1].date)
  const from = new Date(Date.UTC(end.getUTCFullYear() - years, end.getUTCMonth(), 1)).toISOString().slice(0, 10)
  return pts.filter((p) => p.date > from)
}

export function AssetFile({ iso, onClose, onOpen, rev }: { iso: string; onClose: () => void; onOpen: (iso: string) => void; rev: number }) {
  const sheet = useRpc<EconomySheet | null>('macro.sheet', { iso2: iso }, [iso, rev])
  const curve = useRpc<Curve>('macro.yieldCurve', { iso2: iso }, [iso, rev])
  const [bankData, setBank] = useState<Bank | null>(null)
  const [tab, setTab] = useState(() => Math.max(0, Math.min(3, Number(hook('DW_MACRO_TAB') ?? 0) || 0)))
  const [cardRange, setCardRange] = useState(1)
  const [detail, setDetail] = useState<Ind | null>(() => {
    const d = hook('DW_MACRO_DETAIL')
    const m: Record<string, Ind> = { inflation: 'Inflation', rate: 'PolicyRate', gdp: 'GdpQoq', unemployment: 'Unemployment', confidence: 'BusinessConf' }
    return d ? m[d] ?? 'Inflation' : null
  })
  const sh = sheet.data
  useEffect(() => { setDetail((d) => (hook('DW_MACRO_DETAIL') ? d : null)) }, [iso])
  useEffect(() => { if (sh?.economy.bank) getBank(sh.economy.bank).then(setBank).catch(() => setBank(null)); else setBank(null) }, [sh?.economy.bank, rev])
  useEffect(() => {
    const k = (e: KeyboardEvent) => { if (e.key === 'Escape') { if (detail) setDetail(null); else onClose() } }
    window.addEventListener('keydown', k)
    return () => window.removeEventListener('keydown', k)
  }, [detail, onClose])
  const ind = (i: Ind) => sh?.indicators.find((x) => x.info.ind === i)
  const rowSeries = (r: Row): { s: MacroSeries | undefined; fell: boolean } => {
    const s = ind(r.ind)?.series
    const stale = s && s.pts.length && new Date(s.pts[s.pts.length - 1].date) < new Date(Date.now() - 2 * 365 * 86400e3)
    if ((!s || !s.pts.length || stale) && r.fallback !== r.ind) {
      const f = ind(r.fallback)?.series
      if (f && f.pts.length && (!s || !s.pts.length || f.pts[f.pts.length - 1].date > s.pts[s.pts.length - 1].date)) return { s: f, fell: true }
    }
    return { s, fell: false }
  }

  return (
    <div className="eco-file">
      <button className="eco-close" onClick={onClose} aria-label="close">✕</button>
      <div className="eco-file-inner">
        <div className="eco-file-kicker">{t('economy', 'ASSET FILE')}</div>
        <h1 className="eco-file-title">{sh && <img src={sh.economy.flag} width={56} height={36} alt="" />}{(sh?.economy.displayLongName ?? '').toUpperCase()}</h1>
        <div className="eco-file-rule" />
        {!detail ? (
          <>
            <Heading text={t('economy', 'SUMMARY')} />
            <div className="eco-summary">
              <PolicyBlock sh={sh} />
              <CurveBlock curve={curve.data} loading={curve.loading} />
            </div>
            <div className="eco-dash-tabs">
              <span className="eco-dash-label">{t('economy', 'MACRO DASHBOARD')}</span>
              {[t('economy', 'MAIN INDICATOR'), t('economy', 'PRICES'), t('economy', 'GROWTH'), t('economy', 'LABOUR')].map((l, i) => (
                <button key={i} className={`eco-btn ${tab === i ? 'on' : ''}`} onClick={() => setTab(i)}>{l}</button>
              ))}
            </div>
            <div className="eco-table">
              <div className="eco-trow head">
                <span className="lab">{[t('economy', 'MAIN INDICATOR'), t('economy', 'PRICES'), t('economy', 'GROWTH'), t('economy', 'LABOUR')][tab]}</span>
                <span className="trend">{t('economy', 'TREND')}</span><span className="latest">{t('economy', 'LATEST')}</span>
                <span className="prior">{t('economy', 'PRIOR')}</span><span className="period">{t('economy', 'PERIOD')}</span>
              </div>
              {rows(tab).map((r) => {
                const { s, fell } = rowSeries(r)
                const info = ind(s?.ind ?? r.ind)
                const n = s?.pts.length ?? 0
                const last = n ? s!.pts[n - 1].value : null
                const prior = r.ind === 'PolicyRate' && !fell ? (info?.latest.prior ?? null) : n > 1 ? s!.pts[n - 2].value : null
                const ch = fin(last) && fin(prior) ? last - prior : null
                const col = !fin(ch) || Math.abs(ch) < 1e-12 ? eco.grey() : ch > 0 ? eco.cyan() : eco.red()
                let per = s ? tablePeriod(s) : '—'
                if (r.ind === 'PolicyRate' && n) per = bankData?.decisions[0]?.date ?? sh?.policy.asOf ?? per
                return (
                  <div key={r.ind} className="eco-trow" onClick={() => setDetail(r.ind)}>
                    <span className="lab">{r.label}{(fell || s?.freq === 'A') && n ? <em className="eco-annual">{t('economy', 'ANNUAL')}</em> : null}</span>
                    <span className="trend">{n > 1 ? <Spark pts={s!.pts.slice(-24)} color={col} /> : null}</span>
                    <span className="latest" style={{ color: n ? eco.amberPale() : undefined }}>
                      {n ? <><b style={{ color: col }}>{!fin(ch) || Math.abs(ch) < 1e-12 ? '' : ch > 0 ? '↗ ' : '↘ '}</b>{fmtValue(info, last)}</> : <span className="eco-mute">{t('economy', 'no free official series')}</span>}
                    </span>
                    <span className="prior">{fin(prior) ? fmtValue(info, prior) : '—'}</span>
                    <span className="period">{per}</span>
                  </div>
                )
              })}
            </div>
            <div className="eco-footnote">{t('economy', 'LATEST REAL RECORDED VALUE PER INDICATOR FROM OFFICIAL AGENCIES (BIS · OECD · WORLD BANK · CENTRAL BANKS; ANNUAL WHERE TAGGED). PERIOD = REFERENCE PERIOD OF THE VALUE. NEVER ESTIMATED. CLICK A ROW FOR ITS FULL HISTORY.')}</div>
            <Heading text={t('economy', 'ADVANCED')} />
            <div className="eco-adv">
              <span className="eco-adv-note">{t('economy', 'OFFICIAL SOURCES ONLY — WORLD BANK · BIS · OECD. USE THE RANGE BUTTONS TO CHANGE THE WINDOW.')}</span>
              <span className="eco-ranges">{['5Y', '10Y', '20Y', t('economy', 'MAX')].map((l, i) => <button key={i} className={`eco-btn plain ${cardRange === i ? 'on' : ''}`} onClick={() => setCardRange(i)}>{l}</button>)}</span>
            </div>
            <div className="eco-cards">
              {CARDS.map((c) => <Card key={c} sh={sh} ind={c} years={[5, 10, 20, 999][cardRange]} loading={!!sheet.data?.loading} />)}
            </div>
          </>
        ) : (
          <Detail sh={sh} ind={detail} rows={rows(tab)} rowSeries={rowSeries} onBack={() => setDetail(null)} iso={iso} onOpen={onOpen} />
        )}
      </div>
    </div>
  )
}

function Heading({ text }: { text: string }) {
  return <div className="eco-heading"><i /><span>{text}</span><b /></div>
}

function PolicyBlock({ sh }: { sh: EconomySheet | null | undefined }) {
  const e = sh?.economy, pr = sh?.policy
  const who = e && e.displayBankName ? t('economy', '%1 · POLICY RATE', e.displayBankName.toUpperCase()) : t('economy', 'POLICY RATE')
  const time = pr?.fetched ? new Date(pr.fetched).toLocaleTimeString('en-GB', { hour12: false }) : '—'
  return (
    <div className="eco-policy">
      <div className="eco-micro">{who}</div>
      {fin(pr?.rate) ? (
        <>
          <div className="eco-big">{pr!.rate!.toFixed(2)}<small>%</small></div>
          <div className="eco-micro feed">{(pr!.badge === 'BIS' ? t('economy', 'BIS FEED · %1', time) : t('economy', 'PUBLIC FEED · %1', time))}</div>
          <div className="eco-micro asof">{t('economy', 'AS OF %1 · %2', pr!.asOf ?? '', pr!.sourceName.split(' (')[0].toUpperCase())}</div>
        </>
      ) : (
        <>
          <div className="eco-big none">—</div>
          <div className="eco-micro feed">{e && !e.hasPolicyRate ? t('economy', 'NO POLICY-RATE SERIES (WORLD BANK DATA ONLY)') : t('economy', 'LOADING…')}</div>
        </>
      )}
    </div>
  )
}

function CurveBlock({ curve, loading }: { curve?: Curve; loading: boolean }) {
  const [hov, setHov] = useState<{ i: number; x: number; y: number } | null>(null)
  const geo = useRef({ left: 0, slot: 0, n: 0 })
  const ref = useCanvas((g, w, h) => {
    const pl = { left: 53, top: 4, w: w - 53, h: h - 30 }
    if (!curve || !curve.pts.length) {
      g.font = font.mono(10); g.fillStyle = C('#5a574f'); g.textAlign = 'center'
      g.fillText(loading || curve?.pending ? t('economy', 'Loading curve…') : t('economy', 'No sovereign curve published for this economy'), w / 2, h / 2); g.textAlign = 'left'
      return
    }
    const ys = curve.pts.map((p) => p.yield)
    const lo = Math.min(...ys), hi = Math.max(...ys), span = Math.max(0.2, hi - lo)
    let step = 0.05
    for (const c of [0.05, 0.1, 0.15, 0.2, 0.25, 0.3, 0.4, 0.5, 0.75, 1.0, 2.0]) { step = c; if (span / c <= 5) break }
    let ylo = Math.floor((lo - step * 0.8) / step) * step
    const yhi = Math.ceil((hi + step * 0.3) / step) * step
    if (lo >= 0 && ylo < 0) ylo = 0
    const Y = (v: number) => pl.top + pl.h - ((v - ylo) / (yhi - ylo)) * pl.h
    g.font = font.mono(10)
    for (let v = ylo; v <= yhi + 1e-9; v += step) {
      const y = Math.round(Y(v))
      g.fillStyle = C('#1b1709'); g.fillRect(pl.left, y, pl.w, 1)
      g.fillStyle = C('#807d76'); g.textAlign = 'right'; g.fillText(v.toFixed(2) + '%', pl.left - 6, y + 4)
    }
    g.textAlign = 'center'
    const n = curve.pts.length, slot = pl.w / n, bw = slot * 0.68
    geo.current = { left: pl.left, slot, n }
    curve.pts.forEach((p, i) => {
      const x = pl.left + i * slot + (slot - bw) / 2, y = Y(p.yield), bottom = pl.top + pl.h
      if (hov?.i === i) { g.fillStyle = map('#330926c8'.replace('0926', '2609')); g.fillRect(pl.left + i * slot, pl.top, slot, pl.h) }
      if (hov?.i === i) g.fillStyle = C('#ffe455')
      else { const gr = g.createLinearGradient(0, y, 0, bottom); gr.addColorStop(0, C('#fdd50d')); gr.addColorStop(1, C('#88741a')); g.fillStyle = gr }
      g.fillRect(x, y, bw, bottom - y)
      if (i % 2 === 0 || n <= 7) { g.font = font.sans(10); g.fillStyle = C('#7b7870'); g.fillText(tenor(p.label), pl.left + i * slot + slot / 2, bottom + 20) }
    })
    g.textAlign = 'left'
  }, [curve, hov?.i, loading])
  return (
    <div className="eco-curve">
      <div className="eco-curve-head">
        <span className="eco-micro">{curve?.monthly ? t('economy', 'SOVEREIGN RATES (OECD MONTHLY)') : t('economy', 'SOVEREIGN YIELD CURVE')}</span>
        <span className="asof">{curve?.asOf ? (curve.monthly ? t('economy', 'avg %1', monthYear(curve.asOf)) : t('economy', 'as of %1', curve.asOf)) : ''}</span>
      </div>
      <canvas ref={ref} className="eco-curve-plot"
        onMouseMove={(e) => { const r = e.currentTarget.getBoundingClientRect(); const x = e.clientX - r.left, gm = geo.current; const i = Math.floor((x - gm.left) / gm.slot); setHov(gm.n && i >= 0 && i < gm.n ? { i, x: e.clientX, y: e.clientY } : null) }}
        onMouseLeave={() => setHov(null)} />
      <div className="eco-curve-src">{(curve?.source ?? '').toUpperCase()}</div>
      {hov && curve && <TipBox x={hov.x} y={hov.y}>{`${tenor(curve.pts[hov.i].label)}  ${curve.pts[hov.i].yield.toFixed(3)}%`}</TipBox>}
    </div>
  )
}

function Spark({ pts, color, w = 92, h = 22, gold }: { pts: MacroPoint[]; color: string; w?: number; h?: number; gold?: boolean }) {
  const ref = useCanvas((g, cw, ch) => {
    const v = pts.map((p) => p.value).filter(fin)
    if (v.length < 2) return
    let lo = Math.min(...v), hi = Math.max(...v)
    const pad = (hi - lo) * 0.08 || 1e-6; lo -= pad; hi += pad
    g.beginPath()
    v.forEach((x, k) => { const px = 1 + ((cw - 4) * k) / (v.length - 1), py = ch - 2 - ((x - lo) / Math.max(1e-12, hi - lo)) * (ch - 4); if (k) g.lineTo(px, py); else g.moveTo(px, py) })
    if (gold) { const gr = g.createLinearGradient(0, 0, cw, 0); gr.addColorStop(0, C('#97892f')); gr.addColorStop(1, C('#f2e6c2')); g.strokeStyle = gr; g.lineWidth = 1.3 } else { g.strokeStyle = color; g.lineWidth = 1.2 }
    g.stroke()
    if (gold) { const x = v[v.length - 1]; g.fillStyle = C('#f8eecb'); g.beginPath(); g.arc(cw - 3, ch - 2 - ((x - lo) / Math.max(1e-12, hi - lo)) * (ch - 4), 2.2, 0, Math.PI * 2); g.fill() }
  }, [pts, color])
  return <canvas ref={ref} style={{ width: w, height: h }} />
}

function Card({ sh, ind, years, loading }: { sh: EconomySheet | null | undefined; ind: Ind; years: number; loading: boolean }) {
  let use = ind
  let s = sh?.indicators.find((x) => x.info.ind === use)
  if ((!s || !s.series.pts.length) && ind === 'Inflation') { use = 'InflationAnnual'; s = sh?.indicators.find((x) => x.info.ind === use) }
  if ((!s || !s.series.pts.length) && ind === 'UnemploymentAnnual') { use = 'Unemployment'; s = sh?.indicators.find((x) => x.info.ind === use) }
  const info = sh?.indicators.find((x) => x.info.ind === ind)?.info
  const pts = s?.series.pts ?? []
  const n = pts.length
  const head = (
    <div className="eco-card-head"><span>{info?.shortName ?? ''}</span><span>{n ? (s!.series.freq === 'A' ? pts[n - 1].date.slice(0, 4) : monthYear(pts[n - 1].date)) : ''}</span></div>
  )
  if (!n) return <div className="eco-card">{head}<div className="eco-card-val none">—</div><div className="eco-card-foot">{loading ? t('economy', 'loading…') : t('economy', 'not published for this economy')}</div></div>
  const cur = pts[n - 1].value, pri = n > 1 ? pts[n - 2].value : null
  let d: number | null = null, chg = ''
  if (fin(cur) && fin(pri)) {
    if (info?.level && pri !== 0) { d = (cur / pri - 1) * 100; chg = `${d >= 0 ? '+' : ''}${d.toFixed(1)}%` } else { d = cur - pri; chg = `${d >= 0 ? '+' : ''}${d.toFixed(2)}pp` }
  }
  const sc = eco.semantic(s!.info.goodWhenUp, d)
  return (
    <div className="eco-card">
      {head}
      <div className="eco-card-mid"><span className="eco-card-val">{fmtValue(s, cur)}</span><Spark pts={lastYears(pts, years)} color="" w={110} h={26} gold /></div>
      <div className="eco-card-foot">{fin(d) && <><span className="tri" style={{ color: sc }}>{d >= 0 ? '▲' : '▼'}</span><span style={{ color: sc }}>{chg}</span></>}{t('economy', ' vs prior · %1', s!.series.source)}</div>
    </div>
  )
}

function Detail({ sh, ind, rows, rowSeries, onBack, iso }: { sh: EconomySheet | null | undefined; ind: Ind; rows: Row[]; rowSeries: (r: Row) => { s: MacroSeries | undefined; fell: boolean }; onBack: () => void; iso: string; onOpen: (iso: string) => void }) {
  const row = rows.find((r) => r.ind === ind) ?? { ind, fallback: ind, label: sh?.indicators.find((x) => x.info.ind === ind)?.info.name ?? '' }
  const { s } = rowSeries(row)
  const info = sh?.indicators.find((x) => x.info.ind === (s?.ind ?? ind))
  const [range, setRange] = useState(1)
  const [std, setStd] = useState(false)
  const [area, setArea] = useState(false)
  const [zoom, setZoom] = useState<[number, number] | null>(null)
  const [drag, setDrag] = useState<[number, number] | null>(null)
  const [hov, setHov] = useState<{ i: number; x: number; y: number } | null>(null)
  const [cmpText, setCmpText] = useState('')
  const [cmpIso, setCmpIso] = useState<string | null>(null)
  const [cmp, setCmp] = useState<MacroSeries | null>(null)
  const all = useRpc<Economy[]>('macro.economies', {}, [])
  const cmpInput = useRef<HTMLInputElement>(null)
  useEffect(() => { setZoom(null) }, [range, ind, iso])
  useEffect(() => {
    if (!cmpIso || !s) { setCmp(null); return }
    import('../../../api/macro').then((m) => m.macroSeries(cmpIso, s.ind)).then(setCmp).catch(() => setCmp(null))
  }, [cmpIso, s?.ind])
  useEffect(() => {
    const k = (e: KeyboardEvent) => { if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') { e.preventDefault(); cmpInput.current?.focus() } }
    window.addEventListener('keydown', k)
    return () => window.removeEventListener('keydown', k)
  }, [])
  const base = useMemo(() => lastYears(s?.pts ?? [], [3, 5, 10, 999][range]), [s, range])
  const win = zoom ? base.slice(zoom[0], zoom[1] + 1) : base
  const n = s?.pts.length ?? 0
  const last = n ? s!.pts[n - 1].value : null, prior = n > 1 ? s!.pts[n - 2].value : null
  const up = fin(last) && fin(prior) ? last - prior : null
  const econ = sh?.economy
  const caption = (() => {
    if (!s || !n || !econ) return sh?.loading ? t('economy', 'Loading the series…') : t('economy', 'No official series for this indicator and economy.')
    const per = s.freq === 'M' ? monthYear(s.pts[n - 1].date, true) : info?.periodText ?? ''
    let text = t('economy', 'Latest %1 for %2: %3, for %4', row.label, econ.displayName, fmtValue(info, last), per)
    if (fin(prior)) text += t('economy', ', %1 %2 previously', last! > prior ? t('economy', 'up from') : last! < prior ? t('economy', 'down from') : t('economy', 'unchanged from'), fmtValue(info, prior))
    const vs = win.map((p) => p.value).filter(fin)
    if (vs.length) text += t('economy', '. Real range over the visible window: %1 to %2, averaging %3.', fmtValue(info, Math.min(...vs)), fmtValue(info, Math.max(...vs)), (vs.reduce((a, b) => a + b, 0) / vs.length).toFixed(2))
    return text
  })()
  const geo = useRef({ left: 0, slot: 0, n: 0, top: 0, h: 0 })
  const ref = useCanvas((g, w, h) => {
    const pl = { left: 10, top: 16, w: w - 10 - 70, h: h - 16 - 34 }
    if (!win.length) {
      g.font = font.mono(11); g.fillStyle = C('#5e5b54'); g.textAlign = 'center'
      g.fillText(sh?.loading ? t('economy', 'Loading…') : t('economy', 'No official series for this indicator'), w / 2, h / 2); g.textAlign = 'left'
      return
    }
    const cmpMap = new Map((cmp?.pts ?? []).map((p) => [p.date, p.value]))
    const vals = win.map((p) => p.value).filter(fin)
    const cv = win.map((p) => cmpMap.get(p.date)).filter(fin) as number[]
    const mean = vals.reduce((a, b) => a + b, 0) / vals.length
    const sd = Math.sqrt(vals.reduce((a, b) => a + (b - mean) ** 2, 0) / Math.max(1, vals.length - 1))
    const ext = [...vals, ...cv, ...(std ? [mean - 2 * sd, mean + 2 * sd] : [])]
    let lo = Math.min(...ext), hi = Math.max(...ext)
    if (!area && lo > 0) lo = Math.max(0, lo - (hi - lo) * 0.15)
    const span = hi - lo || 1
    const raw = span / 16, mag = 10 ** Math.floor(Math.log10(raw))
    const step = [1, 2, 2.5, 5, 10].map((k) => k * mag).find((k) => k >= raw) ?? raw
    const ylo = Math.floor(lo / step) * step, yhi = Math.ceil(hi / step) * step
    const Y = (v: number) => pl.top + pl.h - ((v - ylo) / (yhi - ylo || 1)) * pl.h
    g.font = font.sans(11)
    for (let v = ylo; v <= yhi + step / 2; v += step) {
      const y = Math.round(Y(v))
      g.fillStyle = C('#1b1709'); g.fillRect(pl.left, y, pl.w, 1)
      g.fillStyle = C('#9b968e'); g.fillText(fmtValue(info, v).replace(/\.0+%$/, '%').replace(/(\.\d*?)0+%$/, '$1%'), pl.left + pl.w + 8, y + 4)
    }
    const nPts = win.length, slot = pl.w / nPts, bw = Math.max(1, slot * 0.7)
    geo.current = { left: pl.left, slot, n: nPts, top: pl.top, h: pl.h }
    const zero = Y(Math.max(ylo, Math.min(yhi, 0)))
    const bottom = pl.top + pl.h
    if (area) {
      g.beginPath()
      win.forEach((p, i) => { const x = pl.left + i * slot + slot / 2, y = Y(p.value ?? ylo); if (i) g.lineTo(x, y); else g.moveTo(x, y) })
      const line = new Path2D(); win.forEach((p, i) => { const x = pl.left + i * slot + slot / 2, y = Y(p.value ?? ylo); if (i) line.lineTo(x, y); else line.moveTo(x, y) })
      g.lineTo(pl.left + (nPts - 0.5) * slot, bottom); g.lineTo(pl.left + slot / 2, bottom); g.closePath()
      const gr = g.createLinearGradient(0, pl.top, 0, bottom); gr.addColorStop(0, C('#fdd50d80')); gr.addColorStop(1, C('#88741a10'))
      g.fillStyle = gr; g.fill(); g.strokeStyle = C('#fdd50d'); g.lineWidth = 1.6; g.stroke(line)
    } else {
      win.forEach((p, i) => {
        if (!fin(p.value)) return
        const x = pl.left + i * slot + (slot - bw) / 2, y = Y(p.value)
        const top = Math.min(y, ylo < 0 ? zero : bottom), hgt = Math.abs((ylo < 0 ? zero : bottom) - y)
        if (hov?.i === i) g.fillStyle = C('#ffe455')
        else { const gr = g.createLinearGradient(0, top, 0, top + hgt); gr.addColorStop(0, C('#fdd50d')); gr.addColorStop(1, C('#88741a')); g.fillStyle = gr }
        g.fillRect(x, top, bw, Math.max(1, hgt))
      })
    }
    if (cv.length) {
      g.beginPath(); let open = false
      win.forEach((p, i) => { const v = cmpMap.get(p.date); if (!fin(v)) { open = false; return } const x = pl.left + i * slot + slot / 2, y = Y(v); if (open) g.lineTo(x, y); else { g.moveTo(x, y); open = true } })
      g.strokeStyle = eco.cyan(); g.lineWidth = 1.6; g.stroke()
    }
    if (std && vals.length > 2) {
      for (const k of [-2, -1, 0, 1, 2]) {
        const y = Y(mean + k * sd)
        g.setLineDash(k ? [4, 4] : []); g.strokeStyle = k ? C('#8a877e') : C('#e7e3d8'); g.lineWidth = 1
        g.beginPath(); g.moveTo(pl.left, y); g.lineTo(pl.left + pl.w, y); g.stroke(); g.setLineDash([])
        g.font = font.mono(9); g.fillStyle = C('#8a877e'); g.fillText(k ? `${k > 0 ? '+' : ''}${k}σ` : t('economy', 'mean'), pl.left + 4, y - 3)
      }
    }
    // x labels
    g.font = font.sans(11); g.fillStyle = C('#9b968e'); g.textAlign = 'center'
    const every = Math.max(1, Math.ceil(nPts / 20))
    win.forEach((p, i) => {
      if (i % every) return
      const d = new Date(p.date)
      const lab = s?.freq === 'A' ? String(d.getUTCFullYear()) : s?.freq === 'Q' ? `Q${Math.floor(d.getUTCMonth() / 3) + 1} ${String(d.getUTCFullYear()).slice(2)}` : `${new Intl.DateTimeFormat(locale(), { month: 'short', timeZone: 'UTC' }).format(d)} ${String(d.getUTCFullYear()).slice(2)}`
      g.fillText(lab, pl.left + i * slot + slot / 2, bottom + 22)
    })
    g.textAlign = 'left'
    if (drag) { g.fillStyle = 'rgba(245,197,24,0.12)'; g.fillRect(Math.min(drag[0], drag[1]), pl.top, Math.abs(drag[1] - drag[0]), pl.h) }
  }, [win, cmp, std, area, hov?.i, drag, sh?.loading])
  const idxAt = (x: number) => { const gm = geo.current; const i = Math.floor((x - gm.left) / gm.slot); return gm.n && i >= 0 && i < gm.n ? i : -1 }
  const history = (s?.pts ?? []).slice().reverse()
  const cmpOptions = (all.data ?? []).filter((e) => e.iso2 !== iso && (cmpText.length === 0 || e.displayName.toLowerCase().includes(cmpText.toLowerCase())))
  return (
    <div className="eco-detail">
      <button className="eco-back" onClick={onBack}>{t('economy', '← BACK TO DASHBOARD')}</button>
      <div className="eco-det-head">
        <b>{row.label}</b>
        {n ? <span className="v" style={{ color: eco.amberPale() }}><em style={{ color: !fin(up) || Math.abs(up) < 1e-12 ? eco.grey() : up > 0 ? eco.cyan() : eco.red() }}>{!fin(up) || Math.abs(up) < 1e-12 ? '' : up > 0 ? '↗' : '↘'}</em> {fmtValue(info, last)}</span> : null}
        {n > 1 && <span className="prior">{t('economy', 'Prior %1', fmtValue(info, prior))}</span>}
        <span className="per">{t('economy', 'Period %1   ·   Next release —', info?.periodText ?? '—')}</span>
      </div>
      <div className="eco-chartbox">
        <div className="eco-chart-tools">
          <span className="eco-group">{['3Y', '5Y', '10Y', t('economy', 'MAX')].map((l, i) => <button key={i} className={`eco-btn plain ${range === i ? 'on' : ''}`} onClick={() => setRange(i)}>{l}</button>)}</span>
          <span className="eco-group"><button className={`eco-btn plain ${std ? 'on' : ''}`} onClick={() => setStd(!std)}>{t('economy', 'STANDARD DEVIATIONS')}</button></span>
          <span className="eco-group"><button className="eco-btn plain" disabled>{t('economy', 'FORECAST')}</button></span>
          <span className="eco-group"><button className={`eco-btn plain ${!area ? 'on' : ''}`} onClick={() => setArea(false)}>{t('economy', 'BAR')}</button><button className={`eco-btn plain ${area ? 'on' : ''}`} onClick={() => setArea(true)}>{t('economy', 'AREA')}</button></span>
          <span className="eco-compare">
            <svg width="12" height="12" viewBox="0 0 12 12"><circle cx="5" cy="5" r="3.8" /><line x1="8" y1="8" x2="11" y2="11" /></svg>
            <input ref={cmpInput} list="eco-cmp-list" placeholder={t('economy', 'Compare with…')} value={cmpText}
              onChange={(e) => { setCmpText(e.target.value); const m = (all.data ?? []).find((x) => x.displayName.toLowerCase() === e.target.value.toLowerCase()); setCmpIso(m ? m.iso2 : e.target.value ? cmpIso : null) }} />
            <datalist id="eco-cmp-list">{cmpOptions.slice(0, 40).map((e) => <option key={e.iso2} value={e.displayName} />)}</datalist>
            <kbd>Ctrl K</kbd>
          </span>
        </div>
        <div className="eco-hint">{t('economy', 'DRAG ACROSS THE CHART TO ZOOM INTO A PERIOD · DOUBLE-CLICK TO RESET')}</div>
        <canvas ref={ref} className="eco-chart"
          onMouseDown={(e) => { const r = e.currentTarget.getBoundingClientRect(); const x = e.clientX - r.left; setDrag([x, x]) }}
          onMouseMove={(e) => { const r = e.currentTarget.getBoundingClientRect(); const x = e.clientX - r.left; if (drag) setDrag([drag[0], x]); const i = idxAt(x); setHov(i >= 0 ? { i, x: e.clientX, y: e.clientY } : null) }}
          onMouseUp={() => {
            if (drag && Math.abs(drag[1] - drag[0]) > 6) {
              const a = idxAt(Math.min(drag[0], drag[1])), b = idxAt(Math.max(drag[0], drag[1]))
              const off = zoom ? zoom[0] : 0
              if (a >= 0 && b > a) setZoom([off + a, off + b])
            }
            setDrag(null)
          }}
          onDoubleClick={() => setZoom(null)}
          onMouseLeave={() => { setHov(null); setDrag(null) }} />
        {hov && win[hov.i] && (
          <TipBox x={hov.x} y={hov.y}>{`${s?.freq === 'A' ? win[hov.i].date.slice(0, 4) : monthYear(win[hov.i].date)}\n${econ?.displayName ?? ''}  ${fmtValue(info, win[hov.i].value)}${cmp ? `\n${(all.data ?? []).find((x) => x.iso2 === cmpIso)?.displayName ?? ''}  ${fmtValue(info, cmp.pts.find((p) => p.date === win[hov.i].date)?.value)}` : ''}`}</TipBox>
        )}
      </div>
      <div className="eco-caption">{caption}{s && n ? <span className="src">{t('economy', '— SOURCE: %1 · %2', s.source, s.dataset).toUpperCase()}</span> : null}</div>
      <div className="eco-history">
        <div className="eco-micro">{t('economy', 'RECORDED HISTORY (REAL OFFICIAL VALUES)')}</div>
        <div className="eco-hrow head"><span>{t('economy', 'PERIOD')}</span><span>{t('economy', 'ACTUAL')}</span><span>{t('economy', 'CHANGE')}</span></div>
        {history.slice(0, 60).map((p, i) => {
          const prev = history[i + 1]?.value
          const ch = fin(p.value) && fin(prev) ? p.value - prev : null
          return (
            <div key={p.date} className="eco-hrow">
              <span>{s?.freq === 'A' ? p.date.slice(0, 4) : s?.freq === 'Q' ? `Q${Math.floor((Number(p.date.slice(5, 7)) - 1) / 3) + 1} ${p.date.slice(0, 4)}` : monthYear(p.date)}</span>
              <span>{fmtValue(info, p.value)}</span>
              <span style={{ color: !fin(ch) || Math.abs(ch) < 1e-12 ? eco.grey() : ch > 0 ? eco.cyan() : eco.red() }}>{fin(ch) ? `${ch >= 0 ? '+' : ''}${ch.toFixed(info?.info.decimals ?? 2)}` : '—'}</span>
            </div>
          )
        })}
      </div>
    </div>
  )
}
