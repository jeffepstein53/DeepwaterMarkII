// Pages of the "global" tab: registerPage('global/<sub>', () => import('./<sub>/<Page>'))
import { registerPage } from '../../shell/registry'
registerPage('global/overview', () => import('./overview/OverviewPage'))
registerPage('global/session-recap', () => import('./session-recap/RecapPage'))
registerPage('global/market-hours', () => import('./market-hours/MarketHoursPage'))
