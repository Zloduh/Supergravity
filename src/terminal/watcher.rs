//! Async terminal change waits and zero-token `watch_terminal` event loop.

use std::sync::Arc;
use tauri::Emitter;
use tokio::sync::{broadcast, watch, Notify};
use tokio_util::sync::CancellationToken;

use super::input::{strip_ansi_escapes, TerminalShellEventKind, TerminalShellState};
use super::{
    truncate_chars, TerminalManager, TerminalScreenChangeStatus, TerminalScreenChangeWaitResult,
    TerminalScreenSnapshot, TerminalScreenStatus, TerminalTargetResolution, TerminalWatchResult,
    TerminalWatchStatus, TerminalWatchTarget,
};

impl TerminalManager {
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
        self.wait_for_terminal_change_with_options(
            conversation_id,
            terminal_id,
            timeout_ms,
            false,
            16_000,
        )
        .await
    }

    pub async fn wait_for_terminal_change_with_options(
        &self,
        conversation_id: &str,
        terminal_id: Option<&str>,
        timeout_ms: u64,
        include_screen: bool,
        max_chars: usize,
    ) -> TerminalScreenChangeWaitResult {
        self.wait_for_terminal_change_cancellable(
            conversation_id,
            terminal_id,
            timeout_ms,
            include_screen,
            max_chars,
            None,
        )
        .await
    }

    pub async fn wait_for_terminal_change_cancellable(
        &self,
        conversation_id: &str,
        terminal_id: Option<&str>,
        timeout_ms: u64,
        include_screen: bool,
        max_chars: usize,
        cancel_token: Option<CancellationToken>,
    ) -> TerminalScreenChangeWaitResult {
        self.wait_for_terminal_change_with_screen_options(
            conversation_id,
            terminal_id,
            timeout_ms,
            include_screen,
            max_chars,
            None,
            super::TerminalRegionBounds::default(),
            cancel_token,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn wait_for_terminal_change_with_screen_options(
        &self,
        conversation_id: &str,
        terminal_id: Option<&str>,
        timeout_ms: u64,
        include_screen: bool,
        max_chars: usize,
        since_fingerprint: Option<&str>,
        region: super::TerminalRegionBounds,
        cancel_token: Option<CancellationToken>,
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
                screen: None,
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
                screen: None,
            };
        };

        let wait_duration = std::time::Duration::from_millis(timeout_ms.min(10_000));
        let _fast_sync_guard = self.enter_fast_sync(&terminal_id);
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
                    screen: None,
                }
            }
        };

        let wait_fut = tokio::time::timeout(wait_duration, receiver.recv());
        let recv_outcome = if let Some(token) = cancel_token.as_ref() {
            tokio::select! {
                _ = token.cancelled() => None,
                res = wait_fut => Some(res),
            }
        } else {
            Some(wait_fut.await)
        };

        let mut result = match recv_outcome {
            None => TerminalScreenChangeWaitResult {
                terminal_id: Some(terminal_id.clone()),
                status: TerminalScreenChangeStatus::Timeout,
                resolution: target.resolution,
                candidates: target.candidates,
                reason: Some("Screen-change wait cancelled by user.".to_string()),
                fingerprint: None,
                changed_at_ms: None,
                screen: None,
            },
            Some(Ok(Ok(event))) => TerminalScreenChangeWaitResult {
                terminal_id: Some(terminal_id.clone()),
                status: TerminalScreenChangeStatus::Changed,
                resolution: target.resolution,
                candidates: target.candidates,
                reason: None,
                fingerprint: Some(event.fingerprint),
                changed_at_ms: Some(event.changed_at_ms),
                screen: None,
            },
            Some(Ok(Err(_))) => TerminalScreenChangeWaitResult {
                terminal_id: Some(terminal_id.clone()),
                status: TerminalScreenChangeStatus::Missing,
                resolution: target.resolution,
                candidates: target.candidates,
                reason: Some("Terminal screen-change channel closed".to_string()),
                fingerprint: None,
                changed_at_ms: None,
                screen: None,
            },
            Some(Err(_)) => TerminalScreenChangeWaitResult {
                terminal_id: Some(terminal_id.clone()),
                status: TerminalScreenChangeStatus::Timeout,
                resolution: target.resolution,
                candidates: target.candidates,
                reason: Some(format!(
                    "No screen change within {} ms",
                    wait_duration.as_millis()
                )),
                fingerprint: None,
                changed_at_ms: None,
                screen: None,
            },
        };

        if include_screen
            && matches!(
                result.status,
                TerminalScreenChangeStatus::Changed | TerminalScreenChangeStatus::Timeout
            )
        {
            let bounded = if max_chars == 0 {
                16_000
            } else {
                max_chars.min(40_000)
            };
            result.screen = Some(
                self.request_terminal_screen_with_options(
                    conversation_id,
                    Some(&terminal_id),
                    super::TerminalScreenOptions {
                        max_chars: bounded,
                        since_fingerprint,
                        include_row_numbers: false,
                        trim_trailing_spaces: true,
                        region,
                        skip_cache: false,
                        find_pattern: None,
                    },
                )
                .await,
            );
        }

        result
    }

    /// Zero-token async watcher that wakes up on OSC 133 command completion
    /// (`command_exit` / `non_zero_exit`), an output pattern match (`pattern`),
    /// or either (`any`), and stops immediately if `cancel_token` is cancelled.
    #[allow(clippy::too_many_arguments)]
    pub async fn watch_terminal(
        &self,
        conversation_id: &str,
        terminal_id: Option<&str>,
        wait_for: TerminalWatchTarget,
        pattern: Option<&str>,
        timeout_ms: u64,
        include_screen: bool,
        max_chars: usize,
        cancel_token: CancellationToken,
    ) -> TerminalWatchResult {
        self.watch_terminal_with_wake(
            conversation_id,
            terminal_id,
            wait_for,
            pattern,
            timeout_ms,
            include_screen,
            max_chars,
            cancel_token,
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn watch_terminal_with_wake(
        &self,
        conversation_id: &str,
        terminal_id: Option<&str>,
        wait_for: TerminalWatchTarget,
        pattern: Option<&str>,
        timeout_ms: u64,
        include_screen: bool,
        max_chars: usize,
        cancel_token: CancellationToken,
        wake_notify: Option<Arc<Notify>>,
    ) -> TerminalWatchResult {
        let make_res = |tid: Option<String>,
                        status: TerminalWatchStatus,
                        resolution: TerminalTargetResolution,
                        candidates: Vec<String>,
                        reason: Option<String>,
                        exit_code: Option<i32>,
                        matched_line: Option<String>,
                        shell_state: TerminalShellState| TerminalWatchResult {
            terminal_id: tid,
            status,
            resolution,
            candidates,
            reason,
            exit_code,
            matched_line,
            shell_state,
            screen: None,
        };

        let target = self
            .resolve_terminal_target(conversation_id, terminal_id)
            .await;
        if target.resolution == TerminalTargetResolution::Ambiguous {
            return make_res(
                None,
                TerminalWatchStatus::Ambiguous,
                target.resolution,
                target.candidates,
                target.reason,
                None,
                None,
                TerminalShellState::default(),
            );
        }
        let Some(tid) = target.terminal_id.clone() else {
            return make_res(
                None,
                TerminalWatchStatus::Missing,
                target.resolution,
                target.candidates,
                target.reason,
                None,
                None,
                TerminalShellState::default(),
            );
        };
        if let Some(reason) = target.reason {
            return make_res(
                Some(tid),
                TerminalWatchStatus::Error,
                target.resolution,
                target.candidates,
                Some(reason),
                None,
                None,
                TerminalShellState::default(),
            );
        }

        let compiled_pattern = match pattern.filter(|p| !p.is_empty()) {
            Some(pat) => match regex::Regex::new(pat) {
                Ok(re) => Some((pat.to_string(), Some(re))),
                Err(_) => Some((pat.to_string(), None)),
            },
            None => None,
        };
        if wait_for == TerminalWatchTarget::Pattern && compiled_pattern.is_none() {
            return make_res(
                Some(tid.clone()),
                TerminalWatchStatus::Error,
                target.resolution,
                target.candidates,
                Some("Pattern is required when WaitFor is \"pattern\"".to_string()),
                None,
                None,
                self.get_terminal_shell_state(&tid).await,
            );
        }

        let mut shell_rx = self
            .shell_events
            .read()
            .await
            .get(&tid)
            .map(broadcast::Sender::subscribe);
        let mut output_rx = self
            .output_updates
            .read()
            .await
            .get(&tid)
            .map(watch::Sender::subscribe);
        let mut screen_rx = if compiled_pattern.is_some() {
            self.screen_changes
                .read()
                .await
                .get(&tid)
                .map(broadcast::Sender::subscribe)
        } else {
            None
        };
        let mut scanned_offset = self
            .output_history
            .read()
            .await
            .get(&tid)
            .map(|h| h.next_offset)
            .unwrap_or_default();
        let bounded_screen_chars = if max_chars == 0 {
            16_000
        } else {
            max_chars.min(40_000)
        };
        let mut pre_fetched_screen: Option<TerminalScreenSnapshot> = None;

        // Notify frontend UI that an active watch is listening on this terminal,
        // and guarantee `watching: false` is emitted even if this future is aborted.
        struct WatchStateGuard {
            app_handle: Option<tauri::AppHandle>,
            terminal_id: String,
        }
        impl Drop for WatchStateGuard {
            fn drop(&mut self) {
                if let Some(handle) = self.app_handle.as_ref() {
                    let _ = handle.emit(
                        "terminal-watch-state",
                        serde_json::json!({ "terminal_id": self.terminal_id, "watching": false }),
                    );
                }
            }
        }
        let watch_app_handle = self.app_handle.read().await.clone();
        if let Some(handle) = watch_app_handle.as_ref() {
            let _ = handle.emit(
                "terminal-watch-state",
                serde_json::json!({ "terminal_id": tid, "watching": true }),
            );
        }
        let watch_guard = WatchStateGuard {
            app_handle: watch_app_handle,
            terminal_id: tid.clone(),
        };

        let wait_duration = std::time::Duration::from_millis(timeout_ms.min(300_000));
        let deadline = tokio::time::Instant::now() + wait_duration;

        let match_in_lines =
            |text: &str, raw_pat: &str, re_opt: Option<&regex::Regex>| -> Option<String> {
                text.lines()
                    .find(|line| {
                        let trimmed = line.trim_end();
                        match re_opt {
                            Some(re) => re.is_match(trimmed),
                            None => trimmed.contains(raw_pat),
                        }
                    })
                    .map(|line| {
                        let mut truncated = false;
                        truncate_chars(line.trim(), 512, &mut truncated)
                    })
            };

        // Check the current rendered screen immediately before waiting so
        // persistent on-screen text (e.g. "PAUSED", "GAME OVER", "CrashLoopBackOff")
        // wakes immediately without needing another redraw.
        let mut initial_match: Option<TerminalWatchResult> = None;
        if let Some((raw_pat, re_opt)) = compiled_pattern.as_ref() {
            let snapshot = self
                .request_terminal_screen(conversation_id, Some(&tid), bounded_screen_chars)
                .await;
            if snapshot.status == TerminalScreenStatus::Available {
                if let Some(bounded_line) =
                    match_in_lines(&snapshot.viewport_text, raw_pat, re_opt.as_ref())
                {
                    pre_fetched_screen = Some(snapshot);
                    initial_match = Some(make_res(
                        Some(tid.clone()),
                        TerminalWatchStatus::Matched,
                        target.resolution,
                        target.candidates.clone(),
                        None,
                        None,
                        Some(bounded_line),
                        self.get_terminal_shell_state(&tid).await,
                    ));
                }
            }
        }

        let mut result = if let Some(matched) = initial_match {
            matched
        } else {
            loop {
                if cancel_token.is_cancelled() {
                    break make_res(
                        Some(tid.clone()),
                        TerminalWatchStatus::Cancelled,
                        target.resolution,
                        target.candidates.clone(),
                        Some("Watch cancelled by user".to_string()),
                        None,
                        None,
                        self.get_terminal_shell_state(&tid).await,
                    );
                }

                let now = tokio::time::Instant::now();
                if now >= deadline {
                    break make_res(
                        Some(tid.clone()),
                        TerminalWatchStatus::Timeout,
                        target.resolution,
                        target.candidates.clone(),
                        Some(format!(
                            "No matching terminal event within {} ms",
                            wait_duration.as_millis()
                        )),
                        None,
                        None,
                        self.get_terminal_shell_state(&tid).await,
                    );
                }
                let remaining = deadline - now;

                let shell_fut = async {
                    match shell_rx.as_mut() {
                        Some(rx) => rx.recv().await.ok(),
                        None => std::future::pending().await,
                    }
                };
                let output_fut = async {
                    match output_rx.as_mut() {
                        Some(rx) => rx.changed().await.is_ok(),
                        None => std::future::pending().await,
                    }
                };
                let screen_fut = async {
                    match screen_rx.as_mut() {
                        Some(rx) => match rx.recv().await {
                            Ok(ev) => Some(Some(ev)),
                            Err(broadcast::error::RecvError::Lagged(_)) => Some(None),
                            Err(broadcast::error::RecvError::Closed) => None,
                        },
                        None => std::future::pending().await,
                    }
                };

                let wake_fut = async {
                    match wake_notify.as_ref() {
                        Some(notify) => notify.notified().await,
                        None => std::future::pending().await,
                    }
                };

                tokio::select! {
                    biased;
                    _ = cancel_token.cancelled() => {
                        break make_res(
                            Some(tid.clone()),
                            TerminalWatchStatus::Cancelled,
                            target.resolution,
                            target.candidates.clone(),
                            Some("Watch cancelled by user".to_string()),
                            None,
                            None,
                            self.get_terminal_shell_state(&tid).await,
                        );
                    }
                    _ = wake_fut => {
                        break make_res(
                            Some(tid.clone()),
                            TerminalWatchStatus::Cancelled,
                            target.resolution,
                            target.candidates.clone(),
                            Some("Woke up: user sent a live steering message in chat — respond to the user immediately.".to_string()),
                            None,
                            None,
                            self.get_terminal_shell_state(&tid).await,
                        );
                    }
                    shell_ev = shell_fut => {
                        let Some(ev) = shell_ev else {
                            shell_rx = None;
                            continue;
                        };
                        if ev.kind == TerminalShellEventKind::CommandFinished {
                            let triggers = match wait_for {
                                TerminalWatchTarget::CommandExit | TerminalWatchTarget::Any => true,
                                TerminalWatchTarget::NonZeroExit => ev.exit_code.is_some_and(|c| c != 0),
                                TerminalWatchTarget::Pattern => false,
                            };
                            if triggers {
                                break make_res(
                                    Some(tid.clone()),
                                    TerminalWatchStatus::CommandExited,
                                    target.resolution,
                                    target.candidates.clone(),
                                    None,
                                    ev.exit_code,
                                    None,
                                    self.get_terminal_shell_state(&tid).await,
                                );
                            }
                        }
                    }
                    screen_ev = screen_fut => {
                        let Some(_) = screen_ev else {
                            screen_rx = None;
                            continue;
                        };
                        if let Some((raw_pat, re_opt)) = compiled_pattern.as_ref() {
                            let snapshot = self
                                .request_terminal_screen(
                                    conversation_id,
                                    Some(&tid),
                                    bounded_screen_chars,
                                )
                                .await;
                            if snapshot.status == TerminalScreenStatus::Available {
                                if let Some(bounded_line) =
                                    match_in_lines(&snapshot.viewport_text, raw_pat, re_opt.as_ref())
                                {
                                    pre_fetched_screen = Some(snapshot);
                                    break make_res(
                                        Some(tid.clone()),
                                        TerminalWatchStatus::Matched,
                                        target.resolution,
                                        target.candidates.clone(),
                                        None,
                                        None,
                                        Some(bounded_line),
                                        self.get_terminal_shell_state(&tid).await,
                                    );
                                }
                            }
                        }
                    }
                    changed = output_fut => {
                        if !changed {
                            output_rx = None;
                            continue;
                        }
                        if let Some((raw_pat, re_opt)) = compiled_pattern.as_ref() {
                            let new_chunk = {
                                let hist = self.output_history.read().await;
                                hist.get(&tid).map(|entry| {
                                    let start = scanned_offset
                                        .max(entry.start_offset)
                                        .saturating_sub(entry.start_offset) as usize;
                                    let mut idx = start.min(entry.data.len());
                                    while idx < entry.data.len() && !entry.data.is_char_boundary(idx) {
                                        idx += 1;
                                    }
                                    scanned_offset = entry.next_offset;
                                    entry.data[idx..].to_string()
                                })
                            };
                            if let Some(chunk) = new_chunk {
                                let clean = strip_ansi_escapes(&chunk);
                                if let Some(bounded_line) =
                                    match_in_lines(&clean, raw_pat, re_opt.as_ref())
                                {
                                    break make_res(
                                        Some(tid.clone()),
                                        TerminalWatchStatus::Matched,
                                        target.resolution,
                                        target.candidates.clone(),
                                        None,
                                        None,
                                        Some(bounded_line),
                                        self.get_terminal_shell_state(&tid).await,
                                    );
                                }
                            }
                        }
                    }
                    _ = tokio::time::sleep(remaining) => {
                        break make_res(
                            Some(tid.clone()),
                            TerminalWatchStatus::Timeout,
                            target.resolution,
                            target.candidates.clone(),
                            Some(format!(
                                "No matching terminal event within {} ms",
                                wait_duration.as_millis()
                            )),
                            None,
                            None,
                            self.get_terminal_shell_state(&tid).await,
                        );
                    }
                }
            }
        };

        drop(watch_guard);

        if include_screen
            && matches!(
                result.status,
                TerminalWatchStatus::CommandExited
                    | TerminalWatchStatus::Matched
                    | TerminalWatchStatus::Timeout
            )
        {
            result.screen = match pre_fetched_screen {
                Some(snap) => Some(snap),
                None => Some(
                    self.request_terminal_screen_with_options(
                        conversation_id,
                        Some(&tid),
                        super::TerminalScreenOptions {
                            max_chars: bounded_screen_chars,
                            since_fingerprint: None,
                            include_row_numbers: false,
                            trim_trailing_spaces: true,
                            region: super::TerminalRegionBounds::default(),
                            skip_cache: false,
                            find_pattern: None,
                        },
                    )
                    .await,
                ),
            };
        }

        result
    }
}
