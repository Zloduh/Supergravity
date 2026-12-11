# Completed backlog work

This is the engineering queue for fixes that have shipped in the code and passed
verification but have not yet appeared in a published release. Keep concise fix
details and validation evidence here. It is not a release note; user-facing
release notes belong in `CHANGELOG.md`.

When a release containing an item is successfully published, remove that item
from this queue. The versioned `CHANGELOG.md` entry and published GitHub Release
then become its permanent release record.

## 2026-12-11

### Terminal lifecycle, ownership, and screen bridge

- Closing a terminal cleans up its PTY process group and child processes.
- AI-created and user-opened terminals share registration and conversation
  ownership; default terminal targeting follows UI focus and reports ambiguity.
- Closing one tab no longer drops bridge requests for other open terminals.
- Screen inspection reads the live xterm buffer even when its renderer is hidden.
- Bridge results distinguish an empty selection from an unavailable bridge.

### Terminal selection and agent interaction

- Selection is captured per terminal and can be inserted into the existing chat
  draft without submitting or replacing unrelated draft text.
- The `terminal_selection` tool reads the requested terminal's current selection.
- Selection write-back supports guarded replace and append behavior, with
  terminal provenance and format-aware code fences.
- `write_terminal` sends supplied raw bytes without appending a newline.
  Documented escape-string decoding remains open in `BACKLOG.md`.

### Chat responsiveness and message presentation

- Historical Markdown is memoized and stream deltas are coalesced into 50 ms
  batches; the user reported good responsiveness in a very large existing chat.
- Messages display a local timestamp and sender label without avatars. The
  display name defaults to `User` and is configurable.
- Day separators display `Today`, `Yesterday`, or a full weekday/date. Explicit
  subagent roles are shown when available; otherwise the label is `Assistant`.

### GitHub Actions runtime

- Release workflow actions were moved to action versions that run on Node 24.

### Release-note accuracy

- Removed the local Finder Automation prerequisite from the 0.1.14 user-facing
  known-issues section and documented it in the local macOS packaging guidance.

## Verification

- Frontend tests: 44 passed.
- Rust tests: 75 passed.
- Frontend production build and macOS application bundle succeeded.
- No release version bump or release publication was performed.
