// Pages of the "geo" tab: registerPage('geo/<sub>', () => import('./<sub>/<Page>'))
import { registerPage } from '../../shell/registry'
registerPage('geo/geo', () => import('./geo/GeoPage'))
registerPage('geo/history', () => import('./history/HistoryPage'))
