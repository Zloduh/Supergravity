# Backlog

Agreed work that is not yet implemented. Verified work waiting for release is
tracked in [COMPLETED_BACKLOG.md](COMPLETED_BACKLOG.md).

Entries whose behavior depends on the machine (terminal rendering, OS
services, installed tools) must carry an **Environment:** line recording the
OS, tool versions, and where the observation was made. One machine's
observation is not a universal claim.

## Prioritized bugs

### Verify Windows `pwsh` preference and PSReadLine banner handling on real Windows 10/11
- **What:** Verify `pwsh` preference, initial shell output / PSReadLine banner readiness, and `&&`/`||` guidance on real Windows 10/11.
- **Why:** Unit tests ran on macOS with a synthetic `PATH`; actual `pwsh` spawning, `wait_for_initial_output` readiness, and `&&`/`||` command execution are unverified on real Windows.
- **Environment:** Unit tests verified on macOS (`cargo test --lib terminal` 71/71, `cargo test --lib agent` 77/77). Partial Windows verification on 2026-12-18 (Windows 11 host, Supergravity `v0.1.28`, PowerShell 5.1 only): screenshot evidence confirmed the `&&` / `||` guidance reaches the agent and the agent self-recovers from a 5.1 parse error by switching to `;`. Still unverified: `pwsh` spawning and banner-readiness on a host with `pwsh` installed.
- **Decision:** Keep the `pwsh` default preference and Windows PowerShell 5.1 guidance in place and validate `pwsh` on a real Windows host with `pwsh` installed before release.
- **Done when:** A Windows 10/11 host confirms `pwsh` launches, `&&` commands succeed, and no banner-readiness timeout occurs.
- **Target:** Next release verification.
- **Status:** BLOCKED — requires a real Windows 10/11 host with `pwsh` installed. This dev environment is macOS-only, and driving real infrastructure without per-step approval is off limits (AGENTS.md). No verification performed; do not fake it.

### Implement ConPTY-based Windows pseudo-terminals for agent-spawned terminals
- **What:** Replace the Windows piped-stdio fallback in `spawn_process` (`src/terminal/mod.rs`) with a real Windows ConPTY pseudo-terminal backend for agent-spawned terminals.
- **Why:** Windows currently lacks a ConPTY implementation (only Unix has `open_unix_pty`) and falls back to piped stdio with `CREATE_NO_WINDOW`. While `CREATE_NO_WINDOW` suppresses the stray blank console window, piped stdio cannot support terminal resize, raw-mode TUI applications, or full TTY semantics. Crucially, `write_terminal` writes to PowerShell's piped stdin (PSReadLine / shell line input) rather than a ConPTY console input buffer, so injected keys never reach foreground child processes reading raw keys (e.g. Python `msvcrt.kbhit()`, `PeekNamedPipe`, or `CONIN$`).
- **Environment:** Observed on Windows 11 host (Marlin's machine), Supergravity `v0.1.28`; re-confirmed on Windows `v0.1.30` (2026-12-19 session test report, Python 3.12 TUI snake game: `stdin` reported `FILE_TYPE_PIPE`, `msvcrt.kbhit() == 0`, `PeekNamedPipe avail == 0`, `GetNumberOfConsoleInputEvents == 0` on `CONIN$`). Pipes fallback confirmed in `src/terminal/mod.rs::spawn_process`.
- **Decision:** Ship `CREATE_NO_WINDOW` now to eliminate the stray console window; keep ConPTY integration as the top-priority Windows terminal fix (requires Windows host/toolchain to implement and verify).
- **Done when:** Windows terminals spawn inside ConPTY, `write_terminal` keystrokes reach foreground raw-key child processes, resize events propagate to child processes, and interactive TUIs render without a separate console window.
- **Target:** Next Windows engineering cycle.
- **Status:** BLOCKED — ConPTY APIs and resize/keystroke behavior can only be implemented and verified against a real Windows host/toolchain. This dev environment is macOS-only. No code change made; do not fake it.

### Normalize Windows `cmd /C` quoting in `run_command`
- **What:** Investigate and document or normalize `cmd /C` argument quoting for `run_command` on Windows (`src/agent/mod.rs::run_shell_command`).
- **Why:** On Windows, `run_shell_command` passes `cmd_line` as a single argument to `cmd /C`, where nested quotes (`powershell -Command "..."`, `cmd /c copy "a" "b"`, `python -c "..."`) are mangled by `cmd.exe` parsing rules.
- **Environment:** Observed on Windows `v0.1.30` (2026-12-19 session test report); confirmed `Command::new("cmd").args(["/C", cmd_line])` in `src/agent/mod.rs`.
- **Decision:** Track for Windows-host testing so any quoting normalization does not break existing Windows command behavior.
- **Done when:** Windows `run_command` quoting behavior is either normalized with unit/integration tests on Windows or documented clearly in the tool guidance.
- **Target:** Unscheduled.
- **Status:** BLOCKED — `cmd.exe` quoting behavior must be tested on a real Windows host. This dev environment is macOS-only. No code change made; do not fake it.

## Prioritized feature requests

### Hooks: PreInvocation / PostInvocation / session lifecycle events
- **What:** Add `PreInvocation` (before the model is called), `PostInvocation` (after tool calls finish), `SessionStart`, and other session lifecycle hook events to `hooks.json`.
- **Why:** The current hook runtime only ships `PreToolUse`, `PostToolUse`, and `Stop`. These additional events let hooks gate prompts, inject context, and react to session boundaries.
- **Decision:** Deferred to keep the Stop hook change focused; tracked here so the event set is not lost.
- **Done when:** The new events parse from `hooks.json`, run with the same exit-code contract, and are documented in `docs/hooks.md`.
- **Target:** Unscheduled.
- **Status:** Implemented (unreleased) — `PreInvocation`/`PostInvocation`/`SessionStart`/`SessionEnd` wired in the agent loop; documented in `docs/hooks.md`.

### Hooks: plugin `hooks.json` ingestion (`PLUGIN_ROOT`, `PLUGIN_DATA`)
- **What:** Ingest `hooks.json` from installed plugins, exposing `PLUGIN_ROOT` (plugin directory) and `PLUGIN_DATA` (plugin persistent data directory) as environment variables to hook commands.
- **Why:** Plugins need to ship their own hooks without requiring users to copy them into `~/.supergravity/hooks.json`.
- **Decision:** Deferred; non-goal of the Stop hook change.
- **Done when:** Plugin hooks are discovered alongside user/workspace hooks and `PLUGIN_ROOT`/`PLUGIN_DATA` are populated in the hook environment.
- **Target:** Unscheduled.
- **Status:** Implemented (unreleased) — `~/.supergravity/plugins/*/hooks.json` scanned with `PLUGIN_ROOT`/`PLUGIN_DATA` env.

### Hooks: response protocol beyond exit codes (JSON allow/deny/rewrite)
- **What:** Let hooks return a JSON object on stdout (e.g. `{"decision": "allow|deny|continue", "reason": "..."}`) instead of relying only on exit codes, enabling argument rewrites and structured feedback.
- **Why:** Exit codes are coarse; structured output enables richer hook behavior like `overwrite` of tool arguments.
- **Decision:** Deferred; the Stop hook ships with the exit-code contract only.
- **Done when:** Hook stdout is parsed as JSON when present, with exit codes as the fallback.
- **Target:** Unscheduled.
- **Status:** Implemented (unreleased) — JSON `decision`/`updatedInput` parsed in `hook_json_decision`, exit codes as fallback; `PreToolUse` argument rewrites applied.

(Entry 12 and Co-op Terminal Phases 1–4 shipped in `v0.1.25`; live `btop` binary capture remains to be verified on a host with `btop` installed. Embedded native browser shipped in `v0.1.29`; Windows/Linux backend verification remains pending on those hosts.)

### Artifact viewer: brain dir as canonical artifact store (Stage 0–6)
- **What:** Make the Artifacts tab a real artifact viewer backed by `~/.supergravity/brain/<conv>/`. Stages: (0) PDF embed spike — prove `<embed src="data:application/pdf;base64,...">` renders in Tauri webview on macOS WKWebView and Windows WebView2; (1) backend — enrich `list_artifacts` with summary/kind/language/is_upload/is_trashed, add trash IPC (move/restore/empty), upload capture IPC, brain dir quota janitor (`max_brain_dir_mb`); (2) frontend — ArtifactList panel decoupled from workspace navigator; (3) preview pipeline — images via base64 ``, PDF via native embed (or PDF.js fallback if spike fails), code with highlight.js + line numbers, binary placeholder; (4) HTML widgets full-height + maximize-to-modal (sandbox `allow-scripts` only); (5) trash view UI with restore/empty; (6) upload capture — persist chat attachments to `brain/<conv>/uploads/` on send.
- **Why:** The Artifacts tab currently shows a flat workspace navigator instead of the backend artifact list. Non-code artifacts (plans, reports, widgets, images, PDFs, uploads) have no dedicated discovery or preview surface. Chat uploads never persist to disk.
- **Decision:** Adopt the staged plan at `.supergravity/brain/8e27c42e-fee3-4566-934c-d6384dd237ba/artifact-viewer-plan.md`. Each stage independently shippable. Stage 0 go/no-go gates PDF path. Sandbox stays `allow-scripts` only (no `allow-same-origin` — srcDoc inherits app origin).
- **Environment:** macOS WKWebView (primary dev host); Windows WebView2 unverified for PDF embed — Stage 0 spike must confirm.
- **Done when:** All stages complete, tests pass (`cargo test --test artifact_tests`, frontend tests), manual smoke: artifacts tab lists brain dir items, click previews, trash/restore/empty works, uploads appear in list, widgets full-height + maximize.
- **Target:** Next release cycle.
- **Status:** Stages 0–4 and 6 implemented (Stages 0, 1 backend; Stage 2 ArtifactList panel; Stage 3 preview pipeline for images/PDF/code/binary; Stage 4 HTML widget maximize modal; Stage 6 upload capture). Stage 5 trash UI covered by ArtifactList trash/restore/empty rows. `cargo test --test artifact_tests` 8/8 pass; `tsc --noEmit` clean. PDF embed spike (tests/spike/pdf_embed_test.html) created but not yet verified in a real Tauri webview.

### Security settings consolidation: policy tiers and `local_network_policy`
- **What:** Consolidate the scattered security knobs into a clear two-tier model and fix the policy inconsistency for private/loopback destinations. Tier 1 (hard floor, never overridable): cloud-metadata hostnames/IPs (incl. `::ffff:`/NAT64-embedded), disallowed URL schemes, path traversal, hook cwd, subagent clamping, read-only tool block, MCP SSE same-origin, 10 MB read cap. Tier 2 (policy, `allow`/`ask`/`deny`, resolved conversation → project → global, read live per invocation): `internet_access_policy` for public URLs, plus a new `local_network_policy` for private/loopback destinations in `fetch_url`, `open_browser`, `navigate_page`, and the embedded browser. Includes: approval-channel injection into `BrowserManager` (trait implemented by `AgentEngineInner`, reusing `request_approval` + the existing `agent-command-approval` event) so `navigate_page` can prompt; UI consolidation of Agent-tab knobs into a Security & Approvals section in `SettingsModal.tsx` and `local_network_policy` beside `internet_access_policy` in `ProjectModal.tsx`. Full plan: `.supergravity/brain/3610dbb6-0a7e-4065-9b59-17bf25f7a63b/plan-browser-localhost-and-aux-pane-retention.md` (Stages A/B/C).
- **Why:** The `a23bac1` security patch blocked private/loopback navigation in the embedded browser with a mislabeled "disallowed URL scheme 'http'" error, and the `navigate_page` MCP gate hard-errors on `RequiresApproval` with no approval channel, so localhost dev-server workflows are broken. Existing `internet_access_policy` is misleading because `allow` still prompts on localhost via `force_ask`. The settings are scattered across SettingsModal Agent tab and ProjectModal with no single Security section.
- **Environment:** macOS (repo `main`, `a23bac1`). Stage A (aux pane retention fix) and Stage B (browser localhost fix + NAT64 segment-order correction + new tests) are implemented in the working tree and pass manual testing on a test build on this machine (user-reported, 2026-12-22). Stage C (policy consolidation) is not started.
- **Decision:** User approved the plan and asked for review with Claude before implementation. Open decisions flagged in the plan: (1) separate `local_network_policy` vs. reuse `internet_access_policy`; (2) approval plumbing into `navigate_page` vs. policy-only (`allow`/`deny`); (3) per-conversation overrides now vs. project-level first.
- **Done when:** Stage C implemented: `local_network_policy` in `AgentConfig` and `ProjectSettings`; `fetch_url`/`open_browser`/`navigate_page` respect it; approval channel wired into `BrowserManager`; Security & Approvals section in SettingsModal; `local_network_policy` in ProjectModal; config serde round-trip test; policy resolution test; `cargo test --lib agent` and `cargo test --lib browser` pass; `tsc --noEmit` clean.
- **Target:** Next release cycle.
- **Status:** Implemented (unreleased) — `local_network_policy` in config, project override resolution, `BrowserManager` approval gate, Settings/Project selects. Verified: `cargo test --lib` 229/229, `tsc --noEmit` clean.

### Chat box: refresh model list from the active provider
- **What:** Add a refresh button beside the composer model selector in `src/components/MainContent.tsx` that re-discovers models from the active provider and updates the selector in place.
- **Why:** Models pulled into a local server (e.g. a new model loaded in llama-swap / basalt / Splash) do not appear until the app restarts or the user detours into Settings or the command palette. The backend already supports this end-to-end — `refresh_provider_models` (`src/llm/mod.rs:757`, `GET {base_url}/models`) → IPC `refresh_provider_models` (`src/commands/mod.rs:328`) → `llmIpc.refreshProviderModels` (`src/ipc/llm.ts:41`) → `appStore.refreshProviderModels` (`src/stores/appStore.ts:826`, updates `providers`/`models` state) — and it is already wired into SettingsModal and CommandPalette ('Refresh LLM Models'). Only the composer has no entry point.
- **Decision:** Frontend-only addition reusing the existing store action (no new Rust or IPC). Refresh targets the active provider only. On completion, keep the current selection if it still exists in the refreshed list; if it disappeared, fall back to the store's existing default selection behavior. Surface failure via the store's existing `notifyAndSetError` path (already in `refreshProviderModels`) plus a transient spinning state on the button while the fetch is in flight.
- **Done when:** Clicking refresh beside the model selector re-fetches the active provider's model list and updates the selector without restart or settings visit; a loading indicator shows during fetch; a fetch failure surfaces an error and leaves the previous list intact; `tsc --noEmit` clean; frontend test (or equivalent) covers the refresh click updating the selector.
- **Target:** Unscheduled.
- **Status:** Implemented (unreleased) — refresh button beside the composer model selector with spin state and stale-selection fallback; covered by `tests/frontend/composerRefreshModels.test.ts`.

### Chat box: per-conversation thinking / reasoning level
- **What:** Let the user pick a thinking (reasoning) level from the chat composer for models that support one, applied to the next agent turn onward for that conversation.
- **Why:** Today the app only renders reasoning that a model emits (`reasoning_content` display, `thinking_display` in Settings) — there is no way to request more or less reasoning. `ChatCompletionRequest` (`src/llm/mod.rs:250`) has no `reasoning_effort` / `thinking` field, and the agent builds every request at `src/agent/mod.rs:4111` without one. Capability detection for vision (`supports_vision`, `detect_supports_vision` at `src/llm/mod.rs:88`) exists but no equivalent thinking-capability flag on `LLMModel` (`src/llm/mod.rs:44`).
- **Decision:** Treat this as a multi-surface feature, not a UI-only toggle: (1) add thinking-capability detection in `refresh_provider_models` (analogous to vision detection, reading the raw `/v1/models` payload for the provider's signal, e.g. `reasoning_effort` support / `supports_reasoning`); (2) add a `reasoning_effort` field to `ChatCompletionRequest` and pass it from the agent request builder, gated on the selected model's capability and the conversation's stored level; (3) persist the level on the conversation (default: provider/model default, i.e. no parameter sent); (4) composer control beside the model selector, shown only when the selected model reports thinking support, with levels matching what the provider accepts (e.g. `low`/`medium`/`high` for OpenAI-style `reasoning_effort`, or the budget-based equivalent for Anthropic-style `thinking` — pick the encoding per provider family and document it). Unsupported models show no control rather than a dead one.
- **Done when:** For a model with detected thinking support, changing the composer level sends the corresponding parameter on the next agent request; for a model without it, no control appears and no parameter is sent; the choice persists per conversation across model switches and restarts; unit tests cover capability detection from a representative `/v1/models` payload and request construction with/without a level; `cargo test --lib llm` and `cargo test --lib agent` pass; `tsc --noEmit` clean.
- **Target:** Unscheduled.
- **Status:** Implemented (unreleased) — OpenAI-style `reasoning_effort` (`low`/`medium`/`high`) only; `supports_reasoning` detection (payload signals + id heuristics), per-conversation persistence, composer select shown only for reasoning-capable models. shortcut: Anthropic budget-based `thinking` encoding not implemented — add per-provider translation when an Anthropic-native provider lands.

### Sidebar: per-project collapse/expand of the conversation list
- **What:** In `src/components/Sidebar.tsx`, give each project row an independent expand state (`expandedProjects` keyed by project id, defaulting to the active project expanded). Clicking the project name toggles expansion (chevron affordance) instead of only toggling selection; the conversation list under a project renders only when that project is expanded. Project selection (`setActiveProject`) behavior stays unchanged.
- **Why:** Currently the row click only toggles `activeProject`, which gates the folder list but not the conversations block — it renders unconditionally, so clicking a project "does something" (selection highlight, folder list) but the conversations never collapse. Expansion should be independent of which project is active.
- **Decision:** Agreed in session; Option B (separate expand state) chosen over gating conversations on `isProjActive` to avoid conflating selection with expansion. Not yet implemented.
- **Done when:** Clicking a project name collapses/expands its conversation list; the chevron reflects state; selecting a project elsewhere does not force collapse; frontend test (or equivalent) covers toggle behavior; `tsc --noEmit` clean.
- **Target:** Unscheduled.
- **Status:** Implemented (unreleased) — `expandedProjects` state, chevron + `aria-expanded`; covered by `tests/frontend/sidebarProjectCollapse.test.ts`.

### Artifact viewer: soft delete to `_trash/` bin (part of Stage 1/5)
- **What:** Delete moves artifacts to `brain/<conv>/_trash/` with a `.trashinfo` sidecar tracking original path; list hides trashed by default; trash view offers restore + empty-trash. Needs 3 Rust IPC handlers (`move_artifact_to_trash`, `restore_artifact`, `empty_trash`) + `list_artifacts` trash filter.
- **Why:** Never straight-delete user artifacts; soft delete prevents accidental data loss.
- **Decision:** Included in artifact viewer plan Stage 1 (IPC) + Stage 5 (UI).
- **Done when:** Trash/restore/empty cycle verified end-to-end; trashed items hidden by default in list.
- **Target:** Same release as artifact viewer plan.
- **Status:** Implemented (unreleased) — `cargo test --test artifact_tests` 8/8 pass; trashed items hidden by default via `include_trash`.
