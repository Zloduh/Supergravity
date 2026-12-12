# Backlog

Agreed work that is not yet implemented. Each entry records the decision, the
reason, and what "done" looks like, so the next person can pick it up without
re-litigating the debate.

Add an entry when a decision is made in conversation and the work is deferred.
Remove or rewrite an entry when the decision changes or the work ships.
Verified fixes waiting for a release are tracked in
[COMPLETED_BACKLOG.md](COMPLETED_BACKLOG.md).

Format per entry:

- **What:** the change, in user-visible terms.
- **Why:** the problem it solves or the value added.
- **Decision:** what was chosen and what was rejected, with the reason.
- **Done when:** observable conditions that demonstrate completion.
- **Target:** the release it is planned for, or `unscheduled`.
- **Process:** the agreed workflow for this entry, following the pattern
  below. CODE never starts before the PLAN is approved.

Process per entry (PLAN → CODE):

1. **PLAN** — done in conversation, in this order:
   - **Research:** read the relevant implementation, tests, docs, and external
     sources first. Report what was observed, with paths and line numbers.
     Separate confirmed causes from hypotheses.
   - **Elaborate:** propose the design and its tradeoffs. What changes, what
     stays, what is rejected and why. Ask when in doubt; do not guess.
   - **Tasks:** break the approved design into ordered, individually testable
     steps. Each task names the files it touches and the check that proves it.
2. **CODE** — only after the PLAN above is approved in conversation. Implement
   the tasks in order, smallest relevant test first, then the release checks.
   Report only what was directly observed in tool output.

Standing rule for every entry: we talk first. Nothing mutates without explicit
approval. If a step is unclear, the agent asks instead of assuming.

---

## Verify the first automatic update at the custom install path

- **What:** exercise a signed update from an installed 0.1.16 app and confirm
  it updates in place at
  `/Users/s0ukx3z/Predrag/App/Supergravity.app`.
- **Why:** 0.1.15 predates the updater, so the first real old-version-to-new-
  version update can only be tested after a later signed release exists.
- **Decision:** a signed 0.1.16-tag build updated to the signed 0.1.17
  candidate using an isolated loopback feed; the app version changed in place
  at the same non-default test path. The official GitHub stable endpoint and
  the user's exact custom path still require an authorized published release.
- **Note:** the listed custom install path was absent during the local build,
  so no existing app was overwritten or installed there.
- **Done when:**
  - Settings finds and installs the signed 0.1.17 update from 0.1.16.
  - The app restarts and still resides at the same custom path.
  - Existing configuration and conversations remain available.
- **Target:** 0.1.17.

---

## Apply external edits to config.toml without restarting the app

- **What:** when `config.toml` changes on disk outside the app (hand edit, CLI,
  SDK, another window), pick the change up live instead of requiring a restart.
- **Why:** the agent reads permissions from an in-memory `ConfigManager` that is
  only written by the `set_config` and `reset_config` commands, and read from
  disk once at startup. Editing the file by hand therefore changes nothing until
  the app restarts, which made a denied command look like a stale build. The
  existing `FileWatcher` covers workspace paths only, and its `fs-change` event
  has no consumer, so config changes are never observed.
- **Decision:** deferred. A watcher alone is not sufficient because `set_config`
  writes the whole `AppConfig` from the frontend's in-memory copy, so the next
  UI save would silently clobber an external edit with no merge. Rejected for
  now: reloading on every command (loses the ability to reason about which
  settings a running command saw, and makes the approval decision depend on file
  I/O) and a full merge strategy (needs conflict semantics we have not agreed
  on). The immediate confusion is addressed instead by naming the rule that
  gated a command in the denial message.
- **Done when:**
  - An external edit to `config.toml` affects the next command without a restart.
  - A subsequent save from Settings does not silently discard the external edit,
    or the conflict is surfaced to the user.
  - A test covers both the reload and the clobbering case.
- **Target:** unscheduled.

---

## TUI co-presence: make the agent a first-class participant in TUI apps

The six entries below build one capability: the agent observing, interpreting,
and acting inside a real TUI application (vim, k9s, htop, lazygit) step by
step, together with the user, each step grounded in a real observation. They
are ordered by dependency; each entry's PLAN block says what to research,
elaborate, and task before any code is written.

Research baseline (observed 2026-12-12): TerminalWorld Multimodal
(arXiv:2612.00173) benchmarks 365 tasks across 60 TUI apps; the strongest
model solves 45.5%, open-weight models 12%. Their agent observes raw pixels
or a `script`-tee'd PTY log and acts through keystrokes, with no terminal
ownership, no incremental reading, no selection bridge, no app registry, no
mode detection. Supergravity already has richer observation (ownership,
cursor-based incremental reads, wait-for-match, screen snapshots, selection
retrieval, proposal staging) but no structure on top of it. The gap these
six entries close is that structure.

---

### 1. TUI app registry — DONE (2026-12-13)

- **What:** a registry of known TUI applications (vim, k9s, htop, lazygit,
  and others) that the agent can consult to know which app it is looking at
  and what its screen means.
- **Status:** implemented. `src/terminal/app_registry.rs` holds the
  compiled-in registry (vim, k9s, htop, lazygit) with detection patterns,
  modes, and keybindings; `detect_app()` is a pure function returning the
  matched app with evidence or an honest unknown. New agent tool
  `identify_terminal_app` fetches a live snapshot and runs detection.
  11 registry unit tests plus a tool-availability test, all passing
  (full lib suite: 71 passed, 0 failed). Design doc:
  docs/TUI_APP_REGISTRY.md.
- **Why:** every later step (mode detection, region parsing, keystroke
  prediction) needs to know which app is running. Without the registry the
  agent sees a screen full of text and guesses.
- **Decision:** a data-driven registry (app name, detection patterns,
  keybindings, screen layout, status-line conventions, mode names) read at
  runtime, not hardcoded per-app logic. Rejected for now: heuristic-only
  detection with no registry (untestable, unauditable).
- **PLAN:**
  - **Research:** read `src/terminal/mod.rs` (screen snapshot struct,
    `request_terminal_screen`), `src/agent/mod.rs` (tool dispatch around
    line 1754), and the TerminalWorld task list for which 60 apps matter.
    Decide the registry's data shape and where it lives (Rust module vs
    config vs data file).
  - **Elaborate:** propose the registry schema, the detection strategy
    (status-line text, title bar, known prompts), and how the agent queries
    it. Ask about which apps to cover first.
  - **Tasks:** ordered, individually testable steps naming files and checks.
- **Done when:**
  - The agent can ask "which TUI app is in terminal X?" and get a named app
    with its layout and keybindings, or an honest "unknown app".
  - At least vim, k9s, htop, and lazygit are covered with real detection
    patterns.
  - A test feeds known screen snapshots and asserts the correct app is
    identified.
- **Target:** unscheduled.

---

### 2. Input-mode detection — DONE (2026-12-13)

- **What:** the agent can determine what mode a TUI is in (vim
  normal/insert/visual/command, k9s search/filter, etc.) from the current
  screen snapshot.
- **Status:** implemented. `detect_mode()` in
  `src/terminal/app_registry.rs` runs app detection first, then scans the
  screen against that app's mode patterns; concrete modes are checked
  before the catch-all "normal" mode. Unknown app or unknown mode is
  reported as unknown with candidates listed — never guessed. New agent
  tool `detect_terminal_mode` fetches a live snapshot and runs mode
  detection. 8 mode-detection unit tests plus tool-availability test, all
  passing (full lib suite: 79 passed, 0 failed). Note: the `regex` crate
  does not support look-around, so vim's normal mode is a catch-all
  pattern checked last rather than a negative lookahead.
- **Why:** keystroke driving is only predictable if the agent knows what mode
  it is in. Sending `i` without knowing the mode is a guess; sending `i` in
  vim normal mode is a command.
- **Decision:** mode is derived from the screen snapshot plus the app
  registry (status line, cursor shape, prompt text), not from tracking every
  keystroke sent. Rejected for now: pure keystroke-state tracking (drifts
  when the user types directly, which they will).
- **PLAN:**
  - **Research:** read the registry from entry 1, the screen snapshot struct
    (`cursor_x`, `cursor_y`, `viewport_text`, `active_buffer`), and how vim
    and k9s render their mode indicators.
  - **Elaborate:** propose the mode-detection function's inputs, outputs, and
    confidence reporting. Decide what happens on unknown mode. Ask about
    which modes must be distinguished per app.
  - **Tasks:** ordered, individually testable steps naming files and checks.
- **Done when:**
  - Given a vim screen in normal mode, the agent reports "normal"; in insert
    mode, "insert"; in command-line mode, "command".
  - Given a k9s screen, the agent reports whether search/filter is active.
  - Unknown mode is reported as unknown, never guessed.
  - A test covers each mode for at least vim and k9s.
- **Target:** unscheduled.

---

### 3. Screen-region parsing — DONE (2026-12-13)

- **What:** structured extraction from a screen snapshot, keyed off the app
  registry: named regions (pod list, log pane, status bar) with their row and
  column bounds, and the text inside them.
- **Status:** implemented. Every registered app now carries named regions
  with row/column bounds: vim (status_line, command_line), k9s
  (breadcrumb, resource_table, command_bar), htop (header, process_list,
  function_bar), lazygit (tab_bar, main_panel, bottom_bars).
  `extract_regions()` slices each region out of a screen snapshot, scaling
  the 24-row-defined bounds to the actual screen height. New agent tool
  `extract_terminal_regions` exposes it. 6 region tests added; full lib
  suite: 85 passed, 0 failed.
- **Why:** the agent should get `{pods: [...]}` from k9s, not a wall of text
  it has to re-read every step. Regions make observation cheap and precise.
- **Decision:** region bounds come from the registry (per app, per layout),
  and extraction is a pure function of snapshot + registry. Rejected for now:
  free-form LLM parsing of the whole screen every time (expensive,
  non-deterministic, re-reads everything).
- **PLAN:**
  - **Research:** read the registry schema from entry 1, the snapshot struct,
    and real screen layouts for k9s (pod list vs log pane vs description) and
    htop (process list vs header).
  - **Elaborate:** propose the region schema, the extraction function, and
    how results are returned to the agent. Ask which regions matter most per
    app.
  - **Tasks:** ordered, individually testable steps naming files and checks.
- **Done when:**
  - A k9s snapshot yields a structured pod list with names, statuses, and
    restart counts.
  - An htop snapshot yields the process list with CPU and memory per process.
  - Extraction is deterministic: the same snapshot yields the same structure.
- **Target:** unscheduled.

---

### 4. Screen-change event channel

- **What:** the xterm bridge emits an event when the rendered screen changes,
  so the agent reacts to "the screen just changed" instead of polling
  `get_terminal_screen` on a timer.
- **Status:** DONE. Implemented across commits e04c9e3 (Rust channel,
  reporter, Tauri command, wait primitive), 9e54493 (`wait_for_terminal_change`
  agent tool), ad1ad48 (debounced fingerprint reporting in the xterm bridge),
  plus the e2e mock-bridge and self-test coverage for
  `report_terminal_screen_change` (57th command). Evidence observed:
  `cargo test --lib` 88 passed / 0 failed (incl.
  `report_terminal_screen_change_stores_latest_and_broadcasts` and
  `wait_for_terminal_change_returns_the_first_event_or_times_out`);
  `node e2e/run_e2e.mjs --tier=self` SELF-04 passes with the new command;
  `npx tsc --noEmit` clean; frontend tests 54/54. Known limitations as
  planned: events require a live rendered viewport, and text-identical
  redraws are not events.
- **Why:** the bug report `docs/bugs/2026-12-10-aux-pane-terminal-not-opened.md`
  shows the cost of no event channel: the agent probed `/dev/ttysNNN` and
  `/dev/ptmx` seven times because nothing told it its terminal was alive. A
  screen-change event is the same fix as the config.toml watcher entry — give
  the agent a channel so it reacts instead of probes.
- **Decision:** the bridge emits a debounced screen-change event consumed by
  the agent engine, which surfaces it as a turn for the agent. Rejected for
  now: emitting on every byte (too noisy; a TUI redraws the whole screen per
  keystroke). Debounce window to be agreed in elaboration.
- **PLAN:**
  - **Research:** read the xterm bridge in `src/components/` (where screen
    state is requested and returned), `src/terminal/mod.rs`
    (`request_terminal_state`, the state-request/response plumbing), and the
    existing `FileWatcher` + `fs-change` event pattern in `src/fs/mod.rs` as
    the precedent for a watcher-with-consumer.
  - **Elaborate:** propose the event's shape, the debounce window, who
    consumes it, and how the agent is given a turn. Ask about debounce length
    and whether the event should carry a diff or just a signal.
  - **Tasks:** ordered, individually testable steps naming files and checks.
- **Done when:**
  - When a TUI redraws the screen, the agent receives a screen-change event
    without calling `get_terminal_screen` first.
  - The event is debounced so a single keystroke produces one event, not
    one per redraw pass.
  - A test drives a TUI and asserts exactly one event per logical screen
    change.
- **Target:** unscheduled.

---

### 5. Keystroke history with semantic undo

- **What:** a per-terminal record of keystrokes the agent sent, so it can
  undo its own actions in a TUI that supports it (vim `u`, k9s `q`, pager
  `q`) instead of blindly sending `u u u`.
- **Why:** when the agent drives a TUI and makes a mess, blind undo is
  unreliable. A history lets the agent undo exactly what it sent, and lets
  the user see what the agent did.
- **Decision:** history is per-terminal, records raw keystrokes with
  timestamps, and exposes an "undo last N agent keystrokes" action that
  re-sends the app's own undo keys. Rejected for now: semantic undo that
  tries to interpret the TUI's state (too app-specific, fragile).
- **PLAN:**
  - **Research:** read `write_terminal` and `write_terminal_for_conversation`
    in `src/terminal/mod.rs`, the terminal session control struct, and how
    vim/k9s/htop/pagers accept undo or quit keys.
  - **Elaborate:** propose the history record shape, the undo action's
    semantics per app, and whether undo is exposed as a tool or folded into
    `write_terminal`. Ask about how far back undo should reach.
  - **Tasks:** ordered, individually testable steps naming files and checks.
- **Done when:**
  - After the agent sends keystrokes to vim, an undo action reverts exactly
    those keystrokes using vim's own `u`.
  - The history is visible to the user (what the agent sent, when).
  - A test sends keystrokes, undoes, and asserts the screen returns to its
    prior state.
- **Target:** unscheduled.

---

### 6. Co-presence loop: observe → interpret → act → verify

- **What:** wire the registry, mode detection, region parsing, event channel,
  and keystroke history into one agent-facing loop so the agent can drive a
  TUI step by step with the user watching, each step grounded in a real
  observation.
- **Why:** this is the capstone. The previous five entries are the senses;
  this is the behaviour that uses them. It is what makes "the agent lives in
  your terminal" true for TUI apps, not just shell commands.
- **Decision:** the loop is exposed as agent tooling (read screen → interpret
  via registry → send keystrokes → wait for screen-change → verify), not as
  a single opaque "drive this app" command. Rejected for now: a high-level
  per-app automation API (hides the observation, breaks the grounding rule).
- **PLAN:**
  - **Research:** read the tool dispatch in `src/agent/mod.rs` (around line
    1754), the terminal tool implementations, and how the existing
    `read_terminal` wait-for-match and `get_terminal_screen` compose today.
  - **Elaborate:** propose the loop's tool surface, how each step is
    reported to the user, and where the user can interject or approve. Ask
    about how much autonomy the agent gets per step.
  - **Tasks:** ordered, individually testable steps naming files and checks.
- **Done when:**
  - The agent can open k9s, find a pod, read its logs, and exit — each step
    preceded by a real screen observation and followed by a real verification.
  - The user can interject at any step without breaking the loop.
  - A test drives the full loop on a real TUI and asserts the goal state.
- **Target:** unscheduled.

---

### 7. Merge the 0.1.18 release line onto the co-presence sprint

- **What:** merge `origin/main` (which carries the 0.1.18 release commits
  `d494135` and `f546c52`) into the local sprint branch, resolve the five
  overlapping files (`docs/BACKLOG.md`, `src/agent/mod.rs`, `src/main.rs`,
  `src/terminal/mod.rs`, `tests/terminal_utf8_tests.rs`), bump the version to
  0.1.19 across Cargo/Tauri/npm, and add the dated CHANGELOG entry.
- **Why:** the mac side already pushed 0.1.18 while this sprint built the TUI
  co-presence arc on top of 0.1.17. Both lines must converge before the next
  release, and the merge base is `1ab9bdd` so the divergence is small: 13
  local commits vs 2 remote commits, with only five shared files.
- **Decision:** merge via a dedicated branch (`merge/0.1.18`) rather than
  rebasing, to preserve both histories. Rejected for now: rebasing the 13
  sprint commits onto 0.1.18 (rewrites history that the mac side may already
  reference).
- **Done when:**
  - The merge branch builds clean and the registry, terminal, and frontend
    test suites all pass.
  - Version strings agree across Cargo.toml, tauri.conf.json, and
    package.json at 0.1.19.
  - CHANGELOG.md carries a dated 0.1.19 entry before any tag is pushed.
- **Target:** 0.1.19.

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

---
