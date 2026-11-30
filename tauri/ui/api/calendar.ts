// dw-news › calendar: the economic calendar (ForexFactory weekly export + actuals from Myfxbook, wire headlines and the
// statistics offices), recorded week by week (paths::data("news/calendar")/week-YYYY-MM-DD.json, the Qt app's files).
// Weeks run Sunday→Saturday in New York time. Events:
//   on('calendar', ({ week }) => …)              a week was loaded or changed ("YYYY-MM-DD", its Sunday)
//   on('calendar.actual', (e: CalEvent) => …)    an actual arrived
//   on('calendar.polled', () => …)               an actuals poll came back
import { call } from '../core/ipc'

/** A figure as the source wrote it ("3.1%", "30.3K"); v in the unit of text (3.1, 30.3), suffix "%", "K", "M", "B", "T" or "". */
export interface CalValue { text: string; v: number | null; suffix: string; decimals: number }
export type Impact = 'Holiday' | 'Low' | 'Medium' | 'High'
export interface CalDetail { name: string; actual: string; forecast: string; previous: string; revised: string; source: string; at: string | null }
export interface CalEvent {
  /** "<ccy>|<title>|<utc time>" */ key: string; /** "<ccy>|<title>" */ seriesKey: string; time: string; allDay: boolean
  currency: string; title: string; /** title without "y/y" … */ name: string; /** ANNUAL / MONTHLY / QUARTERLY / 3-MONTH / "" */ period: string; periodRaw: string
  impact: Impact; actual: CalValue; forecast: CalValue; previous: CalValue; low: CalValue; high: CalValue
  banks: { bank: string; value: CalValue; source: string; url: string; published: string | null }[]
  forecastSource: string; actualSource: string; actualDetail: string; actualAt: string | null; actualPub: string | null
  /** 0–2 calendar figures the actual's source repeats, 9 official series, -1 old */ quality: number
  other: string; also: string[]; revised: CalValue; revisedSource: string; details: CalDetail[]
  // computed, texts in the interface language
  surprise: number | null; /** "+10.9K" */ surpriseText: string; /** +1 above previous (revised), -1 below */ direction: number
  released: boolean; isSpeech: boolean; hasRange: boolean; impactName: string; /** "Canada" */ country: string
  /** Deepwater's description (one or two paragraphs) */ describe: string[]
  actualSourceText: string; actualDetailText: string; revisedText: string; otherText: string; alsoText: string; sourceOf: string; detailsText: string
  /** an official series is mapped (calendarHistory reads it) */ hasOfficial: boolean
}
export interface CalWeek {
  /** the Sunday */ week: string; currentWeek: string; events: CalEvent[]; /** why a week is empty, translated */ note: string; hasData: boolean
  lastRefresh: string | null; lastActuals: string | null; attribution: string
}
export interface CalHistory {
  title: string; country: string; unit: string; /** "OECD · …" or "recorded calendar releases", translated */ source: string
  dates: string[]; values: number[]; recorded: boolean; quarterly: boolean; error: string
}

/** Loads a week (downloads this week / next week from ForexFactory) and returns it. week: any day (YYYY-MM-DD); offset: weeks from this one. */
export const calendarWeek = (week?: string, offset?: number) => call<CalWeek>('calendar.week', { week, offset })
/** The week as recorded, nothing downloaded. */
export const calendarCached = (week?: string) => call<CalWeek>('calendar.cached', { week })
/** Every known event with from <= time < to (recorded weeks only). */
export const calendarEvents = (from: string, to: string) => call<CalEvent[]>('calendar.events', { from, to })
export const calendarEvent = (key: string) => call<CalEvent | null>('calendar.event', { key })
/** Release history of the event's indicator: the official series, else Deepwater's recorded actuals. */
export const calendarHistory = (key: string) => call<CalHistory>('calendar.history', { key })
/** [time, value] of every recorded release of a series key, oldest first. */
export const calendarRecordedReleases = (seriesKey: string) => call<[string, CalValue][]>('calendar.recordedReleases', { key: seriesKey })
/** Medium / high impact results out more than lateSec ago (default 1800) and in the last day, still without a figure. */
export const calendarMissing = (lateSec?: number) => call<CalEvent[]>('calendar.missing', { lateSec })
export const calendarRecordedWeeks = () => call<string[]>('calendar.recordedWeeks')
export const calendarRefresh = () => call<void>('calendar.refresh')
/** One poll of the actuals feed (a copy younger than ~5 min is served without a request); returns when it was downloaded. */
export const calendarRefreshActuals = () => call<string | null>('calendar.refreshActuals')
