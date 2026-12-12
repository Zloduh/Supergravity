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

## TUI co-presence: agent observes and reacts to rendered terminal screens

- **What:** the agent can now see, interpret, and act on what is actually
  rendered inside the integrated terminal, not just raw byte output. Six
  capability entries shipped across the sprint:
  - TUI app registry (`src/terminal/app_registry.rs`) with detection
    patterns, modes, keybindings, and named regions for vim, k9s, htop, and
    lazygit; agent tool `identify_terminal_app`.
  - Input-mode detection (`detect_mode`); agent tool `detect_terminal_mode`.
  - Screen-region parsing (`extract_regions`, bounds scaled to the real
    screen height); agent tool `extract_terminal_regions`.
  - Debounced screen-change event channel in the xterm bridge plus the
    `wait_for_terminal_change` agent tool.
  - Screen snapshots, selection retrieval, and draft write-back through the
    terminal-state bridge (`request_terminal_screen`,
    `request_terminal_selection`, `request_terminal_selection_writeback`).
- **Why:** the agent previously saw a screen full of text and guessed. The
  registry, mode detection, region parsing, and change channel give it
  structure so each step is grounded in a real observation.
- **Verification:** live-tested against vim in the Aux Pane terminal on the
  freshly built binary. Screen snapshot, change-wait, keystroke injection,
  app detection, mode detection, and region extraction all observed working
  end to end. `cargo test --lib terminal::app_registry` 29 passed / 0 failed;
  release build clean.
- **Release:** not yet released. Awaiting the 0.1.19 merge and tag.
- **Done when:**
  - The merged branch carries the whole co-presence arc and passes the
    release checks.
  - A dated CHANGELOG entry exists before the version tag.
- **Target:** 0.1.19.

---

## TUI detection false positives found by the live vim test

- **What:** two detection bugs surfaced by live-testing the built binary
  against vim, both fixed in `src/terminal/app_registry.rs`.
  - A vim buffer whose comment mentioned "k9s" was misdetected as k9s, and
    k9s search mode fired on any `//` comment line. Fixed by adding a vim
    status-line position/mode token pattern (`\d+,\d+\s+(All|Top|Bot)$`,
    weight 4), anchoring the k9s app-name pattern to breadcrumb tokens, and
    anchoring k9s search/filter mode patterns to lone-slash and `f/`
    prompts. Commit `018f0bc`.
  - The word "status" in vim source tripped lazygit's weak weight-1
    alternation `Press (enter|')?to view|status`. Fixed by keeping only the
    distinctive `Press ... to view` half. Commit `4639b46`.
- **Why:** detection that guesses on weak substring hits makes the agent act
  on the wrong app. The live test is what exposed both; unit tests alone had
  passed.
- **Verification:** three regression tests added (vim status-line token,
  vim-source-mentioning-k9s not detected as k9s, k9s search mode requiring a
  lone slash) plus one for the lazygit `status` case. `cargo test --lib
  terminal::app_registry` 29 passed / 0 failed. Live re-test in the new
  detached app reports vim with the status-line evidence and mode `normal`.
- **Release:** not yet released. Awaiting the 0.1.19 merge and tag.
- **Done when:**
  - The fixes ride along with the co-presence merge into the release.
- **Target:** 0.1.19.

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
