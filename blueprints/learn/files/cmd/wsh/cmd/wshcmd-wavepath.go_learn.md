# cmd/wsh/cmd/wshcmd-wavepath.go
- source_path: `cmd/wsh/cmd/wshcmd-wavepath.go`
- source_hash: `db62b51f7036888c0f2c4cd1812e72e95539eafb45154fc9c0c3c47e5265532c`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
`wsh wavepath {config|data|log} [-o] [-O] [-t]` asks the server for the absolute path of the Wave config dir, data dir or log file and prints it. `-o` makes the server open the path in a new block in the current tab, `-O` opens it in the OS default application, and `-t` (log only) prints the last 100 lines of the log by reading the file **locally**.
Caveat: the path is a path on the GUI host, so `-t` from a remote shell opens a path that does not exist on the remote machine.

## How
- Closed enum of path types, validated client-side before any RPC — evidence: `cmd/wsh/cmd/wshcmd-wavepath.go:46`
- Flag compatibility check: tail only with `log` — evidence: `cmd/wsh/cmd/wshcmd-wavepath.go:52`
- The server resolves paths and performs the open/open-external side effects. The client only gets back the string — evidence: `cmd/wsh/cmd/wshcmd-wavepath.go:64`
- Tail reads a bounded 16 KiB from the end, drops the partial first line, and keeps the last 100 lines, so memory is O(1) whatever the log size — evidence: `cmd/wsh/cmd/wshcmd-wavepath.go:100`
- Partial-line skip only when it did not start at offset 0 — evidence: `cmd/wsh/cmd/wshcmd-wavepath.go:119`

## Zenterm mapping
- `zt path {config|data|log}` is answered by `zenterm-srv`. `--tail` streams the log content over RPC (not a local file read), so it also works from remote `zt`. Open-external goes through the same URL/scheme allowlist as OSC 8 links.
