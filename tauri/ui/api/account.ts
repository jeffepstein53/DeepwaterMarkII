// dw-account: the trading journal, importers, live bridge, contract specs (crates/dw-account/src/lib.rs).
import { call } from '../core/ipc'

export type Side = 'long' | 'short'
export interface Trade {
  id: string; symbol: string; display: string; tag: string; decimals: number; side: Side
  /** UTC ms */
  open: number | null; close: number | null
  entry: number | null; exit: number | null; lots: number | null; sl: number | null; tp: number | null
  pnl: number; commission: number; swap: number; net: number; r: number | null; held: number | null
  strategy: string; comment: string; source: string; ticket: string; session: string
}
export interface Bucket { label: string; pnl: number; count: number }
export interface Day { date: string; pnl: number; cum: number }
export interface Axis { name: string; score: number | null; detail: string }
export interface Stats {
  n: number; wins: number; losses: number; breakeven: number; net: number; grossProfit: number; grossLoss: number
  winRate: number | null; profitFactor: number | null; profitFactorInf: boolean; avgWin: number | null; avgLoss: number | null
  winLossRatio: number | null; maxDd: number; maxDdPct: number | null; currentDd: number; recoveryFactor: number | null
  consistency: number | null; profitableMonths: number; months: number; cumulative: number[]; drawdown: number[]; days: Day[]
  byMonth: Bucket[]; byQuarter: Bucket[]; byWeekday: Bucket[]; bySymbol: Bucket[]; axes: Axis[]; score: number | null
}
export interface AccountRow {
  id: string; name: string; currency: string; balance: number; balanceByUser: boolean; platform: string; broker: string; login: string
  demo: boolean; lastImport: number | null; bridgeFile: string; trades: number; current: boolean
}
export interface View {
  hasAccount: boolean; account: AccountRow | null; accounts: AccountRow[]; total: number; trades: Trade[]; stats: Stats
  instruments: string[]; strategies: string[]; years: number[]; journalError: string; readOnly: boolean
}
export interface ViewArgs { year: number; instrument: string; side: number; strategy: string }
export interface AccountIn { id?: string; name: string; currency: string; balance: number; platform: string }
export interface TradeIn {
  id?: string; symbol: string; side: Side; open: number; close: number; entry: number; exit: number; lots: number
  sl: number | null; tp: number | null; pnl: number; commission: number; swap: number; strategy: string; comment: string
}
export interface Preview {
  token: number; ok: boolean; error: string; format: string; count: number; first: number | null; last: number | null
  deposits: number | null; currency: string; login: string; broker: string; platform: string; name: string; skipped: number
  warnings: string[]; offsetMin: number; offsetFromUser: boolean
}
export interface Committed { accountId: string; added: number; already: number; fixed: number }
export interface BridgeStatus { folder: string; status: string; lastSync: number | null; candidates: string[] }
export interface Spec {
  app: string; display: string; tag: string; contract: number; unit: string; priceUnit: number; pip: number; decimals: number; quoteCcy: string
}
export interface PickerItem { symbol: string; display: string; tag: string }

export const view = (a: ViewArgs) => call<View>('account.view', a)
export const list = () => call<AccountRow[]>('account.list')
export const setCurrent = (id: string) => call('account.setCurrent', { id })
export const addAccount = (a: AccountIn) => call<string>('account.add', a)
export const updateAccount = (a: AccountIn) => call('account.update', a)
export const removeAccount = (id: string) => call('account.remove', { id })
export const addDemo = () => call<string>('account.addDemo')
export const saveTrade = (t: TradeIn) => call('account.trade.save', t)
export const removeTrade = (id: string) => call('account.trade.remove', { id })
export const strategies = () => call<string[]>('account.strategies')
export const journalError = () => call<string>('account.journalError')
export const importParse = (path: string, offsetMin: number) => call<Preview>('account.import.parse', { path, offsetMin })
/** The same from a file's bytes (base64) and display name: a mobile picker's URI, read by the interface. */
export const importParseData = (data: string, name: string, offsetMin: number) => call<Preview>('account.import.parseData', { data, name, offsetMin })
export const importReoffset = (token: number, offsetMin: number) => call<Preview>('account.import.reoffset', { token, offsetMin })
export const importCommit = (token: number, accountId: string, account?: AccountIn) => call<Committed>('account.import.commit', { token, accountId, account })
export const bridgeStatus = () => call<BridgeStatus>('account.bridge.status')
export const bridgeSetFolder = (folder: string) => call<BridgeStatus>('account.bridge.setFolder', { folder })
export const bridgeExport = (folder: string) => call<{ dir: string; files: string[] }>('account.bridge.export', { folder })
export const specs = (symbols: string[]) => call<Record<string, Spec>>('account.specs', { symbols })
export const pickerItems = () => call<PickerItem[]>('account.pickerItems')
