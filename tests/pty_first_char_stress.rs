#![cfg(target_os = "macos")]

use std::time::Duration;
use tempfile::TempDir;

use supergravity::config::ConfigManager;
use supergravity::terminal::{
    SpawnTerminalRequest, TerminalManager, TerminalReadSince, TerminalWriteStatus,
};

#[tokio::test]
async fn zsh_line_writes_preserve_the_first_character_after_idle() {
    let temp = TempDir::new().unwrap();
    let config = ConfigManager::new_with_path(&temp.path().join("config.toml"))
        .await
        .unwrap();
    let manager = TerminalManager::new(config).await.unwrap();
    let term = manager
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/usr/bin/env".to_string()),
            args: Some(vec![
                "HISTFILE=/dev/null".to_string(),
                "SAVEHIST=0".to_string(),
                "/bin/zsh".to_string(),
                "-f".to_string(),
                "-i".to_string(),
            ]),
            cwd: Some(temp.path().to_string_lossy().to_string()),
            cols: Some(100),
            rows: Some(30),
        })
        .await
        .unwrap();
    manager
        .assign_terminal_to_conversation(&term.id, "conversation-a")
        .await
        .unwrap();

    tokio::time::sleep(Duration::from_secs(1)).await;
    manager
        .read_terminal(
            "conversation-a",
            Some(&term.id),
            TerminalReadSince::Last,
            0,
            None,
            2_000,
        )
        .await;

    let mut failure = None;
    for index in 0..30 {
        tokio::time::sleep(if index % 2 == 0 {
            Duration::from_millis(350)
        } else {
            Duration::from_millis(75)
        })
        .await;
        let marker = format!("SG_WRITE_{index:02}");
        let input = format!("printf '%s\\\\n' '{marker}'\n");
        let written = manager
            .write_terminal_for_conversation("conversation-a", Some(&term.id), &input)
            .await;
        if written.status != TerminalWriteStatus::Written {
            failure = Some(format!("write {index} failed: {written:?}"));
            break;
        }
        let result = manager
            .read_terminal(
                "conversation-a",
                Some(&term.id),
                TerminalReadSince::Last,
                1_500,
                Some(&marker),
                4_000,
            )
            .await;
        if result.match_found != Some(true) {
            failure = Some(format!(
                "write {index} did not print {marker}: status={:?}, output={:?}",
                result.status, result.new_output
            ));
            break;
        }
    }

    manager.kill_terminal(&term.id).await.unwrap();
    assert!(failure.is_none(), "{}", failure.unwrap_or_default());
}
