// The US economy widgets (./UsEconomyWidgets.tsx): FRED's US series and crypto sentiment, in the panel's US ECONOMY section.
import { registerWidget, registerCategory } from '../registry'

const m = () => import('./UsEconomyWidgets')
registerCategory({ id: 'useconomy', label: 'US economy' })
registerWidget({ id: 'useconomy/dashboard', category: 'useconomy', title: 'US economy',
  description: 'About 60 US series by theme: sentiment, growth, inflation, jobs, rates, housing, consumers, liquidity, global.',
  size: { w: 14, h: 22 }, min: { w: 8, h: 13 }, load: () => m().then((x) => ({ default: x.UsEconomyWidget })) })
registerWidget({ id: 'useconomy/crypto', category: 'useconomy', title: 'Crypto sentiment',
  description: 'The crypto Fear & Greed index and its history, the total market value, bitcoin dominance and the altcoin season index.',
  size: { w: 11, h: 20 }, min: { w: 7, h: 12 }, load: () => m().then((x) => ({ default: x.CryptoWidget })) })
