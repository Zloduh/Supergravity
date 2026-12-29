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

(Entry 12 and Co-op Terminal Phases 1–4 shipped in `v0.1.25`; live `btop` binary capture remains to be verified on a host with `btop` installed. Embedded native browser shipped in `v0.1.29`; Windows/Linux backend verification remains pending on those hosts.)

### Artifact viewer: brain dir as canonical artifact store (Stage 0–6)
- **What:** Make the Artifacts tab a real artifact viewer backed by `~/.supergravity/brain/<conv>/`. Stages: (0) PDF embed spike — prove `<embed src="data:application/pdf;base64,...">` renders in Tauri webview on macOS WKWebView and Windows WebView2; (1) backend — enrich `list_artifacts` with summary/kind/language/is_upload/is_trashed, add trash IPC (move/restore/empty), upload capture IPC, brain dir quota janitor (`max_brain_dir_mb`); (2) frontend — ArtifactList panel decoupled from workspace navigator; (3) preview pipeline — images via base64 ``, PDF via native embed (or PDF.js fallback if spike fails), code with highlight.js + line numbers, binary placeholder; (4) HTML widgets full-height + maximize-to-modal (sandbox `allow-scripts` only); (5) trash view UI with restore/empty; (6) upload capture — persist chat attachments to `brain/<conv>/uploads/` on send.
- **Why:** The Artifacts tab currently shows a flat workspace navigator instead of the backend artifact list. Non-code artifacts (plans, reports, widgets, images, PDFs, uploads) have no dedicated discovery or preview surface. Chat uploads never persist to disk.
- **Decision:** Adopt the staged plan at `.supergravity/brain/8e27c42e-fee3-4566-934c-d6384dd237ba/artifact-viewer-plan.md`. Each stage independently shippable. Stage 0 go/no-go gates PDF path. Sandbox stays `allow-scripts` only (no `allow-same-origin` — srcDoc inherits app origin).
- **Environment:** macOS WKWebView (primary dev host); Windows WebView2 unverified for PDF embed — Stage 0 spike must confirm.
- **Done when:** All stages complete, tests pass (`cargo test --test artifact_tests`, frontend tests), manual smoke: artifacts tab lists brain dir items, click previews, trash/restore/empty works, uploads appear in list, widgets full-height + maximize.
- **Target:** Next release cycle.
- **Status:** Stages 0–4 and 6 implemented (Stages 0, 1 backend; Stage 2 ArtifactList panel; Stage 3 preview pipeline for images/PDF/code/binary; Stage 4 HTML widget maximize modal; Stage 6 upload capture). Stage 5 trash UI covered by ArtifactList trash/restore/empty rows. `cargo test --test artifact_tests` 8/8 pass; `tsc --noEmit` clean. PDF embed spike (tests/spike/pdf_embed_test.html) created but not yet verified in a real Tauri webview.

### Resend a failed prompt: Retry next to Copy + Up-arrow prompt recall
- **What:** (A) Show a **Retry** button next to **Copy** on the user's last prompt when the turn failed (last message, not streaming, store `error` set or no assistant reply after it). Retry resends the same text/images/`referencedConversations` via a new store action `retryLastPrompt` without appending a duplicate user message; route the existing assistant-side `regenerateLastResponse` through it. (B) Shell-style composer history: ArrowUp/ArrowDown cycle the current conversation's previous user prompts (text only), restoring the in-progress draft when stepping past the newest; recall only fills the composer, Enter sends. Logic in pure helper `src/utils/promptHistory.ts`.
- **Why:** When `startAgentTask` fails (`src/stores/conversationStore.ts` catch in `sendMessage`), no assistant message is added, so the existing Retry (gated on `isLastAssistant && !isStreaming`, `src/components/MainContent.tsx:~1572`) never renders — no way to resend. The existing Retry also duplicates the prompt in the transcript (`regenerateLastResponse` calls `sendMessage`, which appends a new optimistic user message) and drops `referencedConversations`. Composer ArrowUp currently only drives the slash picker (`MainContent.tsx:2076`).
- **Decision:** Proposed, pending approval: (1) Retry only the last failed prompt, not arbitrary earlier messages (that needs conversation truncation); (2) also fix the duplicate on the existing assistant Retry; (3) ArrowUp recalls when the composer is empty or the caret is on the first line, never while the slash picker is open. Unverified: whether backend `start_agent_task` persists the user message before failing (if yes, add a `retry: bool` IPC flag + Rust test) and how mid-stream failures surface — investigate read-only first. Plan: brain `plan.md` for conversation b45871d8.
- **Done when:** A failed send shows Retry next to Copy on the prompt and one press resends with no duplicate message (UI and persisted history); ArrowUp/ArrowDown cycle prior prompts and restore the draft; slash-picker navigation unchanged; tests in `tests/frontend/conversationStore.test.ts` and new `tests/frontend/promptHistory.test.ts` pass; manual check (forced failure via bad provider URL) confirmed by user.
- **Target:** Next patch release after decisions are approved.
- **Status:** Open — awaiting decisions 1–3.
