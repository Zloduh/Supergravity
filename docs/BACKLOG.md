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

## Token speed widget: hero number and per-response history

- **What:** redesign the "Model state" widget's empty middle. Replace the
  gauge-style filler with: a hero tok/s readout (large, monospace,
  `tabular-nums`) plus a delta arrow comparing to the previous response;
  beneath it, a per-response speed history as vertical bars — one muted bar
  per recent response, the latest response lit in the accent color, an
  auto-scaled axis labelled with the actual recent maximum, a dashed average
  reference line, "Oldest"/"Latest" direction labels, and hover tooltips
  giving each bar's exact tok/s. The existing header, footer token count, and
  generation progress bar stay unchanged. A visual mockup of the agreed design
  exists at
  `~/.supergravity/brain/b590e6dc-e522-4d25-a660-b779891e2266/token-speed-widget.html`.
- **Why:** the current widget shows a circular gauge for tok/s — decoration
  pretending to be data — and collapses to "0 tok" with dead air between
  responses. Instantaneous speed alone cannot show whether inference is stable
  or thrashing; a per-response history makes dips and spikes visible at a
  glance, which is the main diagnostic for a local-LLM setup. Agreed in
  conversation on 2026-12-11 after comparing the gauge, the user's stacked
  bar mockup, and the refined design.
- **Decision:** hero number + delta on top, single-series bar history in the
  middle, existing footer/progress bar kept. Rejected: stacked two-color bars
  (implies a total that speed does not have), a fixed 750 scale (our runs are
  ~167 tok/s, so every bar becomes a stub), per-cell decoration or animated
  filler (the widget should read like a tachometer, not a screensaver). Open
  prerequisite to verify before implementation: whether the backend records a
  per-response average tok/s or computes speed live from the stream only. If
  stream-only, the history starts empty and a small persistence addition is
  needed first.
- **Done when:**
  - The widget's middle shows the hero tok/s number with a delta arrow
    (green up, red down) versus the previous completed response.
  - A bar per recent response renders, auto-scaled to the recent maximum with
    the real maximum labelled; only the latest response uses the accent color.
  - A dashed line marks the history average; hovering a bar shows its exact
    tok/s and response index.
  - Idle state keeps the last run's history visible (dimmed) instead of
    collapsing to zero.
  - The header, footer token count, and generation progress bar are unchanged.
- **Target:** unscheduled.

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

## Verify the first automatic update at the custom install path

- **What:** exercise a signed update from an installed 0.1.16 app and confirm
  it updates in place at
  `/Users/s0ukx3z/Predrag/App/Supergravity.app`.
- **Why:** 0.1.15 predates the updater, so the first real old-version-to-new-
  version update can only be tested after a later signed release exists.
- **Decision:** the 0.1.16 updater flow, local signing, and manifest generation
  are implemented and tested. Validate the full download/install/relaunch path
  against 0.1.17 rather than changing the released version to simulate it.
- **Done when:**
  - Settings finds and installs the signed 0.1.17 update from 0.1.16.
  - The app restarts and still resides at the same custom path.
  - Existing configuration and conversations remain available.
- **Target:** 0.1.17.

---

## Review the KaTeX security advisory

- **What:** update the KaTeX and Markdown rendering dependency set to a
  version that resolves the remaining low-severity production advisory.
- **Why:** `npm audit --omit=dev` reports a KaTeX trust-restriction advisory.
  The available fixes require major dependency-version changes across the
  Markdown/rendering stack.
- **Decision:** defer the upgrade from 0.1.16 rather than applying a forced
  major update without compatibility validation.
- **Done when:**
  - The production audit no longer reports the KaTeX advisory.
  - Existing Markdown, math, and Mermaid rendering behavior passes tests.
- **Target:** unscheduled.

---
