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

Entries 13–20 (e2e test fixes, CI release gate, e2e browser docs,
`compact_mode` wiring, and the file-boundary / denylist / sandbox-scope
security fixes) were implemented and verified 2026-12-13; they are queued in
[COMPLETED_BACKLOG.md](COMPLETED_BACKLOG.md) awaiting release sign-off.
Apart from the entry 12 big story above, no other unimplemented feature
requests remain from the reviewed queue.

### 21. Settings UI truthfulness: settings that exist but are not exposed

- **Environment:** observed 2026-12-13 on macOS (arm64) against commit
  `34002f3` (v0.1.21). Full audit with file:line evidence:
  `SETTINGS_AUDIT.md` in the active session's brain directory (settings-vs-UI
  audit produced by a delegated read-only codebase sweep).
- **What:** make every setting the UI shows actually work, and every setting
  that works reachable from the UI. Three verified defects plus cleanup:
  1. `ui.compact_mode` — state, config load, and save all exist
     (`SettingsModal.tsx:144,212,367`) and the value is consumed
     (`MainContent.tsx:671,1366,1521`), but no rendered control ever calls
     `setCompactMode`; the setting cannot be changed from the UI. Fix: add a
     toggle mirroring the `enableStreaming` pattern, with a test that fails
     before the fix (the entry-16 test only covered rendering, not the
     control's existence).
  2. `terminal.scrollback` — the Settings control exists and saves, but
     nothing reads it; `TerminalViewport.tsx:317` hardcodes 5000. Either wire
     the reader or remove the control.
  3. Eight dead fields declared in `src/types/config.ts` and
     `src/config/mod.rs` but never read or written by any code path:
     `ui.sidebar_width`, `ui.terminal_height`, `ui.artifact_panel_width`,
     `ui.animations_enabled`, `agent.browser_allowlist`,
     `terminal.font_size`, `terminal.font_family`, `terminal.theme`.
     Recommendation: delete (verify unknown-key tolerance on config load
     first; no migration code expected).
  4. Follow-ups to scope separately: `mcp.auto_connect` has explanatory text
     in the MCP tab but no toggle; `llm.default_model` is read as fallback
     with no writer; backend-only settings (`skills.directories`,
     `terminal.args/env/cwd`, provider `enabled`/`headers`) should be either
     exposed or documented as config-file-only.
- **Why:** the v0.1.21 changelog claims the compact mode setting "now works"
  and can be toggled in Settings; it cannot. Users changing scrollback see no
  effect. Dead fields accumulate in config.toml forever. This is the
  "stored flags invisible in the UI" class of bug the project instructions
  already warn about.
- **Decision:** agreed 2026-12-13 as the 0.1.22 candidate scope (phases: fix
  compact_mode + scrollback, delete dead fields, then decide the follow-ups).
  Implementation to be delegated; verification stays with the reviewing agent
  (independent test runs and diff review before any release step).
- **Done when:** compact_mode toggle exists and a pre-fix-failing test proves
  it flips the saved config value; scrollback control is wired or removed;
  the eight dead fields are gone from both config definitions with tests and
  build green; no version bump or changelog happens without the reviewer's
  sign-off.
- **Target:** unscheduled; candidate for 0.1.22 once implemented and
  verified.

## Deferred work from the TUI co-presence sprint

These entries were agreed during the co-presence sprint and are not yet
implemented. The six sprint features themselves are verified and queued in
[COMPLETED_BACKLOG.md](COMPLETED_BACKLOG.md).
