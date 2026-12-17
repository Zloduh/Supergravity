# Supergravity Agent Tool Inventory

The complete map of tools the in-app Supergravity agent owns. This is the
agent's self-knowledge: when a user asks "can you do X?" or "use Y to Z",
consult this map first instead of guessing whether a tool exists.

The authoritative list is generated at runtime from the same definitions the
model receives (`build_tool_definitions` in `src/agent/mod.rs`), and every
conversation's system prompt carries a `<tool_inventory>` block built from it.
A drift-guard test (`system_prompt_names_every_tool_the_model_receives`) fails
the build if a tool exists but is not named in the prompt. So this file and the
runtime inventory cannot drift apart silently.

Tools split into two sets:

- **Always available** — present in every conversation, including read-only ones.
- **Write-enabled** — present only when the conversation has write tools enabled.

MCP tools, when a server is connected, are named `mcp__<server>__<tool>` and are
not part of the built-in set below. When more than 12 MCP tools are connected,
only the top request-matched and recently activated tools (up to 15 active in
LRU order) are attached per turn; call `search_mcp_tools` to discover and
activate additional MCP tools on demand.

## Always available

### Files and search
- `read_file` — Read the contents of a file on disk. Supports optional StartLine, EndLine, and ByteOffset.
- `search_files` — Search for text patterns or file names in a directory using ripgrep/ignore rules.
- `search_web` — Search the web using a configured SearXNG instance. Returns the top results as markdown (title, URL, snippet).
- `fetch_url` — Fetch content from a URL. HTML pages are converted to readable markdown with the page title and source URL; other content types are returned as-is. Respects internet_access_policy (deny/ask/allow).
- `search_skills` — Search installed skills by keyword or task description and return matching skill names, descriptions, and `SKILL.md` paths for on-demand loading via `read_file`.
- `search_mcp_tools` — Search connected MCP server tools by keyword, server ID, or capability and dynamically activate the top matches into the active tool list for subsequent turns.

### Terminal and TUI co-presence
- `read_terminal` — Read incremental output from a terminal owned by this conversation. Without TerminalId, resolves the UI-focused terminal and reports the resolution; if several candidates exist without focus, returns them instead of guessing. Since accepts "last" or a byte offset; WaitMs is bounded to 10000 and Match is literal.
- `wait_for_terminal_change` — Wait for the next debounced rendered-screen change (with `maxWait` anti-starvation cap) on a terminal owned by this conversation. Returns the fingerprint and, when `IncludeScreen: true`, the live screen snapshot in the same call.
- `terminal_selection` — Retrieve the current user-selected text from a terminal owned by this conversation. Returns an empty selection when nothing is selected; never returns cached text.
- `get_terminal_screen` — Get a bounded snapshot of the live xterm.js screen including active buffer, terminal modes (`DECCKM`, bracketed paste, mouse), `human_idle_ms`, OSC 133 `shell_state`, and `fingerprint`. Supports `SinceFingerprint` compact diffs, `IncludeRowNumbers`, and `TrimTrailingSpaces`.
- `highlight_terminal_region` — Highlight a row/column range in the live terminal viewport with an optional floating caption (read-only visual pointer; works even in `Watch` mode).
- `capture_terminal_image` — Cross-platform PNG capture of the live xterm viewport (preserving ANSI/256/RGB colors, inverse, cursor, and optional row/column rulers), persisted to the conversation brain directory.
- `watch_terminal` — Zero-token async watcher waking on OSC 133 command completion (`command_exit` / `non_zero_exit`) or regex/literal `Pattern` matches across both ANSI-stripped output and rendered TUI screens; respects Stop cancellation immediately.
- `identify_terminal_app` — Identify which registered TUI application is shown in a terminal owned by this conversation, and return its modes and keybindings. Fetches a live screen snapshot and matches it against the built-in TUI app registry (vim, k9s, htop, lazygit in the first pass). Returns the matched app with evidence, or an honest unknown listing the apps scanned; it never guesses.
- `detect_terminal_mode` — Detect the input mode of the TUI application shown in a terminal owned by this conversation (vim normal/insert/visual/command, k9s search/filter, htop search/setup, lazygit menu/logging). Fetches a live screen snapshot, identifies the app via the built-in TUI app registry, then matches the screen against that app's mode patterns. Returns the mode with evidence, or an honest unknown listing the candidates considered; it never guesses.
- `extract_terminal_regions` — Extract the named regions of the TUI application shown in a terminal owned by this conversation (vim status line and command line, k9s breadcrumb, resource table, and command bar, htop header, process list, and function bar, lazygit tab bar, main panel, and bottom bars). Fetches a live screen snapshot, identifies the app via the built-in TUI app registry, then slices each registered region out of the screen by row and column bounds, scaling to the actual screen height. Returns the app name and the extracted region texts, or an empty result when the app is unknown; it never guesses.

### Interaction and planning
- `ask_question` — Ask the user an interactive multiple-choice question in the chat UI and wait for their selection.
- `manage_acceptance_criteria` — Add, update, or list acceptance criteria (success conditions) that persist across context compaction.

## Write-enabled

### Files and shell
- `write_file` — Create or overwrite/append a file on disk. When creating an implementation plan or artifact, pass ArtifactMetadata (Summary, UserFacing, RequestFeedback).
- `edit_file` — Replace an exact target string in a file with a replacement string.
- `run_command` — Execute a shell command in the workspace. Can run synchronously or background as a daemon/async task.
- `manage_task` — Manage background commands: list, status, send_input, or kill.

### Terminal input
- `write_terminal` — Send raw `Data` and/or mode-aware semantic `Keys` (auto DECCKM arrows, `Enter`, `Ctrl+<key>`, `Alt+<key>`, `F1`–`F12`, and interruptible paced `Wait:<ms>` delays) to a terminal owned by this conversation. Supports `ExpectBuffer`, `WaitForChangeMs`, and `IncludeScreen`; enforces `Watch` (`read_only`), `Co-pilot` (approval card), and human preemption (`human_took_control`).
- `terminal_selection_writeback` — Stage a replacement for the current terminal selection in the unsent chat composer only. Mode replace_draft stages into an empty draft or replaces one unique matching excerpt already there; it refuses to overwrite unrelated draft text. Mode append adds a separate proposal. This never writes to the PTY and never sends the message.
- `open_terminal` — Open an interactive PTY terminal in the Aux Pane Terminal tab (and optionally run a command inside it, e.g. tail -f or a dev server) so the user can monitor and interact with it live.

### Subagents and swarm
- `invoke_subagent` — Launch a child subagent (e.g. self, research, browser, or custom) with its own isolated context.
- `define_subagent` — Define a new reusable subagent type.
- `send_message` — Send a follow-up message to an existing subagent conversation and get its response.
- `manage_subagents` — List or terminate active subagents.
- `schedule` — Schedule a one-shot timer (DurationSeconds) or recurring cron job (CronExpression) that triggers an automated agent prompt.
- `swarm` — Manage the multi-agent swarm working on the shared message board (status, models, add, model, kill, title).

## Keeping this map current

When you add, remove, or rename a tool in `build_tool_definitions`:

1. The `<tool_inventory>` block in every system prompt updates automatically —
   it is generated from the same source.
2. The drift-guard test forces the prompt to name the new tool, so you cannot
   ship a tool the agent does not know it has.
3. Update this file to match, so the on-demand reference stays truthful.