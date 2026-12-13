use tempfile::TempDir;

use supergravity::config::ConfigManager;
use supergravity::skills::SkillManager;

static TEST_ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[tokio::test]
async fn corrupt_skill_file_is_skipped_not_fatal_to_startup() {
    let _guard = TEST_ENV_LOCK.lock().await;
    let tmp = TempDir::new().unwrap();
    let cfg_path = tmp.path().join("config.toml");
    let home_dir = tmp.path().join("isolated_home");
    let skills_root = home_dir.join(".supergravity").join("skills");

    let good_dir = skills_root.join("good-skill");
    tokio::fs::create_dir_all(&good_dir).await.unwrap();
    tokio::fs::write(
        good_dir.join("SKILL.md"),
        "---\nname: good-skill\ndescription: A healthy skill\n---\n# Good\nBody.\n",
    )
    .await
    .unwrap();

    // A directory whose SKILL.md is fine but whose skill.json is corrupt:
    // discovery must skip the bad file and keep everything else.
    let bad_dir = skills_root.join("bad-skill");
    tokio::fs::create_dir_all(&bad_dir).await.unwrap();
    tokio::fs::write(
        bad_dir.join("SKILL.md"),
        "---\nname: bad-skill\ndescription: Sibling of a corrupt manifest\n---\n# Bad\nBody.\n",
    )
    .await
    .unwrap();
    tokio::fs::write(bad_dir.join("skill.json"), "{ not valid json")
        .await
        .unwrap();

    std::env::set_var("SUPERGRAVITY_HOME_DIR", &home_dir);
    std::env::set_var("SUPERGRAVITY_OFFLINE_NO_DISCOVER", "1");
    let config = ConfigManager::new_with_path(&cfg_path).await.unwrap();
    config
        .update(|c| {
            c.skills.directories = vec![skills_root.to_string_lossy().to_string()];
            c.skills.auto_load = false;
        })
        .await
        .unwrap();

    let sm = SkillManager::new(config).await.unwrap();
    let skills = sm.list_skills(None, None).await;
    assert!(
        skills.iter().any(|s| s.name == "good-skill"),
        "healthy skill must still be discovered"
    );
    assert!(
        skills.iter().any(|s| s.name == "bad-skill"),
        "the valid SKILL.md next to the corrupt skill.json must still load"
    );

    std::env::remove_var("SUPERGRAVITY_HOME_DIR");
    std::env::remove_var("SUPERGRAVITY_OFFLINE_NO_DISCOVER");
}