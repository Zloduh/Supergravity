//! Agent Engine for Supergravity
//!
//! Manages agent tasks, conversations, streaming tool execution,
//! background command tasks, subagents, interactive questions,
//! and persistence in ~/.supergravity/brain/<conversation-id>/.

use std::sync::Arc;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use serde::{Deserialize, Serialize};
use tokio::sync::{RwLock, Mutex, oneshot};
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, ChildStdin, Command};
use tokio_util::sync::CancellationToken;
use anyhow::Result;
use uuid::Uuid;
use chrono::{DateTime, Utc};
use tauri::Emitter;

use crate::config::ConfigManager;
use crate::llm::{
    LLMProviderManager, ChatCompletionRequest, ChatMessage, MessageRole,
    ToolDefinition, ToolFunctionDefinition, ToolCall,
};
use crate::mcp::{MCPClientManager, MCPToolCallRequest};
use crate::skills::{HookOutcome, SkillManager};
use crate::terminal::TerminalManager;
use crate::fs as fs_mod;

pub mod html_convert;
mod compaction;
mod loop_guard;
mod policy;
mod slash;
mod storage;
mod tool_defs;
mod tools;
pub(crate) mod web;

use loop_guard::LoopDetector;
use policy::*;
pub use slash::{parse_slash_command, SlashCommand, SlashCommandKind};
use slash::{is_forced_plan_review_write, is_plan_md_path};
use web::*;

const EMPTY_RESPONSE_RETRY_LIMIT: u32 = 2;

/// Max times a Stop hook can ask the agent to continue before giving up.
const STOP_HOOK_MAX_CONTINUATIONS: u32 = 3;

/// Default cap for `read_file` results when no line range is given. Large
/// reads used to flow into context unbounded; one careless read of a big
/// file could crowd out or crash the conversation (backlog entry 13).
const READ_FILE_DEFAULT_MAX_CHARS: usize = 16_000;
/// Hard ceiling even if the caller asks for more via `MaxChars`.
const READ_FILE_HARD_MAX_CHARS: usize = 50_000;
/// Default cap for `search_files` result count.
const SEARCH_FILES_DEFAULT_MAX_RESULTS: usize = 100;
/// Cap for synchronous `run_command` output returned to the model. The tail
/// is kept preferentially because command errors usually land at the end.
const RUN_COMMAND_MAX_OUTPUT_CHARS: usize = 30_000;

/// Number of most-recent verbose terminal observations kept verbatim in LLM
/// context before older superseded frames are masked to a 1-line stub
/// (matching SWE-agent's M = 5 / Lindenbauer et al. observation-masking sweet spot).
const TERMINAL_OBSERVATION_WINDOW: usize = 5;
/// Stricter verbatim cap for giant un-diffed full-viewport snapshots (>= 6000 chars)
/// so wide-terminal TUI loops do not carry ~80K chars of superseded full screens.
const TERMINAL_LARGE_FULL_SCREEN_WINDOW: usize = 2;
const TERMINAL_LARGE_FULL_SCREEN_MIN_CHARS: usize = 6_000;
const TERMINAL_OBSERVATION_MASK_MIN_CHARS: usize = 360;

/// Number of most-recent verbose `SKILL.md` bodies kept verbatim in LLM
/// context before older loaded skills are evicted to a 1-line stub.
const SKILL_OBSERVATION_WINDOW: usize = 2;
const SKILL_OBSERVATION_MASK_MIN_CHARS: usize = 400;

/// Small-catalog pass-through ceiling for MCP tools: when total connected MCP
/// tools are at or below this count, all schemas are attached directly.
const MCP_FULL_LIST_THRESHOLD: usize = 12;
/// Top-K request-matched MCP tools auto-injected when total MCP tools exceed
/// `MCP_FULL_LIST_THRESHOLD`.
const MCP_PROMPT_TOP_K: usize = 10;
/// Maximum number of active MCP tool schemas attached per turn (LRU-bounded).
const MAX_ACTIVE_MCP_TOOLS: usize = 15;
/// Minimum BM25 score required for passive Turn-1 MCP auto-attachment
/// (explicit `search_mcp_tools` calls keep full recall with `score > 0.0`).
const PASSIVE_MCP_MIN_SCORE: f64 = 1.2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BuiltinToolPacks {
    terminal: bool,
    orchestration: bool,
}

fn is_terminal_pack_tool(name: &str) -> bool {
    matches!(
        name,
        "read_terminal"
            | "wait_for_terminal_change"
            | "terminal_selection"
            | "get_terminal_screen"
            | "highlight_terminal_region"
            | "capture_terminal_image"
            | "watch_terminal"
            | "identify_terminal_app"
            | "detect_terminal_mode"
            | "extract_terminal_regions"
            | "tui_registry_list"
            | "tui_registry_add"
            | "tui_registry_remove"
            | "write_terminal"
            | "terminal_selection_writeback"
    )
}

/// Tools that only read state and are safe to run concurrently. Used for
/// parallel pre-dispatch of the leading read-only calls in a model turn.
fn is_parallel_read_only_tool(name: &str) -> bool {
    matches!(name, "read_file" | "search_files" | "git_status" | "git_diff")
}

/// Length of the leading run of read-only calls. Everything after the first
/// other call stays sequential so reads after a write still see the write.
fn leading_read_only_len(calls: &[ToolCall]) -> usize {
    calls
        .iter()
        .take_while(|tc| is_parallel_read_only_tool(&tc.function.name))
        .count()
}

/// Tools whose repeated identical results are legitimate polling or
/// coordination, so the loop detector ignores them.
fn is_loop_guard_exempt_tool(name: &str) -> bool {
    is_terminal_pack_tool(name)
        || is_orchestration_pack_tool(name)
        || matches!(name, "ask_question" | "manage_task" | "open_terminal" | "open_browser")
}

fn is_orchestration_pack_tool(name: &str) -> bool {
    matches!(
        name,
        "invoke_subagent"
            | "define_subagent"
            | "send_message"
            | "manage_subagents"
            | "schedule"
            | "swarm"
    )
}

const TERMINAL_PACK_TRIGGERS: &[&str] = &[
    "ansi", "btop", "copilot", "curses", "cursor", "decckm", "highlight", "htop", "k9s",
    "keystroke", "keystrokes", "lazygit", "ncurses", "neovim", "nvim", "osc", "pane", "pty",
    "screen", "selection", "snake", "terminal", "terminals", "tmux", "tui", "viewport", "vim",
    "watch", "xterm",
];

const ORCHESTRATION_PACK_TRIGGERS: &[&str] = &[
    "automate", "automation", "automations", "cron", "daily", "delegate", "delegation", "every",
    "hourly", "interval", "monthly", "multiagent", "periodic", "recurring", "remind", "reminder",
    "repeat", "repeating", "schedule", "scheduled", "subagent", "subagents", "swarm", "teamwork",
    "timer", "timers", "weekly", "worker", "workers",
];

fn resolve_builtin_packs(conv: &Conversation, has_terminal: bool) -> BuiltinToolPacks {
    let Some(query) = latest_user_query(conv) else {
        return BuiltinToolPacks {
            terminal: true,
            orchestration: true,
        };
    };
    let tokens = crate::skills::retrieval::tokenize(query);

    let used_terminal_tool = conv.messages.iter().any(|m| {
        m.tool_name
            .as_deref()
            .is_some_and(|n| n == "open_terminal" || is_terminal_pack_tool(n))
    });
    let terminal_trigger = tokens
        .iter()
        .any(|t| TERMINAL_PACK_TRIGGERS.contains(&t.as_str()));

    let used_orch_tool = conv.messages.iter().any(|m| {
        m.tool_name
            .as_deref()
            .is_some_and(is_orchestration_pack_tool)
    });
    let orch_trigger = tokens
        .iter()
        .any(|t| ORCHESTRATION_PACK_TRIGGERS.contains(&t.as_str()));

    BuiltinToolPacks {
        terminal: has_terminal || used_terminal_tool || terminal_trigger,
        orchestration: !conv.subagents.is_empty() || used_orch_tool || orch_trigger,
    }
}

fn resolve_builtin_packs_for_slash(
    conv: &Conversation,
    has_terminal: bool,
    slash_command: Option<&SlashCommand>,
) -> BuiltinToolPacks {
    let mut packs = resolve_builtin_packs(conv, has_terminal);
    if slash_command.is_some_and(|cmd| cmd.kind.forces_orchestration_pack()) {
        packs.orchestration = true;
    }
    packs
}

fn is_gated_file_write_success(result: &str) -> bool {
    result.starts_with("Wrote ")
        || result.starts_with("Appended to ")
        || result.starts_with("Edited ")
}

fn is_terminal_observation_tool(name: &str) -> bool {
    matches!(
        name,
        "get_terminal_screen"
            | "write_terminal"
            | "wait_for_terminal_change"
            | "watch_terminal"
            | "read_terminal"
            | "capture_terminal_image"
            | "extract_terminal_regions"
    )
}

fn is_large_full_screen_observation(content: &str) -> bool {
    if content.len() < TERMINAL_LARGE_FULL_SCREEN_MIN_CHARS {
        return false;
    }
    serde_json::from_str::<serde_json::Value>(content)
        .ok()
        .is_some_and(|v| {
            let screen = v.get("screen").unwrap_or(&v);
            let diff_applied = screen
                .get("diff_applied")
                .and_then(|b| b.as_bool())
                .unwrap_or(false);
            !diff_applied && screen.get("viewport_text").is_some()
        })
}

fn is_browser_observation_tool(name: &str) -> bool {
    name == "mcp__browser__take_snapshot"
}

fn summarize_masked_browser_observation(tool_name: &str, content: &str) -> String {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(content) {
        let res = v.get("result").unwrap_or(&v);
        let url = res.get("url").and_then(|s| s.as_str()).unwrap_or("");
        let gen = res.get("generation").and_then(|n| n.as_u64()).unwrap_or(0);
        return format!(
            "[older browser snapshot masked: tool={tool_name}, url={url}, gen={gen}, {} chars omitted]",
            content.len()
        );
    }
    format!(
        "[older browser snapshot masked: tool={tool_name}, {} chars omitted]",
        content.len()
    )
}

fn summarize_masked_terminal_observation(tool_name: &str, content: &str) -> String {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(content) {
        let mut parts = Vec::new();
        if let Some(status) = v.get("status").and_then(|s| s.as_str()) {
            parts.push(format!("status={status}"));
        }
        let screen = v.get("screen").unwrap_or(&v);
        if let Some(buf) = screen
            .get("active_buffer")
            .or_else(|| v.get("active_buffer"))
            .and_then(|s| s.as_str())
        {
            parts.push(format!("buffer={buf}"));
        }
        if let (Some(rows), Some(cols)) = (
            screen.get("rows").and_then(|n| n.as_u64()),
            screen.get("cols").and_then(|n| n.as_u64()),
        ) {
            if rows > 0 && cols > 0 {
                parts.push(format!("{rows}x{cols}"));
            }
        }
        if let Some(fp) = screen
            .get("fingerprint")
            .or_else(|| v.get("fingerprint"))
            .and_then(|s| s.as_str())
            .filter(|s| !s.is_empty())
        {
            parts.push(format!("fp={fp}"));
        }
        let meta = if parts.is_empty() {
            String::new()
        } else {
            format!(", {}", parts.join(", "))
        };
        return format!(
            "[older terminal observation masked: tool={tool_name}{meta}, {} chars omitted]",
            content.len()
        );
    }
    format!(
        "[older terminal observation masked: tool={tool_name}, {} chars omitted]",
        content.len()
    )
}

fn extract_frontmatter_skill_name(content: &str) -> Option<String> {
    let trimmed = content.trim_start_matches('\u{feff}');
    let rest = trimmed
        .strip_prefix("---\n")
        .or_else(|| trimmed.strip_prefix("---\r\n"))?;
    let mut name: Option<String> = None;
    let mut has_description = false;
    for line in rest.lines() {
        let t = line.trim();
        if t == "---" {
            break;
        }
        if let Some(val) = t.strip_prefix("name:") {
            let cleaned = val.trim().trim_matches('"').trim_matches('\'').trim();
            if !cleaned.is_empty() {
                name = Some(cleaned.to_string());
            }
        } else if t.starts_with("description:") {
            has_description = true;
        }
    }
    if has_description {
        name
    } else {
        None
    }
}

fn skill_read_label(content: &str, path_hint: Option<&str>) -> Option<String> {
    if let Some(path) = path_hint {
        let normalized = path.replace('\\', "/");
        let file_name = normalized.rsplit('/').next().unwrap_or("");
        if !file_name.eq_ignore_ascii_case("SKILL.md") {
            return None;
        }
        if let Some(fm_name) = extract_frontmatter_skill_name(content) {
            return Some(fm_name);
        }
        let parent = normalized
            .rsplit('/')
            .nth(1)
            .filter(|s| !s.is_empty())
            .unwrap_or("SKILL.md");
        return Some(parent.to_string());
    }
    extract_frontmatter_skill_name(content)
}

fn collect_read_file_paths(messages: &[ConversationMessage]) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for msg in messages {
        let Some(calls) = msg.tool_calls.as_ref() else {
            continue;
        };
        for tc in calls {
            let Some(id) = tc.get("id").and_then(|v| v.as_str()) else {
                continue;
            };
            let func = tc.get("function");
            let name = func
                .and_then(|f| f.get("name"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if name != "read_file" {
                continue;
            }
            let args_str = func
                .and_then(|f| f.get("arguments"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if let Ok(args) = serde_json::from_str::<serde_json::Value>(args_str) {
                if let Some(path) = args
                    .get("Path")
                    .or_else(|| args.get("path"))
                    .and_then(|v| v.as_str())
                {
                    map.insert(id.to_string(), path.to_string());
                }
            }
        }
    }
    map
}

fn summarize_evicted_skill_observation(skill_name: &str, content: &str) -> String {
    format!(
        "[older skill body evicted from active context: skill={skill_name}, {} chars omitted — re-read SKILL.md if still needed]",
        content.len()
    )
}

/// Produce per-message LLM content with:
/// 1. Stale terminal observations older than `keep_recent` masked to a 1-line stub.
/// 2. Stale `SKILL.md` `read_file` bodies older than `SKILL_OBSERVATION_WINDOW` evicted to a 1-line stub.
/// Leaves persisted conversation history untouched.
fn masked_contents_for_llm<'a>(
    messages: &'a [ConversationMessage],
    keep_recent: usize,
) -> Vec<std::borrow::Cow<'a, str>> {
    let read_paths = collect_read_file_paths(messages);
    let mut keep_terminal_indices = std::collections::HashSet::new();
    let mut keep_browser_indices = std::collections::HashSet::new();
    let mut keep_skill_indices = std::collections::HashSet::new();
    let mut skill_labels: HashMap<usize, String> = HashMap::new();
    let mut seen_terminal = 0usize;
    let mut seen_large_full_screens = 0usize;
    let mut seen_browser = 0usize;
    let mut seen_skills = 0usize;

    for (idx, m) in messages.iter().enumerate().rev() {
        if m.role != "tool" {
            continue;
        }
        let tool_name = m.tool_name.as_deref();
        if tool_name.is_some_and(is_terminal_observation_tool) {
            if is_large_full_screen_observation(&m.content) {
                let large_cap = keep_recent.min(TERMINAL_LARGE_FULL_SCREEN_WINDOW);
                if seen_terminal < keep_recent && seen_large_full_screens < large_cap {
                    keep_terminal_indices.insert(idx);
                }
                seen_large_full_screens += 1;
                seen_terminal += 1;
            } else if seen_terminal < keep_recent {
                keep_terminal_indices.insert(idx);
                seen_terminal += 1;
            }
        } else if tool_name.is_some_and(is_browser_observation_tool) {
            if seen_browser < 1 {
                keep_browser_indices.insert(idx);
                seen_browser += 1;
            }
        } else if tool_name == Some("read_file") {
            let path_hint = m
                .tool_call_id
                .as_deref()
                .and_then(|id| read_paths.get(id).map(String::as_str));
            if let Some(label) = skill_read_label(&m.content, path_hint) {
                skill_labels.insert(idx, label);
                if seen_skills < SKILL_OBSERVATION_WINDOW {
                    keep_skill_indices.insert(idx);
                    seen_skills += 1;
                }
            }
        }
    }
    messages
        .iter()
        .enumerate()
        .map(|(idx, m)| {
            if m.role == "tool"
                && !keep_terminal_indices.contains(&idx)
                && m.content.len() > TERMINAL_OBSERVATION_MASK_MIN_CHARS
            {
                if let Some(tool_name) = m
                    .tool_name
                    .as_deref()
                    .filter(|n| is_terminal_observation_tool(n))
                {
                    return std::borrow::Cow::Owned(summarize_masked_terminal_observation(
                        tool_name,
                        &m.content,
                    ));
                }
            }
            if m.role == "tool"
                && !keep_browser_indices.contains(&idx)
                && m.content.len() > TERMINAL_OBSERVATION_MASK_MIN_CHARS
            {
                if let Some(tool_name) = m
                    .tool_name
                    .as_deref()
                    .filter(|n| is_browser_observation_tool(n))
                {
                    return std::borrow::Cow::Owned(summarize_masked_browser_observation(
                        tool_name,
                        &m.content,
                    ));
                }
            }
            if m.role == "tool"
                && !keep_skill_indices.contains(&idx)
                && m.content.len() > SKILL_OBSERVATION_MASK_MIN_CHARS
            {
                if let Some(skill_name) = skill_labels.get(&idx) {
                    return std::borrow::Cow::Owned(summarize_evicted_skill_observation(
                        skill_name,
                        &m.content,
                    ));
                }
            }
            std::borrow::Cow::Borrowed(m.content.as_str())
        })
        .collect()
}

fn latest_user_query(conv: &Conversation) -> Option<&str> {
    conv.messages
        .iter()
        .rev()
        .find(|m| {
            m.role == "user"
                && !m.content.trim().is_empty()
                && !m.content.trim_start().starts_with("[System:")
        })
        .map(|m| m.content.as_str())
}

/// Shortest prefix of `s` that is at most `max_bytes` long and ends on a
/// UTF-8 char boundary (byte-index slicing panics otherwise).
fn truncate_at_char_boundary(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes.min(s.len());
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Truncate `content` to `max_chars` with an honest marker so the model
/// always knows it received less than everything. Silent truncation turns a
/// size problem into a correctness problem.
fn truncate_with_marker(content: &str, max_chars: usize, hint: &str) -> String {
    if content.chars().count() <= max_chars {
        return content.to_string();
    }
    let total = content.chars().count();
    let head: String = content.chars().take(max_chars).collect();
    format!("{} ... [truncated: {} chars total — {}]", head, total, hint)
}

/// Run a read-only `git` subcommand in `cwd` and return its output for the
/// model. Optional locks, external diff drivers, textconv, and fsmonitor are
/// disabled so inspection cannot run repo-configured helper programs.
async fn run_git_readonly(cwd: &str, args: &[String]) -> String {
    let output = tokio::process::Command::new("git")
        .args(["-c", "core.fsmonitor=false"])
        .args(args)
        .current_dir(cwd)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_PAGER", "cat")
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output()
        .await;
    match output {
        Ok(o) if o.status.success() => {
            let text = String::from_utf8_lossy(&o.stdout);
            if text.trim().is_empty() {
                "(no output — working tree clean or no differences)".to_string()
            } else {
                cap_command_output(&text, RUN_COMMAND_MAX_OUTPUT_CHARS)
            }
        }
        Ok(o) => format!("Error: git failed: {}", String::from_utf8_lossy(&o.stderr).trim()),
        Err(e) => format!("Error: could not run git: {}", e),
    }
}

/// Cap command output for the model, keeping the head and the tail (errors
/// usually land at the end) and reporting what was dropped.
fn cap_command_output(out: &str, max_chars: usize) -> String {
    let total = out.chars().count();
    if total <= max_chars {
        return out.to_string();
    }
    let head_chars = max_chars / 2;
    let tail_chars = max_chars - head_chars;
    let head: String = out.chars().take(head_chars).collect();
    let tail: String = out.chars().skip(total - tail_chars).collect();
    format!(
        "{}\n... [truncated: {} chars total, {} chars omitted — re-run with output redirected to a file if you need the middle] ...\n{}",
        head, total, total - max_chars, tail
    )
}

fn should_retry_unproductive_response(
    content: &str,
    tool_call_count: usize,
    retry_count: u32,
) -> bool {
    content.trim().is_empty()
        && tool_call_count == 0
        && retry_count < EMPTY_RESPONSE_RETRY_LIMIT
}

fn effective_max_iterations(configured_limit: u32) -> u32 {
    configured_limit.clamp(1, crate::config::MAX_AGENT_ITERATIONS)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentTask {
    pub id: String,
    pub conversation_id: String,
    pub prompt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slash_command: Option<SlashCommand>,
    pub status: AgentTaskStatus,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub iterations: u32,
    pub max_iterations: u32,
    pub result: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AgentTaskStatus {
    Pending,
    Running,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileChangeEntry {
    pub path: String,
    pub change_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_content: Option<String>,
    #[serde(default)]
    pub new_content: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BgTaskSummary {
    pub task_id: String,
    pub command: String,
    pub cwd: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(default)]
    pub output_preview: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanReviewRequest {
    pub review_id: String,
    pub conversation_id: String,
    pub path: String,
    pub summary: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentTelemetryEvent {
    pub conversation_id: String,
    pub model_state: String,
    pub tokens_generated: u64,
    pub tokens_per_sec: f64,
    pub context_tokens: usize,
    pub context_limit: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentBgTaskEvent {
    pub conversation_id: String,
    pub task_id: String,
    pub command: String,
    pub cwd: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(default)]
    pub output_preview: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Conversation {
    pub id: String,
    pub title: String,
    pub messages: Vec<ConversationMessage>,
    #[serde(default)]
    pub archived_messages: Vec<ConversationMessage>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub system_prompt: Option<String>,
    pub provider_id: Option<String>,
    pub model: Option<String>,
    #[serde(default)]
    pub workspace_path: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub worktree_mode: Option<crate::config::WorktreeMode>,
    #[serde(default)]
    pub worktree_paths: Vec<String>,
    #[serde(default)]
    pub files_changed: Vec<FileChangeEntry>,
    #[serde(default)]
    pub subagents: Vec<SubagentInfo>,
    #[serde(default)]
    pub background_tasks: Vec<BgTaskSummary>,
    /// Acceptance criteria / success conditions that persist across compaction.
    /// Stored separately from message history so they survive auto-compaction.
    #[serde(default)]
    pub acceptance_criteria: Vec<AcceptanceCriterion>,
    /// Factual checkpoint summary of archived conversation turns.
    /// Stored separately from `messages` and injected into the system prompt as
    /// read-only background context so it never masquerades as a user directive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compacted_summary: Option<String>,
    /// IDs of conversations quoted/referenced by this conversation.
    #[serde(default)]
    pub referenced_conversation_ids: Vec<String>,
    /// Per-conversation thinking level (`low`/`medium`/`high`); `None` = provider default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConversationReference {
    pub conversation_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excerpt: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcceptanceCriterion {
    pub id: String,
    pub description: String,
    pub completed: bool,
    pub created_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationMessage {
    pub id: String,
    pub role: String,
    pub content: String,
    /// Base64 data URLs of attached images (vision input).
    #[serde(default)]
    pub images: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_content: Option<String>,
    pub created_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<serde_json::Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StartAgentTaskRequest {
    pub conversation_id: Option<String>,
    pub prompt: String,
    /// Base64 data URLs of attached images (vision input).
    #[serde(default)]
    pub images: Vec<String>,
    pub system_prompt: Option<String>,
    pub provider_id: Option<String>,
    pub model: Option<String>,
    pub workspace_path: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub worktree_mode: Option<crate::config::WorktreeMode>,
    #[serde(default)]
    pub referenced_conversations: Vec<ConversationReference>,
    #[serde(default)]
    pub retry: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendMessageRequest {
    pub conversation_id: String,
    pub content: String,
    /// Base64 data URLs of attached images (vision input).
    #[serde(default)]
    pub images: Vec<String>,
    pub provider_id: Option<String>,
    pub model: Option<String>,
    pub workspace_path: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub worktree_mode: Option<crate::config::WorktreeMode>,
    #[serde(default)]
    pub referenced_conversations: Vec<ConversationReference>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArtifactInfo {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub updated_at: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub is_upload: bool,
    #[serde(default)]
    pub is_trashed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubagentDefinition {
    pub name: String,
    pub description: String,
    pub system_prompt: String,
    pub enable_write_tools: bool,
    pub enable_mcp_tools: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubagentInfo {
    pub conversation_id: String,
    pub type_name: String,
    pub role: String,
    pub status: String,
}

struct BackgroundCommandTask {
    id: String,
    command: String,
    cwd: String,
    status: Arc<Mutex<String>>,
    exit_code: Arc<Mutex<Option<i32>>>,
    output: Arc<Mutex<String>>,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    child: Arc<Mutex<Option<Child>>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CommandApprovalEvent {
    pub approval_id: String,
    pub conversation_id: String,
    pub command: String,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowlist_suggestion: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CommandApprovalResolvedEvent {
    pub approval_id: String,
    pub conversation_id: String,
    pub reason: String,
}

struct PendingApprovalEntry {
    tx: oneshot::Sender<bool>,
    conversation_id: String,
    task_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ApprovalOutcome {
    Approved,
    Denied,
    Dropped,
    TimedOut,
    Cancelled,
    SuppressedAfterTimeout,
}

#[derive(Clone)]
pub struct AgentEngine {
    inner: AgentEngineInner,
}

#[derive(Clone)]
struct AgentEngineInner {
    tasks: Arc<RwLock<HashMap<String, AgentTask>>>,
    task_handles: Arc<RwLock<HashMap<String, tokio::task::AbortHandle>>>,
    task_cancel_tokens: Arc<RwLock<HashMap<String, CancellationToken>>>,
    task_approval_timed_out: Arc<RwLock<HashSet<String>>>,
    task_children: Arc<RwLock<HashMap<String, Vec<u32>>>>,
    conversations: Arc<RwLock<HashMap<String, Conversation>>>,
    conversation_parents: Arc<RwLock<HashMap<String, String>>>,
    bg_commands: Arc<RwLock<HashMap<String, Arc<BackgroundCommandTask>>>>,
    pending_questions: Arc<Mutex<HashMap<String, oneshot::Sender<serde_json::Value>>>>,
    pending_approvals: Arc<Mutex<HashMap<String, PendingApprovalEntry>>>,
    steering_queues: Arc<Mutex<HashMap<String, Vec<ConversationMessage>>>>,
    steering_notifiers: Arc<Mutex<HashMap<String, Arc<tokio::sync::Notify>>>>,
    /// Per-conversation LRU list of dynamically activated MCP tool keys
    /// (`mcp__<server>__<tool>`), most-recently-used first, bounded by
    /// `MAX_ACTIVE_MCP_TOOLS`.
    active_mcp_tools: Arc<Mutex<HashMap<String, Vec<String>>>>,
    subagent_defs: Arc<RwLock<HashMap<String, SubagentDefinition>>>,
    subagents: Arc<RwLock<HashMap<String, SubagentInfo>>>,
    config: Arc<ConfigManager>,
    llm_providers: Arc<LLMProviderManager>,
    mcp_client: Arc<MCPClientManager>,
    skill_manager: Arc<SkillManager>,
    terminal_manager: Arc<TerminalManager>,
    browser_manager: Arc<crate::browser::BrowserManager>,
    http_client: reqwest::Client,
    fetch_client: reqwest::Client,
    app_handle: Arc<RwLock<Option<tauri::AppHandle>>>,
}

impl AgentEngine {
    pub async fn new(
        config: Arc<ConfigManager>,
        llm_providers: Arc<LLMProviderManager>,
        mcp_client: Arc<MCPClientManager>,
        skill_manager: Arc<SkillManager>,
        terminal_manager: Arc<TerminalManager>,
    ) -> Result<Arc<Self>> {
        Self::new_with_browser(
            config,
            llm_providers,
            mcp_client,
            skill_manager,
            terminal_manager,
            crate::browser::BrowserManager::new_wry(),
        )
        .await
    }

    pub async fn new_with_browser(
        config: Arc<ConfigManager>,
        llm_providers: Arc<LLMProviderManager>,
        mcp_client: Arc<MCPClientManager>,
        skill_manager: Arc<SkillManager>,
        terminal_manager: Arc<TerminalManager>,
        browser_manager: Arc<crate::browser::BrowserManager>,
    ) -> Result<Arc<Self>> {
        let mut default_defs = HashMap::new();
        default_defs.insert(
            "self".to_string(),
            SubagentDefinition {
                name: "self".to_string(),
                description: "Full-capability child agent with all tools".to_string(),
                system_prompt: "You are a child agent executing a focused subtask. Return a concise, factual summary of your findings and actions.".to_string(),
                enable_write_tools: true,
                enable_mcp_tools: true,
            },
        );
        default_defs.insert(
            "research".to_string(),
            SubagentDefinition {
                name: "research".to_string(),
                description: "Read-only research subagent for codebase exploration and web search".to_string(),
                system_prompt: "You are a read-only research subagent. Explore files and search the web, then report exact findings with file paths and line numbers.".to_string(),
                enable_write_tools: false,
                enable_mcp_tools: false,
            },
        );
        default_defs.insert(
            "browser".to_string(),
            SubagentDefinition {
                name: "browser".to_string(),
                description: "Web/browser research and UI testing subagent using Supergravity's embedded Aux Pane browser (mcp__browser__*) and web search".to_string(),
                system_prompt: "You are a browser/web research and UI testing subagent. Prefer Supergravity's built-in embedded Aux Pane browser tools (search_mcp_tools with Server=\"browser\" -> mcp__browser__navigate_page, mcp__browser__take_snapshot, mcp__browser__click, mcp__browser__fill, mcp__browser__take_screenshot, mcp__browser__get_console_logs) for rendering pages, localhost dev servers, console checks, and UI interaction. Use search_web/fetch_url for fast text-only lookups. Only use external chrome-devtools MCP tools if the user explicitly asks for Chrome extensions or external Chrome profiles.".to_string(),
                enable_write_tools: false,
                enable_mcp_tools: true,
            },
        );

        let http_client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .user_agent("Supergravity/0.1")
            .build()
            .unwrap_or_default();
        let fetch_client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("Supergravity/0.1")
            .build()
            .unwrap_or_default();

        let inner = AgentEngineInner {
            tasks: Arc::new(RwLock::new(HashMap::new())),
            task_handles: Arc::new(RwLock::new(HashMap::new())),
            task_cancel_tokens: Arc::new(RwLock::new(HashMap::new())),
            task_approval_timed_out: Arc::new(RwLock::new(HashSet::new())),
            task_children: Arc::new(RwLock::new(HashMap::new())),
            conversations: Arc::new(RwLock::new(HashMap::new())),
            conversation_parents: Arc::new(RwLock::new(HashMap::new())),
            bg_commands: Arc::new(RwLock::new(HashMap::new())),
            pending_questions: Arc::new(Mutex::new(HashMap::new())),
            pending_approvals: Arc::new(Mutex::new(HashMap::new())),
            steering_queues: Arc::new(Mutex::new(HashMap::new())),
            steering_notifiers: Arc::new(Mutex::new(HashMap::new())),
            active_mcp_tools: Arc::new(Mutex::new(HashMap::new())),
            subagent_defs: Arc::new(RwLock::new(default_defs)),
            subagents: Arc::new(RwLock::new(HashMap::new())),
            config,
            llm_providers,
            mcp_client,
            skill_manager,
            terminal_manager,
            browser_manager,
            http_client,
            fetch_client,
            app_handle: Arc::new(RwLock::new(None)),
        };

        inner.load_saved_conversations().await;

        let engine = Arc::new(Self { inner });
        // Wire local_network_policy + approval into the browser's
        // navigate_page path, which has no task id of its own.
        let weak = Arc::downgrade(&engine);
        engine.inner.browser_manager.set_local_network_gate(Arc::new(
            move |conversation_id: &str, url: &str| {
                let weak = weak.clone();
                let conversation_id = conversation_id.to_string();
                let url = url.to_string();
                Box::pin(async move {
                    match weak.upgrade() {
                        Some(engine) => {
                            engine
                                .inner
                                .check_local_network_for_browser(&conversation_id, &url)
                                .await
                        }
                        None => true,
                    }
                })
            },
        ));
        Ok(engine)
    }

    pub fn set_app_handle(&self, handle: tauri::AppHandle) {
        if let Ok(mut guard) = self.inner.app_handle.try_write() {
            *guard = Some(handle);
        }
    }

    pub fn config(&self) -> Arc<ConfigManager> {
        self.inner.config.clone()
    }

    pub async fn start_agent_task(&self, request: StartAgentTaskRequest) -> Result<AgentTask> {
        let agent_config = self.inner.config.get_agent_config().await;

        let conversation_id = if let Some(cid) = &request.conversation_id {
            if self.inner.tasks.read().await.values().any(|t| {
                t.conversation_id == *cid
                    && matches!(t.status, AgentTaskStatus::Pending | AgentTaskStatus::Running)
            }) {
                anyhow::bail!("A task is already running for conversation {}", cid);
            }
            let mut conv_opt = None;
            {
                let mut convs = self.inner.conversations.write().await;
                if let Some(c) = convs.get_mut(cid) {
                    if let Some(ws) = &request.workspace_path {
                        c.workspace_path = Some(ws.clone());
                    }
                    if let Some(pid) = &request.provider_id {
                        c.provider_id = Some(pid.clone());
                    }
                    if let Some(m) = &request.model {
                        c.model = Some(m.clone());
                    }
                    if let Some(proj_id) = &request.project_id {
                        c.project_id = if proj_id.is_empty() { None } else { Some(proj_id.clone()) };
                    }
                    if let Some(wt_mode) = &request.worktree_mode {
                        c.worktree_mode = Some(wt_mode.clone());
                    }
                    for r in &request.referenced_conversations {
                        if !r.conversation_id.trim().is_empty()
                            && !c.referenced_conversation_ids.contains(&r.conversation_id)
                        {
                            c.referenced_conversation_ids.push(r.conversation_id.clone());
                        }
                    }
                    let is_compact_request =
                        AgentEngineInner::parse_compact_command(&request.prompt).is_some();
                    if !is_compact_request {
                        if request.retry {
                            drop_retried_prompt(&mut c.messages, &request.prompt);
                        }
                        if c.messages.is_empty() && c.title == "New Conversation" {
                            c.title = request.prompt.chars().take(48).collect();
                        }
                        c.messages.push(ConversationMessage {
                            id: Uuid::new_v4().to_string(),
                            role: "user".to_string(),
                            content: request.prompt.clone(),
                            images: request.images.clone(),
                            reasoning_content: None,
                            created_at: Utc::now(),
                            tool_calls: None,
                            tool_call_id: None,
                            tool_name: None,
                        });
                    }
                    c.updated_at = Utc::now();
                    conv_opt = Some(c.clone());
                }
            }
            if let Some(mut conv) = conv_opt {
                self.inner.ensure_project_worktrees(&mut conv).await;
                self.inner
                    .conversations
                    .write()
                    .await
                    .insert(conv.id.clone(), conv.clone());
                let _ = self.inner.persist_conversation(&conv).await;
                self.inner.emit_conversation(&conv).await;
                cid.clone()
            } else {
                return Err(anyhow::anyhow!("Conversation not found: {}", cid));
            }
        } else {
            let is_compact_request =
                AgentEngineInner::parse_compact_command(&request.prompt).is_some();
            let initial_messages = if is_compact_request {
                Vec::new()
            } else {
                vec![ConversationMessage {
                    id: Uuid::new_v4().to_string(),
                    role: "user".to_string(),
                    content: request.prompt.clone(),
                    images: request.images.clone(),
                    reasoning_content: None,
                    created_at: Utc::now(),
                    tool_calls: None,
                    tool_call_id: None,
                    tool_name: None,
                }]
            };
            let mut conversation = Conversation {
                id: Uuid::new_v4().to_string(),
                title: if is_compact_request {
                    "New Conversation".to_string()
                } else {
                    request.prompt.chars().take(48).collect()
                },
                messages: initial_messages,
                archived_messages: Vec::new(),
                created_at: Utc::now(),
                updated_at: Utc::now(),
                system_prompt: request.system_prompt.clone(),
                provider_id: request.provider_id.clone(),
                model: request.model.clone(),
                workspace_path: request.workspace_path.clone(),
                project_id: request.project_id.clone().filter(|s| !s.is_empty()),
                worktree_mode: request.worktree_mode.clone(),
                worktree_paths: Vec::new(),
                files_changed: Vec::new(),
                subagents: Vec::new(),
                background_tasks: Vec::new(),
                acceptance_criteria: Vec::new(),
                compacted_summary: None,
                referenced_conversation_ids: request
                    .referenced_conversations
                    .iter()
                    .map(|r| r.conversation_id.clone())
                    .filter(|id| !id.trim().is_empty())
                    .collect(),
                reasoning_effort: None,
            };
            self.inner.ensure_project_worktrees(&mut conversation).await;
            let conv_id = conversation.id.clone();
            self.inner
                .conversations
                .write()
                .await
                .insert(conv_id.clone(), conversation.clone());
            let _ = self.inner.persist_conversation(&conversation).await;
            self.inner.emit_conversation(&conversation).await;
            conv_id
        };

        let slash_command = parse_slash_command(&request.prompt);
        let task = AgentTask {
            id: Uuid::new_v4().to_string(),
            conversation_id: conversation_id.clone(),
            prompt: request.prompt.clone(),
            slash_command,
            status: AgentTaskStatus::Pending,
            created_at: Utc::now(),
            updated_at: Utc::now(),
            iterations: 0,
            max_iterations: agent_config.max_iterations,
            result: None,
            error: None,
        };

        let task_id = task.id.clone();
        self.inner.tasks.write().await.insert(task_id.clone(), task.clone());
        let cancel_token = CancellationToken::new();
        self.inner
            .task_cancel_tokens
            .write()
            .await
            .insert(task_id.clone(), cancel_token);

        let inner = self.inner.clone();
        let prompt = request.prompt;
        let system_prompt = request.system_prompt;
        let provider_id = request.provider_id;
        let model = request.model;
        let referenced_conversations = request.referenced_conversations;

        let task_id_for_map = task_id.clone();
        let handles_map = self.inner.task_handles.clone();
        let jh = tokio::spawn(async move {
            let task_id_cleanup = task_id.clone();
            let handles_cleanup = inner.task_handles.clone();
            let tokens_cleanup = inner.task_cancel_tokens.clone();
            let timeout_cleanup = inner.task_approval_timed_out.clone();
            let _ = inner
                .run_agent_loop(
                    task_id,
                    prompt,
                    system_prompt,
                    provider_id,
                    model,
                    true,
                    true,
                    false,
                    referenced_conversations,
                )
                .await;
            handles_cleanup.write().await.remove(&task_id_cleanup);
            tokens_cleanup.write().await.remove(&task_id_cleanup);
            timeout_cleanup.write().await.remove(&task_id_cleanup);
        });
        handles_map.write().await.insert(task_id_for_map, jh.abort_handle());

        Ok(task)
    }

    /// Inject a live mid-turn steering message into a running agent task for
    /// `conversation_id`, immediately waking any sleeping `watch_terminal` call
    /// and appending the message to the conversation transcript. Returns
    /// `Ok(true)` if an active task accepted the steering message, or `Ok(false)`
    /// if no task is currently running (caller can start a new turn instead).
    pub async fn steer_agent_task(
        &self,
        conversation_id: &str,
        prompt: String,
        images: Vec<String>,
    ) -> Result<bool> {
        let is_running = self.inner.tasks.read().await.values().any(|t| {
            t.conversation_id == conversation_id
                && matches!(t.status, AgentTaskStatus::Pending | AgentTaskStatus::Running)
        });
        if !is_running {
            return Ok(false);
        }

        let user_msg = ConversationMessage {
            id: Uuid::new_v4().to_string(),
            role: "user".to_string(),
            content: prompt,
            images,
            reasoning_content: None,
            created_at: Utc::now(),
            tool_calls: None,
            tool_call_id: None,
            tool_name: None,
        };

        // Append to live conversation state and emit immediately so the user sees
        // their mid-turn message in chat right away.
        let updated_conv = {
            let mut convs = self.inner.conversations.write().await;
            if let Some(conv) = convs.get_mut(conversation_id) {
                conv.messages.push(user_msg.clone());
                conv.updated_at = Utc::now();
                Some(conv.clone())
            } else {
                None
            }
        };
        if let Some(conv) = updated_conv {
            let _ = self.inner.persist_conversation(&conv).await;
            self.inner.emit_conversation(&conv).await;
        }

        self.inner
            .steering_queues
            .lock()
            .await
            .entry(conversation_id.to_string())
            .or_default()
            .push(user_msg);

        let notifier = self.inner.steering_notifier(conversation_id).await;
        notifier.notify_waiters();
        Ok(true)
    }

    pub async fn cancel_agent_task(&self, task_id: &str) -> Result<AgentTask> {
        // Trigger cooperative cancellation first so any in-flight tool batch or
        // child subagent token stops immediately before starting another tool.
        if let Some(token) = self.inner.task_cancel_tokens.read().await.get(task_id).cloned() {
            token.cancel();
        }
        if let Some(abort_handle) = self.inner.task_handles.write().await.remove(task_id) {
            abort_handle.abort();
        }

        let conversation_id = self
            .inner
            .tasks
            .read()
            .await
            .get(task_id)
            .map(|t| t.conversation_id.clone());

        // Kill any child processes spawned by this task (and descendant subagent tasks)
        // so cancelling does not leave orphaned shells running.
        let mut task_ids_to_clean = vec![task_id.to_string()];
        if let Some(root_conv) = conversation_id.as_deref() {
            let descendant_convs = self.inner.descendant_conversations(root_conv).await;
            if !descendant_convs.is_empty() {
                let tasks = self.inner.tasks.read().await;
                for (tid, t) in tasks.iter() {
                    if descendant_convs.contains(&t.conversation_id) {
                        task_ids_to_clean.push(tid.clone());
                    }
                }
            }
        }
        for tid in &task_ids_to_clean {
            if let Some(token) = self.inner.task_cancel_tokens.write().await.remove(tid) {
                token.cancel();
            }
            self.inner.task_approval_timed_out.write().await.remove(tid);
            if let Some(pids) = self.inner.task_children.write().await.remove(tid) {
                for pid in pids {
                    #[cfg(unix)]
                    unsafe {
                        let _ = libc::kill(-(pid as i32), libc::SIGTERM);
                        let _ = libc::kill(pid as i32, libc::SIGTERM);
                    }
                    #[cfg(windows)]
                    {
                        let _ = std::process::Command::new("taskkill")
                            .args(["/F", "/T", "/PID", &pid.to_string()])
                            .output();
                    }
                }
            }
            self.inner
                .retire_pending_approvals(Some(tid), None, "cancelled")
                .await;
        }
        if let Some(cid) = conversation_id.as_deref() {
            self.inner
                .retire_pending_approvals(None, Some(cid), "cancelled")
                .await;
            self.inner.steering_queues.lock().await.remove(cid);
        }

        let cancelled_task = {
            let mut tasks = self.inner.tasks.write().await;
            let task = tasks
                .get_mut(task_id)
                .ok_or_else(|| anyhow::anyhow!("Task not found: {}", task_id))?;

            task.status = AgentTaskStatus::Cancelled;
            task.updated_at = Utc::now();
            task.clone()
        };

        // Append a visible stop acknowledgement to the conversation so the user
        // immediately sees that the stop registered.
        if let Some(cid) = conversation_id.as_deref() {
            self.inner.record_stop_acknowledgement(cid).await;
            self.inner.sync_conversation_telemetry(cid).await;
        }

        if let Some(handle) = self.inner.app_handle.read().await.as_ref() {
            let _ = handle.emit("agent-task-update", cancelled_task.clone());
        }

        Ok(cancelled_task)
    }

    /// Cancel all active (Pending/Running) tasks for a conversation and any
    /// descendant subagent conversations, retiring any pending approval cards.
    pub async fn cancel_conversation_tasks(&self, conversation_id: &str) -> Result<Vec<AgentTask>> {
        let mut target_convs = self.inner.descendant_conversations(conversation_id).await;
        target_convs.insert(conversation_id.to_string());

        let active_task_ids: Vec<String> = {
            let tasks = self.inner.tasks.read().await;
            tasks
                .values()
                .filter(|t| {
                    target_convs.contains(&t.conversation_id)
                        && matches!(t.status, AgentTaskStatus::Pending | AgentTaskStatus::Running)
                })
                .map(|t| t.id.clone())
                .collect()
        };

        let mut cancelled = Vec::new();
        for tid in active_task_ids {
            if let Ok(task) = self.cancel_agent_task(&tid).await {
                cancelled.push(task);
            }
        }
        // Defensively retire any stray pending approvals tied to this conversation.
        self.inner
            .retire_pending_approvals(None, Some(conversation_id), "cancelled")
            .await;

        Ok(cancelled)
    }

    pub async fn get_agent_status(&self, task_id: &str) -> Option<AgentTask> {
        self.inner.tasks.read().await.get(task_id).cloned()
    }

    pub async fn list_conversations(&self) -> Vec<Conversation> {
        let mut list: Vec<Conversation> =
            self.inner.conversations.read().await.values().cloned().collect();
        list.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        list
    }

    pub async fn create_conversation(
        &self,
        title: Option<String>,
        system_prompt: Option<String>,
        workspace_path: Option<String>,
    ) -> Result<Conversation> {
        self.create_or_update_conversation(None, title, system_prompt, workspace_path, None, None)
            .await
    }

    pub async fn create_or_update_conversation(
        &self,
        conversation_id: Option<String>,
        title: Option<String>,
        system_prompt: Option<String>,
        workspace_path: Option<String>,
        project_id: Option<String>,
        worktree_mode: Option<crate::config::WorktreeMode>,
    ) -> Result<Conversation> {
        if let Some(cid) = conversation_id {
            let mut conv_opt = None;
            {
                let mut convs = self.inner.conversations.write().await;
                if let Some(c) = convs.get_mut(&cid) {
                    if let Some(t) = title {
                        if !t.is_empty() {
                            c.title = t;
                        }
                    }
                    if let Some(sp) = system_prompt {
                        c.system_prompt = if sp.is_empty() { None } else { Some(sp) };
                    }
                    if let Some(ws) = workspace_path {
                        c.workspace_path = if ws.is_empty() { None } else { Some(ws) };
                    }
                    if let Some(pid) = project_id {
                        c.project_id = if pid.is_empty() { None } else { Some(pid) };
                    }
                    if let Some(wt) = worktree_mode {
                        c.worktree_mode = Some(wt);
                    }
                    c.updated_at = Utc::now();
                    conv_opt = Some(c.clone());
                }
            }
            if let Some(mut updated) = conv_opt {
                self.inner.ensure_project_worktrees(&mut updated).await;
                self.inner
                    .conversations
                    .write()
                    .await
                    .insert(updated.id.clone(), updated.clone());
                let _ = self.inner.persist_conversation(&updated).await;
                self.inner.emit_conversation(&updated).await;
                return Ok(updated);
            } else {
                return Err(anyhow::anyhow!("Conversation not found: {}", cid));
            }
        }

        let mut conversation = Conversation {
            id: Uuid::new_v4().to_string(),
            title: title.unwrap_or_else(|| "New Conversation".to_string()),
            messages: vec![],
            archived_messages: Vec::new(),
            created_at: Utc::now(),
            updated_at: Utc::now(),
            system_prompt,
            provider_id: None,
            model: None,
            workspace_path,
            project_id: project_id.filter(|s| !s.is_empty()),
            worktree_mode,
            worktree_paths: Vec::new(),
            files_changed: Vec::new(),
            subagents: Vec::new(),
            background_tasks: Vec::new(),
            acceptance_criteria: Vec::new(),
            compacted_summary: None,
            referenced_conversation_ids: Vec::new(),
            reasoning_effort: None,
        };

        self.inner.ensure_project_worktrees(&mut conversation).await;

        self.inner
            .conversations
            .write()
            .await
            .insert(conversation.id.clone(), conversation.clone());
        let _ = self.inner.persist_conversation(&conversation).await;
        self.inner.emit_conversation(&conversation).await;

        Ok(conversation)
    }

    pub async fn rename_conversation(
        &self,
        conversation_id: &str,
        title: &str,
    ) -> Result<Conversation> {
        let trimmed = title.trim();
        if trimmed.is_empty() {
            anyhow::bail!("Conversation title cannot be empty");
        }
        let updated = {
            let mut convs = self.inner.conversations.write().await;
            let Some(c) = convs.get_mut(conversation_id) else {
                anyhow::bail!("Conversation not found: {}", conversation_id);
            };
            c.title = trimmed.to_string();
            c.updated_at = Utc::now();
            c.clone()
        };
        let _ = self.inner.persist_conversation(&updated).await;
        self.inner.emit_conversation(&updated).await;
        Ok(updated)
    }

    pub async fn set_conversation_reasoning_effort(
        &self,
        conversation_id: &str,
        reasoning_effort: Option<String>,
    ) -> Result<Conversation> {
        let value = reasoning_effort
            .map(|v| v.trim().to_lowercase())
            .filter(|v| matches!(v.as_str(), "low" | "medium" | "high"));
        let updated = {
            let mut convs = self.inner.conversations.write().await;
            let Some(c) = convs.get_mut(conversation_id) else {
                anyhow::bail!("Conversation not found: {}", conversation_id);
            };
            c.reasoning_effort = value;
            c.updated_at = Utc::now();
            c.clone()
        };
        let _ = self.inner.persist_conversation(&updated).await;
        self.inner.emit_conversation(&updated).await;
        Ok(updated)
    }

    pub async fn move_conversation_to_project(
        &self,
        conversation_id: &str,
        project_id: Option<String>,
        workspace_path: Option<String>,
        worktree_mode: Option<crate::config::WorktreeMode>,
    ) -> Result<Conversation> {
        self.create_or_update_conversation(
            Some(conversation_id.to_string()),
            None,
            None,
            workspace_path,
            Some(project_id.unwrap_or_default()),
            worktree_mode,
        )
        .await
    }

    pub async fn delete_conversation(&self, conversation_id: &str) -> Result<()> {
        self.inner.conversations.write().await.remove(conversation_id);
        self.inner
            .active_mcp_tools
            .lock()
            .await
            .remove(conversation_id);
        if !AgentEngineInner::is_valid_conversation_id(conversation_id) {
            return Err(anyhow::anyhow!("Invalid conversation_id '{}'", conversation_id));
        }
        let dir = AgentEngineInner::brain_dir(conversation_id);
        if dir.exists() {
            let _ = tokio::fs::remove_dir_all(dir).await;
        }
        Ok(())
    }

    pub async fn get_conversation(&self, conversation_id: &str) -> Option<Conversation> {
        self.inner.conversations.read().await.get(conversation_id).cloned()
    }

    pub async fn send_message(&self, request: SendMessageRequest) -> Result<Conversation> {
        let _task = self
            .start_agent_task(StartAgentTaskRequest {
                retry: false,
                conversation_id: Some(request.conversation_id.clone()),
                prompt: request.content,
                images: request.images,
                system_prompt: None,
                provider_id: request.provider_id,
                model: request.model,
                workspace_path: request.workspace_path,
                project_id: request.project_id,
                worktree_mode: request.worktree_mode,
                referenced_conversations: request.referenced_conversations,
            })
            .await?;

        self.get_conversation(&request.conversation_id)
            .await
            .ok_or_else(|| anyhow::anyhow!("Conversation not found"))
    }

    pub async fn answer_question(&self, question_id: &str, answers: serde_json::Value) -> Result<()> {
        let tx = self.inner.pending_questions.lock().await.remove(question_id);
        if let Some(sender) = tx {
            let _ = sender.send(answers);
            Ok(())
        } else {
            Err(anyhow::anyhow!("Question not found or already answered"))
        }
    }

    pub async fn approve_command(
        &self,
        approval_id: &str,
        approved: bool,
        always_allow_pattern: Option<String>,
    ) -> Result<()> {
        if approved {
            if let Some(pattern) = always_allow_pattern
                .as_deref()
                .map(str::trim)
                .filter(|p| !p.is_empty() && !has_unquoted_shell_operators(p))
            {
                let pat = pattern.to_string();
                let _ = self
                    .inner
                    .config
                    .update(|cfg| {
                        let already = cfg
                            .agent
                            .command_allowlist
                            .iter()
                            .any(|existing| existing.trim().eq_ignore_ascii_case(&pat));
                        if !already {
                            cfg.agent.command_allowlist.push(pat.clone());
                        }
                    })
                    .await;
            }
        }

        let entry = self.inner.pending_approvals.lock().await.remove(approval_id);
        if let Some(entry) = entry {
            let reason = if approved { "approved" } else { "denied" };
            let _ = entry.tx.send(approved);
            self.inner
                .emit_approval_resolved(approval_id, &entry.conversation_id, reason)
                .await;
        } else {
            // Idempotent: if the approval already timed out or was cancelled,
            // emit a retirement event so any lingering UI card clears cleanly
            // without surfacing an error.
            self.inner
                .emit_approval_resolved(approval_id, "", "expired")
                .await;
        }
        Ok(())
    }

    pub async fn list_artifacts(
        &self,
        conversation_id: &str,
        include_trash: Option<bool>,
    ) -> Result<Vec<ArtifactInfo>> {
        if !AgentEngineInner::is_valid_conversation_id(conversation_id) {
            return Err(anyhow::anyhow!("Invalid conversation_id '{}'", conversation_id));
        }
        let include_trash = include_trash.unwrap_or(false);
        let dir = AgentEngineInner::brain_dir(conversation_id);
        let mut out = Vec::new();
        let mut seen_names = std::collections::HashSet::new();

        if dir.exists() {
            let mut entries = tokio::fs::read_dir(&dir).await?;
            while let Ok(Some(entry)) = entries.next_entry().await {
                let path = entry.path();
                if path.is_file() {
                    let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
                    if name == "metadata.json" || name == "transcript.jsonl" {
                        continue;
                    }
                    if path.parent().and_then(|p| p.file_name()).map_or(false, |f| f == "uploads") {
                        continue;
                    }
                    if let Ok(meta) = entry.metadata().await {
                        let modified: DateTime<Utc> = meta
                            .modified()
                            .unwrap_or(std::time::SystemTime::UNIX_EPOCH)
                            .into();
                        seen_names.insert(name.clone());
                        let summary = Self::artifact_summary(&path).await.unwrap_or_default();
                        let kind = Self::artifact_kind(&path, &name);
                        let language = Self::artifact_language(&path);
                        out.push(ArtifactInfo {
                            name,
                            path: path.to_string_lossy().to_string(),
                            size: meta.len(),
                            updated_at: modified.to_rfc3339(),
                            summary,
                            kind,
                            language,
                            is_upload: false,
                            is_trashed: path
                                .parent()
                                .and_then(|p| p.file_name())
                                .map_or(false, |f| f == "_trash"),
                        });
                    }
                } else if path.is_dir() && include_trash {
                    // Recurse into _trash/ when trash view is requested.
                    if path.file_name().map_or(false, |f| f == "_trash") {
                        let mut trash_entries = tokio::fs::read_dir(&path).await?;
                        while let Ok(Some(tentry)) = trash_entries.next_entry().await {
                            let tpath = tentry.path();
                            if tpath.is_file() {
                                let name = tpath
                                    .file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .to_string();
                                if name == "metadata.json" || name == "transcript.jsonl" {
                                    continue;
                                }
                                if let Ok(meta) = tentry.metadata().await {
                                    let modified: DateTime<Utc> = meta
                                        .modified()
                                        .unwrap_or(std::time::SystemTime::UNIX_EPOCH)
                                        .into();
                                    seen_names.insert(name.clone());
                                    let summary =
                                        Self::artifact_summary(&tpath).await.unwrap_or_default();
                                    let kind = Self::artifact_kind(&tpath, &name);
                                    let language = Self::artifact_language(&tpath);
                                    out.push(ArtifactInfo {
                                        name,
                                        path: tpath.to_string_lossy().to_string(),
                                        size: meta.len(),
                                        updated_at: modified.to_rfc3339(),
                                        summary,
                                        kind,
                                        language,
                                        is_upload: false,
                                        is_trashed: true,
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }

        // Also surface plan.md / task.md / walkthrough.md from the conversation's workspace
        // when they were written directly to the project folder.
        let ws_path = self
            .inner
            .conversations
            .read()
            .await
            .get(conversation_id)
            .and_then(|c| c.workspace_path.clone());
        if let Some(ws) = ws_path {
            let ws_dir = PathBuf::from(ws);
            for fname in ["plan.md", "task.md", "walkthrough.md"] {
                let candidate = ws_dir.join(fname);
                if candidate.is_file() {
                    if let Ok(meta) = tokio::fs::metadata(&candidate).await {
                        let modified: DateTime<Utc> = meta
                            .modified()
                            .unwrap_or(std::time::SystemTime::UNIX_EPOCH)
                            .into();
                        let updated_at = modified.to_rfc3339();
                        if let Some(existing) = out.iter_mut().find(|a| a.name == fname) {
                            if updated_at > existing.updated_at {
                                existing.path = candidate.to_string_lossy().to_string();
                                existing.size = meta.len();
                                existing.updated_at = updated_at;
                            }
                        } else {
                            seen_names.insert(fname.to_string());
                            let summary = Self::artifact_summary(&candidate).await.unwrap_or_default();
                            let kind = Self::artifact_kind(&candidate, fname);
                            let language = Self::artifact_language(&candidate);
                            out.push(ArtifactInfo {
                                name: fname.to_string(),
                                path: candidate.to_string_lossy().to_string(),
                                size: meta.len(),
                                updated_at,
                                summary,
                                kind,
                                language,
                                is_upload: false,
                                is_trashed: false,
                            });
                        }
                    }
                }
            }
        }

        out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        Ok(out)
    }

    /// Read the first 200 chars of a text file and strip leading markdown
    /// heading/list markers for a short summary.
    async fn artifact_summary(path: &Path) -> Result<String> {
        let bytes = match tokio::fs::read(path).await {
            Ok(b) => b,
            Err(_) => return Ok(String::new()),
        };
        let limit = bytes.len().min(400);
        let text = String::from_utf8_lossy(&bytes[..limit]);
        let first_line = text.lines().next().unwrap_or("");
        let stripped = first_line
            .trim_start_matches(|c: char| c == '#' || c == ' ' || c == '-' || c == '*')
            .trim()
            .to_string();
        Ok(stripped.chars().take(200).collect())
    }

    /// Classify an artifact by extension and name.
    fn artifact_kind(path: &Path, name: &str) -> String {
        let lower = name.to_lowercase();
        if lower.ends_with(".md") {
            return "markdown".to_string();
        }
        if lower.ends_with(".html") || lower.ends_with(".htm") {
            return "html-widget".to_string();
        }
        if lower.ends_with(".png")
            || lower.ends_with(".jpg")
            || lower.ends_with(".jpeg")
            || lower.ends_with(".gif")
            || lower.ends_with(".webp")
            || lower.ends_with(".svg")
        {
            return "image".to_string();
        }
        if lower.ends_with(".pdf") {
            return "pdf".to_string();
        }
        if Self::artifact_language(path).is_some() {
            return "code".to_string();
        }
        if lower.ends_with(".json")
            || lower.ends_with(".toml")
            || lower.ends_with(".yaml")
            || lower.ends_with(".yml")
            || lower.ends_with(".txt")
            || lower.ends_with(".log")
        {
            return "code".to_string();
        }
        "other".to_string()
    }

    /// Detect a programming language from file extension for syntax highlighting.
    fn artifact_language(path: &Path) -> Option<String> {
        let ext = path.extension()?.to_string_lossy().to_lowercase();
        match ext.as_str() {
            "rs" => Some("rust".to_string()),
            "ts" => Some("ts".to_string()),
            "tsx" => Some("tsx".to_string()),
            "js" => Some("js".to_string()),
            "jsx" => Some("jsx".to_string()),
            "py" => Some("python".to_string()),
            "go" => Some("go".to_string()),
            "java" => Some("java".to_string()),
            "c" => Some("c".to_string()),
            "cpp" => Some("cpp".to_string()),
            "h" => Some("c".to_string()),
            "cs" => Some("csharp".to_string()),
            "rb" => Some("ruby".to_string()),
            "php" => Some("php".to_string()),
            "swift" => Some("swift".to_string()),
            "kt" => Some("kotlin".to_string()),
            "scala" => Some("scala".to_string()),
            "sh" => Some("bash".to_string()),
            "sql" => Some("sql".to_string()),
            "html" => Some("html".to_string()),
            "css" => Some("css".to_string()),
            "json" => Some("json".to_string()),
            "toml" => Some("toml".to_string()),
            "yaml" => Some("yaml".to_string()),
            "yml" => Some("yaml".to_string()),
            "md" => Some("markdown".to_string()),
            "txt" => Some("plaintext".to_string()),
            _ => None,
        }
    }

    /// Move an artifact into `brain/<conv>/_trash/<timestamp>_<name>` with a
    /// `.trashinfo` JSON sidecar recording the original path for restore.
    pub async fn move_artifact_to_trash(
        &self,
        conversation_id: &str,
        artifact_path: &str,
    ) -> Result<String> {
        let src = PathBuf::from(artifact_path);
        let brain_dir = AgentEngineInner::brain_dir(conversation_id);
        if !src.exists() {
            return Err(anyhow::anyhow!("Artifact not found: {}", artifact_path));
        }
        let name = src
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let trash_dir = brain_dir.join("_trash");
        tokio::fs::create_dir_all(&trash_dir).await?;
        let ts = Utc::now().format("%Y%m%d%H%M%S").to_string();
        let dest = trash_dir.join(format!("{ts}_{name}"));
        tokio::fs::rename(&src, &dest).await?;
        let trashinfo = serde_json::json!({
            "original_path": artifact_path,
            "trashed_at": Utc::now().to_rfc3339(),
        });
        let trashinfo_path = dest.with_extension("trashinfo");
        let _ = tokio::fs::write(&trashinfo_path, serde_json::to_string(&trashinfo)?).await;
        Ok(dest.to_string_lossy().to_string())
    }

    /// Restore a trashed artifact to its original path recorded in the
    /// `.trashinfo` sidecar. The restored path is validated against the
    /// conversation brain directory so an attacker-writable sidecar cannot
    /// redirect the restore to an arbitrary filesystem path.
    pub async fn restore_artifact(&self, conversation_id: &str, trash_path: &str) -> Result<String> {
        let src = PathBuf::from(trash_path);
        if !src.exists() {
            return Err(anyhow::anyhow!("Trashed artifact not found: {}", trash_path));
        }
        let trashinfo_path = src.with_extension("trashinfo");
        let original_path = if let Ok(content) = tokio::fs::read_to_string(&trashinfo_path).await {
            if let Ok(info) = serde_json::from_str::<serde_json::Value>(&content) {
                info.get("original_path")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| {
                        src.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .trim_start_matches(|c: char| c.is_ascii_digit() || c == '_')
                            .to_string()
                    })
            } else {
                String::new()
            }
        } else {
            String::new()
        };
        let brain_dir = AgentEngineInner::brain_dir(conversation_id);
        if !path_is_within_root(trash_path, &brain_dir.join("_trash").to_string_lossy()) {
            return Err(anyhow::anyhow!("Not a trashed artifact of this conversation: {}", trash_path));
        }
        let dest = if !original_path.is_empty() {
            let candidate = PathBuf::from(&original_path);
            let resolved = if candidate.is_absolute() {
                candidate
            } else {
                brain_dir.join(&candidate)
            };
            if !path_is_within_root(&resolved.to_string_lossy(), &brain_dir.to_string_lossy()) {
                return Err(anyhow::anyhow!(
                    "Restore target escapes the conversation brain directory: {}",
                    original_path
                ));
            }
            resolved
        } else {
            brain_dir.join(
                src.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .trim_start_matches(|c: char| c.is_ascii_digit() || c == '_'),
            )
        };
        if let Some(parent) = dest.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        tokio::fs::rename(&src, &dest).await?;
        let _ = tokio::fs::remove_file(&trashinfo_path).await;
        Ok(dest.to_string_lossy().to_string())
    }

    /// Move (or copy when `keep_copy` is true) an artifact from
    /// `brain/<conv>/` into `workspace_root/<relative_dest>`.
    /// Validates both source (inside conversation brain dir) and destination
    /// (strictly inside `workspace_root`, no traversal), refuses silent
    /// overwrites unless `overwrite` is true, and handles cross-volume moves.
    pub async fn move_artifact_to_workspace(
        &self,
        conversation_id: &str,
        artifact_path: &str,
        workspace_root: &str,
        relative_dest: &str,
        keep_copy: bool,
        overwrite: bool,
    ) -> Result<String> {
        let src = PathBuf::from(artifact_path);
        if !src.is_file() {
            return Err(anyhow::anyhow!("Artifact not found: {}", artifact_path));
        }
        let brain_dir = AgentEngineInner::brain_dir(conversation_id);
        if !path_is_within_root(artifact_path, &brain_dir.to_string_lossy()) {
            return Err(anyhow::anyhow!(
                "Source path is outside this conversation's artifact directory: {}",
                artifact_path
            ));
        }

        let ws_root = PathBuf::from(workspace_root.trim());
        if workspace_root.trim().is_empty() || !ws_root.is_dir() {
            return Err(anyhow::anyhow!(
                "Workspace directory does not exist: {}",
                workspace_root
            ));
        }

        let trimmed_rel = relative_dest.trim().trim_start_matches(['/', '\\']);
        if trimmed_rel.is_empty() {
            return Err(anyhow::anyhow!("Destination path cannot be empty."));
        }
        let rel_path = Path::new(trimmed_rel);
        for comp in rel_path.components() {
            match comp {
                std::path::Component::Normal(_) | std::path::Component::CurDir => {}
                std::path::Component::ParentDir
                | std::path::Component::RootDir
                | std::path::Component::Prefix(_) => {
                    return Err(anyhow::anyhow!(
                        "Destination path must stay within the workspace (invalid path: {})",
                        relative_dest
                    ));
                }
            }
        }

        let dest = ws_root.join(rel_path);
        if !path_is_within_root(&dest.to_string_lossy(), &ws_root.to_string_lossy()) {
            return Err(anyhow::anyhow!(
                "Destination escapes workspace root: {}",
                relative_dest
            ));
        }
        if dest.is_dir() {
            return Err(anyhow::anyhow!(
                "Destination is a directory, provide a file name: {}",
                dest.display()
            ));
        }
        if dest.exists() && !overwrite {
            return Err(anyhow::anyhow!(
                "Destination already exists: {}",
                dest.display()
            ));
        }

        if let Some(parent) = dest.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }

        if keep_copy {
            tokio::fs::copy(&src, &dest).await?;
        } else {
            crate::fs::move_path(crate::fs::MovePathRequest {
                source: src.to_string_lossy().to_string(),
                destination: dest.to_string_lossy().to_string(),
            })
            .await?;
        }

        Ok(dest.to_string_lossy().to_string())
    }

    /// Delete every file in `brain/<conv>/_trash/`. Returns the count removed.
    pub async fn empty_trash(&self, conversation_id: &str) -> Result<usize> {
        let trash_dir = AgentEngineInner::brain_dir(conversation_id).join("_trash");
        let mut removed = 0usize;
        if trash_dir.is_dir() {
            let mut entries = tokio::fs::read_dir(&trash_dir).await?;
            while let Ok(Some(entry)) = entries.next_entry().await {
                let path = entry.path();
                if path.is_file() {
                    let _ = tokio::fs::remove_file(&path).await;
                    removed += 1;
                }
            }
        }
        Ok(removed)
    }

    /// Save a base64-encoded upload to `brain/<conv>/uploads/<sanitized_filename>`.
    pub async fn save_upload_to_brain(
        &self,
        conversation_id: &str,
        filename: &str,
        base64_data: &str,
    ) -> Result<ArtifactInfo> {
        let brain_dir = AgentEngineInner::brain_dir(conversation_id);
        let uploads_dir = brain_dir.join("uploads");
        tokio::fs::create_dir_all(&uploads_dir).await?;
        let safe = filename
            .split('/')
            .last()
            .unwrap_or(filename)
            .split('\\')
            .last()
            .unwrap_or(filename)
            .to_string();
        let dest = uploads_dir.join(&safe);
        let bytes = base64::decode(base64_data).map_err(|e| anyhow::anyhow!("bad base64: {}", e))?;
        tokio::fs::write(&dest, &bytes).await?;
        let meta = tokio::fs::metadata(&dest).await?;
        let modified: DateTime<Utc> = meta
            .modified()
            .unwrap_or(std::time::SystemTime::UNIX_EPOCH)
            .into();
        let summary = Self::artifact_summary(&dest).await.unwrap_or_default();
        let kind = Self::artifact_kind(&dest, &safe);
        let language = Self::artifact_language(&dest);
        Ok(ArtifactInfo {
            name: safe,
            path: dest.to_string_lossy().to_string(),
            size: meta.len(),
            updated_at: modified.to_rfc3339(),
            summary,
            kind,
            language,
            is_upload: true,
            is_trashed: false,
        })
    }

    /// Export tool definitions for the local MCP Host Server without duplicating schemas.
    pub async fn mcp_exported_tool_definitions(&self) -> Vec<crate::llm::ToolDefinition> {
        self.inner.build_tool_definitions(true, false).await
    }

    /// Resolve an active visible conversation (or create a dedicated "External MCP"
    /// conversation) so tabs and Co-pilot approvals triggered by external MCP clients
    /// surface directly in the user's UI.
    pub async fn ensure_mcp_conversation_context(&self) -> (String, Option<String>) {
        if let Some(focused) = self.inner.terminal_manager.focused_conversation_id().await {
            if let Some(conv) = self.get_conversation(&focused).await {
                return (conv.id, conv.workspace_path);
            }
        }
        {
            let convs = self.inner.conversations.read().await;
            let parents = self.inner.conversation_parents.read().await;
            if let Some(latest) = convs
                .values()
                .filter(|c| !parents.contains_key(&c.id))
                .max_by_key(|c| c.updated_at)
            {
                return (latest.id.clone(), latest.workspace_path.clone());
            }
        }
        let ws = self.inner.config.get_workspace_config().await;
        let ws_path = ws
            .active_project_id
            .as_deref()
            .and_then(|pid| ws.projects.iter().find(|p| p.id == pid))
            .and_then(|p| p.folders.first().map(|f| f.path.clone()))
            .or_else(|| ws.default_path.clone());
        match self
            .create_or_update_conversation(
                None,
                Some("External MCP".to_string()),
                None,
                ws_path.clone(),
                ws.active_project_id.clone(),
                None,
            )
            .await
        {
            Ok(conv) => (conv.id, conv.workspace_path),
            Err(_) => ("mcp-external".to_string(), ws_path),
        }
    }

    /// Execute a single tool call on behalf of an external MCP client under an
    /// `mcp-call-*` task ID so Co-pilot approvals carry the `[External MCP]` label.
    pub async fn execute_external_mcp_tool(
        &self,
        conversation_id: &str,
        workspace_path: Option<&str>,
        name: &str,
        args: serde_json::Value,
    ) -> String {
        let task_id = format!("mcp-call-{}", Uuid::new_v4().simple());
        self.inner
            .execute_tool(conversation_id, &task_id, workspace_path, name, args, true, false)
            .await
    }

    pub fn start_scheduler(&self) {
        let engine = AgentEngine {
            inner: self.inner.clone(),
        };
        tokio::spawn(async move {
            restore_scheduled_one_shots(&engine).await;
            let mut last_fired: HashMap<String, String> = HashMap::new();
            let mut ticker = tokio::time::interval(std::time::Duration::from_secs(30));
            let mut janitor_ticker = tokio::time::interval(std::time::Duration::from_secs(3600));
            loop {
                tokio::select! {
                    _ = ticker.tick() => {
                        let cfg = engine.inner.config.get().await;
                        if cfg.workspace.scheduled_tasks.is_empty() {
                            continue;
                        }
                        let now = chrono::Local::now();
                        let minute_key = now.format("%Y-%m-%dT%H:%M").to_string();
                        for task in cfg.workspace.scheduled_tasks {
                            if !task.enabled {
                                continue;
                            }
                            let Some(expr) = task.cron_expression.as_deref() else {
                                continue;
                            };
                            if last_fired.get(&task.id).map(|k| k.as_str()) == Some(minute_key.as_str()) {
                                continue;
                            }
                            if cron_matches(expr, &now) {
                                last_fired.insert(task.id.clone(), minute_key.clone());
                                let eng = engine.clone();
                                let task_clone = task.clone();
                                tokio::spawn(async move {
                                    if let Err(error) = eng
                                        .execute_scheduled_task(&task_clone, "[Scheduled Cron Task]")
                                        .await
                                    {
                                        tracing::error!(
                                            task_id = %task_clone.id,
                                            error = %error,
                                            "Scheduled cron task failed to start"
                                        );
                                    }
                                });
                            }
                        }
                    }
                    _ = janitor_ticker.tick() => {
                        let eng = engine.clone();
                        tokio::spawn(async move {
                            if let Err(error) = eng.run_janitor().await {
                                tracing::error!(error = %error, "brain dir janitor failed");
                            }
                        });
                    }
                }
            }
        });
    }

    /// Janitor: if `brain/<conv>/` exceeds `max_brain_dir_mb`, delete oldest
    /// files in `_trash/` first, then oldest uploads, until under quota.
    pub async fn run_janitor(&self) -> Result<()> {
        let cfg = self.inner.config.get().await;
        let max_bytes = (cfg.workspace.max_brain_dir_mb as u128) * 1024 * 1024;
        let root = AgentEngineInner::brain_root();
        if !root.is_dir() {
            return Ok(());
        }
        let mut conv_dirs = Vec::new();
        let mut entries = tokio::fs::read_dir(&root).await?;
        while let Ok(Some(entry)) = entries.next_entry().await {
            if entry.path().is_dir() {
                conv_dirs.push(entry.path());
            }
        }
        for conv_dir in conv_dirs {
            let size = Self::dir_size(&conv_dir).await?;
            if size as u128 <= max_bytes {
                continue;
            }
            let mut over = (size as u128) - max_bytes;
            // Delete oldest trashed files first.
            let trash_dir = conv_dir.join("_trash");
            let mut trashed: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
            if trash_dir.is_dir() {
                let mut tentries = tokio::fs::read_dir(&trash_dir).await?;
                while let Ok(Some(tentry)) = tentries.next_entry().await {
                    let path = tentry.path();
                    if path.is_file() {
                        if let Ok(meta) = tentry.metadata().await {
                            if let Ok(mtime) = meta.modified() {
                                trashed.push((mtime, path));
                            }
                        }
                    }
                }
            }
            trashed.sort_by_key(|(t, _)| *t);
            for (_, path) in trashed {
                if over == 0 {
                    break;
                }
                let sz = tokio::fs::metadata(&path).await.map(|m| m.len()).unwrap_or(0) as u128;
                let _ = tokio::fs::remove_file(&path).await;
                over = over.saturating_sub(sz);
            }
            // Then oldest uploads.
            let uploads_dir = conv_dir.join("uploads");
            let mut uploads: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
            if uploads_dir.is_dir() {
                let mut uentries = tokio::fs::read_dir(&uploads_dir).await?;
                while let Ok(Some(uentry)) = uentries.next_entry().await {
                    let path = uentry.path();
                    if path.is_file() {
                        if let Ok(meta) = uentry.metadata().await {
                            if let Ok(mtime) = meta.modified() {
                                uploads.push((mtime, path));
                            }
                        }
                    }
                }
            }
            uploads.sort_by_key(|(t, _)| *t);
            for (_, path) in uploads {
                if over == 0 {
                    break;
                }
                let sz = tokio::fs::metadata(&path).await.map(|m| m.len()).unwrap_or(0) as u128;
                let _ = tokio::fs::remove_file(&path).await;
                over = over.saturating_sub(sz);
            }
        }
        Ok(())
    }

    async fn dir_size(dir: &std::path::Path) -> Result<u128> {
        let mut total = 0u128;
        let mut stack = vec![dir.to_path_buf()];
        while let Some(current) = stack.pop() {
            if let Ok(mut entries) = tokio::fs::read_dir(&current).await {
                while let Ok(Some(entry)) = entries.next_entry().await {
                    let path = entry.path();
                    if path.is_dir() {
                        stack.push(path);
                    } else if let Ok(meta) = tokio::fs::metadata(&path).await {
                        total += meta.len() as u128;
                    }
                }
            }
        }
        Ok(total)
    }

    pub fn execute_scheduled_task<'a>(
        &'a self,
        task: &'a crate::config::ScheduledTaskConfig,
        prefix: &'a str,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<String>> + Send + 'a>> {
        Box::pin(async move {
            let reuse_conv_id = match task.conversation_id.as_deref() {
                Some(cid) if self.inner.conversations.read().await.contains_key(cid) => {
                    let busy = self.inner.tasks.read().await.values().any(|t| {
                        t.conversation_id == cid
                            && matches!(
                                t.status,
                                AgentTaskStatus::Pending | AgentTaskStatus::Running
                            )
                    });
                    if busy { None } else { Some(cid.to_string()) }
                }
                _ => None,
            };

            let formatted_prompt = match task.skill.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(skill) => format!("/{} {} {}", skill, prefix, task.prompt),
                None => format!("{} {}", prefix, task.prompt),
            };

            let started = self
                .start_agent_task(StartAgentTaskRequest {
                    retry: false,
                    conversation_id: reuse_conv_id.clone(),
                    prompt: formatted_prompt,
                    images: vec![],
                    system_prompt: None,
                    provider_id: None,
                    model: task.model.clone().filter(|m| !m.trim().is_empty()),
                    workspace_path: None,
                    project_id: task.project_id.clone(),
                    worktree_mode: None,
                    referenced_conversations: Vec::new(),
                })
                .await?;

            if reuse_conv_id.is_none() {
                if let Some(origin) = task.conversation_id.clone() {
                    self.inner
                        .conversation_parents
                        .write()
                        .await
                        .insert(started.conversation_id.clone(), origin);
                }
            }

            let run_at = Utc::now().to_rfc3339();
            let task_id = task.id.clone();
            let conv_id = started.conversation_id.clone();
            if let Err(error) = self
                .inner
                .config
                .update(|config| {
                    if let Some(entry) = config
                        .workspace
                        .scheduled_tasks
                        .iter_mut()
                        .find(|t| t.id == task_id)
                    {
                        entry.last_run_at = Some(run_at.clone());
                        entry.last_run_conversation_id = Some(conv_id.clone());
                    }
                })
                .await
            {
                tracing::warn!(
                    task_id = %task.id,
                    error = %error,
                    "Failed to persist scheduled task last_run metadata"
                );
            } else if let Some(handle) = self.inner.app_handle.read().await.as_ref() {
                let _ = handle.emit(
                    "scheduled-task-updated",
                    serde_json::json!({
                        "task_id": task.id,
                        "last_run_at": run_at,
                        "last_run_conversation_id": started.conversation_id,
                    }),
                );
            }

            Ok(started.conversation_id)
        })
    }
}

fn spawn_delayed_agent_task(
    inner: AgentEngineInner,
    secs: u64,
    conversation_id: Option<String>,
    project_id: Option<String>,
    prompt: String,
    task_id: String,
) {
    let engine_clone = AgentEngine { inner };
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(secs.max(1))).await;
        let fired_at = Utc::now().to_rfc3339();
        let mut task_fired = false;
        if let Err(error) = engine_clone
            .inner
            .config
            .update(|config| {
                task_fired = mark_one_shot_task_fired(config, &task_id, &fired_at);
            })
            .await
        {
            tracing::error!(
                task_id = %task_id,
                error = %error,
                "Failed to persist scheduled task firing"
            );
        }
        if task_fired {
            if let Some(handle) = engine_clone.inner.app_handle.read().await.as_ref() {
                if let Err(error) = handle.emit(
                    "scheduled-task-updated",
                    serde_json::json!({ "task_id": task_id, "fired_at": fired_at }),
                ) {
                    tracing::warn!(
                        task_id = %task_id,
                        error = %error,
                        "Failed to notify the UI about a fired scheduled task"
                    );
                }
            }
        }
        if !task_fired {
            return;
        }
        if let Err(error) = engine_clone
            .start_agent_task(StartAgentTaskRequest {
                retry: false,
                conversation_id,
                prompt: format!("[Scheduled Timer Fired] {}", prompt),
                images: vec![],
                system_prompt: None,
                provider_id: None,
                model: None,
                workspace_path: None,
                project_id,
                worktree_mode: None,
                referenced_conversations: Vec::new(),
            })
            .await
        {
            tracing::error!(
                task_id = %task_id,
                error = %error,
                "Scheduled one-shot task failed to start"
            );
        }
    });
}

fn mark_one_shot_task_fired(
    config: &mut crate::config::AppConfig,
    task_id: &str,
    fired_at: &str,
) -> bool {
    let Some(task) = config
        .workspace
        .scheduled_tasks
        .iter_mut()
        .find(|task| task.id == task_id)
    else {
        return false;
    };
    if !task.enabled
        || task.cron_expression.is_some()
        || task.duration_seconds.is_none()
        || task.fired_at.is_some()
        || task.expired_at.is_some()
    {
        return false;
    }

    task.enabled = false;
    task.fired_at = Some(fired_at.to_string());
    true
}

fn mark_one_shot_task_expired(
    task: &mut crate::config::ScheduledTaskConfig,
    expired_at: &str,
) -> bool {
    if !task.enabled
        || task.cron_expression.is_some()
        || task.duration_seconds.is_none()
        || task.conversation_id.is_some()
        || task.fired_at.is_some()
        || task.expired_at.is_some()
    {
        return false;
    }

    task.enabled = false;
    task.expired_at = Some(expired_at.to_string());
    true
}

#[derive(Debug, PartialEq, Eq)]
enum ScheduledTaskRestorePlan {
    Resume { delay_seconds: u64 },
    Expire,
}

fn scheduled_task_restore_plan(
    task: &crate::config::ScheduledTaskConfig,
    now: &DateTime<Utc>,
) -> std::result::Result<Option<ScheduledTaskRestorePlan>, String> {
    if !task.enabled
        || task.cron_expression.is_some()
        || task.duration_seconds.is_none()
        || task.fired_at.is_some()
        || task.expired_at.is_some()
    {
        return Ok(None);
    }

    let Some(duration_seconds) = task.duration_seconds else {
        return Ok(None);
    };
    let created_at = DateTime::parse_from_rfc3339(&task.created_at)
        .map_err(|error| error.to_string())?
        .with_timezone(&Utc);
    let duration = chrono::Duration::from_std(std::time::Duration::from_secs(duration_seconds))
        .map_err(|error| error.to_string())?;
    let deadline = created_at
        .checked_add_signed(duration)
        .ok_or_else(|| "Scheduled task deadline is out of range".to_string())?;

    if task.conversation_id.is_none() && deadline <= now.clone() {
        return Ok(Some(ScheduledTaskRestorePlan::Expire));
    }

    let remaining = deadline
        .signed_duration_since(now.clone())
        .to_std()
        .unwrap_or_else(|_| std::time::Duration::from_secs(1));
    let delay_seconds = remaining
        .as_secs()
        .saturating_add(u64::from(remaining.subsec_nanos() > 0))
        .max(1);
    Ok(Some(ScheduledTaskRestorePlan::Resume { delay_seconds }))
}

async fn restore_scheduled_one_shots(engine: &AgentEngine) {
    let config = engine.inner.config.get().await;
    let now = Utc::now();
    let mut overdue_legacy_ids = Vec::new();
    let mut timers = Vec::new();

    for task in config.workspace.scheduled_tasks {
        match scheduled_task_restore_plan(&task, &now) {
            Ok(Some(ScheduledTaskRestorePlan::Resume { delay_seconds })) => {
                timers.push((task, delay_seconds));
            }
            Ok(Some(ScheduledTaskRestorePlan::Expire)) => overdue_legacy_ids.push(task.id),
            Ok(None) => {}
            Err(error) => {
                tracing::warn!(
                    task_id = %task.id,
                    error = %error,
                    "Cannot restore scheduled task"
                );
            }
        }
    }

    if !overdue_legacy_ids.is_empty() {
        let expired_at = now.to_rfc3339();
        let mut updated_ids = Vec::new();
        let ids = overdue_legacy_ids.clone();
        if let Err(error) = engine
            .inner
            .config
            .update(|config| {
                for task in &mut config.workspace.scheduled_tasks {
                    if ids.iter().any(|id| id == &task.id)
                        && mark_one_shot_task_expired(task, &expired_at)
                    {
                        updated_ids.push(task.id.clone());
                    }
                }
            })
            .await
        {
            tracing::error!(
                error = %error,
                "Failed to persist expiration of legacy scheduled tasks"
            );
        }
        if !updated_ids.is_empty() {
            if let Some(handle) = engine.inner.app_handle.read().await.as_ref() {
                if let Err(error) = handle.emit(
                    "scheduled-task-updated",
                    serde_json::json!({
                        "task_ids": updated_ids,
                        "expired_at": expired_at,
                    }),
                ) {
                    tracing::warn!(
                        error = %error,
                        "Failed to notify the UI about expired scheduled tasks"
                    );
                }
            }
        }
    }

    for (task, seconds) in timers {
        spawn_delayed_agent_task(
            engine.inner.clone(),
            seconds,
            task.conversation_id,
            task.project_id,
            task.prompt,
            task.id,
        );
    }
}

/// Maximum bytes kept in a single background command's in-memory output buffer.
const BG_OUTPUT_MAX_BYTES: usize = 1024 * 1024;

fn drain_front_to_cap(buf: &mut String, max_bytes: usize) {
    if buf.len() > max_bytes {
        let mut drain_to = buf.len() - max_bytes;
        while drain_to < buf.len() && !buf.is_char_boundary(drain_to) {
            drain_to += 1;
        }
        buf.drain(..drain_to);
    }
}

/// Append `line` + `'\n'` to `buf`, draining oldest bytes from the front on a
/// UTF-8 character boundary if `buf` exceeds `max_bytes`.
fn append_capped_output(buf: &mut String, line: &str, max_bytes: usize) {
    buf.push_str(line);
    buf.push('\n');
    drain_front_to_cap(buf, max_bytes);
}

/// Spawn a task that reads `pipe` in 4096-byte chunks without splitting UTF-8
/// code points or injecting newlines, stopping once `BG_OUTPUT_MAX_BYTES` is read.
fn spawn_capped_pipe_reader<R: tokio::io::AsyncRead + Unpin + Send + 'static>(
    mut pipe: R,
    buf: Arc<Mutex<String>>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        use tokio::io::AsyncReadExt;
        let mut chunk = [0u8; 4096];
        let mut pending = Vec::new();
        let mut total_read = 0usize;
        while total_read < BG_OUTPUT_MAX_BYTES {
            match pipe.read(&mut chunk).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    total_read = total_read.saturating_add(n);
                    pending.extend_from_slice(&chunk[..n]);
                    if let Some(text) = crate::terminal::decode_utf8_boundary(&mut pending) {
                        let mut g = buf.lock().await;
                        g.push_str(&text);
                        drain_front_to_cap(&mut g, BG_OUTPUT_MAX_BYTES);
                    }
                }
            }
        }
        if !pending.is_empty() {
            let tail = String::from_utf8_lossy(&pending);
            let mut g = buf.lock().await;
            g.push_str(&tail);
            drain_front_to_cap(&mut g, BG_OUTPUT_MAX_BYTES);
        }
    })
}

/// Removes a pending approval/question entry if the waiting future is dropped
/// (e.g. when a task is aborted) before a response arrives.
struct PendingEntryGuard<T> {
    map: Arc<Mutex<HashMap<String, oneshot::Sender<T>>>>,
    id: String,
}

impl<T> PendingEntryGuard<T> {
    fn new(map: Arc<Mutex<HashMap<String, oneshot::Sender<T>>>>, id: String) -> Self {
        Self { map, id }
    }
}

impl<T> Drop for PendingEntryGuard<T> {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.map.try_lock() {
            guard.remove(&self.id);
        }
    }
}

/// Removes a pending approval entry and emits a retirement event if the waiting
/// future is dropped (e.g. via task abort) before explicit resolution.
struct ApprovalGuard {
    map: Arc<Mutex<HashMap<String, PendingApprovalEntry>>>,
    app_handle: Arc<RwLock<Option<tauri::AppHandle>>>,
    approval_id: String,
    conversation_id: String,
    disarmed: bool,
}

impl ApprovalGuard {
    fn new(
        map: Arc<Mutex<HashMap<String, PendingApprovalEntry>>>,
        app_handle: Arc<RwLock<Option<tauri::AppHandle>>>,
        approval_id: String,
        conversation_id: String,
    ) -> Self {
        Self {
            map,
            app_handle,
            approval_id,
            conversation_id,
            disarmed: false,
        }
    }

    fn disarm(&mut self) {
        self.disarmed = true;
    }
}

impl Drop for ApprovalGuard {
    fn drop(&mut self) {
        if self.disarmed {
            return;
        }
        if let Ok(mut guard) = self.map.try_lock() {
            guard.remove(&self.approval_id);
        }
        if let Ok(handle_guard) = self.app_handle.try_read() {
            if let Some(handle) = handle_guard.as_ref() {
                let _ = handle.emit(
                    "agent-command-approval-resolved",
                    CommandApprovalResolvedEvent {
                        approval_id: self.approval_id.clone(),
                        conversation_id: self.conversation_id.clone(),
                        reason: "cancelled".to_string(),
                    },
                );
            }
        }
    }
}

fn path_mentions_ssh(path: &str) -> bool {
    let has_ssh_segment = |candidate: &str| {
        candidate
            .replace('\\', "/")
            .split('/')
            .any(|part| part == ".ssh")
    };
    if has_ssh_segment(path) {
        return true;
    }
    let mut cur = Some(std::path::Path::new(path));
    while let Some(p) = cur {
        if let Ok(canon) = std::fs::canonicalize(p) {
            if has_ssh_segment(&canon.to_string_lossy()) {
                return true;
            }
            break;
        }
        cur = p.parent();
    }
    false
}

impl AgentEngineInner {
    async fn emit_conversation(&self, conv: &Conversation) {
        if let Some(handle) = self.app_handle.read().await.as_ref() {
            let _ = handle.emit("agent-conversation-update", conv.clone());
        }
    }

    async fn sync_conversation_telemetry(&self, conversation_id: &str) {
        let subagents: Vec<SubagentInfo> = self.subagents.read().await.values().cloned().collect();
        let bg_tasks_raw: Vec<Arc<BackgroundCommandTask>> =
            self.bg_commands.read().await.values().cloned().collect();
        let mut bg_summaries = Vec::new();
        for t in bg_tasks_raw {
            let (st, code) = Self::refresh_bg_task_state(&t).await;
            let out = t.output.lock().await.clone();
            let preview: String = out
                .lines()
                .rev()
                .take(12)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect::<Vec<_>>()
                .join("\n");
            bg_summaries.push(BgTaskSummary {
                task_id: t.id.clone(),
                command: t.command.clone(),
                cwd: t.cwd.clone(),
                status: st,
                exit_code: code,
                output_preview: preview,
            });
        }

        let mut updated_conv = None;
        {
            let mut convs = self.conversations.write().await;
            if let Some(c) = convs.get_mut(conversation_id) {
                c.subagents = subagents;
                c.background_tasks = bg_summaries;
                updated_conv = Some(c.clone());
            }
        }
        if let Some(conv) = updated_conv {
            let _ = self.persist_conversation(&conv).await;
            self.emit_conversation(&conv).await;
        }
    }

    async fn record_file_change(
        &self,
        conversation_id: &str,
        path: &str,
        original_content: Option<String>,
        new_content: String,
    ) {
        let change_type = if original_content.is_none() {
            "created".to_string()
        } else {
            "modified".to_string()
        };
        let entry = FileChangeEntry {
            path: path.to_string(),
            change_type,
            original_content,
            new_content,
            updated_at: Utc::now().to_rfc3339(),
        };
        let mut updated_conv = None;
        {
            let mut convs = self.conversations.write().await;
            if let Some(c) = convs.get_mut(conversation_id) {
                if let Some(existing) = c.files_changed.iter_mut().find(|f| f.path == path) {
                    existing.new_content = entry.new_content;
                    existing.updated_at = entry.updated_at;
                } else {
                    c.files_changed.push(entry);
                }
                updated_conv = Some(c.clone());
            }
        }
        if let Some(conv) = updated_conv {
            let _ = self.persist_conversation(&conv).await;
            self.emit_conversation(&conv).await;
        }
    }

    async fn resolve_conversation_project(&self, conv: &Conversation) -> Option<crate::config::ProjectConfig> {
        let pid = conv.project_id.as_deref()?;
        let ws_cfg = self.config.get_workspace_config().await;
        ws_cfg.projects.into_iter().find(|p| p.id == pid)
    }

    async fn check_file_boundary(
        &self,
        conversation_id: &str,
        workspace_path: Option<&str>,
        target_path: &str,
    ) -> std::result::Result<(), String> {
        if path_mentions_ssh(target_path) {
            return Err("Access to ~/.ssh is blocked by Supergravity security policy.".to_string());
        }
        let agent_cfg = self.config.get_agent_config().await;
        let conv_opt = self.conversations.read().await.get(conversation_id).cloned();
        let proj_opt = match conv_opt.as_ref() {
            Some(c) => self.resolve_conversation_project(c).await,
            None => None,
        };
        let policy = resolve_policy_value(
            proj_opt.as_ref().and_then(|p| p.settings.file_access_policy.as_deref()),
            &agent_cfg.non_workspace_file_access,
        );
        if policy == "allow" {
            return Ok(());
        }
        if AgentEngineInner::is_valid_conversation_id(conversation_id) {
            let brain = Self::brain_dir(conversation_id);
            if path_is_within_root(target_path, &brain.to_string_lossy()) {
                return Ok(());
            }
        }
        if path_is_within_root(target_path, "/tmp") {
            return Ok(());
        }
        let mut allowed_roots: Vec<String> = Vec::new();
        if let Some(ws) = workspace_path {
            if !ws.is_empty() && ws != "." {
                allowed_roots.push(ws.to_string());
            }
        }
        if let Some(conv) = conv_opt {
            allowed_roots.extend(conv.worktree_paths);
        }
        if let Some(proj) = proj_opt {
            allowed_roots.extend(proj.folders.into_iter().map(|f| f.path));
            allowed_roots.extend(proj.settings.allowed_paths);
        }
        // No configured boundary means no allow: without roots, nothing is inside the workspace.
        if !allowed_roots.is_empty()
            && allowed_roots
                .iter()
                .any(|root| path_is_within_root(target_path, root))
        {
            return Ok(());
        }
        Err(format!(
            "File access outside project/workspace boundary denied by policy ({}): {}",
            policy, target_path
        ))
    }

    async fn ensure_project_worktrees(&self, conv: &mut Conversation) {
        let Some(project) = self.resolve_conversation_project(conv).await else {
            return;
        };
        let effective_mode = conv
            .worktree_mode
            .clone()
            .unwrap_or_else(|| project.settings.default_worktree_mode.clone());
        conv.worktree_mode = Some(effective_mode.clone());

        if conv.workspace_path.is_none() {
            if let Some(first_folder) = project.folders.first() {
                conv.workspace_path = Some(first_folder.path.clone());
            }
        }

        if effective_mode == crate::config::WorktreeMode::NewWorktree && conv.worktree_paths.is_empty() {
            let wt_root = Self::brain_dir(&conv.id).join("worktrees");
            let mut provisioned = Vec::new();
            for (idx, folder) in project.folders.iter().enumerate() {
                if folder.ssh_host.is_some() {
                    provisioned.push(folder.path.clone());
                    continue;
                }
                let src_path = PathBuf::from(&folder.path);
                let is_git = folder.is_git || src_path.join(".git").exists();
                if is_git {
                    let safe_name: String = folder
                        .name
                        .chars()
                        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
                        .collect();
                    let target_wt = wt_root.join(format!("{}_{}", idx, safe_name));
                    let _ = tokio::fs::create_dir_all(&wt_root).await;
                    let target_str = target_wt.to_string_lossy().to_string();
                    if !target_wt.exists() {
                        let status = tokio::process::Command::new("git")
                            .arg("-C")
                            .arg(&folder.path)
                            .arg("worktree")
                            .arg("add")
                            .arg("--detach")
                            .arg(&target_str)
                            .output()
                            .await;
                        if let Ok(out) = status {
                            if out.status.success() && target_wt.exists() {
                                provisioned.push(target_str);
                                continue;
                            }
                        }
                    } else {
                        provisioned.push(target_str);
                        continue;
                    }
                }
                provisioned.push(folder.path.clone());
            }
            if !provisioned.is_empty() {
                if conv.workspace_path.as_deref() == project.folders.first().map(|f| f.path.as_str()) {
                    conv.workspace_path = provisioned.first().cloned();
                }
                conv.worktree_paths = provisioned;
            }
        }
    }

    async fn conversation_has_terminal(&self, conversation_id: &str) -> bool {
        self.terminal_manager
            .list_terminals()
            .await
            .iter()
            .any(|t| {
                t.conversation_id.as_deref() == Some(conversation_id)
                    || t.conversation_id.is_none()
            })
    }

    fn current_os_label() -> &'static str {
        if cfg!(target_os = "windows") {
            "Windows"
        } else if cfg!(target_os = "macos") {
            "macOS"
        } else {
            "Linux"
        }
    }

    fn shell_basename(shell: &str) -> &str {
        shell
            .trim()
            .rsplit(['/', '\\'])
            .find(|segment| !segment.is_empty())
            .unwrap_or(shell.trim())
    }

    fn build_shell_context_prompt(os_label: &str, is_windows: bool, interactive_shell: &str) -> String {
        let run_shell = if is_windows { "cmd /C" } else { "bash -c" };
        let basename = Self::shell_basename(interactive_shell);
        let basename_lower = basename.to_ascii_lowercase();

        let terminal_guidance = match basename_lower.as_str() {
            "powershell.exe" | "powershell" => format!(
                "Windows PowerShell 5.1 ({basename}). && and || are NOT valid statement separators; chain commands with ; or if ($?) {{ ... }}, and avoid GNU-only flags."
            ),
            "pwsh.exe" | "pwsh" => format!(
                "PowerShell 7+ ({basename}). Supports && and ||; use PowerShell syntax rather than bash-only builtins."
            ),
            "cmd.exe" | "cmd" => format!(
                "Windows Command Prompt ({basename}). Supports && and ||; use cmd syntax rather than POSIX or PowerShell syntax."
            ),
            "bash.exe" | "bash" => format!(
                "Bash ({basename}). Supports POSIX/Bash syntax (&&, ||, etc.)."
            ),
            "zsh" | "zsh.exe" => format!(
                "Zsh ({basename}). Supports POSIX/Zsh syntax (&&, ||, etc.)."
            ),
            _ => format!("{basename}. Use command syntax compatible with {basename}."),
        };

        format!(
            "\nShell & Environment:\n\
            - OS: {os_label}\n\
            - run_shell_command executes via {run_shell}.\n\
            - Interactive terminals (open_terminal / write_terminal): {terminal_guidance} (resolved: {interactive_shell})\n"
        )
    }

    #[cfg(test)]
    async fn build_system_prompt(&self, conv: &Conversation, extra: Option<&str>) -> String {
        self.build_system_prompt_with_slash(conv, extra, None).await
    }

    async fn build_system_prompt_with_slash(
        &self,
        conv: &Conversation,
        extra: Option<&str>,
        slash_command: Option<&SlashCommand>,
    ) -> String {
        let query = latest_user_query(conv);
        let terminals = self.terminal_manager.list_terminals().await;
        let has_terminal = terminals.iter().any(|t| {
            t.conversation_id.as_deref() == Some(conv.id.as_str())
                || t.conversation_id.is_none()
        });
        let interactive_shell = terminals
            .iter()
            .find(|t| t.conversation_id.as_deref() == Some(conv.id.as_str()))
            .or_else(|| terminals.iter().find(|t| t.conversation_id.is_none()))
            .map(|t| t.shell.clone());
        let interactive_shell = match interactive_shell {
            Some(shell) => shell,
            None => self.terminal_manager.resolve_default_shell().await,
        };
        let packs = resolve_builtin_packs_for_slash(conv, has_terminal, slash_command);
        let extra_hints: Vec<&str> = if packs.terminal {
            vec!["terminal tui"]
        } else {
            vec![]
        };
        let skills_block = self
            .skill_manager
            .build_skills_prompt_block_for_query(query, &extra_hints)
            .await;
        let rules_block = self
            .skill_manager
            .load_rules(conv.workspace_path.as_deref())
            .await;
        let brain = Self::brain_dir(&conv.id);
        let ws = conv
            .workspace_path
            .clone()
            .unwrap_or_else(|| Self::no_project_scratch_dir(&conv.id).to_string_lossy().to_string());

        let mut prompt = String::from(
            "You are Supergravity, an expert local-first agentic AI IDE and coding assistant.\n\
            Use your tools to inspect files, edit code, run commands, search the workspace, and complete tasks accurately.\n\n\
            Execution & Verification Rules:\n\
            1. Artifacts vs Workspace: Write artifacts (plan.md, task.md, walkthrough.md, reports) inside Artifact & Brain Directory, and write project source code/tests inside Active Workspace.\n\
            2. Plan-driven work: If a plan.md or task.md exists (or you create one), execute ONE stage/task at a time in order. After completing and verifying each stage, immediately update plan.md and task.md (mark completed items [x] and note status) with edit_file before starting the next stage.\n\
            3. Mandatory User, Project & Rule Instructions: If a <user_instructions> section appears below, you MUST ALWAYS obey every instruction in it without exception (Conversation > Project > Global). If a task matches an available skill, read its SKILL.md with read_file before acting. If you need a specialized skill or MCP tool not currently listed, call search_skills or search_mcp_tools to discover and activate it on demand.\n\
            4. Honesty & Verification: Only report file paths, symbol names, and test/command results you directly observed in tool output after your final edit.\n",
        );
        if packs.terminal {
            prompt.push_str(
                "\nInteractive terminals:\n\
                When terminal output is needed, use read_terminal to consume the PTY output incrementally. \
                When the current TUI screen is needed, use get_terminal_screen to inspect the live xterm active buffer, terminal modes, human_idle_ms, estimated_tick_ms, changes_since_last_read (rendered redraws), and OSC 133 shell_state (pass SinceFingerprint — using screen.fingerprint's @-suffixed key when cropping — for compact changed_rows + changed_cells diffs, RowStart/RowEnd/ColStart/ColEnd to slice wide viewports without truncation, Find=<regex> to get exact 0-based (row, col, text, fg) coordinates in found_cells, or IncludeRowNumbers=true for indexed rows). \
                When visual layout, color emphasis, or charts matter, call capture_terminal_image (optionally cropped with RowStart/RowEnd/ColStart/ColEnd) to render the live xterm viewport to a PNG image file (automatically attached for vision-capable models). \
                To point the user at specific lines or columns during co-op debugging (even in Watch read-only mode), call highlight_terminal_region. \
                To react to the screen changing instead of polling it, call wait_for_terminal_change (set IncludeScreen=true with optional SinceFingerprint and RowStart/RowEnd/ColStart/ColEnd to receive the updated screen in the same call). \
                To wait at zero token cost for a long command to finish (OSC 133 exit code) or a persistent output/screen pattern to appear, call watch_terminal (do NOT use watch_terminal in tight interactive loops or for transient sub-second counters — use write_terminal with inline Until:<pattern>[@r0:r1[:c0:c1]][;timeout=<ms>ms] / Wait:<ms> steps inside Keys and WaitForChangeMs + IncludeScreen=true + SinceFingerprint instead). \
                When asked about text the user highlighted, use terminal_selection to retrieve the current selection for the intended terminal. \
                If asked to revise that excerpt, terminal_selection_writeback stages the result in the unsent composer only; it never types into a PTY or sends the message. \
                Use write_terminal to send input to a TUI: pass ONLY documented write_terminal parameters (unknown keys are rejected with zero bytes sent), prefer Keys (e.g. [\"Up\", \"Enter\", \"Ctrl+c\"]) over raw arrow escape codes so DECCKM/application-cursor mode is handled automatically, pass ExpectBuffer=\"alternate\" when driving a full-screen TUI so keys cannot leak into a shell if the TUI exits, use WaitUntil={Pattern, TimeoutMs, RowStart/RowEnd/ColStart/ColEnd} or inline Keys steps like \"Until:@@5:5:12:12;timeout=3000ms\" for local frame-rate reflexes (even mid-sequence after unpausing), and set WaitForChangeMs + IncludeScreen=true (+ SinceFingerprint / region bounds) to act and observe in one call. For tight live-clock TUI control (games, fast dashboards), consider delegating the reactive loop to a fast subagent (System 1) reading compact diffs/regions while keeping high-level strategy on the main agent (System 2). Respect terminal Co-op modes (Watch blocks writes, Co-pilot asks user approval, Drive yields with human_took_control if the user types). Keep open_terminal for opening terminals or launching shell commands. \
                These tools read terminal state internally; do not substitute screenshots or source-file/log searches for live terminal output.\n",
            );
        } else {
            prompt.push_str(
                "\nInteractive terminals: Call open_terminal to launch an interactive PTY/TUI session; full terminal inspection, screen-diff, watch, and TUI co-op tools activate automatically once a terminal is open or requested.\n",
            );
        }
        prompt.push_str(&Self::build_shell_context_prompt(
            Self::current_os_label(),
            cfg!(windows),
            &interactive_shell,
        ));
        prompt.push_str(&format!("\nActive Workspace: {}\n", ws));
        prompt.push_str(&format!("Artifact & Brain Directory: {}\n", brain.to_string_lossy()));

        let mut project_prompt_entry: Option<(String, String)> = None;
        if let Some(project) = self.resolve_conversation_project(conv).await {
            let mode_str = match conv
                .worktree_mode
                .as_ref()
                .unwrap_or(&project.settings.default_worktree_mode)
            {
                crate::config::WorktreeMode::Local => "local",
                crate::config::WorktreeMode::NewWorktree => "new_worktree",
            };
            prompt.push_str(&format!(
                "\n<project id=\"{}\" name=\"{}\" worktree_mode=\"{}\">\n",
                project.id, project.name, mode_str
            ));
            if let Some(desc) = &project.description {
                if !desc.trim().is_empty() {
                    prompt.push_str(&format!("Description: {}\n", desc.trim()));
                }
            }
            prompt.push_str("Active Project Folders:\n");
            for (idx, f) in project.folders.iter().enumerate() {
                let kind = if let Some(ssh) = &f.ssh_host {
                    format!("SSH Host: {}", ssh)
                } else if f.is_git {
                    format!(
                        "Git checkout{}",
                        f.git_branch
                            .as_ref()
                            .map(|b| format!(" (branch: {})", b))
                            .unwrap_or_default()
                    )
                } else {
                    "Local folder".to_string()
                };
                if let Some(wt_path) = conv.worktree_paths.get(idx) {
                    if wt_path != &f.path {
                        prompt.push_str(&format!(
                            "- {} ({}) [{}] -> Isolated Worktree: {}\n",
                            f.name, f.path, kind, wt_path
                        ));
                        continue;
                    }
                }
                prompt.push_str(&format!("- {} ({}) [{}]\n", f.name, f.path, kind));
            }
            if !project.settings.allowed_paths.is_empty() {
                prompt.push_str(&format!(
                    "Additional Allowed Paths: {}\n",
                    project.settings.allowed_paths.join(", ")
                ));
            }
            if let Some(psp) = &project.settings.system_prompt {
                if !psp.trim().is_empty() {
                    project_prompt_entry = Some((project.name.clone(), psp.trim().to_string()));
                }
            }
            prompt.push_str("</project>\n");
        }

        if !skills_block.is_empty() {
            prompt.push_str("\n\n");
            prompt.push_str(&skills_block);
        }
        if query.is_none() {
            prompt.push_str(&self.build_tool_inventory_block().await);
        } else {
            prompt.push_str(&self.build_compact_tool_inventory_block(packs).await);
        }

        // Include acceptance criteria in the system prompt so they persist across compaction
        if !conv.acceptance_criteria.is_empty() {
            prompt.push_str("\n\n## Acceptance Criteria (persists across context compaction):\n");
            for criterion in &conv.acceptance_criteria {
                let status = if criterion.completed { "[x]" } else { "[ ]" };
                prompt.push_str(&format!("- {} {}\n", status, criterion.description));
            }
        }
        // Include archived checkpoint summary as read-only background context so it
        // survives compaction without ever masquerading as a user directive.
        if let Some(summary) = conv
            .compacted_summary
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            prompt.push_str(&Self::format_compacted_summary_block(summary));
        }

        if let Some(cmd) = slash_command {
            if let Some(instruction) = cmd.kind.mode_instruction() {
                prompt.push_str(&format!(
                    "\n\n<slash_mode command=\"/{}\">\n{}\n",
                    cmd.name, instruction
                ));
                if cmd.kind == SlashCommandKind::Browser {
                    if let Some(browser_def) = self.subagent_defs.read().await.get("browser").cloned() {
                        prompt.push_str(&format!(
                            "Registered subagent '{}' (enable_write_tools={}, enable_mcp_tools={}): {}\n",
                            browser_def.name,
                            browser_def.enable_write_tools,
                            browser_def.enable_mcp_tools,
                            browser_def.description
                        ));
                    }
                }
                prompt.push_str("</slash_mode>");
            }
        }

        // Place user-configured instructions last (highest attention weight right before
        // conversation turns) inside an explicit mandatory hierarchy:
        // Global -> Project -> Conversation -> Rules (Conversation > Project > Global).
        let agent_cfg = self.config.get_agent_config().await;
        let global_prompt = agent_cfg
            .system_prompt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let conv_prompt = conv
            .system_prompt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let extra_prompt = extra.map(str::trim).filter(|s| !s.is_empty());

        let mut instruction_sections = Vec::new();
        if let Some(gp) = global_prompt {
            instruction_sections.push(format!(
                "<global_instructions>\n{}\n</global_instructions>",
                gp
            ));
        }
        if let Some((proj_name, pp)) = &project_prompt_entry {
            instruction_sections.push(format!(
                "<project_instructions project=\"{}\">\n{}\n</project_instructions>",
                proj_name, pp
            ));
        }
        if conv_prompt.is_some() || extra_prompt.is_some() {
            let mut combined = String::new();
            if let Some(cp) = conv_prompt {
                combined.push_str(cp);
            }
            if let Some(ep) = extra_prompt {
                if !combined.is_empty() {
                    combined.push('\n');
                }
                combined.push_str(ep);
            }
            instruction_sections.push(format!(
                "<conversation_instructions>\n{}\n</conversation_instructions>",
                combined
            ));
        }
        if !rules_block.is_empty() {
            instruction_sections.push(rules_block);
        }

        if !instruction_sections.is_empty() {
            prompt.push_str(
                "\n\n<user_instructions priority=\"mandatory\">\n\
                The following instructions were explicitly configured by the user (Global, Project, Conversation, and Rules).\n\
                You MUST ALWAYS follow them without exception. They take precedence over default assistant style, habits, and tool preferences.\n\
                You may NOT ignore, opt out of, or override these instructions unless a hard security or sandbox boundary prevents an action (in which case, explain the block clearly).\n\
                When scopes conflict, more specific scopes override more general ones: Conversation > Project > Global.\n\n",
            );
            prompt.push_str(&instruction_sections.join("\n\n"));
            prompt.push_str("\n</user_instructions>");
        }
        prompt
    }

    /// Build the `<tool_inventory>` block: the agent's own complete tool set,
    /// generated from the same `build_tool_definitions` source of truth that
    /// the model actually receives. This keeps the agent an expert about its
    /// own surface area and prevents prompt/tool drift: a tool that exists but
    /// is not named here is a bug the drift-guard test catches.
    async fn build_tool_inventory_block(&self) -> String {
        let read_only = self.build_tool_definitions(false, false).await;
        let write_tools = self.build_tool_definitions(true, false).await;
        let read_only_names: Vec<String> = read_only
            .iter()
            .map(|tool| tool.function.name.clone())
            .collect();
        let write_only_names: Vec<String> = write_tools
            .iter()
            .map(|tool| tool.function.name.clone())
            .filter(|name| !read_only_names.contains(name))
            .collect();

        let mut out = String::from(
            "\n\n<tool_inventory>\nYour own complete tool set, generated from the same definitions the model receives. Use this as your map of what you can do; the full description and parameter schema of each tool is in its definition.\n\n",
        );
        out.push_str("Always available:\n");
        for name in &read_only_names {
            out.push_str(&format!("- {name}\n"));
        }
        if !write_only_names.is_empty() {
            out.push_str("\nAvailable when write tools are enabled:\n");
            for name in &write_only_names {
                out.push_str(&format!("- {name}\n"));
            }
        }
        out.push_str("\nMCP tools, when present, are named mcp__<server>__<tool>. When many MCP tools are configured, only the top request-matched and activated tools are attached; call search_mcp_tools to discover and activate additional ones.\n");
        out.push_str("</tool_inventory>");
        out
    }

    async fn build_compact_tool_inventory_block(&self, packs: BuiltinToolPacks) -> String {
        let mut read_only = self.build_tool_definitions(false, false).await;
        let mut write_tools = self.build_tool_definitions(true, false).await;
        Self::filter_builtin_tools_for_packs(&mut read_only, packs);
        Self::filter_builtin_tools_for_packs(&mut write_tools, packs);
        let read_only_names: Vec<String> = read_only
            .iter()
            .map(|t| t.function.name.clone())
            .collect();
        let write_only_names: Vec<String> = write_tools
            .iter()
            .map(|t| t.function.name.clone())
            .filter(|name| !read_only_names.contains(name))
            .collect();

        let mut out = format!(
            "\n\n<tool_inventory>\nActive built-in tools: {}{}",
            read_only_names.join(", "),
            if write_only_names.is_empty() {
                String::new()
            } else {
                format!("; write-enabled: {}", write_only_names.join(", "))
            }
        );
        let mut deferred = Vec::new();
        if !packs.terminal {
            deferred.push("Terminal/TUI co-op tools (auto-activate when a terminal opens or is requested)");
        }
        if !packs.orchestration {
            deferred.push("Subagent/Swarm/Schedule tools (auto-activate on delegation or scheduling requests)");
        }
        if !deferred.is_empty() {
            out.push_str(&format!("\nOn-demand built-in packs: {}.", deferred.join("; ")));
        }
        out.push_str("\nMCP tools use mcp__<server>__<tool>; call search_mcp_tools to discover and activate additional ones.\n</tool_inventory>");
        out
    }

    async fn steering_notifier(&self, conversation_id: &str) -> Arc<tokio::sync::Notify> {
        let mut map = self.steering_notifiers.lock().await;
        map.entry(conversation_id.to_string())
            .or_insert_with(|| Arc::new(tokio::sync::Notify::new()))
            .clone()
    }

    /// Drain any live mid-turn user steering messages queued for `conversation_id`,
    /// merge them into `conversation.messages`, and refresh the remaining iteration
    /// budget so live human-agent co-op is not cut off by a stale turn limit.
    async fn drain_steering_messages(
        &self,
        conversation_id: &str,
        conversation: &mut Conversation,
        current_iteration: u32,
        iteration_limit: &mut u32,
        configured_window: u32,
    ) -> bool {
        let queued = self
            .steering_queues
            .lock()
            .await
            .remove(conversation_id)
            .unwrap_or_default();
        if queued.is_empty() {
            return false;
        }
        for msg in queued {
            if !conversation.messages.iter().any(|m| m.id == msg.id) {
                conversation.messages.push(msg);
            }
        }
        conversation.updated_at = Utc::now();
        // Refresh remaining budget up to the global ceiling when the user steers.
        let refreshed = current_iteration
            .saturating_add(configured_window)
            .min(crate::config::MAX_AGENT_ITERATIONS);
        if refreshed > *iteration_limit {
            *iteration_limit = refreshed;
        }
        self.conversations
            .write()
            .await
            .insert(conversation_id.to_string(), conversation.clone());
        let _ = self.persist_conversation(conversation).await;
        self.emit_conversation(conversation).await;
        true
    }

    async fn task_cancel_token(&self, task_id: &str) -> CancellationToken {
        if let Some(token) = self.task_cancel_tokens.read().await.get(task_id).cloned() {
            return token;
        }
        let token = CancellationToken::new();
        self.task_cancel_tokens
            .write()
            .await
            .insert(task_id.to_string(), token.clone());
        token
    }

    async fn descendant_conversations(&self, root_conv_id: &str) -> HashSet<String> {
        let parents = self.conversation_parents.read().await;
        let mut descendants = HashSet::new();
        let mut frontier = vec![root_conv_id.to_string()];
        while let Some(current) = frontier.pop() {
            for (child, parent) in parents.iter() {
                if parent == &current && descendants.insert(child.clone()) {
                    frontier.push(child.clone());
                }
            }
        }
        descendants
    }

    async fn root_conversation_id(&self, conversation_id: &str) -> String {
        let parents = self.conversation_parents.read().await;
        let mut current = conversation_id.to_string();
        let mut visited = HashSet::new();
        visited.insert(current.clone());
        for _ in 0..16 {
            if let Some(parent) = parents.get(&current) {
                if !visited.insert(parent.clone()) {
                    break;
                }
                current = parent.clone();
            } else {
                break;
            }
        }
        current
    }

    async fn resolve_approval_target(&self, conversation_id: &str) -> (String, Option<String>) {
        let current = self.root_conversation_id(conversation_id).await;

        if current == conversation_id {
            return (current, None);
        }

        let label = if let Some(sub) = self.subagents.read().await.get(conversation_id) {
            Some(format!("Subagent: {}", sub.role))
        } else {
            self.conversations
                .read()
                .await
                .get(conversation_id)
                .map(|c| c.title.clone())
        };
        (current, label)
    }

    async fn emit_approval_resolved(
        &self,
        approval_id: &str,
        conversation_id: &str,
        reason: &str,
    ) {
        if let Some(handle) = self.app_handle.read().await.as_ref() {
            let _ = handle.emit(
                "agent-command-approval-resolved",
                CommandApprovalResolvedEvent {
                    approval_id: approval_id.to_string(),
                    conversation_id: conversation_id.to_string(),
                    reason: reason.to_string(),
                },
            );
        }
    }

    async fn retire_pending_approvals(
        &self,
        task_id: Option<&str>,
        conversation_id: Option<&str>,
        reason: &str,
    ) {
        let mut retired = Vec::new();
        {
            let mut map = self.pending_approvals.lock().await;
            let matching_ids: Vec<String> = map
                .iter()
                .filter(|(_, entry)| {
                    task_id.is_some_and(|tid| entry.task_id == tid)
                        || conversation_id.is_some_and(|cid| entry.conversation_id == cid)
                })
                .map(|(id, _)| id.clone())
                .collect();
            for id in matching_ids {
                if let Some(entry) = map.remove(&id) {
                    retired.push((id, entry.conversation_id));
                }
            }
        }
        for (approval_id, conv_id) in retired {
            self.emit_approval_resolved(&approval_id, &conv_id, reason).await;
        }
    }

    async fn record_stop_acknowledgement(&self, conversation_id: &str) {
        let updated = {
            let mut convs = self.conversations.write().await;
            if let Some(conv) = convs.get_mut(conversation_id) {
                let already_stopped = conv
                    .messages
                    .last()
                    .is_some_and(|m| m.role == "assistant" && m.content.trim() == "Stopped by user.");
                if !already_stopped {
                    conv.messages.push(ConversationMessage {
                        id: Uuid::new_v4().to_string(),
                        role: "assistant".to_string(),
                        content: "Stopped by user.".to_string(),
                        images: vec![],
                        reasoning_content: None,
                        created_at: Utc::now(),
                        tool_calls: None,
                        tool_call_id: None,
                        tool_name: None,
                    });
                    conv.updated_at = Utc::now();
                }
                Some(conv.clone())
            } else {
                None
            }
        };
        if let Some(conv) = updated {
            let _ = self.persist_conversation(&conv).await;
            self.emit_conversation(&conv).await;
        }
    }

    fn build_approval_event(
        approval_id: String,
        display_conversation_id: String,
        command: &str,
        summary: &str,
        source_label: Option<String>,
        allowlist_suggestion: Option<String>,
    ) -> CommandApprovalEvent {
        let clean_summary = if summary.trim().is_empty() {
            if command.trim().is_empty() {
                "Approve command execution".to_string()
            } else {
                command.trim().to_string()
            }
        } else {
            summary.trim().to_string()
        };
        CommandApprovalEvent {
            approval_id,
            conversation_id: display_conversation_id,
            command: command.to_string(),
            summary: clean_summary,
            source_label,
            allowlist_suggestion,
        }
    }

    async fn request_approval(
        &self,
        conversation_id: &str,
        task_id: &str,
        command: &str,
        summary: &str,
        allowlist_suggestion: Option<String>,
        timeout_secs: u64,
    ) -> ApprovalOutcome {
        let cancel_token = self.task_cancel_token(task_id).await;
        if cancel_token.is_cancelled() {
            return ApprovalOutcome::Cancelled;
        }
        if self.task_approval_timed_out.read().await.contains(task_id) {
            return ApprovalOutcome::SuppressedAfterTimeout;
        }

        let (display_conv_id, mut source_label) = self.resolve_approval_target(conversation_id).await;
        if source_label.is_none() && task_id.starts_with("mcp-call-") {
            source_label = Some("External MCP".to_string());
        }
        let approval_id = Uuid::new_v4().to_string();
        let (tx, rx) = oneshot::channel();
        self.pending_approvals.lock().await.insert(
            approval_id.clone(),
            PendingApprovalEntry {
                tx,
                conversation_id: display_conv_id.clone(),
                task_id: task_id.to_string(),
            },
        );
        let mut guard = ApprovalGuard::new(
            self.pending_approvals.clone(),
            self.app_handle.clone(),
            approval_id.clone(),
            display_conv_id.clone(),
        );

        let payload = Self::build_approval_event(
            approval_id.clone(),
            display_conv_id.clone(),
            command,
            summary,
            source_label,
            allowlist_suggestion,
        );
        if let Some(handle) = self.app_handle.read().await.as_ref() {
            let _ = handle.emit("agent-command-approval", payload);
        }

        let outcome = tokio::select! {
            biased;
            _ = cancel_token.cancelled() => {
                self.pending_approvals.lock().await.remove(&approval_id);
                guard.disarm();
                self.emit_approval_resolved(&approval_id, &display_conv_id, "cancelled").await;
                ApprovalOutcome::Cancelled
            }
            decision = tokio::time::timeout(std::time::Duration::from_secs(timeout_secs), rx) => {
                self.pending_approvals.lock().await.remove(&approval_id);
                guard.disarm();
                match decision {
                    Ok(Ok(true)) => ApprovalOutcome::Approved,
                    Ok(Ok(false)) => ApprovalOutcome::Denied,
                    Ok(Err(_)) => {
                        self.emit_approval_resolved(&approval_id, &display_conv_id, "cancelled").await;
                        ApprovalOutcome::Dropped
                    }
                    Err(_) => {
                        self.task_approval_timed_out.write().await.insert(task_id.to_string());
                        self.emit_approval_resolved(&approval_id, &display_conv_id, "timeout").await;
                        ApprovalOutcome::TimedOut
                    }
                }
            }
        };
        outcome
    }

    const REFERENCED_CONVERSATION_MAX_TURNS: usize = 6;
    const REFERENCED_CONVERSATION_MAX_CHARS: usize = 3000;

    fn truncate_chars_with_ellipsis(text: &str, max_chars: usize) -> String {
        if text.chars().count() <= max_chars {
            return text.to_string();
        }
        let mut out: String = text.chars().take(max_chars).collect();
        out.push_str("...");
        out
    }

    fn text_only_turns(conv: &Conversation) -> Vec<(&str, &str)> {
        conv.archived_messages
            .iter()
            .chain(conv.messages.iter())
            .filter(|m| {
                (m.role == "user" || m.role == "assistant")
                    && m.tool_calls.is_none()
                    && !m.content.trim().is_empty()
            })
            .map(|m| (m.role.as_str(), m.content.trim()))
            .collect()
    }

    fn build_referenced_conversation_digest(
        conv: &Conversation,
        excerpt: Option<&str>,
    ) -> String {
        let mut body = String::new();
        if let Some(summary) = conv
            .compacted_summary
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            body.push_str("Summary:\n");
            body.push_str(summary);
            body.push_str("\n\n");
        }
        if let Some(excerpt) = excerpt.map(str::trim).filter(|s| !s.is_empty()) {
            body.push_str("Selected excerpt:\n");
            body.push_str(excerpt);
            body.push_str("\n\n");
        }

        let turns = Self::text_only_turns(conv);
        if !turns.is_empty() {
            let start = turns.len().saturating_sub(Self::REFERENCED_CONVERSATION_MAX_TURNS);
            body.push_str("Recent turns (text-only):\n");
            for (role, content) in &turns[start..] {
                let label = if *role == "user" { "User" } else { "Assistant" };
                body.push_str(&format!("{label}: {content}\n"));
            }
        } else if body.is_empty() {
            body.push_str("(No text turns yet.)\n");
        }

        let capped_body =
            Self::truncate_chars_with_ellipsis(body.trim_end(), Self::REFERENCED_CONVERSATION_MAX_CHARS);
        format!(
            "<referenced_conversation id=\"{}\" title=\"{}\">\n{}\n</referenced_conversation>",
            conv.id, conv.title, capped_body
        )
    }

    async fn build_referenced_conversations_block(
        &self,
        refs: &[ConversationReference],
    ) -> Option<String> {
        if refs.is_empty() {
            return None;
        }
        let convs = self.conversations.read().await;
        let mut digests = Vec::new();
        let mut seen = HashSet::new();
        for r in refs {
            let cid = r.conversation_id.trim();
            if cid.is_empty() || !seen.insert(cid.to_string()) {
                continue;
            }
            if let Some(conv) = convs.get(cid) {
                digests.push(Self::build_referenced_conversation_digest(
                    conv,
                    r.excerpt.as_deref(),
                ));
            }
        }
        if digests.is_empty() {
            None
        } else {
            Some(format!(
                "Referenced conversation context (read-only background; use read_conversation_history for earlier turns):\n\n{}",
                digests.join("\n\n")
            ))
        }
    }

    async fn read_conversation_history_text(
        &self,
        conversation_id: &str,
        offset: usize,
        limit: usize,
    ) -> String {
        let clamped_limit = limit.clamp(1, 50);
        let convs = self.conversations.read().await;
        let Some(conv) = convs.get(conversation_id) else {
            return format!("Error: Conversation not found: {}", conversation_id);
        };
        let turns = Self::text_only_turns(conv);
        let total = turns.len();
        if offset >= total {
            return format!(
                "Conversation \"{}\" ({}) has {} text-only turns; offset {} is at or past the end.",
                conv.title, conv.id, total, offset
            );
        }
        let end = (offset + clamped_limit).min(total);
        let mut out = format!(
            "Conversation \"{}\" ({}) — turns {}..{} of {} (text-only, images/tool outputs stripped):\n",
            conv.title, conv.id, offset, end, total
        );
        for (idx, (role, content)) in turns[offset..end].iter().enumerate() {
            let label = if *role == "user" { "User" } else { "Assistant" };
            let line = format!("[{}] {}: {}\n", offset + idx, label, content);
            if out.chars().count() + line.chars().count() > 16_000 {
                out.push_str("...[truncated at 16000 chars; request a smaller limit]");
                break;
            }
            out.push_str(&line);
        }
        out
    }

    async fn task_slash_command(&self, task_id: &str) -> Option<SlashCommand> {
        self.tasks
            .read()
            .await
            .get(task_id)
            .and_then(|t| t.slash_command.clone())
    }

    async fn run_agent_loop(
        &self,
        task_id: String,
        prompt: String,
        system_prompt_extra: Option<String>,
        provider_id: Option<String>,
        model: Option<String>,
        enable_write: bool,
        enable_mcp: bool,
        append_user_msg: bool,
        referenced_conversations: Vec<ConversationReference>,
    ) -> Result<String> {
        let conversation_id = {
            let mut tasks = self.tasks.write().await;
            let task = tasks
                .get_mut(&task_id)
                .ok_or_else(|| anyhow::anyhow!("Task not found"))?;
            task.status = AgentTaskStatus::Running;
            task.updated_at = Utc::now();
            if let Some(handle) = self.app_handle.read().await.as_ref() {
                let _ = handle.emit("agent-task-update", task.clone());
            }
            task.conversation_id.clone()
        };

        let mut conversation = self
            .conversations
            .read()
            .await
            .get(&conversation_id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("Conversation not found"))?;

        // SessionStart hooks: observe-only (warn on broken, never block).
        let mut session_start_payload = serde_json::json!({ "conversationId": conversation_id });
        for outcome in self
            .skill_manager
            .run_lifecycle_hooks(
                "SessionStart",
                "",
                &mut session_start_payload,
                conversation.workspace_path.as_deref(),
            )
            .await
        {
            if let HookOutcome::Broken { reason } = outcome {
                tracing::warn!("SessionStart hook broken: {reason}");
            }
        }

        let compact_cmd = Self::parse_compact_command(&prompt);
        if append_user_msg && compact_cmd.is_none() {
            if conversation.messages.is_empty() && conversation.title == "New Conversation" {
                conversation.title = prompt.chars().take(48).collect();
            }

            conversation.messages.push(ConversationMessage {
                id: Uuid::new_v4().to_string(),
                role: "user".to_string(),
                content: prompt,
                images: vec![],
                reasoning_content: None,
                created_at: Utc::now(),
                tool_calls: None,
                tool_call_id: None,
                tool_name: None,
            });
            conversation.updated_at = Utc::now();
            self.conversations
                .write()
                .await
                .insert(conversation_id.clone(), conversation.clone());
            let _ = self.persist_conversation(&conversation).await;
            self.emit_conversation(&conversation).await;
        }

        let slash_command = self.task_slash_command(&task_id).await;
        let slash_kind = slash_command.as_ref().map(|c| c.kind);
        let initial_scheduled_ids: HashSet<String> = if slash_kind == Some(SlashCommandKind::Schedule) {
            self.config
                .get()
                .await
                .workspace
                .scheduled_tasks
                .into_iter()
                .filter(|t| t.conversation_id.as_deref() == Some(conversation_id.as_str()))
                .map(|t| t.id)
                .collect()
        } else {
            HashSet::new()
        };
        let mut gated_file_write_succeeded = false;

        let agent_config = self.config.get_agent_config().await;
        let llm_config = self.config.get_llm_config().await;
        let (mut tool_defs, mut attached_mcp, mut total_mcp) = self
            .build_tool_definitions_for_request(
                enable_write,
                enable_mcp,
                &conversation,
                slash_command.as_ref(),
            )
            .await;
        let mut sys_prompt = self
            .build_system_prompt_with_slash(
                &conversation,
                system_prompt_extra.as_deref(),
                slash_command.as_ref(),
            )
            .await;
        self.append_mcp_availability_prompt(&mut sys_prompt, enable_mcp, attached_mcp, total_mcp)
            .await;
        let effective_provider_id = provider_id.or_else(|| conversation.provider_id.clone());
        let mut edits_since_plan_update: usize = 0;
        let mut loop_detector = LoopDetector::default();
        let mut empty_response_retries: u32 = 0;
        let effective_max_iterations = effective_max_iterations(agent_config.max_iterations);

        if let Some(compact_followup) = compact_cmd {
            let provider = self
                .llm_providers
                .resolve_provider(effective_provider_id.as_deref())
                .await;
            let chosen_model = pick_model([
                model.clone(),
                conversation.model.clone(),
                llm_config.default_model.clone(),
                provider.as_ref().and_then(|p| p.models.first().map(|m| m.id.clone())),
            ])
            .unwrap_or_default();
            let effective_ctx = AgentEngineInner::effective_context_length(
                provider
                    .as_ref()
                    .and_then(|p| p.models.iter().find(|m| m.id == chosen_model))
                    .and_then(|model| model.context_length),
                &llm_config,
            );
            let before_tokens =
                Self::estimate_prompt_tokens(&sys_prompt, &tool_defs, &conversation.messages);
            let compacted = self
                .compact_conversation_with_force(
                    &mut conversation,
                    &sys_prompt,
                    &tool_defs,
                    effective_ctx,
                    effective_provider_id.as_deref(),
                    &chosen_model,
                    true,
                )
                .await;
            let (refreshed_tools, refreshed_attached, refreshed_total) = self
                .build_tool_definitions_for_request(
                    enable_write,
                    enable_mcp,
                    &conversation,
                    slash_command.as_ref(),
                )
                .await;
            tool_defs = refreshed_tools;
            attached_mcp = refreshed_attached;
            total_mcp = refreshed_total;
            sys_prompt = self
                .build_system_prompt_with_slash(
                    &conversation,
                    system_prompt_extra.as_deref(),
                    slash_command.as_ref(),
                )
                .await;
            self.append_mcp_availability_prompt(&mut sys_prompt, enable_mcp, attached_mcp, total_mcp)
                .await;
            let after_tokens =
                Self::estimate_prompt_tokens(&sys_prompt, &tool_defs, &conversation.messages);

            if let Some(followup_prompt) = compact_followup {
                // Compact and continue: start a fresh active turn on top of the checkpoint.
                if conversation.title == "New Conversation" {
                    conversation.title = followup_prompt.chars().take(48).collect();
                }
                conversation.messages.push(ConversationMessage {
                    id: Uuid::new_v4().to_string(),
                    role: "user".to_string(),
                    content: followup_prompt,
                    images: vec![],
                    reasoning_content: None,
                    created_at: Utc::now(),
                    tool_calls: None,
                    tool_call_id: None,
                    tool_name: None,
                });
                conversation.updated_at = Utc::now();
                self.conversations
                    .write()
                    .await
                    .insert(conversation_id.clone(), conversation.clone());
                let _ = self.persist_conversation(&conversation).await;
                self.emit_conversation(&conversation).await;

                // Re-match skills and MCP tools against the follow-up prompt.
                let (refreshed_tools, refreshed_attached, refreshed_total) = self
                    .build_tool_definitions_for_request(
                        enable_write,
                        enable_mcp,
                        &conversation,
                        slash_command.as_ref(),
                    )
                    .await;
                tool_defs = refreshed_tools;
                attached_mcp = refreshed_attached;
                total_mcp = refreshed_total;
                sys_prompt = self
                    .build_system_prompt_with_slash(
                        &conversation,
                        system_prompt_extra.as_deref(),
                        slash_command.as_ref(),
                    )
                    .await;
                self.append_mcp_availability_prompt(
                    &mut sys_prompt,
                    enable_mcp,
                    attached_mcp,
                    total_mcp,
                )
                .await;
            } else {
                // Compact and stop: record confirmation in `archived_messages` so it renders
                // in the chat transcript while leaving `conversation.messages` empty for a
                // clean next user turn.
                let notice = if compacted {
                    format!(
                        "Context compacted into checkpoint summary (~{} → ~{} tokens). Ready for your next message.",
                        before_tokens, after_tokens
                    )
                } else {
                    "Conversation is already compact (no history to summarize).".to_string()
                };
                conversation.archived_messages.push(ConversationMessage {
                    id: Uuid::new_v4().to_string(),
                    role: "assistant".to_string(),
                    content: notice,
                    images: vec![],
                    reasoning_content: None,
                    created_at: Utc::now(),
                    tool_calls: None,
                    tool_call_id: None,
                    tool_name: None,
                });
                self.conversations
                    .write()
                    .await
                    .insert(conversation_id.clone(), conversation.clone());
                let _ = self.persist_conversation(&conversation).await;
                self.emit_conversation(&conversation).await;
                self.emit_telemetry(AgentTelemetryEvent {
                    conversation_id: conversation_id.clone(),
                    model_state: "ready".to_string(),
                    tokens_generated: 0,
                    tokens_per_sec: 0.0,
                    context_tokens: after_tokens,
                    context_limit: effective_ctx,
                })
                .await;
                let mut tasks = self.tasks.write().await;
                if let Some(task) = tasks.get_mut(&task_id) {
                    task.status = AgentTaskStatus::Completed;
                    task.result = Some("Conversation compacted.".to_string());
                    task.updated_at = Utc::now();
                    if let Some(handle) = self.app_handle.read().await.as_ref() {
                        let _ = handle.emit("agent-task-update", task.clone());
                    }
                }
                return Ok("Conversation compacted.".to_string());
            }
        }

        let cancel_token = self.task_cancel_token(&task_id).await;

        let mut iteration: u32 = 0;
        let mut iteration_limit: u32 = effective_max_iterations;
        let mut stop_hook_continuations: u32 = 0;
        while iteration < iteration_limit {
            // Pick up any mid-turn steering messages before building the next LLM request.
            if self
                .drain_steering_messages(
                    &conversation_id,
                    &mut conversation,
                    iteration,
                    &mut iteration_limit,
                    effective_max_iterations,
                )
                .await
            {
                let (refreshed_tools, refreshed_attached, refreshed_total) = self
                    .build_tool_definitions_for_request(
                        enable_write,
                        enable_mcp,
                        &conversation,
                        slash_command.as_ref(),
                    )
                    .await;
                tool_defs = refreshed_tools;
                attached_mcp = refreshed_attached;
                total_mcp = refreshed_total;
                sys_prompt = self
                    .build_system_prompt_with_slash(
                        &conversation,
                        system_prompt_extra.as_deref(),
                        slash_command.as_ref(),
                    )
                    .await;
                self.append_mcp_availability_prompt(
                    &mut sys_prompt,
                    enable_mcp,
                    attached_mcp,
                    total_mcp,
                )
                .await;
            }

            // Check cancellation (both cooperative token and task status)
            if cancel_token.is_cancelled()
                || self
                    .tasks
                    .read()
                    .await
                    .get(&task_id)
                    .is_some_and(|t| t.status == AgentTaskStatus::Cancelled)
            {
                return Ok("Cancelled".to_string());
            }

            {
                let mut tasks = self.tasks.write().await;
                if let Some(task) = tasks.get_mut(&task_id) {
                    task.iterations = iteration + 1;
                    task.updated_at = Utc::now();
                }
            }

            let provider = self
                .llm_providers
                .resolve_provider(effective_provider_id.as_deref())
                .await;
            let Some(provider) = provider else {
                let err_msg = "No active LLM provider configured. Open Settings to connect an OpenAI-compatible endpoint.".to_string();
                let mut tasks = self.tasks.write().await;
                if let Some(task) = tasks.get_mut(&task_id) {
                    task.status = AgentTaskStatus::Failed;
                    task.error = Some(err_msg.clone());
                    task.updated_at = Utc::now();
                    if let Some(handle) = self.app_handle.read().await.as_ref() {
                        let _ = handle.emit("agent-task-update", task.clone());
                    }
                }
                return Err(anyhow::anyhow!(err_msg));
            };

            // Determine whether the active turn carries image input (vision).
            // Only attach images from the current user turn onwards so stale
            // historical images are not re-sent on every subsequent turn.
            let active_image_start = active_turn_image_start_index(&conversation.messages);
            let has_images = conversation.messages[active_image_start..]
                .iter()
                .any(|m| !m.images.is_empty());

            let chosen_model = if has_images {
                // Prefer an explicitly selected vision-capable model, then fall back
                // to any vision-capable model on the provider. If none exists, fail
                // instead of silently sending images to a text-only model.
                let selected = model
                    .clone()
                    .or_else(|| conversation.model.clone())
                    .and_then(|m| {
                        provider
                            .models
                            .iter()
                            .find(|mm| mm.id == m && mm.supports_vision)
                            .map(|_| m)
                    });
                if let Some(m) = selected {
                    m
                } else if let Some(m) = provider
                    .models
                    .iter()
                    .find(|m| m.supports_vision)
                    .map(|m| m.id.clone())
                {
                    m
                } else {
                    return self
                        .fail_task(
                            &task_id,
                            anyhow::anyhow!(
                                "images attached but no vision-capable model available on this provider"
                            ),
                        )
                        .await;
                }
            } else {
                model
                    .clone()
                    .or_else(|| conversation.model.clone())
                    .or_else(|| llm_config.default_model.clone())
                    .or_else(|| provider.models.first().map(|m| m.id.clone()))
                    .unwrap_or_default()
            };

            let effective_ctx = AgentEngineInner::effective_context_length(
                provider
                    .models
                    .iter()
                    .find(|model| model.id == chosen_model)
                    .and_then(|model| model.context_length),
                &llm_config,
            );

            if self
                .maybe_compact_conversation(
                    &mut conversation,
                    &sys_prompt,
                    &tool_defs,
                    effective_ctx,
                    effective_provider_id.as_deref(),
                    &chosen_model,
                )
                .await
            {
                // Refresh system prompt so the updated read-only checkpoint summary is
                // immediately visible on this iteration and counted in telemetry.
                sys_prompt = self
                    .build_system_prompt_with_slash(
                        &conversation,
                        system_prompt_extra.as_deref(),
                        slash_command.as_ref(),
                    )
                    .await;
                self.append_mcp_availability_prompt(
                    &mut sys_prompt,
                    enable_mcp,
                    attached_mcp,
                    total_mcp,
                )
                .await;
                self.conversations
                    .write()
                    .await
                    .insert(conversation_id.clone(), conversation.clone());
                let _ = self.persist_conversation(&conversation).await;
                self.emit_conversation(&conversation).await;
            }

            let ctx_tokens = Self::estimate_prompt_tokens(&sys_prompt, &tool_defs, &conversation.messages);
            self.emit_telemetry(AgentTelemetryEvent {
                conversation_id: conversation_id.clone(),
                model_state: "thinking".to_string(),
                tokens_generated: 0,
                tokens_per_sec: 0.0,
                context_tokens: ctx_tokens,
                context_limit: effective_ctx,
            })
            .await;

            let masked_contents =
                masked_contents_for_llm(&conversation.messages, TERMINAL_OBSERVATION_WINDOW);
            let mut llm_messages = build_llm_messages_from_conversation(
                &sys_prompt,
                &conversation.messages,
                &masked_contents,
                active_image_start,
            );

            if !llm_messages.iter().any(|m| matches!(m.role, MessageRole::User)) {
                llm_messages.insert(
                    1.min(llm_messages.len()),
                    ChatMessage {
                        role: MessageRole::User,
                        content: "Continue executing the task based on the context and tool results."
                            .to_string(),
                        images: vec![],
                        reasoning_content: None,
                        name: None,
                        tool_calls: None,
                        tool_call_id: None,
                    },
                );
            }

            if let Some(ref_block) = self
                .build_referenced_conversations_block(&referenced_conversations)
                .await
            {
                let insert_pos = llm_messages
                    .iter()
                    .rposition(|m| matches!(m.role, MessageRole::User))
                    .unwrap_or_else(|| 1.min(llm_messages.len()));
                llm_messages.insert(
                    insert_pos,
                    ChatMessage {
                        role: MessageRole::User,
                        content: ref_block,
                        images: vec![],
                        reasoning_content: None,
                        name: None,
                        tool_calls: None,
                        tool_call_id: None,
                    },
                );
            }

            let request_images: Vec<String> = llm_messages
                .iter()
                .flat_map(|m| m.images.clone())
                .collect();

            let has_request_images = !request_images.is_empty();

            // Only send reasoning_effort to models detected as reasoning-capable,
            // and only for a valid per-conversation level.
            let model_supports_reasoning = provider
                .models
                .iter()
                .find(|m| m.id == chosen_model)
                .map(|m| m.supports_reasoning)
                .unwrap_or(false);
            let reasoning_effort = if model_supports_reasoning {
                conversation
                    .reasoning_effort
                    .as_deref()
                    .filter(|v| matches!(*v, "low" | "medium" | "high"))
                    .map(str::to_string)
            } else {
                None
            };

            let llm_request = ChatCompletionRequest {
                model: chosen_model.clone(),
                messages: llm_messages,
                images: request_images,
                temperature: if llm_config.inherit_model_settings {
                    None
                } else {
                    llm_config.temperature
                },
                max_tokens: llm_config.max_tokens,
                stream: Some(agent_config.enable_streaming),
                tools: if tool_defs.is_empty() { None } else { Some(tool_defs.clone()) },
                tool_choice: None,
                top_p: None,
                frequency_penalty: None,
                presence_penalty: None,
                stop: None,
                reasoning_effort,
            };

            // PreInvocation hooks gate the model call (fail-closed).
            let mut pre_invocation_payload =
                serde_json::json!({ "conversationId": conversation_id, "model": chosen_model.clone() });
            for outcome in self
                .skill_manager
                .run_lifecycle_hooks(
                    "PreInvocation",
                    "",
                    &mut pre_invocation_payload,
                    conversation.workspace_path.as_deref(),
                )
                .await
            {
                match outcome {
                    HookOutcome::Passed | HookOutcome::UpdatedArgs { .. } => {}
                    HookOutcome::CheckFailed { output } | HookOutcome::Broken { reason: output } => {
                        return self
                            .fail_task(
                                &task_id,
                                anyhow::anyhow!("Blocked by PreInvocation hook: {output}"),
                            )
                            .await;
                    }
                }
            }

            let assistant_msg_id = Uuid::new_v4().to_string();
            let mut full_content = String::new();
            let mut full_reasoning = String::new();
            let mut native_tool_calls: Vec<ToolCall> = Vec::new();

            if agent_config.enable_streaming {
                let mut acc_content = String::new();
                let mut acc_reasoning = String::new();
                let mut acc_tools: HashMap<u32, ToolCall> = HashMap::new();
                let handle_opt = self.app_handle.read().await.clone();
                let conv_id_clone = conversation_id.clone();
                let msg_id_clone = assistant_msg_id.clone();
                let convs_map = self.conversations.clone();
                let stream_start = std::time::Instant::now();
                let mut stream_tokens: u64 = 0;

                let stream_fut = self
                    .llm_providers
                    .stream_chat_completion_with_provider(
                        effective_provider_id.as_deref(),
                        llm_request,
                        |chunk| {
                        let chunk_tps = chunk
                            .timings
                            .as_ref()
                            .and_then(|t| t.get("predicted_per_second"))
                            .and_then(|v| v.as_f64());
                        let usage_prompt = chunk
                            .usage
                            .as_ref()
                            .map(|u| u.prompt_tokens as usize);
                        if let Some(choice) = chunk.choices.first() {
                            let content_delta = choice.delta.content.clone().unwrap_or_default();
                            let reasoning_delta = choice.delta.reasoning_content.clone().unwrap_or_default();

                            if !content_delta.is_empty() {
                                acc_content.push_str(&content_delta);
                                stream_tokens += 1;
                            }
                            if !reasoning_delta.is_empty() {
                                acc_reasoning.push_str(&reasoning_delta);
                                stream_tokens += 1;
                            }
                            if let Some(tc_deltas) = &choice.delta.tool_calls {
                                if !tc_deltas.is_empty() {
                                    stream_tokens += 1;
                                }
                                for d in tc_deltas {
                                    let entry = acc_tools.entry(d.index).or_insert_with(|| ToolCall {
                                        id: d.id.clone().unwrap_or_else(|| format!("call_{}", d.index)),
                                        r#type: d.r#type.clone().unwrap_or_else(|| "function".to_string()),
                                        function: crate::llm::ToolFunction::default(),
                                    });
                                    if let Some(id) = &d.id {
                                        entry.id = id.clone();
                                    }
                                    if let Some(f) = &d.function {
                                        if let Some(name) = &f.name {
                                            entry.function.name.push_str(name);
                                        }
                                        if let Some(args) = &f.arguments {
                                            entry.function.arguments.push_str(args);
                                        }
                                    }
                                }
                            }

                            if !content_delta.is_empty() || !reasoning_delta.is_empty() {
                                if let Ok(mut guard) = convs_map.try_write() {
                                    if let Some(c) = guard.get_mut(&conv_id_clone) {
                                        if let Some(existing) = c.messages.iter_mut().find(|m| m.id == msg_id_clone) {
                                            existing.content = acc_content.clone();
                                            existing.reasoning_content = if acc_reasoning.is_empty() {
                                                None
                                            } else {
                                                Some(acc_reasoning.clone())
                                            };
                                        } else {
                                            c.messages.push(ConversationMessage {
                                                id: msg_id_clone.clone(),
                                                role: "assistant".to_string(),
                                                content: acc_content.clone(),
                                                images: vec![],
                                                reasoning_content: if acc_reasoning.is_empty() {
                                                    None
                                                } else {
                                                    Some(acc_reasoning.clone())
                                                },
                                                created_at: Utc::now(),
                                                tool_calls: None,
                                                tool_call_id: None,
                                                tool_name: None,
                                            });
                                        }
                                    }
                                }
                                if let Some(h) = &handle_opt {
                                    let _ = h.emit(
                                        "agent-stream-delta",
                                        serde_json::json!({
                                            "conversation_id": conv_id_clone,
                                            "message_id": msg_id_clone,
                                            "content_delta": content_delta,
                                            "reasoning_delta": reasoning_delta,
                                        }),
                                    );
                                    if stream_tokens % 4 == 1 || chunk_tps.is_some() || usage_prompt.is_some() {
                                        let elapsed = stream_start.elapsed().as_secs_f64().max(0.1);
                                        let tps = chunk_tps.unwrap_or_else(|| stream_tokens as f64 / elapsed);
                                        let state = if !reasoning_delta.is_empty() && content_delta.is_empty() {
                                            "thinking"
                                        } else {
                                            "generating"
                                        };
                                        let _ = h.emit(
                                            "agent-telemetry",
                                            AgentTelemetryEvent {
                                                conversation_id: conv_id_clone.clone(),
                                                model_state: state.to_string(),
                                                tokens_generated: stream_tokens,
                                                tokens_per_sec: tps,
                                                context_tokens: usage_prompt
                                                    .unwrap_or(ctx_tokens)
                                                    .saturating_add(stream_tokens as usize),
                                                context_limit: effective_ctx,
                                            },
                                        );
                                    }
                                }
                            }
                        }
                    });

                let stream_res = tokio::select! {
                    biased;
                    _ = cancel_token.cancelled() => {
                        return Ok("Cancelled".to_string());
                    }
                    res = stream_fut => res,
                };

                if let Err(e) = stream_res {
                    let err = self
                        .recover_if_image_error(&mut conversation, active_image_start, has_request_images, e)
                        .await;
                    return self.fail_task(&task_id, err).await;
                }

                full_content = acc_content;
                full_reasoning = acc_reasoning;
                let mut sorted: Vec<(u32, ToolCall)> = acc_tools.drain().collect();
                sorted.sort_by_key(|(idx, _)| *idx);
                native_tool_calls = sorted.into_iter().map(|(_, tc)| tc).collect();
            } else {
                let completion_res = tokio::select! {
                    biased;
                    _ = cancel_token.cancelled() => {
                        return Ok("Cancelled".to_string());
                    }
                    res = self
                        .llm_providers
                        .chat_completion_with_provider(effective_provider_id.as_deref(), llm_request) => res,
                };
                match completion_res {
                    Ok(resp) => {
                        if let Some(choice) = resp.choices.first() {
                            full_content = choice.message.content.clone();
                            full_reasoning = choice.message.reasoning_content.clone().unwrap_or_default();
                            native_tool_calls = choice.message.tool_calls.clone().unwrap_or_default();
                        }
                    }
                    Err(e) => {
                        let err = self
                            .recover_if_image_error(&mut conversation, active_image_start, has_request_images, e)
                            .await;
                        return self.fail_task(&task_id, err).await;
                    }
                }
            }

            // Fallback XML/JSON tool-call parser if native tool_calls is empty
            let tool_calls = if native_tool_calls.is_empty() {
                let (cleaned, parsed) = LLMProviderManager::parse_fallback_tool_calls(&full_content);
                if !parsed.is_empty() {
                    full_content = cleaned;
                }
                parsed
            } else {
                native_tool_calls
            };

            let assistant_message = ConversationMessage {
                id: assistant_msg_id.clone(),
                role: "assistant".to_string(),
                content: full_content.clone(),
                images: vec![],
                reasoning_content: if full_reasoning.is_empty() {
                    None
                } else {
                    Some(full_reasoning)
                },
                created_at: Utc::now(),
                tool_calls: if tool_calls.is_empty() {
                    None
                } else {
                    Some(
                        tool_calls
                            .iter()
                            .filter_map(|c| serde_json::to_value(c).ok())
                            .collect(),
                    )
                },
                tool_call_id: None,
                tool_name: None,
            };
            if let Some(existing) = conversation.messages.iter_mut().find(|m| m.id == assistant_msg_id) {
                *existing = assistant_message;
            } else {
                conversation.messages.push(assistant_message);
            }
            conversation.updated_at = Utc::now();
            self.conversations
                .write()
                .await
                .insert(conversation_id.clone(), conversation.clone());
            let _ = self.persist_conversation(&conversation).await;
            self.emit_conversation(&conversation).await;

            // Treat repeated empty, tool-free responses as a stalled turn. The
            // existing bounded retry is the stall guard; keep its final fallback
            // distinct from a run that merely reaches the configured iteration cap.
            if tool_calls.is_empty() {
                if full_content.trim().is_empty() {
                    if should_retry_unproductive_response(
                        &full_content,
                        tool_calls.len(),
                        empty_response_retries,
                    ) {
                        empty_response_retries += 1;
                        conversation.messages.push(ConversationMessage {
                            id: Uuid::new_v4().to_string(),
                            role: "user".to_string(),
                            content: "[System: Your previous response was cut off mid-thought with no output or tool call. Keep reasoning brief and immediately emit your next tool call (split large file writes into small write_file + Append=true chunks) or your final response.]".to_string(),
                            images: vec![],
                            reasoning_content: None,
                            created_at: Utc::now(),
                            tool_calls: None,
                            tool_call_id: None,
                            tool_name: None,
                        });
                        conversation.updated_at = Utc::now();
                        self.conversations
                            .write()
                            .await
                            .insert(conversation_id.clone(), conversation.clone());
                        let _ = self.persist_conversation(&conversation).await;
                        self.emit_conversation(&conversation).await;
                        continue;
                    }
                    let fallback = format!(
                        "⚠️ Agent stalled after {} consecutive empty responses with no text or tool calls. The task was stopped to avoid wasting iterations. Reply `continue` or compact context.",
                        EMPTY_RESPONSE_RETRY_LIMIT + 1
                    );
                    if let Some(m) = conversation.messages.iter_mut().find(|m| m.id == assistant_msg_id) {
                        m.content = fallback.clone();
                    }
                    full_content = fallback;
                    self.conversations
                        .write()
                        .await
                        .insert(conversation_id.clone(), conversation.clone());
                    let _ = self.persist_conversation(&conversation).await;
                    self.emit_conversation(&conversation).await;
                }

                // If the user sent a live mid-turn steering message while this
                // response was streaming, keep the turn alive to answer it now.
                if self
                    .drain_steering_messages(
                        &conversation_id,
                        &mut conversation,
                        iteration,
                        &mut iteration_limit,
                        effective_max_iterations,
                    )
                    .await
                {
                    let (refreshed_tools, refreshed_attached, refreshed_total) = self
                        .build_tool_definitions_for_request(
                            enable_write,
                            enable_mcp,
                            &conversation,
                            slash_command.as_ref(),
                        )
                        .await;
                    tool_defs = refreshed_tools;
                    attached_mcp = refreshed_attached;
                    total_mcp = refreshed_total;
                    sys_prompt = self
                        .build_system_prompt_with_slash(
                            &conversation,
                            system_prompt_extra.as_deref(),
                            slash_command.as_ref(),
                        )
                        .await;
                    self.append_mcp_availability_prompt(
                        &mut sys_prompt,
                        enable_mcp,
                        attached_mcp,
                        total_mcp,
                    )
                    .await;
                    iteration += 1;
                    continue;
                }

                self.emit_telemetry(AgentTelemetryEvent {
                    conversation_id: conversation_id.clone(),
                    model_state: "ready".to_string(),
                    tokens_generated: 0,
                    tokens_per_sec: 0.0,
                    context_tokens: Self::estimate_prompt_tokens(&sys_prompt, &tool_defs, &conversation.messages),
                    context_limit: effective_ctx,
                })
                .await;

                // Stop hook: before marking the task complete, ask hooks whether
                // the agent may stop. Exit 2 = continue with feedback; anything
                // else broken = warn + allow stop.
                if tool_calls.is_empty() {
                    let ws = conversation.workspace_path.as_deref();
                    let mut stop_payload = serde_json::json!({});
                    let outcomes = self
                        .skill_manager
                        .run_lifecycle_hooks("Stop", "", &mut stop_payload, ws)
                        .await;
                    let mut stop_feedback = String::new();
                    let mut should_continue = false;
                    for outcome in outcomes {
                        match outcome {
                            HookOutcome::Passed | HookOutcome::UpdatedArgs { .. } => {}
                            HookOutcome::CheckFailed { output } => {
                                should_continue = true;
                                if !output.is_empty() {
                                    stop_feedback.push_str(&output);
                                    stop_feedback.push('\n');
                                }
                            }
                            HookOutcome::Broken { reason } => {
                                tracing::warn!(
                                    "Stop hook broken: {}",
                                    reason
                                );
                            }
                        }
                    }
                    if should_continue {
                        if stop_hook_continuations >= STOP_HOOK_MAX_CONTINUATIONS {
                            tracing::warn!(
                                "Stop hook requested continuation but cap of {} reached; allowing stop",
                                STOP_HOOK_MAX_CONTINUATIONS
                            );
                        } else {
                            stop_hook_continuations += 1;
                            let feedback = if stop_feedback.is_empty() {
                                "[Stop hook] requested continuation.".to_string()
                            } else {
                                format!("[Stop hook] {}", stop_feedback.trim())
                            };
                            conversation.messages.push(ConversationMessage {
                                id: Uuid::new_v4().to_string(),
                                role: "user".to_string(),
                                content: feedback,
                                images: vec![],
                                reasoning_content: None,
                                created_at: Utc::now(),
                                tool_calls: None,
                                tool_call_id: None,
                                tool_name: None,
                            });
                            conversation.updated_at = Utc::now();
                            self.conversations
                                .write()
                                .await
                                .insert(conversation_id.clone(), conversation.clone());
                            let _ = self.persist_conversation(&conversation).await;
                            self.emit_conversation(&conversation).await;
                            continue;
                        }
                    }
                }

                let mut completion_nudges: Vec<&str> = Vec::new();
                if slash_kind == Some(SlashCommandKind::Schedule) {
                    let created_in_turn = self
                        .config
                        .get()
                        .await
                        .workspace
                        .scheduled_tasks
                        .iter()
                        .any(|t| {
                            t.conversation_id.as_deref() == Some(conversation_id.as_str())
                                && !initial_scheduled_ids.contains(&t.id)
                        });
                    if !created_in_turn {
                        completion_nudges.push(
                            "[System Note: /schedule mode completed, but you did not call the schedule tool to create a scheduled task in this conversation. To register it, specify a cron expression or duration and confirm the approval prompt.]",
                        );
                    }
                }
                if slash_kind == Some(SlashCommandKind::Learn) && !gated_file_write_succeeded {
                    completion_nudges.push(
                        "[System Note: /learn mode completed, but no gated file write (write_file/edit_file) succeeded in this task. To persist a rule or skill within file-boundary policy, write it using write_file to .agents/rules/ or a SKILL.md path.]",
                    );
                }
                if !completion_nudges.is_empty() {
                    let suffix = completion_nudges.join("\n\n");
                    if !full_content.is_empty() {
                        full_content.push_str("\n\n");
                    }
                    full_content.push_str(&suffix);
                    if let Some(m) = conversation.messages.iter_mut().find(|m| m.id == assistant_msg_id) {
                        m.content = full_content.clone();
                    }
                    conversation.updated_at = Utc::now();
                    self.conversations
                        .write()
                        .await
                        .insert(conversation_id.clone(), conversation.clone());
                    let _ = self.persist_conversation(&conversation).await;
                    self.emit_conversation(&conversation).await;
                }

                self.run_session_end_hooks(&conversation_id, conversation.workspace_path.as_deref())
                    .await;

                let mut tasks = self.tasks.write().await;
                if let Some(task) = tasks.get_mut(&task_id) {
                    task.status = AgentTaskStatus::Completed;
                    task.result = Some(full_content.clone());
                    task.updated_at = Utc::now();
                    if let Some(handle) = self.app_handle.read().await.as_ref() {
                        let _ = handle.emit("agent-task-update", task.clone());
                    }
                }
                return Ok(full_content);
            }
            empty_response_retries = 0;

            self.emit_telemetry(AgentTelemetryEvent {
                conversation_id: conversation_id.clone(),
                model_state: "tooling".to_string(),
                tokens_generated: 0,
                tokens_per_sec: 0.0,
                context_tokens: Self::estimate_prompt_tokens(&sys_prompt, &tool_defs, &conversation.messages),
                context_limit: effective_ctx,
            })
            .await;

            // Execute each tool call, checking the runtime stop gate before
            // every single queued call so a mid-batch cancel halts immediately.
            let tool_timeout = std::time::Duration::from_secs(agent_config.tool_timeout_seconds.max(1));
            let mut refresh_dynamic_surface = false;
            // Parallel pre-dispatch: the leading run of read-only calls executes
            // concurrently. It stops at the first mutating/other call, so every
            // read after a write still runs after it (read-after-write order).
            // Keyed by batch position, not call id: some local servers send
            // empty or repeated ids.
            let mut prefetched: HashMap<usize, String> = HashMap::new();
            {
                let leading: Vec<(usize, String, serde_json::Value)> = tool_calls
                    .iter()
                    .enumerate()
                    .take(leading_read_only_len(&tool_calls))
                    .filter_map(|(i, tc)| {
                        let args = serde_json::from_str::<serde_json::Value>(&tc.function.arguments).ok()?;
                        Some((i, tc.function.name.clone(), args))
                    })
                    .collect();
                if leading.len() >= 2 {
                    let cid = &conversation_id;
                    let tid = &task_id;
                    let ws = conversation.workspace_path.as_deref();
                    let timeout_secs = agent_config.tool_timeout_seconds;
                    let futs = leading.into_iter().map(|(id, name, args)| async move {
                        let out = match tokio::time::timeout(
                            tool_timeout,
                            self.execute_tool(cid, tid, ws, &name, args, enable_write, enable_mcp),
                        )
                        .await
                        {
                            Ok(out) => out,
                            Err(_) => format!("Tool '{}' timed out after {} seconds.", name, timeout_secs),
                        };
                        (id, out)
                    });
                    tokio::select! {
                        biased;
                        _ = cancel_token.cancelled() => {
                            return Ok("Cancelled".to_string());
                        }
                        results = futures_util::future::join_all(futs) => {
                            prefetched.extend(results);
                        }
                    }
                }
            }
            let n_calls = tool_calls.len();
            for (call_idx, tc) in tool_calls.into_iter().enumerate() {
                if cancel_token.is_cancelled()
                    || self
                        .tasks
                        .read()
                        .await
                        .get(&task_id)
                        .is_some_and(|t| t.status == AgentTaskStatus::Cancelled)
                {
                    return Ok("Cancelled".to_string());
                }
                if tc.function.name == "search_mcp_tools"
                    || tc.function.name == "open_terminal"
                    || tc.function.name == "open_browser"
                    || is_terminal_pack_tool(&tc.function.name)
                    || is_orchestration_pack_tool(&tc.function.name)
                {
                    refresh_dynamic_surface = true;
                }
                let parsed_args = serde_json::from_str::<serde_json::Value>(&tc.function.arguments);
                let result_str = match parsed_args {
                    Err(parse_err) => format!(
                        "Error: Invalid or truncated JSON arguments for tool '{}' (likely hit max_tokens while generating a large payload). Split large writes into smaller write_file + Append=true chunks or increase max_tokens in Settings. Parse error: {}",
                        tc.function.name, parse_err
                    ),
                    Ok(args) => {
                        let target_path = args
                            .get("Path")
                            .or_else(|| args.get("path"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        let is_interactive_write = (tc.function.name == "write_file"
                            && args
                                .get("ArtifactMetadata")
                                .and_then(|m| m.get("RequestFeedback"))
                                .and_then(|v| v.as_bool())
                                == Some(true))
                            || is_forced_plan_review_write(
                                slash_command.as_ref(),
                                &tc.function.name,
                                &args,
                            );
                        // Subagent tool flags gate dispatch here, not just the
                        // tool list: a model can still request a tool by name.
                        let tool_fut = async {
                            if !enable_write
                                && matches!(
                                    tc.function.name.as_str(),
                                    "write_file"
                                        | "edit_file"
                                        | "run_command"
                                        | "open_terminal"
                                        | "write_terminal"
                                        | "manage_task"
                                        | "schedule"
                                )
                            {
                                return format!(
                                    "Error: tool '{}' is disabled for this subagent (read-only mode).",
                                    tc.function.name
                                );
                            }
                            if !enable_mcp
                                && (tc.function.name.starts_with("mcp__")
                                    || tc.function.name == "search_mcp_tools")
                            {
                                return format!(
                                    "Error: tool '{}' is disabled for this subagent (no MCP access).",
                                    tc.function.name
                                );
                            }
                            self.execute_tool(
                                &conversation_id,
                                &task_id,
                                conversation.workspace_path.as_deref(),
                                &tc.function.name,
                                args,
                                enable_write,
                                enable_mcp,
                            )
                            .await
                        };
                        // These tools have their own bounded internal waits
                        // (approval timeouts, wait_ms, 120s web approval), so
                        // the outer tool timeout would fire while a human is
                        // still answering or a background task is still valid.
                        let mut out = if let Some(pre) = prefetched.remove(&call_idx) {
                            pre
                        } else if tc.function.name == "ask_question"
                            || is_interactive_write
                            || tc.function.name == "run_command"
                            || tc.function.name == "search_web"
                            || tc.function.name == "fetch_url"
                        {
                            tokio::select! {
                                biased;
                                _ = cancel_token.cancelled() => {
                                    return Ok("Cancelled".to_string());
                                }
                                res = tool_fut => res,
                            }
                        } else {
                            tokio::select! {
                                biased;
                                _ = cancel_token.cancelled() => {
                                    return Ok("Cancelled".to_string());
                                }
                                res = tokio::time::timeout(tool_timeout, tool_fut) => match res {
                                    Ok(res) => res,
                                    Err(_) => format!(
                                        "Tool '{}' timed out after {} seconds.",
                                        tc.function.name, agent_config.tool_timeout_seconds
                                    ),
                                }
                            }
                        };
                        if cancel_token.is_cancelled() {
                            return Ok("Cancelled".to_string());
                        }
                        if !is_loop_guard_exempt_tool(&tc.function.name) {
                            if let Some(nudge) =
                                loop_detector.record(&tc.function.name, &tc.function.arguments, &out)
                            {
                                out.push_str(&nudge);
                            }
                        }

                        if tc.function.name == "write_file" || tc.function.name == "edit_file" {
                            if is_gated_file_write_success(&out) {
                                gated_file_write_succeeded = true;
                            }
                            if target_path.ends_with("plan.md") || target_path.ends_with("task.md")
                            {
                                edits_since_plan_update = 0;
                            } else {
                                edits_since_plan_update += 1;
                                if edits_since_plan_update >= 3 {
                                    let brain_plan =
                                        AgentEngineInner::brain_dir(&conversation_id).join("plan.md");
                                    let ws_plan = conversation
                                        .workspace_path
                                        .as_deref()
                                        .map(|w| std::path::PathBuf::from(w).join("plan.md"));
                                    if brain_plan.is_file()
                                        || ws_plan.as_ref().is_some_and(|p| p.is_file())
                                    {
                                        out.push_str(
                                            "\n\n[Plan Progress Reminder: Update plan.md and task.md NOW with edit_file to mark completed items [x] before making more code edits.]",
                                        );
                                        edits_since_plan_update = 0;
                                    }
                                }
                            }
                        }
                        out
                    }
                };

                let mut attached_tool_images: Vec<String> = Vec::new();
                let mut final_result_str = result_str;
                if tc.function.name == "capture_terminal_image" {
                    let chosen_supports_vision = provider
                        .models
                        .iter()
                        .find(|m| m.id == chosen_model)
                        .is_some_and(|m| m.supports_vision);
                    if let Ok(mut parsed) = serde_json::from_str::<serde_json::Value>(&final_result_str) {
                        if parsed.get("status").and_then(|v| v.as_str()) == Some("available") {
                            let mut attached = false;
                            if chosen_supports_vision {
                                if let Some(path_str) = parsed.get("path").and_then(|v| v.as_str()) {
                                    let capture_root = AgentEngineInner::brain_dir(&conversation_id)
                                        .join("terminal-captures");
                                    let candidate = std::path::PathBuf::from(path_str);
                                    let is_direct_child = candidate.parent()
                                        == Some(capture_root.as_path())
                                        && matches!(
                                            candidate.components().next_back(),
                                            Some(std::path::Component::Normal(_))
                                        );
                                    if is_direct_child {
                                        if let Ok(bytes) = tokio::fs::read(&candidate).await {
                                            if bytes.len() <= 6 * 1024 * 1024 {
                                                use base64::Engine as _;
                                                let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
                                                attached_tool_images.push(format!("data:image/png;base64,{encoded}"));
                                                // Keep only the newest terminal capture image attached in this turn.
                                                for prev in conversation.messages[active_image_start..].iter_mut() {
                                                    if prev.role == "tool"
                                                        && prev.tool_name.as_deref() == Some("capture_terminal_image")
                                                    {
                                                        prev.images.clear();
                                                    }
                                                }
                                                attached = true;
                                            }
                                        }
                                    }
                                }
                            }
                            if let Some(obj) = parsed.as_object_mut() {
                                obj.insert("vision_attached".to_string(), serde_json::Value::Bool(attached));
                                if let Ok(updated) = serde_json::to_string(&parsed) {
                                    final_result_str = updated;
                                }
                            }
                        }
                    }
                }

                conversation.messages.push(ConversationMessage {
                    id: Uuid::new_v4().to_string(),
                    role: "tool".to_string(),
                    content: final_result_str,
                    images: attached_tool_images,
                    reasoning_content: None,
                    created_at: Utc::now(),
                    tool_calls: None,
                    tool_call_id: Some(tc.id),
                    tool_name: Some(tc.function.name),
                });
                conversation.updated_at = Utc::now();
                self.conversations
                    .write()
                    .await
                    .insert(conversation_id.clone(), conversation.clone());
                // shortcut: disk save once per batch, not per call; a crash mid-batch loses that batch, move to append-only transcript if saves still dominate.
                if call_idx + 1 == n_calls {
                    let _ = self.persist_conversation(&conversation).await;
                }
                self.emit_conversation(&conversation).await;
            }
            if refresh_dynamic_surface {
                let (refreshed_tools, refreshed_attached, refreshed_total) = self
                    .build_tool_definitions_for_request(
                        enable_write,
                        enable_mcp,
                        &conversation,
                        slash_command.as_ref(),
                    )
                    .await;
                tool_defs = refreshed_tools;
                attached_mcp = refreshed_attached;
                total_mcp = refreshed_total;
                sys_prompt = self
                    .build_system_prompt_with_slash(
                        &conversation,
                        system_prompt_extra.as_deref(),
                        slash_command.as_ref(),
                    )
                    .await;
                self.append_mcp_availability_prompt(
                    &mut sys_prompt,
                    enable_mcp,
                    attached_mcp,
                    total_mcp,
                )
                .await;
            }

            // PostInvocation hooks observe finished tool calls (warn only).
            let mut post_invocation_payload = serde_json::json!({
                "conversationId": conversation_id,
                "iteration": iteration,
                "toolCalls": n_calls,
            });
            for outcome in self
                .skill_manager
                .run_lifecycle_hooks(
                    "PostInvocation",
                    "",
                    &mut post_invocation_payload,
                    conversation.workspace_path.as_deref(),
                )
                .await
            {
                if let HookOutcome::Broken { reason } = outcome {
                    tracing::warn!("PostInvocation hook broken: {reason}");
                }
            }

            iteration += 1;
        }

        let msg = format!(
            "⚠️ Paused after {} iterations (Max Iterations limit reached). Reply `continue` to keep going, or raise Max Iterations in Settings → Agent & Preferences.",
            iteration_limit
        );
        conversation.messages.push(ConversationMessage {
            id: Uuid::new_v4().to_string(),
            role: "assistant".to_string(),
            content: msg.clone(),
            images: vec![],
            reasoning_content: None,
            created_at: Utc::now(),
            tool_calls: None,
            tool_call_id: None,
            tool_name: None,
        });
        conversation.updated_at = Utc::now();
        self.conversations
            .write()
            .await
            .insert(conversation_id.clone(), conversation.clone());
        let _ = self.persist_conversation(&conversation).await;
        self.emit_conversation(&conversation).await;

        self.run_session_end_hooks(&conversation_id, conversation.workspace_path.as_deref())
            .await;

        let mut tasks = self.tasks.write().await;
        if let Some(task) = tasks.get_mut(&task_id) {
            task.status = AgentTaskStatus::Completed;
            task.result = Some(msg.clone());
            task.updated_at = Utc::now();
            if let Some(handle) = self.app_handle.read().await.as_ref() {
                let _ = handle.emit("agent-task-update", task.clone());
            }
        }
        Ok(msg)
    }

    /// SessionEnd hooks: observe-only (warn on broken, never block).
    /// Fired on natural completion and on failure alike.
    async fn run_session_end_hooks(&self, conversation_id: &str, workspace_path: Option<&str>) {
        let mut payload = serde_json::json!({ "conversationId": conversation_id });
        for outcome in self
            .skill_manager
            .run_lifecycle_hooks("SessionEnd", "", &mut payload, workspace_path)
            .await
        {
            if let HookOutcome::Broken { reason } = outcome {
                tracing::warn!("SessionEnd hook broken: {reason}");
            }
        }
    }

    async fn fail_task(&self, task_id: &str, err: anyhow::Error) -> Result<String> {
        let conversation_id = {
            let tasks = self.tasks.read().await;
            tasks.get(task_id).map(|t| t.conversation_id.clone())
        };
        if let Some(conversation_id) = conversation_id {
            let workspace_path = self
                .conversations
                .read()
                .await
                .get(&conversation_id)
                .and_then(|c| c.workspace_path.clone());
            self.run_session_end_hooks(&conversation_id, workspace_path.as_deref())
                .await;
        }
        let mut tasks = self.tasks.write().await;
        if let Some(task) = tasks.get_mut(task_id) {
            task.status = AgentTaskStatus::Failed;
            task.error = Some(err.to_string());
            task.updated_at = Utc::now();
            if let Some(handle) = self.app_handle.read().await.as_ref() {
                let _ = handle.emit("agent-task-update", task.clone());
            }
        }
        Err(err)
    }

    async fn run_subagent(
        &self,
        parent_conversation_id: &str,
        parent_task_id: &str,
        workspace_path: Option<&str>,
        type_name: &str,
        role: &str,
        prompt: &str,
        model: Option<String>,
        enable_write: bool,
        enable_mcp: bool,
    ) -> String {
        let agent_cfg = self.config.get_agent_config().await;
        let running_count = self
            .subagents
            .read()
            .await
            .values()
            .filter(|s| s.status == "running")
            .count() as u32;
        if running_count >= agent_cfg.max_subagents {
            return format!(
                "Cannot invoke subagent: maximum concurrent subagents ({}) reached.",
                agent_cfg.max_subagents
            );
        }

        let def = self.subagent_defs.read().await.get(type_name).cloned().unwrap_or(SubagentDefinition {
            name: type_name.to_string(),
            description: role.to_string(),
            system_prompt: format!("You are a {} subagent.", role),
            enable_write_tools: false,
            enable_mcp_tools: false,
        });

        // Clamp child flags to the caller's flags: a subagent can never exceed
        // its parent's permissions, only narrow them.
        let enable_write = enable_write && def.enable_write_tools;
        let enable_mcp = enable_mcp && def.enable_mcp_tools;

        // Inherit the parent's project so the subagent resolves the same
        // permission preset and file boundary as its parent.
        let parent = self
            .conversations
            .read()
            .await
            .get(parent_conversation_id)
            .cloned();

        let conv_id = Uuid::new_v4().to_string();
        let conv = Conversation {
            id: conv_id.clone(),
            title: format!("[Subagent: {}] {}", role, prompt.chars().take(30).collect::<String>()),
            messages: vec![],
            archived_messages: Vec::new(),
            created_at: Utc::now(),
            updated_at: Utc::now(),
            system_prompt: Some(def.system_prompt.clone()),
            provider_id: None,
            model: model.clone(),
            workspace_path: workspace_path.map(|s| s.to_string()),
            project_id: parent.as_ref().and_then(|p| p.project_id.clone()),
            worktree_mode: parent.as_ref().and_then(|p| p.worktree_mode.clone()),
            worktree_paths: parent
                .as_ref()
                .map(|p| p.worktree_paths.clone())
                .unwrap_or_default(),
            files_changed: Vec::new(),
            subagents: Vec::new(),
            background_tasks: Vec::new(),
            acceptance_criteria: Vec::new(),
            compacted_summary: None,
            referenced_conversation_ids: Vec::new(),
            reasoning_effort: None,
        };
        self.conversations.write().await.insert(conv_id.clone(), conv);
        self.conversation_parents
            .write()
            .await
            .insert(conv_id.clone(), parent_conversation_id.to_string());
        self.subagents.write().await.insert(
            conv_id.clone(),
            SubagentInfo {
                conversation_id: conv_id.clone(),
                type_name: type_name.to_string(),
                role: role.to_string(),
                status: "running".to_string(),
            },
        );
        // Immediately sync the parent conversation so the UI sidebar badge updates
        // before the subagent starts running.
        self.sync_conversation_telemetry(parent_conversation_id).await;

        let task_id = Uuid::new_v4().to_string();
        let child_token = self.task_cancel_token(parent_task_id).await.child_token();
        self.task_cancel_tokens
            .write()
            .await
            .insert(task_id.clone(), child_token);
        let task = AgentTask {
            id: task_id.clone(),
            conversation_id: conv_id.clone(),
            prompt: prompt.to_string(),
            slash_command: None,
            status: AgentTaskStatus::Pending,
            created_at: Utc::now(),
            updated_at: Utc::now(),
            iterations: 0,
            max_iterations: 20,
            result: None,
            error: None,
        };
        self.tasks.write().await.insert(task_id.clone(), task);

        let res = Box::pin(self.run_agent_loop(
            task_id.clone(),
            prompt.to_string(),
            None,
            None,
            model,
            enable_write,
            enable_mcp,
            true,
            Vec::new(),
        ))
        .await;

        self.task_cancel_tokens.write().await.remove(&task_id);
        self.task_approval_timed_out.write().await.remove(&task_id);
        if let Some(info) = self.subagents.write().await.get_mut(&conv_id) {
            info.status = "completed".to_string();
        }
        // Prune completed subagents so the map does not grow unboundedly.
        self.subagents.write().await.retain(|_, v| v.status != "completed");
        // Sync parent conversation so the badge count updates.
        self.sync_conversation_telemetry(parent_conversation_id).await;

        match res {
            Ok(text) => format!("Subagent {} ({}) result:\n{}", conv_id, role, text),
            Err(e) => format!("Subagent {} failed: {}", conv_id, e),
        }
    }

    async fn message_subagent(
        &self,
        parent_task_id: &str,
        conversation_id: &str,
        message: &str,
    ) -> String {
        if !self.conversations.read().await.contains_key(conversation_id) {
            return format!("Subagent conversation not found: {}", conversation_id);
        }
        let task_id = Uuid::new_v4().to_string();
        let child_token = self.task_cancel_token(parent_task_id).await.child_token();
        self.task_cancel_tokens
            .write()
            .await
            .insert(task_id.clone(), child_token);
        let task = AgentTask {
            id: task_id.clone(),
            conversation_id: conversation_id.to_string(),
            prompt: message.to_string(),
            slash_command: None,
            status: AgentTaskStatus::Pending,
            created_at: Utc::now(),
            updated_at: Utc::now(),
            iterations: 0,
            max_iterations: 20,
            result: None,
            error: None,
        };
        self.tasks.write().await.insert(task_id.clone(), task);

        let res = Box::pin(self.run_agent_loop(
            task_id.clone(),
            message.to_string(),
            None,
            None,
            None,
            true,
            true,
            true,
            Vec::new(),
        ))
        .await;
        self.task_cancel_tokens.write().await.remove(&task_id);
        self.task_approval_timed_out.write().await.remove(&task_id);
        match res {
            Ok(text) => text,
            Err(e) => format!("Error: {}", e),
        }
    }

    async fn recover_if_image_error(
        &self,
        conversation: &mut Conversation,
        active_image_start: usize,
        has_request_images: bool,
        err: anyhow::Error,
    ) -> anyhow::Error {
        let msg = err.to_string();
        if !has_request_images || !is_image_request_error(&msg) {
            return err;
        }
        if strip_active_turn_images(&mut conversation.messages, active_image_start) {
            conversation.updated_at = Utc::now();
            self.conversations
                .write()
                .await
                .insert(conversation.id.clone(), conversation.clone());
            let _ = self.persist_conversation(conversation).await;
            self.emit_conversation(conversation).await;
        }
        anyhow::anyhow!(
            "Image rejected by provider ({msg}). The failing image attachment has been cleared from this message so you can retry or continue the conversation."
        )
    }
}

/// Build provider-ready `ChatMessage` list from persisted conversation messages.
/// Keeps `role: "tool"` messages text-only and flushes any tool-attached vision
/// images (e.g. `capture_terminal_image`) into a single `role: "user"` message
/// immediately after the contiguous tool-response batch for OpenAI/Anthropic/Ollama
/// compatibility.
fn build_llm_messages_from_conversation(
    sys_prompt: &str,
    messages: &[ConversationMessage],
    masked_contents: &[std::borrow::Cow<'_, str>],
    active_image_start: usize,
) -> Vec<ChatMessage> {
    let mut llm_messages = vec![ChatMessage {
        role: MessageRole::System,
        content: sys_prompt.to_string(),
        images: vec![],
        reasoning_content: None,
        name: None,
        tool_calls: None,
        tool_call_id: None,
    }];
    let mut pending_tool_images: Vec<String> = Vec::new();
    for (idx, (m, content)) in messages.iter().zip(masked_contents.iter()).enumerate() {
        if m.role == "system" {
            continue;
        }
        if m.role != "tool" && !pending_tool_images.is_empty() {
            llm_messages.push(ChatMessage {
                role: MessageRole::User,
                content: "[Attached image(s) from terminal capture tool]".to_string(),
                images: std::mem::take(&mut pending_tool_images),
                reasoning_content: None,
                name: None,
                tool_calls: None,
                tool_call_id: None,
            });
        }
        let turn_images = if idx >= active_image_start {
            m.images.clone()
        } else {
            vec![]
        };
        if m.role == "tool" {
            if !turn_images.is_empty() {
                pending_tool_images.extend(turn_images);
            }
            llm_messages.push(ChatMessage {
                role: MessageRole::Tool,
                content: content.as_ref().to_string(),
                images: vec![],
                reasoning_content: None,
                name: m.tool_name.clone(),
                tool_calls: None,
                tool_call_id: m.tool_call_id.clone(),
            });
        } else {
            llm_messages.push(ChatMessage {
                role: match m.role.as_str() {
                    "user" => MessageRole::User,
                    "assistant" => MessageRole::Assistant,
                    _ => MessageRole::User,
                },
                content: content.as_ref().to_string(),
                images: turn_images,
                reasoning_content: None,
                name: m.tool_name.clone(),
                tool_calls: m.tool_calls.clone().map(|calls| {
                    calls
                        .into_iter()
                        .filter_map(|v| serde_json::from_value::<ToolCall>(v).ok())
                        .collect()
                }),
                tool_call_id: m.tool_call_id.clone(),
            });
        }
    }
    if !pending_tool_images.is_empty() {
        llm_messages.push(ChatMessage {
            role: MessageRole::User,
            content: "[Attached image(s) from terminal capture tool]".to_string(),
            images: pending_tool_images,
            reasoning_content: None,
            name: None,
            tool_calls: None,
            tool_call_id: None,
        });
    }
    llm_messages
}

/// Returns the starting index of the active user turn so only images from the
/// current turn (and any tool calls within it) are sent to the LLM.
fn active_turn_image_start_index(messages: &[ConversationMessage]) -> usize {
    messages
        .iter()
        .rposition(|m| m.role == "user")
        .unwrap_or(0)
}

fn is_image_request_error(err_msg: &str) -> bool {
    let lower = err_msg.to_ascii_lowercase();
    if lower.contains("could not process image")
        || lower.contains("invalid image")
        || lower.contains("image_url")
        || lower.contains("failed to decode image")
        || lower.contains("unsupported image")
    {
        return true;
    }
    lower.contains("image")
        && (lower.contains("process")
            || lower.contains("decode")
            || lower.contains("format")
            || lower.contains("invalid")
            || lower.contains("corrupt")
            || lower.contains("size")
            || lower.contains("resolution")
            || lower.contains("too large")
            || lower.contains("not supported"))
}

fn strip_active_turn_images(
    messages: &mut [ConversationMessage],
    active_image_start: usize,
) -> bool {
    let mut stripped = false;
    for msg in messages.iter_mut().skip(active_image_start) {
        if !msg.images.is_empty() {
            msg.images.clear();
            if !msg.content.contains("attached image(s) were rejected") {
                if !msg.content.is_empty() {
                    msg.content.push_str("\n\n");
                }
                msg.content.push_str(
                    "[Note: attached image(s) were rejected by the provider and removed so this conversation can continue.]",
                );
            }
            stripped = true;
        }
    }
    stripped
}

#[cfg(test)]
mod tests;


/// Model fallback order: per-turn, conversation, configured default, provider's first model.
impl AgentEngine {
    pub async fn terminal_env(&self, conversation_id: Option<&str>) -> HashMap<String, String> {
        self.inner.terminal_env(conversation_id).await
    }
}

impl AgentEngineInner {
    pub async fn terminal_env(&self, conversation_id: Option<&str>) -> HashMap<String, String> {
        let (conv_model, conv_provider) = match conversation_id {
            Some(id) => self
                .conversations
                .read()
                .await
                .get(id)
                .map(|c| (c.model.clone(), c.provider_id.clone()))
                .unwrap_or_default(),
            None => Default::default(),
        };
        let provider = self.llm_providers.resolve_provider(conv_provider.as_deref()).await;
        pick_model([
            conv_model,
            self.config.get_llm_config().await.default_model,
            provider.as_ref().and_then(|p| p.models.first().map(|m| m.id.clone())),
        ])
        .map(|m| HashMap::from([("SUPERGRAVITY_MODEL".to_string(), m)]))
        .unwrap_or_default()
    }
}

pub(crate) fn pick_model<const N: usize>(candidates: [Option<String>; N]) -> Option<String> {
    candidates.into_iter().flatten().find(|m| !m.trim().is_empty())
}

#[cfg(test)]
mod pick_model_tests {
    #[test]
    fn skips_missing_and_blank_models() {
        assert_eq!(super::pick_model([None, Some(" ".into()), Some("d".into())]), Some("d".into()));
        assert_eq!(super::pick_model::<2>([None, None]), None);
    }
}

// Retry resends a prompt the backend may already have saved; drop that copy and its partial reply.
pub(crate) fn drop_retried_prompt(messages: &mut Vec<ConversationMessage>, prompt: &str) {
    if let Some(i) = messages.iter().rposition(|m| m.role == "user") {
        if messages[i].content == prompt {
            messages.truncate(i);
        }
    }
}

#[cfg(test)]
mod drop_retried_prompt_tests {
    use super::*;
    fn m(role: &str, content: &str) -> ConversationMessage {
        ConversationMessage {
            id: content.into(),
            role: role.into(),
            content: content.into(),
            images: vec![],
            reasoning_content: None,
            created_at: Utc::now(),
            tool_calls: None,
            tool_call_id: None,
            tool_name: None,
        }
    }
    #[test]
    fn drops_saved_prompt_and_reply_only_when_it_matches() {
        let mut v = vec![m("user", "a"), m("assistant", "x"), m("user", "b"), m("assistant", "y")];
        drop_retried_prompt(&mut v, "b");
        assert_eq!(v.iter().map(|x| x.content.as_str()).collect::<Vec<_>>(), ["a", "x"]);
        drop_retried_prompt(&mut v, "never saved");
        assert_eq!(v.len(), 2);
    }
}
