# Backlog

Agreed work that is not yet implemented. Verified work waiting for release is
tracked in [COMPLETED_BACKLOG.md](COMPLETED_BACKLOG.md).

Entries whose behavior depends on the machine (terminal rendering, OS
services, installed tools) must carry an **Environment:** line recording the
OS, tool versions, and where the observation was made. One machine's
observation is not a universal claim; see entry 10 for why.

## Prioritized bugs

1. **B4 — Triage the unresolved AI vision regression.** The top-level
   `architecture.input_modalities` detection issue was fixed in `9a7ce74` and
   shipped in v0.1.17. A separate vision regression is still mentioned in the
   release notes but has no current reproduction. Do not change image handling
   speculatively.
   - **Next:** obtain app version, provider/model, image/input, expected result,
     actual result, and repeatable steps.
   - **Target:** unscheduled, blocked on a reproducible report.

2. **B5 — Vision capability detection misses flat model payloads (Splash).**
   Implemented 2026-06-30; tracked in
   [COMPLETED_BACKLOG.md](COMPLETED_BACKLOG.md) pending release.

## Prioritized feature requests

### 12. TUI registry: from a glued shelf to a living notebook (big story)

- **Environment:** the registry is `src/terminal/app_registry.rs`, a
  hardcoded list baked into the app. Observed 2026-12-12: k9s 0.51.0 and
  btop both returned "unknown" on real screens; htop/lazygit are listed but
  unused.
- **What:** refactor the TUI registry so it is no longer a fixed list glued
  into the program. Three pieces, to be elaborated as their own story:
  1. **Living notebook:** the registry becomes data the agent can add to,
     change, and remove from on the fly — not code only a release can touch.
  2. **Self-taught entries:** when the user opens a program the notebook has
     no page for and names it, the agent fetches info about it online, writes
     a new page (how to spot it, what the keys do, where things sit on screen),
     and is ready. Unknown becomes known, once.
  3. **Eyes:** when the user can't name what's on screen, the agent looks at
     it and recognizes it, the way a person would — no page required. This
     depends on the screen-capture color gap below being fixed first.
- **Why:** today a program missing from the list is a dead end — the agent
  just says "unknown" and can't help. The list also rots (k9s patterns no
  longer match) and can't be fixed or extended without a release. The user
  doesn't use htop or lazygit, so half the list is dead weight.
- **Decision:** agreed direction 2026-12-12; recorded as a big story to be
  broken down and elaborated later, not scheduled. The existing hardcoded
  entries stay working until the replacement exists.
- **Related:** entry 9 (live-testing the registry apps) folds into this once
  the refactor lands; the screen-capture color gap is a prerequisite for the
  "eyes" piece.
- **Target:** unscheduled, big story — elaborate before committing to scope.

No other unimplemented feature requests remain from the reviewed queue. The
six features from this sprint are implemented and verified in the working
tree; they are waiting for user testing and release sign-off in
[COMPLETED_BACKLOG.md](COMPLETED_BACKLOG.md).

## Deferred work from the TUI co-presence sprint

These entries were agreed during the co-presence sprint and are not yet
implemented. The six sprint features themselves are verified and queued in
[COMPLETED_BACKLOG.md](COMPLETED_BACKLOG.md).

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
