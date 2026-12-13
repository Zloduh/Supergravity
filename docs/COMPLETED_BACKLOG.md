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
