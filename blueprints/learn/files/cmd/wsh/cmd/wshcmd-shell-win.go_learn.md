# cmd/wsh/cmd/wshcmd-shell-win.go
- source_path: `cmd/wsh/cmd/wshcmd-shell-win.go`
- source_hash: `7bf7cb9c4185498eadc8ca6a4c145f069ab3d44b4a08e4d4b752147c77574911`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
Windows build variant of the hidden `wsh shell` subcommand. The `windows` build constraint selects it instead of `wshcmd-shell-unix.go`. It registers the same `shell` verb but only prints "not implemented" to stderr, so detecting the login shell on Windows hosts is unsupported.
Dependencies: cobra only. No RPC. Risk: the message has a typo (`/n` instead of `\n`) and exits 0, so callers cannot tell it failed.

## How
- Same command name and hidden flag as the unix variant, so the CLI surface is identical across platforms — evidence: `cmd/wsh/cmd/wshcmd-shell-win.go:17`
- The implementation is a stub that writes an error to stderr without failing the process — evidence: `cmd/wsh/cmd/wshcmd-shell-win.go:26`
- The platform split is per file, not with runtime checks, so each binary only contains the code for its own OS — evidence: `cmd/wsh/cmd/wshcmd-shell-win.go:1`

## Zenterm mapping
- Zenterm targets macOS + Linux, so `zt` has no Windows shell probe. With `#[cfg(unix)]` gating, an unsupported platform fails at compile time instead of exiting 0 with a stub at runtime.
