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

## One-shot scheduler lifecycle and complete task names

- **What:** one-shot timers now retain their conversation and project context,
  resume after an app restart, and persist a `fired_at` timestamp while
  disabling themselves. Legacy overdue timers without conversation context are
  marked expired instead of being replayed. The sidebar shows Fired, Expired,
  or Disabled and keeps a delete action; new names are stored in full, and
  legacy truncated names display their full prompt with wrapping.
- **Why:** completed timers should not look pending or execute again after an
  upgrade, and their full names should remain useful in the narrow sidebar.
- **Decision:** retain fired/expired tasks as history until the user deletes
  them. The scheduler API accepts exactly one of a one-shot duration or a
  recurring cron expression.
- **Verification:** Rust tests cover fired-state persistence, legacy expiry,
  restoration, and task status. All 85 Rust and 53 frontend tests pass; the
  frontend production build succeeds.
- **Target:** 0.1.17.

---

## Project permission preset behavior

- **What:** saving a project sets `require_command_approval` only for
  "Always Ask"; other presets clear the old hidden override. `Inherit Global`
  now follows the global approval policy, `Default` prompts outside project
  paths, and `Auto` prompts only for the existing risky-command patterns.
  Project path checks use path boundaries, and a required command approval is
  requested once.
- **Why:** a stale hidden `true` value previously overrode the selected preset
  and caused routine commands to require approval.
- **Decision:** presets are the sole source of project command-approval
  behavior; no separate hidden override is retained.
- **Verification:** frontend coverage checks stale-override clearing; Rust
  tests cover all presets, stale values, and project-path boundaries. All 85
  Rust and 53 frontend tests pass.
- **Target:** 0.1.17.

---

## Replace app icons with new design and compress .icns

- **What:** all five files in `icons/` replaced with a new icon design
  (metallic "S" with lightning bolt on blue rounded-square). The source image
  was a 2048×2048 JPEG cropped to the silver rounded-square border (1463×1463
  square crop, centered). Generated sizes: 16, 32, 64, 128, 256, 512, 1024.
  The `.icns` uses JPEG (quality 85) for entries ≥256px and PNG for smaller
  sizes, reducing it from 2.7 MB to 550 KB (79.6% reduction). The `.ico` now
  contains 6 PNG-compressed frames (16, 24, 32, 48, 64, 256) instead of the
  previous 2 (16, 24). `128x128@2x.png` is fixed from a mislabeled 128×128 to
  a true 256×256.
- **Why:** the old icons were placeholder art. The new design is the intended
  product icon. The `.icns` compression avoids shipping a 2.7 MB asset when
  550 KB is visually identical at every display scale.
- **Decision:** approved by the user on 2026-12-11. Crop-to-border (no dark
  background margin) chosen so the icon renders full-bleed in dock/taskbar.
  JPEG for large icns entries chosen over PNG because sips/optipng/pngquant
  were unavailable and sips formatOptions had no effect on already-optimized
  PNGs. The RGB PNGs were converted to RGBA without changing the visible
  artwork so Tauri can package them. No commit, tag, or push was performed;
  the changes are waiting for manual review.
- **Done when:**
  - `icons/32x32.png`, `icons/128x128.png`, `icons/128x128@2x.png` contain
    the new design at correct dimensions (32, 128, 256).
  - `icons/icon.icns` is valid, contains all 10 standard sizes (16→1024@2x),
    and is ≤600 KB.
  - `icons/icon.ico` contains 6 frames (16, 24, 32, 48, 64, 256).
  - `tauri.conf.json` bundle.icon paths unchanged (they already reference the
    same filenames).
  - A release build renders the new icon in the macOS dock, Windows taskbar,
    and Linux app grid.
- **Target:** next release (unscheduled).

---

## Token-speed history widget

- **What:** replaced the placeholder tok/s display with a current speed, delta
  from the previous response, and recent per-response bars. The chart shows
  its real maximum, average reference line, tooltips, and Oldest/Latest labels.
- **Why:** instantaneous speed alone does not show performance changes between
  responses.
- **Decision:** retain the most recent 12 completed response samples per
  conversation in memory; keep the header, token count, and generation bar.
- **Verification:** 50 frontend tests pass, including store and chart cases.
  The chart was rendered in a browser with sample values and showed the
  expected scaling, maximum, average, delta, and highlighted latest bar.
- **Target:** 0.1.17.

---

## Terminal control input and echo matching

- **What:** `write_terminal` now decodes documented Unicode/control escapes
  before the PTY write, enforces the 16000-byte limit on decoded input, and
  waits for PTY write completion while retrying interrupted system calls.
  Literal `read_terminal` matches ignore the initial echo of plain line input,
  while returned terminal output remains unchanged.
- **Why:** agents need actual control bytes for TUIs, and must not treat a
  command's local echo as its output.
- **Decision:** decode at the conversation-scoped terminal write boundary;
  unknown escapes stay literal. PTY writes wait for completion and retry
  interrupted system calls. Suppress only the expected plain-line echo during
  match evaluation.
- **Verification:** all 80 Rust tests pass, including real PTY control-byte
  delivery, a 30-write clean-zsh stress test, and a regression test for
  echoed-input matches. In a manual 0.1.17 Aux Pane retest on 2026-12-11,
  idle-then-type preserved the first character, command output appeared
  separately from the input echo, and Ctrl-C returned to a fresh prompt. The
  earlier parse-error cascade came from literal XML fragments sent by the test
  harness; after Ctrl-C and `reset`, the clean retest did not reproduce
  first-character loss or an echo-match failure.
- **Target:** 0.1.17.

---

## KaTeX security update

- **What:** upgraded KaTeX to 0.19.1 and pinned its renderer consumers to the
  same version.
- **Why:** resolves the remaining production KaTeX advisory without leaving
  multiple vulnerable copies in Mermaid or rehype-katex.
- **Decision:** use a package override for the shared KaTeX version; math and
  Mermaid rendering were checked after the update.
- **Verification:** frontend tests and production build pass; `npm audit
  --omit=dev` reports zero vulnerabilities.
- **Target:** 0.1.17.

---

## Local 0.1.17 candidate

- **What:** built the macOS app, DMG, and signed updater archive for manual
  testing.
- **Verification:** app and bundle metadata report version 0.1.17; the signed
  updater archive was generated. The retest candidate is in
  `../target/0.1.17-pty-fix/release/bundle/macos/Supergravity.app`; its DMG is
  `../target/0.1.17-pty-fix/release/bundle/dmg/Supergravity_0.1.17_aarch64.dmg`.
- A separate local round-trip updated a 0.1.16-tag test app to 0.1.17 via a
  loopback feed and verified the version changed in place. The official
  GitHub endpoint, actual user install path, and preservation of existing user
  data remain pending. The HTTP override was applied only to the isolated test
  build; the release configuration remains HTTPS.
- **Decision:** no commit, tag, or push until the user tests the app and signs
  off. The listed custom install path was not present, so no existing app was
  overwritten or installed.
