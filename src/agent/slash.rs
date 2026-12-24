//! Backend slash-command parser and mode contracts.
//!
//! Single source of truth for all 9 slash commands (and `/swarm` alias).
//! `/compact` retains its distinct compact-and-stop routing via
//! `compaction::parse_compact_command`; all other commands record a
//! `SlashCommand` on `AgentTask` so the system prompt, tool-pack resolution,
//! and tool/completion enforcement read the same parsed value.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SlashCommandKind {
    Plan,
    Compact,
    Goal,
    GrillMe,
    Boost,
    Teamwork,
    Learn,
    Schedule,
    Browser,
}

impl SlashCommandKind {
    /// Canonical command name without the leading `/`.
    pub fn canonical_name(self) -> &'static str {
        match self {
            Self::Plan => "plan",
            Self::Compact => "compact",
            Self::Goal => "goal",
            Self::GrillMe => "grill-me",
            Self::Boost => "boost",
            Self::Teamwork => "teamwork",
            Self::Learn => "learn",
            Self::Schedule => "schedule",
            Self::Browser => "browser",
        }
    }

    /// Commands that must force-enable the orchestration tool pack
    /// (`invoke_subagent`, `define_subagent`, `send_message`, `manage_subagents`,
    /// `schedule`, `swarm`) regardless of keyword triggers in the prompt body.
    pub fn forces_orchestration_pack(self) -> bool {
        matches!(self, Self::Teamwork | Self::Browser | Self::Schedule)
    }

    /// System-prompt instruction appended from the backend when this mode is active.
    /// `/compact` returns `None` because it is handled by the compaction checkpoint path.
    pub fn mode_instruction(self) -> Option<&'static str> {
        match self {
            Self::Plan => Some(
                "Create a detailed step-by-step implementation plan and save it as a plan.md artifact using write_file with ArtifactMetadata: { \"Summary\": \"Implementation Plan\", \"UserFacing\": true, \"RequestFeedback\": true } so the user can click Proceed before you edit code. If no specific topic is provided after /plan, plan the next steps based on the current conversation context. In /plan mode, any write_file targeting plan.md automatically triggers the plan-review gate.",
            ),
            Self::Compact => None,
            Self::Goal => Some(
                "Autonomous Goal Mode (/goal — documented prompt-only mode): Work step-by-step using your tools until this goal is completely achieved and verified. Define clear acceptance criteria up front, verify each one against real tool output before concluding, and do not conclude early while criteria remain unmet.",
            ),
            Self::GrillMe => Some(
                "Interactive Design Interview (/grill-me): Ask targeted multiple-choice questions using the ask_question tool to clarify architecture, edge cases, and design decisions before writing code.",
            ),
            Self::Boost => Some(
                "Boost Mode (/boost — documented prompt-only mode): Analyze this problem from multiple architectural perspectives, create a verification plan, implement the solution, and rigorously verify all edge cases.",
            ),
            Self::Teamwork => Some(
                "Multi-Agent Swarm Mode (/teamwork): Break this objective into parallel workstreams, invoke specialist subagents via invoke_subagent (or coordinate workers via swarm), and synthesize their verified results.",
            ),
            Self::Learn => Some(
                "Learn Mode (/learn): Persist the following rule, workflow, or setup instruction into .agents/rules/ or a SKILL.md file so future sessions remember it. You MUST use write_file (or edit_file) for this so file-boundary policies are enforced; do not write rule or skill files via shell commands.",
            ),
            Self::Schedule => Some(
                "Schedule Mode (/schedule): Use the schedule tool to register this recurring cron job or one-shot timer. Do not claim the task is scheduled unless the schedule tool creates it.",
            ),
            Self::Browser => Some(
                "Browser Subagent Mode (/browser): Delegate this web/UI task to the browser subagent via invoke_subagent(TypeName=\"browser\"), which uses Supergravity's embedded Aux Pane browser (mcp__browser__*).",
            ),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlashCommand {
    /// Canonical command name (e.g. `"teamwork"` for both `/teamwork` and `/swarm`).
    pub name: String,
    pub kind: SlashCommandKind,
    /// Remainder of the prompt after the command token, trimmed at edges while
    /// preserving internal newlines.
    pub rest: String,
}

/// Parse a leading slash command from `prompt`.
///
/// Rules:
/// - Leading/trailing whitespace is ignored.
/// - The command word must start with `/` and match on an exact word boundary
///   (end of string or any Unicode whitespace). `/compaction` and `/plans` return `None`.
/// - Matching on the command word is ASCII case-insensitive.
/// - Trailing text is optional (`/plan` alone returns `rest: ""`).
/// - Embedded newlines after the command word separate the command from `rest`
///   and preserve internal newlines in `rest`.
pub fn parse_slash_command(prompt: &str) -> Option<SlashCommand> {
    let trimmed = prompt.trim();
    if !trimmed.starts_with('/') {
        return None;
    }
    let (token, raw_rest) = match trimmed.find(char::is_whitespace) {
        Some(idx) => (&trimmed[..idx], &trimmed[idx..]),
        None => (trimmed, ""),
    };
    let kind = match token[1..].to_ascii_lowercase().as_str() {
        "plan" => SlashCommandKind::Plan,
        "compact" => SlashCommandKind::Compact,
        "goal" => SlashCommandKind::Goal,
        "grill-me" => SlashCommandKind::GrillMe,
        "boost" => SlashCommandKind::Boost,
        "teamwork" | "swarm" => SlashCommandKind::Teamwork,
        "learn" => SlashCommandKind::Learn,
        "schedule" => SlashCommandKind::Schedule,
        "browser" => SlashCommandKind::Browser,
        _ => return None,
    };
    Some(SlashCommand {
        name: kind.canonical_name().to_string(),
        kind,
        rest: raw_rest.trim().to_string(),
    })
}

/// Returns `true` when `path` targets a file named `plan.md` (case-insensitive),
/// handling both POSIX `/` and Windows `\` separators.
pub(super) fn is_plan_md_path(path: &str) -> bool {
    path.trim()
        .rsplit(['/', '\\'])
        .next()
        .is_some_and(|name| name.eq_ignore_ascii_case("plan.md"))
}

/// Returns `true` when `/plan` mode must force `RequestFeedback=true` for this
/// tool invocation regardless of what the model passed in `ArtifactMetadata`.
pub(super) fn is_forced_plan_review_write(
    slash: Option<&SlashCommand>,
    tool_name: &str,
    args: &serde_json::Value,
) -> bool {
    if tool_name != "write_file" {
        return false;
    }
    if slash.map(|c| c.kind) != Some(SlashCommandKind::Plan) {
        return false;
    }
    let path = args
        .get("Path")
        .or_else(|| args.get("path"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    !path.trim().is_empty() && is_plan_md_path(path)
}
