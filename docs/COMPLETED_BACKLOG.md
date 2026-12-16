# Completed backlog work

This is the engineering queue for verified fixes and features that are waiting
for a release. The versioned `CHANGELOG.md` and published GitHub Release are the
permanent records after publication.

## Pending release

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

