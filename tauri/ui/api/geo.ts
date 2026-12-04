// Geo tab (crates/dw-geo): live AIS ships. The commodity sites, lanes and chokepoints are files in public/geo.
import { call } from '../core/ipc'

export type ShipKind = 'cargo' | 'tanker'
export type Feed = 'idle' | 'nokey' | 'disabled' | 'connecting' | 'open' | 'error'
export interface Ship {
  mmsi: number; name: string; kind: ShipKind; lat: number; lon: number; sog: number | null; cog: number | null
  length: number | null; destination: string; ageS: number
}
export interface Ships {
  feed: Feed; error: string; hasKey: boolean; tracked: number; classified: number; cargo: number; tankers: number
  messages: number; ships: Ship[]
}
/** The ships to draw; each call keeps the AIS stream open for another minute (it opens on the first call). */
export const ships = (kinds: ShipKind[], minLength: number) => call<Ships>('geo.ships', { kinds, minLength })
