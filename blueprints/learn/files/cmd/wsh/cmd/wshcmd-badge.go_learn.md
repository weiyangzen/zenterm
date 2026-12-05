# cmd/wsh/cmd/wshcmd-badge.go
- source_path: `cmd/wsh/cmd/wshcmd-badge.go`
- source_hash: `0698c4b4fd90981d4d859ed32ad6c7db0d5db580c97e8d5a83c664f344f1121d`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
`wsh badge [icon] [-b ref] [--color] [--priority] [--clear] [--beep] [--pid N]` puts a status badge (an icon such as `circle-small`, or a "done" marker) on a block or tab, or clears it. The badge goes out as a fire-and-forget `badge` event on the pub/sub bus, scoped to the ORef, with a UUIDv7 badge id. `--beep` rings the system bell via the Electron route. `--pid` asks the **connection-side** process (the route for the current connection, or `local`) to watch that pid and clear this exact badge when the process exits, for example to signal that a long build finished. With `--pid` the default priority drops to 5.

## How
- Target type guard: only block or tab ORefs may carry badges — evidence: `cmd/wsh/cmd/wshcmd-badge.go:61`
- Priority default depends on whether the user explicitly set the flag (`Changed`), not on its value — evidence: `cmd/wsh/cmd/wshcmd-badge.go:53`
- Event-sourced UI state: badges are bus events scoped to an ORef, published with `NoResponse` — evidence: `cmd/wsh/cmd/wshcmd-badge.go:94`
- The pid watch is routed to the connection where the pid lives (`MakeConnectionRouteId`), because the pid is only meaningful on that host — evidence: `cmd/wsh/cmd/wshcmd-badge.go:111`
- The watch is tied to a badge id, so clearing removes only the badge this command set, not newer ones — evidence: `cmd/wsh/cmd/wshcmd-badge.go:115`
- Windows refuses `--pid` up front — evidence: `cmd/wsh/cmd/wshcmd-badge.go:50`

## Zenterm mapping
- `zt badge` publishes `Badge{target, id, icon, color, priority}` on `zenterm-wps`. Icons are validated against the app's icon set, and colors are parsed (no free-form CSS).
- `--pid` is watched by the `zt`/connserver side on the owning host (`pidfd`/`kqueue` `EVFILT_PROC`), which keeps the per-connection routing invariant. The server applies rate limits per block.
