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

/// A named screen region with row/column bounds. Bounds are 0-based and
/// inclusive on both ends. A region with `row_start: 0, row_end: u16::MAX`
/// spans the full height; columns likewise.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RegionDef {
    pub name: &'static str,
    pub row_start: u16,
    pub row_end: u16,
    pub col_start: u16,
    pub col_end: u16,
}

/// The extracted text of one screen region.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RegionText {
    pub region: String,
    pub text: String,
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
            // The status line's position/mode token ("2,1  Top", "1,1  All")
            // is unique to vim and survives scrolling, unlike the mode line.
            DetectionPattern {
                pattern: r"\d+,\d+\s+(All|Top|Bot)\s*$",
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
            // Insert/visual/replace detection all rely on vim's mode status
            // line, which default vim renders (verified on macOS system vim
            // 9.1, 2026-06-30) but minimal configs (`vim -u NONE`) suppress.
            // The workaround for such configs is `:set showmode`; there is no
            // on-screen fallback signal, and guessing is not allowed here.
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
        regions: &[
            // Vim's status line is the bottom row: position, mode, and
            // filename live there.
            RegionDef {
                name: "status_line",
                row_start: 23,
                row_end: 23,
                col_start: 0,
                col_end: u16::MAX,
            },
            // The command line is the bottom row while a ":" prompt is
            // active; same bounds as the status line, distinct name so
            // callers can tell them apart by mode.
            RegionDef {
                name: "command_line",
                row_start: 23,
                row_end: 23,
                col_start: 0,
                col_end: u16::MAX,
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
    },
    AppDef {
        name: "k9s",
        detection: &[
            DetectionPattern {
                pattern: r"<ctx:[^>]*>\s*<cluster:[^>]*>",
                weight: 3,
            },
            // The bare app name only counts as a breadcrumb token, never as
            // a substring of unrelated text (a comment mentioning "k9s").
            DetectionPattern {
                pattern: r"<k9s>|k9s>",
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
            // A lone slash is the search prompt; "f/" is the filter prompt.
            // Bare "/" would match any comment line, so both are anchored.
            ModeDef {
                name: "search",
                detect: r"^/$",
            },
            ModeDef {
                name: "filter",
                detect: r"^f/",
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
        regions: &[
            // k9s breadcrumb: context, cluster, and namespace, top row.
            RegionDef {
                name: "breadcrumb",
                row_start: 0,
                row_end: 0,
                col_start: 0,
                col_end: u16::MAX,
            },
            // The resource table: header row plus all data rows below it,
            // above the bottom command bar.
            RegionDef {
                name: "resource_table",
                row_start: 1,
                row_end: 21,
                col_start: 0,
                col_end: u16::MAX,
            },
            // The bottom command bar: key hints and status.
            RegionDef {
                name: "command_bar",
                row_start: 22,
                row_end: 23,
                col_start: 0,
                col_end: u16::MAX,
            },
        ],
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
        regions: &[
            // htop header: CPU/mem bars and load, top rows.
            RegionDef {
                name: "header",
                row_start: 0,
                row_end: 4,
                col_start: 0,
                col_end: u16::MAX,
            },
            // The process list: column header plus all process rows,
            // above the bottom function bar.
            RegionDef {
                name: "process_list",
                row_start: 5,
                row_end: 21,
                col_start: 0,
                col_end: u16::MAX,
            },
            // The bottom function bar: F-key hints.
            RegionDef {
                name: "function_bar",
                row_start: 22,
                row_end: 23,
                col_start: 0,
                col_end: u16::MAX,
            },
        ],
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
                pattern: r"Press (enter|')?to view",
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
        regions: &[
            // lazygit's panel header row: the tab bar (Status, Files,
            // Branch, ...).
            RegionDef {
                name: "tab_bar",
                row_start: 0,
                row_end: 0,
                col_start: 0,
                col_end: u16::MAX,
            },
            // The main panel content: everything between the tab bar and
            // the bottom bars.
            RegionDef {
                name: "main_panel",
                row_start: 1,
                row_end: 19,
                col_start: 0,
                col_end: u16::MAX,
            },
            // The bottom bars: keybinding hints and the command/log line.
            RegionDef {
                name: "bottom_bars",
                row_start: 20,
                row_end: 23,
                col_start: 0,
                col_end: u16::MAX,
            },
        ],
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

/// Extract the text of every registered region of the app shown in a
/// screen snapshot.
///
/// Runs app detection first; when the app is known, slices each of its
/// regions out of the screen by row and column bounds. Regions whose
/// bounds fall outside the screen are skipped. Returns the app name and
/// the extracted region texts, or an empty result when the app is
/// unknown — extraction never guesses.
pub fn extract_regions(viewport_text: &str, _rows: u16, cols: u16) -> RegionExtraction {
    let app_detection = detect_app(viewport_text);
    let app = match &app_detection.app {
        Some(app) => app,
        None => {
            return RegionExtraction {
                app: None,
                regions: Vec::new(),
            }
        }
    };

    let lines: Vec<&str> = viewport_text.lines().collect();
    let row_count = lines.len();
    let mut regions = Vec::new();
    for region in app.regions {
        // Regions are defined against a 24-row screen. Scale the bounds
        // to the actual screen height so regions land on the right rows
        // on smaller or larger terminals.
        let scale = row_count as u32;
        let row_start = ((region.row_start as u32 * scale) / 24) as usize;
        let row_end = ((((region.row_end as u32 + 1) * scale) / 24)
            .saturating_sub(1)
            .min(row_count.saturating_sub(1) as u32)) as usize;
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
            if start >= end {
                continue;
            }
            text.extend(chars[start..end].iter());
            text.push('\n');
        }
        regions.push(RegionText {
            region: region.name.to_string(),
            text: text.trim_end_matches('\n').to_string(),
        });
    }

    RegionExtraction {
        app: Some(app.name.to_string()),
        regions,
    }
}

/// The result of extracting named regions from a screen snapshot.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RegionExtraction {
    /// The app whose regions were extracted, when detection ran.
    pub app: Option<String>,
    /// The extracted region texts, in registry order.
    pub regions: Vec<RegionText>,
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
    fn detects_vim_status_line_position_token() {
        // The vim status line's position/mode token is detected even with no
        // mode line, tildes, or gutter numbers on screen.
        let text = "pub fn main() {}\n\"src/main.rs\" [noeol] 940L, 30498B  1,1           Top";
        let d = screen(text);
        assert_eq!(d.app.as_ref().map(|a| a.name), Some("vim"));
        assert!(d.evidence_line.unwrap().contains("Top"));
    }

    #[test]
    fn vim_source_mentioning_k9s_is_not_detected_as_k9s() {
        // Live-test regression: a vim buffer whose comment mentions "k9s"
        // must not be misdetected as k9s. The bare app name is no longer a
        // substring pattern, and the vim status line wins.
        let text = "/// A named input mode within an app (vim normal/insert/visual, k9s\nuse serde::Serialize;\n\"src/terminal/app_registry.rs\" [noeol] 940L, 30498B  1,1           Top";
        let d = screen(text);
        assert_eq!(d.app.as_ref().map(|a| a.name), Some("vim"));
    }

    #[test]
    fn k9s_search_mode_requires_lone_slash_prompt() {
        // A comment line containing "/" must not trigger k9s search mode.
        let text = "<ctx:arkham> <cluster:arn-hel>\n/// a comment with a / slash\npod-a  1/1  Running\n";
        let d = detect_mode(text);
        assert_eq!(d.app.as_deref(), Some("k9s"));
        assert_ne!(d.mode.as_deref(), Some("search"));
    }

    #[test]
    fn vim_screen_without_status_line_is_not_detected_as_lazygit() {
        // Live-test regression: the word "status" in vim source (e.g. a
        // variable named status) must not trigger lazygit's weak pattern.
        // Without a status-line token the screen is honestly unknown.
        let text = "fn main() {\n    let status = check();\n    println!(\"{status}\");\n}\n";
        let d = screen(text);
        assert_eq!(d.app, None);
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

    #[test]
    fn extracts_vim_status_line_region() {
        // 24 rows; the status line is the bottom row. Include a tilde
        // line so vim detection matches.
        let mut text = String::new();
        for i in 0..22 {
            text.push_str(&format!("line {}\n", i));
        }
        text.push_str("~\n");
        text.push_str("sample.rs  2,1  All");
        let r = extract_regions(&text, 24, 80);
        assert_eq!(r.app.as_deref(), Some("vim"));
        let status = r.regions.iter().find(|r| r.region == "status_line").unwrap();
        assert!(status.text.contains("sample.rs"));
        assert!(status.text.contains("2,1"));
    }

    #[test]
    fn extracts_k9s_breadcrumb_and_table() {
        let mut text = String::new();
        text.push_str("<ctx:arkham> <cluster:arn-hel> <ns:default>\n");
        for i in 1..22 {
            text.push_str(&format!("row {}\n", i));
        }
        text.push_str("command bar\n");
        text.push_str("more bar");
        let r = extract_regions(&text, 24, 80);
        assert_eq!(r.app.as_deref(), Some("k9s"));
        let breadcrumb = r.regions.iter().find(|r| r.region == "breadcrumb").unwrap();
        assert!(breadcrumb.text.contains("<ctx:arkham>"));
        let table = r.regions.iter().find(|r| r.region == "resource_table").unwrap();
        assert!(table.text.contains("row 1"));
        assert!(!table.text.contains("command bar"));
    }

    #[test]
    fn extracts_htop_header_and_process_list() {
        let mut text = String::new();
        text.push_str("  1  [||||||50.0%]\n");
        text.push_str("  2  [|      0.0%]\n");
        text.push_str("  3  [|      0.0%]\n");
        text.push_str("Mem[||||| 50.0%]\n");
        text.push_str("Tasks: 213, 145 thr\n");
        for i in 6..22 {
            text.push_str(&format!("proc row {}\n", i));
        }
        text.push_str("F1Help F3Search\n");
        text.push_str("F10Quit");
        let r = extract_regions(&text, 24, 80);
        assert_eq!(r.app.as_deref(), Some("htop"));
        let header = r.regions.iter().find(|r| r.region == "header").unwrap();
        assert!(header.text.contains("50.0%"));
        let list = r.regions.iter().find(|r| r.region == "process_list").unwrap();
        assert!(list.text.contains("proc row 6"));
        assert!(!list.text.contains("F1Help"));
    }

    #[test]
    fn region_extraction_unknown_app_returns_empty() {
        let text = "totally unregistered output\nno known app here\n";
        let r = extract_regions(text, 24, 80);
        assert_eq!(r.app, None);
        assert!(r.regions.is_empty());
    }

    #[test]
    fn region_extraction_scales_regions_to_screen_height() {
        // A 5-row screen: vim's row-23 status line scales to the bottom
        // row of the actual screen, so the region is still extracted.
        let text = "fn main() {}\n  1 | fn main() {}\n~\n~\nstatus 1,1";
        let r = extract_regions(text, 5, 80);
        assert_eq!(r.app.as_deref(), Some("vim"));
        let status = r.regions.iter().find(|r| r.region == "status_line").unwrap();
        assert!(status.text.contains("status"));
    }

    #[test]
    fn every_app_has_regions() {
        for app in APPS {
            assert!(!app.regions.is_empty(), "{} has no regions", app.name);
        }
    }
}