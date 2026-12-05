# pkg/remote/fileshare/wshfs/wshfs.go
- source_path: `pkg/remote/fileshare/wshfs/wshfs.go`
- source_hash: `7f38b61d29005ba4fc5c745fca52f053a15a0c36f6144c4ed5382dc59dc415a6`
- disposition: harden_port → plt:zenterm-conn
- depth: how

## What
A client-side file-system facade. Every operation parses a URI (connparse, resolving `current`) and becomes a wsh RPC routed to the remote connserver at route `conn:<host>`. Operations: Read, FileStream, ListEntries(+Stream), Stat, PutFile, Append, Mkdir, Move, Copy, Delete, Join.

A process-global `RpcClient` and `RpcClientRouteId` must be set by main-server or connserver. Constants: a 32 MiB transfer cap, a 30s default timeout, and file/dir modes 0644/0755. The remote side (wshremote) does the actual disk I/O.

## How
- Global wiring: the package-level RPC client and route id are injected at startup, so callers never handle transports. evidence: `pkg/remote/fileshare/wshfs/wshfs.go:31`
- Uniform routing: the parsed host becomes `MakeConnectionRouteId(host)` and the remote path is sent verbatim. evidence: `pkg/remote/fileshare/wshfs/wshfs.go:60`, `pkg/remote/fileshare/wshfs/wshfs.go:116`
- Read uses the stream broker: a reader with a 256 KiB window, an optional byte range, closed on ctx cancel. Content is then fully buffered and base64-encoded. evidence: `pkg/remote/fileshare/wshfs/wshfs.go:61`, `pkg/remote/fileshare/wshfs/wshfs.go:63`, `pkg/remote/fileshare/wshfs/wshfs.go:82`
- Write cap: Put and Append reject payloads whose decoded size exceeds 32 MiB, before any RPC is made. evidence: `pkg/remote/fileshare/wshfs/wshfs.go:22`, `pkg/remote/fileshare/wshfs/wshfs.go:169`
- PutFile forces `Truncate`, an in-place overwrite on the remote. There is no temp+rename at this layer. evidence: `pkg/remote/fileshare/wshfs/wshfs.go:180`
- A cross-host Move is copy-then-delete, not atomic: if the delete fails, both copies remain. A same-host move is one remote rename RPC. evidence: `pkg/remote/fileshare/wshfs/wshfs.go:230`, `pkg/remote/fileshare/wshfs/wshfs.go:280`
- Copy and move default to a 30s RPC timeout and are routed to the destination host. evidence: `pkg/remote/fileshare/wshfs/wshfs.go:287`, `pkg/remote/fileshare/wshfs/wshfs.go:302`

## Zenterm mapping
- `zenterm-fs` has a `VfsProvider` trait with `Local`, `Sftp` (russh-sftp over the `zenterm-conn` mux) and `Wsl` providers. It needs no remote helper binary and no global RPC client; the provider is chosen from the typed `VfsUri`.
- Writes go to a temp file, fsync, then an atomic rename (SFTP `posix-rename`). Remove is trash-first. A cross-host move is copy, then verify size or hash, then trash the source. Size caps are kept for previews, while bulk transfer streams with no base64.
