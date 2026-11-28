## AI › LLM (Local models | Integration)

Paths: Qt = `<deepwater>/…`, Cross = `cross-wt/cross/…`.

| Item | Qt | Cross | Status |
|---|---|---|---|
| Two parts Local models / Integration, choice saved (`ai.llm.part`), hook DW_AI_LLM_PART | src/pages/ai/LlmPage.cpp:2,32 | src/pages/ai/models/LlmPage.tsx:2,24 (`?ai-llm-part=`) | ✅ |
| Hub search (GGUF only / all formats, sort most downloaded / liked / updated, first 50) | src/pages/ai/AiModelsPage.cpp:191-205,347 | src/pages/ai/models/LocalModelsPart.tsx:268-281,193 | ✅ |
| Model details: licence, gated note, downloads, updated, OPEN ON HUGGING FACE | AiModelsPage.cpp:381-396 | LocalModelsPart.tsx:317-331 | ✅ |
| File list with quant + size, "No GGUF file…" | AiModelsPage.cpp:419-443 | LocalModelsPart.tsx:346 | ✅ |
| Download queue: one at a time, resumable (.part + Range), SHA-256 check, PAUSE / RESUME / CANCEL, speed / min left, free-space check | AiModelsPage.cpp:428-531; src/ai/ModelHub.cpp | LocalModelsPart.tsx:60-68,238,375-380; src-tauri/src/services/ai/hub.rs:1-12 | ✅ |
| Installed list: SHA-256 verified / no checksum, SHOW, DELETE (confirm), disk line, OPEN FOLDER | AiModelsPage.cpp:326-327,547-567,164 | LocalModelsPart.tsx:391-415 | ✅ (SHOW / OPEN FOLDER on phones: not checked what they do in a mobile sandbox) |
| HF token: write-only, sent to huggingface.co only (redirect followed by hand) | AiModelsPage.cpp:175,332-335 | hub.rs:3-6; LocalModelsPart.tsx:5,262,449 | ✅ |
| Test hooks DW_AI_SEARCH / DW_AI_OPEN / DW_AI_DOWNLOAD | AiModelsPage.cpp:3-4 | LocalModelsPart.tsx:7-8 (`?ai-search=` etc.) | ✅ |
| Phone layout (one column, fixed heights, combo for sort) | AiModelsPage.cpp + PhoneScroll.h | LocalModelsPart.tsx:9-13 | ✅ (never seen on screen) |
| Integration: Claude Code program / version / account, RECHECK, install + `claude auth login` hints | src/pages/ai/IntegrationPage.cpp:80-86,269-287 | src/pages/ai/models/integration/IntegrationPart.tsx:170-251 | ✅ |
| Model + effort choices (DEFAULT…MAX), `ai.claude.model` / `ai.claude.effort` | IntegrationPage.cpp:97-116 | IntegrationPart.tsx:178,269; services/integrations/claude_code.rs:174-185 | ✅ |
| Load into an environment ENV 1-4, LOAD / REPLACE / EJECT | IntegrationPage.cpp:122-139,294-297 | IntegrationPart.tsx:274-301 | ✅ |
| "Deepwater in Claude": MCP for outside clients, SWITCH ON/OFF (`ai.mcp.external`), call count, ADD/REMOVE for Claude Code and Claude Desktop, restart note | IntegrationPage.cpp:158-198,308-328; src/ai/McpBridge.h | IntegrationPart.tsx:202-214,333-338; services/integrations/bridge.rs, mcp.rs:13-19 | ✅ |
| iOS (Qt) / iOS + Android (Cross): no program | Qt shows "not found" (IntegrationPage.cpp:7) | "Not available on this device." (IntegrationPart.tsx:8; integrations.rs:11) | ⚠️ different text (clearer), same function |
| opencode | not in the rebuilt Qt app | not ported (integrations.rs:13-14) | ✅ (nothing to port) |

## AI › Agents

| Item | Qt | Cross | Status |
|---|---|---|---|
| Model list (local models + Claude Code), memory line | src/pages/ai/AgentsPage.cpp:125 (ModelList) | src/pages/ai/agents/AgentsPage.tsx | ✅ |
| Four cubes (voxel drawing, light from the core), 2×2 / row / column modes | AgentsPage.cpp:195 (CubeCard), src/pages/ai/VoxelCube.cpp | AgentsPage.tsx:194; agents/VoxelCube.tsx:100-258 | ✅ (canvas re-draw; never compared on screen) |
| Drag a model onto a cube, drag cube→cube to move, EJECT; persisted `ai.slots` | AgentsPage.cpp:2-3; src/ai/Slots.h | AgentsPage.tsx:3-9; services/ai/slots.rs:6,150 | ⚠️ better: Cross adds press-and-hold drag for fingers (Qt phones could not drag) |
| Skills per cube (read_data / ml / backtest), `ai.skills`, rechecked at every call | src/ai/Tools.cpp:11-30; Slots.h | services/ai/tools.rs:36-60; slots.rs:191-208 | ✅ same ids and English texts |
| Evaluation mode (`ai.asof`) and blind trials (`ai.blind`, Blind mask) | Slots.h:41-49; src/ai/Blind.cpp | slots.rs:215-237; services/ai/blind.rs | ✅ |
| EVALUATION dialog: market line, From/To/Horizon/Decisions/Repeats/Trials (named/blind/both), memory probe line, Probe / Run / Stop | AgentsPage.cpp:540-600 | agents/EvalDialog.tsx:30-172; services/ai_ml_tools.rs:96-147 (ai_eval_*) | ✅ |
| Evaluation protocol: knowledge probe, protocol tiers A/B, FORWARD (tier C) scheduler, reports, trial registry | src/ai/Evaluation.h:1-100, Evaluation.cpp | services/ai_ml_tools/evaluation.rs:148-956 (+ agenteval.rs, agent_trials.rs) | ✅ (forward: ai_eval_forward_start/stop) |
| Chat (ChatView): streaming, markdown, think blocks, STOP, CLEAR (also Claude Code transcripts), stats, tick boxes, mini cube | src/pages/ai/ChatView.cpp; src/ai/ClaudeTranscripts.cpp | agents/ChatView.tsx, markdown.tsx, boxes.tsx; services/agents_page.rs:1-40 (agents_messages tail); integrations/transcripts.rs | ✅ every Qt "ai" string of ChatView found in Cross |
| WEB / TOILE view (Constellation: Collecte / Entraînement / Comparaison nodes), `ai.constellation`, DW_AI_CONSTELLATION(_FLIP) | ChatView.cpp:388-393; Constellation.cpp | ChatView.tsx:353-385; Constellation.tsx:36-111; agents_page.rs (agents_compare) | ✅ |
| Activity panel (now / ML training live curve / last actions) | src/pages/ai/AgentActivity.cpp | agents/AgentActivity.tsx:459 | ✅ (Qt's optional 3D box `ai.activity3d`, off by default via kOffer3D, not ported — invisible) |
| Engine: one `deepwater-llm` per lit cube, JSON-lines protocol, Hermes/Qwen `<tool_call>`, ≤6 rounds, conversation.json, `ai.ctx`, `ai.temperature` | src/ai/Engine.h:9-27, Engine.cpp:200-237; helpers/llm | services/ai/engine.rs:1-40,474-490; ai/runner.rs:1-30 (llama-cpp-sys-2 port of helpers/llm/main.cpp); src-tauri/src/bin/deepwater-llm.rs | ✅ |
| macOS sandbox (sandbox-exec profile) | Engine.cpp:133,234 | engine.rs:423-432,1407 | ✅ (Cross also allows Metal's shader cache) |
| Windows / Linux: no sandbox, clean environment | Engine.cpp:236 | engine.rs:1413-1435 | ✅ same (both unsandboxed) |
| iOS / Android: model in-process on a thread | Qt iOS: impossible (no process) | engine.rs:1498-1512 (cfg(mobile)) | ⚠️ Cross does MORE than Qt; but no process isolation (a llama crash or OOM kills the app); AgentsPage.tsx:13-14 comment still says "on iOS neither a local model … can run" (stale) |
| Claude Code in a cube (`claude -p`, tools off, own MCP only, --resume, ≤20 calls/question, old-version fallback) | Engine.h:21-24, src/ai/ClaudeCode.cpp | integrations/claude_code.rs:342 (MAX_CALLS 20); integrations.rs:4-6 | ✅ desktop; ❌ mobile on both |
| MCP server (/mcp/n per env + /mcp/ext, token in mcp.json 0600, Origin/Host checks, 30 ext calls/min, mcp/journal.jsonl) | src/ai/McpServer.h:11-26 | integrations/mcp.rs:1-61 | ✅ |
| `--mcp-stdio` bridge | src/ai/McpBridge.h; main.cpp | src-tauri/src/main.rs:5-10; integrations/bridge.rs | ✅ desktop |
| Replayable tool journal (question / tool / answer lines, fingerprints) | Engine.h:94-103 | engine.rs:1141-1190 | ✅ format ported; ⚠️ the Python replayer tools/replay_journal.py drives the Qt binary only |
| Agent tools: 39 tools, same names (get_* ×26 incl. get_footprint / get_order_book / get_open_interest, ml_* ×10, bt_* ×4) | src/ai/DataTools.cpp:1014-1083, OrderFlowTools.cpp:565-584, MlTools.cpp:718-764, BacktestTools.cpp:520-530 | services/ai_data_tools.rs:52-64 (C++ order, tested ai_data_tools/tests.rs:61), ai_ml_tools/mltools.rs, ai_ml_tools/backtest.rs | ✅ names, schemas (tests.rs:87 "schemas_as_the_cpp"), clock classes and external marks (ai/tools.rs:97-105 = Tools.cpp:33-38) |
| get_order_book live book + get_footprint live footprint (LiveBook, last 48 h in RAM) | OrderFlowTools.cpp:4-11 | ai_data_tools/orderflow.rs:7-13,29,327,375,496-499; technical.rs:183 | ❌ live part missing: answers "not collected in this version of Deepwater yet"; stored history only |
| Backtest tools on Charts engines (rules + Pine via PineTS, quant checks, trial registry) | src/ai/BacktestTools.cpp | ai_ml_tools/backtest.rs:1-30 (charts::bt, charts::js::pine_strategy/pine_quant, trials.sqlite) | ✅ (no longer refused: Charts is ported) |
| Clock leak test (random future + planted leak, DW_PLANT_LEAK) | tools/check_asof_leaks.py (drives the Qt app over MCP, all AsOf tools) | ai/tools.rs:217-220 (DW_PLANT_LEAK); ai_ml_tools/mltools/tests.rs:289 (ML tools only); ai_data_tools/tests.rs:404 (data tools: nothing after the moment) | ⚠️ unit tests instead of the end-to-end harness; no planted-leak check for data / order-flow / backtest tools |
| Test hooks DW_AI_SLOTS/SKILLS/ASOF/BLIND/HOVER/LIGHT/CHAT/ASK/EVALDLG | AgentsPage.cpp:5-9,1021-1050 | AgentsPage.tsx:16-20,349-423 (URL params) | ✅ |
| DW_AI_TOOLTEST / DW_AI_MLTEST(_CALLS,_SKIP) / DW_AI_EVAL(_QUIT) / DW_AI_UNTICK_ON_CALL | AgentsPage.cpp:764-800,955-1000 | replaced by cargo tests (AgentsPage.tsx:20-21; ai_data_tools/tests.rs:547 live run of every tool) | ⚠️ no in-app hook; DW_AI_UNTICK_ON_CALL has no equivalent found |
| Footer text, translations (context "ai") | AgentsPage.cpp:750-754 | every Qt "ai" string of AgentsPage/ChatView/Constellation/AgentActivity found in Cross (the probe line moved to evaluation.rs:416) | ✅ |
