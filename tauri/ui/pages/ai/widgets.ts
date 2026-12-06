// Widgets of the "ai" tab (ui/widgets/registry: placed on custom tabs). Sizes in grid cells (24 columns, 24 px rows).
import { registerWidget } from '../../widgets/registry'

registerWidget({ id: 'ai/models', category: 'ai', title: 'Language models',
  description: 'The local language models to download and run, and the integrations.',
  size: { w: 18, h: 30 }, min: { w: 10, h: 16 }, load: () => import('./llm/LlmPage') })
registerWidget({ id: 'ai/agents', category: 'ai', title: 'Agents',
  description: 'Your local models and four sandboxed environments: load a model in one, then chat with it.',
  size: { w: 18, h: 30 }, min: { w: 10, h: 16 }, load: () => import('./agents/AgentsPage') })
registerWidget({ id: 'ai/ml', category: 'ai', title: 'Machine learning',
  description: 'Build and train machine-learning models on Deepwater’s data or your own file, and compare the runs.',
  size: { w: 18, h: 30 }, min: { w: 10, h: 16 }, load: () => import('./ml/MlPage') })
