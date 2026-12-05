# cmd/wsh/cmd/wshcmd-shell-unix.go
- source_path: `cmd/wsh/cmd/wshcmd-shell-unix.go`
- source_hash: `07287eee98cf5dbeb0583d37a28843377ec8978a68e1b736e1ffb5525bf91919`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
Unix variant of the hidden `wsh shell` subcommand. It prints the user's login shell path. On macOS it asks `shellutil.GetMacUserShell` (directory services, because `$SHELL` is unreliable in GUI-launched contexts). On Linux it uses `$SHELL` and falls back to `/bin/bash`. The connection layer runs it over SSH to decide which shell to start and which rc integration applies. No RPC.

## How
- On Darwin the shell comes from the OS user database, not the environment — evidence: `cmd/wsh/cmd/wshcmd-shell-unix.go:31`
- Elsewhere it uses `$SHELL`, trimmed, with a hard-coded `/bin/bash` fallback when unset — evidence: `cmd/wsh/cmd/wshcmd-shell-unix.go:35`
- The output always ends in a newline, so it is easy to parse from a remote exec — evidence: `cmd/wsh/cmd/wshcmd-shell-unix.go:39`
- It needs no server connection, so it works during bootstrap before auth — evidence: `cmd/wsh/cmd/wshcmd-shell-unix.go:25`

## Zenterm mapping
- `zenterm-conn` detects the remote shell itself with one `russh` exec probe (`getent passwd $(id -un)` with a `$SHELL` fallback), so `zt shell` is optional. If it is kept, it reads `getpwuid` via `nix`/`uzers` (forbid-unsafe compatible) and validates the result against `/etc/shells` before anyone execs it.
