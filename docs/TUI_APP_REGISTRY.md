# TUI app registry

A registry of known terminal user interface (TUI) applications that the
agent can consult to know which app it is looking at and what its screen
means.

Built-in defaults (`vim`, `k9s`, `btop`) are compiled in, and custom apps can
be persisted at runtime via `tui_registry_add` / `tui_registry_remove` into
`tui_registry.json` next to `config.toml`. Detection is a pure function of a
screen snapshot (text + optional foreground colors) plus the registry. Unknown
apps are reported as unknown, never guessed.

## Schema

Each app definition carries:

- `name` — the app's canonical name as it appears in screens and docs.
- `detection` — patterns matched against screen lines. Each pattern has a
  `pattern` (regex), a `weight`, and optional `colors` (ANSI foreground color
  indices). Weights are summed per app and the **highest total weight** wins;
  matched lines are returned as evidence.
- `modes` — named modes with a detection regex each. Non-`normal` modes are
  evaluated in declared order (put the most specific modes first, e.g.
  `game_over` before `paused` / `running`); `normal` is checked last as the
  catch-all.
- `keybindings` — semantic action names mapped to raw keystroke sequences.
- `regions` — named screen regions with 0-based inclusive `row_start`,
  `row_end`, optional `col_start` / `col_end`, and optional `anchor`:
  - `top` (default) — fixed 0-based rows from the top of the viewport.
  - `bottom` — anchored to the bottom of the viewport using 24-row reference
    offsets (e.g. row `23` maps to the last row of any terminal height).
  - `scale` — proportionally scaled by `actual_rows / 24` (for full-height
    dashboards such as `btop`).

## Detection

`detect_app_with_colors(registry, viewport_text, viewport_colors)` scans the
snapshot line by line against every app's patterns and picks the app with the
highest total matched weight. It returns:

- `Some(app)` with `confidence` and evidence when at least one pattern matches.
- `None` when nothing matches, listing the apps that were scanned.

Detection never guesses. A screen that matches no registered app is
reported as an unknown app, not as the closest known one.

## Agent surface

- `identify_terminal_app` — detects the active TUI app and returns its modes
  and keybindings (or an honest unknown listing scanned apps).
- `detect_terminal_mode` — detects the active input mode of the matched app.
- `extract_terminal_regions` — extracts each registered region honoring its
  `anchor` (`top`, `bottom`, or `scale`).
- `tui_registry_list`, `tui_registry_add`, `tui_registry_remove` — inspect and
  manage persisted `tui_registry.json` entries.

## Tests

Rust unit tests in `src/terminal/app_registry.rs` verify detection, color-gated
patterns, mode precedence, and `top`/`bottom`/`scale` region extraction across
varying terminal heights.