# Repository instructions for coding agents

Read this file before making changes. Follow the relevant project guide before
writing a bug report or preparing a release:

- [Bug reporting](docs/BUG_REPORTING.md)
- [Work pipeline](docs/WORKFLOW.md)
- [Versioning and releases](docs/RELEASING.md)
- [Release notes template](docs/RELEASE_NOTES_TEMPLATE.md)
- [Built-in skill lifecycle](docs/BUILTIN_SKILLS.md)
- [Backlog of agreed deferred work](docs/BACKLOG.md)

## Engineering work

- Inspect the relevant implementation and tests before editing.
- Make focused changes, preserve existing behavior, and add tests for behavior
  the change introduces or fixes.
- Any change to the agent tool surface in `src/agent/mod.rs` must update
  `resources/builtin-skills/internal-tools/SKILL.md` in the same change.
  `cargo test --test skills_seeding_tests internal_tools_manifest_matches_agent_tool_definitions`
  enforces that manifest.
- Run the smallest relevant tests, then the required checks listed in
  `docs/RELEASING.md` before a release.
- Report observed results accurately. Separate confirmed causes from hypotheses
  and disclose checks that could not be run.

## User-facing changes and reports

- Explain changes in terms of user-visible behavior, not only file or function
  names.
- For bug reports, record a minimal reproduction, expected and actual behavior,
  impact, environment, evidence, and acceptance criteria. Follow the template;
  do not include credentials or unredacted secrets.

## Real infrastructure is off limits

- Never drive interactive sessions, terminals, or CLIs against real
  infrastructure — Kubernetes contexts, cloud CLIs (aws/gcloud/az), prod or
  staging credentials, or anything reachable from the user's real config —
  without explicit per-step approval from the user. "Read-only" is not
  sufficient: keystrokes are not gated by intent (a mistyped key, a modal
  Enter, or a context switch can mutate or destroy).
- TUI detection or behavior testing must use isolated fixtures only: mock
  servers, throwaway kubeconfigs, or a local fake cluster that cannot reach
  real infrastructure. Never test against the user's existing kubeconfig or
  cloud profiles.
- When an agent session lands near real infrastructure by accident, stop,
  report exactly what was sent and what the system accepted or denied, and
  wait for the user before any further input.

## Releases

- Every release must have a dated, user-facing entry in `CHANGELOG.md` before
  its version tag is pushed. The release workflow extracts that entry and
  publishes it with download information.
- Never publish generic generated notes or a compare/diff link as the release
  description by itself.
- Keep Cargo, Tauri, and npm package versions synchronized. Verify the app's
  displayed version and CLI version as part of the release checklist; do not
  add hard-coded product-version strings.
- Do not tag or announce a release until the local build, CI jobs, artifacts,
  and published release notes have been verified.
