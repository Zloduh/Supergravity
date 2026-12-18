use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use supergravity::config::{
    ConfigManager, LLMProviderConfig, LLMProviderType, MCPServerConfig, MCPTransportConfig,
};
use supergravity::llm::LLMProviderManager;
use supergravity::mcp::{MCPClientManager, MCPServerStatus};

static TEST_ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn stdio_server(id: &str, command: &str) -> MCPServerConfig {
    MCPServerConfig {
        id: id.to_string(),
        name: format!("server-{id}"),
        transport: MCPTransportConfig::Stdio {
            command: command.to_string(),
            args: vec![],
            env: None,
            cwd: None,
        },
        enabled: true,
        auto_start: false,
    }
}

#[tokio::test]
async fn reload_servers_applies_config_edits_to_existing_server() {
    let _guard = TEST_ENV_LOCK.lock().await;
    let tmp = TempDir::new().unwrap();
    let cfg_path = tmp.path().join("config.toml");
    let home_dir = tmp.path().join("isolated_home");
    tokio::fs::create_dir_all(&home_dir).await.unwrap();
    std::env::set_var("SUPERGRAVITY_HOME_DIR", &home_dir);
    std::env::set_var("SUPERGRAVITY_OFFLINE_NO_DISCOVER", "1");

    let config = ConfigManager::new_with_path(&cfg_path).await.unwrap();
    config
        .update(|c| {
            c.mcp.servers = vec![stdio_server("srv1", "old-cmd")];
            c.mcp.auto_connect = false;
        })
        .await
        .unwrap();

    let mcp = MCPClientManager::new(config.clone()).await.unwrap();
    let mcp_json_path = home_dir.join(".supergravity").join("mcp_config.json");
    let updated_json = serde_json::json!({
        "mcpServers": {
            "server-srv1": {
                "id": "srv1",
                "command": "new-cmd",
                "args": [],
                "enabled": true,
                "auto_start": false
            }
        }
    });
    tokio::fs::write(&mcp_json_path, serde_json::to_vec_pretty(&updated_json).unwrap())
        .await
        .unwrap();

    mcp.reload_servers().await.unwrap();

    let server = mcp
        .list_servers()
        .await
        .into_iter()
        .find(|s| s.id == "srv1")
        .unwrap();
    match server.transport {
        MCPTransportConfig::Stdio { command, .. } => {
            assert_eq!(command, "new-cmd", "reload must pick up config edits");
        }
        other => panic!("expected stdio transport, got {other:?}"),
    }

    std::env::remove_var("SUPERGRAVITY_HOME_DIR");
    std::env::remove_var("SUPERGRAVITY_OFFLINE_NO_DISCOVER");
}

#[tokio::test]
async fn sse_disconnect_closes_stream_connection() {
    let _guard = TEST_ENV_LOCK.lock().await;
    let tmp = TempDir::new().unwrap();
    let cfg_path = tmp.path().join("config.toml");
    let home_dir = tmp.path().join("isolated_home");
    tokio::fs::create_dir_all(&home_dir).await.unwrap();
    std::env::set_var("SUPERGRAVITY_HOME_DIR", &home_dir);
    std::env::set_var("SUPERGRAVITY_OFFLINE_NO_DISCOVER", "1");

    // Mock MCP SSE server: GET streams `event: endpoint` and stays open until the
    // client closes the socket; POST answers JSON-RPC synchronously.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let stream_closed = Arc::new(tokio::sync::Mutex::new(false));
    let closed_flag = stream_closed.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let flag = closed_flag.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                if n == 0 {
                    return;
                }
                let req_str = String::from_utf8_lossy(&buf[..n]);
                if req_str.starts_with("GET ") {
                    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\n\r\n";
                    let _ = stream.write_all(head.as_bytes()).await;
                    let _ = stream.write_all(b"event: endpoint\ndata: /msg\n\n").await;
                    let _ = stream.flush().await;
                    // Hold the connection until the client drops it.
                    loop {
                        match stream.read(&mut buf).await {
                            Ok(0) | Err(_) => break,
                            Ok(_) => {}
                        }
                    }
                    *flag.lock().await = true;
                    return;
                }
                let body_start = req_str.find("\r\n\r\n").map(|i| i + 4).unwrap_or(0);
                let rpc: serde_json::Value =
                    serde_json::from_str(&req_str[body_start..]).unwrap_or_default();
                let id = rpc.get("id").and_then(|v| v.as_u64()).unwrap_or(1);
                let method = rpc.get("method").and_then(|v| v.as_str()).unwrap_or("");
                let result = match method {
                    "initialize" => serde_json::json!({
                        "protocolVersion": "2024-11-05",
                        "capabilities": {},
                        "serverInfo": { "name": "mock-sse", "version": "1.0.0" }
                    }),
                    "tools/list" => serde_json::json!({ "tools": [] }),
                    _ => serde_json::json!({}),
                };
                let body = serde_json::to_vec(&serde_json::json!({
                    "jsonrpc": "2.0", "id": id, "result": result
                }))
                .unwrap();
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes()).await;
                let _ = stream.write_all(&body).await;
            });
        }
    });

    let config = ConfigManager::new_with_path(&cfg_path).await.unwrap();
    let mcp = MCPClientManager::new(config.clone()).await.unwrap();
    mcp.add_server(MCPServerConfig {
        id: "sse-live".to_string(),
        name: "Live SSE".to_string(),
        transport: MCPTransportConfig::SSE {
            url: format!("http://{}/mcp", addr),
            headers: None,
        },
        enabled: true,
        auto_start: false,
    })
    .await
    .unwrap();

    let connected = mcp.connect_server("sse-live").await.unwrap();
    assert_eq!(connected.status, MCPServerStatus::Connected);

    mcp.disconnect_server("sse-live").await.unwrap();

    for _ in 0..60 {
        if *stream_closed.lock().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("SSE stream was still open after disconnect_server");
}

#[tokio::test]
async fn mcp_log_rotates_when_oversized() {
    let _guard = TEST_ENV_LOCK.lock().await;
    let tmp = TempDir::new().unwrap();
    let cfg_path = tmp.path().join("config.toml");
    let home_dir = tmp.path().join("isolated_home");
    tokio::fs::create_dir_all(&home_dir).await.unwrap();
    std::env::set_var("SUPERGRAVITY_HOME_DIR", &home_dir);
    std::env::set_var("SUPERGRAVITY_OFFLINE_NO_DISCOVER", "1");

    let log_path = tmp.path().join("mcp.log");
    let oversized = vec![b'x'; 5 * 1024 * 1024 + 16];
    tokio::fs::write(&log_path, &oversized).await.unwrap();

    let config = ConfigManager::new_with_path(&cfg_path).await.unwrap();
    let mcp = MCPClientManager::new(config.clone()).await.unwrap();
    mcp.add_server(MCPServerConfig {
        id: "dead-sse".to_string(),
        name: "Dead SSE".to_string(),
        transport: MCPTransportConfig::SSE {
            url: "http://127.0.0.1:1/unreachable".to_string(),
            headers: None,
        },
        enabled: true,
        auto_start: false,
    })
    .await
    .unwrap();

    let result = mcp.connect_server("dead-sse").await.unwrap();
    assert!(matches!(result.status, MCPServerStatus::Error(_)));

    assert!(
        tmp.path().join("mcp.log.1").exists(),
        "oversized mcp.log must be rotated to mcp.log.1"
    );
    let fresh = tokio::fs::metadata(&log_path).await.unwrap().len();
    assert!(fresh < 1024, "rotated mcp.log should start fresh, got {fresh} bytes");

    std::env::remove_var("SUPERGRAVITY_HOME_DIR");
    std::env::remove_var("SUPERGRAVITY_OFFLINE_NO_DISCOVER");
}

#[tokio::test]
async fn refresh_provider_models_tolerates_slow_provider() {
    let _guard = TEST_ENV_LOCK.lock().await;
    let tmp = TempDir::new().unwrap();
    let cfg_path = tmp.path().join("config.toml");
    let home_dir = tmp.path().join("isolated_home");
    tokio::fs::create_dir_all(&home_dir).await.unwrap();
    std::env::set_var("SUPERGRAVITY_HOME_DIR", &home_dir);
    std::env::set_var("SUPERGRAVITY_OFFLINE_NO_DISCOVER", "1");

    // Provider answers /v1/models after 3 s — slower than the 2 s health-probe
    // timeout, faster than the request client's timeout.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut buf = vec![0u8; 4096];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                if n == 0 {
                    return;
                }
                tokio::time::sleep(Duration::from_secs(3)).await;
                let body = r#"{"object":"list","data":[{"id":"slow-model","object":"model"}]}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes()).await;
            });
        }
    });

    let config = ConfigManager::new_with_path(&cfg_path).await.unwrap();
    let llm = LLMProviderManager::new_offline(config.clone()).await.unwrap();
    llm.add_provider(LLMProviderConfig {
        id: "slow".to_string(),
        name: "Slow Provider".to_string(),
        provider_type: LLMProviderType::Custom,
        base_url: format!("http://{}/v1", addr),
        api_key: None,
        models: vec![],
        enabled: true,
        headers: None,
        model_vision: std::collections::HashMap::new(),
    })
    .await
    .unwrap();

    llm.refresh_provider_models("slow")
        .await
        .expect("model refresh must survive a 3 s provider");

    std::env::remove_var("SUPERGRAVITY_HOME_DIR");
    std::env::remove_var("SUPERGRAVITY_OFFLINE_NO_DISCOVER");
}