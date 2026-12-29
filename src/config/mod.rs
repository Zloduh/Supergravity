//! Configuration management for Supergravity

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::collections::HashMap;
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, RwLock};
use anyhow::Result;
use directories::ProjectDirs;
use config::{Config, Environment};

pub const INHERITED_CONTEXT_FALLBACK: u32 = 262_144;
pub const DEFAULT_MAX_TOKENS: u32 = 32_768;
pub const DEFAULT_MAX_ITERATIONS: u32 = 50;
pub const MAX_AGENT_ITERATIONS: u32 = 1_000;

/// Fraction of the inherited window the agent is allowed to work in.
///
/// The inherited window is the provider's hard limit, not a budget: a reply,
/// tool results that are not persisted yet, and estimate drift all land on top
/// of the prompt the agent measures. Working in the full window means the
/// provider rejects the request before auto-compaction can fire, so the agent
/// reserves the remaining 20% as headroom.
pub const INHERITED_CONTEXT_HEADROOM_PERCENT: u32 = 80;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub llm: LLMConfig,
    pub mcp: MCPConfig,
    pub agent: AgentConfig,
    pub terminal: TerminalConfig,
    pub ui: UIConfig,
    pub skills: SkillsConfig,
    pub workspace: WorkspaceConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LLMConfig {
    pub providers: Vec<LLMProviderConfig>,
    pub active_provider: Option<String>,
    pub default_model: Option<String>,
    pub max_tokens: Option<u32>,
    pub context_length: Option<u32>,
    pub temperature: Option<f32>,
    pub timeout_seconds: Option<u64>,
    pub searxng_url: Option<String>,
    pub search_url: Option<String>,
    pub inherit_model_settings: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LLMProviderConfig {
    pub id: String,
    pub name: String,
    pub provider_type: LLMProviderType,
    pub base_url: String,
    pub api_key: Option<String>,
    pub models: Vec<String>,
    pub enabled: bool,
    pub headers: Option<HashMap<String, String>>,
    /// Vision capability detected from the provider's /v1/models payload,
    /// keyed by model id. Persisted so detection survives restarts even
    /// before the next refresh runs.
    #[serde(default)]
    pub model_vision: HashMap<String, bool>,
}

impl Default for LLMProviderConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            provider_type: LLMProviderType::Custom,
            base_url: String::new(),
            api_key: None,
            models: vec![],
            enabled: true,
            headers: None,
            model_vision: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum LLMProviderType {
    #[default]
    Custom,
}

impl std::fmt::Display for LLMProviderType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LLMProviderType::Custom => write!(f, "custom"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MCPConfig {
    pub servers: Vec<MCPServerConfig>,
    pub auto_connect: bool,
    /// Expose Supergravity's live Co-op Terminal & Browser as a local MCP server on 127.0.0.1.
    pub expose_server: bool,
    /// Include Phase 2 Embedded Browser tools on the exposed local MCP server.
    pub expose_browser_tools: bool,
    /// Optional fixed loopback port (None or 0 = OS-assigned ephemeral port).
    pub expose_port: Option<u16>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MCPServerConfig {
    pub id: String,
    pub name: String,
    pub transport: MCPTransportConfig,
    pub enabled: bool,
    pub auto_start: bool,
}

impl<'de> Deserialize<'de> for MCPServerConfig {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct ServerConfigFields {
            id: String,
            name: String,
            transport: Option<MCPTransportConfig>,
            command: Option<String>,
            args: Option<Vec<String>>,
            env: Option<HashMap<String, String>>,
            cwd: Option<String>,
            enabled: Option<bool>,
            auto_start: Option<bool>,
        }

        let fields = ServerConfigFields::deserialize(deserializer)?;
        let has_flat_stdio_fields = fields.command.is_some()
            || fields.args.is_some()
            || fields.env.is_some()
            || fields.cwd.is_some();

        let transport = match fields.transport {
            Some(MCPTransportConfig::Stdio {
                command,
                args,
                env,
                cwd,
            }) if has_flat_stdio_fields => MCPTransportConfig::Stdio {
                command: fields.command.unwrap_or(command),
                args: fields.args.unwrap_or(args),
                env: fields.env.or(env),
                cwd: fields.cwd.or(cwd),
            },
            Some(transport) => transport,
            None if has_flat_stdio_fields => MCPTransportConfig::Stdio {
                command: fields.command.unwrap_or_default(),
                args: fields.args.unwrap_or_default(),
                env: fields.env,
                cwd: fields.cwd,
            },
            None => MCPTransportConfig::default(),
        };

        Ok(Self {
            id: fields.id,
            name: fields.name,
            transport,
            enabled: fields.enabled.unwrap_or(true),
            auto_start: fields.auto_start.unwrap_or(false),
        })
    }
}

impl Default for MCPServerConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            transport: MCPTransportConfig::default(),
            enabled: true,
            auto_start: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum MCPTransportConfig {
    Stdio {
        #[serde(default)]
        command: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        env: Option<HashMap<String, String>>,
        #[serde(default)]
        cwd: Option<String>,
    },
    SSE {
        #[serde(default)]
        url: String,
        #[serde(default)]
        headers: Option<HashMap<String, String>>,
    },
}

impl Default for MCPTransportConfig {
    fn default() -> Self {
        Self::Stdio {
            command: String::new(),
            args: vec![],
            env: None,
            cwd: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentConfig {
    pub max_iterations: u32,
    pub max_subagents: u32,
    pub tool_timeout_seconds: u64,
    pub enable_streaming: bool,
    pub system_prompt: Option<String>,
    pub require_command_approval: bool,
    pub sandbox_enabled: bool,
    pub non_workspace_file_access: String,
    pub internet_access_policy: String,
    pub local_network_policy: String,
    pub command_allowlist: Vec<String>,
    pub command_denylist: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalConfig {
    pub shell: Option<String>,
    pub args: Vec<String>,
    pub env: HashMap<String, String>,
    pub cwd: Option<String>,
    pub cols: u16,
    pub rows: u16,
    pub scrollback: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UIConfig {
    pub display_name: String,
    pub theme: UITheme,
    pub font_size: f32,
    pub font_family: String,
    pub compact_mode: bool,
    pub thinking_display: ThinkingDisplay,
    pub approve_key: KeyboardShortcutBinding,
    pub deny_key: KeyboardShortcutBinding,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThinkingDisplay {
    #[default]
    Inline,
    Bubbles,
    Both,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct KeyboardShortcutBinding {
    pub key: String,
    #[serde(rename = "mod")]
    pub modifier: bool,
    pub ctrl: bool,
    pub meta: bool,
    pub shift: bool,
    pub alt: bool,
}

impl KeyboardShortcutBinding {
    fn with_key(key: &str) -> Self {
        Self {
            key: key.to_string(),
            modifier: false,
            ctrl: false,
            meta: false,
            shift: false,
            alt: false,
        }
    }
}

impl Default for KeyboardShortcutBinding {
    fn default() -> Self {
        Self::with_key("")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum UITheme {
    Dark,
    Light,
    #[default]
    System,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SkillsConfig {
    pub directories: Vec<String>,
    pub auto_load: bool,
    pub builtin_skills_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ProjectPermissionPreset {
    #[default]
    InheritGlobal,
    Default,
    Auto,
    AlwaysAsk,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum WorktreeMode {
    #[default]
    Local,
    NewWorktree,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct ProjectFolder {
    pub path: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub is_git: bool,
    #[serde(default)]
    pub git_branch: Option<String>,
    #[serde(default)]
    pub ssh_host: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct ProjectSettings {
    pub permission_preset: ProjectPermissionPreset,
    pub default_worktree_mode: WorktreeMode,
    pub system_prompt: Option<String>,
    pub require_command_approval: Option<bool>,
    pub allowed_paths: Vec<String>,
    pub file_access_policy: Option<String>,
    pub internet_access_policy: Option<String>,
    pub local_network_policy: Option<String>,
    pub sandbox_enabled: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct ProjectConfig {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub folders: Vec<ProjectFolder>,
    pub settings: ProjectSettings,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct ScheduledTaskConfig {
    pub id: String,
    pub name: String,
    pub prompt: String,
    pub cron_expression: Option<String>,
    pub duration_seconds: Option<u64>,
    pub project_id: Option<String>,
    pub conversation_id: Option<String>,
    pub skill: Option<String>,
    pub model: Option<String>,
    pub enabled: bool,
    pub created_at: String,
    pub fired_at: Option<String>,
    pub expired_at: Option<String>,
    pub last_run_at: Option<String>,
    pub last_run_conversation_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceConfig {
    pub recent_paths: Vec<String>,
    pub max_recent: usize,
    pub default_path: Option<String>,
    pub ignored_patterns: Vec<String>,
    pub projects: Vec<ProjectConfig>,
    pub active_project_id: Option<String>,
    pub interface_layout: String,
    pub scheduled_tasks: Vec<ScheduledTaskConfig>,
    #[serde(default = "default_max_brain_dir_mb")]
    pub max_brain_dir_mb: u64,
}

fn default_max_brain_dir_mb() -> u64 {
    500
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            llm: LLMConfig::default(),
            mcp: MCPConfig::default(),
            agent: AgentConfig::default(),
            terminal: TerminalConfig::default(),
            ui: UIConfig::default(),
            skills: SkillsConfig::default(),
            workspace: WorkspaceConfig::default(),
        }
    }
}

impl Default for LLMConfig {
    fn default() -> Self {
        Self {
            providers: vec![],
            active_provider: None,
            default_model: None,
            max_tokens: Some(DEFAULT_MAX_TOKENS),
            context_length: Some(INHERITED_CONTEXT_FALLBACK),
            temperature: Some(0.7),
            timeout_seconds: Some(120),
            searxng_url: None,
            search_url: None,
            inherit_model_settings: true,
        }
    }
}

impl Default for MCPConfig {
    fn default() -> Self {
        Self {
            servers: vec![],
            auto_connect: true,
            expose_server: false,
            expose_browser_tools: true,
            expose_port: None,
        }
    }
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            max_iterations: DEFAULT_MAX_ITERATIONS,
            max_subagents: 10,
            tool_timeout_seconds: 60,
            enable_streaming: true,
            system_prompt: None,
            require_command_approval: false,
            sandbox_enabled: true,
            non_workspace_file_access: "deny".to_string(),
            internet_access_policy: "ask".to_string(),
            local_network_policy: "ask".to_string(),
            command_allowlist: vec![],
            command_denylist: vec![],
        }
    }
}

impl Default for TerminalConfig {
    fn default() -> Self {
        let shell = if cfg!(windows) {
            Some("powershell.exe".to_string())
        } else {
            std::env::var("SHELL").ok()
        };

        Self {
            shell,
            args: vec![],
            env: HashMap::new(),
            cwd: None,
            cols: 120,
            rows: 30,
            scrollback: 10000,
        }
    }
}

impl Default for UIConfig {
    fn default() -> Self {
        Self {
            display_name: "User".to_string(),
            theme: UITheme::System,
            font_size: 13.0,
            font_family: "Inter, system-ui, sans-serif".to_string(),
            compact_mode: false,
            thinking_display: ThinkingDisplay::Inline,
            approve_key: KeyboardShortcutBinding::with_key("y"),
            deny_key: KeyboardShortcutBinding::with_key("n"),
        }
    }
}

impl Default for SkillsConfig {
    fn default() -> Self {
        let home = directories::BaseDirs::new()
            .map(|b| b.home_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".to_string())));
        let directories = vec![
            home.join(".supergravity").join("builtin").join("skills").to_string_lossy().to_string(),
            home.join(".supergravity").join("plugins").join("*").join("skills").to_string_lossy().to_string(),
            home.join(".supergravity").join("skills").to_string_lossy().to_string(),
            home.join(".agents").join("skills").to_string_lossy().to_string(),
        ];

        Self {
            directories,
            auto_load: true,
            builtin_skills_path: None,
        }
    }
}

impl Default for WorkspaceConfig {
    fn default() -> Self {
        Self {
            recent_paths: vec![],
            max_recent: 20,
            default_path: None,
            ignored_patterns: vec![
                "node_modules".to_string(),
                ".git".to_string(),
                "target".to_string(),
                "dist".to_string(),
                "build".to_string(),
                "*.log".to_string(),
                "*.tmp".to_string(),
                ".DS_Store".to_string(),
            ],
            projects: vec![],
            active_project_id: None,
            interface_layout: "standard".to_string(),
            scheduled_tasks: vec![],
            max_brain_dir_mb: default_max_brain_dir_mb(),
        }
    }
}

impl ProjectFolder {
    pub fn inspect(path_str: &str, ssh_host: Option<String>) -> Self {
        let p = Path::new(path_str);
        let name = p
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(path_str)
            .to_string();
        if ssh_host.is_some() {
            return Self {
                path: path_str.to_string(),
                name,
                is_git: false,
                git_branch: None,
                ssh_host,
            };
        }
        let git_path = p.join(".git");
        let is_git = git_path.exists();
        let git_branch = if is_git {
            let head_file = if git_path.is_dir() {
                Some(git_path.join("HEAD"))
            } else {
                None
            };
            head_file
                .and_then(|hf| std::fs::read_to_string(hf).ok())
                .and_then(|head| {
                    let trimmed = head.trim();
                    if let Some(rest) = trimmed.strip_prefix("ref: refs/heads/") {
                        Some(rest.to_string())
                    } else if trimmed.len() >= 7 {
                        Some(trimmed[..7].to_string())
                    } else {
                        None
                    }
                })
        } else {
            None
        };

        Self {
            path: path_str.to_string(),
            name,
            is_git,
            git_branch,
            ssh_host: None,
        }
    }
}

pub struct ConfigManager {
    config: RwLock<AppConfig>,
    config_path: PathBuf,
    disk_snapshot: RwLock<Option<String>>,
    save_lock: Mutex<()>,
}

impl ConfigManager {
    pub async fn new() -> Result<Arc<Self>> {
        let config_path = match std::env::var_os("SUPERGRAVITY_CONFIG_PATH") {
            Some(path) if !path.is_empty() => PathBuf::from(path),
            _ => {
                let proj_dirs = ProjectDirs::from("com", "supergravity", "Supergravity")
                    .ok_or_else(|| anyhow::anyhow!("Could not determine config directory"))?;
                proj_dirs.config_dir().join("config.toml")
            }
        };

        Self::new_with_path(config_path).await
    }

    pub async fn new_with_path(path: impl Into<PathBuf>) -> Result<Arc<Self>> {
        let config_path = path.into();
        if config_path.is_dir() {
            anyhow::bail!("Config path '{}' is a directory", config_path.display());
        }

        if let Some(parent) = config_path.parent().filter(|p| !p.as_os_str().is_empty()) {
            tokio::fs::create_dir_all(parent).await?;
        }

        let mut recovered_from_corrupt = false;
        let mut config = if config_path.exists() {
            let load_result: Result<AppConfig> = async {
                let raw = tokio::fs::read_to_string(&config_path).await?;
                let mut cfg: AppConfig = toml::from_str(&raw)?;
                apply_environment_overrides(&mut cfg)?;
                Ok(cfg)
            }
            .await;

            match load_result {
                Ok(cfg) => cfg,
                Err(e) => {
                    let backup_path = PathBuf::from(format!("{}.bak", config_path.display()));
                    tracing::warn!(
                        "Failed to load config from '{}': {}. Backing up to '{}' and falling back to defaults.",
                        config_path.display(),
                        e,
                        backup_path.display()
                    );
                    if let Err(rename_err) = tokio::fs::rename(&config_path, &backup_path).await {
                        tracing::warn!(
                            "Failed to back up corrupt config '{}' to '{}': {}",
                            config_path.display(),
                            backup_path.display(),
                            rename_err
                        );
                    }
                    recovered_from_corrupt = true;
                    AppConfig::default()
                }
            }
        } else {
            AppConfig::default()
        };

        // Migrate legacy skill directories to Supergravity's own ~/.supergravity folders
        let mut migrated = false;
        if config.llm.inherit_model_settings
            && config.llm.context_length == Some(32_768)
        {
            config.llm.context_length = Some(INHERITED_CONTEXT_FALLBACK);
            migrated = true;
        }
        for server in &mut config.mcp.servers {
            if server.id.trim().is_empty() {
                server.id = uuid::Uuid::new_v4().to_string();
                migrated = true;
            }
        }
        let bounded_max_iterations = config
            .agent
            .max_iterations
            .clamp(1, MAX_AGENT_ITERATIONS);
        if config.agent.max_iterations != bounded_max_iterations {
            config.agent.max_iterations = bounded_max_iterations;
            migrated = true;
        }
        if config
            .skills
            .directories
            .iter()
            .any(|d| d.contains(".gemini/supergravity") || d.contains(".gemini/config/skills"))
        {
            config.skills.directories = SkillsConfig::default().directories;
            migrated = true;
        }

        let disk_snapshot = tokio::fs::read_to_string(&config_path).await.ok();
        let manager = Arc::new(Self {
            config: RwLock::new(config),
            config_path,
            disk_snapshot: RwLock::new(disk_snapshot),
            save_lock: Mutex::new(()),
        });

        // Save config if it didn't exist, was migrated, or recovered from corruption
        if !manager.config_path.exists() || migrated || recovered_from_corrupt {
            if let Err(e) = manager.save().await {
                tracing::warn!("Failed to persist config to '{}': {}", manager.config_path.display(), e);
            }
        }

        Ok(manager)
    }

    pub async fn get(&self) -> AppConfig {
        self.config.read().await.clone()
    }

    pub async fn set(&self, mut config: AppConfig) -> Result<()> {
        let save_guard = self.save_lock.lock().await;
        assign_mcp_server_ids(&mut config.mcp);
        normalize_config(&mut config);
        let mut current = self.config.write().await;
        match self.write_config_locked(&config).await {
            Ok(()) => {
                *current = config;
                Ok(())
            }
            Err(error) => {
                let external_change = error
                    .to_string()
                    .contains("config.toml changed outside Supergravity");
                drop(current);
                drop(save_guard);
                if external_change {
                    if let Err(reload_error) = self.reload_external_if_changed().await {
                        return Err(anyhow::anyhow!(
                            "{error}; reloading the external config also failed: {reload_error}"
                        ));
                    }
                }
                Err(error)
            }
        }
    }

    pub async fn update<F>(&self, f: F) -> Result<()>
    where
        F: FnOnce(&mut AppConfig),
    {
        let save_guard = self.save_lock.lock().await;
        let mut config = self.config.write().await;
        let mut next = config.clone();
        f(&mut next);
        normalize_config(&mut next);
        match self.write_config_locked(&next).await {
            Ok(()) => {
                *config = next;
                Ok(())
            }
            Err(error) => {
                let external_change = error
                    .to_string()
                    .contains("config.toml changed outside Supergravity");
                drop(config);
                drop(save_guard);
                if external_change {
                    if let Err(reload_error) = self.reload_external_if_changed().await {
                        return Err(anyhow::anyhow!(
                            "{error}; reloading the external config also failed: {reload_error}"
                        ));
                    }
                }
                Err(error)
            }
        }
    }

    pub async fn reload_external_if_changed(&self) -> Result<bool> {
        let _save_guard = self.save_lock.lock().await;
        let raw = tokio::fs::read_to_string(&self.config_path).await?;
        if self.disk_snapshot.read().await.as_deref() == Some(raw.as_str()) {
            return Ok(false);
        }

        let mut config: AppConfig = toml::from_str(&raw)
            .map_err(|error| anyhow::anyhow!("external config.toml is invalid: {error}"))?;
        apply_environment_overrides(&mut config)?;
        normalize_config(&mut config);

        *self.config.write().await = config;
        *self.disk_snapshot.write().await = Some(raw);
        Ok(true)
    }

    pub async fn get_llm_config(&self) -> LLMConfig {
        self.config.read().await.llm.clone()
    }

    pub async fn set_llm_config(&self, config: LLMConfig) -> Result<()> {
        self.update(|c| c.llm = config).await
    }

    pub async fn get_mcp_config(&self) -> MCPConfig {
        self.config.read().await.mcp.clone()
    }

    pub async fn set_mcp_config(&self, mut config: MCPConfig) -> Result<()> {
        assign_mcp_server_ids(&mut config);
        self.update(|c| c.mcp = config).await
    }

    pub async fn get_agent_config(&self) -> AgentConfig {
        self.config.read().await.agent.clone()
    }

    pub async fn set_agent_config(&self, config: AgentConfig) -> Result<()> {
        self.update(|c| c.agent = config).await
    }

    pub async fn get_terminal_config(&self) -> TerminalConfig {
        self.config.read().await.terminal.clone()
    }

    pub async fn set_terminal_config(&self, config: TerminalConfig) -> Result<()> {
        self.update(|c| c.terminal = config).await
    }

    pub async fn get_ui_config(&self) -> UIConfig {
        self.config.read().await.ui.clone()
    }

    pub async fn set_ui_config(&self, config: UIConfig) -> Result<()> {
        self.update(|c| c.ui = config).await
    }

    pub async fn get_skills_config(&self) -> SkillsConfig {
        self.config.read().await.skills.clone()
    }

    pub async fn set_skills_config(&self, config: SkillsConfig) -> Result<()> {
        self.update(|c| c.skills = config).await
    }

    pub async fn get_workspace_config(&self) -> WorkspaceConfig {
        self.config.read().await.workspace.clone()
    }

    pub async fn set_workspace_config(&self, config: WorkspaceConfig) -> Result<()> {
        self.update(|c| c.workspace = config).await
    }

    async fn save(&self) -> Result<()> {
        let _save_guard = self.save_lock.lock().await;
        let config = self.config.read().await.clone();
        self.write_config_locked(&config).await
    }

    async fn write_config_locked(&self, config: &AppConfig) -> Result<()> {
        if let Some(parent) = self.config_path.parent().filter(|p| !p.as_os_str().is_empty()) {
            tokio::fs::create_dir_all(parent).await?;
        }
        let expected = self.disk_snapshot.read().await.clone();
        let actual = match tokio::fs::read_to_string(&self.config_path).await {
            Ok(contents) => Some(contents),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        if actual != expected {
            anyhow::bail!(
                "config.toml changed outside Supergravity; reload the external settings before saving to avoid overwriting them"
            );
        }

        let toml = toml::to_string_pretty(config)?;
        crate::fs::write_atomic(&self.config_path, toml.as_bytes(), true).await?;
        *self.disk_snapshot.write().await = Some(toml);
        Ok(())
    }

    pub fn config_path(&self) -> &Path {
        &self.config_path
    }
}

fn normalize_config(config: &mut AppConfig) {
    assign_mcp_server_ids(&mut config.mcp);
    config.agent.max_iterations = config
        .agent
        .max_iterations
        .clamp(1, MAX_AGENT_ITERATIONS);
}

fn apply_environment_overrides(config: &mut AppConfig) -> Result<()> {
    let has_supergravity_env = std::env::vars().any(|(key, _)| {
        key.len() > "SUPERGRAVITY__".len()
            && key[.."SUPERGRAVITY__".len()].eq_ignore_ascii_case("SUPERGRAVITY__")
    });
    if !has_supergravity_env {
        return Ok(());
    }

    let env_settings = Config::builder()
        .add_source(
            Environment::with_prefix("SUPERGRAVITY")
                .separator("__")
                .try_parsing(true),
        )
        .build()?;
    let env_value: serde_json::Value = env_settings.try_deserialize()?;
    let mut config_value = serde_json::to_value(&*config)?;
    merge_json_values(&mut config_value, env_value);
    *config = serde_json::from_value(config_value)?;
    Ok(())
}

fn assign_mcp_server_ids(config: &mut MCPConfig) {
    for server in &mut config.servers {
        if server.id.trim().is_empty() {
            server.id = uuid::Uuid::new_v4().to_string();
        }
    }
}

fn merge_json_values(base: &mut serde_json::Value, overlay: serde_json::Value) {
    match (base, overlay) {
        (serde_json::Value::Object(base_map), serde_json::Value::Object(overlay_map)) => {
            for (k, v) in overlay_map {
                match base_map.get_mut(&k) {
                    Some(existing) => merge_json_values(existing, v),
                    None => {
                        base_map.insert(k, v);
                    }
                }
            }
        }
        (base_slot, overlay_val) => {
            *base_slot = overlay_val;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    static ENV_MUTEX: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    #[test]
    fn local_network_policy_defaults_to_ask_and_round_trips() {
        assert_eq!(AgentConfig::default().local_network_policy, "ask");
        let mut cfg = AppConfig::default();
        cfg.agent.local_network_policy = "allow".to_string();
        let mut project = ProjectConfig::default();
        project.id = "proj-1".to_string();
        project.settings.local_network_policy = Some("deny".to_string());
        cfg.workspace.projects.push(project);
        let text = toml::to_string_pretty(&cfg).unwrap();
        assert!(text.contains("local_network_policy = \"allow\""));
        let back: AppConfig = toml::from_str(&text).unwrap();
        assert_eq!(back.agent.local_network_policy, "allow");
        assert_eq!(
            back.workspace.projects[0].settings.local_network_policy.as_deref(),
            Some("deny")
        );
        // Missing field on old configs falls back to the default.
        let legacy: AgentConfig = toml::from_str("max_iterations = 3\n").unwrap();
        assert_eq!(legacy.local_network_policy, "ask");
    }

    #[test]
    fn default_config_has_no_providers() {
        let cfg = AppConfig::default();
        assert_eq!(cfg.llm.active_provider, None);
        assert_eq!(cfg.llm.default_model, None);
        assert_eq!(cfg.llm.context_length, Some(INHERITED_CONTEXT_FALLBACK));
        assert_eq!(cfg.llm.max_tokens, Some(DEFAULT_MAX_TOKENS));
        assert_eq!(cfg.llm.temperature, Some(0.7));
        assert_eq!(cfg.llm.timeout_seconds, Some(120));

        assert!(cfg.llm.providers.is_empty());
        assert_eq!(cfg.ui.display_name, "User");
        assert_eq!(cfg.ui.thinking_display, ThinkingDisplay::Inline);
        assert_eq!(cfg.ui.approve_key.key, "y");
        assert_eq!(cfg.ui.deny_key.key, "n");
    }

    #[tokio::test]
    async fn max_iterations_is_bounded_when_loading_and_saving_config() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("config.toml");
        tokio::fs::write(&path, "[agent]\nmax_iterations = 5000\n")
            .await
            .unwrap();

        let manager = ConfigManager::new_with_path(&path).await.unwrap();
        assert_eq!(
            manager.get_agent_config().await.max_iterations,
            MAX_AGENT_ITERATIONS
        );

        let mut config = manager.get().await;
        config.agent.max_iterations = 0;
        manager.set(config).await.unwrap();
        assert_eq!(manager.get_agent_config().await.max_iterations, 1);
        assert!(tokio::fs::read_to_string(path)
            .await
            .unwrap()
            .contains("max_iterations = 1"));
    }

    #[tokio::test]
    async fn external_config_edits_reload_and_stale_saves_are_rejected() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("config.toml");
        let manager = ConfigManager::new_with_path(&path).await.unwrap();
        let stale_config = manager.get().await;
        let mut external_config = stale_config.clone();
        external_config.ui.display_name = "External edit".to_string();
        tokio::fs::write(&path, toml::to_string_pretty(&external_config).unwrap())
            .await
            .unwrap();

        let stale_save_error = manager.set(stale_config.clone()).await.unwrap_err();
        assert!(stale_save_error.to_string().contains("changed outside Supergravity"));
        assert_eq!(
            toml::from_str::<AppConfig>(&tokio::fs::read_to_string(&path).await.unwrap())
                .unwrap()
                .ui
                .display_name,
            "External edit"
        );

        assert_eq!(
            manager.get().await.ui.display_name,
            "External edit"
        );
        assert!(!manager.reload_external_if_changed().await.unwrap());
        assert!(!manager.reload_external_if_changed().await.unwrap());

        let mut latest_config = manager.get().await;
        latest_config.ui.font_size = 16.0;
        manager.set(latest_config).await.unwrap();
        let persisted = toml::from_str::<AppConfig>(&tokio::fs::read_to_string(&path).await.unwrap())
            .unwrap();
        assert_eq!(persisted.ui.display_name, "External edit");
        assert_eq!(persisted.ui.font_size, 16.0);
    }

    #[tokio::test]
    async fn file_watcher_reloads_config_edits_without_restarting() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("config.toml");
        let manager = ConfigManager::new_with_path(&path).await.unwrap();
        let watcher = crate::fs::FileWatcher::new().unwrap();
        watcher.watch_path(&tmp.path().to_string_lossy()).unwrap();
        let mut changes = watcher.subscribe();
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;

        let mut external_config = manager.get().await;
        external_config.ui.display_name = "Edited outside app".to_string();
        tokio::fs::write(&path, toml::to_string_pretty(&external_config).unwrap())
            .await
            .unwrap();

        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut reloaded = false;
        while tokio::time::Instant::now() < deadline {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            match tokio::time::timeout(remaining, changes.recv()).await {
                Ok(Ok(change)) if change.path.ends_with("config.toml") => {
                    reloaded = manager.reload_external_if_changed().await.unwrap();
                    if reloaded {
                        break;
                    }
                }
                Ok(Ok(_)) => {}
                Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {}
                _ => break,
            }
        }

        assert!(reloaded, "expected the config file watcher to trigger a reload");
        assert_eq!(manager.get().await.ui.display_name, "Edited outside app");
    }

    #[tokio::test]
    async fn invalid_external_config_is_reported_without_replacing_current_config() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("config.toml");
        let manager = ConfigManager::new_with_path(&path).await.unwrap();
        let before = manager.get().await;
        tokio::fs::write(&path, "[ui\ninvalid")
            .await
            .unwrap();

        let error = manager.reload_external_if_changed().await.unwrap_err();
        assert!(error.to_string().contains("external config.toml is invalid"));
        assert_eq!(manager.get().await.ui.display_name, before.ui.display_name);
    }

    #[tokio::test]
    async fn stale_approval_mode_key_is_ignored_instead_of_rejecting_the_config() {
        // approval_mode was removed from AgentConfig once nothing read it. Configs
        // written by older builds still carry the key, so loading one must ignore it
        // rather than fail and fall back to defaults (which would silently reset the
        // user's other settings).
        let tmp = TempDir::new().unwrap();
        let cfg_path = tmp.path().join("stale.toml");
        tokio::fs::write(
            &cfg_path,
            "[agent]\nrequire_command_approval = true\napproval_mode = \"autopilot\"\nsandbox_enabled = false\n",
        )
        .await
        .unwrap();

        let mgr = ConfigManager::new_with_path(&cfg_path).await.unwrap();
        let cfg = mgr.get().await;
        assert!(cfg.agent.require_command_approval);
        assert!(!cfg.agent.sandbox_enabled);
    }

    #[tokio::test]
    async fn partial_toml_deserializes_with_struct_defaults() {
        let tmp = TempDir::new().unwrap();
        let cfg_path = tmp.path().join("partial.toml");
        tokio::fs::write(
            &cfg_path,
            "[ui]\ntheme = \"light\"\n[llm]\ntemperature = 0.2\n",
        )
        .await
        .unwrap();

        let mgr = ConfigManager::new_with_path(&cfg_path).await.unwrap();
        let cfg = mgr.get().await;
        assert_eq!(cfg.ui.theme, UITheme::Light);
        assert_eq!(cfg.ui.font_size, 13.0);
        assert_eq!(cfg.ui.thinking_display, ThinkingDisplay::Inline);
        assert_eq!(cfg.ui.approve_key.key, "y");
        assert_eq!(cfg.ui.deny_key.key, "n");
        assert_eq!(cfg.llm.temperature, Some(0.2));
        assert_eq!(cfg.llm.context_length, Some(INHERITED_CONTEXT_FALLBACK));
        assert_eq!(cfg.llm.max_tokens, Some(DEFAULT_MAX_TOKENS));
        assert!(cfg.mcp.auto_connect);
        assert_eq!(cfg.agent.max_iterations, 50);
        assert_eq!(cfg.terminal.cols, 120);
    }

    #[tokio::test]
    async fn empty_toml_deserializes_to_defaults() {
        let tmp = TempDir::new().unwrap();
        let cfg_path = tmp.path().join("empty.toml");
        tokio::fs::write(&cfg_path, "").await.unwrap();

        let mgr = ConfigManager::new_with_path(&cfg_path).await.unwrap();
        let cfg = mgr.get().await;
        assert_eq!(cfg.llm.active_provider, None);
        assert_eq!(cfg.llm.context_length, Some(INHERITED_CONTEXT_FALLBACK));
        assert!(cfg.llm.providers.is_empty());
    }

    #[tokio::test]
    async fn inherited_context_values_survive_two_config_reloads() {
        let tmp = TempDir::new().unwrap();
        let cfg_path = tmp.path().join("config.toml");
        tokio::fs::write(
            &cfg_path,
            "[llm]\ncontext_length = 262144\nmax_tokens = 32768\ninherit_model_settings = true\n",
        )
        .await
        .unwrap();

        for _ in 0..2 {
            let manager = ConfigManager::new_with_path(&cfg_path).await.unwrap();
            let llm = manager.get_llm_config().await;
            assert!(llm.inherit_model_settings);
            assert_eq!(llm.context_length, Some(262144));
            assert_eq!(llm.max_tokens, Some(32768));
        }
    }

    #[tokio::test]
    async fn legacy_inherited_32k_window_migrates_to_safe_fallback() {
        let tmp = TempDir::new().unwrap();
        let cfg_path = tmp.path().join("legacy.toml");
        tokio::fs::write(
            &cfg_path,
            "[llm]\ncontext_length = 32768\ninherit_model_settings = true\n",
        )
        .await
        .unwrap();

        let manager = ConfigManager::new_with_path(&cfg_path).await.unwrap();
        assert_eq!(
            manager.get_llm_config().await.context_length,
            Some(INHERITED_CONTEXT_FALLBACK)
        );
        let saved = tokio::fs::read_to_string(&cfg_path).await.unwrap();
        assert!(saved.contains("context_length = 262144"));
    }

    #[tokio::test]
    async fn flat_mcp_transport_fields_are_preserved_and_missing_id_is_persisted() {
        let tmp = TempDir::new().unwrap();
        let cfg_path = tmp.path().join("config.toml");
        tokio::fs::write(
            &cfg_path,
            r#"
[mcp]
auto_connect = true

[[mcp.servers]]
name = "Playwright"
command = "npx"
args = ["-y", "@playwright/mcp@latest"]
env = { PATH = "/opt/homebrew/bin:/usr/bin:/bin" }
"#,
        )
        .await
        .unwrap();

        let manager = ConfigManager::new_with_path(&cfg_path).await.unwrap();
        let config = manager.get().await;
        let server = &config.mcp.servers[0];
        assert!(!server.id.is_empty());
        assert!(server.enabled);
        assert!(!server.auto_start);
        let stable_id = server.id.clone();
        match &server.transport {
            MCPTransportConfig::Stdio {
                command,
                args,
                env,
                ..
            } => {
                assert_eq!(command, "npx");
                assert_eq!(args, &["-y", "@playwright/mcp@latest"]);
                assert_eq!(
                    env.as_ref().and_then(|values| values.get("PATH")).map(String::as_str),
                    Some("/opt/homebrew/bin:/usr/bin:/bin")
                );
            }
            _ => panic!("expected stdio transport"),
        }

        let saved = tokio::fs::read_to_string(&cfg_path).await.unwrap();
        let saved_config: AppConfig = toml::from_str(&saved).unwrap();
        assert_eq!(saved_config.mcp.servers[0].id, stable_id);
        match &saved_config.mcp.servers[0].transport {
            MCPTransportConfig::Stdio { command, args, env, .. } => {
                assert_eq!(command, "npx");
                assert_eq!(args, &["-y", "@playwright/mcp@latest"]);
                assert_eq!(
                    env.as_ref().and_then(|values| values.get("PATH")).map(String::as_str),
                    Some("/opt/homebrew/bin:/usr/bin:/bin")
                );
            }
            _ => panic!("expected stdio transport"),
        }
    }

    #[test]
    fn partial_provider_and_mcp_server_entries_use_defaults() {
        let raw = r#"
[[llm.providers]]
id = "custom-1"
name = "Custom"
base_url = "http://localhost:9000/v1"

[[mcp.servers]]
id = "mcp-1"
name = "Local MCP"
[mcp.servers.transport]
type = "stdio"
command = "npx"

[[mcp.servers]]
id = "mcp-2"
name = "Remote SSE"
[mcp.servers.transport]
type = "sse"
url = "http://localhost:3001/sse"
"#;
        let cfg: AppConfig = toml::from_str(raw).unwrap();
        let p = &cfg.llm.providers[0];
        assert!(p.enabled);
        assert_eq!(p.provider_type, LLMProviderType::Custom);
        assert!(p.models.is_empty());

        let s1 = &cfg.mcp.servers[0];
        assert!(s1.enabled);
        assert!(!s1.auto_start);
        match &s1.transport {
            MCPTransportConfig::Stdio { command, args, env, cwd } => {
                assert_eq!(command, "npx");
                assert!(args.is_empty());
                assert!(env.is_none());
                assert!(cwd.is_none());
            }
            _ => panic!("expected stdio"),
        }

        let s2 = &cfg.mcp.servers[1];
        assert!(s2.enabled);
        assert!(!s2.auto_start);
        match &s2.transport {
            MCPTransportConfig::SSE { url, headers } => {
                assert_eq!(url, "http://localhost:3001/sse");
                assert!(headers.is_none());
            }
            _ => panic!("expected sse"),
        }
    }

    #[tokio::test]
    async fn corrupt_toml_syntax_recovers_and_creates_backup() {
        let tmp = TempDir::new().unwrap();
        let cfg_path = tmp.path().join("config.toml");
        tokio::fs::write(&cfg_path, "[[[broken toml").await.unwrap();

        let mgr = ConfigManager::new_with_path(&cfg_path).await.unwrap();
        let cfg = mgr.get().await;
        assert_eq!(cfg.llm.active_provider, None);
        assert_eq!(cfg.llm.context_length, Some(INHERITED_CONTEXT_FALLBACK));

        let bak_path = tmp.path().join("config.toml.bak");
        assert!(bak_path.exists());
        assert_eq!(tokio::fs::read_to_string(&bak_path).await.unwrap(), "[[[broken toml");

        // Reloading the repaired file succeeds cleanly
        let mgr2 = ConfigManager::new_with_path(&cfg_path).await.unwrap();
        assert_eq!(mgr2.get().await.llm.active_provider, None);
    }

    #[tokio::test]
    async fn invalid_type_toml_recovers_and_creates_backup() {
        let tmp = TempDir::new().unwrap();
        let cfg_path = tmp.path().join("config.toml");
        tokio::fs::write(
            &cfg_path,
            "[agent]\nmax_iterations = \"bad\"\n[ui]\ntheme = \"neon\"\n",
        )
        .await
        .unwrap();

        let mgr = ConfigManager::new_with_path(&cfg_path).await.unwrap();
        let cfg = mgr.get().await;
        assert_eq!(cfg.agent.max_iterations, 50);
        assert_eq!(cfg.ui.theme, UITheme::System);
        assert!(tmp.path().join("config.toml.bak").exists());
    }

    #[tokio::test]
    async fn missing_endpoints_leave_no_active_provider() {
        let tmp = TempDir::new().unwrap();
        let cfg_path = tmp.path().join("config.toml");
        let old_toml = r#"
[llm]

[[llm.providers]]
id = "ollama-1"
name = "Ollama"
provider_type = "custom"
base_url = "http://127.0.0.1:11434/v1"
api_key = ""
models = []
enabled = true
"#;
        tokio::fs::write(&cfg_path, old_toml).await.unwrap();

        let mgr = ConfigManager::new_with_path(&cfg_path).await.unwrap();
        let cfg = mgr.get().await;
        assert_eq!(cfg.llm.active_provider, None);
        assert_eq!(cfg.llm.providers.len(), 1);
    }

    #[tokio::test]
    async fn new_with_path_creates_nested_dirs_and_roundtrips_env_and_headers() {
        let tmp = TempDir::new().unwrap();
        let cfg_path = tmp.path().join("nested").join("dir").join("custom.dat");
        let mgr = ConfigManager::new_with_path(&cfg_path).await.unwrap();
        mgr.update(|c| {
            c.terminal.env.insert("FOO".to_string(), "bar".to_string());
            c.llm.providers.push(LLMProviderConfig {
                id: "custom-1".to_string(),
                name: "Custom".to_string(),
                provider_type: LLMProviderType::Custom,
                base_url: "http://127.0.0.1:9000/v1".to_string(),
                api_key: None,
                models: vec![],
                enabled: true,
                headers: None,
                model_vision: HashMap::new(),
            });
            if let Some(p) = c.llm.providers.first_mut() {
                let mut h = HashMap::new();
                h.insert("X-Test".to_string(), "1".to_string());
                p.headers = Some(h);
            }
        })
        .await
        .unwrap();

        let reloaded = ConfigManager::new_with_path(&cfg_path).await.unwrap();
        let cfg = reloaded.get().await;
        assert_eq!(cfg.terminal.env.get("FOO").map(String::as_str), Some("bar"));
        assert_eq!(
            cfg.llm.providers[0].headers.as_ref().and_then(|h| h.get("X-Test")).map(String::as_str),
            Some("1")
        );
    }

    #[tokio::test]
    async fn env_override_supergravity_config_path_isolates_new() {
        let _guard = ENV_MUTEX.lock().await;
        struct EnvReset(Option<std::ffi::OsString>);
        impl Drop for EnvReset {
            fn drop(&mut self) {
                if let Some(prev) = self.0.take() {
                    std::env::set_var("SUPERGRAVITY_CONFIG_PATH", prev);
                } else {
                    std::env::remove_var("SUPERGRAVITY_CONFIG_PATH");
                }
            }
        }
        let _reset = EnvReset(std::env::var_os("SUPERGRAVITY_CONFIG_PATH"));

        let tmp = TempDir::new().unwrap();
        let cfg_path = tmp.path().join("isolated_config.toml");
        std::env::set_var("SUPERGRAVITY_CONFIG_PATH", &cfg_path);

        let mgr = ConfigManager::new().await.unwrap();
        assert_eq!(mgr.config_path(), cfg_path.as_path());
        assert!(cfg_path.exists());
    }

    #[test]
    fn frontend_json_payload_compatibility() {
        let provider_json = r#"{
            "id": "llama-custom",
            "name": "Local Llama",
            "provider_type": "custom",
            "base_url": "http://127.0.0.1:8080/v1",
            "api_key": null,
            "models": ["qwen"],
            "enabled": true,
            "headers": null
        }"#;
        let provider: LLMProviderConfig = serde_json::from_str(provider_json).unwrap();
        assert_eq!(provider.provider_type, LLMProviderType::Custom);
        assert!(provider.enabled);

        let partial_cfg_json = r#"{"ui": {"theme": "dark"}}"#;
        let cfg: AppConfig = serde_json::from_str(partial_cfg_json).unwrap();
        assert_eq!(cfg.ui.theme, UITheme::Dark);
        assert_eq!(cfg.llm.context_length, Some(INHERITED_CONTEXT_FALLBACK));
    }
}