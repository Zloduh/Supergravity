# Backlog

Agreed work that is not yet implemented. Verified work waiting for release is
tracked in [COMPLETED_BACKLOG.md](COMPLETED_BACKLOG.md).

Entries whose behavior depends on the machine (terminal rendering, OS
services, installed tools) must carry an **Environment:** line recording the
OS, tool versions, and where the observation was made. One machine's
observation is not a universal claim.

## Prioritized bugs

### Verify Windows `pwsh` preference and PSReadLine banner handling on real Windows 10/11
- **What:** Verify `pwsh` preference, initial shell output / PSReadLine banner readiness, and `&&`/`||` guidance on real Windows 10/11.
- **Why:** Unit tests ran on macOS with a synthetic `PATH`; actual `pwsh` spawning, `wait_for_initial_output` readiness, and `&&`/`||` command execution are unverified on real Windows.
- **Environment:** Unit tests verified on macOS (`cargo test --lib terminal` 71/71, `cargo test --lib agent` 77/77); real Windows 10/11 host pending.
- **Decision:** Keep the `pwsh` default preference and Windows PowerShell 5.1 guidance in place and validate on a real Windows host before release.
- **Done when:** A Windows 10/11 host confirms `pwsh` launches, `&&` commands succeed, and no banner-readiness timeout occurs.
- **Target:** Next release verification.

### Image-related LLM request errors permanently poison a conversation
- **What:** Image-related LLM request errors (e.g. provider `"Could not process image"`) permanently poison a conversation: the image stays in history and is re-sent on every turn, so every future request fails with no recovery path in the UI.
- **Why:** Users cannot recover or continue the conversation once a single image fails provider validation.
- **Environment:** Reproduced against local Splash/OpenAI-compatible vision server on macOS; also reported from a Windows user.
- **Decision:** Defer; needs a recoverable-failure design (surface clear error + retry-without-images).
- **Done when:** Provider image errors surface a clear error and allow retrying or continuing the conversation without the failing image.
- **Target:** Unscheduled.

### Stale images re-sent to the LLM on every subsequent turn
- **What:** All images from conversation history are re-included and re-sent to the LLM on every subsequent turn.
- **Why:** Explodes token counts on multi-turn sessions and multiplies the blast radius of any single bad image.
- **Decision:** Defer; consider only attaching recent-turn images or capping total image payload.
- **Done when:** Request building limits historical image re-transmission (e.g. recent-turn window or payload cap) without breaking active vision turns.
- **Target:** Unscheduled.

## Prioritized feature requests

None currently scheduled. (Entry 12 and Co-op Terminal Phases 1–4 shipped in
`v0.1.25`; live `btop` binary capture remains to be verified on a host with
`btop` installed.)
