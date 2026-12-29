//! Terminal Management for Supergravity
//!
//! Manages pseudo-terminals (PTY) for the integrated terminal drawer.

use std::collections::{HashMap, HashSet, VecDeque};
#[cfg(unix)]
use std::os::unix::io::{FromRawFd, RawFd};
#[cfg(not(unix))]
type RawFd = i32;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::Emitter;
use tokio::sync::{broadcast, oneshot, watch, Mutex, RwLock};
use uuid::Uuid;

use crate::config::ConfigManager;

pub mod app_registry;
mod bridge;
pub mod input;
mod watcher;

pub use input::{
    encode_semantic_key, encode_semantic_keys, format_agent_input_summary,
    split_semantic_key_steps, strip_ansi_escapes, TerminalInputStep, TerminalModeTracker,
    TerminalModes, TerminalShellEvent, TerminalShellEventKind, TerminalShellPhase,
    TerminalShellState,
};

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TerminalCoopMode {
    Watch,
    CoPilot,
    #[default]
    Drive,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Terminal {
    pub id: String,
    #[serde(default)]
    pub conversation_id: Option<String>,
    #[serde(default)]
    pub pid: Option<u32>,
    pub shell: String,
    pub args: Vec<String>,
    pub cwd: Option<String>,
    pub cols: u16,
    pub rows: u16,
    pub status: TerminalStatus,
    #[serde(default)]
    pub coop_mode: TerminalCoopMode,
    #[serde(default)]
    pub mcp_shared: bool,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub last_activity: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TerminalStatus {
    Starting,
    Running,
    Exited(i32),
    Closed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpawnTerminalRequest {
    pub shell: Option<String>,
    pub args: Option<Vec<String>>,
    pub cwd: Option<String>,
    pub cols: Option<u16>,
    pub rows: Option<u16>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WriteTerminalRequest {
    pub terminal_id: String,
    pub data: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResizeTerminalRequest {
    pub terminal_id: String,
    pub cols: u16,
    pub rows: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TerminalResizeResult {
    pub terminal_id: String,
    pub requested_cols: u16,
    pub requested_rows: u16,
    pub actual_cols: Option<u16>,
    pub actual_rows: Option<u16>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalReadSince {
    Last,
    Offset(u64),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TerminalReadStatus {
    Running,
    Exited,
    Closed,
    Missing,
    Ambiguous,
    Timeout,
    InvalidCursor,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TerminalTargetResolution {
    Explicit,
    Focused,
    SingleCandidate,
    Ambiguous,
    Missing,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalReadResult {
    pub terminal_id: Option<String>,
    pub status: TerminalReadStatus,
    pub resolution: TerminalTargetResolution,
    pub candidates: Vec<String>,
    pub reason: Option<String>,
    pub new_output: String,
    pub truncated: bool,
    pub cursor: u64,
    pub available_start: u64,
    pub available_end: u64,
    pub match_found: Option<bool>,
    pub exit_code: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TerminalWriteStatus {
    Written,
    TriggerTimeout,
    BufferMismatch,
    PreconditionFailed,
    ReadOnly,
    HumanTookControl,
    Cancelled,
    Missing,
    Ambiguous,
    Error,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TerminalRegionBounds {
    pub row_start: Option<u16>,
    pub row_end: Option<u16>,
    pub col_start: Option<u16>,
    pub col_end: Option<u16>,
}

#[derive(Debug, Clone)]
pub struct TerminalWaitUntil {
    pub pattern: String,
    pub timeout_ms: u64,
    pub region: TerminalRegionBounds,
}

#[derive(Debug, Clone)]
pub struct TerminalScreenGuard {
    pub pattern: String,
    pub region: TerminalRegionBounds,
}

#[derive(Debug, Clone, Default)]
pub struct TerminalWriteOptions<'a> {
    pub data: Option<&'a str>,
    pub keys: Option<&'a [String]>,
    pub expect_buffer: Option<&'a str>,
    pub wait_until: Option<TerminalWaitUntil>,
    /// Plain keys sent only when a WaitUntil / inline Until: step times out, replacing the skipped steps.
    pub on_timeout: Option<&'a [String]>,
    /// Refuse the write unless this matches a fresh screen read.
    pub require_screen: Option<TerminalScreenGuard>,
    /// Refuse the write (and withhold OnTimeout keys) if this matches a fresh screen read.
    pub forbid_screen: Option<TerminalScreenGuard>,
    pub wait_for_change_ms: Option<u64>,
    pub include_screen: bool,
    pub max_chars: usize,
    pub since_fingerprint: Option<&'a str>,
    pub include_row_numbers: bool,
    pub region: TerminalRegionBounds,
    pub find_pattern: Option<&'a str>,
    pub cancel_token: Option<tokio_util::sync::CancellationToken>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalWriteResult {
    pub terminal_id: Option<String>,
    pub status: TerminalWriteStatus,
    pub resolution: TerminalTargetResolution,
    pub candidates: Vec<String>,
    pub bytes_written: usize,
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_buffer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub human_idle_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger_matched: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger_waited_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen_changed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen: Option<TerminalScreenSnapshot>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TerminalStateRequestType {
    Screen,
    Selection,
    DraftWriteback,
    Image,
}

#[derive(Debug, Clone, Default)]
pub struct TerminalScreenOptions<'a> {
    pub max_chars: usize,
    pub since_fingerprint: Option<&'a str>,
    pub include_row_numbers: bool,
    pub trim_trailing_spaces: bool,
    pub region: TerminalRegionBounds,
    pub skip_cache: bool,
    pub find_pattern: Option<&'a str>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TerminalChangedRow {
    pub row: u16,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TerminalChangedCell {
    pub row: u16,
    pub col: u16,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fg: Option<u32>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct TerminalScreenRegion {
    pub row_start: u16,
    pub row_end: u16,
    pub col_start: u16,
    pub col_end: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TerminalHighlightedRow {
    pub row: u16,
    pub text: String,
    pub style: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalImageSnapshot {
    pub status: TerminalScreenStatus,
    pub bridge_reached: bool,
    pub terminal_id: String,
    pub resolution: TerminalTargetResolution,
    pub candidates: Vec<String>,
    pub captured_at: String,
    pub width: u32,
    pub height: u32,
    pub rows: u16,
    pub cols: u16,
    pub active_buffer: Option<String>,
    pub mime_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_base64: Option<String>,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct TerminalHighlightPoint {
    pub row: u16,
    pub col: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalHighlightEvent {
    pub terminal_id: String,
    pub row_start: u16,
    pub row_end: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub col_start: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub col_end: Option<u16>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<TerminalHighlightPoint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalHighlightResult {
    pub terminal_id: Option<String>,
    pub status: String,
    pub resolution: TerminalTargetResolution,
    pub candidates: Vec<String>,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TerminalWatchTarget {
    CommandExit,
    NonZeroExit,
    Pattern,
    Any,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TerminalWatchStatus {
    CommandExited,
    Matched,
    Timeout,
    Cancelled,
    Missing,
    Ambiguous,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalWatchResult {
    pub terminal_id: Option<String>,
    pub status: TerminalWatchStatus,
    pub resolution: TerminalTargetResolution,
    pub candidates: Vec<String>,
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched_line: Option<String>,
    #[serde(default)]
    pub shell_state: TerminalShellState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen: Option<TerminalScreenSnapshot>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TerminalDraftWritebackMode {
    ReplaceDraft,
    Append,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TerminalDraftWritebackStatus {
    Applied,
    NotInserted,
    Ambiguous,
    StaleSelection,
    NoSelection,
    Unavailable,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TerminalScreenStatus {
    Available,
    Unavailable,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalStateRequestEvent {
    pub request_id: String,
    pub conversation_id: String,
    pub terminal_id: String,
    pub terminal_shell: Option<String>,
    pub request_type: TerminalStateRequestType,
    pub max_chars: usize,
    #[serde(default)]
    pub selected_text: Option<String>,
    #[serde(default)]
    pub replacement_text: Option<String>,
    #[serde(default)]
    pub writeback_mode: Option<TerminalDraftWritebackMode>,
    #[serde(default)]
    pub since_fingerprint: Option<String>,
    #[serde(default)]
    pub include_row_numbers: bool,
    #[serde(default)]
    pub trim_trailing_spaces: bool,
    #[serde(default)]
    pub include_ruler: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_start: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_end: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub col_start: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub col_end: Option<u16>,
    #[serde(default)]
    pub skip_cache: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub find_pattern: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TerminalStateResponse {
    Screen {
        snapshot: TerminalScreenSnapshot,
    },
    Selection {
        selection: TerminalSelectionSnapshot,
    },
    DraftWriteback {
        result: TerminalDraftWritebackResult,
    },
    Image {
        image: TerminalImageSnapshot,
    },
}

/// A debounced "the rendered screen changed" signal emitted by the frontend
/// xterm bridge. Signal-only by design: it carries identity and a
/// fingerprint, never the screen content, so the consumer fetches the
/// current screen itself with `request_terminal_screen` when it cares.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalScreenChangeEvent {
    pub terminal_id: String,
    pub conversation_id: String,
    pub fingerprint: String,
    pub changed_at_ms: u64,
}

/// Outcome of `wait_for_terminal_change`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TerminalScreenChangeStatus {
    Changed,
    Timeout,
    Missing,
    Ambiguous,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalScreenChangeWaitResult {
    pub terminal_id: Option<String>,
    pub status: TerminalScreenChangeStatus,
    pub resolution: TerminalTargetResolution,
    pub candidates: Vec<String>,
    pub reason: Option<String>,
    pub fingerprint: Option<String>,
    pub changed_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen: Option<TerminalScreenSnapshot>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalScreenSnapshot {
    pub status: TerminalScreenStatus,
    pub bridge_reached: bool,
    pub terminal_id: String,
    pub resolution: TerminalTargetResolution,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<String>,
    pub captured_at: String,
    pub rows: u16,
    pub cols: u16,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub viewport_text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub viewport_colors: Vec<String>,
    pub cursor_x: Option<u16>,
    pub cursor_y: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor_line: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<String>,
    pub active_buffer: Option<String>,
    #[serde(default)]
    pub modes: TerminalModes,
    #[serde(default)]
    pub fingerprint: String,
    #[serde(default)]
    pub diff_applied: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changed_rows: Vec<TerminalChangedRow>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changed_cells: Vec<TerminalChangedCell>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub found_cells: Vec<TerminalChangedCell>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub highlighted_rows: Vec<TerminalHighlightedRow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elapsed_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_tick_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes_since_last_read: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<TerminalScreenRegion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub human_idle_ms: Option<u64>,
    #[serde(default)]
    pub shell_state: TerminalShellState,
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl TerminalScreenSnapshot {
    /// Strip high-token redundant fields before serializing a screen snapshot
    /// into an LLM tool result (`viewport_colors` is consumed internally by
    /// `identify_terminal_app`, and `viewport_text` duplicates `changed_rows`
    /// when `diff_applied` is true).
    pub fn compact_for_llm(&mut self) {
        self.viewport_colors.clear();
        if self.diff_applied {
            self.viewport_text.clear();
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalSelectionSnapshot {
    pub status: TerminalScreenStatus,
    pub bridge_reached: bool,
    pub terminal_id: String,
    pub resolution: TerminalTargetResolution,
    pub candidates: Vec<String>,
    pub captured_at: String,
    pub terminal_shell: Option<String>,
    pub selection: Option<String>,
    pub has_selection: Option<bool>,
    pub truncated: bool,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalDraftWritebackResult {
    pub terminal_id: String,
    pub bridge_reached: bool,
    pub status: TerminalDraftWritebackStatus,
    pub resolution: TerminalTargetResolution,
    pub candidates: Vec<String>,
    pub mode: Option<TerminalDraftWritebackMode>,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalOutput {
    pub terminal_id: String,
    pub data: String,
    pub exit_code: Option<i32>,
}

struct TerminalSessionControl {
    tx: tokio::sync::mpsc::UnboundedSender<TerminalInputWrite>,
    master_fd: Option<RawFd>,
    pid: Option<u32>,
}

struct TerminalInputWrite {
    data: String,
    acknowledgement: oneshot::Sender<std::io::Result<()>>,
}

/// Decode as much of `pending` as forms complete UTF-8 sequences, leaving any
/// trailing partial sequence buffered for the next read.
///
/// PTY and pipe reads are byte-oriented, so a multi-byte character (box
/// drawing, emoji, or any non-ASCII text) can straddle two reads. Decoding
/// each read independently with `from_utf8_lossy` replaces the split
/// character with U+FFFD and discards its remaining bytes, which corrupts
/// escape sequences and leaves full-screen TUIs rendering as raw codes.
///
/// Returns `None` when nothing complete is available yet.
pub fn decode_utf8_boundary(pending: &mut Vec<u8>) -> Option<String> {
    if pending.is_empty() {
        return None;
    }

    let complete = match std::str::from_utf8(pending) {
        Ok(s) => s.len(),
        Err(err) => err.valid_up_to(),
    };

    if complete == 0 {
        // Nothing decodable yet; guard against unbounded growth if a
        // multi-byte sequence never completes.
        if pending.len() > 8 {
            let data = String::from_utf8_lossy(pending).to_string();
            pending.clear();
            return Some(data);
        }
        return None;
    }

    let data = String::from_utf8(pending[..complete].to_vec())
        .ok()
        .or_else(|| Some(String::from_utf8_lossy(&pending[..complete]).to_string()))?;
    pending.drain(..complete);

    if data.is_empty() {
        return None;
    }
    Some(data)
}

#[derive(Debug, Clone, Default)]
struct OutputHistory {
    data: String,
    start_offset: u64,
    next_offset: u64,
}

#[derive(Debug, Clone)]
struct PendingTerminalEcho {
    start_offset: u64,
    expected: String,
}

#[derive(Debug, Clone)]
struct TerminalTarget {
    terminal_id: Option<String>,
    resolution: TerminalTargetResolution,
    candidates: Vec<String>,
    reason: Option<String>,
}

impl TerminalTarget {
    fn empty_read_result(
        &self,
        status: TerminalReadStatus,
        cursor: u64,
        available_start: u64,
        available_end: u64,
        truncated: bool,
        match_found: Option<bool>,
        exit_code: Option<i32>,
    ) -> TerminalReadResult {
        let mut result = empty_read_result(
            self.terminal_id.clone(),
            status,
            cursor,
            available_start,
            available_end,
            truncated,
            match_found,
            exit_code,
        );
        result.resolution = self.resolution;
        result.candidates = self.candidates.clone();
        result.reason = self.reason.clone();
        result
    }

    fn unavailable_state_response(
        &self,
        request_type: TerminalStateRequestType,
    ) -> TerminalStateResponse {
        let terminal_id = self.terminal_id.as_deref().unwrap_or_default();
        let reason = self.reason.as_deref().unwrap_or("Terminal is unavailable");
        let mut response = unavailable_terminal_state(request_type, terminal_id, reason);
        set_terminal_state_resolution(&mut response, self.resolution, &self.candidates);
        response
    }
}

struct PendingTerminalStateRequest {
    terminal_id: String,
    request_type: TerminalStateRequestType,
    resolution: TerminalTargetResolution,
    candidates: Vec<String>,
    max_chars: usize,
    writeback_mode: Option<TerminalDraftWritebackMode>,
    sender: oneshot::Sender<TerminalStateResponse>,
}

#[derive(Debug, Clone)]
struct TerminalDraftWritebackPayload {
    selected_text: String,
    replacement_text: String,
    mode: TerminalDraftWritebackMode,
}

const MAX_OUTPUT_HISTORY_BYTES: usize = 250_000;
const MAX_CLOSED_TERMINAL_IDS: usize = 512;
const MAX_TERMINAL_INPUT_BYTES: usize = 16_000;
const MAX_PENDING_TERMINAL_ECHOES: usize = 8;
const MAX_SCREEN_CHANGE_CHANNEL_CAPACITY: usize = 64;
const MAX_SHELL_EVENT_CHANNEL_CAPACITY: usize = 64;
const HUMAN_PREEMPT_COOLDOWN_MS: u64 = 1_500;

fn decode_terminal_escapes(data: &str) -> std::result::Result<String, String> {
    let mut chars = data.chars().peekable();
    let mut decoded = String::with_capacity(data.len());

    while let Some(character) = chars.next() {
        if character != '\\' {
            decoded.push(character);
        } else {
            match chars.next() {
                Some('u') => {
                    let mut codepoint = 0_u32;
                    for _ in 0..4 {
                        let Some(hex) = chars.next() else {
                            return Err(
                                "Incomplete Unicode escape; expected four hex digits".to_string()
                            );
                        };
                        let Some(digit) = hex.to_digit(16) else {
                            return Err(
                                "Invalid Unicode escape; expected four hex digits".to_string()
                            );
                        };
                        codepoint = (codepoint << 4) | digit;
                    }
                    let Some(decoded_character) = char::from_u32(codepoint) else {
                        return Err(format!("Invalid Unicode scalar value U+{codepoint:04X}"));
                    };
                    decoded.push(decoded_character);
                }
                Some('e') => decoded.push('\u{1b}'),
                Some('n') => decoded.push('\n'),
                Some('r') => decoded.push('\r'),
                Some('t') => decoded.push('\t'),
                Some('\\') => decoded.push('\\'),
                Some('x') => {
                    // ASCII only: \x80-\xFF would become 2-byte UTF-8, not the raw byte the caller meant
                    let hex: String = chars.clone().take(2).collect();
                    match u8::from_str_radix(&hex, 16) {
                        Ok(byte) if hex.len() == 2 && hex.chars().all(|c| c.is_ascii_hexdigit()) && byte < 0x80 => {
                            chars.next();
                            chars.next();
                            decoded.push(byte as char);
                        }
                        _ => {
                            decoded.push('\\');
                            decoded.push('x');
                        }
                    }
                }
                Some(other) => {
                    decoded.push('\\');
                    decoded.push(other);
                }
                None => decoded.push('\\'),
            }
        }

        if decoded.len() > MAX_TERMINAL_INPUT_BYTES {
            return Err(format!(
                "Decoded terminal input exceeds the {MAX_TERMINAL_INPUT_BYTES}-byte limit"
            ));
        }
    }

    Ok(decoded)
}

fn expected_terminal_echo(data: &str) -> Option<String> {
    if !data.chars().any(|character| matches!(character, '\n' | '\r'))
        || data
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\n' | '\r'))
    {
        return None;
    }

    let mut expected = String::with_capacity(data.len());
    for character in data.chars() {
        match character {
            '\n' | '\r' => expected.push_str("\r\n"),
            _ => expected.push(character),
        }
    }
    Some(expected)
}

fn empty_read_result(
    terminal_id: Option<String>,
    status: TerminalReadStatus,
    cursor: u64,
    available_start: u64,
    available_end: u64,
    truncated: bool,
    match_found: Option<bool>,
    exit_code: Option<i32>,
) -> TerminalReadResult {
    TerminalReadResult {
        terminal_id,
        status,
        resolution: TerminalTargetResolution::Missing,
        candidates: Vec::new(),
        reason: None,
        new_output: String::new(),
        truncated,
        cursor,
        available_start,
        available_end,
        match_found,
        exit_code,
    }
}

fn matches_wait_until_pattern(
    viewport_text: &str,
    pattern: &str,
    compiled_re: Option<&regex::Regex>,
) -> bool {
    match compiled_re {
        Some(re) => re.is_match(viewport_text),
        None => viewport_text.contains(pattern),
    }
}

fn screen_probe_options(region: TerminalRegionBounds) -> TerminalScreenOptions<'static> {
    TerminalScreenOptions {
        max_chars: 16_000,
        since_fingerprint: None,
        include_row_numbers: false,
        trim_trailing_spaces: true,
        region,
        skip_cache: true,
        find_pattern: None,
    }
}

fn screen_guard_mismatch(
    viewport_text: &str,
    guard: &TerminalScreenGuard,
    must_match: bool,
) -> Option<String> {
    let re = regex::RegexBuilder::new(&guard.pattern)
        .size_limit(256 * 1024)
        .build()
        .ok();
    match (must_match, matches_wait_until_pattern(viewport_text, &guard.pattern, re.as_ref())) {
        (true, false) => Some(format!("RequireScreen pattern {:?} is not on screen", guard.pattern)),
        (false, true) => Some(format!("ForbidScreen pattern {:?} is on screen", guard.pattern)),
        _ => None,
    }
}

fn unavailable_screen(terminal_id: &str, reason: &str) -> TerminalScreenSnapshot {
    TerminalScreenSnapshot {
        status: TerminalScreenStatus::Unavailable,
        bridge_reached: false,
        terminal_id: terminal_id.to_string(),
        resolution: TerminalTargetResolution::Missing,
        candidates: Vec::new(),
        captured_at: chrono::Utc::now().to_rfc3339(),
        rows: 0,
        cols: 0,
        viewport_text: String::new(),
        viewport_colors: Vec::new(),
        cursor_x: None,
        cursor_y: None,
        cursor_line: None,
        selection: None,
        active_buffer: None,
        modes: TerminalModes::default(),
        fingerprint: String::new(),
        diff_applied: false,
        changed_rows: Vec::new(),
        changed_cells: Vec::new(),
        found_cells: Vec::new(),
        highlighted_rows: Vec::new(),
        elapsed_ms: None,
        estimated_tick_ms: None,
        changes_since_last_read: None,
        region: None,
        human_idle_ms: None,
        shell_state: TerminalShellState::default(),
        truncated: false,
        reason: Some(reason.to_string()),
    }
}

fn unavailable_image(terminal_id: &str, reason: &str) -> TerminalImageSnapshot {
    TerminalImageSnapshot {
        status: TerminalScreenStatus::Unavailable,
        bridge_reached: false,
        terminal_id: terminal_id.to_string(),
        resolution: TerminalTargetResolution::Missing,
        candidates: Vec::new(),
        captured_at: chrono::Utc::now().to_rfc3339(),
        width: 0,
        height: 0,
        rows: 0,
        cols: 0,
        active_buffer: None,
        mime_type: "image/png".to_string(),
        data_base64: None,
        reason: Some(reason.to_string()),
    }
}

fn unavailable_selection(terminal_id: &str, reason: &str) -> TerminalSelectionSnapshot {
    TerminalSelectionSnapshot {
        status: TerminalScreenStatus::Unavailable,
        bridge_reached: false,
        terminal_id: terminal_id.to_string(),
        resolution: TerminalTargetResolution::Missing,
        candidates: Vec::new(),
        captured_at: chrono::Utc::now().to_rfc3339(),
        terminal_shell: None,
        selection: None,
        has_selection: None,
        truncated: false,
        reason: Some(reason.to_string()),
    }
}

fn unavailable_terminal_state(
    request_type: TerminalStateRequestType,
    terminal_id: &str,
    reason: &str,
) -> TerminalStateResponse {
    match request_type {
        TerminalStateRequestType::Screen => TerminalStateResponse::Screen {
            snapshot: unavailable_screen(terminal_id, reason),
        },
        TerminalStateRequestType::Selection => TerminalStateResponse::Selection {
            selection: unavailable_selection(terminal_id, reason),
        },
        TerminalStateRequestType::DraftWriteback => {
            TerminalStateResponse::DraftWriteback {
                result: TerminalDraftWritebackResult {
                    terminal_id: terminal_id.to_string(),
                    bridge_reached: false,
                    status: TerminalDraftWritebackStatus::Unavailable,
                    resolution: TerminalTargetResolution::Missing,
                    candidates: Vec::new(),
                    mode: None,
                    reason: Some(reason.to_string()),
                },
            }
        }
        TerminalStateRequestType::Image => TerminalStateResponse::Image {
            image: unavailable_image(terminal_id, reason),
        },
    }
}

fn set_terminal_state_resolution(
    response: &mut TerminalStateResponse,
    resolution: TerminalTargetResolution,
    candidates: &[String],
) {
    match response {
        TerminalStateResponse::Screen { snapshot } => {
            snapshot.resolution = resolution;
            snapshot.candidates = candidates.to_vec();
        }
        TerminalStateResponse::Selection { selection } => {
            selection.resolution = resolution;
            selection.candidates = candidates.to_vec();
        }
        TerminalStateResponse::DraftWriteback { result } => {
            result.resolution = resolution;
            result.candidates = candidates.to_vec();
        }
        TerminalStateResponse::Image { image } => {
            image.resolution = resolution;
            image.candidates = candidates.to_vec();
        }
    }
}

fn set_terminal_state_bridge_reached(response: &mut TerminalStateResponse, reached: bool) {
    match response {
        TerminalStateResponse::Screen { snapshot } => {
            snapshot.bridge_reached = reached;
        }
        TerminalStateResponse::Selection { selection } => {
            selection.bridge_reached = reached;
        }
        TerminalStateResponse::DraftWriteback { result } => {
            result.bridge_reached = reached;
        }
        TerminalStateResponse::Image { image } => {
            image.bridge_reached = reached;
        }
    }
}

fn unavailable_terminal_state_with_resolution(
    request_type: TerminalStateRequestType,
    terminal_id: &str,
    reason: &str,
    resolution: TerminalTargetResolution,
    candidates: &[String],
) -> TerminalStateResponse {
    let mut response = unavailable_terminal_state(request_type, terminal_id, reason);
    set_terminal_state_resolution(&mut response, resolution, candidates);
    response
}

fn truncate_chars(text: &str, max_chars: usize, truncated: &mut bool) -> String {
    let Some((end, _)) = text.char_indices().nth(max_chars) else {
        return text.to_string();
    };
    *truncated = true;
    text[..end].to_string()
}

#[cfg(unix)]
async fn terminate_terminal_process_session(pid: u32) -> Result<()> {
    // The shell is setsid'd at spawn, so its pid is the process group id of
    // the whole terminal tree; signalling the group needs no process-table scan.
    fn signal_group(pid: u32, sig: i32) -> std::io::Result<()> {
        let rc = unsafe { libc::killpg(pid as i32, sig) };
        if rc == 0 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        }
    }

    // macOS reports EPERM (not ESRCH) when the group contains only a zombie
    // leader, so both mean "nothing left to signal".
    fn group_gone(e: &std::io::Error) -> bool {
        matches!(e.raw_os_error(), Some(libc::ESRCH) | Some(libc::EPERM))
    }

    match signal_group(pid, libc::SIGTERM) {
        Ok(()) => {}
        Err(e) if group_gone(&e) => return Ok(()),
        Err(e) => {
            return Err(anyhow::anyhow!(
                "Could not signal terminal process group {pid}: {e}"
            ))
        }
    }

    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        if signal_group(pid, 0).is_err() {
            return Ok(());
        }
        if tokio::time::Instant::now() >= deadline {
            break;
        }
    }

    match signal_group(pid, libc::SIGKILL) {
        Ok(()) => {}
        Err(e) if group_gone(&e) => return Ok(()),
        Err(e) => {
            return Err(anyhow::anyhow!(
                "Could not force-kill terminal process group {pid}: {e}"
            ))
        }
    }
    Ok(())
}

fn find_executable_in_path(exe_name: &str, path_var: Option<&std::ffi::OsStr>) -> bool {
    let Some(path_var) = path_var else {
        return false;
    };
    std::env::split_paths(path_var)
        .filter(|dir| !dir.as_os_str().is_empty())
        .any(|dir| dir.join(exe_name).is_file())
}

fn resolve_windows_default_shell(
    terminal_config: &crate::config::TerminalConfig,
    path_var: Option<&std::ffi::OsStr>,
) -> String {
    // Only auto-prefer pwsh when no custom args are configured, since
    // terminal_config.args may contain Windows PowerShell 5.1-only flags.
    if terminal_config.args.is_empty() && find_executable_in_path("pwsh.exe", path_var) {
        "pwsh.exe".to_string()
    } else {
        "powershell.exe".to_string()
    }
}

pub(crate) fn resolve_terminal_shell_with_env(
    request_shell: Option<&str>,
    terminal_config: &crate::config::TerminalConfig,
    is_windows: bool,
    path_var: Option<&std::ffi::OsStr>,
    unix_shell_var: Option<&str>,
) -> String {
    request_shell
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .or_else(|| {
            terminal_config
                .shell
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(str::to_string)
        })
        .unwrap_or_else(|| {
            if is_windows {
                resolve_windows_default_shell(terminal_config, path_var)
            } else {
                unix_shell_var
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| "/bin/sh".to_string())
            }
        })
}

pub(crate) const WINDOWS_CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub(crate) fn configure_piped_command_for_os(
    command: &mut tokio::process::Command,
    is_windows: bool,
) -> Option<u32> {
    if is_windows {
        #[cfg(windows)]
        {
            command.creation_flags(WINDOWS_CREATE_NO_WINDOW);
        }
        #[cfg(not(windows))]
        let _ = command;
        Some(WINDOWS_CREATE_NO_WINDOW)
    } else {
        let _ = command;
        None
    }
}

pub struct TerminalManager {
    terminals: Arc<RwLock<HashMap<String, Terminal>>>,
    config: Arc<ConfigManager>,
    sessions: Arc<RwLock<HashMap<String, TerminalSessionControl>>>,
    output_history: Arc<RwLock<HashMap<String, OutputHistory>>>,
    output_updates: Arc<RwLock<HashMap<String, watch::Sender<u64>>>>,
    screen_changes: Arc<RwLock<HashMap<String, broadcast::Sender<TerminalScreenChangeEvent>>>>,
    latest_screen_changes: Arc<RwLock<HashMap<String, TerminalScreenChangeEvent>>>,
    terminal_modes: Arc<RwLock<HashMap<String, TerminalModeTracker>>>,
    shell_events: Arc<RwLock<HashMap<String, broadcast::Sender<TerminalShellEvent>>>>,
    last_human_input: Arc<RwLock<HashMap<String, std::time::Instant>>>,
    ui_ready_updates: Arc<RwLock<HashMap<String, watch::Sender<bool>>>>,
    terminal_owners: Arc<RwLock<HashMap<String, String>>>,
    ui_focused_terminal: Arc<RwLock<Option<(String, String)>>>,
    read_cursors: Arc<Mutex<HashMap<(String, String), u64>>>,
    pending_terminal_echoes: Arc<Mutex<HashMap<(String, String), VecDeque<PendingTerminalEcho>>>>,
    closed_terminal_ids: Arc<RwLock<HashSet<String>>>,
    closed_terminal_order: Arc<Mutex<VecDeque<String>>>,
    pending_terminal_state_requests: Arc<Mutex<HashMap<String, PendingTerminalStateRequest>>>,
    fast_sync_waiters: Arc<std::sync::Mutex<HashMap<String, usize>>>,
    app_handle: Arc<RwLock<Option<tauri::AppHandle>>>,
}

pub(super) struct FastSyncGuard {
    terminal_id: String,
    waiters: Arc<std::sync::Mutex<HashMap<String, usize>>>,
    app_handle: Arc<RwLock<Option<tauri::AppHandle>>>,
}

impl Drop for FastSyncGuard {
    fn drop(&mut self) {
        let became_idle = {
            if let Ok(mut map) = self.waiters.lock() {
                if let Some(count) = map.get_mut(&self.terminal_id) {
                    *count = count.saturating_sub(1);
                    if *count == 0 {
                        map.remove(&self.terminal_id);
                        true
                    } else {
                        false
                    }
                } else {
                    false
                }
            } else {
                false
            }
        };
        if became_idle {
            if let Ok(guard) = self.app_handle.try_read() {
                if let Some(handle) = guard.as_ref() {
                    let _ = handle.emit(
                        "terminal-fast-sync",
                        serde_json::json!({
                            "terminal_id": self.terminal_id,
                            "fast": false,
                        }),
                    );
                }
            }
        }
    }
}

impl TerminalManager {
    pub async fn new(config: Arc<ConfigManager>) -> Result<Arc<Self>> {
        Ok(Arc::new(Self {
            terminals: Arc::new(RwLock::new(HashMap::new())),
            config,
            sessions: Arc::new(RwLock::new(HashMap::new())),
            output_history: Arc::new(RwLock::new(HashMap::new())),
            output_updates: Arc::new(RwLock::new(HashMap::new())),
            screen_changes: Arc::new(RwLock::new(HashMap::new())),
            latest_screen_changes: Arc::new(RwLock::new(HashMap::new())),
            terminal_modes: Arc::new(RwLock::new(HashMap::new())),
            shell_events: Arc::new(RwLock::new(HashMap::new())),
            last_human_input: Arc::new(RwLock::new(HashMap::new())),
            ui_ready_updates: Arc::new(RwLock::new(HashMap::new())),
            terminal_owners: Arc::new(RwLock::new(HashMap::new())),
            ui_focused_terminal: Arc::new(RwLock::new(None)),
            read_cursors: Arc::new(Mutex::new(HashMap::new())),
            pending_terminal_echoes: Arc::new(Mutex::new(HashMap::new())),
            closed_terminal_ids: Arc::new(RwLock::new(HashSet::new())),
            closed_terminal_order: Arc::new(Mutex::new(VecDeque::new())),
            pending_terminal_state_requests: Arc::new(Mutex::new(HashMap::new())),
            fast_sync_waiters: Arc::new(std::sync::Mutex::new(HashMap::new())),
            app_handle: Arc::new(RwLock::new(None)),
        }))
    }

    pub(super) fn enter_fast_sync(&self, terminal_id: &str) -> FastSyncGuard {
        let became_fast = {
            if let Ok(mut map) = self.fast_sync_waiters.lock() {
                let entry = map.entry(terminal_id.to_string()).or_insert(0);
                *entry = entry.saturating_add(1);
                *entry == 1
            } else {
                false
            }
        };
        if became_fast {
            if let Ok(guard) = self.app_handle.try_read() {
                if let Some(handle) = guard.as_ref() {
                    let _ = handle.emit(
                        "terminal-fast-sync",
                        serde_json::json!({
                            "terminal_id": terminal_id,
                            "fast": true,
                        }),
                    );
                }
            }
        }
        FastSyncGuard {
            terminal_id: terminal_id.to_string(),
            waiters: self.fast_sync_waiters.clone(),
            app_handle: self.app_handle.clone(),
        }
    }

    #[cfg(test)]
    pub(crate) fn active_fast_sync_waiters(&self, terminal_id: &str) -> usize {
        self.fast_sync_waiters
            .lock()
            .ok()
            .and_then(|map| map.get(terminal_id).copied())
            .unwrap_or(0)
    }

    pub fn set_app_handle(&self, handle: tauri::AppHandle) {
        if let Ok(mut guard) = self.app_handle.try_write() {
            *guard = Some(handle);
        }
    }

    pub async fn resolve_default_shell(&self) -> String {
        let terminal_config = self.config.get_terminal_config().await;
        Self::resolve_shell_from_config(None, &terminal_config)
    }

    fn resolve_shell_from_config(
        request_shell: Option<&str>,
        terminal_config: &crate::config::TerminalConfig,
    ) -> String {
        let path_var = std::env::var_os("PATH");
        let unix_shell = std::env::var("SHELL").ok();
        resolve_terminal_shell_with_env(
            request_shell,
            terminal_config,
            cfg!(windows),
            path_var.as_deref(),
            unix_shell.as_deref(),
        )
    }

    pub async fn spawn_terminal(&self, request: SpawnTerminalRequest) -> Result<Terminal> {
        self.spawn_terminal_with_env(request, HashMap::new()).await
    }

    /// Like `spawn_terminal`, plus extra environment variables that override the configured ones.
    pub async fn spawn_terminal_with_env(
        &self,
        request: SpawnTerminalRequest,
        extra_env: HashMap<String, String>,
    ) -> Result<Terminal> {
        let terminal_config = self.config.get_terminal_config().await;

        let shell = Self::resolve_shell_from_config(request.shell.as_deref(), &terminal_config);

        let args = request.args.unwrap_or_else(|| terminal_config.args.clone());
        let cwd = request
            .cwd
            .filter(|s| !s.trim().is_empty())
            .or_else(|| terminal_config.cwd.clone().filter(|s| !s.trim().is_empty()));
        let cols = request.cols.unwrap_or(terminal_config.cols).max(1);
        let rows = request.rows.unwrap_or(terminal_config.rows).max(1);
        let mut env_vars = terminal_config.env.clone();
        env_vars.extend(extra_env);

        let id = Uuid::new_v4().to_string();
        let now = chrono::Utc::now();

        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<TerminalInputWrite>();

        let (child, master_fd, slave_fd) = Self::spawn_process(&shell, &args, cwd.as_deref(), cols, rows, &env_vars)?;
        let pid = child.id();

        let terminal = Terminal {
            id: id.clone(),
            conversation_id: None,
            pid,
            shell: shell.clone(),
            args: args.clone(),
            cwd: cwd.clone(),
            cols,
            rows,
            status: TerminalStatus::Running,
            coop_mode: TerminalCoopMode::Drive,
            mcp_shared: false,
            created_at: now,
            last_activity: now,
        };

        self.terminals.write().await.insert(id.clone(), terminal.clone());
        self.sessions.write().await.insert(
            id.clone(),
            TerminalSessionControl {
                tx,
                master_fd,
                pid,
            },
        );
        self.output_history
            .write()
            .await
            .insert(id.clone(), OutputHistory::default());
        let (output_tx, _) = watch::channel(0_u64);
        self.output_updates
            .write()
            .await
            .insert(id.clone(), output_tx);
        let (screen_change_tx, _) = broadcast::channel(MAX_SCREEN_CHANGE_CHANNEL_CAPACITY);
        self.screen_changes
            .write()
            .await
            .insert(id.clone(), screen_change_tx);
        self.terminal_modes
            .write()
            .await
            .insert(id.clone(), TerminalModeTracker::default());
        let (shell_event_tx, _) = broadcast::channel(MAX_SHELL_EVENT_CHANNEL_CAPACITY);
        self.shell_events
            .write()
            .await
            .insert(id.clone(), shell_event_tx);
        let (ui_ready_tx, _) = watch::channel(false);
        self.ui_ready_updates
            .write()
            .await
            .insert(id.clone(), ui_ready_tx);

        let inner = self.clone_inner();
        inner.emit_terminal_status(&id, TerminalStatus::Running).await;

        let terminal_id = id.clone();
        tokio::spawn(async move {
            inner
                .run_terminal_io(terminal_id, child, master_fd, slave_fd, rx)
                .await;
        });

        Ok(terminal)
    }

    fn spawn_process(
        shell: &str,
        args: &[String],
        cwd: Option<&str>,
        cols: u16,
        rows: u16,
        env_vars: &HashMap<String, String>,
    ) -> Result<(tokio::process::Child, Option<RawFd>, Option<RawFd>)> {
        let mut command = tokio::process::Command::new(shell);
        command.args(args);

        if let Some(dir) = cwd {
            let p = std::path::Path::new(dir);
            if p.is_dir() {
                command.current_dir(p);
            }
        }

        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        // GUI launches (Finder/Dock) inherit no locale; without UTF-8 the shell mangles block glyphs.
        if ["LANG", "LC_ALL", "LC_CTYPE"].iter().all(|k| std::env::var_os(k).is_none()) {
            command.env("LANG", "en_US.UTF-8");
        }
        for (k, v) in env_vars {
            command.env(k, v);
        }

        // Attempt real Unix PTY creation first
        #[cfg(unix)]
        if let Some((master, slave)) = Self::open_unix_pty(cols, rows) {
            unsafe {
                let slave_in = libc::dup(slave);
                let slave_out = libc::dup(slave);
                let slave_err = libc::dup(slave);
                if slave_in >= 0 && slave_out >= 0 && slave_err >= 0 {
                    command.stdin(std::process::Stdio::from_raw_fd(slave_in));
                    command.stdout(std::process::Stdio::from_raw_fd(slave_out));
                    command.stderr(std::process::Stdio::from_raw_fd(slave_err));
                    command.pre_exec(move || {
                        if libc::setsid() == -1 {
                            return Err(std::io::Error::last_os_error());
                        }
                        libc::ioctl(0, libc::TIOCSCTTY as _, 0);
                        Ok(())
                    });

                    match command.spawn() {
                        Ok(child) => {
                            libc::close(slave);
                            return Ok((child, Some(master), None));
                        }
                        Err(e) => {
                            libc::close(master);
                            libc::close(slave);
                            return Err(e.into());
                        }
                    }
                } else {
                    if slave_in >= 0 {
                        libc::close(slave_in);
                    }
                    if slave_out >= 0 {
                        libc::close(slave_out);
                    }
                    if slave_err >= 0 {
                        libc::close(slave_err);
                    }
                    libc::close(master);
                    libc::close(slave);
                }
            }
        }

        // Fallback to standard pipes if PTY allocation is unavailable
        let _ = (cols, rows);
        command.stdin(std::process::Stdio::piped());
        command.stdout(std::process::Stdio::piped());
        command.stderr(std::process::Stdio::piped());
        configure_piped_command_for_os(&mut command, cfg!(windows));
        let child = command.spawn()?;
        Ok((child, None, None))
    }

    #[cfg(unix)]
    fn write_all_to_pty(fd: RawFd, bytes: &[u8]) -> std::io::Result<()> {
        let mut offset = 0;
        while offset < bytes.len() {
            let written = unsafe {
                libc::write(
                    fd,
                    bytes[offset..].as_ptr() as *const libc::c_void,
                    bytes.len() - offset,
                )
            };
            if written > 0 {
                offset += written as usize;
                continue;
            }
            if written == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::WriteZero,
                    "PTY accepted zero bytes",
                ));
            }
            let error = std::io::Error::last_os_error();
            if error.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(error);
        }
        Ok(())
    }

    #[cfg(unix)]
    fn open_unix_pty(cols: u16, rows: u16) -> Option<(RawFd, RawFd)> {
        unsafe {
            let mut master: libc::c_int = -1;
            let mut slave: libc::c_int = -1;
            let mut ws = libc::winsize {
                ws_row: rows.max(1),
                ws_col: cols.max(1),
                ws_xpixel: 0,
                ws_ypixel: 0,
            };
            let rc = libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut ws,
            );
            if rc == 0 && master >= 0 && slave >= 0 {
                // Keep both PTY descriptors out of child processes.
                let flags = libc::fcntl(master, libc::F_GETFD);
                if flags >= 0 {
                    libc::fcntl(master, libc::F_SETFD, flags | libc::FD_CLOEXEC);
                }
                let sflags = libc::fcntl(slave, libc::F_GETFD);
                if sflags >= 0 {
                    libc::fcntl(slave, libc::F_SETFD, sflags | libc::FD_CLOEXEC);
                }
                Some((master, slave))
            } else {
                None
            }
        }
    }

    pub async fn write_terminal(&self, request: WriteTerminalRequest) -> Result<()> {
        let tx = self
            .sessions
            .read()
            .await
            .get(&request.terminal_id)
            .map(|session| session.tx.clone())
            .ok_or_else(|| anyhow::anyhow!("Terminal not found: {}", request.terminal_id))?;
        let (acknowledgement, delivered) = oneshot::channel();
        tx.send(TerminalInputWrite {
            data: request.data,
            acknowledgement,
        })
        .map_err(|_| anyhow::anyhow!("Terminal input writer is unavailable"))?;
        delivered
            .await
            .map_err(|_| anyhow::anyhow!("Terminal input writer stopped before acknowledging input"))?
            .map_err(|error| anyhow::anyhow!("Failed to write to terminal: {error}"))?;

        let mut terminals = self.terminals.write().await;
        if let Some(t) = terminals.get_mut(&request.terminal_id) {
            t.last_activity = chrono::Utc::now();
        }

        Ok(())
    }

    pub async fn get_terminal_modes(&self, terminal_id: &str) -> TerminalModes {
        self.terminal_modes
            .read()
            .await
            .get(terminal_id)
            .map(TerminalModeTracker::modes)
            .unwrap_or_default()
    }

    pub async fn get_terminal_shell_state(&self, terminal_id: &str) -> TerminalShellState {
        self.terminal_modes
            .read()
            .await
            .get(terminal_id)
            .map(TerminalModeTracker::shell_state)
            .unwrap_or_default()
    }

    pub async fn record_human_input(&self, terminal_id: &str) {
        self.last_human_input
            .write()
            .await
            .insert(terminal_id.to_string(), std::time::Instant::now());
    }

    pub async fn human_idle_ms(&self, terminal_id: &str) -> Option<u64> {
        self.last_human_input
            .read()
            .await
            .get(terminal_id)
            .map(|instant| instant.elapsed().as_millis().min(u64::MAX as u128) as u64)
    }

    pub async fn set_terminal_coop_mode(
        &self,
        terminal_id: &str,
        mode: TerminalCoopMode,
    ) -> Result<Terminal> {
        let updated = {
            let mut terminals = self.terminals.write().await;
            let Some(terminal) = terminals.get_mut(terminal_id) else {
                return Err(anyhow::anyhow!("Terminal not found: {terminal_id}"));
            };
            terminal.coop_mode = mode;
            terminal.clone()
        };
        if let Some(handle) = self.app_handle.read().await.as_ref() {
            let _ = handle.emit(
                "terminal-coop-mode",
                serde_json::json!({
                    "terminal_id": terminal_id,
                    "coop_mode": mode,
                }),
            );
        }
        Ok(updated)
    }

    /// Explicitly share or unshare a live terminal tab with external MCP clients.
    pub async fn set_terminal_mcp_shared(
        &self,
        terminal_id: &str,
        shared: bool,
    ) -> Result<Terminal> {
        let updated = {
            let mut terminals = self.terminals.write().await;
            let Some(terminal) = terminals.get_mut(terminal_id) else {
                return Err(anyhow::anyhow!("Terminal not found: {terminal_id}"));
            };
            terminal.mcp_shared = shared;
            terminal.clone()
        };
        if let Some(handle) = self.app_handle.read().await.as_ref() {
            let _ = handle.emit(
                "terminal-mcp-shared",
                serde_json::json!({
                    "terminal_id": terminal_id,
                    "mcp_shared": shared,
                }),
            );
        }
        Ok(updated)
    }

    pub async fn shared_mcp_terminal_count(&self) -> usize {
        self.terminals
            .read()
            .await
            .values()
            .filter(|t| t.mcp_shared && !matches!(t.status, TerminalStatus::Closed))
            .count()
    }

    pub async fn focused_conversation_id(&self) -> Option<String> {
        self.ui_focused_terminal
            .read()
            .await
            .as_ref()
            .map(|(conv_id, _)| conv_id.clone())
    }

    /// Resolve a target terminal for an external MCP client, enforcing explicit
    /// per-tab sharing (`mcp_shared == true`). Returns `(owner_conversation_id, terminal_id)`.
    pub async fn resolve_mcp_terminal_target(
        &self,
        requested_terminal_id: Option<&str>,
    ) -> Result<(String, String), String> {
        if let Some(tid) = requested_terminal_id
            .map(str::trim)
            .filter(|id| !id.is_empty())
        {
            if self.closed_terminal_ids.read().await.contains(tid) {
                return Err(format!("Error: Terminal {tid} has been closed."));
            }
            let term = self
                .get_terminal(tid)
                .await
                .ok_or_else(|| format!("Error: No terminal exists with ID {tid}."))?;
            if !term.mcp_shared {
                return Err(format!(
                    "Error: Terminal {tid} is not shared with external MCP clients. Click 'MCP' on the terminal tab in Supergravity or spawn one with open_terminal."
                ));
            }
            let owner = self
                .terminal_owner(tid)
                .await
                .or(term.conversation_id)
                .ok_or_else(|| {
                    format!(
                        "Error: Terminal {tid} is not linked to a conversation; focus its tab first."
                    )
                })?;
            return Ok((owner, tid.to_string()));
        }

        // No explicit TerminalId: prefer UI-focused terminal if it is shared with MCP.
        if let Some((focused_conv, focused_tid)) = self.ui_focused_terminal.read().await.clone() {
            if let Some(term) = self.get_terminal(&focused_tid).await {
                if term.mcp_shared && !matches!(term.status, TerminalStatus::Closed) {
                    return Ok((focused_conv, focused_tid));
                }
            }
        }

        // Otherwise, collect all live MCP-shared terminals that have an owning conversation.
        let shared_list: Vec<(String, String)> = {
            let terminals = self.terminals.read().await;
            let owners = self.terminal_owners.read().await;
            let mut list = Vec::new();
            for term in terminals.values() {
                if term.mcp_shared && !matches!(term.status, TerminalStatus::Closed) {
                    if let Some(owner) = owners
                        .get(&term.id)
                        .cloned()
                        .or_else(|| term.conversation_id.clone())
                    {
                        list.push((owner, term.id.clone()));
                    }
                }
            }
            list.sort_by(|a, b| a.1.cmp(&b.1));
            list
        };

        match shared_list.len() {
            0 => Err(
                "Error: No terminal is shared with external MCP clients. Call open_terminal to spawn one, or click the 'MCP' share button on an existing terminal tab in Supergravity."
                    .to_string(),
            ),
            1 => Ok(shared_list.into_iter().next().unwrap()),
            _ => {
                let ids: Vec<String> = shared_list.into_iter().map(|(_, id)| id).collect();
                Err(format!(
                    "Error: Multiple MCP-shared terminals are open ({}). Specify TerminalId or focus the desired tab in Supergravity.",
                    ids.join(", ")
                ))
            }
        }
    }

    pub async fn get_terminal_coop_mode(
        &self,
        conversation_id: &str,
        terminal_id: Option<&str>,
    ) -> Option<(String, TerminalCoopMode)> {
        let target = self
            .resolve_terminal_target(conversation_id, terminal_id)
            .await;
        let tid = target.terminal_id?;
        if target.resolution == TerminalTargetResolution::Ambiguous || target.reason.is_some() {
            return None;
        }
        let mode = self
            .terminals
            .read()
            .await
            .get(&tid)
            .map(|t| t.coop_mode)?;
        Some((tid, mode))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn highlight_terminal_region(
        &self,
        conversation_id: &str,
        terminal_id: Option<&str>,
        row_start: u16,
        row_end: u16,
        col_start: Option<u16>,
        col_end: Option<u16>,
        path: Vec<TerminalHighlightPoint>,
        color: Option<String>,
        label: Option<String>,
        duration_ms: u64,
    ) -> TerminalHighlightResult {
        let target = self
            .resolve_terminal_target(conversation_id, terminal_id)
            .await;
        if target.resolution == TerminalTargetResolution::Ambiguous {
            return TerminalHighlightResult {
                terminal_id: None,
                status: "ambiguous".to_string(),
                resolution: target.resolution,
                candidates: target.candidates,
                reason: target.reason,
            };
        }
        let Some(tid) = target.terminal_id.clone() else {
            return TerminalHighlightResult {
                terminal_id: None,
                status: "missing".to_string(),
                resolution: target.resolution,
                candidates: target.candidates,
                reason: target.reason,
            };
        };
        if let Some(reason) = target.reason {
            return TerminalHighlightResult {
                terminal_id: Some(tid),
                status: "error".to_string(),
                resolution: target.resolution,
                candidates: target.candidates,
                reason: Some(reason),
            };
        }
        let (norm_row_start, norm_row_end) = if row_start <= row_end {
            (row_start, row_end)
        } else {
            (row_end, row_start)
        };
        let (norm_col_start, norm_col_end) = match (col_start, col_end) {
            (Some(a), Some(b)) if a > b => (Some(b), Some(a)),
            other => other,
        };
        let clamped_duration = duration_ms.clamp(500, 30_000);
        let bounded_label = label.map(|l| {
            let mut t = false;
            truncate_chars(&l, 120, &mut t)
        });
        let event = TerminalHighlightEvent {
            terminal_id: tid.clone(),
            row_start: norm_row_start,
            row_end: norm_row_end,
            col_start: norm_col_start,
            col_end: norm_col_end,
            path,
            color,
            label: bounded_label,
            duration_ms: clamped_duration,
        };
        if let Some(handle) = self.app_handle.read().await.as_ref() {
            let _ = handle.emit("terminal-highlight", &event);
        }
        TerminalHighlightResult {
            terminal_id: Some(tid),
            status: "highlighted".to_string(),
            resolution: target.resolution,
            candidates: target.candidates,
            reason: None,
        }
    }

    pub async fn write_terminal_for_conversation(
        &self,
        conversation_id: &str,
        terminal_id: Option<&str>,
        data: &str,
    ) -> TerminalWriteResult {
        self.write_terminal_with_options(
            conversation_id,
            terminal_id,
            TerminalWriteOptions {
                data: Some(data),
                ..TerminalWriteOptions::default()
            },
        )
        .await
    }

    async fn screen_guard_violation(
        &self,
        conversation_id: &str,
        terminal_id: &str,
        require: Option<&TerminalScreenGuard>,
        forbid: Option<&TerminalScreenGuard>,
    ) -> Option<String> {
        for (guard, must_match) in [(require, true), (forbid, false)] {
            let Some(guard) = guard else { continue };
            let probe = self
                .request_terminal_screen_with_options(
                    conversation_id,
                    Some(terminal_id),
                    screen_probe_options(guard.region),
                )
                .await;
            // Fail closed: an unreadable screen cannot prove the precondition.
            if probe.status != TerminalScreenStatus::Available {
                return Some(format!(
                    "the screen could not be read to verify the precondition ({})",
                    probe.reason.as_deref().unwrap_or("unavailable")
                ));
            }
            // A cut-off read could hide a modal, so it cannot prove the precondition either.
            if probe.truncated {
                return Some("the screen is too large to check in one read; add RowStart/RowEnd to the guard".to_string());
            }
            if let Some(reason) = screen_guard_mismatch(&probe.viewport_text, guard, must_match) {
                return Some(reason);
            }
        }
        None
    }

    pub async fn write_terminal_with_options(
        &self,
        conversation_id: &str,
        terminal_id: Option<&str>,
        options: TerminalWriteOptions<'_>,
    ) -> TerminalWriteResult {
        let make_err = |tid: Option<String>,
                        status: TerminalWriteStatus,
                        resolution: TerminalTargetResolution,
                        candidates: Vec<String>,
                        reason: Option<String>,
                        active_buffer: Option<String>,
                        human_idle_ms: Option<u64>| TerminalWriteResult {
            terminal_id: tid,
            status,
            resolution,
            candidates,
            bytes_written: 0,
            reason,
            active_buffer,
            human_idle_ms,
            trigger_matched: None,
            trigger_waited_ms: None,
            screen_changed: None,
            fingerprint: None,
            screen: None,
        };

        let target = self
            .resolve_terminal_target(conversation_id, terminal_id)
            .await;
        if target.resolution == TerminalTargetResolution::Ambiguous {
            return make_err(
                None,
                TerminalWriteStatus::Ambiguous,
                target.resolution,
                target.candidates,
                target.reason,
                None,
                None,
            );
        }
        let Some(terminal_id) = target.terminal_id.clone() else {
            return make_err(
                None,
                TerminalWriteStatus::Missing,
                target.resolution,
                target.candidates,
                target.reason,
                None,
                None,
            );
        };
        if let Some(reason) = target.reason {
            return make_err(
                Some(terminal_id),
                TerminalWriteStatus::Error,
                target.resolution,
                target.candidates,
                Some(reason),
                None,
                None,
            );
        }

        let modes = self.get_terminal_modes(&terminal_id).await;
        let actual_buffer = modes.active_buffer_name().to_string();
        let idle_ms = self.human_idle_ms(&terminal_id).await;

        // Enforce terminal Co-op Mode (Watch = hard read-only).
        let coop_mode = self
            .terminals
            .read()
            .await
            .get(&terminal_id)
            .map(|t| t.coop_mode)
            .unwrap_or(TerminalCoopMode::Drive);
        if coop_mode == TerminalCoopMode::Watch {
            return make_err(
                Some(terminal_id),
                TerminalWriteStatus::ReadOnly,
                target.resolution,
                target.candidates,
                Some(
                    "Terminal is in Watch (read-only) mode; the user must switch to Co-pilot or Drive before the agent can send input."
                        .to_string(),
                ),
                Some(actual_buffer),
                idle_ms,
            );
        }

        // Human-always-wins preemption: if the user typed recently, yield immediately.
        if let Some(idle) = idle_ms.filter(|ms| *ms < HUMAN_PREEMPT_COOLDOWN_MS) {
            return make_err(
                Some(terminal_id),
                TerminalWriteStatus::HumanTookControl,
                target.resolution,
                target.candidates,
                Some(format!(
                    "Human typed in this terminal {idle} ms ago (preemption window: {HUMAN_PREEMPT_COOLDOWN_MS} ms). Wait and re-inspect the screen before sending input."
                )),
                Some(actual_buffer),
                Some(idle),
            );
        }

        if let Some(expected_buffer) = options.expect_buffer {
            if !matches!(expected_buffer, "alternate" | "normal") {
                return make_err(
                    Some(terminal_id),
                    TerminalWriteStatus::Error,
                    target.resolution,
                    target.candidates,
                    Some(format!(
                        "Invalid ExpectBuffer {expected_buffer:?}; expected \"alternate\" or \"normal\""
                    )),
                    Some(actual_buffer),
                    idle_ms,
                );
            }
            if expected_buffer != actual_buffer {
                return make_err(
                    Some(terminal_id),
                    TerminalWriteStatus::BufferMismatch,
                    target.resolution,
                    target.candidates,
                    Some(format!(
                        "Refused write: expected {expected_buffer} buffer, but terminal is in {actual_buffer} buffer"
                    )),
                    Some(actual_buffer),
                    idle_ms,
                );
            }
        }

        let has_data = options.data.is_some_and(|d| !d.is_empty());
        let has_keys = options.keys.is_some_and(|k| !k.is_empty());
        if !has_data && !has_keys {
            return make_err(
                Some(terminal_id),
                TerminalWriteStatus::Error,
                target.resolution,
                target.candidates,
                Some("No keystrokes were provided".to_string()),
                Some(actual_buffer),
                idle_ms,
            );
        }

        if let Some(reason) = self
            .screen_guard_violation(
                conversation_id,
                &terminal_id,
                options.require_screen.as_ref(),
                options.forbid_screen.as_ref(),
            )
            .await
        {
            let guard_screen = if options.include_screen {
                let max_chars = if options.max_chars == 0 {
                    16_000
                } else {
                    options.max_chars.min(40_000)
                };
                Some(
                    self.request_terminal_screen_with_options(
                        conversation_id,
                        Some(&terminal_id),
                        TerminalScreenOptions {
                            max_chars,
                            since_fingerprint: options.since_fingerprint,
                            include_row_numbers: options.include_row_numbers,
                            trim_trailing_spaces: true,
                            region: options.region,
                            skip_cache: false,
                            find_pattern: options.find_pattern,
                        },
                    )
                    .await,
                )
            } else {
                None
            };
            let guard_fp = guard_screen
                .as_ref()
                .filter(|s| !s.fingerprint.is_empty())
                .map(|s| s.fingerprint.clone());
            let mut err = make_err(
                Some(terminal_id),
                TerminalWriteStatus::PreconditionFailed,
                target.resolution,
                target.candidates,
                Some(format!("Refused write: {reason}. No input was sent; re-read the screen and re-plan.")),
                Some(actual_buffer),
                idle_ms,
            );
            err.fingerprint = guard_fp;
            err.screen = guard_screen;
            return err;
        }

        let mut initial_data = String::new();
        if let Some(data) = options.data.filter(|d| !d.is_empty()) {
            match decode_terminal_escapes(data) {
                Ok(part) => initial_data.push_str(&part),
                Err(reason) => {
                    return make_err(
                        Some(terminal_id),
                        TerminalWriteStatus::Error,
                        target.resolution,
                        target.candidates,
                        Some(reason),
                        Some(actual_buffer),
                        idle_ms,
                    );
                }
            }
        }

        let key_steps = if let Some(keys) = options.keys.filter(|k| !k.is_empty()) {
            let remaining = MAX_TERMINAL_INPUT_BYTES.saturating_sub(initial_data.len());
            match split_semantic_key_steps(keys, &modes, remaining) {
                Ok(steps) => steps,
                Err(reason) => {
                    return make_err(
                        Some(terminal_id),
                        TerminalWriteStatus::Error,
                        target.resolution,
                        target.candidates,
                        Some(reason),
                        Some(actual_buffer),
                        idle_ms,
                    );
                }
            }
        } else {
            Vec::new()
        };

        // Combine leading `Data` with the first `Keys` batch when there is no
        // preceding `Wait:` or `Until:` step so `Data: ":pods", Keys: ["Enter"]`
        // stays one atomic write.
        enum ExecChunk {
            Payload {
                raw_prefix: String,
                keys: Vec<String>,
                hud: String,
            },
            WaitMs(u64),
            WaitUntil(TerminalWaitUntil),
        }

        let mut plan: Vec<ExecChunk> = Vec::new();
        if let Some(trigger) = options.wait_until.clone() {
            plan.push(ExecChunk::WaitUntil(trigger));
        }
        let mut step_iter = key_steps.into_iter().peekable();
        if !initial_data.is_empty() {
            if let Some(TerminalInputStep::Keys(first_keys)) = step_iter.peek().cloned() {
                step_iter.next();
                let hud = format_agent_input_summary(options.data, Some(&first_keys));
                plan.push(ExecChunk::Payload {
                    raw_prefix: initial_data,
                    keys: first_keys,
                    hud,
                });
            } else {
                let hud = format_agent_input_summary(options.data, None);
                plan.push(ExecChunk::Payload {
                    raw_prefix: initial_data,
                    keys: Vec::new(),
                    hud,
                });
            }
        }
        for step in step_iter {
            match step {
                TerminalInputStep::Keys(k) => {
                    let hud = format_agent_input_summary(None, Some(&k));
                    plan.push(ExecChunk::Payload {
                        raw_prefix: String::new(),
                        keys: k,
                        hud,
                    });
                }
                TerminalInputStep::WaitMs(ms) => plan.push(ExecChunk::WaitMs(ms)),
                TerminalInputStep::WaitUntil {
                    pattern,
                    timeout_ms,
                    row_start,
                    row_end,
                    col_start,
                    col_end,
                } => plan.push(ExecChunk::WaitUntil(TerminalWaitUntil {
                    pattern,
                    timeout_ms,
                    region: TerminalRegionBounds {
                        row_start,
                        row_end,
                        col_start,
                        col_end,
                    },
                })),
            }
        }

        if plan.is_empty() {
            return make_err(
                Some(terminal_id),
                TerminalWriteStatus::Error,
                target.resolution,
                target.candidates,
                Some("No keystrokes were provided".to_string()),
                Some(actual_buffer),
                idle_ms,
            );
        }

        let last_payload_idx = plan
            .iter()
            .rposition(|chunk| matches!(chunk, ExecChunk::Payload { .. }));
        let final_payload_is_tail = last_payload_idx.is_some_and(|i| i + 1 == plan.len());
        let wait_ms = options.wait_for_change_ms.map(|ms| ms.min(10_000));
        let mut screen_change_rx = None;
        let mut final_write_started_ms: Option<u64> = None;
        let mut total_bytes_written: usize = 0;
        let mut trigger_matched: Option<bool> = None;
        let mut trigger_waited_ms: Option<u64> = None;

        let _wait_change_fast_guard = wait_ms
            .filter(|ms| *ms > 0)
            .map(|_| self.enter_fast_sync(&terminal_id));

        let mut queue: std::collections::VecDeque<ExecChunk> = plan.into();
        let mut next_idx = 0usize;
        let mut on_timeout_fired = false;
        let mut timeout_reason: Option<String> = None;
        while let Some(chunk) = queue.pop_front() {
            let idx = next_idx;
            next_idx += 1;
            match chunk {
                ExecChunk::WaitUntil(trigger) => {
                    if trigger.pattern.is_empty() {
                        return make_err(
                            Some(terminal_id),
                            TerminalWriteStatus::Error,
                            target.resolution,
                            target.candidates,
                            Some("WaitUntil.Pattern must be non-empty".to_string()),
                            Some(actual_buffer),
                            idle_ms,
                        );
                    }
                    let compiled_re = regex::RegexBuilder::new(&trigger.pattern)
                        .size_limit(256 * 1024)
                        .build()
                        .ok();
                    let _trigger_fast_guard = self.enter_fast_sync(&terminal_id);
                    let mut trigger_rx = self
                        .screen_changes
                        .read()
                        .await
                        .get(&terminal_id)
                        .map(|sender| sender.subscribe());
                    let started = std::time::Instant::now();
                    let timeout =
                        std::time::Duration::from_millis(trigger.timeout_ms.clamp(50, 10_000));
                    let deadline = started + timeout;

                    loop {
                        if options
                            .cancel_token
                            .as_ref()
                            .is_some_and(tokio_util::sync::CancellationToken::is_cancelled)
                        {
                            let buf = self
                                .get_terminal_modes(&terminal_id)
                                .await
                                .active_buffer_name()
                                .to_string();
                            let idle = self.human_idle_ms(&terminal_id).await;
                            return TerminalWriteResult {
                                terminal_id: Some(terminal_id),
                                status: TerminalWriteStatus::Cancelled,
                                resolution: target.resolution,
                                candidates: target.candidates,
                                bytes_written: total_bytes_written,
                                reason: Some("WaitUntil trigger cancelled by user".to_string()),
                                active_buffer: Some(buf),
                                human_idle_ms: idle,
                                trigger_matched: Some(false),
                                trigger_waited_ms: Some(
                                    trigger_waited_ms
                                        .unwrap_or(0)
                                        .saturating_add(started.elapsed().as_millis() as u64),
                                ),
                                screen_changed: None,
                                fingerprint: None,
                                screen: None,
                            };
                        }
                        let cur_mode = self
                            .terminals
                            .read()
                            .await
                            .get(&terminal_id)
                            .map(|t| t.coop_mode)
                            .unwrap_or(TerminalCoopMode::Drive);
                        if cur_mode == TerminalCoopMode::Watch {
                            let buf = self
                                .get_terminal_modes(&terminal_id)
                                .await
                                .active_buffer_name()
                                .to_string();
                            let idle = self.human_idle_ms(&terminal_id).await;
                            return TerminalWriteResult {
                                terminal_id: Some(terminal_id),
                                status: TerminalWriteStatus::ReadOnly,
                                resolution: target.resolution,
                                candidates: target.candidates,
                                bytes_written: total_bytes_written,
                                reason: Some(
                                    "Aborted WaitUntil trigger: terminal switched to Watch (read-only) mode."
                                        .to_string(),
                                ),
                                active_buffer: Some(buf),
                                human_idle_ms: idle,
                                trigger_matched: Some(false),
                                trigger_waited_ms: Some(
                                    trigger_waited_ms
                                        .unwrap_or(0)
                                        .saturating_add(started.elapsed().as_millis() as u64),
                                ),
                                screen_changed: None,
                                fingerprint: None,
                                screen: None,
                            };
                        }
                        if let Some(idle) = self
                            .human_idle_ms(&terminal_id)
                            .await
                            .filter(|ms| *ms < HUMAN_PREEMPT_COOLDOWN_MS)
                        {
                            let buf = self
                                .get_terminal_modes(&terminal_id)
                                .await
                                .active_buffer_name()
                                .to_string();
                            return TerminalWriteResult {
                                terminal_id: Some(terminal_id),
                                status: TerminalWriteStatus::HumanTookControl,
                                resolution: target.resolution,
                                candidates: target.candidates,
                                bytes_written: total_bytes_written,
                                reason: Some(format!(
                                    "Aborted WaitUntil trigger: human typed {idle} ms ago."
                                )),
                                active_buffer: Some(buf),
                                human_idle_ms: Some(idle),
                                trigger_matched: Some(false),
                                trigger_waited_ms: Some(
                                    trigger_waited_ms
                                        .unwrap_or(0)
                                        .saturating_add(started.elapsed().as_millis() as u64),
                                ),
                                screen_changed: None,
                                fingerprint: None,
                                screen: None,
                            };
                        }
                        if let Some(expected_buffer) = options.expect_buffer {
                            let live_buffer = self
                                .get_terminal_modes(&terminal_id)
                                .await
                                .active_buffer_name()
                                .to_string();
                            if expected_buffer != live_buffer {
                                let idle = self.human_idle_ms(&terminal_id).await;
                                return TerminalWriteResult {
                                    terminal_id: Some(terminal_id),
                                    status: TerminalWriteStatus::BufferMismatch,
                                    resolution: target.resolution,
                                    candidates: target.candidates,
                                    bytes_written: total_bytes_written,
                                    reason: Some(format!(
                                        "Aborted WaitUntil trigger: expected {expected_buffer} buffer, but terminal is in {live_buffer} buffer"
                                    )),
                                    active_buffer: Some(live_buffer),
                                    human_idle_ms: idle,
                                    trigger_matched: Some(false),
                                    trigger_waited_ms: Some(
                                        trigger_waited_ms
                                            .unwrap_or(0)
                                            .saturating_add(started.elapsed().as_millis() as u64),
                                    ),
                                    screen_changed: None,
                                    fingerprint: None,
                                    screen: None,
                                };
                            }
                        }

                        let probe = self
                            .request_terminal_screen_with_options(
                                conversation_id,
                                Some(&terminal_id),
                                screen_probe_options(trigger.region),
                            )
                            .await;
                        if probe.status == TerminalScreenStatus::Available
                            && matches_wait_until_pattern(
                                &probe.viewport_text,
                                &trigger.pattern,
                                compiled_re.as_ref(),
                            )
                        {
                            trigger_matched = Some(true);
                            trigger_waited_ms = Some(
                                trigger_waited_ms
                                    .unwrap_or(0)
                                    .saturating_add(started.elapsed().as_millis() as u64),
                            );
                            break;
                        }

                        let now = std::time::Instant::now();
                        if now >= deadline {
                            let withheld = match options.forbid_screen.as_ref() {
                                Some(g) if options.on_timeout.is_some_and(|k| !k.is_empty()) => {
                                    self.screen_guard_violation(conversation_id, &terminal_id, None, Some(g)).await
                                }
                                _ => None,
                            };
                            if let Some(cleanup) = options
                                .on_timeout
                                .filter(|k| !k.is_empty())
                                .filter(|_| withheld.is_none())
                            {
                                on_timeout_fired = true;
                                trigger_matched = Some(false);
                                trigger_waited_ms = Some(
                                    trigger_waited_ms
                                        .unwrap_or(0)
                                        .saturating_add(started.elapsed().as_millis() as u64),
                                );
                                timeout_reason = Some(format!(
                                    "WaitUntil pattern {:?} did not match rendered screen within {} ms (remaining keys skipped; OnTimeout keys sent)",
                                    trigger.pattern,
                                    timeout.as_millis()
                                ));
                                queue.clear();
                                queue.push_back(ExecChunk::Payload {
                                    raw_prefix: String::new(),
                                    keys: cleanup.to_vec(),
                                    hud: format!("OnTimeout {}", format_agent_input_summary(None, Some(cleanup))),
                                });
                                break;
                            }
                            let buf = self
                                .get_terminal_modes(&terminal_id)
                                .await
                                .active_buffer_name()
                                .to_string();
                            let idle = self.human_idle_ms(&terminal_id).await;
                            let timeout_screen = if options.include_screen {
                                let max_chars = if options.max_chars == 0 {
                                    16_000
                                } else {
                                    options.max_chars.min(40_000)
                                };
                                Some(
                                    self.request_terminal_screen_with_options(
                                        conversation_id,
                                        Some(&terminal_id),
                                        TerminalScreenOptions {
                                            max_chars,
                                            since_fingerprint: options.since_fingerprint,
                                            include_row_numbers: options.include_row_numbers,
                                            trim_trailing_spaces: true,
                                            region: options.region,
                                            skip_cache: false,
                                            find_pattern: options.find_pattern,
                                        },
                                    )
                                    .await,
                                )
                            } else {
                                None
                            };
                            let timeout_fp = timeout_screen
                                .as_ref()
                                .filter(|s| !s.fingerprint.is_empty())
                                .map(|s| s.fingerprint.clone())
                                .or_else(|| {
                                    if probe.fingerprint.is_empty() {
                                        None
                                    } else {
                                        Some(probe.fingerprint.clone())
                                    }
                                });
                            return TerminalWriteResult {
                                terminal_id: Some(terminal_id),
                                status: TerminalWriteStatus::TriggerTimeout,
                                resolution: target.resolution,
                                candidates: target.candidates,
                                bytes_written: total_bytes_written,
                                reason: Some(format!(
                                    "WaitUntil pattern {:?} did not match rendered screen within {} ms (remaining keys skipped{})",
                                    trigger.pattern,
                                    timeout.as_millis(),
                                    withheld
                                        .as_deref()
                                        .map(|w| format!("; OnTimeout keys withheld because {w}"))
                                        .unwrap_or_default()
                                )),
                                active_buffer: Some(buf),
                                human_idle_ms: idle,
                                trigger_matched: Some(false),
                                trigger_waited_ms: Some(
                                    trigger_waited_ms
                                        .unwrap_or(0)
                                        .saturating_add(started.elapsed().as_millis() as u64),
                                ),
                                screen_changed: Some(false),
                                fingerprint: timeout_fp,
                                screen: timeout_screen,
                            };
                        }

                        let wait_slice = deadline
                            .saturating_duration_since(now)
                            .min(std::time::Duration::from_millis(250));
                        if let Some(rx) = trigger_rx.as_mut() {
                            let recv_fut = tokio::time::timeout(wait_slice, rx.recv());
                            if let Some(token) = options.cancel_token.as_ref() {
                                tokio::select! {
                                    biased;
                                    _ = token.cancelled() => continue,
                                    _ = recv_fut => {}
                                }
                            } else {
                                let _ = recv_fut.await;
                            }
                        } else if let Some(token) = options.cancel_token.as_ref() {
                            tokio::select! {
                                biased;
                                _ = token.cancelled() => continue,
                                _ = tokio::time::sleep(wait_slice) => {}
                            }
                        } else {
                            tokio::time::sleep(wait_slice).await;
                        }
                    }
                }
                ExecChunk::WaitMs(ms) => {
                    if let Some(token) = options.cancel_token.as_ref() {
                        tokio::select! {
                            biased;
                            _ = token.cancelled() => {
                                let buf = self.get_terminal_modes(&terminal_id).await.active_buffer_name().to_string();
                                let idle = self.human_idle_ms(&terminal_id).await;
                                return TerminalWriteResult {
                                    terminal_id: Some(terminal_id),
                                    status: TerminalWriteStatus::Cancelled,
                                    resolution: target.resolution,
                                    candidates: target.candidates,
                                    bytes_written: total_bytes_written,
                                    reason: Some("Paced terminal key sequence cancelled by user".to_string()),
                                    active_buffer: Some(buf),
                                    human_idle_ms: idle,
                                    trigger_matched,
                                    trigger_waited_ms,
                                    screen_changed: None,
                                    fingerprint: None,
                                    screen: None,
                                };
                            }
                            _ = tokio::time::sleep(std::time::Duration::from_millis(ms)) => {}
                        }
                    } else {
                        tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
                    }
                }
                ExecChunk::Payload {
                    raw_prefix,
                    keys,
                    hud,
                } => {
                    // Re-check co-op guards before every post-wait step so human
                    // preemption, Watch toggle, Stop, or TUI exit aborts cleanly.
                    if idx > 0 {
                        if options
                            .cancel_token
                            .as_ref()
                            .is_some_and(tokio_util::sync::CancellationToken::is_cancelled)
                        {
                            let buf = self.get_terminal_modes(&terminal_id).await.active_buffer_name().to_string();
                            let idle = self.human_idle_ms(&terminal_id).await;
                            return TerminalWriteResult {
                                terminal_id: Some(terminal_id),
                                status: TerminalWriteStatus::Cancelled,
                                resolution: target.resolution,
                                candidates: target.candidates,
                                bytes_written: total_bytes_written,
                                reason: Some("Paced terminal key sequence cancelled by user".to_string()),
                                active_buffer: Some(buf),
                                human_idle_ms: idle,
                                trigger_matched,
                                trigger_waited_ms,
                                screen_changed: None,
                                fingerprint: None,
                                screen: None,
                            };
                        }
                        let cur_mode = self
                            .terminals
                            .read()
                            .await
                            .get(&terminal_id)
                            .map(|t| t.coop_mode)
                            .unwrap_or(TerminalCoopMode::Drive);
                        if cur_mode == TerminalCoopMode::Watch {
                            let buf = self.get_terminal_modes(&terminal_id).await.active_buffer_name().to_string();
                            let idle = self.human_idle_ms(&terminal_id).await;
                            return TerminalWriteResult {
                                terminal_id: Some(terminal_id),
                                status: TerminalWriteStatus::ReadOnly,
                                resolution: target.resolution,
                                candidates: target.candidates,
                                bytes_written: total_bytes_written,
                                reason: Some(
                                    "Aborted remaining paced keys: terminal switched to Watch (read-only) mode."
                                        .to_string(),
                                ),
                                active_buffer: Some(buf),
                                human_idle_ms: idle,
                                trigger_matched,
                                trigger_waited_ms,
                                screen_changed: None,
                                fingerprint: None,
                                screen: None,
                            };
                        }
                        let cur_idle = self.human_idle_ms(&terminal_id).await;
                        if let Some(idle) = cur_idle.filter(|ms| *ms < HUMAN_PREEMPT_COOLDOWN_MS) {
                            let buf = self.get_terminal_modes(&terminal_id).await.active_buffer_name().to_string();
                            return TerminalWriteResult {
                                terminal_id: Some(terminal_id),
                                status: TerminalWriteStatus::HumanTookControl,
                                resolution: target.resolution,
                                candidates: target.candidates,
                                bytes_written: total_bytes_written,
                                reason: Some(format!(
                                    "Aborted remaining paced keys: human typed {idle} ms ago."
                                )),
                                active_buffer: Some(buf),
                                human_idle_ms: Some(idle),
                                trigger_matched,
                                trigger_waited_ms,
                                screen_changed: None,
                                fingerprint: None,
                                screen: None,
                            };
                        }
                    }

                    // Re-read live modes so DECCKM/buffer checks reflect state right now.
                    let live_modes = self.get_terminal_modes(&terminal_id).await;
                    let live_buffer = live_modes.active_buffer_name().to_string();
                    if let Some(expected_buffer) = options.expect_buffer {
                        if expected_buffer != live_buffer {
                            let idle = self.human_idle_ms(&terminal_id).await;
                            return TerminalWriteResult {
                                terminal_id: Some(terminal_id),
                                status: TerminalWriteStatus::BufferMismatch,
                                resolution: target.resolution,
                                candidates: target.candidates,
                                bytes_written: total_bytes_written,
                                reason: Some(format!(
                                    "Refused write: expected {expected_buffer} buffer, but terminal is in {live_buffer} buffer"
                                )),
                                active_buffer: Some(live_buffer),
                                human_idle_ms: idle,
                                trigger_matched,
                                trigger_waited_ms,
                                screen_changed: None,
                                fingerprint: None,
                                screen: None,
                            };
                        }
                    }

                    let mut decoded = raw_prefix;
                    if !keys.is_empty() {
                        let remaining = MAX_TERMINAL_INPUT_BYTES.saturating_sub(decoded.len());
                        match encode_semantic_keys(&keys, &live_modes, remaining) {
                            Ok(part) => decoded.push_str(&part),
                            Err(reason) => {
                                let idle = self.human_idle_ms(&terminal_id).await;
                                return TerminalWriteResult {
                                    terminal_id: Some(terminal_id),
                                    status: TerminalWriteStatus::Error,
                                    resolution: target.resolution,
                                    candidates: target.candidates,
                                    bytes_written: total_bytes_written,
                                    reason: Some(reason),
                                    active_buffer: Some(live_buffer),
                                    human_idle_ms: idle,
                                    trigger_matched,
                                    trigger_waited_ms,
                                    screen_changed: None,
                                    fingerprint: None,
                                    screen: None,
                                };
                            }
                        }
                    }

                    let expected_echo = expected_terminal_echo(&decoded);
                    let echo_start_offset = if expected_echo.is_some() {
                        Some(
                            self.output_history
                                .read()
                                .await
                                .get(&terminal_id)
                                .map(|history| history.next_offset)
                                .unwrap_or_default(),
                        )
                    } else {
                        None
                    };

                    // Subscribe to screen changes BEFORE writing the final payload chunk
                    // when it is the last step in the plan so fast TUI redraws cannot race
                    // ahead of the waiter, and record the write timestamp so stale pre-write
                    // debounced flushes are skipped.
                    if ((final_payload_is_tail && Some(idx) == last_payload_idx)
                        || (on_timeout_fired && queue.is_empty()))
                        && wait_ms.is_some_and(|ms| ms > 0)
                    {
                        final_write_started_ms =
                            Some(chrono::Utc::now().timestamp_millis().max(0) as u64);
                        screen_change_rx = self
                            .screen_changes
                            .read()
                            .await
                            .get(&terminal_id)
                            .map(|sender| sender.subscribe());
                    }

                    if let Err(error) = self
                        .write_terminal(WriteTerminalRequest {
                            terminal_id: terminal_id.clone(),
                            data: decoded.clone(),
                        })
                        .await
                    {
                        let idle = self.human_idle_ms(&terminal_id).await;
                        return TerminalWriteResult {
                            terminal_id: Some(terminal_id),
                            status: TerminalWriteStatus::Error,
                            resolution: target.resolution,
                            candidates: target.candidates,
                            bytes_written: total_bytes_written,
                            reason: Some(error.to_string()),
                            active_buffer: Some(live_buffer),
                            human_idle_ms: idle,
                            trigger_matched,
                            trigger_waited_ms,
                            screen_changed: None,
                            fingerprint: None,
                            screen: None,
                        };
                    }

                    total_bytes_written = total_bytes_written.saturating_add(decoded.len());

                    if let Some(handle) = self.app_handle.read().await.as_ref() {
                        let _ = handle.emit(
                            "terminal-agent-input",
                            serde_json::json!({
                                "terminal_id": terminal_id,
                                "summary": hud,
                                "bytes_written": decoded.len(),
                                "timestamp_ms": chrono::Utc::now().timestamp_millis().max(0) as u64,
                            }),
                        );
                    }

                    if let (Some(expected), Some(start_offset)) =
                        (expected_echo, echo_start_offset)
                    {
                        let key = (conversation_id.to_string(), terminal_id.clone());
                        let mut pending = self.pending_terminal_echoes.lock().await;
                        let echoes = pending.entry(key).or_default();
                        if let Some(previous) = echoes
                            .back_mut()
                            .filter(|echo| echo.start_offset == start_offset)
                        {
                            previous.expected.push_str(&expected);
                        } else {
                            if echoes.len() == MAX_PENDING_TERMINAL_ECHOES {
                                echoes.pop_front();
                            }
                            echoes.push_back(PendingTerminalEcho {
                                start_offset,
                                expected,
                            });
                        }
                    }
                }
            }
        }

        // Handle wait-only or trailing-Wait/Until plans cleanly so WaitForChangeMs
        // waits for changes after the final step rather than stale earlier flushes.
        if !final_payload_is_tail && !on_timeout_fired && wait_ms.is_some_and(|ms| ms > 0) {
            final_write_started_ms = Some(chrono::Utc::now().timestamp_millis().max(0) as u64);
            screen_change_rx = self
                .screen_changes
                .read()
                .await
                .get(&terminal_id)
                .map(|sender| sender.subscribe());
        }

        let (screen_changed, fingerprint) = if let Some(ms) = wait_ms.filter(|ms| *ms > 0) {
            if let Some(rx) = screen_change_rx.as_mut() {
                let deadline = std::time::Instant::now() + std::time::Duration::from_millis(ms);
                let min_ts = final_write_started_ms.unwrap_or(0);
                let mut result = (Some(false), None);
                loop {
                    let now = std::time::Instant::now();
                    if now >= deadline {
                        break;
                    }
                    let remaining = deadline.saturating_duration_since(now);
                    let recv_fut = tokio::time::timeout(remaining, rx.recv());
                    let next = if let Some(token) = options.cancel_token.as_ref() {
                        tokio::select! {
                            biased;
                            _ = token.cancelled() => break,
                            res = recv_fut => res,
                        }
                    } else {
                        recv_fut.await
                    };
                    match next {
                        Ok(Ok(event)) => {
                            // Skip genuinely stale pre-write wall-clock events (Unix epoch ms
                            // >= 1e12) while accepting small synthetic test timestamps.
                            if event.changed_at_ms >= 1_000_000_000_000
                                && event.changed_at_ms < min_ts
                            {
                                continue;
                            }
                            result = (Some(true), Some(event.fingerprint));
                            break;
                        }
                        Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => continue,
                        _ => break,
                    }
                }
                result
            } else {
                (Some(false), None)
            }
        } else {
            (None, None)
        };

        let screen = if options.include_screen {
            let max_chars = if options.max_chars == 0 {
                16_000
            } else {
                options.max_chars.min(40_000)
            };
            Some(
                self.request_terminal_screen_with_options(
                    conversation_id,
                    Some(&terminal_id),
                    TerminalScreenOptions {
                        max_chars,
                        since_fingerprint: options.since_fingerprint,
                        include_row_numbers: options.include_row_numbers,
                        trim_trailing_spaces: true,
                        region: options.region,
                        skip_cache: false,
                        find_pattern: options.find_pattern,
                    },
                )
                .await,
            )
        } else {
            None
        };

        let latest_buffer = self
            .get_terminal_modes(&terminal_id)
            .await
            .active_buffer_name()
            .to_string();

        TerminalWriteResult {
            terminal_id: Some(terminal_id),
            status: if timeout_reason.is_some() {
                TerminalWriteStatus::TriggerTimeout
            } else {
                TerminalWriteStatus::Written
            },
            resolution: target.resolution,
            candidates: target.candidates,
            bytes_written: total_bytes_written,
            reason: timeout_reason,
            active_buffer: Some(latest_buffer),
            human_idle_ms: idle_ms,
            trigger_matched,
            trigger_waited_ms,
            screen_changed,
            fingerprint,
            screen,
        }
    }

    pub async fn resize_terminal(
        &self,
        request: ResizeTerminalRequest,
    ) -> Result<TerminalResizeResult> {
        let cols = request.cols.max(1);
        let rows = request.rows.max(1);

        let master_fd = {
            let sessions = self.sessions.read().await;
            sessions.get(&request.terminal_id).and_then(|s| s.master_fd)
        };

        let actual_size = {
            #[cfg(unix)]
            {
                if let Some(fd) = master_fd {
                    let requested = libc::winsize {
                        ws_row: rows,
                        ws_col: cols,
                        ws_xpixel: 0,
                        ws_ypixel: 0,
                    };
                    if unsafe { libc::ioctl(fd, libc::TIOCSWINSZ as _, &requested) } != 0 {
                        return Err(anyhow::anyhow!(
                            "Failed to set PTY size for {}: {}",
                            request.terminal_id,
                            std::io::Error::last_os_error()
                        ));
                    }

                    let mut actual = libc::winsize {
                        ws_row: 0,
                        ws_col: 0,
                        ws_xpixel: 0,
                        ws_ypixel: 0,
                    };
                    if unsafe { libc::ioctl(fd, libc::TIOCGWINSZ as _, &mut actual) } != 0 {
                        return Err(anyhow::anyhow!(
                            "Failed to read PTY size for {}: {}",
                            request.terminal_id,
                            std::io::Error::last_os_error()
                        ));
                    }
                    Some((actual.ws_col, actual.ws_row))
                } else {
                    None
                }
            }
            #[cfg(not(unix))]
            {
                let _ = master_fd;
                None
            }
        };

        let mut terminals = self.terminals.write().await;
        if let Some(t) = terminals.get_mut(&request.terminal_id) {
            (t.cols, t.rows) = actual_size.unwrap_or((cols, rows));
            t.last_activity = chrono::Utc::now();
        } else {
            return Err(anyhow::anyhow!("Terminal not found: {}", request.terminal_id));
        }
        drop(terminals);

        if let Some(ready) = self
            .ui_ready_updates
            .read()
            .await
            .get(&request.terminal_id)
        {
            ready.send_replace(true);
        }

        Ok(TerminalResizeResult {
            terminal_id: request.terminal_id,
            requested_cols: cols,
            requested_rows: rows,
            actual_cols: actual_size.map(|size| size.0),
            actual_rows: actual_size.map(|size| size.1),
        })
    }

    async fn cancel_terminal_state_requests(&self, terminal_id: &str) {
        let cancelled = {
            let mut requests = self.pending_terminal_state_requests.lock().await;
            let request_ids: Vec<String> = requests
                .iter()
                .filter(|(_, pending)| pending.terminal_id == terminal_id)
                .map(|(request_id, _)| request_id.clone())
                .collect();
            request_ids
                .into_iter()
                .filter_map(|request_id| requests.remove(&request_id))
                .collect::<Vec<_>>()
        };
        for pending in cancelled {
            let mut response = unavailable_terminal_state_with_resolution(
                pending.request_type,
                terminal_id,
                "Terminal closed while the state request was pending",
                pending.resolution,
                &pending.candidates,
            );
            if let TerminalStateResponse::DraftWriteback { result } = &mut response {
                result.mode = pending.writeback_mode;
            }
            let _ = pending.sender.send(response);
        }
    }

    pub async fn kill_all_terminals(&self) {
        let ids: Vec<String> = self.sessions.read().await.keys().cloned().collect();
        for id in ids {
            let _ = self.kill_terminal(&id).await;
        }
    }

    pub async fn kill_terminal(&self, terminal_id: &str) -> Result<()> {
        let pid = self
            .sessions
            .read()
            .await
            .get(terminal_id)
            .and_then(|session| session.pid);
        let has_terminal = self.terminals.read().await.contains_key(terminal_id);
        if pid.is_none() && !has_terminal {
            if self
                .closed_terminal_ids
                .read()
                .await
                .contains(terminal_id)
            {
                return Ok(());
            }
            return Err(anyhow::anyhow!("Terminal not found: {}", terminal_id));
        }

        if let Some(pid) = pid {
            #[cfg(unix)]
            terminate_terminal_process_session(pid).await?;
            #[cfg(windows)]
            {
                let output = std::process::Command::new("taskkill")
                    .args(["/F", "/T", "/PID", &pid.to_string()])
                    .output()?;
                if !output.status.success() {
                    return Err(anyhow::anyhow!(
                        "Could not terminate terminal process tree {}: {}",
                        pid,
                        String::from_utf8_lossy(&output.stderr).trim()
                    ));
                }
            }
        }

        self.cancel_terminal_state_requests(terminal_id).await;
        let session = self.sessions.write().await.remove(terminal_id);
        if let Some(session) = session {
            #[cfg(unix)]
            if let Some(fd) = session.master_fd {
                unsafe {
                    libc::close(fd);
                }
            }
        }
        {
            let mut terminals = self.terminals.write().await;
            terminals.remove(terminal_id);
            self.output_history.write().await.remove(terminal_id);
        }

        let evicted_closed_id = {
            let mut closed_order = self.closed_terminal_order.lock().await;
            closed_order.push_back(terminal_id.to_string());
            if closed_order.len() > MAX_CLOSED_TERMINAL_IDS {
                closed_order.pop_front()
            } else {
                None
            }
        };
        let mut closed_ids = self.closed_terminal_ids.write().await;
        closed_ids.insert(terminal_id.to_string());
        if let Some(evicted) = evicted_closed_id.as_ref() {
            closed_ids.remove(evicted);
        }
        drop(closed_ids);
        if let Some(evicted) = evicted_closed_id {
            self.terminal_owners.write().await.remove(&evicted);
        }
        self.terminal_owners.write().await.remove(terminal_id);
        {
            let mut focused_terminal = self.ui_focused_terminal.write().await;
            if focused_terminal
                .as_ref()
                .is_some_and(|(_, focused_id)| focused_id == terminal_id)
            {
                *focused_terminal = None;
            }
        }
        self.read_cursors
            .lock()
            .await
            .retain(|(_, id), _| id != terminal_id);
        self.pending_terminal_echoes
            .lock()
            .await
            .retain(|(_, id), _| id != terminal_id);

        self.clone_inner()
            .emit_terminal_status(terminal_id, TerminalStatus::Closed)
            .await;
        if let Some(sender) = self.output_updates.write().await.remove(terminal_id) {
            sender.send_modify(|revision| *revision = revision.wrapping_add(1));
        }
        self.screen_changes.write().await.remove(terminal_id);
        self.latest_screen_changes.write().await.remove(terminal_id);
        self.terminal_modes.write().await.remove(terminal_id);
        self.shell_events.write().await.remove(terminal_id);
        self.last_human_input.write().await.remove(terminal_id);
        self.ui_ready_updates.write().await.remove(terminal_id);

        Ok(())
    }

    pub async fn list_terminals(&self) -> Vec<Terminal> {
        let mut list: Vec<Terminal> = self.terminals.read().await.values().cloned().collect();
        list.sort_by(|a, b| a.created_at.cmp(&b.created_at));
        list
    }

    pub async fn get_terminal(&self, terminal_id: &str) -> Option<Terminal> {
        self.terminals.read().await.get(terminal_id).cloned()
    }

    pub async fn get_output(&self, terminal_id: &str) -> Option<String> {
        self.output_history
            .read()
            .await
            .get(terminal_id)
            .map(|history| history.data.clone())
    }

    pub async fn wait_for_ui_ready(
        &self,
        terminal_id: &str,
        timeout: std::time::Duration,
    ) -> Result<bool> {
        let Some(mut ready) = self
            .ui_ready_updates
            .read()
            .await
            .get(terminal_id)
            .map(watch::Sender::subscribe)
        else {
            return Err(anyhow::anyhow!("Terminal not found: {terminal_id}"));
        };
        if *ready.borrow() {
            return Ok(true);
        }

        let wait = async move {
            while ready.changed().await.is_ok() {
                if *ready.borrow() {
                    return true;
                }
            }
            false
        };
        Ok(tokio::time::timeout(timeout, wait).await.unwrap_or(false))
    }

    pub async fn wait_for_initial_output(
        &self,
        terminal_id: &str,
        timeout: std::time::Duration,
    ) -> Result<bool> {
        let Some(mut updates) = self
            .output_updates
            .read()
            .await
            .get(terminal_id)
            .map(watch::Sender::subscribe)
        else {
            return Err(anyhow::anyhow!("Terminal not found: {terminal_id}"));
        };
        if self
            .get_output(terminal_id)
            .await
            .is_some_and(|output| !output.is_empty())
        {
            return Ok(true);
        }

        let terminal_id = terminal_id.to_string();
        let wait = async move {
            while updates.changed().await.is_ok() {
                if self
                    .get_output(&terminal_id)
                    .await
                    .is_some_and(|output| !output.is_empty())
                {
                    return true;
                }
            }
            false
        };
        Ok(tokio::time::timeout(timeout, wait).await.unwrap_or(false))
    }

    pub async fn assign_terminal_to_conversation(
        &self,
        terminal_id: &str,
        conversation_id: &str,
    ) -> Result<()> {
        let mut terminals = self.terminals.write().await;
        let terminal = terminals
            .get_mut(terminal_id)
            .ok_or_else(|| anyhow::anyhow!("Terminal not found"))?;
        let mut owners = self.terminal_owners.write().await;
        if let Some(owner) = owners.get(terminal_id) {
            if owner != conversation_id {
                return Err(anyhow::anyhow!("Terminal is owned by another conversation"));
            }
        } else {
            owners.insert(terminal_id.to_string(), conversation_id.to_string());
        }
        terminal.conversation_id = Some(conversation_id.to_string());
        drop(owners);
        drop(terminals);

        Ok(())
    }

    pub async fn focus_terminal_for_conversation(
        &self,
        terminal_id: &str,
        conversation_id: &str,
    ) -> Result<()> {
        self.assign_terminal_to_conversation(terminal_id, conversation_id)
            .await?;
        *self.ui_focused_terminal.write().await =
            Some((conversation_id.to_string(), terminal_id.to_string()));
        Ok(())
    }

    pub async fn clear_ui_focused_terminal(&self) {
        *self.ui_focused_terminal.write().await = None;
    }

    pub async fn terminal_owner(&self, terminal_id: &str) -> Option<String> {
        self.terminal_owners.read().await.get(terminal_id).cloned()
    }

    async fn resolve_terminal_target(
        &self,
        conversation_id: &str,
        requested_terminal_id: Option<&str>,
    ) -> TerminalTarget {
        if let Some(terminal_id) = requested_terminal_id
            .map(str::trim)
            .filter(|id| !id.is_empty())
        {
            if self
                .closed_terminal_ids
                .read()
                .await
                .contains(terminal_id)
            {
                return TerminalTarget {
                    terminal_id: Some(terminal_id.to_string()),
                    resolution: TerminalTargetResolution::Explicit,
                    candidates: Vec::new(),
                    reason: Some("Terminal has been closed".to_string()),
                };
            }
            if self.get_terminal(terminal_id).await.is_none() {
                return TerminalTarget {
                    terminal_id: None,
                    resolution: TerminalTargetResolution::Missing,
                    candidates: Vec::new(),
                    reason: Some("No terminal exists with that ID".to_string()),
                };
            }

            return match self.terminal_owner(terminal_id).await.as_deref() {
                Some(owner) if owner == conversation_id => TerminalTarget {
                    terminal_id: Some(terminal_id.to_string()),
                    resolution: TerminalTargetResolution::Explicit,
                    candidates: Vec::new(),
                    reason: None,
                },
                Some(_) => TerminalTarget {
                    terminal_id: None,
                    resolution: TerminalTargetResolution::Missing,
                    candidates: Vec::new(),
                    reason: Some("Terminal belongs to another conversation".to_string()),
                },
                None => TerminalTarget {
                    terminal_id: None,
                    resolution: TerminalTargetResolution::Missing,
                    candidates: Vec::new(),
                    reason: Some(
                        "Terminal is not linked to this conversation; focus its tab first"
                            .to_string(),
                    ),
                },
            };
        }

        let focused_terminal = self.ui_focused_terminal.read().await.clone();
        if let Some((focused_conversation_id, terminal_id)) = focused_terminal {
            if focused_conversation_id != conversation_id {
                return TerminalTarget {
                    terminal_id: None,
                    resolution: TerminalTargetResolution::Missing,
                    candidates: Vec::new(),
                    reason: Some(
                        "The UI is focused on a terminal in another conversation; specify a terminal owned by this conversation"
                            .to_string(),
                    ),
                };
            }
            let is_owned = self
                .terminal_owners
                .read()
                .await
                .get(&terminal_id)
                .is_some_and(|owner| owner == conversation_id);
            if is_owned && self.get_terminal(&terminal_id).await.is_some() {
                return TerminalTarget {
                    terminal_id: Some(terminal_id),
                    resolution: TerminalTargetResolution::Focused,
                    candidates: Vec::new(),
                    reason: None,
                };
            }
        }

        let owned_ids: Vec<String> = self
            .terminal_owners
            .read()
            .await
            .iter()
            .filter(|(_, owner)| owner.as_str() == conversation_id)
            .map(|(terminal_id, _)| terminal_id.clone())
            .collect();
        let terminals = self.terminals.read().await;
        let mut candidates: Vec<String> = owned_ids
            .into_iter()
            .filter(|terminal_id| terminals.contains_key(terminal_id))
            .collect();
        candidates.sort();

        match candidates.as_slice() {
            [terminal_id] => TerminalTarget {
                terminal_id: Some(terminal_id.clone()),
                resolution: TerminalTargetResolution::SingleCandidate,
                candidates,
                reason: None,
            },
            [] => TerminalTarget {
                terminal_id: None,
                resolution: TerminalTargetResolution::Missing,
                candidates,
                reason: Some("No terminals are attached to this conversation".to_string()),
            },
            _ => TerminalTarget {
                terminal_id: None,
                resolution: TerminalTargetResolution::Ambiguous,
                candidates,
                reason: Some(
                    "Multiple terminals are attached; focus a tab or provide TerminalId"
                        .to_string(),
                ),
            },
        }
    }

    async fn matchable_terminal_output(
        &self,
        conversation_id: &str,
        terminal_id: &str,
        cursor: u64,
        history: &OutputHistory,
        output: &str,
    ) -> String {
        let key = (conversation_id.to_string(), terminal_id.to_string());
        let mut pending_echoes = self.pending_terminal_echoes.lock().await;
        let Some(echoes) = pending_echoes.get_mut(&key) else {
            return output.to_string();
        };
        let mut ignored_ranges = Vec::new();

        echoes.retain(|echo| {
            let echo_end = echo
                .start_offset
                .saturating_add(echo.expected.len() as u64);
            if cursor >= echo_end || history.start_offset > echo.start_offset {
                return false;
            }

            let Some(history_offset) = echo.start_offset.checked_sub(history.start_offset) else {
                return false;
            };
            let Ok(history_offset) = usize::try_from(history_offset) else {
                return false;
            };
            let Some(history_from_echo) = history.data.get(history_offset..) else {
                return false;
            };
            let skipped = cursor.saturating_sub(echo.start_offset) as usize;
            let Some(expected_from_cursor) = echo.expected.get(skipped..) else {
                return false;
            };
            let Some(actual_from_cursor) = history_from_echo.get(skipped..) else {
                return false;
            };
            if actual_from_cursor.is_empty() || expected_from_cursor.is_empty() {
                return true;
            }

            let common_prefix_len = actual_from_cursor
                .as_bytes()
                .iter()
                .zip(expected_from_cursor.as_bytes())
                .take_while(|(actual, expected)| actual == expected)
                .count();
            if common_prefix_len == 0 {
                return false;
            }

            let start = echo.start_offset.saturating_sub(cursor) as usize;
            if start < output.len() && output.is_char_boundary(start) {
                let tail = &output[start..];
                let mut visible_len = common_prefix_len.min(tail.len());
                while visible_len > 0
                    && (!tail.is_char_boundary(visible_len)
                        || !expected_from_cursor.is_char_boundary(visible_len))
                {
                    visible_len -= 1;
                }
                if visible_len > 0
                    && tail.as_bytes()[..visible_len]
                        == expected_from_cursor.as_bytes()[..visible_len]
                {
                    ignored_ranges.push((start, start + visible_len));
                }
            }

            common_prefix_len == expected_from_cursor.len()
                || common_prefix_len == actual_from_cursor.len()
        });

        if echoes.is_empty() {
            pending_echoes.remove(&key);
        }

        if ignored_ranges.is_empty() {
            return output.to_string();
        }
        ignored_ranges.sort_unstable_by_key(|range| range.0);
        let mut matchable = String::with_capacity(output.len());
        let mut copied_until = 0;
        for (start, end) in ignored_ranges {
            let start = start.max(copied_until).min(output.len());
            let end = end.max(start).min(output.len());
            if output.is_char_boundary(start) && output.is_char_boundary(end) {
                matchable.push_str(&output[copied_until..start]);
                copied_until = end;
            }
        }
        matchable.push_str(&output[copied_until..]);
        matchable
    }

    pub async fn read_terminal(
        &self,
        conversation_id: &str,
        terminal_id: Option<&str>,
        since: TerminalReadSince,
        wait_ms: u64,
        match_text: Option<&str>,
        max_chars: usize,
    ) -> TerminalReadResult {
        let target = self
            .resolve_terminal_target(conversation_id, terminal_id)
            .await;
        if target.resolution == TerminalTargetResolution::Ambiguous {
            return target.empty_read_result(
                TerminalReadStatus::Ambiguous,
                0,
                0,
                0,
                false,
                None,
                None,
            );
        }
        let Some(terminal_id) = target.terminal_id.clone() else {
            return target.empty_read_result(
                TerminalReadStatus::Missing,
                0,
                0,
                0,
                false,
                None,
                None,
            );
        };

        let wait_duration = std::time::Duration::from_millis(wait_ms.min(10_000));
        let deadline = tokio::time::Instant::now() + wait_duration;
        let mut updates = self
            .output_updates
            .read()
            .await
            .get(&terminal_id)
            .map(watch::Sender::subscribe);
        let max_chars = max_chars.clamp(1, 50_000);
        let cursor_key = (conversation_id.to_string(), terminal_id.clone());

        loop {
            let terminal = self.get_terminal(&terminal_id).await;
            let Some(terminal) = terminal else {
                let is_closed = self.closed_terminal_ids.read().await.contains(&terminal_id);
                let status = if is_closed {
                    TerminalReadStatus::Closed
                } else {
                    TerminalReadStatus::Missing
                };
                return target.empty_read_result(status, 0, 0, 0, false, None, None);
            };

            let history = self
                .output_history
                .read()
                .await
                .get(&terminal_id)
                .cloned()
                .unwrap_or_default();
            let terminal_status = match terminal.status {
                TerminalStatus::Exited(code) => (TerminalReadStatus::Exited, Some(code)),
                TerminalStatus::Closed => (TerminalReadStatus::Closed, None),
                _ => (TerminalReadStatus::Running, None),
            };

            let mut cursor_guard = if since == TerminalReadSince::Last {
                Some(self.read_cursors.lock().await)
            } else {
                None
            };
            let requested_cursor = match since {
                TerminalReadSince::Last => *cursor_guard
                    .as_mut()
                    .expect("last cursor lock exists")
                    .entry(cursor_key.clone())
                    .or_insert(history.start_offset),
                TerminalReadSince::Offset(offset) => offset,
            };

            if requested_cursor > history.next_offset {
                return target.empty_read_result(
                    TerminalReadStatus::InvalidCursor,
                    requested_cursor,
                    history.start_offset,
                    history.next_offset,
                    false,
                    None,
                    terminal_status.1,
                );
            }

            let mut truncated = requested_cursor < history.start_offset;
            let effective_cursor = requested_cursor.max(history.start_offset);
            let local_offset = (effective_cursor - history.start_offset) as usize;
            let Some(available) = history.data.get(local_offset..) else {
                return target.empty_read_result(
                    TerminalReadStatus::InvalidCursor,
                    requested_cursor,
                    history.start_offset,
                    history.next_offset,
                    truncated,
                    None,
                    terminal_status.1,
                );
            };

            let output: String = available.chars().take(max_chars).collect();
            let output_bytes = output.len() as u64;
            let has_more = output_bytes < available.len() as u64;
            truncated |= has_more;
            let matchable_output = if match_text.is_some() {
                self.matchable_terminal_output(
                    conversation_id,
                    &terminal_id,
                    effective_cursor,
                    &history,
                    &output,
                )
                .await
            } else {
                output.clone()
            };
            let match_found = match_text.map(|needle| matchable_output.contains(needle));
            let should_wait_for_match = match_text.is_some()
                && match_found == Some(false)
                && !has_more
                && terminal_status.0 == TerminalReadStatus::Running
                && !wait_duration.is_zero();
            let should_wait_for_output = output.is_empty()
                && terminal_status.0 == TerminalReadStatus::Running
                && !wait_duration.is_zero();

            if should_wait_for_match || should_wait_for_output {
                drop(cursor_guard);
                let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
                if remaining.is_zero() {
                    return target.empty_read_result(
                        TerminalReadStatus::Timeout,
                        requested_cursor,
                        history.start_offset,
                        history.next_offset,
                        truncated,
                        match_found,
                        terminal_status.1,
                    );
                }
                if let Some(receiver) = updates.as_mut() {
                    match tokio::time::timeout(remaining, receiver.changed()).await {
                        Ok(_) => continue,
                        Err(_) => {
                            return target.empty_read_result(
                                TerminalReadStatus::Timeout,
                                requested_cursor,
                                history.start_offset,
                                history.next_offset,
                                truncated,
                                match_found,
                                terminal_status.1,
                            );
                        }
                    }
                } else {
                    tokio::time::sleep(remaining).await;
                    return target.empty_read_result(
                        TerminalReadStatus::Timeout,
                        requested_cursor,
                        history.start_offset,
                        history.next_offset,
                        truncated,
                        match_found,
                        terminal_status.1,
                    );
                }
            }

            let next_cursor = effective_cursor.saturating_add(output_bytes);
            if let Some(cursors) = cursor_guard.as_mut() {
                cursors.insert(cursor_key.clone(), next_cursor);
            }
            return TerminalReadResult {
                terminal_id: Some(terminal_id),
                status: terminal_status.0,
                resolution: target.resolution,
                candidates: target.candidates.clone(),
                reason: target.reason.clone(),
                new_output: output,
                truncated,
                cursor: next_cursor,
                available_start: history.start_offset,
                available_end: history.next_offset,
                match_found,
                exit_code: terminal_status.1,
            };
        }
    }

    pub async fn send_output(&self, terminal_id: &str, data: &str) -> Result<()> {
        self.clone_inner().emit_terminal_output(terminal_id, data).await
    }

    fn clone_inner(&self) -> TerminalManagerInner {
        TerminalManagerInner {
            terminals: Arc::clone(&self.terminals),
            sessions: Arc::clone(&self.sessions),
            output_history: Arc::clone(&self.output_history),
            output_updates: Arc::clone(&self.output_updates),
            terminal_modes: Arc::clone(&self.terminal_modes),
            shell_events: Arc::clone(&self.shell_events),
            app_handle: Arc::clone(&self.app_handle),
        }
    }
}

#[derive(Clone)]
struct TerminalManagerInner {
    terminals: Arc<RwLock<HashMap<String, Terminal>>>,
    sessions: Arc<RwLock<HashMap<String, TerminalSessionControl>>>,
    output_history: Arc<RwLock<HashMap<String, OutputHistory>>>,
    output_updates: Arc<RwLock<HashMap<String, watch::Sender<u64>>>>,
    terminal_modes: Arc<RwLock<HashMap<String, TerminalModeTracker>>>,
    shell_events: Arc<RwLock<HashMap<String, broadcast::Sender<TerminalShellEvent>>>>,
    app_handle: Arc<RwLock<Option<tauri::AppHandle>>>,
}

impl TerminalManagerInner {
    async fn run_terminal_io(
        &self,
        terminal_id: String,
        mut child: tokio::process::Child,
        master_fd: Option<RawFd>,
        _slave_fd: Option<RawFd>,
        rx: tokio::sync::mpsc::UnboundedReceiver<TerminalInputWrite>,
    ) {
        #[allow(unused_mut)]
        let mut use_pipes = true;
        #[allow(unused_mut)]
        let mut rx_opt = Some(rx);

        #[cfg(unix)]
        if let Some(fd) = master_fd {
            use_pipes = false;
            let read_fd = unsafe { libc::dup(fd) };
            let write_fd = fd;

            if read_fd >= 0 {
                let manager_clone = self.clone();
                let tid = terminal_id.clone();
                tokio::spawn(async move {
                    let mut pending: Vec<u8> = Vec::new();
                    loop {
                        let chunk = tokio::task::spawn_blocking(move || {
                            let mut buf = [0u8; 4096];
                            let n = unsafe {
                                libc::read(read_fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len())
                            };
                            if n > 0 {
                                Some(buf[..(n as usize)].to_vec())
                            } else {
                                None
                            }
                        })
                        .await
                        .ok()
                        .flatten();

                        match chunk {
                            Some(bytes) => {
                                pending.extend_from_slice(&bytes);
                                if let Some(data) = decode_utf8_boundary(&mut pending) {
                                    let _ =
                                        manager_clone.emit_terminal_output(&tid, &data).await;
                                }
                            }

                            None => {
                                // Flush any trailing partial sequence so the
                                // final bytes are not silently dropped.
                                if !pending.is_empty() {
                                    let data = String::from_utf8_lossy(&pending).to_string();
                                    pending.clear();
                                    let _ = manager_clone.emit_terminal_output(&tid, &data).await;
                                }
                                break;
                            }
                        }
                    }
                    unsafe {
                        libc::close(read_fd);
                    }
                });
            }

            if let Some(mut rx) = rx_opt.take() {
                tokio::spawn(async move {
                    while let Some(TerminalInputWrite {
                        data,
                        acknowledgement,
                    }) = rx.recv().await
                    {
                        let bytes = data.into_bytes();
                        let result =
                            match tokio::task::spawn_blocking(move || {
                                TerminalManager::write_all_to_pty(write_fd, &bytes)
                            })
                            .await
                            {
                                Ok(result) => result,
                                Err(error) => Err(std::io::Error::new(
                                    std::io::ErrorKind::Other,
                                    format!("PTY writer task failed: {error}"),
                                )),
                            };
                        let stop_writer = result.is_err();
                        let _ = acknowledgement.send(result);
                        if stop_writer {
                            break;
                        }
                    }
                });
            }
        }
        #[cfg(not(unix))]
        let _ = master_fd;

        if use_pipes {
            if let Some(mut stdout) = child.stdout.take() {
                let tid = terminal_id.clone();
                let manager_clone = self.clone();
                tokio::spawn(async move {
                    use tokio::io::AsyncReadExt;
                    let mut buffer = [0u8; 4096];
                    let mut pending: Vec<u8> = Vec::new();
                    loop {
                        match stdout.read(&mut buffer).await {
                            Ok(0) => {
                                if !pending.is_empty() {
                                    let data = String::from_utf8_lossy(&pending).to_string();
                                    pending.clear();
                                    let _ = manager_clone.emit_terminal_output(&tid, &data).await;
                                }
                                break;
                            }
                            Ok(n) => {
                                pending.extend_from_slice(&buffer[..n]);
                                if let Some(data) = decode_utf8_boundary(&mut pending) {
                                    let _ = manager_clone.emit_terminal_output(&tid, &data).await;
                                }
                            }
                            Err(_) => {
                                if !pending.is_empty() {
                                    let data = String::from_utf8_lossy(&pending).to_string();
                                    pending.clear();
                                    let _ = manager_clone.emit_terminal_output(&tid, &data).await;
                                }
                                break;
                            }
                        }
                    }
                });
            }

            if let Some(mut stderr) = child.stderr.take() {
                let tid = terminal_id.clone();
                let manager_clone = self.clone();
                tokio::spawn(async move {
                    use tokio::io::AsyncReadExt;
                    let mut buffer = [0u8; 4096];
                    let mut pending: Vec<u8> = Vec::new();
                    loop {
                        match stderr.read(&mut buffer).await {
                            Ok(0) => {
                                if !pending.is_empty() {
                                    let data = String::from_utf8_lossy(&pending).to_string();
                                    pending.clear();
                                    let _ = manager_clone.emit_terminal_output(&tid, &data).await;
                                }
                                break;
                            }
                            Ok(n) => {
                                pending.extend_from_slice(&buffer[..n]);
                                if let Some(data) = decode_utf8_boundary(&mut pending) {
                                    let _ = manager_clone.emit_terminal_output(&tid, &data).await;
                                }
                            }
                            Err(_) => {
                                if !pending.is_empty() {
                                    let data = String::from_utf8_lossy(&pending).to_string();
                                    pending.clear();
                                    let _ = manager_clone.emit_terminal_output(&tid, &data).await;
                                }
                                break;
                            }
                        }
                    }
                });
            }

            if let Some(mut stdin) = child.stdin.take() {
                if let Some(mut rx) = rx_opt.take() {
                    tokio::spawn(async move {
                        use tokio::io::AsyncWriteExt;
                        while let Some(TerminalInputWrite {
                            data,
                            acknowledgement,
                        }) = rx.recv().await
                        {
                            let result = match stdin.write_all(data.as_bytes()).await {
                                Ok(()) => stdin.flush().await,
                                Err(error) => Err(error),
                            };
                            let stop_writer = result.is_err();
                            let _ = acknowledgement.send(result);
                            if stop_writer {
                                break;
                            }
                        }
                    });
                }
            }
        }

        let exit_code = match child.wait().await {
            Ok(status) => status.code().unwrap_or(0),
            Err(_) => -1,
        };

        let removed_session = self.sessions.write().await.remove(&terminal_id);
        if let Some(sess) = removed_session {
            #[cfg(unix)]
            if let Some(fd) = sess.master_fd {
                unsafe {
                    libc::close(fd);
                }
            }
            #[cfg(not(unix))]
            let _ = sess.master_fd;
        }

        let final_status = {
            let mut terminals = self.terminals.write().await;
            if let Some(t) = terminals.get_mut(&terminal_id) {
                if t.status != TerminalStatus::Closed {
                    t.status = TerminalStatus::Exited(exit_code);
                }
                t.last_activity = chrono::Utc::now();
                Some(t.status.clone())
            } else {
                None
            }
        };

        if let Some(st) = final_status {
            self.emit_terminal_status(&terminal_id, st).await;
        }
    }

    async fn emit_terminal_output(&self, terminal_id: &str, data: &str) -> Result<()> {
        let mut terminals = self.terminals.write().await;
        let Some(terminal) = terminals.get_mut(terminal_id) else {
            return Ok(());
        };
        terminal.last_activity = chrono::Utc::now();
        {
            let mut hist = self.output_history.write().await;
            let entry = hist.entry(terminal_id.to_string()).or_default();
            entry.data.push_str(data);
            entry.next_offset = entry.next_offset.saturating_add(data.len() as u64);
            if entry.data.len() > MAX_OUTPUT_HISTORY_BYTES {
                let mut drain_len = entry.data.len() - MAX_OUTPUT_HISTORY_BYTES;
                while !entry.data.is_char_boundary(drain_len) {
                    drain_len += 1;
                }
                entry.data.drain(..drain_len);
                entry.start_offset = entry.start_offset.saturating_add(drain_len as u64);
            }
        }
        let shell_events = {
            let mut modes = self.terminal_modes.write().await;
            modes
                .entry(terminal_id.to_string())
                .or_default()
                .feed(data)
        };
        drop(terminals);
        if !shell_events.is_empty() {
            if let Some(sender) = self.shell_events.read().await.get(terminal_id) {
                for event in shell_events {
                    let _ = sender.send(event);
                }
            }
        }
        if let Some(sender) = self.output_updates.read().await.get(terminal_id) {
            sender.send_modify(|revision| *revision = revision.wrapping_add(1));
        }

        if let Some(handle) = self.app_handle.read().await.as_ref() {
            let _ = handle.emit(
                "terminal-output",
                serde_json::json!({
                    "terminal_id": terminal_id,
                    "data": data,
                }),
            );
        }

        Ok(())
    }

    async fn emit_terminal_status(&self, terminal_id: &str, status: TerminalStatus) {
        if let Some(sender) = self.output_updates.read().await.get(terminal_id) {
            sender.send_modify(|revision| *revision = revision.wrapping_add(1));
        }
        if let Some(handle) = self.app_handle.read().await.as_ref() {
            let _ = handle.emit(
                "terminal-status",
                serde_json::json!({
                    "terminal_id": terminal_id,
                    "status": status,
                }),
            );
        }
    }
}

#[cfg(test)]
mod tests;
