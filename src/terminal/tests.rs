use super::*;
use tempfile::TempDir;

async fn test_manager() -> (Arc<TerminalManager>, TempDir) {
    let temp = TempDir::new().unwrap();
    let config_path = temp.path().join("config.toml");
    let config = crate::config::ConfigManager::new_with_path(&config_path)
        .await
        .unwrap();
    (TerminalManager::new(config).await.unwrap(), temp)
}

#[test]
fn terminal_input_decodes_documented_escapes_and_enforces_decoded_byte_limit() {
    assert_eq!(
        decode_terminal_escapes(r"\u001b[A\u0003\e\r\n\t\\q").unwrap(),
        "\u{1b}[A\u{3}\u{1b}\r\n\t\\q"
    );
    assert!(decode_terminal_escapes(r"\u12X4").is_err());
    assert_eq!(decode_terminal_escapes(r"\x1b[A\x03").unwrap(), "\u{1b}[A\u{3}");
    assert_eq!(decode_terminal_escapes(r"\xZZ\x1").unwrap(), r"\xZZ\x1");
    assert_eq!(decode_terminal_escapes(r"\xC3").unwrap(), r"\xC3");
    assert_eq!(decode_terminal_escapes(r"\x+1").unwrap(), r"\x+1");
    assert_eq!(decode_terminal_escapes(r"\\x1b").unwrap(), r"\x1b");
    assert_eq!(
        decode_terminal_escapes(&r"\u00E9".repeat(8_000))
            .unwrap()
            .len(),
        MAX_TERMINAL_INPUT_BYTES
    );
    assert!(decode_terminal_escapes(&r"\u00E9".repeat(8_001))
        .unwrap_err()
        .contains("16000-byte limit"));
    assert_eq!(
        decode_terminal_escapes(&r"\u001b".repeat(4_000))
            .unwrap()
            .len(),
        4_000
    );
}

#[cfg(unix)]
#[tokio::test]
async fn terminate_terminal_process_session_kills_the_whole_group() {
    let mut command = tokio::process::Command::new("/bin/sh");
    command.arg("-c").arg("sleep 30 & wait");
    unsafe {
        command.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut child = command
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let pid = child.id().unwrap();
    let waiter = tokio::spawn(async move { child.wait().await });

    let started = std::time::Instant::now();
    terminate_terminal_process_session(pid).await.unwrap();
    waiter.await.unwrap().unwrap();

    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    // ESRCH: the process group is gone, so no ps-table scan was needed.
    assert_ne!(unsafe { libc::killpg(pid as i32, 0) }, 0);
}

#[test]
fn terminal_echo_expectation_only_tracks_plain_line_input() {
    assert_eq!(
        expected_terminal_echo("printf ready\n"),
        Some("printf ready\r\n".into())
    );
    assert_eq!(expected_terminal_echo("j"), None);
    assert_eq!(expected_terminal_echo("\u{1b}[A\n"), None);
}

#[cfg(unix)]
#[tokio::test]
async fn terminal_readiness_waits_for_viewport_resize_and_shell_output() {
    let (manager, _temp) = test_manager().await;
    let terminal = manager
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/sh".to_string()),
            args: Some(vec![
                "-c".to_string(),
                "printf READY; exec cat".to_string(),
            ]),
            cwd: None,
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();

    assert!(!manager
        .wait_for_ui_ready(&terminal.id, std::time::Duration::from_millis(10))
        .await
        .unwrap());
    manager
        .resize_terminal(ResizeTerminalRequest {
            terminal_id: terminal.id.clone(),
            cols: 90,
            rows: 30,
        })
        .await
        .unwrap();
    assert!(manager
        .wait_for_ui_ready(&terminal.id, std::time::Duration::from_millis(10))
        .await
        .unwrap());
    assert!(manager
        .wait_for_initial_output(&terminal.id, std::time::Duration::from_secs(2))
        .await
        .unwrap());
    assert!(manager
        .get_output(&terminal.id)
        .await
        .is_some_and(|output| output.contains("READY")));

    manager.kill_terminal(&terminal.id).await.unwrap();
}

#[tokio::test]
async fn terminal_state_bridge_correlates_and_bounds_selection_responses() {
    let (manager, _temp) = test_manager().await;
    let (sender, receiver) = oneshot::channel();
    manager
        .pending_terminal_state_requests
        .lock()
        .await
        .insert(
            "request-selection".to_string(),
            PendingTerminalStateRequest {
                terminal_id: "terminal-a".to_string(),
                request_type: TerminalStateRequestType::Selection,
                resolution: TerminalTargetResolution::Focused,
                candidates: Vec::new(),
                max_chars: 2,
                writeback_mode: None,
                sender,
            },
        );

    assert!(
        manager
            .resolve_terminal_state_request(
                "request-selection",
                TerminalStateResponse::Selection {
                    selection: TerminalSelectionSnapshot {
                        status: TerminalScreenStatus::Available,
                        bridge_reached: false,
                        terminal_id: "terminal-a".to_string(),
                        resolution: TerminalTargetResolution::Missing,
                        candidates: Vec::new(),
                        captured_at: chrono::Utc::now().to_rfc3339(),
                        terminal_shell: None,
                        selection: Some("A😀B".to_string()),
                        has_selection: Some(true),
                        truncated: false,
                        reason: None,
                    },
                },
            )
            .await
    );
    match receiver.await.unwrap() {
        TerminalStateResponse::Selection { selection } => {
            assert_eq!(selection.selection.as_deref(), Some("A😀"));
            assert_eq!(selection.has_selection, Some(true));
            assert!(selection.truncated);
            assert!(selection.bridge_reached);
        }
        TerminalStateResponse::Screen { .. }
        | TerminalStateResponse::DraftWriteback { .. }
        | TerminalStateResponse::Image { .. } => {
            panic!("expected selection response")
        }
    }
    assert!(
        !manager
            .resolve_terminal_state_request(
                "request-selection",
                TerminalStateResponse::Selection {
                    selection: unavailable_selection("terminal-a", "stale request"),
                },
            )
            .await
    );
}

#[tokio::test]
async fn terminal_state_bridge_rejects_mismatched_response_kinds() {
    let (manager, _temp) = test_manager().await;
    let (sender, receiver) = oneshot::channel();
    manager
        .pending_terminal_state_requests
        .lock()
        .await
        .insert(
            "request-kind".to_string(),
            PendingTerminalStateRequest {
                terminal_id: "terminal-a".to_string(),
                request_type: TerminalStateRequestType::Selection,
                resolution: TerminalTargetResolution::Focused,
                candidates: Vec::new(),
                max_chars: 100,
                writeback_mode: None,
                sender,
            },
        );

    assert!(
        !manager
            .resolve_terminal_state_request(
                "request-kind",
                TerminalStateResponse::Screen {
                    snapshot: unavailable_screen("terminal-a", "wrong response"),
                },
            )
            .await
    );
    match receiver.await.unwrap() {
        TerminalStateResponse::Selection { selection } => {
            assert_eq!(selection.status, TerminalScreenStatus::Unavailable);
            assert_eq!(selection.has_selection, None);
            assert_eq!(selection.selection, None);
        }
        TerminalStateResponse::Screen { .. }
        | TerminalStateResponse::DraftWriteback { .. }
        | TerminalStateResponse::Image { .. } => {
            panic!("expected unavailable selection")
        }
    }
}

#[tokio::test]
async fn terminal_state_bridge_returns_draft_writeback_mode_and_resolution() {
    let (manager, _temp) = test_manager().await;
    let (sender, receiver) = oneshot::channel();
    manager
        .pending_terminal_state_requests
        .lock()
        .await
        .insert(
            "request-writeback".to_string(),
            PendingTerminalStateRequest {
                terminal_id: "terminal-a".to_string(),
                request_type: TerminalStateRequestType::DraftWriteback,
                resolution: TerminalTargetResolution::Focused,
                candidates: Vec::new(),
                max_chars: 100,
                writeback_mode: Some(TerminalDraftWritebackMode::Append),
                sender,
            },
        );

    assert!(
        manager
            .resolve_terminal_state_request(
                "request-writeback",
                TerminalStateResponse::DraftWriteback {
                    result: TerminalDraftWritebackResult {
                        terminal_id: "terminal-a".to_string(),
                        bridge_reached: false,
                        status: TerminalDraftWritebackStatus::Applied,
                        resolution: TerminalTargetResolution::Missing,
                        candidates: Vec::new(),
                        mode: None,
                        reason: None,
                    },
                },
            )
            .await
    );
    match receiver.await.unwrap() {
        TerminalStateResponse::DraftWriteback { result } => {
            assert_eq!(result.status, TerminalDraftWritebackStatus::Applied);
            assert_eq!(result.resolution, TerminalTargetResolution::Focused);
            assert_eq!(result.mode, Some(TerminalDraftWritebackMode::Append));
            assert!(result.bridge_reached);
        }
        TerminalStateResponse::Screen { .. }
        | TerminalStateResponse::Selection { .. }
        | TerminalStateResponse::Image { .. } => {
            panic!("expected draft write-back response")
        }
    }
}

#[tokio::test]
async fn closing_one_terminal_keeps_bridge_requests_for_surviving_terminals() {
    let (manager, temp) = test_manager().await;
    let spawn = || SpawnTerminalRequest {
        shell: Some("/bin/sh".to_string()),
        args: Some(vec!["-c".to_string(), "sleep 60".to_string()]),
        cwd: Some(temp.path().to_string_lossy().to_string()),
        cols: Some(80),
        rows: Some(24),
    };
    let closing = manager.spawn_terminal(spawn()).await.unwrap();
    let surviving = manager.spawn_terminal(spawn()).await.unwrap();
    manager
        .assign_terminal_to_conversation(&closing.id, "conversation-a")
        .await
        .unwrap();
    manager
        .assign_terminal_to_conversation(&surviving.id, "conversation-a")
        .await
        .unwrap();
    let (sender, receiver) = oneshot::channel();
    manager
        .pending_terminal_state_requests
        .lock()
        .await
        .insert(
            "surviving-request".to_string(),
            PendingTerminalStateRequest {
                terminal_id: surviving.id.clone(),
                request_type: TerminalStateRequestType::Selection,
                resolution: TerminalTargetResolution::Explicit,
                candidates: Vec::new(),
                max_chars: 100,
                writeback_mode: None,
                sender,
            },
        );

    manager.kill_terminal(&closing.id).await.unwrap();
    assert!(
        manager
            .resolve_terminal_state_request(
                "surviving-request",
                TerminalStateResponse::Selection {
                    selection: TerminalSelectionSnapshot {
                        status: TerminalScreenStatus::Available,
                        bridge_reached: false,
                        terminal_id: surviving.id.clone(),
                        resolution: TerminalTargetResolution::Missing,
                        candidates: Vec::new(),
                        captured_at: chrono::Utc::now().to_rfc3339(),
                        terminal_shell: Some(surviving.shell.clone()),
                        selection: Some("selected".to_string()),
                        has_selection: Some(true),
                        truncated: false,
                        reason: None,
                    },
                },
            )
            .await
    );
    match receiver.await.unwrap() {
        TerminalStateResponse::Selection { selection } => {
            assert!(selection.bridge_reached);
            assert_eq!(selection.terminal_id, surviving.id);
            assert_eq!(selection.selection.as_deref(), Some("selected"));
        }
        TerminalStateResponse::Screen { .. }
        | TerminalStateResponse::DraftWriteback { .. }
        | TerminalStateResponse::Image { .. } => {
            panic!("expected surviving selection response")
        }
    }
    manager.kill_terminal(&surviving.id).await.unwrap();
}

#[tokio::test]
async fn default_terminal_target_reports_ambiguity_until_ui_focus_is_set() {
    let (manager, temp) = test_manager().await;
    let spawn = || SpawnTerminalRequest {
        shell: Some("/bin/sh".to_string()),
        args: Some(vec!["-c".to_string(), "sleep 60".to_string()]),
        cwd: Some(temp.path().to_string_lossy().to_string()),
        cols: Some(80),
        rows: Some(24),
    };
    let first = manager.spawn_terminal(spawn()).await.unwrap();
    let second = manager.spawn_terminal(spawn()).await.unwrap();
    manager
        .assign_terminal_to_conversation(&first.id, "conversation-a")
        .await
        .unwrap();
    manager
        .assign_terminal_to_conversation(&second.id, "conversation-a")
        .await
        .unwrap();

    let ambiguous = manager
        .read_terminal(
            "conversation-a",
            None,
            TerminalReadSince::Last,
            0,
            None,
            100,
        )
        .await;
    assert_eq!(ambiguous.status, TerminalReadStatus::Ambiguous);
    assert_eq!(ambiguous.resolution, TerminalTargetResolution::Ambiguous);
    assert_eq!(ambiguous.terminal_id, None);
    let mut expected_candidates = vec![first.id.clone(), second.id.clone()];
    expected_candidates.sort();
    assert_eq!(ambiguous.candidates, expected_candidates);
    let ambiguous_selection = manager
        .request_terminal_selection("conversation-a", None)
        .await;
    assert_eq!(
        ambiguous_selection.resolution,
        TerminalTargetResolution::Ambiguous
    );
    assert_eq!(ambiguous_selection.candidates, expected_candidates);
    assert_eq!(ambiguous_selection.has_selection, None);

    manager
        .focus_terminal_for_conversation(&first.id, "conversation-a")
        .await
        .unwrap();
    let focused = manager
        .read_terminal(
            "conversation-a",
            None,
            TerminalReadSince::Last,
            0,
            None,
            100,
        )
        .await;
    assert_eq!(focused.terminal_id.as_deref(), Some(first.id.as_str()));
    assert_eq!(focused.resolution, TerminalTargetResolution::Focused);
    let focused_selection = manager
        .request_terminal_selection("conversation-a", None)
        .await;
    assert_eq!(
        focused_selection.resolution,
        TerminalTargetResolution::Focused
    );
    assert_eq!(focused_selection.terminal_id, first.id);
    assert!(!focused_selection.bridge_reached);
    assert_eq!(focused_selection.selection, None);
    assert_eq!(focused_selection.has_selection, None);
    assert!(focused_selection
        .reason
        .as_deref()
        .is_some_and(|reason| reason.contains("bridge")));
    let other_conversation = manager
        .read_terminal(
            "conversation-b",
            None,
            TerminalReadSince::Last,
            0,
            None,
            100,
        )
        .await;
    assert_eq!(other_conversation.status, TerminalReadStatus::Missing);
    assert!(other_conversation
        .reason
        .as_deref()
        .is_some_and(|reason| reason.contains("another conversation")));
    manager.kill_terminal(&second.id).await.unwrap();
    manager.clear_ui_focused_terminal().await;
    let sole_candidate = manager
        .read_terminal(
            "conversation-a",
            None,
            TerminalReadSince::Last,
            0,
            None,
            100,
        )
        .await;
    assert_eq!(
        sole_candidate.resolution,
        TerminalTargetResolution::SingleCandidate
    );
    assert_eq!(sole_candidate.terminal_id.as_deref(), Some(first.id.as_str()));
    manager.kill_terminal(&first.id).await.unwrap();
}

#[tokio::test]
async fn screen_change_channel_lives_with_the_terminal_and_dies_with_it() {
    let (manager, temp) = test_manager().await;
    let terminal = manager
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/sh".to_string()),
            args: Some(vec!["-c".to_string(), "sleep 60".to_string()]),
            cwd: Some(temp.path().to_string_lossy().to_string()),
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();

    assert!(manager
        .screen_changes
        .read()
        .await
        .contains_key(&terminal.id));

    manager.kill_terminal(&terminal.id).await.unwrap();

    assert!(!manager
        .screen_changes
        .read()
        .await
        .contains_key(&terminal.id));
    assert!(!manager
        .latest_screen_changes
        .read()
        .await
        .contains_key(&terminal.id));
}

#[tokio::test]
async fn report_terminal_screen_change_stores_latest_and_broadcasts() {
    let (manager, temp) = test_manager().await;
    let terminal = manager
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/sh".to_string()),
            args: Some(vec!["-c".to_string(), "sleep 60".to_string()]),
            cwd: Some(temp.path().to_string_lossy().to_string()),
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();
    let mut receiver = manager
        .screen_changes
        .read()
        .await
        .get(&terminal.id)
        .unwrap()
        .subscribe();

    let event = TerminalScreenChangeEvent {
        terminal_id: terminal.id.clone(),
        conversation_id: "conversation-a".to_string(),
        fingerprint: "fp-1".to_string(),
        changed_at_ms: 1234,
    };
    assert!(manager.report_terminal_screen_change(event.clone()).await);

    let received = tokio::time::timeout(std::time::Duration::from_millis(500), receiver.recv())
        .await
        .expect("event arrives")
        .expect("channel open");
    assert_eq!(received.fingerprint, "fp-1");
    assert_eq!(received.changed_at_ms, 1234);

    assert!(!manager
        .report_terminal_screen_change(TerminalScreenChangeEvent {
            terminal_id: "terminal-missing".to_string(),
            conversation_id: "conversation-a".to_string(),
            fingerprint: "fp-2".to_string(),
            changed_at_ms: 5678,
        })
        .await);

    let latest = manager.latest_screen_changes.read().await.get(&terminal.id).cloned();
    assert_eq!(latest.map(|event| event.fingerprint), Some("fp-1".to_string()));

    manager.kill_terminal(&terminal.id).await.unwrap();
}

#[tokio::test]
async fn wait_for_terminal_change_returns_the_first_event_or_times_out() {
    let (manager, temp) = test_manager().await;
    let terminal = manager
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/sh".to_string()),
            args: Some(vec!["-c".to_string(), "sleep 60".to_string()]),
            cwd: Some(temp.path().to_string_lossy().to_string()),
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();
    manager
        .assign_terminal_to_conversation(&terminal.id, "conversation-a")
        .await
        .unwrap();

    let waiter = {
        let manager = manager.clone();
        let terminal_id = terminal.id.clone();
        tokio::spawn(async move {
            manager
                .wait_for_terminal_change("conversation-a", Some(&terminal_id), 2_000)
                .await
        })
    };
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert!(manager
        .report_terminal_screen_change(TerminalScreenChangeEvent {
            terminal_id: terminal.id.clone(),
            conversation_id: "conversation-a".to_string(),
            fingerprint: "fp-wait".to_string(),
            changed_at_ms: 99,
        })
        .await);

    let result = waiter.await.unwrap();
    assert_eq!(result.status, TerminalScreenChangeStatus::Changed);
    assert_eq!(result.fingerprint.as_deref(), Some("fp-wait"));
    assert_eq!(result.changed_at_ms, Some(99));

    let timeout = manager
        .wait_for_terminal_change("conversation-a", Some(&terminal.id), 100)
        .await;
    assert_eq!(timeout.status, TerminalScreenChangeStatus::Timeout);
    assert_eq!(timeout.fingerprint, None);

    let unowned = manager
        .wait_for_terminal_change("conversation-b", Some(&terminal.id), 100)
        .await;
    assert_eq!(unowned.status, TerminalScreenChangeStatus::Missing);

    manager.kill_terminal(&terminal.id).await.unwrap();
}

#[tokio::test]
async fn write_terminal_expect_buffer_enforces_active_buffer_guard() {
    let (manager, temp) = test_manager().await;
    let terminal = manager
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/sh".to_string()),
            args: Some(vec!["-c".to_string(), "cat".to_string()]),
            cwd: Some(temp.path().to_string_lossy().to_string()),
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();
    manager
        .assign_terminal_to_conversation(&terminal.id, "conversation-a")
        .await
        .unwrap();

    let refused = manager
        .write_terminal_with_options(
            "conversation-a",
            Some(&terminal.id),
            TerminalWriteOptions {
                keys: Some(&["Up".to_string()]),
                expect_buffer: Some("alternate"),
                ..TerminalWriteOptions::default()
            },
        )
        .await;
    assert_eq!(refused.status, TerminalWriteStatus::BufferMismatch);
    assert_eq!(refused.bytes_written, 0);
    assert_eq!(refused.active_buffer.as_deref(), Some("normal"));

    // Enter alternate buffer via PTY output tracking.
    manager
        .clone_inner()
        .emit_terminal_output(&terminal.id, "\x1b[?1049h\x1b[?1h")
        .await
        .unwrap();

    let allowed = manager
        .write_terminal_with_options(
            "conversation-a",
            Some(&terminal.id),
            TerminalWriteOptions {
                keys: Some(&["Up".to_string()]),
                expect_buffer: Some("alternate"),
                ..TerminalWriteOptions::default()
            },
        )
        .await;
    assert_eq!(allowed.status, TerminalWriteStatus::Written);
    assert_eq!(allowed.bytes_written, 3);
    assert_eq!(allowed.active_buffer.as_deref(), Some("alternate"));

    let refused_normal = manager
        .write_terminal_with_options(
            "conversation-a",
            Some(&terminal.id),
            TerminalWriteOptions {
                data: Some("ls\r"),
                expect_buffer: Some("normal"),
                ..TerminalWriteOptions::default()
            },
        )
        .await;
    assert_eq!(refused_normal.status, TerminalWriteStatus::BufferMismatch);
    assert_eq!(refused_normal.bytes_written, 0);

    manager.kill_terminal(&terminal.id).await.unwrap();
}

#[tokio::test]
async fn write_terminal_wait_for_change_subscribes_before_write() {
    let (manager, temp) = test_manager().await;
    let terminal = manager
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/sh".to_string()),
            args: Some(vec!["-c".to_string(), "cat".to_string()]),
            cwd: Some(temp.path().to_string_lossy().to_string()),
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();
    manager
        .assign_terminal_to_conversation(&terminal.id, "conversation-a")
        .await
        .unwrap();

    let reporter = {
        let manager = manager.clone();
        let terminal_id = terminal.id.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(40)).await;
            manager
                .report_terminal_screen_change(TerminalScreenChangeEvent {
                    terminal_id,
                    conversation_id: "conversation-a".to_string(),
                    fingerprint: "fp-after-write".to_string(),
                    changed_at_ms: 42,
                })
                .await
        })
    };

    let result = manager
        .write_terminal_with_options(
            "conversation-a",
            Some(&terminal.id),
            TerminalWriteOptions {
                data: Some("hi"),
                keys: Some(&["Enter".to_string()]),
                wait_for_change_ms: Some(1_500),
                ..TerminalWriteOptions::default()
            },
        )
        .await;
    assert!(reporter.await.unwrap());
    assert_eq!(result.status, TerminalWriteStatus::Written);
    assert_eq!(result.bytes_written, 3);
    assert_eq!(result.screen_changed, Some(true));
    assert_eq!(result.fingerprint.as_deref(), Some("fp-after-write"));

    let timed_out = manager
        .write_terminal_with_options(
            "conversation-a",
            Some(&terminal.id),
            TerminalWriteOptions {
                keys: Some(&["Space".to_string()]),
                wait_for_change_ms: Some(60),
                ..TerminalWriteOptions::default()
            },
        )
        .await;
    assert_eq!(timed_out.status, TerminalWriteStatus::Written);
    assert_eq!(timed_out.screen_changed, Some(false));
    assert_eq!(timed_out.fingerprint, None);

    manager.kill_terminal(&terminal.id).await.unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn write_terminal_semantic_keys_delivers_curses_arrows_under_decckm() {
    let python = match std::process::Command::new("python3")
        .arg("-c")
        .arg("import curses")
        .status()
    {
        Ok(status) if status.success() => "python3",
        _ => return,
    };

    let (manager, temp) = test_manager().await;
    let script = r#"import curses
s = curses.initscr()
s.keypad(True)
curses.noecho()
curses.cbreak()
k1 = s.getch()
k2 = s.getch()
curses.endwin()
print(f"RESULT:{k1 == curses.KEY_UP}:{k2 == curses.KEY_DOWN}", flush=True)
"#;
    let terminal = manager
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some(python.to_string()),
            args: Some(vec!["-c".to_string(), script.to_string()]),
            cwd: Some(temp.path().to_string_lossy().to_string()),
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();
    manager
        .assign_terminal_to_conversation(&terminal.id, "conversation-a")
        .await
        .unwrap();

    // Wait for curses to emit smkx (\x1b[?1h) and smcup (\x1b[?1049h).
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        let modes = manager.get_terminal_modes(&terminal.id).await;
        if modes.application_cursor_keys && modes.alternate_buffer {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "curses did not enter DECCKM + alternate buffer; modes={modes:?}"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }

    let write_result = manager
        .write_terminal_with_options(
            "conversation-a",
            Some(&terminal.id),
            TerminalWriteOptions {
                keys: Some(&["Up".to_string(), "Down".to_string()]),
                expect_buffer: Some("alternate"),
                ..TerminalWriteOptions::default()
            },
        )
        .await;
    assert_eq!(write_result.status, TerminalWriteStatus::Written);
    // SS3 Up (\x1bOA) + SS3 Down (\x1bOB) = 6 bytes.
    assert_eq!(write_result.bytes_written, 6);

    let read_result = manager
        .read_terminal(
            "conversation-a",
            Some(&terminal.id),
            TerminalReadSince::Offset(0),
            3_000,
            Some("RESULT:True:True"),
            16_000,
        )
        .await;
    assert_eq!(
        read_result.match_found,
        Some(true),
        "expected curses to decode semantic Up/Down under DECCKM; output={:?}",
        read_result.new_output
    );

    manager.kill_terminal(&terminal.id).await.unwrap();
}

#[tokio::test]
async fn wait_for_terminal_change_with_include_screen_attaches_screen_snapshot() {
    let (manager, temp) = test_manager().await;
    let terminal = manager
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/sh".to_string()),
            args: Some(vec!["-c".to_string(), "sleep 60".to_string()]),
            cwd: Some(temp.path().to_string_lossy().to_string()),
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();
    manager
        .assign_terminal_to_conversation(&terminal.id, "conversation-a")
        .await
        .unwrap();

    let reporter = {
        let manager = manager.clone();
        let terminal_id = terminal.id.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(40)).await;
            manager
                .report_terminal_screen_change(TerminalScreenChangeEvent {
                    terminal_id,
                    conversation_id: "conversation-a".to_string(),
                    fingerprint: "fp-with-screen".to_string(),
                    changed_at_ms: 77,
                })
                .await
        })
    };

    let result = manager
        .wait_for_terminal_change_with_options(
            "conversation-a",
            Some(&terminal.id),
            1_500,
            true,
            8_000,
        )
        .await;
    assert!(reporter.await.unwrap());
    assert_eq!(result.status, TerminalScreenChangeStatus::Changed);
    assert_eq!(result.fingerprint.as_deref(), Some("fp-with-screen"));
    // Without a live frontend WebView, request_terminal_screen returns an honest unavailable snapshot.
    let screen = result
        .screen
        .expect("IncludeScreen=true must attach a screen snapshot");
    assert_eq!(screen.terminal_id, terminal.id);

    manager.kill_terminal(&terminal.id).await.unwrap();
}

#[tokio::test]
async fn coop_mode_watch_blocks_writes_and_allows_highlights() {
    let (manager, temp) = test_manager().await;
    let terminal = manager
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/sh".to_string()),
            args: Some(vec!["-c".to_string(), "cat".to_string()]),
            cwd: Some(temp.path().to_string_lossy().to_string()),
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();
    manager
        .assign_terminal_to_conversation(&terminal.id, "conversation-a")
        .await
        .unwrap();

    assert_eq!(terminal.coop_mode, TerminalCoopMode::Drive);

    // Switch to Watch (read-only): writes must be hard-blocked, highlights allowed.
    let updated = manager
        .set_terminal_coop_mode(&terminal.id, TerminalCoopMode::Watch)
        .await
        .unwrap();
    assert_eq!(updated.coop_mode, TerminalCoopMode::Watch);

    let blocked = manager
        .write_terminal_with_options(
            "conversation-a",
            Some(&terminal.id),
            TerminalWriteOptions {
                keys: Some(&["Enter".to_string()]),
                ..TerminalWriteOptions::default()
            },
        )
        .await;
    assert_eq!(blocked.status, TerminalWriteStatus::ReadOnly);
    assert_eq!(blocked.bytes_written, 0);

    let highlight = manager
        .highlight_terminal_region(
            "conversation-a",
            Some(&terminal.id),
            5,
            2,
            Some(10),
            Some(20),
            Vec::new(),
            None,
            Some("CrashLoopBackOff".to_string()),
            4_000,
        )
        .await;
    assert_eq!(highlight.status, "highlighted");
    assert_eq!(highlight.terminal_id.as_deref(), Some(terminal.id.as_str()));

    // Switch back to Drive: write succeeds again.
    manager
        .set_terminal_coop_mode(&terminal.id, TerminalCoopMode::Drive)
        .await
        .unwrap();
    let allowed = manager
        .write_terminal_with_options(
            "conversation-a",
            Some(&terminal.id),
            TerminalWriteOptions {
                keys: Some(&["Enter".to_string()]),
                ..TerminalWriteOptions::default()
            },
        )
        .await;
    assert_eq!(allowed.status, TerminalWriteStatus::Written);
    assert_eq!(allowed.bytes_written, 1);

    manager.kill_terminal(&terminal.id).await.unwrap();
}

#[tokio::test]
async fn human_input_preempts_agent_writes_during_cooldown() {
    let (manager, temp) = test_manager().await;
    let terminal = manager
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/sh".to_string()),
            args: Some(vec!["-c".to_string(), "cat".to_string()]),
            cwd: Some(temp.path().to_string_lossy().to_string()),
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();
    manager
        .assign_terminal_to_conversation(&terminal.id, "conversation-a")
        .await
        .unwrap();

    manager.record_human_input(&terminal.id).await;
    let preempted = manager
        .write_terminal_with_options(
            "conversation-a",
            Some(&terminal.id),
            TerminalWriteOptions {
                data: Some("agent-input"),
                ..TerminalWriteOptions::default()
            },
        )
        .await;
    assert_eq!(preempted.status, TerminalWriteStatus::HumanTookControl);
    assert_eq!(preempted.bytes_written, 0);
    assert!(preempted.human_idle_ms.is_some());

    manager.kill_terminal(&terminal.id).await.unwrap();
}

#[tokio::test]
async fn watch_terminal_wakes_on_osc_133_non_zero_exit_pattern_and_cancel() {
    let (manager, temp) = test_manager().await;
    let terminal = manager
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/sh".to_string()),
            args: Some(vec!["-c".to_string(), "sleep 60".to_string()]),
            cwd: Some(temp.path().to_string_lossy().to_string()),
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();
    manager
        .assign_terminal_to_conversation(&terminal.id, "conversation-a")
        .await
        .unwrap();

    // 1. NonZeroExit ignores exit 0 and wakes on exit 42.
    let token1 = tokio_util::sync::CancellationToken::new();
    let watcher1 = {
        let manager = manager.clone();
        let tid = terminal.id.clone();
        tokio::spawn(async move {
            manager
                .watch_terminal(
                    "conversation-a",
                    Some(&tid),
                    TerminalWatchTarget::NonZeroExit,
                    None,
                    2_000,
                    false,
                    16_000,
                    token1,
                )
                .await
        })
    };
    tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    manager
        .clone_inner()
        .emit_terminal_output(&terminal.id, "\x1b]133;C\x07ok\n\x1b]133;D;0\x07")
        .await
        .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    manager
        .clone_inner()
        .emit_terminal_output(&terminal.id, "\x1b]133;C\x07boom\n\x1b]133;D;42\x07")
        .await
        .unwrap();

    let res1 = watcher1.await.unwrap();
    assert_eq!(res1.status, TerminalWatchStatus::CommandExited);
    assert_eq!(res1.exit_code, Some(42));
    assert_eq!(res1.shell_state.last_exit_code, Some(42));

    // 2. Pattern matching wakes on regex line match.
    let token2 = tokio_util::sync::CancellationToken::new();
    let watcher2 = {
        let manager = manager.clone();
        let tid = terminal.id.clone();
        tokio::spawn(async move {
            manager
                .watch_terminal(
                    "conversation-a",
                    Some(&tid),
                    TerminalWatchTarget::Pattern,
                    Some(r"BUILD_FAILED:\s+\d+"),
                    2_000,
                    false,
                    16_000,
                    token2,
                )
                .await
        })
    };
    tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    manager
        .clone_inner()
        .emit_terminal_output(&terminal.id, "compiling...\nBUILD_FAILED: 7\n")
        .await
        .unwrap();
    let res2 = watcher2.await.unwrap();
    assert_eq!(res2.status, TerminalWatchStatus::Matched);
    assert_eq!(res2.matched_line.as_deref(), Some("BUILD_FAILED: 7"));

    // 3. Cancellation halts the watch immediately.
    let token3 = tokio_util::sync::CancellationToken::new();
    let cancel_trigger = token3.clone();
    let watcher3 = {
        let manager = manager.clone();
        let tid = terminal.id.clone();
        tokio::spawn(async move {
            manager
                .watch_terminal(
                    "conversation-a",
                    Some(&tid),
                    TerminalWatchTarget::Any,
                    None,
                    10_000,
                    false,
                    16_000,
                    token3,
                )
                .await
        })
    };
    tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    cancel_trigger.cancel();
    let res3 = watcher3.await.unwrap();
    assert_eq!(res3.status, TerminalWatchStatus::Cancelled);

    manager.kill_terminal(&terminal.id).await.unwrap();
}

#[tokio::test]
async fn terminal_state_bridge_correlates_image_responses() {
    let (manager, _temp) = test_manager().await;
    let (tx, rx) = oneshot::channel();
    manager.pending_terminal_state_requests.lock().await.insert(
        "img-req-1".to_string(),
        PendingTerminalStateRequest {
            terminal_id: "term-1".to_string(),
            request_type: TerminalStateRequestType::Image,
            resolution: TerminalTargetResolution::Explicit,
            candidates: Vec::new(),
            max_chars: 16_000,
            writeback_mode: None,
            sender: tx,
        },
    );
    let ok = manager
        .resolve_terminal_state_request(
            "img-req-1",
            TerminalStateResponse::Image {
                image: TerminalImageSnapshot {
                    status: TerminalScreenStatus::Available,
                    bridge_reached: false,
                    terminal_id: "term-1".to_string(),
                    resolution: TerminalTargetResolution::Missing,
                    candidates: Vec::new(),
                    captured_at: "2026-12-17T00:00:00Z".to_string(),
                    width: 640,
                    height: 400,
                    rows: 24,
                    cols: 80,
                    active_buffer: Some("alternate".to_string()),
                    mime_type: "image/png".to_string(),
                    data_base64: Some("iVBORw0KGgo=".to_string()),
                    reason: None,
                },
            },
        )
        .await;
    assert!(ok);
    match rx.await.unwrap() {
        TerminalStateResponse::Image { image } => {
            assert_eq!(image.status, TerminalScreenStatus::Available);
            assert!(image.bridge_reached);
            assert_eq!(image.resolution, TerminalTargetResolution::Explicit);
            assert_eq!(image.width, 640);
            assert_eq!(image.data_base64.as_deref(), Some("iVBORw0KGgo="));
        }
        other => panic!("unexpected response: {other:?}"),
    }
}

#[tokio::test]
async fn write_terminal_paced_wait_steps_execute_and_abort_on_cancel_or_human_input() {
    let (manager, temp) = test_manager().await;
    let terminal = manager
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/sh".to_string()),
            args: Some(vec!["-c".to_string(), "cat".to_string()]),
            cwd: Some(temp.path().to_string_lossy().to_string()),
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();
    manager
        .assign_terminal_to_conversation(&terminal.id, "conversation-a")
        .await
        .unwrap();

    // 1. Paced sequence writes both chunks separated by Wait:60ms.
    let started = tokio::time::Instant::now();
    let keys = vec!["a".to_string(), "Wait:60ms".to_string(), "b".to_string()];
    let ok = manager
        .write_terminal_with_options(
            "conversation-a",
            Some(&terminal.id),
            TerminalWriteOptions {
                keys: Some(&keys),
                ..TerminalWriteOptions::default()
            },
        )
        .await;
    assert_eq!(ok.status, TerminalWriteStatus::Written);
    assert_eq!(ok.bytes_written, 2);
    assert!(started.elapsed() >= std::time::Duration::from_millis(50));

    // 2. Cancellation aborts mid-wait after writing only the first chunk.
    let token = tokio_util::sync::CancellationToken::new();
    let cancel_trigger = token.clone();
    let cancel_task = tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(40)).await;
        cancel_trigger.cancel();
    });
    let long_keys = vec!["x".to_string(), "Wait:5000ms".to_string(), "y".to_string()];
    let cancelled = manager
        .write_terminal_with_options(
            "conversation-a",
            Some(&terminal.id),
            TerminalWriteOptions {
                keys: Some(&long_keys),
                cancel_token: Some(token),
                ..TerminalWriteOptions::default()
            },
        )
        .await;
    cancel_task.await.unwrap();
    assert_eq!(cancelled.status, TerminalWriteStatus::Cancelled);
    assert_eq!(cancelled.bytes_written, 1);

    // 3. Human keypress during wait preempts remaining paced steps.
    let human_manager = manager.clone();
    let human_tid = terminal.id.clone();
    let human_task = tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        human_manager.record_human_input(&human_tid).await;
    });
    let preempt_keys = vec!["p".to_string(), "Wait:90ms".to_string(), "q".to_string()];
    let preempted = manager
        .write_terminal_with_options(
            "conversation-a",
            Some(&terminal.id),
            TerminalWriteOptions {
                keys: Some(&preempt_keys),
                ..TerminalWriteOptions::default()
            },
        )
        .await;
    human_task.await.unwrap();
    assert_eq!(preempted.status, TerminalWriteStatus::HumanTookControl);
    assert_eq!(preempted.bytes_written, 1);

    manager.kill_terminal(&terminal.id).await.unwrap();
}

#[tokio::test]
async fn watch_terminal_matches_ansi_colored_output_lines() {
    let (manager, temp) = test_manager().await;
    let terminal = manager
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/sh".to_string()),
            args: Some(vec!["-c".to_string(), "sleep 60".to_string()]),
            cwd: Some(temp.path().to_string_lossy().to_string()),
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();
    manager
        .assign_terminal_to_conversation(&terminal.id, "conversation-a")
        .await
        .unwrap();

    let token = tokio_util::sync::CancellationToken::new();
    let watcher = {
        let manager = manager.clone();
        let tid = terminal.id.clone();
        tokio::spawn(async move {
            manager
                .watch_terminal(
                    "conversation-a",
                    Some(&tid),
                    TerminalWatchTarget::Pattern,
                    Some(r"GAME OVER — score \d+"),
                    2_000,
                    false,
                    16_000,
                    token,
                )
                .await
        })
    };
    tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    manager
        .clone_inner()
        .emit_terminal_output(&terminal.id, "\x1b[7m GAME OVER — score 3 \x1b[0m\n")
        .await
        .unwrap();

    let result = watcher.await.unwrap();
    assert_eq!(result.status, TerminalWatchStatus::Matched);
    assert_eq!(result.matched_line.as_deref(), Some("GAME OVER — score 3"));

    manager.kill_terminal(&terminal.id).await.unwrap();
}

#[tokio::test]
async fn resolve_terminal_state_request_rejects_oversized_image_base64() {
    let (manager, _tmp) = test_manager().await;
    let terminal = manager
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/cat".to_string()),
            args: Some(vec![]),
            cwd: None,
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();

    let (tx, rx) = oneshot::channel();
    manager.pending_terminal_state_requests.lock().await.insert(
        "req-img-big".to_string(),
        PendingTerminalStateRequest {
            terminal_id: terminal.id.clone(),
            request_type: TerminalStateRequestType::Image,
            resolution: TerminalTargetResolution::Explicit,
            candidates: vec![terminal.id.clone()],
            max_chars: 16_000,
            writeback_mode: None,
            sender: tx,
        },
    );

    let oversized = "A".repeat(8 * 1024 * 1024 + 16);
    let ok = manager
        .resolve_terminal_state_request(
            "req-img-big",
            TerminalStateResponse::Image {
                image: TerminalImageSnapshot {
                    terminal_id: terminal.id.clone(),
                    bridge_reached: true,
                    status: TerminalScreenStatus::Available,
                    resolution: TerminalTargetResolution::Explicit,
                    candidates: vec![terminal.id.clone()],
                    captured_at: "2026-12-17T00:00:00Z".to_string(),
                    mime_type: "image/png".to_string(),
                    width: 100,
                    height: 100,
                    rows: 24,
                    cols: 80,
                    active_buffer: Some("normal".to_string()),
                    data_base64: Some(oversized),
                    reason: None,
                },
            },
        )
        .await;
    assert!(ok);

    let response = rx.await.unwrap();
    match response {
        TerminalStateResponse::Image { image } => {
            assert_eq!(image.status, TerminalScreenStatus::Unavailable);
            assert!(image.data_base64.is_none());
            assert!(image
                .reason
                .as_deref()
                .is_some_and(|r| r.contains("size limit")));
        }
        other => panic!("expected Image response, got {:?}", other),
    }

    manager.kill_terminal(&terminal.id).await.unwrap();
}

#[tokio::test]
async fn wait_for_terminal_change_cancellable_returns_promptly_on_cancel() {
    let (manager, _tmp) = test_manager().await;
    let terminal = manager
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/cat".to_string()),
            args: Some(vec![]),
            cwd: None,
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();
    manager
        .assign_terminal_to_conversation(&terminal.id, "conv-cancel")
        .await
        .unwrap();

    let token = tokio_util::sync::CancellationToken::new();
    let wait_task = {
        let manager = manager.clone();
        let tid = terminal.id.clone();
        let token = token.clone();
        tokio::spawn(async move {
            manager
                .wait_for_terminal_change_cancellable(
                    "conv-cancel",
                    Some(&tid),
                    10_000,
                    false,
                    16_000,
                    Some(token),
                )
                .await
        })
    };

    tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    token.cancel();

    let res = tokio::time::timeout(std::time::Duration::from_secs(2), wait_task)
        .await
        .expect("wait should exit promptly on cancel")
        .unwrap();
    assert_eq!(res.status, TerminalScreenChangeStatus::Timeout);
    assert!(res
        .reason
        .as_deref()
        .is_some_and(|r| r.contains("cancelled")));

    manager.kill_terminal(&terminal.id).await.unwrap();
}

#[test]
fn terminal_screen_snapshot_compact_for_llm_strips_colors_and_duplicate_diff_text() {
    let mut snap = unavailable_screen("t1", "ok");
    snap.status = TerminalScreenStatus::Available;
    snap.reason = None;
    snap.viewport_text = "01: updated row".to_string();
    snap.viewport_colors = vec!["7".to_string(), "6,7".to_string()];
    snap.diff_applied = true;
    snap.changed_rows = vec![TerminalChangedRow {
        row: 1,
        text: "updated row".to_string(),
    }];
    snap.highlighted_rows = vec![TerminalHighlightedRow {
        row: 1,
        text: "updated row".to_string(),
        style: "bg".to_string(),
    }];

    snap.compact_for_llm();
    assert!(snap.viewport_colors.is_empty());
    assert!(snap.viewport_text.is_empty());
    let json = serde_json::to_string(&snap).unwrap();
    assert!(!json.contains("viewport_colors"));
    assert!(!json.contains("viewport_text"));
    assert!(json.contains("changed_rows"));
    assert!(json.contains("highlighted_rows"));
}

#[test]
fn windows_default_shell_prefers_pwsh_when_on_path_and_falls_back_otherwise() {
    let temp = TempDir::new().unwrap();
    let pwsh_dir = temp.path().join("pwsh_bin");
    let empty_dir = temp.path().join("empty_bin");
    std::fs::create_dir_all(&pwsh_dir).unwrap();
    std::fs::create_dir_all(&empty_dir).unwrap();
    std::fs::write(pwsh_dir.join("pwsh.exe"), b"").unwrap();

    let path_with_pwsh = std::env::join_paths([&pwsh_dir]).unwrap();
    let path_without_pwsh = std::env::join_paths([&empty_dir]).unwrap();

    let default_cfg = crate::config::TerminalConfig {
        shell: None,
        args: Vec::new(),
        ..Default::default()
    };

    assert_eq!(
        resolve_terminal_shell_with_env(None, &default_cfg, true, Some(&path_with_pwsh), None),
        "pwsh.exe"
    );
    assert_eq!(
        resolve_terminal_shell_with_env(
            None,
            &default_cfg,
            true,
            Some(&path_without_pwsh),
            None
        ),
        "powershell.exe"
    );
    assert_eq!(
        resolve_terminal_shell_with_env(None, &default_cfg, true, None, None),
        "powershell.exe"
    );

    let args_cfg = crate::config::TerminalConfig {
        shell: None,
        args: vec!["-NoLogo".to_string()],
        ..Default::default()
    };
    assert_eq!(
        resolve_terminal_shell_with_env(None, &args_cfg, true, Some(&path_with_pwsh), None),
        "powershell.exe"
    );

    let explicit_cfg = crate::config::TerminalConfig {
        shell: Some(r"C:\Program Files\Git\bin\bash.exe".to_string()),
        args: Vec::new(),
        ..Default::default()
    };
    assert_eq!(
        resolve_terminal_shell_with_env(None, &explicit_cfg, true, Some(&path_with_pwsh), None),
        r"C:\Program Files\Git\bin\bash.exe"
    );
    assert_eq!(
        resolve_terminal_shell_with_env(
            Some("cmd.exe"),
            &explicit_cfg,
            true,
            Some(&path_with_pwsh),
            None
        ),
        "cmd.exe"
    );

    // Unix behavior remains unchanged ($SHELL or /bin/sh).
    assert_eq!(
        resolve_terminal_shell_with_env(None, &default_cfg, false, None, Some("/bin/zsh")),
        "/bin/zsh"
    );
    assert_eq!(
        resolve_terminal_shell_with_env(None, &default_cfg, false, None, None),
        "/bin/sh"
    );
}

#[test]
fn windows_piped_command_configures_create_no_window_flag() {
    assert_eq!(WINDOWS_CREATE_NO_WINDOW, 0x0800_0000);
    let mut cmd = tokio::process::Command::new("powershell.exe");
    assert_eq!(
        configure_piped_command_for_os(&mut cmd, true),
        Some(0x0800_0000)
    );
    assert_eq!(configure_piped_command_for_os(&mut cmd, false), None);
}

#[tokio::test]
async fn fast_sync_guard_refcounts_concurrent_waiters_and_cleans_up_on_drop() {
    let (manager, _tmp) = test_manager().await;
    assert_eq!(manager.active_fast_sync_waiters("term-fast"), 0);
    {
        let g1 = manager.enter_fast_sync("term-fast");
        assert_eq!(manager.active_fast_sync_waiters("term-fast"), 1);
        {
            let g2 = manager.enter_fast_sync("term-fast");
            assert_eq!(manager.active_fast_sync_waiters("term-fast"), 2);
            drop(g2);
        }
        assert_eq!(manager.active_fast_sync_waiters("term-fast"), 1);
        drop(g1);
    }
    assert_eq!(manager.active_fast_sync_waiters("term-fast"), 0);
}

#[tokio::test]
async fn write_terminal_wait_until_returns_trigger_timeout_without_writing_keys() {
    let (manager, _tmp) = test_manager().await;
    let terminal = manager
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/cat".to_string()),
            args: Some(vec![]),
            cwd: None,
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();
    manager
        .assign_terminal_to_conversation(&terminal.id, "conv-trigger")
        .await
        .unwrap();

    // Without a frontend handle, probe returns Unavailable; WaitUntil must time
    // out cleanly without sending any bytes and release fast-sync cleanly.
    let result = manager
        .write_terminal_with_options(
            "conv-trigger",
            Some(&terminal.id),
            TerminalWriteOptions {
                data: Some("should-not-write"),
                wait_until: Some(TerminalWaitUntil {
                    pattern: "READY".to_string(),
                    timeout_ms: 80,
                    region: TerminalRegionBounds {
                        row_start: Some(0),
                        row_end: Some(5),
                        col_start: Some(0),
                        col_end: Some(40),
                    },
                }),
                ..TerminalWriteOptions::default()
            },
        )
        .await;

    assert_eq!(result.status, TerminalWriteStatus::TriggerTimeout);
    assert_eq!(result.bytes_written, 0);
    assert_eq!(result.trigger_matched, Some(false));
    assert!(result.trigger_waited_ms.is_some());
    assert_eq!(manager.active_fast_sync_waiters(&terminal.id), 0);

    manager.kill_terminal(&terminal.id).await.unwrap();
}

#[tokio::test]
async fn write_terminal_wait_until_aborts_immediately_on_cancel() {
    let (manager, _tmp) = test_manager().await;
    let terminal = manager
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/cat".to_string()),
            args: Some(vec![]),
            cwd: None,
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();
    manager
        .assign_terminal_to_conversation(&terminal.id, "conv-trigger-cancel")
        .await
        .unwrap();

    let token = tokio_util::sync::CancellationToken::new();
    let task = {
        let manager = manager.clone();
        let tid = terminal.id.clone();
        let token = token.clone();
        tokio::spawn(async move {
            manager
                .write_terminal_with_options(
                    "conv-trigger-cancel",
                    Some(&tid),
                    TerminalWriteOptions {
                        data: Some("never"),
                        wait_until: Some(TerminalWaitUntil {
                            pattern: "NEVER_APPEARS".to_string(),
                            timeout_ms: 5_000,
                            region: TerminalRegionBounds::default(),
                        }),
                        cancel_token: Some(token),
                        ..TerminalWriteOptions::default()
                    },
                )
                .await
        })
    };

    tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    token.cancel();

    let res = tokio::time::timeout(std::time::Duration::from_secs(2), task)
        .await
        .expect("WaitUntil should abort promptly on cancel")
        .unwrap();
    assert_eq!(res.status, TerminalWriteStatus::Cancelled);
    assert_eq!(res.bytes_written, 0);
    assert_eq!(res.trigger_matched, Some(false));
    assert_eq!(manager.active_fast_sync_waiters(&terminal.id), 0);

    manager.kill_terminal(&terminal.id).await.unwrap();
}

#[test]
fn wait_until_pattern_matching_supports_regex_and_literal_fallback() {
    let re = regex::Regex::new(r"[▶◀▲▼]|\[y/N\]").unwrap();
    assert!(matches_wait_until_pattern("   ░█▶   ", r"[▶◀▲▼]|\[y/N\]", Some(&re)));
    assert!(matches_wait_until_pattern("Proceed? [y/N]", r"[▶◀▲▼]|\[y/N\]", Some(&re)));
    assert!(!matches_wait_until_pattern("   empty   ", r"[▶◀▲▼]|\[y/N\]", Some(&re)));

    // Invalid regex falls back to literal substring matching without panicking.
    let invalid_pattern = "[unclosed-bracket";
    let compiled = regex::RegexBuilder::new(invalid_pattern)
        .size_limit(256 * 1024)
        .build()
        .ok();
    assert!(compiled.is_none());
    assert!(matches_wait_until_pattern(
        "prefix [unclosed-bracket suffix",
        invalid_pattern,
        compiled.as_ref()
    ));
    assert!(!matches_wait_until_pattern(
        "no match here",
        invalid_pattern,
        compiled.as_ref()
    ));
}

#[cfg(unix)]
#[tokio::test]
async fn real_vim_pty_edit_with_expect_buffer_and_exit_guard() {
    if !std::path::Path::new("/usr/bin/vim").exists() {
        return;
    }
    let (manager, tmp) = test_manager().await;
    let target_file = tmp.path().join("vim_coop_fixture.txt");
    std::fs::write(&target_file, "").unwrap();

    let terminal = manager
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/usr/bin/vim".to_string()),
            args: Some(vec![
                "-u".to_string(),
                "NONE".to_string(),
                "-n".to_string(),
                target_file.to_string_lossy().to_string(),
            ]),
            cwd: Some(tmp.path().to_string_lossy().to_string()),
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();
    manager
        .assign_terminal_to_conversation(&terminal.id, "conv-vim-pty")
        .await
        .unwrap();

    // Wait for vim to enter the alternate screen buffer.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        if manager.get_terminal_modes(&terminal.id).await.active_buffer_name() == "alternate" {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "vim did not enter alternate screen buffer in time"
        );
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }

    // Drive vim inside the alternate buffer: insert text, escape, save & quit.
    let keys = vec![
        "i".to_string(),
        "Wait:50ms".to_string(),
        "h".to_string(),
        "i".to_string(),
        "-".to_string(),
        "s".to_string(),
        "g".to_string(),
        "Escape".to_string(),
        "Wait:50ms".to_string(),
        ":".to_string(),
        "w".to_string(),
        "q".to_string(),
        "Enter".to_string(),
    ];
    let write_res = manager
        .write_terminal_with_options(
            "conv-vim-pty",
            Some(&terminal.id),
            TerminalWriteOptions {
                keys: Some(&keys),
                expect_buffer: Some("alternate"),
                ..TerminalWriteOptions::default()
            },
        )
        .await;
    assert_eq!(write_res.status, TerminalWriteStatus::Written);
    assert!(write_res.bytes_written > 0);

    // Wait for vim to exit and return the terminal to the normal buffer.
    let exit_deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let saved = std::fs::read_to_string(&target_file).unwrap_or_default();
        let buf = manager.get_terminal_modes(&terminal.id).await.active_buffer_name();
        if saved.trim() == "hi-sg" && buf == "normal" {
            break;
        }
        assert!(
            std::time::Instant::now() < exit_deadline,
            "vim did not save/exit cleanly (buf={buf}, file={saved:?})"
        );
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    }

    // Subsequent write expecting alternate buffer must be refused with zero bytes written.
    let post_exit = manager
        .write_terminal_with_options(
            "conv-vim-pty",
            Some(&terminal.id),
            TerminalWriteOptions {
                keys: Some(&["l".to_string(), "s".to_string()]),
                expect_buffer: Some("alternate"),
                ..TerminalWriteOptions::default()
            },
        )
        .await;
    assert_eq!(post_exit.status, TerminalWriteStatus::BufferMismatch);
    assert_eq!(post_exit.bytes_written, 0);

    let _ = manager.kill_terminal(&terminal.id).await;
}

#[tokio::test]
async fn write_terminal_inline_until_timeout_sends_only_on_timeout_keys() {
    let (manager, _tmp) = test_manager().await;
    let terminal = manager
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/cat".to_string()),
            args: Some(vec![]),
            cwd: None,
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();
    manager
        .assign_terminal_to_conversation(&terminal.id, "conv-on-timeout")
        .await
        .unwrap();
    let keys: Vec<String> = ["a", "Until:READY;timeout=100ms", "b", "c"]
        .iter()
        .map(|k| k.to_string())
        .collect();
    let cleanup = vec!["z".to_string()];

    // Without a frontend handle the probe never matches, so the inline Until: times out.
    let with_cleanup = manager
        .write_terminal_with_options(
            "conv-on-timeout",
            Some(&terminal.id),
            TerminalWriteOptions {
                keys: Some(&keys),
                on_timeout: Some(&cleanup),
                ..TerminalWriteOptions::default()
            },
        )
        .await;
    assert_eq!(with_cleanup.status, TerminalWriteStatus::TriggerTimeout);
    assert_eq!(with_cleanup.bytes_written, 2, "expected only \"a\" + OnTimeout \"z\"");
    assert_eq!(with_cleanup.trigger_matched, Some(false));
    assert!(with_cleanup
        .reason
        .as_deref()
        .is_some_and(|r| r.contains("OnTimeout keys sent")));

    let without_cleanup = manager
        .write_terminal_with_options(
            "conv-on-timeout",
            Some(&terminal.id),
            TerminalWriteOptions {
                keys: Some(&keys),
                ..TerminalWriteOptions::default()
            },
        )
        .await;
    assert_eq!(without_cleanup.status, TerminalWriteStatus::TriggerTimeout);
    assert_eq!(without_cleanup.bytes_written, 1, "remaining keys must still be skipped");
    assert_eq!(manager.active_fast_sync_waiters(&terminal.id), 0);

    manager.kill_terminal(&terminal.id).await.unwrap();
}

#[test]
fn screen_guard_mismatch_checks_require_and_forbid() {
    let guard = TerminalScreenGuard {
        pattern: r"(?m)^\? ".to_string(),
        region: TerminalRegionBounds::default(),
    };
    let quiz_open = "field\n? Which key moves UP right now?";
    let quiz_closed = "field\nQUIZ ok +25";
    assert!(screen_guard_mismatch(quiz_open, &guard, true).is_none());
    assert!(screen_guard_mismatch(quiz_closed, &guard, true).is_some());
    assert!(screen_guard_mismatch(quiz_open, &guard, false).is_some());
    assert!(screen_guard_mismatch(quiz_closed, &guard, false).is_none());
}

#[tokio::test]
async fn write_terminal_screen_precondition_fails_closed_with_zero_bytes() {
    let (manager, _tmp) = test_manager().await;
    let terminal = manager
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/cat".to_string()),
            args: Some(vec![]),
            cwd: None,
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();
    manager
        .assign_terminal_to_conversation(&terminal.id, "conv-precondition")
        .await
        .unwrap();
    let keys = vec!["p".to_string()];
    let guard = TerminalScreenGuard {
        pattern: "READY".to_string(),
        region: TerminalRegionBounds::default(),
    };
    // Without a frontend handle the screen is unreadable, so both guards must refuse.
    for (require, forbid) in [(Some(guard.clone()), None), (None, Some(guard.clone()))] {
        let result = manager
            .write_terminal_with_options(
                "conv-precondition",
                Some(&terminal.id),
                TerminalWriteOptions {
                    keys: Some(&keys),
                    require_screen: require,
                    forbid_screen: forbid,
                    include_screen: true,
                    find_pattern: Some("READY"),
                    ..TerminalWriteOptions::default()
                },
            )
            .await;
        assert_eq!(result.status, TerminalWriteStatus::PreconditionFailed);
        assert_eq!(result.bytes_written, 0);
        assert!(
            result.screen.is_some(),
            "IncludeScreen=true must attach screen snapshot on PreconditionFailed"
        );
    }
    manager.kill_terminal(&terminal.id).await.unwrap();
}

#[tokio::test]
async fn spawn_terminal_with_env_exposes_supergravity_model() {
    let (manager, _tmp) = test_manager().await;
    let terminal = manager
        .spawn_terminal_with_env(
            SpawnTerminalRequest {
                shell: Some("/bin/sh".to_string()),
                args: Some(vec!["-c".to_string(), "echo MODEL=[$SUPERGRAVITY_MODEL]; sleep 2".to_string()]),
                cwd: None,
                cols: Some(80),
                rows: Some(24),
            },
            HashMap::from([("SUPERGRAVITY_MODEL".to_string(), "test/model-x".to_string())]),
        )
        .await
        .unwrap();
    manager
        .assign_terminal_to_conversation(&terminal.id, "conv-model-env")
        .await
        .unwrap();
    let read = manager
        .read_terminal(
            "conv-model-env",
            Some(&terminal.id),
            TerminalReadSince::Offset(0),
            3_000,
            Some("MODEL=[test/model-x]"),
            16_000,
        )
        .await;
    assert_eq!(read.match_found, Some(true), "output={:?}", read.new_output);
    let _ = manager.kill_terminal(&terminal.id).await;
}

#[tokio::test]
async fn write_terminal_trigger_timeout_uses_caller_screen_options_and_find() {
    let (manager, _tmp) = test_manager().await;
    let terminal = manager
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/cat".to_string()),
            args: Some(vec![]),
            cwd: None,
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();
    manager
        .assign_terminal_to_conversation(&terminal.id, "conv-timeout-screen")
        .await
        .unwrap();

    // Cropped inline Until: region (10:10:20:21) with caller IncludeScreen=true (uncropped) + Find.
    // On trigger_timeout, the returned screen must come from the caller's options, not the 1x2 probe.
    let keys: Vec<String> = vec!["Until:READY@10:10:20:21;timeout=80ms".to_string()];
    let res = manager
        .write_terminal_with_options(
            "conv-timeout-screen",
            Some(&terminal.id),
            TerminalWriteOptions {
                keys: Some(&keys),
                include_screen: true,
                max_chars: 8_000,
                since_fingerprint: Some("fp-prev"),
                include_row_numbers: true,
                find_pattern: Some("●"),
                ..TerminalWriteOptions::default()
            },
        )
        .await;
    assert_eq!(res.status, TerminalWriteStatus::TriggerTimeout);
    assert_eq!(res.bytes_written, 0);
    let screen = res
        .screen
        .expect("IncludeScreen=true must attach screen snapshot on trigger_timeout");
    assert!(
        screen.region.is_none(),
        "timeout screen must not inherit the cropped Until: probe region: {:?}",
        screen.region
    );

    let _ = manager.kill_terminal(&terminal.id).await;
}
