// The indicator definitions (lib/indicators.js INDICATORS / BY_ID), from dw-charts: the 92 built-ins in the JS order, then
// the custom JS and Pine files. Reloaded when a custom file changes ('charts.customChanged').
import * as api from '../../api/charts'
import type { IndicatorDef } from '../../api/charts'

export let INDICATORS: IndicatorDef[] = []
export let BY_ID: Record<string, IndicatorDef> = {}
const subs = new Set<() => void>()

export async function loadDefs(): Promise<IndicatorDef[]> {
  const list = await api.indicators()
  INDICATORS = list
  BY_ID = Object.fromEntries(list.map((d) => [d.id, d]))
  subs.forEach((f) => f())
  return list
}
export function onDefs(f: () => void) { subs.add(f); return () => { subs.delete(f) } }
/** custom:<file without .js / .pine> */
export const customIdOf = (file: string) => `custom:${file.replace(/\.(js|pine)$/, '')}`
