# Completed backlog work

This is the engineering queue for verified fixes and features that are waiting
for a release. The versioned `CHANGELOG.md` and published GitHub Release are the
permanent records after publication.

All items through v0.1.34 have been released.

## Waiting for release

### Aux pane retention fix: pane stays open on conversation switch (regression of v0.1.33)
- **What:** `appStore.setActiveArtifact(null)` set `artifactPaneOpen: false`; the `ArtifactPane.tsx` effect on conversation/workspace change called it, so the pane closed on switch despite the v0.1.33 retention claim. Fix: new selection-only `clearActiveArtifact` action in `appStore.ts`; `ArtifactPane.tsx` uses it instead; `tests/frontend/terminalDrawer.test.ts` regression added for the component path.
- **Why:** Restores the shipped v0.1.33 behavior (CHANGELOG): pane stays open on the same tab across conversation switches until explicitly closed; terminal/browser content still follows the active conversation; per-conversation artifact selection is still reset correctly.
- **Environment:** Implemented on macOS, repo `main` after `a23bac1` (working tree, uncommitted as of this entry). Manual testing on a test build passed on this machine (user-reported, 2026-12-22).
- **Decision:** Implemented per the agreed plan (Stage A, `plan-browser-localhost-and-aux-pane-retention.md`). Awaiting release.
- **Done when (released):** Shipped in the next version with a dated `CHANGELOG.md` entry; `cargo`/frontend tests and `tsc --noEmit` clean as part of release checks.

### Embedded browser allows localhost/private navigation again; accurate block errors (security-patch over-block)
- **What:** `wry_backend::is_allowed_navigation_url` (added in `a23bac1`) rejected private/loopback IP literals on every navigation hop, so `http://127.0.0.1:8765/` failed with a mislabeled "Blocked navigation to disallowed URL scheme 'http'". Fix: `navigation_block_reason` now blocks only disallowed schemes and cloud-metadata endpoints/IPs (incl. IPv4-mapped and NAT64-embedded); private/loopback/LAN allowed; errors name the URL and the real reason. `browser/mcp.rs` `navigate_page` no longer hard-errors on `RequiresApproval` (that path has no approval channel — policy gating returns in Stage C). Also fixes a NAT64 prefix segment-order bug in `agent/web.rs` (`0x64ff`/`0x9b` → `0x0064`/`0xff9b`) with a regression test, and adds allow/block unit tests for the navigation policy.
- **Why:** The embedded browser is the local-dev feature ("Local development server" badge); the patch's stated browser goal was cloud-metadata blocking, not local dev. Agent-driven SSRF paths (`fetch_url`, `open_browser`) keep `RequiresApproval` → approval prompt behavior unchanged; metadata stays blocked everywhere.
- **Environment:** Implemented on macOS, repo `main` after `a23bac1` (working tree, uncommitted as of this entry). Manual testing on a test build passed on this machine (user-reported, 2026-12-22).
- **Decision:** Implemented per the agreed plan (Stage B, `plan-browser-localhost-and-aux-pane-retention.md`). Known accepted tradeoff: `on_navigation` cannot prompt, so a public page redirecting to loopback will load — same as pre-`a23bac1`; metadata hops remain blocked. Awaiting release.
- **Done when (released):** Shipped in the next version with a dated `CHANGELOG.md` entry; `cargo test --lib browser` and `cargo test --lib agent` pass as part of release checks.
