# Completed backlog work

This is the engineering queue for verified fixes and features that are waiting
for a release. The versioned `CHANGELOG.md` and published GitHub Release are the
permanent records after publication.

All items through v0.1.34 have been released.

## Waiting for release

### Aux pane retention fix: pane stays open on conversation switch (regression of v0.1.33)
- **What:** `appStore.setActiveArtifact(null)` set `artifactPaneOpen: false`; the `ArtifactPane.tsx` effect on conversation/workspace change called it, so the pane closed on switch despite the v0.1.33 retention claim. Fix: new selection-only `clearActiveArtifact` action in `appStore.ts`; `ArtifactPane.tsx` uses it instead; `tests/frontend/terminalDrawer.test.ts` regression added for the component path.
- **Why:** Restores the shipped v0.1.33 behavior (CHANGELOG): pane stays open on the same tab across conversation switches until explicitly closed; terminal/browser content still follows the active conversation; per-conversation artifact selection is still reset correctly.
- **Environment:** Implemented on macOS, repo `main` after `a23bac1` (working tree, uncommitted as of this entry). Manual testing on a test build passed on this machine (user-reported, 2026-12-22).
- **Decision:** Implemented per the agreed plan (Stage A, `plan-browser-localhost-and-aux-pane-retention.md`). Awaiting release.
- **Done when (released):** Shipped in the next version with a dated `CHANGELOG.md` entry; `cargo`/frontend tests and `tsc --noEmit` clean as part of release checks.

### Embedded browser allows localhost/private navigation again; accurate block errors (security-patch over-block)
- **What:** `wry_backend::is_allowed_navigation_url` (added in `a23bac1`) rejected private/loopback IP literals on every navigation hop, so `http://127.0.0.1:8765/` failed with a mislabeled "Blocked navigation to disallowed URL scheme 'http'". Fix: `navigation_block_reason` now blocks only disallowed schemes and cloud-metadata endpoints/IPs (incl. IPv4-mapped and NAT64-embedded); private/loopback/LAN allowed; errors name the URL and the real reason. `browser/mcp.rs` `navigate_page` no longer hard-errors on `RequiresApproval` (that path has no approval channel — policy gating returns in Stage C). Also fixes a NAT64 prefix segment-order bug in `agent/web.rs` (`0x64ff`/`0x9b` → `0x0064`/`0xff9b`) with a regression test, and adds allow/block unit tests for the navigation policy.
- **Why:** The embedded browser is the local-dev feature ("Local development server" badge); the patch's stated browser goal was cloud-metadata blocking, not local dev. Agent-driven SSRF paths (`fetch_url`, `open_browser`) keep `RequiresApproval` → approval prompt behavior unchanged; metadata stays blocked everywhere.
- **Environment:** Implemented on macOS, repo `main` after `a23bac1` (working tree, uncommitted as of this entry). Manual testing on a test build passed on this machine (user-reported, 2026-12-22).
- **Decision:** Implemented per the agreed plan (Stage B, `plan-browser-localhost-and-aux-pane-retention.md`). Known accepted tradeoff: `on_navigation` cannot prompt, so a public page redirecting to loopback will load — same as pre-`a23bac1`; metadata hops remain blocked. Awaiting release.
- **Done when (released):** Shipped in the next version with a dated `CHANGELOG.md` entry; `cargo test --lib browser` and `cargo test --lib agent` pass as part of release checks.

### Hooks: PreInvocation / PostInvocation / session lifecycle events
- **What:** `PreInvocation` (fail-closed, before the model call), `PostInvocation` (warn-only, after tool calls), `SessionStart` and `SessionEnd` (observe-only; `SessionEnd` also fires on failure via `fail_task`) wired into the agent loop. Documented in `docs/hooks.md`.
- **Test evidence:** `cargo test --lib skills` and full `cargo test --lib` pass; hook JSON/decision tests cover exit-code fallback and JSON precedence.

### Hooks: plugin `hooks.json` ingestion (`PLUGIN_ROOT`, `PLUGIN_DATA`)
- **What:** `run_lifecycle_hooks` scans `~/.supergravity/plugins/*/hooks.json` alongside global and trusted workspace hooks, creating `<plugin>/data/` and setting `PLUGIN_ROOT`/`PLUGIN_DATA` in the hook environment.
- **Test evidence:** Plugin path reuses `run_hooks_from_file`; full `cargo test --lib` passes.

### Hooks: JSON response protocol beyond exit codes
- **What:** `hook_json_decision` parses stdout JSON (`decision: allow|deny|continue`, `reason`, `updatedInput`/`updated_input`); JSON wins over exit codes. `PreToolUse` rewrites apply immediately so subsequent hooks validate the rewritten arguments. Exit codes remain the fallback.
- **Test evidence:** `hook_json_decision_maps_allow_deny_continue_and_rewrite`, `hook_json_decision_from_stdout_beats_exit_code` pass.

### Security Stage C: `local_network_policy` consolidation
- **What:** `AgentConfig.local_network_policy` (default `ask`) and `ProjectSettings.local_network_policy` override, resolved conversation → project → global in `resolve_network_policy`. `BrowserManager` gained a `LocalNetworkGate` approval channel (Weak<AgentEngine> closure → `check_local_network_for_browser` → `request_approval` via the active Running task); `navigate_page` gates `RequiresApproval` on it. Settings and Project modals expose the policy.
- **Test evidence:** Config round-trip test, `resolve_policy_value` test, `cargo test --lib` 229/229, `tsc --noEmit` clean.

### Chat box: refresh model list from the active provider
- **What:** Refresh button beside the composer model selector calls the existing `refreshProviderModels`, spins while fetching, and clears the selection if the selected model disappears.
- **Test evidence:** `tests/frontend/composerRefreshModels.test.ts` passes.

### Chat box: per-conversation thinking / reasoning level
- **What:** OpenAI-style `reasoning_effort` (`low`/`medium`/`high`) only. `LLMModel.supports_reasoning` via `detect_supports_reasoning` (payload signals, then o-series/DeepSeek-R1/QwQ/GPT-5 id heuristics); persisted on `Conversation.reasoning_effort` via `set_conversation_reasoning_effort` IPC; composer select shown only for reasoning-capable models; request builder sends the value only when the selected model supports reasoning. shortcut: Anthropic budget-based `thinking` encoding not implemented.
- **Test evidence:** Detection unit tests (incl. `reasoning: false` regression), `tests/frontend/composerThinkingLevel.test.ts`, `cargo test --lib` passes.

### Sidebar: per-project collapse/expand of the conversation list
- **What:** `expandedProjects` state keyed by project id (active project expanded by default); project button toggles expansion with chevron + `aria-expanded`; folders and conversations both gated on expansion.
- **Test evidence:** `tests/frontend/sidebarProjectCollapse.test.ts` passes.

### Artifact viewer: soft delete to `_trash/` bin (Stage 1/5)
- **What:** Trash/restore/empty IPC handlers with `.trashinfo` sidecars; `list_artifacts` hides trashed items by default via `include_trash`.
- **Test evidence:** `cargo test --test artifact_tests` 8/8 pass.
