// Widgets of the "geo" tab (ui/widgets/registry: placed on custom tabs). Sizes in grid cells (24 columns, 24 px rows).
import { registerWidget } from '../../widgets/registry'

registerWidget({ id: 'geo/geo', category: 'geo', title: 'Raw materials globe',
  description: 'The globe of commodities with their live prices and production sites, the shipping lanes, chokepoints and ships.',
  size: { w: 18, h: 30 }, min: { w: 10, h: 16 }, load: () => import('./geo/GeoPage') })
