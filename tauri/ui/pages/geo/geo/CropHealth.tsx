// Geo › Geo's crop health: NOAA STAR's weekly satellite vegetation health (VHI, 0 to 100) of the crop land of each
// growing region (a site's `vhp`). The CROP HEALTH panel lists the regions of the commodities shown, the most stressed
// first; a site's DETAIL card shows its week, how it compares with the same week of every year since 1982, and the last
// two years against that normal. NOAA's reading: VHI < 40 stress (drought), < 20 severe, > 60 good health.
import { t } from '../../../core/i18n'
import { openWebLink } from '../../../core/ipc'
import { num } from '../../../core/format'
import { mix, pal } from '../../../core/theme'
import type { CropHealth } from '../../../api/geo'
import { commodityByKey, groupColour, type Site } from './data'

export const VHP_PAGE = 'https://www.star.nesdis.noaa.gov/smcd/emb/vci/VH/vh_browse.php'

/** The colour of a VHI: red under 40 (stress), amber around 50, green over 60. */
export function healthColour(vhi: number): string {
  const p = pal()
  return vhi < 50 ? mix(p.down, p.accent, Math.max(0, (vhi - 20) / 30)) : mix(p.accent, p.up, Math.min(1, (vhi - 50) / 20))
}

/** NOAA's words for a VHI. */
export function healthLabel(vhi: number): string {
  return vhi < 20 ? t('geo', 'Severe stress') : vhi < 40 ? t('geo', 'Stress') : vhi > 60 ? t('geo', 'Good health') : t('geo', 'Normal')
}

const signed = (v: number) => (v > 0 ? '+' : v < 0 ? '−' : '') + num(Math.abs(v), 0)
const dayMonth = (iso: string) => {
  const d = new Date(iso + 'T00:00:00Z')
  return isNaN(+d) ? iso : d.toLocaleDateString(undefined, { day: 'numeric', month: 'short', timeZone: 'UTC' })
}

/** The rows of the CROP HEALTH panel: the regions of the sites given, the lowest VHI first. */
export function CropList({ sites, health, selectedId, onPick }: {
  sites: Site[]; health: Map<string, CropHealth>; selectedId: string; onPick: (s: Site) => void
}) {
  const rows = sites
    .map((s) => ({ s, h: s.vhp ? health.get(s.vhp) : undefined }))
    .filter((r): r is { s: Site; h: CropHealth } => !!r.h && r.h.year > 0)
    .sort((a, b) => a.h.vhi - b.h.vhi)
  if (!rows.length) return null
  return (
    <div className="geo-list">
      <div className="geo-crop-head dw-micro"><span /><span>{t('geo', 'REGION')}</span><span>VHI</span><span>{t('geo', 'Δ NORMAL')}</span></div>
      {rows.map(({ s, h }) => {
        const c = commodityByKey.get(s.commodity)!
        const d = h.normal != null ? h.vhi - h.normal : null
        return (
          <button key={s.id} className={`geo-row geo-crop-row on${selectedId === s.id ? ' sel' : ''}`} onClick={() => onPick(s)}
            title={`${t('geo', c.label)} · ${h.name} · ${healthLabel(h.vhi)}`}>
            <i className="geo-dot" style={{ background: groupColour(c.group), borderColor: groupColour(c.group) }} />
            <span className="geo-name">{s.name}</span>
            <span className="geo-px" style={{ color: healthColour(h.vhi) }}>{num(h.vhi, 0)}</span>
            <span className="geo-ch" style={{ color: d == null ? undefined : d <= -10 ? 'var(--down)' : d >= 10 ? 'var(--up)' : 'var(--text-dim)' }}>{d == null ? '—' : signed(d)}</span>
          </button>
        )
      })}
    </div>
  )
}

/** A site's crop health in its DETAIL card. */
export function CropBlock({ h }: { h: CropHealth }) {
  if (!h.year) return null
  const row = (k: string, v: React.ReactNode) => <div className="geo-crop-kv"><span>{k}</span><span>{v}</span></div>
  return (
    <div className="geo-fact geo-crop">
      <span className="dw-micro">{t('geo', 'CROP HEALTH · SATELLITE')}</span>
      <div className="geo-crop-now">
        <span className="geo-crop-vhi" style={{ color: healthColour(h.vhi) }}>{num(h.vhi, 0)}</span>
        <span>
          <span style={{ color: healthColour(h.vhi) }}>{healthLabel(h.vhi)}</span>
          <span className="geo-foot">{t('geo', 'Week %1, %2 – %3 · %4', String(h.week), dayMonth(h.from), dayMonth(h.to), h.name)}</span>
        </span>
      </div>
      {h.normal != null ? row(t('geo', 'Normal for this week'), <>{num(h.normal, 0)} <span style={{ color: h.vhi - h.normal <= -10 ? 'var(--down)' : h.vhi - h.normal >= 10 ? 'var(--up)' : undefined }}>({signed(h.vhi - h.normal)})</span></>) : null}
      {h.rank != null ? row(t('geo', 'Better than'), t('geo', '%1% of the %2 earlier years', num(h.rank * 100, 0), String(h.years))) : null}
      {h.vhi4 != null ? row(t('geo', 'Four weeks earlier'), num(h.vhi4, 0)) : null}
      {h.lastYear != null ? row(t('geo', 'A year earlier'), num(h.lastYear, 0)) : null}
      {row(t('geo', 'Greenness · heat (VCI · TCI)'), `${num(h.vci, 0)} · ${num(h.tci, 0)}`)}
      <Spark h={h} />
      <div className="geo-foot">{t('geo', "The last two years (line) against the normal of each week (dashes). Under 40: stressed crops (drought, heat); over 60: good health. It matters in the growing season; between harvest and sowing the land is bare.")}</div>
      <button className="geo-link" onClick={() => openWebLink(VHP_PAGE)}>NOAA STAR ↗</button>
    </div>
  )
}

function Spark({ h }: { h: CropHealth }) {
  const W = 300, H = 74, n = h.series.length
  if (n < 2) return null
  const x = (i: number) => (i / (n - 1)) * W
  const y = (v: number) => H - (v / 100) * H
  const line = (f: (i: number) => number | null) => {
    let d = '', pen = false
    for (let i = 0; i < n; i++) {
      const v = f(i)
      if (v == null) { pen = false; continue }
      d += `${pen ? 'L' : 'M'}${x(i).toFixed(1)},${y(v).toFixed(1)}`; pen = true
    }
    return d
  }
  const p = pal()
  // the first week of each year
  const years = h.series.map((s, i) => ({ s, i })).filter(({ s, i }) => i > 0 && s.year !== h.series[i - 1].year)
  return (
    <svg className="geo-crop-spark" viewBox={`0 0 ${W} ${H + 12}`} preserveAspectRatio="none" role="img"
      aria-label={t('geo', 'Vegetation health over the last two years')}>
      <rect x={0} y={y(40)} width={W} height={y(0) - y(40)} fill={p.down} opacity={0.08} />
      <rect x={0} y={y(100)} width={W} height={y(60) - y(100)} fill={p.up} opacity={0.06} />
      {years.map(({ s, i }) => (
        <g key={s.year}>
          <line x1={x(i)} x2={x(i)} y1={0} y2={H} stroke={p.border} strokeWidth={1} />
          <text x={x(i) + 3} y={H + 10} fill={p.textMute} fontSize={9} fontFamily="var(--mono)">{s.year}</text>
        </g>
      ))}
      <path d={line((i) => h.series[i].normal)} fill="none" stroke={p.textDim} strokeWidth={1} strokeDasharray="3 3" />
      <path d={line((i) => h.series[i].vhi)} fill="none" stroke={healthColour(h.vhi)} strokeWidth={1.6} />
      <circle cx={x(n - 1)} cy={y(h.vhi)} r={2.6} fill={healthColour(h.vhi)} />
    </svg>
  )
}
