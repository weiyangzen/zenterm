# pkg/service/workspaceservice
- folder: `pkg/service/workspaceservice`
- depth: why

## What
Single file `workspaceservice.go` (registered as `workspace`): the tab bar and workspace switcher API — workspace create/update/get/delete/list, palettes, tab create, set-active (with tab + blocks prefetch), close-tab (controller teardown + recursive delete, returns `closewindow` or `newactivetabid`).

## How
- Mutations return collected updates and broadcast them asynchronously — evidence: `pkg/service/workspaceservice/workspaceservice.go:157`, `pkg/service/workspaceservice/workspaceservice.go:162`
- Delete is forced from the UI and may hand back a claimable workspace — evidence: `pkg/service/workspaceservice/workspaceservice.go:96`
- Activation returns tab and block objects as extra updates — evidence: `pkg/service/workspaceservice/workspaceservice.go:200`
- Close-tab fires controller teardown before the cascade — evidence: `pkg/service/workspaceservice/workspaceservice.go:224`

## Why
### Close-tab returns an explicit next-state instead of letting the UI infer
- driver: the UI must know whether to close the window or which tab to activate, atomically with the delete.
- alternatives: UI recomputes from the updated workspace — worse because of races between the delete and the update stream.
- tradeoff: a bespoke return type.
- significance: zenterm keeps `CloseTabResult { close_window | new_active_tab }` for both Layer-2 tabs and worktree tabs.
- level: I (likely because the service derives the result from wcore's returned new active id, `pkg/service/workspaceservice/workspaceservice.go:233`)

### Prefetch on activation
- driver: switching tabs should render immediately without per-block fetches.
- alternatives: lazy fetch per block — more round trips over HTTP.
- tradeoff: larger response.
- significance: in zenterm this becomes an in-process read of the tab subtree; the "render from one snapshot" idea remains.
- level: I (likely because tab and all block objects are appended to the return updates, `pkg/service/workspaceservice/workspaceservice.go:201`)

### Forced delete from UI, guarded delete from internal paths
- driver: an explicit user delete must succeed even for named workspaces, while implicit paths (window close/switch) only GC scratch ones.
- alternatives: one delete semantics — would either lose named workspaces on window close or block explicit deletes.
- tradeoff: a `force` flag threaded through the API.
- significance: zenterm keeps the distinction for Layer-1 workspaces and adds dirty-worktree refusal for `GitWorktree` tabs.
- level: V (`pkg/wcore/workspace.go:117` "If force is true, it will delete even if workspace is named.")

## Zenterm mapping
- `zenterm-workspace-model` Layer-1/Layer-2 commands (incl. `GitWorktree` create/delete with name regex and argv-only `git`), persisted by `zenterm-store` in one WAL transaction; exposed to `zt` via `zenterm-rpc` over `0600` UDS + PEERCRED.
