//! Split out of `agent/mod.rs`: tool_defs.

use super::*;

impl AgentEngineInner {
    pub(super) async fn build_tool_definitions(
        &self,
        enable_write: bool,
        enable_mcp: bool,
    ) -> Vec<ToolDefinition> {
        let mut tools = vec![
            Self::tool_def(
                "read_conversation_history",
                "Read paginated text-only user/assistant turns from another conversation by conversation_id. Images and raw tool outputs are stripped.",
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "conversation_id": { "type": "string", "description": "ID of the conversation to read" },
                        "offset": { "type": "integer", "description": "0-based turn offset (default 0)" },
                        "limit": { "type": "integer", "description": "Maximum number of turns to return (default 20, max 50)" }
                    },
                    "required": ["conversation_id"]
                }),
            ),
            Self::tool_def(
                "read_file",
                "Read the contents of a file on disk. Supports optional StartLine, EndLine, and ByteOffset. Without a line range, output is capped at MaxChars (default 16000, max 50000) with a truncation marker.",
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "Path": { "type": "string", "description": "Absolute path to the file" },
                        "MaxChars": { "type": "integer", "description": "Max characters to return when no line range is given (default 16000, hard cap 50000)" },
                        "StartLine": { "type": "integer", "description": "1-based start line" },
                        "EndLine": { "type": "integer", "description": "1-based end line" },
                        "ByteOffset": { "type": "integer", "description": "Optional byte offset" }
                    },
                    "required": ["Path"]
                }),
            ),
            Self::tool_def(
                "search_files",
                "Search for text patterns or file names in a directory using ripgrep/ignore rules. At most MaxResults matches are returned (default 100); overflow is reported with a marker.",
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "directory": { "type": "string", "description": "Directory to search" },
                        "pattern": { "type": "string", "description": "Text or regex pattern to search for" },
                        "MaxResults": { "type": "integer", "description": "Maximum number of matches to return (default 100)" },
                        "file_pattern": { "type": "string", "description": "Optional glob pattern for file names" }
                    },
                    "required": ["directory", "pattern"]
                }),
            ),
            Self::tool_def(
                "git_status",
                "Show read-only git working tree status (short format with branch) for the workspace repository. No approval needed; can run in parallel with other read-only calls.",
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "Directory": { "type": "string", "description": "Directory inside the repository (default: workspace)" }
                    }
                }),
            ),
            Self::tool_def(
                "git_diff",
                "Show a read-only git diff of unstaged changes (or staged changes with Staged=true), optionally limited to Paths. Output is capped with head and tail kept. No approval needed; can run in parallel with other read-only calls.",
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "Directory": { "type": "string", "description": "Directory inside the repository (default: workspace)" },
                        "Staged": { "type": "boolean", "description": "Diff staged (index) changes instead of the working tree" },
                        "Paths": { "type": "array", "items": { "type": "string" }, "description": "Optional paths to limit the diff" }
                    }
                }),
            ),
            Self::tool_def(
                "search_web",
                "Search the web using a configured SearXNG instance. Returns the top results as markdown (title, URL, snippet).",
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Search query" },
                        "domain": { "type": "string", "description": "Optional domain filter" }
                    },
                    "required": ["query"]
                }),
            ),
            Self::tool_def(
                "fetch_url",
                "Fetch content from a URL. HTML pages are converted to readable markdown with the page title and source URL; other content types are returned as-is. Respects internet_access_policy (deny/ask/allow).",
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "url": { "type": "string", "description": "URL to fetch" },
                        "max_chars": { "type": "integer", "description": "Maximum characters to return", "default": 8000 }
                    },
                    "required": ["url"]
                }),
            ),
            Self::tool_def(
                "read_terminal",
                "Read incremental output from a terminal owned by this conversation. Without TerminalId, resolves the UI-focused terminal and reports the resolution; if several candidates exist without focus, returns them instead of guessing. Since accepts \"last\" or a byte offset; WaitMs is bounded to 10000 and Match is literal.",
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "TerminalId": { "type": "string", "description": "Optional terminal ID; defaults to the last terminal opened by this conversation." },
                        "Since": {
                            "oneOf": [
                                { "type": "string", "enum": ["last"] },
                                { "type": "integer", "minimum": 0 }
                            ],
                            "description": "Independent incremental cursor or absolute UTF-8 byte offset."
                        },
                        "WaitMs": { "type": "integer", "minimum": 0, "maximum": 10000 },
                        "Match": { "type": "string", "description": "Optional literal text to wait for, up to 256 characters." },
                        "MaxChars": { "type": "integer", "minimum": 1, "maximum": 50000, "default": 8000 }
                    }
                }),
            ),
            Self::tool_def(
                "wait_for_terminal_change",
                "Wait for the next debounced rendered-screen change on a terminal owned by this conversation. The frontend xterm bridge reports a signal when the screen content changes; this blocks until one arrives or the timeout elapses, then returns the fingerprint. Set IncludeScreen=true (optionally with SinceFingerprint and RowStart/RowEnd/ColStart/ColEnd) to also fetch and return the live screen snapshot in the same call. Without TerminalId, resolves the UI-focused terminal and reports the resolution; if several candidates exist without focus, returns them instead of guessing. TimeoutMs defaults to 5000 and is capped at 10000.",
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "TerminalId": { "type": "string", "description": "Optional terminal ID; defaults to the UI-focused terminal for this conversation." },
                        "TimeoutMs": { "type": "integer", "minimum": 0, "maximum": 10000, "default": 5000 },
                        "IncludeScreen": { "type": "boolean", "default": false, "description": "When true, fetch and include the live screen snapshot once the change arrives or the wait times out." },
                        "MaxChars": { "type": "integer", "minimum": 1, "maximum": 40000, "default": 16000, "description": "Maximum viewport characters to return when IncludeScreen is true." },
                        "SinceFingerprint": { "type": "string", "description": "Optional fingerprint from a prior snapshot (use the @-suffixed screen.fingerprint when slicing regions) for compact diffs when IncludeScreen is true." },
                        "RowStart": { "type": "integer", "minimum": 0, "description": "Optional 0-based starting row index (inclusive) when IncludeScreen is true." },
                        "RowEnd": { "type": "integer", "minimum": 0, "description": "Optional 0-based ending row index (inclusive) when IncludeScreen is true." },
                        "ColStart": { "type": "integer", "minimum": 0, "description": "Optional 0-based starting column index (inclusive) when IncludeScreen is true." },
                        "ColEnd": { "type": "integer", "minimum": 0, "description": "Optional 0-based ending column index (inclusive) when IncludeScreen is true." }
                    }
                }),
            ),
            Self::tool_def(
                "terminal_selection",
                "Retrieve the current user-selected text from a terminal owned by this conversation. Without TerminalId, resolves the UI-focused terminal and reports the resolution; if several candidates exist without focus, returns them instead of guessing. Returns an empty selection when nothing is selected; it never returns cached selection text.",
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "TerminalId": { "type": "string", "description": "Optional terminal ID; defaults to the last terminal opened by this conversation." }
                    }
                }),
            ),
            Self::tool_def(
                "get_terminal_screen",
                "Get a bounded snapshot of the live xterm.js screen for a terminal owned by this conversation, including active buffer, terminal modes (DECCKM, bracketed paste, mouse), human_idle_ms, estimated_tick_ms, OSC 133 shell_state, and a screen fingerprint. Pass SinceFingerprint to receive compact changed_rows and changed_cells diffs when cached, RowStart/RowEnd/ColStart/ColEnd to slice a specific region (preventing truncation on wide terminals), IncludeRowNumbers=true for 0-based indexed lines, or TrimTrailingSpaces=true to strip trailing spaces. Without TerminalId, resolves the UI-focused terminal and reports the resolution; if several candidates exist without focus, returns them instead of guessing.",
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "TerminalId": { "type": "string", "description": "Optional terminal ID; defaults to the last terminal opened by this conversation." },
                        "MaxChars": { "type": "integer", "minimum": 1, "maximum": 40000, "default": 16000 },
                        "SinceFingerprint": { "type": "string", "description": "Optional fingerprint from a prior snapshot; when cached, returns compact changed_rows and changed_cells diffs instead of repeating unchanged rows." },
                        "IncludeRowNumbers": { "type": "boolean", "default": false, "description": "When true, prefixes each row with a 0-based row index (e.g. 00: ...) and trims trailing spaces." },
                        "TrimTrailingSpaces": { "type": "boolean", "default": false, "description": "When true, trims trailing spaces on each line." },
                        "RowStart": { "type": "integer", "minimum": 0, "description": "Optional 0-based starting row index (inclusive) to slice." },
                        "RowEnd": { "type": "integer", "minimum": 0, "description": "Optional 0-based ending row index (inclusive) to slice." },
                        "ColStart": { "type": "integer", "minimum": 0, "description": "Optional 0-based starting column index (inclusive) to slice." },
                        "ColEnd": { "type": "integer", "minimum": 0, "description": "Optional 0-based ending column index (inclusive) to slice." },
                        "Find": { "type": "string", "description": "Optional regex (or literal fallback) up to 256 chars; returns up to 64 exact 0-based (row, col, text, fg) matches in found_cells without manual column counting." }
                    }
                }),
            ),
            Self::tool_def(
                "highlight_terminal_region",
                "Highlight a rectangular row/column region OR draw a connected multi-point polyline route (`Path`) in the live terminal viewport with an optional floating label and color so the human can immediately see a target or planned route during co-op debugging. Provide either RowStart+RowEnd (box) or Path (2–64 {Row, Col} waypoints for a connected line). Read-only visual overlay — works even when the terminal is in Watch mode.",
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "TerminalId": { "type": "string", "description": "Optional terminal ID; defaults to the UI-focused terminal for this conversation." },
                        "RowStart": { "type": "integer", "minimum": 0, "description": "0-based starting row index for a rectangular highlight (required unless Path is provided)." },
                        "RowEnd": { "type": "integer", "minimum": 0, "description": "0-based ending row index (inclusive) for a rectangular highlight (required unless Path is provided)." },
                        "ColStart": { "type": "integer", "minimum": 0, "description": "Optional 0-based starting column index for a rectangular highlight." },
                        "ColEnd": { "type": "integer", "minimum": 0, "description": "Optional 0-based ending column index (inclusive) for a rectangular highlight." },
                        "Path": {
                            "type": "array",
                            "minItems": 2,
                            "maxItems": 64,
                            "description": "Optional connected polyline route drawn through 2–64 cell centers (e.g. planned route from head to target or pointer between panes). When provided, RowStart/RowEnd may be omitted.",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "Row": { "type": "integer", "minimum": 0, "description": "0-based screen row index." },
                                    "Col": { "type": "integer", "minimum": 0, "description": "0-based screen column index." }
                                },
                                "required": ["Row", "Col"]
                            }
                        },
                        "Color": {
                            "type": "string",
                            "enum": ["amber", "orange", "cyan", "green", "red"],
                            "description": "Optional highlight accent color (defaults to amber for boxes, orange for paths)."
                        },
                        "Label": { "type": "string", "description": "Optional short caption displayed next to the highlighted region or path." },
                        "DurationMs": { "type": "integer", "minimum": 500, "maximum": 30000, "default": 6000, "description": "How long to display the highlight in milliseconds (500–30000)." }
                    },
                    "required": []
                }),
            ),
            Self::tool_def(
                "capture_terminal_image",
                "Render the live xterm viewport (preserving ANSI/256/RGB colors, geometric block glyphs, inverse video, cursor, and optional row/column rulers) to a PNG file in the conversation's brain directory. Optionally pass RowStart/RowEnd/ColStart/ColEnd to crop to a specific region. Cross-platform on macOS, Windows, and Linux.",
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "TerminalId": { "type": "string", "description": "Optional terminal ID; defaults to the UI-focused terminal for this conversation." },
                        "IncludeRuler": { "type": "boolean", "default": true, "description": "When true, draws 0-based row and column rulers along the edges of the rendered terminal image." },
                        "RowStart": { "type": "integer", "minimum": 0, "description": "Optional 0-based starting row index (inclusive) to crop." },
                        "RowEnd": { "type": "integer", "minimum": 0, "description": "Optional 0-based ending row index (inclusive) to crop." },
                        "ColStart": { "type": "integer", "minimum": 0, "description": "Optional 0-based starting column index (inclusive) to crop." },
                        "ColEnd": { "type": "integer", "minimum": 0, "description": "Optional 0-based ending column index (inclusive) to crop." }
                    }
                }),
            ),
            Self::tool_def(
                "watch_terminal",
                "Wait asynchronously at zero token cost for a terminal event: OSC 133 command completion (command_exit or non_zero_exit), a regex/literal pattern match across both ANSI-stripped output and live rendered TUI screen lines (pattern), or either (any). Respects Stop cancellation immediately and optionally attaches the latest screen snapshot on wake-up.",
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "TerminalId": { "type": "string", "description": "Optional terminal ID; defaults to the UI-focused terminal for this conversation." },
                        "WaitFor": { "type": "string", "enum": ["command_exit", "non_zero_exit", "pattern", "any"], "default": "any", "description": "Which terminal event wakes the watch." },
                        "Pattern": { "type": "string", "description": "Regex or literal substring to match against newly emitted terminal lines (required when WaitFor is pattern)." },
                        "TimeoutMs": { "type": "integer", "minimum": 0, "maximum": 300000, "default": 30000, "description": "Maximum milliseconds to wait (capped at 300000)." },
                        "IncludeScreen": { "type": "boolean", "default": true, "description": "When true, fetch and include the live screen snapshot when the watch finishes." },
                        "MaxChars": { "type": "integer", "minimum": 1, "maximum": 40000, "default": 16000, "description": "Maximum viewport characters to return when IncludeScreen is true." }
                    }
                }),
            ),
            Self::tool_def(
                "identify_terminal_app",
                "Identify which registered TUI application is shown in a terminal owned by this conversation, and return its modes and keybindings. Fetches a live screen snapshot and matches it against the built-in TUI app registry (vim, k9s, htop, lazygit in the first pass). Returns the matched app with evidence, or an honest unknown listing the apps scanned; it never guesses.",
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "TerminalId": { "type": "string", "description": "Optional terminal ID; defaults to the last terminal opened by this conversation." },
                        "MaxChars": { "type": "integer", "minimum": 1, "maximum": 40000, "default": 16000 }
                    }
                }),
            ),
            Self::tool_def(
                "detect_terminal_mode",
                "Detect the input mode of the TUI application shown in a terminal owned by this conversation (vim normal/insert/visual/command, k9s search/filter, htop search/setup, lazygit menu/logging). Fetches a live screen snapshot, identifies the app via the built-in TUI app registry, then matches the screen against that app's mode patterns. Returns the mode with evidence, or an honest unknown listing the candidates considered; it never guesses.",
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "TerminalId": { "type": "string", "description": "Optional terminal ID; defaults to the last terminal opened by this conversation." },
                        "MaxChars": { "type": "integer", "minimum": 1, "maximum": 40000, "default": 16000 }
                    }
                }),
            ),
            Self::tool_def(
                "extract_terminal_regions",
                "Extract the named regions of the TUI application shown in a terminal owned by this conversation (vim status line and command line, k9s breadcrumb, resource table, and command bar, htop header, process list, and function bar, lazygit tab bar, main panel, and bottom bars). Fetches a live screen snapshot, identifies the app via the built-in TUI app registry, then slices each registered region out of the screen by row and column bounds, scaling to the actual screen height. Returns the app name and the extracted region texts, or an empty result when the app is unknown; it never guesses.",
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "TerminalId": { "type": "string", "description": "Optional terminal ID; defaults to the last terminal opened by this conversation." },
                        "MaxChars": { "type": "integer", "minimum": 1, "maximum": 40000, "default": 16000 }
                    }
                }),
            ),
            Self::tool_def(
                "tui_registry_list",
                "List all TUI applications in the registry, including their detection patterns, modes, keybindings, and regions.",
                serde_json::json!({
                    "type": "object",
                    "properties": {}
                }),
            ),
            Self::tool_def(
                "tui_registry_add",
                "Add a new TUI application entry to the registry. The entry is saved to disk and immediately available for detection. Requires at least one detection pattern and one mode.",
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "description": "Unique app name (e.g. \"mytool\")" },
                        "detection": {
                            "type": "array",
                            "description": "Detection patterns: each is a regex matched against a screen line with a weight and optional ANSI foreground color indices",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "pattern": { "type": "string" },
                                    "weight": { "type": "integer" },
                                    "colors": {
                                        "type": "array",
                                        "items": { "type": "integer" },
                                        "description": "Optional foreground color indices from viewport_colors required on the matched line"
                                    }
                                },
                                "required": ["pattern", "weight"]
                            }
                        },
                        "modes": {
                            "type": "array",
                            "description": "Named input modes; each has a name and a regex to detect it",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "name": { "type": "string" },
                                    "detect": { "type": "string" }
                                },
                                "required": ["name", "detect"]
                            }
                        },
                        "keybindings": {
                            "type": "array",
                            "description": "Semantic actions mapped to keystroke sequences",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "action": { "type": "string" },
                                    "keys": { "type": "string" }
                                },
                                "required": ["action", "keys"]
                            }
                        },
                        "regions": {
                            "type": "array",
                            "description": "Named screen regions with 0-based inclusive row/column bounds and optional anchor (top, bottom, or scale)",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "name": { "type": "string" },
                                    "row_start": { "type": "integer" },
                                    "row_end": { "type": "integer" },
                                    "col_start": { "type": "integer" },
                                    "col_end": { "type": "integer" },
                                    "anchor": { "type": "string", "enum": ["top", "bottom", "scale"] }
                                },
                                "required": ["name", "row_start", "row_end"]
                            }
                        }
                    },
                    "required": ["name", "detection", "modes"]
                }),
            ),
            Self::tool_def(
                "tui_registry_remove",
                "Remove a TUI application entry from the registry by name. The change is saved to disk immediately.",
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "description": "Name of the app to remove" }
                    },
                    "required": ["name"]
                }),
            ),
            Self::tool_def(
                "ask_question",
                "Ask the user an interactive multiple-choice question in the chat UI and wait for their selection.",
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "questions": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "question": { "type": "string" },
                                    "options": { "type": "array", "items": { "type": "string" } },
                                    "is_multi_select": { "type": "boolean" }
                                },
                                "required": ["question", "options"]
                            }
                        }
                    },
                    "required": ["questions"]
                }),
            ),
            Self::tool_def(
                "search_skills",
                "Search installed skills by keyword or task description and return matching skill names, descriptions, and SKILL.md paths so you can load the right one with read_file.",
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "Query": { "type": "string", "description": "Keywords or task description to match against installed skills." },
                        "Limit": { "type": "integer", "minimum": 1, "maximum": 20, "default": 6, "description": "Maximum number of matching skills to return." }
                    },
                    "required": ["Query"]
                }),
            ),
            Self::tool_def(
                "search_mcp_tools",
                "Search connected MCP server tools by keyword, server ID, or capability and dynamically activate the top matches into your active tool list for subsequent turns.",
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "Query": { "type": "string", "description": "Keywords or capability description to match against connected MCP tools." },
                        "Server": { "type": "string", "description": "Optional MCP server ID or name filter." },
                        "Limit": { "type": "integer", "minimum": 1, "maximum": 10, "default": 8, "description": "Maximum number of matching MCP tools to return and activate." }
                    },
                    "required": ["Query"]
                }),
            ),
        ];

        if enable_write {
            tools.extend([
                Self::tool_def(
                    "write_file",
                    "Create or overwrite/append a file on disk. When creating an implementation plan or artifact, pass ArtifactMetadata (Summary, UserFacing, RequestFeedback).",
                    serde_json::json!({
                        "type": "object",
                        "properties": {
                            "Path": { "type": "string", "description": "Absolute path to the file" },
                            "Content": { "type": "string", "description": "File contents" },
                            "Overwrite": { "type": "boolean" },
                            "Append": { "type": "boolean" },
                            "ArtifactMetadata": {
                                "type": "object",
                                "properties": {
                                    "Summary": { "type": "string" },
                                    "UserFacing": { "type": "boolean" },
                                    "RequestFeedback": { "type": "boolean" }
                                }
                            }
                        },
                        "required": ["Path", "Content"]
                    }),
                ),
                Self::tool_def(
                    "edit_file",
                    "Replace an exact target string in a file with a replacement string. For several changes to one file, pass Edits (applied in order, all-or-nothing) instead of Target/Replacement.",
                    serde_json::json!({
                        "type": "object",
                        "properties": {
                            "Path": { "type": "string", "description": "Absolute path to the file" },
                            "Target": { "type": "string", "description": "Exact existing text to replace (single edit)" },
                            "Replacement": { "type": "string", "description": "Replacement text (single edit)" },
                            "Edits": {
                                "type": "array",
                                "description": "Multiple replacements for this file, applied in order against the running result; if any fails nothing is written.",
                                "items": {
                                    "type": "object",
                                    "properties": {
                                        "Target": { "type": "string", "description": "Exact existing text to replace" },
                                        "Replacement": { "type": "string", "description": "Replacement text" }
                                    },
                                    "required": ["Target", "Replacement"]
                                }
                            }
                        },
                        "required": ["Path"]
                    }),
                ),
                Self::tool_def(
                    "run_command",
                    "Execute a shell command in the workspace. Can run synchronously or background as a daemon/async task. Returned output is capped at ~30000 chars (head and tail kept, middle omitted with a marker).",
                    serde_json::json!({
                        "type": "object",
                        "properties": {
                            "CommandLine": { "type": "string" },
                            "WaitMsBeforeAsync": { "type": "integer" },
                            "IsDaemon": { "type": "boolean" },
                            "toolSummary": { "type": "string" }
                        },
                        "required": ["CommandLine", "WaitMsBeforeAsync", "toolSummary"]
                    }),
                ),
                Self::tool_def(
                    "manage_task",
                    "Manage background commands: list, status, send_input, or kill.",
                    serde_json::json!({
                        "type": "object",
                        "properties": {
                            "Action": { "type": "string", "enum": ["list", "status", "send_input", "kill"] },
                            "TaskId": { "type": "string" },
                            "Input": { "type": "string" }
                        },
                        "required": ["Action"]
                    }),
                ),
                Self::tool_def(
                    "write_terminal",
                    "Send input to a terminal owned by this conversation. Provide Data (raw text with \\uXXXX, \\xHH (ASCII 00-7F), \\e, \\r, \\n, \\t escapes), Keys (semantic key names such as Up, Down, Left, Right, Enter, Tab, Shift+Tab, Escape, Backspace, Delete, Home, End, PageUp, PageDown, Space, F1-F12, Ctrl+<key>, Alt+<key>, single characters, paced Wait:<ms>ms / Wait:<s>s delays such as Wait:300ms, or inline screen-only Until:<pattern>[@r0:r1[:c0:c1]][;timeout=<ms>ms] reflex steps such as Until:@@5:5:12:12;timeout=3000ms — encoded automatically for the terminal's live DECCKM cursor-key mode and aborted immediately if the user types, switches to Watch, hits Stop, or leaves ExpectBuffer), or both (Data followed by Keys). Unknown parameter keys are rejected with zero bytes written. No newline is appended automatically; use Keys: [\"Enter\"] or \\r. Set ExpectBuffer=\"alternate\" when driving a TUI to prevent keys from leaking into a shell if the TUI exited. Set WaitForChangeMs and IncludeScreen=true to write, wait for the redraw, and return the updated screen in one call. Decoded input is limited to 16000 UTF-8 bytes.",
                    serde_json::json!({
                        "type": "object",
                        "properties": {
                            "TerminalId": { "type": "string", "description": "Optional terminal ID; defaults to the UI-focused terminal for this conversation." },
                            "Data": { "type": "string", "description": "Optional text or documented escape notation for raw input; combined with Keys, at most 16000 UTF-8 bytes after decoding." },
                            "Keys": {
                                "type": "array",
                                "items": { "type": "string" },
                                "description": "Optional ordered list of semantic key names (e.g. [\"Up\"], [\"Enter\"], [\"Ctrl+c\"], or paced delays like [\"p\", \"Wait:300ms\", \"Up\"]) encoded using the terminal's live DECCKM mode."
                            },
                            "ExpectBuffer": {
                                "type": "string",
                                "enum": ["alternate", "normal"],
                                "description": "Optional safety guard: refuse the write with status buffer_mismatch if the terminal is not in the expected buffer."
                            },
                            "WaitUntil": {
                                "type": "object",
                                "description": "Optional local screen-only reflex trigger: watch the live rendered screen at fast-sync cadence until Pattern matches (optionally within RowStart/RowEnd/ColStart/ColEnd), then immediately inject Data/Keys; returns trigger_timeout without writing if TimeoutMs elapses.",
                                "properties": {
                                    "Pattern": { "type": "string", "description": "Regex or literal substring that must appear on the rendered screen before injecting keys." },
                                    "TimeoutMs": { "type": "integer", "minimum": 50, "maximum": 10000, "default": 5000, "description": "Maximum milliseconds to wait for Pattern (50–10000)." },
                                    "RowStart": { "type": "integer", "minimum": 0, "description": "Optional 0-based starting row index (inclusive) for matching." },
                                    "RowEnd": { "type": "integer", "minimum": 0, "description": "Optional 0-based ending row index (inclusive) for matching." },
                                    "ColStart": { "type": "integer", "minimum": 0, "description": "Optional 0-based starting column index (inclusive) for matching." },
                                    "ColEnd": { "type": "integer", "minimum": 0, "description": "Optional 0-based ending column index (inclusive) for matching." }
                                },
                                "required": ["Pattern"]
                            },
                            "OnTimeout": {
                                "type": "array",
                                "items": { "type": "string" },
                                "maxItems": 16,
                                "description": "Optional plain cleanup keys (no Wait:/Until:) sent only when WaitUntil or an inline Until: step times out, replacing the skipped remaining keys, e.g. [\"Escape\"] to close a half-typed prompt or [\"Ctrl+c\"] to stop less +F. Still subject to ExpectBuffer, Watch mode, and human takeover; status stays trigger_timeout."
                            },
                            "RequireScreen": {
                                "type": "object",
                                "description": "Optional precondition: right before sending anything, re-read the screen and refuse the whole write (status precondition_failed, zero bytes) unless Pattern matches within the optional region. Use it so state-toggling keys (pause, play, confirm) are only sent in the state you planned from, e.g. a prompt on the last row. Fails closed if the screen cannot be read.",
                                "properties": {
                                    "Pattern": { "type": "string", "description": "Regex (or literal fallback) up to 256 chars, matched against the region text." },
                                    "RowStart": { "type": "integer", "minimum": 0 },
                                    "RowEnd": { "type": "integer", "minimum": 0 },
                                    "ColStart": { "type": "integer", "minimum": 0 },
                                    "ColEnd": { "type": "integer", "minimum": 0 }
                                },
                                "required": ["Pattern"]
                            },
                            "ForbidScreen": {
                                "type": "object",
                                "description": "Optional precondition: refuse the write (status precondition_failed, zero bytes) if Pattern matches within the optional region, e.g. a modal, quiz or [y/N] prompt you must not type into. Re-checked before OnTimeout keys: if it matches then, the cleanup keys are withheld. Fails closed if the screen cannot be read.",
                                "properties": {
                                    "Pattern": { "type": "string", "description": "Regex (or literal fallback) up to 256 chars, matched against the region text." },
                                    "RowStart": { "type": "integer", "minimum": 0 },
                                    "RowEnd": { "type": "integer", "minimum": 0 },
                                    "ColStart": { "type": "integer", "minimum": 0 },
                                    "ColEnd": { "type": "integer", "minimum": 0 }
                                },
                                "required": ["Pattern"]
                            },
                            "WaitForChangeMs": {
                                "type": "integer",
                                "minimum": 0,
                                "maximum": 10000,
                                "description": "Optional milliseconds (capped at 10000) to wait for the next rendered-screen change after writing."
                            },
                            "IncludeScreen": {
                                "type": "boolean",
                                "default": false,
                                "description": "When true, fetch and return the live screen snapshot after writing (and after WaitForChangeMs if set)."
                            },
                            "MaxChars": {
                                "type": "integer",
                                "minimum": 1,
                                "maximum": 40000,
                                "default": 16000,
                                "description": "Maximum viewport characters to return when IncludeScreen is true."
                            },
                            "SinceFingerprint": {
                                "type": "string",
                                "description": "Optional fingerprint from a prior snapshot; when IncludeScreen is true and the terminal size has not changed, returns compact changed_rows and changed_cells diffs instead of repeating unchanged rows."
                            },
                            "IncludeRowNumbers": {
                                "type": "boolean",
                                "default": false,
                                "description": "When true with IncludeScreen, prefixes each row with a 0-based row index (e.g. 00: ...) and trims trailing spaces."
                            },
                            "RowStart": { "type": "integer", "minimum": 0, "description": "Optional 0-based starting row index (inclusive) when IncludeScreen is true." },
                            "RowEnd": { "type": "integer", "minimum": 0, "description": "Optional 0-based ending row index (inclusive) when IncludeScreen is true." },
                            "ColStart": { "type": "integer", "minimum": 0, "description": "Optional 0-based starting column index (inclusive) when IncludeScreen is true." },
                            "ColEnd": { "type": "integer", "minimum": 0, "description": "Optional 0-based ending column index (inclusive) when IncludeScreen is true." },
                            "Find": { "type": "string", "description": "Optional regex (or literal fallback) up to 256 chars; when IncludeScreen is true, returns up to 64 exact 0-based (row, col, text, fg) matches in found_cells." }
                        }
                    }),
                ),
                Self::tool_def(
                    "terminal_selection_writeback",
                    "Stage a replacement for the current terminal selection in the unsent chat composer only. Mode replace_draft stages into an empty draft or replaces one unique matching excerpt already there; it refuses to overwrite unrelated draft text. Mode append adds a separate proposal. This never writes to the PTY and never sends the message.",
                    serde_json::json!({
                        "type": "object",
                        "properties": {
                            "TerminalId": { "type": "string", "description": "Optional terminal ID; defaults to the focused terminal for this conversation." },
                            "Replacement": { "type": "string", "description": "Proposed replacement text, up to 16000 characters." },
                            "Mode": { "type": "string", "enum": ["replace_draft", "append"], "description": "How to stage the proposal in the composer draft." }
                        },
                        "required": ["Replacement", "Mode"]
                    }),
                ),
                Self::tool_def(
                    "open_terminal",
                    "Open an interactive PTY terminal in the Aux Pane Terminal tab (and optionally run a command inside it, e.g. tail -f or a dev server) so the user can monitor and interact with it live.",
                    serde_json::json!({
                        "type": "object",
                        "properties": {
                            "Command": { "type": "string", "description": "Optional command to run inside the terminal." },
                            "Cwd": { "type": "string", "description": "Optional working directory (defaults to workspace)." },
                            "TerminalId": { "type": "string", "description": "Optional existing terminal ID to reuse and send Command to." }
                        }
                    }),
                ),
                Self::tool_def(
                    "open_browser",
                    "Open a URL in Supergravity's embedded Aux Pane Browser (native webview) and activate browser inspection/interaction MCP tools (take_snapshot, click, fill, take_screenshot, get_console_logs).",
                    serde_json::json!({
                        "type": "object",
                        "properties": {
                            "Url": { "type": "string", "description": "URL to open (http://, https://, or localhost)." },
                            "PageId": { "type": "string", "description": "Optional existing browser pageId to reuse." },
                            "NewTab": { "type": "boolean", "description": "Open in a new browser tab instead of reusing the active tab." }
                        },
                        "required": ["Url"]
                    }),
                ),
                Self::tool_def(
                    "invoke_subagent",
                    "Launch a child subagent (e.g. self, research, browser, or custom) with its own isolated context.",
                    serde_json::json!({
                        "type": "object",
                        "properties": {
                            "TypeName": { "type": "string" },
                            "Role": { "type": "string" },
                            "Prompt": { "type": "string" },
                            "Model": { "type": "string" },
                            "Workspace": { "type": "string" }
                        },
                        "required": ["TypeName", "Role", "Prompt"]
                    }),
                ),
                Self::tool_def(
                    "define_subagent",
                    "Define a new reusable subagent type.",
                    serde_json::json!({
                        "type": "object",
                        "properties": {
                            "Name": { "type": "string" },
                            "Description": { "type": "string" },
                            "SystemPrompt": { "type": "string" },
                            "EnableWriteTools": { "type": "boolean" },
                            "EnableMCPTools": { "type": "boolean" }
                        },
                        "required": ["Name", "Description", "SystemPrompt"]
                    }),
                ),
                Self::tool_def(
                    "send_message",
                    "Send a follow-up message to an existing subagent conversation and get its response.",
                    serde_json::json!({
                        "type": "object",
                        "properties": {
                            "Recipient": { "type": "string" },
                            "Message": { "type": "string" }
                        },
                        "required": ["Recipient", "Message"]
                    }),
                ),
                Self::tool_def(
                    "manage_subagents",
                    "List or terminate active subagents.",
                    serde_json::json!({
                        "type": "object",
                        "properties": {
                            "Action": { "type": "string", "enum": ["list", "kill", "kill_all"] },
                            "ConversationIds": { "type": "array", "items": { "type": "string" } }
                        },
                        "required": ["Action"]
                    }),
                ),
                Self::tool_def(
                    "schedule",
                    "Create, list, update, delete, or run scheduled tasks (one-shot DurationSeconds timers or recurring CronExpression jobs).",
                    serde_json::json!({
                        "type": "object",
                        "properties": {
                            "Action": { "type": "string", "enum": ["create", "list", "update", "delete", "run_now"] },
                            "TaskId": { "type": "string" },
                            "Name": { "type": "string" },
                            "Prompt": { "type": "string" },
                            "DurationSeconds": { "type": "integer" },
                            "CronExpression": { "type": "string" },
                            "Enabled": { "type": "boolean" },
                            "Skill": { "type": "string" },
                            "Model": { "type": "string" },
                            "IsDaemon": { "type": "boolean" }
                        }
                    }),
                ),
                Self::tool_def(
                    "swarm",
                    "Manage the multi-agent swarm working on the shared message board (status, models, add, model, kill, title).",
                    serde_json::json!({
                        "type": "object",
                        "properties": {
                            "action": { "type": "string", "enum": ["status", "models", "add", "model", "kill", "title"] },
                            "name": { "type": "string" },
                            "brief": { "type": "string" },
                            "workspace": { "type": "string", "enum": ["inherit", "share", "branch"] },
                            "title": { "type": "string" }
                        },
                        "required": ["action"]
                    }),
                ),
                Self::tool_def(
                    "manage_acceptance_criteria",
                    "Add, update, or list acceptance criteria (success conditions) that persist across context compaction.",
                    serde_json::json!({
                        "type": "object",
                        "properties": {
                            "action": { "type": "string", "enum": ["add", "update", "list", "remove"] },
                            "id": { "type": "string" },
                            "description": { "type": "string" },
                            "completed": { "type": "boolean" }
                        },
                        "required": ["action"]
                    }),
                ),
            ]);
        }

        if enable_mcp {
            let mcp_tools = self.mcp_client.list_tools(None).await;
            for mt in mcp_tools {
                tools.push(Self::tool_def(
                    &format!("mcp__{}__{}", mt.server_id, mt.name),
                    &mt.description,
                    mt.input_schema,
                ));
            }
        }

        tools
    }

    pub(super) fn tool_def(name: &str, description: &str, parameters: serde_json::Value) -> ToolDefinition {
        ToolDefinition {
            r#type: "function".to_string(),
            function: ToolFunctionDefinition {
                name: name.to_string(),
                description: description.to_string(),
                parameters,
            },
        }
    }

    pub(super) fn mcp_tool_key(tool: &crate::mcp::MCPTool) -> String {
        format!("mcp__{}__{}", tool.server_id, tool.name)
    }

    pub(super) fn mcp_tool_parameter_names(tool: &crate::mcp::MCPTool) -> Vec<String> {
        let mut names: Vec<String> = tool
            .input_schema
            .get("properties")
            .and_then(|p| p.as_object())
            .map(|map| map.keys().cloned().collect())
            .unwrap_or_default();
        names.sort();
        names
    }

    pub(super) fn rank_mcp_tools(
        all_tools: &[crate::mcp::MCPTool],
        query: &str,
        server_filter: Option<&str>,
        limit: usize,
    ) -> Vec<(usize, f64)> {
        if all_tools.is_empty() || limit == 0 {
            return Vec::new();
        }
        let filter_norm = server_filter
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_lowercase());
        let candidates: Vec<(usize, &crate::mcp::MCPTool)> = all_tools
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                let Some(ref sf) = filter_norm else {
                    return true;
                };
                let sid = t.server_id.to_lowercase();
                sid == *sf || sid.contains(sf.as_str())
            })
            .collect();
        if candidates.is_empty() {
            return Vec::new();
        }
        if query.trim().is_empty() {
            return if filter_norm.is_some() {
                candidates
                    .into_iter()
                    .take(limit)
                    .map(|(idx, _)| (idx, 1.0))
                    .collect()
            } else {
                Vec::new()
            };
        }
        let tag_strings: Vec<String> = candidates
            .iter()
            .map(|(_, tool)| {
                let params = Self::mcp_tool_parameter_names(tool).join(" ");
                format!(
                    "{} mcp__{}__{} {}",
                    tool.server_id, tool.server_id, tool.name, params
                )
            })
            .collect();
        let docs: Vec<crate::skills::retrieval::RetrievalDoc<'_>> = candidates
            .iter()
            .zip(tag_strings.iter())
            .map(|((_, tool), tags)| crate::skills::retrieval::RetrievalDoc {
                title: tool.name.as_str(),
                tags: tags.as_str(),
                body: tool.description.as_str(),
            })
            .collect();
        crate::skills::retrieval::rank_documents(query, &docs, limit)
            .into_iter()
            .map(|m| (candidates[m.index].0, m.score))
            .collect()
    }

    /// Select the MCP tools to attach for this turn:
    /// - Small catalogs (`<= MCP_FULL_LIST_THRESHOLD`): attach all tools directly.
    /// - Large catalogs (`> MCP_FULL_LIST_THRESHOLD`): combine recently activated
    ///   tools (LRU, guaranteed up to 8 hot slots so explicit `search_mcp_tools`
    ///   activations stay available) + top request-matched tools (up to
    ///   `MCP_PROMPT_TOP_K`), bounded at `MAX_ACTIVE_MCP_TOOLS` and sorted
    ///   deterministically for KV-cache prefix stability.
    pub(super) fn select_mcp_tools_for_request<'a>(
        all_tools: &'a [crate::mcp::MCPTool],
        query: Option<&str>,
        active_lru: &[String],
    ) -> Vec<&'a crate::mcp::MCPTool> {
        if all_tools.len() <= MCP_FULL_LIST_THRESHOLD {
            let mut out: Vec<&'a crate::mcp::MCPTool> = all_tools.iter().collect();
            out.sort_by(|a, b| (&a.server_id, &a.name).cmp(&(&b.server_id, &b.name)));
            return out;
        }
        let trimmed_query = query.map(str::trim).filter(|s| !s.is_empty());
        if trimmed_query.is_none() && active_lru.is_empty() {
            let mut out: Vec<&'a crate::mcp::MCPTool> = all_tools.iter().collect();
            out.sort_by(|a, b| (&a.server_id, &a.name).cmp(&(&b.server_id, &b.name)));
            return out;
        }

        let key_to_idx: HashMap<String, usize> = all_tools
            .iter()
            .enumerate()
            .map(|(idx, t)| (Self::mcp_tool_key(t), idx))
            .collect();

        let mut selected_indices: Vec<usize> = Vec::new();
        let mut seen: HashSet<usize> = HashSet::new();

        // 1. Reserve up to 8 hot LRU slots so explicitly discovered/recent MCP tools
        //    are never crowded out on the immediate next turn.
        const GUARANTEED_HOT_LRU_SLOTS: usize = 8;
        for key in active_lru.iter().take(GUARANTEED_HOT_LRU_SLOTS) {
            if let Some(&idx) = key_to_idx.get(key) {
                if seen.insert(idx) {
                    selected_indices.push(idx);
                }
            }
        }

        // 2. Add top request-matched MCP tools up to MCP_PROMPT_TOP_K (respecting MAX_ACTIVE_MCP_TOOLS).
        //    Strip generic conversational/CRUD words and enforce a passive score floor so
        //    unrelated prompts (e.g. "list sections of my base prompt") do not pull in
        //    false-positive MCP schemas.
        if let Some(q) = trimmed_query {
            let passive_query = crate::skills::retrieval::filter_passive_query(q);
            if !passive_query.is_empty() {
                for (idx, score) in Self::rank_mcp_tools(all_tools, &passive_query, None, MCP_PROMPT_TOP_K) {
                    if score < PASSIVE_MCP_MIN_SCORE {
                        continue;
                    }
                    if selected_indices.len() >= MAX_ACTIVE_MCP_TOOLS {
                        break;
                    }
                    if seen.insert(idx) {
                        selected_indices.push(idx);
                    }
                }
            }
        }

        // 3. Fill any remaining slots up to MAX_ACTIVE_MCP_TOOLS from remaining LRU entries.
        for key in active_lru.iter().skip(GUARANTEED_HOT_LRU_SLOTS) {
            if selected_indices.len() >= MAX_ACTIVE_MCP_TOOLS {
                break;
            }
            if let Some(&idx) = key_to_idx.get(key) {
                if seen.insert(idx) {
                    selected_indices.push(idx);
                }
            }
        }

        let mut out: Vec<&'a crate::mcp::MCPTool> = selected_indices
            .into_iter()
            .map(|idx| &all_tools[idx])
            .collect();
        // Deterministic ordering preserves prompt-prefix KV-cache reuse across turns.
        out.sort_by(|a, b| (&a.server_id, &a.name).cmp(&(&b.server_id, &b.name)));
        out
    }

    pub(super) async fn touch_active_mcp_tools(&self, conversation_id: &str, keys: &[String]) -> usize {
        if keys.is_empty() {
            return self
                .active_mcp_tools
                .lock()
                .await
                .get(conversation_id)
                .map_or(0, Vec::len);
        }
        let mut guard = self.active_mcp_tools.lock().await;
        let entry = guard.entry(conversation_id.to_string()).or_default();
        // Insert new keys at front in order (most recently activated first).
        let mut next: Vec<String> = Vec::with_capacity(MAX_ACTIVE_MCP_TOOLS);
        for key in keys {
            if !next.contains(key) {
                next.push(key.clone());
            }
        }
        for existing in entry.iter() {
            if next.len() >= MAX_ACTIVE_MCP_TOOLS {
                break;
            }
            if !next.contains(existing) {
                next.push(existing.clone());
            }
        }
        next.truncate(MAX_ACTIVE_MCP_TOOLS);
        let len = next.len();
        *entry = next;
        len
    }

    pub(super) fn filter_builtin_tools_for_packs(tools: &mut Vec<ToolDefinition>, packs: BuiltinToolPacks) {
        tools.retain(|tool| {
            let name = tool.function.name.as_str();
            if !packs.terminal && is_terminal_pack_tool(name) {
                return false;
            }
            if !packs.orchestration && is_orchestration_pack_tool(name) {
                return false;
            }
            true
        });
    }

    pub(super) async fn build_tool_definitions_for_request(
        &self,
        enable_write: bool,
        enable_mcp: bool,
        conversation: &Conversation,
        slash_command: Option<&SlashCommand>,
    ) -> (Vec<ToolDefinition>, usize, usize) {
        let mut tools = self.build_tool_definitions(enable_write, false).await;
        let has_terminal = self.conversation_has_terminal(&conversation.id).await;
        let packs = resolve_builtin_packs_for_slash(conversation, has_terminal, slash_command);
        Self::filter_builtin_tools_for_packs(&mut tools, packs);
        if !enable_mcp {
            return (tools, 0, 0);
        }
        let all_mcp = self.mcp_client.list_tools(None).await;
        let total_mcp = all_mcp.len();
        if total_mcp == 0 {
            return (tools, 0, 0);
        }
        let query = latest_user_query(conversation);
        let active_lru = self
            .active_mcp_tools
            .lock()
            .await
            .get(&conversation.id)
            .cloned()
            .unwrap_or_default();
        let selected = Self::select_mcp_tools_for_request(&all_mcp, query, &active_lru);
        let attached_mcp = selected.len();
        for mt in selected {
            tools.push(Self::tool_def(
                &Self::mcp_tool_key(mt),
                &mt.description,
                mt.input_schema.clone(),
            ));
        }
        (tools, attached_mcp, total_mcp)
    }
}
