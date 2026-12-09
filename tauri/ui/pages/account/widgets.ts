// Widgets of the "account" tab (ui/widgets/registry: placed on custom tabs). Sizes in grid cells (24 columns, 24 px rows).
import { registerWidget } from '../../widgets/registry'

registerWidget({ id: 'account/track-record', category: 'account', title: 'Track record',
  description: 'Your trading journal and its statistics: dashboard, trade log and details.',
  size: { w: 18, h: 30 }, min: { w: 10, h: 16 }, load: () => import('./track-record/TrackRecordPage') })
registerWidget({ id: 'account/risk-calculator', category: 'account', title: 'Risk calculator',
  description: 'Position sizing: lot size, risk and reward from your balance, entry, stop and target.',
  links: { instrument: 'both' }, size: { w: 16, h: 28 }, min: { w: 14, h: 16 }, load: () => import('./risk-calculator/RiskCalculatorPage') })
