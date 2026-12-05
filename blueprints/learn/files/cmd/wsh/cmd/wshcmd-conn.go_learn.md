# cmd/wsh/cmd/wshcmd-conn.go
- source_path: `cmd/wsh/cmd/wshcmd-conn.go`
- source_hash: `2ade1dda10a1b68166af8065795308f89f3d16736a5c4b24a024889bf7496597`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
`wsh conn` group for managing remote connections (SSH and WSL). The verbs are `status` (merged list of SSH and WSL connection states with errors), `connect <c>` (60 s), `disconnect <c>` (10 s), `disconnectall` (iterates over the connected ones and reports per-connection errors), `ensure <c>` (make sure a matching `wsh` is installed on the host, 60 s) and `reinstall [c]` (force a reinstall of `wsh`, defaulting to the caller's own connection, 60 s). Names are validated client-side: anything that is not `wsl://` must parse as an SSH target. Long operations log their progress into the caller's block (`LogBlockId`).

## How
- Connection names are validated before any RPC (with a WSL scheme exemption) — evidence: `cmd/wsh/cmd/wshcmd-conn.go:79`
- Remote binary deployment is an explicit server operation (`ensure` checks the version and installs if missing, `reinstall` forces it), so the CLI never copies itself — evidence: `cmd/wsh/cmd/wshcmd-conn.go:206`
- `reinstall` defaults to the current connection from the token context, which repairs the host you are on — evidence: `cmd/wsh/cmd/wshcmd-conn.go:127`
- Progress and log output are attached to the caller's block so interactive auth and install steps are visible — evidence: `cmd/wsh/cmd/wshcmd-conn.go:138`
- Timeouts are tiered: 60 s for connect/install, 10 s for disconnect — evidence: `cmd/wsh/cmd/wshcmd-conn.go:153`
- `disconnectall` is best effort, so one failure does not stop the rest — evidence: `cmd/wsh/cmd/wshcmd-conn.go:170`

## Zenterm mapping
- `zt conn status|connect|disconnect|ensure|reinstall` maps onto `zenterm-conn`. `ensure` uploads the static `musl` `zt` (`<= 6 MB`, per-arch, checksum-verified against the release manifest) over the `russh` SFTP subsystem into `~/.zenterm/bin/<version>/zt` with mode `0700`, then runs it to compare versions. Nothing is fetched from the internet by the remote host.
- Host-key verification is strict `known_hosts` on every connect. Only a local `zt` may connect or disconnect other connections; a remote `zt` sees the status of its own connection only.
