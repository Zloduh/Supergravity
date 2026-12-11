# Completed backlog work

This is the engineering queue for fixes that have shipped in the code and passed
verification but have not yet appeared in a published release. Keep concise fix
details and validation evidence here. It is not a release note; user-facing
release notes belong in `CHANGELOG.md`.

When a release containing an item is successfully published, remove that item
from this queue. The versioned `CHANGELOG.md` entry and published GitHub Release
then become its permanent release record.

Verified work awaiting a future release is listed below.

---

## Local 0.1.17 candidate

- **What:** built the macOS app, DMG, and signed updater archive for manual
  testing.
- **Verification:** app and bundle metadata report version 0.1.17; the signed
  updater archive was generated. A separate local round-trip updated a
  0.1.16-tag test app to 0.1.17 via a loopback feed and verified the version
  changed in place. The HTTP override was applied only to the isolated test
  build; the release configuration remains HTTPS.
- **Release:** 0.1.17 was committed, tagged, pushed, and published on
  2026-12-11. All four build jobs succeeded and the release carries 15 assets
  including `latest.json`, the signed updater archive, and installers for
  macOS, Linux, Windows, and Arch/CachyOS.
- **Done when:**
  - The official GitHub stable endpoint serves 0.1.17 to an installed app.
  - An update from the user's actual custom install path succeeds in place.
  - Existing configuration and conversations survive the update.
- **Target:** next release (unscheduled).
