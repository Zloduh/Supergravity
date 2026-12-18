# Backlog

Agreed work that is not yet implemented. Verified work waiting for release is
tracked in [COMPLETED_BACKLOG.md](COMPLETED_BACKLOG.md).

Entries whose behavior depends on the machine (terminal rendering, OS
services, installed tools) must carry an **Environment:** line recording the
OS, tool versions, and where the observation was made. One machine's
observation is not a universal claim.

## Prioritized bugs

### Verify Windows `pwsh` preference and PSReadLine banner handling on real Windows 10/11
- **What:** Verify `pwsh` preference, initial shell output / PSReadLine banner readiness, and `&&`/`||` guidance on real Windows 10/11.
- **Why:** Unit tests ran on macOS with a synthetic `PATH`; actual `pwsh` spawning, `wait_for_initial_output` readiness, and `&&`/`||` command execution are unverified on real Windows.
- **Environment:** Unit tests verified on macOS (`cargo test --lib terminal` 71/71, `cargo test --lib agent` 77/77). Partial Windows verification on 2026-12-18 (Windows 11 host, Supergravity `v0.1.28`, PowerShell 5.1 only): screenshot evidence confirmed the `&&` / `||` guidance reaches the agent and the agent self-recovers from a 5.1 parse error by switching to `;`. Still unverified: `pwsh` spawning and banner-readiness on a host with `pwsh` installed.
- **Decision:** Keep the `pwsh` default preference and Windows PowerShell 5.1 guidance in place and validate `pwsh` on a real Windows host with `pwsh` installed before release.
- **Done when:** A Windows 10/11 host confirms `pwsh` launches, `&&` commands succeed, and no banner-readiness timeout occurs.
- **Target:** Next release verification.

### Implement ConPTY-based Windows pseudo-terminals for agent-spawned terminals
- **What:** Replace the Windows piped-stdio fallback in `spawn_process` with a real Windows ConPTY pseudo-terminal backend for agent-spawned terminals.
- **Why:** Windows currently lacks a ConPTY implementation (only Unix has `open_unix_pty`) and falls back to piped stdio with `CREATE_NO_WINDOW`. While `CREATE_NO_WINDOW` suppresses the stray blank console window, piped stdio cannot support terminal resize, raw-mode TUI applications, or full TTY semantics.
- **Environment:** Observed on Windows 11 host (Marlin's machine), Supergravity `v0.1.28`; pipes fallback confirmed in `spawn_process` source.
- **Decision:** Ship `CREATE_NO_WINDOW` now to eliminate the stray console window; defer full ConPTY integration as a dedicated Windows TTY task.
- **Done when:** Windows terminals spawn inside ConPTY, resize events propagate to child processes, and interactive TUIs render without a separate console window.
- **Target:** Unscheduled.

### Image-related LLM request errors permanently poison a conversation
- **What:** Image-related LLM request errors (e.g. provider `"Could not process image"`) permanently poison a conversation: the image stays in history and is re-sent on every turn, so every future request fails with no recovery path in the UI.
- **Why:** Users cannot recover or continue the conversation once a single image fails provider validation.
- **Environment:** Reproduced against local Splash/OpenAI-compatible vision server on macOS; also reported from a Windows user.
- **Decision:** Defer; needs a recoverable-failure design (surface clear error + retry-without-images).
- **Done when:** Provider image errors surface a clear error and allow retrying or continuing the conversation without the failing image.
- **Target:** Unscheduled.

### Stale images re-sent to the LLM on every subsequent turn
- **What:** All images from conversation history are re-included and re-sent to the LLM on every subsequent turn.
- **Why:** Explodes token counts on multi-turn sessions and multiplies the blast radius of any single bad image.
- **Decision:** Defer; consider only attaching recent-turn images or capping total image payload.
- **Done when:** Request building limits historical image re-transmission (e.g. recent-turn window or payload cap) without breaking active vision turns.
- **Target:** Unscheduled.

## Prioritized feature requests

(Entry 12 and Co-op Terminal Phases 1–4 shipped in `v0.1.25`; live `btop` binary capture remains to be verified on a host with `btop` installed.)

### Remove Bottom Terminal Drawer
- **What:** Remove `TerminalDrawer.tsx` and its bottom drawer surface, along with `terminalOpen`, `setTerminalOpen`, and `toggleTerminal` in `src/stores/appStore.ts` and the `'drawer'` variant of `TerminalSurface` in `src/stores/terminalStore.ts`.
- **Why:** The bottom drawer is redundant with the Aux Pane Terminal tab and clutters the chat view.
- **Decision:** Consolidate all interactive terminals into the Aux Pane Terminal tab and remove the bottom drawer and its state (`App.tsx`, `Sidebar.tsx` expanded/collapsed buttons, `MainContent.tsx` header button, `CommandPalette.tsx`, `ArtifactPane.tsx` empty-tasks button and surface effect, `TerminalViewport.tsx`, and `tests/frontend/terminalDrawer.test.ts`).
- **Done when:** `TerminalDrawer.tsx` and `terminalOpen` drawer state are removed, all terminal entry points target the Aux Pane Terminal tab, and frontend tests pass without drawer references.
- **Target:** Unscheduled.

### Wire All Terminal Entry Points to Open Aux Pane Terminal Directly
- **What:** Route the top-right header terminal icon (`MainContent.tsx`), sidebar terminal buttons (`Sidebar.tsx` collapsed and expanded), Command Palette `toggle-terminal`, and `Ctrl+`` (`App.tsx`) to a shared action that opens the Aux Pane directly on the `'terminal'` tab (matching `onAgentOpenTerminal` in `conversationStore.ts`).
- **Why:** Currently these entry points toggle the bottom drawer (`toggleTerminal`) instead of opening the Aux Pane Terminal tab like `open_terminal` does.
- **Decision:** Share one store action that sets `activeSurface('artifact')`, `artifactPaneTab('terminal')`, and `artifactPaneOpen(true)` (toggling closed if the Aux Pane is already open on `'terminal'`, and auto-spawning a shell if the active conversation has no visible terminal yet).
- **Done when:** Clicking any terminal button or pressing `Ctrl+`` opens the Aux Pane Terminal tab immediately with a usable shell, and toggles closed when already viewing the Terminal tab.
- **Target:** Unscheduled.

### Persist Aux Pane Terminal State Per Conversation
- **What:** Scope Aux Pane open/close and active tab state (`artifactPaneOpen`, `artifactPaneTab`, and optionally `activeTerminalId`) per conversation in `src/stores/appStore.ts` instead of using global booleans.
- **Why:** Today `artifactPaneOpen` and `artifactPaneTab` are global in `appStore.ts`, so switching chats shares pane visibility/tab state across unrelated conversations and loses a chat's open terminal view when you switch away or close the pane elsewhere.
- **Decision:** Store per-conversation Aux Pane state keyed by `conversationId` (plus a fallback key when no conversation is active) while keeping PTYs and `TerminalViewportManager` xterm instances alive in the background across switches.
- **Done when:** Switching away from a chat with an open Terminal tab and switching back restores its open Terminal tab (and active terminal selection) without collapsing or leaking into other chats.
- **Target:** Unscheduled.

### Isolate Composer Drafts Per Conversation
- **What:** Scope `composerDraft` / `setComposerDraft` in `src/stores/appStore.ts` per conversation (`composerDrafts: Record<string, string>` keyed by `conversationId`, with a fallback key for new/unassigned chats) instead of a single global string.
- **Why:** `MainContent.tsx` aliases `input` / `setInput` to the single global `composerDraft` in `appStore.ts`, so typing a draft in Chat A and switching to Chat B carries the unsent text into Chat B.
- **Decision:** Keep draft state in `appStore.ts` (rather than `MainContent` local state) so `TerminalViewport.tsx` `draft_writeback` continues to work against the active conversation, and clear a conversation's draft when sent or when the conversation is deleted.
- **Done when:** Unsent composer text is isolated per conversation, survives switching back and forth between chats, and `draft_writeback` still writes only to the active conversation's draft.
- **Target:** Unscheduled.

### Embedded browser content overflows over address bar (visual glitch)
- **What:** The native child webview renders on top of / overflows the browser tab's address bar and navigation controls in the Aux Pane. The webview surface is not clipped to its allocated region, so page content bleeds over the UI chrome above it. In some cases the address bar and navigation toolbar are completely hidden behind the webview.
- **Why:** The child webview (WKWebView / WebView2 / WebKitGTK) bounds are not correctly synchronized with the container layout, or the container lacks `overflow: hidden` / proper z-index stacking. The ResizeObserver-driven bounds sync may be firing too late or computing incorrect coordinates. The native webview is positioned at window coordinates that include the toolbar area even though `measureBounds()` measures from the container below it.
- **Environment:** Observed on macOS aarch64, Supergravity `v0.1.29`, Aux Pane Browser tab with example.com and google.com loaded. Screenshot evidence: tab strip renders, but navigation toolbar (back/forward/reload/address/Go/console/pop-out) is completely hidden behind the webview surface.
- **Decision:** Investigate `BrowserViewport.tsx` layout, the ResizeObserver bounds calculation, and the webview container's CSS stacking/clipping. Ensure the webview surface is clipped to its bounds and does not bleed over sibling UI elements (tab strip, address bar, nav buttons). Check if the native webview positioning logic in `wry_backend.rs` is using the correct coordinate space (window vs. container-relative).
- **Done when:** Browser content is clipped to the allocated region below the address bar; the full navigation toolbar (back/forward/reload/address/Go/console/pop-out/external) is visible and interactive; no visual bleed; verified on macOS and Windows.
- **Target:** v0.1.30 or patch release.
- **What:** The native child webview renders on top of / overflows the browser tab's address bar and navigation controls in the Aux Pane. The webview surface is not clipped to its allocated region, so page content bleeds over the UI chrome above it.
- **Why:** The child webview (WKWebView / WebView2 / WebKitGTK) bounds are not correctly synchronized with the container layout, or the container lacks `overflow: hidden` / proper z-index stacking. The ResizeObserver-driven bounds sync may be firing too late or computing incorrect coordinates.
- **Environment:** Observed on macOS aarch64, Supergravity `v0.1.29`, Aux Pane Browser tab with example.com loaded.
- **Decision:** Investigate `BrowserViewport.tsx` layout, the ResizeObserver bounds calculation, and the webview container's CSS stacking/clipping. Ensure the webview surface is clipped to its bounds and does not bleed over sibling UI elements (tab strip, address bar, nav buttons).
- **Done when:** Browser content is clipped to the allocated region below the address bar; no visual bleed; verified on macOS and Windows.
- **Target:** v0.1.30 or patch release.

### Replace the iframe-based Aux Pane Browser with a native embedded browser (WebKit child webview)
- **What:** Replace the non-working `<iframe>` `BrowserView` (`src/components/ArtifactPane.tsx`) with a real embedded browser backend behind a `BrowserBackend` trait, implemented per `docs/BROWSER_ENGINE_PLAN.md`: Tauri v2 native child webview (WKWebView / WebView2 / WebKitGTK) with zero binary overhead, wired fully into internal plumbing — `BrowserManager` (Rust), per-conversation `browserStore.ts`, in-process MCP server exposing `mcp__browser__*` tools (navigate, snapshot, click, fill, screenshot, console logs), `open_browser` agent tool, and `/browser` subagent routing to drive the embedded browser. Servo is explicitly deferred as a future pluggable backend (`--features servo-browser`).
- **Why:** The iframe browser is blocked by the app CSP, remote X-Frame-Options/frame-ancestors, and cross-origin policy, so it cannot render most sites and cannot be controlled by the agent at all. A native child webview bypasses frame restrictions, adds no binary weight (wry/tauri already in Cargo.lock), and gives the agent and MCP tools a real browser surface.
- **Environment:** Assessed on macOS aarch64, Supergravity `v0.1.28`, Tauri 2.12.7 + wry 0.57.3 (Cargo.lock). Servo crate feasibility (v0.9.0, MPL-2.0, aarch64-apple-darwin) verified via web search; full comparison in `docs/BROWSER_ENGINE_PLAN.md`.
- **Decision:** Implement the Tauri v2 child-webview backend now per the phased plan (~14–18 eng days, 4 phases: BrowserManager + store; MCP surface; agent/`/browser` wiring; UI with back/forward/reload/open-external). Keep the backend behind a trait so Servo can be swapped in later. Ship with this release so it can be verified on macOS and Windows.
- **Done when:** The Aux Pane Browser renders real sites (e.g. github.com) natively; `open_browser` agent tool and `mcp__browser__*` MCP tools drive the embedded browser; per-conversation browser state persists across chat switches; verified on macOS aarch64 and Windows.
- **Target:** This release (v0.1.29), then Mac + Windows verification.

### Scheduled Tasks Audit & Wiring to Skills and Chat
- **What:** Audit and close the gaps in scheduled tasks across `src/agent/mod.rs`, `src/config/mod.rs`, `src/components/Sidebar.tsx`, and `resources/builtin-skills/automation/SKILL.md`.
- **Why:** Currently `schedule` in `src/agent/mod.rs` is create-only (no `list`, `update`, `enable`/`disable`, `delete`, or `run_now` actions) and is gated behind narrow trigger keywords (`"schedule"`, `"scheduled"`, `"timer"`); `Sidebar.tsx` only supports add and delete (no "Run now", toggle, or link to last run); `ScheduledTaskConfig` lacks skill/model/last-run fields; and `automation/SKILL.md` still documents legacy `sidecar.json` (`"builtin": "schedule"`) instead of `config.workspace.scheduled_tasks`.
- **Decision:** Align `automation/SKILL.md` with the native scheduler, extend the `schedule` tool with `list`/`update`/`delete`/`run_now` actions and broader trigger keywords, add optional skill/model/last-run metadata to `ScheduledTaskConfig`, and add "Run now", enable/disable, and last-run navigation to the Sidebar UI.
- **Done when:** Agents can list, manage, and trigger scheduled tasks from chat; users can run or toggle tasks from the Sidebar and jump to their last run; and `automation/SKILL.md` matches the native implementation.
- **Target:** Unscheduled.
