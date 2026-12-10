// Presets (Options › Presets): named copies of the tabs shown and hidden, the pages' filters and the watchlist, saved
// in the setting `ui.presets` ([{name, saved, values}]) and put back in one go. Loading a preset writes every key below
// it has (a key it had at its default is removed, so it is at its default again; a key it never had is left alone, and
// the custom tabs it drops go to the trash) and then rebuilds the header and the pages (onPresetLoaded: App), since
// some pages read their filters once, as they are built.
//
// A new filter kept in the settings belongs in FILTERS, so that presets carry it.
import { get, set, setMany } from '../core/settings'
import { CUSTOM_KEY, TRASH_KEY, TRASH_MAX, customTabs, deletedTabs, readTabs } from './customtabs'

/** The header's tabs and sub-tabs hidden (shell/hidden), and the custom tabs with their widgets (shell/customtabs). */
const TABS = ['ui.hidden', 'ui.customTabs']
/** The markets followed (pages/market/kit/watchlist). */
const WATCHLIST = ['market.watchlist']
/** The pages' filters. */
const FILTERS = [
  // News
  'news.calendar.countriesOff', 'news.calendar.impacts', 'news.calendar.impact',
  'news.feed.sourcesOff', 'news.feed.lang',
  'news.squawk.filter', 'news.squawk.calCountries', 'news.squawk.calImpact',
  // Economy, Geo
  'economy.macro.registryGroup', 'economy.activity.region', 'economy.activity.range',
  'geo.geo.commodities', 'geo.geo.folded', 'geo.geo.lanes', 'geo.geo.chokepoints', 'geo.geo.cropRings',
  'geo.history.range', 'geo.history.smooth', 'geo.history.points', 'geo.history.heat',
  // Positioning
  'positioning.cot.category', 'positioning.cot.class', 'positioning.cot.range',
  'positioning.retail.category', 'positioning.retail.custom', 'positioning.retail.customOnly', 'positioning.retail.sort',
  // Market
  'market.markets-watch.category', 'market.markets-watch.period', 'market.markets-watch.order',
  'market.technical.category', 'market.technical.trend',
  'market.seasonality.years', 'market.seasonality.outliers',
  // Data
  'macrodata.shown', 'macrodata.years',
]
export const PRESET_KEYS = [...TABS, ...WATCHLIST, ...FILTERS]

export interface Preset { name: string; saved: string; values: Record<string, unknown> }
const KEY = 'ui.presets'

/** The presets saved, in the order they were made. */
export function presets(): Preset[] {
  const v = get<Preset[]>(KEY, [])
  return Array.isArray(v) ? v.filter((p) => p && typeof p.name === 'string' && p.values && typeof p.values === 'object') : []
}
const keep = (l: Preset[]) => set(KEY, l.length ? l : null)

/** Saves the current tabs, filters and watchlist as `name` (a preset of that name is replaced). Returns whether one was. */
export function savePreset(name: string): boolean {
  const values: Record<string, unknown> = {}
  for (const k of PRESET_KEYS) values[k] = get<unknown>(k, null)
  const l = presets()
  const i = l.findIndex((p) => p.name.toLowerCase() === name.toLowerCase())
  const p: Preset = { name, saved: new Date().toISOString(), values }
  if (i >= 0) l[i] = p; else l.push(p)
  keep(l)
  return i >= 0
}

let loaded: (() => void) | null = null
/** What App does once a preset is in (rebuild the header and the pages). */
export function onPresetLoaded(f: () => void) { loaded = f; return () => { if (loaded === f) loaded = null } }

/** Puts a preset's tabs, filters and watchlist back. */
export function loadPreset(name: string): boolean {
  const p = presets().find((x) => x.name === name)
  if (!p) return false
  const values: Record<string, unknown> = {}
  // a key the preset does not have (saved by a version before it existed: custom tabs before v3) is left as it is
  for (const k of PRESET_KEYS) if (k in p.values) values[k] = p.values[k] ?? null
  // the custom tabs the preset does not have go to the trash (the + list's backup), not away for good
  if (CUSTOM_KEY in values) {
    const kept = new Set(readTabs(values[CUSTOM_KEY]).map((t) => t.id))
    const gone = customTabs().filter((t) => !kept.has(t.id))
    if (gone.length) {
      const now = Date.now()
      const ids = new Set(gone.map((t) => t.id))
      values[TRASH_KEY] = [...gone.map((tab) => ({ tab, deleted: now })), ...deletedTabs().filter((d) => !ids.has(d.tab.id))].slice(0, TRASH_MAX)
    }
  }
  setMany(values)
  loaded?.()
  return true
}

export function deletePreset(name: string) { keep(presets().filter((p) => p.name !== name)) }
