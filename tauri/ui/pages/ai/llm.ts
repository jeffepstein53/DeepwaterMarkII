// ai/models (AI › LLM: Local models | Integration) and ai/agents (the four environments)
import { registerPage } from '../../shell/registry'
registerPage('ai/models', () => import('./llm/LlmPage'))
registerPage('ai/agents', () => import('./agents/AgentsPage'))
