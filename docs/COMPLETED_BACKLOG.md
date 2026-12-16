# Completed backlog work

This is the engineering queue for verified fixes and features that are waiting
for a release. The versioned `CHANGELOG.md` and published GitHub Release are the
permanent records after publication.

## Pending release

### B8 — `--screenshot` platform truthfulness & unused `thiserror` cleanup

Implemented 2026-12-17 on branch `feat/tui-registry-living-notebook`; pending
release.

- **What:** `--screenshot <out.png>` was advertised unconditionally in CLI help
  but silently wrote nothing and exited `0` on macOS and Windows (and on Linux
  capture/write errors), and `Cargo.toml` carried an unused `thiserror` crate.
- **Fix:**
  - `src/main.rs`: updated CLI help to qualify `--screenshot <out.png>` as
    `(Linux only)`, made bare `--screenshot` without a path exit `2` with an
    explicit usage error, made non-Linux targets fail fast before launching
    Tauri with exit `1` naming `std::env::consts::OS` and writing no files,
    checked all Linux WebKitGTK snapshot/file-write errors with non-zero exit
    `1`, and eliminated the `unused variable: window` compiler warning.
  - `Cargo.toml`: removed the unused `thiserror = "1.0"` dependency.
- **Evidence:** `cargo build --bin supergravity` compiled cleanly with 0
  warnings on macOS aarch64; `./target/debug/supergravity --screenshot /tmp/sg-b8-test.png`
  exited `1` with `Error: --screenshot is only supported on Linux (current platform: macos). No screenshot file was written.`
  and created no file; bare `--screenshot` exited `2`. Linux capture and Windows
  exit behavior remain to be confirmed in CI on those platforms.

### Entry 12 follow-up — Color-aware TUI detection & real `k9s 0.51.0` / `btop` patterns

Implemented 2026-12-17 on branch `feat/tui-registry-living-notebook`; pending
release.

- **What:** `k9s 0.51.0` and `btop` previously returned `"unknown"` on real
  screens because default patterns only matched synthetic strings and
  `viewport_colors` from `get_terminal_screen` was unused during detection.
- **Fix:**
  - `src/terminal/app_registry.rs`: added optional `colors: Vec<u32>`
    (`#[serde(default)]`) to `DetectionPattern`, added `detect_app_with_colors`,
    `detect_mode_with_colors`, and `extract_regions_with_colors`, and added
    real `k9s 0.51.0` patterns (`K9s Rev:`, `K8s Rev:`, resource table box
    header, bottom `<contexts>`/`<pods>` breadcrumb, color-aware `Context:`
    boost) plus real `btop` layout patterns (`¹cpu`/`²mem`/`³net`/`⁴proc`,
    `Pid: Program: Command:`, `Load AVG:`, `preset N ... ms`, color-gated box
    headers).
  - `src/agent/mod.rs` & `resources/builtin-skills/internal-tools/SKILL.md`:
    wired `&snapshot.viewport_colors` into `identify_terminal_app`,
    `detect_terminal_mode`, and `extract_terminal_regions`, and exposed optional
    `detection[].colors` in `tui_registry_add`.
- **Evidence:** Live-captured an isolated `k9s 0.51.0` PTY screen (throwaway
  kubeconfig pointing at `127.0.0.1:1`, zero real infrastructure touched);
  `cargo test --lib terminal::` 42/42 passed (including 30/30
  `app_registry::tests`), `skills_seeding_tests` 3/3 passed. `btop` is not
  installed on this host so its real layout was unit-tested against a faithful
  fixture rather than a live binary.

### 2026-12-16 Repo Audit Fixes (`audit.md` items 1–10)

Implemented 2026-12-16 on branch `feat/tui-registry-living-notebook`; pending
release. Full audit report recorded in `audit.md`.

- **Security & boundary fixes:** hardened `command_matches_allowlist` with
  `has_unquoted_shell_operators` so chained/redirected/subshell commands cannot
  bypass approval or sandbox; added `check_file_boundary` to `search_files`;
  normalized `\` to `/` and checked exact path components for `.ssh` blocking.
- **Process & data-safety fixes:** set `cmd.process_group(0)` on Unix in
  `run_command` so task cancellation kills full child process trees; blocked
  overlapping `start_agent_task` / `sendMessage` turns on the same conversation;
  guarded `copy_path` against copying a directory into itself; switched
  `persist_conversation` (`metadata.json` and `transcript.jsonl`) to atomic
  temp-file + rename writes.
- **Memory & cleanup fixes:** capped `run_command` output buffers at 1 MiB on
  UTF-8 boundaries (`append_capped_output`), pruned completed `bg_commands`,
  added `PendingEntryGuard` / explicit timeout cleanup for pending maps,
  removed unused `async-channel` dependency from `Cargo.toml`, and removed the
  duplicate `SUPERGRAVITY_BRAIN_DIR` lookup in `ensure_brain_key`.
- **Evidence:** `cargo test --lib` 136/136 passed (130 sandboxed + 9/9
  `llm::tests` unsandboxed), `npm test` 92/92 passed, `npm run build` clean,
  `skills_seeding_tests` 3/3 passed.

### B6 — Stop / interrupt runtime gate and mid-turn cancellation

Implemented 2026-12-16 on branch `feat/tui-registry-living-notebook`; pending release.

- **What:** Typing a stop command mid-turn was treated as advisory chat input
  rather than a runtime gate, so in-flight tool batches kept draining without
  acknowledgement.
- **Fix:**
  - `src/agent/mod.rs`: added per-task cooperative `CancellationToken` tracking
    (`task_cancel_tokens`) with `child_token()` propagation into `run_subagent`
    and `message_subagent`. Gated `run_agent_loop` at each ReAct iteration,
    around LLM streaming/completion, before every queued tool call in a batch,
    and around tool execution and approval waits. Updated `cancel_agent_task`
    and added `cancel_conversation_tasks` to cancel tokens, kill spawned child
    process groups, retire pending approvals, append a persisted `"Stopped by
    user."` acknowledgement, reset telemetry to `"ready"`, and emit
    `agent-task-update`.
  - `src/commands/mod.rs` & `src/main.rs`: exposed and registered
    `cancel_conversation_tasks`.
  - `src/utils/approvalShortcuts.ts`, `src/stores/conversationStore.ts`,
    `src/components/MainContent.tsx`: added `isStopIntentMessage` to intercept
    standalone mid-turn `stop` / `/stop` / `abort` / `halt` / `cancel`
    submissions, added `isStopping` + `"Stopping…"` feedback on the Stop button,
    and added `stopActiveConversation` fallback when `activeTaskId` is not yet
    hydrated.
- **Evidence:** `cargo test --lib` 136/136 passed (130 sandboxed + 9/9
  `llm::tests` unsandboxed, including
  `cancel_agent_task_cancels_child_tokens_retires_approvals_and_acknowledges`),
  `npm test` 92/92 passed (including `isStopIntentMessage` and
  `stopActiveConversation` tests), `npm run build` clean,
  `skills_seeding_tests` 3/3 passed.
- **Live-verified 2026-12-16** on the rebuilt release binary (PID 47497,
  `target/release/bundle/macos/Supergravity.app`, built 16:12:00): pressing
  **Stop** while an approval card was pending removed the card from the screen
  immediately and posted `Stopped by user.` in chat. This is the exact defect
  originally reported (card stayed stuck and was effectively un-dismissable).
- **Not verified:** a multi-tool batch interrupted *between* tool calls. The
  live run stopped a turn waiting on a single approval, not a batch draining
  across several calls.

### B7 — Approval card lifecycle, anti-retry timeout, subagent visibility, allowlist under `always_ask`, and unified approval payloads

Implemented 2026-12-16 on branch `feat/tui-registry-living-notebook`; pending
release. Full report:
[docs/bugs/2026-12-16-approval-prompts-stack-and-timeout.md](bugs/2026-12-16-approval-prompts-stack-and-timeout.md).

- **What:** Under `always_ask`, expired or cancelled approval cards stayed stuck
  in the UI and rotated through `y`/`n` keyboard shortcuts, timeouts gave the
  model no user-away signal (triggering repeat 120s prompts), subagent/swarm/
  scheduled-task approvals were hidden under unseen conversations, global
  `command_allowlist` was ignored under `always_ask`, and `search_web` /
  `fetch_url` approval cards emitted `working_dir` instead of `summary`.
- **Fix:**
  - `src/agent/mod.rs`: introduced typed `CommandApprovalEvent` and
    `CommandApprovalResolvedEvent`, centralized `run_command`, `search_web`,
    and `fetch_url` through `request_approval` with guaranteed non-empty
    `summary`, added `ApprovalGuard` + `retire_pending_approvals` emitting
    `agent-command-approval-resolved` on answer/timeout/cancel/abort, made
    `approve_command` idempotent for expired IDs and added optional
    `always_allow_pattern` persistence, added per-turn `task_approval_timed_out`
    suppression so a timeout stops immediate re-asking, routed subagent/swarm/
    scheduled approvals to the root conversation via `conversation_parents`
    with `source_label`, and consulted `command_allowlist` across all presets
    (after `command_denylist` and unquoted shell-operator checks).
  - `src/commands/mod.rs`, `src/types/events.ts`, `src/types/agent.ts`,
    `src/ipc/agent.ts`, `src/stores/conversationStore.ts`,
    `src/components/MainContent.tsx`: wired `agent-command-approval-resolved`
    and terminal `agent-task-update` cleanup, restored cards at their original
    index on genuine IPC transport errors (preventing queue rotation), added
    per-card `Always allow "<pattern>"` buttons and `source_label` badges, and
    added a cross-conversation amber approval banner above the composer.
- **Evidence:** `cargo test --lib` 136/136 passed (including 6 new B7 tests in
  `agent::tests`), `npm test` 92/92 passed (including retirement,
  `always_allow_pattern`, and in-place restore tests), `npm run build` clean,
  `skills_seeding_tests` 3/3 passed.
- **Live-verified 2026-12-16** on the rebuilt release binary (PID 47497, built
  16:12:00), interactive walkthrough in chat `f8ca8e3f`:
  - Approval card renders with title, non-empty summary line, the exact command,
    and all three actions; the per-card **`Always allow "echo"`** button is
    present and wired to `approveCommand(id, true, pattern)`.
  - **Stop clears a pending card** immediately (see B6 above) — the original
    stuck-card defect no longer reproduces.
  - Leaving a card unanswered for 120s returns
    `Command not run: it was not answered within 120 seconds (the user appears
    away — do not re-issue this command or request another approval in this
    turn…)` and the command does not execute.
  - **Per-turn suppression works across sequential calls.** With two approvals
    raised in one turn and neither answered, the first returned the timeout
    string above and the second was rejected immediately with
    `a previous approval already timed out in this turn and the user appears
    away — stop requesting approvals and wait for the user to reply`
    (`ApprovalOutcome::SuppressedAfterTimeout`). Total wall clock was ~120s,
    not ~240s, confirming `task_approval_timed_out` carries across calls.
  - Tool calls execute **sequentially** (`for tc in tool_calls`,
    `src/agent/mod.rs:3722`), so the card counter reads `1 of 1` for a single
    conversation's own batch. This is correct behavior, not a counter defect.
- **Not verified:** stacking with `1 of N` for N>1, the cross-conversation
  approval banner, and the `Subagent: <role>` source badge. All three require
  concurrent approvals from *different* conversations (subagent, swarm worker,
  or scheduled task); a single conversation's sequential batch can never
  produce them.

### Idle CPU burn — terminal focus-sync feedback loop

Implemented 2026-12-16 on branch `feat/tui-registry-living-notebook` with
Antigravity CLI (Gemini) executing a Supergravity-diagnosed fix; released as
0.1.23.

- **What:** With the terminal drawer or the artifact pane's terminal tab open
  and a live terminal, the app and WebContent processes each burned over 100%
  CPU while idle (measured 127.5% / 138.9%). Root cause: a self-triggering
  frontend loop — `TerminalDrawer`/`ArtifactPane` effects depended on the
  `visibleTerminals` array reference and called `setActiveTerminal`, which
  always invoked `focus_terminal_for_conversation`; each invoke response
  rebuilt `terminals[]` and `terminalOwners` with fresh references, re-fired
  the effects, and re-issued the IPC forever. Profiling showed 90.2% of the
  WebKit main thread in `runJavaScriptInFrameInScriptWorld` and 69% in
  `performMicrotaskCheckpoint`, with only 1.6% idle.
- **Fix:** `src/stores/terminalStore.ts` — new `selectTerminal` (local-only
  selection) and `syncUiFocusedTerminal` (single backend focus sync) with
  focus IPC deduplication (`syncedFocusKey`/`inFlightFocusKey`), a monotonic
  generation guard against stale out-of-order responses, and referential
  stability (state returned unchanged when terminals and owners are
  equal); guard resets on IPC error, `killTerminal`, and store reset.
  `TerminalDrawer.tsx`/`ArtifactPane.tsx` effects now depend on a primitive
  `fallbackTerminalId` and only select when the chosen terminal is missing.
  `TerminalViewport.tsx` — `TerminalViewportManager` is the single focus
  owner, passes the owner-aware conversation id (fixing the "Terminal is
  owned by another conversation" mismatch), no longer wipes
  `activeTerminalId` to null on surface close, and gates `reconcileEntries`
  on a terminal-id key instead of the array reference.
- **Why:** Idle CPU burn drained battery and starved real work; the same
  cluster held two latent bugs (owner mismatch, null↔id focus race).
- **Decision:** Option 1 (defense-in-depth) from the AGY analysis at
  `~/.gemini/antigravity-cli/brain/01e0bc30-e621-462a-adc7-80720cf8f1df/
  idle_cpu_burn_analysis.md`; user approved over the minimal store-only patch.
- **Done when:** Idle CPU with terminal open drops to ~0–5% and regression
  tests pass. **Verified 2026-12-16 on the 0.1.23 RC:** frontend 88/88,
  `tsc --noEmit` clean, `terminal_utf8_tests` 18/18, `terminal::tests` 12/12;
  live RC with drawer open and idle zsh: app ~2.1%, WebContent ~2.2–2.8%,
  WebContent main thread 90% idle in `__CFRunLoopServiceMachPort` with no
  microtask-drain frames.
- **Target:** 0.1.23.

### Backlog entry 12 — TUI registry: living notebook, self-taught entries, eyes

Implemented 2026-12-13 on branch `feat/tui-registry-living-notebook`
(commits `d2f84b4`, `2b08b74`); not yet merged to `main` or released.

- **Living notebook:** `src/terminal/app_registry.rs` registry types are now
  owned `String`/`Vec` (no more `&'static`), wrapped in a `Registry` struct
  persisted as `tui_registry.json` next to `config.toml`, with fallback to
  compiled-in defaults when absent or corrupt. New always-on agent tools:
  `tui_registry_list`, `tui_registry_add`, `tui_registry_remove` (tool count
  26 → 29; internal-tools manifest and drift-guard test updated). Defaults
  updated: htop/lazygit removed (unused), btop added, k9s patterns extended
  with 0.51+ breadcrumb/shell/command-bar variants.
- **Self-taught entries:** `supergravity` skill instruction — when
  `identify_terminal_app` returns unknown and the user names the app, the
  agent searches the web for detection signals and drafts a registry entry
  via `tui_registry_add`, asking the user to confirm patterns first.
- **Eyes:** screen-capture color gap fixed — `buildTerminalScreenSnapshot`
  previously stripped all per-cell color via `translateToString(false)`; it
  now extracts per-line unique foreground color indices (`viewport_colors`,
  TS type + Rust struct with `#[serde(default)]` for backward compat) using
  xterm.js `getFgColor()`/`isFgDefault()`. Skill instruction added: unknown
  app + unnamed → agent reasons over `viewport_text` + `viewport_colors` and
  states confidence before offering to learn the app.

**Evidence:** 160 Rust tests pass (26 in `app_registry`, incl. add/remove/
update round-trips, duplicate/validation failures, serialization, btop
detection, no-htop/lazygit assertion); 4 frontend tests pass incl. new
color-extraction test; `cargo check` and `tsc --noEmit` clean.

**Not verified:** k9s 0.51.0 and btop patterns against real screens
(unit tests use synthetic screens; live testing requires isolated fixtures
per AGENTS.md — folds into backlog entry 9). No end-to-end run of the agent
tools against a live terminal session.

The 2026-12-13 sprint items (backlog entries 13–28 plus the 2026-12-13 review
follow-up) were published in the v0.1.22 release on 2026-12-13 and have been
removed from this file; their engineering fix notes and test evidence live in
git history (commit `38b5a0c`, `release: prepare 0.1.22`) and the v0.1.22
`CHANGELOG.md` entry.

The v0.1.20 items were published in the v0.1.20 release on 2026-12-13.
The v0.1.18 sprint items were published in the v0.1.18 release on 2026-12-11.
The v0.1.17 candidate items were published in the v0.1.17 release on
2026-12-11.

