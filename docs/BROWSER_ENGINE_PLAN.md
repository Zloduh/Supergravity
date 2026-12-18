# Embedded Browser Engine — Feasibility Assessment & Implementation Plan

- **Status:** Proposed (Assessment & Architecture Plan — No Code Changes Yet)
- **Date:** 2026-12-18
- **Target Baseline:** Supergravity `v0.1.28` (`tauri 2.12.7`, `wry 0.57.3`, `tao 0.37.3`, Apache-2.0)
- **Primary Target:** macOS `aarch64` (`aarch64-apple-darwin`), maintaining release parity across Linux `amd64`, Arch/CachyOS `x86_64`, and Windows `x64`

---

## 1. Problem Statement: Why the Current `BrowserView` Fails

`BrowserView` in `src/components/ArtifactPane.tsx` (lines 125–192) renders a sandboxed HTML `<iframe>` inside Supergravity's main Tauri webview:

```tsx
<iframe
  title="Browser"
  src={loadedUrl}
  sandbox="allow-scripts allow-same-origin allow-popups allow-forms"
  className="w-full h-full border-0"
/>
```

This implementation is non-functional for real browsing and completely disconnected from Supergravity's agent plumbing for four distinct reasons:

1. **Blocked by Supergravity's own Tauri CSP (`tauri.conf.json:33`):** The app CSP defines `default-src 'self' data: blob:` with no `frame-src` directive. Because `frame-src` falls back to `default-src`, the host webview blocks external `http://` and `https://` frames before a network request even completes.
2. **Blocked by remote `X-Frame-Options` and `CSP: frame-ancestors`:** Even if `frame-src *` were opened in `tauri.conf.json`, the vast majority of production websites (GitHub, Google, documentation portals, OAuth/SSO providers, cloud consoles) serve `X-Frame-Options: DENY` / `SAMEORIGIN` or `Content-Security-Policy: frame-ancestors 'none'`, which the webview strictly enforces on `<iframe>` subframes.
3. **Cross-Origin Same-Origin Policy (SOP) blindness:** A parent React component cannot read a cross-origin `<iframe>`'s current navigated URL, page title, history stack (`back`/`forward`), DOM/accessibility tree, `console.error` stream, or pixel screenshot.
4. **Zero internal plumbing integration:** `browserUrl` is a single global string in `src/stores/appStore.ts` (`localStorage['supergravity.browserUrl']`). It is not scoped per conversation, has no Rust state manager, exposes no agent tool (unlike `open_terminal`), is invisible to `search_mcp_tools`, and cannot be driven by `/browser` (`invoke_subagent(TypeName="browser")`), which currently fails whenever external Google Chrome is not running with remote debugging enabled (`DevToolsActivePort`).

---

## 2. Rigorous Feasibility Assessment of Servo (`servo/servo`)

We evaluated **Servo** ([github.com/servo/servo](https://github.com/servo/servo), [servo.org](https://servo.org), [crates.io/crates/servo](https://crates.io/crates/servo)) against Supergravity's stack (`tauri 2.12.7` / `wry 0.57.3`, Apache-2.0 license, signed multi-OS release pipeline in `.github/workflows/release.yml`).

### 2.1 Verified State of Servo Embedding Today

1. **Integration Surfaces (`servo` crate vs. `libservoshell` vs. C-API FFI):**
   - **`servo` crate (`components/servo`, historically referred to as `libservo`):** Starting with `v0.1.0` in April 2026 and reaching `v0.9.0` on a monthly release cadence (MSRV Rust `1.88.0`), Servo publishes its official Rust embedding library directly to `crates.io` (`cargo add servo`). The modern Rust embedding surface centers on:
     - `ServoBuilder` / `Servo` and `ServoDelegate` (engine lifecycle and `Servo::spin_event_loop()`).
     - `WebViewBuilder` / `WebView` and `WebViewDelegate` (per-tab navigation, input events, load callbacks, painting).
     - `EventLoopWaker` (trait implemented by the host to wake its native event loop when Servo's background Constellation/Script/Layout threads have work).
     - `RenderingContext` (`WindowRenderingContext` backed by `surfman` + `raw-window-handle`, `OffscreenRenderingContext` for texture/framebuffer rendering, and `SoftwareRenderingContext` for CPU fallback).
   - **`libservoshell` (`ports/servoshell`):** Servo's reference standalone browser shell built with `winit` and `egui`. It assumes ownership of its own `winit` top-level window and `egui` chrome; it is **not** an embeddable child widget that drops into an existing Tauri (`tao` + `wry`) window.
   - **`servo-app-reader` / C-API FFI:** There is no official `servo-app-reader` embedding library in `servo/servo`. Historical C-API layers (`ports/libsimpleservo` / `servo-capi`) were superseded by the native Rust `servo` crate, which is the sole first-class embedding interface recommended upstream.
   - **Prior Tauri + Servo ecosystem attempts (`tauri-runtime-verso`):** The community **Verso** project (`versotile-org/verso`) and its `tauri-runtime-verso` experiment attempted to build a Tauri v2 runtime around Servo. **`versotile-org/verso` has been archived by its maintainers**, citing inability to keep up with rapid upstream Servo architectural changes. Direct `tauri-runtime-servo` experiments remain alpha and aim to replace `tauri-runtime-wry` for the *entire* app rather than embedding a browser pane alongside `wry`.

2. **macOS `aarch64` (`aarch64-apple-darwin`) Support:**
   - Apple Silicon macOS is an official, actively tested desktop target for Servo (shipping nightly/release `.dmg` builds and hardware-accelerated `surfman` rendering on macOS).
   - Servo compiles on stable Rust (`>= 1.88.0`) for `crates.io` consumers (Servo's internal `crown` DOM-rooting lint plugin is only required when modifying Servo's own `script` internals via `./mach`).

3. **License Compatibility (MPL-2.0 vs. Supergravity's Apache-2.0):**
   - Servo is licensed under **MPL-2.0** (weak, file-level copyleft).
   - Under MPL-2.0 §3.3, linking an unmodified MPL-2.0 crate (`servo`) into a **Larger Work** distributed under **Apache-2.0** (`Cargo.toml:7`) is **legally compatible** without relicensing Supergravity's Apache-2.0 codebase. Only direct modifications to Servo's own MPL-2.0 source files would need to remain MPL-2.0.

### 2.2 Five Concrete Blockers Against Adopting Servo Now

Despite Servo's impressive 2026 progress and clean MPL-2.0 licensing, embedding Servo inside Supergravity today has five severe engineering drawbacks:

1. **Windowing & GPU Compositor Conflict inside Tauri (`tao` + `wry` `WKWebView`):**
   - Supergravity's main window is an AppKit `NSWindow` managed by `tao`, whose content view is a `wry` `WKWebView` composited by macOS CoreAnimation/Metal.
   - Servo's `WindowRenderingContext` expects `surfman` to bind a hardware OpenGL/Metal surface directly to a `raw-window-handle`. Sharing a single `NSWindow` between `WKWebView` and a raw `surfman` surface leads to layer-ordering conflicts, HiDPI resize race conditions, and split event loops (`tao` vs. `Servo::spin_event_loop()`).
   - Avoiding `NSView` conflicts via `OffscreenRenderingContext` requires copying rendered frames (or bridging platform `IOSurface`s) into the React canvas and manually serializing *every* mouse move, wheel/trackpad gesture, keystroke, IME composition, focus change, and clipboard operation across IPC.
2. **Binary Size & Updater Payload Bloat (+70 to +150+ MiB):**
   - Servo bundles **SpiderMonkey** (`mozjs-sys`, Mozilla's C++ JS engine), **WebRender**, **Stylo**, **HarfBuzz**, and optionally **GStreamer** media libraries.
   - Even stripped production Servo builds add **~70–90 MiB** (and **150+ MiB** with GStreamer dylibs), inflating Supergravity's ~15–25 MiB Tauri bundle by 4–6× and slowing every signed `.app.tar.gz` self-update download (`tauri.conf.json:78-88`).
3. **Cross-Platform CI & Packaging Tax Across All 4 Release Targets:**
   - `.github/workflows/release.yml` builds and packages **macOS `aarch64`**, **Linux `amd64`** (`.deb`, `.AppImage`, `.rpm`), **Arch/CachyOS `x86_64`**, and **Windows `x64`** (`.msi`, `.exe`).
   - Compiling `mozjs-sys` (C++) + linking `gstreamer` across Ubuntu, Arch containers, Windows MSVC, and the self-hosted macOS ARM64 runner adds 20–40 minute cold build times, new system runtime dependencies in `.deb`/`.rpm`/Arch specs, and macOS code-signing complexity for bundled dylibs.
4. **Web Compatibility Gaps on Real Developer Targets:**
   - Although Servo now passes 1.8M+ WPT subtests and renders many modern layouts, it still trails WebKit/Blink on complex SPAs, Vite/Next.js HMR dev overlays, WebSockets/IndexedDB edge cases, Service Workers, WebAuthn/OAuth SSO flows, and media codecs—precisely the pages developers load in an IDE browser (`localhost:3000`, GitHub PRs, cloud dashboards, API docs).
5. **No Chrome DevTools Protocol (CDP) & Rapid `0.x` API Churn:**
   - Servo supports **W3C WebDriver Classic**, **not CDP**—so it cannot drop into `chrome-devtools-mcp` without writing a custom bridge anyway. Meanwhile, `servo` `0.1` → `0.9` introduces frequent breaking `Embedder`/`WebViewDelegate` changes.

---

## 3. Alternatives Comparison

| Criterion | **Option A: Tauri v2 Child `Webview` (`wry` `WKWebView` / `WebKit2GTK` / `WebView2`)** | **Option B: Secondary Tauri `WebviewWindow`** | **Option C: Community Plugins / CEF (`tauri-cef`)** | **Option D: Servo (`servo` v0.9 crate)** | **Option E: External Headless/Debug Chrome (`chrome-devtools-mcp`)** |
| --- | --- | --- | --- | --- | --- |
| **UX Integration** | **Native in-pane** (renders directly over Aux Pane Browser viewport) | Separate floating OS window (breaks single-window IDE flow) | Varies (`tauri-plugin-strongr-browser` **does not exist**; CEF is experimental) | Native only via custom subview or offscreen framebuffer streaming | External Chrome window or headless only (not embedded in Aux Pane) |
| **Bypasses `X-Frame-Options` & `frame-ancestors`?** | **Yes** — top-level browsing context (`window.top === window.self`) | **Yes** — top-level OS window | **Yes** (if CEF) | **Yes** — independent browser engine | **Yes** — external Chrome |
| **Binary Size Delta** | **0 MB** (uses OS webview & `wry 0.57.3` already in `Cargo.lock`) | **0 MB** (already in `src/commands/mod.rs:725`) | **+120–250 MB** (CEF Chromium bundle) | **+70–150+ MB** (SpiderMonkey `mozjs` + WebRender + media) | **0 MB** in app, but requires user-installed Chrome + Node/`npx` |
| **macOS `aarch64` Maturity** | **Production** (native Apple Silicon `WKWebView`, 120Hz ProMotion, native trackpad/IME) | **Production** (`WKWebView`) | Low (fragile macOS bundle/signing for CEF in Tauri v2) | **Beta / Tech-Preview** (`aarch64-apple-darwin` supported, `0.9.x` API) | **Production** (when Chrome is installed & debug port enabled) |
| **Cross-Platform CI Impact** | **Minimal** (zero new system packages on macOS, Linux, Arch, Windows) | **None** | **Very High** (CEF binaries per OS) | **Very High** (`mozjs` C++ build, Python/CMake/LLVM/GStreamer across 4 targets) | **None** (runtime dependency pushed onto end user) |
| **Web Compatibility** | **High** (Safari/WebKit on macOS & Linux; Chromium/Edge on Windows) | **High** | **Very High** (Blink) | **Medium** (gaps in OAuth, complex SPAs, Service Workers, dev overlays) | **Very High** (Blink) |
| **Agent DOM / Console / Screenshot Control** | **Full** via injected `initialization_script` bridge + native `with_webview` snapshot (`takeSnapshot` / `webkit2gtk::snapshot` / `CapturePreview`) | Same as Option A, but detached from Aux Pane | Full CDP (if CEF) | WebDriver Classic + `OffscreenRenderingContext` pixels (no CDP) | Full CDP (`chrome-devtools-mcp`), **fails if `DevToolsActivePort` missing** |
| **License** | MIT / Apache-2.0 (`tauri` / `wry`) | MIT / Apache-2.0 | BSD / MIT (CEF) | **MPL-2.0** (compatible with Apache-2.0 as crate dependency) | Apache-2.0 (`chrome-devtools-mcp`) + proprietary Chrome |
| **Maintenance Risk** | **Low–Medium** (uses Tauri v2 `"unstable"` multiwebview flag; mitigated by pinning & trait isolation) | **Very Low** (stable Tauri v2 API) | **Very High** | **High** (`0.x` monthly churn; `tauri-runtime-verso` already archived) | **Low** (already supported as optional plugin) |
| **Embedding Effort** | **2–3 weeks** (full UI + agent tools + in-process MCP + tests) | **~1 week** (poor UX) | **6–8+ weeks** | **6–10+ weeks** | Already present as external plugin, solves different problem |

> **Note on Community Plugins:** Research confirmed that `tauri-plugin-strongr-browser` does not exist on `crates.io` or GitHub. In Tauri v2, multi-webview browser embedding was built directly into `tauri` core (`Window::add_child` + `tauri::webview::WebviewBuilder`) rather than split into an official plugin.

---

## 4. Recommendation & Rationale

### Recommendation: **Option A (Tauri v2 Native Child `Webview` via `wry`) behind a `BrowserBackend` Rust trait, paired with Option B ("Pop out" companion window) and Option E (optional external `chrome-devtools` escalation)**

**Do NOT adopt Servo (`servo` crate) as the shipping browser engine today.**

#### Rationale
1. **Works out of the box with 0 MB bloat and zero CI churn:** Supergravity already ships `tauri 2.12.7`, `wry 0.57.3`, and `webkit2gtk 2.0` + `cairo-rs` on Linux (`Cargo.toml:113-115`). Option A delivers a real top-level browser engine (`WKWebView` on macOS `aarch64`, `WebKit2GTK` on Linux, `WebView2` on Windows) inside the Aux Pane Browser tab with zero `X-Frame-Options` or CSP framing failures and zero additional binary size.
2. **Eliminates the `DevToolsActivePort` failure mode for `/browser`:** Today, `/browser` (`invoke_subagent(TypeName="browser")`) relies on external `chrome-devtools-mcp`, which immediately fails if the user has not manually enabled remote debugging in Google Chrome. With an embedded browser wired into Supergravity's internal MCP layer, `/browser` works reliably on every fresh install with zero external setup—while users who *do* configure `chrome-devtools-mcp` keep it for Chrome-specific tasks (extensions, V8 heap profiles).
3. **Clean future path for Servo:** By placing all platform webview operations behind an internal Rust `BrowserBackend` trait (`src/browser/backend.rs`), Supergravity avoids coupling agent tools, MCP schemas, or React stores to `wry`. If Servo reaches a `1.0` LTS with lower binary weight and mature offscreen `IOSurface` compositing, an experimental `--features servo-browser` backend can implement `BrowserBackend` without touching agent, MCP, or UI layers.

---

## 5. End-to-End Architecture & Internal Plumbing Wiring

The embedded browser must **not** be a standalone UI island. Every layer mirrors Supergravity's battle-tested `TerminalManager` / `open_terminal` / `terminalStore` architecture and integrates directly with `AgentEngine` and `MCPClientManager`.

```mermaid
flowchart TB
  subgraph Frontend["React Frontend (main Webview)"]
    Chat["MainContent.tsx (/browser slash cmd)"]
    Aux["ArtifactPane.tsx -> BrowserViewport.tsx"]
    BStore["browserStore.ts (per-conversation sessions)"]
    CStore["conversationStore.ts (onAgentOpenBrowser)"]
    AStore["appStore.ts (Aux Pane open/tab + modal state)"]
  end

  subgraph RustCore["Supergravity Rust Core (src/)"]
    Cmds["commands/browser.rs (Tauri IPC)"]
    BMgr["browser/mod.rs (BrowserManager)"]
    Backend["browser/wry_backend.rs (Child tauri::Webview)"]
    Agent["agent/mod.rs (open_browser + browser subagent)"]
    MCP["mcp/mod.rs (ActiveTransport::InProcess 'browser')"]
  end

  subgraph NativeWindow["Main OS Window (tao NSWindow / GTK / Win32)"]
    ChildWV["Child Webview ('browser-<id>')\nTop-level WKWebView / WebKit2GTK / WebView2"]
  end

  Chat -->|"/browser <task>"| Agent
  Agent -->|"open_browser tool"| BMgr
  Agent -->|"search_mcp_tools / mcp__browser__*"| MCP
  MCP -->|"InProcess dispatch (with parent conv resolution)"| BMgr
  BMgr -->|"agent-open-browser / browser:state-changed"| CStore
  CStore --> BStore
  CStore --> AStore
  Aux -->|"ResizeObserver bounds & toolbar actions"| Cmds
  Cmds --> BMgr
  BMgr --> Backend
  Backend -->|"Window::add_child / set_bounds / hide / show / eval / snapshot"| ChildWV
  ChildWV -->|"on_navigation / on_page_load / nonce-authenticated bridge"| BMgr
```

### 5.1 Tauri / Rust Windowing & Security Architecture (`src/browser/`, `src/main.rs`)

1. **Multiwebview Main Window Setup (`Cargo.toml`, `tauri.conf.json`, `src/main.rs`):**
   - Enable `unstable` on `tauri` in `Cargo.toml` (`tauri = { version = "=2.12.7", features = ["unstable", ...] }` — pinned to minor/patch during upgrades so unstable API shifts are caught intentionally).
   - Because Tauri v2's `Window::add_child` attaches child webviews to a bare `tauri::window::Window` rather than a single-webview `WebviewWindow`, construct the `"main"` `tauri::window::Window` + primary UI `WebviewBuilder::new("main", WebviewUrl::App("index.html".into())).auto_resize()` in `src/main.rs` `.setup(...)` (setting `"create": false` or removing the auto-created entry in `tauri.conf.json` while preserving `1280×800`, `minWidth: 800`, `minHeight: 600`, `titleBarStyle: Visible`, `hiddenTitle: true`, drag-and-drop forwarding at `src/main.rs:465`, and Linux `--screenshot` capture at `src/main.rs:393`).
2. **`BrowserManager` in `AppState` (`src/lib.rs`, `src/browser/mod.rs`):**
   - Add `pub mod browser;` and `pub browser_manager: Arc<browser::BrowserManager>` to `AppState` (`src/lib.rs:15`).
   - Clean up active child webviews on `tauri::RunEvent::Exit` alongside `terminal_manager.kill_all_terminals()` (`src/main.rs:520`).
   - **`BrowserSession` state** (mirroring `Terminal` in `src/terminal/mod.rs`):
     - `id: String` (e.g. `browser-<uuid>`)
     - `conversation_id: Option<String>` (strict per-conversation ownership matching `terminal_owner`)
     - `url: String`, `title: String`, `is_loading: bool`
     - `history: Vec<String>`, `history_index: usize` (`can_go_back`, `can_go_forward`)
     - `visible: bool`, `bounds: LogicalBounds { x, y, width, height }`
     - `console_entries: VecDeque<BrowserConsoleEntry>` (ring-buffered, e.g., 200 entries max, capturing `log`/`warn`/`error`, `window.onerror`, and `unhandledrejection`)
     - `snapshot_generation: u64` (tracks element `uid` assignments from the latest DOM/accessibility snapshot)
3. **Strict Privilege Isolation for Untrusted Web Content (`capabilities/`):**
   - External websites loaded in `browser-*` child webviews are **untrusted** and must **never** receive `capabilities/default.json` permissions (`fs`, `shell`, `dialog`, `process`, or general Tauri commands).
   - Keep `capabilities/default.json` scoped exclusively to `"webviews": ["main"]`.
   - Use **native platform webview handles via `webview.with_webview(...)`** for privileged script evaluation and pixel capture so external pages need zero Tauri IPC access:
     - **macOS (`aarch64`):** `WKWebView` `evaluateJavaScript:completionHandler:` (returns serialized JSON directly to a Rust `oneshot` channel) and `takeSnapshotWithConfiguration:completionHandler:` (captures visible viewport to PNG bytes in memory).
     - **Linux:** `webkit2gtk::WebViewExt::evaluate_javascript` and `WebViewExt::snapshot` (reusing the `webkit2gtk` + `cairo-rs` PNG path already proven in `src/main.rs:421-452`).
     - **Windows:** `ICoreWebView2::ExecuteScript` and `CapturePreview`.
   - For passive push telemetry (console errors, SPA `pushState`/`replaceState` URL changes, title updates), either poll lightweight state on `on_page_load` / post-action hooks or expose a dedicated `capabilities/browser-child.json` (`"webviews": ["browser-*"]`) permitting **only** one write-only command `browser_report_telemetry` authenticated by a per-session random 256-bit nonce injected in `WebviewBuilder::initialization_script`.
   - **URL Scheme Policy (`on_navigation`):** Allow `http://`, `https://`, and `about:blank`. Block `file://`, `tauri://`, `javascript:`, and custom OS deep-link schemes (surfacing an "Open in external app?" prompt instead).

### 5.2 React Frontend, Store & Z-Order Parity (`src/stores/browserStore.ts`, `src/components/BrowserViewport.tsx`)

1. **Per-Conversation State (`src/stores/browserStore.ts`):**
   - Replaces the single global `browserUrl` field in `src/stores/appStore.ts` (`lines 102, 250, 289`) with per-conversation session state (migrating any saved `localStorage['supergravity.browserUrl']` as the initial default URL placeholder):
     - `sessions: BrowserSession[]`
     - `sessionOwners: Map<string, string>` (`sessionId -> conversationId`, matching `terminalStore.terminalOwners`)
     - `activeSessionByConversation: Record<string, string>` (aligning directly with the per-conversation Aux Pane persistence direction in `docs/BACKLOG.md:62-67`)
     - `consoleLogs: Map<string, BrowserConsoleEntry[]>`
     - `agentActivityHud: Map<string, BrowserAgentActivity>` (ephemeral HUD badge showing `"Agent navigating..."` / `"Agent clicked #submit"`, matching `terminalStore.agentInputHud` at `src/stores/terminalStore.ts:33`)
2. **Event Wiring (`src/ipc/browser.ts` & `src/stores/conversationStore.ts`):**
   - Add `onAgentOpenBrowser` in `src/stores/conversationStore.ts` right beside `onAgentOpenTerminal` (`lines 488-499`):
     ```ts
     const un10 = await agentIpc.onAgentOpenBrowser((ev) => {
       if (ev.session) {
         useBrowserStore.getState().registerSession(ev.session, ev.conversation_id, true);
       }
       const app = useAppStore.getState();
       app.setArtifactPaneTab('browser');
       app.setArtifactPaneOpen(true);
     });
     ```
   - Switching conversations hides the previous conversation's child `Webview` (`webview.hide()`) and shows the newly active conversation's active browser `Webview` (if its Aux Pane Browser tab is open), keeping background sessions alive without destroying page state—just like `TerminalViewport` keeps background PTYs alive.
3. **`BrowserViewport.tsx` UI & Native Z-Order Mitigation (`src/components/ArtifactPane.tsx`):**
   - **Toolbar:**
     - `Back`, `Forward`, `Reload` / `Stop` buttons (disabled based on `can_go_back`, `can_go_forward`, `is_loading`).
     - Protocol/TLS indicator (`Lock` for `https://`, `Server` for `localhost`, `AlertTriangle` for insecure `http://`) + Address Bar (auto-prepends `https://`, or `http://` for `localhost` / `127.0.0.1` / `*.local`, with Enter-to-navigate).
     - Tab strip supporting multiple pages per conversation (`+ New`, close tab `×`), matching the Terminal tab strip in `ArtifactPane.tsx:900-951`.
     - Collapsible **Console drawer pill** (`Console (2 errors)`) showing captured JS errors/logs with a one-click **"Insert into Chat"** button (matching `InsertTerminalSelectionButton` at `ArtifactPane.tsx:949`).
     - **"Open in External Browser"** fallback button (`ExternalLink` icon calling `@tauri-apps/plugin-shell` `open(session.url)` for sites requiring user password managers or WebAuthn hardware keys) + **"Pop Out Window"** button (Option B secondary `WebviewWindow` when a user wants a full-screen preview).
   - **Bounds & Modal Occlusion Guard:**
     - Because a native child `WKWebView` / `WebKitWebView` / `WebView2` sits above the parent HTML canvas in OS z-order, React overlays (`SettingsModal`, `CommandPalette`, `ProjectModal`) would appear *behind* the browser pane if left visible.
     - `BrowserViewport` computes `shouldShowNativeView = artifactPaneOpen && tab === 'browser' && !settingsOpen && !commandPaletteOpen && !projectModalOpen`.
     - When `shouldShowNativeView` transitions to `false` (e.g., user presses `Cmd+Shift+P`), it immediately invokes `browser_set_visible(sessionId, false)` (optionally displaying a cached snapshot `<img>` in the placeholder `<div>` while a modal is open so the background pane still looks populated!).
     - A `ResizeObserver` on the placeholder `<div>` (throttled via `requestAnimationFrame`) streams `getBoundingClientRect()` (`x, y, width, height`) to `browser_set_bounds`, keeping resize drag (`startResize` at `ArtifactPane.tsx:280`) smooth at 60–120fps.
   - **Headless / Unit-Test Fallback:** When `!isTauri()` (Node frontend test runner `npm run test` or Vite browser preview), renders a deterministic `HeadlessBrowserFallback` surface (matching `HeadlessTerminalFallback` at `ArtifactPane.tsx:76`).

### 5.3 Internal MCP Surface (`src/mcp/mod.rs` — `ActiveTransport::InProcess`)

Exposing browser automation as a **built-in in-process MCP server** (`server_id: "browser"`) inside `MCPClientManager` gives us maximum reuse of Supergravity's dynamic tool-discovery architecture:

1. **How `ActiveTransport::InProcess` fits `src/mcp/mod.rs`:**
   - Extend `ActiveTransport` (`src/mcp/mod.rs:96`) with `InProcess(Arc<dyn InProcessMcpServer>)`.
   - Register the `"browser"` server automatically in `MCPClientManager::new_internal` (enabled & connected by default with zero external subprocesses, visible in **Settings → MCP** so users can inspect its tools or toggle it).
   - Extend `MCPClientManager::call_tool` (or `call_tool_with_context`) to pass `caller_conversation_id: Option<&str>` so `BrowserManager` resolves subagent child conversations back to their root user conversation via `AgentEngine::root_conversation_id` (`conversation_parents` in `src/agent/mod.rs:791`).
2. **Automatic Discovery via `search_mcp_tools` & Zero Idle Token Overhead:**
   - `AgentEngine` caps active MCP schemas per turn (`MCP_FULL_LIST_THRESHOLD = 12`, `MAX_ACTIVE_MCP_TOOLS = 15` in `src/agent/mod.rs:65-70`).
   - Unrelated coding turns attach **zero** `mcp__browser__*` schemas (verified by existing BM25 threshold `PASSIVE_MCP_MIN_SCORE = 1.2` tested at `src/agent/mod.rs:10209`).
   - Calling `search_mcp_tools(Query="browser screenshot dom console", Server="browser")`—or mentioning browser/UI preview keywords—activates the matching `mcp__browser__*` tools into the conversation's LRU hot slots.

#### Built-in `browser` MCP Tool Catalog (`mcp__browser__<tool>`)

Tool names and workflow intentionally align with `resources/builtin-skills/chrome-devtools/SKILL.md` (`navigate → wait → snapshot → interact by uid`) so models and skills transfer seamlessly:

| MCP Tool (`mcp__browser__*`) | Parameters (`*` = required) | Read-Only? | Purpose |
| --- | --- | --- | --- |
| `list_pages` | — | Yes | List open embedded browser tabs (`pageId`, `url`, `title`, `active`) for the current conversation. |
| `navigate_page` | `url*`, `pageId`, `newTab`, `waitUntil` | No | Open or navigate a tab in the Aux Pane Browser (`http://`/`https://`), auto-opening the Aux Pane Browser tab. |
| `history_navigate` | `direction*` (`"back"` \| `"forward"` \| `"reload"`), `pageId` | No | Drive browser history or reload the page. |
| `wait_for` | `selector`, `text`, `timeoutMs`, `pageId` | Yes | Wait until a selector/text appears or network/load settles. |
| `take_snapshot` | `pageId`, `maxChars`, `selector` | Yes | Return a compact, token-efficient accessibility + interactive DOM tree where clickable/editable elements carry stable numeric `uid` attributes (e.g. `[uid=14] button "Sign in"`). |
| `click` | `uid*`, `pageId`, `waitForLoadMs` | No | Click the element matching `uid` from the latest `take_snapshot` (scrolls into view & dispatches pointer/click events). |
| `fill` | `uid*`, `value*`, `submit`, `pageId` | No | Focus and set input/textarea/select value using React/Vue-compatible native value setter + `input`/`change` events. |
| `press_key` | `key*`, `modifiers`, `pageId` | No | Dispatch keyboard key (`Enter`, `Escape`, `Tab`, `ArrowDown`, etc.) to the active element. |
| `evaluate_script` | `expression*`, `pageId` | No | Evaluate JavaScript in page context and return JSON-serialized result (capped with truncation marker). |
| `take_screenshot` | `pageId`, `filePath` | Yes | Capture visible viewport PNG via native `WKWebView::takeSnapshot` / `WebKit2GTK::snapshot` / `WebView2::CapturePreview` (writes to `filePath` or temp artifact path and optionally attaches vision data). |
| `get_console_logs` | `pageId`, `level`, `clear`, `limit` | Yes | Read captured `console.log`/`warn`/`error`, uncaught exceptions, and failed resource loads. |
| `close_page` | `pageId*` | No | Close a conversation's embedded browser tab. |

### 5.4 Agent Commands, `open_browser`, & `/browser` Subagent Wiring (`src/agent/mod.rs`)

1. **Static `open_browser` Entry-Point Tool (Parity with `open_terminal`):**
   - Add **one** lightweight static tool `open_browser` (`Url*`, optional `PageId`, `NewTab`; gated behind `enable_write`) to `build_tool_definitions` in `src/agent/mod.rs`.
   - Just like `open_terminal` (`src/agent/mod.rs:5245-5365`), `open_browser`:
     1. Spawns or reuses a conversation-owned `BrowserSession` via `self.browser_manager`.
     2. Emits `"agent-open-browser"` so the frontend switches the Aux Pane to the `Browser` tab immediately.
     3. Pre-warms the top `mcp__browser__*` tools (`take_snapshot`, `take_screenshot`, `get_console_logs`, `click`, `fill`) via `self.touch_active_mcp_tools(...)` so the agent can inspect or interact on the very next turn without an extra `search_mcp_tools` round-trip.
   - **Mandatory Manifest Sync (`AGENTS.md` rule):** Update `resources/builtin-skills/internal-tools/SKILL.md` in the exact same commit so `cargo test --test skills_seeding_tests internal_tools_manifest_matches_agent_tool_definitions` passes (bumping static tool count `35 → 36`, `enable_write` count `14 → 15`).
2. **`/browser` Slash Command & `browser` Subagent (`src/agent/mod.rs:774`, `src/components/MainContent.tsx:1092`):**
   - Look at the existing `browser` subagent preset in `src/agent/mod.rs:774-782`:
     ```rust
     SubagentDefinition {
         name: "browser".to_string(),
         enable_write_tools: false,
         enable_mcp_tools: true,
         ...
     }
     ```
   - Because `browser` subagent has `enable_mcp_tools: true` and `enable_write_tools: false`, exposing `mcp__browser__*` via `MCPClientManager` gives the `browser` subagent **full control over the embedded Aux Pane browser** while keeping its **file-system and shell write access strictly disabled**!
   - Update the `browser` subagent `system_prompt` (`src/agent/mod.rs:778`) and `/browser` expansion (`src/components/MainContent.tsx:1093`) to establish clear tool-routing hierarchy:
     1. **Fast headless lookup (`search_web`, `fetch_url`):** Use for pure text documentation/API lookups that do not require JS rendering or visual verification.
     2. **Embedded Aux Pane Browser (`mcp__browser__*` / `open_browser`):** Default target for `/browser`, `localhost` dev-server previews, interactive UI testing, SPA rendering, console error inspection, and visual screenshots. Resolves to the **parent conversation's Aux Pane** so the user sees every navigation and action live.
     3. **External `chrome-devtools` MCP (`mcp__chrome-devtools__*`, if connected):** Escalation target *only* when the user explicitly asks for Chrome extension testing (`--categoryExtensions`), V8 heap/memory profiling, or existing Chrome profile cookies.
3. **Permission Preset & Observation Masking Parity:**
   - **Plan / Read-Only Mode:** In `PermissionPreset::ReadOnly`, allow read-only `mcp__browser__*` tools (`list_pages`, `take_snapshot`, `take_screenshot`, `get_console_logs`, `wait_for`) and block or prompt on state-mutating tools (`click`, `fill`, `press_key`, `evaluate_script`).
   - **Context-Window Observation Masking:** Extend `summarize_masked_terminal_observation` (`src/agent/mod.rs:171`) with an equivalent `summarize_masked_browser_observation` for older `mcp__browser__take_snapshot` outputs so multi-step UI automation loops do not bloat conversation token history (and respect the existing backlog note on capping stale historical screenshot image payloads).

---

## 6. Phased Implementation Plan & Milestones

### Phase 1: Multiwebview Foundation, `BrowserManager`, & Aux Pane UI Replacement
- **Scope:**
  - Enable `tauri` `"unstable"` multiwebview feature (`Cargo.toml`); refactor `"main"` window bootstrap in `src/main.rs` to `WindowBuilder` + child `WebviewBuilder("main")` while verifying no regressions in drag-drop, global shortcuts, updater, or Linux `--screenshot`.
  - Implement `src/browser/mod.rs` (`BrowserManager`, `BrowserBackend` trait, `WryBrowserBackend`), `src/commands/browser.rs`, and capability isolation (`capabilities/default.json` restricted to `"main"`).
  - Create `src/types/browser.ts`, `src/ipc/browser.ts`, `src/stores/browserStore.ts` (per-conversation sessions), and `src/components/BrowserViewport.tsx` replacing the `<iframe>` `BrowserView` in `src/components/ArtifactPane.tsx`.
  - Implement address bar, back/forward/reload, multi-tab strip, `ResizeObserver` bounds sync, modal z-order hide/show guard, and "Open in External Browser" fallback.
- **Done When:**
  - Sites that block iframes (`https://github.com`, `https://news.ycombinator.com`, `https://google.com`, and a local `http://localhost` dev server) render and navigate cleanly inside the Aux Pane Browser tab on macOS `aarch64`.
  - Opening Settings, Command Palette (`Cmd+Shift+P`), or switching Aux Pane tabs / conversations cleanly hides/swaps the native child webview with zero visual bleed-through.
  - External pages inside `browser-*` confirm `window.__TAURI__ === undefined` and cannot invoke Supergravity Tauri commands.
  - `cargo test`, `npm run build`, and `npm run test` (via `HeadlessBrowserFallback`) all pass.

### Phase 2: DOM/Console Bridge & Native Screenshot Capture
- **Scope:**
  - Inject `initialization_script` in `WryBrowserBackend` to capture `console.log`/`warn`/`error`, `window.onerror`, `unhandledrejection`, SPA `history.pushState` URL changes, and `uid`-annotated accessibility/DOM snapshots (`take_snapshot`, `click`, `fill`, `press_key`).
  - Implement native platform `with_webview` JS evaluation + PNG viewport capture:
    - macOS: `objc2-web-kit` `WKWebView` `evaluateJavaScript` + `takeSnapshotWithConfiguration`.
    - Linux: `webkit2gtk::WebViewExt` `evaluate_javascript` + `snapshot`.
    - Windows: `webview2-com` `ExecuteScript` + `CapturePreview`.
  - Add collapsible Console log drawer + "Insert into Chat" button to `BrowserViewport.tsx`.
- **Done When:**
  - Rust integration/unit tests verify DOM `take_snapshot` assigns deterministic `uid`s, `click`/`fill` mutate form controls on a local test fixture server, `console.error` events appear in the ring buffer and UI Console drawer, and `take_screenshot` produces a valid non-empty PNG file on macOS `aarch64` (and compiles cleanly on Linux/Windows targets).

### Phase 3: Internal In-Process MCP Server, `open_browser` Tool, & `/browser` Subagent Wiring
- **Scope:**
  - Add `ActiveTransport::InProcess` to `src/mcp/mod.rs` and register the built-in `"browser"` MCP server (`12` tools listed in §5.3) with subagent-to-parent `conversation_id` resolution.
  - Add `open_browser` to `src/agent/mod.rs`, emit `agent-open-browser` → `conversationStore.ts`, update `resources/builtin-skills/internal-tools/SKILL.md`, and add observation masking for stale `take_snapshot` outputs.
  - Update `browser` subagent prompt (`src/agent/mod.rs:774`), `/browser` slash prompt (`src/components/MainContent.tsx:1092`), and add `resources/builtin-skills/embedded-browser/SKILL.md` documenting the `open_browser` + `mcp__browser__*` workflow alongside `chrome-devtools/SKILL.md`.
  - Add `BrowserAgentActivity` HUD indicator in `BrowserViewport.tsx` when an agent/subagent drives the page.
- **Done When:**
  - `cargo test --test skills_seeding_tests internal_tools_manifest_matches_agent_tool_definitions` passes.
  - `search_mcp_tools(Query="screenshot dom console", Server="browser")` discovers and activates `mcp__browser__*` tools, while non-browser coding prompts attach `0` `mcp__browser__*` schemas.
  - Running `/browser open http://localhost:<fixture> and verify the heading and console errors` succeeds end-to-end **with Google Chrome completely closed**, opening the Aux Pane Browser tab live in the active conversation and returning DOM + console findings.

### Phase 4: Cross-Platform Hardening, Pop-Out Companion Window, & Release Verification
- **Scope:**
  - Add "Pop Out to Window" action (Option B secondary `WebviewWindow`) and clean conversation-deletion teardown (`delete_conversation` closes owned `browser-*` webviews).
  - Verify Windows `x64` (`WebView2` async creation thread safety so `add_child` never deadlocks UI thread) and Linux `amd64` / Arch (`WebKit2GTK 4.1` Wayland/X11 positioning).
  - Update `CHANGELOG.md` and run full `docs/RELEASING.md` checklist across CI matrix.
- **Done When:**
  - Deleting a conversation destroys its child webviews and frees memory.
  - All 4 CI matrix targets (`macos-aarch64`, `linux-amd64`, `windows-x64`, `build-arch`) compile and bundle cleanly.

---

## 7. Risks & Mitigations

| Risk | Severity | Likelihood | Mitigation |
| --- | --- | --- | --- |
| **Native child `Webview` occludes React modals/dropdowns** (OS subview z-order sits above HTML DOM) | High | Certain (by OS design) | Hide child webview (`webview.hide()`) immediately whenever `settingsOpen`, `commandPaletteOpen`, `projectModalOpen`, or any top-level modal opens, optionally rendering the last cached PNG snapshot in the `<div>` placeholder until the modal closes. |
| **Tauri v2 `"unstable"` multiwebview API shifts in future `2.x` updates** | Medium | Medium | Pin `tauri = "=2.12.7"` and `wry = "=0.57.3"` in `Cargo.toml`, and isolate all `Window::add_child` / `Webview` calls inside a single ~300-LOC `src/browser/wry_backend.rs` module behind `BrowserBackend`. |
| **Untrusted external webpage attempts Tauri IPC privilege escalation** | Critical | Medium | Scope `capabilities/default.json` strictly to `"webviews": ["main"]`. Use native `with_webview` script evaluation (`WKWebView` / `WebKit2GTK` / `WebView2`) rather than exposing `__TAURI__` to `browser-*` webviews; block `file://`, `tauri://`, and `javascript:` in `on_navigation`. |
| **Windows `WebView2` synchronous creation deadlock** | High | Medium (known `wry` Windows caveat) | Spawn child webviews from `async` Tauri commands / background Tokio tasks rather than inside synchronous main-thread window event callbacks, per Tauri v2 multiwebview guidelines. |
| **Vision token bloat from repeated `take_screenshot` calls** | Medium | High | Default `/browser` and `embedded-browser/SKILL.md` to text-based `take_snapshot` (`uid` tree) for automation, write screenshots to disk (`filePath`) by default, and mask older `take_snapshot` tool results in conversation history. |
| **Sites requiring Passkeys / system password autofill / DRM** | Low | Medium | Keep a prominent 1-click **"Open in External Browser"** toolbar button (`@tauri-apps/plugin-shell` `open()`) for auth/DRM edge cases. |

---

## 8. Effort Estimates

| Phase | Estimated Engineering Effort | Key Touchpoints |
| --- | --- | --- |
| **Phase 1:** Multiwebview bootstrap, `BrowserManager`, per-conversation `browserStore`, `BrowserViewport` UI | **5–6 engineering days** | `Cargo.toml`, `src/main.rs`, `capabilities/default.json`, `src/browser/`, `src/commands/browser.rs`, `src/stores/browserStore.ts`, `src/components/BrowserViewport.tsx`, `src/components/ArtifactPane.tsx` |
| **Phase 2:** JS DOM/Console snapshot bridge + native `WKWebView` / `WebKit2GTK` / `WebView2` screenshot capture | **4–5 engineering days** | `src/browser/bridge.js`, `src/browser/wry_backend.rs` (platform `cfg` blocks), `BrowserViewport.tsx` Console drawer |
| **Phase 3:** `ActiveTransport::InProcess` MCP server, `open_browser` tool, `/browser` subagent & skill wiring | **3–4 engineering days** | `src/mcp/mod.rs`, `src/agent/mod.rs`, `src/stores/conversationStore.ts`, `resources/builtin-skills/internal-tools/SKILL.md`, `resources/builtin-skills/embedded-browser/SKILL.md`, `tests/skills_seeding_tests.rs` |
| **Phase 4:** Cross-platform CI verification (macOS, Linux, Arch, Windows), pop-out window, lifecycle cleanup | **2–3 engineering days** | `.github/workflows/release.yml` validation, `src/commands/window.rs`, frontend & Rust integration tests |
| **Total End-to-End** | **~14–18 engineering days (~3 weeks)** | Compared to **6–10+ weeks** (plus +70–150 MB binary bloat and lower web compatibility) for a custom Servo offscreen/compositor integration |
