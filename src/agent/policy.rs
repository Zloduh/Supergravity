//! Path boundaries, command allowlist/denylist authorization, internet policy, and cron matching.

use std::path::{Path, PathBuf};

use super::{AgentEngineInner, AgentTaskStatus, ApprovalOutcome};

pub(super) const APPROVAL_TIMEOUT_SECS: u64 = 120;

/// Project override wins when non-empty and not `inherit`; else global.
pub(super) fn resolve_policy_value(project: Option<&str>, global: &str) -> String {
    project
        .filter(|s| !s.is_empty() && *s != "inherit")
        .unwrap_or(global)
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::resolve_policy_value;

    #[test]
    fn project_policy_override_wins_unless_inherit_or_empty() {
        assert_eq!(resolve_policy_value(Some("deny"), "ask"), "deny");
        assert_eq!(resolve_policy_value(Some("inherit"), "allow"), "allow");
        assert_eq!(resolve_policy_value(Some(""), "deny"), "deny");
        assert_eq!(resolve_policy_value(None, "ASK"), "ask");
    }

    #[test]
    fn dotdot_through_missing_dirs_cannot_escape_root() {
        let ws = tempfile::TempDir::new().unwrap();
        let root = ws.path().to_string_lossy().to_string();
        let escape = format!("{root}/nope/../../etc/passwd");
        assert!(!super::path_is_within_root(&escape, &root));
        assert!(super::path_is_within_root(&format!("{root}/a/b/../c.txt"), &root));
    }
}

pub(super) fn path_is_within_scope(path: &str, scope: &str) -> bool {
    !scope.is_empty() && path_is_within_root(path, scope)
}

/// Normalize a path for boundary comparison. Tries `std::fs::canonicalize`
/// first (resolves symlinks and `..` against the real filesystem); when the
/// path does not exist yet (e.g. a file about to be written), canonicalizes
/// its deepest existing ancestor and appends the remaining components
/// lexically, so symlinked prefixes match canonicalized roots.
pub(super) fn normalize_path(path: &str) -> PathBuf {
    if let Ok(canonical) = std::fs::canonicalize(path) {
        return canonical;
    }
    let p = Path::new(path);
    let mut ancestor = p;
    let base = loop {
        if let Ok(canonical) = std::fs::canonicalize(ancestor) {
            break canonical;
        }
        match ancestor.parent() {
            Some(parent) => ancestor = parent,
            None => break PathBuf::new(),
        }
    };
    let mut result = base;
    for component in p.components().skip(ancestor.components().count()) {
        match component {
            std::path::Component::ParentDir => {
                if result.file_name().is_some() {
                    result.pop();
                } else {
                    result.push("..");
                }
            }
            std::path::Component::Normal(c) => result.push(c),
            _ => {}
        }
    }
    result
}

/// Returns true if `target` is within `root`, requiring exact equality or a
/// path separator after the root prefix (so `/workspace/project` does not
/// match `/workspace/project_evil`). Both paths are normalized first, which
/// also defeats `..` traversal.
pub(super) fn path_is_within_root(target: &str, root: &str) -> bool {
    if root.is_empty() {
        return false;
    }
    let target_norm = normalize_path(target);
    let root_norm = normalize_path(root);
    target_norm == root_norm || target_norm.starts_with(&root_norm)
}

/// Returns true if the command contains unquoted shell chaining, redirection,
/// or subshell operators that could smuggle a second command past a prefix check.
pub(super) fn has_unquoted_shell_operators(cmd: &str) -> bool {
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut chars = cmd.chars().peekable();
    while let Some(c) = chars.next() {
        if escaped {
            escaped = false;
            continue;
        }
        if c == '\\' && !in_single {
            escaped = true;
            continue;
        }
        if c == '\'' && !in_double {
            in_single = !in_single;
            continue;
        }
        if c == '"' && !in_single {
            in_double = !in_double;
            continue;
        }
        if !in_single && !in_double {
            if matches!(c, ';' | '|' | '&' | '`' | '>' | '<' | '\n' | '\r') {
                return true;
            }
            if c == '$' && chars.peek() == Some(&'(') {
                return true;
            }
        } else if in_double && (c == '`' || (c == '$' && chars.peek() == Some(&'('))) {
            // Double quotes still expand backticks and $(...) in bash.
            return true;
        }
    }
    false
}

/// Suggest a reusable allowlist prefix for an approval prompt covering a
/// single shell command (e.g. `ps -o pid,comm` -> `Some("ps")`,
/// `git status --short` -> `Some("git status")`). Returns `None` for chained,
/// redirected, subshell, or env-prefixed commands that `command_matches_allowlist`
/// would reject anyway.
pub(super) fn suggest_allowlist_pattern(cmd_line: &str) -> Option<String> {
    let trimmed = cmd_line.trim();
    if trimmed.is_empty() || has_unquoted_shell_operators(trimmed) {
        return None;
    }
    let mut parts = trimmed.split_whitespace();
    let first = parts.next()?;
    if first.contains('=') || first.starts_with('-') {
        return None;
    }
    let lower_first = first.to_lowercase();
    const SUBCOMMAND_TOOLS: &[&str] = &[
        "git",
        "cargo",
        "npm",
        "pnpm",
        "yarn",
        "docker",
        "kubectl",
        "helm",
        "gh",
        "brew",
        "pip",
        "pip3",
        "go",
        "rustup",
        "systemctl",
        "launchctl",
        "agy",
    ];
    if SUBCOMMAND_TOOLS.contains(&lower_first.as_str()) {
        if let Some(second) = parts.next() {
            if !second.starts_with('-') && !second.contains('/') && !second.contains('=') {
                return Some(format!("{} {}", first, second));
            }
        }
    }
    Some(first.to_string())
}

/// Allowlist entries only exempt a command when the entry is the command's
/// leading word(s) and no shell chaining/subshell operators are present;
/// substring matching would let an allowlisted `ls` exempt `rm -rf ~ # ls`,
/// and chaining would let `ls && rm -rf ~` bypass approval. The denylist
/// intentionally stays substring-based: it is best-effort hardening, not a
/// security boundary.
pub(super) fn command_matches_allowlist(cmd_lower: &str, patterns: &[String]) -> bool {
    let cmd_trimmed = cmd_lower.trim_start();
    if has_unquoted_shell_operators(cmd_trimmed) {
        return false;
    }
    patterns.iter().any(|pat| {
        let pat = pat.trim().to_lowercase();
        !pat.is_empty()
            && (cmd_trimmed == pat
                || cmd_trimmed
                    .strip_prefix(&pat)
                    .is_some_and(|rest| rest.starts_with(char::is_whitespace)))
    })
}

pub(super) fn project_path_is_in_scope(
    project: &crate::config::ProjectConfig,
    workspace_path: Option<&str>,
    worktree_paths: &[String],
) -> bool {
    let Some(workspace_path) = workspace_path else {
        return false;
    };
    project
        .folders
        .iter()
        .any(|folder| path_is_within_scope(workspace_path, &folder.path))
        || worktree_paths
            .iter()
            .any(|worktree| path_is_within_scope(workspace_path, worktree))
        || project
            .settings
            .allowed_paths
            .iter()
            .any(|allowed_path| path_is_within_scope(workspace_path, allowed_path))
}

/// Why a command needed the user's approval, and which setting produced it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ApprovalRule {
    /// No project is bound to this conversation, so the global setting decides.
    GlobalRequireApproval,
    /// The project preset is `always_ask`.
    ProjectPresetAlwaysAsk,
    /// The project preset is `default` and the command ran outside project scope.
    ProjectPresetOutOfScope,
    /// The project preset is `auto` and the command matched a dangerous pattern.
    ProjectPresetDangerousPattern(&'static str),
}

impl ApprovalRule {
    pub(super) fn describe(&self) -> String {
        match self {
            ApprovalRule::GlobalRequireApproval => {
                "global require_command_approval is enabled".to_string()
            }
            ApprovalRule::ProjectPresetAlwaysAsk => {
                "project permission preset is 'always_ask'".to_string()
            }
            ApprovalRule::ProjectPresetOutOfScope => {
                "project permission preset is 'default' and the command is outside the project folders"
                    .to_string()
            }
            ApprovalRule::ProjectPresetDangerousPattern(pattern) => format!(
                "project permission preset is 'auto' and the command matches the dangerous pattern '{}'",
                pattern
            ),
        }
    }
}

pub(super) fn project_command_needs_approval(
    cmd_line: &str,
    workspace_path: Option<&str>,
    worktree_paths: &[String],
    project: Option<&crate::config::ProjectConfig>,
    global_needs_approval: bool,
) -> Option<ApprovalRule> {
    let Some(project) = project else {
        return global_needs_approval.then_some(ApprovalRule::GlobalRequireApproval);
    };

    match project.settings.permission_preset {
        crate::config::ProjectPermissionPreset::InheritGlobal => {
            global_needs_approval.then_some(ApprovalRule::GlobalRequireApproval)
        }
        crate::config::ProjectPermissionPreset::AlwaysAsk => {
            Some(ApprovalRule::ProjectPresetAlwaysAsk)
        }
        crate::config::ProjectPermissionPreset::Default => {
            if project_path_is_in_scope(project, workspace_path, worktree_paths) {
                None
            } else {
                Some(ApprovalRule::ProjectPresetOutOfScope)
            }
        }
        crate::config::ProjectPermissionPreset::Auto => {
            let lower = cmd_line.to_lowercase();
            const DANGEROUS_PATTERNS: [&str; 5] = [
                "rm -rf",
                "mkfs",
                "dd if=",
                "sudo ",
                "chmod 777",
            ];
            DANGEROUS_PATTERNS
                .iter()
                .copied()
                .find(|pattern| lower.contains(pattern))
                .map(ApprovalRule::ProjectPresetDangerousPattern)
        }
    }
}

pub(super) fn cron_field_matches(field: &str, value: u32) -> bool {
    let field = field.trim();
    if field == "*" {
        return true;
    }
    for part in field.split(',') {
        let part = part.trim();
        if let Some(step_str) = part.strip_prefix("*/") {
            if let Ok(step) = step_str.parse::<u32>() {
                if step > 0 && value % step == 0 {
                    return true;
                }
            }
        } else if let Some((start_s, end_s)) = part.split_once('-') {
            if let (Ok(start), Ok(end)) = (start_s.parse::<u32>(), end_s.parse::<u32>()) {
                if value >= start && value <= end {
                    return true;
                }
            }
        } else if let Ok(exact) = part.parse::<u32>() {
            if value == exact {
                return true;
            }
        }
    }
    false
}

pub(super) fn cron_matches(expr: &str, now: &chrono::DateTime<chrono::Local>) -> bool {
    use chrono::{Datelike, Timelike};
    let parts: Vec<&str> = expr.split_whitespace().collect();
    if parts.len() != 5 {
        return false;
    }
    let minute = now.minute();
    let hour = now.hour();
    let day = now.day();
    let month = now.month();
    let weekday = now.weekday().num_days_from_sunday();
    cron_field_matches(parts[0], minute)
        && cron_field_matches(parts[1], hour)
        && cron_field_matches(parts[2], day)
        && cron_field_matches(parts[3], month)
        && cron_field_matches(parts[4], weekday)
}

impl AgentEngineInner {
    pub(super) async fn authorize_shell_command(
        &self,
        conversation_id: &str,
        task_id: &str,
        cmd_line: &str,
        summary: &str,
        effective_cwd: Option<&str>,
    ) -> std::result::Result<(), String> {
        let agent_cfg = self.config.get_agent_config().await;
        let lower_cmd = cmd_line.to_lowercase();
        if agent_cfg
            .command_denylist
            .iter()
            .any(|pat| !pat.is_empty() && lower_cmd.contains(&pat.to_lowercase()))
        {
            return Err(format!("Command blocked by security denylist: {}", cmd_line));
        }

        let is_allowlisted = command_matches_allowlist(&lower_cmd, &agent_cfg.command_allowlist);
        let global_needs_approval = !is_allowlisted && agent_cfg.require_command_approval;
        let conversation = self
            .conversations
            .read()
            .await
            .get(conversation_id)
            .cloned();
        let project = match conversation.as_ref() {
            Some(conversation) => self.resolve_conversation_project(conversation).await,
            None => None,
        };
        let worktree_paths = conversation
            .as_ref()
            .map(|conversation| conversation.worktree_paths.as_slice())
            .unwrap_or(&[]);
        // Consult global command_allowlist across all permission presets
        // (including always_ask) after the denylist check.
        let needs_approval = if is_allowlisted {
            None
        } else {
            project_command_needs_approval(
                cmd_line,
                effective_cwd,
                worktree_paths,
                project.as_ref(),
                global_needs_approval,
            )
        };

        // Sandbox scope check — runs even for user-approved commands.
        if agent_cfg.sandbox_enabled {
            let is_no_project_chat = project.is_none()
                && conversation.as_ref().is_none_or(|c| {
                    c.workspace_path.as_deref().is_none_or(str::is_empty)
                        && c.worktree_paths.is_empty()
                });
            let scratch_dir = Self::no_project_scratch_dir(conversation_id);
            let scratch_str = scratch_dir.to_string_lossy();
            let in_scope = match effective_cwd {
                Some(w) => {
                    let conv_in_scope = conversation.as_ref().is_some_and(|c| {
                        c.workspace_path
                            .as_deref()
                            .map(|ws| path_is_within_scope(w, ws))
                            .unwrap_or(false)
                            || c.worktree_paths
                                .iter()
                                .any(|wt| path_is_within_scope(w, wt))
                    });
                    let project_in_scope = project.as_ref().is_some_and(|project| {
                        project
                            .folders
                            .iter()
                            .any(|folder| path_is_within_scope(w, &folder.path))
                            || project
                                .settings
                                .allowed_paths
                                .iter()
                                .any(|allowed_path| path_is_within_scope(w, allowed_path))
                    });
                    let scratch_in_scope =
                        is_no_project_chat && path_is_within_scope(w, &scratch_str);
                    conv_in_scope || project_in_scope || scratch_in_scope
                }
                None => is_no_project_chat,
            };
            if !in_scope && !is_allowlisted {
                return Err(format!(
                    "Command blocked by sandbox: {} runs outside the project workspace",
                    cmd_line
                ));
            }
        }

        if let Some(rule) = needs_approval {
            let suggestion = suggest_allowlist_pattern(cmd_line);
            let decision = self
                .request_approval(
                    conversation_id,
                    task_id,
                    cmd_line,
                    summary,
                    suggestion,
                    APPROVAL_TIMEOUT_SECS,
                )
                .await;
            if decision != ApprovalOutcome::Approved {
                let outcome = match decision {
                    ApprovalOutcome::Approved => unreachable!(),
                    ApprovalOutcome::Denied => "the user rejected it".to_string(),
                    ApprovalOutcome::Dropped => {
                        "the approval request was dropped before a decision".to_string()
                    }
                    ApprovalOutcome::Cancelled => "the task was stopped by the user".to_string(),
                    ApprovalOutcome::TimedOut => format!(
                        "it was not answered within {} seconds (the user appears away — do not re-issue this command or request another approval in this turn; pause and report what is waiting for confirmation)",
                        APPROVAL_TIMEOUT_SECS
                    ),
                    ApprovalOutcome::SuppressedAfterTimeout => {
                        "a previous approval already timed out in this turn and the user appears away — stop requesting approvals and wait for the user to reply".to_string()
                    }
                };
                return Err(format!(
                    "Command not run: {} ({}). Command: {}",
                    outcome,
                    rule.describe(),
                    cmd_line
                ));
            }
        }

        Ok(())
    }

    pub(super) async fn requires_copilot_by_default(&self, conversation_id: &str) -> bool {
        let agent_cfg = self.config.get_agent_config().await;
        let conv_opt = self.conversations.read().await.get(conversation_id).cloned();
        let proj_opt = match conv_opt.as_ref() {
            Some(c) => self.resolve_conversation_project(c).await,
            None => None,
        };
        if let Some(proj) = proj_opt {
            matches!(
                proj.settings.permission_preset,
                crate::config::ProjectPermissionPreset::AlwaysAsk
            )
        } else {
            agent_cfg.require_command_approval
        }
    }

    /// Resolve the effective network policy for a destination: project
    /// override (non-empty, non-`inherit`) wins over the global agent config.
    /// `is_local` selects `local_network_policy` (private/loopback) over
    /// `internet_access_policy` (public).
    pub(crate) async fn resolve_network_policy(
        &self,
        conversation_id: &str,
        is_local: bool,
    ) -> String {
        let agent_cfg = self.config.get_agent_config().await;
        let conv_opt = self.conversations.read().await.get(conversation_id).cloned();
        let proj_opt = match conv_opt.as_ref() {
            Some(c) => self.resolve_conversation_project(c).await,
            None => None,
        };
        let project_policy = proj_opt.as_ref().and_then(|p| {
            if is_local {
                p.settings.local_network_policy.as_deref()
            } else {
                p.settings.internet_access_policy.as_deref()
            }
        });
        resolve_policy_value(
            project_policy,
            if is_local {
                agent_cfg.local_network_policy.as_str()
            } else {
                agent_cfg.internet_access_policy.as_str()
            },
        )
    }

    pub(super) async fn authorize_internet_access(
        &self,
        conversation_id: &str,
        task_id: &str,
        action_label: &str,
        command_preview: &str,
        summary: &str,
        is_local: bool,
    ) -> std::result::Result<(), String> {
        let policy_name = if is_local {
            "local_network_policy"
        } else {
            "internet_access_policy"
        };
        let net_policy = self.resolve_network_policy(conversation_id, is_local).await;
        if net_policy == "deny" {
            return Err(format!(
                "Blocked: {policy_name} is set to 'deny'."
            ));
        }
        if net_policy == "ask" {
            let decision = self
                .request_approval(
                    conversation_id,
                    task_id,
                    command_preview,
                    summary,
                    None,
                    APPROVAL_TIMEOUT_SECS,
                )
                .await;
            match decision {
                ApprovalOutcome::Approved => Ok(()),
                ApprovalOutcome::TimedOut => Err(format!(
                    "{} not run: approval was not answered within {} seconds (the user appears away — do not re-issue in this turn; pause and report what is waiting for confirmation).",
                    action_label, APPROVAL_TIMEOUT_SECS
                )),
                ApprovalOutcome::SuppressedAfterTimeout => Err(format!(
                    "{} not run: a previous approval already timed out in this turn and the user appears away — wait for the user to reply.",
                    action_label
                )),
                ApprovalOutcome::Cancelled => Err(format!(
                    "{} not run: the task was stopped by the user.",
                    action_label
                )),
                ApprovalOutcome::Denied | ApprovalOutcome::Dropped => {
                    Err(format!(
                        "{} rejected by user ({} = ask).",
                        action_label, policy_name
                    ))
                }
            }
        } else {
            Ok(())
        }
    }

    /// Gate for the embedded browser's `navigate_page` MCP tool, which has no
    /// task id of its own: resolve `local_network_policy` and, on `ask`,
    /// prompt via the active running task for the conversation.
    pub(crate) async fn check_local_network_for_browser(
        &self,
        conversation_id: &str,
        url: &str,
    ) -> bool {
        let policy = self.resolve_network_policy(conversation_id, true).await;
        match policy.as_str() {
            "deny" => false,
            "ask" => {
                let task_id = {
                    let tasks = self.tasks.read().await;
                    tasks
                        .iter()
                        .find(|(_, t)| {
                            t.conversation_id == conversation_id
                                && t.status == AgentTaskStatus::Running
                        })
                        .map(|(id, _)| id.clone())
                };
                let Some(task_id) = task_id else {
                    // Fail closed, but say why: `ask` needs a running task
                    // to prompt through, and there is none for this conversation.
                    tracing::warn!(
                        "local_network_policy=ask denied {url}: no running task for conversation {conversation_id} to approve"
                    );
                    return false;
                };
                matches!(
                    self.request_approval(
                        conversation_id,
                        &task_id,
                        &format!("navigate_page: {url}"),
                        &format!("Navigate to local/private URL: {url}"),
                        None,
                        APPROVAL_TIMEOUT_SECS,
                    )
                    .await,
                    ApprovalOutcome::Approved
                )
            }
            _ => true,
        }
    }
}
