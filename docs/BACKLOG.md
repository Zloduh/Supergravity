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

### Non-blocking background spinal-cord reflex for real-time TUIs
- **What:** Add a lightweight, cancellable background screen-trigger rule (e.g. via `watch_terminal` or a dedicated `arm_terminal_reflex` mode) that stays armed *between* LLM turns at 30–50 ms fast-sync cadence — automatically injecting a bounded plain-key reaction (e.g. `Ctrl+c` on runaway log flood, `x` on transient TUI banner, or a wall-avoidance turn) and waking the agent while respecting `Watch`, `Co-pilot`, `ExpectBuffer`, and `human_took_control`.
- **Why:** Controlled 3-way Stage 5 benchmarking (Human `350` vs. Frontier Cloud `225` vs. Local 35B `Qwen4` `25`, see `docs/COOP_TERMINAL_PERCEPTION_CONTROL_STUDY.md` Phase D) showed that synchronous `write_terminal` leaves the terminal unguarded during the ~5–8 s LLM thinking window; a non-blocking spinal-cord reflex bridges unpaused sub-100 ms TUIs and real-time operational guardrails.
- **Environment:** Observed on macOS arm64, Supergravity `v0.1.41` (`feat/mcp-server`), `80×36` and `122×61` Stage 5 Terminal Lab runs (`90 ms/tick`).
- **Done when:** An agent can arm a bounded background reflex that fires locally during LLM thinking, disarms automatically on the next `write_terminal` / `Watch` / human input / buffer exit, and is covered by Rust unit tests.
- **Target:** Next co-op terminal milestone.

### Context chips and multi-select "Add N to Chat"
- **What:** Show workspace context as removable chips above the composer instead of inline `@path` text, and add tree multi-select with **Add N to Chat** (deduped).
- **Why:** Deferred from the "Add to Chat" item (2026-12-30). The tree has no multi-select yet, and `@path` text plus the blue dot covered the core need.
- **Done when:** Chips can be added and removed from every entry point, multi-select adds each file once, and helper tests pass.
- **Target:** Unscheduled.

(Entry 12 and Co-op Terminal Phases 1–4 shipped in `v0.1.25`; live `btop` binary capture remains to be verified on a host with `btop` installed. Embedded native browser shipped in `v0.1.29`; Windows/Linux backend verification remains pending on those hosts.)
