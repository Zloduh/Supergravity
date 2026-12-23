//! Web search, URL fetching (SSRF + body-size hardened), and terminal capture pruning.

use std::net::IpAddr;
use std::path::Path;

use super::{html_convert, truncate_at_char_boundary, AgentEngineInner};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FetchUrlPolicy {
    /// Public HTTP(S) destination allowed under normal internet policy.
    Allowed,
    /// Loopback or private-network HTTP(S) destination — requires explicit user approval.
    RequiresApproval,
    /// Disallowed scheme, invalid URL, or cloud metadata endpoint.
    Blocked(String),
}

/// Decode an RFC 6052 / RFC 8215 NAT64 IPv4-embedded IPv6 address into its
/// embedded IPv4 address, if the prefix matches a known NAT64 prefix.
fn nat64_to_ipv4(v6: &std::net::Ipv6Addr) -> Option<std::net::Ipv4Addr> {
    let segs = v6.segments();
    // Well-known NAT64 prefix: 64:ff9b::/96 (RFC 6052)
    if segs[0] == 0x0064 && segs[1] == 0xff9b && segs[2..6] == [0, 0, 0, 0] {
        let a = (segs[6] >> 8) as u8;
        let b = (segs[6] & 0xff) as u8;
        let c = (segs[7] >> 8) as u8;
        let d = (segs[7] & 0xff) as u8;
        return Some(std::net::Ipv4Addr::new(a, b, c, d));
    }
    // RFC 8215 local-use prefix: 64:ff9b:1::/48
    if segs[0] == 0x0064 && segs[1] == 0xff9b && segs[2] == 0x0001 && segs[3..6] == [0, 0, 0, 0] {
        let a = (segs[6] >> 8) as u8;
        let b = (segs[6] & 0xff) as u8;
        let c = (segs[7] >> 8) as u8;
        let d = (segs[7] & 0xff) as u8;
        return Some(std::net::Ipv4Addr::new(a, b, c, d));
    }
    None
}

pub(crate) fn is_cloud_metadata_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let octets = v4.octets();
            (octets[0] == 169 && octets[1] == 254 && octets[2] == 169 && octets[3] == 254)
                || (octets[0] == 169 && octets[1] == 254 && octets[2] == 170 && octets[3] == 2)
                || (octets[0] == 100 && octets[1] == 100 && octets[2] == 100 && octets[3] == 200)
        }
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_cloud_metadata_ip(IpAddr::V4(mapped));
            }
            if let Some(embedded) = nat64_to_ipv4(&v6) {
                return is_cloud_metadata_ip(IpAddr::V4(embedded));
            }
            let segs = v6.segments();
            // AWS EC2 IPv6 IMDS: fd00:ec2::254
            segs == [0xfd00, 0x0ec2, 0, 0, 0, 0, 0, 0x0254]
        }
    }
}

pub(crate) fn is_private_or_loopback_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                // Carrier-grade NAT 100.64.0.0/10
                || (v4.octets()[0] == 100 && (v4.octets()[1] & 0b1100_0000) == 64)
        }
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_private_or_loopback_ip(IpAddr::V4(mapped));
            }
            if let Some(embedded) = nat64_to_ipv4(&v6) {
                return is_private_or_loopback_ip(IpAddr::V4(embedded));
            }
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || v6.is_unique_local()
                || v6.is_unicast_link_local()
        }
    }
}

pub(super) fn validate_fetch_url(raw_url: &str) -> FetchUrlPolicy {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return FetchUrlPolicy::Blocked("URL is empty.".to_string());
    }
    let parsed = match url::Url::parse(trimmed) {
        Ok(u) => u,
        Err(e) => return FetchUrlPolicy::Blocked(format!("invalid URL: {}", e)),
    };
    match parsed.scheme() {
        "http" | "https" => {}
        other => {
            return FetchUrlPolicy::Blocked(format!(
                "scheme '{}' is not allowed (only http and https are supported)",
                other
            ));
        }
    }
    let Some(host_str) = parsed.host_str() else {
        return FetchUrlPolicy::Blocked("URL is missing a host.".to_string());
    };
    let lower_host = host_str.trim_end_matches('.').to_lowercase();
    if lower_host == "metadata.google.internal"
        || lower_host == "metadata.goog"
        || lower_host.ends_with(".metadata.google.internal")
    {
        return FetchUrlPolicy::Blocked(format!(
            "cloud metadata endpoint '{}' is blocked",
            host_str
        ));
    }
    if lower_host == "localhost"
        || lower_host.ends_with(".localhost")
        || lower_host.ends_with(".local")
        || lower_host.ends_with(".internal")
    {
        return FetchUrlPolicy::RequiresApproval;
    }
    // Strip IPv6 brackets when parsing an IP literal.
    let ip_candidate = host_str.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = ip_candidate.parse::<IpAddr>() {
        if is_cloud_metadata_ip(ip) {
            return FetchUrlPolicy::Blocked(format!(
                "cloud metadata IP '{}' is blocked",
                ip
            ));
        }
        if is_private_or_loopback_ip(ip) {
            return FetchUrlPolicy::RequiresApproval;
        }
    }
    FetchUrlPolicy::Allowed
}

pub(crate) async fn validate_fetch_url_with_dns(raw_url: &str) -> FetchUrlPolicy {
    validate_fetch_url_with_resolver(raw_url, |host, port| async move {
        tokio::net::lookup_host((host, port))
            .await
            .map(|addrs| addrs.collect::<Vec<_>>())
    })
    .await
}

async fn validate_fetch_url_with_resolver<F, Fut>(raw_url: &str, resolver: F) -> FetchUrlPolicy
where
    F: FnOnce(String, u16) -> Fut,
    Fut: std::future::Future<Output = std::io::Result<Vec<std::net::SocketAddr>>>,
{
    let base = validate_fetch_url(raw_url);
    if !matches!(base, FetchUrlPolicy::Allowed) {
        return base;
    }
    let Ok(parsed) = url::Url::parse(raw_url.trim()) else {
        return base;
    };
    let Some(host) = parsed.host_str() else {
        return base;
    };
    let port = parsed.port_or_known_default().unwrap_or(80);
    if let Ok(Ok(addrs)) = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        resolver(host.to_string(), port),
    )
    .await
    {
        for addr in addrs {
            if is_cloud_metadata_ip(addr.ip()) {
                return FetchUrlPolicy::Blocked(format!(
                    "cloud metadata IP '{}' (resolved from '{}') is blocked",
                    addr.ip(),
                    host
                ));
            }
            if is_private_or_loopback_ip(addr.ip()) {
                return FetchUrlPolicy::RequiresApproval;
            }
        }
    }
    FetchUrlPolicy::Allowed
}

/// Keep at most `max_keep` newest `.png` captures inside `capture_dir`.
pub(super) async fn prune_terminal_captures(capture_dir: &Path, max_keep: usize) {
    let Ok(mut entries) = tokio::fs::read_dir(capture_dir).await else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, std::path::PathBuf)> = Vec::new();
    while let Ok(Some(entry)) = entries.next_entry().await {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("png") {
            continue;
        }
        let modified = entry
            .metadata()
            .await
            .ok()
            .and_then(|m| m.modified().ok())
            .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
        files.push((modified, path));
    }
    if files.len() <= max_keep {
        return;
    }
    files.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    for (_, stale_path) in files.into_iter().skip(max_keep) {
        let _ = tokio::fs::remove_file(stale_path).await;
    }
}

impl AgentEngineInner {
    pub(super) async fn execute_search_web(&self, query: &str, domain: Option<&str>) -> String {
        let q = if let Some(d) = domain {
            format!("site:{} {}", d, query)
        } else {
            query.to_string()
        };
        let llm_cfg = self.config.get_llm_config().await;
        let client = &self.http_client;

        if let Some(searxng) = llm_cfg.searxng_url {
            if !searxng.trim().is_empty() {
                let url = format!("{}/search", searxng.trim_end_matches('/'));
                if let Ok(resp) = client
                    .get(&url)
                    .query(&[("q", q.as_str()), ("format", "json")])
                    .send()
                    .await
                {
                    if let Ok(val) = resp.json::<serde_json::Value>().await {
                        if let Some(results) = val.get("results").and_then(|r| r.as_array()) {
                            let mut md = String::from("## Search results\n\n");
                            for (i, r) in results.iter().take(8).enumerate() {
                                let title = r
                                    .get("title")
                                    .and_then(|t| t.as_str())
                                    .unwrap_or("(untitled)");
                                let url = r
                                    .get("url")
                                    .and_then(|u| u.as_str())
                                    .unwrap_or("");
                                let snippet = r
                                    .get("content")
                                    .and_then(|c| c.as_str())
                                    .unwrap_or("");
                                md.push_str(&format!("{}. [{}](<{}>)\n", i + 1, title, url));
                                if !snippet.trim().is_empty() {
                                    md.push_str(&format!("   {}\n", snippet.trim()));
                                }
                                md.push('\n');
                            }
                            return md;
                        }
                    }
                }
            }
        }

        // Configurable search fallback URL (no hardcoded third-party engine).
        if let Some(search_url) = llm_cfg.search_url {
            if !search_url.trim().is_empty() {
                if let Ok(resp) = client
                    .get(search_url.trim_end_matches('/'))
                    .query(&[("q", q.as_str())])
                    .send()
                    .await
                {
                    if let Ok(text) = resp.text().await {
                        return text;
                    }
                }
            }
        }

        "Search error: no search engine configured (set search_url in LLM settings)".to_string()
    }

    pub(super) async fn execute_fetch_url(&self, url: &str, max_chars: usize) -> String {
        fetch_url_with_resolver(&self.fetch_client, url, max_chars, |host, port| async move {
            tokio::net::lookup_host((host, port))
                .await
                .map(|addrs| addrs.collect::<Vec<_>>())
        })
        .await
    }
}

async fn fetch_url_with_resolver<F, Fut>(
    client: &reqwest::Client,
    url: &str,
    max_chars: usize,
    resolver: F,
) -> String
where
    F: Fn(String, u16) -> Fut + Clone,
    Fut: std::future::Future<Output = std::io::Result<Vec<std::net::SocketAddr>>>,
{
    const MAX_FETCH_BODY_BYTES: usize = 2 * 1024 * 1024;
    const MAX_REDIRECTS: usize = 10;

    let initial_policy = validate_fetch_url_with_resolver(url, resolver.clone()).await;
    if let FetchUrlPolicy::Blocked(reason) = &initial_policy {
        return format!("Fetch blocked: {}", reason);
    }
    let allow_private_redirects = matches!(initial_policy, FetchUrlPolicy::RequiresApproval);
    // The host the user approved: private redirects are only tolerated while
    // they stay on the same host, so an approved fetch cannot pivot to an
    // arbitrary internal service.
    let approved_host = url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_string()));

    let mut current_url = url.to_string();
    let mut redirects = 0usize;

    let mut resp = loop {
        let r = match client.get(&current_url).send().await {
            Ok(r) => r,
            Err(e) => return format!("Fetch error: {}", e),
        };
        if !r.status().is_redirection() {
            break r;
        }
        if redirects >= MAX_REDIRECTS {
            return "Fetch error: too many redirects".to_string();
        }
        let Some(loc) = r
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
        else {
            break r;
        };
        let next_url = match url::Url::parse(&current_url).and_then(|base| base.join(loc)) {
            Ok(u) => u.to_string(),
            Err(e) => return format!("Fetch error: invalid redirect URL '{}': {}", loc, e),
        };
        match validate_fetch_url_with_resolver(&next_url, resolver.clone()).await {
            FetchUrlPolicy::Allowed => {}
            FetchUrlPolicy::RequiresApproval if allow_private_redirects => {
                // Only tolerate a private redirect to the same host the user
                // approved; anything else is a pivot to a different internal
                // service and must be blocked.
                let next_host = url::Url::parse(&next_url)
                    .ok()
                    .and_then(|u| u.host_str().map(|h| h.to_string()));
                if next_host != approved_host {
                    return "Fetch blocked: redirect to a different local/private host blocked".to_string();
                }
            }
            FetchUrlPolicy::RequiresApproval => {
                return "Fetch blocked: redirect to local/private network address blocked".to_string();
            }
            FetchUrlPolicy::Blocked(reason) => {
                return format!("Fetch blocked: {}", reason);
            }
        }
        redirects += 1;
        current_url = next_url;
    };

    if !resp.status().is_success() {
        return format!("Fetch failed: HTTP {}", resp.status());
    }
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_lowercase();
    let mut raw_bytes: Vec<u8> = Vec::new();
    let mut body_byte_truncated = false;
    loop {
        match resp.chunk().await {
            Ok(Some(chunk)) => {
                let remaining = MAX_FETCH_BODY_BYTES.saturating_sub(raw_bytes.len());
                if remaining == 0 {
                    body_byte_truncated = true;
                    break;
                }
                if chunk.len() > remaining {
                    raw_bytes.extend_from_slice(&chunk[..remaining]);
                    body_byte_truncated = true;
                    break;
                }
                raw_bytes.extend_from_slice(&chunk);
            }
            Ok(None) => break,
            Err(e) => return format!("Fetch error reading body: {}", e),
        }
    }
    let text = String::from_utf8_lossy(&raw_bytes).into_owned();
    let body = if content_type.contains("text/html") || content_type.contains("application/xhtml") {
        let mut md = String::new();
        if let Some(title) = html_convert::extract_title(&text) {
            md.push_str(&format!("# {}\n\n", title));
        }
        md.push_str(&format!("Source: {}\n\n", current_url));
        md.push_str(&html_convert::html_to_markdown(&text));
        md
    } else {
        // JSON, XML, plain text and anything else: raw body.
        text
    };
    if body.len() > max_chars {
        format!(
            "{}... [truncated to {} chars]",
            truncate_at_char_boundary(&body, max_chars),
            max_chars
        )
    } else if body_byte_truncated {
        format!(
            "{}... [response body capped at {} bytes]",
            body, MAX_FETCH_BODY_BYTES
        )
    } else {
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_fetch_url_blocks_ipv4_mapped_ipv6_metadata() {
        assert!(matches!(
            validate_fetch_url("http://[::ffff:169.254.169.254]/latest/meta-data/"),
            FetchUrlPolicy::Blocked(_)
        ));
        assert!(matches!(
            validate_fetch_url("http://[fd00:ec2::254]/latest/meta-data/"),
            FetchUrlPolicy::Blocked(_)
        ));
        assert!(matches!(
            validate_fetch_url("http://[::ffff:127.0.0.1]:8080/"),
            FetchUrlPolicy::RequiresApproval
        ));
    }

    #[test]
    fn nat64_embedded_metadata_ip_is_blocked() {
        let ip: IpAddr = "64:ff9b::a9fe:a9fe".parse().unwrap();
        assert_eq!(nat64_to_ipv4(&ip.to_string().parse().unwrap()), Some("169.254.169.254".parse().unwrap()));
        assert!(is_cloud_metadata_ip(ip));
        assert!(matches!(
            validate_fetch_url("http://[64:ff9b::a9fe:a9fe]/"),
            FetchUrlPolicy::Blocked(_)
        ));
    }

    #[tokio::test]
    async fn fetch_url_blocks_redirect_to_hostname_resolving_to_metadata_ip() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            if let Ok((mut socket, _)) = listener.accept().await {
                let mut buf = [0u8; 512];
                let _ = socket.read(&mut buf).await;
                let resp = "HTTP/1.1 302 Found\r\nLocation: http://evil-redirect.example/latest/meta-data/\r\nContent-Length: 0\r\n\r\n";
                let _ = socket.write_all(resp.as_bytes()).await;
            }
        });

        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();
        let url = format!("http://127.0.0.1:{}/start", addr.port());
        let result = fetch_url_with_resolver(&client, &url, 10_000, |host, port| async move {
            if host == "evil-redirect.example" {
                let ip: IpAddr = "169.254.169.254".parse().unwrap();
                Ok(vec![std::net::SocketAddr::new(ip, port)])
            } else {
                Ok(vec![])
            }
        })
        .await;

        assert!(
            result.contains("Fetch blocked: cloud metadata IP '169.254.169.254'"),
            "expected metadata redirect block, got: {result}"
        );
    }
}
