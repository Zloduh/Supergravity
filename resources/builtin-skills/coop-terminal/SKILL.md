---
name: coop-terminal
description: >-
  Goal-by-goal playbook for human + agent co-op in Supergravity's shared live
  terminal and full-screen TUIs (k9s, btop, vim, less, curses, builds/logs).
  Use when driving, inspecting, highlighting, watching, or debugging an
  interactive terminal session together with the user.
---

# Co-op Terminal Playbook (Goal-by-Goal)

You and the user share the same live terminal. Follow the exact goal below that
matches what you are trying to do. Never guess escape codes, never poll in
tight loops, and never fight the user for the keyboard.

## Goal 1 — See what is on screen right now (with exact coordinates)

1. Call `get_terminal_screen` with row numbers enabled:
   ```json
   { "IncludeRowNumbers": true }
   ```
2. Read these fields before acting:
   - `active_buffer`: `"alternate"` = full-screen TUI (`k9s`, `vim`, `btop`, `curses`); `"normal"` = shell prompt.
   - `highlighted_rows`: rows currently selected via inverse video or a distinct background bar (e.g., the active pod row in `k9s` or menu item in `btop`/`fzf`/`htop`). Always check this to know **which row is currently selected** before pressing `Up`/`Down` or action keys (`d`, `l`, `Enter`).
   - `cursor_x`, `cursor_y`, `cursor_line`: exact text cursor position and the active line text at `cursor_y` (e.g., `:hpa` or `/api` when a command/filter prompt is open).
   - `modes.application_cursor_keys`: DECCKM state (`Keys` handles this automatically — never hand-code `\u001b[A`).
   - `fingerprint`, `elapsed_ms`, `estimated_tick_ms`, `changes_since_last_read`: save `fingerprint` for compact diffs; `elapsed_ms` gives elapsed time since the prior snapshot, `estimated_tick_ms` measures real terminal redraw cadence, and `changes_since_last_read` counts rendered xterm redraws (which may exceed game/app ticks when curses splits frames).
   - `Find`: pass `"Find": "<regex>"` on `get_terminal_screen` (optionally with `RowStart/RowEnd/ColStart/ColEnd`) to get up to 64 exact 0-based `(row, col, text, fg)` matches in `found_cells` without counting columns manually.
   - `shell_state`: OSC 133 phase (`prompt`, `running`, `command_finished`) and `last_exit_code`.
   - `human_idle_ms`: if `< 1500`, the human just typed — pause and let them finish.
3. For follow-up reads, pass your saved fingerprint to get only changed rows and cells:
   ```json
   { "SinceFingerprint": "<previous_fingerprint>" }
   ```
   When slicing with `RowStart/RowEnd/ColStart/ColEnd`, always chain **`screen.fingerprint`** (the `@`-suffixed region fingerprint, e.g. `<hash>:x:y@r0:r1:c0:c1`), NOT the top-level full-screen `fingerprint`. When `diff_applied: true`, inspect `changed_rows`, `changed_cells`, and `highlighted_rows` (`viewport_text` is omitted on diffs to save tokens).

## Goal 2 — Send one TUI action and see the result in a SINGLE turn

Never split into 3 calls (`write_terminal` → `wait_for_terminal_change` → `get_terminal_screen`). Combine them into one `write_terminal` call — and pass `SinceFingerprint` (from your previous turn) so even on huge terminals you get a tiny, never-truncated diff of only the changed rows:

```json
{
  "Keys": ["Down"],
  "ExpectBuffer": "alternate",
  "WaitForChangeMs": 300,
  "IncludeScreen": true,
  "SinceFingerprint": "<previous_fingerprint>",
  "IncludeRowNumbers": true
}
```

Rules for every TUI write, table navigation, and variable terminal sizes:
- **Navigate tables/menus by delta (`Locate → Delta → Verify → Act`):** Read the currently selected row from `highlighted_rows` and the target row from `IncludeRowNumbers: true`. Send the exact delta (`target_row - selected_row` of `Down` or `Up`) in one `Keys` call, verify `highlighted_rows` now matches the target row, and only then send the action key shown in the TUI's on-screen legend (e.g. `d` to describe, `l` for logs, `:` for command mode, `/` to filter).
- **Read on-screen key hints first:** Most TUIs print their own shortcuts in the top or bottom bar (`<d> Describe`, `<:> Command`, `F10 Quit`). Check the screen before guessing a shortcut.
- **Never hardcode terminal dimensions or pass a small `MaxChars` (like `2400`) on full reads:** Terminals can be `80×24` or `240×80` and can be resized mid-session. Leave `MaxChars` at its default (`16000`) for full reads, always read `rows`/`cols` from each snapshot, and use `SinceFingerprint` for compact per-turn diffs (if the user resizes the terminal, the bridge automatically sets `diff_applied: false` and sends a fresh full screen).
- **Always use `Keys`** for special keys (`Up`, `Down`, `Left`, `Right`, `Enter`, `Escape`, `Tab`, `Shift+Tab`, `Backspace`, `Delete`, `Home`, `End`, `PageUp`, `PageDown`, `Space`, `F1`–`F12`, `Ctrl+c`, `Alt+x`). Never send raw `\u001b[A` for arrows.
- **Combine `Data` + `Keys`** when typing text and submitting:
  `{ "Data": ":pods", "Keys": ["Enter"], "ExpectBuffer": "alternate", "WaitForChangeMs": 400, "IncludeScreen": true }`.
- **Always pass `ExpectBuffer: "alternate"`** when driving a full-screen TUI so keys never leak into a shell if the TUI crashes or exits (`status: "buffer_mismatch"`).

## Goal 3 — Execute multi-step or timed sequences WITHOUT LLM latency

Each LLM turn takes ~1–3s. Put `Wait:<ms>ms` (or `Wait:<s>s`) and inline `Until:<pattern>[@r0:r1[:c0:c1]][;timeout=<ms>ms]` steps directly inside `Keys` so Rust runs timing and local 30ms screen-only reflexes at millisecond precision (up to 10s per step, 30s total; automatically aborted if the user types, switches to Watch, hits Stop, or leaves `ExpectBuffer`):

- **TUI navigation macro (e.g. `k9s`):**
  ```json
  {
    "Keys": [":", "p", "o", "d", "s", "Enter", "Wait:300ms", "/", "api", "Enter"],
    "ExpectBuffer": "alternate",
    "WaitForChangeMs": 400,
    "IncludeScreen": true
  }
  ```
- **Real-time / tick-based TUI (prefer inline `Until:` reflexes over open-loop `Wait:`):**
  1. Freeze/pause if supported, read exact `(row, col)` using `IncludeRowNumbers: true` or `"Find": "[@*]"`. Never use open-loop `Wait:<ms>ms` when a visible glyph/text can trigger `Until:`.
  2. Copy this 1-shot guarded reflex template (unpause + turn + `Until:` + re-pause + `Find` + `SinceFingerprint` in **one** call):
     ```json
     { "Keys": ["p", "Up", "Until:@@5:5:12:12;timeout=3000ms", "Right", "p"], "OnTimeout": ["p"], "ForbidScreen": {"Pattern": "^\\s*\\? ", "RowStart": 35, "RowEnd": 35}, "ExpectBuffer": "alternate", "WaitForChangeMs": 300, "IncludeScreen": true, "IncludeRowNumbers": true, "SinceFingerprint": "<prev>", "Find": "[▲▼◀▶]{2}|●" }
     ```
- **A timed-out `Until:` skips the rest of `Keys`** (`status: "trigger_timeout"`). With `IncludeScreen: true`, both `trigger_timeout` and `precondition_failed` return your requested diff + `Find` snapshot immediately so you can see any modal that opened without an extra read turn. Pass `OnTimeout` with plain cleanup keys so the TUI is never left mid-action: `["Escape"]` closes a half-typed vim/k9s command bar or a lazygit popup, `["Ctrl+c"]` stops `less +F` following, `["p"]` re-pauses a game. Pick keys that are safe in an unexpected state; never `q` or `Enter`.
- **A modal can steal cleanup keys.** A confirm dialog, popup, prompt or quiz that opens mid-sequence freezes the screen, so `Until:` times out and `OnTimeout` keys go into the modal's input box, not the app. After any `trigger_timeout`, read the screen first (look for new `╔`/`┌` box rows or a `? `/`[y/N]` prompt in `changed_rows`) and handle the modal explicitly in ONE call: answer or dismiss it, then restore your safe state (e.g. re-pause). Prefer `["Escape"]` over letters as `OnTimeout`: a letter in a text box becomes typed input, while `Escape` usually just closes the box.
- **Guard state-toggling keys with `RequireScreen` / `ForbidScreen`.** Pause, play, follow and confirm keys do the opposite in the wrong state, and a repeated "answer the prompt" call after the prompt already closed sends its keys to the app instead. Pass `RequireScreen: {"Pattern": ..., "RowStart": r, "RowEnd": r}` for the state you planned from, or `ForbidScreen` for a modal you must not type into. The tool re-reads the screen right before sending and returns `status: "precondition_failed"` with zero bytes if it doesn't hold, so re-read and re-plan. `ForbidScreen` also withholds `OnTimeout` keys if the modal opened mid-call. Examples: k9s delete `RequireScreen: {"Pattern": "Delete"}` before `Enter`; less `ForbidScreen: {"Pattern": "Waiting for data"}` before `F`; htop `ForbidScreen` on its `Search:` bar before single-letter commands.

## Goal 4 — Respect Co-op Mode and Human Takeover

Check `status` on every `write_terminal` response:
- **`"read_only"` (Watch mode):** The user locked the terminal for observation. Stop calling `write_terminal`; advise in chat and use `highlight_terminal_region`.
- **`"human_took_control"`:** The user typed within the last 1.5s. Yield immediately and wait before writing again.
- **`"buffer_mismatch"`:** The terminal switched between `alternate` and `normal` buffer. Call `get_terminal_screen` to re-orient.
- **`"denied"` / `"cancelled"` (Co-pilot mode):** Batch meaningful steps instead of spamming single-key approvals, and ask before retrying a denied action.

## Goal 5 — Point at something or draw a route on screen (Shared Whiteboard)

Highlight rows/columns OR draw a connected multi-point polyline route (`Path`) directly in the terminal when explaining errors, pods, metrics, or planned paths (works even in Watch mode):

```json
{
  "RowStart": 12,
  "RowEnd": 12,
  "ColStart": 0,
  "ColEnd": 45,
  "Color": "amber",
  "Label": "CrashLoopBackOff",
  "DurationMs": 8000
}
```

Or draw a connected L-shaped / multi-turn route with `Path` (2–64 `{Row, Col}` waypoints, optional `Color`: `"amber" | "orange" | "cyan" | "green" | "red"`):

```json
{
  "Path": [
    { "Row": 4, "Col": 6 },
    { "Row": 4, "Col": 24 },
    { "Row": 7, "Col": 24 }
  ],
  "Color": "orange",
  "Label": "Planned route",
  "DurationMs": 8000
}
```

## Goal 6 — Inspect visual layout, colors, or dense TUIs ("Eyes")

Call `capture_terminal_image` when colors, charts, inverse highlights, or alignment matter (pass optional `RowStart/RowEnd/ColStart/ColEnd` to crop). Vision-capable models automatically receive the captured PNG on the next turn (`vision_attached: true`):

```json
{ "IncludeRuler": true }
```

## Goal 7 — Wait for long commands or persistent states at ZERO token cost

Use `watch_terminal` ONLY for slow or persistent events:
- `WaitFor: "command_exit"` or `"non_zero_exit"` (OSC 133 shell completion).
- `WaitFor: "pattern"` with a regex/literal `Pattern` (checks the current rendered screen immediately, then watches both ANSI-stripped output and live rendered TUI screen lines).
- `WaitFor: "any"` to wake on whichever happens first.

**Anti-pattern:** Never use `watch_terminal` inside tight interactive loops or to catch transient sub-second counters (like `MOVES 60` in a 120ms tick game). Use `write_terminal` with `Wait:<ms>` steps or `WaitForChangeMs` + `IncludeScreen: true` instead.

## Goal 8 — Unknown TUI apps (Living Notebook)

Call `identify_terminal_app` first. If unknown and the user names it, look up its detection signals and propose adding it via `tui_registry_add` (confirming patterns first, with `anchor: "top" | "bottom" | "scale"` on regions so layouts survive tall terminals). If unnamed, reason from `get_terminal_screen` (`viewport_text` + `viewport_colors`) or `capture_terminal_image`, state confidence, and offer to save once confirmed.

## Goal 9 — Real TUI Quick Recipes (`vim`, `k9s`, `btop`, `lazygit`)

Combine `ExpectBuffer: "alternate"` + `identify_terminal_app` + `extract_terminal_regions` + `Find` + `highlighted_rows` + inline `Until:` reflexes on real full-screen TUIs:

- **`vim` (built-in):** Call `detect_terminal_mode` or `extract_terminal_regions` (`status_line` / `command_line`, bottom-anchored) before editing. Send `["Escape", "Until:^:|-- INSERT --@23:23"]` or `["Escape", ":", "w", "q", "Enter"]` with `ExpectBuffer: "alternate"`; use `"Find": "<symbol>"` to jump directly to a target line without manual counting.
- **`k9s` (built-in):** Read `breadcrumb` (top-anchored) and `command_bar` (bottom-anchored) via `extract_terminal_regions`, locate the target pod with `"Find": "<pod-name>"` and the active selection via `highlighted_rows`, navigate by exact `Up`/`Down` delta, verify `highlighted_rows`, then press the on-screen action key (`d`, `l`, `:` + resource + `Enter`). Always respect Watch/Co-pilot boundaries on live clusters.
- **`btop` (built-in):** Use `extract_terminal_regions` (`header` / `main_view` scaled, `function_bar` bottom-anchored) or `capture_terminal_image` (`vision_attached: true`) for dense graphs; filter/sort via `Keys` (`F4`, `F5`, `F6`, `q`).
- **`lazygit` (add via `tui_registry_add` when used):** Anchor panel headers `top`, main diff `scale`, and bottom keybind bar `bottom`; switch panels with `1`–`5` or `Tab`, navigate files/commits by `highlighted_rows` delta, and confirm destructive prompts before pressing `Enter`.
