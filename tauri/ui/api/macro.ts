// dw-economy › macro: the 82-economy registry and the macro store (BIS, OECD, World Bank, ECB, Eurostat, BoC, SNB,
// e-Stat with the user's key, and the statistics offices' own series; the release calendar's figure until a series has
// its new period). No forecasts, no estimates. Loading is progressive:
//   on('macro', ({ deep }) => …)          a data set arrived (refetch what you show)
//   on('macro.watchlist', (codes) => …)   the ☆ WATCH list changed
// Any read starts the loading (macroEnsure is the explicit call, as the Qt pages' showEvent).
import { call } from '../core/ipc'

export type Ind = 'PolicyRate' | 'GdpQoq' | 'GdpYoy' | 'Inflation' | 'Unemployment' | 'BusinessConf' | 'ConsumerConf' | 'Yield10y' | 'Rate3m'
  | 'GdpUsd' | 'GdpPerCapita' | 'Population' | 'RealGrowth' | 'InflationAnnual' | 'UnemploymentAnnual' | 'CurrentAccount' | 'GovDebt'
  | 'FxReserves' | 'CoreInflation' | 'RetailSalesYoy'
export type Group = 'G20' | 'America' | 'Europe' | 'Africa' | 'Asia' | 'Oceania' | 'Watch'
export type Freq = 'D' | 'M' | 'Q' | 'A'

export interface Economy {
  iso2: string; iso3: string; /** English key */ name: string; longName: string; region: 'America' | 'Europe' | 'Africa' | 'Asia' | 'Oceania'
  g20: boolean; /** FED ECB BOE BOJ SNB BOC RBA RBNZ or "" */ bank: string; bankName: string; bis: string; oecd: string; currency: string
  lat: number; lon: number
  // interface language
  displayName: string; displayLongName: string; displayBankName: string; regionName: string
  /** bank code, "BIS" or "WB" */ badge: string; hasPolicyRate: boolean; euroMember: boolean; /** "/flags/us.svg" or "/macro/flags/fj.svg" */ flag: string
}
export interface MacroPoint { date: string; value: number | null }
export interface MacroSeries { ind: Ind; iso2: string; pts: MacroPoint[]; freq: Freq; source: string; dataset: string }
export interface Latest { value: number | null; prior: number | null; period: string | null; freq: Freq; source: string }
export interface IndicatorInfo {
  ind: Ind; name: string; shortName: string; unit: '%' | 'USD' | ''; decimals: number
  /** +1 rising is good (cyan), -1 bad (red), 0 neutral */ goodWhenUp: number; /** level series: change in % */ level: boolean; source: string; note: string
}
export interface PolicyRate { rate: number | null; asOf: string | null; badge: string; sourceName: string; fetched: string | null }
export interface CurrencyMacro {
  currency: string; iso2: string; policy: PolicyRate; gdpQoq: Latest; inflation: Latest; unemployment: Latest; businessConfidence: Latest
  consumerConfidence: Latest; yield10y: Latest; /** always empty: no free source, show "—" + pmiNote */ pmiComposite: Latest
  coreInflation: Latest; retailSales: Latest; pmiNote: string
}
export interface Coverage { economies: number; monthly: number; liveFeeds: number }
export interface MacroStatus { loading: boolean; datasetsLoaded: number; lastError: string; coverage: Coverage }
export interface IndicatorSheet { info: IndicatorInfo; series: MacroSeries; latest: Latest; /** "3.7%", "$30.77T", "—" */ valueText: string; /** "Sep 2026", "Q3 2026" */ periodText: string }
export interface EconomySheet { economy: Economy; policy: PolicyRate; indicators: IndicatorSheet[]; loading: boolean; nationalLoading: boolean }
export interface SnapshotRow { iso2: string; latest: Latest; valueText: string; periodText: string }
export interface CurvePoint { label: string; years: number; yield: number }
export interface Curve { iso2: string; asOf: string | null; pts: CurvePoint[]; source: string; /** OECD fallback (two monthly points) */ monthly: boolean; pending: boolean }

/** All 82 economies (registry order), or one group (G20 in the reference order, regions, Watch = the user's list). */
export const economies = (group?: Group) => call<Economy[]>('macro.economies', { group })
export const groups = () => call<{ group: Group; label: string; count: number }[]>('macro.groups')
export const economy = (iso2: string) => call<Economy | null>('macro.economy', { iso2 })
export const watchlist = () => call<string[]>('macro.watchlist')
/** Adds / removes a country from ☆ WATCH (settings macro.watchlist); returns the list. */
export const toggleWatch = (iso2: string) => call<string[]>('macro.toggleWatch', { iso2 })

export const macroEnsure = (deep = false) => call<MacroStatus>('macro.ensure', { deep })
export const macroStatus = (deep = false) => call<MacroStatus>('macro.status', { deep })
/** As shown (national series, calendar figure, central-bank rate appended); raw: as published; deep: whole history (Data tab). */
export const macroSeries = (iso2: string, ind: Ind, opts: { raw?: boolean; deep?: boolean } = {}) => call<MacroSeries>('macro.series', { iso2, ind, ...opts })
export const macroLatest = (iso2: string, ind: Ind) => call<Latest>('macro.latest', { iso2, ind })
/** The other compilations of the same figure (BIS, OECD, ECB…) for the eight currencies' economies. */
export const otherReadings = (iso2: string, ind: Ind) => call<MacroSeries[]>('macro.otherReadings', { iso2, ind })
/** Central-bank feed, else BIS daily, else BIS monthly. */
export const policyRate = (iso2: string) => call<PolicyRate>('macro.policyRate', { iso2 })
/** USD EUR GBP JPY CHF CAD AUD NZD (+ others with data): the Fundamental Heatmap / Markets Watch snapshot. */
export const forCurrency = (ccy: string) => call<CurrencyMacro>('macro.forCurrency', { ccy })
/** Every indicator of one economy (Asset File). */
export const economySheet = (iso2: string) => call<EconomySheet | null>('macro.sheet', { iso2 })
/** One indicator's latest value for every economy (globe tints, registry columns). */
export const macroSnapshot = (ind: Ind) => call<SnapshotRow[]>('macro.snapshot', { ind })
export const indicatorInfo = (ind: Ind) => call<IndicatorInfo>('macro.info', { ind })
export const indicatorInfos = () => call<IndicatorInfo[]>('macro.infos')
export const formatMacroValue = (ind: Ind, value: number | null) => call<string>('macro.formatValue', { ind, value })
/** Latest sovereign curve: us, ez, jp, ca, gb official; others the OECD's 3M and 10Y monthly points. */
export const yieldCurve = (iso2: string) => call<Curve>('macro.yieldCurve', { iso2 })
