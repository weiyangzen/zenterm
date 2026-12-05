# pkg/wshrpc/wshrpctypes_const.go
- source_path: `pkg/wshrpc/wshrpctypes_const.go`
- source_hash: `917e51383a5ff75f66f1081ddc439d87c89a334296d670c4e70bedf957275d07`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
Shared constants for the RPC layer: file transfer limits (`MaxFileSize` 50 MiB, `MaxDirSize` 1024 entries, 64 KiB file chunks, 128-entry dir chunks), the local connection name `local`, the four RPC shape names (call, responsestream, streamingrequest, complex), block-split action names, and string names for the handful of commands that the router or RPC core handles specially (authenticate, token auth, root-only verify, route announce/unannounce, ping, eventrecv, stream data/ack). No logic. Risk: limits are declared here but enforcement is left to each consumer.

## How
- File size ceiling is a single 50 MiB constant; a repo-wide search finds no consumer of `MaxFileSize` outside this file, so it is advisory rather than enforced at the RPC boundary — evidence: `pkg/wshrpc/wshrpctypes_const.go:9`
- Directory listings are capped and chunked (1024 max, 128 per stream chunk), and that cap is applied by the remote file server — evidence: `pkg/wshrpc/wshrpctypes_const.go:11`
- Shape enumeration includes streaming-request and complex types that the reflection registry never produces (it only infers call or response-stream), reserving room for future bidirectional streams — evidence: `pkg/wshrpc/wshrpctypes_const.go:21`
- Control-plane commands are annotated with which pseudo-route handles them (`$control`, `$control:root`), documenting the router trust split by comment — evidence: `pkg/wshrpc/wshrpctypes_const.go:38`
- Only router/RPC-core special commands get named constants; everything else goes through generated clients — evidence: `pkg/wshrpc/wshrpctypes_const.go:35`

## Zenterm mapping
- `zenterm-rpc` makes every limit a typed, enforced bound at decode: `MAX_FRAME`, `MAX_FILE_READ`, `MAX_DIR_ENTRIES` checked before allocation, with tests that oversize requests are rejected.
- Control-route commands (auth, route announce) become a separate enum reachable pre-auth; nothing else decodes before the PEERCRED + token check passes.
