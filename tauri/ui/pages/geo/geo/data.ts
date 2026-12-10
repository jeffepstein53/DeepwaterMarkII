// Geo › Geo data: the commodities (each tied to the instruments whose live quote it shows), and the files of public/geo:
// production sites, shipping lanes, chokepoints (sources in public/geo/SOURCES.txt). The land is Economy › Macro's
// Natural Earth countries (public/macro/countries.json).
import { geoArea } from 'd3-geo'
import { map, isDefault, roles } from '../../../core/theme'

export type Group = 'energy' | 'precious' | 'industrial' | 'agri' | 'softs'
export interface Commodity { key: string; label: string; group: Group; symbols: string[] }

/** Every commodity with a live quote in Market › Markets Watch (dw-market's catalogue). */
export const COMMODITIES: Commodity[] = [
  { key: 'oil', label: 'Crude oil', group: 'energy', symbols: ['BRENT', 'WTI'] },
  { key: 'gas', label: 'Natural gas', group: 'energy', symbols: ['NATGAS'] },
  { key: 'refined', label: 'Refined products', group: 'energy', symbols: ['GASOLINE', 'HEATOIL'] },
  { key: 'gold', label: 'Gold', group: 'precious', symbols: ['XAUUSD'] },
  { key: 'silver', label: 'Silver', group: 'precious', symbols: ['XAGUSD'] },
  { key: 'platinum', label: 'Platinum', group: 'precious', symbols: ['XPTUSD'] },
  { key: 'palladium', label: 'Palladium', group: 'precious', symbols: ['XPDUSD'] },
  { key: 'copper', label: 'Copper', group: 'industrial', symbols: ['COPPER'] },
  { key: 'corn', label: 'Corn', group: 'agri', symbols: ['CORN'] },
  { key: 'wheat', label: 'Wheat', group: 'agri', symbols: ['WHEAT'] },
  { key: 'soybeans', label: 'Soybeans', group: 'agri', symbols: ['SOYBEAN'] },
  { key: 'cattle', label: 'Cattle', group: 'agri', symbols: ['CATTLE'] },
  { key: 'coffee', label: 'Coffee', group: 'softs', symbols: ['COFFEE'] },
  { key: 'sugar', label: 'Sugar', group: 'softs', symbols: ['SUGAR'] },
  { key: 'cocoa', label: 'Cocoa', group: 'softs', symbols: ['COCOA'] },
  { key: 'cotton', label: 'Cotton', group: 'softs', symbols: ['COTTON'] },
]
export const GROUPS: { id: Group; label: string }[] = [
  { id: 'energy', label: 'ENERGY' }, { id: 'precious', label: 'PRECIOUS METALS' }, { id: 'industrial', label: 'INDUSTRIAL METALS' },
  { id: 'agri', label: 'GRAINS & LIVESTOCK' }, { id: 'softs', label: 'SOFTS' },
]
export const commodityByKey = new Map(COMMODITIES.map((c) => [c.key, c]))
export const ALL_SYMBOLS = COMMODITIES.flatMap((c) => c.symbols)

/** The commodity groups' colours: the theme's roles (Deepwater's own in the default theme). */
export function groupColour(g: Group): string {
  if (isDefault()) return { energy: '#e07a4f', precious: '#e8c468', industrial: '#c9a27a', agri: '#a08cc8', softs: '#8dbfa8' }[g]
  return roles()[g]
}
export const laneColour = (kind: 'container' | 'tanker') => (kind === 'container' ? map('#4fb3d9') : map('#e0666b'))

export interface Site {
  id: string; name: string; kind: string; country: string; lat: number; lon: number; commodity: string; note?: string; source?: string
  /** The NOAA Vegetation Health region of a growing region ("USA-16-MAIZ"), for its crop health. */
  vhp?: string
}
export interface Chokepoint {
  id: string; name: string; lat: number; lon: number; oil?: string; traffic?: string; note?: string; source?: string
  /** The page of the traffic figure when it is not `source`. */
  traffic_source?: string
}
export interface Lane { id: string; kind: 'container' | 'tanker'; name: string; via: string[]; points: [number, number][] }
export type Ring = [number, number][]
export interface Country { iso: string; name: string; rings: Ring[] }

const json = <T,>(url: string): Promise<T> => fetch(url).then((r) => { if (!r.ok) throw new Error(`${url}: ${r.status}`); return r.json() as Promise<T> })

let sitesP: Promise<Site[]> | null = null
// a failed load (each of these) is asked again next time, not kept
export const sites = () => (sitesP ??= json<Site[]>('/geo/sites.json').then((l) => l.filter((s) => commodityByKey.has(s.commodity)))
  .catch((e) => { sitesP = null; throw e }))
let chokeP: Promise<Chokepoint[]> | null = null
export const chokepoints = () => (chokeP ??= json<Chokepoint[]>('/geo/chokepoints.json').catch((e) => { chokeP = null; throw e }))
let lanesP: Promise<Lane[]> | null = null
export const lanes = () => (lanesP ??= json<Lane[]>('/geo/routes.json').catch((e) => { lanesP = null; throw e }))

let countriesP: Promise<Country[]> | null = null
/** Natural Earth countries as rings wound the way d3-geo wants them (clockwise on the sphere: area under a hemisphere). */
export function countries(): Promise<Country[]> {
  return (countriesP ??= json<Record<string, { name: string; rings: number[][] }>>('/macro/countries.json').then((o) =>
    Object.entries(o).map(([iso, c]) => ({
      iso, name: c.name,
      rings: c.rings.map((flat) => {
        const r: Ring = []
        for (let i = 0; i + 1 < flat.length; i += 2) r.push([flat[i], flat[i + 1]])
        return geoArea({ type: 'Polygon', coordinates: [r] }) > 2 * Math.PI ? r.reverse() : r
      }),
    }))).catch((e) => { countriesP = null; throw e }))
}
