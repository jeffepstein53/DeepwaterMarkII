// What every Track Record view shows (the Qt app's TrData): the selected account's trades after the year / instrument /
// side / strategy filters, and their statistics.
import type { Stats, Trade } from '../../../api/account'

export interface TrData {
  accountName: string; currency: string; balance: number; hasAccount: boolean; demo: boolean
  /** Trades of the account (before filters). */
  total: number
  /** Filtered, by close time ascending. */
  trades: Trade[]
  stats: Stats
}
export interface Box { x: number; y: number; w: number; h: number }
export const box = (x: number, y: number, w: number, h: number): Box => ({ x: Math.round(x), y: Math.round(y), w: Math.round(w), h: Math.round(h) })
export const datePart = (s: string) => s.split(',')[0]
