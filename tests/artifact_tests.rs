use tempfile::TempDir;

use supergravity::agent::AgentEngine;
use supergravity::config::ConfigManager;
use supergravity::llm::LLMProviderManager;
use supergravity::mcp::MCPClientManager;
use supergravity::skills::SkillManager;
use supergravity::terminal::TerminalManager;
use std::sync::Arc;

static ARTIFACT_TEST_ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn brain_dir(home: &std::path::Path, conv_id: &str) -> std::path::PathBuf {
    home.join(".supergravity").join("brain").join(conv_id)
}

async fn with_engine<F, Fut>(f: F)
where
    F: FnOnce(Arc<AgentEngine>, std::path::PathBuf, String) -> Fut,
    Fut: std::future::Future<Output = ()> + Send,
{
    let _guard = ARTIFACT_TEST_ENV_LOCK.lock().await;
    let tmp = TempDir::new().unwrap();
    std::env::set_var("SUPERGRAVITY_HOME_DIR", tmp.path());
    let cfg_path = tmp.path().join("config.toml");
    let config = ConfigManager::new_with_path(&cfg_path).await.unwrap();
    let llm = LLMProviderManager::new_offline(config.clone()).await.unwrap();
    let mcp = MCPClientManager::new(config.clone()).await.unwrap();
    let skills = SkillManager::new(config.clone()).await.unwrap();
    let term = TerminalManager::new(config.clone()).await.unwrap();
    let agent = AgentEngine::new(config.clone(), llm, mcp, skills, term)
        .await
        .unwrap();
    let conv = agent
        .create_conversation(Some("artifact test".to_string()), None, None)
        .await
        .unwrap();
    f(agent, tmp.path().to_path_buf(), conv.id).await;
}

fn write_brain_file(home: &std::path::Path, conv_id: &str, name: &str, content: &str) {
    let path = brain_dir(&home, conv_id).join(name);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(&path, content).unwrap();
}

#[tokio::test]
async fn list_artifacts_excludes_trash_and_uploads_by_default() {
    with_engine(|agent, home, conv_id| async move {
        write_brain_file(&home, &conv_id, "plan.md", "# Plan\n");
        write_brain_file(&home, &conv_id, "_trash/old.md", "# Old\n");
        write_brain_file(&home, &conv_id, "uploads/img.png", "fake");

        let artifacts = agent.list_artifacts(&conv_id, None).await.unwrap();
        let names: Vec<_> = artifacts.iter().map(|a| a.name.as_str()).collect();
        assert!(names.contains(&"plan.md"));
        assert!(!names.iter().any(|n| n.starts_with("old.md")));
        assert!(!names.iter().any(|n| *n == "img.png"));
    })
    .await;
}

#[tokio::test]
async fn list_artifacts_include_trash_param_works() {
    with_engine(|agent, home, conv_id| async move {
        write_brain_file(&home, &conv_id, "_trash/old.md", "# Old\n");

        let default = agent.list_artifacts(&conv_id, None).await.unwrap();
        assert!(default.iter().all(|a| !a.is_trashed));

        let with_trash = agent.list_artifacts(&conv_id, Some(true)).await.unwrap();
        assert!(with_trash.iter().any(|a| a.name == "old.md" && a.is_trashed));
    })
    .await;
}

#[tokio::test]
async fn list_artifacts_enriches_summary_kind_language() {
    with_engine(|agent, home, conv_id| async move {
        write_brain_file(&home, &conv_id, "notes.md", "# Hello World\nthis is a note\n");
        write_brain_file(&home, &conv_id, "main.rs", "fn main() {}\n");

        let artifacts = agent.list_artifacts(&conv_id, None).await.unwrap();
        let notes = artifacts.iter().find(|a| a.name == "notes.md").unwrap();
        assert_eq!(notes.kind, "markdown");
        assert_eq!(notes.language, Some("markdown".to_string()));
        assert!(notes.summary.contains("Hello World"));

        let main = artifacts.iter().find(|a| a.name == "main.rs").unwrap();
        assert_eq!(main.kind, "code");
        assert_eq!(main.language, Some("rust".to_string()));
    })
    .await;
}

#[tokio::test]
async fn save_upload_creates_file_in_uploads_dir() {
    with_engine(|agent, home, conv_id| async move {
        let info = agent
            .save_upload_to_brain(
                &conv_id,
                "cat.png",
                "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==",
            )
            .await
            .unwrap();
        assert!(info.is_upload);
        assert!(info.path.contains("uploads"));
        assert_eq!(info.name, "cat.png");
        assert_eq!(info.kind, "image");
        assert!(brain_dir(&home, &conv_id)
            .join("uploads")
            .join("cat.png")
            .is_file());
    })
    .await;
}

#[tokio::test]
async fn move_to_trash_creates_trashinfo_sidecar() {
    with_engine(|agent, home, conv_id| async move {
        write_brain_file(&home, &conv_id, "todo.md", "# Todo\n");
        let dir = brain_dir(&home, &conv_id);
        let src = dir.join("todo.md");

        let trash_path = agent
            .move_artifact_to_trash(&conv_id, &src.to_string_lossy())
            .await
            .unwrap();
        assert!(!src.is_file());
        let trash_path = std::path::Path::new(&trash_path);
        assert!(trash_path.is_file());
        assert!(trash_path.parent().unwrap().ends_with("_trash"));
        let trashinfo = trash_path.with_extension("trashinfo");
        assert!(trashinfo.is_file());
        let content = tokio::fs::read_to_string(&trashinfo).await.unwrap();
        assert!(content.contains("original_path"));
    })
    .await;
}

#[tokio::test]
async fn restore_artifact_moves_back_to_original() {
    with_engine(|agent, home, conv_id| async move {
        write_brain_file(&home, &conv_id, "todo.md", "# Todo\n");
        let dir = brain_dir(&home, &conv_id);
        let src = dir.join("todo.md");

        let trash_path = agent
            .move_artifact_to_trash(&conv_id, &src.to_string_lossy())
            .await
            .unwrap();
        let restored = agent.restore_artifact(&conv_id, &trash_path).await.unwrap();
        assert!(dir.join("todo.md").is_file());
        assert_eq!(restored, dir.join("todo.md").to_string_lossy().to_string());
        let trash_path = std::path::Path::new(&trash_path);
        assert!(!trash_path.with_extension("trashinfo").is_file());
    })
    .await;
}

#[tokio::test]
async fn empty_trash_deletes_all_trashed_files() {
    with_engine(|agent, home, conv_id| async move {
        write_brain_file(&home, &conv_id, "_trash/a.md", "# A\n");
        write_brain_file(&home, &conv_id, "_trash/b.md", "# B\n");

        let count = agent.empty_trash(&conv_id).await.unwrap();
        assert_eq!(count, 2);
        let dir = brain_dir(&home, &conv_id);
        assert!(!dir.join("_trash").join("a.md").is_file());
        assert!(!dir.join("_trash").join("b.md").is_file());
    })
    .await;
}

#[tokio::test]
async fn janitor_respects_max_brain_dir_mb() {
    with_engine(|agent, home, conv_id| async move {
        agent
            .config()
            .update(|c| c.workspace.max_brain_dir_mb = 0)
            .await
            .unwrap();
        write_brain_file(&home, &conv_id, "_trash/old.md", "# Old\n");
        write_brain_file(&home, &conv_id, "uploads/keep.txt", "keep me\n");

        agent.run_janitor().await.unwrap();
        let dir = brain_dir(&home, &conv_id);
        assert!(!dir.join("_trash").join("old.md").is_file());
        assert!(!dir.join("uploads").join("keep.txt").is_file());
    })
    .await;
}

#[tokio::test]
async fn restore_artifact_rejects_sidecar_escaping_through_missing_dirs() {
    with_engine(|agent, home, conv_id| async move {
        write_brain_file(&home, &conv_id, "_trash/123_evil.md", "pwned");
        write_brain_file(
            &home,
            &conv_id,
            "_trash/123_evil.trashinfo",
            r#"{"original_path":"x/y/../../../../../escaped.md"}"#,
        );
        let trash = brain_dir(&home, &conv_id).join("_trash/123_evil.md");
        let res = agent.restore_artifact(&conv_id, &trash.to_string_lossy()).await;
        assert!(res.is_err(), "escape must be rejected: {res:?}");
        assert!(!home.join("escaped.md").exists());
        assert!(trash.exists());
    })
    .await;
}

#[tokio::test]
async fn restore_artifact_rejects_source_outside_trash() {
    with_engine(|agent, home, conv_id| async move {
        let outside = home.join("outside.md");
        std::fs::write(&outside, "keep").unwrap();
        let res = agent.restore_artifact(&conv_id, &outside.to_string_lossy()).await;
        assert!(res.is_err());
        assert!(outside.exists());
    })
    .await;
}

#[tokio::test]
async fn move_artifact_to_workspace_moves_copies_creates_subdirs_and_guards_conflicts() {
    with_engine(|agent, home, conv_id| async move {
        let workspace = home.join("my_project");
        std::fs::create_dir_all(&workspace).unwrap();

        // 1. Move into a nested workspace subfolder (auto-creates parent dirs) and removes brain copy.
        write_brain_file(&home, &conv_id, "plan.md", "# Plan v1\n");
        let src1 = brain_dir(&home, &conv_id).join("plan.md");
        let moved = agent
            .move_artifact_to_workspace(
                &conv_id,
                &src1.to_string_lossy(),
                &workspace.to_string_lossy(),
                "docs/plans/plan.md",
                false,
                false,
            )
            .await
            .unwrap();
        let moved_path = std::path::PathBuf::from(&moved);
        assert!(moved_path.exists());
        assert!(!src1.exists(), "move should remove source from brain dir");
        assert_eq!(std::fs::read_to_string(&moved_path).unwrap(), "# Plan v1\n");

        // 2. Conflict without overwrite must fail cleanly without clobbering existing file.
        write_brain_file(&home, &conv_id, "plan_v2.md", "# Plan v2\n");
        let src2 = brain_dir(&home, &conv_id).join("plan_v2.md");
        let conflict = agent
            .move_artifact_to_workspace(
                &conv_id,
                &src2.to_string_lossy(),
                &workspace.to_string_lossy(),
                "docs/plans/plan.md",
                false,
                false,
            )
            .await;
        assert!(conflict.is_err(), "conflict should be rejected");
        assert!(conflict.unwrap_err().to_string().contains("already exists"));
        assert_eq!(std::fs::read_to_string(&moved_path).unwrap(), "# Plan v1\n");
        assert!(src2.exists(), "source must remain intact on conflict");

        // 3. keep_copy=true + overwrite=true overwrites target and retains brain source.
        agent
            .move_artifact_to_workspace(
                &conv_id,
                &src2.to_string_lossy(),
                &workspace.to_string_lossy(),
                "docs/plans/plan.md",
                true,
                true,
            )
            .await
            .unwrap();
        assert_eq!(std::fs::read_to_string(&moved_path).unwrap(), "# Plan v2\n");
        assert!(src2.exists(), "keep_copy=true must keep source in brain dir");

        // 4. Path traversal (`..`) and sources outside conversation brain must be rejected.
        let escape = agent
            .move_artifact_to_workspace(
                &conv_id,
                &src2.to_string_lossy(),
                &workspace.to_string_lossy(),
                "../escaped.md",
                false,
                false,
            )
            .await;
        assert!(escape.is_err());
        assert!(!home.join("escaped.md").exists());

        let foreign = home.join("foreign.txt");
        std::fs::write(&foreign, "secret").unwrap();
        let outside_src = agent
            .move_artifact_to_workspace(
                &conv_id,
                &foreign.to_string_lossy(),
                &workspace.to_string_lossy(),
                "stolen.txt",
                false,
                false,
            )
            .await;
        assert!(outside_src.is_err());
        assert!(foreign.exists());
        assert!(!workspace.join("stolen.txt").exists());
    })
    .await;
}
