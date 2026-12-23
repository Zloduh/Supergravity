//! Embedded Browser Management for Supergravity
//!
//! Manages per-conversation browser sessions backed by `BrowserBackend`
//! (`WryBrowserBackend` by default), exposing navigation, history, DOM
//! snapshots, console log capture, JS evaluation, and viewport screenshots.

pub mod backend;
pub mod mcp;
pub mod wry_backend;

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{anyhow, Result};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use tauri::Emitter;
use tokio::sync::RwLock;
use uuid::Uuid;

use backend::{BackendWebviewEvent, BrowserBackend};
use wry_backend::WryBrowserBackend;

const MAX_CONSOLE_ENTRIES: usize = 200;
const BRIDGE_SCRIPT: &str = include_str!("bridge.js");

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct LogicalBounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Default for LogicalBounds {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            width: 420.0,
            height: 600.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BrowserConsoleEntry {
    pub level: String,
    pub message: String,
    pub source: Option<String>,
    pub line: Option<u32>,
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserSession {
    pub id: String,
    pub conversation_id: Option<String>,
    pub url: String,
    pub title: String,
    pub is_loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub visible: bool,
    pub bounds: LogicalBounds,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserSnapshotResult {
    pub page_id: String,
    pub url: String,
    pub title: String,
    pub generation: u64,
    pub tree: String,
    pub element_count: usize,
    pub truncated: bool,
}

struct SessionRecord {
    session: BrowserSession,
    history: Vec<String>,
    history_index: usize,
    console_entries: VecDeque<BrowserConsoleEntry>,
    snapshot_generation: u64,
}

impl SessionRecord {
    fn sync_history_flags(&mut self) {
        self.session.can_go_back = self.history_index > 0;
        self.session.can_go_forward = self.history_index + 1 < self.history.len();
    }

    fn push_history(&mut self, url: &str) {
        if let Some(current) = self.history.get(self.history_index) {
            if current == url {
                self.sync_history_flags();
                return;
            }
        }
        self.history.truncate(self.history_index + 1);
        self.history.push(url.to_string());
        self.history_index = self.history.len().saturating_sub(1);
        self.sync_history_flags();
    }

    fn push_console(&mut self, entry: BrowserConsoleEntry) {
        self.console_entries.push_back(entry);
        while self.console_entries.len() > MAX_CONSOLE_ENTRIES {
            self.console_entries.pop_front();
        }
    }
}

pub fn normalize_and_validate_url(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(anyhow!("URL cannot be empty"));
    }
    if trimmed.eq_ignore_ascii_case("about:blank") {
        return Ok("about:blank".to_string());
    }

    let candidate = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        let host_part = trimmed.split('/').next().unwrap_or(trimmed);
        let host_only = host_part.split(':').next().unwrap_or(host_part);
        let is_local = host_only.eq_ignore_ascii_case("localhost")
            || host_only == "127.0.0.1"
            || host_only == "[::1]"
            || host_only.ends_with(".local");
        if is_local {
            format!("http://{}", trimmed)
        } else {
            format!("https://{}", trimmed)
        }
    };

    let parsed: url::Url = candidate
        .parse()
        .map_err(|e| anyhow!("Invalid URL '{}': {}", raw, e))?;
    match parsed.scheme() {
        "http" | "https" | "about" => {
            if let Some(host_str) = parsed.host_str() {
                let lower_host = host_str.trim_end_matches('.').to_lowercase();
                if lower_host == "metadata.google.internal"
                    || lower_host == "metadata.goog"
                    || lower_host.ends_with(".metadata.google.internal")
                {
                    return Err(anyhow!(
                        "Blocked navigation to cloud metadata endpoint '{}'",
                        host_str
                    ));
                }
                let ip_candidate = host_str.trim_start_matches('[').trim_end_matches(']');
                if let Ok(ip) = ip_candidate.parse::<std::net::IpAddr>() {
                    if crate::agent::web::is_cloud_metadata_ip(ip) {
                        return Err(anyhow!(
                            "Blocked navigation to cloud metadata IP '{}'",
                            ip
                        ));
                    }
                }
            }
            Ok(parsed.to_string())
        }
        other => Err(anyhow!(
            "Unsupported URL scheme '{}': only http://, https://, and about:blank are allowed",
            other
        )),
    }
}

pub struct BrowserManager {
    backend: Arc<dyn BrowserBackend>,
    sessions: Arc<RwLock<HashMap<String, SessionRecord>>>,
    app_handle: Arc<RwLock<Option<tauri::AppHandle>>>,
    /// Approval gate for local/private destinations, set by the agent engine.
    /// Signature: (conversation_id, url) -> allowed. Unset means allow
    /// (metadata/scheme floors still apply in the backend).
    local_network_gate: Arc<RwLock<Option<Arc<LocalNetworkGate>>>>,
}

pub type LocalNetworkGate =
    dyn Fn(&str, &str) -> std::pin::Pin<Box<dyn std::future::Future<Output = bool> + Send>>
        + Send
        + Sync;

impl BrowserManager {
    pub fn new_wry() -> Arc<Self> {
        Self::new(Arc::new(WryBrowserBackend::new()))
    }

    pub fn new(backend: Arc<dyn BrowserBackend>) -> Arc<Self> {
        Arc::new(Self {
            backend,
            sessions: Arc::new(RwLock::new(HashMap::new())),
            app_handle: Arc::new(RwLock::new(None)),
            local_network_gate: Arc::new(RwLock::new(None)),
        })
    }

    pub fn set_local_network_gate(&self, gate: Arc<LocalNetworkGate>) {
        if let Ok(mut guard) = self.local_network_gate.try_write() {
            *guard = Some(gate);
        }
    }

    /// Whether a local/private destination may be navigated to. Defaults to
    /// allowed when no gate is installed (hard floors still apply).
    pub async fn local_network_allowed(&self, conversation_id: Option<&str>, url: &str) -> bool {
        let gate = self.local_network_gate.read().await.clone();
        match gate {
            Some(gate) => gate(conversation_id.unwrap_or(""), url).await,
            None => true,
        }
    }

    pub fn set_app_handle(&self, handle: tauri::AppHandle) {
        if let Ok(mut guard) = self.app_handle.try_write() {
            *guard = Some(handle);
        }
    }

    pub async fn get_app_handle(&self) -> Option<tauri::AppHandle> {
        self.app_handle.read().await.clone()
    }

    fn dummy_app_handle_error() -> anyhow::Error {
        anyhow!("Embedded browser requires an active desktop window (AppHandle unavailable)")
    }

    async fn emit_state_changed(&self, session: &BrowserSession) {
        if let Some(app) = self.app_handle.read().await.clone() {
            let _ = app.emit("browser:state-changed", session);
        }
    }

    pub async fn emit_agent_activity(
        &self,
        session_id: &str,
        conversation_id: Option<&str>,
        action: &str,
        detail: &str,
    ) {
        if let Some(app) = self.app_handle.read().await.clone() {
            let _ = app.emit(
                "browser:agent-activity",
                serde_json::json!({
                    "session_id": session_id,
                    "conversation_id": conversation_id,
                    "action": action,
                    "detail": detail,
                }),
            );
        }
    }

    pub async fn open_session(
        &self,
        url: &str,
        conversation_id: Option<&str>,
        session_id: Option<&str>,
        bounds: Option<LogicalBounds>,
        visible: bool,
    ) -> Result<BrowserSession> {
        let normalized_url = normalize_and_validate_url(url)?;
        let id = session_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| format!("browser-{}", Uuid::new_v4()));

        let existing = {
            let guard = self.sessions.read().await;
            guard.contains_key(&id)
        };
        if existing {
            return self.navigate(&id, &normalized_url).await;
        }

        let app = self
            .app_handle
            .read()
            .await
            .clone()
            .ok_or_else(Self::dummy_app_handle_error)?;

        let effective_bounds = bounds.unwrap_or_default();
        let sessions_ref = self.sessions.clone();
        let app_for_ev = app.clone();
        let on_event = Arc::new(move |ev: BackendWebviewEvent| {
            let sessions_ref = sessions_ref.clone();
            let app_for_ev = app_for_ev.clone();
            tokio::spawn(async move {
                let updated: Option<BrowserSession> = {
                    let mut guard = sessions_ref.write().await;
                    match ev {
                        BackendWebviewEvent::PageLoadStarted { session_id, url } => {
                            if let Some(rec) = guard.get_mut(&session_id) {
                                rec.session.is_loading = true;
                                if !url.is_empty() {
                                    rec.session.url = url.clone();
                                    rec.push_history(&url);
                                }
                                Some(rec.session.clone())
                            } else {
                                None
                            }
                        }
                        BackendWebviewEvent::PageLoadFinished { session_id, url } => {
                            if let Some(rec) = guard.get_mut(&session_id) {
                                rec.session.is_loading = false;
                                if !url.is_empty() {
                                    rec.session.url = url.clone();
                                    rec.push_history(&url);
                                }
                                Some(rec.session.clone())
                            } else {
                                None
                            }
                        }
                    }
                };
                if let Some(session) = updated {
                    let _ = app_for_ev.emit("browser:state-changed", &session);
                }
            });
        });

        self.backend
            .create_webview(
                &app,
                &id,
                &normalized_url,
                effective_bounds,
                visible,
                BRIDGE_SCRIPT,
                on_event,
            )
            .await?;

        let session = BrowserSession {
            id: id.clone(),
            conversation_id: conversation_id.map(ToString::to_string),
            url: normalized_url.clone(),
            title: normalized_url.clone(),
            is_loading: true,
            can_go_back: false,
            can_go_forward: false,
            visible,
            bounds: effective_bounds,
            created_at: Utc::now().to_rfc3339(),
        };

        let mut rec = SessionRecord {
            session: session.clone(),
            history: vec![normalized_url],
            history_index: 0,
            console_entries: VecDeque::new(),
            snapshot_generation: 0,
        };
        rec.sync_history_flags();

        self.sessions.write().await.insert(id, rec);
        self.emit_state_changed(&session).await;
        Ok(session)
    }

    pub async fn navigate(&self, session_id: &str, url: &str) -> Result<BrowserSession> {
        let normalized_url = normalize_and_validate_url(url)?;
        let app = self
            .app_handle
            .read()
            .await
            .clone()
            .ok_or_else(Self::dummy_app_handle_error)?;

        {
            let guard = self.sessions.read().await;
            if !guard.contains_key(session_id) {
                return Err(anyhow!("Browser session '{}' not found", session_id));
            }
        }

        self.backend.navigate(&app, session_id, &normalized_url).await?;

        let session = {
            let mut guard = self.sessions.write().await;
            let rec = guard
                .get_mut(session_id)
                .ok_or_else(|| anyhow!("Browser session '{}' not found", session_id))?;
            rec.session.url = normalized_url.clone();
            rec.session.is_loading = true;
            rec.push_history(&normalized_url);
            rec.session.clone()
        };
        self.emit_state_changed(&session).await;
        Ok(session)
    }

    pub async fn go_back(&self, session_id: &str) -> Result<BrowserSession> {
        let app = self
            .app_handle
            .read()
            .await
            .clone()
            .ok_or_else(Self::dummy_app_handle_error)?;

        self.backend.go_back(&app, session_id).await?;
        let session = {
            let mut guard = self.sessions.write().await;
            let rec = guard
                .get_mut(session_id)
                .ok_or_else(|| anyhow!("Browser session '{}' not found", session_id))?;
            if rec.history_index > 0 {
                rec.history_index -= 1;
                if let Some(u) = rec.history.get(rec.history_index).cloned() {
                    rec.session.url = u;
                }
            }
            rec.sync_history_flags();
            rec.session.clone()
        };
        self.emit_state_changed(&session).await;
        Ok(session)
    }

    pub async fn go_forward(&self, session_id: &str) -> Result<BrowserSession> {
        let app = self
            .app_handle
            .read()
            .await
            .clone()
            .ok_or_else(Self::dummy_app_handle_error)?;

        self.backend.go_forward(&app, session_id).await?;
        let session = {
            let mut guard = self.sessions.write().await;
            let rec = guard
                .get_mut(session_id)
                .ok_or_else(|| anyhow!("Browser session '{}' not found", session_id))?;
            if rec.history_index + 1 < rec.history.len() {
                rec.history_index += 1;
                if let Some(u) = rec.history.get(rec.history_index).cloned() {
                    rec.session.url = u;
                }
            }
            rec.sync_history_flags();
            rec.session.clone()
        };
        self.emit_state_changed(&session).await;
        Ok(session)
    }

    pub async fn reload(&self, session_id: &str) -> Result<BrowserSession> {
        let app = self
            .app_handle
            .read()
            .await
            .clone()
            .ok_or_else(Self::dummy_app_handle_error)?;

        self.backend.reload(&app, session_id).await?;
        let session = {
            let mut guard = self.sessions.write().await;
            let rec = guard
                .get_mut(session_id)
                .ok_or_else(|| anyhow!("Browser session '{}' not found", session_id))?;
            rec.session.is_loading = true;
            rec.session.clone()
        };
        self.emit_state_changed(&session).await;
        Ok(session)
    }

    pub async fn set_bounds(&self, session_id: &str, bounds: LogicalBounds) -> Result<()> {
        let app = self
            .app_handle
            .read()
            .await
            .clone()
            .ok_or_else(Self::dummy_app_handle_error)?;

        self.backend.set_bounds(&app, session_id, bounds).await?;
        if let Some(rec) = self.sessions.write().await.get_mut(session_id) {
            rec.session.bounds = bounds;
        }
        Ok(())
    }

    pub async fn set_visible(&self, session_id: &str, visible: bool) -> Result<()> {
        let app = self
            .app_handle
            .read()
            .await
            .clone()
            .ok_or_else(Self::dummy_app_handle_error)?;

        self.backend.set_visible(&app, session_id, visible).await?;
        let updated = {
            let mut guard = self.sessions.write().await;
            if let Some(rec) = guard.get_mut(session_id) {
                rec.session.visible = visible;
                Some(rec.session.clone())
            } else {
                None
            }
        };
        if let Some(s) = updated {
            self.emit_state_changed(&s).await;
        }
        Ok(())
    }

    pub async fn close_session(&self, session_id: &str) -> Result<()> {
        if let Some(app) = self.app_handle.read().await.clone() {
            let _ = self.backend.close_webview(&app, session_id).await;
            let _ = app.emit("browser:session-closed", serde_json::json!({ "session_id": session_id }));
        }
        self.sessions.write().await.remove(session_id);
        Ok(())
    }

    pub async fn close_sessions_for_conversation(&self, conversation_id: &str) -> Result<()> {
        let ids: Vec<String> = {
            let guard = self.sessions.read().await;
            guard
                .iter()
                .filter(|(_, r)| r.session.conversation_id.as_deref() == Some(conversation_id))
                .map(|(id, _)| id.clone())
                .collect()
        };
        for id in ids {
            self.close_session(&id).await?;
        }
        Ok(())
    }

    pub async fn close_all_sessions(&self) {
        let ids: Vec<String> = self.sessions.read().await.keys().cloned().collect();
        for id in ids {
            let _ = self.close_session(&id).await;
        }
    }

    pub async fn list_sessions(&self, conversation_id: Option<&str>) -> Vec<BrowserSession> {
        let guard = self.sessions.read().await;
        let mut out: Vec<BrowserSession> = guard
            .values()
            .filter(|r| match conversation_id {
                Some(cid) => r.session.conversation_id.as_deref() == Some(cid),
                None => true,
            })
            .map(|r| r.session.clone())
            .collect();
        out.sort_by(|a, b| a.created_at.cmp(&b.created_at));
        out
    }

    pub async fn get_session(&self, session_id: &str) -> Option<BrowserSession> {
        self.sessions
            .read()
            .await
            .get(session_id)
            .map(|r| r.session.clone())
    }

    pub async fn resolve_session_for_conversation(
        &self,
        conversation_id: Option<&str>,
        page_id: Option<&str>,
    ) -> Result<BrowserSession> {
        if let Some(pid) = page_id.map(str::trim).filter(|s| !s.is_empty()) {
            let session = self
                .get_session(pid)
                .await
                .ok_or_else(|| anyhow!("Browser page '{}' not found", pid))?;
            if let (Some(req_cid), Some(owner_cid)) = (conversation_id, session.conversation_id.as_deref()) {
                if req_cid != owner_cid {
                    return Err(anyhow!(
                        "Browser page '{}' belongs to another conversation",
                        pid
                    ));
                }
            }
            return Ok(session);
        }

        let list = self.list_sessions(conversation_id).await;
        list.into_iter()
            .find(|s| s.visible)
            .or_else(|| None)
            .ok_or_else(|| anyhow!("No open browser page for this conversation; call open_browser or navigate_page first."))
            .or_else(|err| {
                // If none visible, pick the most recently created session for the conversation
                Err(err)
            })
    }

    pub async fn resolve_or_latest_session(
        &self,
        conversation_id: Option<&str>,
        page_id: Option<&str>,
    ) -> Result<BrowserSession> {
        if let Some(pid) = page_id.map(str::trim).filter(|s| !s.is_empty()) {
            return self.resolve_session_for_conversation(conversation_id, Some(pid)).await;
        }
        let list = self.list_sessions(conversation_id).await;
        list.iter()
            .find(|s| s.visible)
            .cloned()
            .or_else(|| list.into_iter().last())
            .ok_or_else(|| {
                anyhow!("No open browser page for this conversation; call open_browser or navigate_page first.")
            })
    }

    pub async fn eval_js(&self, session_id: &str, script: &str) -> Result<serde_json::Value> {
        let app = self
            .app_handle
            .read()
            .await
            .clone()
            .ok_or_else(Self::dummy_app_handle_error)?;
        if !self.sessions.read().await.contains_key(session_id) {
            return Err(anyhow!("Browser session '{}' not found", session_id));
        }
        self.backend.eval_js(&app, session_id, script).await
    }

    pub async fn drain_page_console(&self, session_id: &str) -> Result<()> {
        let script = "return window.__supergravity_browser ? window.__supergravity_browser.drainConsole() : [];";
        let val = self.eval_js(session_id, script).await?;
        let entries: Vec<BrowserConsoleEntry> = serde_json::from_value(val).unwrap_or_default();
        if !entries.is_empty() {
            let mut guard = self.sessions.write().await;
            if let Some(rec) = guard.get_mut(session_id) {
                for entry in entries {
                    rec.push_console(entry);
                }
            }
        }
        Ok(())
    }

    pub async fn sync_page_metadata(&self, session_id: &str) -> Result<BrowserSession> {
        let script = "return window.__supergravity_browser ? window.__supergravity_browser.getMeta() : { url: location.href, title: document.title || '', readyState: document.readyState };";
        let val = self.eval_js(session_id, script).await?;
        let url = val.get("url").and_then(|v| v.as_str()).map(ToString::to_string);
        let title = val.get("title").and_then(|v| v.as_str()).map(ToString::to_string);
        let ready = val
            .get("readyState")
            .and_then(|v| v.as_str())
            .map(|s| s != "complete")
            .unwrap_or(false);

        let session = {
            let mut guard = self.sessions.write().await;
            let rec = guard
                .get_mut(session_id)
                .ok_or_else(|| anyhow!("Browser session '{}' not found", session_id))?;
            if let Some(u) = url.filter(|s| !s.is_empty()) {
                rec.session.url = u.clone();
                rec.push_history(&u);
            }
            if let Some(t) = title.filter(|s| !s.is_empty()) {
                rec.session.title = t;
            }
            rec.session.is_loading = ready;
            rec.session.clone()
        };
        self.emit_state_changed(&session).await;
        Ok(session)
    }

    pub async fn take_snapshot(
        &self,
        session_id: &str,
        selector: Option<&str>,
        max_chars: Option<usize>,
    ) -> Result<BrowserSnapshotResult> {
        let _ = self.drain_page_console(session_id).await;
        let sel_json = serde_json::to_string(&selector)?;
        let cap = max_chars.unwrap_or(16_000).clamp(500, 50_000);
        let script = format!(
            "if (!window.__supergravity_browser) throw new Error('Browser bridge not initialized'); return window.__supergravity_browser.snapshot({sel_json}, {cap});"
        );
        let val = self.eval_js(session_id, &script).await?;
        let url = val
            .get("url")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let title = val
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let tree = val
            .get("tree")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let element_count = val
            .get("elementCount")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as usize;
        let truncated = val
            .get("truncated")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        let generation = {
            let mut guard = self.sessions.write().await;
            let rec = guard
                .get_mut(session_id)
                .ok_or_else(|| anyhow!("Browser session '{}' not found", session_id))?;
            rec.snapshot_generation += 1;
            if !url.is_empty() {
                rec.session.url = url.clone();
            }
            if !title.is_empty() {
                rec.session.title = title.clone();
            }
            rec.snapshot_generation
        };

        Ok(BrowserSnapshotResult {
            page_id: session_id.to_string(),
            url,
            title,
            generation,
            tree,
            element_count,
            truncated,
        })
    }

    pub async fn click_uid(&self, session_id: &str, uid: u64) -> Result<serde_json::Value> {
        let script = format!(
            "if (!window.__supergravity_browser) throw new Error('Browser bridge not initialized'); return window.__supergravity_browser.clickUid({uid});"
        );
        let res = self.eval_js(session_id, &script).await?;
        let _ = self.drain_page_console(session_id).await;
        Ok(res)
    }

    pub async fn fill_uid(
        &self,
        session_id: &str,
        uid: u64,
        value: &str,
        submit: bool,
    ) -> Result<serde_json::Value> {
        let val_json = serde_json::to_string(value)?;
        let script = format!(
            "if (!window.__supergravity_browser) throw new Error('Browser bridge not initialized'); return window.__supergravity_browser.fillUid({uid}, {val_json}, {submit});"
        );
        let res = self.eval_js(session_id, &script).await?;
        let _ = self.drain_page_console(session_id).await;
        Ok(res)
    }

    pub async fn press_key(
        &self,
        session_id: &str,
        key: &str,
        modifiers: &[String],
    ) -> Result<serde_json::Value> {
        let key_json = serde_json::to_string(key)?;
        let mods_json = serde_json::to_string(modifiers)?;
        let script = format!(
            "if (!window.__supergravity_browser) throw new Error('Browser bridge not initialized'); return window.__supergravity_browser.pressKey({key_json}, {mods_json});"
        );
        let res = self.eval_js(session_id, &script).await?;
        let _ = self.drain_page_console(session_id).await;
        Ok(res)
    }

    /// Validate a caller-supplied screenshot path: reject absolute paths and
    /// `..` escapes so the write stays inside the app temp directory.
    fn screenshot_target_path(file_path: &str) -> Result<PathBuf> {
        let trimmed = file_path.trim();
        if trimmed.is_empty() {
            return Err(anyhow!("filePath must not be empty"));
        }
        let p = PathBuf::from(trimmed);
        if p.is_absolute() {
            return Err(anyhow!(
                "filePath must be relative to the app temp directory: {trimmed}"
            ));
        }
        let mut comps = p.components();
        let mut depth = 0usize;
        for comp in comps {
            match comp {
                std::path::Component::ParentDir => {
                    return Err(anyhow!(
                        "filePath must not contain '..' segments: {trimmed}"
                    ));
                }
                std::path::Component::Normal(_) => {
                    depth += 1;
                }
                _ => {}
            }
        }
        if depth == 0 {
            return Err(anyhow!("filePath must name a file: {trimmed}"));
        }
        Ok(std::env::temp_dir().join(p))
    }

    pub async fn take_screenshot(
        &self,
        session_id: &str,
        file_path: Option<&str>,
    ) -> Result<(String, Vec<u8>)> {
        let app = self
            .app_handle
            .read()
            .await
            .clone()
            .ok_or_else(Self::dummy_app_handle_error)?;
        if !self.sessions.read().await.contains_key(session_id) {
            return Err(anyhow!("Browser session '{}' not found", session_id));
        }

        let png_bytes = self.backend.take_screenshot(&app, session_id).await?;
        let target_path: PathBuf = match file_path.map(str::trim).filter(|s| !s.is_empty()) {
            Some(p) => Self::screenshot_target_path(p)?,
            None => std::env::temp_dir().join(format!(
                "supergravity-browser-{}-{}.png",
                session_id,
                Uuid::new_v4()
            )),
        };
        if let Some(parent) = target_path.parent() {
            if !parent.as_os_str().is_empty() {
                tokio::fs::create_dir_all(parent).await?;
            }
        }
        tokio::fs::write(&target_path, &png_bytes).await?;
        Ok((target_path.to_string_lossy().to_string(), png_bytes))
    }

    pub async fn get_console_logs(
        &self,
        session_id: &str,
        level: Option<&str>,
        clear: bool,
        limit: usize,
    ) -> Result<Vec<BrowserConsoleEntry>> {
        let _ = self.drain_page_console(session_id).await;
        let mut guard = self.sessions.write().await;
        let rec = guard
            .get_mut(session_id)
            .ok_or_else(|| anyhow!("Browser session '{}' not found", session_id))?;

        let level_filter = level.map(str::trim).filter(|s| !s.is_empty());
        let mut items: Vec<BrowserConsoleEntry> = rec
            .console_entries
            .iter()
            .filter(|e| match level_filter {
                Some(lvl) => e.level.eq_ignore_ascii_case(lvl),
                None => true,
            })
            .cloned()
            .collect();

        let cap = limit.clamp(1, MAX_CONSOLE_ENTRIES);
        if items.len() > cap {
            items = items.split_off(items.len() - cap);
        }

        if clear {
            rec.console_entries.clear();
        }
        Ok(items)
    }

    /// Test helper: injects console entries directly without a live webview.
    #[cfg(test)]
    pub async fn push_console_for_test(&self, session_id: &str, entry: BrowserConsoleEntry) {
        if let Some(rec) = self.sessions.write().await.get_mut(session_id) {
            rec.push_console(entry);
        }
    }

    /// Test helper: registers a session directly without requiring a live `AppHandle`.
    #[cfg(test)]
    pub async fn register_session_for_test(
        &self,
        session_id: &str,
        conversation_id: Option<&str>,
        url: &str,
        visible: bool,
    ) -> BrowserSession {
        let session = BrowserSession {
            id: session_id.to_string(),
            conversation_id: conversation_id.map(ToString::to_string),
            url: url.to_string(),
            title: url.to_string(),
            is_loading: false,
            can_go_back: false,
            can_go_forward: false,
            visible,
            bounds: LogicalBounds::default(),
            created_at: Utc::now().to_rfc3339(),
        };
        let rec = SessionRecord {
            session: session.clone(),
            history: vec![url.to_string()],
            history_index: 0,
            console_entries: VecDeque::new(),
            snapshot_generation: 0,
        };
        self.sessions.write().await.insert(session_id.to_string(), rec);
        session
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_validates_urls() {
        assert_eq!(
            normalize_and_validate_url("github.com/servo/servo").unwrap(),
            "https://github.com/servo/servo"
        );
        assert_eq!(
            normalize_and_validate_url("localhost:3000/app").unwrap(),
            "http://localhost:3000/app"
        );
        assert_eq!(
            normalize_and_validate_url("127.0.0.1:8080").unwrap(),
            "http://127.0.0.1:8080/"
        );
        assert_eq!(
            normalize_and_validate_url("about:blank").unwrap(),
            "about:blank"
        );
        assert!(normalize_and_validate_url("file:///etc/passwd").is_err());
        assert!(normalize_and_validate_url("javascript:alert(1)").is_err());
        assert!(normalize_and_validate_url("tauri://localhost").is_err());
        assert!(normalize_and_validate_url("   ").is_err());
    }

    #[tokio::test]
    async fn console_ring_buffer_and_filtering_respects_cap_and_clear() {
        let mgr = BrowserManager::new_wry();
        mgr.register_session_for_test("b1", Some("conv-1"), "https://example.com", true)
            .await;

        for i in 0..210 {
            mgr.push_console_for_test(
                "b1",
                BrowserConsoleEntry {
                    level: if i % 2 == 0 { "error" } else { "log" }.to_string(),
                    message: format!("msg-{i}"),
                    source: None,
                    line: None,
                    timestamp: "2026-12-19T00:00:00Z".to_string(),
                },
            )
            .await;
        }

        let all = mgr.get_console_logs("b1", None, false, 200).await.unwrap();
        assert_eq!(all.len(), 200);
        assert_eq!(all.first().unwrap().message, "msg-10");

        let errors_only = mgr
            .get_console_logs("b1", Some("error"), true, 50)
            .await
            .unwrap();
        assert_eq!(errors_only.len(), 50);
        assert!(errors_only.iter().all(|e| e.level == "error"));

        let after_clear = mgr.get_console_logs("b1", None, false, 50).await.unwrap();
        assert!(after_clear.is_empty());
    }

    #[tokio::test]
    async fn resolves_sessions_scoped_to_conversation() {
        let mgr = BrowserManager::new_wry();
        mgr.register_session_for_test("b1", Some("conv-1"), "https://a.example", false)
            .await;
        mgr.register_session_for_test("b2", Some("conv-1"), "https://b.example", true)
            .await;
        mgr.register_session_for_test("b3", Some("conv-2"), "https://c.example", true)
            .await;

        let resolved = mgr
            .resolve_or_latest_session(Some("conv-1"), None)
            .await
            .unwrap();
        assert_eq!(resolved.id, "b2");

        // Cross-conversation access is rejected
        let cross = mgr
            .resolve_or_latest_session(Some("conv-1"), Some("b3"))
            .await;
        assert!(cross.is_err());

        mgr.close_sessions_for_conversation("conv-1").await.unwrap();
        assert!(mgr.list_sessions(Some("conv-1")).await.is_empty());
        assert_eq!(mgr.list_sessions(Some("conv-2")).await.len(), 1);
    }

    #[test]
    fn normalize_and_validate_url_blocks_cloud_metadata_endpoints() {
        assert!(normalize_and_validate_url("http://169.254.169.254/latest/meta-data/").is_err());
        assert!(normalize_and_validate_url("http://[::ffff:169.254.169.254]/").is_err());
        assert!(normalize_and_validate_url("http://metadata.google.internal/").is_err());
        assert!(normalize_and_validate_url("https://example.com").is_ok());
    }
}
