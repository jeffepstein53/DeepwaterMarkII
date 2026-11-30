// Pages of the "account" tab: registerPage('account/<sub>', () => import('./<sub>/<Page>'))
import { registerPage } from '../../shell/registry'
registerPage('account/track-record', () => import('./track-record/TrackRecordPage'))
registerPage('account/risk-calculator', () => import('./risk-calculator/RiskCalculatorPage'))
