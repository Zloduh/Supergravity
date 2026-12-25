# Completed backlog work

This is the engineering queue for verified fixes and features that are waiting
for a release. The versioned `CHANGELOG.md` and published GitHub Release are the
permanent records after publication.

All items through v0.1.35 have been released. Items from v0.1.36 are listed below pending re-publish verification.

## Waiting for release

### Real-time terminal perception & control upgrades (P0–P2) + xterm Canvas renderer
- **What:** Upgraded embedded terminal rendering and agent real-time TUI perception/control:
  1. **xterm Canvas renderer & bundled font fix:** Added `xterm-addon-canvas@0.5.0` activated post-`term.open(host)` (enabling `customGlyphs: true` geometric block/box glyphs), put bundled `"JetBrains Mono NL"` first in `TerminalViewport.tsx` & `screenImage.ts`, and replaced `document.fonts.ready` with explicit `document.fonts.load` + timeout fallback so `@font-face` woff2 faces load before cell measurement.
  2. **Region slicing, sparse `changed_cells`, & true cadence telemetry:** Added optional `RowStart`, `RowEnd`, `ColStart`, `ColEnd` bounds to `get_terminal_screen`, `write_terminal`, and `capture_terminal_image`; echoed clamped `region` on cropped snapshots; added contiguous `changed_cells` (`{ row, col, text, fg? }`) on diff frames; tracked true xterm `flushScreenChangeReport` timestamps/sequence numbers for `estimated_tick_ms` and `changes_since_last_read`.
  3. **Tighter observation masking:** Included `capture_terminal_image` and `extract_terminal_regions` in `is_terminal_observation_tool` and capped giant un-diffed full-viewport snapshots (`>= 6000` chars) to 2 verbatim while keeping `M = 5` for compact/diff frames.
  4. **Adaptive fast-sync debounce & local `WaitUntil` reflex trigger:** Added ref-counted `FastSyncGuard` (`"terminal-fast-sync"` event) tightening frontend debounce from `150ms/200ms` to `30ms/50ms` during active waits, plus screen-only `WaitUntil: { Pattern, TimeoutMs, RowStart/RowEnd/ColStart/ColEnd }` on `write_terminal` (respecting `ExpectBuffer`, Co-op `Watch`, `human_took_control`, and cancellation).
  5. **Visual parity & System 1/2 guidance:** Added geometric `U+2580–259F` block rendering + region cropping with 0-based rulers in `screenImage.ts`, updated terminal guidance in `src/agent/mod.rs`, and synced `resources/builtin-skills/internal-tools/SKILL.md`.
- **Why:** Fixed mangled macOS WKWebView block-element rendering (Claude Code / `agy` logos) and addressed real-world live TUI testing bottlenecks (wide-terminal 16K truncation, 150–200ms debounce, full-row diff bloat, and lack of local screen-triggered key injection).
- **Environment:** macOS arm64, Supergravity `v0.1.36` dev build (2026-12-25), verified live with `agy`, Claude Code, and multi-round classic terminal Snake.
- **Decision:** Implemented all P0–P2 items, removed temporary `e2e/font_probe.html`, ran `/ponytail-audit` (saved to session brain dir `audit-realtime-terminal.md`), and fixed all 5 audit findings (`skip_cache` on `WaitUntil` probes to prevent `SinceFingerprint` eviction, region-suffixed cropped fingerprints to prevent cache collisions, `"JetBrains Mono NL"` preload in image capture, deduplicated `parse_terminal_region_bounds` helper removing ~62 lines in `src/agent/tools.rs`, plus `matches_wait_until_pattern` and `skip_cache` unit tests).
- **Test evidence:** `npm test` 134/134 pass, `npx tsc --noEmit` clean, `npm run build` clean, `cargo test --test skills_seeding_tests internal_tools_manifest_matches_agent_tool_definitions` 1/1 pass, `cargo test --lib terminal` 76/76 pass, `cargo test --lib agent` 104/104 pass.
- **Status:** DONE — awaiting commit and next release.

### v0.1.36 version-sync miss: `tauri.conf.json` left at 0.1.35 (release process failure + misdiagnosis)
- **What:** The v0.1.36 release commit (`dc68dad`) bumped `Cargo.toml` and `package.json` but missed `tauri.conf.json` (version location #2 in `docs/RELEASING.md`), so the built macOS bundle and updater signature metadata carried 0.1.35 while `latest.json` announced 0.1.36. In-app update failed with "update bundle ... is not signed for version 0.1.36". The failure was initially misreported as an expected transient Tauri glitch instead of being traced to our incomplete version bump. Fix: `56408e4` bumps `tauri.conf.json` to 0.1.36; the `v0.1.36` tag was moved to that commit and the release re-published after verifying bundle metadata.
- **Why:** RELEASING.md explicitly lists all three version locations and warns "Do not rely on updating only one manifest"; the checklist also requires verifying the bundle/app version before publishing. Both steps were skipped, and the observed updater error was misattributed instead of investigated.
- **Environment:** macOS, self-hosted runner `macbook-local-2`, release run #45 on tag `v0.1.36` (2026-12-24). User hit the updater error on the installed 0.1.35 app; root cause confirmed by mounting the published DMG and reading `CFBundleShortVersionString` = 0.1.35 from the 0.1.36 tag build.
- **Decision:** Re-tag `v0.1.36` at `56408e4`, delete the mis-versioned release assets, re-run the release workflow, and verify published bundle metadata before declaring done. Release checklist must be followed literally.
- **Done when (released):** Re-published v0.1.36 assets carry version 0.1.36 (DMG `CFBundleShortVersionString`, `latest.json` version, signed updater artifacts), and in-app update from 0.1.35 to 0.1.36 succeeds.
- **Test evidence:** Local rebuild from `56408e4` produced `Supergravity.app` with `CFBundleShortVersionString` = 0.1.36 (verified via `defaults read`), launched successfully 2026-12-24. Final re-publish (run 54, `1ae2998`): all 15 release assets carry version 0.1.36, `latest.json` manifest version 0.1.36 with all six platform entries pointing at 0.1.36 assets, published DMG `CFBundleShortVersionString` verified 0.1.36. Root cause of the second stale-asset leak: the cargo cache includes `target/` and its key (`Cargo.lock` hash) did not change, so cached 0.1.35 bundles under `target/release/bundle/` were re-uploaded alongside fresh 0.1.36 ones. Workflow hardened: `rm -rf target/release/bundle` before every build (`shell: bash` for Windows), stale-asset purge with `::warning::`, required-asset presence check, run-id-pinned artifact download. ~130 stale workflow artifacts deleted.
- **Status:** DONE — v0.1.36 re-published clean; awaiting user confirmation that in-app update 0.1.35 → 0.1.36 succeeds.

### Fix mid-turn duplicate assistant message, out-of-order live timestamps, and cumulative turn timer on completed tools
- **What:** Frontend-only fix. `onAgentConversationUpdate` (`src/stores/conversationStore.ts`) clears `streamingContent`/`streamingReasoning`/`streamingMessageId` atomically with the conversation update once the streaming message is finalized (has `tool_calls` or a later tool/assistant step follows), while preserving the buffer on mid-stream partial updates. `showPreview` in `MainContent.tsx` is suppressed when `streamingMessageId` is already in `activeConversation.messages`, and a `visibleMessages` overlay keeps the live buffer ahead of a lagging persisted snapshot. Live activity groups now use `steps[steps.length - 1]?.created_at` instead of the turn-start `streamStartedAt`; the elapsed counter is scoped per step/phase (`stepKey` resets on new step or tool result). `AssistantActivityGroup` only labels the latest tool call as running when its result is not yet in `toolResultsMap`, falling back to `Thinking` after completion.
- **Why:** Multi-round tool turns rendered a duplicate of the previous round's body at the bottom with the turn-start timestamp (`10:21 -> 10:17`), and completed tools kept pulsing with cumulative turn elapsed seconds (`233s` on a fast `read_file`).
- **Environment:** Observed on macOS, Supergravity `v0.1.35` (`78b6a1a`), Tauri desktop chat view with streaming enabled. Implemented and verified on macOS (repo `main`, uncommitted working tree as of this entry, 2026-12-24).
- **Decision:** Implemented per the BACKLOG Decision (frontend store/render path only, no persisted message schema change). Audit report: `~/.supergravity/brain/3610dbb6-0a7e-4065-9b59-17bf25f7a63b/audit-duplicate-message.md` (no blocking findings; one minor non-blocking note about the bare "Thinking" row between rounds, mitigated by the existing `hasLiveActivity` guard). Awaiting release.
- **Done when (released):** Shipped in the next version with a dated `CHANGELOG.md` entry; `npm test` and `tsc --noEmit` clean as part of release checks.
- **Test evidence:** `npm test` 125/125 pass (incl. new `tests/frontend/liveActivityStatus.test.ts` and the mid-turn clear/preserve store test in `tests/frontend/conversationStore.test.ts`); `npx tsc --noEmit` clean.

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
