# frontend/app/view/preview/preview-model.tsx
- source_path: `frontend/app/view/preview/preview-model.tsx`
- source_hash: `fb1a5fc0b7de105db494db7053dcd8279ff0558b9b2cb839e7b9d26c25a684ac`
- disposition: replace_redesign → files:zenterm-files-model+zenterm-file-preview+zenterm-files-view
- depth: why

## What
`PreviewModel` is the ViewModel behind the `preview` block view (WaveTerm's file browser + file viewer + editor in one block). Its whole state is derived from two block-meta keys: `file` (path, defaulting to `~` when blank) and `connection` (local or remote conn name). A chain of async jotai atoms turns that into: `connection` (ensures the conn is up), `statFile` (FileInfo RPC over a `wsh://<conn>/<path>` URI), `fileMimeType`, `fullFile`/`fileContent` (base64 FileRead), and finally `specializedView`, a routing decision string consumed by `preview.tsx`.
File-type routing (`getSpecializedView`): load/connection errors first; not-found path → `codeedit` (lets you create the file); pdf/image/video/audio → `streaming`; size > 10 MB → error; csv > 1 MB → error; `directory` → `directory`; csv → `csv` (or `codeedit` in edit mode); markdown/mdx → `markdown` (or `codeedit` in edit mode); any text-ish mimetype (text/*, json/yaml/toml, xml, a list of application/* scripting types) or empty file → `codeedit` (Monaco); everything else → "Preview (mimetype)" error. HTML is not rendered: `text/html` falls into the text branch and opens as source in Monaco.
Directories open in the same block: `goHistory(path)` rewrites block meta `file` and pushes onto a meta-stored back/forward stack; `goParentDirectory` navigates to `FileInfo.dir`; header shows path, bookmark long-click menu (Home, Desktop, Downloads, Documents, Root), and a parent-dir pre-button. Saving writes base64 through FileWriteCommand. Side effects: block-meta writes via ObjectService, RPCs over TabRpcClient, config writes. Risks: Monaco + markdown (rehype-raw) + PDF iframe all run inside Chromium with JS; writes are whole-file overwrites with no atomic temp+rename; no binding to any terminal's CWD.

## How
- Path source of truth is block meta; a blank `file` silently resolves to the home directory, so every fresh preview/files block lands in `~` regardless of which terminal is active — evidence: `frontend/app/view/preview/preview-model.tsx:383`
- All file I/O is connection-qualified by formatting `wsh://<conn>/<path>` URIs, so the same model browses local and SSH/WSL hosts transparently — evidence: `frontend/app/view/preview/preview-model.tsx:862`
- Stat → mimetype → view routing is a pure async derivation; the ordered `if` chain makes precedence explicit (errors, notfound, streaming, size caps, directory, csv, markdown, text) — evidence: `frontend/app/view/preview/preview-model.tsx:502`
- Size guards bound memory: 10 MB global preview cap and 1 MB CSV cap, checked before content is fetched by the view — evidence: `frontend/app/view/preview/preview-model.tsx:34`
- Edit buffer is three-layered: `newFileContent` (dirty edits) overrides `fileContentSaved` (last saved) overrides fetched `fullFile`; navigation clears both buffers so stale edits never leak to the next path — evidence: `frontend/app/view/preview/preview-model.tsx:457`
- Refetch is driven by a `refreshVersion` counter atom subscribed inside `fullFile`, not by a filesystem watcher; views install a `refreshCallback` that bumps it — evidence: `frontend/app/view/preview/preview-model.tsx:434`
- History/navigation persists in block meta via `goHistory` + ObjectService UpdateObjectMeta, so back/forward survive reloads — evidence: `frontend/app/view/preview/preview-model.tsx:586`
- Save failure is surfaced as an `errorMsgAtom` overlay instead of throwing; save itself is a single overwrite RPC of base64 data — evidence: `frontend/app/view/preview/preview-model.tsx:670`

## Why
### One block view routes every file type via a derived `specializedView`
- driver: a single "open anything" widget (`files`, `wsh view`, clicks on paths) must handle dirs, text, media and tables without the caller knowing the type.
- alternatives: separate block view types per file kind (dir browser, editor, image viewer) — worse because callers would need to stat first and switching from dir to file would replace the block.
- tradeoff: one big model with many atoms and per-view callback slots (`refreshCallback`, `directoryKeyDownHandler`, `codeEditKeyDownHandler`) mutated by children.
- significance: routing must stay a pure function of (FileInfo, mimetype, edit flag, errors); zenterm keeps that as a Rust enum `PreviewKind` decided in `zenterm-files-model`, rendered by `zenterm-file-preview`.
- level: I (likely because preview.tsx maps the returned string to exactly five components via one lookup table)

### Path lives in block meta, defaulting to `~`
- driver: block state must persist across reloads and be addressable from wsh/CLI (`wsh view <path>` just sets meta).
- alternatives: derive initial path from the focused terminal's CWD — worse for WaveTerm because the preview model has no access to term state, but this is exactly the defect zenterm fixes.
- tradeoff: persistence and scriptability at the cost of context-blindness; a fresh files widget always opens home.
- significance: zenterm replaces the static default with hot-CWD 5-level resolution (focused term → MRU term in Layer-2 tab → tab/worktree root → workspace root → `$HOME` last) and a Following/AutoPinnedFile/ManualPinned state machine: the files view follows `cd` and focus changes, auto-pins when the user opens a file for preview, and offers Follow/Re-sync to return.
- level: I (likely because `metaFilePath` returns "~" for blank meta with no other input)

### Rich rendering delegated to Chromium components (Monaco, rehype markdown, iframe PDF)
- driver: maximum format coverage for minimal code by reusing web-ecosystem renderers.
- alternatives: native renderers per type — worse in an Electron app because it duplicates what the browser already provides.
- tradeoff: big JS heap, a markdown pipeline that parses raw HTML (rehype-raw then rehype-sanitize allowlist incl. custom tags) and resolves relative images through the local stream-file endpoint; PDF runs in the Chromium viewer.
- significance: zenterm mandates zero-JS native preview: pure-Rust CommonMark/GFM renderer with zero raw HTML/JS execution, tree-sitter highlighting instead of Monaco, lazy parsers to stay within the 45 MB idle RSS budget.
- level: I (likely because the imports show Monaco types and the Markdown element is the shared web component)

### Whole-file overwrite writes and best-effort errors
- driver: simplicity over a remote-capable RPC (`FileWriteCommand` with base64 payload).
- alternatives: atomic temp+rename with conflict detection — worse only in implementation effort.
- tradeoff: crash mid-write or concurrent external edits can lose data; no path containment check client-side.
- significance: zenterm hardens with canonical path containment, `O_NOFOLLOW`, atomic temp+rename, mtime conflict check, and trash-first delete.
- level: I (likely because handleFileSave sends the full buffer in one call and only reports errors)

## Zenterm mapping
- `zenterm-files-model` (forbid unsafe): owns path/connection, FileInfo, `PreviewKind` routing with the same size caps, history stack, and the hot-CWD Follow/Pin state machine fed by `zenterm-cwd::HotCwdResolver` (never a bare `~` default).
- `zenterm-file-preview`: zero-JS renderers — tree-sitter highlighted text, pure-Rust CommonMark/GFM (raw HTML dropped), CSV grid, native image decode; PDF/video deferred or opened externally; HTML shown as source only.
- `zenterm-files-view`: GPUI directory list and editor surface; writes go through atomic temp+rename with `O_NOFOLLOW` and containment checks; deletes go to trash first.
