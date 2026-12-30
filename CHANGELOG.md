# Changelog

Release entries are user-facing and kept in reverse chronological order. The
release workflow publishes the matching version entry and appends download
formats; a tag without a matching entry fails before a GitHub Release is
published.

## [0.1.42] - 2026-12-30

### Summary

Working with files in chat is smoother: the `@` picker finds files anywhere in your workspace, you can drag files from Finder or the workspace tree into the composer, and a new **Add to Chat** action marks files for the conversation. The workspace tree no longer collapses while a reply streams, and terminals (including running TUI apps) survive a page reload.

### Added

- **Add to Chat from the workspace tree:** hover a file and press the chat icon, or right-click it and choose **Add to Chat**, to insert an `@path` mention. Files already mentioned in your message show a blue dot; choose **Remove from Chat** to take them out.
- **Drag files into the composer:** drag a file from the workspace tree to add an `@path` mention, or drag a file from Finder to attach it.

### Fixed

- **`@` picker finds nested files:** typing `@MainCon` now offers `src/components/MainContent.tsx`, not just top-level folders. Ignored paths stay hidden. Use ↑/↓ to move, Enter or Tab to pick, Esc to close.
- **Workspace tree keeps its state:** expanded folders and the selection no longer reset every time the chat updates. They reset only when you switch workspace.
- **Terminals survive a page reload:** after **Reload**, running terminals (and TUI apps in them) reappear with their recent output, and the side pane reopens on the tab you had open.
- **Dropping a file outside the composer** no longer opens it in the app window.
- **Right-click menu in the workspace tree** now appears.

### Known issues

- Drag and drop was verified on macOS only. Linux keeps the native drop handler; Windows now uses the web drop path and is not yet verified on a Windows host.
- A restored terminal replays at most its last 250 KB of output.
- Context chips and multi-select **Add N to Chat** are not included yet.

## [0.1.41] - 2026-12-29

### Summary

Supergravity can now run as a **local MCP server** so external agents (`agy`, Claude Code, Cursor, or any Streamable HTTP / stdio MCP client) can drive Supergravity's Co-op Terminal and Embedded Browser under your Watch, Co-pilot, and Drive guardrails. You can also retry a failed prompt, recall earlier prompts with ↑/↓, and benefit from major real-time terminal improvements (`RequireScreen`/`ForbidScreen`, `OnTimeout` cleanup keys, `Find` on `write_terminal`, compact diffs, and auto-trimmed `1288×952` vision captures). Opening a file in Workspace Files no longer jumps to the Artifacts tab, and terminals now know which model is driving them.

### Added

- **Supergravity Local MCP Server (opt-in host + `--mcp-bridge`):**
  - Enable in **Settings → MCP → Supergravity Local MCP Server (Host)** or launch with `--enable-mcp-server`. Binds strictly to `127.0.0.1` with a per-launch 256-bit random Bearer token stored in `0600` `~/.supergravity/mcp-server.json` (cleaned up on stop/exit) and rejects browser `Origin` / non-loopback `Host` headers.
  - Includes a built-in `supergravity --mcp-bridge` stdio-to-HTTP proxy with transparent reconnect across app restarts, plus one-click **Copy Stdio Config** and **Copy HTTP Config** buttons in Settings.
  - Exposes **15 Co-op Terminal tools** (`open_terminal`, `get_terminal_screen`, `write_terminal`, `wait_for_terminal_change`, `watch_terminal`, `read_terminal`, `terminal_selection`, `highlight_terminal_region`, `capture_terminal_image`, `identify_terminal_app`, `detect_terminal_mode`, `extract_terminal_regions`, `tui_registry_*`) and **13 opt-in Embedded Browser tools** (`open_browser`, `browser_*`), returning native MCP `image/png` blocks for `capture_terminal_image` and `browser_take_screenshot`.
  - **Explicit per-tab sharing (`MCP` pill):** Existing terminal tabs stay private until you toggle **`MCP`** next to `Watch | Co-pilot | Drive`. External MCP clients inherit all Co-op modes automatically (`Watch` hard-blocks writes, `Co-pilot` pops an `[External MCP]` approval card, `Drive` shows the `Agent →` HUD and yields on `human_took_control`).
- **Screen guards for `write_terminal` (`RequireScreen` / `ForbidScreen`):** the agent can make a key send depend on what is on screen right now (a regex, optionally limited to rows/columns). If the condition doesn't hold, nothing is sent and the call returns `precondition_failed` (with the requested `IncludeScreen` / `SinceFingerprint` / `Find` snapshot attached when `IncludeScreen: true`), so a pause or confirm key can't fire in the wrong state and keys can't land in a popup. If the screen can't be read, the call refuses instead of guessing.
- **`OnTimeout` cleanup keys & `Find` locator on `write_terminal`:** up to 16 plain cleanup keys sent only when a `WaitUntil` or inline `Until:` step times out (held back if `ForbidScreen` matches a newly opened modal). Passing `Find` with `IncludeScreen: true` returns exact 0-based `(row, col, text, fg)` matches in `found_cells` in the same call.
- **`SUPERGRAVITY_MODEL` in terminals:** terminals opened by the agent or from the Terminal tab get an environment variable with the chat's model, so scripts and test harnesses can tell which model drives them.
- **Retry a failed prompt:** when a send fails and no reply comes back, hover your prompt and press **Retry** next to Copy to resend it (text and images) without a duplicate.
- **Prompt recall with ↑/↓:** in an empty composer, or with the cursor on the first line, ↑ brings back your earlier prompts in this chat and ↓ steps forward to your draft. Nothing is sent until you press Enter.
- **Faster, auto-trimmed terminal vision (`capture_terminal_image`):** uncropped terminal captures now auto-trim empty blank margins (keeping exact 0-based ruler coordinates) and cap resolution at `1288×952` (`7×15` cell / `11px` font, 28px-patch aligned), cutting vision token load significantly on large terminals without losing text legibility.

### Fixed

- **`write_terminal` `trigger_timeout` returns the caller's full/diff screen:** When an inline `Until:` step times out with `IncludeScreen: true` (including when `ForbidScreen` withholds `OnTimeout`), `write_terminal` now returns the caller's requested screen/diff/`Find` snapshot instead of the 1×2 cropped trigger-probe region, eliminating an extra read turn when handling popups or modals.
- **Compact diffs on truecolor TUIs:** Lowered the uniform canvas-background filter in `detectHighlightedRows` to 25% of non-empty rows (filtering two-tone checkerboard/pane canvases), switched `highlighted_rows` diffing to per-row filtering on `SinceFingerprint` diffs, and capped `changed_cells` at 48 runs on large redraws while preserving `changed_rows` and `found_cells`.
- **Retry under a reply no longer duplicates your prompt:** it replaces the old reply and keeps a single copy of the prompt.
- **`write_terminal` `Data` now decodes `\xHH` escapes (ASCII `00`-`7F`):** `\x1b` used to arrive as 4 typed characters with no error, for example landing in a TUI's text box when the agent meant Escape. Invalid or non-ASCII forms such as `\xZZ` and `\xC3` still pass through unchanged, and `\\x1b` still sends the literal text.
- **Workspace Files keeps you on the Files tab:** clicking, creating, renaming or saving a file in Workspace Files no longer switches the pane to Artifacts and hides the folder tree. Artifact cards in chat still open the Artifacts tab.

### Changed

- **`coop-terminal` skill:** added a 1-shot guarded reflex JSON template (`Until:` + `OnTimeout` + `ForbidScreen` + `Find` + `SinceFingerprint`), plus guidance on modal recovery and `k9s`/`less`/`htop` screen guards.

### Upgrade and compatibility notes

- The Local MCP Server is **off by default** (`mcp.expose_server = false`). Enabling it binds only to `127.0.0.1` and requires per-tab `MCP` sharing for pre-existing terminals.
- `OnTimeout`, `RequireScreen`, `ForbidScreen`, and `Find` on `write_terminal` are optional; calls without them behave as before.

### Known issues

- Retry resends the prompt text and images but not the excerpts of referenced conversations; the conversation still keeps its references.
- The PDF preview in Artifacts and the Local MCP Server (`--mcp-bridge`) were live-verified on macOS; Windows/Linux native checks remain pending on those hosts.

## [0.1.40] - 2026-12-28

### Summary

This release upgrades Workspace Files into a real expandable folder tree with Back/Forward navigation, full file/folder management, and inline editing; adds a "Move to workspace" workflow right next to "Save to disk" for Artifacts; adds connected polyline route overlays to `highlight_terminal_region`; and hardens `write_terminal` against leaked XML tool-call markup from flaky local model parsers.

### Added

- **Real Workspace Files tree & navigation:** Replaced the flat single-folder list in the Workspace Files tab with an expandable/collapsible lazy folder tree, Back (`←`) / Forward (`→`) navigation history, Up (`↑`) parent button, clickable breadcrumb trail (also drop targets), multi-folder project root switcher, resizable tree split, quick filename filter, hidden/ignored files toggle (`.git`, `node_modules`, `target`, `dist`), Collapse All, and live filesystem auto-refresh via `watchPath` / `onFsChange`.
- **Full workspace file & folder CRUD + inline editor:** Create files and folders inline, rename (`F2` or menu), move via drag-and-drop or inline destination picker, duplicate, delete with inline confirmation, copy relative paths, and edit text/code files directly in the preview pane with an unsaved indicator, `Cmd/Ctrl+S` save, and Revert. Images, PDFs, HTML widgets, and Markdown now preview consistently across both Workspace Files and Artifacts.
- **Artifacts — "Move to workspace":** Added a **Move to workspace** button right next to **Save to disk** in the artifact header and on each active row in the artifact list. Includes an inline destination popover (optional subfolder with quick top-level folder chips, auto-created parent directories, editable filename, optional "Keep a copy in Artifacts" toggle, conflict Overwrite guard), cross-volume-safe backend move, and a one-click **"Open in Workspace Files"** jump after moving.
- **Polyline route overlays in `highlight_terminal_region`:** `highlight_terminal_region` now accepts an optional `Path` array (2–64 `{Row, Col}` waypoints) and `Color` (`amber`, `orange`, `cyan`, `green`, `red`) to draw a crisp glowing SVG route line with start dot, end target ring, and floating label directly over live terminal cells — working in Watch and Co-pilot modes without chaining overlapping boxes.
- **Real-TUI co-op recipes:** Added Goal 9 playbooks for `vim`, `k9s`, `btop`, and `lazygit` to the built-in `coop-terminal` skill.

### Fixed

- **Defense-in-depth XML tool-call leak guard in `write_terminal`:** Rejects `write_terminal.Data` with zero bytes written if malformed paired XML tool-call wrappers (such as `</parameter>\n<parameter/...>`, `<function=...>`, or `<tool_call>...</tool_call>` emitted by misconfigured local inference servers) leak into `Data`, while preserving legitimate HTML/XML text typed into editors.
- **Cross-volume moves and self-move guard in `move_path`:** `move_path` now falls back to copy+delete on cross-device (`EXDEV`) rename errors and refuses moving a directory into itself.

### Upgrade and compatibility notes

- None. All new `highlight_terminal_region` parameters (`Path`, `Color`) are optional, existing rectangular `RowStart`/`RowEnd` highlights continue working unchanged, and existing workspace/artifact layouts migrate automatically.

### Known issues

- Windows-only behavior remains unverified on a real Windows host: `pwsh` banner readiness, ConPTY pseudo-terminals, and `cmd /C` quoting normalization remain pending.
- PDF preview via native embed remains unverified on Windows WebView2.

## [0.1.39] - 2026-12-28

### Summary

This release hardens co-op terminal input safety, adds inline screen-triggered `Until:` steps and a `Find` coordinate locator for TUI perception, fixes region extraction on tall terminals and Finder-launched UTF-8 locales, and attaches `capture_terminal_image` screenshots directly for vision-capable models.

### Added

- **Inline `Until:` reflex steps inside `Keys`:** `write_terminal` now supports `Until:<pattern>[@r0:r1[:c0:c1]][;timeout=<ms>ms]` directly inside `Keys` alongside `Wait:<ms>`, allowing multi-step sequences such as unpause → wait locally at 30ms fast-sync for a pattern in a region → press key → re-pause in a single call.
- **Exact screen-coordinate locator (`Find`):** `get_terminal_screen` now accepts an optional `Find` regex (up to 256 chars, with literal fallback) and returns up to 64 exact 0-based `(row, col, text, fg)` matches in `found_cells`, eliminating off-by-one column counting errors on minimal-HUD TUIs.
- **Region anchors in the TUI registry:** `RegionDef` and `tui_registry_add` now support `anchor: "top" | "bottom" | "scale"` (default `"top"`), keeping fixed top- and bottom-anchored TUI layouts intact on tall viewports while keeping proportional scaling opt-in for dashboards like `btop`.
- **Region bounds on `wait_for_terminal_change`:** `wait_for_terminal_change` now accepts optional `SinceFingerprint`, `RowStart`, `RowEnd`, `ColStart`, and `ColEnd` parameters when `IncludeScreen` is enabled.
- **Direct vision attachment for `capture_terminal_image`:** When the active model supports vision, `capture_terminal_image` now attaches the rendered PNG directly to the active turn (`vision_attached: true`) using provider-compatible user image blocks after the tool-response batch, while preserving the saved file path.

### Fixed

- **Strict unknown-parameter rejection on `write_terminal`:** Unrecognized parameters passed to `write_terminal` now return an immediate error and send zero bytes to the PTY instead of being silently ignored or falling back to raw text.
- **JSON-string `WaitUntil` compatibility:** `write_terminal` now accepts `WaitUntil` either as a JSON object or as a JSON-encoded object string, unblocking clients whose tool parsers serialize nested objects as strings.
- **Stale pre-write redraw race on `WaitForChangeMs`:** `write_terminal` now skips wall-clock screen-change events emitted before the final keystroke batch was written (and defers subscription until after trailing `Wait`/`Until` steps), improving reliability of trailing pause/mode keys in real-time TUIs.
- **TUI region scaling bug on tall terminals:** `extract_terminal_regions` no longer multiplies every region by `rows / 24`, preventing top-anchored boards and bottom-anchored status/command bars from drifting off-screen on 68+ row terminals.
- **Finder/Dock UTF-8 locale & renderer diagnostics:** Terminal shells launched when Supergravity is started from Finder or the Dock now default `LANG` to `en_US.UTF-8` when unset (preventing mangled UTF-8 block glyphs), and xterm canvas renderer activation/fallback is logged to the app log.
- **Screenshot cursor overlap and block-glyph bleed:** `capture_terminal_image` now draws a subtle cursor background under cell glyphs with a 1px outline on top (instead of covering the underlying character) and pixel-snaps geometric block elements (`U+2580–259F`).
- **Generic `btop` false positives:** Removed the overly broad `q\s*quit` match from `btop`'s detection rules so other TUIs with a `q quit` help bar are no longer misclassified as `btop`.

### Changed

- **Updated TUI registry docs and co-op terminal skill:** Synced `docs/TUI_APP_REGISTRY.md`, `resources/builtin-skills/coop-terminal/SKILL.md`, and `resources/builtin-skills/internal-tools/SKILL.md` to document highest-weight detection, mode order, region anchors, `@`-suffixed region fingerprints, `Find`, inline `Until:` steps, and `changes_since_last_read`.

### Upgrade and compatibility notes

- None. Existing `tui_registry.json` entries without `anchor` default to `"top"`, and all new tool parameters are optional.

### Known issues

- Windows-only behavior remains unverified on a real Windows host: `pwsh` banner readiness, ConPTY pseudo-terminals, and `cmd /C` quoting normalization remain pending.
- PDF preview via native embed remains unverified on Windows WebView2.

## [0.1.38] - 2026-12-27

### Summary

Security update that closes two ways a misled agent could write files outside the folders it is allowed to touch.

### Fixed

- **File access boundary bypass:** Paths that used `..` after a folder that did not exist yet (for example `workspace/missing/../../etc/passwd`) were treated as inside the workspace. Agent file tools now resolve these paths correctly and deny them.
- **Restore from Trash could write anywhere:** A crafted trash record could make **Restore** move a file to any location your user account can write, such as your shell startup file. Restore now accepts only files in the conversation's trash and only restores them inside that conversation's folder.

### Changed

- **Empty file-access setting now denies:** If the non-workspace file access setting is empty, access outside your project folders is denied instead of allowed. `allow`, `ask`, and `deny` behave as before.
- **Unencrypted save warning:** If the conversation encryption key cannot be used, Supergravity still saves the conversation but now logs a warning instead of silently writing it unencrypted.

### Upgrade and compatibility notes

- None for normal setups. If you rely on an empty non-workspace file access value to allow access everywhere, set it to `allow` explicitly.

### Known issues

- Windows-only behavior remains unverified on a real Windows host: `pwsh` banner readiness, ConPTY pseudo-terminals, and `cmd /C` quoting normalization remain pending.
- PDF preview via native embed remains unverified on Windows WebView2.

## [0.1.37] - 2026-12-25

### Summary

This release fixes broken block-element rendering in the embedded macOS terminal (so TUI logos and progress bars like Claude Code and `agy` render cleanly) and upgrades agent terminal perception and control with region slicing, cell-level diffs, adaptive low-latency sync, and local screen-triggered keystrokes.

### Added

- **Region-scoped terminal snapshots and image captures:** `get_terminal_screen`, `write_terminal`, and `capture_terminal_image` now accept optional `RowStart`, `RowEnd`, `ColStart`, and `ColEnd` bounds (echoed back in `region` when cropped), preventing 16K truncation on wide bordered terminals.
- **Cell-level sparse diffs and true update cadence:** `SinceFingerprint` diffs now return compact `changed_cells` runs (`row`, `col`, `text`, and non-default foreground colors), alongside `estimated_tick_ms` (measured from actual terminal redraws) and `changes_since_last_read`.
- **Local screen-triggered terminal input (`WaitUntil`):** `write_terminal` now accepts an optional `WaitUntil` trigger (`Pattern`, `TimeoutMs`, and optional region bounds) evaluated locally against the live rendered screen at fast-sync cadence before injecting keys, aborting cleanly on `Watch` mode, human input, buffer change, cancellation, or `trigger_timeout` without sending stale keys.
- **Adaptive fast-sync debounce:** Active `wait_for_terminal_change` and `write_terminal` waiters automatically tighten terminal screen-change reporting from `150ms/200ms` to `30ms/50ms`, returning to idle cadence as soon as the wait finishes.

### Fixed

- **Mangled TUI block glyphs on macOS:** Switched the embedded xterm.js viewport from the DOM renderer to `xterm-addon-canvas` (`customGlyphs: true`), bundled JetBrains Mono NL (`woff2`, 4 styles) at the front of the terminal font stack, and explicitly awaited `document.fonts.load` before opening xterm so block elements (`U+2580–259F`) and box drawing render solidly instead of as thin dashes or gaps.
- **Terminal screenshot glyph parity:** `capture_terminal_image` now draws Unicode block elements (`U+2580–259F`) geometrically and uses the same bundled `"JetBrains Mono NL"` font stack so captured PNGs match the live terminal viewport.

### Changed

- **Tighter observation masking for wide terminals:** `capture_terminal_image` and `extract_terminal_regions` now participate in terminal observation masking, and superseded giant un-diffed full-viewport snapshots (`>= 6000` chars) are capped at the 2 most recent verbatim frames while keeping the 5-frame window for compact diffs and incremental reads.

### Upgrade and compatibility notes

- None. Existing configurations, conversations, and terminal tools continue to work unchanged; all new tool parameters are optional.

### Known issues

- Windows-only behavior remains unverified on a real Windows host: `pwsh` banner readiness, ConPTY pseudo-terminals, and `cmd /C` quoting normalization remain pending.
- PDF preview via native embed remains unverified on Windows WebView2.

## [0.1.36] - 2026-12-23

### Summary

This release adds nine new slash commands for structured workflows (plan, learn, teamwork, grill-me, schedule, swarm, browser, goal, boost), fixes the subagent sidebar badge not updating when subagents spawn, and strengthens the plan review gate.

### Added

- **Slash commands:** `/plan` (implementation planning with review gate), `/learn` (knowledge capture with boundary checks), `/teamwork` (multi-agent orchestration), `/grill-me` (Socratic questioning mode), `/schedule` (task scheduling with nudges), `/swarm` (alias for teamwork), `/browser` (browser subagent mode), `/goal` (goal-driven execution), `/boost` (configuration hardening).
- **Plan review gate:** When `/plan` is invoked, `plan.md` writes now require explicit user approval before code edits proceed. The Proceed widget fires without model cooperation.

### Fixed
- **Release version sync:** `tauri.conf.json` was missed in the v0.1.36 version bump, so the first v0.1.36 build embedded 0.1.35 bundle metadata and the in-app updater rejected it (`update bundle ... is not signed for version 0.1.36`). The release was retagged and re-published with correct versions; stale 0.1.35-named assets were removed.

- **Subagent sidebar badge:** The sidebar `Subagents (N)` count now updates immediately when a subagent spawns and again when it completes, so `/teamwork` shows (2) while subagents are running instead of staying at (0).

## [0.1.35] - 2026-12-23

### Summary

This release adds per-conversation thinking levels for reasoning models, a full hook lifecycle (invocation and session events, plugin hooks, JSON decisions with argument rewrites), and a `local_network_policy` setting that restores localhost navigation in the embedded browser without weakening cloud-metadata blocking.

### Added

- **Thinking level:** A Low/Medium/High selector beside the composer model picker, shown only for models detected as reasoning-capable. The choice is saved per conversation and sent as `reasoning_effort` on the next agent turn; models without reasoning support show no selector and receive no parameter.
- **Hook lifecycle events:** `PreInvocation` (before the model is called, fail-closed), `PostInvocation` (after tool calls finish), `SessionStart`, and `SessionEnd`, alongside the existing `PreToolUse`, `PostToolUse`, and `Stop`. Hooks can now also ship inside plugins (`~/.supergravity/plugins/*/hooks.json`) with `PLUGIN_ROOT` and `PLUGIN_DATA` set in their environment, and can return a JSON decision (`allow`/`deny`/`continue`, optional `reason`, and `updatedInput` argument rewrites for `PreToolUse`); exit codes remain as the fallback. See `docs/hooks.md`.
- **Local network policy:** `local_network_policy` (`allow`/`ask`/`deny`) for localhost and private-network destinations, set globally in Settings and overridable per project. The embedded browser now prompts for approval instead of silently allowing or hard-erroring, and `navigate_page` honors the policy.
- **Refresh model list:** A refresh button beside the composer model selector re-fetches the active provider's models in place, so newly loaded local models appear without restarting or visiting Settings.

### Changed

- **Sidebar:** Each project expands and collapses its conversation list independently of which project is active, with a chevron and `aria-expanded` state.
- **Aux pane retention:** The side pane now stays open on its tab when switching conversations (the v0.1.33 behavior now holds in practice), until you explicitly close it.

### Fixed

- **Embedded browser localhost navigation:** Private and loopback addresses (e.g. `http://127.0.0.1:8765/`) load again instead of failing with a mislabeled "disallowed URL scheme 'http'" error. Cloud-metadata endpoints and IPs stay blocked on every navigation hop.
- **NAT64 classification:** IPv6 NAT64-embedded IPv4 addresses were decoded with the prefix segments in the wrong order; metadata addresses behind NAT64 are now classified correctly.

### Upgrade and compatibility notes

- `local_network_policy` defaults to `ask`; existing configs load unchanged. Set it to `allow` or `deny` globally or per project to change behavior.
- `reasoning_effort` is only sent to models detected as reasoning-capable (provider payload signals, or known reasoning model families such as o-series, DeepSeek-R1, QwQ, and GPT-5). Anthropic-style budget-based `thinking` is not yet supported.

### Known issues

- Windows-only behavior is unverified on a real Windows host: `pwsh` banner readiness, ConPTY pseudo-terminals, and `cmd /C` quoting normalization remain pending.
- PDF preview via native embed has not been verified in a real Tauri webview yet.
- A public page redirecting to a loopback address still loads without a prompt (the navigation hook cannot prompt); cloud-metadata hops remain blocked.

## [0.1.34] - 2026-12-22

### Summary

This release hardens the agent against a set of security issues found in an internal scan: subagent permission escalation, unapproved scheduled tasks, path traversal in artifact restore and screenshot capture, SSRF via DNS rebinding and NAT64, cloud metadata access through browser navigation, MCP server endpoint hijacking, hook command cwd escape, and predictable temp-file paths.

### Added

- **Stop hooks:** A new `Stop` lifecycle hook event runs when the agent is about to mark a task complete. Exit 2 asks the agent to continue (feedback is fed back as a `[Stop hook]` message, up to 3 times); any other non-zero exit or timeout is warned and the stop is allowed. `PreToolUse` stays fail-closed. Both the flat and nested `hooks.json` formats are supported, with per-hook timeouts and a camelCase stdin JSON payload.
- **Artifacts tab:** The Artifacts pane now shows a dedicated artifact list backed by `brain/<conversation>/` instead of the workspace navigator, with trash/restore/empty actions for soft-deleted items.
- **Preview pipeline:** Clicking an artifact previews images (base64), PDFs (native embed), code and markdown (rendered), and binary files (placeholder).
- **HTML widget maximize:** HTML artifacts open full-height in the pane and can be maximized into a modal (sandbox `allow-scripts` only).
- **Upload capture:** Chat attachments are persisted to `brain/<conversation>/uploads/` on send and appear in the artifact list.

### Changed

- **Aux pane retention:** The side pane now stays open on the same tab when you switch conversations, instead of closing. It stays that way until you explicitly close it. Terminal and browser tab content still follows the active conversation.

### Fixed

- **Subagent permission escalation:** Subagents can no longer exceed their parent's write/MCP tool permissions. `define_subagent` now defaults `EnableWriteTools` and `EnableMCPTools` to `false`, and `run_subagent` clamps child flags to `min(caller, definition)`.
- **Unrestricted destructive tools:** `run_command`, `open_terminal`, `write_terminal`, `manage_task`, and `schedule` are now blocked for read-only subagents (write tools disabled).
- **Unapproved scheduled tasks:** Creating, updating, or manually running a scheduled task now requires explicit user approval.
- **Uncapped file reads:** `read_file_range` now enforces the same 10 MB size cap as `read_file`.
- **Hook command cwd escape:** Hook commands now run with their working directory set to the hook file's parent directory instead of the process cwd.
- **Predictable temp-file path:** The plugin skill's `lsrpc.sh` helper is now written to a `mktemp`-created private directory instead of a fixed `/tmp/lsrpc.sh`.
- **Bundled skills dir shadowing:** The cwd-relative `resources/builtin-skills` candidate is now checked last, so an attacker-controlled cwd cannot shadow the real bundled skills directory.
- **Artifact restore path traversal:** `restore_artifact` now rejects absolute paths outside the conversation brain directory and any path that escapes the brain root (`..`, symlinks).
- **Screenshot path traversal:** `take_screenshot` now rejects absolute paths and `..` segments, resolving the target against the temp directory.
- **SSRF via DNS rebinding and NAT64:** `fetch_url` now resolves DNS and classifies resolved IPs, blocking cloud metadata and private/loopback addresses; NAT64 IPv4-embedded IPv6 addresses (RFC 6052/8215) are decoded and classified as their embedded IPv4.
- **Cloud metadata via browser navigation:** Browser navigation now blocks cloud metadata hostnames and private/loopback IPs on every navigation hop.
- **MCP SSE endpoint hijacking:** The MCP SSE client now requires the server-controlled endpoint URL to be same-origin (scheme, host, port).

### Compatibility

- Conversations saved by earlier versions still load.
- `define_subagent` callers that relied on `EnableWriteTools`/`EnableMCPTools` defaulting to `true` must now set them explicitly.
- Hook commands that depended on inheriting the process cwd now run from the hook file's directory.

### Known issues

- PDF embed in the artifact preview pipeline is not yet verified in a real Tauri webview on Windows WebView2; a PDF.js fallback is available.

## [0.1.32] - 2026-12-19

### Summary

The agent finishes multi-file exploration faster, notices when it is going in
circles, can edit several places in a file in one call, and long conversations
save with less disk work.

### Added

- **Parallel reads:** When the model asks for several `read_file`,
  `search_files`, `git_status` or `git_diff` calls at the start of a turn, they
  now run at the same time. Calls after the first write or command still run in
  order, so a read after an edit sees the edit.
- **`git_status` and `git_diff` tools:** Read-only, no approval prompt, limited
  to the workspace file boundary. `git_diff` supports `Staged` and `Paths`.
- **Multi-edit in `edit_file`:** Pass `Edits` (a list of `Target` and
  `Replacement`) to change several places in one file in one call. Edits apply
  in order and are all-or-nothing: if one fails, nothing is written and the
  error names the failing edit. The single `Target`/`Replacement` form still
  works.
- **Loop guard:** If the same call returns the same result 3 times, two calls
  alternate with unchanged results, or 5 calls in a row fail, the agent gets a
  `[Loop Guard]` note telling it to change approach. It never blocks a call.

### Changed

- **Smaller, less frequent conversation saves:** The conversation is written to
  disk once per batch of tool calls instead of after every call, as compact
  JSON, and no longer stores the new contents of edited files.
- **Diffs pane after a reload:** The pane now reads the file's current contents
  from disk when the saved conversation has none. After a reload, the diff
  compares the original with the file as it is now, so later manual edits show
  up in it. Revert is unchanged.

### Compatibility

- Conversations saved by earlier versions still load. Newly saved ones omit the
  new contents of edited files, so older versions that read them will show an
  empty "Modified" side in the Diffs pane.

### Known issues

- `git_status`, `git_diff` and parallel reads have unit-level tests only; they
  were not exercised end to end in the running app.
- Each save still rewrites the whole conversation, so saves get slower as a
  session grows.


## [0.1.31] - 2026-12-19

### Summary

Security hardening and reliability improvements: an SSRF vector in `fetch_url`
redirects is closed, unbounded output buffering is eliminated, browser script
evaluation now supports `await`, and no-project chats get a proper scratch
workspace instead of defaulting to `System32`.

### Fixed

- **SSRF redirect DNS bypass in `fetch_url`:** Redirects are now validated with
  full DNS resolution on every hop, blocking 302 redirects to cloud metadata
  endpoints (`169.254.169.254`). Previously the redirect handler checked only
  the URL literal, allowing a public hostname that resolved to a metadata IP to
  bypass the block.
- **`evaluate_script` fails silently on top-level `await`:** Scripts containing
  `await` now use an async Promise + polling path instead of a synchronous IIFE
  that produced an opaque "Unknown JavaScript error." `wait_for` timeouts now
  include the waited condition, current URL, loading state, and a page-text
  snippet for faster diagnosis.
- **No-project chats default workspace is `C:\WINDOWS\system32`:** Commands in
  conversations without an active project now run in a per-conversation scratch
  directory (`<brain>/<conv_id>/scratch`) instead of being blocked or landing
  in System32.
- **Unbounded memory growth from single-line output:** Background command output
  is now read in 4096-byte chunks with an immediate cap check, replacing the
  previous `BufReader::lines()` that buffered an entire line in RAM before any
  limit was applied. Duplicate stdout/stderr reader loops are consolidated into
  a single shared helper.

### Changed

- **Shared HTTP client for web searches:** `search_web` reuses a persistent
  `reqwest::Client` instead of constructing a new TLS-enabled client per call,
  reducing latency on repeated searches.
- **Cloud metadata IP check deduplicated:** The IP-range validation previously
  duplicated between the agent web module and the browser module now lives in
  one place, preventing future drift.

### Upgrade and compatibility notes

None. No configuration migration or API changes.

### Known issues

- Windows `write_terminal` key delivery does not reach foreground child
  processes (keys go to PowerShell's PSReadLine rather than the child's stdin).
  Tracked for ConPTY implementation; requires a Windows host to fix and verify.
- Windows `cmd /C` quoting mangles nested quotes in `run_command`. Tracked for
  Windows-host testing.
- Linux and Windows native bundle verification pending on respective hosts.

## [0.1.30] - 2026-12-19

### Summary

This release consolidates all interactive terminals into the Auxiliary Pane with
per-conversation pane state and composer drafts, fixes the embedded browser
toolbar overflow, wires scheduled tasks to chat and the sidebar, and hardens
security, error recovery, and cross-conversation isolation across the backend
and UI.

### Added

- **Full scheduled task management in chat and sidebar:** The `schedule` tool
  now supports `create`, `list`, `update`, `delete`, and `run_now` actions with
  optional `Skill` and `Model` bindings and broader natural-language triggers.
  The Sidebar **Schedules** section adds **Run now**, **Enable/Disable**, and
  **Last run** navigation buttons, and the built-in `automation` skill now
  documents the native scheduler.
- **Per-conversation Auxiliary Pane state and composer drafts:** Each
  conversation now remembers whether its Auxiliary Pane is open, which tab is
  active, which terminal tab is selected, and its unsent composer draft without
  leaking across chats.

### Changed

- **Unified Auxiliary Pane Terminal:** Removed the redundant bottom terminal
  drawer. Clicking any terminal button (header, sidebar, Command Palette) or
  pressing ``Ctrl+` `` now opens or toggles the Auxiliary Pane **Terminal** tab
  directly and spawns a shell automatically if the conversation has none.
- **Active-turn image scoping:** Vision attachments are now scoped to the
  current user turn so historical images are not re-sent on every follow-up
  turn.

### Fixed

- **Embedded browser toolbar overflow:** The native child webview no longer
  covers or bleeds over the Browser tab's address bar and navigation controls;
  bounds now wait for post-layout sizing and stay clipped on layout or scroll
  changes.
- **Security and sandbox hardening:**
  - `check_file_boundary` now fails closed when `non_workspace_file_access` is
    set to `"ask"` and resolves symlinks before checking `.ssh` access.
  - `brain_dir` and `delete_conversation` reject empty or path-traversal
    conversation IDs.
  - `open_browser` and browser navigation now enforce `internet_access_policy`
    and block cloud metadata endpoints (including DNS-resolved and IPv4-mapped
    IPv6 addresses in `fetch_url`).
  - Sandbox scope checks now allow commands running inside a conversation's
    isolated git worktree even when linked to a project.
  - macOS `WKWebView` JavaScript evaluation now verifies the returned object is
    an `NSString` before reading it, preventing crashes on pages that override
    `JSON.stringify`.
- **Image error recovery:** When a provider rejects an attached image, the
  failing attachment is cleared from the active message with a clear notice so
  the conversation can continue instead of failing on every future turn.
- **Cross-conversation state & UI fixes:** Switching or deleting chats now
  clears `activeTaskId`, stale artifacts, pending approvals/questions/plan
  reviews, and quoted references; `DiffViewer` surfaces revert errors instead
  of reporting false success; `BrowserViewport` restricts external opens to
  `http://` and `https://`; and project/schedule saves no longer overwrite
  unrelated workspace config fields.
- **Stream, MCP, and filesystem stability:** Bounded LLM SSE line buffers and
  surfaced inline stream error payloads; cleaned up timed-out MCP `stdio`
  requests, aligned SSE HTTP timeouts, and serialized concurrent `connect_server`
  calls; capped `read_file` size, enabled `?` ignore globs, and skipped
  symlinks in `copy_dir_recursive`; and reaped exited background commands and
  terminal buffers.

### Upgrade and compatibility notes

- Existing `ScheduledTaskConfig` entries and saved conversations load without
  migration; new metadata fields (`skill`, `model`, `last_run_at`,
  `last_run_conversation_id`) default to empty when absent.

### Known issues

- Windows `pwsh` banner-readiness, Windows ConPTY pseudo-terminals, and
  Windows/Linux embedded browser backends remain pending host verification on
  those platforms.

## [0.1.29] - 2026-12-18

### Summary

The Aux Pane Browser is now a real embedded browser: a native child webview
(WKWebView / WebView2 / WebKitGTK) that renders sites the old iframe viewer
could never load, wired fully into the agent — you can ask the agent to open
pages, read them, click, fill forms, and capture screenshots in the same pane
you are looking at.

### Added

- **Embedded native browser (Aux Pane → Browser):** The browser tab now uses a
  native child webview instead of an `<iframe>`, so real sites load (the old
  iframe was blocked by page security headers and our own CSP). Includes an
  address bar with protocol badge, back/forward/reload, multi-tab strip,
  ResizeObserver-driven bounds sync, and per-conversation browser sessions
  that survive chat switches and close with the conversation.
- **`open_browser` agent tool:** The agent can open and reuse browser sessions
  in the Aux Pane (`open_browser` with URL, optional page id, or new tab),
  emitting a UI event so the pane opens live while the agent works.
- **Browser MCP tools:** An in-process `browser` MCP server exposes
  `mcp__browser__*` tools (navigate_page, take_snapshot with element uids,
  click, fill, press_key, evaluate_script, take_screenshot, get_console_logs,
  list_pages, close_page, wait_for, history_navigate), discoverable via the
  tool catalog and usable by the browser subagent.
- **`/browser` subagent now drives the embedded browser:** The browser
  subagent routes its MCP calls through the parent conversation's browser
  session, so delegated web research happens in the pane you can watch —
  no external Chrome required.
- **Rename conversations in the sidebar:** Hovering a conversation reveals a
  rename button (`Pencil`) with an inline title editor (`Enter`/blur saves,
  `Escape` cancels, blank titles revert).
- **Quote conversations into the current chat:** The sidebar's **Quote in
  current chat** action (and the `@` composer menu) attaches another
  conversation as a removable reference chip. The agent receives a compact
  text-only digest (summary + recent turns; images and tool outputs stripped)
  and can page through older text turns on demand via the new
  `read_conversation_history` tool.

### Fixed

- **`@` conversation mention picker:** `@` in the composer now searches all
  conversations (not only the first five), binds references by conversation ID
  instead of broken title text, and attaches them as removable chips.
- **Stray blank console windows on Windows:** Opening interactive terminals or
  running shell commands on Windows no longer pops up a blank external
  PowerShell or `cmd` console window alongside the app.

### Upgrade and compatibility notes

- Browser state is now per conversation; the previous single global browser URL
  is no longer used. Child webviews require Tauri's multiwebview support,
  enabled via the `unstable` feature — no user configuration needed.
- Existing conversations and encrypted history are unaffected; new fields
  (`referenced_conversation_ids`, browser sessions) default safely when absent.

### Known issues

- The embedded browser is verified on macOS aarch64 (build + tests); Windows
  (WebView2) and Linux (WebKitGTK) backends are implemented but pending real
  host verification.
- Browser console capture is bounded to the most recent 200 entries; very long
  sessions drop older logs.

## [Unreleased]

### Added

- **Rename conversations in the sidebar:** Hovering a conversation in the
  sidebar now reveals a rename button (`Pencil`) that opens an inline title
  editor (`Enter` or blur saves, `Escape` cancels, blank titles revert).
- **Quote and reference other conversations:** You can now quote an existing
  conversation into the currently open chat via the sidebar's **Quote in
  current chat** action or attach one from the `@` composer menu as a removable
  reference chip. The agent receives a compact text-only digest (summary +
  recent turns, with images and tool outputs stripped) and can page through
  older text turns on demand via `read_conversation_history`.

### Fixed

- **`@` conversation mention picker:** Typing `@` in the composer now searches
  all conversations (not only the first five), binds references by conversation
  ID rather than broken title text, and attaches them as removable chips.
- **Stray blank console windows on Windows:** Opening interactive terminals or
  running shell commands on Windows no longer pops up a blank external
  PowerShell or `cmd` console window alongside the app.

## [0.1.28] - 2026-12-18

### Summary

Fixes broken shell commands on Windows terminals by preferring PowerShell 7
when installed and making the agent aware of which shell and OS it is driving,
so commands like `cd X && Y` no longer fail with parse errors on Windows
PowerShell 5.1.

### Fixed

- **Windows interactive terminals prefer PowerShell 7 (`pwsh`):** On Windows,
  interactive terminals now launch `pwsh.exe` when installed on `PATH` (unless
  custom terminal arguments or an explicit shell are configured), falling back
  to Windows PowerShell 5.1 (`powershell.exe`).
- **Agent shell and OS awareness:** The agent is now informed of the host OS
  and which shell it is driving—including that `run_shell_command` uses
  `cmd /C` on Windows (`bash -c` elsewhere)—and receives an explicit warning
  that `&&` and `||` are invalid in Windows PowerShell 5.1, preventing commands
  like `cd X && Y` from failing with `"The token '&&' is not a valid statement
  separator"`.
- **Shell reported on terminal open:** `open_terminal` results now report which
  shell was opened.

### Upgrade and compatibility notes

- Users with Windows PowerShell 7 installed will get `pwsh` as the default
  interactive terminal shell; pin a shell explicitly in terminal settings to
  keep a different default. Users with custom terminal arguments configured
  keep `powershell.exe` as before.

### Known issues

- The `pwsh` preference and PowerShell banner readiness handling are verified
  by unit tests on macOS only; verification on real Windows 10/11 hosts is
  tracked in the backlog before broader rollout claims.

## [0.1.27] - 2026-12-17

### Summary

Fixes MCP server configuration persistence across app updates, restarts, and
Settings saves by storing user-managed MCP servers and connection states in
`~/.supergravity/mcp_config.json` (mirroring `~/.supergravity/skills/`) and
preventing stale frontend snapshots from overwriting backend-updated settings.

### Fixed

- **MCP servers disappearing after updates or Settings saves:** Adding,
  connecting, disconnecting, or removing MCP servers now persists atomically
  (`0600` permissions on Unix) to user-owned `~/.supergravity/mcp_config.json`
  instead of relying solely on `config.toml`, so app updates, unrelated
  Settings saves, and config resets can no longer wipe configured MCP servers.
- **Stale Settings snapshot clobbering backend config:** `saveConfig` now
  merges partial UI updates onto a fresh backend `get_config()` snapshot before
  writing `config.toml`, preventing unrelated preference edits from erasing
  backend-mutated fields such as `command_allowlist`, providers, or legacy MCP
  entries.
- **Connect/Disconnect and external server removal not sticking across
  restarts:** Disconnecting or re-connecting an MCP server now persists its
  `disabled` state in `~/.supergravity/mcp_config.json`, and removing an
  externally discovered server (`~/.mcp.json` or plugin `.mcp.json`) records it
  in `removedServers` so startup discovery does not resurrect it.

### Changed

- Legacy MCP server entries stored in `config.toml` automatically load and
  migrate into `~/.supergravity/mcp_config.json` on startup so existing users
  keep their configured servers without re-entering them.
- Settings → MCP description updated to clarify that user servers save to
  `~/.supergravity/mcp_config.json`.

### Upgrade and compatibility notes

- None. Existing `config.toml` MCP entries migrate automatically into
  `~/.supergravity/mcp_config.json` on first launch.

### Known issues

- None.

## [0.1.26] - 2026-12-17

### Summary

Introduces dynamic request-matched activation, on-demand discovery, and automatic
context eviction across Skills, MCP tools, and heavy built-in tool packs — cutting
idle Turn-1 base prompt overhead by up to ~82% on multi-server setups while
keeping every capability immediately activatable on demand.

### Added

- **Local field-weighted BM25 retrieval (`src/skills/retrieval.rs`):** Zero-dependency,
  sub-millisecond identifier-aware tokenizer (`camelCase`, `snake_case`, `kebab-case`,
  paths) and Okapi BM25 ranker weighting titles (`3.0×`), server IDs / schema parameter
  names (`2.0×`), and descriptions (`1.0×`) with 4-character prefix stemming and
  single-server tag boosts.
- **Dynamic skill discovery & automatic eviction:** Catalogs with `> 8` skills now
  inject only the top-6 request-matched skills plus a 1-line discovery pointer into
  `<skills>` (small setups `≤ 8` pass through unchanged). Agents can discover hidden
  skills on demand via the new read-only `search_skills` tool, and older `SKILL.md`
  reads beyond the **2 most recent** are automatically evicted to 1-line stubs during
  prompt assembly without modifying persisted transcripts.
- **Dynamic MCP tool activation & LRU eviction:** Connected MCP catalogs with `> 12`
  tools now attach only request-matched and recently activated schemas (up to **15**
  active tools in per-conversation LRU order with **8** guaranteed hot slots, sorted
  deterministically by `(server_id, name)` to preserve KV-cache prefix reuse). Agents
  can discover and activate additional MCP tools mid-turn via the new read-only
  `search_mcp_tools` tool (`Query`, optional `Server`, optional `Limit`), with
  automatic mid-loop tool-list refresh on search, steering, and compaction.
- **Passive match precision gating:** Turn-1 passive MCP auto-attachment strips
  generic conversational/CRUD words (`list`, `get`, `show`, `read`, `size`,
  `message`, `prompt`, etc.) and enforces a `1.2` confidence floor so neutral prompts
  attach `0` unrelated MCP schemas, while explicit `search_mcp_tools` calls retain
  full recall.
- **Contextual gating for heavy built-in tool packs:** The 15-tool Terminal/TUI
  co-op cluster (plus its verbose preamble paragraph) and the 6-tool Orchestration
  cluster (`invoke_subagent`, `define_subagent`, `send_message`, `manage_subagents`,
  `schedule`, `swarm`) now stay deferred on neutral turns while `open_terminal`
  remains always available, activating automatically the moment a terminal opens,
  `open_terminal` runs, or the user's request mentions terminal/TUI or delegation
  work.
- **Vendor-neutral architecture paper:** Added
  `docs/DYNAMIC_SKILL_MCP_ACTIVATION_STUDY.md` documenting the 2024–2026 research
  foundations, unified 3-stage lifecycle, exact algorithms, and iterative live
  measurements.

### Changed

- Built-in static tool manifest (`internal-tools/SKILL.md` and
  `supergravity/references/tools.md`) updated from 32 to **34** static tools (20
  always available including `search_skills` and `search_mcp_tools`, 14
  `enable_write`).
- Subagents with `enable_mcp = false` now reject `search_mcp_tools` at runtime
  dispatch alongside `mcp__*` calls.
- Live turns render a compact `<tool_inventory>` listing active built-in tools plus
  on-demand pack notes instead of repeating all 34 static tool names on every turn.

### Upgrade and compatibility notes

- None. Existing skills, MCP server configs, and conversation histories work with
  zero migration; small setups (`≤ 8` skills and `≤ 12` MCP tools) pass through
  unfiltered automatically.

### Known issues

- None.

## [0.1.25] - 2026-12-17

### Summary

Delivers full Human + AI Co-op Terminal support (per-terminal Watch / Co-pilot /
Drive modes, DECCKM-aware semantic keys with millisecond-paced timing, universal
TUI selection highlight tracking, cross-platform terminal PNG screenshots,
zero-token `watch_terminal`, one-hotkey `Cmd/Ctrl+Shift+L` screen handoff, live
mid-turn steering, and `M = 5` terminal observation masking) together with all
security, reliability, and lean-codebase fixes from the 2026-12-17 repository
audit.

### Added

- **Co-op Terminal modes & live collaboration HUD:** Per-terminal **Watch**
  (read-only), **Co-pilot** (approval-gated writes), and **Drive** (autonomous
  with 1.5 s human-always-wins preemption) controls in both the Aux Pane and
  Terminal Drawer headers, a live agent keystroke HUD, and
  `highlight_terminal_region` overlays (usable even in Watch mode).
- **DECCKM-aware semantic keys & compound terminal writes:** `write_terminal`
  now supports semantic `Keys` (arrows, function keys, Ctrl/Alt chords, and
  millisecond-precision `Wait:<ms>` paced steps), an `ExpectBuffer` guard
  (`normal` vs `alternate`), and compound `WaitForChangeMs` + `IncludeScreen` +
  `SinceFingerprint` + `IncludeRowNumbers` observation in a single turn.
- **Universal TUI selection & cursor grounding:** `get_terminal_screen` and
  `write_terminal(IncludeScreen: true)` now detect inverse-video and
  distinct-background selection bars (`highlighted_rows`), return the active
  line text at the cursor (`cursor_line`), and report `elapsed_ms` since the
  prior cached frame so agents can track selected rows and navigate any TUI
  table or menu without per-app hardcoding.
- **Cross-platform terminal visual capture ("Eyes"):** `capture_terminal_image`
  renders the live xterm buffer onto an auto-scaling 2D canvas PNG (with
  optional 0-based row/column rulers, no OS screen-recording permission needed).
- **Zero-token async `watch_terminal` & one-hotkey handoff:** `watch_terminal`
  wakes on OSC 133 shell command completion (`command_exit` / `non_zero_exit`),
  ANSI-stripped output patterns, or live rendered TUI screen matches (with
  immediate on-screen pre-check). Press `Cmd/Ctrl+Shift+L` (or click **Ask
  screen**) to hand the live terminal view and selection straight to chat.
- **Live mid-turn steering:** Send chat messages or `Cmd/Ctrl+Shift+L` terminal
  selections via the **Steer** button beside **Stop** while a turn is running —
  waking any sleeping `watch_terminal` immediately, injecting your message
  before the next step, and refreshing the turn's remaining iteration budget
  instead of locking the composer.
- **Bundled `coop-terminal` built-in skill:** Goal-by-goal TUI co-op playbook
  seeded automatically (20 bundled skills, 32 static agent tools documented in
  `internal-tools/SKILL.md`).

### Fixed

- `open_terminal` now enforces the same workspace `Cwd` boundary,
  `command_denylist`, sandbox scope, and command approval rules as
  `run_command`, and newly opened agent terminals default to **Co-pilot** mode
  when command approval (`always_ask` / `require_command_approval`) is enabled.
- Co-pilot terminal approval now pins the exact terminal ID shown in the
  approval card so changing focus during the prompt cannot redirect approved
  keystrokes into a different terminal.
- Terminal screen-change notifications now enforce a 200 ms `maxWait` ceiling so
  fast-redrawing TUIs cannot starve debounced change events.
- MCP Server-Sent Events (SSE) connections now use a dedicated streaming HTTP
  client without the 15-second total request timeout (preventing silent
  disconnects after 15 s) and cap per-message SSE buffering at 4 MiB.
- `fetch_url` now blocks non-HTTP(S) schemes and cloud metadata endpoints,
  requires explicit approval for localhost/private-network URLs (and blocks
  public-to-private redirects), and streams response bodies with a 2 MiB RAM
  cap before conversion.
- Encryption keys (`~/.supergravity/brain/key`), conversation files, and
  `config.toml` are now written atomically with owner-only (`0600`) permissions
  on Unix; `tui_registry.json` and `skills-manifest.json` also save atomically
  via sibling temp file + rename so crashes mid-write cannot corrupt state.
- Tool lifecycle hooks (`PreToolUse` / `PostToolUse`) now enforce a 15-second
  timeout with process cleanup, use `cmd /C` on Windows instead of hard-coded
  `bash`, and fail closed on spawn errors or timeouts for `PreToolUse` hooks.
- Stopping a running task now always clears the terminal **Watching** badge
  (even when the watch future is aborted), dismisses open `ask_question` and
  plan-review cards in the UI, and unblocks `ask_question`, plan review, and
  terminal screen-change waits immediately on task cancellation.
- Recursive folder listing (`list_dir`) is now capped at 10,000 entries with a
  `truncated` flag, and `capture_terminal_image` rejects oversized PNG payloads
  (> 6 MiB) and prunes old captures to the 20 newest files per conversation.

### Changed

- **Terminal token diet & `M = 5` observation masking:** Screen snapshots now
  trim trailing spaces by default, omit redundant `viewport_colors` and
  duplicate `viewport_text` on fingerprint diffs, and mask superseded terminal
  tool observations older than the latest 5 frames in LLM requests while
  preserving full transcripts on disk.
- Removed 10 unused npm/Rust dependencies (replacing unused `vite-plugin-tauri`
  with direct `@tauri-apps/cli`) and 4 unused Tauri plugins
  (`tauri-plugin-fs`, `tauri-plugin-clipboard-manager`,
  `tauri-plugin-notification`, `tauri-plugin-positioner`) along with their
  unused WebView capabilities, reducing bundle size (~2.5 MiB smaller on macOS)
  and WebView permission surface.
- Split `src/agent/mod.rs` (`policy.rs`, `storage.rs`, `web.rs`) and
  `src/terminal/mod.rs` (`bridge.rs`, `watcher.rs`) by responsibility and
  deduplicated internet-access authorization across `search_web` and
  `fetch_url`.

### Upgrade and compatibility notes

- When `always_ask` / `require_command_approval` is enabled, newly created agent
  terminals start in **Co-pilot** mode instead of **Drive**; switch a terminal
  to **Drive** in its header bar whenever you want uninterrupted agent input.
- Existing `config.toml`, `tui_registry.json`, and encrypted conversations load
  without migration; permissions on newly saved `config.toml` and brain key
  files tighten to `0600` on Unix automatically.

### Known issues

- Live `btop` binary capture and Windows/Linux `--screenshot` exit behavior are
  verified via unit/fixture tests locally; full cross-platform bundle checks run
  in the tag-triggered Release workflow.

## [0.1.24] - 2026-12-17

### Summary

Hardens agent control, prompt adherence, context compaction, command approvals,
and workspace security: stopping a running turn now halts queued tool calls
immediately with visible confirmation, Custom Global and Project system prompts
are enforced in a mandatory high-priority hierarchy at the end of the system
prompt (and the project selector no longer misreports unattached chats),
mid-turn context compaction preserves the active user task using a read-only
checkpoint summary instead of hijacking the turn, command approval prompts
retire cleanly instead of stacking or getting stuck, and security and
data-safety gaps found in the 2026-12-16 repo audit are closed.

### Added

- Per-card **Always allow** button on command approval prompts for safe shell
  commands, persisting the command prefix to the global `command_allowlist` and
  running the command in one click.
- Cross-conversation pending-approval banner above the composer when a
  background or scheduled chat is waiting on command approval, with quick
  **View**, **Approve**, and **Deny** actions.
- Source badge (such as `Subagent: <role>`) on approval cards raised by
  subagents or swarm workers so their origin is clear in the active chat.
- `/compact <instructions>` (compact-and-continue) alongside bare `/compact`
  (compact-and-stop): bare `/compact` checkpoints prior history into a read-only
  summary and pauses cleanly for your next prompt, while
  `/compact <instructions>` checkpoints history and immediately runs your
  follow-up request on the freed context.

### Fixed

- Stopping a running turn now acts as a real runtime gate instead of advisory
  chat text. Clicking **Stop** or typing a standalone `stop`, `/stop`, `abort`,
  `halt`, or `cancel` mid-turn shows **Stopping…**, cancels the active task and
  any child subagents immediately, drops remaining queued tool calls before they
  execute, terminates spawned shell process trees, retires open approval cards,
  and posts `Stopped by user.` in chat.
- Timed-out, cancelled, or aborted approval cards now disappear automatically
  instead of staying stuck on screen; clicking an already-expired card clears it
  cleanly without error, and `y`/`n` keyboard shortcuts always target an
  answerable card without rotating stale cards through the queue.
- Leaving an approval card unanswered until its 120-second timeout now tells the
  agent the user appears away and suppresses further approval prompts for the
  rest of that turn, preventing repeated back-to-back timeouts.
- Subagent, swarm worker, and scheduled-task approval prompts are now routed to
  the parent chat (or surfaced via the cross-conversation banner) instead of
  blocking unseen for 120 seconds.
- Global `command_allowlist` entries are now honored across all permission
  presets, including `always_ask`, while still enforcing `command_denylist`.
- `search_web` and `fetch_url` approval cards now display a non-empty
  description line matching shell command approval cards.
- Shell commands containing unquoted chaining, redirection, or subshell
  operators (`&&`, `||`, `;`, `|`, `` ` ``, `$(...)`, `>`, `<`, newlines) can no
  longer piggyback on an allowlisted leading command to bypass approval or the
  workspace sandbox.
- `search_files` now enforces the same workspace file-boundary check as
  `read_file`, `write_file`, and `edit_file`, and `.ssh` protection now blocks
  relative and Windows-style (`\.ssh\`) paths as well as `/…/.ssh/…`.
- Cancelling an agent task on Unix now places spawned shells in their own
  process group so `SIGTERM` kills the full child process tree rather than
  leaving grandchildren running.
- Overlapping messages on the same conversation are now prevented from running
  concurrently and overwriting each other's transcript history.
- Copying a folder into a subdirectory of itself is now rejected instead of
  recursing indefinitely.
- Conversation saves (`metadata.json` and `transcript.jsonl`) now write
  atomically via a sibling temporary file and rename so a crash mid-write cannot
  corrupt saved history.
- Background command output buffers are capped at 1 MiB (on UTF-8 boundaries),
  finished background command entries are pruned, and timed-out or aborted
  approval/question map entries are cleaned up automatically.
- Mid-turn context compaction no longer derails the active task: compaction
  summaries are stored out-of-band as a factual, read-only checkpoint injected
  into the system prompt (never as a `role: "user"` message containing competing
  "Pending Next Steps"), completed earlier turns are compacted before touching
  the active turn, and if an active turn itself exceeds 80% of the working
  window (such as during interactive terminal testing) the active user prompt is
  pinned verbatim without duplicating entries in the chat transcript or
  `transcript.jsonl`.
- Custom Global System Prompt, Project-Scoped System Instructions, Conversation
  System Instructions, and workspace/global rules are now placed at the end of
  the system prompt (after skills, tool inventory, and MCP status) inside an
  explicit `<user_instructions priority="mandatory">` hierarchy
  (`Global → Project → Conversation → Rules`, with `Conversation > Project > Global`
  precedence) so the agent treats them as non-negotiable instructions rather
  than buried optional notes.
- Conversations not attached to a project (`project_id: null`) now honestly show
  `No Project (Single Workspace)` in the header selector instead of displaying
  the workspace's active project while silently omitting that project's system
  instructions on send.
- `--screenshot <out.png>` no longer exits `0` having written nothing on macOS
  and Windows: CLI help now labels it `(Linux only)`, missing-path invocations
  exit `2`, non-Linux platforms fail fast with exit `1` naming the OS without
  creating directories or files, and Linux capture/write errors now exit `1`.
- TUI app detection (`identify_terminal_app`, `detect_terminal_mode`,
  `extract_terminal_regions`) now recognizes real `k9s 0.51.0` screens
  (live-verified against an isolated throwaway PTY fixture) and real `btop`
  layouts, and supports optional ANSI foreground color matching via
  `viewport_colors` (`detection[].colors` in `tui_registry_add`).

### Changed

- Removed the unused `async-channel` and `thiserror` Rust dependencies and
  duplicate `SUPERGRAVITY_BRAIN_DIR` lookup in brain-key initialization.

### Upgrade and compatibility notes

- Existing saved conversations (`metadata.json` and `transcript.jsonl`) and
  `tui_registry.json` files remain fully backward compatible; new
  `compacted_summary` and `detection[].colors` fields default safely when absent.
- Existing standalone conversations (`project_id: null`) that previously
  appeared under the workspace's active project in the header selector will now
  honestly display **No Project (Single Workspace)** until you explicitly attach
  them to a project.

### Known issues

- `--screenshot <out.png>` capture is implemented on Linux (WebKitGTK) only;
  macOS and Windows now exit non-zero with a clear platform message instead of
  silently exiting `0` without writing a file.
- `btop` real-layout TUI detection was verified against a faithful fixture on
  macOS because `btop` was not installed on the build host (`k9s 0.51.0` was
  live-verified against an isolated throwaway PTY fixture).

## [0.1.23] - 2026-12-16

### Summary

Fixes a sustained idle CPU burn: with the terminal drawer or the artifact
pane's terminal tab open, the app and its web content process no longer spin
at over 100% CPU while nothing is happening. Terminal focus behavior is
unchanged from the user's point of view, and two latent terminal-focus bugs
are fixed along the way.

### Fixed

- Idle CPU burn eliminated. Opening the terminal drawer (or the artifact pane
  terminal tab) with a live terminal previously started a tight
  focus-sync loop: every focus response rebuilt the terminal list in the
  frontend, which re-triggered the focus effect, which issued another focus
  request, forever. The app and WebContent processes each burned more than
  100% CPU while idle. Focus sync is now deduplicated, terminal list updates
  keep referential stability when nothing changed, and a single component
  owns focus syncing, so idle IPC traffic drops to zero.
- Terminal owner-mismatch error fixed. Viewing a terminal owned by another
  conversation from the viewport no longer fails with "Terminal is owned by
  another conversation"; the focus sync now passes the terminal's actual
  owner conversation.
- Terminal focus no longer flip-flops. Closing the terminal drawer or
  switching surfaces no longer races between clearing and re-selecting the
  active terminal, so the selected terminal stays stable.

### Changed

- Terminal tab clicks in the drawer and artifact pane are now local-only UI
  selection; backend focus syncing happens in one place (the terminal
  viewport manager) instead of three competing effects.

### Verified

- Frontend test suite: 88 passed, 0 failed (20 suites), including new
  regression tests for focus IPC deduplication, reference stability, guard
  reset on error, and stale out-of-order response rejection.
- `tsc --noEmit` clean.
- Rust: `terminal_utf8_tests` 18 passed; `terminal::tests` 12 passed.
- Live idle CPU re-measured after rebuild (see release verification).

## [0.1.22] - 2026-12-13

### Summary

A reliability and security release: long conversations no longer blank or hang
mid-answer, agent tool calls no longer panic on non-ASCII content, the file and
command sandbox has fewer holes, and quitting the app now actually kills its
terminals.

### Added

- Settings now show whether Compact Mode is on or off from the saved value
  (the checkbox existed but always rendered unchecked).
- The terminal scrollback setting is honored by new terminals instead of being
  hardcoded to 5000 lines.
- Workspace lifecycle hooks (hooks shipped inside a cloned repository) only run
  when you explicitly trust them with `SUPERGRAVITY_TRUST_WORKSPACE_HOOKS=1`.
  Hooks in your home directory are unaffected.

### Fixed

- Streaming answers no longer blank out mid-turn while the agent is using
  tools; approval and question cards survive a transient IPC failure instead of
  vanishing.
- Agent tasks no longer hang as "Running" forever when a web fetch or
  auto-compaction result ends mid-character on multi-byte text (UTF-8).
- Concurrent background commands no longer overwrite each other's tracking, and
  cancelling one can no longer signal a recycled process ID.
- A file error in a conversation you are not viewing no longer replaces the
  error banner of the conversation you are viewing.
- Terminal output buffering is batched, so chatty programs no longer make the
  interface sluggish; closing a terminal tab kills the whole process tree
  immediately instead of polling the process table.
- Quitting the app now kills all live terminals; previously detached shell
  processes could outlive the app.
- A skill file with malformed content is skipped with a warning instead of
  preventing the app from starting or skills from reloading.
- Editing an MCP server's settings now applies on reload instead of keeping the
  stale definition; slow MCP tool calls (up to 120s) no longer fail on the old
  flat 15-second timeout.
- `search_files` skips files over 10 MB instead of loading them fully into
  memory, and honors the configured ignore patterns; recursive directory
  listings now include hidden files like flat listings do.
- Model refresh uses the full request timeout instead of a 2-second probe, so
  slow local providers are discovered reliably.
- The file sandbox denies access when no workspace roots are configured
  instead of allowing everything; the `/tmp` allowance no longer matches
  sibling directories like `/tmp_evil`.
- Command allowlist entries match the command's leading word rather than any
  substring, so an allowlisted `ls` no longer auto-approves `rm -rf ~ # ls`.
- Subagents inherit the parent conversation's project, so project permission
  presets apply to subagent tool calls; research subagents cannot write files
  or call MCP tools when configured not to.
- `edit_file` rejects an empty search string instead of silently prepending or
  interleaving text.
- Long-running commands (including approval waits) are no longer cut off by the
  outer tool timeout.

### Changed

- Eight dead configuration fields were removed from the settings surface
  (`ui.sidebar_width`, `ui.terminal_height`, `ui.artifact_panel_width`,
  `ui.animations_enabled`, `agent.browser_allowlist`,
  `terminal.font_size`, `terminal.font_family`, `terminal.theme`). Existing
  config files still load; the stale keys are ignored.
- Default values for several settings are aligned between the frontend and
  backend (max subagents, non-workspace file access, internet access policy,
  terminal geometry, recent-path limit, ignored patterns).
- MCP log rotates at 5 MB instead of growing without bound.

### Upgrade and compatibility notes

- Existing configuration files remain readable; removed keys are ignored on
  load. No manual migration is required.
- If you rely on lifecycle hooks shipped inside cloned repositories, set
  `SUPERGRAVITY_TRUST_WORKSPACE_HOOKS=1` to keep them running; untrusted hooks
  are now skipped by default.

### Known issues

- The workspace-hook trust gate is an environment variable; a `config.toml`
  flag is planned follow-up work.
- Terminal cleanup on app exit is verified by unit test but has not been
  exercised in a live launched app for this release.

## [0.1.21] - 2026-12-13

### Summary

Security hardening for the agent's file and command sandbox, plus the
previously non-functional compact mode setting now works, and the end-to-end
test suite is repaired and enforced in CI before any release can be published.


### Fixed

- File sandbox path traversal closed: paths using `..` segments (for example
  `/workspace/project/../../etc/passwd`) or a sibling-directory prefix without
  a separator (for example `/workspace/project_evil/secret.txt`) are now
  correctly rejected when reading files or scoping commands.
- Command denylist bypass fixed: dangerous-command patterns (such as `rm -rf`
  or `sudo`) are matched against the full command line, so wrapping them in
  another command (for example `bash -c 'rm -rf /'`) no longer evades the
  block.
- Approving a command no longer bypasses the sandbox scope check: an
  out-of-scope command is blocked before any approval prompt is offered. The
  command allowlist remains the deliberate way to permit out-of-scope commands.

### Changed

- The "compact mode" setting (Settings → Preferences) now works: when
  enabled, agent tool activity renders as a minimal inline pill instead of a
  collapsible card per group, keeping prose messages readable in long
  conversations. Toggling takes effect immediately.

### Upgrade and compatibility notes

- None. No configuration format changes.

### Known issues

- None.

## [0.1.20] - 2026-12-13

### Summary

Long conversations stay usable: agent tool results are now size-capped so a
single large file read or search can no longer crowd out the conversation,
vision models behind local providers are detected correctly, and background
tasks stop stealing the side pane.

### Added

- `read_file` accepts a `MaxChars` limit and caps unbounded reads (default
  16,000 characters, hard cap 50,000); `search_files` accepts `MaxResults`
  (default 100). Oversized results always carry an explicit truncation
  marker with a hint for retrieving the rest.
- Detected model vision capability is persisted per provider, so vision
  models keep working across restarts before the next model-list refresh.

### Fixed

- Vision capability detection now recognizes the flat model payloads reported
  by local servers such as Splash 1.8 (`vision` / `input_modalities` as
  top-level fields), which previously caused image turns to fail or be
  misrouted to non-vision models.
- Large `run_command` output is capped at roughly 30,000 characters, keeping
  the beginning and the end (where errors appear) and reporting what was
  omitted, instead of flooding the conversation.
- Background tasks no longer force-switch the Aux Pane to the Tasks tab when
  they start; the pane stays on whatever the user had open.

### Changed

- Repository safety policy documented for agents: interactive testing must
  never touch real infrastructure (Kubernetes contexts, cloud profiles,
  production credentials) without explicit per-step approval.

### Upgrade and compatibility notes

- Provider configs gain an optional `model_vision` map; existing configs load
  unchanged and the map fills in on the next model refresh.

### Known issues

- Capped tool results require a follow-up read (line range, narrower search,
  or redirected command output) to see content beyond the cap; the marker in
  the result states exactly how.

## [0.1.19] - 2026-12-12

### Summary

The agent can now interpret recognized interactive terminal apps using their
rendered screens, helping it make more grounded choices when working in the
integrated terminal.

### Added

- The agent can identify Vim, k9s, htop, and lazygit, detect their input modes,
  and extract named regions from their rendered screens.
- The terminal bridge provides rendered-screen snapshots and selection
  retrieval, and can insert selected text into the composer draft.
- Debounced screen-change notifications let the agent wait for terminal
  updates instead of repeatedly polling the screen.

### Fixed

- TUI detection avoids false matches when Vim source mentions "k9s" or
  "status"; k9s search and filter modes now require their expected prompts.

### Upgrade and compatibility notes

- Existing configuration files work unchanged; no migration is required.

### Known issues

- Vim insert-mode detection depends on Vim displaying its mode (for example,
  with `showmode` enabled). Live end-to-end testing covered Vim; the htop, k9s,
  and lazygit detection patterns have automated coverage but were not live
  validated in this release.
- The separate AI vision regression noted in v0.1.18 remains untriaged pending
  a reproducible provider/model-specific report.

## [0.1.18] - 2026-12-11

### Summary

Adds live configuration reload, a split workspace navigator, configurable
approval keys, optional reasoning bubbles, and more reliable long-running agent
tasks. Agent-opened terminals no longer switch the user's active conversation.

### Added

- Reasoning can appear in dismissible live bubbles, inline, or both. Bubble
  display is optional and defaults to the existing inline behavior.
- Settings can capture approve/deny keybinds for pending shell approvals.
  Defaults are `y` and `n`; keys are ignored in text inputs and while Settings
  is open.
- The auxiliary Files and Artifacts tabs now show a full-height workspace
  navigator beside the selected preview.
- The agent receives a built-in `internal-tools` skill documenting tool names,
  parameter casing, required arguments, and availability gates.

### Fixed

- Long conversations now auto-compact before the inherited provider context
  limit: the agent works within 80% of the reported window or 262,144-token
  fallback, reserving the remainder for responses, pending tool output, and
  estimate drift.
- Agent-opened terminals activate the returned terminal in the Aux Pane without
  switching the active chat. Terminal tabs stay with their owning
  conversations, exited sessions leave active lists, and optional commands wait
  for viewport and shell readiness before being sent.
- Questions, command approvals, and plan reviews are deduplicated and scoped to
  their conversation. Submitting an already-resolved prompt is a no-op.
- Assistant narration accompanying tool calls now appears as a visible
  transcript card even when the tool activity group is collapsed.
- External edits to `config.toml` now reload while the app runs. Settings
  refuses a stale save and asks the user to reload rather than overwrite an
  external edit.

### Changed

- The context gauge and Settings now show the 80% working cap used by
  auto-compaction, not the raw inherited provider limit. Explicit Context Length
  remains unchanged.
- Max Iterations now supports 1–1000, honors the configured value in goal mode,
  and defaults consistently to 50. Three consecutive empty responses with no
  tool calls stop with a clear stall message.
- Project and application settings retain their existing defaults when new
  fields are absent. New approval keys default to `y`/`n`; reasoning display
  defaults to inline.

### Upgrade and compatibility notes

- Existing configuration files remain readable. The new UI preferences receive
  defaults when absent; Max Iterations is clamped to 1–1000.
- Inherited context continues to use an 80% working cap, with the remaining
  20% reserved. This is a fixed fraction rather than a Max Tokens-aware reserve,
  so a very high output limit can consume some of it.

### Known issues

- A separate AI vision regression is still untriaged because no current
  provider/model-specific reproduction is available. The previously fixed
  top-level `architecture.input_modalities` detection issue is included in
  v0.1.17.
- Approval keybinds were covered by automated tests but were not manually
  exercised because no command approval prompt arose during the retest.
- The context-headroom change was verified by tests and builds; a long run
  against a real provider was not exercised for this change.

## [0.1.17] - 2026-12-11

### Summary

Adds response-speed history, reliable terminal control input, and a patched
KaTeX dependency, with clearer scheduled-task and project permission behavior.

### Added

- The Model state card shows the current tok/s rate, its change from the
  previous response, and recent per-response bars with a dynamic maximum and
  dashed average reference. History remains visible while idle.

### Fixed

- `write_terminal` decodes documented Unicode and control-key escapes before
  sending bytes to the PTY; the 16000-byte limit is applied after decoding.
- PTY writes now wait for completion, retry interrupted system writes, and
  surface write failures instead of reporting queued input as written.
- `read_terminal` literal matches no longer treat a plain command-line echo as
  command output.
- One-shot scheduled tasks now retain their full names, show fired/expired
  state, persist completion, and resume after restart. Legacy overdue timers
  without conversation context expire instead of being replayed.
- Project command approval now follows the selected preset. Inherit Global
  follows the global policy, Default prompts outside project scope, and Auto
  prompts only for risky commands; stale hidden overrides are cleared.
- Commands requiring approval now prompt once instead of twice.
- A command that is not approved now reports why it was gated and whether you
  rejected it or simply did not answer, instead of a single "denied by user or
  timed out" line. Examples: `Command not run: the user rejected it (global
  require_command_approval is enabled). Command: rm -rf /tmp/x` and
  `Command not run: it was not answered within 120 seconds (project permission
  preset is 'auto' and the command matches the dangerous pattern 'sudo ')`.
- Changing a project's permission preset away from Always Ask now clears the
  stored command-approval override, so `config.toml` no longer claims a rule
  the agent never applies.

### Security

- Upgraded all KaTeX consumers to 0.19.1. `npm audit --omit=dev` reports no
  production dependency advisories.

### Changed

- Refreshed the application icon design across platforms. The PNG source icons
  are RGBA-formatted for Tauri compatibility.
- Removed the inert "Approval Mode" setting from Settings. Nothing read it, so
  it could contradict the approval checkbox next to it; that checkbox
  (`require_command_approval`) is the switch that actually gates commands.
  Existing configs keep working — the stale key is ignored on load.

### Upgrade and compatibility notes

- Existing configuration remains readable. New one-shot timer state fields
  default safely for existing schedules; overdue legacy timers without
  conversation context are marked expired rather than rerun.
- Saving a project clears a legacy `require_command_approval` override unless
  the preset is Always Ask.

### Known issues

- A local signed 0.1.16-to-0.1.17 round-trip passed at an isolated test path.
  The official GitHub stable endpoint and the user's custom install path
  remain unverified; those require the published 0.1.17 build.
- A previously reported AI vision regression remains unresolved and was not
  investigated in this release.

## [0.1.16] - 2026-12-11

### Summary

Supported Supergravity installations can now check for signed updates and
install them in place from Settings.

### Added

- Settings can check the stable update endpoint, download and verify a signed
  update, show download progress, install it, and restart the app.
- Updates apply to the currently running installation path, including a
  non-default macOS location.

### Security

- Updated DOMPurify to 3.5.1 and removed the unused Zod dependency. No
  high-severity production dependency advisories remain. A low-severity KaTeX
  advisory is tracked for a separately validated dependency upgrade.

### Upgrade and compatibility notes

- Version 0.1.15 does not include the updater. Install 0.1.16 manually once;
  subsequent updates can be installed from Settings.
- Linux AppImage, Debian, RPM, Windows MSI/NSIS, and macOS Apple Silicon
  installations use signed update artifacts. The Arch/CachyOS package remains
  managed by pacman.
- No manual configuration migration is required.

### Known issues

- `write_terminal` does not yet translate textual control-key escape notation
  for Ctrl-C or the Up arrow into control bytes; such input may reach the
  terminal literally.
- A `read_terminal` literal wait can match echoed input before the command's
  output appears.
- A previously reported AI vision regression remains unresolved and was not
  investigated in this release.

## [0.1.15] - 2026-12-11

### Summary

Terminal sessions are more reliable for both users and agents, while large
conversations are easier to navigate and remain more responsive during replies.

### Added

- Select text in a terminal, insert it into the existing chat draft, and ask the
  agent to inspect the current selection. Insertion does not send automatically.
- Chat messages show sender labels and local timestamps, with day separators for
  today, yesterday, and older dates. The display name is configurable and
  defaults to `User`; no profile avatars are shown.

### Fixed

- Closing a terminal tab now terminates its PTY process group and child
  processes. Open terminals remain correctly associated with their
  conversations, and closing one tab no longer breaks bridge requests for other
  terminals.
- Agent terminal tools can use terminals opened by the user and resolve the
  default target from UI focus instead of silently choosing an unrelated
  session. The agent can inspect the live xterm screen even when its renderer is
  hidden.
- Empty terminal selections are distinguished from an unavailable bridge, and
  selection write-back preserves the existing unsent draft unless a safe
  replacement is possible.
- Unchanged historical Markdown is no longer reparsed for every streamed token.
  Stream updates are batched to reduce rendering work in long conversations.

### Changed

- Agent terminal input now sends raw supplied keystrokes without adding a
  newline.
- Release workflow actions were updated to versions compatible with the
  Node 24 action runtime.

### Upgrade and compatibility notes

- Existing configuration files without a display name default to `User`. No
  manual configuration or conversation migration is required.

### Known issues

- `write_terminal` does not yet translate textual control-key escape notation
  for Ctrl-C or the Up arrow into control bytes; such input may reach the
  terminal literally.
- A `read_terminal` literal wait can match echoed input before the command's
  output appears.
- A previously reported AI vision regression remains unresolved and was not
  investigated in this release.

## [0.1.14] - 2026-12-10

### Summary

Full-screen terminal applications now render correctly in the integrated
terminal, and the auxiliary pane can grow to half the window on any display so
it can sit beside the chat.

### Fixed

- Full-screen terminal applications such as `k9s` no longer print raw escape
  codes as text. Terminal output is read as a byte stream and decoded only on
  complete UTF-8 characters, so a multi-byte character split across two reads
  no longer becomes a replacement character and break the escape sequence that
  follows it. This affects the integrated terminal drawer and the terminal tab
  in the auxiliary pane.
- Trailing partial output is now flushed when a terminal exits, instead of
  being discarded.

### Changed

- The auxiliary pane can be dragged to 50% of the window width on any display,
  replacing the previous fixed 980-pixel ceiling. Double-clicking the resize
  handle now snaps the pane to half the window instead of resetting it to a
  fixed width. The pane still cannot be dragged narrower than its minimum
  width, and a pane widened on a large monitor is re-clamped when the window
  is moved to a smaller display.

### Upgrade and compatibility notes

- A pane width saved by an earlier version is preserved. Widths above the new
  half-window ceiling are clamped on the next window resize.
- None for configuration, providers, or stored conversations.

## [0.1.13] - 2026-12-10

### Summary

Consolidates the bundled skill library, reduces the always-injected skill
description payload, and adds a durable session-continuity skill.

### Changed

- Consolidated four browser diagnostic skills into `browser-debugging`, with
  focused accessibility, cookie, performance, and memory references.
- Consolidated the four swarm roles into one `swarm` skill with isolated worker,
  monitor, narrator, and pane references. Role-specific compaction guidance is
  retained.
- Renamed `agy-customizations` to `customizations` and merged the Supergravity
  guide and expert material into `supergravity`.
- Reduced bundled skill descriptions to 5,240 characters across 18 skills;
  detailed procedures remain available through references.
- Added repository guidance, a bug-report template, and release-note standards.

### Added

- `session-continuity` teaches durable measurements, decisions, open questions,
  next actions, and a post-compaction verification ritual.
- A managed-skill manifest and startup reconciliation keep shipped skills in
  sync and remove renamed or removed shipped directories.
- The release workflow now requires the matching changelog entry and publishes
  its human-written notes with platform downloads.
- CLI output, Settings, and MCP client metadata now use the application version
  rather than stale hard-coded values.

### Upgrade notes

Shipped copies under `~/.supergravity/builtin/skills/` are now replaced by the
repository versions on startup. Put personal skills in `~/.supergravity/skills/`,
`~/.agents/skills/`, or a plugin directory; these independent roots are not
pruned. Unknown directories in the built-in root are preserved.

## [0.1.12] - 2026-12-10

### Context and conversation history

### More accurate context handling
- Use the selected model's reported context window, including metadata from local compatible providers.
- When a provider cannot report its window, use a 256K-token fallback instead of silently assuming 32K.
- Migrate inherited 32K defaults and show current usage against the effective app limit, configured window, and provider window when known.
- Make Max Tokens an independent output limit and honor the configured value even when context and temperature are inherited.

### Conversation history survives compaction
- Keep pre-compaction messages in a separate archive for the conversation view and transcript.
- Continue sending only the compacted summary and retained messages to the model.
- Restore archived history from existing transcripts when loading conversations, so older sessions remain scrollable.

### Clearer configuration guidance
- Correct the Conversations skill: this desktop build does not expose a ConversationService HTTP listener.
- Document that provider-side `total_slots` can queue concurrent conversations and is controlled by the provider.
