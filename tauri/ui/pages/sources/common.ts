// Texts shared by the Sources pages (the Qt app's sources::shown and the pages' status names).
import { t } from '../../core/i18n'
import { TABS } from '../../shell/nav'
import { pal } from '../../core/theme'
import type { Access, SourceRow, Status } from '../../api/sources'

/** A declared text in the interface language (context "sourcecat"); a "; "-joined text of two services, part by part. */
export function shown(s: string): string {
  if (!s) return s
  const whole = t('sourcecat', s)
  if (whole !== s) return whole
  return s.split('; ').map((p) => t('sourcecat', p)).join('; ')
}
export function shownSource(s: SourceRow): SourceRow { return { ...s, publisher: shown(s.publisher), data: shown(s.data), terms: shown(s.terms) } }

export function statusText(s: Status): string {
  return s === 'active' ? t('sources', 'ACTIVE') : s === 'failing' ? t('sources', 'FAILING') : s === 'disabled' ? t('sources', 'DISABLED') : t('sources', 'NOT CONTACTED')
}
export function statusColor(s: Status): string {
  const c = pal()
  return s === 'active' ? c.up : s === 'failing' ? c.down : s === 'disabled' ? c.textMute : c.textDim
}
export function accessText(a: Access): string {
  return a === 'key' ? t('sources', 'API KEY') : a === 'account' ? t('sources', 'ACCOUNT') : a === 'bundled' ? t('sources', 'BUNDLED') : a === 'forbidden' ? t('sources', 'LINK ONLY') : t('sources', 'FREE')
}
export function ago(iso: string | null): string {
  if (!iso) return '—'
  const s = Math.floor((Date.now() - new Date(iso).getTime()) / 1000)
  if (s < 60) return t('sources', '%1 s ago', Math.max(0, s))
  if (s < 3600) return t('sources', '%1 min ago', Math.floor(s / 60))
  if (s < 86400) return t('sources', '%1 h ago', Math.floor(s / 3600))
  return t('sources', '%1 d ago', Math.floor(s / 86400))
}
/** "Global › Overview  ·  News › Squawk" */
export function pageNames(ids: string[]): string {
  const out: string[] = []
  for (const id of ids) for (const m of TABS) for (const s of m.subs) if (`${m.id}/${s.id}` === id) out.push(t('nav', m.label) + ' › ' + t('nav', s.label))
  return out.join('  ·  ')
}
export function paceText(ms: number): string {
  if (ms <= 0) return t('sources', 'no limit')
  if (ms < 1000) return `${ms} ms`
  if (ms < 60000) return `${+(ms / 1000).toPrecision(3)} s`
  return `${+(ms / 60000).toPrecision(3)} min`
}
/** Lower case without accents (the search). */
export const fold = (s: string) => s.normalize('NFD').replace(/[̀-ͯ]/g, '').toLowerCase()
