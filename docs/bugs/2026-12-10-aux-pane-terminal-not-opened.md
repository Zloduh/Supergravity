# [Bug]: Agent-opened terminal does not appear in the Aux Pane, and the pane keeps showing a stale terminal

Reported: 2026-12-10
Reporter: agent session, chat `df52256a`
Affected version: 0.1.14 (tag `v0.1.14`, commit `3da318b`)

## Summary and impact

When the agent calls `open_terminal`, the tool reports success and a terminal ID,
but the Aux Pane does not reliably show that terminal. The user sees either no
terminal tab opening, or the previously opened terminal still on screen. The
agent then cannot confirm its own terminal is alive, and works around it by
probing the filesystem for a tty instead of reading terminal output.

Anyone using an agent that opens terminals is affected. Work blocked or degraded:
the agent cannot observe terminal output through the UI, so it falls back to
`ps`, `lsof`, and direct writes to `/dev/ttysNNN` and `/dev/ptmx` to discover
whether its shell exists. That costs several tool calls per terminal and still
does not prove the shell is usable.

## Environment

- App version/build: 0.1.14, built from `3da318b` on `main`; the running app on
  the reporting machine was a self-hosted-runner build reporting 0.1.13 from a
  detached checkout at `6999882` with local modifications to `src/agent/mod.rs`
  and `src/components/TerminalDrawer.tsx`.
- OS and architecture: macOS, arm64 (Apple Silicon).
- Provider/model: not relevant to the defect.
- Relevant sanitized configuration: `TerminalConfig::default()` reports
  `cols: 120`, `rows: 30`, `shell: $SHELL`, `args: []`, `cwd: None`.

## Reproduction

1. Start an agent conversation in the desktop app.
2. Ask the agent to open a terminal in the Aux Pane with no command, for example
   "open the terminal".
3. The agent calls `open_terminal` with no `Command`, `Cwd`, or `TerminalId`.
4. Observe the Aux Pane and the Terminal tab list.

Frequency: observed on the first attempt in this session; the tool returned
success every time, so the failure is silent rather than intermittent.

## Expected behavior

`open_terminal` returns a terminal ID and the Aux Pane shows that terminal —
either the Terminal tab in the Aux Pane opening on it, or the terminal becoming
the active session in the terminal drawer. The terminal the agent opened is the
one on screen.

## Actual behavior

**Observed:** `open_terminal` with no arguments returns
`Opened interactive terminal <uuid> in Aux Pane Terminal tab.` The message claims
the tab opened. The Aux Pane does not necessarily show that terminal, and a
previously opened terminal can remain the one displayed.

**Observed:** in the same session the agent, unable to see its terminal, ran
seven consecutive probes to find it:

```
open_terminal
run_command · sleep 1; ps -ef | grep -E 'zsh' | grep -v grep | awk '$3 != 1...
run_command · printf 'echo PROBE_$(($6*7))\r' > /dev/ttys006; sleep 1; lsof ...
run_command · printf 'echo DONE_MARKER_123\r' > /dev/ttys006 && sleep 1 && ...
run_command · sleep 2; ps -o pid,tty,stat,time -p 6618 | cat; ls -la /dev/t...
run_command · printf 'echo PROBE_XYZ\r' > /dev/ttys006; sleep 1; ps -o pid,...
run_command · printf 'echo PROBE_ABC\r' > /dev/ptmx; sleep 1; ps -o pid,tty...
```

Writing to `/dev/ptmx` on the last probe shows the agent had stopped resolving
the tty and was guessing at the master side.

## Evidence

**Confirmed — the tab-opening guard is conditional on the active conversation.**
`src/stores/conversationStore.ts`, the `agent-open-terminal` listener:

```ts
const un9 = await agentIpc.onAgentOpenTerminal((ev) => {
  if (ev.terminal) {
    useTerminalStore.getState().registerTerminal(ev.terminal);
  }
  if (ev.conversation_id === get().activeConversationId) {
    const app = useAppStore.getState();
    app.setArtifactPaneTab('terminal');
    app.setArtifactPaneOpen(true);
  }
});
```

The terminal is always registered, but the tab only opens when the event's
conversation ID equals the conversation currently active in the UI.

**Confirmed — the emitting side can send an ID that does not match.**
`src/agent/mod.rs`, the `open_terminal` arm:

```rust
if let Some(handle) = self.app_handle.read().await.as_ref() {
    let _ = handle.emit(
        "agent-open-terminal",
        serde_json::json!({
            "conversation_id": conversation_id,
            "terminal": terminal,
        }),
    );
}
```

`conversation_id` here is the task's conversation, bound in
`start_agent_task`. When the request carries no `conversation_id`, a new
conversation is created with `Uuid::new_v4()`, so the emitted ID is one the UI
has never seen as active. The guard then fails and no tab opens.

**Confirmed — terminals accumulate and nothing is pruned.**
`src/stores/terminalStore.ts`, `registerTerminal`:

```ts
registerTerminal: (terminal) => {
  set((state) => {
    const exists = state.terminals.some((t) => t.id === terminal.id);
    const nextTerminals = exists
      ? state.terminals.map((t) => (t.id === terminal.id ? terminal : t))
      : [...state.terminals, terminal];
    ...
    return { terminals: nextTerminals, activeTerminalId: terminal.id, output: nextOutput };
  });
},
```

New terminals are appended; exited or closed ones are never removed. The drawer
renders `terminals.map(...)`, giving every registered terminal its own
`XTermViewport`, so stale terminals remain on screen alongside the new one.

**Confirmed — the spawned size disagrees with the configured and measured size.**
`src/agent/mod.rs` spawns with hardcoded dimensions:

```rust
.spawn_terminal(crate::terminal::SpawnTerminalRequest {
    shell: None,
    args: None,
    cwd,
    cols: Some(100),
    rows: Some(28),
})
```

`TerminalConfig::default()` in `src/config/mod.rs` reports `cols: 120`,
`rows: 30`. The frontend then re-fits the PTY to whatever the pane measures, via
`fitAndSyncSize` in `src/components/TerminalDrawer.tsx`, which calls
`onResize` and reaches `TIOCSWINSZ` in `src/terminal/mod.rs`. The PTY therefore
starts at one size and is resized underneath the agent.

**Confirmed — command delivery uses a blind sleep, not readiness.**
`src/agent/mod.rs`, the same arm:

```rust
if let Some(cmd_str) = cmd {
    if !cmd_str.trim().is_empty() {
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
```

A fixed 150ms delay before writing the command. If the shell has not printed its
prompt, the input can be swallowed or echoed at the wrong moment.

**Suspected — the agent has no way to read terminal output.**
`TerminalManager::get_output` exists and keeps a 250 KB history per terminal, but
no agent tool exposes it. The only feedback loop is the UI, which the agent
cannot see. This is inferred from the absence of a tool, not from a failing call.

## Data integrity and workaround

- No data lost. Terminals, output history, and conversations are retained; the
  defect is about which terminal is displayed and whether the agent can see it.
- Restarting the app does not change the result: the guard and the missing
  pruning are deterministic.
- Workaround used by the agent: open the terminal, then discover the shell by
  running `ps -ef`, `lsof`, and `ps -o pid,tty` from `run_command`, and write
  probes directly to `/dev/ttysNNN` or `/dev/ptmx`. This proves a shell exists
  but not that it is the terminal the user is looking at.
- Workaround available to the user: open the Terminal drawer with Cmd+` and pick
  the session from the tab list, since the drawer lists every registered
  terminal even when the Aux Pane tab does not open.

## Severity and acceptance criteria

- Impact/severity: moderate. Nothing is lost and a manual workaround exists, but
  the agent's primary interaction with terminals is unreliable, and the tool's
  success message is misleading because it claims the tab opened.
- Observable conditions that would demonstrate the fix:
  1. Calling `open_terminal` with no command opens the Aux Pane on the Terminal
     tab showing that terminal, regardless of which conversation is active.
  2. The terminal on screen after `open_terminal` is the one whose ID the tool
     returned; no stale terminal remains displayed.
  3. Exited or closed terminals are removed from the drawer's session list.
  4. The PTY is created at the configured size, or is not resized underneath a
     command that has already been written.
  5. A command passed to `open_terminal` is delivered after the shell reports
     readiness, not after a fixed delay.
  6. The agent can read a terminal's accumulated output through a tool, and can
     confirm its shell is live without running `ps` or `lsof`.

  ## Follow-up verification (2026-12-11)

  A manual retest on the 0.1.17 working-tree build exercised PTY input in the Aux
  Pane: typing `echo T6-echo-match-test` after a fresh prompt preserved the first
  character, its output appeared separately from the echoed input, and Ctrl-C
  returned to a fresh prompt. No first-character loss or echo-match failure was
  reproduced. The preceding parse-error cascade was caused by literal XML
  fragments sent by the test harness; Ctrl-C and `reset` restored a clean prompt.

  This retest covers input delivery and echo/output separation only. It does not
  verify that `open_terminal` selects the correct Aux Pane tab, stale-terminal
  cleanup, PTY sizing, command readiness, or agent output access. The original
  Aux Pane issue therefore remains open pending those acceptance checks.

## Candidate implementation status (2026-12-11)

The first candidate switched the active conversation; the user confirmed this
conversation yank was disruptive. The current worktree leaves the active chat
unchanged while activating the exact returned terminal. It preserves terminal
ownership, uses the configured PTY size, waits for the viewport's initial
resize and shell startup output before writing an optional command, and hides
exited/closed sessions while keeping terminal read tools available. The rebuilt
no-yank candidate has now passed the user's manual retest.

## Automated acceptance verification (2026-12-11)

Each acceptance criterion now has a named automated check in the candidate:

1. **Tab selection without switching the active conversation** —
   `tests/frontend/conversationStore.test.ts` "opens agent terminals without
   yanking the chat and hides exited tabs": an `agent-open-terminal` event for a
   non-active conversation leaves `activeConversationId` unchanged, activates
   the returned terminal, and opens the Aux Pane on the Terminal tab.
2. **The on-screen terminal is the returned one** — the same test asserts
   `activeTerminalId` equals the event's terminal ID and that
   `filterTerminalsForConversation` keeps that selected terminal visible beside
   the active conversation's terminal sessions.
3. **Exited/closed terminals leave the session list** — the same test registers
   an `{ exited: 0 }` terminal and asserts it is filtered out of the
   conversation's visible list. `terminalStore.ts` `filterTerminalsForConversation`
   now drops any terminal whose status is not alive.
4. **PTY created at the configured size** —
   `tests/terminal_utf8_tests.rs`
   `spawned_terminal_uses_configured_dimensions_without_explicit_size` sets the
   configured size to 111x33, spawns with `cols: None, rows: None`, and asserts
   both the record and the child's `stty size` report 111x33. The old hardcoded
   100x28 is gone from `src/agent/mod.rs`.
5. **Command delivered after readiness, not after a fixed delay** —
   `readiness_waits_time_out_before_ready_and_resolve_after` proves both waits
   are bounded and fail honestly before the viewport resize and shell output,
   and resolve after. The existing
   `terminal_readiness_waits_for_viewport_resize_and_shell_output` covers the
   full sequence. The 150ms blind sleep is replaced by `wait_for_ui_ready` and
   `wait_for_initial_output`, each with a 10s cap and an explicit failure
   message when the command is not run.
6. **Agent can read accumulated output through a tool** —
   `read_terminal_returns_accumulated_output_and_waits_for_match` writes a
   command into a live PTY and reads the output back through
   `TerminalManager::read_terminal` with a `Match` wait, confirming the tool
   path returns the accumulated text without `ps` or `lsof`. The tool itself
   (`read_terminal` in `src/agent/mod.rs`) and its ownership/cursor semantics
   are covered by
   `terminal_reads_use_independent_conversation_cursors_and_enforce_ownership`.

`cargo test --no-fail-fast` passes (63 lib, plus 5, 5, 1, 2, and 18 integration
tests; 0 failures) and `npm test` passes 59/59. One flake was observed during
the run: `closing_terminal_kills_processes_in_its_pty_group` failed once in a
full-suite pass and passed in isolation and on re-run; it is a pre-existing
process-group timing test, not touched by this change.

## Manual retest result (2026-12-11)

The user reported:

- Terminals persist by conversation; the Aux Pane can collapse while switching
  conversations and shows the terminal again when expanded.
- The initial candidate switched the active conversation when an agent-owned
  terminal opened. The user felt this yank and found it disruptive. The rebuilt
  no-yank candidate leaves the active chat selected; the user confirmed the
  yank is gone.
- Closing an exited terminal tab removes it and selects the next active one.
- The terminal initially uses its configured size and then resizes with the
  window as expected.
- Optional commands wait for startup and did not lose their first character.
- `read_terminal` returned the agent's own terminal output.
- The user saw no duplicate question cards. Command-approval prompts did not
  arise in this retest and were not manually exercised; automated coverage
  remains in place.

The no-yank build tested was
`../../target/0.1.17-bug-sprint-no-yank/release/bundle/macos/Supergravity.app`.
The B3 polish ideas (Retry button and duplicate speaker headers) are separate
from this report.