# Completed backlog work

This is the engineering queue for verified fixes and features that are waiting
for a release. The versioned `CHANGELOG.md` and published GitHub Release are the
permanent records after publication.

All items through v0.1.39 have been released.

## Waiting for release

### v0.1.40 — Workspace Files tree/CRUD/editor, Artifacts Move to workspace, polyline terminal highlights, and XML leak guard
- **Fix:** Added `WorkspaceFileTree.tsx` + `workspaceTree.ts` (lazy expandable tree, Back/Forward/Up history, clickable breadcrumbs, multi-folder root switcher, resizable split, filter, hidden toggle, live `onFsChange`, inline create/rename/move/drag-drop/duplicate/delete, context menu), inline text/code editor (`Cmd/Ctrl+S`) + unified image/PDF/HTML preview in `ArtifactPane.tsx`, cross-volume-safe `move_path` + `move_artifact_to_workspace` IPC & UI popover next to "Save to disk", optional `Path`/`Color` SVG polyline route overlays on `highlight_terminal_region`, real-TUI Goal 9 recipes in `coop-terminal/SKILL.md`, and paired XML tool-call leak guard in `write_terminal`.
- **Verification:** `cargo test --no-fail-fast` (247 unit + all integration suites, `terminal_utf8_tests` 18/18), `npm run test` (144/144), `npx tsc --noEmit`, `npm run build`, and macOS `.app` bundle (`supergravity --version` and `Info.plist` both `0.1.40`).
