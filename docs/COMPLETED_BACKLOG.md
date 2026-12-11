# Completed backlog work

This is the engineering queue for fixes that have shipped in the code and passed
verification but have not yet appeared in a published release. Keep concise fix
details and validation evidence here. It is not a release note; user-facing
release notes belong in `CHANGELOG.md`.

When a release containing an item is successfully published, remove that item
from this queue. The versioned `CHANGELOG.md` entry and published GitHub Release
then become its permanent release record.

Verified work awaiting a future release is listed below.

---

## Deduplicate and scope pending agent actions

- **What:** pending questions, command approvals, and plan reviews are upserted
  by their IDs and shown only in their originating conversation. Submitting an
  already-resolved action is a no-op. Listener registration is reference-counted
  and cleanup-safe across React StrictMode and the Terminal Drawer.
- **Why:** duplicate subscriptions previously rendered duplicate cards; global
  pending lists could also show an approval or question in the wrong
  conversation.
- **Verification:** frontend regression tests cover duplicate events, listener
  reference counts, cross-conversation filtering, and stale submissions.
  `npm test` passes 72/72 and `npm run build` succeeds. The user manually saw
  no duplicate question cards; command-approval prompts did not arise in that
  retest and were not manually exercised.
- **Target:** 0.1.18.

## Show assistant narration from tool-call turns

- **What:** every non-empty assistant body on a tool-call turn is promoted into
  a separate visible transcript card. The collapsible activity group keeps the
  tool cards and reasoning without duplicating the user-facing body; body-only
  and empty-body turns retain their existing layouts.
- **Why:** user-directed text was hidden inside collapsed tool activity.
- **Verification:** transcript-item tests cover body-plus-tools, multiple
  bodies, empty-body tools, and body-only messages. `npm test` passes 72/72 and
  `npm run build` succeeds.
- **Target:** 0.1.18.

---

## Aux Pane terminal activation without conversation yank

- **What:** agent-opened terminals activate the exact returned terminal in the
  Aux Pane without changing the chat conversation. Terminal ownership remains
  scoped to its originating conversation; the selected terminal remains visible
  while switching conversations. Exited/closed sessions leave active terminal
  lists.
- **Fix:** spawn PTYs at the configured size, notify the UI before running an
  optional command, and wait for both the viewport's initial resize and shell
  startup output instead of sleeping a fixed 150 ms. Preserve terminal owner
  focus when selecting a session; `read_terminal` continues to read the owning
  conversation's PTY output.
- **Verification:** automated coverage exercises all six bug-report criteria.
  The user's manual retest confirmed cross-conversation terminal persistence,
  no active-chat yank, exit cleanup, expected resize behavior, no swallowed
  command input, and `read_terminal` output. Rust tests pass 101/101 and
  frontend tests pass 72/72; the local bug-sprint app and DMG build
  successfully.
- **Target:** 0.1.18.

---

## Raise Max Iterations and guard repeated empty responses

- **What:** Max Iterations now accepts 1–1000, and goal-mode runs honor the
  configured value instead of silently raising it to 200. Rust, TypeScript, and
  Settings defaults now agree at 50; stored values are clamped to the supported
  range. Repeated blank responses with no tool calls retry twice, then stop with
  a clear stall message instead of consuming the remaining iteration budget.
- **Decision:** reuse the existing bounded empty-response retry path as the
  no-output stall guard rather than add a second counter for the same condition.
  A response with text or tool calls is not considered stalled.
- **Verification:** Rust tests cover the iteration cap, no-goal-floor behavior,
  and guard retry/stop conditions; frontend tests cover default alignment and
  range clamping. Full sprint suite passes: 101 Rust and 72 frontend tests.
- **Target:** 0.1.18.

---

## Split the auxiliary pane file navigator and preview

- **What:** Files and Artifacts tabs now show a full-height workspace navigator
  beside the preview. The redundant artifact-pill strip is removed. Other tabs
  keep their full-width content and the pane's existing resize behavior.
- **Verification:** frontend layout tests cover navigator visibility on Files
  and Artifacts, absence on other tabs, and pill-strip removal. Full sprint
  frontend suite passes 72/72; production build succeeds.
- **Target:** 0.1.18.

---

## Reload external config edits without overwriting them

- **What:** the app watches the config directory and reloads valid external
  edits while running. If Settings is open when an edit arrives, saving is
  paused until the user reloads the external settings. A stale save that races
  the watcher is rejected by comparing the on-disk snapshot, and the fresh
  external config is loaded before the error is surfaced. Invalid TOML is
  reported and does not replace the active config.
- **Verification:** ConfigManager tests cover external reload, stale-save
  conflict protection, invalid-file handling, and a real FileWatcher event.
  The app build and all 101 Rust / 72 frontend tests pass.
- **Target:** 0.1.18.

---

## Configure approval keybinds

- **What:** Settings lets users capture approval and denial keys (defaults `y`
  and `n`). With approvals pending, the keys approve or deny the oldest pending
  approval, and each card shows its queue position. Keys are inactive with no
  pending approvals, while Settings is open, and in editable fields; Escape
  blurs the composer to reach them.
- **Verification:** frontend tests cover oldest-first selection, inactive
  settings/no-pending states, editable-element suppression, key capture and
  labels, and Escape behavior. Full suite passes 72/72. The user did not
  manually trigger an approval prompt during retest.
- **Target:** 0.1.18.

---

## Add optional dismissible reasoning bubbles

- **What:** reasoning can be displayed inline, as live bubbles, or both. Bubble
  mode keeps up to five turn-keyed bubbles at the left edge; new deltas update
  their turn's bubble, and further deltas reopen a dismissed live bubble.
  Clicking dismisses; text selection and recent wheel scrolling do not. Bubbles
  clear on window blur and conversation switch and do not intercept clicks in
  the gaps between them.
- **Verification:** tests cover the five-bubble cap, per-turn updates,
  dismissal exemptions, display modes, blur cleanup, and conversation-switch
  cleanup. Full frontend suite passes 72/72; production build succeeds.
- **Target:** 0.1.18.

---

## Document the built-in agent tool surface

- **What:** added the `internal-tools` built-in skill with exact names,
  parameters, casing, required fields, availability gates, and subagent tool
  presets. `AGENTS.md` requires updating it alongside tool definition changes.
- **Verification:** `internal_tools_manifest_matches_agent_tool_definitions`
  verifies all 22 static tools, parameters, required flags, and gates against
  `build_tool_definitions`. Skill seeding checks pass in the full Rust suite.
- **Target:** 0.1.18.

---

## Cap the internal context window 20% below the inherited provider window

- **What:** when inheriting model settings, the agent now works in 80% of the
  inherited context window instead of the whole of it, so auto-compaction
  finishes before the provider's hard limit is reached. The reduction applies to
  the reported provider window and to the 262_144 fallback when a provider
  reports none. An explicit (non-inheriting) Context Length stays literal.
- **Fix:** added `INHERITED_CONTEXT_HEADROOM_PERCENT = 80` in
  `src/config/mod.rs` and `AgentEngineInner::apply_context_headroom` in
  `src/agent/mod.rs`, applied at the end of `effective_context_length`. That
  value feeds both the compaction budget and the telemetry `context_limit`, so
  the context gauge in `src/components/MainContent.tsx` and the Context Length
  field in `src/components/SettingsModal.tsx` now display the same reduced cap
  the agent compacts against, with explanatory text in both. The auto-compaction
  marker now reads "80% of the working window". A window too small for the
  reservation is returned unscaled rather than zero, since `effective_ctx == 0`
  disables compaction entirely.
- **Verification:** `cargo test --no-fail-fast` passes — 61 lib tests, plus 5,
  5, 1, 2, and 15 integration tests, 0 failures. `inherited_context_reserves_
  headroom_below_provider_window` covers the reported-window, fallback, and
  explicit-window cases; `context_headroom_never_collapses_a_tiny_window_to_zero`
  covers the guard; `auto_compaction_triggers_at_80_percent_and_preserves_recent_
  tool_pairs` still compacts and now asserts the new marker text. `npm run
  build` succeeds and `npm run test` passes 54/54. Not verified: an end-to-end
  long run against a real provider that overflows without the headroom, and the
  native bundle (`npm run tauri build`).
- **Done when:**
  - `effective_context_length` returns 80% of the inherited window, including
    the fallback path. ✓
  - Telemetry `context_limit`, the context gauge, and Settings report the
    reduced cap. ✓
  - Tests cover the reported-window, fallback, explicit-window, and tiny-window
    cases. ✓
  - A long run against a real provider completes without a context overflow.
- **Target:** 0.1.18.

---
