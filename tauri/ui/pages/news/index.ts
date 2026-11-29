// Pages of the "news" tab: registerPage('news/<sub>', () => import('./<sub>/<Page>'))
import { registerPage } from '../../shell/registry'

registerPage('news/calendar', () => import('./calendar/CalendarPage'))
registerPage('news/news-feed', () => import('./feed/FeedPage'))
registerPage('news/squawk', () => import('./squawk/SquawkPage'))
registerPage('news/bank-research', () => import('./bank-research/BankResearchPage'))
