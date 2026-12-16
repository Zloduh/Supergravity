# Backlog

Agreed work that is not yet implemented. Verified work waiting for release is
tracked in [COMPLETED_BACKLOG.md](COMPLETED_BACKLOG.md).

Entries whose behavior depends on the machine (terminal rendering, OS
services, installed tools) must carry an **Environment:** line recording the
OS, tool versions, and where the observation was made. One machine's
observation is not a universal claim; see entry 10 for why.

## Prioritized bugs

1. **B5 — Vision capability detection misses flat model payloads (Splash).**
   Implemented 2026-06-30; tracked in
   [COMPLETED_BACKLOG.md](COMPLETED_BACKLOG.md) pending release.

2. **B6 — Stop / interrupt does not halt a running turn; queued tool calls
   keep draining.** Implemented 2026-12-16 on branch
   `feat/tui-registry-living-notebook`; tracked in
   [COMPLETED_BACKLOG.md](COMPLETED_BACKLOG.md) pending release.

3. **B7 — Approval prompts stack, go stale, and re-ask while already waiting on
   one** (including the two adjacent defects: global `command_allowlist` under
   `always_ask` + per-card "Always allow", and empty descriptions on
   `search_web`/`fetch_url` approval cards). Implemented 2026-12-16 on branch
   `feat/tui-registry-living-notebook`; tracked in
   [COMPLETED_BACKLOG.md](COMPLETED_BACKLOG.md) pending release. Full bug report:
   [docs/bugs/2026-12-16-approval-prompts-stack-and-timeout.md](bugs/2026-12-16-approval-prompts-stack-and-timeout.md).

4. **B8 — `--screenshot` is a silent no-op on Windows and macOS** (plus unused
   `thiserror` crate cleanup). Implemented 2026-12-17 on branch
   `feat/tui-registry-living-notebook`; tracked in
   [COMPLETED_BACKLOG.md](COMPLETED_BACKLOG.md) pending release. Verified
   fail-loud non-zero exit on macOS; Linux WebKitGTK capture and Windows exit
   behavior remain to be confirmed in CI on those platforms.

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
- **Residual work after this implementation:** `k9s 0.51.0` detection was
  live-verified on 2026-12-17 against an isolated PTY fixture (throwaway
  kubeconfig pointing at `127.0.0.1:1`), and color-aware detection via
  `viewport_colors` (`DetectionPattern.colors`) + real `k9s 0.51.0` and `btop`
  layout patterns were added. `btop` is not installed on this host, so live
  `btop` binary capture remains unverified; the "eyes" piece ships as LLM
  reasoning over text + color indices, not pixel-level vision.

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
