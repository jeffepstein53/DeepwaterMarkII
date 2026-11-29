// dw-news › news feed, automated read, translation hooks.
//   on('feed', () => …)   stories or source errors changed (refetch with feedStories)
// Pages showing the feed call feedSetActive(owner, visible): polled every 30 s for the feeds due while active.
// Translation: on-device EN→FR (Apple Translation through the dw-translate helper, macOS). Where it cannot run the state
// says why (NoHelper / Unsupported / MissingPack) and translateTexts hands the originals back.
//   on('translate', (s: TranslateState) => …)   the translator's state changed or translations arrived
import { call } from '../core/ipc'

/** Topic bits: 1 central bank, 2 inflation, 4 employment, 8 GDP, 16 PMI, 32 retail sales, 64 earnings. */
export const TOPICS = { CentralBank: 1, Inflation: 2, Employment: 4, Gdp: 8, Pmi: 16, RetailSales: 32, Earnings: 64 } as const
export interface Story {
  id: string; title: string; summary: string; /** sanitised body (p, h2–h4, lists, b/i, links) */ contentHtml: string; image: string
  sourceId: string; source: string; author: string; time: string | null; link: string
  topics: number; /** 0 none, 1 important, 2 high */ impact: number; score: number; market: number; lifestyle: boolean
}
export interface FeedSource { id: string; name: string; site: string; urls: string[]; pollSec: number }
export interface FeedSnapshot {
  stories: Story[]; lastRefresh: string | null; /** source id → first failing feed's error */ errors: Record<string, string>
  sources: FeedSource[]; /** settings key news.feed.sourcesOff (default financialjuice, nasdaq, investing) */ sourcesOff: string[]
  busy: boolean; /** [bit, translated name] */ topicNames: [number, string][]
}
export interface AutoRead {
  points: string[]; banks: string[]; countries: string[]; symbols: string[]; figures: string[]
  /** -1 dovish/weak … +1 hawkish/strong */ tone: number; toneWords: string; words: number; readMinutes: number
}
export interface TranslateState {
  state: 'Starting' | 'Ready' | 'MissingPack' | 'Unsupported' | 'NoHelper' | 'Failed'
  /** one line for tooltips / captions (interface language) */ text: string
  /** Ready or Starting: French may show */ usable: boolean
  /** a translator runs on this system */ available: boolean
  /** texts queued or being translated */ pending: number
}

export const feedStories = (limit?: number) => call<FeedSnapshot>('feed.stories', { limit })
export const feedStory = (id: string) => call<Story | null>('feed.story', { id })
export const feedSetActive = (owner: string, active: boolean) => call<void>('feed.setActive', { owner, active })
/** Downloads every enabled feed now and returns the stories once all came back. */
export const feedRefresh = () => call<FeedSnapshot>('feed.refresh')
/** A story image (cached 7 days) as a data URL, null on failure. */
export const feedImage = (url: string) => call<string | null>('feed.image', { url })
/** Topics and impact of any headline with the feed's rules. */
export const classifyHeadline = (title: string, text = '') => call<Story>('feed.classify', { title, text })
/** "AUTOMATED READ": rule-based reading of a news text (no language model). */
export const autoRead = (title: string, text: string) => call<AutoRead>('news.autoRead', { title, text })

export const translateState = () => call<TranslateState>('translate.state')
/** Cached translations ("" when none). */
export const translateCached = (texts: string[]) => call<string[]>('translate.cached', { texts })
/** Translations into lang ("fr"), once the translator answered them all; the original where there is none. */
export const translateTexts = (texts: string[], lang = 'fr') => call<string[]>('translate.texts', { texts, lang })
