# Supergravity CLI (`supergravity`) Reference

The Supergravity CLI is built into the Supergravity desktop binary: the same
executable that launches the app also runs agent tasks and queries
configuration directly from the terminal. The authoritative reference is the
binary's own help output:

```bash
supergravity --help
```

## 1. Subcommands

-   `supergravity` — launch the Tauri desktop app.
-   `supergravity run "<prompt>"` — run an agent task from the terminal;
    prints the final assistant message when the task completes.
-   `supergravity projects` — list configured multi-folder projects.
-   `supergravity skills` — list discovered `SKILL.md` skills.
-   `supergravity --version` — print the version.
-   `supergravity --screenshot <out.png>` — capture a desktop window
    screenshot (Linux only).

If `supergravity` is not on your `PATH`, invoke the built binary directly,
e.g. `./target/release/supergravity` from a source checkout.

## 2. Configuration

The CLI has no separate settings file — it uses the same app configuration as
the desktop application (`config.toml` in the platform config directory, and
`~/.supergravity/` for skills, plugins, and MCP servers). See
`references/app.md` for the configuration surface.

## 3. Implementation

The subcommand handling lives in `src/main.rs` (argument parsing before the
Tauri runtime starts). When the user asks about CLI behavior, inspect
`src/main.rs` for current behavior rather than treating this reference as
authoritative.