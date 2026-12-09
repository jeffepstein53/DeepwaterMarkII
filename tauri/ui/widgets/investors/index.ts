// The Investors widgets (./InvestorWidgets.tsx): 13F portfolios and Congress trades, in the panel's INVESTORS section.
import { registerWidget, registerCategory } from '../registry'

const m = () => import('./InvestorWidgets')
registerCategory({ id: 'investors', label: 'Investors' })
registerWidget({ id: 'investors/funds', category: 'investors', title: '13F funds',
  description: 'What well-known investors and the largest institutions hold, their last quarter’s moves, the stocks they buy and sell.',
  links: { stock: 'send' }, size: { w: 13, h: 20 }, min: { w: 7, h: 12 }, load: () => m().then((x) => ({ default: x.FundsWidget })) })
registerWidget({ id: 'investors/congress', category: 'investors', title: 'Congress trades',
  description: 'Stock trades reported by members of the US House: the latest, the most bought and sold, the most active members.',
  links: { stock: 'send' }, size: { w: 13, h: 20 }, min: { w: 7, h: 12 }, load: () => m().then((x) => ({ default: x.CongressWidget })) })
