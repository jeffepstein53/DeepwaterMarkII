// Widgets of the "positioning" tab (ui/widgets/registry: placed on custom tabs). Sizes in grid cells (24 columns, 24 px
// rows). Each page is one panel.
import { registerWidget } from '../../widgets/registry'

registerWidget({ id: 'positioning/retail', category: 'positioning', title: 'Retail sentiment',
  description: 'The Myfxbook community’s long / short split per instrument.',
  links: { instrument: 'both' }, size: { w: 16, h: 28 }, min: { w: 9, h: 14 }, load: () => import('./retail-sentiment/RetailSentimentPage') })
registerWidget({ id: 'positioning/cot', category: 'positioning', title: 'COT',
  description: 'The CFTC Commitments of Traders of one market: net positions by category, tables and the automated read.',
  links: { instrument: 'both' }, size: { w: 18, h: 32 }, min: { w: 10, h: 18 }, load: () => import('./cot/CotPage') })
registerWidget({ id: 'positioning/bank-positioning', category: 'positioning', title: 'Bank positioning',
  description: 'The banks’ calls by asset class, derived from their published forecasts against spot.',
  size: { w: 18, h: 28 }, min: { w: 10, h: 16 }, load: () => import('./bank-positioning/BankPositioningPage') })
registerWidget({ id: 'positioning/risk-sentiment', category: 'positioning', title: 'Risk sentiment (full)',
  description: 'The composite risk appetite gauge, its history, its seven components and the S&P 500 / VIX charts.',
  size: { w: 18, h: 30 }, min: { w: 10, h: 16 }, load: () => import('./risk-sentiment/RiskSentimentPage') })
