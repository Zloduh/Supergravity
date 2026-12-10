use std::collections::HashSet;
use std::path::{Path, PathBuf};

use supergravity::config::{ConfigManager, SkillsConfig};
use supergravity::skills::SkillManager;
use tempfile::TempDir;

static TEST_ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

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
    assert_eq!(names.len(), 18, "unexpected bundled-skill count: {names:?}");

    assert!(!installed.join("native_swarm").exists());
    assert!(!installed.join("swarm_monitor").exists());
    assert!(!installed.join("agy-customizations").exists());
    assert!(!installed.join("supergravity-expert").exists());
    assert!(!installed.join("supergravity_guide").exists());
    assert!(installed.join("swarm/SKILL.md").is_file());
    assert!(installed.join("browser-debugging/SKILL.md").is_file());
    assert!(installed.join("session-continuity/SKILL.md").is_file());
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
    let frontmatter_names: Vec<_> = builtin_skills.iter().map(|skill| skill.name.clone()).collect();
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
    assert!(frontmatter_names.contains(&"handwritten-local".to_string()));
    assert!(
        builtin_skills.iter().all(|skill| !skill.description.trim().is_empty()),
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
