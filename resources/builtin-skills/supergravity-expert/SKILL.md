---
name: supergravity-expert
description: Expert knowledge of Supergravity architecture, codebase, and internals. Use for questions about how Supergravity works, debugging issues, configuration, or understanding internal systems.
---

# Supergravity Expert Skill

This skill provides deep knowledge of Supergravity's architecture, codebase, and internals. It can answer questions about how Supergravity works, help debug issues, explain configuration, and guide users through internal systems.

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

#### Terminal (src/terminal/)
- PTY-based terminal with xterm.js frontend
- Spawn, write, resize, kill lifecycle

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

I have full context of the codebase from recent debugging sessions.