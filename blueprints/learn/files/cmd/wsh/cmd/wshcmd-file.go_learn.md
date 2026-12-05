# cmd/wsh/cmd/wshcmd-file.go
- source_path: `cmd/wsh/cmd/wshcmd-file.go`
- source_hash: `0a5c941bbcf6aed1f36dd5804906a579b0c04fa2c7ec19dc08674ac49d647095`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
`wsh file` group: cross-host file operations addressed by URIs of the form `[profile:]wsh://<connection>/<path>`. Shorthands: a bare path is on the current connection, `//host/path` names a remote, and `/~/path` means local home. The verbs are `ls|list [-l] [-1]`, `cat`, `info`, `rm [-r]`, `write` (stdin, buffered, 10 MiB cap), `append` (stdin, 8 KiB batches, cap counted against the existing size), `cp|copy [-m merge] [-f force]` and `mv|move [-f]`. A persistent `--timeout` defaults to 15 s. Every path goes through `fixRelativePaths` (in file-util). `cat` streams through the broker straight from the owning connection. `cp`/`mv` check the source size first and then hand the transfer to the server with an effectively unlimited (one-year) timeout, so the bytes move host to host without passing through `wsh`.
Risks: file names from remote listings are printed raw to the terminal (escape-sequence injection from a hostile remote). The `--files/-f` flag of `ls` is registered but never read.

## How
- One URI grammar for every host, with the connection embedded in the URI, so the same verbs work local to remote, remote to local and remote to remote — evidence: `cmd/wsh/cmd/wshcmd-file.go:32`
- Hard 10 MiB cap via a `LimitReader` of cap+1 bytes, which detects overflow without reading unbounded input — evidence: `cmd/wsh/cmd/wshcmd-file.go:250`
- Append is batched (8 KiB), and the cap accounts for the existing file size from `ensureFile` — evidence: `cmd/wsh/cmd/wshcmd-file.go:286`
- Copy and move are server-orchestrated with a one-year timeout, so long transfers are never cut off by the client — evidence: `cmd/wsh/cmd/wshcmd-file.go:373`
- Listing is a streamed RPC (a channel of chunks), and the channel is always drained on exit so the producer is not leaked — evidence: `cmd/wsh/cmd/wshcmd-file.go:516`
- Output adapts to the TTY: when stdout is a pipe it switches to one name per line, and columns use the terminal width (default 80) — evidence: `cmd/wsh/cmd/wshcmd-file.go:500`
- Remote file names are written verbatim to stdout (no control-character sanitizing) — evidence: `cmd/wsh/cmd/wshcmd-file.go:528`

## Zenterm mapping
- `zt file ls|cat|info|rm|write|append|cp|mv` keeps the one-URI grammar (`zt://<conn>/<path>`, with the same shorthands). Remote I/O runs over `zenterm-conn` (SFTP subsystem or the `zt connserver` channel on the `russh` mux), and remote-to-remote copies are relayed by the server with credit-based streaming and progress reporting, never a one-year blind timeout (use cancellation).
- Names from remote hosts pass through the `zenterm-vt` escape sanitizer before printing (C0/C1 and ESC are replaced), which closes the escape-injection path. Writes go to a temp file and then an atomic rename on the target host.
