# cmd/wsh/cmd/wshcmd-tabindicator.go
- source_path: `cmd/wsh/cmd/wshcmd-tabindicator.go`
- source_hash: `fe1f1320d02e1d7e0b082f7c9d74e7b5302e41e7dbc6828f9b42c5aca2124773`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
`wsh tabindicator [icon] [--tabid] [--color] [--priority] [--clear] [--beep]` is the deprecated predecessor of `wsh badge`. It warns on stderr, targets the tab (flag or `WAVETERM_TABID`), and publishes a `badge` event scoped to the tab ORef. The event carries either a clear flag or a new badge (UUIDv7 id, icon default `bell`, color, priority default 10). It can optionally ring the system bell via the Electron route. The publish is fire-and-forget.

## How
- Deprecation is announced on stderr while the old behavior keeps working (a soft migration) — evidence: `cmd/wsh/cmd/wshcmd-tabindicator.go:49`
- Badges are published as events on the pub/sub bus, scoped to an ORef, not stored by an RPC mutation — evidence: `cmd/wsh/cmd/wshcmd-tabindicator.go:83`
- `NoResponse` publish: no ack round trip, so failures after send are invisible — evidence: `cmd/wsh/cmd/wshcmd-tabindicator.go:89`
- Time-ordered UUIDv7 badge ids let consumers order or replace badges — evidence: `cmd/wsh/cmd/wshcmd-tabindicator.go:71`
- The bell goes to the GUI process via an explicit `electron` route — evidence: `cmd/wsh/cmd/wshcmd-tabindicator.go:95`

## Zenterm mapping
- Not ported as a separate verb. Only `zt badge` exists (see `wshcmd-badge.go` note), so the CLI surface stays minimal and there is no deprecated alias in the size-budgeted binary.
