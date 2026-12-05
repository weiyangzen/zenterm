# frontend/app/view/preview/preview-directory.tsx
- source_path: `frontend/app/view/preview/preview-directory.tsx`
- source_hash: `0cf68c485f7836db8267531424e683b253a5b51ccb73204fba282d969bd20d0f`
- disposition: replace_redesign → files:zenterm-files-model+zenterm-file-preview+zenterm-files-view
- depth: how

## What
`DirectoryPreview` is the `directory` specialized view of the preview block: a sortable, resizable TanStack table (Name, Perms, Last Modified, Size, Type) of the current directory, with a synthetic `..` row, type-to-search filtering, keyboard navigation, context menus (new file/folder, rename, copy names incl. shell-quoted, open-in, delete), drag-out and drop-in copy (react-dnd), and macOS QuickLook on Space for local paths.
Data flow: `model.statFile.path` + `model.connection` → streamed `FileListStreamCommand` → `unfilteredData` → hidden-file + search filter → table. Mutations call FileMove/FileDelete/FileCopy/FileCreate/FileMkdir RPCs then `refreshCallback`. Entering a dir (double-click / Enter) calls `model.goHistory`, which rewrites block meta and re-routes the whole preview.
Risks: no virtualization (every row rendered), no filesystem watching (refresh only on explicit action or path change), new names concatenated into paths without containment checks, single-file delete with no confirmation, drop copies with a one-year timeout.

## How
- Directory contents are streamed in chunks and accumulated before a single state set; the list re-runs only when connection, path, or `refreshVersion` change (no watcher, no polling) — evidence: `frontend/app/view/preview/preview-directory.tsx:592`
- A synthetic `..` entry pointing at `FileInfo.dir` is prepended unless at root, and is pinned above sorted rows — evidence: `frontend/app/view/preview/preview-directory.tsx:598`
- Hidden files are filtered by name prefix (except `..`) and search is a substring match on the lowered name — evidence: `frontend/app/view/preview/preview-directory.tsx:626`
- Keyboard model is installed onto `model.directoryKeyDownHandler` (Cmd+F search, Esc, arrows, PageUp/Down, Enter navigates, Backspace edits query, printable keys append) — evidence: `frontend/app/view/preview/preview-directory.tsx:636`
- QuickLook is gated to macOS and local (no `connection`) blocks — evidence: `frontend/app/view/preview/preview-directory.tsx:680`
- Focused row is kept visible by manual scroll math against the OverlayScrollbars viewport (30px header margin) — evidence: `frontend/app/view/preview/preview-directory.tsx:349`
- All rows are mapped to DOM (no windowing), so very large dirs cost O(n) DOM nodes — evidence: `frontend/app/view/preview/preview-directory.tsx:474`
- New file/folder path is built as `dirPath + "/" + name` with no normalization or containment check — evidence: `frontend/app/view/preview/preview-directory.tsx:808`
- Drop-copy failure classifies overwrite/merge errors and offers "Delete Then Copy" or "Sync" retries via the error overlay — evidence: `frontend/app/view/preview/preview-directory.tsx:717`
- Context-menu Delete fires immediately (non-recursive first; recursive prompt only after a backend error) — evidence: `frontend/app/view/preview/preview-directory.tsx:424`

## Zenterm mapping
- `zenterm-files-model`: incremental async `read_dir` driven by the hot-CWD bus (OSC 7 → debounced `zenterm-cwd`), not a manual refresh counter; root/`..` handling via canonicalized paths with containment.
- `zenterm-files-view`: GPUI virtualized list, same sort/search/keyboard grammar; Follow/Pin pill in the header; entering a dir manually transitions Following → ManualPinned.
- Hardening: names validated (no separators/`..`), creates via `O_NOFOLLOW|O_EXCL`, renames/copies atomic, delete goes to trash first with confirm; QuickLook replaced by the native preview pane.
