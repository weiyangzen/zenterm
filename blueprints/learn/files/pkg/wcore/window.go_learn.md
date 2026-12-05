# pkg/wcore/window.go
- source_path: `pkg/wcore/window.go`
- source_hash: `843b8996494ea19517d304604888c9194985df488c6bee19f211838b94b19fef`
- disposition: redesign_clean → plt:zenterm-store+chrome:zenterm-workspace-model
- depth: how

## What
Window lifecycle against the object store: `CreateWindow` (create or attach a workspace, insert Window, append to `Client.WindowIds`), `CloseWindow` (try to delete its workspace if unsaved, delete the Window, remove it from Client, notify Electron), `SwitchWorkspace` (rebind a window to another workspace, or focus the window already showing it), `CheckAndFixWindow` (startup repair), `FocusWindow` (MRU reorder of `Client.WindowIds`), `GetWindow`.
Side effects: DB mutations, eventbus messages to Electron, an RPC on the Electron route to focus a window. Risks: multi-step mutations are not wrapped in a single transaction, so a crash mid-way can leave dangling ids (later repaired by `CheckAndFixWindow`).

## How
- Invariant: a workspace is displayed by at most one window; switching to an already-open workspace focuses that window instead of rebinding — evidence: `pkg/wcore/window.go:41`
- Switching away attempts a non-forced delete of the old workspace, so unsaved scratch workspaces are garbage-collected while named ones survive — evidence: `pkg/wcore/window.go:55`
- A new window without a workspace gets a blank, unsaved scratch workspace (`applyDefaults=false`) — evidence: `pkg/wcore/window.go:85`
- `Client.WindowIds` doubles as the window MRU stack: focusing moves the id to the front — evidence: `pkg/wcore/window.go:206`
- Close order is workspace → window row → client list → Electron event; `fromElectron` suppresses echoing the event back to its origin — evidence: `pkg/wcore/window.go:137`, `pkg/wcore/window.go:162`
- Startup repair: a window pointing at a missing workspace is closed; a workspace with zero tabs gets a fresh tab — evidence: `pkg/wcore/window.go:181`, `pkg/wcore/window.go:184`
- New windows carry `IsNew=true` with zero pos/size so the shell chooses placement; the flag is cleared on the first pos/size save — evidence: `pkg/wcore/window.go:107`

## Zenterm mapping
- `zenterm-store` keeps Window → Workspace (1:1 while open) and the window MRU list; `zenterm-workspace-model` keeps "switch to an open workspace = focus that window" and scratch-workspace GC on switch/close.
- Zenterm wraps each lifecycle operation in one SQLite WAL transaction instead of relying on startup repair; the Electron eventbus becomes a direct `zenterm-window-shell` call.
