// The Bias widgets (./BiasWidgets.tsx): economic biases that exist only as widgets, in the panel's BIAS section.
import { registerWidget, registerCategory } from '../registry'

const m = () => import('./BiasWidgets')
registerCategory({ id: 'bias', label: 'Bias' })
registerWidget({ id: 'bias/monetary', category: 'bias', title: 'Monetary bias',
  description: 'Each central bank hawkish or dovish from its market-implied path and how it is being repriced, and the pairs’ rate differential.',
  size: { w: 12, h: 16 }, min: { w: 7, h: 10 }, load: () => m().then((x) => ({ default: x.MonetaryWidget })) })
registerWidget({ id: 'bias/surprise', category: 'bias', title: 'Economic surprises',
  description: 'Each currency’s releases better or worse than forecast: the surprise index over 90 days and its latest releases.',
  size: { w: 14, h: 18 }, min: { w: 7, h: 12 }, load: () => m().then((x) => ({ default: x.SurpriseWidget })) })
registerWidget({ id: 'bias/regime', category: 'bias', title: 'Risk regime',
  description: 'The risk-on / risk-off regime and which majors it favours, from each one’s measured sensitivity.',
  size: { w: 8, h: 18 }, min: { w: 6, h: 11 }, load: () => m().then((x) => ({ default: x.RegimeWidget })) })
