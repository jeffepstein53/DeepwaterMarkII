// dw-economy › central banks: the 8 banks of the FX majors (Fed ECB BoE BoJ SNB RBA RBNZ BoC, reference order) with
// their policy rate, meeting calendar, market-implied odds and path, committees and decisions.
//   on('centralbanks', () => …)   anything changed (refetch banksList)
// Pages showing odds call banksSetActive(owner, visible): Fed and ECB odds are then asked every 5 min.
// Odds are computed by Deepwater from futures (Fed ZQ, ECB €STR, BoC CORRA, BoE OIS curve, BoJ TONA, SNB SARON);
// RBA / RBNZ from published tables (investingLive weekly, Trading Economics opt-in, FinancialJuice tables the Qt app
// recorded). When a bank has no valid feed, priced is false and pricingNote says why.
import { call } from '../core/ipc'

/** Probabilities 0–1 vs the current rate (cut = cut25 + cut50, hike = hike25 + hike50); null when not priced. */
export interface Odds { cut50: number | null; cut25: number | null; hold: number | null; hike25: number | null; hike50: number | null; cut: number | null; hike: number | null; valid: boolean }
export interface MeetingDate { decision: string; first: string; /** false: from a secondary source */ verified: boolean }
export interface PathPoint { meeting: MeetingDate; /** implied policy rate after it */ rate: number | null; /** implied change at it, bp */ bp: number | null; /** cumulative vs today */ odds: Odds }
export interface OddsSample { t: string; meetings: Odds[]; /** implied rate after each meeting at t (the solver's overnight space) */ levels: (number | null)[] }
export interface Decision { date: string | null; text: string; textEn: string; vote: string; unanimous: boolean; dissent: string; url: string; inferred: boolean }
export interface OtherOdds { source: string; bp: number | null; at: string; meeting: string | null; fresh: boolean; used: boolean; level: number | null }
export interface Bank {
  id: 'FED' | 'ECB' | 'BOE' | 'BOJ' | 'SNB' | 'RBA' | 'RBNZ' | 'BOC'; code: string; name: string; iso2: string; currency: string
  committee: string; committeeNote: string; headTitle: string; head: string; scheduleUrl: string; officialUrl: string
  /** policy rate (Fed: upper bound) */ rate: number | null; /** "3.75–4.00%" for a range */ rateText: string; rateAsOf: string | null
  /** "as of Nov 12" / "since Jun 11" */ rateNote: string; rateSource: string; rateSourceEn: string; rateFetched: string | null; rateSince: string | null
  meetings: MeetingDate[]; priced: boolean; pricingSource: string; pricingSourceEn: string; pricingNote: string
  pricedAt: string | null; /** market day of once-a-day sources */ pricedDay: string | null; overnight: number | null
  path: PathPoint[]; impliedBp: number | null; impliedBpWeekAgo: number | null; history: OddsSample[]; historySource: string
  /** most recent first */ decisions: Decision[]
  // computed (texts in the interface language)
  shownCode: string; shownName: string; shownCommittee: string; shownCommitteeNote: string
  nextMeeting: MeetingDate | null; daysToNext: number; upcoming: MeetingDate[]; nextOdds: Odds
  /** "Cut" | "Hold" | "Hike" | "" (English keys) */ action: string; /** "HAWKISH" | "DOVISH" | "NEUTRAL" | "" */ bias: string; biasPct: number
  otherOdds: OtherOdds[]; pictureAt: string | null
}

export const banksList = () => call<Bank[]>('centralbanks.list')
/** Starts the loaders or keeps them to their paces, with no answer (the app's background). */
export const banksEnsure = () => call<void>('centralbanks.ensure')
/** By id, code, currency or iso2. */
export const bank = (key: string) => call<Bank | null>('centralbanks.get', { key })
export const banksSetActive = (owner: string, active: boolean) => call<void>('centralbanks.setActive', { owner, active })
/** Fed and ECB odds older than maxAgeSec (default 300) are asked again now. */
export const refreshOdds = (maxAgeSec?: number) => call<void>('centralbanks.refreshOdds', { maxAgeSec })
export const polymarketStatus = () => call<{ reachable: boolean; status: string }>('centralbanks.polymarket')
/** A decision's English text (as Facts stores it) in the interface language. */
export const decisionText = (en: string) => call<string>('centralbanks.decisionText', { en })
