// Widgets of the "data" tab (ui/widgets/registry: placed on custom tabs). Sizes in grid cells (24 columns, 24 px rows).
import { registerWidget } from '../../widgets/registry'

registerWidget({ id: 'data/macro-data', category: 'data', title: 'Macro data',
  description: 'The economic facts Deepwater has recorded, as chains of blocks on one time axis.',
  size: { w: 20, h: 30 }, min: { w: 10, h: 16 }, load: () => import('./macro-data/MacroDataPage') })
registerWidget({ id: 'data/technical-data', category: 'data', title: 'Technical data',
  description: 'The pairs recorded, each timeframe’s collection, the archives and the last bars with their indicators.',
  links: { instrument: 'both' }, size: { w: 20, h: 30 }, min: { w: 10, h: 16 }, load: () => import('./technical-data/TechnicalDataPage') })
