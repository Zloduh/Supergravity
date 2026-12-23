# Hooks

Hooks run shell commands at lifecycle events. Each hook receives a JSON
payload on stdin (see below) and can allow, block, or feed back to the agent
via its exit code or a JSON decision on stdout.

## Where hooks live

- `~/.supergravity/hooks.json` — global.
- `~/.supergravity/plugins/<plugin>/hooks.json` — per installed plugin. Hooks
  run with the plugin directory as cwd and `PLUGIN_ROOT` / `PLUGIN_DATA`
  (the plugin's persistent `data/` subdirectory) in the environment.
- `<workspace>/.supergravity/hooks.json` and `<workspace>/.agents/hooks.json`
  — only when `SUPERGRAVITY_TRUST_WORKSPACE_HOOKS=1` or `true`.

## Events

| Event | When | Gate |
|---|---|---|
| `PreToolUse` | Before a tool executes | Fail-closed: any block stops the tool. |
| `PostToolUse` | After a tool executes | Observe; exit 2 / `deny` reports feedback. |
| `Stop` | Before the task is marked complete | Exit 2 / `continue` asks the agent to continue with feedback. |
| `PreInvocation` | Before each model call | Fail-closed: any block fails the task. |
| `PostInvocation` | After an iteration's tool calls finish | Observe-only. |
| `SessionStart` | When an agent run starts | Observe-only. |
| `SessionEnd` | When an agent run ends | Observe-only. |

`PreToolUse` / `PostToolUse` matchers compare against the tool name; other
events only run entries with matcher `"*"`.

## Format

Flat:

```json
{
  "PreToolUse": [
    { "matcher": "run_command", "command": "bash ~/.supergravity/guard.sh", "timeout": 15 }
  ]
}
```

Nested (groups with an `enabled` flag):

```json
{
  "safety-gate": {
    "enabled": true,
    "PreToolUse": [
      {
        "matcher": "run_command",
        "hooks": [{ "type": "command", "command": "bash ~/.supergravity/guard.sh", "timeout": 10 }]
      }
    ]
  }
}
```

## Payload

```json
{
  "hookEventName": "PreToolUse",
  "toolName": "run_command",
  "arguments": { "...": "..." },
  "cwd": "/path/to/workspace",
  "continuationActive": false,
  "stopHookActive": false
}
```

## Response contract

Exit codes (fallback):

- `0` — allow / pass.
- `2` on `Stop` / `PostToolUse` — check failed; stderr (or stdout) is feedback.
- Any other non-zero exit — broken / blocked (fail-closed for `PreToolUse`
  and `PreInvocation`; warn-and-allow elsewhere).

JSON on stdout (takes precedence over the exit code):

```json
{ "decision": "deny", "reason": "command touches production" }
{ "decision": "allow", "updatedInput": { "Path": "/tmp/safe.txt" } }
{ "decision": "continue", "reason": "run the tests first" }
```

- `allow` — pass. With `updatedInput` (or `updated_input`) on `PreToolUse`,
  the tool runs with the replacement arguments. Rewrites apply immediately:
  each subsequent hook sees the previous hook's rewritten arguments.
- `deny` — block (fail-closed phases) or feedback (`Stop` / `PostToolUse`).
- `continue` — on `Stop`, ask the agent to continue with `reason` as
  feedback; elsewhere, pass.

Environment variables set for every hook: `SUPERGRAVITY_HOOK_PHASE`,
`SUPERGRAVITY_HOOK_TOOL`, `SUPERGRAVITY_HOOK_ARGS` (the stdin payload),
plus `PLUGIN_ROOT` / `PLUGIN_DATA` for plugin hooks.
