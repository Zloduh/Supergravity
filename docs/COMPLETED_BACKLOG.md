# Completed backlog work

This is the engineering queue for verified fixes and features that are waiting
for a release. The versioned `CHANGELOG.md` and published GitHub Release are the
permanent records after publication.

All items through v0.1.40 have been released.

## Waiting for release

### `@` picker finds nested workspace files
- **Change:** The picker loads one recursive `listDir` (honors `ignored_patterns`), ranks by basename via `rankWorkspaceFiles` (`src/utils/chatContext.ts`), and supports ↑/↓, Enter/Tab and Esc.
- **Evidence:** `tests/frontend/chatContext.test.ts`; Verified by the user in a macOS dev build (2026-12-30): `@MainCon` inserts `src/components/MainContent.tsx`.
- **Target:** Next release.

### Drag and drop into the composer
- **Change:** Tree rows set `application/x-supergravity-path`, and a tree drop adds `@path`. The main window sets `dragDropEnabled: false` so HTML5 drops reach the page on macOS/Windows; `tauri.linux.conf.json` keeps the native handler on Linux. Removed the duplicate `tauri://drag-drop` forwarder in `src/main.rs`. Stray drops outside drop targets are blocked so the webview no longer opens the file.
- **Evidence:** `tests/frontend/composerTreeDrop.test.ts`; Verified by the user in a macOS dev build (2026-12-30): Finder → composer attaches, tree → composer adds `@path`, tree → folder still moves, drops elsewhere do nothing. Linux and Windows not verified.
- **Target:** Next release.

### Workspace tree keeps expanded folders during chat updates
- **Change:** `WorkspaceFileTree` holds `onError` in a ref so `loadDirectory` is stable and the root-reset effect runs only on a root change; `ArtifactPane` passes `setPaneError` directly.
- **Evidence:** `tests/frontend/workspaceFileTreeReset.test.ts`; Verified by the user in a macOS dev build (2026-12-30): folders stay open while a reply streams.
- **Target:** Next release.

### "Add to Chat" from the workspace tree
- **Change:** A hover icon and a right-click **Add to Chat / Remove from Chat** item toggle `@path` in the composer draft; a blue dot marks files mentioned in the draft. The context menu renders through a portal so it is no longer hidden.
- **Evidence:** `toggleMention` / `isMentioned` tests in `tests/frontend/chatContext.test.ts`; Verified by the user in a macOS dev build (2026-12-30). Chips and multi-select are deferred to `BACKLOG.md`.
- **Target:** Next release.

### Terminals survive a page reload
- **Change:** New `get_terminal_output` command; app startup calls `fetchTerminals`, which reattaches running PTYs and replays their saved output (last 250 KB). The right pane's open state and tab persist in `sessionStorage`. `.taurignore` stops frontend edits from restarting the dev app.
- **Evidence:** `tests/frontend/terminalReattach.test.ts`, `tests/frontend/auxPanePersist.test.ts`, `cargo check`; Verified by the user in a macOS dev build (2026-12-30): terminal tab returns after **Reload**; dev log showed 0 app restarts after a `.ts` change.
- **Target:** Next release.

### Live MCP dogfooding fixes (`MCP-1`, `MCP-2`, `MCP-4`, `MCP-5`, `MCP-6`)
- **Change:**
  - `MCP-5`: `write_terminal` now fetches and returns the caller's requested `IncludeScreen` / `SinceFingerprint` / `Find` snapshot on `trigger_timeout` (including when `ForbidScreen` withholds `OnTimeout`) instead of returning the 1×2 cropped `Until:` probe snapshot.
  - `MCP-2`: Added optional `Find` locator support to `write_terminal` (with `IncludeScreen: true`), updating `tool_defs.rs` and `resources/builtin-skills/internal-tools/SKILL.md`.
  - `MCP-1`: Lowered `detectHighlightedRows` uniform canvas-background filter in `src/terminal/screenSnapshot.ts` to 25% of non-empty rows (filtering two-tone checkerboard/pane truecolor canvases) and suppressed unchanged `highlighted_rows` on `SinceFingerprint` diffs.
  - `MCP-4`: Fixed `attach_terminal_image_block` in `src/mcp/server.rs` to read `"path"` (the field returned by `capture_terminal_image`) in addition to `"file_path"`, restoring native MCP `{ "type": "image", "mimeType": "image/png" }` blocks on the wire.
  - `MCP-6`: Tightened `MAX_CHANGED_CELL_RUNS` from `128` to `48` and switched `highlighted_rows` diffing to per-row filtering in `src/terminal/screenSnapshot.ts` so simultaneous popup + HUD-swap diffs stay compact (~2–3 KB) instead of spilling past client inline tool-output limits.
  - `MCP-7`: `write_terminal` now attaches the caller's requested `IncludeScreen` / `SinceFingerprint` / `Find` snapshot on `precondition_failed` (`RequireScreen` / `ForbidScreen` refusal) so modal recovery takes 1 turn instead of 2; added a 1-shot guarded reflex JSON template to `coop-terminal` and `terminal-lab` skills.
- **Evidence:** `cargo test --lib` (255/255 incl. `write_terminal_trigger_timeout_uses_caller_screen_options_and_find`), `cargo test --test skills_seeding_tests` (3/3), `cargo test --test mcp_host_server_tests` (3/3), `npm run test` (157/157 incl. checkerboard, per-row `highlighted_rows` diff, and 48-run `changed_cells` cap tests), `tsc --noEmit`, `npm run build`, plus live Stage 4→5 MCP re-test (`seed 42`, `tag=agy-mcp-s4-v2`: **Score 350, 0 deaths, 0 findings — clean run**) and Stage 5 from tick 0 (`quiz 1/1` at `9.8 s`, native MCP image block verified live).
- **Target:** `feat/mcp-server`.

### `write_terminal` `OnTimeout` cleanup keys and `\xHH` escapes in `Data`
- **Change:** Optional `OnTimeout` (up to 16 plain keys) is sent only when `WaitUntil` or an inline `Until:` times out, replacing the skipped remaining keys. `Data` decodes `\xHH` for ASCII `00`-`7F`; invalid or non-ASCII forms pass through unchanged.
- **Evidence:** Unit tests in `src/terminal/tests.rs` (OnTimeout keys, decoder cases incl. `\x+1`, `\xZZ`, `\xC3`, `\\x1b`); live terminal-lab snake runs on the dev build used `OnTimeout: ["p"]` to re-pause after timeouts.
- **Target:** `v0.1.41`.

### `write_terminal` `RequireScreen` / `ForbidScreen` screen guards
- **Change:** A call can require or forbid a regex on the current screen (optional row/col bounds). On mismatch nothing is sent and the status is `precondition_failed`; it fails closed when the screen can't be read or the read is truncated. `ForbidScreen` is re-checked before `OnTimeout` keys go out.
- **Evidence:** Unit tests for `screen_guard_mismatch` and zero-byte fail-closed refusal; live check on the dev build (2026-12-29): `RequireScreen PAUSED` sent 2 bytes (both keys reached the game), `RequireScreen NOT_ON_SCREEN` and `ForbidScreen PAUSED` returned `precondition_failed` with 0 bytes. Audit findings 1, 2, 3, 5 fixed; manifest test passes.
- **Target:** `v0.1.41`.

### Workspace Files no longer jumps to the Artifacts tab
- **Change:** `setActiveArtifact(artifact, targetTab?)` stays on `files` when already there; chat artifact cards, plan review and Settings pass `'artifacts'`, Command Palette passes `'files'`.
- **Evidence:** 3 new tests in `tests/frontend/appStore.test.ts`; frontend suite 147/147.
- **Target:** `v0.1.41`.

### `SUPERGRAVITY_MODEL` in terminals
- **Change:** Terminals spawned by `open_terminal` and by the Terminal tab get `SUPERGRAVITY_MODEL` = the conversation's model, falling back to the default model, then the active provider's first model. One shared `AgentEngine::terminal_env` serves both spawn paths.
- **Evidence:** `spawn_terminal_with_env_exposes_supergravity_model` and `pick_model` unit tests; live check on the dev build (2026-12-29): a Terminal-tab shell printed `[unsloth/Qwen4-35B-A3B-GGUF:UD-Q4_K_M]`, and the spawn log showed the same value.
- **Target:** `v0.1.41`.

### Retry a failed prompt + Up-arrow prompt recall
- **Change:** A **Retry** button (on hover, next to Copy) on the last prompt when no reply came back; it resends text and images without a duplicate prompt. The assistant-side Retry now goes through the same `retryLastPrompt`, so it no longer duplicates the prompt either. The backend drops the already-saved copy (`drop_retried_prompt`) only when the last saved user message matches. Composer ↑/↓ cycles the conversation's earlier prompts, restores the draft, never while the slash picker is open, and resets on chat switch.
- **Evidence:** `promptHistory.test.ts` (3), `retryLastPrompt` store tests (3, incl. `retry: true` reaching `start_agent_task`), `drop_retried_prompt` Rust test; live checks on the dev build (2026-12-29): ↑ recall, Retry on a failed prompt (prompt shown once), Retry under a reply. Audit: 1 fixed (history reset on chat switch), 1 known issue, 1 test added.
- **Target:** `v0.1.41`.

### Artifact viewer: PDF preview verified
- **Change:** Stages 0–4 and 6 shipped earlier; the remaining open check was PDF preview in a real Tauri webview.
- **Evidence:** PDF preview renders in the dev build on macOS (2026-12-29); `artifact_tests` 8/8.
- **Target:** `v0.1.41`.

### Terminal vision capture auto-trim and 1288x952 OCR floor cap
- **Change:** Auto-trim blank trailing margins on uncropped `capture_terminal_image` snapshots while preserving true 0-based rulers, and lower the capture cap from `2400×1800` (`8×18` / `13px`) to `1288×952` (`7×15` / `11px`, 28px-patch aligned) based on empirical `k9s` resolution sweep benchmarking.
- **Evidence:** `terminalScreenSnapshot.test.ts` (`153/153` frontend tests pass), `npx tsc --noEmit`, `npm run build`.
- **Target:** `v0.1.41`.
