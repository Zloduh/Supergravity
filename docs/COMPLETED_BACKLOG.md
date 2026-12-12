# Completed backlog work

This is the engineering queue for verified fixes and features that are waiting
for a release. The versioned `CHANGELOG.md` and published GitHub Release are the
permanent records after publication.

The v0.1.18 sprint items were published in the v0.1.18 release on 2026-12-11.
The v0.1.17 candidate items were published in the v0.1.17 release on
2026-12-11.

No verified fixes or features are currently waiting for a release.

---

### Agent tool outputs are capped (read_file, search_files, run_command)

- **What:** oversized tool results no longer flow into context unbounded.
  `read_file` without a line range caps at `MaxChars` (default 16000, hard
  cap 50000) via `truncate_with_marker` in `src/agent/mod.rs`; `search_files`
  caps at `MaxResults` (default 100) and reports the overflow count;
  `run_command` caps returned output at ~30000 chars via
  `cap_command_output`, keeping head and tail (errors land at the end) and
  reporting total/omitted sizes. Every cap emits an explicit truncation
  marker with a recovery hint (range, narrowed pattern, or redirect).
  Tool schemas and `resources/builtin-skills/internal-tools/SKILL.md`
  updated in the same change (backlog entry 13).
- **Verified:** 2026-12-13. `cargo test --lib` 107 passed / 0 failed
  (including 4 new tests: `truncate_with_marker_passes_short_content_through`,
  `truncate_with_marker_reports_total_size_and_hint`,
  `cap_command_output_keeps_head_and_tail`,
  `cap_command_output_passes_short_output_through`);
  `cargo test --test skills_seeding_tests
  internal_tools_manifest_matches_agent_tool_definitions` passed;
  `cargo test --test m1_core_tests --test m2_subsystems_tests` passed.
  Not committed, not built, per sprint constraints.

---

### Background tasks no longer yank the Aux Pane to the Tasks tab

- **What:** removed the block in `src/stores/conversationStore.ts` that
  called `setArtifactPaneTab('tasks')` and `setArtifactPaneOpen(true)` when a
  background-task event arrived with status `running` for the active
  conversation. Background tasks are still recorded on the conversation and
  the aux Tasks tab still lists them, but the pane is no longer switched
  away from whatever tab the user has open.
- **Verified:** 2026-06-30. New frontend test
  `records background tasks without yanking the aux pane to the Tasks tab`
  in `tests/frontend/conversationStore.test.ts` asserts the task is recorded
  while `artifactPaneOpen`/`artifactPaneTab` stay untouched. Full frontend
  suite: 74/74 pass. `tsc --noEmit`: clean.
- **Open question carried over:** the identical yank on
  `agent-open-terminal` events (force-switches the pane to the Terminal
  tab) is intentionally kept for now; whether to remove it is undecided.
- **Changelog:** needs a dated user-facing entry before the next release tag,
  per docs/RELEASING.md.
- **Release status:** not committed, not pushed, not built — awaiting user
  sign-off.

---

### Vision capability detection: generic payload chain + persistence (B5)

- **What:** replaced the per-server vision detection in
  `src/llm/mod.rs` with a generic chain (`detect_supports_vision`) covering
  flat `vision` booleans and top-level `input_modalities` (Splash 1.8 shape),
  `capabilities.vision` (NIM bridge), and top-level or `meta`-nested
  `architecture.input_modalities` (basalt/llama-swap). The raw model JSON is
  kept on `LLMModel.raw` so fields without dedicated struct attributes are
  visible to detection. Additionally, `LLMProviderConfig` gained a persisted
  `model_vision` map keyed by model id, so a detected vision capability
  survives app restarts instead of being re-blanked by `config_to_provider`.
- **Why:** Splash-reported models were flagged non-vision, breaking image
  turns even though the server handled them fine. Confirmed live
  2026-06-30: direct OpenAI-format vision request to Splash returned the
  correct answer; only detection was broken.
- **Verified:** 2026-06-30. New test
  `refresh_provider_models_detects_vision_from_flat_splash_payload` uses the
  real Splash payload shape and asserts persistence across a simulated
  restart. Full `cargo test`: 103 lib + all integration suites pass.
  `tests/frontend`: 74/74 pass. `tsc --noEmit`: clean. Note:
  `terminal_utf8_tests::closing_terminal_kills_processes_in_its_pty_group`
  is a pre-existing timing flake unrelated to this change (passed 6/6 on
  reruns of the modified tree; the touched code is LLM-only).
- **Changelog:** needs a dated user-facing entry before the next release tag,
  per docs/RELEASING.md.
- **Release status:** not committed, not pushed — awaiting user sign-off.

---

### Vim mode detection: per-OS documentation, Environment convention (entry 10)

- **What:** added a comment to the vim ModeDef in
  `src/terminal/app_registry.rs` documenting that insert/visual/replace
  detection relies on the `-- INSERT --` mode line (default vim renders it;
  minimal configs like `vim -u NONE` suppress it; `:set showmode` is the
  workaround; no on-screen fallback exists). Added an Environment-line
  convention to the `docs/BACKLOG.md` header so machine-dependent findings
  always record OS and tool versions. No detection-code change.
- **Environment:** verified 2026-06-30 on macOS (system vim 9.1,
  `/usr/bin/vim`, screens captured via tmux): plain vim renders
  `-- INSERT --` by default, disproving the CachyOS-sprint claim that default
  vim never does. The CachyOS observation remains unverified (vim version was
  never recorded).
- **Verified:** 2026-06-30. `cargo test --lib terminal::app_registry`:
  29/29 pass (comment-only change; no behavior change).
- **Changelog:** none needed — documentation-only, no user-facing behavior
  change.
- **Release status:** not committed, not pushed — awaiting user sign-off.
