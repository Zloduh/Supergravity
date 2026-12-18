//! Abstract backend trait for Supergravity's embedded browser.
//!
//! Isolating platform webview operations behind `BrowserBackend` keeps
//! `BrowserManager`, MCP tools, agent tools, and React UI decoupled from
//! `wry` / Tauri's multiwebview APIs so future engines (e.g. a Servo
//! `--features servo-browser` backend) can be plugged in cleanly.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use anyhow::Result;

use super::LogicalBounds;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, Clone)]
pub enum BackendWebviewEvent {
    PageLoadStarted { session_id: String, url: String },
    PageLoadFinished { session_id: String, url: String },
}

pub trait BrowserBackend: Send + Sync {
    fn create_webview<'a>(
        &'a self,
        app: &'a tauri::AppHandle,
        session_id: &'a str,
        url: &'a str,
        bounds: LogicalBounds,
        visible: bool,
        init_script: &'a str,
        on_event: Arc<dyn Fn(BackendWebviewEvent) + Send + Sync>,
    ) -> BoxFuture<'a, Result<()>>;

    fn navigate<'a>(
        &'a self,
        app: &'a tauri::AppHandle,
        session_id: &'a str,
        url: &'a str,
    ) -> BoxFuture<'a, Result<()>>;

    fn go_back<'a>(
        &'a self,
        app: &'a tauri::AppHandle,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<()>>;

    fn go_forward<'a>(
        &'a self,
        app: &'a tauri::AppHandle,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<()>>;

    fn reload<'a>(
        &'a self,
        app: &'a tauri::AppHandle,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<()>>;

    fn set_bounds<'a>(
        &'a self,
        app: &'a tauri::AppHandle,
        session_id: &'a str,
        bounds: LogicalBounds,
    ) -> BoxFuture<'a, Result<()>>;

    fn set_visible<'a>(
        &'a self,
        app: &'a tauri::AppHandle,
        session_id: &'a str,
        visible: bool,
    ) -> BoxFuture<'a, Result<()>>;

    fn close_webview<'a>(
        &'a self,
        app: &'a tauri::AppHandle,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<()>>;

    fn eval_js<'a>(
        &'a self,
        app: &'a tauri::AppHandle,
        session_id: &'a str,
        script: &'a str,
    ) -> BoxFuture<'a, Result<serde_json::Value>>;

    fn take_screenshot<'a>(
        &'a self,
        app: &'a tauri::AppHandle,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<Vec<u8>>>;
}
