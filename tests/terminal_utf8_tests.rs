//! Regression tests for UTF-8 boundary handling in terminal output reads.
//!
//! PTY and pipe reads are byte-oriented, so a multi-byte character can straddle
//! two reads. Decoding each read independently replaced the split character
//! with U+FFFD and dropped its remaining bytes, corrupting escape sequences and
//! leaving full-screen TUIs (k9s and similar) rendering as raw escape codes.

use std::time::Duration;
use tempfile::TempDir;

use supergravity::config::ConfigManager;
use supergravity::terminal::{
    decode_utf8_boundary as decode, SpawnTerminalRequest, TerminalManager, TerminalReadSince,
    TerminalReadStatus, TerminalWriteStatus, WriteTerminalRequest,
};

/// Split a byte slice at every possible offset and confirm the boundary-aware
/// decoder reassembles it exactly, with no U+FFFD and no lost bytes.
#[test]
fn decoder_reassembles_split_multibyte_sequences_at_every_offset() {
    // Box drawing, emoji, and CJK cover 3-, 4-, and 3-byte sequences.
    let payload = "─│┌┐└┘\u{1F60E}\u{1F600}中文\u{2500}\u{FFFD}";
    let bytes = payload.as_bytes().to_vec();

    for split_at in 0..=bytes.len() {
        let mut pending = bytes[..split_at].to_vec();
        let mut decoded = String::new();

        // Feed the first half, then the remainder, as two separate reads.
        if let Some(chunk) = decode(&mut pending) {
            decoded.push_str(&chunk);
        }
        pending.extend_from_slice(&bytes[split_at..]);
        if let Some(chunk) = decode(&mut pending) {
            decoded.push_str(&chunk);
        }
        // Flush any trailing partial sequence, as the read loops do on EOF.
        if !pending.is_empty() {
            decoded.push_str(&String::from_utf8_lossy(&pending));
            pending.clear();
        }

        assert_eq!(
            decoded, payload,
            "payload reassembled incorrectly when split at byte {}",
            split_at
        );
        assert!(
            !decoded.contains('\u{FFFD}') || payload.contains('\u{FFFD}'),
            "unexpected U+FFFD when split at byte {}",
            split_at
        );
    }
}

/// A long escape-sequence stream must survive byte-boundary splits intact,
/// which is the condition that made TUIs print raw codes.
#[test]
fn decoder_preserves_escape_sequences_across_boundary() {
    let mut stream = String::new();
    for _ in 0..500 {
        stream.push_str("\u{1b}[23;3H\u{1b}[38;2;0;255;255;48;2;0;0;0m─\u{1b}[0m");
    }
    let bytes = stream.as_bytes().to_vec();

    // Split mid-escape-sequence and mid-character on purpose.
    let mut pending: Vec<u8> = Vec::new();
    let mut decoded = String::new();
    let mut offset = 0;
    while offset < bytes.len() {
        let take = (bytes.len() - offset).min(997); // odd size, splits sequences
        pending.extend_from_slice(&bytes[offset..offset + take]);
        if let Some(chunk) = decode(&mut pending) {
            decoded.push_str(&chunk);
        }
        offset += take;
    }
    if !pending.is_empty() {
        decoded.push_str(&String::from_utf8_lossy(&pending));
    }

    assert_eq!(decoded, stream, "escape stream was corrupted by splitting");
    assert!(!decoded.contains('\u{FFFD}'), "unexpected U+FFFD in escape stream");
}

/// Nothing decodable yet must return None rather than emitting a partial char.
#[test]
fn decoder_holds_partial_sequence_until_complete() {
    let mut pending = vec![0xe2, 0x94]; // first two bytes of U+2500
    assert_eq!(decode(&mut pending), None);
    assert_eq!(pending.len(), 2, "partial bytes must stay buffered");

    pending.push(0x80); // completes U+2500
    assert_eq!(decode(&mut pending), Some("─".to_string()));
    assert!(pending.is_empty(), "completed bytes must be drained");
}

/// An empty buffer must not produce an empty emission.
#[test]
fn decoder_returns_none_for_empty_buffer() {
    let mut pending: Vec<u8> = Vec::new();
    assert_eq!(decode(&mut pending), None);
}

/// A stalled multi-byte sequence must not grow without bound.
#[test]
fn decoder_flushes_oversized_stalled_sequence() {
    // Eight stray continuation bytes that can never form a valid sequence.
    let mut pending = vec![0x80u8; 12];
    let out = decode(&mut pending);
    assert!(out.is_some(), "oversized stalled sequence should be flushed");
    assert!(pending.is_empty(), "buffer must be cleared after flush");
}

/// End-to-end through a real PTY: a multi-byte character split across the
/// 4096-byte read boundary must arrive intact.
#[tokio::test]
async fn pty_delivers_multibyte_char_split_across_reads() {
    let tmp = TempDir::new().unwrap();
    let cfg_path = tmp.path().join("config.toml");
    let config = ConfigManager::new_with_path(&cfg_path).await.unwrap();
    let tm = TerminalManager::new(config).await.unwrap();

    let term = tm
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/sh".to_string()),
            args: None,
            cwd: Some(tmp.path().to_string_lossy().to_string()),
            cols: Some(200),
            rows: Some(40),
        })
        .await
        .unwrap();

    // 4094 filler bytes then U+2500 (E2 94 80): the read buffer is 4096 bytes,
    // so the character straddles the first and second read.
    let script = tmp.path().join("emit.py");
    std::fs::write(
        &script,
        "import sys\n\ndata = b'A'*4094 + b'\\xe2\\x94\\x80' + b'B'*20 + b'\\nPTY_UTF8_DONE\\n'\nsys.stdout.buffer.write(data)\nsys.stdout.buffer.flush()\n",
    )
    .unwrap();

    tm.write_terminal(WriteTerminalRequest {
        terminal_id: term.id.clone(),
        data: format!("python3 {}\n", script.display()),
    })
    .await
    .unwrap();

    let mut out = String::new();
    for _ in 0..100 {
        if let Some(o) = tm.get_output(&term.id).await {
            out = o;
            if out.contains("PTY_UTF8_DONE") {
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    tm.kill_terminal(&term.id).await.unwrap();

    assert!(
        out.contains("PTY_UTF8_DONE"),
        "expected the emitter to finish"
    );
    assert!(
        out.contains('─'),
        "expected the split box-drawing character to survive intact; output prefix: {:?}",
        out.chars().take(160).collect::<String>()
    );
    // U+FFFD may legitimately appear when the payload itself contains one;
    // count occurrences beyond what the payload accounts for.
    let stray = out.matches('\u{FFFD}').count();
    assert_eq!(
        stray, 0,
        "expected no U+FFFD from the split character, found {} replacement chars",
        stray
    );
}

#[tokio::test]
async fn closing_terminal_prunes_its_record_and_output_history() {
    let tmp = TempDir::new().unwrap();
    let cfg_path = tmp.path().join("config.toml");
    let config = ConfigManager::new_with_path(&cfg_path).await.unwrap();
    let tm = TerminalManager::new(config).await.unwrap();

    let term = tm
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/sh".to_string()),
            args: None,
            cwd: Some(tmp.path().to_string_lossy().to_string()),
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();
    tm.focus_terminal_for_conversation(&term.id, "conversation-a")
        .await
        .unwrap();
    tm.send_output(&term.id, "captured output").await.unwrap();
    assert!(tm.get_output(&term.id).await.is_some());

    tm.kill_terminal(&term.id).await.unwrap();

    assert!(tm.get_terminal(&term.id).await.is_none());
    assert!(tm.terminal_owner(&term.id).await.is_none());
    assert!(tm
        .list_terminals()
        .await
        .iter()
        .all(|item| item.id != term.id));
    assert!(tm.get_output(&term.id).await.is_none());
    let closed = tm
        .read_terminal(
            "conversation-a",
            Some(&term.id),
            TerminalReadSince::Last,
            0,
            None,
            100,
        )
        .await;
    assert_eq!(closed.status, TerminalReadStatus::Closed);
    let no_focus = tm
        .read_terminal(
            "conversation-a",
            None,
            TerminalReadSince::Last,
            0,
            None,
            100,
        )
        .await;
    assert_eq!(no_focus.status, TerminalReadStatus::Missing);
}

#[cfg(unix)]
#[tokio::test]
async fn closing_terminal_kills_processes_in_its_pty_group() {
    let tmp = TempDir::new().unwrap();
    let cfg_path = tmp.path().join("config.toml");
    let config = ConfigManager::new_with_path(&cfg_path).await.unwrap();
    let tm = TerminalManager::new(config).await.unwrap();
    let child_pid_path = tmp.path().join("child.pid");
    let grandchild_pid_path = tmp.path().join("grandchild.pid");
    let command = format!(
        "(/bin/sh -c 'sleep 60 & echo $! > \"{}\"; wait') & echo $! > \"{}\"; wait",
        grandchild_pid_path.display(),
        child_pid_path.display(),
    );
    let term = tm
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/sh".to_string()),
            args: Some(vec!["-c".to_string(), command]),
            cwd: Some(tmp.path().to_string_lossy().to_string()),
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();

    let mut child_pid = None;
    let mut grandchild_pid = None;
    for _ in 0..100 {
        child_pid = std::fs::read_to_string(&child_pid_path)
            .ok()
            .and_then(|pid| pid.trim().parse::<i32>().ok());
        grandchild_pid = std::fs::read_to_string(&grandchild_pid_path)
            .ok()
            .and_then(|pid| pid.trim().parse::<i32>().ok());
        if child_pid.is_some() && grandchild_pid.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let child_pid = child_pid.expect("shell should have started its child process");
    let grandchild_pid =
        grandchild_pid.expect("child shell should have started its grandchild process");
    tm.kill_terminal(&term.id).await.unwrap();

    let mut live_pids = Vec::new();
    for _ in 0..50 {
        live_pids = [child_pid, grandchild_pid]
            .into_iter()
            .filter(|pid| unsafe { libc::kill(*pid, 0) == 0 })
            .collect();
        if live_pids.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    if !live_pids.is_empty() {
        for pid in &live_pids {
            unsafe {
                libc::kill(*pid, libc::SIGKILL);
            }
        }
    }
    assert!(
        live_pids.is_empty(),
        "closing a terminal must kill its child and grandchild processes: {live_pids:?}"
    );
}

#[tokio::test]
async fn bounded_output_history_trims_at_utf8_boundaries() {
    let tmp = TempDir::new().unwrap();
    let cfg_path = tmp.path().join("config.toml");
    let config = ConfigManager::new_with_path(&cfg_path).await.unwrap();
    let tm = TerminalManager::new(config).await.unwrap();
    let term = tm
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/sh".to_string()),
            args: None,
            cwd: Some(tmp.path().to_string_lossy().to_string()),
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();

    let chunk = format!("{}─{}", "a".repeat(249_999), "b".repeat(249_998));
    tm.send_output(&term.id, &chunk).await.unwrap();
    let output = tm.get_output(&term.id).await.unwrap();

    assert!(output.len() <= 250_000);
    assert!(output.ends_with(&"b".repeat(249_998)));
    tm.focus_terminal_for_conversation(&term.id, "conversation-a")
        .await
        .unwrap();
    let read = tm
        .read_terminal(
            "conversation-a",
            Some(&term.id),
            TerminalReadSince::Offset(0),
            0,
            None,
            100,
        )
        .await;
    assert!(read.truncated);
    assert_eq!(read.new_output.chars().count(), 100);
    assert!(read.available_start > 0);
    tm.kill_terminal(&term.id).await.unwrap();
}

#[tokio::test]
async fn terminal_reads_use_independent_conversation_cursors_and_enforce_ownership() {
    let tmp = TempDir::new().unwrap();
    let cfg_path = tmp.path().join("config.toml");
    let config = ConfigManager::new_with_path(&cfg_path).await.unwrap();
    let tm = TerminalManager::new(config).await.unwrap();
    let term = tm
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/sh".to_string()),
            args: Some(vec!["-c".to_string(), "sleep 60".to_string()]),
            cwd: Some(tmp.path().to_string_lossy().to_string()),
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();
    let unowned = tm
        .read_terminal(
            "conversation-a",
            Some(&term.id),
            TerminalReadSince::Last,
            0,
            None,
            100,
        )
        .await;
    assert_eq!(unowned.status, TerminalReadStatus::Missing);
    assert!(unowned
        .reason
        .as_deref()
        .is_some_and(|reason| reason.contains("focus")));
    tm.focus_terminal_for_conversation(&term.id, "conversation-a")
        .await
        .unwrap();
    assert_eq!(
        tm.get_terminal(&term.id)
            .await
            .unwrap()
            .conversation_id
            .as_deref(),
        Some("conversation-a")
    );
    tm.send_output(&term.id, "first─\n").await.unwrap();

    let first = tm
        .read_terminal(
            "conversation-a",
            Some(&term.id),
            TerminalReadSince::Last,
            0,
            None,
            100,
        )
        .await;
    assert_eq!(first.status, TerminalReadStatus::Running);
    assert_eq!(first.new_output, "first─\n");
    assert_eq!(first.cursor, "first─\n".len() as u64);

    let repeated = tm
        .read_terminal(
            "conversation-a",
            Some(&term.id),
            TerminalReadSince::Last,
            0,
            None,
            100,
        )
        .await;
    assert!(repeated.new_output.is_empty());
    assert_eq!(repeated.cursor, first.cursor);

    let focused = tm
        .read_terminal(
            "conversation-a",
            None,
            TerminalReadSince::Last,
            0,
            None,
            100,
        )
        .await;
    assert_eq!(focused.terminal_id.as_deref(), Some(term.id.as_str()));
    assert_eq!(focused.resolution, supergravity::terminal::TerminalTargetResolution::Focused);
    assert!(focused.new_output.is_empty());

    let other_conversation = tm
        .read_terminal(
            "conversation-b",
            Some(&term.id),
            TerminalReadSince::Offset(0),
            0,
            None,
            100,
        )
        .await;
    assert_eq!(other_conversation.status, TerminalReadStatus::Missing);
    assert!(other_conversation.terminal_id.is_none());

    let invalid_cursor = tm
        .read_terminal(
            "conversation-a",
            Some(&term.id),
            TerminalReadSince::Offset(first.cursor + 1),
            0,
            None,
            100,
        )
        .await;
    assert_eq!(invalid_cursor.status, TerminalReadStatus::InvalidCursor);
    let mid_character_cursor = tm
        .read_terminal(
            "conversation-a",
            Some(&term.id),
            TerminalReadSince::Offset("first".len() as u64 + 1),
            0,
            None,
            100,
        )
        .await;
    assert_eq!(
        mid_character_cursor.status,
        TerminalReadStatus::InvalidCursor
    );
    tm.kill_terminal(&term.id).await.unwrap();
}

#[tokio::test]
async fn terminal_read_waits_for_literal_match_and_reports_timeout_without_consuming() {
    let tmp = TempDir::new().unwrap();
    let cfg_path = tmp.path().join("config.toml");
    let config = ConfigManager::new_with_path(&cfg_path).await.unwrap();
    let tm = TerminalManager::new(config).await.unwrap();
    let term = tm
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/sh".to_string()),
            args: Some(vec!["-c".to_string(), "sleep 60".to_string()]),
            cwd: Some(tmp.path().to_string_lossy().to_string()),
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();
    tm.assign_terminal_to_conversation(&term.id, "conversation-a")
        .await
        .unwrap();

    let producer = tm.clone();
    let terminal_id = term.id.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(40)).await;
        producer.send_output(&terminal_id, "ready\n").await.unwrap();
    });
    let matched = tm
        .read_terminal(
            "conversation-a",
            Some(&term.id),
            TerminalReadSince::Last,
            1_000,
            Some("ready"),
            100,
        )
        .await;
    assert_eq!(matched.match_found, Some(true));
    assert_eq!(matched.new_output, "ready\n");

    let timed_out = tm
        .read_terminal(
            "conversation-a",
            Some(&term.id),
            TerminalReadSince::Last,
            30,
            Some("never"),
            100,
        )
        .await;
    assert_eq!(timed_out.status, TerminalReadStatus::Timeout);
    assert!(timed_out.new_output.is_empty());
    assert_eq!(timed_out.cursor, matched.cursor);
    tm.send_output(&term.id, "later\n").await.unwrap();
    let after_timeout = tm
        .read_terminal(
            "conversation-a",
            Some(&term.id),
            TerminalReadSince::Last,
            0,
            None,
            100,
        )
        .await;
    assert_eq!(after_timeout.new_output, "later\n");
    tm.kill_terminal(&term.id).await.unwrap();
}

#[tokio::test]
async fn raw_terminal_writer_sends_bare_keystrokes_without_newline() {
    let tmp = TempDir::new().unwrap();
    let cfg_path = tmp.path().join("config.toml");
    let config = ConfigManager::new_with_path(&cfg_path).await.unwrap();
    let tm = TerminalManager::new(config).await.unwrap();
    let term = tm
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/cat".to_string()),
            args: None,
            cwd: Some(tmp.path().to_string_lossy().to_string()),
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();
    tm.focus_terminal_for_conversation(&term.id, "conversation-a")
        .await
        .unwrap();

    let written = tm
        .write_terminal_for_conversation("conversation-a", Some(&term.id), "j")
        .await;
    assert_eq!(written.status, TerminalWriteStatus::Written);
    assert_eq!(written.bytes_written, 1);
    assert_eq!(written.resolution, supergravity::terminal::TerminalTargetResolution::Explicit);

    let output = tm
        .read_terminal(
            "conversation-a",
            Some(&term.id),
            TerminalReadSince::Last,
            1_000,
            Some("j"),
            100,
        )
        .await;
    assert_eq!(output.match_found, Some(true));
    assert!(output.new_output.ends_with('j'));
    assert!(
        !output.new_output.contains('\n'),
        "raw write must not append a newline: {:?}",
        output.new_output
    );
    tm.kill_terminal(&term.id).await.unwrap();
}

#[tokio::test]
async fn raw_terminal_writer_decodes_control_escapes_before_writing_to_the_pty() {
    let tmp = TempDir::new().unwrap();
    let cfg_path = tmp.path().join("config.toml");
    let config = ConfigManager::new_with_path(&cfg_path).await.unwrap();
    let tm = TerminalManager::new(config).await.unwrap();
    let term = tm
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/sh".to_string()),
            args: Some(vec![
                "-c".to_string(),
                "stty -icanon -echo -isig; printf READY; od -An -tx1 -v -N4; printf 'DONE\\n'"
                    .to_string(),
            ]),
            cwd: Some(tmp.path().to_string_lossy().to_string()),
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();
    tm.assign_terminal_to_conversation(&term.id, "conversation-a")
        .await
        .unwrap();

    let ready = tm
        .read_terminal(
            "conversation-a",
            Some(&term.id),
            TerminalReadSince::Offset(0),
            1_000,
            Some("READY"),
            500,
        )
        .await;
    assert_eq!(ready.match_found, Some(true));

    let written = tm
        .write_terminal_for_conversation(
            "conversation-a",
            Some(&term.id),
            r"\u001b[A\u0003",
        )
        .await;
    assert_eq!(written.status, TerminalWriteStatus::Written);
    assert_eq!(written.bytes_written, 4);

    // Poll from the full history until the shell finishes dumping the
    // keystrokes. A single read can race the od output: the match text
    // may arrive before the hex dump is appended, and the read returns
    // as soon as the match is found.
    let mut done = tm
        .read_terminal(
            "conversation-a",
            Some(&term.id),
            TerminalReadSince::Offset(0),
            1_000,
            Some("DONE"),
            500,
        )
        .await;
    let mut attempts = 0;
    while done.match_found != Some(true) && attempts < 20 {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        done = tm
            .read_terminal(
                "conversation-a",
                Some(&term.id),
                TerminalReadSince::Offset(0),
                100,
                Some("DONE"),
                500,
            )
            .await;
        attempts += 1;
    }
    assert_eq!(
        done.match_found,
        Some(true),
        "PTY output was {:?}",
        done.new_output
    );
    let output_without_whitespace: String = done
        .new_output
        .chars()
        .filter(|character| !character.is_ascii_whitespace())
        .collect();
    assert!(
        output_without_whitespace.contains("1b5b4103"),
        "PTY output was {:?}",
        done.new_output
    );
    tm.kill_terminal(&term.id).await.unwrap();
}

#[tokio::test]
async fn terminal_read_match_does_not_match_the_command_echo() {
    let tmp = TempDir::new().unwrap();
    let cfg_path = tmp.path().join("config.toml");
    let config = ConfigManager::new_with_path(&cfg_path).await.unwrap();
    let tm = TerminalManager::new(config).await.unwrap();
    let term = tm
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/sh".to_string()),
            args: Some(vec!["-c".to_string(), "sleep 60".to_string()]),
            cwd: Some(tmp.path().to_string_lossy().to_string()),
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();
    tm.assign_terminal_to_conversation(&term.id, "conversation-a")
        .await
        .unwrap();

    let start = tm
        .read_terminal(
            "conversation-a",
            Some(&term.id),
            TerminalReadSince::Last,
            0,
            None,
            100,
        )
        .await;
    let written = tm
        .write_terminal_for_conversation(
            "conversation-a",
            Some(&term.id),
            "echo_only_marker\n",
        )
        .await;
    assert_eq!(written.status, TerminalWriteStatus::Written);

    let echo_match = tm
        .read_terminal(
            "conversation-a",
            Some(&term.id),
            TerminalReadSince::Offset(start.cursor),
            150,
            Some("echo_only_marker"),
            500,
        )
        .await;
    assert_eq!(echo_match.status, TerminalReadStatus::Timeout);
    assert_eq!(echo_match.match_found, Some(false));

    let raw_echo = tm
        .read_terminal(
            "conversation-a",
            Some(&term.id),
            TerminalReadSince::Offset(start.cursor),
            0,
            None,
            500,
        )
        .await;
    assert!(raw_echo.new_output.contains("echo_only_marker"));

    tm.send_output(&term.id, "REAL_RESULT\n").await.unwrap();
    let real_match = tm
        .read_terminal(
            "conversation-a",
            Some(&term.id),
            TerminalReadSince::Offset(start.cursor),
            1_000,
            Some("REAL_RESULT"),
            500,
        )
        .await;
    assert_eq!(real_match.match_found, Some(true));
    assert!(real_match.new_output.contains("echo_only_marker"));
    assert!(real_match.new_output.contains("REAL_RESULT"));
    tm.kill_terminal(&term.id).await.unwrap();
}

#[tokio::test]
async fn pty_resize_readback_matches_child_stty_size() {
    let tmp = TempDir::new().unwrap();
    let cfg_path = tmp.path().join("config.toml");
    let config = ConfigManager::new_with_path(&cfg_path).await.unwrap();
    let tm = TerminalManager::new(config).await.unwrap();
    let term = tm
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/sh".to_string()),
            args: None,
            cwd: Some(tmp.path().to_string_lossy().to_string()),
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();

    let resized = tm
        .resize_terminal(supergravity::terminal::ResizeTerminalRequest {
            terminal_id: term.id.clone(),
            cols: 132,
            rows: 42,
        })
        .await
        .unwrap();
    assert_eq!((resized.requested_cols, resized.requested_rows), (132, 42));
    assert_eq!((resized.actual_cols, resized.actual_rows), (Some(132), Some(42)));

    tm.write_terminal(WriteTerminalRequest {
        terminal_id: term.id.clone(),
        data: "stty size\n".to_string(),
    })
    .await
    .unwrap();
    let mut output = String::new();
    for _ in 0..100 {
        output = tm.get_output(&term.id).await.unwrap_or_default();
        if output.contains("42 132") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    tm.kill_terminal(&term.id).await.unwrap();
    assert!(
        output.contains("42 132"),
        "child stty size did not report the resized PTY dimensions: {output:?}"
    );
}

/// B2 acceptance criterion 4: a terminal spawned without explicit dimensions
/// must come up at the configured size, not a hardcoded pair. The old code
/// passed cols: 100 / rows: 28 while TerminalConfig defaults to 120x30, so the
/// PTY was resized underneath the agent once the viewport measured itself.
#[cfg(unix)]
#[tokio::test]
async fn spawned_terminal_uses_configured_dimensions_without_explicit_size() {
    let tmp = TempDir::new().unwrap();
    let cfg_path = tmp.path().join("config.toml");
    let config = ConfigManager::new_with_path(&cfg_path).await.unwrap();
    let mut terminal_config = config.get_terminal_config().await;
    terminal_config.cols = 111;
    terminal_config.rows = 33;
    config.set_terminal_config(terminal_config).await.unwrap();

    let tm = TerminalManager::new(config).await.unwrap();
    let term = tm
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/sh".to_string()),
            args: None,
            cwd: Some(tmp.path().to_string_lossy().to_string()),
            cols: None,
            rows: None,
        })
        .await
        .unwrap();

    assert_eq!((term.cols, term.rows), (111, 33));

    tm.write_terminal(WriteTerminalRequest {
        terminal_id: term.id.clone(),
        data: "stty size\n".to_string(),
    })
    .await
    .unwrap();
    let mut output = String::new();
    for _ in 0..100 {
        output = tm.get_output(&term.id).await.unwrap_or_default();
        if output.contains("33 111") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    tm.kill_terminal(&term.id).await.unwrap();
    assert!(
        output.contains("33 111"),
        "child stty size did not report the configured PTY dimensions: {output:?}"
    );
}

/// B2 acceptance criterion 5: readiness waits are bounded and report failure
/// instead of hanging. Before any viewport resize or shell output, both waits
/// must time out with false; after the resize and the first output they must
/// resolve true immediately.
#[cfg(unix)]
#[tokio::test]
async fn readiness_waits_time_out_before_ready_and_resolve_after() {
    let tmp = TempDir::new().unwrap();
    let cfg_path = tmp.path().join("config.toml");
    let config = ConfigManager::new_with_path(&cfg_path).await.unwrap();
    let tm = TerminalManager::new(config).await.unwrap();
    let term = tm
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/sh".to_string()),
            args: Some(vec!["-c".to_string(), "exec cat".to_string()]),
            cwd: Some(tmp.path().to_string_lossy().to_string()),
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();

    assert!(!tm
        .wait_for_ui_ready(&term.id, Duration::from_millis(50))
        .await
        .unwrap());
    assert!(!tm
        .wait_for_initial_output(&term.id, Duration::from_millis(50))
        .await
        .unwrap());

    tm.resize_terminal(supergravity::terminal::ResizeTerminalRequest {
        terminal_id: term.id.clone(),
        cols: 90,
        rows: 30,
    })
    .await
    .unwrap();
    tm.write_terminal(WriteTerminalRequest {
        terminal_id: term.id.clone(),
        data: "HELLO\n".to_string(),
    })
    .await
    .unwrap();

    assert!(tm
        .wait_for_ui_ready(&term.id, Duration::from_millis(500))
        .await
        .unwrap());
    assert!(tm
        .wait_for_initial_output(&term.id, Duration::from_millis(500))
        .await
        .unwrap());

    tm.kill_terminal(&term.id).await.unwrap();
}

/// B2 acceptance criterion 6: the agent can read a terminal's accumulated
/// output through the read tool, including a Match wait that skips past the
/// command echo, without running ps or lsof.
#[cfg(unix)]
#[tokio::test]
async fn read_terminal_returns_accumulated_output_and_waits_for_match() {
    let tmp = TempDir::new().unwrap();
    let cfg_path = tmp.path().join("config.toml");
    let config = ConfigManager::new_with_path(&cfg_path).await.unwrap();
    let tm = TerminalManager::new(config).await.unwrap();
    let term = tm
        .spawn_terminal(SpawnTerminalRequest {
            shell: Some("/bin/sh".to_string()),
            args: Some(vec!["-c".to_string(), "exec cat".to_string()]),
            cwd: Some(tmp.path().to_string_lossy().to_string()),
            cols: Some(80),
            rows: Some(24),
        })
        .await
        .unwrap();
    tm.assign_terminal_to_conversation(&term.id, "conversation-a")
        .await
        .unwrap();

    tm.write_terminal(WriteTerminalRequest {
        terminal_id: term.id.clone(),
        data: "echo MARKER_42\n".to_string(),
    })
    .await
    .unwrap();

    let read = tm
        .read_terminal(
            "conversation-a",
            Some(&term.id),
            TerminalReadSince::Last,
            2_000,
            Some("MARKER_42"),
            8_000,
        )
        .await;
    assert_eq!(read.status, TerminalReadStatus::Running);
    assert_eq!(read.match_found, Some(true));
    assert!(
        read.new_output.contains("MARKER_42"),
        "read did not return the accumulated output: {read:?}"
    );

    tm.kill_terminal(&term.id).await.unwrap();
}

