// Pages of the "positioning" tab: registerPage('positioning/<sub>', () => import('./<sub>/<Page>'))
import { registerPage } from '../../shell/registry'

registerPage('positioning/retail-sentiment', () => import('./retail-sentiment/RetailSentimentPage'))
registerPage('positioning/cot', () => import('./cot/CotPage'))
registerPage('positioning/bank-positioning', () => import('./bank-positioning/BankPositioningPage'))
registerPage('positioning/risk-sentiment', () => import('./risk-sentiment/RiskSentimentPage'))
