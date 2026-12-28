//! Terminal mode tracking (DECCKM, alternate buffer, bracketed paste, mouse)
//! and mode-aware semantic key encoding for interactive TUI control.

use serde::{Deserialize, Serialize};

fn default_mouse_tracking() -> String {
    "none".to_string()
}

/// Live terminal input/buffer modes relevant to interactive TUI keystroke
/// encoding and safety preconditions.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TerminalModes {
    #[serde(default)]
    pub application_cursor_keys: bool,
    #[serde(default)]
    pub application_keypad: bool,
    #[serde(default)]
    pub bracketed_paste: bool,
    #[serde(default)]
    pub alternate_buffer: bool,
    #[serde(default = "default_mouse_tracking")]
    pub mouse_tracking: String,
}

impl Default for TerminalModes {
    fn default() -> Self {
        Self {
            application_cursor_keys: false,
            application_keypad: false,
            bracketed_paste: false,
            alternate_buffer: false,
            mouse_tracking: default_mouse_tracking(),
        }
    }
}

impl TerminalModes {
    pub fn active_buffer_name(&self) -> &'static str {
        if self.alternate_buffer {
            "alternate"
        } else {
            "normal"
        }
    }
}

/// Semantic shell prompt/command phase tracked from OSC 133 sequences.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TerminalShellPhase {
    #[default]
    Unknown,
    Prompt,
    Input,
    Running,
    CommandFinished,
}

/// Live shell integration state tracked from OSC 133 (`133;A/B/C/D`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct TerminalShellState {
    #[serde(default)]
    pub phase: TerminalShellPhase,
    #[serde(default)]
    pub last_exit_code: Option<i32>,
    #[serde(default)]
    pub command_count: u64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TerminalShellEventKind {
    PromptStart,
    InputStart,
    CommandStart,
    CommandFinished,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TerminalShellEvent {
    pub kind: TerminalShellEventKind,
    pub exit_code: Option<i32>,
    pub timestamp_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ParserState {
    Normal,
    Esc,
    Csi { private: bool, params: String },
    Osc { buf: String },
    OscEsc { buf: String },
}

/// Streaming VT/DECSET + OSC 133 tracker fed by PTY output chunks.
///
/// Tracks terminal modes and shell lifecycle events across arbitrary chunk
/// boundaries so `write_terminal` can encode semantic keys (e.g. `Up` →
/// `\x1bOA` in DECCKM vs `\x1b[A` in normal mode), enforce `ExpectBuffer`,
/// and let `watch_terminal` wake on `OSC 133;D` exit codes with zero frontend
/// round-trip latency.
#[derive(Debug, Clone)]
pub struct TerminalModeTracker {
    modes: TerminalModes,
    shell_state: TerminalShellState,
    state: ParserState,
}

impl Default for TerminalModeTracker {
    fn default() -> Self {
        Self {
            modes: TerminalModes::default(),
            shell_state: TerminalShellState::default(),
            state: ParserState::Normal,
        }
    }
}

impl TerminalModeTracker {
    pub fn modes(&self) -> TerminalModes {
        self.modes.clone()
    }

    pub fn shell_state(&self) -> TerminalShellState {
        self.shell_state.clone()
    }

    pub fn feed(&mut self, chunk: &str) -> Vec<TerminalShellEvent> {
        let mut events = Vec::new();
        for byte in chunk.bytes() {
            match &mut self.state {
                ParserState::Normal => {
                    if byte == 0x1b {
                        self.state = ParserState::Esc;
                    }
                }
                ParserState::Esc => match byte {
                    b'[' => {
                        self.state = ParserState::Csi {
                            private: false,
                            params: String::new(),
                        };
                    }
                    b']' => {
                        self.state = ParserState::Osc { buf: String::new() };
                    }
                    b'=' => {
                        self.modes.application_keypad = true;
                        self.state = ParserState::Normal;
                    }
                    b'>' => {
                        self.modes.application_keypad = false;
                        self.state = ParserState::Normal;
                    }
                    b'c' => {
                        self.modes = TerminalModes::default();
                        self.shell_state = TerminalShellState::default();
                        self.state = ParserState::Normal;
                    }
                    0x1b => {
                        self.state = ParserState::Esc;
                    }
                    _ => {
                        self.state = ParserState::Normal;
                    }
                },
                ParserState::Csi { private, params } => match byte {
                    b'?' if params.is_empty() && !*private => {
                        *private = true;
                    }
                    b'0'..=b'9' | b';' => {
                        if params.len() < 64 {
                            params.push(byte as char);
                        } else {
                            self.state = ParserState::Normal;
                        }
                    }
                    b'h' | b'l' => {
                        let enable = byte == b'h';
                        if *private {
                            let param_copy = std::mem::take(params);
                            self.apply_decset(&param_copy, enable);
                        }
                        self.state = ParserState::Normal;
                    }
                    0x20..=0x2f => {
                        // Intermediate CSI bytes; keep scanning until final byte.
                    }
                    0x40..=0x7e => {
                        self.state = ParserState::Normal;
                    }
                    0x1b => {
                        self.state = ParserState::Esc;
                    }
                    _ => {
                        self.state = ParserState::Normal;
                    }
                },
                ParserState::Osc { buf } => match byte {
                    0x07 => {
                        let payload = std::mem::take(buf);
                        if let Some(event) = self.apply_osc(&payload) {
                            events.push(event);
                        }
                        self.state = ParserState::Normal;
                    }
                    0x1b => {
                        let payload = std::mem::take(buf);
                        self.state = ParserState::OscEsc { buf: payload };
                    }
                    _ => {
                        if buf.len() < 128 && byte.is_ascii() {
                            buf.push(byte as char);
                        } else if buf.len() >= 128 {
                            self.state = ParserState::Normal;
                        }
                    }
                },
                ParserState::OscEsc { buf } => match byte {
                    b'\\' => {
                        let payload = std::mem::take(buf);
                        if let Some(event) = self.apply_osc(&payload) {
                            events.push(event);
                        }
                        self.state = ParserState::Normal;
                    }
                    0x1b => {
                        self.state = ParserState::Esc;
                    }
                    _ => {
                        self.state = ParserState::Normal;
                    }
                },
            }
        }
        events
    }

    fn apply_osc(&mut self, payload: &str) -> Option<TerminalShellEvent> {
        let rest = payload.strip_prefix("133;")?;
        let mut parts = rest.split(';');
        let marker = parts.next()?.trim();
        let now_ms = chrono::Utc::now().timestamp_millis().max(0) as u64;
        match marker {
            "A" => {
                self.shell_state.phase = TerminalShellPhase::Prompt;
                Some(TerminalShellEvent {
                    kind: TerminalShellEventKind::PromptStart,
                    exit_code: None,
                    timestamp_ms: now_ms,
                })
            }
            "B" => {
                self.shell_state.phase = TerminalShellPhase::Input;
                Some(TerminalShellEvent {
                    kind: TerminalShellEventKind::InputStart,
                    exit_code: None,
                    timestamp_ms: now_ms,
                })
            }
            "C" => {
                self.shell_state.phase = TerminalShellPhase::Running;
                self.shell_state.command_count = self.shell_state.command_count.saturating_add(1);
                Some(TerminalShellEvent {
                    kind: TerminalShellEventKind::CommandStart,
                    exit_code: None,
                    timestamp_ms: now_ms,
                })
            }
            "D" => {
                let exit_code = parts.next().and_then(|s| s.trim().parse::<i32>().ok());
                self.shell_state.phase = TerminalShellPhase::CommandFinished;
                self.shell_state.last_exit_code = exit_code;
                Some(TerminalShellEvent {
                    kind: TerminalShellEventKind::CommandFinished,
                    exit_code,
                    timestamp_ms: now_ms,
                })
            }
            _ => None,
        }
    }

    fn apply_decset(&mut self, params: &str, enable: bool) {
        for part in params.split(';') {
            let Ok(code) = part.parse::<u16>() else {
                continue;
            };
            match code {
                1 => self.modes.application_cursor_keys = enable,
                66 => self.modes.application_keypad = enable,
                2004 => self.modes.bracketed_paste = enable,
                47 | 1047 | 1049 => self.modes.alternate_buffer = enable,
                9 => {
                    self.modes.mouse_tracking = if enable {
                        "x10".to_string()
                    } else {
                        "none".to_string()
                    };
                }
                1000 => {
                    self.modes.mouse_tracking = if enable {
                        "vt200".to_string()
                    } else {
                        "none".to_string()
                    };
                }
                1002 => {
                    self.modes.mouse_tracking = if enable {
                        "drag".to_string()
                    } else {
                        "none".to_string()
                    };
                }
                1003 => {
                    self.modes.mouse_tracking = if enable {
                        "any".to_string()
                    } else {
                        "none".to_string()
                    };
                }
                _ => {}
            }
        }
    }
}

/// Encode a single semantic key name (e.g. `"Up"`, `"Enter"`, `"Ctrl+c"`,
/// `"Alt+Backspace"`, or a single character like `"w"`) into PTY bytes using
/// the terminal's active cursor-key mode (`DECCKM`).
pub fn encode_semantic_key(key: &str, modes: &TerminalModes) -> Result<String, String> {
    if key.is_empty() {
        return Err("Empty key name in Keys array".to_string());
    }

    // Single literal character (preserving exact case, e.g. "w", "W", ":", "/").
    if key.chars().count() == 1 {
        return Ok(key.to_string());
    }

    let trimmed = key.trim();
    if trimmed.is_empty() {
        return Err("Blank key name in Keys array; use \"Space\" for space".to_string());
    }

    // Alt / Meta prefix (e.g. "Alt+x", "Alt+Enter", "M-f").
    if let Some(rest) = strip_prefix_ci(trimmed, "alt+")
        .or_else(|| strip_prefix_ci(trimmed, "meta+"))
        .or_else(|| strip_prefix_ci(trimmed, "m-"))
    {
        if rest.is_empty() {
            return Err(format!("Incomplete Alt key combination: {key:?}"));
        }
        let inner = encode_semantic_key(rest, modes)?;
        return Ok(format!("\x1b{inner}"));
    }

    // Ctrl prefix (e.g. "Ctrl+c", "Control+d", "C-a").
    if let Some(rest) = strip_prefix_ci(trimmed, "ctrl+")
        .or_else(|| strip_prefix_ci(trimmed, "control+"))
        .or_else(|| strip_prefix_ci(trimmed, "c-"))
    {
        return encode_ctrl_key(rest, key);
    }

    let lower = trimmed.to_ascii_lowercase();
    let app_cursor = modes.application_cursor_keys;

    let encoded = match lower.as_str() {
        "up" | "arrowup" => {
            if app_cursor {
                "\x1bOA"
            } else {
                "\x1b[A"
            }
        }
        "down" | "arrowdown" => {
            if app_cursor {
                "\x1bOB"
            } else {
                "\x1b[B"
            }
        }
        "right" | "arrowright" => {
            if app_cursor {
                "\x1bOC"
            } else {
                "\x1b[C"
            }
        }
        "left" | "arrowleft" => {
            if app_cursor {
                "\x1bOD"
            } else {
                "\x1b[D"
            }
        }
        "home" => {
            if app_cursor {
                "\x1bOH"
            } else {
                "\x1b[H"
            }
        }
        "end" => {
            if app_cursor {
                "\x1bOF"
            } else {
                "\x1b[F"
            }
        }
        "pageup" | "pgup" => "\x1b[5~",
        "pagedown" | "pgdn" | "pgdown" => "\x1b[6~",
        "insert" | "ins" => "\x1b[2~",
        "delete" | "del" => "\x1b[3~",
        "enter" | "return" | "cr" => "\r",
        "tab" => "\t",
        "shift+tab" | "backtab" | "btab" => "\x1b[Z",
        "escape" | "esc" => "\x1b",
        "backspace" | "bs" => "\x7f",
        "space" => " ",
        "f1" => "\x1bOP",
        "f2" => "\x1bOQ",
        "f3" => "\x1bOR",
        "f4" => "\x1bOS",
        "f5" => "\x1b[15~",
        "f6" => "\x1b[17~",
        "f7" => "\x1b[18~",
        "f8" => "\x1b[19~",
        "f9" => "\x1b[20~",
        "f10" => "\x1b[21~",
        "f11" => "\x1b[23~",
        "f12" => "\x1b[24~",
        _ => {
            return Err(format!(
                "Unknown key name {key:?}. Supported keys include Up, Down, Left, Right, Enter, Tab, Shift+Tab, Escape, Backspace, Delete, Home, End, PageUp, PageDown, Space, F1-F12, Ctrl+<key>, Alt+<key>, or a single character."
            ));
        }
    };

    Ok(encoded.to_string())
}

pub fn encode_semantic_keys(
    keys: &[String],
    modes: &TerminalModes,
    max_bytes: usize,
) -> Result<String, String> {
    let mut output = String::new();
    for key in keys {
        let encoded = encode_semantic_key(key, modes)?;
        if output.len().saturating_add(encoded.len()) > max_bytes {
            return Err(format!(
                "Encoded terminal input exceeds the {max_bytes}-byte limit"
            ));
        }
        output.push_str(&encoded);
    }
    Ok(output)
}

pub const MAX_SINGLE_WAIT_MS: u64 = 10_000;
pub const MAX_TOTAL_WAIT_MS: u64 = 30_000;

/// Parsed step in a paced `Keys` sequence (e.g. `["p", "Wait:300ms", "Up"]`
/// or `["p", "Until:@@5:5:12:12;timeout=4000ms", "Up", "p"]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalInputStep {
    Keys(Vec<String>),
    WaitMs(u64),
    WaitUntil {
        pattern: String,
        timeout_ms: u64,
        row_start: Option<u16>,
        row_end: Option<u16>,
        col_start: Option<u16>,
        col_end: Option<u16>,
    },
}

pub const DEFAULT_INLINE_UNTIL_TIMEOUT_MS: u64 = 5_000;
pub const MIN_INLINE_UNTIL_TIMEOUT_MS: u64 = 50;

fn parse_duration_ms(raw: &str, label: &str) -> Result<u64, String> {
    let val = raw.trim();
    if let Some(ms_str) = strip_suffix_ci(val, "ms") {
        ms_str
            .trim()
            .parse::<u64>()
            .map_err(|_| format!("Invalid {label} duration {raw:?}; expected integer milliseconds"))
    } else if let Some(s_str) = strip_suffix_ci(val, "s") {
        s_str
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v >= 0.0)
            .map(|secs| (secs * 1000.0).round() as u64)
            .ok_or_else(|| format!("Invalid {label} duration {raw:?}; expected non-negative seconds"))
    } else {
        val.parse::<u64>()
            .map_err(|_| format!("Invalid {label} duration {raw:?}; expected <ms>ms or <s>s"))
    }
}

/// Parse an inline `Until:<pattern>` or `WaitUntil:<pattern>` token inside `Keys`.
/// Supports optional trailing `@r0:r1:c0:c1` (or `@r0:r1`) region bounds and
/// optional `;timeout=<ms>ms` / `;timeout=<s>s` (e.g. `Until:@@5:5:12:12;timeout=3000ms`).
/// Returns `None` if `key` is not an inline `Until:`/`WaitUntil:` token.
pub fn parse_until_token(key: &str) -> Option<Result<TerminalInputStep, String>> {
    let trimmed = key.trim();
    let mut rest = strip_prefix_ci(trimmed, "until:")
        .or_else(|| strip_prefix_ci(trimmed, "waituntil:"))?;

    let mut timeout_ms = DEFAULT_INLINE_UNTIL_TIMEOUT_MS;
    if let Some(semi_idx) = rest.rfind(';') {
        let suffix = rest[semi_idx + 1..].trim();
        if let Some(tval) = strip_prefix_ci(suffix, "timeout=") {
            match parse_duration_ms(tval, "Until timeout") {
                Ok(ms) if (MIN_INLINE_UNTIL_TIMEOUT_MS..=MAX_SINGLE_WAIT_MS).contains(&ms) => {
                    timeout_ms = ms;
                    rest = &rest[..semi_idx];
                }
                Ok(ms) => {
                    return Some(Err(format!(
                        "Until timeout {key:?} ({ms} ms) must be between {MIN_INLINE_UNTIL_TIMEOUT_MS} and {MAX_SINGLE_WAIT_MS} ms"
                    )));
                }
                Err(e) => return Some(Err(e)),
            }
        }
    }

    let mut row_start = None;
    let mut row_end = None;
    let mut col_start = None;
    let mut col_end = None;
    if let Some(at_idx) = rest.rfind('@') {
        let candidate = &rest[at_idx + 1..];
        let parts: Vec<&str> = candidate.split(':').collect();
        if (parts.len() == 2 || parts.len() == 4)
            && parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        {
            let parsed: Result<Vec<u16>, _> = parts.iter().map(|p| p.parse::<u16>()).collect();
            match parsed {
                Ok(nums) if nums.len() == 2 => {
                    row_start = Some(nums[0]);
                    row_end = Some(nums[1]);
                    rest = &rest[..at_idx];
                }
                Ok(nums) if nums.len() == 4 => {
                    row_start = Some(nums[0]);
                    row_end = Some(nums[1]);
                    col_start = Some(nums[2]);
                    col_end = Some(nums[3]);
                    rest = &rest[..at_idx];
                }
                _ => {
                    return Some(Err(format!(
                        "Invalid Until region bounds in {key:?}; expected @rowStart:rowEnd[:colStart:colEnd]"
                    )));
                }
            }
        }
    }

    if rest.is_empty() {
        return Some(Err(format!(
            "Incomplete Until step {key:?}; expected Until:<pattern>[@r0:r1[:c0:c1]][;timeout=<ms>ms]"
        )));
    }

    Some(Ok(TerminalInputStep::WaitUntil {
        pattern: rest.to_string(),
        timeout_ms,
        row_start,
        row_end,
        col_start,
        col_end,
    }))
}

/// Parse a `Wait:<duration>` or `Sleep:<duration>` token (e.g. `"Wait:250ms"`,
/// `"Wait:250"`, `"Wait:1.5s"`). Returns `None` if `key` is not a wait token.
pub fn parse_wait_token(key: &str) -> Option<Result<u64, String>> {
    let trimmed = key.trim();
    let rest = strip_prefix_ci(trimmed, "wait:").or_else(|| strip_prefix_ci(trimmed, "sleep:"))?;
    let val = rest.trim();
    if val.is_empty() {
        return Some(Err(format!(
            "Incomplete wait step {key:?}; expected Wait:<ms>ms or Wait:<secs>s (e.g. Wait:300ms)"
        )));
    }
    let ms_result = if let Some(ms_str) = strip_suffix_ci(val, "ms") {
        ms_str
            .trim()
            .parse::<u64>()
            .map_err(|_| format!("Invalid wait duration {key:?}; expected integer milliseconds"))
    } else if let Some(s_str) = strip_suffix_ci(val, "s") {
        s_str
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v >= 0.0)
            .map(|secs| (secs * 1000.0).round() as u64)
            .ok_or_else(|| format!("Invalid wait duration {key:?}; expected non-negative seconds"))
    } else {
        val.parse::<u64>().map_err(|_| {
            format!("Invalid wait duration {key:?}; expected Wait:<ms>ms or Wait:<secs>s")
        })
    };
    Some(ms_result.and_then(|ms| {
        if ms > MAX_SINGLE_WAIT_MS {
            Err(format!(
                "Wait step {key:?} ({ms} ms) exceeds per-step limit of {MAX_SINGLE_WAIT_MS} ms"
            ))
        } else {
            Ok(ms)
        }
    }))
}

/// Validate and group a `Keys` array into alternating `Keys` batches and
/// `WaitMs` delays, enforcing `MAX_TOTAL_WAIT_MS` and validating every key name
/// upfront before any byte is written to the PTY.
pub fn split_semantic_key_steps(
    keys: &[String],
    modes: &TerminalModes,
    max_bytes: usize,
) -> Result<Vec<TerminalInputStep>, String> {
    let mut steps: Vec<TerminalInputStep> = Vec::new();
    let mut current_keys: Vec<String> = Vec::new();
    let mut total_wait_ms: u64 = 0;
    let mut total_bytes: usize = 0;

    for key in keys {
        if let Some(wait_res) = parse_wait_token(key) {
            let ms = wait_res?;
            total_wait_ms = total_wait_ms.saturating_add(ms);
            if total_wait_ms > MAX_TOTAL_WAIT_MS {
                return Err(format!(
                    "Total Wait duration ({total_wait_ms} ms) exceeds {MAX_TOTAL_WAIT_MS} ms limit"
                ));
            }
            if !current_keys.is_empty() {
                steps.push(TerminalInputStep::Keys(std::mem::take(&mut current_keys)));
            }
            if ms > 0 {
                steps.push(TerminalInputStep::WaitMs(ms));
            }
        } else if let Some(until_res) = parse_until_token(key) {
            let step = until_res?;
            if let TerminalInputStep::WaitUntil { timeout_ms, .. } = &step {
                total_wait_ms = total_wait_ms.saturating_add(*timeout_ms);
                if total_wait_ms > MAX_TOTAL_WAIT_MS {
                    return Err(format!(
                        "Total Wait/Until duration ({total_wait_ms} ms) exceeds {MAX_TOTAL_WAIT_MS} ms limit"
                    ));
                }
            }
            if !current_keys.is_empty() {
                steps.push(TerminalInputStep::Keys(std::mem::take(&mut current_keys)));
            }
            steps.push(step);
        } else {
            let encoded = encode_semantic_key(key, modes)?;
            total_bytes = total_bytes.saturating_add(encoded.len());
            if total_bytes > max_bytes {
                return Err(format!(
                    "Encoded terminal input exceeds the {max_bytes}-byte limit"
                ));
            }
            current_keys.push(key.clone());
        }
    }
    if !current_keys.is_empty() {
        steps.push(TerminalInputStep::Keys(current_keys));
    }
    Ok(steps)
}

/// Strip ANSI CSI, OSC, and 2-byte ESC escape sequences from raw PTY output so
/// pattern matching can match colored shell logs cleanly.
pub fn strip_ansi_escapes(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\x1b' {
            out.push(ch);
            continue;
        }
        match chars.peek().copied() {
            Some('[') => {
                chars.next();
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            }
            Some(']') => {
                chars.next();
                while let Some(c) = chars.next() {
                    if c == '\x07' {
                        break;
                    }
                    if c == '\x1b' && chars.peek() == Some(&'\\') {
                        chars.next();
                        break;
                    }
                }
            }
            Some(_) => {
                chars.next();
            }
            None => {}
        }
    }
    out
}

fn strip_prefix_ci<'a>(value: &'a str, prefix_lower: &str) -> Option<&'a str> {
    if value.len() < prefix_lower.len() || !value.is_char_boundary(prefix_lower.len()) {
        return None;
    }
    if value[..prefix_lower.len()].eq_ignore_ascii_case(prefix_lower) {
        Some(&value[prefix_lower.len()..])
    } else {
        None
    }
}

fn strip_suffix_ci<'a>(value: &'a str, suffix_lower: &str) -> Option<&'a str> {
    if value.len() < suffix_lower.len() {
        return None;
    }
    let start = value.len() - suffix_lower.len();
    if !value.is_char_boundary(start) {
        return None;
    }
    if value[start..].eq_ignore_ascii_case(suffix_lower) {
        Some(&value[..start])
    } else {
        None
    }
}

fn encode_ctrl_key(rest: &str, original: &str) -> Result<String, String> {
    let lower = rest.to_ascii_lowercase();
    if lower == "space" || rest == "@" {
        return Ok("\x00".to_string());
    }
    if rest.len() == 1 {
        let b = rest.as_bytes()[0];
        let control = match b {
            b'a'..=b'z' => Some(b - b'a' + 1),
            b'A'..=b'Z' => Some(b - b'A' + 1),
            b'[' => Some(0x1b),
            b'\\' => Some(0x1c),
            b']' => Some(0x1d),
            b'^' => Some(0x1e),
            b'_' => Some(0x1f),
            b'?' => Some(0x7f),
            _ => None,
        };
        if let Some(code) = control {
            return Ok((code as char).to_string());
        }
    }
    Err(format!(
        "Unsupported Ctrl key combination {original:?}; expected Ctrl+<a-z>, Ctrl+Space, Ctrl+[, Ctrl+\\, Ctrl+], Ctrl+^, Ctrl+_, or Ctrl+?"
    ))
}

/// Produce a short, human-readable label for the Live Keystroke HUD overlay
/// (e.g. `↑`, `:pods ↵`, `Ctrl+C`, `ls -la ↵`).
pub fn format_agent_input_summary(data: Option<&str>, keys: Option<&[String]>) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(raw) = data.filter(|d| !d.is_empty()) {
        let mut rendered = String::new();
        let mut count = 0usize;
        for ch in raw.chars() {
            if count >= 32 {
                rendered.push('…');
                break;
            }
            match ch {
                '\r' | '\n' => rendered.push('↵'),
                '\t' => rendered.push('⇥'),
                '\x1b' => rendered.push_str("Esc"),
                '\x7f' => rendered.push('⌫'),
                c if c.is_control() => {
                    let code = c as u8;
                    if (1..=26).contains(&code) {
                        rendered.push_str(&format!("Ctrl+{}", (b'A' + code - 1) as char));
                    } else {
                        rendered.push_str(&format!("^0x{code:02X}"));
                    }
                }
                c => rendered.push(c),
            }
            count += 1;
        }
        if !rendered.is_empty() {
            parts.push(rendered);
        }
    }
    if let Some(keys) = keys.filter(|k| !k.is_empty()) {
        for key in keys.iter().take(8) {
            parts.push(format_single_key_badge(key));
        }
        if keys.len() > 8 {
            parts.push(format!("+{}", keys.len() - 8));
        }
    }
    parts.join(" ")
}

fn format_single_key_badge(key: &str) -> String {
    if key.chars().count() == 1 {
        return key.to_string();
    }
    if let Some(Ok(ms)) = parse_wait_token(key) {
        return format!("⏱{ms}ms");
    }
    let trimmed = key.trim();
    match trimmed.to_ascii_lowercase().as_str() {
        "up" | "arrowup" => "↑".to_string(),
        "down" | "arrowdown" => "↓".to_string(),
        "left" | "arrowleft" => "←".to_string(),
        "right" | "arrowright" => "→".to_string(),
        "enter" | "return" | "cr" => "↵".to_string(),
        "tab" => "⇥".to_string(),
        "shift+tab" | "backtab" | "btab" => "⇤".to_string(),
        "escape" | "esc" => "Esc".to_string(),
        "backspace" | "bs" => "⌫".to_string(),
        "delete" | "del" => "Del".to_string(),
        "space" => "␣".to_string(),
        _ => trimmed.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracker_tracks_decckm_alternate_buffer_bracketed_paste_and_mouse_across_chunks() {
        let mut tracker = TerminalModeTracker::default();
        assert_eq!(tracker.modes().active_buffer_name(), "normal");
        assert!(!tracker.modes().application_cursor_keys);

        // Split curses smcup + smkx (\x1b[?1049h\x1b[?1h\x1b=) across odd chunk boundaries.
        tracker.feed("hello \x1b");
        tracker.feed("[?104");
        tracker.feed("9;1h\x1b");
        tracker.feed("=\x1b[?2004h\x1b[?1000h");

        let modes = tracker.modes();
        assert!(modes.alternate_buffer);
        assert_eq!(modes.active_buffer_name(), "alternate");
        assert!(modes.application_cursor_keys);
        assert!(modes.application_keypad);
        assert!(modes.bracketed_paste);
        assert_eq!(modes.mouse_tracking, "vt200");

        // Disable DECCKM and alternate screen (rmkx + rmcup).
        tracker.feed("\x1b[?1l\x1b>\x1b[?1049l\x1b[?1000l");
        let modes = tracker.modes();
        assert!(!modes.alternate_buffer);
        assert_eq!(modes.active_buffer_name(), "normal");
        assert!(!modes.application_cursor_keys);
        assert!(!modes.application_keypad);
        assert!(modes.bracketed_paste);
        assert_eq!(modes.mouse_tracking, "none");

        // Full reset (RIS: ESC c) clears remaining modes.
        tracker.feed("\x1bc");
        assert_eq!(tracker.modes(), TerminalModes::default());
    }

    #[test]
    fn semantic_keys_adapt_arrows_and_home_end_to_decckm() {
        let normal = TerminalModes::default();
        let app = TerminalModes {
            application_cursor_keys: true,
            ..TerminalModes::default()
        };

        assert_eq!(
            encode_semantic_keys(
                &[
                    "Up".into(),
                    "Down".into(),
                    "Left".into(),
                    "Right".into(),
                    "Home".into(),
                    "End".into()
                ],
                &normal,
                1024
            )
            .unwrap(),
            "\x1b[A\x1b[B\x1b[D\x1b[C\x1b[H\x1b[F"
        );

        assert_eq!(
            encode_semantic_keys(
                &[
                    "Up".into(),
                    "Down".into(),
                    "Left".into(),
                    "Right".into(),
                    "Home".into(),
                    "End".into()
                ],
                &app,
                1024
            )
            .unwrap(),
            "\x1bOA\x1bOB\x1bOD\x1bOC\x1bOH\x1bOF"
        );
    }

    #[test]
    fn semantic_keys_encode_controls_modifiers_function_keys_and_literals() {
        let modes = TerminalModes::default();
        assert_eq!(
            encode_semantic_keys(
                &[
                    "Enter".into(),
                    "Tab".into(),
                    "Shift+Tab".into(),
                    "Escape".into(),
                    "Backspace".into(),
                    "Ctrl+c".into(),
                    "Ctrl+Space".into(),
                    "Alt+x".into(),
                    "F1".into(),
                    "F12".into(),
                    "W".into(),
                ],
                &modes,
                1024
            )
            .unwrap(),
            "\r\t\x1b[Z\x1b\x7f\x03\x00\x1bx\x1bOP\x1b[24~W"
        );

        assert!(encode_semantic_key("NotARealKey", &modes).is_err());
        assert!(encode_semantic_key("Ctrl+9", &modes).is_err());
    }

    #[test]
    fn tracker_parses_osc_133_shell_integration_with_bel_and_st_across_chunks() {
        let mut tracker = TerminalModeTracker::default();
        assert_eq!(tracker.shell_state().phase, TerminalShellPhase::Unknown);

        // Prompt start (BEL terminated) + input start + command start (split across chunks)
        let e1 = tracker.feed("\x1b]133;A\x07$ \x1b]133;B\x07ls\x1b]133");
        assert_eq!(e1.len(), 2);
        assert_eq!(e1[0].kind, TerminalShellEventKind::PromptStart);
        assert_eq!(e1[1].kind, TerminalShellEventKind::InputStart);

        let e2 = tracker.feed(";C\x1b\\file.txt\n\x1b]133;D;2\x1b\\");
        assert_eq!(e2.len(), 2);
        assert_eq!(e2[0].kind, TerminalShellEventKind::CommandStart);
        assert_eq!(e2[1].kind, TerminalShellEventKind::CommandFinished);
        assert_eq!(e2[1].exit_code, Some(2));

        let state = tracker.shell_state();
        assert_eq!(state.phase, TerminalShellPhase::CommandFinished);
        assert_eq!(state.last_exit_code, Some(2));
        assert_eq!(state.command_count, 1);
    }

    #[test]
    fn format_agent_input_summary_produces_concise_hud_badges() {
        assert_eq!(
            format_agent_input_summary(Some(":pods"), Some(&["Enter".into()])),
            ":pods ↵"
        );
        assert_eq!(
            format_agent_input_summary(None, Some(&["Up".into(), "Down".into(), "Ctrl+c".into()])),
            "↑ ↓ Ctrl+c"
        );
        assert_eq!(
            format_agent_input_summary(None, Some(&["p".into(), "Wait:300ms".into(), "Up".into()])),
            "p ⏱300ms ↑"
        );
    }

    #[test]
    fn wait_tokens_parse_split_steps_and_enforce_limits() {
        assert_eq!(parse_wait_token("Wait:250ms"), Some(Ok(250)));
        assert_eq!(parse_wait_token("wait:1.5s"), Some(Ok(1500)));
        assert_eq!(parse_wait_token("Sleep:500"), Some(Ok(500)));
        assert!(parse_wait_token("Wait:20000ms").unwrap().is_err());
        assert_eq!(parse_wait_token("Up"), None);

        let modes = TerminalModes::default();
        let steps = split_semantic_key_steps(
            &[
                "p".into(),
                "Wait:300ms".into(),
                "Up".into(),
                "Enter".into(),
                "Wait:1s".into(),
                "Left".into(),
            ],
            &modes,
            1024,
        )
        .unwrap();
        assert_eq!(
            steps,
            vec![
                TerminalInputStep::Keys(vec!["p".into()]),
                TerminalInputStep::WaitMs(300),
                TerminalInputStep::Keys(vec!["Up".into(), "Enter".into()]),
                TerminalInputStep::WaitMs(1000),
                TerminalInputStep::Keys(vec!["Left".into()]),
            ]
        );

        // Total wait cap (> 30s) is rejected upfront.
        let too_long = split_semantic_key_steps(
            &[
                "Wait:10s".into(),
                "Wait:10s".into(),
                "Wait:10s".into(),
                "Wait:1s".into(),
            ],
            &modes,
            1024,
        );
        assert!(too_long.is_err());
    }

    #[test]
    fn strip_ansi_escapes_removes_csi_and_osc_codes() {
        assert_eq!(
            strip_ansi_escapes("\x1b[31mERROR:\x1b[0m \x1b]133;C\x07build failed"),
            "ERROR: build failed"
        );
    }

    #[test]
    fn inline_until_tokens_parse_pattern_region_and_timeout() {
        let modes = TerminalModes::default();
        let steps = split_semantic_key_steps(
            &[
                "p".into(),
                "Until:@@5:5:12:12;timeout=3000ms".into(),
                "Up".into(),
                "WaitUntil:\\[y/N\\]@20:23".into(),
                "y".into(),
                "p".into(),
            ],
            &modes,
            1024,
        )
        .unwrap();

        assert_eq!(
            steps,
            vec![
                TerminalInputStep::Keys(vec!["p".into()]),
                TerminalInputStep::WaitUntil {
                    pattern: "@".into(),
                    timeout_ms: 3000,
                    row_start: Some(5),
                    row_end: Some(5),
                    col_start: Some(12),
                    col_end: Some(12),
                },
                TerminalInputStep::Keys(vec!["Up".into()]),
                TerminalInputStep::WaitUntil {
                    pattern: r"\[y/N\]".into(),
                    timeout_ms: DEFAULT_INLINE_UNTIL_TIMEOUT_MS,
                    row_start: Some(20),
                    row_end: Some(23),
                    col_start: None,
                    col_end: None,
                },
                TerminalInputStep::Keys(vec!["y".into(), "p".into()]),
            ]
        );

        // Out-of-bounds timeout and empty pattern fail upfront.
        assert!(parse_until_token("Until:").unwrap().is_err());
        assert!(parse_until_token("Until:READY;timeout=10ms").unwrap().is_err());
        assert!(parse_until_token("Until:READY;timeout=20s").unwrap().is_err());
    }
}
