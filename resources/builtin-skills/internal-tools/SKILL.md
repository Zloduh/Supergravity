---
name: internal-tools
description: >-
  Reference for Supergravity's built-in agent tools, parameter casing, and
  availability. Use when choosing or calling an agent tool.
---

# Internal agent tools

This manifest covers the 38 static tools defined by
`build_tool_definitions` in `src/agent/mod.rs`. Parameters preserve the exact
schema casing. `[]` marks fields on each array item; a dot marks fields of a
nested object. Required status applies to the object containing that field.

## Always available (23)

| Tool | Required parameters | Optional parameters | Available when |
| --- | --- | --- | --- |
| `read_conversation_history` | `conversation_id` | `offset`, `limit` | `always` |
| `read_file` | `Path` | `MaxChars`, `StartLine`, `EndLine`, `ByteOffset` | `always` |
| `search_files` | `directory`, `pattern` | `MaxResults`, `file_pattern` | `always` |
| `git_status` | — | `Directory` | `always` |
| `git_diff` | — | `Directory`, `Staged`, `Paths` | `always` |
| `search_web` | `query` | `domain` | `always` |
| `fetch_url` | `url` | `max_chars` | `always` |
| `read_terminal` | — | `TerminalId`, `Since`, `WaitMs`, `Match`, `MaxChars` | `always` |
| `wait_for_terminal_change` | — | `TerminalId`, `TimeoutMs`, `IncludeScreen`, `MaxChars`, `SinceFingerprint`, `RowStart`, `RowEnd`, `ColStart`, `ColEnd` | `always` |
| `terminal_selection` | — | `TerminalId` | `always` |
| `get_terminal_screen` | — | `TerminalId`, `MaxChars`, `SinceFingerprint`, `IncludeRowNumbers`, `TrimTrailingSpaces`, `RowStart`, `RowEnd`, `ColStart`, `ColEnd`, `Find` | `always` |
| `highlight_terminal_region` | `Path[].Row`, `Path[].Col` | `TerminalId`, `RowStart`, `RowEnd`, `ColStart`, `ColEnd`, `Path`, `Color`, `Label`, `DurationMs` | `always` |
| `capture_terminal_image` | — | `TerminalId`, `IncludeRuler`, `RowStart`, `RowEnd`, `ColStart`, `ColEnd` | `always` |
| `watch_terminal` | — | `TerminalId`, `WaitFor`, `Pattern`, `TimeoutMs`, `IncludeScreen`, `MaxChars` | `always` |
| `identify_terminal_app` | — | `TerminalId`, `MaxChars` | `always` |
| `detect_terminal_mode` | — | `TerminalId`, `MaxChars` | `always` |
| `extract_terminal_regions` | — | `TerminalId`, `MaxChars` | `always` |
| `tui_registry_list` | — | — | `always` |
| `tui_registry_add` | `name`, `detection`, `detection[].pattern`, `detection[].weight`, `modes`, `modes[].name`, `modes[].detect`, `keybindings[].action`, `keybindings[].keys`, `regions[].name`, `regions[].row_start`, `regions[].row_end` | `detection[].colors`, `keybindings`, `regions`, `regions[].col_start`, `regions[].col_end`, `regions[].anchor` | `always` |
| `tui_registry_remove` | `name` | — | `always` |
| `ask_question` | `questions`, `questions[].question`, `questions[].options` | `questions[].is_multi_select` | `always` |
| `search_skills` | `Query` | `Limit` | `always` |
| `search_mcp_tools` | `Query` | `Server`, `Limit` | `always` |

## Available only when `enable_write` is true (15)

| Tool | Required parameters | Optional parameters | Available when |
| --- | --- | --- | --- |
| `write_file` | `Path`, `Content` | `Overwrite`, `Append`, `ArtifactMetadata`, `ArtifactMetadata.Summary`, `ArtifactMetadata.UserFacing`, `ArtifactMetadata.RequestFeedback` | `enable_write` |
| `edit_file` | `Path`, `Edits[].Target`, `Edits[].Replacement` | `Target`, `Replacement`, `Edits` | `enable_write` |
| `run_command` | `CommandLine`, `WaitMsBeforeAsync`, `toolSummary` | `IsDaemon` | `enable_write` |
| `manage_task` | `Action` | `TaskId`, `Input` | `enable_write` |
| `write_terminal` | `WaitUntil.Pattern`, `RequireScreen.Pattern`, `ForbidScreen.Pattern` | `TerminalId`, `Data`, `Keys`, `ExpectBuffer`, `WaitUntil`, `WaitUntil.TimeoutMs`, `WaitUntil.RowStart`, `WaitUntil.RowEnd`, `WaitUntil.ColStart`, `WaitUntil.ColEnd`, `OnTimeout`, `RequireScreen`, `RequireScreen.RowStart`, `RequireScreen.RowEnd`, `RequireScreen.ColStart`, `RequireScreen.ColEnd`, `ForbidScreen`, `ForbidScreen.RowStart`, `ForbidScreen.RowEnd`, `ForbidScreen.ColStart`, `ForbidScreen.ColEnd`, `WaitForChangeMs`, `IncludeScreen`, `MaxChars`, `SinceFingerprint`, `IncludeRowNumbers`, `RowStart`, `RowEnd`, `ColStart`, `ColEnd`, `Find` | `enable_write` |
| `terminal_selection_writeback` | `Replacement`, `Mode` | `TerminalId` | `enable_write` |
| `open_terminal` | — | `Command`, `Cwd`, `TerminalId` | `enable_write` |
| `open_browser` | `Url` | `PageId`, `NewTab` | `enable_write` |
| `invoke_subagent` | `TypeName`, `Role`, `Prompt` | `Model`, `Workspace` | `enable_write` |
| `define_subagent` | `Name`, `Description`, `SystemPrompt` | `EnableWriteTools`, `EnableMCPTools` | `enable_write` |
| `send_message` | `Recipient`, `Message` | — | `enable_write` |
| `manage_subagents` | `Action` | `ConversationIds` | `enable_write` |
| `schedule` | — | `Action`, `TaskId`, `Name`, `Prompt`, `DurationSeconds`, `CronExpression`, `Enabled`, `Skill`, `Model`, `IsDaemon` | `enable_write` |
| `swarm` | `action` | `name`, `brief`, `workspace`, `title` | `enable_write` |
| `manage_acceptance_criteria` | `action` | `id`, `description`, `completed` | `enable_write` |

`run_command` requires all three of `CommandLine`, `WaitMsBeforeAsync`, and
`toolSummary`; the final parameter is camelCase while the first two are
PascalCase.

`edit_file` takes either `Target` + `Replacement` (one edit) or `Edits` (several
edits to one file, applied in order against the running result; if any edit
fails nothing is written). `Edits[].Target` and `Edits[].Replacement` are
required on each item. `git_status` and `git_diff` are read-only and need no
approval.

Read-only calls (`read_file`, `search_files`, `git_status`, `git_diff`) that
start a turn's tool batch run in parallel; the batch stops being parallel at the
first other call, so reads that follow a write still see the write. A loop
guard appends a `[Loop Guard: ...]` note to a result when the same call returns
the same output 3 times, two calls alternate unchanged, or 5 calls in a row
fail — change approach when you see it.

Output caps: `read_file` without a line range returns at most `MaxChars`
(default 16000, hard cap 50000) characters; `search_files` returns at most
`MaxResults` (default 100) matches; `run_command` returns at most ~30000
characters of output (head and tail kept, middle omitted). Oversized results
carry an explicit truncation marker — treat the marker as authoritative and
re-query with a narrower range, limit, or pattern instead of assuming the
result was complete.

## Dynamic MCP tools

`mcp__<server>__<tool>` entries are added dynamically only when `enable_mcp` is
true. Their names and parameter schemas come from the configured MCP servers,
so they are not part of the 38 static tools above. When more than 12 MCP tools
are connected, only the top request-matched and recently activated MCP tools
(capped at 15 active schemas in LRU order) are attached per turn; call
`search_mcp_tools` to discover and activate additional tools on demand.

## Subagent tool availability

The built-in subagent presets use these tool gates:

| Preset | `enable_write_tools` | `enable_mcp_tools` |
| --- | --- | --- |
| `self` | `true` | `true` |
| `research` | `false` | `false` |
| `browser` | `false` | `true` |

`define_subagent` accepts optional `EnableWriteTools` and `EnableMCPTools`
arguments; when omitted, both default to `true`.
