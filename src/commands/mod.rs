//! Tauri Command Handlers for Supergravity
//!
//! All commands exposed to the frontend via Tauri's invoke system

use serde::Deserialize;
use tauri::{Emitter, Manager, State};

use crate::AppState;

// Re-export fs types for command handlers
pub use crate::fs::{
    CopyPathRequest, CreateDirRequest, DeletePathRequest, EditFileRequest, ListDirRequest,
    MovePathRequest, ReadFileRangeRequest, ReadFileRequest, SearchFilesRequest, WriteFileRequest,
};

#[derive(Debug, Clone, Deserialize)]
pub struct SearchFilesCommandRequest {
    pub path: String,
    pub pattern: String,
    #[serde(default)]
    pub ignore_patterns: Option<Vec<String>>,
    #[serde(default)]
    pub file_pattern: Option<String>,
}

pub mod fs_commands {
    use super::*;

    #[tauri::command(rename_all = "snake_case")]
    pub async fn read_file(
        _state: State<'_, AppState>,
        request: ReadFileRequest,
    ) -> Result<crate::fs::ReadFileResponse, String> {
        crate::fs::read_file(request).await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn write_file(
        _state: State<'_, AppState>,
        request: WriteFileRequest,
    ) -> Result<(), String> {
        crate::fs::write_file(request).await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn edit_file(
        _state: State<'_, AppState>,
        request: EditFileRequest,
    ) -> Result<(), String> {
        crate::fs::edit_file(request).await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn list_dir(
        _state: State<'_, AppState>,
        request: ListDirRequest,
    ) -> Result<crate::fs::ListDirResponse, String> {
        crate::fs::list_dir(request).await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn create_dir(
        _state: State<'_, AppState>,
        request: CreateDirRequest,
    ) -> Result<(), String> {
        crate::fs::create_dir(request).await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn delete_path(
        _state: State<'_, AppState>,
        request: DeletePathRequest,
    ) -> Result<(), String> {
        crate::fs::delete_path(request).await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn copy_path(
        _state: State<'_, AppState>,
        request: CopyPathRequest,
    ) -> Result<(), String> {
        crate::fs::copy_path(request).await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn move_path(
        _state: State<'_, AppState>,
        request: MovePathRequest,
    ) -> Result<(), String> {
        crate::fs::move_path(request).await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn search_files(
        _state: State<'_, AppState>,
        request: SearchFilesCommandRequest,
    ) -> Result<Vec<crate::fs::SearchResult>, String> {
        crate::fs::search_files_with_filter(
            SearchFilesRequest {
                path: request.path,
                pattern: request.pattern,
                ignore_patterns: request.ignore_patterns,
            },
            request.file_pattern,
        )
        .await
        .map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn read_file_range(
        _state: State<'_, AppState>,
        request: ReadFileRangeRequest,
    ) -> Result<crate::fs::ReadFileRangeResponse, String> {
        crate::fs::read_file_range(request).await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn watch_path(
        state: State<'_, AppState>,
        path: String,
    ) -> Result<(), String> {
        state.fs_watcher.watch_path(&path).map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn unwatch_path(
        state: State<'_, AppState>,
        path: String,
    ) -> Result<(), String> {
        state.fs_watcher.unwatch_path(&path).map_err(|e| e.to_string())
    }
}

pub mod terminal {
    use super::*;

    #[tauri::command(rename_all = "snake_case")]
    pub fn log_frontend(level: String, message: String) {
        match level.as_str() {
            "error" => tracing::error!(target: "frontend", "{message}"),
            _ => tracing::info!(target: "frontend", "{message}"),
        }
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn spawn_terminal(
        state: State<'_, AppState>,
        request: crate::terminal::SpawnTerminalRequest,
        conversation_id: Option<String>,
    ) -> Result<crate::terminal::Terminal, String> {
        let terminal = state
            .terminal_manager
            .spawn_terminal_with_env(request, state.agent_engine.terminal_env(conversation_id.as_deref()).await)
            .await
            .map_err(|e| e.to_string())?;
        if let Some(conversation_id) = conversation_id.filter(|id| !id.trim().is_empty()) {
            if let Err(error) = state
                .terminal_manager
                .focus_terminal_for_conversation(&terminal.id, &conversation_id)
                .await
            {
                let _ = state.terminal_manager.kill_terminal(&terminal.id).await;
                return Err(error.to_string());
            }
            return state
                .terminal_manager
                .get_terminal(&terminal.id)
                .await
                .ok_or_else(|| "Spawned terminal was closed before registration completed".to_string());
        }
        Ok(terminal)
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn write_terminal(
        state: State<'_, AppState>,
        request: crate::terminal::WriteTerminalRequest,
    ) -> Result<(), String> {
        state
            .terminal_manager
            .record_human_input(&request.terminal_id)
            .await;
        state.terminal_manager.write_terminal(request).await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn set_terminal_coop_mode(
        state: State<'_, AppState>,
        terminal_id: String,
        mode: crate::terminal::TerminalCoopMode,
    ) -> Result<crate::terminal::Terminal, String> {
        state
            .terminal_manager
            .set_terminal_coop_mode(&terminal_id, mode)
            .await
            .map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn set_terminal_mcp_shared(
        state: State<'_, AppState>,
        terminal_id: String,
        shared: bool,
    ) -> Result<crate::terminal::Terminal, String> {
        state
            .terminal_manager
            .set_terminal_mcp_shared(&terminal_id, shared)
            .await
            .map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn resize_terminal(
        state: State<'_, AppState>,
        request: crate::terminal::ResizeTerminalRequest,
    ) -> Result<crate::terminal::TerminalResizeResult, String> {
        state.terminal_manager.resize_terminal(request).await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn kill_terminal(
        state: State<'_, AppState>,
        terminal_id: String,
    ) -> Result<(), String> {
        state.terminal_manager.kill_terminal(&terminal_id).await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn list_terminals(
        state: State<'_, AppState>,
    ) -> Result<Vec<crate::terminal::Terminal>, String> {
        Ok(state.terminal_manager.list_terminals().await)
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn get_terminal_output(
        state: State<'_, AppState>,
        terminal_id: String,
    ) -> Result<Option<String>, String> {
        Ok(state.terminal_manager.get_output(&terminal_id).await)
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn focus_terminal_for_conversation(
        state: State<'_, AppState>,
        terminal_id: String,
        conversation_id: String,
    ) -> Result<crate::terminal::Terminal, String> {
        state
            .terminal_manager
            .focus_terminal_for_conversation(&terminal_id, &conversation_id)
            .await
            .map_err(|error| error.to_string())?;
        state
            .terminal_manager
            .get_terminal(&terminal_id)
            .await
            .ok_or_else(|| "Focused terminal disappeared before it could be returned".to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn clear_ui_focused_terminal(
        state: State<'_, AppState>,
    ) -> Result<(), String> {
        state.terminal_manager.clear_ui_focused_terminal().await;
        Ok(())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn respond_terminal_state(
        state: State<'_, AppState>,
        request_id: String,
        response: crate::terminal::TerminalStateResponse,
    ) -> Result<bool, String> {
        Ok(state
            .terminal_manager
            .resolve_terminal_state_request(&request_id, response)
            .await)
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn report_terminal_screen_change(
        state: State<'_, AppState>,
        event: crate::terminal::TerminalScreenChangeEvent,
    ) -> Result<bool, String> {
        Ok(state
            .terminal_manager
            .report_terminal_screen_change(event)
            .await)
    }
}

pub mod llm {
    use super::*;

    #[tauri::command(rename_all = "snake_case")]
    pub async fn list_providers(
        state: State<'_, AppState>,
    ) -> Result<Vec<crate::llm::LLMProvider>, String> {
        Ok(state.llm_providers.list_providers().await)
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn add_provider(
        state: State<'_, AppState>,
        config: crate::config::LLMProviderConfig,
    ) -> Result<crate::llm::LLMProvider, String> {
        state.llm_providers.add_provider(config).await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn remove_provider(
        state: State<'_, AppState>,
        id: String,
    ) -> Result<(), String> {
        state.llm_providers.remove_provider(&id).await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn set_active_provider(
        state: State<'_, AppState>,
        id: String,
    ) -> Result<(), String> {
        state.llm_providers.set_active_provider(&id).await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn chat_completion(
        state: State<'_, AppState>,
        request: crate::llm::ChatCompletionRequest,
    ) -> Result<crate::llm::ChatCompletionResponse, String> {
        state.llm_providers.chat_completion(request).await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn stream_chat_completion(
        state: State<'_, AppState>,
        request: crate::llm::ChatCompletionRequest,
        window: tauri::WebviewWindow,
    ) -> Result<(), String> {
        let window_clone = window.clone();
        state.llm_providers.stream_chat_completion(request, move |chunk| {
            let _ = window_clone.emit("llm-stream-chunk", chunk);
        }).await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn list_models(
        state: State<'_, AppState>,
        provider_id: Option<String>,
    ) -> Result<Vec<crate::llm::LLMModel>, String> {
        state.llm_providers.list_models(provider_id.as_deref()).await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn refresh_provider_models(
        state: State<'_, AppState>,
        provider_id: String,
    ) -> Result<Vec<crate::llm::LLMModel>, String> {
        state.llm_providers.refresh_provider_models(&provider_id).await.map_err(|e| e.to_string())?;
        state.llm_providers.list_models(Some(&provider_id)).await.map_err(|e| e.to_string())
    }
}

pub mod mcp {
    use super::*;

    #[tauri::command(rename_all = "snake_case")]
    pub async fn list_servers(
        state: State<'_, AppState>,
    ) -> Result<Vec<crate::mcp::MCPServer>, String> {
        Ok(state.mcp_client.list_servers().await)
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn reload_servers(
        state: State<'_, AppState>,
    ) -> Result<Vec<crate::mcp::MCPServer>, String> {
        state.mcp_client.reload_servers().await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn add_server(
        state: State<'_, AppState>,
        config: crate::config::MCPServerConfig,
    ) -> Result<crate::mcp::MCPServer, String> {
        state.mcp_client.add_server(config).await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn remove_server(
        state: State<'_, AppState>,
        id: String,
    ) -> Result<(), String> {
        state.mcp_client.remove_server(&id).await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn connect_server(
        state: State<'_, AppState>,
        id: String,
    ) -> Result<crate::mcp::MCPServer, String> {
        state.mcp_client.connect_server(&id).await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn disconnect_server(
        state: State<'_, AppState>,
        id: String,
    ) -> Result<crate::mcp::MCPServer, String> {
        state.mcp_client.disconnect_server(&id).await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn list_tools(
        state: State<'_, AppState>,
        server_id: Option<String>,
    ) -> Result<Vec<crate::mcp::MCPTool>, String> {
        Ok(state.mcp_client.list_tools(server_id.as_deref()).await)
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn call_tool(
        state: State<'_, AppState>,
        request: crate::mcp::MCPToolCallRequest,
    ) -> Result<crate::mcp::MCPToolCallResponse, String> {
        state.mcp_client.call_tool(request).await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn get_mcp_host_status(
        state: State<'_, AppState>,
    ) -> Result<crate::mcp::server::McpHostStatus, String> {
        Ok(state.mcp_host_server.status().await)
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn set_mcp_host_enabled(
        state: State<'_, AppState>,
        enabled: bool,
        expose_browser_tools: Option<bool>,
        port: Option<u16>,
    ) -> Result<crate::mcp::server::McpHostStatus, String> {
        let browser_flag = expose_browser_tools;
        state
            .config
            .update(|cfg| {
                cfg.mcp.expose_server = enabled;
                if let Some(b) = browser_flag {
                    cfg.mcp.expose_browser_tools = b;
                }
                if let Some(p) = port {
                    cfg.mcp.expose_port = if p == 0 { None } else { Some(p) };
                }
            })
            .await
            .map_err(|e| e.to_string())?;

        if enabled {
            state
                .mcp_host_server
                .start(port, expose_browser_tools)
                .await
                .map_err(|e| e.to_string())
        } else {
            state.mcp_host_server.stop().await;
            Ok(state.mcp_host_server.status().await)
        }
    }
}

pub mod agent {
    use super::*;

    #[tauri::command(rename_all = "snake_case")]
    pub async fn start_agent_task(
        state: State<'_, AppState>,
        request: crate::agent::StartAgentTaskRequest,
    ) -> Result<crate::agent::AgentTask, String> {
        state.agent_engine.start_agent_task(request).await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn steer_agent_task(
        state: State<'_, AppState>,
        conversation_id: String,
        prompt: String,
        images: Option<Vec<String>>,
    ) -> Result<bool, String> {
        state
            .agent_engine
            .steer_agent_task(&conversation_id, prompt, images.unwrap_or_default())
            .await
            .map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn cancel_agent_task(
        state: State<'_, AppState>,
        task_id: String,
    ) -> Result<crate::agent::AgentTask, String> {
        state.agent_engine.cancel_agent_task(&task_id).await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn run_scheduled_task(
        state: State<'_, AppState>,
        task_id: String,
    ) -> Result<String, String> {
        let cfg = state.config.get().await;
        let task = cfg
            .workspace
            .scheduled_tasks
            .into_iter()
            .find(|t| t.id == task_id)
            .ok_or_else(|| format!("Scheduled task '{}' not found", task_id))?;
        state
            .agent_engine
            .execute_scheduled_task(&task, "[Scheduled Task Manual Run]")
            .await
            .map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn cancel_conversation_tasks(
        state: State<'_, AppState>,
        conversation_id: String,
    ) -> Result<Vec<crate::agent::AgentTask>, String> {
        state
            .agent_engine
            .cancel_conversation_tasks(&conversation_id)
            .await
            .map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn get_agent_status(
        state: State<'_, AppState>,
        task_id: String,
    ) -> Result<Option<crate::agent::AgentTask>, String> {
        Ok(state.agent_engine.get_agent_status(&task_id).await)
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn list_conversations(
        state: State<'_, AppState>,
    ) -> Result<Vec<crate::agent::Conversation>, String> {
        Ok(state.agent_engine.list_conversations().await)
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn create_conversation(
        state: State<'_, AppState>,
        conversation_id: Option<String>,
        title: Option<String>,
        system_prompt: Option<String>,
        workspace_path: Option<String>,
        project_id: Option<String>,
        worktree_mode: Option<crate::config::WorktreeMode>,
    ) -> Result<crate::agent::Conversation, String> {
        state
            .agent_engine
            .create_or_update_conversation(
                conversation_id,
                title,
                system_prompt,
                workspace_path,
                project_id,
                worktree_mode,
            )
            .await
            .map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn rename_conversation(
        state: State<'_, AppState>,
        conversation_id: String,
        title: String,
    ) -> Result<crate::agent::Conversation, String> {
        state
            .agent_engine
            .rename_conversation(&conversation_id, &title)
            .await
            .map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn set_conversation_reasoning_effort(
        state: State<'_, AppState>,
        conversation_id: String,
        reasoning_effort: Option<String>,
    ) -> Result<crate::agent::Conversation, String> {
        state
            .agent_engine
            .set_conversation_reasoning_effort(&conversation_id, reasoning_effort)
            .await
            .map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn delete_conversation(
        state: State<'_, AppState>,
        conversation_id: String,
    ) -> Result<(), String> {
        let _ = state
            .browser_manager
            .close_sessions_for_conversation(&conversation_id)
            .await;
        state
            .agent_engine
            .delete_conversation(&conversation_id)
            .await
            .map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn get_conversation(
        state: State<'_, AppState>,
        conversation_id: String,
    ) -> Result<Option<crate::agent::Conversation>, String> {
        Ok(state.agent_engine.get_conversation(&conversation_id).await)
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn send_message(
        state: State<'_, AppState>,
        request: crate::agent::SendMessageRequest,
    ) -> Result<crate::agent::Conversation, String> {
        state.agent_engine.send_message(request).await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn answer_question(
        state: State<'_, AppState>,
        question_id: String,
        answers: serde_json::Value,
    ) -> Result<(), String> {
        state.agent_engine.answer_question(&question_id, answers).await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn approve_command(
        state: State<'_, AppState>,
        approval_id: String,
        approved: bool,
        always_allow_pattern: Option<String>,
    ) -> Result<(), String> {
        state
            .agent_engine
            .approve_command(&approval_id, approved, always_allow_pattern)
            .await
            .map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn list_artifacts(
        state: State<'_, AppState>,
        conversation_id: String,
        include_trash: Option<bool>,
    ) -> Result<Vec<crate::agent::ArtifactInfo>, String> {
        state
            .agent_engine
            .list_artifacts(&conversation_id, include_trash)
            .await
            .map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn move_artifact_to_trash(
        state: State<'_, AppState>,
        conversation_id: String,
        artifact_path: String,
    ) -> Result<String, String> {
        state
            .agent_engine
            .move_artifact_to_trash(&conversation_id, &artifact_path)
            .await
            .map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn restore_artifact(
        state: State<'_, AppState>,
        conversation_id: String,
        trash_path: String,
    ) -> Result<String, String> {
        state
            .agent_engine
            .restore_artifact(&conversation_id, &trash_path)
            .await
            .map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn move_artifact_to_workspace(
        state: State<'_, AppState>,
        conversation_id: String,
        artifact_path: String,
        workspace_root: String,
        relative_dest: String,
        keep_copy: Option<bool>,
        overwrite: Option<bool>,
    ) -> Result<String, String> {
        state
            .agent_engine
            .move_artifact_to_workspace(
                &conversation_id,
                &artifact_path,
                &workspace_root,
                &relative_dest,
                keep_copy.unwrap_or(false),
                overwrite.unwrap_or(false),
            )
            .await
            .map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn empty_trash(
        state: State<'_, AppState>,
        conversation_id: String,
    ) -> Result<usize, String> {
        state
            .agent_engine
            .empty_trash(&conversation_id)
            .await
            .map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn save_upload(
        state: State<'_, AppState>,
        conversation_id: String,
        filename: String,
        base64_data: String,
    ) -> Result<crate::agent::ArtifactInfo, String> {
        state
            .agent_engine
            .save_upload_to_brain(&conversation_id, &filename, &base64_data)
            .await
            .map_err(|e| e.to_string())
    }
}

pub mod skills {
    use super::*;

    #[tauri::command(rename_all = "snake_case")]
    pub async fn list_skills(
        state: State<'_, AppState>,
        source: Option<String>,
        skill_type: Option<String>,
    ) -> Result<Vec<crate::skills::Skill>, String> {
        Ok(state.skill_manager.list_skills(source.as_deref(), skill_type.as_deref()).await)
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn load_skill(
        state: State<'_, AppState>,
        id: String,
    ) -> Result<crate::skills::Skill, String> {
        state.skill_manager.load_skill(&id).await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn unload_skill(
        state: State<'_, AppState>,
        id: String,
    ) -> Result<(), String> {
        state.skill_manager.unload_skill(&id).await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn reload_skills(
        state: State<'_, AppState>,
    ) -> Result<Vec<crate::skills::Skill>, String> {
        state.skill_manager.reload_skills().await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn get_skill_schema(
        state: State<'_, AppState>,
        id: String,
    ) -> Result<Option<crate::skills::SkillSchema>, String> {
        state.skill_manager.get_skill_schema(&id).await.map_err(|e| e.to_string())
    }
}

pub mod config {
    use super::*;

    #[tauri::command(rename_all = "snake_case")]
    pub async fn get_config(
        state: State<'_, AppState>,
    ) -> Result<crate::config::AppConfig, String> {
        Ok(state.config.get().await)
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn set_config(
        state: State<'_, AppState>,
        mut config: crate::config::AppConfig,
    ) -> Result<(), String> {
        for proj in &mut config.workspace.projects {
            for folder in &mut proj.folders {
                if folder.ssh_host.is_none() && !folder.path.is_empty() {
                    let inspected = crate::config::ProjectFolder::inspect(&folder.path, None);
                    if folder.name.is_empty() {
                        folder.name = inspected.name;
                    }
                    folder.is_git = inspected.is_git;
                    if inspected.git_branch.is_some() {
                        folder.git_branch = inspected.git_branch;
                    }
                }
            }
        }
        state.config.set(config).await.map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn reset_config(
        state: State<'_, AppState>,
    ) -> Result<(), String> {
        state.config.set(crate::config::AppConfig::default()).await.map_err(|e| e.to_string())
    }

    #[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
    pub struct UpdateCheckResult {
        pub current_version: String,
        pub latest_version: Option<String>,
        pub update_available: bool,
        pub release_url: String,
        pub notes: Option<String>,
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn check_for_updates() -> Result<UpdateCheckResult, String> {
        let current = env!("CARGO_PKG_VERSION").to_string();
        let default_url = "https://github.com/Zloduh/Supergravity/releases/latest".to_string();

        let offline = std::env::var("SUPERGRAVITY_OFFLINE_NO_DISCOVER")
            .map(|v| v.trim() == "1" || v.trim().eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        if offline {
            return Ok(UpdateCheckResult {
                current_version: current,
                latest_version: None,
                update_available: false,
                release_url: default_url,
                notes: None,
            });
        }

        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(8))
            .user_agent(format!("Supergravity/{}", current))
            .build()
            .map_err(|e| e.to_string())?;

        let resp = client
            .get("https://api.github.com/repos/Zloduh/Supergravity/releases/latest")
            .send()
            .await
            .map_err(|e| format!("Update check failed: {}", e))?;

        if !resp.status().is_success() {
            return Ok(UpdateCheckResult {
                current_version: current,
                latest_version: None,
                update_available: false,
                release_url: default_url,
                notes: None,
            });
        }

        let json: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
        let tag = json
            .get("tag_name")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().trim_start_matches('v').to_string());
        let html_url = json
            .get("html_url")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or(default_url);
        let notes = json
            .get("body")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());

        let update_available = match (
            semver::Version::parse(&current),
            tag.as_deref().and_then(|t| semver::Version::parse(t).ok()),
        ) {
            (Ok(cur), Some(lat)) => lat > cur,
            _ => false,
        };

        Ok(UpdateCheckResult {
            current_version: current,
            latest_version: tag,
            update_available,
            release_url: html_url,
            notes,
        })
    }
}

pub mod window {
    use super::*;

    #[tauri::command(rename_all = "snake_case")]
    pub async fn create_window(
        app: tauri::AppHandle,
        url: Option<String>,
        label: Option<String>,
    ) -> Result<(), String> {
        let window_label = label
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("window-{}", uuid::Uuid::new_v4()));

        let webview_url = match url.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
            Some(u) if u.starts_with("http://") || u.starts_with("https://") => {
                let parsed: tauri::Url = u.parse().map_err(|e: url::ParseError| e.to_string())?;
                tauri::WebviewUrl::External(parsed)
            }
            Some(path) => tauri::WebviewUrl::App(path.into()),
            None => tauri::WebviewUrl::App("index.html".into()),
        };

        tauri::WebviewWindowBuilder::new(&app, window_label, webview_url)
            .title("Supergravity")
            .inner_size(1200.0, 800.0)
            .min_inner_size(800.0, 600.0)
            .decorations(true)
            .build()
            .map_err(|e| e.to_string())?;

        Ok(())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn close_window(
        app: tauri::AppHandle,
        label: String,
    ) -> Result<(), String> {
        let win = app
            .get_webview_window(&label)
            .ok_or_else(|| format!("Window '{}' not found", label))?;
        win.close().map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn minimize_window(
        window: tauri::WebviewWindow,
    ) -> Result<(), String> {
        window.minimize().map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn maximize_window(
        window: tauri::WebviewWindow,
    ) -> Result<(), String> {
        if window.is_maximized().map_err(|e| e.to_string())? {
            window.unmaximize().map_err(|e| e.to_string())
        } else {
            window.maximize().map_err(|e| e.to_string())
        }
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn list_windows(
        app: tauri::AppHandle,
    ) -> Result<Vec<String>, String> {
        let mut labels: Vec<String> = app.webview_windows().into_keys().collect();
        labels.sort();
        Ok(labels)
    }
}

pub mod browser {
    use super::*;
    use crate::browser::{BrowserConsoleEntry, BrowserSession, LogicalBounds};

    #[tauri::command(rename_all = "snake_case")]
    pub async fn browser_open(
        state: State<'_, AppState>,
        url: String,
        conversation_id: Option<String>,
        session_id: Option<String>,
        bounds: Option<LogicalBounds>,
        visible: Option<bool>,
    ) -> Result<BrowserSession, String> {
        state
            .browser_manager
            .open_session(
                &url,
                conversation_id.as_deref(),
                session_id.as_deref(),
                bounds,
                visible.unwrap_or(true),
            )
            .await
            .map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn browser_navigate(
        state: State<'_, AppState>,
        session_id: String,
        url: String,
    ) -> Result<BrowserSession, String> {
        state
            .browser_manager
            .navigate(&session_id, &url)
            .await
            .map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn browser_back(
        state: State<'_, AppState>,
        session_id: String,
    ) -> Result<BrowserSession, String> {
        state
            .browser_manager
            .go_back(&session_id)
            .await
            .map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn browser_forward(
        state: State<'_, AppState>,
        session_id: String,
    ) -> Result<BrowserSession, String> {
        state
            .browser_manager
            .go_forward(&session_id)
            .await
            .map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn browser_reload(
        state: State<'_, AppState>,
        session_id: String,
    ) -> Result<BrowserSession, String> {
        state
            .browser_manager
            .reload(&session_id)
            .await
            .map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn browser_set_bounds(
        state: State<'_, AppState>,
        session_id: String,
        bounds: LogicalBounds,
    ) -> Result<(), String> {
        state
            .browser_manager
            .set_bounds(&session_id, bounds)
            .await
            .map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn browser_set_visible(
        state: State<'_, AppState>,
        session_id: String,
        visible: bool,
    ) -> Result<(), String> {
        state
            .browser_manager
            .set_visible(&session_id, visible)
            .await
            .map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn browser_close(
        state: State<'_, AppState>,
        session_id: String,
    ) -> Result<(), String> {
        state
            .browser_manager
            .close_session(&session_id)
            .await
            .map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn browser_list(
        state: State<'_, AppState>,
        conversation_id: Option<String>,
    ) -> Result<Vec<BrowserSession>, String> {
        Ok(state
            .browser_manager
            .list_sessions(conversation_id.as_deref())
            .await)
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn browser_get_console_logs(
        state: State<'_, AppState>,
        session_id: String,
        level: Option<String>,
        clear: Option<bool>,
        limit: Option<usize>,
    ) -> Result<Vec<BrowserConsoleEntry>, String> {
        state
            .browser_manager
            .get_console_logs(
                &session_id,
                level.as_deref(),
                clear.unwrap_or(false),
                limit.unwrap_or(100),
            )
            .await
            .map_err(|e| e.to_string())
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn browser_take_screenshot(
        state: State<'_, AppState>,
        session_id: String,
        file_path: Option<String>,
    ) -> Result<String, String> {
        let (path, _) = state
            .browser_manager
            .take_screenshot(&session_id, file_path.as_deref())
            .await
            .map_err(|e| e.to_string())?;
        Ok(path)
    }

    #[tauri::command(rename_all = "snake_case")]
    pub async fn browser_pop_out(
        app: tauri::AppHandle,
        url: String,
    ) -> Result<(), String> {
        let normalized = crate::browser::normalize_and_validate_url(&url).map_err(|e| e.to_string())?;
        let parsed: tauri::Url = normalized.parse().map_err(|e: url::ParseError| e.to_string())?;
        let label = format!("browser-popout-{}", uuid::Uuid::new_v4());
        tauri::WebviewWindowBuilder::new(&app, label, tauri::WebviewUrl::External(parsed))
            .title("Supergravity Browser")
            .inner_size(1100.0, 760.0)
            .min_inner_size(480.0, 360.0)
            .decorations(true)
            .build()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}
