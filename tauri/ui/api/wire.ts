// dw-news › wire: the real-time wire (Squawk, Overview's Squawk panel, Session Recap) and the trading sessions.
// Items are archived 70 days (paths::data("wire")/YYYY-MM-DD.jsonl, the Qt app's files). Events:
//   on('wire', ({ added }: { added: WireItem[] }) => …)   new items (may be empty: errors / stamps changed)
//   on('wire.movers', () => …)                               the live move snapshot changed
//   on('wire.releases', () => …)                             the calendar's released figures were read again
// Pages showing the wire call wireSetActive(owner, visible): feeds then poll at their fast pace (FinancialJuice 60 s).
import { call } from '../core/ipc'

export type WireKind = 'Headline' | 'Mover' | 'Release'
/** DATA = headlines (the reference's naming). */
export type WireFilter = 'All' | 'Data' | 'Movers' | 'Releases'
export interface WireItem {
  id: string; time: string; /** UTC ms */ t: number; kind: WireKind; /** "DATA" / "MOVERS" / "RELEASES" translated */ kindName: string
  text: string; source: string; url: string
  /** Mover */ symbol: string; changePct: number | null; price: number | null
  /** Release */ currency: string; impact: number; actual: string; forecast: string; previous: string
}
export interface WireMove { symbol: string; name: string; changePct: number; price: number; decimals: number; since: string | null }
export interface WireStatus {
  lastReceived: string | null; lastFetch: string | null; releasesConnected: boolean; calendarRefresh: string | null
  /** "ForexFactory weekly calendar · actuals: …" translated */ attribution: string
  /** "investingLive: HTTP 503" … */ feedErrors: string[]; busy: boolean
  /** All, Data, Movers, Releases */ counts: [number, number, number, number]
}
export interface Session { market: 'Tokyo' | 'London' | 'NewYork'; date: string; start: string; end: string; name: string; code: string; flag: string; key: string }

/** Live items (last 24 h, at least the newest 150), newest first; max < 0 or omitted: all. */
export const wireItems = (filter: WireFilter = 'All', max?: number) => call<WireItem[]>('wire.items', { filter, max })
export const wireCounts = () => call<[number, number, number, number]>('wire.counts')
/** Archived items with from <= time < to (ISO dates), newest first. */
export const wireBetween = (from: string, to: string) => call<WireItem[]>('wire.between', { from, to })
export const wireMovers = () => call<WireMove[]>('wire.movers')
export const wireStatus = () => call<WireStatus>('wire.status')
export const wireSetActive = (owner: string, active: boolean) => call<void>('wire.setActive', { owner, active })
/** Polls every feed whose last request is older than its active pace (for tools that need fresh items). */
export const wireRefresh = () => call<void>('wire.refresh')
/** % threshold of a symbol's class (indices 1, stocks 2, commodities 2, crypto 3, FX majors 0.5), null when not watched. */
export const wireThreshold = (symbol: string) => call<number | null>('wire.threshold', { id: symbol })
/** Tokyo / London / New York sessions whose start lies in [from, to], newest first (DST-aware). */
export const sessionsBetween = (from: string, to: string) => call<Session[]>('wire.sessions', { from, to })
