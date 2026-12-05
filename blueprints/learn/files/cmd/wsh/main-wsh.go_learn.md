# cmd/wsh/main-wsh.go
- source_path: `cmd/wsh/main-wsh.go`
- source_hash: `7b07e63bd15d6d9da9bedee2bfb69b809bad4091e2604e30435683949ecc882d`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
Process entry point of the `wsh` helper binary. It copies the link-time injected version and build-time strings into the shared `wavebase` globals and then hands control to the cobra command tree (`cmd.Execute`). It has no logic of its own; every behavior (RPC setup, exit codes, panic handling) lives in `cmd/wsh/cmd/wshcmd-root.go`.
Dependencies: `cmd/wsh/cmd` and `pkg/wavebase`. Side effects: mutates process-global version state before any subcommand runs. Risk: version strings are only meaningful when the build injects them via linker flags; an un-injected build reports `0.0.0`, which the server uses when deciding whether a remote copy is stale.

## How
- Version identity is injected at link time into package-level variables with safe defaults (`0.0.0` / `0`), so a plain `go build` still runs — evidence: `cmd/wsh/main-wsh.go:12`
- The comment ties these globals to the server's build ("set by main-server.go"), and the build passes the same version to both binaries, so remote-install code can compare client and server versions — evidence: `cmd/wsh/main-wsh.go:11`
- `main` publishes the version into `wavebase` before dispatch so every subcommand (e.g. `version`) and every RPC hello sees it — evidence: `cmd/wsh/main-wsh.go:16`
- All control flow (including the final process exit) is delegated to `cmd.Execute`, keeping `main` trivially small — evidence: `cmd/wsh/main-wsh.go:18`

## Zenterm mapping
- `zenterm-sh` `main.rs` does the same thin dispatch (clap derive), with the version taken from `env!("CARGO_PKG_VERSION")` plus a build hash embedded at compile time, not from linker-flag mutation of globals.
- The embedded version is the key `zenterm-conn` compares before re-uploading the static `musl` `zt` binary to a remote host; a mismatch forces a reinstall, so the value must be reproducible (no `0.0.0` default in release builds; the gate fails on it).
