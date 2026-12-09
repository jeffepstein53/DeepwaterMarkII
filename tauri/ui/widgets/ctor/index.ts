// Constructors: not widgets but pieces of interface placed on a custom tab like them (the widget panel's first section):
//   Market selector  picks a market and drives the widgets linked to it (./MarketSelector.tsx)
//   Deck             several widgets in one window, chosen in its menu (./Deck.tsx; CustomPage puts widgets into it)
import { registerCategory, registerWidget } from '../registry'

registerCategory({ id: 'ctor', label: 'Constructors' })
registerWidget({ id: 'ctor/market', category: 'ctor', title: 'Market selector',
  description: 'Choose a market and the widgets linked to it show it: pairs, indices, commodities, stocks. Placed on a tab, it links itself to the widgets that can.',
  links: { instrument: 'send', stock: 'send', index: 'send' },
  size: { w: 10, h: 3 }, min: { w: 4, h: 2 }, load: () => import('./MarketSelector').then((x) => ({ default: x.MarketSelectorWidget })) })
registerWidget({ id: 'ctor/deck', category: 'ctor', title: 'Deck',
  description: 'Several widgets in one window, switched from its menu. In the edit mode, drop widgets onto it to put them in.',
  size: { w: 14, h: 20 }, min: { w: 6, h: 8 }, load: () => import('./Deck').then((x) => ({ default: x.DeckWidget })) })
