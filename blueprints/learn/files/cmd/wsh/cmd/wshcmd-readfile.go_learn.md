# cmd/wsh/cmd/wshcmd-readfile.go
- source_path: `cmd/wsh/cmd/wshcmd-readfile.go`
- source_hash: `b88d65969c0bb2c00702f8856ed38106f28ec3b58ac1b26bab57faf69003ec94`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
Hidden `wsh readfile <name>` copies a named "blockfile" (server-side per-block blob storage, e.g. terminal scrollback/cache) to stdout using the streaming RPC machinery. It resolves the block (`--block`, default `this`), asks the control route for this client's route id, creates a stream reader on the client's `StreamBroker` with a 64 KiB window, starts `wavefilereadstream` with that stream meta, and then `io.Copy`s the reader to stdout.

## How
- Pull-model streaming: the client creates the reader endpoint first and passes its stream meta to the server, which pushes into it — evidence: `cmd/wsh/cmd/wshcmd-readfile.go:52`
- Flow control uses a 64 KiB receive window on the reader, which bounds memory for large files — evidence: `cmd/wsh/cmd/wshcmd-readfile.go:52`
- The client's route id comes from the router, so the writer can address the reader back — evidence: `cmd/wsh/cmd/wshcmd-readfile.go:42`
- The reader is closed via defer on every path, which releases the stream registration — evidence: `cmd/wsh/cmd/wshcmd-readfile.go:53`
- Errors go to stderr from `Run`, so the exit status stays 0 (weakness) — evidence: `cmd/wsh/cmd/wshcmd-readfile.go:63`

## Zenterm mapping
- `zenterm-rpc` streams use credit-based flow control (same idea, 64 KiB window) over UDS or the `russh` channel. `zt` gets a stream-oriented `blocks cat <name>` only if a durable-job scrollback export needs it, and it exits non-zero on error.
