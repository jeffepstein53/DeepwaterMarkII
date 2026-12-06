// Widgets of the "global" tab (ui/widgets/registry: placed on custom tabs). Sizes in grid cells (24 columns, 24 px rows).
import { registerWidget } from '../../widgets/registry'

const overview = () => import('./overview/widgets')

registerWidget({ id: 'global/tape', category: 'global', title: 'Market tape',
  description: 'Scrolling quotes of the majors, gold, oil and the US indices, with the four FX session clocks.',
  size: { w: 24, h: 2 }, min: { w: 8, h: 2 }, load: () => overview().then((m) => ({ default: m.TapeWidget })) })
registerWidget({ id: 'global/squawk', category: 'global', title: 'Squawk',
  description: 'The real-time wire: headlines, data releases and price moves, in English or French.',
  size: { w: 7, h: 26 }, min: { w: 5, h: 14 }, load: () => overview().then((m) => ({ default: m.SquawkWidget })) })
registerWidget({ id: 'global/risk', category: 'global', title: 'Risk Sentiment',
  description: 'The risk appetite gauge 0–100 and its year of history.',
  size: { w: 10, h: 11 }, min: { w: 7, h: 8 }, load: () => overview().then((m) => ({ default: m.RiskWidget })) })
registerWidget({ id: 'global/strength', category: 'global', title: 'Currency Strength',
  description: 'The eight majors’ strength from their 28 pairs, from 5 minutes to weekly.',
  size: { w: 10, h: 15 }, min: { w: 7, h: 9 }, load: () => overview().then((m) => ({ default: m.StrengthWidget })) })
registerWidget({ id: 'global/banks', category: 'global', title: 'Central Banks',
  description: 'The eight central banks: policy rate, next meeting and the odds of a cut, a hold or a hike.',
  size: { w: 10, h: 11 }, min: { w: 9, h: 8 }, load: () => overview().then((m) => ({ default: m.BanksWidget })) })
registerWidget({ id: 'global/map', category: 'global', title: 'Global Map',
  description: 'The rotating globe with the FX sessions open now.',
  size: { w: 7, h: 15 }, min: { w: 4, h: 8 }, load: () => overview().then((m) => ({ default: m.GlobeWidget })) })
registerWidget({ id: 'global/registry', category: 'global', title: 'Asset Registry',
  description: 'The economies by region, with their central bank and your macro watchlist.',
  size: { w: 7, h: 15 }, min: { w: 4, h: 10 }, load: () => overview().then((m) => ({ default: m.RegistryWidget })) })

const hours = () => import('./market-hours/MarketHoursPage')
registerWidget({ id: 'global/session-recap', category: 'global', title: 'Session recap',
  description: 'The post-mortem of each Tokyo, London and New York session: its read, timeline, moves, releases and headlines.',
  size: { w: 20, h: 30 }, min: { w: 10, h: 16 }, load: () => import('./session-recap/RecapPage') })
registerWidget({ id: 'global/session-clock', category: 'global', title: 'Session clock',
  description: 'The 24-hour dial with the four FX sessions on your own clock.',
  size: { w: 7, h: 20 }, min: { w: 4, h: 12 }, load: () => hours().then((m) => ({ default: m.SessionClockWidget })) })
registerWidget({ id: 'global/session-timeline', category: 'global', title: 'Sessions timeline',
  description: 'Today’s sessions and their overlaps on a 24-hour timeline.',
  size: { w: 16, h: 20 }, min: { w: 8, h: 10 }, load: () => hours().then((m) => ({ default: m.SessionTimelineWidget })) })
registerWidget({ id: 'global/session-cards', category: 'global', title: 'Session cards',
  description: 'One card per FX session, open or closed, with its countdown.',
  size: { w: 24, h: 8 }, min: { w: 5, h: 6 }, load: () => hours().then((m) => ({ default: m.SessionCardsWidget })) })
