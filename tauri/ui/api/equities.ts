// dw-equities: the data of the Equities, Quant, Investors and US economy widgets (crates/dw-equities).
//   equities.ownership / analysts / profile {symbol}   one US stock (api.nasdaq.com)
//   equities.corporate                                  earnings (upcoming, reported with surprise), splits, IPOs
//   equities.movers                                     most active, gainers, losers (api.nasdaq.com)
//   equities.index {index}                              members of sp500 / ndx / djia with their GICS sector
//   equities.fundamentals {symbol}                      reported figures by year and quarter (SEC EDGAR XBRL)
//   funds.overview / funds.portfolio {id}               13F portfolios (SEC EDGAR, the user's contact in Sources)
//   congress.overview                                   House members' stock trades (Clerk of the House)
//   fred.catalog / fred.series {ids, start}             US economic series (FRED, the user's key in Sources)
//   cryptosentiment.get                                 crypto Fear & Greed, total market value, dominance
// Symbols may be "US:AAPL" or "AAPL". Errors reject with the source's own text.
import { call } from '../core/ipc'

type N = number | null

// ------------------------------------------------------------------------------------------------ one stock
export interface Holder { name: string; date: string; shares: N; change: N; changePct: N; value: N }
export interface PositionRow { label: string; holders: N; shares: N }
export interface InsiderTrade { insider: string; relation: string; date: string; kind: string; own: string; shares: N; price: N; held: N }
export interface Count { label: string; m3: N; m12: N }
export interface Ownership {
  symbol: string; institutionalPct: N; sharesOutstandingM: N; institutionalValueM: N; holdersCount: N
  positions: PositionRow[]; holders: Holder[]; insiderCounts: Count[]; insiderShares: Count[]; insiderTrades: InsiderTrade[]; error: string
}
export interface ConsensusMonth { date: string; buy: N; hold: N; sell: N; consensus: string; price: N }
export interface Surprise { quarter: string; reported: string; eps: N; forecast: N; surprisePct: N }
export interface Analysts {
  symbol: string; meanRating: string; summary: string; firms: string[]; targetLow: N; targetMean: N; targetHigh: N
  buy: N; hold: N; sell: N; history: ConsensusMonth[]; surprises: Surprise[]; error: string
}
export interface Profile {
  symbol: string; name: string; description: string; sector: string; industry: string; region: string; website: string
  exchange: string; marketCap: N; target1y: N; prevClose: N; high52w: N; low52w: N; dividend: N; yieldPct: N; exDividend: string; payDate: string
}
export const ownership = (symbol: string) => call<Ownership>('equities.ownership', { symbol })
export const analysts = (symbol: string) => call<Analysts>('equities.analysts', { symbol })
export const profile = (symbol: string) => call<Profile>('equities.profile', { symbol })

// ------------------------------------------------------------------------------------------------ market
export interface EarningsRow {
  date: string; symbol: string; name: string; /** "before open" | "after close" | "" */ time: string; marketCap: N; quarter: string
  forecast: N; estimates: N; eps: N; surprisePct: N; lastYearEps: N
}
export interface Split { symbol: string; name: string; ratio: string; date: string }
export interface Ipo { symbol: string; name: string; exchange: string; price: string; shares: N; value: N; date: string; status: 'priced' | 'upcoming' | 'filed' | 'withdrawn' | string }
export interface Corporate { upcoming: EarningsRow[]; reported: EarningsRow[]; splits: Split[]; ipos: Ipo[]; errors: string[] }
export interface Mover { symbol: string; name: string; price: N; change: N; changePct: N; volume: N }
export interface Movers { asOf: string; active: Mover[]; activeDollars: Mover[]; gainers: Mover[]; losers: Mover[] }
export interface Member { symbol: string; name: string; sector: string; industry: string; cik: string }
export interface Index { index: string; members: Member[] }
export type IndexId = 'sp500' | 'ndx' | 'djia'
export const corporate = () => call<Corporate>('equities.corporate', {})
export const movers = () => call<Movers>('equities.movers', {})
export const indexMembers = (index: IndexId) => call<Index>('equities.index', { index })

// ------------------------------------------------------------------------------------------------ fundamentals
export type MetricKey = 'revenue' | 'grossProfit' | 'operatingIncome' | 'netIncome' | 'eps' | 'epsDiluted' | 'dna' | 'rnd'
  | 'operatingCashFlow' | 'capex' | 'dividendsPerShare' | 'shares' | 'assets' | 'liabilities' | 'equity' | 'cash' | 'debt'
export interface FundTable { periods: { label: string; end: string }[]; metrics: Record<MetricKey, N[]> }
export interface Fundamentals { symbol: string; cik: string; name: string; annual: FundTable; quarterly: FundTable }
export const fundamentals = (symbol: string) => call<Fundamentals>('equities.fundamentals', { symbol })

// ------------------------------------------------------------------------------------------------ 13F
export type Status = 'ok' | 'nokey' | 'disabled'
export interface ManagerRow { id: string; person: string; firm: string; kind: 'investor' | 'institution'; quarter: string; filed: string; value: number; positions: number; top10Pct: number; error: string }
export interface FundMove { manager: string; person: string; ticker: string; issuer: string; activity: string; changePct: N; weight: number; value: number; quarter: string }
export interface Tally { ticker: string; issuer: string; n: number; person: string }
export interface FundsOverview {
  status: Status; managers: ManagerRow[]; moves: FundMove[]; mostBought: Tally[]; mostSold: Tally[]; mostOwned: Tally[]
  biggest: Tally[]; biggestWeight: Tally[]; done: number; total: number; running: boolean; error: string
}
export interface FundHolding {
  cusip: string; ticker: string; issuer: string; class: string; putCall: string; shares: number; value: number; weight: number
  prevShares: number; changePct: N; /** new, add, reduce, hold, sold ("" when there is no earlier quarter) */ activity: string
}
export interface Portfolio {
  id: string; person: string; firm: string; quarter: string; previousQuarter: string; filed: string; value: number
  holdings: FundHolding[]; history: [string, number][]; error: string
}
export const fundsOverview = () => call<FundsOverview>('funds.overview', {})
export const fundsPortfolio = (id: string) => call<Portfolio>('funds.portfolio', { id })

// ------------------------------------------------------------------------------------------------ Congress
export interface CongressTrade {
  member: string; state: string; filed: string; url: string; owner: string; asset: string; ticker: string; assetType: string
  /** P, S, S (partial), E */ kind: string; date: string; notified: string; low: number; high: number
}
export interface CongressOverview {
  status: 'ok' | 'disabled'; trades: CongressTrade[]; /** [member, state, filed, url] */ paper: [string, string, string, string][]
  reports: number; done: number; total: number; running: boolean; error: string
}
export const congressOverview = () => call<CongressOverview>('congress.overview', {})

// ------------------------------------------------------------------------------------------------ FRED
export interface FredSeries { id: string; section: string; title: string; unit: 'pct' | 'idx' | 'usd'; scale: number; show: 'level' | 'yoy' | 'diff'; note: string }
export interface FredCatalog { sections: string[]; series: FredSeries[]; status: Status }
export interface FredObs { id: string; points: [string, number][]; error: string }
export const fredCatalog = () => call<FredCatalog>('fred.catalog', {})
export const fredSeries = (ids: string[], start = '') => call<FredObs[]>('fred.series', { ids, start })

// ------------------------------------------------------------------------------------------------ crypto
export interface CryptoSentiment {
  /** [unix s, 0–100] oldest first */ fng: [number, number][]; fngClass: string
  global: { totalCap: N; totalVolume: N; change24hPct: N; btcDominance: N; ethDominance: N }
  /** [date, total cap, btc dominance] recorded by Deepwater */ snapshots: [string, number, number][]
  /** [unix ms, cap] */ btcCap: [number, number][]; coins: { symbol: string; name: string; cap: N }[]; errors: string[]
}
export const cryptoSentiment = () => call<CryptoSentiment>('cryptosentiment.get', {})
