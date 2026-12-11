# Versioning and release process

Use this checklist for every application release. `CHANGELOG.md` is the
canonical source for user-facing change notes. The tag-triggered workflow
publishes the matching entry and appends the available download formats.

## Work tracking to release

Use this lifecycle so completed fixes are not lost and release notes stay
user-focused:

1. `BACKLOG.md` contains agreed work that is not implemented yet.
2. After implementation and verification, remove the item from `BACKLOG.md` and
   add a concise engineering fix note plus test evidence to
   `COMPLETED_BACKLOG.md`. This is the verified-but-unreleased queue.
3. At release preparation, select the completed items included in that build.
   Translate them into a dated, versioned `CHANGELOG.md` entry using
   [RELEASE_NOTES_TEMPLATE.md](RELEASE_NOTES_TEMPLATE.md). Group by user-visible
   outcome; include compatibility notes and known issues. The completed backlog
   is fix history, not text to copy verbatim into release notes.
4. Bump the application versions, run the release checks below, and commit the
   code, version changes, and changelog together.
5. Push the branch, then push an annotated `vX.Y.Z` tag to trigger the Release
   workflow. Verify the build jobs, uploaded artifacts, and published release
   notes against `CHANGELOG.md`.
6. Only after the release is successfully published, remove the released items
   from `COMPLETED_BACKLOG.md`. If a release is postponed or fails, leave them
   there for the next release.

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

Before tagging, audit version display paths. The update checker and CLI derive
their version from `CARGO_PKG_VERSION`; Tauri's Settings display uses
`getVersion()`, and MCP `clientInfo` uses the same package version. Verify the
CLI `--version` and Settings display against the intended release version.
Product version strings must not be hard-coded.

## Updater signing key

The updater private key is held only on the self-hosted macOS release runner at
`~/.supergravity/updater.key`, with owner-only file permissions. Do not commit
it or upload it as a GitHub secret. The public key belongs in `tauri.conf.json`.
Back up the private key in the user's secure offline storage; losing it prevents
future signed updates for already-installed versions.

The macOS build creates and signs the `.app.tar.gz` updater artifact. The
self-hosted release job signs the Linux and Windows installer artifacts and
generates `latest.json`. Both release jobs must run under the account that owns
the local key file. Arch/CachyOS remains package-manager-managed and does not
use the in-app updater.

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

   For local macOS DMG builds, the host application running the build may need
   Automation access to Finder under System Settings → Privacy & Security →
   Automation for `bundle_dmg.sh` to style the disk image. This is a local
   packaging prerequisite, not a limitation of the shipped app.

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
