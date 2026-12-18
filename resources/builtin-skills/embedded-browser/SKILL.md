---
name: embedded-browser
description: >-
  Guides agents on using Supergravity's built-in embedded Aux Pane browser
  (`open_browser` and `mcp__browser__*` tools) for live web preview, DOM
  inspection, console error debugging, and UI interaction.
---

# Embedded Aux Pane Browser

Supergravity includes a built-in native browser in the Aux Pane (`Browser` tab)
exposed as the in-process `"browser"` MCP server (`mcp__browser__*`) and the
`open_browser` tool.

## When to use which tool

- **Fast text lookup (`search_web`, `fetch_url`):** Use for documentation or
  plain text retrieval that does not require JavaScript rendering or visual UI.
- **Embedded Aux Pane Browser (`open_browser` / `mcp__browser__*`):** Default
  for `localhost` dev-server previews, SPAs, console error inspection, DOM
  interaction, and visual screenshots. Works with zero external Chrome setup.
- **External `chrome-devtools` MCP:** Only when the user explicitly requests
  Chrome extension testing or external Chrome profile cookies/memory profiling.

## Standard interaction workflow

1. Open or navigate: call `open_browser(Url)` (or `mcp__browser__navigate_page`).
2. Inspect structure: call `mcp__browser__take_snapshot` to get a compact
   DOM/accessibility tree with numeric `uid`s on interactive elements.
3. Interact: call `mcp__browser__click(uid=...)`, `mcp__browser__fill(uid=..., value=...)`,
   or `mcp__browser__press_key(key=...)`.
4. Verify: call `mcp__browser__get_console_logs` for runtime JS errors and
   `mcp__browser__take_screenshot` when visual verification is needed.
