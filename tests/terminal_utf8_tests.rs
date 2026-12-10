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
    decode_utf8_boundary as decode, SpawnTerminalRequest, TerminalManager, WriteTerminalRequest,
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
        "import sys\n\ndata = b'A'*4094 + b'\\xe2\\x94\\x80' + b'B'*20 + b'\\n'\nsys.stdout.buffer.write(data)\nsys.stdout.buffer.flush()\n",
    )
    .unwrap();

    tm.write_terminal(WriteTerminalRequest {
        terminal_id: term.id.clone(),
        data: format!("python3 {} ; echo PTY_UTF8_DONE\n", script.display()),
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
        "expected the split box-drawing character to survive intact"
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

