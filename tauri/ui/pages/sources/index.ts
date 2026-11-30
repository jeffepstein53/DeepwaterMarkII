// Pages of the "sources" tab: registerPage('sources/<sub>', () => import('./<sub>/<Page>'))
import { registerPage } from '../../shell/registry'
registerPage('sources/sources', () => import('./data-sources/SourcesPage'))
registerPage('sources/sources-graph', () => import('./sources-graph/DataMapPage'))
