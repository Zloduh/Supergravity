# Changelog

Release entries are user-facing and kept in reverse chronological order. The
release workflow publishes the matching version entry and appends download
formats; a tag without a matching entry fails before a GitHub Release is
published.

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
