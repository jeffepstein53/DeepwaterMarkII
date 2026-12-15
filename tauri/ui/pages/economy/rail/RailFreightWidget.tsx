// Economy › Rail Freight (widget economy/rail-freight, crates/dw-economy/src/rail): how much freight the railways of the
// main economies carry and what goods it is.
//   top      the countries that publish a series (US, China, the five largest EU economies, the UK, Canada, Japan,
//            Mexico, Korea, Australia) and COMPARE.
//   HISTORY  the chosen country's volume at its own frequency and unit (US monthly carloads and intermodal units, EU
//            quarterly tonnes or tonne-km, Canada monthly tonnes, the others the OECD ITF's tonne-km), 5Y / 10Y / MAX,
//            a crosshair with the value and its change on a year earlier, the latest figures and their period above.
//   GOODS    the latest window's share of each family of goods and its change on the same window a year earlier
//            (US: 13 weeks of the STB's weekly carloads, Canada: 3 months, EU: the last year), a sparkline per family;
//            a country with no breakdown says so.
//   COMPARE  every country on one chart, its trailing year's mean indexed to 2019 = 100 (units differ, seasons cancel
//            out) or its change on a year earlier; beside it each one's latest change and period.
// Layout: goods beside the chart when the widget is wide, below it when tall, else HISTORY / GOODS tabs; a menu of
// countries in place of the chips when narrow (phones). Settings per widget instance (useWidgetSetting). Texts:
// context "economy"; numbers in English (core/format).
import { useMemo, useRef, useState } from 'react'
import './rail.css'
import { useRpc, useShownEvent } from '../../../core/page'
import { useCanvas } from '../../../core/canvas'
import { alpha, font, pal } from '../../../core/theme'
import { num } from '../../../core/format'
import { useFingerMouse } from '../../../core/touch'
import { Flag, Panel, PillBar, Tip } from '../../../kit'
import type { WidgetProps } from '../../../widgets/registry'
import { useWidgetSetting, tw } from '../../../widgets/common/util'
import { seriesColor } from '../../../widgets/common/charts'
import type { RailCountry, RailFreight, RailFreq, RailGoods, RailMeasure } from '../../../api/rail'
import {
  type Pt, te, fin, toPts, yoyOf, byTime, yearBefore, compareSeries, primary, valueAt,
  period, periodIso, windowText, unitLong, amount, change, changeCls, FREQ_NAME,
} from './model'

const COMPARE = 'COMPARE'
const RANGES: [string, number][] = [['5Y', 5], ['10Y', 10], ['MAX', 0]]
const INFO = 'Rail freight of the main economies as each one publishes it, and the type of goods carried. The figures lag by months: each one\'s last period is shown.\n'
  + 'US: carloads and intermodal units (containers and trailers) a month, seasonally adjusted, from the Bureau of Transportation Statistics (the AAR\'s weekly reports; the series FRED shows). By goods: the Surface Transportation Board\'s EP 724 weekly carloads originated by the Class I railroads (the last 13 weeks against the same weeks a year earlier).\n'
  + 'CANADA: tonnes loaded a month, carload and intermodal, by 64 commodities (Statistics Canada, table 23-10-0216-01); by goods, the last 3 months against a year earlier.\n'
  + 'GERMANY, FRANCE, ITALY, POLAND, SPAIN: tonnes and tonne-km a quarter (Eurostat rail_go_quartal); by goods, the last year against the one before (rail_go_grpgood, NST 2007 groups).\n'
  + 'CHINA, UK, AUSTRALIA (annual), JAPAN, MEXICO, KOREA (monthly): tonne-km from the OECD\'s International Transport Forum. No series a program may read exists for China\'s monthly figures, Russia or India.\n'
  + 'COMPARE: each country\'s first series, its mean over the trailing year indexed to 2019 = 100, so carloads, tonnes and tonne-km read together and seasons cancel out; or its change on a year earlier (monthly series: 3-month mean).\n'
  + 'The sources\' categories are gathered by Deepwater into ten families (hover a row for its categories). Each source is read once a day.'

type Layout = 'side' | 'stack' | 'tabs'
/** The width of the panel beside the chart (CSS variable of .rf-body.side). */
const side = (px: number) => ({ '--rf-side': `${px}px` }) as React.CSSProperties

export default function RailFreightWidget({ w, h }: WidgetProps) {
  const [code, setCode] = useWidgetSetting<string>('rail.country', 'US')
  const [measures, setMeasures] = useWidgetSetting<Record<string, string>>('rail.measure', {})
  const [range, setRange] = useWidgetSetting<number>('rail.range', 1)
  const [cmode, setCmode] = useWidgetSetting<'index' | 'yoy'>('rail.compare', 'index')
  const [pane, setPane] = useWidgetSetting<number>('rail.pane', 0)
  const r = useRpc<RailFreight>('rail.freight', {}, [], 6 * 3600_000)
  useShownEvent('rail', () => r.reload())
  const d = r.data
  const countries = d?.countries ?? []
  const compare = code === COMPARE
  const country = compare ? null : countries.find((c) => c.code === code) ?? countries[0] ?? null
  const measure = country ? country.measures.find((m) => m.id === measures[country.code]) ?? country.measures[0] : null
  const families = useMemo(() => new Map(d?.families ?? []), [d])

  const layout: Layout = w >= 720 && h >= 300 ? 'side' : h >= 600 ? 'stack' : 'tabs'
  const narrow = w < 560
  const sideW = Math.round(Math.max(270, Math.min(400, w * 0.36)))
  const years = RANGES[range]?.[1] ?? 10
  const from = years ? Date.UTC(new Date().getUTCFullYear() - years, new Date().getUTCMonth(), 1) : -Infinity

  const picker = narrow ? (
    <select className="rf-select" value={compare ? COMPARE : country?.code ?? ''} onChange={(e) => setCode(e.target.value)}>
      {countries.map((c) => <option key={c.code} value={c.code}>{c.code} · {te(c.name)}</option>)}
      <option value={COMPARE}>{te('COMPARE')}</option>
    </select>
  ) : (
    <div className="rf-chips">
      {countries.map((c) => (
        <Tip key={c.code} text={`${te(c.name)} · ${te(FREQ_NAME[c.measures[0].freq])}${c.goods ? ` · ${te('by goods')}` : ''}`}>
          <button className={`rf-chip${!compare && country?.code === c.code ? ' on' : ''}`} onClick={() => setCode(c.code)}>
            <Flag code={c.code} w={14} h={10} />{c.code}
          </button>
        </Tip>
      ))}
      <button className={`rf-chip cmp${compare ? ' on' : ''}`} onClick={() => setCode(COMPARE)}>{te('COMPARE')}</button>
    </div>
  )

  const failed = (d?.sources ?? []).filter((s) => s.error)
  let body
  if (!d) body = <div className="rf-msg">{r.error || te('Loading…')}</div>
  else if (!countries.length) body = <div className="rf-msg">{d.refreshing ? te('Reading the sources (the first time, a few seconds)…') : failed.map((s) => `${s.name}: ${s.error}`).join('\n') || te('No data.')}</div>
  else if (compare) body = <Compare countries={countries} mode={cmode} setMode={setCmode} from={from} range={range} setRange={setRange} layout={layout} sideW={sideW} pane={pane} setPane={setPane} onPick={setCode} />
  else if (country && measure) body = (
    <div className={`rf-body ${layout}`} style={side(sideW)}>
      {layout === 'tabs' ? <PillBar variant="underline" px={10} items={[te('HISTORY'), te('BY GOODS')]} current={pane} onChange={setPane} /> : null}
      {layout !== 'tabs' || pane === 0 ? (
        <History country={country} measure={measure} from={from} range={range} setRange={setRange} compact={h < 330 || w < 420}
          setMeasure={(id) => setMeasures({ ...measures, [country.code]: id })} />
      ) : null}
      {layout !== 'tabs' || pane === 1 ? <GoodsPanel country={country} names={families} width={layout === 'side' ? sideW : w - 24} /> : null}
    </div>
  )

  return (
    <Panel className="wq rf" title={tw('Rail Freight')} info={te(INFO)} right={d?.refreshing ? <span className="rf-busy">{te('REFRESHING')}</span> : null}>
      {picker}
      {body}
      <Foot country={compare ? null : country} measure={compare ? null : measure} failed={failed.map((s) => te(s.name))} />
    </Panel>
  )
}

// ================================================================================================ history
function History(props: { country: RailCountry; measure: RailMeasure; from: number; range: number; setRange: (i: number) => void; compact: boolean; setMeasure: (id: string) => void }) {
  const { country, measure: m, from, range, setRange, compact, setMeasure } = props
  const series = useMemo(() => m.lines.map((l, i) => ({ label: te(l.label) || te(m.label), color: seriesColor(i), pts: toPts(l.points), freq: m.freq })), [m])
  return (
    <section className="rf-hist">
      <div className="rf-bar">
        {country.measures.length > 1 ? (
          <PillBar variant="boxed" px={9} items={country.measures.map((x) => te(x.id === 'tkm' ? 'TONNE-KM' : x.id === 't' ? 'TONNES' : 'CARLOADS'))}
            current={Math.max(0, country.measures.indexOf(m))} onChange={(i) => setMeasure(country.measures[i].id)} />
        ) : <span className="rf-unit">{unitLong(m.unit).toUpperCase()}</span>}
        <span className="rf-grow" />
        <PillBar variant="boxed" px={9} items={RANGES.map((x) => te(x[0]))} current={range} onChange={setRange} />
      </div>
      <div className={`rf-head${compact ? ' compact' : ''}`}>
        {m.lines.map((l, i) => (
          <div key={i} className="rf-figure">
            <span className="v">{amount(l.value, m.unit, 2)}</span>
            <span className={`c ${changeCls(l.yoy)}`}>{change(l.yoy)}</span>
            <span className="l">{m.lines.length > 1 ? <i style={{ background: seriesColor(i) }} /> : null}{te(l.label) || te(m.label)} · {te('y/y')}</span>
          </div>
        ))}
        <div className="rf-last">
          <span className="dw-micro">{te('LAST')}</span>
          <b>{periodIso(m.lines[0]?.last, m.freq)}</b>
          <span>{te(FREQ_NAME[m.freq])}{m.adjusted ? ` · ${te('SA')}` : ''}</span>
        </div>
      </div>
      <TimeChart series={series} from={from} fmt={(v, dec = 2) => amount(v, m.unit, dec)} yoy />
    </section>
  )
}

interface Series { label: string; color: string; pts: Pt[]; freq: RailFreq; code?: string; dash?: boolean }
/** 13 countries, 12 colours, some close (green and light green): from the eighth on, dashed lines. */
const DASHED = 7

/** Lines over time from `from` (ms), the value axis on the right; hover (or a finger across it) for the period's
 *  values, and their change on a year earlier when `yoy`. `hl`: a series drawn over the others, the rest faded. */
function TimeChart(props: { series: Series[]; from: number; fmt: (v: number, dec?: number) => string; yoy?: boolean; base?: number; hl?: string | null }) {
  const { series, from, fmt, yoy, base, hl } = props
  const [hover, setHover] = useState<number | null>(null)
  const geo = useRef({ x0: 0, x1: 1, t0: 0, t1: 1 })
  const shown = useMemo(() => series.map((s) => ({ ...s, vis: s.pts.filter((p) => p[0] >= from && fin(p[1])) })), [series, from])
  const box = useMemo(() => {
    let t0 = Infinity, t1 = -Infinity, lo = Infinity, hi = -Infinity
    for (const s of shown) for (const [x, v] of s.vis) { t0 = Math.min(t0, x); t1 = Math.max(t1, x); lo = Math.min(lo, v); hi = Math.max(hi, v) }
    if (base != null && Number.isFinite(lo)) { lo = Math.min(lo, base); hi = Math.max(hi, base) }
    if (lo === hi) { lo -= 1; hi += 1 }
    const pad = (hi - lo) * 0.07
    return { t0, t1, lo: lo - pad, hi: hi + pad }
  }, [shown, base])
  const ref = useCanvas((g, cw, ch) => {
    const p = pal()
    if (!Number.isFinite(box.t0)) { g.fillStyle = p.textMute; g.font = font.mono(11); g.fillText('—', 8, 18); return }
    g.font = font.mono(10)
    const step = nice((box.hi - box.lo) / Math.max(2, Math.floor(ch / 42)))
    const ticks: number[] = []
    for (let v = Math.ceil(box.lo / step) * step; v <= box.hi; v += step) ticks.push(Math.abs(v) < step * 1e-9 ? 0 : v)
    // the fewest decimals that tell the ticks apart (1.25M and 1.3M, not 1.3M twice)
    let dec = 0
    while (dec < 3 && new Set(ticks.map((v) => fmt(v, dec))).size < ticks.length) dec++
    const lw = Math.max(28, ...ticks.map((v) => g.measureText(fmt(v, dec)).width)) + 8
    const x0 = 2, x1 = cw - lw, y0 = 6, y1 = ch - 16
    geo.current = { x0, x1, t0: box.t0, t1: box.t1 }
    const X = (t: number) => x0 + ((t - box.t0) / Math.max(1, box.t1 - box.t0)) * (x1 - x0)
    const Y = (v: number) => y1 - ((v - box.lo) / (box.hi - box.lo)) * (y1 - y0)
    g.lineWidth = 1; g.textBaseline = 'middle'; g.textAlign = 'left'
    for (const v of ticks) {
      const y = Math.round(Y(v)) + 0.5
      g.strokeStyle = p.grid; g.beginPath(); g.moveTo(x0, y); g.lineTo(x1, y); g.stroke()
      g.fillStyle = p.textMute; g.fillText(fmt(v, dec), x1 + 6, y)
    }
    if (base != null) { const y = Math.round(Y(base)) + 0.5; g.strokeStyle = p.textFaint; g.setLineDash([4, 3]); g.beginPath(); g.moveTo(x0, y); g.lineTo(x1, y); g.stroke(); g.setLineDash([]) }
    // years on the time axis, as many as fit
    g.textAlign = 'center'; g.textBaseline = 'alphabetic'; g.fillStyle = p.textMute
    const y0Year = new Date(box.t0).getUTCFullYear(), y1Year = new Date(box.t1).getUTCFullYear()
    const every = Math.max(1, Math.ceil((y1Year - y0Year + 1) / Math.max(1, (x1 - x0) / 46)))
    for (let y = y0Year + 1; y <= y1Year; y++) {
      if ((y - y0Year) % every) continue
      const x = X(Date.UTC(y, 0, 1))
      if (x < x0 + 14 || x > x1 - 14) continue
      g.strokeStyle = alpha(p.grid, 140); g.beginPath(); g.moveTo(Math.round(x) + 0.5, y0); g.lineTo(Math.round(x) + 0.5, y1 + 3); g.stroke()
      g.fillText(String(y), x, ch - 3)
    }
    const order = hl ? [...shown.filter((s) => s.code !== hl), ...shown.filter((s) => s.code === hl)] : shown
    for (const s of order) {
      if (!s.vis.length) continue
      const faded = hl && s.code !== hl
      g.strokeStyle = faded ? alpha(s.color, 70) : s.color; g.lineWidth = hl && !faded ? 2.2 : 1.6; g.lineJoin = 'round'
      g.setLineDash(s.dash ? [5, 3] : [])
      g.beginPath()
      s.vis.forEach(([x, v], k) => (k ? g.lineTo(X(x), Y(v)) : g.moveTo(X(x), Y(v))))
      g.stroke()
      g.setLineDash([])
      if (s.vis.length < 40) { g.fillStyle = g.strokeStyle; for (const [x, v] of s.vis) { g.beginPath(); g.arc(X(x), Y(v), 1.8, 0, Math.PI * 2); g.fill() } }
    }
    if (hover != null) {
      const x = Math.round(X(hover)) + 0.5
      g.strokeStyle = p.borderHi; g.lineWidth = 1; g.beginPath(); g.moveTo(x, y0); g.lineTo(x, y1); g.stroke()
      for (const s of shown) {
        const q = valueAt(s.vis, hover, s.freq)
        if (!q) continue
        g.fillStyle = s.color; g.beginPath(); g.arc(X(q[0]), Y(q[1]), 3, 0, Math.PI * 2); g.fill()
      }
    }
  }, [shown, box, hover, fmt, base, hl])
  useFingerMouse(ref, { pan: 'y' })
  const rows = hover == null ? [] : shown.map((s) => {
    const q = valueAt(s.vis, hover, s.freq)
    if (!q) return null
    const prev = yoy ? byTime(s.pts)(yearBefore(q[0], s.freq)) : null
    return { s, q, y: fin(prev) && prev > 0 ? q[1] / prev - 1 : null }
  }).filter((x): x is NonNullable<typeof x> => !!x)
  const finest = shown.reduce<RailFreq>((f, s) => (rank(s.freq) < rank(f) ? s.freq : f), 'A')
  const right = hover != null && (hover - geo.current.t0) / Math.max(1, geo.current.t1 - geo.current.t0) < 0.5
  return (
    <div className="rf-chart">
      <canvas ref={ref}
        onMouseMove={(e) => {
          const rc = e.currentTarget.getBoundingClientRect(), gm = geo.current
          const f = Math.max(0, Math.min(1, (e.clientX - rc.left - gm.x0) / Math.max(1, gm.x1 - gm.x0)))
          setHover(gm.t0 + f * (gm.t1 - gm.t0))
        }}
        onMouseLeave={() => setHover(null)} />
      {rows.length ? (
        <div className="wq-tip rf-tip" style={right ? { right: 48 } : { left: 8 }}>
          <div className="d">{period(rows.length === 1 ? rows[0].q[0] : hover!, rows.length === 1 ? rows[0].s.freq : finest)}</div>
          {rows.slice(0, 14).map(({ s, q, y }) => (
            <div key={s.label}><i style={{ background: s.color }} /><span>{s.label}</span><b>{fmt(q[1])}</b>
              {yoy ? <em className={changeCls(y)}>{change(y)}</em> : null}</div>
          ))}
        </div>
      ) : null}
    </div>
  )
}
const rank = (f: RailFreq) => ({ W: 0, M: 1, Q: 2, A: 3 })[f]
function nice(raw: number) {
  const p = Math.pow(10, Math.floor(Math.log10(raw || 1)))
  const m = raw / p
  return (m < 1.5 ? 1 : m < 3 ? 2 : m < 7 ? 5 : 10) * p
}

// ================================================================================================ goods
function GoodsPanel({ country, names, width }: { country: RailCountry; names: Map<string, string>; width: number }) {
  const g = country.goods
  if (!g) return (
    <section className="rf-goods">
      <div className="rf-sub">{te('BY TYPE OF GOODS')}</div>
      <div className="rf-none">{country.goodsSource
        ? te('The breakdown by goods (%1) is not loaded yet.', country.goodsSource)
        : te('No breakdown by goods published for %1.', te(country.name))}</div>
    </section>
  )
  const max = Math.max(...g.families.map((f) => f.share), 0.01)
  const spark = width >= 300
  const when = windowText(g.from, g.to, g.periods, g.freq)
  const before = g.prevFrom && g.prevTo ? windowText(g.prevFrom, g.prevTo, g.periods, g.freq) : null
  const totalChange = fin(g.prevTotal) && g.prevTotal > 0 ? g.total / g.prevTotal - 1 : null
  return (
    <section className="rf-goods">
      <div className="rf-sub">{te('BY TYPE OF GOODS')}</div>
      <div className="rf-note">{before ? te('%1 against %2', when, before) : when} · {unitLong(g.unit)}</div>
      <div className={`rf-rows${spark ? ' spark' : ''}`}>
        <div className="rf-row head"><span>{te('FAMILY')}</span><span>{te('SHARE')}</span><span>{te('Y/Y')}</span>{spark ? <span>{g.sparkStep === 'a' ? te('YEARS') : g.sparkStep === 'm' ? te('3 YEARS') : te('2 YEARS')}</span> : null}</div>
        {g.families.map((f) => (
          <Tip key={f.id} text={famTip(f, g, names, when, before)}>
            <div className="rf-row">
              <span className="n"><b>{te(names.get(f.id) ?? f.id)}</b><i style={{ width: `${(f.share / max) * 100}%` }} /></span>
              <span>{num(f.share * 100, 1)}%</span>
              <span className={changeCls(f.change)}>{change(f.change)}</span>
              {spark ? <Spark pts={f.spark} up={(f.change ?? 0) >= 0} /> : null}
            </div>
          </Tip>
        ))}
        <div className="rf-row total"><span className="n"><b>{te('Total')}</b></span><span>{amount(g.total, g.unit, 2)}</span><span className={changeCls(totalChange)}>{change(totalChange)}</span>{spark ? <span /> : null}</div>
      </div>
    </section>
  )
}
function famTip(f: RailGoods['families'][number], g: RailGoods, names: Map<string, string>, when: string, before: string | null): string {
  const u = unitLong(g.unit)
  const lines = [te(names.get(f.id) ?? f.id), `${when}: ${num(f.value, 0)} ${u} (${num(f.share * 100, 1)}%)`]
  if (before && fin(f.prev)) lines.push(`${before}: ${num(f.prev, 0)} ${u} (${change(f.change)})`)
  lines.push(te('Includes: %1', f.members.map((m) => te(m)).join(', ')))
  return lines.join('\n')
}
function Spark({ pts, up }: { pts: [string, number][]; up: boolean }) {
  const ref = useCanvas((g, w, h) => {
    const p = pal()
    const v = pts.map((x) => x[1]).filter(fin)
    if (v.length < 2) return
    const lo = Math.min(...v), hi = Math.max(...v), span = hi - lo || 1
    g.strokeStyle = up ? p.up : p.down; g.lineWidth = 1.2; g.lineJoin = 'round'; g.beginPath()
    pts.forEach(([, y], i) => { const x = 1 + (i / (pts.length - 1)) * (w - 2), yy = h - 2 - ((y - lo) / span) * (h - 4); i ? g.lineTo(x, yy) : g.moveTo(x, yy) })
    g.stroke()
  }, [pts, up])
  return <canvas ref={ref} className="rf-spark" />
}

// ================================================================================================ compare
function Compare(props: {
  countries: RailCountry[]; mode: 'index' | 'yoy'; setMode: (m: 'index' | 'yoy') => void; from: number; range: number; setRange: (i: number) => void
  layout: Layout; sideW: number; pane: number; setPane: (i: number) => void; onPick: (code: string) => void
}) {
  const { countries, mode, setMode, from, range, setRange, layout, sideW, pane, setPane, onPick } = props
  const [hl, setHl] = useState<string | null>(null)
  const series = useMemo<Series[]>(() => countries.map((c, i) => ({ label: c.code, code: c.code, color: seriesColor(i), dash: i >= DASHED, pts: compareSeries(c, mode), freq: c.measures[0].freq })), [countries, mode])
  const rows = useMemo(() => countries.map((c, i) => {
    const { pts, freq } = primary(c)
    const last = pts.at(-1)
    const y = yoyOf(pts, freq).at(-1)
    return { c, color: seriesColor(i), dash: i >= DASHED, last: last ? period(last[0], freq) : '—', yoy: y && last && y[0] === last[0] ? y[1] : null, freq, m: c.measures[0] }
  }), [countries])
  return (
    <div className={`rf-body ${layout}`} style={side(sideW)}>
      {layout === 'tabs' ? <PillBar variant="underline" px={10} items={[te('CHART'), te('COUNTRIES')]} current={pane} onChange={setPane} /> : null}
      {layout !== 'tabs' || pane === 0 ? (
        <section className="rf-hist">
          <div className="rf-bar">
            <PillBar variant="boxed" px={9} items={[te('INDEX 2019 = 100'), te('Y/Y %')]} current={mode === 'index' ? 0 : 1} onChange={(i) => setMode(i ? 'yoy' : 'index')} />
            <span className="rf-grow" />
            <PillBar variant="boxed" px={9} items={RANGES.map((x) => te(x[0]))} current={range} onChange={setRange} />
          </div>
          <TimeChart series={series} from={from} hl={hl} base={mode === 'index' ? 100 : 0}
            fmt={mode === 'index' ? (v, dec = 1) => num(v, dec) : (v) => `${v > 0 ? '+' : v < 0 ? '−' : ''}${num(Math.abs(v), Math.abs(v) < 10 ? 1 : 0)}%`} />
        </section>
      ) : null}
      {layout !== 'tabs' || pane === 1 ? (
        <section className="rf-goods">
          <div className="rf-sub">{te('LATEST, ON A YEAR EARLIER')}</div>
          <div className="rf-rows legend">
            {rows.map((x) => (
              <Tip key={x.c.code} text={`${te(x.c.name)}: ${te(x.m.label)} (${unitLong(x.m.unit)}), ${te(FREQ_NAME[x.freq])}\n${te(x.m.source)}\n${te('Click to open it.')}`}>
                <div className={`rf-row click${hl === x.c.code ? ' hl' : ''}`} onMouseEnter={() => setHl(x.c.code)} onMouseLeave={() => setHl(null)} onClick={() => onPick(x.c.code)}>
                  <span className="n"><b><i className={`sw${x.dash ? ' dash' : ''}`} style={{ background: x.dash ? undefined : x.color, color: x.color }} /><Flag code={x.c.code} w={14} h={10} />{te(x.c.name)}</b></span>
                  <span className={changeCls(x.yoy)}>{change(x.yoy)}</span>
                  <span className="p">{x.last}</span>
                </div>
              </Tip>
            ))}
          </div>
        </section>
      ) : null}
    </div>
  )
}

// ================================================================================================ footnote
function Foot({ country, measure, failed }: { country: RailCountry | null; measure: RailMeasure | null; failed: string[] }) {
  const parts: string[] = []
  if (country && measure) {
    parts.push(`${te(measure.source)} · ${unitLong(measure.unit)} · ${te(FREQ_NAME[measure.freq])}${measure.adjusted ? ` · ${te('seasonally adjusted')}` : ''} · ${te('last %1', periodIso(measure.lines[0]?.last, measure.freq))}`)
    if (country.goods) parts.push(`${te('Goods')}: ${te(country.goods.source)}`)
  } else parts.push(te('Index: mean of the trailing year, 2019 = 100. Sources: BTS, Statistics Canada, Eurostat, OECD ITF.'))
  return (
    <div className="rf-foot">
      {parts.map((p, i) => <div key={i} title={p}>{p}</div>)}
      {failed.length ? <div className="warn">{te('Not refreshed (last data kept): %1', failed.join(', '))}</div> : null}
    </div>
  )
}
