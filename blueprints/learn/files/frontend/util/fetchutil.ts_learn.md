# frontend/util/fetchutil.ts
- source_path: `frontend/util/fetchutil.ts`
- source_hash: `e586f662ff71f36c9a7249dfbc963b32dcc1252fd1ff0d656568042415a23046`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
A `fetch` shim shared by renderer and Electron main code. In a non-window (main process) context it
asynchronously imports Electron's `net` module and, once available, routes requests through
`net.fetch`; in the renderer it falls back to the browser `fetch`. Used by the WOS object store and
global file fetches so the same modules work from both processes.

## How
- Environment detection by `typeof window`, with a dynamic import so the renderer bundle never statically depends on Electron — evidence: `frontend/util/fetchutil.ts:8`
- Race: the Electron module loads asynchronously, so calls issued before the import resolves silently use global fetch — evidence: `frontend/util/fetchutil.ts:17`
- Import failures are swallowed (best-effort fallback) — evidence: `frontend/util/fetchutil.ts:11`

## Zenterm mapping
- Dropped. There is one Rust process model; data access goes through `zenterm-store` / `zenterm-fs` APIs, not HTTP fetches to a local server. No network client exists in the UI path.
