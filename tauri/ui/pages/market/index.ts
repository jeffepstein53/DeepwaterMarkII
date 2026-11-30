// Pages of the "market" tab: registerPage('market/<sub>', () => import('./<sub>/<Page>'))
// Each page waits for the faces its canvases paint with (kit/fonts.ts) before it mounts.
import { registerPage } from '../../shell/registry'
import { marketFonts } from './kit/fonts'
registerPage('market/markets-watch', () => marketFonts().then(() => import('./watch/WatchPage')))
registerPage('market/fundamental-heatmap', () => marketFonts().then(() => import('./fundamental/FundamentalPage')))
registerPage('market/technical-heatmap', () => marketFonts().then(() => import('./technical/TechnicalHeatmapPage')))
registerPage('market/liquidity', () => marketFonts().then(() => import('./liquidity/LiquidityPage')))
registerPage('market/seasonality', () => marketFonts().then(() => import('./seasonality/SeasonalityPage')))
