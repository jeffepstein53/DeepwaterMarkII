// Shared formats and texts of Data › Technical data (the Qt app's pages/data/TechnicalDataPage.cpp helpers).
import { fill, lang, t } from '../../../core/i18n'
import { pal } from '../../../core/theme'
import type { ArchiveRow, Row } from '../../../api/technicaldata'

export const tr = (s: string, ...a: unknown[]) => t('data', s, ...a)
/** a Qt plural text ("%n day(s)") as the Qt app shows it: English "(s)" from the count ("7 timeframes", "1 timeframe"),
 *  French the .ts numerus form, singular for 0 and 1 (i18n/fr.json keeps only the plural form: the singulars of the
 *  data pages' texts are below, from translations/data_fr.ts) */
export const trn = (s: string, n: number, ...a: unknown[]) => {
  const one = lang() === 'fr' && Math.abs(n) < 2 ? FR_SINGULAR[s] : undefined
  return plural(one != null ? fill(one, a) : t('data', s, ...a), n)
}
export const plural = (s: string, n: number) => s.split('(s)').join(n === 1 ? '' : 's').split('%n').join(String(n))
const FR_SINGULAR: Record<string, string> = {
  '%n revision(s)': '%n révision',
  '%n shown': '%n affichée',
  "%n indicator column(s). From the database's own size: about 95 bytes a bar and 10 a value.": "%n colonne d'indicateur. D'après la taille de la base elle-même : environ 95 octets par bougie et 10 par valeur.",
  '%n timeframe(s)': '%n unité de temps',
  '%n indicator column(s)': "%n colonne d'indicateur",
  'footprint %n day(s)': 'footprint %n jour',
}
/** QLocale(English).toString(v, 'f', dec): the binary value rounded (toFixed), grouped by thousands */
export function num(v: number | null | undefined, dec: number): string {
  if (v == null || !Number.isFinite(v)) return '—'
  const s = Math.abs(v).toFixed(dec)
  const [i, f] = s.split('.')
  const g = i.replace(/\B(?=(\d{3})+(?!\d))/g, ',')
  return (v < 0 && Number(s) !== 0 ? '-' : '') + g + (f != null ? '.' + f : '')
}
export const int = (v: number) => num(v, 0)
export const signedN = (v: number, dec: number) => (v > 0 ? '+' : v < 0 ? '−' : '') + num(Math.abs(v), dec)
const p2 = (n: number) => String(n).padStart(2, '0')
export function ymd(t: number): string { const d = new Date(t * 1000); return `${d.getUTCFullYear()}-${p2(d.getUTCMonth() + 1)}-${p2(d.getUTCDate())}` }
export function hm(t: number): string { const d = new Date(t * 1000); return `${p2(d.getUTCHours())}:${p2(d.getUTCMinutes())}` }
export function hms(ms: number): string { const d = new Date(ms); return `${p2(d.getUTCHours())}:${p2(d.getUTCMinutes())}:${p2(d.getUTCSeconds())}` }
/** a crypto day starts at midnight UTC: its date; a forex day at 17:00 New York the evening before: the time too */
export function when(t: number, tf: number): string {
  if (t <= 0) return '—'
  return tf >= 86400 && t % 86400 === 0 ? ymd(t) : `${ymd(t)} ${hm(t)}`
}
export const dayText = (d: string | null | undefined) => d || '—'
export const mb = (b: number) => (b >= 1e9 ? `${num(b / 1e9, 2)} GB` : `${num(b / 1e6, 1)} MB`)

/** what a row's state column says, and its colour */
export function stateOf(row: Row, collecting: boolean): [string, string] {
  const c = pal(), s = row.state
  if (row.cancelled) return [tr('cancelled'), c.textMute]
  if (row.paused) return [s.count && s.historyDone ? tr('paused (complete up to here)') : tr('paused'), c.warn]
  if (row.error && row.market.startsWith('DUKASCOPY:')) return [tr('Dukascopy refused (%1): asked again in 10 min', row.error), c.warn]
  if (row.error) return [tr('error: %1', row.error), c.down]
  if (row.running) return [s.historyDone ? tr('updating') : tr('downloading history'), c.accent]
  if (row.queued) return [tr('waiting'), c.textDim]
  if (s.historyDone) {
    if (!collecting) return [tr('complete'), c.textDim]
    return [row.market.startsWith('DUKASCOPY:') ? tr('complete, kept up to date daily') : tr('complete, kept up to date'), c.up]
  }
  if (s.count === 0) return [collecting ? tr('not started') : tr('nothing yet'), c.textDim]
  return [tr('history incomplete'), c.textDim]
}
/** an archive row's state in words and its colour */
export function footprintState(p: ArchiveRow, collecting: boolean): [string, string] {
  const c = pal()
  if (p.paused) return [tr('paused'), c.warn]
  if (p.running) return [tr('reading %1', dayText(p.current)), c.accent]
  if (p.error) return [tr('error: %1 (asked again later)', p.error), c.down]
  const done = p.stored + p.missing
  if (p.wanted > 0 && done >= p.wanted) return [collecting ? tr('complete, a new day each morning') : tr('complete'), collecting ? c.up : c.textDim]
  if (p.wanted > 0 && done + p.unpublished >= p.wanted) return [tr('up to date to %1', dayText(p.last)), collecting ? c.up : c.textDim]
  if (p.queued) return [tr('waiting'), c.textDim]
  if (!collecting) return [p.stored ? tr('history incomplete') : tr('nothing yet'), c.textDim]
  return [tr('history incomplete'), c.textDim]
}
export function elide(g: CanvasRenderingContext2D, s: string, w: number): string {
  if (g.measureText(s).width <= w) return s
  let lo = 0, hi = s.length
  while (lo < hi) { const mid = (lo + hi + 1) >> 1; if (g.measureText(s.slice(0, mid) + '…').width <= w) lo = mid; else hi = mid - 1 }
  return s.slice(0, lo) + '…'
}
