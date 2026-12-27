# Completed backlog work

This is the engineering queue for verified fixes and features that are waiting
for a release. The versioned `CHANGELOG.md` and published GitHub Release are the
permanent records after publication.

All items through v0.1.37 have been released.

## Waiting for release

### Fix mid-turn duplicate assistant message, out-of-order live timestamps, and cumulative turn timer on completed tools
- **What:** Frontend-only fix. `onAgentConversationUpdate` (`src/stores/conversationStore.ts`) clears `streamingContent`/`streamingReasoning`/`streamingMessageId` atomically with the conversation update once the streaming message is finalized (has `tool_calls` or a later tool/assistant step follows), while preserving the buffer on mid-stream partial updates. `showPreview` in `MainContent.tsx` is suppressed when `streamingMessageId` is already in `activeConversation.messages`, and a `visibleMessages` overlay keeps the live buffer ahead of a lagging persisted snapshot. Live activity groups now use `steps[steps.length - 1]?.created_at` instead of the turn-start `streamStartedAt`; the elapsed counter is scoped per step/phase (`stepKey` resets on new step or tool result). `AssistantActivityGroup` only labels the latest tool call as running when its result is not yet in `toolResultsMap`, falling back to `Thinking` after completion.
- **Why:** Multi-round tool turns rendered a duplicate of the previous round's body at the bottom with the turn-start timestamp (`10:21 -> 10:17`), and completed tools kept pulsing with cumulative turn elapsed seconds (`233s` on a fast `read_file`).
- **Environment:** Observed on macOS, Supergravity `v0.1.35` (`78b6a1a`), Tauri desktop chat view with streaming enabled. Implemented and verified on macOS (repo `main`, uncommitted working tree as of this entry, 2026-12-24).
- **Decision:** Implemented per the BACKLOG Decision (frontend store/render path only, no persisted message schema change). Audit report: `~/.supergravity/brain/3610dbb6-0a7e-4065-9b59-17bf25f7a63b/audit-duplicate-message.md` (no blocking findings; one minor non-blocking note about the bare "Thinking" row between rounds, mitigated by the existing `hasLiveActivity` guard). Awaiting release.
- **Done when (released):** Shipped in the next version with a dated `CHANGELOG.md` entry; `npm test` and `tsc --noEmit` clean as part of release checks.
- **Test evidence:** `npm test` 125/125 pass (incl. new `tests/frontend/liveActivityStatus.test.ts` and the mid-turn clear/preserve store test in `tests/frontend/conversationStore.test.ts`); `npx tsc --noEmit` clean.

### Artifact viewer: soft delete to `_trash/` bin (Stage 1/5)
- **What:** Trash/restore/empty IPC handlers with `.trashinfo` sidecars; `list_artifacts` hides trashed items by default via `include_trash`.
- **Test evidence:** `cargo test --test artifact_tests` 8/8 pass.

### Security: file-boundary `..` escape, restore-from-trash escape, policy hardening (ponytail-audit 2026-12-27)
- **What:** `policy::normalize_path` resolved `..` after a non-existent directory lexically against an unpopped stack, so `/ws/nope/../../etc/passwd` was judged inside `/ws`; it now pops the canonical base. `restore_artifact` requires the source to be inside `brain/<conv>/_trash` and checks the destination with the shared `path_is_within_root` (sidecar `x/y/../../../../../f` previously escaped via `create_dir_all` + `rename`). `check_file_boundary` uses `resolve_policy_value` and no longer treats an empty policy as `allow`. Plaintext fallback when the brain key is unavailable now logs a warning. `getrandom` replaced by `ring::rand::SystemRandom`.
- **Why:** A prompt-injected agent could write outside the workspace through any file tool, or overwrite arbitrary user files through one Restore click.
- **Environment:** macOS, repo `main` after `e99feea`, source audit plus unit/integration tests; no live exploit reproduction.
- **Decision:** Fix the root cause once in `normalize_path`; restore reuses it.
- **Test evidence:** New `dotdot_through_missing_dirs_cannot_escape_root`, `restore_artifact_rejects_sidecar_escaping_through_missing_dirs`, `restore_artifact_rejects_source_outside_trash`; `cargo test --lib policy` 3/3, `cargo test --test artifact_tests` 10/10, `cargo test --lib agent` 105/105, full `cargo test` green before commit.

