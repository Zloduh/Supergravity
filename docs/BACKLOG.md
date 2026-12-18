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
- **What:** Replace the Windows piped-stdio fallback in `spawn_process` with a real Windows ConPTY pseudo-terminal backend for agent-spawned terminals.
- **Why:** Windows currently lacks a ConPTY implementation (only Unix has `open_unix_pty`) and falls back to piped stdio with `CREATE_NO_WINDOW`. While `CREATE_NO_WINDOW` suppresses the stray blank console window, piped stdio cannot support terminal resize, raw-mode TUI applications, or full TTY semantics.
- **Environment:** Observed on Windows 11 host (Marlin's machine), Supergravity `v0.1.28`; pipes fallback confirmed in `spawn_process` source.
- **Decision:** Ship `CREATE_NO_WINDOW` now to eliminate the stray console window; defer full ConPTY integration as a dedicated Windows TTY task.
- **Done when:** Windows terminals spawn inside ConPTY, resize events propagate to child processes, and interactive TUIs render without a separate console window.
- **Target:** Unscheduled.

## Prioritized feature requests

(Entry 12 and Co-op Terminal Phases 1–4 shipped in `v0.1.25`; live `btop` binary capture remains to be verified on a host with `btop` installed. Embedded native browser shipped in `v0.1.29`; Windows/Linux backend verification remains pending on those hosts.)
