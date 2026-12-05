# pkg/remote/fileshare/wshfs
- folder: `pkg/remote/fileshare/wshfs`
- depth: why

## What
A client-side file-system facade in a single file, `wshfs.go`. Each operation (Read, FileStream, ListEntries, Stat, PutFile, Append, Mkdir, Move, Copy, Delete, Join) parses a URI and issues a wsh RPC to the connserver of the target host. The process-global `RpcClient` is set by main-server or the wsh connserver. It enforces a 32 MiB transfer cap and a 30s default timeout.

## How
- Routing: the parsed host maps to `conn:<host>`, and the path is sent verbatim for the remote side to resolve. evidence: `pkg/remote/fileshare/wshfs/wshfs.go:116`
- Reads stream through the stream broker with a 256 KiB window and are closed on ctx cancel. evidence: `pkg/remote/fileshare/wshfs/wshfs.go:61`
- A cross-host move is copy then delete, which is not atomic. evidence: `pkg/remote/fileshare/wshfs/wshfs.go:230`
- Writes are checked against the size cap before the RPC. evidence: `pkg/remote/fileshare/wshfs/wshfs.go:169`

## Why
### Every remote file operation is an RPC to a helper on the remote host
- driver: one uniform protocol for local, SSH and WSL hosts, with rich operations (copy with merge or overwrite, streaming ranges) running next to the data.
- alternatives: SFTP from the client. Worse for Wave because merge and copy semantics would need many round trips, and WSL has no sftp-server by default.
- tradeoff: it requires the auto-installed wsh connserver on every host, and path safety depends entirely on the remote implementation.
- significance: zenterm takes the opposite trade: it uses SFTP or the local fs directly with client-side containment, so there is no remote binary.
- level: I (likely because all operations route to `MakeConnectionRouteId(conn.Host)`, e.g. `pkg/remote/fileshare/wshfs/wshfs.go:213`)

### A global RPC client, injected
- driver: the same package runs in two processes (server and connserver) with different RPC clients.
- alternatives: pass the client explicitly to each call. Worse ergonomically for many call sites.
- tradeoff: there is hidden global state, and a call before init dereferences nil.
- significance: zenterm passes providers explicitly (dependency injection through `Arc<dyn VfsProvider>`).
- level: V (`pkg/remote/fileshare/wshfs/wshfs.go:31` "This needs to be set by whoever initializes the client, either main-server or wshcmd-connserver")

## Zenterm mapping
- `zenterm-fs` `SftpProvider` / `LocalProvider` / `WslProvider` behind `VfsProvider`. Writes are temp+fsync+rename, remove is trash-first, and a cross-host move is copy, then verify, then trash the source. Size caps apply to preview reads only.
