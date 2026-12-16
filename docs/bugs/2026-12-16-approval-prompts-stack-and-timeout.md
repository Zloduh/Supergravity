# [Bug]: Command approvals stack, go stale, and re-ask — the agent keeps requesting approval while already waiting on one

Reported: 2026-12-16
Reporter: agent session, chat `f8ca8e3f-2e07-4033-aa31-98df918a8905`
Affected version: 0.1.23 (build from `40b7ad6`, branch `feat/tui-registry-living-notebook`)

## Summary and impact

Under the `always_ask` permission preset every gated tool call raises its own
approval card and waits for its own answer. Nothing dedupes, coalesces, or
retires those cards, and nothing tells the model that the user is away. The
result is the symptom the user reported: the agent appears to keep asking for
approval while it is already waiting on one.

Four distinct mechanisms produce it, all in the current code:

1. A card whose approval has already timed out or been dropped is **never
   removed from the screen**. Clicking Approve or Deny on it fails and the card
   comes back, so it is effectively un-dismissable.
2. The `y`/`n` approval keys always target the **oldest** pending card, which is
   usually that dead one, so keyboard approval silently misses the live prompt.
3. A timeout returns a plain string to the model with no "the user is away, do
   not re-ask" signal, so the model re-issues the same command and a **second**
   card appears. Three rounds is six minutes of unanswered prompts.
4. Approvals raised by subagents, swarm workers, and scheduled tasks are emitted
   under a conversation the chat view is not showing, so **no card ever appears**
   and the caller blocks for the full 120s in silence.

Separately, the global command allowlist has no effect under `always_ask`, so
harmless read-only probes (`ps`, `top`, `uptime`) are gated exactly like
`rm -rf`, and there is no "always allow this command" action on the card — only
Approve and Deny. Every repeat of the same command re-prompts.

Anyone using an `always_ask` project, or any project that spawns subagents or
scheduled tasks, is affected. Work blocked or degraded: the user cannot clear a
stale prompt, cannot answer a subagent's prompt at all, and cannot stop the
agent from re-asking. The workaround is to switch the preset or to type "stop
asking" into the chat, which is advisory only and does not change runtime
behavior.

## Environment

- App version/build: 0.1.23. `CFBundleShortVersionString` and `CFBundleVersion`
  both report 0.1.23 from
  `target/release/bundle/macos/Supergravity.app/Contents/Info.plist`. Built from
  commit `40b7ad6` on `feat/tui-registry-living-notebook`. The running process
  during observation was PID 21297 from that same bundle.
- OS and architecture: macOS 27.3, arm64 (Apple Silicon).
- Provider/model: not relevant to the defect. Three local providers are
  configured (Splash, Basalt, Athena), all `provider_type = "custom"` with
  `model_vision` enabled for their single model.
- Relevant sanitized configuration (`config.toml`):

```toml
[agent]
max_iterations = 1000
max_subagents = 2
tool_timeout_seconds = 120
require_command_approval = false
sandbox_enabled = false
internet_access_policy = "allow"
command_allowlist = []
command_denylist = []

[ui.approve_key]
key = "y"
[ui.deny_key]
key = "n"

[[workspace.projects]]           # id "proj-1796912720646-1zht", name "Supergravity"
[workspace.projects.settings]
permission_preset = "always_ask"
```

Note the combination: the global `require_command_approval` is `false`, so the
global layer never gates anything. Every prompt in this session came from the
project preset being `always_ask`.

## Reproduction

All steps below were run in one chat in the Supergravity project (preset
`always_ask`). Frequency: every gated command behaved this way; none of the four
mechanisms was intermittent.

### A — A timed-out approval card is un-dismissable

1. In an `always_ask` project, ask the agent to run any command, for example
   "run `uptime`".
2. An amber "Approve Command Execution?" card appears. Do not click anything and
   wait 120 seconds.
3. The card is still on screen. Click **Approve**.
4. Observe the card and the error line.

### B — The approval keys target the dead card

1. Repeat step 1–2 of A so a timed-out card is on screen.
2. Ask the agent to run a second command so a second, live card appears below it.
3. Press `y` (the configured approve key).
4. Observe which card is resolved.

### C — The agent re-asks after a timeout

1. In an `always_ask` project, ask for something that needs two or three
   commands, for example "check the process list and then the uptime".
2. Leave the first card unanswered for 120 seconds.
3. Watch the transcript and the card stack.

### D — A subagent's approval is never shown

1. In an `always_ask` project, ask the agent to delegate: "use the research
   subagent to run `ps -o pid,comm` and report the result".
2. Watch the chat for an approval card.
3. Wait 120 seconds without interacting.

### E — The global command allowlist is ignored under `always_ask`

1. Keep the project preset at `always_ask`.
2. Add `ps` to the global command allowlist (Settings, or `command_allowlist` in
   `config.toml`).
3. Ask the agent to run `ps -o pid,comm`.
4. Observe whether a card appears.

### F — Web-approval cards have a blank description

1. Set `internet_access_policy = "ask"` globally or on the project.
2. Ask the agent to search the web.
3. Compare the description line of the resulting card with a `run_command` card.

## Expected behavior

- An approval card exists only while its approval is still answerable. When the
  backend stops waiting — timeout, task cancellation, or abort — the card leaves
  the screen without the user having to click it.
- Clicking Approve or Deny on a visible card always resolves it. A card is never
  re-created by a failed decision.
- The `y`/`n` keys resolve a card that is still answerable, not a stale one.
- After a timeout the agent is told the user did not answer and should not
  re-ask the same thing immediately, so one unanswered command produces one
  prompt, not three.
- An approval raised on behalf of a subagent, swarm worker, or scheduled task is
  visible in the chat the user is looking at, or is answered somewhere the user
  can reach it.
- A command on the global allowlist is not prompted for, regardless of which
  permission layer decided to gate it.
- Every approval card names what is being approved in its description line.

## Actual behavior

**Observed (A).** The card stays on screen after the 120s timeout. Clicking
Approve produces an error and the card returns.

**Confirmed — the backend forgets the approval, the frontend does not.**
`src/agent/mod.rs`, the `run_command` arm:

```rust
let decision =
    tokio::time::timeout(std::time::Duration::from_secs(APPROVAL_TIMEOUT_SECS), rx)
        .await;
self.pending_approvals.lock().await.remove(&approval_id);
```

with `const APPROVAL_TIMEOUT_SECS: u64 = 120;` (`src/agent/mod.rs:1340`). The map
entry is removed and the wait ends, but **no event is emitted** to tell the
frontend the approval is gone. `src/stores/conversationStore.ts` removes an
approval from `pendingApprovals` in exactly one place — inside `approveCommand`:

```ts
approveCommand: async (approvalId, approved) => {
  const approval = get().pendingApprovals.find((a) => a.approval_id === approvalId);
  if (!approval) return;
  set((state) => ({
    pendingApprovals: state.pendingApprovals.filter((a) => a.approval_id !== approvalId),
  }));
  if (isTauri()) {
    try {
      await agentIpc.approveCommand(approvalId, approved);
    } catch (error) {
      set((state) => ({
        pendingApprovals: state.pendingApprovals.some((a) => a.approval_id === approvalId)
          ? state.pendingApprovals
          : [...state.pendingApprovals, approval],
        error: formatTauriError(error),
      }));
    }
  }
},
```

So the only removal path is a successful decision, and the only way to make a
decision is to click a card that is already dead. The backend then rejects it:

```rust
pub async fn approve_command(&self, approval_id: &str, approved: bool) -> Result<()> {
    let tx = self.inner.pending_approvals.lock().await.remove(approval_id);
    if let Some(sender) = tx {
        let _ = sender.send(approved);
        Ok(())
    } else {
        Err(anyhow::anyhow!("Approval request not found"))
    }
}
```

The `catch` above re-inserts the approval it just removed and sets `error`. The
card is therefore re-created by the very click meant to dismiss it. Nothing else
clears it: `pendingApprovals` is initialised to `[]` at
`src/stores/conversationStore.ts:172` and is otherwise only appended to by the
`agent-command-approval` listener (line 364) and removed by `approveCommand`.
The `agent-task-update` listener (line 281) handles `completed`/`failed`/
`cancelled` and never touches `pendingApprovals`, so cancelling the task does not
clear the card either.

**Observed (B).** Pressing `y` resolved nothing visible; the live card stayed.

**Confirmed — the keys always pick the oldest entry.**
`src/utils/approvalShortcuts.ts`:

```ts
export function buildApprovalShortcuts(
  pending: readonly PendingApproval[],
  ...
): KeyboardShortcut[] {
  const oldest = pending[0];
  if (!oldest) return [];
  ...
      handler: () => decide(oldest.approval_id, true),
```

Combined with A, a dead card sitting at index 0 absorbs every keypress. Each
failed decision re-appends it to the **end** of the array, so the stale card
rotates through the stack instead of leaving it, and the live prompt is never
reached by the keyboard. Settings documents the key behavior as "Approval keys
resolve the oldest pending command approval"
(`src/components/SettingsModal.tsx:1245`), so the code matches its own copy — the
defect is that "oldest" is not "answerable".

**Observed (C).** After each 120s wait a new card appeared for essentially the
same command.

**Confirmed — the timeout result gives the model nothing to act on.** The tool
result is a plain string:

```rust
return format!(
    "Command not run: {} ({}). Command: {}",
    outcome,
    rule.describe(),
    cmd_line
);
```

where `outcome` is `"it was not answered within 120 seconds"`. Nothing marks the
turn as user-absent, nothing suppresses a retry, and `run_command` is
deliberately exempt from the outer tool timeout, so the 120s wait is the only
bound on it (`src/agent/mod.rs`, the tool-dispatch block that lists
`run_command` among the tools with "their own bounded internal waits"). The model
sees a recoverable failure and can re-issue the identical command, producing
another card.

**Observed (D).** No card appeared for the subagent's command. After 120 seconds
the subagent returned a rejection.

**Confirmed — subagent approvals are emitted under an unseen conversation.**
`run_subagent` mints a fresh conversation and runs a full agent loop on it:

```rust
let conv_id = Uuid::new_v4().to_string();
let conv = Conversation {
    id: conv_id.clone(),
    ...
    project_id: parent.as_ref().and_then(|p| p.project_id.clone()),
    ...
};
```

and `run_agent_loop` binds its approvals to that conversation:

```rust
let conversation_id = {
    let mut tasks = self.tasks.write().await;
    ...
    task.conversation_id.clone()
};
```

The emit carries that id (`"conversation_id": conversation_id`), and the chat
filters by the conversation the user is looking at:

```ts
const visiblePendingApprovals = filterPendingForConversation(
  pendingApprovals,
  activeConversationId
);
```

with

```ts
export function filterPendingForConversation<T extends { conversation_id: string }>(
  pending: readonly T[],
  conversationId: string | null
): T[] {
  return conversationId
    ? pending.filter((item) => item.conversation_id === conversationId)
    : [];
}
```

The subagent inherits the parent's `project_id`, so it inherits the `always_ask`
preset and does gate its commands — but its cards are filtered out of view. With
`max_subagents = 2`, two such prompts can be pending and invisible at once, each
burning its own 120s. The same applies to `swarm add`, which calls `run_subagent`
directly, and to scheduled tasks: `start_scheduler` calls `start_agent_task` with
`conversation_id: None`, so every cron fire creates a new conversation whose
approvals the user never sees.

**Observed (E).** The card appeared even though `ps` was on the allowlist.

**Confirmed — the allowlist is only consulted by the layers that are not
`always_ask`.** `src/agent/mod.rs`:

```rust
let global_needs_approval = {
    let is_allowlisted =
        command_matches_allowlist(&lower_cmd, &agent_cfg.command_allowlist);
    !is_allowlisted && agent_cfg.require_command_approval
};
```

`is_allowlisted` is folded into `global_needs_approval` and nothing else. Then:

```rust
match project.settings.permission_preset {
    crate::config::ProjectPermissionPreset::InheritGlobal => {
        global_needs_approval.then_some(ApprovalRule::GlobalRequireApproval)
    }
    crate::config::ProjectPermissionPreset::AlwaysAsk => {
        Some(ApprovalRule::ProjectPresetAlwaysAsk)
    }
    ...
```

`AlwaysAsk` returns `Some(...)` unconditionally. The allowlist is re-read later,
but only for the sandbox scope check, not for approval. So under `always_ask` the
allowlist cannot exempt anything, and there is no per-card "always allow this"
action — `CommandApprovalWidget` offers only Approve and Deny
(`src/components/MainContent.tsx:492`).

**Observed (F).** The web-approval card's description line was empty; only the
command line rendered.

**Confirmed — two of the three emit sites omit `summary`.** The `run_command`
arm sends both fields:

```rust
serde_json::json!({
    "approval_id": approval_id,
    "conversation_id": conversation_id,
    "command": cmd_line,
    "summary": summary,
}),
```

The `search_web` and `fetch_url` arms send `working_dir` instead:

```rust
serde_json::json!({
    "approval_id": approval_id,
    "conversation_id": conversation_id,
    "command": format!("search_web: {}", query),
    "working_dir": workspace_path.unwrap_or("."),
}),
```

The widget renders `item.summary` (`src/components/MainContent.tsx:512`), which
is `undefined` for those two. The TypeScript type declares `summary: string` as
required (`src/types/events.ts:18`), but the payload is built in Rust, so no
compile-time check catches the mismatch.

**Suspected — the retry amplification in C is model-driven, not engine-driven.**
The engine emits one card per tool call and never re-emits on its own. The
repeat prompts in C come from the model choosing to re-issue the command after
reading the timeout string. This is inferred from the transcript, not from a
second emit in the engine.

## Data integrity and workaround

- No data lost. Conversations, transcripts, and pending state are retained;
  `pendingApprovals` is in-memory only and is not part of any persisted
  conversation. Restarting the app clears the stale cards, because the store is
  re-initialised to `[]`.
- Restarting changes the result for the stale-card symptom only. The re-ask,
  invisible-subagent, and allowlist behaviors are deterministic and reproduce
  after a restart.
- Workarounds in use during observation:
  - Click the stale card twice (once to fail, once after the array rotates) or
    switch conversations and back to drop it from view.
  - Answer subagent prompts by switching the project preset away from
    `always_ask`, since a subagent's card is otherwise unreachable.
  - Type "stop asking" into the chat. This is advisory: it shapes the model's
    intent but does not change the runtime gate, which is the same gap recorded
    as backlog entry B6 (stop is not a runtime gate).

## Severity and acceptance criteria

- Impact/severity: high for usability. The approval prompt is the primary
  control surface of an `always_ask` project, and it can become un-dismissable,
  keyboard-unreachable, silently repeated, or invisible. No data is lost and a
  workaround exists, but the user's only reliable escape is to change the preset.
- Observable conditions that would demonstrate the fix:
  1. When an approval times out, is cancelled with the task, or is dropped on
     abort, its card leaves the screen without any click. The backend emits a
     removal event and the store removes that `approval_id`.
  2. Clicking Approve or Deny on a visible card always removes it. A failed
     decision never re-creates the card, and no error is surfaced for a card that
     was already answered or expired.
  3. The `y`/`n` keys resolve a card that is still answerable. A stale card never
     absorbs a keypress, and no decision re-appends a card to the end of the
     stack.
  4. One unanswered command produces one prompt. After a timeout the tool result
     tells the model the user did not answer and that re-asking the same command
     immediately is not the answer, so the turn does not silently re-prompt.
  5. An approval raised by a subagent, swarm worker, or scheduled task is visible
     in the chat the user is looking at, or is surfaced somewhere reachable, and
     does not block for 120s with no card on screen.
  6. A command matching the global `command_allowlist` is not prompted for under
     any preset, including `always_ask`. The layer that decided to gate the
     command consults the allowlist before raising a card.
  7. The card offers a way to stop being asked about the same command (for
     example an "always allow" action that writes to the allowlist), so a
     repeated read-only probe does not re-prompt every time.
  8. Every approval card, including `search_web` and `fetch_url`, renders a
     non-empty description line. The three emit sites send the same payload
     shape, and the Rust payload matches `AgentCommandApprovalEvent`.
- Checks not run for this report: no automated test was added or executed for
  these paths. Existing coverage is `tests/frontend/approvalShortcuts.test.ts`
  (oldest-pending resolution, key gating) and
  `tests/frontend/conversationStore.test.ts` (listener dedupe and
  conversation filtering), neither of which exercises expiry, cancellation,
  subagent visibility, or the allowlist interaction described above. The Rust
  side covers rule naming and denial wording
  (`each_approval_rule_names_the_setting_that_gated_the_command`,
  `a_denied_command_says_who_decided_and_what_was_rejected`) but not card
  lifecycle.