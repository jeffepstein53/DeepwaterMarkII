// Pages of the "economy" tab: registerPage('economy/<sub>', () => import('./<sub>/<Page>'))
import { registerPage } from '../../shell/registry'
registerPage('economy/macro', () => import('./macro/MacroPage'))
registerPage('economy/rates', () => import('./rates/RatesPage'))
registerPage('economy/activity', () => import('./activity/ActivityPage'))
