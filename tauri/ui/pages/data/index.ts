// Pages of the "data" tab: registerPage('data/<sub>', () => import('./<sub>/<Page>'))
import { registerPage } from '../../shell/registry'
registerPage('data/macro-data', () => import('./macro-data/MacroDataPage'))
registerPage('data/technical-data', () => import('./technical-data/TechnicalDataPage'))
