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

### Implement ConPTY-based Windows pseudo-terminals for agent-spawned terminals
- **What:** Replace the Windows piped-stdio fallback in `spawn_process` (`src/terminal/mod.rs`) with a real Windows ConPTY pseudo-terminal backend for agent-spawned terminals.
- **Why:** Windows currently lacks a ConPTY implementation (only Unix has `open_unix_pty`) and falls back to piped stdio with `CREATE_NO_WINDOW`. While `CREATE_NO_WINDOW` suppresses the stray blank console window, piped stdio cannot support terminal resize, raw-mode TUI applications, or full TTY semantics. Crucially, `write_terminal` writes to PowerShell's piped stdin (PSReadLine / shell line input) rather than a ConPTY console input buffer, so injected keys never reach foreground child processes reading raw keys (e.g. Python `msvcrt.kbhit()`, `PeekNamedPipe`, or `CONIN$`).
- **Environment:** Observed on Windows 11 host (Marlin's machine), Supergravity `v0.1.28`; re-confirmed on Windows `v0.1.30` (2026-12-19 session test report, Python 3.12 TUI snake game: `stdin` reported `FILE_TYPE_PIPE`, `msvcrt.kbhit() == 0`, `PeekNamedPipe avail == 0`, `GetNumberOfConsoleInputEvents == 0` on `CONIN$`). Pipes fallback confirmed in `src/terminal/mod.rs::spawn_process`.
- **Decision:** Ship `CREATE_NO_WINDOW` now to eliminate the stray console window; keep ConPTY integration as the top-priority Windows terminal fix (requires Windows host/toolchain to implement and verify).
- **Done when:** Windows terminals spawn inside ConPTY, `write_terminal` keystrokes reach foreground raw-key child processes, resize events propagate to child processes, and interactive TUIs render without a separate console window.
- **Target:** Next Windows engineering cycle.

### Normalize Windows `cmd /C` quoting in `run_command`
- **What:** Investigate and document or normalize `cmd /C` argument quoting for `run_command` on Windows (`src/agent/mod.rs::run_shell_command`).
- **Why:** On Windows, `run_shell_command` passes `cmd_line` as a single argument to `cmd /C`, where nested quotes (`powershell -Command "..."`, `cmd /c copy "a" "b"`, `python -c "..."`) are mangled by `cmd.exe` parsing rules.
- **Environment:** Observed on Windows `v0.1.30` (2026-12-19 session test report); confirmed `Command::new("cmd").args(["/C", cmd_line])` in `src/agent/mod.rs`.
- **Decision:** Track for Windows-host testing so any quoting normalization does not break existing Windows command behavior.
- **Done when:** Windows `run_command` quoting behavior is either normalized with unit/integration tests on Windows or documented clearly in the tool guidance.
- **Target:** Unscheduled.

## Prioritized feature requests

### Hooks: PreInvocation / PostInvocation / session lifecycle events
- **What:** Add `PreInvocation` (before the model is called), `PostInvocation` (after tool calls finish), `SessionStart`, and other session lifecycle hook events to `hooks.json`.
- **Why:** The current hook runtime only ships `PreToolUse`, `PostToolUse`, and `Stop`. These additional events let hooks gate prompts, inject context, and react to session boundaries.
- **Decision:** Deferred to keep the Stop hook change focused; tracked here so the event set is not lost.
- **Done when:** The new events parse from `hooks.json`, run with the same exit-code contract, and are documented in `docs/hooks.md`.
- **Target:** Unscheduled.

### Hooks: plugin `hooks.json` ingestion (`PLUGIN_ROOT`, `PLUGIN_DATA`)
- **What:** Ingest `hooks.json` from installed plugins, exposing `PLUGIN_ROOT` (plugin directory) and `PLUGIN_DATA` (plugin persistent data directory) as environment variables to hook commands.
- **Why:** Plugins need to ship their own hooks without requiring users to copy them into `~/.supergravity/hooks.json`.
- **Decision:** Deferred; non-goal of the Stop hook change.
- **Done when:** Plugin hooks are discovered alongside user/workspace hooks and `PLUGIN_ROOT`/`PLUGIN_DATA` are populated in the hook environment.
- **Target:** Unscheduled.

### Hooks: response protocol beyond exit codes (JSON allow/deny/rewrite)
- **What:** Let hooks return a JSON object on stdout (e.g. `{"decision": "allow|deny|continue", "reason": "..."}`) instead of relying only on exit codes, enabling argument rewrites and structured feedback.
- **Why:** Exit codes are coarse; structured output enables richer hook behavior like `overwrite` of tool arguments.
- **Decision:** Deferred; the Stop hook ships with the exit-code contract only.
- **Done when:** Hook stdout is parsed as JSON when present, with exit codes as the fallback.
- **Target:** Unscheduled.

(Entry 12 and Co-op Terminal Phases 1–4 shipped in `v0.1.25`; live `btop` binary capture remains to be verified on a host with `btop` installed. Embedded native browser shipped in `v0.1.29`; Windows/Linux backend verification remains pending on those hosts.)

### Aux (side) pane: global retention — stay open until the user closes it
- **What:** The Aux Pane open/tab state should be global, not per-conversation: whatever pane is open stays open (on the same tab) when switching conversations, and stays that way until the user explicitly closes or switches it.
- **Why:** Observed by the user on macOS: switching conversations closes the side pane. Per-conversation save/restore exists (`auxPaneByConversation` in `src/stores/appStore.ts`, restored in `syncConversationContext`), but a conversation with no saved entry defaults to `{ open: false, tab: 'artifacts' }`, so the pane visibly closes on switch. User decision: replace per-conversation semantics with global retention.
- **Decision:** Global retention approved by user (conversation switch must not change pane open/tab state). Open implementation question at implementation time: whether terminals/browser tabs are conversation-scoped under the hood — if so, keeping the pane open across conversations needs a defined behavior for those tabs (e.g. keep showing the previous conversation's tab read-only, or detach). Unscheduled.
- **Done when:** Switching conversations no longer changes pane open/tab state; pane closes only via explicit user action; frontend test in `tests/frontend/` covers the switch behavior.
- **Environment:** macOS (user-reported observation). Code paths: `src/stores/appStore.ts` (`syncConversationContext`, `auxPaneByConversation`), subscription in `src/stores/conversationStore.ts`.
- **Target:** Unscheduled.

### Artifact viewer: brain dir as canonical artifact store (Stage 0–6)
- **What:** Make the Artifacts tab a real artifact viewer backed by `~/.supergravity/brain/<conv>/`. Stages: (0) PDF embed spike — prove `<embed src="data:application/pdf;base64,...">` renders in Tauri webview on macOS WKWebView and Windows WebView2; (1) backend — enrich `list_artifacts` with summary/kind/language/is_upload/is_trashed, add trash IPC (move/restore/empty), upload capture IPC, brain dir quota janitor (`max_brain_dir_mb`); (2) frontend — ArtifactList panel decoupled from workspace navigator; (3) preview pipeline — images via base64 ``, PDF via native embed (or PDF.js fallback if spike fails), code with highlight.js + line numbers, binary placeholder; (4) HTML widgets full-height + maximize-to-modal (sandbox `allow-scripts` only); (5) trash view UI with restore/empty; (6) upload capture — persist chat attachments to `brain/<conv>/uploads/` on send.
- **Why:** The Artifacts tab currently shows a flat workspace navigator instead of the backend artifact list. Non-code artifacts (plans, reports, widgets, images, PDFs, uploads) have no dedicated discovery or preview surface. Chat uploads never persist to disk.
- **Decision:** Adopt the staged plan at `.supergravity/brain/8e27c42e-fee3-4566-934c-d6384dd237ba/artifact-viewer-plan.md`. Each stage independently shippable. Stage 0 go/no-go gates PDF path. Sandbox stays `allow-scripts` only (no `allow-same-origin` — srcDoc inherits app origin).
- **Environment:** macOS WKWebView (primary dev host); Windows WebView2 unverified for PDF embed — Stage 0 spike must confirm.
- **Done when:** All stages complete, tests pass (`cargo test --test artifact_tests`, frontend tests), manual smoke: artifacts tab lists brain dir items, click previews, trash/restore/empty works, uploads appear in list, widgets full-height + maximize.
- **Target:** Next release cycle.
- **Status:** Stages 0–4 and 6 implemented (Stages 0, 1 backend; Stage 2 ArtifactList panel; Stage 3 preview pipeline for images/PDF/code/binary; Stage 4 HTML widget maximize modal; Stage 6 upload capture). Stage 5 trash UI covered by ArtifactList trash/restore/empty rows. `cargo test --test artifact_tests` 8/8 pass; `tsc --noEmit` clean. PDF embed spike (tests/spike/pdf_embed_test.html) created but not yet verified in a real Tauri webview.

### Artifact viewer: soft delete to `_trash/` bin (part of Stage 1/5)
- **What:** Delete moves artifacts to `brain/<conv>/_trash/` with a `.trashinfo` sidecar tracking original path; list hides trashed by default; trash view offers restore + empty-trash. Needs 3 Rust IPC handlers (`move_artifact_to_trash`, `restore_artifact`, `empty_trash`) + `list_artifacts` trash filter.
- **Why:** Never straight-delete user artifacts; soft delete prevents accidental data loss.
- **Decision:** Included in artifact viewer plan Stage 1 (IPC) + Stage 5 (UI).
- **Done when:** Trash/restore/empty cycle verified end-to-end; trashed items hidden by default in list.
- **Target:** Same release as artifact viewer plan.
