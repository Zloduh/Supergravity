# Completed backlog work

This is the engineering queue for verified fixes and features that are waiting
for a release. The versioned `CHANGELOG.md` and published GitHub Release are the
permanent records after publication.

## Pending release

### Embedded native browser for the Aux Pane Browser tab (v0.1.29)
- **What:** Replaced the non-working `<iframe>` `BrowserView` with a native
  child webview backend (`src/browser/`: `BrowserBackend` trait,
  `WryBrowserBackend` via Tauri multiwebview, `bridge.js` console/DOM capture,
  `BrowserManager` per-conversation sessions) plus 12 `mcp__browser__*`
  in-process MCP tools, an `open_browser` agent tool, `/browser` subagent
  routing through the parent conversation session, and per-conversation
  frontend state (`src/stores/browserStore.ts`, `BrowserViewport.tsx`).
- **Why:** The iframe was blocked by app CSP and remote X-Frame-Options and
  had zero agent/MCP wiring.
- **Evidence:** `cargo build` clean; `cargo test --lib agent` 82 passed;
  `cargo test --test skills_seeding_tests` 3 passed (internal-tools manifest
  updated in the same change); `cargo test --test m2_subsystems_tests` 5
  passed; `npm run build` clean; frontend tests 108 passed, 0 failed
  (`NODE_OPTIONS='--webstorage --localstorage-file=…'`). macOS aarch64 only so
  far; Windows/Linux backends pending host verification (tracked in BACKLOG).

### Rename conversations + quote conversations into current chat (v0.1.29)
- **What:** Sidebar inline rename (`Pencil`, Enter/blur saves, Escape cancels,
  blank reverts) wired through `rename_conversation` with persist + emit;
  **Quote in current chat** sidebar action and fixed `@` picker attach other
  conversations as removable reference chips; agent receives a text-only
  `<referenced_conversation>` digest (summary + last 6 turns, ≤3000 chars,
  images/tool outputs stripped) and can page older turns via the new
  `read_conversation_history` tool.
- **Why:** Users quoted into new chats by accident and wanted to pull context
  into the open conversation; the `@` picker only searched five conversations
  and bound by title.
- **Evidence:** `cargo test --lib agent` 81 passed at quote-feature time
  (82 after browser tool); `rename_conversation`, digest builder, and
  `read_conversation_history` covered by Rust tests; frontend tests cover
  attach/remove/dedup/self-reference, disabled quote states, and SSR quote
  buttons (107 passed pre-browser, 108 after). Live-verified by user: rename
  persisted and appeared in `@` picker; quote digest fetched end-to-end via
  `read_conversation_history` against the real conversation id.

### Stray blank console windows on Windows (v0.1.29)
- **What:** Windows interactive terminals and shell commands no longer pop a
  blank external PowerShell/cmd console window; `CREATE_NO_WINDOW` is applied
  to spawned processes.
- **Why:** Every agent-spawned terminal on Windows opened a second, blank
  console window alongside the app.
- **Evidence:** Unit tests on macOS with synthetic PATH; partial Windows 11
  verification earlier (guidance/self-recovery confirmed). Real `pwsh` +
  banner-readiness verification on a `pwsh`-installed Windows host remains
  tracked in BACKLOG.
