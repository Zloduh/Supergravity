use supergravity::config::ConfigManager;
use supergravity::skills::SkillManager;

static TEST_ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Verifies the rewritten seeding logic:
/// - fresh home dir gets bundled skills seeded from resources/builtin-skills
/// - re-running seeding preserves user edits (copy-if-missing)
/// - deleting one skill dir causes only that skill to be re-seeded on next launch
#[tokio::test]
async fn seeding_copies_bundled_skills_and_preserves_user_edits() {
    let _guard = TEST_ENV_LOCK.lock().await;
    let tmp = tempfile::TempDir::new().unwrap();
    let home = tmp.path().join("isolated_home");
    let cfg_path = tmp.path().join("config.toml");

    std::env::set_var("SUPERGRAVITY_HOME_DIR", &home);

    // First launch: seed everything.
    let config = ConfigManager::new_with_path(&cfg_path).await.unwrap();
    let _sm = SkillManager::new(config).await.unwrap();
    let dest = home.join(".supergravity").join("builtin").join("skills");
    let seeded: Vec<String> = std::fs::read_dir(&dest)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    assert!(
        seeded.contains(&"supergravity-expert".to_string()),
        "supergravity-expert should be seeded, got: {seeded:?}"
    );
    assert!(
        dest.join("supergravity-expert").join("SKILL.md").is_file(),
        "seeded skill must contain SKILL.md"
    );

    // User edits a seeded skill.
    let edited = dest.join("supergravity-expert").join("SKILL.md");
    std::fs::write(
        &edited,
        "---\nname: supergravity-expert\ndescription: user edited\n---\n",
    )
    .unwrap();

    // Second launch: user edit preserved.
    let config2 = ConfigManager::new_with_path(&cfg_path).await.unwrap();
    let _sm2 = SkillManager::new(config2).await.unwrap();
    let content = std::fs::read_to_string(&edited).unwrap();
    assert!(
        content.contains("user edited"),
        "user edit must survive re-seeding"
    );

    // Delete one skill dir; next launch re-seeds it.
    std::fs::remove_dir_all(dest.join("supergravity-expert")).unwrap();
    let config3 = ConfigManager::new_with_path(&cfg_path).await.unwrap();
    let _sm3 = SkillManager::new(config3).await.unwrap();
    assert!(
        dest.join("supergravity-expert").join("SKILL.md").is_file(),
        "deleted skill must be re-seeded on next launch"
    );

    std::env::remove_var("SUPERGRAVITY_HOME_DIR");
}