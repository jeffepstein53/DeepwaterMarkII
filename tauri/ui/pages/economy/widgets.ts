// Widgets of the "economy" tab (ui/widgets/registry: placed on custom tabs). Sizes in grid cells (24 columns, 24 px rows).
// Each page is one panel: the macro globe with its registry and Asset File, the rates frame.
import { registerWidget } from '../../widgets/registry'

registerWidget({ id: 'economy/macro', category: 'economy', title: 'Macro globe',
  description: 'The 82 economies on the globe with the asset registry, and each one’s Asset File.',
  size: { w: 16, h: 30 }, min: { w: 10, h: 18 }, load: () => import('./macro/MacroPage') })
registerWidget({ id: 'economy/rates', category: 'economy', title: 'Rates & committees',
  description: 'The central banks’ next-meeting odds, the implied curve, the odds’ evolution and the committees’ votes.',
  size: { w: 18, h: 32 }, min: { w: 10, h: 18 }, load: () => import('./rates/RatesPage') })
registerWidget({ id: 'economy/activity', category: 'economy', title: 'Activity from space',
  description: 'NO2 over 22 industrial regions from Sentinel-5P: the last 28 days against a year earlier, and the chosen region’s charts.',
  size: { w: 18, h: 26 }, min: { w: 10, h: 16 }, load: () => import('./activity/ActivityPage') })
