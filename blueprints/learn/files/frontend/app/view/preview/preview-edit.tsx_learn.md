# frontend/app/view/preview/preview-edit.tsx
- source_path: `frontend/app/view/preview/preview-edit.tsx`
- source_hash: `b017178c6b7f6df3a679bba184cd884ad67619524c78d40592bf203ee6a2265f`
- disposition: replace_redesign → files:zenterm-files-model+zenterm-file-preview+zenterm-files-view
- depth: how

## What
`codeedit` specialized view: wraps the Monaco-based `CodeEditor` with the model's content, dirty-buffer setter, readonly flag from FileInfo, and a dotfile→language map (`.zshrc`, `.bashrc`, `.vimrc` → shell, `.xonshrc` → python) for files Monaco cannot infer from extension. Installs editor key handling (Cmd+E exit edit, Cmd/Ctrl+S save, Cmd+R revert) and the refresh callback.

## How
- Language override is keyed by basename for well-known shell rc files — evidence: `frontend/app/view/preview/preview-edit.tsx:15`
- Edits flow one way into `newFileContent` (dirty buffer); save/revert are model methods — evidence: `frontend/app/view/preview/preview-edit.tsx:105`
- Save accepts both Cmd+S and Ctrl+S inside the editor — evidence: `frontend/app/view/preview/preview-edit.tsx:53`
- Monaco keydown events are re-injected into Wave's global key model so app shortcuts still work while the editor has focus — evidence: `frontend/app/view/preview/preview-edit.tsx:81`
- The editor takes focus on mount only if the block node is focused (no focus steal) — evidence: `frontend/app/view/preview/preview-edit.tsx:88`
- Readonly comes from backend FileInfo — evidence: `frontend/app/view/preview/preview-edit.tsx:104`

## Zenterm mapping
- `zenterm-file-preview` quick-edit: native rope-backed text editor with tree-sitter highlighting (no Monaco); same dotfile→grammar table; opening a file auto-pins the files view (Following → AutoPinnedFile).
- Ctrl+S is never stolen while a terminal is focused (terminal supremacy); save is atomic temp+rename with an mtime conflict check.
