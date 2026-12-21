# Completed backlog work

This is the engineering queue for verified fixes and features that are waiting
for a release. The versioned `CHANGELOG.md` and published GitHub Release are the
permanent records after publication.

## Aux (side) pane: global retention — stay open until the user closes it

**Engineering note:** Replaced per-conversation aux pane state (`auxPaneByConversation`, `AuxPaneState`) with global `artifactPaneOpen`/`artifactPaneTab` state. Conversation switches no longer close or reset the side pane; it stays open on the same tab until the user explicitly closes it. `clearConversationContext` no longer resets the pane on conversation delete. Terminals and browser tabs remain conversation-scoped (their content follows the active conversation).

**Test evidence:** `tests/frontend/terminalDrawer.test.ts` — "retains Aux Pane open/tab state across conversation switches" and "keeps Aux Pane open when the active conversation is deleted". Frontend suite: 24/24 pass on the touched suites; `tsc --noEmit` clean. Two pre-existing failures (`artifactPaneLayout.test.ts`, `ipc_and_utils.test.ts`) fail identically before and after this change — unrelated.

## Artifact viewer: brain dir as canonical artifact store (Stage 0–6)

**Engineering note:** Stages 0–4 and 6 implemented: backend `list_artifacts` enrichment (summary/kind/language/is_upload/is_trashed), trash IPC (move/restore/empty), upload capture IPC, brain dir quota janitor, ArtifactList panel, preview pipeline (images/PDF/code/binary), HTML widget maximize modal, upload capture. Stage 5 trash UI covered by ArtifactList trash/restore/empty rows. PDF embed spike (`tests/spike/pdf_embed_test.html`) created but not verified in a real Tauri webview — Stage 0 go/no-go for the PDF path is pending manual WKWebView/WebView2 confirmation; PDF.js fallback available if the spike fails.

**Test evidence:** `cargo test --test artifact_tests` 8/8 pass; `tsc --noEmit` clean.
