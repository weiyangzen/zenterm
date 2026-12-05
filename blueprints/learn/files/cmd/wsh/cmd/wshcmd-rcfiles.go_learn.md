# cmd/wsh/cmd/wshcmd-rcfiles.go
- source_path: `cmd/wsh/cmd/wshcmd-rcfiles.go`
- source_hash: `15d62bf5705dd18e0cebbdfe9d75085b8de1c9fd7d622adbd759c77f119c0045`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
Hidden `wsh rcfiles` subcommand. It (re)generates the shell integration rc files (bash/zsh/fish/pwsh) on the host where `wsh` runs by calling `wshutil.InstallRcFiles`. Remote bootstrap invokes it after copying the binary, so the shell-integration scripts match that binary's version. It needs no RPC connection.
Side effects: writes files under the Wave data dir on the host. Errors print to stderr, but the command still exits 0 because `Run` cannot return an error.

## How
- The command is marked hidden because it is plumbing for the installer, not a user-facing verb — evidence: `cmd/wsh/cmd/wshcmd-rcfiles.go:17`
- No `PreRunE` RPC setup, so it works before any server connection exists (first-install path) — evidence: `cmd/wsh/cmd/wshcmd-rcfiles.go:19`
- All the logic lives in `wshutil.InstallRcFiles`. The CLI is a thin trigger, so the rc content is versioned with the binary — evidence: `cmd/wsh/cmd/wshcmd-rcfiles.go:20`
- On failure it prints to stderr only, which loses the error in the exit status (a weakness) — evidence: `cmd/wsh/cmd/wshcmd-rcfiles.go:22`

## Zenterm mapping
- `zt rcfiles` (TRM-003 scope) writes the `zenterm-shell-integration` scripts (OSC 7 + OSC 16162 emitters) to `$XDG_DATA_HOME/zenterm/shell/` with mode `0644` in a `0700` dir. It writes atomically (temp file + rename) and returns a non-zero exit on failure, so `zenterm-conn` can detect a broken remote install.
- The scripts are embedded with `include_str!` so a static `musl` `zt` can self-install them with no network fetch.
