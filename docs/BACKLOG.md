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

### Slash commands are frontend prompt rewrites with no backend parser or tool enforcement (8 of 9 commands)
- **What:** Add a backend `parse_slash_command` (single source of truth for `/plan`, `/goal`, `/grill-me`, `/boost`, `/teamwork`/`/swarm`, `/learn`, `/schedule`, `/browser`; `/compact` already parsed backend-side), move mode instructions from the `MainContent.tsx` rewrite chain into backend system-prompt augmentation, force tool availability/enforcement per mode (`/teamwork`//`/browser` must guarantee the orchestration tool pack since their trigger words may not activate it; `/plan` forces plan-review even when the model omits `ArtifactMetadata.RequestFeedback`; `/schedule` and `/learn` verify the expected tool call happened or nudge), and add integration tests per command. Full plan: `~/.supergravity/brain/3610dbb6-0a7e-4065-9b59-17bf25f7a63b/plan-slash-command-wiring.md`; audit: same dir `audit-duplicate-message.md` § Slash Command Audit.
- **Why:** Only `/compact` is enforced (`parse_compact_command`, tested). The other 8 rely on the model obeying a frontend-injected prompt prefix: `/plan` review can be skipped, `/teamwork` may run without `invoke_subagent` in inventory (orchestration pack activates only on trigger keywords), `/learn` writes are not guaranteed to pass `check_file_boundary`, and slash detection breaks without a trailing space. Zero integration tests exist for these commands.
- **Environment:** macOS, repo `main` at `v0.1.35` (post-`a23bac1`), source inspection only — confirmed by reading `src/components/MainContent.tsx` (~lines 1102–1131), `src/agent/compaction.rs:83`, `src/agent/tools.rs:130-162`, `src/agent/mod.rs:159` (`resolve_builtin_packs`). No runtime repro performed.
- **Decision:** Approved plan (user clicked Proceed on `plan-slash-command-wiring.md`, 2026-12-24). Handoff to Antigravity CLI (`agy`) in terminal `52eb81de` for implementation; Supergravity side monitors progress and verifies afterward.
- **Done when:** Backend parser + per-mode enforcement merged with unit/integration tests for all 9 commands (`cargo test --lib agent`, `npm test`, `tsc --noEmit` green); frontend rewrite chain removed; verified by simple task smoke tests (`/plan add dark mode` shows Proceed widget, `/teamwork split this` spawns subagent, `/learn` write is boundary-gated).
- **Target:** Next release cycle.
- **Status:** DONE — shipped in v0.1.36 (`dc68dad`): backend `parse_slash_command` (`src/agent/slash.rs`) + per-mode enforcement, 8 integration tests (`cargo test --lib slash` 8/8), user smoke-tested all commands in the debug build 2026-12-24. Follow-up fix: subagent sidebar badge sync on spawn/completion.
