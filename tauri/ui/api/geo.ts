// Geo tab (crates/dw-geo): the history of sea traffic (Geo › History: IMF PortWatch, Global Fishing Watch) and the crop
// health of Geo › Geo (NOAA STAR Vegetation Health). No live ship positions. The commodity sites, lanes and chokepoints
// of Geo › Geo are files in public/geo.
import { call } from '../core/ipc'

/** PortWatch's vessel types, in the order of every Counts array. */
export type VesselType = 'container' | 'dry_bulk' | 'general_cargo' | 'roro' | 'tanker'
export type Counts = [number, number, number, number, number]
export interface ChokeSeries { id: string; name: string; lat: number; lon: number; transits: (Counts | null)[] }
export interface History {
  types: VesselType[]
  /** Every day from the first asked to the last PortWatch published ("YYYY-MM-DD"). */
  days: string[]
  chokepoints: ChokeSeries[]
  /** The world's port calls, one entry per day. */
  calls: (Counts | null)[]
  fetchedMs: number
  /** A refresh that failed (the stored days are shown). */
  error: string
}
/** Daily chokepoint transits and world port calls since `from` ("YYYY-MM-DD"; "" = since 2019). */
export const history = (from: string) => call<History>('geo.history', { from })

export type HeatStatus = 'ok' | 'nokey' | 'disabled' | 'later' | 'error'
export interface Heat {
  status: HeatStatus; error: string; month: string; range: string; zoom: number
  /** Web Mercator PNG tiles (base64) of zoom `zoom`; a tile with no ship is left out. */
  tiles: { x: number; y: number; png: string }[]
  ramp: unknown
}
/** Global Fishing Watch's presence of cargo ships and tankers over one month ("YYYY-MM"). */
export const heatmap = (month: string) => call<Heat>('geo.heatmap', { month })

/** NOAA STAR's weekly vegetation health of one region's crop land (Geo › Geo's crop health). */
export interface WeekPoint { year: number; week: number; vhi: number; normal: number | null }
export interface CropHealth {
  /** "<ISO3>-<province>-<crop mask>", a site's `vhp`. */
  key: string
  /** NOAA's name of the province. */
  name: string
  /** The last week measured, its first and last day. */
  year: number; week: number; from: string; to: string
  /** Vegetation condition, temperature condition, vegetation health (0 to 100; VHI < 40: stress, > 60: good). */
  vci: number; tci: number; vhi: number
  /** VHI four weeks earlier, and in the same week a year earlier. */
  vhi4: number | null; lastYear: number | null
  /** The mean VHI of this week over the earlier years (`years` of them), and the share of those years it beats. */
  normal: number | null; years: number; rank: number | null
  /** The last two years, week by week. */
  series: WeekPoint[]
}
export interface Crops { regions: CropHealth[]; error: string }
/** The crop health of these regions (sites' `vhp` keys). */
export const crops = (regions: string[]) => call<Crops>('geo.crops', { regions })

/** The seas of Russia's tanker ports, in the order of every Exports.tonnes entry. */
export type Sea = 'baltic' | 'black' | 'arctic' | 'pacific' | 'caspian' | 'other'
export interface ExportPort { id: string; name: string; lat: number; lon: number; sea: Sea; last28: number; yearBefore: number }
export interface Exports {
  seas: Sea[]
  /** Every day from the first asked to the last PortWatch published ("YYYY-MM-DD"). */
  days: string[]
  /** Tonnes loaded on tankers at Russia's ports a day, by sea (crude, products, gas and chemicals together). */
  tonnes: number[][]
  /** Tanker calls a day, all ports. */
  calls: number[]
  /** Ports that loaded in the last 28 days or the same 28 days a year earlier (tonnes), the largest first. */
  ports: ExportPort[]
  fetchedMs: number
  /** A refresh that failed (the stored days are shown). */
  error: string
}
/** Russia's daily tanker exports since `from` ("YYYY-MM-DD"; "" = since 2019), from IMF PortWatch. */
export const exports = (from: string) => call<Exports>('geo.exports', { from })
