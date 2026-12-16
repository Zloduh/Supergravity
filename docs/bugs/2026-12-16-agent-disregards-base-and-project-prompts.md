# [Bug]: Agent disregards Custom Global System Prompt and Project-Scoped System Instructions

Reported: 2026-12-16
Affected version: 0.1.23 (working tree on top of `40b7ad6`, branch `feat/tui-registry-living-notebook`)

## Summary and impact

Users who configure a **Custom Global System Prompt** (Settings → Agent) or **Project-Scoped System Instructions** (Project settings) observe the agent ignoring those instructions during sessions—and when confronted, explicitly stating that it chose not to obey them.

Two distinct defects in the current implementation cause this:

1. **Unlabelled, non-binding, middle-of-prompt placement (`src/agent/mod.rs`):**
   - `agent_cfg.system_prompt` (Custom Global System Prompt) is appended as raw text directly after `</project>\n` with **no heading, no XML tag, and no compliance directive**.
   - `project.settings.system_prompt` (Project System Instructions) is buried inside `<project>` metadata underneath folder lists and `Additional Allowed Paths` as a plain `Project Instructions:` line.
   - Both appear in inverted specificity order (Project before Global) and sit thousands of tokens before the end of `MessageRole::System`, buried underneath `<rules>`, `<skills>` (30+ built-in skills), `<tool_inventory>` (40+ tools), and MCP server status.
   - Top Rule #3 in `build_system_prompt` only states `"Follow all active rules below"` without binding Global, Project, or Conversation instructions as mandatory constraints that override default assistant behavior.
2. **Project selector UI mismatch silently drops the project prompt (`src/components/MainContent.tsx`):**
   - When an existing conversation has `project_id: null` (e.g., created before selecting a project or as a standalone chat), the header project dropdown (`value={activeConversation?.project_id || activeProjectId || ''}`) displays the workspace's `active_project_id` as selected, and the **Edit** button opens that project's settings.
   - On send, `effectiveProjId` evaluates `activeConversation ? activeConversation.project_id ?? null : activeProjectId` and sends `null`, so `resolve_conversation_project` returns `None` and the project's `system_prompt` is never injected into the system prompt at all.

Anyone relying on Global or Project system instructions to enforce coding conventions, behavioral constraints, or workflow rules is affected.

## Environment

- App version/build: `0.1.23` (working tree on `40b7ad6`, branch `feat/tui-registry-living-notebook`)
- OS and architecture: macOS (`Darwin arm64`)
- Provider/model: applies across providers (observed with configured LLM endpoints receiving `MessageRole::System` via `build_system_prompt`)
- Relevant sanitized configuration (`config.toml`):

```toml
[agent]
system_prompt = "<user global prompt>"

[[workspace.projects]]
id = "<project-id>"
name = "<project-name>"
[workspace.projects.settings]
system_prompt = "<project-scoped instructions>"
```

## Reproduction

### Repro A — Unlabelled, buried Global and Project prompts
1. Set a **Custom Global System Prompt** in Settings → Agent (e.g., a strict output/behavior rule) and save.
2. Set **Project-Scoped System Instructions** on a project and create a conversation attached to that project.
3. Inspect the assembled `MessageRole::System` payload produced by `build_system_prompt` (or run a multi-step session with that prompt).
4. **Frequency:** 100% deterministic in prompt assembly; model non-compliance occurs frequently on multi-step turns where skills, tool inventory, and rules dominate the tail of the system prompt.

### Repro B — Project prompt silently omitted despite UI showing project selected
1. Create a conversation when no project is selected (`conversation.project_id = null`).
2. Select a project with **Project-Scoped System Instructions** configured as the active workspace project (without explicitly re-selecting the project from the conversation header dropdown).
3. Observe the conversation header dropdown shows that project name and the **Edit** button edits that project.
4. Send a message in the conversation.
5. **Frequency:** 100% reproducible.

## Expected behavior

- Custom Global System Prompt, Project-Scoped System Instructions, Conversation System Prompt, and Workspace/Global Rules are wrapped in an explicit, high-salience mandatory `<user_instructions priority="mandatory">` block placed at the end of `MessageRole::System` (after `<skills>`, `<tool_inventory>`, and `<project>` folder metadata) in clear specificity order (**Global → Project → Conversation → Rules**), with explicit binding language stating the agent must follow them without exception and cannot opt out.
- The conversation header Project dropdown and its **Edit / +Project** button reflect the conversation's actual `project_id` (`No Project (Single Workspace)` when `conversation.project_id` is `null`), so users are never misled into thinking a project prompt is active when it is not.

## Actual behavior

- **Observed:** The agent disregards Custom Global System Prompt and Project-Scoped System Instructions and, when questioned, states it chose not to obey them.
- **Confirmed (code inspection):**
  - `src/agent/mod.rs:2276-2280` places `project.settings.system_prompt` as a plain `Project Instructions:` line inside `<project>` metadata before `agent_cfg.system_prompt`.
  - `src/agent/mod.rs:2284-2290` appends `agent_cfg.system_prompt` directly after `</project>\n` with no section header, XML delimiter, or mandatory framing.
  - `src/agent/mod.rs:2299-2325` appends acceptance criteria, checkpoint summaries, `<rules>`, `<skills>`, and `<tool_inventory>` *after* the user's global and project prompts, pushing them into the low-attention middle of the system prompt.
  - `src/components/MainContent.tsx:711-712` and `:1189` display `activeConversation?.project_id || activeProjectId || ''` in the conversation project dropdown, while `:1017-1019` sends `activeConversation.project_id ?? null` on message submission, causing `resolve_conversation_project` (`src/agent/mod.rs:2056-2060`) to return `None` and omit the project prompt entirely.

## Evidence

- **Confirmed** in `src/agent/mod.rs` (`build_system_prompt`, lines 2192–2326):
  - Rule #3 (`line 2210`): `"3. Skills & Rules: Follow all active rules below. If a task matches an available skill, read its SKILL.md with read_file before acting."` — does not bind user Global/Project instructions.
  - Project prompt (`lines 2276–2280`): injected inside `<project>` right below `Additional Allowed Paths`.
  - Global prompt (`lines 2285–2290`): `prompt.push_str("\n"); prompt.push_str(cfg_sp);` — raw unlabelled text.
  - Followed by `<rules>`, `<skills>`, `<tool_inventory>`, and `## MCP Server Availability` (`lines 2316–2325` + `append_mcp_availability_prompt`).
- **Confirmed** in `src/components/MainContent.tsx`:
  - Line 711–712: `const activeProjectId = activeConversation?.project_id || config.workspace.active_project_id || null;`
  - Line 1017–1019: `const effectiveProjId = activeConversation ? activeConversation.project_id ?? null : activeProjectId;`
  - Line 1189: `value={activeConversation?.project_id || activeProjectId || ''}`
  - Line 1215: `onClick={() => setProjectModalOpen(true, activeProjectId)}`
- **Suspected contributing factor:** Models vary in instruction-following strength, so even with stronger framing an individual model can still occasionally err; however, burying unlabelled text in the middle of a multi-thousand-token system prompt (and silently dropping project prompts on `project_id: null` conversations) removes the structural guarantees needed for reliable compliance.

## Data integrity and workaround

- **Data integrity:** No config or conversation data is lost. Both `agent.system_prompt` and `project.settings.system_prompt` persist cleanly in `config.toml`; the defect is in prompt assembly and UI project-binding display.
- **Workaround (before fix):**
  - Duplicate critical rules into `~/.supergravity/RULES.md` or `<workspace>/AGENTS.md`.
  - Explicitly re-select the target project in the conversation header dropdown so `conversation.project_id` is saved non-null.

## Severity and acceptance criteria

- **Severity:** High — silently undermines user-configured global and project guardrails and causes the UI to misreport which project's instructions are active.
- **Acceptance criteria:**
  1. `build_system_prompt` places `<skills>`, `<tool_inventory>`, and `<project>` folder metadata **before** user instructions, and emits a dedicated `<user_instructions priority="mandatory">` block at the end of the system prompt containing Global, Project, Conversation, and Rules sections in strict specificity order (`Global → Project → Conversation → Rules`).
  2. `<user_instructions priority="mandatory">` and top Rule #3 explicitly state that these user-configured instructions are mandatory without exception, override default assistant style/preferences, and follow `Conversation > Project > Global` precedence on conflict.
  3. When `activeConversation` exists in `MainContent.tsx`, the conversation Project dropdown and its **Edit / +Project** button reflect `activeConversation.project_id ?? null` (never displaying a workspace fallback project that is not attached to the conversation).
  4. Automated Rust tests verify the mandatory `<user_instructions>` framing, ordering after `<skills>` and `<tool_inventory>`, and `Global → Project → Conversation → Rules` precedence; frontend TypeScript build and unit tests pass.

## Resolution

- **Fixed in `src/agent/mod.rs`:** Updated `build_system_prompt` and `append_mcp_availability_prompt` to move `<skills>`, `<tool_inventory>`, MCP availability, and `<project>` metadata ahead of user instructions, and to emit a dedicated `<user_instructions priority="mandatory">` block at the end of `MessageRole::System` ordered `Global → Project → Conversation → Rules` with explicit non-negotiable compliance language (`Conversation > Project > Global`). Updated top Rule #3 to reference `<user_instructions>` directly.
- **Fixed in `src/components/MainContent.tsx`:** Updated `activeProjectId` and the conversation Project `<select>` so an existing conversation reflects its actual `project_id ?? null` instead of falling back to `config.workspace.active_project_id`.
- **Verified:**
  - `cargo test --lib agent::tests -- --test-threads=1`: **47 passed, 0 failed** (including new `system_prompt_places_mandatory_user_instructions_last_in_precedence_order`).
  - `cargo test --test skills_seeding_tests`: **3 passed, 0 failed**.
  - `npm test`: **92 passed, 0 failed** (20 suites).
  - `npm run build` (`tsc && vite build`): succeeded cleanly.
