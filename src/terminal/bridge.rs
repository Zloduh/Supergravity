//! Frontend RPC bridge for terminal screen snapshots, PNG images, selections,
//! draft write-backs, and screen-change notifications.

use tauri::Emitter;
use tokio::sync::oneshot;
use uuid::Uuid;

use super::{
    set_terminal_state_bridge_reached, set_terminal_state_resolution, truncate_chars,
    unavailable_image, unavailable_screen, unavailable_selection,
    unavailable_terminal_state_with_resolution, PendingTerminalStateRequest,
    TerminalDraftWritebackMode, TerminalDraftWritebackPayload, TerminalDraftWritebackResult,
    TerminalDraftWritebackStatus, TerminalImageSnapshot, TerminalManager, TerminalRegionBounds,
    TerminalScreenChangeEvent, TerminalScreenOptions, TerminalScreenSnapshot,
    TerminalScreenStatus, TerminalSelectionSnapshot, TerminalStateRequestEvent,
    TerminalStateRequestType, TerminalStateResponse, TerminalTargetResolution,
};

impl TerminalManager {
    pub async fn request_terminal_screen(
        &self,
        conversation_id: &str,
        terminal_id: Option<&str>,
        max_chars: usize,
    ) -> TerminalScreenSnapshot {
        self.request_terminal_screen_with_options(
            conversation_id,
            terminal_id,
            TerminalScreenOptions {
                max_chars,
                ..TerminalScreenOptions::default()
            },
        )
        .await
    }

    pub async fn request_terminal_screen_with_options(
        &self,
        conversation_id: &str,
        terminal_id: Option<&str>,
        options: TerminalScreenOptions<'_>,
    ) -> TerminalScreenSnapshot {
        let max_chars = if options.max_chars == 0 {
            16_000
        } else {
            options.max_chars
        };
        let mut snapshot = match self
            .request_terminal_state_full(
                conversation_id,
                terminal_id,
                TerminalStateRequestType::Screen,
                max_chars,
                None,
                options.since_fingerprint.map(str::to_string),
                options.include_row_numbers,
                options.trim_trailing_spaces,
                false,
                options.region,
                options.skip_cache,
                options.find_pattern.map(str::to_string),
            )
            .await
        {
            TerminalStateResponse::Screen { snapshot } => snapshot,
            TerminalStateResponse::Selection { .. }
            | TerminalStateResponse::DraftWriteback { .. }
            | TerminalStateResponse::Image { .. } => unavailable_screen(
                terminal_id.unwrap_or_default(),
                "Terminal screen request returned an unexpected response",
            ),
        };
        if !snapshot.terminal_id.is_empty() {
            snapshot.human_idle_ms = self.human_idle_ms(&snapshot.terminal_id).await;
            snapshot.shell_state = self.get_terminal_shell_state(&snapshot.terminal_id).await;
        }
        snapshot
    }

    pub async fn request_terminal_image(
        &self,
        conversation_id: &str,
        terminal_id: Option<&str>,
        include_ruler: bool,
    ) -> TerminalImageSnapshot {
        self.request_terminal_image_with_region(
            conversation_id,
            terminal_id,
            include_ruler,
            TerminalRegionBounds::default(),
        )
        .await
    }

    pub async fn request_terminal_image_with_region(
        &self,
        conversation_id: &str,
        terminal_id: Option<&str>,
        include_ruler: bool,
        region: TerminalRegionBounds,
    ) -> TerminalImageSnapshot {
        match self
            .request_terminal_state_full(
                conversation_id,
                terminal_id,
                TerminalStateRequestType::Image,
                16_000,
                None,
                None,
                false,
                false,
                include_ruler,
                region,
                false,
                None,
            )
            .await
        {
            TerminalStateResponse::Image { image } => image,
            TerminalStateResponse::Screen { .. }
            | TerminalStateResponse::Selection { .. }
            | TerminalStateResponse::DraftWriteback { .. } => unavailable_image(
                terminal_id.unwrap_or_default(),
                "Terminal image request returned an unexpected response",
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
            | TerminalStateResponse::DraftWriteback { .. }
            | TerminalStateResponse::Image { .. } => unavailable_selection(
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
            TerminalStateResponse::Screen { .. }
            | TerminalStateResponse::Selection { .. }
            | TerminalStateResponse::Image { .. } => TerminalDraftWritebackResult {
                terminal_id,
                bridge_reached: false,
                status: TerminalDraftWritebackStatus::Unavailable,
                resolution: selection.resolution,
                candidates: selection.candidates,
                mode: Some(mode),
                reason: Some("Terminal state bridge returned the wrong response type".into()),
            },
        }
    }

    pub(super) async fn request_terminal_state(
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

    pub(super) async fn request_terminal_state_with_payload(
        &self,
        conversation_id: &str,
        terminal_id: Option<&str>,
        request_type: TerminalStateRequestType,
        max_chars: usize,
        writeback_payload: Option<TerminalDraftWritebackPayload>,
    ) -> TerminalStateResponse {
        self.request_terminal_state_full(
            conversation_id,
            terminal_id,
            request_type,
            max_chars,
            writeback_payload,
            None,
            false,
            false,
            false,
            TerminalRegionBounds::default(),
            false,
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) async fn request_terminal_state_full(
        &self,
        conversation_id: &str,
        terminal_id: Option<&str>,
        request_type: TerminalStateRequestType,
        max_chars: usize,
        writeback_payload: Option<TerminalDraftWritebackPayload>,
        since_fingerprint: Option<String>,
        include_row_numbers: bool,
        trim_trailing_spaces: bool,
        include_ruler: bool,
        region: TerminalRegionBounds,
        skip_cache: bool,
        find_pattern: Option<String>,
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
            TerminalStateRequestType::Selection
            | TerminalStateRequestType::DraftWriteback
            | TerminalStateRequestType::Image => max_chars.clamp(1, 16_000),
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
            since_fingerprint,
            include_row_numbers,
            trim_trailing_spaces,
            include_ruler,
            row_start: region.row_start,
            row_end: region.row_end,
            col_start: region.col_start,
            col_end: region.col_end,
            skip_cache,
            find_pattern,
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
            TerminalStateResponse::Image { image } => {
                (TerminalStateRequestType::Image, &image.terminal_id)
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
                if let Some(cursor_line) = snapshot.cursor_line.as_mut() {
                    let mut t = false;
                    *cursor_line = truncate_chars(cursor_line, 512, &mut t);
                }
                snapshot.highlighted_rows.truncate(12);
                for h in &mut snapshot.highlighted_rows {
                    let mut t = false;
                    h.text = truncate_chars(&h.text, 512, &mut t);
                    h.style = truncate_chars(&h.style, 16, &mut t);
                }
                snapshot.changed_cells.truncate(128);
                for cell in &mut snapshot.changed_cells {
                    let mut t = false;
                    cell.text = truncate_chars(&cell.text, 256, &mut t);
                }
                snapshot.found_cells.truncate(64);
                for cell in &mut snapshot.found_cells {
                    let mut t = false;
                    cell.text = truncate_chars(&cell.text, 256, &mut t);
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
            TerminalStateResponse::Image { image } => {
                const MAX_TERMINAL_IMAGE_BASE64_BYTES: usize = 8 * 1024 * 1024;
                image.captured_at = {
                    let mut t = false;
                    truncate_chars(&image.captured_at, 64, &mut t)
                };
                if let Some(reason) = image.reason.as_mut() {
                    let mut t = false;
                    *reason = truncate_chars(reason, 512, &mut t);
                }
                if let Some(buf) = image.active_buffer.as_mut() {
                    let mut t = false;
                    *buf = truncate_chars(buf, 32, &mut t);
                }
                if image
                    .data_base64
                    .as_ref()
                    .is_some_and(|b64| b64.len() > MAX_TERMINAL_IMAGE_BASE64_BYTES)
                {
                    image.status = TerminalScreenStatus::Unavailable;
                    image.data_base64 = None;
                    image.reason = Some(
                        "Captured terminal image exceeded size limit (6 MiB).".to_string(),
                    );
                }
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
}
