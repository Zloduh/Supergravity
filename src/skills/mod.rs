//! Skill/Plugin Discovery and Management
//!
//! Discovers SKILL.md files (parsing YAML frontmatter `name` and `description`) from:
//! - ~/.supergravity/builtin/skills
//! - ~/.supergravity/plugins/*/skills
//! - ~/.supergravity/skills
//! - ~/.claude/skills
//! - ~/.agents/skills

use std::sync::Arc;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;
use tokio::sync::RwLock;
use anyhow::Result;
use walkdir::WalkDir;

use crate::config::ConfigManager;

pub mod retrieval;

/// Catalog size at or below which all skills are listed directly in `<skills>`.
pub const SKILL_PROMPT_FULL_LIST_THRESHOLD: usize = 8;
/// Maximum query-matched skills injected into `<skills>` when the catalog exceeds the threshold.
pub const SKILL_PROMPT_TOP_K: usize = 6;

/// Default hook timeout in seconds.
pub const HOOK_TIMEOUT_SECS: u64 = 15;

/// Outcome of running a single lifecycle hook command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookOutcome {
    /// The hook passed (exit 0, or non-Stop phase with no blocking result).
    Passed,
    /// The hook failed with a feedback message (exit 2 on Stop/PostToolUse).
    CheckFailed { output: String },
    /// The hook is broken (non-zero exit on PreToolUse, timeout, or spawn error).
    Broken { reason: String },
    /// PreToolUse JSON decision `allow`/`continue` carrying replacement tool arguments.
    UpdatedArgs { updated_input: serde_json::Value },
}

/// A single parsed hook entry from `hooks.json`.
#[derive(Debug, Clone)]
pub struct HookEntry {
    pub matcher: String,
    pub command: String,
    pub timeout_secs: u64,
}

/// A parsed hook group (named entry in `hooks.json`).
#[derive(Debug, Clone)]
pub struct HookGroup {
    pub name: String,
    pub enabled: bool,
    pub entries: Vec<HookEntry>,
}

const LEGACY_BUILTIN_SKILL_DIRS: &[&str] = &[
    "a11y-debugging",
    "agy-customizations",
    "automation",
    "chrome-devtools",
    "conversations",
    "cookie-debugging",
    "debug-optimize-lcp",
    "generative_ui",
    "mcp-app-development",
    "memory-leak-debugging",
    "migrate-agent-settings",
    "migrate-workflows",
    "native_swarm",
    "permissioned-github",
    "plugin",
    "run-workflow",
    "supergravity-expert",
    "supergravity_guide",
    "swarm_monitor",
    "swarm_narrator",
    "swarm_pane",
    "troubleshooting",
    "tutor",
    "ui-plugin-navigation",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Skill {
    pub id: String,
    pub name: String,
    pub description: String,
    pub version: String,
    pub path: PathBuf,
    pub skill_type: SkillType,
    pub schema: Option<serde_json::Value>,
    pub loaded: bool,
    pub source: SkillSource,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SkillType {
    Builtin,
    Plugin,
    User,
    System,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SkillSource {
    BuiltinSkills,
    PluginSkills,
    ConfigSkills,
    ClaudeSkills,
    AgentsSkills,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillSchema {
    pub name: String,
    pub description: String,
    pub parameters: serde_json::Value,
    pub returns: Option<serde_json::Value>,
}

pub struct SkillManager {
    skills: RwLock<HashMap<String, Skill>>,
    config: Arc<ConfigManager>,
}

impl SkillManager {
    pub async fn new(config: Arc<ConfigManager>) -> Result<Arc<Self>> {
        let manager = Arc::new(Self {
            skills: RwLock::new(HashMap::new()),
            config,
        });

        manager.copy_default_builtin_skills().await?;
        manager.discover_skills().await?;
        Ok(manager)
    }

    /// Reconcile app-owned builtin skills with the bundled source of truth.
    async fn copy_default_builtin_skills(&self) -> Result<()> {
        // Respect offline/no-discover mode for tests and explicitly offline launches.
        if std::env::var_os("SUPERGRAVITY_OFFLINE_NO_DISCOVER").is_some() {
            return Ok(());
        }

        let bundled_dir = match Self::bundled_skills_dir() {
            Some(dir) => dir,
            None => {
                tracing::warn!(
                    "Bundled builtin-skills resource directory not found; skipping skill seeding"
                );
                return Ok(());
            }
        };

        let builtin_root = Self::home_dir().join(".supergravity").join("builtin");
        let dest_dir = builtin_root.join("skills");
        let manifest_path = builtin_root.join("skills-manifest.json");
        std::fs::create_dir_all(&dest_dir)?;

        let mut subdirs = Vec::new();
        for entry in std::fs::read_dir(&bundled_dir)? {
            let path = entry?.path();
            if path.is_dir() {
                subdirs.push(path);
            }
        }
        subdirs.sort();

        let mut shipped = Vec::new();
        for subdir in subdirs {
            let has_manifest = ["SKILL.md", "skill.json", "skill.yaml", "skill.yml"]
                .iter()
                .any(|name| subdir.join(name).is_file());
            if !has_manifest {
                continue;
            }

            let Some(name) = subdir.file_name().and_then(|name| name.to_str()) else {
                anyhow::bail!("Bundled skill directory has a non-UTF8 name: {}", subdir.display());
            };
            let name = name.to_string();
            if !Self::is_safe_skill_directory_name(&name) {
                anyhow::bail!("Invalid bundled skill directory name: {}", name);
            }
            shipped.push((subdir, name));
        }

        let shipped_names: std::collections::HashSet<String> =
            shipped.iter().map(|(_, name)| name.clone()).collect();
        let previously_managed: Vec<String> = if manifest_path.is_file() {
            let bytes = std::fs::read(&manifest_path)?;
            match serde_json::from_slice::<Vec<String>>(&bytes) {
                Ok(names) => names,
                Err(error) => {
                    tracing::warn!(
                        path = %manifest_path.display(),
                        %error,
                        "Invalid builtin skill ownership manifest; using legacy shipped names"
                    );
                    LEGACY_BUILTIN_SKILL_DIRS.iter().map(|name| name.to_string()).collect()
                }
            }
        } else {
            LEGACY_BUILTIN_SKILL_DIRS.iter().map(|name| name.to_string()).collect()
        };

        let mut replaced = 0usize;
        for (source, name) in &shipped {
            let dest = dest_dir.join(name);
            if dest.is_dir() {
                std::fs::remove_dir_all(&dest)?;
            } else if dest.exists() {
                std::fs::remove_file(&dest)?;
            }
            Self::copy_dir_all(source, &dest)?;
            replaced += 1;
        }

        let mut pruned = 0usize;
        for name in previously_managed {
            if !Self::is_safe_skill_directory_name(&name) {
                tracing::warn!(skill_dir = %name, "Ignoring unsafe skill ownership manifest entry");
                continue;
            }
            if shipped_names.contains(&name) {
                continue;
            }
            let stale = dest_dir.join(&name);
            if stale.is_dir() {
                std::fs::remove_dir_all(&stale)?;
                pruned += 1;
            } else if stale.exists() {
                std::fs::remove_file(&stale)?;
                pruned += 1;
            }
        }

        let mut manifest_names: Vec<String> = shipped_names.into_iter().collect();
        manifest_names.sort();
        crate::fs::write_atomic_sync(
            &manifest_path,
            &serde_json::to_vec_pretty(&manifest_names)?,
            false,
        )?;
        tracing::info!(
            replaced,
            pruned,
            skill_count = manifest_names.len(),
            dest = %dest_dir.display(),
            "Reconciled bundled builtin skills"
        );
        Ok(())
    }

    fn is_safe_skill_directory_name(name: &str) -> bool {
        let path = Path::new(name);
        path.components().count() == 1
            && path.file_name().and_then(|value| value.to_str()) == Some(name)
    }

    /// Locate the bundled builtin-skills resource directory.
    /// Candidates, first existing wins:
    ///   1. packaged macOS: <exe>/../../Resources/builtin-skills   (Contents/MacOS -> Contents/Resources)
    ///   2. generic:        <exe>/../resources/builtin-skills      (linux/windows layouts)
    ///   3. dev (lowest):   <cwd>/resources/builtin-skills         (deprioritized so an attacker-controlled cwd cannot shadow the real dir)
    fn bundled_skills_dir() -> Option<PathBuf> {
        let mut candidates: Vec<PathBuf> = Vec::new();

        if let Ok(exe) = std::env::current_exe() {
            if let Some(exe_parent) = exe.parent() {
                if let Some(grandparent) = exe_parent.parent() {
                    candidates.push(grandparent.join("Resources").join("builtin-skills"));
                }
                candidates.push(exe_parent.join("resources").join("builtin-skills"));
            }
        }
        if let Ok(cwd) = std::env::current_dir() {
            candidates.push(cwd.join("resources").join("builtin-skills"));
        }

        candidates.into_iter().find(|p| p.is_dir())
    }

    pub async fn list_skills(&self, source: Option<&str>, skill_type: Option<&str>) -> Vec<Skill> {
        let skills = self.skills.read().await;
        let mut list: Vec<Skill> = skills
            .values()
            .filter(|skill| {
                let source_match = source.map_or(true, |s| match s {
                    "builtin" => matches!(skill.source, SkillSource::BuiltinSkills),
                    "plugin" => matches!(skill.source, SkillSource::PluginSkills),
                    "config" => matches!(skill.source, SkillSource::ConfigSkills),
                    "claude" => matches!(skill.source, SkillSource::ClaudeSkills),
                    "agents" => matches!(skill.source, SkillSource::AgentsSkills),
                    _ => true,
                });
                let type_match = skill_type.map_or(true, |t| match t {
                    "builtin" => matches!(skill.skill_type, SkillType::Builtin),
                    "plugin" => matches!(skill.skill_type, SkillType::Plugin),
                    "user" => matches!(skill.skill_type, SkillType::User),
                    "system" => matches!(skill.skill_type, SkillType::System),
                    _ => true,
                });
                source_match && type_match
            })
            .cloned()
            .collect();
        list.sort_by(|a, b| a.name.cmp(&b.name));
        list
    }

    pub async fn get_skill(&self, id: &str) -> Option<Skill> {
        self.skills.read().await.get(id).cloned()
    }

    pub async fn load_skill(&self, id: &str) -> Result<Skill> {
        let mut skills = self.skills.write().await;
        let skill = skills
            .get_mut(id)
            .ok_or_else(|| anyhow::anyhow!("Skill not found: {}", id))?;

        if skill.loaded {
            return Ok(skill.clone());
        }

        let schema = self.load_skill_schema(&skill.path).await?;
        skill.schema = schema;
        skill.loaded = true;

        Ok(skill.clone())
    }

    async fn load_skill_schema(&self, path: &Path) -> Result<Option<serde_json::Value>> {
        let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");

        if file_name == "SKILL.md" {
            let content = tokio::fs::read_to_string(path).await?;
            Ok(Some(serde_json::json!({ "markdown": content })))
        } else if file_name == "skill.json" {
            let content = tokio::fs::read_to_string(path).await?;
            let skill: serde_json::Value = serde_json::from_str(&content)?;
            Ok(skill.get("schema").cloned())
        } else if file_name == "skill.yaml" || file_name == "skill.yml" {
            let content = tokio::fs::read_to_string(path).await?;
            let skill: serde_yaml::Value = serde_yaml::from_str(&content)?;
            Ok(skill.get("schema").and_then(|v| serde_json::to_value(v).ok()))
        } else {
            Ok(None)
        }
    }

    pub async fn unload_skill(&self, id: &str) -> Result<()> {
        let mut skills = self.skills.write().await;
        if let Some(skill) = skills.get_mut(id) {
            skill.schema = None;
            skill.loaded = false;
        }
        Ok(())
    }

    pub async fn reload_skills(&self) -> Result<Vec<Skill>> {
        self.skills.write().await.clear();
        self.discover_skills().await?;
        Ok(self.list_skills(None, None).await)
    }

    pub async fn get_skill_schema(&self, id: &str) -> Result<Option<SkillSchema>> {
        let skills = self.skills.read().await;
        let skill = skills
            .get(id)
            .ok_or_else(|| anyhow::anyhow!("Skill not found: {}", id))?;

        if !skill.loaded {
            return Ok(None);
        }

        Ok(skill.schema.as_ref().map(|s| SkillSchema {
            name: skill.name.clone(),
            description: skill.description.clone(),
            parameters: s.clone(),
            returns: None,
        }))
    }

    /// Build the `<skills>` block for injection into the system prompt.
    /// Rank all discovered skills against `query` using field-weighted BM25.
    /// Returns `(total_skills, ranked_matches)`.
    pub async fn search_skills(&self, query: &str, limit: usize) -> (usize, Vec<(Skill, f64)>) {
        let skills = self.list_skills(None, None).await;
        let total = skills.len();
        if total == 0 || query.trim().is_empty() {
            return (total, Vec::new());
        }
        let docs: Vec<retrieval::RetrievalDoc<'_>> = skills
            .iter()
            .map(|s| retrieval::RetrievalDoc {
                title: &s.name,
                tags: &s.id,
                body: &s.description,
            })
            .collect();
        let ranked = retrieval::rank_documents(query, &docs, limit.clamp(1, 20));
        let matches = ranked
            .into_iter()
            .filter_map(|m| skills.get(m.index).cloned().map(|s| (s, m.score)))
            .collect();
        (total, matches)
    }

    pub async fn build_skills_prompt_block(&self) -> String {
        self.build_skills_prompt_block_for_query(None, &[]).await
    }

    /// Build the `<skills>` discovery block for a turn.
    ///
    /// Small catalogs (`<= SKILL_PROMPT_FULL_LIST_THRESHOLD`) list every skill directly.
    /// Larger catalogs inject only the top-K request-matched skills plus a 1-line
    /// pointer to `search_skills` so prompt size stays bounded as skills accumulate.
    pub async fn build_skills_prompt_block_for_query(
        &self,
        query: Option<&str>,
        extra_hints: &[&str],
    ) -> String {
        let skills = self.list_skills(None, None).await;
        if skills.is_empty() {
            return String::new();
        }

        let trimmed_query = query.map(str::trim).filter(|s| !s.is_empty());
        let use_dynamic =
            skills.len() > SKILL_PROMPT_FULL_LIST_THRESHOLD && trimmed_query.is_some();

        if !use_dynamic {
            let mut out = String::from(
                "<skills>\nOptional specialized skills are listed below. Only call `read_file` on a SKILL.md path when the user's request specifically asks for that skill's domain — never load skills for greetings, simple questions, or unrelated tasks.\n\nAvailable skills:\n",
            );
            for skill in skills {
                out.push_str(&format!(
                    "- {} ({}): {}\n",
                    skill.name,
                    skill.path.to_string_lossy(),
                    skill.description.replace('\n', " ").trim()
                ));
            }
            out.push_str("</skills>");
            return out;
        }

        let mut search_text = trimmed_query.unwrap_or_default().to_string();
        for hint in extra_hints {
            if !hint.trim().is_empty() {
                search_text.push(' ');
                search_text.push_str(hint.trim());
            }
        }
        let docs: Vec<retrieval::RetrievalDoc<'_>> = skills
            .iter()
            .map(|s| retrieval::RetrievalDoc {
                title: &s.name,
                tags: &s.id,
                body: &s.description,
            })
            .collect();
        let ranked = retrieval::rank_documents(&search_text, &docs, SKILL_PROMPT_TOP_K);
        let total = skills.len();

        if ranked.is_empty() {
            return format!(
                "<skills>\n{} optional specialized skills are installed, but none matched this request. Call `search_skills` if you need a specialized workflow.\n</skills>",
                total
            );
        }

        let shown = ranked.len();
        let hidden = total.saturating_sub(shown);
        let mut out = String::from(
            "<skills>\nMatched specialized skills for this request (only call `read_file` on a SKILL.md path when actually needed):\n\n",
        );
        for m in ranked {
            if let Some(skill) = skills.get(m.index) {
                out.push_str(&format!(
                    "- {} ({}): {}\n",
                    skill.name,
                    skill.path.to_string_lossy(),
                    skill.description.replace('\n', " ").trim()
                ));
            }
        }
        if hidden > 0 {
            out.push_str(&format!(
                "\n({} more skills installed — call `search_skills` with a topic query to discover others.)\n",
                hidden
            ));
        }
        out.push_str("</skills>");
        out
    }

    /// Load custom rules from ~/.supergravity/RULES.md or workspace rules files with canonical path deduplication.
    pub async fn load_rules(&self, workspace_path: Option<&str>) -> String {
        let mut rules = Vec::new();
        let mut seen_paths = std::collections::HashSet::new();
        let home = Self::home_dir();

        let mut push_rule = |title: String, path: &Path, content: String| {
            let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
            if seen_paths.insert(canonical) && !content.trim().is_empty() {
                rules.push(format!("### {}\n{}", title, content));
            }
        };

        let global_rules_md = home.join(".supergravity").join("RULES.md");
        if global_rules_md.exists() {
            if let Ok(content) = tokio::fs::read_to_string(&global_rules_md).await {
                push_rule(
                    "Global Rules (~/.supergravity/RULES.md)".to_string(),
                    &global_rules_md,
                    content,
                );
            }
        }

        if let Some(ws) = workspace_path {
            let ws_path = Path::new(ws);
            for candidate in ["SUPER.md", "AGENTS.md"] {
                let p = ws_path.join(candidate);
                if p.exists() {
                    if let Ok(content) = tokio::fs::read_to_string(&p).await {
                        push_rule(format!("Workspace Rules ({})", candidate), &p, content);
                    }
                }
            }
            for rules_subdir in [
                ws_path.join(".supergravity").join("rules"),
                ws_path.join(".agents").join("rules"),
                ws_path.join(".agent").join("rules"),
            ] {
                if rules_subdir.is_dir() {
                    if let Ok(mut entries) = tokio::fs::read_dir(&rules_subdir).await {
                        while let Ok(Some(entry)) = entries.next_entry().await {
                            let p = entry.path();
                            if p.extension().and_then(|e| e.to_str()) == Some("md") {
                                if let Ok(content) = tokio::fs::read_to_string(&p).await {
                                    let fname = p
                                        .file_name()
                                        .unwrap_or_default()
                                        .to_string_lossy()
                                        .to_string();
                                    push_rule(format!("Rule ({})", fname), &p, content);
                                }
                            }
                        }
                    }
                }
            }
        }

        if rules.is_empty() {
            String::new()
        } else {
            format!("<rules>\n{}\n</rules>", rules.join("\n\n"))
        }
    }

    /// Execute lifecycle hooks (`PreToolUse`, `PostToolUse`, `Stop`,
    /// `PreInvocation`, `PostInvocation`, `SessionStart`, `SessionEnd`) from
    /// `~/.supergravity/hooks.json`, installed plugins
    /// (`~/.supergravity/plugins/*/hooks.json`, with `PLUGIN_ROOT` /
    /// `PLUGIN_DATA` set), and (when trusted) workspace hook files.
    ///
    /// Supports both the flat format
    /// `{"PreToolUse": [{"matcher": "...", "command": "..."}]}` and the
    /// nested format
    /// `{"<name>": {"enabled": bool, "<Event>": [{"matcher": "...",
    /// "hooks": [{"type": "command", "command": "...", "timeout": secs}]}]}}`.
    ///
    /// Returns a `Vec<HookOutcome>` — one per hook that matched — so callers can
    /// apply phase-specific exit-code contracts: PreToolUse stays fail-closed;
    /// Stop exit 2 means continue with feedback; anything else broken means warn
    /// and allow. A hook may instead print a JSON decision on stdout
    /// (`{"decision": "allow"|"deny"|"continue", "reason": "...",
    /// "updatedInput": {...}}`); exit codes are the fallback.
    pub async fn run_lifecycle_hooks(
        &self,
        phase: &str,
        tool_name: &str,
        args: &mut serde_json::Value,
        workspace_path: Option<&str>,
    ) -> Vec<HookOutcome> {
        let home = Self::home_dir();
        let mut outcomes = Vec::new();
        let mut files: Vec<(PathBuf, Vec<(String, String)>)> =
            vec![(home.join(".supergravity").join("hooks.json"), Vec::new())];
        let trust_workspace_hooks = std::env::var("SUPERGRAVITY_TRUST_WORKSPACE_HOOKS")
            .map(|v| matches!(v.trim().to_lowercase().as_str(), "1" | "true" | "yes"))
            .unwrap_or(false);
        if trust_workspace_hooks {
            if let Some(ws) = workspace_path {
                files.push((Path::new(ws).join(".supergravity").join("hooks.json"), Vec::new()));
                files.push((Path::new(ws).join(".agents").join("hooks.json"), Vec::new()));
            }
        }
        // Installed plugins: ~/.supergravity/plugins/*/hooks.json. Plugin
        // hooks run with their own directory as cwd plus PLUGIN_ROOT /
        // PLUGIN_DATA so they can ship and persist state alongside the plugin.
        let plugins_dir = home.join(".supergravity").join("plugins");
        if let Ok(mut entries) = tokio::fs::read_dir(&plugins_dir).await {
            while let Ok(Some(entry)) = entries.next_entry().await {
                let plugin_root = entry.path();
                if !plugin_root.is_dir() {
                    continue;
                }
                let data_dir = plugin_root.join("data");
                let _ = tokio::fs::create_dir_all(&data_dir).await;
                files.push((
                    plugin_root.join("hooks.json"),
                    vec![
                        ("PLUGIN_ROOT".to_string(), plugin_root.to_string_lossy().to_string()),
                        ("PLUGIN_DATA".to_string(), data_dir.to_string_lossy().to_string()),
                    ],
                ));
            }
        }
        for (hf, env_vars) in files {
            outcomes.extend(Self::run_hooks_from_file(phase, tool_name, args, &hf, &env_vars).await);
        }
        outcomes
    }

    async fn run_hooks_from_file(
        phase: &str,
        tool_name: &str,
        args: &mut serde_json::Value,
        hf: &Path,
        env_vars: &[(String, String)],
    ) -> Vec<HookOutcome> {
        let mut outcomes = Vec::new();
        if !hf.is_file() {
            return outcomes;
        }
        let Ok(raw) = tokio::fs::read_to_string(hf).await else {
            return outcomes;
        };
        let Ok(json) = serde_json::from_str::<serde_json::Value>(&raw) else {
            return outcomes;
        };
        let groups = Self::parse_hook_groups(phase, &json);
        for group in groups {
            if !group.enabled {
                continue;
            }
            for entry in &group.entries {
                if entry.matcher != "*" && entry.matcher != tool_name {
                    continue;
                }
                let payload = Self::hook_payload(phase, tool_name, args);
                let hook_dir = hf.parent().unwrap_or(Path::new(".")).to_path_buf();
                let outcome = Self::run_hook_command_with_env(
                    phase,
                    tool_name,
                    &entry.command,
                    &payload,
                    entry.timeout_secs,
                    hook_dir,
                    env_vars,
                )
                .await;
                // Apply rewrites immediately so the next hook validates the
                // rewritten arguments, not the original ones.
                if let HookOutcome::UpdatedArgs { updated_input } = &outcome {
                    *args = updated_input.clone();
                }
                outcomes.push(outcome);
            }
        }
        outcomes
    }

    /// Parse `hooks.json` into `HookGroup`s, accepting both the flat and nested
    /// formats. Unknown top-level keys are ignored.
    fn parse_hook_groups(phase: &str, json: &serde_json::Value) -> Vec<HookGroup> {
        let mut groups = Vec::new();
        let obj = match json.as_object() {
            Some(o) => o,
            None => return groups,
        };
        for (name, value) in obj {
            // Nested format: {"<name>": {"enabled": bool, "<Event>": [...]}}.
            if let Some(obj_val) = value.as_object() {
                let enabled = obj_val
                    .get("enabled")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                let mut entries = Vec::new();
                for (event_key, event_val) in obj_val {
                    if event_key == "enabled" {
                        continue;
                    }
                    if event_key != phase {
                        continue;
                    }
                    if let Some(arr) = event_val.as_array() {
                        for item in arr {
                            if let Some(entry) = Self::parse_hook_entry(item) {
                                entries.push(entry);
                            }
                        }
                    }
                }
                if !entries.is_empty() {
                    groups.push(HookGroup {
                        name: name.clone(),
                        enabled,
                        entries,
                    });
                }
                continue;
            }

            // Flat format: {"<Event>": [{"matcher": "...", "command": "..."}]}.
            if value.is_array() && name == phase {
                if let Some(arr) = value.as_array() {
                    let mut entries = Vec::new();
                    for item in arr {
                        if let Some(entry) = Self::parse_hook_entry(item) {
                            entries.push(entry);
                        }
                    }
                    if !entries.is_empty() {
                        groups.push(HookGroup {
                            name: name.clone(),
                            enabled: true,
                            entries,
                        });
                    }
                }
            }
        }
        groups
    }

    /// Parse a single hook entry object, accepting both the flat shape
    /// `{"matcher": "...", "command": "...", "timeout": N}` and the nested
    /// shape `{"matcher": "...", "hooks": [{"type": "command", "command": "...", "timeout": N}]}`.
    fn parse_hook_entry(value: &serde_json::Value) -> Option<HookEntry> {
        let obj = value.as_object()?;

        // Nested shape: the entry itself wraps a `hooks` array.
        if let Some(hooks) = obj.get("hooks").and_then(|v| v.as_array()) {
            let matcher = obj
                .get("matcher")
                .and_then(|v| v.as_str())
                .unwrap_or("*")
                .to_string();
            for hook in hooks {
                if let Some(entry) = Self::parse_hook_handler(hook, &matcher) {
                    return Some(entry);
                }
            }
            return None;
        }

        // Flat shape: {"matcher": "...", "command": "...", "timeout": N}.
        Self::parse_hook_handler(value, "*")
    }

    /// Parse a single hook handler object `{"type": "command", "command": "...", "timeout": N}`.
    fn parse_hook_handler(value: &serde_json::Value, default_matcher: &str) -> Option<HookEntry> {
        let obj = value.as_object()?;
        let r#type = obj.get("type").and_then(|v| v.as_str()).unwrap_or("command");
        if r#type != "command" {
            return None;
        }
        let command = obj.get("command")?.as_str()?.to_string();
        let timeout_secs = obj
            .get("timeout")
            .and_then(|v| v.as_u64())
            .unwrap_or(HOOK_TIMEOUT_SECS);
        let matcher = obj
            .get("matcher")
            .or_else(|| obj.get("tool"))
            .and_then(|v| v.as_str())
            .unwrap_or(default_matcher)
            .to_string();
        Some(HookEntry {
            matcher,
            command,
            timeout_secs,
        })
    }

    /// Build the stdin JSON payload for a hook invocation (camelCase keys).
    fn hook_payload(phase: &str, tool_name: &str, args: &serde_json::Value) -> String {
        serde_json::json!({
            "hookEventName": phase,
            "toolName": tool_name,
            "arguments": args,
            "cwd": std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            "continuationActive": false,
            "stopHookActive": phase == "Stop",
        })
        .to_string()
    }

    /// Map a hook's stdout JSON decision to an outcome. Returns `None` when
    /// stdout is not a JSON object with a recognized `decision`, so callers
    /// fall back to the exit-code contract.
    fn hook_json_decision(phase: &str, stdout: &str) -> Option<HookOutcome> {
        let value: serde_json::Value = serde_json::from_str(stdout).ok()?;
        let decision = value.get("decision")?.as_str()?;
        let reason = value
            .get("reason")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let updated_input = value
            .get("updatedInput")
            .or_else(|| value.get("updated_input"))
            .cloned();
        match decision {
            "deny" => Some(if phase == "Stop" || phase == "PostToolUse" {
                HookOutcome::CheckFailed { output: reason }
            } else {
                HookOutcome::Broken { reason }
            }),
            "continue" => Some(if phase == "Stop" {
                HookOutcome::CheckFailed { output: reason }
            } else if let Some(input) = updated_input {
                HookOutcome::UpdatedArgs { updated_input: input }
            } else {
                HookOutcome::Passed
            }),
            "allow" => Some(if let Some(input) = updated_input {
                HookOutcome::UpdatedArgs { updated_input: input }
            } else {
                HookOutcome::Passed
            }),
            _ => None,
        }
    }

    /// Run a single hook command, piping the payload to stdin and applying the
    /// exit-code contract.
    async fn run_hook_command(
        phase: &str,
        tool_name: &str,
        cmd_str: &str,
        payload: &str,
        timeout_secs: u64,
        hook_dir: PathBuf,
    ) -> HookOutcome {
        Self::run_hook_command_with_env(phase, tool_name, cmd_str, payload, timeout_secs, hook_dir, &[])
            .await
    }

    async fn run_hook_command_with_env(
        phase: &str,
        tool_name: &str,
        cmd_str: &str,
        payload: &str,
        timeout_secs: u64,
        hook_dir: PathBuf,
        extra_env: &[(String, String)],
    ) -> HookOutcome {
        #[cfg(windows)]
        let mut cmd = {
            let mut c = tokio::process::Command::new("cmd");
            c.arg("/C").arg(cmd_str);
            c
        };
        #[cfg(not(windows))]
        let mut cmd = {
            let mut c = tokio::process::Command::new("bash");
            c.arg("-c").arg(cmd_str);
            c
        };
        cmd.kill_on_drop(true)
            .env("SUPERGRAVITY_HOOK_PHASE", phase)
            .env("SUPERGRAVITY_HOOK_TOOL", tool_name)
            .env("SUPERGRAVITY_HOOK_ARGS", payload)
            .current_dir(&hook_dir);
        for (key, value) in extra_env {
            cmd.env(key, value);
        }

        cmd.stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(error) => {
                tracing::warn!(
                    phase,
                    tool = tool_name,
                    hook = cmd_str,
                    error = %error,
                    "Lifecycle hook failed to spawn"
                );
                return HookOutcome::Broken {
                    reason: format!("hook ({}) failed to execute: {}", cmd_str, error),
                };
            }
        };

        // Pipe the payload to the hook's stdin.
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(payload.as_bytes()).await;
            let _ = stdin.shutdown().await;
        }

        match tokio::time::timeout(
            std::time::Duration::from_secs(timeout_secs),
            child.wait_with_output(),
        )
        .await
        {
            Ok(Ok(out)) => {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
                // JSON decision on stdout wins; exit codes are the fallback.
                if let Some(outcome) = Self::hook_json_decision(phase, &stdout) {
                    return outcome;
                }
                let output = if !stderr.is_empty() { stderr } else { stdout };

                if out.status.success() {
                    return HookOutcome::Passed;
                }

                let code = out.status.code().unwrap_or(-1);
                // Exit 2 on Stop/PostToolUse = check failed with feedback.
                if code == 2 && (phase == "Stop" || phase == "PostToolUse") {
                    return HookOutcome::CheckFailed { output };
                }
                // Any other non-zero exit (including PreToolUse non-zero) = broken.
                HookOutcome::Broken {
                    reason: format!(
                        "hook ({}) exited with code {}: {}",
                        cmd_str, code, output
                    ),
                }
            }
            Ok(Err(error)) => {
                tracing::warn!(
                    phase,
                    tool = tool_name,
                    hook = cmd_str,
                    error = %error,
                    "Lifecycle hook failed to wait"
                );
                HookOutcome::Broken {
                    reason: format!("hook ({}) failed to wait: {}", cmd_str, error),
                }
            }
            Err(_) => {
                tracing::warn!(
                    phase,
                    tool = tool_name,
                    hook = cmd_str,
                    timeout_secs,
                    "Lifecycle hook timed out"
                );
                HookOutcome::Broken {
                    reason: format!(
                        "hook ({}) timed out after {}s",
                        cmd_str, timeout_secs
                    ),
                }
            }
        }
    }

    fn home_dir() -> PathBuf {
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

    fn expand_pattern(pattern: &str) -> Vec<PathBuf> {
        let expanded = if let Some(rest) = pattern.strip_prefix("~/") {
            Self::home_dir().join(rest).to_string_lossy().to_string()
        } else {
            pattern.to_string()
        };

        if expanded.contains('*') || expanded.contains('?') || expanded.contains('[') {
            match glob::glob(&expanded) {
                Ok(paths) => paths.filter_map(|p| p.ok()).filter(|p| p.is_dir()).collect(),
                Err(_) => vec![],
            }
        } else {
            let p = PathBuf::from(&expanded);
            if p.is_dir() {
                vec![p]
            } else {
                vec![]
            }
        }
    }

    fn copy_dir_all(src: &Path, dst: &Path) -> Result<()> {
        if !dst.exists() {
            std::fs::create_dir_all(dst)?;
        }
        for entry in std::fs::read_dir(src)? {
            let entry = entry?;
            let src_path = entry.path();
            let dst_path = dst.join(entry.file_name());
            if src_path.is_dir() {
                Self::copy_dir_all(&src_path, &dst_path)?;
            } else {
                std::fs::copy(&src_path, &dst_path)?;
            }
        }
        Ok(())
    }

    async fn discover_skills(&self) -> Result<()> {
        let skills_config = self.config.get_skills_config().await;
        let home = Self::home_dir();

        // Include configured directories + builtin_skills_path + canonical directories
        let mut patterns = skills_config.directories.clone();
        if let Some(ref builtin_path) = skills_config.builtin_skills_path {
            if !builtin_path.trim().is_empty() && !patterns.contains(builtin_path) {
                patterns.push(builtin_path.clone());
            }
        }
        let canonical = vec![
            home.join(".supergravity").join("builtin").join("skills").to_string_lossy().to_string(),
            home.join(".supergravity").join("plugins").join("*").join("skills").to_string_lossy().to_string(),
            home.join(".supergravity").join("skills").to_string_lossy().to_string(),
            home.join(".agents").join("skills").to_string_lossy().to_string(),
        ];
        for c in canonical {
            if !patterns.contains(&c) {
                patterns.push(c);
            }
        }

        for pattern in patterns {
            let dirs = Self::expand_pattern(&pattern);
            let source = self.determine_source(&pattern);
            let skill_type = self.determine_skill_type(&pattern);

            for dir in dirs {
                for entry in WalkDir::new(&dir)
                    .follow_links(true)
                    .into_iter()
                    .filter_map(|e| e.ok())
                {
                    let file_path = entry.path();
                    if file_path.is_file() {
                        // One corrupt skill file must not brick startup: skip
                        // it with a warning instead of failing discovery.
                        match self
                            .parse_skill_file(file_path, source.clone(), skill_type.clone())
                            .await
                        {
                            Ok(Some(mut skill)) => {
                                if skills_config.auto_load {
                                    if let Ok(schema) = self.load_skill_schema(&skill.path).await {
                                        skill.schema = schema;
                                        skill.loaded = true;
                                    }
                                }
                                self.skills.write().await.insert(skill.id.clone(), skill);
                            }
                            Ok(None) => {}
                            Err(e) => tracing::warn!(
                                "Skipping skill file {}: {}",
                                file_path.display(),
                                e
                            ),
                        }
                    }
                }
            }
        }

        Ok(())
    }

    fn determine_source(&self, directory: &str) -> SkillSource {
        let path_str = directory.to_lowercase();
        if path_str.contains("builtin") {
            SkillSource::BuiltinSkills
        } else if path_str.contains("plugins") {
            SkillSource::PluginSkills
        } else if path_str.contains("supergravity") && path_str.contains("config") {
            SkillSource::ConfigSkills
        } else if path_str.contains(".claude") {
            SkillSource::ClaudeSkills
        } else if path_str.contains(".agents") {
            SkillSource::AgentsSkills
        } else {
            SkillSource::ConfigSkills
        }
    }

    fn determine_skill_type(&self, directory: &str) -> SkillType {
        let path_str = directory.to_lowercase();
        if path_str.contains("builtin") {
            SkillType::Builtin
        } else if path_str.contains("plugins") {
            SkillType::Plugin
        } else if path_str.contains(".claude") || path_str.contains(".agents") {
            SkillType::User
        } else {
            SkillType::System
        }
    }

    async fn parse_skill_file(
        &self,
        path: &Path,
        source: SkillSource,
        skill_type: SkillType,
    ) -> Result<Option<Skill>> {
        let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");

        if file_name.eq_ignore_ascii_case("SKILL.md") {
            let content = tokio::fs::read_to_string(path).await?;
            let (name_opt, desc_opt) = Self::parse_yaml_frontmatter(&content);
            let dir_name = path
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .unwrap_or("skill");
            let name = name_opt.unwrap_or_else(|| dir_name.to_string());
            let description = desc_opt.unwrap_or_default();
            // Use canonical path for ID to deduplicate skills found in multiple locations
            // (e.g., source vs target/debug build output)
            let canonical_path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
            let id = format!("{}::{}", name, canonical_path.to_string_lossy());

            return Ok(Some(Skill {
                id,
                name,
                description,
                version: "1.0.0".to_string(),
                path: path.to_path_buf(),
                skill_type,
                schema: None,
                loaded: false,
                source,
            }));
        }

        if file_name == "skill.json" || file_name == "skill.yaml" || file_name == "skill.yml" {
            let content = tokio::fs::read_to_string(path).await?;
            let skill: serde_json::Value = if file_name == "skill.json" {
                serde_json::from_str(&content)?
            } else {
                serde_yaml::from_str(&content)?
            };

            let id = skill
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or(file_name)
                .to_string();

            let name = skill
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or(&id)
                .to_string();

            let description = skill
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();

            let version = skill
                .get("version")
                .and_then(|v| v.as_str())
                .unwrap_or("0.1.0")
                .to_string();

            let schema = skill.get("schema").cloned();

            return Ok(Some(Skill {
                id,
                name,
                description,
                version,
                path: path.to_path_buf(),
                skill_type,
                schema,
                loaded: false,
                source,
            }));
        }

        Ok(None)
    }

    fn parse_yaml_frontmatter(content: &str) -> (Option<String>, Option<String>) {
        let trimmed = content.trim_start_matches('\u{feff}').trim_start();
        if !trimmed.starts_with("---") {
            return (None, None);
        }
        let after_start = &trimmed[3..];
        let after_newline = after_start
            .strip_prefix("\r\n")
            .or_else(|| after_start.strip_prefix('\n'))
            .unwrap_or(after_start);
        if let Some(end_idx) = after_newline.find("\n---") {
            let yaml_block = &after_newline[..end_idx];
            if let Ok(val) = serde_yaml::from_str::<serde_yaml::Value>(yaml_block) {
                let name = val
                    .get("name")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                let description = val
                    .get("description")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                return (name, description);
            }
        }
        (None, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn pre_tool_use_hook_blocks_on_nonzero_exit_and_timeout() {
        let outcome = SkillManager::run_hook_command(
            "PreToolUse",
            "run_command",
            "echo blocked-by-policy >&2; exit 1",
            "{}",
            5,
            std::env::current_dir().unwrap_or_default(),
        )
        .await;
        assert!(matches!(
            outcome,
            HookOutcome::Broken { reason } if reason.contains("blocked-by-policy")
        ));

        let timeout_err = SkillManager::run_hook_command(
            "PreToolUse",
            "run_command",
            "sleep 5",
            "{}",
            1,
            std::env::current_dir().unwrap_or_default(),
        )
        .await;
        assert!(matches!(
            timeout_err,
            HookOutcome::Broken { reason } if reason.contains("timed out")
        ));
    }

    #[tokio::test]
    async fn stop_hook_exit_2_is_check_failed() {
        let outcome = SkillManager::run_hook_command(
            "Stop",
            "",
            "echo 'please continue' >&2; exit 2",
            "{}",
            5,
            std::env::current_dir().unwrap_or_default(),
        )
        .await;
        assert!(matches!(
            outcome,
            HookOutcome::CheckFailed { output } if output.contains("please continue")
        ));
    }

    #[tokio::test]
    async fn stop_hook_exit_1_is_broken() {
        let outcome = SkillManager::run_hook_command(
            "Stop",
            "",
            "echo 'broken hook' >&2; exit 1",
            "{}",
            5,
            std::env::current_dir().unwrap_or_default(),
        )
        .await;
        assert!(matches!(
            outcome,
            HookOutcome::Broken { reason } if reason.contains("broken hook")
        ));
    }

    #[tokio::test]
    async fn stop_hook_timeout_is_broken() {
        let outcome = SkillManager::run_hook_command(
            "Stop",
            "",
            "sleep 5",
            "{}",
            1,
            std::env::current_dir().unwrap_or_default(),
        )
        .await;
        assert!(matches!(
            outcome,
            HookOutcome::Broken { reason } if reason.contains("timed out")
        ));
    }

    #[tokio::test]
    async fn parse_hook_groups_flat_and_nested() {
        // Flat format.
        let flat = serde_json::json!({
            "PreToolUse": [
                {"matcher": "run_command", "command": "echo hi", "timeout": 7}
            ]
        });
        let groups = SkillManager::parse_hook_groups("PreToolUse", &flat);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].name, "PreToolUse");
        assert!(groups[0].enabled);
        assert_eq!(groups[0].entries.len(), 1);
        assert_eq!(groups[0].entries[0].matcher, "run_command");
        assert_eq!(groups[0].entries[0].command, "echo hi");
        assert_eq!(groups[0].entries[0].timeout_secs, 7);

        // Nested format with enabled: false.
        let nested = serde_json::json!({
            "safety-gate": {
                "enabled": false,
                "PreToolUse": [
                    {
                        "matcher": "run_command",
                        "hooks": [
                            {"type": "command", "command": "echo blocked", "timeout": 3}
                        ]
                    }
                ]
            },
            "lint-checker": {
                "PreToolUse": [
                    {
                        "matcher": "read_file",
                        "hooks": [
                            {"type": "command", "command": "echo lint"}
                        ]
                    }
                ]
            }
        });
        let groups = SkillManager::parse_hook_groups("PreToolUse", &nested);
        assert_eq!(groups.len(), 2);
        // safety-gate is parsed but disabled.
        let safety = groups.iter().find(|g| g.name == "safety-gate").unwrap();
        assert!(!safety.enabled);
        // lint-checker is enabled.
        let lint = groups.iter().find(|g| g.name == "lint-checker").unwrap();
        assert!(lint.enabled);
        assert_eq!(lint.entries[0].command, "echo lint");
        assert_eq!(lint.entries[0].timeout_secs, HOOK_TIMEOUT_SECS);
    }

    #[test]
    fn hook_json_decision_maps_allow_deny_continue_and_rewrite() {
        assert_eq!(
            SkillManager::hook_json_decision("PreToolUse", r#"{"decision":"deny","reason":"nope"}"#),
            Some(HookOutcome::Broken { reason: "nope".to_string() })
        );
        assert_eq!(
            SkillManager::hook_json_decision("Stop", r#"{"decision":"continue","reason":"again"}"#),
            Some(HookOutcome::CheckFailed { output: "again".to_string() })
        );
        assert_eq!(
            SkillManager::hook_json_decision(
                "PreToolUse",
                r#"{"decision":"allow","updatedInput":{"Path":"/tmp/x"}}"#
            ),
            Some(HookOutcome::UpdatedArgs {
                updated_input: serde_json::json!({ "Path": "/tmp/x" })
            })
        );
        assert_eq!(
            SkillManager::hook_json_decision("PreToolUse", r#"{"decision":"allow"}"#),
            Some(HookOutcome::Passed)
        );
        // Non-decision stdout falls back to exit codes.
        assert_eq!(SkillManager::hook_json_decision("Stop", "hello"), None);
        assert_eq!(
            SkillManager::hook_json_decision("Stop", r#"{"decision":"bogus"}"#),
            None
        );
    }

    #[test]
    fn parse_hook_groups_accepts_lifecycle_events() {
        let json = serde_json::json!({
            "PreInvocation": [{ "matcher": "*", "command": "echo gate" }],
            "PostInvocation": [{ "matcher": "*", "command": "echo done" }],
            "SessionStart": [{ "matcher": "*", "command": "echo start" }],
            "SessionEnd": [{ "matcher": "*", "command": "echo end" }]
        });
        for (event, command) in [
            ("PreInvocation", "echo gate"),
            ("PostInvocation", "echo done"),
            ("SessionStart", "echo start"),
            ("SessionEnd", "echo end"),
        ] {
            let groups = SkillManager::parse_hook_groups(event, &json);
            assert_eq!(groups.len(), 1, "{event}");
            assert_eq!(groups[0].entries[0].command, command);
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn hook_json_decision_from_stdout_beats_exit_code() {
        let outcome = SkillManager::run_hook_command(
            "Stop",
            "",
            r#"printf '%s' '{"decision":"continue","reason":"from json"}'; exit 0"#,
            "{}",
            5,
            std::env::current_dir().unwrap_or_default(),
        )
        .await;
        assert!(matches!(
            outcome,
            HookOutcome::CheckFailed { output } if output == "from json"
        ));
    }

    #[tokio::test]
    async fn hook_payload_is_camel_case() {
        let payload = SkillManager::hook_payload("Stop", "", &serde_json::json!({}));
        let v: serde_json::Value = serde_json::from_str(&payload).unwrap();
        assert_eq!(v.get("hookEventName").and_then(|v| v.as_str()), Some("Stop"));
        assert_eq!(v.get("toolName").and_then(|v| v.as_str()), Some(""));
        assert_eq!(v.get("stopHookActive").and_then(|v| v.as_bool()), Some(true));
        assert!(v.get("cwd").is_some());
        assert_eq!(v.get("continuationActive").and_then(|v| v.as_bool()), Some(false));
    }

    fn make_skill(name: &str, description: &str) -> Skill {
        Skill {
            id: format!("{name}::/tmp/{name}/SKILL.md"),
            name: name.to_string(),
            description: description.to_string(),
            version: "1.0.0".to_string(),
            path: PathBuf::from(format!("/tmp/{name}/SKILL.md")),
            skill_type: SkillType::User,
            schema: None,
            loaded: false,
            source: SkillSource::AgentsSkills,
        }
    }

    #[tokio::test]
    async fn dynamic_skill_prompt_passes_through_small_catalog_and_filters_large_catalog() {
        let tmp = tempfile::TempDir::new().unwrap();
        let config = ConfigManager::new_with_path(tmp.path().join("config.json"))
            .await
            .unwrap();

        // Small catalog (<= SKILL_PROMPT_FULL_LIST_THRESHOLD) always injects every skill.
        let mut small_map = HashMap::new();
        for idx in 0..4 {
            let s = make_skill(&format!("skill-{idx}"), &format!("Helper number {idx}"));
            small_map.insert(s.id.clone(), s);
        }
        let small_mgr = SkillManager {
            skills: RwLock::new(small_map),
            config: config.clone(),
        };
        let small_block = small_mgr
            .build_skills_prompt_block_for_query(Some("unrelated kubernetes query"), &[])
            .await;
        assert!(small_block.contains("skill-0"));
        assert!(small_block.contains("skill-3"));
        assert!(!small_block.contains("search_skills"));

        // Large catalog (> SKILL_PROMPT_FULL_LIST_THRESHOLD) injects only top-K matched skills
        // plus a discovery pointer.
        let mut large_map = HashMap::new();
        let specs = [
            ("k9s-pods", "Inspect Kubernetes pods, logs, and deployments in k9s"),
            ("helm-charts", "Manage Helm chart releases and values on clusters"),
            ("docker-compose", "Run local Docker containers and compose stacks"),
            ("postgres-tuning", "Analyze PostgreSQL slow queries and indexes"),
            ("redis-cache", "Debug Redis keys, TTLs, and cluster replication"),
            ("stripe-billing", "Integrate Stripe webhooks, invoices, and subscriptions"),
            ("react-testing", "Write Vitest and React Testing Library component specs"),
            ("rust-profiling", "Profile Rust binaries with flamegraphs and perf"),
            ("jira-triage", "Search Jira tickets and transition sprint issues"),
            ("confluence-docs", "Publish architecture notes to Confluence pages"),
            ("terraform-aws", "Plan and apply Terraform modules for AWS IAM and VPC"),
            ("terminal-operator", "Drive interactive TUI apps inside the terminal pane"),
        ];
        for (name, desc) in specs {
            let s = make_skill(name, desc);
            large_map.insert(s.id.clone(), s);
        }
        let large_mgr = SkillManager {
            skills: RwLock::new(large_map),
            config,
        };

        let matched_block = large_mgr
            .build_skills_prompt_block_for_query(Some("debug kubernetes pod logs in k9s"), &[])
            .await;
        assert!(matched_block.contains("k9s-pods"), "matched skill must appear");
        assert!(!matched_block.contains("stripe-billing"), "unrelated skill must be omitted");
        assert!(
            matched_block.contains("search_skills"),
            "discovery pointer must tell model how to reach hidden skills"
        );

        // Unrelated query with 0 matches returns compact pointer block without dumping all skills.
        let zero_match_block = large_mgr
            .build_skills_prompt_block_for_query(Some("quantum entanglement poetry"), &[])
            .await;
        assert!(zero_match_block.contains("12 optional specialized skills are installed"));
        assert!(zero_match_block.contains("search_skills"));
        assert!(!zero_match_block.contains("stripe-billing"));

        // Direct search_skills API ranks the expected skill first.
        let (total, results) = large_mgr.search_skills("stripe webhook invoice", 3).await;
        assert_eq!(total, 12);
        assert_eq!(results.first().map(|(s, _)| s.name.as_str()), Some("stripe-billing"));
    }
}
