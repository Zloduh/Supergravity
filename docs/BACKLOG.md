# Backlog

Agreed work that is not yet implemented. Verified work waiting for release is
tracked in [COMPLETED_BACKLOG.md](COMPLETED_BACKLOG.md).

## Prioritized bugs

1. **B4 — Triage the unresolved AI vision regression.** The top-level
   `architecture.input_modalities` detection issue was fixed in `9a7ce74` and
   shipped in v0.1.17. A separate vision regression is still mentioned in the
   release notes but has no current reproduction. Do not change image handling
   speculatively.
   - **Next:** obtain app version, provider/model, image/input, expected result,
     actual result, and repeatable steps.
   - **Target:** unscheduled, blocked on a reproducible report.

## Prioritized feature requests

No unimplemented feature requests remain from the reviewed queue. The six
features from this sprint are implemented and verified in the working tree;
they are waiting for user testing and release sign-off in
[COMPLETED_BACKLOG.md](COMPLETED_BACKLOG.md).

## Deferred work from the TUI co-presence sprint

These entries were agreed during the co-presence sprint and are not yet
implemented. The six sprint features themselves are verified and queued in
[COMPLETED_BACKLOG.md](COMPLETED_BACKLOG.md).

---

### 8. Headless daemon mode for the terminal bridge

- **What:** a persistent headless process mode where the app stays alive
  without a window, so the terminal-state bridge (screen snapshots, change
  events, selection) can serve agents from a background process.
- **Why:** today `supergravity run <prompt>` is one-shot and the Aux Pane
  terminal bridge needs the Tauri frontend. A headless daemon would let the
  co-presence tools work against long-lived terminal sessions without a
  visible window, and would make the detached-launch workflow (which the
  sprint used) a supported mode instead of a `setsid` workaround.
- **Decision:** deferred. Raised during the sprint's detached-restart
  workflow; the one-shot `run` mode was accepted as sufficient for now.
  Rejected for now: building it before the 0.1.19 merge lands, since the
  merge already touches the same terminal plumbing.
- **Done when:**
  - A documented flag starts the app headless and keeps it alive.
  - Terminal-state requests (screen, selection, change-wait) succeed against
    a headless process with live terminals.
  - A test covers the headless lifecycle.
- **Target:** unscheduled.

---

### 9. Live-test htop and the remaining registry apps

- **What:** run the co-presence live test against htop (the sprint's named
  target), and once available k9s and lazygit, on real rendered screens.
- **Why:** the live test so far covered vim only. htop is not installed on
  the test machine (CachyOS; `which htop` fails and `sudo` needs a password
  the agent does not have), so its detection patterns, header/process-list/
  function-bar regions, and search/setup modes have only unit-test coverage.
- **Decision:** deferred until htop can be installed (user supplies sudo) or
  the test machine changes. The vim live test already exercised the shared
  detection, mode, region, and change-wait machinery, so the risk is limited
  to htop-specific patterns.
- **Done when:**
  - htop runs in the Aux Pane terminal and `identify_terminal_app` reports
    htop with function-bar evidence.
  - `extract_terminal_regions` returns header, process_list, and
    function_bar with real content on a 60+ row terminal.
  - k9s and lazygit get the same pass when installed.
- **Target:** unscheduled.

---

### 10. Vim insert-mode detection needs `showmode`

- **What:** make vim insert-mode detection work on default vim configs, or
  document that it requires `:set showmode`.
- **Why:** the live test typed `:i` into vim and mode detection still
  reported `normal`: default vim does not render `-- INSERT --` in the
  status line, so the insert-mode pattern has nothing to match. The bridge
  and detection are correct; the gap is vim's default rendering.
- **Decision:** deferred. Two options were considered: (a) the co-presence
  loop sets `showmode` when it drives vim, or (b) detection falls back to
  cursor-shape or keystroke-echo evidence. (a) is cheaper and keeps detection
  a pure function of the screen; it is preferred once entry 6 (the loop) is
  built, since the loop owns vim-driving.
- **Done when:**
  - Driving vim into insert mode through the co-presence tools yields mode
    `insert` from `detect_terminal_mode`, with or without a test that sets
    `showmode` first.
- **Target:** unscheduled.
