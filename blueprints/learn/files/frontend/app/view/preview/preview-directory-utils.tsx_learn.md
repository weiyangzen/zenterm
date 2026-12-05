# frontend/app/view/preview/preview-directory-utils.tsx
- source_path: `frontend/app/view/preview/preview-directory-utils.tsx`
- source_hash: `671bdc9bab569ef7dc7d665762a40aff116ac49792c5943e0d567b0481cf57c4`
- disposition: replace_redesign → files:zenterm-files-model+zenterm-file-preview+zenterm-files-view
- depth: how

## What
Helper module for the directory view: human-readable size formatting (`getBestUnit`, IEC by default with one-letter suffixes), `ls`-style last-modified formatting (time for this year, date otherwise), icon-name validation, sort-direction icons, mimetype cleanup (strip `;charset`), and the mutation helpers `handleRename` and `handleFileDelete`, plus the directory "Default Settings" context submenu (sort order, show hidden files) that persists to global config.
Side effects: FileMove/FileDelete/SetConfig RPCs; every mutation ends with `model.refreshCallback()`.

## How
- Backend error strings are matched textually (recursive/overwrite/merge) to drive UI retry flows — a fragile string contract with the Go fileshare layer — evidence: `frontend/app/view/preview/preview-directory-utils.tsx:11`
- Size formatting guards non-finite/negative input and picks the unit by log base 1024/1000 with 3 significant figures — evidence: `frontend/app/view/preview/preview-directory-utils.tsx:27`
- Icon names from metadata are allowlisted by regex (lowercase, digits, dash, space) before use as CSS classes — evidence: `frontend/app/view/preview/preview-directory-utils.tsx:59`
- Rename of a directory appends a trailing slash to the source URI to signal directory semantics to the backend — evidence: `frontend/app/view/preview/preview-directory-utils.tsx:94`
- Delete tries non-recursive first; on the "recursive flag" error it shows a warning overlay whose button re-invokes delete with recursive=true (two-step confirm only for dirs) — evidence: `frontend/app/view/preview/preview-directory-utils.tsx:131`
- Sort and hidden-file defaults are written to global settings, not block meta, so they affect all preview blocks — evidence: `frontend/app/view/preview/preview-directory-utils.tsx:168`

## Zenterm mapping
- `zenterm-files-model`: typed error enum (`NeedsRecursive`, `WouldOverwrite`, `WouldMerge`) instead of string matching; size/time formatters rendered with `tabular-nums` in `zenterm-files-view`.
- Delete becomes trash-first with explicit confirm for both files and dirs; rename via atomic `renameat` within the canonical root.
