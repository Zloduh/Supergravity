# Changelog

Release entries are user-facing and kept in reverse chronological order. The
release workflow publishes the matching version entry and appends download
formats; a tag without a matching entry fails before a GitHub Release is
published.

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
