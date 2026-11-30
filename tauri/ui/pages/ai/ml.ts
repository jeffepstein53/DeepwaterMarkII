// AI › ML (owned by the ML half of the AI tab): the page and its parts under ./ml (MlMiniChart for AI › Agents is
// exported from ./ml/charts.tsx).
import { registerPage } from '../../shell/registry'
registerPage('ai/ml', () => import('./ml/MlPage'))
