//! TUI application registry.
//!
//! A runtime-loaded registry of known terminal user interface applications.
//! The agent consults it to know which app it is looking at and what the
//! screen means. Entries can be added, edited, and removed at runtime via
//! the agent tools; the on-disk file lives next to config.toml as
//! tui_registry.json. When the file is absent or corrupt, the compiled-in
//! defaults are used.
//!
//! Detection is a pure function of a screen snapshot plus the registry:
//! patterns are matched against screen lines, the best match wins, and an
//! unknown screen is reported as unknown — never guessed.

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::RwLock;

// ---------------------------------------------------------------------------
// Schema types
// ---------------------------------------------------------------------------

/// One detection pattern: a regex matched against a single screen line,
/// optionally gated by ANSI/xterm foreground color indices on that line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DetectionPattern {
    pub pattern: String,
    /// Higher weight wins when several apps match.
    pub weight: u32,
    /// Optional foreground color indices (from `viewport_colors`). When non-empty,
    /// the matched line must also render with at least one of these color indices.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub colors: Vec<u32>,
}

/// A named input mode within an app (vim normal/insert/visual, k9s
/// search, ...). Consumed by the input-mode detection entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModeDef {
    pub name: String,
    /// Regex matched against a screen line to detect this mode.
    pub detect: String,
}

/// A semantic action mapped to raw keystroke sequences.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeybindingDef {
    pub action: String,
    pub keys: String,
}

/// How a region's 0-based row bounds map onto terminals taller or shorter than
/// the 24-row reference height.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RegionAnchor {
    /// Fixed 0-based row indices from the top of the screen (default).
    #[default]
    Top,
    /// Anchored to the bottom of the screen (offset from row 23 in a 24-row reference).
    Bottom,
    /// Proportionally scaled by `actual_rows / 24` (for full-height dashboards like btop).
    Scale,
}

/// A named screen region with row/column bounds. Bounds are 0-based and
/// inclusive on both ends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegionDef {
    pub name: String,
    pub row_start: u16,
    pub row_end: u16,
    #[serde(default)]
    pub col_start: u16,
    #[serde(default = "default_col_end")]
    pub col_end: u16,
    #[serde(default)]
    pub anchor: RegionAnchor,
}

fn default_col_end() -> u16 {
    u16::MAX
}

/// The extracted text of one screen region.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RegionText {
    pub region: String,
    pub text: String,
}

/// A registered TUI application.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppDef {
    pub name: String,
    pub detection: Vec<DetectionPattern>,
    pub modes: Vec<ModeDef>,
    pub keybindings: Vec<KeybindingDef>,
    pub regions: Vec<RegionDef>,
}

// ---------------------------------------------------------------------------
// Registry
// ---------------------------------------------------------------------------

/// The mutable registry of known TUI applications.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Registry {
    pub apps: Vec<AppDef>,
}

impl Registry {
    /// Load from `tui_registry.json` next to `config.toml`, or return the
    /// compiled-in defaults when the file is absent or unparseable.
    pub fn load() -> Self {
        match registry_path() {
            Some(path) if path.exists() => {
                match std::fs::read_to_string(&path)
                    .and_then(|s| serde_json::from_str::<Registry>(&s).map_err(std::io::Error::other))
                {
                    Ok(r) => r,
                    Err(e) => {
                        tracing::warn!("tui_registry.json unreadable, using defaults: {e}");
                        Self::with_defaults()
                    }
                }
            }
            _ => Self::with_defaults(),
        }
    }

    pub fn with_defaults() -> Self {
        Self {
            apps: default_apps(),
        }
    }

    /// Persist to `tui_registry.json`. Silently does nothing when the path
    /// cannot be resolved.
    pub fn save(&self) {
        if let Some(path) = registry_path() {
            let payload = serde_json::to_string_pretty(self).unwrap_or_default();
            if let Err(e) = crate::fs::write_atomic_sync(&path, payload.as_bytes(), false) {
                tracing::warn!("Failed to write tui_registry.json: {e}");
            }
        }
    }

    pub fn add(&mut self, app: AppDef) -> Result<(), String> {
        if self.apps.iter().any(|a| a.name == app.name) {
            return Err(format!("App '{}' already exists — use update instead", app.name));
        }
        if app.detection.is_empty() {
            return Err("At least one detection pattern is required".into());
        }
        if app.modes.is_empty() {
            return Err("At least one mode is required".into());
        }
        self.apps.push(app);
        Ok(())
    }

    pub fn remove(&mut self, name: &str) -> Result<(), String> {
        let before = self.apps.len();
        self.apps.retain(|a| a.name != name);
        if self.apps.len() == before {
            Err(format!("No app named '{name}' in registry"))
        } else {
            Ok(())
        }
    }

    pub fn get(&self, name: &str) -> Option<&AppDef> {
        self.apps.iter().find(|a| a.name == name)
    }

    /// Replace an existing entry by name.
    pub fn update(&mut self, name: &str, app: AppDef) -> Result<(), String> {
        if app.name != name {
            return Err(format!(
                "Replacement name '{}' does not match target '{}'",
                app.name, name
            ));
        }
        let idx = self.apps.iter().position(|a| a.name == name)
            .ok_or_else(|| format!("No app named '{name}' in registry"))?;
        if app.detection.is_empty() {
            return Err("At least one detection pattern is required".into());
        }
        if app.modes.is_empty() {
            return Err("At least one mode is required".into());
        }
        self.apps[idx] = app;
        Ok(())
    }
}

fn registry_path() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("SUPERGRAVITY_CONFIG_PATH") {
        if !p.is_empty() {
            return Some(PathBuf::from(p).with_file_name("tui_registry.json"));
        }
    }
    ProjectDirs::from("com", "supergravity", "Supergravity")
        .map(|d| d.config_dir().join("tui_registry.json"))
}

// ---------------------------------------------------------------------------
// Compiled-in defaults
// ---------------------------------------------------------------------------

fn dp(pattern: &str, weight: u32) -> DetectionPattern {
    DetectionPattern { pattern: pattern.to_string(), weight, colors: Vec::new() }
}
fn dp_colored(pattern: &str, weight: u32, colors: &[u32]) -> DetectionPattern {
    DetectionPattern { pattern: pattern.to_string(), weight, colors: colors.to_vec() }
}
fn md(name: &str, detect: &str) -> ModeDef {
    ModeDef { name: name.to_string(), detect: detect.to_string() }
}
fn kb(action: &str, keys: &str) -> KeybindingDef {
    KeybindingDef { action: action.to_string(), keys: keys.to_string() }
}
#[cfg(test)]
fn rd(name: &str, row_start: u16, row_end: u16) -> RegionDef {
    RegionDef {
        name: name.to_string(),
        row_start,
        row_end,
        col_start: 0,
        col_end: u16::MAX,
        anchor: RegionAnchor::Top,
    }
}
fn rd_anchored(name: &str, row_start: u16, row_end: u16, anchor: RegionAnchor) -> RegionDef {
    RegionDef {
        name: name.to_string(),
        row_start,
        row_end,
        col_start: 0,
        col_end: u16::MAX,
        anchor,
    }
}

fn default_apps() -> Vec<AppDef> {
    vec![
        AppDef {
            name: "vim".to_string(),
            detection: vec![
                dp(r"--\s*(INSERT|VISUAL|VISUAL BLOCK|REPLACE|COMMAND)\s*--", 4),
                dp(r"\d+,\d+\s+(All|Top|Bot)\s*$", 4),
                dp(r"^:$", 3),
                dp(r"^\s*\d+\s*\|", 2),
                dp(r"^\s*~\s*$", 1),
            ],
            modes: vec![
                md("insert", r"--\s*INSERT\s*--"),
                md("visual", r"--\s*VISUAL(\s+BLOCK)?\s*--"),
                md("replace", r"--\s*REPLACE\s*--"),
                md("command", r"^:"),
                // Catch-all: checked last by detect_mode.
                md("normal", r"^"),
            ],
            regions: vec![
                rd_anchored("status_line", 23, 23, RegionAnchor::Bottom),
                rd_anchored("command_line", 23, 23, RegionAnchor::Bottom),
            ],
            keybindings: vec![
                kb("undo", "u"),
                kb("redo", "\u{12}"),
                kb("save", ":w\r"),
                kb("quit", ":q\r"),
                kb("force_quit", ":q!\r"),
                kb("enter_insert", "i"),
                kb("enter_visual", "v"),
                kb("move_left", "h"),
                kb("move_down", "j"),
                kb("move_up", "k"),
                kb("move_right", "l"),
            ],
        },
        AppDef {
            name: "k9s".to_string(),
            detection: vec![
                // Real k9s 0.51+ top header & resource table chrome.
                dp(r"K9s Rev:\s*v?\d+", 5),
                dp(r"┌─+\s+[a-z0-9._-]+\([^)]*\)\[\d+\]\s+─+┐", 4),
                dp(r"K8s Rev:\s*", 3),
                dp(
                    r"^\s*<(contexts|pods|deployments|services|nodes|namespaces|jobs|cronjobs|ingresses|secrets|configmaps|events|statefulsets|daemonsets|replicasets|pulses|xray)\b[^>]*>\s*$",
                    3,
                ),
                // Color-aware boost for the k9s header Context line (orange/cyan/white in default skin).
                dp_colored(r"^\s*Context:\s+\S+", 2, &[15, 73, 214]),
                // Legacy/synthetic k9s breadcrumb and bar tokens.
                dp(r"<ctx:[^>]*>\s*<cluster:[^>]*>", 3),
                dp(r"<k9s>|k9s>", 2),
                dp(r"<shell>[^<]*</shell>", 2),
                dp(r"<cmd>.*</cmd>|<ctx>", 2),
            ],
            modes: vec![
                md("normal", r"^$"),
                md("search", r"^/$"),
                md("filter", r"^f/"),
            ],
            keybindings: vec![
                kb("quit", "q"),
                kb("search", "/"),
                kb("filter", "/"),
                kb("describe", "d"),
                kb("logs", "l"),
                kb("shell", "s"),
            ],
            regions: vec![
                rd_anchored("breadcrumb", 0, 0, RegionAnchor::Top),
                rd_anchored("resource_table", 1, 21, RegionAnchor::Scale),
                rd_anchored("command_bar", 22, 23, RegionAnchor::Bottom),
            ],
        },
        AppDef {
            name: "btop".to_string(),
            detection: vec![
                // Real btop++ box headers, process table header, and top status bar.
                dp(r"┌─.*(¹cpu|²mem|³net|⁴proc|\[1\]cpu|\[2\]mem|\[3\]net|\[4\]proc)", 5),
                dp(r"Pid:\s+Program:\s+Command:", 4),
                dp(r"Load AVG:\s*\d+\.\d+", 3),
                dp(r"preset\s+\d+.*\d+ms", 3),
                dp_colored(
                    r"┌─.*(cpu|mem|net|proc).*─",
                    3,
                    &[1, 2, 3, 4, 5, 6, 9, 10, 11, 12, 13, 14, 15],
                ),
                // Generic/synthetic btop labels.
                dp(r"btop", 3),
                dp(r"CPU\s*:", 2),
                dp(r"Mem\s*:", 2),
                dp(r"Net\s*:", 2),
                dp(r"F10\s*quit", 1),
            ],
            modes: vec![
                md("normal", r"^$"),
                // btop has no text-input modes; all modes are the same.
            ],
            keybindings: vec![
                kb("quit", "q"),
                kb("help", "h"),
                kb("cpu_graph", "F2"),
                kb("filters", "F4"),
                kb("sort", "F5"),
                kb("trees", "F6"),
            ],
            regions: vec![
                rd_anchored("header", 0, 4, RegionAnchor::Scale),
                rd_anchored("main_view", 5, 21, RegionAnchor::Scale),
                rd_anchored("function_bar", 22, 23, RegionAnchor::Bottom),
            ],
        },
    ]
}

// ---------------------------------------------------------------------------
// Detection
// ---------------------------------------------------------------------------

/// The result of running detection against a screen snapshot.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Detection {
    pub app: Option<AppDef>,
    pub evidence_line: Option<String>,
    pub evidence_pattern: Option<String>,
    pub confidence: Option<u32>,
    pub scanned: Vec<String>,
}

struct Match<'a> {
    app: &'a AppDef,
    line: String,
    pattern: &'a str,
    weight: u32,
}

fn row_has_any_color(color_line: Option<&str>, required: &[u32]) -> bool {
    let Some(line) = color_line else {
        return false;
    };
    if line.trim().is_empty() {
        return false;
    }
    line.split(',')
        .filter_map(|tok| tok.trim().parse::<u32>().ok())
        .any(|c| required.contains(&c))
}

/// Detect which registered TUI app is shown in the given screen text.
pub fn detect_app(registry: &Registry, viewport_text: &str) -> Detection {
    detect_app_with_colors(registry, viewport_text, &[])
}

/// Detect which registered TUI app is shown in the given screen text and
/// per-row foreground color index list (`viewport_colors`).
pub fn detect_app_with_colors(
    registry: &Registry,
    viewport_text: &str,
    viewport_colors: &[String],
) -> Detection {
    let lines: Vec<&str> = viewport_text.lines().collect();
    let mut best: Option<Match> = None;
    let mut best_weight: u32 = 0;

    for app in &registry.apps {
        let mut app_weight: u32 = 0;
        let mut app_match: Option<Match> = None;
        for pattern in &app.detection {
            let regex = match regex::Regex::new(&pattern.pattern) {
                Ok(r) => r,
                Err(_) => continue,
            };
            for (row_idx, line) in lines.iter().enumerate() {
                if !regex.is_match(line) {
                    continue;
                }
                if !pattern.colors.is_empty()
                    && !row_has_any_color(
                        viewport_colors.get(row_idx).map(String::as_str),
                        &pattern.colors,
                    )
                {
                    continue;
                }
                app_weight += pattern.weight;
                if app_match.as_ref().map(|m| pattern.weight > m.weight).unwrap_or(true) {
                    app_match = Some(Match {
                        app,
                        line: (*line).to_string(),
                        pattern: &pattern.pattern,
                        weight: pattern.weight,
                    });
                }
                break;
            }
        }
        if app_weight > best_weight {
            best_weight = app_weight;
            best = app_match;
        }
    }

    match best {
        Some(m) => Detection {
            app: Some(m.app.clone()),
            evidence_line: Some(m.line),
            evidence_pattern: Some(m.pattern.to_string()),
            confidence: Some(best_weight),
            scanned: Vec::new(),
        },
        None => Detection {
            app: None,
            evidence_line: None,
            evidence_pattern: None,
            confidence: None,
            scanned: registry.apps.iter().map(|a| a.name.clone()).collect(),
        },
    }
}

/// The result of detecting an app's input mode from a screen snapshot.
#[derive(Debug, Clone, Serialize)]
pub struct ModeDetection {
    pub app: Option<String>,
    pub mode: Option<String>,
    pub evidence_line: Option<String>,
    pub evidence_pattern: Option<String>,
    pub candidates: Vec<String>,
}

/// Detect the input mode of a registered TUI app from screen text.
pub fn detect_mode(registry: &Registry, viewport_text: &str) -> ModeDetection {
    detect_mode_with_colors(registry, viewport_text, &[])
}

/// Detect the input mode of a registered TUI app from screen text and colors.
pub fn detect_mode_with_colors(
    registry: &Registry,
    viewport_text: &str,
    viewport_colors: &[String],
) -> ModeDetection {
    let app_detection = detect_app_with_colors(registry, viewport_text, viewport_colors);
    let app = match &app_detection.app {
        Some(app) => app,
        None => {
            return ModeDetection { app: None, mode: None, evidence_line: None, evidence_pattern: None, candidates: Vec::new() };
        }
    };

    let lines: Vec<&str> = viewport_text.lines().collect();
    let concrete: Vec<&ModeDef> = app.modes.iter().filter(|m| m.name != "normal").collect();
    let fallback: Vec<&ModeDef> = app.modes.iter().filter(|m| m.name == "normal").collect();
    for mode in concrete.iter().chain(fallback.iter()) {
        let regex = match regex::Regex::new(&mode.detect) {
            Ok(r) => r,
            Err(_) => continue,
        };
        for line in &lines {
            if regex.is_match(line) {
                return ModeDetection {
                    app: Some(app.name.clone()),
                    mode: Some(mode.name.clone()),
                    evidence_line: Some((*line).to_string()),
                    evidence_pattern: Some(mode.detect.clone()),
                    candidates: Vec::new(),
                };
            }
        }
    }

    ModeDetection {
        app: Some(app.name.clone()),
        mode: None,
        evidence_line: None,
        evidence_pattern: None,
        candidates: app.modes.iter().map(|m| m.name.clone()).collect(),
    }
}

/// The result of extracting named regions from a screen snapshot.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RegionExtraction {
    pub app: Option<String>,
    pub regions: Vec<RegionText>,
}

/// Extract the text of every registered region of the app shown in a
/// screen snapshot.
pub fn extract_regions(registry: &Registry, viewport_text: &str, rows: u16, cols: u16) -> RegionExtraction {
    extract_regions_with_colors(registry, viewport_text, &[], rows, cols)
}

/// Extract named regions using color-aware app detection.
pub fn extract_regions_with_colors(
    registry: &Registry,
    viewport_text: &str,
    viewport_colors: &[String],
    _rows: u16,
    cols: u16,
) -> RegionExtraction {
    let app_detection = detect_app_with_colors(registry, viewport_text, viewport_colors);
    let app = match &app_detection.app {
        Some(app) => app,
        None => return RegionExtraction { app: None, regions: Vec::new() },
    };

    let lines: Vec<&str> = viewport_text.lines().collect();
    let row_count = lines.len();
    let mut regions = Vec::new();
    for region in &app.regions {
        if row_count == 0 {
            continue;
        }
        let max_row = row_count.saturating_sub(1);
        let (row_start, row_end) = match region.anchor {
            RegionAnchor::Top => (
                region.row_start as usize,
                (region.row_end as usize).min(max_row),
            ),
            RegionAnchor::Bottom => {
                // Map 24-row reference bottom offsets (row 23 => last row).
                let start_from_bottom = 23usize.saturating_sub(region.row_start as usize);
                let end_from_bottom = 23usize.saturating_sub(region.row_end as usize);
                let rs = max_row.saturating_sub(start_from_bottom);
                let re = max_row.saturating_sub(end_from_bottom);
                (rs, re.min(max_row))
            }
            RegionAnchor::Scale => {
                let scale = row_count as u32;
                let rs = ((region.row_start as u32 * scale) / 24) as usize;
                let re = ((((region.row_end as u32 + 1) * scale) / 24)
                    .saturating_sub(1)
                    .min(max_row as u32)) as usize;
                (rs, re)
            }
        };
        if row_start >= row_count || row_start > row_end {
            continue;
        }
        let col_start = region.col_start as usize;
        let col_end = (region.col_end as usize).min(cols as usize);
        let mut text = String::new();
        for row in row_start..=row_end {
            let line = lines[row];
            let chars: Vec<char> = line.chars().collect();
            let start = col_start.min(chars.len());
            let end = col_end.min(chars.len());
            if start >= end { continue; }
            text.extend(chars[start..end].iter());
            text.push('\n');
        }
        regions.push(RegionText {
            region: region.name.clone(),
            text: text.trim_end_matches('\n').to_string(),
        });
    }

    RegionExtraction { app: Some(app.name.clone()), regions }
}

// ---------------------------------------------------------------------------
// Global registry instance
// ---------------------------------------------------------------------------

fn global_registry() -> &'static RwLock<Registry> {
    static REGISTRY: std::sync::OnceLock<RwLock<Registry>> = std::sync::OnceLock::new();
    REGISTRY.get_or_init(|| RwLock::new(Registry::load()))
}

/// Read the current registry (used by detection tools).
pub fn current_registry() -> Registry {
    global_registry().read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Mutate the registry and persist to disk.
pub fn mutate_registry(f: impl FnOnce(&mut Registry) -> Result<(), String>) -> Result<Registry, String> {
    let mut guard = global_registry().write().unwrap_or_else(|e| e.into_inner());
    f(&mut guard)?;
    guard.save();
    Ok(guard.clone())
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn defaults() -> Registry {
        Registry::with_defaults()
    }

    #[test]
    fn detects_vim_in_insert_mode() {
        let text = "hello world\n-- INSERT --\n~\n~\n";
        let d = detect_app(&defaults(), text);
        assert_eq!(d.app.as_ref().map(|a| a.name.as_str()), Some("vim"));
        assert!(d.evidence_line.unwrap().contains("-- INSERT --"));
    }

    #[test]
    fn detects_vim_in_command_mode() {
        let text = "let x = 1\n:wq\n:\n";
        assert_eq!(detect_app(&defaults(), text).app.as_ref().map(|a| a.name.as_str()), Some("vim"));
    }

    #[test]
    fn detects_vim_with_tildes_and_line_numbers() {
        let text = "  1 | fn main() {}\n  2 |     println!(\"hi\");\n~\n~\n";
        assert_eq!(detect_app(&defaults(), text).app.as_ref().map(|a| a.name.as_str()), Some("vim"));
    }

    #[test]
    fn detects_k9s() {
        let text = "<ctx:arkham> <cluster:arn-hel> <ns:default>\nNAME   READY  STATUS   RESTARTS\npod-a  1/1    Running  0\n";
        assert_eq!(detect_app(&defaults(), text).app.as_ref().map(|a| a.name.as_str()), Some("k9s"));
    }

    #[test]
    fn detects_btop() {
        let text = "btop\nCPU[|||||| 50.0%]\nMem[||||| 50.0%]\nNet[||    20.0%]\nF10 quit\n";
        assert_eq!(detect_app(&defaults(), text).app.as_ref().map(|a| a.name.as_str()), Some("btop"));
    }

    #[test]
    fn vim_source_mentioning_k9s_is_not_detected_as_k9s() {
        let text = "/// A named input mode within an app (vim normal/insert/visual, k9s\nuse serde::Serialize;\n\"src/terminal/app_registry.rs\" [noeol] 940L, 30498B  1,1           Top";
        assert_eq!(detect_app(&defaults(), text).app.as_ref().map(|a| a.name.as_str()), Some("vim"));
    }

    #[test]
    fn unknown_screen_returns_none_with_scanned_list() {
        let text = "totally unregistered output\nno known app here\n";
        let d = detect_app(&defaults(), text);
        assert!(d.app.is_none());
        assert!(d.scanned.contains(&"vim".to_string()));
        assert!(d.scanned.contains(&"k9s".to_string()));
        assert!(d.scanned.contains(&"btop".to_string()));
    }

    #[test]
    fn empty_screen_returns_none() {
        assert!(detect_app(&defaults(), "").app.is_none());
    }

    #[test]
    fn registry_has_no_htop_or_lazygit() {
        let reg = defaults();
        let names: Vec<&str> = reg.apps.iter().map(|a| a.name.as_str()).collect();
        assert!(!names.contains(&"htop"));
        assert!(!names.contains(&"lazygit"));
    }

    #[test]
    fn every_default_app_has_modes_and_keybindings_and_regions() {
        for app in &defaults().apps {
            assert!(!app.modes.is_empty(), "{} has no modes", app.name);
            assert!(!app.keybindings.is_empty(), "{} has no keybindings", app.name);
            assert!(!app.regions.is_empty(), "{} has no regions", app.name);
        }
    }

    #[test]
    fn detects_vim_insert_mode_via_detect_mode() {
        let text = "hello world\n-- INSERT --\n~\n~\n";
        let d = detect_mode(&defaults(), text);
        assert_eq!(d.app.as_deref(), Some("vim"));
        assert_eq!(d.mode.as_deref(), Some("insert"));
    }

    #[test]
    fn detects_vim_normal_mode() {
        let text = "fn main() {}\n  1 | fn main() {}\n~\n";
        let d = detect_mode(&defaults(), text);
        assert_eq!(d.app.as_deref(), Some("vim"));
        assert_eq!(d.mode.as_deref(), Some("normal"));
    }

    #[test]
    fn detects_k9s_search_mode() {
        let text = "<ctx:arkham> <cluster:arn-hel> <ns:default>\nNAME   READY  STATUS\npod-a  1/1    Running\n/\n";
        let d = detect_mode(&defaults(), text);
        assert_eq!(d.app.as_deref(), Some("k9s"));
        assert_eq!(d.mode.as_deref(), Some("search"));
    }

    #[test]
    fn k9s_search_mode_requires_lone_slash() {
        let text = "<ctx:arkham> <cluster:arn-hel>\n/// a comment with a / slash\npod-a  1/1  Running\n";
        let d = detect_mode(&defaults(), text);
        assert_eq!(d.app.as_deref(), Some("k9s"));
        assert_ne!(d.mode.as_deref(), Some("search"));
    }

    #[test]
    fn mode_detection_unknown_app_returns_unknown() {
        let d = detect_mode(&defaults(), "totally unregistered output\n");
        assert!(d.app.is_none());
        assert!(d.mode.is_none());
        assert!(d.candidates.is_empty());
    }

    #[test]
    fn extracts_vim_status_line_region() {
        let mut text = String::new();
        for i in 0..22 { text.push_str(&format!("line {}\n", i)); }
        text.push_str("~\nsample.rs  2,1  All");
        let r = extract_regions(&defaults(), &text, 24, 80);
        assert_eq!(r.app.as_deref(), Some("vim"));
        let status = r.regions.iter().find(|r| r.region == "status_line").unwrap();
        assert!(status.text.contains("sample.rs"));
    }

    #[test]
    fn extracts_k9s_breadcrumb_and_table() {
        let mut text = String::new();
        text.push_str("<ctx:arkham> <cluster:arn-hel> <ns:default>\n");
        for i in 1..22 { text.push_str(&format!("row {}\n", i)); }
        text.push_str("command bar\nmore bar");
        let r = extract_regions(&defaults(), &text, 24, 80);
        assert_eq!(r.app.as_deref(), Some("k9s"));
        let breadcrumb = r.regions.iter().find(|r| r.region == "breadcrumb").unwrap();
        assert!(breadcrumb.text.contains("<ctx:arkham>"));
    }

    #[test]
    fn region_extraction_unknown_app_returns_empty() {
        let r = extract_regions(&defaults(), "totally unregistered output\n", 24, 80);
        assert!(r.app.is_none());
        assert!(r.regions.is_empty());
    }

    #[test]
    fn region_extraction_scales_regions_to_screen_height() {
        let text = "fn main() {}\n  1 | fn main() {}\n~\n~\nstatus 1,1";
        let r = extract_regions(&defaults(), text, 5, 80);
        assert_eq!(r.app.as_deref(), Some("vim"));
        let status = r.regions.iter().find(|r| r.region == "status_line").unwrap();
        assert!(status.text.contains("status"));
    }

    #[test]
    fn add_and_remove_app() {
        let mut reg = Registry::with_defaults();
        let app = AppDef {
            name: "mytool".to_string(),
            detection: vec![dp("MYTOOL", 1)],
            modes: vec![md("normal", r"^$")],
            keybindings: vec![kb("quit", "q")],
            regions: vec![rd("main", 0, 23)],
        };
        reg.add(app.clone()).unwrap();
        assert!(reg.get("mytool").is_some());
        reg.remove("mytool").unwrap();
        assert!(reg.get("mytool").is_none());
    }

    #[test]
    fn add_duplicate_fails() {
        let mut reg = Registry::with_defaults();
        let app = AppDef {
            name: "vim".to_string(),
            detection: vec![dp("x", 1)],
            modes: vec![md("normal", r"^$")],
            keybindings: vec![kb("quit", "q")],
            regions: vec![rd("main", 0, 23)],
        };
        assert!(reg.add(app).is_err());
    }

    #[test]
    fn add_without_detection_fails() {
        let mut reg = Registry::with_defaults();
        let app = AppDef {
            name: "bad".to_string(),
            detection: vec![],
            modes: vec![md("normal", r"^$")],
            keybindings: vec![kb("quit", "q")],
            regions: vec![rd("main", 0, 23)],
        };
        assert!(reg.add(app).is_err());
    }

    #[test]
    fn remove_nonexistent_fails() {
        let mut reg = Registry::with_defaults();
        assert!(reg.remove("doesnotexist").is_err());
    }

    #[test]
    fn update_replaces_entry() {
        let mut reg = Registry::with_defaults();
        let updated = AppDef {
            name: "vim".to_string(),
            detection: vec![dp("-- INSERT --", 9)],
            modes: vec![md("normal", r"^$")],
            keybindings: vec![kb("quit", "q")],
            regions: vec![rd("main", 0, 23)],
        };
        reg.update("vim", updated).unwrap();
        assert_eq!(reg.get("vim").unwrap().detection[0].pattern, "-- INSERT --");
    }

    #[test]
    fn update_name_mismatch_fails() {
        let mut reg = Registry::with_defaults();
        let app = AppDef {
            name: "wrong".to_string(),
            detection: vec![dp("x", 1)],
            modes: vec![md("normal", r"^$")],
            keybindings: vec![kb("quit", "q")],
            regions: vec![rd("main", 0, 23)],
        };
        assert!(reg.update("vim", app).is_err());
    }

    #[test]
    fn registry_serializes_and_deserializes() {
        let reg = Registry::with_defaults();
        let json = serde_json::to_string(&reg).unwrap();
        let reg2: Registry = serde_json::from_str(&json).unwrap();
        assert_eq!(reg.apps.len(), reg2.apps.len());
    }

    #[test]
    fn detects_real_k9s_0_51_screen_with_and_without_colors() {
        // Real 24x100 screen captured 2026-12-17 from isolated `k9s 0.51.0` PTY
        // using a throwaway kubeconfig pointing at 127.0.0.1:1.
        let screen = "\
Context: n/a [R]                                   <?> Help                ____  __ ________
Cluster: n/a                                                              |    |/  /   __   \\______
User:    n/a                                                              |       /\\____    /  ___/
K9s Rev: v0.51.0                                                          |    \\   \\  /    /\\___  \\
K8s Rev: n/a                                                              |____|\\__ \\/____//____  /
CPU:     n/a                                                                       \\/           \\/
MEM:     n/a
┌──────────────────────────────────────── contexts(all)[1] ────────────────────────────────────────┐
│ NAME↑                    CLUSTER                   AUTHINFO               NAMESPACE              │
│ fake-ctx(*)              fake-cluster              fake-user              default                │
└──────────────────────────────────────────────────────────────────────────────────────────────────┘
  <contexts>
                                       😎  Viewing contexts...";
        let mut colors = vec![String::new(); 13];
        colors[0] = "15,214,33,73".to_string();
        colors[3] = "15,214,73".to_string();
        colors[7] = "117,13,14,230,73".to_string();

        let plain = detect_app(&defaults(), screen);
        assert_eq!(plain.app.as_ref().map(|a| a.name.as_str()), Some("k9s"));

        let colored = detect_app_with_colors(&defaults(), screen, &colors);
        assert_eq!(colored.app.as_ref().map(|a| a.name.as_str()), Some("k9s"));
        // Color-aware Context: pattern adds +2 confidence when matching k9s header colors.
        assert_eq!(colored.confidence.unwrap(), plain.confidence.unwrap() + 2);
    }

    #[test]
    fn detects_real_btop_layout_with_colors() {
        let screen = "\
┌─¹cpu────────────────────────── menu ─── preset 0 ─── 2000ms ─────────┐
│ Total: 14%   Load AVG: 1.42 1.38 1.25                                │
└──────────────────────────────────────────────────────────────────────┘
┌─²mem──────────────────────────┐┌─⁴proc───────────────────────────────┐
│ Total: 32.0 GiB  Used: 12.1G  ││ Pid:  Program:  Command:  MemB Cpu% │
└───────────────────────────────┘└─────────────────────────────────────┘";
        let colors = vec![
            "2,15".to_string(),
            "7".to_string(),
            "2".to_string(),
            "6,15".to_string(),
            "7".to_string(),
            "6".to_string(),
        ];

        let plain = detect_app(&defaults(), screen);
        assert_eq!(plain.app.as_ref().map(|a| a.name.as_str()), Some("btop"));

        let colored = detect_app_with_colors(&defaults(), screen, &colors);
        assert_eq!(colored.app.as_ref().map(|a| a.name.as_str()), Some("btop"));
        assert!(colored.confidence.unwrap() > plain.confidence.unwrap());
    }

    #[test]
    fn color_gated_pattern_requires_matching_viewport_color() {
        let reg = Registry {
            apps: vec![AppDef {
                name: "tinted".to_string(),
                detection: vec![dp_colored(r"^STATUS:", 5, &[6, 14])],
                modes: vec![md("normal", r"^")],
                keybindings: vec![kb("quit", "q")],
                regions: vec![rd("main", 0, 23)],
            }],
        };

        // Uncolored or wrong color must not match a color-gated pattern.
        assert!(detect_app(&reg, "STATUS: ok\n").app.is_none());
        assert!(detect_app_with_colors(&reg, "STATUS: ok\n", &["1,2".to_string()]).app.is_none());
        // Matching foreground color on the same row must match.
        let hit = detect_app_with_colors(&reg, "STATUS: ok\n", &["7,14".to_string()]);
        assert_eq!(hit.app.as_ref().map(|a| a.name.as_str()), Some("tinted"));
        assert_eq!(hit.confidence, Some(5));
    }

    #[test]
    fn legacy_registry_json_without_colors_deserializes() {
        let json = r#"{
            "apps": [{
                "name": "legacy",
                "detection": [{"pattern": "LEGACY", "weight": 3}],
                "modes": [{"name": "normal", "detect": "^"}],
                "keybindings": [],
                "regions": []
            }]
        }"#;
        let reg: Registry = serde_json::from_str(json).unwrap();
        assert!(reg.apps[0].detection[0].colors.is_empty());
        assert_eq!(detect_app(&reg, "LEGACY\n").app.as_ref().map(|a| a.name.as_str()), Some("legacy"));
    }

    #[test]
    fn region_anchors_respect_top_bottom_and_scale_on_tall_terminals() {
        let reg = Registry {
            apps: vec![AppDef {
                name: "snake".to_string(),
                detection: vec![dp(r"^SNAKE│", 10)],
                modes: vec![md("normal", r"^")],
                keybindings: vec![kb("quit", "q")],
                regions: vec![
                    RegionDef {
                        name: "board".to_string(),
                        row_start: 2,
                        row_end: 5,
                        col_start: 0,
                        col_end: 32,
                        anchor: RegionAnchor::Top,
                    },
                    RegionDef {
                        name: "footer".to_string(),
                        row_start: 23,
                        row_end: 23,
                        col_start: 0,
                        col_end: u16::MAX,
                        anchor: RegionAnchor::Bottom,
                    },
                    RegionDef {
                        name: "scaled".to_string(),
                        row_start: 12,
                        row_end: 23,
                        col_start: 0,
                        col_end: u16::MAX,
                        anchor: RegionAnchor::Scale,
                    },
                ],
            }],
        };

        let mut lines: Vec<String> = (0..68).map(|i| format!("row-{i:02}")).collect();
        lines[0] = "SNAKE│score=0".to_string();
        lines[2] = "BOARD-TOP".to_string();
        lines[5] = "BOARD-BOT".to_string();
        lines[67] = "FOOTER-LAST".to_string();
        let screen = lines.join("\n");

        let extracted = extract_regions(&reg, &screen, 68, 237);
        assert_eq!(extracted.app.as_deref(), Some("snake"));
        let board = extracted.regions.iter().find(|r| r.region == "board").unwrap();
        assert!(board.text.starts_with("BOARD-TOP"), "top-anchored board must stay at row 2: {}", board.text);
        assert!(board.text.ends_with("BOARD-BOT"), "top-anchored board must end at row 5: {}", board.text);

        let footer = extracted.regions.iter().find(|r| r.region == "footer").unwrap();
        assert_eq!(footer.text, "FOOTER-LAST");

        let scaled = extracted.regions.iter().find(|r| r.region == "scaled").unwrap();
        assert!(scaled.text.starts_with("row-34"), "scale anchor starts halfway down 68 rows: {}", scaled.text);

        // Generic "q quit" legend alone must not false-positive as btop (F4).
        assert!(detect_app(&defaults(), "arrows move | q quit\n").app.is_none());
    }
}