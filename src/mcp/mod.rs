//! MCP (Model Context Protocol) Client Management
//!
//! Discovers MCP servers from:
//! - ~/.supergravity/plugins/*/.mcp.json
//! - ~/.supergravity/mcp_config.json
//! - ~/.mcp.json
//! - AppConfig MCP servers
//!
//! Implements real stdio and SSE JSON-RPC 2.0 transports, plus an opt-in
//! loopback MCP host server (`server`) and stdio proxy (`bridge_cli`).

pub mod bridge_cli;
pub mod server;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use serde::{Deserialize, Serialize};
use tokio::sync::{RwLock, Mutex, oneshot};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use anyhow::Result;

use crate::config::{MCPServerConfig, MCPTransportConfig};

// Tool invocations (browser automation, large fetches) legitimately run
// longer than control requests like initialize/tools/list.
const MCP_TOOL_CALL_TIMEOUT_SECS: u64 = 120;

const MCP_LOG_MAX_BYTES: u64 = 5 * 1024 * 1024;

fn request_timeout_secs(method: &str) -> u64 {
    if method == "tools/call" {
        MCP_TOOL_CALL_TIMEOUT_SECS
    } else {
        15
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MCPServer {
    pub id: String,
    pub name: String,
    pub transport: MCPTransportConfig,
    pub enabled: bool,
    pub auto_start: bool,
    pub status: MCPServerStatus,
    pub tools: Vec<MCPTool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum MCPServerStatus {
    Disconnected,
    Connecting,
    Connected,
    Error(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MCPTool {
    pub name: String,
    pub description: String,
    pub input_schema: serde_json::Value,
    pub server_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MCPToolCallRequest {
    pub server_id: String,
    pub tool_name: String,
    pub arguments: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MCPToolCallResponse {
    pub success: bool,
    pub result: Option<serde_json::Value>,
    pub error: Option<String>,
}

struct StdioConnection {
    child: Mutex<Child>,
    stdin: Mutex<ChildStdin>,
    pending: Arc<Mutex<HashMap<u64, oneshot::Sender<serde_json::Value>>>>,
    next_id: AtomicU64,
    closing: AtomicBool,
}

struct SseConnection {
    client: reqwest::Client,
    post_url: String,
    headers: HashMap<String, String>,
    pending: Arc<Mutex<HashMap<u64, oneshot::Sender<serde_json::Value>>>>,
    next_id: AtomicU64,
    reader: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

pub trait InProcessMcpServer: Send + Sync {
    fn server_id(&self) -> &str;
    fn server_name(&self) -> &str;
    fn tools(&self) -> Vec<MCPTool>;
    fn call_tool<'a>(
        &'a self,
        tool_name: &'a str,
        arguments: serde_json::Value,
        conversation_id: Option<&'a str>,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<MCPToolCallResponse>> + Send + 'a>,
    >;
}

enum ActiveTransport {
    Stdio(Arc<StdioConnection>),
    Sse(Arc<SseConnection>),
    InProcess(Arc<dyn InProcessMcpServer>),
}

pub struct MCPClientManager {
    servers: RwLock<HashMap<String, MCPServer>>,
    connections: RwLock<HashMap<String, ActiveTransport>>,
    in_process_servers: RwLock<HashMap<String, Arc<dyn InProcessMcpServer>>>,
    config: Arc<crate::config::ConfigManager>,
    home_dir: PathBuf,
    log_path: PathBuf,
    log_lock: Mutex<()>,
    user_config_lock: Mutex<()>,
    connect_locks: Mutex<HashMap<String, Arc<Mutex<()>>>>,
}

impl MCPClientManager {
    pub async fn new(config: Arc<crate::config::ConfigManager>) -> Result<Arc<Self>> {
        Self::new_internal(config, Self::resolve_home_dir(), false).await
    }

    #[cfg(test)]
    async fn new_with_home_offline(
        config: Arc<crate::config::ConfigManager>,
        home_dir: PathBuf,
    ) -> Result<Arc<Self>> {
        Self::new_internal(config, home_dir, true).await
    }

    async fn new_internal(
        config: Arc<crate::config::ConfigManager>,
        home_dir: PathBuf,
        force_skip_auto: bool,
    ) -> Result<Arc<Self>> {
        let log_dir = config
            .config_path()
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let manager = Arc::new(Self {
            servers: RwLock::new(HashMap::new()),
            connections: RwLock::new(HashMap::new()),
            in_process_servers: RwLock::new(HashMap::new()),
            config: config.clone(),
            home_dir,
            log_path: log_dir.join("mcp.log"),
            log_lock: Mutex::new(()),
            user_config_lock: Mutex::new(()),
            connect_locks: Mutex::new(HashMap::new()),
        });

        let mcp_config = config.get_mcp_config().await;
        manager.load_servers_from_disk(&mcp_config, false).await;

        let skip_auto = force_skip_auto
            || std::env::var("SUPERGRAVITY_OFFLINE_NO_DISCOVER")
                .map(|v| v.trim() == "1" || v.trim().eq_ignore_ascii_case("true"))
                .unwrap_or(false);
        for server in manager.list_servers().await {
            if !should_auto_connect(server.enabled, server.auto_start, mcp_config.auto_connect)
                || skip_auto
            {
                let status = if server.enabled {
                    "not_started"
                } else {
                    "disabled"
                };
                let reason = skip_auto.then_some("automatic MCP startup disabled by environment");
                manager
                    .write_server_log(
                        &server.name,
                        &manager.resolved_server_command(&server.transport),
                        status,
                        "not_started",
                        0,
                        reason,
                    )
                    .await;
            }
        }
        if !skip_auto {
            let auto_ids: Vec<String> = manager
                .servers
                .read()
                .await
                .values()
                .filter(|s| should_auto_connect(s.enabled, s.auto_start, mcp_config.auto_connect))
                .map(|s| s.id.clone())
                .collect();
            let connections: Vec<_> = auto_ids
                .into_iter()
                .map(|id| {
                    let mgr = manager.clone();
                    tokio::spawn(async move { (id.clone(), mgr.connect_server(&id).await) })
                })
                .collect();
            for connection in connections {
                match connection.await {
                    Ok((_id, Ok(_))) => {}
                    Ok((id, Err(error))) => {
                        tracing::error!(server_id = %id, %error, "Failed to auto-connect MCP server");
                    }
                    Err(error) => {
                        tracing::error!(%error, "MCP auto-connect task failed");
                    }
                }
            }
        }

        Ok(manager)
    }

    fn resolve_home_dir() -> PathBuf {
        if let Some(override_dir) = std::env::var_os("SUPERGRAVITY_HOME_DIR") {
            if !override_dir.is_empty() {
                return PathBuf::from(override_dir);
            }
        }
        directories::BaseDirs::new()
            .map(|b| b.home_dir().to_path_buf())
            .unwrap_or_else(|| {
                PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".to_string()))
            })
    }

    fn user_mcp_config_path(&self) -> PathBuf {
        self.home_dir
            .join(".supergravity")
            .join("mcp_config.json")
    }

    fn parse_mcp_server_entry(
        name: &str,
        def: &serde_json::Value,
        allow_explicit_id: bool,
    ) -> Option<MCPServer> {
        let transport = if let Some(url) = def.get("url").and_then(|v| v.as_str()) {
            let headers = def
                .get("headers")
                .and_then(|h| serde_json::from_value::<HashMap<String, String>>(h.clone()).ok());
            MCPTransportConfig::SSE {
                url: url.to_string(),
                headers,
            }
        } else if let Some(cmd) = def.get("command").and_then(|v| v.as_str()) {
            let args = def
                .get("args")
                .and_then(|a| a.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            let env = def
                .get("env")
                .and_then(|e| serde_json::from_value::<HashMap<String, String>>(e.clone()).ok());
            let cwd = def
                .get("cwd")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            MCPTransportConfig::Stdio {
                command: cmd.to_string(),
                args,
                env,
                cwd,
            }
        } else {
            return None;
        };

        let id = if allow_explicit_id {
            def.get("id")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| format!("discovered::{name}"))
        } else {
            format!("discovered::{name}")
        };
        let enabled = !def
            .get("disabled")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let auto_start = def
            .get("autoStart")
            .or_else(|| def.get("auto_start"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        Some(MCPServer {
            id,
            name: name.to_string(),
            transport,
            enabled,
            auto_start,
            status: MCPServerStatus::Disconnected,
            tools: vec![],
        })
    }

    fn serialize_mcp_server_entry(server: &MCPServer) -> serde_json::Value {
        let mut obj = serde_json::Map::new();
        obj.insert("id".to_string(), serde_json::Value::String(server.id.clone()));
        match &server.transport {
            MCPTransportConfig::Stdio {
                command,
                args,
                env,
                cwd,
            } => {
                obj.insert(
                    "command".to_string(),
                    serde_json::Value::String(command.clone()),
                );
                obj.insert(
                    "args".to_string(),
                    serde_json::Value::Array(
                        args.iter()
                            .map(|a| serde_json::Value::String(a.clone()))
                            .collect(),
                    ),
                );
                if let Some(env_map) = env.as_ref().filter(|m| !m.is_empty()) {
                    if let Ok(val) = serde_json::to_value(env_map) {
                        obj.insert("env".to_string(), val);
                    }
                }
                if let Some(cwd_str) = cwd.as_deref().filter(|s| !s.trim().is_empty()) {
                    obj.insert(
                        "cwd".to_string(),
                        serde_json::Value::String(cwd_str.to_string()),
                    );
                }
            }
            MCPTransportConfig::SSE { url, headers } => {
                obj.insert("url".to_string(), serde_json::Value::String(url.clone()));
                if let Some(hdr_map) = headers.as_ref().filter(|m| !m.is_empty()) {
                    if let Ok(val) = serde_json::to_value(hdr_map) {
                        obj.insert("headers".to_string(), val);
                    }
                }
            }
        }
        obj.insert("disabled".to_string(), serde_json::Value::Bool(!server.enabled));
        obj.insert(
            "autoStart".to_string(),
            serde_json::Value::Bool(server.auto_start),
        );
        serde_json::Value::Object(obj)
    }

    async fn read_user_mcp_doc(&self) -> serde_json::Value {
        let path = self.user_mcp_config_path();
        if let Ok(content) = tokio::fs::read_to_string(&path).await {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&content) {
                if val.is_object() {
                    return val;
                }
            }
        }
        serde_json::json!({ "mcpServers": {} })
    }

    async fn write_user_mcp_doc(&self, doc: &serde_json::Value) -> Result<()> {
        let path = self.user_mcp_config_path();
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let pretty = serde_json::to_string_pretty(doc)?;
        crate::fs::write_atomic(&path, pretty.as_bytes(), true).await
    }

    fn string_set_field(doc: &serde_json::Value, key: &str) -> std::collections::HashSet<String> {
        doc.get(key)
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn set_string_array_field(
        root: &mut serde_json::Map<String, serde_json::Value>,
        key: &str,
        values: &std::collections::HashSet<String>,
    ) {
        if values.is_empty() {
            root.remove(key);
        } else {
            let mut sorted: Vec<String> = values.iter().cloned().collect();
            sorted.sort();
            root.insert(
                key.to_string(),
                serde_json::Value::Array(
                    sorted.into_iter().map(serde_json::Value::String).collect(),
                ),
            );
        }
    }

    async fn upsert_server_in_user_config(&self, server: &MCPServer) -> Result<()> {
        let _guard = self.user_config_lock.lock().await;
        let mut doc = self.read_user_mcp_doc().await;
        let mut removed = Self::string_set_field(&doc, "removedServers");
        let mut disabled = Self::string_set_field(&doc, "disabledServers");
        removed.remove(&server.id);
        disabled.remove(&server.id);

        let root = doc
            .as_object_mut()
            .ok_or_else(|| anyhow::anyhow!("Invalid mcp_config.json root"))?;
        let servers_key = if root.contains_key("mcpServers") || !root.contains_key("servers") {
            "mcpServers"
        } else {
            "servers"
        };
        if !root
            .get(servers_key)
            .is_some_and(serde_json::Value::is_object)
        {
            root.insert(
                servers_key.to_string(),
                serde_json::Value::Object(serde_json::Map::new()),
            );
        }
        if let Some(map) = root.get_mut(servers_key).and_then(|v| v.as_object_mut()) {
            let stale_keys: Vec<String> = map
                .iter()
                .filter(|(k, v)| {
                    v.get("id").and_then(|id| id.as_str()) == Some(server.id.as_str())
                        || format!("discovered::{k}") == server.id
                })
                .map(|(k, _)| k.clone())
                .collect();
            for stale in stale_keys {
                if stale != server.name {
                    map.remove(&stale);
                }
            }
            map.insert(server.name.clone(), Self::serialize_mcp_server_entry(server));
        }

        Self::set_string_array_field(root, "removedServers", &removed);
        Self::set_string_array_field(root, "disabledServers", &disabled);
        self.write_user_mcp_doc(&doc).await
    }

    async fn persist_server_enabled_state(&self, server: &MCPServer, enabled: bool) -> Result<()> {
        let _guard = self.user_config_lock.lock().await;
        let mut doc = self.read_user_mcp_doc().await;
        let mut disabled = Self::string_set_field(&doc, "disabledServers");
        let root = doc
            .as_object_mut()
            .ok_or_else(|| anyhow::anyhow!("Invalid mcp_config.json root"))?;

        let mut updated_entry = false;
        for map_key in ["mcpServers", "servers"] {
            if let Some(map) = root.get_mut(map_key).and_then(|v| v.as_object_mut()) {
                for (k, entry) in map.iter_mut() {
                    let matches_id = entry
                        .get("id")
                        .and_then(|v| v.as_str())
                        .is_some_and(|v| v == server.id)
                        || format!("discovered::{k}") == server.id;
                    if matches_id {
                        if let Some(obj) = entry.as_object_mut() {
                            obj.insert("disabled".to_string(), serde_json::Value::Bool(!enabled));
                            updated_entry = true;
                        }
                    }
                }
            }
        }

        if updated_entry {
            disabled.remove(&server.id);
        } else if enabled {
            disabled.remove(&server.id);
        } else {
            disabled.insert(server.id.clone());
        }
        Self::set_string_array_field(root, "disabledServers", &disabled);
        self.write_user_mcp_doc(&doc).await
    }

    async fn remove_server_from_user_config(&self, id: &str) -> Result<()> {
        let _guard = self.user_config_lock.lock().await;
        let mut doc = self.read_user_mcp_doc().await;
        let mut removed = Self::string_set_field(&doc, "removedServers");
        let mut disabled = Self::string_set_field(&doc, "disabledServers");
        disabled.remove(id);

        let root = doc
            .as_object_mut()
            .ok_or_else(|| anyhow::anyhow!("Invalid mcp_config.json root"))?;

        let mut removed_from_user_map = false;
        for map_key in ["mcpServers", "servers"] {
            if let Some(map) = root.get_mut(map_key).and_then(|v| v.as_object_mut()) {
                let matching_keys: Vec<String> = map
                    .iter()
                    .filter(|(k, v)| {
                        v.get("id").and_then(|iv| iv.as_str()) == Some(id)
                            || format!("discovered::{k}") == id
                    })
                    .map(|(k, _)| k.clone())
                    .collect();
                for k in matching_keys {
                    map.remove(&k);
                    removed_from_user_map = true;
                }
            }
        }

        // If removing an externally discovered server (~/.mcp.json or plugin .mcp.json),
        // record it in removedServers so discovery does not resurrect it on restart/update.
        if !removed_from_user_map && id.starts_with("discovered::") {
            removed.insert(id.to_string());
        }

        Self::set_string_array_field(root, "removedServers", &removed);
        Self::set_string_array_field(root, "disabledServers", &disabled);
        self.write_user_mcp_doc(&doc).await
    }

    async fn apply_loaded_server(&self, incoming: MCPServer, is_reload: bool) {
        if is_reload {
            let stale_connection = {
                let servers = self.servers.read().await;
                matches!(
                    servers.get(&incoming.id),
                    Some(existing)
                        if format!("{:?}", existing.transport) != format!("{:?}", incoming.transport)
                            && !matches!(existing.status, MCPServerStatus::Disconnected)
                )
            };
            if stale_connection {
                let _ = self.disconnect_server_internal(&incoming.id, false).await;
            }
        }

        let mut servers = self.servers.write().await;
        match servers.get_mut(&incoming.id) {
            Some(existing) => {
                existing.name = incoming.name;
                existing.transport = incoming.transport;
                existing.enabled = incoming.enabled;
                existing.auto_start = incoming.auto_start;
            }
            None => {
                servers.insert(incoming.id.clone(), incoming);
            }
        }
    }

    async fn load_servers_from_disk(
        &self,
        mcp_config: &crate::config::MCPConfig,
        is_reload: bool,
    ) {
        // 1. User-owned ~/.supergravity/mcp_config.json (authoritative user data,
        //    untouched by app updates or config.toml saves).
        let user_doc = {
            let _guard = self.user_config_lock.lock().await;
            self.read_user_mcp_doc().await
        };
        let removed_ids = Self::string_set_field(&user_doc, "removedServers");
        let disabled_ids = Self::string_set_field(&user_doc, "disabledServers");

        let mut user_server_ids = std::collections::HashSet::new();
        let mut user_server_names = std::collections::HashSet::new();
        if let Some(map) = user_doc
            .get("mcpServers")
            .or_else(|| user_doc.get("servers"))
            .and_then(|v| v.as_object())
        {
            for (name, def) in map {
                if let Some(mut server) = Self::parse_mcp_server_entry(name, def, true) {
                    if disabled_ids.contains(&server.id) {
                        server.enabled = false;
                    }
                    user_server_ids.insert(server.id.clone());
                    user_server_names.insert(server.name.clone());
                    self.apply_loaded_server(server, is_reload).await;
                }
            }
        }

        // 2. Legacy servers stored in AppConfig (config.toml): load and migrate into
        //    ~/.supergravity/mcp_config.json so existing users keep their servers
        //    across future updates and settings saves.
        let mut legacy_to_migrate = Vec::new();
        for server_config in &mcp_config.servers {
            if removed_ids.contains(&server_config.id)
                || user_server_ids.contains(&server_config.id)
                || user_server_names.contains(&server_config.name)
            {
                continue;
            }
            let server = MCPServer {
                id: server_config.id.clone(),
                name: server_config.name.clone(),
                transport: server_config.transport.clone(),
                enabled: server_config.enabled && !disabled_ids.contains(&server_config.id),
                auto_start: server_config.auto_start,
                status: MCPServerStatus::Disconnected,
                tools: vec![],
            };
            user_server_ids.insert(server.id.clone());
            user_server_names.insert(server.name.clone());
            legacy_to_migrate.push(server.clone());
            self.apply_loaded_server(server, is_reload).await;
        }
        for legacy in legacy_to_migrate {
            if let Err(err) = self.upsert_server_in_user_config(&legacy).await {
                tracing::warn!(
                    server_id = %legacy.id,
                    %err,
                    "Failed to migrate legacy config.toml MCP server into ~/.supergravity/mcp_config.json"
                );
            }
        }

        // 3. External discovery (~/.supergravity/plugins/*/.mcp.json and ~/.mcp.json).
        self.discover_external_mcp_configs(&removed_ids, &disabled_ids)
            .await;
    }

    async fn discover_external_mcp_configs(
        &self,
        removed_ids: &std::collections::HashSet<String>,
        disabled_ids: &std::collections::HashSet<String>,
    ) {
        let home = &self.home_dir;
        let mut config_files = Vec::new();

        // ~/.supergravity/plugins/*/.mcp.json
        let plugin_glob = home
            .join(".supergravity")
            .join("plugins")
            .join("*")
            .join(".mcp.json");
        if let Ok(paths) = glob::glob(&plugin_glob.to_string_lossy()) {
            for p in paths.flatten() {
                if p.is_file() {
                    config_files.push(p);
                }
            }
        }

        // External user MCP config file (~/.mcp.json)
        let ext_mcp = home.join(".mcp.json");
        if ext_mcp.is_file() {
            config_files.push(ext_mcp);
        }

        for path in config_files {
            if let Ok(content) = tokio::fs::read_to_string(&path).await {
                if let Ok(json) = serde_json::from_str::<serde_json::Value>(&content) {
                    let mcp_servers = json
                        .get("mcpServers")
                        .or_else(|| json.get("servers"))
                        .and_then(|v| v.as_object());

                    if let Some(map) = mcp_servers {
                        for (name, def) in map {
                            let Some(mut server) = Self::parse_mcp_server_entry(name, def, false)
                            else {
                                continue;
                            };
                            if removed_ids.contains(&server.id) {
                                continue;
                            }
                            if disabled_ids.contains(&server.id) {
                                server.enabled = false;
                            }
                            let mut servers = self.servers.write().await;
                            let already_present = servers.contains_key(&server.id)
                                || servers.values().any(|s| s.name == server.name);
                            if !already_present {
                                servers.insert(server.id.clone(), server);
                            }
                        }
                    }
                }
            }
        }
    }

    pub async fn list_servers(&self) -> Vec<MCPServer> {
        self.servers.read().await.values().cloned().collect()
    }

    /// Re-scan ~/.supergravity/mcp_config.json, legacy AppConfig, and external
    /// MCP config files (~/.mcp.json, ~/.supergravity/plugins/*/.mcp.json)
    /// without restarting the app.
    pub async fn reload_servers(self: &Arc<Self>) -> Result<Vec<MCPServer>> {
        let mcp_config = self.config.get_mcp_config().await;
        self.load_servers_from_disk(&mcp_config, true).await;

        let skip_auto = std::env::var("SUPERGRAVITY_OFFLINE_NO_DISCOVER")
            .map(|v| v.trim() == "1" || v.trim().eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        if !skip_auto {
            let auto_ids: Vec<String> = self
                .servers
                .read()
                .await
                .values()
                .filter(|s| {
                    should_auto_connect(s.enabled, s.auto_start, mcp_config.auto_connect)
                        && s.status == MCPServerStatus::Disconnected
                })
                .map(|s| s.id.clone())
                .collect();
            let connections: Vec<_> = auto_ids
                .into_iter()
                .map(|id| {
                    let mgr = self.clone();
                    tokio::spawn(async move { (id.clone(), mgr.connect_server(&id).await) })
                })
                .collect();
            for connection in connections {
                match connection.await {
                    Ok((_id, Ok(_))) => {}
                    Ok((id, Err(error))) => {
                        tracing::error!(server_id = %id, %error, "Failed to auto-connect MCP server");
                    }
                    Err(error) => {
                        tracing::error!(%error, "MCP auto-connect task failed");
                    }
                }
            }
        }

        Ok(self.list_servers().await)
    }

    pub async fn get_server(&self, id: &str) -> Option<MCPServer> {
        self.servers.read().await.get(id).cloned()
    }

    pub async fn add_server(&self, mut config: MCPServerConfig) -> Result<MCPServer> {
        if config.id.trim().is_empty() {
            config.id = uuid::Uuid::new_v4().to_string();
        }
        let server = MCPServer {
            id: config.id.clone(),
            name: config.name.clone(),
            transport: config.transport.clone(),
            enabled: config.enabled,
            auto_start: config.auto_start,
            status: MCPServerStatus::Disconnected,
            tools: vec![],
        };

        self.servers.write().await.insert(config.id.clone(), server.clone());
        self.upsert_server_in_user_config(&server).await?;

        Ok(server)
    }

    pub async fn remove_server(&self, id: &str) -> Result<()> {
        let _ = self.disconnect_server_internal(id, false).await;
        self.servers.write().await.remove(id);
        self.remove_server_from_user_config(id).await?;
        let _ = self.remove_server_from_config(id).await;
        Ok(())
    }

    pub async fn connect_server(self: &Arc<Self>, id: &str) -> Result<MCPServer> {
        let connect_lock = {
            let mut locks = self.connect_locks.lock().await;
            locks
                .entry(id.to_string())
                .or_insert_with(|| Arc::new(Mutex::new(())))
                .clone()
        };
        let _connect_guard = connect_lock.lock().await;

        let mut server = {
            let servers = self.servers.read().await;
            servers
                .get(id)
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("MCP server not found: {}", id))?
        };
        if !server.enabled {
            server.enabled = true;
            if let Err(err) = self.persist_server_enabled_state(&server, true).await {
                tracing::warn!(server_id = %id, %err, "Failed to persist MCP enabled state");
            }
        }

        server.status = MCPServerStatus::Connecting;
        self.servers.write().await.insert(id.to_string(), server.clone());

        if let Some(in_proc) = self.in_process_servers.read().await.get(id).cloned() {
            server.status = MCPServerStatus::Connected;
            server.tools = in_proc.tools();
            self.connections
                .write()
                .await
                .insert(id.to_string(), ActiveTransport::InProcess(in_proc));
            self.servers.write().await.insert(id.to_string(), server.clone());
            return Ok(server);
        }

        let resolved_command = self.resolved_server_command(&server.transport);
        let result = match &server.transport {
            MCPTransportConfig::Stdio { command, args, env, cwd } => {
                self.connect_stdio(id, command, args, env.as_ref(), cwd.as_deref()).await
            }
            MCPTransportConfig::SSE { url, headers } => {
                self.connect_sse(id, url, headers.as_ref()).await
            }
        };

        let mut stdio_monitor = None;
        let mut exit_status = "unknown";
        let mut error_message = None;
        match result {
            Ok((transport, tools)) => {
                if let ActiveTransport::Stdio(connection) = &transport {
                    stdio_monitor = Some(connection.clone());
                    exit_status = "running";
                } else {
                    exit_status = "not_applicable";
                }
                self.connections.write().await.insert(id.to_string(), transport);
                server.status = MCPServerStatus::Connected;
                server.tools = tools;
            }
            Err(e) => {
                let message = e.to_string();
                if message.contains("command is empty")
                    || message.contains("Failed to spawn MCP server")
                {
                    exit_status = "not_started";
                }
                tracing::error!(
                    target: "supergravity::mcp",
                    server_name = %server.name,
                    resolved_command = %resolved_command,
                    %message,
                    "MCP server connection failed"
                );
                error_message = Some(message.clone());
                server.status = MCPServerStatus::Error(message);
            }
        }

        self.servers.write().await.insert(id.to_string(), server.clone());
        let status = if matches!(&server.status, MCPServerStatus::Connected) {
            "connected"
        } else {
            "error"
        };
        let tool_count = server.tools.len();
        self.write_server_log(
            &server.name,
            &resolved_command,
            status,
            exit_status,
            tool_count,
            error_message.as_deref(),
        )
        .await;

        if let Some(connection) = stdio_monitor {
            self.monitor_stdio_process(
                id.to_string(),
                server.name.clone(),
                resolved_command,
                connection,
                tool_count,
            );
        }

        Ok(server)
    }

    pub async fn disconnect_server(&self, id: &str) -> Result<MCPServer> {
        self.disconnect_server_internal(id, true).await
    }

    async fn disconnect_server_internal(&self, id: &str, persist_disabled: bool) -> Result<MCPServer> {
        if let Some(conn) = self.connections.write().await.remove(id) {
            match conn {
                ActiveTransport::Stdio(stdio) => {
                    stdio.closing.store(true, Ordering::SeqCst);
                    let mut child = stdio.child.lock().await;
                    let _ = child.kill().await;
                }
                ActiveTransport::Sse(sse) => {
                    // Aborting the reader drops the stream and closes the TCP connection.
                    if let Some(handle) = sse.reader.lock().await.take() {
                        handle.abort();
                    }
                }
                ActiveTransport::InProcess(_) => {}
            }
        }

        let mut server = {
            let servers = self.servers.read().await;
            servers
                .get(id)
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("MCP server not found: {}", id))?
        };

        server.status = MCPServerStatus::Disconnected;
        server.tools = vec![];
        if persist_disabled {
            server.enabled = false;
            if let Err(err) = self.persist_server_enabled_state(&server, false).await {
                tracing::warn!(server_id = %id, %err, "Failed to persist MCP disabled state");
            }
        }
        self.servers.write().await.insert(id.to_string(), server.clone());
        Ok(server)
    }

    pub async fn register_in_process_server(&self, server: Arc<dyn InProcessMcpServer>) {
        let id = server.server_id().to_string();
        let name = server.server_name().to_string();
        let tools = server.tools();
        self.in_process_servers
            .write()
            .await
            .insert(id.clone(), server.clone());
        self.connections
            .write()
            .await
            .insert(id.clone(), ActiveTransport::InProcess(server));
        self.servers.write().await.insert(
            id.clone(),
            MCPServer {
                id,
                name,
                transport: MCPTransportConfig::Stdio {
                    command: "builtin://in-process".to_string(),
                    args: vec![],
                    env: None,
                    cwd: None,
                },
                enabled: true,
                auto_start: true,
                status: MCPServerStatus::Connected,
                tools,
            },
        );
    }

    pub async fn list_tools(&self, server_id: Option<&str>) -> Vec<MCPTool> {
        let servers = self.servers.read().await;
        match server_id {
            Some(id) => servers.get(id).map(|s| s.tools.clone()).unwrap_or_default(),
            None => servers.values().flat_map(|s| s.tools.clone()).collect(),
        }
    }

    pub async fn call_tool(&self, request: MCPToolCallRequest) -> Result<MCPToolCallResponse> {
        self.call_tool_with_context(request, None).await
    }

    pub async fn call_tool_with_context(
        &self,
        request: MCPToolCallRequest,
        conversation_id: Option<&str>,
    ) -> Result<MCPToolCallResponse> {
        let conn_opt = {
            let conns = self.connections.read().await;
            match conns.get(&request.server_id) {
                Some(ActiveTransport::Stdio(s)) => Some(ActiveTransport::Stdio(s.clone())),
                Some(ActiveTransport::Sse(s)) => Some(ActiveTransport::Sse(s.clone())),
                Some(ActiveTransport::InProcess(s)) => Some(ActiveTransport::InProcess(s.clone())),
                None => None,
            }
        };

        let Some(conn) = conn_opt else {
            return Ok(MCPToolCallResponse {
                success: false,
                result: None,
                error: Some(format!("MCP server not connected: {}", request.server_id)),
            });
        };

        if let ActiveTransport::InProcess(server) = conn {
            return match server
                .call_tool(&request.tool_name, request.arguments, conversation_id)
                .await
            {
                Ok(resp) => Ok(resp),
                Err(e) => Ok(MCPToolCallResponse {
                    success: false,
                    result: None,
                    error: Some(e.to_string()),
                }),
            };
        }

        let params = serde_json::json!({
            "name": request.tool_name,
            "arguments": request.arguments
        });

        let rpc_res = match conn {
            ActiveTransport::Stdio(stdio) => Self::stdio_request(&stdio, "tools/call", params).await,
            ActiveTransport::Sse(sse) => Self::sse_request(&sse, "tools/call", params).await,
            ActiveTransport::InProcess(_) => unreachable!(),
        };

        match rpc_res {
            Ok(val) => {
                if let Some(err) = val.get("error") {
                    Ok(MCPToolCallResponse {
                        success: false,
                        result: None,
                        error: Some(err.to_string()),
                    })
                } else {
                    Ok(MCPToolCallResponse {
                        success: true,
                        result: val.get("result").cloned().or(Some(val)),
                        error: None,
                    })
                }
            }
            Err(e) => Ok(MCPToolCallResponse {
                success: false,
                result: None,
                error: Some(e.to_string()),
            }),
        }
    }

    async fn connect_stdio(
        &self,
        server_id: &str,
        command: &str,
        args: &[String],
        env: Option<&HashMap<String, String>>,
        cwd: Option<&str>,
    ) -> Result<(ActiveTransport, Vec<MCPTool>)> {
        if command.trim().is_empty() {
            anyhow::bail!("MCP stdio server command is empty");
        }

        let child_path = default_stdio_path(env);
        let executable = resolve_stdio_command(command, &child_path, cwd)
            .unwrap_or_else(|| PathBuf::from(command));
        let mut cmd = Command::new(&executable);
        cmd.args(args)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true);

        if let Some(envs) = env {
            for (k, v) in envs {
                cmd.env(k, v);
            }
        }
        cmd.env("PATH", &child_path);
        if let Some(dir) = cwd {
            cmd.current_dir(dir);
        }

        let mut child = cmd.spawn().map_err(|error| {
            anyhow::anyhow!(
                "Failed to spawn MCP server '{}' using '{}': {}",
                server_id,
                executable.display(),
                error
            )
        })?;
        let stdin = child.stdin.take().ok_or_else(|| anyhow::anyhow!("Failed to open stdin"))?;
        let stdout = child.stdout.take().ok_or_else(|| anyhow::anyhow!("Failed to open stdout"))?;

        let pending: Arc<Mutex<HashMap<u64, oneshot::Sender<serde_json::Value>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let pending_clone = pending.clone();

        tokio::spawn(async move {
            let mut reader = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&line) {
                    if let Some(id) = val.get("id").and_then(|v| v.as_u64()) {
                        if let Some(tx) = pending_clone.lock().await.remove(&id) {
                            let _ = tx.send(val);
                        }
                    }
                }
            }
            // EOF / child exit: drop all pending senders so waiting callers fail immediately
            pending_clone.lock().await.clear();
        });

        let conn = Arc::new(StdioConnection {
            child: Mutex::new(child),
            stdin: Mutex::new(stdin),
            pending,
            next_id: AtomicU64::new(1),
            closing: AtomicBool::new(false),
        });

        // Initialize MCP session
        let init_params = serde_json::json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "Supergravity", "version": env!("CARGO_PKG_VERSION") }
        });
        Self::stdio_request(&conn, "initialize", init_params).await?;
        Self::stdio_notify(&conn, "notifications/initialized", serde_json::json!({})).await?;

        let tools_resp = Self::stdio_request(&conn, "tools/list", serde_json::json!({})).await?;
        let tools = Self::parse_tools(server_id, &tools_resp);

        Ok((ActiveTransport::Stdio(conn), tools))
    }

    async fn stdio_notify(conn: &StdioConnection, method: &str, params: serde_json::Value) -> Result<()> {
        let msg = serde_json::json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params
        });
        let mut line = serde_json::to_string(&msg)?;
        line.push('\n');
        let mut stdin = conn.stdin.lock().await;
        stdin.write_all(line.as_bytes()).await?;
        stdin.flush().await?;
        Ok(())
    }

    async fn stdio_request(
        conn: &StdioConnection,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value> {
        let id = conn.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        conn.pending.lock().await.insert(id, tx);

        let msg = serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        });
        let mut line = serde_json::to_string(&msg)?;
        line.push('\n');
        {
            let mut stdin = conn.stdin.lock().await;
            if let Err(err) = stdin.write_all(line.as_bytes()).await {
                conn.pending.lock().await.remove(&id);
                return Err(err.into());
            }
            if let Err(err) = stdin.flush().await {
                conn.pending.lock().await.remove(&id);
                return Err(err.into());
            }
        }

        let resp = match tokio::time::timeout(
            std::time::Duration::from_secs(request_timeout_secs(method)),
            rx,
        )
        .await
        {
            Ok(Ok(val)) => val,
            Ok(Err(err)) => {
                conn.pending.lock().await.remove(&id);
                return Err(err.into());
            }
            Err(_) => {
                conn.pending.lock().await.remove(&id);
                return Err(anyhow::anyhow!("MCP stdio request timed out: {}", method));
            }
        };
        Ok(resp)
    }

    async fn connect_sse(
        &self,
        server_id: &str,
        url: &str,
        headers: Option<&HashMap<String, String>>,
    ) -> Result<(ActiveTransport, Vec<MCPTool>)> {
        let client = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(5))
            .timeout(std::time::Duration::from_secs(MCP_TOOL_CALL_TIMEOUT_SECS))
            .build()?;
        // Dedicated client for the long-lived SSE stream: no total request
        // timeout, otherwise reqwest terminates the stream after 15 seconds.
        let stream_client = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(5))
            .build()?;

        let hdrs = headers.cloned().unwrap_or_default();
        let pending: Arc<Mutex<HashMap<u64, oneshot::Sender<serde_json::Value>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let mut sse_reader = None;

        // Probe GET on `url` to see if the server provides an MCP SSE `event: endpoint` stream
        let mut resolved_post_url = url.to_string();
        let mut get_req = stream_client.get(url).header("Accept", "text/event-stream");
        for (k, v) in &hdrs {
            get_req = get_req.header(k.as_str(), v.as_str());
        }
        if let Ok(Ok(resp)) = tokio::time::timeout(std::time::Duration::from_secs(2), get_req.send()).await {
            let ct = resp
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_lowercase();
            if resp.status().is_success() && ct.contains("text/event-stream") {
                use futures_util::StreamExt;
                let mut stream = resp.bytes_stream();
                let (ep_tx, ep_rx) = oneshot::channel::<String>();
                let mut ep_tx_opt = Some(ep_tx);
                let pending_clone = pending.clone();
                let base_url = url.to_string();

                sse_reader = Some(tokio::spawn(async move {
                    const MAX_SSE_BUFFER_BYTES: usize = 4 * 1024 * 1024;
                    let mut buf = String::new();
                    let mut current_event = String::new();
                    while let Some(Ok(chunk)) = stream.next().await {
                        if buf.len().saturating_add(chunk.len()) > MAX_SSE_BUFFER_BYTES {
                            tracing::warn!(
                                "MCP SSE buffer exceeded {} bytes without delimiter; closing stream",
                                MAX_SSE_BUFFER_BYTES
                            );
                            break;
                        }
                        buf.push_str(&String::from_utf8_lossy(&chunk));
                        while let Some(pos) = buf.find('\n') {
                            let line = buf[..pos].trim_end_matches('\r').to_string();
                            buf.drain(..=pos);
                            if line.is_empty() {
                                current_event.clear();
                                continue;
                            }
                            if let Some(ev) = line.strip_prefix("event:") {
                                current_event = ev.trim().to_string();
                            } else if let Some(data) = line.strip_prefix("data:") {
                                let data = data.trim();
                                if current_event == "endpoint" || (ep_tx_opt.is_some() && !data.starts_with('{')) {
                                    if let Some(tx) = ep_tx_opt.take() {
                                        let endpoint_url = if data.starts_with("http://") || data.starts_with("https://") {
                                            data.to_string()
                                        } else if let Ok(parsed_base) = url::Url::parse(&base_url) {
                                            parsed_base.join(data).map(|u| u.to_string()).unwrap_or_else(|_| data.to_string())
                                        } else {
                                            data.to_string()
                                        };
                                        // Only accept an endpoint on the same origin as the SSE stream URL:
                                        // same scheme, host, and port. Anything else is a server-directed
                                        // SSRF from the user's machine.
                                        if let (Ok(base), Ok(endpoint)) =
                                            (url::Url::parse(&base_url), url::Url::parse(&endpoint_url))
                                        {
                                            if base.scheme() != endpoint.scheme()
                                                || base.host_str() != endpoint.host_str()
                                                || base.port_or_known_default()
                                                    != endpoint.port_or_known_default()
                                            {
                                                let _ = tx.send(format!(
                                                    "Blocked: MCP SSE endpoint '{endpoint_url}' is not same-origin with '{base_url}'"
                                                ));
                                                continue;
                                            }
                                        }
                                        let _ = tx.send(endpoint_url);
                                    }
                                } else if let Ok(val) = serde_json::from_str::<serde_json::Value>(data) {
                                    if let Some(id) = val.get("id").and_then(|v| v.as_u64()) {
                                        if let Some(tx) = pending_clone.lock().await.remove(&id) {
                                            let _ = tx.send(val);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    pending_clone.lock().await.clear();
                }));

                if let Ok(Ok(ep)) = tokio::time::timeout(std::time::Duration::from_secs(2), ep_rx).await {
                    resolved_post_url = ep;
                }
            }
        }

        let conn = Arc::new(SseConnection {
            client,
            post_url: resolved_post_url,
            headers: hdrs,
            pending,
            next_id: AtomicU64::new(1),
            reader: Mutex::new(None),
        });
        if let Some(handle) = sse_reader {
            *conn.reader.lock().await = Some(handle);
        }

        let init_params = serde_json::json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "Supergravity", "version": env!("CARGO_PKG_VERSION") }
        });
        if let Err(err) = Self::sse_request(&conn, "initialize", init_params).await {
            if let Some(handle) = conn.reader.lock().await.take() {
                handle.abort();
            }
            return Err(err);
        }
        let tools_resp = match Self::sse_request(&conn, "tools/list", serde_json::json!({})).await {
            Ok(resp) => resp,
            Err(err) => {
                if let Some(handle) = conn.reader.lock().await.take() {
                    handle.abort();
                }
                return Err(err);
            }
        };
        let tools = Self::parse_tools(server_id, &tools_resp);

        Ok((ActiveTransport::Sse(conn), tools))
    }

    async fn sse_request(
        conn: &SseConnection,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value> {
        let id = conn.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        conn.pending.lock().await.insert(id, tx);

        let msg = serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        });

        let mut req = conn.client.post(&conn.post_url).json(&msg);
        for (k, v) in &conn.headers {
            req = req.header(k.as_str(), v.as_str());
        }
        let resp = match req.send().await {
            Ok(r) => r,
            Err(e) => {
                conn.pending.lock().await.remove(&id);
                return Err(e.into());
            }
        };
        let status = resp.status();
        if !status.is_success() {
            conn.pending.lock().await.remove(&id);
            return Err(anyhow::anyhow!("MCP SSE/HTTP error: {}", status));
        }

        let body_text = resp.text().await.unwrap_or_default();
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&body_text) {
            if val.get("jsonrpc").is_some() || val.get("result").is_some() || val.get("error").is_some() {
                conn.pending.lock().await.remove(&id);
                return Ok(val);
            }
        }

        // Wait for async response on the SSE stream (e.g. when POST returned 202 Accepted)
        let streamed_val = tokio::time::timeout(
            std::time::Duration::from_secs(request_timeout_secs(method)),
            rx,
        )
            .await
            .map_err(|_| anyhow::anyhow!("MCP SSE response timed out for {}", method))??;
        Ok(streamed_val)
    }

    fn resolved_server_command(&self, transport: &MCPTransportConfig) -> String {
        match transport {
            MCPTransportConfig::Stdio {
                command,
                env,
                cwd,
                ..
            } => {
                if command.trim().is_empty() {
                    return "(empty)".to_string();
                }
                let path = default_stdio_path(env.as_ref());
                resolve_stdio_command(command, &path, cwd.as_deref())
                    .unwrap_or_else(|| PathBuf::from(command))
                    .to_string_lossy()
                    .into_owned()
            }
            MCPTransportConfig::SSE { url, .. } => url.clone(),
        }
    }

    async fn write_server_log(
        &self,
        name: &str,
        resolved_command: &str,
        status: &str,
        exit_status: &str,
        tool_count: usize,
        error: Option<&str>,
    ) {
        let error = error
            .map(|message| format!(" error={message:?}"))
            .unwrap_or_default();
        let line = format!(
            "{} name={name:?} resolved_command={resolved_command:?} status={status} exit_status={exit_status} tool_count={tool_count}{error}\n",
            chrono::Utc::now().to_rfc3339()
        );
        tracing::info!(
            target: "supergravity::mcp",
            server_name = name,
            resolved_command,
            status,
            exit_status,
            tool_count,
            error = ?error,
            "MCP server status"
        );

        let _guard = self.log_lock.lock().await;
        let write_result = async {
            if let Some(parent) = self.log_path.parent() {
                tokio::fs::create_dir_all(parent).await?;
            }
            if let Ok(meta) = tokio::fs::metadata(&self.log_path).await {
                if meta.len() > MCP_LOG_MAX_BYTES {
                    let rotated = self.log_path.with_extension("log.1");
                    let _ = tokio::fs::rename(&self.log_path, &rotated).await;
                }
            }
            let mut file = tokio::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.log_path)
                .await?;
            file.write_all(line.as_bytes()).await
        }
        .await;

        if let Err(error) = write_result {
            tracing::warn!(
                target: "supergravity::mcp",
                path = %self.log_path.display(),
                %error,
                "Failed to write MCP server log"
            );
        }
    }

    fn monitor_stdio_process(
        self: &Arc<Self>,
        server_id: String,
        server_name: String,
        resolved_command: String,
        connection: Arc<StdioConnection>,
        tool_count: usize,
    ) {
        let manager = Arc::downgrade(self);
        tokio::spawn(async move {
            loop {
                let wait_result = {
                    let mut child = connection.child.lock().await;
                    child.try_wait()
                };
                match wait_result {
                    Ok(Some(exit)) => {
                        let exit_status = exit
                            .code()
                            .map(|code| format!("code:{code}"))
                            .unwrap_or_else(|| "signal".to_string());
                        if connection.closing.load(Ordering::SeqCst) {
                            if let Some(manager) = manager.upgrade() {
                                manager
                                    .write_server_log(
                                        &server_name,
                                        &resolved_command,
                                        "disconnected",
                                        &exit_status,
                                        0,
                                        None,
                                    )
                                    .await;
                            }
                            break;
                        }

                        let error = format!("MCP server process exited with {exit_status}");
                        tracing::error!(
                            target: "supergravity::mcp",
                            server_name = %server_name,
                            resolved_command = %resolved_command,
                            exit_status = %exit_status,
                            tool_count,
                            "MCP server process exited unexpectedly"
                        );
                        if let Some(manager) = manager.upgrade() {
                            let mut servers = manager.servers.write().await;
                            if let Some(server) = servers.get_mut(&server_id) {
                                if server.status == MCPServerStatus::Connected {
                                    server.status = MCPServerStatus::Error(error.clone());
                                    server.tools.clear();
                                }
                            }
                            drop(servers);
                            manager.connections.write().await.remove(&server_id);
                            manager
                                .write_server_log(
                                    &server_name,
                                    &resolved_command,
                                    "error",
                                    &exit_status,
                                    tool_count,
                                    Some(&error),
                                )
                                .await;
                        }
                        break;
                    }
                    Ok(None) => tokio::time::sleep(std::time::Duration::from_secs(1)).await,
                    Err(error) => {
                        tracing::warn!(
                            target: "supergravity::mcp",
                            server_name = %server_name,
                            %error,
                            "Failed to check MCP server process status"
                        );
                        break;
                    }
                }
            }
        });
    }

    fn parse_tools(server_id: &str, resp: &serde_json::Value) -> Vec<MCPTool> {
        let mut out = Vec::new();
        if let Some(tools) = resp
            .get("result")
            .and_then(|r| r.get("tools"))
            .and_then(|t| t.as_array())
        {
            for t in tools {
                if let Some(name) = t.get("name").and_then(|v| v.as_str()) {
                    out.push(MCPTool {
                        name: name.to_string(),
                        description: t
                            .get("description")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        input_schema: t
                            .get("inputSchema")
                            .cloned()
                            .unwrap_or_else(|| serde_json::json!({"type": "object", "properties": {}})),
                        server_id: server_id.to_string(),
                    });
                }

            }
        }
        out
    }

    async fn remove_server_from_config(&self, id: &str) -> Result<()> {
        self.config
            .update(|c| {
                c.mcp.servers.retain(|s| s.id != id);
            })
            .await
    }
}

fn should_auto_connect(enabled: bool, auto_start: bool, auto_connect: bool) -> bool {
    enabled && (auto_connect || auto_start)
}

fn default_stdio_path(env: Option<&HashMap<String, String>>) -> std::ffi::OsString {
    let mut paths = Vec::new();
    if let Some(path) = env.and_then(|vars| vars.get("PATH")) {
        paths.extend(std::env::split_paths(path));
    }
    if let Some(path) = std::env::var_os("PATH") {
        paths.extend(std::env::split_paths(&path));
    }
    paths.extend(
        [
            "/opt/homebrew/bin",
            "/usr/local/bin",
            "/usr/bin",
            "/bin",
            "/usr/sbin",
            "/sbin",
        ]
        .into_iter()
        .map(PathBuf::from),
    );

    let mut seen = std::collections::HashSet::new();
    paths.retain(|path| seen.insert(path.clone()));
    match std::env::join_paths(paths) {
        Ok(path) => path,
        Err(error) => {
            tracing::warn!(%error, "Could not compose MCP child PATH; using inherited PATH");
            std::env::var_os("PATH").unwrap_or_default()
        }
    }
}

fn resolve_stdio_command(command: &str, path: &std::ffi::OsStr, cwd: Option<&str>) -> Option<PathBuf> {
    let requested = Path::new(command);
    if requested.is_absolute() || command.contains(std::path::MAIN_SEPARATOR) {
        let candidate = if requested.is_absolute() {
            requested.to_path_buf()
        } else {
            cwd.map(PathBuf::from)
                .unwrap_or_else(|| std::env::current_dir().unwrap_or_default())
                .join(requested)
        };
        return candidate
            .is_file()
            .then(|| candidate.canonicalize().unwrap_or(candidate));
    }

    for directory in std::env::split_paths(path) {
        let candidate = directory.join(requested);
        if candidate.is_file() {
            return Some(candidate.canonicalize().unwrap_or(candidate));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn global_auto_connect_starts_enabled_servers_and_server_flag_is_opt_in() {
        assert!(should_auto_connect(true, false, true));
        assert!(should_auto_connect(true, true, false));
        assert!(!should_auto_connect(false, true, true));
        assert!(!should_auto_connect(true, false, false));
    }

    #[test]
    fn tool_calls_get_longer_timeout_than_control_requests() {
        assert_eq!(request_timeout_secs("tools/call"), 120);
        assert_eq!(request_timeout_secs("initialize"), 15);
        assert_eq!(request_timeout_secs("ping"), 15);
    }

    #[test]
    fn child_path_keeps_configured_entries_and_includes_homebrew() {
        let env = HashMap::from([("PATH".to_string(), "/custom/bin".to_string())]);
        let path = default_stdio_path(Some(&env));
        let entries: Vec<_> = std::env::split_paths(&path).collect();
        assert_eq!(entries.first(), Some(&PathBuf::from("/custom/bin")));
        assert!(entries.contains(&PathBuf::from("/opt/homebrew/bin")));
    }

    #[tokio::test]
    async fn user_mcp_config_persists_across_restart_config_reset_and_disconnect() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("home");
        tokio::fs::create_dir_all(&home).await.unwrap();

        let cfg_path = tmp.path().join("config.toml");
        let config = crate::config::ConfigManager::new_with_path(&cfg_path)
            .await
            .unwrap();
        let mcp = MCPClientManager::new_with_home_offline(config.clone(), home.clone())
            .await
            .unwrap();

        mcp.add_server(MCPServerConfig {
            id: "mcp-chrome".to_string(),
            name: "chrome-devtools".to_string(),
            transport: MCPTransportConfig::Stdio {
                command: "npx".to_string(),
                args: vec!["-y".to_string(), "chrome-devtools-mcp@latest".to_string()],
                env: None,
                cwd: None,
            },
            enabled: true,
            auto_start: true,
        })
        .await
        .unwrap();

        let user_json_path = home.join(".supergravity").join("mcp_config.json");
        assert!(user_json_path.is_file(), "add_server must write ~/.supergravity/mcp_config.json");

        // Even if config.toml is wiped/reset (or overwritten by a stale save),
        // restarting MCPClientManager must still load the user's server intact.
        config.set(crate::config::AppConfig::default()).await.unwrap();
        let mcp_restarted = MCPClientManager::new_with_home_offline(config.clone(), home.clone())
            .await
            .unwrap();
        let loaded = mcp_restarted
            .get_server("mcp-chrome")
            .await
            .expect("server must survive restart and config.toml reset");
        assert_eq!(loaded.name, "chrome-devtools");
        assert!(loaded.enabled);
        assert!(loaded.auto_start);

        // Disconnecting persists disabled=true across the next restart.
        mcp_restarted.disconnect_server("mcp-chrome").await.unwrap();
        let mcp_after_disconnect = MCPClientManager::new_with_home_offline(config, home)
            .await
            .unwrap();
        let disabled_server = mcp_after_disconnect.get_server("mcp-chrome").await.unwrap();
        assert!(!disabled_server.enabled, "disconnect must persist disabled state");
    }

    #[tokio::test]
    async fn removing_external_mcp_server_persists_and_legacy_config_migrates() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("home");
        tokio::fs::create_dir_all(&home).await.unwrap();

        // External ~/.mcp.json server
        tokio::fs::write(
            home.join(".mcp.json"),
            serde_json::to_vec(&serde_json::json!({
                "mcpServers": {
                    "ext-server": {
                        "command": "echo",
                        "args": ["hello"]
                    }
                }
            }))
            .unwrap(),
        )
        .await
        .unwrap();

        // Legacy server stored in config.toml
        let cfg_path = tmp.path().join("config.toml");
        let config = crate::config::ConfigManager::new_with_path(&cfg_path)
            .await
            .unwrap();
        config
            .update(|c| {
                c.mcp.servers.push(MCPServerConfig {
                    id: "legacy-1".to_string(),
                    name: "legacy-jira".to_string(),
                    transport: MCPTransportConfig::SSE {
                        url: "http://127.0.0.1:9999/sse".to_string(),
                        headers: None,
                    },
                    enabled: true,
                    auto_start: true,
                });
            })
            .await
            .unwrap();

        let mcp = MCPClientManager::new_with_home_offline(config.clone(), home.clone())
            .await
            .unwrap();
        assert!(mcp.get_server("legacy-1").await.is_some());
        assert!(mcp.get_server("discovered::ext-server").await.is_some());

        // Remove external server, then clear config.toml and restart:
        // external server must stay removed while migrated legacy server survives.
        mcp.remove_server("discovered::ext-server").await.unwrap();
        config.set(crate::config::AppConfig::default()).await.unwrap();

        let mcp_restarted = MCPClientManager::new_with_home_offline(config, home)
            .await
            .unwrap();
        assert!(
            mcp_restarted.get_server("discovered::ext-server").await.is_none(),
            "removed external server must stay removed across restart"
        );
        assert!(
            mcp_restarted.get_server("legacy-1").await.is_some(),
            "legacy config.toml server must survive after migrating to mcp_config.json"
        );
    }
}
