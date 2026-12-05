# cmd/wsh/cmd/wshcmd-tab.go
- source_path: `cmd/wsh/cmd/wshcmd-tab.go`
- source_hash: `3d19a938d92737f16f937d8351992146ea5fb814215e9dcfd6e7c7595b6fa264`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
`wsh tab` group with `list|ls [--workspace id] [--json]` and `move <tabid> --index n [--workspace id]`. The workspace comes from the flag or from `WAVETERM_WORKSPACEID`. `list` fetches all workspaces (5 s timeout), finds the target, then fetches each tab with `gettab` (2 s each, an N+1 pattern). A tab that fails to fetch prints a warning and an `<error>` row instead of aborting. Output is JSON or a tabwriter table with long ids truncated. `move` finds the tab's current index, bounds-checks the target, computes the new ordering with `reorderTabIds`, and sends the whole id list to `updateworkspacetabids`. The server applies it atomically, and the set of ids must stay unchanged.

## How
- Workspace resolution: an explicit flag overrides the env var, and an error names both sources — evidence: `cmd/wsh/cmd/wshcmd-tab.go:71`
- Partial failure tolerance in `list`: per-tab errors degrade to a placeholder row — evidence: `cmd/wsh/cmd/wshcmd-tab.go:115`
- N+1 RPCs (one `gettab` per tab), acceptable for tens of tabs — evidence: `cmd/wsh/cmd/wshcmd-tab.go:114`
- Reorder sends the full permutation, not a delta, so the server can validate that it is the same set and apply it atomically — evidence: `cmd/wsh/cmd/wshcmd-tab.go:198`
- Pure reorder helper (remove, then insert at target), preserving the relative order of the others, which makes it unit-testable — evidence: `cmd/wsh/cmd/wshcmd-tab.go:210`
- Moving a tab to its current index is a no-op, so no RPC is sent — evidence: `cmd/wsh/cmd/wshcmd-tab.go:191`
- The read-modify-write is racy: concurrent tab changes between list and update are rejected by the server's same-set check — evidence: `cmd/wsh/cmd/wshcmd-tab.go:37`

## Zenterm mapping
- `zt tab list|move` is served by `zenterm-workspace`. `list` is one RPC returning `(id, name, index)` rows (no N+1), and `move` sends `MoveTab{tab, to_index, expected_version}` with optimistic concurrency instead of a full permutation.
