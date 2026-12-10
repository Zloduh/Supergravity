# Backlog

Agreed work that is not yet implemented. Each entry records the decision, the
reason, and what "done" looks like, so the next person can pick it up without
re-litigating the debate.

Add an entry when a decision is made in conversation and the work is deferred.
Remove or rewrite an entry when the decision changes or the work ships.

Format per entry:

- **What:** the change, in user-visible terms.
- **Why:** the problem it solves or the value it adds.
- **Decision:** what was chosen and what was rejected, with the reason.
- **Done when:** observable conditions that demonstrate completion.
- **Target:** the release it is planned for, or `unscheduled`.

---

## Self-updating application (Tauri updater)

- **What:** the app checks for a newer release, downloads it, verifies its
  signature, installs it in place, and restarts — instead of only reporting
  that an update exists and leaving the user to download it manually.
- **Why:** today `check_for_updates` (`src/commands/mod.rs`) compares
  `CARGO_PKG_VERSION` against the GitHub `releases/latest` tag and returns a
  notification. The Tauri updater plugin is already registered
  (`src/main.rs`, `tauri_plugin_updater::Builder`) and the crate is declared in
  `Cargo.toml`, but `tauri.conf.json` leaves it inert: `pubkey: ""`,
  `endpoints: []`, `active: false`. A local-first IDE that cannot update itself
  is an odd gap, and the notification-only path is why a stale build went
  unnoticed on the development machine.
- **Decision:** enable the real Tauri updater rather than having CI install to
  a fixed path. Rejected: a runner-installs-to-`/Applications` approach, because
  the install location must be per-user and must not assume a system folder.
- **Install location:** per-user configuration defaulting to "next to the
  running executable." On the development Mac the target is
  `/Users/s0ukx3z/Predrag/App/Supergravity.app` — a user folder, not
  `/Applications`, not `~/Applications`, and not any system directory that
  company scanners or MDM agents sweep. Other users keep default Tauri
  behaviour; no layout is imposed on them.
- **Done when:**
  - A minisign keypair exists; the private key is outside the repository and the
    public key is set in `tauri.conf.json`.
  - `plugins.updater` is `active: true` with a stable endpoint URL.
  - The release workflow signs each platform artifact and uploads a
    `latest.json` (version, url, platform, signature) as a release asset, so the
    endpoint URL never changes between releases.
  - The frontend turns the existing update notification into a real
    check → download → verify → install → restart flow.
  - A machine installed at a non-default path updates itself in place without
    moving the bundle.
- **Open question:** where the private key lives — a git-ignored local file the
  workflow reads, or a GitHub secret pasted once.
- **Target:** 0.1.15.

---

## Pinned GitHub Actions target Node.js 20

- **What:** bump `actions/checkout`, `actions/cache`, `actions/setup-node`, and
  `actions/upload-artifact` past the Node.js 20 deprecation.
- **Why:** the release run annotates every job with "Node.js 20 is deprecated…
  forced to run on Node.js 24." Cosmetic today, but the actions will eventually
  stop running on Node 20 and the warning will become a failure.
- **Decision:** deferred out of 0.1.14 to keep that release scoped to the
  terminal and pane fixes.
- **Done when:** a release run produces no Node.js 20 annotations.
- **Target:** unscheduled.

---

## Changelog and published release notes have drifted for 0.1.14

- **What:** the `Known issues` section of the 0.1.14 changelog entry describes a
  local build-environment requirement (the hosting app needs Automation access
  to Finder for `bundle_dmg.sh`), which was edited out of the published GitHub
  release but remains in `CHANGELOG.md`.
- **Why:** `CHANGELOG.md` is the canonical source the release workflow extracts
  from, so the repository and the published notes now disagree. The section also
  fails the template's test: known issues are what a user of the shipped app can
  encounter, not what our own build rig reported.
- **Decision:** left as-is for now; the published notes are what users read.
  Reconciling means stripping the section from the 0.1.14 entry in a follow-up
  commit with no version bump and no re-tag.
- **Done when:** the 0.1.14 changelog entry and the published release body
  agree, and the Finder automation prerequisite is documented in
  `docs/RELEASING.md` where a person building on a Mac will find it.
- **Target:** unscheduled.