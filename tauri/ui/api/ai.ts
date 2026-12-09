// dw-ai: AI › LLM (local models from the Hugging Face Hub, Claude Code, Deepwater in Claude) and AI › Agents (the four
// environments, their engines and conversations, skills, the evaluation clock and protocol). Rust: crates/dw-ai.
//   on('ai', ({ kind, env }) => …)   kind: 'slots' | 'skills' | 'asof' | 'engine' | 'messages' | 'text' | 'tool'
//                                     | 'downloads' | 'installed' | 'token' | 'claude' | 'mcp' | 'eval'
// The ML half's methods ("ml.*", ui/api/ml.ts) and event "ml" are read by the activity panel.
import { call } from '../core/ipc'

// ------------------------------------------------------------------------------------------------ skills, slots
export interface Skill { id: string; /** translated */ label: string; description: string }
export type EngineState = 'Off' | 'Starting' | 'Ready' | 'Busy' | 'Failed'
export interface LocalModel {
  repo: string; file: string; path: string; license: string; sha256: string; size: number
  /** ISO UTC */ downloadedAt: string; verified: boolean; quant: string
}
export interface SlotView {
  index: number; repo: string; file: string; empty: boolean; displayName: string; integration: boolean; quant: string; size: number
  state: EngineState; /** translated pill text: OFF, STANDBY, LOADING, READY, ANSWERING, FAILED */ stateLabel: string; error: string
  skills: string[]; /** evaluation mode: Unix s, 0 = off */ asOf: number; blind: boolean; ramPct: number | null
}
export interface SlotsView {
  slots: SlotView[]; memoryTotal: number; memoryLoaded: number; installed: LocalModel[]
  /** the runner starts under sandbox-exec (macOS) */ sandboxed: boolean; /** deepwater-llm found next to the app */ runner: boolean; testProfile: boolean
}
export const skills = () => call<Skill[]>('ai.skills')
export const slots = () => call<SlotsView>('ai.slots')
export const load = (env: number, repo: string, file: string) => call<SlotsView>('ai.load', { env, repo, file })
export const eject = (env: number) => call<SlotsView>('ai.eject', { env })
/** A lit cube dropped on another: its model moves. */
export const move = (env: number, to: number) => call<SlotsView>('ai.move', { env, to })
export const setSkill = (env: number, id: string, on: boolean) => call<string[]>('ai.setSkill', { env, id, on })
/** The EVALUATION dialog's OK: asOf (Unix s) or 0 = off; blind keeps its secret seed or draws one. */
export const setAsOf = (env: number, asOf: number, blind: boolean) => call<SlotsView>('ai.setAsOf', { env, asOf, blind })
export const INTEGRATION = { repo: 'integration', file: 'claude-code' }

// ------------------------------------------------------------------------------------------------ conversation
export interface ChatMessage {
  index: number; role: 'user' | 'assistant' | 'tool' | 'clock' | 'report'; text: string
  /** ISO local time as written in conversation.json */ at: string; atMs: number; model?: string
  /** assistant: the runner's done event (gen_tokens, gen_ms, reason, dropped_messages…, Claude: duration_ms, cost_usd, partial);
   *  clock: {as_of, blind} */
  stats?: Record<string, any>
  /** tool: {name, arguments} */ call?: { name: string; arguments?: Record<string, unknown>; raw?: string }; ok: boolean
}
export interface ChatView {
  env: number; state: EngineState; stateLabel: string; error: string; /** "MTL0 · Apple M3 Pro", "CPU", "Claude Code 2.1 · opus" */ device: string
  context: number; tps: number; pending: boolean; modelFile: string; count: number; from: number; messages: ChatMessage[]
  questionId: string; activeTool: { name: string; arguments?: Record<string, unknown> } | null; activeSince: number | null; isClaude: boolean
}
export const chat = (env: number, from = 0) => call<ChatView | null>('ai.chat', { env, from })
export const start = (env: number) => call<void>('ai.start', { env })
/** False when not taken (an answer is under way, or the cube is empty). */
export const ask = (env: number, text: string) => call<boolean>('ai.ask', { env, text })
export const cancel = (env: number) => call<void>('ai.cancel', { env })
export const clear = (env: number) => call<void>('ai.clear', { env })

// ------------------------------------------------------------------------------------------------ the Claude window (⌘M)
// One conversation with Claude over every page (crates/dw-ai/src/assistant.rs), through Claude Code or an API key.
// Event: on('ai', ({ kind }) => …) kind 'chat' (messages, state) | 'chatConfig' | 'claude' (Claude Code's status).
export interface AssistantView {
  busy: boolean; error: string; /** "Claude Code 2.1.339 · claude-opus-5-5", "Claude API · claude-opus-5-5" */ device: string
  count: number; from: number; messages: ChatMessage[]; activeTool: { name: string; arguments?: Record<string, unknown> } | null
}
export type AssistantVia = 'code' | 'api'
export interface AssistantConfig {
  via: AssistantVia; /** API model id */ model: string; /** Claude Code alias, '' = its default */ codeModel: string; /** '' = the model's default */ effort: string
  hasKey: boolean; models: string[]; codeModels: string[]; efforts: string[]; claude: ClaudeStatus; /** tools Claude may call */ tools: number
}
export const assistantView = (from = 0) => call<AssistantView>('ai.assistant.view', { from })
/** False when not taken (empty, or an answer is under way). */
export const assistantAsk = (text: string) => call<boolean>('ai.assistant.ask', { text })
export const assistantCancel = () => call<void>('ai.assistant.cancel')
export const assistantClear = () => call<boolean>('ai.assistant.clear')
export const assistantConfig = () => call<AssistantConfig>('ai.assistant.config')
export const assistantSetConfig = (c: Partial<Pick<AssistantConfig, 'via' | 'model' | 'codeModel' | 'effort'>>) => call<AssistantConfig>('ai.assistant.setConfig', c)
/** Checks the connection without asking anything (Claude Code's sign-in, or the key against the model's page). */
export const assistantTest = () => call<{ ok: boolean; text: string }>('ai.assistant.test')

// ------------------------------------------------------------------------------------------------ model hub
export interface HubModel { id: string; downloads: number; likes: number; pipeline: string; license: string; gated: string; lastModified: string }
export interface HubFile { path: string; size: number; sha256: string; quant: string; gguf: boolean }
export interface ModelDetails { model: HubModel; files: HubFile[]; error: string }
export type DlState = 'Queued' | 'Running' | 'Paused' | 'Verifying' | 'Failed'
export interface Download { repo: string; file: string; total: number; received: number; bytesPerSec: number; state: DlState; error: string; key: string }
export interface HubState { downloads: Download[]; installed: LocalModel[]; used: number; free: number; dir: string; /** a token is saved (never sent here) */ token: boolean
  /** iOS: no model runner can start on this device, so nothing is downloaded (the page says why) */ noRunner?: boolean }
export const hubSearch = (query: string, gguf: boolean, sort: 'downloads' | 'likes' | 'updated') =>
  call<{ models: HubModel[]; error: string }>('ai.hub.search', { query, gguf, sort })
export const hubDetails = (repo: string) => call<ModelDetails>('ai.hub.details', { repo })
export const hubState = () => call<HubState>('ai.hub.state')
export const hubDownload = (repo: string, file: HubFile, license: string) => call<HubState>('ai.hub.download', { repo, file, license })
export const hubPause = (key: string) => call<HubState>('ai.hub.pause', { key })
export const hubResume = (key: string) => call<HubState>('ai.hub.resume', { key })
export const hubCancel = (key: string) => call<HubState>('ai.hub.cancel', { key })
export const hubRemove = (repo: string, path: string) => call<HubState>('ai.hub.remove', { repo, path })
/** keys.huggingface; empty removes it. Sent to huggingface.co only. */
export const hubSetToken = (token: string) => call<boolean>('ai.hub.setToken', { token })

// ------------------------------------------------------------------------------------------------ Claude Code, MCP
export interface ClaudeStatus { probed: boolean; checking: boolean; path: string; version: string; loggedIn: boolean; authMethod: string; error: string }
export const claudeStatus = () => call<{ status: ClaudeStatus; model: string; effort: string; models: string[]; efforts: string[] }>('ai.claude.status')
export const claudeRefresh = () => call<ClaudeStatus>('ai.claude.refresh')
export const claudeSetModel = (alias: string) => call<void>('ai.claude.setModel', { alias })
export const claudeSetEffort = (alias: string) => call<void>('ai.claude.setEffort', { alias })
export interface McpState {
  external: boolean; calls: number; perMinute: number; claudeInstalled: boolean; inClaudeCode: boolean; desktopInstalled: boolean
  inClaudeDesktop: boolean; program: string; programName: string; journal: string
}
export const mcpState = () => call<McpState>('ai.mcp.state')
export const mcpSetExternal = (on: boolean) => call<McpState>('ai.mcp.setExternal', { on })
export const mcpSetClaudeCode = (on: boolean) => call<{ ok: boolean; error: string; state: McpState }>('ai.mcp.setClaudeCode', { on })
export const mcpSetClaudeDesktop = (on: boolean) => call<{ ok: boolean; error: string; state: McpState }>('ai.mcp.setClaudeDesktop', { on })

// ------------------------------------------------------------------------------------------------ evaluation
export interface EvalSpec { env: number; market?: string; horizonHours: number; from?: number; to?: number; decisions: number; repeats?: number; costBp?: number; /** 0 named 1 blind 2 both */ mode?: number }
export interface EvalStatus {
  running: boolean; env: number; probing: boolean; done: number; total: number; frontier: number; lastKnown: string
  /** translated, "" when none */ forward: string; forwardRunning: boolean; /** the last stored 1-hour bar's close time (Unix s) */ lastBar: number; market: string
}
export const evalStatus = (env: number) => call<EvalStatus>('ai.eval.status', { env })
/** null when started, else why not (translated). */
export const evalProbe = (env: number) => call<string | null>('ai.eval.probe', { env })
export const evalRun = (spec: EvalSpec) => call<string | null>('ai.eval.run', spec)
export const evalStop = () => call<void>('ai.eval.stop')
export const evalForward = (spec: EvalSpec, stepHours: number) => call<string | null>('ai.eval.forward', { spec, stepHours })
export const evalStopForward = (env: number) => call<void>('ai.eval.stopForward', { env })
