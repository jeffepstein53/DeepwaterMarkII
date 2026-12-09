// The Bias widgets (./BiasWidgets.tsx): economic biases that exist only as widgets, in the panel's BIAS section.
import { registerWidget, registerCategory } from '../registry'

const m = () => import('./BiasWidgets')
registerCategory({ id: 'bias', label: 'Bias' })
registerWidget({ id: 'bias/monetary', category: 'bias', title: 'Monetary bias',
  description: 'Each central bank hawkish or dovish from its market-implied path and how it is being repriced, and the pairs’ rate differential.',
  size: { w: 12, h: 16 }, min: { w: 7, h: 10 }, load: () => m().then((x) => ({ default: x.MonetaryWidget })) })
registerWidget({ id: 'bias/surprise', category: 'bias', title: 'Economic surprises',
  description: 'Each currency’s releases better or worse than forecast: the surprise index over 90 days and its latest releases.',
  size: { w: 14, h: 18 }, min: { w: 7, h: 12 }, load: () => m().then((x) => ({ default: x.SurpriseWidget })) })
registerWidget({ id: 'bias/regime', category: 'bias', title: 'Risk regime',
  description: 'The risk-on / risk-off regime and which majors it favours, from each one’s measured sensitivity.',
  size: { w: 8, h: 18 }, min: { w: 6, h: 11 }, load: () => m().then((x) => ({ default: x.RegimeWidget })) })
registerWidget({ id: 'bias/trend', category: 'bias', title: 'Trend',
  description: 'Each instrument’s trend in units of its own volatility over 21, 63 and 252 days, and whether the horizons agree.',
  links: { instrument: 'both' },
  size: { w: 11, h: 18 }, min: { w: 6, h: 10 }, load: () => m().then((x) => ({ default: x.TrendWidget })) })
registerWidget({ id: 'bias/carry', category: 'bias', title: 'Carry',
  description: 'What holding each pair, commodity or US yield earns or costs over its volatility: rate differential, first two contracts’ spread or curve slope, against its own last 3 years.',
  links: { instrument: 'both' },
  size: { w: 12, h: 18 }, min: { w: 6, h: 10 }, load: () => m().then((x) => ({ default: x.CarryWidget })) })
registerWidget({ id: 'bias/positioning', category: 'bias', title: 'Positioning',
  description: 'The speculators’ net futures position (CFTC) against its last 3 years, read against the crowd when it is extreme.',
  links: { instrument: 'both' },
  size: { w: 11, h: 18 }, min: { w: 6, h: 10 }, load: () => m().then((x) => ({ default: x.PositioningWidget })) })
registerWidget({ id: 'bias/seasonality', category: 'bias', title: 'Seasonality',
  description: 'A weak, secondary bias: the current month and its turn over the last 20 years, only when the effect is significant.',
  links: { instrument: 'both' },
  size: { w: 12, h: 18 }, min: { w: 6, h: 10 }, load: () => m().then((x) => ({ default: x.SeasonBiasWidget })) })
registerWidget({ id: 'bias/valuation', category: 'bias', title: 'Valuation',
  description: 'A slow, long-horizon bias: how cheap or dear each currency, the S&P 500 and US bonds are against their own last 10 years, read against the price.',
  links: { instrument: 'both' },
  size: { w: 12, h: 18 }, min: { w: 6, h: 10 }, load: () => import('./ValuationWidget').then((x) => ({ default: x.ValuationWidget })) })
registerWidget({ id: 'bias/cycle', category: 'bias', title: 'Economic cycle',
  description: 'Where each economy stands in the cycle — recovery, overheating, stagflation or slowdown — from business confidence and core inflation, and what it favours.',
  links: { instrument: 'both' },
  size: { w: 13, h: 20 }, min: { w: 7, h: 12 }, load: () => import('./CycleWidget').then((x) => ({ default: x.CycleWidget })) })
registerWidget({ id: 'bias/liquidity', category: 'bias', title: 'Liquidity',
  description: 'Global liquidity from financial conditions, high-yield spreads and the Fed, ECB and BoJ balance sheets, and what it favours.',
  links: { instrument: 'both' },
  size: { w: 12, h: 20 }, min: { w: 7, h: 12 }, load: () => import('./LiquidityWidget').then((x) => ({ default: x.LiquidityWidget })) })
registerWidget({ id: 'bias/tot', category: 'bias', title: 'Terms of trade',
  description: 'Currencies only: each one’s commodity export prices against its import prices, over 3 and 6 months against its last 5 years.',
  links: { instrument: 'both' },
  size: { w: 12, h: 18 }, min: { w: 6, h: 10 }, load: () => import('./TotWidget').then((x) => ({ default: x.TotWidget })) })
