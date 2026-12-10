# MCP Servers (`mcp_config.json`)

The Model Context Protocol (MCP) is an open standard that enables developers to
build secure, two-way integrations between AI models and their data/tools. In
Supergravity, configuring MCP servers allows you to expose custom tools,
resources, and prompts to the agent.

MCP servers can be configured globally or packaged within plugins.

--------------------------------------------------------------------------------

## Configuration File (`mcp_config.json`)

MCP servers are defined in a `mcp_config.json` file. The file contains a map of
server identifiers to their respective configurations.

### Location

*   **Global Configuration**: `~/.supergravity/mcp_config.json` (applies to all
    sessions).
*   **Plugin Configuration**: `plugins/<plugin_name>/mcp_config.json` (active
    when the plugin is enabled).

--------------------------------------------------------------------------------

## Configuration Schema

Supergravity supports two transport mechanisms for MCP: **Stdio** (for local
command-line tools) and **Streamable HTTP** (for remote services).

The app's `config.toml` is the canonical store for servers managed in Settings.
Its `[[mcp.servers]]` entries store transport details under
`[mcp.servers.transport]`. `mcp_config.json` is a read-only discovery/import
format used by external MCP-compatible tools and plugin configs; it is not
rewritten by Supergravity. Legacy TOML entries with `command`, `args`, `env`,
or `cwd` directly on `[[mcp.servers]]` are accepted and normalized into the
nested transport form on the next save.

```json
{
  "mcpServers": {
    "sqlite-helper": {
      "command": "sqlite-mcp-server",
      "args": ["/path/to/database.db"],
      "env": {
        "DB_READONLY": "true"
      }
    },
    "remote-service": {
      "url": "https://mcp.mycompany.com/mcp"
    }
  }
}
```

The equivalent app config entry is stored as:

```toml
[[mcp.servers]]
id = "generated-stable-id"
name = "sqlite-helper"
enabled = true
auto_start = false

[mcp.servers.transport]
type = "stdio"
command = "sqlite-mcp-server"
args = ["/path/to/database.db"]

[mcp.servers.transport.env]
DB_READONLY = "true"
```

### 1. Stdio Transport (Local)

Used to run a local executable or script as an MCP server. The Language Server
spawns the process and communicates with it over standard input/output.

*   **`command`** (string, required): The executable to run (e.g., `node`,
    `python3`, or a binary name).
*   **`args`** (array of strings, optional): Arguments to pass to the command.
*   **`env`** (object, optional): Environment variables to inject into the
    server process.
*   **`cwd`** (string, optional): Working directory for the server process.
*   The app adds standard executable directories (including Homebrew paths on
    macOS) to the child `PATH`; an explicitly configured `PATH` is retained.

### Startup behavior

`[mcp].auto_connect = true` starts every enabled server during app startup,
regardless of its per-server `auto_start` value. When global auto-connect is
false, only enabled servers with `auto_start = true` start automatically.
Disabled servers are never started automatically. Startup failures appear as
an error status in **Settings > MCP Servers**, are included in the agent's MCP
availability context, and are recorded in `mcp.log` next to `config.toml`.

The app config location is platform-specific and can be overridden with
`SUPERGRAVITY_CONFIG_PATH`. On macOS it defaults to
`~/Library/Application Support/com.supergravity.Supergravity/config.toml`.

### 2. Streamable HTTP Transport (Remote)

Used to connect to a remote MCP server over the
[Streamable HTTP](https://modelcontextprotocol.io/specification/2025-03-26/basic/transports#streamable-http)
transport.

*   **`url`** (string, required): The HTTP(S) URL of the remote MCP endpoint.
    The legacy key `serverUrl` is also accepted.

The legacy HTTP+SSE transport (MCP spec 2024-11-05) is not supported. Point
`url` at the server's Streamable HTTP endpoint (often `/mcp` rather than
`/sse`). For a server that only speaks legacy SSE, run a stdio bridge such as
`mcp-remote` as a Stdio server instead.

--------------------------------------------------------------------------------

## How the Agent Uses MCP

Once an MCP server is configured and successfully connected:

1.  **Tool Discovery**: The system queries the server for its available tools.
2.  **Tool Injection**: Discovered tools are automatically added to the agent's
    toolset and listed in the system prompt.
3.  **Execution**: When the agent calls an MCP tool, the Language Server routes
    the request to the MCP server, executes it, and returns the result to the
    agent.

## Scoping and Scannability

*   **Global Servers**: Active for all conversations.
*   **Plugin Servers**: Only active when the parent plugin is loaded. Their
    tools are automatically prefixed or namespaced if necessary to avoid
    conflicts.
*   You can inspect active MCP servers and their tools in the UI by navigating
    to **Additional Options (...) > MCP Servers**.
