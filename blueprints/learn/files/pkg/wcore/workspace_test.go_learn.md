# pkg/wcore/workspace_test.go
- source_path: `pkg/wcore/workspace_test.go`
- source_hash: `cc87be16e926b8b4db1d4d419b1252d7abef267942e565e10bbba9ca9fff2b79`
- disposition: redesign_clean → plt:zenterm-store+chrome:zenterm-workspace-model
- depth: what

## What
Integration tests for the saved-vs-unsaved workspace listing contract. A helper points `wstore` at a fresh real SQLite DB (real migrations, real driver, not mocked) under a per-test temp dir, creating the db dir directly because the production "ensure db dir" helper caches success process-wide and would no-op for later tests (comment at lines 17-23).
- `TestListWorkspaces_ExcludesUnsavedWithoutMutating` (line 54): a workspace with blank Name/Icon/Color is excluded from the switcher-facing list, and its stored row is byte-for-byte unchanged after the call (no default backfill).
- `TestListAllWorkspaces_IncludesUnsavedWithoutMutating` (line 114): the CLI-facing list includes the unsaved workspace, again without writing to it; the comment cites a real user DB where an unnamed workspace hosting a live session tab was invisible to `wsh blocks list`.
Fixture pattern: insert Workspace rows directly via `DBInsert`, call the list function, re-read rows and compare JSON.

## Zenterm mapping
- `LRN-006` should author an independent fixture: "listing never mutates; scratch (unsaved) Layer-1 workspaces are hidden from the switcher but visible to `zt` CLI listing". Upstream test code is not ported.
- Zenterm test harness opens a fresh `0600` WAL DB per test via an explicit path (no process-wide cached init), mirroring the isolation lesson in the helper comment.
