// Economy › Activity (crates/dw-economy/src/activity.rs): industrial activity seen from space, the nitrogen dioxide (NO2)
// over 22 industrial regions from ESA's Sentinel-5P, through the Copernicus Data Space (the user's own OAuth client).
import { call } from '../core/ipc'

export type No2Status = 'ok' | 'nokey' | 'disabled' | 'error'
/** cn China, in India, em other emerging, dm advanced economies */
export type RegionGroup = 'cn' | 'in' | 'em' | 'dm'
export interface No2Region {
  id: string; name: string; group: RegionGroup; country: string
  /** [west, south, east, north], degrees */
  bbox: [number, number, number, number]
  /** The last day with a reading. */
  last: string
  /** The mean of the last 28 days' readings (µmol/m²) and how many days had one; the same 28 days a year earlier, and
   * their mean over every earlier year since 2019. */
  now: number | null; days: number; yearAgo: number | null; normal: number | null
  /** now / yearAgo − 1, now / normal − 1 */
  yoy: number | null; vsNormal: number | null
  /** One per day of No2.days: the 28-day mean ending that day, and the same 364 days earlier (null: too few readings). */
  mean28: (number | null)[]; mean28YearAgo: (number | null)[]
}
export interface No2 { status: No2Status; error: string; days: string[]; regions: No2Region[] }
/** The NO2 of the regions from `from` ("YYYY-MM-DD"; "" = three years back). */
export const no2 = (from: string) => call<No2>('activity.no2', { from })
