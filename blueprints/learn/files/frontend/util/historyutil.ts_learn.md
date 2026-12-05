# frontend/util/historyutil.ts
- source_path: `frontend/util/historyutil.ts`
- source_hash: `47f570450787d05dff3cc8c6e4a621231fff62b0fad6f20281cd31886f28c096`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Pure functions implementing browser-style back/forward navigation for the preview (file) and web (url)
views, with history stored in the block's metadata (`history`, `history:forward`). `goHistory` pushes
the current value and clears forward history; `goHistoryBack` pops back (or, if history is empty and
requested, navigates to the parent directory); `goHistoryForward` shifts forward. Each returns a
partial `MetaType` patch (or null for no-op) that the caller writes to the block. Also exports
`getParentDirectory` (POSIX-only, flagged in a comment as needing Windows support).
Defect: the null-path guard compares a boolean to null, so it never triggers.

## How
- Immutable update style: arrays are copied before mutation and a meta patch is returned, so the persisted block object is the single source of truth — evidence: `frontend/util/historyutil.ts:28`
- Bounded stacks: both back and forward lists are capped at 20 entries — evidence: `frontend/util/historyutil.ts:6`
- New navigation clears the forward stack (standard browser semantics) — evidence: `frontend/util/historyutil.ts:72`
- "Back to parent" fallback when history is empty, refusing at root — evidence: `frontend/util/historyutil.ts:31`
- Broken guard: `isBlank(...) == null` is always false — evidence: `frontend/util/historyutil.ts:10`
- Path logic is string splitting on "/" (no Windows, no normalisation) — evidence: `frontend/util/historyutil.ts:8`

## Zenterm mapping
- Directory navigation history belongs to `zenterm-files-model` as a typed, bounded back/forward stack; manual navigation also transitions the hot-CWD state machine to `ManualPinned` (per `ARCHITECTURE_SPEC.md` 5.1), which Wave has no notion of.
- Parent-directory computation uses `Path`/canonical containment from `zenterm-fs` (handles roots, symlinks, remote SFTP paths) instead of string splitting.
