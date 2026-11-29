// Pages of the "market" tab: registerPage('market/<sub>', () => import('./<sub>/<Page>'))
import { registerPage } from '../../shell/registry'
void registerPage
registerPage('market/seasonality', () => import('./seasonality/SeasonalityPage'))
