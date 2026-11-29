// Pages of the "market" tab: registerPage('market/<sub>', () => import('./<sub>/<Page>'))
import { registerPage } from '../../shell/registry'
registerPage('market/markets-watch', () => import('./watch/WatchPage'))
registerPage('market/fundamental-heatmap', () => import('./fundamental/FundamentalPage'))
registerPage('market/technical-heatmap', () => import('./technical/TechnicalHeatmapPage'))
registerPage('market/liquidity', () => import('./liquidity/LiquidityPage'))
registerPage('market/seasonality', () => import('./seasonality/SeasonalityPage'))
