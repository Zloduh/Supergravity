# Completed backlog work

This is the engineering queue for verified fixes and features that are waiting
for a release. The versioned `CHANGELOG.md` and published GitHub Release are the
permanent records after publication.

The v0.1.20 items were published in the v0.1.20 release on 2026-12-13.
The v0.1.18 sprint items were published in the v0.1.18 release on 2026-12-11.
The v0.1.17 candidate items were published in the v0.1.17 release on
2026-12-11.

Eight verified fixes are waiting for the next release (backlog entries 13–20
plus the 2026-12-13 review follow-up): e2e suite repairs, CI gate, e2e docs,
`compact_mode` wiring, and three agent security hardening fixes.

The 2026-12-13 sprint added eight more (backlog entries 21–28): settings UI
truthfulness, agent truncation/bookkeeping, permission-boundary holes,
workspace-hook trust gate, skill startup resilience, conversation-store
fixes, terminal lifecycle, and the MCP/LLM/file-search robustness cluster.
All are verified by tests but not committed — awaiting release sign-off.

---

### Three broken e2e tests fixed (T3-04, T2-01, T4-02) — backlog entry 13

- **What:** T3-04 now types a Base URL before double-clicking "Connect &
  Discover Models" so the provider-dedup assertion actually exercises the
  feature. T2-01 and T4-02 seed an active mock-LLM provider via
  `openApp({ initialConfig })` so the agent loop streams from the mock server
  instead of taking the offline fallback path; T2-01's wait string matches the
  real UI labels (`Thinking...` / `Thought`). Fixes confined to
  `e2e/tiers/`; no product code.
- **Verified:** 2026-12-13. `node e2e/run_e2e.mjs` reported 11/11 passing on
  two consecutive full runs against a freshly built `dist/` in headless Chrome
  for Testing (Playwright), with config-invariance checks OK.
- **Changelog:** none needed — test-harness fixes only.
- **Release status:** not committed, not pushed — awaiting user sign-off.

---

### E2E suite wired into CI as a release gate — backlog entry 14

- **What:** added an `e2e` job to `.github/workflows/release.yml` (self-hosted
  macOS ARM64): checkout, Node 20 + npm cache, `npm ci`, `npm run build`,
  `npx playwright install chromium`, locate the Chrome for Testing binary, run
  `node e2e/run_e2e.mjs`. The `release` job now `needs: [build, build-arch,
  e2e]`, so a red suite fails the pipeline before any release is published.
- **Verified:** 2026-12-13. Workflow YAML updated; the job itself is not yet
  CI-validated (no tag pushed). The same suite passes locally 11/11 twice.
- **Changelog:** none needed — CI-only change.
- **Release status:** not committed, not pushed — awaiting user sign-off.

---

### E2E browser path documented for MDM-locked machines — backlog entry 15

- **What:** new `e2e/README.md` documents the requirements, the
  `npx playwright install chromium` setup, the `CHROMIUM_PATH` workaround for
  machines where `/usr/bin/chromium` is absent and MDM policy blocks corporate
  browser remote debugging, and the ENOENT failure mode.
- **Verified:** 2026-12-13. The documented `CHROMIUM_PATH` value is exactly
  what the passing local runs used.
- **Changelog:** none needed — documentation-only.
- **Release status:** not committed, not pushed — awaiting user sign-off.

---

### `compact_mode` now hides tool-activity cards — backlog entry 16

- **What:** `ui.compact_mode` (Settings toggle, previously dead) now controls
  `AssistantActivityGroup` rendering in `src/components/MainContent.tsx`. With
  it on, each activity group renders as a minimal inline pill (⚡ icon +
  "Ran N steps" / live tool status) without the speaker/timestamp meta row, so
  prose messages are never buried under walls of cards; with it off, the
  previous per-group collapsible card is unchanged. The flag is read from the
  app store on every render, so toggling in Settings takes effect immediately.
- **Verified:** 2026-12-13. New frontend test
  `tests/frontend/compactMode.test.ts` covers both states via
  `renderToStaticMarkup` (meta row present when off, absent when on). Full
  frontend suite 76/76 pass; `tsc --noEmit` clean; `npm run build` clean;
  e2e suite 11/11 twice against the new build.
- **Changelog:** needs a dated user-facing entry before the next release tag.
- **Release status:** not committed, not pushed — awaiting user sign-off.

---

### Path traversal in `check_file_boundary` fixed — backlog entry 17 (security)

- **What:** the file sandbox no longer trusts raw `Path::starts_with`. New
  `normalize_path` (canonicalize when the path exists; otherwise canonicalize
  the deepest existing ancestor and append the remaining components lexically)
  plus `path_is_within_root` (component-wise containment with exact-equality
  for the root itself) replace the prefix check. Both
  audit vectors are now rejected: `/workspace/project/../../etc/passwd`
  (`..` traversal) and `/workspace/project_evil/secret.txt` (prefix without
  separator). `check_file_boundary` and the command scope check both use it.
- **Verified:** 2026-12-13. New tests
  `path_is_within_root_rejects_dotdot_traversal`,
  `path_is_within_root_rejects_prefix_without_separator`,
  `path_is_within_root_allows_paths_inside_root`,
  `path_is_within_root_handles_dot_segments`,
  `check_file_boundary_blocks_outside_root`,
  `check_file_boundary_blocks_ssh_and_allows_tmp`. `cargo test --lib`:
  115 passed / 0 failed.
- **Changelog:** needs a dated user-facing entry before the next release tag
  (security fix).
- **Release status:** not committed, not pushed — awaiting user sign-off.

---

### Command denylist bypass fixed — backlog entry 18 (security)

- **What:** `run_command` no longer compares only the first whitespace token
  against denylist patterns (which could never match multi-word patterns like
  `rm -rf` or `sudo`). It now substring-matches every non-empty pattern against
  the full lowercased command line, in all presets.
- **Verified:** 2026-12-13. New test
  `run_command_denylist_matches_full_command_line` asserts
  `bash -c 'rm -rf /'` and `sudo apt install foo` are blocked when `rm -rf`
  and `sudo` are denylisted. Existing
  `project_command_needs_approval` tests still pass.
- **Changelog:** needs a dated user-facing entry before the next release tag
  (security fix).
- **Release status:** not committed, not pushed — awaiting user sign-off.

---

### Unit tests added for `check_file_boundary` — backlog entry 19

- **What:** six tests covering the entry-17 vectors and the security-critical
  branches: `..` traversal rejected, prefix-without-separator rejected, paths
  inside the root allowed, `.` segments handled, out-of-root blocked end-to-end
  through `check_file_boundary` (including `/etc/passwd` and `.ssh`), and
  `/tmp` allowed.
- **Verified:** 2026-12-13. All six pass as part of `cargo test --lib`
  (115/115). Policy `allow`/`deny` and brain-dir fall-through were not
  separately added — the async tests exercise the deny path end-to-end; the
  policy matrix remains covered only indirectly.
- **Changelog:** none needed — tests only.
- **Release status:** not committed, not pushed — awaiting user sign-off.

---

### Sandbox scope check no longer bypassed by approval — backlog entry 20

- **What:** approving a command no longer skips the sandbox scope check. The
  scope check now runs before the approval prompt whenever `sandbox_enabled`,
  so an out-of-scope command is blocked with a clear message (and is never
  even offered for approval); in-scope commands run without extra prompts.
  The deliberate escape hatch for out-of-scope commands is the command
  allowlist, which the scope check honors. (`src/agent/mod.rs`, `run_command`
  handler.)
- **Verified:** 2026-12-13. New test
  `run_command_scope_check_applies_even_when_approved` asserts an
  out-of-scope cwd (`/etc`) is blocked with "Command blocked by sandbox" and
  an in-scope cwd runs normally. `cargo test --lib` 115/115.
- **Changelog:** needs a dated user-facing entry before the next release tag
  (security behavior change).
- **Release status:** not committed, not pushed — awaiting user sign-off.

---

### Review follow-up fixes — 2026-12-13 review of entries 13–20

- **What:** three findings from the senior review of the uncommitted entries
  13–20 changes, fixed the same day (briefly tracked as BACKLOG entries 3–5):
  1. `normalize_path` now canonicalizes the deepest existing ancestor when the
     target does not exist yet, instead of comparing a purely lexical target
     against a canonicalized root. Without it, a new file under a symlinked
     workspace root was falsely blocked (fails closed — it denied, never
     allowed an escape; the pre-fix raw-string code worked, so this was a
     regression introduced by entry 17's fix).
  2. Deleted the dead job-level `CHROMIUM_PATH` env line from the e2e job in
     `.github/workflows/release.yml`: Actions does not expand globs in env
     values, and the run step locates the real binary and exports the
     variable itself.
  3. Removed the redundant `!root.is_empty()` guard in `check_file_boundary`
     — `path_is_within_root` already returns false for an empty root.
- **Verified:** 2026-12-13. New test
  `path_is_within_root_symlinked_root_with_new_file` covers finding 1: a
  non-existent target under a symlinked root is allowed, and escaping the root
  through the link stays blocked. The pre-fix logic returns false for the
  allow case (confirmed with a standalone reproduction of the old algorithm).
  `cargo test --lib` 116/116. Findings 2–3 are deletions with no behavior
  change; the workflow YAML was not CI-validated (no tag pushed).
- **Changelog:** none separate — folds into entry 17's pending security
  changelog note (it corrects behavior introduced in the same uncommitted
  change).
- **Release status:** not committed, not pushed — awaiting user sign-off.

---

### Settings UI truthfulness — backlog entry 21

- **What:** added the missing Compact Mode checkbox to Settings (Preferences
  tab) bound to `ui.compact_mode`, initialized from the saved config instead
  of always `false`; the existing save path persists it. Wired
  `terminal.scrollback` into the xterm constructor (was hardcoded 5000,
  `TerminalViewport.tsx`). Deleted the eight dead config fields from both
  definitions (`src/types/config.ts`, `src/config/mod.rs`): `ui.sidebar_width`,
  `ui.terminal_height`, `ui.artifact_panel_width`, `ui.animations_enabled`,
  `agent.browser_allowlist`, `terminal.font_size`/`font_family`/`theme` (plus
  the now-unused `TerminalTheme` enum). Aligned the TS default table with the
  Rust one (max_subagents 10, non_workspace_file_access 'deny',
  internet_access_policy 'ask', terminal geometry, max_recent 20,
  ignored_patterns). Removed the dead self-copying "legacy migration" and the
  duplicated `SUPERGRAVITY_CONFIG_PATH` read in `ConfigManager::new`. Old
  config files still load: serde ignores unknown keys (no
  `deny_unknown_fields` anywhere). E2E mock bridge config updated to match.
- **Verified:** 2026-12-13. New `tests/frontend/settingsCompactMode.test.ts`
  fails before the fix (no checkbox existed) and now proves the rendered
  checkbox reflects the saved `ui.compact_mode` value (checked/unchecked).
  `cargo test --lib config::` 18/18; `cargo test --test m1_core_tests` 5/5
  (persistence test switched to a surviving field); `npm run build` and
  `npm run test` 85/85 green.
- **Known gaps:** the test proves existence + config binding, not a simulated
  click flipping the saved value (no DOM test infra in this repo; the
  onChange→setState→save path is the pre-existing `saveConfig` serialization).
  Item 4 follow-ups (`mcp.auto_connect` toggle, backend-only settings
  exposure) were explicitly out of scope.
- **Changelog:** needed at release time (user-visible: new toggle, working
  scrollback setting, smaller config surface).
- **Release status:** not committed, not pushed — awaiting user sign-off (per
  the entry's decision, no version bump or changelog without it).

---

### Agent truncation panics and background-command bookkeeping — backlog entry 22

- **What:** new `truncate_at_char_boundary` helper replaces the byte-index
  slice in `fetch_url` truncation and `digest.truncate(16000)` in
  auto-compaction (both panicked on multi-byte characters at the cut, killing
  the loop task and leaving the task record Running forever).
  `bg_commands` is now keyed by a fresh per-command UUID instead of the agent
  task id, so concurrent background commands no longer clobber each other;
  completion removes only its own entry and pops its PID from
  `task_children` (cancel could previously SIGTERM an OS-reused PID). The
  missing-vision-model error path now goes through `fail_task`.
- **Verified:** 2026-12-13. `truncate_at_char_boundary_stops_before_multibyte_char`
  covers the helper at cut points inside multi-byte chars. Full
  `cargo test --no-fail-fast` green.
- **Known gaps:** no direct end-to-end test starts two background commands and
  kills both; the UUID keying is verified by the diff and surrounding tests
  only.
- **Changelog:** needed at release time (agent tasks no longer hang on
  non-ASCII fetch/compaction).
- **Release status:** not committed, not pushed — awaiting user sign-off.

---

### Agent permission-boundary holes closed — backlog entry 23

- **What:** (1) File boundary now denies when `allowed_roots` is empty
  (previously a conversation with no workspace passed `deny` entirely) and the
  `/tmp` check uses `path_is_within_root` (kills the `/tmp_evil` prefix
  bypass). (2) Command allowlist matches on the command's leading word(s), not
  substring (`rm -rf ~ # ls` no longer auto-approves under an `ls` entry);
  fixed the `chmod -r 777` typo in the dangerous-pattern list. (3) Subagent
  conversations inherit the parent's `project_id`/worktree mode, so project
  permission presets apply to subagent tool calls. (4) Research-subagent
  `enable_write_tools`/`enable_mcp_tools` are now enforced at dispatch in
  `execute_tool`, not just in the advertised tool list. (5) `edit_file` bails
  on empty `old_text` (previously `find("") == Some(0)` prepended or
  interleaved text and reported success). (6) The outer tool timeout exempts
  `run_command`/`search_web`/`fetch_url` so approval waits and internal waits
  are not cut off (with `WaitMsBeforeAsync` clamped to 300s to keep that
  true).
- **Verified:** 2026-12-13. New tests:
  `check_file_boundary_denies_when_no_roots_configured`,
  `check_file_boundary_tmp_prefix_sibling_is_denied`,
  `command_matches_allowlist_requires_leading_word_match`,
  `subagent_inherits_parent_project`,
  `edit_file_rejects_empty_old_text_without_touching_the_file`. All agent,
  fs, and full-suite tests green.
- **Known gaps:** the dispatch-level write/MCP gate is not directly tested
  (needs a live agent loop); the denylist stays substring-based by design.
- **Changelog:** needed at release time (security hardening).
- **Release status:** not committed, not pushed — awaiting user sign-off.

---

### Repo-shipped lifecycle hooks require explicit trust — backlog entry 24

- **What:** workspace hooks (`<workspace>/.supergravity/hooks.json`,
  `<workspace>/.agents/hooks.json`) only run when
  `SUPERGRAVITY_TRUST_WORKSPACE_HOOKS=1|true|yes`; home-dir hooks are
  unchanged. A cloned malicious repo can no longer execute shell commands on
  first tool use. `docs` hooks reference updated to match.
- **Verified:** 2026-12-13. Updated m2 hooks test asserts untrusted workspace
  hooks are ignored and trusted ones still block; full suite green.
- **Known gaps:** the gate is an env var because the config module was owned
  by another worker in the same sprint; a `config.toml` flag is a follow-up.
- **Changelog:** needed at release time (security; behavior change for anyone
  relying on repo hooks — now opt-in).
- **Release status:** not committed, not pushed — awaiting user sign-off.

---

### One malformed skill file no longer bricks startup — backlog entry 25

- **What:** `discover_skills` skips unparseable skill files with a
  `tracing::warn!` instead of propagating the error and failing app startup /
  `reload_skills` wholesale.
- **Verified:** 2026-12-13. New
  `tests/skill_startup_tests.rs::corrupt_skill_file_is_skipped_not_fatal_to_startup`
  passes; full suite green.
- **Changelog:** needed at release time (app starts despite corrupt skill
  files).
- **Release status:** not committed, not pushed — awaiting user sign-off.

---

### Conversation store: no mid-turn wipe, approvals recover, no error hijack — backlog entry 26

- **What:** (1) Removed the streaming-clear from the
  `agent-conversation-update` handler; mid-stream conversation updates no
  longer blank the partial answer (completion refetch still clears streaming
  state). (2) `approveCommand`/`answerQuestion`/`submitPlanReview` re-insert
  the pending card on IPC failure and set the error, instead of losing it.
  (3) A failed task in a non-active conversation no longer sets `error` over
  the visible conversation. (4) Terminal output chunks buffer outside
  reactive state and flush to the store on a 128K-char threshold or 100ms
  timer (was a full Map+string copy per ~4KB chunk — O(n²) on chatty
  output); xterm subscribers still get every chunk synchronously; the
  truncating slice no longer splits a UTF-16 surrogate pair; kill/clear drop
  pending chunks.
- **Verified:** 2026-12-13. New `tests/frontend/storeResilience.test.ts`
  (7 tests: mid-stream update survives, three IPC-failure restores,
  non-active-conversation error guard, chunk batching, surrogate repair);
  two assertions in `terminalStore.test.ts` updated for the async flush.
  `npm run test` 85/85, `npx tsc --noEmit` clean.
- **Known gaps:** fixes landed before tests were written, so the new
  assertions were not observed failing first; real-TUI render latency under
  chatty PTY output not measured.
- **Changelog:** needed at release time (streaming no longer blanks during
  tool use; approval cards survive transient failures).
- **Release status:** not committed, not pushed — awaiting user sign-off.

---

### Terminal lifecycle: killed on app exit; kill without process-table polling — backlog entry 27

- **What:** (1) `main.rs` now handles `RunEvent::Exit` and kills all live
  terminals via a new `TerminalManager::kill_all_terminals` — setsid'd shells
  no longer outlive the app. (2) `kill_terminal` replaced the `ps -axo` +
  `getsid` polling loop with `killpg(pid, SIGTERM)`, a `killpg(pid, 0)`
  liveness check, then SIGKILL: the shell is the session leader, so its pid
  is the process-group id of the whole tree. macOS reports EPERM (not ESRCH)
  for a group containing only a zombie leader; both are treated as "gone".
  (3) The terminal screen fingerprint is saved after the owner check, so an
  unowned change no longer suppresses the agent's next screen-wait.
- **Verified:** 2026-12-13. New
  `terminal::tests::terminate_terminal_process_session_kills_the_whole_group`
  spawns a setsid'd `sh` with a child and asserts the group is gone in <5s
  (0.1s observed); `cargo test --test terminal_utf8_tests` 18/18 (its
  short-lived shell exercises the zombie-leader EPERM path).
- **Known gaps:** the exit hook itself is compile-verified only — the Tauri
  app was not launched to observe terminals dying on quit.
- **Changelog:** needed at release time (quitting the app now kills its
  terminals; tab close is fast).
- **Release status:** not committed, not pushed — awaiting user sign-off.

---

### MCP/LLM/file-search robustness — backlog entry 28

- **What:** (1) `reload_servers` applies edits to an existing server (updates
  name/transport/enabled in place, disconnecting a live connection whose
  transport changed) instead of `or_insert` keeping the stale definition.
  (2) `tools/call` gets a 120s timeout; control requests 15s (was a flat 15s
  for everything, so slow tool calls always failed). (3) `disconnect_server`
  aborts the SSE reader task, closing the TCP connection. (4) `mcp.log`
  rotates at 5MB; stale `~/.claude/mcp.json` doc fixed; duplicated env-var
  read removed. (5) `search_files` skips files over 10MB instead of reading
  them fully into memory, and the agent passes the configured
  `workspace.ignored_patterns`. (6) Recursive `list_dir` now shows hidden
  files like flat mode (`ignore`'s `hidden(true)` means "ignore hidden" —
  the bug); `.git` at the top level is still skipped. (7)
  `refresh_provider_models` uses the full-timeout client instead of the 2s
  probe client.
- **Verified:** 2026-12-13. New `tests/mcp_robustness_tests.rs` (reload
  applies edits, SSE disconnect closes the socket, log rotation, slow-provider
  model refresh) 4/4; `tool_calls_get_longer_timeout_than_control_requests`;
  `search_files_skips_files_over_the_size_cap`;
  `list_dir_recursive_shows_hidden_files_like_flat_mode`; full
  `cargo test --no-fail-fast` green.
- **Known gaps:** SSE non-tools/call requests moved from a 10s to a 15s wait
  (consistency, minor behavior change).
- **Changelog:** needed at release time (MCP reload works without restart,
  long tool calls no longer time out, search/list correctness).
- **Release status:** not committed, not pushed — awaiting user sign-off.
