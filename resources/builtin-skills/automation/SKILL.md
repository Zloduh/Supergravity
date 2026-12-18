---
name: automation
description: Interactive guide to design, create, and manage scheduled tasks and recurring automations using Supergravity's native scheduler. Use this skill when the user wants to automate or schedule a recurring or delayed task (e.g. "summarize my emails every morning", "every Monday send me a to-do list", "list my scheduled tasks"). Also triggered by the /automation slash command.
metadata:
  icon: schedule
---

# Scheduled Automations

Supergravity includes a native scheduler backed by `config.workspace.scheduled_tasks` (in `config.toml`) and the built-in `schedule` tool. Scheduled tasks can be recurring cron jobs (`CronExpression`) or one-shot delayed timers (`DurationSeconds`), and can optionally bind a `Skill` and `Model`.

## Capabilities (`schedule` tool)

The `schedule` tool supports five actions via `Action`:

- `create` (default when `Action` is omitted): Create a recurring cron job (`CronExpression`, 5-field standard cron `minute hour day-of-month month day-of-week` evaluated in local time) or a one-shot timer (`DurationSeconds`), with optional `Name`, `Skill`, `Model`, and `Enabled`.
- `list`: Return all configured scheduled tasks from `config.workspace.scheduled_tasks`, including their `id`, `name`, `enabled` state, `cron_expression`, `duration_seconds`, `skill`, `model`, `last_run_at`, and `last_run_conversation_id`.
- `update`: Modify an existing task by `TaskId` (`Name`, `Prompt`, `CronExpression`, `Enabled`, `Skill`, `Model`). Use `Enabled: false` / `Enabled: true` to pause or resume a schedule.
- `delete`: Remove a scheduled task by `TaskId`.
- `run_now`: Trigger an existing scheduled task immediately by `TaskId` and return the conversation ID of the run.

## Interactive Creation Workflow

Guide the user through creating a scheduled automation **one step at a time** across turns. If the user already provided some details (such as the schedule, skill, or task), skip the questions already answered and proceed to the next missing step.

### 1. Ask for Cadence (if not specified)

Use `ask_question` to ask:
- **Question**: `"What should be the cadence of the automation?"`
- **Options**:
  - `Hourly`
  - `Daily`
  - `Weekly`
  - `Custom cron schedule`

### 2. Confirm Specific Time / Day (if not specified)

- **Daily**: Confirm the hour of the day (e.g., `0 9 * * *` for 9:00 AM, `0 17 * * *` for 5:00 PM).
- **Weekly**: Confirm the day(s) of the week and hour (e.g., `0 9 * * 1` for Monday 9:00 AM, `0 9 * * 1-5` for weekdays 9:00 AM).
- **Hourly**: Default to `0 * * * *` or confirm the minute offset.
- **Custom cron schedule**: Ask for the 5-field cron expression (e.g., `*/30 * * * *`).

### 3. Ask What the Task Should Do (if not specified)

Ask in plain text for the task description, then refine it into a clear, self-contained `Prompt`. Each scheduled run starts in its linked conversation (if idle) or a fresh conversation, so include any data sources, tools, or output format expectations directly in `Prompt` (and set `Skill` / `Model` if requested).

### 4. Create via `schedule` Tool

Call `schedule` with:
- `Action: "create"`
- `Name`: short human-readable title
- `Prompt`: self-contained task prompt
- `CronExpression`: 5-field cron string (or `DurationSeconds` for a one-shot timer)
- Optional `Skill`, `Model`, and `Enabled` (defaults to `true`)

### 5. Offer Immediate Test Run & Point to Sidebar

After creating the schedule:
- Tell the user the schedule name, ID, and cadence.
- Mention that they can **Run now**, **Enable/Disable**, **Delete**, or jump to the **Last run** conversation directly from the **Schedules** section in the Sidebar (or ask in chat to list, update, pause, delete, or run it).
- Offer to trigger a test run immediately via `schedule` with `Action: "run_now"` and `TaskId`.
