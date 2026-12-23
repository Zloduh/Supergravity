//! Built-in in-process MCP server (`server_id = "browser"`) exposing
//! Supergravity's embedded Aux Pane browser to `MCPClientManager` and `search_mcp_tools`.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use anyhow::Result;
use serde_json::json;
use tauri::Emitter;

use crate::mcp::{InProcessMcpServer, MCPTool, MCPToolCallResponse};

use super::BrowserManager;

pub struct BrowserMcpServer {
    browser_manager: Arc<BrowserManager>,
}

impl BrowserMcpServer {
    pub fn new(browser_manager: Arc<BrowserManager>) -> Arc<Self> {
        Arc::new(Self { browser_manager })
    }

    fn tool(name: &str, description: &str, input_schema: serde_json::Value) -> MCPTool {
        MCPTool {
            name: name.to_string(),
            description: description.to_string(),
            input_schema,
            server_id: "browser".to_string(),
        }
    }

    fn ok_json(val: serde_json::Value) -> MCPToolCallResponse {
        MCPToolCallResponse {
            success: true,
            result: Some(val),
            error: None,
        }
    }

    fn err_msg(msg: impl Into<String>) -> MCPToolCallResponse {
        MCPToolCallResponse {
            success: false,
            result: None,
            error: Some(msg.into()),
        }
    }
}

pub fn is_read_only_browser_mcp_tool(tool_name: &str) -> bool {
    matches!(
        tool_name,
        "list_pages" | "wait_for" | "take_snapshot" | "take_screenshot" | "get_console_logs"
    )
}

impl InProcessMcpServer for BrowserMcpServer {
    fn server_id(&self) -> &str {
        "browser"
    }

    fn server_name(&self) -> &str {
        "Embedded Browser"
    }

    fn tools(&self) -> Vec<MCPTool> {
        vec![
            Self::tool(
                "list_pages",
                "List open embedded browser tabs (pageId, url, title, active) for the current conversation.",
                json!({
                    "type": "object",
                    "properties": {}
                }),
            ),
            Self::tool(
                "navigate_page",
                "Open or navigate an embedded browser tab in the Aux Pane (supports http://, https://, localhost).",
                json!({
                    "type": "object",
                    "properties": {
                        "url": { "type": "string", "description": "Target URL to navigate to." },
                        "pageId": { "type": "string", "description": "Optional existing pageId to reuse." },
                        "newTab": { "type": "boolean", "description": "Open in a new tab instead of reusing the active tab." },
                        "waitUntil": { "type": "string", "enum": ["load", "none"], "description": "Wait for page load completion before returning (default: load)." }
                    },
                    "required": ["url"]
                }),
            ),
            Self::tool(
                "history_navigate",
                "Navigate browser history (back, forward, or reload) on an embedded browser tab.",
                json!({
                    "type": "object",
                    "properties": {
                        "direction": { "type": "string", "enum": ["back", "forward", "reload"] },
                        "pageId": { "type": "string" }
                    },
                    "required": ["direction"]
                }),
            ),
            Self::tool(
                "wait_for",
                "Wait until a CSS selector or visible text appears on the page, or until timeoutMs elapses.",
                json!({
                    "type": "object",
                    "properties": {
                        "selector": { "type": "string", "description": "CSS selector to wait for." },
                        "text": { "type": "string", "description": "Visible text substring to wait for." },
                        "timeoutMs": { "type": "integer", "description": "Maximum wait time in milliseconds (default 5000, max 30000)." },
                        "pageId": { "type": "string" }
                    }
                }),
            ),
            Self::tool(
                "take_snapshot",
                "Return a compact accessibility + interactive DOM tree where clickable/editable elements have numeric uids for click/fill.",
                json!({
                    "type": "object",
                    "properties": {
                        "pageId": { "type": "string" },
                        "selector": { "type": "string", "description": "Optional root CSS selector to scope snapshot." },
                        "maxChars": { "type": "integer", "description": "Maximum characters in tree output (default 16000)." }
                    }
                }),
            ),
            Self::tool(
                "click",
                "Click an interactive element identified by its numeric uid from the latest take_snapshot.",
                json!({
                    "type": "object",
                    "properties": {
                        "uid": { "type": "integer", "description": "Numeric uid from take_snapshot." },
                        "pageId": { "type": "string" },
                        "waitForLoadMs": { "type": "integer", "description": "Optional settle delay in ms after clicking (default 150)." }
                    },
                    "required": ["uid"]
                }),
            ),
            Self::tool(
                "fill",
                "Fill an input, textarea, select, or contenteditable element identified by uid from take_snapshot.",
                json!({
                    "type": "object",
                    "properties": {
                        "uid": { "type": "integer", "description": "Numeric uid from take_snapshot." },
                        "value": { "type": "string", "description": "Value to enter." },
                        "submit": { "type": "boolean", "description": "Press Enter / submit enclosing form after filling." },
                        "pageId": { "type": "string" }
                    },
                    "required": ["uid", "value"]
                }),
            ),
            Self::tool(
                "press_key",
                "Dispatch a keyboard key (e.g. Enter, Escape, Tab, ArrowDown) to the active element.",
                json!({
                    "type": "object",
                    "properties": {
                        "key": { "type": "string" },
                        "modifiers": { "type": "array", "items": { "type": "string" } },
                        "pageId": { "type": "string" }
                    },
                    "required": ["key"]
                }),
            ),
            Self::tool(
                "evaluate_script",
                "Evaluate JavaScript in the embedded browser page context and return the JSON-serialized result.",
                json!({
                    "type": "object",
                    "properties": {
                        "expression": { "type": "string", "description": "JavaScript body or expression (use `return ...` or an expression)." },
                        "pageId": { "type": "string" }
                    },
                    "required": ["expression"]
                }),
            ),
            Self::tool(
                "take_screenshot",
                "Capture a PNG screenshot of the visible embedded browser viewport and save it to filePath (or a temp PNG path).",
                json!({
                    "type": "object",
                    "properties": {
                        "pageId": { "type": "string" },
                        "filePath": { "type": "string", "description": "Optional output PNG path." }
                    }
                }),
            ),
            Self::tool(
                "get_console_logs",
                "Read captured console.log/warn/error messages and uncaught page errors from the embedded browser.",
                json!({
                    "type": "object",
                    "properties": {
                        "pageId": { "type": "string" },
                        "level": { "type": "string", "enum": ["log", "info", "warn", "error", "debug"] },
                        "clear": { "type": "boolean" },
                        "limit": { "type": "integer" }
                    }
                }),
            ),
            Self::tool(
                "close_page",
                "Close an embedded browser tab by pageId.",
                json!({
                    "type": "object",
                    "properties": {
                        "pageId": { "type": "string" }
                    },
                    "required": ["pageId"]
                }),
            ),
        ]
    }

    fn call_tool<'a>(
        &'a self,
        tool_name: &'a str,
        arguments: serde_json::Value,
        conversation_id: Option<&'a str>,
    ) -> Pin<Box<dyn Future<Output = Result<MCPToolCallResponse>> + Send + 'a>> {
        Box::pin(async move {
            match tool_name {
                "list_pages" => {
                    let sessions = self.browser_manager.list_sessions(conversation_id).await;
                    Ok(Self::ok_json(json!({
                        "pages": sessions.into_iter().map(|s| json!({
                            "pageId": s.id,
                            "url": s.url,
                            "title": s.title,
                            "active": s.visible,
                            "isLoading": s.is_loading,
                        })).collect::<Vec<_>>()
                    })))
                }
                "navigate_page" => {
                    let Some(url) = arguments.get("url").and_then(|v| v.as_str()) else {
                        return Ok(Self::err_msg("Missing required parameter: url"));
                    };
                    let page_id = arguments.get("pageId").and_then(|v| v.as_str());
                    let new_tab = arguments
                        .get("newTab")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    let wait_until = arguments
                        .get("waitUntil")
                        .and_then(|v| v.as_str())
                        .unwrap_or("load");

                    // Block cloud metadata (hard floor). Private/loopback
                    // destinations go through the agent engine's
                    // local_network_policy gate (deny / ask / allow).
                    use crate::agent::web::validate_fetch_url_with_dns;
                    match validate_fetch_url_with_dns(url).await {
                        crate::agent::web::FetchUrlPolicy::Blocked(reason) => {
                            return Ok(Self::err_msg(format!("Blocked: {reason}")));
                        }
                        crate::agent::web::FetchUrlPolicy::RequiresApproval
                            if !self
                                .browser_manager
                                .local_network_allowed(conversation_id, url)
                                .await =>
                        {
                            return Ok(Self::err_msg(format!(
                                "Blocked: local/private URL '{url}' was denied by local_network_policy (deny, or 'ask' with no running task to approve it)."
                            )));
                        }
                        _ => {}
                    }

                    let session = if new_tab {
                        self.browser_manager
                            .open_session(url, conversation_id, None, None, true)
                            .await
                    } else if let Some(pid) = page_id.filter(|s| !s.trim().is_empty()) {
                        match self
                            .browser_manager
                            .resolve_or_latest_session(conversation_id, Some(pid))
                            .await
                        {
                            Ok(existing) => {
                                self.browser_manager.navigate(&existing.id, url).await
                            }
                            Err(e) => Err(e),
                        }
                    } else if let Ok(existing) = self
                        .browser_manager
                        .resolve_or_latest_session(conversation_id, None)
                        .await
                    {
                        self.browser_manager.navigate(&existing.id, url).await
                    } else {
                        self.browser_manager
                            .open_session(url, conversation_id, None, None, true)
                            .await
                    };

                    let session = match session {
                        Ok(s) => s,
                        Err(e) => return Ok(Self::err_msg(e.to_string())),
                    };

                    if let Some(app) = self.browser_manager.get_app_handle().await {
                        let _ = app.emit(
                            "agent-open-browser",
                            json!({
                                "conversation_id": conversation_id,
                                "session": session,
                            }),
                        );
                    }
                    self.browser_manager
                        .emit_agent_activity(&session.id, conversation_id, "navigate", url)
                        .await;

                    if wait_until != "none" {
                        for _ in 0..30 {
                            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
                            if let Some(cur) = self.browser_manager.get_session(&session.id).await {
                                if !cur.is_loading {
                                    break;
                                }
                            }
                        }
                        let _ = self.browser_manager.sync_page_metadata(&session.id).await;
                    }

                    let final_session = self
                        .browser_manager
                        .get_session(&session.id)
                        .await
                        .unwrap_or(session);
                    Ok(Self::ok_json(json!({
                        "pageId": final_session.id,
                        "url": final_session.url,
                        "title": final_session.title,
                        "isLoading": final_session.is_loading,
                    })))
                }
                "history_navigate" => {
                    let Some(direction) = arguments.get("direction").and_then(|v| v.as_str()) else {
                        return Ok(Self::err_msg("Missing required parameter: direction"));
                    };
                    let page_id = arguments.get("pageId").and_then(|v| v.as_str());
                    let session = match self
                        .browser_manager
                        .resolve_or_latest_session(conversation_id, page_id)
                        .await
                    {
                        Ok(s) => s,
                        Err(e) => return Ok(Self::err_msg(e.to_string())),
                    };
                    let res = match direction {
                        "back" => self.browser_manager.go_back(&session.id).await,
                        "forward" => self.browser_manager.go_forward(&session.id).await,
                        "reload" => self.browser_manager.reload(&session.id).await,
                        other => return Ok(Self::err_msg(format!("Invalid direction: {other}"))),
                    };
                    match res {
                        Ok(updated) => Ok(Self::ok_json(json!({
                            "pageId": updated.id,
                            "url": updated.url,
                            "title": updated.title,
                        }))),
                        Err(e) => Ok(Self::err_msg(e.to_string())),
                    }
                }
                "wait_for" => {
                    let page_id = arguments.get("pageId").and_then(|v| v.as_str());
                    let selector = arguments.get("selector").and_then(|v| v.as_str());
                    let text = arguments.get("text").and_then(|v| v.as_str());
                    let timeout_ms = arguments
                        .get("timeoutMs")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(5000)
                        .clamp(100, 30_000);

                    let session = match self
                        .browser_manager
                        .resolve_or_latest_session(conversation_id, page_id)
                        .await
                    {
                        Ok(s) => s,
                        Err(e) => return Ok(Self::err_msg(e.to_string())),
                    };

                    let deadline = tokio::time::Instant::now()
                        + std::time::Duration::from_millis(timeout_ms);
                    loop {
                        let matched = if let Some(sel) = selector {
                            let sel_json = serde_json::to_string(sel)?;
                            let script = format!("return Boolean(document.querySelector({sel_json}));");
                            self.browser_manager
                                .eval_js(&session.id, &script)
                                .await
                                .ok()
                                .and_then(|v| v.as_bool())
                                .unwrap_or(false)
                        } else if let Some(txt) = text {
                            let txt_json = serde_json::to_string(txt)?;
                            let script = format!(
                                "return Boolean(document.body && (document.body.innerText || '').includes({txt_json}));"
                            );
                            self.browser_manager
                                .eval_js(&session.id, &script)
                                .await
                                .ok()
                                .and_then(|v| v.as_bool())
                                .unwrap_or(false)
                        } else {
                            !self
                                .browser_manager
                                .get_session(&session.id)
                                .await
                                .map(|s| s.is_loading)
                                .unwrap_or(false)
                        };

                        if matched {
                            return Ok(Self::ok_json(json!({
                                "matched": true,
                                "pageId": session.id,
                            })));
                        }
                        if tokio::time::Instant::now() >= deadline {
                            let condition = if let Some(sel) = selector {
                                format!("selector {sel:?}")
                            } else if let Some(txt) = text {
                                format!("text {txt:?}")
                            } else {
                                "page load".to_string()
                            };
                            let current = self.browser_manager.get_session(&session.id).await;
                            let snippet = self
                                .browser_manager
                                .eval_js(
                                    &session.id,
                                    "return (document.body && document.body.innerText ? document.body.innerText.replace(/\\s+/g, ' ').trim().slice(0, 200) : '');",
                                )
                                .await
                                .ok()
                                .and_then(|v| v.as_str().map(|s| s.to_string()))
                                .unwrap_or_default();
                            let detail = match current {
                                Some(s) => format!(
                                    "url={}, loading={}, text={:?}",
                                    s.url, s.is_loading, snippet
                                ),
                                None => format!("text={:?}", snippet),
                            };
                            return Ok(Self::err_msg(format!(
                                "Timed out after {timeout_ms}ms waiting for {condition} ({detail})"
                            )));
                        }
                        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
                    }
                }
                "take_snapshot" => {
                    let page_id = arguments.get("pageId").and_then(|v| v.as_str());
                    let selector = arguments.get("selector").and_then(|v| v.as_str());
                    let max_chars = arguments
                        .get("maxChars")
                        .and_then(|v| v.as_u64())
                        .map(|n| n as usize);
                    let session = match self
                        .browser_manager
                        .resolve_or_latest_session(conversation_id, page_id)
                        .await
                    {
                        Ok(s) => s,
                        Err(e) => return Ok(Self::err_msg(e.to_string())),
                    };
                    match self
                        .browser_manager
                        .take_snapshot(&session.id, selector, max_chars)
                        .await
                    {
                        Ok(snap) => Ok(Self::ok_json(serde_json::to_value(snap)?)),
                        Err(e) => Ok(Self::err_msg(e.to_string())),
                    }
                }
                "click" => {
                    let Some(uid) = arguments.get("uid").and_then(|v| v.as_u64()) else {
                        return Ok(Self::err_msg("Missing required integer parameter: uid"));
                    };
                    let page_id = arguments.get("pageId").and_then(|v| v.as_str());
                    let wait_ms = arguments
                        .get("waitForLoadMs")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(150)
                        .min(5000);
                    let session = match self
                        .browser_manager
                        .resolve_or_latest_session(conversation_id, page_id)
                        .await
                    {
                        Ok(s) => s,
                        Err(e) => return Ok(Self::err_msg(e.to_string())),
                    };
                    self.browser_manager
                        .emit_agent_activity(&session.id, conversation_id, "click", &format!("uid={uid}"))
                        .await;
                    match self.browser_manager.click_uid(&session.id, uid).await {
                        Ok(val) => {
                            if wait_ms > 0 {
                                tokio::time::sleep(std::time::Duration::from_millis(wait_ms)).await;
                            }
                            let _ = self.browser_manager.sync_page_metadata(&session.id).await;
                            Ok(Self::ok_json(val))
                        }
                        Err(e) => Ok(Self::err_msg(e.to_string())),
                    }
                }
                "fill" => {
                    let Some(uid) = arguments.get("uid").and_then(|v| v.as_u64()) else {
                        return Ok(Self::err_msg("Missing required integer parameter: uid"));
                    };
                    let Some(value) = arguments.get("value").and_then(|v| v.as_str()) else {
                        return Ok(Self::err_msg("Missing required string parameter: value"));
                    };
                    let submit = arguments
                        .get("submit")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    let page_id = arguments.get("pageId").and_then(|v| v.as_str());
                    let session = match self
                        .browser_manager
                        .resolve_or_latest_session(conversation_id, page_id)
                        .await
                    {
                        Ok(s) => s,
                        Err(e) => return Ok(Self::err_msg(e.to_string())),
                    };
                    self.browser_manager
                        .emit_agent_activity(&session.id, conversation_id, "fill", &format!("uid={uid}"))
                        .await;
                    match self
                        .browser_manager
                        .fill_uid(&session.id, uid, value, submit)
                        .await
                    {
                        Ok(val) => Ok(Self::ok_json(val)),
                        Err(e) => Ok(Self::err_msg(e.to_string())),
                    }
                }
                "press_key" => {
                    let Some(key) = arguments.get("key").and_then(|v| v.as_str()) else {
                        return Ok(Self::err_msg("Missing required parameter: key"));
                    };
                    let modifiers: Vec<String> = arguments
                        .get("modifiers")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|x| x.as_str().map(ToString::to_string))
                                .collect()
                        })
                        .unwrap_or_default();
                    let page_id = arguments.get("pageId").and_then(|v| v.as_str());
                    let session = match self
                        .browser_manager
                        .resolve_or_latest_session(conversation_id, page_id)
                        .await
                    {
                        Ok(s) => s,
                        Err(e) => return Ok(Self::err_msg(e.to_string())),
                    };
                    self.browser_manager
                        .emit_agent_activity(&session.id, conversation_id, "press_key", key)
                        .await;
                    match self
                        .browser_manager
                        .press_key(&session.id, key, &modifiers)
                        .await
                    {
                        Ok(val) => Ok(Self::ok_json(val)),
                        Err(e) => Ok(Self::err_msg(e.to_string())),
                    }
                }
                "evaluate_script" => {
                    let Some(expression) = arguments.get("expression").and_then(|v| v.as_str()) else {
                        return Ok(Self::err_msg("Missing required parameter: expression"));
                    };
                    let page_id = arguments.get("pageId").and_then(|v| v.as_str());
                    let session = match self
                        .browser_manager
                        .resolve_or_latest_session(conversation_id, page_id)
                        .await
                    {
                        Ok(s) => s,
                        Err(e) => return Ok(Self::err_msg(e.to_string())),
                    };
                    let script = if expression.contains("return ") {
                        expression.to_string()
                    } else {
                        format!("return ({expression});")
                    };
                    match self.browser_manager.eval_js(&session.id, &script).await {
                        Ok(val) => Ok(Self::ok_json(json!({
                            "pageId": session.id,
                            "result": val,
                        }))),
                        Err(e) => Ok(Self::err_msg(e.to_string())),
                    }
                }
                "take_screenshot" => {
                    let page_id = arguments.get("pageId").and_then(|v| v.as_str());
                    let file_path = arguments.get("filePath").and_then(|v| v.as_str());
                    let session = match self
                        .browser_manager
                        .resolve_or_latest_session(conversation_id, page_id)
                        .await
                    {
                        Ok(s) => s,
                        Err(e) => return Ok(Self::err_msg(e.to_string())),
                    };
                    match self
                        .browser_manager
                        .take_screenshot(&session.id, file_path)
                        .await
                    {
                        Ok((saved_path, bytes)) => Ok(Self::ok_json(json!({
                            "pageId": session.id,
                            "filePath": saved_path,
                            "bytes": bytes.len(),
                        }))),
                        Err(e) => Ok(Self::err_msg(e.to_string())),
                    }
                }
                "get_console_logs" => {
                    let page_id = arguments.get("pageId").and_then(|v| v.as_str());
                    let level = arguments.get("level").and_then(|v| v.as_str());
                    let clear = arguments
                        .get("clear")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    let limit = arguments
                        .get("limit")
                        .and_then(|v| v.as_u64())
                        .map(|n| n as usize)
                        .unwrap_or(100);
                    let session = match self
                        .browser_manager
                        .resolve_or_latest_session(conversation_id, page_id)
                        .await
                    {
                        Ok(s) => s,
                        Err(e) => return Ok(Self::err_msg(e.to_string())),
                    };
                    match self
                        .browser_manager
                        .get_console_logs(&session.id, level, clear, limit)
                        .await
                    {
                        Ok(entries) => Ok(Self::ok_json(json!({
                            "pageId": session.id,
                            "count": entries.len(),
                            "entries": entries,
                        }))),
                        Err(e) => Ok(Self::err_msg(e.to_string())),
                    }
                }
                "close_page" => {
                    let Some(page_id) = arguments.get("pageId").and_then(|v| v.as_str()) else {
                        return Ok(Self::err_msg("Missing required parameter: pageId"));
                    };
                    if let Err(e) = self
                        .browser_manager
                        .resolve_session_for_conversation(conversation_id, Some(page_id))
                        .await
                    {
                        return Ok(Self::err_msg(e.to_string()));
                    }
                    match self.browser_manager.close_session(page_id).await {
                        Ok(()) => Ok(Self::ok_json(json!({ "closed": page_id }))),
                        Err(e) => Ok(Self::err_msg(e.to_string())),
                    }
                }
                other => Ok(Self::err_msg(format!("Unknown browser MCP tool: {other}"))),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn browser_mcp_server_lists_all_12_tools_and_lists_pages() {
        let mgr = BrowserManager::new_wry();
        mgr.register_session_for_test("b1", Some("conv-a"), "https://example.com", true)
            .await;
        let server = BrowserMcpServer::new(mgr);
        let tools = server.tools();
        assert_eq!(tools.len(), 12);
        assert!(tools.iter().any(|t| t.name == "navigate_page"));
        assert!(tools.iter().any(|t| t.name == "take_snapshot"));
        assert!(tools.iter().any(|t| t.name == "take_screenshot"));
        assert!(tools.iter().any(|t| t.name == "get_console_logs"));

        let resp = server
            .call_tool("list_pages", json!({}), Some("conv-a"))
            .await
            .unwrap();
        assert!(resp.success);
        let pages = resp.result.unwrap()["pages"].as_array().unwrap().clone();
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0]["pageId"], "b1");
    }
}
