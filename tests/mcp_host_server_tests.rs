//! Integration tests for Supergravity's opt-in local MCP Host Server (`src/mcp/server.rs`)
//! and stdio-to-HTTP proxy (`supergravity --mcp-bridge`).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::process::Command;

use supergravity::{
    agent::AgentEngine,
    browser::BrowserManager,
    config::ConfigManager,
    llm::LLMProviderManager,
    mcp::{
        server::{
            build_image_tool_result, McpDiscoveryFile, McpHostServer, PHASE1_TERMINAL_TOOLS,
        },
        MCPClientManager,
    },
    skills::SkillManager,
    terminal::{SpawnTerminalRequest, TerminalCoopMode, TerminalManager},
};

static TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct EnvRestore {
    prev_home: Option<std::ffi::OsString>,
    prev_config: Option<std::ffi::OsString>,
}

impl Drop for EnvRestore {
    fn drop(&mut self) {
        unsafe {
            match &self.prev_home {
                Some(v) => std::env::set_var("HOME", v),
                None => std::env::remove_var("HOME"),
            }
            match &self.prev_config {
                Some(v) => std::env::set_var("SUPERGRAVITY_CONFIG_PATH", v),
                None => std::env::remove_var("SUPERGRAVITY_CONFIG_PATH"),
            }
        }
    }
}

struct TestHarness {
    _guard: tokio::sync::MutexGuard<'static, ()>,
    _env: EnvRestore,
    _tmp: tempfile::TempDir,
    discovery_path: PathBuf,
    server: Arc<McpHostServer>,
    agent: Arc<AgentEngine>,
    terminals: Arc<TerminalManager>,
}

async fn setup_harness() -> TestHarness {
    let guard = TEST_LOCK.lock().await;
    let tmp = tempfile::tempdir().unwrap();
    let cfg_path = tmp.path().join("config.toml");
    let discovery_path = tmp.path().join("mcp-server.json");

    let env = EnvRestore {
        prev_home: std::env::var_os("HOME"),
        prev_config: std::env::var_os("SUPERGRAVITY_CONFIG_PATH"),
    };
    unsafe {
        std::env::set_var("HOME", tmp.path());
        std::env::set_var("SUPERGRAVITY_CONFIG_PATH", &cfg_path);
    }

    let config = ConfigManager::new_with_path(cfg_path).await.unwrap();
    let llm = LLMProviderManager::new_offline(config.clone()).await.unwrap();
    let mcp = MCPClientManager::new(config.clone()).await.unwrap();
    let skills = SkillManager::new(config.clone()).await.unwrap();
    let terminals = TerminalManager::new(config.clone()).await.unwrap();
    let browser = BrowserManager::new_wry();
    let agent = AgentEngine::new_with_browser(
        config.clone(),
        llm,
        mcp,
        skills,
        terminals.clone(),
        browser.clone(),
    )
    .await
    .unwrap();

    let server = McpHostServer::with_discovery_path(
        config,
        agent.clone(),
        terminals.clone(),
        browser,
        discovery_path.clone(),
    );

    TestHarness {
        _guard: guard,
        _env: env,
        _tmp: tmp,
        discovery_path,
        server,
        agent,
        terminals,
    }
}

async fn send_raw_http(port: u16, raw_request: &[u8]) -> (u16, String, Vec<u8>) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    stream.write_all(raw_request).await.unwrap();
    stream.flush().await.unwrap();
    let mut resp = Vec::new();
    stream.read_to_end(&mut resp).await.unwrap();
    let split = resp.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let headers = String::from_utf8_lossy(&resp[..split]).to_string();
    let status: u16 = headers
        .lines()
        .next()
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    (status, headers, resp[split + 4..].to_vec())
}

async fn post_mcp(port: u16, token: &str, payload: &Value) -> (u16, Option<Value>) {
    let body = serde_json::to_vec(payload).unwrap();
    let req = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let mut raw = req.into_bytes();
    raw.extend_from_slice(&body);
    let (status, _headers, resp_body) = send_raw_http(port, &raw).await;
    let parsed = if resp_body.is_empty() {
        None
    } else {
        Some(serde_json::from_slice(&resp_body).unwrap())
    };
    (status, parsed)
}

#[tokio::test]
async fn mcp_host_auth_origin_host_guards_and_tool_surface() {
    let h = setup_harness().await;

    // Start with Phase 1 only (expose_browser_tools = false)
    let st = h.server.start(Some(0), Some(false)).await.unwrap();
    assert!(st.running);
    let port = st.port.unwrap();
    assert!(h.discovery_path.exists());

    // Discovery file must have 0600 permissions on Unix
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&h.discovery_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "mcp-server.json must be owner-only 0600");
    }

    let disc: McpDiscoveryFile =
        serde_json::from_str(&std::fs::read_to_string(&h.discovery_path).unwrap()).unwrap();
    assert_eq!(disc.port, port);
    assert_eq!(disc.token.len(), 64, "256-bit hex token must be 64 chars");

    // 1. Missing Authorization -> 401
    let (status, _, _) = send_raw_http(
        port,
        format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: 2\r\n\r\n{{}}")
            .as_bytes(),
    )
    .await;
    assert_eq!(status, 401);

    // 2. Wrong Bearer token -> 401
    let (status, _) = post_mcp(port, "deadbeef", &json!({"jsonrpc":"2.0","id":1,"method":"ping"})).await;
    assert_eq!(status, 401);

    // 3. Browser Origin header (even with valid token) -> 403
    let (status, _, _) = send_raw_http(
        port,
        format!(
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: https://evil.example\r\nAuthorization: Bearer {}\r\nContent-Length: 2\r\n\r\n{{}}",
            disc.token
        )
        .as_bytes(),
    )
    .await;
    assert_eq!(status, 403);

    // 4. DNS-rebinding Host header -> 403
    let (status, _, _) = send_raw_http(
        port,
        format!(
            "POST /mcp HTTP/1.1\r\nHost: evil.rebind.test:{port}\r\nAuthorization: Bearer {}\r\nContent-Length: 2\r\n\r\n{{}}",
            disc.token
        )
        .as_bytes(),
    )
    .await;
    assert_eq!(status, 403);

    // 5. GET /mcp -> 405, DELETE /mcp -> 204
    let (status, _, _) = send_raw_http(
        port,
        format!(
            "GET /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {}\r\n\r\n",
            disc.token
        )
        .as_bytes(),
    )
    .await;
    assert_eq!(status, 405);

    let (status, _, _) = send_raw_http(
        port,
        format!(
            "DELETE /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {}\r\n\r\n",
            disc.token
        )
        .as_bytes(),
    )
    .await;
    assert_eq!(status, 204);

    // 6. Full MCP handshake: initialize -> notifications/initialized (202) -> tools/list
    let (status, init_resp) = post_mcp(
        port,
        &disc.token,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": { "name": "test", "version": "1.0" } }
        }),
    )
    .await;
    assert_eq!(status, 200);
    let init_val = init_resp.unwrap();
    assert_eq!(init_val["result"]["serverInfo"]["name"], "supergravity");
    assert_eq!(init_val["result"]["protocolVersion"], "2025-03-26");

    let (status, notif_resp) = post_mcp(
        port,
        &disc.token,
        &json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
    )
    .await;
    assert_eq!(status, 202);
    assert!(notif_resp.is_none());

    // Chunked transfer-encoding body check
    let ping_json = r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#;
    let chunked_req = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {}\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{}\r\n0\r\n\r\n",
        disc.token,
        ping_json.len(),
        ping_json
    );
    let (status, _, body) = send_raw_http(port, chunked_req.as_bytes()).await;
    assert_eq!(status, 200);
    let ping_val: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(ping_val["id"], 2);

    // Phase 1 tools/list: exact 15 Co-op Terminal tools, no browser tools
    let (status, list_resp) = post_mcp(
        port,
        &disc.token,
        &json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list"}),
    )
    .await;
    assert_eq!(status, 200);
    let tools = list_resp.unwrap()["result"]["tools"].as_array().unwrap().clone();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names.len(), PHASE1_TERMINAL_TOOLS.len());
    for expected in PHASE1_TERMINAL_TOOLS {
        assert!(names.contains(expected), "missing Phase 1 tool {expected}");
    }
    assert!(!names.contains(&"open_browser"));
    assert!(!names.contains(&"browser_take_screenshot"));

    // Reconfigure live to enable Phase 2 browser tools without restart
    h.server.start(Some(port), Some(true)).await.unwrap();
    let (status, list_resp2) = post_mcp(
        port,
        &disc.token,
        &json!({"jsonrpc": "2.0", "id": 4, "method": "tools/list"}),
    )
    .await;
    assert_eq!(status, 200);
    let tools2 = list_resp2.unwrap()["result"]["tools"].as_array().unwrap().clone();
    let names2: Vec<&str> = tools2.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert!(names2.contains(&"open_browser"));
    assert!(names2.contains(&"browser_navigate_page"));
    assert!(names2.contains(&"browser_take_snapshot"));
    assert!(names2.contains(&"browser_click"));
    assert!(names2.contains(&"browser_fill"));
    assert!(names2.contains(&"browser_take_screenshot"));
    assert!(names2.contains(&"browser_get_console_logs"));

    // Stop server -> discovery file cleaned up
    h.server.stop().await;
    assert!(!h.discovery_path.exists(), "mcp-server.json must be removed on stop");
}

#[tokio::test]
async fn mcp_host_enforces_explicit_tab_sharing_and_watch_copilot_drive_guardrails() {
    let h = setup_harness().await;
    let conv = h
        .agent
        .create_conversation(Some("Test Conv".into()), None, None)
        .await
        .unwrap();

    let term = h
        .terminals
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/cat".to_string()),
            args: Some(vec![]),
            cwd: None,
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();
    h.terminals
        .assign_terminal_to_conversation(&term.id, &conv.id)
        .await
        .unwrap();

    let st = h.server.start(Some(0), Some(false)).await.unwrap();
    let port = st.port.unwrap();
    let disc: McpDiscoveryFile =
        serde_json::from_str(&std::fs::read_to_string(&h.discovery_path).unwrap()).unwrap();

    // 1. Unshared terminal (mcp_shared = false) MUST be refused by external MCP.
    let (status, resp) = post_mcp(
        port,
        &disc.token,
        &json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "tools/call",
            "params": {
                "name": "write_terminal",
                "arguments": { "TerminalId": term.id, "Keys": ["a"] }
            }
        }),
    )
    .await;
    assert_eq!(status, 200);
    let r = resp.unwrap();
    assert_eq!(r["result"]["isError"], true);
    assert!(
        r["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("not shared with external MCP"),
        "got: {r}"
    );

    // 2. Explicitly share the tab (`MCP` toggle) -> Watch mode blocks write_terminal (read_only)
    //    while allowing highlight_terminal_region with a polyline Path.
    h.terminals.set_terminal_mcp_shared(&term.id, true).await.unwrap();
    h.terminals
        .set_terminal_coop_mode(&term.id, TerminalCoopMode::Watch)
        .await
        .unwrap();

    let (_, watch_write) = post_mcp(
        port,
        &disc.token,
        &json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "tools/call",
            "params": {
                "name": "write_terminal",
                "arguments": { "Keys": ["a"] }
            }
        }),
    )
    .await;
    let ww_text = watch_write.unwrap()["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .to_string();
    let ww_json: Value = serde_json::from_str(&ww_text).unwrap();
    assert_eq!(ww_json["status"], "read_only");
    assert_eq!(ww_json["bytes_written"], 0);

    let (_, watch_hl) = post_mcp(
        port,
        &disc.token,
        &json!({
            "jsonrpc": "2.0",
            "id": 12,
            "method": "tools/call",
            "params": {
                "name": "highlight_terminal_region",
                "arguments": {
                    "Path": [{ "Row": 2, "Col": 4 }, { "Row": 2, "Col": 12 }, { "Row": 5, "Col": 12 }],
                    "Color": "orange",
                    "Label": "MCP route"
                }
            }
        }),
    )
    .await;
    let hl_text = watch_hl.unwrap()["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .to_string();
    let hl_json: Value = serde_json::from_str(&hl_text).unwrap();
    assert_eq!(hl_json["status"], "highlighted");

    // 3. Drive mode with recent human input yields human_took_control with zero bytes.
    h.terminals
        .set_terminal_coop_mode(&term.id, TerminalCoopMode::Drive)
        .await
        .unwrap();
    h.terminals.record_human_input(&term.id).await;
    let (_, drive_yield) = post_mcp(
        port,
        &disc.token,
        &json!({
            "jsonrpc": "2.0",
            "id": 13,
            "method": "tools/call",
            "params": {
                "name": "write_terminal",
                "arguments": { "Keys": ["b"] }
            }
        }),
    )
    .await;
    let dy_text = drive_yield.unwrap()["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .to_string();
    let dy_json: Value = serde_json::from_str(&dy_text).unwrap();
    assert_eq!(dy_json["status"], "human_took_control");
    assert_eq!(dy_json["bytes_written"], 0);

    // 4. Native MCP image block builder emits text + base64 PNG image block.
    let fake_png = b"\x89PNG\r\n\x1a\nfake";
    let img_result = build_image_tool_result(r#"{"status":"available"}"#.to_string(), fake_png);
    assert_eq!(img_result["isError"], false);
    assert_eq!(img_result["content"][0]["type"], "text");
    assert_eq!(img_result["content"][1]["type"], "image");
    assert_eq!(img_result["content"][1]["mimeType"], "image/png");
    assert!(!img_result["content"][1]["data"].as_str().unwrap().is_empty());

    h.terminals.kill_terminal(&term.id).await.unwrap();
    h.server.stop().await;
}

#[tokio::test]
async fn mcp_stdio_bridge_forwards_requests_and_reconnects_after_server_restart() {
    let h = setup_harness().await;
    let _st1 = h.server.start(Some(0), Some(false)).await.unwrap();

    let bin = env!("CARGO_BIN_EXE_supergravity");
    let mut child = Command::new(bin)
        .arg("--mcp-bridge")
        .arg("--mcp-server-file")
        .arg(&h.discovery_path)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn supergravity --mcp-bridge");

    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());

    // 1. initialize + notification + tools/call (tui_registry_list)
    stdin
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-03-26\"}}\n")
        .await
        .unwrap();
    stdin
        .write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n")
        .await
        .unwrap();
    stdin
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"tui_registry_list\",\"arguments\":{}}}\n")
        .await
        .unwrap();
    stdin.flush().await.unwrap();

    let mut line1 = String::new();
    tokio::time::timeout(Duration::from_secs(5), stdout.read_line(&mut line1))
        .await
        .unwrap()
        .unwrap();
    let resp1: Value = serde_json::from_str(&line1).unwrap();
    assert_eq!(resp1["id"], 1);
    assert_eq!(resp1["result"]["serverInfo"]["name"], "supergravity");

    let mut line2 = String::new();
    tokio::time::timeout(Duration::from_secs(5), stdout.read_line(&mut line2))
        .await
        .unwrap()
        .unwrap();
    let resp2: Value = serde_json::from_str(&line2).unwrap();
    assert_eq!(resp2["id"], 2);
    assert_eq!(resp2["result"]["isError"], false);
    assert!(resp2["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("vim"));

    // 2. Restart McpHostServer on a new ephemeral port + new Bearer token;
    //    the SAME running --mcp-bridge process must reconnect seamlessly.
    h.server.stop().await;
    let _st2 = h.server.start(Some(0), Some(true)).await.unwrap();

    stdin
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/list\"}\n")
        .await
        .unwrap();
    stdin.flush().await.unwrap();

    let mut line3 = String::new();
    tokio::time::timeout(Duration::from_secs(5), stdout.read_line(&mut line3))
        .await
        .unwrap()
        .unwrap();
    let resp3: Value = serde_json::from_str(&line3).unwrap();
    assert_eq!(resp3["id"], 3);
    let tools = resp3["result"]["tools"].as_array().unwrap();
    assert!(tools.iter().any(|t| t["name"] == "browser_take_screenshot"));

    drop(stdin);
    let status = tokio::time::timeout(Duration::from_secs(5), child.wait())
        .await
        .unwrap()
        .unwrap();
    assert!(status.success());

    h.server.stop().await;
}
