# cmd/wsh/cmd/wshcmd-getvar.go
- source_path: `cmd/wsh/cmd/wshcmd-getvar.go`
- source_hash: `ad00998b318b685461ad7dc67b41e964426f4f85abf07b2c4b0e6b772b928eac`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
`wsh getvar [--varfile f] [-l] [--all [-0]] [-n|-N] [key]` reads variables written by `setvar`. Single-key mode prints the raw value. A missing key prints nothing and sets exit code 1, so `if wsh getvar FOO` works in shell scripts. `--all` prints `KEY=VAL` records separated by newlines, or by NUL with `-0` for safe parsing. A trailing newline is added automatically only when stdout is a TTY, and `-n`/`-N` force it on or off.

## How
- Existence is signaled through the exit code, not stderr: `WshExitCode = 1` flows to the root shutdown — evidence: `cmd/wsh/cmd/wshcmd-getvar.go:98`
- TTY-aware newline policy keeps `$(wsh getvar X)` byte-exact while staying readable interactively — evidence: `cmd/wsh/cmd/wshcmd-getvar.go:43`
- Mutually exclusive modes: a key together with `--all` is an error — evidence: `cmd/wsh/cmd/wshcmd-getvar.go:73`
- NUL terminator option for values containing newlines — evidence: `cmd/wsh/cmd/wshcmd-getvar.go:122`
- Same scope defaulting as setvar (`client` vs `this`) — evidence: `cmd/wsh/cmd/wshcmd-getvar.go:60`

## Zenterm mapping
- `zt var get` keeps the exit-code-for-missing contract, the TTY newline heuristic and `-0`. `zenterm-sh` uses `std::io::IsTerminal` (no unsafe) for the TTY check.
