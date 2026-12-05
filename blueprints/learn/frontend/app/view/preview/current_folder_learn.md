# frontend/app/view/preview
- folder: `frontend/app/view/preview`
- depth: why

## What
The `preview` block view: WaveTerm's combined directory browser, file viewer and quick editor, and the target of the default `files` widget. Files:
- `preview-model.tsx`: `PreviewModel` (path/connection state from block meta, stat/read/write RPCs, file-type routing, history, header/menus, key handling).
- `preview.tsx`: React entry plus the string → component dispatch table and Open-File suggestions.
- Specialized views: `preview-directory.tsx` (+ `preview-directory-utils.tsx`, `entry-manager.tsx`, `directorypreview.scss`), `preview-edit.tsx` (Monaco via `view/codeeditor`), `preview-markdown.tsx` (shared Markdown element), `csvview.tsx` (+ `csvview.scss`), `preview-streaming.tsx` (pdf/image/video/audio over local HTTP).
- `preview-error-overlay.tsx`: error/confirm banner; `previewenv.ts`: the injected capability surface.
Data flow: block meta `file`/`connection` → model atoms (stat → mimetype → specializedView) → one specialized view → mutations via RPC → `refreshVersion` bump.

## How
- One model, many views: views install callbacks (`refreshCallback`, key handlers) onto the shared model rather than owning state — evidence: `frontend/app/view/preview/preview-edit.tsx:64`
- Routing is a pure ordered decision over FileInfo/mimetype/edit flag, with size caps of 10 MB (1 MB CSV) — evidence: `frontend/app/view/preview/preview-model.tsx:502`
- Dispatch uses a static map of five view kinds — evidence: `frontend/app/view/preview/preview.tsx:26`
- Every path is connection-qualified as a `wsh://` URI so local and remote share one code path — evidence: `frontend/app/view/preview/preview-model.tsx:862`
- Blank path defaults to `~` (the root of the files-widget defect: no relation to the active terminal) — evidence: `frontend/app/view/preview/preview-model.tsx:383`
- No filesystem watcher: freshness is manual refresh or path change — evidence: `frontend/app/view/preview/preview-directory.tsx:616`
- Capabilities are declared as a typed env subset for testability — evidence: `frontend/app/view/preview/previewenv.ts:6`

## Why
### Model/view split with a single model and pluggable specialized views
- driver: one block must morph between dir listing, editor, renderer, and media without being replaced, keeping header, history and connection state stable.
- alternatives: one block type per file kind — worse because navigating from a dir into a file would have to swap the block and lose history/position in the layout.
- tradeoff: the model accumulates fields for every view (monacoRef, markdownShowToc, directorySearchActive) and relies on mutable callback slots, so view lifecycles must clean up carefully.
- significance: the dependency direction is views → model, never model → views; zenterm keeps it as `zenterm-files-model` (no UI deps, forbid unsafe) consumed by `zenterm-file-preview` and `zenterm-files-view`.
- level: I (likely because all specialized views receive only `model` + `parentRef` props via `SpecializedViewProps`)

### Rendering delegated to web components (Monaco, rehype markdown, iframe PDF)
- driver: Electron app; reuse the browser for broad format support.
- alternatives: native per-format renderers — worse for upstream because they duplicate browser capabilities.
- tradeoff: high memory, a raw-HTML-capable markdown pipeline guarded only by a widened sanitizer allowlist, PDF JS engine, and a local HTTP stream endpoint.
- significance: zenterm's zero-JS preview mandate replaces this layer entirely (tree-sitter text, pure-Rust CommonMark/GFM with zero raw HTML/JS, native images, external open for PDF/media) and removes the local HTTP server (zero TCP).
- level: I (likely because preview-streaming hands URLs to iframe/video/audio and preview-edit imports monaco-editor directly)

### Remote-transparent paths via one URI scheme
- driver: same file browser for local, SSH and WSL.
- alternatives: separate local fs code path plus remote RPC path — worse because two implementations drift.
- tradeoff: all operations pay RPC overhead even locally, and error semantics are strings from the backend.
- significance: zenterm keeps the single abstraction as an `FsBackend` trait (local, SSH) with typed errors, and adds canonical-root containment, `O_NOFOLLOW`, atomic temp+rename writes and trash-first delete.
- level: I (likely because `formatRemoteUri` defaults the connection to `local` and is used by every RPC call site)

## Zenterm mapping
- `zenterm-files-model`: path, connection, FileInfo, `PreviewKind` routing, history, and the hot-CWD Following/AutoPinnedFile/ManualPinned state machine fed by the 5-level resolver (focused term → MRU term → tab/worktree root → workspace root → `$HOME` last), replacing the static `~` default.
- `zenterm-file-preview`: zero-JS renderers; `zenterm-files-view`: virtualized list/tree, Follow/Pin pill, inline rename; incremental `read_dir` on cwd events instead of manual refresh.
