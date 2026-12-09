// The Equities widgets (./MarketWidgets.tsx, ./StockWidgets.tsx): US stocks, in the panel's EQUITIES section. Added
// after the comparison with the QFI Terminal demo (docs/reference/qfi-comparison.md).
import { registerWidget, registerCategory } from '../registry'

const mk = () => import('./MarketWidgets')
const st = () => import('./StockWidgets')
registerCategory({ id: 'equities', label: 'Equities' })
registerWidget({ id: 'equities/indices', category: 'equities', title: 'US indices',
  description: 'SPY, QQQ, DIA and IWM over a period: their performance, high, low, volatility and correlations.',
  size: { w: 12, h: 18 }, min: { w: 7, h: 12 }, load: () => mk().then((x) => ({ default: x.IndicesWidget })) })
registerWidget({ id: 'equities/sectors', category: 'equities', title: 'Sector performance',
  description: 'The 11 S&P 500 sectors over a period, and each sector’s weight in the S&P 500, NASDAQ-100 and Dow.',
  links: { index: 'both' }, size: { w: 9, h: 16 }, min: { w: 6, h: 11 }, load: () => mk().then((x) => ({ default: x.SectorsWidget })) })
registerWidget({ id: 'equities/movers', category: 'equities', title: 'Market movers',
  description: 'The day’s gainers, losers, most active and largest US stocks, across the market or in one index.',
  links: { stock: 'send' }, size: { w: 9, h: 18 }, min: { w: 6, h: 10 }, load: () => mk().then((x) => ({ default: x.MoversWidget })) })
registerWidget({ id: 'equities/heatmap', category: 'equities', title: 'Stock heatmap',
  description: 'The S&P 500, NASDAQ-100 or Dow by market value and sector, coloured by the day’s change.',
  links: { stock: 'send', index: 'both' }, size: { w: 16, h: 20 }, min: { w: 8, h: 12 }, load: () => mk().then((x) => ({ default: x.HeatmapWidget })) })
registerWidget({ id: 'equities/industries', category: 'equities', title: 'Industry explorer',
  description: 'Every US stock by sector and industry: counts, market value, the day’s change and the members.',
  links: { stock: 'send' }, size: { w: 14, h: 18 }, min: { w: 8, h: 12 }, load: () => mk().then((x) => ({ default: x.IndustriesWidget })) })
registerWidget({ id: 'equities/corporate', category: 'equities', title: 'Corporate calendar',
  description: 'Earnings to come and reported with their surprise, dividends, splits and IPOs.',
  links: { stock: 'send' }, size: { w: 12, h: 18 }, min: { w: 7, h: 10 }, load: () => mk().then((x) => ({ default: x.CorporateWidget })) })
registerWidget({ id: 'equities/exchanges', category: 'equities', title: 'World exchanges',
  description: 'The world’s stock and futures exchanges: open or closed now, their local time and next open or close.',
  size: { w: 11, h: 16 }, min: { w: 6, h: 9 }, load: () => mk().then((x) => ({ default: x.ExchangesWidget })) })
registerWidget({ id: 'equities/profile', category: 'equities', title: 'Company profile',
  description: 'A US company’s card, key statistics and technicals: returns, 52-week range, moving averages, RSI, ATR.',
  links: { stock: 'both' }, size: { w: 10, h: 20 }, min: { w: 6, h: 12 }, load: () => st().then((x) => ({ default: x.ProfileWidget })) })
registerWidget({ id: 'equities/financials', category: 'equities', title: 'Financial statements',
  description: 'Income, balance sheet and cash flow by year or quarter as filed with the SEC, with their charts.',
  links: { stock: 'both' }, size: { w: 14, h: 20 }, min: { w: 8, h: 12 }, load: () => st().then((x) => ({ default: x.FinancialsWidget })) })
registerWidget({ id: 'equities/ownership', category: 'equities', title: 'Ownership & insiders',
  description: 'A stock’s institutional ownership, its largest holders and its insiders’ trades.',
  links: { stock: 'both' }, size: { w: 11, h: 20 }, min: { w: 6, h: 12 }, load: () => st().then((x) => ({ default: x.OwnershipWidget })) })
registerWidget({ id: 'equities/ratings', category: 'equities', title: 'Analyst ratings',
  description: 'Analysts’ consensus on a stock, their ratings by month, price targets and earnings surprises.',
  links: { stock: 'both' }, size: { w: 10, h: 22 }, min: { w: 6, h: 12 }, load: () => st().then((x) => ({ default: x.RatingsWidget })) })
registerWidget({ id: 'equities/compare', category: 'equities', title: 'Fundamentals compared',
  description: 'Several companies’ reported figures over the years on one chart, and their ratios today.',
  links: { stock: 'send' }, size: { w: 13, h: 18 }, min: { w: 7, h: 12 }, load: () => st().then((x) => ({ default: x.CompareWidget })) })
registerWidget({ id: 'equities/news', category: 'equities', title: 'Ticker news',
  description: 'The latest articles about one US stock.',
  links: { stock: 'both' }, size: { w: 8, h: 16 }, min: { w: 5, h: 9 }, load: () => st().then((x) => ({ default: x.NewsWidget })) })
