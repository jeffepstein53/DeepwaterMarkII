// Widgets of the "sources" tab (ui/widgets/registry: placed on custom tabs). Sizes in grid cells (24 columns, 24 px rows).
import { registerWidget } from '../../widgets/registry'

registerWidget({ id: 'sources/sources', category: 'sources', title: 'Data sources',
  description: 'Every source with its live status, what Deepwater takes from it and its switch.',
  size: { w: 18, h: 30 }, min: { w: 10, h: 16 }, load: () => import('./data-sources/SourcesPage') })
registerWidget({ id: 'sources/graph', category: 'sources', title: 'Sources graph',
  description: 'Where the data comes from and which tabs use it.',
  size: { w: 20, h: 30 }, min: { w: 10, h: 16 }, load: () => import('./sources-graph/DataMapPage') })
