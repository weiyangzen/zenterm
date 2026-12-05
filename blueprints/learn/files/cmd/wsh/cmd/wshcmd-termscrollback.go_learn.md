# cmd/wsh/cmd/wshcmd-termscrollback.go
- source_path: `cmd/wsh/cmd/wshcmd-termscrollback.go`
- source_hash: `47b0194887ff3a38f84d65a6b928216af7fbc032558d2ed69adddce1ce14af21`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
`wsh termscrollback [-b ref] [--start N] [--end N] [--lastcommand] [-o file]` dumps lines from a terminal block's scrollback. It resolves the block, verifies via `getmeta` that its view is `term`, then sends `termgetscrollbacklines` **to the frontend block route** (the xterm.js buffer lives in the renderer, not the backend) with a 5 s timeout. `--lastcommand` uses shell-integration prompt marks to return only the last command's output. Output goes to stdout, or to a file written with mode `0644`.
Risk: any process with the token can read any block's scrollback, which may contain secrets typed or printed in other terminals.

## How
- Type check before reading: refuses blocks whose view is not `term` — evidence: `cmd/wsh/cmd/wshcmd-termscrollback.go:67`
- Routed to the frontend block id (`MakeFeBlockRouteId`) because the rendered buffer is authoritative there — evidence: `cmd/wsh/cmd/wshcmd-termscrollback.go:79`
- Range and last-command selection is done by the owner of the buffer, not by the client — evidence: `cmd/wsh/cmd/wshcmd-termscrollback.go:72`
- The output file is world-readable (`0644`) even though scrollback can be sensitive — evidence: `cmd/wsh/cmd/wshcmd-termscrollback.go:94`

## Zenterm mapping
- `zt term scrollback` is served by the server-side `zenterm-vt` grid (in-process, no renderer route), using OSC 16162 marks for `--last-command`. Reading another block's scrollback needs same-window scope, and a remote `zt` may read only blocks on its own connection.
- Files are written `0600` via `OpenOptions::mode`, and output is passed through the escape sanitizer unless `--raw` is given.
