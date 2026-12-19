use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde_json::Value;
use supergravity::config::{ConfigManager, SkillsConfig};
use supergravity::skills::SkillManager;
use tempfile::TempDir;

static TEST_ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Debug, PartialEq, Eq)]
struct ToolManifestEntry {
    parameters: std::collections::HashMap<String, bool>,
    gate: String,
}

fn matching_brace(source: &str, open_index: usize) -> usize {
    let bytes = source.as_bytes();
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;

    for (index, byte) in bytes.iter().enumerate().skip(open_index) {
        if in_string {
            if escaped {
                escaped = false;
            } else if *byte == b'\\' {
                escaped = true;
            } else if *byte == b'"' {
                in_string = false;
            }
            continue;
        }

        match *byte {
            b'"' => in_string = true,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return index;
                }
            }
            _ => {}
        }
    }

    panic!("unmatched opening brace in tool schema");
}

fn remove_json_trailing_commas(source: &str) -> String {
    let bytes = source.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut in_string = false;
    let mut escaped = false;
    let mut index = 0;

    while index < bytes.len() {
        let byte = bytes[index];
        if in_string {
            output.push(byte);
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            index += 1;
            continue;
        }

        if byte == b'"' {
            in_string = true;
        } else if byte == b',' {
            let mut next = index + 1;
            while next < bytes.len() && bytes[next].is_ascii_whitespace() {
                next += 1;
            }
            if next < bytes.len() && matches!(bytes[next], b'}' | b']') {
                index += 1;
                continue;
            }
        }

        output.push(byte);
        index += 1;
    }

    String::from_utf8(output).unwrap()
}

fn collect_schema_parameters(
    schema: &Value,
    prefix: &str,
    parameters: &mut std::collections::HashMap<String, bool>,
) {
    let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
        return;
    };
    let required: HashSet<&str> = schema
        .get("required")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();

    for (name, property_schema) in properties {
        let path = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}.{name}")
        };
        parameters.insert(path.clone(), required.contains(name.as_str()));
        collect_schema_parameters(property_schema, &path, parameters);
        if let Some(items) = property_schema.get("items") {
            collect_schema_parameters(items, &format!("{path}[]"), parameters);
        }
    }
}

fn parse_tool_definitions(source: &str) -> std::collections::HashMap<String, ToolManifestEntry> {
    let function_start = source
        .find("async fn build_tool_definitions(")
        .expect("build_tool_definitions not found");
    let function_end = source[function_start..]
        .find("\n    pub(super) fn tool_def(")
        .map(|offset| function_start + offset)
        .expect("build_tool_definitions end not found");
    let function = &source[function_start..function_end];
    let write_if = function
        .find("if enable_write {")
        .expect("enable_write tool gate not found");
    let write_open = function[write_if..]
        .find('{')
        .map(|offset| write_if + offset)
        .unwrap();
    let write_close = matching_brace(function, write_open);
    let tool_call = "Self::tool_def(";
    let schema_marker = "serde_json::json!(";
    let mut definitions = std::collections::HashMap::new();

    for (call_index, _) in function.match_indices(tool_call) {
        let args = function[call_index + tool_call.len()..].trim_start();
        let Some(name_args) = args.strip_prefix('"') else {
            continue;
        };
        let name_end = name_args
            .find('"')
            .expect("tool definition has an unterminated name");
        let name = name_args[..name_end].to_string();
        let next_call = function[call_index + tool_call.len()..]
            .find(tool_call)
            .map(|offset| call_index + tool_call.len() + offset)
            .unwrap_or(function.len());
        let call_source = &function[call_index..next_call];
        let schema_start = call_source
            .find(schema_marker)
            .map(|offset| offset + call_source[offset..].find('{').unwrap())
            .expect("tool definition has no JSON schema");
        let schema_end = matching_brace(call_source, schema_start);
        let schema_source = remove_json_trailing_commas(&call_source[schema_start..=schema_end]);
        let schema: Value = serde_json::from_str(&schema_source)
            .unwrap_or_else(|error| panic!("invalid schema for {name}: {error}"));
        let mut parameters = std::collections::HashMap::new();
        collect_schema_parameters(&schema, "", &mut parameters);
        assert!(
            definitions
                .insert(
                    name.clone(),
                    ToolManifestEntry {
                        parameters,
                        gate: if (write_open..=write_close).contains(&call_index) {
                            "enable_write".to_string()
                        } else {
                            "always".to_string()
                        },
                    },
                )
                .is_none(),
            "duplicate tool definition: {name}"
        );
    }

    definitions
}

fn parse_inline_code_values(cell: &str) -> HashSet<String> {
    let mut values = HashSet::new();
    let mut parts = cell.split('`');
    while parts.next().is_some() {
        if let Some(value) = parts.next() {
            values.insert(value.to_string());
        }
    }
    values
}

fn parse_skill_tool_table(skill: &str) -> std::collections::HashMap<String, ToolManifestEntry> {
    let mut entries = std::collections::HashMap::new();

    for line in skill.lines().filter(|line| line.trim().starts_with('|')) {
        let columns: Vec<_> = line
            .trim()
            .trim_matches('|')
            .split('|')
            .map(str::trim)
            .collect();
        if columns.len() != 4
            || columns[0] == "Tool"
            || columns[0]
                .chars()
                .all(|character| matches!(character, '-' | ':' | ' '))
        {
            continue;
        }

        let name = columns[0].trim_matches('`').to_string();
        let mut parameters = std::collections::HashMap::new();
        for (cell, required) in [(columns[1], true), (columns[2], false)] {
            for parameter in parse_inline_code_values(cell) {
                assert!(
                    parameters.insert(parameter.clone(), required).is_none(),
                    "{parameter} for {name} is listed as both required and optional"
                );
            }
        }
        let gate = columns[3].trim_matches('`').to_string();
        assert!(
            entries
                .insert(name.clone(), ToolManifestEntry { parameters, gate })
                .is_none(),
            "duplicate manifest row for {name}"
        );
    }

    entries
}

struct TestEnvRestore {
    home: Option<std::ffi::OsString>,
    offline: Option<std::ffi::OsString>,
}

impl Drop for TestEnvRestore {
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

async fn isolated_config(path: &Path) -> std::sync::Arc<ConfigManager> {
    let config = ConfigManager::new_with_path(path).await.unwrap();
    config
        .set_skills_config(SkillsConfig {
            directories: vec![],
            auto_load: false,
            builtin_skills_path: None,
        })
        .await
        .unwrap();
    config
}

fn bundled_skill_directories() -> Vec<String> {
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources")
        .join("builtin-skills");
    let mut names: Vec<_> = std::fs::read_dir(source)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().is_dir())
        .filter(|entry| {
            ["SKILL.md", "skill.json", "skill.yaml", "skill.yml"]
                .iter()
                .any(|manifest| entry.path().join(manifest).is_file())
        })
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn bundled_skills_reconcile_authoritatively_without_pruning_user_roots() {
    let _guard = TEST_ENV_LOCK.lock().await;
    let _env = TestEnvRestore {
        home: std::env::var_os("SUPERGRAVITY_HOME_DIR"),
        offline: std::env::var_os("SUPERGRAVITY_OFFLINE_NO_DISCOVER"),
    };
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("isolated-home");
    std::env::set_var("SUPERGRAVITY_HOME_DIR", &home);
    std::env::remove_var("SUPERGRAVITY_OFFLINE_NO_DISCOVER");

    let builtin_root = home.join(".supergravity").join("builtin");
    let installed = builtin_root.join("skills");
    std::fs::create_dir_all(installed.join("native_swarm")).unwrap();
    std::fs::write(
        installed.join("native_swarm").join("SKILL.md"),
        "---\nname: swarm\ndescription: obsolete\n---\n",
    )
    .unwrap();
    std::fs::create_dir_all(installed.join("conversations")).unwrap();
    std::fs::write(
        installed.join("conversations").join("SKILL.md"),
        "---\nname: conversations\ndescription: stale installed copy\n---\n",
    )
    .unwrap();
    std::fs::create_dir_all(installed.join("handwritten-local")).unwrap();
    std::fs::write(
        installed.join("handwritten-local").join("SKILL.md"),
        "---\nname: handwritten-local\ndescription: user-created builtin skill\n---\n",
    )
    .unwrap();

    let global_user_skill = home.join(".supergravity/skills/private-skill");
    std::fs::create_dir_all(&global_user_skill).unwrap();
    std::fs::write(
        global_user_skill.join("SKILL.md"),
        "---\nname: private-skill\ndescription: user skill\n---\n",
    )
    .unwrap();
    let agents_user_skill = home.join(".agents/skills/agents-skill");
    std::fs::create_dir_all(&agents_user_skill).unwrap();
    std::fs::write(
        agents_user_skill.join("SKILL.md"),
        "---\nname: agents-skill\ndescription: agents skill\n---\n",
    )
    .unwrap();

    let config = isolated_config(&tmp.path().join("config.toml")).await;
    let manager = SkillManager::new(config).await.unwrap();
    let names = bundled_skill_directories();
    assert_eq!(names.len(), 21, "unexpected bundled-skill count: {names:?}");

    assert!(!installed.join("native_swarm").exists());
    assert!(!installed.join("swarm_monitor").exists());
    assert!(!installed.join("agy-customizations").exists());
    assert!(!installed.join("supergravity-expert").exists());
    assert!(!installed.join("supergravity_guide").exists());
    assert!(installed.join("swarm/SKILL.md").is_file());
    assert!(installed.join("browser-debugging/SKILL.md").is_file());
    assert!(installed.join("embedded-browser/SKILL.md").is_file());
    assert!(installed.join("session-continuity/SKILL.md").is_file());
    assert!(installed.join("internal-tools/SKILL.md").is_file());
    assert!(installed.join("coop-terminal/SKILL.md").is_file());
    assert!(
        installed.join("handwritten-local/SKILL.md").is_file(),
        "unknown custom directories inside the builtin root are not pruned"
    );
    assert!(global_user_skill.join("SKILL.md").is_file());
    assert!(agents_user_skill.join("SKILL.md").is_file());
    assert!(builtin_root.join("skills-manifest.json").is_file());

    let source_conversations = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources/builtin-skills/conversations/SKILL.md");
    assert_eq!(
        std::fs::read_to_string(installed.join("conversations/SKILL.md")).unwrap(),
        std::fs::read_to_string(source_conversations).unwrap(),
        "a shipped skill overwrites an outdated installed copy"
    );

    let builtin_skills = manager.list_skills(Some("builtin"), None).await;
    let frontmatter_names: Vec<_> = builtin_skills
        .iter()
        .map(|skill| skill.name.clone())
        .collect();
    let unique_names: HashSet<_> = frontmatter_names.iter().collect();
    let description_chars: usize = builtin_skills
        .iter()
        .map(|skill| skill.description.chars().count())
        .sum();
    assert_eq!(
        unique_names.len(),
        frontmatter_names.len(),
        "duplicate skill names: {frontmatter_names:?}"
    );
    assert!(frontmatter_names.contains(&"swarm".to_string()));
    assert!(frontmatter_names.contains(&"browser-debugging".to_string()));
    assert!(frontmatter_names.contains(&"customizations".to_string()));
    assert!(frontmatter_names.contains(&"supergravity".to_string()));
    assert!(frontmatter_names.contains(&"session-continuity".to_string()));
    assert!(frontmatter_names.contains(&"internal-tools".to_string()));
    assert!(frontmatter_names.contains(&"coop-terminal".to_string()));
    assert!(frontmatter_names.contains(&"handwritten-local".to_string()));
    assert!(
        builtin_skills
            .iter()
            .all(|skill| !skill.description.trim().is_empty()),
        "every seeded skill must have parseable, non-empty frontmatter"
    );
    assert!(
        description_chars <= 10_000,
        "built-in prompt descriptions cost {description_chars} chars; expected at most 10,000"
    );

    let edited_shipped_skill = installed.join("supergravity/SKILL.md");
    std::fs::write(&edited_shipped_skill, "local edit").unwrap();
    let config = isolated_config(&tmp.path().join("config.toml")).await;
    let _manager = SkillManager::new(config).await.unwrap();
    assert_eq!(
        std::fs::read_to_string(edited_shipped_skill).unwrap(),
        std::fs::read_to_string(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("resources/builtin-skills/supergravity/SKILL.md")
        )
        .unwrap(),
        "repo-authoritative migration replaces edits to shipped builtins"
    );

    std::fs::remove_dir_all(installed.join("session-continuity")).unwrap();
    let config = isolated_config(&tmp.path().join("config.toml")).await;
    let _manager = SkillManager::new(config).await.unwrap();
    assert!(
        installed.join("session-continuity/SKILL.md").is_file(),
        "a missing shipped skill is restored on the next launch"
    );
    assert!(global_user_skill.join("SKILL.md").is_file());
    assert!(agents_user_skill.join("SKILL.md").is_file());
}

#[test]
fn internal_tools_manifest_matches_agent_tool_definitions() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let skill_path = root.join("resources/builtin-skills/internal-tools/SKILL.md");
    let skill = std::fs::read_to_string(&skill_path).unwrap_or_else(|error| {
        panic!(
            "missing internal-tools skill at {}: {error}",
            skill_path.display()
        )
    });
    let frontmatter = skill
        .strip_prefix("---\n")
        .and_then(|body| body.split_once("\n---"))
        .map(|(yaml, _)| yaml)
        .expect("internal-tools frontmatter is missing or unterminated");
    let frontmatter: Value =
        serde_yaml::from_str(frontmatter).expect("internal-tools frontmatter is unparseable");
    assert_eq!(
        frontmatter.get("name").and_then(Value::as_str),
        Some("internal-tools"),
        "internal-tools skill frontmatter must identify this skill"
    );
    assert!(
        frontmatter
            .get("description")
            .and_then(Value::as_str)
            .is_some_and(|description| !description.trim().is_empty()),
        "internal-tools skill description must be non-empty"
    );

    let source_path = root.join("src/agent/tool_defs.rs");
    let source = std::fs::read_to_string(&source_path)
        .unwrap_or_else(|error| panic!("could not read {}: {error}", source_path.display()));
    let source_definitions = parse_tool_definitions(&source);
    let manifest_definitions = parse_skill_tool_table(&skill);
    assert_eq!(source_definitions.len(), 38, "unexpected static tool count");
    assert_eq!(
        source_definitions, manifest_definitions,
        "internal-tools table must match every tool, parameter, required flag, and gate in build_tool_definitions"
    );
    assert_eq!(
        source_definitions
            .values()
            .filter(|definition| definition.gate == "always")
            .count(),
        23,
        "the always-present tool group changed"
    );
    assert_eq!(
        source_definitions
            .values()
            .filter(|definition| definition.gate == "enable_write")
            .count(),
        15,
        "the enable_write tool group changed"
    );
    let normalized_skill = skill.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        normalized_skill.contains(
            "`mcp__<server>__<tool>` entries are added dynamically only when `enable_mcp` is true"
        ),
        "the manifest must document dynamic MCP tool gating"
    );
    assert!(
        source.contains("if enable_mcp {") && source.contains("format!(\"mcp__{}__{}\""),
        "MCP tools should still be dynamically gated by enable_mcp"
    );
}

#[tokio::test]
async fn offline_mode_skips_builtin_skill_seeding() {
    let _guard = TEST_ENV_LOCK.lock().await;
    let _env = TestEnvRestore {
        home: std::env::var_os("SUPERGRAVITY_HOME_DIR"),
        offline: std::env::var_os("SUPERGRAVITY_OFFLINE_NO_DISCOVER"),
    };
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("offline-home");
    std::env::set_var("SUPERGRAVITY_HOME_DIR", &home);
    std::env::set_var("SUPERGRAVITY_OFFLINE_NO_DISCOVER", "1");
    let config = isolated_config(&tmp.path().join("offline-config.toml")).await;

    let _manager = SkillManager::new(config).await.unwrap();
    assert!(
        !home.join(".supergravity/builtin/skills").exists(),
        "offline mode must not seed or prune built-in skills"
    );
}
