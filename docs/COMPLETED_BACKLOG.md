# Completed backlog work

This is the engineering queue for fixes that have shipped in the code and passed
verification but have not yet appeared in a published release. Keep concise fix
details and validation evidence here. It is not a release note; user-facing
release notes belong in `CHANGELOG.md`.

When a release containing an item is successfully published, remove that item
from this queue. The versioned `CHANGELOG.md` entry and published GitHub Release
then become its permanent release record.

## 2026-12-11

### Self-updating application

- Enabled the Tauri updater with signed-version verification and a stable
  GitHub `latest.json` endpoint.
- Settings now checks for an update, reports download progress, installs the
  signed artifact, and relaunches the app. Updates apply at the running app's
  current path, including non-default macOS locations.
- The private signing key stays at `~/.supergravity/updater.key` on the
  self-hosted macOS runner; only the public key is committed. Linux AppImage,
  Debian/RPM, Windows MSI/NSIS, and macOS updater artifacts are signed in the
  release pipeline. Arch/CachyOS builds remain pacman-managed.
- Version 0.1.15 requires one manual upgrade to 0.1.16; later releases can be
  installed in-app.

### Verification

- Frontend tests: 47 passed.
- Rust tests: 75 passed.
- Frontend production build succeeded.
- The 0.1.16 macOS updater archive was generated and signed locally.
- A smoke test signed representative Linux/Windows packages and generated a
  six-target `latest.json` manifest.
- The full cross-platform release workflow is still pending.
- The end-to-end installation-path update awaits a later release because
  0.1.15 does not include updater support; it is tracked in `BACKLOG.md`.

### Production dependency audit

- Updated the Mermaid dependency's DOMPurify to 3.5.1 and removed the unused
  direct Zod dependency. The production audit no longer reports high-severity
  advisories; the remaining low-severity KaTeX advisory is tracked separately.
- Validation: 47 frontend tests and 75 Rust tests pass; normal and
  updater-disabled production builds pass. `npm audit --omit=dev` reports five
  low-severity findings and no high-severity findings.
