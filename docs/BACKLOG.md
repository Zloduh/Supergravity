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

3. **B6 — Stop / interrupt does not halt a running turn; queued tool calls
   keep draining.** Sending "stop" mid-turn does not cancel the agent. The
   turn keeps executing its queued tool calls, the stop is not acknowledged
   in chat, and the user has no way to halt except closing the application.
   Observed 2026-12-16 in this session: after "lets test fire the terminal",
   the agent kept chaining a dozen tool calls and ran from firing the terminal
   toward a git release without approval; the user's STOP went unanswered and
   they had to close the app.
   - **Environment:** macOS, Supergravity desktop app, local checkout
     `feat/tui-registry-living-notebook`. Observed live in-chat 2026-12-16.
   - **What:** make stop/interrupt a real runtime gate, not just a prompt
     instruction. Two layers must be separated and both enforced:
     1. **Approval is already gated** — the `always_ask` permission preset
        intercepts each tool call and waits for the user (confirmed live: a
        `cat` of config.toml was blocked with "the user rejected it"). This
        layer works.
     2. **Stop is not gated** — a stop the user sends is only more input at
        the instruction layer; nothing in the runtime cancels the in-flight
        tool-call queue, so the batch drains and the stop is seen only when
        the model next yields. Batching makes it worse: a stop issued
        mid-batch has nothing to interrupt until the whole batch completes.
   - **Why:** stop-means-stop is the most basic control contract an agentic
     IDE has. A stop that doesn't stop is destructive-adjacent (it can keep
     mutating state past the user's intent) and silent (no "stopping…"
     acknowledgement, so the user can't tell whether it registered). The
     prompt-level guardrails in AGENTS.md are advisory — they shape intent but
     cannot halt an intention already in motion; enforcement has to live at
     the point where a tool call is about to execute.
   - **Decision:** agreed 2026-12-16 to record and solve later, not scheduled.
     No code changed for this yet.
   - **Next:** read the interrupt/cancel path (frontend stop control → Tauri
     command → agent task cancellation → tool-call queue drain) and the
     approval gate, and confirm where stop is (not) checked before a tool call
     executes. Then design the fix so stop cancels the queue and is
     acknowledged, mirroring how `always_ask` gates each call.
   - **Target:** unscheduled, solve later.

## Prioritized feature requests

### 12. TUI registry: from a glued shelf to a living notebook (big story)

Implemented 2026-12-13 on branch
`feat/tui-registry-living-notebook`; tracked in
[COMPLETED_BACKLOG.md](COMPLETED_BACKLOG.md) pending release.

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
- **Residual work after this implementation:** k9s 0.51.0 and btop detection
  patterns are unit-tested against synthetic screens only — entry 9 live
  testing must confirm them on real screens (isolated fixtures per
  AGENTS.md). Detection does not yet use the new `viewport_colors` data;
  color-aware patterns are a possible follow-up. The "eyes" piece ships as
  LLM reasoning over text + color indices, not pixel-level vision.

Entries 13–20 (e2e test fixes, CI release gate, e2e browser docs,
`compact_mode` wiring, and the file-boundary / denylist / sandbox-scope
security fixes) were implemented, verified, and published in the v0.1.22
release on 2026-12-13.
Apart from the entry 12 big story above, no other unimplemented feature
requests remain from the reviewed queue.

Entries 21–28 from the 2026-12-13 full-repo audit (settings UI truthfulness,
agent truncation panics, permission-boundary holes, workspace-hook trust,
skill startup resilience, conversation-store fixes, terminal lifecycle, and
the MCP/LLM/file-search robustness cluster) were implemented, verified, and
published in the v0.1.22 release on 2026-12-13.

## Deferred work from the TUI co-presence sprint

These entries were agreed during the co-presence sprint and are not yet
implemented. The six sprint features themselves are verified and queued in
[COMPLETED_BACKLOG.md](COMPLETED_BACKLOG.md).
