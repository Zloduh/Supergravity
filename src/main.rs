//! Supergravity - Agentic AI IDE and Coding Assistant
//!
//! A local-first agentic AI IDE with multi-conversation support,
//! artifact viewer, terminal integration, and MCP client.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use tauri::{Emitter, Manager};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

use supergravity::{
    AppState,
    agent::AgentEngine,
    browser::{BrowserManager, mcp::BrowserMcpServer},
    commands,
    config::ConfigManager,
    fs::FileWatcher,
    llm::LLMProviderManager,
    mcp::{MCPClientManager, server::McpHostServer},
    skills::SkillManager,
    terminal::TerminalManager,
};

fn start_config_file_watcher(
    config: std::sync::Arc<ConfigManager>,
    watcher: std::sync::Arc<FileWatcher>,
    app_handle: tauri::AppHandle,
) -> anyhow::Result<()> {
    let config_path = config.config_path().to_path_buf();
    let parent = config_path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .ok_or_else(|| anyhow::anyhow!("Config file has no parent directory"))?;
    watcher.watch_path(&parent.to_string_lossy())?;
    let mut changes = watcher.subscribe();

    tauri::async_runtime::spawn(async move {
        loop {
            let event = match changes.recv().await {
                Ok(event) => event,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                    tracing::warn!(skipped, "Config watcher receiver lagged");
                    continue;
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
            };
            if std::path::Path::new(&event.path) != config_path {
                continue;
            }

            tokio::time::sleep(std::time::Duration::from_millis(120)).await;
            match config.reload_external_if_changed().await {
                Ok(true) => {
                    if let Err(error) = app_handle.emit("config-updated", ()) {
                        tracing::warn!(%error, "Failed to notify the UI about external config changes");
                    }
                }
                Ok(false) => {}
                Err(error) => {
                    tracing::error!(%error, "Failed to reload external config.toml edit");
                    if let Err(emit_error) =
                        app_handle.emit("config-reload-error", error.to_string())
                    {
                        tracing::warn!(%emit_error, "Failed to report external config reload error");
                    }
                }
            }
        }
    });
    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(target_os = "linux")]
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        // Avoid WebKit2GTK 4.1 DMA-BUF renderer crashes on Wayland/NVIDIA
        unsafe {
            std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
        }
    }

    // Initialize tracing
    tracing_subscriber::registry()
        .with(tracing_subscriber::EnvFilter::new(
            std::env::var("RUST_LOG").unwrap_or_else(|_| "info,tauri=warn".into()),
        ))
        .with(tracing_subscriber::fmt::layer())
        .init();

    // Parse CLI subcommands (`--help`, `--version`, `--mcp-bridge`, `projects`, `skills`, `run <prompt>`)
    let args: Vec<String> = std::env::args().collect();
    if let Some(subcmd) = args.get(1).map(|s| s.as_str()) {
        match subcmd {
            "--help" | "-h" | "help" => {
                println!(
                    "Supergravity (v{}) - Local-First Agentic AI IDE & CLI",
                    env!("CARGO_PKG_VERSION")
                );
                println!("Usage:");
                println!("  supergravity                        Launch Tauri Desktop App");
                println!("  supergravity --enable-mcp-server    Launch Desktop App with local MCP server enabled");
                println!("  supergravity --mcp-bridge           Run stdio-to-HTTP MCP proxy to running Supergravity");
                println!("  supergravity run <prompt>           Run an agent task from the terminal CLI");
                println!("  supergravity projects               List configured multi-folder Projects");
                println!("  supergravity skills                 List discovered SKILL.md skills");
                println!("  supergravity --screenshot <out.png> Capture desktop window screenshot (Linux only)");
                return Ok(());
            }
            "--version" | "-V" => {
                println!("supergravity {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--mcp-bridge" => {
                let discovery_override = args
                    .iter()
                    .position(|a| a == "--mcp-server-file")
                    .and_then(|i| args.get(i + 1))
                    .map(std::path::PathBuf::from);
                if let Err(err) =
                    supergravity::mcp::bridge_cli::run_stdio_bridge(discovery_override).await
                {
                    eprintln!("Supergravity MCP bridge error: {err}");
                    std::process::exit(1);
                }
                return Ok(());
            }
            _ => {}
        }
    }

    let enable_mcp_server_flag = args.iter().any(|a| a == "--enable-mcp-server");

    let screenshot_path: Option<std::path::PathBuf> =
        if let Some(idx) = args.iter().position(|a| a == "--screenshot") {
            match args
                .get(idx + 1)
                .filter(|p| !p.trim().is_empty() && !p.starts_with('-'))
            {
                Some(path) => Some(std::path::PathBuf::from(path)),
                None => {
                    eprintln!(
                        "Error: --screenshot requires an output PNG path (e.g. `supergravity --screenshot /tmp/shot.png`)."
                    );
                    std::process::exit(2);
                }
            }
        } else {
            None
        };

    #[cfg(not(target_os = "linux"))]
    if screenshot_path.is_some() {
        eprintln!(
            "Error: --screenshot is only supported on Linux (current platform: {}). No screenshot file was written.",
            std::env::consts::OS
        );
        std::process::exit(1);
    }

    // Load configuration
    let config = ConfigManager::new().await?;

    // Initialize LLM provider manager (constructors already return Arc<Self>)
    let llm_providers = LLMProviderManager::new(config.clone()).await?;

    // Initialize MCP client manager
    let mcp_client = MCPClientManager::new(config.clone()).await?;

    // Initialize skill manager
    let skill_manager = SkillManager::new(config.clone()).await?;

    // Initialize terminal manager
    let terminal_manager = TerminalManager::new(config.clone()).await?;

    // Initialize embedded browser manager and register built-in in-process MCP server
    let browser_manager = BrowserManager::new_wry();
    mcp_client
        .register_in_process_server(BrowserMcpServer::new(browser_manager.clone()))
        .await;

    // Initialize agent engine
    let agent_engine = AgentEngine::new_with_browser(
        config.clone(),
        llm_providers.clone(),
        mcp_client.clone(),
        skill_manager.clone(),
        terminal_manager.clone(),
        browser_manager.clone(),
    ).await?;

    if let Some(subcmd) = args.get(1).map(|s| s.as_str()) {
        match subcmd {
            "projects" => {
                let ws = config.get_workspace_config().await;
                if ws.projects.is_empty() {
                    println!("No projects configured.");
                } else {
                    for p in ws.projects {
                        println!(
                            "- {} (id: {}, folders: {}, preset: {:?})",
                            p.name,
                            p.id,
                            p.folders.len(),
                            p.settings.permission_preset
                        );
                    }
                }
                return Ok(());
            }
            "skills" => {
                let list = skill_manager.list_skills(None, None).await;
                for sk in list {
                    println!("- {} ({}): {}", sk.name, sk.path.to_string_lossy(), sk.description);
                }
                return Ok(());
            }
            "run" => {
                let prompt = args.iter().skip(2).cloned().collect::<Vec<_>>().join(" ");
                if prompt.trim().is_empty() {
                    eprintln!("Error: provide a prompt to `supergravity run <prompt>`");
                    std::process::exit(1);
                }
                let task = agent_engine
                    .start_agent_task(supergravity::agent::StartAgentTaskRequest {
                        retry: false,
                        conversation_id: None,
                        prompt,
                        images: vec![],
                        system_prompt: None,
                        provider_id: None,
                        model: None,
                        workspace_path: Some(
                            std::env::current_dir()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .to_string(),
                        ),
                        project_id: config.get_workspace_config().await.active_project_id,
                        worktree_mode: None,
                        referenced_conversations: Vec::new(),
                    })
                    .await?;
                loop {
                    if let Some(st) = agent_engine.get_agent_status(&task.id).await {
                        match st.status {
                            supergravity::agent::AgentTaskStatus::Completed => {
                                if let Some(conv) =
                                    agent_engine.get_conversation(&st.conversation_id).await
                                {
                                    if let Some(last) =
                                        conv.messages.iter().rev().find(|m| m.role == "assistant")
                                    {
                                        println!("{}", last.content);
                                    }
                                }
                                break;
                            }
                            supergravity::agent::AgentTaskStatus::Failed => {
                                eprintln!(
                                    "Agent task failed: {}",
                                    st.error.unwrap_or_else(|| "unknown error".to_string())
                                );
                                std::process::exit(1);
                            }
                            supergravity::agent::AgentTaskStatus::Cancelled => {
                                eprintln!("Agent task cancelled.");
                                break;
                            }
                            _ => {}
                        }
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                }
                return Ok(());
            }
            _ => {}
        }
    }

    // Initialize file watcher
    let fs_watcher = FileWatcher::new()?;

    // Initialize local MCP Host Server (opt-in via Settings -> MCP or --enable-mcp-server)
    let mcp_host_server = McpHostServer::new(
        config.clone(),
        agent_engine.clone(),
        terminal_manager.clone(),
        browser_manager.clone(),
    );

    agent_engine.start_scheduler();

    let app_state = AppState {
        config: config.clone(),
        llm_providers,
        mcp_client,
        mcp_host_server,
        agent_engine,
        skill_manager,
        terminal_manager,
        browser_manager,
        fs_watcher,
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .manage(app_state)
        .invoke_handler(tauri::generate_handler![
            // File operations
            commands::fs_commands::read_file,
            commands::fs_commands::write_file,
            commands::fs_commands::edit_file,
            commands::fs_commands::list_dir,
            commands::fs_commands::create_dir,
            commands::fs_commands::delete_path,
            commands::fs_commands::copy_path,
            commands::fs_commands::move_path,
            commands::fs_commands::search_files,
            commands::fs_commands::read_file_range,
            commands::fs_commands::watch_path,
            commands::fs_commands::unwatch_path,
            // Terminal operations
            commands::terminal::spawn_terminal,
            commands::terminal::write_terminal,
            commands::terminal::set_terminal_coop_mode,
            commands::terminal::set_terminal_mcp_shared,
            commands::terminal::resize_terminal,
            commands::terminal::kill_terminal,
            commands::terminal::log_frontend,
            commands::terminal::list_terminals,
            commands::terminal::focus_terminal_for_conversation,
            commands::terminal::clear_ui_focused_terminal,
            commands::terminal::respond_terminal_state,
            commands::terminal::report_terminal_screen_change,
            // LLM operations
            commands::llm::list_providers,
            commands::llm::add_provider,
            commands::llm::remove_provider,
            commands::llm::set_active_provider,
            commands::llm::chat_completion,
            commands::llm::stream_chat_completion,
            commands::llm::list_models,
            commands::llm::refresh_provider_models,
            // MCP operations
            commands::mcp::list_servers,
            commands::mcp::reload_servers,
            commands::mcp::add_server,
            commands::mcp::remove_server,
            commands::mcp::connect_server,
            commands::mcp::disconnect_server,
            commands::mcp::list_tools,
            commands::mcp::call_tool,
            commands::mcp::get_mcp_host_status,
            commands::mcp::set_mcp_host_enabled,
            // Agent operations
            commands::agent::start_agent_task,
            commands::agent::steer_agent_task,
            commands::agent::cancel_agent_task,
            commands::agent::run_scheduled_task,
            commands::agent::cancel_conversation_tasks,
            commands::agent::get_agent_status,
            commands::agent::list_conversations,
            commands::agent::create_conversation,
            commands::agent::rename_conversation,
            commands::agent::set_conversation_reasoning_effort,
            commands::agent::delete_conversation,
            commands::agent::get_conversation,
            commands::agent::send_message,
            commands::agent::answer_question,
            commands::agent::approve_command,
            commands::agent::list_artifacts,
            commands::agent::move_artifact_to_trash,
            commands::agent::restore_artifact,
            commands::agent::move_artifact_to_workspace,
            commands::agent::empty_trash,
            commands::agent::save_upload,
            // Skills operations
            commands::skills::list_skills,
            commands::skills::load_skill,
            commands::skills::unload_skill,
            commands::skills::reload_skills,
            commands::skills::get_skill_schema,
            // Config operations
            commands::config::get_config,
            commands::config::set_config,
            commands::config::reset_config,
            commands::config::check_for_updates,
            // Window operations
            commands::window::create_window,
            commands::window::close_window,
            commands::window::minimize_window,
            commands::window::maximize_window,
            commands::window::list_windows,
            // Embedded browser operations
            commands::browser::browser_open,
            commands::browser::browser_navigate,
            commands::browser::browser_back,
            commands::browser::browser_forward,
            commands::browser::browser_reload,
            commands::browser::browser_set_bounds,
            commands::browser::browser_set_visible,
            commands::browser::browser_close,
            commands::browser::browser_list,
            commands::browser::browser_get_console_logs,
            commands::browser::browser_take_screenshot,
            commands::browser::browser_pop_out,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();

            // Set app handle on terminal manager, browser manager, agent engine, and file watcher for event emission
            let state = app.state::<AppState>();
            state.terminal_manager.set_app_handle(handle.clone());
            state.browser_manager.set_app_handle(handle.clone());
            state.agent_engine.set_app_handle(handle.clone());
            state.fs_watcher.set_app_handle(handle.clone());
            if let Err(error) = start_config_file_watcher(
                state.config.clone(),
                state.fs_watcher.clone(),
                handle.clone(),
            ) {
                tracing::error!(%error, "Failed to watch config.toml for external edits");
            }

            let mcp_host = state.mcp_host_server.clone();
            let mcp_cfg = state.config.clone();
            tauri::async_runtime::spawn(async move {
                let should_start =
                    enable_mcp_server_flag || mcp_cfg.get_mcp_config().await.expose_server;
                if should_start {
                    if let Err(error) = mcp_host.start(None, None).await {
                        tracing::error!(%error, "Failed to start Supergravity local MCP server");
                    }
                }
            });

            // Set up global shortcuts (ignore errors if already registered or headless)
            #[cfg(desktop)]
            {
                use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
                let _ = handle.global_shortcut().on_shortcut(
                    "CmdOrCtrl+Shift+P",
                    |app, _shortcut, event| {
                        if event.state == ShortcutState::Pressed {
                            let _ = app.emit("global-shortcut", "command-palette");
                        }
                    },
                );
                let _ = handle.global_shortcut().on_shortcut(
                    "CmdOrCtrl+`",
                    |app, _shortcut, event| {
                        if event.state == ShortcutState::Pressed {
                            let _ = app.emit("global-shortcut", "toggle-terminal");
                        }
                    },
                );
            }

            // Handle --screenshot <file.png> mode (Linux WebKitGTK capture).
            // Non-Linux platforms fail fast during CLI parsing before launching the window.
            #[cfg(target_os = "linux")]
            if let Some(shot_path) = screenshot_path {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.set_focusable(false);
                }
                let app_handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    // Wait ~2 seconds (~120 frames) for initial render
                    tokio::time::sleep(std::time::Duration::from_millis(2000)).await;
                    if let Some(parent) = shot_path.parent() {
                        if !parent.as_os_str().is_empty() {
                            if let Err(err) = std::fs::create_dir_all(parent) {
                                eprintln!(
                                    "Error: failed to create screenshot directory {}: {}",
                                    parent.display(),
                                    err
                                );
                                app_handle.exit(1);
                                return;
                            }
                        }
                    }
                    let Some(window) = app_handle.get_webview_window("main") else {
                        eprintln!("Error: --screenshot failed on linux: main window is unavailable.");
                        app_handle.exit(1);
                        return;
                    };
                    let shot_path_clone = shot_path.clone();
                    let exit_handle = app_handle.clone();
                    if let Err(err) = window.with_webview(move |wv| {
                        use webkit2gtk::WebViewExt;
                        let view = wv.inner();
                        let path_for_cb = shot_path_clone.clone();
                        let handle_for_cb = exit_handle.clone();
                        view.snapshot(
                            webkit2gtk::SnapshotRegion::Visible,
                            webkit2gtk::SnapshotOptions::NONE,
                            None::<&webkit2gtk::gio::Cancellable>,
                            move |res| match res {
                                Ok(surface) => match std::fs::File::create(&path_for_cb)
                                    .map_err(|e| e.to_string())
                                    .and_then(|mut file| {
                                        surface.write_to_png(&mut file).map_err(|e| e.to_string())
                                    }) {
                                    Ok(()) => handle_for_cb.exit(0),
                                    Err(err) => {
                                        eprintln!(
                                            "Error: failed to write screenshot {}: {}",
                                            path_for_cb.display(),
                                            err
                                        );
                                        handle_for_cb.exit(1);
                                    }
                                },
                                Err(err) => {
                                    eprintln!("Error: WebView snapshot failed on linux: {}", err);
                                    handle_for_cb.exit(1);
                                }
                            },
                        );
                    }) {
                        eprintln!("Error: failed to access webview on linux: {}", err);
                        app_handle.exit(1);
                    }
                });
            }
            #[cfg(not(target_os = "linux"))]
            let _ = screenshot_path;

            // Forward OS-level drag & drop events to the webview as tauri://drag-*
            // events. On Linux (WebKitGTK) the native HTML5 dragover/drop events
            // never reach the page, so the frontend listens for these instead.
            #[cfg(desktop)]
            if let Some(window) = app.get_webview_window("main") {
                let win = window.clone();
                window.on_window_event(move |event| {
                    if let tauri::WindowEvent::DragDrop(drag_event) = event {
                        use tauri::DragDropEvent;
                        match drag_event {
                            DragDropEvent::Enter { paths, .. } => {
                                let _ = win.emit_to("main", "tauri://drag-enter", paths);
                            }
                            DragDropEvent::Over { .. } => {
                                let _ = win.emit_to("main", "tauri://drag-over", ());
                            }
                            DragDropEvent::Drop { paths, .. } => {
                                let _ = win.emit_to("main", "tauri://drag-drop", paths);
                            }
                            DragDropEvent::Leave => {
                                let _ = win.emit_to("main", "tauri://drag-leave", ());
                            }
                            _ => {}
                        }
                    }
                });
            }

            // System tray disabled - tauri-plugin-tray not available in v2
            // #[cfg(desktop)]
            // {
            //     use tauri::{Manager, tray::TrayIconBuilder};
            //     TrayIconBuilder::new()
            //         .icon(app.default_window_icon().unwrap().clone())
            //         .menu(&tauri::menu::MenuBuilder::new(app)
            //             .item(&tauri::menu::MenuItemBuilder::new("Show").id("show").build(app)?)
            //             .item(&tauri::menu::MenuItemBuilder::new("Quit").id("quit").build(app)?)
            //             .build()?)
            //         .on_menu_event(|app, event| match event.id.as_ref() {
            //             "show" => {
            //                 if let Some(window) = app.get_webview_window("main") {
            //                     let _ = window.show();
            //                     let _ = window.set_focus();
            //                 }
            //             }
            //             "quit" => {
            //                 app.exit(0);
            //             }
            //             _ => {}
            //         })
            //         .build(app)?;
            // }

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app_handle, event| {
            // Terminals are setsid'd, so they outlive the app unless killed here.
            if let tauri::RunEvent::Exit = event {
                let state = app_handle.state::<AppState>();
                state.mcp_host_server.cleanup_sync();
                let manager = state.terminal_manager.clone();
                let browser_mgr = state.browser_manager.clone();
                tauri::async_runtime::block_on(async move {
                    manager.kill_all_terminals().await;
                    browser_mgr.close_all_sessions().await;
                });
            }
        });

    Ok(())
}