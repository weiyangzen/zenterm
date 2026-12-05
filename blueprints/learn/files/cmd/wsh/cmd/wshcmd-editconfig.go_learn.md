# cmd/wsh/cmd/wshcmd-editconfig.go
- source_path: `cmd/wsh/cmd/wshcmd-editconfig.go`
- source_hash: `a6b137c613b8f26260c938a639393bada01b20efa41555980db7f7db54ba4a7d`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
`wsh editconfig [file] [-m]` opens a Wave configuration file (default `settings.json`; also e.g. `presets.json`, `widgets.json`) in a `waveconfig` view block in the current tab. It sends `createblock` with meta `view=waveconfig, file=<name>` and a 2 s timeout. The file name is a bare config-relative name, and the server/view resolves it inside the config dir.

## How
- Defaults to `settings.json` when no argument is given — evidence: `cmd/wsh/cmd/wshcmd-editconfig.go:36`
- A dedicated view type is used for config, not the generic preview/editor — evidence: `cmd/wsh/cmd/wshcmd-editconfig.go:50`
- Requires the tab env var for placement — evidence: `cmd/wsh/cmd/wshcmd-editconfig.go:42`
- Path confinement is delegated: the CLI passes the raw name, so dot-dot handling is the view's job — evidence: `cmd/wsh/cmd/wshcmd-editconfig.go:51`

## Zenterm mapping
- `zt config edit [name]` accepts only names from the allowlist `zenterm-config` exposes and rejects any path separators on the server, then opens a native settings/editor block. It is local-only (no remote `zt` access to local config).
