# Completed backlog work

This is the engineering queue for verified fixes and features that are waiting
for a release. The versioned `CHANGELOG.md` and published GitHub Release are the
permanent records after publication.

## Pending release

### Fix no-project chat workspace fallback (`System32`) and `run_command` sandbox block
- **What:** Added `AgentEngineInner::no_project_scratch_dir` (`<brain_dir>/<conversation_id>/scratch`) in `src/agent/storage.rs` and used it as the fallback workspace in `build_system_prompt` and `run_shell_command` (`src/agent/mod.rs`), and allowed no-project chats (`workspace_path == None`, `project == None`) to run `run_command` inside their scratch directory in `authorize_shell_command` (`src/agent/policy.rs`) while still blocking explicit out-of-scope directories.
- **Verified:** `cargo test --lib agent` (86/86 passed, including `no_project_chat_uses_scratch_workspace_and_allows_sandboxed_run_command` and `run_command_scope_check_applies_even_when_approved`) on macOS.

### Support `await` in browser `evaluate_script` and improve `wait_for` timeout diagnostics
- **What:** Updated `src/browser/wry_backend.rs` (`contains_await_token`, `wrap_eval_script`, `wrap_poll_script`, `parse_eval_outcome`, `WryBackend::eval_js`) to support top-level `await` and Promise-returning scripts via `window.__sg_eval` polling across WKWebView, WebKitGTK, and WebView2, and replaced the `"Unknown JavaScript error"` fallback on `null` results with a clear syntax/CSP diagnostic. Updated `wait_for` in `src/browser/mcp.rs` to include the waited condition, URL, loading state, and `innerText` snippet on timeout.
- **Verified:** `cargo test --lib browser` (9/9 passed, including `contains_await_token_respects_word_boundaries`, `wrap_eval_script_uses_async_path_when_await_present`, and `parse_eval_outcome_handles_done_pending_and_null_error`) on macOS. Live Windows WebView2 verification pending on a Windows host.

### Fix SSRF redirect DNS bypass in `fetch_url` (ponytail audit finding #2)
- **What:** Replaced `reqwest::redirect::Policy::custom` (which used the sync `validate_fetch_url` without DNS resolution) with `Policy::none()` and an async redirect loop (`fetch_url_with_resolver`) that runs `validate_fetch_url_with_resolver` (DNS resolution + `is_cloud_metadata_ip` + `is_private_or_loopback_ip`) on every redirect hop up to 10 redirects. A 302 redirect to a hostname resolving to `169.254.169.254` is now blocked.
- **Verified:** `cargo test --lib agent` (88/88 passed on macOS, including `fetch_url_blocks_redirect_to_hostname_resolving_to_metadata_ip`). Independently re-verified by Supergravity agent on macOS 2026-12-19.

### Fix unbounded line buffering and duplicate reader loops in `run_shell_command` (ponytail audit findings #4, #6)
- **What:** Extracted `spawn_capped_pipe_reader` in `src/agent/mod.rs` that reads 4096-byte chunks via `AsyncReadExt::read`, passes decoded chunks to `append_capped_output`, and stops once `BG_OUTPUT_MAX_BYTES` is reached. Replaced both duplicate stdout/stderr `BufReader::lines()` loops with the shared helper. Removed unused `AsyncBufReadExt`/`BufReader` imports.
- **Verified:** `cargo test --lib agent` (88/88 passed on macOS). Independently re-verified by Supergravity agent on macOS 2026-12-19.

### Deduplicate cloud metadata IP check between `web.rs` and `browser/mod.rs` (ponytail audit finding #5)
- **What:** Made `is_cloud_metadata_ip` `pub(crate)` in `src/agent/web.rs` and replaced the duplicated IPv4/IPv6 metadata check in `src/browser/mod.rs::normalize_and_validate_url` with a call to `crate::agent::web::is_cloud_metadata_ip(ip)`. Deleted the duplicate logic.
- **Verified:** `cargo test --lib browser` (9/9 passed on macOS). `cargo test --lib agent` (88/88 passed). Independently re-verified by Supergravity agent on macOS 2026-12-19.

### Reuse shared `reqwest::Client` for `search_web` (ponytail audit finding #7)
- **What:** Added `http_client: reqwest::Client` field to `AgentEngineInner` in `src/agent/mod.rs` and reused `&self.http_client` in `execute_search_web` (`src/agent/web.rs`) instead of constructing a fresh client per call. Kept a per-call `Policy::none()` client in `fetch_url_with_resolver` since redirect policy varies per request.
- **Verified:** `cargo test --lib agent` (88/88 passed on macOS). Independently re-verified by Supergravity agent on macOS 2026-12-19.
