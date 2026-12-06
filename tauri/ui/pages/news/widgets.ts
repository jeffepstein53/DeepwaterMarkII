// Widgets of the "news" tab (ui/widgets/registry: placed on custom tabs). Sizes in grid cells (24 columns, 24 px rows).
// The calendar, the market wire and the bank research are whole pages (one panel each: their parts work together); the
// Squawk page gives three: the wire, Terminal TV and the compact calendar.
import { registerWidget } from '../../widgets/registry'

const squawk = () => import('./squawk/SquawkPage')

registerWidget({ id: 'news/calendar', category: 'news', title: 'Economic calendar',
  description: 'The week’s releases with filters, each one’s history and the economists’ range.',
  size: { w: 14, h: 28 }, min: { w: 8, h: 14 }, load: () => import('./calendar/CalendarPage') })
registerWidget({ id: 'news/feed', category: 'news', title: 'Market wire',
  description: 'The news feed: sources, lead story, topics and the latest headlines; a story opens the reader.',
  size: { w: 16, h: 30 }, min: { w: 8, h: 16 }, load: () => import('./feed/FeedPage') })
registerWidget({ id: 'news/wire', category: 'news', title: 'Squawk wire',
  description: 'The full wire: price moves, headlines, data releases and movers, in English or French.',
  size: { w: 12, h: 30 }, min: { w: 6, h: 12 }, load: () => squawk().then((m) => ({ default: m.WireWidget })) })
registerWidget({ id: 'news/tv', category: 'news', title: 'Terminal TV',
  description: 'The business channels’ live streams.',
  size: { w: 10, h: 14 }, min: { w: 6, h: 8 }, load: () => squawk().then((m) => ({ default: m.TvWidget })) })
registerWidget({ id: 'news/countdown', category: 'news', title: 'Release countdown',
  description: 'The compact calendar: this week’s releases by day, with a countdown to the next ones.',
  size: { w: 10, h: 16 }, min: { w: 6, h: 10 }, load: () => squawk().then((m) => ({ default: m.CalendarWidget })) })
registerWidget({ id: 'news/bank-research', category: 'news', title: 'Bank research',
  description: 'The banks’ research notes with the PDF reader, the globe of their head offices and the systemic banks.',
  size: { w: 20, h: 30 }, min: { w: 12, h: 18 }, load: () => import('./bank-research/BankResearchPage') })
