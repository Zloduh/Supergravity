# Completed backlog work

This is the engineering queue for verified fixes and features that are waiting
for a release. The versioned `CHANGELOG.md` and published GitHub Release are the
permanent records after publication.

## Pending release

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

