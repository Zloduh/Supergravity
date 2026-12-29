//! Lightweight stdio-to-HTTP MCP proxy (`supergravity --mcp-bridge`).
//!
//! Reads JSON-RPC 2.0 messages from stdin (supporting both MCP newline-delimited
//! JSON and LSP-style `Content-Length:` framing) and forwards them to the
//! running Supergravity desktop app's local loopback MCP server discovered via
//! `~/.supergravity/mcp-server.json`.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

use super::server::{default_discovery_path, McpDiscoveryFile};

#[derive(Clone, Copy, PartialEq, Eq)]
enum StdioFraming {
    Newline,
    ContentLength,
}

pub async fn run_stdio_bridge(discovery_override: Option<PathBuf>) -> Result<()> {
    let discovery_path = discovery_override
        .or_else(|| std::env::var_os("SUPERGRAVITY_MCP_SERVER_FILE").map(PathBuf::from))
        .unwrap_or_else(default_discovery_path);

    let mut stdin = BufReader::new(tokio::io::stdin());
    let mut stdout = tokio::io::stdout();
    let mut cached_discovery: Option<McpDiscoveryFile> = None;

    while let Some((raw_json, framing)) = read_stdio_message(&mut stdin).await? {
        let trimmed = raw_json.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parsed_id = serde_json::from_str::<Value>(trimmed)
            .ok()
            .and_then(|v| v.get("id").cloned());

        // Try cached discovery first; on connection failure, re-read discovery file once
        // so restarting Supergravity reconnects seamlessly without restarting the external agent.
        let mut response = match cached_discovery.as_ref() {
            Some(disc) => forward_to_loopback(disc, trimmed.as_bytes()).await,
            None => Err(anyhow::anyhow!("not yet loaded")),
        };

        if response.is_err() {
            match load_discovery(&discovery_path) {
                Ok(fresh) => {
                    response = forward_to_loopback(&fresh, trimmed.as_bytes()).await;
                    if response.is_ok() {
                        cached_discovery = Some(fresh);
                    } else {
                        cached_discovery = None;
                    }
                }
                Err(err) => {
                    cached_discovery = None;
                    response = Err(err);
                }
            }
        }

        match response {
            Ok((202, _)) | Ok((204, _)) => {
                // Notification acknowledged; MCP stdio emits nothing for notifications.
            }
            Ok((200, body)) => {
                if !body.is_empty() {
                    write_stdio_message(&mut stdout, &body, framing).await?;
                }
            }
            Ok((status, body)) => {
                if let Some(id) = parsed_id {
                    let detail = String::from_utf8_lossy(&body);
                    let err_payload = json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {
                            "code": -32000,
                            "message": format!("Supergravity MCP server returned HTTP {status}: {detail}")
                        }
                    });
                    let bytes = serde_json::to_vec(&err_payload)?;
                    write_stdio_message(&mut stdout, &bytes, framing).await?;
                }
            }
            Err(err) => {
                if let Some(id) = parsed_id {
                    let err_payload = json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {
                            "code": -32000,
                            "message": format!("Supergravity MCP server unavailable ({err}). Launch Supergravity and enable Local MCP Server in Settings → MCP (or pass --enable-mcp-server).")
                        }
                    });
                    let bytes = serde_json::to_vec(&err_payload)?;
                    write_stdio_message(&mut stdout, &bytes, framing).await?;
                }
            }
        }
    }

    Ok(())
}

fn load_discovery(path: &Path) -> Result<McpDiscoveryFile> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| anyhow::anyhow!("cannot read {}: {e}", path.display()))?;
    let parsed: McpDiscoveryFile = serde_json::from_str(&raw)?;
    Ok(parsed)
}

async fn forward_to_loopback(disc: &McpDiscoveryFile, body: &[u8]) -> Result<(u16, Vec<u8>)> {
    let mut stream = TcpStream::connect(("127.0.0.1", disc.port)).await?;
    let req = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nAccept: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        disc.port,
        disc.token,
        body.len()
    );
    stream.write_all(req.as_bytes()).await?;
    stream.write_all(body).await?;
    stream.flush().await?;

    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await?;

    let header_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| anyhow::anyhow!("Malformed HTTP response from local MCP server"))?;
    let head = std::str::from_utf8(&raw[..header_end])?;
    let status_line = head.lines().next().unwrap_or("");
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| anyhow::anyhow!("Invalid HTTP status line: {status_line}"))?;
    let resp_body = raw[header_end + 4..].to_vec();
    Ok((status, resp_body))
}

async fn read_stdio_message<R: AsyncBufReadExt + Unpin>(
    reader: &mut R,
) -> Result<Option<(String, StdioFraming)>> {
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line).await?;
        if n == 0 {
            return Ok(None);
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("Content-Length:")
            .or_else(|| trimmed.strip_prefix("content-length:"))
        {
            let content_len: usize = rest
                .trim()
                .parse()
                .map_err(|_| anyhow::anyhow!("Invalid Content-Length header: {trimmed}"))?;
            // Drain headers until blank line
            loop {
                line.clear();
                let h = reader.read_line(&mut line).await?;
                if h == 0 || line.trim().is_empty() {
                    break;
                }
            }
            let mut buf = vec![0u8; content_len];
            reader.read_exact(&mut buf).await?;
            let text = String::from_utf8(buf)?;
            return Ok(Some((text, StdioFraming::ContentLength)));
        }
        return Ok(Some((line, StdioFraming::Newline)));
    }
}

async fn write_stdio_message<W: AsyncWriteExt + Unpin>(
    writer: &mut W,
    body: &[u8],
    framing: StdioFraming,
) -> Result<()> {
    match framing {
        StdioFraming::Newline => {
            writer.write_all(body).await?;
            if !body.ends_with(b"\n") {
                writer.write_all(b"\n").await?;
            }
        }
        StdioFraming::ContentLength => {
            let hdr = format!("Content-Length: {}\r\n\r\n", body.len());
            writer.write_all(hdr.as_bytes()).await?;
            writer.write_all(body).await?;
        }
    }
    writer.flush().await?;
    Ok(())
}
