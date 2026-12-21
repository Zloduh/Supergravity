# Lifecycle Hooks (`hooks.json`)

Lifecycle hooks allow you to execute external shell commands or scripts at
specific points during the Agent's execution loop. This is powerful for
enforcing safety guards, running linters, auto-formatting code, or capturing
custom diagnostics.

Hooks are configured in a single `hooks.json` file. The user-level file
`~/.supergravity/hooks.json` always runs. Workspace-level hook files
(`<workspace>/.supergravity/hooks.json`, `<workspace>/.agents/hooks.json`) run
arbitrary shell commands from cloned repos, so they only execute when the
environment variable `SUPERGRAVITY_TRUST_WORKSPACE_HOOKS=1` is set.

## Supported events

| Event   | When it fires                        | Matcher target        |
| :------ | :----------------------------------- | :-------------------- |
| `PreToolUse`  | Before a tool step executes          | Tool name (e.g. `run_command`) |
| `PostToolUse` | After a tool step completes          | Tool name (e.g. `run_command`) |
| `Stop`        | When the execution loop terminates   | N/A (ignored, use `"*"`) |

## File formats

Two shapes are accepted; both can coexist in the same file.

### Flat format (current)

```json
{
  "PreToolUse": [
    {
      "matcher": "run_command",
      "command": "./scripts/safety-check.sh",
      "timeout": 10
    }
  ],
  "Stop": [
    {
      "matcher": "*",
      "command": "./scripts/stop-check.sh",
      "timeout": 15
    }
  ]
}
```

Each entry supports `matcher` (regex, defaults to `"*"`), `command` (required),
and `timeout` in seconds (defaults to 15).

### Nested format (documented)

```json
{
  "safety-gate": {
    "enabled": true,
    "PreToolUse": [
      {
        "matcher": "run_command",
        "hooks": [
          {
            "type": "command",
            "command": "./scripts/safety-check.sh",
            "timeout": 10
          }
        ]
      }
    ]
  },
  "stop-guard": {
    "enabled": false,
    "Stop": [
      {
        "matcher": "*",
        "hooks": [
          {
            "type": "command",
            "command": "./scripts/stop-check.sh"
          }
        ]
      }
    ]
  }
}
```

Each named group supports `enabled` (bool, defaults to `true`). Set `enabled:
false` to skip the group. Each event key maps to a list of groups, each with a
`matcher` and a `hooks` array of handler objects (`type`, `command`, `timeout`).

## Hook handler fields

Each individual hook handler object supports:

*   **`type`** (string, optional): Defaults to `"command"`. Only `"command"`
    (shell execution) is currently supported.
*   **`command`** (string, required): The shell command to execute (run via `sh
    -c` on Unix, `cmd /C` on Windows). `~` is expanded to the home directory.
    The working directory is set to the directory containing `hooks.json`.
*   **`timeout`** (int, optional): Execution timeout in seconds. Defaults to 15.

## Environment variables

Hooks receive the following environment variables (back-compat with the previous
release):

*   `SUPERGRAVITY_HOOK_PHASE` — the event name (`PreToolUse`, `PostToolUse`,
    `Stop`).
*   `SUPERGRAVITY_HOOK_TOOL` — the tool name (empty for `Stop`).
*   `SUPERGRAVITY_HOOK_ARGS` — the hook arguments as a JSON string.

## Input/output contract

Hook commands receive a JSON object on **stdin** with camelCase keys:

```json
{
  "hookEventName": "Stop",
  "toolName": "",
  "arguments": {},
  "cwd": "/path/to/workspace",
  "continuationActive": false,
  "stopHookActive": true
}
```

Hooks communicate results solely through their exit code and stdout/stderr:

### Exit-code contract

| Exit code | Phase        | Meaning                                               |
| :-------- | :----------- | :---------------------------------------------------- |
| `0`       | any          | Hook passed; the agent continues normally.            |
| `2`       | `Stop`       | Check failed: keep the agent going, feed stderr/stdout back as feedback. |
| `2`       | `PostToolUse`| Informational feedback only (logged, not acted on).   |
| other     | `PreToolUse` | Fail-closed: the tool call is blocked.                |
| other     | `Stop`       | Broken hook: warned, and the agent is allowed to stop.|
| timeout   | any          | Broken hook: warned; on `PreToolUse` the tool is blocked, on `Stop` the agent is allowed to stop. |

### `Stop` hook behavior

When the agent is about to mark a task complete, it runs all `Stop` hooks:

*   Exit 0 → the agent stops normally.
*   Exit 2 → the agent appends a `[Stop hook]` user message with the hook's
    output and continues the turn (up to `STOP_HOOK_MAX_CONTINUATIONS` = 3
    times, then the stop is allowed with a warning).
*   Any other non-zero exit or timeout → a warning is logged and the agent is
    allowed to stop.

## Workspace trust

Workspace hooks run arbitrary shell commands, so they are gated behind
`SUPERGRAVITY_TRUST_WORKSPACE_HOOKS=1`. Without it, workspace `hooks.json`
files are silently skipped.

## Current limitations

*   Only `type: "command"` is supported (no HTTP or prompt hooks yet).
*   Hooks run synchronously and block the agent loop (no async execution).
*   No plugin `hooks.json` ingestion (`PLUGIN_ROOT`, `PLUGIN_DATA`) — see
    `docs/BACKLOG.md`.
*   No `PreInvocation`/`PostInvocation`/session lifecycle events — see
    `docs/BACKLOG.md`.
