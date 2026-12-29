# Completed backlog work

This is the engineering queue for verified fixes and features that are waiting
for a release. The versioned `CHANGELOG.md` and published GitHub Release are the
permanent records after publication.

All items through v0.1.40 have been released.

## Waiting for release

### `write_terminal` `OnTimeout` cleanup keys and `\xHH` escapes in `Data`
- **Change:** Optional `OnTimeout` (up to 16 plain keys) is sent only when `WaitUntil` or an inline `Until:` times out, replacing the skipped remaining keys. `Data` decodes `\xHH` for ASCII `00`-`7F`; invalid or non-ASCII forms pass through unchanged.
- **Evidence:** Unit tests in `src/terminal/tests.rs` (OnTimeout keys, decoder cases incl. `\x+1`, `\xZZ`, `\xC3`, `\\x1b`); live terminal-lab snake runs on the dev build used `OnTimeout: ["p"]` to re-pause after timeouts.
- **Target:** `v0.1.41`.

### `write_terminal` `RequireScreen` / `ForbidScreen` screen guards
- **Change:** A call can require or forbid a regex on the current screen (optional row/col bounds). On mismatch nothing is sent and the status is `precondition_failed`; it fails closed when the screen can't be read or the read is truncated. `ForbidScreen` is re-checked before `OnTimeout` keys go out.
- **Evidence:** Unit tests for `screen_guard_mismatch` and zero-byte fail-closed refusal; live check on the dev build (2026-12-29): `RequireScreen PAUSED` sent 2 bytes (both keys reached the game), `RequireScreen NOT_ON_SCREEN` and `ForbidScreen PAUSED` returned `precondition_failed` with 0 bytes. Audit findings 1, 2, 3, 5 fixed; manifest test passes.
- **Target:** `v0.1.41`.

### Workspace Files no longer jumps to the Artifacts tab
- **Change:** `setActiveArtifact(artifact, targetTab?)` stays on `files` when already there; chat artifact cards, plan review and Settings pass `'artifacts'`, Command Palette passes `'files'`.
- **Evidence:** 3 new tests in `tests/frontend/appStore.test.ts`; frontend suite 147/147.
- **Target:** `v0.1.41`.

### `SUPERGRAVITY_MODEL` in terminals
- **Change:** Terminals spawned by `open_terminal` and by the Terminal tab get `SUPERGRAVITY_MODEL` = the conversation's model, falling back to the default model, then the active provider's first model. One shared `AgentEngine::terminal_env` serves both spawn paths.
- **Evidence:** `spawn_terminal_with_env_exposes_supergravity_model` and `pick_model` unit tests; live check on the dev build (2026-12-29): a Terminal-tab shell printed `[unsloth/Qwen4-35B-A3B-GGUF:UD-Q4_K_M]`, and the spawn log showed the same value.
- **Target:** `v0.1.41`.
