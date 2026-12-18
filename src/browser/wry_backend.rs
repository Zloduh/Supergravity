//! Native Tauri v2 child-webview (`wry`) implementation of `BrowserBackend`.
//!
//! Uses `tauri::Window::add_child` + `tauri::webview::WebviewBuilder` so the
//! embedded browser runs as a real top-level browsing context (`WKWebView` on
//! macOS, `WebKit2GTK` on Linux, `WebView2` on Windows) without `X-Frame-Options`
//! or `frame-ancestors` restrictions.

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

pub fn is_allowed_navigation_url(url: &tauri::Url) -> bool {
    matches!(url.scheme(), "http" | "https" | "about")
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
            if !is_allowed_navigation_url(&parsed_url) {
                return Err(anyhow!(
                    "Blocked navigation to disallowed URL scheme '{}'",
                    parsed_url.scheme()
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
            if !is_allowed_navigation_url(&parsed_url) {
                return Err(anyhow!(
                    "Blocked navigation to disallowed URL scheme '{}'",
                    parsed_url.scheme()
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
            eval_js_native(&webview, script).await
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

fn wrap_eval_script(script: &str) -> String {
    format!(
        r#"(function() {{
  try {{
    const __res = (function() {{ {script} }})();
    return JSON.stringify({{ ok: true, value: __res === undefined ? null : __res }});
  }} catch (err) {{
    return JSON.stringify({{ ok: false, error: String(err && err.stack ? err.stack : err) }});
  }}
}})()"#
    )
}

fn parse_wrapped_eval_result(raw: &str) -> Result<serde_json::Value> {
    let parsed: serde_json::Value = serde_json::from_str(raw)
        .map_err(|e| anyhow!("Failed to parse JS evaluation result '{}': {}", raw, e))?;
    if parsed.get("ok").and_then(|v| v.as_bool()) == Some(true) {
        Ok(parsed.get("value").cloned().unwrap_or(serde_json::Value::Null))
    } else {
        let err_msg = parsed
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("Unknown JavaScript error");
        Err(anyhow!("JavaScript error: {}", err_msg))
    }
}

#[cfg(target_os = "macos")]
async fn eval_js_native(webview: &tauri::Webview, script: &str) -> Result<serde_json::Value> {
    use objc2::runtime::AnyObject;
    use objc2::{msg_send, ClassType};
    use objc2_foundation::{NSError, NSString};
    use objc2_web_kit::WKWebView;

    let wrapped = wrap_eval_script(script);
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
    parse_wrapped_eval_result(&raw)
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
async fn eval_js_native(webview: &tauri::Webview, script: &str) -> Result<serde_json::Value> {
    use webkit2gtk::WebViewExt;

    let wrapped = wrap_eval_script(script);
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
                        Ok(val) => Ok(val.to_str().to_string()),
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
    parse_wrapped_eval_result(&raw)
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
async fn eval_js_native(webview: &tauri::Webview, script: &str) -> Result<serde_json::Value> {
    use webview2_com::ExecuteScriptCompletedHandler;
    use windows_core::HSTRING;

    let wrapped = wrap_eval_script(script);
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
    parse_wrapped_eval_result(&raw)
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
