// The Quant widgets (./QuantWidgets.tsx): statistics computed from daily closes, in the panel's QUANT section.
import { registerWidget, registerCategory } from '../registry'

const m = () => import('./QuantWidgets')
registerCategory({ id: 'quant', label: 'Quant' })
registerWidget({ id: 'quant/performance', category: 'quant', title: 'Performance compare',
  description: 'Up to eight tickers over a period: performance, volatility, Sharpe, drawdown and relative returns.',
  links: { stock: 'send' }, size: { w: 12, h: 18 }, min: { w: 7, h: 12 }, load: () => m().then((x) => ({ default: x.PerformanceWidget })) })
registerWidget({ id: 'quant/pairs', category: 'quant', title: 'Pairs trading',
  description: 'Two tickers’ cointegration: hedge ratio, ADF test, half-life, the spread’s z-score and its signal.',
  links: { stock: 'send' }, size: { w: 11, h: 20 }, min: { w: 7, h: 13 }, load: () => m().then((x) => ({ default: x.PairsWidget })) })
registerWidget({ id: 'quant/beta', category: 'quant', title: 'Beta & risk',
  description: 'A ticker against a benchmark: beta, alpha, R², captures, rolling beta and the spread of its daily returns.',
  links: { stock: 'both' }, size: { w: 13, h: 20 }, min: { w: 7, h: 13 }, load: () => m().then((x) => ({ default: x.BetaWidget })) })
registerWidget({ id: 'quant/signals', category: 'quant', title: 'Signal scanner',
  description: 'An index’s members scanned for RSI extremes, streaks, gaps and 52-week highs or lows.',
  links: { stock: 'send' }, size: { w: 11, h: 18 }, min: { w: 6, h: 10 }, load: () => m().then((x) => ({ default: x.SignalsWidget })) })
