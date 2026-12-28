# Completed backlog work

This is the engineering queue for verified fixes and features that are waiting
for a release. The versioned `CHANGELOG.md` and published GitHub Release are the
permanent records after publication.

All items through v0.1.38 have been released.

## Waiting for release

### Co-op Terminal v0.1.39: Safety, inline `Until:` reflexes, `Find` locator, region anchors, and vision parity (F1–F13)
- **What:** Implemented all F1–F13 benchmark findings + `Find` screen-coordinate locator: unknown-key rejection on `write_terminal` (F8), JSON-string `WaitUntil` parsing (F13) + inline `Until:<pattern>[@r0:r1[:c0:c1]][;timeout=<ms>ms]` steps inside `Keys` (F12), stale pre-write event filtering on `WaitForChangeMs` (Qwen4 F1), `RegionAnchor::{Top, Bottom, Scale}` on `RegionDef` + `tui_registry_add` (F1), `Find` regex locator returning `found_cells` on `get_terminal_screen`, region bounds + `SinceFingerprint` on `wait_for_terminal_change` (F9), multimodal PNG attachment on `capture_terminal_image` for vision models + cursor/pixel-snap fixes (F10/F11), and docs/registry/skill sync (F2/F3/F4/F6/F7).
- **Audit:** `/ponytail-audit` report saved to `audit-coop-terminal-v0139.md`; all 3 findings fixed (trailing Wait/Until subscription order, strict direct-child PNG path check, and `build_llm_messages_from_conversation` multimodal batch ordering test).
- **Status:** Verified; releasing in `v0.1.39`.
