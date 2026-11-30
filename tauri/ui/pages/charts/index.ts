// Pages of the "charts" tab: registerPage('charts/<sub>', () => import('./<sub>/<Page>'))
import { registerPage } from '../../shell/registry'

registerPage('charts/charts', () => import('./charts/ChartsPage'))
