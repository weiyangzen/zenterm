# cmd/wsh/cmd/wshcmd-file-util.go
- source_path: `cmd/wsh/cmd/wshcmd-file-util.go`
- source_hash: `b7239de7b8c7f69aaa86725434672ae81de217924b025b5dcba37b5389ba080b`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
Helpers for the `wsh file` subcommands (no command of its own). `convertNotFoundErr` maps the RPC error string prefix `NOTFOUND:` to `fs.ErrNotExist`. `ensureFile` does a stat and, when the file is missing, creates it and stats again. `streamWriteToFile` truncates with an empty write and then sends base64 chunks of `FileChunkSize` (32 KiB) via `fileappend`, enforcing the 10 MiB `MaxFileSize` cap. `streamReadFromFile` creates a stream reader (256 KiB window) addressed from this client's route to the **connection route that owns the file** and starts `filestream`, copying to the writer and cancelling via ctx. `fixRelativePaths` normalizes `wsh://` URIs: the `current` host becomes the caller's connection with the path fixed against the cwd, and an empty host becomes `local`.

## How
- Errors cross the RPC boundary as strings, so not-found is recovered by matching a prefix (fragile but simple) — evidence: `cmd/wsh/cmd/wshcmd-file-util.go:25`
- Create-if-missing is check-then-create (a race between two writers is possible) — evidence: `cmd/wsh/cmd/wshcmd-file-util.go:34`
- Writes are truncate-then-append in chunks with a running size cap. They are not atomic: a failure mid-stream leaves a partial file — evidence: `cmd/wsh/cmd/wshcmd-file-util.go:75`
- Read streams go straight to the connection that hosts the file (`MakeConnectionRouteId(host)`), so a remote file is served by that host's connserver, not proxied through the main server's memory — evidence: `cmd/wsh/cmd/wshcmd-file-util.go:109`
- Context cancellation closes the reader from a watcher goroutine, which unblocks `io.Copy` — evidence: `cmd/wsh/cmd/wshcmd-file-util.go:112`
- URI normalization: `current` resolves against the caller's connection and the empty host means local — evidence: `cmd/wsh/cmd/wshcmd-file-util.go:134`

## Zenterm mapping
- `zt file` uses typed errors (`ErrorKind::NotFound`) in `zenterm-rpc` instead of string prefixes. Writes stream to a temp file and then atomic-rename on the owning host, with a configurable cap.
- Remote file I/O goes through `zenterm-conn` SFTP or the remote `zt connserver` channel on the `russh` mux. The "route to owning host" principle is kept, and the stream uses credit-based flow control.
