# TUI app registry

A registry of known terminal user interface (TUI) applications that the
agent can consult to know which app it is looking at and what its screen
means.

The registry is product knowledge, not user settings: it is a compiled-in
static table, not a runtime config file. Detection is a pure function of a
screen snapshot plus the registry. Unknown apps are reported as unknown,
never guessed.

First-pass coverage: vim, k9s, htop, lazygit. Later entries build on this:
input-mode detection (entry 2) reads `modes`, screen-region parsing
(entry 3) reads `regions`, the co-presence loop (entry 6) reads everything.

## Schema

Each app definition carries:

- `name` — the app's canonical name as it appears in screens and docs.
- `detection` — ordered patterns matched against screen lines. Each pattern
  has a `pattern` (regex) and a `weight`. The first app whose patterns match
  wins; the matched line is returned as evidence.
- `modes` — named modes with a detection pattern each (used by entry 2).
- `keybindings` — semantic action names mapped to raw keystroke sequences
  (used by entries 5 and 6).
- `regions` — named screen regions with row/column bounds (populated by
  entry 3; empty in the first pass).

## Detection

`detect_app(snapshot)` scans the snapshot's `viewport_text` line by line
against every app's patterns. It returns:

- `Some(app, evidence)` when at least one pattern matches, with the matched
  line and pattern as evidence.
- `None` when nothing matches, listing the apps that were scanned.

Detection never guesses. A screen that matches no registered app is
reported as an unknown app, not as the closest known one.

## Agent surface

The `identify_terminal_app` tool fetches a live screen snapshot for a
terminal and runs detection, returning the app definition (modes,
keybindings) or an honest "unknown" with the scanned app list.

## Tests

Rust unit tests feed synthetic screen text for each registered app and mode
and assert detection, plus a negative test asserting an unregistered screen
returns `None`.