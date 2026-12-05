# frontend/app/view/preview/previewenv.ts
- source_path: `frontend/app/view/preview/previewenv.ts`
- source_hash: `95eff990dbd33ccb38ab88ac06b9e756f8a4af33cc2e7c007ccc0ee7fcc963f8`
- disposition: replace_redesign → files:zenterm-files-model+zenterm-file-preview+zenterm-files-view
- depth: how

## What
Type-only declaration of `PreviewEnv`, the narrowed `WaveEnvSubset` the preview view depends on: QuickLook IPC, the file RPCs (ConnEnsure, FileInfo, FileRead, FileListStream, FileWrite, FileMove, FileDelete, FileCopy, FileCreate, FileMkdir), SetConfig/SetMeta, suggestion RPCs, fullConfig atom, object service, WOS, three settings keys, and conn-status atoms. It documents the complete capability surface of the preview feature and enables mocking in tests/previews.

## How
- Dependency injection via a typed subset of the global env, so the view can be rendered with fakes — evidence: `frontend/app/view/preview/previewenv.ts:6`
- The full filesystem capability set is enumerated as RPC commands (read, list-stream, write, move, delete, copy, create, mkdir) — evidence: `frontend/app/view/preview/previewenv.ts:10`
- Settings dependencies are type-restricted to `preview:showhiddenfiles`, `editor:fontsize`, `preview:defaultsort` — evidence: `frontend/app/view/preview/previewenv.ts:33`

## Zenterm mapping
- `zenterm-files-model` exposes an `FsBackend` trait (local + SSH impls) with exactly these ops; the view crate depends on the trait via `zenterm-view-api`, never on concrete transports.
