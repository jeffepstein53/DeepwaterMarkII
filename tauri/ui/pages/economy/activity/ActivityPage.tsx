// Economy › Activity: industrial activity seen from space, the nitrogen dioxide (NO2) over 22 industrial regions from
// ESA's Sentinel-5P (TROPOMI), daily since 2019, through the Copernicus Data Space (the user's own free OAuth client,
// entered in Sources). Left, REGIONS: China, India, other emerging and advanced economies, each region's last 28 days
// against the same days a year earlier and against its mean of the earlier years; a group's header gives the mean of its
// regions' changes. Right, the chosen region (or group): its 28-day mean against a year earlier, and the year-on-year
// change. No key: how to get one. Phones (width < 760): one column.
// Settings: economy.activity.region (a region id, or a group "group:cn"), economy.activity.range.
import { useMemo } from 'react'
import './activity.css'
import { t } from '../../../core/i18n'
import { openWebLink } from '../../../core/ipc'
import { usePageActive, useRpc } from '../../../core/page'
import { useSetting } from '../../../core/settings'
import { useCanvas } from '../../../core/canvas'
import { alpha, font, pal } from '../../../core/theme'
import { num } from '../../../core/format'
import { Flag, Panel } from '../../../kit'
import { shellHooks } from '../../../shell/hooks'
import type { No2, No2Region, RegionGroup } from '../../../api/activity'

const GROUPS: { id: RegionGroup; label: string }[] = [
  { id: 'cn', label: 'CHINA' }, { id: 'in', label: 'INDIA' }, { id: 'em', label: 'OTHER EMERGING' }, { id: 'dm', label: 'ADVANCED' },
]
const RANGES: { id: string; label: string; years: number }[] = [
  { id: '1y', label: '1Y', years: 1 }, { id: '3y', label: '3Y', years: 3 }, { id: 'all', label: 'ALL', years: 0 },
]
const DASHBOARD = 'https://shapps.dataspace.copernicus.eu/dashboard/#/account/settings'
const SIGNUP = 'https://dataspace.copernicus.eu'

const fin = (v: number | null | undefined): v is number => v != null && Number.isFinite(v)
const pctText = (v: number | null | undefined) => {
  if (!fin(v)) return '—'
  const r = Math.round(v * 100)
  return (r > 0 ? '+' : r < 0 ? '−' : '') + num(Math.abs(r), 0) + '%'
}
const changeColour = (v: number | null | undefined) => (!fin(v) ? undefined : v <= -0.1 ? 'var(--down)' : v >= 0.1 ? 'var(--up)' : 'var(--text-dim)')
const mean = (l: number[]) => (l.length ? l.reduce((s, v) => s + v, 0) / l.length : null)
const shortDay = (iso: string) => {
  const d = new Date(iso + 'T00:00:00Z')
  return isNaN(+d) ? iso : d.toLocaleDateString(undefined, { day: 'numeric', month: 'short', timeZone: 'UTC' })
}
const fromFor = (years: number) => {
  if (!years) return '2019-01-01'
  const d = new Date(); d.setUTCFullYear(d.getUTCFullYear() - years); d.setUTCDate(d.getUTCDate() - 28)
  return d.toISOString().slice(0, 10)
}

/** A chosen series: a region's 28-day means and its year-earlier ones, or a group's mean year-on-year change. */
interface Chosen { title: string; level: (number | null)[] | null; yearAgo: (number | null)[] | null; yoy: (number | null)[] }

export default function ActivityPage() {
  const active = usePageActive()
  const [rangeId, setRangeId] = useSetting<string>('economy.activity.range', '3y')
  const range = RANGES.find((r) => r.id === rangeId) ?? RANGES[1]
  const [chosenId, setChosenId] = useSetting<string>('economy.activity.region', 'group:cn')
  const from = fromFor(range.years)
  const q = useRpc<No2>(active ? 'activity.no2' : null, { from }, [active, from], 3 * 3600_000)
  const d = q.data

  const groups = useMemo(() => GROUPS.map((g) => {
    const rs = (d?.regions ?? []).filter((r) => r.group === g.id)
    return { ...g, regions: rs, yoy: mean(rs.map((r) => r.yoy).filter(fin)), vsNormal: mean(rs.map((r) => r.vsNormal).filter(fin)) }
  }).filter((g) => g.regions.length), [d])

  const chosen = useMemo<Chosen | null>(() => {
    if (!d?.regions.length) return null
    const yoyOf = (r: No2Region) => r.mean28.map((v, i) => { const b = r.mean28YearAgo[i]; return fin(v) && fin(b) && b > 0 ? v / b - 1 : null })
    if (chosenId.startsWith('group:')) {
      const g = groups.find((x) => `group:${x.id}` === chosenId) ?? groups[0]
      const each = g.regions.map(yoyOf)
      const yoy = d.days.map((_, i) => mean(each.map((s) => s[i]).filter(fin)))
      return { title: t('economy', '%1 · MEAN OF %2 REGIONS', t('economy', g.label), String(g.regions.length)), level: null, yearAgo: null, yoy }
    }
    const r = d.regions.find((x) => x.id === chosenId) ?? d.regions[0]
    return { title: r.name.toUpperCase(), level: r.mean28, yearAgo: r.mean28YearAgo, yoy: yoyOf(r) }
  }, [d, chosenId, groups])

  const toSources = <button className="act-link" onClick={() => shellHooks.navigate('sources/sources')}>{t('economy', 'Open Sources')}</button>

  if (d && d.status === 'nokey') return (
    <div className="act act-setup">
      <Panel title={t('economy', 'INDUSTRIAL ACTIVITY FROM SPACE')}>
        <div className="act-setup-body">
          <p>{t('economy', "This page reads the nitrogen dioxide (NO2) that factories, power plants and trucks give off over 22 industrial regions, measured every day by ESA's Sentinel-5P satellite. It runs weeks ahead of the official industrial figures, most of all for China and the emerging economies.")}</p>
          <p>{t('economy', 'It needs a free account of the Copernicus Data Space Ecosystem, the EU’s open portal for Sentinel data:')}</p>
          <ol>
            <li>{t('economy', 'Create an account on dataspace.copernicus.eu.')} <button className="act-link" onClick={() => openWebLink(SIGNUP)}>dataspace.copernicus.eu ↗</button></li>
            <li>{t('economy', 'In the Sentinel Hub dashboard, open User settings › OAuth clients and create a client (no expiry).')} <button className="act-link" onClick={() => openWebLink(DASHBOARD)}>{t('economy', 'Sentinel Hub dashboard')} ↗</button></li>
            <li>{t('economy', 'In Sources › Copernicus, paste the client ID and its secret as <client id>:<client secret>.')} {toSources}</li>
          </ol>
          <p className="act-foot">{t('economy', 'The free quota (10,000 requests and processing units a month) is far more than this page uses: the first visit reads every day since 2019 (about a minute), later ones the last ten days.')}</p>
        </div>
      </Panel>
    </div>
  )

  return (
    <div className="act">
      <aside className="act-side">
        <Panel title={t('economy', 'REGIONS')} info={t('economy', "NO2 over each region: the mean of the last 28 days' readings (µmol/m², cloudy days left out), against the same 28 days a year earlier (Y/Y) and against the mean of those days in every earlier year since 2019 (VS NORMAL). A group's header: the mean of its regions' changes. Click a row to chart it.")}
          right={<div className="act-pills">{RANGES.map((r) => <button key={r.id} className={r.id === range.id ? 'on' : ''} onClick={() => setRangeId(r.id)}>{t('economy', r.label)}</button>)}</div>}>
          <div className="act-table">
            <div className="act-head dw-micro"><span /><span>{t('economy', 'REGION')}</span><span>NO2</span><span>{t('economy', 'Y/Y')}</span><span>{t('economy', 'VS NORMAL')}</span></div>
            {groups.map((g) => (
              <div key={g.id}>
                <button className={`act-row act-group${chosenId === `group:${g.id}` ? ' sel' : ''}`} onClick={() => setChosenId(`group:${g.id}`)}>
                  <span /><span className="dw-micro">{t('economy', g.label)}</span><span />
                  <span style={{ color: changeColour(g.yoy) }}>{pctText(g.yoy)}</span>
                  <span style={{ color: changeColour(g.vsNormal) }}>{pctText(g.vsNormal)}</span>
                </button>
                {g.regions.map((r) => (
                  <button key={r.id} className={`act-row${chosenId === r.id ? ' sel' : ''}`} onClick={() => setChosenId(r.id)}
                    title={t('economy', '%1 days with a reading in the last 28 · last %2', String(r.days), r.last ? shortDay(r.last) : '—')}>
                    <Flag code={r.country} w={16} h={11} />
                    <span className="act-name">{r.name}</span>
                    <span className="act-num">{fin(r.now) ? num(r.now, 0) : '—'}</span>
                    <span style={{ color: changeColour(r.yoy) }}>{pctText(r.yoy)}</span>
                    <span style={{ color: changeColour(r.vsNormal) }}>{pctText(r.vsNormal)}</span>
                  </button>
                ))}
              </div>
            ))}
          </div>
          {!d && !q.error ? <div className="act-foot">{t('economy', 'Reading Copernicus (the first time, every day since 2019: about a minute)…')}</div> : null}
          {q.error ? <div className="dw-status error">{q.error}</div> : null}
          {d?.status === 'disabled' ? <div className="act-foot">{t('economy', 'Copernicus is switched off in Sources.')} {toSources}</div> : null}
          {d?.error ? <div className={d.status === 'error' ? 'dw-status error' : 'act-foot'}>{d.status === 'error' ? d.error : t('economy', 'Not refreshed: %1', d.error)}{' '}{toSources}</div> : null}
        </Panel>
      </aside>
      <main className="act-main">
        {chosen && d ? (
          <>
            {chosen.level ? (
              <Panel title={t('economy', 'NO2 · %1', chosen.title)} className="act-chart-panel"
                info={t('economy', 'The 28-day mean of the tropospheric NO2 column over the region (µmol/m²), and the same days a year earlier (dashes). Winter is always higher: compare the two lines, not the seasons.')}>
                <Legend items={[[t('economy', '28-day mean'), 'solid'], [t('economy', 'A year earlier'), 'dash']]} />
                <LineChart days={d.days} a={chosen.level} b={chosen.yearAgo} fmt={(v) => num(v, 0)} />
              </Panel>
            ) : null}
            <Panel title={t('economy', 'YEAR ON YEAR · %1', chosen.title)} className="act-chart-panel"
              info={t('economy', "The 28-day mean against the same 28 days a year earlier: above zero more NO2, so more burning of fuel, than a year before. NO2 also falls a little every year as plants are cleaned up, so a slightly negative line is the norm; turns and sharp breaks are what matter.")}>
              <LineChart days={d.days} a={chosen.yoy} b={null} fmt={(v) => pctText(v)} zero />
            </Panel>
            <div className="act-foot act-credit">
              {t('economy', 'Contains modified Copernicus Sentinel data, processed by Sentinel Hub (Copernicus Data Space Ecosystem). Weather and season move NO2 as much as activity: read the changes, over several weeks.')}
            </div>
          </>
        ) : (
          <div className="act-empty">{q.error || d?.error || (d ? t('economy', 'No reading yet.') : t('economy', 'Reading Copernicus…'))}</div>
        )}
      </main>
    </div>
  )
}

function Legend({ items }: { items: [string, 'solid' | 'dash'][] }) {
  return (
    <div className="act-legend">
      {items.map(([l, k]) => <span key={l}><i className={`act-swatch ${k}`} />{l}</span>)}
    </div>
  )
}

/** One or two daily lines (`b` dashed), the value axis on the left; `zero`: a zero line and the area to it filled. */
function LineChart({ days, a, b, fmt, zero }: { days: string[]; a: (number | null)[]; b: (number | null)[] | null; fmt: (v: number) => string; zero?: boolean }) {
  const ref = useCanvas((g, w, h) => {
    const p = pal()
    const L = 52, R = 10, T = 8, B = 20
    const n = days.length
    const vals = [...a, ...(b ?? [])].filter(fin)
    if (n < 2 || !vals.length) { g.fillStyle = p.textMute; g.font = font.mono(11); g.fillText('—', L, T + 14); return }
    let lo = Math.min(...vals), hi = Math.max(...vals)
    if (zero) { lo = Math.min(lo, 0); hi = Math.max(hi, 0) }
    const pad = (hi - lo) * 0.08 || Math.abs(hi) * 0.1 || 1
    lo -= pad; hi += pad
    if (!zero) lo = Math.max(0, lo)
    const x = (i: number) => L + (i / (n - 1)) * (w - L - R)
    const y = (v: number) => T + (1 - (v - lo) / (hi - lo)) * (h - T - B)
    g.font = font.mono(10); g.textBaseline = 'middle'; g.textAlign = 'right'
    for (let k = 0; k <= 4; k++) {
      const v = lo + ((hi - lo) * k) / 4, yy = Math.round(y(v)) + 0.5
      g.strokeStyle = p.grid; g.lineWidth = 1; g.beginPath(); g.moveTo(L, yy); g.lineTo(w - R, yy); g.stroke()
      g.fillStyle = p.textMute; g.fillText(fmt(v), L - 6, yy)
    }
    // months or years on the date axis
    g.textAlign = 'center'; g.textBaseline = 'alphabetic'
    let lastX = -Infinity
    const long = n > 500
    for (let i = 0; i < n; i++) {
      const d = days[i]
      if (!(long ? d.endsWith('-01-01') : d.endsWith('-01'))) continue
      const xx = x(i)
      if (xx - lastX < 48 || xx > w - R - 16) continue
      lastX = xx
      g.strokeStyle = p.grid; g.beginPath(); g.moveTo(Math.round(xx) + 0.5, T); g.lineTo(Math.round(xx) + 0.5, h - B + 4); g.stroke()
      g.fillStyle = p.textMute
      g.fillText(long ? d.slice(0, 4) : new Date(d + 'T00:00:00Z').toLocaleDateString(undefined, { month: 'short', year: '2-digit', timeZone: 'UTC' }), xx, h - 5)
    }
    const line = (s: (number | null)[], c: string, dash: boolean, width: number) => {
      g.beginPath(); let pen = false
      for (let i = 0; i < n; i++) { const v = s[i]; if (!fin(v)) { pen = false; continue } pen ? g.lineTo(x(i), y(v)) : g.moveTo(x(i), y(v)); pen = true }
      g.setLineDash(dash ? [4, 4] : []); g.strokeStyle = c; g.lineWidth = width; g.stroke(); g.setLineDash([])
    }
    if (zero) {
      const y0 = Math.round(y(0)) + 0.5
      // the area between the line and zero: green above, red below
      for (const [sign, c] of [[1, p.up], [-1, p.down]] as const) {
        g.save(); g.beginPath()
        if (sign > 0) g.rect(L, T, w - L - R, y0 - T); else g.rect(L, y0, w - L - R, h - B - y0)
        g.clip(); g.beginPath()
        let open = false, start = 0
        for (let i = 0; i <= n; i++) {
          const v = i < n ? a[i] : null
          if (fin(v)) { if (!open) { g.moveTo(x(i), y0); start = i; open = true } g.lineTo(x(i), y(v)) }
          else if (open) { g.lineTo(x(i - 1), y0); g.lineTo(x(start), y0); open = false }
        }
        g.fillStyle = alpha(c, 70); g.fill(); g.restore()
      }
      g.strokeStyle = p.textDim; g.lineWidth = 1; g.beginPath(); g.moveTo(L, y0); g.lineTo(w - R, y0); g.stroke()
    }
    if (b) line(b, p.textDim, true, 1.2)
    line(a, p.accent, false, 1.6)
    // the last value
    for (let i = n - 1; i >= 0; i--) {
      const v = a[i]
      if (!fin(v)) continue
      g.fillStyle = p.accent; g.beginPath(); g.arc(x(i), y(v), 2.8, 0, Math.PI * 2); g.fill()
      g.font = font.mono(11, 600); g.textAlign = 'right'; g.textBaseline = 'bottom'; g.fillText(fmt(v), Math.min(w - R, x(i)), y(v) - 5)
      break
    }
  }, [days, a, b, zero])
  return <div className="act-canvas"><canvas ref={ref} /></div>
}
