// Widgets of the "market" tab (ui/widgets/registry: placed on custom tabs). Sizes in grid cells (24 columns, 24 px rows).
// Each page is one panel; like the pages, they wait for the faces their canvases paint with (kit/fonts.ts).
import { registerWidget } from '../../widgets/registry'
import { marketFonts } from './kit/fonts'

registerWidget({ id: 'market/watch', category: 'market', title: 'Markets watch',
  description: 'Every market of the catalogue, live, by category; a row opens the instrument sheet.',
  size: { w: 18, h: 30 }, min: { w: 9, h: 14 }, load: () => marketFonts().then(() => import('./watch/WatchPage')) })
registerWidget({ id: 'market/fundamental', category: 'market', title: 'Fundamental heatmap',
  description: 'The eight majors scored on six fundamentals, each one’s macro file and a pair comparator.',
  links: { instrument: 'both' }, size: { w: 24, h: 32 }, min: { w: 16, h: 18 }, load: () => marketFonts().then(() => import('./fundamental/FundamentalPage')) })
registerWidget({ id: 'market/technical', category: 'market', title: 'Technical heatmap',
  description: 'Six technical reads per instrument from daily candles, with the selected one’s signal file.',
  links: { instrument: 'both' }, size: { w: 24, h: 30 }, min: { w: 16, h: 16 }, load: () => marketFonts().then(() => import('./technical/TechnicalHeatmapPage')) })
registerWidget({ id: 'market/liquidity', category: 'market', title: 'Liquidity',
  description: 'Stop pools and sweeps of one instrument from its hourly candles.',
  links: { instrument: 'both' }, size: { w: 16, h: 28 }, min: { w: 9, h: 16 }, load: () => marketFonts().then(() => import('./liquidity/LiquidityPage')) })
registerWidget({ id: 'market/seasonality', category: 'market', title: 'Seasonality',
  description: 'The average calendar-year path of one instrument, with its win rate, months and risk metrics.',
  links: { instrument: 'both' }, size: { w: 18, h: 30 }, min: { w: 10, h: 16 }, load: () => marketFonts().then(() => import('./seasonality/SeasonalityPage')) })
