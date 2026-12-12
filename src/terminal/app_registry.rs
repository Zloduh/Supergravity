//! TUI application registry.
//!
//! A compiled-in registry of known terminal user interface applications.
//! The agent consults it to know which app it is looking at and what the
//! screen means. See docs/TUI_APP_REGISTRY.md for the design.
//!
//! Detection is a pure function of a screen snapshot plus this registry:
//! patterns are matched against screen lines, the best match wins, and an
//! unknown screen is reported as unknown — never guessed.

use serde::Serialize;

/// One detection pattern: a regex matched against a single screen line.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DetectionPattern {
    pub pattern: &'static str,
    /// Higher weight wins when several apps match.
    pub weight: u32,
}

/// A named input mode within an app (vim normal/insert/visual, k9s
/// search, ...). Consumed by the input-mode detection entry.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ModeDef {
    pub name: &'static str,
    /// Regex matched against a screen line to detect this mode.
    pub detect: &'static str,
}

/// A semantic action mapped to raw keystroke sequences. Consumed by the
/// keystroke history and co-presence loop entries.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct KeybindingDef {
    pub action: &'static str,
    pub keys: &'static str,
}

/// A named screen region with row/column bounds. Populated by the
/// screen-region parsing entry; empty in the first pass.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RegionDef {
    pub name: &'static str,
    pub row_start: u16,
    pub row_end: u16,
    pub col_start: u16,
    pub col_end: u16,
}

/// A registered TUI application.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AppDef {
    pub name: &'static str,
    pub detection: &'static [DetectionPattern],
    pub modes: &'static [ModeDef],
    pub keybindings: &'static [KeybindingDef],
    pub regions: &'static [RegionDef],
}

/// The result of running detection against a screen snapshot.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Detection {
    /// The matched app, or `None` when the screen matches nothing.
    pub app: Option<AppDef>,
    /// The screen line that matched, when an app matched.
    pub evidence_line: Option<String>,
    /// The pattern that matched, when an app matched.
    pub evidence_pattern: Option<String>,
    /// Total weight of matched patterns, when an app matched.
    pub confidence: Option<u32>,
    /// Apps that were scanned when nothing matched.
    pub scanned: Vec<&'static str>,
}

/// The registry of known TUI applications, in match-priority order.
pub const APPS: &[AppDef] = &[
    AppDef {
        name: "vim",
        detection: &[
            // The mode status line is the strongest, unambiguous signal.
            DetectionPattern {
                pattern: r"--\s*(INSERT|VISUAL|VISUAL BLOCK|REPLACE|COMMAND)\s*--",
                weight: 4,
            },
            // A lone colon on its own line is the command-line prompt.
            DetectionPattern {
                pattern: r"^:$",
                weight: 3,
            },
            // Numbered gutter lines ("  1 | code").
            DetectionPattern {
                pattern: r"^\s*\d+\s*\|",
                weight: 2,
            },
            // Tilde lines marking end-of-buffer (vim's default filler).
            DetectionPattern {
                pattern: r"^\s*~\s*$",
                weight: 1,
            },
        ],
        modes: &[
            ModeDef {
                name: "insert",
                detect: r"--\s*INSERT\s*--",
            },
            ModeDef {
                name: "visual",
                detect: r"--\s*VISUAL(\s+BLOCK)?\s*--",
            },
            ModeDef {
                name: "replace",
                detect: r"--\s*REPLACE\s*--",
            },
            ModeDef {
                name: "command",
                detect: r"^:",
            },
            // Catch-all: vim is in normal mode when no other mode's
            // status line is present. Checked last by detect_mode.
            ModeDef {
                name: "normal",
                detect: r"^",
            },
        ],
        keybindings: &[
            KeybindingDef {
                action: "undo",
                keys: "u",
            },
            KeybindingDef {
                action: "redo",
                keys: "\u{12}",
            },
            KeybindingDef {
                action: "save",
                keys: ":w\r",
            },
            KeybindingDef {
                action: "quit",
                keys: ":q\r",
            },
            KeybindingDef {
                action: "force_quit",
                keys: ":q!\r",
            },
            KeybindingDef {
                action: "enter_insert",
                keys: "i",
            },
            KeybindingDef {
                action: "enter_visual",
                keys: "v",
            },
            KeybindingDef {
                action: "move_left",
                keys: "h",
            },
            KeybindingDef {
                action: "move_down",
                keys: "j",
            },
            KeybindingDef {
                action: "move_up",
                keys: "k",
            },
            KeybindingDef {
                action: "move_right",
                keys: "l",
            },
        ],
        regions: &[],
    },
    AppDef {
        name: "k9s",
        detection: &[
            DetectionPattern {
                pattern: r"<ctx:[^>]*>\s*<cluster:[^>]*>",
                weight: 3,
            },
            DetectionPattern {
                pattern: r"k9s",
                weight: 2,
            },
            DetectionPattern {
                pattern: r"<shell>[^<]*</shell>",
                weight: 2,
            },
        ],
        modes: &[
            ModeDef {
                name: "normal",
                detect: r"^$",
            },
            ModeDef {
                name: "search",
                detect: r"/",
            },
            ModeDef {
                name: "filter",
                detect: r"f/",
            },
        ],
        keybindings: &[
            KeybindingDef {
                action: "quit",
                keys: "q",
            },
            KeybindingDef {
                action: "search",
                keys: "/",
            },
            KeybindingDef {
                action: "filter",
                keys: "/",
            },
            KeybindingDef {
                action: "describe",
                keys: "d",
            },
            KeybindingDef {
                action: "logs",
                keys: "l",
            },
            KeybindingDef {
                action: "shell",
                keys: "s",
            },
        ],
        regions: &[],
    },
    AppDef {
        name: "htop",
        detection: &[
            DetectionPattern {
                pattern: r"F1[0-9]Help",
                weight: 3,
            },
            DetectionPattern {
                pattern: r"F3[Ss]earch",
                weight: 2,
            },
            DetectionPattern {
                pattern: r"CPU\[",
                weight: 2,
            },
            DetectionPattern {
                pattern: r"Load average",
                weight: 2,
            },
            DetectionPattern {
                pattern: r"Tasks:",
                weight: 1,
            },
        ],
        modes: &[
            ModeDef {
                name: "normal",
                detect: r"^$",
            },
            ModeDef {
                name: "search",
                detect: r"Search:",
            },
            ModeDef {
                name: "setup",
                detect: r"Setup",
            },
        ],
        keybindings: &[
            KeybindingDef {
                action: "quit",
                keys: "q",
            },
            KeybindingDef {
                action: "search",
                keys: "F3",
            },
            KeybindingDef {
                action: "filter",
                keys: "F4",
            },
            KeybindingDef {
                action: "tree",
                keys: "t",
            },
            KeybindingDef {
                action: "kill",
                keys: "F9",
            },
            KeybindingDef {
                action: "help",
                keys: "h",
            },
        ],
        regions: &[],
    },
    AppDef {
        name: "lazygit",
        detection: &[
            DetectionPattern {
                pattern: r"Lazygit",
                weight: 3,
            },
            DetectionPattern {
                pattern: r"\x1b\[7m.*Files",
                weight: 2,
            },
            DetectionPattern {
                pattern: r"Press (enter|')?to view|status",
                weight: 1,
            },
        ],
        modes: &[
            ModeDef {
                name: "normal",
                detect: r"^$",
            },
            ModeDef {
                name: "menu",
                detect: r"enter to view",
            },
            ModeDef {
                name: "logging",
                detect: r"[Ll]og",
            },
        ],
        keybindings: &[
            KeybindingDef {
                action: "quit",
                keys: "q",
            },
            KeybindingDef {
                action: "refresh",
                keys: "x",
            },
            KeybindingDef {
                action: "status",
                keys: "1",
            },
            KeybindingDef {
                action: "files",
                keys: "2",
            },
            KeybindingDef {
                action: "branch",
                keys: "3",
            },
            KeybindingDef {
                action: "commit",
                keys: "c",
            },
            KeybindingDef {
                action: "scroll_up",
                keys: "up",
            },
            KeybindingDef {
                action: "scroll_down",
                keys: "down",
            },
        ],
        regions: &[],
    },
];

/// The result of detecting an app's input mode from a screen snapshot.
#[derive(Debug, Clone, Serialize)]
pub struct ModeDetection {
    /// The app whose modes were considered, when detection ran.
    pub app: Option<String>,
    /// The detected mode name, or `None` when the mode is unknown.
    pub mode: Option<String>,
    /// The screen line that matched the mode pattern, when found.
    pub evidence_line: Option<String>,
    /// The mode pattern that matched, when found.
    pub evidence_pattern: Option<String>,
    /// Mode names that were considered when the mode is unknown.
    pub candidates: Vec<String>,
}

/// Result of matching one pattern against one line.
struct Match<'a> {
    app: &'a AppDef,
    line: String,
    pattern: &'static str,
    weight: u32,
}

/// Detect which registered TUI app is shown in the given screen text.
///
/// Scans every line of `viewport_text` against every app's detection
/// patterns. The app with the highest total matched weight wins; ties are
/// broken by registry order. Returns `None` (with the scanned app list)
/// when nothing matches — detection never guesses.
pub fn detect_app(viewport_text: &str) -> Detection {
    let lines: Vec<&str> = viewport_text.lines().collect();
    let mut best: Option<Match> = None;
    let mut best_weight: u32 = 0;

    for app in APPS {
        let mut app_weight: u32 = 0;
        let mut app_match: Option<Match> = None;
        for pattern in app.detection {
            let regex = match regex::Regex::new(pattern.pattern) {
                Ok(regex) => regex,
                Err(_) => continue,
            };
            for line in &lines {
                if regex.is_match(line) {
                    app_weight += pattern.weight;
                    // Keep the strongest single pattern's line as evidence.
                    if app_match
                        .as_ref()
                        .map(|m| pattern.weight > m.weight)
                        .unwrap_or(true)
                    {
                        app_match = Some(Match {
                            app,
                            line: (*line).to_string(),
                            pattern: pattern.pattern,
                            weight: pattern.weight,
                        });
                    }
                    break;
                }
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
            scanned: APPS.iter().map(|app| app.name).collect(),
        },
    }
}

/// Detect the input mode of a registered TUI app from screen text.
///
/// Runs app detection first; when the app is known, scans every line of
/// `viewport_text` against that app's mode patterns. The first matching
/// mode wins, with its line and pattern as evidence. When the app is
/// unknown or no mode pattern matches, the mode is reported as unknown
/// with the candidates considered — detection never guesses.
pub fn detect_mode(viewport_text: &str) -> ModeDetection {
    let app_detection = detect_app(viewport_text);
    let app = match &app_detection.app {
        Some(app) => app,
        None => {
            return ModeDetection {
                app: None,
                mode: None,
                evidence_line: None,
                evidence_pattern: None,
                candidates: Vec::new(),
            }
        }
    };

    let lines: Vec<&str> = viewport_text.lines().collect();
    // Concrete modes (insert, visual, command, search, ...) are checked
    // first; the catch-all "normal" mode is only consulted when no
    // concrete mode matches.
    let concrete: Vec<&ModeDef> = app.modes.iter().filter(|m| m.name != "normal").collect();
    let fallback: Vec<&ModeDef> = app.modes.iter().filter(|m| m.name == "normal").collect();
    for mode in concrete.iter().chain(fallback.iter()) {
        let regex = match regex::Regex::new(mode.detect) {
            Ok(regex) => regex,
            Err(_) => continue,
        };
        for line in &lines {
            if regex.is_match(line) {
                return ModeDetection {
                    app: Some(app.name.to_string()),
                    mode: Some(mode.name.to_string()),
                    evidence_line: Some((*line).to_string()),
                    evidence_pattern: Some(mode.detect.to_string()),
                    candidates: Vec::new(),
                };
            }
        }
    }

    ModeDetection {
        app: Some(app.name.to_string()),
        mode: None,
        evidence_line: None,
        evidence_pattern: None,
        candidates: app.modes.iter().map(|m| m.name.to_string()).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(text: &str) -> Detection {
        detect_app(text)
    }

    #[test]
    fn detects_vim_in_insert_mode() {
        let text = "hello world\n-- INSERT --\n~\n~\n";
        let d = screen(text);
        assert_eq!(d.app.as_ref().map(|a| a.name), Some("vim"));
        assert!(d.evidence_line.unwrap().contains("-- INSERT --"));
    }

    #[test]
    fn detects_vim_in_command_mode() {
        let text = "let x = 1\n:wq\n:\n";
        let d = screen(text);
        assert_eq!(d.app.as_ref().map(|a| a.name), Some("vim"));
    }

    #[test]
    fn detects_vim_with_tildes_and_line_numbers() {
        let text = "  1 | fn main() {}\n  2 |     println!(\"hi\");\n~\n~\n";
        let d = screen(text);
        assert_eq!(d.app.as_ref().map(|a| a.name), Some("vim"));
    }

    #[test]
    fn detects_k9s() {
        let text = "<ctx:arkham> <cluster:arn-hel> <ns:default>\nNAME   READY  STATUS   RESTARTS\npod-a  1/1    Running  0\n";
        let d = screen(text);
        assert_eq!(d.app.as_ref().map(|a| a.name), Some("k9s"));
    }

    #[test]
    fn detects_htop() {
        let text = "  1  [||||||50.0%]\n  2  [|      0.0%]\nTasks: 213, 145 thr, 3245 kthr; 1 running\nLoad average: 0.52 0.61 0.70\nF1Help F3Search F4Filter F5Tree F6SortBy F9Kill F10Quit\n";
        let d = screen(text);
        assert_eq!(d.app.as_ref().map(|a| a.name), Some("htop"));
    }

    #[test]
    fn detects_lazygit() {
        let text = "Lazygit\nFiles\n  staging\n  unstaged\n";
        let d = screen(text);
        assert_eq!(d.app.as_ref().map(|a| a.name), Some("lazygit"));
    }

    #[test]
    fn unknown_screen_returns_none_with_scanned_list() {
        let text = "totally unregistered output\nno known app here\n";
        let d = screen(text);
        assert_eq!(d.app, None);
        assert_eq!(d.confidence, None);
        assert!(d.scanned.contains(&"vim"));
        assert!(d.scanned.contains(&"k9s"));
        assert!(d.scanned.contains(&"htop"));
        assert!(d.scanned.contains(&"lazygit"));
    }

    #[test]
    fn empty_screen_returns_none() {
        let d = screen("");
        assert_eq!(d.app, None);
    }

    #[test]
    fn registry_covers_first_pass_apps() {
        let names: Vec<&str> = APPS.iter().map(|a| a.name).collect();
        assert!(names.contains(&"vim"));
        assert!(names.contains(&"k9s"));
        assert!(names.contains(&"htop"));
        assert!(names.contains(&"lazygit"));
    }

    #[test]
    fn every_app_has_modes_and_keybindings() {
        for app in APPS {
            assert!(
                !app.modes.is_empty(),
                "{} has no modes",
                app.name
            );
            assert!(
                !app.keybindings.is_empty(),
                "{} has no keybindings",
                app.name
            );
        }
    }

    #[test]
    fn vim_mode_detection_matches_status_line() {
        let vim = APPS.iter().find(|a| a.name == "vim").unwrap();
        let insert = vim
            .modes
            .iter()
            .find(|m| m.name == "insert")
            .unwrap();
        let regex = regex::Regex::new(insert.detect).unwrap();
        assert!(regex.is_match("-- INSERT --"));
        assert!(!regex.is_match("-- VISUAL --"));
    }

    #[test]
    fn detects_vim_insert_mode() {
        let text = "hello world\n-- INSERT --\n~\n~\n";
        let d = detect_mode(text);
        assert_eq!(d.app.as_deref(), Some("vim"));
        assert_eq!(d.mode.as_deref(), Some("insert"));
        assert!(d.evidence_line.unwrap().contains("-- INSERT --"));
    }

    #[test]
    fn detects_vim_normal_mode() {
        let text = "fn main() {}\n  1 | fn main() {}\n~\n";
        let d = detect_mode(text);
        assert_eq!(d.app.as_deref(), Some("vim"));
        assert_eq!(d.mode.as_deref(), Some("normal"));
    }

    #[test]
    fn detects_vim_command_mode() {
        let text = "let x = 1\n:\n";
        let d = detect_mode(text);
        assert_eq!(d.app.as_deref(), Some("vim"));
        assert_eq!(d.mode.as_deref(), Some("command"));
    }

    #[test]
    fn detects_vim_visual_mode() {
        let text = "selected text\n-- VISUAL --\n";
        let d = detect_mode(text);
        assert_eq!(d.app.as_deref(), Some("vim"));
        assert_eq!(d.mode.as_deref(), Some("visual"));
    }

    #[test]
    fn detects_k9s_search_mode() {
        let text = "<ctx:arkham> <cluster:arn-hel> <ns:default>\nNAME   READY  STATUS\npod-a  1/1    Running\n/\n";
        let d = detect_mode(text);
        assert_eq!(d.app.as_deref(), Some("k9s"));
        assert_eq!(d.mode.as_deref(), Some("search"));
    }

    #[test]
    fn detects_htop_search_mode() {
        let text = "  1  [||||||50.0%]\nSearch: nginx\nF1Help F3Search F4Filter\n";
        let d = detect_mode(text);
        assert_eq!(d.app.as_deref(), Some("htop"));
        assert_eq!(d.mode.as_deref(), Some("search"));
    }

    #[test]
    fn mode_detection_unknown_app_returns_unknown() {
        let text = "totally unregistered output\nno known app here\n";
        let d = detect_mode(text);
        assert_eq!(d.app, None);
        assert_eq!(d.mode, None);
        assert!(d.candidates.is_empty());
    }

    #[test]
    fn mode_detection_unknown_mode_lists_candidates() {
        // htop is detected but no mode pattern matches.
        let text = "  1  [||||||50.0%]\nTasks: 213\nLoad average: 0.52\n";
        let d = detect_mode(text);
        assert_eq!(d.app.as_deref(), Some("htop"));
        assert_eq!(d.mode, None);
        assert!(d.candidates.contains(&"normal".to_string()));
        assert!(d.candidates.contains(&"search".to_string()));
    }
}