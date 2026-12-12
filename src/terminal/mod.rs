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
    Missing,
    Ambiguous,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalWriteResult {
    pub terminal_id: Option<String>,
    pub status: TerminalWriteStatus,
    pub resolution: TerminalTargetResolution,
    pub candidates: Vec<String>,
    pub bytes_written: usize,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TerminalStateRequestType {
    Screen,
    Selection,
    DraftWriteback,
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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalScreenSnapshot {
    pub status: TerminalScreenStatus,
    pub bridge_reached: bool,
    pub terminal_id: String,
    pub resolution: TerminalTargetResolution,
    pub candidates: Vec<String>,
    pub captured_at: String,
    pub rows: u16,
    pub cols: u16,
    pub viewport_text: String,
    pub cursor_x: Option<u16>,
    pub cursor_y: Option<u16>,
    pub selection: Option<String>,
    pub active_buffer: Option<String>,
    pub truncated: bool,
    pub reason: Option<String>,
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
        cursor_x: None,
        cursor_y: None,
        selection: None,
        active_buffer: None,
        truncated: false,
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
async fn terminal_session_process_ids(session_id: u32) -> Result<Vec<i32>> {
    #[cfg(target_os = "linux")]
    let ps_args = ["-eo", "pid=,stat="];
    #[cfg(not(target_os = "linux"))]
    let ps_args = ["-axo", "pid=,stat="];

    let output = tokio::process::Command::new("ps")
        .args(ps_args)
        .output()
        .await?;
    if !output.status.success() {
        return Err(anyhow::anyhow!(
            "Could not enumerate terminal process session {session_id}: ps exited with {}",
            output.status
        ));
    }

    let output = String::from_utf8(output.stdout)
        .map_err(|error| anyhow::anyhow!("Could not decode process list: {error}"))?;
    let mut process_ids = Vec::new();
    for line in output.lines().filter(|line| !line.trim().is_empty()) {
        let mut fields = line.split_whitespace();
        let pid = fields
            .next()
            .and_then(|field| field.parse::<i32>().ok())
            .ok_or_else(|| anyhow::anyhow!("Could not parse PID from process list"))?;
        let state = fields.next().unwrap_or_default();
        let process_session = unsafe { libc::getsid(pid) };
        if process_session >= 0
            && process_session as u32 == session_id
            && !state.starts_with('Z')
        {
            process_ids.push(pid);
        }
    }
    process_ids.sort_unstable();
    process_ids.dedup();
    Ok(process_ids)
}

#[cfg(unix)]
async fn terminate_terminal_process_session(session_id: u32) -> Result<()> {
    let mut process_ids = terminal_session_process_ids(session_id).await?;
    if process_ids.is_empty() {
        return Ok(());
    }

    for pid in &process_ids {
        unsafe {
            libc::kill(*pid, libc::SIGTERM);
        }
    }

    let term_deadline =
        tokio::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        process_ids = terminal_session_process_ids(session_id).await?;
        if process_ids.is_empty() {
            return Ok(());
        }
        if tokio::time::Instant::now() >= term_deadline {
            break;
        }
        for pid in &process_ids {
            unsafe {
                libc::kill(*pid, libc::SIGTERM);
            }
        }
    }

    process_ids = terminal_session_process_ids(session_id).await?;
    for pid in &process_ids {
        unsafe {
            libc::kill(*pid, libc::SIGKILL);
        }
    }
    let kill_deadline =
        tokio::time::Instant::now() + std::time::Duration::from_secs(1);
    loop {
        process_ids = terminal_session_process_ids(session_id).await?;
        if process_ids.is_empty() {
            return Ok(());
        }
        if tokio::time::Instant::now() >= kill_deadline {
            return Err(anyhow::anyhow!(
                "Terminal process session {session_id} still has live processes after SIGKILL: {process_ids:?}"
            ));
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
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
    ui_ready_updates: Arc<RwLock<HashMap<String, watch::Sender<bool>>>>,
    terminal_owners: Arc<RwLock<HashMap<String, String>>>,
    ui_focused_terminal: Arc<RwLock<Option<(String, String)>>>,
    read_cursors: Arc<Mutex<HashMap<(String, String), u64>>>,
    pending_terminal_echoes: Arc<Mutex<HashMap<(String, String), VecDeque<PendingTerminalEcho>>>>,
    closed_terminal_ids: Arc<RwLock<HashSet<String>>>,
    closed_terminal_order: Arc<Mutex<VecDeque<String>>>,
    pending_terminal_state_requests: Arc<Mutex<HashMap<String, PendingTerminalStateRequest>>>,
    app_handle: Arc<RwLock<Option<tauri::AppHandle>>>,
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
            ui_ready_updates: Arc::new(RwLock::new(HashMap::new())),
            terminal_owners: Arc::new(RwLock::new(HashMap::new())),
            ui_focused_terminal: Arc::new(RwLock::new(None)),
            read_cursors: Arc::new(Mutex::new(HashMap::new())),
            pending_terminal_echoes: Arc::new(Mutex::new(HashMap::new())),
            closed_terminal_ids: Arc::new(RwLock::new(HashSet::new())),
            closed_terminal_order: Arc::new(Mutex::new(VecDeque::new())),
            pending_terminal_state_requests: Arc::new(Mutex::new(HashMap::new())),
            app_handle: Arc::new(RwLock::new(None)),
        }))
    }

    pub fn set_app_handle(&self, handle: tauri::AppHandle) {
        if let Ok(mut guard) = self.app_handle.try_write() {
            *guard = Some(handle);
        }
    }

    pub async fn spawn_terminal(&self, request: SpawnTerminalRequest) -> Result<Terminal> {
        let terminal_config = self.config.get_terminal_config().await;

        let shell = request
            .shell
            .filter(|s| !s.trim().is_empty())
            .or_else(|| terminal_config.shell.clone().filter(|s| !s.trim().is_empty()))
            .unwrap_or_else(|| {
                if cfg!(windows) {
                    "powershell.exe".to_string()
                } else {
                    std::env::var("SHELL")
                        .ok()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| "/bin/sh".to_string())
                }
            });

        let args = request.args.unwrap_or_else(|| terminal_config.args.clone());
        let cwd = request
            .cwd
            .filter(|s| !s.trim().is_empty())
            .or_else(|| terminal_config.cwd.clone().filter(|s| !s.trim().is_empty()));
        let cols = request.cols.unwrap_or(terminal_config.cols).max(1);
        let rows = request.rows.unwrap_or(terminal_config.rows).max(1);
        let env_vars = terminal_config.env.clone();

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

    pub async fn write_terminal_for_conversation(
        &self,
        conversation_id: &str,
        terminal_id: Option<&str>,
        data: &str,
    ) -> TerminalWriteResult {
        let target = self
            .resolve_terminal_target(conversation_id, terminal_id)
            .await;
        if target.resolution == TerminalTargetResolution::Ambiguous {
            return TerminalWriteResult {
                terminal_id: None,
                status: TerminalWriteStatus::Ambiguous,
                resolution: target.resolution,
                candidates: target.candidates,
                bytes_written: 0,
                reason: target.reason,
            };
        }
        let Some(terminal_id) = target.terminal_id.clone() else {
            return TerminalWriteResult {
                terminal_id: None,
                status: TerminalWriteStatus::Missing,
                resolution: target.resolution,
                candidates: target.candidates,
                bytes_written: 0,
                reason: target.reason,
            };
        };
        if let Some(reason) = target.reason {
            return TerminalWriteResult {
                terminal_id: Some(terminal_id),
                status: TerminalWriteStatus::Error,
                resolution: target.resolution,
                candidates: target.candidates,
                bytes_written: 0,
                reason: Some(reason),
            };
        }
        if data.is_empty() {
            return TerminalWriteResult {
                terminal_id: Some(terminal_id),
                status: TerminalWriteStatus::Error,
                resolution: target.resolution,
                candidates: target.candidates,
                bytes_written: 0,
                reason: Some("No keystrokes were provided".to_string()),
            };
        }
        let decoded = match decode_terminal_escapes(data) {
            Ok(decoded) => decoded,
            Err(reason) => {
                return TerminalWriteResult {
                    terminal_id: Some(terminal_id),
                    status: TerminalWriteStatus::Error,
                    resolution: target.resolution,
                    candidates: target.candidates,
                    bytes_written: 0,
                    reason: Some(reason),
                };
            }
        };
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

        match self
            .write_terminal(WriteTerminalRequest {
                terminal_id: terminal_id.clone(),
                data: decoded.clone(),
            })
            .await
        {
            Ok(()) => {
                if let (Some(expected), Some(start_offset)) = (expected_echo, echo_start_offset) {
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
                TerminalWriteResult {
                    terminal_id: Some(terminal_id),
                    status: TerminalWriteStatus::Written,
                    resolution: target.resolution,
                    candidates: target.candidates,
                    bytes_written: decoded.len(),
                    reason: None,
                }
            }
            Err(error) => TerminalWriteResult {
                terminal_id: Some(terminal_id),
                status: TerminalWriteStatus::Error,
                resolution: target.resolution,
                candidates: target.candidates,
                bytes_written: 0,
                reason: Some(error.to_string()),
            },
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

    pub async fn request_terminal_screen(
        &self,
        conversation_id: &str,
        terminal_id: Option<&str>,
        max_chars: usize,
    ) -> TerminalScreenSnapshot {
        match self
            .request_terminal_state(
                conversation_id,
                terminal_id,
                TerminalStateRequestType::Screen,
                max_chars,
            )
            .await
        {
            TerminalStateResponse::Screen { snapshot } => snapshot,
            TerminalStateResponse::Selection { .. }
            | TerminalStateResponse::DraftWriteback { .. } => unavailable_screen(
                terminal_id.unwrap_or_default(),
                "Terminal screen request returned a selection response",
            ),
        }
    }

    pub async fn request_terminal_selection(
        &self,
        conversation_id: &str,
        terminal_id: Option<&str>,
    ) -> TerminalSelectionSnapshot {
        match self
            .request_terminal_state(
                conversation_id,
                terminal_id,
                TerminalStateRequestType::Selection,
                16_000,
            )
            .await
        {
            TerminalStateResponse::Selection { selection } => selection,
            TerminalStateResponse::Screen { .. }
            | TerminalStateResponse::DraftWriteback { .. } => unavailable_selection(
                terminal_id.unwrap_or_default(),
                "Terminal selection request returned a screen response",
            ),
        }
    }

    pub async fn request_terminal_selection_writeback(
        &self,
        conversation_id: &str,
        terminal_id: Option<&str>,
        replacement_text: &str,
        mode: TerminalDraftWritebackMode,
    ) -> TerminalDraftWritebackResult {
        if replacement_text.chars().count() > 16_000 {
            return TerminalDraftWritebackResult {
                terminal_id: terminal_id.unwrap_or_default().to_string(),
                bridge_reached: false,
                status: TerminalDraftWritebackStatus::Unavailable,
                resolution: TerminalTargetResolution::Missing,
                candidates: Vec::new(),
                mode: Some(mode),
                reason: Some("Replacement exceeds the 16000-character limit".to_string()),
            };
        }

        let selection = self
            .request_terminal_selection(conversation_id, terminal_id)
            .await;
        if selection.status == TerminalScreenStatus::Unavailable {
            return TerminalDraftWritebackResult {
                terminal_id: selection.terminal_id,
                bridge_reached: selection.bridge_reached,
                status: TerminalDraftWritebackStatus::Unavailable,
                resolution: selection.resolution,
                candidates: selection.candidates,
                mode: Some(mode),
                reason: selection.reason,
            };
        }
        if selection.has_selection == Some(false) {
            return TerminalDraftWritebackResult {
                terminal_id: selection.terminal_id,
                bridge_reached: selection.bridge_reached,
                status: TerminalDraftWritebackStatus::NoSelection,
                resolution: selection.resolution,
                candidates: selection.candidates,
                mode: Some(mode),
                reason: Some("The terminal has no current selection".to_string()),
            };
        }
        let Some(selected_text) = selection.selection.clone() else {
            return TerminalDraftWritebackResult {
                terminal_id: selection.terminal_id,
                bridge_reached: selection.bridge_reached,
                status: TerminalDraftWritebackStatus::Unavailable,
                resolution: selection.resolution,
                candidates: selection.candidates,
                mode: Some(mode),
                reason: Some("The terminal selection state is unknown".to_string()),
            };
        };
        if selection.has_selection != Some(true) {
            return TerminalDraftWritebackResult {
                terminal_id: selection.terminal_id,
                bridge_reached: selection.bridge_reached,
                status: TerminalDraftWritebackStatus::Unavailable,
                resolution: selection.resolution,
                candidates: selection.candidates,
                mode: Some(mode),
                reason: Some("The terminal selection state is unknown".to_string()),
            };
        }
        if selection.truncated {
            return TerminalDraftWritebackResult {
                terminal_id: selection.terminal_id,
                bridge_reached: selection.bridge_reached,
                status: TerminalDraftWritebackStatus::Unavailable,
                resolution: selection.resolution,
                candidates: selection.candidates,
                mode: Some(mode),
                reason: Some(
                    "The selection exceeded the safe write-back limit and was truncated"
                        .to_string(),
                ),
            };
        }

        let terminal_id = selection.terminal_id.clone();
        let mut response = self
            .request_terminal_state_with_payload(
                conversation_id,
                Some(&terminal_id),
                TerminalStateRequestType::DraftWriteback,
                16_000,
                Some(TerminalDraftWritebackPayload {
                    selected_text,
                    replacement_text: replacement_text.to_string(),
                    mode,
                }),
            )
            .await;
        match &mut response {
            TerminalStateResponse::DraftWriteback { result } => {
                result.resolution = selection.resolution;
                result.candidates = selection.candidates;
                result.mode = Some(mode);
                result.clone()
            }
            TerminalStateResponse::Screen { .. } | TerminalStateResponse::Selection { .. } => {
                TerminalDraftWritebackResult {
                    terminal_id,
                    bridge_reached: false,
                    status: TerminalDraftWritebackStatus::Unavailable,
                    resolution: selection.resolution,
                    candidates: selection.candidates,
                    mode: Some(mode),
                    reason: Some("Terminal state bridge returned the wrong response type".into()),
                }
            }
        }
    }

    async fn request_terminal_state(
        &self,
        conversation_id: &str,
        terminal_id: Option<&str>,
        request_type: TerminalStateRequestType,
        max_chars: usize,
    ) -> TerminalStateResponse {
        self.request_terminal_state_with_payload(
            conversation_id,
            terminal_id,
            request_type,
            max_chars,
            None,
        )
        .await
    }

    async fn request_terminal_state_with_payload(
        &self,
        conversation_id: &str,
        terminal_id: Option<&str>,
        request_type: TerminalStateRequestType,
        max_chars: usize,
        writeback_payload: Option<TerminalDraftWritebackPayload>,
    ) -> TerminalStateResponse {
        let target = self
            .resolve_terminal_target(conversation_id, terminal_id)
            .await;
        let Some(terminal_id) = target.terminal_id.clone() else {
            return target.unavailable_state_response(request_type);
        };
        if target.resolution == TerminalTargetResolution::Ambiguous
            || target.resolution == TerminalTargetResolution::Missing
            || target.reason.is_some()
        {
            return target.unavailable_state_response(request_type);
        }
        let Some(terminal) = self.get_terminal(&terminal_id).await else {
            return unavailable_terminal_state_with_resolution(
                request_type,
                &terminal_id,
                "Terminal is closed or unavailable",
                target.resolution,
                &target.candidates,
            );
        };
        if request_type == TerminalStateRequestType::DraftWriteback && writeback_payload.is_none() {
            return unavailable_terminal_state_with_resolution(
                request_type,
                &terminal_id,
                "Draft write-back request is missing its payload",
                target.resolution,
                &target.candidates,
            );
        }

        let request_id = Uuid::new_v4().to_string();
        let max_chars = match request_type {
            TerminalStateRequestType::Screen => max_chars.clamp(1, 40_000),
            TerminalStateRequestType::Selection | TerminalStateRequestType::DraftWriteback => {
                max_chars.clamp(1, 16_000)
            }
        };
        let (sender, receiver) = oneshot::channel();
        let writeback_mode = writeback_payload.as_ref().map(|payload| payload.mode);
        self.pending_terminal_state_requests.lock().await.insert(
            request_id.clone(),
            PendingTerminalStateRequest {
                terminal_id: terminal_id.clone(),
                request_type,
                resolution: target.resolution,
                candidates: target.candidates.clone(),
                max_chars,
                writeback_mode,
                sender,
            },
        );

        let handle = self.app_handle.read().await.clone();
        let Some(handle) = handle else {
            self.pending_terminal_state_requests
                .lock()
                .await
                .remove(&request_id);
            return unavailable_terminal_state_with_resolution(
                request_type,
                &terminal_id,
                "Terminal-state bridge is unavailable because the frontend handle is missing",
                target.resolution,
                &target.candidates,
            );
        };
        let event = TerminalStateRequestEvent {
            request_id: request_id.clone(),
            conversation_id: conversation_id.to_string(),
            terminal_id: terminal_id.clone(),
            terminal_shell: Some(terminal.shell.clone()),
            request_type,
            max_chars,
            selected_text: writeback_payload
                .as_ref()
                .map(|payload| payload.selected_text.clone()),
            replacement_text: writeback_payload
                .as_ref()
                .map(|payload| payload.replacement_text.clone()),
            writeback_mode,
        };
        if let Err(error) = handle.emit("terminal-state-request", event) {
            self.pending_terminal_state_requests
                .lock()
                .await
                .remove(&request_id);
            return unavailable_terminal_state_with_resolution(
                request_type,
                &terminal_id,
                &format!("Terminal-state bridge could not reach the frontend: {error}"),
                target.resolution,
                &target.candidates,
            );
        }

        match tokio::time::timeout(std::time::Duration::from_millis(1_500), receiver).await {
            Ok(Ok(response)) => response,
            Ok(Err(_)) => {
                self.pending_terminal_state_requests
                    .lock()
                    .await
                    .remove(&request_id);
                unavailable_terminal_state_with_resolution(
                    request_type,
                    &terminal_id,
                    "Terminal state request was cancelled",
                    target.resolution,
                    &target.candidates,
                )
            }
            Err(_) => {
                self.pending_terminal_state_requests
                    .lock()
                    .await
                    .remove(&request_id);
                unavailable_terminal_state_with_resolution(
                    request_type,
                    &terminal_id,
                    "Terminal-state bridge could not reach the frontend within 1500 ms",
                    target.resolution,
                    &target.candidates,
                )
            }
        }
    }

    /// Record a debounced screen-change event reported by the frontend xterm
    /// bridge. The event becomes the terminal's latest change (so a late
    /// subscriber can still see it) and is broadcast to current subscribers.
    /// Returns `false` when the terminal is unknown. The frontend is the
    /// source of screen changes, so nothing is emitted back to it.
    pub async fn report_terminal_screen_change(&self, event: TerminalScreenChangeEvent) -> bool {
        if !self.terminals.read().await.contains_key(&event.terminal_id) {
            return false;
        }
        self.latest_screen_changes
            .write()
            .await
            .insert(event.terminal_id.clone(), event.clone());
        if let Some(sender) = self.screen_changes.read().await.get(&event.terminal_id) {
            let _ = sender.send(event);
        }
        true
    }

    /// Wait for the next debounced screen-change event on a terminal owned by
    /// `conversation_id`. Mirrors `read_terminal`'s target resolution and
    /// ownership filtering: an unowned or missing terminal reports
    /// `Missing`, several candidates without focus report `Ambiguous`. Returns
    /// as soon as a change event arrives after subscription, or an honest
    /// `Timeout` once `timeout_ms` (capped at 10 s) elapses. The result is a
    /// signal only — fetch the screen with `request_terminal_screen`.
    pub async fn wait_for_terminal_change(
        &self,
        conversation_id: &str,
        terminal_id: Option<&str>,
        timeout_ms: u64,
    ) -> TerminalScreenChangeWaitResult {
        let target = self
            .resolve_terminal_target(conversation_id, terminal_id)
            .await;
        if target.resolution == TerminalTargetResolution::Ambiguous {
            return TerminalScreenChangeWaitResult {
                terminal_id: None,
                status: TerminalScreenChangeStatus::Ambiguous,
                resolution: target.resolution,
                candidates: target.candidates,
                reason: target.reason,
                fingerprint: None,
                changed_at_ms: None,
            };
        }
        let Some(terminal_id) = target.terminal_id.clone() else {
            return TerminalScreenChangeWaitResult {
                terminal_id: None,
                status: TerminalScreenChangeStatus::Missing,
                resolution: target.resolution,
                candidates: target.candidates,
                reason: target.reason,
                fingerprint: None,
                changed_at_ms: None,
            };
        };

        let wait_duration = std::time::Duration::from_millis(timeout_ms.min(10_000));
        let mut receiver = match self
            .screen_changes
            .read()
            .await
            .get(&terminal_id)
            .map(|sender| sender.subscribe())
        {
            Some(receiver) => receiver,
            None => {
                return TerminalScreenChangeWaitResult {
                    terminal_id: Some(terminal_id),
                    status: TerminalScreenChangeStatus::Missing,
                    resolution: target.resolution,
                    candidates: target.candidates,
                    reason: Some("Terminal has no screen-change channel".to_string()),
                    fingerprint: None,
                    changed_at_ms: None,
                }
            }
        };

        match tokio::time::timeout(wait_duration, receiver.recv()).await {
            Ok(Ok(event)) => TerminalScreenChangeWaitResult {
                terminal_id: Some(terminal_id),
                status: TerminalScreenChangeStatus::Changed,
                resolution: target.resolution,
                candidates: target.candidates,
                reason: None,
                fingerprint: Some(event.fingerprint),
                changed_at_ms: Some(event.changed_at_ms),
            },
            Ok(Err(_)) => TerminalScreenChangeWaitResult {
                terminal_id: Some(terminal_id),
                status: TerminalScreenChangeStatus::Missing,
                resolution: target.resolution,
                candidates: target.candidates,
                reason: Some("Terminal screen-change channel closed".to_string()),
                fingerprint: None,
                changed_at_ms: None,
            },
            Err(_) => TerminalScreenChangeWaitResult {
                terminal_id: Some(terminal_id),
                status: TerminalScreenChangeStatus::Timeout,
                resolution: target.resolution,
                candidates: target.candidates,
                reason: Some(format!(
                    "No screen change within {} ms",
                    wait_duration.as_millis()
                )),
                fingerprint: None,
                changed_at_ms: None,
            },
        }
    }

    pub async fn resolve_terminal_state_request(
        &self,
        request_id: &str,
        mut response: TerminalStateResponse,
    ) -> bool {
        let pending = self
            .pending_terminal_state_requests
            .lock()
            .await
            .remove(request_id);
        let Some(pending) = pending else {
            return false;
        };
        let (response_type, terminal_id) = match &response {
            TerminalStateResponse::Screen { snapshot } => {
                (TerminalStateRequestType::Screen, &snapshot.terminal_id)
            }
            TerminalStateResponse::Selection { selection } => {
                (TerminalStateRequestType::Selection, &selection.terminal_id)
            }
            TerminalStateResponse::DraftWriteback { result } => {
                (TerminalStateRequestType::DraftWriteback, &result.terminal_id)
            }
        };
        if response_type != pending.request_type || terminal_id != &pending.terminal_id {
            let mut unavailable = unavailable_terminal_state_with_resolution(
                pending.request_type,
                &pending.terminal_id,
                "Terminal state response did not match its request",
                pending.resolution,
                &pending.candidates,
            );
            set_terminal_state_bridge_reached(&mut unavailable, true);
            if let TerminalStateResponse::DraftWriteback { result } = &mut unavailable {
                result.mode = pending.writeback_mode;
            }
            let _ = pending.sender.send(unavailable);
            return false;
        }

        match &mut response {
            TerminalStateResponse::Screen { snapshot } => {
                snapshot.viewport_text = truncate_chars(
                    &snapshot.viewport_text,
                    pending.max_chars,
                    &mut snapshot.truncated,
                );
                snapshot.captured_at =
                    truncate_chars(&snapshot.captured_at, 64, &mut snapshot.truncated);
                if let Some(reason) = snapshot.reason.as_mut() {
                    *reason = truncate_chars(reason, 512, &mut snapshot.truncated);
                }
                if let Some(active_buffer) = snapshot.active_buffer.as_mut() {
                    *active_buffer = truncate_chars(active_buffer, 32, &mut snapshot.truncated);
                }
                if let Some(selection) = snapshot.selection.as_mut() {
                    if selection.chars().count() > 4_096 {
                        *selection = truncate_chars(selection, 4_096, &mut snapshot.truncated);
                    }
                }
            }
            TerminalStateResponse::Selection { selection } => {
                if let Some(selected_text) = selection.selection.as_ref() {
                    selection.selection = Some(truncate_chars(
                        selected_text,
                        pending.max_chars,
                        &mut selection.truncated,
                    ));
                }
                selection.captured_at =
                    truncate_chars(&selection.captured_at, 64, &mut selection.truncated);
                if let Some(shell) = selection.terminal_shell.as_mut() {
                    *shell = truncate_chars(shell, 128, &mut selection.truncated);
                }
                if let Some(reason) = selection.reason.as_mut() {
                    *reason = truncate_chars(reason, 512, &mut selection.truncated);
                }
                if selection.status == TerminalScreenStatus::Unavailable {
                    selection.selection = None;
                    selection.has_selection = None;
                } else if let Some(selected_text) = selection.selection.as_ref() {
                    selection.has_selection = Some(!selected_text.is_empty());
                } else {
                    selection.status = TerminalScreenStatus::Unavailable;
                    selection.has_selection = None;
                    selection.reason = Some(
                        "Frontend did not provide the current selection state".to_string(),
                    );
                }
            }
            TerminalStateResponse::DraftWriteback { result } => {
                result.bridge_reached = true;
                if let Some(reason) = result.reason.as_mut() {
                    let mut truncated = false;
                    *reason = truncate_chars(reason, 512, &mut truncated);
                }
                result.mode = pending.writeback_mode.or(result.mode);
            }
        }
        set_terminal_state_resolution(
            &mut response,
            pending.resolution,
            &pending.candidates,
        );
        set_terminal_state_bridge_reached(&mut response, true);
        pending.sender.send(response).is_ok()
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
        drop(terminals);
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
mod tests {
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
            TerminalStateResponse::Screen { .. } => panic!("expected selection response"),
            TerminalStateResponse::DraftWriteback { .. } => {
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
            TerminalStateResponse::Screen { .. } => panic!("expected unavailable selection"),
            TerminalStateResponse::DraftWriteback { .. } => {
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
            TerminalStateResponse::Screen { .. } | TerminalStateResponse::Selection { .. } => {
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
            | TerminalStateResponse::DraftWriteback { .. } => {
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
}
