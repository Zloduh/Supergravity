//! Opt-in local MCP (Model Context Protocol) Host Server for Supergravity.
//!
//! Binds strictly to `127.0.0.1:<port>` with zero external web-framework crates,
//! implementing MCP Streamable HTTP (`POST /mcp`, JSON-RPC 2.0) with:
//! - Per-launch 256-bit Bearer token written to `0600` `~/.supergravity/mcp-server.json`
//! - Strict `Origin` rejection and `Host` allowlisting (anti-DNS-rebinding)
//! - Phase 1 Co-op Terminal tools (reusing `tool_defs.rs` schemas directly)
//! - Phase 2 Embedded Browser tools (`browser_*` + `open_browser`)
//! - Native MCP `image/png` content blocks on `capture_terminal_image` and `browser_take_screenshot`
//! - Explicit per-tab `mcp_shared` enforcement and full Watch / Co-pilot / Drive guardrails.

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;
use base64::Engine as _;
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::agent::AgentEngine;
use crate::browser::{mcp::BrowserMcpServer, BrowserManager};
use crate::config::ConfigManager;
use crate::mcp::InProcessMcpServer;
use crate::terminal::TerminalManager;

const MAX_HTTP_HEADER_BYTES: usize = 16 * 1024;
const MAX_HTTP_BODY_BYTES: usize = 10 * 1024 * 1024;
const MAX_IMAGE_BLOCK_BYTES: usize = 6 * 1024 * 1024;
const HTTP_READ_TIMEOUT_SECS: u64 = 15;

/// Phase 1: Co-op Terminal MCP tools (15 tools across the 13 tool families).
pub const PHASE1_TERMINAL_TOOLS: &[&str] = &[
    "open_terminal",
    "get_terminal_screen",
    "write_terminal",
    "wait_for_terminal_change",
    "watch_terminal",
    "read_terminal",
    "terminal_selection",
    "highlight_terminal_region",
    "capture_terminal_image",
    "identify_terminal_app",
    "detect_terminal_mode",
    "extract_terminal_regions",
    "tui_registry_list",
    "tui_registry_add",
    "tui_registry_remove",
];

/// Terminal tools that require an existing `mcp_shared == true` terminal tab.
const SHARED_TERMINAL_TARGET_TOOLS: &[&str] = &[
    "get_terminal_screen",
    "write_terminal",
    "wait_for_terminal_change",
    "watch_terminal",
    "read_terminal",
    "terminal_selection",
    "highlight_terminal_region",
    "capture_terminal_image",
    "identify_terminal_app",
    "detect_terminal_mode",
    "extract_terminal_regions",
];

const BROWSER_PREFIX: &str = "browser_";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpDiscoveryFile {
    pub pid: u32,
    pub port: u16,
    pub url: String,
    pub token: String,
    pub version: String,
    pub started_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpHostStatus {
    pub running: bool,
    pub url: Option<String>,
    pub port: Option<u16>,
    pub discovery_file: String,
    pub expose_browser_tools: bool,
    pub shared_terminal_count: usize,
    pub token_preview: Option<String>,
}

struct RunningServer {
    addr: SocketAddr,
    token: String,
    expose_browser_tools: bool,
    cancel: CancellationToken,
    handle: tokio::task::JoinHandle<()>,
}

pub struct McpHostServer {
    config: Arc<ConfigManager>,
    agent_engine: Arc<AgentEngine>,
    terminal_manager: Arc<TerminalManager>,
    browser_manager: Arc<BrowserManager>,
    discovery_path: PathBuf,
    state: Mutex<Option<RunningServer>>,
}

impl McpHostServer {
    pub fn new(
        config: Arc<ConfigManager>,
        agent_engine: Arc<AgentEngine>,
        terminal_manager: Arc<TerminalManager>,
        browser_manager: Arc<BrowserManager>,
    ) -> Arc<Self> {
        Self::with_discovery_path(
            config,
            agent_engine,
            terminal_manager,
            browser_manager,
            default_discovery_path(),
        )
    }

    pub fn with_discovery_path(
        config: Arc<ConfigManager>,
        agent_engine: Arc<AgentEngine>,
        terminal_manager: Arc<TerminalManager>,
        browser_manager: Arc<BrowserManager>,
        discovery_path: PathBuf,
    ) -> Arc<Self> {
        Arc::new(Self {
            config,
            agent_engine,
            terminal_manager,
            browser_manager,
            discovery_path,
            state: Mutex::new(None),
        })
    }

    pub fn discovery_path(&self) -> &Path {
        &self.discovery_path
    }

    pub async fn status(&self) -> McpHostStatus {
        let shared_terminal_count = self.terminal_manager.shared_mcp_terminal_count().await;
        let mcp_cfg = self.config.get_mcp_config().await;
        let guard = self.state.lock().await;
        if let Some(running) = guard.as_ref() {
            let preview = if running.token.len() >= 8 {
                Some(format!("{}…", &running.token[..8]))
            } else {
                None
            };
            McpHostStatus {
                running: true,
                url: Some(format!("http://127.0.0.1:{}/mcp", running.addr.port())),
                port: Some(running.addr.port()),
                discovery_file: self.discovery_path.to_string_lossy().to_string(),
                expose_browser_tools: running.expose_browser_tools,
                shared_terminal_count,
                token_preview: preview,
            }
        } else {
            McpHostStatus {
                running: false,
                url: None,
                port: mcp_cfg.expose_port.filter(|p| *p > 0),
                discovery_file: self.discovery_path.to_string_lossy().to_string(),
                expose_browser_tools: mcp_cfg.expose_browser_tools,
                shared_terminal_count,
                token_preview: None,
            }
        }
    }

    /// Start (or reconfigure) the loopback MCP Streamable HTTP server.
    pub async fn start(
        self: &Arc<Self>,
        port_override: Option<u16>,
        expose_browser_tools: Option<bool>,
    ) -> Result<McpHostStatus> {
        let mcp_cfg = self.config.get_mcp_config().await;
        let expose_browser = expose_browser_tools.unwrap_or(mcp_cfg.expose_browser_tools);
        let requested_port = port_override
            .or(mcp_cfg.expose_port)
            .unwrap_or(0);

        {
            let mut guard = self.state.lock().await;
            if let Some(existing) = guard.as_mut() {
                let port_matches = requested_port == 0 || existing.addr.port() == requested_port;
                if port_matches {
                    existing.expose_browser_tools = expose_browser;
                    drop(guard);
                    return Ok(self.status().await);
                }
            }
        }

        // Stop any existing instance before binding a different port.
        self.stop().await;

        let listener = TcpListener::bind(("127.0.0.1", requested_port)).await?;
        let addr = listener.local_addr()?;
        let token = generate_bearer_token()?;
        let session_id = format!("sg-mcp-{}", Uuid::new_v4().simple());

        let discovery = McpDiscoveryFile {
            pid: std::process::id(),
            port: addr.port(),
            url: format!("http://127.0.0.1:{}/mcp", addr.port()),
            token: token.clone(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            started_at: chrono::Utc::now().to_rfc3339(),
        };
        let discovery_json = serde_json::to_string_pretty(&discovery)?;
        crate::fs::write_atomic_sync(&self.discovery_path, discovery_json.as_bytes(), true)?;

        let cancel = CancellationToken::new();
        let server_arc = Arc::clone(self);
        let loop_cancel = cancel.clone();
        let loop_token = token.clone();
        let loop_session_id = session_id.clone();

        let handle = tokio::spawn(async move {
            tracing::info!(
                port = addr.port(),
                discovery = %server_arc.discovery_path.display(),
                "Supergravity local MCP server listening on 127.0.0.1"
            );
            loop {
                tokio::select! {
                    biased;
                    _ = loop_cancel.cancelled() => {
                        break;
                    }
                    accept_res = listener.accept() => {
                        match accept_res {
                            Ok((stream, _peer)) => {
                                let srv = Arc::clone(&server_arc);
                                let tok = loop_token.clone();
                                let sid = loop_session_id.clone();
                                tokio::spawn(async move {
                                    if let Err(err) = srv.handle_connection(stream, addr.port(), &tok, &sid).await {
                                        tracing::debug!(%err, "MCP HTTP connection ended with error");
                                    }
                                });
                            }
                            Err(err) => {
                                tracing::warn!(%err, "MCP HTTP accept error");
                                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                            }
                        }
                    }
                }
            }
            tracing::info!("Supergravity local MCP server stopped");
        });

        {
            let mut guard = self.state.lock().await;
            *guard = Some(RunningServer {
                addr,
                token,
                expose_browser_tools: expose_browser,
                cancel,
                handle,
            });
        }

        Ok(self.status().await)
    }

    /// Stop the listener and remove the discovery file if it still belongs to this instance.
    pub async fn stop(&self) {
        let running = { self.state.lock().await.take() };
        if let Some(running) = running {
            running.cancel.cancel();
            let _ = tokio::time::timeout(std::time::Duration::from_secs(2), running.handle).await;
            cleanup_discovery_file(&self.discovery_path, &running.token);
        }
    }

    /// Best-effort synchronous cleanup called on process exit.
    pub fn cleanup_sync(&self) {
        if let Ok(mut guard) = self.state.try_lock() {
            if let Some(running) = guard.take() {
                running.cancel.cancel();
                cleanup_discovery_file(&self.discovery_path, &running.token);
            }
        }
    }

    async fn expose_browser_tools(&self) -> bool {
        let guard = self.state.lock().await;
        if let Some(running) = guard.as_ref() {
            running.expose_browser_tools
        } else {
            self.config.get_mcp_config().await.expose_browser_tools
        }
    }

    async fn handle_connection(
        &self,
        mut stream: TcpStream,
        bound_port: u16,
        expected_token: &str,
        session_id: &str,
    ) -> Result<()> {
        let req = match tokio::time::timeout(
            std::time::Duration::from_secs(HTTP_READ_TIMEOUT_SECS),
            read_http_request(&mut stream),
        )
        .await
        {
            Ok(Ok(Some(req))) => req,
            Ok(Ok(None)) => return Ok(()),
            Ok(Err(HttpParseError::PayloadTooLarge)) => {
                write_http_response(
                    &mut stream,
                    413,
                    "Payload Too Large",
                    &[],
                    br#"{"error":"Request exceeds 10 MiB limit"}"#,
                )
                .await?;
                return Ok(());
            }
            Ok(Err(HttpParseError::BadRequest(msg))) => {
                let body = json!({ "error": msg }).to_string();
                write_http_response(&mut stream, 400, "Bad Request", &[], body.as_bytes()).await?;
                return Ok(());
            }
            Err(_) => {
                write_http_response(
                    &mut stream,
                    408,
                    "Request Timeout",
                    &[],
                    br#"{"error":"Request timed out"}"#,
                )
                .await?;
                return Ok(());
            }
        };

        // Security Guard 1: Reject any browser Origin header (blocks CORS / cross-site requests).
        if req.headers.contains_key("origin") {
            write_http_response(
                &mut stream,
                403,
                "Forbidden",
                &[],
                br#"{"error":"Origin header is not permitted on local MCP server"}"#,
            )
            .await?;
            return Ok(());
        }

        // Security Guard 2: Validate Host header against loopback names (anti-DNS-rebinding).
        if let Some(host) = req.headers.get("host") {
            if !is_valid_loopback_host(host, bound_port) {
                write_http_response(
                    &mut stream,
                    403,
                    "Forbidden",
                    &[],
                    br#"{"error":"Invalid Host header"}"#,
                )
                .await?;
                return Ok(());
            }
        }

        // Security Guard 3: Constant-time Bearer token check.
        let provided_token = req
            .headers
            .get("authorization")
            .and_then(|v| v.strip_prefix("Bearer ").or_else(|| v.strip_prefix("bearer ")))
            .map(str::trim)
            .unwrap_or("");
        if provided_token.is_empty()
            || !constant_time_eq(provided_token.as_bytes(), expected_token.as_bytes())
        {
            write_http_response(
                &mut stream,
                401,
                "Unauthorized",
                &[("WWW-Authenticate", "Bearer")],
                br#"{"error":"Missing or invalid Bearer token"}"#,
            )
            .await?;
            return Ok(());
        }

        let path = req.path.split('?').next().unwrap_or(&req.path);
        if path != "/mcp" {
            write_http_response(
                &mut stream,
                404,
                "Not Found",
                &[],
                br#"{"error":"Endpoint not found; use POST /mcp"}"#,
            )
            .await?;
            return Ok(());
        }

        match req.method.as_str() {
            "GET" => {
                // MCP Streamable HTTP: 405 indicates no server-initiated SSE push stream.
                write_http_response(
                    &mut stream,
                    405,
                    "Method Not Allowed",
                    &[("Allow", "POST, DELETE")],
                    br#"{"error":"SSE stream not offered; use POST /mcp"}"#,
                )
                .await?;
                return Ok(());
            }
            "DELETE" => {
                write_http_response(&mut stream, 204, "No Content", &[], b"").await?;
                return Ok(());
            }
            "POST" => {}
            _ => {
                write_http_response(
                    &mut stream,
                    405,
                    "Method Not Allowed",
                    &[("Allow", "POST, DELETE")],
                    br#"{"error":"Method not allowed"}"#,
                )
                .await?;
                return Ok(());
            }
        }

        let payload: Value = match serde_json::from_slice(&req.body) {
            Ok(v) => v,
            Err(err) => {
                let rpc_err = jsonrpc_error(Value::Null, -32700, format!("Parse error: {err}"));
                let bytes = serde_json::to_vec(&rpc_err)?;
                write_http_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &[("Content-Type", "application/json")],
                    &bytes,
                )
                .await?;
                return Ok(());
            }
        };

        let extra_headers = [
            ("Content-Type", "application/json"),
            ("Mcp-Session-Id", session_id),
        ];

        if let Some(batch) = payload.as_array() {
            if batch.is_empty() {
                let rpc_err = jsonrpc_error(Value::Null, -32600, "Invalid empty batch".to_string());
                let bytes = serde_json::to_vec(&rpc_err)?;
                write_http_response(&mut stream, 400, "Bad Request", &extra_headers, &bytes)
                    .await?;
                return Ok(());
            }
            let mut responses = Vec::new();
            for item in batch {
                if let Some(resp) = self.dispatch_jsonrpc(item).await {
                    responses.push(resp);
                }
            }
            if responses.is_empty() {
                write_http_response(
                    &mut stream,
                    202,
                    "Accepted",
                    &[("Mcp-Session-Id", session_id)],
                    b"",
                )
                .await?;
            } else {
                let bytes = serde_json::to_vec(&Value::Array(responses))?;
                write_http_response(&mut stream, 200, "OK", &extra_headers, &bytes).await?;
            }
        } else {
            match self.dispatch_jsonrpc(&payload).await {
                None => {
                    write_http_response(
                        &mut stream,
                        202,
                        "Accepted",
                        &[("Mcp-Session-Id", session_id)],
                        b"",
                    )
                    .await?;
                }
                Some(resp) => {
                    let bytes = serde_json::to_vec(&resp)?;
                    write_http_response(&mut stream, 200, "OK", &extra_headers, &bytes).await?;
                }
            }
        }

        Ok(())
    }

    async fn dispatch_jsonrpc(&self, msg: &Value) -> Option<Value> {
        let Some(obj) = msg.as_object() else {
            return Some(jsonrpc_error(
                Value::Null,
                -32600,
                "Invalid JSON-RPC request object".to_string(),
            ));
        };
        let id = obj.get("id").cloned();
        let method = match obj.get("method").and_then(|v| v.as_str()) {
            Some(m) => m,
            None => {
                return id.map(|req_id| {
                    jsonrpc_error(req_id, -32600, "Missing JSON-RPC method".to_string())
                });
            }
        };
        let params = obj.get("params").cloned().unwrap_or_else(|| json!({}));

        // Notifications have no `id` and expect no JSON-RPC response body.
        if id.is_none() || method.starts_with("notifications/") {
            return None;
        }
        let req_id = id.unwrap();

        match method {
            "initialize" => {
                let requested_ver = params
                    .get("protocolVersion")
                    .and_then(|v| v.as_str())
                    .unwrap_or("2025-03-26");
                let protocol_version = match requested_ver {
                    "2024-11-05" | "2025-03-26" => requested_ver,
                    _ => "2025-03-26",
                };
                Some(jsonrpc_result(
                    req_id,
                    json!({
                        "protocolVersion": protocol_version,
                        "capabilities": {
                            "tools": { "listChanged": false }
                        },
                        "serverInfo": {
                            "name": "supergravity",
                            "version": env!("CARGO_PKG_VERSION")
                        },
                        "instructions": "Supergravity Co-op Terminal & Embedded Browser MCP Server. Call open_terminal to spawn a shared terminal tab, or attach to an existing tab marked 'MCP' in Supergravity. Watch, Co-pilot, and Drive co-op modes remain enforced."
                    }),
                ))
            }
            "ping" => Some(jsonrpc_result(req_id, json!({}))),
            "tools/list" => {
                let tools = self.build_mcp_tool_list().await;
                Some(jsonrpc_result(req_id, json!({ "tools": tools })))
            }
            "tools/call" => {
                let Some(tool_name) = params.get("name").and_then(|v| v.as_str()) else {
                    return Some(jsonrpc_error(
                        req_id,
                        -32602,
                        "tools/call requires params.name".to_string(),
                    ));
                };
                let arguments = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
                let call_result = self.execute_mcp_tool_call(tool_name, arguments).await;
                Some(jsonrpc_result(req_id, call_result))
            }
            other => Some(jsonrpc_error(
                req_id,
                -32601,
                format!("Method not found: {other}"),
            )),
        }
    }

    async fn build_mcp_tool_list(&self) -> Vec<Value> {
        let defs = self.agent_engine.mcp_exported_tool_definitions().await;
        let expose_browser = self.expose_browser_tools().await;
        let mut out = Vec::new();

        for def in defs {
            let name = def.function.name.as_str();
            let include = PHASE1_TERMINAL_TOOLS.contains(&name)
                || (expose_browser && name == "open_browser");
            if include {
                out.push(json!({
                    "name": def.function.name,
                    "description": def.function.description,
                    "inputSchema": def.function.parameters,
                }));
            }
        }

        if expose_browser {
            let browser_server = BrowserMcpServer::new(self.browser_manager.clone());
            for tool in browser_server.tools() {
                out.push(json!({
                    "name": format!("{BROWSER_PREFIX}{}", tool.name),
                    "description": tool.description,
                    "inputSchema": tool.input_schema,
                }));
            }
        }

        out
    }

    async fn execute_mcp_tool_call(&self, tool_name: &str, arguments: Value) -> Value {
        let expose_browser = self.expose_browser_tools().await;

        // Phase 2: Browser sub-tools (`browser_*`)
        if let Some(subtool) = tool_name.strip_prefix(BROWSER_PREFIX) {
            if !expose_browser {
                return mcp_tool_error(
                    "Embedded Browser MCP tools are disabled in Settings → MCP.",
                );
            }
            return self.execute_browser_subtool(subtool, arguments).await;
        }

        if tool_name == "open_browser" {
            if !expose_browser {
                return mcp_tool_error(
                    "Embedded Browser MCP tools are disabled in Settings → MCP.",
                );
            }
            let (conv_id, ws_path) = self.agent_engine.ensure_mcp_conversation_context().await;
            let raw = self
                .agent_engine
                .execute_external_mcp_tool(&conv_id, ws_path.as_deref(), "open_browser", arguments)
                .await;
            return text_tool_result(raw);
        }

        if !PHASE1_TERMINAL_TOOLS.contains(&tool_name) {
            return mcp_tool_error(format!("Tool '{tool_name}' is not exposed by Supergravity MCP server."));
        }

        // Phase 1: open_terminal
        if tool_name == "open_terminal" {
            return self.execute_open_terminal(arguments).await;
        }

        // Phase 1: Registry-level tools (not tied to a single terminal)
        if matches!(
            tool_name,
            "tui_registry_list" | "tui_registry_add" | "tui_registry_remove"
        ) {
            let (conv_id, ws_path) = self.agent_engine.ensure_mcp_conversation_context().await;
            let raw = self
                .agent_engine
                .execute_external_mcp_tool(&conv_id, ws_path.as_deref(), tool_name, arguments)
                .await;
            return text_tool_result(raw);
        }

        // Phase 1: Terminal-scoped tools (strictly enforce explicit `mcp_shared` tab sharing)
        if SHARED_TERMINAL_TARGET_TOOLS.contains(&tool_name) {
            let requested_tid = arguments
                .get("TerminalId")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            let (owner_conv_id, resolved_tid) = match self
                .terminal_manager
                .resolve_mcp_terminal_target(requested_tid.as_deref())
                .await
            {
                Ok(pair) => pair,
                Err(err_msg) => return mcp_tool_error(err_msg),
            };

            let mut patched_args = match arguments {
                Value::Object(map) => map,
                _ => serde_json::Map::new(),
            };
            patched_args.insert("TerminalId".to_string(), Value::String(resolved_tid));

            let ws_path = self
                .agent_engine
                .get_conversation(&owner_conv_id)
                .await
                .and_then(|c| c.workspace_path);

            let raw = self
                .agent_engine
                .execute_external_mcp_tool(
                    &owner_conv_id,
                    ws_path.as_deref(),
                    tool_name,
                    Value::Object(patched_args),
                )
                .await;

            if tool_name == "capture_terminal_image" {
                return attach_terminal_image_block(raw).await;
            }
            return text_tool_result(raw);
        }

        mcp_tool_error(format!("Unsupported MCP tool: {tool_name}"))
    }

    async fn execute_open_terminal(&self, arguments: Value) -> Value {
        // If caller wants to reuse an existing TerminalId, it must already be mcp_shared.
        let requested_tid = arguments
            .get("TerminalId")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let (conv_id, ws_path) = if let Some(tid) = requested_tid.as_deref() {
            match self
                .terminal_manager
                .resolve_mcp_terminal_target(Some(tid))
                .await
            {
                Ok((owner_conv, _)) => {
                    let ws = self
                        .agent_engine
                        .get_conversation(&owner_conv)
                        .await
                        .and_then(|c| c.workspace_path);
                    (owner_conv, ws)
                }
                Err(err_msg) => return mcp_tool_error(err_msg),
            }
        } else {
            self.agent_engine.ensure_mcp_conversation_context().await
        };

        let before_ids: HashSet<String> = self
            .terminal_manager
            .list_terminals()
            .await
            .into_iter()
            .map(|t| t.id)
            .collect();

        let raw = self
            .agent_engine
            .execute_external_mcp_tool(&conv_id, ws_path.as_deref(), "open_terminal", arguments)
            .await;

        // Automatically mark any newly spawned terminal tab as shared with external MCP.
        for term in self.terminal_manager.list_terminals().await {
            if !before_ids.contains(&term.id) {
                let _ = self
                    .terminal_manager
                    .set_terminal_mcp_shared(&term.id, true)
                    .await;
            }
        }

        text_tool_result(raw)
    }

    async fn execute_browser_subtool(&self, subtool: &str, arguments: Value) -> Value {
        let (conv_id, _) = self.agent_engine.ensure_mcp_conversation_context().await;

        // Special-case take_screenshot to return native MCP image block directly from memory.
        if subtool == "take_screenshot" {
            let page_id = arguments.get("pageId").and_then(|v| v.as_str());
            let file_path = arguments.get("filePath").and_then(|v| v.as_str());
            let session = match self
                .browser_manager
                .resolve_or_latest_session(Some(&conv_id), page_id)
                .await
            {
                Ok(s) => s,
                Err(e) => return mcp_tool_error(e.to_string()),
            };
            return match self
                .browser_manager
                .take_screenshot(&session.id, file_path)
                .await
            {
                Ok((saved_path, png_bytes)) => {
                    build_image_tool_result(
                        json!({
                            "pageId": session.id,
                            "filePath": saved_path,
                            "bytes": png_bytes.len(),
                        })
                        .to_string(),
                        &png_bytes,
                    )
                }
                Err(e) => mcp_tool_error(e.to_string()),
            };
        }

        let browser_server = BrowserMcpServer::new(self.browser_manager.clone());
        match browser_server
            .call_tool(subtool, arguments, Some(&conv_id))
            .await
        {
            Ok(resp) if resp.success => {
                let text = resp
                    .result
                    .map(|v| {
                        if let Some(s) = v.as_str() {
                            s.to_string()
                        } else {
                            v.to_string()
                        }
                    })
                    .unwrap_or_else(|| "{}".to_string());
                json!({
                    "content": [{ "type": "text", "text": text }],
                    "isError": false
                })
            }
            Ok(resp) => mcp_tool_error(resp.error.unwrap_or_else(|| "Browser tool error".into())),
            Err(e) => mcp_tool_error(e.to_string()),
        }
    }
}

pub fn default_discovery_path() -> PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".supergravity").join("mcp-server.json")
}

fn cleanup_discovery_file(path: &Path, expected_token: &str) {
    if let Ok(content) = std::fs::read_to_string(path) {
        if let Ok(parsed) = serde_json::from_str::<McpDiscoveryFile>(&content) {
            if parsed.token == expected_token {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn generate_bearer_token() -> Result<String> {
    let rng = SystemRandom::new();
    let mut buf = [0u8; 32];
    rng.fill(&mut buf)
        .map_err(|_| anyhow::anyhow!("Failed to generate random MCP bearer token"))?;
    Ok(hex::encode(buf))
}

pub fn is_valid_loopback_host(host: &str, expected_port: u16) -> bool {
    let trimmed = host.trim().to_ascii_lowercase();
    if trimmed == "127.0.0.1" || trimmed == "localhost" || trimmed == "[::1]" {
        return true;
    }
    trimmed == format!("127.0.0.1:{expected_port}")
        || trimmed == format!("localhost:{expected_port}")
        || trimmed == format!("[::1]:{expected_port}")
}

fn jsonrpc_result(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    })
}

fn jsonrpc_error(id: Value, code: i64, message: String) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message
        }
    })
}

fn mcp_tool_error(msg: impl Into<String>) -> Value {
    json!({
        "content": [{ "type": "text", "text": msg.into() }],
        "isError": true
    })
}

fn text_tool_result(raw: String) -> Value {
    let is_error = raw.starts_with("Error:")
        || raw.starts_with("Failed to ")
        || raw.starts_with("Tool '");
    json!({
        "content": [{ "type": "text", "text": raw }],
        "isError": is_error
    })
}

pub fn build_image_tool_result(metadata_json: String, png_bytes: &[u8]) -> Value {
    let mut content = vec![json!({ "type": "text", "text": metadata_json })];
    if !png_bytes.is_empty() && png_bytes.len() <= MAX_IMAGE_BLOCK_BYTES {
        let encoded = base64::engine::general_purpose::STANDARD.encode(png_bytes);
        content.push(json!({
            "type": "image",
            "data": encoded,
            "mimeType": "image/png"
        }));
    }
    json!({
        "content": content,
        "isError": false
    })
}

async fn attach_terminal_image_block(raw: String) -> Value {
    if let Ok(parsed) = serde_json::from_str::<Value>(&raw) {
        if parsed.get("status").and_then(|v| v.as_str()) == Some("available") {
            if let Some(file_path) = parsed
                .get("path")
                .or_else(|| parsed.get("file_path"))
                .and_then(|v| v.as_str())
            {
                if let Ok(bytes) = tokio::fs::read(file_path).await {
                    return build_image_tool_result(raw, &bytes);
                }
            }
        }
    }
    text_tool_result(raw)
}

struct ParsedHttpRequest {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

enum HttpParseError {
    BadRequest(String),
    PayloadTooLarge,
}

async fn read_http_request<R: AsyncRead + Unpin>(
    stream: &mut R,
) -> std::result::Result<Option<ParsedHttpRequest>, HttpParseError> {
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        if let Some(pos) = find_header_end(&buf) {
            break pos;
        }
        if buf.len() > MAX_HTTP_HEADER_BYTES {
            return Err(HttpParseError::BadRequest("HTTP headers too large".into()));
        }
        let n = stream
            .read(&mut chunk)
            .await
            .map_err(|e| HttpParseError::BadRequest(e.to_string()))?;
        if n == 0 {
            if buf.is_empty() {
                return Ok(None);
            }
            return Err(HttpParseError::BadRequest("Unexpected EOF in headers".into()));
        }
        buf.extend_from_slice(&chunk[..n]);
    };

    let header_text = std::str::from_utf8(&buf[..header_end])
        .map_err(|_| HttpParseError::BadRequest("Invalid UTF-8 in HTTP headers".into()))?;
    let mut lines = header_text.split("\r\n");
    let request_line = lines
        .next()
        .ok_or_else(|| HttpParseError::BadRequest("Missing HTTP request line".into()))?;
    let mut req_parts = request_line.split_whitespace();
    let method = req_parts
        .next()
        .ok_or_else(|| HttpParseError::BadRequest("Missing HTTP method".into()))?
        .to_string();
    let path = req_parts
        .next()
        .ok_or_else(|| HttpParseError::BadRequest("Missing HTTP path".into()))?
        .to_string();

    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    let mut remainder = buf[header_end + 4..].to_vec();
    let is_chunked = headers
        .get("transfer-encoding")
        .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));

    let body = if is_chunked {
        read_chunked_body(stream, &mut remainder).await?
    } else {
        let content_len = match headers.get("content-length") {
            Some(v) => v
                .parse::<usize>()
                .map_err(|_| HttpParseError::BadRequest("Invalid Content-Length".into()))?,
            None => 0,
        };
        if content_len > MAX_HTTP_BODY_BYTES {
            return Err(HttpParseError::PayloadTooLarge);
        }
        while remainder.len() < content_len {
            let n = stream
                .read(&mut chunk)
                .await
                .map_err(|e| HttpParseError::BadRequest(e.to_string()))?;
            if n == 0 {
                return Err(HttpParseError::BadRequest("Unexpected EOF in body".into()));
            }
            remainder.extend_from_slice(&chunk[..n]);
        }
        remainder.truncate(content_len);
        remainder
    };

    Ok(Some(ParsedHttpRequest {
        method,
        path,
        headers,
        body,
    }))
}

async fn read_chunked_body<R: AsyncRead + Unpin>(
    stream: &mut R,
    buf: &mut Vec<u8>,
) -> std::result::Result<Vec<u8>, HttpParseError> {
    let mut out = Vec::new();
    let mut tmp = [0u8; 4096];
    loop {
        let crlf_pos = loop {
            if let Some(pos) = buf.windows(2).position(|w| w == b"\r\n") {
                break pos;
            }
            let n = stream
                .read(&mut tmp)
                .await
                .map_err(|e| HttpParseError::BadRequest(e.to_string()))?;
            if n == 0 {
                return Err(HttpParseError::BadRequest("Unexpected EOF in chunked size".into()));
            }
            buf.extend_from_slice(&tmp[..n]);
            if buf.len() > MAX_HTTP_BODY_BYTES {
                return Err(HttpParseError::PayloadTooLarge);
            }
        };
        let size_line = std::str::from_utf8(&buf[..crlf_pos])
            .map_err(|_| HttpParseError::BadRequest("Invalid chunk size".into()))?;
        let hex_part = size_line.split(';').next().unwrap_or("").trim();
        let chunk_len = usize::from_str_radix(hex_part, 16)
            .map_err(|_| HttpParseError::BadRequest("Malformed hex chunk size".into()))?;
        buf.drain(..crlf_pos + 2);
        if chunk_len == 0 {
            break;
        }
        if out.len().saturating_add(chunk_len) > MAX_HTTP_BODY_BYTES {
            return Err(HttpParseError::PayloadTooLarge);
        }
        while buf.len() < chunk_len + 2 {
            let n = stream
                .read(&mut tmp)
                .await
                .map_err(|e| HttpParseError::BadRequest(e.to_string()))?;
            if n == 0 {
                return Err(HttpParseError::BadRequest("Unexpected EOF in chunk data".into()));
            }
            buf.extend_from_slice(&tmp[..n]);
        }
        out.extend_from_slice(&buf[..chunk_len]);
        buf.drain(..chunk_len + 2);
    }
    Ok(out)
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

async fn write_http_response(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> Result<()> {
    let mut head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).await?;
    if !body.is_empty() {
        stream.write_all(body).await?;
    }
    stream.flush().await?;
    Ok(())
}
