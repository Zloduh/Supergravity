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
- **Why:** the problem it solves or the value it adds.
- **Decision:** what was chosen and what was rejected, with the reason.
- **Done when:** observable conditions that demonstrate completion.
- **Target:** the release it is planned for, or `unscheduled`.

---

## `write_terminal` sends documented escape sequences as literal text

- **What:** the `write_terminal` agent tool cannot actually send control
  sequences. The tool description promises "escape sequences such as `\u001b[A`
  for Up and `\u0003` for Ctrl-C", but no decoding exists anywhere in the write
  path (`write_terminal_for_conversation` → `write_terminal` →
  `session.tx.send(data)`), so the PTY receives the six literal characters
  `\u0003` instead of one Ctrl-C byte. Add an escape decoder before the PTY
  write and make the test suite cover control sequences.
- **Why:** found by live testing on 2026-12-11: driving an interactive bash
  PTY, every `\u0003` arrived as literal text, mangling command lines and
  leaving the shell stuck on one input line. Plain text works; every control
  sequence fails. TUIs are the stated purpose of the tool, and it cannot drive
  one. The existing test
  `raw_terminal_writer_sends_bare_keystrokes_without_newline` passes because it
  writes `"j"`, which needs no decoding — no test has ever sent an escape
  sequence.
- **Decision:** deferred pending approval of the fix design. Proposed: decode
  `\u00XX`-style escapes (plus conveniences like `\e`, `\r`, `\n`, `\t`) in
  `write_terminal_for_conversation` before the PTY write, and apply the 16000
  -byte limit to the decoded length. Open question: decode in the tool layer
  (`src/agent/mod.rs`) versus the terminal manager
  (`src/terminal/mod.rs`). A secondary observation from the same test:
  `read_terminal` literal matching can match echoed command text before the
  command's output appears, which will bite TUI reads; not yet decided whether
  that needs its own fix.
- **Done when:**
  - Sending `\u0003` to a PTY delivers a real `0x03` byte; the shell or TUI
    responds to it as Ctrl-C.
  - Sending `\u001b[A` delivers a real arrow-up sequence a TUI navigates on.
  - The 16000-byte limit is enforced on decoded bytes.
  - A test writes an escape sequence to `/bin/cat` and asserts the output
    contains the decoded control byte and no literal `\u` text.
  - The tool description matches observed behavior.
- **Target:** unscheduled.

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
- **Target:** 0.1.16.