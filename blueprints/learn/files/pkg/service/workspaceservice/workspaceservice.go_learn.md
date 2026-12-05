# pkg/service/workspaceservice/workspaceservice.go
- source_path: `pkg/service/workspaceservice/workspaceservice.go`
- source_hash: `58b7fcbbd24c7ca5a9c51137c29dc2d54c7590cf9ad69c310e1bad4f6fddc034`
- disposition: redesign_clean → plt:zenterm-srv
- depth: how

## What
Workspace/tab service for the tab bar and workspace switcher: `CreateWorkspace`, `UpdateWorkspace`, `GetWorkspace`, `DeleteWorkspace` (forced; may return a claimable workspace id for the window), `ListWorkspaces` (saved only), `GetColors`/`GetIcons` (palettes from wcore), `CreateTab`, `SetActiveTab` (returns tab + all its blocks as updates), `CloseTab` (destroys block controllers, deletes the tab, reports `closewindow` or `newactivetabid`).
Wrappers over `pkg/wcore/workspace.go` that add update collection and broker fan-out. Risks: controller destruction in `CloseTab` runs in an unguarded goroutine racing the DB delete.

## How
- Every mutation collects updates in context, returns them to the caller, and also re-broadcasts them asynchronously so other windows converge — evidence: `pkg/service/workspaceservice/workspaceservice.go:152`, `pkg/service/workspaceservice/workspaceservice.go:157`, `pkg/service/workspaceservice/workspaceservice.go:162`
- Update with no effective change returns nil and emits nothing — evidence: `pkg/service/workspaceservice/workspaceservice.go:51`
- UI delete is forced; if wcore finds an unclaimed workspace the id is returned so the window rebinds to it instead of closing — evidence: `pkg/service/workspaceservice/workspaceservice.go:96`, `pkg/service/workspaceservice/workspaceservice.go:97`
- Activating a tab returns the tab object and all its block objects as extra updates, so the switching window has everything needed to render without further fetches — evidence: `pkg/service/workspaceservice/workspaceservice.go:186`, `pkg/service/workspaceservice/workspaceservice.go:200`
- Closing a tab first fires controller teardown for each block (PTYs stop), then runs the recursive delete; an empty workspace result is reported as "close the window" — evidence: `pkg/service/workspaceservice/workspaceservice.go:222`, `pkg/service/workspaceservice/workspaceservice.go:228`, `pkg/service/workspaceservice/workspaceservice.go:233`
- UI-created tabs always use the non-initial path, so they get the one-term layout — evidence: `pkg/service/workspaceservice/workspaceservice.go:153`

## Zenterm mapping
- `zenterm-workspace-model` exposes these as Layer-1 (workspace) and Layer-2 (tab / git worktree) commands; `zenterm-srv` serves them over typed `zenterm-rpc` (`0600` UDS + PEERCRED) for `zt` CLI, while the GPUI chrome calls them in-process.
- Preserve: "return updates + broadcast", claimable-workspace handoff, close-tab result (`close_window` vs `new_active_tab`), tab activation prefetching blocks. Harden: controller teardown is awaited within the cascade, and worktree tabs refuse deletion when dirty.
