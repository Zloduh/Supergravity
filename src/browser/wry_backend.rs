//! Native Tauri v2 child-webview (`wry`) implementation of `BrowserBackend`.
//!
//! Uses `tauri::Window::add_child` + `tauri::webview::WebviewBuilder` so the
//! embedded browser runs as a real top-level browsing context (`WKWebView` on
//! macOS, `WebKit2GTK` on Linux, `WebView2` on Windows) without `X-Frame-Options`
//! or `frame-ancestors` restrictions.

use std::net::IpAddr;
use std::sync::Arc;

use anyhow::{anyhow, Result};
use tauri::{
    webview::{PageLoadEvent, WebviewBuilder},
    LogicalPosition, LogicalSize, Manager, Rect, WebviewUrl,
};

use super::backend::{BackendWebviewEvent, BoxFuture, BrowserBackend};
use super::LogicalBounds;

#[derive(Default)]
pub struct WryBrowserBackend;

impl WryBrowserBackend {
    pub fn new() -> Self {
        Self
    }

    fn get_webview(app: &tauri::AppHandle, session_id: &str) -> Result<tauri::Webview> {
        app.get_webview(session_id)
            .ok_or_else(|| anyhow!("Browser webview '{}' not found", session_id))
    }
}

/// Reason a navigation is blocked, or `None` if allowed. Only disallowed
/// schemes and cloud-metadata endpoints are hard floors; private/loopback
/// destinations are allowed (local dev servers) — agent-driven paths still
/// gate them via `FetchUrlPolicy::RequiresApproval`.
pub fn navigation_block_reason(url: &tauri::Url) -> Option<&'static str> {
    if !matches!(url.scheme(), "http" | "https" | "about") {
        return Some("disallowed URL scheme");
    }
    let Some(host_str) = url.host_str() else {
        return Some("missing host");
    };
    let lower_host = host_str.trim_end_matches('.').to_lowercase();
    if lower_host == "metadata.google.internal"
        || lower_host == "metadata.goog"
        || lower_host.ends_with(".metadata.google.internal")
    {
        return Some("cloud metadata endpoint");
    }
    let ip_candidate = host_str.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = ip_candidate.parse::<IpAddr>() {
        if crate::agent::web::is_cloud_metadata_ip(ip) {
            return Some("cloud metadata IP");
        }
    }
    None
}

pub fn is_allowed_navigation_url(url: &tauri::Url) -> bool {
    navigation_block_reason(url).is_none()
}

impl BrowserBackend for WryBrowserBackend {
    fn create_webview<'a>(
        &'a self,
        app: &'a tauri::AppHandle,
        session_id: &'a str,
        url: &'a str,
        bounds: LogicalBounds,
        visible: bool,
        init_script: &'a str,
        on_event: Arc<dyn Fn(BackendWebviewEvent) + Send + Sync>,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let main_window = app
                .get_window("main")
                .ok_or_else(|| anyhow!("Main window is unavailable"))?;

            let parsed_url: tauri::Url = url
                .parse()
                .map_err(|e| anyhow!("Invalid browser URL '{}': {}", url, e))?;
            if let Some(reason) = navigation_block_reason(&parsed_url) {
                return Err(anyhow!(
                    "Blocked navigation to '{}': {}",
                    parsed_url,
                    reason
                ));
            }

            let session_label = session_id.to_string();
            let event_cb = on_event.clone();
            let builder = WebviewBuilder::new(session_id, WebviewUrl::External(parsed_url))
                .initialization_script(init_script)
                .on_navigation(|nav_url| is_allowed_navigation_url(nav_url))
                .on_page_load(move |_wv, payload| {
                    let event = match payload.event() {
                        PageLoadEvent::Started => BackendWebviewEvent::PageLoadStarted {
                            session_id: session_label.clone(),
                            url: payload.url().to_string(),
                        },
                        PageLoadEvent::Finished => BackendWebviewEvent::PageLoadFinished {
                            session_id: session_label.clone(),
                            url: payload.url().to_string(),
                        },
                    };
                    event_cb(event);
                });

            let width = bounds.width.max(1.0);
            let height = bounds.height.max(1.0);
            let webview = main_window
                .add_child(
                    builder,
                    LogicalPosition::new(bounds.x, bounds.y),
                    LogicalSize::new(width, height),
                )
                .map_err(|e| anyhow!("Failed to create child browser webview: {}", e))?;

            if !visible {
                let _ = webview.hide();
            }

            Ok(())
        })
    }

    fn navigate<'a>(
        &'a self,
        app: &'a tauri::AppHandle,
        session_id: &'a str,
        url: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let parsed_url: tauri::Url = url
                .parse()
                .map_err(|e| anyhow!("Invalid browser URL '{}': {}", url, e))?;
            if let Some(reason) = navigation_block_reason(&parsed_url) {
                return Err(anyhow!(
                    "Blocked navigation to '{}': {}",
                    parsed_url,
                    reason
                ));
            }
            let webview = Self::get_webview(app, session_id)?;
            webview
                .navigate(parsed_url)
                .map_err(|e| anyhow!("Failed to navigate browser webview: {}", e))
        })
    }

    fn go_back<'a>(
        &'a self,
        app: &'a tauri::AppHandle,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let webview = Self::get_webview(app, session_id)?;
            webview
                .eval("window.history.back();")
                .map_err(|e| anyhow!("Failed to navigate back: {}", e))
        })
    }

    fn go_forward<'a>(
        &'a self,
        app: &'a tauri::AppHandle,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let webview = Self::get_webview(app, session_id)?;
            webview
                .eval("window.history.forward();")
                .map_err(|e| anyhow!("Failed to navigate forward: {}", e))
        })
    }

    fn reload<'a>(
        &'a self,
        app: &'a tauri::AppHandle,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let webview = Self::get_webview(app, session_id)?;
            webview
                .eval("window.location.reload();")
                .map_err(|e| anyhow!("Failed to reload page: {}", e))
        })
    }

    fn set_bounds<'a>(
        &'a self,
        app: &'a tauri::AppHandle,
        session_id: &'a str,
        bounds: LogicalBounds,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let webview = Self::get_webview(app, session_id)?;
            let rect = Rect {
                position: LogicalPosition::new(bounds.x, bounds.y).into(),
                size: LogicalSize::new(bounds.width.max(1.0), bounds.height.max(1.0)).into(),
            };
            webview
                .set_bounds(rect)
                .map_err(|e| anyhow!("Failed to set browser bounds: {}", e))
        })
    }

    fn set_visible<'a>(
        &'a self,
        app: &'a tauri::AppHandle,
        session_id: &'a str,
        visible: bool,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let webview = Self::get_webview(app, session_id)?;
            if visible {
                webview.show()
            } else {
                webview.hide()
            }
            .map_err(|e| anyhow!("Failed to update browser visibility: {}", e))
        })
    }

    fn close_webview<'a>(
        &'a self,
        app: &'a tauri::AppHandle,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            if let Some(webview) = app.get_webview(session_id) {
                webview
                    .close()
                    .map_err(|e| anyhow!("Failed to close browser webview: {}", e))?;
            }
            Ok(())
        })
    }

    fn eval_js<'a>(
        &'a self,
        app: &'a tauri::AppHandle,
        session_id: &'a str,
        script: &'a str,
    ) -> BoxFuture<'a, Result<serde_json::Value>> {
        Box::pin(async move {
            let webview = Self::get_webview(app, session_id)?;
            match eval_js_native(&webview, &wrap_eval_script(script)).await? {
                EvalOutcome::Done(val) => Ok(val),
                EvalOutcome::Pending(id) => {
                    let deadline =
                        tokio::time::Instant::now() + std::time::Duration::from_secs(15);
                    let poll_script = wrap_poll_script(&id);
                    loop {
                        if tokio::time::Instant::now() >= deadline {
                            return Err(anyhow!(
                                "Timed out after 15s waiting for async JavaScript Promise to settle"
                            ));
                        }
                        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                        match eval_js_native(&webview, &poll_script).await? {
                            EvalOutcome::Done(val) => return Ok(val),
                            EvalOutcome::Pending(_) => continue,
                        }
                    }
                }
            }
        })
    }

    fn take_screenshot<'a>(
        &'a self,
        app: &'a tauri::AppHandle,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<Vec<u8>>> {
        Box::pin(async move {
            let webview = Self::get_webview(app, session_id)?;
            take_screenshot_native(&webview).await
        })
    }
}

#[derive(Debug, PartialEq)]
enum EvalOutcome {
    Done(serde_json::Value),
    Pending(String),
}

fn contains_await_token(script: &str) -> bool {
    let bytes = script.as_bytes();
    let is_ident = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'$';
    let mut i = 0;
    while let Some(pos) = script[i..].find("await") {
        let start = i + pos;
        let end = start + 5;
        let left_ok = start == 0 || !is_ident(bytes[start - 1]);
        let right_ok = end == bytes.len() || !is_ident(bytes[end]);
        if left_ok && right_ok {
            return true;
        }
        i = end;
    }
    false
}

fn wrap_eval_script(script: &str) -> String {
    if contains_await_token(script) {
        let id = uuid::Uuid::new_v4().to_string();
        return format!(
            r#"(function() {{
  try {{
    const __id = {id:?};
    window.__sg_eval = window.__sg_eval || {{}};
    window.__sg_eval[__id] = {{ done: false }};
    Promise.resolve().then(async function() {{ {script} }}).then(
      function(v) {{ window.__sg_eval[__id] = {{ done: true, ok: true, value: v === undefined ? null : v }}; }},
      function(err) {{ window.__sg_eval[__id] = {{ done: true, ok: false, error: String(err && err.stack ? err.stack : err) }}; }}
    );
    return JSON.stringify({{ pending: __id }});
  }} catch (err) {{
    return JSON.stringify({{ ok: false, error: String(err && err.stack ? err.stack : err) }});
  }}
}})()"#
        );
    }
    format!(
        r#"(function() {{
  try {{
    const __res = (function() {{ {script} }})();
    if (__res && typeof __res.then === 'function') {{
      const __id = 'p_' + Math.random().toString(36).slice(2) + Date.now();
      window.__sg_eval = window.__sg_eval || {{}};
      window.__sg_eval[__id] = {{ done: false }};
      __res.then(
        function(v) {{ window.__sg_eval[__id] = {{ done: true, ok: true, value: v === undefined ? null : v }}; }},
        function(err) {{ window.__sg_eval[__id] = {{ done: true, ok: false, error: String(err && err.stack ? err.stack : err) }}; }}
      );
      return JSON.stringify({{ pending: __id }});
    }}
    return JSON.stringify({{ ok: true, value: __res === undefined ? null : __res }});
  }} catch (err) {{
    return JSON.stringify({{ ok: false, error: String(err && err.stack ? err.stack : err) }});
  }}
}})()"#
    )
}

fn wrap_poll_script(id: &str) -> String {
    format!(
        r#"(function() {{
  const __id = {id:?};
  const __map = window.__sg_eval;
  const __entry = __map && __map[__id];
  if (!__entry) {{
    return JSON.stringify({{ ok: false, error: 'Async evaluation state lost (page may have navigated)' }});
  }}
  if (!__entry.done) {{
    return JSON.stringify({{ pending: __id }});
  }}
  delete __map[__id];
  return JSON.stringify(__entry);
}})()"#
    )
}

fn parse_eval_outcome(raw: &str) -> Result<EvalOutcome> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "null" {
        return Err(anyhow!(
            "JavaScript evaluation returned null (possible syntax error or page CSP restriction)"
        ));
    }
    let parsed: serde_json::Value = serde_json::from_str(trimmed)
        .map_err(|e| anyhow!("Failed to parse JS evaluation result '{}': {}", raw, e))?;
    if let Some(pending_id) = parsed.get("pending").and_then(|v| v.as_str()) {
        return Ok(EvalOutcome::Pending(pending_id.to_string()));
    }
    if parsed.get("ok").and_then(|v| v.as_bool()) == Some(true) {
        Ok(EvalOutcome::Done(
            parsed.get("value").cloned().unwrap_or(serde_json::Value::Null),
        ))
    } else {
        let err_msg = parsed
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("Unknown JavaScript error");
        Err(anyhow!("JavaScript error: {}", err_msg))
    }
}

#[cfg(target_os = "macos")]
async fn eval_js_native(webview: &tauri::Webview, wrapped: &str) -> Result<EvalOutcome> {
    use objc2::runtime::AnyObject;
    use objc2::{msg_send, ClassType};
    use objc2_foundation::{NSError, NSString};
    use objc2_web_kit::WKWebView;

    let wrapped = wrapped.to_string();
    let (tx, rx) = tokio::sync::oneshot::channel::<Result<String>>();
    let tx_cell = std::sync::Mutex::new(Some(tx));

    webview
        .with_webview(move |platform_wv| unsafe {
            let wk_webview: &WKWebView = &*platform_wv.inner().cast();
            let ns_script = NSString::from_str(&wrapped);
            let block = block2::RcBlock::new(move |val: *mut AnyObject, err: *mut NSError| {
                let res = if !err.is_null() {
                    let ns_err = &*err;
                    Err(anyhow!(
                        "WKWebView evaluateJavaScript failed: {}",
                        ns_err.localizedDescription()
                    ))
                } else if val.is_null() {
                    Ok(r#"{"ok":true,"value":null}"#.to_string())
                } else {
                    let is_ns_string: bool = msg_send![&*val, isKindOfClass: NSString::class()];
                    if is_ns_string {
                        let ns_str: &NSString = &*(val as *const NSString);
                        Ok(ns_str.to_string())
                    } else {
                        Err(anyhow!(
                            "WKWebView evaluateJavaScript returned a non-string object"
                        ))
                    }
                };
                if let Ok(mut guard) = tx_cell.lock() {
                    if let Some(sender) = guard.take() {
                        let _ = sender.send(res);
                    }
                }
            });
            wk_webview.evaluateJavaScript_completionHandler(&ns_script, Some(&block));
        })
        .map_err(|e| anyhow!("Failed to access WKWebView: {}", e))?;

    let raw = tokio::time::timeout(std::time::Duration::from_secs(15), rx)
        .await
        .map_err(|_| anyhow!("Timed out waiting for WKWebView JS evaluation"))?
        .map_err(|_| anyhow!("WKWebView JS evaluation channel closed"))??;
    parse_eval_outcome(&raw)
}

#[cfg(target_os = "macos")]
async fn take_screenshot_native(webview: &tauri::Webview) -> Result<Vec<u8>> {
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSImage};
    use objc2_foundation::{NSDictionary, NSError};
    use objc2_web_kit::WKWebView;

    let (tx, rx) = tokio::sync::oneshot::channel::<Result<Vec<u8>>>();
    let tx_cell = std::sync::Mutex::new(Some(tx));

    webview
        .with_webview(move |platform_wv| unsafe {
            let wk_webview: &WKWebView = &*platform_wv.inner().cast();
            let block = block2::RcBlock::new(move |img: *mut NSImage, err: *mut NSError| {
                let res = if !err.is_null() {
                    let ns_err = &*err;
                    Err(anyhow!(
                        "WKWebView takeSnapshot failed: {}",
                        ns_err.localizedDescription()
                    ))
                } else if img.is_null() {
                    Err(anyhow!("WKWebView takeSnapshot returned null image"))
                } else {
                    let ns_image = &*img;
                    match ns_image.TIFFRepresentation() {
                        Some(tiff_data) => match NSBitmapImageRep::imageRepWithData(&tiff_data) {
                            Some(bitmap) => {
                                let props = NSDictionary::new();
                                match bitmap.representationUsingType_properties(
                                    NSBitmapImageFileType::PNG,
                                    &props,
                                ) {
                                    Some(png_data) => Ok(png_data.to_vec()),
                                    None => Err(anyhow!("Failed to encode snapshot as PNG")),
                                }
                            }
                            None => Err(anyhow!("Failed to create NSBitmapImageRep from snapshot")),
                        },
                        None => Err(anyhow!("NSImage TIFFRepresentation returned nil")),
                    }
                };
                if let Ok(mut guard) = tx_cell.lock() {
                    if let Some(sender) = guard.take() {
                        let _ = sender.send(res);
                    }
                }
            });
            wk_webview.takeSnapshotWithConfiguration_completionHandler(None, &block);
        })
        .map_err(|e| anyhow!("Failed to access WKWebView: {}", e))?;

    tokio::time::timeout(std::time::Duration::from_secs(15), rx)
        .await
        .map_err(|_| anyhow!("Timed out waiting for WKWebView snapshot"))?
        .map_err(|_| anyhow!("WKWebView snapshot channel closed"))?
}

#[cfg(target_os = "linux")]
async fn eval_js_native(webview: &tauri::Webview, wrapped: &str) -> Result<EvalOutcome> {
    use webkit2gtk::WebViewExt;

    let wrapped = wrapped.to_string();
    let (tx, rx) = tokio::sync::oneshot::channel::<Result<String>>();
    let tx_cell = std::sync::Mutex::new(Some(tx));

    webview
        .with_webview(move |platform_wv| {
            let view = platform_wv.inner();
            view.evaluate_javascript(
                &wrapped,
                None,
                None,
                None::<&webkit2gtk::gio::Cancellable>,
                move |res| {
                    let mapped = match res {
                        Ok(val) => Ok(val.to_string()),
                        Err(e) => Err(anyhow!("WebKitGTK evaluate_javascript failed: {}", e)),
                    };
                    if let Ok(mut guard) = tx_cell.lock() {
                        if let Some(sender) = guard.take() {
                            let _ = sender.send(mapped);
                        }
                    }
                },
            );
        })
        .map_err(|e| anyhow!("Failed to access WebKitGTK webview: {}", e))?;

    let raw = tokio::time::timeout(std::time::Duration::from_secs(15), rx)
        .await
        .map_err(|_| anyhow!("Timed out waiting for WebKitGTK JS evaluation"))?
        .map_err(|_| anyhow!("WebKitGTK JS evaluation channel closed"))??;
    parse_eval_outcome(&raw)
}

#[cfg(target_os = "linux")]
async fn take_screenshot_native(webview: &tauri::Webview) -> Result<Vec<u8>> {
    use webkit2gtk::WebViewExt;

    let (tx, rx) = tokio::sync::oneshot::channel::<Result<Vec<u8>>>();
    let tx_cell = std::sync::Mutex::new(Some(tx));

    webview
        .with_webview(move |platform_wv| {
            let view = platform_wv.inner();
            view.snapshot(
                webkit2gtk::SnapshotRegion::Visible,
                webkit2gtk::SnapshotOptions::NONE,
                None::<&webkit2gtk::gio::Cancellable>,
                move |res| {
                    let mapped = match res {
                        Ok(surface) => {
                            let mut buf = Vec::new();
                            match surface.write_to_png(&mut buf) {
                                Ok(()) => Ok(buf),
                                Err(e) => Err(anyhow!("Failed to encode PNG snapshot: {}", e)),
                            }
                        }
                        Err(e) => Err(anyhow!("WebKitGTK snapshot failed: {}", e)),
                    };
                    if let Ok(mut guard) = tx_cell.lock() {
                        if let Some(sender) = guard.take() {
                            let _ = sender.send(mapped);
                        }
                    }
                },
            );
        })
        .map_err(|e| anyhow!("Failed to access WebKitGTK webview: {}", e))?;

    tokio::time::timeout(std::time::Duration::from_secs(15), rx)
        .await
        .map_err(|_| anyhow!("Timed out waiting for WebKitGTK snapshot"))?
        .map_err(|_| anyhow!("WebKitGTK snapshot channel closed"))?
}

#[cfg(target_os = "windows")]
async fn eval_js_native(webview: &tauri::Webview, wrapped: &str) -> Result<EvalOutcome> {
    use webview2_com::ExecuteScriptCompletedHandler;
    use windows_core::HSTRING;

    let wrapped = wrapped.to_string();
    let (tx, rx) = tokio::sync::oneshot::channel::<Result<String>>();
    let tx_cell = std::sync::Mutex::new(Some(tx));

    webview
        .with_webview(move |platform_wv| unsafe {
            let controller = platform_wv.controller();
            let Ok(core) = controller.CoreWebView2() else {
                if let Ok(mut guard) = tx_cell.lock() {
                    if let Some(sender) = guard.take() {
                        let _ = sender.send(Err(anyhow!("CoreWebView2 unavailable")));
                    }
                }
                return;
            };
            let h_script = HSTRING::from(&wrapped);
            let handler = ExecuteScriptCompletedHandler::create(Box::new(move |res, json_str| {
                let mapped = match res {
                    Ok(()) => {
                        let outer: Result<String, _> = serde_json::from_str(&json_str);
                        Ok(outer.unwrap_or(json_str))
                    }
                    Err(e) => Err(anyhow!("WebView2 ExecuteScript failed: {}", e)),
                };
                if let Ok(mut guard) = tx_cell.lock() {
                    if let Some(sender) = guard.take() {
                        let _ = sender.send(mapped);
                    }
                }
                Ok(())
            }));
            let _ = core.ExecuteScript(&h_script, &handler);
        })
        .map_err(|e| anyhow!("Failed to access WebView2: {}", e))?;

    let raw = tokio::time::timeout(std::time::Duration::from_secs(15), rx)
        .await
        .map_err(|_| anyhow!("Timed out waiting for WebView2 JS evaluation"))?
        .map_err(|_| anyhow!("WebView2 JS evaluation channel closed"))??;
    parse_eval_outcome(&raw)
}

#[cfg(target_os = "windows")]
async fn take_screenshot_native(webview: &tauri::Webview) -> Result<Vec<u8>> {
    use webview2_com::CapturePreviewCompletedHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG;
    use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
    use windows::Win32::System::Com::{IStream, STATFLAG_NONAME, STATSTG};

    let (tx, rx) = tokio::sync::oneshot::channel::<Result<Vec<u8>>>();
    let tx_cell = std::sync::Mutex::new(Some(tx));

    webview
        .with_webview(move |platform_wv| unsafe {
            let controller = platform_wv.controller();
            let Ok(core) = controller.CoreWebView2() else {
                if let Ok(mut guard) = tx_cell.lock() {
                    if let Some(sender) = guard.take() {
                        let _ = sender.send(Err(anyhow!("CoreWebView2 unavailable")));
                    }
                }
                return;
            };
            let Ok(stream): Result<IStream, _> = CreateStreamOnHGlobal(Default::default(), true)
            else {
                if let Ok(mut guard) = tx_cell.lock() {
                    if let Some(sender) = guard.take() {
                        let _ = sender.send(Err(anyhow!("Failed to create COM IStream")));
                    }
                }
                return;
            };
            let stream_clone = stream.clone();
            let handler = CapturePreviewCompletedHandler::create(Box::new(move |res| {
                let mapped = match res {
                    Ok(()) => {
                        let mut stat = STATSTG::default();
                        if let Err(e) = stream_clone.Stat(&mut stat, STATFLAG_NONAME) {
                            Err(anyhow!("IStream::Stat failed: {}", e))
                        } else {
                            let size = stat.cbSize as usize;
                            let mut buf = vec![0u8; size];
                            let mut read_bytes = 0u32;
                            let _ = stream_clone.Seek(0, windows::Win32::System::Com::STREAM_SEEK_SET, None);
                            if let Err(e) = stream_clone
                                .Read(buf.as_mut_ptr() as *mut _, size as u32, Some(&mut read_bytes))
                                .ok()
                            {
                                Err(anyhow!("IStream::Read failed: {}", e))
                            } else {
                                buf.truncate(read_bytes as usize);
                                Ok(buf)
                            }
                        }
                    }
                    Err(e) => Err(anyhow!("WebView2 CapturePreview failed: {}", e)),
                };
                if let Ok(mut guard) = tx_cell.lock() {
                    if let Some(sender) = guard.take() {
                        let _ = sender.send(mapped);
                    }
                }
                Ok(())
            }));
            let _ = core.CapturePreview(
                COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
                &stream,
                &handler,
            );
        })
        .map_err(|e| anyhow!("Failed to access WebView2: {}", e))?;

    tokio::time::timeout(std::time::Duration::from_secs(15), rx)
        .await
        .map_err(|_| anyhow!("Timed out waiting for WebView2 snapshot"))?
        .map_err(|_| anyhow!("WebView2 snapshot channel closed"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contains_await_token_respects_word_boundaries() {
        assert!(contains_await_token("await fetch('/')"));
        assert!(contains_await_token("return (await x);"));
        assert!(contains_await_token("const x = await\nfoo();"));
        assert!(!contains_await_token("const awaiting = 1;"));
        assert!(!contains_await_token("wait_for_load()"));
        assert!(!contains_await_token("document.title"));
    }

    #[test]
    fn wrap_eval_script_uses_async_path_when_await_present() {
        let async_wrapped = wrap_eval_script("await new Promise(r => setTimeout(r, 10)); return 42;");
        assert!(async_wrapped.contains("async function()"));
        assert!(async_wrapped.contains("window.__sg_eval"));

        let sync_wrapped = wrap_eval_script("return 1 + 2;");
        assert!(!sync_wrapped.contains("async function()"));
        assert!(sync_wrapped.contains("typeof __res.then === 'function'"));
    }

    #[test]
    fn navigation_allows_localhost_private_and_lan() {
        for url in [
            "http://127.0.0.1:8765/index.html",
            "http://localhost:3000/",
            "http://[::1]:5173/",
            "http://[::ffff:127.0.0.1]:8080/",
            "http://192.168.1.10/",
            "https://example.com/",
        ] {
            let parsed: tauri::Url = url.parse().unwrap();
            assert!(is_allowed_navigation_url(&parsed), "should allow {url}");
        }
    }

    #[test]
    fn navigation_blocks_metadata_and_bad_schemes() {
        for (url, reason) in [
            ("http://169.254.169.254/", "cloud metadata IP"),
            ("http://metadata.google.internal/", "cloud metadata endpoint"),
            ("http://[::ffff:169.254.169.254]/", "cloud metadata IP"),
            ("http://[64:ff9b::a9fe:a9fe]/", "cloud metadata IP"),
            ("file:///etc/passwd", "disallowed URL scheme"),
            ("javascript:alert(1)", "disallowed URL scheme"),
        ] {
            let parsed: tauri::Url = url.parse().unwrap();
            assert_eq!(navigation_block_reason(&parsed), Some(reason), "{url}");
        }
    }

    #[test]
    fn parse_eval_outcome_handles_done_pending_and_null_error() {
        assert_eq!(
            parse_eval_outcome(r#"{"ok":true,"value":42}"#).unwrap(),
            EvalOutcome::Done(serde_json::json!(42))
        );
        assert_eq!(
            parse_eval_outcome(r#"{"pending":"abc-123"}"#).unwrap(),
            EvalOutcome::Pending("abc-123".to_string())
        );
        let null_err = parse_eval_outcome("null").unwrap_err().to_string();
        assert!(
            null_err.contains("syntax error") || null_err.contains("CSP"),
            "unexpected null error message: {null_err}"
        );
    }
}
