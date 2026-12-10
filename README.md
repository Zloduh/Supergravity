<div align="center">

# ⚡ Supergravity

### Your models. Your machine. A full agentic IDE.

A local-first AI coding command center. It plans, edits, runs, reviews and works in parallel,
all on the inference server you already run.

**Tauri v2 (Rust)** · **React 18 + TypeScript** · **OpenAI-compatible** · **MCP** · **SKILL.md**

[Quick start](#-quick-start) · [What it does](#-what-it-does) · [Configuration](#-configuration) · [CLI](#-cli-mode)

<br>

<img src="docs/screenshots/hero.png" alt="Supergravity main window" width="900">

</div>

---

## Why Supergravity

Cloud agent IDEs are great until you want your own model, your own hardware and your own rules.
Supergravity gives you the same workflow (plans, diffs, subagents, terminal, tools) connected to
**Ollama, llama.cpp, vLLM, LM Studio** or any OpenAI-compatible endpoint.

- 🏠 **Local-first.** You bring the model. Nothing needs to leave your box.
- 🛑 **You stay in control.** You review plans before they run, approve risky commands, and can revert any edit with one click.
- 🧩 **Extensible.** Add MCP servers, SKILL.md skills, workspace rules and pre/post tool hooks.

---

## ✨ What it does

### Talk, plan, ship

<img src="docs/screenshots/composer.png" alt="Composer with model state, model picker and context fill" width="900">

Type a task or use a slash command: `/plan`, `/goal`, `/compact`, `/swarm`, `/schedule`, `/browser` and more.
Use `@` to pull in files, folders, rules, conversations or MCP resources.
The composer shows **live model state, tokens/sec and context fill**, so you always know how close the window is to full.

- **`/plan`** writes an implementation plan and **pauses for your review** (*Proceed* or *Request Changes*).
- **`/goal`** hands the agent an objective and lets the ReAct loop run until the goal is done.
- Responses stream live over **SSE**, with collapsible reasoning blocks for thinking models.

---

### Everything the agent touched, in one pane

The **Auxiliary Pane** keeps chat clean while the work stays inspectable:

| Tab | What you get |
|---|---|
| **Artifacts** | Markdown, Mermaid, KaTeX, highlighted code, sandboxed live HTML widgets |
| **Diffs** | Unified or split red/green diffs for every file edited, with one-click **Revert** |
| **Subagents** | Live status of spawned agents and swarm workers, plus their transcripts |
| **Tasks** | Background commands and daemons with exit codes and live output |
| **Workspace Files** | Browsable directory tree |

---

### A real terminal, not a log box

<img src="docs/screenshots/terminal.png" alt="Integrated PTY terminal drawer" width="900">

A full PTY drawer (`portable-pty` + `xterm.js`) docked under the chat. Toggle it with ``Ctrl+` ``.
The agent runs commands in the same environment you do, in the foreground or as background tasks.

---

### Guardrails you set yourself

<img src="docs/screenshots/settings-agent.png" alt="Agent engine controls and terminal sandbox settings" width="700">

- **Approval mode**: run safe commands automatically and ask before risky ones, or require approval for every shell command.
- **Terminal sandbox** with a command **allowlist and denylist** (e.g. allow `cargo test`, block `rm -rf /`).
- Policies for **non-workspace file access** and **internet access**.
- Limits for **max iterations, max subagents and tool timeout**.
- A global system prompt, your default shell, ignore patterns and theme.

---

### Teach it new tricks: Skills + MCP

<table>
<tr>
<td width="50%"><img src="docs/screenshots/skills.png" alt="Skills manager"></td>
<td width="50%"><img src="docs/screenshots/mcp.png" alt="Add MCP server"></td>
</tr>
<tr>
<td><b>Skills.</b> Progressive-disclosure <code>SKILL.md</code> files are discovered automatically from built-in, user and workspace folders. You can inspect, load or unload each one.</td>
<td><b>MCP.</b> Add stdio or HTTP/SSE servers from the UI, or drop config into <code>~/.supergravity/</code>. Their tools are exposed to the agent as <code>mcp__&lt;server&gt;__&lt;tool&gt;</code>.</td>
</tr>
</table>

It also loads `AGENTS.md`, `.agents/rules/*.md` and `.cursorrules`, and supports `PreToolUse` / `PostToolUse` hooks via `.agents/hooks.json`.

---

### More under the hood

- **Projects:** multi-folder workspaces (e.g. frontend + backend) with isolated settings. Folders can be new, existing Git checkouts, or SSH paths (`user@host:/path`).
- **Git worktrees:** optionally give each conversation its own detached worktree, so parallel tasks never collide.
- **Subagents & swarm:** define, invoke and message child agents, or run a coordinated swarm.
- **Scheduled tasks:** cron and timers via `/schedule`.
- **Web search:** SearXNG or DuckDuckGo.
- **Robust tool calling:** falls back to parsing XML/JSON tool calls from models that don't emit native ones.
- **Command palette:** `Ctrl+K`.

---

## 🚀 Quick start

**Prerequisites:** Rust 1.78+ (via rustup), Node.js 20+ and npm.

<details>
<summary><b>Linux system libraries (Tauri v2 / WebKitGTK)</b></summary>

Arch / CachyOS / Manjaro:

```bash
sudo pacman -S webkit2gtk-4.1 base-devel curl wget file openssl appmenu-gtk-module libappindicator-gtk3 librsvg
```

Ubuntu / Debian:

```bash
sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev
```

</details>

```bash
npm install
```

```bash
npm run build
```

```bash
cargo build --release
```

The binary is written to `./target/release/supergravity`. It serves as both the desktop app and the CLI.

---

## ⚙️ Configuration

On first launch, open **Settings** (gear icon or `Ctrl+,`) and pick a provider preset:

| Provider | Default port |
|---|---|
| Ollama | `11434` |
| LM Studio | `1234` |
| llama.cpp | `8080` |
| vLLM | `8000` |

Enter the base URL (e.g. `http://127.0.0.1:11434/v1`) and, if needed, an API key. Then hit **Refresh Models**.

| What | Where |
|---|---|
| App config | Platform config directory (`~/Library/Application Support/com.supergravity.Supergravity/config.toml` on macOS; `~/.config/supergravity/config.toml` on Linux; override with `SUPERGRAVITY_CONFIG_PATH`) |
| MCP servers | `~/.supergravity/mcp_config.json`, `~/.supergravity/plugins/*.mcp.json` |
| Skills | `~/.agents/skills`, `~/.claude/skills`, workspace dirs, built-ins ([update policy](./docs/BUILTIN_SKILLS.md)) |
| Rules | `AGENTS.md`, `.agents/rules/*.md`, `.cursorrules` |
| Hooks | `.agents/hooks.json` |

---

## 🖥 CLI mode

```bash
supergravity --help
```

```bash
supergravity run "<prompt>"
```

```bash
supergravity projects
```

```bash
supergravity skills
```

---

## 🧪 Tests

Rust unit and integration tests:

```bash
cargo test
```

Frontend unit tests:

```bash
npm test
```

Headless Chromium end-to-end tests:

```bash
node e2e/run_e2e.mjs --tier=all
```

## 📚 Contributing and Releases

Repository-wide agent guidance is in [AGENTS.md](./AGENTS.md). See
[docs/BUG_REPORTING.md](./docs/BUG_REPORTING.md) for reproducible bug reports
and [docs/RELEASING.md](./docs/RELEASING.md) for versioning, builds, and release
notes. The user-facing release history is in [CHANGELOG.md](./CHANGELOG.md).

---

<div align="center">
<sub>Built for people who'd rather own their stack.</sub>
</div>
