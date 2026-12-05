# frontend/util/previewutil.ts
- source_path: `frontend/util/previewutil.ts`
- source_hash: `8fdd468955860b27c3c9345a5e77d1083bd955a3206dd72ff3b40748a05845cb`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`addOpenMenuItems(menu, conn, finfo)` appends file-related context-menu items used by the directory
listing and preview header: for local files "Reveal in Finder/Explorer/File Manager" and "Open File in
Default Application" (via preload `openNativePath`); for remote files "Download File" (via a
`wsh://conn/path` URI); then "Open Preview in New Block" for files and "Open Terminal Here" (new shell
block with `cmd:cwd` set to the directory, on the same connection).

## How
- Local vs remote branching on connection presence; WSL host-path resolution is an acknowledged TODO — evidence: `frontend/util/previewutil.ts:14`
- Reveal targets the directory itself for folders and the parent directory for files — evidence: `frontend/util/previewutil.ts:19`
- Remote files are addressed with a uniform `wsh://<conn>/<path>` URI — evidence: `frontend/util/waveutil.ts:94`
- "Open Terminal Here" creates a term block that inherits the connection and cwd from the file entry — evidence: `frontend/util/previewutil.ts:66`
- Async actions run fire-and-forget (errors not surfaced to the user) — evidence: `frontend/util/previewutil.ts:47`

## Zenterm mapping
- `zenterm-files-view` provides native context menus with the same verbs; "Open Terminal Here" asks the host (`ShellHostApi` in `zenterm-view-api`) to spawn a term pane in the hot connection/cwd, keeping files and term leaves decoupled.
- Remote download goes through `zenterm-conn`/`zenterm-fs` SFTP with strict host-key verification, not a URI handed to a browser downloader; failures surface as toasts rather than being dropped.
