---
name: supergravity
description: >-
  Unified guide to using and understanding Supergravity: its desktop app,
  configuration, architecture, CLI, IDE, SDK, and customization system. Use
  for product questions, troubleshooting, and internal codebase questions.
---

# Supergravity Guide and Internals

This skill provides deep knowledge of Supergravity's architecture, codebase, and internals. It can answer questions about how Supergravity works, help debug issues, explain configuration, and guide users through internal systems.

## Choose the relevant product surface

These references cover more than one Supergravity product. Identify the product
the user means before applying instructions; the application in this repository
is a Tauri v2 desktop app.

- CLI usage: [references/cli.md](references/cli.md)
- IDE usage: [references/ide.md](references/ide.md)
- Desktop app usage: [references/app.md](references/app.md)
- Python SDK: [references/sdk.md](references/sdk.md)
- The agent's own tool set (what the in-app agent can do): [references/tools.md](references/tools.md)
- Customizations include skills, rules, plugins, hooks, MCP, and sidecars. Use
  the dedicated `customizations` skill for detailed setup instructions.
- For the latest public documentation, use the official sitemap and fetch the
  relevant Markdown page rather than treating an old reference as authoritative.

## Public documentation map

The public documentation index is `https://supergravity.dev/llms.txt`. Append
`.md` to documentation page URLs to fetch their Markdown versions. Useful
starting points:

- Getting started: `https://supergravity.dev/docs/getting-started.md`
- Skills, rules, hooks, plugins, and sidecars:
  `https://supergravity.dev/docs/skills.md`,
  `https://supergravity.dev/docs/rules.md`,
  `https://supergravity.dev/docs/hooks.md`,
  `https://supergravity.dev/docs/plugins.md`,
  `https://supergravity.dev/docs/sidecars.md`
- MCP: `https://supergravity.dev/docs/mcp.md`
- Browser automation: `https://supergravity.dev/docs/ide/browser.md`
- Permissions and terminal sandbox:
  `https://supergravity.dev/docs/permissions.md`,
  `https://supergravity.dev/docs/sandbox.md`
- Changelog: `https://supergravity.dev/docs/changelog.md`. Search the saved
  content for the requested product heading and read only its newest entries.

## Core Architecture

### Tauri v2 Desktop App
- **Backend**: Rust (src/) — handles LLM providers, agent loop, MCP, skills, terminal, file system
- **Frontend**: React 18 + TypeScript + Vite (src/components/, src/stores/, src/hooks/) — WebKitGTK on Linux
- **IPC**: Tauri commands in src/commands/, src/ipc/ — bidirectional communication

### Key Systems

#### LLM Provider System (src/llm/mod.rs)
- `LLMProvider` trait with implementations for OpenAI, Anthropic, NVIDIA NIM, Ollama, OpenRouter, custom
- `ChatMessage` with custom Serialize: inlines images as `image_url` blocks when `images` non-empty
- `ChatCompletionRequest.images` has `#[serde(skip_serializing)]` — images ONLY sent via content blocks
- `refresh_provider_models` reads `capabilities.vision` for vision model detection
- Vision fallback in `run_agent_loop`: selects vision-capable model when images present

#### Context sizing and provider concurrency
- With `inherit_model_settings = true`, context sizing uses the selected model's reported window from model metadata or a local provider's `/health` and `/props` endpoints. If unavailable, the safe fallback is 262,144 tokens.
- `max_tokens` independently limits generated output; it is not the input context window and is not clamped to `context_length`.
- The context meter compares current prompt usage with the app's active limit and, when reported, the provider's model window.
- Provider `total_slots` is provider-side concurrency. A provider with one slot may queue simultaneous conversations; Supergravity does not change that limit.

#### Agent Loop (src/agent/mod.rs)
- `run_agent_loop` — main agent execution, threads `m.images` into `ChatMessage` and `request_images`
- `persist_conversation` / `load_saved_conversations` — saves to `~/.supergravity/brain/<conversation-id>/` (metadata.json + transcript.jsonl)
- Tool calling, approval flow, subagent spawning
- `build_system_prompt` injects a `<tool_inventory>` block generated from `build_tool_definitions`, so the agent's system prompt always names its own complete tool set; the drift-guard test `system_prompt_names_every_tool_the_model_receives` fails the build if a tool is not named. See [references/tools.md](references/tools.md) for the full map.

#### Conversation Persistence
- Directory: `~/.supergravity/brain/<conversation-id>/`
- Files: `metadata.json` (conversation metadata), `transcript.jsonl` (message stream)
- `ConversationMessage` includes `images?: string[]` (base64 data URLs)
- Pre-compaction messages are archived separately from the compact model context and remain visible in the conversation.

#### Skills System (src/skills/mod.rs)
- Discovers `SKILL.md` files from:
  - `~/.supergravity/builtin/skills`
  - `~/.supergravity/plugins/*/skills`
  - `~/.supergravity/skills`
  - `~/.claude/skills`
  - `~/.agents/skills`
- Parses YAML frontmatter for `name` and `description`
- Injects `<skills>` block into system prompt
- Also loads rules from `RULES.md`, `SUPER.md`, `AGENTS.md` and hooks from `hooks.json`

#### MCP Client (src/mcp/)
- stdio and SSE transport support
- Server discovery, tool listing, tool calling

#### Terminal & Co-op TUI (src/terminal/)
- PTY-based shared terminal with xterm.js frontend (`Watch` read-only, `Co-pilot` approval-gated, and `Drive` with instant human preemption)
- Live Keystroke HUD (`Agent → ↑`), visual pointer overlay (`highlight_terminal_region`), cross-platform PNG capture (`capture_terminal_image`), `Cmd/Ctrl+Shift+L` "Ask screen" handoff, and zero-token `watch_terminal` (OSC 133 + rendered TUI screen pattern matching)
- Mode-aware semantic `Keys` (auto DECCKM SS3/CSI arrows + interruptible `Wait:<ms>` paced sequences), `ExpectBuffer` guard, and compact `SinceFingerprint` screen diffs
- See the bundled `coop-terminal` skill for the full interactive co-op playbook

#### TUI app registry (src/terminal/app_registry.rs)
- Runtime-loaded registry of known terminal UI applications (vim, k9s, btop by default)
- Stored as `tui_registry.json` next to `config.toml`; falls back to compiled-in defaults when absent
- Agent tools: `identify_terminal_app`, `detect_terminal_mode`, `extract_terminal_regions` (read), `tui_registry_list`, `tui_registry_add`, `tui_registry_remove` (write)
- **Self-teaching:** when `identify_terminal_app` returns unknown and the user names the app, search the web for its TUI detection signals (header text, status bar patterns, key hints), then call `tui_registry_add` to write a draft entry. Ask the user to confirm the patterns before saving — false positives in detection are worse than "unknown".
- **Eyes (visual recognition):** when `identify_terminal_app` returns unknown and the user cannot name the app, reason about the `viewport_text` and `viewport_colors` from `get_terminal_screen` to identify it. Text structure (resource tables, status bars, keybinding hints, header formats) and color signatures (e.g. colored breadcrumbs, highlighted selections) are strong signals. If confident, say what app it is and offer to learn it via `tui_registry_add`. Never guess silently — state your reasoning and confidence.

#### Configuration (src/config/mod.rs)
- `AppConfig`, `LLMConfig`, `LLMProviderConfig`
- Stored at the platform-specific `ProjectDirs` config path; on macOS:
  `~/Library/Application Support/com.supergravity.Supergravity/config.toml`
- Override with `SUPERGRAVITY_CONFIG_PATH`
- Hot-reload via `ConfigManager`

### Image/Vision Pipeline (Fixed in v0.1.4)
1. User pastes/drops image → `FileReader.readAsDataURL()` → full base64 data URL
2. Stored in `message.images` array (ConversationMessage)
3. Frontend renders `<img src={dataUrl}>` from `message.images` (NOT from content)
4. Strips `<attached_image>` tags from stored content so they don't pollute LLM context
5. Backend `ChatMessage::Serialize` inlines images as `{"type": "image_url", "image_url": {"url": "<full data URL>"}}` blocks
6. Sent to bridge → model receives actual image data

### Common Issues & Fixes

| Issue | Cause | Fix |
|-------|-------|-----|
| Literal `<attached_image>` tags in chat | Old build | Rebuild from main (v0.1.4+) |
| Model hallucinates image content | Tags sent as text, not image data | Same fix — rebuild |
| NVIDIA NIM 422 error | Top-level `images` field sent | `#[serde(skip_serializing)]` on `ChatCompletionRequest.images` (fixed) |
| No vision model found | `supports_vision` defaulted true | Default to false, read from `capabilities.vision` (fixed) |
| Conversations not persisting | Bug in persist/load | Fixed in v0.1.4 |

### Configuration Files
- `~/Library/Application Support/com.supergravity.Supergravity/config.toml` — main config on macOS
- `~/.config/supergravity/config.toml` — main config on Linux
- `~/.supergravity/mcp_config.json` — discovered MCP server configs
- `~/.supergravity/brain/<id>/` — conversation data
- `~/.supergravity/builtin/skills/` — builtin skills
- `~/.supergravity/plugins/` — plugins
- `~/.supergravity/RULES.md` — global rules
- `~/.supergravity/hooks.json` — lifecycle hooks

### Building
```bash
cargo build --release    # Rust backend
npm run build            # Frontend (tsc + vite build)
```

### Testing
```bash
cargo test               # Rust tests (9 tests)
npm run test             # Frontend tests
```

## Usage

Ask me about:
- How any Supergravity system works internally
- Debugging specific errors or behaviors
- Configuration options and where they're stored
- Adding/modifying skills, providers, tools
- The agent loop, conversation persistence, MCP, terminal
- Image/vision handling and the recent fixes
- Building, testing, releasing

Use this as a navigation guide, not as proof of current behavior. Inspect the
current source and verify behavior before reporting implementation details.