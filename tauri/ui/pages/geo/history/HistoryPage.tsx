// Geo › History: the history of sea traffic, from IMF PortWatch (ships counted from AIS by the IMF and the UN Global
// Platform, daily since 2019) and Global Fishing Watch (where merchant ships were, month by month; the user's own token).
// Left, the sidebar: PERIOD, LAYERS (the chokepoints' circles, the heat map and its status), CHOKEPOINTS (each with its
// traffic on the day shown and how it compares with the period's average; a click flies there and charts it), RUSSIA'S
// TANKER EXPORTS (its ports' last 28 days against the same days a year earlier). Centre, the globe (GeoGlobe.tsx) with the
// day shown, and under it the time bar: ▶ replays the period at 1 day, 1 week or 1 month a second. Below, three charts:
// the world's port calls and the transits of the chosen chokepoint (all 28 summed when none), both by vessel type, and
// Russia's tanker exports by sea, all stacked. Phones (width < 760): everything in one column.
// Historical data only: no live AIS stream, no ship's own track (geo-traffic decisions, 2026-12-08).
// Settings: geo.history.range, geo.history.smooth, geo.history.points, geo.history.heat.
import { useEffect, useMemo, useRef, useState } from 'react'
import '../geo/geo.css'
import './history.css'
import { t } from '../../../core/i18n'
import { openWebLink } from '../../../core/ipc'
import { useAnimationFrame, usePageActive, useRpc } from '../../../core/page'
import { useSetting } from '../../../core/settings'
import { useCanvas } from '../../../core/canvas'
import { alpha, font, map, mix, pal } from '../../../core/theme'
import { date as fmtDate, num, pct } from '../../../core/format'
import { Panel } from '../../../kit'
import { shellHooks } from '../../../shell/hooks'
import type { Counts, Exports, Heat, History, Sea, VesselType } from '../../../api/geo'
import { countries, type Country } from '../geo/data'
import { GeoGlobe, type GlobeHandle, type HeatLayer, type Point, type Sel } from '../geo/GeoGlobe'

const RANGES: { id: string; label: string; days: number }[] = [
  { id: '1m', label: '1M', days: 31 }, { id: '3m', label: '3M', days: 92 }, { id: '1y', label: '1Y', days: 366 },
  { id: '3y', label: '3Y', days: 1096 }, { id: 'all', label: 'ALL', days: 0 },
]
/** Replay speeds, days per second. */
const SPEEDS: { days: number; label: string }[] = [{ days: 1, label: '1 D/S' }, { days: 7, label: '1 W/S' }, { days: 30, label: '1 M/S' }]
const TYPE_LABEL: Record<VesselType, string> = { container: 'Container', dry_bulk: 'Dry bulk', general_cargo: 'General cargo', roro: 'Ro-ro', tanker: 'Tanker' }
export const typeColour = (k: VesselType) => map({ container: '#4fb3d9', dry_bulk: '#c9a27a', general_cargo: '#a08cc8', roro: '#8dbfa8', tanker: '#e0666b' }[k])
const SEA_LABEL: Record<Sea, string> = { baltic: 'Baltic', black: 'Black Sea & Azov', arctic: 'Arctic', pacific: 'Pacific', caspian: 'Caspian', other: 'Other' }
const seaColour = (k: Sea) => map({ baltic: '#4fb3d9', black: '#e07a4f', arctic: '#cfe3ea', pacific: '#8dbfa8', caspian: '#c9a27a', other: '#8c96a8' }[k])
const typeLabel = (k: string) => t('geo', TYPE_LABEL[k as VesselType])
const typeCol = (k: string) => typeColour(k as VesselType)
const seaLabel = (k: string) => t('geo', SEA_LABEL[k as Sea])
const seaCol = (k: string) => seaColour(k as Sea)
/** Tonnes as Mt (1 decimal under 10 Mt, else none) or kt. */
const tonnesText = (v: number) => (v >= 1e6 ? `${num(v / 1e6, v >= 1e7 ? 0 : 1)} Mt` : `${num(v / 1e3, 0)} kt`)
const PORTWATCH = 'https://portwatch.imf.org'
const GFW = 'https://globalfishingwatch.org'

const sum = (c: Counts | null) => (c ? c[0] + c[1] + c[2] + c[3] + c[4] : NaN)
/** The mean of the days i-6 … i that have a value (NaN when none). */
function avg7(v: ArrayLike<number>, i: number): number {
  let s = 0, n = 0
  for (let k = Math.max(0, i - 6); k <= i; k++) if (!Number.isNaN(v[k])) { s += v[k]; n++ }
  return n ? s / n : NaN
}
function mean(v: ArrayLike<number>, a: number, b: number): number {
  let s = 0, n = 0
  for (let k = a; k <= b; k++) if (!Number.isNaN(v[k])) { s += v[k]; n++ }
  return n ? s / n : NaN
}
const dayDate = (d: string) => new Date(`${d}T12:00:00Z`)
const longDay = (d: string) => (d ? fmtDate(dayDate(d), { day: 'numeric', month: 'long', year: 'numeric' }) : '—')
const shortDay = (d: string) => fmtDate(dayDate(d), { day: 'numeric', month: 'short' })
const monthYear = (d: string) => fmtDate(dayDate(d), { month: 'short', year: '2-digit' })
const monthLong = (m: string) => fmtDate(dayDate(`${m}-15`), { month: 'long', year: 'numeric' })

/** The heat tiles (Web Mercator PNGs) put together into one picture of the world. */
async function heatImage(h: Heat): Promise<ImageData | null> {
  const n = 1 << h.zoom, T = 256
  const c = document.createElement('canvas')
  c.width = n * T; c.height = n * T
  const g = c.getContext('2d', { willReadFrequently: true })
  if (!g) return null
  for (const tile of h.tiles) {
    const bytes = Uint8Array.from(atob(tile.png), (ch) => ch.charCodeAt(0))
    try {
      const bmp = await createImageBitmap(new Blob([bytes], { type: 'image/png' }))
      g.drawImage(bmp, tile.x * T, tile.y * T, T, T)
      bmp.close()
    } catch (e) { console.warn('[geo] heat tile', tile.x, tile.y, e) }
  }
  return g.getImageData(0, 0, c.width, c.height)
}

export default function HistoryPage() {
  const active = usePageActive()
  const [land, setLand] = useState<Country[]>([])
  useEffect(() => { countries().then(setLand).catch((e) => console.error('[geo] macro/countries.json', e)) }, [])
  const hist = useRpc<History>(active ? 'geo.history' : null, { from: '' }, [active], 3600_000)
  const h = hist.data
  const exp = useRpc<Exports>(active ? 'geo.exports' : null, { from: '' }, [active], 3600_000)

  const [rangeId, setRangeId] = useSetting<string>('geo.history.range', '1y')
  const [smooth, setSmooth] = useSetting<boolean>('geo.history.smooth', true)
  const [showPoints, setShowPoints] = useSetting<boolean>('geo.history.points', true)
  const [showHeat, setShowHeat] = useSetting<boolean>('geo.history.heat', true)
  const [selId, setSelId] = useState<string | null>(null)
  const [cur, setCur] = useState(-1)
  const [playing, setPlaying] = useState(false)
  const [speed, setSpeed] = useState(7)
  const globe = useRef<GlobeHandle>(null)

  // each chokepoint's daily totals (NaN: no row), and the last day PortWatch counted transits
  const totals = useMemo(() => (h?.chokepoints ?? []).map((c) => Float64Array.from(c.transits, sum)), [h])
  const last = useMemo(() => {
    if (!h) return -1
    for (let i = h.days.length - 1; i >= 0; i--) if (h.chokepoints.some((c) => c.transits[i])) return i
    return h.days.length - 1
  }, [h])
  const range = RANGES.find((r) => r.id === rangeId) ?? RANGES[2]
  const first = last < 0 ? 0 : range.days ? Math.max(0, last - range.days + 1) : 0
  // the day shown: the last one at first, kept inside the period
  useEffect(() => { if (last >= 0) setCur((c) => (c < 0 || c > last ? last : Math.max(first, c))) }, [last, first])
  const day = cur >= 0 && h ? h.days[cur] : ''

  // replay: `speed` days a second, stops at the last day
  const clock = useRef({ last: 0, acc: 0 })
  useEffect(() => { clock.current = { last: 0, acc: 0 } }, [playing])
  useAnimationFrame((now) => {
    const c = clock.current
    const dt = c.last ? Math.min(0.25, (now - c.last) / 1000) : 0
    c.last = now
    c.acc += dt * speed
    const step = Math.floor(c.acc)
    if (step < 1) return
    c.acc -= step
    setCur((x) => {
      const n = Math.min(last, x + step)
      if (n >= last) setPlaying(false)
      return n
    })
  }, 20, playing)
  const play = () => {
    if (playing) { setPlaying(false); return }
    if (cur >= last) setCur(first)   // from the start again
    setPlaying(true)
  }

  // the chokepoints: the day's traffic (7-day average or the day), against the period's average
  const rows = useMemo(() => {
    if (!h || cur < 0) return []
    return h.chokepoints.map((c, i) => {
      const v = smooth ? avg7(totals[i], cur) : totals[i][cur]
      const avg = mean(totals[i], first, last)
      return { c, i, v, avg, ratio: avg > 0 && !Number.isNaN(v) ? v / avg : NaN }
    }).sort((a, b) => (b.avg || 0) - (a.avg || 0))
  }, [h, totals, cur, first, last, smooth])
  const vmax = useMemo(() => Math.max(1, ...rows.map((r) => r.avg || 0)), [rows])
  const points = useMemo<Point[]>(() => {
    if (!showPoints) return []
    const p = pal()
    return rows.filter((r) => !Number.isNaN(r.v)).map((r) => {
      const k = r.ratio
      const colour = Number.isNaN(k) ? p.textDim : k < 1 ? mix(p.accent, p.down, Math.min(1, (1 - k) / 0.5)) : mix(p.accent, p.up, Math.min(1, (k - 1) / 0.5))
      return { id: r.c.id, name: r.c.name, lon: r.c.lon, lat: r.c.lat, r: Math.min(30, 4 + 20 * Math.sqrt(Math.max(0, r.v) / vmax)), colour }
    })
  }, [rows, vmax, showPoints])
  const selRow = rows.find((r) => r.c.id === selId)
  const selected: Sel | null = selRow ? { type: 'point', point: points.find((p) => p.id === selId) ?? { id: selRow.c.id, name: selRow.c.name, lon: selRow.c.lon, lat: selRow.c.lat, r: 0, colour: '' } } : null
  const choose = (id: string | null, fly = false) => {
    setSelId(id)
    const r = rows.find((x) => x.c.id === id)
    if (r && fly) globe.current?.flyTo(r.c.lon, r.c.lat)
  }

  // the heat map of the day's month, asked once the month stays put for half a second (a replay skips through months)
  const month = day.slice(0, 7)
  const [heatMonth, setHeatMonth] = useState('')
  useEffect(() => {
    if (!showHeat || !month) return
    const id = setTimeout(() => setHeatMonth(month), heatMonth ? 500 : 0)
    return () => clearTimeout(id)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [month, showHeat])
  const heat = useRpc<Heat>(showHeat && active && heatMonth ? 'geo.heatmap' : null, { month: heatMonth }, [heatMonth, showHeat, active])
  const [heatLayer, setHeatLayer] = useState<HeatLayer | null>(null)
  useEffect(() => {
    const d = heat.data
    if (!d || d.status !== 'ok' || !d.tiles.length) { if (d && d.status !== 'ok') setHeatLayer(null); return }
    let alive = true
    heatImage(d).then((image) => { if (alive && image) setHeatLayer({ key: d.month, image }) })
    return () => { alive = false }
  }, [heat.data])

  const chokeSeries = useMemo<(Counts | null)[]>(() => {
    if (!h) return []
    const c = h.chokepoints.find((x) => x.id === selId)
    if (c) return c.transits
    // all of them, summed
    return h.days.map((_, i) => {
      let any = false
      const s: Counts = [0, 0, 0, 0, 0]
      for (const x of h.chokepoints) { const v = x.transits[i]; if (v) { any = true; for (let k = 0; k < 5; k++) s[k] += v[k] } }
      return any ? s : null
    })
  }, [h, selId])

  // Russia's tanker exports on History's days (thousand tonnes a day by sea; null after PortWatch's last day for ports)
  const expSeries = useMemo<(number[] | null)[]>(() => {
    const e = exp.data
    if (!h || !e) return []
    const at = new Map(e.days.map((d, i) => [d, i]))
    return h.days.map((d) => { const i = at.get(d); return i == null ? null : e.tonnes[i].map((v) => v / 1000) })
  }, [h, exp.data])
  const expTotals = useMemo(() => {
    const l = exp.data?.ports ?? []
    return { now: l.reduce((s, p) => s + p.last28, 0), before: l.reduce((s, p) => s + p.yearBefore, 0) }
  }, [exp.data])
  const lastExpDay = exp.data?.days[exp.data.days.length - 1] ?? ''

  return (
    <div className="geo geo-hist">
      <aside className="geo-side">
        <Panel title={t('geo', 'PERIOD')} info={t('geo', 'The days the globe replays and the charts show. PortWatch counts ships from AIS every day since 1 January 2019 and publishes each day a few days later.')}>
          <div className="geo-pills">
            {RANGES.map((r) => <button key={r.id} className={r.id === range.id ? 'on' : ''} onClick={() => setRangeId(r.id)}>{t('geo', r.label)}</button>)}
          </div>
          <div className="geo-pills geo-hist-gap">
            <button className={smooth ? 'on' : ''} onClick={() => setSmooth(true)}>{t('geo', '7-DAY AVERAGE')}</button>
            <button className={!smooth ? 'on' : ''} onClick={() => setSmooth(false)}>{t('geo', 'EACH DAY')}</button>
          </div>
        </Panel>

        <Panel title={t('geo', 'LAYERS')}>
          <div className="geo-list">
            <button className={`geo-row geo-toggle${showPoints ? ' on' : ''}`} onClick={() => setShowPoints(!showPoints)}>
              <i className={`geo-check${showPoints ? ' on' : ''}`} /><i className="geo-hist-swatch" /><span className="geo-name">{t('geo', 'Chokepoint traffic')}</span>
            </button>
            <div className="geo-foot geo-hist-indent">{t('geo', 'Circle: ships through it that day. Colour: below its average for the period (red), near it (amber), above it (green).')}</div>
            <button className={`geo-row geo-toggle${showHeat ? ' on' : ''}`} onClick={() => setShowHeat(!showHeat)}>
              <i className={`geo-check${showHeat ? ' on' : ''}`} /><i className="geo-hist-heat" /><span className="geo-name">{t('geo', 'Where ships went (heat map)')}</span>
            </button>
            {showHeat ? <div className="geo-hist-status"><HeatStatus heat={heat.data} error={heat.error} loading={heat.loading} month={heatMonth} /></div> : null}
          </div>
        </Panel>

        <Panel title={t('geo', "RUSSIA'S TANKER EXPORTS")} info={EXPORTS_INFO()}>
          {exp.data ? (
            <div className="geo-list">
              <div className="geo-hist-exp-sum">
                <span>{t('geo', '28 days to %1', shortDay(lastExpDay))}</span>
                <b>{tonnesText(expTotals.now)}</b>
                {expTotals.before > 0 ? <span style={{ color: expTotals.now < expTotals.before * 0.9 ? 'var(--down)' : expTotals.now > expTotals.before * 1.1 ? 'var(--up)' : undefined }}>
                  {t('geo', '%1 on a year earlier', pct((expTotals.now / expTotals.before - 1) * 100, 0))}</span> : null}
              </div>
              {exp.data.ports.slice(0, 10).map((p) => (
                <div key={p.id} className="geo-row geo-hist-row geo-hist-exp-row on" title={`${p.name} · ${seaLabel(p.sea)}`}>
                  <i className="geo-dot" style={{ background: seaColour(p.sea), borderColor: seaColour(p.sea) }} />
                  <span className="geo-name">{p.name}</span>
                  <span className="geo-px">{tonnesText(p.last28)}</span>
                  <span className="geo-ch" style={{ color: p.yearBefore > 0 && p.last28 < p.yearBefore * 0.9 ? 'var(--down)' : p.yearBefore > 0 && p.last28 > p.yearBefore * 1.1 ? 'var(--up)' : 'var(--text-dim)' }}>
                    {p.yearBefore > 0 ? pct((p.last28 / p.yearBefore - 1) * 100, 0) : t('geo', 'new')}</span>
                </div>
              ))}
              {exp.data.error ? <div className="geo-foot geo-hist-indent">{t('geo', 'Not refreshed: %1', exp.data.error)}</div> : null}
              <div className="geo-foot geo-hist-indent">{t('geo', 'Tonnes loaded on tankers over the last 28 days PortWatch has, against the same days a year earlier. A floor: ships that hide from AIS are missed.')}</div>
            </div>
          ) : exp.error ? <div className="dw-status error">{t('geo', 'PortWatch: %1', exp.error)}</div>
            : <div className="geo-foot">{t('geo', 'Reading PortWatch (the first time, every day since 2019)…')}</div>}
        </Panel>

        <Panel title={t('geo', 'CHOKEPOINTS')} info={t('geo', "Ships through each of PortWatch's 28 chokepoints on the day shown, and how far that is from its average over the period. Click one to fly there and chart it; click it again to chart all of them.")}>
          <div className="geo-list">
            {rows.map((r) => (
              <button key={r.c.id} className={`geo-row geo-hist-row${r.c.id === selId ? ' on sel' : ''}`} onClick={() => choose(r.c.id === selId ? null : r.c.id, r.c.id !== selId)}>
                <span className="geo-name">{r.c.name}</span>
                <span className="geo-px">{Number.isNaN(r.v) ? '—' : num(r.v, smooth ? 1 : 0)}</span>
                <span className="geo-ch" style={{ color: Number.isNaN(r.ratio) ? undefined : r.ratio < 0.9 ? 'var(--down)' : r.ratio > 1.1 ? 'var(--up)' : 'var(--text-dim)' }}>
                  {Number.isNaN(r.ratio) ? '' : pct((r.ratio - 1) * 100, 0)}</span>
              </button>
            ))}
          </div>
          <div className="geo-foot geo-hist-src">
            {t('geo', 'Sources: UN Global Platform; IMF PortWatch.')}{' '}
            <button className="geo-link" onClick={() => openWebLink(PORTWATCH)}>portwatch.imf.org</button>
          </div>
        </Panel>
      </aside>

      <main className="geo-hist-main">
        <div className="geo-main geo-hist-globe">
          <GeoGlobe ref={globe} countries={land} lanes={[]} chokes={[]} sites={[]} points={points} heat={showHeat ? heatLayer : null}
            selected={selected} onSelect={(s) => choose(s?.type === 'point' ? s.point.id : null)} hint={t('geo', 'Drag to spin · scroll to zoom · click a circle')} />
          {selRow && h ? (
            <Panel title={t('geo', 'DETAIL')} className="geo-card" right={<button className="geo-mini" onClick={() => setSelId(null)} title={t('geo', 'Close')}>✕</button>}>
              <ChokeDetail name={selRow.c.name} day={day} counts={h.chokepoints[selRow.i].transits[cur] ?? null} types={h.types} v={selRow.v} avg={selRow.avg} smooth={smooth} />
            </Panel>
          ) : null}
          {!h && !hist.error ? <div className="geo-hist-wait">{t('geo', 'Reading PortWatch…')}</div> : null}
          {hist.error ? <div className="dw-status error geo-hist-wait">{t('geo', 'PortWatch: %1', hist.error)}</div> : null}
        </div>

        <div className="geo-hist-time">
          <button className={`geo-hist-play${playing ? ' on' : ''}`} onClick={play} disabled={!h} title={playing ? t('geo', 'Pause') : t('geo', 'Replay the period')}>{playing ? '❚❚' : '▶'}</button>
          <div className="geo-pills">
            {SPEEDS.map((s) => <button key={s.days} className={speed === s.days ? 'on' : ''} onClick={() => setSpeed(s.days)}>{t('geo', s.label)}</button>)}
          </div>
          <input type="range" min={first} max={Math.max(first, last)} value={Math.max(first, cur)} disabled={!h}
            onChange={(e) => { setPlaying(false); setCur(Number(e.target.value)) }} aria-label={t('geo', 'Day shown')} />
          <span className="geo-hist-day">{longDay(day)}</span>
        </div>
        {h?.error ? <div className="geo-status geo-err">{t('geo', 'PortWatch could not be read again (%1): the days already read are shown.', h.error)}</div> : null}

        <div className="geo-hist-charts">
          <Panel title={t('geo', 'WORLD PORT CALLS')} info={t('geo', "Port calls a day at PortWatch's 2,071 ports, by vessel type (IMF PortWatch, from AIS).")}>
            <TrafficChart days={h?.days ?? []} series={h?.calls ?? []} keys={h?.types ?? []} label={typeLabel} colour={typeCol} first={first} last={last} cur={cur} smooth={smooth}
              onPick={(i) => { setPlaying(false); setCur(i) }} />
          </Panel>
          <Panel title={selRow ? t('geo', 'TRANSITS · %1', selRow.c.name.toUpperCase()) : t('geo', 'TRANSITS · ALL 28 CHOKEPOINTS')}
            info={selRow ? t('geo', 'Ships through this chokepoint a day, by vessel type (IMF PortWatch, from AIS).')
              : t('geo', 'Ships through the 28 chokepoints a day, summed: a ship that goes through several is counted at each one. Pick a chokepoint to chart it alone.')}>
            <TrafficChart days={h?.days ?? []} series={chokeSeries} keys={h?.types ?? []} label={typeLabel} colour={typeCol} first={first} last={last} cur={cur} smooth={smooth}
              onPick={(i) => { setPlaying(false); setCur(i) }} />
          </Panel>
          <Panel title={t('geo', "RUSSIA · TANKER EXPORTS (KT/DAY)")} info={EXPORTS_INFO()}>
            {exp.error ? <div className="dw-status error">{t('geo', 'PortWatch: %1', exp.error)}</div>
              : <TrafficChart days={h?.days ?? []} series={expSeries} keys={exp.data?.seas ?? []} label={seaLabel} colour={seaCol} first={first} last={last} cur={cur} smooth={smooth}
                onPick={(i) => { setPlaying(false); setCur(i) }} />}
          </Panel>
        </div>
      </main>
    </div>
  )
}

const EXPORTS_INFO = () => t('geo', "The tonnes loaded on tankers at Russia's ports each day (crude oil, refined products, liquefied gas and chemicals together), estimated by the IMF from AIS: a ship's draught before and after its call. Ports grouped by sea. A floor, not the whole trade: tankers that switch AIS off or fake their position (the shadow fleet) are missed, and some terminals are not PortWatch ports (the CPC terminal near Novorossiysk; Kozmino is counted in Nakhodka). Read the trend and the breaks, not the level. Source: IMF PortWatch.")

function HeatStatus({ heat, error, loading, month }: { heat: Heat | undefined; error: string | null; loading: boolean; month: string }) {
  const sources = <button className="geo-link" onClick={() => shellHooks.navigate('sources/sources')}>{t('geo', 'Open Sources')}</button>
  let body: React.ReactNode
  if (error) body = <span className="geo-err">{error}</span>
  else if (!heat || (loading && heat.month !== month)) body = <span>{t('geo', 'Reading Global Fishing Watch…')}</span>
  else if (heat.status === 'nokey') body = (
    <span>{t('geo', 'The heat map needs a free Global Fishing Watch token (non-commercial use only), entered in Sources.')}{' '}
      <button className="geo-link" onClick={() => openWebLink('https://globalfishingwatch.org/our-apis/tokens')}>globalfishingwatch.org</button>{' · '}{sources}</span>)
  else if (heat.status === 'disabled') body = <span>{t('geo', 'Global Fishing Watch is switched off in Sources.')}</span>
  else if (heat.status === 'later') body = <span>{t('geo', 'Global Fishing Watch has not published %1 yet.', monthLong(heat.month))}</span>
  else if (heat.status === 'error') body = <span className="geo-err">{t('geo', 'Global Fishing Watch: %1', heat.error)}</span>
  else body = <span>{t('geo', '%1: hours of cargo ships and tankers in each place (AIS vessel presence).', monthLong(heat.month))}</span>
  return (
    <>
      <div className="geo-status">{body}</div>
      <div className="geo-foot">
        <button className="geo-link" onClick={() => openWebLink(GFW)}>{t('geo', 'Powered by Global Fishing Watch')}</button>
        {' · '}{t('geo', 'Satellite and coastal receivers, a month at a time, up to 4 days ago.')}
      </div>
    </>
  )
}

function ChokeDetail(props: { name: string; day: string; counts: Counts | null; types: VesselType[]; v: number; avg: number; smooth: boolean }) {
  const { counts, types, v, avg, smooth } = props
  const row = (k: React.ReactNode, val: React.ReactNode, key?: string) => <div className="geo-quote" key={key}><span>{k}</span><span className="geo-px">{val}</span></div>
  return (
    <div className="geo-detail">
      <div className="geo-title">{props.name}</div>
      <div className="geo-sub">{longDay(props.day)}</div>
      <div className="geo-fact"><span className="dw-micro">{t('geo', 'SHIPS THROUGH IT THAT DAY')}</span></div>
      {types.map((k, i) => row(<span className="geo-kv"><i className="geo-dot" style={{ background: typeColour(k), borderColor: typeColour(k) }} />{t('geo', TYPE_LABEL[k])}</span>, counts ? String(counts[i]) : '—', k))}
      {row(<b>{t('geo', 'Total')}</b>, counts ? <b>{sum(counts)}</b> : '—')}
      {smooth ? row(t('geo', '7-day average'), Number.isNaN(v) ? '—' : num(v, 1)) : null}
      {row(t('geo', 'Average over the period'), Number.isNaN(avg) ? '—' : num(avg, 1))}
      {avg > 0 && !Number.isNaN(v) ? row(t('geo', 'Against the average'), <span style={{ color: v < avg * 0.9 ? 'var(--down)' : v > avg * 1.1 ? 'var(--up)' : undefined }}>{pct((v / avg - 1) * 100, 0)}</span>) : null}
      <div className="geo-foot">{t('geo', 'A ship is counted again at the same chokepoint only after 48 hours (PortWatch).')}</div>
    </div>
  )
}

/** Stacked areas of the vessel types, day by day over [first, last], with the day shown as a line; a click or a drag
 *  picks a day. */
/** A stacked chart of daily series (`keys` in the order of each day's values), the day shown marked; a click or a drag
 * picks a day. */
function TrafficChart(props: {
  days: string[]; series: (ArrayLike<number> | null)[]; keys: string[]; label: (k: string) => string; colour: (k: string) => string
  first: number; last: number; cur: number; smooth: boolean; onPick: (i: number) => void
}) {
  const { days, series, keys: types, first, smooth, cur } = props
  // the series' own last day (port calls come a little later than transits)
  const end = useMemo(() => { let e = Math.min(props.last, series.length - 1); while (e > first && !series[e]) e--; return e }, [series, props.last, first])
  // per type: the day's value (7-day average or raw), NaN where none
  const vals = useMemo(() => types.map((_, k) => {
    const raw = Float64Array.from(series, (c) => (c ? c[k] : NaN))
    return smooth ? Float64Array.from(raw, (_, i) => avg7(raw, i)) : raw
  }), [series, types, smooth])
  const geom = useRef({ l: 0, r: 0 })
  const ref = useCanvas((g, w, h) => {
    const p = pal()
    const L = 46, R = 10, T = 8, B = 20
    geom.current = { l: L, r: w - R }
    const n = end - first + 1
    if (n < 2 || !types.length) { g.fillStyle = p.textMute; g.font = font.mono(11); g.fillText('—', L, T + 14); return }
    const x = (i: number) => L + ((i - first) / (n - 1)) * (w - L - R)
    // stacked tops, carrying the previous day over a missing one
    const stacks: Float64Array[] = []
    let acc = new Float64Array(n)
    for (let k = 0; k < types.length; k++) {
      const top = new Float64Array(n)
      let prev = 0
      for (let i = 0; i < n; i++) { const v = vals[k][first + i]; if (!Number.isNaN(v)) prev = v; top[i] = acc[i] + prev }
      stacks.push(top); acc = top
    }
    let ymax = 0
    for (let i = 0; i < n; i++) ymax = Math.max(ymax, acc[i])
    ymax = niceMax(ymax * 1.05)
    const y = (v: number) => T + (1 - v / ymax) * (h - T - B)
    // grid and the value axis
    g.font = font.mono(10); g.textBaseline = 'middle'; g.textAlign = 'right'
    for (let k = 0; k <= 4; k++) {
      const v = (ymax * k) / 4, yy = Math.round(y(v)) + 0.5
      g.strokeStyle = p.grid; g.lineWidth = 1; g.beginPath(); g.moveTo(L, yy); g.lineTo(w - R, yy); g.stroke()
      g.fillStyle = p.textMute; g.fillText(num(v, 0), L - 6, yy)
    }
    // the areas, bottom type first
    for (let k = types.length - 1; k >= 0; k--) {
      const top = stacks[k], base = k ? stacks[k - 1] : null
      g.beginPath()
      for (let i = 0; i < n; i++) i ? g.lineTo(x(first + i), y(top[i])) : g.moveTo(x(first), y(top[0]))
      for (let i = n - 1; i >= 0; i--) g.lineTo(x(first + i), y(base ? base[i] : 0))
      g.closePath()
      const c = props.colour(types[k])
      g.fillStyle = alpha(c, 150); g.fill()
      g.beginPath()
      for (let i = 0; i < n; i++) i ? g.lineTo(x(first + i), y(top[i])) : g.moveTo(x(first), y(top[0]))
      g.strokeStyle = c; g.lineWidth = 1; g.stroke()
    }
    // the date axis: months (or days on a short period)
    g.textAlign = 'center'; g.textBaseline = 'alphabetic'; g.fillStyle = p.textMute
    const short = n <= 100
    let lastX = -Infinity
    for (let i = first; i <= end; i++) {
      const d = days[i]
      const mark = short ? (i - first) % Math.max(1, Math.round(n / 6)) === 0 : d.endsWith('-01') && (n <= 800 || ['01', '07'].includes(d.slice(5, 7)))
      if (!mark) continue
      const xx = x(i)
      if (xx - lastX < 56 || xx > w - R - 20) continue
      lastX = xx
      g.strokeStyle = p.grid; g.beginPath(); g.moveTo(Math.round(xx) + 0.5, h - B); g.lineTo(Math.round(xx) + 0.5, h - B + 4); g.stroke()
      g.fillText(short ? shortDay(d) : monthYear(d), xx, h - 5)
    }
    // the day shown
    if (cur >= first && cur <= end) {
      const xx = Math.round(x(cur)) + 0.5
      g.strokeStyle = p.accent; g.lineWidth = 1; g.beginPath(); g.moveTo(xx, T); g.lineTo(xx, h - B); g.stroke()
    }
  }, [days, vals, types, first, end, cur])

  useEffect(() => {
    const c = ref.current
    if (!c) return
    let down = false
    const pickAt = (e: PointerEvent) => {
      const r = c.getBoundingClientRect(), { l, r: rr } = geom.current
      const k = Math.max(0, Math.min(1, (e.clientX - r.left - l) / Math.max(1, rr - l)))
      props_.current.onPick(Math.round(props_.current.first + k * (props_.current.end - props_.current.first)))
    }
    const pd = (e: PointerEvent) => { down = true; c.setPointerCapture(e.pointerId); pickAt(e) }
    const pm = (e: PointerEvent) => { if (down) pickAt(e) }
    const pu = () => { down = false }
    c.addEventListener('pointerdown', pd); c.addEventListener('pointermove', pm); c.addEventListener('pointerup', pu); c.addEventListener('pointercancel', pu)
    return () => { c.removeEventListener('pointerdown', pd); c.removeEventListener('pointermove', pm); c.removeEventListener('pointerup', pu); c.removeEventListener('pointercancel', pu) }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])
  const props_ = useRef({ first, end, onPick: props.onPick })
  props_.current = { first, end, onPick: props.onPick }

  // past the series' own last day (port calls are published later than transits), its last day is shown
  const ci = Math.min(cur, end)
  const at = ci >= first ? series[ci] : null
  return (
    <div className="geo-hist-chart">
      <div className="geo-hist-legend">
        {types.map((k, i) => (
          <span key={k}><i style={{ background: props.colour(k) }} />{props.label(k)} <b>{at ? num(smooth ? vals[i][ci] : at[i], 0) : '—'}</b></span>
        ))}
        {ci < cur && at ? <span className="geo-hist-asof">{shortDay(days[ci])}</span> : null}
        <span className="geo-hist-total">{t('geo', 'Total')} <b>{at ? num(smooth ? vals.reduce((s, v) => s + (Number.isNaN(v[ci]) ? 0 : v[ci]), 0) : Array.from(at).reduce((s, v) => s + v, 0), 0) : '—'}</b></span>
      </div>
      <div className="geo-hist-canvas"><canvas ref={ref} /></div>
    </div>
  )
}

function niceMax(v: number): number {
  if (!(v > 0)) return 1
  const e = Math.pow(10, Math.floor(Math.log10(v)))
  for (const m of [1, 1.2, 1.5, 2, 2.5, 3, 4, 5, 6, 8, 10]) if (m * e >= v) return m * e
  return 10 * e
}
