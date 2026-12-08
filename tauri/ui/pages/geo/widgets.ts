// Widgets of the "geo" tab (ui/widgets/registry: placed on custom tabs). Sizes in grid cells (24 columns, 24 px rows).
import { registerWidget } from '../../widgets/registry'

registerWidget({ id: 'geo/geo', category: 'geo', title: 'Raw materials globe',
  description: 'The globe of commodities with their live prices and production sites, the shipping lanes and chokepoints.',
  size: { w: 18, h: 30 }, min: { w: 10, h: 16 }, load: () => import('./geo/GeoPage') })

registerWidget({ id: 'geo/history', category: 'geo', title: 'Sea traffic history',
  description: 'The traffic through the 28 chokepoints and the world\'s port calls since 2019, replayed on a globe, with a monthly heat map of merchant ships.',
  size: { w: 20, h: 34 }, min: { w: 12, h: 22 }, load: () => import('./history/HistoryPage') })
