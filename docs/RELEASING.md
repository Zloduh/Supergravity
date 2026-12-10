# Versioning and release process

Use this checklist for every application release. `CHANGELOG.md` is the
canonical source for user-facing change notes. The tag-triggered workflow
publishes the matching entry and appends the available download formats.

## Version locations

Use one SemVer value (`MAJOR.MINOR.PATCH`) in all application version fields:

1. `Cargo.toml` — Rust package version and `CARGO_PKG_VERSION`.
2. `tauri.conf.json` — Tauri bundle version and installer names.
3. `package.json` and the root package records in `package-lock.json` — npm
   package metadata.
4. The `supergravity` package entry in `Cargo.lock` — Cargo's locked package
   version.

Do not confuse dependency versions in either lockfile with the application
version. Do not rely on updating only one manifest: the build, update checker,
bundle metadata, and displayed version use different sources.

Before tagging, audit version display paths. The update checker derives its
current version from `CARGO_PKG_VERSION`; also verify the CLI `--version`,
Settings display, and MCP `clientInfo` values. Product version strings should
come from the package version, not hard-coded literals.

Known version-display follow-ups for the next application release:

- `src/main.rs` CLI `--version` currently prints `0.1.0`.
- Both stdio and SSE MCP `clientInfo` blocks in `src/mcp/mod.rs` currently send
  `0.1.0`.
- `src/components/SettingsModal.tsx` has a `v0.1.3` fallback when updater data is
  unavailable; retain a fallback only if it is derived from the package
  version.

## Release checklist

1. Finish implementation and focused tests. Record user-visible behavior and
   any limitations.
2. Add a dated `CHANGELOG.md` entry using
   [RELEASE_NOTES_TEMPLATE.md](RELEASE_NOTES_TEMPLATE.md). Put the newest entry
   first. Use plain language, group changes by outcome, and explain upgrade or
   compatibility impact. Do not use a commit list or compare link as a
   substitute for notes.
3. Bump all application version locations above to the same value. Check the
   Settings/About display and `supergravity --version` against that value.
4. Run checks:

   ```sh
   cargo test --no-fail-fast
   npm run build
   npm run test
   ```

   Build the native bundle on its target platform:

   ```sh
   npm run tauri build
   ```

   The frontend tests require a browser-like `localStorage`. On Node versions
   where WebStorage is disabled by default, enable it for the test process, for
   example:

   ```sh
   NODE_OPTIONS='--webstorage --localstorage-file=/tmp/supergravity-localstorage' npm run test
   ```

5. Commit implementation and version bump with clear subjects and bodies that
   describe the fix and validation. Create an annotated `vX.Y.Z` tag whose
   message summarizes the release; push the branch and tag according to the
   repository's publishing policy.
6. The `Release` workflow runs on `v*` tags. It requires the matching
   `CHANGELOG.md` section, then builds Linux, Windows, macOS Apple Silicon, and
   Arch/CachyOS artifacts. If the changelog entry is missing, release creation
   intentionally fails rather than publishing generic notes.
7. Verify every build job and uploaded artifact. Open the published GitHub
   Release and confirm its body contains the actual change notes and download
   formats—not only a “Full Changelog” link.

## `CHANGELOG.md` requirements

- Heading format: `## [X.Y.Z] - YYYY-MM-DD`.
- Include the user impact, the behavior that changed, and any upgrade,
  compatibility, or known-issue notes.
- Mention security or data-loss implications when relevant.
- Keep implementation detail only when it helps users understand the change.
- Do not claim a fix or test result that was not verified.
