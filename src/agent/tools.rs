//! Split out of `agent/mod.rs`: tools.

use super::*;
use crate::skills::HookOutcome;

fn parse_terminal_region_bounds(
    obj: &serde_json::Value,
) -> Result<crate::terminal::TerminalRegionBounds, String> {
    let parse_opt_u16 = |key: &str| -> Result<Option<u16>, String> {
        match obj.get(key) {
            None | Some(serde_json::Value::Null) => Ok(None),
            Some(v) => v
                .as_u64()
                .map(|n| Some(n.min(u16::MAX as u64) as u16))
                .ok_or_else(|| format!("Error: {key} must be a non-negative integer.")),
        }
    };
    Ok(crate::terminal::TerminalRegionBounds {
        row_start: parse_opt_u16("RowStart")?,
        row_end: parse_opt_u16("RowEnd")?,
        col_start: parse_opt_u16("ColStart")?,
        col_end: parse_opt_u16("ColEnd")?,
    })
}

/// Detect malformed LLM/inference-server XML tool-call wrappers accidentally
/// stuffed into `write_terminal.Data` (e.g. `</parameter>\n<parameter/Keys>...`
/// or `<tool_call>...</tool_call>`). Requires paired wrapper tokens so normal
/// HTML/XML snippets typed into an editor are not rejected.
fn contains_leaked_tool_call_xml(data: &str) -> bool {
    let lower = data.to_ascii_lowercase();
    let has_param_open = lower.contains("<parameter=") || lower.contains("<parameter/");
    let has_param_close = lower.contains("</parameter>");
    let has_fn_open = lower.contains("<function=");
    let has_fn_close = lower.contains("</function>");
    let has_tc_open = lower.contains("<tool_call>");
    let has_tc_close = lower.contains("</tool_call>");

    (has_param_open && has_param_close)
        || (has_fn_open && (has_fn_close || has_param_open))
        || (has_tc_open && has_tc_close)
}

impl AgentEngineInner {
    pub(super) async fn execute_tool(
        &self,
        conversation_id: &str,
        task_id: &str,
        workspace_path: Option<&str>,
        name: &str,
        mut args: serde_json::Value,
        enable_write: bool,
        enable_mcp: bool,
    ) -> String {
        for outcome in self
            .skill_manager
            .run_lifecycle_hooks("PreToolUse", name, &mut args, workspace_path)
            .await
        {
            match outcome {
                HookOutcome::Passed => {}
                HookOutcome::UpdatedArgs { updated_input } => args = updated_input,
                HookOutcome::CheckFailed { output } | HookOutcome::Broken { reason: output } => {
                    return format!(
                        "Tool '{}' blocked by PreToolUse hook: {}",
                        name, output
                    );
                }
            }
        }
        let result = match name {
            "read_conversation_history" => {
                let cid = args
                    .get("conversation_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                if cid.is_empty() {
                    "Error: Missing required 'conversation_id' argument for read_conversation_history.".to_string()
                } else {
                    let offset = args
                        .get("offset")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0) as usize;
                    let limit = args
                        .get("limit")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(20) as usize;
                    self.read_conversation_history_text(cid, offset, limit).await
                }
            }
            "read_file" => {
                let path = args.get("Path").or_else(|| args.get("path")).and_then(|v| v.as_str()).unwrap_or("");
                if path.trim().is_empty() {
                    return "Error: Missing required 'Path' argument for read_file.".to_string();
                }
                if let Err(e) = self.check_file_boundary(conversation_id, workspace_path, path).await {
                    return e;
                }
                let start = args.get("StartLine").and_then(|v| v.as_u64()).map(|n| n as u32);
                let end = args.get("EndLine").and_then(|v| v.as_u64()).map(|n| n as u32);
                if let (Some(s), Some(e)) = (start, end) {
                    match fs_mod::read_file_range(fs_mod::ReadFileRangeRequest {
                        path: path.to_string(),
                        start_line: s,
                        end_line: e,
                    }).await {
                        Ok(r) => r.lines.join("\n"),
                        Err(err) => format!("Error: {}", err),
                    }
                } else {
                    match fs_mod::read_file(fs_mod::ReadFileRequest { path: path.to_string() }).await {
                        Ok(r) => {
                            let max_chars = args
                                .get("MaxChars")
                                .or_else(|| args.get("max_chars"))
                                .and_then(|v| v.as_u64())
                                .map(|n| (n as usize).clamp(1, READ_FILE_HARD_MAX_CHARS))
                                .unwrap_or(READ_FILE_DEFAULT_MAX_CHARS);
                            truncate_with_marker(
                                &r.content,
                                max_chars,
                                "use StartLine/EndLine to read a specific range",
                            )
                        }
                        Err(err) => format!("Error: {}", err),
                    }
                }
            }
            "write_file" => {
                let path = args.get("Path").or_else(|| args.get("path")).and_then(|v| v.as_str()).unwrap_or("");
                if path.trim().is_empty() {
                    return "Error: Missing required 'Path' argument for write_file.".to_string();
                }
                if let Err(e) = self.check_file_boundary(conversation_id, workspace_path, path).await {
                    return e;
                }
                let content = args.get("Content").or_else(|| args.get("content")).and_then(|v| v.as_str()).unwrap_or("");
                let append = args.get("Append").and_then(|v| v.as_bool()).unwrap_or(false);
                let orig = tokio::fs::read_to_string(path).await.ok();
                let write_res = fs_mod::write_file(fs_mod::WriteFileRequest {
                    path: path.to_string(),
                    content: content.to_string(),
                    create_dirs: Some(true),
                    append: Some(append),
                })
                .await
                .map(|_| {
                    if append {
                        (format!("Appended to {}", path), format!("{}{}", orig.clone().unwrap_or_default(), content))
                    } else {
                        (format!("Wrote {}", path), content.to_string())
                    }
                });

                match write_res {
                    Ok((mut msg, final_content)) => {
                        self.record_file_change(conversation_id, path, orig, final_content.clone())
                            .await;
                        let has_artifact_meta = args.get("ArtifactMetadata").is_some();
                        Self::mirror_artifact_to_brain(
                            conversation_id,
                            path,
                            has_artifact_meta,
                            &final_content,
                        )
                        .await;
                        let forced_plan_review = matches!(
                            self.task_slash_command(task_id).await.map(|c| c.kind),
                            Some(SlashCommandKind::Plan)
                        ) && is_plan_md_path(path);
                        let req_feedback = forced_plan_review
                            || args
                                .get("ArtifactMetadata")
                                .and_then(|m| m.get("RequestFeedback"))
                                .and_then(|v| v.as_bool())
                                .unwrap_or(false);
                        let summary = args
                            .get("ArtifactMetadata")
                            .and_then(|m| m.get("Summary"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("Implementation Plan ready for review");
                        if req_feedback {
                            let review_id = format!("plan_review:{}", Uuid::new_v4());
                            let (tx, rx) = oneshot::channel();
                            self.pending_questions.lock().await.insert(review_id.clone(), tx);
                            let _guard = PendingEntryGuard::new(self.pending_questions.clone(), review_id.clone());
                            if let Some(handle) = self.app_handle.read().await.as_ref() {
                                let _ = handle.emit(
                                    "agent-plan-review",
                                    PlanReviewRequest {
                                        review_id: review_id.clone(),
                                        conversation_id: conversation_id.to_string(),
                                        path: path.to_string(),
                                        summary: summary.to_string(),
                                        content: final_content,
                                    },
                                );
                            }
                            let cancel_token = self.task_cancel_token(task_id).await;
                            let review_res = tokio::select! {
                                _ = cancel_token.cancelled() => None,
                                res = tokio::time::timeout(std::time::Duration::from_secs(300), rx) => Some(res),
                            };
                            self.pending_questions.lock().await.remove(&review_id);
                            if let Some(Ok(Ok(decision))) = review_res {
                                let approved = decision
                                    .get("approved")
                                    .and_then(|v| v.as_bool())
                                    .unwrap_or(true);
                                let feedback = decision
                                    .get("feedback")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("");
                                if approved {
                                    msg.push_str("\nUser approved the plan (Proceed). Execute the plan stage-by-stage in order. After completing and verifying each stage, update plan.md (mark completed tasks [x] / progress) before starting the next stage.");
                                } else {
                                    msg.push_str(&format!(
                                        "\nUser requested changes to the plan: {}",
                                        feedback
                                    ));
                                }
                            }
                        }
                        msg
                    }
                    Err(e) => format!("Error: {}", e),
                }
            }
            "edit_file" => {
                let path = args.get("Path").or_else(|| args.get("path")).and_then(|v| v.as_str()).unwrap_or("");
                if path.trim().is_empty() {
                    return "Error: Missing required 'Path' argument for edit_file.".to_string();
                }
                if let Err(e) = self.check_file_boundary(conversation_id, workspace_path, path).await {
                    return e;
                }
                let target = args.get("Target").or_else(|| args.get("target")).and_then(|v| v.as_str()).unwrap_or("");
                let replacement = args.get("Replacement").or_else(|| args.get("replacement")).and_then(|v| v.as_str()).unwrap_or("");
                let replace_all = args.get("ReplaceAll").or_else(|| args.get("replace_all")).and_then(|v| v.as_bool()).unwrap_or(false);
                let multi: Option<Vec<(String, String)>> = match args.get("Edits").or_else(|| args.get("edits")) {
                    None => None,
                    Some(v) => {
                        let Some(items) = v.as_array() else {
                            return "Error: Edits must be an array of {Target, Replacement} objects.".to_string();
                        };
                        let mut parsed = Vec::with_capacity(items.len());
                        for (i, item) in items.iter().enumerate() {
                            let t = item.get("Target").or_else(|| item.get("target")).and_then(|x| x.as_str());
                            let r = item.get("Replacement").or_else(|| item.get("replacement")).and_then(|x| x.as_str());
                            match (t, r) {
                                (Some(t), Some(r)) => parsed.push((t.to_string(), r.to_string())),
                                _ => return format!("Error: Edits[{}] needs string Target and Replacement.", i),
                            }
                        }
                        Some(parsed)
                    }
                };
                let orig = tokio::fs::read_to_string(path).await.ok();
                let edit_result = match &multi {
                    Some(edits) => fs_mod::multi_edit_file(path, edits).await,
                    None => fs_mod::edit_file(fs_mod::EditFileRequest {
                        path: path.to_string(),
                        old_text: target.to_string(),
                        new_text: replacement.to_string(),
                        replace_all: Some(replace_all),
                    }).await,
                };
                match edit_result {
                    Ok(_) => {
                        if let Ok(after) = tokio::fs::read_to_string(path).await {
                            Self::mirror_artifact_to_brain(
                                conversation_id,
                                path,
                                args.get("ArtifactMetadata").is_some(),
                                &after,
                            )
                            .await;
                            self.record_file_change(conversation_id, path, orig, after).await;
                        }
                        match &multi {
                            Some(edits) => format!("Edited {} ({} edits applied)", path, edits.len()),
                            None => format!("Edited {}", path),
                        }
                    }
                    Err(e) => format!("Error: {}", e),
                }
            }
            "git_status" | "git_diff" => {
                let dir = args
                    .get("Directory")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                    .or(workspace_path)
                    .unwrap_or(".");
                if let Err(e) = self.check_file_boundary(conversation_id, workspace_path, dir).await {
                    return e;
                }
                let git_args: Vec<String> = if name == "git_status" {
                    vec!["status".into(), "--short".into(), "--branch".into()]
                } else {
                    let mut a: Vec<String> = vec![
                        "diff".into(),
                        "--no-ext-diff".into(),
                        "--no-textconv".into(),
                        "--no-color".into(),
                    ];
                    if args.get("Staged").and_then(|v| v.as_bool()).unwrap_or(false) {
                        a.push("--staged".into());
                    }
                    if let Some(paths) = args.get("Paths").and_then(|v| v.as_array()) {
                        let paths: Vec<String> = paths
                            .iter()
                            .filter_map(|p| p.as_str())
                            .filter(|p| !p.is_empty())
                            .map(str::to_string)
                            .collect();
                        if !paths.is_empty() {
                            a.push("--".into());
                            a.extend(paths);
                        }
                    }
                    a
                };
                run_git_readonly(dir, &git_args).await
            }
            "search_files" => {
                let dir = args.get("directory").and_then(|v| v.as_str()).or(workspace_path).unwrap_or(".");
                if let Err(e) = self.check_file_boundary(conversation_id, workspace_path, dir).await {
                    return e;
                }
                let pattern = args.get("pattern").and_then(|v| v.as_str()).unwrap_or("");
                let max_results = args
                    .get("MaxResults")
                    .or_else(|| args.get("max_results"))
                    .and_then(|v| v.as_u64())
                    .map(|n| (n as usize).max(1))
                    .unwrap_or(SEARCH_FILES_DEFAULT_MAX_RESULTS);
                let ws_cfg = self.config.get_workspace_config().await;
                match fs_mod::search_files(fs_mod::SearchFilesRequest {
                    path: dir.to_string(),
                    pattern: pattern.to_string(),
                    ignore_patterns: Some(ws_cfg.ignored_patterns),
                }).await {
                    Ok(results) => {
                        if results.len() > max_results {
                            let kept = serde_json::to_string_pretty(&results[..max_results]).unwrap_or_default();
                            format!(
                                "{}\n... [{} more matches omitted — narrow the pattern or directory, or raise MaxResults]",
                                kept,
                                results.len() - max_results
                            )
                        } else {
                            serde_json::to_string_pretty(&results).unwrap_or_default()
                        }
                    }
                    Err(e) => format!("Error: {}", e),
                }
            }
            "run_command" => {
                let cmd_line = args.get("CommandLine").and_then(|v| v.as_str()).unwrap_or("");
                // Clamped: run_command is exempt from the outer tool timeout,
                // so this wait is its own bound.
                let wait_ms = args
                    .get("WaitMsBeforeAsync")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(5000)
                    .min(300_000);
                let is_daemon = args.get("IsDaemon").and_then(|v| v.as_bool()).unwrap_or(false);
                let summary = args.get("toolSummary").and_then(|v| v.as_str()).unwrap_or(cmd_line);

                if let Err(blocked) = self
                    .authorize_shell_command(
                        conversation_id,
                        task_id,
                        cmd_line,
                        summary,
                        workspace_path,
                    )
                    .await
                {
                    return blocked;
                }

                let out = self
                    .run_shell_command(conversation_id, cmd_line, workspace_path, wait_ms, is_daemon, task_id)
                    .await;
                self.sync_conversation_telemetry(conversation_id).await;
                out
            }
            "manage_task" => {
                let action = args.get("Action").and_then(|v| v.as_str()).unwrap_or("list");
                let task_id = args.get("TaskId").and_then(|v| v.as_str());
                let input = args.get("Input").and_then(|v| v.as_str());
                let out = self.handle_manage_task(action, task_id, input).await;
                self.sync_conversation_telemetry(conversation_id).await;
                out
            }
            "write_terminal" => {
                const WRITE_TERMINAL_ALLOWED_KEYS: &[&str] = &[
                    "TerminalId",
                    "Data",
                    "Keys",
                    "ExpectBuffer",
                    "WaitUntil",
                    "OnTimeout",
                    "RequireScreen",
                    "ForbidScreen",
                    "WaitForChangeMs",
                    "IncludeScreen",
                    "MaxChars",
                    "SinceFingerprint",
                    "IncludeRowNumbers",
                    "RowStart",
                    "RowEnd",
                    "ColStart",
                    "ColEnd",
                    "Find",
                ];
                if let Some(obj) = args.as_object() {
                    let unknown: Vec<&str> = obj
                        .keys()
                        .map(String::as_str)
                        .filter(|k| !WRITE_TERMINAL_ALLOWED_KEYS.contains(k))
                        .collect();
                    if !unknown.is_empty() {
                        return format!(
                            "Error: unknown write_terminal parameter(s): {}. No input was sent. Allowed parameters: {}.",
                            unknown.join(", "),
                            WRITE_TERMINAL_ALLOWED_KEYS.join(", ")
                        );
                    }
                }
                let terminal_id = match args.get("TerminalId") {
                    None => None,
                    Some(serde_json::Value::String(value)) => Some(value.as_str()),
                    Some(_) => return "Error: TerminalId must be a string.".to_string(),
                };
                let data = match args.get("Data") {
                    None | Some(serde_json::Value::Null) => None,
                    Some(serde_json::Value::String(value)) => {
                        if contains_leaked_tool_call_xml(value) {
                            return "Error: write_terminal Data appears to contain leaked XML tool-call markup (e.g. <parameter=...>/</parameter> or <tool_call>). No input was sent. Retry with valid JSON tool arguments and pass Keys/ExpectBuffer as top-level parameters.".to_string();
                        }
                        Some(value.as_str())
                    }
                    Some(_) => return "Error: Data must be a string.".to_string(),
                };
                let keys = match args.get("Keys") {
                    None | Some(serde_json::Value::Null) => None,
                    Some(serde_json::Value::Array(items)) => {
                        let mut parsed = Vec::with_capacity(items.len());
                        for item in items {
                            match item.as_str() {
                                Some(value) => parsed.push(value.to_string()),
                                None => return "Error: Keys items must be strings.".to_string(),
                            }
                        }
                        Some(parsed)
                    }
                    Some(_) => return "Error: Keys must be an array of strings.".to_string(),
                };
                let on_timeout = match args.get("OnTimeout") {
                    None | Some(serde_json::Value::Null) => None,
                    Some(serde_json::Value::Array(items)) => {
                        if items.len() > 16 {
                            return "Error: OnTimeout accepts at most 16 keys.".to_string();
                        }
                        let mut parsed = Vec::with_capacity(items.len());
                        for item in items {
                            match item.as_str() {
                                Some(v) if v.starts_with("Wait:") || v.starts_with("Until:") || v.starts_with("WaitUntil:") => {
                                    return "Error: OnTimeout accepts plain keys only (no Wait:/Until: steps).".to_string();
                                }
                                Some(v) => parsed.push(v.to_string()),
                                None => return "Error: OnTimeout items must be strings.".to_string(),
                            }
                        }
                        Some(parsed)
                    }
                    Some(_) => return "Error: OnTimeout must be an array of strings.".to_string(),
                };
                if data.is_none() && keys.is_none() {
                    return "Error: provide Data, Keys, or both.".to_string();
                }
                let expect_buffer = match args.get("ExpectBuffer") {
                    None | Some(serde_json::Value::Null) => None,
                    Some(serde_json::Value::String(value)) => Some(value.as_str()),
                    Some(_) => return "Error: ExpectBuffer must be a string.".to_string(),
                };
                let wait_for_change_ms = match args.get("WaitForChangeMs") {
                    None | Some(serde_json::Value::Null) => None,
                    Some(value) => match value.as_u64() {
                        Some(ms) => Some(ms.min(10_000)),
                        None => {
                            return "Error: WaitForChangeMs must be a non-negative integer."
                                .to_string()
                        }
                    },
                };
                let include_screen = match args.get("IncludeScreen") {
                    None | Some(serde_json::Value::Null) => false,
                    Some(serde_json::Value::Bool(value)) => *value,
                    Some(_) => return "Error: IncludeScreen must be a boolean.".to_string(),
                };
                let max_chars = match args.get("MaxChars") {
                    None | Some(serde_json::Value::Null) => 16_000,
                    Some(value) => match value.as_u64() {
                        Some(max_chars) if max_chars > 0 => max_chars.min(40_000) as usize,
                        _ => return "Error: MaxChars must be a positive integer.".to_string(),
                    },
                };
                let since_fingerprint = match args.get("SinceFingerprint") {
                    None | Some(serde_json::Value::Null) => None,
                    Some(serde_json::Value::String(value)) => Some(value.as_str()),
                    Some(_) => return "Error: SinceFingerprint must be a string.".to_string(),
                };
                let include_row_numbers = match args.get("IncludeRowNumbers") {
                    None | Some(serde_json::Value::Null) => false,
                    Some(serde_json::Value::Bool(value)) => *value,
                    Some(_) => return "Error: IncludeRowNumbers must be a boolean.".to_string(),
                };
                let region = match parse_terminal_region_bounds(&args) {
                    Ok(v) => v,
                    Err(e) => return e,
                };
                let find_pattern = match args.get("Find") {
                    None | Some(serde_json::Value::Null) => None,
                    Some(serde_json::Value::String(value)) => {
                        let trimmed = value.trim();
                        if trimmed.is_empty() {
                            None
                        } else if trimmed.len() > 256 {
                            return "Error: Find must be at most 256 characters.".to_string();
                        } else {
                            Some(trimmed)
                        }
                    }
                    Some(_) => return "Error: Find must be a string.".to_string(),
                };
                let parsed_wait_until_storage: Option<serde_json::Value> = match args.get("WaitUntil") {
                    Some(serde_json::Value::String(raw)) => {
                        match serde_json::from_str::<serde_json::Value>(raw.trim()) {
                            Ok(v @ serde_json::Value::Object(_)) => Some(v),
                            _ => {
                                return "Error: WaitUntil must be an object (or a JSON-encoded object string)."
                                    .to_string()
                            }
                        }
                    }
                    _ => None,
                };
                let wait_until_val = parsed_wait_until_storage
                    .as_ref()
                    .or_else(|| args.get("WaitUntil"));
                let wait_until = match wait_until_val {
                    None | Some(serde_json::Value::Null) => None,
                    Some(obj @ serde_json::Value::Object(_)) => {
                        let pattern = match obj.get("Pattern").and_then(|v| v.as_str()) {
                            Some(p) if !p.is_empty() => p.to_string(),
                            _ => return "Error: WaitUntil.Pattern must be a non-empty string.".to_string(),
                        };
                        let timeout_ms = match obj.get("TimeoutMs") {
                            None | Some(serde_json::Value::Null) => 5_000,
                            Some(v) => match v.as_u64() {
                                Some(ms) => ms.clamp(50, 10_000),
                                None => return "Error: WaitUntil.TimeoutMs must be an integer.".to_string(),
                            },
                        };
                        let trigger_region = match parse_terminal_region_bounds(obj) {
                            Ok(v) => v,
                            Err(e) => return e,
                        };
                        Some(crate::terminal::TerminalWaitUntil {
                            pattern,
                            timeout_ms,
                            region: trigger_region,
                        })
                    }
                    Some(_) => {
                        return "Error: WaitUntil must be an object (or a JSON-encoded object string)."
                            .to_string()
                    }
                };
                let parse_screen_guard = |name: &str| -> Result<Option<crate::terminal::TerminalScreenGuard>, String> {
                    match args.get(name) {
                        None | Some(serde_json::Value::Null) => Ok(None),
                        Some(obj @ serde_json::Value::Object(_)) => {
                            let pattern = match obj.get("Pattern").and_then(|v| v.as_str()) {
                                Some(p) if !p.is_empty() && p.len() <= 256 => p.to_string(),
                                _ => return Err(format!("Error: {name}.Pattern must be a non-empty string of at most 256 chars.")),
                            };
                            Ok(Some(crate::terminal::TerminalScreenGuard {
                                pattern,
                                region: parse_terminal_region_bounds(obj)?,
                            }))
                        }
                        Some(_) => Err(format!("Error: {name} must be an object with Pattern and optional RowStart/RowEnd/ColStart/ColEnd.")),
                    }
                };
                let require_screen = match parse_screen_guard("RequireScreen") {
                    Ok(v) => v,
                    Err(e) => return e,
                };
                let forbid_screen = match parse_screen_guard("ForbidScreen") {
                    Ok(v) => v,
                    Err(e) => return e,
                };
                // Co-pilot mode requires explicit user confirmation before writing.
                // Pin the resolved terminal ID so focus changes during the prompt
                // cannot redirect approved keystrokes into a different terminal.
                let mut pinned_terminal_id: Option<String> = None;
                if let Some((resolved_tid, crate::terminal::TerminalCoopMode::CoPilot)) = self
                    .terminal_manager
                    .get_terminal_coop_mode(conversation_id, terminal_id)
                    .await
                {
                    let mut input_preview = crate::terminal::format_agent_input_summary(
                        data,
                        keys.as_deref(),
                    );
                    if let Some(cleanup) = on_timeout.as_deref() {
                        input_preview.push_str(&format!(" · OnTimeout {}", crate::terminal::format_agent_input_summary(None, Some(cleanup))));
                    }
                    let short_id = &resolved_tid[..resolved_tid.len().min(8)];
                    let command_preview = format!("terminal({short_id}): {input_preview}");
                    let summary = if let Some(buf) = expect_buffer {
                        format!("Send terminal input ({input_preview}) in {buf} buffer [Co-pilot]")
                    } else {
                        format!("Send terminal input ({input_preview}) [Co-pilot]")
                    };
                    match self
                        .request_approval(
                            conversation_id,
                            task_id,
                            &command_preview,
                            &summary,
                            None,
                            120,
                        )
                        .await
                    {
                        ApprovalOutcome::Approved => {
                            pinned_terminal_id = Some(resolved_tid);
                        }
                        ApprovalOutcome::Denied => {
                            return serde_json::json!({
                                "terminal_id": resolved_tid,
                                "status": "denied",
                                "bytes_written": 0,
                                "reason": "User denied terminal input in Co-pilot mode."
                            })
                            .to_string();
                        }
                        ApprovalOutcome::Cancelled => {
                            return serde_json::json!({
                                "terminal_id": resolved_tid,
                                "status": "cancelled",
                                "bytes_written": 0,
                                "reason": "Terminal input approval was cancelled by the user."
                            })
                            .to_string();
                        }
                        ApprovalOutcome::TimedOut | ApprovalOutcome::SuppressedAfterTimeout => {
                            return serde_json::json!({
                                "terminal_id": resolved_tid,
                                "status": "timeout",
                                "bytes_written": 0,
                                "reason": "Terminal input approval timed out (user appears away — do not retry)."
                            })
                            .to_string();
                        }
                        ApprovalOutcome::Dropped => {
                            return serde_json::json!({
                                "terminal_id": resolved_tid,
                                "status": "error",
                                "bytes_written": 0,
                                "reason": "Terminal input approval prompt was closed before answering."
                            })
                            .to_string();
                        }
                    }
                }

                let cancel_token = self.task_cancel_token(task_id).await;
                let effective_terminal_id = pinned_terminal_id.as_deref().or(terminal_id);
                let mut result = self
                    .terminal_manager
                    .write_terminal_with_options(
                        conversation_id,
                        effective_terminal_id,
                        crate::terminal::TerminalWriteOptions {
                            data,
                            keys: keys.as_deref(),
                            expect_buffer,
                            wait_until,
                            on_timeout: on_timeout.as_deref(),
                            require_screen,
                            forbid_screen,
                            wait_for_change_ms,
                            include_screen,
                            max_chars,
                            since_fingerprint,
                            include_row_numbers,
                            region,
                            find_pattern,
                            cancel_token: Some(cancel_token),
                        },
                    )
                    .await;
                if let Some(screen) = result.screen.as_mut() {
                    screen.compact_for_llm();
                }
                match serde_json::to_string(&result) {
                    Ok(result) => result,
                    Err(error) => format!("Error serializing terminal input result: {error}"),
                }
            }
            "open_terminal" => {
                let cmd = args.get("Command").and_then(|v| v.as_str());
                let explicit_cwd = args
                    .get("Cwd")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                if let Some(dir) = explicit_cwd {
                    if let Err(e) = self.check_file_boundary(conversation_id, workspace_path, dir).await {
                        return e;
                    }
                }
                let cwd = explicit_cwd.or(workspace_path).map(|s| s.to_string());
                if let Some(cmd_str) = cmd.map(str::trim).filter(|s| !s.is_empty()) {
                    let summary = format!("Run in interactive terminal: {}", cmd_str);
                    if let Err(blocked) = self
                        .authorize_shell_command(
                            conversation_id,
                            task_id,
                            cmd_str,
                            &summary,
                            cwd.as_deref(),
                        )
                        .await
                    {
                        return blocked;
                    }
                }
                let existing_id = args.get("TerminalId").and_then(|v| v.as_str());

                let existing_terminal = if let Some(tid) = existing_id {
                    self.terminal_manager.get_terminal(tid).await
                } else {
                    None
                };
                let created_terminal = existing_terminal.is_none();

                let terminal = match existing_terminal {
                    Some(t) => {
                        match self.terminal_manager.terminal_owner(&t.id).await {
                            Some(owner) if owner == conversation_id => {
                                if let Err(error) = self
                                    .terminal_manager
                                    .assign_terminal_to_conversation(&t.id, conversation_id)
                                    .await
                                {
                                    return format!("Failed to open terminal: {error}");
                                }
                            }
                            Some(_) => {
                                return "Cannot use this terminal: it belongs to another conversation.".to_string();
                            }
                            None => {
                                return "Cannot use this terminal: it is not attached to this conversation. Open a new terminal instead.".to_string();
                            }
                        }
                        t
                    }
                    None => {
                        let env = self.terminal_env(Some(conversation_id)).await;
                        let mut terminal = match self
                            .terminal_manager
                            .spawn_terminal_with_env(
                                crate::terminal::SpawnTerminalRequest {
                                    shell: None,
                                    args: None,
                                    cwd,
                                    cols: None,
                                    rows: None,
                                },
                                env,
                            )
                            .await
                        {
                            Ok(t) => t,
                            Err(e) => return format!("Failed to open terminal: {}", e),
                        };
                        if let Err(error) = self
                            .terminal_manager
                            .assign_terminal_to_conversation(&terminal.id, conversation_id)
                            .await
                        {
                            let _ = self.terminal_manager.kill_terminal(&terminal.id).await;
                            return format!("Failed to attach terminal to conversation: {error}");
                        }
                        // When command approval (`always_ask` / `require_command_approval`) is
                        // enabled, default new agent terminals to Co-pilot so subsequent
                        // `write_terminal` calls cannot silently bypass command approval.
                        if self.requires_copilot_by_default(conversation_id).await {
                            if let Ok(updated) = self
                                .terminal_manager
                                .set_terminal_coop_mode(
                                    &terminal.id,
                                    crate::terminal::TerminalCoopMode::CoPilot,
                                )
                                .await
                            {
                                terminal = updated;
                            }
                        }
                        terminal
                    }
                };

                let app_handle = self.app_handle.read().await.clone();
                let Some(app_handle) = app_handle else {
                    if created_terminal {
                        if let Err(cleanup_error) =
                            self.terminal_manager.kill_terminal(&terminal.id).await
                        {
                            return format!(
                                "Failed to open terminal in the Aux Pane: application window is unavailable; terminal cleanup failed: {cleanup_error}"
                            );
                        }
                    }
                    return "Failed to open terminal in the Aux Pane: application window is unavailable.".to_string();
                };
                if let Err(error) = app_handle.emit(
                    "agent-open-terminal",
                    serde_json::json!({
                        "conversation_id": conversation_id,
                        "terminal": terminal,
                    }),
                ) {
                    if created_terminal {
                        if let Err(cleanup_error) =
                            self.terminal_manager.kill_terminal(&terminal.id).await
                        {
                            return format!(
                                "Failed to show terminal {} in the Aux Pane: {error}; terminal cleanup failed: {cleanup_error}",
                                terminal.id
                            );
                        }
                    }
                    return format!(
                        "Failed to show terminal {} in the Aux Pane: {error}",
                        terminal.id
                    );
                }

                if let Some(cmd_str) = cmd {
                    if !cmd_str.trim().is_empty() {
                        match self
                            .terminal_manager
                            .wait_for_ui_ready(
                                &terminal.id,
                                std::time::Duration::from_secs(10),
                            )
                            .await
                        {
                            Ok(true) => {}
                            Ok(false) => {
                                return format!(
                                    "Terminal {} opened, but its viewport did not become ready; command was not run.",
                                    terminal.id
                                )
                            }
                            Err(error) => {
                                return format!(
                                    "Terminal {} opened, but viewport readiness failed: {error}",
                                    terminal.id
                                )
                            }
                        }
                        match self
                            .terminal_manager
                            .wait_for_initial_output(
                                &terminal.id,
                                std::time::Duration::from_secs(10),
                            )
                            .await
                        {
                            Ok(true) => {}
                            Ok(false) => {
                                return format!(
                                    "Terminal {} opened, but the shell produced no startup output; command was not run.",
                                    terminal.id
                                )
                            }
                            Err(error) => {
                                return format!(
                                    "Terminal {} opened, but shell readiness failed: {error}",
                                    terminal.id
                                )
                            }
                        }
                        let payload = if cmd_str.ends_with('\n') {
                            cmd_str.to_string()
                        } else {
                            format!("{}\n", cmd_str)
                        };
                        if let Err(error) = self
                            .terminal_manager
                            .write_terminal(crate::terminal::WriteTerminalRequest {
                                terminal_id: terminal.id.clone(),
                                data: payload,
                            })
                            .await
                        {
                            return format!(
                                "Terminal {} opened, but the initial command could not be written: {error}",
                                terminal.id
                            );
                        }
                    }
                }

                match cmd {
                    Some(c) if !c.trim().is_empty() => format!(
                        "Opened interactive terminal {} (shell: {}) in Aux Pane Terminal tab and started: {}",
                        terminal.id, terminal.shell, c
                    ),
                    _ => format!(
                        "Opened interactive terminal {} (shell: {}) in Aux Pane Terminal tab.",
                        terminal.id, terminal.shell
                    ),
                }
            }
            "open_browser" => {
                let raw_url = args
                    .get("Url")
                    .or_else(|| args.get("url"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                if raw_url.is_empty() {
                    return "Missing required parameter: Url".to_string();
                }
                let normalized_url = match crate::browser::normalize_and_validate_url(raw_url) {
                    Ok(u) => u,
                    Err(e) => return format!("Browser navigation blocked: {}", e),
                };
                if !normalized_url.eq_ignore_ascii_case("about:blank") {
                    let url_policy = web::validate_fetch_url_with_dns(&normalized_url).await;
                    if let web::FetchUrlPolicy::Blocked(reason) = &url_policy {
                        return format!("Browser navigation blocked: {}", reason);
                    }
                    let force_ask = matches!(url_policy, web::FetchUrlPolicy::RequiresApproval);
                    let summary = if force_ask {
                        format!("Open local/private URL in embedded browser: {}", normalized_url)
                    } else {
                        format!("Open URL in embedded browser: {}", normalized_url)
                    };
                    if let Err(blocked) = self
                        .authorize_internet_access(
                            conversation_id,
                            task_id,
                            "Open browser",
                            &format!("open_browser: {}", normalized_url),
                            &summary,
                            force_ask,
                        )
                        .await
                    {
                        return blocked;
                    }
                }
                let page_id = args
                    .get("PageId")
                    .or_else(|| args.get("pageId"))
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                let new_tab = args
                    .get("NewTab")
                    .or_else(|| args.get("newTab"))
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);

                let target_conv = self.root_conversation_id(conversation_id).await;
                let session_res = if new_tab {
                    self.browser_manager
                        .open_session(raw_url, Some(&target_conv), None, None, true)
                        .await
                } else if let Some(pid) = page_id {
                    match self
                        .browser_manager
                        .resolve_or_latest_session(Some(&target_conv), Some(pid))
                        .await
                    {
                        Ok(existing) => self.browser_manager.navigate(&existing.id, raw_url).await,
                        Err(e) => Err(e),
                    }
                } else if let Ok(existing) = self
                    .browser_manager
                    .resolve_or_latest_session(Some(&target_conv), None)
                    .await
                {
                    self.browser_manager.navigate(&existing.id, raw_url).await
                } else {
                    self.browser_manager
                        .open_session(raw_url, Some(&target_conv), None, None, true)
                        .await
                };

                let session = match session_res {
                    Ok(s) => s,
                    Err(e) => return format!("Failed to open browser: {e}"),
                };

                if let Some(app_handle) = self.app_handle.read().await.clone() {
                    let _ = app_handle.emit(
                        "agent-open-browser",
                        serde_json::json!({
                            "conversation_id": target_conv,
                            "session": session,
                        }),
                    );
                }

                let browser_hot_tools: Vec<String> = [
                    "mcp__browser__take_snapshot",
                    "mcp__browser__take_screenshot",
                    "mcp__browser__get_console_logs",
                    "mcp__browser__click",
                    "mcp__browser__fill",
                    "mcp__browser__navigate_page",
                ]
                .into_iter()
                .map(ToString::to_string)
                .collect();
                let _ = self
                    .touch_active_mcp_tools(conversation_id, &browser_hot_tools)
                    .await;

                serde_json::to_string_pretty(&serde_json::json!({
                    "page_id": session.id,
                    "url": session.url,
                    "status": "opened_in_aux_pane",
                    "activated_tools": browser_hot_tools,
                }))
                .unwrap_or_default()
            }
            "ask_question" => {
                let question_id = Uuid::new_v4().to_string();
                let (tx, rx) = oneshot::channel();
                self.pending_questions.lock().await.insert(question_id.clone(), tx);
                let _guard = PendingEntryGuard::new(self.pending_questions.clone(), question_id.clone());
                if let Some(handle) = self.app_handle.read().await.as_ref() {
                    let _ = handle.emit(
                        "agent-ask-question",
                        serde_json::json!({
                            "question_id": question_id,
                            "conversation_id": conversation_id,
                            "questions": args.get("questions").cloned().unwrap_or(serde_json::json!([])),
                        }),
                    );
                }
                let cancel_token = self.task_cancel_token(task_id).await;
                let q_res = tokio::select! {
                    _ = cancel_token.cancelled() => None,
                    res = tokio::time::timeout(std::time::Duration::from_secs(300), rx) => Some(res),
                };
                self.pending_questions.lock().await.remove(&question_id);
                match q_res {
                    Some(Ok(Ok(ans))) => serde_json::to_string_pretty(&ans).unwrap_or_default(),
                    None => "Question cancelled: the task was stopped by the user.".to_string(),
                    _ => "User did not answer in time.".to_string(),
                }
            }
            "search_web" => {
                let query = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
                let domain = args.get("domain").and_then(|v| v.as_str());
                let summary = format!("Search the web for: {}", query);
                if let Err(blocked) = self
                    .authorize_internet_access(
                        conversation_id,
                        task_id,
                        "Web search",
                        &format!("search_web: {}", query),
                        &summary,
                        false,
                    )
                    .await
                {
                    blocked
                } else {
                    self.execute_search_web(query, domain).await
                }
            }
            "fetch_url" => {
                let url = args.get("url").and_then(|v| v.as_str()).unwrap_or("");
                let max_chars = args.get("max_chars").and_then(|v| v.as_u64()).unwrap_or(8000) as usize;
                let force_ask = match validate_fetch_url_with_dns(url).await {
                    FetchUrlPolicy::Allowed => false,
                    FetchUrlPolicy::RequiresApproval => true,
                    FetchUrlPolicy::Blocked(reason) => return format!("Fetch blocked: {}", reason),
                };
                let summary = if force_ask {
                    format!("Fetch local/private URL: {}", url)
                } else {
                    format!("Fetch URL: {}", url)
                };
                if let Err(blocked) = self
                    .authorize_internet_access(
                        conversation_id,
                        task_id,
                        "URL fetch",
                        &format!("fetch_url: {}", url),
                        &summary,
                        force_ask,
                    )
                    .await
                {
                    blocked
                } else {
                    self.execute_fetch_url(url, max_chars).await
                }
            }
            "read_terminal" => {
                let terminal_id = match args.get("TerminalId") {
                    None => None,
                    Some(serde_json::Value::String(value)) => Some(value.as_str()),
                    Some(_) => return "Error: TerminalId must be a string.".to_string(),
                };
                let since = match args.get("Since") {
                    None => crate::terminal::TerminalReadSince::Last,
                    Some(value) => match value {
                        serde_json::Value::String(value) if value == "last" => {
                            crate::terminal::TerminalReadSince::Last
                        }
                        serde_json::Value::Number(value) => match value.as_u64() {
                            Some(offset) => crate::terminal::TerminalReadSince::Offset(offset),
                            None => return "Error: Since must be \"last\" or a non-negative byte offset.".to_string(),
                        },
                        _ => return "Error: Since must be \"last\" or a non-negative byte offset.".to_string(),
                    },
                };
                let wait_ms = match args.get("WaitMs") {
                    None => 0,
                    Some(value) => match value.as_u64() {
                        Some(wait_ms) => wait_ms.min(10_000),
                        None => return "Error: WaitMs must be a non-negative integer.".to_string(),
                    },
                };
                let match_text = match args.get("Match") {
                    None => None,
                    Some(serde_json::Value::String(value)) => Some(value.as_str()),
                    Some(_) => return "Error: Match must be a string.".to_string(),
                };
                if match_text.is_some_and(|text| text.chars().count() > 256) {
                    return "Error: Match cannot exceed 256 characters.".to_string();
                }
                let max_chars = match args.get("MaxChars") {
                    None => 8_000,
                    Some(value) => match value.as_u64() {
                        Some(max_chars) if max_chars > 0 => max_chars.min(50_000) as usize,
                        _ => return "Error: MaxChars must be a positive integer.".to_string(),
                    },
                };
                let result = self
                    .terminal_manager
                    .read_terminal(
                        conversation_id,
                        terminal_id,
                        since,
                        wait_ms,
                        match_text,
                        max_chars,
                    )
                    .await;
                match serde_json::to_string(&result) {
                    Ok(result) => result,
                    Err(error) => format!("Error serializing terminal output: {error}"),
                }
            }
            "wait_for_terminal_change" => {
                let terminal_id = match args.get("TerminalId") {
                    None => None,
                    Some(serde_json::Value::String(value)) => Some(value.as_str()),
                    Some(_) => return "Error: TerminalId must be a string.".to_string(),
                };
                let timeout_ms = match args.get("TimeoutMs") {
                    None => 5_000,
                    Some(value) => match value.as_u64() {
                        Some(timeout_ms) => timeout_ms.min(10_000),
                        None => return "Error: TimeoutMs must be a non-negative integer.".to_string(),
                    },
                };
                let include_screen = match args.get("IncludeScreen") {
                    None | Some(serde_json::Value::Null) => false,
                    Some(serde_json::Value::Bool(value)) => *value,
                    Some(_) => return "Error: IncludeScreen must be a boolean.".to_string(),
                };
                let max_chars = match args.get("MaxChars") {
                    None | Some(serde_json::Value::Null) => 16_000,
                    Some(value) => match value.as_u64() {
                        Some(max_chars) if max_chars > 0 => max_chars.min(40_000) as usize,
                        _ => return "Error: MaxChars must be a positive integer.".to_string(),
                    },
                };
                let since_fingerprint = match args.get("SinceFingerprint") {
                    None | Some(serde_json::Value::Null) => None,
                    Some(serde_json::Value::String(value)) => Some(value.as_str()),
                    Some(_) => return "Error: SinceFingerprint must be a string.".to_string(),
                };
                let region = match parse_terminal_region_bounds(&args) {
                    Ok(v) => v,
                    Err(e) => return e,
                };
                let cancel_token = self.task_cancel_token(task_id).await;
                let mut result = self
                    .terminal_manager
                    .wait_for_terminal_change_with_screen_options(
                        conversation_id,
                        terminal_id,
                        timeout_ms,
                        include_screen,
                        max_chars,
                        since_fingerprint,
                        region,
                        Some(cancel_token),
                    )
                    .await;
                if let Some(screen) = result.screen.as_mut() {
                    screen.compact_for_llm();
                }
                match serde_json::to_string(&result) {
                    Ok(result) => result,
                    Err(error) => format!("Error serializing terminal screen-change wait: {error}"),
                }
            }
            "terminal_selection" => {
                let terminal_id = match args.get("TerminalId") {
                    None => None,
                    Some(serde_json::Value::String(value)) => Some(value.as_str()),
                    Some(_) => return "Error: TerminalId must be a string.".to_string(),
                };
                let result = self
                    .terminal_manager
                    .request_terminal_selection(conversation_id, terminal_id)
                    .await;
                match serde_json::to_string(&result) {
                    Ok(result) => result,
                    Err(error) => format!("Error serializing terminal selection: {error}"),
                }
            }
            "terminal_selection_writeback" => {
                let terminal_id = match args.get("TerminalId") {
                    None => None,
                    Some(serde_json::Value::String(value)) => Some(value.as_str()),
                    Some(_) => return "Error: TerminalId must be a string.".to_string(),
                };
                let replacement = match args.get("Replacement") {
                    Some(serde_json::Value::String(value)) => value,
                    _ => return "Error: Replacement must be a string.".to_string(),
                };
                if replacement.chars().count() > 16_000 {
                    return "Error: Replacement cannot exceed 16000 characters.".to_string();
                }
                let mode = match args.get("Mode").and_then(|value| value.as_str()) {
                    Some("replace_draft") => {
                        crate::terminal::TerminalDraftWritebackMode::ReplaceDraft
                    }
                    Some("append") => crate::terminal::TerminalDraftWritebackMode::Append,
                    _ => return "Error: Mode must be replace_draft or append.".to_string(),
                };
                let result = self
                    .terminal_manager
                    .request_terminal_selection_writeback(
                        conversation_id,
                        terminal_id,
                        replacement,
                        mode,
                    )
                    .await;
                match serde_json::to_string(&result) {
                    Ok(result) => result,
                    Err(error) => format!("Error serializing terminal selection write-back: {error}"),
                }
            }
            "get_terminal_screen" => {
                let terminal_id = match args.get("TerminalId") {
                    None => None,
                    Some(serde_json::Value::String(value)) => Some(value.as_str()),
                    Some(_) => return "Error: TerminalId must be a string.".to_string(),
                };
                let max_chars = match args.get("MaxChars") {
                    None => 16_000,
                    Some(value) => match value.as_u64() {
                        Some(max_chars) if max_chars > 0 => max_chars.min(40_000) as usize,
                        _ => return "Error: MaxChars must be a positive integer.".to_string(),
                    },
                };
                let since_fingerprint = match args.get("SinceFingerprint") {
                    None | Some(serde_json::Value::Null) => None,
                    Some(serde_json::Value::String(value)) => Some(value.as_str()),
                    Some(_) => return "Error: SinceFingerprint must be a string.".to_string(),
                };
                let include_row_numbers = match args.get("IncludeRowNumbers") {
                    None | Some(serde_json::Value::Null) => false,
                    Some(serde_json::Value::Bool(value)) => *value,
                    Some(_) => return "Error: IncludeRowNumbers must be a boolean.".to_string(),
                };
                let trim_trailing_spaces = match args.get("TrimTrailingSpaces") {
                    None | Some(serde_json::Value::Null) => true,
                    Some(serde_json::Value::Bool(value)) => *value,
                    Some(_) => return "Error: TrimTrailingSpaces must be a boolean.".to_string(),
                };
                let region = match parse_terminal_region_bounds(&args) {
                    Ok(v) => v,
                    Err(e) => return e,
                };
                let find_pattern = match args.get("Find") {
                    None | Some(serde_json::Value::Null) => None,
                    Some(serde_json::Value::String(value)) => {
                        if value.chars().count() > 256 {
                            return "Error: Find pattern cannot exceed 256 characters.".to_string();
                        }
                        if value.is_empty() {
                            None
                        } else {
                            Some(value.as_str())
                        }
                    }
                    Some(_) => return "Error: Find must be a string.".to_string(),
                };
                let mut result = self
                    .terminal_manager
                    .request_terminal_screen_with_options(
                        conversation_id,
                        terminal_id,
                        crate::terminal::TerminalScreenOptions {
                            max_chars,
                            since_fingerprint,
                            include_row_numbers,
                            trim_trailing_spaces,
                            region,
                            skip_cache: false,
                            find_pattern,
                        },
                    )
                    .await;
                result.compact_for_llm();
                match serde_json::to_string(&result) {
                    Ok(result) => result,
                    Err(error) => format!("Error serializing terminal screen: {error}"),
                }
            }
            "highlight_terminal_region" => {
                let terminal_id = match args.get("TerminalId") {
                    None | Some(serde_json::Value::Null) => None,
                    Some(serde_json::Value::String(value)) => Some(value.as_str()),
                    Some(_) => return "Error: TerminalId must be a string.".to_string(),
                };
                let parsed_path_storage: Option<serde_json::Value> = match args.get("Path") {
                    Some(serde_json::Value::String(raw)) => {
                        match serde_json::from_str::<serde_json::Value>(raw.trim()) {
                            Ok(v @ serde_json::Value::Array(_)) => Some(v),
                            _ => {
                                return "Error: Path must be an array of {Row, Col} points."
                                    .to_string()
                            }
                        }
                    }
                    _ => None,
                };
                let path_val = parsed_path_storage.as_ref().or_else(|| args.get("Path"));
                let path: Vec<crate::terminal::TerminalHighlightPoint> = match path_val {
                    None | Some(serde_json::Value::Null) => Vec::new(),
                    Some(serde_json::Value::Array(items)) => {
                        if items.len() < 2 || items.len() > 64 {
                            return "Error: Path must contain between 2 and 64 {Row, Col} points."
                                .to_string();
                        }
                        let mut pts = Vec::with_capacity(items.len());
                        for item in items {
                            let Some(obj) = item.as_object() else {
                                return "Error: each Path item must be an object with Row and Col."
                                    .to_string();
                            };
                            let Some(r) = obj
                                .get("Row")
                                .or_else(|| obj.get("row"))
                                .and_then(|v| v.as_u64())
                            else {
                                return "Error: each Path item requires non-negative integer Row."
                                    .to_string();
                            };
                            let Some(c) = obj
                                .get("Col")
                                .or_else(|| obj.get("col"))
                                .and_then(|v| v.as_u64())
                            else {
                                return "Error: each Path item requires non-negative integer Col."
                                    .to_string();
                            };
                            pts.push(crate::terminal::TerminalHighlightPoint {
                                row: r.min(u16::MAX as u64) as u16,
                                col: c.min(u16::MAX as u64) as u16,
                            });
                        }
                        pts
                    }
                    Some(_) => {
                        return "Error: Path must be an array of {Row, Col} points.".to_string()
                    }
                };
                let (row_start, row_end, col_start, col_end) = if !path.is_empty()
                    && args.get("RowStart").is_none()
                    && args.get("RowEnd").is_none()
                {
                    let min_r = path.iter().map(|p| p.row).min().unwrap_or(0);
                    let max_r = path.iter().map(|p| p.row).max().unwrap_or(0);
                    let min_c = path.iter().map(|p| p.col).min().unwrap_or(0);
                    let max_c = path.iter().map(|p| p.col).max().unwrap_or(0);
                    (min_r, max_r, Some(min_c), Some(max_c))
                } else {
                    let row_start = match args.get("RowStart").and_then(|v| v.as_u64()) {
                        Some(v) => v.min(u16::MAX as u64) as u16,
                        None => {
                            return "Error: provide RowStart and RowEnd (or Path with at least 2 points)."
                                .to_string()
                        }
                    };
                    let row_end = match args.get("RowEnd").and_then(|v| v.as_u64()) {
                        Some(v) => v.min(u16::MAX as u64) as u16,
                        None => {
                            return "Error: provide RowStart and RowEnd (or Path with at least 2 points)."
                                .to_string()
                        }
                    };
                    let col_start = match args.get("ColStart") {
                        None | Some(serde_json::Value::Null) => None,
                        Some(v) => match v.as_u64() {
                            Some(n) => Some(n.min(u16::MAX as u64) as u16),
                            None => {
                                return "Error: ColStart must be a non-negative integer."
                                    .to_string()
                            }
                        },
                    };
                    let col_end = match args.get("ColEnd") {
                        None | Some(serde_json::Value::Null) => None,
                        Some(v) => match v.as_u64() {
                            Some(n) => Some(n.min(u16::MAX as u64) as u16),
                            None => {
                                return "Error: ColEnd must be a non-negative integer.".to_string()
                            }
                        },
                    };
                    (row_start, row_end, col_start, col_end)
                };
                let color = match args.get("Color") {
                    None | Some(serde_json::Value::Null) => None,
                    Some(serde_json::Value::String(s)) => {
                        let norm = s.trim().to_ascii_lowercase();
                        if matches!(norm.as_str(), "amber" | "orange" | "cyan" | "green" | "red") {
                            Some(norm)
                        } else {
                            return "Error: Color must be one of amber, orange, cyan, green, or red."
                                .to_string();
                        }
                    }
                    Some(_) => return "Error: Color must be a string.".to_string(),
                };
                let label = match args.get("Label") {
                    None | Some(serde_json::Value::Null) => None,
                    Some(serde_json::Value::String(s)) => Some(s.clone()),
                    Some(_) => return "Error: Label must be a string.".to_string(),
                };
                let duration_ms = match args.get("DurationMs") {
                    None | Some(serde_json::Value::Null) => 6_000,
                    Some(v) => match v.as_u64() {
                        Some(ms) => ms.clamp(500, 30_000),
                        None => return "Error: DurationMs must be an integer.".to_string(),
                    },
                };
                let result = self
                    .terminal_manager
                    .highlight_terminal_region(
                        conversation_id,
                        terminal_id,
                        row_start,
                        row_end,
                        col_start,
                        col_end,
                        path,
                        color,
                        label,
                        duration_ms,
                    )
                    .await;
                match serde_json::to_string(&result) {
                    Ok(result) => result,
                    Err(error) => format!("Error serializing terminal highlight: {error}"),
                }
            }
            "capture_terminal_image" => {
                let terminal_id = match args.get("TerminalId") {
                    None | Some(serde_json::Value::Null) => None,
                    Some(serde_json::Value::String(value)) => Some(value.as_str()),
                    Some(_) => return "Error: TerminalId must be a string.".to_string(),
                };
                let include_ruler = match args.get("IncludeRuler") {
                    None | Some(serde_json::Value::Null) => true,
                    Some(serde_json::Value::Bool(value)) => *value,
                    Some(_) => return "Error: IncludeRuler must be a boolean.".to_string(),
                };
                let region = match parse_terminal_region_bounds(&args) {
                    Ok(v) => v,
                    Err(e) => return e,
                };
                let image = self
                    .terminal_manager
                    .request_terminal_image_with_region(
                        conversation_id,
                        terminal_id,
                        include_ruler,
                        region,
                    )
                    .await;
                if image.status != crate::terminal::TerminalScreenStatus::Available {
                    return serde_json::json!({
                        "status": "unavailable",
                        "bridge_reached": image.bridge_reached,
                        "terminal_id": image.terminal_id,
                        "resolution": image.resolution,
                        "candidates": image.candidates,
                        "reason": image.reason,
                    })
                    .to_string();
                }
                let Some(encoded) = image.data_base64.as_deref() else {
                    return serde_json::json!({
                        "status": "unavailable",
                        "terminal_id": image.terminal_id,
                        "reason": "Frontend did not return PNG data."
                    })
                    .to_string();
                };
                const MAX_TERMINAL_IMAGE_BASE64_BYTES: usize = 8 * 1024 * 1024;
                const MAX_TERMINAL_IMAGE_BYTES: usize = 6 * 1024 * 1024;
                const MAX_TERMINAL_CAPTURES_PER_CONVERSATION: usize = 20;
                if encoded.len() > MAX_TERMINAL_IMAGE_BASE64_BYTES {
                    return serde_json::json!({
                        "status": "unavailable",
                        "terminal_id": image.terminal_id,
                        "reason": "Captured terminal image exceeded size limit (6 MiB)."
                    })
                    .to_string();
                }
                use base64::Engine as _;
                let bytes = match base64::engine::general_purpose::STANDARD.decode(encoded) {
                    Ok(bytes) => bytes,
                    Err(error) => {
                        return format!("Error decoding captured terminal PNG: {error}");
                    }
                };
                if bytes.len() > MAX_TERMINAL_IMAGE_BYTES {
                    return serde_json::json!({
                        "status": "unavailable",
                        "terminal_id": image.terminal_id,
                        "reason": "Captured terminal image exceeded size limit (6 MiB)."
                    })
                    .to_string();
                }
                let capture_dir = Self::brain_dir(conversation_id).join("terminal-captures");
                if let Err(error) = tokio::fs::create_dir_all(&capture_dir).await {
                    return format!("Error creating terminal capture directory: {error}");
                }
                let ts = chrono::Utc::now().timestamp_millis();
                let safe_tid: String = image
                    .terminal_id
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
                    .collect();
                let filename = format!(
                    "{}-{ts}.png",
                    if safe_tid.is_empty() { "terminal" } else { &safe_tid }
                );
                let path = capture_dir.join(filename);
                if let Err(error) = tokio::fs::write(&path, &bytes).await {
                    return format!("Error writing captured terminal PNG: {error}");
                }
                prune_terminal_captures(&capture_dir, MAX_TERMINAL_CAPTURES_PER_CONVERSATION).await;
                serde_json::json!({
                    "status": "available",
                    "terminal_id": image.terminal_id,
                    "resolution": image.resolution,
                    "path": path.to_string_lossy(),
                    "width": image.width,
                    "height": image.height,
                    "rows": image.rows,
                    "cols": image.cols,
                    "active_buffer": image.active_buffer,
                    "mime_type": image.mime_type,
                    "bytes": bytes.len(),
                })
                .to_string()
            }
            "watch_terminal" => {
                let terminal_id = match args.get("TerminalId") {
                    None | Some(serde_json::Value::Null) => None,
                    Some(serde_json::Value::String(value)) => Some(value.as_str()),
                    Some(_) => return "Error: TerminalId must be a string.".to_string(),
                };
                let wait_for = match args.get("WaitFor") {
                    None | Some(serde_json::Value::Null) => {
                        crate::terminal::TerminalWatchTarget::Any
                    }
                    Some(serde_json::Value::String(s)) => match s.as_str() {
                        "command_exit" => crate::terminal::TerminalWatchTarget::CommandExit,
                        "non_zero_exit" => crate::terminal::TerminalWatchTarget::NonZeroExit,
                        "pattern" => crate::terminal::TerminalWatchTarget::Pattern,
                        "any" => crate::terminal::TerminalWatchTarget::Any,
                        _ => {
                            return "Error: WaitFor must be command_exit, non_zero_exit, pattern, or any."
                                .to_string()
                        }
                    },
                    Some(_) => return "Error: WaitFor must be a string.".to_string(),
                };
                let pattern = match args.get("Pattern") {
                    None | Some(serde_json::Value::Null) => None,
                    Some(serde_json::Value::String(value)) => Some(value.as_str()),
                    Some(_) => return "Error: Pattern must be a string.".to_string(),
                };
                let timeout_ms = match args.get("TimeoutMs") {
                    None | Some(serde_json::Value::Null) => 30_000,
                    Some(v) => match v.as_u64() {
                        Some(ms) => ms.min(300_000),
                        None => return "Error: TimeoutMs must be a non-negative integer.".to_string(),
                    },
                };
                let include_screen = match args.get("IncludeScreen") {
                    None | Some(serde_json::Value::Null) => true,
                    Some(serde_json::Value::Bool(value)) => *value,
                    Some(_) => return "Error: IncludeScreen must be a boolean.".to_string(),
                };
                let max_chars = match args.get("MaxChars") {
                    None | Some(serde_json::Value::Null) => 16_000,
                    Some(v) => match v.as_u64() {
                        Some(n) if n > 0 => n.min(40_000) as usize,
                        _ => return "Error: MaxChars must be a positive integer.".to_string(),
                    },
                };
                let cancel_token = self.task_cancel_token(task_id).await;
                let wake_notify = self.steering_notifier(conversation_id).await;
                let mut result = self
                    .terminal_manager
                    .watch_terminal_with_wake(
                        conversation_id,
                        terminal_id,
                        wait_for,
                        pattern,
                        timeout_ms,
                        include_screen,
                        max_chars,
                        cancel_token,
                        Some(wake_notify),
                    )
                    .await;
                if let Some(screen) = result.screen.as_mut() {
                    screen.compact_for_llm();
                }
                match serde_json::to_string(&result) {
                    Ok(result) => result,
                    Err(error) => format!("Error serializing terminal watch result: {error}"),
                }
            }
            "identify_terminal_app" | "detect_terminal_mode" | "extract_terminal_regions" => {
                let terminal_id = match args.get("TerminalId") {
                    None => None,
                    Some(serde_json::Value::String(value)) => Some(value.as_str()),
                    Some(_) => return "Error: TerminalId must be a string.".to_string(),
                };
                let max_chars = match args.get("MaxChars") {
                    None => 16_000,
                    Some(value) => match value.as_u64() {
                        Some(max_chars) if max_chars > 0 => max_chars.min(40_000) as usize,
                        _ => return "Error: MaxChars must be a positive integer.".to_string(),
                    },
                };
                let snapshot = self
                    .terminal_manager
                    .request_terminal_screen(conversation_id, terminal_id, max_chars)
                    .await;
                if snapshot.status != crate::terminal::TerminalScreenStatus::Available {
                    return format!(
                        "Error: terminal screen unavailable ({}).",
                        snapshot.reason.unwrap_or_else(|| "unknown reason".to_string())
                    );
                }
                let reg = crate::terminal::app_registry::current_registry();
                let serialized = if name == "detect_terminal_mode" {
                    serde_json::to_string(&crate::terminal::app_registry::detect_mode_with_colors(
                        &reg,
                        &snapshot.viewport_text,
                        &snapshot.viewport_colors,
                    ))
                } else if name == "extract_terminal_regions" {
                    serde_json::to_string(&crate::terminal::app_registry::extract_regions_with_colors(
                        &reg,
                        &snapshot.viewport_text,
                        &snapshot.viewport_colors,
                        snapshot.rows,
                        snapshot.cols,
                    ))
                } else {
                    serde_json::to_string(&crate::terminal::app_registry::detect_app_with_colors(
                        &reg,
                        &snapshot.viewport_text,
                        &snapshot.viewport_colors,
                    ))
                };
                match serialized {
                    Ok(result) => result,
                    Err(error) => format!("Error serializing app detection: {error}"),
                }
            }
            "tui_registry_list" => {
                let reg = crate::terminal::app_registry::current_registry();
                serde_json::to_string_pretty(&reg.apps).unwrap_or_else(|e| format!("Error: {e}"))
            }
            "tui_registry_add" => {
                let name = match args.get("name").and_then(|v| v.as_str()) {
                    Some(s) => s.to_string(),
                    None => return "Error: 'name' is required.".to_string(),
                };
                let detection: Vec<crate::terminal::app_registry::DetectionPattern> =
                    args.get("detection").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default();
                let modes: Vec<crate::terminal::app_registry::ModeDef> =
                    args.get("modes").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default();
                let keybindings: Vec<crate::terminal::app_registry::KeybindingDef> =
                    args.get("keybindings").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default();
                let regions: Vec<crate::terminal::app_registry::RegionDef> =
                    args.get("regions").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default();
                let app = crate::terminal::app_registry::AppDef {
                    name: name.clone(),
                    detection,
                    modes,
                    keybindings,
                    regions,
                };
                match crate::terminal::app_registry::mutate_registry(|r| r.add(app)) {
                    Ok(_) => format!("Added '{name}' to the TUI registry."),
                    Err(e) => format!("Error: {e}"),
                }
            }
            "tui_registry_remove" => {
                let name = match args.get("name").and_then(|v| v.as_str()) {
                    Some(s) => s.to_string(),
                    None => return "Error: 'name' is required.".to_string(),
                };
                match crate::terminal::app_registry::mutate_registry(|r| r.remove(&name)) {
                    Ok(_) => format!("Removed '{name}' from the TUI registry."),
                    Err(e) => format!("Error: {e}"),
                }
            }
            "define_subagent" => {
                let name = args.get("Name").and_then(|v| v.as_str()).unwrap_or("custom").to_string();
                let desc = args.get("Description").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let sp = args.get("SystemPrompt").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let write = args.get("EnableWriteTools").and_then(|v| v.as_bool()).unwrap_or(false);
                let mcp = args.get("EnableMCPTools").and_then(|v| v.as_bool()).unwrap_or(false);
                self.subagent_defs.write().await.insert(
                    name.clone(),
                    SubagentDefinition {
                        name: name.clone(),
                        description: desc,
                        system_prompt: sp,
                        enable_write_tools: write,
                        enable_mcp_tools: mcp,
                    },
                );
                format!("Defined subagent type '{}'", name)
            }
            "invoke_subagent" => {
                let type_name = args.get("TypeName").and_then(|v| v.as_str()).unwrap_or("self").to_string();
                let role = args.get("Role").and_then(|v| v.as_str()).unwrap_or("Subagent").to_string();
                let prompt = args.get("Prompt").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let model = args.get("Model").and_then(|v| v.as_str()).map(|s| s.to_string());
                let out = self
                    .run_subagent(
                        conversation_id,
                        task_id,
                        workspace_path,
                        &type_name,
                        &role,
                        &prompt,
                        model,
                        enable_write,
                        enable_mcp,
                    )
                    .await;
                self.sync_conversation_telemetry(conversation_id).await;
                out
            }
            "send_message" => {
                let recipient = args.get("Recipient").and_then(|v| v.as_str()).unwrap_or("");
                let msg = args.get("Message").and_then(|v| v.as_str()).unwrap_or("");
                let out = self.message_subagent(task_id, recipient, msg).await;
                self.sync_conversation_telemetry(conversation_id).await;
                out
            }
            "manage_subagents" => {
                let action = args.get("Action").and_then(|v| v.as_str()).unwrap_or("list");
                let out = match action {
                    "list" => {
                        let list: Vec<SubagentInfo> = self.subagents.read().await.values().cloned().collect();
                        serde_json::to_string_pretty(&list).unwrap_or_default()
                    }
                    "kill_all" => {
                        self.subagents.write().await.clear();
                        "Killed all subagents.".to_string()
                    }
                    "kill" => {
                        if let Some(ids) = args.get("ConversationIds").and_then(|v| v.as_array()) {
                            let mut subs = self.subagents.write().await;
                            for id in ids {
                                if let Some(s) = id.as_str() {
                                    subs.remove(s);
                                }
                            }
                        }
                        "Killed specified subagents.".to_string()
                    }
                    _ => "Unknown action".to_string(),
                };
                self.sync_conversation_telemetry(conversation_id).await;
                out
            }
            "schedule" => {
                let action = args
                    .get("Action")
                    .and_then(|v| v.as_str())
                    .unwrap_or("create");
                // Gate schedule create/update/run_now behind explicit user
                // approval so a subagent cannot silently create recurring tasks.
                if matches!(action, "create" | "update" | "run_now") {
                    let summary = format!("Schedule task action: {action}");
                    match self
                        .request_approval(
                            conversation_id,
                            task_id,
                            &summary,
                            &summary,
                            None,
                            120,
                        )
                        .await
                    {
                        ApprovalOutcome::Approved => {}
                        ApprovalOutcome::Denied => {
                            return format!("Schedule action '{action}' denied by user.");
                        }
                        ApprovalOutcome::Cancelled => {
                            return format!("Schedule action '{action}' cancelled.");
                        }
                        ApprovalOutcome::TimedOut => {
                            return format!("Schedule action '{action}' timed out awaiting approval.");
                        }
                        ApprovalOutcome::SuppressedAfterTimeout => {
                            return format!("Schedule action '{action}' suppressed after prior timeout.");
                        }
                        ApprovalOutcome::Dropped => {
                            return format!("Schedule action '{action}' dropped.");
                        }
                    }
                }
                match action {
                    "list" => {
                        let cfg = self.config.get().await;
                        serde_json::to_string_pretty(&cfg.workspace.scheduled_tasks)
                            .unwrap_or_else(|_| "[]".to_string())
                    }
                    "delete" => {
                        let target_id = args
                            .get("TaskId")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        if target_id.is_empty() {
                            return "TaskId is required for Action='delete'.".to_string();
                        }
                        let mut removed = false;
                        if let Err(error) = self
                            .config
                            .update(|config| {
                                let before = config.workspace.scheduled_tasks.len();
                                config.workspace.scheduled_tasks.retain(|t| t.id != target_id);
                                removed = config.workspace.scheduled_tasks.len() < before;
                            })
                            .await
                        {
                            return format!("Failed to delete scheduled task: {error:#}");
                        }
                        if !removed {
                            return format!("Scheduled task '{}' not found.", target_id);
                        }
                        if let Some(handle) = self.app_handle.read().await.as_ref() {
                            let _ = handle.emit(
                                "scheduled-task-updated",
                                serde_json::json!({ "task_id": target_id, "deleted": true }),
                            );
                        }
                        format!("Scheduled task '{}' deleted.", target_id)
                    }
                    "update" => {
                        let target_id = args
                            .get("TaskId")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        if target_id.is_empty() {
                            return "TaskId is required for Action='update'.".to_string();
                        }
                        let mut found = false;
                        if let Err(error) = self
                            .config
                            .update(|config| {
                                if let Some(task) = config
                                    .workspace
                                    .scheduled_tasks
                                    .iter_mut()
                                    .find(|t| t.id == target_id)
                                {
                                    found = true;
                                    if let Some(name) = args.get("Name").and_then(|v| v.as_str()) {
                                        let trimmed = name.trim();
                                        if !trimmed.is_empty() {
                                            task.name = trimmed.to_string();
                                        }
                                    }
                                    if let Some(prompt) = args.get("Prompt").and_then(|v| v.as_str())
                                    {
                                        let trimmed = prompt.trim();
                                        if !trimmed.is_empty() {
                                            task.prompt = trimmed.to_string();
                                        }
                                    }
                                    if let Some(cron) =
                                        args.get("CronExpression").and_then(|v| v.as_str())
                                    {
                                        let trimmed = cron.trim();
                                        task.cron_expression = if trimmed.is_empty() {
                                            None
                                        } else {
                                            Some(trimmed.to_string())
                                        };
                                    }
                                    if let Some(enabled) =
                                        args.get("Enabled").and_then(|v| v.as_bool())
                                    {
                                        task.enabled = enabled;
                                    }
                                    if let Some(skill) = args.get("Skill").and_then(|v| v.as_str())
                                    {
                                        let trimmed = skill.trim();
                                        task.skill = if trimmed.is_empty() {
                                            None
                                        } else {
                                            Some(trimmed.to_string())
                                        };
                                    }
                                    if let Some(model) = args.get("Model").and_then(|v| v.as_str())
                                    {
                                        let trimmed = model.trim();
                                        task.model = if trimmed.is_empty() {
                                            None
                                        } else {
                                            Some(trimmed.to_string())
                                        };
                                    }
                                }
                            })
                            .await
                        {
                            return format!("Failed to update scheduled task: {error:#}");
                        }
                        if !found {
                            return format!("Scheduled task '{}' not found.", target_id);
                        }
                        if let Some(handle) = self.app_handle.read().await.as_ref() {
                            let _ = handle.emit(
                                "scheduled-task-updated",
                                serde_json::json!({ "task_id": target_id }),
                            );
                        }
                        format!("Scheduled task '{}' updated.", target_id)
                    }
                    "run_now" => {
                        let target_id = args
                            .get("TaskId")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        if target_id.is_empty() {
                            return "TaskId is required for Action='run_now'.".to_string();
                        }
                        let cfg = self.config.get().await;
                        let Some(task) = cfg
                            .workspace
                            .scheduled_tasks
                            .into_iter()
                            .find(|t| t.id == target_id)
                        else {
                            return format!("Scheduled task '{}' not found.", target_id);
                        };
                        let engine = AgentEngine {
                            inner: self.clone(),
                        };
                        match engine
                            .execute_scheduled_task(&task, "[Scheduled Task Manual Run]")
                            .await
                        {
                            Ok(conv_id) => format!(
                                "Triggered scheduled task '{}' in conversation '{}'.",
                                target_id, conv_id
                            ),
                            Err(error) => {
                                format!("Failed to run scheduled task '{}': {error:#}", target_id)
                            }
                        }
                    }
                    _ => {
                        let prompt = args
                            .get("Prompt")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        if prompt.is_empty() {
                            return "Scheduled task prompt cannot be empty.".to_string();
                        }
                        let name = args
                            .get("Name")
                            .and_then(|v| v.as_str())
                            .map(str::trim)
                            .filter(|v| !v.is_empty())
                            .map(str::to_string)
                            .unwrap_or_else(|| prompt.clone());
                        let skill = args
                            .get("Skill")
                            .and_then(|v| v.as_str())
                            .map(str::trim)
                            .filter(|v| !v.is_empty())
                            .map(str::to_string);
                        let model = args
                            .get("Model")
                            .and_then(|v| v.as_str())
                            .map(str::trim)
                            .filter(|v| !v.is_empty())
                            .map(str::to_string);
                        let enabled = args.get("Enabled").and_then(|v| v.as_bool()).unwrap_or(true);
                        let cron_expr = args
                            .get("CronExpression")
                            .and_then(|v| v.as_str())
                            .map(str::trim)
                            .filter(|value| !value.is_empty())
                            .map(str::to_string);
                        let dur_secs = args.get("DurationSeconds").and_then(|v| v.as_u64());
                        if cron_expr.is_some() == dur_secs.is_some() {
                            return "Provide exactly one of CronExpression or DurationSeconds."
                                .to_string();
                        }
                        let sched_id =
                            format!("sched-{}", &Uuid::new_v4().simple().to_string()[..8]);
                        let created_at = Utc::now().to_rfc3339();
                        let mut project_id = None;
                        if let Err(error) = self
                            .config
                            .update(|config| {
                                project_id = config.workspace.active_project_id.clone();
                                config.workspace.scheduled_tasks.push(
                                    crate::config::ScheduledTaskConfig {
                                        id: sched_id.clone(),
                                        name,
                                        prompt: prompt.clone(),
                                        cron_expression: cron_expr.clone(),
                                        duration_seconds: dur_secs,
                                        project_id: project_id.clone(),
                                        conversation_id: Some(conversation_id.to_string()),
                                        skill,
                                        model,
                                        enabled,
                                        created_at,
                                        fired_at: None,
                                        expired_at: None,
                                        last_run_at: None,
                                        last_run_conversation_id: None,
                                    },
                                );
                            })
                            .await
                        {
                            return format!("Failed to save scheduled task: {error:#}");
                        }
                        if enabled {
                            if let Some(secs) = dur_secs {
                                spawn_delayed_agent_task(
                                    self.clone(),
                                    secs,
                                    Some(conversation_id.to_string()),
                                    project_id,
                                    prompt.clone(),
                                    sched_id.clone(),
                                );
                            }
                        }
                        format!(
                            "Scheduled task '{}' created (cron={:?}, duration_seconds={:?})",
                            sched_id, cron_expr, dur_secs
                        )
                    }
                }
            }
            "swarm" => {
                let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("status");
                let out = match action {
                    "status" => {
                        let list: Vec<SubagentInfo> = self.subagents.read().await.values().cloned().collect();
                        serde_json::to_string_pretty(&list).unwrap_or_default()
                    }
                    "add" => {
                        let worker_name = args.get("name").and_then(|v| v.as_str()).unwrap_or("worker");
                        let brief = args.get("brief").and_then(|v| v.as_str()).unwrap_or("");
                        self.run_subagent(
                            conversation_id,
                            task_id,
                            workspace_path,
                            "self",
                            worker_name,
                            brief,
                            None,
                            enable_write,
                            enable_mcp,
                        )
                        .await
                    }
                    "kill" => {
                        let worker_name = args.get("name").and_then(|v| v.as_str()).unwrap_or("");
                        self.subagents.write().await.retain(|_, v| v.role != worker_name);
                        format!("Terminated swarm worker '{}'", worker_name)
                    }
                    "title" => {
                        let t = args.get("title").and_then(|v| v.as_str()).unwrap_or("Swarm");
                        format!("Swarm titled '{}'", t)
                    }
                    _ => "Swarm action completed".to_string(),
                };
                self.sync_conversation_telemetry(conversation_id).await;
                out
            }
            "manage_acceptance_criteria" => {
                let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("list");
                let mut updated_conv = None;
                {
                    let mut convs = self.conversations.write().await;
                    if let Some(c) = convs.get_mut(conversation_id) {
                        match action {
                            "add" => {
                                let description = args.get("description").and_then(|v| v.as_str()).unwrap_or("");
                                if !description.is_empty() {
                                    let criterion = AcceptanceCriterion {
                                        id: Uuid::new_v4().to_string(),
                                        description: description.to_string(),
                                        completed: false,
                                        created_at: Utc::now(),
                                        completed_at: None,
                                    };
                                    c.acceptance_criteria.push(criterion);
                                    updated_conv = Some(c.clone());
                                }
                            }
                            "update" => {
                                let id = args.get("id").and_then(|v| v.as_str()).unwrap_or("");
                                let completed = args.get("completed").and_then(|v| v.as_bool());
                                let description = args.get("description").and_then(|v| v.as_str());
                                if let Some(criterion) = c.acceptance_criteria.iter_mut().find(|ac| ac.id == id) {
                                    if let Some(comp) = completed {
                                        criterion.completed = comp;
                                        if comp {
                                            criterion.completed_at = Some(Utc::now());
                                        } else {
                                            criterion.completed_at = None;
                                        }
                                    }
                                    if let Some(desc) = description {
                                        criterion.description = desc.to_string();
                                    }
                                    updated_conv = Some(c.clone());
                                }
                            }
                            "remove" => {
                                let id = args.get("id").and_then(|v| v.as_str()).unwrap_or("");
                                c.acceptance_criteria.retain(|ac| ac.id != id);
                                updated_conv = Some(c.clone());
                            }
                            "list" => {}
                            _ => {}
                        }
                    }
                }
                if let Some(conv) = updated_conv {
                    let _ = self.persist_conversation(&conv).await;
                    self.emit_conversation(&conv).await;
                }
                let criteria: Vec<AcceptanceCriterion> = self
                    .conversations
                    .read()
                    .await
                    .get(conversation_id)
                    .map(|c| c.acceptance_criteria.clone())
                    .unwrap_or_default();
                serde_json::to_string_pretty(&criteria).unwrap_or_default()
            }
            "search_skills" => {
                let query = args
                    .get("Query")
                    .or_else(|| args.get("query"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                let limit = args
                    .get("Limit")
                    .or_else(|| args.get("limit"))
                    .and_then(|v| v.as_u64())
                    .map(|n| (n as usize).clamp(1, 20))
                    .unwrap_or(6);
                let (total_installed, matches) = self.skill_manager.search_skills(query, limit).await;
                let items: Vec<serde_json::Value> = matches
                    .into_iter()
                    .map(|(skill, score)| {
                        serde_json::json!({
                            "name": skill.name,
                            "description": skill.description,
                            "location": skill.path.to_string_lossy(),
                            "score": (score * 100.0).round() / 100.0,
                        })
                    })
                    .collect();
                serde_json::to_string_pretty(&serde_json::json!({
                    "query": query,
                    "total_installed": total_installed,
                    "matches": items,
                    "hint": "Call read_file on a skill's location to load its full instructions.",
                }))
                .unwrap_or_default()
            }
            "search_mcp_tools" => {
                let query = args
                    .get("Query")
                    .or_else(|| args.get("query"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                let server_filter = args
                    .get("Server")
                    .or_else(|| args.get("server"))
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                let limit = args
                    .get("Limit")
                    .or_else(|| args.get("limit"))
                    .and_then(|v| v.as_u64())
                    .map(|n| (n as usize).clamp(1, 10))
                    .unwrap_or(8);
                let all_tools = self.mcp_client.list_tools(None).await;
                let ranked = Self::rank_mcp_tools(&all_tools, query, server_filter, limit);
                let mut activated_keys: Vec<String> = Vec::with_capacity(ranked.len());
                let mut items: Vec<serde_json::Value> = Vec::with_capacity(ranked.len());
                for (idx, score) in ranked {
                    let tool = &all_tools[idx];
                    let key = Self::mcp_tool_key(tool);
                    activated_keys.push(key.clone());
                    items.push(serde_json::json!({
                        "tool_name": key,
                        "server_id": tool.server_id,
                        "name": tool.name,
                        "description": tool.description,
                        "parameters": Self::mcp_tool_parameter_names(tool),
                        "score": (score * 100.0).round() / 100.0,
                    }));
                }
                let active_count = self
                    .touch_active_mcp_tools(conversation_id, &activated_keys)
                    .await;
                serde_json::to_string_pretty(&serde_json::json!({
                    "query": query,
                    "server_filter": server_filter,
                    "total_connected_tools": all_tools.len(),
                    "activated": items,
                    "active_count": active_count,
                    "max_active_tools": MAX_ACTIVE_MCP_TOOLS,
                    "hint": "Activated MCP tools are attached to your tool list on the next turn.",
                }))
                .unwrap_or_default()
            }
            other if other.starts_with("mcp__") => {
                let _ = self
                    .touch_active_mcp_tools(conversation_id, &[other.to_string()])
                    .await;
                let rest = &other["mcp__".len()..];
                if let Some((server_id, tool_name)) = rest.split_once("__") {
                    let target_conv = self.root_conversation_id(conversation_id).await;
                    match self
                        .mcp_client
                        .call_tool_with_context(
                            MCPToolCallRequest {
                                server_id: server_id.to_string(),
                                tool_name: tool_name.to_string(),
                                arguments: args.clone(),
                            },
                            Some(&target_conv),
                        )
                        .await
                    {
                        Ok(resp) => serde_json::to_string_pretty(&resp).unwrap_or_default(),
                        Err(e) => format!("MCP Error: {}", e),
                    }
                } else {
                    format!("Invalid MCP tool name: {}", other)
                }
            }
            unknown => format!("Unknown tool: {}", unknown),
        };
        let mut hook_args = args.clone();
        let _ = self
            .skill_manager
            .run_lifecycle_hooks("PostToolUse", name, &mut hook_args, workspace_path)
            .await;
        result
    }

    pub(super) async fn emit_bg_task_event(&self, event: AgentBgTaskEvent) {
        if let Some(handle) = self.app_handle.read().await.as_ref() {
            let _ = handle.emit("agent-bg-task", event);
        }
    }

    pub(super) async fn run_shell_command(
        &self,
        conversation_id: &str,
        cmd_line: &str,
        workspace_path: Option<&str>,
        wait_ms: u64,
        is_daemon: bool,
        task_id: &str,
    ) -> String {
        let cwd = match workspace_path.filter(|s| !s.trim().is_empty()) {
            Some(s) => s.to_string(),
            None => {
                let scratch = Self::no_project_scratch_dir(conversation_id);
                let _ = std::fs::create_dir_all(&scratch);
                scratch.to_string_lossy().to_string()
            }
        };

        let mut cmd = if cfg!(windows) {
            let mut c = Command::new("cmd");
            c.args(["/C", cmd_line]);
            c
        } else {
            let mut c = Command::new("bash");
            c.args(["-c", cmd_line]);
            c
        };
        cmd.current_dir(&cwd)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        crate::terminal::configure_piped_command_for_os(&mut cmd, cfg!(windows));
        #[cfg(unix)]
        cmd.process_group(0);

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => return format!("Failed to spawn command: {}", e),
        };
        let child_pid = child.id().expect("child process has a pid");
        self.task_children
            .write()
            .await
            .entry(task_id.to_string())
            .or_default()
            .push(child_pid);
        let stdin = child.stdin.take();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let output = Arc::new(Mutex::new(String::new()));

        let mut handles = Vec::new();
        if let Some(out) = stdout {
            handles.push(spawn_capped_pipe_reader(out, output.clone()));
        }
        if let Some(err) = stderr {
            handles.push(spawn_capped_pipe_reader(err, output.clone()));
        }

        // Unique per command: the agent task id is shared by every command in
        // the task, so keying bg_commands by it let later commands clobber
        // (and on completion remove) earlier ones.
        let bg_task_id = Uuid::new_v4().to_string();
        let bg = Arc::new(BackgroundCommandTask {
            id: bg_task_id.clone(),
            command: cmd_line.to_string(),
            cwd: cwd.clone(),
            status: Arc::new(Mutex::new("running".to_string())),
            exit_code: Arc::new(Mutex::new(None)),
            output: output.clone(),
            stdin: Arc::new(Mutex::new(stdin)),
            child: Arc::new(Mutex::new(Some(child))),
        });
        {
            let mut bg_map = self.bg_commands.write().await;
            if bg_map.len() >= 50 {
                // Prune finished background commands before inserting a new one.
                let mut finished_ids = Vec::new();
                for (id, entry) in bg_map.iter() {
                    let mut is_finished = false;
                    if let Ok(mut child_opt) = entry.child.try_lock() {
                        if let Some(child) = child_opt.as_mut() {
                            if let Ok(Some(exit)) = child.try_wait() {
                                is_finished = true;
                                if let Ok(mut status) = entry.status.try_lock() {
                                    *status = "completed".to_string();
                                }
                                if let Ok(mut code) = entry.exit_code.try_lock() {
                                    *code = Some(exit.code().unwrap_or(-1));
                                }
                            }
                        }
                    }
                    if !is_finished {
                        if let Ok(status) = entry.status.try_lock() {
                            if *status != "running" {
                                is_finished = true;
                            }
                        }
                    }
                    if is_finished {
                        finished_ids.push(id.clone());
                    }
                }
                for id in finished_ids {
                    bg_map.remove(&id);
                }
            }
            bg_map.insert(bg_task_id.clone(), bg.clone());
        }

        if is_daemon {
            tokio::time::sleep(std::time::Duration::from_millis(wait_ms.min(1000))).await;
            let preview = output.lock().await.clone();
            self.emit_bg_task_event(AgentBgTaskEvent {
                conversation_id: conversation_id.to_string(),
                task_id: bg_task_id.clone(),
                command: cmd_line.to_string(),
                cwd: cwd.clone(),
                status: "running".to_string(),
                exit_code: None,
                output_preview: preview.chars().rev().take(600).collect::<String>().chars().rev().collect(),
            })
            .await;
            return format!("Started daemon task {}:\n{}", bg_task_id, preview);
        }

        let start = std::time::Instant::now();
        let timeout = std::time::Duration::from_millis(wait_ms.max(100));
        let mut emitted_running = false;
        loop {
            if let Some(child_ref) = bg.child.lock().await.as_mut() {
                if let Ok(Some(status)) = child_ref.try_wait() {
                    let code = status.code().unwrap_or(-1);
                    *bg.status.lock().await = "completed".to_string();
                    *bg.exit_code.lock().await = Some(code);
                    if let Some(pids) = self.task_children.write().await.get_mut(task_id) {
                        pids.retain(|pid| *pid != child_pid);
                    }
                    // Close stdin so reader tasks hit EOF and finish draining the pipes.
                    drop(bg.stdin.lock().await.take());
                    for h in handles {
                        let _ = h.await;
                    }
                    let out = output.lock().await.clone();
                    if emitted_running {
                        self.emit_bg_task_event(AgentBgTaskEvent {
                            conversation_id: conversation_id.to_string(),
                            task_id: bg_task_id.clone(),
                            command: cmd_line.to_string(),
                            cwd: cwd.clone(),
                            status: "completed".to_string(),
                            exit_code: Some(code),
                            output_preview: out.chars().rev().take(600).collect::<String>().chars().rev().collect(),
                        })
                        .await;
                    }
                    // Prune the completed entry so the map does not grow unboundedly.
                    self.bg_commands.write().await.remove(&bg_task_id);
                    return format!(
                        "Command exited with code {}.\nOutput:\n{}",
                        code,
                        cap_command_output(&out, RUN_COMMAND_MAX_OUTPUT_CHARS)
                    );
                }
            }
            if !emitted_running && start.elapsed() >= std::time::Duration::from_millis(350) {
                emitted_running = true;
                let preview = output.lock().await.clone();
                self.emit_bg_task_event(AgentBgTaskEvent {
                    conversation_id: conversation_id.to_string(),
                    task_id: bg_task_id.clone(),
                    command: cmd_line.to_string(),
                    cwd: cwd.clone(),
                    status: "running".to_string(),
                    exit_code: None,
                    output_preview: preview.chars().rev().take(600).collect::<String>().chars().rev().collect(),
                })
                .await;
            }
            if start.elapsed() >= timeout {
                let out = output.lock().await.clone();
                self.emit_bg_task_event(AgentBgTaskEvent {
                    conversation_id: conversation_id.to_string(),
                    task_id: bg_task_id.clone(),
                    command: cmd_line.to_string(),
                    cwd: cwd.clone(),
                    status: "running".to_string(),
                    exit_code: None,
                    output_preview: out.chars().rev().take(600).collect::<String>().chars().rev().collect(),
                })
                .await;
                return format!(
                    "Command still running in background (TaskId: {}). Partial output:\n{}",
                    bg_task_id,
                    cap_command_output(&out, RUN_COMMAND_MAX_OUTPUT_CHARS)
                );
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    }

    pub(super) async fn refresh_bg_task_state(t: &BackgroundCommandTask) -> (String, Option<i32>) {
        if let Some(child_ref) = t.child.lock().await.as_mut() {
            if let Ok(Some(status)) = child_ref.try_wait() {
                let code = status.code().unwrap_or(-1);
                *t.status.lock().await = "completed".to_string();
                *t.exit_code.lock().await = Some(code);
            }
        }
        let st = t.status.lock().await.clone();
        let code = *t.exit_code.lock().await;
        (st, code)
    }

    pub(super) async fn handle_manage_task(&self, action: &str, task_id: Option<&str>, input: Option<&str>) -> String {
        match action {
            "list" => {
                let tasks: Vec<Arc<BackgroundCommandTask>> =
                    self.bg_commands.read().await.values().cloned().collect();
                let mut items = Vec::new();
                for t in tasks {
                    let (st, code) = Self::refresh_bg_task_state(&t).await;
                    items.push(serde_json::json!({
                        "task_id": t.id,
                        "command": t.command,
                        "cwd": t.cwd,
                        "status": st,
                        "exit_code": code
                    }));
                }
                serde_json::to_string_pretty(&items).unwrap_or_default()
            }
            "status" => {
                let Some(id) = task_id else {
                    return "TaskId required".to_string();
                };
                let task_opt = self.bg_commands.read().await.get(id).cloned();
                if let Some(t) = task_opt {
                    let (st, _) = Self::refresh_bg_task_state(&t).await;
                    let out = t.output.lock().await.clone();
                    format!("Task {} ({}):\n{}", t.id, st, out)
                } else {
                    format!("Task not found: {}", id)
                }
            }
            "send_input" => {
                let Some(id) = task_id else {
                    return "TaskId required".to_string();
                };
                let task_opt = self.bg_commands.read().await.get(id).cloned();
                if let Some(t) = task_opt {
                    if let Some(stdin) = t.stdin.lock().await.as_mut() {
                        let data = input.unwrap_or("");
                        let _ = stdin.write_all(data.as_bytes()).await;
                        let _ = stdin.flush().await;
                        return format!("Sent input to {}", id);
                    }
                    "Task stdin closed".to_string()
                } else {
                    format!("Task not found: {}", id)
                }
            }
            "kill" => {
                let Some(id) = task_id else {
                    return "TaskId required".to_string();
                };
                let task_opt = self.bg_commands.read().await.get(id).cloned();
                if let Some(t) = task_opt {
                    if let Some(child) = t.child.lock().await.as_mut() {
                        let _ = child.kill().await;
                    }
                    *t.status.lock().await = "killed".to_string();
                    format!("Killed task {}", id)
                } else {
                    format!("Task not found: {}", id)
                }
            }
            _ => format!("Unknown manage_task action: {}", action),
        }
    }
}
