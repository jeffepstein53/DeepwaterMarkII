// Sources tab: the registry (dw-core sources.*) and the status shown for each source (crates/dw-sources).
import { call } from '../core/ipc'

export type Status = 'waiting' | 'active' | 'failing' | 'disabled'
export type Access = 'keyless' | 'key' | 'account' | 'bundled' | 'forbidden'
export interface Health { lastOk: string | null; lastFail: string | null; lastError: string; okCount: number; failCount: number; failStreak: number }
export interface SourceRow {
  id: string; publisher: string; hosts: string[]; access: Access; paceMs: number; data: string; terms: string; pages: string[]
  keyName: string; parallel: number; optIn: boolean; status: Status; health: Health; hasKey: boolean; sharingHosts: string[]
  effectiveStatus: Status; disabled: boolean
}
export type RetailState = 'connected' | 'loggingIn' | 'expired' | 'error' | 'notConnected'
/** Myfxbook's account (the positioning domain's `retail.*` methods; available false when they are not registered). */
export interface Retail { available: boolean; state: RetailState; message: string; email: string }

export const page = () => call<{ sources: SourceRow[]; retail: Retail }>('sources.page')
export const setDisabled = (id: string, disabled: boolean) => call('sources.setDisabled', { id, disabled })
/** Saves (or with an empty value removes) the API key `keys.<name>`; never read back. */
export const setKey = (name: string, value: string) => call('sources.setKey', { name, value })
export const retail = () => call<Retail>('sources.retail')
export const retailLogin = (email: string, password: string) => call<Retail>('sources.retailLogin', { email, password })
export const retailLogout = () => call<Retail>('sources.retailLogout')
