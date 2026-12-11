# Backlog

Agreed work that is not yet implemented. Each entry records the decision, the
reason, and what "done" looks like, so the next person can pick it up without
re-litigating the debate.

Add an entry when a decision is made in conversation and the work is deferred.
Remove or rewrite an entry when the decision changes or the work ships.
Verified fixes waiting for a release are tracked in
[COMPLETED_BACKLOG.md](COMPLETED_BACKLOG.md).

Format per entry:

- **What:** the change, in user-visible terms.
- **Why:** the problem it solves or the value added.
- **Decision:** what was chosen and what was rejected, with the reason.
- **Done when:** observable conditions that demonstrate completion.
- **Target:** the release it is planned for, or `unscheduled`.

---

## Verify the first automatic update at the custom install path

- **What:** exercise a signed update from an installed 0.1.16 app and confirm
  it updates in place at
  `/Users/s0ukx3z/Predrag/App/Supergravity.app`.
- **Why:** 0.1.15 predates the updater, so the first real old-version-to-new-
  version update can only be tested after a later signed release exists.
- **Decision:** a signed 0.1.16-tag build updated to the signed 0.1.17
  candidate using an isolated loopback feed; the app version changed in place
  at the same non-default test path. The official GitHub stable endpoint and
  the user's exact custom path still require an authorized published release.
- **Note:** the listed custom install path was absent during the local build,
  so no existing app was overwritten or installed there.
- **Done when:**
  - Settings finds and installs the signed 0.1.17 update from 0.1.16.
  - The app restarts and still resides at the same custom path.
  - Existing configuration and conversations remain available.
- **Target:** 0.1.17.

---

## Apply external edits to config.toml without restarting the app

- **What:** when `config.toml` changes on disk outside the app (hand edit, CLI,
  SDK, another window), pick the change up live instead of requiring a restart.
- **Why:** the agent reads permissions from an in-memory `ConfigManager` that is
  only written by the `set_config` and `reset_config` commands, and read from
  disk once at startup. Editing the file by hand therefore changes nothing until
  the app restarts, which made a denied command look like a stale build. The
  existing `FileWatcher` covers workspace paths only, and its `fs-change` event
  has no consumer, so config changes are never observed.
- **Decision:** deferred. A watcher alone is not sufficient because `set_config`
  writes the whole `AppConfig` from the frontend's in-memory copy, so the next
  UI save would silently clobber an external edit with no merge. Rejected for
  now: reloading on every command (loses the ability to reason about which
  settings a running command saw, and makes the approval decision depend on file
  I/O) and a full merge strategy (needs conflict semantics we have not agreed
  on). The immediate confusion is addressed instead by naming the rule that
  gated a command in the denial message.
- **Done when:**
  - An external edit to `config.toml` affects the next command without a restart.
  - A subsequent save from Settings does not silently discard the external edit,
    or the conflict is surfaced to the user.
  - A test covers both the reload and the clobbering case.
- **Target:** unscheduled.

---
