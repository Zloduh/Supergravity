# Changelog

Release entries are user-facing and kept in reverse chronological order. The
release workflow publishes the matching version entry and appends download
formats; a tag without a matching entry fails before a GitHub Release is
published.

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
