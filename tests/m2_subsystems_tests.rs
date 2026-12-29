use std::time::Duration;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use supergravity::agent::{AgentEngine, AgentTaskStatus, SendMessageRequest, StartAgentTaskRequest};
use supergravity::config::{
    ConfigManager, LLMProviderConfig, LLMProviderType, MCPServerConfig, MCPTransportConfig,
};
use supergravity::llm::LLMProviderManager;
use supergravity::mcp::{MCPClientManager, MCPServerStatus, MCPToolCallRequest};
use supergravity::skills::{HookOutcome, SkillManager};
use supergravity::terminal::{
    ResizeTerminalRequest, SpawnTerminalRequest, TerminalManager, TerminalStatus,
    WriteTerminalRequest,
};

static TEST_ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[tokio::test]
async fn pty_terminal_spawn_write_resize_and_kill_lifecycle() {
    let _guard = TEST_ENV_LOCK.lock().await;
    let tmp = TempDir::new().unwrap();
    let cfg_path = tmp.path().join("config.toml");
    let config = ConfigManager::new_with_path(&cfg_path).await.unwrap();
    let tm = TerminalManager::new(config).await.unwrap();

    let term = tm
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/sh".to_string()),
            args: None,
            cwd: Some(tmp.path().to_string_lossy().to_string()),
            cols: Some(100),
            rows: Some(30),
        })
        .await
        .unwrap();

    assert!(term.pid.is_some());
    assert_eq!(term.status, TerminalStatus::Running);
    assert_eq!(term.cols, 100);
    assert_eq!(term.rows, 30);

    tm.write_terminal(WriteTerminalRequest {
        terminal_id: term.id.clone(),
        data: "echo PTY_HELLO_WORLD\n".to_string(),
    })
    .await
    .unwrap();

    // Wait for output to appear
    let mut saw_output = false;
    for _ in 0..40 {
        if let Some(out) = tm.get_output(&term.id).await {
            if out.contains("PTY_HELLO_WORLD") {
                saw_output = true;
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(saw_output, "Expected PTY output to contain PTY_HELLO_WORLD");

    tm.resize_terminal(ResizeTerminalRequest {
        terminal_id: term.id.clone(),
        cols: 132,
        rows: 42,
    })
    .await
    .unwrap();

    let updated = tm.get_terminal(&term.id).await.unwrap();
    assert_eq!(updated.cols, 132);
    assert_eq!(updated.rows, 42);

    tm.kill_terminal(&term.id).await.unwrap();
    assert!(tm.get_terminal(&term.id).await.is_none());
    assert!(tm.get_output(&term.id).await.is_none());
}

#[tokio::test]
async fn skills_manager_discovers_loads_unloads_and_preserves_softened_prompt() {
    let _guard = TEST_ENV_LOCK.lock().await;
    let tmp = TempDir::new().unwrap();
    let cfg_path = tmp.path().join("config.toml");
    let home_dir = tmp.path().join("isolated_home");
    let skill_dir = home_dir
        .join(".supergravity")
        .join("builtin")
        .join("skills")
        .join("sample-skill");
    tokio::fs::create_dir_all(&skill_dir).await.unwrap();
    tokio::fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: sample-skill\ndescription: A sample test skill\n---\n# Sample Skill\nBody here.\n",
    )
    .await
    .unwrap();

    std::env::set_var("SUPERGRAVITY_HOME_DIR", &home_dir);
    // Isolate from repo-bundled skills so this test only sees its own fixture.
    std::env::set_var("SUPERGRAVITY_OFFLINE_NO_DISCOVER", "1");
    let config = ConfigManager::new_with_path(&cfg_path).await.unwrap();
    config
        .update(|c| {
            c.skills.directories = vec![skill_dir
                .parent()
                .unwrap()
                .to_string_lossy()
                .to_string()];
            c.skills.auto_load = true;
        })
        .await
        .unwrap();

    let sm = SkillManager::new(config).await.unwrap();
    let skills = sm.list_skills(None, None).await;
    assert_eq!(skills.len(), 1);
    assert_eq!(skills[0].name, "sample-skill");
    assert!(skills[0].loaded);

    let schema = sm.get_skill_schema(&skills[0].id).await.unwrap();
    assert!(schema.is_some());

    let prompt_block = sm.build_skills_prompt_block().await;
    assert!(prompt_block.contains("Optional specialized skills are listed below."));
    assert!(prompt_block.contains("never load skills for greetings"));
    assert!(!prompt_block.contains("you MUST call"));

    sm.unload_skill(&skills[0].id).await.unwrap();
    assert!(sm.get_skill_schema(&skills[0].id).await.unwrap().is_none());

    let reloaded = sm.load_skill(&skills[0].id).await.unwrap();
    assert!(reloaded.loaded);

    std::env::remove_var("SUPERGRAVITY_HOME_DIR");
    std::env::remove_var("SUPERGRAVITY_OFFLINE_NO_DISCOVER");
}

#[tokio::test]
async fn mcp_client_handles_mock_http_jsonrpc_and_unreachable_errors_gracefully() {
    let _guard = TEST_ENV_LOCK.lock().await;
    let tmp = TempDir::new().unwrap();
    let cfg_path = tmp.path().join("config.toml");
    let home_dir = tmp.path().join("isolated_home");
    tokio::fs::create_dir_all(&home_dir).await.unwrap();
    std::env::set_var("SUPERGRAVITY_HOME_DIR", &home_dir);
    std::env::set_var("SUPERGRAVITY_OFFLINE_NO_DISCOVER", "1");

    // Start mock HTTP JSON-RPC MCP server
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                if n == 0 {
                    return;
                }
                let req_str = String::from_utf8_lossy(&buf[..n]);
                if req_str.starts_with("GET ") {
                    let resp = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                    let _ = stream.write_all(resp.as_bytes()).await;
                    return;
                }
                let body_start = req_str.find("\r\n\r\n").map(|i| i + 4).unwrap_or(0);
                let body = &req_str[body_start..];
                let rpc: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
                let id = rpc.get("id").and_then(|v| v.as_u64()).unwrap_or(1);
                let method = rpc.get("method").and_then(|v| v.as_str()).unwrap_or("");

                let resp_json = match method {
                    "initialize" => serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "protocolVersion": "2024-11-05",
                            "capabilities": {},
                            "serverInfo": { "name": "mock-mcp", "version": "1.0.0" }
                        }
                    }),
                    "tools/list" => serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "tools": [
                                {
                                    "name": "ping_tool",
                                    "description": "Returns pong",
                                    "inputSchema": { "type": "object", "properties": {} }
                                }
                            ]
                        }
                    }),
                    "tools/call" => serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "content": [{ "type": "text", "text": "pong_from_mcp" }]
                        }
                    }),
                    _ => serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {}
                    }),
                };
                let body_bytes = serde_json::to_vec(&resp_json).unwrap();
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body_bytes.len()
                );
                let _ = stream.write_all(header.as_bytes()).await;
                let _ = stream.write_all(&body_bytes).await;
            });
        }
    });

    let config = ConfigManager::new_with_path(&cfg_path).await.unwrap();
    let mcp = MCPClientManager::new(config).await.unwrap();

    // Add valid mock server
    mcp.add_server(MCPServerConfig {
        id: "mock-sse".to_string(),
        name: "Mock SSE Server".to_string(),
        transport: MCPTransportConfig::SSE {
            url: format!("http://{}/mcp", addr),
            headers: None,
        },
        enabled: true,
        auto_start: false,
    })
    .await
    .unwrap();

    let connected = mcp.connect_server("mock-sse").await.unwrap();
    assert_eq!(connected.status, MCPServerStatus::Connected);
    assert_eq!(connected.tools.len(), 1);
    assert_eq!(connected.tools[0].name, "ping_tool");

    let call_res = mcp
        .call_tool(MCPToolCallRequest {
            server_id: "mock-sse".to_string(),
            tool_name: "ping_tool".to_string(),
            arguments: serde_json::json!({}),
        })
        .await
        .unwrap();
    assert!(call_res.success);

    // Add unreachable server and verify graceful Error status
    mcp.add_server(MCPServerConfig {
        id: "bad-sse".to_string(),
        name: "Bad Server".to_string(),
        transport: MCPTransportConfig::SSE {
            url: "http://127.0.0.1:1/unreachable".to_string(),
            headers: None,
        },
        enabled: true,
        auto_start: false,
    })
    .await
    .unwrap();

    let bad = mcp.connect_server("bad-sse").await.unwrap();
    assert!(matches!(bad.status, MCPServerStatus::Error(_)));

    let empty_command = mcp
        .add_server(MCPServerConfig {
            id: String::new(),
            name: "Empty Command".to_string(),
            transport: MCPTransportConfig::Stdio {
                command: String::new(),
                args: vec![],
                env: None,
                cwd: None,
            },
            enabled: true,
            auto_start: false,
        })
        .await
        .unwrap();
    assert!(!empty_command.id.is_empty());
    let failed = mcp.connect_server(&empty_command.id).await.unwrap();
    assert!(matches!(
        failed.status,
        MCPServerStatus::Error(message) if message.contains("command is empty")
    ));
}

#[cfg(unix)]
#[tokio::test]
async fn mcp_discovery_autostarts_json_server_and_writes_startup_log() {
    let _guard = TEST_ENV_LOCK.lock().await;
    struct EnvRestore {
        home: Option<std::ffi::OsString>,
        offline: Option<std::ffi::OsString>,
    }
    impl Drop for EnvRestore {
        fn drop(&mut self) {
            if let Some(value) = self.home.take() {
                std::env::set_var("SUPERGRAVITY_HOME_DIR", value);
            } else {
                std::env::remove_var("SUPERGRAVITY_HOME_DIR");
            }
            if let Some(value) = self.offline.take() {
                std::env::set_var("SUPERGRAVITY_OFFLINE_NO_DISCOVER", value);
            } else {
                std::env::remove_var("SUPERGRAVITY_OFFLINE_NO_DISCOVER");
            }
        }
    }
    let _env_restore = EnvRestore {
        home: std::env::var_os("SUPERGRAVITY_HOME_DIR"),
        offline: std::env::var_os("SUPERGRAVITY_OFFLINE_NO_DISCOVER"),
    };

    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    let supergravity_dir = home.join(".supergravity");
    tokio::fs::create_dir_all(&supergravity_dir).await.unwrap();
    std::env::set_var("SUPERGRAVITY_HOME_DIR", &home);
    std::env::remove_var("SUPERGRAVITY_OFFLINE_NO_DISCOVER");

    let server_script = tmp.path().join("mcp-fixture");
    tokio::fs::write(
        &server_script,
        r#"#!/bin/sh
while IFS= read -r line; do
  case "$line" in
    *'"method":"initialize"'*)
      printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2024-11-05","capabilities":{},"serverInfo":{"name":"fixture","version":"1"}}}'
      ;;
    *'"method":"tools/list"'*)
      printf '%s\n' '{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"fixture_tool","description":"fixture","inputSchema":{"type":"object","properties":{}}}]}}'
      ;;
  esac
done
"#,
    )
    .await
    .unwrap();
    let mut permissions = tokio::fs::metadata(&server_script).await.unwrap().permissions();
    use std::os::unix::fs::PermissionsExt;
    permissions.set_mode(0o755);
    tokio::fs::set_permissions(&server_script, permissions)
        .await
        .unwrap();
    let mcp_config = serde_json::json!({
        "mcpServers": {
            "fixture": {
                "command": server_script,
                "args": []
            }
        }
    });
    tokio::fs::write(
        supergravity_dir.join("mcp_config.json"),
        serde_json::to_vec(&mcp_config).unwrap(),
    )
    .await
    .unwrap();

    let config = ConfigManager::new_with_path(tmp.path().join("config.toml"))
        .await
        .unwrap();
    let manager = MCPClientManager::new(config).await.unwrap();
    let server = manager
        .list_servers()
        .await
        .into_iter()
        .find(|server| server.name == "fixture")
        .unwrap();
    assert_eq!(server.status, MCPServerStatus::Connected);
    assert_eq!(server.tools.len(), 1);
    let log = tokio::fs::read_to_string(tmp.path().join("mcp.log"))
        .await
        .unwrap();
    assert!(log.contains("name=\"fixture\""));
    assert!(log.contains("exit_status=running"));
    assert!(log.contains("tool_count=1"));
    manager.disconnect_server(&server.id).await.unwrap();
}

#[tokio::test]
async fn agent_engine_synchronous_user_message_scoped_provider_and_brain_isolation() {
    let _guard = TEST_ENV_LOCK.lock().await;
    let tmp = TempDir::new().unwrap();
    let cfg_path = tmp.path().join("config.toml");
    let brain_dir = tmp.path().join("isolated_brain");
    let home_dir = tmp.path().join("isolated_home");
    tokio::fs::create_dir_all(&brain_dir).await.unwrap();
    tokio::fs::create_dir_all(&home_dir).await.unwrap();

    std::env::set_var("SUPERGRAVITY_BRAIN_DIR", &brain_dir);
    std::env::set_var("SUPERGRAVITY_HOME_DIR", &home_dir);
    std::env::set_var("SUPERGRAVITY_OFFLINE_NO_DISCOVER", "1");

    // Start mock SSE LLM server
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut buf = vec![0u8; 16384];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                if n == 0 {
                    return;
                }
                let req_str = String::from_utf8_lossy(&buf[..n]);
                if req_str.starts_with("GET /v1/models") {
                    let body = r#"{"object":"list","data":[{"id":"mock-model","object":"model"}]}"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                    return;
                }
                let sse_payload = concat!(
                    "data: {\"id\":\"1\",\"object\":\"chat.completion.chunk\",\"created\":1,\"model\":\"mock-model\",\"choices\":[{\"index\":0,\"delta\":{\"reasoning_content\":\"Thinking step...\"}}]}\n\n",
                    "data: {\"id\":\"1\",\"object\":\"chat.completion.chunk\",\"created\":1,\"model\":\"mock-model\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Hello from scoped mock provider!\"}}]}\n\n",
                    "data: [DONE]\n\n"
                );
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    sse_payload.len(),
                    sse_payload
                );
                let _ = stream.write_all(resp.as_bytes()).await;
            });
        }
    });

    let config = ConfigManager::new_with_path(&cfg_path).await.unwrap();
    let llm = LLMProviderManager::new_offline(config.clone()).await.unwrap();
    llm.add_provider(LLMProviderConfig {
        id: "scoped-mock".to_string(),
        name: "Scoped Mock".to_string(),
        provider_type: LLMProviderType::Custom,
        base_url: format!("http://{}/v1", addr),
        api_key: None,
        models: vec!["mock-model".to_string()],
        enabled: true,
        headers: None,
        model_vision: std::collections::HashMap::new(),
    })
    .await
    .unwrap();

    let mcp = MCPClientManager::new(config.clone()).await.unwrap();
    let skills = SkillManager::new(config.clone()).await.unwrap();
    let term = TerminalManager::new(config.clone()).await.unwrap();
    let agent = AgentEngine::new(config.clone(), llm, mcp, skills, term)
        .await
        .unwrap();

    let conv = agent
        .create_conversation(Some("New Conversation".to_string()), None, None)
        .await
        .unwrap();

    // Send message with scoped provider_id ("scoped-mock") while global active_provider remains None
    let updated_conv = agent
        .send_message(SendMessageRequest {
            conversation_id: conv.id.clone(),
            content: "Test prompt for synchronous insertion".to_string(),
            images: vec![],
            provider_id: Some("scoped-mock".to_string()),
            model: Some("mock-model".to_string()),
            workspace_path: None,
            project_id: None,
            worktree_mode: None,
            referenced_conversations: Vec::new(),
        })
        .await
        .unwrap();

    // User message must be present IMMEDIATELY on return from send_message
    assert!(!updated_conv.messages.is_empty());
    assert_eq!(updated_conv.messages[0].role, "user");
    assert_eq!(
        updated_conv.messages[0].content,
        "Test prompt for synchronous insertion"
    );
    // Global active_provider must still be None
    assert_eq!(
        config.get_llm_config().await.active_provider.as_deref(),
        None
    );

    // Wait for background streaming agent loop to complete
    let mut completed = false;
    for _ in 0..40 {
        if let Some(c) = agent.get_conversation(&conv.id).await {
            if c.messages.len() >= 2 && c.messages[1].content.contains("Hello from scoped mock provider!") {
                completed = true;
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(completed, "Expected assistant reply from scoped mock provider");

    // Verify brain persistence went into isolated brain_dir
    assert!(brain_dir.join(&conv.id).join("metadata.json").exists());
    assert!(brain_dir.join(&conv.id).join("transcript.jsonl").exists());

    // Also test start_agent_task directly without existing conversation
    let direct_task = agent
        .start_agent_task(StartAgentTaskRequest {
            retry: false,
            conversation_id: None,
            prompt: "Direct task".to_string(),
            images: vec![],
            system_prompt: None,
            provider_id: Some("scoped-mock".to_string()),
            model: None,
            workspace_path: None,
            project_id: None,
            worktree_mode: None,
            referenced_conversations: Vec::new(),
        })
        .await
        .unwrap();

    for _ in 0..40 {
        if let Some(st) = agent.get_agent_status(&direct_task.id).await {
            if st.status == AgentTaskStatus::Completed {
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let final_st = agent.get_agent_status(&direct_task.id).await.unwrap();
    assert_eq!(final_st.status, AgentTaskStatus::Completed);

    // Test creating a multi-folder project and moving the existing conversation into it
    let proj_folder_1 = tmp.path().join("proj-frontend");
    let proj_folder_2 = tmp.path().join("proj-backend");
    std::fs::create_dir_all(&proj_folder_1).unwrap();
    std::fs::create_dir_all(proj_folder_2.join(".git")).unwrap();
    std::fs::write(proj_folder_2.join(".git/HEAD"), "ref: refs/heads/feat/projects\n").unwrap();

    let f1 = supergravity::config::ProjectFolder::inspect(&proj_folder_1.to_string_lossy(), None);
    let f2 = supergravity::config::ProjectFolder::inspect(&proj_folder_2.to_string_lossy(), None);
    assert!(!f1.is_git);
    assert!(f2.is_git);
    assert_eq!(f2.git_branch.as_deref(), Some("feat/projects"));

    let mut full_cfg = config.get().await;
    full_cfg.workspace.projects.push(supergravity::config::ProjectConfig {
        id: "proj-alpha".to_string(),
        name: "Alpha Fullstack".to_string(),
        description: Some("Multi-folder workspace".to_string()),
        folders: vec![f1.clone(), f2.clone()],
        settings: supergravity::config::ProjectSettings {
            permission_preset: supergravity::config::ProjectPermissionPreset::Default,
            default_worktree_mode: supergravity::config::WorktreeMode::Local,
            system_prompt: Some("Always test both frontend and backend.".to_string()),
            require_command_approval: None,
            allowed_paths: vec![],
            ..Default::default()
        },
        created_at: "2026-11-21T00:00:00Z".to_string(),
        updated_at: "2026-11-21T00:00:00Z".to_string(),
    });
    full_cfg.workspace.active_project_id = Some("proj-alpha".to_string());
    config.set(full_cfg).await.unwrap();

    let moved = agent
        .move_conversation_to_project(
            &conv.id,
            Some("proj-alpha".to_string()),
            Some(f1.path.clone()),
            Some(supergravity::config::WorktreeMode::Local),
        )
        .await
        .unwrap();
    assert_eq!(moved.project_id.as_deref(), Some("proj-alpha"));
    assert_eq!(moved.workspace_path.as_deref(), Some(f1.path.as_str()));
    assert_eq!(
        moved.worktree_mode,
        Some(supergravity::config::WorktreeMode::Local)
    );

    // Test lifecycle hooks (`PreToolUse`) blocking a forbidden tool call and rule deduplication
    let agents_dir = proj_folder_1.join(".agents");
    std::fs::create_dir_all(agents_dir.join("rules")).unwrap();
    std::fs::write(
        agents_dir.join("rules/coding.md"),
        "Always use strict TypeScript.",
    )
    .unwrap();
    std::fs::write(proj_folder_1.join("AGENTS.md"), "Workspace AGENTS rule.").unwrap();
    std::fs::write(
        agents_dir.join("hooks.json"),
        r#"{
            "PreToolUse": [
                {
                    "matcher": "forbidden_tool",
                    "command": "echo 'Forbidden by test hook' >&2; exit 1"
                }
            ]
        }"#,
    )
    .unwrap();

    let skills_mgr = SkillManager::new(config.clone()).await.unwrap();
    let rules_text = skills_mgr
        .load_rules(Some(&proj_folder_1.to_string_lossy()))
        .await;
    assert!(rules_text.contains("Always use strict TypeScript."));
    assert!(rules_text.contains("Workspace AGENTS rule."));

    // Workspace hooks are untrusted by default: the workspace hook must not run.
    let mut hook_untrusted_payload = serde_json::json!({});
    let hook_untrusted = skills_mgr
        .run_lifecycle_hooks(
            "PreToolUse",
            "forbidden_tool",
            &mut hook_untrusted_payload,
            Some(&proj_folder_1.to_string_lossy()),
        )
        .await;
    assert!(hook_untrusted.is_empty());

    // With explicit workspace trust, the workspace hook blocks the tool.
    std::env::set_var("SUPERGRAVITY_TRUST_WORKSPACE_HOOKS", "1");
    let mut hook_block_payload = serde_json::json!({});
    let hook_block = skills_mgr
        .run_lifecycle_hooks(
            "PreToolUse",
            "forbidden_tool",
            &mut hook_block_payload,
            Some(&proj_folder_1.to_string_lossy()),
        )
        .await;
    assert_eq!(hook_block.len(), 1);
    assert!(matches!(
        hook_block[0],
        HookOutcome::Broken { ref reason }
        if reason.contains("Forbidden by test hook")
    ));

    let mut hook_allow_payload = serde_json::json!({});
    let hook_allow = skills_mgr
        .run_lifecycle_hooks(
            "PreToolUse",
            "read_file",
            &mut hook_allow_payload,
            Some(&proj_folder_1.to_string_lossy()),
        )
        .await;
    assert!(hook_allow.is_empty());
    std::env::remove_var("SUPERGRAVITY_TRUST_WORKSPACE_HOOKS");
}

// Stop hook: workspace trust gate applies, and exit 2 requests continuation.
#[tokio::test]
async fn stop_hook_workspace_trust_and_continuation() {
    let _guard = TEST_ENV_LOCK.lock().await;
    let tmp = TempDir::new().unwrap();
    let cfg_path = tmp.path().join("config.toml");
    let config = ConfigManager::new_with_path(&cfg_path).await.unwrap();
    let proj_folder = tmp.path().join("proj");
    std::fs::create_dir_all(proj_folder.join(".agents")).unwrap();

    // Stop hook in workspace, untrusted by default: must not run.
    std::fs::write(
        proj_folder.join(".agents").join("hooks.json"),
        r#"{
            "Stop": [
                {
                    "matcher": "*",
                    "command": "echo 'continue please' >&2; exit 2"
                }
            ]
        }"#,
    )
    .unwrap();

    let skills_mgr = SkillManager::new(config.clone()).await.unwrap();
    let mut untrusted_payload = serde_json::json!({});
    let untrusted = skills_mgr
        .run_lifecycle_hooks(
            "Stop",
            "",
            &mut untrusted_payload,
            Some(&proj_folder.to_string_lossy()),
        )
        .await;
    assert!(untrusted.is_empty());

    // Trusted: the Stop hook runs and returns CheckFailed (exit 2).
    std::env::set_var("SUPERGRAVITY_TRUST_WORKSPACE_HOOKS", "1");
    let mut trusted_payload = serde_json::json!({});
    let trusted = skills_mgr
        .run_lifecycle_hooks(
            "Stop",
            "",
            &mut trusted_payload,
            Some(&proj_folder.to_string_lossy()),
        )
        .await;
    assert_eq!(trusted.len(), 1);
    assert!(matches!(
        trusted[0],
        HookOutcome::CheckFailed { ref output }
        if output.contains("continue please")
    ));
    std::env::remove_var("SUPERGRAVITY_TRUST_WORKSPACE_HOOKS");
}
